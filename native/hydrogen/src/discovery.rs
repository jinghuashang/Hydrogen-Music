//! 首页与搜索共用的音乐资源，直接解包不同接口返回的卡片。
use crate::{number, provider::Provider, text, Result};
use rand::seq::SliceRandom;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Song,
    Playlist,
    Artist,
    Album,
    Video,
}

#[derive(Clone, Default)]
pub(crate) struct Card {
    pub id: u64,
    pub title: String,
    pub subtitle: String,
    pub image: String,
    pub kind: Kind,
    #[cfg(feature = "desktop")]
    pub owner: u64,
    pub artist: u64,
}

impl Card {
    pub fn new(kind: Kind, id: u64, title: &str) -> Self {
        Self {
            kind,
            id,
            title: title.into(),
            ..Default::default()
        }
    }
    fn from_item(item: &Value, kind: Kind) -> Option<Self> {
        let item = item
            .pointer("/resource/playlist")
            .or_else(|| item.get("playlist").filter(|v| v.is_object()))
            .or_else(|| item.get("resource").filter(|v| v.get("name").is_some()))
            .unwrap_or(item);
        let id = ["id", "vid", "resourceId", "mvId"]
            .iter()
            .map(|k| number(&item[*k]))
            .find(|&n| n != 0)?;
        let title = text(
            item,
            &[
                "/name",
                "/title",
                "/uiElement/mainTitle/title",
                "/uiElement/mainTitle",
                "/uiElement/title",
            ],
        )
        .trim();
        if title.is_empty() {
            return None;
        }
        Some(Self {
            id,
            title: title.into(),
            kind,
            image: text(
                item,
                &[
                    "/coverImgUrl",
                    "/img1v1Url",
                    "/picUrl",
                    "/cover",
                    "/coverUrl",
                    "/imgurl",
                    "/blurPicUrl",
                    "/uiElement/image/imageUrl",
                    "/uiElement/image/url",
                ],
            )
            .into(),
            subtitle: text(
                item,
                &[
                    "/artist/name",
                    "/artists/0/name",
                    "/artistName",
                    "/updateFrequency",
                    "/creator/nickname",
                ],
            )
            .into(),
            #[cfg(feature = "desktop")]
            owner: number(&item["creator"]["userId"]),
            artist: if item["artist"]["name"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            {
                number(&item["artist"]["id"])
            } else {
                number(&item["artists"][0]["id"])
            },
        })
    }
}

pub(crate) fn cards(data: &Value, kind: Kind) -> Vec<Card> {
    let fields: &[&str] = match kind {
        Kind::Artist => &["/artists", "/result/artists", "/data"],
        Kind::Album => &["/albums", "/hotAlbums", "/result/albums", "/data"],
        Kind::Video => &["/result/mvs", "/result/videos", "/mvs", "/data"],
        _ => &[
            "/playlist",
            "/result/playlists",
            "/list",
            "/result",
            "/recommend",
            "/feature",
            "/playlists",
            "/data",
        ],
    };
    fields
        .iter()
        .find_map(|field| data.pointer(field)?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| Card::from_item(v, kind))
        .collect()
}

// Web 端只列站内资源；桌面还能展示活动、外链和没有跳转目标的宣传图。
fn banner_items(data: &Value) -> impl Iterator<Item = (&Value, &str)> {
    data["banners"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let image = text(item, &["/pic", "/imageUrl"]);
            (!image.is_empty()).then_some((item, image))
        })
}

fn banner_target(item: &Value) -> Option<(Kind, u64)> {
    let mut kind = match number(&item["targetType"]) {
        1 => Some(Kind::Song),
        10 => Some(Kind::Album),
        1000 => Some(Kind::Playlist),
        1006 => Some(Kind::Artist),
        1004 | 1014 => Some(Kind::Video),
        _ => None,
    };
    let mut id = number(&item["targetId"]);
    if kind.is_none() || id == 0 {
        let (protocol, rest) = item["url"].as_str()?.split_once("://")?;
        if !protocol.eq_ignore_ascii_case("orpheus") {
            return None;
        }
        let (name, path) = rest.split_once('/')?;
        let linked = match name.to_ascii_lowercase().as_str() {
            "song" => Kind::Song,
            "album" => Kind::Album,
            "playlist" => Kind::Playlist,
            "artist" => Kind::Artist,
            "mv" => Kind::Video,
            _ => return None,
        };
        kind.get_or_insert(linked);
        if id == 0 {
            let digits = path.split(['?', '#', '/']).next()?;
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            id = digits.parse().ok()?;
        }
    }
    (id != 0).then_some((kind?, id))
}

pub(crate) fn banners(data: &Value) -> Vec<Card> {
    banner_items(data)
        .filter_map(|(item, image)| {
            let (kind, id) = banner_target(item)?;
            let mut card = Card::new(
                kind,
                id,
                text(item, &["/song/name", "/typeTitle", "/title"]),
            );
            card.image = image.into();
            Some(card)
        })
        .collect()
}

#[cfg(feature = "desktop")]
pub(crate) struct Banner {
    pub image: String,
    pub label: String,
    pub target: Option<(Kind, u64)>,
    pub link: Option<String>,
}

#[cfg(feature = "desktop")]
pub(crate) fn desktop_banners(data: &Value) -> Vec<Banner> {
    banner_items(data)
        .map(|(item, image)| {
            let link = item["url"].as_str().and_then(|raw| {
                let url = reqwest::Url::parse(raw).ok()?;
                (matches!(url.scheme(), "https" | "http")
                    && url.username().is_empty()
                    && url.password().is_none())
                .then(|| url.to_string())
            });
            Banner {
                image: image.into(),
                label: text(item, &["/typeTitle", "/title"]).into(),
                target: banner_target(item),
                link,
            }
        })
        .collect()
}

#[cfg(feature = "desktop")]
pub(crate) fn newest_songs(data: &Value) -> Vec<crate::Track> {
    data["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let mut track = crate::online_track(row, None)?;
            let cover = text(row, &["/picUrl", "/blurPicUrl"]);
            if !cover.is_empty() {
                track.cover = cover.replacen("http://", "https://", 1);
            }
            if let Some(title) = row["name"].as_str().filter(|s| !s.is_empty()) {
                track.title.clear();
                track.title.push_str(title);
            }
            Some(track)
        })
        .take(10)
        .collect()
}

fn from_blocks(body: &Value, kind: Kind) -> Vec<Card> {
    let mut list = Vec::new();
    for block in body["data"]["blocks"].as_array().into_iter().flatten() {
        let hint = format!(
            "{} {}",
            text(block, &["/blockCode"]),
            text(block, &["/showType"])
        )
        .to_uppercase();
        let keywords: &[&str] = match kind {
            Kind::Playlist => &["PLAYLIST", "SONGLIST", "歌单", "RCMD", "个性化", "推荐"],
            Kind::Artist => &["ARTIST", "SINGER", "歌手", "艺人"],
            _ => &["ALBUM", "NEW_DISK", "专辑", "新碟"],
        };
        let matches = keywords.iter().any(|k| hint.contains(k));
        for creative in block["creatives"].as_array().into_iter().flatten() {
            for res in creative["resources"].as_array().into_iter().flatten() {
                let tag = text(res, &["/resourceType"]).to_ascii_lowercase();
                let key = match kind {
                    Kind::Artist => "artist",
                    Kind::Album => "album",
                    _ => "playlist",
                };
                let child = res
                    .get(key)
                    .filter(|v| number(&v["id"]) != 0 && v["name"].is_string());
                if child.is_none()
                    && tag != key
                    && !(kind == Kind::Playlist && tag == "list")
                    && !(matches
                        && !matches!(
                            tag.as_str(),
                            "song" | "list" | "playlist" | "album" | "artist" | "video" | "mv"
                        ))
                {
                    continue;
                }
                if let Some(mut card) = Card::from_item(child.unwrap_or(res), kind) {
                    if child.is_none() {
                        let id = number(&res["resourceId"]);
                        if id != 0 {
                            card.id = id;
                        }
                        let title = text(
                            res,
                            &[
                                "/uiElement/mainTitle/title",
                                "/uiElement/mainTitle",
                                "/uiElement/title",
                            ],
                        )
                        .trim();
                        if !title.is_empty() {
                            card.title.clear();
                            card.title.push_str(title);
                        }
                    }
                    if child.is_none() || card.image.is_empty() {
                        let image = text(
                            res,
                            &[
                                "/uiElement/image/imageUrl",
                                "/uiElement/image/url",
                                "/coverUrl",
                                "/picUrl",
                            ],
                        );
                        if !image.is_empty() {
                            card.image.clear();
                            card.image.push_str(image);
                        }
                    }
                    if !list.iter().any(|c: &Card| c.id == card.id) {
                        list.push(card);
                    }
                }
            }
        }
    }
    list
}

pub(crate) const SECTIONS: [(Kind, &str, &str); 3] = [
    (Kind::Playlist, "RECOMMENDED SONG LIST", "推荐歌单"),
    (Kind::Artist, "RECOMMENDED ARTISTS", "推荐歌手"),
    (Kind::Album, "NEWEST ALBUM", "最新专辑"),
];

fn merge(items: &mut Vec<Card>, more: impl IntoIterator<Item = Card>, limit: usize) {
    for card in more {
        if items.len() >= limit {
            break;
        }
        if !items.iter().any(|c| c.id == card.id) {
            items.push(card);
        }
    }
}

// /recommend/resource 有多个可同时存在的数组。旧版响应才需要递归寻找 playlist 节点。
fn merge_resources(items: &mut Vec<Card>, body: &Value, limit: usize) {
    fn nested(items: &mut Vec<Card>, value: &Value, limit: usize, depth: u8) {
        if depth > 12 || items.len() >= limit {
            return;
        }
        match value {
            Value::Object(obj) => {
                if let Some(pl) = obj.get("playlist") {
                    merge(items, Card::from_item(pl, Kind::Playlist), limit);
                }
                for child in obj.values() {
                    nested(items, child, limit, depth + 1);
                }
            }
            Value::Array(arr) => {
                for child in arr {
                    nested(items, child, limit, depth + 1);
                }
            }
            _ => (),
        }
    }
    let before = items.len();
    let rows = [
        "/recommend",
        "/feature",
        "/result",
        "/data/recommend",
        "/data/feature",
        "/playlists",
        "/data",
    ]
    .into_iter()
    .filter_map(|path| body.pointer(path)?.as_array())
    .flatten();
    merge(
        items,
        rows.filter_map(|row| Card::from_item(row, Kind::Playlist)),
        limit,
    );
    if items.len() == before {
        nested(items, body, limit, 0);
    }
}

pub(crate) async fn recommendations(api: &Provider, cookie: &str, kind: Kind) -> Result<Vec<Card>> {
    let (path, limit) = match kind {
        Kind::Playlist => ("/personalized", 10),
        Kind::Artist => ("/top/artists", 50),
        Kind::Album => ("/album/new", 10),
        _ => return Err("未知推荐类型".into()),
    };
    let mut items = Vec::new();
    if !cookie.is_empty() {
        let params = json!({"refresh":true, "timestamp":chrono::Utc::now().timestamp_millis()});
        if let Ok(data) = api.call("/homepage/block/page", params, cookie).await {
            items = from_blocks(&data, kind);
        }
        if items.len() < limit && kind == Kind::Playlist {
            let params = json!({"timestamp":chrono::Utc::now().timestamp_millis()});
            if let Ok(data) = api.call("/recommend/resource", params, cookie).await {
                merge_resources(&mut items, &data, limit);
            }
        }
    }
    if items.len() < limit {
        let mut params = json!({"limit":limit});
        match kind {
            Kind::Artist => params["type"] = 1.into(),
            Kind::Album => params["area"] = "all".into(),
            _ => (),
        }
        match api.call(path, params, cookie).await {
            Ok(data) => merge(&mut items, cards(&data, kind), limit),
            Err(e) if items.is_empty() => return Err(e),
            Err(_) => (),
        }
    }
    if kind == Kind::Artist {
        // 原版随机抽五个下标，再按源列表顺序展示。
        if items.len() > 5 {
            let mut selected = vec![false; items.len()];
            selected[..5].fill(true);
            selected.shuffle(&mut rand::thread_rng());
            let mut keep = selected.into_iter();
            items.retain(|_| keep.next().unwrap());
        }
    } else {
        items.truncate(limit);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_preserves_distinct_cards_without_promoting_songs_to_playlists() {
        let data = json!({"data":{"blocks":[{"blockCode":"PLAYLIST", "creatives":[{"resources":[
            {"resourceId":"20", "resourceType":"list", "uiElement":{"mainTitle":{"title":"推荐"},"image":{"imageUrl":"cover"}}},
            {"resourceId":20,"resourceType":"playlist","title":"重复"},
            {"resourceId":21,"resourceType":"song","title":"单曲","album":{"id":2,"name":"专辑","artist":{"id":4,"name":"歌手"}}}
        ]}]}]}});
        let lists = from_blocks(&data, Kind::Playlist);
        assert_eq!(lists.len(), 1);
        assert_eq!((lists[0].id, lists[0].image.as_str()), (20, "cover"));
        assert_eq!(from_blocks(&data, Kind::Album)[0].artist, 4);
    }

    #[test]
    fn recommendations_merge_multiple_resource_arrays_then_deep_legacy_playlists() {
        let mut items = vec![Card::new(Kind::Playlist, 4, "已有")];
        merge_resources(
            &mut items,
            &json!({
                "recommend":[{"id":"4","name":"重复"}],
                "feature":[{"resource":{"playlist":{"id":5,"name":"精选"}}}],
                "data":{"recommend":[{"resource":{"id":"6","name":"发现"}}]}
            }),
            10,
        );
        merge_resources(
            &mut items,
            &json!({"data":{"rows":[{"extra":{"playlist":{"id":7,"name":"嵌套"}}}]}}),
            10,
        );
        assert_eq!(items.iter().map(|c| c.id).collect::<Vec<_>>(), [4, 5, 6, 7]);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn newest_uses_the_row_image_but_the_nested_song_and_artist_ids() {
        let songs = newest_songs(&json!({"result":[{
            "id":9,"name":"推荐版本","blurPicUrl":"http://image.test/art",
            "song":{"id":21,"name":"版本","artists":[{"id":42,"name":"作者"}],
                "album":{"picUrl":"https://image.test/other"}}
        }]}));
        assert_eq!(songs[0].cover, "https://image.test/art");
        assert_eq!(songs[0].title, "推荐版本");
        assert_eq!(songs[0].id, "21");
        assert_eq!(songs[0].artist_ids, [42]);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn banners_keep_campaigns_without_exposing_non_web_schemes_as_links() {
        let data = json!({"banners":[
            {"pic":"a","url":"orpheus://album/55?source=home"},
            {"imageUrl":"b","typeTitle":"活动","url":"https://music.163.com/"},
            {"imageUrl":"c","url":"file:///local"},
            {"pic":"d","targetType":1,"url":"orpheus://song/77"}
        ]});
        let slides = desktop_banners(&data);
        assert_eq!(slides[0].target, Some((Kind::Album, 55)));
        assert_eq!(slides[1].link.as_deref(), Some("https://music.163.com/"));
        assert!(slides[2].link.is_none() && slides[2].target.is_none());
        assert_eq!(slides[3].target, Some((Kind::Song, 77)));
        assert_eq!(
            banners(&data)
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            [55, 77]
        );
    }
}
