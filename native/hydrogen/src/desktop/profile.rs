use crate::{audio::Queue, number, text, Result, Track};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Profile {
    pub roots: Vec<PathBuf>,
    pub download_dir: Option<PathBuf>,
    pub video_dir: Option<PathBuf>,
    pub videos: super::background::VideoLinks,
    pub music_video: bool,
    pub quality: String,
    pub volume: f32,
    pub transition_mode: String,
    pub transition: f32,
    pub fade_in_duration: f32,
    pub fade_out_duration: f32,
    pub lyric_completion: bool,
    pub lyric_size: f32,
    pub translation_size: f32,
    pub romanization_size: f32,
    pub lyric_blur: bool,
    pub cover_blur: bool,
    pub lyric_interlude: u32,
    pub hide_original: bool,
    pub show_translation: bool,
    pub show_romanization: bool,
    pub overlay: bool,
    pub overlay_settings: super::overlay::OverlaySettings,
    pub overlay_locked: bool,
    pub taskbar: bool,
    pub tray_close: bool,
    pub shortcuts: bool,
    pub bindings: [String; 7],
    pub local_bindings: [String; 7],
    pub remember: bool,
    pub save_info: bool,
    pub save_cover: bool,
    pub save_lyrics: bool,
    pub queue: Queue,
    pub position: u64,
    pub history: Vec<Track>,
    pub favorites: Vec<Track>,
    pub custom_font: Option<PathBuf>,
    pub sleep_minutes: u32,
    // 搜索框建议条数与独立版的结果分页大小互不影响；缺失字段用 0 识别旧版。
    #[serde(default)]
    pub search_limit: usize,
    pub page_size: usize,
    pub auto_update: bool,
    pub update_source: String,
    pub auto_mirror: bool,
    pub github_mirror: String,
    pub update_proxy: String,
    pub log_to_file: bool,
    pub preview_updates: bool,
    pub navigation: [bool; 6],
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            roots: vec![],
            download_dir: None,
            video_dir: None,
            videos: Default::default(),
            music_video: false,
            quality: "standard".into(),
            volume: 0.4,
            transition_mode: "smart".into(),
            transition: 4.0,
            fade_in_duration: 0.4,
            fade_out_duration: 0.2,
            lyric_completion: false,
            lyric_size: 20.0,
            translation_size: 14.0,
            romanization_size: 12.0,
            lyric_blur: false,
            cover_blur: false,
            lyric_interlude: 13,
            hide_original: false,
            show_translation: true,
            show_romanization: false,
            overlay: false,
            overlay_settings: Default::default(),
            overlay_locked: false,
            taskbar: false,
            tray_close: false,
            shortcuts: false,
            local_bindings: super::shortcuts::defaults(),
            bindings: ["P", "Left", "Right", "Up", "Down", "[", "]"]
                .map(|s| format!("CommandOrControl+Alt+{s}")),
            remember: false,
            save_info: false,
            save_cover: false,
            save_lyrics: false,
            queue: Queue::default(),
            position: 0,
            search_limit: 10,
            history: vec![],
            favorites: vec![],
            custom_font: None,
            sleep_minutes: 30,
            page_size: 10,
            auto_update: false,
            update_source: "github".into(),
            auto_mirror: true,
            github_mirror: String::new(),
            update_proxy: String::new(),
            log_to_file: false,
            preview_updates: env!("CARGO_PKG_VERSION_PRE").starts_with("preview."),
            navigation: [true; 6],
        }
    }
}

impl Profile {
    pub fn load(dir: &Path) -> Result<Self> {
        let file = dir.join("profile.json");
        let mut profile: Self = match fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|_| format!("无法解析 {}，未覆盖原文件", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.to_string()),
        };
        profile.volume = profile.volume.clamp(0.0, 1.0);
        if !matches!(
            profile.transition_mode.as_str(),
            "smart" | "fade" | "gapless" | "off"
        ) {
            profile.transition_mode = "smart".into();
        }
        // 独立版旧配置用 0 表示不交叉淡化，迁移时不能重新开启。
        if profile.transition <= 0. && profile.transition_mode == "smart" {
            profile.transition_mode = "off".into();
            profile.transition = 4.;
        }
        profile.transition = profile.transition.clamp(0.1, 10.0);
        profile.fade_in_duration = profile.fade_in_duration.clamp(0.1, 2.0);
        profile.fade_out_duration = profile.fade_out_duration.clamp(0.1, 1.0);
        profile.page_size = profile.page_size.clamp(10, 200);
        profile.search_limit = if profile.search_limit == 0 {
            profile.page_size.min(20)
        } else {
            profile.search_limit.min(20)
        };
        if !matches!(profile.update_source.as_str(), "github" | "githubMirror") {
            profile.update_source = "github".into();
        }
        profile.lyric_size = profile.lyric_size.clamp(14.0, 55.0);
        profile.translation_size = profile.translation_size.clamp(8.0, 55.0);
        profile.romanization_size = profile.romanization_size.clamp(8.0, 55.0);
        if profile.queue.index >= profile.queue.tracks.len() {
            profile.queue.index = 0;
            profile.position = 0;
        }
        Ok(profile)
    }

    pub fn apply_transition(&self, player: &mut crate::audio::Player) {
        player.set_transition(
            &self.transition_mode,
            self.transition,
            self.fade_in_duration,
            self.fade_out_duration,
        );
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut tmp, self).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(dir.join("profile.json"))
            .map_err(|e| e.error.to_string())?;
        Ok(())
    }

    // 只读导入指定文件，绝不复制 Cookie、网络参数或用户未选择的目录。
    pub fn import(&mut self, file: &Path) -> Result<String> {
        let doc: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
            .map_err(|_| "不是有效的 JSON 文件")?;
        if let Some(s) = doc.get("settings").filter(|s| s["local"].is_object()) {
            let local = &s["local"];
            let music = &s["music"];
            super::shortcuts::import(s, self);
            let other = &s["other"];
            self.overlay_settings.import(other);
            self.taskbar = other["taskbarLyric"].as_bool().unwrap_or(self.taskbar);
            self.music_video = music["musicVideo"].as_bool().unwrap_or(self.music_video);
            if let Some(folder) = local["videoFolder"]
                .as_str()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                self.video_dir = Some(folder);
            }
            self.cover_blur = music["coverBlur"].as_bool().unwrap_or(self.cover_blur);
            self.lyric_blur = music["lyricBlur"].as_bool().unwrap_or(self.lyric_blur);
            let search_limit = number(&music["searchResultLimit"]);
            if search_limit != 0 {
                self.search_limit = search_limit.clamp(1, 20) as usize;
            }
            let mode = match music["transitionMode"].as_str() {
                Some(mode @ ("smart" | "fade" | "gapless" | "off")) => mode,
                _ if music["smartTransition"] == false => {
                    if music["gaplessEnabled"] == true {
                        "gapless"
                    } else if music["fadeEnabled"] == true {
                        "fade"
                    } else {
                        "off"
                    }
                }
                _ => "smart",
            };
            mode.clone_into(&mut self.transition_mode);
            for (key, seconds, max) in [
                ("transitionDuration", &mut self.transition, 10.),
                ("fadeInDuration", &mut self.fade_in_duration, 2.),
                ("fadeOutDuration", &mut self.fade_out_duration, 1.),
            ] {
                let v = &music[key];
                if let Some(n) = v
                    .as_f64()
                    .or_else(|| v.as_str()?.parse().ok())
                    .filter(|x| x.is_finite() && *x > 0.)
                {
                    *seconds = n.clamp(0.1, max) as f32;
                }
            }
            if let Some(enabled) = music["lyricCompletion"].as_bool() {
                self.lyric_completion = enabled;
            }
            if let Some(seconds) = music
                .get("lyricInterlude")
                .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
            {
                self.lyric_interlude = seconds.min(3600) as u32;
            }
            if let Some(list) = local["localFolder"].as_array() {
                for root in list.iter().filter_map(Value::as_str).map(PathBuf::from) {
                    if root.is_absolute() && !self.roots.contains(&root) {
                        self.roots.push(root)
                    }
                }
            }
            if let Some(path) = local["downloadFolder"]
                .as_str()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                self.download_dir = Some(path);
            }
            self.save_cover = local["downloadCover"].as_bool().unwrap_or(self.save_cover);
            self.save_info = local["downloadInfo"].as_bool().unwrap_or(self.save_info);
            self.save_lyrics = local["downloadLyric"].as_bool().unwrap_or(self.save_lyrics);
            if let Some(level) = s["music"]["level"].as_str() {
                self.quality = level.into();
            }
            if let Some("minimize" | "quit") = other["quitApp"].as_str() {
                self.tray_close = other["quitApp"] == "minimize";
            }
            if let Some("stable" | "preview") = other["updateChannel"].as_str() {
                self.preview_updates = other["updateChannel"] == "preview";
            }
            // 导入组合时可关闭全局按键，但不因打开外部文件而主动注册。
            if other["globalShortcuts"] == false {
                self.shortcuts = false;
            }
            for (key, size) in [
                ("tlyricSize", &mut self.translation_size),
                ("rlyricSize", &mut self.romanization_size),
            ] {
                let value = number(&music[key]);
                if value != 0 {
                    *size = value.clamp(8, 55) as f32;
                }
            }
            let size = number(&s["music"]["lyricSize"]);
            if size > 0 {
                self.lyric_size = (size as f32).clamp(14.0, 55.0)
            }
            return Ok("已导入旧版曲库目录和播放偏好".into());
        }
        if doc["musicVideo"].is_array() {
            let count = self.videos.import(&doc)?;
            return Ok(format!("已导入 {count} 首歌曲的视频关联"));
        }
        if let Some(list) = doc
            .pointer("/playlist/songList")
            .or_else(|| doc.get("songList"))
            .and_then(Value::as_array)
        {
            let mut items = Vec::new();
            for row in list {
                if row["type"] == "local" {
                    let path = PathBuf::from(text(row, &["/url"]));
                    if path.is_absolute() && path.is_file() {
                        items.push(crate::library::read_track(&path)?);
                    }
                } else {
                    items.extend(crate::tracks(row));
                }
            }
            if items.is_empty() {
                return Err("队列中没有可导入的歌曲".into());
            }
            self.queue.replace(items, 0);
            self.position = 0;
            return Ok(format!("已导入 {} 首歌曲", self.queue.tracks.len()));
        }
        Err("请选择旧版 settings.json、lastPlaylist.json 或 musicVideo.json".into())
    }
}

pub(super) fn credentials(dir: &Path) -> Result<keyring::Entry> {
    // 使用独立的应用标识和配置目录，绝不读取 Electron 的账号存储。
    use sha2::{Digest, Sha256};
    let id = Sha256::digest(dir.as_os_str().as_encoded_bytes());
    keyring::Entry::new("Hydrogen Music Rust", &format!("Netease:{id:x}"))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_independent_and_electron_search_and_transition_settings() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("profile.json"),
            br#"{"transition":0,"pageSize":65}"#,
        )
        .unwrap();
        let mut profile = Profile::load(d.path()).unwrap();
        assert_eq!(profile.transition_mode, "off");
        assert_eq!(profile.search_limit, 20);
        let source = d.path().join("settings.json");
        fs::write(&source, br#"{"settings":{"music":{"searchResultLimit":3,"smartTransition":false,"fadeEnabled":true,"fadeInDuration":"0.8","fadeOutDuration":0.5,"lyricCompletion":true},"local":{},"other":{"updateChannel":"preview","quitApp":"minimize","updateProxy":"https://example.net/"}}}"#).unwrap();
        profile.import(&source).unwrap();
        profile.save(d.path()).unwrap();
        let loaded = Profile::load(d.path()).unwrap();
        assert_eq!((loaded.search_limit, loaded.page_size), (3, 65));
        assert_eq!(loaded.transition_mode, "fade");
        assert_eq!(
            (loaded.fade_in_duration, loaded.fade_out_duration),
            (0.8, 0.5)
        );
        assert!(loaded.lyric_completion && loaded.preview_updates && loaded.tray_close);
        assert!(loaded.update_proxy.is_empty());
    }

    #[test]
    fn import_keeps_unknown_fields_and_credentials_out_of_new_profile() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("settings.json");
        let legacy = serde_json::json!({"settings":{"music":{"level":"lossless","lyricSize":"23","tlyricSize":"15","rlyricSize":11,"lyricInterlude":"17","coverBlur":true,"lyricBlur":false},"local":{"localFolder":[d.path()]},"cookie":"not-a-session"}});
        let raw = serde_json::to_vec(&legacy).unwrap();
        fs::write(&file, &raw).unwrap();
        let mut p = Profile::default();
        p.import(&file).unwrap();
        p.save(d.path()).unwrap();
        let loaded = Profile::load(d.path()).unwrap();
        assert_eq!(loaded.roots, [d.path()]);
        assert_eq!(loaded.quality, "lossless");
        assert_eq!(
            (
                loaded.lyric_size,
                loaded.translation_size,
                loaded.romanization_size
            ),
            (23., 15., 11.)
        );
        assert_eq!(loaded.lyric_interlude, 17);
        assert!(loaded.cover_blur && !loaded.lyric_blur);
        assert_eq!(fs::read(file).unwrap(), raw);
        assert!(!fs::read_to_string(d.path().join("profile.json"))
            .unwrap()
            .contains("not-a-session"));
    }
}
