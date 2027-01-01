use super::theme;
use egui::{
    pos2, vec2, CentralPanel, Context, CursorIcon, Event, Frame, Modifiers, PointerButton,
    RawInput, Rect,
};

#[test]
fn refresh_accepts_the_outer_hit_area_but_not_the_separator_or_a_second_click_while_busy() {
    let ctx = Context::default();
    theme::install(&ctx, None, &Default::default());
    let click = |x: f32, busy: bool| {
        let pos = pos2(x, 10.);
        let mut activated = false;
        let mut cursor = CursorIcon::Default;
        for pressed in [None, Some(true), Some(false)] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(880., 600.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        activated |= theme::section(ui, "RECOMMENDED SONG LIST", "推荐歌单", busy);
                    });
                },
            );
            cursor = output.platform_output.cursor_icon;
        }
        (activated, cursor)
    };
    assert_eq!(click(862., false), (true, CursorIcon::PointingHand));
    assert_eq!(click(870., true), (false, CursorIcon::NotAllowed));
    assert!(!click(845., false).0);
    assert!(click(870., false).0);
}

struct Surface {
    app: super::App,
    size: egui::Vec2,
    time: f64,
}
impl Surface {
    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.advance(0.06, events)
    }
    fn advance(&mut self, seconds: f64, events: Vec<Event>) -> egui::FullOutput {
        self.time += seconds;
        let input = RawInput {
            events,
            time: Some(self.time),
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            ..Default::default()
        };
        let ctx = self.app.ctx.clone();
        ctx.run(input, |ctx| {
            self.app.handle_input(ctx);
            self.app.render(ctx);
        })
    }
    fn settle(&mut self) {
        self.frame(vec![]);
        self.time += 1.2;
        self.frame(vec![]);
        self.time += 0.5;
        self.frame(vec![]);
    }

    fn click(&mut self, pos: egui::Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn text(&mut self, value: &str) -> Rect {
        visible_label(&self.frame(Vec::new()), value)
            .unwrap_or_else(|| panic!("找不到可见文本 {value}，当前页面 {:?}", self.app.page))
    }
}

fn visible_label(frame: &egui::FullOutput, label: &str) -> Option<Rect> {
    frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(text) if text.opacity_factor > 0. && text.galley.text() == label => {
            let rect = text.visual_bounding_rect();
            rect.intersect(s.clip_rect).is_positive().then_some(rect)
        }
        _ => None,
    })
}

#[tokio::test]
async fn player_transition_keeps_the_title_fixed_and_reverses_without_restarting_audio() {
    use super::*;
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new(
        Context::default(),
        Handle::current(),
        dir.path().into(),
        Profile::default(),
        vec![],
        Integration::default(),
    );
    app.go(Page::Library);
    app.profile.queue.replace(
        vec![Track {
            id: "active".into(),
            title: "入场".into(),
            path: Some("song.flac".into()),
            duration_ms: 130000,
            ..Default::default()
        }],
        0,
    );
    app.profile.position = 23000;
    app.lines = crate::lyrics::parse("[00:00.000]第一句\n[00:02.000]第二句", "", "");
    let mut surface = Surface {
        app,
        size: vec2(1180., 790.),
        time: 0.,
    };
    surface.settle();
    let logo = surface.text("Hydrogen");
    let dock = surface.text("VOLUME");
    let nav = surface.text("我的音乐");
    surface.click(pos2(290., 722.));
    let early = surface.frame(vec![]);
    assert_eq!(visible_label(&early, "Hydrogen"), Some(logo));
    assert!(visible_label(&early, "我的音乐").unwrap().width() < nav.width());
    assert!(visible_label(&early, "VOLUME").unwrap().top() > dock.top());
    let first = surface.text("第一句");
    let rising = surface.text("第一句");
    assert!(rising.top() < first.top());
    surface.app.go_back();
    // 原版首行前留白为 260px。反向首个显示帧必须向下移，不能等到整行已经滑出视区再定位。
    let reverse = surface.advance(1. / 60., vec![]);
    assert!(visible_label(&reverse, "第一句").unwrap().top() > rising.top());
    assert_eq!(visible_label(&reverse, "Hydrogen"), Some(logo));
    surface.app.go_forward();
    let reopened = surface.text("第一句");
    surface.time += 1.;
    let settled = surface.text("第一句");
    assert!(settled.top() < reopened.top());
    assert!(surface.text("VOLUME").right() < settled.left());
    surface.click(logo.center());
    surface.time += 0.5;
    assert_eq!(surface.text("VOLUME"), dock);
    assert_eq!(surface.app.page, Page::Library);
    surface.click(pos2(290., 722.));
    surface.time += 0.06;
    assert!(surface.text("第一句").top() > settled.top());
    let panel_bounds = |frame: &egui::FullOutput| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill.a() > 0
                        && r.fill.a() <= 89
                        && r.rect.width() > 250.
                        && r.rect.width() < 340.
                        && r.rect.left() < 100. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("展开中的播放器面板")
    };
    surface.time += 0.24;
    let strip = panel_bounds(&surface.frame(vec![]));
    surface.time += 0.1;
    let opening = panel_bounds(&surface.frame(vec![]));
    assert!(strip.width() > strip.height() * 4.);
    assert!(opening.height() > strip.height() && opening.height() < 635.);
    assert!((opening.center().x - strip.center().x).abs() < 1.);
    surface.app.profile.queue.replace(Vec::new(), 0);
    let cleared = surface.frame(vec![]);
    assert!(visible_label(&cleared, "第一句").is_none());
    assert_eq!(visible_label(&cleared, "我的音乐"), Some(nav));
    assert_eq!(surface.app.profile.position, 23000);
    assert_eq!(surface.app.play_seq, 0);
}

#[tokio::test]
async fn shortcut_recording_does_not_operate_the_player_until_the_next_keypress() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut app = App::new(
        Context::default(),
        Handle::current(),
        data.path().into(),
        Profile::default(),
        vec![],
        Integration::default(),
    );
    app.go(Page::Settings);
    let mut surface = Surface {
        app,
        size: vec2(1180., 790.),
        time: 0.,
    };
    surface.settle();
    surface.app.recording = Some((3, false));
    surface.frame(Vec::new());
    let press = |pressed| Event::Key {
        key: egui::Key::PageUp,
        physical_key: Some(egui::Key::PageUp),
        pressed,
        repeat: false,
        modifiers: Modifiers::CTRL,
    };
    let before = surface.app.profile.volume;
    surface.frame(vec![press(true)]);
    assert_eq!(surface.app.profile.volume, before);
    assert_eq!(surface.app.profile.local_bindings[3], "Control+PageUp");
    surface.frame(vec![press(false)]);
    surface.app.go(Page::Library);
    surface.frame(vec![press(true)]);
    assert!(surface.app.profile.volume > before);
    surface.app.save();
    assert_eq!(
        Profile::load(data.path()).unwrap().local_bindings[3],
        "Control+PageUp"
    );
}

#[tokio::test]
async fn nested_player_and_queue_return_to_the_same_local_view_at_all_window_sizes() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let app = App::new(
        Context::default(),
        Handle::current(),
        data.path().into(),
        Profile::default(),
        vec![],
        Integration::default(),
    );
    let mut surface = Surface {
        app,
        size: vec2(1180., 790.),
        time: 0.,
    };
    for size in [vec2(1180., 790.), vec2(880., 600.), vec2(1620., 920.)] {
        surface.size = size;
        surface.app.profile.roots = vec![data.path().to_owned()];
        surface.settle();
        let library = surface.text("我的音乐");
        let logo = surface.text("Hydrogen");
        assert!(!library.intersects(logo));
        surface.click(library.center());
        assert_eq!(surface.app.page, Page::Library);
        let song = Track {
            title: "Offline".into(),
            artists: vec!["Hydrogen".into()],
            id: "local-proof".into(),
            path: Some("track.flac".into()),
            duration_ms: 7500,
            ..Track::default()
        };
        surface.app.library = vec![song.clone()];
        surface.app.profile.queue.replace(vec![song], 0);
        surface.app.lines = crate::lyrics::parse("[00:00.000]晨光\n[00:04.000]远方", "", "");
        surface.app.now_playing.words_changed(&surface.app.lines);
        surface.settle();
        let refresh = pos2(296., surface.text("全部").center().y);
        let before = surface.app.scan_seq.load(Ordering::Relaxed);
        surface.click(refresh);
        assert_eq!(surface.app.scan_seq.load(Ordering::Relaxed), before + 1);
        surface.click(refresh);
        assert_eq!(surface.app.scan_seq.load(Ordering::Relaxed), before + 1);
        surface.app.scanning = false;
        surface.app.profile.roots.clear();
        let widget = surface.text("VOLUME");
        assert!(widget.center().y > size.y - 103.);
        let center = pos2(size.x * 0.5, size.y - 67.5);
        surface.click(center + vec2(266., 0.));
        assert!(surface.app.queue_open);
        surface.frame(Vec::new());
        assert!(surface.text("当前播放").bottom() < widget.top());
        surface.click(center + vec2(266., 0.));
        assert!(!surface.app.queue_open);
        surface.click(center - vec2(300., 0.));
        assert_eq!(surface.app.page, Page::Lyrics);
        surface.time += 1.;
        assert!(surface.text("晨光").left() > size.x * 0.3);
        surface.click(pos2(144., 170.));
        assert!(surface.app.now_playing.detail);
        surface.click(logo.center());
        assert_eq!(surface.app.page, Page::Library);
        assert!(!surface.app.now_playing.detail);
        surface.time += 0.5;
        let recognize = surface.text("听歌识曲");
        surface.click(recognize.center());
        assert_eq!(surface.app.page, Page::Recognize);
        surface.settle();
        let hint = if cfg!(windows) {
            "点击识别系统音频"
        } else {
            "点击使用麦克风识别"
        };
        assert!(surface.text(hint).bottom() < size.y - 103.);
        assert!(surface.text("从文件识别").right() < size.x);
    }
}

fn offline_surface(dir: &std::path::Path) -> Surface {
    use super::*;
    let app = App::new(
        Context::default(),
        Handle::current(),
        dir.to_owned(),
        Profile::default(),
        vec![],
        Integration::default(),
    );
    let mut surface = Surface {
        app,
        size: vec2(1180., 790.),
        time: 0.,
    };
    surface.settle();
    surface
}

#[test]
fn title_and_caption_fonts_cover_mixed_alphabets_and_combining_marks() {
    use super::*;
    let ctx = Context::default();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/assets/fonts/SourceHanSansCN-Heavy.otf");
    let captions = serde_json::from_value(json!({
        "desktop": {"font": path}, "taskbar": {"font": path}
    }))
    .unwrap();
    theme::install(&ctx, Some(&path), &captions);
    let _ = ctx.run(RawInput::default(), |ctx| {
        ctx.fonts_mut(|fonts| {
            for font in [
                egui::FontId::proportional(18.),
                egui::FontId::monospace(18.),
                theme::heavy(18.),
                theme::display(18.),
                theme::geo(18.),
                theme::digits(18.),
                egui::FontId::new(18., egui::FontFamily::Name("desktop-lyrics".into())),
                egui::FontId::new(18., egui::FontFamily::Name("taskbar-lyrics".into())),
            ] {
                assert!(
                    fonts.has_glyphs(
                        &font,
                        "音乐 한글 별빛 가힣 LUCY OST Part.3 твой Ё ї ґ Ә Ά Ǎ ḃ \u{0306}"
                    ),
                    "{font:?}"
                );
            }
            assert!(fonts.has_glyphs(
                &egui::FontId::proportional(18.),
                egui_phosphor::regular::PLAY
            ));
        });
    });
}

#[tokio::test]
async fn player_and_fm_draw_decomposed_metadata_like_precomposed_letters() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    let title = "Когда душе твоеи\u{306} больно";
    s.app.profile.queue.replace(
        vec![Track {
            id: "local-accent".into(),
            title: title.into(),
            artists: vec!["Cafe\u{301}".into()],
            album: "カ\u{3099} 한 ①".into(),
            path: Some("local.flac".into()),
            ..Default::default()
        }],
        0,
    );
    s.app.loaded = "local-accent".into();
    s.app.lines = crate::lyrics::parse("[00:00]Первая строка", "", "");
    s.app.now_playing.words_changed(&s.app.lines);
    s.app.fm = true;
    s.app.now_playing.local_radio = true;
    for page in [Page::Lyrics, Page::Fm] {
        s.app.go(page);
        assert_eq!(s.app.page, page);
        s.settle();
        let frame = s.frame(vec![]);
        assert!(visible_label(&frame, "Когда душе твоей больно").is_some());
        assert!(visible_label(&frame, "Café").is_some());
        if page == Page::Fm {
            assert!(visible_label(&frame, "ガ 한 ①").is_some());
        }
    }
    assert_eq!(s.app.profile.queue.current().unwrap().title, title);
}

#[test]
fn cover_crop_keeps_the_center_and_uses_one_scale_for_both_axes() {
    for (image, area) in [
        (vec2(960., 640.), vec2(320., 320.)),
        (vec2(640., 960.), vec2(320., 320.)),
        (vec2(800., 800.), vec2(320., 180.)),
        (vec2(800., 800.), vec2(320., 320.)),
    ] {
        let uv = theme::cover_uv(image, area);
        assert_eq!(uv.center(), pos2(0.5, 0.5));
        let scale = area / (uv.size() * image);
        assert!((scale.x - scale.y).abs() < 0.0001);
        assert_eq!(uv.size().max_elem(), 1.);
    }
}

#[tokio::test]
async fn highlighted_ink_is_centered_for_one_line_and_wrapped_multilingual_lyrics() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    s.app.profile.queue.replace(
        vec![Track {
            id: "lyrics".into(),
            title: "별빛".into(),
            path: Some("local.flac".into()),
            duration_ms: 12000,
            ..Default::default()
        }],
        0,
    );
    s.app.loaded = "lyrics".into();
    s.app.profile.show_romanization = true;
    s.app.profile.lyric_blur = true;
    s.app.go(Page::Lyrics);
    for (text, translation, romanization) in [
        ("雾里看花", "", ""),
        ("달빛 아래 걷는 우리", "月光下", "dalbit arae"),
        ("The night train passes through a very long tunnel before it returns to the coast again and the distant lights appear", "远方灯火", ""),
    ] {
        let timed = |s: &str| format!("[00:00.000]{s}");
        s.app.lines = crate::lyrics::parse(&format!("{}\n[00:05.000]随后", timed(text)), &timed(translation), &timed(romanization));
        s.app.now_playing.words_changed(&s.app.lines);
        s.settle();
        let frame = s.frame(vec![]);
        let mut ink = Rect::NOTHING;
        let mut bar = Rect::NOTHING;
        for s in &frame.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                if !t.galley.text().is_empty() && [text, translation, romanization].contains(&t.galley.text()) {
                    ink |= t.galley.mesh_bounds.translate(t.pos.to_vec2());
                    bar = s.clip_rect;
                }
            }
        }
        assert!(ink.is_positive() && bar.contains_rect(ink));
        assert!((ink.center().y - bar.center().y).abs() < 0.6, "{ink:?} inside {bar:?}");
    }
}

#[tokio::test]
async fn player_tools_keep_their_slots_when_lyrics_are_locked_and_tracks_change() {
    use super::*;
    use crate::audio::Mode;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    s.size = vec2(1312., 904.);
    s.app.profile.queue.replace(
        vec![Track {
            id: "local-fixture".into(),
            path: Some("track.flac".into()),
            title: "Signal".into(),
            duration_ms: 7500,
            ..Default::default()
        }],
        0,
    );
    s.app.lines = crate::lyrics::parse(
        "[00:00.000]晨光",
        "[00:00.000]Morning",
        "[00:00.000]chen guang",
    );
    s.app.now_playing.words_changed(&s.app.lines);
    s.app.profile.music_video = true;
    s.app.overlay_locked = true;
    s.app.go(Page::Lyrics);
    s.settle();
    let vh = s.size.y * 0.01;
    let panel = App::player_panel_rect(Rect::from_min_size(egui::Pos2::ZERO, s.size));
    let at = |i: i32| panel.right_bottom() + vec2(25., -(3.25 + i as f32 * 5.5) * vh);
    s.frame(vec![Event::PointerMoved(panel.center())]);
    s.settle();
    assert!(s.text("词").center().distance(at(2)) < 4.);
    s.click(at(2));
    assert!(s.app.profile.overlay && s.app.overlay_locked);
    s.click(at(1));
    assert!(s.app.queue_open);
    for expected in [Mode::Loop, Mode::Repeat, Mode::Shuffle, Mode::Sequential] {
        s.click(at(3));
        assert_eq!(s.app.profile.queue.mode, expected);
        assert!(s.app.queue_open && s.app.overlay_locked);
    }
    s.click(at(1));
    assert!(!s.app.queue_open);
    s.click(at(6));
    assert!(s.app.profile.hide_original);
    s.click(at(6));
    s.click(at(7));
    s.click(at(8));
    assert!(
        !s.app.profile.hide_original
            && !s.app.profile.show_translation
            && s.app.profile.show_romanization
    );
    assert!(visible_label(&s.frame(Vec::new()), "MV").is_none());
    s.app.account.likes = Some(HashSet::new());
    s.app.profile.queue.tracks[0].mv_id = 123;
    s.settle();
    assert!(s.text("MV").center().distance(at(11)) < 4.);
    s.click(at(6));
    assert!(s.app.liked(s.app.profile.queue.current().unwrap()));
    s.click(at(7));
    assert!(s.app.profile.hide_original);
    s.app.save();
    assert!(Profile::load(data.path()).unwrap().hide_original);
    s.click(at(10));
    assert!(s.app.background.editing());
}

#[tokio::test]
async fn mini_player_changes_keep_queue_open_and_like_column_conditional() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    s.app.profile.queue.replace(
        vec![Track {
            id: "offline".into(),
            path: Some("song.flac".into()),
            title: "Signal".into(),
            ..Default::default()
        }],
        0,
    );
    let origin = pos2(s.size.x / 2. - 340., s.size.y - 67.5);
    s.settle();
    s.click(origin + vec2(606., 0.));
    s.click(origin + vec2(522., 0.));
    assert_eq!(s.app.profile.queue.mode, crate::audio::Mode::Loop);
    assert!(s.app.queue_open);
    s.click(origin + vec2(564., 0.));
    assert!(s.app.profile.overlay && s.app.queue_open);
    s.click(pos2(12., 425.));
    assert!(!s.app.queue_open);
    s.app.account.likes = Some(HashSet::new());
    s.settle();
    s.click(origin + vec2(479., 0.));
    assert!(s.app.liked(s.app.profile.queue.current().unwrap()));
    s.click(origin + vec2(647., 0.));
    assert!(s.app.queue_open);
}

#[tokio::test]
async fn anonymous_tabs_do_not_issue_protected_requests_or_lose_the_default_home() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    let home = surface.text("最新歌曲");
    for tab in ["云盘", "心动", "一起听", "我的音乐"] {
        let target = surface.text(tab);
        surface.click(target.center());
        assert_eq!(surface.app.page, Page::Account);
        assert!(
            !surface.app.fm_loading
                && !surface.app.room.active
                && surface.app.catalog.source.is_none()
        );
        if tab != "我的音乐" {
            assert_eq!(surface.app.notice.as_ref().unwrap().0, "请先登录");
        }
        surface.settle();
        assert!(surface.text("以网易云账号登录").left() > 45.);
        surface.app.go_back();
        surface.settle();
        assert_eq!(surface.text("最新歌曲"), home);
    }
    surface.app.go(Page::Settings);
    surface.app.profile.navigation[0] = false;
    surface.app.go_back();
    assert_eq!(surface.app.page, Page::Account);
    surface.app.profile.roots.push(data.path().into());
    surface.app.go(Page::Home);
    assert_eq!(surface.app.page, Page::Library);
}

#[tokio::test]
async fn out_in_never_draws_a_new_catalog_under_the_outgoing_route() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    let title = surface.text("Hydrogen");
    let from = surface.text("最新歌曲");
    surface.app.go(Page::Search);
    surface.app.catalog.heading = "晨光".into();
    let early = surface.frame(vec![]);
    assert_eq!(visible_label(&early, "Hydrogen"), Some(title));
    assert!(visible_label(&early, "最新歌曲").unwrap().left() < from.left());
    assert!(visible_label(&early, "搜索内容：晨光").is_none());
    surface.time += 0.16;
    let opening = surface.frame(vec![]);
    let moving = visible_label(&opening, "搜索内容：晨光").unwrap();
    assert!(visible_label(&opening, "最新歌曲").is_none());
    assert!(visible_label(&opening, "歌曲").is_none());
    surface.settle();
    assert!(surface.text("搜索内容：晨光").left() < moving.left());
    assert!(surface.text("歌曲").right() < surface.text("专辑").left());
    surface.app.go_back();
    let returning = surface.frame(vec![]);
    assert!(visible_label(&returning, "搜索内容：晨光").unwrap().left() > 121.);
    surface.app.go(Page::Account);
    surface.app.go(Page::Recognize);
    surface.settle();
    assert!(surface.text("识别时长").left() >= 45.);
    assert!(visible_label(&surface.frame(vec![]), "以网易云账号登录").is_none());
    assert_eq!(surface.text("Hydrogen"), title);
}

#[tokio::test]
async fn protected_views_keep_their_own_controls_and_cloud_selection_can_be_cancelled() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    surface.app.account.uid = 7;
    surface.app.room.active = true;
    surface.app.go(Page::Room);
    surface.settle();
    assert!(surface.text("同一首歌，同一个此刻").left() >= 45.);
    surface.app.go(Page::Cloud);
    let payload = json!({"data":[{"songId":42,"fileName":"Signal.flac","simpleSong":{"id":42,"name":"Signal"}}],"count":1});
    surface.app.catalog.songs = crate::tracks(&payload);
    collections::cloud_info(&mut surface.app.catalog, &payload);
    surface.settle();
    assert!(surface.text("我的云盘").right() < surface.size.x / 2.);
    surface.click(pos2(1130., 127.));
    assert!(surface.app.catalog.selected.contains("42"));
    surface.settle();
    let delete = surface.text("删除");
    surface.click(delete.center());
    surface.settle();
    let cancel = surface.text("取消");
    surface.click(cancel.center());
    surface.settle();
    assert!(surface.app.confirm.is_none());
    assert_eq!(surface.app.catalog.songs[0].id, "42");
    let clear = surface.text("全部取消");
    surface.click(clear.center());
    assert!(surface.app.catalog.selected.is_empty());
    surface.app.go(Page::Fm);
    surface.settle();
    assert!(surface.text("刷新私人 FM").right() < 1180.);
}

#[tokio::test]
async fn queue_reopening_and_replacement_interrupt_the_delayed_clear() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    let song = Track {
        id: "one".into(),
        title: "本地曲目".into(),
        path: Some("offline.flac".into()),
        ..Default::default()
    };
    surface.app.profile.queue.replace(vec![song.clone()], 0);
    surface.app.queue_open = true;
    surface.settle();
    let label = surface.text("当前播放");
    let delete = pos2(label.left() + 276., label.center().y);
    surface.click(delete);
    assert!(!surface.app.queue_open && surface.app.profile.queue.current().is_some());
    surface.app.queue_open = true;
    surface.settle();
    assert_eq!(surface.text("当前播放"), label);
    surface.click(delete);
    surface.app.profile.queue.replace(
        vec![Track {
            id: "two".into(),
            ..song
        }],
        0,
    );
    surface.app.play_seq += 1;
    surface.settle();
    assert_eq!(surface.app.profile.queue.current().unwrap().id, "two");
    surface.app.queue_open = true;
    surface.settle();
    surface.click(delete);
    surface.settle();
    assert!(surface.app.profile.queue.current().is_none());
    assert!(visible_label(&surface.frame(vec![]), "VOLUME").is_none());
}

#[tokio::test]
async fn preview_limit_hover_bridge_and_dismissal_do_not_depend_on_search_pagination() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    surface.app.go(Page::Recognize);
    surface.app.profile.search_limit = 1;
    surface.app.home.latest = ["第一首", "第二首"]
        .map(|title| Track {
            title: title.into(),
            id: title.into(),
            duration_ms: 65000,
            ..Default::default()
        })
        .to_vec();
    surface.settle();
    let search = surface.text("SEARCH").center();
    surface.frame(vec![Event::PointerMoved(search)]);
    surface.settle();
    assert!(surface.text("第一首").left() < surface.text("1:05").left());
    assert!(visible_label(&surface.frame(vec![]), "第二首").is_none());
    surface.frame(vec![Event::PointerMoved(search + vec2(0., 15.))]);
    surface.settle();
    assert!(surface.text("RECOMMEND").top() > search.y);
    surface.frame(vec![Event::PointerMoved(pos2(900., 400.))]);
    surface.settle();
    assert!(visible_label(&surface.frame(vec![]), "RECOMMEND").is_none());
}

#[tokio::test]
async fn preview_keeps_two_lines_per_song_and_scrolls_under_a_fixed_heading() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    for size in [vec2(1401., 1025.), vec2(880., 600.)] {
        let mut s = offline_surface(data.path());
        s.app.go(Page::Recognize);
        s.app.home.latest = (1..=10)
            .map(|i| Track {
                id: i.to_string(),
                title: format!("晨光 {i}"),
                artists: vec![format!("歌手 {i}")],
                duration_ms: 203000,
                ..Default::default()
            })
            .collect();
        s.size = size;
        s.settle();
        let input = s.text("SEARCH").center();
        s.frame(vec![Event::PointerMoved(input)]);
        s.settle();
        let header = s.text("RECOMMEND");
        let first = s.text("晨光 1");
        let artist = s.text("歌手 1");
        assert!(header.bottom() < first.top() && first.bottom() < artist.top());
        assert!((first.center().x - artist.center().x).abs() < 2.);
        assert!(artist.bottom() < s.text("晨光 2").top());
        assert!(visible_label(&s.frame(vec![]), "晨光 10").is_none());
        s.frame(vec![
            Event::PointerMoved(artist.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -380.),
                modifiers: Modifiers::NONE,
            },
        ]);
        s.settle();
        assert_eq!(s.text("RECOMMEND"), header);
        assert!(s.text("歌手 10").bottom() < size.y);
    }
}

#[tokio::test]
async fn artist_sidebar_keeps_detail_open_and_guest_collections_require_login() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    s.app.go(Page::Detail);
    s.app.catalog.heading = "晨光乐队".into();
    s.app.catalog.detail = Some(Card::new(Kind::Artist, 17, "晨光乐队"));
    s.app.catalog.loading = true;
    s.settle();
    let local = s.text("本地管理");
    assert!(local.right() < s.text("晨光乐队").left());
    let downloads = s.text("下载管理");
    s.click(downloads.center());
    assert!(s.text("正在下载").right() < s.text("热门单曲").left());
    s.app.catalog.loading = false;
    s.click(local.center());
    assert!(s.text("本地喜欢").right() < s.text("晨光乐队").left());
    let collection = s.text("收藏");
    s.click(collection.center());
    assert_eq!(s.app.page, Page::Account);
    assert!(!s.app.shelf.loading && s.app.shelf.items.is_empty());
    s.app.go_back();
    s.settle();
    assert_eq!(s.app.page, Page::Detail);
    assert!(s.text("本地管理").right() < s.text("晨光乐队").left());
}

#[tokio::test]
async fn slider_drag_follows_the_visible_track_in_full_and_mini_players() {
    use super::*;
    let data = tempfile::tempdir().unwrap();
    let mut s = offline_surface(data.path());
    s.app.profile.queue.replace(
        vec![Track {
            id: "active".into(),
            title: "晨光".into(),
            path: Some("track.flac".into()),
            duration_ms: 180_000,
            ..Default::default()
        }],
        0,
    );
    s.app.loaded = "active".into();
    s.app.go(Page::Library);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for (size, rail) in [
        (
            vec2(880., 600.),
            Rect::from_min_size(pos2(66., 432.), vec2(210., 8.)),
        ),
        (
            vec2(1562., 1024.),
            Rect::from_min_size(pos2(72., 701.), vec2(375., 13.)),
        ),
    ] {
        s.size = size;
        s.settle();
        let mini = pos2(size.x * 0.5, size.y - 101.);
        s.frame(vec![Event::PointerMoved(mini)]);
        s.settle();
        assert!(s.text("00:00 / 03:00").left() < mini.x);
        s.frame(vec![button(mini, true)]);
        let quarter = mini - vec2(170., 0.);
        s.frame(vec![Event::PointerMoved(quarter)]);
        assert_eq!(s.app.pending_seek, Some(45000));
        s.frame(vec![button(quarter, false)]);
        s.app.go(Page::Lyrics);
        s.settle();
        let at = rail.center();
        s.frame(vec![Event::PointerMoved(at)]);
        s.frame(vec![button(at, true)]);
        let p = rail.left_center() + vec2(rail.width() * 0.75, 0.);
        s.frame(vec![Event::PointerMoved(p)]);
        assert!(s.app.pending_seek.unwrap().abs_diff(135000) < 500);
        assert!(s.text("03:00").bottom() < at.y);
        s.frame(vec![Event::PointerMoved(
            rail.right_center() + vec2(10., 0.),
        )]);
        assert_eq!(s.app.pending_seek, Some(180000));
        s.frame(vec![button(p, false)]);
        s.app.go_back();
    }
}

#[tokio::test]
async fn confirm_runs_once_and_backdrop_or_escape_never_approves() {
    let data = tempfile::tempdir().unwrap();
    let mut surface = offline_surface(data.path());
    surface.app.ask("确认退出？".into(), |app| app.scanned += 1);
    surface.settle();
    surface.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    surface.settle();
    assert!(surface.app.confirm.is_none());
    assert_eq!(surface.app.scanned, 0);
    for accept in [false, true] {
        surface
            .app
            .ask("结束一起听？房间会立即解散。".into(), |app| {
                app.scanned += 1
            });
        surface.settle();
        assert!(surface.text("结束一起听").bottom() < surface.text("房间会立即解散。").top());
        let target = if accept {
            surface.text("确认").center()
        } else {
            pos2(80., 80.)
        };
        surface.click(target);
        surface.click(target);
        surface.settle();
        assert!(surface.app.confirm.is_none());
        assert_eq!(surface.app.scanned, usize::from(accept));
    }
}
