use super::{Api, Shared, FORBIDDEN, INTERNAL, INVALID, MISSING, UPSTREAM};
use crate::video::{bili, cdn_url, http};
use axum::{
    body::Body,
    extract::Query,
    http::{header, HeaderMap},
    response::Response,
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

pub(super) struct Video {
    items: Mutex<HashMap<String, Value>>,
}
impl Video {
    pub fn new() -> crate::Result<Self> {
        Ok(Self {
            items: Mutex::default(),
        })
    }
}

pub(super) async fn invoke(state: &Shared, name: &str, arg: Value) -> Api<Value> {
    match name {
        "get-bili-fetch" | "get-bili-request-data" => {
            let data = bili(
                arg["url"].as_str().ok_or(INVALID)?,
                &arg["option"]["params"],
            )
            .await
            .map_err(|_| UPSTREAM)?;
            Ok(if name == "get-bili-fetch" {
                data
            } else {
                json!({"data":data})
            })
        }
        "get-bili-video" => {
            let p = &arg["option"]["params"];
            let url = p["streamBaseUrl"]
                .as_str()
                .or_else(|| arg["url"].as_str())
                .ok_or(INVALID)?;
            cdn_url(url).map_err(|_| FORBIDDEN)?;
            let id = crate::number(&p["id"]);
            if id == 0 {
                return Err(INVALID);
            }
            let timing = match &p["timing"] {
                Value::String(s) => serde_json::from_str(s).map_err(|_| INVALID)?,
                v => v.clone(),
            };
            let mut items = state.video.items.lock().map_err(|_| INTERNAL)?;
            if items.len() >= 200 && !items.contains_key(&id.to_string()) {
                return Err(super::BUSY);
            }
            items.insert(id.to_string(),json!({"id":id,"bv":p["bv"],"cid":p["cid"],"quality":p["quality"],"qn":p["qn"],"timing":timing,"streamBaseUrl":url,"path":""}));
            Ok(json!("success"))
        }
        "music-video-isexists" | "delete-music-video" => {
            let id = crate::number(arg.get("id").unwrap_or(&arg)).to_string();
            let mut items = state.video.items.lock().map_err(|_| INTERNAL)?;
            if name == "delete-music-video" {
                Ok(json!(items.remove(&id).is_some()))
            } else {
                Ok(items
                    .get(&id)
                    .map(|item| json!({"data":item}))
                    .unwrap_or(json!(false)))
            }
        }
        _ => Err(MISSING),
    }
}
pub(super) async fn cdn(
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Api<Response> {
    let url = cdn_url(
        params
            .get("u")
            .or_else(|| params.get("url"))
            .ok_or(INVALID)?,
    )
    .map_err(|_| FORBIDDEN)?;
    let mut req = http()
        .map_err(|_| INTERNAL)?
        .get(url)
        .header(header::REFERER, "https://www.bilibili.com/");
    if let Some(range) = headers.get(header::RANGE) {
        req = req.header(header::RANGE, range);
    }
    let result = req.send().await.map_err(|_| UPSTREAM)?;
    if !result.status().is_success() {
        return Err(UPSTREAM);
    }
    let mut out = Response::builder()
        .status(result.status())
        .header(header::CONTENT_TYPE, "video/mp4");
    for h in [
        header::CONTENT_LENGTH,
        header::ACCEPT_RANGES,
        header::CONTENT_RANGE,
    ] {
        if let Some(v) = result.headers().get(&h) {
            out = out.header(h, v);
        }
    }
    out.body(Body::from_stream(result.bytes_stream()))
        .map_err(|_| INTERNAL)
}
