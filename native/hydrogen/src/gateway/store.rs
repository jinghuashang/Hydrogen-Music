use super::{Api, FORBIDDEN, INTERNAL, INVALID, MISSING};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufWriter, Write},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
};

pub(super) struct Store {
    dir: PathBuf,
    pub(super) roots: Vec<PathBuf>,
    authenticated: bool,
    pub(super) generations: [AtomicU64; 2],
    pub(super) scans: [tokio::sync::Mutex<()>; 2],
    data: Mutex<Data>,
}

pub(super) struct Data {
    pub(super) settings: Value,
    // The administrator's configuration must not become writable via set-settings,
    // including after a restart or after HYDROGEN_MUSIC_DIR has been removed.
    admin: Value,
    profile_session: Value,
}

pub(super) fn decoded(payload: Value) -> Api<Value> {
    match payload {
        Value::String(s) => serde_json::from_str(&s).map_err(|_| INVALID),
        v => Ok(v),
    }
}

fn defaults() -> Value {
    let shortcuts: Vec<_> = [
        ("play", "播放/暂停", "P"),
        ("last", "上一首", "Left"),
        ("next", "下一首", "Right"),
        ("volumeUp", "增加音量", "Up"),
        ("volumeDown", "减少音量", "Down"),
        ("processForward", "快进(3s)", "]"),
        ("processBack", "后退(3s)", "["),
    ]
    .into_iter()
    .map(|(id, name, key)| {
        json!({
            "id":id, "name":name, "shortcut":format!("CommandOrControl+{key}"),
            "globalShortcut":format!("CommandOrControl+Alt+{key}")
        })
    })
    .collect();
    json!({
        "music":{"transitionMode":"smart","transitionDuration":4,"fadeInDuration":0.4,"fadeOutDuration":0.2,"level":"standard","lyricSize":"20","tlyricSize":"14","rlyricSize":"12","lyricInterlude":13,"coverBlur":false,"lyricBlur":false,"musicVideo":false},
        "local":{"videoFolder":null,"downloadFolder":null,"localFolder":[],"syncProfileToNas":false,"downloadCover":false,"downloadInfo":false,"downloadLyric":false},
        "shortcuts":shortcuts,
        "other":{"globalShortcuts":true,"quitApp":"minimize","updateProxy":"","externalUnblockUrl":"","updateSource":"official","logToFile":false},
        "unblock":{"enabled":true}
    })
}

fn merge(base: &mut Value, next: Value) -> Api<()> {
    if let Value::Object(dest) = base {
        let Value::Object(source) = next else {
            return Err(INVALID);
        };
        for (key, value) in source {
            if let Some(prev) = dest.get_mut(&key) {
                merge(prev, value)?;
            } else {
                dest.insert(key, value);
            }
        }
    } else {
        *base = next;
    }
    Ok(())
}

fn read(path: &Path) -> Api<Value> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
        Ok(meta) if meta.is_file() => (),
        _ => return Err(INTERNAL),
    }
    let bytes = fs::read(path).map_err(|_| INTERNAL)?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| INTERNAL)?;
    if data.is_object() {
        Ok(data)
    } else {
        Err(INTERNAL)
    }
}

fn folders(local: &Value) -> Value {
    json!({"downloadFolder":local["downloadFolder"],"localFolder":local["localFolder"],"videoFolder":local["videoFolder"]})
}

fn configured(local: &Value) -> Api<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for item in local["localFolder"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .chain([&local["downloadFolder"]])
    {
        if item.is_null() || item == "" {
            continue;
        }
        let path = Path::new(item.as_str().ok_or(INVALID)?);
        if !path.is_absolute() {
            return Err(INVALID);
        }
        paths.push(path.to_owned());
    }
    Ok(paths)
}

impl Store {
    pub(super) fn open(
        dir: PathBuf,
        music: Option<PathBuf>,
        authenticated: bool,
    ) -> crate::Result<Self> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dir = dir.canonicalize().map_err(|e| e.to_string())?;
        let mut doc = read(&dir.join("settings.json")).map_err(|_| "无法读取 settings.json")?;
        let mut settings = defaults();
        if let Some(saved) = doc.get_mut("settings") {
            merge(&mut settings, saved.take()).map_err(|_| "settings.json 格式错误")?;
        }
        let local = &mut settings["local"];
        let admin = folders(local);
        let mut roots = Vec::new();
        if let Some(path) = music {
            if !path.is_absolute() || !path.is_dir() {
                return Err("HYDROGEN_MUSIC_DIR 必须是存在的绝对目录".into());
            }
            let root = path.canonicalize().map_err(|e| e.to_string())?;
            local["localFolder"] = json!([root]);
            local["downloadFolder"] = json!(root);
            roots.push(root);
        } else {
            for path in configured(local).map_err(|_| "音乐目录必须为绝对路径")? {
                if let Ok(path) = path.canonicalize() {
                    if path.is_dir() && !roots.contains(&path) {
                        roots.push(path);
                    }
                }
            }
            // Only the roots that actually exist at startup can confer authority.
            local["localFolder"]
                .as_array_mut()
                .unwrap()
                .retain_mut(|p| {
                    let Some(path) = p
                        .as_str()
                        .and_then(|s| fs::canonicalize(s).ok())
                        .filter(|p| roots.contains(p))
                    else {
                        return false;
                    };
                    *p = json!(path);
                    true
                });
            local["downloadFolder"] = json!(local["downloadFolder"]
                .as_str()
                .and_then(|s| fs::canonicalize(s).ok())
                .filter(|p| roots.contains(p)));
        }
        local["videoFolder"] = Value::Null;
        if !authenticated {
            local["syncProfileToNas"] = Value::Bool(false);
        }
        if let Some(selection) = doc.get_mut("webFolders") {
            if validate_folders(selection, &roots).is_ok() {
                for key in ["localFolder", "downloadFolder", "videoFolder"] {
                    local[key] = selection[key].take();
                }
            }
        }
        Ok(Self {
            dir,
            roots,
            authenticated,
            generations: Default::default(),
            scans: Default::default(),
            data: Mutex::new(Data {
                settings,
                admin,
                profile_session: Value::Null,
            }),
        })
    }

    pub(super) fn static_dir(&self, path: PathBuf) -> crate::Result<PathBuf> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if self.dir.starts_with(&path)
            || self
                .roots
                .iter()
                .any(|r| r.starts_with(&path) || path.starts_with(r))
        {
            return Err("静态资源目录不能暴露数据或音乐目录".into());
        }
        // ServeDir assumes its entire tree is trusted; reject symlinks and junctions.
        let mut pending = vec![path.clone()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                if kind.is_symlink()
                    || !entry
                        .path()
                        .canonicalize()
                        .is_ok_and(|p| p.starts_with(&path))
                {
                    return Err("静态资源目录中不允许外部链接".into());
                }
                if kind.is_dir() {
                    pending.push(entry.path());
                }
            }
        }
        Ok(path)
    }

    pub(super) fn lock(&self) -> Api<MutexGuard<'_, Data>> {
        self.data.lock().map_err(|_| INTERNAL)
    }
    pub(super) fn load(&self, file: &'static str) -> Api<Value> {
        read(&self.dir.join(file))
    }
    pub(super) fn save(&self, file: &'static str, doc: &Value) -> Api<()> {
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| INTERNAL)?;
        let mut out = BufWriter::new(temp.as_file_mut());
        serde_json::to_writer(&mut out, doc).map_err(|_| INTERNAL)?;
        out.flush().map_err(|_| INTERNAL)?;
        drop(out);
        temp.as_file().sync_all().map_err(|_| INTERNAL)?;
        temp.persist(self.dir.join(file)).map_err(|_| INTERNAL)?;
        Ok(())
    }

    fn clear_profile(&self, data: &mut Data) -> Api<()> {
        self.save("webProfile.json", &json!({}))?;
        data.profile_session = Value::Null;
        Ok(())
    }

    pub(super) fn invoke(&self, name: &str, mut arg: Value) -> Api<Value> {
        let mut data = self.lock()?;
        let sync = self.authenticated && data.settings["local"]["syncProfileToNas"] == true;
        match name {
            "get-settings" => Ok(data.settings.clone()),
            "get-last-playlist" => Ok(self.load("lastPlaylist.json")?["playlist"].take()),
            "get-web-profile" if !sync => Ok(Value::Null),
            "get-web-profile" => {
                let mut profile = self.load("webProfile.json")?["profile"].take();
                if let Some(map) = profile.as_object_mut() {
                    strip_secrets(map);
                    if let Some(session) = data.profile_session.as_object() {
                        map.extend(session.clone());
                    }
                }
                Ok(profile)
            }
            "set-web-profile" => {
                if !sync {
                    return Err(FORBIDDEN);
                }
                let map = arg.as_object_mut().ok_or(INVALID)?;
                let mut session = json!({});
                for key in ["cookies", "bili"] {
                    if let Some(value) = map.remove(key) {
                        session[key] = value;
                    }
                }
                strip_secrets(map);
                let mut doc = json!({});
                doc["profile"] = arg;
                self.save("webProfile.json", &doc)?;
                data.profile_session = session;
                Ok(Value::Bool(true))
            }
            "clear-web-profile" => {
                if !self.authenticated {
                    return Err(FORBIDDEN);
                }
                self.clear_profile(&mut data)?;
                Ok(Value::Bool(true))
            }
            _ => Err(MISSING),
        }
    }

    pub(super) fn send(&self, event: &str, payload: Value) -> Api<()> {
        let mut data = self.lock()?;
        match event {
            "set-settings" => {
                let mut next = data.settings.clone();
                merge(&mut next, decoded(payload)?)?;
                let local = &mut next["local"];
                validate_folders(local, &self.roots)?;
                let sync = local["syncProfileToNas"].as_bool().ok_or(INVALID)?;
                if sync && !self.authenticated {
                    return Err(FORBIDDEN);
                }
                if !sync && data.settings["local"]["syncProfileToNas"] == true {
                    self.clear_profile(&mut data)?;
                }
                let mut doc = json!({"webFolders":folders(local),"settings":next});
                for key in ["localFolder", "downloadFolder", "videoFolder"] {
                    doc["settings"]["local"][key] = data.admin[key].clone();
                }
                self.save("settings.json", &doc)?;
                for (i, key) in ["localFolder", "downloadFolder"].iter().enumerate() {
                    if data.settings["local"][*key] != next["local"][*key] {
                        self.generations[i].fetch_add(1, Ordering::Relaxed);
                    }
                }
                data.settings = next;
                Ok(())
            }
            "save-last-playlist" | "exit-app" => {
                let mut doc = json!({});
                doc["playlist"] = decoded(payload)?;
                self.save("lastPlaylist.json", &doc)
            }
            "clear-local-music-data" => {
                let kind = super::local::Kind::parse(&payload)?;
                self.generations[kind as usize].fetch_add(1, Ordering::Relaxed);
                let mut doc = self.load("localMusic.json")?;
                doc[kind.key()] = Value::Null;
                self.save("localMusic.json", &doc)
            }
            _ => Err(MISSING),
        }
    }
}

fn strip_secrets(map: &mut serde_json::Map<String, Value>) {
    fn visit(value: &mut Value) {
        match value {
            Value::Object(fields) => strip_secrets(fields),
            Value::Array(list) => list.iter_mut().for_each(visit),
            _ => (),
        }
    }
    map.retain(|key, value| {
        let key = key.to_ascii_lowercase();
        if [
            "cookie",
            "token",
            "password",
            "sessdata",
            "authorization",
            "music_u",
            "csrf",
        ]
        .iter()
        .any(|word| key.contains(word))
            || key == "bili"
        {
            return false;
        }
        visit(value);
        true
    });
}

pub(super) fn confined(path: &Path, roots: &[PathBuf]) -> Api<PathBuf> {
    // Do not stat attacker-supplied UNC/device paths even to check confinement.
    let inside = |p: &Path| roots.iter().any(|root| p.starts_with(root));
    if !inside(path) || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(FORBIDDEN);
    }
    let real = path.canonicalize().map_err(|_| FORBIDDEN)?;
    if !inside(&real) {
        return Err(FORBIDDEN);
    }
    Ok(real)
}

fn validate_folders(local: &mut Value, roots: &[PathBuf]) -> Api<()> {
    let dir = |value: &mut Value| -> Api<()> {
        let path = confined(Path::new(value.as_str().ok_or(INVALID)?), roots)?;
        if !path.is_dir() {
            return Err(FORBIDDEN);
        }
        *value = json!(path);
        Ok(())
    };
    if !local.is_object() {
        return Err(INVALID);
    }
    let folders = local["localFolder"].as_array_mut().ok_or(INVALID)?;
    if folders.len() > 128 {
        return Err(INVALID);
    }
    folders.iter_mut().try_for_each(dir)?;
    for key in ["downloadFolder", "videoFolder"] {
        if local[key].is_null() || local[key] == "" {
            local[key] = Value::Null;
        } else {
            dir(&mut local[key])?;
        }
    }
    Ok(())
}
