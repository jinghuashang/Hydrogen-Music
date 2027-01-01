//! 本地曲库：桌面端和旧版网关共用扫描、格式探测与路径校验。

use crate::{Result, Track};
use lofty::{
    config::ParseOptions,
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    picture::PictureType,
    probe::Probe,
    tag::{ItemKey, Tag},
};
use md5::{Digest, Md5};
use music_core::{Metadata, Scanner};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const EXTENSIONS: &[&str] = &[
    "aac", "aif", "aifc", "aiff", "ape", "asf", "bwf", "dsdiff", "dsf", "flac", "m4a", "m4b",
    "matroska", "mp1", "mp2", "mp3", "mp4", "mpc", "mpeg4", "ogg", "oga", "opus", "speex", "spx",
    "theora", "vorbis", "wav", "wave", "webm", "wma", "wv",
];
const MAX_LYRICS: usize = 2 * 1024 * 1024;
const MAX_COVER: usize = 16 * 1024 * 1024;

fn audio_path(path: &Path) -> bool {
    #[cfg(windows)]
    if path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().contains(':'))
    {
        return false;
    }
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

fn real_file(path: &Path) -> Result<PathBuf> {
    if !audio_path(path) {
        return Err("不支持的音乐文件扩展名".into());
    }
    let real = path.canonicalize().map_err(|e| e.to_string())?;
    if !audio_path(&real) || !real.is_file() {
        return Err("不是可读取的音乐文件".into());
    }
    Ok(real)
}

pub fn allowed(path: &Path, roots: &[PathBuf]) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(real) = real_file(path) else {
        return false;
    };
    roots.iter().filter(|root| root.is_absolute()).any(|root| {
        root.canonicalize()
            .is_ok_and(|root| real != root && real.starts_with(root))
    })
}

fn tagged(path: &Path, options: ParseOptions) -> Result<TaggedFile> {
    Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .options(options)
        .read()
        .map_err(|e| format!("无法读取音频信息：{e}"))
}

fn tags(mut file: TaggedFile) -> impl Iterator<Item = Tag> {
    // 主标签优先（例如同时含 ID3v2 和 ID3v1 的 MP3），其余标签仅补缺失字段。
    let primary = file.primary_tag_type();
    std::iter::from_fn(move || {
        file.remove(primary).or_else(|| {
            let next = file.first_tag()?.tag_type();
            file.remove(next)
        })
    })
}

fn strings(tag: &mut Tag, key: &ItemKey) -> Option<Vec<String>> {
    let values: Vec<_> = tag
        .take_strings(key)
        .filter(|v| !v.trim().is_empty())
        .collect();
    (!values.is_empty()).then_some(values)
}

fn metadata(path: &Path) -> Result<Metadata> {
    let file = tagged(path, ParseOptions::new().read_cover_art(false))?;
    let props = file.properties();
    if props.sample_rate().unwrap_or_default() == 0 && props.duration().is_zero() {
        return Err("未找到音频流".into());
    }
    let container = match file.file_type() {
        FileType::Aac => "ADTS/MPEG-4",
        FileType::Aiff => "AIFF",
        FileType::Ape => "Monkey's Audio",
        FileType::Flac => "FLAC",
        FileType::Mpeg => "MPEG",
        FileType::Mp4 => "MP4",
        FileType::Mpc => "Musepack",
        FileType::Opus | FileType::Speex | FileType::Vorbis => "Ogg",
        FileType::Wav => "WAVE",
        FileType::WavPack => "WavPack",
        _ => return Err("不支持的音频容器".into()),
    };
    let mut m = Metadata {
        container: container.into(),
        duration: props.duration().as_secs_f64(),
        bitrate: f64::from(
            props
                .audio_bitrate()
                .or(props.overall_bitrate())
                .unwrap_or_default(),
        ) * 1000.,
        sample_rate: props.sample_rate().unwrap_or_default(),
        bits_per_sample: props.bit_depth().unwrap_or_default().into(),
        ..Metadata::default()
    };
    for mut tag in tags(file) {
        m.artists = m
            .artists
            .or_else(|| strings(&mut tag, &ItemKey::TrackArtists))
            .or_else(|| strings(&mut tag, &ItemKey::TrackArtist));
        m.genre = m.genre.or_else(|| strings(&mut tag, &ItemKey::Genre));
        let mut first = |key| tag.take_strings(&key).find(|v| !v.trim().is_empty());
        m.title = m.title.or_else(|| first(ItemKey::TrackTitle));
        m.album = m.album.or_else(|| first(ItemKey::AlbumTitle));
        m.albumartist = m.albumartist.or_else(|| first(ItemKey::AlbumArtist));
        m.date = m
            .date
            .or_else(|| first(ItemKey::RecordingDate))
            .or_else(|| first(ItemKey::ReleaseDate));
        m.year = m
            .year
            .or_else(|| m.date.as_deref()?.get(..4)?.parse().ok())
            .or_else(|| first(ItemKey::Year)?.parse().ok());
    }
    Ok(m)
}

fn local_id(real: &Path) -> String {
    // 只作为曲库去重键，不参与授权；两个目录的同名文件应有独立的播放记录。
    format!(
        "local-{:x}",
        Md5::digest(real.as_os_str().as_encoded_bytes())
    )
}

fn stem(path: &Path) -> &str {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}

fn track(real: PathBuf, m: Metadata) -> Track {
    Track {
        id: local_id(&real),
        title: m
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| stem(&real).to_owned()),
        artists: m.artists.unwrap_or_default(),
        album: m.album.unwrap_or_default(),
        duration_ms: (m.duration * 1000.).round() as u64,
        bitrate: m.bitrate.round() as u32,
        sample_rate: m.sample_rate,
        bits: m.bits_per_sample,
        format: m.container,
        path: Some(real),
        ..Track::default()
    }
}

pub fn read_track(path: &Path) -> Result<Track> {
    let real = real_file(path)?;
    let m = metadata(&real)?;
    Ok(track(real, m))
}

fn sidecar(real: &Path, ext: &str, limit: usize) -> Option<Vec<u8>> {
    let path = real.with_extension(ext);
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > limit as u64 || path.canonicalize().ok()? != path {
        return None;
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

fn decode_lyrics(bytes: Vec<u8>) -> Option<String> {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let decode = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let words = bytes[2..].as_chunks::<2>().0.iter().copied().map(decode);
        return char::decode_utf16(words)
            .collect::<std::result::Result<String, _>>()
            .ok();
    }
    let mut text = String::from_utf8(bytes).ok()?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Some(text)
}

pub fn lyrics(path: &Path) -> Result<Option<String>> {
    let real = real_file(path)?;
    for ext in ["lrc", "txt"] {
        if let Some(text) = sidecar(&real, ext, MAX_LYRICS)
            .and_then(decode_lyrics)
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(Some(text));
        }
    }
    let file = tagged(
        &real,
        ParseOptions::new()
            .read_properties(false)
            .read_cover_art(false),
    )?;
    for mut tag in tags(file) {
        if let Some(text) = tag
            .take_strings(&ItemKey::Lyrics)
            .find(|s| s.len() <= MAX_LYRICS && !s.trim().is_empty())
        {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn mime(bytes: &[u8]) -> Option<&'static str> {
    // 不向网关直接透传音频标签内任意的 MIME 字段。
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => Some("image/png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Some("image/tiff"),
        _ => None,
    }
}

pub fn cover(path: &Path) -> Result<Option<(String, Vec<u8>)>> {
    let real = real_file(path)?;
    let file = tagged(&real, ParseOptions::new().read_properties(false))?;
    let mut fallback = None;
    for mut tag in tags(file) {
        let selected = tag
            .pictures()
            .iter()
            .enumerate()
            .filter_map(|(i, picture)| {
                if picture.data().len() > MAX_COVER {
                    return None;
                }
                Some((
                    picture.pic_type() == PictureType::CoverFront,
                    i,
                    mime(picture.data())?,
                ))
            })
            .min_by_key(|(front, _, _)| !front);
        if let Some((front, i, format)) = selected {
            if front || fallback.is_none() {
                let data = (format.to_owned(), tag.remove_picture(i).into_data());
                if front {
                    return Ok(Some(data));
                }
                fallback = Some(data);
            }
        }
    }
    if fallback.is_none() {
        for ext in ["jpg", "jpeg", "png", "webp"] {
            if let Some(data) = sidecar(&real, ext, MAX_COVER) {
                if let Some(format) = mime(&data) {
                    return Ok(Some((format.to_owned(), data)));
                }
            }
        }
    }
    Ok(fallback)
}

// 每次仅持有 music-core 返回的一批。无法访问的根与可访问的空根必须区分。
fn walk(
    root: &Path,
    mut visit: impl FnMut(usize, PathBuf, Option<(PathBuf, Metadata)>) -> Result<()>,
) -> Result<bool> {
    let Ok(base) = root.canonicalize() else {
        return Ok(false);
    };
    let extensions = EXTENSIONS.iter().map(|ext| format!(".{ext}")).collect();
    let mut scanner = Scanner::new(base.clone(), extensions);
    loop {
        let Ok(batch) = scanner.next_batch() else {
            return Ok(false);
        };
        if batch.is_empty() {
            return Ok(true);
        }
        for entry in batch {
            let song = if entry.folder {
                None
            } else {
                let Ok(real) = real_file(&entry.path) else {
                    continue;
                };
                if !real.starts_with(&base) {
                    continue;
                }
                let Some(m) = entry.metadata.or_else(|| metadata(&real).ok()) else {
                    continue;
                };
                Some((real, m))
            };
            let relative = entry.path.strip_prefix(&base).map_err(|e| e.to_string())?;
            visit(entry.depth as usize, root.join(relative), song)?;
        }
    }
}

pub fn scan(roots: &[PathBuf], progress: impl FnMut(usize) -> bool) -> Result<Vec<Track>> {
    scan_with_folders(roots, progress, |_| {})
}

pub(crate) fn scan_with_folders(
    roots: &[PathBuf],
    mut progress: impl FnMut(usize) -> bool,
    mut folder: impl FnMut(PathBuf),
) -> Result<Vec<Track>> {
    let mut tracks = Vec::new();
    let mut scanned: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(root) = root.canonicalize() else {
            continue;
        };
        if scanned.iter().any(|dir| root.starts_with(dir)) {
            continue;
        }
        let readable = walk(&root, |_, path, song| {
            if let Some((real, m)) = song {
                if !scanned.iter().any(|dir| real.starts_with(dir)) {
                    tracks.push(track(real, m));
                    if !progress(tracks.len()) {
                        return Err("已取消扫描".into());
                    }
                }
            } else {
                folder(path);
            }
            Ok(())
        })?;
        if readable {
            folder(root.clone());
            scanned.push(root);
        }
    }
    if !roots.is_empty() && scanned.is_empty() {
        return Err("无法访问所选音乐目录".into());
    }
    Ok(tracks)
}

// 输入由调用方先统一转成小写；多个关键词可以分别命中歌名、专辑和不同的歌手。
pub(crate) fn matches_query(song: &Track, query: &str) -> bool {
    query.split_whitespace().all(|token| {
        song.title.to_lowercase().contains(token)
            || song.album.to_lowercase().contains(token)
            || song
                .artists
                .iter()
                .any(|name| name.to_lowercase().contains(token))
    })
}
fn song_json(path: &Path, real: &Path, m: Metadata) -> Value {
    let mut common = json!({ "fileUrl": path, "localTitle": stem(path) });
    // JS 序列化会省略 undefined，而 null 会破坏旧客户端的标题和歌手回退。
    if let Some(v) = m.title {
        common["title"] = v.into();
    }
    if let Some(v) = m.artists {
        common["artists"] = v.into();
    }
    if let Some(v) = m.album {
        common["album"] = v.into();
    }
    if let Some(v) = m.albumartist {
        common["albumartist"] = v.into();
    }
    if let Some(v) = m.date {
        common["date"] = v.into();
    }
    if let Some(v) = m.year {
        common["year"] = v.into();
    }
    if let Some(v) = m.genre {
        common["genre"] = v.into();
    }
    let mut format = json!({ "container": m.container, "duration": m.duration });
    if m.bitrate > 0. {
        format["bitrate"] = if m.bitrate.fract() == 0. {
            (m.bitrate as u64).into()
        } else {
            m.bitrate.into()
        };
    }
    if m.bits_per_sample > 0 {
        format["bitsPerSample"] = m.bits_per_sample.into();
    }
    if m.sample_rate > 0 {
        format["sampleRate"] = m.sample_rate.into();
    }
    let mut song = json!({ "name": path.file_name().and_then(|s| s.to_str()), "dirPath": path, "id": local_id(real) });
    song["common"] = common;
    song["format"] = format;
    song
}

struct Folder {
    path: PathBuf,
    dirs: Vec<Value>,
    children: Vec<Value>,
}

impl Folder {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            dirs: Vec::new(),
            children: Vec::new(),
        }
    }

    fn finish(self, count: Option<usize>) -> (Value, Value) {
        let name = if count.is_some() {
            self.path.as_os_str()
        } else {
            self.path.file_name().unwrap_or_default()
        };
        let mut dir =
            json!({ "name": name.to_string_lossy(), "dirPath": self.path, "type": "folder" });
        let mut metadata = dir.clone();
        if let Some(n) = count {
            dir["count"] = 0.into();
            metadata["count"] = n.into();
        }
        dir["children"] = Value::Array(self.dirs);
        metadata["children"] = Value::Array(self.children);
        (dir, metadata)
    }
}

fn close_folders(stack: &mut Vec<Folder>, depth: usize) {
    while stack.len() > depth + 1 {
        let (dir, entry) = stack.pop().unwrap().finish(None);
        let parent = stack.last_mut().unwrap();
        parent.dirs.push(dir);
        parent.children.push(entry);
    }
}

pub fn scan_payload(
    roots: &[PathBuf],
    kind: &str,
    mut progress: impl FnMut(usize) -> bool,
) -> Result<Value> {
    if !matches!(kind, "local" | "downloaded") {
        return Err("未知的曲库类型".into());
    }
    let mut dirs = Vec::new();
    let mut libraries = Vec::new();
    let mut total = 0usize;
    for root in roots {
        if !root.is_absolute() || root.to_str().is_none() {
            continue;
        }
        let mut stack = vec![Folder::new(root.clone())];
        let mut count = 0usize;
        let readable = walk(root, |depth, path, song| {
            close_folders(&mut stack, depth);
            if let Some((real, m)) = song {
                // 旧 local-music-count 事件按根目录从 0 重新计数。
                if !progress(count) {
                    return Err("已取消扫描".into());
                }
                stack[depth].children.push(song_json(&path, &real, m));
                count += 1;
            } else {
                stack.push(Folder::new(path));
            }
            Ok(())
        })?;
        if readable {
            close_folders(&mut stack, 0);
            let (dir, metadata) = stack.pop().unwrap().finish(Some(count));
            dirs.push(dir);
            libraries.push(metadata);
            total += count;
        }
    }
    let mut payload = json!({ "type": kind, "count": total });
    payload["dirTree"] = Value::Array(dirs);
    payload["locaFilesMetadata"] = Value::Array(libraries);
    Ok(payload)
}
