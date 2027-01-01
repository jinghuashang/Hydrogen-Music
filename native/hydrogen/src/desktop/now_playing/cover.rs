use super::*;
use egui::{epaint::Vertex, Mesh, Painter, TextureHandle};

// Player.vue / Heartbeat.vue：先绕 Y 轴再绕 X 轴，最后应用 1200px 视距。
pub(super) struct Plane {
    area: Rect,
    x: Vec2,
    y: Vec2,
    depth: Vec2,
}

impl Plane {
    pub(super) fn new(area: Rect, axis: Vec2) -> Self {
        let (sx, cx) = (-axis.y * 7_f32.to_radians()).sin_cos();
        let (sy, cy) = (axis.x * 7_f32.to_radians()).sin_cos();
        Self {
            area,
            x: vec2(cy, sx * sy),
            y: vec2(0., cx),
            depth: vec2(-cx * sy, sx) / 1200.,
        }
    }

    fn project(&self, p: Vec2) -> Pos2 {
        self.area.center() + (self.x * p.x + self.y * p.y) / (1. - self.depth.dot(p))
    }

    pub(super) fn image(&self, painter: &Painter, texture: &TextureHandle, opacity: f32) {
        let uv = cover_uv(texture.size_vec2(), self.area.size());
        let tint = Color32::WHITE.gamma_multiply(opacity);
        if self.depth == Vec2::ZERO {
            painter.image(texture.id(), self.area, uv, tint);
        } else {
            let mut mesh = self.mesh(uv, tint, painter.pixels_per_point());
            mesh.texture_id = texture.id();
            painter.add(mesh);
        }
    }

    fn mesh(&self, uv: Rect, tint: Color32, ppp: f32) -> Mesh {
        // egui 插值的是屏幕坐标而非齐次坐标。细分后相邻面共用顶点，避免整幅图在对角线上折断。
        let size = self.area.size();
        let cells = (size.max_elem() * ppp.sqrt() / 24.).ceil().clamp(2., 96.) as usize;
        let edge = 0.5 / ppp;
        let point = |i: usize, side: f32| match i {
            0 => -side * 0.5 - edge,
            1 => -side * 0.5 + edge,
            i if i == cells + 1 => side * 0.5 - edge,
            i if i == cells + 2 => side * 0.5 + edge,
            i => ((i - 1) as f32 / cells as f32 - 0.5) * side,
        };
        grid(cells + 3, |x, y| {
            let p = vec2(point(x, size.x), point(y, size.y));
            let outside = x == 0 || y == 0 || x == cells + 2 || y == cells + 2;
            Vertex {
                pos: self.project(p),
                uv: uv.center() + (p / size).clamp(Vec2::splat(-0.5), Vec2::splat(0.5)) * uv.size(),
                color: if outside { Color32::TRANSPARENT } else { tint },
            }
        })
    }

    pub(super) fn shadow(&self, painter: &Painter, shadow: egui::epaint::Shadow) {
        if self.depth == Vec2::ZERO {
            painter.add(shadow.as_shape(self.area, 0));
            return;
        }
        // 阴影与封面处于同一个平面。沿四边采样高斯累积分布，角上的覆盖率为两轴乘积。
        const WEIGHTS: [f32; 6] = [0., 0.023, 0.159, 0.5, 0.841, 0.977];
        let sigma = (shadow.blur as f32 * 0.5).min(self.area.width() / 6.);
        let offset = vec2(shadow.offset[0] as f32, shadow.offset[1] as f32);
        let edge = |i: usize| {
            let j = i.min(11 - i);
            let x = self.area.width() * 0.5 + (3. - j as f32) * sigma;
            (if i < 6 { -x } else { x }, WEIGHTS[j])
        };
        painter.add(grid(12, |x, y| {
            let (x, a) = edge(x);
            let (y, b) = edge(y);
            Vertex {
                pos: self.project(offset + vec2(x, y)),
                uv: egui::epaint::WHITE_UV,
                color: shadow.color.gamma_multiply(a * b),
            }
        }));
    }
}

fn grid(side: usize, vertex: impl Fn(usize, usize) -> Vertex) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(side * side);
    mesh.reserve_triangles(2 * (side - 1) * (side - 1));
    for y in 0..side {
        for x in 0..side {
            mesh.vertices.push(vertex(x, y));
            if x > 0 && y > 0 {
                let d = (y * side + x) as u32;
                let b = d - side as u32;
                mesh.add_triangle(b - 1, b, d - 1);
                mesh.add_triangle(d - 1, b, d);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilted_faces_follow_the_same_projection_across_the_whole_image() {
        for (size, ppp) in [(310., 1.), (660., 1.25), (1100., 2.)] {
            let area = Rect::from_min_size(Pos2::ZERO, Vec2::splat(size));
            for axis in [vec2(1., -1.), vec2(0.7, 0.9), vec2(-1., 0.)] {
                let plane = Plane::new(area, axis);
                let mesh = plane.mesh(
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                    ppp,
                );
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let vertices = tri.map(|i| mesh.vertices[i as usize]);
                    if vertices.iter().any(|v| v.color == Color32::TRANSPARENT) {
                        continue;
                    }
                    let center = |p: [Pos2; 3]| p[0] + ((p[1] - p[0]) + (p[2] - p[0])) / 3.;
                    let uv = center(vertices.map(|v| v.uv));
                    let actual = center(vertices.map(|v| v.pos));
                    let expected = plane.project((uv - pos2(0.5, 0.5)) * size);
                    assert!(actual.distance(expected) * ppp < 0.12);
                }
            }
        }
    }
}
