use super::*;
use egui::{vec2, Align2, FontId, Frame, Modal, Pos2, ScrollArea, Sense, Stroke, StrokeKind, Vec2};
use theme::{digits, hit, label_at, region};

const PANEL: Color32 = Color32::from_rgb(44, 50, 51);
const FIELD: Color32 = Color32::from_rgb(20, 23, 23);
const BAR: Color32 = Color32::from_rgb(11, 13, 13);
const WHITE: Color32 = Color32::from_gray(233);
const FAINT: Color32 = Color32::from_gray(176);

pub(super) struct SegmentChange {
    at: f64,
    index: usize,
    removed: Option<Segment>,
}

fn elapsed(ui: &Ui, start: Option<f64>, duration: f32) -> f32 {
    let Some(start) = start else { return 1. };
    let age = ui.input(|i| i.time - start) as f32 / duration;
    if age < 1. {
        ui.ctx().request_repaint();
    }
    motion::ease(age, [0.25, 0.1, 0.25, 1.])
}

fn video_title(ui: &Ui, rect: Rect, title: &str) {
    let mut job = theme::label_job(title, 12., WHITE, rect.width());
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    let text = p.layout_job(job);
    let at = Align2::LEFT_CENTER
        .align_size_within_rect(text.size(), rect)
        .min;
    p.galley(at, text, WHITE);
}

pub(super) enum Command {
    None,
    Close,
    Remove,
    Save,
}

fn area(at: Pos2, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(at + vec2(x, y), vec2(w, h))
}

fn button(ui: &mut Ui, rect: Rect, label: &str, size: f32, base: Color32) -> bool {
    let r = hit(ui, rect, "");
    let hover = ui
        .ctx()
        .animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.2);
    let fill = if r.is_pointer_button_down_on() {
        Color32::from_rgb(15, 18, 18)
    } else {
        let lighten = (hover * 10.) as u8;
        Color32::from_rgb(base.r() + lighten, base.g() + lighten, base.b() + lighten)
    };
    ui.painter().rect_filled(rect, 0., fill);
    if r.has_focus() {
        theme::corners(ui, rect.shrink(2.), 5., Stroke::new(1_f32, PINK));
    }
    label_at(ui, rect, label, size, WHITE, Align2::CENTER_CENTER);
    r.clicked()
}

fn options<'a>(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    values: impl Iterator<Item = (u64, &'a str)>,
    selected: u64,
) -> Option<u64> {
    let mut choice = None;
    let mut row = region(ui, rect, id);
    row.spacing_mut().item_spacing.x = 10.;
    row.spacing_mut().scroll.bar_width = 4.;
    ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(&mut row, |ui| {
            ui.horizontal(|ui| {
                for (key, title) in values {
                    let (r, response) = ui.allocate_exact_size(vec2(70., 30.), Sense::click());
                    let response = response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(title);
                    if selected == key || response.hovered() {
                        ui.painter().rect_filled(
                            r,
                            0.,
                            Color32::from_white_alpha(if selected == key { 26 } else { 13 }),
                        );
                    }
                    ui.painter().rect_stroke(
                        r,
                        0.,
                        Stroke::new(1_f32, Color32::from_white_alpha(31)),
                        StrokeKind::Inside,
                    );
                    label_at(
                        ui,
                        r.shrink(4.),
                        title,
                        10.,
                        if selected == key { WHITE } else { FAINT },
                        Align2::CENTER_CENTER,
                    );
                    if response.clicked() {
                        choice = Some(key);
                    }
                }
            });
        });
    choice
}

impl Editor {
    pub(super) fn show(&mut self, ctx: &Context, app: &mut App) -> Command {
        let id = egui::Id::new("background-video");
        // 主面板居中，片段列独立悬在右边，不因新增片段导致整张面板左右移动。
        let size = vec2(620., 570.);
        let layout = Modal::default_area(id)
            .anchor(Align2::CENTER_CENTER, vec2(85., 0.))
            .default_size(size);
        let now = ctx.input(|i| i.time);
        self.opened.get_or_insert(now);
        let modal = Modal::new(id)
            .area(layout)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                ui.set_min_size(size);
                let at = ui.min_rect().min;
                let alpha = if self.closing.is_some() {
                    1. - elapsed(ui, self.closing, 0.1)
                } else {
                    elapsed(ui, self.opened, 0.1)
                };
                let mut command = Command::None;
                let clip = ui.clip_rect();
                motion::zoom(
                    ui,
                    area(at, 0., 0., 450., 570.),
                    0.95 + 0.05 * alpha,
                    alpha,
                    clip,
                    |ui| {
                        command = self.content(ui, at, app);
                    },
                );
                command
            });
        if let Some(dialog) = self.dialog {
            return self.dialog_view(ctx, app, dialog);
        }
        if self.closing.is_some() || modal.should_close() {
            Command::Close
        } else {
            modal.inner
        }
    }

    fn content(&mut self, ui: &mut Ui, at: Pos2, app: &mut App) -> Command {
        let p = ui.painter().clone();
        p.rect_filled(area(at, 0., 0., 450., 570.), 0., PANEL);
        p.rect_filled(area(at, 0., 0., 450., 56.), 0., BAR);
        p.text(
            at + vec2(15., 18.),
            Align2::LEFT_CENTER,
            "添加视频",
            FontId::proportional(18.),
            WHITE,
        );
        let prefix = p.text(
            at + vec2(15., 38.),
            Align2::LEFT_CENTER,
            "ADD VIDEO FOR",
            digits(16.),
            WHITE,
        );
        let title =
            Rect::from_min_max(prefix.right_center() + vec2(6., -11.), at + vec2(391., 49.));
        p.with_clip_rect(title).text(
            title.left_center(),
            Align2::LEFT_CENTER,
            crate::nfc(&self.title),
            digits(16.),
            PINK,
        );
        let close = hit(ui, area(at, 410., 15., 25., 25.), "关闭");
        let hover = ui
            .ctx()
            .animate_bool_with_time(close.id, close.hovered(), 0.2);
        p.text(
            close.rect.center(),
            Align2::CENTER_CENTER,
            egui_phosphor::regular::X,
            FontId::proportional(23.),
            Color32::from_white_alpha(if close.is_pointer_button_down_on() {
                153
            } else {
                (255. - 51. * hover) as u8
            }),
        );
        if close.clicked() {
            return Command::Close;
        }
        let linked = app.profile.videos.songs.contains_key(&self.id);
        let mut body = region(ui, area(at, 0., 56., 450., 514.), "video-body");
        if self.progress.is_some() || self.dialog.is_some() {
            body.disable();
        }
        self.sources(&mut body, at, app, linked);
        if self.video > 0 {
            let bounds = area(at, 15., 404., 420., 157.);
            let mut axes = region(&mut body, bounds, "time-controls");
            if self.pending.is_some() {
                axes.disable();
            }
            let amount = elapsed(&axes, self.quality_entered, 0.2);
            motion::zoom(
                &mut axes,
                bounds,
                0.9 + 0.1 * amount,
                amount,
                bounds,
                |body| {
                    let before = self.draft;
                    self.timeline.show(
                        body,
                        area(at, 15., 407., 420., 96.),
                        &mut self.draft,
                        self.duration,
                        self.video,
                    );
                    if before != self.draft {
                        self.dirty = true;
                        self.error.clear();
                    }
                    let editing = self.editing.is_some();
                    let add = area(at, 15., 525., if editing { 314. } else { 420. }, 32.);
                    if button(
                        body,
                        add,
                        if editing {
                            "更新该时间段"
                        } else {
                            "添加该时间段"
                        },
                        12.,
                        FIELD,
                    ) {
                        match self.apply() {
                            Ok(()) => {
                                self.segment_change =
                                    self.editing
                                        .filter(|_| !editing)
                                        .map(|index| SegmentChange {
                                            index,
                                            at: body.input(|i| i.time),
                                            removed: None,
                                        });
                                self.load_draft(None);
                                app.notify("添加时间段成功");
                            }
                            Err(error) => self.error = error,
                        }
                    }
                    p.rect_stroke(
                        add,
                        0.,
                        Stroke::new(1_f32, Color32::from_white_alpha(26)),
                        StrokeKind::Inside,
                    );
                    if editing
                        && button(body, area(at, 339., 525., 96., 32.), "取消编辑", 12., FIELD)
                    {
                        self.load_draft(None);
                    }
                },
            );
        }
        if !self.error.is_empty() && self.dialog != Some(Dialog::Login) {
            let r = area(at, 15., 502., 420., 21.);
            label_at(ui, r, &self.error, 11., PINK, Align2::LEFT_CENTER);
            ui.interact(r, ui.id().with("video-error"), Sense::hover())
                .on_hover_text(&self.error);
        }
        if self.video > 0 && self.segment_list(ui, at + vec2(460., 0.)) && self.dialog.is_none() {
            if self.progress.take().is_some() {
                self.pending = None;
                self.error = "已取消缓存".into();
            } else if self.pending.is_none() {
                match self.prepare() {
                    Err(message) => self.error = message,
                    Ok(()) if linked => self.dialog = Some(Dialog::Replace),
                    Ok(()) => return Command::Save,
                }
            }
        }
        Command::None
    }

    fn sources(&mut self, ui: &mut Ui, at: Pos2, app: &mut App, linked: bool) {
        let p = ui.painter().clone();
        let account = app.background.account.as_ref();
        p.rect_filled(area(at, 15., 66., 336., 80.), 0., FIELD);
        p.rect_filled(area(at, 15., 66., 336., 12.), 0., BAR);
        p.text(
            at + vec2(19., 72.),
            Align2::LEFT_CENTER,
            "BILIBILI ACCOUNT",
            digits(9.),
            WHITE,
        );
        if let Some(user) = account {
            if !user.avatar.is_empty() {
                egui::Image::new(user.avatar.as_str()).paint_at(ui, area(at, 29., 89., 45., 45.));
            }
            label_at(
                ui,
                area(at, 86., 92., 242., 19.),
                &user.name,
                12.,
                WHITE,
                Align2::LEFT_CENTER,
            );
            label_at(
                ui,
                area(at, 86., 111., 140., 18.),
                if user.vip {
                    "大会员：已激活"
                } else {
                    "大会员：未激活"
                },
                11.,
                WHITE,
                Align2::LEFT_CENTER,
            );
            p.text(
                at + vec2(321., 133.),
                Align2::RIGHT_CENTER,
                "BILIBILI VIP",
                digits(9.),
                FAINT,
            );
            p.rect_filled(
                area(at, 327., 132., 14., 3.),
                0.,
                if user.vip { PINK } else { FAINT },
            );
        } else {
            p.text(
                at + vec2(183., 110.),
                Align2::CENTER_CENTER,
                "NONE",
                digits(14.),
                WHITE,
            );
        }
        if button(
            ui,
            area(at, 359., 66., 76., 80.),
            if account.is_some() {
                "退出"
            } else {
                "登录"
            },
            14.,
            FIELD,
        ) {
            if account.is_some() {
                app.background.account = None;
                self.pending = None;
                if self.info.is_some() {
                    self.search(&app.handle, None);
                }
            } else {
                self.begin_login(&app.handle);
            }
        }
        let input = area(at, 15., 156., 420., 30.);
        p.rect_filled(input, 0., FIELD);
        let response = ui.put(
            input.shrink2(vec2(10., 2.)),
            egui::TextEdit::singleline(&mut self.query)
                .id_salt("video-link")
                .char_limit(2048)
                .frame(false)
                .text_color(WHITE)
                .hint_text(
                    egui::RichText::new("请输入视频链接或BV号")
                        .font(FontId::proportional(12.))
                        .color(FAINT),
                )
                .font(digits(12.)),
        );
        if response.has_focus() {
            p.hline(input.x_range(), input.bottom(), Stroke::new(1_f32, PINK));
        }
        if response.changed() {
            self.error.clear();
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if button(ui, area(at, 359., 196., 76., 95.), "搜索", 14., FIELD) || enter {
            self.search(&app.handle, app.background.account.as_ref());
        }
        if button(ui, area(at, 359., 301., 76., 95.), "删除", 14., FIELD) {
            self.metadata = None;
            if linked {
                self.pending = None;
                self.dialog = Some(Dialog::Remove);
            } else {
                self.pending = None;
                self.link = Link::default();
                self.query.clear();
                self.info = None;
                self.qualities.clear();
                self.video = 0;
                self.height = 0;
                self.segment_change = None;
                self.video_entered = Some(ui.input(|i| i.time));
                self.load_draft(None);
            }
        }
        let info = area(at, 15., 196., 336., 200.);
        p.rect_filled(info, 0., FIELD);
        p.text(
            at + vec2(30., 217.),
            Align2::LEFT_CENTER,
            "视频信息",
            FontId::proportional(20.),
            WHITE,
        );
        p.text(
            at + vec2(30., 235.),
            Align2::LEFT_CENTER,
            "VIDEO INFO",
            digits(10.),
            FAINT,
        );
        if button(ui, area(at, 151., 208., 90., 28.), "选择 MP4", 12., PANEL) {
            let mut pick = rfd::FileDialog::new()
                .set_title("选择背景视频")
                .add_filter("H.264 视频", &["mp4"]);
            if let Some(dir) = &app.profile.video_dir {
                pick = pick.set_directory(dir);
            }
            if let Some(file) = pick.pick_file() {
                self.choose(file, &app.handle);
            }
        }
        if self.video > 0 {
            let quality = match &self.link.origin {
                Some(o) if self.info.is_some() && self.link.path.as_os_str().is_empty() => self
                    .qualities
                    .iter()
                    .find(|(v, _)| *v == o.quality)
                    .map(|(_, s)| s.split_whitespace().last().unwrap_or(s).to_owned())
                    .unwrap_or_default(),
                _ => format!("{}P", self.height),
            };
            let alpha = elapsed(ui, self.quality_entered, 0.1);
            let right = 331. + 5. * alpha;
            p.text(
                at + vec2(right, 212.),
                Align2::RIGHT_CENTER,
                "QUALITY",
                digits(10.),
                FAINT.gamma_multiply(alpha),
            );
            p.with_clip_rect(area(at, 243., 218., 93., 27.)).text(
                at + vec2(right, 230.),
                Align2::RIGHT_CENTER,
                quality,
                digits(22.),
                WHITE.gamma_multiply(alpha),
            );
        }
        let bounds = area(at, 15., 245., 336., 151.);
        let amount = elapsed(ui, self.video_entered, 0.2);
        let mut details = region(ui, bounds, "video-info");
        if self.pending.is_some() {
            details.disable();
        }
        motion::zoom(
            &mut details,
            bounds,
            0.9 + 0.1 * amount,
            amount,
            bounds,
            |ui| {
                let p = ui.painter().clone();
                let image = area(at, 30., 248., 106., 60.);
                let title = area(at, 146., 250., 190., 29.);
                let byline = area(at, 146., 280., 190., 22.);
                if let Some(video) = &self.info {
                    if !video.image.is_empty() {
                        egui::Image::new(video.image.as_str())
                            .maintain_aspect_ratio(false)
                            .paint_at(ui, image);
                    }
                    video_title(ui, title, &video.title);
                    ui.interact(title, ui.id().with("video-title"), Sense::hover())
                        .on_hover_text(crate::nfc(&video.title));
                    label_at(
                        ui,
                        byline,
                        &format!("UP：{}", video.author),
                        11.,
                        FAINT,
                        Align2::LEFT_CENTER,
                    );
                    let (cid, q) = self
                        .link
                        .origin
                        .as_ref()
                        .map_or((0, 0), |o| (o.cid, o.quality));
                    let part = if video.parts.len() > 1 {
                        options(
                            ui,
                            area(at, 30., 316., 306., 36.),
                            "parts",
                            video.parts.iter().map(|v| (v.cid, v.label.as_str())),
                            cid,
                        )
                    } else {
                        None
                    };
                    let quality = options(
                        ui,
                        area(at, 30., 354., 306., 36.),
                        "quality",
                        self.qualities.iter().map(|(v, s)| (*v, s.as_str())),
                        q,
                    );
                    if let Some(id) = part {
                        self.select_part(&app.handle, app.background.account.as_ref(), id, 0);
                    }
                    if let Some(code) = quality {
                        // 先按账号权限解释不可选项，最终仍以固定接口实际返回的清晰度为准。
                        if code > 32 && app.background.account.is_none() {
                            self.error = "该清晰度需要登录账号".into();
                        } else if code > 80
                            && !app.background.account.as_ref().is_some_and(|a| a.vip)
                        {
                            self.error = "该清晰度需要大会员".into();
                        } else if code != q {
                            self.select_part(
                                &app.handle,
                                app.background.account.as_ref(),
                                cid,
                                code,
                            );
                        }
                    }
                } else if self.video > 0 {
                    let frame = app
                        .background
                        .active
                        .as_ref()
                        .filter(|v| {
                            v.song == self.id
                                && app
                                    .profile
                                    .videos
                                    .songs
                                    .get(&self.id)
                                    .is_some_and(|old| old.path == self.link.path)
                        })
                        .and_then(|v| v.texture.as_ref());
                    if let Some(texture) = frame {
                        egui::Image::new(texture)
                            .maintain_aspect_ratio(false)
                            .paint_at(ui, image);
                    } else {
                        p.rect_filled(image, 0., BAR);
                        p.text(
                            image.center(),
                            Align2::CENTER_CENTER,
                            egui_phosphor::regular::FILM_STRIP,
                            FontId::proportional(30.),
                            FAINT,
                        );
                    }
                    let file = self
                        .link
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    video_title(ui, title, &file);
                    ui.interact(title, ui.id().with("local-video-file"), Sense::hover())
                        .on_hover_text(self.link.path.display().to_string());
                    p.text(
                        byline.left_center(),
                        Align2::LEFT_CENTER,
                        "H.264  /  MP4",
                        digits(12.),
                        FAINT,
                    );
                    for (y, caption, ms) in [
                        (334., "视频时长", self.video),
                        (368., "歌曲时长", self.duration),
                    ] {
                        p.hline(
                            info.shrink(15.).x_range(),
                            at.y + y - 17.,
                            Stroke::new(1_f32, Color32::from_white_alpha(30)),
                        );
                        p.text(
                            at + vec2(30., y),
                            Align2::LEFT_CENTER,
                            caption,
                            FontId::proportional(11.),
                            FAINT,
                        );
                        p.text(
                            at + vec2(336., y),
                            Align2::RIGHT_CENTER,
                            timeline::time(ms),
                            digits(13.),
                            WHITE,
                        );
                    }
                } else if self.pending.is_none() {
                    p.text(
                        info.center(),
                        Align2::CENTER_CENTER,
                        "NONE",
                        digits(14.),
                        WHITE,
                    );
                }
            },
        );
        if self.pending.is_some() && self.progress.is_none() && self.dialog.is_none() {
            p.rect_filled(
                area(at, 15., 245., 336., 151.),
                0.,
                Color32::from_black_alpha(158),
            );
            p.text(
                info.center(),
                Align2::CENTER_CENTER,
                "正在读取视频信息…",
                FontId::proportional(13.),
                WHITE,
            );
        }
    }

    fn segment_list(&mut self, ui: &mut Ui, at: Pos2) -> bool {
        let mut edit = None;
        let mut remove = None;
        let amount = elapsed(ui, self.segment_change.as_ref().map(|c| c.at), 0.2);
        if amount >= 1. {
            self.segment_change = None;
        }
        let change = self.segment_change.as_ref();
        let removed = change.and_then(|c| c.removed);
        let count = self.link.timing.len() + usize::from(removed.is_some());
        if count == 0 {
            return false;
        }
        let height = (count as f32 * 58.).min(432.);
        let busy = self.pending.is_some();
        let mut list = region(ui, area(at, 0., 528. - height, 160., height), "timings");
        if busy || self.dialog.is_some() || change.is_some() {
            list.disable();
            list.set_opacity(1.);
        }
        list.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical()
            .id_salt("segments")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show_rows(&mut list, 58., count, |ui, rows| {
                for i in rows {
                    // 删除项只保留绘制副本，绝不回写草稿或参与最终验证。
                    let mut offset = 0.;
                    let mut index = i;
                    let mut opacity = 1.;
                    let mut part = None;
                    if let Some(c) = change {
                        if i == c.index {
                            opacity = if removed.is_some() {
                                1. - amount
                            } else {
                                amount
                            };
                            part = removed;
                        } else if i < c.index {
                            offset = 58.
                                * if removed.is_some() {
                                    amount
                                } else {
                                    1. - amount
                                };
                        } else if removed.is_some() {
                            index -= 1;
                        }
                    }
                    let part = part.unwrap_or_else(|| self.link.timing[index]);
                    let (_, row) = ui.allocate_space(vec2(160., 58.));
                    let r = area(row.min, 0., offset, 160., 48.);
                    let mut cell = region(ui, r, ("segment", i));
                    cell.multiply_opacity(opacity);
                    let select = hit(&mut cell, area(r.min, 0., 0., 132., 48.), "编辑时间段");
                    cell.painter()
                        .rect_filled(r, 0., if select.hovered() { BAR } else { PANEL });
                    if self.editing == Some(index) {
                        cell.painter()
                            .rect_filled(area(r.min, 0., 0., 2., 48.), 0., PINK);
                    }
                    for (y, k, a, b) in [
                        (16., "M", part.start, part.end),
                        (
                            32.,
                            "V",
                            part.video_timing,
                            part.video_end().unwrap_or_default(),
                        ),
                    ] {
                        cell.painter().text(
                            r.min + vec2(10., y),
                            Align2::LEFT_CENTER,
                            format!("{k}: {} - {}", timeline::time(a), timeline::time(b)),
                            digits(12.),
                            WHITE,
                        );
                    }
                    if select.clicked() {
                        edit = Some(index);
                    }
                    if self.progress.is_none() {
                        let del = hit(&mut cell, area(r.min, 132., 0., 28., 48.), "移除时间段");
                        cell.painter().text(
                            del.rect.center(),
                            Align2::CENTER_CENTER,
                            egui_phosphor::regular::X,
                            FontId::proportional(18.),
                            if del.hovered() { PINK } else { WHITE },
                        );
                        if del.clicked() {
                            remove = Some(index);
                        }
                    }
                }
            });
        if let Some(i) = edit {
            self.load_draft(Some(i));
        }
        if let Some(index) = remove {
            self.segment_change = Some(SegmentChange {
                at: ui.input(|i| i.time),
                index,
                removed: Some(self.link.timing.remove(index)),
            });
            self.load_draft(None);
        }
        if self.link.timing.is_empty() {
            return false;
        }
        let confirm = area(at, 0., 528., 160., 42.);
        let downloading = self.progress.is_some();
        let r = hit(
            ui,
            confirm,
            if downloading {
                "点击取消缓存"
            } else {
                ""
            },
        );
        let hover = ui.ctx().animate_bool_with_time(
            r.id.with("confirm"),
            r.hovered(),
            if r.hovered() { 0.15 } else { 0.1 },
        );
        let p = ui.painter();
        let bg = if r.is_pointer_button_down_on() {
            Color32::from_rgb(61, 68, 70)
        } else if r.hovered() {
            Color32::from_gray(26)
        } else {
            PANEL
        };
        p.rect_filled(confirm, 0., bg);
        let value = self
            .progress
            .as_ref()
            .map_or(0, |v| v.load(Ordering::Relaxed));
        let fill =
            ui.ctx()
                .animate_value_with_time(r.id.with("progress"), value as f32 / 100., 0.2);
        if downloading {
            p.rect_filled(
                area(confirm.min, 0., 0., confirm.width() * fill, 42.),
                0.,
                Color32::from_black_alpha(153),
            );
            label_at(
                ui,
                confirm,
                &format!("缓存中{value}%"),
                12.,
                WHITE,
                Align2::CENTER_CENTER,
            );
        } else {
            label_at(ui, confirm, "添加至歌曲", 12., WHITE, Align2::CENTER_CENTER);
        }
        if hover > 0. {
            let marks = p.with_clip_rect(confirm.intersect(ui.clip_rect()));
            let x = (confirm.width() - 2.) * hover;
            for (x, y) in [(x - 4., 2.), (confirm.width() - x, 36.)] {
                marks.rect_filled(area(confirm.min, x, y, 4., 4.), 0., Color32::WHITE);
            }
        }
        (!busy || downloading) && r.clicked()
    }

    fn dialog_view(&mut self, ctx: &Context, app: &App, dialog: Dialog) -> Command {
        let now = ctx.input(|i| i.time);
        let age = (now - *self.dialog_started.get_or_insert(now)) as f32;
        if dialog != Dialog::Login {
            let deleting = dialog == Dialog::Remove;
            let (header, message) = if deleting {
                (
                    "确认删除",
                    "本歌曲在本地已保存有视频记录，您确定要删除吗？若需要删除本地文件请前往设置。",
                )
            } else {
                (
                    "确认添加",
                    "本歌曲在本地已保存有视频记录，继续添加将覆盖旧数据，您确定吗？",
                )
            };
            let mut answer = None;
            let close = dialogs::modal(
                ctx,
                "video-confirm",
                vec2(300., 150.),
                age,
                None,
                |ui, rect| {
                    let inner = rect.shrink2(vec2(20., 15.));
                    let p = ui.painter();
                    p.text(
                        inner.center_top(),
                        Align2::CENTER_TOP,
                        header,
                        FontId::proportional(16.),
                        WHITE,
                    );
                    let mut job = egui::text::LayoutJob::simple(
                        message.into(),
                        FontId::proportional(14.),
                        WHITE,
                        inner.width(),
                    );
                    job.wrap.break_anywhere = true;
                    let text = p.layout_job(job);
                    p.galley(
                        inner.center() - text.size() * 0.5 - vec2(0., 4.),
                        text,
                        WHITE,
                    );
                    for (yes, label) in [(false, "取消"), (true, "确认")] {
                        let center =
                            inner.center_bottom() + vec2(if yes { 47.5 } else { -47.5 }, -14.);
                        if dialogs::button(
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
            if close || answer.is_some() {
                self.dialog = None;
                self.dialog_started = None;
            }
            return if answer == Some(true) {
                if deleting {
                    Command::Remove
                } else {
                    Command::Save
                }
            } else {
                Command::None
            };
        }
        let modal = Modal::new("video-login".into())
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let size = Vec2::splat(230.);
                ui.set_min_size(size);
                let at = ui.min_rect().min;
                let panel = Rect::from_min_size(at, size);
                ui.painter().rect_filled(
                    Rect::from_center_size(panel.center(), vec2(450., 570.)),
                    0.,
                    Color32::from_black_alpha(38),
                );
                let t = motion::ease(age / 0.15, [0.3, 0.79, 0.55, 0.99]);
                if t < 1. {
                    ui.ctx().request_repaint();
                    let blink = ((t * 100. % 40. - 18.) / 2.).clamp(0., 1.);
                    ui.multiply_opacity(blink);
                }
                let p = ui.painter().clone();
                p.add(
                    egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 16,
                        spread: 4,
                        color: Color32::from_black_alpha(153),
                    }
                    .as_shape(panel, 0),
                );
                p.rect_filled(panel, 0., Color32::from_rgb(16, 16, 18));
                p.rect_filled(area(at, 0., 0., 230., 16.), 0., Color32::BLACK);
                p.text(
                    at + vec2(4., 8.),
                    Align2::LEFT_CENTER,
                    "BILIBILI ACCOUNT LOGIN",
                    digits(10.),
                    WHITE,
                );
                let qr = area(at, 40., 34., 150., 150.);
                if !self.error.is_empty() {
                    if button(ui, qr, "重新获取二维码", 13., FIELD) {
                        self.begin_login(&app.handle);
                    }
                } else if let Some(texture) = &self.qr {
                    egui::Image::new(texture).paint_at(ui, qr);
                } else {
                    p.text(
                        qr.center(),
                        Align2::CENTER_CENTER,
                        "正在获取二维码…",
                        FontId::proportional(12.),
                        WHITE,
                    );
                }
                let tip = if !self.error.is_empty() {
                    &self.error
                } else if self.scanned {
                    "已扫码，请在手机上确认"
                } else {
                    "使用哔哩哔哩手机客户端扫描登录"
                };
                label_at(
                    ui,
                    area(at, 6., 194., 218., 22.),
                    tip,
                    10.,
                    WHITE,
                    Align2::CENTER_CENTER,
                );
            });
        if modal.should_close() {
            self.close_login();
        }
        Command::None
    }
}
