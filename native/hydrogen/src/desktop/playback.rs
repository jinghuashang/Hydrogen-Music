use super::*;
use crate::{
    download::{audio_bytes, cover_bytes, DownloadOptions},
    lyrics,
    provider::StreamUrl,
    text, tracks,
};

pub(super) struct Listening {
    id: String,
    epoch: u64,
    duration: u64,
    elapsed: Duration,
    since: Option<Instant>,
    started: bool,
}

impl Listening {
    fn update(&mut self, playing: bool) {
        match (self.since, playing) {
            (Some(since), false) => {
                self.elapsed += since.elapsed();
                self.since = None;
            }
            (None, true) => self.since = Some(Instant::now()),
            _ => {}
        }
    }
}

pub(super) struct Prefetch {
    id: String,
    quality: String,
    epoch: u64,
    started: Instant,
    stream: Option<StreamUrl>,
}

impl Prefetch {
    fn matches(&self, id: &str, quality: &str, epoch: u64) -> bool {
        self.epoch == epoch
            && self.id == id
            && self.quality == quality
            && self.started.elapsed()
                < Duration::from_secs(if self.stream.is_some() { 600 } else { 30 })
    }
}

async fn lyric_data(api: &Provider, id: &str, cookie: &str, uid: u64) -> Result<Vec<Line>> {
    let args = json!({"id":id});
    let data = match api.call("/lyric/new", args.clone(), cookie).await {
        Ok(v) if !text(&v, &["/yrc/lyric", "/lrc/lyric"]).is_empty() => Ok(v),
        _ => api.call("/lyric", args, cookie).await,
    };
    let result = data.map(|data| lyrics::from_response(&data));
    if uid != 0
        && id.parse::<u64>().is_ok_and(|n| n >= 800_000_000)
        && !result.as_ref().is_ok_and(|lines| !lines.is_empty())
    {
        if let Ok(cloud) = api
            .call("/cloud/lyric_get", json!({"uid":uid,"sid":id}), cookie)
            .await
        {
            let lines = lyrics::from_local(text(&cloud, &["/data/lyric", "/lyric"]));
            if !lines.is_empty() {
                return Ok(lines);
            }
        }
    }
    result
}

fn normalized(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !"-_（）()《》【】[]".contains(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn same_name(left: &str, right: &str) -> bool {
    !left.is_empty() && !right.is_empty() && (left.contains(right) || right.contains(left))
}

fn match_lyric(song: &Track, name: &str, artist: &str, candidate: &Track) -> bool {
    if song.duration_ms != 0
        && candidate.duration_ms != 0
        && song.duration_ms.abs_diff(candidate.duration_ms)
            > (song.duration_ms.saturating_mul(15) / 100).max(10000)
    {
        return false;
    }
    let title = normalized(&candidate.title);
    let artist_matches = |target: &str| {
        candidate
            .artists
            .iter()
            .any(|a| same_name(&normalized(a), target))
    };
    same_name(&title, name)
        && (artist.is_empty() || candidate.artists.is_empty() || artist_matches(artist))
        || song.artists.is_empty() && same_name(&title, artist) && artist_matches(name)
}

const COVER_OPTIONS: egui::TextureOptions =
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));

struct Artwork {
    cover: egui::ColorImage,
    backdrop: Backdrop,
}

pub(super) struct Backdrop {
    source: image::DynamicImage,
    cached: Option<(f32, egui::TextureHandle)>,
}

impl Backdrop {
    pub(super) fn paint(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let size = egui::vec2(self.source.width() as f32, self.source.height() as f32);
        // MusicPlayer.vue：120% 居中覆盖，模糊半径始终是屏幕上的 50px，而非固定的纹理半径。
        let scale = (rect.size() / size).max_elem() * 1.2;
        let sigma = ((50. / scale * 16.).round() / 16.).max(0.3);
        if self.cached.as_ref().is_none_or(|(last, _)| *last != sigma) {
            let pixels = rgba(self.source.blur(sigma));
            let texture =
                ui.ctx()
                    .load_texture("track-backdrop", pixels, egui::TextureOptions::LINEAR);
            self.cached = Some((sigma, texture));
        }
        let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale));
        let texture = &self.cached.as_ref().unwrap().1;
        ui.painter()
            .image(texture.id(), rect, uv, egui::Color32::WHITE);
        ui.painter()
            .rect_filled(rect, 0., egui::Color32::from_white_alpha(77));
    }
}

fn decode_cover(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

fn square_cover(mut image: image::DynamicImage, max_side: u32) -> egui::ColorImage {
    let side = image.width().min(image.height());
    if image.width() != image.height() {
        image = image.crop_imm(
            (image.width() - side) / 2,
            (image.height() - side) / 2,
            side,
            side,
        );
    }
    if side > max_side {
        image = image.resize_exact(max_side, max_side, image::imageops::FilterType::Triangle);
    }
    rgba(image)
}

fn rgba(image: image::DynamicImage) -> egui::ColorImage {
    let pixels = image.into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        pixels.as_raw(),
    )
}

pub(super) fn thumbnail(bytes: &[u8]) -> Option<egui::ColorImage> {
    decode_cover(bytes).map(|image| square_cover(image, 300))
}

fn artwork(bytes: &[u8]) -> Option<Artwork> {
    let source = decode_cover(bytes)?;
    let backdrop = Backdrop {
        source: source.thumbnail(96, 96),
        cached: None,
    };
    Some(Artwork {
        cover: square_cover(source, 1024),
        backdrop,
    })
}

#[cfg(test)]
#[test]
fn portrait_and_landscape_album_crops_do_not_squeeze_or_shift_the_subject() {
    for (width, height) in [(16, 8), (8, 16), (8, 8)] {
        let source = image::RgbImage::from_fn(width, height, |x, y| {
            let dx = x as i32 - (width / 2) as i32;
            let dy = y as i32 - (height / 2) as i32;
            image::Rgb([
                if (-2..2).contains(&dx) && (-2..2).contains(&dy) {
                    255
                } else {
                    0
                },
                0,
                0,
            ])
        });
        let square = square_cover(source.into(), 8);
        for y in 0..8 {
            for x in 0..8 {
                assert_eq!(
                    square[(x, y)].r() == 255,
                    (2..6).contains(&x) && (2..6).contains(&y)
                );
            }
        }
    }
}

impl App {
    pub(super) fn replace(&mut self, items: Vec<Track>, index: usize) {
        if items.is_empty() {
            return;
        }
        self.fm = false;
        self.profile.queue.replace(items, index);
        self.share_queue();
        self.load_track(true, 0, true);
    }
    pub(super) fn load_track(&mut self, play: bool, position: u64, send: bool) {
        self.finish_listening(false);
        if self.now_playing.failed_at.take().is_some() {
            self.now_playing.failures = 0;
        }
        self.now_playing.queue_finished = false;
        self.background.stop();
        self.now_playing.cinema = false;
        self.play_seq += 1;
        let generation = self.play_seq;
        if let Some(job) = self.fetching.take() {
            job.abort();
        }
        let switching = self
            .profile
            .queue
            .current()
            .is_some_and(|song| song.id != self.loaded);
        self.player.prepare_change(play && switching);
        self.loaded.clear();
        self.now_playing.fm_advance_pending = false;
        if self.fm && !self.now_playing.local_radio && self.account.uid == 0 {
            self.fm = false;
        }
        self.lines.clear();
        self.lyric_error.clear();
        let animate =
            switching && matches!(self.page, Page::Lyrics | Page::Fm) && self.artwork.is_some();
        self.now_playing.changed_at = animate.then(|| self.ctx.input(|i| i.time));
        self.now_playing.old_cover = self.artwork.take().filter(|_| animate);
        if animate {
            self.now_playing.old_title = std::mem::take(&mut self.now_playing.displayed_title);
        }
        self.now_playing.track_changed();
        self.pending_seek = None;
        self.profile.position = position;
        self.changed();
        let Some(track) = self.profile.queue.current().cloned() else {
            self.fm = false;
            self.player.stop();
            return;
        };
        self.now_playing.displayed_title.clone_from(&track.title);
        if self.fm && track.local() != self.now_playing.local_radio {
            self.fm = false;
        }
        self.video.stop();
        if let Some(path) = track.path.clone() {
            let result = self.player.open(&path, play);
            self.started(result, &track, position, send, play);
            self.now_playing.loading_words = true;
            self.task(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let words = library::lyrics(&path)
                            .map(|s| lyrics::from_local(s.as_deref().unwrap_or_default()));
                        let art = library::cover(&path)
                            .ok()
                            .flatten()
                            .and_then(|(_, bytes)| artwork(&bytes));
                        (words, art)
                    })
                    .await
                    .map_err(|e| e.to_string())
                },
                move |app, r| {
                    if generation != app.play_seq {
                        return;
                    }
                    match r {
                        Ok((words, art)) => {
                            app.finish_lyrics(words, true);
                            if let Some(art) = art {
                                app.install_artwork(art);
                            }
                        }
                        Err(e) => app.finish_lyrics(Err(e), true),
                    }
                },
            );
        } else {
            if self.fm && self.now_playing.preview.id == track.id {
                self.artwork = self.now_playing.preview.cover.take();
                self.now_playing.backdrop = self.now_playing.preview.backdrop.take();
                self.lines = std::mem::take(&mut self.now_playing.preview.lines);
                self.now_playing.words_changed(&self.lines);
            }
            if self.artwork.is_none() {
                self.online_artwork(generation);
            }
            let api = self.provider.clone();
            let cookie = self.account.cookie.clone();
            let quality = self.profile.quality.clone();
            let id = track.id.clone();
            let prefetched = self
                .now_playing
                .prefetch
                .take()
                .filter(|p| p.matches(&id, &quality, self.account.epoch))
                .and_then(|p| p.stream);
            self.fetching = Some(self.task(
                async move {
                    let stream = match prefetched {
                        Some(stream) => stream,
                        None => api.stream_url(&id, &quality, &cookie).await?,
                    };
                    let bytes = audio_bytes(&stream.url).await?;
                    Ok((bytes, stream.trial_ms))
                },
                move |app, data| {
                    if generation != app.play_seq {
                        return;
                    }
                    app.fetching = None;
                    let result = data.and_then(|(bytes, trial_ms)| {
                        app.player.open_bytes(bytes, play)?;
                        app.now_playing.trial_ms = trial_ms;
                        Ok(())
                    });
                    app.started(result, &track, position, send, play);
                },
            ));
            if self.lines.is_empty() {
                self.request_lyrics(generation);
            }
        }
    }
    fn install_artwork(&mut self, art: Artwork) {
        self.artwork = Some(
            self.ctx
                .load_texture("track-cover", art.cover, COVER_OPTIONS),
        );
        self.now_playing.backdrop = Some(art.backdrop);
    }

    pub(super) fn online_artwork(&mut self, generation: u64) {
        let Some(track) = self.profile.queue.current().filter(|s| !s.cover.is_empty()) else {
            return;
        };
        let url = track.cover.clone();
        self.now_playing.cover_job = Some(self.task(
            async move {
                let bytes = cover_bytes(&url).await?;
                tokio::task::spawn_blocking(move || artwork(&bytes))
                    .await
                    .map_err(|e| e.to_string())
            },
            move |app, result| {
                if generation != app.play_seq {
                    return;
                }
                app.now_playing.cover_job = None;
                if let Ok(Some(art)) = result {
                    app.install_artwork(art);
                }
            },
        ));
    }

    fn finish_lyrics(&mut self, result: Result<Vec<Line>>, allow_completion: bool) {
        self.now_playing.loading_words = false;
        if allow_completion
            && self.profile.lyric_completion
            && !result.as_ref().is_ok_and(|v| !v.is_empty())
            && self.complete_lyrics()
        {
            return;
        }
        match result {
            Ok(lines) => {
                self.lyric_error.clear();
                self.now_playing.words_changed(&lines);
                self.lines = lines;
            }
            Err(e) => self.lyric_error = e,
        }
    }

    pub(super) fn request_lyrics(&mut self, generation: u64) {
        let Some(track) = self.profile.queue.current() else {
            return;
        };
        if self.now_playing.loading_words {
            return;
        }
        if track.local() {
            if !self.complete_lyrics() {
                self.notify("请稍后再匹配歌词");
            }
            return;
        }
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let uid = self.account.uid;
        self.now_playing.loading_words = true;
        self.lyric_error.clear();
        let id = track.id.clone();
        self.task(
            async move { lyric_data(&api, &id, &cookie, uid).await },
            move |app, r| {
                if app.play_seq == generation {
                    app.finish_lyrics(r, true);
                }
            },
        );
    }

    fn complete_lyrics(&mut self) -> bool {
        let Some(track) = self.profile.queue.current() else {
            return false;
        };
        // 和原版一样，连续切歌最多每两秒查一次，同一首十分钟内不重复搜索。
        let lookups = &mut self.now_playing.lookups;
        while lookups
            .front()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(600))
        {
            lookups.pop_front();
        }
        if lookups
            .back()
            .is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(2))
            || lookups.iter().any(|(id, _)| *id == track.id)
        {
            return false;
        }
        let mut title = track.title.trim();
        if let Some((stem, ext)) = title.rsplit_once('.') {
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp3" | "flac" | "wav" | "m4a" | "ogg" | "aac" | "opus"
            ) {
                title = stem;
            }
        }
        for suffix in ["_EM", "(Explicit)", "(Lost Paradise)", "(Spring Has Begun)"] {
            if let Some(stem) = title.strip_suffix(suffix) {
                title = stem.trim();
            }
        }
        let mut artist = track
            .artists
            .iter()
            .map(String::as_str)
            .filter(|a| !matches!(*a, "" | "NONE" | "local" | "未知艺术家" | "未知歌手"))
            .collect::<Vec<_>>()
            .join(" ");
        if artist.is_empty() {
            if let Some((name, by)) = title.split_once(" - ") {
                title = name.trim();
                artist = by.trim().to_owned();
            }
        }
        if title.is_empty() {
            return false;
        }
        let keywords = format!("{title} {artist}");
        let name = normalized(title);
        let artist = normalized(&artist);
        lookups.push_back((track.id.clone(), Instant::now()));
        self.now_playing.loading_words = true;
        self.lyric_error.clear();
        let generation = self.play_seq;
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let song = track.clone();
        self.task(
            async move {
                let found = api
                    .call(
                        "/cloudsearch",
                        json!({"type":1,"keywords":keywords.trim(),"limit":5}),
                        &cookie,
                    )
                    .await?;
                let candidate = tracks(&found)
                    .into_iter()
                    .find(|candidate| {
                        candidate.id != song.id && match_lyric(&song, &name, &artist, candidate)
                    })
                    .ok_or("未找到匹配的在线歌词")?;
                lyric_data(&api, &candidate.id, &cookie, 0).await
            },
            move |app, result| {
                if app.play_seq == generation {
                    app.finish_lyrics(result, false);
                }
            },
        );
        true
    }
    fn started(&mut self, result: Result<()>, track: &Track, pos: u64, send: bool, autoplay: bool) {
        if let Err(e) = result {
            self.player.stop();
            // 仅跳过明确的曲目错误，不把断网、风控、未登录或声卡故障变成整队重试。
            let song_error = e.starts_with("无法解码")
                || e.starts_with("没有可用的播放地址")
                || e.starts_with("试听时间范围无效")
                || e.starts_with("媒体文件为空")
                || track.path.as_ref().is_some_and(|p| !p.is_file());
            if autoplay && send && song_error && self.profile.queue.tracks.len() > 1 {
                self.now_playing.failures += 1;
                if self.now_playing.failures >= self.profile.queue.tracks.len()
                    || self.fm
                        && !self.now_playing.local_radio
                        && self.profile.queue.index + 1 >= self.profile.queue.tracks.len()
                {
                    self.now_playing.failures = 0;
                    self.notify("连续多首歌曲无法播放，已停止自动切歌");
                } else {
                    // 通过下一帧推进，避免本地坏文件连续递归打开。
                    self.now_playing.failed_at = Some(self.play_seq);
                    self.notify(format!("{e}，已跳过"));
                    self.ctx.request_repaint();
                }
            } else {
                self.now_playing.failures = 0;
                self.notify(e);
            }
            return;
        }
        self.now_playing.failures = 0;
        if self.fm
            && !self.now_playing.local_radio
            && self.profile.queue.index + 2 >= self.profile.queue.tracks.len()
        {
            self.fetch_radio(true);
        }
        self.loaded = track.id.clone();
        if !track.local() && self.now_playing.trial_ms.is_none() && self.account.uid != 0 {
            self.now_playing.listening = Some(Listening {
                id: track.id.clone(),
                epoch: self.account.epoch,
                duration: self.duration(),
                elapsed: Duration::ZERO,
                since: None,
                started: false,
            });
        }
        self.update_listening();
        if let Some(trial) = &self.now_playing.trial_ms {
            self.notify(format!(
                "该歌曲仅可试听 {} 秒",
                (trial.end - trial.start) / 1000
            ));
        }
        if pos > 0 {
            self.seek_song(pos, false);
        }
        if self.player.playing() {
            self.remember_track();
        }
        if send {
            self.report("GOTO");
        }
        let title = format!("{} · {} | Hydrogen Music", track.title, track.artist());
        self.ctx
            .send_viewport_cmd(ViewportCommand::Title(crate::nfc(title).into_owned()));
    }
    fn update_listening(&mut self) {
        let Some(state) = &mut self.now_playing.listening else {
            return;
        };
        if state.epoch != self.account.epoch || state.id != self.loaded {
            self.now_playing.listening = None;
            return;
        }
        state.update(self.player.playing());
        if state.since.is_some() && !state.started {
            state.started = true;
            let args =
                json!({"id":state.id,"time":0,"total":state.duration/1000,"action":"startplay"});
            self.call("/scrobble", args, |_, _| {});
        }
    }
    fn finish_listening(&mut self, ended: bool) {
        let Some(mut state) = self.now_playing.listening.take() else {
            return;
        };
        if state.epoch != self.account.epoch || state.id != self.loaded {
            return;
        }
        state.update(false);
        let listened = state.elapsed.as_millis() as u64;
        let threshold = if ended {
            5000
        } else if state.duration == 0 {
            30000
        } else {
            30000.min(state.duration / 2)
        };
        if listened >= threshold {
            self.call("/scrobble", json!({"id":state.id,"time":listened / 1000,"total":state.duration / 1000,"action":"play"}), |_, _| {});
        }
    }
    fn remember_track(&mut self) {
        let Some(track) = self.profile.queue.current() else {
            return;
        };
        if self
            .profile
            .history
            .first()
            .is_some_and(|s| s.id == track.id)
        {
            return;
        }
        self.profile.history.retain(|s| s.id != track.id);
        self.profile.history.insert(0, track.clone());
        self.profile.history.truncate(100);
        self.changed();
    }
    pub(super) fn toggle(&mut self) {
        if let Some(job) = self.fetching.take() {
            job.abort();
            self.play_seq += 1;
            if let Some(job) = self.now_playing.cover_job.take() {
                job.abort();
            }
            self.now_playing.loading_words = false;
            self.player.stop();
            self.notify("已取消加载");
            self.now_playing.fm_advance_pending = false;
            return;
        }
        if self.profile.queue.current().is_none() {
            if self.library.is_empty() {
                self.pick_files()
            } else {
                self.replace(self.library.clone(), 0)
            }
            return;
        }
        if self.now_playing.queue_finished
            && self.profile.queue.index + 1 == self.profile.queue.tracks.len()
        {
            self.skip(false);
            return;
        }
        if self.loaded.is_empty() || self.player.ended() {
            self.load_track(true, self.profile.position, true);
            return;
        }
        if self.player.playing() && !self.player.fading_out() {
            self.player.fade_pause(None);
            if !self.player.fading_out() {
                self.report("PAUSE");
            }
        } else {
            self.player.resume();
            self.remember_track();
            self.report("PLAY");
        }
        self.changed();
    }
    pub(super) fn skip(&mut self, automatic: bool) {
        if self.fm {
            let next = self.profile.queue.index + 1;
            if next >= self.profile.queue.tracks.len() && !self.now_playing.local_radio {
                self.now_playing.fm_advance_pending = true;
                self.fetch_radio(true);
                return;
            }
            self.profile
                .queue
                .select(if next < self.profile.queue.tracks.len() {
                    next
                } else {
                    0
                });
            self.load_track(true, 0, true);
            return;
        }
        if self.profile.queue.advance(automatic) {
            self.load_track(true, 0, true);
        } else if automatic {
            self.now_playing.queue_finished = true;
            self.player.stop();
            self.loaded.clear();
            self.now_playing.trial_ms = None;
            self.profile.position = 0;
            self.changed();
        }
    }
    pub(super) fn previous(&mut self) {
        if self.fm {
            let Some(previous) = self.profile.queue.index.checked_sub(1) else {
                return;
            };
            self.profile.queue.select(previous);
        } else {
            self.profile.queue.previous();
        }
        self.load_track(true, 0, true);
    }
    pub(super) fn adjust_volume(&mut self, delta: f32) {
        self.profile.volume = (self.profile.volume + delta).clamp(0., 1.);
        self.muted = false;
        self.player.set_volume(self.profile.volume);
        self.changed();
    }
    pub(super) fn duration(&self) -> u64 {
        let v = self.player.duration();
        if v > 0 {
            v
        } else if let Some(trial) = &self.now_playing.trial_ms {
            trial.end - trial.start
        } else {
            self.profile.queue.current().map_or(0, |s| s.duration_ms)
        }
    }
    // 进度条与解码器以音频文件为零点；歌词、视频、续播和一起听使用原曲时间。
    fn song_time(&self, elapsed: u64) -> u64 {
        let start = self.now_playing.trial_ms.as_ref().map_or(0, |r| r.start);
        start.saturating_add(elapsed)
    }
    pub(super) fn song_position(&self) -> u64 {
        self.song_time(self.player.position())
    }
    pub(super) fn seek(&mut self, ms: u64) {
        self.seek_elapsed(ms, true);
    }
    pub(super) fn seek_song(&mut self, ms: u64, send: bool) {
        if let Some(trial) = &self.now_playing.trial_ms {
            if !trial.contains(&ms) {
                if send {
                    self.notify("该位置不在试听范围内");
                }
                return;
            }
            self.seek_elapsed(ms - trial.start, send);
        } else {
            self.seek_elapsed(ms, send);
        }
    }
    fn seek_elapsed(&mut self, ms: u64, send: bool) {
        let ms = ms.min(self.duration().saturating_sub(1));
        if let Err(e) = self.player.seek(ms) {
            self.notify(e);
            return;
        }
        self.profile.position = self.song_time(ms);
        if send {
            self.report("seek");
        }
        self.changed();
    }
    fn prefetch_next(&mut self) {
        if self.profile.transition_mode != "gapless"
            || !self.player.playing()
            || self.player.fading_out()
        {
            return;
        }
        let left = self.duration().saturating_sub(self.player.position());
        if !(1..20_000).contains(&left) {
            return;
        }
        let queue = &mut self.profile.queue;
        let index = if self.fm {
            queue.index + 1
        } else if let Some(next) = queue.upcoming() {
            next
        } else {
            return;
        };
        let Some(song) = queue.tracks.get(index).filter(|t| !t.local()) else {
            return;
        };
        let epoch = self.account.epoch;
        if self
            .now_playing
            .prefetch
            .as_ref()
            .is_some_and(|p| p.matches(&song.id, &self.profile.quality, epoch))
        {
            return;
        }
        let id = song.id.clone();
        let quality = self.profile.quality.clone();
        let started = Instant::now();
        self.now_playing.prefetch = Some(Prefetch {
            id: id.clone(),
            quality: quality.clone(),
            epoch,
            started,
            stream: None,
        });
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        // 仅预取官方地址及试听范围，不预下载音频，也不改变当前播放位置。
        self.task(
            async move { api.stream_url(&id, &quality, &cookie).await },
            move |app, r| {
                if let Some(p) = app
                    .now_playing
                    .prefetch
                    .as_mut()
                    .filter(|p| p.started == started && app.account.epoch == epoch)
                {
                    p.stream = r.ok();
                }
            },
        );
    }

    pub(super) fn tick_audio(&mut self) {
        let fading_out = self.player.fading_out();
        self.player.tick();
        if self.player.fading() {
            self.ctx.request_repaint_after(Duration::from_millis(16));
        }
        if fading_out && !self.player.fading_out() {
            self.report("PAUSE");
        }
        if let Some(e) = self.player.take_error() {
            self.notify(e);
        }
        if self
            .now_playing
            .changed_at
            .is_some_and(|start| self.ctx.input(|i| i.time) - start >= 0.6)
        {
            self.now_playing.changed_at = None;
            self.now_playing.old_cover = None;
            self.now_playing.old_title.clear();
        }
        let sleep_expired = self.sleep.is_some_and(|end| end <= Instant::now());
        if sleep_expired {
            self.sleep = None;
            self.now_playing.fm_advance_pending = false;
            if self.fetching.is_some() {
                self.toggle();
            }
            if self.player.playing() {
                self.player.fade_pause(Some(3.));
                if !self.player.fading_out() {
                    self.report("PAUSE");
                }
            }
            self.notify("睡眠定时已到，停止播放");
            self.changed();
        }
        if let Some(generation) = self.now_playing.failed_at.take() {
            if self.play_seq == generation && !sleep_expired {
                self.skip(false);
            }
            return;
        }
        self.update_listening();
        self.prefetch_next();
        if self.player.ended() && !self.loaded.is_empty() {
            if fading_out || sleep_expired {
                self.finish_listening(false);
                self.player.stop();
                self.loaded.clear();
                self.profile.position = 0;
                self.changed();
                return;
            }
            self.finish_listening(true);
            self.loaded.clear();
            self.skip(true);
        }
    }
    pub(super) fn request_fm(&mut self) {
        let resume = self.page != Page::Fm
            && self.now_playing.preview.epoch == self.account.epoch
            && !self.now_playing.preview.songs.is_empty();
        self.go(Page::Fm);
        if !resume && self.page == Page::Fm && self.account.uid != 0 {
            self.fetch_radio(false);
        }
    }

    fn fetch_radio(&mut self, append: bool) {
        if self.fm_loading {
            return;
        }
        if self.account.uid == 0 {
            self.notify("请登录后刷新私人 FM");
            return;
        }
        self.fm_loading = true;
        let generation = self.play_seq;
        self.call("/personal_fm", json!({}), move |app, r| {
            app.fm_loading = false;
            // 加载期间用户切走或手动换歌时，过期的推荐不能覆盖新的播放队列。
            let advance = std::mem::take(&mut app.now_playing.fm_advance_pending);
            if !append
                && (app.play_seq != generation || app.page != Page::Fm || app.player.fading_out())
                || append && (!app.fm || app.now_playing.local_radio)
            {
                return;
            }
            let items = match r.map(|v| tracks(&v)) {
                Ok(items) if !items.is_empty() => items,
                _ if append && !advance => return,
                Ok(_) => return app.notify("暂无心动推荐"),
                Err(e) => return app.notify(e),
            };
            if !append && !app.fm {
                if advance {
                    let preview = &mut app.now_playing.preview;
                    for song in items {
                        if song.id != preview.id {
                            preview.songs.push(song);
                        }
                    }
                    if preview.songs.len() > 1 {
                        app.play_radio_preview(1);
                    } else {
                        app.notify("暂时没有新的心动推荐");
                    }
                } else {
                    app.preview_radio(items);
                }
                return;
            }
            if append {
                let queue = &mut app.profile.queue;
                let next = queue.tracks.len();
                if items
                    .iter()
                    .all(|song| queue.tracks.iter().any(|t| t.id == song.id))
                {
                    if !advance {
                        return;
                    }
                    queue.replace(items, 0);
                } else {
                    for song in items {
                        if !queue.tracks.iter().any(|t| t.id == song.id) {
                            queue.tracks.push(song);
                        }
                    }
                    if !advance {
                        app.changed();
                        app.share_queue();
                        return;
                    }
                    queue.select(next);
                }
            } else {
                app.profile.queue.replace(items, 0);
            }
            app.now_playing.local_radio = false;
            app.fm = true;
            app.share_queue();
            app.load_track(true, 0, true);
        });
    }

    fn preview_radio(&mut self, items: Vec<Track>) {
        let index = self.now_playing.preview.serial.wrapping_add(1);
        let epoch = self.account.epoch;
        let id = items[0].id.clone();
        let url = items[0].cover.clone();
        self.now_playing.preview = now_playing::RadioPreview {
            id: id.clone(),
            songs: items,
            serial: index,
            epoch,
            loading: true,
            ..Default::default()
        };
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let uid = self.account.uid;
        self.task(
            async move { lyric_data(&api, &id, &cookie, uid).await },
            move |app, r| {
                let preview = &mut app.now_playing.preview;
                if app.account.epoch != epoch || preview.serial != index || preview.songs.is_empty()
                {
                    return;
                }
                preview.loading = false;
                match r {
                    Ok(lines) => preview.lines = lines,
                    Err(e) => preview.error = e,
                }
            },
        );
        if !url.is_empty() {
            self.task(
                async move {
                    let bytes = cover_bytes(&url).await?;
                    tokio::task::spawn_blocking(move || artwork(&bytes))
                        .await
                        .map_err(|e| e.to_string())
                },
                move |app, r| {
                    let preview = &mut app.now_playing.preview;
                    if app.account.epoch != epoch
                        || preview.serial != index
                        || preview.songs.is_empty()
                    {
                        return;
                    }
                    if let Ok(Some(art)) = r {
                        preview.cover =
                            Some(app.ctx.load_texture("fm-preview", art.cover, COVER_OPTIONS));
                        preview.backdrop = Some(art.backdrop);
                    }
                },
            );
        }
    }

    pub(super) fn play_radio_preview(&mut self, index: usize) {
        let preview = &mut self.now_playing.preview;
        if preview.epoch != self.account.epoch || preview.songs.is_empty() {
            return;
        }
        if index >= preview.songs.len() {
            self.now_playing.fm_advance_pending = true;
            self.request_fm();
            return;
        }
        let serial = preview.serial;
        self.profile
            .queue
            .replace(std::mem::take(&mut preview.songs), index);
        self.fm = true;
        self.now_playing.local_radio = false;
        self.share_queue();
        self.load_track(true, 0, true);
        self.now_playing.preview = now_playing::RadioPreview {
            serial,
            ..Default::default()
        };
    }

    pub(super) fn start_local_radio(&mut self) {
        let source = if self.library.is_empty() {
            &self.profile.queue.tracks
        } else {
            &self.library
        };
        self.play_local_radio(source.iter().filter(|t| t.local()).cloned().collect());
    }

    pub(super) fn play_local_radio(&mut self, mut tracks: Vec<Track>) {
        use rand::seq::SliceRandom;
        if tracks.is_empty() {
            return;
        }
        tracks.shuffle(&mut rand::thread_rng());
        if tracks.len() > 1
            && self
                .profile
                .queue
                .current()
                .is_some_and(|s| s.id == tracks[0].id)
        {
            tracks.swap(0, 1);
        }
        self.profile.queue.replace(tracks, 0);
        self.now_playing.preview = now_playing::RadioPreview {
            serial: self.now_playing.preview.serial,
            ..Default::default()
        };
        self.fm = true;
        self.now_playing.local_radio = true;
        self.load_track(true, 0, true);
    }

    pub(super) fn discard_fm_song(&mut self) {
        let Some(song) = self.profile.queue.current().filter(|_| self.fm) else {
            return;
        };
        if song.local() {
            self.profile.queue.remove(self.profile.queue.index);
            self.load_track(true, 0, true);
            self.notify("已从本轮心动移除，原文件未改动");
            return;
        }
        let generation = self.play_seq;
        if self.now_playing.discarding == Some(generation) {
            return;
        }
        self.now_playing.discarding = Some(generation);
        self.call("/fm_trash", json!({"id":song.id}), move |app, result| {
            if app.play_seq != generation || !app.fm {
                return;
            }
            app.now_playing.discarding = None;
            app.notify(match result {
                Ok(_) => "已加入不感兴趣，将不再推荐".into(),
                Err(e) => format!("{e}，已跳过当前歌曲"),
            });
            app.skip(false);
        });
    }

    pub(super) fn like(&mut self, track: Track) {
        let local = track.local();
        let id = track.id.clone();
        let set = !self.liked(&track);
        if local {
            if set {
                self.profile.favorites.push(track)
            } else {
                self.profile.favorites.retain(|s| s.id != id);
            }
            self.changed();
        } else if self.logged_in() {
            self.call(
                "/like",
                json!({"id":id,"like":set}),
                move |app, r| match r {
                    Ok(_) => {
                        if set {
                            app.account.likes.get_or_insert_default().insert(id);
                        } else if let Some(likes) = &mut app.account.likes {
                            likes.remove(&id);
                        }
                    }
                    Err(e) => app.notify(e),
                },
            );
        }
    }
    pub(super) fn liked(&self, t: &Track) -> bool {
        if t.local() {
            self.profile.favorites.iter().any(|s| s.id == t.id)
        } else {
            self.account
                .likes
                .as_ref()
                .is_some_and(|ids| ids.contains(&t.id))
        }
    }
    pub(super) fn download(&mut self, tracks: impl IntoIterator<Item = Track>) {
        if self.profile.download_dir.is_none() {
            self.profile.download_dir = rfd::FileDialog::new()
                .set_title("选择下载目录")
                .pick_folder();
            if self.profile.download_dir.is_none() {
                return;
            }
            self.changed();
        }
        let pending = self.transfers.waiting.len();
        for t in tracks {
            if !t.local()
                && !self.transfers.waiting.iter().any(|other| other.id == t.id)
                && !self
                    .transfers
                    .current
                    .as_ref()
                    .is_some_and(|other| other.id == t.id)
            {
                self.transfers.waiting.push_back(t);
            }
        }
        if self.transfers.waiting.len() > pending {
            self.notify("已添加到下载列表");
            self.next_download();
        } else {
            self.notify("没有可添加的下载任务");
        }
    }
    fn next_download(&mut self) {
        if self.transfers.current.is_some() || self.transfers.paused {
            return;
        }
        let Some(folder) = self.profile.download_dir.clone() else {
            return;
        };
        let Some(track) = self.transfers.waiting.pop_front() else {
            self.scan();
            return;
        };
        let client = Downloader::new();
        self.transfers.client = Some(client.clone());
        self.transfers.current = Some(track.clone());
        self.transfers.percent = 0;
        let (api, session, quality) = (
            self.provider.clone(),
            self.account.cookie.clone(),
            self.profile.quality.clone(),
        );
        let mut options = DownloadOptions {
            info: self.profile.save_info,
            cover: self.profile.save_cover,
            lyrics: None,
        };
        let with_lyrics = self.profile.save_lyrics;
        let tx = self.tx.clone();
        self.task(
            async move {
                let response = api
                    .call(
                        "/song/download/url/v1",
                        json!({"id":track.id,"level":quality}),
                        &session,
                    )
                    .await?;
                let url = text(&response, &["/data/url", "/data/0/url"]);
                if url.is_empty() {
                    return Err("此歌曲没有可用的下载权限".into());
                }
                if with_lyrics {
                    let lrc = api.call("/lyric", json!({"id":track.id}), &session).await?;
                    options.lyrics = lrc
                        .pointer("/lrc/lyric")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                client
                    .download(url, &folder, &track, options, move |p| {
                        let _ = tx.send(Box::new(move |app| app.transfers.percent = p));
                    })
                    .await
            },
            |app, result| {
                let t = &mut app.transfers;
                let cancelled = t.client.take().is_none();
                let title = t.current.take().map(|s| s.title).unwrap_or_default();
                match result {
                    Ok(path) => {
                        t.completed.push(path);
                        if t.waiting.is_empty() {
                            app.notify("全部下载完毕");
                        }
                    }
                    Err(e) if !cancelled => t.errors.push(format!("{title}：{e}")),
                    Err(_) => {}
                }
                app.next_download();
            },
        );
    }
    pub(super) fn pause_download(&mut self) {
        let t = &mut self.transfers;
        t.paused = !t.paused;
        if let Some(client) = &t.client {
            if t.paused {
                client.pause()
            } else {
                client.resume()
            }
        }
        self.next_download();
    }
}
