use crate::{Result, Track};
use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    picture::{MimeType, Picture, PictureInformation, PictureType},
    probe::Probe,
    tag::{ItemKey, Tag, TagExt},
};
use reqwest::{redirect, Client, Response, StatusCode, Url};
use std::{
    fs::File,
    future::Future,
    io::{self, BufReader, Cursor, Read, Seek},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::{
    io::{AsyncWrite, AsyncWriteExt, BufWriter},
    sync::watch,
    task::spawn_blocking,
    time::timeout,
};

const MIB: u64 = 1024 * 1024;
#[cfg(feature = "desktop")]
pub(crate) const VIDEO_LIMIT: u64 = 1024 * MIB;
const DOWNLOAD_LIMIT: u64 = 512 * MIB;
const PLAYBACK_LIMIT: u64 = 256 * MIB;
const COVER_LIMIT: u64 = 8 * MIB;
const CANCELLED: &str = "下载已取消";

#[derive(Clone, Default)]
pub struct DownloadOptions {
    pub cover: bool,
    pub info: bool,
    pub lyrics: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Running,
    Paused,
    Cancelled,
}

/// 每个任务使用独立的控制器，取消后不能通过恢复操作重新启动。
#[derive(Clone)]
pub struct Downloader {
    control: watch::Sender<State>,
}

impl Default for Downloader {
    fn default() -> Self {
        Self::new()
    }
}

impl Downloader {
    pub fn new() -> Self {
        Self {
            control: watch::channel(State::Running).0,
        }
    }

    fn set(&self, next: State) {
        self.control.send_if_modified(|state| {
            if *state == State::Cancelled || *state == next {
                return false;
            }
            *state = next;
            true
        });
    }

    pub fn pause(&self) {
        self.set(State::Paused);
    }

    pub fn resume(&self) {
        self.set(State::Running);
    }

    pub fn cancel(&self) {
        self.set(State::Cancelled);
    }

    pub async fn download(
        &self,
        url: &str,
        folder: &Path,
        track: &Track,
        options: DownloadOptions,
        progress: impl Fn(u8) + Send + Sync + 'static,
    ) -> Result<PathBuf> {
        let mut state = self.control.subscribe();
        ready(&mut state).await?;
        let url = media_url(url, false)?;
        let cover_url = (options.cover && !track.cover.is_empty())
            .then(|| media_url(&track.cover, true))
            .transpose()?;
        let fields = tag_fields(track, options)?;
        if folder.as_os_str().is_empty() {
            return Err("请选择下载目录".into());
        }
        let title = safe_title(&track.title);
        progress(0);
        let response = request(url, &mut state).await?;
        check_response(&response, DOWNLOAD_LIMIT)?;
        let directory = folder.to_owned();
        let temporary = spawn_blocking(move || {
            std::fs::create_dir_all(&directory)?;
            tempfile::Builder::new()
                .prefix(".hydrogen-")
                .suffix(".part")
                .tempfile_in(directory)
        })
        .await
        .map_err(|_| "创建下载任务失败")?
        .map_err(file_error)?;
        let (file, path) = temporary.into_parts();
        let mut output = BufWriter::with_capacity(128 * 1024, tokio::fs::File::from_std(file));
        transfer(
            response,
            &mut output,
            DOWNLOAD_LIMIT,
            &mut state,
            Some(&progress),
        )
        .await?;
        let file = output.into_inner().into_std().await;
        let mut temporary = NamedTempFile::from_parts(file, path);
        let cover = match cover_url {
            Some(url) => Some(fetch_bytes(url, COVER_LIMIT, &mut state).await?),
            None => None,
        };
        ready(&mut state).await?;
        let prepare = spawn_blocking(move || {
            let file = temporary.as_file_mut();
            let extension = prepare_audio(file, fields, cover)?;
            file.sync_all().map_err(file_error)?;
            Ok::<_, String>((temporary, extension))
        });
        // 阻塞线程只能修改临时文件；任务取消或被丢弃后不能在后台提交。
        let (temporary, extension) = tokio::select! {
            biased;
            _ = state.wait_for(|s| *s == State::Cancelled) => return Err(CANCELLED.into()),
            result = prepare => result.map_err(|_| "处理音频文件失败")??,
        };
        let path = {
            let guard = state
                .wait_for(|s| *s != State::Paused)
                .await
                .map_err(|_| CANCELLED)?;
            if *guard == State::Cancelled {
                return Err(CANCELLED.into());
            }
            persist(temporary, folder, &title, extension)?
        };
        progress(100);
        Ok(path)
    }
}

fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url
            .domain()
            .and_then(|host| host.strip_suffix(".music.126.net"))
            .is_some_and(|prefix| {
                prefix.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            })
}

fn media_url(raw: &str, cover: bool) -> Result<Url> {
    if raw.len() > 8192 || raw.bytes().any(|b| b.is_ascii_control() || b == b'\\') {
        return Err("无效的媒体地址".into());
    }
    let mut url = Url::parse(raw).map_err(|_| "无效的媒体地址")?;
    // 旧专辑数据可能含 HTTP 链接，只升级初始封面地址，绝不通过 HTTP 发送请求。
    if cover && url.scheme() == "http" && url.port().is_none() {
        url.set_scheme("https").map_err(|_| "无效的封面地址")?;
    }
    if !trusted(&url) {
        return Err("仅支持网易云音乐 CDN 的 HTTPS 地址".into());
    }
    Ok(url)
}

pub(crate) fn validate_url(url: &str, cover: bool) -> Result<()> {
    media_url(url, cover).map(|_| ())
}

fn client() -> Result<&'static Client> {
    static CLIENT: LazyLock<Result<Client>> = LazyLock::new(|| {
        Client::builder()
            .https_only(true)
            .no_proxy()
            .referer(false)
            .connect_timeout(Duration::from_secs(10))
            .redirect(redirect::Policy::custom(|attempt| {
                if attempt.previous().len() > 4 || !trusted(attempt.url()) {
                    attempt.error("不安全的媒体重定向")
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .map_err(|_| "初始化媒体连接失败".into())
    });
    CLIENT.as_ref().map_err(Clone::clone)
}

async fn ready(state: &mut watch::Receiver<State>) -> Result<()> {
    let current = state
        .wait_for(|s| *s != State::Paused)
        .await
        .map_err(|_| CANCELLED)?;
    if *current == State::Cancelled {
        return Err(CANCELLED.into());
    }
    Ok(())
}

// 暂停时不再轮询请求，也不消耗读取超时；恢复时继续同一个请求，不重复写入数据。
async fn receive<T>(
    state: &mut watch::Receiver<State>,
    operation: impl Future<Output = reqwest::Result<T>>,
) -> Result<T> {
    tokio::pin!(operation);
    loop {
        ready(state).await?;
        tokio::select! {
            biased;
            _ = state.changed() => continue,
            result = timeout(Duration::from_secs(30), &mut operation) => {
                return result.map_err(|_| "媒体请求超时")?
                    .map_err(|e| format!("媒体请求失败：{}", e.without_url()));
            }
        }
    }
}

async fn request(url: Url, state: &mut watch::Receiver<State>) -> Result<Response> {
    receive(state, client()?.get(url).send()).await
}

pub(crate) fn check_response(response: &Response, limit: u64) -> Result<()> {
    if response.status() != StatusCode::OK {
        return Err(format!("媒体请求失败：HTTP {}", response.status()));
    }
    if response
        .content_length()
        .is_some_and(|length| length > limit)
    {
        return Err("媒体文件过大".into());
    }
    Ok(())
}

async fn transfer(
    mut response: Response,
    output: &mut (impl AsyncWrite + Unpin),
    limit: u64,
    state: &mut watch::Receiver<State>,
    progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<()> {
    let total = response.content_length();
    let mut written = 0u64;
    let mut last = 0;
    while let Some(chunk) = receive(state, response.chunk()).await? {
        if chunk.len() as u64 > limit - written {
            return Err("媒体文件过大".into());
        }
        output.write_all(&chunk).await.map_err(file_error)?;
        written += chunk.len() as u64;
        if let (Some(total), Some(progress)) = (total.filter(|n| *n > 0), progress) {
            let percent = (written * 100 / total).min(99) as u8;
            if percent > last {
                last = percent;
                progress(percent);
            }
        }
    }
    if written == 0 || total.is_some_and(|expected| expected != written) {
        return Err("媒体文件为空或不完整".into());
    }
    output.flush().await.map_err(file_error)
}

#[cfg(feature = "desktop")]
pub(crate) async fn video_file(
    response: Response,
    folder: Option<&Path>,
    progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<NamedTempFile> {
    check_response(&response, VIDEO_LIMIT)?;
    let mut temp = tempfile::Builder::new();
    temp.prefix(".hydrogen-")
        .suffix(if folder.is_some() { ".part" } else { ".mp4" });
    let file = match folder {
        Some(path) => temp.tempfile_in(path),
        None => temp.tempfile(),
    }
    .map_err(file_error)?;
    let (file, path) = file.into_parts();
    let mut output = BufWriter::with_capacity(128 * 1024, tokio::fs::File::from_std(file));
    let (_control, mut state) = watch::channel(State::Running);
    transfer(response, &mut output, VIDEO_LIMIT, &mut state, progress).await?;
    Ok(NamedTempFile::from_parts(
        output.into_inner().into_std().await,
        path,
    ))
}

async fn fetch_bytes(url: Url, limit: u64, state: &mut watch::Receiver<State>) -> Result<Vec<u8>> {
    let response = request(url, state).await?;
    check_response(&response, limit)?;
    let mut bytes = Vec::with_capacity(response.content_length().unwrap_or(0) as usize);
    transfer(response, &mut bytes, limit, state, None).await?;
    Ok(bytes)
}

#[cfg(feature = "desktop")]
pub(crate) async fn cover_bytes(url: &str) -> Result<Vec<u8>> {
    let url = media_url(url, true)?;
    let (_control, mut state) = watch::channel(State::Running);
    fetch_bytes(url, COVER_LIMIT, &mut state).await
}

pub async fn audio_bytes(url: &str) -> Result<Vec<u8>> {
    let url = media_url(url, false)?;
    let (_control, mut state) = watch::channel(State::Running);
    let bytes = fetch_bytes(url, PLAYBACK_LIMIT, &mut state).await?;
    spawn_blocking(move || {
        inspect(Cursor::new(&bytes), false)?;
        Ok(bytes)
    })
    .await
    .map_err(|_| "读取音频失败")?
}

fn file_error(e: io::Error) -> String {
    format!("下载文件读写失败：{e}")
}

fn safe_title(title: &str) -> String {
    let mut name = String::new();
    for c in title.trim_start_matches([' ', '.']).chars() {
        let c = if c.is_control()
            || matches!(c,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            ) {
            '_'
        } else {
            c
        };
        if name.len() + c.len_utf8() > 180 {
            break;
        }
        name.push(c);
    }
    name.truncate(name.trim_end_matches([' ', '.']).len());
    if name.is_empty() {
        return "未命名".into();
    }
    // Windows 即使附带扩展名也会把这些文件名当成设备。
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        name.insert(0, '_');
    }
    name
}

fn persist(mut file: NamedTempFile, folder: &Path, name: &str, extension: &str) -> Result<PathBuf> {
    for index in 0..1000 {
        let path = folder.join(if index == 0 {
            format!("{name}.{extension}")
        } else {
            format!("{name} ({index}).{extension}")
        });
        match file.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => file = e.file,
            Err(e) => return Err(file_error(e.error)),
        }
    }
    Err("下载目录中同名文件过多".into())
}

fn inspect(reader: impl Read + Seek, tags: bool) -> Result<(TaggedFile, &'static str)> {
    let audio = Probe::new(reader)
        .options(ParseOptions::new().read_tags(tags).read_cover_art(tags))
        .guess_file_type()
        .map_err(file_error)?
        .read()
        .map_err(|_| "无法识别音频文件")?;
    let extension = match audio.file_type() {
        FileType::Mpeg => "mp3",
        FileType::Flac => "flac",
        FileType::Mp4 => "m4a",
        FileType::Aac => "aac",
        FileType::Wav => "wav",
        FileType::Vorbis => "ogg",
        FileType::Opus => "opus",
        FileType::Ape => "ape",
        _ => return Err("不支持的音频格式".into()),
    };
    if audio.properties().duration().is_zero() || audio.properties().sample_rate().unwrap_or(0) == 0
    {
        return Err("音频数据无效".into());
    }
    Ok((audio, extension))
}

fn tag_fields(track: &Track, options: DownloadOptions) -> Result<Vec<(ItemKey, String)>> {
    let mut size = options.lyrics.as_ref().map_or(0, String::len);
    if options.info {
        size += track.title.len()
            + track.album.len()
            + track.artists.iter().map(String::len).sum::<usize>()
            + track.artists.len().saturating_sub(1) * 3;
    }
    if size > MIB as usize {
        return Err("歌曲信息或歌词过长".into());
    }
    let mut fields = Vec::new();
    if options.info {
        if !track.title.is_empty() {
            fields.push((ItemKey::TrackTitle, track.title.clone()));
        }
        if !track.artists.is_empty() {
            fields.push((ItemKey::TrackArtist, track.artist()));
        }
        if !track.album.is_empty() {
            fields.push((ItemKey::AlbumTitle, track.album.clone()));
        }
    }
    if let Some(lyrics) = options.lyrics.filter(|text| !text.is_empty()) {
        fields.push((ItemKey::Lyrics, lyrics));
    }
    Ok(fields)
}

fn picture(bytes: Vec<u8>) -> Result<Picture> {
    let (mime, dimensions) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        (MimeType::Png, PictureInformation::from_png(&bytes))
    } else {
        (MimeType::Jpeg, PictureInformation::from_jpeg(&bytes))
    };
    let dimensions = dimensions.map_err(|_| "封面不是有效的 PNG 或 JPEG 图片")?;
    if !(1..=64_000_000).contains(&(u64::from(dimensions.width) * u64::from(dimensions.height))) {
        return Err("封面尺寸无效".into());
    }
    Ok(Picture::new_unchecked(
        PictureType::CoverFront,
        Some(mime),
        None,
        bytes,
    ))
}

fn prepare_audio(
    file: &mut File,
    mut fields: Vec<(ItemKey, String)>,
    cover: Option<Vec<u8>>,
) -> Result<&'static str> {
    file.rewind().map_err(file_error)?;
    let edit = !fields.is_empty() || cover.is_some();
    let (mut audio, extension) = inspect(BufReader::new(&mut *file), edit)?;
    if !edit {
        return Ok(extension);
    }
    let kind = audio.primary_tag_type();
    let mut tag = audio.remove(kind).unwrap_or_else(|| Tag::new(kind));
    for (key, value) in &mut fields {
        if !tag.insert_text(key.clone(), std::mem::take(value)) {
            return Err("此音频格式不支持所选歌曲信息".into());
        }
    }
    let has_cover = cover.is_some();
    if let Some(bytes) = cover {
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(picture(bytes)?);
    }
    file.rewind().map_err(file_error)?;
    tag.save_to(file, WriteOptions::default())
        .map_err(|e| format!("写入歌曲信息失败：{e}"))?;
    file.rewind().map_err(file_error)?;
    let (saved, saved_ext) = inspect(BufReader::new(file), true)?;
    let actual = saved.primary_tag().ok_or("歌曲信息未保存")?;
    if extension != saved_ext
        || fields
            .iter()
            .any(|(key, _)| actual.get_string(key) != tag.get_string(key))
    {
        return Err("歌曲信息校验失败".into());
    }
    // MP4 的封面不保留 PictureType，按原始图像字节校验。
    if has_cover {
        let expected = tag
            .get_picture_type(PictureType::CoverFront)
            .ok_or("封面未保存")?;
        if !actual
            .pictures()
            .iter()
            .any(|p| p.data() == expected.data())
        {
            return Err("封面校验失败".into());
        }
    }
    Ok(extension)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn validates_cdn_boundary_and_never_follows_http() {
        assert!(validate_url("https://m801.music.126.net/a.mp3?x=abc", false).is_ok());
        let old_cover = "http://p3.music.126.net/cover.jpg";
        assert_eq!(media_url(old_cover, true).unwrap().scheme(), "https");
        for url in [
            old_cover,
            "https://music.126.net.evil.example/a",
            "https://notmusic.126.net/a",
            "https://p3.music.126.net@localhost/a",
            "https://name:pass@p3.music.126.net/a",
            "https://p3.music.126.net:8443/a",
            "https://127.0.0.1/a",
            "file:///a.mp3",
        ] {
            assert!(validate_url(url, false).is_err());
            assert!(!trusted(&Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn sanitizes_paths_devices_and_multibyte_names() {
        assert_eq!(safe_title(".. /a\\b:?. "), "_a_b__");
        assert_eq!(safe_title("..."), "未命名");
        assert_eq!(safe_title("lPt².txt"), "_lPt².txt");
        assert_eq!(safe_title("con .txt"), "_con .txt");
        assert_eq!(safe_title(&"歌".repeat(100)), "歌".repeat(60));
    }

    #[tokio::test]
    async fn paused_tasks_wait_and_cancellation_is_terminal() {
        let control = Downloader::new();
        let mut state = control.control.subscribe();
        control.pause();
        tokio::select! {
            biased;
            _ = ready(&mut state) => panic!("暂停中不应继续下载"),
            _ = std::future::ready(()) => (),
        }
        control.resume();
        ready(&mut state).await.unwrap();
        let other = control.clone();
        let pending = receive(&mut state, std::future::pending::<reqwest::Result<()>>());
        let (result, _) = tokio::join!(pending, async {
            other.pause();
            other.cancel();
            other.resume();
        });
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert_eq!(
            ready(&mut control.control.subscribe()).await.unwrap_err(),
            CANCELLED
        );
    }

    #[tokio::test]
    async fn bounds_chunked_body_before_writing_excess_data() {
        let chunks = [Ok::<_, io::Error>("abc"), Ok("de")];
        let body = reqwest::Body::wrap_stream(tokio_stream::iter(chunks));
        let response = axum::http::Response::new(body).into();
        let (_control, mut state) = watch::channel(State::Running);
        let mut output = Vec::new();
        let result = transfer(response, &mut output, 4, &mut state, None).await;
        assert!(result.is_err());
        assert_eq!(output, b"abc");
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn incomplete_video_cache_does_not_replace_a_saved_file() {
        let folder = tempfile::tempdir().unwrap();
        let existing = folder.path().join("movie.mp4");
        std::fs::write(&existing, b"original").unwrap();
        let chunks = [Ok("ab"), Err(io::Error::from(io::ErrorKind::UnexpectedEof))];
        let broken = reqwest::Body::wrap_stream(tokio_stream::iter(chunks));
        let response = axum::http::Response::new(broken).into();
        assert!(video_file(response, Some(folder.path()), None)
            .await
            .is_err());
        let response = axum::http::Response::new(reqwest::Body::from("abcd")).into();
        let bytes = video_file(response, Some(folder.path()), None)
            .await
            .unwrap();
        assert_eq!(std::fs::read(bytes.path()).unwrap(), b"abcd");
        drop(bytes);
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_non_audio_responses_and_invalid_covers() {
        assert!(inspect(Cursor::new(b"<html>not music</html>"), false).is_err());
        assert!(picture(b"<html>not artwork</html>".to_vec()).is_err());
    }
    #[test]
    fn verifies_wave_tags_and_never_replaces_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("一.wav");
        std::fs::write(&original, b"keep").unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        // 100 ms, 8 kHz, 单声道无符号 PCM。
        file.write_all(b"RIFF\x44\x03\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x20\x03\0\0").unwrap();
        file.write_all(&[128; 800]).unwrap();
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x04\0\0\0\xb5\x1c\x0c\x02\0\0\0\x0bIDATx\xdac\xfc\xff\x1f\0\x03\x03\x02\0\xee\xd9\x9b\x14\0\0\0\0IEND\xaeB`\x82";
        let track = Track {
            title: "一".into(),
            artists: vec!["甲".into(), "乙".into()],
            album: "唱片".into(),
            ..Track::default()
        };
        let options = DownloadOptions {
            info: true,
            cover: true,
            lyrics: Some("[00:00.00]歌词".into()),
        };
        let fields = tag_fields(&track, options).unwrap();
        let ext = prepare_audio(file.as_file_mut(), fields, Some(png.to_vec())).unwrap();
        let path = persist(file, dir.path(), &track.title, ext).unwrap();
        assert_eq!(path, dir.path().join("一 (1).wav"));
        assert_eq!(std::fs::read(original).unwrap(), b"keep");
        let saved = lofty::read_from_path(path).unwrap();
        let tag = saved.primary_tag().unwrap();
        assert_eq!(tag.get_string(&ItemKey::TrackTitle), Some("一"));
        assert_eq!(tag.get_string(&ItemKey::TrackArtist), Some("甲 / 乙"));
        assert_eq!(tag.get_string(&ItemKey::AlbumTitle), Some("唱片"));
        assert_eq!(tag.get_string(&ItemKey::Lyrics), Some("[00:00.00]歌词"));
        assert_eq!(tag.pictures()[0].data(), png);
    }
}
