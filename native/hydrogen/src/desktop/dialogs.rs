use super::*;
use egui::{vec2, Align2, Color32, FontId, Rect, Stroke, Ui, Vec2};
use theme::*;

pub(super) fn halftone(ui: &Ui, rect: Rect, gray: u8, tile: f32) {
    if !rect.is_positive() {
        return;
    }
    ui.painter().rect_filled(rect, 0., Color32::from_gray(gray));
    let texture = egui::Image::new(egui::include_image!(
        "../../../../src/assets/img/halftone.png"
    ))
    .maintain_aspect_ratio(false);
    for row in 0..(rect.height() / tile).ceil() as usize {
        for col in 0..(rect.width() / tile).ceil() as usize {
            let origin = rect.min + vec2(col as f32, row as f32) * tile;
            let dst = Rect::from_min_size(origin, Vec2::splat(tile)).intersect(rect);
            let uv = Rect::from_min_size(egui::Pos2::ZERO, dst.size() / tile);
            texture.clone().uv(uv).paint_at(ui, dst);
        }
    }
}

pub(super) fn dots(ui: &Ui, rect: Rect, side: f32, color: Color32) {
    for point in [rect.min, rect.max, rect.left_bottom(), rect.right_top()] {
        ui.painter()
            .rect_filled(Rect::from_center_size(point, Vec2::splat(side)), 0., color);
    }
}

pub(super) fn button(ui: &mut Ui, rect: Rect, label: &str, size: f32) -> bool {
    let r = hit(ui, rect, "");
    let t = ui.ctx().animate_bool_with_time_and_easing(
        r.id.with("invert"),
        r.hovered() || r.has_focus(),
        0.2,
        motion::css,
    );
    ui.painter().rect_stroke(
        rect,
        0.,
        Stroke::new(0.5_f32, Color32::from_white_alpha(210)),
        egui::StrokeKind::Inside,
    );
    if t > 0. {
        ui.painter()
            .rect_filled(rect, 0., Color32::from_white_alpha((230. * t) as u8));
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        Color32::from_gray((240. * (1. - t)) as u8),
    );
    r.clicked()
}

pub(super) fn modal(
    ctx: &Context,
    name: &'static str,
    size: Vec2,
    age: f32,
    leaving: Option<f32>,
    draw: impl FnOnce(&mut Ui, Rect),
) -> bool {
    let playlist = name == "playlist-picker";
    let duration = if playlist { 0.6 } else { 0.4 };
    let delay = if playlist { 0.3 } else { 0.15 };
    let progress = if ctx.style().animation_time <= 0. {
        1.
    } else {
        leaving
            .map_or((age - delay) / duration, |t| 1. - t / duration)
            .clamp(0., 1.)
    };
    if progress < 1. || leaving.is_some() {
        ctx.request_repaint();
    }
    let id = egui::Id::new(name);
    let response = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .default_size(size)
                .fade_in(false),
        )
        .backdrop_color(Color32::from_black_alpha(if name == "update" {
            38
        } else {
            26
        }))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            let (_, full) = ui.allocate_space(size);
            let shown = Rect::from_center_size(
                full.center(),
                size * vec2(motion::css(progress * 2.), motion::css(progress * 2. - 1.)),
            );
            if playlist {
                ui.painter().rect_filled(shown, 0., Color32::from_gray(15));
            } else {
                halftone(ui, shown, 14, size.x * 0.4);
            }
            let blink = if age >= 0.4 {
                1.
            } else {
                let step = age * 25.;
                if step > 8. {
                    (step - 9.).max(0.)
                } else {
                    1. - (step % 2. - 1.).abs()
                }
            };
            dots(ui, shown, 9., Color32::from_gray(247).gamma_multiply(blink));
            if !shown.is_positive() {
                return;
            }
            let mut body = region(ui, full, "dialog-body");
            body.shrink_clip_rect(shown);
            if leaving.is_some() {
                body.disable();
                body.set_opacity(1.);
            }
            body.visuals_mut().override_text_color = Some(Color32::WHITE);
            draw(&mut body, full);
        });
    response.should_close()
}

pub(super) struct Confirmation {
    message: String,
    start: f64,
    close: Option<(f64, bool)>,
    action: Box<dyn FnOnce(&mut App)>,
}

impl Confirmation {
    pub fn new(ctx: &Context, message: String, action: impl FnOnce(&mut App) + 'static) -> Self {
        Self {
            message,
            start: ctx.input(|i| i.time),
            close: None,
            action: Box::new(action),
        }
    }

    fn show(&mut self, ctx: &Context, now: f64) -> Option<bool> {
        let mut answer = None;
        let leaving = self.close.map(|(start, _)| (now - start) as f32);
        if leaving.is_some_and(|t| t >= 0.4 || ctx.style().animation_time <= 0.) {
            return self.close.map(|(_, accept)| accept);
        }
        let cancel = modal(
            ctx,
            "confirm",
            vec2(300., 150.),
            (now - self.start) as f32,
            leaving,
            |ui, rect| {
                let inner = rect.shrink2(vec2(20., 15.));
                let (title, text) = self
                    .message
                    .split_once('？')
                    .filter(|(_, text)| !text.is_empty())
                    .unwrap_or(("请确认", &self.message));
                ui.painter().text(
                    inner.center_top(),
                    Align2::CENTER_TOP,
                    crate::nfc(title),
                    FontId::proportional(16.),
                    Color32::WHITE,
                );
                let area = Rect::from_min_max(inner.min + vec2(0., 25.), inner.max - vec2(0., 32.));
                let mut job = label_job(text, 14., Color32::from_white_alpha(230), area.width());
                job.wrap.max_rows = 3;
                job.wrap.break_anywhere = true;
                let text = ui.painter().layout_job(job);
                ui.painter()
                    .with_clip_rect(area.intersect(ui.clip_rect()))
                    .galley(area.center() - text.size() * 0.5, text, Color32::WHITE);
                for (yes, label) in [(false, "取消"), (true, "确认")] {
                    let center = inner.center_bottom() + vec2(if yes { 47.5 } else { -47.5 }, -14.);
                    if button(
                        ui,
                        Rect::from_center_size(center, vec2(75., 28.)),
                        label,
                        14.,
                    ) {
                        answer = Some(yes);
                    }
                }
            },
        );
        if let Some(value) = answer.or(cancel.then_some(false)) {
            self.close.get_or_insert((now, value));
            ctx.request_repaint();
        }
        None
    }
}

#[derive(Default)]
pub(super) struct PlaylistDialog {
    started: Option<f64>,
    creating: bool,
    private: bool,
    name: String,
    pending: bool,
}
impl PlaylistDialog {
    pub fn open(&self) -> bool {
        self.started.is_some()
    }

    fn form(&mut self, ui: &mut Ui, only: bool) -> Option<PlaylistAction> {
        let t = if only {
            1.
        } else {
            ui.ctx().animate_bool_with_time_and_easing(
                ui.id().with("new-list"),
                self.creating,
                0.2,
                motion::css,
            )
        };
        if t <= 0. {
            return None;
        }
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 160. * t));
        let mut ui = region(ui, row, "create");
        let bounds = row.shrink2(vec2(22., 10.));
        let rect = Rect::from_min_size(bounds.min, vec2(bounds.width(), 32.));
        ui.painter().rect_stroke(
            rect,
            0.,
            Stroke::new(0.5_f32, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        let input = ui.place(
            rect.shrink2(vec2(8., 2.)),
            egui::TextEdit::singleline(&mut self.name)
                .frame(false)
                .text_color(Color32::WHITE)
                .font(FontId::proportional(16.))
                .hint_text(
                    egui::RichText::new("请输入新歌单标题")
                        .size(12.)
                        .color(Color32::GRAY),
                ),
        );
        let check = Rect::from_min_size(rect.left_bottom() + vec2(0., 5.), vec2(110., 20.));
        let square = Rect::from_center_size(check.left_center() + vec2(5., 0.), Vec2::splat(10.));
        if hit(&mut ui, check, "").clicked() {
            self.private = !self.private;
        }
        ui.painter().rect_stroke(
            square,
            0.,
            Stroke::new(0.5_f32, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        if self.private {
            ui.painter().rect_filled(square, 0., Color32::WHITE);
            ui.painter().text(
                square.center(),
                Align2::CENTER_CENTER,
                egui_phosphor::regular::CHECK,
                FontId::proportional(10.),
                INK,
            );
        }
        ui.painter().text(
            check.left_center() + vec2(15., 0.),
            Align2::LEFT_CENTER,
            "设置为隐私歌单",
            FontId::proportional(12.),
            Color32::WHITE,
        );
        let submit = Rect::from_min_size(bounds.min + vec2(0., 77.), vec2(bounds.width(), 25.));
        if button(&mut ui, submit, "完成", 11.)
            || input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            return Some(PlaylistAction::Create);
        }
        if button(&mut ui, submit.translate(vec2(0., 35.)), "取消", 11.) {
            if only {
                return Some(PlaylistAction::Close);
            }
            self.creating = false;
        }
        None
    }
}

enum PlaylistAction {
    Create,
    Add(u64),
    Close,
}

fn playlist_row(ui: &mut Ui, card: Option<&Card>, active: bool) -> bool {
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 65.));
    if !ui.is_rect_visible(row) {
        return false;
    }
    let r = hit(ui, row, "");
    let t = ui.ctx().animate_bool_with_time_and_easing(
        r.id.with("hover"),
        active || r.hovered(),
        0.2,
        motion::css,
    );
    ui.painter()
        .rect_filled(row, 0., Color32::from_gray(53).gamma_multiply(0.7 * t));
    let image = Rect::from_min_size(row.min + vec2(22., 10.), Vec2::splat(45.));
    let label = if let Some(item) = card {
        art(ui, image, &item.image, "");
        &item.title
    } else {
        ui.painter().text(
            image.center(),
            Align2::CENTER_CENTER,
            "+",
            FontId::proportional(25.),
            Color32::WHITE,
        );
        "创建新歌单并添加"
    };
    ui.painter().rect_stroke(
        image,
        0.,
        Stroke::new(0.5_f32, Color32::from_gray(69)),
        egui::StrokeKind::Inside,
    );
    label_at(
        ui,
        Rect::from_min_max(image.right_top() + vec2(15., 0.), row.max - vec2(22., 10.)),
        label,
        14.,
        Color32::WHITE,
        Align2::LEFT_CENTER,
    );
    r.clicked()
}

impl App {
    pub(super) fn show_dialogs(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if let Some(dialog) = &mut self.confirm {
            if let Some(accept) = dialog.show(ctx, now) {
                if let Some(dialog) = self.confirm.take().filter(|_| accept) {
                    (dialog.action)(self);
                }
            }
        } else if self.to_playlist.is_some() || self.playlist_dialog.open() {
            self.show_playlists(ctx, now);
        } else if self.update.is_some() {
            self.update_dialog(ctx, now);
        }
        if let Some((msg, start)) = &self.notice {
            let age = (now - start) as f32;
            if age >= 2.2 {
                self.notice = None;
                return;
            }
            if age < 0.18 || age >= 2. {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f32(2. - age));
            }
            let enter = motion::ease(age / 0.18, [0.3, 0.79, 0.55, 0.99]);
            let exit = ((age - 2.) / 0.2).max(0.);
            let opacity = if exit < 0.4 {
                let step = (exit * 10.).fract();
                let t = ((step - 0.8) * 5.).max(0.);
                if ((exit * 10.) as u32).is_multiple_of(2) {
                    1. - t
                } else {
                    t
                }
            } else {
                1. - motion::css((exit - 0.4) / 0.6)
            };
            let scale = 0.9 + 0.1 * (enter - motion::css(exit));
            let center = ctx.content_rect().center_bottom() - vec2(0., 133.);
            let rect = Rect::from_center_size(center, vec2(300. * enter, 26.) * scale);
            egui::Area::new("notice".into())
                .order(egui::Order::Tooltip)
                .fixed_pos(rect.min)
                .movable(false)
                .fade_in(false)
                .interactable(false)
                .default_size(rect.size())
                .show(ctx, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_clip_rect(rect);
                    ui.multiply_opacity(opacity);
                    halftone(ui, rect, 23, 120.);
                    dots(ui, rect.shrink(5.5), 3., Color32::WHITE);
                    label_at(
                        ui,
                        Rect::from_center_size(center, vec2(240., 26.) * scale),
                        msg,
                        13. * scale,
                        Color32::WHITE,
                        Align2::CENTER_CENTER,
                    );
                });
        }
    }

    pub(super) fn create_playlist_dialog(&mut self) {
        if !self.logged_in() {
            return;
        }
        self.to_playlist = None;
        self.playlist_dialog = PlaylistDialog {
            started: Some(self.ctx.input(|i| i.time)),
            creating: true,
            ..Default::default()
        };
    }

    fn show_playlists(&mut self, ctx: &Context, now: f64) {
        let only = self.to_playlist.is_none();
        let state = &mut self.playlist_dialog;
        let age = (now - *state.started.get_or_insert(now)) as f32;
        let mut action = None;
        let size = vec2(300., if only { 240. } else { 500. });
        let close = modal(ctx, "playlist-picker", size, age, None, |ui, rect| {
            if state.pending {
                ui.disable();
            }
            ui.painter().text(
                rect.min + vec2(20., 10.),
                Align2::LEFT_TOP,
                "ADD",
                display(55.),
                Color32::from_gray(37),
            );
            ui.painter().text(
                rect.center_top() + vec2(0., 22.),
                Align2::CENTER_CENTER,
                if only {
                    "添加歌单"
                } else {
                    "添加到我的歌单"
                },
                FontId::proportional(16.),
                Color32::WHITE,
            );
            let mut body = region(
                ui,
                Rect::from_min_max(rect.min + vec2(0., 44.), rect.max),
                "lists",
            );
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut body, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    if !only && playlist_row(ui, None, state.creating) {
                        state.creating = !state.creating;
                    }
                    action = state.form(ui, only);
                    if !only {
                        for item in &self.playlist_choices {
                            if playlist_row(ui, Some(item), false) {
                                action = Some(PlaylistAction::Add(item.id));
                            }
                        }
                    }
                });
        });
        if state.pending {
            return;
        }
        match action.or(close.then_some(PlaylistAction::Close)) {
            Some(PlaylistAction::Close) => self.close_playlists(),
            Some(PlaylistAction::Create) => {
                if state.name.trim().is_empty() {
                    self.notify("请输入新歌单标题");
                    return;
                }
                state.pending = true;
                let args =
                    json!({"name":state.name.trim(),"privacy":if state.private {10} else {0}});
                self.call("/playlist/create", args, |app, result| {
                    app.playlist_dialog.pending = false;
                    let pid = match result {
                        Ok(v) => crate::number(&v["id"]).max(crate::number(&v["playlist"]["id"])),
                        Err(e) => return app.notify(e),
                    };
                    if pid == 0 {
                        return app.notify("创建歌单错误");
                    }
                    if app.to_playlist.is_some() {
                        app.playlist_choices.insert(
                            0,
                            Card::new(Kind::Playlist, pid, app.playlist_dialog.name.trim()),
                        );
                        app.playlist_dialog.creating = false;
                        app.playlist_dialog.name.clear();
                        app.add_to_playlist(pid);
                    } else {
                        app.close_playlists();
                        app.load_shelf(0);
                        app.notify("添加成功");
                    }
                });
            }
            Some(PlaylistAction::Add(pid)) => self.add_to_playlist(pid),
            None => (),
        }
    }

    fn add_to_playlist(&mut self, pid: u64) {
        let Some(track) = &self.to_playlist else {
            return;
        };
        self.playlist_dialog.pending = true;
        self.call(
            "/playlist/tracks",
            json!({"op":"add", "pid":pid,"tracks":track.id}),
            |app, result| {
                app.playlist_dialog.pending = false;
                if let Err(e) = result {
                    app.notify(e);
                    return;
                }
                app.close_playlists();
                if app.shelf.tab == 0 {
                    app.load_shelf(0);
                }
                app.notify("已加入歌单");
            },
        );
    }

    fn close_playlists(&mut self) {
        self.to_playlist = None;
        self.playlist_dialog = Default::default();
    }
}
