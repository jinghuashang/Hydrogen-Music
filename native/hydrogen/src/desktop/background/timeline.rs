use super::Segment;
use crate::desktop::theme::{clock, digits, label_at};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Key, Modifiers, PointerButton, Rect, Sense, Ui,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Knob {
    #[default]
    Insert,
    First,
    Last,
}

#[derive(Default)]
pub(super) struct Timeline {
    active: Knob,
}

pub(super) fn time(ms: u64) -> String {
    format!("{}.{:01}", clock(ms), ms / 100 % 10)
}

// 音频轴只改变插入位置；视频轴两端以视频时间为准，任何一端都不能越过另一端。
fn adjust(draft: &mut Segment, knob: Knob, to: u64, duration: u64, video: u64) {
    let last = draft.video_end().unwrap_or_default().min(video);
    let first = draft.video_timing.min(last);
    let room = duration.saturating_sub(draft.start);
    match knob {
        Knob::Insert => {
            draft.start = to.min(duration);
            draft.end = draft.start + (last - first).min(duration - draft.start);
        }
        Knob::First => {
            draft.video_timing = to.clamp(last.saturating_sub(room), last);
            draft.end = draft.start + (last - draft.video_timing);
        }
        Knob::Last => {
            draft.end = draft.start + (to.min(video).saturating_sub(first)).min(room);
        }
    }
}

impl Timeline {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        draft: &mut Segment,
        duration: u64,
        video: u64,
    ) {
        for (audio, label, name, max) in [
            (true, "视频插入点", "音频轴", duration),
            (false, "视频播放段", "视频轴", video),
        ] {
            let y = bounds.top() + if audio { 9. } else { 61. };
            let rail = Rect::from_min_max(
                pos2(bounds.left() + 72., y - 2.),
                pos2(bounds.right() - 45., y + 2.),
            );
            let response = ui
                .interact(
                    rail.expand2(vec2(6., 9.)),
                    ui.id().with(name),
                    Sense::click_and_drag(),
                )
                .on_hover_and_drag_cursor(CursorIcon::PointingHand);
            let value = |k: Knob, d: &Segment| match k {
                Knob::Insert => d.start,
                Knob::First => d.video_timing,
                Knob::Last => d.video_end().unwrap_or(0),
            };
            if response.clicked()
                || response.dragged_by(PointerButton::Primary)
                || response.drag_stopped_by(PointerButton::Primary)
                || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()))
            {
                if let Some(p) = response.interact_pointer_pos() {
                    let fraction = ((p.x - rail.left()) / rail.width()).clamp(0., 1.);
                    let target = ((fraction * max as f32 / 100.).round() as u64 * 100).min(max);
                    if response.clicked() || ui.input(|i| i.pointer.primary_pressed()) {
                        let first = draft.video_timing;
                        let last = value(Knob::Last, draft);
                        self.active = if audio {
                            Knob::Insert
                        } else if target.abs_diff(first) < target.abs_diff(last)
                            || (first == last && target < first)
                        {
                            Knob::First
                        } else {
                            Knob::Last
                        };
                        response.request_focus();
                    }
                    adjust(draft, self.active, target, duration, video);
                }
            }
            if response.has_focus() {
                if audio {
                    self.active = Knob::Insert;
                } else if self.active == Knob::Insert {
                    self.active = Knob::First;
                }
                let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
                if !audio && (pressed(Key::ArrowUp) || pressed(Key::ArrowDown)) {
                    self.active = if self.active == Knob::First {
                        Knob::Last
                    } else {
                        Knob::First
                    };
                }
                let delta = if pressed(Key::ArrowLeft) {
                    -100
                } else if pressed(Key::ArrowRight) {
                    100
                } else {
                    0
                };
                if delta != 0 {
                    let target = value(self.active, draft).saturating_add_signed(delta);
                    adjust(draft, self.active, target, duration, video);
                }
            }
            let p = ui.painter();
            let light = Color32::from_gray(222);
            label_at(
                ui,
                Rect::from_center_size(pos2(bounds.left() + 32., y), vec2(64., 22.)),
                label,
                12.,
                light,
                Align2::LEFT_CENTER,
            );
            p.text(
                pos2(bounds.right(), y),
                Align2::RIGHT_CENTER,
                clock(max),
                digits(12.),
                light,
            );
            p.rect_filled(rail, 0., Color32::from_black_alpha(102));
            let x = |k| {
                rail.left()
                    + rail.width() * (value(k, draft) as f32 / max.max(1) as f32).clamp(0., 1.)
            };
            if !audio {
                p.rect_filled(
                    Rect::from_min_max(
                        pos2(x(Knob::First), rail.top()),
                        pos2(x(Knob::Last), rail.bottom()),
                    ),
                    0.,
                    light,
                );
            }
            let knobs: &[Knob] = if audio {
                &[Knob::Insert]
            } else {
                &[Knob::First, Knob::Last]
            };
            for &knob in knobs {
                let selected = response.has_focus() && self.active == knob;
                p.rect_filled(
                    Rect::from_center_size(pos2(x(knob), y), vec2(10., 14.)),
                    0.,
                    if selected {
                        super::PINK
                    } else {
                        Color32::from_gray(189)
                    },
                );
                let edge = if knob == Knob::Last { 1. } else { -1. };
                let mut tx = x(knob);
                if !audio && x(Knob::Last) - x(Knob::First) < 52. {
                    let mid = ((x(Knob::First) + x(Knob::Last)) * 0.5)
                        .clamp(rail.left() + 30., rail.right() - 30.);
                    tx = mid + edge * 26.;
                }
                p.text(
                    pos2(tx, y + 18.),
                    Align2::CENTER_CENTER,
                    time(value(knob, draft)),
                    digits(11.),
                    if selected { super::PINK } else { light },
                );
            }
            label_at(
                ui,
                Rect::from_center_size(pos2(rail.center().x, y + 31.), vec2(60., 14.)),
                name,
                10.,
                Color32::from_gray(175),
                Align2::CENTER_CENTER,
            );
            response.on_hover_text(if audio {
                "左右键微调插入时间"
            } else {
                "上下键切换起止点，左右键微调 0.1 秒"
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_the_insert_point_trims_video_without_moving_its_start() {
        let mut part = Segment {
            start: 0,
            end: 6700,
            video_timing: 300,
        };
        adjust(&mut part, Knob::Insert, 2400, 7500, 8000);
        assert_eq!(
            (part.start, part.end, part.video_end()),
            (2400, 7500, Some(5400))
        );
        adjust(&mut part, Knob::First, 1400, 7500, 8000);
        assert_eq!(
            (part.video_timing, part.end, part.video_end()),
            (1400, 6400, Some(5400))
        );
        adjust(&mut part, Knob::Last, 9000, 7500, 8000);
        assert_eq!(part.video_end(), Some(6500));
        adjust(&mut part, Knob::First, 0, 7500, 8000);
        assert_eq!(part.video_timing, 1400);
        adjust(&mut part, Knob::Last, 0, 7500, 8000);
        assert_eq!(part.end, part.start);
        adjust(&mut part, Knob::Last, 6000, 7500, 8000);
        assert_eq!(part.end, 7000);
    }
}
