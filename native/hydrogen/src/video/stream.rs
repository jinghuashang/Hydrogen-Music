//! 只把已落盘的连续前缀交给解码线程。未到达的数据不是 EOF，文件也不会提前交给保存操作。
use super::decode::Movie;
use crate::Result;
use reqwest::{header, RequestBuilder, Response, StatusCode};
use rodio::{Decoder, Source};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::{io::AsyncWriteExt, sync::oneshot};

const TAIL_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Default)]
struct State {
    prefix: u64,
    tail: Option<(u64, Vec<u8>)>,
    complete: bool,
    error: Option<String>,
    generation: u64,
}

struct Shared {
    len: u64,
    state: Mutex<State>,
    changed: Condvar,
}

pub(super) struct Media {
    file: NamedTempFile,
    shared: Arc<Shared>,
    producer: Option<tokio::task::AbortHandle>,
    index_end: u64,
}

pub(super) struct Reader {
    file: File,
    shared: Arc<Shared>,
    index_end: u64,
    generation: u64,
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let pos = self.file.stream_position()?;
        let mut state = self.shared.state.lock().unwrap();
        loop {
            if self.generation != state.generation {
                // read_exact 会自动重试 Interrupted，取消必须是终止性错误。
                return Err(io::Error::other("视频读取已取消"));
            }
            if let Some(error) = &state.error {
                return Err(io::Error::other(error.clone()));
            }
            if pos >= self.shared.len {
                return Ok(0);
            }
            if pos < state.prefix {
                let count = buf.len().min((state.prefix - pos) as usize);
                drop(state);
                return self.file.read(&mut buf[..count]);
            }
            if let Some((start, tail)) = &state.tail {
                if pos >= *start {
                    let data = &tail[(pos - start) as usize..];
                    let n = data.len().min(buf.len());
                    buf[..n].copy_from_slice(&data[..n]);
                    drop(state);
                    self.file.seek(SeekFrom::Current(n as i64))?;
                    return Ok(n);
                }
            }
            state = self.shared.changed.wait(state).unwrap();
        }
    }
}

impl Seek for Reader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let from = match from {
            SeekFrom::End(offset) => {
                SeekFrom::Start(self.shared.len.checked_add_signed(offset).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "视频定位超出范围")
                })?)
            }
            other => other,
        };
        self.file.seek(from)
    }
}

impl Media {
    fn new(file: NamedTempFile, len: u64, complete: bool) -> Self {
        Self {
            file,
            shared: Arc::new(Shared {
                len,
                state: Mutex::new(State {
                    prefix: if complete { len } else { 0 },
                    complete,
                    ..State::default()
                }),
                changed: Condvar::new(),
            }),
            producer: None,
            index_end: len,
        }
    }

    pub(super) async fn fetch(request: RequestBuilder) -> Result<(Self, Movie)> {
        let range = request.try_clone();
        let response = request.send().await.map_err(|_| "视频下载失败")?;
        crate::download::check_response(&response, crate::download::VIDEO_LIMIT)?;
        let (tx, rx) = oneshot::channel();
        let mut media = if let Some(len) = response.content_length() {
            if len == 0 {
                return Err("视频文件为空".into());
            }
            let mut media = Self::new(NamedTempFile::new().map_err(|e| e.to_string())?, len, false);
            let output = media.file.reopen().map_err(|e| e.to_string())?;
            let shared = media.shared.clone();
            let task = tokio::spawn(async move {
                // 只接受同一强 ETag 的尾部；主请求始终独立完成整个文件的校验和保存。
                let tag = response.headers().get(header::ETAG).cloned();
                let tail = async {
                    if let (Some(req), Some(tag), Ok(start)) = (range, tag, rx.await) {
                        if tag.as_bytes().starts_with(b"\"") {
                            let request = req.header(header::IF_RANGE, tag.clone());
                            if let Some(bytes) = fetch_tail(request, start, len, tag).await {
                                shared.state.lock().unwrap().tail = Some((start, bytes));
                                shared.changed.notify_all();
                            }
                        }
                    }
                };
                let body = download(response, output, &shared);
                tokio::pin!(body);
                let result = tokio::select! {
                    result = &mut body => result,
                    _ = tail => body.await,
                };
                let mut state = shared.state.lock().unwrap();
                state.tail = None;
                match result {
                    Ok(()) => state.complete = true,
                    Err(error) => state.error = Some(error),
                }
                shared.changed.notify_all();
            });
            media.producer = Some(task.abort_handle());
            media
        } else {
            // 分块传输没有可靠的文件末尾，沿用带大小限制和超时的完整下载。
            let file = crate::download::video_file(response, None, None).await?;
            let len = file.as_file().metadata().map_err(|e| e.to_string())?.len();
            Self::new(file, len, true)
        };
        // 任务取消时 Media 仍在异步栈上，Drop 会唤醒正在读索引的阻塞线程。
        let mut reader = media.reader()?;
        let (movie, end) = tokio::task::spawn_blocking(move || {
            let end = index_end(&mut reader, tx).map_err(|e| format!("无法读取 MP4：{e}"))?;
            reader.rewind().map_err(|e| e.to_string())?;
            Movie::open_reader(reader, end).map(|movie| (movie, end))
        })
        .await
        .map_err(|_| "视频索引读取失败")??;
        media.index_end = end;
        Ok((media, movie))
    }

    pub(super) fn index_end(&self) -> u64 {
        self.index_end
    }

    pub(super) fn reader(&self) -> Result<Reader> {
        Ok(Reader {
            file: self.file.reopen().map_err(|e| e.to_string())?,
            shared: self.shared.clone(),
            index_end: self.index_end,
            generation: self.shared.state.lock().unwrap().generation,
        })
    }

    pub(super) fn cancel_readers(&self) {
        self.shared.state.lock().unwrap().generation += 1;
        self.shared.changed.notify_all();
    }

    pub(super) fn complete_path(&self) -> Option<&Path> {
        self.shared
            .state
            .lock()
            .unwrap()
            .complete
            .then(|| self.file.path())
    }

    pub(super) fn error(&self) -> Option<String> {
        self.shared.state.lock().unwrap().error.clone()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        self.cancel_readers();
        if let Some(task) = &self.producer {
            task.abort();
        }
    }
}

// 普通 MP4 的样本表在 moov 内。只扫描到索引结束，避免音频解复用器为跳过 mdat
// 而回读末尾的缓冲区；文件定位和音视频样本仍使用完整文件的绝对偏移。
fn index_end(reader: &mut Reader, tx: oneshot::Sender<u64>) -> io::Result<u64> {
    let len = reader.shared.len;
    let mut tail = Some(tx);
    let mut pos = 0;
    while pos < len {
        let mut header = [0; 8];
        reader.read_exact(&mut header)?;
        let (size, minimum) = match u32::from_be_bytes(header[..4].try_into().unwrap()) {
            0 => (len - pos, 8),
            1 => {
                let mut extended = [0; 8];
                reader.read_exact(&mut extended)?;
                (u64::from_be_bytes(extended), 16)
            }
            size => (u64::from(size), 8),
        };
        if size < minimum || size > len - pos {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "MP4 数据块长度错误",
            ));
        }
        pos += size;
        if &header[4..] == b"moov" {
            return Ok(pos);
        }
        if &header[4..] == b"mdat" && pos < len {
            // 除尾部索引外，只多取解复用器跳过 mdat 后需要的回看缓冲区。
            let start = pos.saturating_sub(128 * 1024);
            if start > 0 && len - start <= TAIL_LIMIT {
                if let Some(tx) = tail.take() {
                    let _ = tx.send(start);
                }
            }
        }
        reader.seek(SeekFrom::Start(pos))?;
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "缺少 MP4 索引"))
}

pub(super) type Audio = Decoder<Reader>;

pub(super) fn audio(reader: Reader, ms: u64) -> Result<Audio> {
    // Symphonia 跳过 mdat 时仍会预读其末尾。渐进阶段把顶层 box 扫描范围限制到 moov，
    // 音视频样本仍用表中的绝对偏移，Reader 的 SeekFrom::End 始终按完整文件计算。
    let scan_end = if reader.shared.state.lock().unwrap().complete {
        reader.shared.len
    } else {
        reader.index_end
    };
    let mut decoder = Decoder::builder()
        .with_data(reader)
        .with_hint("mp4")
        .with_byte_len(scan_end)
        .build()
        .map_err(|e| format!("无法解码：{e}"))?;
    if ms > 0 {
        decoder
            .try_seek(Duration::from_millis(ms))
            .map_err(|e| format!("无法定位：{e}"))?;
    }
    Ok(decoder)
}

async fn download(mut response: Response, file: File, shared: &Shared) -> Result<()> {
    let mut output = tokio::fs::File::from_std(file);
    let mut written = 0;
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), response.chunk())
        .await
        .map_err(|_| "媒体请求超时")?
        .map_err(|_| "视频下载失败")?
    {
        if chunk.len() as u64 > shared.len - written {
            return Err("媒体文件过大".into());
        }
        output.write_all(&chunk).await.map_err(|e| e.to_string())?;
        output.flush().await.map_err(|e| e.to_string())?;
        written += chunk.len() as u64;
        shared.state.lock().unwrap().prefix = written;
        shared.changed.notify_all();
    }
    if written != shared.len {
        return Err("视频文件不完整".into());
    }
    Ok(())
}

async fn fetch_tail(
    request: RequestBuilder,
    start: u64,
    len: u64,
    tag: header::HeaderValue,
) -> Option<Vec<u8>> {
    let mut response = request
        .header(header::RANGE, format!("bytes={start}-"))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    let range = format!("bytes {start}-{}/{len}", len - 1);
    if response.status() != StatusCode::PARTIAL_CONTENT
        || response.headers().get(header::ETAG)? != tag
        || response.headers().get(header::CONTENT_RANGE)? != range.as_str()
        || response.content_length()? != len - start
    {
        return None;
    }
    let mut data = Vec::with_capacity((len - start) as usize);
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() as u64 > len - start - data.len() as u64 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    (data.len() as u64 == len - start).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, sync::mpsc, thread};

    #[test]
    fn fast_start_delivers_aac_and_blue_video_before_the_tail_arrives() {
        // 32×32 蓝色画面和静音 AAC，末尾追加尚未到达的 free box。
        let sample = include_bytes!("fixtures/blue-aac.mp4");
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(sample).unwrap();
        file.write_all(b"\0\x04\0\0free").unwrap();
        file.as_file().set_len(32 * 1024).unwrap();
        let mut media = Media::new(file, sample.len() as u64 + 262_144, false);
        media.shared.state.lock().unwrap().prefix = 32 * 1024;
        let (request, _) = oneshot::channel();
        let end = index_end(&mut media.reader().unwrap(), request).unwrap();
        media.index_end = end;
        let sound = media.reader().unwrap();
        let video = media.reader().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let mut decoder = audio(sound, 0).unwrap();
                assert_eq!(decoder.sample_rate(), 44_100);
                assert_eq!(decoder.next(), Some(0.));
                Movie::open_reader(video, end)
                    .unwrap()
                    .frames(0, &tx)
                    .unwrap();
            })
            .unwrap();
        let first = rx.recv_timeout(Duration::from_secs(2));
        drop(rx);
        if first.is_err() {
            media.cancel_readers();
        }
        worker.join().unwrap();
        let frame = first.unwrap().unwrap();
        let center = frame.image[(16, 16)];
        assert!(center.b() > 240 && center.r() < 10 && center.g() < 10);
        assert!(media.complete_path().is_none());
    }

    #[tokio::test]
    async fn prefix_is_readable_before_the_response_finishes() {
        let media = Media::new(NamedTempFile::new().unwrap(), 32, false);
        let mut video = media.reader().unwrap();
        let mut audio = media.reader().unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        let body = reqwest::Body::wrap_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
        let response = axum::http::Response::new(body).into();
        let file = media.file.reopen().unwrap();
        let shared = media.shared.clone();
        let writer = tokio::spawn(async move { download(response, file, &shared).await });
        tx.send(Ok::<_, io::Error>(
            &b"\0\0\0\x08ftyp\0\0\0\x08moov\0\0\0\x10mdatdata"[..],
        ))
        .await
        .unwrap();
        let first = tokio::task::spawn_blocking(move || {
            let (request, _) = oneshot::channel();
            assert_eq!(index_end(&mut video, request).unwrap(), 16);
            video.seek(SeekFrom::End(-8)).unwrap();
            let mut bytes = [0; 4];
            audio.read_exact(&mut bytes).unwrap();
            assert_eq!(bytes, [0, 0, 0, 8]);
            video.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"data");
        });
        tokio::time::timeout(Duration::from_secs(2), first)
            .await
            .unwrap()
            .unwrap();
        assert!(media.complete_path().is_none());
        drop(tx);
        assert!(writer.await.unwrap().is_err());
    }

    #[test]
    fn cancelling_pending_read_does_not_cancel_the_new_seek() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"head").unwrap();
        let media = Media::new(file, 8, false);
        media.shared.state.lock().unwrap().prefix = 4;
        let mut old = media.reader().unwrap();
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            old.seek(SeekFrom::Start(4)).unwrap();
            tx.send(()).unwrap();
            old.read_exact(&mut [0; 1])
        });
        rx.recv().unwrap();
        media.cancel_readers();
        assert_eq!(
            worker.join().unwrap().unwrap_err().kind(),
            io::ErrorKind::Other
        );
        let mut bytes = [0; 4];
        media.reader().unwrap().read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"head");
    }

    #[test]
    fn tail_index_is_readable_without_marking_the_gap_complete() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"\0\x04\0\0mdat").unwrap();
        let media = Media::new(file, 262_152, false);
        let mut reader = media.reader().unwrap();
        let (tx, rx) = oneshot::channel();
        {
            let mut state = media.shared.state.lock().unwrap();
            state.prefix = 8;
            state.tail = Some((262_144, b"\0\0\0\x08moov".to_vec()));
        }
        assert_eq!(index_end(&mut reader, tx).unwrap(), 262_152);
        assert_eq!(rx.blocking_recv().unwrap(), 131_072);
        assert!(media.complete_path().is_none());
    }
}
