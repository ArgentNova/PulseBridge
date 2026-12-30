use super::*;
use crate::updates::{ABOUT, AUTO, CHECK, LATER, OPEN, SKIP};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const BORDER: u32 = 0xe3e7ee;
const SIDE: u32 = 0xf1f3f8;
const DARK: u32 = 0x17181c;
const DARK_TEXT: u32 = 0xb9bfcb;
const RAIL: i32 = 72;
const RAIL_OPEN: i32 = 200;
/// Content starts below the page title and its status line.
const TOP: i32 = 126;
const DEVICE_ROW: i32 = 84;
// Dashboard-only IDs. Tray device commands are dispatched via WM_COMMAND separately.
const MEDIA_FIRST: usize = DEVICE;
const MEDIA_LAST: usize = MEDIA_FIRST + ble::ams::BUTTON_COUNT - 1;
const NAV: [(usize, &str, &str); 7] = [
    (11, "\u{e80f}", "我的设备"),
    (12, "\u{ea8f}", "通知设置"),
    (13, "\u{e9d9}", "连接详情"),
    (ABOUT, "\u{e946}", "关于与更新"),
    (14, "\u{e702}", "蓝牙设置"),
    (1, "\u{e736}", "使用教程"),
    (15, "\u{e713}", "外观设置"),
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

fn greeting() -> &'static str {
    let mut now = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut now) };
    match now.wHour {
        5..=10 => "早上好",
        11..=12 => "中午好",
        13..=17 => "下午好",
        _ => "晚上好",
    }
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
    unsafe fn card(&self, r: Box2d, radius: f32, color: u32) {
        self.g.shadow(r.map(|a| a as f32), radius);
        self.fill(r, radius, color);
    }
    unsafe fn row(&self, r: Box2d) {
        self.card(r, 16., self.p.base);
    }
    unsafe fn button(&mut self, id: usize, r: Box2d) {
        self.button_on(id, r, 9., 0x465776);
    }
    unsafe fn button_on(&mut self, id: usize, r: Box2d, radius: f32, tint: u32) {
        self.buttons.push((id, r));
        let a = self.ui.strength(id);
        if a > 0. {
            self.g.panel(
                r.map(|i| i as f32),
                radius,
                if id == 5 { 0xf84a4a } else { tint },
                a * if id == 5 || tint == 0xffffff {
                    0.2
                } else {
                    0.085
                },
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
    unsafe fn navigation(&mut self, app: &App, h: i32, s: i32) {
        let p = self.p;
        let wide = s > 150;
        self.ui.logo.draw(&self.g, 36., 34., 32.);
        if wide {
            self.label([62, 14, s - 66, 40], "PulseBridge", 16, p.ink, true);
        }
        // Pairing keeps one command ID, so the button turns into "finish".
        let pair = [16, 74, s - 32, 40];
        let color = if app.pairing { DARK } else { p.accent };
        self.card(
            pair,
            20.,
            mix(color, p.ink, self.ui.strength(16).min(1.) * 0.14),
        );
        self.buttons.push((16, pair));
        self.icon(
            [16, 74, 40, 40],
            if app.pairing { "\u{e711}" } else { "\u{e710}" },
            16,
            p.base,
        );
        if wide {
            self.label(
                [56, 74, s - 78, 40],
                if app.pairing {
                    "结束配对"
                } else {
                    PAIR_LABEL
                },
                13,
                p.base,
                true,
            );
        }
        // Keep both groups apart on short work areas at high system DPI.
        let step = ((h - 194) / 7).clamp(1, 44);
        let side = (step - 4).max(1);
        let ys: [i32; 7] = std::array::from_fn(|i| {
            if i < 3 {
                138 + step * i as i32
            } else {
                h - 56 - step * (7 - i as i32)
            }
        });
        for ((id, icon, name), y) in NAV.into_iter().zip(ys) {
            let selected = self.ui.page == id || (id == 12 && self.ui.page == APP_PAGE);
            let r = [16, y, s - 32, side];
            if selected {
                self.card(r, 12., p.base);
            }
            self.button_on(id, r, 12., 0x465776);
            let c = if selected { p.ink } else { p.secondary };
            self.icon([16, y, 40, side], icon, 18, c);
            if id == ABOUT && app.updates.release().is_some() {
                self.g.dot(47., (y + 10) as f32, 3.6, 0xe54452, 1.);
            }
            if wide {
                self.label([60, y, s - 80, side], name, 14, c, selected);
            }
        }
        let fold = [16, h - 50, s - 32, 34];
        self.button(10, fold);
        self.centered(
            fold,
            if self.ui.rail.to == 1. { "«" } else { "»" },
            20,
            p.secondary,
            false,
        );
    }
    unsafe fn window_controls(&mut self, app: &App, w: i32) {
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
            self.icon(r, icon, size, self.p.secondary);
        }
    }
    fn status_color(&self, status: Status) -> u32 {
        match status {
            Status::Offline => 0x848b9b,
            Status::Connecting => 0xd9820b,
            _ => self.p.online,
        }
    }
    unsafe fn heading(&mut self, app: &App, x: i32, right: i32) {
        let p = self.p;
        let (title, hint) = match self.ui.page {
            11 => (greeting(), app.hint.as_str()),
            12 => ("通知设置", "管理桌面弹窗并预览效果"),
            13 => ("连接详情", "查看蓝牙状态和运行记录"),
            ABOUT => ("关于与更新", "版本信息和更新设置"),
            APP_PAGE => (
                "应用通知",
                if app.save_failed {
                    "设置保存失败，请检查本地目录权限"
                } else if app.paused {
                    "全局弹窗已关闭，开启后按下方设置显示"
                } else {
                    "收到新应用的通知后，会自动加入列表"
                },
            ),
            _ => ("外观设置", "选择主窗口和图标的强调色"),
        };
        let mut left = x;
        if self.ui.page == APP_PAGE {
            let back = [x - 4, 48, 36, 38];
            self.button(APP_PAGE, back);
            self.icon(back, "\u{e72b}", 16, p.ink);
            left += 38;
        }
        let small = self.ui.page == 11 && right - x < 330;
        self.label(
            [left, 44, if small { 98 } else { 180 }, 46],
            title,
            if small { 23 } else { 28 },
            p.ink,
            true,
        );
        let right = if (self.ui.page == 11 && right - x < 566)
            || (self.ui.page == APP_PAGE && right - x < 390)
        {
            right - 162
        } else {
            right
        };
        let color = self.status_color(app.status);
        self.g.dot((x + 5) as f32, 102., 3.5, color, 1.);
        self.label(
            [x + 17, 91, right - x - 17, 22],
            &format!("{}  ·  {hint}", app.status.label()),
            13,
            p.secondary,
            false,
        );
    }
    unsafe fn media(&mut self, controls: Option<&ble::ams::Controls>, app: &App, r: Box2d) {
        use ble::ams::Playback;
        let p = self.p;
        let [x, y, w, h] = r;
        let right = x + w;
        self.row(r);
        let compact = h < 154;
        let controls_y = if compact { y + h - 128 } else { y };
        // In a narrow card the track moves up into the heading.
        let tight = w < 350;
        let narrow = controls.is_some() && (w < 540 || compact);
        if !narrow {
            self.label([x + 20, y + 14, 180, 28], "iPhone 媒体", 16, p.ink, true);
            let tile = if compact {
                [x + 20, y + 42, 46, 46]
            } else {
                [x + 20, y + 62, 72, 72]
            };
            self.g.gradient(
                tile.map(|v| v as f32),
                18.,
                mix(p.accent, p.base, 0.42),
                p.accent,
            );
            self.icon(tile, "\u{e8d6}", 30, p.base);
        }
        let text_x = x + 110;
        let Some(controls) = controls else {
            self.label(
                [text_x, controls_y + 70, right - text_x - 20, 28],
                "暂无媒体信息",
                16,
                p.ink,
                true,
            );
            self.label(
                [text_x, controls_y + 100, right - text_x - 20, 24],
                if app.status == Status::Connected {
                    "手机暂未提供媒体控制"
                } else {
                    "通知就绪后可在这里控制播放和音量"
                },
                14,
                p.secondary,
                false,
            );
            return;
        };
        let player = &controls.player;
        let state = match player.playback {
            Some(Playback::Playing) => "正在播放",
            Some(Playback::Paused) => "已暂停",
            Some(Playback::FastForwarding) => "快进中",
            Some(Playback::Rewinding) => "快退中",
            None => "等待手机播放",
        };
        let pill = [right - 124, y + 15, 104, 28];
        self.fill(pill, 14., SIDE);
        self.centered(pill, state, 13, p.secondary, false);
        let title = if !player.title.is_empty() {
            &player.title
        } else if player.playback.is_some() {
            "iPhone 媒体"
        } else {
            "等待手机播放"
        };
        let (text_x, text_y, width) = if tight {
            (x + 12, y, w - 140)
        } else if compact {
            (x + 20, y, w - 160)
        } else if narrow {
            (x + 20, y + 14, w - 160)
        } else {
            (text_x, y + 70, right - text_x - 338)
        };
        self.label([text_x, text_y, width, 28], title, 17, p.ink, true);
        self.label(
            if compact {
                [text_x, text_y + 23, width, 16]
            } else {
                [text_x, text_y + 30, width, 24]
            },
            if player.artist.is_empty() {
                "iPhone"
            } else {
                &player.artist
            },
            14,
            p.secondary,
            false,
        );
        let center = if player.playback == Some(Playback::Playing) {
            "\u{e769}"
        } else {
            "\u{e768}"
        };
        let y = controls_y;
        let volume = player
            .volume
            .map_or_else(|| "—".into(), |v| format!("{v}%"));
        if tight {
            self.centered([right - 112, r[1] + 42, 80, 18], &volume, 12, p.ink, false);
        } else {
            let separator = (right - 172) as f32;
            self.g.line(
                &[(separator, (y + 82) as f32), (separator, (y + 114) as f32)],
                1.,
                BORDER,
            );
            self.icon([right - 118, y + 78, 19, 40], "\u{e767}", 15, p.secondary);
            self.centered([right - 99, y + 78, 43, 40], &volume, 14, p.ink, false);
        }
        if let Some(v) = player.volume.filter(|_| !tight) {
            let (a, b) = ((right - 114) as f32, (right - 60) as f32);
            let line = (y + 122) as f32;
            self.g.line(&[(a, line), (b, line)], 3., BORDER);
            if v > 0 {
                let end = a + (b - a) * f32::from(v.min(100)) / 100.;
                self.g.line(&[(a, line), (end, line)], 3., p.accent);
            }
        }
        for (i, (button, (offset, size, glyph))) in player
            .buttons()
            .into_iter()
            .zip([
                (326, 40, "\u{e892}"),
                (278, 48, center),
                (222, 40, "\u{e893}"),
                (160, 40, "\u{e738}"),
                (56, 40, "\u{e710}"),
            ])
            .enumerate()
        {
            let r = if tight {
                let slot = (w - 16) / 5;
                let side = slot.min(32);
                [
                    x + 8 + i as i32 * slot + (slot - side) / 2,
                    y + 98 - side / 2,
                    side,
                    side,
                ]
            } else {
                [right - offset, y + 98 - size / 2, size, size]
            };
            let enabled = button.is_some();
            if i == 1 && enabled {
                self.card(r, 24., DARK);
            }
            if enabled {
                let tint = if i == 1 { 0xffffff } else { 0x465776 };
                self.button_on(MEDIA_FIRST + i, r, size as f32 / 2., tint);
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
    /// A read-only digest of the rules. Editing stays on the full page.
    unsafe fn rules(&mut self, app: &App, r: Box2d) {
        let p = self.p;
        let [x, y, w, h] = r;
        let right = x + w;
        self.row(r);
        let header = y + h.min(54) / 2;
        self.label([x + 20, header - 15, 180, 30], "应用通知", 16, p.ink, true);
        let manage = [right - 84, header - 16, 68, 32];
        self.button(APP_PAGE, manage);
        self.centered(manage, "管理", 14, p.accent, false);
        if h < 64 && w < 370 {
            let count = app.apps.0.len();
            self.label(
                [x + 94, header - 15, w - 180, 30],
                &format!("{count} 条"),
                13,
                p.secondary,
                false,
            );
            return;
        }
        if app.apps.0.is_empty() {
            let bounds = if h < 64 {
                [x + 108, header - 15, w - 200, 30]
            } else {
                [x + 20, y + 43, w - 40, 20]
            };
            self.label(bounds, "暂无应用规则", 13, p.secondary, false);
            return;
        }
        let count = (h - 66 - 8) / 42; // Keep the final row clear of the rounded bottom edge.
        if count < 1 || w < 402 {
            let blocked = app.apps.0.iter().filter(|rule| rule.blocked).count();
            let inline = h < 64;
            self.label(
                if inline {
                    [x + 108, header - 15, w - 200, 30]
                } else {
                    [x + 20, y + 43, w - 40, 20]
                },
                &format!("允许 {} 个 · 屏蔽 {blocked} 个", app.apps.0.len() - blocked),
                13,
                p.secondary,
                false,
            );
            return;
        }
        let columns = [x + 64, right - 230, right - 84];
        for (left, s) in columns.into_iter().zip(["应用", "弹窗内容", "状态"]) {
            self.label([left, y + 44, 80, 20], s, 12, p.secondary, false);
        }
        for (i, rule) in app.apps.0.iter().rev().take(count as usize).enumerate() {
            let y = y + 66 + 42 * i as i32;
            if let Some(ch) =
                self.g
                    .source_icon(app, &rule.id, (x + 34) as f32, (y + 21) as f32, 28.)
            {
                self.centered([x + 20, y + 7, 28, 28], &ch.to_string(), 16, p.base, true);
            }
            let name = apps::name(&rule.id);
            self.label(
                [columns[0], y, columns[1] - columns[0] - 12, 42],
                name,
                14,
                p.ink,
                true,
            );
            self.label(
                [columns[1], y, 120, 42],
                apps::MODES[rule.mode],
                13,
                p.secondary,
                false,
            );
            let (state, color) = if rule.blocked {
                ("屏蔽", 0x848b9b)
            } else {
                ("允许", p.online)
            };
            self.g
                .dot((columns[2] + 4) as f32, (y + 21) as f32, 3.3, color, 1.);
            self.label([columns[2] + 14, y, 50, 42], state, 13, p.ink, false);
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
        // Keep the switch when the default window's navigation is expanded.
        // Text-only filters leave room for the greeting and device pager.
        let width = right - x;
        let shortcut = width >= 620;
        let small = width < 330 || (shortcut && width < 706);
        let segment = if small { 72 } else { 105 };
        let filter_width = 2 * segment + 6;
        let pill = right - filter_width - if shortcut { 140 } else { 0 };
        self.fill([pill, 50, filter_width, 38], 12., 0xe9ecf2);
        let selection = pill + 3 + (segment as f32 * self.ui.filter.value()).round() as i32;
        self.card([selection, 53, segment, 32], 10., p.base);
        for (id, label, icon, u) in [
            (17, "全部设备", "\u{e8bc}", pill + 3),
            (18, "已连接", "\u{e702}", pill + 3 + segment),
        ] {
            let selected = (id == 18) == self.ui.connected_only;
            let c = if selected { p.ink } else { p.secondary };
            self.button(id, [u, 53, segment, 32]);
            if small {
                self.centered([u, 53, segment, 32], label, 14, c, selected);
                continue;
            }
            self.icon([u + 8, 53, 25, 32], icon, 15, c);
            self.label([u + 37, 53, 64, 32], label, 14, c, selected);
        }
        if shortcut {
            let popup = [right - 124, 50, 124, 38];
            self.card(popup, 12., p.base);
            self.button_on(2, popup, 12., 0x465776);
            self.label([right - 112, 50, 64, 38], "通知弹窗", 14, p.ink, false);
            self.toggle(right - 44, 69);
        }
        let mut targets = vec![];
        let mut max = 0;
        let very_short = h < 400;
        let device_height = if very_short { 68 } else { DEVICE_ROW };
        if list.is_empty() {
            self.row([x, TOP, right - x, device_height]);
            self.icon([x + 18, TOP + 10, 48, 48], "\u{e8ea}", 30, 0x98a4b6);
            let title = if app.pairing && app.status == Status::Connecting {
                "等待配对确认"
            } else if self.ui.connected_only {
                "当前没有已连接的设备"
            } else if app.status == Status::Connecting {
                "正在寻找设备"
            } else {
                "还没有连接设备"
            };
            let width = right - x - 100;
            self.label([x + 80, TOP + 15, width, 28], title, 16, p.ink, true);
            let hint = if self.ui.connected_only && !app.pairing {
                "切换到「全部设备」查看已配对的手机"
            } else {
                &app.hint
            };
            self.label([x + 80, TOP + 44, width, 24], hint, 14, p.secondary, false);
        } else {
            let fit = ((right - x + 14) / 236).max(1) as usize;
            let cap = fit.min(list.len());
            max = list.len() - cap;
            let offset = self.ui.offset.min(max);
            let width = (right - x - 14 * (cap as i32 - 1)) / cap as i32;
            for (n, (id, name)) in list.iter().skip(offset).take(cap).enumerate() {
                let x = x + (width + 14) * n as i32;
                let end = x + width;
                let current = app.active_id.eq_ignore_ascii_case(id);
                let active = current && online;
                self.card(
                    [x, TOP, width, device_height],
                    16.,
                    if active {
                        mix(p.base, p.accent, 0.11)
                    } else {
                        p.base
                    },
                );
                let tile = [x + 14, TOP + 21, 42, 42];
                self.fill(tile, 21., if active { p.accent } else { SIDE });
                let ink = if active { p.base } else { p.secondary };
                self.icon(tile, "\u{e8ea}", 21, ink);
                let text = end - x - 68 - if active { 78 } else { 64 };
                self.label(
                    [x + 68, TOP + 17, text, 26],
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
                self.label(
                    [x + 68, TOP + 43, text, 24],
                    sub,
                    13,
                    if active {
                        mix(p.ink, p.accent, 0.48)
                    } else {
                        p.secondary
                    },
                    false,
                );
                if active {
                    for (button, u, icon) in
                        [(21, end - 76, "\u{e895}"), (20, end - 42, "\u{e946}")]
                    {
                        let r = [u, TOP + 25, 32, 34];
                        self.button_on(button, r, 9., p.accent);
                        self.icon(r, icon, 16, p.accent);
                    }
                } else {
                    let r = [end - 62, TOP + 25, 50, 34];
                    self.button(31 + n, r);
                    self.centered(r, "连接", 14, p.accent, false);
                }
                targets.push((*id).to_string());
            }
            let compact = right - x < 566;
            self.pager(
                if compact { right } else { pill - 12 },
                if compact { 89 } else { 52 },
                offset,
                cap,
                list.len(),
                ["\u{e76b}", "\u{e76c}"],
            );
        }
        let compact = h < 540;
        let gap = if compact { 8 } else { 18 };
        let top = TOP + device_height + gap;
        let controls = app
            .media
            .as_ref()
            .filter(|_| app.status == Status::Connected && !app.locked);
        let media_height = if very_short {
            92
        } else if compact {
            102
        } else {
            154
        };
        self.media(controls, app, [x, top, right - x, media_height]);
        let top = top + media_height + gap;
        let bottom = if compact { 12 } else { 24 };
        self.rules(app, [x, top, right - x, (h - bottom - top).max(44)]);
        (targets, max)
    }
    unsafe fn pager(
        &mut self,
        right: i32,
        y: i32,
        offset: usize,
        cap: usize,
        total: usize,
        icons: [&str; 2],
    ) {
        let max = total.saturating_sub(cap);
        let p = self.p;
        if max > 0 {
            self.centered(
                [right - 158, y, 88, 34],
                &format!("{}–{} / {}", offset + 1, offset + cap, total),
                13,
                p.secondary,
                false,
            );
            for (id, u, icon, enabled) in [
                (25, right - 68, icons[0], offset > 0),
                (26, right - 34, icons[1], offset < max),
            ] {
                let r = [u, y, 34, 34];
                if enabled {
                    self.button(id, r);
                }
                self.icon(r, icon, 14, if enabled { p.ink } else { 0xb9c0cc });
            }
        }
    }
    unsafe fn sources(&mut self, app: &App, x: i32, right: i32, h: i32) -> (Vec<String>, usize) {
        let p = self.p;
        if app.apps.0.is_empty() {
            self.row([x, TOP, right - x, 72]);
            self.label(
                [x + 20, TOP + 8, right - x - 40, 26],
                "暂无应用规则",
                15,
                p.ink,
                true,
            );
            self.label(
                [x + 20, TOP + 35, right - x - 40, 24],
                "收到新应用的通知后，会自动加入列表",
                13,
                p.secondary,
                false,
            );
            return (vec![], 0);
        }
        let width = right - x;
        let compact = width < 450;
        let height = if compact { 100 } else { 62 };
        let step = height + 10;
        let cap = ((h - TOP - 14) / step).clamp(1, 21) as usize;
        let max = app.apps.0.len().saturating_sub(cap);
        let offset = self.ui.offset.min(max);
        let mut targets = vec![];
        for (i, r) in app.apps.0.iter().rev().skip(offset).take(cap).enumerate() {
            let y = TOP + i as i32 * step;
            let key = 31 + i * 3;
            self.row([x, y, width, height]);
            if let Some(ch) = self
                .g
                .source_icon(app, &r.id, (x + 32) as f32, (y + 30) as f32, 32.)
            {
                self.centered([x + 16, y + 14, 32, 32], &ch.to_string(), 19, p.base, true);
            }
            let name = apps::name(&r.id);
            let text_width = width - if compact { 74 } else { 359 };
            self.label([x + 62, y + 6, text_width, 25], name, 15, p.ink, true);
            self.label(
                [x + 62, y + 30, text_width, 23],
                if name == r.id { "来自 iPhone" } else { &r.id },
                12,
                p.secondary,
                false,
            );
            let column = (width - 16) / 3;
            let (icon, mode, allowed) = if compact {
                (
                    [x + 8, y + 57, column, 38],
                    [x + 8 + column, y + 57, column, 38],
                    [x + 8 + 2 * column, y + 57, column, 38],
                )
            } else {
                (
                    [right - 291, y + 11, 78, 39],
                    [right - 210, y + 11, 102, 39],
                    [right - 104, y + 11, 95, 39],
                )
            };
            self.button(key + 2, icon);
            self.centered(
                icon,
                if r.icon.is_some() {
                    "自定图标"
                } else {
                    "更换图标"
                },
                13,
                p.accent,
                false,
            );
            self.button(key + 1, mode);
            self.centered(
                [mode[0], mode[1], mode[2] - 22, mode[3]],
                apps::MODES[r.mode],
                13,
                p.ink,
                false,
            );
            self.icon(
                [mode[0] + mode[2] - 25, mode[1], 22, mode[3]],
                "\u{e70d}",
                11,
                p.secondary,
            );
            self.button(key, allowed);
            self.label(
                [allowed[0] + 5, allowed[1], allowed[2] - 45, allowed[3]],
                if r.blocked { "屏蔽" } else { "允许" },
                13,
                p.secondary,
                false,
            );
            self.switch_at(
                allowed[0] + allowed[2] - 49,
                allowed[1] + allowed[3] / 2,
                if r.blocked { 0. } else { 1. },
            );
            targets.extend([r.id.clone(), r.id.clone(), r.id.clone()]);
        }
        self.pager(
            right,
            if width < 390 { 89 } else { 52 },
            offset,
            cap,
            app.apps.0.len(),
            ["\u{e74a}", "\u{e74b}"],
        );
        (targets, max)
    }
    unsafe fn about(&mut self, app: &App, x: i32, right: i32, h: i32) {
        let p = self.p;
        let u = &app.updates;
        let width = right - x;
        let compact = h < 530;
        let short = h < 325;
        let top = if short { 116 } else { TOP };
        let version_height = if short {
            43
        } else if compact {
            54
        } else {
            84
        };
        let version_y = top + if compact { 0 } else { 12 };
        self.row([x, top, width, version_height]);
        self.ui.logo.draw(
            &self.g,
            (x + 43) as f32,
            (top + version_height / 2) as f32,
            if short { 32. } else { 44. },
        );
        self.label(
            [x + 82, version_y + 1, width - 222, 30],
            &format!("PulseBridge   v{}", updates::CURRENT),
            18,
            p.ink,
            true,
        );
        self.label(
            [
                x + 82,
                version_y
                    + if short {
                        21
                    } else if compact {
                        28
                    } else {
                        32
                    },
                width - 222,
                if short { 20 } else { 24 },
            ],
            u.status,
            13,
            p.secondary,
            false,
        );
        let check = [right - 128, top + (version_height - 36) / 2, 108, 36];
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
        let auto_y = top + version_height + if compact { 6 } else { 12 };
        let auto_height = if short {
            32
        } else if compact {
            50
        } else {
            72
        };
        let inset = if compact { 0 } else { 10 };
        self.row([x, auto_y, width, auto_height]);
        self.icon([x + 21, auto_y, 44, auto_height], "\u{e895}", 21, p.accent);
        self.label(
            [
                x + 82,
                auto_y + if short { 3 } else { inset },
                width - 176,
                25,
            ],
            "自动检查更新",
            15,
            p.ink,
            true,
        );
        if !short {
            self.label(
                [x + 82, auto_y + inset + 26, width - 176, 24],
                if u.auto() {
                    "启动时和每 24 小时检查 GitHub 正式版"
                } else {
                    "仅在手动检查时访问 GitHub"
                },
                13,
                p.secondary,
                false,
            );
        }
        self.button(AUTO, [x, auto_y, width, auto_height]);
        self.switch_at(
            right - 56,
            auto_y + auto_height / 2,
            if u.auto() { 1. } else { 0. },
        );
        let y = auto_y + auto_height + if compact { 6 } else { 12 };
        let mut footer = y + 84;
        if let Some(r) = u.release() {
            let note_count = if compact {
                ((h - y - 104) / 25).clamp(0, 3) as usize
            } else {
                3
            };
            let action_y = if compact {
                y + if short { 26 } else { 36 } + 25 * note_count as i32
            } else {
                y + 132
            };
            footer = action_y + if compact { 36 } else { 61 };
            self.row([x, y, width, action_y - y + if compact { 38 } else { 52 }]);
            let title_y = y + if compact { 3 } else { 12 };
            self.label(
                [x + 22, title_y, width - 170, 28],
                &format!("新版 {} 已发布", r.version),
                16,
                p.accent,
                true,
            );
            self.label(
                [right - 144, title_y, 130, 28],
                &format!("Windows · {} KB", r.kib),
                13,
                p.secondary,
                false,
            );
            let notes_y = y + if compact { 34 } else { 44 };
            if r.notes.is_empty() && note_count > 0 {
                self.label(
                    [x + 22, notes_y, width - 44, 24],
                    "在 GitHub 上查看完整更新日志和下载文件。",
                    14,
                    p.ink,
                    false,
                );
            }
            for (i, line) in r.notes.iter().take(note_count).enumerate() {
                self.label(
                    [x + 22, notes_y + 25 * i as i32, width - 44, 25],
                    &format!("•  {line}"),
                    14,
                    p.ink,
                    false,
                );
            }
            let tight = width < 362;
            let action_width = if tight { (width - 24) / 3 } else { 100 };
            if !u.checking() {
                for (id, label, pos) in [
                    (SKIP, "跳过此版本", x + 12),
                    (
                        LATER,
                        "稍后提醒",
                        if tight {
                            x + 12 + action_width
                        } else {
                            right - 246
                        },
                    ),
                ] {
                    self.button(id, [pos, action_y, action_width, 36]);
                    self.centered(
                        [pos, action_y, action_width, 36],
                        label,
                        14,
                        p.secondary,
                        false,
                    );
                }
            }
            let open = if tight {
                [x + 12 + 2 * action_width, action_y, action_width, 36]
            } else {
                [right - 142, action_y, 122, 36]
            };
            self.button(OPEN, open);
            self.fill(
                open,
                7.,
                mix(p.accent, p.ink, self.ui.strength(OPEN) * 0.14),
            );
            self.centered(open, "前往下载  ↗", 14, p.base, true);
        } else {
            let height = if short { 48 } else { 72 };
            self.row([x, y, width, height]);
            self.icon([x + 21, y, 44, height], "\u{e8a5}", 21, p.accent);
            self.label(
                [x + 82, y + 10, width - 220, 25],
                "版本记录",
                15,
                p.ink,
                true,
            );
            if !short {
                self.label(
                    [x + 82, y + 36, width - 220, 24],
                    "查看发布说明，手动下载 Windows 便携版",
                    13,
                    p.secondary,
                    false,
                );
            }
            self.button(OPEN, [x, y, width, height]);
            self.centered(
                [right - 114, y, 102, height],
                "GitHub  ↗",
                14,
                p.accent,
                false,
            );
        }
        self.label(
            [x + 2, footer, width - 4, 27],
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
    unsafe fn settings(&mut self, app: &App, x: i32, right: i32, h: i32) {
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
        let compact = h < TOP + rows.len() as i32 * 90;
        let gap = if compact { 6 } else { 14 };
        let height =
            ((h - TOP - 8 - gap * (rows.len() as i32 - 1)) / rows.len() as i32).clamp(32, 76);
        for (index, (icon, title, hint, id, action)) in rows.iter().enumerate() {
            let y = TOP + index as i32 * (height + gap);
            let r = [x, y, right - x, height];
            let theme = ui.page == 15;
            let chosen = theme && index == ui.theme;
            self.card(r, 16., if chosen { DARK } else { p.base });
            if *id != 0 {
                let tint = if chosen { 0xffffff } else { 0x465776 };
                self.button_on(*id, r, 16., tint);
            }
            if theme {
                self.g.dot(
                    (x + 36) as f32,
                    (y + height / 2) as f32,
                    12.,
                    PALETTES[index].accent,
                    1.,
                );
                if chosen {
                    self.icon([right - 60, y, 42, height], "\u{e73e}", 18, p.base);
                }
            } else {
                self.icon([x + 14, y, 44, height], icon, 21, p.accent);
            }
            self.label(
                [x + 67, y + ((height - 52) / 2).max(0), right - x - 193, 25],
                title,
                15,
                if chosen { p.base } else { p.ink },
                true,
            );
            if height >= 49 {
                self.label(
                    [
                        x + 67,
                        y + ((height - 52) / 2).max(0) + 27,
                        right - x - 193,
                        22,
                    ],
                    hint,
                    14,
                    if chosen { DARK_TEXT } else { p.secondary },
                    false,
                );
            }
            if *id == 2 {
                self.toggle(right - 58, y + height / 2);
            } else {
                self.centered(
                    [right - 110, y, 98, height],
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
    #[cfg(test)]
    pub(crate) fn assert_dashboard_bounds(&self, width: i32, height: i32) {
        let px = |n: i32| (n as f32 * self.dashboard_scale).round() as i32;
        for &(id, [x, y, w, h]) in &self.buttons {
            assert!(
                x >= 0 && y >= 0 && w > 0 && h > 0 && px(x + w) <= width && px(y + h) <= height,
                "button {id}: {x},{y} {w}x{h} outside {width}x{height}"
            );
            assert_eq!(
                self.hit((x + w / 2, y + h / 2)),
                id,
                "overlapping button {id}"
            );
        }
    }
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
        let s = RAIL + ((RAIL_OPEN - RAIL) as f32 * self.ui.rail.value()).round() as i32;
        let mut sheet = Sheet {
            g: Canvas::new(dc, self.scale),
            text: vec![],
            buttons: vec![],
            ui: &self.ui,
            p,
        };
        sheet.g.gradient(
            [-2., -2., w as f32 + 4., h as f32 + 4.],
            1.,
            0xf9fafc,
            0xeef1f8,
        );
        let x = s + 28;
        let right = w - 28;
        sheet.navigation(self, h, s);
        sheet.heading(self, x, right);
        let (targets, max) = match self.ui.page {
            11 => sheet.devices(self, x, right, h),
            APP_PAGE => sheet.sources(self, x, right, h),
            ABOUT => {
                sheet.about(self, x, right, h);
                (vec![], 0)
            }
            _ => {
                sheet.settings(self, x, right, h);
                (vec![], 0)
            }
        };
        sheet.window_controls(self, w);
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
                let page = self.ui.page;
                let on_color = id == 16
                    || id == MEDIA_FIRST + 1
                    || (page == ABOUT
                        && (id == CHECK || (id == OPEN && self.updates.release().is_some())))
                    || (page == 15 && id == 22 + self.ui.theme);
                let focus = if on_color { p.base } else { p.accent };
                sheet.fill([x + 12, y + bh - 5, bw - 24, 2], 1., focus);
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
