use super::{
    store::{confined, Store},
    Api, Shared, FORBIDDEN, INTERNAL, INVALID,
};
use crate::library;
use axum::{
    extract::{Path as Param, Request, State},
    response::{IntoResponse, Response},
};
use base64::prelude::{Engine as _, BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Local,
    Downloaded,
}

impl Kind {
    pub(super) fn parse(value: &Value) -> Api<Self> {
        match value.as_str() {
            Some("local") => Ok(Self::Local),
            Some("downloaded") => Ok(Self::Downloaded),
            _ => Err(INVALID),
        }
    }
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Local => "localFiles.local",
            Self::Downloaded => "localFiles.downloaded",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Downloaded => "downloaded",
        }
    }
    fn folders(self, local: &Value) -> Vec<PathBuf> {
        match self {
            Self::Local => local["localFolder"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect(),
            Self::Downloaded => local["downloadFolder"]
                .as_str()
                .map(PathBuf::from)
                .into_iter()
                .collect(),
        }
    }
}

const MEDIA: &str = "/api/local/";

// Howler uses dirPath directly. Keep the on-disk cache in the legacy format,
// but serve a same-origin, byte-range capable URL rather than a server filename.
fn playback_links(node: &mut Value) {
    if let Some(children) = node["children"].as_array_mut() {
        children.iter_mut().for_each(playback_links);
    } else if let Some(path) = node["dirPath"].as_str() {
        let mut url = String::from(MEDIA);
        BASE64_URL_SAFE_NO_PAD.encode_string(path, &mut url);
        node["dirPath"] = Value::String(url);
    }
}

fn resolve(store: &Store, raw: &str) -> Api<PathBuf> {
    let decoded;
    let path = match raw.strip_prefix(MEDIA) {
        Some(file) => {
            decoded = BASE64_URL_SAFE_NO_PAD.decode(file).map_err(|_| INVALID)?;
            Path::new(std::str::from_utf8(&decoded).map_err(|_| INVALID)?)
        }
        None => Path::new(raw),
    };
    let file = confined(path, &store.roots)?;
    if !library::allowed(&file, &store.roots) {
        return Err(FORBIDDEN);
    }
    Ok(file)
}

pub(super) async fn audio(
    State(state): State<Shared>,
    Param(file): Param<String>,
    req: Request,
) -> Api<Response> {
    let path =
        tokio::task::spawn_blocking(move || resolve(&state.store, &format!("{MEDIA}{file}")))
            .await
            .map_err(|_| INTERNAL)??;
    let response = ServeFile::new(path)
        .oneshot(req)
        .await
        .unwrap_or_else(|never| match never {});
    Ok(response.into_response())
}

pub(super) fn metadata(store: &Store, name: &str, arg: Value) -> Api<Value> {
    let file = resolve(store, arg.as_str().ok_or(INVALID)?)?;
    if name == "get-image-base64" {
        let Some((mime, bytes)) = library::cover(&file).map_err(|_| INTERNAL)? else {
            return Ok(Value::Null);
        };
        if !matches!(
            mime.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp"
        ) {
            return Ok(Value::Null);
        }
        let mut data = format!("data:{mime};base64,");
        BASE64_STANDARD.encode_string(bytes, &mut data);
        Ok(Value::String(data))
    } else {
        Ok(library::lyrics(&file)
            .map_err(|_| INTERNAL)?
            .map(Value::String)
            .unwrap_or(Value::Bool(false)))
    }
}

pub(super) fn start(state: Shared, payload: Value) -> Api<()> {
    let kind = Kind::parse(&payload["type"])?;
    let refresh = payload["refresh"] == true;
    let index = kind as usize;
    let job = state.store.generations[index].fetch_add(1, Ordering::Relaxed) + 1;
    tokio::spawn(async move {
        let _permit = state.store.scans[index].lock().await;
        let worker = state.clone();
        let result = tokio::task::spawn_blocking(move || scan(&worker, kind, refresh, job)).await;
        if !matches!(result, Ok(Ok(())))
            && state.store.generations[index].load(Ordering::Relaxed) == job
        {
            state.emit("local-music-error", json!({"type":kind.name()}));
        }
    });
    Ok(())
}

fn matches_roots(cached: &Value, roots: &[PathBuf]) -> bool {
    ["dirTree", "locaFilesMetadata"].iter().all(|key| {
        cached[*key].as_array().is_some_and(|list| {
            list.len() == roots.len()
                && list
                    .iter()
                    .zip(roots)
                    .all(|(node, root)| node["name"].as_str() == root.to_str())
        })
    })
}

fn scan(state: &Shared, kind: Kind, refresh: bool, job: u64) -> Api<()> {
    let store = &state.store;
    let current = || store.generations[kind as usize].load(Ordering::Relaxed) == job;
    if !current() {
        return Ok(());
    }
    let roots = kind.folders(&store.lock()?.settings["local"]);
    let cached = || -> Api<Option<Value>> {
        let data = store.load("localMusic.json")?[kind.key()].take();
        Ok(matches_roots(&data, &roots).then_some(data))
    };
    let mut data = if refresh { None } else { cached()? };
    if data.is_none() {
        let available: Vec<_> = roots
            .iter()
            .filter(|p| confined(p, &store.roots).is_ok_and(|real| real == **p && real.is_dir()))
            .cloned()
            .collect();
        let mut last = None;
        let scanned = library::scan_payload(&available, kind.name(), |n| {
            if !current() {
                return false;
            }
            if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(100)) {
                state.emit("local-music-count", n);
                last = Some(Instant::now());
            }
            true
        });
        if !current() {
            return Ok(());
        }
        let mut fresh = scanned.map_err(|_| INTERNAL)?;
        if !roots.is_empty() && fresh["dirTree"].as_array().is_none_or(Vec::is_empty) {
            data = cached()?;
        } else {
            let _guard = store.lock()?;
            if !current() {
                return Ok(());
            }
            let mut doc = store.load("localMusic.json")?;
            doc[kind.key()] = fresh;
            store.save("localMusic.json", &doc)?;
            fresh = doc[kind.key()].take();
        }
        data = Some(data.unwrap_or(fresh));
    }
    let mut result = data.ok_or(INTERNAL)?;
    result["type"] = json!(kind.name());
    let mut count = 0;
    for tree in result["locaFilesMetadata"].as_array_mut().ok_or(INTERNAL)? {
        count += tree["count"].as_u64().unwrap_or_default();
        playback_links(tree);
    }
    result["count"] = json!(count);
    if current() {
        state.emit("local-music-files", &result);
    }
    Ok(())
}
