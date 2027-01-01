use super::{lists::Source, theme::*, *};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use egui_phosphor::regular as icons;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, PartialEq)]
pub(super) struct Selection {
    tab: usize,
    sub: usize,
    view: usize,
    group: Option<String>,
}

struct Group {
    name: String,
    count: usize,
    first: usize,
}

struct Folder {
    path: PathBuf,
    depth: usize,
    has_children: bool,
}

#[derive(Default)]
struct Tree {
    folders: Vec<Folder>,
    expanded: HashSet<PathBuf>,
    visible: Vec<usize>,
    // 展开/折叠时保留子行直到退场完毕，不在每帧重建目录树。
    transition: Option<(usize, bool, f64)>,
}

impl Tree {
    fn new(dirs: &BTreeSet<PathBuf>, roots: &[PathBuf]) -> Self {
        let mut tree = Self::default();
        for path in dirs {
            let Some(depth) = roots
                .iter()
                .filter_map(|r| path.strip_prefix(r).ok())
                .map(|p| p.components().count())
                .max()
            else {
                continue;
            };
            if let Some(prev) = tree.folders.last_mut() {
                prev.has_children = depth > prev.depth;
            }
            tree.folders.push(Folder {
                path: path.clone(),
                depth,
                has_children: false,
            });
        }
        tree.expand_visible();
        tree
    }

    fn expand_visible(&mut self) {
        self.visible.clear();
        let mut max_depth = 0;
        for (i, folder) in self.folders.iter().enumerate() {
            if folder.depth > max_depth {
                continue;
            }
            self.visible.push(i);
            max_depth = folder.depth + usize::from(self.expanded.contains(&folder.path));
        }
    }

    fn reveal(&mut self, path: &Path) {
        self.finish_transition();
        let mut changed = false;
        for parent in path.ancestors().skip(1) {
            if self
                .folders
                .binary_search_by(|f| f.path.as_path().cmp(parent))
                .is_err()
            {
                break;
            }
            if !self.expanded.contains(parent) {
                self.expanded.insert(parent.to_owned());
                changed = true;
            }
        }
        if changed {
            self.expand_visible();
        }
    }

    fn toggle(&mut self, index: usize, now: f64) {
        self.finish_transition();
        let path = &self.folders[index].path;
        let opening = !self.expanded.contains(path);
        if opening {
            self.expanded.insert(path.clone());
            self.expand_visible();
        }
        self.transition = Some((index, opening, now));
    }

    fn finish_transition(&mut self) {
        if let Some((index, false, _)) = self.transition.take() {
            self.expanded.remove(&self.folders[index].path);
            self.expand_visible();
        }
    }

    fn retain_expansion(&mut self, old: &mut Self) {
        old.finish_transition();
        self.expanded = std::mem::take(&mut old.expanded);
        self.expanded
            .retain(|path| self.folders.binary_search_by(|f| f.path.cmp(path)).is_ok());
        self.expand_visible();
    }
}

struct SelectionRows {
    source: Source,
    view: usize,
    group: Option<String>,
    query: String,
    indices: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Index {
    folders: Tree,
    downloads: Tree,
    download: Option<PathBuf>,
    download_only: HashSet<usize>,
    albums: Vec<Group>,
    artists: Vec<Group>,
    filtered: Option<SelectionRows>,
    cover_index: Option<usize>,
    cover: Option<egui::TextureHandle>,
}

fn album(track: &Track) -> &str {
    if track.album.is_empty() {
        "其他"
    } else {
        &track.album
    }
}
fn artists(track: &Track) -> impl Iterator<Item = &str> {
    track
        .artists
        .iter()
        .flat_map(|name| name.split(", "))
        .chain(track.artists.is_empty().then_some("其他"))
}
fn group_list<'a>(entries: impl Iterator<Item = (usize, &'a str)>) -> Vec<Group> {
    let mut groups = BTreeMap::new();
    for (i, name) in entries {
        let (_, last, count) = groups.entry(name).or_insert((i, usize::MAX, 0));
        if *last != i {
            *last = i;
            *count += 1;
        }
    }
    groups
        .into_iter()
        .map(|(name, (first, _, count))| Group {
            name: name.into(),
            first,
            count,
        })
        .collect()
}

// 扫描线程一次保留目录节点（包括空目录），不从曲目反推树，也不在渲染时访问文件系统。
pub(super) fn scan(
    mut roots: Vec<PathBuf>,
    download: Option<PathBuf>,
    progress: impl FnMut(usize) -> bool,
) -> Result<(Vec<Track>, Index)> {
    let download = download.and_then(|path| path.canonicalize().ok());
    let mut dirs = BTreeSet::new();
    let local_len = roots.len();
    if let Some(path) = &download {
        roots.push(path.clone());
    }
    let tracks = library::scan_with_folders(&roots, progress, |path| {
        dirs.insert(path);
    })?;
    let local_roots = roots[..local_len]
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .filter(|p| dirs.contains(p))
        .collect::<Vec<_>>();
    // 下载目录可能和本地根目录重叠。只扫一份文件，两个入口各自筛选成员。
    let mut download_only = HashSet::new();
    if let Some(dir) = &download {
        if !local_roots.iter().any(|root| dir.starts_with(root)) {
            for (i, track) in tracks.iter().enumerate() {
                if track.path.as_ref().is_some_and(|path| {
                    path.starts_with(dir) && !local_roots.iter().any(|root| path.starts_with(root))
                }) {
                    download_only.insert(i);
                }
            }
        }
    }
    let local = tracks
        .iter()
        .enumerate()
        .filter(|(i, _)| !download_only.contains(i));
    let index = Index {
        folders: Tree::new(&dirs, &local_roots),
        downloads: Tree::new(&dirs, download.as_slice()),
        download,
        albums: group_list(local.clone().map(|(i, s)| (i, album(s)))),
        artists: group_list(local.flat_map(|(i, s)| artists(s).map(move |a| (i, a)))),
        download_only,
        ..Default::default()
    };
    Ok((tracks, index))
}

impl Index {
    pub(super) fn empty(&self, total: usize) -> bool {
        total == self.download_only.len()
    }

    fn group(&self, view: usize, label: &str) -> Option<&Group> {
        let groups = match view {
            1 => &self.albums,
            2 => &self.artists,
            _ => return None,
        };
        groups
            .binary_search_by(|g| g.name.as_str().cmp(label))
            .ok()
            .map(|i| &groups[i])
    }

    fn contains(&self, downloaded: bool, view: usize, label: &str) -> bool {
        if downloaded || view == 3 {
            let tree = if downloaded {
                &self.downloads
            } else {
                &self.folders
            };
            tree.folders
                .binary_search_by(|f| f.path.as_path().cmp(Path::new(label)))
                .is_ok()
        } else {
            self.group(view, label).is_some()
        }
    }

    pub(super) fn filter(
        &mut self,
        songs: &[Track],
        source: Source,
        view: usize,
        group: Option<&str>,
        query: &str,
    ) {
        if group.is_none()
            && query.is_empty()
            && source == Source::Library
            && self.download_only.is_empty()
        {
            self.filtered = None;
            return;
        }
        let valid = self.filtered.as_ref().is_some_and(|r| {
            r.view == view && r.source == source && r.query == query && r.group.as_deref() == group
        });
        if !valid {
            let mut indices = self.filtered.take().map(|r| r.indices).unwrap_or_default();
            indices.clear();
            let search = query.to_lowercase();
            let folder = if source == Source::Downloaded {
                group.map(Path::new).or(self.download.as_deref())
            } else {
                group.filter(|_| view == 3).map(Path::new)
            };
            for (i, song) in songs.iter().enumerate() {
                if source == Source::Library && self.download_only.contains(&i) {
                    continue;
                }
                let visible = if let Some(dir) = folder {
                    song.path.as_ref().is_some_and(|p| p.starts_with(dir))
                } else if source == Source::Downloaded {
                    false
                } else if let Some(label) = group {
                    match view {
                        1 => album(song) == label,
                        2 => artists(song).any(|artist| artist == label),
                        _ => false,
                    }
                } else {
                    true
                };
                if visible && (search.is_empty() || library::matches_query(song, &search)) {
                    indices.push(i);
                }
            }
            self.filtered = Some(SelectionRows {
                source,
                view,
                group: group.map(String::from),
                query: query.into(),
                indices,
            });
        }
    }

    pub(super) fn rows(&self) -> Option<&[usize]> {
        self.filtered.as_ref().map(|r| r.indices.as_slice())
    }
}

fn folder_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|base| base.to_str())
        .or_else(|| path.to_str())
        .unwrap_or("未知目录")
}

impl App {
    pub(super) fn local_selection(&self) -> Option<Selection> {
        (matches!(self.page, Page::Library | Page::Downloads | Page::Detail)
            || self.page == Page::Home && !self.profile.navigation[0])
            .then(|| Selection {
                tab: self.shelf.tab,
                sub: self.shelf.sub,
                view: self.library_view,
                group: self.group.clone(),
            })
    }

    pub(super) fn restore_local(&mut self, selection: Selection) {
        if selection.tab < 2
            && self.account.uid != 0
            && (self.shelf.tab != selection.tab || self.shelf.sub != selection.sub)
        {
            self.load_shelf(if selection.tab == 0 {
                0
            } else {
                selection.sub + 1
            });
        }
        self.shelf.tab = selection.tab;
        self.shelf.sub = selection.sub;
        self.library_view = selection.view;
        self.shelf.tabs[selection.tab] = if selection.tab == 3 {
            if selection.view <= 2 {
                selection.view
            } else {
                0
            }
        } else {
            selection.sub
        };
        self.group = selection.group.filter(|group| {
            self.local
                .contains(selection.tab == 2, selection.view, group)
        });
        if let Some(group) = self.group.as_deref() {
            if selection.tab == 2 {
                self.local.downloads.reveal(Path::new(group));
            } else if selection.view == 3 {
                self.local.folders.reveal(Path::new(group));
            }
        }
    }

    pub(super) fn select_local(&mut self, downloaded: bool, view: usize, group: Option<String>) {
        let page = if downloaded {
            Page::Downloads
        } else {
            Page::Library
        };
        let selection = Selection {
            tab: if downloaded { 2 } else { 3 },
            sub: if downloaded { view } else { 0 },
            view: if downloaded { 0 } else { view },
            group,
        };
        if self.page != page || self.local_selection().as_ref() != Some(&selection) {
            self.push_page(page);
            self.filter.clear();
            self.restore_local(selection);
        }
    }

    pub(super) fn replace_local_index(&mut self, mut next: Index) {
        next.folders.retain_expansion(&mut self.local.folders);
        next.downloads.retain_expansion(&mut self.local.downloads);
        self.local = next;
        if self.group.as_deref().is_some_and(|label| {
            !self
                .local
                .contains(self.shelf.tab == 2, self.library_view, label)
        }) {
            self.group = None;
        }
    }

    pub(super) fn local_refresh(&mut self, ui: &mut Ui) {
        let rect = Rect::from_min_size(
            pos2(
                ui.max_rect().right() - 21.,
                ui.next_widget_position().y - 22.,
            ),
            Vec2::splat(20.),
        );
        if reload(ui, rect, self.scanning) {
            let downloaded = self.shelf.tab == 2;
            self.select_local(
                downloaded,
                if downloaded { 1 } else { self.shelf.tabs[3] },
                None,
            );
            self.filter.clear();
            self.scan();
        }
    }

    pub(super) fn local_sidebar(&mut self, ui: &mut Ui) {
        let tab = if self.library_view >= 3 {
            0
        } else {
            self.library_view
        };
        if let Some(view) = views::tab_row(ui, &["全部", "专辑", "歌手"], tab, false) {
            if self.page == Page::Detail {
                self.shelf.tabs[3] = view;
                self.library_view = view;
            } else {
                self.select_local(false, view, None);
            }
            return;
        }
        if !self.profile.roots.is_empty() {
            self.local_refresh(ui);
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if icon(ui, icons::FOLDER_OPEN, "添加音乐文件夹", 17.).clicked() {
                self.pick_folder();
            }
            if icon(ui, icons::MUSIC_NOTES, "打开音乐文件", 17.).clicked() {
                self.pick_files();
            }
            if icon(ui, icons::VIDEO, "音乐视频", 17.).clicked() {
                self.open_video(0, String::new());
            }
            if self.scanning {
                ui.weak(format!("{} 首", self.scanned));
            }
        });
        if self.profile.roots.is_empty() {
            self.folder_settings(ui, "去设置扫描地址");
        }
        if tab == 0 {
            ui.horizontal(|ui| {
                for (v, label) in [(0, "全部音乐"), (4, "本地喜欢"), (5, "最近播放")] {
                    let (r, resp) = ui.allocate_exact_size(vec2(80., 28.), Sense::click());
                    views::selection_wipe(
                        ui,
                        &resp,
                        self.library_view == v && self.page != Page::Detail,
                    );
                    label_at(
                        ui,
                        r,
                        label,
                        13.,
                        if self.library_view == v { INK } else { MUTED },
                        Align2::CENTER_CENTER,
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.select_local(false, v, None);
                    }
                }
            });
            self.folder_list(ui, false);
            return;
        }
        let groups = if tab == 1 {
            &self.local.albums
        } else {
            &self.local.artists
        };
        let glyph = if tab == 1 { icons::DISC } else { icons::USER };
        let mut selected = None;
        lists::list_style(ui);
        ScrollArea::vertical().id_salt(("groups", tab)).show_rows(
            ui,
            66.,
            groups.len(),
            |ui, rows| {
                for i in rows {
                    let group = &groups[i];
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 66.), Sense::click());
                    views::selection_wipe(
                        ui,
                        &resp,
                        self.page != Page::Detail && self.group.as_ref() == Some(&group.name),
                    );
                    ui.painter().text(
                        r.left_center() + vec2(33., 0.),
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(40.),
                        INK,
                    );
                    let meta = Rect::from_min_max(r.min + vec2(68., 14.), r.max - vec2(8., 14.));
                    label_at(ui, meta, &group.name, 15., INK, Align2::LEFT_TOP);
                    label_at(
                        ui,
                        meta,
                        &format!("{}首", group.count),
                        11.,
                        MUTED,
                        Align2::LEFT_BOTTOM,
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        selected = Some(group.name.clone());
                    }
                }
            },
        );
        if let Some(name) = selected {
            self.select_local(false, tab, Some(name));
        }
    }

    pub(super) fn folder_list(&mut self, ui: &mut Ui, downloaded: bool) {
        let tree = if downloaded {
            &mut self.local.downloads
        } else {
            &mut self.local.folders
        };
        let mut toggle = None;
        let mut selected = None;
        let now = ui.input(|i| i.time);
        if tree
            .transition
            .is_some_and(|(_, _, start)| now - start >= 0.1 || ui.style().animation_time <= 0.)
        {
            tree.finish_transition();
        }
        if tree.transition.is_some() {
            ui.ctx().request_repaint();
        }
        lists::list_style(ui);
        ScrollArea::vertical()
            .id_salt(("folders", downloaded))
            .show_rows(ui, 46., tree.visible.len(), |ui, rows| {
                for row in rows {
                    let index = tree.visible[row];
                    let folder = &tree.folders[index];
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 46.));
                    let active = self.page != Page::Detail
                        && folder
                            .path
                            .to_str()
                            .is_some_and(|name| self.group.as_deref() == Some(name));
                    let depth = (folder.depth as f32 * 8.).min(70.);
                    let rect = rect.shrink2(vec2(depth, 0.));
                    let id = ui.id().with(index);
                    let mut line = region(ui, rect, id);
                    let mut alpha = 1.;
                    let mut expanded = tree.expanded.contains(&folder.path);
                    if let Some((parent, open, start)) = tree.transition {
                        if parent == index {
                            expanded = open;
                        } else if folder.path.starts_with(&tree.folders[parent].path) {
                            let t = motion::css(((now - start) * 10.) as f32);
                            alpha = if open { t } else { 1. - t };
                        }
                    }
                    motion::zoom(&mut line, rect, 0.95 + 0.05 * alpha, alpha, rect, |ui| {
                        let mut target = rect;
                        if folder.has_children {
                            target.max.x -= 35.;
                            let btn = Rect::from_min_max(target.right_top(), rect.max);
                            let r = hit(ui, btn, if expanded { "收起" } else { "展开" });
                            let turn =
                                ui.ctx()
                                    .animate_bool_with_time(id.with("angle"), expanded, 0.2);
                            let rot = egui::emath::Rot2::from_angle(turn * std::f32::consts::PI);
                            let center = btn.center();
                            let points = [vec2(-5., -2.5), vec2(0., 2.5), vec2(5., -2.5)];
                            ui.painter().add(egui::Shape::line(
                                points.map(|v| center + rot * v).into(),
                                Stroke::new(1_f32, if r.hovered() { INK } else { MUTED }),
                            ));
                            if r.clicked() {
                                toggle = Some(index);
                            }
                        }
                        let resp = hit(ui, target, &folder.path.to_string_lossy());
                        let shade = ui.ctx().animate_bool_with_time(
                            id.with("shade"),
                            resp.hovered() || expanded,
                            0.1,
                        );
                        if active {
                            ui.painter()
                                .rect_filled(rect, 0., Color32::from_black_alpha(13));
                            ui.painter().rect_stroke(
                                rect,
                                0.,
                                Stroke::new(0.5_f32, INK),
                                StrokeKind::Inside,
                            );
                        } else if shade > 0. {
                            ui.painter().rect_filled(
                                rect,
                                0.,
                                Color32::from_black_alpha((shade * 5.) as u8),
                            );
                        }
                        let root = folder.depth == 0;
                        ui.painter().text(
                            rect.left_center() + vec2(if root { 23. } else { 20.5 }, 0.),
                            Align2::CENTER_CENTER,
                            icons::FOLDER,
                            FontId::proportional(if root { 30. } else { 25. }),
                            INK,
                        );
                        label_at(
                            ui,
                            Rect::from_min_max(
                                rect.min + vec2(if root { 48. } else { 43. }, 0.),
                                target.max,
                            ),
                            folder_name(&folder.path),
                            if root { 14. } else { 13. },
                            INK,
                            Align2::LEFT_CENTER,
                        );
                        if resp.clicked() {
                            selected = Some(folder.path.to_string_lossy().into_owned());
                        }
                    });
                }
            });
        if let Some(index) = toggle {
            tree.toggle(index, now);
            ui.ctx().request_repaint();
        }
        if let Some(path) = selected {
            self.select_local(downloaded, if downloaded { 1 } else { 3 }, Some(path));
        }
    }

    fn update_group_cover(&mut self) {
        let first = self
            .group
            .as_deref()
            .and_then(|name| self.local.group(self.library_view, name))
            .map(|group| group.first);
        if self.local.cover_index == first {
            return;
        }
        self.local.cover_index = first;
        self.local.cover = None;
        let Some(index) = first else { return };
        let track = &self.library[index];
        if self
            .profile
            .queue
            .current()
            .is_some_and(|song| song.id == track.id)
            && self.artwork.is_some()
        {
            self.local.cover.clone_from(&self.artwork);
            return;
        }
        let Some(path) = track.path.clone() else {
            return;
        };
        let track_id = track.id.clone();
        self.task(
            async move {
                tokio::task::spawn_blocking(move || {
                    library::cover(&path)
                        .map(|photo| photo.and_then(|(_, data)| playback::thumbnail(&data)))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            move |app, result| {
                if app.local.cover_index == first
                    && app
                        .library
                        .get(index)
                        .is_some_and(|track| track.id == track_id)
                {
                    if let Ok(Some(image)) = result {
                        app.local.cover = Some(app.ctx.load_texture(
                            "group-cover",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            },
        );
    }

    pub(super) fn local_header(&mut self, ui: &mut Ui, title: &str) {
        self.update_group_cover();
        let page = self.page;
        self.history_buttons(ui);
        if self.page != page {
            return;
        }
        let group = self.group.as_deref();
        let name = match group {
            Some(path) if self.library_view == 3 || self.shelf.tab == 2 => {
                folder_name(Path::new(path))
            }
            Some(label) => label,
            None => title,
        };
        let side = 150.;
        let (_, head) = ui.allocate_space(vec2(ui.available_width(), side + 39.));
        let cover =
            Rect::from_center_size(head.center_top() + vec2(0., side * 0.5), Vec2::splat(side));
        if let Some(art) = &self.local.cover {
            ui.painter().add(
                egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 6,
                    spread: 1,
                    color: Color32::from_black_alpha(8),
                }
                .as_shape(cover, 0),
            );
            egui::Image::new(art)
                .fit_to_exact_size(cover.size())
                .paint_at(ui, cover);
        } else {
            let glyph = match self.library_view {
                1 => icons::DISC,
                2 => icons::USER,
                4 => icons::HEART,
                5 => icons::CLOCK,
                _ => icons::FOLDER,
            };
            ui.painter().text(
                cover.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(side),
                INK,
            );
        }
        label_at(
            ui,
            Rect::from_min_max(head.min + vec2(0., side), head.max),
            name,
            20.,
            INK,
            Align2::CENTER_CENTER,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_include_descendants_and_do_not_mix_same_named_siblings_or_downloads() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        for path in ["a/shared/empty", "b/shared", "downloads/disc"] {
            std::fs::create_dir_all(base.join(path)).unwrap();
        }
        let a = base.join("a");
        let downloads = base.join("downloads");
        let (_, mut ix) = scan(
            vec![a.clone(), base.join("b")],
            Some(downloads.clone()),
            |_| true,
        )
        .unwrap();
        assert_eq!(ix.folders.visible.len(), 2);
        ix.folders.expanded.insert(a.clone());
        ix.folders.expand_visible();
        assert_eq!(ix.folders.visible.len(), 3);
        assert!(ix.contains(false, 3, a.join("shared/empty").to_str().unwrap()));
        let songs = [
            "a/shared/song.flac",
            "b/shared/song.flac",
            "downloads/disc/song.flac",
        ]
        .map(|path| Track {
            path: Some(base.join(path)),
            title: "清晨".into(),
            artists: vec!["Hydrogen".into()],
            ..Default::default()
        });
        ix.filter(&songs, Source::Library, 3, a.to_str(), "清晨 HYDROGEN");
        assert_eq!(ix.rows(), Some([0].as_slice()));
        ix.download_only.insert(2);
        ix.filter(&songs, Source::Library, 0, None, "");
        assert_eq!(ix.rows(), Some([0, 1].as_slice()));
        ix.filter(&songs, Source::Downloaded, 0, None, "");
        assert_eq!(ix.rows(), Some([2].as_slice()));
        ix.filter(
            &songs,
            Source::Library,
            3,
            base.join("b/shared").to_str(),
            "",
        );
        assert_eq!(ix.rows(), Some([1].as_slice()));
        ix.filter(&songs, Source::Library, 3, a.to_str(), "不同");
        assert_eq!(ix.rows(), Some([].as_slice()));
    }

    #[test]
    fn restoring_a_folder_reopens_only_its_ancestors_after_collapse() {
        let root = PathBuf::from("Music");
        let group = root.join("A");
        let track_folder = group.join("live");
        let sibling = root.join("B");
        let dirs = BTreeSet::from([
            root.clone(),
            group,
            track_folder.clone(),
            sibling.clone(),
            sibling.join("live"),
        ]);
        let mut tree = Tree::new(&dirs, &[root]);
        tree.reveal(&track_folder);
        assert_eq!(tree.visible, [0, 1, 2, 3]);
        tree.toggle(0, 0.);
        tree.finish_transition();
        assert_eq!(tree.visible, [0]);
        tree.reveal(&track_folder);
        assert_eq!(tree.visible, [0, 1, 2, 3]);
    }

    #[test]
    fn multi_artist_groups_count_each_track_once_and_filter_by_exact_name() {
        let songs = ["甲, 乙", "甲", "甲乙"].map(|name| Track {
            artists: vec![name.into()],
            ..Default::default()
        });
        let mut ix = Index {
            artists: group_list(
                songs
                    .iter()
                    .enumerate()
                    .flat_map(|(i, song)| artists(song).map(move |a| (i, a))),
            ),
            ..Default::default()
        };
        assert_eq!(ix.group(2, "甲").unwrap().count, 2);
        ix.filter(&songs, Source::Library, 2, Some("乙"), "");
        assert_eq!(ix.rows(), Some([0].as_slice()));
    }

    #[tokio::test]
    async fn restored_album_keeps_its_selection_and_search_after_artist_navigation() {
        let data = tempfile::tempdir().unwrap();
        let mut app = App::new(
            Context::default(),
            Handle::current(),
            data.path().to_owned(),
            Profile::default(),
            vec![],
            Integration::default(),
        );
        app.library = vec![Track {
            title: "晨星".into(),
            album: "初春".into(),
            artists: vec!["歌手甲".into()],
            ..Default::default()
        }];
        app.local.albums = group_list([(0, "初春")].into_iter());
        app.local.artists = group_list([(0, "歌手甲")].into_iter());
        app.select_local(false, 1, Some("初春".into()));
        app.filter = "晨星".into();
        app.select_local(false, 2, Some("歌手甲".into()));
        app.go_back();
        assert_eq!(app.group.as_deref(), Some("初春"));
        assert_eq!(app.filter, "晨星");
        app.go_forward();
        assert_eq!(app.group.as_deref(), Some("歌手甲"));
        assert!(app.filter.is_empty());
    }
}
