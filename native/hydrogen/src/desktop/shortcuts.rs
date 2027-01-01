use super::*;
use egui::{
    vec2, Align2, Color32, CursorIcon, Event, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui,
};
use panels::{field_button, group_title};

const COMMANDS: [(&str, &str, Action); 7] = [
    ("play", "播放/暂停", Action::Toggle),
    ("last", "上一首", Action::Previous),
    ("next", "下一首", Action::Next),
    ("volumeUp", "增加音量", Action::VolumeUp),
    ("volumeDown", "减少音量", Action::VolumeDown),
    ("processBack", "后退(3s)", Action::SeekBack),
    ("processForward", "快进(3s)", Action::SeekForward),
];

pub(super) fn defaults() -> [String; 7] {
    ["P", "Left", "Right", "Up", "Down", "[", "]"].map(|key| format!("CommandOrControl+{key}"))
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
struct Combo {
    ctrl: bool,
    command: bool,
    alt: bool,
    shift: bool,
    key: Key,
}

impl Combo {
    fn pressed(key: Key, m: Modifiers) -> Self {
        Self {
            ctrl: m.ctrl || m.command && !m.mac_cmd,
            command: m.mac_cmd,
            alt: m.alt,
            shift: m.shift,
            key,
        }
    }
    fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split('+').map(str::trim);
        let name = parts.next_back()?;
        let key = Key::from_name(name.strip_prefix("num").unwrap_or(name))?;
        let mut result = Self::pressed(key, Modifiers::NONE);
        for part in parts {
            let flag = match part {
                "Control" | "Ctrl" => &mut result.ctrl,
                "Command" | "Cmd" => &mut result.command,
                "CommandOrControl" | "CmdOrCtrl" => {
                    if cfg!(target_os = "macos") {
                        &mut result.command
                    } else {
                        &mut result.ctrl
                    }
                }
                "Alt" => &mut result.alt,
                "Shift" => &mut result.shift,
                _ => return None,
            };
            if *flag {
                return None;
            }
            *flag = true;
        }
        Some(result)
    }
    fn binding(self) -> String {
        let mut value = String::new();
        for (pressed, name) in [
            (self.command, "Command+"),
            (self.ctrl, "Control+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if pressed {
                value.push_str(name);
            }
        }
        value.push_str(match self.key {
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::Backtick => "`",
            Key::Equals => "=",
            Key::Minus => "-",
            Key::Comma => ",",
            Key::Period => ".",
            Key::Slash => "/",
            Key::Backslash => "\\",
            Key::Semicolon => ";",
            Key::Quote => "'",
            key => key.name(),
        });
        value
    }
    fn reserved(self) -> bool {
        self.key == Key::Escape
            || (self.alt
                && !self.ctrl
                && !self.command
                && !self.shift
                && matches!(self.key, Key::ArrowLeft | Key::ArrowRight))
            || matches!(self.key, Key::O | Key::L)
                && !self.shift
                && self.alt == (self.key == Key::L)
                && (self.command || self.ctrl)
    }
}

fn display(binding: &str) -> String {
    if binding.is_empty() {
        return "未绑定".into();
    }
    binding
        .split('+')
        .map(|part| match part {
            "CommandOrControl" if cfg!(target_os = "macos") => "Cmd",
            "CommandOrControl" | "Control" => "Ctrl",
            "Command" => "Cmd",
            "Left" => "←",
            "Right" => "→",
            "Up" => "↑",
            "Down" => "↓",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            "Space" => "空格",
            other => other
                .strip_prefix("Numpad")
                .or_else(|| other.strip_prefix("num"))
                .unwrap_or(other),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn validate(local: &[String; 7], global: &[String; 7]) -> Result<()> {
    let mut seen = [None; 14];
    for (i, binding) in local.iter().chain(global).enumerate() {
        if binding.is_empty() {
            continue;
        }
        let combo = Combo::parse(binding).ok_or_else(|| format!("无法识别快捷键：{binding}"))?;
        if combo.reserved() {
            return Err("该按键用于返回、打开文件或解锁歌词".into());
        }
        if i >= 7 {
            if !combo.ctrl && !combo.command && !combo.alt && !combo.shift {
                return Err("全局快捷键需要修饰键".into());
            }
            #[cfg(any(windows, target_os = "macos"))]
            binding
                .parse::<global_hotkey::hotkey::HotKey>()
                .map_err(|_| format!("无法注册全局快捷键：{binding}"))?;
        }
        if seen[..i].contains(&Some(combo)) {
            return Err(format!("快捷键重复：{}", display(binding)));
        }
        seen[i] = Some(combo);
    }
    Ok(())
}

pub(super) fn import(settings: &Value, profile: &mut Profile) {
    let Some(list) = settings["shortcuts"].as_array() else {
        return;
    };
    let mut local = profile.local_bindings.clone();
    let mut global = profile.bindings.clone();
    for row in list {
        let Some(i) = COMMANDS
            .iter()
            .position(|(id, _, _)| row["id"].as_str() == Some(*id))
        else {
            continue;
        };
        for (key, binding) in [
            ("shortcut", &mut local[i]),
            ("globalShortcut", &mut global[i]),
        ] {
            if let Some(value) = row[key].as_str() {
                value.clone_into(binding);
            }
        }
    }
    if validate(&local, &global).is_ok() {
        if profile.bindings != global {
            profile.shortcuts = false;
        }
        profile.local_bindings = local;
        profile.bindings = global;
    }
}

fn action(bindings: &[String; 7], combo: Combo) -> Option<Action> {
    if let Some(i) = bindings.iter().position(|s| Combo::parse(s) == Some(combo)) {
        return Some(COMMANDS[i].2);
    }
    if combo.alt || combo.shift || combo.ctrl || combo.command {
        return None;
    }
    match combo.key {
        Key::Space | Key::F5 => Some(Action::Toggle),
        Key::ArrowLeft => Some(Action::SeekBack),
        Key::ArrowRight => Some(Action::SeekForward),
        Key::ArrowUp => Some(Action::VolumeUp),
        Key::ArrowDown => Some(Action::VolumeDown),
        _ => None,
    }
}

impl App {
    pub(super) fn handle_shortcuts(&mut self, ctx: &Context) {
        let pressed = ctx.input(|input| {
            input.events.iter().find_map(|e| match e {
                Event::Key {
                    key,
                    physical_key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                } => Some(Combo::pressed(physical_key.unwrap_or(*key), *modifiers)),
                _ => None,
            })
        });
        let Some(combo) = pressed else { return };
        if combo.key == Key::O && (combo.ctrl || combo.command) && !combo.alt && !combo.shift {
            self.pick_files();
        } else if let Some(a) = action(&self.profile.local_bindings, combo) {
            self.control(a);
        }
    }

    fn set_shortcuts(
        &mut self,
        local: [String; 7],
        global: [String; 7],
        enabled: bool,
    ) -> Result<()> {
        validate(&local, &global)?;
        if global != self.profile.bindings
            || enabled != self.profile.shortcuts
            || self.recording.is_some()
        {
            self.shell.configure(&global)?;
            if enabled {
                self.shell.hotkeys(true)?;
            }
        }
        self.profile.local_bindings = local;
        self.profile.bindings = global;
        self.profile.shortcuts = enabled;
        Ok(())
    }

    // 先于滚动区域和输入框取走录制按键，防止 PageUp、方向键与播放器同时响应。
    pub(super) fn capture_shortcut(&mut self, ui: &Ui) {
        let Some((i, global)) = self.recording else {
            return;
        };
        let (cancel, key) = ui.input_mut(|input| {
            let mut pressed = None;
            let cancel = input.pointer.any_pressed() || !input.focused;
            if !cancel {
                input.events.retain(|event| match event {
                    Event::Key {
                        key,
                        physical_key,
                        modifiers,
                        pressed: true,
                        repeat,
                        ..
                    } => {
                        if !repeat && pressed.is_none() {
                            pressed =
                                Some(Combo::pressed(physical_key.unwrap_or(*key), *modifiers));
                        }
                        false
                    }
                    Event::Text(_) => false,
                    _ => true,
                });
            }
            (cancel, pressed)
        });
        if cancel || key.is_some_and(|c| c.key == Key::Escape) {
            self.recording = None;
            if self.profile.shortcuts {
                if let Err(e) = self.shell.hotkeys(true) {
                    self.profile.shortcuts = false;
                    self.notify(e);
                    self.changed();
                }
            }
            return;
        }
        let Some(combo) = key else { return };
        let binding = match combo.key {
            Key::Backspace if !combo.ctrl && !combo.command && !combo.shift && !combo.alt => {
                String::new()
            }
            Key::Enter | Key::Tab | Key::Copy | Key::Paste | Key::Cut | Key::BrowserBack => return,
            _ => combo.binding(),
        };
        if self.bind_shortcut(i, global, binding) {
            self.changed();
        }
    }

    fn bind_shortcut(&mut self, i: usize, global: bool, binding: String) -> bool {
        let mut local = self.profile.local_bindings.clone();
        let mut all = self.profile.bindings.clone();
        if global {
            all[i] = binding;
        } else {
            local[i] = binding;
        }
        self.commit_shortcuts(local, all, self.profile.shortcuts)
    }

    pub(super) fn shortcut_settings(&mut self, ui: &mut Ui) -> bool {
        group_title(ui, "快捷键");
        let mut changed = false;
        let supported = cfg!(any(windows, target_os = "macos"));
        let mut enabled = supported && self.profile.shortcuts;
        if supported && panels::switch(ui, "开启全局快捷键", &mut enabled) {
            changed |= self.commit_shortcuts(
                self.profile.local_bindings.clone(),
                self.profile.bindings.clone(),
                enabled,
            );
            enabled = self.profile.shortcuts;
        }
        let width = ((ui.available_width() - 160.) * 0.5).clamp(110., 200.);
        let row = |ui: &mut Ui, height| {
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
            [
                Rect::from_min_size(rect.min, vec2(130., height)),
                Rect::from_min_size(rect.min + vec2(145., 0.), vec2(width, height)),
                Rect::from_min_size(rect.min + vec2(160. + width, 0.), vec2(width, height)),
            ]
        };
        let text = |ui: &Ui, rect: Rect, label: &str, active| {
            theme::label_at(
                ui,
                rect.shrink2(vec2(6., 0.)),
                label,
                14.,
                if active {
                    theme::INK
                } else {
                    Color32::from_black_alpha(128)
                },
                Align2::LEFT_CENTER,
            );
        };
        let [name, local, all] = row(ui, 20.);
        text(ui, name, "功能说明", true);
        text(ui, local, "快捷键", true);
        if supported {
            text(ui, all, "全局快捷键", enabled);
        }
        // 原版先快进后后退；磁盘和系统托盘仍沿用独立版既有索引。
        for i in [0, 1, 2, 3, 4, 6, 5] {
            ui.add_space(15.);
            let [name, local, all] = row(ui, 32.);
            if !ui.is_rect_visible(name) {
                continue;
            }
            text(ui, name, COMMANDS[i].1, true);
            for (global, field) in [(false, local), (true, all)] {
                if global && !supported {
                    continue;
                }
                let active = !global || enabled;
                let recording = self.recording == Some((i, global));
                let id = ui.id().with(("shortcut", i, global));
                let r = ui.interact(
                    field,
                    id,
                    if active {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                ui.painter().rect_filled(
                    field,
                    0.,
                    Color32::from_white_alpha(if active { 89 } else { 44 }),
                );
                if recording || r.has_focus() {
                    ui.painter().rect_stroke(
                        field,
                        0.,
                        Stroke::new(1_f32, theme::INK),
                        StrokeKind::Outside,
                    );
                }
                let value = if global {
                    &self.profile.bindings[i]
                } else {
                    &self.profile.local_bindings[i]
                };
                text(ui, field, &display(value), active);
                if active {
                    let r = r
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("点击后按组合键；Esc 取消，退格或右键清除绑定");
                    if r.clicked() {
                        r.surrender_focus();
                        if self.profile.shortcuts {
                            if let Err(e) = self.shell.hotkeys(false) {
                                self.notify(e);
                                continue;
                            }
                        }
                        self.recording = Some((i, global));
                    } else if r.secondary_clicked() {
                        changed |= self.bind_shortcut(i, global, String::new());
                    }
                }
            }
        }
        ui.add_space(15.);
        if field_button(ui, "恢复默认快捷键", 120.).clicked() {
            changed |= self.commit_shortcuts(defaults(), Profile::default().bindings, enabled);
        }
        ui.add_space(8.);
        ui.weak("空格 / F5 播放暂停　　Ctrl / Cmd + O 打开文件");
        ui.add_space(32.);
        changed
    }

    fn commit_shortcuts(&mut self, local: [String; 7], global: [String; 7], enabled: bool) -> bool {
        let result = self.set_shortcuts(local, global, enabled);
        self.recording = None;
        match result {
            Ok(()) => true,
            Err(e) => {
                let restore = self.shell.configure(&self.profile.bindings).and_then(|_| {
                    if self.profile.shortcuts {
                        self.shell.hotkeys(true)
                    } else {
                        Ok(())
                    }
                });
                match restore {
                    Ok(()) => {
                        self.notify(e);
                        false
                    }
                    Err(reason) => {
                        self.profile.shortcuts = false;
                        self.notify(format!("{e}；恢复全局快捷键失败：{reason}"));
                        true
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_modifier_matching_and_function_keys_survive_settings_import() {
        let mut profile = Profile::default();
        import(
            &json!({"shortcuts":[{"id":"processForward","shortcut":"Control+PageUp"},{"id":"processBack","shortcut":"Control+PageDown"}]}),
            &mut profile,
        );
        let local = &profile.local_bindings;
        assert_eq!(display(&local[6]), "Ctrl + PgUp");
        assert!(matches!(
            action(local, Combo::pressed(Key::PageUp, Modifiers::CTRL)),
            Some(Action::SeekForward)
        ));
        assert!(matches!(
            action(local, Combo::pressed(Key::PageDown, Modifiers::CTRL)),
            Some(Action::SeekBack)
        ));
        assert!(action(
            local,
            Combo::pressed(Key::PageUp, Modifiers::CTRL | Modifiers::ALT)
        )
        .is_none());
        assert!(action(local, Combo::pressed(Key::CloseBracket, Modifiers::CTRL)).is_none());
        assert!(matches!(
            action(local, Combo::pressed(Key::F5, Modifiers::NONE)),
            Some(Action::Toggle)
        ));
        for key in [
            Key::Home,
            Key::End,
            Key::Insert,
            Key::Delete,
            Key::OpenBracket,
            Key::CloseBracket,
        ] {
            let combo = Combo::pressed(key, Modifiers::CTRL | Modifiers::SHIFT);
            assert_eq!(Combo::parse(&combo.binding()), Some(combo));
        }
        let mut duplicate = local.clone();
        duplicate[0] = "Ctrl+PageUp".into();
        assert!(validate(&duplicate, &profile.bindings).is_err());
    }
}
