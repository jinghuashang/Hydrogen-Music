use super::*;
use crate::video::decode::{Movie, Picture};
use egui::{Color32, Rect, TextureHandle, Ui};
use std::{collections::BTreeMap, path::Path, thread};

mod editor;
mod timeline;

const PINK: Color32 = Color32::from_rgb(255, 192, 203);

// 原版时间轴以秒计；在导入边界换算，之后统一使用播放器的毫秒时钟。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Segment {
    start: u64,
    end: u64,
    video_timing: u64,
}

impl Segment {
    fn video_end(self) -> Option<u64> {
        self.video_timing
            .checked_add(self.end.checked_sub(self.start)?)
    }

    fn legacy(row: &Value) -> Option<Self> {
        let millis = |v: &Value| {
            let seconds = v.as_f64()?;
            (seconds >= 0. && seconds * 1000. < u64::MAX as f64)
                .then(|| (seconds * 1000.).round() as u64)
        };
        Some(Self {
            start: millis(&row["start"])?,
            end: millis(&row["end"])?,
            video_timing: millis(&row["videoTiming"])?,
        })
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Link {
    path: PathBuf,
    timing: Vec<Segment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<crate::video::bilibili::Origin>,
}

impl Link {
    fn validate(&self, song: u64, video: u64) -> Result<(), &'static str> {
        if self.timing.is_empty() {
            return Err("请添加时间段");
        }
        let mut previous = 0;
        for part in &self.timing {
            if part.start < previous {
                return Err("歌曲时间段不能重叠");
            }
            if part.end.saturating_sub(part.start) <= 3000 {
                return Err("结束点须比起点晚 3 秒以上");
            }
            if part.end > song {
                return Err("结束点超出了歌曲时长");
            }
            if part.video_end().is_none_or(|end| end > video) {
                return Err("片段超出了视频时长，请缩短片段或提前视频起点");
            }
            previous = part.end;
        }
        Ok(())
    }

    fn at(&self, ms: u64) -> Option<(Segment, u64)> {
        let index = self.timing.partition_point(|part| part.end <= ms);
        let part = *self.timing.get(index)?;
        let offset = ms.checked_sub(part.start)?;
        Some((part, part.video_timing.checked_add(offset)?))
    }
}

fn local_mp4(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return false;
        }
    }
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
}

fn open_movie(path: &Path) -> Result<Movie> {
    if !local_mp4(path) || !path.is_file() {
        return Err("找不到本地 MP4，请重新选择视频".into());
    }
    Movie::open(path)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct VideoLinks {
    songs: BTreeMap<String, Link>,
}

impl VideoLinks {
    pub(super) fn paths(&self) -> impl Iterator<Item = &Path> {
        self.songs.values().map(|link| link.path.as_path())
    }

    pub(super) fn import(&mut self, doc: &Value) -> Result<usize> {
        let rows = doc["musicVideo"]
            .as_array()
            .ok_or("请选择旧版 musicVideo.json")?;
        let mut added = 0;
        let mut valid = false;
        for row in rows {
            // 旧版本地歌曲使用临时随机 ID，不能据此猜测本机曲库的文件。
            let id = crate::number(&row["id"]);
            let Some(path) = row["path"].as_str().map(Path::new).filter(|p| local_mp4(p)) else {
                continue;
            };
            if id == 0 {
                continue;
            }
            let Some(mut timing) = row["timing"].as_array().and_then(|items| {
                items
                    .iter()
                    .map(Segment::legacy)
                    .collect::<Option<Vec<_>>>()
            }) else {
                continue;
            };
            timing.sort_unstable_by_key(|part| part.start);
            let link = Link {
                path: path.into(),
                timing,
                origin: crate::video::bilibili::Origin::legacy(row),
            };
            if link.validate(u64::MAX, u64::MAX).is_err() {
                continue;
            }
            valid = true;
            // 只合并新歌，不复制直链、请求参数、登录信息，也不覆盖已有设置。
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.songs.entry(id.to_string())
            {
                entry.insert(link);
                added += 1;
            }
        }
        if !valid {
            return Err("没有可导入的本地 MP4 关联，请为本地歌曲重新选择视频".into());
        }
        Ok(added)
    }
}

#[derive(Default)]
pub(super) struct Background {
    pub(super) account: Option<crate::video::bilibili::Account>,
    editor: Option<editor::Editor>,
    active: Option<Playback>,
    fading: Option<(TextureHandle, f64, f32)>,
    worker: Option<thread::JoinHandle<()>>,
}

struct Playback {
    song: String,
    segment: Segment,
    target: u64,
    frames: Option<mpsc::Receiver<Result<Picture>>>,
    next: Option<Picture>,
    texture: Option<TextureHandle>,
    displayed: u64,
    started: Instant,
    visible_since: Option<f64>,
}

impl Playback {
    fn needs_seek(&self, target: u64, playing: bool) -> bool {
        if self.frames.is_none() && self.texture.is_none() {
            // 解码错误只通知一次；离开片段或重新绑定后才重试。
            return false;
        }
        target < self.target
            || target - self.target > if playing { 350 } else { 0 }
            || (self.texture.is_some()
                && self.next.is_none()
                && self.frames.is_some()
                && target.saturating_sub(self.displayed) > 1000
                && self.started.elapsed() > Duration::from_secs(2))
    }

    fn update(&mut self, ctx: &Context, target: u64, playing: bool) -> Result<()> {
        self.target = target;
        let mut present = None;
        // 只上传当前时钟之前的最后一帧，未来帧留到下一次绘制；暂停时保留画面。
        for _ in 0..4 {
            if self.next.is_none() {
                let Some(rx) = &self.frames else { break };
                match rx.try_recv() {
                    Ok(frame) => self.next = Some(frame?),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.frames = None;
                        if present.is_none() && self.texture.is_none() {
                            return Err("视频未返回画面".into());
                        }
                        break;
                    }
                }
            }
            if self.next.as_ref().is_some_and(|frame| frame.ms > target) {
                break;
            }
            present = self.next.take();
        }
        if let Some(frame) = present {
            self.displayed = frame.ms;
            frame.upload(ctx, &mut self.texture);
        }
        if self.frames.is_some() && (playing || self.next.is_none()) {
            let delay = self
                .next
                .as_ref()
                .map_or(5, |frame| frame.ms.saturating_sub(target));
            ctx.request_repaint_after(Duration::from_millis(delay.min(50)));
        }
        Ok(())
    }
}

impl Background {
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }

    pub(super) fn stop(&mut self) {
        // 释放接收端会唤醒阻塞的发送端；编辑器与播放生命周期相互独立。
        self.active = None;
        self.fading = None;
    }

    fn start(&mut self, song: &str, path: &Path, segment: Segment, target: u64) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(2);
        let path = path.to_owned();
        // 与独立视频页不同，只解码图像。音频和暂停、定位全部由歌曲播放器控制。
        let worker = thread::Builder::new()
            .name("hydrogen-background".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let result = open_movie(&path).and_then(|movie| {
                    if segment.video_end().is_none_or(|end| end > movie.duration) {
                        return Err("时间段超出视频时长，请重新编辑".into());
                    }
                    movie.frames(target, &tx)
                });
                if let Err(e) = result {
                    let _ = tx.send(Err(e));
                }
            });
        self.active = Some(Playback {
            song: song.into(),
            segment,
            target,
            frames: worker.is_ok().then_some(rx),
            next: None,
            texture: None,
            displayed: 0,
            started: Instant::now(),
            visible_since: None,
        });
        self.worker = Some(worker.map_err(|e| e.to_string())?);
        Ok(())
    }

    fn paint(
        &mut self,
        ui: &Ui,
        rect: Rect,
        song: &str,
        link: &Link,
        ms: u64,
        playing: bool,
    ) -> Result<bool> {
        let now = ui.input(|i| i.time);
        let Some((segment, target)) = link.at(ms) else {
            // 离开时间段立即释放解码线程；仅用最后一张纹理完成原版的 0.4 秒淡出。
            if let Some(active) = self.active.take() {
                if let (Some(frame), Some(since)) = (active.texture, active.visible_since) {
                    self.fading = Some((frame, now, fade(now - since)));
                }
            }
            if let Some((frame, since, opacity)) = &self.fading {
                let alpha = opacity * (1. - fade((now - since) / 0.4));
                if alpha > 0. {
                    paint_frame(ui, rect, frame, alpha);
                    ui.ctx().request_repaint();
                    return Ok(true);
                }
                self.fading = None;
            }
            return Ok(false);
        };
        self.fading = None;
        if self.active.as_ref().is_some_and(|active| {
            active.song != song || active.segment != segment || active.needs_seek(target, playing)
        }) {
            self.stop();
        }
        if self.active.is_none() {
            // 快速连续定位只保留最新目标，绝不让多个解码线程并行追赶。
            if self.worker.as_ref().is_some_and(|job| !job.is_finished()) {
                ui.ctx().request_repaint_after(Duration::from_millis(12));
                return Ok(false);
            }
            self.start(song, &link.path, segment, target)?;
        }
        let Some(active) = &mut self.active else {
            return Ok(false);
        };
        if let Err(e) = active.update(ui.ctx(), target, playing) {
            active.frames = None;
            active.texture = None;
            return Err(e);
        }
        let Some(texture) = &active.texture else {
            return Ok(false);
        };
        let alpha = fade(now - *active.visible_since.get_or_insert(now));
        if alpha < 1. {
            ui.ctx().request_repaint();
        }
        paint_frame(ui, rect, texture, alpha);
        Ok(true)
    }
}

fn fade(seconds: f64) -> f32 {
    motion::ease(seconds as f32, [0.25, 0.1, 0.25, 1.])
}

fn paint_frame(ui: &Ui, rect: Rect, texture: &TextureHandle, alpha: f32) {
    // 桌面版的播放器保留完整画幅，只有 Web 嵌入模式才裁切画面铺满。
    let size = texture.size_vec2();
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    let dst = Rect::from_center_size(rect.center(), size * scale);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let bars = Color32::from_black_alpha((255. * alpha) as u8);
    for bar in [
        Rect::from_min_max(rect.min, egui::pos2(dst.left(), rect.bottom())),
        Rect::from_min_max(egui::pos2(dst.right(), rect.top()), rect.max),
        Rect::from_min_max(rect.min, egui::pos2(rect.right(), dst.top())),
        Rect::from_min_max(egui::pos2(rect.left(), dst.bottom()), rect.max),
    ] {
        if bar.is_positive() {
            p.rect_filled(bar, 0., bars);
        }
    }
    p.image(
        texture.id(),
        dst,
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::from_white_alpha((255. * alpha) as u8),
    );
}

impl App {
    pub(super) fn floating_video(&mut self, ctx: &Context) {
        let Some((rect, amount)) = self.video.floating_rect(ctx) else {
            return;
        };
        let alpha = fade(amount as f64);
        egui::Area::new("floating-mv".into())
            .order(egui::Order::Foreground)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .fixed_pos(rect.min)
            .default_size(rect.size())
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                if !self.video.fullscreen() {
                    ui.painter().add(
                        egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 16,
                            spread: 5,
                            color: Color32::from_black_alpha((26. * alpha) as u8),
                        }
                        .as_shape(rect, 0),
                    );
                }
                let mut stage = theme::region(ui, rect, "floating-stage");
                motion::zoom(&mut stage, rect, 0.8 + 0.2 * alpha, alpha, rect, |ui| {
                    self.video.show(
                        ui,
                        &self.provider,
                        &self.account.cookie,
                        &self.handle,
                        self.profile
                            .video_dir
                            .as_deref()
                            .or(self.profile.download_dir.as_deref()),
                        None,
                    );
                });
            });
    }

    pub(super) fn paint_background(&mut self, ui: &Ui, rect: Rect) -> bool {
        let link = self
            .profile
            .queue
            .current()
            .filter(|song| {
                self.profile.music_video && !self.loaded.is_empty() && song.id == self.loaded
            })
            .and_then(|song| self.profile.videos.songs.get(&song.id));
        let Some(link) = link else {
            self.background.stop();
            return false;
        };
        match self.background.paint(
            ui,
            rect,
            &self.loaded,
            link,
            self.song_position(),
            self.player.playing(),
        ) {
            Ok(visible) => visible,
            Err(message) => {
                self.notify(format!("背景视频：{message}"));
                false
            }
        }
    }
}
