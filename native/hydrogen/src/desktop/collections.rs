use super::*;
use crate::{discovery::cards, number, text, tracks};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::collections::HashMap;
use theme::*;

const TITLE: Color32 = Color32::from_gray(26);
const EASE_OUT: [f32; 4] = [0., 0., 0.58, 1.];
const DATE: &str = "%Y-%m-%d %H:%M:%S";

#[derive(Default)]
struct Ranking {
    songs: Vec<Track>,
    seq: u64,
    loading: bool,
    error: String,
}

#[derive(Default)]
pub(super) struct Charts {
    boards: Vec<Card>,
    selected: usize,
    board: Ranking,
    record: bool,
    all_time: bool,
    history: Ranking,
    plays: HashMap<u64, u64>,
    tab_changed: Option<f64>,
    board_changed: Option<f64>,
    previous: Option<Ranking>,
}

// 与 TopList.vue 的 out-in 一致：旧列表先退场，再把当前位置留给加载提示或新列表。
fn slide(ui: &mut Ui, area: Rect, since: Option<f64>, id: &'static str) -> (Ui, bool) {
    let t = since.map_or(2., |start| ui.input(|i| ((i.time - start) / 0.22) as f32));
    let leaving = t < 1.;
    let opacity = if leaving {
        1. - motion::css(t)
    } else {
        motion::css(t - 1.)
    };
    let dx = if leaving { -26. } else { 26. } * (1. - opacity);
    let mut part = region(ui, area.translate(vec2(dx, 0.)), id);
    if opacity < 1. {
        if leaving {
            part.disable();
            part.set_opacity(opacity);
        } else {
            part.multiply_opacity(opacity);
        }
        ui.ctx().request_repaint();
    }
    (part, leaving)
}

fn chart_tab(ui: &mut Ui, rect: Rect, title: &str, size: f32, active: bool) -> bool {
    let response = hit(ui, rect, "");
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, active || response.hovered(), 0.2);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(size),
        TITLE.gamma_multiply(0.4 + 0.6 * t),
    );
    response.clicked() && !active
}

fn ranking_paper(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    p.rect_filled(rect, 0., Color32::from_white_alpha(140));
    let grid = Stroke::new(1_f32, Color32::from_black_alpha(6));
    for n in 1..=(rect.width() / 47.) as i32 {
        p.vline(rect.left() + n as f32 * 47., rect.y_range(), grid);
    }
    for n in 1..=(rect.height() / 47.) as i32 {
        p.hline(rect.x_range(), rect.bottom() - n as f32 * 47., grid);
    }
    // 椭圆渐变的原点在纸张顶边的 18% 处。
    let center = rect.min + vec2(rect.width() * 0.18, 0.);
    let mut shade = egui::Mesh::default();
    shade.colored_vertex(center, Color32::from_black_alpha(6));
    for i in 0..=24 {
        let a = i as f32 * std::f32::consts::PI / 24.;
        shade.colored_vertex(
            center
                + vec2(
                    a.cos() * rect.width() * 0.64,
                    a.sin() * rect.height() * 0.78,
                ),
            Color32::TRANSPARENT,
        );
        if i != 0 {
            shade.add_triangle(0, i, i + 1);
        }
    }
    p.with_clip_rect(rect.intersect(ui.clip_rect())).add(shade);
    p.rect_stroke(
        rect,
        0.,
        Stroke::new(1_f32, Color32::from_black_alpha(140)),
        StrokeKind::Inside,
    );
}

impl App {
    pub(super) fn load_charts(&mut self) {
        if self.charts.board.loading || !self.charts.boards.is_empty() {
            return;
        }
        self.charts.board.error.clear();
        self.charts.board.loading = true;
        self.call("/toplist", json!({}), |app, result| {
            app.charts.board.loading = false;
            match result {
                Ok(data) => {
                    let boards = &mut app.charts.boards;
                    *boards = cards(&data, Kind::Playlist);
                    boards.truncate(12);
                    if boards.is_empty() {
                        app.charts.board.error = "暂无榜单".into();
                    } else {
                        app.open_chart(0);
                    }
                }
                Err(error) => {
                    app.charts.board.error = error;
                    app.notify("榜单获取失败");
                }
            }
        });
    }

    fn open_chart(&mut self, index: usize) {
        let state = &mut self.charts;
        let Some(card) = state.boards.get(index) else {
            self.load_charts();
            return;
        };
        let id = card.id;
        let seq = state.board.seq + 1;
        state.selected = index;
        let old = std::mem::replace(
            &mut state.board,
            Ranking {
                seq,
                loading: true,
                ..Default::default()
            },
        );
        if !old.songs.is_empty() {
            state.previous = Some(old);
            state.board_changed = Some(self.ctx.input(|i| i.time));
        }
        self.call(
            "/playlist/track/all",
            json!({"id":id,"limit":100}),
            move |app, result| {
                let state = &mut app.charts;
                if state.board.seq != seq {
                    return;
                }
                state.board.loading = false;
                // 网络较慢时让已显示的“加载中”也先离开，不让歌曲列表直接跳入。
                let now = app.ctx.input(|i| i.time);
                if state.board_changed.is_none_or(|at| now - at >= 0.22) {
                    state.previous = Some(Ranking {
                        loading: true,
                        ..Default::default()
                    });
                    state.board_changed = Some(now);
                }
                match result {
                    Ok(data) => state.board.songs = tracks(&data),
                    Err(error) => {
                        state.board.error = error;
                        app.notify("榜单歌曲获取失败");
                    }
                }
            },
        );
    }

    fn load_record(&mut self) {
        let state = &mut self.charts;
        let seq = state.history.seq + 1;
        let all = state.all_time;
        state.history = Ranking {
            seq,
            loading: self.account.uid != 0,
            ..Default::default()
        };
        state.plays.clear();
        if self.account.uid == 0 {
            return;
        }
        self.call(
            "/user/record",
            json!({"uid": self.account.uid, "type": u8::from(!all)}),
            move |app, result| {
                let state = &mut app.charts;
                if state.history.seq != seq {
                    return;
                }
                state.history.loading = false;
                match result {
                    Ok(data) => {
                        let rows = &data[if all { "allData" } else { "weekData" }];
                        state.history.songs = tracks(rows);
                        for row in rows.as_array().into_iter().flatten() {
                            state
                                .plays
                                .insert(number(&row["song"]["id"]), number(&row["playCount"]));
                        }
                    }
                    Err(error) => state.history.error = error,
                }
            },
        );
    }

    pub(super) fn charts_view(&mut self, ui: &mut Ui) {
        // 登录恢复时会重置账号相关视图，即使用户已经停留在排行页。
        if self.charts.boards.is_empty()
            && !self.charts.board.loading
            && self.charts.board.error.is_empty()
        {
            self.load_charts();
        }
        let rect = ui.max_rect();
        let vh = ui.ctx().content_rect().height() / 100.;
        let vw = ui.ctx().content_rect().width() / 100.;
        ranking_paper(ui, rect);
        let inside = rect.shrink(1.).shrink2(vec2(3.5 * vw, 3. * vh));
        let head = Rect::from_min_size(inside.min, vec2(inside.width(), 2.6 * vh));
        motion::cascade(ui, 0, |ui| {
            let mut x = head.left();
            for ch in ["T", "O", "P", "/", "排", "行"] {
                let divider = ch == "/";
                if divider {
                    x += 0.6 * vh;
                }
                x = ui
                    .painter()
                    .text(
                        pos2(x, head.center().y),
                        Align2::LEFT_CENTER,
                        ch,
                        FontId::proportional(1.8 * vh),
                        if divider {
                            Color32::from_black_alpha(89)
                        } else {
                            TITLE
                        },
                    )
                    .right()
                    + 0.35 * vh;
                if divider {
                    x += 0.6 * vh;
                }
            }
            let mut right = head.right();
            for (record, name, width) in [(true, "听歌排行", 6.8), (false, "排行榜", 5.1)] {
                let area = Rect::from_min_max(
                    pos2(right - width * vh, head.top()),
                    pos2(right, head.bottom()),
                );
                right = area.left() - 1.8 * vh;
                if chart_tab(ui, area, name, 1.7 * vh, self.charts.record == record) {
                    self.charts.record = record;
                    self.charts.tab_changed = Some(ui.input(|i| i.time));
                    if record {
                        self.load_record();
                    }
                }
            }
            x += 2. * vw;
            while x < right + 1.8 * vh - 2. * vw {
                ui.painter().circle_filled(
                    pos2(x, head.center().y),
                    1.,
                    Color32::from_black_alpha(64),
                );
                x += 4.;
            }
        });
        motion::cascade(ui, 1, |ui| {
            let body = Rect::from_min_max(head.left_bottom(), inside.max).expand2(vec2(5., 0.));
            let (mut body_ui, leaving) = slide(ui, body, self.charts.tab_changed, "chart-body");
            let content = body_ui.max_rect().shrink2(vec2(5., 0.));
            let record = self.charts.record != leaving;
            let mut at = content.min + vec2(0., 2.5 * vh);
            if record {
                for (all, name) in [(false, "最近一周"), (true, "所有时间")] {
                    let area = Rect::from_min_size(at, vec2(6. * vh, 2.2 * vh));
                    if chart_tab(
                        &mut body_ui,
                        area,
                        name,
                        1.5 * vh,
                        self.charts.all_time == all,
                    ) {
                        self.charts.all_time = all;
                        self.load_record();
                    }
                    at.x += 7.8 * vh;
                }
                at = pos2(content.left(), at.y + 3.6 * vh);
                if self.account.uid == 0 {
                    let area = Rect::from_center_size(
                        pos2(content.center().x, at.y + 5.2 * vh),
                        vec2(18. * vh, 3. * vh),
                    );
                    if chart_tab(&mut body_ui, area, "登录后可查看听歌排行", 1.6 * vh, false)
                    {
                        self.go(Page::Account);
                    }
                    return;
                }
            } else {
                at.y = self.chart_strip(&mut body_ui, content, at.y, vh, vw);
            }
            let area = Rect::from_min_max(at, content.max);
            if !area.is_positive() {
                return;
            }
            let (mut list, old) = slide(
                &mut body_ui,
                area,
                if record {
                    None
                } else {
                    self.charts.board_changed
                },
                "chart-list",
            );
            if !old && !record {
                self.charts.previous = None;
            }
            let rank = if record {
                &self.charts.history
            } else if old {
                self.charts.previous.as_ref().unwrap_or(&self.charts.board)
            } else {
                &self.charts.board
            };
            let area = list.max_rect();
            if !rank.error.is_empty() {
                label_at(
                    &list,
                    area.translate(vec2(0., -1.5 * vh)),
                    &rank.error,
                    vh * 1.5,
                    ERROR,
                    Align2::CENTER_CENTER,
                );
                let retry = Rect::from_center_size(
                    area.center() + vec2(0., 2. * vh),
                    vec2(8. * vh, 3. * vh),
                );
                if chart_tab(&mut list, retry, "重试", vh * 1.5, false) {
                    if record {
                        self.load_record();
                    } else {
                        self.open_chart(self.charts.selected);
                    }
                }
            } else if rank.loading {
                label_at(
                    &list,
                    area,
                    "加载中...",
                    vh * 1.5,
                    TITLE.gamma_multiply(0.4),
                    Align2::CENTER_CENTER,
                );
            } else if rank.songs.is_empty() {
                if record {
                    list.painter().text(
                        area.center_top() + vec2(0., 4. * vh),
                        Align2::CENTER_TOP,
                        "暂无听歌记录",
                        FontId::proportional(vh * 1.6),
                        TITLE.gamma_multiply(0.4),
                    );
                }
            } else if let Some(i) =
                chart_songs(&mut list, rank, record.then_some(&self.charts.plays), vh)
            {
                self.replace(rank.songs.clone(), i);
            }
        });
    }

    fn chart_strip(&mut self, ui: &mut Ui, content: Rect, y: f32, vh: f32, vw: f32) -> f32 {
        let gap = 1.4 * vw;
        let side = 10.5 * vh;
        let width = ((content.width() + gap) / (side + gap)).floor().max(1.) as usize;
        let height = side + 4.7 * vh;
        let mut next = None;
        let mut bottom = y;
        for (i, card) in self.charts.boards.iter().enumerate() {
            let at = pos2(
                content.left() + (i % width) as f32 * (side + gap),
                y + (i / width) as f32 * (height + gap),
            );
            let item = Rect::from_min_size(at, vec2(side, height));
            let cover = Rect::from_min_size(at, Vec2::splat(side));
            bottom = item.bottom() + 2.4 * vh;
            let response = hit(ui, item, &card.title);
            let selected = i == self.charts.selected;
            let alpha = ui.ctx().animate_bool_with_time(
                response.id.with("cover"),
                selected || response.hovered(),
                0.2,
            );
            let mut board = region(ui, item.expand(4.), i);
            board.multiply_opacity(0.75 + 0.25 * alpha);
            art(&board, cover, &card.image, "");
            board.painter().rect_stroke(
                cover,
                0.,
                Stroke::new(1_f32, Color32::from_black_alpha(89)),
                StrokeKind::Inside,
            );
            if selected {
                board.painter().rect_stroke(
                    cover.expand(2.),
                    0.,
                    Stroke::new(2_f32, TITLE),
                    StrokeKind::Outside,
                );
            }
            let meta = Rect::from_min_max(cover.left_bottom() + vec2(0., 0.8 * vh), item.max);
            label_at(
                &board,
                meta,
                &card.title,
                1.5 * vh,
                TITLE,
                Align2::CENTER_TOP,
            );
            label_at(
                &board,
                meta,
                &card.subtitle,
                1.2 * vh,
                TITLE.gamma_multiply(0.4),
                Align2::CENTER_BOTTOM,
            );
            if response.clicked() && (!selected || !self.charts.board.error.is_empty()) {
                next = Some(i);
            }
        }
        if let Some(index) = next {
            self.open_chart(index);
        }
        let button = Rect::from_min_size(
            pos2(content.left(), bottom),
            vec2(10.8 * vh + 2., 3.7 * vh + 2.),
        );
        let response = hit(ui, button, "");
        let alpha =
            ui.ctx()
                .animate_bool_with_time(response.id.with("play"), response.hovered(), 0.2);
        ui.painter()
            .rect_filled(button, 0., TITLE.gamma_multiply(alpha));
        ui.painter()
            .rect_stroke(button, 0., Stroke::new(1_f32, TITLE), StrokeKind::Inside);
        label_at(
            ui,
            button,
            "播放全部",
            1.6 * vh,
            Color32::from_gray((26. + 229. * alpha) as u8),
            Align2::CENTER_CENTER,
        );
        if response.clicked() {
            if self.charts.board.songs.is_empty() {
                self.notify("列表为空");
            } else {
                self.replace(self.charts.board.songs.clone(), 0);
            }
        }
        button.bottom() + 1.8 * vh
    }
}

fn chart_songs(
    ui: &mut Ui,
    rank: &Ranking,
    plays: Option<&HashMap<u64, u64>>,
    vh: f32,
) -> Option<usize> {
    let mut start = None;
    ui.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt((plays.is_some(), rank.seq))
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, 6. * vh, rank.songs.len(), |ui, rows| {
            for i in rows {
                let song = &rank.songs[i];
                let (row, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 6. * vh), Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let hover = ui
                    .ctx()
                    .animate_bool_with_time(response.id, response.hovered(), 0.15);
                let p = ui.painter();
                p.rect_filled(row, 0., Color32::from_black_alpha((13. * hover) as u8));
                p.text(
                    row.left_center() + vec2(2.5 * vh, 0.),
                    Align2::CENTER_CENTER,
                    format!("{:02}", i + 1),
                    FontId::proportional(1.5 * vh),
                    TITLE.gamma_multiply(0.35),
                );
                let cover = Rect::from_center_size(
                    row.left_center() + vec2(7.7 * vh, 0.),
                    Vec2::splat(4.6 * vh),
                );
                art(ui, cover, &song.cover, "");
                let right = match plays {
                    Some(plays) => format!(
                        "播放 {} 次",
                        plays
                            .get(&song.id.parse().unwrap_or_default())
                            .copied()
                            .unwrap_or(0)
                    ),
                    None => format!(
                        "{}:{:02}",
                        song.duration_ms / 60000,
                        song.duration_ms / 1000 % 60
                    ),
                };
                let right = p.text(
                    row.right_center() - vec2(vh, 0.),
                    Align2::RIGHT_CENTER,
                    right,
                    FontId::proportional(1.3 * vh),
                    TITLE.gamma_multiply(0.4),
                );
                let meta = Rect::from_min_max(
                    pos2(cover.right() + 1.4 * vh, row.center().y - 1.96 * vh),
                    pos2(right.left() - 1.4 * vh, row.center().y + 1.96 * vh),
                );
                label_at(ui, meta, &song.title, 1.7 * vh, TITLE, Align2::CENTER_TOP);
                label_at(
                    ui,
                    meta,
                    &song.artist(),
                    1.3 * vh,
                    TITLE.gamma_multiply(0.45),
                    Align2::CENTER_BOTTOM,
                );
                if response.double_clicked() {
                    start = Some(i);
                }
            }
        });
    start
}

#[derive(Default)]
pub(super) struct Cloud {
    files: HashMap<String, CloudFile>,
    next_offset: usize,
    more: bool,
    deleting: bool,
    category: usize,
    category_at: Option<f64>,
}

struct CloudFile {
    extra: String,
    date: String,
    size: String,
}

// 原始返回条数用于翻页，不能以去重、跳过无效歌曲后的展示条数回推偏移量。
pub(super) fn cloud_info(target: &mut Catalog, data: &Value) {
    let cloud = &mut target.cloud;
    let Some(rows) = data["data"].as_array() else {
        if cloud.next_offset == 0 {
            target.songs.clear();
        }
        target.error = "云盘数据获取失败".into();
        return;
    };
    let mut page = if cloud.next_offset == 0 {
        std::mem::take(&mut target.songs)
    } else {
        tracks(data)
    };
    let mut source = rows.iter();
    page.retain_mut(|song| {
        let id = song.id.parse::<u64>().unwrap_or_default();
        let Some(row) = source.find(|row| {
            [&row["simpleSong"]["id"], &row["songId"], &row["id"]]
                .into_iter()
                .map(number)
                .find(|&n| n != 0)
                == Some(id)
        }) else {
            return false;
        };
        if cloud.files.contains_key(&song.id) {
            return false;
        }
        let title = text(row, &["/songName", "/fileName"]);
        let filename = text(row, &["/fileName"]);
        if !title.is_empty() {
            song.title = title.into();
        }
        let extra = if filename.is_empty() || filename == song.title {
            String::new()
        } else {
            format!(" ({filename})")
        };
        cloud.files.insert(
            song.id.clone(),
            CloudFile {
                extra,
                date: views::date(number(&row["addTime"]), DATE),
                size: format!("{:.1}MB", number(&row["fileSize"]) as f64 / 1048576.),
            },
        );
        true
    });
    target.total = number(&data["count"]) as usize;
    cloud.next_offset += rows.len();
    cloud.more = !page.is_empty() && cloud.next_offset < target.total;
    if target.songs.is_empty() {
        target.songs = page;
    } else {
        target.songs.extend(page);
    }
}

impl App {
    pub(super) fn cloud_view(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        // 两栏按 55% : 100% 收缩，左栏最多 450px，右栏从标题下缘开始。
        let w = ((rect.width() - 50.) * 55. / 155.).min(450.);
        let side = Rect::from_min_size(rect.min, vec2(w, rect.height()));
        let files = Rect::from_min_max(rect.min + vec2(w + 50., 29.), rect.max);
        motion::cascade(ui, 0, |ui| {
            self.cloud_sidebar(&mut region(ui, side, "cloud-info"))
        });
        motion::cascade(ui, 1, |ui| {
            self.cloud_files(&mut region(ui, files, "cloud-files"))
        });
    }

    fn cloud_sidebar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let title = rect.min + vec2(0., 12.);
        ui.painter().rect_filled(
            Rect::from_center_size(title + vec2(3., 0.), Vec2::splat(6.)),
            0.,
            INK,
        );
        ui.painter().text(
            title + vec2(11., 0.),
            Align2::LEFT_CENTER,
            "我的云盘",
            FontId::proportional(16.),
            INK,
        );
        let reload_at =
            Rect::from_center_size(rect.right_top() + vec2(-10., 12.), Vec2::splat(20.));
        let mut refresh =
            reload(ui, reload_at, self.catalog.loading).then_some(self.catalog.cloud.category);
        let tile = Rect::from_min_max(
            rect.min + vec2(0., 29.),
            rect.max - vec2(0., 0.22 * rect.height()),
        );
        let p = ui.painter();
        p.rect_filled(tile, 0., Color32::from_white_alpha(77));
        let disc = tile.min + Vec2::splat(18.);
        p.circle_stroke(
            disc,
            6.6,
            Stroke::new(1_f32, Color32::from_black_alpha(153)),
        );
        p.circle_filled(disc, 5., Color32::from_black_alpha(153));
        p.circle_filled(disc, 1.5, Color32::WHITE);
        p.text(
            tile.right_top() - vec2(10., 0.),
            Align2::RIGHT_TOP,
            "INFO",
            FontId::proportional(38.),
            Color32::from_white_alpha(51),
        );
        let split = tile.top() + tile.height() * 0.55;
        let area = Rect::from_min_max(
            tile.min + vec2(10., 22.),
            pos2(tile.right() - 12., split - 10.),
        );
        let cell_width = area.width() / 3.;
        let cell_height = (area.height() * 0.5).min(62.);
        let space = (area.height() - cell_height * 2.) / 3.;
        let now = ui.input(|i| i.time);
        let at = *self.catalog.cloud.category_at.get_or_insert(now);
        for (i, label) in ["全部", "图片", "音乐", "视频", "压缩包", "文档"]
            .into_iter()
            .enumerate()
        {
            let cell = Rect::from_min_size(
                area.min
                    + vec2(
                        (i % 3) as f32 * cell_width,
                        space + (i / 3) as f32 * (cell_height + space),
                    ),
                vec2(cell_width, cell_height),
            );
            let response = hit(ui, cell, "");
            let icon = cell.center_top() + vec2(0., (cell_height - 20.).clamp(12., 35.) * 0.5);
            disk_icon(ui, icon, i);
            if self.catalog.cloud.category == i {
                let t = ((now - at) / 0.35) as f32;
                let a = motion::ease(t / 0.4, EASE_OUT);
                let b = motion::ease((t - 0.6) / 0.4, EASE_OUT);
                let size = vec2(75. - 10. * (a + b), 60. - 15. * a);
                corners(
                    ui,
                    Rect::from_center_size(icon, size),
                    10.,
                    Stroke::new(1.35_f32, INK.gamma_multiply(0.8 * a)),
                );
                if t < 1. {
                    ui.ctx().request_repaint();
                }
            }
            ui.painter().text(
                cell.center_bottom(),
                Align2::CENTER_BOTTOM,
                label,
                FontId::proportional(12.),
                INK,
            );
            if response.clicked() {
                refresh = Some(i);
            }
        }
        if let Some(category) = refresh {
            // 原版六个分类只更新选中角标并刷新同一音乐云盘，接口没有分类参数。
            let at = if category == self.catalog.cloud.category {
                at
            } else {
                now
            };
            self.browse_page(Page::Cloud);
            self.catalog.cloud.category = category;
            self.catalog.cloud.category_at = Some(at);
        }
        if !self.catalog.loading
            && (self.catalog.error.is_empty() || !self.catalog.songs.is_empty())
        {
            self.disk_info(
                ui,
                Rect::from_min_max(pos2(tile.left(), split), tile.max).shrink(10.),
            );
        }
        let upload = Rect::from_min_max(tile.left_bottom() + vec2(0., 10.), rect.max);
        self.upload_panel(&mut region(ui, upload, "upload"));
    }

    fn disk_info(&self, ui: &Ui, rect: Rect) {
        let p = ui.painter();
        p.rect_filled(rect, 0., Color32::from_white_alpha(128));
        let inner = rect.shrink2(vec2(7., 5.));
        let top = Rect::from_min_size(inner.min, vec2(inner.width(), 15.));
        p.rect_filled(top, 0., INK);
        p.text(
            top.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            "云盘信息",
            FontId::proportional(9.),
            Color32::from_white_alpha(230),
        );
        let footer = inner.bottom() - 13.;
        p.hline(inner.x_range(), footer, Stroke::new(0.5_f32, INK));
        p.text(
            inner.right_bottom(),
            Align2::RIGHT_BOTTOM,
            "MUSCICLOUD INFO",
            FontId::proportional(9.),
            Color32::from_gray(181),
        );
        let used = (self.catalog.cloud_size as f64 / 1073741824. * 10.).round() / 10.;
        let total = self.catalog.cloud_limit as f64 / 1073741824.;
        let added = views::date(self.catalog.cloud_added, DATE);
        let gap = (footer - top.bottom()) / 4.;
        let count = format!("{} 个", self.catalog.total);
        let size = format!("{used}G / {total}G");
        for (i, (label, value)) in [
            (
                "当前用户",
                if self.account.name.is_empty() {
                    "未登录"
                } else {
                    &self.account.name
                },
            ),
            ("云盘容量", size.as_str()),
            ("文件数量", count.as_str()),
            ("上次添加", if added.is_empty() { "NONE" } else { &added }),
        ]
        .into_iter()
        .enumerate()
        {
            let y = top.bottom() + (i as f32 + 0.5) * gap;
            let x = inner.left() + 4.;
            p.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.),
                INK,
            );
            let line = Rect::from_min_max(pos2(x + 54., y - 8.), pos2(inner.right() - 4., y + 8.));
            if i == 1 {
                let text = p.text(
                    line.right_center(),
                    Align2::RIGHT_CENTER,
                    value,
                    FontId::proportional(9.),
                    INK,
                );
                let bar =
                    Rect::from_min_max(pos2(line.left(), y - 3.5), pos2(text.left() - 6., y + 3.5));
                if bar.is_positive() {
                    let amount = if total == 0. {
                        0.
                    } else {
                        (used / total).clamp(0., 1.) as f32
                    };
                    let amount =
                        ui.ctx()
                            .animate_value_with_time(ui.id().with("capacity"), amount, 0.5);
                    p.rect_stroke(bar, 0., Stroke::new(0.5_f32, INK), StrokeKind::Outside);
                    p.rect_filled(
                        Rect::from_min_size(bar.min, vec2(bar.width() * amount, bar.height())),
                        0.,
                        INK,
                    );
                }
            } else {
                label_at(ui, line, value, 10., INK, Align2::LEFT_CENTER);
            }
        }
    }

    fn cloud_files(&mut self, ui: &mut Ui) {
        if self.catalog.loading {
            label_at(
                ui,
                ui.max_rect(),
                "加载中...",
                12.,
                MUTED,
                Align2::CENTER_CENTER,
            );
            return;
        }
        if !self.uploads.failed.is_empty() {
            ui.collapsing("上传失败", |ui| {
                for error in &self.uploads.failed {
                    ui.colored_label(ERROR, error);
                }
            });
        }
        let count = self.catalog.songs.len();
        if count == 0 {
            let rect = ui.available_rect_before_wrap();
            if self.catalog.error.is_empty() {
                label_at(
                    ui,
                    rect,
                    "云盘中暂无音乐",
                    12.,
                    MUTED,
                    Align2::CENTER_CENTER,
                );
            } else {
                label_at(
                    ui,
                    rect.translate(vec2(0., -15.)),
                    &self.catalog.error,
                    12.,
                    ERROR,
                    Align2::CENTER_CENTER,
                );
                if chart_tab(
                    ui,
                    Rect::from_center_size(rect.center() + vec2(0., 12.), vec2(60., 24.)),
                    "重试",
                    13.,
                    false,
                ) {
                    let category = self.catalog.cloud.category;
                    self.reload_catalog();
                    self.catalog.cloud.category = category;
                }
            }
            return;
        }
        let selected = !self.catalog.selected.is_empty();
        let t = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("file-edit"), selected, 0.3);
        let area = ui.available_rect_before_wrap();
        let list = Rect::from_min_max(area.min, area.max - vec2(110. * t, 0.));
        let mut start = None;
        let mut retry = false;
        let mut files = region(ui, list, "file-list");
        files.spacing_mut().item_spacing.y = 0.;
        let more = self.catalog.cloud.more;
        let output = ScrollArea::vertical()
            .id_salt(self.catalog_seq)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show_rows(&mut files, 61., count + usize::from(more), |ui, rows| {
                for i in rows {
                    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 61.));
                    if i == count {
                        let msg = if !self.catalog.error.is_empty() {
                            "加载失败，点击重试"
                        } else if self.catalog.more_pending {
                            "加载中..."
                        } else {
                            "上滑加载更多"
                        };
                        label_at(
                            ui,
                            row.translate(vec2(0., -9.)),
                            msg,
                            12.,
                            Color32::from_gray(120),
                            Align2::CENTER_CENTER,
                        );
                        if !self.catalog.error.is_empty()
                            && hit(ui, row, &self.catalog.error).clicked()
                        {
                            retry = true;
                        }
                        continue;
                    }
                    let song = &self.catalog.songs[i];
                    let file = &self.catalog.cloud.files[&song.id];
                    let line = Rect::from_min_size(row.min, vec2(row.width(), 40.));
                    if i + 1 != count || more {
                        ui.painter().hline(
                            row.x_range(),
                            line.bottom() + 10.,
                            Stroke::new(1_f32, INK),
                        );
                    }
                    let cover = Rect::from_min_size(row.min, Vec2::splat(40.));
                    art(ui, cover, &song.cover, "");
                    ui.painter().rect_stroke(
                        cover,
                        0.,
                        Stroke::new(0.5_f32, Color32::from_black_alpha(26)),
                        StrokeKind::Inside,
                    );
                    let check = Rect::from_center_size(
                        line.right_center() - vec2(5., 0.),
                        Vec2::splat(10.),
                    );
                    let checked = self.catalog.selected.contains(&song.id);
                    ui.painter().rect_stroke(
                        check,
                        0.,
                        Stroke::new(1_f32, INK),
                        StrokeKind::Inside,
                    );
                    if checked {
                        ui.painter().rect_filled(check, 0., INK);
                        let c = check.center();
                        ui.painter().add(egui::Shape::line(
                            vec![c + vec2(-4., -1.), c + vec2(-1., 2.5), c + vec2(4., -2.5)],
                            Stroke::new(1.3_f32, Color32::WHITE),
                        ));
                    }
                    let meta = Rect::from_min_max(
                        line.min + vec2(50., 0.),
                        line.max - vec2((line.width() * 0.05).max(18.), 0.),
                    );
                    cloud_label(ui, meta, song, file);
                    let icon = hit(ui, cover, "选择");
                    let tick = hit(ui, check.expand(4.), "选择");
                    let body = Rect::from_min_max(
                        cover.right_top(),
                        pos2(check.left() - 4., line.bottom()),
                    );
                    let response =
                        ui.interact(body, ui.id().with(("cloud-song", i)), Sense::click());
                    if icon.clicked() || tick.clicked() {
                        if checked {
                            self.catalog.selected.remove(&song.id);
                        } else {
                            self.catalog.selected.insert(song.id.clone());
                        }
                    }
                    if response.double_clicked() || icon.double_clicked() || tick.double_clicked() {
                        start = Some(i);
                    }
                }
            });
        if let Some(i) = start {
            self.replace(self.catalog.songs.clone(), i);
        }
        if t > 0. {
            self.file_edit(ui, area, t);
        }
        let near_bottom = output.state.offset.y + list.height() >= 61. * (count + 1) as f32 - 80.;
        if more
            && !self.catalog.more_pending
            && (retry || (near_bottom && self.catalog.error.is_empty()))
        {
            self.more_cloud();
        }
    }

    fn more_cloud(&mut self) {
        self.catalog.error.clear();
        self.catalog.more_pending = true;
        let seq = self.catalog_seq;
        self.call(
            "/user/cloud",
            json!({"offset":self.catalog.cloud.next_offset,"limit":500}),
            move |app, result| {
                if app.catalog_seq != seq {
                    return;
                }
                app.catalog.more_pending = false;
                match result {
                    Ok(data) => cloud_info(&mut app.catalog, &data),
                    Err(error) => app.catalog.error = error,
                }
            },
        );
    }

    fn file_edit(&mut self, ui: &mut Ui, area: Rect, t: f32) {
        let origin = area.right_top() + vec2(46. - 130. * t, 10.);
        for (i, name) in ["全部取消", "下载", "删除"].into_iter().enumerate() {
            let row = Rect::from_min_size(
                origin + vec2(0., 37. * i as f32),
                vec2(30. + 16. * name.chars().count() as f32, 22.),
            );
            let response = hit(ui, row, "");
            let hover = ui
                .ctx()
                .animate_bool_with_time(response.id, response.hovered(), 0.2);
            let color = INK.gamma_multiply(1. - 0.5 * hover);
            let c = row.left_center() + vec2(11., 0.);
            let s = Stroke::new(1_f32, color);
            let p = ui.painter();
            match i {
                0 => {
                    p.add(egui::Shape::line(
                        vec![
                            c + vec2(2., -8.),
                            c + vec2(-8., -8.),
                            c + vec2(-8., 8.),
                            c + vec2(8., 8.),
                            c + vec2(8., -2.),
                        ],
                        s,
                    ));
                    p.line_segment([c + vec2(-2., 2.), c + vec2(10., -10.)], s);
                }
                1 => {
                    p.line_segment([c - vec2(0., 10.), c + vec2(0., 9.)], s);
                    p.add(egui::Shape::line(
                        vec![c + vec2(-8., 1.), c + vec2(0., 9.), c + vec2(8., 1.)],
                        s,
                    ));
                }
                _ => {
                    for d in [-7., 7.] {
                        p.line_segment([c - vec2(d, 7.), c + vec2(d, 7.)], s);
                    }
                }
            }
            p.text(
                c + vec2(19., 0.),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(16.),
                color,
            );
            if !response.clicked()
                || self.catalog.selected.is_empty()
                || self.catalog.cloud.deleting
            {
                continue;
            }
            match i {
                0 => self.catalog.selected.clear(),
                1 => {
                    let songs = self
                        .catalog
                        .songs
                        .iter()
                        .filter(|song| self.catalog.selected.contains(&song.id))
                        .cloned()
                        .collect::<Vec<_>>();
                    self.download(songs);
                    self.catalog.selected.clear();
                }
                _ => self.confirm_cloud_delete(),
            }
        }
    }

    fn confirm_cloud_delete(&mut self) {
        let seq = self.catalog_seq;
        let n = self.catalog.selected.len();
        self.ask(
            format!("确定从云盘删除已选的 {n} 首歌曲？"),
            move |app| {
                if seq != app.catalog_seq || app.catalog.selected.is_empty() {
                    return;
                }
                let ids = app
                    .catalog
                    .selected
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(",");
                app.catalog.cloud.deleting = true;
                app.call("/user/cloud/del", json!({"id":ids}), move |app, result| {
                    if seq != app.catalog_seq {
                        return;
                    }
                    app.catalog.cloud.deleting = false;
                    match result {
                        Ok(_) => {
                            app.notify("删除成功");
                            let category = app.catalog.cloud.category;
                            app.browse_page(Page::Cloud);
                            app.catalog.cloud.category = category;
                        }
                        Err(e) => app.notify(format!("删除失败：{e}")),
                    }
                });
            },
        );
    }

    fn upload_panel(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let busy = self.uploads.done < self.uploads.total;
        let drag = ui.input(|i| {
            let files = &i.raw.hovered_files;
            (!busy && !files.is_empty()).then(|| {
                files.iter().any(|file| {
                    file.path.as_deref().map_or_else(
                        || file.mime.is_empty() || file.mime.starts_with("audio/"),
                        browse::Uploads::supports,
                    )
                })
            })
        });
        let response = hit(ui, rect, "");
        let hover = ui.ctx().animate_bool_with_time(
            response.id,
            response.hovered() && !response.is_pointer_button_down_on(),
            0.2,
        );
        ui.painter().rect_filled(
            rect,
            0.,
            Color32::from_white_alpha(if drag.is_some() {
                140
            } else {
                (77. + 51. * hover) as u8
            }),
        );
        let now = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        if let Some(supported) = drag {
            upload_stripes(ui, rect, 14., (now / 12.).fract() as f32);
            let border = rect.shrink(6.);
            for (start, end) in [
                (border.left_top(), border.right_top()),
                (border.left_bottom(), border.right_bottom()),
                (border.left_top(), border.left_bottom()),
                (border.right_top(), border.right_bottom()),
            ] {
                let dir = (end - start).normalized();
                for n in (0..(end - start).length() as usize).step_by(6) {
                    let a = start + dir * n as f32;
                    ui.painter()
                        .line_segment([a, a + dir * 3.], Stroke::new(1_f32, INK));
                }
            }
            let (title, sub, color) = if supported {
                ("DROP TO UPLOAD", "释放文件开始上传", INK)
            } else {
                (
                    "UNSUPPORTED",
                    "不支持的文件类型",
                    Color32::from_rgb(154, 42, 42),
                )
            };
            ui.painter().text(
                rect.center() - vec2(0., 10.),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(18.),
                color,
            );
            ui.painter().text(
                rect.center() + vec2(0., 12.),
                Align2::CENTER_CENTER,
                sub,
                FontId::proportional(11.),
                color.gamma_multiply(0.8),
            );
            return;
        }
        let t = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("progress"), busy, 0.3);
        for (active, amount) in [(false, 1. - t), (true, t)] {
            if amount <= 0. {
                continue;
            }
            let progress = motion::ease(amount, [0.14, 0.91, 0.58, 1.]);
            motion::zoom(
                &mut region(ui, rect, active),
                rect,
                0.9 + 0.1 * progress,
                progress,
                rect,
                |ui| {
                    if active {
                        upload_progress(ui, &mut self.uploads, now);
                    } else {
                        upload_icon(ui, rect, now);
                    }
                },
            );
        }
        if response.clicked() && !busy {
            self.upload();
        }
    }
}

fn cloud_label(ui: &Ui, area: Rect, track: &Track, file: &CloudFile) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let title = p.text(
        area.left_center() - vec2(0., 7.),
        Align2::LEFT_CENTER,
        crate::nfc(&track.title),
        FontId::proportional(15.),
        INK,
    );
    if !file.extra.is_empty() && title.right() < area.right() {
        p.text(
            title.right_center() + vec2(1., 1.),
            Align2::LEFT_CENTER,
            crate::nfc(&file.extra),
            FontId::proportional(12.),
            Color32::from_gray(110),
        );
    }
    let muted = Color32::from_gray(123);
    let date = p.text(
        area.left_center() + vec2(0., 10.),
        Align2::LEFT_CENTER,
        &file.date,
        geo(10.),
        muted,
    );
    p.text(
        date.right_center() + vec2(10., 0.),
        Align2::LEFT_CENTER,
        &file.size,
        geo(10.),
        muted,
    );
}

// 以原始 1024 单位线稿的笔画比例绘制，避免字体图标的粗细和轮廓差异。
fn disk_icon(ui: &Ui, c: egui::Pos2, i: usize) {
    let p = ui.painter();
    let s = Stroke::new(1_f32, INK);
    let point = |x: f32, y: f32| c + vec2(x, y);
    let line = |a, b| {
        p.line_segment([a, b], s);
    };
    match i {
        0 => {
            p.rect_stroke(
                Rect::from_min_max(point(-15., -6.7), point(15., 12.)),
                0.,
                s,
                StrokeKind::Middle,
            );
            line(point(-12., -9.), point(12., -9.));
            line(point(-8.5, -12.), point(8.5, -12.));
        }
        1 => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(30., 23.5)),
                0.,
                s,
                StrokeKind::Middle,
            );
            p.circle_stroke(point(-8., -5.), 3., s);
            p.add(egui::Shape::line(
                vec![
                    point(-15., 11.5),
                    point(-3.4, 2.),
                    point(1.6, 6.5),
                    point(15., -3.5),
                ],
                s,
            ));
        }
        2 => {
            p.add(egui::Shape::line(
                vec![
                    point(-5.6, 9.),
                    point(-5.6, -13.7),
                    point(14.8, -13.7),
                    point(14.8, 6.6),
                ],
                s,
            ));
            p.circle_stroke(point(-10.2, 9.), 4.6, s);
            p.circle_stroke(point(10.2, 6.6), 4.6, s);
        }
        3 => {
            p.circle_stroke(c, 14.8, s);
            p.add(egui::Shape::closed_line(
                vec![point(-2.5, -6.), point(6., 0.), point(-2.5, 6.)],
                s,
            ));
        }
        4 => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-12., -7.5),
                    point(-3., -16.),
                    point(12., -16.),
                    point(12., 16.),
                    point(-12., 16.),
                ],
                s,
            ));
            p.add(egui::Shape::line(
                vec![point(-12., -7.5), point(-3., -7.5), point(-3., -16.)],
                s,
            ));
            p.add(egui::Shape::closed_line(
                vec![point(3., -15.), point(1., -8.), point(5., -8.)],
                s,
            ));
            for n in 0..15 {
                let x = if n % 2 == 0 { 0. } else { 3. };
                let y = -6. + 1.3 * n as f32;
                line(point(x, y), point(x + 2., y));
            }
        }
        _ => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-12., -15.),
                    point(4., -15.),
                    point(12., -7.),
                    point(12., 15.),
                    point(-12., 15.),
                ],
                s,
            ));
            p.add(egui::Shape::line(
                vec![point(4., -15.), point(4., -7.), point(12., -7.)],
                s,
            ));
            for y in [-1.5, 4., 9.5] {
                line(point(-9., y), point(if y > 5. { 0. } else { 9. }, y));
            }
        }
    }
}

fn upload_icon(ui: &Ui, rect: Rect, now: f64) {
    let c = rect.center() - vec2(26., 0.);
    let p = ui.painter();
    let s = Stroke::new(1.25_f32, INK);
    p.line_segment([c - vec2(0., 13.), c + vec2(0., 13.)], s);
    p.add(egui::Shape::line(
        vec![c + vec2(-9., -4.), c - vec2(0., 13.), c + vec2(9., -4.)],
        s,
    ));
    for index in 0..4 {
        let angle = ((now / 12.).fract() as f32 + index as f32 / 4.) * std::f32::consts::TAU;
        let arc = (-8..=8)
            .map(|step| {
                let a = angle + step as f32 * 0.076;
                c + vec2(a.cos(), a.sin()) * 22.
            })
            .collect();
        p.add(egui::Shape::line(
            arc,
            Stroke::new(0.9_f32, Color32::from_black_alpha(179)),
        ));
    }
    p.text(
        c + vec2(34.5, 0.),
        Align2::LEFT_CENTER,
        "上传",
        FontId::proportional(20.),
        Color32::from_gray(130),
    );
}

fn upload_stripes(ui: &Ui, rect: Rect, pitch: f32, time: f32) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut x = rect.left() - pitch + (time * (rect.width() - pitch)) % pitch;
    while x < rect.right() + rect.height() + pitch {
        p.line_segment(
            [pos2(x, rect.top()), pos2(x - rect.height(), rect.bottom())],
            Stroke::new(pitch * 0.35, Color32::from_white_alpha(26)),
        );
        x += pitch;
    }
}

fn upload_progress(ui: &Ui, uploads: &mut browse::Uploads, now: f64) {
    let rect = ui.max_rect();
    upload_stripes(ui, rect, 15., (now / 20.).fract() as f32);
    let loaded = uploads.loaded.load(Ordering::Relaxed);
    let complete = uploads.done >= uploads.total;
    if let Some((at, bytes)) = uploads.sample {
        let elapsed = at.elapsed().as_secs_f64();
        if elapsed >= 0.2 && !complete {
            uploads.speed = loaded.saturating_sub(bytes) as f64 / elapsed;
            uploads.sample = Some((Instant::now(), loaded));
        }
    }
    let percent = if complete {
        100
    } else {
        (loaded * 100 / uploads.bytes).min(99)
    };
    let speed = if uploads.speed >= 1048576. {
        format!("{:.2} MB/s", uploads.speed / 1048576.)
    } else if uploads.speed > 0. {
        format!("{:.1} KB/s", uploads.speed / 1024.)
    } else {
        "0 KB/s".into()
    };
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.82, 6.));
    let p = ui.painter();
    p.text(
        bar.left_top() - vec2(0., 6.),
        Align2::LEFT_BOTTOM,
        format!("上传中 ({}/{})", uploads.done, uploads.total),
        FontId::proportional(14.),
        INK,
    );
    p.text(
        bar.right_top() - vec2(0., 6.),
        Align2::RIGHT_BOTTOM,
        format!("{percent}% · {speed}"),
        geo(11.),
        Color32::from_gray(80),
    );
    p.rect_filled(bar, 3., Color32::from_black_alpha(20));
    let amount =
        ui.ctx()
            .animate_value_with_time(ui.id().with("bytes"), percent as f32 * 0.01, 0.2);
    p.rect_filled(
        Rect::from_min_size(bar.min, vec2(bar.width() * amount, bar.height())),
        3.,
        INK,
    );
    let msg = if percent >= 98 && !complete {
        "正在写入云盘并转码入库...".into()
    } else {
        format!("并行加速上传中 ({}/{})", uploads.done, uploads.total)
    };
    p.text(
        bar.center_bottom() + vec2(0., 6.),
        Align2::CENTER_TOP,
        msg,
        FontId::proportional(11.),
        Color32::from_gray(130),
    );
    let t = (now / 3.).fract() as f32;
    let (left, width) = if t < 0.4 {
        (1.2, 1.5 * motion::css(t / 0.4))
    } else if t < 0.65 {
        let f = motion::css((t - 0.4) / 0.25);
        (1.2 - 1.5 * f, 1.5 * (1. - f))
    } else {
        let width = if t < 0.85 {
            motion::css((t - 0.65) / 0.2)
        } else {
            1. - motion::css((t - 0.85) / 0.15)
        };
        (-0.3 + 1.5 * motion::css((t - 0.65) / 0.35), width * 0.6)
    };
    let x = rect.left() + rect.width() * left;
    p.hline(
        x - rect.width() * width..=x,
        rect.top() + 0.5,
        Stroke::new(1_f32, INK),
    );
}
