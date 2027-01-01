//! MV 详情页和悬浮播放器共用同一解码时钟；控件叠在画面上，不占用视频高度。
use super::*;
use egui::{pos2, FontId, Pos2, Stroke, Vec2};
use egui_phosphor::regular as icons;

const WHITE: Color32 = Color32::WHITE;
const MENU_INK: Color32 = Color32::from_rgb(74, 84, 100);
const SPEED: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];

pub(super) enum Action {
    Save,
    Quality(u64),
    Stop,
    Cancel,
    Retry,
}

#[derive(Clone, Copy)]
pub(super) enum Menu {
    Settings,
    Speed,
    Quality,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) menu: Option<Menu>,
    pub(super) repeat: bool,
    rate: Option<f32>,
    restore_volume: Option<f32>,
    last_input: Option<f64>,
    menu_start: Option<f64>,
}

impl State {
    pub fn speed(&self) -> f32 {
        self.rate.unwrap_or(1.)
    }
}

#[derive(Default)]
pub(super) struct Window {
    pub(super) expanded: bool,
    small: bool,
    opened: Option<f64>,
    closing: Option<f64>,
}

impl Window {
    pub fn close(&mut self, ctx: &Context) {
        self.closing.get_or_insert_with(|| ctx.input(|i| i.time));
        ctx.request_repaint();
    }
}

impl Video {
    // 只有视频本身拥有鼠标命中区域，外层页面保留滚动和点击。返回矩形与进退场的进度。
    pub(crate) fn floating_rect(&mut self, ctx: &Context) -> Option<(Rect, f32)> {
        let full = self.fullscreen();
        let window = self.floating.as_mut()?;
        let now = ctx.input(|i| i.time);
        let start = *window.opened.get_or_insert(now);
        let opacity = match window.closing {
            Some(time) => 1. - (now - time) as f32 / 0.1,
            None => ((now - start) as f32 / 0.1).min(1.),
        };
        if window.closing.is_some() && opacity <= 0. {
            self.stop();
            return None;
        }
        if opacity < 1. {
            ctx.request_repaint();
        }
        let screen = ctx.content_rect();
        if full {
            return Some((screen, opacity));
        }
        let movie_ratio = self.texture.as_ref().map_or(16. / 9., |texture| {
            let size = texture.size_vec2();
            size.x / size.y
        });
        let width = if window.small { 390_f32 } else { 797_f32 }
            .min(screen.width() - 60.)
            .min((screen.height() - if window.small { 100. } else { 40. }) * movie_ratio);
        let size = vec2(width, width / movie_ratio);
        let target = if window.expanded {
            screen
        } else if window.small {
            Rect::from_min_size(screen.right_top() + vec2(-50. - width, 80.), size)
        } else {
            Rect::from_center_size(screen.center(), size)
        };
        let id = egui::Id::new("video-floating-bounds");
        let animate = |key, value| ctx.animate_value_with_time(id.with(key), value, 0.3);
        let rect = Rect::from_min_size(
            pos2(animate(0, target.left()), animate(1, target.top())),
            vec2(animate(2, target.width()), animate(3, target.height())),
        );
        if !window.expanded
            && !window.small
            && ctx.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
            })
        {
            window.small = true;
            self.controls.menu = None;
            ctx.request_repaint();
        }
        Some((rect, opacity))
    }

    pub(super) fn mute(&mut self) {
        if let Some(sound) = &mut self.audio {
            if sound.volume() > 0. {
                self.controls.restore_volume = Some(sound.volume());
                sound.set_volume(0.);
            } else {
                sound.set_volume(self.controls.restore_volume.take().unwrap_or(0.4));
            }
        }
    }

    fn window_buttons(&mut self, ui: &mut Ui, screen: Rect) {
        let full = self.fullscreen();
        let Some(window) = &mut self.floating else {
            return;
        };
        let hover = ui.rect_contains_pointer(screen);
        let alpha = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("video-chrome"), hover, 0.3);
        let mut chrome = theme::region(ui, screen, "window-buttons");
        chrome.multiply_opacity(alpha);
        let close = Rect::from_min_size(screen.right_top() + vec2(-40., 15.), Vec2::splat(25.));
        if icon(&mut chrome, close, icons::X, "关闭视频", 23.) {
            window.close(ui.ctx());
        }
        if !full {
            let expand =
                Rect::from_center_size(screen.right_center() - vec2(29., 0.), Vec2::splat(28.));
            let title = if window.expanded {
                "还原窗口"
            } else {
                "铺满窗口"
            };
            let response = theme::hit(&mut chrome, expand, title);
            let pen = Stroke::new(
                1.5_f32,
                if response.hovered() {
                    Color32::from_white_alpha(204)
                } else {
                    WHITE
                },
            );
            let p = chrome.painter();
            p.rect_stroke(
                expand.shrink(6.).translate(vec2(-2., 2.)),
                0.,
                pen,
                egui::StrokeKind::Inside,
            );
            p.hline(
                expand.left() + 10. ..=expand.right() - 4.,
                expand.top() + 4.,
                pen,
            );
            p.vline(
                expand.right() - 4.,
                expand.top() + 4. ..=expand.bottom() - 10.,
                pen,
            );
            if response.clicked() {
                window.expanded = !window.expanded;
                window.small = false;
            }
        }
    }

    pub(super) fn stage(&mut self, ui: &mut Ui) -> Option<Action> {
        let screen = ui.available_rect_before_wrap();
        let p = ui.painter().clone();
        p.rect_filled(screen, 0., Color32::BLACK);
        if let Some(texture) = &self.texture {
            let size = texture.size_vec2();
            let scale = (screen.width() / size.x).min(screen.height() / size.y);
            let dst = Rect::from_center_size(screen.center(), size * scale);
            p.image(
                texture.id(),
                dst,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        } else if !self.detail.poster.is_empty() {
            let width = screen.width().min(screen.height() * 16. / 9.);
            egui::Image::new(self.detail.poster.as_str()).paint_at(
                ui,
                Rect::from_center_size(screen.center(), vec2(width, width * 9. / 16.)),
            );
            p.rect_filled(screen, 0., Color32::from_black_alpha(120));
        }
        if self.duration == 0 {
            let busy = self.rx.is_some();
            let message = if busy {
                "正在加载 MV…"
            } else if self.status.is_empty() {
                "暂无 MV"
            } else {
                &self.status
            };
            let text = Rect::from_center_size(screen.center(), vec2(screen.width() - 30., 25.));
            theme::label_at(
                ui,
                text,
                message,
                12.,
                Color32::from_white_alpha(180),
                Align2::CENTER_CENTER,
            );
            ui.interact(text, ui.id().with("mv-message"), Sense::hover())
                .on_hover_text(message);
            let retry = Rect::from_center_size(screen.center() + vec2(0., 36.), vec2(80., 26.));
            let clicked = option(ui, retry, if busy { "取消" } else { "重新加载" });
            self.window_buttons(ui, screen);
            return clicked.then_some(if busy { Action::Cancel } else { Action::Retry });
        }
        let viewport = Rect::from_min_max(screen.min, screen.max - vec2(0., 48.));
        let surface = ui.interact(viewport, ui.id().with("picture"), Sense::click());
        let compact = !self.fullscreen() && self.floating.as_ref().is_some_and(|w| w.small);
        if compact && surface.hovered() {
            shade(ui, viewport, true);
        }
        // 点击菜单外仅收起菜单，不同时改变播放状态。
        if surface.clicked() && self.controls.menu.take().is_none() {
            if compact {
                if let Some(window) = &mut self.floating {
                    window.small = false;
                }
            } else if surface.double_clicked() {
                self.toggle(); // 抵消双击第一下引起的播放切换。
                self.toggle_fullscreen(ui.ctx());
            } else {
                self.toggle();
            }
        }
        if self.buffering {
            p.text(
                screen.center(),
                Align2::CENTER_CENTER,
                "正在加载视频…",
                FontId::proportional(13.),
                WHITE,
            );
        } else if self.paused {
            let center = screen.center();
            let floating = self.floating();
            p.circle_filled(
                center,
                25.,
                if floating {
                    Color32::from_white_alpha(230)
                } else {
                    Color32::from_black_alpha(145)
                },
            );
            p.text(
                center + vec2(1., 0.),
                Align2::CENTER_CENTER,
                icons::PLAY,
                FontId::proportional(24.),
                if floating { Color32::BLACK } else { WHITE },
            );
        }
        let now = ui.input(|i| i.time);
        let hovered = ui.rect_contains_pointer(screen);
        if hovered && ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.primary_down()) {
            self.controls.last_input = Some(now);
        }
        let idle = now - *self.controls.last_input.get_or_insert(now);
        let visible = self.paused
            || idle < 2.
            || self.scrub.is_some()
            || self.controls.menu.is_some()
            || ui.rect_contains_pointer(Rect::from_min_max(viewport.left_bottom(), screen.max));
        let alpha = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("video-controls"), visible, 0.2);
        let mut action = None;
        if alpha > 0. {
            let mut overlay = theme::region(ui, screen, "media-controls");
            overlay.multiply_opacity(alpha);
            let offset = if self.floating() {
                52. * (1. - alpha)
            } else {
                0.
            };
            action = self.bar(&mut overlay, screen.translate(vec2(0., offset)));
        }
        self.window_buttons(ui, screen);
        action
    }

    fn bar(&mut self, ui: &mut Ui, screen: Rect) -> Option<Action> {
        let p = ui.painter().clone();
        let bottom = screen.bottom();
        let y = bottom - 29.;
        shade(
            ui,
            Rect::from_min_max(screen.left_bottom() - vec2(0., 90.), screen.max),
            false,
        );
        let button = |x| Rect::from_center_size(pos2(x, y), Vec2::splat(30.));
        let left = screen.left() + 24.;
        let right = screen.right() - 24.;
        let playing = !self.paused;
        if icon(
            ui,
            button(left),
            if playing { icons::PAUSE } else { icons::PLAY },
            if playing { "暂停" } else { "播放" },
            18.,
        ) {
            self.toggle();
        }
        let pos = self.scrub.unwrap_or_else(|| self.elapsed());
        let time = format!("{} / {}", theme::clock(pos), theme::clock(self.duration));
        p.text(
            pos2(left + 23., y),
            Align2::LEFT_CENTER,
            time,
            FontId::proportional(12.),
            WHITE,
        );
        let mut cursor = right - 34.;
        let full = self.fullscreen();
        if icon(
            ui,
            button(right),
            if full {
                icons::ARROWS_IN_SIMPLE
            } else {
                icons::ARROWS_OUT_SIMPLE
            },
            if full { "退出全屏" } else { "全屏" },
            19.,
        ) {
            self.toggle_fullscreen(ui.ctx());
        }
        if icon(ui, button(cursor), icons::GEAR, "播放设置", 18.) {
            self.controls.menu = self.controls.menu.is_none().then_some(Menu::Settings);
            self.controls.menu_start = Some(ui.input(|i| i.time));
        }
        if let Some(sound) = &self.audio {
            let volume = sound.volume();
            cursor -= 34.;
            if screen.width() >= 440. {
                let range = Rect::from_center_size(pos2(cursor - 24., y), vec2(72., 20.));
                if let Some(value) = slider(ui, range, volume, "volume", WHITE) {
                    if let Some(sound) = &mut self.audio {
                        sound.set_volume(value);
                    }
                }
                cursor -= 82.;
            }
            if icon(
                ui,
                button(cursor),
                if volume == 0. {
                    icons::SPEAKER_SLASH
                } else {
                    icons::SPEAKER_HIGH
                },
                if volume == 0. {
                    "取消静音"
                } else {
                    "静音"
                },
                18.,
            ) {
                self.mute();
            }
        }
        let rail = Rect::from_min_max(
            pos2(screen.left() + 14., bottom - 17.),
            pos2(screen.right() - 14., bottom - 1.),
        );
        let color = WHITE;
        if let Some(value) = slider(ui, rail, pos as f32 / self.duration as f32, "seek", color) {
            self.scrub = Some((value * self.duration.saturating_sub(1) as f32) as u64);
        }
        if ui.input(|i| i.pointer.primary_released()) {
            if let Some(ms) = self.scrub.take() {
                self.begin(ms, self.paused);
            }
        }
        if self.rx.is_some() || !self.status.is_empty() {
            let line = Rect::from_min_size(
                pos2(screen.left() + 18., bottom - 75.),
                vec2(screen.width() - 36., 24.),
            );
            let message = if self.rx.is_some() {
                "正在处理…"
            } else {
                &self.status
            };
            theme::label_at(ui, line, message, 11., WHITE, Align2::LEFT_CENTER);
            ui.interact(line, ui.id().with("status"), Sense::hover())
                .on_hover_text(message);
        }
        self.settings(ui, screen)
    }

    fn settings(&mut self, ui: &mut Ui, screen: Rect) -> Option<Action> {
        let menu = self.controls.menu?;
        let width = 154.;
        let rows = match menu {
            Menu::Settings => {
                3 + usize::from(!self.detail.qualities.is_empty())
                    + usize::from(self.cached.is_some())
            }
            Menu::Speed => SPEED.len() + 1,
            Menu::Quality => self.detail.qualities.len() + 1,
        };
        let row_height = 28.;
        let height = (rows as f32 * row_height + 8.).min(screen.height() - 64.);
        let area = Rect::from_min_size(
            screen.max - vec2(width + 12., height + 49.),
            vec2(width, height),
        );
        let t = self.controls.menu_start.map_or(1., |start| {
            ((ui.input(|i| i.time) - start) as f32 / 0.2).clamp(0., 1.)
        });
        if t < 1. {
            ui.ctx().request_repaint();
        }
        let area = area.translate(vec2(0., 10. * (1. - t)));
        let mut popup = theme::region(ui, area, "settings-menu");
        popup.multiply_opacity(0.5 + t * 0.5);
        popup
            .painter()
            .rect_filled(area, 8., Color32::from_white_alpha(230));
        let mut list = theme::region(&mut popup, area.shrink(4.), "settings");
        list.spacing_mut().item_spacing.y = 0.;
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt(menu as u8)
            .show(&mut list, |ui| {
                let mut row = |label: &str, active| {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), row_height));
                    let response = theme::hit(ui, rect, "");
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3., Color32::from_black_alpha(18));
                    }
                    if active {
                        let center = rect.left_center() + vec2(12., 0.);
                        ui.painter().circle_filled(center, 8., WHITE);
                        ui.painter().circle_filled(center, 3., Color32::BLACK);
                    }
                    theme::label_at(
                        ui,
                        rect.shrink2(vec2(23., 0.)),
                        label,
                        12.,
                        MENU_INK,
                        Align2::LEFT_CENTER,
                    );
                    response.clicked()
                };
                match menu {
                    Menu::Settings => {
                        if row(&format!("播放速度     {}×", self.controls.speed()), false) {
                            self.controls.menu = Some(Menu::Speed);
                        }
                        if !self.detail.qualities.is_empty()
                            && row(&format!("画质     {}P", self.quality), false)
                        {
                            self.controls.menu = Some(Menu::Quality);
                        }
                        if row("循环播放", self.controls.repeat) {
                            self.controls.repeat = !self.controls.repeat;
                        }
                        if self.cached.is_some() {
                            let busy = self.rx.is_some();
                            let ready = self
                                .cached
                                .as_ref()
                                .and_then(stream::Media::complete_path)
                                .is_some();
                            let label = if busy {
                                "取消任务"
                            } else if ready {
                                "保存 MP4"
                            } else {
                                "正在缓存…"
                            };
                            if row(label, false) && (busy || ready) {
                                action = Some(if busy { Action::Cancel } else { Action::Save });
                            }
                        }
                        if row("停止播放", false) {
                            action = Some(Action::Stop);
                        }
                    }
                    Menu::Speed => {
                        if row("〈  播放速度", false) {
                            self.controls.menu = Some(Menu::Settings);
                        }
                        for speed in SPEED {
                            let selected = self.controls.speed() == speed;
                            if row(&format!("{speed}×"), selected) {
                                self.controls.menu = None;
                                if !selected {
                                    let ms = self.elapsed();
                                    self.controls.rate = Some(speed);
                                    self.begin(ms, self.paused);
                                }
                            }
                        }
                    }
                    Menu::Quality => {
                        if row("〈  画质", false) {
                            self.controls.menu = Some(Menu::Settings);
                        }
                        for &quality in self.detail.qualities.iter().rev() {
                            if row(&format!("{quality}P"), quality == self.quality)
                                && quality != self.quality
                            {
                                action = Some(Action::Quality(quality));
                            }
                        }
                    }
                }
            });
        if action.is_some() {
            self.controls.menu = None;
        }
        action
    }
}

fn option(ui: &mut Ui, rect: Rect, caption: &str) -> bool {
    let r = theme::hit(ui, rect, "");
    if r.hovered() {
        ui.painter()
            .rect_filled(rect, 2., Color32::from_white_alpha(45));
    }
    theme::label_at(ui, rect, caption, 12., WHITE, Align2::CENTER_CENTER);
    r.clicked()
}

fn icon(ui: &mut Ui, rect: Rect, glyph: &str, title: &str, size: f32) -> bool {
    let r = theme::hit(ui, rect, title);
    if r.hovered() {
        ui.painter()
            .rect_filled(rect, 2., Color32::from_white_alpha(48));
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(size),
        WHITE,
    );
    r.clicked()
}

fn slider(ui: &mut Ui, rect: Rect, value: f32, id: &str, color: Color32) -> Option<f32> {
    let r = ui
        .interact(rect, ui.id().with(id), Sense::click_and_drag())
        .on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
    let y = rect.center().y;
    let x = rect.left() + rect.width() * value.clamp(0., 1.);
    ui.painter().hline(
        rect.x_range(),
        y,
        Stroke::new(4_f32, Color32::from_white_alpha(85)),
    );
    ui.painter()
        .hline(rect.left()..=x, y, Stroke::new(4_f32, color));
    ui.painter().circle_filled(
        pos2(x, y),
        if r.hovered() || r.dragged() { 6. } else { 4. },
        WHITE,
    );
    r.interact_pointer_pos()
        .map(|p| ((p.x - rect.left()) / rect.width()).clamp(0., 1.))
}

fn shade(ui: &Ui, rect: Rect, top: bool) {
    let mut mesh = egui::Mesh::default();
    let colors = if top { [64, 0] } else { [0, 208] };
    for (at, alpha) in [
        (rect.left_top(), colors[0]),
        (rect.right_top(), colors[0]),
        (rect.right_bottom(), colors[1]),
        (rect.left_bottom(), colors[1]),
    ] {
        mesh.colored_vertex(at, Color32::from_black_alpha(alpha));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}
