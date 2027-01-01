//! 只卷积字形透明度。输出仍是 egui 图元，裁切、翻页和淡入都与普通文字一致。
use egui::{
    epaint::text::Fonts, pos2, Color32, ColorImage, Context, Galley, Id, Painter, Pos2, Rect,
    TextureHandle, TextureOptions, Vec2,
};
use image::{DynamicImage, GrayImage};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct Blur {
    fonts: Option<Fonts>,
    rows: HashMap<Id, Mask>,
}

struct Mask {
    alpha: GrayImage,
    sigma: f32,
    texture: TextureHandle,
    visible: bool,
}

impl Blur {
    pub(super) fn begin(&mut self, ctx: &Context) {
        self.rows.retain(|_, row| std::mem::take(&mut row.visible));
        if let Some(fonts) = &mut self.fonts {
            let custom = |f: &egui::FontDefinitions| f.font_data.get("custom").map(Arc::as_ptr);
            if ctx.fonts(|f| custom(f.definitions())) != custom(fonts.definitions()) {
                *self = Self::default();
            } else {
                fonts.begin_pass(2048, ctx.style().visuals.text_alpha_from_coverage);
            }
        }
    }

    pub(super) fn paint(
        &mut self,
        painter: &Painter,
        at: Pos2,
        galley: Arc<Galley>,
        color: Color32,
        radius: f32,
        line: usize,
    ) {
        let ctx = painter.ctx();
        let ppp = galley.pixels_per_point;
        let sigma = (radius * ppp * 10.).round() / 10.;
        let bounds = galley.mesh_bounds;
        if !bounds.is_positive() {
            return;
        }
        let pad = (3. * sigma).ceil() as usize;
        let width = (bounds.width() * ppp).round() as usize + 2 * pad;
        let height = (bounds.height() * ppp).round() as usize + 2 * pad;
        if sigma < 0.3
            || width.max(height) > ctx.input(|i| i.max_texture_side)
            || width * height > 2_097_152
        {
            painter.galley_with_override_text_color(at, galley, color);
            return;
        }
        // 反复出现的同一句歌词可能同时可见，且与当前行的距离不同。
        let key = Id::new((line, &galley.job, ppp.to_bits()));
        let row = self.rows.entry(key).or_insert_with(|| {
            // 用可直接借用像素的小字形图集，只在新歌词进入视口时栅格化，避免复制整窗字体纹理。
            let fonts = self.fonts.get_or_insert_with(|| {
                Fonts::new(
                    2048,
                    ctx.style().visuals.text_alpha_from_coverage,
                    ctx.fonts(|f| f.definitions().clone()),
                )
            });
            let layout = fonts
                .with_pixels_per_point(ppp)
                .layout_job((*galley.job).clone());
            let alpha = rasterize(&layout, fonts.texture_atlas().image());
            let image = gaussian(&alpha, pad, sigma);
            let texture = ctx.load_texture("lyric-blur", image, TextureOptions::LINEAR);
            Mask {
                alpha,
                sigma,
                texture,
                visible: true,
            }
        });
        row.visible = true;
        if row.sigma != sigma {
            row.texture
                .set(gaussian(&row.alpha, pad, sigma), TextureOptions::LINEAR);
            row.sigma = sigma;
        }
        let origin = at + bounds.min.to_vec2() - Vec2::splat(pad as f32 / ppp);
        painter.image(
            row.texture.id(),
            Rect::from_min_size(origin, row.texture.size_vec2() / ppp),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            color,
        );
    }
}

fn gaussian(alpha: &GrayImage, pad: usize, sigma: f32) -> ColorImage {
    let width = alpha.width() as usize + 2 * pad;
    let height = alpha.height() as usize + 2 * pad;
    let mut padded = GrayImage::new(width as u32, height as u32);
    image::imageops::replace(&mut padded, alpha, pad as i64, pad as i64);
    let blurred = DynamicImage::ImageLuma8(padded).blur(sigma).into_luma8();
    let pixels = blurred
        .into_raw()
        .into_iter()
        .map(Color32::from_white_alpha)
        .collect();
    ColorImage::new([width, height], pixels)
}

fn rasterize(galley: &Galley, atlas: &ColorImage) -> GrayImage {
    let bounds = galley.mesh_bounds;
    let ppp = galley.pixels_per_point;
    let width = (bounds.width() * ppp).round() as usize;
    let height = (bounds.height() * ppp).round() as usize;
    let mut mask = vec![0u8; width * height];
    for row in &galley.rows {
        let mesh = &row.visuals.mesh;
        let glyphs = &mesh.vertices[row.visuals.glyph_vertex_range.clone()];
        for quad in glyphs.as_chunks::<4>().0 {
            let offset = ((row.pos - bounds.min + quad[0].pos.to_vec2()) * ppp).round();
            let uv = quad[0].uv;
            let size = quad[3].uv - uv;
            let w = size.x as usize;
            for y in 0..size.y as usize {
                let src = (uv.y as usize + y) * atlas.width() + uv.x as usize;
                let dst = (offset.y as usize + y) * width + offset.x as usize;
                for (alpha, pixel) in mask[dst..dst + w]
                    .iter_mut()
                    .zip(&atlas.pixels[src..src + w])
                {
                    *alpha = (*alpha).max(pixel.a());
                }
            }
        }
    }
    GrayImage::from_raw(width as u32, height as u32, mask).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_stroke_fades_symmetrically_without_secondary_edges() {
        let line = GrayImage::from_pixel(1, 21, image::Luma([255]));
        let mask = gaussian(&line, 7, 2.2);
        let alpha = |x| mask[(x, 17)].a();
        for x in 0..7 {
            assert_eq!(alpha(x), alpha(14 - x));
            assert!(alpha(x) <= alpha(x + 1));
        }
        assert!(alpha(7) > alpha(6) && alpha(5) > alpha(3) && alpha(3) > 0);
        assert!((245..=265).contains(&(0..15).map(|x| u16::from(alpha(x))).sum::<u16>()));
    }
}
