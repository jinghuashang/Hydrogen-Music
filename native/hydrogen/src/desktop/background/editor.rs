use super::*;
use crate::desktop::{account::qr_texture, theme};
use crate::video::bilibili::{self, Account, Info, Login, Origin, Status, Stream};
use std::sync::atomic::AtomicU8;

mod panel;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Login,
    Replace,
    Remove,
}

enum Reply {
    File(PathBuf, u64, u16),
    Info(Info),
    Saved(Info, Option<Stream>),
    Part(u64, u64, Stream),
    Cached(tempfile::NamedTempFile, u64),
    Login(Login),
    Poll(Status),
}

struct Job {
    abort: tokio::task::AbortHandle,
    rx: mpsc::Receiver<Result<Reply>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

#[derive(Default)]
pub(super) struct Editor {
    id: String,
    title: String,
    duration: u64,
    link: Link,
    video: u64,
    height: u16,
    error: String,
    pending: Option<Job>,
    metadata: Option<Job>,
    draft: Segment,
    dirty: bool,
    editing: Option<usize>,
    timeline: timeline::Timeline,
    query: String,
    info: Option<Info>,
    qualities: Vec<(u64, String)>,
    progress: Option<Arc<AtomicU8>>,
    dialog: Option<Dialog>,
    login: Option<(Login, Instant)>,
    qr: Option<TextureHandle>,
    scanned: bool,
    opened: Option<f64>,
    closing: Option<f64>,
    dialog_started: Option<f64>,
    video_entered: Option<f64>,
    quality_entered: Option<f64>,
    segment_change: Option<panel::SegmentChange>,
}

impl Editor {
    fn start(
        &mut self,
        handle: &Handle,
        work: impl Future<Output = Result<Reply>> + Send + 'static,
    ) {
        self.error.clear();
        self.metadata = None;
        let (send, rx) = mpsc::channel();
        // 切换来源或关闭窗口会丢弃旧接收端，过期的异步结果不能改变新草稿。
        let abort = handle
            .spawn(async move {
                let _ = send.send(work.await);
            })
            .abort_handle();
        self.pending = Some(Job { abort, rx });
    }

    fn choose(&mut self, path: PathBuf, handle: &Handle) {
        self.start(handle, async move {
            tokio::task::spawn_blocking(move || {
                let movie = open_movie(&path)?;
                Ok(Reply::File(path, movie.duration, movie.height))
            })
            .await
            .map_err(|_| "读取视频信息失败")?
        });
    }

    fn search(&mut self, handle: &Handle, account: Option<&Account>) {
        let Some(id) = bilibili::bv(self.query.trim()) else {
            self.error = "请输入视频链接或 BV 号".into();
            return;
        };
        let id = id.to_owned();
        let client = account.map(|a| a.client.clone());
        self.start(handle, async move {
            let client = match client {
                Some(c) => c,
                None => crate::video::http()?,
            };
            bilibili::lookup(&client, &id).await.map(Reply::Info)
        });
    }

    // 重新打开已缓存的 B 站记录时先检查本地视频，再补充分 P 和清晰度。
    // 仅加载元数据；离线、登录失效或仅调整时间段都不应导致重新下载。
    fn describe_saved(&mut self, handle: &Handle, account: Option<&Account>) {
        let Some(origin) = self.link.origin.clone() else {
            return;
        };
        let client = account.map(|a| a.client.clone());
        self.start(handle, async move {
            let client = match client {
                Some(c) => c,
                None => crate::video::http()?,
            };
            let info = bilibili::lookup(&client, &origin.bv).await?;
            if !info.parts.iter().any(|part| part.cid == origin.cid) {
                return Err("原分 P 已不可用，可继续使用本地缓存".into());
            }
            let quality = if origin.quality == 0 {
                64
            } else {
                origin.quality
            };
            let stream = bilibili::play_url(&client, &origin.bv, origin.cid, quality)
                .await
                .ok();
            Ok(Reply::Saved(info, stream))
        });
        // 补充视频信息时不锁住本地时间轴；新搜索、删除或关闭会中断补充任务。
        self.metadata = self.pending.take();
    }

    fn select_part(&mut self, handle: &Handle, account: Option<&Account>, cid: u64, quality: u64) {
        let Some(info) = &self.info else { return };
        let id = info.id.clone();
        let client = account.map(|a| a.client.clone());
        self.start(handle, async move {
            let client = match client {
                Some(c) => c,
                None => crate::video::http()?,
            };
            let stream =
                bilibili::play_url(&client, &id, cid, if quality == 0 { 64 } else { quality })
                    .await?;
            Ok(Reply::Part(cid, quality, stream))
        });
    }

    fn load_draft(&mut self, index: Option<usize>) {
        self.editing = index;
        self.draft = if let Some(i) = index {
            self.link.timing[i]
        } else {
            // 删除或缩短中间片段后，优先使用能容纳新片段的空档。
            let mut start = 0;
            let mut end = self.duration;
            for part in &self.link.timing {
                if part.start.saturating_sub(start) > 3000 {
                    end = end.min(part.start);
                    break;
                }
                start = part.end.min(self.duration);
            }
            Segment {
                start,
                end: end.min(start.saturating_add(self.video)),
                video_timing: 0,
            }
        };
        self.error.clear();
        self.dirty = false;
    }

    fn begin_login(&mut self, handle: &Handle) {
        self.dialog = Some(Dialog::Login);
        self.dialog_started = None;
        self.qr = None;
        self.login = None;
        self.scanned = false;
        self.start(handle, async { Login::start().await.map(Reply::Login) });
    }

    fn close_login(&mut self) {
        self.pending = None;
        self.login = None;
        self.qr = None;
        self.dialog = None;
        self.dialog_started = None;
        self.error.clear();
    }

    fn poll(&mut self, app: &mut App) -> Result<bool> {
        if let Some((login, at)) = self.login.take() {
            let remaining = Duration::from_secs(1).saturating_sub(at.elapsed());
            if remaining.is_zero() {
                self.start(
                    &app.handle,
                    async move { login.poll().await.map(Reply::Poll) },
                );
            } else {
                self.login = Some((login, at));
                app.ctx.request_repaint_after(remaining);
            }
        }
        let Some(job) = self.pending.as_ref().or(self.metadata.as_ref()) else {
            return Ok(false);
        };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Disconnected) => Err("视频任务意外结束".into()),
            Err(mpsc::TryRecvError::Empty) => {
                app.ctx.request_repaint_after(Duration::from_millis(50));
                return Ok(false);
            }
        };
        self.pending = None;
        self.metadata = None;
        self.progress = None;
        match result? {
            Reply::File(path, duration, height) => {
                if self.link.path != path || self.info.is_some() {
                    self.link = Link {
                        path,
                        ..Default::default()
                    };
                    self.query.clear();
                }
                self.info = None;
                self.qualities.clear();
                self.video = duration;
                self.height = height;
                self.video_entered = Some(app.ctx.input(|i| i.time));
                self.quality_entered = self.video_entered;
                self.segment_change = None;
                self.load_draft((!self.link.timing.is_empty()).then_some(0));
                if self.link.origin.is_some() {
                    self.describe_saved(&app.handle, app.background.account.as_ref());
                }
            }
            Reply::Saved(info, stream) => {
                self.info = Some(info);
                self.video_entered = Some(app.ctx.input(|i| i.time));
                if let Some(stream) = stream {
                    self.qualities = stream.choices;
                } else {
                    self.error = "未取得在线清晰度，仍可编辑本地缓存".into();
                }
            }
            Reply::Info(info) => {
                let saved = self.link.origin.as_ref().filter(|o| o.bv == info.id);
                let cid = saved
                    .and_then(|o| info.parts.iter().find(|part| part.cid == o.cid))
                    .or_else(|| (info.parts.len() == 1).then(|| &info.parts[0]))
                    .map(|p| p.cid);
                let quality = saved.map_or(0, |o| o.quality);
                if saved.is_none() {
                    self.link = Link::default();
                }
                self.info = Some(info);
                self.video_entered = Some(app.ctx.input(|i| i.time));
                self.segment_change = None;
                if self.link.path.as_os_str().is_empty() {
                    self.height = 0;
                    self.video = 0;
                    self.editing = None;
                    self.dirty = false;
                }
                self.qualities.clear();
                if let Some(cid) = cid {
                    self.select_part(&app.handle, app.background.account.as_ref(), cid, quality);
                }
            }
            Reply::Part(cid, requested, stream) => {
                let Some(info) = &self.info else {
                    return Ok(false);
                };
                let selected = self
                    .link
                    .origin
                    .as_ref()
                    .is_some_and(|o| o.cid == cid && o.bv == info.id);
                if requested != 0 && requested != stream.quality && self.video > 0 {
                    return Err("当前账号或视频不支持所选清晰度".into());
                }
                if !selected {
                    self.link.timing.clear();
                }
                let reuse = selected
                    && self.video > 0
                    && !self.link.path.as_os_str().is_empty()
                    && self
                        .link
                        .origin
                        .as_ref()
                        .is_some_and(|o| o.quality == stream.quality);
                if !reuse {
                    self.link.path.clear();
                }
                self.link.origin = Some(Origin {
                    bv: info.id.clone(),
                    cid,
                    quality: stream.quality,
                });
                if !reuse {
                    self.video = stream.duration;
                }
                self.qualities = stream.choices;
                self.quality_entered = Some(app.ctx.input(|i| i.time));
                if !selected {
                    self.segment_change = None;
                }
                if !selected || (self.editing.is_none() && !self.dirty) {
                    self.load_draft((!self.link.timing.is_empty()).then_some(0));
                }
                if requested != 0 && requested != stream.quality {
                    self.error = "原清晰度不可用，已显示服务端实际返回的清晰度".into();
                }
            }
            Reply::Login(login) => {
                self.qr = Some(qr_texture(&app.ctx, login.url.as_str())?);
                self.login = Some((login, Instant::now()));
            }
            Reply::Poll(Status::Waiting(login, scanned)) => {
                self.scanned = scanned;
                self.login = Some((login, Instant::now()));
            }
            Reply::Poll(Status::Expired) => self.begin_login(&app.handle),
            Reply::Poll(Status::Confirmed(account)) => {
                app.background.account = Some(account);
                self.close_login();
                app.notify("登录成功");
                if self.info.is_some() {
                    self.search(&app.handle, app.background.account.as_ref());
                }
            }
            Reply::Cached(file, duration) => {
                self.link.validate(self.duration, duration)?;
                // 最后一步才提交文件；取消、校验失败和关闭编辑器都保留原关联。
                let path = file.path().with_file_name(format!(
                    "Hydrogen-MV-{}.mp4",
                    chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
                ));
                file.persist_noclobber(&path)
                    .map_err(|e| format!("保存视频失败：{}", e.error))?;
                self.link.path = path;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn submit(&mut self, app: &App) -> Result<bool> {
        if !self.link.path.as_os_str().is_empty() {
            return Ok(true);
        }
        let directory = app
            .profile
            .video_dir
            .clone()
            .ok_or("请先在设置中选择音乐视频缓存目录")?;
        let origin = self.link.origin.clone().ok_or("请选择分 P 和清晰度")?;
        let client = match &app.background.account {
            Some(a) => a.client.clone(),
            None => crate::video::http()?,
        };
        let progress = Arc::new(AtomicU8::new(0));
        self.progress = Some(progress.clone());
        self.start(&app.handle, async move {
            let (file, duration) = bilibili::cache(&client, &origin, &directory, move |value| {
                progress.store(value, Ordering::Relaxed)
            })
            .await?;
            Ok(Reply::Cached(file, duration))
        });
        Ok(false)
    }

    fn apply(&mut self) -> Result<()> {
        let parts = &mut self.link.timing;
        let prev = self.editing.map(|i| (i, parts.remove(i)));
        let index = parts.partition_point(|part| part.start < self.draft.start);
        parts.insert(index, self.draft);
        if let Err(reason) = self.link.validate(self.duration, self.video) {
            self.link.timing.remove(index);
            if let Some((i, part)) = prev {
                self.link.timing.insert(i, part);
            }
            return Err(reason.to_owned());
        }
        // 确认覆盖和缓存都可能取消；只有显式添加一段才切换到下一空档。
        self.editing = Some(index);
        self.dirty = false;
        self.error.clear();
        Ok(())
    }

    fn prepare(&mut self) -> Result<()> {
        if self.dirty {
            return self.apply();
        }
        self.link
            .validate(self.duration, self.video)
            .map_err(str::to_owned)
    }
}

impl App {
    pub(in crate::desktop) fn edit_background(&mut self, path: Option<PathBuf>) {
        let Some(song) = self.profile.queue.current() else {
            return;
        };
        let link = self
            .profile
            .videos
            .songs
            .get(&song.id)
            .cloned()
            .unwrap_or_default();
        let path = path.or_else(|| (!link.path.as_os_str().is_empty()).then(|| link.path.clone()));
        let mut editor = Editor {
            id: song.id.clone(),
            title: song.title.clone(),
            duration: self.duration(),
            query: link
                .origin
                .as_ref()
                .map(|o| o.bv.clone())
                .unwrap_or_default(),
            link,
            ..Default::default()
        };
        if let Some(path) = path {
            editor.choose(path, &self.handle);
        }
        self.background.editor = Some(editor);
    }

    pub(in crate::desktop) fn background_editor(&mut self, ctx: &Context) {
        let Some(mut e) = self.background.editor.take() else {
            return;
        };
        let mut save = match e.poll(self) {
            Ok(done) => done,
            Err(message) => {
                e.error = message;
                false
            }
        };
        if !save {
            match e.show(ctx, self) {
                panel::Command::Close => {
                    // 点击关闭即终止任务，不让退场动画期间返回的下载覆盖旧关联。
                    e.pending = None;
                    e.metadata = None;
                    e.login = None;
                    e.progress = None;
                    let now = ctx.input(|i| i.time);
                    let closing = *e.closing.get_or_insert(now);
                    if now - closing >= 0.1 {
                        return;
                    }
                    ctx.request_repaint();
                }
                panel::Command::Remove => {
                    self.profile.videos.songs.remove(&e.id);
                    self.background.stop();
                    self.changed();
                    self.notify("已解除关联，保留视频文件");
                    return;
                }
                panel::Command::Save => match e.submit(self) {
                    Ok(done) => save = done,
                    Err(message) => e.error = message,
                },
                panel::Command::None => (),
            }
        }
        if save {
            self.profile.videos.songs.insert(e.id, e.link);
            self.profile.music_video = true;
            self.background.stop();
            self.changed();
            self.notify("已关联背景视频");
        } else {
            self.background.editor = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_retiming_keeps_the_original_association() {
        let a = Segment {
            start: 0,
            end: 4000,
            video_timing: 0,
        };
        let b = Segment {
            start: 5000,
            end: 9000,
            video_timing: 1200,
        };
        let mut editor = Editor {
            id: "1".into(),
            title: "冬日".into(),
            duration: 10000,
            video: 10000,
            link: Link {
                timing: vec![a, b],
                ..Default::default()
            },
            editing: Some(1),
            draft: Segment { start: 3500, ..b },
            ..Default::default()
        };
        assert!(editor.apply().is_err());
        assert_eq!(editor.link.timing, [a, b]);
        editor.draft = Segment {
            start: 4000,
            end: 7000,
            video_timing: 0,
        };
        assert!(editor.apply().is_err());
        assert_eq!(editor.link.timing, [a, b]);
        editor.draft.end = 8000;
        editor.apply().unwrap();
        assert_eq!(editor.link.at(4500).unwrap().1, 500);
    }

    #[test]
    fn saving_after_edit_or_removal_never_readds_a_deleted_segment() {
        let mut editor = Editor {
            duration: 12000,
            video: 9000,
            ..Default::default()
        };
        editor.load_draft(None);
        assert!(editor.prepare().is_err());
        editor.draft.end = 4200;
        editor.apply().unwrap();
        editor.load_draft(None);
        editor.draft.start = 5200;
        editor.dirty = true;
        editor.prepare().unwrap();
        assert_eq!(editor.link.at(5200).unwrap().1, 0);
        editor.load_draft(Some(1));
        editor.draft.video_timing = 2100;
        editor.dirty = true;
        editor.prepare().unwrap();
        assert_eq!(editor.link.at(5400).unwrap().1, 2300);
        editor.link.timing.remove(0);
        editor.load_draft(None);
        assert_eq!((editor.draft.start, editor.draft.end), (0, 5200));
        editor.link.timing.clear();
        editor.load_draft(None);
        assert!(editor.prepare().is_err());
        assert!(editor.link.at(5400).is_none());
    }

    #[tokio::test]
    async fn canceling_a_replacement_keeps_the_saved_timing_and_the_draft_at_minimum_size() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(
            ctx.clone(),
            Handle::current(),
            dir.path().into(),
            Profile::default(),
            vec![],
            Integration::default(),
        );
        let id = String::from("local-test");
        let start = Segment {
            start: 0,
            end: 5700,
            video_timing: 1200,
        };
        let original = Link {
            timing: vec![start],
            path: "movie.mp4".into(),
            ..Default::default()
        };
        app.profile
            .videos
            .songs
            .insert(id.clone(), original.clone());
        let mut editor = Editor {
            id: id.clone(),
            title: "冬日".into(),
            duration: 7500,
            video: 8000,
            height: 720,
            link: original,
            ..Default::default()
        };
        editor.load_draft(Some(0));
        app.background.editor = Some(editor);
        let mut seconds = 0.;
        let mut frame = |app: &mut App, events| {
            seconds += 0.06;
            ctx.run(
                egui::RawInput {
                    time: Some(seconds),
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(880., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.background_editor(ctx),
            )
        };
        let _ = frame(&mut app, Vec::new());
        let _ = frame(&mut app, Vec::new());
        let mut find = |app: &mut App, label: &str| {
            frame(app, Vec::new())
                .shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("不可见的编辑控件：{label}"))
        };
        let audio = find(&mut app, "音频轴");
        let video = find(&mut app, "视频轴");
        let save = find(&mut app, "添加至歌曲");
        assert!(save.x < 880. && save.y < 600.);
        let mut click = |app: &mut App, pos| {
            let _ = frame(app, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let _ = frame(
                    app,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };
        click(&mut app, video - egui::vec2(76., 31.));
        let trimmed = app.background.editor.as_ref().unwrap().draft;
        assert_eq!(trimmed.video_timing, 2000);
        assert_eq!(trimmed.video_end(), Some(6900));
        click(&mut app, audio - egui::vec2(0., 31.));
        let draft = app.background.editor.as_ref().unwrap().draft;
        assert!((3700..=3800).contains(&draft.start));
        assert_eq!(draft.end, 7500);
        click(&mut app, save);
        assert!(app
            .background
            .editor
            .as_ref()
            .is_some_and(|e| e.dialog == Some(Dialog::Replace)));
        let _ = frame(&mut app, Vec::new());
        let _ = frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let open = app.background.editor.as_ref().unwrap();
        assert!(open.dialog.is_none());
        assert_eq!(open.editing, Some(0));
        assert_eq!(open.draft, draft);
        assert_eq!(open.link.timing, [draft]);
        assert_eq!(app.profile.videos.songs[&id].timing, [start]);
    }

    #[test]
    fn segments_map_song_time_into_video_and_leave_gaps_empty() {
        let first = Segment {
            start: 1000,
            end: 5000,
            video_timing: 2300,
        };
        let second = Segment {
            start: 6000,
            end: 10000,
            video_timing: 0,
        };
        let mut link = Link {
            timing: vec![first, second],
            ..Default::default()
        };
        assert!(link.validate(10000, 6300).is_ok());
        assert_eq!(link.at(6600), Some((second, 600)));
        assert_eq!(link.at(5000), None);
        assert_eq!(link.at(1000), Some((first, 2300)));
        assert_eq!(link.at(999), None);
        assert!(link.validate(9999, 6300).is_err());
        assert!(link.validate(10000, 6299).is_err());
        link.timing[1].start = 4900;
        assert!(link.validate(10000, 6300).is_err());
    }
}
