use super::*;
use crate::{discovery::cards, number, text, tracks};

#[derive(Clone, PartialEq)]
pub(super) struct Request {
    pub route: &'static str,
    pub params: Value,
    pub kind: Kind,
    pub title: String,
}

#[derive(Default)]
pub(super) struct SearchResults {
    pub groups: [Vec<Card>; 4],
    pub errors: [String; 4],
    pub albums: Facts,
    pub more: [bool; 4],
    pub limit: usize,
    cached: Option<Catalog>,
    jobs: [Option<SearchJob>; 5],
    pub loading: [bool; 4],
}

// 换词、打开详情或退出账号时，取消排队或在途中的旧查询。
struct SearchJob(tokio::task::AbortHandle);
impl Drop for SearchJob {
    fn drop(&mut self) {
        self.0.abort();
    }
}

// 发行信息按资源 ID 关联，过滤掉无效卡片也不串行。
#[derive(Default)]
pub(super) struct RowFacts {
    pub count: String,
    pub published: String,
}

pub(super) type Facts = std::collections::HashMap<u64, RowFacts>;

fn row_facts(data: &Value) -> Facts {
    data.as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let time = &item["publishTime"];
            let published = if number(time) > 0 {
                views::date(number(time), "%Y-%m-%d")
            } else {
                time.as_str().unwrap_or_default().chars().take(10).collect()
            };
            (
                number(&item["id"]),
                RowFacts {
                    count: item
                        .get("size")
                        .map(|v| format!("{}首", number(v)))
                        .unwrap_or_default(),
                    published,
                },
            )
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Detail {
    pub followed: Option<bool>,
    pub saving: bool,
    pub fans: Option<u64>,
    pub summary: String,
    pub artist_summary: String,
    pub artists: Track,
    pub facts: Facts,
}

fn saved_items(data: &Value, kind: Kind) -> Vec<Card> {
    let mut items = cards(data, kind);
    let rows = if kind == Kind::Playlist {
        &data["playlist"]
    } else {
        &data["data"]
    };
    let by_id: std::collections::HashMap<_, _> = rows
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| (number(row.get("id").unwrap_or(&row["vid"])), row))
        .collect();
    for item in &mut items {
        let Some(row) = by_id.get(&item.id) else {
            continue;
        };
        match kind {
            Kind::Playlist => {
                if item.owner == 0 {
                    item.owner = number(&row["userId"]);
                }
                item.subtitle = format!("{}首", number(&row["trackCount"]));
            }
            Kind::Album | Kind::Video => {
                let (list, key) = if kind == Kind::Album {
                    ("artists", "name")
                } else {
                    ("creator", "userName")
                };
                let names = row[list]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v[key].as_str())
                    .collect::<Vec<_>>();
                if !names.is_empty() {
                    item.subtitle = names.join("/");
                }
                if kind == Kind::Album {
                    item.subtitle
                        .push_str(&format!("  {}首", number(&row["size"])));
                }
            }
            Kind::Artist => item.subtitle.clear(),
            Kind::Song => {}
        }
    }
    items
}

#[derive(Default)]
pub(super) struct Uploads {
    waiting: VecDeque<(PathBuf, u64)>,
    workers: [Option<UploadWorker>; 3],
    pub total: usize,
    pub done: usize,
    pub failed: Vec<String>,
    pub bytes: u64,
    pub loaded: Arc<AtomicU64>,
    pub sample: Option<(Instant, u64)>,
    pub speed: f64,
}

// 账号切换会丢弃整个队列，此时也要终止后台分片请求。
struct UploadWorker(tokio::task::AbortHandle);
impl Drop for UploadWorker {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Uploads {
    const FORMATS: &'static [&'static str] = &[
        "mp3", "flac", "wav", "m4a", "aac", "ogg", "wma", "ape", "cue",
    ];

    pub fn supports(file: &std::path::Path) -> bool {
        file.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| Self::FORMATS.iter().any(|s| s.eq_ignore_ascii_case(ext)))
    }
}

impl App {
    pub(super) fn search(&mut self) {
        if self.search.trim().is_empty() {
            return;
        }
        self.results.cached = None;
        if self.page != Page::Search || self.catalog.heading != self.search.trim() {
            self.push_page(Page::Search);
        }
        self.search_results(0);
    }
    pub(super) fn search_results(&mut self, offset: usize) {
        let keyword = self.search.trim().to_owned();
        if let Some(cached) = self.results.cached.take().filter(|c| {
            c.heading == keyword
                && c.offset == offset
                && self.results.limit == self.profile.page_size
        }) {
            self.catalog_seq += 1;
            self.catalog = cached;
            self.next_search();
            return;
        }
        self.request_catalog(
            Request {
                route: "/cloudsearch",
                params: json!({"keywords":keyword,"type":1}),
                kind: Kind::Song,
                title: keyword,
            },
            offset,
        );
    }

    pub(super) fn search_group(&mut self, group: Option<usize>) {
        if let Some(i) = group {
            self.results.loading[i] = true;
            self.results.errors[i].clear();
        } else {
            self.catalog.loading = true;
            self.catalog.error.clear();
        }
        self.next_search();
    }

    // 优先调度首屏歌曲、专辑、歌手；任一组完成就补下一组，不让五个请求同时冲击接口。
    pub(super) fn next_search(&mut self) {
        if self.page != Page::Search {
            return;
        }
        let mut active = self.results.jobs.iter().flatten().count();
        let pending = std::iter::once(self.catalog.loading).chain(self.results.loading);
        for (slot, loading) in pending.enumerate() {
            if active >= 3 {
                break;
            }
            if loading && self.results.jobs[slot].is_none() {
                self.start_search(slot);
                active += 1;
            }
        }
    }

    fn start_search(&mut self, slot: usize) {
        let group = slot.checked_sub(1);
        let (kind, code, count) = match group {
            None => (Kind::Song, 1, "songCount"),
            Some(0) => (Kind::Album, 10, "albumCount"),
            Some(1) => (Kind::Artist, 100, "artistCount"),
            Some(2) => (Kind::Playlist, 1000, "playlistCount"),
            _ => (Kind::Video, 1004, "mvCount"),
        };
        let limit = if matches!(kind, Kind::Song | Kind::Album) {
            self.results.limit
        } else {
            10
        };
        let offset = self.catalog.offset / self.results.limit * limit;
        let args =
            json!({"keywords":self.catalog.heading,"type":code,"limit":limit,"offset":offset});
        let seq = self.catalog_seq;
        let job = self.call_search(slot, args, move |app, result| {
            if seq != app.catalog_seq {
                return;
            }
            let results = &mut app.results;
            results.jobs[slot] = None;
            if let Some(i) = group {
                results.loading[i] = false;
                match result {
                    Ok(data) => {
                        let items = cards(&data, kind);
                        if kind == Kind::Album {
                            results.albums = row_facts(&data["result"]["albums"]);
                        }
                        results.more[i] =
                            data["result"].get(count).map_or(items.len() == limit, |v| {
                                offset + limit < number(v) as usize
                            });
                        results.groups[i] = items;
                    }
                    Err(e) => results.errors[i] = e,
                }
            } else {
                app.catalog.loading = false;
                match result {
                    Ok(data) => {
                        app.catalog.songs = tracks(&data);
                        app.catalog.total = number(&data["result"][count]) as usize;
                    }
                    Err(e) => app.catalog.error = e,
                }
            }
            app.next_search();
        });
        self.results.jobs[slot] = Some(SearchJob(job));
    }

    pub(super) fn request_catalog(&mut self, source: Request, offset: usize) {
        self.catalog_seq += 1;
        let seq = self.catalog_seq;
        let path = source.route;
        let id = number(&source.params["id"]);
        let kind = source.kind;
        if path == "/cloudsearch" {
            self.results = SearchResults {
                limit: self.profile.page_size,
                loading: [true; 4],
                ..Default::default()
            };
            self.catalog = Catalog {
                heading: source.title.clone(),
                source: Some(source),
                offset,
                loading: true,
                ..Default::default()
            };
            self.next_search();
            return;
        }
        self.results.jobs = Default::default();
        let mut args = source.params.clone();
        args["offset"] = offset.into();
        args["limit"] = match path {
            "/artist/album" | "/artist/mv" | "/user/cloud" => 500,
            _ => 100,
        }
        .into();
        // keep-alive 只保留最近一次搜索，返回时从中断的分类续查，不复制曲目。
        if self
            .catalog
            .source
            .as_ref()
            .is_some_and(|s| s.route == "/cloudsearch")
        {
            self.results.cached = Some(std::mem::take(&mut self.catalog));
        }
        let artist_tab = matches!(path, "/artist/top/song" | "/artist/album" | "/artist/mv");
        let same_artist = artist_tab
            && !self.shelf.detail.artist_summary.is_empty()
            && self
                .catalog
                .detail
                .as_ref()
                .is_some_and(|c| c.kind == Kind::Artist && c.id == id);
        self.catalog = Catalog {
            heading: source.title.clone(),
            source: Some(source),
            detail: self
                .catalog
                .detail
                .take()
                .filter(|card| card.id == id && id != 0),
            description: if same_artist {
                std::mem::take(&mut self.catalog.description)
            } else {
                String::new()
            },
            offset,
            loading: true,
            ..Default::default()
        };
        if same_artist {
            self.shelf.detail.facts.clear();
        } else {
            self.shelf.detail = Detail::default();
        }
        if (matches!(path, "/playlist/detail" | "/album" | "/artists") || artist_tab)
            && (!same_artist || self.shelf.detail.followed.is_none())
        {
            self.detail_status(path, id);
        }
        if artist_tab && !same_artist {
            self.call("/artists", json!({"id":id}), move |app, result| {
                if app.catalog_seq != seq {
                    return;
                }
                match result {
                    Ok(data) => app.catalog_info(&data["artist"]),
                    Err(e) => app.notify(e),
                }
            });
        }
        self.call(path, args, move |app, r| {
            if app.catalog_seq != seq {
                return;
            }
            app.catalog.loading = false;
            let data = match r {
                Ok(data) => data,
                Err(e) => {
                    app.catalog.error = e;
                    return;
                }
            };
            if path == "/playlist/detail" {
                let list = &data["playlist"];
                if !list.is_object() {
                    app.catalog.error = "歌单不存在或已删除".into();
                    return;
                }
                app.catalog_info(list);
                let ids = list["trackIds"].as_array();
                if let Some(ids) =
                    ids.filter(|ids| ids.len() > list["tracks"].as_array().map_or(0, Vec::len))
                {
                    let ids: Vec<_> = ids
                        .iter()
                        .map(|v| number(&v["id"]))
                        .filter(|&v| v != 0)
                        .collect();
                    if !ids.is_empty() {
                        app.catalog.loading = true;
                        app.catalog.songs.reserve(ids.len());
                        app.playlist_chunk(seq, ids, 0);
                        return;
                    }
                }
            }
            let target = &mut app.catalog;
            if kind == Kind::Song {
                target.songs = tracks(&data);
            } else {
                target.items = cards(&data, kind);
                app.shelf.detail.facts = row_facts(if kind == Kind::Album {
                    &data["hotAlbums"]
                } else {
                    &data["mvs"]
                });
            }
            if path == "/user/cloud" {
                target.cloud_size = number(&data["size"]);
                target.cloud_limit = number(&data["maxSize"]);
                target.cloud_added = number(&data["data"][0]["addTime"]);
                super::collections::cloud_info(target, &data);
            }
            target.total = target.total.max(number(&data["count"]) as usize);
            match path {
                "/album" => app.catalog_info(&data["album"]),
                "/artists" => app.catalog_info(&data["artist"]),
                _ => {}
            }
            if matches!(path, "/album" | "/playlist/detail" | "/song/detail") {
                app.shelf.detail.summary = app.song_summary();
            }
        });
    }

    // 歌单详情只内嵌部分曲目。沿 trackIds 顺序分批拉全，再让筛选、双击、下载共用同一列表。
    fn playlist_chunk(&self, seq: u64, ids: Vec<u64>, start: usize) {
        let end = (start + 500).min(ids.len());
        self.call(
            "/song/detail",
            json!({"ids":&ids[start..end]}),
            move |app, result| {
                if app.catalog_seq != seq {
                    return;
                }
                match result {
                    Ok(data) => {
                        app.catalog.songs.extend(tracks(&data));
                        if end < ids.len() {
                            app.playlist_chunk(seq, ids, end);
                            return;
                        }
                        app.shelf.detail.summary = app.song_summary();
                    }
                    Err(e) => app.catalog.error = e,
                }
                app.catalog.loading = false;
            },
        );
    }

    fn song_summary(&self) -> String {
        let n = self.catalog.total.max(self.catalog.songs.len());
        let ms = self
            .catalog
            .songs
            .iter()
            .map(|s| s.duration_ms)
            .sum::<u64>();
        format!("共{n}首 - {}分钟", (ms + 30_000) / 60_000)
    }

    pub(super) fn detail_status(&self, path: &str, id: u64) {
        let seq = self.catalog_seq;
        let (route, key) = match path {
            "/playlist/detail" => ("/playlist/detail/dynamic", "/subscribed"),
            "/album" => ("/album/detail/dynamic", "/isSub"),
            _ => ("/artist/follow/count", "/data/follow"),
        };
        if self.account.uid == 0 && key != "/data/follow" {
            return;
        }
        self.call(route, json!({"id":id}), move |app, r| {
            if app.catalog_seq != seq {
                return;
            }
            match r {
                Ok(data) => {
                    let detail = &mut app.shelf.detail;
                    detail.followed = data
                        .pointer(key)
                        .map(|v| v.as_bool().unwrap_or_else(|| number(v) == 1));
                    detail.fans = data.pointer("/data/fansCnt").map(number);
                }
                Err(e) => app.notify(e),
            }
        });
    }

    fn catalog_info(&mut self, data: &Value) {
        let catalog = &mut self.catalog;
        if let Some(name) = data["name"].as_str().filter(|s| !s.is_empty()) {
            catalog.heading = name.into();
        }
        catalog.description = text(data, &["/description", "/briefDesc"]).into();
        catalog.date = number(&data["createTime"]).max(number(&data["publishTime"]));
        catalog.total = number(&data["trackCount"]).max(number(&data["size"])) as usize;
        let detail = &mut self.shelf.detail;
        for artist in data["artists"].as_array().into_iter().flatten() {
            if let Some(name) = artist["name"].as_str() {
                detail.artists.artists.push(name.into());
                detail.artists.artist_ids.push(number(&artist["id"]));
            }
        }
        if let Some(card) = catalog.detail.as_mut() {
            let cover = text(
                data,
                &["/coverImgUrl", "/blurPicUrl", "/img1v1Url", "/picUrl"],
            );
            if !cover.is_empty() {
                card.image = cover.into();
            }
            card.owner = number(&data["creator"]["userId"]);
            if card.owner == 0 {
                card.owner = number(&data["userId"]);
            }
            card.title.clone_from(&catalog.heading);
            card.subtitle = text(data, &["/creator/nickname", "/artist/name", "/trans"]).into();
            if card.kind == Kind::Artist {
                for alias in data["alias"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if !card.subtitle.is_empty() {
                        card.subtitle.push_str(" · ");
                    }
                    card.subtitle.push_str(alias);
                }
                detail.artist_summary = format!(
                    "{}首歌 · {}张专辑 · {}个MV",
                    number(&data["musicSize"]),
                    number(&data["albumSize"]),
                    number(&data["mvSize"])
                );
            }
        }
    }
    pub(super) fn reload_catalog(&mut self) {
        if let Some(src) = self.catalog.source.clone() {
            self.catalog_page(src, self.catalog.offset);
        }
    }
    pub(super) fn catalog_page(&mut self, src: Request, offset: usize) {
        if src.route == "/cloudsearch" {
            self.search = src.title;
            self.search_results(offset);
        } else {
            self.request_catalog(src, offset);
        }
    }
    pub(super) fn browse_page(&mut self, page: Page) {
        let (route, title) = if page == Page::Cloud {
            ("/user/cloud", "我的云盘")
        } else {
            ("/recommend/songs", "每日推荐")
        };
        self.request_catalog(
            Request {
                route,
                kind: Kind::Song,
                title: title.into(),
                params: json!({}),
            },
            0,
        );
    }
    pub(super) fn open_library(&mut self) {
        if matches!(self.page, Page::Library | Page::Downloads)
            || self.page == Page::Detail && self.account.uid != 0
        {
            return;
        }
        if let Some(entry) = self
            .back
            .iter()
            .rev()
            .find(|e| {
                matches!(e.page, Page::Library | Page::Downloads)
                    || (self.account.uid != 0 && e.page == Page::Detail)
            })
            .cloned()
        {
            self.push_page(entry.page);
            self.restore(entry);
        } else if self.account.uid == 0 {
            self.select_local(false, 0, None);
        } else {
            self.user_catalog(0);
        }
    }

    pub(super) fn user_catalog(&mut self, i: usize) {
        if !self.logged_in() {
            return;
        }
        if self.page == Page::Library && self.shelf.tab >= 2 {
            self.push_page(Page::Library);
        } else {
            self.go(Page::Library);
        }
        self.group = None;
        self.filter.clear();
        self.load_shelf(i);
    }

    // 切换左栏或刷新收藏时，不覆盖右侧详情，也不向前进/后退栈插入新条目。
    pub(super) fn load_shelf(&mut self, i: usize) {
        let (route, kind) = match i {
            0 => ("/user/playlist", Kind::Playlist),
            1 => ("/album/sublist", Kind::Album),
            2 => ("/artist/sublist", Kind::Artist),
            _ => ("/mv/sublist", Kind::Video),
        };
        self.shelf.tab = usize::from(i != 0);
        self.shelf.sub = if i == 0 { self.shelf.tabs[0] } else { i - 1 };
        self.shelf.tabs[self.shelf.tab] = self.shelf.sub;
        self.shelf.items.clear();
        self.shelf.error.clear();
        self.shelf.loading = true;
        self.shelf.seq += 1;
        let seq = self.shelf.seq;
        self.call(
            route,
            json!({"uid":self.account.uid,"limit":1000}),
            move |app, r| {
                if app.shelf.seq != seq {
                    return;
                }
                app.shelf.loading = false;
                match r {
                    Ok(data) => {
                        let mut items = saved_items(&data, kind);
                        if kind == Kind::Playlist {
                            let uid = app.account.uid;
                            // 保留两组各自的 API 顺序，左栏只排版当前分组的可见行。
                            items.sort_by_key(|item| item.owner != uid);
                        }
                        app.shelf.items = items;
                    }
                    Err(e) => app.shelf.error = e,
                }
            },
        );
    }
    pub(super) fn open_card(&mut self, card: Card) {
        let id = card.id;
        if card.kind == Kind::Video {
            // 搜索卡片和收藏列表留在原页；横幅与歌曲行进入带评论的 MV 详情页。
            if id > 0 && matches!(self.page, Page::Search | Page::Library | Page::Detail) {
                self.video.open_floating_mv(id);
            } else {
                self.open_video(id, card.title);
            }
            return;
        }
        let (route, params) = match card.kind {
            Kind::Playlist => ("/playlist/detail", json!({"id":id})),
            Kind::Album => ("/album", json!({"id":id})),
            Kind::Artist => ("/artists", json!({"id":id})),
            _ => ("/song/detail", json!({"ids":id})),
        };
        self.push_page(Page::Detail);
        self.request_catalog(
            Request {
                route,
                params,
                kind: Kind::Song,
                title: card.title.clone(),
            },
            0,
        );
        self.catalog.detail = Some(card);
    }
    pub(super) fn open_artist(&mut self, id: u64, name: &str) {
        if id != 0 {
            self.open_card(Card::new(Kind::Artist, id, name));
        } else {
            self.local_group(2, name);
        }
    }
    pub(super) fn artist_from_track(&mut self, track: &Track, index: usize) {
        if let Some(name) = track.artists.get(index) {
            if track.local() {
                self.local_group(2, name.split(", ").next().unwrap_or(name));
            } else if let Some(&id) = track.artist_ids.get(index).filter(|&&id| id != 0) {
                self.open_artist(id, name);
            } else {
                self.resolve_track_link(track, index, false);
            }
        }
    }
    pub(super) fn open_album(&mut self, song: &Track) {
        if song.local() {
            self.local_group(
                1,
                if song.album.is_empty() {
                    "其他"
                } else {
                    &song.album
                },
            );
        } else if let Some(id) = song.album_id {
            let mut card = Card::new(Kind::Album, id, &song.album);
            card.image.clone_from(&song.cover);
            self.open_card(card);
        } else {
            self.resolve_track_link(song, 0, true);
        }
    }
    fn resolve_track_link(&mut self, track: &Track, index: usize, album: bool) {
        self.call(
            "/song/detail",
            json!({"ids":track.id}),
            move |app, r| match r {
                Ok(data) => match tracks(&data).first() {
                    Some(t) if album && t.album_id.is_some() => app.open_album(t),
                    Some(t) if !album && t.artist_ids.get(index).is_some_and(|&id| id != 0) => {
                        app.artist_from_track(t, index)
                    }
                    _ => app.notify("未找到关联资料"),
                },
                Err(e) => app.notify(e),
            },
        );
    }
    fn local_group(&mut self, view: usize, name: &str) {
        self.select_local(false, view, Some(name.to_owned()));
    }
    pub(super) fn open_local_video(&mut self, path: PathBuf) {
        if (self.player.playing() && !self.player.fading_out()) || self.fetching.is_some() {
            self.toggle();
        }
        self.video.open_local(path);
        self.go(Page::Video);
    }
    pub(super) fn open_video(&mut self, id: u64, query: String) {
        if (self.player.playing() && !self.player.fading_out()) || self.fetching.is_some() {
            self.toggle();
        }
        if id > 0 {
            self.video.open_mv(id);
            self.comments = Comments {
                id: id.to_string(),
                kind: 1,
                title: query,
                ..Default::default()
            };
            self.comments_page(0);
        } else {
            self.video.search(query);
        }
        self.go(Page::Video);
    }
    pub(super) fn open_comments(&mut self, song: &Track, video: bool) {
        let (id, kind) = if video {
            (song.mv_id.to_string(), 1)
        } else {
            (song.id.clone(), 0)
        };
        self.comments = Comments {
            id,
            title: song.title.clone(),
            track: Some(song.clone()),
            kind,
            ..Default::default()
        };
        if self.page == Page::Lyrics && !video {
            self.now_playing.detail = true;
        } else {
            self.go(Page::Comments);
        }
        if !song.local() || video {
            self.comments_page(0);
        }
    }
    pub(super) fn comments_page(&mut self, offset: usize) {
        let c = &mut self.comments;
        if !c.can_reload() {
            return;
        }
        c.pending = true;
        c.offset = offset;
        c.error.clear();
        let session = c.detail.session.clone();
        let query = json!({"id":c.id,"limit":20,"offset":offset});
        let route = if c.kind == 1 {
            "/comment/mv"
        } else {
            "/comment/music"
        };
        self.call(route, query, move |app, r| {
            let c = &mut app.comments;
            if !Arc::ptr_eq(&c.detail.session, &session) {
                return;
            }
            c.pending = false;
            match r {
                Ok(data) => c.apply_page(data),
                Err(e) => c.error = e,
            }
        });
    }
    pub(super) fn open_playlist_picker(&mut self, song: Track) {
        if !self.logged_in() {
            return;
        }
        let uid = self.account.uid;
        self.call(
            "/user/playlist",
            json!({"uid":uid,"limit":500}),
            move |app, r| match r {
                Ok(data) => {
                    app.playlist_choices = cards(&data, Kind::Playlist)
                        .into_iter()
                        .filter(|s| s.owner == uid)
                        .collect();
                    app.to_playlist = Some(song);
                }
                Err(e) => app.notify(e),
            },
        );
    }
    pub(super) fn recognize(&mut self, input: crate::recognition::Input) {
        if self.recognizing && !self.capture.cancelled() {
            return;
        }
        self.recognizing = true;
        self.capture = Default::default();
        self.match_panel.begin();
        let capture = self.capture.clone();
        self.task(
            crate::recognition::recognize(
                self.provider.clone(),
                self.account.cookie.clone(),
                input,
                self.recognition_seconds,
                capture.clone(),
            ),
            move |app, result| {
                // 离页取消后可以立即重新开始，旧任务不能覆盖新的录音或识别结果。
                if !app.capture.same_request(&capture) {
                    return;
                }
                app.recognizing = false;
                if !capture.cancelled() {
                    app.match_panel.finish(&capture, result);
                }
            },
        );
    }
    pub(super) fn upload(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("音乐", Uploads::FORMATS)
            .pick_files()
        {
            self.upload_files(paths);
        }
    }
    pub(super) fn upload_files(&mut self, paths: Vec<PathBuf>) {
        if !self.logged_in() {
            return;
        }
        if self.uploads.done < self.uploads.total {
            self.notify("正在上传，请稍后再试");
            return;
        }
        let mut waiting = VecDeque::new();
        let mut bytes = 0;
        let mut skipped = Vec::new();
        let capacity = self
            .catalog
            .cloud_limit
            .saturating_sub(self.catalog.cloud_size);
        for file in paths {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if !Uploads::supports(&file) {
                skipped.push(format!("不支持的文件格式：{name}"));
                continue;
            }
            let size = file
                .metadata()
                .ok()
                .filter(|m| m.is_file())
                .map_or(0, |m| m.len());
            if size == 0 {
                skipped.push(format!("文件为空或无法读取：{name}"));
            } else if size > 500 * 1024 * 1024 {
                skipped.push(format!(
                    "文件过大拦截上传：{name} (单文件上限 500MB，当前 {:.1}MB)",
                    size as f64 / 1048576.
                ));
            } else if self.catalog.cloud_limit != 0 && size > capacity.saturating_sub(bytes) {
                skipped.push(format!("云盘剩余容量不足以容纳：{name}"));
            } else {
                waiting.push_back((file, size));
                bytes += size;
            }
        }
        if waiting.is_empty() {
            if let Some(reason) = skipped.first() {
                self.notify(reason);
            }
            return;
        }
        if let Some(reason) = skipped.first() {
            self.notify(format!("已跳过 {} 个文件：{reason}", skipped.len()));
        }
        self.uploads = Uploads {
            total: waiting.len(),
            waiting,
            bytes,
            sample: Some((Instant::now(), 0)),
            ..Default::default()
        };
        for slot in 0..self.uploads.workers.len().min(self.uploads.total) {
            self.next_upload(slot);
        }
    }
    fn next_upload(&mut self, slot: usize) {
        let Some((file, size)) = self.uploads.waiting.pop_front() else {
            self.uploads.workers[slot] = None;
            if self.uploads.done != self.uploads.total {
                return;
            }
            let failed = self.uploads.failed.len();
            let success = self.uploads.total - failed;
            self.uploads.speed = 0.;
            if failed == 0 {
                self.notify(format!("全部 {success} 首歌曲上传完毕"));
            } else if success > 0 {
                self.notify(format!("上传完成：{success} 成功，{failed} 失败"));
            } else {
                self.notify("上传未成功，请检查音频格式或网络");
            }
            if self.page == Page::Cloud {
                self.browse_page(Page::Cloud);
            }
            return;
        };
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (api, cookie, epoch) = (
            self.provider.clone(),
            self.account.cookie.clone(),
            self.account.epoch,
        );
        let loaded = self.uploads.loaded.clone();
        let worker = self.task(
            async move {
                let mut report = |len| {
                    loaded.fetch_add(len, Ordering::Relaxed);
                };
                api.upload_with_progress(&file, &cookie, Some(size), Some(&mut report))
                    .await
            },
            move |app, r| {
                if epoch != app.account.epoch {
                    return;
                }
                if let Err(e) = r {
                    app.uploads.failed.push(format!("{name}：{e}"));
                    app.notify(format!("上传失败：{name}"));
                } else {
                    app.notify(format!("{name} 上传成功"));
                }
                app.uploads.done += 1;
                app.next_upload(slot);
            },
        );
        self.uploads.workers[slot] = Some(UploadWorker(worker));
    }
}
