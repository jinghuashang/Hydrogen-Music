//! Recommendation.vue 的透明字面和 1px 描边。轮廓只从内置 Heavy 字体提取一次。
use egui::{
    epaint::{CubicBezierShape, QuadraticBezierShape},
    pos2, Color32, Painter, Pos2, Shape, Stroke,
};
use std::sync::LazyLock;
use ttf_parser::{Face, OutlineBuilder};

#[derive(Default)]
struct Outlines(Vec<Vec<Pos2>>);

impl OutlineBuilder for Outlines {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![pos2(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.last_mut().unwrap().push(pos2(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let path = self.0.last_mut().unwrap();
        let points = [*path.last().unwrap(), pos2(x1, y1), pos2(x, y)];
        QuadraticBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE)
            .for_each_flattened_with_t(0.5, &mut |point, _| path.push(point));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let path = self.0.last_mut().unwrap();
        let points = [
            *path.last().unwrap(),
            pos2(x1, y1),
            pos2(x2, y2),
            pos2(x, y),
        ];
        CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE)
            .for_each_flattened_with_t(0.5, &mut |point, _| path.push(point));
    }

    fn close(&mut self) {
        let path = self.0.last_mut().unwrap();
        if path.first() == path.last() {
            path.pop();
        }
    }
}

impl Outlines {
    fn title(face: &Face<'_>, lines: [&str; 2]) -> Self {
        let mut outlines = Self::default();
        let em = f32::from(face.units_per_em());
        let ascent = f32::from(face.ascender());
        let descent = f32::from(face.descender());
        let line_height = ascent - descent + f32::from(face.line_gap());
        let advance = |c| {
            f32::from(
                face.glyph_hor_advance(face.glyph_index(c).unwrap())
                    .unwrap(),
            )
        };
        for (row, line) in lines.iter().enumerate() {
            let mut x = -0.5 * line.chars().map(advance).sum::<f32>();
            let baseline = (row as f32 - 0.5) * line_height + (ascent + descent) * 0.5;
            for c in line.chars() {
                let first = outlines.0.len();
                face.outline_glyph(face.glyph_index(c).unwrap(), &mut outlines);
                for point in outlines.0[first..].iter_mut().flatten() {
                    *point = pos2((x + point.x) / em, (baseline - point.y) / em);
                }
                x += advance(c);
            }
        }
        outlines
    }
}

pub(super) fn paint(p: &Painter, center: Pos2, size: f32, hovered: bool, ink: Color32) {
    static TITLES: LazyLock<[Outlines; 2]> = LazyLock::new(|| {
        let face = Face::parse(
            include_bytes!("../../../../../src/assets/fonts/SourceHanSansCN-Heavy.otf"),
            0,
        )
        .expect("每日推荐标题字体无效");
        [["每 日", "推 荐"], ["查 看", "详 情"]].map(|title| Outlines::title(&face, title))
    });
    for path in &TITLES[usize::from(hovered)].0 {
        let points = path.iter().map(|p| center + p.to_vec2() * size).collect();
        p.add(Shape::closed_line(points, Stroke::new(1_f32, ink)));
    }
}
