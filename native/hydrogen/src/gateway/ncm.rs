use super::{Api, Failure, Shared, BUSY, FORBIDDEN, INTERNAL, INVALID, UPSTREAM};
use axum::{
    body::Bytes,
    extract::{multipart::MultipartError, Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode, Uri},
    Json,
};
use serde_json::{Map, Value};
use std::{collections::HashMap, path::PathBuf};
use tokio::io::AsyncWriteExt;

type Params = HashMap<String, String>;
const FILE_LIMIT: usize = 1024 * 1024 * 1024;
pub(super) const UPLOAD_LIMIT: usize = FILE_LIMIT + 64 * 1024;
const TOO_LARGE: Failure = Failure(StatusCode::PAYLOAD_TOO_LARGE, "upload too large");

fn scrub(value: &mut Value) {
    match value {
        Value::Object(map) => map.retain(|key, child| {
            if matches!(
                key.split(['[', '.'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "__proto__"
                    | "prototype"
                    | "constructor"
                    | "domain"
                    | "proxy"
                    | "headers"
                    | "eapiconfig"
                    | "realip"
                    | "randomcnip"
                    | "x-api-key"
                    | "socketpath"
                    | "agent"
                    | "url"
                    | "path"
                    | "cookie"
                    | "songfile"
            ) {
                return false;
            }
            scrub(child);
            true
        }),
        Value::Array(array) => array.iter_mut().for_each(scrub),
        _ => (),
    }
}

fn params(query: Params, body: Value) -> Api<(Value, String)> {
    let mut params: Map<_, _> = query
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    match body {
        Value::Object(fields) => params.extend(fields),
        Value::Null => (),
        _ => return Err(INVALID),
    }
    let cookie = match params.remove("cookie") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) if !s.chars().any(char::is_control) => s,
        _ => return Err(INVALID),
    };
    let mut params = Value::Object(params);
    scrub(&mut params);
    Ok((params, cookie))
}

async fn call(state: &Shared, route: &str, query: Params, body: Value) -> Api<Value> {
    if route == "/cloud" || !crate::provider::supported(route) {
        return Err(FORBIDDEN);
    }
    let (params, cookie) = params(query, body)?;
    state
        .provider
        .call(route, params, &cookie)
        .await
        .map_err(|_| UPSTREAM)
}

pub(super) async fn request(
    State(state): State<Shared>,
    Path(route): Path<String>,
    Query(query): Query<Params>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Api<Json<Value>> {
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        let mime = headers
            .get(header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.split(';').next());
        if !mime.is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json")) {
            return Err(Failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected JSON"));
        }
        serde_json::from_slice(&bytes).map_err(|_| INVALID)?
    };
    call(&state, &format!("/{route}"), query, body)
        .await
        .map(Json)
}

pub(super) async fn invoke(state: &Shared, mut arg: Value) -> Api<Value> {
    // Parse only the legacy relative path. No client URL, headers, or transport
    // settings ever reach an HTTP client through this interface.
    let raw = arg["url"].as_str().ok_or(INVALID)?;
    let raw = raw
        .strip_prefix("http://127.0.0.1:36530")
        .or_else(|| raw.strip_prefix("http://localhost:36530"))
        .unwrap_or(raw);
    if !raw.starts_with('/') || raw.starts_with("//") {
        return Err(FORBIDDEN);
    }
    let uri: Uri = raw.parse().map_err(|_| INVALID)?;
    let Query(query) = Query::<Params>::try_from_uri(&uri).map_err(|_| INVALID)?;
    let route = uri
        .path()
        .strip_prefix("/ncm/")
        .map(|v| &uri.path()[uri.path().len() - v.len() - 1..])
        .unwrap_or(uri.path());
    let body = arg
        .pointer_mut("/option/params")
        .map(Value::take)
        .unwrap_or_default();
    call(state, route, query, body).await
}

fn multipart_error(error: MultipartError) -> Failure {
    Failure(error.status(), "invalid multipart")
}

fn upload_name(raw: &str) -> Api<&str> {
    if raw.is_empty()
        || raw.len() > 240
        || raw.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || raw.chars().any(char::is_control)
    {
        return Err(INVALID);
    }
    let (name, ext) = raw.rsplit_once('.').ok_or(INVALID)?;
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if base.is_empty()
        || matches!(base.as_str(), "CON" | "AUX" | "NUL" | "PRN")
        || base.starts_with("COM") && base.len() == 4
        || base.starts_with("LPT") && base.len() == 4
    {
        return Err(INVALID);
    }
    match ext.to_ascii_lowercase().as_str() {
        "mp3" | "aac" | "wma" | "wav" | "ogg" | "m4a" | "ape" | "flac" | "opus" => Ok(raw),
        _ => Err(INVALID),
    }
}

async fn stage(form: &mut Multipart, dir: &std::path::Path, cookie: &mut String) -> Api<PathBuf> {
    let mut staged = None;
    while let Some(mut field) = form.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("cookie") if cookie.is_empty() => {
                let mut bytes = Vec::new();
                while let Some(part) = field.chunk().await.map_err(multipart_error)? {
                    if bytes.len() + part.len() > 16 * 1024 {
                        return Err(TOO_LARGE);
                    }
                    bytes.extend_from_slice(&part);
                }
                *cookie = String::from_utf8(bytes).map_err(|_| INVALID)?;
            }
            Some("songFile" | "file") if staged.is_none() => {
                let file = dir.join(upload_name(field.file_name().ok_or(INVALID)?)?);
                let mut out = tokio::fs::File::create_new(&file)
                    .await
                    .map_err(|_| INTERNAL)?;
                let mut len = 0;
                while let Some(part) = field.chunk().await.map_err(multipart_error)? {
                    len += part.len();
                    if len > FILE_LIMIT {
                        return Err(TOO_LARGE);
                    }
                    out.write_all(&part).await.map_err(|_| INTERNAL)?;
                }
                if len == 0 {
                    return Err(INVALID);
                }
                out.flush().await.map_err(|_| INTERNAL)?;
                staged = Some(file);
            }
            _ => return Err(INVALID),
        }
    }
    if cookie.chars().any(char::is_control) {
        return Err(INVALID);
    }
    staged.ok_or(INVALID)
}

pub(super) async fn upload(
    State(state): State<Shared>,
    Query(mut query): Query<Params>,
    mut form: Multipart,
) -> Api<Json<Value>> {
    let _permit = state.uploads.try_acquire().map_err(|_| BUSY)?;
    let mut cookie = query.remove("cookie").unwrap_or_default();
    let dir = tempfile::tempdir().map_err(|_| INTERNAL)?;
    let path = stage(&mut form, dir.path(), &mut cookie).await?;
    state
        .provider
        .upload(&path, &cookie)
        .await
        .map(Json)
        .map_err(|_| UPSTREAM)
}
