//! 网易云请求只使用固定的 SDK 接口。凭据属于单次请求，不保存在共享客户端中。
mod routes;
mod upload;

use crate::{number, Result};
use ncm_api_rs::{ApiClient, ApiResponse, NcmError, Query};
use reqwest::{redirect, Client, Url};
use serde_json::{json, Value};
use std::{future::Future, ops::Range, time::Duration};
use tokio::time::timeout;

pub use routes::supported;

const API_TIMEOUT: Duration = Duration::from_secs(25);
type SdkResult<E = NcmError> = std::result::Result<ApiResponse, E>;

pub struct StreamUrl {
    pub url: String,
    /// 官方试听片段在原曲中的时间范围，单位为毫秒。
    pub trial_ms: Option<Range<u64>>,
}

#[derive(Clone)]
pub struct Provider {
    api: ApiClient,
    http: Client,
}

impl Default for Provider {
    fn default() -> Self {
        Self::new()
    }
}

impl Provider {
    pub fn new() -> Self {
        Self {
            api: ApiClient::new(None),
            http: Client::builder()
                .https_only(true)
                .redirect(redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(API_TIMEOUT)
                .build()
                .expect("无法初始化 HTTPS 客户端"),
        }
    }

    pub async fn call(&self, route: &str, params: Value, cookie: &str) -> Result<Value> {
        if !supported(route) {
            return Err("不支持的音乐接口".into());
        }
        if route == "/cloud" {
            return Err("云盘上传必须提交音频文件".into());
        }
        let query = routes::query(route, params, cookie)?;
        let response = request(self.dispatch(route, &query)).await?;
        normalize(route, response)
    }

    pub async fn stream_url(&self, id: &str, quality: &str, cookie: &str) -> Result<StreamUrl> {
        if !routes::valid_id(id) {
            return Err("无效的歌曲编号".into());
        }
        let mut body = self
            .call("/song/url/v1", json!({"id":id, "level":quality}), cookie)
            .await?;
        stream_from_item(body.pointer_mut("/data/0").ok_or("没有可用的播放地址")?)
    }
}

async fn request(future: impl Future<Output = SdkResult>) -> Result<ApiResponse> {
    timeout(API_TIMEOUT, future)
        .await
        .map_err(|_| "网易云请求超时")?
        .map_err(api_error)
}

// 上游错误可能包含请求 URL、凭据或用户输入；不要透传或记录原始错误。
fn api_error(err: NcmError) -> String {
    match err {
        NcmError::Api { code, .. } => format!("网易云请求失败（{code}）"),
        NcmError::AuthRequired(_) => "请先登录或重新登录".into(),
        NcmError::RateLimited(_) => "请求过于频繁，请稍后再试".into(),
        NcmError::Timeout(_) => "网易云请求超时".into(),
        NcmError::InvalidParam(_) => "请求参数无效".into(),
        NcmError::Http(_) => "无法连接音乐服务".into(),
        _ => "音乐服务响应异常".into(),
    }
}

fn normalize(route: &str, response: ApiResponse) -> Result<Value> {
    let mut body = response.body;
    let object = body.as_object_mut().ok_or("音乐服务返回了无效数据")?;
    let raw_cookie = object.remove("cookie");
    let code = match object.get("code") {
        Some(value) => value
            .as_i64()
            .or_else(|| value.as_str()?.parse().ok())
            .ok_or("无效的响应状态")?,
        None => response.status,
    };
    object.insert("code".into(), code.into());
    if route == "/login/qr/check" && (800..=802).contains(&code) {
        return Ok(body);
    }
    let login = matches!(route, "/login" | "/login/cellphone" | "/login/refresh");
    if route == "/login/qr/check" {
        if code != 803 {
            return Err(format!("二维码登录失败（{code}）"));
        }
    } else if code != 200 {
        if login && code == 502 {
            return Err("账号或密码错误".into());
        }
        return Err(api_error(NcmError::from_api(code, String::new())));
    }
    if login || code == 803 {
        body["cookie"] = Value::String(login_cookie(&response.cookie, raw_cookie.as_ref())?);
    }
    match route {
        "/login/qr/key" => {
            let key = crate::text(&body, &["/data/unikey", "/unikey"]);
            if !routes::valid_qr_key(key) {
                return Err("未取得二维码登录密钥".into());
            }
            return Ok(json!({"code":200, "unikey":key, "data":{"code":200,"unikey":key}}));
        }
        "/check/music" => {
            // 试听地址可播放，但不能当作整曲权限。
            let full = body.pointer_mut("/data/0").is_some_and(|item| {
                item["freeTrialInfo"].is_null() && take_audio_url(item).is_some()
            });
            return Ok(json!({"code":200, "success":full}));
        }
        "/song/url"
        | "/song/url/v1"
        | "/song/download/url"
        | "/song/download/url/v1"
        | "/mv/url" => {
            let video = route == "/mv/url";
            match body.get_mut("data") {
                Some(Value::Array(items)) => {
                    for item in items {
                        normalize_url(item, video)?;
                    }
                }
                Some(item @ Value::Object(_)) => normalize_url(item, video)?,
                _ => return Err("缺少媒体地址数据".into()),
            }
        }
        _ => {}
    }
    Ok(body)
}

fn take_audio_url(item: &mut Value) -> Option<String> {
    if item.get("code").is_some_and(|code| number(code) != 200) {
        return None;
    }
    match item.get_mut("url")?.take() {
        Value::String(url) if !url.is_empty() => Some(url),
        _ => None,
    }
}

fn stream_from_item(item: &mut Value) -> Result<StreamUrl> {
    let url = take_audio_url(item).ok_or("没有可用的播放地址，请检查歌曲权限和音质")?;
    let trial = &item["freeTrialInfo"];
    let trial_ms = if trial.is_null() {
        None
    } else {
        let start = number(&trial["start"]).saturating_mul(1000);
        let end = number(&trial["end"]).saturating_mul(1000);
        if start >= end {
            return Err("试听时间范围无效".into());
        }
        Some(start..end)
    };
    Ok(StreamUrl { url, trial_ms })
}

fn login_cookie(headers: &[String], body: Option<&Value>) -> Result<String> {
    let mut values = Vec::<(&str, &str)>::new();
    let cookies = body
        .and_then(Value::as_str)
        .into_iter()
        .flat_map(|s| s.split(';'))
        .chain(headers.iter().filter_map(|s| s.split(';').next()));
    for pair in cookies {
        let Some((name, value)) = pair.trim().split_once('=') else {
            continue;
        };
        if !(name.starts_with("MUSIC_") || name == "__csrf" || name.starts_with("ntes_"))
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        values.retain(|&(k, _)| k != name);
        if !value.is_empty() {
            values.push((name, value));
        }
    }
    if !values.iter().any(|&(name, _)| name == "MUSIC_U") {
        return Err("登录未返回有效会话".into());
    }
    let mut result = String::new();
    for (key, value) in values {
        if !result.is_empty() {
            result.push_str("; ");
        }
        result.push_str(key);
        result.push('=');
        result.push_str(value);
    }
    validate_cookie(&result)?;
    Ok(result)
}

fn validate_cookie(cookie: &str) -> Result<()> {
    if cookie.len() > 16384 || cookie.chars().any(char::is_control) {
        return Err("无效的登录信息".into());
    }
    Ok(())
}

fn trusted_url(raw: &str, domains: &[&str]) -> Result<Url> {
    let mut url = Url::parse(raw).map_err(|_| "媒体地址无效")?;
    let host = url.domain().ok_or("媒体域名无效")?;
    if !domains.iter().any(|&domain| {
        host == domain || host.strip_suffix(domain).is_some_and(|p| p.ends_with('.'))
    }) || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !matches!(url.scheme(), "https" | "http")
    {
        return Err("不受信任的媒体地址".into());
    }
    if url.scheme() == "http" {
        url.set_scheme("https")
            .map_err(|_| "无法使用安全媒体地址")?;
    }
    Ok(url)
}

fn normalize_url(item: &mut Value, video: bool) -> Result<()> {
    let Some(raw) = item["url"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let domains: &[&str] = if video {
        &[
            "music.126.net",
            "music.163.com",
            "vod.126.net",
            "mvvideo1.meitudata.com",
            "mvvideo.netease.com",
        ]
    } else {
        &["music.126.net", "music.163.com", "music.127.net"]
    };
    item["url"] = Value::String(trusted_url(raw, domains)?.into());
    Ok(())
}

#[cfg(test)]
mod tests;
