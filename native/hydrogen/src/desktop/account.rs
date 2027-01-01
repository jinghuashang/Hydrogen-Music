use super::*;
use crate::{number, text};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use theme::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Method {
    #[default]
    Choose,
    Qr,
    Phone,
    Sms,
    Mail,
    Cookie,
}

#[derive(Default)]
pub(super) struct Account {
    pub cookie: String,
    pub uid: u64,
    pub name: String,
    pub avatar: String,
    pub likes: Option<HashSet<String>>,
    pub epoch: u64,
    method: Method,
    country: String,
    scanned: bool,
    qr_errors: u8,
    focus_login: bool,
    // /login 与 /login/account 在原生端共用一个入口；保留离场内容直到入场开始。
    transition: Option<(Instant, Method)>,
    checking: Option<Instant>,
    rejected: Option<Instant>,
    qr_request: Option<u64>,
    qr_generation: u64,
    jump: Option<(Instant, Page)>,
    login: String,
    secret: String,
    key: String,
    qr: Option<egui::TextureHandle>,
    status: String,
    pending: bool,
    last: Option<Instant>,
    sent: Option<Instant>,
}

pub(super) fn qr_texture(ctx: &Context, url: &str) -> Result<egui::TextureHandle> {
    make_qr(ctx, url, Color32::WHITE)
}

fn make_qr(ctx: &Context, url: &str, background: Color32) -> Result<egui::TextureHandle> {
    let qr = qrcode::QrCode::new(url).map_err(|_| "二维码生成失败")?;
    let side = qr.width() + 8;
    let mut image = egui::ColorImage::filled([side, side], background);
    for y in 0..qr.width() {
        for x in 0..qr.width() {
            if qr[(x, y)] == qrcode::Color::Dark {
                image[(x + 4, y + 4)] = Color32::BLACK;
            }
        }
    }
    Ok(ctx.load_texture("qr", image, egui::TextureOptions::NEAREST))
}

impl App {
    pub(super) fn logged_in(&mut self) -> bool {
        if self.account.uid != 0 {
            return true;
        }
        self.go(Page::Account);
        self.notify("请先登录网易云音乐");
        false
    }
    pub(super) fn restore_login(&mut self) {
        match profile::credentials(&self.dir).and_then(|e| {
            e.get_password()
                .map_err(|_| "没有已保存的登录信息".to_string())
        }) {
            Ok(cookie) => self.verify_login(cookie),
            Err(e) => self.notify(e),
        }
    }
    fn login_error(&mut self, message: String) {
        self.account.pending = false;
        self.account.status = message;
        if self.account.method == Method::Qr {
            self.account.scanned = false;
            self.account.key.clear();
            if self.account.checking.take().is_some() {
                self.notify(self.account.status.clone());
                self.account.status = "登录失败,点击重试".into();
            }
        } else if self.account.checking.is_some() {
            self.account.rejected = Some(Instant::now());
        }
    }
    fn verify_login(&mut self, cookie: String) {
        self.account.pending = true;
        self.account.status = "正在获取账号资料".into();
        let client = self.provider.clone();
        let epoch = self.account.epoch;
        self.task(
            async move {
                let response = client.call("/user/account", json!({}), &cookie).await?;
                Ok((cookie, response))
            },
            move |app, r| {
                if app.account.epoch != epoch {
                    return;
                }
                app.account.pending = false;
                let (cookie, response) = match r {
                    Ok(v) => v,
                    Err(e) => {
                        app.login_error(e);
                        return;
                    }
                };
                let uid =
                    number(&response["profile"]["userId"]).max(number(&response["account"]["id"]));
                if uid == 0 {
                    app.login_error("登录状态无效，请重新登录".into());
                    return;
                }
                if app.profile.remember {
                    if let Err(e) = profile::credentials(&app.dir)
                        .and_then(|entry| entry.set_password(&cookie).map_err(|e| e.to_string()))
                    {
                        app.profile.remember = false;
                        app.notify(format!("未能保存登录信息：{e}"));
                    }
                }
                let return_page = if app.back.last().map(|entry| entry.page) == Some(Page::Room) {
                    Page::Room
                } else {
                    Page::Library
                };
                // 成功时保留验证动画，不显示个人资料页，也不保留表单中的敏感内容。
                let jump = (app.page == Page::Account && app.account.checking.is_some())
                    .then(|| (Instant::now(), return_page));
                app.account = Account {
                    jump,
                    method: app.account.method,
                    checking: app.account.checking,
                    qr: app.account.qr.take(),
                    uid,
                    cookie,
                    epoch: epoch + 1,
                    name: text(&response, &["/profile/nickname"]).into(),
                    avatar: text(&response, &["/profile/avatarUrl"]).into(),
                    ..Default::default()
                };
                app.changed();
                app.call("/likelist", json!({"uid":uid,"id":uid}), |app, r| match r {
                    Ok(v) => {
                        app.account.likes = v["ids"]
                            .as_array()
                            .map(|ids| ids.iter().map(|id| number(id).to_string()).collect());
                    }
                    Err(e) => app.notify(e),
                });
                app.clear_account_views();
                app.catalog = Catalog::default();
                app.recover_room();
                app.home = Home::default();
                app.discover();
            },
        );
    }
    pub(super) fn log_out(&mut self) {
        if self.account.uid == 0 {
            self.notify("您已退出账号");
            return;
        }
        self.log_out_request();
    }
    fn log_out_request(&mut self) {
        if self.profile.remember {
            if let Err(e) = profile::credentials(&self.dir)
                .and_then(|entry| entry.delete_credential().map_err(|e| e.to_string()))
            {
                self.notify(format!("未删除已保存的会话：{e}"));
                return;
            }
        }
        let api = self.provider.clone();
        let cookie = std::mem::take(&mut self.account.cookie);
        self.task(
            async move { api.call("/logout", json!({}), &cookie).await },
            |app, r| {
                if r.is_err() {
                    app.notify("已退出本机账号，未能通知远端");
                }
            },
        );
        self.account = Account {
            epoch: self.account.epoch + 1,
            ..Default::default()
        };
        self.room = room::Room::default();
        self.home = Home::default();
        self.catalog = Catalog::default();
        self.clear_account_views();
        self.playlist_choices.clear();
        self.fm_loading = false;
        self.profile.remember = false;
        self.enter(Page::Home);
        self.notify("已退出账号");
        self.changed();
    }
    fn qr(&mut self) {
        self.account.pending = true;
        self.account.scanned = false;
        self.account.qr_errors = 0;
        self.account.status.clear();
        self.account.key.clear();
        self.account.qr = None;
        self.account.qr_generation += 1;
        let generation = self.account.qr_generation;
        self.account.qr_request = Some(generation);
        self.call("/login/qr/key", json!({}), move |app, r| {
            if app.account.qr_request != Some(generation) {
                return;
            }
            app.account.qr_request = None;
            app.account.pending = false;
            let response = match r {
                Ok(v) => v,
                Err(e) => {
                    app.account.status = e;
                    return;
                }
            };
            let key = text(&response, &["/data/unikey", "/unikey"]);
            let url = format!("https://music.163.com/login?codekey={key}");
            match make_qr(&app.ctx, &url, Color32::TRANSPARENT) {
                Ok(qr) => app.account.qr = Some(qr),
                Err(error) => {
                    app.account.status = error;
                    return;
                }
            }
            app.account.key = key.into();
            app.account.last = Some(Instant::now());
        });
    }
    pub(super) fn account_back(&mut self) -> bool {
        if self.page != Page::Account
            || self.account.uid != 0
            || self.account.method == Method::Choose
        {
            return false;
        }
        if !self.account.pending || self.account.qr_request.is_some() {
            self.login_method(Method::Choose);
        }
        true
    }
    pub(super) fn tick_account(&mut self) {
        if self.page != Page::Account {
            self.account.jump = None;
            if self.account.method != Method::Choose {
                self.login_method(Method::Choose);
            }
            self.account.transition = None;
            self.account.qr = None;
            return;
        }
        if self
            .account
            .rejected
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(1500))
        {
            self.account.rejected = None;
            self.account.checking = None;
        }
        if let Some((_, target)) = self
            .account
            .jump
            .filter(|(at, _)| at.elapsed() >= Duration::from_secs(3))
        {
            self.account.jump = None;
            if target == Page::Room {
                self.go(Page::Room);
            } else {
                self.shelf = Default::default();
                self.user_catalog(0);
            }
            return;
        }
        if self.account.method != Method::Qr || self.account.key.is_empty() || self.account.pending
        {
            return;
        }
        if let Some(delay) = self
            .account
            .last
            .and_then(|t| Duration::from_secs(1).checked_sub(t.elapsed()))
        {
            self.ctx.request_repaint_after(delay);
            return;
        }
        self.account.last = Some(Instant::now());
        self.account.pending = true;
        let generation = self.account.qr_generation;
        self.account.qr_request = Some(generation);
        self.call(
            "/login/qr/check",
            json!({"key":self.account.key}),
            move |app, r| {
                if app.account.qr_request != Some(generation) {
                    return;
                }
                app.account.qr_request = None;
                app.account.pending = false;
                let Ok(data) = r else {
                    // 仅对扫码状态轮询容忍瞬时失败，不重放登录或短信请求。
                    app.account.qr_errors += 1;
                    if app.account.qr_errors >= 5 {
                        app.login_error("网络错误,点击重试".into());
                    }
                    return;
                };
                app.account.qr_errors = 0;
                match number(&data["code"]) {
                    801 => app.account.scanned = false,
                    802 => app.account.scanned = true,
                    803 => {
                        app.account.key.clear();
                        app.account.checking = Some(Instant::now());
                        app.verify_login(text(&data, &["/cookie"]).to_owned());
                    }
                    _ => app.login_error("二维码过期,点击刷新".into()),
                }
            },
        );
    }
    pub(super) fn account_view(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let screen = ui.ctx().content_rect();
        let mut method = self.account.method;
        let mut offset = 0.;
        let mut opacity = 1.;
        if let Some((at, from)) = self.account.transition {
            let t = at.elapsed().as_secs_f32();
            if t >= 0.76 || ui.ctx().style().animation_time <= 0. {
                self.account.transition = None;
                if method == Method::Choose {
                    self.account.qr = None;
                }
            } else {
                ui.ctx().request_repaint();
                let dir = if from == Method::Choose { 1. } else { -1. };
                if t < 0.26 {
                    method = from;
                    let leave = motion::ease(t / 0.26, [0.25, 0.1, 0.25, 1.]);
                    opacity = 1. - leave;
                    offset = -36. * dir * leave;
                } else {
                    let t = t - 0.26;
                    let slide = |d| 1. - motion::ease(t / d, [0.22, 0.9, 0.32, 1.]);
                    opacity = motion::ease(t / 0.4, [0.25, 0.1, 0.25, 1.]) * (1. - slide(0.5));
                    offset = dir * 46. * slide(0.4) + 28. * slide(0.5);
                }
            }
        }
        let bottom = if method == Method::Choose { 110. } else { 120. };
        let center = pos2(
            area.center().x + offset,
            (area.top() + screen.bottom() - bottom) * 0.5,
        );
        let dock = if self.profile.queue.current().is_some() {
            110.
        } else {
            0.
        };
        let unit = (screen.height() * 0.01)
            .min((center.y - area.top() - 20.) / 26.05)
            .min((screen.bottom() - dock - center.y - 46.) / 26.05)
            .max(5.);
        let mut body = region(ui, area, "login-body");
        if method != self.account.method || self.account.jump.is_some() {
            body.disable();
            body.set_opacity(1.);
        }
        body.multiply_opacity(opacity);
        if let Some((at, _)) = self.account.jump {
            let t = motion::ease(
                (at.elapsed().as_secs_f32() - 2.2) / 0.6,
                [0.47, 0., 0.98, 0.58],
            );
            ui.ctx().request_repaint();
            motion::zoom(&mut body, area, 1. - 0.6 * t, 1. - t, area, |ui| {
                self.login_content(ui, method, center, unit);
            });
        } else if self.account.uid != 0 {
            self.profile_view(&mut body, center, unit);
        } else if method == Method::Choose {
            let ui = &mut body;
            let base = Rect::from_center_size(center, vec2(250., 100.));
            let response = hit(ui, base, "以网易云账号登录");
            let hover = ui
                .ctx()
                .animate_bool_with_time(response.id, response.hovered(), 0.3);
            let card = base.expand2(vec2(15. * hover, 0.));
            ui.painter()
                .rect_filled(card, 0., Color32::from_white_alpha(90));
            if hover > 0. {
                for (x, dir) in [(card.left(), 1.), (card.right(), -1.)] {
                    let edge = Stroke::new(1_f32, INK.gamma_multiply(hover));
                    ui.painter().vline(x, card.y_range(), edge);
                    let end = x + dir * card.width() * 0.5 * hover;
                    for y in [card.top(), card.bottom()] {
                        ui.painter().line_segment([pos2(x, y), pos2(end, y)], edge);
                    }
                }
            }
            logo(ui, center - vec2(58., 0.), 50.);
            ui.painter().text(
                center + vec2(-18., -9.),
                Align2::LEFT_CENTER,
                "网易云音乐",
                FontId::proportional(20.),
                INK,
            );
            ui.painter().text(
                center + vec2(-18., 13.),
                Align2::LEFT_CENTER,
                "以网易云账号登录",
                FontId::proportional(10.),
                INK,
            );
            label(ui, center + vec2(0., 70.), &self.account.status, 12., MUTED);
            if response.clicked() && !self.account.pending {
                self.login_method(Method::Qr);
            }
        } else {
            self.login_content(&mut body, method, center, unit);
        }
    }

    fn login_content(&mut self, ui: &mut Ui, method: Method, center: Pos2, unit: f32) {
        let qr = method == Method::Qr;
        let phone = matches!(method, Method::Phone | Method::Sms);
        let height = if qr {
            27.6 * unit
        } else {
            (if phone { 20.4 } else { 16.9 }) * unit + 22.
        };
        let top = center.y - ((12. + 7. + 5.5) * unit + height + 38.) * 0.5;
        let at = |offset| pos2(center.x, top + offset * unit);
        logo(ui, at(3.25), 6.5 * unit);
        label(ui, at(10.), "登录网易云账号", 2.7 * unit, INK);
        let main = at(19.);
        let footer = main + vec2(0., height + 5.5 * unit + 9.);
        let enabled = self.account.checking.is_none()
            && (!self.account.pending || self.account.qr_request.is_some());
        if qr {
            self.scan_view(ui, main + vec2(0., height * 0.5), unit);
            label(ui, footer, "打开网易云APP扫码登录", 13., INK);
            self.method_links(ui, method, footer + vec2(0., 19.), enabled);
        } else {
            self.credentials_view(ui, method, main, height, unit);
            self.method_links(ui, method, footer, enabled);
            if link(ui, footer + vec2(0., 19.), "没有账号？去注册", enabled) {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab("https://music.163.com/"));
            }
        }
        // 保留原生端的两项可选功能，不挤占原版的两种切换入口。
        if self.account.checking.is_none() {
            let y = footer.y + 44.;
            if method != Method::Cookie && link(ui, pos2(center.x - 98., y), "Cookie", enabled) {
                self.login_method(Method::Cookie);
            }
            let x = if method == Method::Cookie {
                center.x
            } else {
                center.x + 30.
            };
            let remember = Rect::from_center_size(pos2(x, y), vec2(204., 20.));
            if ui
                .put(
                    remember,
                    egui::Checkbox::new(
                        &mut self.profile.remember,
                        egui::RichText::new("在系统凭据存储中记住此账号")
                            .size(12.)
                            .color(MUTED),
                    ),
                )
                .changed()
            {
                self.changed();
            }
        }
    }

    fn profile_view(&mut self, ui: &mut Ui, center: Pos2, unit: f32) {
        let at = |line: f32| center + vec2(0., unit * line);
        let avatar = Rect::from_center_size(at(-11.), Vec2::splat(13. * unit));
        art(ui, avatar, &self.account.avatar, "");
        corners(ui, avatar.expand(6.), 18., Stroke::new(2_f32, INK));
        ui.painter().text(
            avatar.left_top() - vec2(6., 10.),
            Align2::LEFT_BOTTOM,
            "NETEASE MUSIC",
            geo(9.),
            INK,
        );
        label(ui, at(0.), &self.account.name, 2.7 * unit, INK);
        label(
            ui,
            at(4.),
            &format!(
                "用户 {}  ·  已喜欢 {} 首",
                self.account.uid,
                self.account.likes.as_ref().map_or(0, HashSet::len)
            ),
            13.,
            MUTED,
        );
        if login_button(
            ui,
            Rect::from_center_size(at(11.), vec2(30. * unit, 36.)),
            "我的歌单",
            true,
        ) {
            self.user_catalog(0);
        }
        if link(ui, at(17.), "退出登录", true) {
            self.account.jump = None;
            self.log_out();
        }
    }

    fn login_method(&mut self, method: Method) {
        let phone = |m| matches!(m, Method::Sms | Method::Phone);
        if !(phone(self.account.method) && phone(method)) {
            self.account.login.clear();
        }
        if phone(method) && self.account.country.is_empty() {
            self.account.country = "+86".into();
        }
        if self.account.qr_request.take().is_some() {
            self.account.pending = false;
        }
        if (self.account.method == Method::Choose) != (method == Method::Choose) {
            self.account.transition = Some((Instant::now(), self.account.method));
        }
        self.account.focus_login = matches!(method, Method::Mail | Method::Phone | Method::Cookie)
            && !(phone(self.account.method) && phone(method));
        self.account.method = method;
        self.account.checking = None;
        self.account.rejected = None;
        self.account.secret.clear();
        self.account.status.clear();
        self.account.key.clear();
        if method != Method::Choose || self.page != Page::Account {
            self.account.qr = None;
        }
        if method == Method::Qr {
            self.qr();
        }
    }

    fn method_links(&mut self, ui: &mut Ui, current: Method, center: Pos2, enabled: bool) {
        let mut x = center.x
            - match current {
                Method::Qr => 54.,
                Method::Cookie => 90.,
                _ => 60.,
            };
        let mut first = true;
        for (method, title, width) in [
            (Method::Mail, "邮箱登录", 48.),
            (Method::Phone, "手机登录", 48.),
            (Method::Qr, "二维码登录", 60.),
        ] {
            if current == method || (current == Method::Sms && method == Method::Phone) {
                continue;
            }
            if !first {
                label(ui, pos2(x + 6., center.y), "|", 12., MUTED);
                x += 12.;
            }
            if link(ui, pos2(x + width * 0.5, center.y), title, enabled) {
                self.login_method(method);
            }
            first = false;
            x += width;
        }
    }

    fn scan_view(&mut self, ui: &mut Ui, center: Pos2, unit: f32) {
        let checking = self.account.checking.map(|t| t.elapsed().as_secs_f32());
        let waiting = self.account.scanned || checking.is_some();
        let invalid = !self.account.pending
            && self.account.key.is_empty()
            && !waiting
            && self.account.method == Method::Qr;
        let animate = |name, show, duration| {
            ui.ctx()
                .animate_bool_with_time(ui.id().with(name), show, duration)
        };
        let zoom = animate("qr-confirm", waiting, 0.2);
        let banner = animate("qr-banner", waiting || invalid, 0.3);
        let dim = animate("qr-invalid", invalid, 0.3);
        let frame = Rect::from_center_size(center, Vec2::splat((27.6 - 5.6 * zoom) * unit));
        let refresh = (invalid || waiting) && checking.is_none();
        let clicked = refresh && hit(ui, frame, "点击刷新登录二维码").clicked();
        let p = ui.painter();
        let t = checking.unwrap_or(0.);
        let opacity = 1. - ((t - 1.) / 0.2).clamp(0., 1.);
        if let Some(qr) = &self.account.qr {
            egui::Image::new(qr)
                .tint(Color32::WHITE.gamma_multiply((1. - 0.5 * dim) * opacity))
                .paint_at(ui, Rect::from_center_size(center, Vec2::splat(26. * unit)));
        } else if !invalid {
            p.text(
                center,
                Align2::CENTER_CENTER,
                "Loading...",
                display(18.),
                INK,
            );
        }
        let blink = if t < 0.2 {
            1.
        } else if t < 0.5 {
            1. - (((t - 0.2) / 0.06) % 2. - 1.).abs()
        } else {
            0.
        };
        if blink > 0. {
            corners(
                ui,
                frame,
                40.,
                Stroke::new(2_f32, INK.gamma_multiply(blink)),
            );
            for point in [
                frame.left_top(),
                frame.right_top(),
                frame.left_bottom(),
                frame.right_bottom(),
            ] {
                gradient_line(ui, point, (point - center).normalized(), 40., blink);
            }
        }
        let state = if invalid {
            "ERROR"
        } else if checking.is_some() {
            "LOGING..."
        } else if waiting {
            "CONFIRM"
        } else {
            "QRCODE"
        };
        p.text(
            frame.min + vec2(0.2 * unit, 0.),
            Align2::LEFT_BOTTOM,
            state,
            geo(unit),
            INK,
        );
        if (waiting || invalid) && opacity > 0. {
            let title = if !invalid {
                "请确认登录"
            } else if self.account.status.ends_with("点击刷新")
                || self.account.status.ends_with("点击重试")
            {
                self.account.status.as_str()
            } else {
                "网络错误,点击重试"
            };
            let rect = Rect::from_center_size(center, vec2(frame.width().max(148.) * banner, 22.));
            p.rect_filled(
                rect,
                0.,
                (if invalid { Color32::RED } else { INK }).gamma_multiply(opacity),
            );
            p.with_clip_rect(rect.intersect(ui.clip_rect())).text(
                center,
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(14.),
                Color32::WHITE.gamma_multiply(banner * opacity),
            );
        }
        if let Some(t) = checking {
            data_check(ui, frame, t, None);
        }
        if clicked {
            self.qr();
        }
    }

    fn credentials_view(&mut self, ui: &mut Ui, method: Method, top: Pos2, height: f32, unit: f32) {
        let phone = matches!(method, Method::Phone | Method::Sms);
        let sms = method == Method::Sms;
        let cookie = method == Method::Cookie;
        let checking = self.account.checking.is_some();
        let enabled = !checking && !self.account.pending && method == self.account.method;
        let left = top.x - 21.6 * unit;
        let field = |x, y| {
            Rect::from_min_size(
                pos2(left + x * unit, top.y + y * unit),
                vec2(30.2 * unit, 3.6 * unit),
            )
        };
        let address = field(6., 0.);
        let mut secret = field(13., if cookie { 3. } else { 6.6 });
        let field_label = |r: Rect, title: &str| {
            ui.painter().text(
                pos2(left + 5. * unit, r.center().y),
                Align2::RIGHT_CENTER,
                title,
                FontId::proportional(2.2 * unit),
                INK,
            );
        };
        if !cookie {
            field_label(address, if phone { "手机：" } else { "邮箱：" });
        }
        field_label(
            secret,
            if cookie {
                "Cookie："
            } else if sms {
                "验证码："
            } else {
                "密码："
            },
        );
        let fade =
            ui.ctx()
                .animate_bool_with_time(ui.id().with("credentials-check"), checking, 0.2);
        let clip = ui.clip_rect();
        let panel = Rect::from_min_size(pos2(left, top.y), vec2(43.2 * unit, 12. * unit));
        let mut fields = region(ui, panel.expand(6.), "credentials");
        let mut enter = false;
        let mut send = false;
        motion::zoom(&mut fields, panel, 1. - 0.2 * fade, 1. - fade, clip, |ui| {
            if !cookie {
                let mut input = address;
                if phone {
                    let code = Rect::from_min_size(input.min, vec2(6. * unit, input.height()));
                    ui.put(
                        code,
                        TextEdit::singleline(&mut self.account.country)
                            .id_salt("phone-country")
                            .frame(false)
                            .font(FontId::proportional(unit * 2.))
                            .text_color(Color32::from_gray(150))
                            .char_limit(5),
                    );
                    ui.painter().vline(
                        code.right(),
                        code.shrink(4.).y_range(),
                        Stroke::new(0.5_f32, Color32::from_gray(200)),
                    );
                    input.min.x = code.right() + unit;
                }
                let account = ui.put(
                    input,
                    TextEdit::singleline(&mut self.account.login)
                        .id_salt("login-id")
                        .frame(false)
                        .font(FontId::proportional(unit * 2.7))
                        .text_color(INK),
                );
                if std::mem::take(&mut self.account.focus_login) {
                    account.request_focus();
                }
            }
            if sms {
                let wait = self
                    .account
                    .sent
                    .map_or(0, |t| 60u64.saturating_sub(t.elapsed().as_secs()));
                let button = Rect::from_min_size(
                    pos2(secret.right() - 11. * unit, secret.top()),
                    vec2(11. * unit, secret.height()),
                );
                secret.max.x = button.left() - unit;
                let text = if wait > 0 {
                    format!("{wait}s")
                } else {
                    "获取验证码".into()
                };
                send = login_button(
                    ui,
                    button,
                    &text,
                    enabled && wait == 0 && !self.account.login.trim().is_empty(),
                );
            }
            let hint = if sms {
                "请输入验证码"
            } else if cookie {
                "本人账号的 Cookie"
            } else {
                ""
            };
            let empty = self.account.secret.is_empty();
            let edit = ui.put(
                secret,
                TextEdit::singleline(&mut self.account.secret)
                    .id_salt(("login-secret", sms, cookie))
                    .password(!sms)
                    .frame(false)
                    .char_limit(if sms { 6 } else { 131072 })
                    .hint_text(hint)
                    .font(FontId::proportional(if empty && !hint.is_empty() {
                        1.8 * unit
                    } else {
                        2.7 * unit
                    }))
                    .text_color(INK),
            );
            if cookie && std::mem::take(&mut self.account.focus_login) {
                edit.request_focus();
            }
            enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if method == Method::Mail {
                ui.painter().hline(
                    left + 10.2 * unit..=secret.right(),
                    top.y + 11. * unit,
                    Stroke::new(0.5_f32, INK),
                );
            }
        });
        if send {
            self.send_sms();
            return;
        }
        if phone {
            let (other, title) = if sms {
                (Method::Phone, "使用密码登录")
            } else {
                (Method::Sms, "使用验证码登录")
            };
            if text_link(
                ui,
                pos2(left + 6. * unit, top.y + 13. * unit),
                title,
                1.4 * unit,
                enabled,
            ) {
                self.login_method(other);
                return;
            }
        } else if method == Method::Mail
            && text_link(
                ui,
                pos2(left, top.y + 11. * unit),
                "您忘记了密码？",
                1.3 * unit,
                enabled,
            )
        {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab("https://music.163.com/"));
        }
        if let Some(at) = self.account.checking {
            let check = Rect::from_center_size(
                top + vec2(-1.9 * unit, 7.5 * unit),
                Vec2::splat(19. * unit),
            );
            data_check(
                ui,
                check,
                at.elapsed().as_secs_f32(),
                self.account.rejected.map(|at| at.elapsed().as_secs_f32()),
            );
        }
        let button_height = 1.6 * unit + 22.;
        let submit = Rect::from_center_size(
            top + vec2(0., height - button_height * 0.5),
            vec2(30. * unit, button_height),
        );
        if login_button(ui, submit, "登录", enabled) || (enter && enabled) {
            self.submit_login();
        }
        if !checking || self.account.rejected.is_some() {
            label(
                ui,
                top + vec2(0., height + 2.7 * unit),
                &self.account.status,
                12.,
                if self.account.rejected.is_some() {
                    ERROR
                } else {
                    MUTED
                },
            );
        }
    }

    fn send_sms(&mut self) {
        let Some((phone, code)) = self.phone_number() else {
            return;
        };
        self.account.pending = true;
        self.account.status = "正在发送验证码…".into();
        self.call(
            "/captcha/sent",
            json!({"phone":phone,"ctcode":code}),
            |app, r| {
                app.account.pending = false;
                app.account.status = match r {
                    Ok(_) => {
                        app.account.sent = Some(Instant::now());
                        app.notify("验证码已发送");
                        String::new()
                    }
                    Err(e) => {
                        app.notify(&e);
                        e
                    }
                };
            },
        );
    }

    fn phone_number(&mut self) -> Option<(String, String)> {
        let phone: String = self.account.login.split_whitespace().collect();
        let country: String = self.account.country.split_whitespace().collect();
        let code = country.strip_prefix('+').unwrap_or(&country);
        if phone.is_empty()
            || code.is_empty()
            || !phone
                .bytes()
                .chain(code.bytes())
                .all(|b| b.is_ascii_digit())
        {
            self.notify("请输入手机号！");
            return None;
        }
        Some((phone, code.into()))
    }

    fn submit_login(&mut self) {
        let method = self.account.method;
        let number = if matches!(method, Method::Phone | Method::Sms) {
            let Some(number) = self.phone_number() else {
                return;
            };
            Some(number)
        } else {
            None
        };
        let id = self.account.login.trim();
        let missing = self.account.secret.is_empty();
        let problem = match method {
            Method::Mail if missing || id.is_empty() => Some("请输入正确的邮箱或密码！"),
            Method::Mail if !valid_email(id) => Some("请输入正确的邮箱"),
            Method::Phone if missing => Some("请输入密码！"),
            Method::Sms if self.account.secret.trim().is_empty() => Some("请输入验证码！"),
            Method::Cookie if self.account.secret.trim().is_empty() => {
                Some("请输入本人账号的 Cookie")
            }
            _ => None,
        };
        if let Some(message) = problem {
            self.notify(message);
            return;
        }
        self.account.checking = Some(Instant::now());
        let secret = std::mem::take(&mut self.account.secret);
        let (phone, code) = number.unwrap_or_default();
        let (route, data) = match self.account.method {
            Method::Cookie => return self.verify_login(secret),
            Method::Sms => (
                "/login/cellphone",
                json!({"phone":phone,"countrycode":code,"captcha":secret.split_whitespace().collect::<String>()}),
            ),
            Method::Phone => (
                "/login/cellphone",
                json!({"phone":phone,"countrycode":code,"password":secret}),
            ),
            Method::Mail => ("/login", json!({"email":id,"password":secret})),
            _ => return,
        };
        self.account.pending = true;
        self.account.status = "正在登录…".into();
        self.call(route, data, |app, r| {
            app.account.pending = false;
            match r {
                Ok(v) => app.verify_login(text(&v, &["/cookie"]).to_owned()),
                Err(e) => app.login_error(e),
            }
        });
    }
}

fn valid_email(email: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    email.split_once('@').is_some_and(|(user, domain)| {
        part(user) && domain.contains('.') && domain.split('.').all(part)
    })
}

fn gradient_line(ui: &Ui, start: Pos2, direction: Vec2, length: f32, opacity: f32) {
    let step = direction * (length / 10.);
    for i in 0..10 {
        let from = start + step * i as f32;
        let alpha = (1. - (i as f32 - 2.).max(0.) * 0.13) * opacity;
        ui.painter().line_segment(
            [from, from + step],
            Stroke::new(1_f32, INK.gamma_multiply(alpha)),
        );
    }
}

// DataCheckAnimaton.vue：先闪黑，再逐格从星号切为斜线，最后向下擦除底色。
fn data_check(ui: &Ui, rect: Rect, t: f32, rejected: Option<f32>) {
    if t < 2.3 || rejected.is_some() {
        ui.ctx().request_repaint();
    }
    if t < 0.3 || (0.42..0.48).contains(&t) {
        return;
    }
    let p = ui.painter();
    let clear = if rejected.is_some() {
        0.
    } else {
        motion::ease((t - 1.7) / 0.6, [0.24, 1., 0.48, 0.98])
    };
    let error = rejected.is_some_and(|time| time >= 1.);
    let ink = if error { Color32::RED } else { INK };
    if clear < 1. && !rejected.is_some_and(|time| (1.12..1.18).contains(&time)) {
        let mut fill = rect;
        fill.min.y += rect.height() * clear;
        p.rect_filled(fill, 0., ink);
    }
    let b = rejected.unwrap_or(t);
    let white = (0.6..1.35).contains(&b) || (1.45..1.5).contains(&b) || (error && b >= 1.55);
    let scale = 0.99 - 0.05 * motion::ease((b - 0.6) / 0.4, [0.25, 0.1, 0.25, 1.]);
    let border = Rect::from_center_size(rect.center(), rect.size() * scale);
    p.rect_stroke(
        border,
        0.,
        Stroke::new(6_f32, if white { Color32::WHITE } else { ink }),
        StrokeKind::Inside,
    );
    let gray = if rejected.is_some() {
        255
    } else {
        (255. * ((1.9 - t) / 0.2).clamp(0., 1.)) as u8
    };
    for i in 0..4 {
        let local = t - (0.6 + i as f32 * 0.2);
        let symbol = if (0.5..0.6).contains(&t) || local >= 0.18 {
            "/"
        } else if (0.0..0.1).contains(&local) {
            "*"
        } else {
            continue;
        };
        let point = border.center()
            + vec2((i % 2) as f32 - 0.5, (i / 2) as f32 - 0.5) * (border.width() * 0.5 - 6.);
        p.text(
            point,
            Align2::CENTER_CENTER,
            symbol,
            heavy(46_f32.min(rect.width() * 0.35)),
            Color32::from_gray(gray),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn switching_login_types_drops_secrets_but_cannot_bypass_sms_cooldown() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(
            Context::default(),
            Handle::current(),
            dir.path().into(),
            Profile::default(),
            vec![],
            Integration::default(),
        );
        app.page = Page::Account;
        app.login_method(Method::Phone);
        app.account.login = "123 456".into();
        app.account.secret = "discard".into();
        let sent = Instant::now();
        app.account.sent = Some(sent);
        app.login_method(Method::Sms);
        assert_eq!(app.phone_number(), Some(("123456".into(), "86".into())));
        assert!(app.account.secret.is_empty());
        app.account.secret = "123456".into();
        app.login_method(Method::Mail);
        assert!(app.account.secret.is_empty());
        assert!(app.account.login.is_empty());
        assert_eq!(app.account.sent, Some(sent));
        assert!(app.account_back());
        assert!(app.account.method == Method::Choose);
        assert!(!app.account_back());
    }

    #[test]
    fn rejects_invalid_mail_before_submitting_credentials() {
        assert!(valid_email("user_name@music.example.org"));
        for email in [
            "no-domain",
            "user@localhost",
            "user@example..org",
            "a@b@c.org",
            "@example.org",
        ] {
            assert!(!valid_email(email));
        }
    }
}

fn logo(ui: &Ui, center: Pos2, side: f32) {
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    ui.painter()
        .rect_filled(rect, 0., Color32::from_rgb(226, 0, 0));
    egui::Image::new(egui::include_image!(
        "../../../../src/assets/img/netease-music.png"
    ))
    .paint_at(ui, rect);
}

fn label(ui: &Ui, center: Pos2, text: &str, size: f32, color: Color32) {
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}

fn link(ui: &mut Ui, center: Pos2, title: &str, enabled: bool) -> bool {
    text_link(
        ui,
        center - vec2(title.chars().count() as f32 * 6., 0.),
        title,
        12.,
        enabled,
    )
}

fn text_link(ui: &mut Ui, left: Pos2, title: &str, size: f32, enabled: bool) -> bool {
    let width = title.chars().count() as f32 * size;
    let center = left + vec2(width * 0.5, 0.);
    let area = Rect::from_center_size(center, vec2(width + 6., (size * 1.4).max(18.)));
    let response = enabled.then(|| hit(ui, area, title));
    let hover = ui.ctx().animate_bool_with_time(
        ui.id().with(title),
        response.as_ref().is_some_and(egui::Response::hovered),
        0.2,
    );
    label(
        ui,
        center,
        title,
        size,
        Color32::from_gray(((1. - hover) * 111.) as u8),
    );
    response.is_some_and(|r| r.clicked())
}

fn login_button(ui: &mut Ui, area: Rect, title: &str, enabled: bool) -> bool {
    let response = enabled.then(|| hit(ui, area, title));
    let hover = response.as_ref().is_some_and(egui::Response::hovered);
    let color = if enabled {
        INK
    } else {
        INK.gamma_multiply(0.4)
    };
    let p = ui.painter();
    p.rect_stroke(area, 0., Stroke::new(1_f32, color), StrokeKind::Inside);
    if hover {
        p.rect_filled(area, 0., INK);
    }
    if area.width() >= 145. {
        let amount = ui
            .ctx()
            .animate_bool_with_time(ui.id().with((title, "lines")), hover, 0.1);
        if amount > 0. {
            for (x, dir) in [(area.left(), -1.), (area.right(), 1.)] {
                let start = pos2(x + dir * (20. - amount * 10.), area.center().y);
                gradient_line(ui, start, vec2(dir, 0.), 30., amount);
            }
        }
    }
    label(
        ui,
        area.center(),
        title,
        if area.width() < 145. {
            area.width() * 1.6 / 11.
        } else {
            14.
        },
        if hover { Color32::WHITE } else { color },
    );
    response.is_some_and(|r| r.clicked())
}
