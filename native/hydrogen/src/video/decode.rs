use crate::Result;
use egui::{Color32, ColorImage};
use mp4::{Mp4Reader, Mp4Track, TrackType};
use rusty_h264_common::YuvFrame;
use rusty_h264_decoder::Decoder;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
    sync::mpsc,
};

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

pub(crate) struct Picture {
    pub ms: u64,
    pub image: ColorImage,
}

impl Picture {
    pub(crate) fn upload(self, ctx: &egui::Context, texture: &mut Option<egui::TextureHandle>) {
        let options = egui::TextureOptions::LINEAR;
        match texture {
            Some(current) if current.size() == self.image.size => {
                current.set_partial([0, 0], self.image, options);
            }
            Some(current) => current.set(self.image, options),
            None => *texture = Some(ctx.load_texture("video", self.image, options)),
        }
    }
}

pub(crate) struct Movie {
    reader: Mp4Reader<BufReader<Box<dyn ReadSeek + Send>>>,
    id: u32,
    count: u32,
    prefix: Vec<u8>,
    length_bytes: usize,
    times: Vec<u64>,
    pub duration: u64,
    pub height: u16,
    pub audio: bool,
}

fn timestamps(track: &Mp4Track, count: u32) -> Result<Vec<u64>> {
    let table = &track.trak.mdia.minf.stbl;
    let scale = track.timescale() as u64;
    if scale == 0 || count == 0 || count > 2_000_000 || !track.trafs.is_empty() {
        return Err("不支持该 MP4 时间表".into());
    }
    if table.stsz.sample_size > 32 * 1024 * 1024
        || table
            .stsz
            .sample_sizes
            .iter()
            .any(|&n| n > 32 * 1024 * 1024)
    {
        return Err("视频帧过大".into());
    }
    let mut offsets = table
        .ctts
        .iter()
        .flat_map(|ctts| &ctts.entries)
        .flat_map(|e| std::iter::repeat_n(e.sample_offset as i64, e.sample_count as usize));
    let mut times = Vec::with_capacity(count as usize);
    let mut elapsed = 0i64;
    for entry in &table.stts.entries {
        if times.len() + entry.sample_count as usize > count as usize {
            return Err("MP4 样本数量错误".into());
        }
        for _ in 0..entry.sample_count {
            times.push(elapsed + offsets.next().unwrap_or_default());
            elapsed += entry.sample_delta as i64;
        }
    }
    if times.len() != count as usize || elapsed == 0 {
        return Err("缺少视频时间戳".into());
    }
    let origin = *times.iter().min().ok_or("视频轨道为空")?;
    Ok(times
        .into_iter()
        .map(|ts| (ts - origin) as u64 * 1000 / scale)
        .collect())
}

fn append_nals(mut sample: &[u8], width: usize, out: &mut Vec<u8>) -> Result<()> {
    while !sample.is_empty() {
        let (len, data) = sample
            .split_at_checked(width)
            .ok_or("不完整的 AVC 长度字段")?;
        let size = len.iter().fold(0usize, |n, &v| n * 256 + v as usize);
        let (nal, rest) = data
            .split_at_checked(size)
            .filter(|(nal, _)| !nal.is_empty())
            .ok_or("不完整的 AVC 画面")?;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
        sample = rest;
    }
    Ok(())
}

fn rgb(frame: &YuvFrame) -> Result<ColorImage> {
    let (w, h) = (frame.width, frame.height);
    if w % 2 != 0 || h % 2 != 0 || !frame.is_valid() || w == 0 || h == 0 {
        return Err("不支持的视频色彩格式".into());
    }
    let mut pixels = Vec::with_capacity(w * h);
    let hd = h >= 720;
    let (red, gu, gv, blue) = if hd {
        (459, 55, 136, 541)
    } else {
        (409, 100, 208, 516)
    };
    let byte = |value: i32| (value >> 8).clamp(0, 255) as u8;
    // 4:2:0 同一对像素共用色度。按输出顺序直接填充，避免先清空整帧再覆盖。
    for (row, luma) in frame.y.chunks_exact(w).enumerate() {
        let start = row / 2 * (w / 2);
        let u = &frame.u[start..start + w / 2];
        let v = &frame.v[start..start + w / 2];
        for ((pair, &u), &v) in luma.as_chunks::<2>().0.iter().zip(u).zip(v) {
            let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
            let (r, g, b) = (red * v, -gu * u - gv * v, blue * u);
            let pixel = |y: u8| {
                let l = 298 * (i32::from(y) - 16) + 128;
                Color32::from_rgb(byte(l + r), byte(l + g), byte(l + b))
            };
            pixels.extend_from_slice(&[pixel(pair[0]), pixel(pair[1])]);
        }
    }
    Ok(ColorImage::new([w, h], pixels))
}

impl Movie {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        Self::open_reader(file, size)
    }

    pub(super) fn open_reader(input: impl Read + Seek + Send + 'static, size: u64) -> Result<Self> {
        let reader: Box<dyn ReadSeek + Send> = Box::new(input);
        let reader = Mp4Reader::read_header(BufReader::new(reader), size)
            .map_err(|e| format!("无法读取 MP4：{e}"))?;
        let track = reader
            .tracks()
            .values()
            .find(|t| matches!(t.track_type(), Ok(TrackType::Video)))
            .ok_or("没有视频轨道")?;
        let avc = track
            .trak
            .mdia
            .minf
            .stbl
            .stsd
            .avc1
            .as_ref()
            .ok_or("仅支持 H.264 格式的 MP4 视频")?;
        if avc.width == 0 || avc.height == 0 || avc.width as u32 * avc.height as u32 > 4096 * 2160 {
            return Err("不支持的视频尺寸".into());
        }
        let length_bytes = 1 + (avc.avcc.length_size_minus_one & 3) as usize;
        let mut prefix = Vec::new();
        for nal in avc
            .avcc
            .sequence_parameter_sets
            .iter()
            .chain(&avc.avcc.picture_parameter_sets)
        {
            prefix.extend_from_slice(&[0, 0, 0, 1]);
            prefix.extend_from_slice(&nal.bytes);
        }
        let count = track.sample_count();
        let times = timestamps(track, count)?;
        let duration =
            track.trak.mdia.mdhd.duration.saturating_mul(1000) / track.timescale() as u64;
        if duration == 0 {
            return Err("无法读取视频时长".into());
        }
        let audio = reader
            .tracks()
            .values()
            .any(|t| matches!(t.track_type(), Ok(TrackType::Audio)));
        Ok(Self {
            id: track.track_id(),
            height: avc.height,
            count,
            prefix,
            length_bytes,
            times,
            duration,
            audio,
            reader,
        })
    }
    // 从目标之前的同步样本解码，按合成时间重排 B 帧；有界通道在关闭接收端时中止。
    pub fn frames(mut self, from: u64, tx: &mpsc::SyncSender<Result<Picture>>) -> Result<()> {
        let keys = self.reader.tracks()[&self.id]
            .trak
            .mdia
            .minf
            .stbl
            .stss
            .as_ref();
        let start = keys
            .and_then(|s| {
                s.entries
                    .iter()
                    .rev()
                    .copied()
                    .find(|&i| i > 0 && i <= self.count && self.times[i as usize - 1] <= from)
            })
            .unwrap_or(1);
        let mut order = (start..=self.count).collect::<Vec<_>>();
        order.sort_unstable_by_key(|i| (self.times[*i as usize - 1], *i));
        let mut order = order.into_iter().peekable();
        let mut waiting = BTreeMap::new();
        let mut decoder = Decoder::new();
        let mut unit = self.prefix;
        for sample_id in start..=self.count {
            let sample = self
                .reader
                .read_sample(self.id, sample_id)
                .map_err(|e| format!("读取视频帧失败：{e}"))?
                .ok_or("视频不完整")?;
            append_nals(&sample.bytes, self.length_bytes, &mut unit)?;
            let frame = decoder
                .decode(&unit)
                .map_err(|e| format!("H.264 解码失败：{e:?}"))?
                .ok_or("缺少视频画面")?;
            unit.clear();
            waiting.insert(sample_id, frame);
            if waiting.len() > 18 {
                return Err("视频帧重排超出范围".into());
            }
            while let Some(&next) = order.peek() {
                let Some(frame) = waiting.remove(&next) else {
                    break;
                };
                order.next();
                let ms = self.times[next as usize - 1];
                if order
                    .peek()
                    .is_none_or(|&n| self.times[n as usize - 1] > from)
                {
                    let image = rgb(&frame)?;
                    if tx.send(Ok(Picture { ms, image })).is_err() {
                        return Ok(());
                    }
                }
                decoder.recycle_frame(frame);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_nal_boundaries_and_rejects_truncated_units() {
        let mut out = Vec::new();
        append_nals(&[0, 2, 0x65, 7, 0, 1, 0x41], 2, &mut out).unwrap();
        assert_eq!(out, [0, 0, 0, 1, 0x65, 7, 0, 0, 0, 1, 0x41]);
        assert!(append_nals(&[0, 0, 0, 9, 5], 4, &mut out).is_err());
        assert!(append_nals(&[0], 2, &mut out).is_err());
    }
    #[test]
    fn color_pairs_preserve_both_chroma_planes_and_the_hd_matrix() {
        for (height, expected) in [(2, [255, 0, 0]), (720, [255, 24, 0])] {
            let mut frame = YuvFrame::black(4, height);
            frame.y[..8].fill(81);
            frame.u[0] = 90;
            frame.v[0] = 240;
            let picture = rgb(&frame).unwrap();
            for y in 0..2 {
                for x in 0..2 {
                    assert_eq!(picture[(x, y)].to_array()[..3], expected);
                    assert_eq!(picture[(x + 2, y)], Color32::from_gray(76));
                }
            }
            frame.u.pop();
            assert!(rgb(&frame).is_err());
        }
    }

    #[test]
    fn limited_range_yuv_produces_black_and_white() {
        let mut frame = YuvFrame::black(2, 2);
        frame.y = vec![16, 235, 16, 235];
        let image = rgb(&frame).unwrap();
        assert_eq!(image[(0, 0)], Color32::BLACK);
        assert_eq!(image[(1, 1)], Color32::WHITE);
    }
}
