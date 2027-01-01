use napi::{bindgen_prelude::AsyncTask, Env, Error, Result, Task};
use napi_derive::napi;
use std::sync::{Arc, Mutex};

#[napi]
pub fn scan_version() -> u32 {
    1
}

#[napi(object)]
pub struct Track {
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

impl From<music_core::Metadata> for Track {
    fn from(m: music_core::Metadata) -> Self {
        Self {
            title: m.title,
            artists: m.artists,
            album: m.album,
            albumartist: m.albumartist,
            date: m.date,
            genre: m.genre,
            year: m.year,
            bitrate: m.bitrate,
            bits_per_sample: m.bits_per_sample,
            container: m.container,
            duration: m.duration,
            sample_rate: m.sample_rate,
        }
    }
}

#[napi(object)]
pub struct Entry {
    pub dir_path: String,
    pub depth: u32,
    pub folder: bool,
    pub metadata: Option<Track>,
}

#[napi]
pub struct Scanner(Arc<Mutex<music_core::Scanner>>);

#[napi]
impl Scanner {
    #[napi(constructor)]
    pub fn new(root: String, extensions: Vec<String>) -> Self {
        Self(Arc::new(Mutex::new(music_core::Scanner::new(
            root.into(),
            extensions,
        ))))
    }

    #[napi]
    pub fn next_batch(&self) -> AsyncTask<ReadBatch> {
        AsyncTask::new(ReadBatch(Arc::clone(&self.0)))
    }
}

pub struct ReadBatch(Arc<Mutex<music_core::Scanner>>);

impl Task for ReadBatch {
    type Output = Vec<Entry>;
    type JsValue = Vec<Entry>;

    fn compute(&mut self) -> Result<Self::Output> {
        let entries = self
            .0
            .try_lock()
            .map_err(|_| Error::from_reason("SCAN_BUSY"))?
            .next_batch()
            .map_err(|_| Error::from_reason("SCAN_ROOT_UNREADABLE"))?;
        entries
            .into_iter()
            .map(|e| {
                Ok(Entry {
                    dir_path: e
                        .path
                        .into_os_string()
                        .into_string()
                        .map_err(|_| Error::from_reason("SCAN_INVALID_PATH"))?,
                    depth: e.depth,
                    folder: e.folder,
                    metadata: e.metadata.map(Track::from),
                })
            })
            .collect()
    }

    fn resolve(&mut self, _env: Env, entries: Self::Output) -> Result<Self::JsValue> {
        Ok(entries)
    }
}
