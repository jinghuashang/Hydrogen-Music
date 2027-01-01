use super::{player_icons::Icon, *};
use egui::{
    emath::GuiRounding, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, Vec2,
};
use theme::*;

const NAV: [(Page, &str); 7] = [
    (Page::Home, "首页"),
    (Page::Charts, "排行"),
    (Page::Cloud, "云盘"),
    (Page::Fm, "心动"),
    (Page::Room, "一起听"),
    (Page::Recognize, "听歌识曲"),
    (Page::Library, "我的音乐"),
];

impl App {
    pub(super) fn render(&mut self, ctx: &Context) {
        self.finish_queue_clear(ctx);
        let launch = self.route.launch(ctx);
        let has_song = self.profile.queue.current().is_some();
        if !has_song {
            self.queue_open = false;
            if self.page == Page::Lyrics {
                self.go_back();
            }
        }
        let frame = self.motion.frame(
            ctx,
            has_song,
            self.lines.is_empty() || self.profile.hide_original,
        );
        let player = self.page == Page::Lyrics;
        let browse = if player {
            self.motion.browse
        } else {
            Some(self.page)
        };
        let dock =
            has_song && browse.is_some_and(|p| !matches!(p, Page::Fm | Page::Room | Page::Video));
        let queue_was_open = self.queue_open;
        let screen = ctx.content_rect();
        let sheet = frame.sheet(screen);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let background_start = motion::start(ui);
                if launch < 1. {
                    ui.painter()
                        .rect_filled(screen, 0., Color32::from_rgb(222, 235, 239));
                }
                if frame.slide < 1. {
                    backdrop(ui, screen);
                }
                if frame.slide > 0. {
                    backdrop(ui, sheet);
                    self.now_playing.video_active = player && self.paint_background(ui, sheet);
                    if !self.now_playing.video_active {
                        self.now_playing.cinema = false;
                        self.player_background(ui, sheet);
                    } else if !self.now_playing.cinema {
                        ui.painter()
                            .rect_filled(sheet, 0., Color32::from_white_alpha(138));
                    }
                    if self.now_playing.cinema {
                        self.window_controls(ui, screen);
                        self.video_caption(ui, screen);
                        return;
                    }
                }
                if self.page == Page::Video && self.video.fullscreen() {
                    self.video_view(&mut region(ui, screen, ("content", Page::Video)));
                    return;
                }
                motion::startup(ui, background_start, screen, launch);
                self.shell_view(ui, screen, browse, frame, dock, launch);
                if frame.slide > 0. && has_song {
                    let bounds =
                        Rect::from_min_max(sheet.min + vec2(45., 78.), sheet.max - vec2(45., 44.));
                    let mut body = region(ui, bounds, ("content", Page::Lyrics));
                    if !player {
                        body.disable();
                        body.set_opacity(1.);
                    }
                    self.lyrics_view(&mut body, frame);
                }
            });
        if dock && frame.slide < 1. {
            egui::Area::new("music-widget".into())
                .anchor(Align2::CENTER_BOTTOM, vec2(0., -35. + 105. * frame.slide))
                .order(egui::Order::Middle)
                .constrain(false)
                .interactable(!player)
                .movable(false)
                .fade_in(false)
                .default_size(vec2(680., 68.))
                .show(ctx, |ui| {
                    if player {
                        ui.disable();
                        ui.set_opacity(1.);
                    }
                    self.dock(ui);
                });
        }
        let open = self.queue_open && has_song;
        let amount = ctx.animate_bool_with_time_and_easing("queue-height".into(), open, 0.3, |t| {
            motion::ease(t, [0.19, 0.8, 0.49, 0.99])
        });
        if has_song && amount > 0. && (open || frame.slide == 0. || frame.slide == 1.) {
            let bottom = if player {
                let panel = Self::player_panel_rect(screen);
                let x = if panel.right() + 370. <= screen.right() {
                    panel.right() + 60.
                } else {
                    panel.left() - 370.
                };
                pos2(
                    x.clamp(screen.left(), screen.right() - 310.),
                    panel.bottom(),
                )
            } else if dock {
                screen.center_bottom() + vec2(30., -110.)
            } else {
                screen.max - vec2(355., 60.)
            };
            let size = vec2(310., 450.);
            let visible = vec2(size.x, size.y * amount);
            let top = bottom - vec2(0., visible.y);
            egui::Area::new("queue-widget".into())
                .order(egui::Order::Foreground)
                .fixed_pos(top)
                .movable(false)
                .fade_in(false)
                .constrain(false)
                .interactable(open)
                .default_size(visible)
                .show(ctx, |ui| {
                    ui.set_min_size(visible);
                    let bounds = Rect::from_min_size(top, size);
                    ui.shrink_clip_rect(Rect::from_min_size(top, visible));
                    ui.painter().rect_filled(bounds, 0., PAPER);
                    let mut body = region(ui, bounds, "queue");
                    if !open {
                        body.disable();
                        body.set_opacity(1.);
                    }
                    self.queue_view(&mut body);
                });
            if queue_was_open
                && ctx.input(|i| {
                    i.pointer.any_click()
                        && i.pointer.interact_pos().is_some_and(|p| {
                            if Rect::from_min_size(top, visible).contains(p) {
                                return false;
                            }
                            // 原版在侧栏或迷你条的播放/功能区内操作时不收起队列。
                            if player {
                                let panel = Self::player_panel_rect(screen);
                                return !Rect::from_min_max(
                                    panel.right_top(),
                                    panel.max + vec2(50., 0.),
                                )
                                .contains(p);
                            }
                            if dock {
                                let q = p - (screen.center_bottom() - vec2(340., 67.5));
                                return q.y.abs() > 15.
                                    || !((202. ..=330.).contains(&q.x)
                                        || (469. ..=680.).contains(&q.x));
                            }
                            true
                        })
                })
            {
                self.queue_open = false;
            }
        }
        self.floating_video(ctx);
        self.background_editor(ctx);
        self.show_dialogs(ctx);
    }
    fn window_controls(&mut self, ui: &mut Ui, screen: Rect) {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if !maximized {
            resize_edges(ui, screen);
        }
        let drag_region = Rect::from_min_max(
            screen.min + vec2(5., 5.),
            screen.right_top() + vec2(-148., 36.),
        );
        let drag = ui.interact(
            drag_region,
            ui.id().with("move-window"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            self.ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            self.ctx
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        for (i, (label, command)) in [
            ("最小化", ViewportCommand::Minimized(true)),
            ("最大化 / 还原", ViewportCommand::Maximized(!maximized)),
            ("关闭", ViewportCommand::Close),
        ]
        .into_iter()
        .enumerate()
        {
            let center = screen.right_top() + vec2(-123. + 43.3 * i as f32, 32.);
            let r = hit(ui, Rect::from_center_size(center, Vec2::splat(38.)), label);
            let hover = ui.ctx().animate_bool_with_time_and_easing(
                r.id.with("hover"),
                r.hovered(),
                0.3,
                motion::css,
            );
            let stroke = Stroke::new(
                1.4_f32,
                Color32::from_black_alpha((128. + 127. * hover) as u8),
            );
            let rect = Rect::from_center_size(center, Vec2::splat(13. * press_scale(&r)));
            match i {
                0 => {
                    ui.painter().hline(rect.x_range(), center.y, stroke);
                }
                1 => {
                    ui.painter()
                        .rect_stroke(rect, 0., stroke, egui::StrokeKind::Inside);
                }
                _ => {
                    ui.painter().line_segment([rect.min, rect.max], stroke);
                    ui.painter()
                        .line_segment([rect.right_top(), rect.left_bottom()], stroke);
                }
            }
            if r.clicked() {
                if i == 2 && self.profile.tray_close && self.shell.has_tray() {
                    self.ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                } else {
                    self.ctx.send_viewport_cmd(command);
                }
            }
        }
    }
    fn shell_view(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        browse: Option<Page>,
        frame: motion::Frame,
        dock: bool,
        launch: f32,
    ) {
        self.window_controls(ui, screen);
        let brand = ui.painter().text(
            screen.min + vec2(45., 39.),
            Align2::LEFT_CENTER,
            "Hydrogen",
            display(28.),
            Color32::from_gray(26),
        );
        if hit(
            ui,
            brand,
            if self.page == Page::Lyrics {
                "退出播放器"
            } else {
                "首页"
            },
        )
        .clicked()
        {
            if self.page == Page::Lyrics {
                self.go_back();
            } else {
                self.go(Page::Home);
            }
        }
        let in_player = self.page == Page::Lyrics;
        let gap = if screen.width() <= 1180. { 26. } else { 40. };
        let mut width = -gap;
        for (i, (_, label)) in NAV.iter().enumerate() {
            if self.visible_tab(i) {
                width += label.chars().count() as f32 * 18. + gap;
            }
        }
        width = width.max(0.);
        let inline = brand.right() + 214.;
        let limit = screen.right() - 190.;
        let stacked = brand.right() + 16. + width > limit;
        let compact = !stacked && inline + width > limit;
        let search = if !in_player && compact {
            brand.left_bottom() + vec2(0., 9.)
        } else {
            pos2(brand.right() + 30., 32.)
        };
        self.search_box(ui, search, !in_player && compact);
        let first = motion::start(ui);
        let Some(page) = browse else {
            motion::startup(ui, first, screen, launch);
            return;
        };
        if frame.retreat >= 1. {
            motion::startup(ui, first, screen, launch);
            return;
        }
        let mut left = screen.center().x - width * 0.5;
        if !stacked {
            left = left
                .max(if compact { brand.right() + 16. } else { inline })
                .min(limit - width);
        }
        let y = screen.top() + if stacked { 79. } else { 43. };
        let top = if stacked {
            113.
        } else if compact {
            94.
        } else {
            76.
        };
        let mut base = region(ui, screen, "browse");
        let exposed = Rect::from_min_max(screen.min, frame.sheet(screen).right_top());
        motion::zoom(
            &mut base,
            screen,
            1. - 0.1 * frame.retreat,
            1. - frame.retreat,
            exposed,
            |ui| {
                self.nav_tabs(ui, page, left, gap, y);
                let page = if in_player { page } else { self.page };
                let vh = screen.height() * 0.01;
                let bottom = match page {
                    Page::Home
                    | Page::Search
                    | Page::Settings
                    | Page::Video
                    | Page::Comments
                    | Page::Lyrics => 0.,
                    Page::Charts => 120.,
                    Page::Account | Page::Cloud | Page::Recognize => 110.,
                    Page::Library | Page::Downloads => {
                        if dock {
                            110.
                        } else {
                            0.
                        }
                    }
                    Page::Detail => 22. + if dock { 110. } else { 0. },
                    Page::Fm | Page::Room => 2.6 * vh,
                };
                let bounds =
                    Rect::from_min_max(screen.min + vec2(45., top), screen.max - vec2(45., bottom));
                if ui.is_rect_visible(bounds) {
                    let mut content = region(ui, bounds, ("content", page));
                    if in_player || frame.retreat > 0. {
                        self.browse_content(&mut content, page);
                    } else if self.route.before(&content) {
                        let first = motion::start(&content);
                        if matches!(page, Page::Fm | Page::Comments | Page::Account) {
                            motion::cascade(&mut content, 0, |ui| self.browse_content(ui, page));
                        } else {
                            self.browse_content(&mut content, page);
                        }
                        self.route.after(&content, page, first);
                    }
                }
            },
        );
        motion::startup(ui, first, screen, launch);
    }

    fn browse_content(&mut self, ui: &mut Ui, page: Page) {
        match page {
            Page::Home if self.profile.navigation[0] => self.home_view(ui),
            Page::Home | Page::Library | Page::Downloads => self.library_view(ui),
            Page::Search => self.search_view(ui),
            Page::Detail => self.detail_view(ui),
            Page::Charts => self.charts_view(ui),
            Page::Cloud => self.cloud_view(ui),
            Page::Room => self.room_view(ui),
            Page::Fm => self.heartbeat(ui),
            Page::Recognize => self.recognition_view(ui),
            Page::Account => self.account_view(ui),
            Page::Settings => self.settings_view(ui),
            Page::Comments => self.comments_view(ui),
            Page::Video if self.page == Page::Video => self.video_view(ui),
            Page::Video | Page::Lyrics => (),
        }
    }
    fn visible_tab(&self, index: usize) -> bool {
        let nav = &self.profile.navigation;
        nav.get(index)
            .copied()
            .unwrap_or(nav[0] || nav[2] || nav[5])
    }

    fn nav_tabs(&mut self, ui: &mut Ui, page: Page, mut left: f32, gap: f32, y: f32) {
        let active = match page {
            Page::Detail | Page::Downloads | Page::Account => Page::Library,
            p => p,
        };
        for (i, (page, label)) in NAV.into_iter().enumerate() {
            if !self.visible_tab(i) {
                continue;
            }
            let w = label.chars().count() as f32 * 18.;
            let rect = Rect::from_min_size(pos2(left, y - 14.), vec2(w, 28.));
            let r = hit(ui, rect.expand2(vec2(5., 1.)), "");
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(18.),
                if page == active || r.hovered() {
                    INK
                } else {
                    Color32::from_gray(53)
                },
            );
            if page == active {
                let x = self.ctx.animate_value_with_time(
                    ui.id().with("nav-left"),
                    left + w * 0.375,
                    0.3,
                );
                let size =
                    self.ctx
                        .animate_value_with_time(ui.id().with("nav-width"), w * 0.25, 0.3);
                ui.painter()
                    .hline(x..=x + size, y + 13., Stroke::new(2_f32, INK));
            }
            if r.clicked() {
                match self.destination(page) {
                    Page::Fm
                        if !self.fm || self.now_playing.local_radio && self.account.uid != 0 =>
                    {
                        self.request_fm()
                    }
                    Page::Cloud => {
                        self.go(page);
                        self.browse_page(page);
                    }
                    Page::Library if self.library_entry() == Page::Account => {
                        self.go(Page::Account)
                    }
                    Page::Library => self.open_library(),
                    next => self.go(next),
                }
            }
            if page == Page::Fm
                && (!self.library.is_empty() || self.profile.queue.tracks.iter().any(Track::local))
            {
                r.context_menu(|ui| {
                    if ui.button("播放本地心动").clicked() {
                        ui.close();
                        self.start_local_radio();
                        self.go(Page::Fm);
                    }
                });
            }
            left += w + gap;
        }
        let center = pos2(
            if self.profile.navigation.iter().all(|&v| !v) {
                377.5
            } else {
                left - gap + 22.5
            },
            y,
        );
        let avatar = Rect::from_center_size(center, Vec2::splat(25.));
        let r = hit(
            ui,
            avatar.expand(3.),
            if self.account.uid == 0 {
                "账号与设置"
            } else {
                &self.account.name
            },
        );
        if self.account.avatar.is_empty() {
            ui.painter()
                .circle_filled(center - vec2(0., 4.), 5.2, Color32::from_gray(44));
            ui.painter().add(egui::Shape::convex_polygon(
                (0..=14)
                    .map(|i| {
                        let a = std::f32::consts::PI * i as f32 / 14.;
                        center + vec2(9. * a.cos(), 8. - 7. * a.sin())
                    })
                    .collect(),
                Color32::from_gray(44),
                Stroke::NONE,
            ));
        } else {
            egui::Image::new(home::sized_image(&self.account.avatar, "100y100"))
                .corner_radius(13)
                .paint_at(ui, avatar);
        }
        ui.painter().circle_stroke(
            center,
            12.5,
            Stroke::new(1_f32, Color32::from_black_alpha(153)),
        );
        let hover = ui.ctx().animate_bool_with_time_and_easing(
            r.id.with("hover"),
            r.hovered(),
            0.15,
            motion::css,
        );
        ui.painter()
            .circle_filled(center, 12.5, Color32::from_black_alpha((77. * hover) as u8));
        if r.clicked() {
            self.avatar_open = !self.avatar_open;
        }
        let t = motion::css(ui.ctx().animate_bool_with_time(
            r.id.with("options"),
            self.avatar_open,
            0.2,
        ));
        if t <= 0. {
            return;
        }
        let menu = Rect::from_min_size(avatar.min + vec2(-32.5, 35.), vec2(100., 96. * t));
        egui::Area::new("account-menu".into())
            .order(egui::Order::Foreground)
            .movable(false)
            .fade_in(false)
            .fixed_pos(menu.min)
            .default_size(menu.size())
            .interactable(self.avatar_open)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(menu.size());
                ui.shrink_clip_rect(menu);
                dialogs::halftone(ui, menu, 20, 120.);
                for (index, label) in ["设置", "退出登录"].into_iter().enumerate() {
                    let row = Rect::from_min_size(
                        menu.min + vec2(0., 12. * t + index as f32 * 36.),
                        vec2(100., 36.),
                    );
                    let response = hit(ui, row, "");
                    let hover = ui.ctx().animate_bool_with_time_and_easing(
                        response.id.with("hover"),
                        response.hovered(),
                        0.2,
                        motion::css,
                    );
                    let press = 0.5 + 0.5 * press_scale(&response);
                    let row = Rect::from_center_size(row.center(), row.size() * press);
                    ui.painter().rect_filled(
                        row,
                        0.,
                        Color32::from_rgba_unmultiplied(53, 53, 53, (179. * hover) as u8),
                    );
                    ui.painter().text(
                        row.left_center() + vec2(14., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(14. * press),
                        Color32::WHITE,
                    );
                    if response.clicked() && self.avatar_open {
                        self.avatar_open = false;
                        if index == 0 {
                            self.go(Page::Settings);
                        } else if self.account.uid == 0 {
                            self.notify("您已退出账号");
                        } else {
                            self.log_out();
                        }
                    }
                }
                dialogs::dots(ui, menu.shrink(6.), 4., Color32::WHITE);
            });
        if !r.clicked()
            && ui.input(|i| {
                i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p))
            })
        {
            self.avatar_open = false;
        }
    }
    pub(super) fn current_art(&self, ui: &Ui, rect: Rect) {
        if let Some(image) = &self.artwork {
            ui.painter().image(
                image.id(),
                rect,
                cover_uv(image.size_vec2(), rect.size()),
                Color32::WHITE,
            );
        } else if self.now_playing.cover_job.is_some() {
            ui.painter().rect_filled(rect, 0., HOVER);
        } else {
            art(
                ui,
                rect,
                self.profile.queue.current().map_or("", |s| &s.cover),
                "HYDROGEN",
            );
        }
    }
    fn dock(&mut self, ui: &mut Ui) {
        let (_, area) = ui.allocate_space(vec2(680., 68.));
        let base = Rect::from_min_max(area.min + vec2(0., 3.), area.max);
        ui.painter().rect_filled(base, 0., PAPER);
        ui.painter().circle_filled(
            base.right_top() + vec2(-8.5, 8.5),
            2.5,
            Color32::from_black_alpha(65),
        );
        let x = base.left();
        let y = base.center().y;
        let cover = Rect::from_center_size(pos2(x + 39.5, y), Vec2::splat(45.));
        self.current_art(ui, cover);
        let open = hit(ui, cover, "打开播放器");
        ui.painter().rect_stroke(
            cover,
            0.,
            Stroke::new(0.5_f32, Color32::from_black_alpha(26)),
            egui::StrokeKind::Inside,
        );
        let mask = ui.ctx().animate_bool_with_time_and_easing(
            open.id.with("mask"),
            open.hovered(),
            0.2,
            motion::css,
        );
        let arrow = ui.ctx().animate_bool_with_time_and_easing(
            open.id.with("arrow"),
            open.hovered(),
            0.2,
            |t| motion::ease(t, [0., 1.06, 0.77, 0.99]),
        );
        if mask > 0. {
            let p = ui.painter().with_clip_rect(cover.intersect(ui.clip_rect()));
            p.rect_filled(cover, 0., Color32::from_black_alpha((128. * mask) as u8));
            let mut clipped = region(ui, cover, "widget-arrow");
            clipped.set_clip_rect(p.clip_rect());
            Icon::Expand.paint(
                &clipped,
                cover.center() + vec2(0., cover.height() * 0.7 * (1. - arrow)),
                18.,
                Color32::WHITE,
            );
        }
        let Some(track) = self.profile.queue.current() else {
            return;
        };
        let title = Rect::from_min_size(pos2(x + 70., y - 18.), vec2(150., 21.));
        label_at(ui, title, &track.title, 14., INK, Align2::LEFT_CENTER);
        let a = super::lists::artist_line(
            ui,
            Rect::from_min_size(pos2(x + 70., y + 3.), vec2(150., 16.)),
            track,
            10.,
            Color32::from_gray(131),
        );
        if let Some(a) = a {
            self.artist_from_track(&track.clone(), a);
        }
        if open.clicked() {
            self.go(Page::Lyrics);
        }
        let show_like = self.account.likes.is_some();
        let volume_x = x + if show_like { 389. } else { 390. };
        self.transport_at(
            ui,
            Rect::from_center_size(pos2(volume_x - 123., y), vec2(105., 28.)),
            20.,
        );
        self.volume_at(
            ui,
            Rect::from_center_size(pos2(volume_x, y), vec2(120., 7.)),
            false,
        );
        self.playback_actions(
            ui,
            pos2(x + if show_like { 647. } else { 606. }, y),
            20.,
            false,
        );
        self.seek_at(
            ui,
            Rect::from_min_max(base.min - vec2(0., 2.5), base.right_top()),
            true,
        );
    }
    pub(super) fn transport_at(&mut self, ui: &mut Ui, rect: Rect, icon_size: f32) {
        let playing = self.player.playing();
        let loading = self.fetching.is_some();
        for (i, label) in [
            "上一首",
            if playing {
                "暂停"
            } else if loading {
                "取消加载"
            } else {
                "播放"
            },
            "下一首",
        ]
        .into_iter()
        .enumerate()
        {
            let center = rect.left_center() + vec2(rect.width() * (i as f32 + 0.5) / 3., 0.);
            let disabled = i == 0 && self.fm && self.profile.queue.index == 0;
            let r = (!disabled).then(|| {
                hit(
                    ui,
                    Rect::from_center_size(
                        center,
                        vec2((icon_size * 1.5).min(rect.width() / 3.), rect.height()),
                    ),
                    label,
                )
            });
            let s = icon_size * r.as_ref().map_or(1., press_scale);
            let color = if disabled {
                Color32::from_black_alpha(65)
            } else {
                INK
            };
            let icon = match i {
                0 => Icon::Previous,
                2 => Icon::Next,
                _ if playing => Icon::Pause,
                _ => Icon::Play,
            };
            icon.paint(ui, center, s, color);
            if r.is_some_and(|r| r.clicked()) {
                match i {
                    0 => self.previous(),
                    1 => self.toggle(),
                    _ => self.skip(false),
                }
            }
        }
    }
    // 两处功能区从队列按钮反向排列。顺序与可见性由同一处决定，不给隐藏项留空位。
    pub(super) fn playback_actions(
        &mut self,
        ui: &mut Ui,
        queue: egui::Pos2,
        size: f32,
        full: bool,
    ) -> egui::Pos2 {
        let Some(track) = self.profile.queue.current() else {
            return queue;
        };
        let local = track.local();
        let liked = self.account.likes.is_some().then(|| self.liked(track));
        let step = if full {
            vec2(0., -2.2 * size)
        } else {
            vec2(-42., 0.)
        };
        let mut at = queue;
        let mut next = || {
            let button = at;
            at += step;
            button
        };
        if Icon::Queue.button(ui, next(), size, "当前播放", INK, full) {
            self.queue_open = !self.queue_open;
        }
        let lyrics = next();
        let r = hit(
            ui,
            Rect::from_center_size(lyrics, Vec2::splat(size)),
            "桌面歌词",
        );
        let active = ui.ctx().animate_bool_with_time_and_easing(
            r.id.with("lyrics"),
            self.profile.overlay || r.hovered(),
            0.2,
            motion::css,
        );
        ui.painter().text(
            lyrics,
            Align2::CENTER_CENTER,
            "词",
            FontId::proportional(if full { size * 0.64 } else { 17. }),
            Color32::from_black_alpha((166. + 89. * active) as u8),
        );
        if r.clicked() {
            self.control(Action::Lyrics);
        }
        let mode = self.profile.queue.mode;
        if Icon::mode(mode).button(ui, next(), size, mode.label(), INK, full) {
            self.control(Action::Mode);
        }
        if Icon::Album.button(ui, next(), size, "查看专辑", INK, full) && !local {
            if let Some(track) = self.profile.queue.current().cloned() {
                self.open_album(&track);
            }
        }
        if full && Icon::Download.button(ui, next(), size, "下载歌曲", INK, full) && !local {
            if let Some(track) = self.profile.queue.current().cloned() {
                self.download([track]);
            }
        }
        if let Some(liked) = liked {
            let (icon, title, color) = Icon::heart(liked);
            if icon.button(ui, next(), size, title, color, full) {
                if let Some(track) = self.profile.queue.current().cloned() {
                    self.like(track);
                }
            }
        }
        at
    }
    pub(super) fn volume_at(&mut self, ui: &mut Ui, bar: Rect, label_below: bool) {
        let id = ui.next_auto_id();
        ui.skip_ahead_auto_ids(1);
        let r = ui.interact(bar.expand2(vec2(0., 5.)), id, Sense::click_and_drag());
        if r.clicked()
            || r.dragged_by(egui::PointerButton::Primary)
            || r.drag_stopped_by(egui::PointerButton::Primary)
        {
            if let Some(p) = r.interact_pointer_pos() {
                self.adjust_volume(
                    ((p.x - bar.left()) / bar.width()).clamp(0., 1.) - self.profile.volume,
                );
            }
        }
        if r.secondary_clicked() {
            self.muted = !self.muted;
            self.player
                .set_volume(if self.muted { 0. } else { self.profile.volume });
        }
        let volume = if self.muted { 0. } else { self.profile.volume };
        paint_bar(ui, bar, volume);
        let size = if label_below {
            ui.ctx().content_rect().height() * 0.015
        } else {
            8.
        };
        let pos = if label_below {
            bar.left_bottom() + vec2(0., 1.)
        } else {
            bar.left_top() - vec2(0., size + 2.)
        };
        let font = if label_below { digits(size) } else { geo(size) };
        let label = ui.painter().text(
            pos,
            Align2::LEFT_TOP,
            "VOLUME",
            font.clone(),
            if label_below { INK } else { MUTED },
        );
        let x = if label_below {
            bar.right()
        } else {
            label.right() + 6.
        };
        ui.painter().text(
            pos2(x, pos.y),
            if label_below {
                Align2::RIGHT_TOP
            } else {
                Align2::LEFT_TOP
            },
            format!("{:.0}", volume * 100.),
            font,
            INK,
        );
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("音量 · 右键静音");
    }
    pub(super) fn seek_at(&mut self, ui: &mut Ui, bar: Rect, mini: bool) {
        let duration = self.duration();
        let id = ui.next_auto_id();
        ui.skip_ahead_auto_ids(1);
        // 迷你条是 8px 的悬停容器，展开后露出的轨道也可继续拖动。
        let area = if mini {
            let expanded = ui
                .ctx()
                .read_response(id)
                .is_some_and(|r| r.hovered() || r.dragged());
            Rect::from_min_size(bar.min, vec2(bar.width(), if expanded { 13. } else { 8. }))
        } else {
            bar
        };
        let r = ui
            .interact(area, id, Sense::click_and_drag())
            .on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
        if duration > 0
            && !self.loaded.is_empty()
            && (r.clicked()
                || r.dragged_by(egui::PointerButton::Primary)
                || r.drag_stopped_by(egui::PointerButton::Primary))
        {
            if let Some(p) = r.interact_pointer_pos() {
                self.pending_seek = Some(
                    (((p.x - bar.left()) / bar.width()).clamp(0., 1.) * duration as f32) as u64,
                );
            }
            if r.clicked() || r.drag_stopped() {
                if let Some(pos) = self.pending_seek.take() {
                    self.seek(pos);
                }
            }
        }
        let pos = self.pending_seek.unwrap_or_else(|| self.player.position());
        let value = (pos as f32 / duration.max(1) as f32).clamp(0., 1.);
        if mini {
            let factor = ui.ctx().animate_bool_with_time_and_easing(
                id.with("expand"),
                r.hovered() || r.dragged(),
                0.2,
                motion::css,
            );
            let rail = Rect::from_min_size(
                bar.min,
                vec2(bar.width(), bar.height() + (13. - bar.height()) * factor),
            )
            .round_to_pixels(ui.pixels_per_point());
            ui.painter().rect_filled(rail, 0., Color32::from_gray(223));
            let fill = Rect::from_min_size(rail.min, vec2(rail.width() * value, rail.height()));
            ui.painter().rect_filled(fill, 0., INK);
            if factor > 0. {
                let time = format!("{} / {}", clock(pos), clock(duration));
                let at = rail.left_center() + vec2(2., 0.);
                let p = ui.painter().with_clip_rect(rail.intersect(ui.clip_rect()));
                p.text(
                    at,
                    Align2::LEFT_CENTER,
                    &time,
                    digits(9.),
                    INK.gamma_multiply(factor),
                );
                p.with_clip_rect(fill.intersect(ui.clip_rect())).text(
                    at,
                    Align2::LEFT_CENTER,
                    time,
                    digits(9.),
                    Color32::WHITE.gamma_multiply(factor),
                );
            }
        } else {
            let size = ui.ctx().content_rect().height() * 0.015;
            ui.painter().text(
                bar.left_top() - vec2(0., 1.),
                Align2::LEFT_BOTTOM,
                clock(pos),
                digits(size),
                INK,
            );
            ui.painter().text(
                bar.right_top() - vec2(0., 1.),
                Align2::RIGHT_BOTTOM,
                clock(duration),
                digits(size),
                INK,
            );
            paint_bar(ui, bar, value);
        }
    }
}

fn resize_edges(ui: &Ui, screen: Rect) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let x = if p.x - screen.left() < 5. {
        -1
    } else if screen.right() - p.x < 5. {
        1
    } else {
        0
    };
    let y = if p.y - screen.top() < 5. {
        -1
    } else if screen.bottom() - p.y < 5. {
        1
    } else {
        0
    };
    let (direction, cursor) = match (x, y) {
        (-1, -1) => (D::NorthWest, C::ResizeNwSe),
        (1, -1) => (D::NorthEast, C::ResizeNeSw),
        (-1, 1) => (D::SouthWest, C::ResizeNeSw),
        (1, 1) => (D::SouthEast, C::ResizeNwSe),
        (-1, 0) => (D::West, C::ResizeHorizontal),
        (1, 0) => (D::East, C::ResizeHorizontal),
        (0, -1) => (D::North, C::ResizeVertical),
        (0, 1) => (D::South, C::ResizeVertical),
        _ => return,
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}
fn paint_bar(ui: &Ui, r: Rect, value: f32) {
    // 原版用外扩 0.5px 的阴影，不挤占轨道或改变进度的起止位置。
    let r = r.round_to_pixels(ui.pixels_per_point());
    ui.painter()
        .rect_stroke(r, 0., Stroke::new(0.5_f32, INK), egui::StrokeKind::Outside);
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, vec2(r.width() * value.clamp(0., 1.), r.height())),
        0.,
        INK,
    );
}
