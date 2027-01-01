//! Player.vue、MusicWidget.vue 和 SleepTimer.vue 的内联 SVG 共用一张透明图集。
use crate::audio::Mode;
use egui::{pos2, vec2, Color32, Pos2, Rect, TextureFilter, TextureOptions, Ui, Vec2};

// 图集按行排列，每格 112px，四周留 8px，避免缩小时相邻图标串色。
#[derive(Clone, Copy)]
pub(super) enum Icon {
    Previous,
    Pause,
    Play,
    Next,
    AddVideo,
    Romanization,
    Translation,
    Original,
    Heart,
    Liked,
    Download,
    Album,
    Sequential,
    Loop,
    Repeat,
    Shuffle,
    Queue,
    Expand,
    Sleep,
}

impl Icon {
    pub(super) fn mode(mode: Mode) -> Self {
        match mode {
            Mode::Sequential => Self::Sequential,
            Mode::Loop => Self::Loop,
            Mode::Repeat => Self::Repeat,
            Mode::Shuffle => Self::Shuffle,
        }
    }

    pub(super) fn heart(liked: bool) -> (Self, &'static str, Color32) {
        if liked {
            (Self::Liked, "取消喜欢", Color32::from_rgb(229, 64, 79))
        } else {
            (Self::Heart, "喜欢", Color32::BLACK)
        }
    }

    pub(super) fn button(
        self,
        ui: &mut Ui,
        at: Pos2,
        size: f32,
        title: &str,
        color: Color32,
        fade: bool,
    ) -> bool {
        let r = super::theme::hit(ui, Rect::from_center_size(at, Vec2::splat(size)), title);
        let hover = if fade {
            ui.ctx().animate_bool_with_time_and_easing(
                r.id.with("hover"),
                r.hovered(),
                0.2,
                super::motion::css,
            )
        } else {
            0.
        };
        self.paint(
            ui,
            at,
            size * super::theme::press_scale(&r),
            color.gamma_multiply(1. - 0.45 * hover),
        );
        r.clicked()
    }

    pub(super) fn paint(self, ui: &Ui, at: Pos2, size: f32, ink: Color32) {
        let id = egui::Id::new("player-icons");
        let texture = ui
            .data(|data| data.get_temp::<egui::TextureId>(id))
            .unwrap_or_else(|| {
                let image = image::load_from_memory(include_bytes!("player-icons.png"))
                    .expect("内置播放图标无效")
                    .into_rgba8();
                let texture = ui.ctx().load_texture(
                    "player-icons",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        &image,
                    ),
                    TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
                );
                let texture_id = texture.id();
                ui.data_mut(|data| {
                    data.insert_temp(id, texture);
                    data.insert_temp(id, texture_id);
                });
                texture_id
            });
        let index = self as usize;
        let origin = pos2(
            ((index % 5) as f32 * 112. + 8.) / 560.,
            ((index / 5) as f32 * 112. + 8.) / 448.,
        );
        let uv = Rect::from_min_size(origin, vec2(96. / 560., 96. / 448.));
        ui.painter().image(
            texture,
            Rect::from_center_size(at, Vec2::splat(size)),
            uv,
            ink,
        );
    }
}
