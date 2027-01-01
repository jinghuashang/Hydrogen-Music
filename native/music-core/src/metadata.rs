//! 只读取曲库列表需要的字段；不能与 music-metadata 11.16.1 对齐时交回 JS。
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Default)]
pub struct Metadata {
    pub title: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub albumartist: Option<String>,
    pub date: Option<String>,
    pub genre: Option<Vec<String>>,
    pub year: Option<i32>,
    pub bitrate: f64,
    pub bits_per_sample: u32,
    pub container: String,
    pub duration: f64,
    pub sample_rate: u32,
}

// 限制单文件的读取、分配和去重成本。每种格式至多接受一个文本标签块。
const MAX_TAG_BYTES: u32 = 64 * 1024;
const MAX_TAGS: u32 = 256;
const MAX_CHUNKS: usize = 128;

pub fn read(path: &Path) -> Option<Metadata> {
    let ext = path.extension()?.to_str()?;
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut reader = BufReader::with_capacity(1024, file);
    if ext.eq_ignore_ascii_case("flac") {
        flac(&mut reader, size)
    } else if ext.eq_ignore_ascii_case("wav") {
        wave(&mut reader, size)
    } else {
        None
    }
}

fn bytes<const N: usize>(reader: &mut impl Read) -> Option<[u8; N]> {
    let mut buf = [0; N];
    reader.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn tag_block(reader: &mut impl Read, size: u32) -> Option<Vec<u8>> {
    if size > MAX_TAG_BYTES {
        return None;
    }
    let mut buf = vec![0; size as usize];
    reader.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn field<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = u32::from_le_bytes(bytes(data)?) as usize;
    let (value, rest) = data.split_at_checked(len)?;
    *data = rest;
    Some(value)
}

fn once(slot: &mut Option<String>, value: String) -> Option<()> {
    slot.replace(value).is_none().then_some(())
}

fn append(slot: &mut Option<Vec<String>>, value: String) {
    let values = slot.get_or_insert_with(Vec::new);
    if !values.contains(&value) {
        values.push(value);
    }
}

fn date(meta: &mut Metadata, value: String) -> Option<()> {
    // JS 只对日期的前四个字符做 parseInt；非标准日期不猜测年份。
    let prefix = value.get(..4)?;
    if meta.year.is_some() || !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    meta.year = Some(prefix.parse().ok()?);
    meta.date = Some(value);
    Some(())
}

fn flac<R: Read + Seek>(reader: &mut BufReader<R>, size: u64) -> Option<Metadata> {
    let header = bytes::<42>(reader)?;
    if &header[..4] != b"fLaC" || header[4] & 0x7f != 0 || header[5..8] != [0, 0, 34] {
        return None;
    }
    // STREAMINFO 的连续 64 位：采样率 20、声道 3、位深 5、总样本数 36。
    let packed = u64::from_be_bytes(header[18..26].try_into().ok()?);
    let rate = (packed >> 44) as u32;
    let bits = ((packed >> 36) & 31) as u32 + 1;
    let samples = packed & ((1 << 36) - 1);
    // JS 解析器用有符号 32 位移位，超长录音需由原解析器处理。
    if rate == 0 || bits < 4 || samples == 0 || samples > i32::MAX as u64 {
        return None;
    }
    let mut meta = Metadata {
        sample_rate: rate,
        bits_per_sample: bits,
        duration: samples as f64 / f64::from(rate),
        container: "FLAC".into(),
        ..Metadata::default()
    };
    let mut remaining = size.checked_sub(header.len() as u64)?;
    let mut last = header[4] & 0x80 != 0;
    let mut comments = false;
    for _ in 0..MAX_CHUNKS {
        if last {
            break;
        }
        let [id, a, b, c] = bytes::<4>(reader)?;
        let len = u32::from_be_bytes([0, a, b, c]);
        remaining = remaining.checked_sub(4 + u64::from(len))?;
        match id & 0x7f {
            1 | 2 | 3 | 5 => reader.seek_relative(i64::from(len)).ok()?,
            4 if !comments => {
                vorbis(&tag_block(reader, len)?, &mut meta)?;
                comments = true;
            }
            6 => skip_picture(reader, len)?,
            _ => return None,
        }
        last = id & 0x80 != 0;
    }
    if !last || remaining == 0 {
        return None;
    }
    // 即使有 Vorbis，文件尾的 ID3v1 / APEv2 也可能补充或覆盖字段。
    let mut tail = [0; 128];
    let len = size.min(128) as usize;
    reader.seek(SeekFrom::Start(size - len as u64)).ok()?;
    reader.read_exact(&mut tail[128 - len..]).ok()?;
    if tail.starts_with(b"TAG") || tail[96..].starts_with(b"APETAGEX") {
        return None;
    }
    meta.bitrate = 8.0 * remaining as f64 / meta.duration;
    Some(meta)
}

// 校验 PICTURE 内部长度，跳过 MIME、描述和图片正文，不把封面载入内存。
fn skip_picture<R: Read + Seek>(reader: &mut BufReader<R>, len: u32) -> Option<()> {
    let payload = len.checked_sub(32)?;
    let _kind = bytes::<4>(reader)?;
    let mime = u32::from_be_bytes(bytes(reader)?);
    if mime == 0 {
        return None;
    }
    let rest = payload.checked_sub(mime)?;
    reader.seek_relative(i64::from(mime)).ok()?;
    let description = u32::from_be_bytes(bytes(reader)?);
    let image = rest.checked_sub(description)?;
    reader.seek_relative(i64::from(description) + 16).ok()?;
    if u32::from_be_bytes(bytes(reader)?) != image {
        return None;
    }
    reader.seek_relative(i64::from(image)).ok()
}

fn vorbis(mut data: &[u8], meta: &mut Metadata) -> Option<()> {
    let _vendor = field(&mut data)?;
    let count = u32::from_le_bytes(bytes(&mut data)?);
    if count > MAX_TAGS {
        return None;
    }
    let mut plural = None;
    for _ in 0..count {
        let tag = std::str::from_utf8(field(&mut data)?).ok()?;
        let (key, value) = tag.split_once('=')?;
        if !key.is_ascii() {
            return None;
        }
        if key.eq_ignore_ascii_case("TITLE") {
            once(&mut meta.title, value.into())?;
        } else if key.eq_ignore_ascii_case("ARTIST") || key.eq_ignore_ascii_case("ARTISTS") {
            // 单数与复数同时存在时，JS 会根据来源优先级合并。
            let is_plural = key.eq_ignore_ascii_case("ARTISTS");
            if *plural.get_or_insert(is_plural) != is_plural {
                return None;
            }
            append(&mut meta.artists, value.into());
        } else if key.eq_ignore_ascii_case("ALBUM") {
            once(&mut meta.album, value.into())?;
        } else if key.eq_ignore_ascii_case("ALBUMARTIST")
            || key.eq_ignore_ascii_case("ALBUM ARTIST")
        {
            once(&mut meta.albumartist, value.into())?;
        } else if key.eq_ignore_ascii_case("DATE") {
            date(meta, value.into())?;
        } else if key.eq_ignore_ascii_case("GENRE") || key.eq_ignore_ascii_case("STYLE") {
            append(&mut meta.genre, value.into());
        } else if key.eq_ignore_ascii_case("METADATA_BLOCK_PICTURE")
            || key
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("DISCOGS_"))
        {
            return None;
        }
    }
    data.is_empty().then_some(())
}

fn wave<R: Read + Seek>(reader: &mut BufReader<R>, size: u64) -> Option<Metadata> {
    if &bytes::<4>(reader)? != b"RIFF"
        || u64::from(u32::from_le_bytes(bytes(reader)?)) + 8 != size
        || &bytes::<4>(reader)? != b"WAVE"
    {
        return None;
    }
    let mut meta = Metadata {
        container: "WAVE".into(),
        ..Metadata::default()
    };
    let mut remaining = size.checked_sub(12)?;
    let mut align = None;
    let mut info = false;
    for _ in 0..MAX_CHUNKS {
        if remaining == 0 {
            break;
        }
        let id = bytes::<4>(reader)?;
        let len = u32::from_le_bytes(bytes(reader)?);
        let pad = len & 1;
        remaining = remaining.checked_sub(8 + u64::from(len) + u64::from(pad))?;
        match &id {
            b"fmt " if align.is_none() => align = Some(pcm(reader, len, &mut meta)?),
            b"LIST" if !info => {
                riff_info(&tag_block(reader, len)?, &mut meta)?;
                info = true;
            }
            b"data" if meta.duration == 0.0 && len > 0 => {
                let stride = align?;
                if !len.is_multiple_of(stride) {
                    return None;
                }
                meta.duration = f64::from(len / stride) / f64::from(meta.sample_rate);
                if remaining == 0 {
                    break;
                }
                reader.seek_relative(i64::from(len)).ok()?;
            }
            b"JUNK" | b"PAD " => reader.seek_relative(i64::from(len)).ok()?,
            // 包括 fact、CSET 和 ID3：可能改变样本数、字符集或标签优先级。
            _ => return None,
        }
        if pad != 0 {
            reader.seek_relative(1).ok()?;
        }
    }
    (remaining == 0 && meta.duration > 0.0).then_some(meta)
}

fn pcm(reader: &mut impl Read, len: u32, meta: &mut Metadata) -> Option<u32> {
    if !matches!(len, 16 | 18 | 40) {
        return None;
    }
    let format = u16::from_le_bytes(bytes(reader)?);
    let channels = u32::from(u16::from_le_bytes(bytes(reader)?));
    meta.sample_rate = u32::from_le_bytes(bytes(reader)?);
    let avg = u32::from_le_bytes(bytes(reader)?);
    let align = u32::from(u16::from_le_bytes(bytes(reader)?));
    meta.bits_per_sample = u32::from(u16::from_le_bytes(bytes(reader)?));
    match (format, len) {
        (1, 16) => (),
        (1, 18) if bytes::<2>(reader)? == [0, 0] => (),
        // FFmpeg 常将 24/32 位 PCM 写为 WAVE_FORMAT_EXTENSIBLE。
        (0xfffe, 40) => {
            let extra = bytes::<24>(reader)?;
            let pcm_guid = [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
            if extra[..2] != [22, 0] || extra[8..] != pcm_guid {
                return None;
            }
        }
        _ => return None,
    }
    if meta.sample_rate == 0
        || avg == 0
        || channels == 0
        || !matches!(meta.bits_per_sample, 8 | 16 | 24 | 32)
        || align != channels * (meta.bits_per_sample / 8)
    {
        return None;
    }
    meta.bitrate = f64::from(avg) * 8.0;
    Some(align)
}

fn riff_info(data: &[u8], meta: &mut Metadata) -> Option<()> {
    let mut data = data.strip_prefix(b"INFO")?;
    for _ in 0..MAX_TAGS {
        if data.is_empty() {
            break;
        }
        let id = bytes::<4>(&mut data)?;
        let raw = field(&mut data)?;
        data = data.get((raw.len() & 1)..)?;
        // 没有 CSET 时按 ISO-8859-1 解码，而不是猜测 UTF-8 或 Windows-1252。
        let text = || -> String {
            raw.iter()
                .copied()
                .take_while(|&b| b != 0)
                .map(char::from)
                .collect()
        };
        match &id {
            b"INAM" | b"TITL" => once(&mut meta.title, text())?,
            b"IPRD" | b"IRPD" => once(&mut meta.album, text())?,
            b"IART" => append(&mut meta.artists, text()),
            b"IGNR" | b"GNRE" => append(&mut meta.genre, text()),
            b"ICRD" => date(meta, text())?,
            b"YEAR" if meta.year.is_none() => meta.year = Some(text().parse().ok()?),
            b"YEAR" => return None,
            _ => (),
        }
    }
    data.is_empty().then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn flac_sample(tags: &[&str]) -> Vec<u8> {
        let mut file = b"fLaC\0\0\0\x22".to_vec();
        file.resize(42, 0);
        let stream = (48_000_u64 << 44) | (1 << 41) | (23 << 36) | 12_001;
        file[18..26].copy_from_slice(&stream.to_be_bytes());
        let mut comments = vec![0; 4];
        comments.extend((tags.len() as u32).to_le_bytes());
        for tag in tags {
            comments.extend((tag.len() as u32).to_le_bytes());
            comments.extend(tag.as_bytes());
        }
        file.extend((0x0400_0000 | comments.len() as u32).to_be_bytes());
        file.extend(comments);
        file.extend([0x81, 0, 0, 3, 0, 0, 0]);
        file.extend([0; 173]);
        file
    }

    fn parse_flac(file: &[u8]) -> Option<Metadata> {
        flac(&mut BufReader::new(Cursor::new(file)), file.len() as u64)
    }

    #[test]
    fn flac_excludes_all_blocks_and_preserves_distinct_credits() {
        let file = flac_sample(&[
            "title=夜=曲",
            "ARTIST=甲",
            "Artist=乙",
            "ARTIST=甲",
            "ALBUM ARTIST=组合",
            "genre=Pop",
            "STYLE=Pop",
            "DATE=2025-01-02",
            "encoder=Lavf",
        ]);
        let meta = parse_flac(&file).unwrap();
        assert_eq!(meta.duration, 12_001.0 / 48_000.0);
        assert_eq!(meta.bitrate, 173.0 * 8.0 / meta.duration);
        assert_eq!(meta.bits_per_sample, 24);
        assert_eq!(meta.title.as_deref(), Some("夜=曲"));
        assert_eq!(meta.artists.unwrap(), ["甲", "乙"]);
        assert_eq!(meta.albumartist.as_deref(), Some("组合"));
        assert_eq!(meta.genre.unwrap(), ["Pop"]);
        assert_eq!(meta.year, Some(2025));
    }

    #[test]
    fn flac_defers_ambiguous_tags_and_broken_lengths() {
        assert!(parse_flac(&flac_sample(&["ARTIST=A", "ARTISTS=B"])).is_none());
        let mut file = flac_sample(&[]);
        let footer = file.len() - 128;
        file[footer..footer + 3].copy_from_slice(b"TAG");
        assert!(parse_flac(&file).is_none());
        file[footer..footer + 3].fill(0);
        file[46..50].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_flac(&file).is_none());
    }

    fn wave_sample(after_data: &[u8]) -> Option<Metadata> {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        file.extend(8_000_u32.to_le_bytes());
        file.extend(8_001_u32.to_le_bytes());
        file.extend(b"\x01\0\x08\0data\x03\0\0\0abc\0");
        file.extend(after_data);
        let size = file.len();
        file[4..8].copy_from_slice(&(size as u32 - 8).to_le_bytes());
        wave(&mut BufReader::new(Cursor::new(file)), size as u64)
    }

    #[test]
    fn wave_uses_declared_byte_rate_and_reads_padded_info_after_data() {
        let meta =
            wave_sample(b"LIST\x1c\0\0\0INFOINAM\x03\0\0\0A\x80\0\0IART\x04\0\0\0B\0xx").unwrap();
        assert_eq!(meta.duration, 3.0 / 8_000.0);
        assert_eq!(meta.bitrate, 8_001.0 * 8.0);
        assert_eq!(meta.title.as_deref(), Some("A\u{80}"));
        assert_eq!(meta.artists.unwrap(), ["B"]);
    }

    #[test]
    fn wave_defers_embedded_id3_and_out_of_bounds_info() {
        assert!(wave_sample(b"id3 \x04\0\0\0ID3\x04").is_none());
        assert!(wave_sample(b"LIST\x0c\0\0\0INFOINAM\xff\xff\xff\xff").is_none());
    }
}
