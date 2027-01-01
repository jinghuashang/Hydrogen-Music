use egui::{
    pos2, vec2, Align2, Color32, Context, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Rect, Response, RichText, Sense, Stroke, Ui,
};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    path::Path,
    sync::LazyLock,
    time::Duration,
};

pub const INK: Color32 = Color32::BLACK;
pub const MUTED: Color32 = Color32::from_gray(100);
pub const PAPER: Color32 = Color32::from_rgb(225, 240, 240);
pub const SKY: Color32 = Color32::from_rgb(195, 220, 226);
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(82, 82, 82, 82);
pub const ERROR: Color32 = Color32::from_rgb(150, 47, 35);
pub const ACCENT: Color32 = Color32::from_rgb(36, 66, 72);

fn named(name: &'static str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}
pub fn display(size: f32) -> FontId {
    named("Gilroy", size)
}
pub fn geo(size: f32) -> FontId {
    named("Geometos", size)
}
pub fn digits(size: f32) -> FontId {
    named("Bender", size)
}
pub fn heavy(size: f32) -> FontId {
    named("Heavy", size)
}

pub fn backdrop(ui: &Ui, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    for (y, color) in [
        (rect.top(), SKY),
        (rect.center().y, Color32::from_rgb(223, 237, 240)),
        (rect.bottom(), SKY),
    ] {
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 2, i + 1, i + 3);
    }
    ui.painter().add(mesh);
}

pub fn corners(ui: &Ui, rect: Rect, length: f32, stroke: Stroke) {
    for point in [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ] {
        corner(ui, point, rect.center(), length, stroke);
    }
}
pub(super) fn corner(ui: &Ui, point: egui::Pos2, center: egui::Pos2, length: f32, stroke: Stroke) {
    let offset = center - point;
    let d = vec2(offset.x.signum(), offset.y.signum()) * length;
    ui.painter()
        .line_segment([point, point + vec2(d.x, 0.)], stroke);
    ui.painter()
        .line_segment([point, point + vec2(0., d.y)], stroke);
}
pub fn marks(ui: &Ui, rect: Rect, side: f32, filled: bool) {
    for point in [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ] {
        let mark = Rect::from_center_size(point, egui::Vec2::splat(side));
        if filled {
            ui.painter().rect_filled(mark, 0., INK);
        } else {
            ui.painter()
                .rect_stroke(mark, 0., Stroke::new(1_f32, INK), egui::StrokeKind::Inside);
        }
    }
}
pub fn shadow(ui: &Ui, rect: Rect, radius: u8, hover: f32) {
    let shadow = egui::epaint::Shadow {
        offset: [0, (6. + 4. * hover) as i8],
        blur: (18. + 6. * hover) as u8,
        spread: 0,
        color: Color32::from_black_alpha((36. + hover * 10.) as u8),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
}

pub fn hit(ui: &mut Ui, rect: Rect, title: &str) -> Response {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.has_focus() {
        corners(ui, rect, 5., Stroke::new(1_f32, ACCENT));
    }
    if title.is_empty() {
        response
    } else {
        response.on_hover_text(crate::nfc(title))
    }
}

pub fn play_triangle(ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
    let points = [vec2(-0.32, -0.5), vec2(0.46, 0.), vec2(-0.32, 0.5)];
    ui.painter().add(egui::Shape::closed_line(
        points.map(|p| center + p * size).into(),
        Stroke::new((size * 0.052).max(0.8), color),
    ));
}
pub fn region(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash) -> Ui {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

pub(super) fn label_job(
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple(
        crate::nfc(text).into_owned(),
        FontId::proportional(size),
        color,
        width,
    )
}

pub fn label_at(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32, align: Align2) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut job = label_job(text, size, color, r.width());
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    let pos = align.align_size_within_rect(galley.size(), r).min;
    p.galley(pos, galley, color);
}

pub(super) fn install(
    ctx: &Context,
    custom: Option<&Path>,
    captions: &super::overlay::OverlaySettings,
) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts.font_data.insert(
        "source-han".into(),
        FontData::from_static(include_bytes!(
            "../../../../src/assets/fonts/SourceHanSansCN-Bold.otf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "Heavy".into(),
        FontData::from_static(include_bytes!(
            "../../../../src/assets/fonts/SourceHanSansCN-Heavy.otf"
        ))
        .into(),
    );
    for (name, woff) in [
        (
            "Gilroy",
            &include_bytes!("../../../../src/assets/fonts/Gilroy-ExtraBold.woff")[..],
        ),
        (
            "Geometos",
            &include_bytes!("../../../../src/assets/fonts/Geometos.woff")[..],
        ),
        (
            "Bender",
            &include_bytes!("../../../../src/assets/fonts/Bender-Bold.woff")[..],
        ),
    ] {
        let data = wuff::decompress_woff1(woff).expect("无法解包内置字体");
        fonts
            .font_data
            .insert(name.into(), FontData::from_owned(data).into());
    }
    for name in ["Heavy", "Gilroy", "Geometos", "Bender"] {
        fonts.families.insert(
            FontFamily::Name(name.into()),
            vec![name.into(), "source-han".into()],
        );
    }
    let custom = custom
        .and_then(|p| std::fs::read(p).ok())
        .filter(|data| ttf_parser::Face::parse(data, 0).is_ok());
    if let Some(bytes) = custom {
        fonts
            .font_data
            .insert("custom".into(), FontData::from_owned(bytes).into());
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let names = fonts.families.entry(family.clone()).or_default();
        names.insert(0, "source-han".into());
        if family == FontFamily::Monospace {
            names.insert(0, "Bender".into());
        }
        if fonts.font_data.contains_key("custom") {
            names.insert(0, "custom".into());
        }
    }
    captions.register_fonts(&mut fonts);
    // 所有字体族共用末级回退，包括自选桌面/任务栏歌词。保留原字体和图标的优先级。
    static FALLBACKS: LazyLock<[(&str, Vec<u8>); 2]> = LazyLock::new(|| {
        [
            (
                "hangul",
                &include_bytes!("../../assets/NotoSansKR-Hangul-Bold.woff")[..],
            ),
            (
                "alphabet",
                &include_bytes!("../../assets/NotoSans-LatinGreekCyrillic-Bold.woff")[..],
            ),
        ]
        .map(|(name, bytes)| {
            let data = wuff::decompress_woff1(bytes).expect("无法解包内置回退字体");
            (name, data)
        })
    });
    for (name, data) in FALLBACKS.iter() {
        fonts
            .font_data
            .insert((*name).into(), FontData::from_static(data).into());
        for family in fonts.families.values_mut() {
            family.push((*name).into());
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::light());
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(9., 7.);
        s.spacing.interact_size.y = 27.;
        s.spacing.button_padding = vec2(10., 5.);
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(15.));
        let v = &mut s.visuals;
        v.image_loading_spinners = false;
        v.override_text_color = Some(INK);
        v.panel_fill = SKY;
        v.window_fill = PAPER;
        v.window_corner_radius = 0.into();
        v.extreme_bg_color = Color32::from_white_alpha(98);
        v.window_stroke = Stroke::new(1_f32, Color32::from_black_alpha(100));
        v.widgets.inactive.bg_fill = HOVER;
        v.widgets.hovered.bg_fill = Color32::from_white_alpha(160);
        v.widgets.active.bg_fill = Color32::from_white_alpha(200);
        v.selection.bg_fill = Color32::from_rgb(141, 200, 204);
        v.widgets.inactive.weak_bg_fill = HOVER;
        v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(160);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = 0.into();
            w.bg_stroke = Stroke::NONE;
        }
    });
}

pub(super) fn press_scale(r: &Response) -> f32 {
    1. - 0.1
        * r.ctx.animate_bool_with_time_and_easing(
            r.id.with("press"),
            r.is_pointer_button_down_on(),
            0.2,
            super::motion::css,
        )
}

pub fn icon(ui: &mut Ui, code: &str, title: &str, size: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(size + 11., size + 11.), Sense::click());
    let color = if r.hovered() || r.has_focus() {
        ACCENT
    } else {
        INK
    };
    if r.has_focus() {
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 1.,
            Stroke::new(1_f32, ACCENT),
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        code,
        FontId::proportional(size * press_scale(&r)),
        color,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(title)
}

pub fn action(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(INK)
            .min_size(vec2(0., 33.)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

// 与 RecListItem.vue 相同的 24 单位圆弧和直角箭头，整个 20 px 区域可点击。
pub fn reload(ui: &mut Ui, rect: Rect, busy: bool) -> bool {
    refresh_arrow(ui, rect, busy, false)
}

fn refresh_arrow(ui: &mut Ui, rect: Rect, busy: bool, manual: bool) -> bool {
    let id = ui.next_auto_id().with("refresh");
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(rect, id, if busy { Sense::hover() } else { Sense::click() });
    let hover = response.hovered() && !busy;
    let angle = if busy && manual {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        ui.input(|i| i.time.fract() as f32) * TAU
    } else {
        ui.ctx()
            .animate_bool_with_time(response.id.with("spin"), hover, 0.35)
            * FRAC_PI_2
    };
    let scale = 14. / 24.
        * if response.is_pointer_button_down_on() {
            0.9
        } else {
            1.0
        };
    let point =
        |x: f32, y: f32| rect.center() + egui::emath::Rot2::from_angle(angle) * vec2(x, y) * scale;
    let color = Color32::from_gray(if hover || response.has_focus() {
        10
    } else {
        72
    });
    let stroke = Stroke::new(
        1.8 * scale,
        if busy {
            color.gamma_multiply(0.6)
        } else {
            color
        },
    );
    let arc = (0..=28)
        .map(|i| {
            let a = i as f32 * TAU / 32.;
            point(a.cos() * 8., a.sin() * 8.)
        })
        .collect();
    ui.painter().add(egui::Shape::line(arc, stroke));
    ui.painter().add(egui::Shape::line(
        vec![point(8., -7.5), point(8., -4.), point(4.5, -4.)],
        stroke,
    ));
    response
        .on_hover_cursor(if busy {
            CursorIcon::NotAllowed
        } else {
            CursorIcon::PointingHand
        })
        .on_hover_text(if busy { "刷新中" } else { "刷新" })
        .clicked()
        && !busy
}

pub fn section(ui: &mut Ui, en: &str, title: &str, busy: bool) -> bool {
    let unit = ui.ctx().content_rect().width() / 100.;
    let (_, header) = ui.allocate_space(vec2(ui.available_width(), 20. + 2.5 * unit + 6.));
    let center = header.top() + 10.;
    let w = (header.width() - 36.) * (20. * unit) / (header.width() + 20. * unit);
    let h = unit * 0.88 + 2.;
    let label = Rect::from_min_size(
        pos2(header.left(), center - h * 0.5),
        vec2(w.max(130.).min(header.width() * 0.6), h),
    );
    ui.painter().rect_filled(label, 0., INK);
    ui.painter().text(
        label.left_center() + vec2(2., 0.),
        Align2::LEFT_CENTER,
        en,
        geo((unit * 0.7).max(7.)),
        Color32::WHITE,
    );
    let rect = Rect::from_min_size(header.right_top() - vec2(20., 0.), vec2(20., 20.));
    ui.painter().hline(
        label.right() + 6.0..=rect.left() - 10.,
        center,
        Stroke::new(1_f32, Color32::from_gray(176)),
    );
    label_at(
        ui,
        Rect::from_min_max(header.min + vec2(0., 18.), header.max - vec2(0., 4.)),
        title,
        unit * 2.1,
        INK,
        Align2::LEFT_CENTER,
    );
    refresh_arrow(ui, rect, busy, true)
}

pub fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60)
}

// 对应 object-fit: cover；缩放比例由同一条长边约束，超出部分从两侧等量裁切。
pub(super) fn cover_uv(source: egui::Vec2, target: egui::Vec2) -> Rect {
    let ratios = target / source;
    Rect::from_center_size(pos2(0.5, 0.5), ratios / ratios.max_elem())
}

pub fn art(ui: &Ui, rect: Rect, uri: &str, label: &str) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 0., Color32::from_rgb(178, 209, 214));
    if uri.starts_with("https://") || uri.starts_with("http://") {
        let image = egui::Image::new(uri.replacen("http://", "https://", 1));
        if let Ok(egui::load::TexturePoll::Ready { texture }) =
            image.load_for_size(ui.ctx(), rect.size())
        {
            painter.image(
                texture.id,
                rect,
                cover_uv(texture.size, rect.size()),
                Color32::WHITE,
            );
        }
    } else {
        let c = rect.center();
        let size = rect.width().min(rect.height());
        painter.circle_filled(c, size * 0.43, INK);
        for r in [0.23, 0.29, 0.35, 0.40] {
            painter.circle_stroke(
                c,
                size * r,
                Stroke::new(0.7_f32, Color32::from_rgb(58, 77, 82)),
            );
        }
        painter.circle_filled(c, size * 0.17, PAPER);
        painter.circle_filled(c, size * 0.032, INK);
        if size >= 130. {
            painter.text(
                rect.left_bottom() + vec2(9., -6.),
                Align2::LEFT_BOTTOM,
                label,
                FontId::monospace(10.),
                INK,
            );
        }
    }
}
