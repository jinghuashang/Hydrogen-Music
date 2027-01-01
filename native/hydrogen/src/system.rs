use crate::{audio::Mode, Result};
use egui::Context;
#[derive(Clone, Copy)]
pub enum Action {
    Show,
    Toggle,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    SeekForward,
    SeekBack,
    Mode,
    SelectMode(Mode),
    Lyrics,
    LockLyrics,
    Quit,
}

#[cfg(any(windows, target_os = "macos"))]
mod platform {
    use super::*;
    use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use tray_icon::{
        menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
        Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    const MODES: [Mode; 4] = [Mode::Sequential, Mode::Loop, Mode::Repeat, Mode::Shuffle];
    struct Tray {
        _icon: TrayIcon,
        toggle: MenuItem,
        lyrics: CheckMenuItem,
        locked: CheckMenuItem,
        modes: [CheckMenuItem; 4],
        state: Option<(bool, Mode, bool, bool)>,
    }
    const KEYS: [Action; 7] = [
        Action::Toggle,
        Action::Previous,
        Action::Next,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::SeekBack,
        Action::SeekForward,
    ];
    #[derive(Default)]
    pub struct Integration {
        tray: Option<Tray>,
        manager: Option<GlobalHotKeyManager>,
        lyric_key: Option<HotKey>,
        lyric_requested: bool,
        keys: Vec<(HotKey, Action)>,
        registered: bool,
    }
    fn tray() -> Result<Tray> {
        let rgba = image::load_from_memory(include_bytes!("../../../img/icon.png"))
            .map_err(|e| e.to_string())?
            .thumbnail(32, 32)
            .into_rgba8();
        let (w, h) = rgba.dimensions();
        let icon = Icon::from_rgba(rgba.into_raw(), w, h).map_err(|e| e.to_string())?;
        let menu = Menu::new();
        let toggle = MenuItem::with_id("toggle", "播放", true, None);
        let submenu = Submenu::new("播放模式", true);
        let modes = MODES.map(|m| CheckMenuItem::with_id(m.label(), m.label(), true, false, None));
        for item in &modes {
            submenu.append(item).map_err(|e| e.to_string())?;
        }
        let lyrics = CheckMenuItem::with_id("lyrics", "桌面歌词", true, false, None);
        let locked = CheckMenuItem::with_id("lock", "锁定桌面歌词 (Ctrl+Alt+L)", true, false, None);
        menu.append_items(&[
            &toggle,
            &MenuItem::with_id("previous", "上一首", true, None),
            &MenuItem::with_id("next", "下一首", true, None),
            &submenu,
            &PredefinedMenuItem::separator(),
            &lyrics,
            &locked,
            &MenuItem::with_id("show", "显示主窗口", true, None),
            &MenuItem::with_id("quit", "退出", true, None),
        ])
        .map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_tooltip("Hydrogen Music")
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray {
            _icon: icon,
            toggle,
            lyrics,
            locked,
            modes,
            state: None,
        })
    }
    impl Integration {
        pub fn new(_: &Context) -> Self {
            let tray = tray().map_err(|e| eprintln!("系统托盘不可用：{e}")).ok();
            Self {
                tray,
                manager: None,
                lyric_key: None,
                lyric_requested: false,
                keys: Vec::new(),
                registered: false,
            }
        }
        pub fn has_tray(&self) -> bool {
            self.tray.is_some()
        }
        fn manager(&mut self) -> Result<&GlobalHotKeyManager> {
            if self.manager.is_none() {
                self.manager = Some(GlobalHotKeyManager::new().map_err(|e| e.to_string())?);
            }
            Ok(self.manager.as_ref().unwrap())
        }
        pub fn lyric_key_registered(&self) -> bool {
            self.lyric_key.is_some()
        }
        fn lyric_hotkey(&mut self, enabled: bool) {
            if self.lyric_requested == enabled {
                return;
            }
            self.lyric_requested = enabled;
            if enabled {
                let Ok(key) = "CommandOrControl+Alt+L".parse::<HotKey>() else {
                    return;
                };
                if self.manager().is_ok_and(|m| m.register(key).is_ok()) {
                    self.lyric_key = Some(key);
                }
            } else if let (Some(key), Some(manager)) = (self.lyric_key.take(), &self.manager) {
                let _ = manager.unregister(key);
            }
        }
        pub fn sync(&mut self, playing: bool, mode: Mode, lyrics: bool, locked: bool) {
            self.lyric_hotkey(lyrics);
            let Some(tray) = &mut self.tray else {
                return;
            };
            let state = (playing, mode, lyrics, locked);
            if tray.state == Some(state) {
                return;
            }
            tray.state = Some(state);
            tray.toggle.set_text(if playing { "暂停" } else { "播放" });
            tray.lyrics.set_checked(lyrics);
            tray.locked.set_checked(locked);
            for (item, value) in tray.modes.iter().zip(MODES) {
                item.set_checked(mode == value);
            }
        }
        pub fn configure(&mut self, bindings: &[String]) -> Result<()> {
            let mut keys = vec![];
            for (binding, action) in bindings.iter().zip(KEYS) {
                if binding.trim().is_empty() {
                    continue;
                }
                let key: HotKey = binding
                    .parse()
                    .map_err(|_| format!("无法识别快捷键：{binding}"))?;
                if key.mods.is_empty() || keys.iter().any(|(k, _)| k == &key) {
                    return Err("快捷键需含修饰键且不能重复".into());
                }
                keys.push((key, action));
            }
            if self.registered {
                self.hotkeys(false)?;
            }
            self.keys = keys;
            Ok(())
        }
        pub fn hotkeys(&mut self, enabled: bool) -> Result<()> {
            if self.registered == enabled {
                return Ok(());
            }
            if enabled {
                self.manager()?;
                let manager = self.manager.as_ref().unwrap();
                for (i, (key, _)) in self.keys.iter().enumerate() {
                    if let Err(e) = manager.register(*key) {
                        for (prior, _) in &self.keys[..i] {
                            let _ = manager.unregister(*prior);
                        }
                        return Err(format!("注册全局快捷键失败：{e}"));
                    }
                }
            } else if let Some(manager) = &self.manager {
                for (key, _) in &self.keys {
                    let _ = manager.unregister(*key);
                }
            }
            self.registered = enabled;
            Ok(())
        }
        pub fn poll(&mut self) -> Vec<Action> {
            let mut actions = Vec::new();
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if let Some(tray) = &mut self.tray {
                    tray.state = None;
                }
                let action = match event.id.0.as_str() {
                    "show" => Action::Show,
                    "toggle" => Action::Toggle,
                    "previous" => Action::Previous,
                    "next" => Action::Next,
                    "lyrics" => Action::Lyrics,
                    "lock" => Action::LockLyrics,
                    "quit" => Action::Quit,
                    label => match MODES.into_iter().find(|m| m.label() == label) {
                        Some(mode) => Action::SelectMode(mode),
                        None => continue,
                    },
                };
                actions.push(action);
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if matches!(
                    event,
                    TrayIconEvent::DoubleClick {
                        button: tray_icon::MouseButton::Left,
                        ..
                    }
                ) {
                    actions.push(Action::Show);
                }
            }
            while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                if event.state() != HotKeyState::Pressed {
                    continue;
                }
                if self.lyric_key.is_some_and(|key| key.id() == event.id()) {
                    actions.push(Action::LockLyrics);
                } else if self.registered {
                    if let Some((_, action)) = self.keys.iter().find(|(k, _)| k.id() == event.id())
                    {
                        actions.push(*action);
                    }
                }
            }
            actions
        }
    }
    impl Drop for Integration {
        fn drop(&mut self) {
            self.lyric_hotkey(false);
            let _ = self.hotkeys(false);
        }
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;
    #[derive(Default)]
    pub struct Integration;
    impl Integration {
        pub fn new(_: &Context) -> Self {
            Self
        }
        pub fn has_tray(&self) -> bool {
            false
        }
        pub fn lyric_key_registered(&self) -> bool {
            false
        }
        pub fn sync(&mut self, _: bool, _: Mode, _: bool, _: bool) {}
        pub fn configure(&mut self, _: &[String]) -> Result<()> {
            if cfg!(target_os = "linux") {
                Ok(())
            } else {
                Err("平台不支持全局快捷键".into())
            }
        }
        pub fn hotkeys(&mut self, _: bool) -> Result<()> {
            Err("此平台请使用窗口内快捷键".into())
        }
        pub fn poll(&mut self) -> Vec<Action> {
            vec![]
        }
    }
}
pub use platform::Integration;
