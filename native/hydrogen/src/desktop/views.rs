use super::lists::Source;
use super::*;
use egui::{
    pos2, vec2, Align2, Color32, FontId, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_phosphor::regular as icons;
use theme::*;

#[derive(Default)]
pub(super) struct Shelf {
    pub tab: usize,
    pub sub: usize,
    pub seq: u64,
    pub items: Vec<Card>,
    pub error: String,
    pub loading: bool,
    pub tabs: [usize; 4],
    pub detail: browse::Detail,
    pub info: bool,
    intro_at: f64,
    intro_close: Option<f64>,
    pane: Option<egui::Id>,
    pane_at: f64,
    query: String,
    rows: Vec<usize>,
    rows_seq: u64,
}

impl Shelf {
    // 计数和虚拟列表共用原始下标，不因重绘、滚动反复扫描整个歌单。
    pub(super) fn playlist_rows(&mut self, seq: u64, songs: &[Track], query: &str) -> &[usize] {
        if self.rows_seq != seq || self.query != query {
            self.rows_seq = seq;
            self.query.clear();
            self.query.push_str(query);
            self.rows.clear();
            let lower = query.to_lowercase();
            self.rows.extend(
                songs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, song)| library::matches_query(song, &lower).then_some(i)),
            );
        }
        &self.rows
    }
}

pub(super) fn date(time: u64, format: &str) -> String {
    chrono::DateTime::from_timestamp_millis(time as i64)
        .filter(|_| time != 0)
        .map(|d| d.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
}

pub(super) fn tab_row(ui: &mut Ui, titles: &[&str], active: usize, primary: bool) -> Option<usize> {
    let mut next = None;
    let size = if primary { 16. } else { 12. };
    let gap = if primary { 20. } else { 10. };
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), if primary { 28. } else { 20. }));
    if primary {
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(0.65_f32, MUTED));
    }
    let mut left = r.left() + 5.;
    for (i, name) in titles.iter().enumerate() {
        let width = name.chars().count() as f32 * size;
        let button = Rect::from_min_size(pos2(left, r.top()), vec2(width, r.height()));
        let response = hit(ui, button.expand2(vec2(3., 0.)), "");
        ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(size),
            if active == i || response.hovered() {
                INK
            } else {
                Color32::from_gray(78)
            },
        );
        if primary && active == i {
            let id = egui::Id::new("library-tracker");
            let x = ui.ctx().animate_value_with_time(id, left - r.left(), 0.3) + r.left();
            let w = ui
                .ctx()
                .animate_value_with_time(id.with("width"), width, 0.3);
            ui.painter()
                .hline(x..=x + w, r.bottom(), Stroke::new(3_f32, INK));
        }
        if response.clicked() {
            next = Some(i);
        }
        left += width + gap;
    }
    next
}

pub(super) fn selection_wipe(ui: &Ui, response: &egui::Response, active: bool) {
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, active || response.hovered(), 0.15);
    if t > 0. {
        let mut r = response.rect;
        r.max.x = r.left() + r.width() * t;
        ui.painter()
            .rect_filled(r, 0., Color32::from_black_alpha(13));
    }
}

fn two_lines(ui: &Ui, r: Rect, title: &str, size: f32, centered: bool) {
    let mut job = label_job(title, size, INK, r.width());
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let text = p.layout_job(job);
    let align = if centered {
        Align2::CENTER_TOP
    } else {
        Align2::LEFT_TOP
    };
    p.galley(align.align_size_within_rect(text.size(), r).min, text, INK);
}

fn picture(ui: &Ui, rect: Rect, url: &str, size: &str, round: bool, hover: f32) -> f32 {
    if !ui.is_rect_visible(rect) {
        return 0.;
    }
    let radius = if round { (rect.width() / 2.) as u8 } else { 0 };
    if hover > 0. {
        ui.painter().add(
            egui::epaint::Shadow {
                offset: [0, 0],
                blur: 10,
                spread: 1,
                color: Color32::from_black_alpha((26. * hover) as u8),
            }
            .as_shape(rect, radius),
        );
    }
    // 缩略图沿用首页的 CDN 尺寸和缓存。加载中保留原来形状，不在每张唱片上叠转圈。
    let texture = (url.starts_with("http://") || url.starts_with("https://")).then(|| {
        egui::Image::new(home::sized_image(url, size))
            .fit_to_exact_size(rect.size())
            .load_for_size(ui.ctx(), rect.size())
    });
    let opacity = match texture {
        Some(Ok(state)) => {
            let amount = ui.ctx().animate_bool_with_time(
                ui.id().with(("cover-fade", url, size)),
                state.is_ready(),
                0.16,
            );
            if amount < 1. {
                home::loading_block(ui, rect, radius, 0.);
            }
            if let egui::load::TexturePoll::Ready { texture } = state {
                let uv = cover_uv(texture.size, rect.size());
                egui::Image::new(texture)
                    .uv(uv)
                    .corner_radius(radius)
                    .tint(Color32::from_white_alpha((255. * amount) as u8))
                    .paint_at(ui, rect);
            }
            amount
        }
        _ => {
            ui.painter().rect_filled(rect, radius, HOVER);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                if round {
                    icons::USER
                } else {
                    icons::MUSIC_NOTES
                },
                FontId::proportional(rect.height() * 0.32),
                Color32::from_black_alpha(70),
            );
            0.
        }
    };
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1_f32, Color32::from_black_alpha(10)),
        egui::StrokeKind::Inside,
    );
    opacity
}

// 首屏用和真实歌曲、专辑相同的行高，最下面一行由所在滚动区裁切。
fn pending_rows(ui: &Ui, albums: bool) {
    let area = ui.available_rect_before_wrap();
    let height = if albums { 80. } else { 44. };
    for i in 0..(area.height() / height).ceil() as usize {
        let phase = i as f32;
        let left = area.min + vec2(8., height * (phase + 0.5));
        let block = |x, y, w, h| {
            home::loading_block(
                ui,
                Rect::from_min_size(left + vec2(x, y), vec2(w, h)),
                2,
                phase,
            );
        };
        if albums {
            block(0., -28., 56., 56.);
            let width = area.width() - 92.;
            block(75., -15., width * if i % 2 == 0 { 0.58 } else { 0.44 }, 12.);
            block(75., 5., width * 0.2, 9.);
        } else {
            let width = area.width() - 16.;
            block(8., -5., 10., 10.);
            block(40., -6., width * [0.21, 0.29, 0.17][i % 3], 12.);
            block(width * 0.55, -5., width * 0.13, 10.);
            block(width * 0.9325 - 15., -5., 30., 10.);
        }
    }
}

fn result_grid(ui: &mut Ui, kind: Kind, items: Option<&[Card]>) -> Option<Card> {
    let round = kind == Kind::Artist;
    let width = (ui.available_width() - 100.) / 5.;
    let height = match kind {
        Kind::Artist => width * 0.8,
        Kind::Video => width * 9. / 16.,
        _ => width,
    };
    let gap = if round { 15. } else { 5. };
    let count = items.map_or(10, <[Card]>::len);
    for row in 0..count.div_ceil(5) {
        ui.add_space(if row == 0 { 13. } else { 34. });
        let (_, line) = ui.allocate_space(vec2(ui.available_width(), height + gap + 40.));
        if !ui.is_rect_visible(line) {
            continue;
        }
        for i in 0..5.min(count - row * 5) {
            let start = line.min + vec2(i as f32 * (width + 25.), 0.);
            let image = Rect::from_center_size(
                start + vec2(width * 0.5, height * 0.5),
                vec2(if round { height } else { width }, height),
            );
            let caption = Rect::from_min_size(start + vec2(0., height + gap), vec2(width, 40.));
            let Some(cards) = items else {
                let radius = if round { (height * 0.5) as u8 } else { 0 };
                home::loading_block(ui, image, radius, i as f32);
                let title = Rect::from_min_size(
                    caption.min + vec2(if round { width * 0.25 } else { 0. }, 4.),
                    vec2(width * if round { 0.5 } else { 0.8 }, 12.),
                );
                home::loading_block(ui, title, 2, i as f32);
                continue;
            };
            let card = &cards[row * 5 + i];
            let r = ui
                .interact(image, ui.id().with(("result", card.id)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::nfc(&card.title));
            let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
            picture(
                ui,
                image,
                &card.image,
                if kind == Kind::Video {
                    "320y180"
                } else {
                    "300y300"
                },
                round,
                t,
            );
            two_lines(ui, caption, &card.title, 14., round);
            if r.clicked() {
                return Some(card.clone());
            }
        }
    }
    None
}

// 搜索专辑与歌手专辑共用 56px 唱片图；歌手 MV 用 16:9 缩略图、双击打开。
fn release_rows(
    ui: &mut Ui,
    items: &[Card],
    facts: &browse::Facts,
    search: bool,
    playing: u64,
) -> Option<Card> {
    let video = items.first()?.kind == Kind::Video;
    let height = if video { 78. } else { 80. };
    let mut chosen = None;
    lists::list_style(ui);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, height, items.len(), |ui, rows| {
            for i in rows {
                let item = &items[i];
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                let response = response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(crate::nfc(&item.title));
                lists::row_highlight(ui, &response, video && item.id == playing);
                let inner = r.shrink2(vec2(8., 12.));
                let cover = Rect::from_min_size(
                    inner.min,
                    if video {
                        vec2(96., 54.)
                    } else {
                        Vec2::splat(56.)
                    },
                );
                let opacity = picture(
                    ui,
                    cover,
                    &item.image,
                    if video { "176y99" } else { "150y150" },
                    false,
                    0.,
                );
                if !video && opacity > 0. {
                    let edge = ui
                        .clip_rect()
                        .with_min_x(cover.right().max(ui.clip_rect().left()));
                    ui.painter().with_clip_rect(edge).circle_filled(
                        cover.center() + vec2(10., 0.),
                        27.,
                        INK.gamma_multiply(opacity),
                    );
                }
                let left = cover.right() + if video { 14. } else { 19. };
                let right = if search {
                    inner.right()
                } else {
                    inner.left() + inner.width() * if video { 0.8 } else { 0.6 }
                };
                let title =
                    Rect::from_min_max(pos2(left, inner.top()), pos2(right, inner.bottom()));
                label_at(
                    ui,
                    title.translate(vec2(0., if search { -9. } else { 0. })),
                    &item.title,
                    14.,
                    INK,
                    Align2::LEFT_CENTER,
                );
                if let Some(meta) = facts.get(&item.id) {
                    if search {
                        label_at(
                            ui,
                            title.translate(vec2(0., 10.)),
                            &meta.count,
                            12.,
                            MUTED,
                            Align2::LEFT_CENTER,
                        );
                    } else {
                        let other = Rect::from_min_max(pos2(right + 14., inner.top()), inner.max);
                        label_at(ui, other, &meta.published, 12., MUTED, Align2::RIGHT_CENTER);
                        if !video {
                            label_at(ui, other, &meta.count, 12., MUTED, Align2::LEFT_CENTER);
                        }
                    }
                }
                if (!video && response.clicked()) || (video && response.double_clicked()) {
                    chosen = Some(item.clone());
                }
            }
        });
    chosen
}

impl App {
    pub(super) fn history_buttons(&mut self, ui: &mut Ui) {
        let gap = if self.page == Page::Search { 10. } else { 20. };
        let (_, row) = ui.allocate_space(vec2(64. + gap, 32.));
        for (i, title) in ["后退", "前进"].into_iter().enumerate() {
            let center = row.left_center() + vec2(8. + i as f32 * (32. + gap), 0.);
            let resp = hit(ui, Rect::from_center_size(center, Vec2::splat(32.)), title);
            let t = ui
                .ctx()
                .animate_bool_with_time(resp.id, resp.hovered(), 0.2);
            let v = if resp.is_pointer_button_down_on() {
                6.8
            } else {
                7.5
            };
            let x = if i == 0 { v * 0.5 } else { -v * 0.5 };
            ui.painter().add(egui::Shape::line(
                vec![
                    center + vec2(x, -v),
                    center - vec2(x, 0.),
                    center + vec2(x, v),
                ],
                Stroke::new(1_f32, Color32::from_black_alpha((255. - 76. * t) as u8)),
            ));
            if resp.clicked() {
                if i == 0 {
                    self.go_back();
                } else {
                    self.go_forward();
                }
                return;
            }
        }
    }

    pub(super) fn search_view(&mut self, ui: &mut Ui) {
        // 从非目录路由回来时，原 catalog 不会重建，只需续查未完成的分类。
        if self.results.loading.contains(&true) {
            self.next_search();
        }
        let rect = ui.max_rect();
        let seq = self.catalog_seq;
        let mut header = region(
            ui,
            Rect::from_min_size(rect.min, vec2(rect.width(), 32.)),
            "search-nav",
        );
        motion::cascade(&mut header, 0, |ui| {
            self.history_buttons(ui);
            let bounds = Rect::from_min_max(
                rect.min + vec2(76., 0.),
                rect.right_top() + vec2(-130., 32.),
            );
            label_at(
                ui,
                bounds,
                &format!("搜索内容：{}", self.catalog.heading),
                17.,
                INK,
                Align2::LEFT_CENTER,
            );
            self.pages(ui);
        });
        if seq != self.catalog_seq {
            return;
        }
        let mut body = region(
            ui,
            Rect::from_min_max(rect.min + vec2(0., 47.), rect.max),
            "search-body",
        );
        let mut open = None;
        motion::cascade(&mut body, 1, |ui| {
            lists::list_style(ui);
            let id = ui.id().with((&self.catalog.heading, self.catalog.offset));
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let (_, top) = ui.allocate_space(vec2(ui.available_width(), 460.));
                    let split = top.left() + top.width() * 0.7;
                    let mut songs = region(
                        ui,
                        Rect::from_min_max(top.min, pos2(split - 20., top.bottom())),
                        (id, "songs"),
                    );
                    Self::result_title(&mut songs, "歌曲");
                    if !self.catalog_wait(&mut songs) {
                        self.catalog_songs(&mut songs);
                    }
                    if seq != self.catalog_seq {
                        return;
                    }
                    let mut albums = region(
                        ui,
                        Rect::from_min_max(pos2(split, top.top()), top.max),
                        (id, "albums"),
                    );
                    Self::result_title(&mut albums, "专辑");
                    if self.results.loading[0] {
                        pending_rows(&albums, true);
                    } else if !self.search_unavailable(&mut albums, 0) {
                        open = release_rows(
                            &mut albums,
                            &self.results.groups[0],
                            &self.results.albums,
                            true,
                            0,
                        );
                    }
                    for (i, title, kind) in [
                        (1, "歌手", Kind::Artist),
                        (2, "歌单", Kind::Playlist),
                        (3, "视频", Kind::Video),
                    ] {
                        ui.add_space(15.);
                        Self::result_title(ui, title);
                        if !self.results.loading[i] && self.search_unavailable(ui, i) {
                            continue;
                        }
                        let items =
                            (!self.results.loading[i]).then_some(self.results.groups[i].as_slice());
                        if let Some(card) = ui.push_id(i, |ui| result_grid(ui, kind, items)).inner {
                            open = Some(card);
                        }
                    }
                    ui.add_space(150.);
                });
        });
        // 先让滚动区完成本帧高度计算，避免点击后因提前返回而丢失滚动位置。
        if let Some(card) = open {
            self.open_card(card);
        }
    }

    fn result_title(ui: &mut Ui, title: &str) {
        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 30.));
        label_at(ui, r, title, 20., INK, Align2::LEFT_CENTER);
    }

    fn search_unavailable(&mut self, ui: &mut Ui, i: usize) -> bool {
        if !self.results.errors[i].is_empty() {
            ui.colored_label(ERROR, &self.results.errors[i]);
            if ui.button("重试").clicked() {
                self.search_group(Some(i));
            }
        } else if self.results.groups[i].is_empty() {
            ui.weak("没有找到结果");
        } else {
            return false;
        }
        true
    }
    fn catalog_wait(&mut self, ui: &mut Ui) -> bool {
        if self.catalog.loading {
            if self.page == Page::Search {
                pending_rows(ui, false);
            } else {
                ui.weak("加载中…");
            }
            return true;
        }
        if self.catalog.error.is_empty() {
            return false;
        }
        ui.colored_label(ERROR, &self.catalog.error);
        if ui.button("重试").clicked() {
            if self.page == Page::Search {
                self.search_group(None);
            } else {
                self.reload_catalog();
            }
        }
        true
    }
    fn pages(&mut self, ui: &mut Ui) {
        if self.catalog.loading {
            return;
        }
        let search = self
            .catalog
            .source
            .as_ref()
            .is_some_and(|s| s.route == "/cloudsearch");
        let limit = if search { self.results.limit } else { 500 };
        let offset = self.catalog.offset;
        let count = self.catalog.songs.len() + self.catalog.items.len();
        let more = (search && self.results.more.contains(&true))
            || if self.catalog.total > 0 {
                offset + count < self.catalog.total
            } else {
                count == limit
            };
        let mut next = None;
        for (i, name) in ["上一页", "下一页"].into_iter().enumerate() {
            if (i == 0 && offset == 0) || (i == 1 && !more) {
                continue;
            }
            let rect = Rect::from_min_size(
                ui.max_rect().right_top() - vec2(118. - 60. * i as f32, 0.),
                vec2(58., 32.),
            );
            let r = hit(ui, rect, "");
            label_at(
                ui,
                rect,
                name,
                12.,
                if r.hovered() { INK } else { MUTED },
                Align2::CENTER_CENTER,
            );
            if r.clicked() {
                next = Some(if i == 0 {
                    offset.saturating_sub(limit)
                } else {
                    offset + limit
                });
            }
        }
        if let (Some(offset), Some(src)) = (next, self.catalog.source.as_ref()) {
            self.catalog_page(src.clone(), offset);
        }
    }

    fn filter_input(&mut self, ui: &mut Ui) {
        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 32.));
        ui.painter().hline(
            r.x_range(),
            r.bottom(),
            Stroke::new(0.5_f32, Color32::from_black_alpha(51)),
        );
        let text_width = if self.filter.trim().is_empty() {
            49.
        } else {
            151.
        };
        let mut bar = region(ui, r.shrink2(vec2(8., 0.)), "playlist-search");
        bar.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(icons::MAGNIFYING_GLASS)
                    .size(15.)
                    .color(MUTED),
            );
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("在歌单内搜索歌曲")
                    .font(FontId::proportional(13.))
                    .frame(false)
                    .desired_width((ui.available_width() - text_width).max(50.)),
            );
            let query = self.filter.trim();
            if !query.is_empty() {
                let n = self
                    .shelf
                    .playlist_rows(self.catalog_seq, &self.catalog.songs, query)
                    .len();
                ui.label(
                    RichText::new(format!("{n}/{}", self.catalog.songs.len()))
                        .size(12.)
                        .color(MUTED),
                );
            }
            if !self.filter.is_empty()
                && (icon(ui, icons::X, "清空搜索", 13.).clicked()
                    || edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)))
            {
                self.filter.clear();
                edit.request_focus();
            }
        });
        ui.add_space(6.);
    }

    fn split_library(&mut self, ui: &mut Ui) -> Ui {
        // 游客也能从歌手页访问本地曲库和下载，不向受保护的歌单接口发请求。
        if self.account.uid == 0 && self.shelf.tab < 2 {
            self.shelf.tab = 3;
        }
        let rect = ui.max_rect();
        let mut side = region(
            ui,
            Rect::from_min_size(rect.min, vec2(262., rect.height())),
            "library-side",
        );
        let page = self.page;
        motion::cascade(&mut side, 0, |side| {
            side.spacing_mut().item_spacing.y = 2.;
            side.add_space(10.);
            if let Some(i) = tab_row(
                side,
                &["歌单", "收藏", "下载管理", "本地管理"],
                self.shelf.tab,
                true,
            ) {
                let sub = self.shelf.tabs[i];
                match i {
                    0 | 1 if self.page == Page::Detail && self.account.uid != 0 => {
                        self.load_shelf(if i == 0 { 0 } else { sub + 1 });
                    }
                    0 | 1 => self.user_catalog(if i == 0 { 0 } else { sub + 1 }),
                    2 | 3 if self.page == Page::Detail => {
                        // 分类只切换左栏；明确选择文件夹、专辑或歌手才替换右栏详情。
                        self.shelf.tab = i;
                        self.shelf.sub = if i == 2 { sub } else { 0 };
                        self.library_view = if i == 3 { sub } else { 0 };
                        self.group = None;
                    }
                    2 => self.select_local(true, sub, None),
                    _ => self.select_local(false, sub, None),
                }
            }
            if self.page != page {
                return;
            }
            match self.shelf.tab {
                0 | 1 => self.saved_sidebar(side),
                2 => {
                    if let Some(sub) =
                        tab_row(side, &["正在下载", "下载完成"], self.shelf.sub, false)
                    {
                        if self.page == Page::Detail {
                            self.shelf.sub = sub;
                            self.shelf.tabs[2] = sub;
                        } else {
                            self.select_local(true, sub, None);
                        }
                    }
                    if self.shelf.sub == 1 {
                        if self.profile.download_dir.is_none() {
                            self.folder_settings(side, "去设置下载地址");
                        } else {
                            self.local_refresh(side);
                            self.folder_list(side, true);
                        }
                    } else {
                        self.downloads_view(side);
                    }
                }
                _ => self.local_sidebar(side),
            }
        });
        region(
            ui,
            Rect::from_min_max(
                rect.min + vec2(if rect.width() > 900. { 312. } else { 282. }, 0.),
                rect.max,
            ),
            "library-detail",
        )
    }

    pub(super) fn folder_settings(&mut self, ui: &mut Ui, title: &str) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 40.));
        let r = hit(ui, rect, "");
        ui.painter().rect_filled(
            rect,
            0.,
            Color32::from_white_alpha(if r.hovered() { 130 } else { 89 }),
        );
        label_at(ui, rect, title, 14., INK, Align2::CENTER_CENTER);
        if r.clicked() {
            self.go(Page::Settings);
        }
    }

    fn saved_sidebar(&mut self, ui: &mut Ui) {
        if self.shelf.seq == 0 && self.account.uid != 0 {
            self.load_shelf(0);
        }
        let playlist = self.shelf.tab == 0;
        let tabs: &[&str] = if playlist {
            &["我创建的", "我收藏的"]
        } else {
            &["专辑", "歌手", "MV"]
        };
        if let Some(sub) = tab_row(ui, tabs, self.shelf.sub, false) {
            if playlist {
                self.shelf.sub = sub;
                self.shelf.tabs[0] = sub;
            } else {
                self.load_shelf(sub + 1);
            }
        }
        let created = playlist && self.shelf.sub == 0;
        if created {
            let add = Rect::from_min_size(
                pos2(
                    ui.max_rect().right() - 22.,
                    ui.next_widget_position().y - 22.,
                ),
                Vec2::splat(20.),
            );
            let r = hit(ui, add, "新建歌单");
            label_at(
                ui,
                add,
                icons::PLUS,
                16.,
                if r.hovered() { INK } else { MUTED },
                Align2::CENTER_CENTER,
            );
            if r.clicked() {
                self.create_playlist_dialog();
            }
        }
        if self.shelf.loading {
            ui.weak("加载中…");
            return;
        }
        if !self.shelf.error.is_empty() {
            ui.colored_label(ERROR, &self.shelf.error);
            if ui.button("重试").clicked() {
                self.load_shelf(if playlist { 0 } else { self.shelf.sub + 1 });
            }
            return;
        }
        let mut open = None;
        let mut delete = None;
        let mut create = false;
        let playing = self.current_mv();
        let active = self
            .catalog
            .detail
            .as_ref()
            .filter(|_| self.page == Page::Detail);
        lists::list_style(ui);
        let items = if playlist {
            let split = self
                .shelf
                .items
                .partition_point(|item| item.owner == self.account.uid);
            if created {
                &self.shelf.items[..split]
            } else {
                &self.shelf.items[split..]
            }
        } else {
            &self.shelf.items[..]
        };
        if items.is_empty() {
            ui.weak(if playlist {
                "暂无歌单"
            } else {
                "暂无收藏"
            });
            return;
        }
        ScrollArea::vertical()
            .id_salt((self.shelf.tab, self.shelf.sub))
            .auto_shrink([false, false])
            .show_rows(ui, 66., items.len(), |ui, rows| {
                for item in &items[rows] {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 66.));
                    let r = ui
                        .interact(rect, ui.id().with(item.id), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::nfc(&item.title));
                    selection_wipe(
                        ui,
                        &r,
                        if item.kind == Kind::Video {
                            playing == item.id
                        } else {
                            active.is_some_and(|c| c.id == item.id && c.kind == item.kind)
                        },
                    );
                    let cover = Rect::from_min_size(rect.min + Vec2::splat(8.), Vec2::splat(50.));
                    picture(ui, cover, &item.image, "128y128", false, 0.);
                    let meta =
                        Rect::from_min_max(rect.min + vec2(68., 14.), rect.max - vec2(8., 14.));
                    if item.subtitle.is_empty() {
                        label_at(ui, meta, &item.title, 15., INK, Align2::LEFT_CENTER);
                    } else {
                        label_at(ui, meta, &item.title, 15., INK, Align2::LEFT_TOP);
                        label_at(ui, meta, &item.subtitle, 11., MUTED, Align2::LEFT_BOTTOM);
                    }
                    if created {
                        if let Some(remove) = lists::context_menu(
                            &r,
                            &[Some(("新建歌单", false)), Some(("删除此歌单", true))],
                            &[],
                        ) {
                            if remove {
                                delete = Some((item.id, item.title.clone()));
                            } else {
                                create = true;
                            }
                        }
                    }
                    if r.clicked() {
                        open = Some(item.clone());
                    }
                }
            });
        if create {
            self.create_playlist_dialog();
        } else if let Some((id, title)) = delete {
            self.ask(format!("删除歌单《{title}》？"), move |app| {
                app.call(
                    "/playlist/delete",
                    json!({"id":id}),
                    move |app, result| match result {
                        Ok(_) => {
                            if app.shelf.tab == 0 {
                                app.load_shelf(0);
                            }
                            let deleted = |entry: &Location| {
                                entry
                                    .detail
                                    .as_ref()
                                    .is_some_and(|c| c.id == id && c.kind == Kind::Playlist)
                            };
                            app.back.retain(|entry| !deleted(entry));
                            app.forward.retain(|entry| !deleted(entry));
                            if app
                                .catalog
                                .detail
                                .as_ref()
                                .is_some_and(|c| c.id == id && c.kind == Kind::Playlist)
                            {
                                app.catalog_seq += 1;
                                app.catalog = Catalog::default();
                                if app.page == Page::Detail {
                                    app.enter(Page::Library);
                                }
                            }
                            app.notify("删除成功");
                        }
                        Err(e) => app.notify(e),
                    },
                );
            });
        } else if let Some(card) = open {
            self.open_card(card);
        }
    }

    fn current_mv(&self) -> u64 {
        self.video.floating_id().unwrap_or_default()
    }

    // 只在库内切换内容时播放子路由淡入，整页进退由外壳统一处理。
    fn pane_time(&mut self, ui: &Ui, key: egui::Id) -> f32 {
        let now = ui.input(|i| i.time);
        if self.shelf.pane != Some(key) {
            self.shelf.pane = Some(key);
            self.shelf.pane_at = now;
        }
        if ui.style().animation_time <= 0. {
            return 1.;
        }
        let elapsed = (now - self.shelf.pane_at) as f32;
        if elapsed < 0.6 {
            ui.ctx().request_repaint();
        }
        elapsed
    }

    fn empty_library(&mut self, ui: &mut Ui) {
        let dt = self.pane_time(ui, egui::Id::new("empty-library"));
        let rect = ui.max_rect();
        let side = ui.ctx().content_rect().height() * 0.015;
        let mut border = rect.shrink(side * 0.5);
        border.min.y += 15.;
        border.max.y -= 4.;
        marks(ui, border, side, false);
        let t = motion::ease((dt / 0.6).min(1.), [0.32, 0.81, 0.56, 0.98]);
        let d = vec2(rect.width(), -rect.height());
        for start in [
            rect.left_bottom() + d * 0.04,
            rect.right_top() - d * 0.04 - vec2(0., d.y * 0.02),
        ] {
            let dir = if start.x < rect.center().x { 1. } else { -1. };
            ui.painter().line_segment(
                [start, start + d * (0.38 * t * dir)],
                Stroke::new(0.65_f32, Color32::from_black_alpha(190)),
            );
        }
        if dt >= 0.5 || (0.42..0.44).contains(&dt) || (0.46..0.48).contains(&dt) {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "NONE",
                digits(16.),
                INK,
            );
        }
    }

    pub(super) fn library_view(&mut self, ui: &mut Ui) {
        if self.page == Page::Downloads && self.shelf.tab != 2 {
            self.shelf.tab = 2;
            self.shelf.sub = 0;
            self.library_view = 0;
            self.group = None;
        }
        let page = self.page;
        let mut right = self.split_library(ui);
        if page != self.page {
            return;
        }
        motion::cascade(&mut right, 1, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            match self.shelf.tab {
                0 | 1 => self.empty_library(ui),
                2 if self.shelf.sub == 0 || self.group.is_none() => self.empty_library(ui),
                _ => {
                    let downloaded = self.shelf.tab == 2;
                    let (source, title) = if downloaded {
                        (Source::Downloaded, "下载完成")
                    } else {
                        match self.library_view {
                            4 => (Source::Favorites, "本地喜欢"),
                            5 => (Source::History, "最近播放"),
                            1 => (Source::Library, "专辑"),
                            2 => (Source::Library, "歌手"),
                            _ => (Source::Library, "全部音乐"),
                        }
                    };
                    if matches!(self.library_view, 1 | 2) && self.group.is_none() {
                        self.empty_library(ui);
                        return;
                    }
                    let key = egui::Id::new((source, self.library_view, &self.group));
                    let t = motion::ease(
                        (self.pane_time(ui, key) / 0.3).min(1.),
                        [0.3, 0.79, 0.55, 0.99],
                    );
                    let rect = ui.max_rect();
                    motion::zoom(ui, rect, 0.95 + 0.05 * t, t, rect, |ui| {
                        self.local_header(ui, title);
                        if self.page != page {
                            return;
                        }
                        if self.local.empty(self.library.len())
                            && source == Source::Library
                            && !self.scanning
                        {
                            ui.horizontal_wrapped(|ui| {
                                if action(ui, "添加文件夹").clicked() {
                                    self.pick_folder();
                                }
                                if ui.button("打开音乐文件").clicked() {
                                    self.pick_files();
                                }
                                if ui.button("导入旧版设置").clicked() {
                                    self.import_legacy();
                                }
                            });
                        } else {
                            self.songs(ui, source);
                        }
                    });
                }
            }
        });
    }
    pub(super) fn detail_view(&mut self, ui: &mut Ui) {
        let mut right;
        let artist = self
            .catalog
            .detail
            .as_ref()
            .is_some_and(|c| c.kind == Kind::Artist);
        let side = self.account.uid != 0 || artist;
        let page = self.page;
        let ui = if side {
            right = self.split_library(ui);
            &mut right
        } else {
            ui
        };
        if page != self.page {
            return;
        }
        motion::cascade(ui, usize::from(side), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let seq = self.catalog_seq;
            let route = self.catalog.source.as_ref().map_or("", |s| s.route);
            self.history_buttons(ui);
            if self.catalog_seq != seq || self.page != page {
                return;
            }
            if matches!(route, "/artist/album" | "/artist/mv") {
                self.pages(ui);
            }
            if !artist && self.catalog_wait(ui) {
                return;
            }
            let rect = ui.available_rect_before_wrap();
            let mut body = region(ui, rect, "collection-body");
            body.spacing_mut().item_spacing.y = 0.;
            let key = egui::Id::new((
                "collection",
                self.catalog.detail.as_ref().map(|c| (c.kind as u8, c.id)),
            ));
            let t = motion::ease(
                (self.pane_time(&body, key) / 0.3).min(1.),
                [0.3, 0.79, 0.55, 0.99],
            );
            motion::zoom(&mut body, rect, 0.95 + 0.05 * t, t, rect, |ui| {
                if route == "/recommend/songs" {
                    self.daily_songs(ui);
                    return;
                }
                self.collection_header(ui, artist);
                if self.catalog_seq != seq {
                    return;
                }
                if artist {
                    self.artist_tabs(ui, route);
                    if self.catalog_wait(ui) {
                        return;
                    }
                    if matches!(route, "/artist/album" | "/artist/mv") {
                        if self.catalog.items.is_empty() {
                            ui.weak(if route == "/artist/mv" {
                                "暂无 MV"
                            } else {
                                "暂无专辑"
                            });
                        } else {
                            let rect = ui.available_rect_before_wrap();
                            let mut rows = region(ui, rect, ("releases", seq));
                            if let Some(card) = release_rows(
                                &mut rows,
                                &self.catalog.items,
                                &self.shelf.detail.facts,
                                false,
                                self.current_mv(),
                            ) {
                                self.open_card(card);
                            }
                        }
                        return;
                    }
                }
                self.play_all_line(ui);
                if self
                    .catalog
                    .detail
                    .as_ref()
                    .is_some_and(|card| card.kind == Kind::Playlist)
                {
                    self.filter_input(ui);
                }
                self.catalog_songs(ui);
            });
        });
        if self.shelf.info {
            self.collection_intro(ui);
        }
    }

    fn daily_songs(&mut self, ui: &mut Ui) {
        let (_, head) = ui.allocate_space(vec2(ui.available_width(), 146.));
        ui.painter().text(
            head.center_top() + vec2(0., 25.),
            Align2::CENTER_CENTER,
            "每日推荐歌曲",
            FontId::proportional(32.),
            INK,
        );
        ui.painter().text(
            head.center_top() + vec2(0., 62.),
            Align2::CENTER_CENTER,
            "根据你的音乐口味生成，每天6:00更新",
            FontId::proportional(14.),
            INK,
        );
        let play = Rect::from_center_size(head.center_top() + vec2(0., 105.), vec2(84., 38.));
        let r = hit(ui, play, "");
        let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
        let bg = Rect::from_center_size(play.center(), vec2(play.width() * t, play.height()));
        ui.painter()
            .rect_filled(bg, 0., Color32::from_black_alpha((255. * t) as u8));
        label_at(
            ui,
            play,
            "播放全部",
            16.,
            Color32::from_gray((255. * t) as u8),
            Align2::CENTER_CENTER,
        );
        if r.clicked() && !self.catalog.songs.is_empty() {
            self.replace(self.catalog.songs.clone(), 0);
        }
        self.catalog_songs(ui);
    }

    fn collection_header(&mut self, ui: &mut Ui, artist: bool) {
        let Some(card) = self.catalog.detail.as_ref() else {
            return;
        };
        let (_, head) = ui.allocate_space(vec2(ui.available_width(), 150.));
        let size = 150_f32.min(head.width() * 0.28);
        let cover = Rect::from_min_size(head.min, Vec2::splat(size));
        let image = if card.image.is_empty() {
            self.catalog
                .songs
                .first()
                .map_or("", |song| song.cover.as_str())
        } else {
            &card.image
        };
        picture(ui, cover, image, "300y300", artist, 0.3);
        let left = cover.right() + 10.;
        let meta = Rect::from_min_max(pos2(left, head.top() + 7.), head.max - vec2(136., 0.));
        let title = Rect::from_min_size(meta.min, vec2(meta.width(), 62.));
        two_lines(ui, title, &self.catalog.heading, 22., false);
        let author = Rect::from_min_size(pos2(left, head.top() + 69.), vec2(meta.width(), 18.));
        let detail = &self.shelf.detail;
        let mut open = None;
        if !detail.artists.artists.is_empty() {
            if let Some(i) = lists::artist_line(ui, author, &detail.artists, 12., INK) {
                let id = detail.artists.artist_ids[i];
                if id != 0 {
                    open = Some(Card::new(Kind::Artist, id, &detail.artists.artists[i]));
                }
            }
        } else {
            label_at(ui, author, &card.subtitle, 12., INK, Align2::LEFT_CENTER);
        }
        label_at(
            ui,
            author.translate(vec2(0., 17.)),
            if artist {
                &detail.artist_summary
            } else {
                &detail.summary
            },
            11.,
            Color32::from_gray(122),
            Align2::LEFT_CENTER,
        );
        let stamp = if artist {
            detail.fans.map(|n| format!("{n} 已关注"))
        } else {
            let label = if card.kind == Kind::Album {
                "发行时间"
            } else {
                "创建时间"
            };
            (self.catalog.date != 0)
                .then(|| format!("{label} {}", date(self.catalog.date, "%Y-%m-%d")))
        };
        let mut info = Rect::from_min_size(head.right_top() - vec2(130., 0.), vec2(130., 16.));
        if let Some(stamp) = stamp {
            ui.painter()
                .rect_stroke(info, 0., Stroke::new(1_f32, INK), egui::StrokeKind::Inside);
            label_at(ui, info, &stamp, 10., INK, Align2::CENTER_CENTER);
            info = info.translate(vec2(0., 22.));
        }
        let r = hit(ui, info, "");
        let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
        ui.painter()
            .rect_filled(info, 0., Color32::from_gray((61. * t) as u8));
        label_at(
            ui,
            info,
            "查看详情",
            10.,
            Color32::from_rgb(207, 226, 231),
            Align2::CENTER_CENTER,
        );
        if r.clicked() {
            self.shelf.info = true;
            self.shelf.intro_at = ui.input(|i| i.time);
            self.shelf.intro_close = None;
        }
        if let Some(card) = open {
            self.open_card(card);
            return;
        }
        let (id, kind) = (card.id, card.kind);
        // 收藏状态由动态接口返回，未取到状态前不允许猜测要执行的订阅操作。
        let mut tool = Rect::from_min_size(pos2(left, head.bottom() - 36.), vec2(51., 25.));
        if self.account.uid != 0
            && kind != Kind::Song
            && (kind != Kind::Playlist || card.owner != self.account.uid)
        {
            let saved = detail.followed;
            let icon = if saved == Some(true) {
                icons::CHECK
            } else {
                icons::PLUS
            };
            let title = match saved {
                Some(true) => "已收藏",
                Some(false) => "收藏",
                None => "刷新状态",
            };
            tool.max.x = tool.left() + 21. + 15. * title.chars().count() as f32;
            if Self::collection_tool(ui, tool, icon, title) && !detail.saving {
                if let Some(saved) = saved {
                    self.subscribe(kind, id, !saved);
                } else if let Some(src) = &self.catalog.source {
                    self.detail_status(src.route, id);
                }
            }
            tool = Rect::from_min_size(tool.right_top() + vec2(20., 0.), vec2(51., tool.height()));
        }
        if self.account.uid != 0
            && !artist
            && !self.catalog.songs.is_empty()
            && Self::collection_tool(ui, tool, icons::ARROW_DOWN, "下载")
        {
            self.download(self.catalog.songs.clone());
        }
    }

    fn collection_tool(ui: &mut Ui, rect: Rect, glyph: &str, title: &str) -> bool {
        let r = hit(
            ui,
            rect,
            if title == "已收藏" {
                "取消收藏"
            } else {
                ""
            },
        );
        let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.2);
        let color = Color32::from_black_alpha((255. - 102. * t) as u8);
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            glyph,
            FontId::proportional(16.),
            color,
        );
        ui.painter().text(
            rect.left_center() + vec2(21., 0.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.),
            color,
        );
        r.clicked()
    }

    fn subscribe(&mut self, kind: Kind, id: u64, save: bool) {
        let (route, category) = match kind {
            Kind::Playlist => ("/playlist/subscribe", 0),
            Kind::Album => ("/album/sub", 1),
            Kind::Artist => ("/artist/sub", 2),
            _ => return,
        };
        let t = if save {
            1
        } else if kind == Kind::Playlist {
            2
        } else {
            0
        };
        self.shelf.detail.saving = true;
        self.call(route, json!({"id":id,"t":t}), move |app, r| {
            let same = app
                .catalog
                .detail
                .as_ref()
                .is_some_and(|c| c.id == id && c.kind == kind);
            if same {
                app.shelf.detail.saving = false;
            }
            match r {
                Ok(_) => {
                    if same {
                        app.shelf.detail.followed = Some(save);
                    }
                    if (category == 0 && app.shelf.tab == 0)
                        || (app.shelf.tab == 1 && app.shelf.sub + 1 == category)
                    {
                        app.load_shelf(category);
                    }
                    app.notify(if save {
                        "收藏成功"
                    } else {
                        "已取消收藏"
                    });
                }
                Err(e) => app.notify(e),
            }
        });
    }

    fn collection_intro(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        let elapsed = if animate {
            (now - self.shelf.intro_at) as f32
        } else {
            1.
        };
        let exit = self
            .shelf
            .intro_close
            .map(|at| if animate { (now - at) as f32 } else { 1. });
        if exit.is_some_and(|t| t >= 0.7) {
            self.shelf.info = false;
            self.shelf.intro_close = None;
            return;
        }
        let t = exit.map_or(elapsed - 0.3, |dt| 0.6 - (dt - 0.1).max(0.));
        let width = motion::css((t / 0.3).clamp(0., 1.));
        let height = motion::css(((t - 0.3) / 0.3).clamp(0., 1.));
        if elapsed < 0.9 || exit.is_some() {
            ui.ctx().request_repaint();
        }
        let size = ui.ctx().content_rect().size() - Vec2::splat(32.);
        let size = vec2(size.x.min(700.), size.y.min(400.));
        let modal = egui::Modal::new("library-intro".into())
            .frame(egui::Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(size);
                let rect = Rect::from_center_size(
                    ui.min_rect().center(),
                    vec2(size.x * width, size.y * height),
                );
                ui.painter()
                    .rect_filled(rect, 0., Color32::from_black_alpha(230));
                if elapsed >= 0.4 || (elapsed / 0.04) as u32 % 2 == 1 {
                    for pt in [
                        rect.left_top(),
                        rect.right_top(),
                        rect.left_bottom(),
                        rect.right_bottom(),
                    ] {
                        ui.painter().rect_filled(
                            Rect::from_center_size(pt, Vec2::splat(9.)),
                            0.,
                            Color32::from_gray(247),
                        );
                    }
                }
                if height > 0. {
                    let mut content =
                        region(ui, rect.shrink2(vec2(60., 30. * height)), "description");
                    ScrollArea::vertical()
                        .id_salt(self.catalog_seq)
                        .show(&mut content, |ui| {
                            let description = if self.catalog.description.is_empty() {
                                "暂无描述"
                            } else {
                                &self.catalog.description
                            };
                            ui.label(
                                RichText::new(description)
                                    .size(14.)
                                    .color(Color32::from_white_alpha(230)),
                            );
                        });
                }
                if elapsed > 0.6 && exit.is_none() {
                    let close =
                        Rect::from_min_size(rect.right_top() + vec2(-40., 15.), Vec2::splat(25.));
                    let r = hit(ui, close, "关闭");
                    let fade = ((elapsed - 0.6) * 10.).min(1.);
                    label_at(
                        ui,
                        close,
                        icons::X,
                        24.,
                        Color32::from_white_alpha(
                            (fade * if r.hovered() { 204. } else { 255. }) as u8,
                        ),
                        Align2::CENTER_CENTER,
                    );
                    if r.clicked() {
                        ui.close();
                    }
                }
            });
        if exit.is_none() && modal.should_close() {
            self.shelf.intro_close = Some(now);
        }
    }

    fn artist_tabs(&mut self, ui: &mut Ui, current: &str) {
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 42.));
        let mut left = row.left() + 4.;
        for (title, route, kind) in [
            ("热门单曲", "/artist/top/song", Kind::Song),
            ("专辑", "/artist/album", Kind::Album),
            ("MV", "/artist/mv", Kind::Video),
        ] {
            let width = title.chars().count() as f32 * 15.;
            let rect = Rect::from_min_size(pos2(left, row.top() + 13.), vec2(width, 24.));
            let r = hit(ui, rect, "");
            let active = current == route || current == "/artists" && kind == Kind::Song;
            let t = ui
                .ctx()
                .animate_bool_with_time(r.id, active || r.hovered(), 0.2);
            label_at(
                ui,
                rect,
                title,
                15.,
                Color32::from_gray((78. * (1. - t)) as u8),
                Align2::CENTER_CENTER,
            );
            if r.clicked() && !self.shelf.detail.saving {
                if let Some(c) = &self.catalog.detail {
                    self.catalog_page(
                        browse::Request {
                            route,
                            params: json!({"id":c.id}),
                            kind,
                            title: c.title.clone(),
                        },
                        0,
                    );
                }
            }
            left += width + 25.;
        }
    }

    fn play_all_line(&mut self, ui: &mut Ui) {
        let (_, line) = ui.allocate_space(vec2(ui.available_width(), 43.));
        let r = line.shrink2(vec2(4., 0.)).translate(vec2(0., 3.));
        let play = hit(ui, Rect::from_min_size(r.min, vec2(75., 37.)), "");
        let en = hit(
            ui,
            Rect::from_min_size(r.right_top() - vec2(45., 0.), vec2(45., 37.)),
            "",
        );
        let t = ui
            .ctx()
            .animate_bool_with_time(play.id, play.hovered(), 0.2);
        let color = Color32::from_black_alpha((255. - 102. * t) as u8);
        play_triangle(ui, r.left_center() + vec2(8., 0.), 13., color);
        ui.painter().text(
            r.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            "播放全部",
            FontId::proportional(12.),
            color,
        );
        let grey = Color32::from_gray(154);
        ui.painter().hline(
            r.left() + 75.0..=r.right() - 45.,
            r.center().y,
            Stroke::new(0.65_f32, grey),
        );
        ui.painter().text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            "PLAYALL",
            geo(8.),
            if en.hovered() { INK } else { grey },
        );
        if (play.clicked() || en.clicked()) && !self.catalog.songs.is_empty() {
            self.replace(self.catalog.songs.clone(), 0);
        }
    }

    pub(super) fn video_view(&mut self, ui: &mut Ui) {
        let full = self.video.fullscreen();
        let mut rect = ui.available_rect_before_wrap();
        if !full {
            rect = Rect::from_min_max(rect.min + vec2(6., 4.), rect.max - vec2(6., 10.));
            let mut back = false;
            motion::cascade(ui, 0, |ui| {
                let button = Rect::from_min_size(rect.min, vec2(70., 28.));
                let response = hit(ui, button, "");
                let hover = ui
                    .ctx()
                    .animate_bool_with_time(response.id, response.hovered(), 0.18);
                let p = ui.painter();
                p.rect_filled(button, 0., Color32::from_black_alpha((hover * 219.) as u8));
                p.rect_stroke(
                    button,
                    0.,
                    Stroke::new(1_f32, Color32::from_black_alpha((184. + 35. * hover) as u8)),
                    egui::StrokeKind::Inside,
                );
                let color = Color32::from_gray((38. + hover * 217.) as u8);
                let arrow = button.left_center() + vec2(16., 0.);
                for dy in [-4.7, 4.7] {
                    p.line_segment(
                        [arrow + vec2(2., dy), arrow - vec2(2.7, 0.)],
                        Stroke::new(1.4_f32, color),
                    );
                }
                p.text(
                    button.left_center() + vec2(30., 0.),
                    Align2::LEFT_CENTER,
                    "返回",
                    FontId::proportional(11.),
                    color,
                );
                back = response.clicked();
                let mut right = rect.right();
                if self.profile.queue.current().is_some() && self.video.saved_path().is_some() {
                    let set =
                        Rect::from_min_size(rect.right_top() - vec2(116., 0.), vec2(116., 28.));
                    right = set.left() - 10.;
                    let set_response = hit(ui, set, "");
                    if set_response.hovered() {
                        ui.painter().rect_filled(set, 0., HOVER);
                    }
                    label_at(ui, set, "设为当前歌曲背景", 11., INK, Align2::CENTER_CENTER);
                    if set_response.clicked() {
                        self.edit_background(self.video.saved_path().map(PathBuf::from));
                    }
                }
                let left = button.right() + 12.;
                let artist = self.video.artist();
                let artist_w = if artist.is_empty() {
                    0.
                } else {
                    (ui.painter()
                        .layout_no_wrap(
                            crate::nfc(artist).into_owned(),
                            FontId::proportional(11.),
                            MUTED,
                        )
                        .size()
                        .x
                        + 10.)
                        .min((right - left) * 0.42)
                };
                let mut title = label_job(
                    self.video.title(),
                    16.,
                    Color32::from_gray(10),
                    right - left - artist_w,
                );
                title.wrap.max_rows = 1;
                title.wrap.break_anywhere = true;
                let galley = ui.painter().layout_job(title);
                let name =
                    Align2::LEFT_CENTER.anchor_size(pos2(left, button.center().y), galley.size());
                ui.painter().galley(name.min, galley, INK);
                ui.interact(name, ui.id().with("mv-title"), Sense::hover())
                    .on_hover_text(crate::nfc(self.video.title()));
                if artist_w > 0. {
                    let line = Rect::from_min_max(
                        pos2(name.right() + 10., button.top() + 4.),
                        pos2(right, button.bottom()),
                    );
                    label_at(
                        ui,
                        line,
                        artist,
                        11.,
                        Color32::from_gray(112),
                        Align2::LEFT_CENTER,
                    );
                }
            });
            if back {
                self.go_back();
                return;
            }
            rect.min.y += 40.;
        }
        let mut draw = |ui: &mut Ui| {
            let mut stage = rect;
            if self.video.is_mv() && !full {
                let w = ((rect.width() - 12.) * 0.25).clamp(220., 380.);
                let panel =
                    Rect::from_min_size(rect.right_top() - vec2(w, 0.), vec2(w, rect.height()));
                stage.max.x = panel.left() - 12.;
                let p = ui.painter();
                let border = Stroke::new(1_f32, Color32::from_black_alpha(15));
                p.rect_filled(panel, 0., Color32::from_white_alpha(107));
                p.rect_stroke(panel, 0., border, egui::StrokeKind::Inside);
                p.hline(panel.x_range(), panel.top() + 38., border);
                p.text(
                    panel.min + vec2(13., 19.),
                    Align2::LEFT_CENTER,
                    "评论",
                    FontId::proportional(12.),
                    Color32::from_gray(10),
                );
                if self.comments.total > 0 {
                    p.text(
                        panel.min + vec2(46., 20.),
                        Align2::LEFT_CENTER,
                        self.comments.total,
                        FontId::proportional(10.),
                        Color32::from_gray(112),
                    );
                }
                let feed = Rect::from_min_max(panel.min + vec2(13., 39.), panel.max - vec2(1., 1.));
                let mut side = region(ui, feed, "mv-comments");
                side.spacing_mut().scroll.bar_width = 4.;
                side.spacing_mut().item_spacing.y = 0.;
                ScrollArea::vertical()
                    .id_salt(("mv-feed", &self.comments.id))
                    .show(&mut side, |ui| {
                        ui.set_width((feed.width() - 16.).min(ui.available_width()));
                        ui.add_space(8.);
                        self.comment_feed(ui);
                        ui.add_space(12.);
                    });
            }
            self.video.show(
                &mut region(ui, stage, "video-stage"),
                &self.provider,
                &self.account.cookie,
                &self.handle,
                self.profile
                    .video_dir
                    .as_deref()
                    .or(self.profile.download_dir.as_deref()),
                self.background.account.as_ref().map(|a| &a.client),
            );
        };
        if full {
            draw(ui);
        } else {
            motion::cascade(ui, 1, draw);
        }
    }
}
