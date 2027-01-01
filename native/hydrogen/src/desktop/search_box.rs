use super::*;
use eframe::{
    egui_glow::CallbackFn,
    glow::{self, HasContext},
};
use egui::{
    emath::GuiRounding, pos2, vec2, Align, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui,
};
use theme::*;
use tokio::sync::{Mutex, OnceCell};

type SearchResponse = Arc<OnceCell<(Instant, Arc<Value>)>>;

#[derive(Default)]
pub(super) struct SearchCache {
    entries: VecDeque<(Value, SearchResponse)>,
    // 同一类型的连搜保留 800ms 节流，不让一个慢请求挡住其余分类或缓存命中。
    last_start: [Arc<Mutex<Option<Instant>>>; 5],
}

impl SearchCache {
    fn fetch(
        &mut self,
        slot: usize,
        args: Value,
        work: impl Future<Output = Result<Value>> + Send + 'static,
    ) -> impl Future<Output = Result<Arc<Value>>> + Send + 'static {
        self.entries.retain(|(_, entry)| match entry.get() {
            Some((at, _)) => at.elapsed() < Duration::from_secs(30),
            None => Arc::strong_count(entry) > 1,
        });
        let entry = if let Some((_, entry)) = self.entries.iter().find(|(key, _)| *key == args) {
            Arc::clone(entry)
        } else {
            if self.entries.len() == 30 {
                self.entries.pop_front();
            }
            let entry = Arc::new(OnceCell::new());
            self.entries.push_back((args, Arc::clone(&entry)));
            entry
        };
        let lane = Arc::clone(&self.last_start[slot]);
        async move {
            let (_, value) = entry
                .get_or_try_init(|| async move {
                    {
                        let mut last = lane.lock().await;
                        if let Some(deadline) = last
                            .map(|at| at + Duration::from_millis(800))
                            .filter(|at| *at > Instant::now())
                        {
                            tokio::time::sleep_until(deadline.into()).await;
                        }
                        *last = Some(Instant::now());
                    }
                    let data = work.await?;
                    Ok::<_, String>((Instant::now(), Arc::new(data)))
                })
                .await?;
            Ok(Arc::clone(value))
        }
    }
}

#[derive(Default)]
pub(super) struct Preview {
    when: Option<Instant>,
    request: Option<Instant>,
    job: Option<tokio::task::AbortHandle>,
    songs: Vec<Track>,
    error: String,
    panel: Option<Rect>,
    backdrop: Option<egui::TextureHandle>,
    hovering: bool,
    dismissed: bool,
}

impl Preview {
    pub fn dismiss(&mut self) {
        self.dismissed = true;
        if let Some(job) = self.job.take() {
            job.abort();
        }
        self.when = None;
        self.request = None;
    }

    fn results(&mut self, result: Result<Arc<Value>>) {
        match result {
            Ok(data) => self.songs = crate::tracks(&data),
            Err(e) => self.error = e,
        }
    }
}

impl App {
    // 联想和整页共用同一请求；账号变更时丢弃整个缓存。
    pub(super) fn call_search(
        &mut self,
        slot: usize,
        args: Value,
        apply: impl FnOnce(&mut Self, Result<Arc<Value>>) + Send + 'static,
    ) -> tokio::task::AbortHandle {
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let epoch = self.account.epoch;
        let work = self.searches.fetch(slot, args.clone(), async move {
            api.call("/cloudsearch", args, &cookie).await
        });
        self.task(work, move |app, result| {
            if app.account.epoch == epoch {
                apply(app, result);
            }
        })
    }

    pub(super) fn search_box(&mut self, ui: &mut Ui, pos: Pos2, compact: bool) {
        let id = ui.id().with("search-input");
        let focused = ui.memory(|m| m.has_focus(id));
        let width = 130.
            + 30.
                * ui.ctx().animate_bool_with_time_and_easing(
                    id.with("expand"),
                    focused,
                    0.3,
                    |t| motion::ease(t, [0.24, 0.97, 0.59, 1.]),
                );
        let rect = Rect::from_min_size(pos, vec2(width, 20.));
        corners(ui, rect, 7., Stroke::new(2_f32, INK));
        marks(ui, rect.shrink(1.), 4., true);
        if self.search.is_empty() && !focused {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "SEARCH",
                geo(12.),
                INK,
            );
        }
        let input = ui.place(
            rect.shrink2(vec2(10., 0.)),
            egui::TextEdit::singleline(&mut self.search)
                .id(id)
                .frame(false)
                .margin(0)
                .font(FontId::proportional(12.))
                .horizontal_align(Align::Center)
                .desired_width(width - 20.),
        );
        let suggest = !self.search.trim().is_empty();
        let inside = ui.input(|i| {
            i.pointer.hover_pos().is_some_and(|p| {
                rect.expand(3.).contains(p)
                    || self.preview.panel.is_some_and(|panel| {
                        Rect::from_min_max(pos2(panel.left(), rect.bottom()), panel.max).contains(p)
                    })
            })
        });
        let entered = inside && !self.preview.hovering;
        self.preview.hovering = inside;
        if input.changed() || input.gained_focus() || entered {
            self.preview.dismissed = false;
            if input.changed()
                || (suggest && self.preview.songs.is_empty() && self.preview.request.is_none())
            {
                if let Some(job) = self.preview.job.take() {
                    job.abort();
                }
                self.preview.when = suggest.then(Instant::now);
                self.preview.request = None;
                self.preview.songs.clear();
                self.preview.error.clear();
            }
            if !suggest && self.home.latest.is_empty() && !self.home.pending[3] {
                self.refresh_home(3);
            }
        }
        if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if suggest {
                // 回车后结果页接手同一首屏请求，不能先在 dismiss 里把联想任务取消。
                if self.profile.search_limit == self.profile.page_size {
                    self.preview.job = None;
                }
                self.search();
            } else {
                self.notify("输入不能为空");
            }
            self.preview.dismiss();
        }
        if focused && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            input.surrender_focus();
            self.preview.dismiss();
        }
        let show = !self.preview.dismissed
            && (input.has_focus() || inside)
            && (suggest || !self.home.latest.is_empty());
        if show && suggest {
            if let Some(at) = self.preview.when {
                let delay = Duration::from_millis(300);
                if at.elapsed() >= delay {
                    self.preview.when = None;
                    self.preview.request = Some(at);
                    let args = json!({"keywords":self.search.trim(),"type":1,"offset":0,"limit":self.profile.search_limit});
                    self.preview.job = Some(self.call_search(0, args, move |app, r| {
                        if app.preview.request == Some(at) {
                            app.preview.request = None;
                            app.preview.job = None;
                            app.preview.results(r);
                        }
                    }));
                } else {
                    ui.ctx()
                        .request_repaint_after(delay.saturating_sub(at.elapsed()));
                }
            }
        }
        let progress = motion::css(
            ui.ctx()
                .animate_bool_with_time(id.with("assist"), show, 0.18),
        );
        if progress <= 0. {
            self.preview.panel = None;
            self.preview.backdrop = None;
            if self.preview.dismissed {
                self.preview.songs.clear();
            }
            return;
        }
        let list = if suggest {
            &self.preview.songs
        } else {
            &self.home.latest
        };
        let list = &list[..list.len().min(self.profile.search_limit)];
        let loading = self.preview.request.is_some() || self.preview.when.is_some();
        let width = if compact {
            340.
        } else if input.has_focus() {
            300.
        } else {
            280.
        };
        let x = if compact {
            rect.left()
        } else {
            rect.center().x - width * 0.5
        };
        let height = if list.is_empty() {
            42.
        } else {
            list.iter().map(suggestion_height).sum::<f32>().min(329.)
        };
        let bounds = Rect::from_min_size(
            pos2(x, rect.bottom() + 10. - 4. * (1. - progress)),
            vec2(width, 35. + height),
        );
        let mut selected = None;
        egui::Area::new(id.with("preview"))
            .order(egui::Order::Foreground)
            .movable(false)
            .fade_in(false)
            .interactable(show)
            .constrain(false)
            .fixed_pos(bounds.min)
            .default_size(bounds.size())
            .show(ui.ctx(), |ui| {
                ui.set_min_size(bounds.size());
                ui.multiply_opacity(progress);
                frost(ui, bounds, 12., &mut self.preview.backdrop);
                let body = preview_frame(
                    ui,
                    bounds,
                    if suggest { "SEARCH" } else { "RECOMMEND" },
                    list.len(),
                );
                if list.is_empty() {
                    let status = if loading {
                        "LOADING..."
                    } else if !self.preview.error.is_empty() {
                        &self.preview.error
                    } else if suggest {
                        "NO RESULT"
                    } else {
                        "NO RECOMMEND"
                    };
                    ui.painter().with_clip_rect(body).text(
                        body.center(),
                        Align2::CENTER_CENTER,
                        status,
                        digits(11.),
                        ACCENT,
                    );
                } else {
                    let mut rows = region(ui, body, "assist-body");
                    egui::ScrollArea::vertical()
                        .id_salt(("suggestions", self.search.as_str()))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(&mut rows, |ui| {
                            ui.shrink_clip_rect(body);
                            ui.spacing_mut().item_spacing.y = 0.;
                            for (i, song) in list.iter().enumerate() {
                                let disabled = suggest && !song.blocked_reason.is_empty();
                                if suggestion(ui, song, i, disabled) && show {
                                    selected = Some((i, disabled));
                                }
                            }
                        });
                }
            });
        self.preview.panel = show.then_some(bounds);
        if let Some((i, disabled)) = selected {
            if disabled {
                self.notify(list[i].blocked_reason.clone());
                return;
            }
            let song = list[i].clone();
            input.surrender_focus();
            self.preview.dismiss();
            self.play_immediately(song);
        }
    }
}

// 只在 GPU 上采样面板及其两倍模糊半径的外沿，不读回整窗。
pub(super) fn frost(ui: &Ui, rect: Rect, radius: f32, backdrop: &mut Option<egui::TextureHandle>) {
    let scale = ui.pixels_per_point();
    let sample = rect
        .expand(2. * radius)
        .intersect(ui.ctx().content_rect())
        .round_to_pixels(scale);
    let size = [
        (sample.width() * scale).round() as usize,
        (sample.height() * scale).round() as usize,
    ];
    if size.contains(&0) || ui.ctx().will_discard() {
        return;
    }
    if backdrop.as_ref().is_some_and(|tex| tex.size() != size) {
        *backdrop = None;
    }
    let texture = backdrop
        .get_or_insert_with(|| {
            ui.ctx().load_texture(
                "panel-backdrop",
                egui::ColorImage::filled(size, SKY),
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )
        })
        .id();
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.add(egui::PaintCallback {
        rect: sample,
        callback: Arc::new(CallbackFn::new(move |info, painter| {
            let Some(target) = painter.texture(texture) else {
                return;
            };
            let src = info.viewport_in_pixels();
            let gl = painter.gl();
            // SAFETY: 回调在当前绘制上下文中执行，仅读取当前帧并写入同尺寸的专用纹理。
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(target));
                gl.copy_tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    src.left_px,
                    src.from_bottom_px,
                    src.width_px,
                    src.height_px,
                );
                gl.generate_mipmap(glow::TEXTURE_2D);
                gl.tex_parameter_f32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_MIN_LOD,
                    (radius * (28. / 12.) * scale).log2(),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
        })),
    });
    p.image(
        texture,
        sample,
        Rect::from_min_max(pos2(0., 1.), pos2(1., 0.)),
        Color32::WHITE,
    );
}

fn preview_frame(ui: &Ui, rect: Rect, title: &str, count: usize) -> Rect {
    let p = ui.painter();
    p.add(
        egui::epaint::Shadow {
            offset: [0, 12],
            blur: 24,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(43, 61, 68, 36),
        }
        .as_shape(rect, 0),
    );
    p.rect_filled(
        rect,
        0.,
        Color32::from_rgba_unmultiplied(183, 208, 216, 143),
    );
    let border = Stroke::new(1_f32, Color32::from_rgba_unmultiplied(62, 86, 94, 66));
    p.rect_stroke(rect, 0., border, egui::StrokeKind::Inside);
    let inner = rect.shrink(1.);
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), 33.));
    let ink = Color32::from_rgb(20, 34, 39);
    let mut job = egui::text::LayoutJob::simple_singleline(title.into(), digits(11.), ink);
    job.sections[0].format.extra_letter_spacing = 1.2;
    let text = p.layout_job(job);
    let at = header.left_center() + vec2(12., -text.size().y * 0.5);
    let mut left = at.x + text.size().x + 7.;
    p.galley(at, text, ink);
    if count > 0 {
        left = p
            .text(
                pos2(left, header.center().y),
                Align2::LEFT_CENTER,
                format!("[{count}]"),
                digits(10.),
                Color32::from_rgb(99, 120, 127),
            )
            .right()
            + 7.;
    }
    let mut line = egui::Mesh::default();
    for (x, color) in [
        (left, border.color),
        (header.right() - 12., Color32::TRANSPARENT),
    ] {
        for y in [-0.5, 0.5] {
            line.colored_vertex(pos2(x, header.center().y + y), color);
        }
    }
    line.add_triangle(0, 1, 2);
    line.add_triangle(2, 1, 3);
    p.add(line);
    p.hline(header.x_range(), header.bottom(), border);
    corners(
        ui,
        inner,
        7.,
        Stroke::new(1_f32, Color32::from_rgba_unmultiplied(38, 52, 58, 148)),
    );
    Rect::from_min_max(header.left_bottom(), inner.max)
}

fn suggestion_height(song: &Track) -> f32 {
    // 32px 是最小高度。两行文字 17 + 2 + 15，加上下内边距及分隔线。
    if song.artists.is_empty() {
        32.
    } else {
        47.
    }
}

fn suggestion(ui: &mut Ui, song: &Track, index: usize, disabled: bool) -> bool {
    let (row, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), suggestion_height(song)),
        Sense::click(),
    );
    if !ui.is_rect_visible(row) {
        return false;
    }
    let hover = response.hovered();
    let fill =
        ui.ctx()
            .animate_bool_with_time_and_easing(response.id.with("fill"), hover, 0.32, |t| {
                motion::ease(t, [0.22, 1., 0.36, 1.])
            });
    let fade = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("text"),
        hover,
        0.28,
        motion::css,
    );
    let color = |base: Color32| {
        base.lerp_to_gamma(Color32::from_rgb(244, 248, 250), fade)
            .gamma_multiply(if disabled { 0.5 } else { 1. })
    };
    let sub = color(Color32::from_rgb(98, 119, 126));
    let p = ui.painter();
    p.rect_filled(
        Rect::from_min_size(row.min, vec2(row.width() * fill, row.height())),
        0.,
        Color32::from_rgba_unmultiplied(52, 73, 80, 184),
    );
    p.hline(
        row.x_range(),
        row.bottom(),
        Stroke::new(1_f32, Color32::from_rgba_unmultiplied(58, 80, 88, 36)),
    );
    p.text(
        row.left_center() + vec2(22., 0.),
        Align2::CENTER_CENTER,
        format!("{:02}", index + 1),
        digits(10.),
        sub,
    );
    let right = if song.duration_ms > 0 {
        p.text(
            row.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            format!(
                "{}:{:02}",
                song.duration_ms / 60000,
                song.duration_ms / 1000 % 60
            ),
            digits(10.),
            sub,
        )
        .left()
            - 12.
    } else {
        row.right() - 12.
    };
    let labels = Rect::from_min_max(row.min + vec2(42., 6.), pos2(right, row.bottom() - 7.));
    let title = if song.artists.is_empty() {
        labels
    } else {
        let artist = labels.with_min_y(labels.top() + 19.);
        label_at(
            ui,
            artist,
            &song.artists.join("/"),
            10.,
            sub,
            Align2::CENTER_CENTER,
        );
        labels.with_max_y(labels.top() + 17.)
    };
    label_at(
        ui,
        title,
        &song.title,
        12.,
        color(Color32::from_rgb(20, 34, 39)),
        Align2::CENTER_CENTER,
    );
    response
        .on_hover_cursor(if disabled {
            egui::CursorIcon::NotAllowed
        } else {
            egui::CursorIcon::PointingHand
        })
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::pending,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    #[tokio::test]
    async fn slow_suggestions_do_not_block_other_categories_or_duplicate_the_first_page() {
        let mut cache = SearchCache::default();
        let mut cx = Context::from_waker(Waker::noop());
        let songs = json!({"keywords":"晨光","type":1,"limit":10,"offset":0});
        let (release, wait) = tokio::sync::oneshot::channel();
        let mut preview =
            pin!(cache.fetch(0, songs.clone(), async move { Ok(wait.await.unwrap()) }));
        assert!(preview.as_mut().poll(&mut cx).is_pending());
        let mut submitted = pin!(cache.fetch(0, songs.clone(), async { Err("重复请求".into()) }));
        assert!(submitted.as_mut().poll(&mut cx).is_pending());
        let mut albums = pin!(cache.fetch(1, json!({"keywords":"晨光","type":10}), async {
            Ok(json!({"albums":[{"name":"旧时光"}]}))
        }));
        let Poll::Ready(Ok(album)) = albums.as_mut().poll(&mut cx) else {
            panic!("歌曲尚未返回时专辑也应该可用")
        };
        assert_eq!(album["albums"][0]["name"], "旧时光");
        release
            .send(json!({"result":{"songs":[{"id":9,"name":"晨光"}]}}))
            .unwrap();
        let first = preview.await.unwrap();
        assert_eq!(crate::tracks(&submitted.await.unwrap())[0].title, "晨光");
        let mut cached = pin!(cache.fetch(0, songs, pending()));
        assert!(
            matches!(cached.as_mut().poll(&mut cx), Poll::Ready(Ok(value)) if Arc::ptr_eq(&first, &value))
        );
    }
}
