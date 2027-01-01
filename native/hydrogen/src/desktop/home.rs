//! 对应 HomePage.vue：上排三个独立入口，下方为可分别刷新的推荐区。
mod daily_title;

use super::*;
use crate::{
    discovery::{self, Banner},
    number, text, tracks,
};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use theme::*;

const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.];
const LOADING: &str = "正在获取详情…";
const DIALOG_INK: Color32 = Color32::from_rgb(20, 25, 28);

#[derive(Default)]
pub(super) struct Home {
    pub last: Option<Instant>,
    pub latest: Vec<Track>,
    pub pending: [bool; 5],
    // 仅手动刷新显示按钮忙碌态；首次进入和自动轮询不旋转刷新图标。
    manual_refresh: [bool; 3],
    errors: [String; 5],
    sections: [Vec<Card>; 3],
    banners: Vec<Banner>,
    carousel: Carousel,
    daily_pending: bool,
    daily_hover: Option<f64>,
    detail_seq: u64,
    pub banner_detail: Option<BannerDialog>,
}

// 不改带签名或已经指定了尺寸的 URL。大图仍由公共加载器解码，保留 CDN 的 MIME 修正。
pub(super) fn sized_image(url: &str, dimensions: &str) -> String {
    let normalized = url.replacen("http://", "https://", 1);
    if (normalized.starts_with("https://") || normalized.starts_with("http://"))
        && !normalized.contains(['?', '#'])
    {
        format!("{normalized}?param={dimensions}")
    } else {
        normalized
    }
}

impl App {
    pub(super) fn discover(&mut self) {
        // 首次加载或切换账号时获取全部内容。返回首页复用已有数据，三个推荐区每半小时更新。
        let initial = self.home.last.is_none();
        self.home.last = Some(Instant::now());
        for i in 0..if initial { 5 } else { 3 } {
            self.refresh_home(i);
        }
    }

    pub(super) fn refresh_home(&mut self, index: usize) {
        if self.home.pending[index] {
            return;
        }
        self.home.pending[index] = true;
        self.home.errors[index].clear();
        match index {
            4 => self.call("/banner", json!({"type":3}), |app, result| {
                app.home.pending[4] = false;
                match result {
                    Ok(data) => {
                        let banners = discovery::desktop_banners(&data);
                        let slide = app.home.carousel.slide.min(banners.len().saturating_sub(1));
                        app.home.carousel = Carousel {
                            slide,
                            ..Default::default()
                        };
                        app.home.banners = banners;
                    }
                    Err(e) => app.home.errors[4] = e,
                }
            }),
            3 => self.call(
                "/personalized/newsong",
                json!({"limit":10}),
                |app, result| {
                    app.home.pending[3] = false;
                    match result {
                        Ok(data) => app.home.latest = discovery::newest_songs(&data),
                        Err(e) => app.home.errors[3] = e,
                    }
                },
            ),
            _ => {
                let (api, cookie, epoch) = (
                    self.provider.clone(),
                    self.account.cookie.clone(),
                    self.account.epoch,
                );
                let kind = discovery::SECTIONS[index].0;
                self.task(
                    async move { discovery::recommendations(&api, &cookie, kind).await },
                    move |app, result| {
                        if app.account.epoch != epoch {
                            return;
                        }
                        app.home.pending[index] = false;
                        app.home.manual_refresh[index] = false;
                        match result {
                            Ok(cards) => app.home.sections[index] = cards,
                            Err(e) => app.home.errors[index] = e,
                        }
                    },
                );
            }
        }
    }

    pub(super) fn home_view(&mut self, ui: &mut Ui) {
        let u = ui.ctx().content_rect().width() / 100.;
        ScrollArea::vertical()
            .id_salt("home")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                motion::cascade(ui, 0, |ui| {
                    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 16.5 * u));
                    let top = row.top() + 2.8 * u;
                    let hero = Rect::from_min_size(pos2(row.left(), top), vec2(35., 13.7) * u);
                    let latest = Rect::from_min_size(
                        pos2(row.right() - 24.4 * u, top),
                        vec2(24.4, 13.7) * u,
                    );
                    let daily = Rect::from_min_size(
                        pos2((hero.right() + latest.left() - 27. * u) * 0.5, top),
                        vec2(27., 13.6) * u,
                    );
                    self.banner(ui, hero, u);
                    if ui.is_rect_visible(row.expand(20.)) {
                        self.daily(ui, daily, u);
                        self.new_songs(ui, latest, u);
                    }
                });
                ui.add_space(40. - ui.spacing().item_spacing.y);
                motion::cascade(ui, 1, |ui| {
                    for (i, &(kind, en, title)) in discovery::SECTIONS.iter().enumerate() {
                        ui.push_id(i, |ui| {
                            if section(ui, en, title, self.home.manual_refresh[i]) {
                                self.home.manual_refresh[i] = true;
                                self.refresh_home(i);
                            }
                            if !self.home.errors[i].is_empty() {
                                ui.colored_label(ERROR, &self.home.errors[i]);
                            }
                            let items = &self.home.sections[i];
                            if items.is_empty() {
                                if self.home.pending[i] {
                                    loading_grid(ui, kind, u);
                                } else if self.home.errors[i].is_empty() {
                                    ui.weak("暂无推荐");
                                }
                            } else if let Some(card) = cards_grid(ui, items, 5, u) {
                                self.open_card(card);
                            }
                        });
                        ui.add_space(35. - ui.spacing().item_spacing.y);
                    }
                    ui.add_space(140.);
                });
            });
        self.banner_dialog(ui);
    }

    fn banner(&mut self, ui: &mut Ui, rect: Rect, u: f32) {
        let now = ui.input(|i| i.time);
        let count = self.home.banners.len();
        let visible = ui.is_rect_visible(rect.expand(2. * u));
        let animating = ui.ctx().style().animation_time > 0.;
        let carousel = &mut self.home.carousel;
        let paused = self.home.banner_detail.is_some() || self.page != Page::Home;
        if paused || carousel.next == 0. {
            carousel.next = now + 3.;
        }
        if !visible {
            if count > 1 && now >= carousel.next {
                carousel.advance(count, now, animating);
            }
            return;
        }
        let p = ui.painter().clone();
        let label = Rect::from_min_size(rect.min - vec2(0., 1.4 * u), vec2(10.1, 1.1) * u);
        p.rect_filled(label, 0., INK);
        p.text(
            label.left_center() + vec2(0.2 * u, 0.),
            Align2::LEFT_CENTER,
            "BREAKING NEWS",
            geo(0.65 * u),
            Color32::WHITE,
        );
        let timer = pos2(rect.right() + 8. + 0.2 * u, label.center().y);
        p.hline(
            timer.x - 10. * u..=timer.x - u,
            timer.y,
            Stroke::new(0.65_f32, INK),
        );
        let corner_end = rect.max + Vec2::splat(0.9 * u);
        if count == 0 {
            corner(ui, corner_end, rect.min, 4. * u, Stroke::new(1_f32, INK));
            carousel.timer(ui, timer, now, u, animating);
            if self.home.pending[4] {
                loading_block(ui, rect, 0, 0.);
            } else {
                p.rect_filled(rect, 0., HOVER);
                let message = if self.home.errors[4].is_empty() {
                    "暂无轮播，点击刷新"
                } else {
                    "轮播加载失败，点击重试"
                };
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    message,
                    FontId::proportional(14.),
                    MUTED,
                );
                if hit(ui, rect, "刷新轮播").clicked() {
                    self.refresh_home(4);
                }
            }
            return;
        }
        let r = ui
            .interact(rect, ui.id().with("banner"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.contains_pointer() || r.is_pointer_button_down_on() {
            carousel.next = now + 3.;
        }
        let mut position = carousel.position(now, animating);
        if count > 1 {
            if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
                if let Some(pointer) = r.interact_pointer_pos() {
                    let (x, start) = *carousel.grab.get_or_insert((pointer.x, position));
                    if r.dragged_by(egui::PointerButton::Primary) {
                        carousel.drag = ((x - pointer.x) / rect.width()).clamp(-1., 1.);
                        position = start + carousel.drag;
                    }
                }
            } else if let Some((_, start)) = carousel.grab.take() {
                if r.drag_stopped() || carousel.drag != 0. {
                    let delta = carousel.drag;
                    let step = if delta.abs() >= 0.12 {
                        delta.signum()
                    } else {
                        0.
                    };
                    let target = (start.round() + step) as i32;
                    carousel.select(start + delta, target, count, now);
                    position = carousel.position(now, animating);
                }
                carousel.drag = 0.;
            }
            if now >= carousel.next && !paused {
                carousel.advance(count, now, animating);
            }
        }
        if carousel.changed.is_some_and(|t| now - t < 0.8) && animating {
            ui.ctx().request_repaint();
        }
        // 将轮播带视作循环坐标，正常切换、跨尾回绕和反向拖动都只绘制相邻两张。
        soft_shadow(ui, rect, 8, 22, 41);
        let crop = region(ui, rect, "banner-art");
        let index_at = |x: f32| (x.floor() as i32).rem_euclid(count as i32) as usize;
        let fraction = position - position.floor();
        for n in 0..=usize::from(fraction > 0.) {
            let x = (n as f32 - fraction) * rect.width();
            let image = &self.home.banners[index_at(position.floor() + n as f32)].image;
            art(
                &crop,
                rect.translate(vec2(x, 0.)),
                &sized_image(image, "720y280"),
                "",
            );
        }
        let mut x = rect.left();
        let fit = ((rect.width() - 4. * u) / ((2.8 * count as f32 + 2.3) * u)).min(1.);
        for index in 0..count {
            let id = ui.id().with(("selector", index));
            let active = index == carousel.slide;
            let delayed = active && animating && carousel.changed.is_some_and(|at| now - at < 0.05);
            let wide = ui
                .ctx()
                .animate_bool_with_time(id.with("width"), active && !delayed, 0.3);
            let length = (2.2 + 2.3 * wide) * u * fit;
            let bounds = Rect::from_min_size(
                pos2(x, rect.bottom() - 0.4 * u),
                vec2(length + 0.6 * u * fit, 2.4 * u),
            );
            let select = ui
                .interact(bounds, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let strong = ui.ctx().animate_bool_with_time(
                id.with("highlight"),
                (active && !delayed) || select.hovered(),
                0.3,
            );
            let color =
                Color32::from_gray((106. * (1. - strong)) as u8).gamma_multiply(0.5 + 0.5 * strong);
            p.hline(
                x..=x + length,
                bounds.center().y,
                Stroke::new(1. + (0.3 * u - 1.) * strong, color),
            );
            if select.clicked() {
                carousel.select(position, index as i32, count, now);
            }
            x += bounds.width();
        }
        let next = hit(
            ui,
            Rect::from_min_max(corner_end - Vec2::splat(4. * u), corner_end),
            "下一张",
        );
        let over = ui
            .ctx()
            .animate_bool_with_time(next.id.with("shift"), next.hovered(), 0.3);
        corner(
            ui,
            corner_end + Vec2::splat(0.2 * u * over),
            rect.min,
            4. * u,
            Stroke::new(1_f32, INK),
        );
        if next.clicked() {
            carousel.advance(count, now, animating);
        }
        carousel.timer(ui, timer, now, u, animating);
        if r.clicked() {
            let clicked = r.interact_pointer_pos().map_or(carousel.slide, |v| {
                index_at(position + ((v.x - rect.left()) / rect.width()).clamp(0., 0.99999))
            });
            carousel.slide = clicked;
            carousel.changed = None;
            self.show_banner(clicked, now);
        }
    }

    fn daily(&mut self, ui: &mut Ui, rect: Rect, u: f32) {
        // 原版 flex 中播放块不缩小，左右两列按 50:35 分配剩余宽度。
        let columns = rect.width() - (2. + 1. + 3.5 + 1.5) * u;
        let left_width = columns * 50. / 85.;
        let left = rect.left_center() + vec2(2. * u, 0.);
        let button =
            Rect::from_center_size(left + vec2(left_width + 2.75 * u, 0.), Vec2::splat(3.5 * u));
        let response = hit(ui, rect, "");
        let play = hit(ui, button, "播放每日推荐");
        let hovering = response.contains_pointer() || play.hovered();
        let now = ui.input(|i| i.time);
        let animate = ui.ctx().style().animation_time > 0.;
        let glow = if hovering && animate {
            let elapsed = (now - *self.home.daily_hover.get_or_insert(now)) as f32;
            if elapsed < 0.1 {
                ui.ctx().request_repaint();
            }
            let t = (elapsed * 100.).min(10.);
            if t < 1. {
                1. - t
            } else {
                (1.5 - ((t % 4.) - 2.5).abs()).clamp(0., 1.)
            }
        } else {
            self.home.daily_hover = None;
            1.
        };
        let p = ui.painter();
        let bg = Color32::from_rgb(224, 237, 241);
        soft_shadow(ui, rect, 8, 22, 33);
        p.rect_filled(rect, 0., bg);
        p.circle_filled(
            rect.right_top() + vec2(-1.35, 1.35) * u,
            0.35 * u,
            Color32::from_gray(211),
        );
        let center = left + vec2(0.5 * left_width, 0.);
        daily_title::paint(p, center, 3.7 * u, hovering, INK.gamma_multiply(glow));
        p.text(
            center,
            Align2::CENTER_CENTER,
            "DAILY RECOMMENDATION",
            display(0.7 * u),
            INK,
        );
        for (pos, sign) in [
            (rect.min + vec2(2., 1.) * u, 1.),
            (rect.left_bottom() + vec2(2. * u + left_width, -u), -1.),
        ] {
            let points = [
                (0., 0.),
                (2.2, 0.),
                (2.2, 0.77),
                (0.77, 0.77),
                (0.77, 2.2),
                (0., 2.2),
            ];
            p.add(egui::Shape::closed_line(
                points.map(|(x, y)| pos + vec2(x, y) * (sign * u)).into(),
                Stroke::new(0.55_f32, INK),
            ));
        }
        let today = chrono::Local::now();
        for (i, fmt) in ["%m", "%d"].iter().enumerate() {
            p.text(
                button.right_center()
                    + vec2((columns - left_width) * 0.5, (i as f32 - 0.5) * 5.74 * u),
                Align2::CENTER_CENTER,
                today.format(fmt),
                display(4.7 * u),
                INK,
            );
        }
        let stripes = p.with_clip_rect(button.intersect(ui.clip_rect()));
        let mut x = -button.width();
        if animate {
            x += ((now / 8.).fract() as f32 * (button.width() - 5.)).rem_euclid(5.);
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        let tint = Color32::from_black_alpha(178);
        while x < button.width() {
            stripes.line_segment(
                [
                    button.left_bottom() + vec2(x, 0.),
                    button.right_top() + vec2(x, 0.),
                ],
                Stroke::new(1.45_f32, tint),
            );
            x += 5.;
        }
        marks(ui, button, u * 0.4, true);
        let hover = ui.ctx().animate_bool_with_time(
            play.id.with("grow"),
            play.hovered() && !play.is_pointer_button_down_on(),
            0.2,
        );
        let scale = u * (1. + 0.08 * hover);
        let t = button.center();
        // 原版播放入口始终保持三角播放图形；请求期间仅禁用重复点击，不叠加转圈。
        p.add(egui::Shape::convex_polygon(
            vec![
                t + vec2(-0.7, -1.08) * scale,
                t + vec2(1.175, 0.) * scale,
                t + vec2(-0.7, 1.08) * scale,
            ],
            Color32::from_rgb(228, 239, 242),
            Stroke::new(0.1 * scale, tint),
        ));
        if play.clicked() {
            if self.home.daily_pending {
                return;
            }
            if !self.logged_in() {
                self.go(Page::Account);
                self.notify("请先登录");
                return;
            }
            self.home.daily_pending = true;
            self.call("/recommend/songs", json!({}), |app, result| {
                app.home.daily_pending = false;
                match result.map(|data| tracks(&data)) {
                    Ok(items) if !items.is_empty() => app.replace(items, 0),
                    Ok(_) => app.notify("暂无每日推荐"),
                    Err(e) => app.notify(e),
                }
            });
        } else if response.clicked() {
            if self.logged_in() {
                self.push_page(Page::Detail);
                self.browse_page(Page::Detail);
            } else {
                self.go(Page::Account);
                self.notify("请先登录");
            }
        }
    }

    fn new_songs(&mut self, ui: &mut Ui, rect: Rect, u: f32) {
        ui.painter().text(
            rect.min - vec2(0., 2.8 * u),
            Align2::LEFT_TOP,
            "最新歌曲",
            FontId::proportional(1.5 * u),
            INK,
        );
        let ui = &mut region(ui, rect, "new-songs");
        if self.home.latest.is_empty() {
            if self.home.pending[3] {
                for i in 0..3 {
                    let at = rect.min + vec2(0., i as f32 * (5.05 * u + 1.));
                    loading_block(
                        ui,
                        Rect::from_min_size(at, Vec2::splat(3.45 * u)),
                        0,
                        i as f32,
                    );
                    for j in 0..2 {
                        loading_block(
                            ui,
                            Rect::from_min_size(
                                at + vec2(4.45, 0.45 + 1.6 * j as f32) * u,
                                vec2(12. - 4. * j as f32, 1.) * u,
                            ),
                            0,
                            i as f32,
                        );
                    }
                }
            } else {
                let message = if self.home.errors[3].is_empty() {
                    "暂无新歌，点击刷新"
                } else {
                    "新歌加载失败，点击重试"
                };
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    message,
                    FontId::proportional(1.1 * u),
                    MUTED,
                );
                if hit(ui, rect, &self.home.errors[3]).clicked() {
                    self.refresh_home(3);
                }
            }
            return;
        }
        let mut song = None;
        let mut artist = None;
        ScrollArea::vertical()
            .id_salt("newest-scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for (i, track) in self.home.latest.iter().enumerate() {
                    let last = i + 1 == self.home.latest.len();
                    let height = if last { 3.45 * u } else { 5.05 * u + 1. };
                    let (r, row) =
                        ui.allocate_exact_size(vec2(rect.width(), height), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let cover = Rect::from_min_size(r.min, Vec2::splat(3.45 * u));
                    soft_shadow(ui, cover, 4, 12, 46);
                    art(ui, cover, &sized_image(&track.cover, "90y90"), "");
                    let meta =
                        Rect::from_min_size(cover.right_top() + vec2(u, 0.), vec2(17., 3.45) * u);
                    label_at(
                        ui,
                        Rect::from_min_max(
                            meta.min,
                            meta.left_center() + vec2(meta.width(), 0.12 * u),
                        ),
                        &track.title,
                        u * 1.2,
                        INK,
                        Align2::LEFT_CENTER,
                    );
                    let byline = Rect::from_min_max(meta.left_center(), meta.max);
                    if let Some(a) = newest_artists(ui, byline, track, u, i) {
                        artist = Some((i, a));
                    }
                    let play = Rect::from_center_size(
                        pos2(r.right() - u, cover.center().y),
                        Vec2::splat(2. * u),
                    );
                    let button = hit(ui, play, "播放");
                    if button.clicked() || row.double_clicked() {
                        song = Some(i);
                    }
                    row.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let pressed = ui.ctx().animate_bool_with_time(
                        button.id.with(("press", i)),
                        button.is_pointer_button_down_on(),
                        0.2,
                    );
                    play_triangle(ui, play.center(), 1.43 * u * (1. - pressed * 0.2), INK);
                    if !last {
                        ui.painter().hline(
                            r.x_range(),
                            cover.bottom() + 0.8 * u,
                            Stroke::new(1_f32, INK),
                        );
                    }
                }
            });
        if let Some(i) = song {
            self.play_immediately(self.home.latest[i].clone());
        } else if let Some((i, a)) = artist {
            self.artist_from_track(&self.home.latest[i].clone(), a);
        }
    }

    fn show_banner(&mut self, index: usize, now: f64) {
        self.home.detail_seq += 1;
        let seq = self.home.detail_seq;
        let banner = &self.home.banners[index];
        let target = banner.target;
        let epoch = self.account.epoch;
        let sample = sized_image(&banner.image, "240y140");
        self.home.banner_detail = Some(BannerDialog {
            image: sized_image(&banner.image, "720y280"),
            tag: banner.label.clone(),
            link: banner.link.clone(),
            info: None,
            status: if target.is_some() { LOADING } else { "" },
            backdrop: None,
            opened: now,
            closing: None,
        });
        // 主题色是可选的视觉增强，不阻塞详情和播放。仅通过已有受限的封面下载通道取样。
        self.task(
            async move {
                let bytes = tokio::time::timeout(
                    Duration::from_millis(3500),
                    crate::download::cover_bytes(&sample),
                )
                .await
                .map_err(|_| "主题图加载超时")??;
                tokio::task::spawn_blocking(move || banner_backdrop(&bytes))
                    .await
                    .map_err(|_| "主题图处理失败")?
            },
            move |app, result| {
                if app.account.epoch != epoch || app.home.detail_seq != seq {
                    return;
                }
                if let (Some(dialog), Ok(image)) = (&mut app.home.banner_detail, result) {
                    dialog.backdrop = Some(app.ctx.load_texture(
                        "banner-theme",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            },
        );
        let Some((kind, id)) = target else {
            return;
        };
        let (route, args) = match kind {
            Kind::Song => ("/song/detail", json!({"ids":id})),
            Kind::Album => ("/album", json!({"id":id})),
            Kind::Artist => ("/artists", json!({"id":id})),
            Kind::Playlist => ("/playlist/detail", json!({"id":id})),
            Kind::Video => ("/mv/detail", json!({"mvid":id})),
        };
        self.call(route, args, move |app, result| {
            if app.home.detail_seq != seq {
                return;
            }
            let Some(dialog) = app.home.banner_detail.as_mut() else {
                return;
            };
            dialog.info = result
                .ok()
                .and_then(|data| BannerInfo::parse(&data, kind, id));
            dialog.status = if dialog.info.is_some() {
                ""
            } else {
                "暂时无法获取该推荐的详细信息"
            };
        });
    }

    fn banner_dialog(&mut self, parent: &Ui) {
        let ctx = parent.ctx();
        let Some(dialog) = self.home.banner_detail.as_mut() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        if dialog
            .closing
            .is_some_and(|at| !animate || now - at >= 0.24)
        {
            self.home.banner_detail = None;
            return;
        }
        let action = dialog.show(parent, self.home.detail_seq, now, animate);
        if dialog.closing.is_some() || matches!(action, BannerAction::None) {
            return;
        }
        dialog.closing = Some(now);
        self.home.carousel.next = now + 3.;
        ctx.request_repaint();
        match action {
            BannerAction::Play(index) => {
                if let Some(info) = dialog.info.as_mut() {
                    let tracks = std::mem::take(&mut info.songs);
                    self.replace(tracks, index);
                }
            }
            BannerAction::Route => {
                if let Some(card) = dialog.info.as_mut().and_then(|info| info.route.take()) {
                    self.open_card(card);
                }
            }
            BannerAction::Link => {
                if let Some(url) = dialog.link.as_ref() {
                    ctx.open_url(egui::OpenUrl::new_tab(url.clone()));
                }
            }
            BannerAction::Close | BannerAction::None => (),
        }
    }
}

#[derive(Default)]
struct BannerInfo {
    label: &'static str,
    title: String,
    subtitle: String,
    cover: String,
    description: String,
    meta: Vec<(&'static str, String)>,
    songs: Vec<Track>,
    route: Option<Card>,
}

impl BannerInfo {
    fn meta(&mut self, key: &'static str, value: String) {
        if !value.is_empty() {
            self.meta.push((key, value));
        }
    }

    fn count(&mut self, key: &'static str, amount: u64, unit: &str) {
        if amount != 0 {
            self.meta.push((key, format!("{amount} {unit}")));
        }
    }

    fn duration(&mut self, ms: u64) {
        if ms >= 500 {
            self.meta("时长", clock(ms.saturating_add(500)));
        }
    }

    fn published(&mut self, value: &Value) {
        let time = number(value);
        if time != 0 {
            self.meta("发行", views::date(time, "%Y-%m-%d"));
        } else if let Some(date) = value.as_str().filter(|s| s.contains('-')) {
            self.meta("发行", date.into());
        }
    }

    fn parse(data: &Value, kind: Kind, id: u64) -> Option<Self> {
        let (item, label) = match kind {
            Kind::Song => (data.pointer("/songs/0")?, "歌曲"),
            Kind::Album => (data.get("album")?, "专辑"),
            Kind::Artist => (data.get("artist")?, "歌手"),
            Kind::Playlist => (data.get("playlist").unwrap_or(data), "歌单"),
            Kind::Video => (data.get("data").unwrap_or(data), "MV"),
        };
        let title = text(item, &["/name", "/title"]);
        if !item.is_object()
            || title.is_empty()
            || (kind == Kind::Playlist && number(&item["id"]) == 0)
        {
            return None;
        }
        let cover = text(
            item,
            &[
                "/al/picUrl",
                "/album/picUrl",
                "/coverImgUrl",
                "/cover",
                "/picUrl",
                "/img1v1Url",
                "/blurPicUrl",
            ],
        );
        let mut info = Self {
            label,
            title: title.into(),
            cover: sized_image(cover, "320y320"),
            description: text(item, &["/description", "/briefDesc", "/desc"]).into(),
            ..Default::default()
        };
        match kind {
            Kind::Song => {
                let song = crate::online_track(item, None)?;
                info.subtitle = song.artist();
                info.meta("专辑", song.album.clone());
                info.duration(song.duration_ms);
                let album = item.get("al").unwrap_or(&item["album"]);
                info.published(if number(&item["publishTime"]) != 0 {
                    &item["publishTime"]
                } else {
                    &album["publishTime"]
                });
                if let Some(id) = song.album_id {
                    let mut album = Card::new(Kind::Album, id, &song.album);
                    album.image.clone_from(&song.cover);
                    info.route = Some(album);
                }
                info.songs.push(song);
            }
            Kind::Album => {
                info.subtitle = names(&item["artists"]);
                if info.subtitle.is_empty() {
                    info.subtitle = text(item, &["/artist/name"]).into();
                }
                info.published(&item["publishTime"]);
                info.meta("公司", text(item, &["/company"]).into());
                info.songs = tracks(&data["songs"]);
                info.count(
                    "曲目",
                    number(&item["size"]).max(info.songs.len() as u64),
                    "首",
                );
            }
            Kind::Playlist => {
                let author = text(item, &["/creator/nickname"]);
                info.subtitle = if author.is_empty() {
                    "精选歌单".into()
                } else {
                    format!("由 {author} 创建")
                };
                info.meta("创建者", author.into());
                info.songs = tracks(&item["tracks"]);
                info.count(
                    "歌曲",
                    number(&item["trackCount"]).max(info.songs.len() as u64),
                    "首",
                );
            }
            Kind::Artist => {
                info.subtitle = names(&item["alias"]);
                if info.subtitle.is_empty() {
                    info.subtitle = "歌手".into();
                }
                info.count("单曲", number(&item["musicSize"]), "首");
                info.count("专辑", number(&item["albumSize"]), "张");
            }
            Kind::Video => {
                info.subtitle = text(item, &["/artistName", "/artists/0/name"]).into();
                info.published(&item["publishTime"]);
                info.duration(number(&item["duration"]));
            }
        }
        if info.subtitle.is_empty() {
            info.subtitle = "未知歌手".into();
        }
        if kind != Kind::Song {
            let mut card = Card::new(kind, id, title);
            card.image = cover.into();
            card.subtitle.clone_from(&info.subtitle);
            card.owner = number(&item["creator"]["userId"]);
            info.route = Some(card);
        }
        Some(info)
    }
}

fn names(list: &Value) -> String {
    let mut names = String::new();
    for entry in list.as_array().into_iter().flatten() {
        if let Some(name) = entry
            .as_str()
            .or_else(|| entry["name"].as_str())
            .filter(|v| !v.is_empty())
        {
            if !names.is_empty() {
                names.push_str(" / ");
            }
            names.push_str(name);
        }
    }
    names
}

// 原版在 24×24 的采样图上按饱和度加权取主色。预合成浅色渐变和虚化层，弹窗逐帧只绘制一张纹理。
fn banner_backdrop(bytes: &[u8]) -> Result<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别主题图")?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let thumb = reader
        .decode()
        .map_err(|_| "无法解码主题图")?
        .thumbnail_exact(24, 24);
    let mut buckets = vec![[0_f32; 4]; 4096];
    for pixel in thumb.to_rgba8().as_raw().as_chunks::<4>().0 {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        let lum = (r + g + b) / 765.;
        let sat = (r.max(g).max(b) - r.min(g).min(b)) / 255.;
        let weight = ((0.08 + sat * 1.45 + (lum - 0.25).max(0.) * 0.22)
            * (1. - (lum - 0.8).max(0.) * 2.5).max(0.05))
        .max(0.02);
        let index = ((pixel[0] as usize >> 4) << 8)
            | ((pixel[1] as usize >> 4) << 4)
            | (pixel[2] as usize >> 4);
        let sum = &mut buckets[index];
        for i in 0..3 {
            sum[i] += pixel[i] as f32 * weight;
        }
        sum[3] += weight;
    }
    let [r, g, b, w] = buckets
        .into_iter()
        .max_by(|a, b| a[3].total_cmp(&b[3]))
        .filter(|b| b[3] > 0.)
        .ok_or("主题图为空")?;
    let lum = (r + g + b) / (3. * w);
    let gray = lum.clamp(82., 142.);
    let color = [r, g, b].map(|v| {
        let normal = (gray + (v / w * gray / lum.max(1.) - gray) * 1.22).clamp(0., 255.);
        0.26 * normal + 0.74 * 255.
    });
    let mut image = thumb.blur(1.6).into_rgba8();
    for (i, pixel) in image.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % 24) as f32 / 23.;
        let y = (i / 24) as f32 / 23.;
        let mid = 1. - ((x * 0.4 + y * 0.6) * 2. - 1.).abs();
        let light = (1. - ((x - 0.15).powi(2) + (y / 0.8).powi(2)).sqrt() / 0.64).max(0.);
        let tint = (1. - light * 0.82) * (0.82 - y * 0.4);
        for c in 0..3 {
            let base = color[c] + ([248., 250., 251.][c] - color[c]) * mid;
            let soft = (pixel[c] as f32 * 1.42 / 255.).min(1.) - 0.5;
            pixel[c] = (255. - (255. - base) * tint * (1. - soft * 0.68)) as u8;
        }
        pixel[3] = 255;
    }
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [24, 24],
        image.as_raw(),
    ))
}

pub(super) struct BannerDialog {
    image: String,
    tag: String,
    link: Option<String>,
    info: Option<BannerInfo>,
    status: &'static str,
    backdrop: Option<egui::TextureHandle>,
    opened: f64,
    closing: Option<f64>,
}

#[derive(Clone, Copy)]
enum BannerAction {
    None,
    Close,
    Play(usize),
    Route,
    Link,
}

fn detail_text(
    ui: &Ui,
    text: &str,
    width: f32,
    size: f32,
    line: f32,
    color: Color32,
) -> Arc<egui::Galley> {
    let mut job = label_job(text, size, color, width);
    job.sections[0].format.line_height = Some(line);
    ui.painter().layout_job(job)
}

fn detail_button(ui: &mut Ui, rect: Rect, title: &str, primary: bool) -> bool {
    let r = hit(ui, rect, "");
    let hover = ui
        .ctx()
        .animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.18);
    let rect = if r.is_pointer_button_down_on() {
        rect.translate(vec2(0., 1.))
    } else {
        rect
    };
    let p = ui.painter();
    let alpha = if primary { 1. - 0.14 * hover } else { hover };
    p.rect_filled(rect, 0., DIALOG_INK.gamma_multiply(alpha));
    p.rect_stroke(
        rect,
        0.,
        Stroke::new(1_f32, DIALOG_INK.gamma_multiply(0.56)),
        StrokeKind::Inside,
    );
    let color = if primary || hover >= 0.5 {
        Color32::WHITE
    } else {
        DIALOG_INK
    };
    let mut job =
        egui::text::LayoutJob::simple_singleline(title.into(), FontId::proportional(11.), color);
    job.sections[0].format.extra_letter_spacing = 1.32;
    let g = p.layout_job(job);
    p.galley(rect.center() - g.size() * 0.5, g, color);
    r.clicked()
}

impl BannerDialog {
    fn show(&self, parent: &Ui, seq: u64, now: f64, animate: bool) -> BannerAction {
        let ctx = parent.ctx();
        let screen = ctx.content_rect();
        let compact = screen.width() <= 680.;
        let width = if compact {
            screen.width() - 32.
        } else {
            (screen.width() - 48.).min(760.)
        };
        let inner = width - if compact { 32. } else { 44. };
        let info = self.info.as_ref();
        let loading = self.status == LOADING;
        let label = info.map(|v| v.label).unwrap_or(if self.tag.is_empty() {
            "推荐"
        } else {
            &self.tag
        });
        let tag = if self.tag.is_empty() {
            label
        } else {
            &self.tag
        };
        let fallback = if self.tag.is_empty() {
            if loading {
                "推荐内容"
            } else {
                "首页推荐"
            }
        } else {
            &self.tag
        };
        let title = info.map_or(fallback, |v| v.title.as_str());
        let linked = !loading && info.is_none() && self.link.is_some();
        let sub = info.map_or(
            if linked {
                "打开链接查看完整内容"
            } else {
                ""
            },
            |v| v.subtitle.as_str(),
        );
        let cover = info.map_or(if loading { "" } else { self.image.as_str() }, |v| {
            v.cover.as_str()
        });
        let side = if cover.is_empty() {
            0.
        } else if compact {
            96.
        } else {
            128.
        };
        let offset = if side > 0. { side + 18. } else { 0. };
        let line_width = (inner - offset - 6.).max(1.);
        let main = DIALOG_INK;
        let muted = DIALOG_INK.gamma_multiply(0.62);
        let font = if compact { 20. } else { 24. };
        let title = detail_text(parent, title, line_width, font, font * 1.28, main);
        let sub = (!sub.is_empty()).then(|| detail_text(parent, sub, line_width, 12., 18., muted));
        let desc = info
            .filter(|i| !i.description.is_empty())
            .map(|v| detail_text(parent, &v.description, line_width, 11.5, 19.78, muted));
        let mut y = if loading { 0. } else { 26. };
        let title_y = y;
        y += title.size().y;
        let sub_y = y + 6.;
        if let Some(g) = &sub {
            y = sub_y + g.size().y;
        }
        let mut chips = Vec::new();
        if let Some(info) = info.filter(|i| !i.meta.is_empty()) {
            let mut x = 0.;
            y += 11.;
            for (key, value) in &info.meta {
                let g = parent.painter().layout_no_wrap(
                    crate::nfc(format!("{key}  {value}")).into_owned(),
                    FontId::proportional(10.),
                    muted,
                );
                let w = (g.size().x + 16.).min(line_width);
                if x > 0. && x + w > line_width {
                    x = 0.;
                    y += 30.;
                }
                chips.push((vec2(x, y), w, g));
                x += w + 8.;
            }
            y += 22.;
        }
        let status_y = y + 10.;
        if !self.status.is_empty() {
            y = status_y + 18.;
        }
        let desc_y = y + 12.;
        if let Some(g) = &desc {
            y = desc_y + g.size().y;
        }
        let top = if compact { 14. } else { 18. };
        let hero_height = (inner - 6.) * 280. / 720.;
        let body_y = top + hero_height + 18.;
        let list_y = body_y + y.max(side) + 22.;
        let songs = info.map_or(&[][..], |i| i.songs.as_slice());
        let playlist = info.is_some_and(|v| matches!(v.label, "专辑" | "歌单"));
        let preview = if playlist { songs.len().min(6) } else { 0 };
        let cols = if compact { 1 } else { 2 };
        let rows = preview.div_ceil(cols);
        let content = list_y
            + if preview == 0 {
                0.
            } else {
                40. + rows as f32 * 31.
            };
        let route = info.and_then(|v| v.route.as_ref());
        let header = if compact { 55. } else { 59. };
        let footer = if route.is_some() || !songs.is_empty() || linked {
            if compact {
                63.
            } else {
                69.
            }
        } else {
            0.
        };
        let height = (content + header + footer)
            .min(screen.height() * 0.88)
            .min(840.);
        let size = vec2(width, height);
        let elapsed = (now - self.closing.unwrap_or(self.opened)) as f32;
        let tween = |duration: f32, curve| {
            let value = if animate {
                motion::ease(elapsed / duration, curve)
            } else {
                1.
            };
            if self.closing.is_some() {
                1. - value
            } else {
                value
            }
        };
        let opacity = tween(0.2, EASE);
        let slide = tween(0.24, [0.22, 0.8, 0.24, 1.]);
        if animate && elapsed < 0.24 {
            ctx.request_repaint();
        }
        let id = egui::Id::new(("banner-detail", seq));
        let area = egui::Modal::default_area(id)
            .anchor(Align2::CENTER_CENTER, vec2(0., (1. - slide) * 12.))
            .default_size(size)
            .fade_in(false);
        let mut action = BannerAction::None;
        let modal = egui::Modal::new(id)
            .area(area)
            .frame(egui::Frame::NONE)
            .backdrop_color(Color32::from_rgb(12, 22, 26).gamma_multiply(0.24 * opacity))
            .show(ctx, |ui| {
                ui.set_min_size(size);
                let frame = Rect::from_min_size(ui.min_rect().min, size);
                motion::zoom(ui, frame, 0.985 + 0.015 * slide, opacity, screen, |ui| {
                    let p = ui.painter().clone();
                    soft_shadow(ui, frame, 24, 70, 46);
                    if let Some(bg) = &self.backdrop {
                        p.image(
                            bg.id(),
                            frame,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else {
                        p.rect_filled(frame, 0., Color32::from_rgb(231, 236, 241));
                    }
                    let head = Rect::from_min_size(frame.min, vec2(width, header));
                    let pad = (width - inner) * 0.5;
                    let edge = Stroke::new(1_f32, Color32::from_black_alpha(30));
                    p.rect_filled(head, 0., Color32::from_white_alpha(112));
                    p.hline(head.x_range(), head.bottom(), edge);
                    let tag_rect =
                        Rect::from_min_size(head.left_center() + vec2(pad, -8.), vec2(126., 19.));
                    p.rect_filled(tag_rect, 0., main);
                    p.text(
                        tag_rect.center(),
                        Align2::CENTER_CENTER,
                        "BREAKING NEWS",
                        geo(10.),
                        Color32::WHITE,
                    );
                    let close = Rect::from_center_size(
                        head.right_center() + vec2(-pad - 28., 2.),
                        vec2(56., 27.),
                    );
                    label_at(
                        ui,
                        Rect::from_min_max(
                            tag_rect.right_top() + vec2(10., 0.),
                            pos2(close.left() - 10., tag_rect.bottom()),
                        ),
                        tag,
                        11.,
                        muted,
                        Align2::LEFT_CENTER,
                    );
                    if detail_button(ui, close, "关闭", false) {
                        action = BannerAction::Close;
                    }
                    let scroll = Rect::from_min_max(
                        head.left_bottom() + vec2(pad, 1.),
                        frame.max - vec2(pad, footer),
                    );
                    let mut viewport = region(ui, scroll, "banner-scroll");
                    ScrollArea::vertical()
                        .id_salt("content")
                        .auto_shrink([false, false])
                        .show(&mut viewport, |ui| {
                            let (_, bounds) =
                                ui.allocate_space(vec2(ui.available_width(), content));
                            let hero = Rect::from_min_size(
                                bounds.min + vec2(0., top),
                                vec2(bounds.width(), hero_height),
                            );
                            if ui.is_rect_visible(hero.expand(20.)) {
                                soft_shadow(ui, hero, 12, 28, 41);
                                art(ui, hero, &self.image, "");
                                ui.painter().rect_stroke(hero, 0., edge, StrokeKind::Inside);
                            }
                            let body = bounds.min + vec2(0., body_y);
                            if side > 0. {
                                let border = Rect::from_min_size(body, Vec2::splat(side));
                                soft_shadow(ui, border, 10, 24, 41);
                                ui.painter().rect_filled(
                                    border,
                                    0.,
                                    Color32::from_white_alpha(140),
                                );
                                ui.painter()
                                    .rect_stroke(border, 0., edge, StrokeKind::Inside);
                                let square = border.shrink(6.);
                                if info.is_none() {
                                    let crop = region(ui, square, "banner-crop");
                                    art(
                                        &crop,
                                        Rect::from_center_size(
                                            square.center(),
                                            vec2(square.width() * 720. / 280., square.height()),
                                        ),
                                        cover,
                                        "",
                                    );
                                } else {
                                    art(ui, square, cover, "");
                                }
                            }
                            let at = body + vec2(offset, 0.);
                            let p = ui.painter().clone();
                            if !loading {
                                let label_size =
                                    p.layout_no_wrap(label.into(), FontId::proportional(9.), muted);
                                let box_rect = Rect::from_min_size(
                                    at,
                                    vec2((label_size.size().x + 16.).min(line_width), 19.),
                                );
                                p.rect_stroke(box_rect, 0., edge, StrokeKind::Inside);
                                label_at(ui, box_rect, label, 9., muted, Align2::CENTER_CENTER);
                            }
                            p.galley(at + vec2(0., title_y), title, main);
                            if let Some(g) = sub {
                                p.galley(at + vec2(0., sub_y), g, muted);
                            }
                            for (offset, width, g) in chips {
                                let rect = Rect::from_min_size(at + offset, vec2(width, 22.));
                                p.rect_filled(rect, 0., Color32::from_white_alpha(107));
                                p.rect_stroke(rect, 0., edge, StrokeKind::Inside);
                                p.with_clip_rect(rect.intersect(ui.clip_rect())).galley(
                                    rect.left_center() + vec2(8., -g.size().y * 0.5),
                                    g,
                                    muted,
                                );
                            }
                            if !self.status.is_empty() {
                                let pos = at + vec2(0., status_y + 9.);
                                p.text(
                                    pos,
                                    Align2::LEFT_CENTER,
                                    self.status,
                                    FontId::proportional(11.),
                                    muted,
                                );
                            }
                            if let Some(g) = desc {
                                p.galley(at + vec2(0., desc_y), g, muted);
                            }
                            if preview > 0 {
                                let base = bounds.min + vec2(0., list_y);
                                p.hline(bounds.x_range(), base.y, edge);
                                p.text(
                                    base + vec2(0., 21.),
                                    Align2::LEFT_CENTER,
                                    "曲目",
                                    FontId::proportional(11.),
                                    main,
                                );
                                p.text(
                                    base + vec2(40., 21.),
                                    Align2::LEFT_CENTER,
                                    "TRACK LIST",
                                    geo(9.),
                                    muted,
                                );
                                let cell = (bounds.width() + 24.) / cols as f32;
                                for (i, song) in songs.iter().take(preview).enumerate() {
                                    let at = base
                                        + vec2(
                                            (i % cols) as f32 * cell,
                                            39. + (i / cols) as f32 * 31.,
                                        );
                                    let row = Rect::from_min_size(at, vec2(cell - 24., 31.));
                                    let split = row.right() - row.width() * 0.34;
                                    p.hline(row.x_range(), row.bottom(), edge);
                                    p.text(
                                        row.left_center(),
                                        Align2::LEFT_CENTER,
                                        format!("{:02}", i + 1),
                                        digits(10.),
                                        muted,
                                    );
                                    label_at(
                                        ui,
                                        Rect::from_min_max(
                                            at + vec2(28., 0.),
                                            pos2(split - 10., row.bottom()),
                                        ),
                                        &song.title,
                                        11.,
                                        main,
                                        Align2::LEFT_CENTER,
                                    );
                                    label_at(
                                        ui,
                                        Rect::from_min_max(pos2(split, row.top()), row.max),
                                        &song.artist(),
                                        10.,
                                        muted,
                                        Align2::RIGHT_CENTER,
                                    );
                                    if hit(ui, row, "双击播放").double_clicked() {
                                        action = BannerAction::Play(i);
                                    }
                                }
                            }
                        });
                    if footer > 0. {
                        let foot = Rect::from_min_size(
                            frame.left_bottom() - vec2(0., footer),
                            vec2(width, footer),
                        );
                        p.rect_filled(foot, 0., Color32::from_white_alpha(133));
                        p.hline(foot.x_range(), foot.top(), edge);
                        let mut button = Rect::from_min_size(
                            foot.left_center() + vec2(pad, -20.),
                            vec2(92., 36.),
                        );
                        if !songs.is_empty() {
                            let play = match label {
                                "专辑" => "播放专辑",
                                "歌单" => "播放歌单",
                                _ => "播放歌曲",
                            };
                            if detail_button(ui, button, play, true) {
                                action = BannerAction::Play(0);
                            }
                            button = button.translate(vec2(102., 0.));
                        }
                        if let Some(card) = route {
                            let text = match card.kind {
                                Kind::Video => "播放 MV",
                                Kind::Artist => "查看歌手",
                                Kind::Playlist => "查看歌单",
                                _ => "查看专辑",
                            };
                            if detail_button(ui, button, text, songs.is_empty()) {
                                action = BannerAction::Route;
                            }
                        } else if linked && detail_button(ui, button, "打开链接", true) {
                            action = BannerAction::Link;
                        }
                    }
                    p.rect_stroke(frame, 0., edge, StrokeKind::Inside);
                    let inset = frame.shrink(9.);
                    for point in [inset.min, inset.left_bottom(), inset.right_top(), inset.max] {
                        p.rect_filled(
                            Rect::from_center_size(point, Vec2::splat(6.)),
                            0.,
                            main.gamma_multiply(0.48),
                        );
                    }
                });
            });
        if modal.should_close() {
            BannerAction::Close
        } else {
            action
        }
    }
}

#[derive(Default)]
struct Carousel {
    slide: usize,
    from: f32,
    changed: Option<f64>,
    next: f64,
    grab: Option<(f32, f32)>,
    drag: f32,
}

impl Carousel {
    fn position(&self, now: f64, animate: bool) -> f32 {
        let slide = self.slide as f32;
        let Some(at) = self.changed.filter(|_| animate) else {
            return slide;
        };
        let t = motion::ease(((now - at) / 0.8) as f32, EASE);
        if t >= 1. {
            slide
        } else {
            self.from + (slide - self.from) * t
        }
    }

    fn select(&mut self, from: f32, target: i32, count: usize, now: f64) {
        self.slide = target.rem_euclid(count as i32) as usize;
        // 回绕时将起点一起平移整圈，保证下一帧仍从当前像素开始。
        self.from = from + (self.slide as i32 - target) as f32;
        self.changed = Some(now);
        self.next = now + 3.;
    }

    fn advance(&mut self, count: usize, now: f64, animate: bool) {
        self.select(
            self.position(now, animate),
            self.slide as i32 + 1,
            count,
            now,
        );
    }

    fn timer(&self, ui: &Ui, center: Pos2, now: f64, u: f32, animate: bool) {
        let age = self
            .changed
            .filter(|_| animate)
            .map_or(3., |t| (now - t) as f32);
        let turn = motion::ease(age / 0.8, EASE) * std::f32::consts::PI;
        let rot = egui::emath::Rot2::from_angle(turn);
        let corners = |size| {
            [vec2(-1., -1.), vec2(1., -1.), vec2(1., 1.), vec2(-1., 1.)]
                .map(|offset| center + rot * offset * size)
        };
        let painter = ui.painter();
        painter.add(egui::Shape::closed_line(
            corners(0.4 * u).into(),
            Stroke::new(1_f32, INK),
        ));
        if age < 2.9 {
            let opacity = if age < 2.58 {
                1.
            } else {
                (((age - 2.58) / 0.06) % 2. - 1.).abs()
            };
            painter.add(egui::Shape::convex_polygon(
                corners(0.4 * u * age / 3.).into(),
                INK.gamma_multiply(opacity),
                Stroke::NONE,
            ));
            ui.ctx()
                .request_repaint_after(Duration::from_millis(if age < 0.8 || age > 2.58 {
                    16
                } else {
                    60
                }));
        }
    }
}

fn newest_artists(ui: &mut Ui, area: Rect, track: &Track, u: f32, row: usize) -> Option<usize> {
    let muted = Color32::from_gray(131);
    if track.artists.is_empty() {
        label_at(ui, area, "未知歌手", u, muted, Align2::LEFT_CENTER);
        return None;
    }
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let mut at = area.left_center();
    for (index, name) in track.artists.iter().enumerate() {
        if at.x >= area.right() {
            break;
        }
        let mut title = crate::nfc(name).into_owned();
        if index + 1 != track.artists.len() {
            title.push('/');
        }
        let text = p.layout_no_wrap(title, FontId::proportional(u), muted);
        let rect = Align2::LEFT_CENTER.anchor_size(at, text.size());
        let id = ui.id().with(("newest-artist", row, index));
        let r = ui
            .interact(rect.intersect(area), id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hover = ui
            .ctx()
            .animate_bool_with_time(id.with("hover"), r.hovered(), 0.2);
        p.galley_with_override_text_color(
            rect.min,
            text,
            Color32::from_gray((131. * (1. - hover)) as u8),
        );
        if r.clicked() {
            return Some(index);
        }
        at.x = rect.right();
    }
    None
}

fn soft_shadow(ui: &Ui, rect: Rect, offset: i8, blur: u8, alpha: u8) {
    let shadow = egui::epaint::Shadow {
        offset: [0, offset],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    ui.painter().add(shadow.as_shape(rect, 0_u8));
}

pub(super) fn loading_block(ui: &Ui, rect: Rect, radius: u8, phase: f32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let alpha = if ui.ctx().style().animation_time > 0. {
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        98. + 40. * (ui.input(|i| i.time) as f32 * 4. - phase * 0.5).sin()
    } else {
        98.
    };
    ui.painter()
        .rect_filled(rect, radius, Color32::from_white_alpha(alpha as u8));
}

fn loading_grid(ui: &mut Ui, kind: Kind, u: f32) {
    let side = (ui.available_width() - 10. * u) / 5.;
    let artist = kind == Kind::Artist;
    let lines = if artist { 2.2 } else { 4.35 };
    for row in 0..if artist { 1 } else { 2 } {
        if row > 0 {
            ui.add_space(3.4 * u - ui.spacing().item_spacing.y);
        }
        let (_, bounds) = ui.allocate_space(vec2(
            ui.available_width(),
            side + lines * u + if artist { 15. } else { 5. },
        ));
        for i in 0..5 {
            let r = Rect::from_min_size(
                bounds.min + vec2(i as f32 * (side + 2.5 * u), 0.),
                Vec2::splat(side),
            );
            loading_block(ui, r, if artist { (side * 0.5) as u8 } else { 0 }, i as f32);
            let title = Rect::from_min_size(
                r.left_bottom()
                    + if artist {
                        vec2(side * 0.25, 15.)
                    } else {
                        vec2(0., 5.)
                    },
                vec2(side * if artist { 0.5 } else { 0.8 }, 1.5 * u),
            );
            loading_block(ui, title, 0, i as f32);
        }
    }
}

fn card_caption(
    ui: &mut Ui,
    id: egui::Id,
    text: &str,
    area: Rect,
    size: f32,
    artist: bool,
    sub: bool,
) -> (f32, bool) {
    let mut job = label_job(text, size, INK, area.width());
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    job.sections[0].format.line_height = Some(size * 1.45);
    let g = ui.painter().layout_job(job);
    let text_rect = Rect::from_min_size(area.min, vec2(area.width(), g.size().y));
    if !ui.is_rect_visible(text_rect) {
        return (text_rect.bottom(), false);
    }
    let origin = if artist {
        text_rect.center_top() - vec2(g.size().x * 0.5, 0.)
    } else {
        text_rect.min
    };
    let r = ui
        .interact(text_rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let over = ui
        .ctx()
        .animate_bool_with_time(id.with("fade"), r.hovered(), 0.2);
    let gray = if sub { 109. * (1. - over) } else { 43. * over };
    ui.painter()
        .galley_with_override_text_color(origin, g, Color32::from_gray(gray as u8));
    (text_rect.bottom(), r.clicked())
}

pub(super) fn cards_grid(ui: &mut Ui, items: &[Card], cols: usize, u: f32) -> Option<Card> {
    let gap = 2.5 * u;
    let side = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
    let mut selected = None;
    for (row, group) in items.chunks(cols).enumerate() {
        if row > 0 {
            ui.add_space((3.4 * u - ui.spacing().item_spacing.y).max(0.));
        }
        let origin = ui.available_rect_before_wrap().min;
        let mut bottom = origin.y + side;
        for (i, item) in group.iter().enumerate() {
            let cover = Rect::from_min_size(
                origin + vec2((gap + side) * i as f32, 0.),
                Vec2::splat(side),
            );
            let artist = item.kind == Kind::Artist;
            let id = ui.id().with(("cover", row, i, item.id));
            if ui.is_rect_visible(cover.expand(16.)) {
                let r = ui
                    .interact(cover, id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let hover = ui
                    .ctx()
                    .animate_bool_with_time(id.with("raise"), r.hovered(), 0.2);
                let down = ui.ctx().animate_bool_with_time(
                    id.with("down"),
                    r.is_pointer_button_down_on(),
                    0.1,
                );
                let img = cover.translate(vec2(0., -2. * hover + down));
                let radius = if artist { (side * 0.5) as u8 } else { 0 };
                shadow(ui, img, radius, hover);
                let image = sized_image(&item.image, "450y450");
                if artist {
                    ui.painter().rect_filled(img, radius, HOVER);
                    let loaded = image.starts_with("https://").then(|| {
                        egui::Image::new(image)
                            .fit_to_exact_size(img.size())
                            .load_for_size(ui.ctx(), img.size())
                    });
                    match loaded {
                        Some(Ok(egui::load::TexturePoll::Ready { texture })) => {
                            let uv = cover_uv(texture.size, img.size());
                            egui::Image::new(texture)
                                .uv(uv)
                                .corner_radius(radius)
                                .paint_at(ui, img);
                        }
                        Some(Ok(egui::load::TexturePoll::Pending { .. })) => (),
                        _ => {
                            ui.painter().text(
                                img.center(),
                                Align2::CENTER_CENTER,
                                crate::nfc(&item.title).chars().next().unwrap_or_default(),
                                heavy(4. * u),
                                MUTED,
                            );
                        }
                    }
                } else {
                    art(ui, img, &image, "");
                }
                ui.painter().rect_stroke(
                    img,
                    radius,
                    Stroke::new(1_f32, Color32::from_black_alpha(10)),
                    StrokeKind::Inside,
                );
                if r.clicked() {
                    selected = Some(item.clone());
                }
            }
            let title = cover.translate(vec2(0., side + if artist { 15. } else { 5. }));
            let (y, clicked) = card_caption(
                ui,
                id.with("title"),
                &item.title,
                title,
                1.5 * u,
                artist,
                false,
            );
            if clicked {
                selected = Some(item.clone());
            }
            bottom = bottom.max(y);
            if item.kind == Kind::Album && !item.subtitle.is_empty() {
                let byline = Rect::from_min_size(pos2(cover.left(), y + 5.), cover.size());
                let (end, clicked) = card_caption(
                    ui,
                    id.with("artist"),
                    &item.subtitle,
                    byline,
                    1.2 * u,
                    false,
                    true,
                );
                bottom = bottom.max(end);
                if clicked && item.artist != 0 {
                    selected = Some(Card::new(Kind::Artist, item.artist, &item.subtitle));
                }
            }
        }
        ui.allocate_space(vec2(ui.available_width(), bottom - origin.y));
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carousel_wraps_in_both_directions_and_can_reverse_midway() {
        let mut banner = Carousel {
            slide: 3,
            ..Default::default()
        };
        banner.advance(4, 1., true);
        assert_eq!(banner.slide, 0);
        assert_eq!(banner.position(1., true), -1.);
        let halfway = banner.position(1.4, true);
        assert!((-1.0..0.0).contains(&halfway));
        banner.select(halfway, -1, 4, 1.4);
        assert!((banner.position(1.4, true) - (4. + halfway)).abs() < 0.001);
        assert_eq!(banner.position(2.3, true), 3.);
        assert_eq!(banner.next, 4.4);
    }

    #[test]
    fn song_banner_routes_to_its_album_and_keeps_the_song_for_playback() {
        let data = json!({"songs":[{"id":52,"name":"歌曲","dt":89520,
            "ar":[{"name":"甲"},{"name":"乙"}],"al":{"id":38,"name":"专辑"}}]});
        let info = BannerInfo::parse(&data, Kind::Song, 52).unwrap();
        assert_eq!(info.subtitle, "甲 / 乙");
        assert_eq!(info.songs[0].id, "52");
        assert!(info.meta.contains(&("时长", "01:30".into())));
        let album = info.route.unwrap();
        assert_eq!((album.kind, album.id), (Kind::Album, 38));
    }

    #[test]
    fn artist_hot_songs_are_not_offered_as_an_album_or_playlist() {
        let data = json!({"artist":{"id":17,"name":"歌手","alias":["别名"]},
            "hotSongs":[{"id":99,"name":"单曲"}]});
        let info = BannerInfo::parse(&data, Kind::Artist, 17).unwrap();
        assert!(info.songs.is_empty());
        assert_eq!(info.subtitle, "别名");
        assert_eq!(info.route.unwrap().kind, Kind::Artist);
    }
}
