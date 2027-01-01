use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{borrow::Cow, path::PathBuf};

mod discovery;
pub mod download;
pub mod gateway;
pub mod library;
pub mod lyrics;
pub mod provider;
#[cfg(feature = "desktop")]
pub mod updates;
pub mod video;
pub mod web;

#[cfg(feature = "desktop")]
pub mod audio;
#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(feature = "desktop")]
pub mod recognition;
#[cfg(feature = "desktop")]
pub mod system;

pub type Result<T, E = String> = std::result::Result<T, E>;

// egui 逐码点排版。先把可组合的字母和附标合成同一字形，不改写元数据、路径或搜索输入。
fn nfc<'a>(text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    static NFC: icu_normalizer::ComposingNormalizerBorrowed<'static> =
        icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    let text = text.into();
    match NFC.normalize(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(composed) => Cow::Owned(composed),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artist_ids: Vec<u64>,
    pub album: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_id: Option<u64>,
    pub duration_ms: u64,
    pub path: Option<PathBuf>,
    pub cover: String,
    pub bitrate: u32,
    pub sample_rate: u32,
    pub bits: u32,
    pub format: String,
    pub mv_id: u64,
    #[serde(skip)]
    pub blocked_reason: String,
}

impl Track {
    pub fn artist(&self) -> String {
        if self.artists.is_empty() {
            "未知歌手".into()
        } else {
            self.artists.join(" / ")
        }
    }

    pub fn local(&self) -> bool {
        self.path.is_some()
    }

    pub(crate) fn quality_label(&self) -> String {
        use std::fmt::Write;
        let mut value = String::new();
        if self.sample_rate > 0 {
            let _ = write!(value, "{}KHz/", self.sample_rate as f32 / 1000.);
        }
        if self.bits > 0 {
            let _ = write!(value, "{}Bits/", self.bits);
        }
        if self.bitrate > 0 {
            let _ = write!(value, "{}Kbps/", self.bitrate.saturating_add(500) / 1000);
        }
        value.pop();
        value
    }
}

pub fn number(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

pub fn text<'a>(data: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|key| data.pointer(key)?.as_str().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

fn online_track(row: &Value, privilege: Option<&Value>) -> Option<Track> {
    let song = ["simpleSong", "song", "data"]
        .iter()
        .find_map(|k| row.get(k).filter(|v| v.is_object()))
        .unwrap_or(row);
    let id = [&song["id"], &row["songId"], &row["id"]]
        .into_iter()
        .map(number)
        .find(|n| *n != 0)?;
    let title = text(song, &["/name", "/title"]);
    let title = if title.is_empty() {
        text(row, &["/songName", "/fileName", "/name"])
    } else {
        title
    };
    if title.is_empty() {
        return None;
    }
    let (mut artists, artist_ids): (Vec<String>, Vec<u64>) = song["ar"]
        .as_array()
        .or_else(|| song["artists"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|artist| {
            let name = artist["name"].as_str().or_else(|| artist.as_str())?;
            Some((name.to_owned(), number(&artist["id"])))
        })
        .unzip();
    if artists.is_empty() {
        if let Some(name) = row["artist"].as_str() {
            artists.push(name.into());
        }
    }
    let album = text(song, &["/al/name", "/album/name", "/album"]);
    let cover = text(
        song,
        &[
            "/al/picUrl",
            "/al/blurPicUrl",
            "/al/coverImgUrl",
            "/album/picUrl",
            "/album/blurPicUrl",
            "/album/coverImgUrl",
            "/picUrl",
            "/coverUrl",
            "/coverImgUrl",
        ],
    );
    let cover = if cover.is_empty() {
        text(row, &["/picUrl", "/cover"])
    } else {
        cover
    };
    let privilege = privilege.unwrap_or(&song["privilege"]);
    let restricted = privilege["pl"] == 0 && privilege["dl"] == 0;
    let blocked_reason = if song["st"].as_i64().is_some_and(|s| s < 0)
        || restricted && privilege["st"].as_i64().is_some_and(|s| s < 0)
    {
        "无版权"
    } else if restricted && privilege["subp"] != 1 {
        "付费歌曲"
    } else {
        ""
    };
    Some(Track {
        id: id.to_string(),
        blocked_reason: blocked_reason.into(),
        title: title.into(),
        artists,
        artist_ids,
        album_id: [
            number(&song["al"]["id"]),
            number(&song["album"]["id"]),
            number(&song["al"]),
        ]
        .into_iter()
        .find(|&id| id != 0),
        album: if album.is_empty() {
            text(row, &["/album"])
        } else {
            album
        }
        .into(),
        duration_ms: number(&song["dt"]).max(number(&song["duration"])),
        cover: cover.replacen("http://", "https://", 1),
        mv_id: number(&song["mv"]).max(number(&song["mvid"])),
        bitrate: number(&row["bitrate"]) as u32,
        ..Track::default()
    })
}

pub fn tracks(data: &Value) -> Vec<Track> {
    let rows = data.as_array().or_else(|| {
        [
            "/songs",
            "/result/songs",
            "/playlist/tracks",
            "/data/dailySongs",
            "/data/songs",
            "/data/list",
            "/hotSongs",
            "/weekData",
            "/allData",
            "/result",
            "/data",
        ]
        .iter()
        .find_map(|key| data.pointer(key)?.as_array())
    });
    match rows {
        Some(items) => {
            let privileges = data.get("privileges").and_then(Value::as_array);
            items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let privilege = privileges.and_then(|list| list.get(i)).filter(|p| {
                        p.get("id").is_none() || number(&p["id"]) == number(&item["id"])
                    });
                    online_track(item, privilege)
                })
                .collect()
        }
        None => online_track(data, None).into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn song_restrictions_follow_matching_privileges_not_filtered_row_numbers() {
        let data = json!({"songs":[{}, {"id":1,"name":"A"},{"id":2,"name":"B"},
            {"id":3,"name":"C","st":-1},{"id":4,"name":"D"},{"id":5,"name":"E"}],
            "privileges":[null,{"id":1,"st":-1,"pl":0,"dl":0},{"id":2,"pl":0,"dl":0},
            null,{"id":4,"pl":0,"dl":0,"subp":1},{"id":99,"pl":0,"dl":0}]});
        let songs = tracks(&data);
        assert_eq!(
            songs
                .iter()
                .map(|s| s.blocked_reason.as_str())
                .collect::<Vec<_>>(),
            ["无版权", "付费歌曲", "无版权", "", ""]
        );
    }

    #[test]
    fn normalizes_fm_recommendations_and_cloud_files_without_making_remote_paths_local() {
        let fm = tracks(
            &json!({"data":[{"id":"7","name":"午夜","duration":65000,"artists":[{"name":"甲"},{"name":"乙"}]}]}),
        );
        assert_eq!(fm[0].duration_ms, 65000);
        assert_eq!(fm[0].artist(), "甲 / 乙");
        let radio = tracks(
            &json!({"id":8, "name":"晨光", "al":19, "album":{"blurPicUrl":"http://example.com/art.png"}}),
        );
        assert_eq!(radio[0].album_id, Some(19));
        assert_eq!(radio[0].cover, "https://example.com/art.png");
        let cloud = tracks(
            &json!({"data":[{"songId":9,"fileName":"cloud.mp3","artist":"甲","path":"/tmp","simpleSong":{"id":9,"dt":2300}}]}),
        );
        assert_eq!(cloud[0].title, "cloud.mp3");
        assert!(!cloud[0].local());
        let latest = tracks(
            &json!({"result":[{"id":11,"song":{"id":12,"name":"新歌","al":{"name":"唱片"}}}]}),
        );
        assert_eq!(latest[0].id, "12");
        assert_eq!(latest[0].album, "唱片");
        let nested = tracks(
            &json!({"songs":[{"id":45,"name":"合唱","ar":[{"id":9,"name":"A"},{"name":"B"},{"id":7,"name":"C"}],"al":{"id":3,"name":"专辑"}}]}),
        );
        assert_eq!(nested[0].artist_ids, [9, 0, 7]);
        assert_eq!(nested[0].album_id, Some(3));
    }
}
