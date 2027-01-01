use crate::{Result, Track};
use rand::seq::SliceRandom;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Cursor,
    path::Path,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Sequential,
    Loop,
    Repeat,
    Shuffle,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sequential => "顺序播放",
            Self::Loop => "列表循环",
            Self::Repeat => "单曲循环",
            Self::Shuffle => "随机播放",
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    pub tracks: Vec<Track>,
    pub index: usize,
    pub mode: Mode,
    #[serde(skip)]
    remaining: Vec<usize>,
    #[serde(skip)]
    history: Vec<usize>,
    #[serde(skip)]
    next: Option<usize>,
}
impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.tracks.get(self.index)
    }
    fn reset(&mut self) {
        self.remaining.clear();
        self.history.clear();
        self.next = None;
    }
    pub fn replace(&mut self, tracks: Vec<Track>, index: usize) {
        self.tracks = tracks;
        self.index = index.min(self.tracks.len().saturating_sub(1));
        self.reset();
    }
    pub fn select(&mut self, index: usize) {
        if index < self.tracks.len() {
            self.index = index;
            self.reset();
        }
    }
    /// 预取与实际切歌共用下一首；随机列表只洗牌一次，预取不消耗历史。
    pub(crate) fn upcoming(&mut self) -> Option<usize> {
        let count = self.tracks.len();
        if count == 0 || self.mode == Mode::Repeat {
            return None;
        }
        if self.next.is_some() {
            return self.next;
        }
        if self.mode == Mode::Shuffle && count > 1 {
            self.prepare_shuffle();
            return self.remaining.last().copied();
        }
        let next = self.index + 1;
        if next < count {
            Some(next)
        } else {
            (self.mode != Mode::Sequential).then_some(0)
        }
    }
    fn prepare_shuffle(&mut self) {
        if self.remaining.is_empty() {
            self.remaining
                .extend((0..self.tracks.len()).filter(|&i| i != self.index));
            self.remaining.shuffle(&mut rand::thread_rng());
        }
    }
    pub fn advance(&mut self, automatic: bool) -> bool {
        let n = self.tracks.len();
        if n == 0 {
            return false;
        }
        if automatic && self.mode == Mode::Repeat {
            return true;
        }
        if let Some(index) = self.next.take() {
            self.index = index;
            return true;
        }
        if self.mode == Mode::Shuffle && n > 1 {
            self.prepare_shuffle();
            if self.history.len() >= n {
                self.history.remove(0);
            }
            self.history.push(self.index);
            if let Some(i) = self.remaining.pop() {
                self.index = i;
            }
        } else if self.index + 1 < n {
            self.index += 1;
        } else if self.mode != Mode::Sequential || !automatic {
            self.index = 0;
        } else {
            return false;
        }
        true
    }
    pub fn previous(&mut self) {
        if self.tracks.is_empty() {
            return;
        }
        if self.mode == Mode::Shuffle {
            if let Some(prev) = self.history.pop() {
                self.remaining.push(self.index);
                self.index = prev;
                return;
            }
        }
        self.index = if self.index == 0 {
            self.tracks.len() - 1
        } else {
            self.index - 1
        };
        self.next = None;
    }
    pub fn play_next(&mut self, track: Track) {
        let pos = (self.index + 1).min(self.tracks.len());
        self.tracks.insert(pos, track);
        self.reset();
        if pos > 0 {
            self.next = Some(pos);
        }
    }
    pub fn remove(&mut self, index: usize) {
        if index >= self.tracks.len() {
            return;
        }
        self.tracks.remove(index);
        if self.index > index || self.index == self.tracks.len() {
            self.index = self.index.saturating_sub(1);
        }
        self.reset();
    }
    pub fn move_track(&mut self, from: usize, to: usize) {
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return;
        }
        let item = self.tracks.remove(from);
        self.tracks.insert(to, item);
        if self.index == from {
            self.index = to;
        } else if from < self.index && self.index <= to {
            self.index -= 1;
        } else if to <= self.index && self.index < from {
            self.index += 1;
        }
        self.reset();
    }
    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.reset();
    }
    pub fn cycle(&mut self) {
        self.set_mode(match self.mode {
            Mode::Sequential => Mode::Loop,
            Mode::Loop => Mode::Repeat,
            Mode::Repeat => Mode::Shuffle,
            Mode::Shuffle => Mode::Sequential,
        });
    }
}

struct Fade {
    old: Option<Arc<Sink>>,
    since: Instant,
    duration: Duration,
    from: f32,
    to: f32,
}
#[derive(Default)]
pub struct Player {
    stream: Option<OutputStream>,
    sink: Option<Arc<Sink>>,
    duration: u64,
    volume: f32,
    crossfade: f32,
    fade_in: f32,
    fade_out: f32,
    previous: Option<Arc<Sink>>,
    outgoing: Option<Instant>,
    fade: Option<Fade>,
    seek: Option<mpsc::Receiver<Result<()>>>,
}
impl Player {
    pub fn new() -> Self {
        Self {
            volume: 0.4,
            ..Default::default()
        }
    }
    pub fn open(&mut self, path: &Path, autoplay: bool) -> Result<()> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        self.start(
            Decoder::try_from(file).map_err(|e| format!("无法解码：{e}"))?,
            autoplay,
        )
    }
    pub fn open_bytes(&mut self, bytes: Vec<u8>, autoplay: bool) -> Result<()> {
        self.start(
            Decoder::try_from(Cursor::new(bytes)).map_err(|e| format!("无法解码：{e}"))?,
            autoplay,
        )
    }
    pub(crate) fn start(
        &mut self,
        source: impl Source<Item = f32> + Send + 'static,
        autoplay: bool,
    ) -> Result<()> {
        if self.stream.is_none() {
            let mut stream = OutputStreamBuilder::open_default_stream()
                .map_err(|e| format!("无法打开音频输出设备：{e}"))?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        let stream = self.stream.as_ref().ok_or("没有音频设备")?;
        let sink = Arc::new(Sink::connect_new(stream.mixer()));
        if !autoplay {
            sink.pause();
        }
        self.seek = None;
        if let Some(old) = self.sink.take() {
            old.stop();
        }
        let previous = if self.outgoing.is_some() {
            sink.pause();
            None
        } else {
            self.previous.take().filter(|s| autoplay && !s.empty())
        };
        let seconds = if previous.is_some() {
            self.crossfade
        } else {
            self.fade_in
        };
        if autoplay && seconds > 0. {
            self.fade = Some(Fade {
                old: previous,
                since: Instant::now(),
                duration: Duration::from_secs_f32(seconds),
                from: 0.,
                to: 1.,
            });
        } else {
            if let Some(old) = previous {
                old.stop();
            }
            self.fade = None;
        }
        sink.set_volume(if self.fade.is_some() { 0. } else { self.volume });
        self.duration = source
            .total_duration()
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        sink.append(source);
        self.sink = Some(sink);
        Ok(())
    }
    /// 音源就绪前暂存上一首；切换期间进度、歌词和试听起点不再读取旧播放器。
    pub(crate) fn prepare_change(&mut self, blend: bool) {
        if let Some(old) = self.previous.take() {
            old.stop();
        }
        self.fade = None;
        self.outgoing = None;
        self.seek = None;
        if let Some(old) = self.sink.take() {
            if blend
                && !old.is_paused()
                && !old.empty()
                && (self.fade_out > 0.
                    || self.crossfade > 0.
                        && self.duration > old.get_pos().as_millis() as u64 + 1500)
            {
                if self.fade_out > 0. {
                    self.outgoing = Some(Instant::now());
                }
                self.previous = Some(old);
            } else {
                old.stop();
            }
        }
        self.duration = 0;
    }
    pub fn tick(&mut self) {
        // 普通淡入淡出串行执行，智能过渡才让两首同时发声。
        if let Some(start) = self.outgoing {
            let elapsed = start.elapsed().as_secs_f32();
            if elapsed < self.fade_out {
                if let Some(old) = &self.previous {
                    old.set_volume(self.volume * (1. - elapsed / self.fade_out));
                }
                return;
            }
            self.outgoing = None;
            if let Some(old) = self.previous.take() {
                old.stop();
            }
            if let Some(fade) = self.fade.as_mut() {
                fade.since = Instant::now();
            }
            if let Some(s) = &self.sink {
                s.play();
            }
        }
        if let Some(fade) = &self.fade {
            let factor = (fade.since.elapsed().as_secs_f32() / fade.duration.as_secs_f32()).min(1.);
            if let Some(old) = &fade.old {
                old.set_volume(self.volume * (1. - factor));
                if factor >= 1. {
                    old.stop();
                }
            }
            if let Some(s) = &self.sink {
                s.set_volume(self.volume * (fade.from + (fade.to - fade.from) * factor));
                if factor >= 1. && fade.to == 0. {
                    s.pause();
                    s.set_volume(self.volume);
                }
            }
            if factor >= 1. {
                self.fade = None;
            }
        }
    }
    pub fn set_transition(&mut self, mode: &str, seconds: f32, fade_in: f32, fade_out: f32) {
        self.crossfade = if mode == "smart" {
            seconds.clamp(1., 12.)
        } else {
            0.
        };
        self.fade_in = if mode == "fade" {
            fade_in.clamp(0., 3.)
        } else {
            0.
        };
        self.fade_out = if mode == "fade" {
            fade_out.clamp(0., 3.)
        } else {
            0.
        };
    }
    pub(crate) fn fading(&self) -> bool {
        self.fade.is_some() || self.outgoing.is_some()
    }
    pub(crate) fn fading_out(&self) -> bool {
        self.fade.as_ref().is_some_and(|f| f.to == 0.)
    }
    pub(crate) fn fade_pause(&mut self, seconds: Option<f32>) {
        if let Some(old) = self.previous.take() {
            old.stop();
        }
        self.outgoing = None;
        let seconds = seconds.unwrap_or(self.fade_out);
        if seconds <= 0. || !self.playing() || self.volume == 0. {
            self.fade = None;
            self.pause();
            return;
        }
        self.fade = Some(Fade {
            old: None,
            since: Instant::now(),
            duration: Duration::from_secs_f32(seconds),
            from: self.level(),
            to: 0.,
        });
    }
    fn level(&self) -> f32 {
        self.fade.as_ref().map_or(1., |fade| {
            let progress =
                (fade.since.elapsed().as_secs_f32() / fade.duration.as_secs_f32()).min(1.);
            fade.from + (fade.to - fade.from) * progress
        })
    }
    pub(crate) fn resume(&mut self) {
        let from = if self.fading_out() { self.level() } else { 0. };
        self.fade = (self.fade_in > 0.).then(|| Fade {
            old: None,
            since: Instant::now(),
            duration: Duration::from_secs_f32(self.fade_in),
            from,
            to: 1.,
        });
        self.set_volume(self.volume);
        self.play();
    }
    pub fn play(&self) {
        if let Some(s) = &self.sink {
            s.play();
        }
    }
    pub fn pause(&self) {
        if let Some(old) = self.fade.as_ref().and_then(|fade| fade.old.as_ref()) {
            old.stop();
        }
        if let Some(s) = &self.sink {
            s.pause();
        }
    }
    pub fn stop(&mut self) {
        self.prepare_change(false);
    }
    pub(crate) fn volume(&self) -> f32 {
        self.volume
    }
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0., 1.);
        if let Some(s) = &self.previous {
            s.set_volume(self.volume);
        }
        if self.fading() {
            self.tick();
        } else if let Some(s) = &self.sink {
            s.set_volume(self.volume);
        }
    }
    // 仅作用于当前音轨，不改变其他播放器和下一次打开的音频。
    pub(crate) fn set_speed(&self, rate: f32) {
        if let Some(s) = &self.sink {
            s.set_speed(rate);
        }
    }
    pub fn duration(&self) -> u64 {
        self.duration
    }
    pub fn position(&self) -> u64 {
        self.sink
            .as_ref()
            .map_or(0, |s| s.get_pos().as_millis() as u64)
    }
    pub fn playing(&self) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| !s.empty() && (!s.is_paused() || self.outgoing.is_some()))
    }
    pub fn ended(&self) -> bool {
        self.sink.as_ref().is_some_and(|s| s.empty())
    }
    pub fn seek(&mut self, ms: u64) -> Result<()> {
        let sink = self
            .sink
            .as_ref()
            .filter(|s| !s.empty())
            .ok_or("尚无可定位的音频")?
            .clone();
        let (tx, rx) = mpsc::channel();
        self.seek = Some(rx);
        // 设备线程才会确认 seek；不要阻塞主窗口的绘制。
        std::thread::spawn(move || {
            let _ = tx.send(
                sink.try_seek(Duration::from_millis(ms))
                    .map_err(|e| format!("无法定位：{e}")),
            );
        });
        Ok(())
    }
    pub fn take_error(&mut self) -> Option<String> {
        match self.seek.as_ref()?.try_recv() {
            Ok(result) => {
                self.seek = None;
                result.err()
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.seek = None;
                Some("定位线程已退出".into())
            }
            Err(_) => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn queue() -> Queue {
        let mut q = Queue::default();
        q.replace(
            (1..=4)
                .map(|i| Track {
                    id: i.to_string(),
                    ..Default::default()
                })
                .collect(),
            1,
        );
        q
    }
    #[test]
    fn order_and_removal_keep_playing_identity() {
        let mut q = queue();
        q.move_track(0, 3);
        assert_eq!(q.current().unwrap().id, "2");
        q.move_track(0, 2);
        q.remove(0);
        assert_eq!(q.current().unwrap().id, "2");
        q.select(2);
        assert!(!q.advance(true));
        assert!(q.advance(false));
        assert_eq!(q.index, 0);
    }
    #[test]
    fn prefetch_does_not_consume_shuffle_or_play_next() {
        let mut queue = queue();
        queue.mode = Mode::Shuffle;
        let next = queue.upcoming().unwrap();
        assert_ne!(next, queue.index);
        assert_eq!(queue.upcoming(), Some(next));
        queue.advance(true);
        assert_eq!(queue.index, next);
        queue.previous();
        assert_eq!(queue.index, 1);
        queue.play_next(Track {
            id: "manual".into(),
            ..Default::default()
        });
        assert_eq!(queue.upcoming(), Some(2));
        queue.advance(true);
        assert_eq!(queue.current().unwrap().id, "manual");
    }
    #[test]
    fn repeat_manual_next_and_shuffle_back() {
        let mut q = queue();
        q.mode = Mode::Repeat;
        assert!(q.advance(true));
        assert_eq!(q.index, 1);
        q.advance(false);
        assert_eq!(q.index, 2);
        q.cycle();
        q.advance(true);
        assert_ne!(q.index, 2);
        let next = q.index;
        q.previous();
        assert_eq!(q.index, 2);
        q.advance(true);
        assert_eq!(q.index, next);
    }
}
