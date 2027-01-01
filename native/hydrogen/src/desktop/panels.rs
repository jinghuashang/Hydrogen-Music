use super::*;
use crate::{number, text, tracks};
use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};
use egui_phosphor::regular as icons;
use theme::*;

const CONTROL_WIDTH: f32 = 200.;
const CONTROL_HEIGHT: f32 = 34.;
const FIELD: Color32 = Color32::from_rgba_premultiplied(89, 89, 89, 89);
const WHITE: Color32 = Color32::WHITE;
const MENU: Color32 = Color32::from_rgb(228, 240, 240);
const OPTION_GAP: f32 = 32.;

#[derive(Clone, Copy, Default)]
struct AccountBadges {
    level: Option<(u64, f32)>,
    vip: Option<(bool, u64)>,
}

fn label_line(ui: &Ui, rect: Rect, value: &str, size: f32, color: Color32) {
    if ui.is_rect_visible(rect) {
        label_at(ui, rect, value, size, color, Align2::LEFT_CENTER);
    }
}

fn avatar(ui: &Ui, rect: Rect, uri: &str, name: &str) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let radius = rect.height() / 2.;
    ui.painter()
        .circle_filled(rect.center(), radius, Color32::from_black_alpha(16));
    if uri.starts_with("https://") || uri.starts_with("http://") {
        egui::Image::new(uri.replacen("http://", "https://", 1))
            .fit_to_exact_size(rect.size())
            .corner_radius(radius as u8)
            .paint_at(ui, rect);
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            name.chars().next().unwrap_or('?'),
            FontId::proportional(radius * 0.8),
            MUTED,
        );
    }
}

pub(super) fn group_title(ui: &mut Ui, title: &str) {
    // 相邻块的 32px 下边距与 45px 上边距在浏览器里合并。
    ui.add_space(45. - OPTION_GAP);
    let (_, heading) = ui.allocate_space(vec2(ui.available_width(), 29.));
    label_line(ui, heading, title, 20., INK);
    ui.add_space(8.);
    let (_, rule) = ui.allocate_space(vec2(ui.available_width(), 0.5));
    ui.painter().hline(
        rule.x_range(),
        rule.top(),
        Stroke::new(0.5_f32, Color32::from_black_alpha(51)),
    );
    ui.add_space(25.);
}

pub(super) fn setting<R>(
    ui: &mut Ui,
    name: &str,
    width: f32,
    controls: impl FnOnce(&mut Ui) -> R,
) -> R {
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), CONTROL_HEIGHT));
    let mut right = row;
    right.max.x -= 1.;
    right.min.x = (right.right() - width).max(row.left() + 96.);
    let mut label = row;
    label.max.x = right.left() - 10.;
    label_line(ui, label, name, 16., INK);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(right)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 10.;
    child.spacing_mut().interact_size.y = CONTROL_HEIGHT;
    let style = child.style_mut();
    style.override_font_id = Some(FontId::proportional(13.));
    style.visuals.widgets.inactive.fg_stroke.color = INK;
    style.visuals.widgets.inactive.weak_bg_fill = FIELD;
    style.visuals.widgets.inactive.bg_fill = FIELD;
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(71);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, INK);
    let result = controls(&mut child);
    ui.add_space(OPTION_GAP);
    result
}

fn field_surface(ui: &Ui, r: &Response) {
    let hover =
        ui.ctx()
            .animate_bool_with_time(r.id.with("hover"), r.hovered() || r.has_focus(), 0.2);
    let alpha = if r.is_pointer_button_down_on() {
        0.5
    } else {
        1. - hover * 0.2
    };
    ui.painter().rect(
        r.rect,
        0.,
        FIELD.gamma_multiply(alpha),
        Stroke::new(1_f32, INK.gamma_multiply(hover * alpha)),
        StrokeKind::Inside,
    );
}

pub(super) fn field_button(ui: &mut Ui, label: &str, width: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        field_surface(ui, &r);
        label_at(ui, rect, label, 13., INK, Align2::CENTER_CENTER);
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn switch(ui: &mut Ui, name: &str, value: &mut bool) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(CONTROL_WIDTH, CONTROL_HEIGHT), Sense::click());
        if r.clicked() {
            *value = !*value;
        }
        if ui.is_rect_visible(rect) {
            let t = motion::css(ui.ctx().animate_bool_with_time(r.id, *value, 0.1));
            let p = ui.painter();
            let mut fill = rect;
            fill.max.x = rect.left() + t * rect.width();
            p.rect_filled(rect, 0., FIELD);
            p.rect_filled(fill, 0., INK);
            let title = if *value { "已开启" } else { "已关闭" };
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(13.),
                INK,
            );
            if t > 0. {
                p.with_clip_rect(fill.intersect(ui.clip_rect())).text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(13.),
                    WHITE,
                );
            }
            if r.has_focus() {
                p.rect_stroke(rect, 0., Stroke::new(1_f32, INK), StrokeKind::Inside);
            }
        }
        r.on_hover_cursor(CursorIcon::PointingHand).clicked()
    })
}

pub(super) fn number_field(ui: &mut Ui, name: &str, input: egui::DragValue<'_>) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        ui.add_sized([CONTROL_WIDTH, CONTROL_HEIGHT], input)
            .on_hover_text("左右拖动，或点击输入数值")
            .changed()
    })
}

fn settings_popup<'a>(button: &Response, width: f32) -> egui::Popup<'a> {
    egui::Popup::from_toggle_button_response(button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(1.)
        .width(width)
        .frame(Frame::NONE.fill(MENU).shadow(egui::epaint::Shadow {
            offset: [0, 8],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(38),
        }))
}

// 选择器跟随触发控件，最多显示四行；向上打开时也从靠近控件的一端展开。
fn select_index<S: AsRef<str>>(
    ui: &mut Ui,
    title: &str,
    labels: impl ExactSizeIterator<Item = S>,
    selected: Option<usize>,
) -> Option<usize> {
    let button = field_button(ui, title, CONTROL_WIDTH);
    let id = egui::Popup::default_response_id(&button);
    let open = egui::Popup::is_id_open(ui.ctx(), id) ^ button.clicked();
    let t = motion::css(
        ui.ctx()
            .animate_bool_with_time(id.with("reveal"), open, 0.225),
    );
    if !open && t <= 0. && !button.clicked() {
        return None;
    }
    let mut popup = settings_popup(&button, CONTROL_WIDTH);
    if !open {
        if button.clicked() {
            egui::Popup::close_id(ui.ctx(), id);
        }
        popup = popup.open(true);
    }
    let mut chosen = None;
    popup.show(|ui| {
        if !open {
            ui.disable();
            ui.set_opacity(1.);
        }
        ui.set_width(CONTROL_WIDTH);
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        let padding = 8. * t;
        ui.add_space(padding);
        ScrollArea::vertical()
            .id_salt("options")
            .max_height((labels.len().min(4) as f32 * CONTROL_HEIGHT * t).max(1.))
            .min_scrolled_height(1.)
            .show(ui, |ui| {
                for (index, label) in labels.enumerate() {
                    let (row, r) =
                        ui.allocate_exact_size(vec2(CONTROL_WIDTH, CONTROL_HEIGHT), Sense::click());
                    let hover = r.hovered() || r.has_focus();
                    let progress = if selected == Some(index) {
                        1.
                    } else {
                        motion::css(ui.ctx().animate_bool_with_time(r.id, hover, 0.2))
                    };
                    let mut fill = row;
                    fill.max.x = row.left() + progress * row.width();
                    ui.painter().rect_filled(fill, 0., INK);
                    let text = label.as_ref();
                    let color = if progress > 0.5 { WHITE } else { INK };
                    if hover && text.chars().count() >= 20 {
                        let since = ui.data_mut(|data| {
                            *data.get_temp_mut_or_insert_with(r.id.with("since"), Instant::now)
                        });
                        let phase = 1. - ((since.elapsed().as_secs_f32() / 5.) % 2. - 1.).abs();
                        let painter = ui.painter().with_clip_rect(row.intersect(ui.clip_rect()));
                        let galley =
                            painter.layout_no_wrap(text.into(), FontId::proportional(13.), color);
                        let offset =
                            vec2(16. - phase * galley.size().x * 0.6, -galley.size().y / 2.);
                        painter.galley(row.left_center() + offset, galley, color);
                        ui.ctx().request_repaint();
                    } else {
                        if text.len() >= 20 {
                            ui.data_mut(|data| data.remove::<Instant>(r.id.with("since")));
                        }
                        label_at(
                            ui,
                            row.shrink2(vec2(8., 0.)),
                            text,
                            13.,
                            color,
                            Align2::CENTER_CENTER,
                        );
                    }
                    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        chosen = Some(index);
                    }
                }
            });
        ui.add_space(padding);
        if chosen.is_some() {
            ui.close();
        }
    });
    chosen
}

pub(super) fn selector<T: PartialEq + Clone>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    choices: &[(T, &str)],
) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        let current = choices.iter().position(|(v, _)| *value == *v);
        let title = current.map_or("", |i| choices[i].1);
        if let Some(i) = select_index(ui, title, choices.iter().map(|(_, s)| *s), current) {
            value.clone_from(&choices[i].0);
            return current != Some(i);
        }
        false
    })
}

fn text_selector(ui: &mut Ui, name: &str, value: &mut String, choices: &[(&str, &str)]) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        let current = choices.iter().position(|(code, _)| *code == value.as_str());
        let title = current.map_or(value.as_str(), |i| choices[i].1);
        if let Some(i) = select_index(ui, title, choices.iter().map(|(_, s)| *s), current) {
            *value = choices[i].0.to_string();
            return current != Some(i);
        }
        false
    })
}

fn duration_selector(ui: &mut Ui, name: &str, value: &mut f32, choices: &[f32]) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        let current = choices.iter().position(|s| *s == *value);
        let title = format!("{value} 秒");
        if let Some(i) = select_index(
            ui,
            &title,
            choices.iter().map(|v| format!("{v} 秒")),
            current,
        ) {
            *value = choices[i];
            return current != Some(i);
        }
        false
    })
}

struct SystemFont {
    name: String,
    keyword: String,
    path: PathBuf,
}

// 只枚举系统字体目录，不递归跟随软链接，也不将所有字体装入 egui 的主字形图集。
fn system_fonts() -> Vec<SystemFont> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    for (var, suffix) in [
        ("WINDIR", "Fonts"),
        ("LOCALAPPDATA", "Microsoft/Windows/Fonts"),
    ] {
        if let Some(root) = std::env::var_os(var) {
            dirs.push(PathBuf::from(root).join(suffix));
        }
    }
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            dirs.extend([
                PathBuf::from("/System/Library/Fonts"),
                PathBuf::from("/Library/Fonts"),
            ]);
        } else {
            dirs.extend([
                PathBuf::from("/usr/share/fonts"),
                PathBuf::from("/usr/local/share/fonts"),
            ]);
        }
        if let Some(user) = directories::UserDirs::new() {
            dirs.push(user.home_dir().join(if cfg!(target_os = "macos") {
                "Library/Fonts"
            } else {
                ".local/share/fonts"
            }));
        }
    }
    let mut fonts = Vec::new();
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if !kind.is_file()
                || !["ttf", "ttc", "otf", "otc"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(face) = ttf_parser::Face::parse(&bytes, 0) else {
                continue;
            };
            let mut name = None;
            let mut keyword = String::new();
            for record in face.names() {
                if !matches!(
                    record.name_id,
                    ttf_parser::name_id::FULL_NAME | ttf_parser::name_id::FAMILY
                ) {
                    continue;
                }
                let Some(label) = record.to_string().filter(|n| !n.is_empty()) else {
                    continue;
                };
                keyword.push_str(&label.to_lowercase());
                keyword.push('\n');
                if record.name_id == ttf_parser::name_id::FULL_NAME
                    && (name.is_none() || record.language_id == 0x0804)
                {
                    name = Some(label);
                }
            }
            if let Some(name) = name {
                fonts.push(SystemFont {
                    name,
                    keyword,
                    path,
                });
            }
        }
    }
    fonts.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    fonts.dedup_by(|a, b| a.name == b.name);
    fonts
}

fn font_sample(path: &std::path::Path) -> Option<egui::ColorImage> {
    use ab_glyph::{point, Font, FontRef, ScaleFont};
    let bytes = std::fs::read(path).ok()?;
    let font = FontRef::try_from_slice(&bytes).ok()?.into_scaled(32.);
    let fallback = FontRef::try_from_slice(include_bytes!(
        "../../../../src/assets/fonts/SourceHanSansCN-Bold.otf"
    ))
    .ok()?
    .into_scaled(36.);
    let mut image = egui::ColorImage::filled([96, 44], Color32::TRANSPARENT);
    let mut x = 0.;
    for c in "Aa 永".chars() {
        let font = if font.glyph_id(c).0 == 0 {
            &fallback
        } else {
            &font
        };
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(font.scale(), point(x, font.ascent() + 6.));
        x += font.h_advance(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let min = outline.px_bounds().min;
            outline.draw(|x, y, coverage| {
                let x = min.x as i32 + x as i32;
                let y = min.y as i32 + y as i32;
                if (0..96).contains(&x) && (0..44).contains(&y) {
                    image[(x as usize, y as usize)] =
                        Color32::from_white_alpha((coverage * 255.) as u8);
                }
            });
        }
    }
    Some(image)
}

// 一个工作线程串行处理可见行，避免快速滚动时并发读取大量 CJK 字体。
type SampleQueue = mpsc::Sender<(Context, egui::Id, PathBuf)>;

fn font_worker(ctx: Context, list_id: egui::Id) -> SampleQueue {
    let (tx, rx) = mpsc::channel::<(Context, egui::Id, PathBuf)>();
    std::thread::spawn(move || {
        let fonts = Arc::new(system_fonts());
        ctx.data_mut(|d| d.insert_temp(list_id, fonts));
        ctx.request_repaint();
        drop(ctx);
        for (ctx, id, path) in rx {
            if let Some(image) = font_sample(&path) {
                let texture = ctx.load_texture("font-sample", image, egui::TextureOptions::LINEAR);
                ctx.data_mut(|d| d.insert_temp(id, Some(texture)));
                ctx.request_repaint();
            }
        }
    });
    tx
}

#[derive(Default, Clone)]
struct FontSearch {
    query: String,
    matches: Vec<usize>,
    indexed: bool,
    invalid: bool,
}

fn font_picker(ui: &mut Ui, name: &str, font: &mut Option<PathBuf>) -> bool {
    const DEFAULT: &str = "内置（思源黑体）";
    let list_id = egui::Id::new("installed-fonts");
    let fonts = ui.data(|d| d.get_temp::<Arc<Vec<SystemFont>>>(list_id));
    setting(ui, name, CONTROL_WIDTH, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(vec2(CONTROL_WIDTH, CONTROL_HEIGHT), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        if ui.is_rect_visible(rect) {
            let label = font
                .as_ref()
                .and_then(|path| {
                    fonts
                        .as_ref()
                        .and_then(|list| list.iter().find(|f| f.path == *path))
                        .map(|f| f.name.as_str())
                        .or_else(|| path.file_stem()?.to_str())
                })
                .unwrap_or(DEFAULT);
            field_surface(ui, &response);
            label_line(
                ui,
                rect.shrink2(vec2(10., 0.)),
                label,
                13.,
                if font.is_some() {
                    INK
                } else {
                    Color32::from_black_alpha(115)
                },
            );
        }
        let search_id = response.id.with("filter");
        let mut picked = None;
        let popup_id = egui::Popup::default_response_id(&response);
        let open = egui::Popup::is_id_open(ui.ctx(), popup_id) ^ response.clicked();
        let alpha = motion::css(ui.ctx().animate_bool_with_time(
            popup_id.with("opacity"),
            open,
            0.12,
        ));
        if !open && alpha == 0. && !response.clicked() {
            return false;
        }
        let mut popup = settings_popup(&response, 240.);
        if !open {
            if response.clicked() {
                egui::Popup::close_id(ui.ctx(), popup_id);
            }
            popup = popup.open(true);
        }
        popup.show(|ui| {
            if !open {
                ui.disable();
            }
            ui.set_opacity(alpha);
            let mut search = ui
                .data_mut(|d| d.remove_temp::<FontSearch>(search_id))
                .unwrap_or_default();
            let focus = response.clicked() && open;
            if focus {
                search = FontSearch::default();
            }
            let queue = ui
                .data(|d| d.get_temp::<SampleQueue>(list_id))
                .unwrap_or_else(|| {
                    let queue = font_worker(ui.ctx().clone(), list_id);
                    ui.data_mut(|d| d.insert_temp(list_id, queue.clone()));
                    queue
                });
            ui.set_width(240.);
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(8.);
            let (_, row) = ui.allocate_space(vec2(240., 28.));
            let rect = row.shrink2(vec2(8., 0.));
            ui.painter()
                .rect_filled(rect, 0., Color32::from_white_alpha(153));
            let edit = ui.put(
                rect.shrink2(vec2(8., 0.)),
                TextEdit::singleline(&mut search.query)
                    .id_salt("filter")
                    .frame(false)
                    .font(FontId::proportional(12.))
                    .hint_text("搜索字体"),
            );
            if focus {
                edit.request_focus();
            }
            ui.add_space(8.);
            let list = fonts.as_ref().map_or(&[][..], |fonts| fonts.as_slice());
            if edit.changed() {
                search.invalid = false;
            }
            let reset = edit.changed() || !search.indexed;
            if reset {
                let query = search.query.trim().to_lowercase();
                search.matches.clear();
                search.matches.extend(
                    list.iter()
                        .enumerate()
                        .filter(|(_, f)| f.keyword.contains(&query))
                        .map(|(i, _)| i),
                );
                search.indexed = fonts.is_some();
            }
            if open && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(&first) = search.matches.first() {
                    picked = Some(Some(list[first].path.clone()));
                }
            }
            let mut scroll = ScrollArea::vertical()
                .id_salt("font-options")
                .max_height(270.);
            if reset {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, 30., search.matches.len().max(1) + 2, |ui, rows| {
                for i in rows {
                    let item = i
                        .checked_sub(2)
                        .and_then(|index| search.matches.get(index))
                        .map(|&index| &list[index]);
                    let (row, r) = ui.allocate_exact_size(vec2(240., 30.), Sense::click());
                    if i == 2 && item.is_none() {
                        label_line(
                            ui,
                            row.shrink2(vec2(14., 0.)),
                            if fonts.is_some() {
                                "没有匹配的字体"
                            } else {
                                "正在读取系统字体…"
                            },
                            12.,
                            MUTED,
                        );
                        continue;
                    }
                    let selected = (i == 0 && font.is_none())
                        || item.is_some_and(|f| Some(&f.path) == font.as_ref());
                    let hover =
                        ui.ctx()
                            .animate_bool_with_time(r.id, r.hovered() || r.has_focus(), 0.15);
                    let color = if hover > 0.5 { WHITE } else { INK };
                    ui.painter().rect_filled(
                        row,
                        0.,
                        INK.gamma_multiply(if selected { hover.max(0.12) } else { hover }),
                    );
                    let mut label = row.shrink2(vec2(14., 0.));
                    if let Some(item) = item {
                        let sample_id = list_id.with(&item.path);
                        // 只在样张进入可视行时排队渲染。每次仅保留 96 × 44 的小纹理。
                        match ui.data(|d| d.get_temp::<Option<egui::TextureHandle>>(sample_id)) {
                            Some(Some(texture)) => {
                                let sample = Rect::from_center_size(
                                    label.right_center() - vec2(24., 0.),
                                    vec2(48., 22.),
                                );
                                ui.painter().image(
                                    texture.id(),
                                    sample,
                                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                                    color.gamma_multiply(0.75),
                                );
                            }
                            Some(None) => {}
                            None => {
                                ui.data_mut(|d| {
                                    d.insert_temp(sample_id, None::<egui::TextureHandle>)
                                });
                                let _ =
                                    queue.send((ui.ctx().clone(), sample_id, item.path.clone()));
                            }
                        }
                        label.max.x -= 56.;
                    }
                    let title = item.map_or(
                        if i == 0 {
                            DEFAULT
                        } else if search.invalid {
                            "字体文件无效，请重新选择"
                        } else {
                            "选择本地字体文件…"
                        },
                        |f| f.name.as_str(),
                    );
                    label_line(ui, label, title, 13., color);
                    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        if i == 1 {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("字体", &["ttf", "otf", "ttc", "otc"])
                                .pick_file()
                            {
                                if std::fs::read(&path)
                                    .is_ok_and(|bytes| ttf_parser::Face::parse(&bytes, 0).is_ok())
                                {
                                    picked = Some(Some(path));
                                } else {
                                    search.invalid = true;
                                }
                            }
                        } else {
                            picked = Some(item.map(|f| f.path.clone()));
                        }
                    }
                }
            });
            ui.add_space(6.);
            if picked.is_some() {
                ui.close();
            }
            if open {
                ui.data_mut(|d| d.insert_temp(search_id, search));
            }
        });
        if let Some(path) = picked {
            let changed = path != *font;
            *font = path;
            changed
        } else {
            false
        }
    })
}

pub(super) fn font_select(ui: &mut Ui, font: &mut Option<PathBuf>) -> bool {
    font_picker(ui, "字体", font)
}

fn url_field(ui: &mut Ui, name: &str, value: &mut String, hint: &str) -> bool {
    setting(ui, name, CONTROL_WIDTH, |ui| {
        ui.visuals_mut().extreme_bg_color = FIELD;
        ui.add_sized(
            [CONTROL_WIDTH, CONTROL_HEIGHT],
            TextEdit::singleline(value)
                .font(FontId::proportional(13.))
                .hint_text(hint)
                .horizontal_align(Align::Center),
        )
        .on_hover_text(hint)
        .changed()
    })
}

fn path_field(ui: &mut Ui, path: &std::path::Path, width: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
    if !ui.is_rect_visible(rect) {
        return r;
    }
    ui.painter().rect_filled(rect, 0., FIELD);
    let value = path.to_string_lossy();
    label_at(
        ui,
        rect.shrink2(vec2(6., 0.)),
        &value,
        13.,
        INK,
        Align2::CENTER_CENTER,
    );
    r.on_hover_text(value.as_ref())
}

#[derive(Clone, Copy, Default)]
enum Folder {
    Video,
    Download,
    #[default]
    Music,
}

fn add_music_root(roots: &mut Vec<PathBuf>, path: PathBuf) -> bool {
    if roots.iter().any(|root| {
        root == &path || (cfg!(windows) && root.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    }) {
        false
    } else {
        roots.push(path);
        true
    }
}

impl App {
    pub(super) fn import_legacy(&mut self) {
        if let Some(file) = rfd::FileDialog::new()
            .set_title("导入 settings.json、lastPlaylist.json 或 musicVideo.json")
            .add_filter("JSON", &["json"])
            .pick_file()
        {
            let current = self.profile.queue.current().map(|t| t.id.clone());
            let registered = self.profile.shortcuts;
            match self.profile.import(&file) {
                Ok(msg) => {
                    self.notify(msg);
                    if registered && !self.profile.shortcuts {
                        if let Err(e) = self.shell.hotkeys(false) {
                            self.notify(e);
                        }
                    }
                    if self.profile.queue.current().map(|t| t.id.clone()) != current {
                        if self.profile.queue.current().is_some_and(Track::local) {
                            self.load_track(false, self.profile.position, false);
                        } else {
                            self.player.stop();
                            self.loaded.clear();
                            self.lines.clear();
                            self.artwork = None;
                            self.now_playing.track_changed();
                            self.play_seq += 1;
                            if let Some(h) = self.fetching.take() {
                                h.abort();
                            }
                        }
                    }
                    self.profile.apply_transition(&mut self.player);
                    self.changed();
                    self.scan();
                }
                Err(e) => self.notify(e),
            }
        }
    }
    pub(super) fn settings_view(&mut self, ui: &mut Ui) {
        if self.page == Page::Settings && self.recording.is_some() {
            self.capture_shortcut(ui);
        }
        let page = ui.available_rect_before_wrap();
        motion::cascade(ui, 0, |ui| {
            let back = Rect::from_min_size(page.min - vec2(8., 0.), vec2(32., 32.));
            let r = hit(ui, back, "返回");
            let hover = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
            let press = ui.ctx().animate_bool_with_time(
                r.id.with("press"),
                r.is_pointer_button_down_on(),
                0.2,
            );
            let center = back.center();
            let side = 7.8 * (1. - 0.1 * press);
            ui.painter().add(egui::Shape::line(
                vec![
                    center + vec2(side / 2., -side),
                    center - vec2(side / 2., 0.),
                    center + vec2(side / 2., side),
                ],
                Stroke::new(1_f32, INK.gamma_multiply(1. - hover * 0.3)),
            ));
            if r.clicked() {
                self.go_back();
            }
            let title = ui.painter().text(
                back.right_center() + vec2(5., 0.),
                Align2::LEFT_CENTER,
                "设置(离开页面以保存设置或",
                FontId::proportional(17.),
                INK,
            );
            let save = Rect::from_center_size(title.right_center() + vec2(25., 0.), vec2(42., 34.));
            let r = hit(ui, save, "保存设置");
            field_surface(ui, &r);
            label_at(ui, save, "点击", 15., INK, Align2::CENTER_CENTER);
            ui.painter().text(
                save.right_center() + vec2(4., 0.),
                Align2::LEFT_CENTER,
                "保存)",
                FontId::proportional(17.),
                INK,
            );
            if r.clicked() {
                // 写入失败时由 save 的错误提示覆盖成功提示。
                self.notify("设置已保存");
                self.save();
            }
        });
        motion::cascade(ui, 1, |ui| {
            let mut rect = page.shrink2(vec2(page.width() * 0.1, 0.));
            rect.min.y += 47.;
            let mut body = region(ui, rect, "settings-body");
            ScrollArea::vertical()
                .id_salt("settings")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .show(&mut body, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.add_space(21.);
                    let (_, title) = ui.allocate_space(vec2(ui.available_width(), 35.));
                    label_line(ui, title, "设置", 32., INK);
                    if self.account.uid != 0 {
                        self.settings_account(ui);
                    }
                    ui.add_space(OPTION_GAP);
                    let mut changed = self.music_settings(ui);
                    changed |= self.overlay_settings(ui);
                    changed |= self.local_settings(ui);
                    changed |= self.shortcut_settings(ui);
                    changed |= self.other_settings(ui);
                    self.settings_version(ui);
                    ui.add_space(140.);
                    if changed {
                        self.changed();
                    }
                });
        });
    }

    fn settings_account(&mut self, ui: &mut Ui) {
        let id = egui::Id::new(("account-badges", self.account.epoch, self.account.uid));
        let badges = ui
            .data(|d| d.get_temp::<AccountBadges>(id))
            .unwrap_or_else(|| {
                ui.data_mut(|d| d.insert_temp(id, AccountBadges::default()));
                self.call("/user/level", json!({}), move |app, result| {
                    if let Ok(data) = result {
                        let info = &data["data"];
                        if let Some(level) = info["level"].as_u64() {
                            let ratio =
                                info["progress"].as_f64().unwrap_or_default().clamp(0., 1.) as f32;
                            app.ctx.data_mut(|d| {
                                d.get_temp_mut_or_default::<AccountBadges>(id).level =
                                    Some((level, ratio))
                            });
                        }
                    }
                });
                self.call("/vip/info", json!({}), move |app, result| {
                    if let Ok(data) = result {
                        let info = &data["data"];
                        let expires = number(&info["expireTime"]);
                        if expires > chrono::Utc::now().timestamp_millis() as u64 {
                            let plus = info["redplus"] == true;
                            app.ctx.data_mut(|d| {
                                d.get_temp_mut_or_default::<AccountBadges>(id).vip =
                                    Some((plus, expires))
                            });
                        }
                    }
                });
                AccountBadges::default()
            });
        ui.add_space(20.);
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 100.));
        ui.painter().rect_filled(row, 0., FIELD);
        avatar(
            ui,
            Rect::from_min_size(row.min + vec2(40., 15.), vec2(70., 70.)),
            &self.account.avatar,
            &self.account.name,
        );
        let name = Rect::from_min_max(row.min + vec2(125., 8.), row.max - vec2(112., 8.));
        let extra = usize::from(badges.level.is_some()) + usize::from(badges.vip.is_some());
        let mut y = name.center().y - extra as f32 * 11.;
        label_line(
            ui,
            name.translate(vec2(0., y - name.center().y)),
            &self.account.name,
            20.,
            INK,
        );
        if let Some((level, ratio)) = badges.level {
            y += 25.;
            let tag = Rect::from_min_size(pos2(name.left(), y - 9.), vec2(52., 18.));
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    tag.left_top() + vec2(8., 0.),
                    tag.right_top(),
                    tag.right_bottom() - vec2(6., 0.),
                    tag.left_bottom(),
                ],
                Color32::from_gray(212),
                Stroke::NONE,
            ));
            ui.painter().text(
                tag.center(),
                Align2::CENTER_CENTER,
                format!("Lv.{level}"),
                digits(13.),
                INK,
            );
            let bar = Rect::from_min_size(tag.right_center() + vec2(8., -2.5), vec2(80., 5.));
            ui.painter()
                .rect_filled(bar, 0., Color32::from_black_alpha(20));
            let progress = ui
                .ctx()
                .animate_value_with_time(id.with("level"), ratio, 0.5);
            ui.painter().rect_filled(
                Rect::from_min_size(bar.min, vec2(progress * bar.width(), bar.height())),
                0.,
                INK,
            );
        }
        if let Some((plus, expires)) = badges.vip {
            y += 22.;
            let tag = Rect::from_min_size(pos2(name.left(), y - 9.), vec2(75., 18.));
            ui.painter()
                .rect_stroke(tag, 0., Stroke::new(1_f32, INK), StrokeKind::Inside);
            ui.painter().text(
                tag.center(),
                Align2::CENTER_CENTER,
                if plus { "黑胶 VIP+" } else { "黑胶 VIP" },
                FontId::proportional(11.),
                INK,
            );
            ui.painter().text(
                tag.right_center() + vec2(8., 0.),
                Align2::LEFT_CENTER,
                format!("到期：{}", date(expires)),
                FontId::proportional(11.),
                MUTED,
            );
        }
        if hit(ui, name, "账号详情").clicked() {
            self.go(Page::Account);
        }
        let logout = Rect::from_center_size(row.right_center() - vec2(57., 0.), vec2(48., 32.));
        let r = hit(ui, logout, "退出登录");
        ui.painter().text(
            logout.center(),
            Align2::CENTER_CENTER,
            "退出",
            FontId::proportional(14.),
            if r.hovered() { MUTED } else { INK },
        );
        if r.clicked() {
            self.log_out();
        }
    }

    fn performance_switch(
        &mut self,
        ui: &mut Ui,
        name: &str,
        field: fn(&mut Profile) -> &mut bool,
    ) -> bool {
        let mut enabled = *field(&mut self.profile);
        if !switch(ui, name, &mut enabled) {
            return false;
        }
        if enabled {
            self.ask(
                "开启后此功能会消耗一定性能且可能造成卡顿，确定开启吗？".into(),
                move |app| {
                    *field(&mut app.profile) = true;
                    app.changed();
                },
            );
            false
        } else {
            *field(&mut self.profile) = false;
            true
        }
    }

    fn music_settings(&mut self, ui: &mut Ui) -> bool {
        group_title(ui, "音乐");
        let mut changed = text_selector(
            ui,
            "音质选择",
            &mut self.profile.quality,
            &[
                ("standard", "标准"),
                ("higher", "较高"),
                ("exhigh", "极高"),
                ("lossless", "无损"),
                ("hires", "Hi-Res"),
            ],
        );
        changed |= number_field(
            ui,
            "搜索栏显示歌曲数量",
            egui::DragValue::new(&mut self.profile.search_limit).range(1..=20),
        );
        changed |= self.performance_switch(ui, "开启背景封面模糊", |p| &mut p.cover_blur);
        changed |= self.performance_switch(ui, "开启歌词模糊", |p| &mut p.lyric_blur);
        changed |= switch(ui, "开启歌词补全计划", &mut self.profile.lyric_completion);
        for (label, value, min) in [
            ("歌词字体大小", &mut self.profile.lyric_size, 14.),
            ("歌词翻译字体大小", &mut self.profile.translation_size, 8.),
            ("罗马歌词字体大小", &mut self.profile.romanization_size, 8.),
        ] {
            changed |= number_field(ui, label, egui::DragValue::new(value).range(min..=55.));
        }
        changed |= number_field(
            ui,
            "歌词间奏等待时间(单位：秒)",
            egui::DragValue::new(&mut self.profile.lyric_interlude).range(0..=3600),
        );
        let mut transition = text_selector(
            ui,
            "切歌过渡模式",
            &mut self.profile.transition_mode,
            &[
                ("smart", "智能过渡"),
                ("fade", "淡入淡出"),
                ("gapless", "无缝切歌"),
                ("off", "关闭"),
            ],
        );
        match self.profile.transition_mode.as_str() {
            "smart" => {
                transition |= duration_selector(
                    ui,
                    "过渡时长",
                    &mut self.profile.transition,
                    &[2., 3., 4., 5., 6., 8., 10.],
                )
            }
            "fade" => {
                transition |= duration_selector(
                    ui,
                    "淡入时长",
                    &mut self.profile.fade_in_duration,
                    &[0.2, 0.3, 0.4, 0.6, 0.8, 1., 1.5, 2.],
                );
                transition |= duration_selector(
                    ui,
                    "淡出时长",
                    &mut self.profile.fade_out_duration,
                    &[0.1, 0.2, 0.3, 0.5, 0.8, 1.],
                );
            }
            _ => {}
        }
        if transition {
            self.profile.apply_transition(&mut self.player);
            changed = true;
        }
        changed |= self.performance_switch(ui, "开启音乐视频功能", |p| &mut p.music_video);
        if self.profile.music_video
            && setting(
                ui,
                "删除所有未被使用的音乐视频",
                CONTROL_WIDTH,
                |ui| field_button(ui, "清除", CONTROL_WIDTH).clicked(),
            )
        {
            self.clear_unused_videos();
        }
        changed
    }

    fn extra_preferences(&mut self, ui: &mut Ui) -> bool {
        let mut changed = switch(ui, "显示歌词翻译", &mut self.profile.show_translation);
        changed |= switch(ui, "显示罗马音", &mut self.profile.show_romanization);
        changed |= number_field(
            ui,
            "搜索每页显示歌曲数量",
            egui::DragValue::new(&mut self.profile.page_size).range(10..=200),
        );
        setting(ui, "定时暂停", CONTROL_WIDTH, |ui| {
            if let Some(until) = self.sleep {
                let left = until.saturating_duration_since(Instant::now());
                ui.add_sized(
                    [100., CONTROL_HEIGHT],
                    egui::Label::new(format!("剩余 {}", clock(left.as_millis() as u64))),
                );
                if field_button(ui, "取消定时", 90.).clicked() {
                    self.sleep = None;
                    self.player
                        .set_volume(if self.muted { 0. } else { self.profile.volume });
                }
            } else {
                changed |= ui
                    .add_sized(
                        [100., CONTROL_HEIGHT],
                        egui::DragValue::new(&mut self.profile.sleep_minutes)
                            .range(1..=180)
                            .suffix(" 分钟"),
                    )
                    .changed();
                if field_button(ui, "开始定时", 90.).clicked() {
                    self.sleep = Some(
                        Instant::now()
                            + Duration::from_secs(u64::from(self.profile.sleep_minutes) * 60),
                    );
                }
            }
        });
        changed
    }

    fn local_settings(&mut self, ui: &mut Ui) -> bool {
        group_title(ui, "本地");
        let editor = ui.make_persistent_id("folder-editor");
        let mut manual = ui.data_mut(|d| d.remove_temp::<(Folder, String)>(editor));
        let mut changed = false;
        let mut rescan = false;
        let width = ui.available_width() - 120.;
        let path_width = (ui.ctx().content_rect().width() * 0.5).min(width - 158.);
        for (folder, label, current) in [
            (Folder::Video, "音乐视频缓存", &mut self.profile.video_dir),
            (Folder::Download, "下载目录", &mut self.profile.download_dir),
        ] {
            if matches!(folder, Folder::Video) && !self.profile.music_video {
                continue;
            }
            setting(ui, label, path_width + 158., |ui| {
                if let Some(path) = current.as_deref() {
                    path_field(ui, path, path_width);
                } else {
                    let (_, rect) = ui.allocate_space(vec2(path_width, 30.));
                    ui.painter().rect_filled(rect, 0., FIELD);
                    label_at(ui, rect, "待选择", 13., INK, Align2::CENTER_CENTER);
                }
                if field_button(ui, "选择", 56.).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(format!("选择{label}"))
                        .pick_folder()
                    {
                        *current = Some(path);
                        rescan |= matches!(folder, Folder::Download);
                        changed = true;
                    }
                }
                if field_button(ui, "手动输入", 82.).clicked() {
                    manual = Some((
                        folder,
                        current
                            .as_deref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    ));
                }
            });
        }
        let mut remove = None;
        let tip = "可同时添加多个目录；右键移除不需要的目录。路径需为绝对路径（Linux/macOS 多为「/home/…」开头；Windows 为盘符路径）。数据量过大时扫描会较慢。";
        let path_width = path_width.min(width - 184.);
        let tip = ui
            .painter()
            .layout(tip.into(), FontId::proportional(10.), INK, path_width);
        let height = (40. * self.profile.roots.len() as f32 + tip.size().y).max(34.);
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), height));
        label_line(ui, row, "本地目录", 16., INK);
        let mut list = region(
            ui,
            Rect::from_min_size(
                row.right_top() - vec2(path_width + 185., 0.),
                vec2(path_width, height),
            ),
            "roots",
        );
        list.spacing_mut().item_spacing.y = 10.;
        for (i, root) in self.profile.roots.iter().enumerate() {
            let r = path_field(&mut list, root, path_width);
            if r.secondary_clicked() {
                remove = Some(i);
            }
        }
        let tip_at = list.next_widget_position();
        list.painter().galley(tip_at, tip, INK);
        if let Some(i) = remove {
            self.profile.roots.remove(i);
            rescan = true;
        }
        let mut buttons = ui.new_child(
            UiBuilder::new()
                .id_salt("add-folder")
                .max_rect(Rect::from_min_size(
                    row.right_center() - vec2(175., 17.),
                    vec2(174., 34.),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        buttons.spacing_mut().item_spacing.x = 10.;
        if field_button(&mut buttons, "添加", 56.).clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("选择音乐文件夹")
                .pick_folder()
            {
                rescan |= add_music_root(&mut self.profile.roots, path);
            }
        }
        if field_button(&mut buttons, "手动输入路径", 108.).clicked() {
            manual = Some((Folder::Music, String::new()));
        }
        #[cfg(target_os = "linux")]
        ui.label(RichText::new("Linux：若系统文件选择器异常（如部分 Wayland 环境），请用「手动输入」填写目录路径。").size(10.));
        ui.add_space(OPTION_GAP);
        if let Some((folder, mut value)) = manual {
            let label = match folder {
                Folder::Music => "输入本地目录",
                Folder::Download => "输入下载目录",
                Folder::Video => "输入缓存目录",
            };
            let mut close = false;
            setting(ui, label, width, |ui| {
                let edit = ui.add_sized(
                    [width - 156., CONTROL_HEIGHT],
                    TextEdit::singleline(&mut value).hint_text("文件夹绝对路径"),
                );
                let submit = field_button(ui, "确定", 68.).clicked()
                    || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                close = field_button(ui, "取消", 68.).clicked()
                    || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)));
                if submit {
                    let path = PathBuf::from(value.trim().trim_matches('"'));
                    if !path.is_absolute() || !path.is_dir() {
                        self.notify("请输入现有文件夹的绝对路径");
                        return;
                    }
                    match folder {
                        Folder::Music => rescan |= add_music_root(&mut self.profile.roots, path),
                        Folder::Download => {
                            self.profile.download_dir = Some(path);
                            rescan = true;
                        }
                        Folder::Video => self.profile.video_dir = Some(path),
                    }
                    changed = true;
                    close = true;
                }
            });
            if !close {
                ui.data_mut(|d| d.insert_temp(editor, (folder, value)));
            }
        }
        let status = if self.scanning {
            format!("正在扫描 · {} 首", self.scanned)
        } else {
            format!("本地曲库 · {} 首", self.library.len())
        };
        let scan = setting(ui, &status, CONTROL_WIDTH, |ui| {
            field_button(ui, "扫描曲库", CONTROL_WIDTH).clicked()
        });
        if rescan || scan {
            self.scan();
        }
        changed |= rescan;
        if setting(ui, "导入旧版设置或队列", CONTROL_WIDTH, |ui| {
            field_button(ui, "选择 JSON 文件", CONTROL_WIDTH).clicked()
        }) {
            self.import_legacy();
        }
        group_title(ui, "下载");
        changed |= switch(ui, "下载歌曲封面", &mut self.profile.save_cover);
        changed |= switch(ui, "下载歌曲信息", &mut self.profile.save_info);
        changed |= switch(ui, "下载歌词", &mut self.profile.save_lyrics);
        if setting(ui, "下载管理", CONTROL_WIDTH, |ui| {
            field_button(ui, "查看下载任务", CONTROL_WIDTH).clicked()
        }) {
            self.go(Page::Downloads);
        }
        changed
    }

    fn other_settings(&mut self, ui: &mut Ui) -> bool {
        group_title(ui, "其他");
        let mut changed = false;
        for (name, index) in [
            ("开启首页页面", 0),
            ("开启云盘页面", 2),
            ("开启听歌识曲", 5),
            ("开启心动模式", 3),
            ("开启一起听页面", 4),
            ("开启排行榜页面", 1),
        ] {
            changed |= switch(ui, name, &mut self.profile.navigation[index]);
        }
        if font_picker(ui, "自定义字体", &mut self.profile.custom_font) {
            install(
                &self.ctx,
                self.profile.custom_font.as_deref(),
                &self.profile.overlay_settings,
            );
            changed = true;
        }
        if self.shell.has_tray() {
            changed |= selector(
                ui,
                "退出应用时",
                &mut self.profile.tray_close,
                &[(true, "最小化至托盘"), (false, "直接退出")],
            );
        }
        // 独立包只接受 Rust 发布物，不能连接原版安装器专用的镜像服务。
        changed |= text_selector(
            ui,
            "更新源",
            &mut self.profile.update_source,
            &[
                ("github", "GitHub 官方"),
                ("githubMirror", "GitHub 镜像加速"),
            ],
        );
        if selector(
            ui,
            "更新渠道",
            &mut self.profile.preview_updates,
            &[(false, "正式版"), (true, "预览版")],
        ) {
            self.update = None;
            changed = true;
        }
        changed |= switch(ui, "自动更新", &mut self.profile.auto_update);
        changed |= switch(ui, "自动选择最快镜像站", &mut self.profile.auto_mirror);
        if !self.profile.auto_mirror {
            changed |= url_field(
                ui,
                "自定义 GitHub 镜像站",
                &mut self.profile.github_mirror,
                "留空使用官方源，如 https://gh.llkk.cc/",
            );
        }
        if setting(ui, "测试镜像站速度", CONTROL_WIDTH, |ui| {
            if self.checking {
                ui.disable();
            }
            field_button(
                ui,
                if self.checking {
                    "测试中..."
                } else {
                    "开始测试"
                },
                CONTROL_WIDTH,
            )
            .clicked()
        }) {
            self.test_update_mirror();
        }
        if !self.mirror_results.is_empty() {
            Frame::NONE.fill(FIELD).inner_margin(10).show(ui, |ui| {
                for (i, (host, latency)) in self.mirror_results.iter().enumerate() {
                    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 26.));
                    label_line(ui, row, &format!("{}.   {host}", i + 1), 13., INK);
                    label_at(
                        ui,
                        row,
                        &format!("{latency}ms"),
                        13.,
                        MUTED,
                        Align2::RIGHT_CENTER,
                    );
                }
            });
            ui.add_space(OPTION_GAP);
        }
        changed |= url_field(
            ui,
            "更新加速地址",
            &mut self.profile.update_proxy,
            "留空不加速，如 https://gh.llkk.cc/",
        );
        if switch(ui, "日志落盘", &mut self.profile.log_to_file) {
            self.notify(if self.profile.log_to_file {
                "日志落盘已开启"
            } else {
                "日志落盘已关闭"
            });
            changed = true;
        }
        if self.profile.log_to_file {
            setting(ui, "日志目录", 430., |ui| {
                path_field(ui, &self.dir.join("logs"), 320.);
                if field_button(ui, "打开文件夹", 100.).clicked() {
                    self.open_log_folder();
                }
            });
        }
        changed |= self.extra_preferences(ui);
        let width = ui.available_width() - 154.;
        setting(ui, "独立数据目录", width, |ui| {
            path_field(ui, &self.dir, width)
        });
        changed
    }

    fn clear_unused_videos(&mut self) {
        let Some(directory) = self.profile.video_dir.as_ref() else {
            self.notify("请先在设置中设置音乐视频缓存目录");
            return;
        };
        let directory = directory.clone();
        self.ask(
            format!(
                "清除 {} 中未关联的音乐视频缓存？手动保存的视频不会被删除。",
                directory.display()
            ),
            move |app| {
                // 普通 MV 下载名精确到秒，只有编辑器写入的缓存额外包含三位毫秒。
                let used: HashSet<String> = app
                    .profile
                    .videos
                    .paths()
                    .filter_map(|p| p.file_name().and_then(|name| name.to_str()))
                    .map(str::to_ascii_lowercase)
                    .collect();
                let result = (|| -> std::io::Result<usize> {
                    let mut count = 0;
                    for entry in std::fs::read_dir(&directory)? {
                        let entry = entry?;
                        let name = entry.file_name();
                        let Some(name) = name.to_str() else { continue };
                        if used.contains(&name.to_ascii_lowercase())
                            || !entry.file_type()?.is_file()
                        {
                            continue;
                        }
                        let Some(stamp) = name
                            .strip_prefix("Hydrogen-MV-")
                            .and_then(|name| name.strip_suffix(".mp4"))
                        else {
                            continue;
                        };
                        if stamp.len() == 19
                            && stamp.bytes().enumerate().all(|(i, b)| {
                                if i == 8 || i == 15 {
                                    b == b'-'
                                } else {
                                    b.is_ascii_digit()
                                }
                            })
                        {
                            std::fs::remove_file(entry.path())?;
                            count += 1;
                        }
                    }
                    Ok(count)
                })();
                app.notify(match result {
                    Ok(count) => format!("清除完毕，共清除 {count} 个视频文件"),
                    Err(e) => format!("删除失败：{e}"),
                });
            },
        );
    }

    fn settings_version(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 10.;
            ui.add(
                egui::Image::new(egui::include_image!("../../../../img/icon.png"))
                    .fit_to_exact_size(vec2(65., 65.)),
            );
            ui.label(
                RichText::new(updates::display_version(env!("CARGO_PKG_VERSION")))
                    .font(digits(15.)),
            );
            ui.add_space(5.);
            if ui
                .add_enabled_ui(!self.checking, |ui| {
                    field_button(
                        ui,
                        if self.checking {
                            "检查中..."
                        } else {
                            "检查更新"
                        },
                        96.,
                    )
                    .clicked()
                })
                .inner
            {
                self.check_updates();
            }
            for (label, url) in [
                (
                    "Made by Kaidesuyo",
                    "https://github.com/Kaidesuyo/Hydrogen-Music",
                ),
                (
                    "Modified by jinghuashang",
                    "https://github.com/jinghuashang/Hydrogen-Music",
                ),
            ] {
                ui.hyperlink_to(RichText::new(label).font(digits(14.)).color(INK), url);
            }
        });
    }
}

fn download_row(ui: &mut Ui, index: usize, song: &Track, progress: u8, status: &str) -> bool {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
    super::lists::row_highlight(ui, &response, false);
    let p = ui.painter();
    p.text(
        row.left_center() + vec2(15., 0.),
        Align2::CENTER_CENTER,
        index + 1,
        digits(14.),
        INK,
    );
    let title = Rect::from_min_max(row.min + vec2(30., 8.), row.right_top() + vec2(-50., 29.));
    label_line(ui, title, &song.title, 14., INK);
    let bar = Rect::from_min_max(row.min + vec2(30., 33.), row.right_top() + vec2(-50., 41.));
    p.rect_filled(bar, 0., Color32::from_black_alpha(26));
    // 第一行是只读进度条，切换歌曲时不能沿用上一首的动画值。
    if index == 0 {
        let value = ui.ctx().animate_value_with_time(
            response.id.with(("download-progress", &song.id)),
            f32::from(progress),
            0.5,
        );
        if value > 0. {
            let filled = Rect::from_min_size(bar.min, vec2(bar.width() * value / 100., 8.));
            p.rect_filled(filled, 0., INK);
        }
    }
    p.text(
        bar.right_center() + vec2(25., 0.),
        Align2::CENTER_CENTER,
        format!("{progress}%"),
        digits(12.),
        INK,
    );
    let remove = Rect::from_center_size(row.right_top() + vec2(-25., 18.), vec2(20., 20.));
    let button = hit(ui, remove, "移除下载任务");
    if response.contains_pointer() || button.hovered() || button.has_focus() {
        ui.painter().text(
            remove.center(),
            Align2::CENTER_CENTER,
            icons::X,
            FontId::proportional(15.),
            if button.hovered() { ERROR } else { MUTED },
        );
    }
    response
        .on_hover_ui(|ui| {
            ui.label(crate::nfc(&song.title));
            ui.label(crate::nfc(song.artist()));
            ui.small(format!("{status} · 右键移除下载任务"));
        })
        .secondary_clicked()
        || button.clicked()
        || button.secondary_clicked()
}

impl App {
    fn cancel_download(&mut self) {
        // 保留 current 直到下载线程退出，确保新任务不会收到旧进度或错误。
        if let Some(client) = self.transfers.client.take() {
            client.cancel();
        }
        if self.transfers.waiting.is_empty() {
            self.transfers.paused = false;
        }
    }

    pub(super) fn downloads_view(&mut self, ui: &mut Ui) {
        let bounds = ui.available_rect_before_wrap();
        let id = ui.id().with("download-transition");
        let now = ui.input(|i| i.time);
        let visible = self.transfers.client.is_some() || !self.transfers.waiting.is_empty();
        let start = match ui.data(|d| d.get_temp::<(bool, f64)>(id)) {
            Some((previous, start)) if previous == visible => start,
            previous => {
                let start = if previous.is_some() { now } else { now - 0.2 };
                ui.data_mut(|d| d.insert_temp(id, (visible, start)));
                start
            }
        };
        let t = if ui.style().animation_time > 0. {
            motion::ease(((now - start) / 0.2) as f32, [0.14, 0.91, 0.58, 1.])
        } else {
            1.
        };
        if t < 1. {
            ui.ctx().request_repaint();
        }
        let shown = if visible { t } else { 1. - t };
        let mut area = bounds;
        if !self.transfers.completed.is_empty() || !self.transfers.errors.is_empty() {
            let records_id = ui.id().with("download-records");
            let mut open = ui.data(|d| d.get_temp::<bool>(records_id)).unwrap_or(false);
            let footer = Rect::from_min_max(bounds.left_bottom() - vec2(0., 28.), bounds.max);
            area.max.y = footer.top();
            let r = hit(
                ui,
                footer,
                if open {
                    "返回下载队列"
                } else {
                    "查看下载记录"
                },
            );
            let label = if open {
                "返回下载队列".to_owned()
            } else {
                format!(
                    "已完成 {}  /  未完成 {}",
                    self.transfers.completed.len(),
                    self.transfers.errors.len()
                )
            };
            label_at(
                ui,
                footer,
                &label,
                12.,
                if r.hovered() { INK } else { MUTED },
                Align2::CENTER_CENTER,
            );
            if r.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(records_id, open));
            }
            if open {
                self.download_records(&mut region(ui, area, "download-history"));
                if self.transfers.completed.is_empty() && self.transfers.errors.is_empty() {
                    ui.data_mut(|d| d.remove::<bool>(records_id));
                }
                return;
            }
        }
        let mut empty = region(ui, area, "downloads-empty");
        motion::zoom(
            &mut empty,
            area,
            1. - 0.05 * shown,
            1. - shown,
            area,
            |ui| {
                ui.painter().text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    "NONE",
                    digits(16.),
                    INK,
                );
            },
        );
        let controls = Rect::from_min_size(area.min, vec2(area.width(), 22.));
        let mut toolbar = region(ui, controls, "download-control");
        motion::zoom(
            &mut toolbar,
            controls,
            0.95 + 0.05 * shown,
            shown,
            area,
            |ui| {
                self.download_toolbar(ui, controls);
            },
        );
        // 恢复下载可能已把等待队首转为当前任务，清空则直接移除了整队。
        let current = self
            .transfers
            .current
            .as_ref()
            .filter(|_| self.transfers.client.is_some());
        let active = current.is_some();
        let count = usize::from(active) + self.transfers.waiting.len();
        if count == 0 {
            return;
        }
        area.min.y = controls.bottom() + 10.;
        let mut body = region(ui, area, "download-items");
        body.spacing_mut().item_spacing.y = 0.;
        let mut remove = None;
        ScrollArea::vertical()
            .id_salt("downloads")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show_rows(&mut body, 54., count, |ui, rows| {
                for index in rows {
                    let (song, progress, status) =
                        if let Some(song) = current.filter(|_| index == 0) {
                            let status = if self.transfers.paused {
                                "已暂停"
                            } else {
                                "下载中"
                            };
                            (song, self.transfers.percent, status)
                        } else {
                            (
                                &self.transfers.waiting[index - usize::from(active)],
                                0,
                                "等待中",
                            )
                        };
                    if download_row(ui, index, song, progress, status) {
                        remove = Some(index);
                    }
                }
            });
        if let Some(index) = remove {
            if active && index == 0 {
                self.cancel_download();
            } else {
                self.transfers.waiting.remove(index - usize::from(active));
                if !active && self.transfers.waiting.is_empty() {
                    self.transfers.paused = false;
                }
            }
        }
    }

    fn download_records(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("download-records")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                if !self.transfers.errors.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("未完成").size(15.));
                        if icon(ui, icons::TRASH, "清除失败记录", 15.).clicked() {
                            self.transfers.errors.clear();
                        }
                    });
                    for message in &self.transfers.errors {
                        ui.add_space(8.);
                        ui.label(RichText::new(message).size(13.).color(ERROR));
                    }
                    ui.add_space(18.);
                }
                if !self.transfers.completed.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("已完成（{}）", self.transfers.completed.len()))
                                .size(15.),
                        );
                        if icon(ui, icons::TRASH, "清除记录，不删除文件", 15.).clicked() {
                            self.transfers.completed.clear();
                        }
                    });
                    let mut play = None;
                    for path in self.transfers.completed.iter().rev() {
                        let (row, r) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        super::lists::row_highlight(ui, &r, false);
                        play_triangle(ui, row.left_center() + vec2(12., 0.), 13., INK);
                        label_line(
                            ui,
                            Rect::from_min_max(row.min + vec2(30., 0.), row.max),
                            &path.file_name().unwrap_or_default().to_string_lossy(),
                            14.,
                            INK,
                        );
                        if r.on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(path.to_string_lossy().as_ref())
                            .clicked()
                        {
                            play = Some(path.clone());
                        }
                    }
                    if let Some(path) = play {
                        self.import_paths(vec![path]);
                    }
                }
            });
    }

    fn download_toolbar(&mut self, ui: &mut Ui, rect: Rect) {
        let paused = self.transfers.paused;
        let t = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("download-paused"), paused, 0.2);
        let size = vec2(40., rect.height());
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min + vec2(40. * t, 0.), size),
            0.,
            INK,
        );
        for (i, name) in ["开始", "暂停"].iter().enumerate() {
            let part = Rect::from_min_size(rect.min + vec2(i as f32 * 40., 0.), size);
            let r = hit(ui, part, "");
            ui.painter().text(
                part.center(),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(14.),
                if (i == 1) == (t > 0.5) { WHITE } else { INK },
            );
            if r.clicked() && (i == 1) != paused {
                self.pause_download();
            }
        }
        let trash = Rect::from_center_size(rect.right_center() - vec2(10., 0.), vec2(20., 20.));
        let button = hit(ui, trash, "清空下载任务，不删除已下载文件");
        ui.painter().text(
            trash.center(),
            Align2::CENTER_CENTER,
            icons::TRASH,
            FontId::proportional(20.),
            if button.hovered() { MUTED } else { INK },
        );
        if button.clicked() {
            self.transfers.waiting.clear();
            self.cancel_download();
        }
    }

    pub(super) fn recognition_view(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        // 原版左右栏的 flex-basis 分别是 55% / 100%，两侧共同收缩。
        let width = ((area.width() - 50.) * 0.55 / 1.55).clamp(236., 450.);
        let left = Rect::from_min_size(area.min + vec2(0., 29.), vec2(width, area.height() - 29.));
        let right = Rect::from_min_max(left.right_top() + vec2(50., 0.), area.max);
        motion::cascade(ui, 0, |ui| {
            let title = area.min + vec2(3., 12.);
            ui.painter()
                .rect_filled(Rect::from_center_size(title, vec2(6., 6.)), 0., INK);
            ui.painter().text(
                title + vec2(8., 0.),
                Align2::LEFT_CENTER,
                "听歌识曲",
                FontId::proportional(16.),
                INK,
            );
            self.microphone_panel(ui, left);
        });
        motion::cascade(ui, 1, |ui| {
            let mut results = region(ui, right, "match-results");
            if self.recognizing && !self.capture.cancelled() {
                self.capture.drain_logs(&mut self.match_panel.logs);
            }
            ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .show(&mut results, |ui| self.match_results(ui));
        });
    }

    fn match_results(&mut self, ui: &mut Ui) {
        let results = &self.match_panel.results;
        let logs = &self.match_panel.logs;
        let mut action = None;
        let dim = Color32::from_black_alpha(102);
        ui.spacing_mut().item_spacing.y = 0.;
        if !results.is_empty() {
            ui.label(RichText::new("识别结果").size(14.));
            ui.add_space(12.);
            for (i, item) in results.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
                let song = &item.song;
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response.double_clicked() {
                    action = Some((i, lists::RowAction::Play));
                }
                if let Some(a) = self.song_menu(&response, song) {
                    action = Some((i, a));
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let t = ui.ctx().animate_value_with_time(
                    response.id,
                    if response.is_pointer_button_down_on() {
                        26.
                    } else if response.hovered() || response.has_focus() {
                        13.
                    } else {
                        0.
                    },
                    0.15,
                );
                ui.painter()
                    .rect_filled(rect, 4., Color32::from_black_alpha(t as u8));
                ui.painter().text(
                    rect.left_center() + vec2(24., 0.),
                    Align2::CENTER_CENTER,
                    i + 1,
                    FontId::proportional(12.),
                    Color32::from_black_alpha(77),
                );
                let mut end = rect.right() - 12.;
                if let Some(ms) = item.start_ms {
                    end = ui
                        .painter()
                        .text(
                            pos2(end, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{}:{:02}", ms / 60000, ms / 1000 % 60),
                            FontId::proportional(10.),
                            Color32::from_black_alpha(77),
                        )
                        .left()
                        - 12.;
                }
                let x = rect.left() + 44.;
                let top = rect.top() + 9.;
                label_line(
                    ui,
                    Rect::from_min_max(pos2(x, top), pos2(end, top + 20.)),
                    &song.title,
                    13.,
                    INK,
                );
                label_line(
                    ui,
                    Rect::from_min_max(pos2(x, top + 22.), pos2(end, top + 38.)),
                    &format!("{}  -  {}", song.artist(), song.album),
                    10.,
                    dim,
                );
            }
            ui.add_space(24.);
        } else if self.match_panel.no_result {
            ui.vertical_centered(|ui| {
                ui.add_space(20.);
                ui.label(
                    RichText::new("未识别到匹配的歌曲，请重试")
                        .size(12.)
                        .color(dim),
                );
                ui.add_space(44.);
            });
        }
        if !logs.is_empty() {
            ui.label(RichText::new("日志").size(12.).color(dim));
            ui.add_space(8.);
            Frame::NONE
                .fill(Color32::from_black_alpha(8))
                .corner_radius(4)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("match-log")
                        .max_height(200.)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            for line in logs {
                                let mut job = egui::text::LayoutJob::simple(
                                    line.clone(),
                                    FontId::monospace(10.),
                                    Color32::from_black_alpha(128),
                                    ui.available_width(),
                                );
                                job.sections[0].format.line_height = Some(18.);
                                job.wrap.break_anywhere = true;
                                ui.label(job);
                            }
                        });
                });
        }
        if let Some((index, action)) = action {
            let song = results[index].song.clone();
            self.song_action(song, action);
        }
    }

    fn microphone_panel(&mut self, ui: &mut Ui, rect: Rect) {
        use crate::recognition::Input;
        let p = ui.painter().clone();
        p.rect_filled(rect, 0., Color32::from_white_alpha(77));
        let footer = rect.shrink2(vec2(10., 8.));
        p.hline(
            footer.x_range(),
            footer.bottom() - 17.,
            Stroke::new(0.5_f32, INK),
        );
        p.text(
            footer.right_bottom(),
            Align2::RIGHT_BOTTOM,
            "AUDIO MATCH",
            FontId::proportional(9.),
            Color32::from_gray(181),
        );
        let busy = self.recognizing && !self.capture.cancelled();
        let recording = busy && self.capture.recording();
        let processing = busy && !recording;
        let expand = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("wave"), recording, 0.2);
        let wave_height = (rect.height() - 212.).clamp(0., 80.) * expand;
        let error = &self.match_panel.error;
        let message = (!error.is_empty()).then(|| {
            let mut job = egui::text::LayoutJob::simple(
                error.clone(),
                FontId::proportional(11.),
                Color32::from_rgb(146, 64, 14),
                rect.width() - 64.,
            );
            job.wrap.max_rows = 3;
            p.layout_job(job)
        });
        let error_height = message.as_ref().map_or(0., |g| g.size().y + 32.);
        let shift = if recording {
            40.
        } else if processing {
            14.
        } else {
            0.
        };
        let center = rect.center() - vec2(0., 23. + shift + (wave_height + error_height) * 0.5);
        let button = Rect::from_center_size(center, vec2(80., 80.));
        let r = ui.interact(
            button,
            ui.id().with("capture"),
            if processing {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let radius = ui.ctx().animate_value_with_time(
            r.id,
            if r.is_pointer_button_down_on() {
                38.
            } else if r.hovered() && !processing {
                42.
            } else {
                40.
            },
            0.3,
        );
        let hint_color = Color32::from_black_alpha(128);
        let mut hint_y = center.y + 61.;
        let hint;
        if recording {
            let elapsed = self.capture.elapsed();
            let phase = ui.input(|i| (i.time / 1.5).fract() as f32);
            let pulse = (1. - (phase * std::f32::consts::TAU).cos()) * 0.5;
            p.circle_filled(
                center,
                radius + pulse * 15.,
                Color32::from_rgba_unmultiplied(229, 62, 62, (102. * (1. - pulse)) as u8),
            );
            p.circle_filled(center, radius, Color32::from_rgb(229, 62, 62));
            p.rect_filled(Rect::from_center_size(center, vec2(22., 22.)), 3., WHITE);
            p.text(
                center + vec2(0., 70.),
                Align2::CENTER_CENTER,
                format!("{elapsed:.1}s / {}s", self.recognition_seconds),
                FontId::proportional(24.),
                INK,
            );
            hint = "点击停止识别";
            hint_y += 47.;
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.capture.stop();
            }
        } else if processing {
            p.circle_filled(center, 40., Color32::from_black_alpha(179));
            p.circle_stroke(
                center,
                12.,
                Stroke::new(3_f32, Color32::from_white_alpha(77)),
            );
            let angle = ui.input(|i| (i.time / 0.8).fract() as f32) * std::f32::consts::TAU;
            let arc = (0..=12)
                .map(|i| {
                    let a = angle + std::f32::consts::FRAC_PI_2 * (i as f32 / 12. - 1.5);
                    center + vec2(a.cos(), a.sin()) * 12.
                })
                .collect();
            p.add(egui::Shape::line(arc, Stroke::new(3_f32, WHITE)));
            hint = "识别中...";
        } else {
            let duration = Rect::from_center_size(center - vec2(0., 60.), vec2(186., 18.));
            p.text(
                duration.left_center(),
                Align2::LEFT_CENTER,
                "识别时长",
                FontId::proportional(11.),
                hint_color,
            );
            let rail = Rect::from_center_size(duration.center() + vec2(11., 0.), vec2(100., 3.));
            let slider = ui
                .interact(
                    rail.expand2(vec2(6., 9.)),
                    ui.id().with("duration"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if let Some(pos) = slider.interact_pointer_pos() {
                let ratio = ((pos.x - rail.left()) / rail.width()).clamp(0., 1.);
                self.recognition_seconds = 1 + (ratio * 14.).round() as u32;
                slider.request_focus();
            }
            if slider.has_focus() {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                    self.recognition_seconds = self.recognition_seconds.saturating_sub(1).max(1);
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
                    self.recognition_seconds = (self.recognition_seconds + 1).min(15);
                }
            }
            p.rect_filled(rail, 2., Color32::from_black_alpha(38));
            let x = rail.left() + (self.recognition_seconds - 1) as f32 * rail.width() / 14.;
            p.circle_filled(
                pos2(x, rail.center().y),
                if slider.has_focus() { 7. } else { 6. },
                INK,
            );
            p.text(
                duration.right_center(),
                Align2::RIGHT_CENTER,
                format!("{}s", self.recognition_seconds),
                FontId::proportional(11.),
                INK,
            );
            p.circle_filled(center, radius, INK);
            // 按原图标 24 单位坐标绘制麦克风，随按钮一起缩放。
            let s = radius / 30.;
            p.rect_filled(
                Rect::from_center_size(center - vec2(0., 4. * s), vec2(6., 14.) * s),
                4.,
                WHITE,
            );
            let arc = (0..=20)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::PI / 20.;
                    center + vec2(a.cos(), a.sin()) * (6. * s)
                })
                .collect();
            p.add(egui::Shape::line(arc, Stroke::new(2. * s, WHITE)));
            p.vline(
                center.x,
                center.y + 6. * s..=center.y + 10. * s,
                Stroke::new(2. * s, WHITE),
            );
            #[cfg(windows)]
            let (main, label) = (Input::System, "点击识别系统音频");
            #[cfg(not(windows))]
            let (main, label) = (Input::Microphone, "点击使用麦克风识别");
            hint = label;
            if r.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("音频仅在本机处理，识别服务只接收指纹")
                .clicked()
            {
                self.recognize(main);
            }
            let y = footer.bottom() - 33.;
            #[cfg(windows)]
            if match_source(ui, pos2(center.x - 42., y), "麦克风识别") {
                self.recognize(Input::Microphone);
            }
            let x = center.x + if cfg!(windows) { 42. } else { 0. };
            if match_source(ui, pos2(x, y), "从文件识别") {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("选择要识别的音频")
                    .pick_file()
                {
                    self.recognize(Input::File(path));
                }
            }
        }
        p.text(
            pos2(center.x, hint_y),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(12.),
            hint_color,
        );
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if wave_height > 0. {
            let wave = Rect::from_min_size(
                pos2(rect.left() + 20., hint_y + 29.),
                vec2(rect.width() - 40., wave_height),
            );
            p.rect_filled(wave, 4., Color32::from_black_alpha(8));
            let levels = self.capture.waveform();
            let step = wave.width() / levels.len() as f32;
            let progress = self.capture.elapsed() / self.recognition_seconds as f32;
            let visible = (progress * levels.len() as f32).ceil() as usize;
            for (i, peak) in levels.take(visible).enumerate() {
                let height = (peak.abs() * wave.height() * 0.5).max(1.);
                let top = wave.center().y - if peak > 0. { height } else { 0. };
                p.rect_filled(
                    Rect::from_min_size(
                        pos2(wave.left() + i as f32 * step, top),
                        vec2(step, height),
                    ),
                    0.,
                    Color32::from_black_alpha(38),
                );
            }
        }
        if let Some(galley) = message {
            let rect = Rect::from_center_size(
                pos2(center.x, hint_y + 45. + galley.size().y * 0.5),
                galley.size() + vec2(24., 16.),
            );
            p.rect_filled(rect, 4., Color32::from_rgb(254, 243, 199));
            p.galley(
                rect.min + vec2(12., 8.),
                galley,
                Color32::from_rgb(146, 64, 14),
            );
        }
    }
}

fn match_source(ui: &mut Ui, center: egui::Pos2, label: &str) -> bool {
    let r = hit(ui, Rect::from_center_size(center, vec2(80., 24.)), "");
    let t = ui
        .ctx()
        .animate_bool_with_time(r.id, r.hovered() || r.has_focus(), 0.15);
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.),
        Color32::from_black_alpha((110. + 145. * t) as u8),
    );
    r.clicked()
}

#[derive(Default)]
pub(super) struct MatchPanel {
    results: Vec<crate::recognition::SongMatch>,
    logs: VecDeque<String>,
    error: String,
    no_result: bool,
}

impl MatchPanel {
    pub(super) fn begin(&mut self) {
        self.results.clear();
        self.error.clear();
        self.no_result = false;
    }

    pub(super) fn finish(
        &mut self,
        capture: &crate::recognition::Capture,
        result: Result<Vec<crate::recognition::SongMatch>>,
    ) {
        match result {
            Ok(items) if items.is_empty() => {
                capture.log("未识别到匹配的歌曲");
                self.no_result = true;
            }
            Ok(items) => {
                capture.log(format_args!("识别完成，共 {} 个结果", items.len()));
                self.results = items;
            }
            Err(e) => {
                capture.log(format_args!("识别失败：{e}"));
                self.error = e;
            }
        }
        capture.drain_logs(&mut self.logs);
    }
}

#[derive(Default)]
pub(super) struct SongDetail {
    // 重新打开同一首歌也是新会话，不能只靠曲目 id 区分异步响应。
    pub(super) session: Arc<()>,
    more: bool,
    requested: bool,
    loading: bool,
    credits: Vec<String>,
    related: Vec<Track>,
    cards: Vec<(usize, String, String)>,
    published: String,
    album_subtitle: String,
    cover: String,
    portraits: Vec<(u64, String)>,
    liking: HashSet<u64>,
}

fn date(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

fn comment_time(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let minutes = (chrono::Utc::now().timestamp_millis() as u64).saturating_sub(ms) / 60_000;
    match minutes {
        0 => "刚刚".into(),
        1..=59 => format!("{minutes} 分钟前"),
        60..=1439 => format!("{} 小时前", minutes / 60),
        1440..=43199 => format!("{} 天前", minutes / 1440),
        _ => date(ms),
    }
}

fn credits(lrc: &str) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for raw in lrc.lines() {
        let mut line = raw.trim();
        let rich;
        if line.starts_with('{') {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            rich = value["c"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|part| part["tx"].as_str())
                .collect::<String>();
            line = rich.trim();
        }
        while let Some((stamp, rest)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if !stamp.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                break;
            }
            line = rest.trim_start();
        }
        let Some((role, names)) = line.split_once([':', '：']) else {
            continue;
        };
        if !line.starts_with('[')
            && !line.starts_with('{')
            && (1..=12).contains(&role.chars().count())
            && !names.trim().is_empty()
            && line.chars().count() <= 60
            && !result.iter().any(|v| v == line)
        {
            result.push(line.to_owned());
            if result.len() == 12 {
                break;
            }
        }
    }
    result
}

const DETAIL_SUB: Color32 = Color32::from_gray(112);
const DETAIL_HINT: Color32 = Color32::from_gray(154);

fn detail_button(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 26.), sense);
    let hover = enabled && (r.hovered() || r.has_focus());
    let t = ui.ctx().animate_bool_with_time(r.id, hover, 0.18);
    let border = if enabled { (184. + 35. * t) as u8 } else { 41 };
    let fg = if enabled {
        Color32::from_gray((255. * t) as u8)
    } else {
        Color32::from_black_alpha(71)
    };
    ui.painter().rect(
        rect,
        0.,
        Color32::from_black_alpha((219. * t) as u8),
        Stroke::new(1_f32, Color32::from_black_alpha(border)),
        StrokeKind::Inside,
    );
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(10.5), fg);
    job.sections[0].format.extra_letter_spacing = 1.15;
    let label = ui.painter().layout_job(job);
    ui.painter()
        .galley(rect.center() - label.size() * 0.5, label, fg);
    enabled && r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn detail_title(ui: &mut Ui, title: &str, total: usize) {
    ui.add_space(18.);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 18.));
    let mut job =
        egui::text::LayoutJob::simple_singleline(title.into(), FontId::proportional(12.), INK);
    job.sections[0].format.extra_letter_spacing = 2.;
    let galley = ui.painter().layout_job(job);
    let pos = rect.min + vec2(4., 0.);
    if total > 0 {
        ui.painter().text(
            pos + vec2(galley.size().x + 4., 1.),
            Align2::LEFT_TOP,
            format!("({total})"),
            FontId::proportional(11.),
            DETAIL_SUB,
        );
    }
    ui.painter().galley(pos, galley, INK);
    ui.add_space(6.);
}

fn detail_row(ui: &mut Ui, height: f32, link: bool, title: &str) -> (Rect, bool) {
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), height));
    if !link {
        return (row, false);
    }
    let r = hit(ui, row.expand2(vec2(6., 4.)), title);
    let t = ui
        .ctx()
        .animate_bool_with_time(r.id, r.hovered() || r.has_focus(), 0.18);
    ui.painter()
        .rect_filled(r.rect, 0., Color32::from_black_alpha((8. * t) as u8));
    ui.painter().text(
        row.right_center(),
        Align2::RIGHT_CENTER,
        "›",
        FontId::proportional(16.),
        DETAIL_SUB,
    );
    (row, r.clicked())
}

fn detail_card() -> Frame {
    Frame::NONE
        .inner_margin(12)
        .fill(Color32::from_white_alpha(102))
        .stroke(Stroke::new(1_f32, Color32::from_black_alpha(15)))
}

impl App {
    pub(super) fn request_song_detail(&mut self) {
        let Some(track) = self.comments.track.as_ref() else {
            return;
        };
        if self.comments.detail.requested || track.local() {
            return;
        }
        self.comments.detail.requested = true;
        self.comments.detail.loading = true;
        self.comments.detail.cover = home::sized_image(&track.cover, "400y400");
        let id = track.id.clone();
        let session = self.comments.detail.session.clone();
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let epoch = self.account.epoch;
        let song = track.clone();
        self.task(
            async move {
                let (info, lyric) = tokio::join!(
                    api.call("/song/detail", json!({"ids":id}), &cookie),
                    api.call("/lyric", json!({"id":id}), &cookie),
                );
                let mut published = 0;
                let song = info
                    .as_ref()
                    .ok()
                    .and_then(|value| {
                        published = number(&value["songs"][0]["publishTime"]);
                        tracks(value).into_iter().find(|t| t.id == id)
                    })
                    .unwrap_or(song);
                let credits = lyric
                    .as_ref()
                    .map(|value| credits(text(value, &["/lrc/lyric"])))
                    .unwrap_or_default();
                let mut related = Vec::new();
                let mut album_artist = String::new();
                if let Some(album) = song.album_id {
                    if let Ok(data) = api.call("/album", json!({"id":album}), &cookie).await {
                        if published == 0 {
                            published = number(&data["album"]["publishTime"]);
                        }
                        album_artist = text(&data, &["/album/artist/name"]).to_owned();
                        related = tracks(&data);
                    }
                }
                // 卡片只展示八首，但点击后排入完整的专辑及补充歌曲。
                if let Some(artist) = song.artist_ids.first().filter(|&&artist| {
                    artist != 0 && related.iter().filter(|t| t.id != id).take(6).count() < 6
                }) {
                    if let Ok(data) = api
                        .call("/artist/top/song", json!({"id":artist}), &cookie)
                        .await
                    {
                        for item in tracks(&data) {
                            if !related.iter().any(|t| t.id == item.id) {
                                related.push(item);
                            }
                        }
                    }
                }
                let published = date(published);
                let subtitle = [album_artist.as_str(), &published]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                Ok((song, credits, related, published, subtitle))
            },
            move |app, result| {
                if app.account.epoch != epoch
                    || !Arc::ptr_eq(&app.comments.detail.session, &session)
                {
                    return;
                }
                let detail = &mut app.comments.detail;
                detail.loading = false;
                let Ok((song, credits, related, published, subtitle)) = result else {
                    return;
                };
                detail.credits = credits;
                detail.cards = related
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.id != song.id)
                    .take(8)
                    .map(|(i, item)| (i, home::sized_image(&item.cover, "200y200"), item.artist()))
                    .collect();
                detail.related = related;
                detail.published = published;
                detail.album_subtitle = subtitle;
                detail.cover = home::sized_image(&song.cover, "400y400");
                for artist in song
                    .artist_ids
                    .iter()
                    .copied()
                    .filter(|&id| id != 0)
                    .take(5)
                {
                    let session = session.clone();
                    app.call("/artists", json!({"id":artist}), move |app, result| {
                        if !Arc::ptr_eq(&app.comments.detail.session, &session) {
                            return;
                        }
                        if let Ok(data) = result {
                            let uri = text(&data, &["/artist/picUrl", "/artist/avatar"]);
                            if !uri.is_empty() {
                                app.comments
                                    .detail
                                    .portraits
                                    .push((artist, home::sized_image(uri, "120y120")));
                            }
                        }
                    });
                }
                app.comments.track = Some(song);
            },
        );
    }

    pub(super) fn comments_view(&mut self, ui: &mut Ui) {
        self.request_song_detail();
        let mv = self.comments.kind == 1;
        let label = if mv { "MV 详情" } else { "歌曲详情" };
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal(|ui| {
            if detail_button(ui, &format!("{}  {label}", icons::CARET_LEFT), 102., true) {
                self.go_back();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.comments.track.as_ref().is_some_and(Track::local)
                    && detail_button(ui, "刷新评论", 82., self.comments.can_reload())
                {
                    self.comments_page(0);
                }
            });
        });
        ui.add_space(10.);
        let key = egui::Id::new(("comment-scroll", &self.comments.id, mv));
        ScrollArea::vertical()
            .id_salt(key)
            .auto_shrink([false, false])
            .show(ui, |ui| self.detail_content(ui));
    }

    pub(super) fn detail_content(&mut self, ui: &mut Ui) {
        ui.set_width((ui.available_width() - 6.).max(1.));
        ui.spacing_mut().item_spacing.y = 0.;
        self.song_information(ui);
        if !self.comments.track.as_ref().is_some_and(Track::local) {
            detail_title(ui, "评论", self.comments.total);
            detail_card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.comment_compose(ui);
                self.comment_feed(ui);
            });
        }
        ui.add_space(18.);
    }

    fn song_information(&mut self, ui: &mut Ui) {
        let Some(song) = &self.comments.track else {
            ui.label(RichText::new(crate::nfc(&self.comments.title)).size(18.));
            return;
        };
        let detail = &self.comments.detail;
        let current = self
            .profile
            .queue
            .current()
            .is_some_and(|item| item.id == song.id);
        let album_link = song.local() || song.album_id.is_some();
        let cover_image = |ui: &Ui, rect| {
            if current && song.local() {
                self.current_art(ui, rect);
            } else {
                let url = if detail.cover.is_empty() {
                    &song.cover
                } else {
                    &detail.cover
                };
                art(ui, rect, url, "");
            }
        };
        let mut play = None;
        let mut open_album = false;
        let mut open_artist = None;
        detail_card()
            .inner_margin(14)
            .fill(Color32::from_white_alpha(107))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 14.;
                ui.horizontal_top(|ui| {
                    let (_, cover) = ui.allocate_space(vec2(104., 104.));
                    shadow(ui, cover, 0, 0.);
                    ui.painter().rect(
                        cover,
                        0.,
                        Color32::from_white_alpha(128),
                        Stroke::new(1_f32, Color32::from_black_alpha(15)),
                        StrokeKind::Inside,
                    );
                    cover_image(ui, cover.shrink(5.));
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        let mut job = label_job(&song.title, 18., INK, ui.available_width());
                        job.sections[0].format.line_height = Some(22.5);
                        job.wrap.max_rows = 2;
                        job.wrap.break_anywhere = true;
                        ui.label(job).on_hover_text(crate::nfc(&song.title));
                        ui.add_space(6.);
                        ui.add(
                            egui::Label::new(
                                RichText::new(crate::nfc(song.artist()))
                                    .size(11.)
                                    .color(DETAIL_SUB),
                            )
                            .truncate(),
                        );
                        ui.add_space(3.);
                        let album = if song.album.is_empty() {
                            "未知专辑"
                        } else {
                            &song.album
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(crate::nfc(album)).size(10.).color(DETAIL_SUB),
                            )
                            .truncate(),
                        );
                        ui.add_space(8.);
                        let duration = if song.duration_ms == 0 && current {
                            self.duration()
                        } else {
                            song.duration_ms
                        };
                        let mut meta = clock(duration.saturating_add(500));
                        if !detail.published.is_empty() {
                            meta.push_str(" · ");
                            meta.push_str(&detail.published);
                        }
                        ui.label(RichText::new(meta).size(10.).color(DETAIL_SUB));
                    });
                });
            });
        detail_title(ui, "专辑", 0);
        detail_card().show(ui, |ui| {
            let (row, clicked) = detail_row(ui, 48., album_link, &song.album);
            open_album = clicked;
            let cover = Rect::from_min_size(row.min, vec2(48., 48.));
            shadow(ui, cover, 0, 0.);
            cover_image(ui, cover);
            let mut name = Rect::from_min_max(row.min + vec2(60., 0.), row.max - vec2(20., 0.));
            if !detail.album_subtitle.is_empty() {
                name.max.y = row.center().y + 1.;
                label_line(
                    ui,
                    name.translate(vec2(0., 21.)),
                    &detail.album_subtitle,
                    10.,
                    DETAIL_SUB,
                );
            }
            label_line(
                ui,
                name,
                if song.album.is_empty() {
                    "暂无专辑信息"
                } else {
                    &song.album
                },
                13.,
                INK,
            );
        });
        if !song.artists.is_empty() {
            detail_title(ui, "歌手", 0);
            detail_card().show(ui, |ui| {
                for (i, name) in song.artists.iter().enumerate() {
                    if i != 0 {
                        ui.add_space(8.);
                    }
                    let id = song.artist_ids.get(i).copied().unwrap_or_default();
                    let (row, clicked) = detail_row(ui, 40., song.local() || id != 0, name);
                    if clicked {
                        open_artist = Some(i);
                    }
                    let uri = detail
                        .portraits
                        .iter()
                        .find(|(artist, _)| *artist == id)
                        .map_or("", |(_, uri)| uri.as_str());
                    avatar(ui, Rect::from_min_size(row.min, vec2(40., 40.)), uri, name);
                    label_line(
                        ui,
                        Rect::from_min_max(row.min + vec2(50., 0.), row.max - vec2(20., 0.)),
                        name,
                        13.,
                        INK,
                    );
                }
            });
        }
        detail_title(ui, "制作团队", 0);
        detail_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            if detail.credits.is_empty() {
                let label = if detail.loading {
                    "加载中…"
                } else {
                    "暂无制作信息"
                };
                ui.label(RichText::new(label).size(11.).color(DETAIL_SUB));
            }
            for line in &detail.credits {
                ui.label(RichText::new(crate::nfc(line)).size(11.).color(DETAIL_SUB));
            }
        });
        detail_title(ui, "相关推荐", 0);
        detail_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if detail.cards.is_empty() {
                let label = if detail.loading {
                    "加载中…"
                } else {
                    "暂无相关推荐"
                };
                ui.label(RichText::new(label).size(11.).color(DETAIL_SUB));
                return;
            }
            ScrollArea::horizontal()
                .id_salt(("related", &song.id))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    ui.horizontal(|ui| {
                        for (i, image, artist) in &detail.cards {
                            let item = &detail.related[*i];
                            let (row, r) = ui.allocate_exact_size(vec2(100., 144.), Sense::click());
                            let rise = ui.ctx().animate_bool_with_time(
                                r.id,
                                r.hovered() || r.has_focus(),
                                0.18,
                            );
                            let cover = Rect::from_min_size(
                                row.min + vec2(0., 2. - 2. * rise),
                                vec2(100., 100.),
                            );
                            if ui.is_rect_visible(row) {
                                shadow(ui, cover, 0, 0.);
                                art(ui, cover, image, "");
                                let name = Rect::from_min_size(
                                    cover.left_bottom() + vec2(0., 5.),
                                    vec2(100., 16.),
                                );
                                label_line(ui, name, &item.title, 11., INK);
                                label_line(
                                    ui,
                                    name.translate(vec2(0., 16.)),
                                    artist,
                                    9.,
                                    DETAIL_SUB,
                                );
                            }
                            if r.on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(crate::nfc(&item.title))
                                .clicked()
                            {
                                play = Some(*i);
                            }
                        }
                    });
                });
        });
        if let Some(index) = play {
            self.replace(detail.related.clone(), index);
        } else if let Some(index) = open_artist {
            self.artist_from_track(&song.clone(), index);
        } else if open_album {
            self.open_album(&song.clone());
        }
    }

    fn comment_compose(&mut self, ui: &mut Ui) {
        let id = ui.make_persistent_id(("comment-editor", self.comments.kind, &self.comments.id));
        let focused = ui.memory(|m| m.has_focus(id));
        let shortcut = focused
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
            });
        let edit = ui.add(
            TextEdit::multiline(&mut self.comments.text)
                .id(id)
                .desired_rows(2)
                .char_limit(140)
                .desired_width(f32::INFINITY)
                .hint_text(RichText::new("说点什么…").color(DETAIL_HINT))
                .frame(false)
                .margin(egui::Margin::symmetric(2, 6))
                .font(FontId::proportional(12.5)),
        );
        if edit.changed() {
            // HTML maxlength 按 UTF-16 单元计数；不能从代理对中间截断。
            let mut units = 0;
            for (index, ch) in self.comments.text.char_indices() {
                units += ch.len_utf16();
                if units > 140 {
                    self.comments.text.truncate(index);
                    break;
                }
            }
        }
        let t = ui
            .ctx()
            .animate_bool_with_time(id.with("focus"), edit.has_focus(), 0.2);
        ui.painter().hline(
            edit.rect.x_range(),
            edit.rect.bottom(),
            Stroke::new(1_f32, Color32::from_black_alpha((46. + 112. * t) as u8)),
        );
        ui.add_space(8.);
        let ready = self.comments.can_reload() && !self.comments.text.trim().is_empty();
        let send = ui
            .horizontal(|ui| {
                let command = if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Ctrl"
                };
                ui.label(
                    RichText::new(format!("{command} + Enter 发送"))
                        .size(10.)
                        .color(DETAIL_HINT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if self.comments.sending {
                        "发送中…"
                    } else {
                        "发布"
                    };
                    let clicked = detail_button(
                        ui,
                        label,
                        if self.comments.sending { 86. } else { 58. },
                        ready,
                    );
                    if edit.has_focus() && !self.comments.text.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "{}/140",
                                self.comments.text.encode_utf16().count()
                            ))
                            .size(10.)
                            .color(DETAIL_HINT),
                        );
                    }
                    clicked
                })
                .inner
            })
            .inner;
        ui.add_space(12.);
        if !ready || !(send || shortcut) {
            return;
        }
        if self.account.uid == 0 {
            self.notify("请先登录后再评论");
            return;
        }
        self.comments.sending = true;
        let session = self.comments.detail.session.clone();
        let content = self.comments.text.trim().to_owned();
        self.call(
            "/comment",
            json!({"t":1, "type":self.comments.kind, "id":self.comments.id, "content":content}),
            move |app, result| {
                if !Arc::ptr_eq(&session, &app.comments.detail.session) {
                    return;
                }
                app.comments.sending = false;
                match result {
                    Ok(_) => {
                        if app.comments.text.trim() == content {
                            app.comments.text.clear();
                        }
                        app.notify("评论已发布");
                        app.comments_page(0);
                    }
                    Err(e) => app.notify(e),
                }
            },
        );
    }

    pub(super) fn comment_feed(&mut self, ui: &mut Ui) {
        let comments = &self.comments;
        let mv = comments.kind == 1;
        ui.spacing_mut().item_spacing.y = 0.;
        if comments.hot.is_empty() && comments.rows.is_empty() && comments.error.is_empty() {
            if mv {
                ui.add_space(10.);
            }
            let hint = if comments.pending {
                "加载中…"
            } else {
                "暂无评论"
            };
            ui.label(
                RichText::new(hint)
                    .size(if mv { 10.5 } else { 11. })
                    .color(DETAIL_SUB),
            );
            return;
        }
        let mut like = None;
        for (title, rows) in [("精彩评论", &comments.hot), ("最新评论", &comments.rows)] {
            if rows.is_empty() {
                continue;
            }
            ui.add_space(if mv { 8. } else { 14. });
            let mut job = egui::text::LayoutJob::simple_singleline(
                title.into(),
                FontId::proportional(if mv { 10. } else { 11. }),
                DETAIL_SUB,
            );
            job.sections[0].format.extra_letter_spacing = if mv { 1. } else { 1.32 };
            ui.label(job);
            ui.add_space(if mv { 4. } else { 8. });
            for (index, row) in rows.iter().enumerate() {
                if index > 0 {
                    let (_, rule) = ui.allocate_space(vec2(ui.available_width(), 1.));
                    ui.painter().hline(
                        rule.x_range(),
                        rule.top(),
                        Stroke::new(1_f32, Color32::from_black_alpha(13)),
                    );
                }
                let cid = number(&row["commentId"]);
                let enabled = cid != 0
                    && !comments.pending
                    && !comments.sending
                    && !comments.detail.liking.contains(&cid);
                if comment_row(ui, row, enabled, mv) {
                    like = Some((cid, row["liked"] != true));
                }
            }
        }
        let failed = !comments.error.is_empty();
        if failed {
            ui.label(RichText::new(&comments.error).size(11.).color(ERROR));
        }
        if failed || comments.detail.more {
            ui.add_space(if mv { 8. } else { 12. });
            let label = if failed {
                "重试"
            } else if comments.pending {
                "加载中…"
            } else {
                "加载更多评论"
            };
            if ui
                .vertical_centered(|ui| detail_button(ui, label, 104., comments.can_reload()))
                .inner
            {
                let offset = if failed {
                    comments.offset
                } else {
                    comments.rows.len()
                };
                self.comments_page(offset);
                return;
            }
        }
        if let Some((cid, liked)) = like {
            if self.account.uid == 0 {
                self.notify("请先登录后再点赞");
                return;
            }
            let session = self.comments.detail.session.clone();
            self.comments.detail.liking.insert(cid);
            self.call(
                "/comment/like",
                json!({"id":self.comments.id, "cid":cid, "type":self.comments.kind, "t":u8::from(liked)}),
                move |app, result| {
                    if !Arc::ptr_eq(&session, &app.comments.detail.session) { return; }
                    app.comments.detail.liking.remove(&cid);
                    match result {
                        Ok(_) => {
                            // 同一条评论可能同时出现在精彩和最新列表。
                            for row in app.comments.hot.iter_mut().chain(&mut app.comments.rows) {
                                if number(&row["commentId"]) == cid && row["liked"] != liked {
                                    let count = number(&row["likedCount"]);
                                    row["liked"] = Value::Bool(liked);
                                    row["likedCount"] = Value::from(if liked {
                                        count.saturating_add(1)
                                    } else {
                                        count.saturating_sub(1)
                                    });
                                }
                            }
                        }
                        Err(e) => app.notify(e),
                    }
                },
            );
        }
    }
}

// 与 commentText.js 的名称表一致；先匹配整名，系列表情再回退到基础名称。
fn comment_icon(name: &str) -> Option<&'static str> {
    Some(match name {
        "大笑" | "憨笑" | "笑了" | "蛋仔大笑" | "哈哈" => "\u{1f604}",
        "可爱" | "亲" => "\u{1f60a}",
        "亲亲" | "亲吻" | "飞吻" | "爱你" => "\u{1f618}",
        "流泪" | "大哭" | "哭泣" | "哭" | "哭哭" | "爆哭" | "泪奔" | "蛋仔大哭" | "好听哭了"
        | "喜极而泣" | "哭唧唧" => "\u{1f62d}",
        "呆" => "\u{1f610}",
        "哀伤" => "\u{1f622}",
        "呲牙" | "嘿嘿" => "\u{1f601}",
        "吐舌" => "\u{1f61d}",
        "撇嘴" | "嫌弃" => "\u{1f612}",
        "怒" | "发怒" => "\u{1f621}",
        "奸笑" | "嘿" | "邪魅一笑" | "蛋仔坏笑" => "\u{1f60f}",
        "汗" | "尴尬" | "心虚" => "\u{1f605}",
        "痛苦" => "\u{1f623}",
        "惶恐" | "惊恐" => "\u{1f631}",
        "生病" => "\u{1f912}",
        "口罩" | "流感" => "\u{1f637}",
        "晕" | "蛋仔晕" => "\u{1f635}",
        "开心" => "\u{1f600}",
        "鬼脸" => "\u{1f608}",
        "皱眉" | "愤怒" | "蛋仔生气" => "\u{1f620}",
        "爱心" | "心" | "红心" => "\u{2764}\u{fe0f}",
        "心碎" | "伤心" => "\u{1f494}",
        "钟情" | "爱你3000" => "\u{1f497}",
        "星星" => "\u{2b50}",
        "生气" => "\u{1f4a2}",
        "便便" => "\u{1f4a9}",
        "强" | "加油" | "加油呀" => "\u{1f4aa}",
        "弱" => "\u{1f4a4}",
        "拜" | "谢谢" | "拜托" => "\u{1f64f}",
        "牵手" | "约定" => "\u{1f91d}",
        "跳舞" => "\u{1f483}",
        "禁止" => "\u{1f6ab}",
        "这边" => "\u{1f449}",
        "爱意" | "色" | "西西心动" | "喜欢" | "蛋仔喜欢" | "心动" | "花痴" | "色色" => {
            "\u{1f60d}"
        }
        "示爱" => "\u{1f48f}",
        "嘴唇" => "\u{1f48b}",
        "狗" | "手动狗头" => "\u{1f436}",
        "猫" => "\u{1f638}",
        "猪" | "猪头" => "\u{1f437}",
        "兔子" => "\u{1f430}",
        "小鸡" => "\u{1f414}",
        "公鸡" => "\u{1f413}",
        "幽灵" => "\u{1f47b}",
        "圣诞" => "\u{1f385}",
        "外星" => "\u{1f47d}",
        "钻石" | "珍宝" => "\u{1f48e}",
        "礼物" => "\u{1f381}",
        "男孩" => "\u{1f466}",
        "女孩" => "\u{1f467}",
        "蛋糕" => "\u{1f370}",
        "18" => "\u{1f51e}",
        "圈" => "\u{1f535}",
        "叉" => "\u{274c}",
        "微笑" | "呵呵" => "\u{1f642}",
        "害羞" | "傻眼" | "脸红" => "\u{1f633}",
        "酷" | "得意" | "耍酷" => "\u{1f60e}",
        "白眼" | "蛋仔白眼" => "\u{1f644}",
        "鼓掌" | "很棒" => "\u{1f44f}",
        "拥抱" => "\u{1f917}",
        "玫瑰" => "\u{1f339}",
        "咖啡" => "\u{2615}",
        "月亮" => "\u{1f319}",
        "太阳" => "\u{2600}\u{fe0f}",
        "话筒" | "语音" => "\u{1f3a4}",
        "音符" => "\u{1f3b5}",
        "炸弹" => "\u{1f4a3}",
        "菜刀" => "\u{1f52a}",
        "啤酒" => "\u{1f37a}",
        "干杯" => "\u{1f942}",
        "红包" | "蛋仔送福" | "开门红" | "恭喜发财" => "\u{1f9e7}",
        "火" => "\u{1f525}",
        "100分" | "绝" => "\u{1f4af}",
        "OK" | "好的" => "\u{1f44c}",
        "什么" | "疑问" | "问号" | "黑人问号" | "提问" => "\u{2753}",
        "无奈" | "绝望" | "难顶" => "\u{1f629}",
        "惊慌" | "害怕" | "震惊" => "\u{1f628}",
        "调皮" | "做鬼脸" => "\u{1f61c}",
        "呕吐" => "\u{1f92e}",
        "睡" => "\u{1f634}",
        "困" | "蛋仔疲惫" => "\u{1f62a}",
        "馋" | "想吃" => "\u{1f924}",
        "馋嘴" | "好吃" => "\u{1f60b}",
        "送花" => "\u{1f490}",
        "彩虹" => "\u{1f308}",
        "闪电" => "\u{26a1}",
        "雪" => "\u{2744}\u{fe0f}",
        "雨" => "\u{1f327}\u{fe0f}",
        "风" => "\u{1f32c}\u{fe0f}",
        "企鹅" => "\u{1f427}",
        "破涕为笑" | "笑哭" | "爆笑" | "笑哭了" => "\u{1f602}",
        "捂脸" => "\u{1f926}",
        "失望" | "沮丧" => "\u{1f61e}",
        "委屈" | "乞求" | "想你" | "可怜" | "求饶" => "\u{1f97a}",
        "哼" => "\u{1f624}",
        "认真" => "\u{1f9d0}",
        "赞" | "认可" | "YYDS" => "\u{1f44d}",
        "踩" => "\u{1f44e}",
        "你好" | "好久不见" | "招手" => "\u{1f44b}",
        "握拳" => "\u{270a}",
        "心心" | "双心" => "\u{1f495}",
        "骷髅" => "\u{1f480}",
        "庆祝" => "\u{1f389}",
        "烟花" => "\u{1f386}",
        "泪目" => "\u{1f972}",
        "崩溃" => "\u{1f62b}",
        "无语" => "\u{1f611}",
        "装可爱" => "\u{1f970}",
        "VIP" => "\u{1f451}",
        "欣赏音乐" | "EMO听歌" => "\u{1f3a7}",
        "感动" => "\u{1f979}",
        "许愿" => "\u{1f320}",
        "难过" => "\u{1f614}",
        "抱抱你" | "抱抱" | "贴贴" => "\u{1fac2}",
        "超好听" => "\u{1f3b6}",
        "期待" | "星星眼" => "\u{1f929}",
        "举手" => "\u{1f64b}",
        "偷笑" => "\u{1f92d}",
        "唉" | "蛋仔叹气" | "叹气" => "\u{1f62e}\u{200d}\u{1f4a8}",
        "搞怪" => "\u{1f92a}",
        "超绝" | "闪烁" => "\u{2728}",
        "偷窥" | "注视" => "\u{1f440}",
        "逢考必过" | "好运来" => "\u{1f340}",
        "紫心" => "\u{1f49c}",
        "蓝心" => "\u{1f499}",
        "橙心" => "\u{1f9e1}",
        "黄心" => "\u{1f49b}",
        "绿心" => "\u{1f49a}",
        "蹲蹲" => "\u{1f9ce}",
        "生日" => "\u{1f382}",
        "加一" => "\u{2795}",
        "头秃" => "\u{1f9d1}\u{200d}\u{1f9b2}",
        "单曲循环" => "\u{1f501}",
        "云比心" | "比心" | "笔芯" => "\u{1faf0}",
        "菜狗" => "\u{1f96c}",
        "柠檬" => "\u{1f34b}",
        "西西机智" => "\u{1f9e0}",
        "蛋仔吃瓜" | "吃瓜" => "\u{1f349}",
        "蛋仔打脸" => "\u{1f915}",
        "蛋仔裂开" => "\u{1f4a5}",
        "蛋仔吹口哨" => "\u{1f617}",
        "越来越好" => "\u{1f4c8}",
        "一路顺风" => "\u{1f6eb}",
        "好日子" => "\u{1f31e}",
        "但愿人长久" => "\u{1f315}",
        "情书" => "\u{1f48c}",
        "有点甜" => "\u{1f36c}",
        "在一起" => "\u{1f49e}",
        "打Call" | "打call" => "\u{1f64c}",
        "比耶" | "耶" => "\u{270c}\u{fe0f}",
        "摸鱼" => "\u{1f41f}",
        "躺平" => "\u{1f6cc}",
        "摸头" => "\u{1faf3}",
        "冲" => "\u{1f3c3}",
        _ => return None,
    })
}

// 只在接口返回时转换一次，保留未知名称、换行和不完整的方括号。
fn format_comment(content: &mut String) {
    let mut output = String::new();
    let mut start = None;
    let mut copied = 0;
    for (i, ch) in content.match_indices(['[', ']', '\n']) {
        match ch {
            "[" => start = Some(i),
            "]" => {
                let Some(open) = start.take() else { continue };
                let name = &content[open + 1..i];
                if !(1..=8).contains(&name.encode_utf16().count()) {
                    continue;
                }
                let icon = comment_icon(name).or_else(|| {
                    ["多多", "蛋仔", "西西", "云"]
                        .iter()
                        .find_map(|prefix| comment_icon(name.strip_prefix(*prefix)?))
                });
                if let Some(icon) = icon {
                    output.push_str(&content[copied..open]);
                    output.push_str(icon);
                    copied = i + 1;
                }
            }
            _ => start = None,
        }
    }
    if copied != 0 {
        output.push_str(&content[copied..]);
        *content = output;
    }
}

impl Comments {
    pub(super) fn can_reload(&self) -> bool {
        !self.pending && !self.sending && self.detail.liking.is_empty()
    }

    pub(super) fn apply_page(&mut self, mut data: Value) {
        let take_rows = |data: &mut Value| {
            let Value::Array(mut rows) = data.take() else {
                return Vec::new();
            };
            for row in &mut rows {
                if let Some(Value::String(url)) = row.pointer_mut("/user/avatarUrl") {
                    *url = home::sized_image(url, "80y80");
                }
                for path in ["/content", "/beReplied/0/content"] {
                    if let Some(Value::String(content)) = row.pointer_mut(path) {
                        format_comment(content);
                    }
                }
            }
            rows
        };
        let rows = take_rows(&mut data["comments"]);
        let received = rows.len();
        self.total = number(&data["total"]) as usize;
        if self.offset == 0 {
            self.hot = take_rows(&mut data["hotComments"]);
            self.rows = rows;
        } else {
            self.rows.extend(rows);
        }
        self.detail.more = received != 0
            && data["more"]
                .as_bool()
                .unwrap_or(self.rows.len() < self.total);
    }
}

fn comment_row(ui: &mut Ui, row: &Value, enabled: bool, mv: bool) -> bool {
    let user = text(row, &["/user/nickname"]);
    let name = if user.is_empty() {
        "匿名用户"
    } else {
        user
    };
    let (size, gap, pad, body_size, foot_size) = if mv {
        (26., 8., 7., 11.5, 9.5)
    } else {
        (30., 10., 8., 12.5, 10.)
    };
    ui.add_space(pad);
    ui.spacing_mut().item_spacing.x = gap;
    let clicked = ui
        .horizontal_top(|ui| {
            let (_, photo) = ui.allocate_space(vec2(size, size));
            avatar(
                ui,
                photo,
                text(row, &["/user/avatarUrl"]),
                if user.is_empty() { "?" } else { user },
            );
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(name)
                            .size(if mv { 10.5 } else { 11. })
                            .color(Color32::from_black_alpha(140)),
                    )
                    .truncate(),
                );
                ui.add_space(if mv { 2. } else { 3. });
                let mut body = egui::text::LayoutJob::simple(
                    text(row, &["/content"]).into(),
                    FontId::proportional(body_size),
                    INK,
                    ui.available_width(),
                );
                body.sections[0].format.line_height = Some(body_size * if mv { 1.5 } else { 1.55 });
                ui.add(egui::Label::new(body).wrap());
                if let Some(reply) = row.pointer("/beReplied/0").filter(|_| !mv) {
                    ui.add_space(6.);
                    Frame::NONE
                        .fill(Color32::from_black_alpha(10))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let user = text(reply, &["/user/nickname"]);
                            let quote = reply["content"].as_str().unwrap_or("该评论已删除");
                            let text = if user.is_empty() {
                                quote.to_owned()
                            } else {
                                format!("@{user}  {quote}")
                            };
                            ui.add(
                                egui::Label::new(RichText::new(text).size(11.).color(DETAIL_SUB))
                                    .wrap(),
                            );
                        });
                }
                ui.add_space(if mv { 4. } else { 6. });
                let (foot_id, foot) = ui.allocate_space(vec2(ui.available_width(), 15.));
                if !ui.is_rect_visible(foot) {
                    return false;
                }
                ui.painter().text(
                    foot.left_center(),
                    Align2::LEFT_CENTER,
                    comment_time(number(&row["time"])),
                    FontId::proportional(foot_size),
                    DETAIL_HINT,
                );
                let like = Rect::from_min_max(foot.right_top() - vec2(62., 0.), foot.max);
                let r = ui.interact(
                    like,
                    foot_id,
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let liked = row["liked"] == true;
                let t = ui.ctx().animate_bool_with_time(
                    r.id,
                    enabled && (r.hovered() || r.has_focus()),
                    0.2,
                );
                let color = if liked {
                    Color32::from_rgb(224, 75, 75)
                } else {
                    Color32::from_gray((154. - 62. * t) as u8)
                };
                let count = ui.painter().text(
                    foot.right_center(),
                    Align2::RIGHT_CENTER,
                    number(&row["likedCount"]),
                    FontId::proportional(foot_size),
                    color,
                );
                let icon = if liked { "\u{2665}" } else { icons::HEART };
                ui.painter().text(
                    count.left_center() - vec2(if mv { 3. } else { 4. }, 0.),
                    Align2::RIGHT_CENTER,
                    icon,
                    FontId::proportional(if mv { 11. } else { 12. }),
                    color,
                );
                enabled
                    && r.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if liked { "取消赞" } else { "赞" })
                        .clicked()
            })
            .inner
        })
        .inner;
    ui.add_space(pad);
    clicked
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    #[test]
    fn appending_preserves_hot_comments_and_obeys_more_instead_of_total() {
        let mut comments = Comments::default();
        comments.apply_page(json!({
            "hotComments": [{"commentId":7,"content":"[多多大笑]"}],
            "comments": [{"commentId":4,"content":"[未知][蛋仔生气]"}],
            "total":20, "more":true
        }));
        comments.offset = comments.rows.len();
        comments.apply_page(json!({
            "comments":[{"commentId":2,"beReplied":[{"content":"[云比心]"}]}],
            "total":20, "more":false
        }));
        assert_eq!(comments.hot[0]["content"], "\u{1f604}");
        assert_eq!(comments.rows[0]["content"], "[未知]\u{1f620}");
        assert_eq!(comments.rows[1]["beReplied"][0]["content"], "\u{1faf0}");
        assert!(!comments.detail.more);
        comments.offset = 0;
        comments.apply_page(json!({"comments":[{"commentId":9}],"total":1,"more":false}));
        assert!(comments.hot.is_empty());
        assert_eq!(comments.rows, [json!({"commentId":9})]);
    }

    #[test]
    fn credits_normalize_rich_and_plain_lines_before_deduplicating() {
        let mixed = r#"{"t":0,"c":[{"tx":"作词："},{"tx":"甲"}]}
[00:00.100]作词：甲
[00:02.13][00:03.27]作曲: 乙
{错误格式}
[00:03.400]普通歌词"#;
        assert_eq!(credits(mixed), ["作词：甲", "作曲: 乙"]);
    }
}
