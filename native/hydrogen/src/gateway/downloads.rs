use super::{store::confined, Api, Shared, BUSY, FORBIDDEN, INTERNAL, INVALID};
use crate::{
    download::{validate_url, DownloadOptions, Downloader},
    text, Track,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};
use tokio::sync::Mutex;

#[derive(Default)]
pub(super) struct Queue(Mutex<VecDeque<Job>>);

struct Job {
    control: Downloader,
    url: String,
    folder: PathBuf,
    track: Track,
    options: DownloadOptions,
    lyric: bool,
}

impl Job {
    fn parse(state: &Shared, payload: &Value) -> Api<Self> {
        let mut url = payload["url"].as_str().ok_or(INVALID)?.to_owned();
        if url.starts_with("http://") {
            url.insert(4, 's');
        }
        validate_url(&url, false).map_err(|_| FORBIDDEN)?;
        let meta = &payload["meta"];
        let title = text(payload, &["/meta/name", "/name"]);
        if title.trim().is_empty() {
            return Err(INVALID);
        }
        let format = text(payload, &["/type"])
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if !matches!(
            format.as_str(),
            "mp3" | "flac" | "m4a" | "aac" | "wav" | "ogg" | "opus" | "ape"
        ) {
            return Err(INVALID);
        }
        let data = state.store.lock()?;
        let local = &data.settings["local"];
        let folder = confined(
            Path::new(local["downloadFolder"].as_str().ok_or(FORBIDDEN)?),
            &state.store.roots,
        )?;
        if !folder.is_dir() {
            return Err(FORBIDDEN);
        }
        let flag = |key: &str, setting: &str| {
            payload["options"][key]
                .as_bool()
                .unwrap_or(local[setting] == true)
        };
        let options = DownloadOptions {
            cover: flag("cover", "downloadCover"),
            info: flag("info", "downloadInfo"),
            lyrics: None,
        };
        let id = crate::number(&meta["id"]);
        let cover = text(meta, &["/picUrl"]);
        if options.cover && !cover.is_empty() {
            validate_url(cover, true).map_err(|_| FORBIDDEN)?;
        }
        let track = Track {
            id: id.to_string(),
            title: title.into(),
            album: text(meta, &["/album"]).into(),
            cover: cover.into(),
            format,
            artists: text(meta, &["/artists"])
                .split(" / ")
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect(),
            ..Track::default()
        };
        Ok(Self {
            control: Downloader::new(),
            url,
            folder,
            track,
            options,
            lyric: id > 0 && flag("lyric", "downloadLyric"),
        })
    }

    async fn run(mut self, state: &Shared) -> crate::Result<()> {
        if self.lyric {
            let response = state
                .provider
                .call("/lyric", json!({"id":self.track.id}), "")
                .await?;
            self.options.lyrics = response
                .pointer("/lrc/lyric")
                .and_then(Value::as_str)
                .map(String::from);
        }
        if !confined(&self.folder, &state.store.roots).is_ok_and(|real| real == self.folder) {
            return Err("目录已更改".into());
        }
        let progress = state.clone();
        self.control
            .download(
                &self.url,
                &self.folder,
                &self.track,
                self.options,
                move |percent| {
                    progress.emit("download-progress", percent);
                },
            )
            .await?;
        Ok(())
    }
}

pub(super) async fn dispatch(state: Shared, event: &str, payload: Value) -> Api<()> {
    if event == "download-start" {
        state.emit("download-next", Value::Null);
        return Ok(());
    }
    if event == "download" {
        let worker = state.clone();
        let parsed = tokio::task::spawn_blocking(move || Job::parse(&worker, &payload))
            .await
            .map_err(|_| INTERNAL)?;
        let job = parsed.inspect_err(|_| {
            state.emit("download-error", "下载配置或地址无效");
            state.emit("download-next", Value::Null);
        })?;
        let mut queue = state.downloads.0.lock().await;
        if queue.len() >= 32 {
            return Err(BUSY);
        }
        queue.push_back(job);
        if queue.len() == 1 {
            tokio::spawn(process(state.clone()));
        }
        return Ok(());
    }
    let queue = state.downloads.0.lock().await;
    if let Some(job) = queue.front() {
        match event {
            "download-pause" if payload != "shutdown" => job.control.pause(),
            "download-resume" => job.control.resume(),
            _ => job.control.cancel(),
        }
    }
    Ok(())
}

async fn process(state: Shared) {
    loop {
        let result = {
            let mut queue = state.downloads.0.lock().await;
            let Some(job) = queue.front_mut() else {
                return;
            };
            let worker = Job {
                control: job.control.clone(),
                url: std::mem::take(&mut job.url),
                folder: std::mem::take(&mut job.folder),
                track: std::mem::take(&mut job.track),
                options: std::mem::take(&mut job.options),
                lyric: job.lyric,
            };
            drop(queue);
            worker.run(&state).await
        };
        let mut queue = state.downloads.0.lock().await;
        queue.pop_front();
        if result.is_err() {
            state.emit("download-error", "下载失败或已取消");
        }
        state.emit("download-next", Value::Null);
        if queue.is_empty() {
            return;
        }
    }
}
