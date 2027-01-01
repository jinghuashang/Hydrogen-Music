use super::*;
use ncm_api_rs::{CryptoType, RequestOption};

pub(super) fn valid_id(value: &str) -> bool {
    value.parse::<u64>().is_ok_and(|id| id > 0) && value.bytes().all(|b| b.is_ascii_digit())
}
pub(super) fn valid_qr_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-=".contains(&b))
}

pub(super) fn query(route: &str, params: Value, cookie: &str) -> Result<Query> {
    validate_cookie(cookie)?;
    let mut q = Query::new();
    if !cookie.is_empty() {
        q = q.cookie(cookie);
    }
    let Value::Object(fields) = params else {
        return Err("音乐请求必须为对象".into());
    };
    for (k, v) in fields {
        if matches!(
            k.as_str(),
            "cookie"
                | "headers"
                | "domain"
                | "proxy"
                | "realIP"
                | "ua"
                | "url"
                | "path"
                | "randomCNIP"
                | "eapiConfig"
                | "__proto__"
        ) {
            continue;
        }
        let s = match v {
            Value::String(s) => s,
            Value::Number(v) => v.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Null => continue,
            Value::Array(items)
                if matches!(k.as_str(), "ids" | "tracks" | "displayList" | "randomList") =>
            {
                items
                    .iter()
                    .map(number)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            }
            _ => return Err("不支持的音乐请求参数".into()),
        };
        if s.len() > 131072 || k.len() > 64 {
            return Err("参数过长".into());
        }
        if matches!(
            k.as_str(),
            "id" | "uid" | "mvid" | "cid" | "pid" | "songId" | "ids" | "tracks"
        ) && !s.split(',').all(valid_id)
        {
            return Err("音乐资源编号无效".into());
        }
        if k == "limit" && !s.parse::<u32>().is_ok_and(|v| (1..=1000).contains(&v)) {
            return Err("请求数量无效".into());
        }
        q.params.insert(k, s);
    }
    if route == "/login/qr/check" && !q.get("key").is_some_and(valid_qr_key) {
        return Err("二维码无效".into());
    }
    if route == "/audio/match" && !(1..=15).contains(&q.get_i64("duration", 0)) {
        return Err("录音时长应为 1 至 15 秒".into());
    }
    Ok(q)
}

const PLAYER_URL: &str = "/song/url/v1";

// SDK 的 song_url_v1 固定走客户端接口；网页接口使用同一音质参数和当前请求的登录态。
fn player_request(q: &Query) -> std::result::Result<(Value, RequestOption), NcmError> {
    let ids = q
        .get("id")
        .ok_or_else(|| NcmError::InvalidParam("缺少歌曲编号".into()))?;
    let level = q.get("level").unwrap_or("standard");
    let mut data = json!({"ids":format!("[{ids}]"), "level":level, "encodeType":"flac"});
    if level == "sky" {
        data["immerseType"] = json!("c51");
    }
    let options = RequestOption {
        crypto: CryptoType::Weapi,
        cookie: q.cookie.clone(),
        ..Default::default()
    };
    Ok((data, options))
}

// 单一列表同时生成入口白名单和分派，绝不把外部路由当作上游 URL。
macro_rules! routes {
    ($($route:literal => $method:ident),+ $(,)?) => {
        pub fn supported(route:&str)->bool{matches!(route, $( $route | )+ PLAYER_URL | "/cloud" | "/listentogether/leave")}
        impl Provider {
            pub(super) async fn dispatch(&self,route:&str,q:&Query)->SdkResult{
                match route {
                    $($route=>self.api.$method(q).await,)+
                    PLAYER_URL => {
                        let (data, options) = player_request(q)?;
                        self.api.request("/api/song/enhance/player/url/v1", data, options).await
                    }
                    "/listentogether/leave"=>self.api.request("/api/listen/together/leave",json!({"roomId":q.get_or("roomId","")}),RequestOption{crypto:CryptoType::Eapi,cookie:q.cookie.clone(),..Default::default()}).await,
                    _=>Err(NcmError::InvalidParam("未知音乐服务接口".into()))
                }
            }
        }
    }
}
routes! {
    "/banner"=>banner,"/personalized"=>personalized,"/personalized/newsong"=>personalized_newsong,
    "/recommend/resource"=>recommend_resource,"/recommend/songs"=>recommend_songs,"/homepage/block/page"=>homepage_block_page,
    "/toplist"=>toplist,"/toplist/detail"=>toplist_detail,"/top/artists"=>top_artists,"/top/song"=>top_song,"/top/playlist"=>top_playlist,
    "/album"=>album,"/album/new"=>album_new,"/album/newest"=>album_newest,"/album/sublist"=>album_sublist,"/album/sub"=>album_sub,"/album/detail/dynamic"=>album_detail_dynamic,
    "/artist/sublist"=>artist_sublist,"/artists"=>artists,"/artist/top/song"=>artist_top_song,"/artist/album"=>artist_album,"/artist/follow/count"=>artist_follow_count,"/artist/sub"=>artist_sub,"/artist/mv"=>artist_mv,
    "/audio/match"=>audio_match,"/user/cloud"=>user_cloud,"/user/cloud/detail"=>user_cloud_detail,"/user/cloud/del"=>user_cloud_del,"/cloud/lyric_get"=>cloud_lyric_get,"/cloud/match"=>cloud_match,
    "/comment/music"=>comment_music,"/comment/like"=>comment_like,"/comment"=>comment,"/comment/mv"=>comment_mv,
    "/listentogether/status"=>listentogether_status,"/listentogether/room/create"=>listentogether_room_create,"/listentogether/room/check"=>listentogether_room_check,
    "/listentogether/accept"=>listentogether_accept,"/listentogether/sync/playlist/get"=>listentogether_sync_playlist_get,"/listentogether/play/command"=>listentogether_play_command,
    "/listentogether/sync/list/command"=>listentogether_sync_list_command,"/listentogether/heatbeat"=>listentogether_heatbeat,"/listentogether/heartbeat"=>listentogether_heatbeat,"/listentogether/end"=>listentogether_end,
    "/login/qr/key"=>login_qr_key,"/login/qr/check"=>login_qr_check,"/login"=>login,"/login/cellphone"=>login_cellphone,"/login/refresh"=>login_refresh,"/login/status"=>login_status,
    "/captcha/sent"=>captcha_sent,"/captcha/verify"=>captcha_verify,"/logout"=>logout,
    "/mv/sublist"=>mv_sublist,"/mv/detail"=>mv_detail,"/mv/url"=>mv_url,"/mv/sub"=>mv_sub,"/cloudsearch"=>cloudsearch,"/search"=>search,
    "/playlist/detail"=>playlist_detail,"/playlist/track/all"=>playlist_track_all,"/playlist/subscribe"=>playlist_subscribe,"/playlist/detail/dynamic"=>playlist_detail_dynamic,
    "/playlist/create"=>playlist_create,"/playlist/tracks"=>playlist_tracks,"/playlist/delete"=>playlist_delete,"/playmode/intelligence/list"=>playmode_intelligence_list,
    "/check/music"=>song_url,"/song/url"=>song_url,"/song/download/url"=>song_download_url,"/song/download/url/v1"=>song_download_url_v1,
    "/like"=>like,"/lyric"=>lyric,"/lyric/new"=>lyric_new,"/personal_fm"=>personal_fm,"/fm_trash"=>fm_trash,"/scrobble"=>scrobble,"/song/detail"=>song_detail,
    "/user/record"=>user_record,"/user/account"=>user_account,"/user/playlist"=>user_playlist,"/user/subcount"=>user_subcount,"/likelist"=>likelist,"/vip/info"=>vip_info,"/user/level"=>user_level,
}
