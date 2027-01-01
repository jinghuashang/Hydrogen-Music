use super::*;
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontId, Id, Rect, Response, ScrollArea, Sense, Stroke,
    Ui,
};
use egui_phosphor::regular as icons;
use theme::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Source {
    Library,
    History,
    Favorites,
    Catalog,
    Downloaded,
}

#[derive(Clone, Copy)]
pub(super) enum RowAction {
    Play,
    Next,
    Like,
    Add,
    Download,
    Folder,
    Artist(usize),
    Album,
    Comments,
    MvComments,
    Video,
    Delete,
    Detach,
}

pub(super) fn artist_line(
    ui: &mut Ui,
    rect: Rect,
    track: &Track,
    size: f32,
    color: Color32,
) -> Option<usize> {
    if track.artists.is_empty() {
        label_at(ui, rect, "未知歌手", size, color, Align2::LEFT_CENTER);
        return None;
    }
    artists(ui, rect, track, size, color, None)
}

// 列表用紧凑的斜杠分隔，歌手名左键独立跳转，右键仍属于整行。
fn artists(
    ui: &mut Ui,
    rect: Rect,
    track: &Track,
    size: f32,
    color: Color32,
    mut row: Option<&mut Response>,
) -> Option<usize> {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut x = rect.left();
    let mut clicked = None;
    for (i, name) in track.artists.iter().enumerate() {
        if x >= rect.right() {
            break;
        }
        if i != 0 {
            x = p
                .text(
                    pos2(x, rect.center().y),
                    Align2::LEFT_CENTER,
                    if row.is_some() { "/" } else { " / " },
                    FontId::proportional(size),
                    color,
                )
                .right();
            if x >= rect.right() {
                break;
            }
        }
        let mut job = label_job(name, size, color, rect.right() - x);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        let at = pos2(x, rect.center().y - galley.size().y * 0.5);
        let r = hit(
            ui,
            Rect::from_min_size(at, galley.size()).intersect(rect),
            name,
        );
        x += galley.size().x;
        let hover = ui.ctx().animate_bool_with_time(
            r.id,
            r.hovered(),
            if color == INK { 0.1 } else { 0.2 },
        );
        let tint = if color == INK {
            INK.gamma_multiply(1. - 0.4 * hover)
        } else {
            color.lerp_to_gamma(INK, hover)
        };
        let truncated = galley.elided;
        p.galley_with_override_text_color(at, galley, tint);
        if r.clicked() {
            clicked = Some(i);
        }
        if let Some(row) = row.as_deref_mut() {
            *row |= r;
        }
        if truncated {
            break;
        }
    }
    clicked
}

// PlayList / LibrarySongList / LocalMusicDetail 共用同一个四柱播放标记。
fn playing_mark(ui: &Ui, center: egui::Pos2) {
    for (i, height) in [0.4, 1., 0.733, 0.867].into_iter().enumerate() {
        let x = center.x + (i as f32 - 1.5) * 3.22;
        let bottom = center.y + 7.;
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(x - 0.92, bottom - height * 14.),
                pos2(x + 0.92, bottom),
            ),
            1.,
            INK,
        );
    }
}

pub(super) fn list_style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.;
    let bar = &mut ui.spacing_mut().scroll;
    bar.floating = true;
    bar.bar_width = 5.;
    bar.floating_width = 5.;
    bar.floating_allocated_width = 0.;
    bar.dormant_background_opacity = 0.;
    bar.active_background_opacity = 0.;
    bar.interact_background_opacity = 0.;
    bar.dormant_handle_opacity = 0.;
    bar.active_handle_opacity = 0.04;
    bar.interact_handle_opacity = 0.04;
}

pub(super) fn row_highlight(ui: &Ui, response: &Response, selected: bool) {
    let amount = ui.ctx().animate_bool_with_time(
        response.id.with("row"),
        selected || response.contains_pointer(),
        0.2,
    );
    if amount > 0. {
        ui.painter().rect_filled(
            response.rect,
            0.,
            Color32::from_black_alpha((11.475 * amount).round() as u8),
        );
    }
}

fn file_info(ui: &Ui, title: Rect, song: &Track) {
    let gold = Color32::from_rgb(249, 190, 46);
    let p = ui.painter().with_clip_rect(title.intersect(ui.clip_rect()));
    let mut at = title.left_center() + vec2(0., 11.);
    if !song.format.is_empty() {
        let label = p.text(
            at + vec2(2., 0.),
            Align2::LEFT_CENTER,
            &song.format,
            digits(8.),
            gold,
        );
        let badge = Rect::from_center_size(label.center(), vec2(label.width() + 4., 11.));
        p.rect_stroke(
            badge,
            0.,
            Stroke::new(0.5_f32, gold),
            egui::StrokeKind::Inside,
        );
        at.x = badge.right() + 6.;
    }
    p.text(
        at,
        Align2::LEFT_CENTER,
        song.quality_label(),
        digits(10.),
        INK,
    );
}

fn song_time(ms: u64) -> String {
    let sec = ms / 1000;
    if ms == 0 {
        String::new()
    } else if sec < 3600 {
        format!("{}:{:02}", sec / 60, sec % 60)
    } else {
        format!("{}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
    }
}

fn song_row(
    ui: &mut Ui,
    song: &Track,
    number: usize,
    local: bool,
    selected: bool,
) -> (Response, Option<RowAction>) {
    let height = if local { 61. } else { 44. };
    let (r, mut response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if !song.blocked_reason.is_empty() {
        ui.multiply_opacity(0.5);
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
        }
    }
    row_highlight(ui, &response, selected);
    let inner = r.shrink2(vec2(8., 0.));
    let state = inner.left_center() + vec2(13., 0.);
    if selected {
        playing_mark(ui, state);
    } else {
        ui.painter().text(
            state,
            Align2::CENTER_CENTER,
            number,
            geo(14.),
            Color32::from_gray(127),
        );
    }
    let mut title = Rect::from_min_max(
        inner.min + vec2(40., 0.),
        pos2(inner.center().x, inner.bottom()),
    );
    if local {
        file_info(ui, title, song);
        title = title.translate(vec2(0., -7.));
    }
    if title.is_positive() {
        label_at(
            ui,
            title,
            &song.title,
            if local { 15. } else { 14. },
            INK,
            Align2::LEFT_CENTER,
        );
    }
    let mut action = None;
    let other = inner.width() * 0.45;
    let time_width = (other * 0.30).max(44.);
    let time = Rect::from_min_max(inner.right_top() - vec2(time_width, 0.), inner.max);
    let duration = if local {
        clock(song.duration_ms)
    } else {
        song_time(song.duration_ms)
    };
    label_at(ui, time, &duration, 14., INK, Align2::CENTER_CENTER);
    let mv_width = if local { 0. } else { 36. };
    let byline = Rect::from_min_max(
        inner.right_top() - vec2(other, 0.),
        time.left_bottom() - vec2(mv_width, 0.),
    );
    if !local || song.artists.first().is_some_and(|s| s != "其他") {
        action = artists(ui, byline, song, 14., INK, Some(&mut response)).map(RowAction::Artist);
    }
    if !local && song.mv_id != 0 {
        let mv = Rect::from_center_size(time.left_center() - vec2(20., 0.), vec2(24., 20.));
        let link = hit(ui, mv, "播放 MV");
        let t = ui
            .ctx()
            .animate_bool_with_time(link.id, link.hovered(), 0.18);
        let color = Color32::from_black_alpha((107. + 148. * t) as u8);
        let bounds = ui.painter().text(
            mv.center(),
            Align2::CENTER_CENTER,
            "MV",
            FontId::proportional(10.),
            color,
        );
        if t > 0. {
            ui.painter().hline(
                bounds.left()..=bounds.left() + bounds.width() * t,
                bounds.bottom() + 1.,
                Stroke::new(1_f32, color),
            );
        }
        if link.clicked() {
            action = Some(RowAction::Video);
        }
        response |= link;
    }
    (response, action)
}

// 主菜单沿用原版菜单树；预览版额外的喜欢、专辑、评论等入口收在下方的“更多”。
pub(super) fn context_menu<T: Copy>(
    response: &Response,
    primary: &[Option<(&str, T)>],
    extra: &[Option<(&str, T)>],
) -> Option<T> {
    if !response.secondary_clicked() && !response.context_menu_opened() {
        return None;
    }
    let mut selected = None;
    let id = response.id.with("menu-page");
    let ctx = &response.ctx;
    let now = ctx.input(|i| i.time);
    if response.secondary_clicked() {
        ctx.data_mut(|d| d.insert_temp(id, (now, false)));
    }
    let (start, more) = ctx
        .data(|d| d.get_temp::<(f64, bool)>(id))
        .unwrap_or((now, false));
    let items = if more { extra } else { primary };
    let n = items.iter().flatten().count();
    let size = vec2(128., 32. + n as f32 * 39.);
    egui::Popup::context_menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(size.x)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            let (_, rect) = ui.allocate_space(size);
            let t = if ui.style().animation_time > 0. {
                motion::ease(((now - start) / 0.2) as f32, [0.3, 0.79, 0.55, 0.99])
            } else {
                1.
            };
            if t < 1. {
                ctx.request_repaint();
            }
            ui.shrink_clip_rect(rect);
            let body = rect.translate(vec2(0., -rect.height() * (1. - t)));
            ui.painter().rect_filled(body, 0., Color32::from_gray(32));
            ui.painter().text(
                body.center_top() + vec2(0., 10.),
                Align2::CENTER_TOP,
                "MENU",
                display(35.),
                Color32::from_gray(57),
            );
            for at in [
                body.left_top() + vec2(7., 9.),
                body.right_top() + vec2(-7., 9.),
                body.left_bottom() + vec2(7., -9.),
                body.right_bottom() - vec2(7., 9.),
            ] {
                ui.painter().text(
                    at,
                    Align2::CENTER_CENTER,
                    "+",
                    FontId::proportional(14.),
                    Color32::WHITE,
                );
            }
            for (i, &(label, action)) in items.iter().flatten().enumerate() {
                let mut item = Rect::from_min_size(
                    body.min + vec2(0., 16. + i as f32 * 39.),
                    vec2(size.x, 39.),
                );
                if i == 0 {
                    item.min.y += 2.;
                }
                if i + 1 == n {
                    item.max.y -= 2.;
                }
                let r = hit(ui, item, "");
                let hover = ctx.animate_bool_with_time(r.id, r.hovered(), 0.2);
                let press = ctx.animate_bool_with_time(
                    r.id.with("press"),
                    r.is_pointer_button_down_on(),
                    0.2,
                );
                let scale = 1. - press * 0.05;
                let item = Rect::from_center_size(item.center(), item.size() * scale);
                ui.painter().rect_filled(
                    item,
                    0.,
                    Color32::from_rgba_unmultiplied(53, 53, 53, (179. * hover) as u8),
                );
                ui.painter().text(
                    item.left_center() + vec2(18. * scale, 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13. * scale),
                    Color32::WHITE,
                );
                if r.clicked() {
                    selected = Some(action);
                    ui.close();
                }
            }
            if !extra.is_empty() {
                let footer =
                    Rect::from_center_size(body.center_bottom() - vec2(0., 9.), vec2(88., 18.));
                let r = hit(ui, footer, if more { "返回" } else { "更多操作" });
                ui.painter().text(
                    footer.center(),
                    Align2::CENTER_CENTER,
                    if more {
                        icons::CARET_LEFT
                    } else {
                        icons::DOTS_THREE
                    },
                    FontId::proportional(16.),
                    if r.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(180)
                    },
                );
                if r.clicked() {
                    ctx.data_mut(|d| d.insert_temp(id, (now, !more)));
                }
            }
        });
    selected
}

fn open_folder(path: PathBuf, roots: &[PathBuf]) -> Result<()> {
    // 只允许曲库和下载目录内的真实音频文件，不把历史记录中的字符串交给 shell。
    let path = path
        .canonicalize()
        .map_err(|e| format!("找不到本地文件：{e}"))?;
    if !library::allowed(&path, roots) {
        return Err("文件不存在或不在音乐目录中".into());
    }
    let dir = path.parent().ok_or("找不到本地文件夹")?;
    show_directory(dir)
}

pub(super) fn show_directory(dir: &std::path::Path) -> Result<()> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("找不到本地文件夹".into());
    }
    #[cfg(windows)]
    let (program, dir) = {
        // 扫描产生的扩展路径前缀不是资源管理器可用的目录名。
        let path = dir.to_string_lossy();
        let folder = if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
        };
        ("explorer.exe", folder)
    };
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(target_os = "macos", windows)))]
    let program = "xdg-open";
    let status = std::process::Command::new(program)
        .arg(dir)
        .status()
        .map_err(|e| format!("打开本地文件夹失败：{e}"))?;
    // Windows 资源管理器将打开操作转交给已有窗口时也可能返回非零值。
    if !cfg!(windows) && !status.success() {
        return Err("打开本地文件夹失败".into());
    }
    Ok(())
}

impl App {
    pub(super) fn catalog_songs(&mut self, ui: &mut Ui) {
        self.songs(ui, Source::Catalog);
    }

    pub(super) fn songs(&mut self, ui: &mut Ui, source: Source) {
        let list = match source {
            Source::Library | Source::Downloaded => &self.library,
            Source::Favorites => &self.profile.favorites,
            Source::History => &self.profile.history,
            Source::Catalog => &self.catalog.songs,
        };
        let query = self.filter.trim();
        let local = matches!(source, Source::Library | Source::Downloaded);
        let group = self.group.as_deref().filter(|_| local);
        let transient;
        let filtered = if local {
            self.local
                .filter(list, source, self.library_view, group, query);
            self.local.rows()
        } else if query.is_empty() {
            None
        } else if source == Source::Catalog {
            Some(self.shelf.playlist_rows(self.catalog_seq, list, query))
        } else {
            let query = query.to_lowercase();
            transient = list
                .iter()
                .enumerate()
                .filter(|(_, s)| library::matches_query(s, &query))
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            Some(transient.as_slice())
        };
        let count = filtered.map_or(list.len(), <[usize]>::len);
        if count == 0 {
            let text = if !query.is_empty() {
                "未找到匹配的歌曲"
            } else {
                "这里还没有音乐"
            };
            label_at(
                ui,
                ui.available_rect_before_wrap(),
                text,
                13.,
                Color32::from_black_alpha(115),
                Align2::CENTER_CENTER,
            );
            return;
        }
        let mut play = None;
        let mut event = None;
        let mut menu = None;
        // 数据重新请求时序号会变化，滚动位置跟随页面内容而非请求次数。
        let list_id = match source {
            Source::Catalog if self.page == Page::Search => Id::new((
                source,
                self.page,
                &self.catalog.heading,
                self.catalog.offset,
            )),
            Source::Catalog => Id::new((source, self.catalog_seq, query)),
            _ => Id::new((source, self.library_view, group, query)),
        };
        let current = self.profile.queue.current();
        ui.scope(|ui| {
            list_style(ui);
            ScrollArea::vertical()
                .id_salt(list_id)
                .auto_shrink([false, false])
                .show_rows(ui, if local { 61. } else { 44. }, count, |ui, rows| {
                    for row in rows {
                        let index = filtered.map_or(row, |v| v[row]);
                        let song = &list[index];
                        ui.push_id((index, &song.id), |ui| {
                            let selected = current.is_some_and(|s| s.id == song.id);
                            let number = if local { row + 1 } else { index + 1 };
                            let (response, action) = song_row(ui, song, number, local, selected);
                            if let Some(action) = action {
                                event = Some((index, action));
                            } else if response.double_clicked() {
                                play = Some((row, index));
                            }
                            if response.secondary_clicked()
                                || (menu.is_none() && response.context_menu_opened())
                            {
                                menu = Some((index, response));
                            }
                        });
                    }
                });
        });
        if let Some((row, index)) = play {
            // 搜索只插入单曲；歌单内过滤仍用原歌单及下标，本地分组只播放可见成员。
            if !list[index].blocked_reason.is_empty() {
                self.notify(list[index].blocked_reason.clone());
            } else if self.page == Page::Search {
                self.play_immediately(list[index].clone());
            } else if let Some(indices) = filtered.filter(|_| source != Source::Catalog) {
                let tracks = indices.iter().map(|&i| list[i].clone()).collect();
                self.replace(tracks, row);
            } else {
                self.replace(list.clone(), index);
            }
            return;
        }
        if let Some((index, response)) = menu {
            if let Some(action) = self.song_menu(&response, &list[index]) {
                event = Some((index, action));
            }
        }
        if let Some((index, action)) = event {
            self.song_action(list[index].clone(), action);
        }
    }

    pub(super) fn song_menu(&self, response: &Response, song: &Track) -> Option<RowAction> {
        if !response.secondary_clicked() && !response.context_menu_opened() {
            return None;
        }
        let local = song.local();
        let owned = self.page == Page::Detail
            && self.catalog.detail.as_ref().is_some_and(|card| {
                card.kind == Kind::Playlist && card.owner == self.account.uid && card.owner != 0
            });
        context_menu(
            response,
            &[
                Some(("播放", RowAction::Play)),
                Some(("下一首播放", RowAction::Next)),
                local.then_some(("打开本地文件夹", RowAction::Folder)),
                (!local).then_some(("下载", RowAction::Download)),
                (!local).then_some(("添加到歌单", RowAction::Add)),
                owned.then_some(("从歌单中删除", RowAction::Detach)),
                (self.page == Page::Cloud).then_some(("从云盘删除", RowAction::Delete)),
            ],
            &[
                Some((
                    if self.liked(song) {
                        "取消喜欢"
                    } else {
                        "喜欢"
                    },
                    RowAction::Like,
                )),
                Some(("查看专辑", RowAction::Album)),
                (!local).then_some(("评论", RowAction::Comments)),
                Some(("查看音乐视频", RowAction::Video)),
                (song.mv_id != 0).then_some(("MV 评论", RowAction::MvComments)),
            ],
        )
    }

    pub(super) fn song_action(&mut self, track: Track, act: RowAction) {
        match act {
            RowAction::Play => self.play_immediately(track),
            RowAction::Next => self.insert_next(track, false),
            RowAction::Like => self.like(track),
            RowAction::Download => self.download([track]),
            RowAction::Add => self.open_playlist_picker(track),
            RowAction::Folder => {
                let Some(path) = track.path else {
                    return;
                };
                let mut roots = self.profile.roots.clone();
                roots.extend(self.profile.download_dir.iter().cloned());
                self.task(
                    async move {
                        tokio::task::spawn_blocking(move || open_folder(path, &roots))
                            .await
                            .map_err(|e| e.to_string())?
                    },
                    |app, result| {
                        if let Err(e) = result {
                            app.notify(e);
                        }
                    },
                );
            }
            RowAction::Artist(i) => self.artist_from_track(&track, i),
            RowAction::Album => self.open_album(&track),
            RowAction::Video => {
                self.open_video(track.mv_id, format!("{} {}", track.title, track.artist()))
            }
            RowAction::Comments | RowAction::MvComments => {
                self.open_comments(&track, matches!(act, RowAction::MvComments))
            }
            RowAction::Delete | RowAction::Detach => {
                let cloud = matches!(act, RowAction::Delete);
                let pid = self.catalog.detail.as_ref().map_or(0, |s| s.id);
                let seq = self.catalog_seq;
                self.ask(
                    format!(
                        "从{}移除《{}》？",
                        if cloud { "云盘" } else { "歌单" },
                        track.title
                    ),
                    move |app| {
                        let (path, data) = if cloud {
                            ("/user/cloud/del", json!({"id":track.id}))
                        } else {
                            (
                                "/playlist/tracks",
                                json!({"op":"del","pid":pid,"tracks":track.id}),
                            )
                        };
                        app.call(path, data, move |app, r| match r {
                            Ok(_) if app.catalog_seq == seq => {
                                app.notify("删除成功");
                                app.reload_catalog();
                            }
                            Err(e) => app.notify(e),
                            _ => (),
                        });
                    },
                );
            }
        }
    }

    pub(super) fn play_immediately(&mut self, song: Track) {
        if song.blocked_reason.is_empty() {
            self.insert_next(song, true);
        } else {
            self.notify(song.blocked_reason);
        }
    }

    fn insert_next(&mut self, song: Track, play: bool) {
        let queue = &mut self.profile.queue;
        if queue.current().is_some_and(|s| s.id == song.id) {
            return;
        }
        self.ctx.data_mut(|d| d.remove::<PendingClear>(clear_id()));
        // addToNext 移动已存在的歌而非复制，之前的歌曲移走时 Queue 同步维护当前下标。
        if let Some(i) = queue.tracks.iter().position(|s| s.id == song.id) {
            queue.remove(i);
        }
        let next = (queue.index + 1).min(queue.tracks.len());
        queue.play_next(song);
        if play {
            queue.select(next);
        }
        if play || next == 0 {
            self.fm = false;
            self.load_track(play, 0, true);
        } else {
            self.changed();
        }
        self.share_queue();
        if !play {
            self.notify("已添加至下一首");
        }
    }
}

const QUEUE_ROW: f32 = 36.;

#[derive(Clone, Copy)]
struct PendingClear {
    at: f64,
    generation: u64,
    count: usize,
    mode: crate::audio::Mode,
}

fn clear_id() -> Id {
    Id::new("pending-queue-clear")
}

#[derive(Clone, Copy)]
struct DraggedSong {
    from: usize,
    id: Id,
}

#[derive(Clone, Copy)]
enum QueueAction {
    Play(usize),
    Remove(usize),
    Reorder(usize, usize),
    Artist(usize, usize),
}

fn queue_button(ui: &mut Ui, center: egui::Pos2, icon: &str, title: &str) -> bool {
    let response = hit(ui, Rect::from_center_size(center, vec2(20., 20.)), title);
    let hovered = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.2);
    let pressed = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        0.2,
    );
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(20. - 2. * pressed),
        INK.gamma_multiply(1. - hovered * 0.2),
    );
    response.clicked()
}

fn queue_title(ui: &mut Ui, row: &mut Response, track: &Track, current: bool) -> Option<usize> {
    let mut text = Rect::from_min_size(row.rect.min + vec2(12., 0.), vec2(240., QUEUE_ROW));
    text.max.x = text.max.x.min(row.rect.right() - 36.);
    if current {
        playing_mark(ui, text.left_center() + vec2(7., 0.));
        text.min.x += 20.;
    }
    let p = ui.painter().with_clip_rect(text.intersect(ui.clip_rect()));
    let mut job = label_job(&track.title, 14., INK, text.width());
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let title = p.layout_job(job);
    let width = title.size().x;
    let truncated = title.elided;
    p.galley(
        text.left_center() - vec2(0., title.size().y * 0.5),
        title,
        INK,
    );
    if truncated || track.artists.is_empty() {
        return None;
    }
    let gray = Color32::from_gray(169);
    text.min.x = p
        .text(
            text.left_center() + vec2(width, 0.),
            Align2::LEFT_CENTER,
            " - ",
            FontId::proportional(12.),
            gray,
        )
        .right();
    artists(ui, text, track, 12., gray, Some(row))
}

fn queue_row(ui: &mut Ui, queue: &crate::audio::Queue, index: usize) -> Option<QueueAction> {
    let track = &queue.tracks[index];
    let (r, mut response) = ui.allocate_exact_size(
        vec2(ui.available_width(), QUEUE_ROW),
        Sense::click_and_drag(),
    );
    let mut action = response
        .double_clicked()
        .then_some(QueueAction::Play(index));
    if response.drag_started_by(egui::PointerButton::Primary) {
        response.dnd_set_drag_payload(DraggedSong {
            from: index,
            id: Id::new(&track.id),
        });
    }
    if let Some(drop) = response.dnd_release_payload::<DraggedSong>() {
        if index != drop.from
            && queue
                .tracks
                .get(drop.from)
                .is_some_and(|t| Id::new(&t.id) == drop.id)
        {
            action = Some(QueueAction::Reorder(drop.from, index));
        }
    } else if let Some(drag) = response.dnd_hover_payload::<DraggedSong>() {
        if drag.from != index {
            ui.painter().hline(
                r.x_range(),
                if drag.from < index {
                    r.bottom()
                } else {
                    r.top()
                },
                Stroke::new(1_f32, INK),
            );
        }
    }
    let dragging = response.dragged();
    response = response.on_hover_cursor(CursorIcon::Grab);
    if dragging {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let fade = ui
        .ctx()
        .animate_bool_with_time(response.id.with("drag"), dragging, 0.2);
    ui.multiply_opacity(1. - 0.65 * fade);
    row_highlight(ui, &response, queue.index == index);
    if let Some(a) = queue_title(ui, &mut response, track, queue.index == index) {
        action = Some(QueueAction::Artist(index, a));
    }
    let del = Rect::from_center_size(r.right_center() - vec2(22., 0.), vec2(20., 20.));
    let button = hit(ui, del, "从队列移除");
    if button.clicked() {
        action = Some(QueueAction::Remove(index));
    }
    ui.painter().text(
        del.center(),
        Align2::CENTER_CENTER,
        icons::X,
        FontId::proportional(16.),
        Color32::from_gray(68),
    );
    if queue.tracks.len() > 1 {
        let order = context_menu(
            &response,
            &[
                index
                    .checked_sub(1)
                    .map(|to| ("上移", QueueAction::Reorder(index, to))),
                (index + 1 < queue.tracks.len())
                    .then_some(("下移", QueueAction::Reorder(index, index + 1))),
            ],
            &[],
        );
        if order.is_some() {
            return order;
        }
    }
    action
}

impl App {
    fn clear_queue(&mut self, ctx: &Context) {
        self.queue_open = false;
        if self.player.playing() || self.fetching.is_some() {
            self.toggle();
        }
        let delay = if ctx.style().animation_time > 0. {
            0.3
        } else {
            0.
        };
        let pending = PendingClear {
            at: ctx.input(|i| i.time) + delay,
            generation: self.play_seq,
            count: self.profile.queue.tracks.len(),
            mode: self.profile.queue.mode,
        };
        ctx.data_mut(|d| d.insert_temp(clear_id(), pending));
        ctx.request_repaint_after(Duration::from_secs_f64(delay));
    }

    // 保留旧内容直到收起动画结束。期间用户重新打开、切歌、播放或插入歌曲则撤销清空。
    pub(super) fn finish_queue_clear(&mut self, ctx: &Context) {
        let Some(pending) = ctx.data(|d| d.get_temp::<PendingClear>(clear_id())) else {
            return;
        };
        let cancelled = self.queue_open
            || self.play_seq != pending.generation
            || self.player.playing()
            || self.profile.queue.tracks.len() != pending.count
            || self.profile.queue.mode != pending.mode;
        let remaining = pending.at - ctx.input(|i| i.time);
        if !cancelled && remaining > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            return;
        }
        ctx.data_mut(|d| d.remove::<PendingClear>(clear_id()));
        if !cancelled {
            self.profile.queue.replace(Vec::new(), 0);
            self.load_track(false, 0, false);
            ctx.send_viewport_cmd(ViewportCommand::Title("Hydrogen Music".into()));
        }
    }

    pub(super) fn queue_view(&mut self, ui: &mut Ui) {
        list_style(ui);
        let len = self.profile.queue.tracks.len();
        let (_, header) = ui.allocate_space(vec2(ui.available_width(), 52.5));
        let title = ui.painter().text(
            header.min + vec2(12., 24.),
            Align2::LEFT_CENTER,
            "当前播放",
            FontId::proportional(16.),
            INK,
        );
        ui.painter().text(
            title.right_center() + vec2(4., 1.),
            Align2::LEFT_CENTER,
            format!("({len})"),
            FontId::proportional(12.),
            Color32::from_gray(118),
        );
        let trash = header.right_top() + vec2(-22., 24.);
        let locate = queue_button(ui, trash - vec2(34., 0.), icons::CROSSHAIR, "定位当前播放");
        if queue_button(ui, trash, icons::TRASH, "清空队列") {
            self.clear_queue(ui.ctx());
        }
        let pad = header.width() * 0.04;
        ui.painter().hline(
            header.left() + pad..=header.right() - pad,
            header.bottom() - 8.25,
            Stroke::new(0.5_f32, INK),
        );
        let queue = &self.profile.queue;
        let mut action = None;
        ScrollArea::vertical()
            .id_salt("now-playing")
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .scroll_source(
                egui::scroll_area::ScrollSource::SCROLL_BAR
                    | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
            )
            .show_rows(ui, QUEUE_ROW, len, |ui, rows| {
                if locate {
                    // show_rows 的坐标原点是首个可见行，而不是队首。
                    let offset = (queue.index as f32 - rows.start as f32) * QUEUE_ROW;
                    let target = Rect::from_min_size(
                        ui.max_rect().min + vec2(0., offset),
                        vec2(ui.available_width(), QUEUE_ROW),
                    );
                    ui.scroll_to_rect(target, Some(egui::Align::Min));
                }
                for i in rows {
                    if let Some(event) = ui
                        .push_id((i, &queue.tracks[i].id), |ui| queue_row(ui, queue, i))
                        .inner
                    {
                        action = Some(event);
                    }
                }
            });
        match action {
            Some(QueueAction::Play(i)) => {
                self.profile.queue.select(i);
                self.load_track(true, 0, true);
            }
            Some(QueueAction::Remove(_)) if len == 1 => self.clear_queue(ui.ctx()),
            Some(QueueAction::Remove(i)) => {
                let current = self.profile.queue.index == i;
                self.profile.queue.remove(i);
                if current {
                    self.load_track(self.player.playing(), 0, true);
                } else {
                    self.changed();
                }
                self.share_queue();
            }
            Some(QueueAction::Reorder(from, to)) => {
                self.profile.queue.move_track(from, to);
                self.changed();
                self.share_queue();
            }
            Some(QueueAction::Artist(i, a)) => {
                self.artist_from_track(&self.profile.queue.tracks[i].clone(), a)
            }
            None => (),
        }
    }
}
