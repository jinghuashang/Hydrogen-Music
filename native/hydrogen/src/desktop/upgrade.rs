use super::*;
use egui::{vec2, Align2, Color32, FontId, Rect, RichText, Ui};
use theme::*;

#[derive(Default)]
pub(super) struct Upgrade {
    start: f64,
    closing: Option<f64>,
    received: Arc<AtomicU64>,
    job: Option<tokio::task::AbortHandle>,
    saved: Option<PathBuf>,
    error: String,
    launching: bool,
}

impl App {
    pub(super) fn log(&self, event: &'static str, detail: &str) {
        if !self.profile.log_to_file {
            return;
        }
        // 仅记录固定事件名、页面和结果。不记录请求体、凭据、歌曲名、路径或网络错误详情。
        let dir = self.dir.join("logs");
        let now = chrono::Local::now();
        let entry = format!("{} [{event}] {detail}\n", now.format("%H:%M:%S"));
        self.handle.spawn_blocking(move || {
            use std::io::Write;
            let write = || -> std::io::Result<()> {
                std::fs::create_dir_all(&dir)?;
                std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(dir.join(format!("{}.log", now.format("%Y-%m-%d"))))?
                    .write_all(entry.as_bytes())
            };
            if let Err(e) = write() {
                eprintln!("日志写入失败：{e}");
            }
        });
    }

    pub(super) fn open_log_folder(&mut self) {
        let folder = self.dir.join("logs");
        self.task(
            async move {
                tokio::task::spawn_blocking(move || {
                    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    lists::show_directory(&folder)
                })
                .await
                .map_err(|e| e.to_string())?
            },
            |app, result| {
                if let Err(error) = result {
                    app.notify(error);
                }
            },
        );
    }

    pub(super) fn test_update_mirror(&mut self) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.mirror_results.clear();
        self.task(updates::measure_mirrors(), |app, result| {
            app.checking = false;
            match result {
                Ok(list) => {
                    if let Some((host, ms)) = list.first() {
                        app.notify(format!("最快镜像站: {host} ({ms}ms)"));
                    } else {
                        app.notify("所有镜像站测试失败");
                    }
                    app.mirror_results = list;
                }
                Err(_) => app.notify("测试镜像站失败"),
            }
        });
    }

    pub(super) fn check_updates_at_launch(&mut self) {
        self.begin_check(true);
    }
    pub(super) fn check_updates(&mut self) {
        self.begin_check(false);
    }

    fn begin_check(&mut self, automatic: bool) {
        if self.checking || self.update.is_some() {
            return;
        }
        self.checking = true;
        let preview = self.profile.preview_updates;
        self.task(updates::check(preview), move |app, result| {
            app.checking = false;
            if app.profile.preview_updates != preview || automatic && !app.profile.auto_update {
                return;
            }
            match result {
                Ok(release) if release.newer => {
                    app.log("更新", "发现新版本");
                    let download = automatic && cfg!(windows) && release.asset.is_some();
                    app.update = Some(release);
                    app.upgrade = Upgrade {
                        start: app.ctx.input(|i| i.time),
                        ..Default::default()
                    };
                    if download {
                        app.start_update();
                    }
                }
                Ok(_) => {
                    if !automatic {
                        app.notify("已是最新版本");
                    }
                }
                Err(e) => {
                    app.log("更新", "检查失败");
                    if !automatic {
                        app.notify(e);
                    }
                }
            }
        });
    }

    fn start_update(&mut self) {
        let Some(release) = &self.update else {
            return;
        };
        let Some(asset) = release.asset.clone() else {
            self.ctx.open_url(egui::OpenUrl::new_tab(&release.page));
            self.upgrade.closing = Some(self.ctx.input(|i| i.time));
            return;
        };
        if self.upgrade.job.is_some() {
            return;
        }
        self.upgrade.error.clear();
        let start = self.upgrade.start;
        if let Some(path) = self.upgrade.saved.clone() {
            self.upgrade.launching = true;
            self.upgrade.job = Some(self.task(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let _verified = updates::verified(&path, &asset)?;
                        #[cfg(windows)]
                        {
                            std::process::Command::new(path)
                                .spawn()
                                .map_err(|_| "无法启动新版本".to_string())?;
                            Ok(())
                        }
                        #[cfg(not(windows))]
                        {
                            lists::show_directory(path.parent().ok_or("更新目录无效")?)
                        }
                    })
                    .await
                    .map_err(|e| e.to_string())?
                },
                move |app, result| {
                    app.upgrade.job = None;
                    app.upgrade.launching = false;
                    match result {
                        Ok(()) if cfg!(windows) => app.control(Action::Quit),
                        Ok(()) => app.update = None,
                        Err(e) => app.upgrade.error = e,
                    }
                },
            ));
            return;
        }
        let dir = self.dir.join("updates").join(&release.version);
        let use_mirror = self.profile.update_source == "githubMirror";
        let auto = use_mirror && self.profile.auto_mirror;
        let manual = if use_mirror {
            &self.profile.github_mirror
        } else {
            &self.profile.update_proxy
        }
        .trim()
        .to_owned();
        let received = Arc::new(AtomicU64::new(0));
        self.upgrade.received = received.clone();
        self.upgrade.job = Some(self.task(
            async move {
                let mirror = if auto {
                    updates::measure_mirrors()
                        .await?
                        .first()
                        .map(|(name, _)| format!("https://{name}/"))
                        .unwrap_or_default()
                } else {
                    manual
                };
                updates::download(asset, dir, mirror, received).await
            },
            move |app, result| {
                if app.upgrade.start != start || app.upgrade.closing.is_some() {
                    return;
                }
                app.upgrade.job = None;
                match result {
                    Ok(path) => app.upgrade.saved = Some(path),
                    Err(e) => app.upgrade.error = e,
                }
            },
        ));
    }

    pub(super) fn update_dialog(&mut self, ctx: &Context, now: f64) {
        let Some(release) = &self.update else {
            return;
        };
        let state = &self.upgrade;
        let leaving = state.closing.map(|at| (now - at) as f32);
        if leaving.is_some_and(|t| t >= 0.4) {
            self.upgrade = Default::default();
            self.update = None;
            return;
        }
        let mut accept = false;
        let mut ignore = false;
        let close = dialogs::modal(
            ctx,
            "update",
            vec2(420., 320.),
            (now - state.start) as f32,
            leaving,
            |ui, rect| {
                let inner = rect.shrink2(vec2(24., 20.));
                ui.painter().text(
                    inner.min,
                    Align2::LEFT_TOP,
                    egui_phosphor::regular::WARNING_CIRCLE,
                    FontId::proportional(24.),
                    Color32::LIGHT_GRAY,
                );
                ui.painter().text(
                    inner.min + vec2(32., 0.),
                    Align2::LEFT_TOP,
                    "发现新版本",
                    FontId::proportional(16.),
                    Color32::WHITE,
                );
                ui.painter().text(
                    inner.min + vec2(0., 44.),
                    Align2::LEFT_CENTER,
                    "最新版本",
                    FontId::proportional(13.),
                    Color32::GRAY,
                );
                ui.painter().text(
                    inner.min + vec2(62., 44.),
                    Align2::LEFT_CENTER,
                    updates::display_version(&release.version),
                    digits(22.),
                    Color32::WHITE,
                );
                ui.painter().text(
                    inner.min + vec2(0., 69.),
                    Align2::LEFT_TOP,
                    "更新内容",
                    FontId::proportional(12.),
                    Color32::GRAY,
                );
                let url = Rect::from_min_size(inner.right_top() + vec2(-94., 64.), vec2(94., 22.));
                label_at(ui, url, "查看发布页面", 12., PAPER, Align2::RIGHT_CENTER);
                if hit(ui, url, "").clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(&release.page));
                }
                let body = Rect::from_min_max(inner.min + vec2(0., 90.), inner.max - vec2(0., 76.));
                notes(&mut region(ui, body, "notes"), &release.notes);
                let running = state.job.is_some();
                let ready = state.saved.is_some();
                let failed = !state.error.is_empty();
                let total = release.asset.as_ref().map_or(0, |a| a.size);
                let received = state.received.load(Ordering::Relaxed);
                let percent = if ready {
                    100
                } else {
                    received * 100 / total.max(1)
                };
                if running || failed || ready {
                    let bar = Rect::from_min_size(
                        inner.left_bottom() - vec2(0., 70.),
                        vec2(inner.width(), 4.),
                    );
                    ui.painter()
                        .rect_filled(bar, 0., Color32::from_white_alpha(38));
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar.min, vec2(bar.width() * percent as f32 * 0.01, 4.)),
                        0.,
                        Color32::LIGHT_GRAY,
                    );
                    if running {
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                }
                let message = if failed {
                    state.error.clone()
                } else if state.launching {
                    "正在启动新版本...".into()
                } else if ready {
                    "下载完成，已通过校验".into()
                } else if running {
                    format!(
                        "下载中 {percent}%    {:.1} / {:.1} MB",
                        received as f64 / 1048576.,
                        total as f64 / 1048576.
                    )
                } else if total == 0 {
                    "未提供当前平台的已校验 Rust 包，请查看发布页面".into()
                } else {
                    String::new()
                };
                label_at(
                    ui,
                    Rect::from_min_size(
                        inner.left_bottom() - vec2(0., 64.),
                        vec2(inner.width(), 22.),
                    ),
                    &message,
                    11.,
                    if failed {
                        Color32::LIGHT_RED
                    } else {
                        Color32::LIGHT_GRAY
                    },
                    Align2::RIGHT_CENTER,
                );
                let label = if state.launching {
                    "启动中..."
                } else if running {
                    "下载中..."
                } else if failed {
                    "重试"
                } else if ready && cfg!(windows) {
                    "启动新版"
                } else if ready {
                    "打开目录"
                } else if total == 0 {
                    "发布页"
                } else {
                    "更新"
                };
                let action = Rect::from_min_size(inner.max - vec2(108., 36.), vec2(108., 36.));
                let cancel = Rect::from_min_size(action.min - vec2(95., 0.), vec2(79., 36.));
                if state.launching {
                    ui.disable();
                }
                ignore = dialogs::button(ui, cancel, if failed { "关闭" } else { "忽略" }, 14.);
                if running {
                    ui.disable();
                }
                accept = dialogs::button(ui, action, label, 14.);
            },
        );
        if leaving.is_some() || state.launching {
            return;
        }
        if ignore || close {
            if let Some(job) = self.upgrade.job.take() {
                job.abort();
            }
            self.upgrade.closing = Some(now);
            ctx.request_repaint();
        } else if accept {
            self.start_update();
        }
    }
}

fn notes(ui: &mut Ui, text: &str) {
    ui.spacing_mut().item_spacing.y = 3.;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            if text.is_empty() {
                ui.label("暂无更新说明");
            }
            for row in text
                .lines()
                .map(str::trim)
                .filter(|r| !r.is_empty() && !r.to_ascii_lowercase().contains("full changelog"))
            {
                // 发布说明仅绘制文本，不解析 HTML；链接不在特权窗口内跳转。
                let header = row.starts_with('#');
                let line = row.trim_start_matches('#').trim();
                let rich = |s: &str| {
                    RichText::new(s)
                        .size(if header { 13. } else { 12. })
                        .color(if header {
                            Color32::WHITE
                        } else {
                            Color32::LIGHT_GRAY
                        })
                };
                if let Some((label, href)) = line
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(')'))
                    .and_then(|s| s.split_once("]("))
                    .filter(|(_, url)| url.starts_with("https://"))
                {
                    ui.hyperlink_to(rich(label), href);
                } else {
                    ui.label(rich(line));
                }
            }
        });
}
