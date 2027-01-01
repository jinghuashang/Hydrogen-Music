mod account;
mod background;
mod browse;
mod collections;
mod controls;
mod dialogs;
mod home;
mod images;
mod lists;
mod local;
mod motion;
mod now_playing;
mod overlay;
mod panels;
mod playback;
mod player_icons;
mod profile;
#[cfg(test)]
mod refresh_tests;
mod room;
mod search_box;
mod shortcuts;
pub(crate) mod theme;
mod upgrade;
mod views;

use crate::{
    audio::Player,
    discovery::{Card, Kind},
    download::Downloader,
    library,
    lyrics::Line,
    provider::Provider,
    system::{Action, Integration},
    updates,
    video::Video,
    Result, Track,
};
use egui::{Context, ViewportCommand};
use profile::Profile;
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    future::Future,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use tokio::runtime::Handle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Home,
    Charts,
    Cloud,
    Fm,
    Room,
    Recognize,
    Library,
    Search,
    Detail,
    Lyrics,
    Downloads,
    Account,
    Settings,
    Comments,
    Video,
}

#[derive(Clone)]
struct Location {
    page: Page,
    video: Option<crate::video::Route>,
    request: Option<browse::Request>,
    offset: usize,
    detail: Option<Card>,
    filter: String,
    local: Option<local::Selection>,
}

#[derive(Default)]
struct Catalog {
    heading: String,
    songs: Vec<Track>,
    items: Vec<Card>,
    detail: Option<Card>,
    description: String,
    date: u64,
    total: usize,
    cloud_size: u64,
    cloud_limit: u64,
    cloud_added: u64,
    cloud: collections::Cloud,
    selected: HashSet<String>,
    more_pending: bool,
    source: Option<browse::Request>,
    loading: bool,
    error: String,
    offset: usize,
}

use home::Home;

#[derive(Default)]
struct Transfers {
    client: Option<Downloader>,
    waiting: VecDeque<Track>,
    current: Option<Track>,
    percent: u8,
    paused: bool,
    completed: Vec<PathBuf>,
    errors: Vec<String>,
}

#[derive(Default)]
struct Comments {
    detail: panels::SongDetail,
    track: Option<Track>,
    hot: Vec<Value>,
    error: String,
    sending: bool,
    id: String,
    title: String,
    kind: u8,
    rows: Vec<Value>,
    offset: usize,
    total: usize,
    text: String,
    pending: bool,
}

type Update = Box<dyn FnOnce(&mut App) + Send>;
struct App {
    ctx: Context,
    handle: Handle,
    tx: mpsc::Sender<Update>,
    rx: mpsc::Receiver<Update>,
    provider: Provider,
    dir: PathBuf,
    profile: Profile,
    dirty: Option<Instant>,
    persisted_pos: Instant,
    player: Player,
    shell: Integration,
    page: Page,
    motion: motion::PlayerMotion,
    route: motion::RouteMotion,
    avatar_open: bool,
    back: Vec<Location>,
    forward: Vec<Location>,
    search: String,
    preview: search_box::Preview,
    searches: search_box::SearchCache,
    results: browse::SearchResults,
    shelf: views::Shelf,
    charts: collections::Charts,
    queue_open: bool,
    now_playing: now_playing::NowPlaying,
    uploads: browse::Uploads,
    capture: crate::recognition::Capture,
    filter: String,
    home: Home,
    catalog: Catalog,
    catalog_seq: u64,
    account: account::Account,
    transfers: Transfers,
    comments: Comments,
    room: room::Room,
    video: Video,
    background: background::Background,
    library: Vec<Track>,
    local: local::Index,
    library_view: usize,
    group: Option<String>,
    scanning: bool,
    scanned: usize,
    scan_seq: Arc<AtomicU64>,
    play_seq: u64,
    fetching: Option<tokio::task::AbortHandle>,
    loaded: String,
    lines: Vec<Line>,
    lyric_error: String,
    artwork: Option<egui::TextureHandle>,
    overlay_locked: bool,
    recording: Option<(usize, bool)>,
    sleep: Option<Instant>,
    pending_seek: Option<u64>,
    muted: bool,
    fm: bool,
    fm_loading: bool,
    recognition_seconds: u32,
    recognizing: bool,
    match_panel: panels::MatchPanel,
    update: Option<updates::Release>,
    checking: bool,
    mirror_results: Vec<(&'static str, u64)>,
    upgrade: upgrade::Upgrade,
    notice: Option<(String, f64)>,
    confirm: Option<dialogs::Confirmation>,
    exiting: bool,
    playlist_dialog: dialogs::PlaylistDialog,
    playlist_choices: Vec<Card>,
    to_playlist: Option<Track>,
}

pub fn run(dir: PathBuf, files: Vec<PathBuf>) -> Result<()> {
    let profile = Profile::load(&dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let handle = runtime.handle().clone();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../../img/icon.png"))
        .map_err(|e| e.to_string())?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("cn.hydrogen.music.rust")
            .with_inner_size([1180., 790.])
            .with_min_inner_size([880., 600.])
            .with_decorations(false)
            .with_active(!cfg!(feature = "screenshot"))
            .with_icon(icon)
            // Windows 主窗口交给 DWM 裁切，只有歌词层使用逐像素透明。
            .with_transparent(!cfg!(windows))
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Hydrogen Music",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            round_main_window(cc);
            Ok(Box::new(App::new(
                cc.egui_ctx.clone(),
                handle,
                dir,
                profile,
                files,
                Integration::new(&cc.egui_ctx),
            )))
        }),
    )
    .map_err(|e| e.to_string());
    runtime.shutdown_timeout(Duration::from_secs(2));
    result
}

#[cfg(windows)]
fn round_main_window(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(window) = handle.as_raw() {
        // SAFETY: 只设置当前主窗口的圆角偏好，最大化、贴靠和还原由 DWM 处理。
        unsafe {
            DwmSetWindowAttribute(
                window.hwnd.get() as _,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_ref(&DWMWCP_ROUND).cast(),
                std::mem::size_of_val(&DWMWCP_ROUND) as u32,
            );
        }
    }
}

impl App {
    fn new(
        ctx: Context,
        handle: Handle,
        dir: PathBuf,
        profile: Profile,
        files: Vec<PathBuf>,
        mut shell: Integration,
    ) -> Self {
        theme::install(
            &ctx,
            profile.custom_font.as_deref(),
            &profile.overlay_settings,
        );
        images::install(&ctx);
        let (tx, rx) = mpsc::channel();
        let setup = shell.configure(&profile.bindings).and_then(|_| {
            if profile.shortcuts {
                shell.hotkeys(true)
            } else {
                Ok(())
            }
        });
        let mut player = Player::new();
        player.set_volume(profile.volume);
        profile.apply_transition(&mut player);
        let overlay_locked = profile.overlay_locked;
        let mut app = Self {
            ctx,
            handle,
            tx,
            rx,
            dir,
            profile,
            player,
            shell,
            provider: Provider::new(),
            dirty: None,
            persisted_pos: Instant::now(),
            page: Page::Home,
            motion: Default::default(),
            route: Default::default(),
            avatar_open: false,
            back: vec![],
            forward: vec![],
            search: String::new(),
            preview: Default::default(),
            searches: Default::default(),
            results: Default::default(),
            shelf: Default::default(),
            charts: Default::default(),
            queue_open: false,
            now_playing: Default::default(),
            uploads: Default::default(),
            capture: Default::default(),
            filter: String::new(),
            home: Home::default(),
            catalog: Catalog::default(),
            catalog_seq: 0,
            account: account::Account::default(),
            transfers: Transfers::default(),
            comments: Comments::default(),
            room: room::Room::default(),
            video: Video::default(),
            background: Default::default(),
            library: vec![],
            local: Default::default(),
            library_view: 0,
            group: None,
            scanning: false,
            scanned: 0,
            scan_seq: Arc::new(AtomicU64::new(0)),
            play_seq: 0,
            fetching: None,
            loaded: String::new(),
            lines: vec![],
            lyric_error: String::new(),
            artwork: None,
            overlay_locked,
            recording: None,
            sleep: None,
            pending_seek: None,
            muted: false,
            fm: false,
            fm_loading: false,
            recognition_seconds: 5,
            recognizing: false,
            match_panel: Default::default(),
            update: None,
            checking: false,
            mirror_results: vec![],
            upgrade: Default::default(),
            notice: None,
            confirm: None,
            exiting: false,
            playlist_dialog: Default::default(),
            playlist_choices: vec![],
            to_playlist: None,
        };
        if let Err(e) = setup {
            app.profile.shortcuts = false;
            app.notify(e);
        }
        if app.profile.remember {
            app.restore_login();
        }
        if !files.is_empty() {
            app.page = Page::Library;
        } else if !app.profile.navigation[0] {
            app.page = app.library_entry();
        }
        if app.profile.auto_update {
            app.check_updates_at_launch();
        }
        app.log("启动", "主窗口");
        // 打开目录只更新曲库，不能让上次队列变成没有封面、歌词和进度的空壳。
        let has_folder = files.iter().any(|p| p.is_dir());
        if !has_folder && (!app.profile.roots.is_empty() || app.profile.download_dir.is_some()) {
            app.scan();
        }
        if files.iter().all(|p| !p.is_file())
            && app.profile.queue.current().is_some_and(Track::local)
        {
            app.load_track(false, app.profile.position, false);
        }
        if !files.is_empty() {
            app.import_paths(files);
        }
        app
    }

    // 只有 UI 线程写入播放器和页面状态；异步工作只回传一次可应用的结果。
    fn task<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T>> + Send + 'static,
        apply: impl FnOnce(&mut Self, Result<T>) + Send + 'static,
    ) -> tokio::task::AbortHandle {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.handle
            .spawn(async move {
                let result = work.await;
                if tx.send(Box::new(move |app| apply(app, result))).is_ok() {
                    ctx.request_repaint();
                }
            })
            .abort_handle()
    }
    fn call(
        &self,
        path: &'static str,
        args: Value,
        apply: impl FnOnce(&mut Self, Result<Value>) + Send + 'static,
    ) {
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let account = self.account.epoch;
        self.task(
            async move { api.call(path, args, &cookie).await },
            move |app, r| {
                if app.account.epoch == account {
                    apply(app, r)
                }
            },
        );
    }
    fn notify(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), self.ctx.input(|i| i.time)));
        self.ctx.request_repaint();
    }
    fn ask(&mut self, msg: String, act: impl FnOnce(&mut App) + 'static) {
        self.confirm = Some(dialogs::Confirmation::new(&self.ctx, msg, act));
        self.ctx.request_repaint();
    }
    fn changed(&mut self) {
        self.dirty = Some(Instant::now());
    }
    fn save(&mut self) {
        self.profile.overlay_locked = self.overlay_locked;
        if !self.loaded.is_empty() {
            self.profile.position = self.song_position();
        }
        if let Err(e) = self.profile.save(&self.dir) {
            self.notify(format!("保存失败：{e}"));
        }
        self.dirty = None;
        self.persisted_pos = Instant::now();
    }
    fn location(&mut self) -> Location {
        let catalog = matches!(self.page, Page::Detail | Page::Cloud | Page::Search);
        Location {
            page: self.page,
            video: (self.page == Page::Video).then(|| self.video.route()),
            request: if catalog {
                self.catalog.source.clone()
            } else {
                None
            },
            offset: self.catalog.offset,
            detail: if catalog {
                self.catalog.detail.clone()
            } else {
                None
            },
            filter: std::mem::take(&mut self.filter),
            local: self.local_selection(),
        }
    }
    fn library_entry(&self) -> Page {
        if self.account.uid != 0
            || !self.profile.roots.is_empty()
            || self.profile.download_dir.is_some()
            || !self.library.is_empty()
            || self.profile.queue.current().is_some_and(Track::local)
        {
            Page::Library
        } else {
            Page::Account
        }
    }
    fn destination(&mut self, page: Page) -> Page {
        let slot = match page {
            Page::Home => 0,
            Page::Charts => 1,
            Page::Cloud => 2,
            Page::Fm => 3,
            Page::Room => 4,
            Page::Recognize => 5,
            _ => return page,
        };
        if !self.profile.navigation[slot] {
            return self.library_entry();
        }
        if page == Page::Fm && self.fm && self.now_playing.local_radio {
            return page;
        }
        if matches!(page, Page::Cloud | Page::Fm | Page::Room) && self.account.uid == 0 {
            self.notify("请先登录");
            return Page::Account;
        }
        page
    }
    fn go(&mut self, page: Page) {
        let page = self.destination(page);
        if self.page != page {
            self.push_page(page);
        }
    }
    fn push_page(&mut self, page: Page) {
        if self.back.len() == 25 {
            self.back.remove(0);
        }
        let previous = self.location();
        self.back.push(previous);
        self.forward.clear();
        self.enter(page);
    }
    fn enter(&mut self, page: Page) {
        let page = self.destination(page);
        if self.page != page {
            if self.page == Page::Settings {
                self.save();
            }
            self.route.begin(&self.ctx, self.page, page);
            if self.profile.log_to_file {
                self.log("页面", &format!("{page:?}"));
            }
        }
        if page != Page::Settings && self.recording.take().is_some() && self.profile.shortcuts {
            if let Err(error) = self.shell.hotkeys(true) {
                self.profile.shortcuts = false;
                self.changed();
                self.notify(error);
            }
        }
        if (self.page == Page::Lyrics) != (page == Page::Lyrics) {
            self.motion.begin(&self.ctx, self.page, page);
        } else if self.page != page {
            self.motion = Default::default();
        }
        if self.page == Page::Lyrics && page != Page::Lyrics {
            self.background.stop();
            self.now_playing.cinema = false;
        }
        if self.page == Page::Video && page != Page::Video {
            self.video.exit_fullscreen(&self.ctx);
            self.video.stop();
        }
        if self.recognizing && self.page == Page::Recognize && page != Page::Recognize {
            self.capture.cancel();
        }
        self.page = page;
        self.shelf.info = false;
        self.now_playing.detail = false;
        self.queue_open = false;
        self.avatar_open = false;
        self.preview.dismiss();
        self.home.banner_detail = None;
        self.filter.clear();
        if page == Page::Charts {
            self.load_charts();
        }
    }
    fn restore(&mut self, entry: Location) {
        self.enter(entry.page);
        if self.page != entry.page {
            return;
        }
        self.filter = entry.filter;
        // enter 已经定位到目标页；复用打开逻辑时不会再次压栈或清空前进历史。
        if let Some(video) = entry.video {
            use crate::video::Route;
            match video {
                Route::Mv(id, title) => self.open_video(id, title),
                Route::Local(path) => self.open_local_video(path),
                Route::Search(query, selected) => {
                    self.open_video(0, query);
                    if let Some(id) = selected {
                        self.video.open_result(
                            id,
                            &self.handle,
                            self.background.account.as_ref().map(|a| &a.client),
                        );
                    }
                }
            }
        }
        if let Some(local) = entry.local {
            self.restore_local(local);
        }
        if let Some(request) = entry.request {
            if self.catalog.source.as_ref() != Some(&request) || self.catalog.offset != entry.offset
            {
                if entry.page == Page::Search {
                    self.search = request.title.clone();
                    self.search_results(entry.offset);
                } else {
                    self.request_catalog(request, entry.offset);
                    self.catalog.detail = entry.detail;
                }
            }
        }
    }
    fn go_back(&mut self) {
        if self.account_back() {
            return;
        }
        if let Some(entry) = self.back.pop() {
            let current = self.location();
            self.forward.push(current);
            self.restore(entry);
        } else if self.page != Page::Home {
            self.enter(Page::Home);
        }
    }
    fn go_forward(&mut self) {
        if let Some(entry) = self.forward.pop() {
            let current = self.location();
            self.back.push(current);
            self.restore(entry);
        }
    }
    fn clear_account_views(&mut self) {
        self.catalog_seq += 1;
        self.back.clear();
        self.forward.clear();
        self.search.clear();
        self.preview.dismiss();
        self.preview = Default::default();
        self.searches = Default::default();
        self.results = Default::default();
        self.shelf = Default::default();
        self.group = None;
        self.library_view = 0;
        self.filter.clear();
        self.charts = Default::default();
        self.comments = Default::default();
        self.uploads = Default::default();
        self.now_playing.preview = Default::default();
        self.now_playing.discarding = None;
        self.fm_loading = false;
        if !self.now_playing.local_radio {
            self.fm = false;
        }
        self.to_playlist = None;
        self.playlist_dialog = Default::default();
        self.queue_open = false;
        self.capture.cancel();
        self.recognizing = false;
        self.match_panel = Default::default();
        self.route.reset();
    }
    fn import_paths(&mut self, paths: Vec<PathBuf>) {
        let mut roots = false;
        let mut files = vec![];
        for p in paths {
            if p.is_file() && p.extension().is_some_and(|v| v.eq_ignore_ascii_case("mp4")) {
                self.open_local_video(p);
                return;
            }
            if p.is_dir() {
                if !self.profile.roots.contains(&p) {
                    self.profile.roots.push(p);
                    self.changed();
                }
                roots = true;
            } else if p.is_file() {
                files.push(p);
            }
        }
        if roots {
            self.go(Page::Library);
            self.shelf.tab = 3;
            self.library_view = 0;
            self.group = None;
            self.filter.clear();
            self.scan();
        }
        if !files.is_empty() {
            self.task(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let mut items = Vec::new();
                        let mut error = String::new();
                        for path in files {
                            match library::read_track(&path) {
                                Ok(track) => items.push(track),
                                Err(e) => error = e,
                            }
                        }
                        if items.is_empty() {
                            Err(error)
                        } else {
                            Ok(items)
                        }
                    })
                    .await
                    .map_err(|e| e.to_string())?
                },
                |app, r| match r {
                    Ok(items) if app.page == Page::Fm => app.play_local_radio(items),
                    Ok(items) => {
                        app.replace(items, 0);
                        app.go(Page::Lyrics);
                    }
                    Err(e) => app.notify(e),
                },
            );
        }
    }
    fn pick_folder(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .set_title("选择音乐文件夹")
            .pick_folder()
        {
            self.import_paths(vec![p]);
        }
    }
    fn pick_files(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("打开音乐")
            .add_filter(
                "音乐",
                &[
                    "mp3", "wav", "flac", "m4a", "ogg", "aac", "opus", "aiff", "mp4",
                ],
            )
            .pick_files()
        {
            self.import_paths(files);
        }
    }
    fn scan(&mut self) {
        let generation = self.scan_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let seq = Arc::clone(&self.scan_seq);
        let roots = self.profile.roots.clone();
        let download = self.profile.download_dir.clone();
        self.scanned = 0;
        if roots.is_empty() && download.is_none() {
            self.library.clear();
            self.local = Default::default();
            self.group = None;
            self.scanning = false;
            return;
        }
        self.scanning = true;
        let tx = self.tx.clone();
        self.task(
            async move {
                tokio::task::spawn_blocking(move || {
                    local::scan(roots, download, |n| {
                        if seq.load(Ordering::Relaxed) != generation {
                            return false;
                        }
                        if n % 64 == 0 {
                            let _ = tx.send(Box::new(move |app| {
                                if app.scan_seq.load(Ordering::Relaxed) == generation {
                                    app.scanned = n;
                                }
                            }));
                        }
                        true
                    })
                })
                .await
                .map_err(|e| e.to_string())?
            },
            move |app, r| {
                if app.scan_seq.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.scanning = false;
                match r {
                    Ok((tracks, index)) => {
                        app.scanned = tracks.len();
                        app.library = tracks;
                        app.replace_local_index(index);
                    }
                    Err(e) => app.notify(e),
                }
            },
        );
    }
    fn control(&mut self, action: Action) {
        match action {
            Action::Show => {
                self.ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                self.ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            Action::Toggle => self.toggle(),
            Action::Next => self.skip(false),
            Action::Previous => self.previous(),
            Action::VolumeUp => self.adjust_volume(0.05),
            Action::VolumeDown => self.adjust_volume(-0.05),
            Action::SeekBack => self.seek(self.player.position().saturating_sub(3000)),
            Action::SeekForward => self.seek(self.player.position() + 3000),
            Action::Mode | Action::SelectMode(_) => {
                if let Action::SelectMode(mode) = action {
                    if self.profile.queue.mode == mode {
                        return;
                    }
                    self.profile.queue.set_mode(mode);
                } else {
                    self.profile.queue.cycle();
                }
                self.changed();
                self.room_mode_changed();
            }
            Action::LockLyrics => {
                if self.recording.is_none() {
                    self.overlay_locked = !self.overlay_locked;
                    self.changed();
                }
            }
            Action::Lyrics => {
                self.profile.overlay = !self.profile.overlay;
                self.changed();
            }
            Action::Quit => {
                self.exiting = true;
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    fn handle_input(&mut self, ctx: &Context) {
        for action in self.shell.poll() {
            self.control(action);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.profile.tray_close
            && !self.exiting
            && self.shell.has_tray()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        let drops: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|v| v.path.clone())
                .collect()
        });
        if !drops.is_empty() {
            if self.page == Page::Cloud {
                self.upload_files(drops);
            } else {
                self.import_paths(drops);
            }
        }
        if self.avatar_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.avatar_open = false;
            return;
        }
        if ctx.wants_keyboard_input()
            || self.recording.is_some()
            || self.confirm.is_some()
            || self.update.is_some()
            || self.to_playlist.is_some()
            || self.playlist_dialog.open()
            || self.shelf.info
            || self.home.banner_detail.is_some()
            || self.background.editing()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        use egui::{Key, PointerButton};
        if ctx.input(|i| {
            i.key_pressed(Key::Escape)
                || i.pointer.button_released(PointerButton::Extra1)
                || (i.modifiers == egui::Modifiers::ALT && i.key_pressed(Key::ArrowLeft))
        }) {
            if self.queue_open {
                self.queue_open = false;
            } else if self.now_playing.cinema {
                self.now_playing.cinema = false;
            } else if !self.video.exit_fullscreen(ctx) {
                self.go_back();
            }
            return;
        }
        if ctx.input(|i| {
            i.pointer.button_released(PointerButton::Extra2)
                || (i.modifiers == egui::Modifiers::ALT && i.key_pressed(Key::ArrowRight))
        }) {
            self.go_forward();
            return;
        }
        if (self.page == Page::Video || self.video.floating()) && self.video.handle_keys(ctx) {
            return;
        }
        self.handle_shortcuts(ctx);
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        // 单独的歌词绘制面由 eframe 清为透明，主窗口本身不需要透明。
        [1.; 4]
    }
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        while let Ok(update) = self.rx.try_recv() {
            update(self);
            self.route.invalidated = true;
        }
        self.handle_input(ctx);
        self.tick_audio();
        self.tick_account();
        self.tick_room();
        if self.page == Page::Home
            && self.profile.navigation[0]
            && self
                .home
                .last
                .is_none_or(|t| t.elapsed() > Duration::from_secs(1800))
        {
            self.discover();
        }
        if self
            .dirty
            .is_some_and(|t| t.elapsed() > Duration::from_millis(600))
            || (self.player.playing() && self.persisted_pos.elapsed() > Duration::from_secs(30))
        {
            self.save();
        }
        self.render(ctx);
        self.shell.sync(
            self.player.playing(),
            self.profile.queue.mode,
            self.profile.overlay,
            self.overlay_locked,
        );
        self.show_overlays(ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.player.playing() {
            65
        } else {
            350
        }));
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.scan_seq.fetch_add(1, Ordering::Relaxed);
        self.capture.cancel();
        self.background.stop();
        self.video.stop();
        if let Some(client) = &self.transfers.client {
            client.cancel();
        }
        self.save();
    }
}
