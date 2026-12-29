use super::*;
use crate::updates::{ABOUT, AUTO, CHECK, LATER, OPEN, SKIP};

const BORDER: u32 = 0xdfe2e9;
const SIDE: u32 = 0xf5f5f8;
// Dashboard-only IDs. Tray device commands are dispatched via WM_COMMAND separately.
const MEDIA_FIRST: usize = DEVICE;
const MEDIA_LAST: usize = MEDIA_FIRST + ble::ams::BUTTON_COUNT - 1;
const NAV: [(usize, &str, &str, u32); 7] = [
    (11, "\u{e8ea}", "我的设备", LIGHT.accent),
    (12, "\u{ea8f}", "通知设置", 0x8955d8),
    (13, "\u{e9d9}", "连接详情", 0x008c72),
    (ABOUT, "\u{e946}", "关于与更新", 0x4f5769),
    (14, "\u{e702}", "蓝牙设置", 0x246ae0),
    (1, "\u{e736}", "使用教程", 0x4f5769),
    (15, "\u{e713}", "外观设置", 0x4f5769),
];
type Box2d = [i32; 4];
struct Label {
    bounds: Box2d,
    text: String,
    size: i32,
    color: u32,
    bold: bool,
    icon: bool,
    center: bool,
}

// Layout produces both drawing commands and hit areas. Flush GDI+ before
// drawing ClearType text into the same memory DC.
struct Sheet<'a> {
    g: Canvas,
    text: Vec<Label>,
    buttons: Vec<(usize, Box2d)>,
    ui: &'a Visuals,
    p: &'a Palette,
}
impl Sheet<'_> {
    fn label(&mut self, r: Box2d, s: &str, size: i32, c: u32, bold: bool) {
        self.text.push(Label {
            bounds: r,
            text: s.to_owned(),
            size,
            color: c,
            bold,
            icon: false,
            center: false,
        });
    }
    fn centered(&mut self, r: Box2d, s: &str, size: i32, c: u32, bold: bool) {
        self.label(r, s, size, c, bold);
        self.text.last_mut().unwrap().center = true;
    }
    fn icon(&mut self, r: Box2d, s: &str, size: i32, c: u32) {
        self.label(r, s, size, c, false);
        self.text.last_mut().unwrap().icon = true;
    }
    unsafe fn fill(&self, r: Box2d, radius: f32, color: u32) {
        self.g.panel(r.map(|a| a as f32), radius, color, 1.);
    }
    unsafe fn row(&self, [x, y, w, h]: Box2d, active: bool) {
        let p = self.p;
        self.fill([x, y, w, h], 10., if active { p.accent } else { BORDER });
        self.fill(
            [x + 1, y + 1, w - 2, h - 2],
            9.,
            if active {
                mix(p.base, p.accent, 0.092)
            } else {
                p.base
            },
        );
    }
    unsafe fn button(&mut self, id: usize, r: Box2d) {
        self.buttons.push((id, r));
        let a = self.ui.strength(id);
        if a > 0. {
            self.g.panel(
                r.map(|i| i as f32),
                7.,
                if id == 5 { 0xf84a4a } else { 0x465776 },
                a * if id == 5 { 0.24 } else { 0.085 },
            );
        }
    }
    unsafe fn toggle(&mut self, x: i32, y: i32) {
        let t = self.ui.switch.value();
        self.switch_at(x, y, t);
    }
    unsafe fn switch_at(&mut self, x: i32, y: i32, t: f32) {
        self.fill([x, y - 10, 36, 20], 10., mix(0x9ba3b2, self.p.accent, t));
        self.g
            .dot((x + 10) as f32 + 16. * t, y as f32, 7.7, 0xffffff, 1.);
    }
    unsafe fn chrome(&mut self, app: &App, w: i32, h: i32, s: i32) {
        let p = self.p;
        self.fill([-2, -2, s + 2, h + 4], 1., SIDE);
        self.g
            .line(&[(s as f32, 0.), (s as f32, h as f32)], 0.86, BORDER);
        self.g
            .line(&[(s as f32, 56.), (w as f32, 56.)], 0.86, BORDER);
        let expanded = s >= 186;
        if expanded {
            self.ui.logo.draw(&self.g, 27., 28., 28.);
            self.label([48, 0, s - 78, 56], "PulseBridge", 16, p.ink, true);
        }
        let fold_x = s - 44 + (s - 56) * 5 / 136;
        self.button(10, [fold_x, 11, 32, 34]);
        self.centered(
            [fold_x, 10, 32, 34],
            if self.ui.rail.to == 1. { "«" } else { "»" },
            20,
            p.secondary,
            false,
        );
        let ys = [61, 99, 137, h - 170, h - 132, h - 94, h - 45];
        for ((id, icon, name, tint), y) in NAV.into_iter().zip(ys) {
            let selected = self.ui.page == id || (id == 12 && self.ui.page == APP_PAGE);
            let r = [8, y, s - 16, 35];
            if selected {
                self.fill(r, 7., 0xe4e5eb);
            }
            self.button(id, r);
            if id == ABOUT && app.updates.release().is_some() {
                self.g
                    .dot((s - 21) as f32, (y + 10) as f32, 3.6, 0xe54452, 1.);
            }
            self.icon(
                [10, y, 34, 35],
                icon,
                17,
                if id == 11 { p.accent } else { tint },
            );
            if s > 123 {
                self.label([46, y, s - 53, 35], name, 14, p.ink, selected);
            }
            if selected {
                self.icon(
                    [s + 20, 0, 25, 56],
                    icon,
                    19,
                    if id == 11 { p.accent } else { tint },
                );
                self.label([s + 51, 0, 94, 56], name, 17, p.ink, true);
            }
        }
        for y in [h - 181, h - 53] {
            self.g
                .line(&[(16., y as f32), ((s - 16) as f32, y as f32)], 0.9, BORDER);
        }
        let status = match app.status {
            Status::Offline => 0x848b9b,
            Status::Connecting => 0xd9820b,
            _ => p.online,
        };
        let badge = s + if self.ui.page == ABOUT { 151 } else { 135 };
        self.fill([badge, 14, 81, 28], 14., BORDER);
        self.fill([badge + 1, 15, 79, 26], 13., p.base);
        self.g.dot((badge + 15) as f32, 28., 3.5, status, 1.);
        self.label(
            [badge + 26, 14, 52, 28],
            app.status.label(),
            13,
            p.ink,
            false,
        );
        let pair = [w - 296, 11, 135, 34];
        self.button(16, pair);
        self.fill(pair, 7., mix(p.accent, p.ink, self.ui.strength(16) * 0.14));
        if app.pairing {
            self.centered(pair, "结束配对", 14, p.base, true);
        } else {
            self.icon([w - 290, 11, 25, 34], "\u{e710}", 14, p.base);
            self.label([w - 262, 11, 99, 34], PAIR_LABEL, 13, p.base, true);
        }
        for (id, x, icon, size) in [
            (3, w - 155, "\u{e712}", 17),
            (4, w - 113, "\u{e921}", 12),
            (
                9,
                w - 77,
                if IsZoomed(app.main) != 0 {
                    "\u{e923}"
                } else {
                    "\u{e922}"
                },
                12,
            ),
            (5, w - 41, "\u{e711}", 12),
        ] {
            let r = [x, 11, 34, 34];
            self.button(id, r);
            self.icon(r, icon, size, p.secondary);
        }
    }
    unsafe fn media(&mut self, controls: &ble::ams::Controls, x: i32, right: i32, y: i32) {
        use ble::ams::Playback;
        let p = self.p;
        let player = &controls.player;
        let state = match player.playback {
            Some(Playback::Playing) => "正在播放",
            Some(Playback::Paused) => "已暂停",
            Some(Playback::FastForwarding) => "快进中",
            Some(Playback::Rewinding) => "快退中",
            None => "iPhone 媒体",
        };
        let subtitle = if player.artist.is_empty() {
            state.to_owned()
        } else {
            format!("{state}  ·  {}", player.artist)
        };
        let title = if !player.title.is_empty() {
            &player.title
        } else if player.playback.is_some() {
            "iPhone 媒体"
        } else {
            "等待手机播放"
        };
        self.fill([x, y, right - x, 72], 10., SIDE);
        let text_x = if right - x >= 530 {
            self.fill([x + 17, y + 16, 40, 40], 10., p.base);
            self.icon([x + 17, y + 16, 40, 40], "\u{e8d6}", 21, p.accent);
            x + 70
        } else {
            x + 14
        };
        let width = right - text_x - 320;
        self.label([text_x, y + 10, width, 27], title, 16, p.ink, true);
        self.label(
            [text_x, y + 37, width, 24],
            &subtitle,
            14,
            p.secondary,
            false,
        );
        let center = if player.playback == Some(Playback::Playing) {
            "\u{e769}"
        } else {
            "\u{e768}"
        };
        let separator = (right - 165) as f32;
        self.g.line(
            &[(separator, (y + 22) as f32), (separator, (y + 50) as f32)],
            1.,
            BORDER,
        );
        let volume = player
            .volume
            .map_or_else(|| "—".into(), |v| format!("{v}%"));
        self.icon([right - 114, y + 16, 19, 40], "\u{e767}", 15, p.secondary);
        self.centered([right - 95, y + 16, 43, 40], &volume, 14, p.ink, false);
        for (i, (button, (offset, glyph))) in player
            .buttons()
            .into_iter()
            .zip([
                (310, "\u{e892}"),
                (263, center),
                (216, "\u{e893}"),
                (154, "\u{e738}"),
                (52, "\u{e710}"),
            ])
            .enumerate()
        {
            let r = [right - offset, y + 16, 40, 40];
            let enabled = button.is_some();
            if i == 1 && enabled {
                self.fill(r, 20., p.accent);
            }
            if enabled {
                self.button(MEDIA_FIRST + i, r);
            }
            let color = if !enabled {
                0xa7afbd
            } else if i == 1 {
                p.base
            } else {
                p.ink
            };
            self.icon(r, glyph, 17, color);
        }
    }
    unsafe fn devices(&mut self, app: &App, x: i32, right: i32, h: i32) -> (Vec<String>, usize) {
        let p = self.p;
        let online = matches!(app.status, Status::Linked | Status::Connected);
        let mut list = Vec::new();
        if online && !app.active_id.is_empty() {
            list.push((app.active_id.as_str(), app.phone.as_str()));
        }
        if !self.ui.connected_only {
            for phone in &app.phones {
                if !online || !phone.id.eq_ignore_ascii_case(&app.active_id) {
                    list.push((&phone.id, &phone.name));
                }
            }
        }
        self.fill([x, 70, 216, 38], 10., 0xeeeef2);
        let selection = x + 3 + (105. * self.ui.filter.value()).round() as i32;
        self.fill([selection, 74, 105, 32], 8., 0xe1e3ea);
        self.fill([selection, 73, 105, 32], 8., p.base);
        for (id, label, icon, u) in [
            (17, "全部设备", "\u{e8bc}", x + 3),
            (18, "已连接", "\u{e702}", x + 108),
        ] {
            let selected = (id == 18) == self.ui.connected_only;
            let c = if selected { p.accent } else { p.secondary };
            self.button(id, [u, 73, 105, 32]);
            self.icon([u + 8, 73, 25, 32], icon, 15, c);
            self.label([u + 37, 73, 64, 32], label, 14, c, selected);
        }
        self.button(2, [right - 124, 71, 124, 36]);
        self.label(
            [right - 114, 71, 68, 36],
            "通知弹窗",
            14,
            p.secondary,
            false,
        );
        self.toggle(right - 40, 89);
        let notice = !list.is_empty()
            && (app.pairing
                || (!online
                    && !list
                        .iter()
                        .any(|(id, _)| id.eq_ignore_ascii_case(&app.active_id))));
        let start = if notice { 162 } else { 122 };
        if notice {
            self.label([x, 114, right - x, 38], &app.hint, 14, p.secondary, false);
        }
        if list.is_empty() {
            let cy = 134 + (h - 134) / 2 - 20;
            self.icon([x, cy - 64, right - x, 53], "\u{e8ea}", 40, 0x98a4b6);
            let title = if app.pairing && app.status == Status::Connecting {
                "等待配对确认"
            } else if self.ui.connected_only {
                "当前没有已连接的设备"
            } else if app.status == Status::Connecting {
                "正在寻找设备"
            } else {
                "还没有连接设备"
            };
            self.centered([x, cy - 5, right - x, 34], title, 17, p.ink, true);
            let hint = if self.ui.connected_only && !app.pairing {
                "切换到「全部设备」查看已配对的手机"
            } else {
                &app.hint
            };
            self.centered([x, cy + 31, right - x, 24], hint, 14, p.secondary, false);
            return (vec![], 0);
        }
        let h = if let Some(controls) = app
            .media
            .as_ref()
            .filter(|_| app.status == Status::Connected && !app.locked)
        {
            self.media(controls, x, right, h - 92);
            h - 98
        } else {
            h
        };
        let capacity = ((h - start - 12) / 82).clamp(1, 60) as usize;
        let cap = if list.len() > capacity {
            ((h - start - 48) / 82).clamp(1, 60) as usize
        } else {
            capacity
        };
        let max = list.len().saturating_sub(cap);
        let offset = self.ui.offset.min(max);
        let mut targets = vec![];
        for (n, (id, name)) in list.iter().skip(offset).take(cap).enumerate() {
            let y = start + 82 * n as i32;
            let current = app.active_id.eq_ignore_ascii_case(id);
            let active = current && online;
            self.row([x, y, right - x, 72], active);
            self.fill(
                [x + 17, y + 16, 40, 40],
                10.,
                if active { 0xffffff } else { 0xf2f4f8 },
            );
            self.icon(
                [x + 17, y + 16, 40, 40],
                "\u{e8ea}",
                23,
                if active { p.accent } else { p.secondary },
            );
            let width = right - x - 235;
            self.label(
                [x + 70, y + 10, width, 27],
                if name.is_empty() { "iPhone" } else { name },
                16,
                p.ink,
                true,
            );
            let sub = if current && app.status != Status::Connecting {
                &app.hint
            } else if current {
                "正在连接手机…"
            } else {
                "已配对"
            };
            self.label([x + 70, y + 37, width, 24], sub, 14, p.secondary, false);
            if active {
                self.g
                    .dot((right - 141) as f32, (y + 36) as f32, 3.3, p.accent, 1.);
                self.label([right - 131, y, 58, 72], "使用中", 14, p.ink, false);
                for (button, u, icon) in
                    [(21, right - 84, "\u{e895}"), (20, right - 47, "\u{e946}")]
                {
                    let r = [u, y + 18, 35, 36];
                    self.button(button, r);
                    self.icon(r, icon, 16, p.secondary);
                }
            } else {
                let r = [right - 90, y + 18, 74, 36];
                self.button(31 + n, r);
                self.icon([right - 86, y + 18, 25, 36], "\u{e768}", 14, p.accent);
                self.label([right - 55, y + 18, 39, 36], "连接", 14, p.accent, false);
            }
            targets.push((*id).to_string());
        }
        self.pager(right, h, offset, cap, list.len());
        (targets, max)
    }
    unsafe fn pager(&mut self, right: i32, h: i32, offset: usize, cap: usize, total: usize) {
        let max = total.saturating_sub(cap);
        let p = self.p;
        if max > 0 {
            self.centered(
                [right - 220, h - 43, 126, 34],
                &format!("{}–{} / {}", offset + 1, offset + cap, total),
                14,
                p.secondary,
                false,
            );
            for (id, u, icon, enabled) in [
                (25, right - 83, "\u{e74a}", offset > 0),
                (26, right - 40, "\u{e74b}", offset < max),
            ] {
                let r = [u, h - 43, 38, 34];
                if enabled {
                    self.button(id, r);
                }
                self.icon(r, icon, 15, if enabled { p.ink } else { BORDER });
            }
        }
    }
    unsafe fn sources(&mut self, app: &App, x: i32, right: i32, h: i32) -> (Vec<String>, usize) {
        let p = self.p;
        self.button(APP_PAGE, [x, 69, 102, 35]);
        self.icon([x, 69, 25, 35], "\u{e72b}", 14, p.accent);
        self.label([x + 28, 69, 74, 35], "应用通知", 15, p.ink, true);
        let hint = if app.save_failed {
            "设置保存失败，请检查本地目录权限"
        } else if app.paused {
            "全局弹窗已关闭，开启后按下方设置显示"
        } else {
            "收到新应用的通知后，会自动加入列表"
        };
        self.centered(
            [x + 111, 69, right - x - 111, 35],
            hint,
            13,
            p.secondary,
            false,
        );
        let cap = ((h - 158) / 68).clamp(1, 21) as usize;
        let max = app.apps.0.len().saturating_sub(cap);
        let offset = self.ui.offset.min(max);
        let mut targets = vec![];
        for (i, r) in app.apps.0.iter().rev().skip(offset).take(cap).enumerate() {
            let y = 111 + i as i32 * 68;
            let key = 31 + i * 3;
            self.row([x, y, right - x, 61], false);
            if let Some(ch) = self
                .g
                .source_icon(app, &r.id, (x + 32) as f32, (y + 30) as f32, 32.)
            {
                self.centered([x + 16, y + 14, 32, 32], &ch.to_string(), 19, p.base, true);
            }
            let name = apps::name(&r.id);
            self.label([x + 62, y + 6, right - x - 359, 25], name, 15, p.ink, true);
            self.label(
                [x + 62, y + 30, right - x - 359, 23],
                if name == r.id { "来自 iPhone" } else { &r.id },
                12,
                p.secondary,
                false,
            );
            self.button(key + 2, [right - 291, y + 11, 78, 39]);
            self.centered(
                [right - 291, y + 11, 78, 39],
                if r.icon.is_some() {
                    "自定图标"
                } else {
                    "更换图标"
                },
                13,
                p.accent,
                false,
            );
            self.button(key + 1, [right - 210, y + 11, 102, 39]);
            self.centered(
                [right - 210, y + 11, 79, 39],
                apps::MODES[r.mode],
                13,
                p.ink,
                false,
            );
            self.icon([right - 136, y + 11, 22, 39], "\u{e70d}", 11, p.secondary);
            self.button(key, [right - 104, y + 11, 95, 39]);
            self.label(
                [right - 99, y + 11, 41, 39],
                if r.blocked { "屏蔽" } else { "允许" },
                13,
                p.secondary,
                false,
            );
            self.switch_at(right - 58, y + 30, if r.blocked { 0. } else { 1. });
            targets.extend([r.id.clone(), r.id.clone(), r.id.clone()]);
        }
        self.pager(right, h, offset, cap, app.apps.0.len());
        (targets, max)
    }
    unsafe fn about(&mut self, app: &App, x: i32, right: i32) {
        let p = self.p;
        let u = &app.updates;
        let width = right - x;
        self.row([x, 78, width, 84], false);
        self.ui.logo.draw(&self.g, (x + 43) as f32, 120., 44.);
        self.label(
            [x + 82, 91, width - 222, 30],
            &format!("PulseBridge   v{}", updates::CURRENT),
            18,
            p.ink,
            true,
        );
        self.label(
            [x + 82, 122, width - 222, 24],
            u.status,
            13,
            p.secondary,
            false,
        );
        let check = [right - 128, 102, 108, 36];
        if !u.checking() {
            self.button(CHECK, check);
        }
        self.fill(
            check,
            7.,
            mix(p.accent, p.ink, self.ui.strength(CHECK) * 0.14),
        );
        self.centered(
            check,
            if u.checking() {
                "检查中…"
            } else {
                "检查更新"
            },
            14,
            p.base,
            true,
        );
        self.row([x, 174, width, 72], false);
        self.icon([x + 21, 174, 44, 72], "\u{e895}", 21, p.accent);
        self.label(
            [x + 82, 184, width - 176, 25],
            "自动检查更新",
            15,
            p.ink,
            true,
        );
        self.label(
            [x + 82, 210, width - 176, 24],
            if u.auto() {
                "启动时和每 24 小时检查 GitHub 正式版"
            } else {
                "仅在手动检查时访问 GitHub"
            },
            13,
            p.secondary,
            false,
        );
        self.button(AUTO, [x, 174, width, 72]);
        self.switch_at(right - 56, 210, if u.auto() { 1. } else { 0. });
        if let Some(r) = u.release() {
            self.row([x, 258, width, 184], true);
            self.label(
                [x + 22, 270, width - 170, 28],
                &format!("新版 {} 已发布", r.version),
                16,
                p.accent,
                true,
            );
            self.label(
                [right - 144, 270, 130, 28],
                &format!("Windows · {} KB", r.kib),
                13,
                p.secondary,
                false,
            );
            if r.notes.is_empty() {
                self.label(
                    [x + 22, 303, width - 44, 24],
                    "在 GitHub 上查看完整更新日志和下载文件。",
                    14,
                    p.ink,
                    false,
                );
            }
            for (i, line) in r.notes.iter().enumerate() {
                self.label(
                    [x + 22, 302 + 25 * i as i32, width - 44, 25],
                    &format!("•  {line}"),
                    14,
                    p.ink,
                    false,
                );
            }
            if !u.checking() {
                for (id, label, pos) in [
                    (SKIP, "跳过此版本", x + 12),
                    (LATER, "稍后提醒", right - 246),
                ] {
                    self.button(id, [pos, 390, 100, 36]);
                    self.centered([pos, 390, 100, 36], label, 14, p.secondary, false);
                }
            }
            let open = [right - 142, 390, 122, 36];
            self.button(OPEN, open);
            self.fill(
                open,
                7.,
                mix(p.accent, p.ink, self.ui.strength(OPEN) * 0.14),
            );
            self.centered(open, "前往下载  ↗", 14, p.base, true);
        } else {
            self.row([x, 258, width, 72], false);
            self.icon([x + 21, 258, 44, 72], "\u{e8a5}", 21, p.accent);
            self.label([x + 82, 268, width - 220, 25], "版本记录", 15, p.ink, true);
            self.label(
                [x + 82, 294, width - 220, 24],
                "查看发布说明，手动下载 Windows 便携版",
                13,
                p.secondary,
                false,
            );
            self.button(OPEN, [x, 258, width, 72]);
            self.centered(
                [right - 114, 258, 102, 72],
                "GitHub  ↗",
                14,
                p.accent,
                false,
            );
        }
        self.label(
            [
                x + 2,
                if u.release().is_some() { 451 } else { 342 },
                width - 4,
                27,
            ],
            if u.save_error {
                "更新设置未能保存，请检查本地目录权限。"
            } else {
                "检查更新只获取公开版本信息，不会上传通知或设备标识。"
            },
            13,
            p.secondary,
            false,
        );
    }
    unsafe fn settings(&mut self, app: &App, x: i32, right: i32) {
        let p = self.p;
        let ui = self.ui;
        let summary = if ui.page == 13 {
            app.monitor.summary()
        } else {
            String::new()
        };
        let rows = match ui.page {
            12 => vec![
                (
                    "\u{ea8f}",
                    "通知弹窗",
                    "在桌面右下角显示新的 iPhone 通知",
                    2,
                    "",
                ),
                (
                    "\u{e7e7}",
                    "测试弹窗",
                    if app.paused {
                        "开启通知弹窗后即可测试"
                    } else {
                        "用一条本地示例查看通知效果"
                    },
                    if app.paused { 0 } else { 19 },
                    "预览",
                ),
                (
                    "\u{e8a5}",
                    "长消息预览",
                    if app.paused {
                        "开启通知弹窗后即可测试"
                    } else {
                        "查看长标题和多行正文的展开效果"
                    },
                    if app.paused { 0 } else { 29 },
                    "预览",
                ),
                (
                    "\u{e71d}",
                    "应用通知",
                    "按应用设置弹窗、预览内容和图标",
                    APP_PAGE,
                    "管理",
                ),
            ],
            13 => vec![
                ("\u{e702}", "蓝牙连接", app.hint.as_str(), 21, "重新连接"),
                ("\u{e9d9}", "运行监控与诊断", &summary, 27, "查看详情"),
            ],
            _ => vec![
                ("", THEMES[0], "蓝色强调色", 22, ""),
                ("", THEMES[1], "绿色强调色", 23, ""),
                ("", THEMES[2], "紫色强调色", 24, ""),
            ],
        };
        for (index, (icon, title, hint, id, action)) in rows.iter().enumerate() {
            let y = 78 + index as i32 * 86;
            let r = [x, y, right - x, 76];
            let theme = ui.page == 15;
            self.row(r, theme && index == ui.theme);
            if *id != 0 {
                self.button(*id, r);
            }
            if theme {
                self.g.dot(
                    (x + 36) as f32,
                    (y + 38) as f32,
                    12.,
                    PALETTES[index].accent,
                    1.,
                );
                if index == ui.theme {
                    self.icon([right - 60, y, 42, 76], "\u{e73e}", 18, p.accent);
                }
            } else {
                self.icon([x + 14, y, 44, 76], icon, 21, p.accent);
            }
            self.label(
                [x + 67, y + 12, right - x - 193, 25],
                title,
                15,
                p.ink,
                true,
            );
            self.label(
                [x + 67, y + 39, right - x - 193, 24],
                hint,
                14,
                p.secondary,
                false,
            );
            if *id == 2 {
                self.toggle(right - 58, y + 38);
            } else {
                self.centered(
                    [right - 110, y, 98, 76],
                    action,
                    14,
                    if *id == 0 { p.secondary } else { p.accent },
                    false,
                );
            }
        }
    }
}

impl Visuals {
    pub fn hit(&self, (x, y): (i32, i32)) -> usize {
        self.buttons
            .iter()
            .find_map(|&(id, [u, v, w, h])| {
                ((u..u + w).contains(&x) && (v..v + h).contains(&y)).then_some(id)
            })
            .unwrap_or(0)
    }
    pub fn next_focus(&mut self, back: bool) {
        let n = self.buttons.len();
        if n == 0 {
            return;
        }
        let i = self.buttons.iter().position(|(id, _)| *id == self.focus);
        let next = if back {
            (i.unwrap_or(0) + n - 1) % n
        } else {
            i.map_or(0, |i| (i + 1) % n)
        };
        self.focus = self.buttons[next].0;
    }
}
impl App {
    pub(crate) unsafe fn update_media(&mut self, next: Option<ble::ams::Controls>) {
        if (MEDIA_FIRST..=MEDIA_LAST).contains(&self.ui.down) {
            let index = self.ui.down - MEDIA_FIRST;
            let intent = |controls: &ble::ams::Controls| {
                let player = &controls.player;
                (
                    player.buttons()[index],
                    (index == 1).then_some(player.playback),
                )
            };
            // Play and pause share an ID, and even Toggle changes meaning when
            // the phone pauses. Cancel the press before replacing its meaning.
            if self.media.as_ref().map(intent) != next.as_ref().map(intent) {
                self.cancel_media_press();
            }
        }
        self.media = next;
    }
    pub(crate) unsafe fn clear_media(&mut self) {
        self.media = None;
        if (MEDIA_FIRST..=MEDIA_LAST).contains(&self.ui.focus) {
            self.ui.focus = 0;
        }
        self.cancel_media_press();
    }
    unsafe fn cancel_media_press(&mut self) {
        if (MEDIA_FIRST..=MEDIA_LAST).contains(&self.ui.down) {
            self.ui.down = 0;
            if GetCapture() == self.main {
                ReleaseCapture();
            }
        }
    }
    pub(crate) fn scroll_devices(&mut self, step: isize) {
        self.ui.offset = self
            .ui
            .offset
            .saturating_add_signed(step)
            .min(self.ui.max_offset);
    }
    pub(crate) unsafe fn dashboard_action(&mut self, id: usize) {
        match id {
            9 => {
                ShowWindow(
                    self.main,
                    if IsZoomed(self.main) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            10 => self.ui.rail.set(1. - self.ui.rail.to, self.ui.motion),
            11..=13 | 15 => {
                self.ui.page = id;
                self.ui.offset = 0;
            }
            14 => self.command(SETTINGS),
            16 => self.command(if self.pairing { RETRY } else { PAIR }),
            17 | 18 => {
                self.ui.connected_only = id == 18;
                self.ui.offset = 0;
                self.ui.filter.set((id - 17) as f32, self.ui.motion);
            }
            19 => self.command(TEST),
            29 => self.long_example(),
            ABOUT..=SKIP => self.update_action(id),
            MEDIA_FIRST..=MEDIA_LAST => {
                if self.ui.page == 11 && !self.locked && self.status == Status::Connected {
                    if let Some(controls) = &self.media {
                        controls.press(id - MEDIA_FIRST);
                    }
                }
            }
            APP_PAGE => {
                self.ui.page = if self.ui.page == APP_PAGE {
                    12
                } else {
                    APP_PAGE
                };
                self.ui.offset = 0;
            }
            20 => self.ui.page = 13,
            21 => self.command(RETRY),
            22..=24 => self.command(THEME + id - 22),
            25 | 26 => self.scroll_devices(if id == 25 { -1 } else { 1 }),
            27 => {
                PostMessageW(self.main, WM_COMMAND, DETAILS, 0);
            }
            31.. if self.ui.page == APP_PAGE => {
                if let Some(index) = self
                    .ui
                    .targets
                    .get(id - 31)
                    .and_then(|key| self.apps.index(key))
                {
                    PostMessageW(self.main, EDIT_APP, index, ((id - 31) % 3) as isize);
                }
            }
            31.. => {
                if let Some(phone) = self.ui.targets.get(id - 31) {
                    self.restart(Request::Choose(phone.clone()));
                }
            }
            _ => {}
        }
        self.animate();
    }
    pub(super) unsafe fn dashboard(&mut self, dc: HDC, p: &Palette) {
        let mut r: RECT = zeroed();
        GetClientRect(self.main, &mut r);
        let w = (r.right as f32 / self.scale).round() as i32;
        let h = (r.bottom as f32 / self.scale).round() as i32;
        let s = 56 + (136. * self.ui.rail.value()).round() as i32;
        let mut sheet = Sheet {
            g: Canvas::new(dc, self.scale),
            text: vec![],
            buttons: vec![],
            ui: &self.ui,
            p,
        };
        sheet.chrome(self, w, h, s);
        let (targets, max) = if self.ui.page == 11 {
            sheet.devices(self, s + 24, w - 24, h)
        } else if self.ui.page == APP_PAGE {
            sheet.sources(self, s + 24, w - 24, h)
        } else if self.ui.page == ABOUT {
            sheet.about(self, s + 24, w - 24);
            (vec![], 0)
        } else {
            sheet.settings(self, s + 24, w - 24);
            (vec![], 0)
        };
        // Do not keep a keyboard selection or a pressed button on a different
        // phone if discovery or scrolling changed the row under the pointer.
        let valid = |id: usize| {
            sheet.buttons.iter().any(|(button, _)| *button == id)
                && (id < 31 || targets.get(id - 31) == self.ui.targets.get(id - 31))
        };
        let focus_ok = valid(self.ui.focus);
        let down_ok = self.ui.down == OPEN_WECHAT || self.ui.down < 31 || valid(self.ui.down);
        for &(id, [x, y, bw, bh]) in &sheet.buttons {
            if focus_ok && id == self.ui.focus {
                let focus = if matches!(id, 16 | CHECK)
                    || (id == OPEN && self.updates.release().is_some())
                {
                    p.base
                } else {
                    p.accent
                };
                sheet.fill([x + 6, y + bh - 3, bw - 12, 2], 1., focus);
            }
        }
        drop(sheet.g);
        for t in sheet.text {
            if t.icon {
                self.symbol(dc, t.bounds, &t.text, t.size, t.color);
            } else {
                self.label(
                    dc,
                    t.bounds,
                    &t.text,
                    (t.size, t.color, t.bold),
                    if t.center { DT_CENTER } else { 0 },
                );
            }
        }
        self.ui.buttons = sheet.buttons;
        if !focus_ok {
            self.ui.focus = 0;
        }
        if !down_ok {
            self.ui.down = 0;
            if GetCapture() == self.main {
                ReleaseCapture();
            }
        }
        self.ui.targets = targets;
        self.ui.max_offset = max;
        self.ui.offset = self.ui.offset.min(max);
    }
}
