//! 服务端渲染的独立曲库。浏览器只接收曲目 ID，不接收用户的绝对路径。
use crate::{
    discovery::{self, Card, Kind},
    library, lyrics,
    provider::Provider,
    tracks, Track,
};
use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use std::{fmt::Write, path::PathBuf, sync::Arc};
use tokio::sync::RwLock;
use tower::ServiceExt;
use tower_http::services::ServeFile;

struct Site {
    provider: Provider,
    roots: Vec<PathBuf>,
    list: RwLock<Option<Arc<Vec<Track>>>>,
}
type Shared = Arc<Site>;
#[derive(Default, Deserialize)]
#[serde(default)]
struct Browse {
    q: String,
    play: String,
    page: usize,
    refresh: bool,
    source: String,
    id: String,
    group: String,
    section: String,
}

pub fn router(provider: Provider, roots: Vec<PathBuf>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/music/audio/{id}", get(audio))
        .route("/music/cover/{id}", get(cover))
        .route("/music/play/{id}", get(online))
        .route(
            "/music/icon.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../../../img/icon.png").as_slice(),
                )
            }),
        )
        .route(
            "/music/gilroy.woff",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/woff")],
                    include_bytes!("../../../src/assets/fonts/Gilroy-ExtraBold.woff").as_slice(),
                )
            }),
        )
        .route(
            "/music/geometos.woff",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/woff")],
                    include_bytes!("../../../src/assets/fonts/Geometos.woff").as_slice(),
                )
            }),
        )
        .route(
            "/music/bender.woff",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/woff")],
                    include_bytes!("../../../src/assets/fonts/Bender-Bold.woff").as_slice(),
                )
            }),
        )
        .route(
            "/music/font.otf",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/otf")],
                    include_bytes!("../../../src/assets/fonts/SourceHanSansCN-Bold.otf").as_slice(),
                )
            }),
        )
        .with_state(Arc::new(Site {
            provider,
            roots,
            list: RwLock::new(None),
        }))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn url(q: &Browse, play: &str, page: usize, refresh: bool) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").expect("fixed base URL");
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in [
            ("source", q.source.as_str()),
            ("q", &q.q),
            ("id", &q.id),
            ("group", &q.group),
            ("play", play),
        ] {
            if !v.is_empty() {
                pairs.append_pair(k, v);
            }
        }
        if page > 0 {
            pairs.append_pair("page", &page.to_string());
        }
        if refresh {
            pairs.append_pair("refresh", "true");
        }
    }
    esc(&url.as_str()["http://localhost".len()..])
}
impl Site {
    async fn library(&self, refresh: bool) -> crate::Result<Arc<Vec<Track>>> {
        if !refresh {
            if let Some(list) = self.list.read().await.as_ref() {
                return Ok(list.clone());
            }
        }
        let mut db = self.list.write().await;
        if !refresh {
            if let Some(list) = db.as_ref() {
                return Ok(list.clone());
            }
        }
        let dirs = self.roots.clone();
        let items = tokio::task::spawn_blocking(move || library::scan(&dirs, |_| true))
            .await
            .map_err(|e| e.to_string())??;
        let list = Arc::new(items);
        *db = Some(list.clone());
        Ok(list)
    }
    async fn file(&self, id: &str) -> Result<PathBuf, StatusCode> {
        let list = self
            .library(false)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let p = list
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.path.clone())
            .ok_or(StatusCode::NOT_FOUND)?;
        if !library::allowed(&p, &self.roots) {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(p)
    }
}
async fn audio(
    State(site): State<Shared>,
    Path(id): Path<String>,
    req: Request,
) -> Result<Response, StatusCode> {
    let path = site.file(&id).await?;
    let res = ServeFile::new(path)
        .oneshot(req)
        .await
        .unwrap_or_else(|never| match never {});
    Ok(res.into_response())
}
async fn cover(State(site): State<Shared>, Path(id): Path<String>) -> Result<Response, StatusCode> {
    let path = site.file(&id).await?;
    let picture = tokio::task::spawn_blocking(move || library::cover(&path))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(match picture {
        Some((mime, data)) => ([(header::CONTENT_TYPE, mime)], Body::from(data)).into_response(),
        None => Redirect::temporary("/music/icon.png").into_response(),
    })
}
async fn online(
    State(site): State<Shared>,
    Path(id): Path<String>,
) -> Result<Redirect, StatusCode> {
    if !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let stream = site
        .provider
        .stream_url(&id, "standard", "")
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(Redirect::temporary(&stream.url))
}

fn section(body: &mut String, en: &str, title: &str, link: &str) {
    let _ = write!(
        body,
        r#"<div class=rule><b>{en}</b><i></i><a class=refresh href="{link}" title=刷新 aria-label=刷新><svg viewBox='0 0 24 24' width='14' height='14' fill='none' stroke='currentColor' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round' aria-hidden='true'><path d='M20 12a8 8 0 1 1-2.34-5.66'/><path d='M20 4.5V8h-3.5'/></svg></a></div><h1>{title}</h1>"#
    );
}
fn resource(card: &Card) -> String {
    let kind = match card.kind {
        Kind::Playlist => "playlist",
        Kind::Album => "album",
        Kind::Artist => "artist",
        Kind::Song => "song",
        Kind::Video => "mv",
    };
    format!("/?source={kind}&amp;id={}", card.id)
}
fn remote_image(uri: &str) -> String {
    if let Some(uri) = uri.strip_prefix("http://") {
        format!("https://{}", esc(uri))
    } else if uri.starts_with("https://") {
        esc(uri)
    } else {
        "/music/icon.png".into()
    }
}
fn gallery(body: &mut String, result: crate::Result<Vec<Card>>) {
    body.push_str("<div class=grid>");
    match result {
        Ok(items) if items.is_empty() => body.push_str("<p>暂无推荐</p>"),
        Ok(items) => {
            for item in items {
                let class = if item.kind == Kind::Artist {
                    "artist"
                } else {
                    "cover"
                };
                let _ = write!(
                    body,
                    r#"<article class="{class}"><a href="{}"><img loading=lazy src="{}" alt=""><strong>{}</strong></a>"#,
                    resource(&item),
                    remote_image(&item.image),
                    esc(&item.title)
                );
                if item.kind == Kind::Album && !item.subtitle.is_empty() {
                    let by = esc(&item.subtitle);
                    if item.artist == 0 {
                        let _ = write!(body, "<small>{by}</small>");
                    } else {
                        let _ = write!(
                            body,
                            "<small><a href='/?source=artist&amp;id={}'>{by}</a></small>",
                            item.artist
                        );
                    }
                }
                body.push_str("</article>");
            }
        }
        Err(e) => {
            let _ = write!(body, "<p role=alert>{}</p>", esc(&e));
        }
    }
    body.push_str("</div>");
}

fn section_id(kind: Kind) -> &'static str {
    match kind {
        Kind::Artist => "artists",
        Kind::Album => "albums",
        _ => "playlists",
    }
}

async fn discovery_page(api: &Provider, body: &mut String) {
    let (banners, newest, playlists, artists, albums) = tokio::join!(
        api.call("/banner", json!({"type":3}), ""),
        api.call("/personalized/newsong", json!({"limit":10}), ""),
        discovery::recommendations(api, "", Kind::Playlist),
        discovery::recommendations(api, "", Kind::Artist),
        discovery::recommendations(api, "", Kind::Album)
    );
    body.push_str("<div class=deck><div class=banner><span class=breaking>BREAKING NEWS</span>");
    let slides = banners.as_ref().map(discovery::banners).unwrap_or_default();
    let mut count = 0;
    for card in slides.iter().filter(|card| card.kind != Kind::Video) {
        let hidden = if count == 0 { "" } else { " hidden" };
        let _ = write!(
            body,
            r#"<a href="{}"{hidden}><img src="{}" alt="{}"></a>"#,
            resource(card),
            remote_image(&card.image),
            esc(&card.title)
        );
        count += 1;
    }
    if count == 0 {
        body.push_str("<p role=alert>暂无轮播</p>");
    } else if count > 1 {
        body.push_str("<div class=slides>");
        for n in 1..=count {
            let _ = write!(
                body,
                "<button type=button aria-label='第 {n} 张' aria-pressed={}></button>",
                n == 1
            );
        }
        body.push_str("</div>");
    }
    let today = chrono::Local::now();
    let _=write!(body,"</div><a class=daily href='/?source=daily'><b>每 日<small>DAILY RECOMMENDATION</small>推 荐</b><i>▷</i><time>{}<br>{}</time></a><div class=latest><h2>最新歌曲</h2><div>",today.format("%m"),today.format("%d"));
    match newest {
        Ok(data) => {
            for song in tracks(&data) {
                let _=write!(body,"<a href='/?source=song&amp;id={0}&amp;play={0}'><img src=\"{1}\" alt=''><span>{2}<small>{3}</small></span>▷</a>",esc(&song.id),remote_image(&song.cover),esc(&song.title),esc(&song.artist()));
            }
        }
        Err(e) => {
            let _ = write!(body, "<p role=alert>{}</p>", esc(&e));
        }
    }
    body.push_str("</div></div></div>");
    for ((kind, en, cn), result) in discovery::SECTIONS
        .into_iter()
        .zip([playlists, artists, albums])
    {
        let anchor = section_id(kind);
        let _ = write!(body, "<section id='{anchor}'>");
        section(
            body,
            en,
            cn,
            &format!("/?source=home&amp;refresh=true#{anchor}"),
        );
        gallery(body, result);
        body.push_str("</section>");
    }
}

async fn index(State(site): State<Shared>, Query(mut q): Query<Browse>) -> Html<String> {
    const NUM: usize = 60;
    let local = q.source.is_empty() || q.source == "local";
    if q.source == "home" && !q.section.is_empty() {
        let mut body = String::new();
        if let Some((kind, _, _)) = discovery::SECTIONS
            .into_iter()
            .find(|(kind, _, _)| section_id(*kind) == q.section)
        {
            gallery(
                &mut body,
                discovery::recommendations(&site.provider, "", kind).await,
            );
        }
        return Html(body);
    }
    let mut body = String::from(include_str!("web/header.html"));
    let mut player = String::new();
    let query = q.q.trim().to_lowercase();
    let _=write!(body,"<header><div class=brand><a class=logo href='/?source=home'>Hydrogen</a><form role=search><input type=search aria-label='搜索音乐' name=q placeholder='SEARCH' value=\"{}\"><input type=hidden name=source value='{}'>",esc(&q.q),if local{"local"}else{"online"});
    if local && !q.group.is_empty() {
        let _ = write!(
            body,
            r#"<input type=hidden name=group value="{}">"#,
            esc(&q.group)
        );
    }
    body.push_str("<button aria-label='搜索'>↵</button></form></div><nav aria-label=主导航>");
    for (name, label) in [
        ("home", "首页"),
        ("charts", "排行"),
        ("online", "最新歌曲"),
        ("local", "我的音乐"),
    ] {
        let current = if q.source == name || (local && name == "local") {
            " aria-current=page"
        } else {
            ""
        };
        let _ = write!(body, "<a href='/?source={name}'{current}>{label}</a>");
    }
    body.push_str("</nav></header><main>");
    if q.source == "home" {
        discovery_page(&site.provider, &mut body).await;
        body.push_str("</main></body></html>");
        return Html(body);
    }
    let (en, title) = match q.source.as_str() {
        "charts" => ("TOP LIST", "排行"),
        "playlist" => ("PLAYLIST", "歌单"),
        "album" => ("ALBUM", "专辑"),
        "artist" => ("ARTIST", "热门单曲"),
        "song" => ("SONG", "歌曲"),
        "daily" => ("DAILY RECOMMENDATION", "每日推荐"),
        "online" if query.is_empty() => ("NEWEST SONGS", "最新歌曲"),
        "online" => ("SEARCH", "搜索结果"),
        _ => ("LOCAL MUSIC", "本地音乐"),
    };
    if q.source == "charts" {
        section(&mut body, en, title, &url(&q, &q.play, q.page, true));
        match site.provider.call("/toplist", json!({}), "").await {
            Ok(data) => {
                let boards = discovery::cards(&data, Kind::Playlist);
                if q.id.is_empty() {
                    if let Some(first) = boards.first() {
                        q.id = first.id.to_string();
                    }
                }
                body.push_str("<div class=boards>");
                for card in boards.iter().take(12) {
                    let current = if card.id.to_string() == q.id {
                        "aria-current=page"
                    } else {
                        ""
                    };
                    let _=write!(body,"<a href='/?source=charts&amp;id={}' {current}><img src=\"{}\" alt=''><strong>{}</strong><small>{}</small></a>",card.id,remote_image(&card.image),esc(&card.title),esc(&card.subtitle));
                }
                body.push_str("</div>");
            }
            Err(e) => {
                let _ = write!(body, "<p role=alert>{}</p></main></body></html>", esc(&e));
                return Html(body);
            }
        }
    }
    let page = q.page.min(10000);
    let start = page * NUM;
    let result = if local {
        site.library(q.refresh).await
    } else {
        let (route, args) = match q.source.as_str() {
            "daily" => ("/recommend/songs", json!({})),
            "artist" => ("/artist/top/song", json!({"id":q.id})),
            "album" => ("/album", json!({"id":q.id})),
            "song" => ("/song/detail", json!({"ids":q.id})),
            "playlist" | "charts" => (
                "/playlist/track/all",
                json!({"id":q.id,"offset":start,"limit":NUM}),
            ),
            _ if !query.is_empty() => (
                "/cloudsearch",
                json!({"keywords":q.q,"limit":NUM,"offset":start}),
            ),
            _ => ("/personalized/newsong", json!({"limit":30})),
        };
        site.provider
            .call(route, args, "")
            .await
            .map(|data| Arc::new(tracks(&data)))
    };
    let list = match result {
        Ok(list) => list,
        Err(e) => {
            let _ = write!(body, "<p role=alert>{}</p></main></body></html>", esc(&e));
            return Html(body);
        }
    };
    if local {
        body.push_str("<div class=library><aside class=sidebar><h2>本地管理</h2>");
        let mut groups = std::collections::BTreeMap::<&str, usize>::new();
        for track in list.iter() {
            *groups.entry(&track.album).or_default() += 1;
        }
        let mut target = Browse {
            source: "local".into(),
            q: q.q.clone(),
            ..Default::default()
        };
        let _ = write!(
            body,
            "<a href=\"{}\">全部音乐 <small>{}</small></a>",
            url(&target, "", 0, false),
            list.len()
        );
        for (name, n) in groups.into_iter().filter(|(name, _)| !name.is_empty()) {
            target.group = name.into();
            let selected = if target.group == q.group {
                " class=selected"
            } else {
                ""
            };
            let _ = write!(
                body,
                "<a href=\"{}\"{selected}><span>{}</span><small>{n}</small></a>",
                url(&target, "", 0, false),
                esc(name)
            );
        }
        body.push_str("</aside><section>");
    }
    if q.source != "charts" {
        let group = esc(&q.group);
        section(
            &mut body,
            en,
            if group.is_empty() { title } else { &group },
            &url(&q, &q.play, q.page, true),
        );
    }
    let filtered: Vec<_> = list
        .iter()
        .filter(|s| {
            !local
                || ((q.group.is_empty() || s.album == q.group) && library::matches_query(s, &query))
        })
        .collect();
    if filtered.is_empty() {
        body.push_str(if local && site.roots.is_empty(){"<section class=empty><img src='/music/icon.png' alt=''><h2>把音乐带回本地</h2><p>在服务器上设置 HYDROGEN_MUSIC_DIR 指向音乐文件夹，再启动网关。</p><a href='/?source=online'>浏览最新歌曲</a></section>"}else{"<p>没有找到歌曲。请检查搜索词或刷新曲库。</p>"});
    }
    if let Some(index) = filtered.iter().position(|t| t.id == q.play) {
        let track = filtered[index];
        let id = esc(&track.id);
        let src = if local {
            format!("/music/audio/{id}")
        } else {
            format!("/music/play/{id}")
        };
        let cover = if local {
            format!("/music/cover/{id}")
        } else {
            remote_image(&track.cover)
        };
        let name = esc(&track.title);
        let artist = esc(&track.artist());
        let _ = write!(
            player,
            r##"<aside class=now aria-label="播放控制"><a class=show-lyrics href="#playing" aria-label="查看歌词"><img alt="" src="{cover}"></a><div><strong>{name}</strong><p>{artist}</p></div>
            <audio autoplay controls preload=metadata src="{src}"></audio>
            <input hidden type=range class=seek aria-label="播放进度" min=0 max="{}" value=0 step=1>
            <button hidden class=toggle type=button aria-label="播放"></button>
            <label hidden class=volume>VOLUME <output>40</output><input aria-label="音量" type=range min=0 max=100 value=40></label>
            <span class=transport-time></span>"##,
            track.duration_ms
        );
        for (i, label, rel) in [
            (
                index.checked_sub(1).unwrap_or(filtered.len() - 1),
                "上一首",
                "prev",
            ),
            ((index + 1) % filtered.len(), "下一首", "next"),
        ] {
            let end = if rel == "next" && i == 0 {
                " data-end"
            } else {
                ""
            };
            let _ = write!(
                player,
                r#"<a href="{}" title="{label}" aria-label="{label}" rel={rel}{end}></a>"#,
                url(
                    &q,
                    &filtered[i].id,
                    if local { i / NUM } else { page },
                    false
                )
            );
        }
        player.push_str(r#"<button class=queue-toggle type=button aria-label="当前播放" aria-expanded=false aria-controls=queue></button><section id=queue hidden><h2>当前播放</h2>"#);
        let first = if local { start } else { 0 };
        for (i, song) in filtered.iter().enumerate().skip(first).take(NUM) {
            let active = if i == index { " aria-current=true" } else { "" };
            let _ = write!(
                player,
                r#"<a href="{}"{active}>{} <small> - {}</small></a>"#,
                url(&q, &song.id, page, false),
                esc(&song.title),
                esc(&song.artist())
            );
        }
        if first > 0 {
            let _ = write!(
                player,
                r#"<a class=queue-page href="{}">上一页</a>"#,
                url(&q, &q.play, page - 1, false)
            );
        }
        if filtered.len() > first + NUM {
            let _ = write!(
                player,
                r#"<a class=queue-page href="{}">下一页</a>"#,
                url(&q, &q.play, page + 1, false)
            );
        }
        player.push_str("</section></aside>");
        let _=write!(body,"<section id=playing class=detail><img alt='' src=\"{cover}\"><div><h2>{name}</h2><p>{artist} · {}</p><a href=\"{}\">收起播放器</a></div>",esc(&track.album),url(&q,"",page,false));
        let lines = if let Some(path) = track.path.clone() {
            tokio::task::spawn_blocking(move || {
                library::lyrics(&path)
                    .map(|raw| lyrics::from_local(raw.as_deref().unwrap_or_default()))
            })
            .await
            .ok()
            .and_then(Result::ok)
        } else {
            site.provider
                .call("/lyric", json!({"id":track.id}), "")
                .await
                .ok()
                .map(|v| lyrics::from_response(&v))
        };
        body.push_str("<div class=lyrics aria-label=歌词>");
        if let Some(lines) = lines.filter(|lines| !lines.is_empty()) {
            for line in lines {
                let _ = write!(
                    body,
                    "<p><button type=button data-ms='{}'>{}",
                    line.ms,
                    esc(&line.text)
                );
                if !line.translation.is_empty() {
                    let _ = write!(body, "<small>{}</small>", esc(&line.translation));
                }
                body.push_str("</button></p>");
            }
        } else {
            body.push_str("<p>暂无歌词</p>");
        }
        body.push_str("</div></section>");
    }
    if let Some(first) = filtered.get(if local { start } else { 0 }) {
        let _ = write!(
            body,
            "<div class=pages><a href=\"{}\">▷　播放全部</a><i></i><small>PLAYALL</small></div>",
            url(&q, &first.id, page, false)
        );
    }
    for (i, song) in filtered
        .iter()
        .skip(if local { start } else { 0 })
        .take(NUM)
        .enumerate()
    {
        let selected = if song.id == q.play { " selected" } else { "" };
        let ms = song.duration_ms;
        let _ = write!(
            body,
            "<a class='row{selected}' href=\"{}\"><small>{:02}</small><div><strong>{}</strong>",
            url(&q, &song.id, page, false),
            i + start + 1,
            esc(&song.title)
        );
        if local && !song.format.is_empty() {
            let _ = write!(
                body,
                "<div class=quality><b>{}</b>{}</div>",
                esc(&song.format),
                song.quality_label()
            );
        }
        let _ = write!(
            body,
            "</div><span>{}</span><time>{:02}:{:02}</time></a>",
            esc(&song.artist()),
            ms / 60000,
            ms / 1000 % 60
        );
    }
    body.push_str("<div class=pages>");
    if page > 0 {
        let _ = write!(
            body,
            "<a href=\"{}\">上一页</a>",
            url(&q, "", page - 1, false)
        );
    }
    if (local && filtered.len() > start + NUM) || (!local && filtered.len() == NUM) {
        let _ = write!(
            body,
            "<a href=\"{}\">下一页</a>",
            url(&q, "", page + 1, false)
        );
    }
    body.push_str("</div>");
    if local {
        body.push_str("</section></div>");
    }
    body.push_str("</main>");
    body.push_str(&player);
    body.push_str("</body></html>");
    Html(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn album_title_and_artist_open_separate_resources_with_escaped_metadata() {
        let rows = discovery::cards(
            &json!({"albums":[
                {"id":17,"name":"A & B","artist":{"id":12,"name":"甲 <乙>"}},
                {"id":18,"name":"Second","artist":{"name":"匿名"}}
            ]}),
            Kind::Album,
        );
        let mut body = String::new();
        gallery(&mut body, Ok(rows));
        assert!(body.contains("source=album&amp;id=17"));
        assert!(body.contains("source=artist&amp;id=12'>甲 &lt;乙&gt;</a>"));
        assert!(body.contains("A &amp; B"));
        assert!(body.contains("<small>匿名</small>"));
        assert!(!body.contains("source=artist&amp;id=0"));
    }
}
