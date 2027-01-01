mod blur;
mod cover;

use super::player_icons::Icon;
use super::{lists::artist_line, theme::*, *};
use crate::lyrics;
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use egui_phosphor::regular as icons;

#[derive(Default)]
pub(super) struct NowPlaying {
    pub(super) backdrop: Option<playback::Backdrop>,
    pub(super) cover_job: Option<tokio::task::AbortHandle>,
    pub(super) trial_ms: Option<std::ops::Range<u64>>,
    pub(super) detail: bool,
    pub(super) cinema: bool,
    pub(super) video_active: bool,
    pub(super) loading_words: bool,
    pub(super) local_radio: bool,
    pub(super) discarding: Option<u64>,
    pub(super) preview: RadioPreview,
    restored: bool,
    has_translation: bool,
    has_roma: bool,
    tilt: Tilt,
    radio_tilt: Tilt,
    follow: Follow,
    radio_follow: Follow,
    blur: blur::Blur,
    video_frost: Option<egui::TextureHandle>,
    radio_hide_translation: bool,
    radio_hide_roma: bool,
    cinema_started: f64,
    tools_started: Option<f64>,
    pub(super) changed_at: Option<f64>,
    pub(super) old_cover: Option<egui::TextureHandle>,
    pub(super) old_title: String,
    pub(super) displayed_title: String,
    pub(super) fm_advance_pending: bool,
    pub(super) prefetch: Option<playback::Prefetch>,
    pub(super) listening: Option<playback::Listening>,
    pub(super) failures: usize,
    pub(super) failed_at: Option<u64>,
    pub(super) queue_finished: bool,
    pub(super) lookups: std::collections::VecDeque<(String, Instant)>,
    radio_seek: Option<u64>,
    sleep_menu: bool,
}

#[derive(Default)]
pub(super) struct RadioPreview {
    pub(super) id: String,
    pub(super) serial: u64,
    pub(super) epoch: u64,
    pub(super) songs: Vec<Track>,
    pub(super) lines: Vec<Line>,
    pub(super) cover: Option<egui::TextureHandle>,
    pub(super) backdrop: Option<playback::Backdrop>,
    pub(super) loading: bool,
    pub(super) error: String,
}

impl NowPlaying {
    pub(super) fn track_changed(&mut self) {
        if let Some(job) = self.cover_job.take() {
            job.abort();
        }
        self.backdrop = None;
        self.trial_ms = None;
        self.loading_words = false;
        self.restored = false;
        self.radio_seek = None;
        self.discarding = None;
        self.words_changed(&[]);
    }

    pub(super) fn words_changed(&mut self, lines: &[Line]) {
        self.has_translation = lines.iter().any(|line| !line.translation.is_empty());
        self.has_roma = lines.iter().any(|line| !line.romanization.is_empty());
        self.follow = Follow::default();
        self.radio_follow = Follow::default();
    }
}

#[derive(Default)]
struct Tilt {
    axis: Vec2,
    zoom: f32,
    from: Vec2,
    start_zoom: f32,
    target: Vec2,
    target_zoom: f32,
    started: f64,
}

impl Tilt {
    fn update(&mut self, ui: &Ui, response: &Response, video: bool) {
        let now = ui.input(|i| i.time);
        let mut target = Vec2::ZERO;
        let mut zoom = 0.;
        if let Some(pos) = response.hover_pos() {
            if video {
                zoom = -0.05;
            } else {
                target = (pos - response.rect.center()) / (response.rect.width() * 0.5);
                zoom = if response.is_pointer_button_down_on() {
                    0.045
                } else {
                    0.015
                };
            }
        }
        let (duration, curve) = if self.target_zoom == 0. && !video {
            (0.56, [0.34, 1.56, 0.64, 1.])
        } else {
            (0.16, [0.3, 0.79, 0.55, 0.99])
        };
        // 先采样上一次动画，再从实际姿态转向新落点，连续移动时也不会重置为平面。
        let t = motion::ease(((now - self.started) / duration) as f32, curve);
        self.axis = self.from + (self.target - self.from) * t;
        self.zoom = self.start_zoom + (self.target_zoom - self.start_zoom) * t;
        if target != self.target || zoom != self.target_zoom {
            self.from = self.axis;
            self.start_zoom = self.zoom;
            self.started = now;
            self.target = target;
            self.target_zoom = zoom;
        }
        if now < self.started + duration {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    pub(super) fn video_caption(&mut self, ui: &mut Ui, screen: Rect) {
        let vh = screen.height() * 0.01;
        let elapsed = (ui.input(|i| i.time) - self.now_playing.cinema_started) as f32;
        let curve = [0.06, 0.52, 0.29, 1.];
        let expand = motion::ease((elapsed - 0.8) / 0.4, curve);
        let opacity = motion::ease((elapsed - 1.2) / 0.8, curve);
        if elapsed < 0.8 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f32(0.8 - elapsed));
            return;
        }
        if opacity < 1. {
            ui.ctx().request_repaint();
        }
        let rect = Rect::from_min_size(screen.min + vec2(24., 22.), vec2(32. * expand, 8.) * vh);
        ui.painter()
            .rect_filled(rect, 0., Color32::from_white_alpha(51));
        if hit(ui, rect, "返回歌词").clicked() {
            self.now_playing.cinema = false;
        }
        if opacity <= 0. {
            return;
        }
        let mut content = region(ui, rect, "video-title-content");
        content.set_opacity(opacity);
        let ui = &mut content;
        let rect = rect.translate(vec2(-4. * (1. - opacity), 0.));
        let cover = Rect::from_center_size(
            rect.left_center() + vec2(4.1 * vh, 0.),
            Vec2::splat(5.8 * vh),
        );
        self.current_art(ui, cover);
        let left = cover.right() + 8.;
        if let Some(track) = self.profile.queue.current() {
            label_at(
                ui,
                Rect::from_min_max(
                    pos2(left, rect.top() + 0.8 * vh),
                    rect.max - vec2(1.2, 3.5) * vh,
                ),
                &track.title,
                1.8 * vh,
                INK,
                Align2::LEFT_CENTER,
            );
        }
        let rail = Rect::from_min_size(
            pos2(left, rect.bottom() - 2.65 * vh),
            vec2(rect.right() - left - 7. * vh, 0.6 * vh),
        );
        ui.painter()
            .rect_stroke(rail, 0., Stroke::new(1_f32, INK), StrokeKind::Inside);
        let scrub = ui
            .interact(
                rail.expand2(vec2(0., 4.)),
                ui.id().with("video-caption-seek"),
                Sense::click_and_drag(),
            )
            .on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
        let mut elapsed = self.player.position();
        if scrub.clicked()
            || scrub.dragged_by(egui::PointerButton::Primary)
            || scrub.drag_stopped_by(egui::PointerButton::Primary)
        {
            if let Some(at) = scrub.interact_pointer_pos() {
                elapsed = (self.duration() as f32
                    * ((at.x - rail.left()) / rail.width()).clamp(0., 1.))
                    as u64;
                if scrub.clicked() || scrub.drag_stopped() {
                    self.seek(elapsed);
                }
            }
        }
        let part = (elapsed as f32 / self.duration().max(1) as f32).min(1.);
        ui.painter().rect_filled(
            Rect::from_min_size(rail.min, vec2(rail.width() * part, rail.height())),
            0.,
            INK,
        );
        ui.painter().text(
            rail.right_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            clock(self.duration().saturating_sub(elapsed)),
            digits(1.5 * vh),
            INK,
        );
    }

    pub(super) fn player_background(&mut self, ui: &Ui, rect: Rect) {
        if self.profile.cover_blur {
            if let Some(backdrop) = &mut self.now_playing.backdrop {
                backdrop.paint(ui, rect);
            }
        }
    }

    pub(super) fn lyrics_view(&mut self, ui: &mut Ui, frame: motion::Frame) {
        let screen = ui.ctx().content_rect();
        let vh = 0.01 * screen.height();
        let Some(song) = self.profile.queue.current() else {
            if action(ui, "选择音乐").clicked() {
                self.pick_files();
            }
            return;
        };
        // 恢复在线队列只加载展示资源；音频仍然等用户主动播放。
        if self.page == Page::Lyrics
            && self.play_seq == 0
            && !self.now_playing.restored
            && !song.local()
        {
            self.now_playing.restored = true;
            self.online_artwork(self.play_seq);
            self.request_lyrics(self.play_seq);
        }
        let available = ui.max_rect();
        let area = Rect::from_min_max(available.min + vec2(0., 17.), available.max - vec2(0., 16.));
        ui.set_clip_rect(available.expand(vh).intersect(screen));
        let panel = Self::player_panel_rect(frame.sheet(screen));
        let compact = screen.width() * 6. <= screen.height() * 5.;
        let opening = frame.panel(panel, vh);
        // 两栏整体居中，歌词列只随左栏展开平移，不改变测量宽度。
        let words = if compact {
            area
        } else {
            Rect::from_min_max(panel.right_top() + vec2(50., 0.), area.max)
                .translate(vec2(opening.right() - panel.right(), 0.))
        };
        let alpha = if compact { 0. } else { frame.panel_alpha() };
        if alpha > 0. {
            let mut controls = region(ui, opening.expand(vh), "player-panel");
            controls.set_opacity(alpha);
            let translucent = self.now_playing.video_active
                || self.profile.cover_blur && self.now_playing.backdrop.is_some();
            if self.now_playing.video_active {
                search_box::frost(&controls, opening, 4., &mut self.now_playing.video_frost);
            } else {
                self.now_playing.video_frost = None;
            }
            controls.painter().rect_filled(
                opening,
                0.,
                Color32::from_white_alpha(if translucent { 51 } else { 89 }),
            );
            marks(&controls, opening, 1.5 * vh, true);
            if frame.show_controls() {
                let body = panel.translate(vec2(0., opening.top() - panel.top()));
                self.player_panel(&mut controls, body, vh, frame);
            }
        }
        // 右栏只交叉淡化，绝不缩放用于测量行高的逻辑视口。
        let detail = self.now_playing.detail && !self.now_playing.video_active;
        let opacity = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("panel-switch"), detail, 0.28);
        if opacity > 0. {
            let mut info = region(ui, words, "details");
            if !detail {
                info.disable();
            }
            info.multiply_opacity(opacity);
            self.inline_song_detail(&mut info, words);
        }
        if opacity < 1. {
            let mut lyrics = region(ui, words.expand(vh), "lyric-panel");
            if detail {
                lyrics.disable();
            }
            lyrics.multiply_opacity(1. - opacity);
            let ui = &mut lyrics;
            marks(ui, words, 1.5 * vh, false);
            ui.painter().rect_filled(
                Rect::from_center_size(words.max, Vec2::splat(vh * 0.5)),
                0.,
                INK,
            );
            if let Some(song) = self.profile.queue.current() {
                let mut quality = song.quality_label();
                if !quality.is_empty() && !song.format.is_empty() {
                    quality.push('/');
                }
                quality.push_str(&song.format);
                ui.painter().text(
                    words.max - vec2(vh * 1.5, 0.),
                    Align2::RIGHT_CENTER,
                    quality,
                    digits(1.5 * vh),
                    INK,
                );
            }
            let inner = words.shrink(1.5 * vh);
            let mut rows = region(ui, inner, "lyric-lines");
            motion::zoom(
                &mut rows,
                inner,
                0.85 + 0.15 * frame.lyrics,
                frame.lyrics,
                screen,
                |ui| {
                    self.lyric_track(ui, inner, vh, false, frame);
                },
            );
        }
        if ui.is_enabled()
            && alpha >= 1.
            && (ui.rect_contains_pointer(Rect::from_min_max(panel.min, panel.max + vec2(50., 0.)))
                || self.queue_open
                || self.now_playing.sleep_menu)
        {
            let now = ui.input(|i| i.time);
            let t = (now - *self.now_playing.tools_started.get_or_insert(now)) as f32 * 100.;
            let mut tools = region(
                ui,
                Rect::from_min_max(panel.right_top(), panel.max + vec2(50., 0.)),
                "song-tools",
            );
            if t < 10. {
                ui.ctx().request_repaint();
                tools.multiply_opacity((1.5 - ((t % 4.) - 2.5).abs()).clamp(0., 1.));
            }
            self.song_tools(&mut tools, panel, vh);
        } else {
            self.now_playing.tools_started = None;
        }
    }

    pub(super) fn player_panel_rect(screen: Rect) -> Rect {
        let mut panel =
            Rect::from_min_max(screen.min + vec2(45., 95.), screen.max - vec2(45., 60.));
        panel.max.x = panel.left() + 0.42 * screen.height();
        panel
    }

    fn player_panel(&mut self, ui: &mut Ui, panel: Rect, vh: f32, frame: motion::Frame) {
        let edge = 12. + 1.5 * vh;
        let side = panel.width() - 2. * edge;
        let cover = Rect::from_min_size(panel.min + vec2(edge, 16. + 1.5 * vh), Vec2::splat(side));
        if self.player_cover(ui, cover, vh, false, frame) {
            if self.now_playing.video_active {
                self.now_playing.cinema_started = ui.input(|i| i.time);
                self.now_playing.cinema = true;
                self.now_playing.detail = false;
                self.queue_open = false;
                return;
            }
            self.now_playing.detail = !self.now_playing.detail;
            self.now_playing.follow = Follow::default();
        }
        // Player.vue：控制区占内层高度的 32%，矮窗口先给封面和两行曲目信息留足空间。
        let bottom = panel.bottom() - 4. * vh;
        let info_top = cover.bottom() + 2.5 * vh;
        let title_height = (2.4 * 1.448 * vh).round() + 0.6 * vh;
        let info_height = title_height + 4.2 * vh + 15.;
        let controls_top =
            (bottom - (bottom - panel.top() - 16.) * 0.32).max(info_top + info_height);
        let inset = 1.5 * vh;
        let rail = vec2(side, 1.3 * vh);
        // 时间中的冒号使用中文回退字形；下方纯 Bender 数字行较矮。
        let seek = Rect::from_min_size(
            pos2(cover.left(), controls_top + inset + (inset * 1.448).round()),
            rail,
        );
        let volume = Rect::from_min_size(
            pos2(
                cover.left(),
                bottom - inset - (inset * 1.1).round() - rail.y,
            ),
            rail,
        );
        let y = (info_top + controls_top - info_height + title_height) * 0.5 + inset;
        let title = Rect::from_center_size(pos2(cover.center().x, y), vec2(side, 2.9 * vh));
        let change = self.now_playing.changed_at.map_or(0., |at| {
            let t = (ui.input(|i| i.time) - at) as f32;
            if t < 0.6 {
                ui.ctx().request_repaint();
            }
            motion::ease(t.min(0.6 - t) / 0.3, [0.22, 0.89, 0.58, 0.99])
        });
        let tag = Rect::from_min_size(title.min, vec2(5. + (side - 5.) * change, title.height()));
        ui.painter().rect_filled(tag, 0., INK);
        let artist_y = y + title_height * 0.5 + 1.2 * vh + 7.5;
        let byline_color = if self.profile.cover_blur || self.now_playing.video_active {
            INK
        } else {
            Color32::from_gray(105)
        };
        let bullet = Rect::from_center_size(pos2(cover.left() + 2., artist_y), Vec2::splat(8.));
        ui.painter().rect_stroke(
            bullet,
            0.,
            Stroke::new(0.8_f32, byline_color),
            StrokeKind::Inside,
        );
        ui.painter()
            .rect_filled(bullet.shrink(2.), 0., byline_color);
        if let Some(song) = self.profile.queue.current() {
            label_at(
                ui,
                Rect::from_min_max(title.min + vec2(1.5 * vh, -2.), title.max + vec2(0., 2.)),
                &song.title,
                2.4 * vh,
                INK.gamma_multiply(1. - change),
                Align2::LEFT_CENTER,
            );
            let byline = Rect::from_min_size(
                pos2(cover.left() + 10., artist_y - 9.),
                vec2(side - 10., 18.),
            );
            if let Some(index) = artist_line(ui, byline, song, 10., byline_color) {
                self.artist_from_track(&song.clone(), index);
            }
        }
        self.seek_at(ui, seek, false);
        let controls = Rect::from_center_size(
            seek.center().lerp(volume.center(), 0.5),
            vec2(0.75 * (side + 5. * vh), 6. * vh),
        );
        self.transport_at(ui, controls, 5. * vh);
        self.volume_at(ui, volume, true);
    }

    fn player_cover(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        vh: f32,
        radio: bool,
        motion: motion::Frame,
    ) -> bool {
        let response = hit(
            ui,
            rect,
            if radio {
                "打开完整播放器"
            } else if self.now_playing.video_active {
                "查看背景视频"
            } else if self.now_playing.detail {
                "返回歌词"
            } else {
                "歌曲详情"
            },
        );
        let tilt = if radio {
            &mut self.now_playing.radio_tilt
        } else {
            &mut self.now_playing.tilt
        };
        tilt.update(ui, &response, !radio && self.now_playing.video_active);
        let settle = motion.cover(0.3);
        let t = self
            .now_playing
            .changed_at
            .map_or(1., |start| ((ui.input(|i| i.time) - start) / 0.3) as f32);
        let swap = self.now_playing.changed_at.is_some() && (!radio || self.fm);
        let leaving = swap && t < 1.;
        let opacity = if !swap {
            1.
        } else if leaving {
            1. - t
        } else {
            (t - 1.).min(1.)
        };
        if swap {
            ui.ctx().request_repaint();
        }
        let shift = if radio && swap {
            (1. - opacity) * vh * if leaving { -1. } else { 1. }
        } else {
            0.
        };
        let scale = if radio { 1. } else { 0.95 + 0.05 * opacity };
        let area = Rect::from_center_size(
            rect.center() + vec2(0., shift),
            rect.size() * ((1. - tilt.zoom) * (1. + 0.03 * settle) * scale),
        );
        let press = (tilt.zoom / 0.015).clamp(-0.2, 1.);
        let shadow = egui::epaint::Shadow {
            offset: [
                (-tilt.axis.x * 5.).round() as i8,
                (10. - press * 2. - tilt.axis.y * 5.).round() as i8,
            ],
            blur: (28. - 6. * press).round() as u8,
            spread: 0,
            color: Color32::from_black_alpha(((51. + 5. * press) * opacity) as u8),
        };
        let plane = cover::Plane::new(area, tilt.axis);
        plane.shadow(ui.painter(), shadow);
        let preview = radio && !self.fm;
        if let Some(cover) = if leaving {
            &self.now_playing.old_cover
        } else if preview {
            &self.now_playing.preview.cover
        } else {
            &self.artwork
        } {
            plane.image(ui.painter(), cover, opacity);
        } else if !preview && self.now_playing.cover_job.is_some() {
            ui.painter()
                .rect_filled(area, 0., Color32::from_black_alpha(10));
        } else {
            art(ui, area, "", "HYDROGEN");
        }
        let frame = rect.expand(if radio { 5. } else { 1.5 * vh });
        let edge = frame.shrink(vh * settle);
        let top_right = frame.right_top() + vec2(-vh, vh) * motion.cover(0.2);
        for point in [edge.min, top_right, edge.max, edge.left_bottom()] {
            corner(
                ui,
                point,
                frame.center(),
                if radio { 1.4 * vh } else { 4. * vh },
                Stroke::new(1.7_f32, INK),
            );
        }
        response.clicked()
    }

    fn inline_song_detail(&mut self, ui: &mut Ui, area: Rect) {
        let Some(track) = self.profile.queue.current() else {
            return;
        };
        let local = track.local();
        if self.comments.id != track.id || self.comments.kind != 0 || self.comments.track.is_none()
        {
            self.comments = Comments {
                id: track.id.clone(),
                title: track.title.clone(),
                track: Some(track.clone()),
                ..Default::default()
            };
            if !local {
                self.comments_page(0);
            }
        }
        if !local {
            self.request_song_detail();
        }
        let back = Rect::from_min_size(area.min, vec2(102., 28.));
        let r = hit(ui, back, "返回歌词");
        ui.painter()
            .rect_stroke(back, 0., Stroke::new(1_f32, INK), StrokeKind::Inside);
        if r.hovered() {
            ui.painter().rect_filled(back, 0., INK);
        }
        ui.painter().text(
            back.center(),
            Align2::CENTER_CENTER,
            "‹   歌曲详情",
            FontId::proportional(12.),
            if r.hovered() { Color32::WHITE } else { INK },
        );
        if r.clicked() {
            self.now_playing.detail = false;
            self.now_playing.follow = Follow::default();
            return;
        }
        let mut inner = region(
            ui,
            Rect::from_min_max(area.min + vec2(0., 40.), area.max),
            "playing-information",
        );
        ScrollArea::vertical()
            .id_salt(self.play_seq)
            .auto_shrink([false, false])
            .show(&mut inner, |ui| self.detail_content(ui));
    }
}

fn glyph(
    ui: &mut Ui,
    center: Pos2,
    size: f32,
    text: &str,
    title: &str,
    color: Color32,
) -> Response {
    let r = hit(
        ui,
        Rect::from_center_size(center, Vec2::splat(size + 8.)),
        title,
    );
    let press =
        ui.ctx()
            .animate_bool_with_time(r.id.with("press"), r.is_pointer_button_down_on(), 0.2);
    let hover = ui
        .ctx()
        .animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.15);
    let size = size * (1. - 0.1 * press);
    let color = color.gamma_multiply(1. - 0.45 * hover);
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
    r
}

fn lyric_toggle(
    ui: &mut Ui,
    center: Pos2,
    side: f32,
    icon: Icon,
    title: &str,
    active: bool,
) -> bool {
    icon.button(
        ui,
        center,
        side,
        title,
        if active { INK } else { Color32::from_gray(138) },
        true,
    )
}

impl App {
    fn song_tools(&mut self, ui: &mut Ui, panel: Rect, vh: f32) {
        let size = 2.5 * vh;
        let step = vec2(0., 5.5 * vh);
        let timer = panel.right_bottom() + vec2(25., -3.25 * vh);
        self.sleep_control(ui, timer, size, false);
        let mut at = self.playback_actions(ui, timer - step, size, true);
        let mut changed = false;
        for (visible, icon, title, flag, inverted) in [
            (
                !self.lines.is_empty(),
                Icon::Original,
                "原文",
                &mut self.profile.hide_original,
                true,
            ),
            (
                self.now_playing.has_translation,
                Icon::Translation,
                "译文",
                &mut self.profile.show_translation,
                false,
            ),
            (
                self.now_playing.has_roma,
                Icon::Romanization,
                "罗马音",
                &mut self.profile.show_romanization,
                false,
            ),
        ] {
            if !visible {
                continue;
            }
            if lyric_toggle(ui, at, size, icon, title, *flag != inverted) {
                *flag = !*flag;
                changed = true;
            }
            at -= step;
        }
        if changed {
            self.changed();
        }
        if self.profile.music_video {
            if Icon::AddVideo.button(ui, at, size, "添加或编辑背景视频", INK, true) {
                self.edit_background(None);
            }
            at -= step;
        }
        if let Some(song) = self.profile.queue.current().filter(|t| t.mv_id != 0) {
            let r = hit(ui, Rect::from_center_size(at, Vec2::splat(size)), "官方 MV");
            let hover =
                ui.ctx()
                    .animate_bool_with_time_and_easing(r.id, r.hovered(), 0.2, motion::css);
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                "MV",
                FontId::proportional(1.35 * vh),
                Color32::from_black_alpha((166. + 89. * hover) as u8),
            );
            if r.clicked() {
                self.open_video(song.mv_id, format!("{} {}", song.title, song.artist()));
            }
        }
    }

    fn sleep_control(&mut self, ui: &mut Ui, at: Pos2, size: f32, radio: bool) {
        let remain = self.sleep.map(|end| {
            let total = end
                .saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000);
            format!("{}:{:02}", total / 60, total % 60)
        });
        let mut rect = Rect::from_center_size(at, Vec2::splat(size));
        if radio && remain.is_some() {
            rect.max.x += 6. + size * 2.3;
        }
        let r = hit(ui, rect, remain.as_deref().unwrap_or("睡眠定时"));
        let hover = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
        let ink = INK.gamma_multiply(1. - 0.4 * hover);
        Icon::Sleep.paint(ui, at, size * press_scale(&r), ink);
        if let Some(time) = remain.filter(|_| radio) {
            ui.painter().text(
                at + vec2(size * 0.5 + 6., 0.),
                Align2::LEFT_CENTER,
                time,
                FontId::proportional(size * 0.67),
                ink,
            );
        }
        self.now_playing.sleep_menu = egui::Popup::menu(&r)
            .align(egui::emath::RectAlign::TOP)
            .gap(10.)
            .frame(egui::Frame::NONE.fill(Color32::from_gray(20)))
            .width(96.)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let menu = Rect::from_min_size(ui.cursor().min, vec2(96., 162.));
                dialogs::halftone(ui, menu, 20, menu.width() * 1.2);
                ui.add_space(6.);
                for minutes in [15_u64, 30, 60, 90, 0] {
                    let label = if minutes == 0 {
                        "取消定时".into()
                    } else {
                        format!("{minutes} 分钟")
                    };
                    let (rect, option) = ui.allocate_exact_size(vec2(96., 30.), Sense::click());
                    let hover = ui.ctx().animate_bool_with_time(
                        option.id,
                        option.hovered() || option.has_focus(),
                        0.15,
                    );
                    ui.painter().rect_filled(
                        rect,
                        0.,
                        Color32::from_white_alpha((38. * hover) as u8),
                    );
                    ui.painter().text(
                        rect.left_center() + vec2(18., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.),
                        Color32::from_white_alpha(if minutes == 0 { 140 } else { 255 }),
                    );
                    if option
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.sleep = (minutes != 0)
                            .then(|| Instant::now() + Duration::from_secs(minutes * 60));
                        if minutes == 0 {
                            self.notify("睡眠定时已取消");
                        } else {
                            self.notify(format!("将在 {minutes} 分钟后停止播放"));
                        }
                        ui.close();
                    }
                }
                ui.add_space(6.);
            })
            .is_some();
    }
}

#[derive(Clone, Copy, PartialEq)]
struct LyricStyle {
    radio: bool,
    preview: Option<u64>,
    width: f32,
    main: f32,
    translated_size: f32,
    roma_size: f32,
    translation: bool,
    romanization: bool,
}

impl LyricStyle {
    fn sizes(self) -> [f32; 3] {
        if self.radio {
            [self.main * 0.75, self.main, self.main * 0.75]
        } else {
            [self.roma_size, self.main, self.translated_size]
        }
    }
    fn parts(self, line: &Line) -> [&str; 3] {
        [
            if self.romanization {
                &line.romanization
            } else {
                ""
            },
            &line.text,
            if self.translation {
                &line.translation
            } else {
                ""
            },
        ]
    }
    fn gap(self) -> f32 {
        if self.radio {
            self.main * 1.3
        } else {
            10.
        }
    }
    fn padding(self) -> f32 {
        if self.radio {
            self.main * 0.35
        } else {
            10.
        }
    }
    fn wrap_width(self) -> f32 {
        if self.radio {
            self.width - 1.4 * self.main
        } else {
            (self.width - 155.).max(self.width * 0.55)
        }
    }
    fn part_height(self, size: f32) -> f32 {
        size * 1.25
            + if self.radio && size != self.main {
                self.main * 0.15
            } else {
                0.
            }
    }
    fn layout(self, ui: &Ui, text: &str, size: f32, scale: f32) -> Arc<egui::Galley> {
        let width = self.wrap_width();
        let mut job = egui::text::LayoutJob::simple(
            text.into(),
            FontId::proportional(scale * size),
            INK,
            (width * scale).max(1.),
        );
        job.sections[0].format.line_height = Some(size * 1.25);
        if self.radio {
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
        }
        ui.painter().layout_job(job)
    }
}

#[derive(Default)]
struct Follow {
    style: Option<LyricStyle>,
    tops: Vec<f32>,
    offset: f32,
    target: f32,
    from: f32,
    started: f64,
    manual_until: f64,
    active: Option<usize>,
    previous: Option<usize>,
    highlight_start: f64,
}

impl Follow {
    // 只在歌词内容、字号、显示轨道或列宽变化时重新测量。逐帧只绘制可视行。
    fn measure(&mut self, ui: &Ui, style: LyricStyle, lines: &[Line]) -> bool {
        if self.style == Some(style) {
            return false;
        }
        self.style = Some(style);
        self.tops.clear();
        self.tops.reserve(lines.len() + 1);
        let mut height = 0.;
        let sizes = style.sizes();
        for line in lines {
            self.tops.push(height);
            height += 2. * style.padding() + style.gap();
            for (text, size) in style.parts(line).into_iter().zip(sizes) {
                if text.is_empty() {
                    continue;
                }
                height += if style.radio
                    || (!text.contains('\n')
                        && text.chars().count() as f32 * size * 1.2 < style.wrap_width())
                {
                    style.part_height(size)
                } else {
                    style.layout(ui, text, size, 1.).size().y
                };
            }
        }
        self.tops.push(height);
        self.manual_until = 0.;
        true
    }

    fn update(
        &mut self,
        ui: &Ui,
        area: Rect,
        style: LyricStyle,
        active: Option<usize>,
        resized: bool,
        now: f64,
    ) {
        let index = active.unwrap_or(0);
        let height = self.tops[index + 1] - self.tops[index] - style.gap();
        let padding = if style.radio { style.main * 10. } else { 260. };
        let end = (*self.tops.last().unwrap() + if style.radio { style.main * 12. } else { 180. }
            - area.height())
        .max(-padding);
        let target = if active.is_none() {
            -padding
        } else if style.radio {
            self.tops[index] + height * 0.5 - area.height() * 0.38
        } else {
            (self.tops[index] - (area.height() - 260.).clamp(0., 260.)).min(end)
        };
        let scroll = if ui.is_enabled() && ui.rect_contains_pointer(area) {
            ui.input(|i| i.smooth_scroll_delta.y)
        } else {
            0.
        };
        if self.active != active || resized {
            self.previous = if resized { None } else { self.active };
            self.active = active;
            self.highlight_start = if resized { now - 1. } else { now };
        }
        if resized {
            self.offset = target;
            self.target = target;
            self.from = target;
        }
        if scroll != 0. {
            self.offset = (self.offset - scroll).clamp(-padding, end);
            self.manual_until = now + 3.;
            ui.ctx().request_repaint_after(Duration::from_secs(3));
            self.target = self.offset;
            self.from = self.offset;
        }
        if now < self.manual_until {
            return;
        }
        if self.target != target {
            self.from = self.offset;
            self.target = target;
            self.started = now;
        }
        let t = ((now - self.started) / if style.radio { 0.45 } else { 0.58 }).clamp(0., 1.) as f32;
        let curve = if style.radio {
            [0.3, 0.79, 0.55, 0.99]
        } else {
            [0.4, 0., 0.12, 1.]
        };
        self.offset = self.from + (target - self.from) * motion::ease(t, curve);
        if t < 1. && self.from != target {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    fn lyric_track(&mut self, ui: &mut Ui, area: Rect, vh: f32, radio: bool, frame: motion::Frame) {
        let preview = radio && !self.fm;
        let lines = if preview {
            &self.now_playing.preview.lines
        } else {
            &self.lines
        };
        if !area.is_positive() {
            return;
        }
        if lines.is_empty() || (!radio && self.profile.hide_original) {
            let mut empty = region(ui, area, "empty-lyrics");
            self.no_lyrics(&mut empty, area, preview, frame);
            return;
        }
        let style = LyricStyle {
            radio,
            preview: preview.then_some(self.now_playing.preview.serial),
            width: area.width(),
            main: if radio {
                2. * vh
            } else {
                self.profile.lyric_size
            },
            translated_size: self.profile.translation_size,
            roma_size: self.profile.romanization_size,
            translation: if radio {
                !self.now_playing.radio_hide_translation
            } else {
                self.profile.show_translation
            },
            romanization: if radio {
                !self.now_playing.radio_hide_roma
            } else {
                self.profile.show_romanization
            },
        };
        if lines.len() == 1 && lines[0].text.contains('\n') {
            let mut child = region(ui, area, "plain-lyrics");
            ScrollArea::vertical()
                .id_salt(self.play_seq)
                .show(&mut child, |ui| {
                    ui.add_space(area.height() * 0.15);
                    ui.label(RichText::new(&lines[0].text).size(style.main).color(INK));
                });
            return;
        }
        let playing = self
            .profile
            .queue
            .current()
            .is_some_and(|t| t.id == self.loaded)
            && (!radio || self.fm);
        let position = if playing { self.song_position() } else { 0 };
        // 全屏页提前 200ms 启动换行；暂停定位、FM 与逐字浮窗仍以真实时钟为准。
        let lead = if !radio && self.player.playing() {
            200
        } else {
            0
        };
        let active = playing
            .then(|| lyrics::active(lines, position.saturating_add(lead)))
            .flatten();
        let now = ui.input(|i| i.time);
        let follow = if radio {
            &mut self.now_playing.radio_follow
        } else {
            &mut self.now_playing.follow
        };
        self.now_playing.blur.begin(ui.ctx());
        let resized = follow.measure(ui, style, lines);
        follow.update(ui, area, style, active, resized, now);
        let interlude = active.and_then(|i| {
            let end = lines.get(i + 1)?.ms;
            let start = lines[i].ms;
            (!radio
                && self.profile.lyric_interlude > 0
                && end.saturating_sub(start) >= u64::from(self.profile.lyric_interlude) * 1000
                && position.saturating_sub(start) >= 1000
                && end.saturating_sub(position) > 200)
                .then_some((i, start, end))
        });
        let interlude_scale = interlude.map_or(0., |(_, start, end)| {
            let elapsed = position.saturating_sub(start + 1000) as f32 / 800.;
            let remaining = end.saturating_sub(position + 200) as f32 / 800.;
            motion::ease(elapsed.min(remaining), [0.3, 0., 0.12, 1.])
        });
        let extra = 80. * interlude_scale;
        let first = follow
            .tops
            .partition_point(|y| *y < follow.offset - extra)
            .saturating_sub(1);
        let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let mut seek = None;
        for (i, line) in lines.iter().enumerate().skip(first) {
            let top = area.top() + follow.tops[i] - follow.offset
                + if interlude.is_some_and(|(a, _, _)| i > a) {
                    extra
                } else {
                    0.
                };
            if top >= area.bottom() {
                break;
            }
            let h = follow.tops[i + 1] - follow.tops[i] - style.gap();
            let row = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), h));
            if let Some((_, start, end)) = interlude.filter(|(a, _, _)| *a == i) {
                let at = row.left_bottom() + vec2(44., 40.);
                let bounds = Rect::from_center_size(at + vec2(90., 0.), vec2(240., 80.));
                let mut block = region(ui, bounds, "music-interlude");
                motion::zoom(
                    &mut block,
                    bounds,
                    interlude_scale,
                    interlude_scale,
                    area,
                    |ui| {
                        paint_interlude(
                            ui.painter(),
                            at,
                            (position - start) as f64 / 1000.,
                            end - position,
                            end - start,
                        );
                    },
                );
                if self.player.playing() {
                    ui.ctx().request_repaint();
                }
            }
            if !area.intersects(row) {
                continue;
            }
            let selected = Some(i) == active;
            let r = ui.interact(
                row.intersect(area),
                ui.id().with(("lyric-line", self.play_seq, i)),
                if playing {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hovered = r.hovered();
            let pressed = playing && r.is_pointer_button_down_on();
            if playing && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                seek = Some(line.ms);
            }
            let row = if pressed {
                Rect::from_center_size(row.center(), row.size() * 0.9)
            } else {
                row
            };
            let time = (now - follow.highlight_start) as f32;
            let old = follow.previous == Some(i);
            let distance = active.map_or(0, |idx| i.abs_diff(idx));
            let delay = if radio {
                distance.min(6) as f32 * 0.04
            } else {
                i.saturating_sub(active.unwrap_or(0)).min(10) as f32 * 0.05
            };
            let curve = if radio {
                [0.3, 0.79, 0.55, 0.99]
            } else {
                [0.3, 0., 0.12, 1.]
            };
            let enter = motion::ease(time / if radio { 0.35 } else { 0.62 }, curve);
            let exit = motion::ease((time - delay) / if radio { 0.35 } else { 0.55 }, curve);
            let reveal = if selected {
                enter
            } else if old {
                1. - exit
            } else {
                0.
            };
            let mut fill = row;
            if reveal > 0. {
                fill.max.x = fill.left() + row.width() * reveal;
                painter.rect_filled(
                    fill,
                    0.,
                    if self.now_playing.video_active && !radio {
                        Color32::from_black_alpha(204)
                    } else {
                        INK
                    },
                );
            } else if hovered {
                painter.rect_filled(row, 0., Color32::from_black_alpha(12));
            }
            let manual = now < follow.manual_until;
            let blur_at = |idx: Option<usize>| {
                idx.map_or(0., |idx| {
                    let d = i.abs_diff(idx) as f32;
                    if radio {
                        (d * 0.55).min(2.2)
                    } else if i < idx {
                        (d * 0.4).min(3.)
                    } else {
                        (d * 0.2).min(1.8)
                    }
                })
            };
            let text_t = motion::ease((time - delay) / if selected { 0.4 } else { 0.5 }, curve);
            let emphasis = if selected {
                text_t
            } else if old {
                1. - text_t
            } else {
                0.
            };
            let blur =
                if (!radio && !self.profile.lyric_blur) || hovered || pressed || manual || selected
                {
                    0.
                } else {
                    blur_at(follow.previous) * (1. - text_t) + blur_at(active) * text_t
                };
            if time < 0.62 + delay {
                ui.ctx().request_repaint();
            }
            let color = if radio {
                Color32::from_rgba_unmultiplied(26, 26, 26, 140)
            } else {
                INK
            };
            let scale = if radio {
                1.
            } else if manual {
                1.05
            } else {
                1. + 0.15 * emphasis
            } * if pressed { 0.9 } else { 1. };
            let x = row.left()
                + if radio {
                    1.4 * vh
                } else {
                    25. + 30. * emphasis
                };
            let mut y = 0.;
            let mut parts = [None, None, None];
            let mut ink = Rect::NOTHING;
            for (index, (text, size)) in
                style.parts(line).into_iter().zip(style.sizes()).enumerate()
            {
                if text.is_empty() {
                    continue;
                }
                let galley = style.layout(ui, text, size, scale);
                if radio && index == 2 {
                    y += 0.3 * vh;
                }
                ink |= galley.mesh_bounds.translate(vec2(0., y));
                let offset = y;
                y += galley.size().y;
                if radio && index == 0 {
                    y += 0.3 * vh;
                }
                parts[index] = Some((index, galley, offset));
            }
            // 不改变跟随滚动的行框。放大后按原文、译文和罗马音的实际字形整体居中。
            if !ink.is_positive() {
                continue;
            }
            let origin = row.center().y - ink.center().y;
            for (index, galley, offset) in parts.into_iter().flatten() {
                let at = pos2(x, origin + offset);
                if reveal > 0. {
                    if fill.right() < row.right() {
                        let rest = Rect::from_min_max(fill.right_top(), row.max);
                        painter
                            .with_clip_rect(rest)
                            .galley_with_override_text_color(at, galley.clone(), color);
                    }
                    painter
                        .with_clip_rect(fill)
                        .galley_with_override_text_color(
                            at,
                            galley,
                            if radio && index != 1 {
                                Color32::from_white_alpha(217)
                            } else {
                                Color32::WHITE
                            },
                        );
                } else if blur > 0. {
                    self.now_playing
                        .blur
                        .paint(&painter, at, galley, color, blur, i);
                } else {
                    painter.galley_with_override_text_color(at, galley, color);
                }
            }
        }
        if let Some(ms) = seek {
            follow.manual_until = 0.;
            self.seek_song(ms, true);
        }
    }

    fn no_lyrics(&mut self, ui: &mut Ui, area: Rect, preview: bool, frame: motion::Frame) {
        let (length, opacity) = frame.empty_lyrics();
        for corner in [area.left_bottom(), area.right_top()] {
            let diagonal = area.center() - corner;
            let start = corner + diagonal * 0.08;
            ui.painter().line_segment(
                [start, start + diagonal * (0.76 * length)],
                Stroke::new(0.8_f32, Color32::from_black_alpha(180)),
            );
        }
        if opacity <= 0. {
            return;
        }
        ui.multiply_opacity(opacity);
        let hidden = !preview && !self.lines.is_empty();
        let loading = if preview {
            self.now_playing.preview.loading
        } else {
            self.now_playing.loading_words
        };
        let text = if hidden {
            "Lyric-Area"
        } else if loading {
            "正在加载歌词…"
        } else {
            "暂无歌词"
        };
        ui.painter()
            .text(area.center(), Align2::CENTER_CENTER, text, digits(16.), INK);
        if !loading {
            let label = if preview {
                "刷新私人 FM"
            } else if hidden {
                "显示歌词"
            } else if self.profile.queue.current().is_some_and(Track::local) {
                "按歌名和歌手匹配在线歌词"
            } else {
                "重新加载歌词"
            };
            let button = Rect::from_center_size(area.center() + vec2(0., 34.), vec2(192., 26.));
            let r = hit(ui, button, "");
            ui.painter().text(
                button.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.),
                if r.hovered() { INK } else { MUTED },
            );
            if r.clicked() {
                if preview {
                    self.request_fm();
                } else if hidden {
                    self.profile.hide_original = false;
                    self.changed();
                } else {
                    self.request_lyrics(self.play_seq);
                }
            }
            let error = if preview {
                &self.now_playing.preview.error
            } else {
                &self.lyric_error
            };
            if !error.is_empty() {
                let text = Rect::from_center_size(
                    area.center() + vec2(0., 60.),
                    vec2(area.width() * 0.75, 22.),
                );
                label_at(ui, text, error, 12., ERROR, Align2::CENTER_CENTER);
            }
        }
    }
}

fn paint_interlude(p: &egui::Painter, at: Pos2, now: f64, left: u64, duration: u64) {
    let angle = motion::ease((now as f32 - 1.6).max(0.) % 1.6 / 0.8, [0.3, 0., 0.12, 1.])
        * std::f32::consts::FRAC_PI_2;
    let diamond = |r| {
        (0..4)
            .map(|i| at + Vec2::angled(angle + i as f32 * std::f32::consts::FRAC_PI_2) * r)
            .collect()
    };
    p.add(egui::Shape::closed_line(
        diamond(19.),
        Stroke::new(2_f32, INK),
    ));
    p.add(egui::Shape::convex_polygon(diamond(14.), INK, Stroke::NONE));
    let bar = Rect::from_min_size(at + vec2(30., -5.), vec2(174., 15.));
    p.text(
        bar.left_top(),
        Align2::LEFT_BOTTOM,
        format!("THE REMAINING TIME: {}", left.saturating_sub(1000) / 1000),
        FontId::proportional(8.),
        INK,
    );
    p.rect_filled(bar, 0., INK);
    p.text(
        bar.left_center() + vec2(4., 0.),
        Align2::LEFT_CENTER,
        "MUSIC INTERLUDE",
        geo(10.),
        Color32::WHITE,
    );
    let corner = bar.right_top() - vec2(0., 10.);
    p.add(egui::Shape::convex_polygon(
        vec![corner, corner - vec2(6., 0.), corner + vec2(0., 6.)],
        INK,
        Stroke::NONE,
    ));
    for x in [4., 8., 14., 17., 23.] {
        p.vline(
            bar.right() - x,
            bar.top() + 3.5..=bar.bottom() - 3.5,
            Stroke::new(1_f32, Color32::WHITE),
        );
    }
    p.hline(
        bar.left()..=bar.left() + bar.width() * left as f32 / duration as f32,
        bar.bottom() + 5.,
        Stroke::new(4_f32, INK),
    );
}

fn spaced(
    ui: &Ui,
    at: Pos2,
    alignment: Align2,
    text: &str,
    size: f32,
    spacing: f32,
    color: Color32,
) -> Rect {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.sections[0].format.extra_letter_spacing = spacing;
    let galley = ui.painter().layout_job(job);
    let rect = alignment.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

impl App {
    fn radio_song(&self) -> Option<&Track> {
        if self.fm {
            self.profile.queue.current()
        } else if self.now_playing.preview.epoch == self.account.epoch {
            self.now_playing.preview.songs.first()
        } else {
            None
        }
    }

    pub(super) fn heartbeat(&mut self, ui: &mut Ui) {
        let screen = ui.ctx().content_rect();
        let (vh, vw) = (screen.height() * 0.01, screen.width() * 0.01);
        let area = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(area, 0., Color32::from_white_alpha(140));
        let grid = Stroke::new(1_f32, Color32::from_black_alpha(6));
        let mut x = area.left() + 47.;
        while x < area.right() {
            p.vline(x, area.y_range(), grid);
            x += 47.;
        }
        let mut y = area.bottom() - 47.;
        while y > area.top() {
            p.hline(area.x_range(), y, grid);
            y -= 47.;
        }
        p.rect_stroke(
            area,
            0.,
            Stroke::new(1_f32, Color32::from_black_alpha(140)),
            StrokeKind::Inside,
        );
        let inner = Rect::from_min_max(
            area.min + vec2(3.5 * vw, 3. * vh),
            area.max - vec2(3.5 * vw, 5.6 * vh),
        );
        spaced(
            ui,
            pos2(inner.left(), area.bottom() - 2.4 * vh),
            Align2::LEFT_CENTER,
            "A DAILY MUSIC JOURNEY",
            1.7 * vh,
            vw,
            Color32::from_black_alpha(26),
        );
        if self.radio_song().is_none() {
            self.empty_radio(ui, inner, vh);
            return;
        }
        let header_y = inner.top() + 1.1 * vh;
        let local = self.fm && self.now_playing.local_radio;
        let label = if local {
            "HEARTBEAT / 本地音乐"
        } else {
            "HEARTBEAT / 私人FM"
        };
        let tag = spaced(
            ui,
            pos2(inner.left(), header_y),
            Align2::LEFT_CENTER,
            label,
            vh * 1.8,
            0.35 * vh,
            INK,
        );
        let index = if self.fm { self.profile.queue.index } else { 0 };
        let count = spaced(
            ui,
            pos2(inner.right(), header_y),
            Align2::RIGHT_CENTER,
            &format!("FM·{}", index + 1),
            1.6 * vh,
            0.3 * vh,
            Color32::from_black_alpha(114),
        );
        let refresh = Rect::from_center_size(
            count.left_center() - vec2(vw * 2., 0.),
            Vec2::splat((2.7 * vh).clamp(17., 25.)),
        );
        let gap = 2. * vw;
        let mut x = tag.right() + 2. * vw;
        while x < refresh.left() - gap {
            ui.painter()
                .circle_filled(pos2(x, header_y), 0.8, Color32::from_black_alpha(62));
            x += 3.2;
        }
        if reload(ui, refresh, self.fm_loading) {
            if local {
                self.start_local_radio();
            } else {
                self.request_fm();
            }
        }
        let main = Rect::from_min_max(
            inner.min + vec2(0., 4.4 * vh),
            inner.max - vec2(0., 4.9 * vh),
        );
        let side = main.height().min(42. * vw);
        let cover =
            Rect::from_center_size(main.left_center() + vec2(side * 0.5, 0.), Vec2::splat(side));
        if self.player_cover(ui, cover, vh, true, motion::Frame::OPEN) {
            if !self.fm {
                self.play_radio_preview(0);
            }
            self.go(Page::Lyrics);
        }
        let right = Rect::from_min_max(
            cover.right_top() + vec2(4.5 * vw, 0.),
            pos2(main.right(), cover.bottom()),
        );
        self.radio_heading(ui, right, vh);
        self.lyric_track(
            ui,
            Rect::from_min_max(right.min + vec2(0., 17. * vh), right.max),
            vh,
            true,
            motion::Frame::OPEN,
        );
        self.radio_controls(ui, inner, vh, vw);
    }

    fn empty_radio(&mut self, ui: &mut Ui, inner: Rect, vh: f32) {
        let center = inner.center();
        let time = ui.input(|i| i.time) as f32;
        for i in 0..7 {
            let bar = center + vec2((i as f32 - 3.) * 10., -4. * vh);
            let height = (0.59
                - 0.41 * ((time - 0.12 * i as f32) * std::f32::consts::PI / 0.9).cos())
                * 4.
                * vh;
            ui.painter().rect_filled(
                Rect::from_center_size(bar, vec2(4., height)),
                0.,
                Color32::from_black_alpha(217),
            );
        }
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        spaced(
            ui,
            center + vec2(0., 1.4 * vh),
            Align2::CENTER_CENTER,
            if self.fm_loading {
                "LOADING"
            } else {
                "FM EMPTY"
            },
            1.6 * vh,
            0.6 * vh,
            Color32::from_black_alpha(103),
        );
        if self.fm_loading {
            return;
        }
        let logged_in = self.account.uid != 0;
        let local = !self.library.is_empty() || self.profile.queue.tracks.iter().any(Track::local);
        let y = center.y + 7.5 * vh;
        for (i, label) in [
            if logged_in {
                "刷新私人 FM"
            } else {
                "登录网易云音乐"
            },
            if local {
                "播放本地心动"
            } else {
                "选择本地音乐"
            },
        ]
        .iter()
        .enumerate()
        {
            let area = Rect::from_center_size(
                pos2(center.x + if i == 0 { -75. } else { 75. }, y),
                vec2(134., 34.),
            );
            let r = hit(ui, area, "");
            ui.painter()
                .rect_stroke(area, 0., Stroke::new(1_f32, INK), StrokeKind::Inside);
            if r.hovered() {
                ui.painter().rect_filled(area, 0., INK);
            }
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.),
                if r.hovered() { Color32::WHITE } else { INK },
            );
            if r.clicked() {
                if i == 0 {
                    if logged_in {
                        self.request_fm();
                    } else {
                        self.go(Page::Account);
                    }
                } else if local {
                    self.start_local_radio();
                } else {
                    self.pick_files();
                }
            }
        }
    }

    fn radio_heading(&mut self, ui: &mut Ui, right: Rect, vh: f32) {
        let Some(track) = self.radio_song() else {
            return;
        };
        let t = self
            .now_playing
            .changed_at
            .filter(|_| self.fm)
            .map_or(2., |start| ((ui.input(|i| i.time) - start) / 0.3) as f32);
        let entering = t >= 1.;
        let alpha = if entering { (t - 1.).min(1.) } else { 1. - t };
        let shift = (1. - alpha) * if entering { vh } else { -vh };
        let title = Rect::from_min_size(
            right.min + vec2(0., 2. * vh + shift),
            vec2(right.width(), 5. * vh),
        );
        label_at(
            ui,
            title,
            if entering {
                &track.title
            } else {
                &self.now_playing.old_title
            },
            3.8 * vh,
            INK.gamma_multiply(alpha),
            Align2::LEFT_CENTER,
        );
        let subtitle = title.translate(vec2(0., 4.8 * vh));
        let mut artists = subtitle;
        let width = ui
            .painter()
            .layout_no_wrap(
                crate::nfc(track.artist()).into_owned(),
                FontId::proportional(1.9 * vh),
                INK,
            )
            .size()
            .x;
        artists.max.x = artists.left() + width.min(subtitle.width());
        let subtitle_alpha = if entering { alpha } else { 0. };
        let artist = artist_line(
            ui,
            artists,
            track,
            1.9 * vh,
            Color32::from_black_alpha(153).gamma_multiply(subtitle_alpha),
        );
        let mut album = subtitle;
        album.min.x = artists.right() + 1.6 * vh;
        let mut open_album = false;
        if album.width() > 0. && !track.album.is_empty() {
            let link = hit(ui, album, &track.album);
            label_at(
                ui,
                album,
                &track.album,
                1.6 * vh,
                if link.hovered() {
                    INK
                } else {
                    Color32::from_black_alpha(82).gamma_multiply(subtitle_alpha)
                },
                Align2::LEFT_CENTER,
            );
            open_album = link.clicked();
        }
        if open_album {
            self.open_album(&track.clone());
        } else if let Some(i) = artist {
            self.artist_from_track(&track.clone(), i);
        }
        ui.painter().hline(
            right.x_range(),
            right.top() + 12.3 * vh,
            Stroke::new(1_f32, Color32::from_black_alpha(41)),
        );
        let translate = right.right_top() + vec2(-1.1 * vh, 14.6 * vh);
        // 心动页独立控制两条副轨，不改写播放页的偏好。
        if lyric_toggle(
            ui,
            translate - vec2(4. * vh, 0.),
            vh * 2.2,
            Icon::Romanization,
            "罗马音",
            !self.now_playing.radio_hide_roma,
        ) {
            self.now_playing.radio_hide_roma = !self.now_playing.radio_hide_roma;
        }
        if lyric_toggle(
            ui,
            translate,
            vh * 2.2,
            Icon::Translation,
            "译文",
            !self.now_playing.radio_hide_translation,
        ) {
            self.now_playing.radio_hide_translation = !self.now_playing.radio_hide_translation;
        }
    }

    fn radio_controls(&mut self, ui: &mut Ui, inner: Rect, vh: f32, vw: f32) {
        let Some(song) = self.radio_song() else {
            return;
        };
        let current = self.fm && self.loaded == song.id;
        let liked = self.liked(song);
        let duration = if current {
            self.duration()
        } else {
            song.duration_ms
        };
        let y = inner.bottom() - 1.45 * vh;
        let unit = vh.min(inner.width() / 70.);
        let trash = pos2(inner.right() - 1.1 * unit, y);
        let like = trash - vec2(4.8 * unit, 0.);
        let transport =
            Rect::from_center_size(like - vec2(9.9 * unit, 0.), vec2(15.3 * unit, 3.8 * unit));
        let extra = if self.sleep.is_some() {
            6. + 2.1 * unit * 2.3
        } else {
            0.
        };
        let timer = transport.left_center() - vec2(2. * vw + extra, 0.);
        let volume = Rect::from_center_size(timer - vec2(2. * vw + 60. + unit, 0.), vec2(120., 7.));
        let bar = Rect::from_min_max(
            pos2(inner.left() + 14. * unit + 2. * vw, y - 1.),
            pos2(volume.left() - 2. * vw, y + 1.),
        );
        let mut progress = if current { self.player.position() } else { 0 };
        let mut hover = false;
        if current && duration > 0 {
            let r = ui
                .interact(
                    bar.expand2(vec2(0., 1.2 * vh)),
                    ui.id().with(("fm-seek", self.play_seq)),
                    Sense::click_and_drag(),
                )
                .on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
            hover = r.hovered() || r.dragged();
            if r.clicked()
                || r.dragged_by(egui::PointerButton::Primary)
                || r.drag_stopped_by(egui::PointerButton::Primary)
                || (r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()))
            {
                if let Some(pointer) = r.interact_pointer_pos() {
                    let fraction = ((pointer.x - bar.left()) / bar.width()).clamp(0., 1.);
                    self.now_playing.radio_seek = Some((duration as f32 * fraction) as u64);
                }
                if let Some(target) = self.now_playing.radio_seek {
                    progress = target;
                    if r.clicked() || r.drag_stopped_by(egui::PointerButton::Primary) {
                        self.now_playing.radio_seek = None;
                        self.seek(target);
                    }
                }
            } else {
                self.now_playing.radio_seek = None;
            }
        }
        spaced(
            ui,
            pos2(inner.left(), y),
            Align2::LEFT_CENTER,
            &format!("{} / {}", clock(progress), clock(duration)),
            1.7 * unit,
            0.18 * unit,
            Color32::from_black_alpha(204),
        );
        ui.painter()
            .rect_filled(bar, 0., Color32::from_black_alpha(46));
        let mut fill = bar;
        fill.max.x = bar.left() + bar.width() * (progress as f32 / duration.max(1) as f32).min(1.);
        ui.painter().rect_filled(fill, 0., INK);
        let dot = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("fm-progress-dot"), hover, 0.2);
        if dot > 0. {
            ui.painter()
                .circle_filled(fill.right_center(), 4., INK.gamma_multiply(dot));
        }
        self.volume_at(ui, volume, false);
        self.sleep_control(ui, timer, 2.1 * unit, true);
        if self.fm {
            self.transport_at(ui, transport, 2.75 * unit);
        } else {
            let center = transport.center();
            let pad = Vec2::splat(4. * unit);
            let play = hit(ui, Rect::from_center_size(center, pad), "播放私人 FM");
            play_triangle(ui, center, 2.1 * unit, INK);
            if play.clicked() {
                self.play_radio_preview(0);
            }
            for sign in [-1., 1.] {
                let at = center + vec2(5.1 * unit * sign, 0.);
                let d = unit * sign * 0.75;
                ui.painter().add(egui::Shape::line(
                    vec![at - vec2(d, unit), at + vec2(d, 0.), at + vec2(-d, unit)],
                    Stroke::new(
                        1_f32,
                        if sign < 0. {
                            Color32::from_black_alpha(54)
                        } else {
                            INK
                        },
                    ),
                ));
                if sign > 0. && hit(ui, Rect::from_center_size(at, pad), "下一首").clicked() {
                    self.play_radio_preview(1);
                }
            }
        }
        let (icon, title, ink) = Icon::heart(liked);
        if icon.button(ui, like, 2.5 * unit, title, ink, true) {
            if let Some(track) = self.radio_song().cloned() {
                self.like(track);
            }
        }
        let local = self.fm && self.now_playing.local_radio;
        if glyph(
            ui,
            trash,
            2.4 * unit,
            icons::TRASH,
            if local {
                "从本轮心动移除"
            } else {
                "不感兴趣"
            },
            INK,
        )
        .clicked()
        {
            if self.fm {
                self.discard_fm_song();
            } else if self.now_playing.discarding.is_none() {
                let serial = self.now_playing.preview.serial;
                self.now_playing.discarding = Some(serial);
                self.call(
                    "/fm_trash",
                    json!({"id":self.now_playing.preview.id}),
                    move |app, r| {
                        app.now_playing.discarding = None;
                        if app.page != Page::Fm
                            || app.fm
                            || app.now_playing.preview.serial != serial
                        {
                            return;
                        }
                        app.notify(match r {
                            Ok(_) => "已加入不感兴趣，将不再推荐".to_owned(),
                            Err(e) => format!("{e}，已跳过当前歌曲"),
                        });
                        app.play_radio_preview(1);
                    },
                );
            }
        }
        let footer = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() + vh),
            pos2(inner.right(), inner.bottom() + 5.6 * vh),
        );
        if !self.queue_open && !ui.rect_contains_pointer(footer) {
            return;
        }
        let queue = pos2(inner.right() - unit, footer.bottom() - 2.4 * vh);
        if self.profile.queue.current().is_some()
            && glyph(ui, queue, 2. * unit, icons::PLAYLIST, "播放队列", MUTED).clicked()
        {
            self.queue_open = !self.queue_open;
        }
        if !local
            && glyph(
                ui,
                queue - vec2(4.8 * unit, 0.),
                2. * unit,
                icons::CHAT_CIRCLE,
                "评论",
                MUTED,
            )
            .clicked()
        {
            if let Some(track) = self.radio_song().cloned() {
                self.open_comments(&track, false);
            }
        }
        if glyph(
            ui,
            queue - vec2(9.6 * unit, 0.),
            2. * unit,
            icons::VIDEO_CAMERA,
            "音乐视频",
            MUTED,
        )
        .clicked()
        {
            if let Some(track) = self.radio_song() {
                self.open_video(track.mv_id, format!("{} {}", track.title, track.artist()));
            }
        }
        if glyph(
            ui,
            queue - vec2(14.4 * unit, 0.),
            1.65 * unit,
            "词",
            "桌面歌词",
            if self.profile.overlay { INK } else { MUTED },
        )
        .clicked()
        {
            self.control(Action::Lyrics);
        }
    }
}
