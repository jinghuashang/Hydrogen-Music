use super::*;
use panels::{font_select, number_field, selector, setting, switch};

type Rgb = [u8; 3];

#[derive(Serialize, Deserialize)]
#[serde(default = "Default::default", rename_all = "camelCase")]
pub(super) struct Style<const BAR: bool> {
    size: f32,
    align: usize,
    automatic: bool,
    color: Rgb,
    background: bool,
    background_color: Rgb,
    background_alpha: u8,
    font: Option<PathBuf>,
    #[serde(skip)]
    font_changed: bool,
    heavy: bool,
    regular: bool,
    italic: bool,
    spacing: f32,
    shadow: bool,
    stroke: bool,
    stroke_color: Rgb,
    stroke_width: f32,
    pub(super) karaoke: bool,
    karaoke_color: Rgb,
    glow: f32,
}

impl<const BAR: bool> Default for Style<BAR> {
    fn default() -> Self {
        Self {
            size: if BAR { 20. } else { 32. },
            align: 1,
            automatic: true,
            color: [20; 3],
            background: false,
            background_color: [28; 3],
            background_alpha: 100,
            font: None,
            font_changed: false,
            heavy: true,
            regular: false,
            italic: false,
            spacing: 0.,
            shadow: true,
            stroke: false,
            stroke_color: [255; 3],
            stroke_width: 2.,
            karaoke: !BAR,
            karaoke_color: if BAR { [232, 56, 79] } else { [49, 194, 124] },
            glow: if BAR { 8. } else { 14. },
        }
    }
}

pub(super) fn number(value: &Value) -> Option<f32> {
    value
        .as_f64()
        .map(|x| x as f32)
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn color(value: &Value) -> Option<Rgb> {
    let raw = value.as_str()?.strip_prefix('#')?;
    if raw.len() != 6 || !raw.is_ascii() {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(raw, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}
fn rgb([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn picker(ui: &mut Ui, name: &str, c: &mut Rgb) -> bool {
    setting(ui, name, 200., |ui| {
        let result = ui.color_edit_button_srgb(c).changed();
        ui.label(
            RichText::new(format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
                .font(theme::digits(14.)),
        );
        result
    })
}
use egui::RichText;

impl<const BAR: bool> Style<BAR> {
    const FAMILY: &'static str = if BAR {
        "taskbar-lyrics"
    } else {
        "desktop-lyrics"
    };
    pub(super) fn import(&mut self, other: &Value, prefix: &str) {
        let get = |suffix: &str| &other[format!("{prefix}{suffix}")];
        self.size = number(get("Size"))
            .unwrap_or(self.size)
            .clamp(Self::MIN_SIZE, Self::MAX_SIZE);
        if let Some(weight) = get("FontWeight").as_str() {
            self.heavy = matches!(weight, "bold" | "700" | "800" | "900");
            self.regular = matches!(weight, "normal" | "400");
        }
        self.align = match get("Align").as_str() {
            Some("left") => 0,
            Some("right") => 2,
            Some("center") => 1,
            _ => self.align,
        };
        if get("Color").is_string() {
            self.automatic = color(get("Color")).is_none();
        }
        self.color = color(get("Color")).unwrap_or(self.color);
        if get("Background").is_string() {
            self.background = color(get("Background")).is_some();
        }
        self.background_color = color(get("Background")).unwrap_or(self.background_color);
        self.background_alpha = number(get("BackgroundAlpha"))
            .map_or(self.background_alpha, |x| x.clamp(0., 100.) as u8);
        self.spacing = number(get("LetterSpacing"))
            .unwrap_or(self.spacing)
            .clamp(-5., 20.);
        self.glow = number(get("GlowRadius"))
            .unwrap_or(self.glow)
            .clamp(0., 24.);
        self.stroke_width = number(get("StrokeWidth"))
            .unwrap_or(self.stroke_width)
            .clamp(0., 6.);
        self.stroke_color = color(get("StrokeColor")).unwrap_or(self.stroke_color);
        self.karaoke_color = color(get("KaraokeColor")).unwrap_or(self.karaoke_color);
        for (name, field) in [
            ("Italic", &mut self.italic),
            ("Shadow", &mut self.shadow),
            ("Stroke", &mut self.stroke),
            ("Karaoke", &mut self.karaoke),
        ] {
            if let Some(value) = get(name).as_bool() {
                *field = value;
            }
        }
    }
    pub(super) fn register(&self, fonts: &mut egui::FontDefinitions) {
        let Some(path) = &self.font else { return };
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        if ttf_parser::Face::parse(&bytes, 0).is_err() {
            return;
        }
        fonts.font_data.insert(
            Self::FAMILY.into(),
            egui::FontData::from_owned(bytes).into(),
        );
        fonts.families.insert(
            FontFamily::Name(Self::FAMILY.into()),
            vec![Self::FAMILY.into(), "source-han".into()],
        );
    }
    const MIN_SIZE: f32 = if BAR { 10. } else { 16. };
    const MAX_SIZE: f32 = if BAR { 40. } else { 64. };
    pub(super) fn adjust_size(&mut self, delta: f32) {
        self.size = (self.size + delta).clamp(Self::MIN_SIZE, Self::MAX_SIZE);
    }
    pub(super) fn controls(&mut self, ui: &mut Ui) -> bool {
        ui.push_id(Self::FAMILY, |ui| {
            let mut changed = number_field(
                ui,
                "歌词字号",
                egui::DragValue::new(&mut self.size)
                    .range(Self::MIN_SIZE..=Self::MAX_SIZE)
                    .suffix(" px"),
            );
            changed |= selector(
                ui,
                "显示位置",
                &mut self.align,
                &[(0, "左侧"), (1, "居中"), (2, "右侧")],
            );
            if font_select(ui, &mut self.font) {
                self.font_changed = true;
                changed = true;
            }
            let mut weight = if self.heavy {
                2
            } else if self.regular {
                0
            } else {
                1
            };
            if selector(
                ui,
                if BAR { "字体样式" } else { "字重" },
                &mut weight,
                &[(2, "粗体"), (1, "中等"), (0, "常规")],
            ) {
                self.heavy = weight == 2;
                self.regular = weight == 0;
                changed = true;
            }
            changed |= switch(ui, "斜体", &mut self.italic);
            changed |= number_field(
                ui,
                if BAR { "字间距(px)" } else { "字间距" },
                egui::DragValue::new(&mut self.spacing)
                    .speed(0.5)
                    .range(if BAR { -5.0..=20. } else { -2.0..=8. })
                    .suffix(" px"),
            );
            changed |= switch(ui, "自动文字颜色", &mut self.automatic);
            if !self.automatic {
                changed |= picker(ui, "文字颜色", &mut self.color);
            }
            changed |= switch(ui, "显示背景", &mut self.background);
            if self.background {
                changed |= picker(ui, "背景颜色", &mut self.background_color);
                changed |= number_field(
                    ui,
                    if BAR {
                        "背景透明度(%)"
                    } else {
                        "背景透明度"
                    },
                    egui::DragValue::new(&mut self.background_alpha)
                        .range(0..=100)
                        .suffix(" %"),
                );
            }
            changed |= switch(ui, if BAR { "文字阴影" } else { "阴影" }, &mut self.shadow);
            changed |= switch(ui, if BAR { "文字描边" } else { "描边" }, &mut self.stroke);
            if self.stroke {
                changed |= picker(ui, "描边颜色", &mut self.stroke_color);
                changed |= number_field(
                    ui,
                    "描边宽度",
                    egui::DragValue::new(&mut self.stroke_width)
                        .speed(0.1)
                        .range(0.0..=6.)
                        .suffix(" px"),
                );
            }
            changed |= switch(
                ui,
                if BAR { "卡拉OK效果" } else { "卡拉OK" },
                &mut self.karaoke,
            );
            if self.karaoke {
                changed |= picker(ui, "卡拉OK颜色", &mut self.karaoke_color);
                changed |= number_field(
                    ui,
                    "晕染半径(px)",
                    egui::DragValue::new(&mut self.glow)
                        .range(0.0..=24.)
                        .suffix(" px"),
                );
            }
            changed
        })
        .inner
    }
    pub(super) fn take_font_change(&mut self) -> bool {
        std::mem::take(&mut self.font_changed)
    }

    fn foreground(&self, ui: &Ui) -> Color32 {
        if !self.automatic {
            return rgb(self.color);
        }
        let dark = if self.background && self.background_alpha > 0 {
            let [r, g, b] = self.background_color;
            0.299 * r as f32 + 0.587 * g as f32 + 0.114 * (b as f32) < 153.
        } else {
            ui.ctx().system_theme() == Some(egui::Theme::Dark)
        };
        Color32::from_gray(if dark { 248 } else { 20 })
    }

    pub(super) fn paint(&self, ui: &Ui, rect: Rect, caption: &Caption<'_>, vertical: bool) {
        let painter = ui.painter();
        let translate = !BAR && !caption.translation.is_empty();
        let width = (rect.width() - if vertical { 4. } else { 52. }).max(10.);
        let height = if translate {
            rect.height() / 1.9
        } else {
            rect.height()
        };
        let mut size = self
            .size
            .min((height - 8.).max(11.))
            .clamp(11., Self::MAX_SIZE);
        let family = FontFamily::Name(Self::FAMILY.into());
        let custom = self.font.is_some()
            && ui
                .ctx()
                .fonts(|fonts| fonts.definitions().families.contains_key(&family));
        let text_color = self.foreground(ui);
        let layout = |size| {
            let font = if custom {
                FontId::new(size, family.clone())
            } else if self.heavy {
                theme::heavy(size)
            } else {
                FontId::proportional(size)
            };
            let mut job = egui::text::LayoutJob::simple(
                crate::nfc(caption.text).into_owned(),
                font,
                text_color,
                if vertical { width } else { f32::INFINITY },
            );
            job.sections[0].format.extra_letter_spacing = self.spacing;
            job.sections[0].format.italics = self.italic;
            job.wrap.break_anywhere = true;
            if !vertical {
                job.wrap.max_rows = 1;
            }
            painter.layout_job(job)
        };
        let mut galley = layout(size);
        while !vertical && galley.size().x > width && size > 11. {
            size = (size * width / galley.size().x)
                .floor()
                .min(size - 1.)
                .max(11.);
            galley = layout(size);
        }
        let mut area = rect.shrink2(vec2(if vertical { 2. } else { 26. }, 0.));
        if translate {
            area.max.y -= size * 0.83;
        }
        let align = match self.align {
            0 => Align2::LEFT_CENTER,
            2 => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        let line = align.align_size_within_rect(galley.size(), area);
        if self.background {
            let [r, g, b] = self.background_color;
            painter.rect_filled(
                rect,
                0.,
                Color32::from_rgba_unmultiplied(
                    r,
                    g,
                    b,
                    (u16::from(self.background_alpha) * 255 / 100).min(255) as u8,
                ),
            );
        }
        let paint = |delta, ink| {
            painter.galley_with_override_text_color(line.min + delta, galley.clone(), ink)
        };
        if self.shadow {
            let light = u32::from(text_color.r()) * 299
                + u32::from(text_color.g()) * 587
                + u32::from(text_color.b()) * 114
                > 153_000;
            let shadow = if light {
                Color32::from_black_alpha(126)
            } else {
                Color32::from_white_alpha(216)
            };
            for d in [vec2(0., 1.5), vec2(-0.8, 0.), vec2(0.8, 0.), vec2(0., -0.8)] {
                paint(d, shadow);
            }
        }
        let highlight = rgb(self.karaoke_color);
        if self.stroke || self.karaoke && self.glow > 0. {
            for i in 0..8 {
                let dir = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                // 底色层的晕染贯穿整句。描边和阴影不进裁剪层，避免长音尾部闪动。
                if self.karaoke && self.glow > 0. {
                    paint(dir * (self.glow * 0.24), highlight.gamma_multiply(0.055));
                }
                if self.stroke && self.stroke_width > 0. {
                    paint(dir * self.stroke_width * 0.5, rgb(self.stroke_color));
                }
            }
        }
        let weight = if self.heavy { 0.65 } else { 0.32 };
        if !self.regular && (custom || !self.heavy) {
            paint(vec2(weight, 0.), text_color);
        }
        paint(egui::Vec2::ZERO, text_color);
        if self.karaoke && caption.progress > 0. {
            let mut fill = rect;
            if vertical {
                fill.max.y = line.top() + caption.progress * line.height();
            } else if caption.progress < 1. {
                fill.max.x = line.left()
                    + if caption.timed_words {
                        sung_width(&galley, caption.progress)
                    } else {
                        line.width() * caption.progress
                    };
            }
            let layer = painter.with_clip_rect(fill);
            layer.galley_with_override_text_color(
                line.min + vec2(0.35, 0.),
                galley.clone(),
                highlight,
            );
            layer.galley_with_override_text_color(line.min, galley, highlight);
        }
        if translate {
            let mut sub = rect;
            sub.min.y = line.bottom();
            theme::label_at(
                ui,
                sub.shrink2(vec2(26., 0.)),
                caption.translation,
                size * 0.66,
                text_color,
                align,
            );
        }
    }
}

// 时间轴的 end 是非空白字符所占比例。换算到实际字形边界，英文、全角和空格混排时不再匀速扫过整行。
fn sung_width(galley: &egui::Galley, progress: f32) -> f32 {
    let Some(row) = galley.rows.first() else {
        return 0.;
    };
    let mut glyphs = row.glyphs.iter().filter(|g| !g.chr.is_whitespace());
    let units = progress * glyphs.clone().count() as f32;
    glyphs
        .nth(units.floor() as usize)
        .map_or(galley.size().x, |glyph| {
            row.pos.x + glyph.pos.x + glyph.advance_width * units.fract()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_caption_windows_compose_the_song_title_when_lyrics_are_missing() {
        let ctx = Context::default();
        let settings = OverlaySettings::default();
        theme::install(&ctx, None, &settings);
        let caption = Caption::at(Some("твоеи\u{306} · Cafe\u{301}"), &[], 0, 0, false);
        for bar in [false, true] {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let area = Rect::from_min_size(ui.min_rect().min, vec2(420., 72.));
                    if bar {
                        settings.taskbar.paint(ui, area, &caption, false);
                    } else {
                        settings.desktop.paint(ui, area, &caption, false);
                    }
                });
            });
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "твоей · Café" && t.visual_bounding_rect().intersects(s.clip_rect))));
        }
    }

    #[test]
    fn imported_colors_and_word_styles_are_independent() {
        let mut settings = OverlaySettings::default();
        settings.import(&json!({"desktopLyricSize":"38","desktopLyricKaraoke":false,"taskbarLyricSize":22,"taskbarLyricKaraoke":true,"taskbarLyricKaraokeColor":"#aB348f","taskbarLyricOffsetX":-30}));
        assert_eq!(settings.desktop.size, 38.);
        assert_eq!(settings.taskbar.size, 22.);
        assert!(!settings.desktop.karaoke && settings.taskbar.karaoke);
        assert_eq!(settings.taskbar.karaoke_color, [171, 52, 143]);
        assert_eq!(settings.offset_x, -30);
        let restored: OverlaySettings =
            serde_json::from_value(json!({"desktop":{"size":27.},"taskbar":{"align":0}})).unwrap();
        assert_eq!(restored.desktop.size, 27.);
        assert!(restored.desktop.karaoke);
        assert!(!restored.taskbar.karaoke);
        assert_eq!(restored.taskbar.align, 0);
    }
}
