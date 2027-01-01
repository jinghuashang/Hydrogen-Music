use crate::Result;
use reqwest::{Client, Url};
use serde_json::Value;
use std::time::Duration;

fn http_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(8))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Hydrogen Music/0.2")
}
pub(crate) fn http() -> Result<Client> {
    http_builder().build().map_err(|e| e.to_string())
}
fn trusted(raw: &str, domains: &[&str]) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| "无效视频地址")?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.domain().is_some_and(|host| {
            domains.iter().any(|domain| {
                host == *domain || host.strip_suffix(domain).is_some_and(|p| p.ends_with('.'))
            })
        })
    {
        return Err("视频地址不受支持".into());
    }
    Ok(url)
}
pub(crate) fn cdn_url(raw: &str) -> Result<Url> {
    trusted(
        raw,
        &[
            "bilivideo.com",
            "bilivideo.cn",
            "mcdn.bilivideo.cn",
            "akamaized.net",
        ],
    )
}
pub(crate) async fn bili(raw: &str, params: &Value) -> Result<Value> {
    bili_api(&http()?, raw, params).await
}

async fn bili_api(client: &Client, raw: &str, params: &Value) -> Result<Value> {
    let mut url = trusted(raw, &["api.bilibili.com"])?;
    if url.domain() != Some("api.bilibili.com")
        || !matches!(
            url.path(),
            "/x/web-interface/nav"
                | "/x/web-interface/view"
                | "/x/web-interface/search/type"
                | "/x/web-interface/wbi/search/type"
                | "/x/player/playurl"
                | "/x/player/wbi/playurl"
                | "/x/web-interface/search/all/v2"
        )
    {
        return Err("未知的视频接口".into());
    }
    if let Some(params) = params.as_object() {
        for (k, v) in params {
            if !v.is_null() {
                url.query_pairs_mut().append_pair(
                    k,
                    &v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string()),
                );
            }
        }
    }
    response_json(client.get(url)).await
}

async fn response_json(request: reqwest::RequestBuilder) -> Result<Value> {
    let res: Value = request
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "视频服务请求失败")?
        .json()
        .await
        .map_err(|_| "无法解析视频信息")?;
    if res["code"] != 0 {
        return Err("视频服务未返回结果，请检查 BV 号或稍后重试".into());
    }
    Ok(res)
}

#[cfg(feature = "desktop")]
pub(crate) mod bilibili;

#[cfg(feature = "desktop")]
fn video_request(url: String, bili: bool) -> Result<reqwest::RequestBuilder> {
    // 媒体下载不使用登录客户端；登录状态只在固定的账号和元数据接口之间共享。
    let mut request = http()?.get(url);
    if bili {
        request = request.header("Referer", "https://www.bilibili.com/");
    }
    Ok(request)
}

#[cfg(feature = "desktop")]
async fn fetch_video(
    url: String,
    bili: bool,
    folder: Option<&std::path::Path>,
    progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<tempfile::NamedTempFile> {
    let response = video_request(url, bili)?
        .send()
        .await
        .map_err(|_| "视频下载失败")?;
    crate::download::video_file(response, folder, progress).await
}

#[cfg(feature = "desktop")]
pub(crate) mod decode;
#[cfg(feature = "desktop")]
pub(crate) mod stream;

// 历史记录只保留资源标识和用户输入，不保存临时媒体地址、文件句柄或账号会话。
#[cfg(feature = "desktop")]
#[derive(Clone)]
pub(crate) enum Route {
    Mv(u64, String),
    Local(std::path::PathBuf),
    Search(String, Option<String>),
}

#[cfg(feature = "desktop")]
mod desktop {
    use super::decode::{Movie, Picture};
    use super::*;
    use crate::audio::Player;
    use crate::desktop::theme;
    mod controls;
    use crate::{number, provider::Provider, text};
    use egui::{vec2, Align2, Color32, Context, Key, Rect, Sense, Ui, ViewportCommand};
    use serde_json::json;
    use std::{
        future::Future,
        path::{Path, PathBuf},
        sync::mpsc,
        time::Instant,
    };
    enum Event {
        Results(Vec<(String, String)>),
        Detail(Detail),
        Ready(stream::Media, Box<Movie>, String, u64),
        File(PathBuf),
    }
    #[derive(Default)]
    struct Detail {
        name: String,
        artist: String,
        poster: String,
        qualities: Vec<u64>,
    }

    impl Detail {
        fn parse(data: &Value) -> Result<Self> {
            if !data.is_object() {
                return Err("MV 信息获取失败".into());
            }
            let mut qualities: Vec<_> = data["brs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|row| number(&row["br"]))
                .filter(|&n| n > 0)
                .collect();
            qualities.sort_unstable();
            qualities.dedup();
            let mut poster = text(data, &["/cover"]).replacen("http://", "https://", 1);
            if crate::download::validate_url(&poster, true).is_err() {
                poster.clear();
            }
            Ok(Self {
                name: text(data, &["/name"]).into(),
                artist: text(data, &["/artistName"]).into(),
                poster,
                qualities,
            })
        }
        fn preferred(&self) -> u64 {
            self.qualities
                .iter()
                .rev()
                .find(|&&q| q <= 1080)
                .or_else(|| self.qualities.last())
                .copied()
                .unwrap_or(1080)
        }
    }

    #[derive(Default)]
    pub struct Video {
        query: String,
        selected: Option<String>,
        results: Vec<(String, String)>,
        id: Option<u64>,
        reload: bool,
        title: String,
        detail: Detail,
        quality: u64,
        local: Option<PathBuf>,
        saved: Option<PathBuf>,
        cached: Option<stream::Media>,
        opening: Option<mpsc::Receiver<Result<stream::Audio>>>,
        audio_origin: u64,
        volume: Option<f32>,
        frames: Option<mpsc::Receiver<Result<Picture>>>,
        next: Option<Picture>,
        texture: Option<egui::TextureHandle>,
        duration: u64,
        position: u64,
        started: Option<Instant>,
        audio: Option<Player>,
        buffering: bool,
        paused: bool,
        scrub: Option<u64>,
        fullscreen: Option<Context>,
        floating: Option<controls::Window>,
        controls: controls::State,
        rx: Option<mpsc::Receiver<Result<Event>>>,
        status: String,
        job: Option<tokio::task::AbortHandle>,
    }
    async fn resolve(input: String, client: Option<Client>) -> Result<Event> {
        let client = match client {
            Some(client) => client,
            None => http()?,
        };
        let Some(id) = bilibili::bv(&input) else {
            let data = bili_api(
                &client,
                "https://api.bilibili.com/x/web-interface/search/type",
                &json!({"search_type":"video","keyword":input}),
            )
            .await?;
            let rows = data["data"]["result"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    Some((
                        item["bvid"].as_str()?.into(),
                        item["title"]
                            .as_str()?
                            .replace("<em class=\"keyword\">", "")
                            .replace("</em>", ""),
                    ))
                })
                .collect();
            return Ok(Event::Results(rows));
        };
        let info = bilibili::lookup(&client, id).await?;
        let stream = bilibili::play_url(&client, id, info.parts[0].cid, 64).await?;
        let request = video_request(stream.url.into(), true)?;
        let (media, movie) = stream::Media::fetch(request).await?;
        Ok(Event::Ready(media, Box::new(movie), info.title, 0))
    }
    async fn save(source: PathBuf, path: PathBuf) -> Result<Event> {
        let tmp = tempfile::NamedTempFile::new_in(&path).map_err(|e| e.to_string())?;
        tokio::fs::copy(source, tmp.path())
            .await
            .map_err(|e| e.to_string())?;
        let file = path.join(format!(
            "Hydrogen-MV-{}.mp4",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        tmp.persist_noclobber(&file)
            .map_err(|e| e.error.to_string())?;
        Ok(Event::File(file))
    }
    impl Video {
        pub fn open_mv(&mut self, id: u64) {
            self.stop();
            *self = Self {
                reload: true,
                id: Some(id),
                title: "MV".into(),
                ..Self::default()
            };
        }
        pub(crate) fn open_floating_mv(&mut self, id: u64) {
            self.open_mv(id);
            self.floating = Some(controls::Window::default());
        }
        pub fn open_local(&mut self, path: PathBuf) {
            self.stop();
            *self = Self {
                title: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                local: Some(path),
                ..Self::default()
            };
            self.begin(0, false);
        }
        pub fn search(&mut self, text: String) {
            self.stop();
            *self = Self {
                query: text,
                title: "音乐视频".into(),
                ..Self::default()
            };
        }
        pub(crate) fn route(&self) -> Route {
            if let Some(id) = self.id {
                Route::Mv(id, self.title.clone())
            } else if let Some(file) = &self.local {
                Route::Local(file.clone())
            } else {
                Route::Search(self.query.clone(), self.selected.clone())
            }
        }
        pub(crate) fn open_result(
            &mut self,
            input: String,
            handle: &tokio::runtime::Handle,
            client: Option<&Client>,
        ) {
            self.selected = bilibili::bv(&input).map(str::to_owned);
            self.load(handle, resolve(input, client.cloned()));
        }
        pub fn stop(&mut self) {
            self.release();
            self.floating = None;
            self.reload = false;
            self.status.clear();
        }
        fn release(&mut self) {
            if let Some(ctx) = self.fullscreen.take() {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            if let Some(job) = self.job.take() {
                job.abort();
            }
            self.rx = None;
            self.cached = None;
            self.opening = None;
            self.frames = None;
            self.audio = None;
            self.next = None;
            self.texture = None;
            self.started = None;
            self.duration = 0;
            self.position = 0;
            self.scrub = None;
            self.buffering = false;
            self.controls = controls::State::default();
            self.selected = None;
            self.local = None;
            self.saved = None;
        }
        pub(crate) fn saved_path(&self) -> Option<&Path> {
            self.local.as_deref().or(self.saved.as_deref())
        }
        pub fn title(&self) -> &str {
            &self.title
        }
        pub(crate) fn artist(&self) -> &str {
            &self.detail.artist
        }
        pub(crate) fn floating(&self) -> bool {
            self.floating.is_some()
        }
        pub(crate) fn floating_id(&self) -> Option<u64> {
            self.floating.as_ref().and(self.id)
        }
        pub fn is_mv(&self) -> bool {
            self.id.is_some()
        }
        pub fn fullscreen(&self) -> bool {
            self.fullscreen.is_some()
        }
        fn toggle_fullscreen(&mut self, ctx: &Context) {
            self.fullscreen = (!self.fullscreen()).then(|| ctx.clone());
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen()));
        }
        pub fn exit_fullscreen(&mut self, ctx: &Context) -> bool {
            if self.controls.menu.take().is_some() {
                return true;
            }
            if self.fullscreen() {
                self.toggle_fullscreen(ctx);
                return true;
            }
            if let Some(window) = &mut self.floating {
                if window.expanded {
                    window.expanded = false;
                } else {
                    window.close(ctx);
                }
                return true;
            }
            false
        }
        fn begin(&mut self, ms: u64, paused: bool) {
            if let Some(media) = &self.cached {
                media.cancel_readers();
                self.start_movie(None, ms, paused);
            } else if let Some(path) = &self.local {
                match Movie::open(path) {
                    Ok(movie) => self.start_movie(Some(movie), ms, paused),
                    Err(error) => self.status = error,
                }
            }
        }
        fn start_movie(&mut self, movie: Option<Movie>, ms: u64, paused: bool) {
            if let Some(sound) = self.audio.take() {
                self.volume = Some(sound.volume());
            }
            self.frames = None;
            self.opening = None;
            self.next = None;
            self.started = None;
            self.paused = paused;
            self.scrub = None;
            self.status.clear();
            if let Some(movie) = &movie {
                self.duration = movie.duration;
            }
            let ms = ms.min(self.duration);
            self.position = ms;
            self.audio_origin = ms;
            let input = self.cached.as_ref().map(|media| {
                let video = movie.is_none().then(|| media.reader());
                (video, media.reader(), media.index_end())
            });
            if let Some(path) = &self.local {
                if movie.as_ref().is_some_and(|movie| movie.audio) {
                    let mut sound = Player::new();
                    match sound.open(path, false) {
                        Ok(()) => {
                            let speed = self.controls.speed();
                            sound.set_speed(speed);
                            if ms > 0 {
                                if let Err(e) =
                                    sound.seek((ms as f64 / speed as f64).round() as u64)
                                {
                                    self.status = e;
                                }
                            }
                            self.audio_origin = 0;
                            self.install_audio(sound);
                        }
                        Err(e) => self.status = format!("音频轨道不可用：{e}"),
                    }
                }
            }
            // 普通 MV 预解码约 130ms；高分辨率限制排队帧数以控制显存上传前的峰值。
            let capacity = if self.quality > 1080 || movie.as_ref().is_some_and(|m| m.height > 1080)
            {
                2
            } else {
                4
            };
            let (tx, rx) = mpsc::sync_channel(capacity);
            self.frames = Some(rx);
            let (audio, opening) = mpsc::channel();
            self.opening = input.is_some().then_some(opening);
            self.buffering = true;
            let spawned = std::thread::Builder::new()
                .name("hydrogen-avc".into())
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    let run = || -> Result<()> {
                        let movie = match input {
                            Some((video, reader, end)) => {
                                let movie = match video {
                                    Some(video) => Movie::open_reader(video?, end)?,
                                    None => movie.ok_or("视频索引不可用")?,
                                };
                                if movie.audio {
                                    let source = reader.and_then(|r| stream::audio(r, ms));
                                    if audio.send(source).is_err() {
                                        return Ok(());
                                    }
                                }
                                movie
                            }
                            None => movie.ok_or("视频索引不可用")?,
                        };
                        drop(audio);
                        movie.frames(ms, &tx)
                    };
                    if let Err(e) = run() {
                        let _ = tx.send(Err(e));
                    }
                });
            if let Err(e) = spawned {
                self.fail(e.to_string());
            }
        }
        fn install_audio(&mut self, mut sound: Player) {
            if let Some(volume) = self.volume {
                sound.set_volume(volume);
            }
            sound.set_speed(self.controls.speed());
            self.audio = Some(sound);
        }
        fn fail(&mut self, error: String) {
            self.cached = None;
            self.opening = None;
            self.frames = None;
            self.next = None;
            self.audio = None;
            self.started = None;
            self.position = 0;
            self.duration = 0;
            self.buffering = false;
            self.paused = true;
            self.texture = None;
            self.status = error;
        }
        fn elapsed(&self) -> u64 {
            let Some(started) = self.started else {
                return self.position;
            };
            if let Some(audio) = &self.audio {
                if !audio.ended() {
                    let source = (audio.position() as f64 * self.controls.speed() as f64) as u64;
                    return self
                        .audio_origin
                        .saturating_add(source)
                        .max(self.position)
                        .min(self.duration);
                }
            }
            let delta = started.elapsed().as_secs_f64() * self.controls.speed() as f64 * 1000.;
            self.position
                .saturating_add(delta as u64)
                .min(self.duration)
        }
        fn toggle(&mut self) {
            if self.elapsed() >= self.duration {
                self.begin(0, false);
                return;
            }
            self.paused = !self.paused;
            if self.buffering {
                return;
            }
            if self.paused {
                self.position = self.elapsed();
                self.started = None;
                if let Some(audio) = &self.audio {
                    audio.pause();
                }
            } else {
                self.started = Some(Instant::now());
                if let Some(audio) = &self.audio {
                    audio.play();
                }
            }
        }
        fn tick(&mut self, ctx: &Context) {
            if let Some(error) = self.cached.as_ref().and_then(stream::Media::error) {
                self.fail(error);
                return;
            }
            if let Some(rx) = &self.opening {
                match rx.try_recv() {
                    Ok(source) => {
                        self.opening = None;
                        let mut sound = Player::new();
                        match source.and_then(|decoder| sound.start(decoder, false)) {
                            Ok(()) => self.install_audio(sound),
                            Err(error) => self.status = format!("音频轨道不可用：{error}"),
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => self.opening = None,
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(12));
                        return;
                    }
                }
            }
            if let Some(error) = self.audio.as_mut().and_then(Player::take_error) {
                self.status = error;
            }
            let ms = self.elapsed();
            let mut present = None;
            while let Some(rx) = &self.frames {
                if self.next.is_none() {
                    match rx.try_recv() {
                        Ok(Ok(frame)) => self.next = Some(frame),
                        Ok(Err(e)) => {
                            self.fail(e);
                            return;
                        }
                        Err(mpsc::TryRecvError::Disconnected) => {
                            self.frames = None;
                            self.buffering = false;
                            break;
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                    }
                }
                if self.next.as_ref().is_some_and(|frame| frame.ms > ms) && !self.buffering {
                    break;
                }
                present = self.next.take();
                if self.buffering {
                    self.buffering = false;
                    if !self.paused {
                        self.started = Some(Instant::now());
                        if let Some(audio) = &self.audio {
                            audio.play();
                        }
                    }
                }
            }
            if let Some(frame) = present {
                frame.upload(ctx, &mut self.texture);
            }
            if self.started.is_some() && ms >= self.duration {
                if self.controls.repeat {
                    self.begin(0, false);
                    return;
                }
                self.paused = true;
                self.started = None;
                self.position = self.duration;
                if let Some(audio) = &self.audio {
                    audio.pause();
                }
            }
            if self.started.is_some() {
                // 用下一帧的合成时间调度，避免固定轮询与 24/30/60fps 及倍速播放拍频。
                let delay = self.next.as_ref().map_or(5., |frame| {
                    frame.ms.saturating_sub(ms) as f64 / self.controls.speed() as f64
                });
                ctx.request_repaint_after(Duration::from_secs_f64(delay.min(50.) / 1000.));
            } else if self.buffering || self.rx.is_some() {
                ctx.request_repaint_after(Duration::from_millis(8));
            } else if self
                .cached
                .as_ref()
                .is_some_and(|media| media.complete_path().is_none())
            {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        pub fn handle_keys(&mut self, ctx: &Context) -> bool {
            if self.duration == 0 {
                return false;
            }
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.toggle();
            }
            if ctx.input(|i| i.key_pressed(Key::F)) {
                self.toggle_fullscreen(ctx);
            }
            if ctx.input(|i| i.key_pressed(Key::M)) {
                self.mute();
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown)) {
                let delta = if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
                    0.05
                } else {
                    -0.05
                };
                if let Some(sound) = &mut self.audio {
                    sound.set_volume(sound.volume() + delta);
                }
            }
            for (key, delta) in [(Key::ArrowLeft, -5000), (Key::ArrowRight, 5000)] {
                if ctx.input(|i| i.key_pressed(key)) {
                    self.begin(
                        self.elapsed()
                            .saturating_add_signed(delta)
                            .min(self.duration.saturating_sub(1)),
                        self.paused,
                    );
                }
            }
            true
        }
        fn load(
            &mut self,
            handle: &tokio::runtime::Handle,
            work: impl Future<Output = Result<Event>> + Send + 'static,
        ) {
            self.status.clear();
            if let Some(job) = self.job.take() {
                job.abort();
            }
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            self.job = Some(
                handle
                    .spawn(async move {
                        let _ = tx.send(work.await);
                    })
                    .abort_handle(),
            );
        }
        fn load_quality(
            &mut self,
            handle: &tokio::runtime::Handle,
            api: &Provider,
            cookie: &str,
            quality: u64,
        ) {
            let Some(id) = self.id else { return };
            let api = api.clone();
            let cookie = cookie.to_owned();
            self.load(handle, async move {
                let data = api
                    .call("/mv/url", json!({"id":id,"r":quality}), &cookie)
                    .await?;
                let url = text(&data, &["/data/url"]);
                if url.is_empty() {
                    return Err("该 MV 暂无可用播放地址".into());
                }
                let actual = number(&data["data"]["r"]);
                let (media, movie) =
                    stream::Media::fetch(video_request(url.into(), false)?).await?;
                let quality = if actual == 0 { quality } else { actual };
                Ok(Event::Ready(media, Box::new(movie), String::new(), quality))
            });
        }
        pub fn show(
            &mut self,
            ui: &mut egui::Ui,
            provider: &Provider,
            cookie: &str,
            handle: &tokio::runtime::Handle,
            folder: Option<&Path>,
            bili_client: Option<&Client>,
        ) {
            if self.reload {
                self.reload = false;
                if let Some(id) = self.id {
                    let api = provider.clone();
                    let cookie = cookie.to_owned();
                    self.load(handle, async move {
                        let detail = api.call("/mv/detail", json!({"mvid":id}), &cookie).await?;
                        Detail::parse(&detail["data"]).map(Event::Detail)
                    });
                }
            }
            if let Some(r) = self.rx.as_ref().and_then(|r| match r.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("视频任务意外结束".into())),
            }) {
                self.rx = None;
                self.job = None;
                match r {
                    Ok(Event::Results(rows)) => {
                        self.results = rows;
                        if self.results.is_empty() {
                            self.status = "没有找到相关视频".into();
                        }
                    }
                    Ok(Event::Detail(mut detail)) => {
                        if !detail.name.is_empty() {
                            self.title = std::mem::take(&mut detail.name);
                        }
                        let quality = detail.preferred();
                        self.detail = detail;
                        self.load_quality(handle, provider, cookie, quality);
                    }
                    Ok(Event::Ready(media, movie, title, quality)) => {
                        // 切换清晰度期间继续播放当前文件；新文件就绪后沿用播放点和暂停状态。
                        let changing = self.duration > 0;
                        let position = self.elapsed();
                        let paused = if changing {
                            self.paused
                        } else {
                            self.floating()
                        };
                        if !self.is_mv() {
                            self.title = title;
                        }
                        self.cached = Some(media);
                        self.local = None;
                        self.quality = quality;
                        self.saved = None;
                        self.start_movie(Some(*movie), position, paused);
                    }
                    Ok(Event::File(path)) => {
                        self.status = format!("已保存至 {}", path.display());
                        self.saved = Some(path);
                    }
                    Err(e) => self.status = e,
                }
            }
            self.tick(ui.ctx());
            if self.is_mv() || self.duration > 0 {
                match self.stage(ui) {
                    Some(controls::Action::Save) => {
                        if let (Some(source), Some(dir)) = (
                            self.cached
                                .as_ref()
                                .and_then(stream::Media::complete_path)
                                .map(Path::to_owned),
                            folder
                                .map(Path::to_owned)
                                .or_else(|| rfd::FileDialog::new().pick_folder()),
                        ) {
                            self.load(handle, save(source, dir));
                        }
                    }
                    Some(controls::Action::Quality(q)) => {
                        self.load_quality(handle, provider, cookie, q)
                    }
                    Some(controls::Action::Stop) => {
                        self.release();
                        if self.is_mv() {
                            self.status = "播放已停止".into();
                        } else {
                            self.title = "音乐视频".into();
                            self.status.clear();
                        }
                    }
                    Some(controls::Action::Cancel) => {
                        if let Some(job) = self.job.take() {
                            job.abort();
                        }
                        self.rx = None;
                        self.status = "已取消".into();
                    }
                    Some(controls::Action::Retry) => {
                        self.release();
                        self.reload = true;
                        ui.ctx().request_repaint();
                    }
                    None => (),
                }
                return;
            }
            ui.horizontal_wrapped(|ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .desired_width(396.)
                        .hint_text("搜索音乐视频，或输入哔哩哔哩链接 / BV 号"),
                );
                if (theme::action(ui, "查找视频").clicked()
                    || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    && !self.query.trim().is_empty()
                {
                    self.results.clear();
                    self.open_result(self.query.clone(), handle, bili_client);
                }
                if theme::action(ui, "打开本地 MP4").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("视频", &["mp4"])
                        .pick_file()
                    {
                        self.open_local(path);
                    }
                }
            });
            if self.rx.is_some() {
                ui.horizontal(|ui| {
                    ui.strong("正在加载视频…");
                    if ui.button("取消").clicked() {
                        self.stop();
                    }
                });
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            let mut open = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (bv, title) in &self.results {
                    if ui
                        .add_sized(
                            [ui.available_width(), 39.],
                            egui::Button::new(title).frame(false),
                        )
                        .clicked()
                    {
                        open = Some(bv.clone());
                    }
                }
            });
            if let Some(id) = open {
                self.open_result(id, handle, bili_client);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn mv_resolution_uses_the_best_available_source_and_rejects_external_posters() {
            let info = Detail::parse(&json!({
                "name":"回声", "artistName":"乐团", "cover":"file:///private.png",
                "brs":[{"br":2160},{"br":720},{"br":480},{"br":720}]
            }))
            .unwrap();
            assert_eq!(info.preferred(), 720);
            assert_eq!(info.qualities, [480, 720, 2160]);
            assert!(info.poster.is_empty());
            let only_hd = Detail::parse(&json!({"brs":[{"br":2160},{"br":1440}]})).unwrap();
            assert_eq!(only_hd.preferred(), 2160);
        }
    }
}
#[cfg(feature = "desktop")]
pub use desktop::Video;
