//! 对应 App.vue 的三层切换和 MusicPlayer.vue 的面板展开。只使用主窗口的帧时钟。
use super::Page;
use egui::{
    emath::TSTransform, epaint::ClippedShape, layers::ShapeIdx, vec2, Context, Id, Rect, Ui,
};

const SLIDE: [f32; 4] = [0.14, 0.91, 0.58, 1.];
const PANEL: [f32; 4] = [0.4, 0., 0.12, 1.];
const LYRIC: [f32; 4] = [0.3, 0.79, 0.55, 0.99];

// CSS cubic-bezier 的横坐标是时间，不能直接把时间代入纵坐标。
pub(super) fn ease(t: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    let cubic = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        3. * u * v * (v * a + u * b) + u * u * u
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let u = (lo + hi) * 0.5;
        if cubic(u, x1, x2) < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    cubic((lo + hi) * 0.5, y1, y2)
}

const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.];
const ENTER: [f32; 4] = [0.22, 0.9, 0.32, 1.];

pub(super) fn css(t: f32) -> f32 {
    ease(t, EASE)
}

fn order(page: Page) -> i8 {
    match page {
        Page::Account => -1,
        Page::Charts => 1,
        Page::Cloud => 2,
        Page::Fm => 3,
        Page::Room => 4,
        Page::Recognize => 5,
        Page::Library | Page::Downloads | Page::Detail => 6,
        Page::Search => 7,
        Page::Settings => 8,
        _ => 0,
    }
}

struct Transition {
    enter: f64,
    direction: f32,
}

#[derive(Default)]
pub(super) struct RouteMotion {
    launch: Option<f64>,
    transition: Option<Transition>,
    snapshot: Vec<ClippedShape>,
    captured: Option<(Page, Rect)>,
    pub invalidated: bool,
}

fn dim(shape: &mut egui::Shape, opacity: f32) {
    if opacity >= 1. {
        return;
    }
    if let egui::Shape::Text(text) = shape {
        text.opacity_factor *= opacity;
    } else {
        egui::epaint::shape_transform::adjust_colors(shape, move |c| {
            if *c != egui::Color32::PLACEHOLDER {
                *c = c.gamma_multiply(opacity);
            }
        });
    }
}

pub(super) fn start(ui: &Ui) -> ShapeIdx {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| g.entry(layer).next_idx())
}

fn transform(ui: &Ui, first: ShapeIdx, matrix: TSTransform, opacity: f32) {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx();
        list.transform_range(first, end, matrix);
        for index in first.0..end.0 {
            list.mutate_shape(ShapeIdx(index), |s| dim(&mut s.shape, opacity));
        }
    });
}

pub(super) fn startup(ui: &Ui, first: ShapeIdx, screen: Rect, amount: f32) {
    if amount < 1. {
        let scale = 1. + 0.3 * (1. - amount);
        transform(
            ui,
            first,
            TSTransform::new(screen.center().to_vec2() * (1. - scale), scale),
            amount,
        );
    }
}

// 只变换该子块画出的图元，不增加容器或改变滚动、虚拟列表及网格的测量结果。
pub(super) fn cascade<R>(ui: &mut Ui, index: usize, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let age = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(Id::new("route-cascade")));
    let Some(age) = age else { return draw(ui) };
    let progress = ease((age - 0.07 * index.min(5) as f32) / 0.5, ENTER);
    if progress >= 1. {
        return draw(ui);
    }
    let first = start(ui);
    let result = draw(ui);
    transform(
        ui,
        first,
        TSTransform::from_translation(vec2(28. * (1. - progress), 0.)),
        progress,
    );
    result
}

impl RouteMotion {
    pub fn launch(&mut self, ctx: &Context) -> f32 {
        if ctx.style().animation_time <= 0. {
            return 1.;
        }
        let now = ctx.input(|i| i.time);
        let age = now - *self.launch.get_or_insert(now);
        if age < 0.8 {
            ctx.request_repaint();
        }
        ease(age as f32 / 0.8, SLIDE)
    }

    pub fn reset(&mut self) {
        self.transition = None;
        self.snapshot.clear();
        self.captured = None;
    }

    pub fn begin(&mut self, ctx: &Context, from: Page, to: Page) {
        if from == Page::Lyrics || to == Page::Lyrics || ctx.style().animation_time <= 0. {
            self.reset();
            return;
        }
        if order(from) == 6 && order(to) == 6 {
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut enter = now;
        let mut origin = from;
        if let Some((page, _)) = self.captured {
            // 快速连点导航只改目的地，不让中间页闪一帧，也不再次执行旧页副作用。
            if let Some(t) = self.transition.as_ref().filter(|t| t.enter > now) {
                enter = t.enter;
                origin = page;
            } else if page == from {
                enter += 0.26;
            }
        }
        self.transition = Some(Transition {
            enter,
            direction: if order(origin) > order(to) { -1. } else { 1. },
        });
        ctx.request_repaint();
    }

    pub fn before(&mut self, ui: &Ui) -> bool {
        let Some(t) = &self.transition else {
            return true;
        };
        let age = ui.input(|i| (i.time - t.enter) as f32);
        if age >= 0.85 {
            self.reset();
            return true;
        }
        ui.ctx().request_repaint();
        if age >= 0. {
            ui.ctx()
                .data_mut(|data| data.insert_temp(Id::new("route-cascade"), age));
            return true;
        }
        let leave = css(1. + age / 0.26);
        let shift = vec2(-36. * t.direction * leave, 0.);
        let layer = ui.layer_id();
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            for s in &self.snapshot {
                let mut shape = s.shape.clone();
                shape.translate(shift);
                dim(&mut shape, 1. - leave);
                list.add(s.clip_rect.translate(shift), shape);
            }
        });
        false
    }

    pub fn after(&mut self, ui: &Ui, page: Page, first: ShapeIdx) {
        if let Some(t) = &self.transition {
            ui.ctx()
                .data_mut(|data| data.remove::<f32>(Id::new("route-cascade")));
            let age = ui.input(|i| (i.time - t.enter) as f32);
            if (0.0..0.4).contains(&age) {
                let dx = 46. * t.direction * (1. - ease(age / 0.4, ENTER));
                transform(
                    ui,
                    first,
                    TSTransform::from_translation(vec2(dx, 0.)),
                    css(age / 0.4),
                );
            }
        }
        // 常驻帧不复制列表。只缓存视口内的图元；切换时请求和历史可立即更新。
        let key = (page, ui.max_rect());
        if self.captured == Some(key)
            && !self.invalidated
            && !ui.input(|i| {
                i.pointer.any_pressed()
                    || i.pointer.any_released()
                    || i.smooth_scroll_delta != egui::Vec2::ZERO
            })
        {
            return;
        }
        let layer = ui.layer_id();
        self.snapshot.clear();
        ui.ctx().graphics(|g| {
            if let Some(list) = g.get(layer) {
                self.snapshot.extend(
                    list.all_entries()
                        .skip(first.0)
                        .filter(|s| s.clip_rect.intersects(s.shape.visual_bounding_rect()))
                        .cloned(),
                );
            }
        });
        self.captured = Some(key);
        self.invalidated = false;
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Frame {
    pub slide: f32,
    pub retreat: f32,
    pub lyrics: f32,
    intro: f32,
}

#[derive(Default)]
pub(super) struct PlayerMotion {
    pub browse: Option<Page>,
    open: bool,
    started: f64,
    from: Frame,
}

impl PlayerMotion {
    fn resting(&self) -> Frame {
        if self.open {
            Frame::OPEN
        } else {
            Frame::default()
        }
    }

    fn sample(&self, now: f64) -> Frame {
        let t = (now - self.started).max(0.) as f32;
        let target = if self.open { 1. } else { 0. };
        let tween =
            |from: f32, seconds: f32, curve| from + (target - from) * ease(t / seconds, curve);
        Frame {
            slide: tween(self.from.slide, 0.5, SLIDE),
            retreat: tween(self.from.retreat, 0.4, SLIDE),
            lyrics: tween(self.from.lyrics, if self.open { 0.4 } else { 0.2 }, LYRIC),
            intro: if self.open {
                self.from.intro + t
            } else {
                self.from.intro
            },
        }
    }

    pub fn begin(&mut self, ctx: &Context, previous: Page, next: Page) {
        let now = ctx.input(|i| i.time);
        // 中途返回或再次展开时从当前画面反向过渡，不重置到端点。
        self.from = if self.browse.is_some() {
            self.sample(now)
        } else {
            self.resting()
        };
        if self.from.slide == 0. {
            self.from.intro = 0.;
        }
        self.started = now;
        self.open = next == Page::Lyrics;
        self.browse = Some(if self.open { previous } else { next });
        ctx.request_repaint();
    }

    pub fn frame(&mut self, ctx: &Context, has_song: bool, empty_lyrics: bool) -> Frame {
        if self.browse.is_none() {
            return self.resting();
        }
        let now = ctx.input(|i| i.time);
        let duration = if !self.open {
            0.5
        } else if empty_lyrics {
            1.4
        } else {
            0.95
        };
        if !has_song || ctx.style().animation_time <= 0. || now - self.started >= duration {
            self.browse = None;
            return self.resting();
        }
        ctx.request_repaint();
        self.sample(now)
    }
}

impl Frame {
    pub const OPEN: Self = Self {
        slide: 1.,
        retreat: 1.,
        lyrics: 1.,
        intro: 1.4,
    };

    pub fn sheet(self, screen: Rect) -> Rect {
        screen.translate(vec2(0., screen.height() * (1. - self.slide)))
    }

    pub fn panel(self, rect: Rect, vh: f32) -> Rect {
        if self.intro >= 0.9 {
            return rect;
        }
        let t = (self.intro - 0.2) / 0.7;
        let width = ease(t / 0.35, PANEL);
        let height = ease((t - 0.35) / 0.65, PANEL);
        let padding = vec2(24., 16. + 4. * vh);
        Rect::from_center_size(
            rect.center(),
            padding + (rect.size() - padding) * vec2(width, height),
        )
    }

    pub fn show_controls(self) -> bool {
        self.intro > 0.2 + 0.7 * 0.35
    }

    pub fn panel_alpha(self) -> f32 {
        ease((self.intro - 0.2) / 0.7, PANEL)
    }

    pub fn cover(self, duration: f32) -> f32 {
        1. - ease((self.intro - 0.65) / duration, PANEL)
    }

    pub fn empty_lyrics(self) -> (f32, f32) {
        let lines = ease((self.intro - 0.5) / 0.8, [0.32, 0.81, 0.56, 0.98]);
        let t = ((self.intro - 1.3) * 100.).clamp(0., 10.);
        let blink = if self.intro >= 1.4 {
            1.
        } else {
            (1.5 - ((t % 4.) - 2.5).abs()).clamp(0., 1.)
        };
        (lines, blink)
    }
}

// 只变换绘制结果。保持滚动区域和歌词测量尺寸不变，避免每帧重新排版。
pub(super) fn zoom(
    ui: &mut Ui,
    rect: Rect,
    scale: f32,
    opacity: f32,
    clip: Rect,
    draw: impl FnOnce(&mut Ui),
) {
    if opacity <= 0. || !clip.is_positive() {
        return;
    }
    if opacity >= 1. {
        ui.shrink_clip_rect(clip);
        draw(ui);
        return;
    }
    let transform = TSTransform::new(rect.center().to_vec2() * (1. - scale), scale);
    ui.set_clip_rect(ui.clip_rect().intersect(transform.inverse() * clip));
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    ui.disable();
    ui.set_opacity(opacity);
    draw(ui);
    ui.ctx().graphics_mut(|g| {
        let shapes = g.entry(layer);
        shapes.transform_range(start, shapes.next_idx(), transform);
    });
}
