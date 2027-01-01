//! 桌面视频来源。登录客户端仅存在于本次运行，关联记录只保留资源标识，不保存直链。
use super::{bili_api, cdn_url, fetch_video, http_builder, response_json, trusted, Client, Url};
use crate::{number, text, Result};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) struct Account {
    pub client: Client,
    pub name: String,
    pub avatar: String,
    pub vip: bool,
}

pub(crate) struct Login {
    client: Client,
    key: String,
    pub url: Url,
}

pub(crate) enum Status {
    Expired,
    Waiting(Login, bool),
    Confirmed(Account),
}

impl Login {
    pub async fn start() -> Result<Self> {
        let client = http_builder()
            .cookie_store(true)
            .build()
            .map_err(|_| "无法初始化视频账号")?;
        let data = response_json(
            client.get("https://passport.bilibili.com/x/passport-login/web/qrcode/generate"),
        )
        .await?;
        let url = trusted(text(&data, &["/data/url"]), &["bilibili.com"])?;
        let key = text(&data, &["/data/qrcode_key"]);
        if key.is_empty() || key.len() > 512 {
            return Err("未取得登录二维码".into());
        }
        Ok(Self {
            client,
            key: key.into(),
            url,
        })
    }

    pub async fn poll(self) -> Result<Status> {
        let mut url = Url::parse("https://passport.bilibili.com/x/passport-login/web/qrcode/poll")
            .expect("固定的登录接口");
        url.query_pairs_mut().append_pair("qrcode_key", &self.key);
        let data = response_json(self.client.get(url)).await?;
        match data["data"]["code"].as_i64() {
            Some(86101) => return Ok(Status::Waiting(self, false)),
            Some(86090) => return Ok(Status::Waiting(self, true)),
            Some(86038) => return Ok(Status::Expired),
            Some(0) => (),
            _ => return Err("扫码登录失败，请重试".into()),
        }
        let user = bili_api(
            &self.client,
            "https://api.bilibili.com/x/web-interface/nav",
            &json!({}),
        )
        .await?;
        let user = &user["data"];
        if user["isLogin"] != true {
            return Err("无法验证哔哩哔哩账号".into());
        }
        Ok(Status::Confirmed(Account {
            client: self.client,
            name: text(user, &["/uname"]).into(),
            avatar: thumbnail(user, "/face"),
            vip: number(&user["vipStatus"]) == 1,
        }))
    }
}

fn thumbnail(data: &Value, key: &str) -> String {
    let raw = text(data, &[key]).replacen("http://", "https://", 1);
    trusted(&raw, &["hdslb.com", "biliimg.com"])
        .map(String::from)
        .unwrap_or_default()
}

pub(crate) fn bv(input: &str) -> Option<&str> {
    input.split(['/', '?', '&', '#', ' ']).find(|s| {
        s.starts_with("BV") && s.len() == 12 && s.bytes().all(|c| c.is_ascii_alphanumeric())
    })
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Origin {
    pub bv: String,
    pub cid: u64,
    pub quality: u64,
}

impl Origin {
    pub fn legacy(row: &Value) -> Option<Self> {
        let id = bv(row["bv"].as_str()?)?;
        let cid = number(&row["cid"]);
        // 旧版 qn 是列表下标，不是清晰度编号。
        (cid != 0).then(|| Self {
            bv: id.into(),
            cid,
            quality: 0,
        })
    }
}

pub(crate) struct Info {
    pub id: String,
    pub title: String,
    pub author: String,
    pub image: String,
    pub parts: Vec<Part>,
}
pub(crate) struct Part {
    pub cid: u64,
    pub label: String,
}
pub(crate) struct Stream {
    pub url: Url,
    pub duration: u64,
    pub quality: u64,
    pub choices: Vec<(u64, String)>,
}

impl Info {
    fn parse(id: &str, data: &Value) -> Result<Self> {
        let mut parts = Vec::new();
        for row in data["pages"].as_array().into_iter().flatten() {
            let cid = number(&row["cid"]);
            if cid > 0 {
                let name = text(row, &["/part"]);
                let n = parts.len() + 1;
                parts.push(Part {
                    cid,
                    label: format!("P{n}  {name}"),
                });
            }
        }
        if parts.is_empty() {
            let cid = number(&data["cid"]);
            if cid == 0 {
                return Err("视频没有可用分 P".into());
            }
            parts.push(Part {
                cid,
                label: "P1".into(),
            });
        }
        Ok(Self {
            id: id.into(),
            title: text(data, &["/title"]).into(),
            author: text(data, &["/owner/name"]).into(),
            image: thumbnail(data, "/pic"),
            parts,
        })
    }
}

pub(crate) async fn lookup(client: &Client, id: &str) -> Result<Info> {
    let view = bili_api(
        client,
        "https://api.bilibili.com/x/web-interface/view",
        &json!({"bvid":id}),
    )
    .await?;
    Info::parse(id, &view["data"])
}

impl Stream {
    fn parse(data: &Value) -> Result<Self> {
        // 本机解码器需要完整的 MP4 样本表，不能把 DASH 初始化片段当成整部视频。
        let Some([file]) = data["durl"].as_array().map(Vec::as_slice) else {
            return Err("该清晰度没有单文件 MP4，请选择其他清晰度或本地视频".into());
        };
        let url = cdn_url(text(file, &["/url"]))?;
        let duration = number(&data["timelength"]).max(number(&file["length"]));
        let quality = number(&data["quality"]);
        if duration == 0 || quality == 0 {
            return Err("服务端未返回视频时长或清晰度".into());
        }
        let mut choices = Vec::new();
        for (index, value) in data["accept_quality"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let code = number(value);
            if code == 0 {
                continue;
            }
            let raw = &data["accept_description"][index];
            let label = raw.as_str().unwrap_or_else(|| {
                text(
                    raw,
                    &["/display_desc", "/desc", "/new_description", "/quality"],
                )
            });
            choices.push((
                code,
                if label.is_empty() {
                    format!("QN {code}")
                } else {
                    label.to_owned()
                },
            ));
        }
        if !choices.iter().any(|(id, _)| *id == quality) {
            choices.push((quality, format!("QN {quality}")));
        }
        Ok(Self {
            url,
            duration,
            quality,
            choices,
        })
    }
}

pub(crate) async fn play_url(client: &Client, id: &str, cid: u64, quality: u64) -> Result<Stream> {
    let data = bili_api(
        client,
        "https://api.bilibili.com/x/player/playurl",
        &json!({
            "bvid":id,"cid":cid,"qn":quality,"fnval":1,"platform":"html5"
        }),
    )
    .await?;
    Stream::parse(&data["data"])
}

pub(crate) async fn cache(
    client: &Client,
    origin: &Origin,
    directory: &Path,
    progress: impl Fn(u8) + Send + Sync,
) -> Result<(tempfile::NamedTempFile, u64)> {
    // 编辑期间直链可能过期；提交时按分 P、清晰度重新申请，绝不静默切换画质。
    let stream = play_url(client, &origin.bv, origin.cid, origin.quality).await?;
    if stream.quality != origin.quality {
        return Err("所选清晰度已不可用，请重新选择".into());
    }
    let file = fetch_video(stream.url.into(), true, Some(directory), Some(&progress)).await?;
    tokio::task::spawn_blocking(move || {
        let movie = super::decode::Movie::open(file.path())?;
        Ok((file, movie.duration))
    })
    .await
    .map_err(|_| "无法校验缓存视频")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_uses_cid_and_server_quality_instead_of_array_positions() {
        let id = bv("https://www.bilibili.com/video/BV1ab411c7Xd/?p=2").unwrap();
        let info = Info::parse(
            id,
            &json!({"pages":[{"cid":0},{"cid":31,"part":"前奏"},{"cid":"42","part":"终章"}]}),
        )
        .unwrap();
        assert_eq!(info.parts[1].cid, 42);
        let stream = Stream::parse(&json!({"durl":[{"url":"https://media.bilivideo.com/v.mp4","length":4570}],"quality":32,"accept_quality":[80,64,32],"accept_description":["1080P",{"display_desc":"720P"},{"new_description":"清晰 480P"}]})).unwrap();
        assert_eq!(stream.duration, 4570);
        assert_eq!(stream.choices[2], (stream.quality, "清晰 480P".into()));
        assert_eq!(stream.choices[1], (64, "720P".into()));
        assert!(Info::parse(id, &json!({"pages":[]})).is_err());
        assert!(bv("BV1234").is_none());
    }
    #[test]
    fn incomplete_or_untrusted_files_are_not_offered_as_full_videos() {
        let file = json!({"url":"https://media.bilivideo.com/a.mp4"});
        assert!(
            Stream::parse(&json!({"quality":32,"timelength":4500,"durl":[file,file]})).is_err()
        );
        assert!(Stream::parse(
            &json!({"quality":32,"timelength":4500,"durl":[{"url":"https://example.org/a.mp4"}]})
        )
        .is_err());
        let origin=Origin::legacy(&json!({"bv":"BV1ab411c7Xd","cid":200,"qn":2,"streamBaseUrl":"https://media.bilivideo.com/a.mp4"})).unwrap();
        assert_eq!(
            serde_json::to_value(origin).unwrap(),
            json!({"bv":"BV1ab411c7Xd","cid":200,"quality":0})
        );
    }
}
