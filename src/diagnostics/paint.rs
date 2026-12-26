mod chart;
mod metrics;
use super::*;
use report::{age, cpu, ms};
use window::Action::{self, *};
type Box4 = [i32; 4];
const PAGES: [&str; 6] = [
    "运行概览",
    "蓝牙连接",
    "通知处理",
    "系统资源",
    "异常记录",
    "监控设置",
];
struct Sheet<'a> {
    app: &'a App,
    dc: HDC,
    g: view::Canvas,
    buttons: Vec<(RECT, Action)>,
    ink: u32,
    muted: u32,
    accent: u32,
    good: u32,
    warn: u32,
    soft: u32,
    base: u32,
    x: i32,
    w: i32,
    h: i32,
}
impl Sheet<'_> {
    unsafe fn text(&self, [x, y, w, h]: Box4, s: &str, size: i32, c: u32, bold: bool) {
        self.app.text(
            self.dc,
            self.app.rect(x, y, w, h),
            s,
            (size, c, bold),
            DT_SINGLELINE | DT_VCENTER,
        );
    }
    unsafe fn panel(&self, r: Box4, c: u32) {
        self.g.panel(r.map(|v| v as f32), 8., c, 1.);
    }
    unsafe fn hit(&mut self, r: Box4, a: Action) {
        let [x, y, w, h] = r;
        if self.app.monitor.window.focus == Some(self.buttons.len()) {
            self.g.line(
                &[
                    ((x + 6) as f32, (y + h - 3) as f32),
                    ((x + w - 6) as f32, (y + h - 3) as f32),
                ],
                2.,
                self.accent,
            );
        }
        self.buttons.push((self.app.rect(x, y, w, h), a));
    }
    unsafe fn button(&mut self, r: Box4, s: &str, a: Action) {
        self.panel(r, self.soft);
        let [x, y, w, h] = r;
        self.app.text(
            self.dc,
            self.app.rect(x, y, w, h),
            s,
            (14, self.accent, true),
            DT_SINGLELINE | DT_VCENTER | DT_CENTER,
        );
        self.hit(r, a);
    }
    unsafe fn line(&self, y: i32, text: &str) {
        self.text([self.x, y, self.w, 27], text, 14, self.muted, false);
    }
    unsafe fn title(&self, y: i32, text: &str) {
        self.text([self.x, y, self.w, 31], text, 17, self.ink, true);
    }
    unsafe fn right(&self, [x, y, w, h]: Box4, s: &str, color: u32) {
        self.app.text(
            self.dc,
            self.app.rect(x, y, w, h),
            s,
            (14, color, true),
            DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
        );
    }
    unsafe fn render(&mut self) {
        let m = &self.app.monitor;
        let ui = &m.window;
        let page = ui.page;
        let t = now();
        let (x, w, h) = (self.x, self.w, self.h);
        let nav = x - 24;
        self.panel([0, 0, nav, h], self.soft);
        let icons = [
            "\u{e80f}", "\u{e702}", "\u{ea8f}", "\u{e9d9}", "\u{e81c}", "\u{e713}",
        ];
        for (i, name) in PAGES.iter().enumerate() {
            let y = if i < 5 { 23 + i as i32 * 48 } else { h - 71 };
            let r = [10, y, nav - 20, 42];
            if page == i {
                self.panel(r, self.base);
            }
            self.app.draw_text(
                self.dc,
                self.app.rect(22, y, 24, 42),
                icons[i],
                (17, self.accent, false),
                DT_SINGLELINE | DT_VCENTER,
                "Segoe Fluent Icons",
            );
            self.text([53, y, nav - 64, 42], name, 15, self.ink, page == i);
            self.hit(r, Page(i));
        }
        self.text([x, 15, w - 165, 42], PAGES[page], 24, self.ink, true);
        if !m.off() {
            self.button([x + w - 175, 18, 175, 36], "导出近 7 日日志报告", Export);
        }
        let elapsed = m.started.elapsed().as_secs();
        let footer = if m.failed || m.damaged {
            "诊断存储异常，设置或清理可能未保存，请检查权限".into()
        } else if m.dirty {
            "正在等待后台保存…".into()
        } else if m.off() {
            "监控已关闭".into()
        } else {
            format!(
                "仅保存在本机　{}　　已监控 {} 小时 {} 分钟　　{}",
                m.store.settings.keep.label(),
                elapsed / 3600,
                elapsed / 60 % 60,
                VERSION
            )
        };
        self.text(
            [x, h - 38, w, 30],
            &footer,
            13,
            if m.failed || m.damaged {
                self.warn
            } else {
                self.muted
            },
            false,
        );
        if m.off() && page != 5 {
            self.title(90, "运行监控已关闭");
            self.line(132, "未采集统计数据。蓝牙连接和通知功能仍可使用。");
            self.button([x, 185, 148, 38], "监控设置", Page(5));
            return;
        }
        match page {
            0..=3 => self.metrics(page),
            4 => {
                let check = &m.checks()[3];
                self.line(
                    62,
                    if check.1 >= Level::Watch {
                        &check.2
                    } else {
                        "最近事件"
                    },
                );
                let events = &m.store.events;
                let split = x + 233;
                for (i, e) in events.iter().rev().enumerate().skip(ui.offset).take(5) {
                    let y = 106 + (i - ui.offset) as i32 * 62;
                    if i == ui.selected {
                        self.panel([x, y, 211, 60], self.soft);
                    }
                    self.text(
                        [x + 11, y + 4, 193, 26],
                        e.kind.label(),
                        14,
                        if i == ui.selected {
                            self.accent
                        } else {
                            self.ink
                        },
                        true,
                    );
                    self.text(
                        [x + 11, y + 29, 196, 24],
                        &age(t, e.at),
                        13,
                        self.muted,
                        false,
                    );
                    self.hit([x, y, 211, 60], Event(i));
                }
                if ui.offset > 0 {
                    self.button([x, 428, 100, 34], "较新", Newer);
                }
                if ui.offset + 5 < events.len() {
                    self.button([x + 110, 428, 100, 34], "较早", Older);
                }
                if let Some(e) = events.iter().rev().nth(ui.selected) {
                    let width = w - 233;
                    self.text([split, 104, width, 34], e.kind.label(), 18, self.ink, true);
                    self.text(
                        [split, 140, width, 26],
                        &e.wait_ms
                            .map_or("前后记录".into(), |v| format!("蓝牙接通至就绪 {v} ms")),
                        14,
                        self.muted,
                        false,
                    );
                    let idx = events.len() - 1 - ui.selected;
                    let start = idx.saturating_sub(3);
                    for (i, p) in events.iter().enumerate().skip(start).take(5) {
                        let y = 180 + (i - start) as i32 * 38;
                        let c = if i == idx { self.accent } else { self.muted };
                        if i > start {
                            self.g.line(
                                &[
                                    (split as f32 + 8., (y - 21) as f32),
                                    (split as f32 + 8., (y + 17) as f32),
                                ],
                                1.,
                                self.muted,
                            );
                        }
                        self.g.dot(split as f32 + 8., (y + 17) as f32, 5., c, 1.);
                        self.text(
                            [split + 25, y, width - 155, 34],
                            p.kind.label(),
                            14,
                            c,
                            i == idx,
                        );
                        self.right([split + width - 130, y, 130, 34], &age(t, p.at), c);
                    }
                } else {
                    self.line(114, "暂无记录");
                }
            }
            _ => {
                let p = m.store.settings;
                let rows = [
                    ("本地监控", if p.off { "已关闭" } else { "已开启" }, Toggle),
                    ("保留时间", p.keep.label(), Retention),
                    ("严重异常提醒", if p.quiet { "关闭" } else { "开启" }, Quiet),
                    (
                        "诊断窗口外观",
                        match p.theme {
                            Theme::System => "跟随系统",
                            Theme::Light => "浅色",
                            Theme::Dark => "深色",
                        },
                        Appearance,
                    ),
                    ("清空监控记录", "清空", Clear),
                ];
                for (i, (name, value, a)) in rows.iter().enumerate() {
                    let y = 78 + 62 * i as i32;
                    self.text([x, y, w - 172, 40], name, 15, self.ink, true);
                    self.button([x + w - 162, y, 162, 40], value, *a);
                }
            }
        }
    }
}
pub(super) unsafe fn draw(app: &mut App, h: HWND, target: HDC) {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    if r.right <= 0 || r.bottom <= 0 || target.is_null() {
        return;
    }
    let dc = CreateCompatibleDC(target);
    if dc.is_null() {
        return;
    }
    let bmp = CreateCompatibleBitmap(target, r.right, r.bottom);
    if bmp.is_null() {
        DeleteDC(dc);
        return;
    }
    let old = SelectObject(dc, bmp);
    let dark = app.monitor.window.dark;
    let (base, soft, muted, ink, good, warn, accents) = if dark {
        (
            0x18202d,
            0x243145,
            0xb8c9de,
            0xf3f7fc,
            0x69dabc,
            0xffc477,
            [0x82bdff, 0x67dfca, 0xcabaff],
        )
    } else {
        (
            0xffffff,
            0xf2f6fb,
            0x50586a,
            0x141b2c,
            0x00775e,
            0x995000,
            [0x076bd9, 0x00735e, 0x6944c5],
        )
    };
    let brush = CreateSolidBrush(rgb(base));
    FillRect(dc, &r, brush);
    DeleteObject(brush);
    let x = 184;
    // Keep the whole sheet reachable on small work areas at high system DPI.
    let system_scale = app.scale;
    app.scale = system_scale
        .min(r.right as f32 / 820.)
        .min(r.bottom as f32 / 526.);
    let mut sheet = Sheet {
        app,
        dc,
        g: view::Canvas::new(dc, app.scale),
        buttons: vec![],
        ink,
        muted,
        accent: accents[app.ui.theme],
        good,
        warn,
        soft,
        base,
        x,
        w: (r.right as f32 / app.scale) as i32 - x - 25,
        h: (r.bottom as f32 / app.scale) as i32,
    };
    sheet.render();
    drop(sheet.g);
    let buttons = sheet.buttons;
    app.scale = system_scale;
    app.monitor.window.controls = buttons;
    BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}
