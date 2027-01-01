//! 两个独立的原生窗口，共享同一帧播放时钟，不另起歌词计时器。
use super::*;
#[cfg(windows)]
use egui::pos2;
use egui::{
    vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect, Sense, Ui, ViewportBuilder,
    ViewportId,
};
use egui_phosphor::regular as icons;
use serde::{Deserialize, Serialize};

mod style;
use style::Style;
#[cfg(windows)]
mod windows;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct OverlaySettings {
    desktop: Style<false>,
    taskbar: Style<true>,
    offset_x: i32,
    offset_y: i32,
    bounds: Option<[f32; 4]>,
    #[serde(skip)]
    reset_position: bool,
    #[serde(skip)]
    last_caption: String,
    #[serde(skip)]
    entered: Option<Instant>,
    #[cfg(windows)]
    #[serde(skip)]
    bar: Option<windows::Taskbar>,
    #[cfg(windows)]
    #[serde(skip)]
    floating_layer: windows::Layer,
}

impl OverlaySettings {
    pub(super) fn register_fonts(&self, fonts: &mut egui::FontDefinitions) {
        self.desktop.register(fonts);
        self.taskbar.register(fonts);
    }

    pub(super) fn import(&mut self, other: &Value) {
        self.desktop.import(other, "desktopLyric");
        self.taskbar.import(other, "taskbarLyric");
        for (key, value, limit) in [
            ("taskbarLyricOffsetX", &mut self.offset_x, 6000),
            ("taskbarLyricOffsetY", &mut self.offset_y, 400),
        ] {
            if let Some(n) = style::number(&other[key]) {
                *value = (n.round() as i32).clamp(-limit, limit);
            }
        }
    }
}

struct Caption<'a> {
    text: &'a str,
    translation: &'a str,
    progress: f32,
    timed_words: bool,
}

impl<'a> Caption<'a> {
    fn at(title: Option<&'a str>, lines: &'a [Line], ms: u64, end: u64, translate: bool) -> Self {
        if let Some(i) = title.and_then(|_| crate::lyrics::active(lines, ms)) {
            let line = &lines[i];
            if !line.text.is_empty()
                && !["纯音乐", "暂无歌词", "没有歌词", "无歌词"]
                    .iter()
                    .any(|s| line.text.contains(*s))
            {
                let next = lines.get(i + 1).map_or(end, |l| l.ms);
                return Self {
                    text: &line.text,
                    translation: if translate { &line.translation } else { "" },
                    progress: line.progress(ms, next).clamp(0., 1.),
                    timed_words: line.has_words(),
                };
            }
        }
        Self {
            text: title.filter(|s| !s.is_empty()).unwrap_or("Hydrogen Music"),
            translation: "",
            progress: 0.,
            timed_words: false,
        }
    }
}

impl App {
    pub(super) fn overlay_settings(&mut self, ui: &mut Ui) -> bool {
        use panels::{field_button, group_title, setting, switch};
        let settings = &mut self.profile.overlay_settings;
        group_title(ui, "桌面歌词");
        let mut changed = switch(ui, "桌面歌词", &mut self.profile.overlay);
        if self.profile.overlay {
            changed |= settings.desktop.controls(ui);
            changed |= switch(ui, "锁定歌词窗口（鼠标穿透）", &mut self.overlay_locked);
            if setting(ui, "窗口位置和大小", 200., |ui| {
                field_button(ui, "恢复默认位置", 200.).clicked()
            }) {
                settings.bounds = None;
                settings.reset_position = true;
                changed = true;
            }
        }
        #[cfg(windows)]
        {
            group_title(ui, "任务栏");
            changed |= switch(ui, "任务栏歌词", &mut self.profile.taskbar);
            if self.profile.taskbar {
                changed |= settings.taskbar.controls(ui);
                for (name, offset, limit) in [
                    ("水平偏移(px)", &mut settings.offset_x, 6000),
                    ("垂直偏移(px)", &mut settings.offset_y, 400),
                ] {
                    changed |= panels::number_field(
                        ui,
                        name,
                        egui::DragValue::new(offset)
                            .range(-limit..=limit)
                            .suffix(" px"),
                    );
                }
                if setting(ui, "任务栏位置", 200., |ui| {
                    field_button(ui, "重置偏移", 200.).clicked()
                }) {
                    settings.offset_x = 0;
                    settings.offset_y = 0;
                    changed = true;
                }
            }
        }
        if settings.desktop.take_font_change() | settings.taskbar.take_font_change() {
            theme::install(&self.ctx, self.profile.custom_font.as_deref(), settings);
        }
        #[cfg(windows)]
        if changed {
            settings.floating_layer.invalidate();
            if let Some(bar) = &mut settings.bar {
                bar.layer.invalidate();
            }
        }
        changed
    }

    pub(super) fn show_overlays(&mut self, ctx: &Context) {
        let desktop = self.profile.overlay;
        let title = self.profile.queue.current().map(|s| s.title.as_str());
        let taskbar = cfg!(windows) && self.profile.taskbar && title.is_some();
        #[cfg(windows)]
        {
            let settings = &mut self.profile.overlay_settings;
            if !taskbar {
                settings.bar = None;
            }
            if !desktop {
                settings.floating_layer.close();
            }
        }
        if !desktop && !taskbar {
            return;
        }
        let caption = Caption::at(
            title,
            &self.lines,
            self.song_position(),
            self.now_playing
                .trial_ms
                .as_ref()
                .map_or_else(|| self.duration(), |r| r.end),
            self.profile.show_translation,
        );
        let playing = self.player.playing();
        let settings = &mut self.profile.overlay_settings;
        // 只在可见文本变化时淡入。更新逐字时间、暂停或重绘窗口都不应重新播放动画。
        if settings.last_caption != caption.text {
            settings.last_caption.clear();
            settings.last_caption.push_str(caption.text);
            settings.entered = Some(Instant::now());
        }
        let opacity = settings.entered.map_or(1., |at| {
            0.2 + 0.8 * motion::css((at.elapsed().as_secs_f32() / 0.22).min(1.))
        });
        if opacity < 1. {
            ctx.request_repaint();
        }
        let mut changed = false;
        let mut command = None;
        let animate = desktop && settings.desktop.karaoke || taskbar && settings.taskbar.karaoke;
        if desktop {
            // 全局快捷键注册成功时由系统统一派发，窗口内不再重复翻转锁定状态。
            let local_key = self.recording.is_none() && !self.shell.lyric_key_registered();
            if local_key && lock_shortcut(ctx) {
                self.overlay_locked = !self.overlay_locked;
                changed = true;
            }
            (command, changed) = {
                let (cmd, moved) = settings.floating(
                    ctx,
                    &caption,
                    self.overlay_locked,
                    playing,
                    opacity,
                    local_key,
                );
                (cmd, changed || moved)
            };
            #[cfg(windows)]
            settings.floating_layer.flush();
        }
        #[cfg(windows)]
        if taskbar {
            let bar = settings.bar.get_or_insert_default();
            if let Some(area) = bar.bounds(ctx, settings.offset_x, settings.offset_y) {
                // 渲染视口保持隐藏，Windows 实际显示的是任务栏内独立的分层子窗口。
                let builder = viewport("Hydrogen · 任务栏歌词绘制", true)
                    .with_position(area.min)
                    .with_inner_size(area.size())
                    .with_min_inner_size([1., 1.])
                    .with_resizable(false);
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("taskbar-lyric"),
                    builder,
                    |ctx, _| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let rect = ui.max_rect();
                                ui.multiply_opacity(opacity);
                                settings.taskbar.paint(
                                    ui,
                                    rect,
                                    &caption,
                                    rect.height() > rect.width(),
                                );
                            });
                        bar.layer
                            .capture(ctx, &caption, opacity, settings.taskbar.karaoke, false);
                    },
                );
                bar.flush();
            }
        }
        if playing && animate && !self.lines.is_empty() && caption.progress < 1. {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        // 在两个视口完成绘制后才切歌，避免其中一个读取到已清空的歌词。
        match command {
            Some(Command::Lock) => {
                self.overlay_locked = !self.overlay_locked;
                changed = true;
            }
            Some(Command::Close) => {
                self.profile.overlay = false;
                changed = true;
            }
            Some(Command::Size(delta)) => {
                settings.desktop.adjust_size(delta);
                #[cfg(windows)]
                settings.floating_layer.invalidate();
                changed = true;
            }
            Some(Command::Settings) => {
                self.control(Action::Show);
                self.go(Page::Settings);
            }
            Some(Command::Playback(action)) => self.control(action),
            None => {}
        }
        if changed {
            self.changed();
        }
    }
}

fn viewport(title: &str, passthrough: bool) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_active(false)
        .with_taskbar(false)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_has_shadow(false)
        .with_transparent(!cfg!(windows))
        .with_visible(!cfg!(windows))
        .with_always_on_top()
        .with_mouse_passthrough(passthrough)
}

fn lock_shortcut(ctx: &Context) -> bool {
    !ctx.wants_keyboard_input()
        && ctx.input(|i| {
            i.modifiers.command
                && i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(egui::Key::L)
        })
}

enum Command {
    Lock,
    Close,
    Settings,
    Size(f32),
    Playback(Action),
}

impl OverlaySettings {
    fn floating(
        &mut self,
        ctx: &Context,
        caption: &Caption<'_>,
        locked: bool,
        playing: bool,
        opacity: f32,
        local_key: bool,
    ) -> (Option<Command>, bool) {
        let id = ViewportId::from_hash_of("desktop-lyric");
        let mut builder = viewport("Hydrogen · 桌面歌词", locked)
            .with_resizable(true)
            .with_min_inner_size([400., 80.]);
        let reset = std::mem::take(&mut self.reset_position);
        // 仅在创建和重置时指定几何位置。拖动中回写上帧坐标会把窗口拉回原处。
        if reset || !ctx.input(|i| i.raw.viewports.contains_key(&id)) {
            if let Some([x, y, w, h]) = self.bounds {
                builder = builder
                    .with_position([x, y])
                    .with_inner_size([w.max(400.), h.max(80.)]);
            } else {
                let work = ctx
                    .input(|i| i.viewport().monitor_size)
                    .map(|size| Rect::from_min_size(Pos2::ZERO, size));
                #[cfg(windows)]
                let work = windows::work_area(ctx.zoom_factor()).or(work);
                builder = builder.with_inner_size([800., 120.]);
                if let Some(area) = work {
                    builder = builder.with_position([area.center().x - 400., area.bottom() - 140.]);
                }
            }
        }
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            let mut moved = false;
            if let Some(r) = ctx.input(|i| i.viewport().outer_rect).filter(|_| !reset) {
                let bounds = [r.left(), r.top(), r.width(), r.height()];
                if self.bounds != Some(bounds) {
                    self.bounds = Some(bounds);
                    moved = true;
                }
            }
            #[cfg(windows)]
            let pointer_inside = !locked && self.floating_layer.pointer_inside();
            #[cfg(not(windows))]
            let pointer_inside = false;
            #[cfg(windows)]
            let mut interacting = false;
            let mut cmd = egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let rect = ui.max_rect();
                    let hover = ui.ctx().animate_bool_with_time(
                        ui.id().with("desktop-hover"),
                        !locked && (pointer_inside || ui.rect_contains_pointer(rect)),
                        0.25,
                    );
                    if hover > 0. {
                        ui.painter().rect_filled(
                            rect,
                            8.,
                            Color32::from_black_alpha((89. * hover) as u8),
                        );
                    }
                    #[cfg(windows)]
                    {
                        interacting = hover > 0. || pointer_inside;
                    }
                    let mut body = theme::region(ui, rect, "desktop-words");
                    body.multiply_opacity(opacity);
                    self.desktop.paint(&body, rect, caption, false);
                    if locked {
                        None
                    } else {
                        toolbar(ui, rect, playing)
                    }
                })
                .inner;
            #[cfg(windows)]
            self.floating_layer.present_desktop(
                ctx,
                caption,
                opacity,
                self.desktop.karaoke,
                locked,
                interacting,
            );
            if ctx.input(|i| i.viewport().close_requested()) {
                cmd = Some(Command::Close);
            } else if local_key && lock_shortcut(ctx) {
                cmd = Some(Command::Lock);
            }
            (cmd, moved)
        })
    }
}

fn toolbar(ui: &mut Ui, rect: Rect, playing: bool) -> Option<Command> {
    let drag = ui.interact(rect, ui.id().with("move"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        return Some(Command::Lock);
    }
    if !ui.rect_contains_pointer(rect) {
        return None;
    }
    ui.ctx().set_cursor_icon(CursorIcon::Grab);
    let grip = Rect::from_min_max(rect.max - vec2(22., 22.), rect.max);
    ui.painter()
        .rect_filled(grip, 4., Color32::from_black_alpha(160));
    ui.painter().text(
        grip.center(),
        Align2::CENTER_CENTER,
        icons::ARROWS_OUT_SIMPLE,
        FontId::proportional(15.),
        Color32::WHITE,
    );
    if ui.rect_contains_pointer(grip) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        if ui.input(|i| i.pointer.primary_pressed()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(
                egui::ResizeDirection::SouthEast,
            ));
        }
    }
    let buttons = [
        (
            icons::SKIP_BACK,
            "上一首",
            Command::Playback(Action::Previous),
        ),
        (
            if playing { icons::PAUSE } else { icons::PLAY },
            "播放 / 暂停",
            Command::Playback(Action::Toggle),
        ),
        (
            icons::SKIP_FORWARD,
            "下一首",
            Command::Playback(Action::Next),
        ),
        ("A-", "缩小字号", Command::Size(-2.)),
        ("A+", "放大字号", Command::Size(2.)),
        (
            icons::LOCK_SIMPLE,
            "锁定并穿透（主窗口 Ctrl+Alt+L 解锁）",
            Command::Lock,
        ),
        (icons::GEAR, "歌词设置", Command::Settings),
        (icons::X, "关闭桌面歌词", Command::Close),
    ];
    let bar = Rect::from_center_size(
        rect.center_top() + vec2(0., 20.),
        vec2(48. + 36. * buttons.len() as f32, 28.),
    );
    ui.painter()
        .rect_filled(bar, 6., Color32::from_rgba_unmultiplied(26, 26, 26, 217));
    ui.painter().text(
        bar.left_center() + vec2(20., 0.),
        Align2::CENTER_CENTER,
        icons::ARROWS_OUT_SIMPLE,
        FontId::proportional(16.),
        Color32::WHITE,
    );
    for (index, (glyph, title, command)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(bar.min + vec2(40. + 36. * index as f32, 4.), vec2(28., 20.));
        let response = theme::hit(ui, r, title);
        let hover = ui
            .ctx()
            .animate_bool_with_time(response.id, response.hovered(), 0.2);
        let close = matches!(command, Command::Close);
        let bg = if close {
            Color32::from_rgb(229, 57, 53)
        } else {
            Color32::from_white_alpha(51)
        };
        let ink = if close {
            Color32::WHITE
        } else {
            Color32::from_rgb(
                (255. - hover * 19.) as u8,
                (255. - hover * 190.) as u8,
                (255. - hover * 190.) as u8,
            )
        };
        ui.painter().rect_filled(r, 4., bg.gamma_multiply(hover));
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(if glyph.starts_with('A') { 13. } else { 16. }),
            ink,
        );
        if response.clicked() {
            return Some(command);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeks_backwards_and_never_leaks_caption_when_queue_is_cleared() {
        let lines = crate::lyrics::parse("[00:01]第一行\n[00:05]第二行", "[00:01]译文", "");
        let caption = |ms| Caption::at(Some("歌名"), &lines, ms, 9000, true);
        assert_eq!(caption(7500).text, "第二行");
        assert_eq!(caption(2000).translation, "译文");
        assert_eq!(caption(500).text, "歌名");
        assert_eq!(
            Caption::at(None, &lines, 6000, 9000, true).text,
            "Hydrogen Music"
        );
    }
}
