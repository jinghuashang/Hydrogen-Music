use super::{motion, theme::*, App, Page};
use crate::{audio::Mode, lyrics, number, provider::Provider, text, tracks, Result, Track};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

struct Member {
    uid: u64,
    name: String,
    avatar: String,
}

#[derive(Default)]
pub(super) struct Room {
    pub input: String,
    pub id: String,
    pub host: u64,
    members: Vec<Member>,
    shared: HashSet<u64>,
    shared_count: usize,
    last_sync: Option<Instant>,
    sync_label: String,
    error: String,
    pub active: bool,
    recovery: Option<Instant>,
    recovering: bool,
    joining: bool,
    publishing: bool,
    hide_roma: bool,
    hide_translation: bool,
    seq: u64,
    generation: u64,
    last_command: Value,
    last_reported: String,
    poll: Option<Instant>,
    heartbeat: Option<Instant>,
    applying: Option<Instant>,
    mode_changed: Option<Instant>,
    last_publish: Option<Instant>,
    pending: bool,
    busy: bool,
    resync: bool,
    publish_again: bool,
    report_after_publish: bool,
    notice_after_publish: bool,
    cover: Option<SongDisplay>,
    previous_cover: Option<(SongDisplay, f64)>,
    seek: Option<u64>,
}

struct SongDisplay {
    id: String,
    title: String,
    artist: String,
    album: String,
    url: String,
    artwork: Option<egui::TextureHandle>,
}

struct Snapshot {
    info: Value,
    tracks: Option<Vec<Track>>,
    command: Value,
    shared: HashSet<u64>,
    shared_count: usize,
}

fn shareable(track: &Track) -> bool {
    !track.local() && track.id.parse::<u64>().is_ok_and(|id| id > 0)
}

fn valid_room(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn room_id(info: &Value) -> Option<String> {
    match &info["roomId"] {
        Value::String(id) if valid_room(id) => Some(id.clone()),
        Value::Number(id) if id.as_u64().is_some_and(|v| v > 0) => Some(id.to_string()),
        _ => None,
    }
}

fn invitation(input: &str) -> Result<(String, u64)> {
    let input = input.trim();
    if input.len() >= 3 && valid_room(input) {
        return Ok((input.to_owned(), 0));
    }
    let invalid = "请输入有效的房间号或邀请链接";
    let query = input
        .rsplit_once('?')
        .map_or(input, |(_, q)| q)
        .trim_start_matches('#');
    // 只读取参数，不打开邀请里的地址；URL 解码同样适用于纯参数和 hash 路由。
    let url =
        reqwest::Url::parse(&format!("https://st.music.163.com/?{query}")).map_err(|_| invalid)?;
    let mut room = None;
    let mut host = 0;
    for (name, value) in url.query_pairs() {
        if name.eq_ignore_ascii_case("roomId") {
            if !valid_room(&value) || room.is_some() {
                return Err(invalid.into());
            }
            room = Some(value.into_owned());
        } else if name.eq_ignore_ascii_case("inviterId") {
            host = value.parse().unwrap_or_default();
        }
    }
    Ok((room.ok_or(invalid)?, host))
}

async fn connect(client: &Provider, cookie: &str, input: Option<(String, u64)>) -> Result<Value> {
    if let Some((room, inviter)) = input {
        let check = client
            .call("/listentogether/room/check", json!({"roomId":room}), cookie)
            .await?;
        if check["data"]["joinable"] == false {
            return Err("房间当前不可加入".into());
        }
        let host = [
            number(&check["data"]["hostUserId"]),
            number(&check["data"]["creatorId"]),
            inviter,
        ]
        .into_iter()
        .find(|v| *v != 0)
        .ok_or("无法确认房主，请粘贴完整邀请链接")?;
        let accepted = client
            .call(
                "/listentogether/accept",
                json!({"roomId":room,"inviterId":host}),
                cookie,
            )
            .await?;
        let id = room_id(&accepted["data"]).unwrap_or(room);
        Ok(json!({"roomId":id,"creatorId":host}))
    } else {
        let res = client
            .call("/listentogether/room/create", json!({}), cookie)
            .await?;
        Ok(res["data"]["roomInfo"].clone())
    }
}

fn ids(value: &Value) -> Vec<String> {
    let value = value.get("result").unwrap_or(value);
    if let Some(s) = value.as_str() {
        return s
            .split(',')
            .filter_map(|s| s.trim().parse::<u64>().ok())
            .filter(|id| *id != 0)
            .map(|id| id.to_string())
            .collect();
    }
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(number)
        .filter(|id| *id != 0)
        .map(|id| id.to_string())
        .collect()
}

async fn poll(
    client: Provider,
    cookie: String,
    room: String,
    current: Vec<u64>,
) -> Result<Option<Snapshot>> {
    let status = client
        .call("/listentogether/status", json!({}), &cookie)
        .await?;
    match status["data"]["inRoom"].as_bool() {
        Some(true) => (),
        Some(false) => return Ok(None),
        None => return Err("无法获取房间状态".into()),
    }
    let info = status["data"].get("roomInfo").unwrap_or(&status["data"]);
    if room_id(info).is_some_and(|s| s != room) {
        return Ok(None);
    }
    let data = client
        .call(
            "/listentogether/sync/playlist/get",
            json!({"roomId":room}),
            &cookie,
        )
        .await?;
    let command = &data["data"]["playCommand"];
    let mut wanted = ids(&data["data"]["playlist"]["displayList"]);
    let shared_count = wanted.len();
    let shared: HashSet<u64> = wanted.iter().filter_map(|id| id.parse().ok()).collect();
    let target = number(&command["targetSongId"]);
    if target > 0 && !shared.contains(&target) {
        // 共享列表尚未下发时，独立的 GOTO 不能把已有在线队列缩成单曲。
        if wanted.is_empty() {
            wanted.extend(current.iter().map(u64::to_string));
        }
        if !shared.is_empty() || !current.contains(&target) {
            wanted.push(target.to_string());
        }
    }
    let mut loaded = None;
    if !wanted.is_empty()
        && !wanted
            .iter()
            .filter_map(|id| id.parse::<u64>().ok())
            .eq(current)
    {
        let mut all = std::collections::HashMap::new();
        for chunk in wanted.chunks(200) {
            let detail = client
                .call("/song/detail", json!({"ids":chunk.join(",")}), &cookie)
                .await?;
            for track in tracks(&detail) {
                all.insert(track.id.clone(), track);
            }
        }
        let rows: Vec<_> = wanted
            .iter()
            .filter_map(|id| all.get(id).cloned())
            .collect();
        if !rows.is_empty() {
            loaded = Some(rows)
        }
    }
    Ok(Some(Snapshot {
        info: info.clone(),
        tracks: loaded,
        command: command.clone(),
        shared,
        shared_count,
    }))
}

impl Room {
    fn update(&mut self, info: &Value) {
        if let Some(id) = room_id(info) {
            self.id = id;
        }
        let creator = number(&info["creatorId"]);
        let host = if creator > 0 {
            creator
        } else {
            number(&info["hostUserId"])
        };
        if host != 0 {
            self.host = host;
        }
        if let Some(users) = info["roomUsers"].as_array() {
            self.members.clear();
            for user in users {
                let uid = number(&user["userId"]).max(number(&user["user"]["userId"]));
                if uid != 0 && self.members.iter().any(|m| m.uid == uid) {
                    continue;
                }
                self.members.push(Member {
                    uid,
                    name: text(
                        user,
                        &["/nickname", "/nickName", "/user/nickname", "/user/nickName"],
                    )
                    .into(),
                    avatar: text(user, &["/avatarUrl", "/user/avatarUrl"])
                        .replacen("http://", "https://", 1),
                });
            }
        }
    }

    fn synced(&mut self) {
        self.last_sync = Some(Instant::now());
        self.sync_label = chrono::Local::now().format("%H:%M:%S").to_string();
    }

    fn reset(&mut self) {
        // 同一房间退出后再加入，也不能接收上一次的网络回包。
        *self = Self {
            active: self.active,
            recovery: Some(Instant::now()),
            generation: self.generation + 1,
            hide_roma: self.hide_roma,
            hide_translation: self.hide_translation,
            ..Default::default()
        };
    }

    fn status(&self) -> &'static str {
        if self.id.is_empty() {
            "IDLE"
        } else if self
            .applying
            .is_some_and(|at| at.elapsed() < Duration::from_millis(1800))
        {
            "APPLYING"
        } else if self
            .last_sync
            .is_some_and(|t| t.elapsed() < Duration::from_secs(9))
        {
            "SYNCED"
        } else {
            "CONNECTING"
        }
    }

    fn shared_song(&self, song: &Track) -> bool {
        !song.local()
            && song
                .id
                .parse::<u64>()
                .is_ok_and(|id| self.shared.contains(&id))
    }

    fn due(&mut self) -> bool {
        if self.id.is_empty()
            || self.pending
            || self.busy
            || self.publishing
            || self
                .poll
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return false;
        }
        self.poll = Some(Instant::now());
        self.pending = true;
        true
    }
    fn remote(&mut self, cmd: Value, uid: u64) -> Option<(String, u64, bool)> {
        // serverSeq 只是外推时间戳，不属于命令签名。快照反复带回同一命令时不得重复 seek。
        let repeated = [
            "clientSeq",
            "userId",
            "commandType",
            "targetSongId",
            "progress",
            "playStatus",
        ]
        .iter()
        .all(|&k| self.last_command[k] == cmd[k]);
        if !cmd.is_object() || repeated || (uid > 0 && number(&cmd["userId"]) == uid) {
            return None;
        }
        let target = number(&cmd["targetSongId"]);
        if target == 0 {
            return None;
        }
        let playing = cmd["playStatus"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("PLAY"));
        let stamp = number(&cmd["serverSeq"]);
        let elapsed = if playing && stamp > 1_000_000_000_000 {
            (chrono::Utc::now().timestamp_millis() as u64).saturating_sub(stamp)
        } else {
            0
        };
        let pos = number(&cmd["progress"]).saturating_add(elapsed);
        self.last_command = cmd;
        Some((target.to_string(), pos, playing))
    }
}

impl App {
    // 退出后服务端可能仍短暂返回 inRoom；标记按账户隔离，显式加入才清空。
    fn left_room_marker(&self) -> std::path::PathBuf {
        self.dir.join(format!("left-room-{}", self.account.uid))
    }

    fn mark_left(&mut self, id: &str) {
        let file = self.left_room_marker();
        if id.is_empty() && !file.exists() {
            return;
        }
        if std::fs::create_dir_all(&self.dir)
            .and_then(|_| std::fs::write(file, id))
            .is_err()
        {
            self.notify("未能保存一起听退出状态");
        }
    }

    pub(super) fn recover_room(&mut self) {
        if self.account.uid == 0
            || self.room.busy
            || self.room.recovering
            || !self.room.id.is_empty()
            || self
                .room
                .recovery
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        self.room.recovery = Some(Instant::now());
        self.room.recovering = true;
        self.call("/listentogether/status", json!({}), |app, result| {
            app.room.recovering = false;
            match result {
                Ok(v) if v["data"]["inRoom"] == true => {
                    let info = v["data"].get("roomInfo").unwrap_or(&v["data"]);
                    let Some(id) = room_id(info).or_else(|| room_id(&v["data"])) else {
                        app.notify("未取得有效房间号");
                        return;
                    };
                    if std::fs::read_to_string(app.left_room_marker()).is_ok_and(|left| left == id)
                    {
                        return;
                    }
                    app.room.id = id;
                    app.room.host = number(&v["data"]["creatorId"]);
                    app.room.update(info);
                    app.room.input.clear();
                    app.notify("已恢复一起听房间");
                }
                Err(e) if app.page == Page::Room => app.notify(e),
                _ => {}
            }
        });
    }

    fn enter_room(&mut self, join: bool) {
        let invitation = if join {
            match invitation(&self.room.input) {
                Ok(value) => Some(value),
                Err(e) => {
                    self.notify(&e);
                    self.room.error = e;
                    return;
                }
            }
        } else {
            None
        };
        if !self.logged_in() {
            return;
        }
        self.room.busy = true;
        self.room.joining = join;
        self.room.error.clear();
        let api = self.provider.clone();
        let cookie = self.account.cookie.clone();
        let epoch = self.account.epoch;
        self.task(
            async move { connect(&api, &cookie, invitation).await },
            move |app, result| {
                if app.account.epoch != epoch {
                    return;
                }
                app.room.busy = false;
                match result {
                    Ok(info) => {
                        app.room.update(&info);
                        if app.room.id.is_empty() {
                            app.notify("未取得有效房间号");
                            return;
                        }
                        app.mark_left("");
                        app.room.input.clear();
                        app.room.synced();
                        if join {
                            app.notify("已加入一起听房间");
                        } else {
                            app.room.host = app.account.uid;
                            app.notify("一起听房间已创建");
                            app.publish_room_queue(false);
                        }
                    }
                    Err(e) => {
                        let reason = if join {
                            format!("加入房间失败：{e}")
                        } else {
                            format!("创建房间失败：{e}")
                        };
                        app.notify(&reason);
                        app.room.error = reason;
                    }
                }
            },
        );
    }

    fn publish_room_queue(&mut self, notify: bool) {
        if !self.profile.queue.tracks.iter().any(shareable) {
            if notify {
                self.notify("当前播放列表没有可共享的歌曲");
            }
            return;
        }
        self.room.notice_after_publish |= notify;
        self.room.report_after_publish = true;
        self.share_queue();
    }

    pub(super) fn room_mode_changed(&mut self) {
        if !self.room.id.is_empty() {
            self.room.mode_changed = Some(Instant::now());
        }
    }

    pub(super) fn share_queue(&mut self) {
        self.send_room_queue("REPLACE");
    }

    fn send_room_queue(&mut self, command: &'static str) {
        if self.room.id.is_empty() || self.room.busy {
            return;
        }
        if self.room.publishing {
            // 多次增删在当前请求完成后仅再发送最终队列，防止回包乱序覆盖。
            self.room.publish_again = true;
            return;
        }
        let tracks = &self.profile.queue.tracks;
        let ids: Vec<_> = tracks
            .iter()
            .filter(|t| shareable(t))
            .map(|s| s.id.as_str())
            .collect();
        if ids.is_empty() {
            self.room.report_after_publish = false;
            self.room.notice_after_publish = false;
            return;
        }
        let list = ids.join(",");
        let mode = match self.profile.queue.mode {
            Mode::Repeat => "SINGLE_LOOP",
            Mode::Shuffle => "RANDOM",
            _ => "ORDER_LOOP",
        };
        self.room.seq += 1;
        self.room.mode_changed = None;
        self.room.publishing = true;
        self.room.error.clear();
        self.room.last_publish = Some(Instant::now());
        let generation = self.room.generation;
        let args = json!({"roomId":self.room.id,"commandType":command,"userId":self.account.uid,
            "version":self.room.seq,"playMode":mode,"displayList":list,"randomList":list});
        self.call(
            "/listentogether/sync/list/command",
            args,
            move |app, result| {
                if app.room.generation != generation {
                    return;
                }
                app.room.publishing = false;
                if app.room.busy {
                    return;
                }
                if std::mem::take(&mut app.room.publish_again) {
                    app.share_queue();
                    return;
                }
                let notify = std::mem::take(&mut app.room.notice_after_publish);
                let report = std::mem::take(&mut app.room.report_after_publish);
                if let Err(error) = result {
                    if notify {
                        app.notify(&error);
                    }
                    app.room.error = error;
                    return;
                }
                app.room.shared.clear();
                app.room.shared_count = 0;
                for id in list.split(',').filter_map(|s| s.parse::<u64>().ok()) {
                    app.room.shared.insert(id);
                    app.room.shared_count += 1;
                }
                app.room.synced();
                if notify {
                    app.notify("已同步当前播放列表");
                }
                if report
                    && app
                        .profile
                        .queue
                        .current()
                        .is_some_and(|t| app.room.shared_song(t))
                {
                    app.report("GOTO");
                }
                app.room.poll = None;
            },
        );
    }

    pub(super) fn report(&mut self, command: &str) {
        if self.room.id.is_empty() || self.room.busy {
            return;
        }
        let Some(song) = self
            .profile
            .queue
            .current()
            .filter(|t| shareable(t) && t.id == self.loaded)
        else {
            return;
        };
        if self.room.publishing {
            self.room.report_after_publish = true;
            return;
        }
        if !self.room.shared_song(song) {
            self.publish_room_queue(false);
            return;
        }
        self.room.seq += 1;
        let former = if command == "GOTO" && !self.room.last_reported.is_empty() {
            &self.room.last_reported
        } else {
            "-1"
        };
        let args = json!({"roomId":self.room.id,"clientSeq":self.room.seq,"targetSongId":self.loaded,
            "formerSongId":former,"commandType":command,
            "progress":if command == "seek" { self.profile.position } else { self.song_position() },
            "playStatus":if self.player.playing() { "PLAY" } else { "PAUSE" }});
        self.room.last_reported.clone_from(&self.loaded);
        let generation = self.room.generation;
        self.call("/listentogether/play/command", args, move |app, r| {
            if app.room.generation == generation {
                if let Err(error) = r {
                    app.room.error = error;
                }
            }
        });
        if command == "GOTO" {
            self.room_heartbeat();
        }
    }

    fn room_heartbeat(&mut self) {
        // 刚加入时，原播放器可能仍在播放未共享的歌曲；不能把它的进度作为房间心跳。
        if self
            .profile
            .queue
            .current()
            .is_none_or(|song| song.id != self.loaded || !self.room.shared_song(song))
        {
            return;
        }
        self.room.heartbeat = Some(Instant::now());
        let args = json!({"roomId":self.room.id,"songId":self.loaded,"progress":self.song_position(),
            "playStatus":if self.player.playing() { "PLAY" } else { "PAUSE" }});
        let generation = self.room.generation;
        self.call("/listentogether/heatbeat", args, move |app, r| {
            if app.room.generation == generation && r.is_ok() {
                app.room.last_sync = Some(Instant::now());
            }
        });
    }

    pub(super) fn tick_room(&mut self) {
        if self.page != Page::Room {
            self.room.active = false;
            self.room.seek = None;
            self.room.previous_cover = None;
            self.room.cover = None;
        }
        if self.room.id.is_empty() || self.room.busy {
            return;
        }
        if self
            .room
            .mode_changed
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(500))
        {
            self.room.mode_changed = None;
            self.send_room_queue("PLAYMODE_CHANGE");
        }
        if !self.room.due() {
            return;
        }
        if self.room.last_sync.is_some()
            && self
                .room
                .heartbeat
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.room_heartbeat();
        }
        let ids = self
            .profile
            .queue
            .tracks
            .iter()
            .filter(|t| shareable(t))
            .filter_map(|s| s.id.parse().ok())
            .collect();
        let epoch = self.account.epoch;
        let generation = self.room.generation;
        let local = (self.room.seq, self.play_seq);
        self.task(
            poll(
                self.provider.clone(),
                self.account.cookie.clone(),
                self.room.id.clone(),
                ids,
            ),
            move |app, result| {
                if app.room.generation != generation || app.account.epoch != epoch {
                    return;
                }
                app.room.pending = false;
                if app.room.busy {
                    return;
                }
                let manual = std::mem::take(&mut app.room.resync);
                let snap = match result {
                    Ok(Some(snap)) => snap,
                    Ok(None) => {
                        app.room.reset();
                        app.notify("一起听房间已结束");
                        return;
                    }
                    Err(error) => {
                        app.room.last_sync = None;
                        if manual {
                            app.notify("重新同步失败");
                        }
                        app.room.error = error;
                        return;
                    }
                };
                app.room.update(&snap.info);
                app.room.synced();
                // 本端在轮询期间已切歌或提交队列，不再用旧的远端快照覆盖。
                if local != (app.room.seq, app.play_seq) || app.room.publishing {
                    if manual {
                        app.room.resync = true;
                        app.room.poll = None;
                    }
                    return;
                }
                app.room.error.clear();
                app.room.shared = snap.shared;
                app.room.shared_count = snap.shared_count;
                if let Some(items) = snap.tracks {
                    app.fm = false;
                    let position = items
                        .iter()
                        .position(|t| t.id == app.loaded)
                        .unwrap_or_default();
                    app.profile.queue.replace(items, position);
                    app.room.applying = Some(Instant::now());
                    app.changed();
                }
                if manual {
                    app.room.last_command = Value::Null;
                }
                let force = manual
                    || text(&snap.command, &["/commandType"]).eq_ignore_ascii_case("SEEK")
                    || text(&snap.command, &["/commandType"]).eq_ignore_ascii_case("GOTO");
                if let Some((target, ms, play)) = app.room.remote(snap.command, app.account.uid) {
                    if let Some(index) = app
                        .profile
                        .queue
                        .tracks
                        .iter()
                        .position(|t| !t.local() && t.id == target)
                    {
                        let duration = app.profile.queue.tracks[index].duration_ms;
                        let ms = if duration == 0 {
                            ms
                        } else {
                            ms.min(duration.saturating_sub(1))
                        };
                        if app.loaded != target {
                            app.profile.queue.select(index);
                            app.load_track(play, ms, false);
                            app.room.applying = Some(Instant::now());
                        } else {
                            if (force || app.song_position().abs_diff(ms) > 3000)
                                && app.room.seek.is_none()
                            {
                                app.seek_song(ms, false);
                                app.room.applying = Some(Instant::now());
                            }
                            if play != app.player.playing() {
                                if play {
                                    app.player.play();
                                } else {
                                    app.player.pause();
                                }
                                app.room.applying = Some(Instant::now());
                            }
                        }
                    }
                }
                if app.room.host == app.account.uid
                    && app.room.shared.is_empty()
                    && app
                        .room
                        .last_publish
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
                {
                    app.publish_room_queue(false);
                }
                if manual {
                    app.notify("已重新同步房间状态");
                }
            },
        );
    }

    fn leave_room(&mut self) {
        let host = self.room.host == self.account.uid;
        let question = if host {
            "结束一起听？房间会立即解散，另一位成员将停止同步。"
        } else {
            "退出一起听？退出后将停止与房间的播放同步。"
        };
        let id = self.room.id.clone();
        let epoch = self.account.epoch;
        let generation = self.room.generation;
        self.ask(question.into(), move |app| {
            if app.room.id != id || app.room.generation != generation || app.account.epoch != epoch
            {
                return;
            }
            app.room.busy = true;
            let route = if host {
                "/listentogether/end"
            } else {
                "/listentogether/leave"
            };
            app.call(route, json!({"roomId":id}), move |app, result| {
                if app.room.id != id || app.room.generation != generation {
                    return;
                }
                // 即使上游暂不支持退出，也停止本地心跳，并阻止下次自动恢复。
                app.room.reset();
                app.notify(match (host, result.is_ok()) {
                    (true, true) => "已结束一起听房间",
                    (false, true) => "已退出一起听房间",
                    (true, false) => "结束房间失败，已在本地退出",
                    (false, false) => "退出房间失败，已在本地退出",
                });
                app.mark_left(&id);
            });
        });
    }
}

const DARK: Color32 = Color32::from_gray(26);
const FAINT: Color32 = Color32::from_gray(145);
const SOFT: Color32 = Color32::from_gray(101);

fn row(rect: Rect, offset: f32, height: f32) -> Rect {
    Rect::from_min_size(rect.min + vec2(0., offset), vec2(rect.width(), height))
}

impl SongDisplay {
    fn paint(&self, ui: &mut Ui, cover: Rect, details: Rect, u: f32, offset: f32, alpha: f32) {
        let delta = vec2(0., offset * u);
        let mut image = region(ui, cover, "room-cover");
        image.multiply_opacity(alpha);
        let target = cover.translate(delta);
        if let Some(texture) = &self.artwork {
            egui::Image::new(texture).paint_at(&image, target);
        } else if !self.url.is_empty() {
            art(&image, target, &self.url, "LT");
        } else {
            caption(
                &image,
                target.center(),
                Align2::CENTER_CENTER,
                "LT",
                5. * u,
                0.5 * u,
                FAINT,
            );
        }
        let details = details.translate(delta);
        for (text, y, h, size, color) in [
            (&self.title, 0., 4.5, (3.2 * u).clamp(22., 38.), DARK),
            (&self.artist, 5., 2.2, 1.7 * u, SOFT),
            (&self.album, 7.5, 2., 1.35 * u, FAINT),
        ] {
            label_at(
                ui,
                row(details, y * u, h * u),
                text,
                size,
                color.gamma_multiply(alpha),
                Align2::LEFT_CENTER,
            );
        }
        ui.painter().hline(
            details.x_range(),
            details.top() + 10.5 * u,
            Stroke::new(1_f32, Color32::from_black_alpha(36).gamma_multiply(alpha)),
        );
    }
}

fn dashed(ui: &Ui, rect: Rect, alpha: u8) {
    let stroke = Stroke::new(1_f32, Color32::from_black_alpha(alpha));
    for (start, dir, size) in [
        (rect.left_top(), vec2(1., 0.), rect.width()),
        (rect.left_bottom(), vec2(1., 0.), rect.width()),
        (rect.left_top(), vec2(0., 1.), rect.height()),
        (rect.right_top(), vec2(0., 1.), rect.height()),
    ] {
        let mut pos: f32 = 0.;
        while pos < size {
            ui.painter().line_segment(
                [start + dir * pos, start + dir * (pos + 3.).min(size)],
                stroke,
            );
            pos += 6.;
        }
    }
}

fn box_frame(ui: &Ui, rect: Rect, fill: Color32, alpha: u8) {
    ui.painter().rect_filled(rect, 0., fill);
    ui.painter().rect_stroke(
        rect,
        0.,
        Stroke::new(1_f32, Color32::from_black_alpha(alpha)),
        StrokeKind::Inside,
    );
}

fn caption(
    ui: &Ui,
    point: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    spacing: f32,
    color: Color32,
) -> Rect {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.sections[0].format.extra_letter_spacing = spacing;
    let galley = ui.painter().layout_job(job);
    let rect = align.anchor_size(point, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

fn title(ui: &Ui, point: Pos2, text: &str, unit: f32) {
    caption(
        ui,
        point,
        Align2::LEFT_CENTER,
        text,
        1.2 * unit,
        0.42 * unit,
        FAINT,
    );
}

fn line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) -> Rect {
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            crate::nfc(text),
            FontId::proportional(size),
            color,
        )
}

fn paragraph(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let galley = p.layout(
        text.to_string(),
        FontId::proportional(size),
        color,
        rect.width(),
    );
    p.galley(rect.min, galley, color);
}

fn room_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    enabled: bool,
    inverse: bool,
    size: f32,
) -> bool {
    let response = enabled.then(|| hit(ui, rect, label));
    let hovered = response.as_ref().is_some_and(egui::Response::hovered);
    let danger = matches!(label, "结束房间" | "退出房间");
    let amount = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(label), hovered, 0.18);
    let fill = if inverse { 1. - amount } else { amount };
    let ink = if inverse {
        Color32::from_gray(244)
    } else if danger {
        Color32::from_rgb(
            (26. + 117. * amount) as u8,
            (26. + 17. * amount) as u8,
            (26. + 24. * amount) as u8,
        )
    } else {
        DARK
    };
    let alpha = if enabled { 1. } else { 0.3 };
    ui.painter()
        .rect_filled(rect, 0., ink.gamma_multiply(fill * alpha));
    ui.painter().rect_stroke(
        rect,
        0.,
        Stroke::new(1_f32, ink.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    let text = if inverse {
        17. + 238. * amount
    } else {
        26. + 229. * amount
    };
    caption(
        ui,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        size,
        size * 0.1,
        Color32::from_gray(text as u8).gamma_multiply(alpha),
    );
    response.is_some_and(|r| r.clicked())
}

// 对应 1120/820 两个断点：宽屏左主卡右四卡，中屏三列换行，窄屏纵向排列。
struct RoomLayout {
    main: Rect,
    side: [Rect; 4],
    queue: Rect,
    stacked: bool,
}

impl RoomLayout {
    fn new(inner: Rect, window: Rect, u: f32, vw: f32, error: bool) -> Self {
        let narrow = window.width() <= 1120.;
        let stacked = window.width() <= 820.;
        let gap = 1.5 * u;
        let heights = [
            18. * u,
            20. * u,
            (18. + if error { 2. } else { 0. }) * u,
            13. * u,
        ];
        let mut side = [Rect::NOTHING; 4];
        let cover = (52. * vw).min(300.);
        let height = if stacked {
            cover + 2.2 * vw + 52. * u
        } else if narrow {
            57. * u
        } else {
            heights.iter().sum::<f32>() + gap * 3.
        };
        let mut main = row(inner, 4.4 * u, height);
        if narrow && !stacked {
            let width = (inner.width() - 2. * gap) / 3.;
            let first = heights[1].max(heights[2]) + 2. * u;
            for (i, rect) in side.iter_mut().enumerate() {
                let x = inner.left() + (i % 3) as f32 * (width + gap);
                let y = main.bottom() + 2.2 * vw + (i / 3) as f32 * (first + gap);
                *rect = Rect::from_min_size(
                    pos2(x, y),
                    vec2(width, if i == 3 { heights[i] } else { first }),
                );
            }
        } else {
            let width = if stacked {
                inner.width()
            } else {
                ((inner.width() - 2.2 * vw) * 0.425).max(290.)
            };
            if !stacked {
                main.max.x = inner.right() - width - 2.2 * vw;
            }
            let mut y = if stacked {
                main.bottom() + 2.2 * vw
            } else {
                main.top()
            };
            for (rect, h) in side.iter_mut().zip(heights) {
                *rect = Rect::from_min_size(pos2(inner.right() - width, y), vec2(width, h));
                y = rect.bottom() + gap;
            }
        }
        let queue = row(
            inner,
            side[3].bottom() - inner.top() + 2.2 * u,
            6. * u + (32. * u).max(210.),
        );
        Self {
            main,
            side,
            queue,
            stacked,
        }
    }
}

impl App {
    pub(super) fn room_view(&mut self, ui: &mut Ui) {
        if !self.room.active {
            self.room.active = true;
            self.recover_room();
        }
        let window = ui.ctx().content_rect();
        let vw = window.width() * 0.01;
        let u = (window.height() * 0.01).clamp(7.7, 12.);
        let lobby = self.room.id.is_empty();
        let narrow = window.width() <= 1120.;
        let view = ui.available_rect_before_wrap();
        ScrollArea::vertical()
            .id_salt(("listen-together", lobby))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let space = ui.available_rect_before_wrap();
                let inner = space.shrink2(vec2(3.2 * vw, 3. * u));
                let layout = (!lobby)
                    .then(|| RoomLayout::new(inner, window, u, vw, !self.room.error.is_empty()));
                let height = if let Some(grid) = &layout {
                    grid.queue.bottom() - space.top() + 4.4 * u
                } else {
                    (if narrow { 117. } else { 70. } + if self.room.recovering { 3. } else { 0. })
                        * u
                }
                .max(view.height());
                let (panel, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let p = ui.painter();
                box_frame(ui, panel, Color32::from_white_alpha(140), 140);
                let grid = Stroke::new(1_f32, Color32::from_black_alpha(6));
                for i in 1..(panel.width() / 47.).ceil() as usize {
                    p.vline(panel.left() + i as f32 * 47., panel.y_range(), grid);
                }
                for i in 1..(height / 47.).ceil() as usize {
                    p.hline(panel.x_range(), panel.top() + i as f32 * 47., grid);
                }
                motion::cascade(ui, 0, |ui| {
                    let p = ui.painter();
                    let tag = caption(
                        ui,
                        inner.min + vec2(0., u),
                        Align2::LEFT_CENTER,
                        "LISTEN TOGETHER / 一起听",
                        u * 1.8,
                        u * 0.35,
                        DARK,
                    );
                    let status = self.room.status();
                    let state = caption(
                        ui,
                        inner.right_top() + vec2(0., u),
                        Align2::RIGHT_CENTER,
                        status,
                        u * 1.5,
                        u * 0.28,
                        FAINT,
                    );
                    let dot = state.left_center() - vec2(u, 0.);
                    let online = status == "SYNCED";
                    let pulse = if online {
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                        0.675 + 0.325 * ui.input(|i| (i.time * std::f64::consts::PI).cos() as f32)
                    } else {
                        1.
                    };
                    p.circle(
                        dot,
                        3.,
                        if online {
                            DARK.gamma_multiply(pulse)
                        } else if status == "APPLYING" {
                            Color32::from_black_alpha(115)
                        } else {
                            Color32::TRANSPARENT
                        },
                        Stroke::new(1_f32, FAINT),
                    );
                    let mut x = tag.right() + 2. * vw;
                    while x < dot.x - 2. * vw {
                        p.circle_filled(pos2(x, dot.y), 0.9, Color32::from_black_alpha(64));
                        x += 4.;
                    }
                });
                if let Some(layout) = layout {
                    motion::cascade(ui, 1, |ui| self.listening_view(ui, &layout, u, vw));
                    motion::cascade(ui, 2, |ui| self.room_queue(ui, layout.queue, u, vw));
                } else {
                    motion::cascade(ui, 1, |ui| self.lobby_view(ui, inner, u, vw, narrow));
                }
                motion::cascade(ui, if lobby { 2 } else { 3 }, |ui| {
                    caption(
                        ui,
                        pos2(inner.left(), panel.bottom() - 2.3 * u),
                        Align2::LEFT_CENTER,
                        "SAME SONG / SAME MOMENT",
                        1.6 * u,
                        vw,
                        Color32::from_black_alpha(23),
                    )
                });
                ui.add_space(2.6 * u);
            });
    }

    fn lobby_view(&mut self, ui: &mut Ui, inner: Rect, u: f32, vw: f32, narrow: bool) {
        let body = row(inner, 6.4 * u, 55. * u);
        let mut copy = body;
        let mut actions = body;
        if narrow {
            actions = actions.translate(vec2(0., 47. * u));
        } else {
            let width = ((body.width() - 4. * vw) * 0.475).max(300.);
            actions.min.x = body.right() - width;
            copy.max.x = actions.left() - 4. * vw;
        }
        let start = copy.min;
        caption(
            ui,
            start,
            Align2::LEFT_TOP,
            "A SHARED LISTENING ROOM",
            1.4 * u,
            0.55 * u,
            FAINT,
        );
        caption(
            ui,
            start + vec2(0., 3. * u),
            Align2::LEFT_TOP,
            "一起听",
            (7. * u).clamp(44., 82.),
            0.4 * u,
            DARK,
        );
        caption(
            ui,
            start + vec2(0., 13. * u),
            Align2::LEFT_TOP,
            "同一首歌，同一个此刻",
            2. * u,
            0.12 * u,
            SOFT,
        );
        let mut description = row(copy, 19. * u, 7. * u);
        description.max.x = description.max.x.min(description.left() + 56. * u);
        paragraph(ui, description, "创建房间或用邀请链接加入，成员共享播放列表与播放进度。切歌、暂停、拖动进度都会同步到房间另一端。", 1.55 * u, SOFT);
        let mut steps = row(copy, 27. * u, 14. * u);
        steps.max.x = steps.max.x.min(steps.left() + 53. * u);
        ui.painter().hline(
            steps.x_range(),
            steps.top(),
            Stroke::new(1_f32, Color32::from_black_alpha(41)),
        );
        for (index, (n, action)) in [
            ("01", "用当前播放列表创建房间"),
            ("02", "把邀请链接发给网易云好友"),
            ("03", "在房间里一起切歌、暂停与拖动进度"),
        ]
        .into_iter()
        .enumerate()
        {
            let region = row(steps, index as f32 * 4.8 * u, 4.8 * u);
            caption(
                ui,
                region.left_center(),
                Align2::LEFT_CENTER,
                n,
                1.25 * u,
                0.2 * u,
                FAINT,
            );
            ui.painter().text(
                region.left_center() + vec2(3.6 * u, 0.),
                Align2::LEFT_CENTER,
                action,
                FontId::proportional(1.55 * u),
                Color32::from_gray(65),
            );
            ui.painter().hline(
                region.x_range(),
                region.bottom(),
                Stroke::new(1_f32, Color32::from_black_alpha(26)),
            );
        }
        let note = start + vec2(0., 45. * u);
        ui.painter()
            .hline(note.x..=note.x + 4. * u, note.y, Stroke::new(1_f32, FAINT));
        caption(
            ui,
            note + vec2(5.2 * u, 0.),
            Align2::LEFT_CENTER,
            "双人房间 · 官方协议 · 自动恢复上次房间",
            1.3 * u,
            0.16 * u,
            FAINT,
        );

        let busy = self.room.busy || self.room.recovering;
        let create = row(actions, 0., 23.5 * u);
        let join = row(actions, 25.3 * u, 29. * u);
        let pad = vec2(1.8 * vw, 2.6 * u);
        ui.painter().rect_filled(create, 0., Color32::from_gray(20));
        box_frame(ui, join, Color32::from_white_alpha(128), 97);
        let host = create.shrink2(pad);
        let guest = join.shrink2(pad);
        let gray = Color32::from_gray(149);
        for (rect, index, heading, hint, color, sub) in [
            (
                host,
                "01 / HOST",
                "创建房间",
                "把当前正在听的队列带进房间，生成邀请链接。",
                Color32::WHITE,
                gray,
            ),
            (
                guest,
                "02 / GUEST",
                "加入房间",
                "粘贴好友发来的网易云邀请链接，或直接输入房间号。",
                DARK,
                SOFT,
            ),
        ] {
            title(ui, rect.min + vec2(0., 0.6 * u), index, u);
            caption(
                ui,
                rect.min + vec2(0., 2.5 * u),
                Align2::LEFT_TOP,
                heading,
                2.8 * u,
                0.12 * u,
                color,
            );
            paragraph(ui, row(rect, 7.2 * u, 3.5 * u), hint, 1.4 * u, sub);
        }
        let create_label = if self.room.busy && !self.room.joining {
            "CREATING…"
        } else {
            "创建一起听房间"
        };
        if room_button(
            ui,
            row(host, 11. * u, 4.4 * u),
            create_label,
            !busy,
            true,
            1.4 * u,
        ) {
            self.enter_room(false);
        }
        let count = self
            .profile
            .queue
            .tracks
            .iter()
            .filter(|t| shareable(t))
            .count();
        let hint = if count > 0 {
            format!("将共享 {count} 首歌曲")
        } else if self.profile.queue.tracks.is_empty() {
            "当前没有播放列表，创建后可在房间内同步".into()
        } else {
            "本地歌曲无法共享，创建后可同步在线歌曲".into()
        };
        line(ui, row(host, 16.6 * u, 2. * u), &hint, 1.2 * u, gray);
        let field = row(guest, 11. * u, 4.4 * u);
        ui.painter()
            .rect_filled(field, 0., Color32::from_white_alpha(153));
        let response = ui.put(
            field.shrink2(vec2(1.2 * u, 2.)),
            egui::TextEdit::singleline(&mut self.room.input)
                .id_salt("room-invite")
                .frame(false)
                .char_limit(2048)
                .font(FontId::proportional(1.4 * u))
                .hint_text("邀请链接 / 房间号"),
        );
        ui.painter().rect_stroke(
            field,
            0.,
            Stroke::new(1_f32, if response.has_focus() { DARK } else { FAINT }),
            StrokeKind::Inside,
        );
        if response.changed() {
            self.room.error.clear();
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let join_label = if self.room.busy && self.room.joining {
            "JOINING…"
        } else {
            "加入房间"
        };
        if room_button(
            ui,
            row(guest, 16.6 * u, 4.4 * u),
            join_label,
            !busy && !self.room.input.trim().is_empty(),
            false,
            1.4 * u,
        ) || (enter && !busy && !self.room.input.trim().is_empty())
        {
            self.enter_room(true);
        }
        let (hint, color) = if self.room.error.is_empty() {
            ("只填房间号时，会通过 room/check 自动补全房主 ID", FAINT)
        } else {
            (self.room.error.as_str(), ERROR)
        };
        line(ui, row(guest, 22. * u, 2. * u), hint, 1.2 * u, color);
        if self.room.recovering {
            title(
                ui,
                join.left_bottom() + vec2(0., 2.5 * u),
                "正在检查账号已有房间…",
                u,
            );
        }
    }

    fn listening_view(&mut self, ui: &mut Ui, grid: &RoomLayout, u: f32, vw: f32) {
        self.now_playing(ui, grid.main, u, vw, grid.stacked);
        let mut cards = grid.side;
        for rect in &mut cards {
            box_frame(ui, *rect, Color32::from_white_alpha(107), 97);
            *rect = rect.shrink2(vec2(1.3 * vw, 1.8 * u));
        }
        self.room_members(ui, cards[0], u);
        self.room_invite(ui, cards[1], u);
        self.room_sync(ui, cards[2], u);
        self.room_actions(ui, cards[3], u);
    }
}

impl App {
    fn now_playing(&mut self, ui: &mut Ui, panel: Rect, u: f32, vw: f32, stacked: bool) {
        if !ui.is_rect_visible(panel) {
            return;
        }
        box_frame(ui, panel, Color32::from_white_alpha(128), 97);
        let inner = panel.shrink2(vec2(1.7 * vw, 2. * u));
        title(ui, inner.min + vec2(0., u), "NOW PLAYING", u);
        let song = self.profile.queue.current();
        let shared = song.is_some_and(|song| self.room.shared_song(song));
        let source = if shared { "SHARED" } else { "LOCAL" };
        let text_color = if shared { SOFT } else { FAINT };
        let tag = caption(
            ui,
            inner.right_top() + vec2(-u, u),
            Align2::RIGHT_CENTER,
            source,
            1.1 * u,
            0.2 * u,
            text_color,
        );
        let source_tag = tag.expand2(vec2(0.8 * u, 0.3 * u));
        if shared {
            box_frame(ui, source_tag, Color32::TRANSPARENT, 89);
        } else {
            dashed(ui, source_tag, 89);
        }
        let main = row(
            inner,
            4.4 * u,
            inner.height() - (if stacked { 14. } else { 10. }) * u,
        );
        let side = if stacked {
            (52. * vw).min(300.)
        } else {
            (34. * u).clamp(260., 380.).min(main.width() * 0.47)
        };
        let center = if stacked {
            main.center_top() + vec2(0., side * 0.5)
        } else {
            main.left_center() + vec2(side * 0.5, 0.)
        };
        let cover = Rect::from_center_size(center, Vec2::splat(side));
        let mut details = main;
        if stacked {
            details.min.y = cover.bottom() + 2.2 * vw;
        } else {
            details.min.x = cover.right() + 2.2 * vw;
        }
        let now = ui.input(|i| i.time);
        let id = song.map_or("", |s| s.id.as_str());
        if self.room.cover.as_ref().is_none_or(|old| old.id != id) {
            self.room.seek = None;
            self.room.previous_cover = self.room.cover.take().map(|old| (old, now));
            self.room.cover = Some(SongDisplay {
                id: id.into(),
                title: song.map_or("等待歌曲", |s| &s.title).into(),
                artist: song
                    .filter(|s| !s.artists.is_empty())
                    .map_or_else(|| "—".into(), Track::artist),
                album: song.map_or("", |s| &s.album).into(),
                url: song.map_or("", |s| &s.cover).into(),
                artwork: self.artwork.clone(),
            });
        } else if let Some(current) = &mut self.room.cover {
            if current.artwork.is_none() && self.artwork.is_some() {
                current.artwork = self.artwork.clone();
            }
        }
        let t = self
            .room
            .previous_cover
            .as_ref()
            .map_or(0.56, |(_, at)| (now - at) as f32);
        if t >= 0.56 || ui.ctx().style().animation_time <= 0. {
            self.room.previous_cover = None;
        }
        ui.painter()
            .rect_filled(cover, 0., Color32::from_black_alpha(10));
        if self.room.previous_cover.is_some() {
            ui.ctx().request_repaint();
        }
        if let Some((previous, _)) = self.room.previous_cover.as_ref().filter(|_| t < 0.28) {
            let amount = motion::ease(t / 0.28, [0.25, 0.1, 0.25, 1.]);
            previous.paint(ui, cover, details, u, -amount, 1. - amount);
        } else if let Some(current) = &self.room.cover {
            let amount = if self.room.previous_cover.is_some() {
                motion::ease((t - 0.28) / 0.28, [0.25, 0.1, 0.25, 1.])
            } else {
                1.
            };
            current.paint(ui, cover, details, u, 1. - amount, amount);
        }
        box_frame(ui, cover, Color32::TRANSPARENT, 89);
        corners(ui, cover.shrink(5.), 1.3 * u, Stroke::new(2_f32, DARK));
        for (offset, width, label, tip, off) in [
            (
                0.,
                2.7,
                "译",
                "显示/隐藏翻译",
                &mut self.room.hide_translation,
            ),
            (3.6, 4.2, "ABC", "显示/隐藏罗马音", &mut self.room.hide_roma),
        ] {
            let area = Rect::from_min_size(
                details.right_top() + vec2(-(offset + width) * u, 11.5 * u),
                vec2(width * u, (2.4 * u).max(20.)),
            );
            let response = hit(ui, area, tip);
            if response.clicked() {
                *off = !*off;
            }
            let target = if response.hovered() {
                0.6
            } else if *off {
                0.28
            } else {
                1.
            };
            let opacity = ui
                .ctx()
                .animate_value_with_time(response.id.with(label), target, 0.15);
            box_frame(ui, area, Color32::TRANSPARENT, (76. * opacity) as u8);
            caption(
                ui,
                area.center(),
                Align2::CENTER_CENTER,
                label,
                1.1 * u,
                0.08 * u,
                DARK.gamma_multiply(opacity),
            );
        }
        let viewport = row(
            details,
            14.5 * u,
            (details.height() - 14.5 * u).min(40. * u),
        );
        self.room_lyrics(ui, viewport, u);

        let y = inner.bottom() - 1.8 * u;
        let controls =
            Rect::from_center_size(pos2(inner.right() - 7.3 * u, y), vec2(14.6 * u, 3.6 * u));
        let volume_width = 120_f32.min(inner.width() * 0.21);
        let volume = Rect::from_min_size(
            pos2(controls.left() - 2. * vw - volume_width, y - 3.5),
            vec2(volume_width, 7.),
        );
        let mut seek = inner;
        seek.min.y = if stacked { y - 5. * u } else { y - u };
        seek.max.y = seek.top() + 2. * u;
        if !stacked {
            seek.max.x = volume.left() - 2. * vw;
        }
        self.room_seek(ui, seek, shared, u);
        self.volume_at(ui, volume, false);
        self.room_transport(ui, controls, u);
    }

    fn room_seek(&mut self, ui: &mut Ui, area: Rect, shared: bool, u: f32) {
        let duration = self
            .profile
            .queue
            .current()
            .map_or(0, |song| song.duration_ms);
        let duration = if duration == 0 && shared {
            self.duration()
        } else {
            duration
        };
        let can_seek = shared
            && duration > 0
            && !self.loaded.is_empty()
            && self
                .profile
                .queue
                .current()
                .is_some_and(|s| s.id == self.loaded);
        let response = ui.interact(
            area,
            ui.id().with("room-seek"),
            if can_seek {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        if can_seek
            && (response.clicked()
                || response.dragged_by(egui::PointerButton::Primary)
                || response.drag_stopped_by(egui::PointerButton::Primary))
        {
            if let Some(pos) = response.interact_pointer_pos() {
                let value = ((pos.x - area.left()) / area.width()).clamp(0., 1.);
                self.room.seek = Some((value * duration as f32) as u64);
            }
            if response.clicked() || response.drag_stopped() {
                if let Some(ms) = self.room.seek.take() {
                    self.seek_song(ms, true);
                }
            }
        } else if !response.dragged() {
            self.room.seek = None;
        }
        let time = self.room.seek.unwrap_or_else(|| self.song_position());
        let value = (time as f32 / duration.max(1) as f32).clamp(0., 1.);
        let hover = ui.ctx().animate_bool_with_time(
            response.id.with("expand"),
            response.hovered() || response.dragged(),
            0.18,
        );
        if can_seek {
            response.on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
        }
        let rail = Rect::from_center_size(area.center(), vec2(area.width(), 2. + 2. * hover));
        let mut fill = rail;
        fill.max.x = fill.left() + value * fill.width();
        ui.painter()
            .rect_filled(rail, 0., Color32::from_black_alpha(46));
        ui.painter().rect_filled(fill, 0., DARK);
        if hover > 0. {
            ui.painter()
                .circle_filled(fill.right_center(), 4., DARK.gamma_multiply(hover));
            caption(
                ui,
                area.left_top() - vec2(0., 0.8 * u),
                Align2::LEFT_CENTER,
                &format!("{} / {}", clock(time), clock(duration)),
                1.35 * u,
                0.14 * u,
                SOFT.gamma_multiply(hover),
            );
        }
    }

    fn room_transport(&mut self, ui: &mut Ui, area: Rect, u: f32) {
        let playing = self.player.playing();
        for (i, title) in [
            "上一首",
            if playing {
                "暂停"
            } else if self.fetching.is_some() {
                "取消加载"
            } else {
                "播放"
            },
            "下一首",
        ]
        .into_iter()
        .enumerate()
        {
            let side = if i == 1 { 3.6 * u } else { 3.1 * u };
            let center = area.center() + vec2((i as f32 - 1.) * 5.75 * u, 0.);
            let response = hit(ui, Rect::from_center_size(center, Vec2::splat(side)), title);
            let hover = ui.ctx().animate_bool_with_time(
                response.id.with("control"),
                response.hovered(),
                0.15,
            );
            let color = DARK.gamma_multiply(1. - 0.45 * hover);
            let z = side / 24.;
            let p = ui.painter();
            if i != 1 {
                let x = if i == 0 { z } else { -z };
                p.add(egui::Shape::line(
                    vec![
                        center + vec2(3. * x, -7.5 * z),
                        center - vec2(4.5 * x, 0.),
                        center + vec2(3. * x, 7.5 * z),
                    ],
                    Stroke::new(1.4 * z, color),
                ));
            } else if playing {
                for x in [-3., 3.] {
                    p.vline(
                        center.x + x * z,
                        center.y - 7. * z..=center.y + 7. * z,
                        Stroke::new(1.6 * z, color),
                    );
                }
            } else if self.fetching.is_some() {
                p.rect_stroke(
                    Rect::from_center_size(center, Vec2::splat(14. * z)),
                    0.,
                    Stroke::new(1.5 * z, color),
                    StrokeKind::Inside,
                );
            } else {
                p.add(egui::Shape::convex_polygon(
                    vec![
                        center + vec2(-4., -7.2) * z,
                        center + vec2(7. * z, 0.),
                        center + vec2(-4., 7.2) * z,
                    ],
                    color,
                    Stroke::new(0.6 * z, color),
                ));
            }
            if response.clicked() && !self.profile.queue.tracks.is_empty() {
                match i {
                    0 => self.previous(),
                    1 => self.toggle(),
                    _ => self.skip(false),
                }
            }
        }
    }

    fn room_lyrics(&self, ui: &Ui, viewport: Rect, u: f32) {
        if !ui.is_rect_visible(viewport) {
            return;
        }
        if self.lines.is_empty() {
            let empty = if self.profile.queue.current().is_none() {
                "等待歌曲"
            } else if !self.lyric_error.is_empty() {
                self.lyric_error.as_str()
            } else {
                "暂无歌词"
            };
            label_at(
                ui,
                row(viewport, 13. * u, 2. * u),
                empty,
                1.35 * u,
                FAINT,
                Align2::CENTER_CENTER,
            );
            return;
        }
        let active = lyrics::active(&self.lines, self.song_position());
        let index = active.unwrap_or(0);
        let step = |i: usize| {
            let line = &self.lines[i];
            let roma = !self.room.hide_roma && !line.romanization.is_empty();
            let translation = !self.room.hide_translation && !line.translation.is_empty();
            (3. + 1.8 * (roma as u8 + translation as u8) as f32) * u
        };
        // 按整段歌词而非基线定位，译文和罗马音会改变行高。
        let focus = ui.ctx().animate_value_with_time(
            ui.id().with(("room-lyrics", self.play_seq)),
            index as f32,
            0.3,
        );
        let anchor = (focus.floor() as usize).min(self.lines.len() - 1);
        let gap = 1.8 * u;
        let offset = ui.ctx().animate_bool_with_time(
            ui.id().with(("room-first-line", self.play_seq)),
            active.is_some(),
            0.3,
        );
        let mut y = viewport.top()
            + 10. * u * (1. - offset)
            + (viewport.height() * 0.42 - step(anchor) * 0.5) * offset;
        if anchor + 1 < self.lines.len() {
            y -= focus.fract() * ((step(anchor) + step(anchor + 1)) * 0.5 + gap);
        }
        let mut start = anchor;
        while start > 0 && y > viewport.top() {
            start -= 1;
            y -= step(start) + gap;
        }
        let p = ui
            .painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()));
        for (i, lyric) in self.lines.iter().enumerate().skip(start) {
            if y >= viewport.bottom() {
                break;
            }
            let height = step(i);
            let selected = active == Some(i);
            let progress = ui.ctx().animate_bool_with_time(
                ui.id().with(("room-line", self.play_seq, i)),
                selected,
                0.22,
            );
            let amount = motion::ease(progress, [0.3, 0.79, 0.55, 0.99]);
            if amount > 0. {
                p.rect_filled(
                    Rect::from_min_size(
                        pos2(viewport.left(), y),
                        vec2(viewport.width() * amount, height),
                    ),
                    0.,
                    INK,
                );
            }
            let mut top = y + 0.5 * u;
            let distance = if active.is_some() {
                i.abs_diff(index).min(4) as f32
            } else {
                0.
            };
            for (text, show, main) in [
                (lyric.romanization.as_str(), !self.room.hide_roma, false),
                (lyric.text.as_str(), true, true),
                (
                    lyric.translation.as_str(),
                    !self.room.hide_translation,
                    false,
                ),
            ] {
                if !show || (!main && text.is_empty()) {
                    continue;
                }
                let size = if main { 1.7 } else { 1.3 } * u;
                let color = Color32::from_gray((26. + 229. * amount) as u8)
                    .gamma_multiply(0.55 + amount * if main { 0.45 } else { 0.3 });
                let mut job = egui::text::LayoutJob::simple(
                    text.into(),
                    FontId::proportional(size),
                    color,
                    (viewport.width() - 2.2 * u).max(1.),
                );
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let galley = p.layout_job(job);
                let origin = pos2(viewport.left() + 1.1 * u, top + u - galley.size().y * 0.5);
                // egui 无 CSS 滤镜，复用同一份排版在邻近像素叠印，行距越远扩散越大。
                let radius = distance * 0.55 * (1. - amount);
                if radius > 0. {
                    let faint = color.gamma_multiply(0.22);
                    for direction in [vec2(-1., 0.), vec2(1., 0.), vec2(0., -1.), vec2(0., 1.)] {
                        p.galley_with_override_text_color(
                            origin + direction * radius,
                            galley.clone(),
                            faint,
                        );
                    }
                    p.galley_with_override_text_color(origin, galley, color.gamma_multiply(0.42));
                } else {
                    p.galley(origin, galley, color);
                }
                top += if main { 2. } else { 1.8 } * u;
            }
            y += height + gap;
        }
    }

    fn room_members(&self, ui: &Ui, card: Rect, u: f32) {
        let uid = self.account.uid;
        let me = (uid != 0 && !self.room.members.iter().any(|m| m.uid == uid)).then_some((
            uid,
            self.account.name.as_str(),
            self.account.avatar.as_str(),
        ));
        let users = self
            .room
            .members
            .iter()
            .map(|m| (m.uid, m.name.as_str(), m.avatar.as_str()));
        let count = (self.room.members.len() + usize::from(me.is_some())).min(2);
        title(ui, card.min + vec2(0., u * 0.7), "IN THE ROOM", u);
        caption(
            ui,
            card.right_top() + vec2(0., u * 0.7),
            Align2::RIGHT_CENTER,
            &format!("{count} / 2"),
            1.15 * u,
            0.18 * u,
            FAINT,
        );
        if count == 0 {
            line(
                ui,
                row(card, 3. * u, 3. * u),
                "等待成员加入…",
                1.3 * u,
                FAINT,
            );
        }
        for (index, (id, name, avatar)) in me.into_iter().chain(users).take(2).enumerate() {
            let user = row(card, (2.6 + index as f32 * 5.7) * u, 5. * u);
            let area = Rect::from_center_size(
                user.left_center() + vec2(2.5 * u, 0.),
                Vec2::splat(3.4 * u),
            );
            let radius = area.width() / 2.;
            let name = if name.is_empty() { "听友" } else { name };
            if avatar.starts_with("https://") || avatar.starts_with("http://") {
                let uri = if avatar.starts_with("http://") {
                    std::borrow::Cow::Owned(avatar.replacen("http://", "https://", 1))
                } else {
                    std::borrow::Cow::Borrowed(avatar)
                };
                egui::Image::new(uri.as_ref())
                    .corner_radius(radius as u8)
                    .paint_at(ui, area);
            } else {
                ui.painter()
                    .circle_filled(area.center(), radius, Color32::from_black_alpha(15));
                ui.painter().text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    name.chars().next().unwrap_or('?'),
                    FontId::proportional(1.4 * u),
                    DARK,
                );
            }
            ui.painter().circle_stroke(
                area.center(),
                radius,
                Stroke::new(1_f32, Color32::from_black_alpha(76)),
            );
            let mut meta = user;
            meta.min.x = area.right() + 1.2 * u;
            meta.max.x -= 3. * u;
            label_at(
                ui,
                row(meta, 0.6 * u, 2. * u),
                name,
                1.45 * u,
                DARK,
                Align2::LEFT_CENTER,
            );
            let role = if id != 0 && id == self.room.host {
                "HOST"
            } else {
                "GUEST"
            };
            caption(
                ui,
                meta.left_center() + vec2(0., u),
                Align2::LEFT_CENTER,
                role,
                1.05 * u,
                0.2 * u,
                FAINT,
            );
            ui.painter()
                .circle_filled(user.right_center() - vec2(u, 0.), 3., DARK);
            if index == 0 && count > 1 {
                ui.painter().hline(
                    user.x_range(),
                    user.bottom(),
                    Stroke::new(1_f32, Color32::from_black_alpha(20)),
                );
            }
        }
    }

    fn room_invite(&mut self, ui: &mut Ui, card: Rect, u: f32) {
        title(ui, card.min + vec2(0., u * 0.7), "INVITE", u);
        let mut invite = String::with_capacity(150);
        invite.push_str("https://st.music.163.com/listen-together/share/?");
        if let Some(song) = self.profile.queue.current().filter(|s| shareable(s)) {
            invite.push_str("songId=");
            invite.push_str(&song.id);
            invite.push('&');
        }
        invite.push_str("roomId=");
        invite.push_str(&self.room.id);
        if self.room.host != 0 {
            invite.push_str("&inviterId=");
            invite.push_str(&self.room.host.to_string());
        }
        let field = row(card, 2.4 * u, 4.7 * u);
        ui.painter()
            .rect_filled(field, 0., Color32::from_black_alpha(6));
        dashed(ui, field, 70);
        let mut job = egui::text::LayoutJob::simple(
            invite.clone(),
            FontId::proportional(1.15 * u),
            SOFT,
            field.width() - 2. * u,
        );
        job.wrap.break_anywhere = true;
        job.wrap.max_rows = 2;
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(field.min + vec2(u, 0.6 * u), galley, SOFT);
        let copy = hit(ui, field, &invite).clicked();
        if room_button(
            ui,
            row(card, 8.2 * u, 4.4 * u),
            "复制邀请链接",
            true,
            false,
            1.4 * u,
        ) || copy
        {
            self.ctx.copy_text(invite);
            self.notify("邀请链接已复制");
        }
        paragraph(
            ui,
            row(card, 13. * u, 3.3 * u),
            "好友在网易云 App 打开后即可加入；本页也可直接粘贴房间号。",
            1.2 * u,
            FAINT,
        );
    }

    fn room_sync(&mut self, ui: &mut Ui, card: Rect, u: f32) {
        title(ui, card.min + vec2(0., u * 0.7), "SYNC", u);
        caption(
            ui,
            card.right_top() + vec2(0., u * 0.7),
            Align2::RIGHT_CENTER,
            self.room.status(),
            1.15 * u,
            0.18 * u,
            if self.room.last_sync.is_some() {
                DARK
            } else {
                FAINT
            },
        );
        let last = if self.room.sync_label.is_empty() {
            "—"
        } else {
            &self.room.sync_label
        };
        let count = format!("{} 首", self.room.shared_count);
        let mut change_mode = false;
        for (i, (key, value)) in [
            ("最后同步", last),
            ("共享歌曲", count.as_str()),
            ("播放模式", self.profile.queue.mode.label()),
        ]
        .into_iter()
        .enumerate()
        {
            let area = row(card, (2.3 + 2.3 * i as f32) * u, 2.2 * u);
            line(ui, area, key, 1.3 * u, FAINT);
            ui.painter().text(
                area.right_center(),
                Align2::RIGHT_CENTER,
                value,
                FontId::proportional(1.3 * u),
                DARK,
            );
            if i == 2 && hit(ui, area, "切换播放模式").clicked() {
                change_mode = true;
            }
        }
        if change_mode {
            self.control(super::Action::Mode);
        }
        let syncing = self.room.publishing || self.room.resync;
        let enabled = !self.room.busy && !syncing && !self.profile.queue.tracks.is_empty();
        let label = if syncing {
            "同步中…"
        } else {
            "同步当前播放列表"
        };
        if room_button(
            ui,
            row(card, 10. * u, 3.6 * u),
            label,
            enabled,
            false,
            1.3 * u,
        ) {
            self.publish_room_queue(true);
        }
        if !self.room.error.is_empty() {
            line(
                ui,
                row(card, 13.7 * u, 2. * u),
                &self.room.error,
                1.2 * u,
                ERROR,
            );
        }
    }

    fn room_actions(&mut self, ui: &mut Ui, card: Rect, u: f32) {
        let host = self.room.host == self.account.uid;
        title(ui, card.min + vec2(0., u * 0.7), "ROOM", u);
        let role = caption(
            ui,
            card.right_top() + vec2(-u, u * 0.7),
            Align2::RIGHT_CENTER,
            if host { "HOST" } else { "GUEST" },
            1.05 * u,
            0.2 * u,
            SOFT,
        );
        box_frame(
            ui,
            role.expand2(vec2(0.8 * u, 0.3 * u)),
            Color32::TRANSPARENT,
            102,
        );
        let id = row(card, 2.3 * u, 3.4 * u);
        let mut job = egui::text::LayoutJob::simple(
            self.room.id.clone(),
            FontId::proportional(1.5 * u),
            DARK,
            id.width(),
        );
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = true;
        job.sections[0].format.extra_letter_spacing = 0.14 * u;
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .with_clip_rect(id.intersect(ui.clip_rect()))
            .galley(id.min, galley, DARK);
        if hit(ui, id, &self.room.id).clicked() {
            self.ctx.copy_text(self.room.id.clone());
            self.notify("已复制房间号");
        }
        let syncing = self.room.resync || self.room.publishing;
        let enabled = !self.room.busy && !syncing;
        let mut sync = row(card, card.height() - 3.6 * u, 3.6 * u);
        sync.max.x = card.center().x - 0.6 * u;
        let leave = sync.translate(vec2(sync.width() + 1.2 * u, 0.));
        if room_button(
            ui,
            sync,
            if syncing {
                "SYNCING…"
            } else {
                "重新同步"
            },
            enabled,
            false,
            1.3 * u,
        ) {
            self.room.resync = true;
            self.room.last_publish = None;
            if !self.room.pending {
                self.room.poll = None;
                self.tick_room();
            }
        }
        let leave_text = if self.room.busy {
            "LEAVING…"
        } else if host {
            "结束房间"
        } else {
            "退出房间"
        };
        if room_button(ui, leave, leave_text, !self.room.busy, false, 1.3 * u) {
            self.leave_room();
        }
    }

    fn room_queue(&mut self, ui: &mut Ui, panel: Rect, u: f32, vw: f32) {
        if !ui.is_rect_visible(panel) {
            return;
        }
        box_frame(ui, panel, Color32::from_white_alpha(107), 97);
        let card = panel.shrink2(vec2(1.7 * vw, 1.8 * u));
        let header = row(card, 0., 2. * u);
        title(ui, header.left_center(), "SHARED QUEUE / 共享队列", u);
        let tracks = &self.profile.queue.tracks;
        let shared_only = !self.room.shared.is_empty();
        let visible = tracks
            .iter()
            .enumerate()
            .filter(|(_, song)| !shared_only || self.room.shared_song(song));
        let count = if shared_only {
            visible.clone().count()
        } else {
            tracks.len()
        };
        caption(
            ui,
            header.right_center(),
            Align2::RIGHT_CENTER,
            &format!("{count} TRACKS"),
            1.15 * u,
            0.18 * u,
            FAINT,
        );
        if hit(ui, header, "管理播放队列").clicked() {
            self.queue_open = !self.queue_open;
        }
        let body = row(card, 2.6 * u, (32. * u).max(210.));
        if count == 0 {
            ui.painter().text(
                body.center(),
                Align2::CENTER_CENTER,
                "房间还没有共享歌曲。房主点击「同步当前播放列表」把队列带进来。",
                FontId::proportional(1.4 * u),
                FAINT,
            );
            return;
        }
        let mut play = None;
        let mut queue = ui.new_child(egui::UiBuilder::new().max_rect(body));
        queue.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical()
            .id_salt(("room-queue", &self.room.id))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show_rows(&mut queue, 48., count, |ui, range| {
                for (index, track) in visible.skip(range.start).take(range.len()) {
                    let selected = self.profile.queue.index == index && track.id == self.loaded;
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
                    let mut item = region(ui, rect, ("room-item", index));
                    let ui = &mut item;
                    if track.local() {
                        ui.multiply_opacity(0.62);
                    }
                    let p = ui.painter();
                    let hover = ui.ctx().animate_bool_with_time(
                        response.id.with("row"),
                        selected || response.hovered(),
                        0.15,
                    );
                    if hover > 0. {
                        p.rect_filled(
                            rect,
                            0.,
                            Color32::from_black_alpha(if selected { 14 } else { 9 })
                                .gamma_multiply(hover),
                        );
                    }
                    p.hline(
                        rect.x_range(),
                        rect.bottom(),
                        Stroke::new(1_f32, Color32::from_black_alpha(20)),
                    );
                    let start = rect.left_center() + vec2(0.8 * vw, 0.);
                    p.text(
                        start,
                        Align2::LEFT_CENTER,
                        format!("{:02}", index + 1),
                        FontId::proportional(1.15 * u),
                        if selected { DARK } else { FAINT },
                    );
                    if selected {
                        let time = ui.input(|i| i.time) as f32;
                        for i in 0..3 {
                            let x = start.x + u * 6. + i as f32 * 4.;
                            let phase = (time - 0.18 * i as f32) * std::f32::consts::PI / 0.8;
                            let amplitude = 0.61 - 0.39 * phase.cos();
                            p.vline(
                                x,
                                start.y + u - amplitude * u * 2. ..=start.y + u,
                                Stroke::new(2_f32, DARK),
                            );
                        }
                    }
                    let play_btn = Rect::from_center_size(
                        rect.right_center() - vec2(2.6 * u, 0.),
                        Vec2::splat(2.6 * u),
                    );
                    p.text(
                        play_btn.left_center() - vec2(u, 0.),
                        Align2::RIGHT_CENTER,
                        clock(track.duration_ms),
                        FontId::proportional(1.15 * u),
                        FAINT,
                    );
                    if track.local() && vw > 8.2 {
                        let tag = caption(
                            ui,
                            play_btn.left_center() - vec2(8. * u, 0.),
                            Align2::RIGHT_CENTER,
                            "LOCAL",
                            0.95 * u,
                            0.14 * u,
                            FAINT,
                        );
                        dashed(ui, tag.expand2(vec2(0.6 * u, 0.2 * u)), 76);
                    }
                    let mut meta = rect;
                    meta.min.x = start.x + 9. * u;
                    meta.max.x = play_btn.left() - 15. * u;
                    let mut name = meta;
                    name.max.x = meta.left() + meta.width() * 0.6;
                    let shown = line(
                        ui,
                        name,
                        &track.title,
                        1.4 * u,
                        if selected {
                            DARK
                        } else {
                            Color32::from_gray(61)
                        },
                    );
                    meta.min.x = shown.right().min(name.right()) + u;
                    label_at(
                        ui,
                        meta,
                        &track.artist(),
                        1.2 * u,
                        FAINT,
                        Align2::LEFT_CENTER,
                    );
                    if response.hovered() || selected || hover > 0. {
                        let over = ui.rect_contains_pointer(play_btn);
                        box_frame(
                            ui,
                            play_btn,
                            if over { DARK } else { Color32::TRANSPARENT },
                            (71. * hover) as u8,
                        );
                        let c = play_btn.center();
                        p.add(egui::Shape::convex_polygon(
                            vec![c + vec2(-3., -5.), c + vec2(5., 0.), c + vec2(-3., 5.)],
                            if over {
                                Color32::WHITE
                            } else {
                                DARK.gamma_multiply(hover)
                            },
                            Stroke::NONE,
                        ));
                        if over {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if (!over && response.double_clicked())
                            || (response.clicked() && over && !response.double_clicked())
                        {
                            play = Some(index);
                        }
                    }
                }
            });
        if let Some(index) = play {
            self.profile.queue.select(index);
            self.load_track(true, 0, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_invitation_and_rejects_unknown_paths() {
        assert_eq!(
            invitation("https://st.music.163.com/listen-together/share/?roomId=abc_1&inviterId=77")
                .unwrap(),
            ("abc_1".into(), 77)
        );
        assert!(invitation("../../room").is_err());
        assert_eq!(
            invitation("https://st.music.163.com/#/share?roomId=a%5Fb&inviterId=77").unwrap(),
            ("a_b".into(), 77)
        );
        assert_eq!(invitation(" 880066 ").unwrap(), ("880066".into(), 0));
        assert!(invitation("roomId=abc&roomId=def").is_err());
        assert!(invitation("roomId=abc%2Fdef").is_err());
        assert!(invitation("12").is_err());
        assert_eq!(ids(&json!([4, 2, 4, 0, "8"])), ["4", "2", "4", "8"]);
    }
    #[test]
    fn restores_numeric_room_and_nested_members_without_duplicates() {
        let mut room = Room::default();
        room.update(&json!({"roomId":880066, "creatorId":"4", "roomUsers":[
            {"user":{"userId":4,"nickname":"房主"}},
            {"userId":4,"nickname":"重复成员"},
            {"userId":"5","nickName":"访客"}
        ]}));
        assert_eq!(room.id, "880066");
        assert_eq!(room.host, 4);
        assert_eq!(room.members.len(), 2);
        assert_eq!(room.members[0].name, "房主");
        assert_eq!(room.members[1].name, "访客");
    }
    #[test]
    fn ignores_echo_and_identical_snapshot() {
        let mut room = Room::default();
        let cmd = json!({"userId":42,"progress":1200,"targetSongId":"17","playStatus":"PAUSE"});
        assert_eq!(room.remote(cmd.clone(), 42), None);
        assert_eq!(
            room.remote(cmd.clone(), 9),
            Some(("17".into(), 1200, false))
        );
        assert_eq!(room.remote(cmd.clone(), 9), None);
        let mut repeated = cmd;
        repeated["serverSeq"] = json!(100);
        assert_eq!(room.remote(repeated.clone(), 9), None);
        repeated["clientSeq"] = json!(2);
        assert_eq!(room.remote(repeated, 9), Some(("17".into(), 1200, false)));
    }

    #[test]
    fn excludes_local_tracks_even_when_their_ids_match_online_tracks() {
        let mut room = Room::default();
        room.shared.insert(42);
        let mut track = Track {
            id: "42".into(),
            ..Default::default()
        };
        assert!(room.shared_song(&track));
        track.path = Some("offline.flac".into());
        assert!(!shareable(&track));
        assert!(!room.shared_song(&track));
    }

    #[tokio::test]
    async fn joined_guest_sees_shared_song_and_exit_instead_of_host_actions() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(
            ctx.clone(),
            tokio::runtime::Handle::current(),
            dir.path().into(),
            Default::default(),
            vec![],
            Default::default(),
        );
        app.page = Page::Room;
        app.account.uid = 7;
        app.account.name = "访客".into();
        app.room.update(
            &json!({"roomId":"880066","creatorId":8,"roomUsers":[{"userId":8,"nickname":"房主"}]}),
        );
        app.room.synced();
        app.room.shared.insert(42);
        app.room.shared_count = 1;
        app.profile.queue.replace(
            vec![Track {
                id: "42".into(),
                title: "共享曲目".into(),
                ..Default::default()
            }],
            0,
        );
        // 只绘制页面，不驱动网络轮询、账户恢复或播放。
        let frame = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 1440.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.room_view(ui));
            },
        );
        let visible = |label: &str| {
            frame.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label && text.visual_bounding_rect().intersects(shape.clip_rect))
        })
        };
        for label in [
            "SHARED",
            "共享曲目",
            "2 / 2",
            "房主",
            "访客",
            "SYNCED",
            "退出房间",
            "1 TRACKS",
        ] {
            assert!(visible(label), "未显示 {label}");
        }
        assert!(!visible("结束房间"));
    }

    #[test]
    fn stacked_room_keeps_controls_above_the_queue() {
        for width in [800., 960., 1280.] {
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(width, 800.));
            let layout = RoomLayout::new(screen.shrink(80.), screen, 8., width * 0.01, true);
            for (i, card) in layout.side.iter().enumerate() {
                assert!(!layout.main.intersects(*card));
                assert!(card.bottom() < layout.queue.top());
                assert!(layout.side[..i]
                    .iter()
                    .all(|other| !other.intersects(*card)));
            }
        }
    }
}
