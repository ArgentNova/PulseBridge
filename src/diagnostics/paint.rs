use super::*;
use report::{age, cpu, ms, Format};
use window::Action::{self, *};
type Box4 = [i32; 4];
const PAGES: [&str; 7] = [
    "运行概览",
    "蓝牙连接",
    "通知处理",
    "系统资源",
    "异常记录",
    "诊断报告",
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
    max_scroll: usize,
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
    unsafe fn metrics(&self, y: i32, items: [(&str, String); 3]) {
        for (i, (name, value)) in items.iter().enumerate() {
            let bw = self.w / 3;
            let x = self.x + i as i32 * bw;
            self.text([x, y, bw - 6, 24], name, 14, self.muted, false);
            self.text([x, y + 23, bw - 6, 36], value, 22, self.ink, true);
        }
    }
    unsafe fn render(&mut self) {
        let m = &self.app.monitor;
        let ui = &m.window;
        let page = ui.page;
        let s = &m.stats;
        let t = now();
        let (x, w, h) = (self.x, self.w, self.h);
        let nav = x - 24;
        self.panel([0, 0, nav, h], self.soft);
        let icons = [
            "\u{e80f}", "\u{e702}", "\u{ea8f}", "\u{e9d9}", "\u{e81c}", "\u{e8a5}", "\u{e713}",
        ];
        for (i, name) in PAGES.iter().enumerate() {
            let y = if i < 5 {
                23 + i as i32 * 48
            } else {
                h - 119 + (i as i32 - 5) * 48
            };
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
        if page < 5 && !m.off() {
            self.button([x + w - 150, 18, 150, 36], "预览诊断报告", Page(5));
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
        if m.off() && page != 6 {
            self.title(90, "运行监控已关闭");
            self.line(132, "未采集统计数据。蓝牙连接和通知功能仍可使用。");
            self.button([x, 185, 148, 38], "监控设置", Page(6));
            self.button([x + w - 165, 71, 165, 36], "本机技术信息", Technical);
            return;
        }
        let connected = matches!(self.app.status, Status::Connected | Status::Linked);
        let ready = self.app.status == Status::Connected && !s.stopped;
        let notice = if s.stopped {
            "连接线程已停止"
        } else if ready {
            "通知已就绪"
        } else if connected {
            "正在等待通知服务"
        } else {
            "通知尚未就绪"
        };
        let n = s.count();
        let avg = |v: f64| ms((n != 0).then(|| v / n as f64));
        let checks = m.checks();
        match page {
            0 => {
                self.panel([x, 69, w, 102], self.soft);
                self.text([x + 18, 79, w - 36, 34], notice, 19, self.ink, true);
                let items = [
                    (connected, "蓝牙已连接", "蓝牙未接通"),
                    (ready, "通知服务已订阅", "等待订阅"),
                    (n > 0, "本次已收到通知", "本次暂无通知"),
                ];
                for (i, (ok, yes, no)) in items.iter().enumerate() {
                    let bx = x + 21 + i as i32 * w / 3;
                    let c = if *ok { self.good } else { self.muted };
                    self.g.dot(bx as f32, 138., 4., c, 1.);
                    self.text(
                        [bx + 12, 122, w / 3 - 36, 32],
                        if *ok { yes } else { no },
                        14,
                        c,
                        true,
                    );
                }
                self.metrics(
                    187,
                    [
                        ("本次接收", format!("{n} 条")),
                        ("最近一次解析耗时", ms(s.recent.back().copied())),
                        ("触发桌面弹窗", format!("{} 次", s.outcomes[0])),
                    ],
                );
                self.title(254, "本次运行评估");
                let row = ((h - 332) / 4).clamp(37, 61);
                for (i, Check(name, level, desc, _)) in checks.iter().enumerate() {
                    let y = 291 + row * i as i32;
                    self.panel([x, y, w, row - 4], self.soft);
                    self.text([x + 15, y, 99, row - 4], name, 14, self.ink, true);
                    self.text([x + 119, y, w - 225, row - 4], desc, 14, self.muted, false);
                    self.text(
                        [x + w - 90, y, 87, row - 4],
                        level.label(),
                        14,
                        match level {
                            Level::Unknown => self.muted,
                            Level::Normal => self.good,
                            _ => self.warn,
                        },
                        true,
                    );
                    self.hit([x, y, w, row - 4], Page(i + 1));
                }
            }
            1 => {
                self.title(73, notice);
                if self.app.hint != notice {
                    self.line(110, &self.app.hint);
                } else {
                    self.line(110, "通知事件与通知数据通道均已订阅");
                }
                self.button([x + w - 165, 71, 165, 36], "本机技术信息", Technical);
                self.metrics(
                    155,
                    [
                        ("通知就绪", s.ready.to_string()),
                        ("连接中断", s.lost.to_string()),
                        ("连接重试", s.retries.to_string()),
                    ],
                );
                self.line(
                    234,
                    &format!(
                        "监控开始至首次就绪 {}　　最近蓝牙接通至就绪 {}",
                        ms(s.startup.map(|v| v as f64)),
                        ms(s.last_wait.map(|v| v as f64))
                    ),
                );
                self.line(
                    271,
                    &format!(
                        "手动重连后就绪 {}　　唤醒后就绪 {}　　恢复（干预未知）{}",
                        s.manual, s.wakes, s.restored
                    ),
                );
                self.line(
                    308,
                    &format!("会话重建 {} 次　　{}", s.rebuilt, checks[0].2),
                );
                self.line(345, checks[0].3);
                self.line(
                    382,
                    "无法确认系统外操作。手机离开期间的重试不等于多次断连。",
                );
                self.button([x, 430, 164, 39], "查看事件时间线", Page(4));
            }
            2 => {
                self.metrics(
                    72,
                    [
                        ("本次接收", n.to_string()),
                        ("平均解析", avg(s.sum)),
                        ("最近样本 P95", ms(s.p95())),
                    ],
                );
                self.line(
                    138,
                    &format!(
                        "最近 {} 条计算 P95　　最长 {}　　平均排队 {}　　首段 {}",
                        s.recent.len(),
                        ms((n > 0).then_some(s.max)),
                        avg(s.queue),
                        avg(s.first)
                    ),
                );
                self.line(
                    166,
                    &format!(
                        "触发 {}　静默 {}　规则 {}　锁屏 {}　暂停 {}　系统限制 {}　工作区错误 {}",
                        s.outcomes[0],
                        s.outcomes[1],
                        s.outcomes[2],
                        s.outcomes[3],
                        s.outcomes[4],
                        s.outcomes[5],
                        s.outcomes[6]
                    ),
                );
                self.chart(199, "分段平均解析耗时（ms）", |b| {
                    (b.count > 0).then(|| b.sum_ms / b.count as f64)
                });
                self.line(h - 123, &checks[1].2);
                self.line(h - 96, checks[1].3);
                self.line(
                    h - 69,
                    "从 Windows 收到 ANCS 事件计至预览生成，不含屏幕显示时间。",
                );
            }
            3 => {
                let u = s.trend.back();
                self.metrics(
                    72,
                    [
                        ("进程 CPU", cpu(u.and_then(|v| v.cpu))),
                        (
                            "私有内存",
                            u.map_or("—".into(), |v| format!("{:.1} MiB", v.private_mb)),
                        ),
                        ("句柄", u.map_or("—".into(), |v| v.handles.to_string())),
                    ],
                );
                if let Some(v) = u {
                    self.line(
                        138,
                        &format!(
                            "工作集 {:.1} MiB　　线程 {}　　GDI {}　　USER {}",
                            v.working_mb,
                            v.threads.map_or("—".into(), |x| x.to_string()),
                            v.gdi,
                            v.user
                        ),
                    );
                    self.line(
                        166,
                        &format!(
                            "进程累计 I/O　读取 {:.2} MiB　　写入 {:.2} MiB",
                            v.read_bytes as f64 / 1048576.,
                            v.write_bytes as f64 / 1048576.
                        ),
                    );
                } else {
                    self.line(138, "正在等待进程采样；CPU 需要两次连续采样。");
                }
                let metric = ui.metric;
                self.chart(
                    199,
                    [
                        "私有内存（MiB）",
                        "CPU（%）",
                        "句柄数",
                        "工作集（MiB）",
                        "线程数",
                    ][metric],
                    |b| {
                        let v = b.usage?;
                        match metric {
                            0 => Some(v.private_mb),
                            1 => v.cpu,
                            2 => Some(v.handles as f64),
                            3 => Some(v.working_mb),
                            _ => v.threads.map(f64::from),
                        }
                    },
                );
                self.button([x, h - 112, 134, 36], "切换指标", Metric);
                self.text(
                    [x + 151, h - 112, w - 151, 36],
                    &checks[2].2,
                    14,
                    self.muted,
                    false,
                );
                self.line(h - 70, checks[2].3);
            }
            4 => {
                self.line(62, &format!("{}　　{}", checks[3].2, checks[3].3));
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
                        &e.wait_ms.map_or("前后记录（距现在 时:分:秒）".into(), |v| {
                            format!("蓝牙接通至就绪 {v} ms")
                        }),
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
                            [split + 25, y, width - 25, 34],
                            &format!("{}　{}", age(t, p.at), p.kind.label()),
                            14,
                            c,
                            i == idx,
                        );
                    }
                    self.app.text(
                        self.dc,
                        self.app.rect(split, 391, width, 78),
                        e.kind.advice(),
                        (14, self.ink, false),
                        DT_WORDBREAK,
                    );
                } else {
                    self.line(114, "暂无记录");
                }
            }
            5 => self.reports(),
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
                self.line(
                    399,
                    "每分钟采样，历史最多保留 7 天。仅本次运行时统计只留在内存里。",
                );
                self.line(
                    432,
                    "关闭监控将清空记录，不影响通知。诊断数据不会自动上传。",
                );
            }
        }
    }
    unsafe fn reports(&mut self) {
        let ui = &self.app.monitor.window;
        let (x, w, h) = (self.x, self.w, self.h);
        if let Some((fmt, text)) = &ui.preview {
            self.button([x + w - 157, 18, 157, 36], fmt.label(), Send);
            let cap = ((h - 172) / 21).max(1) as usize;
            let lines = wrap(text, (w / 15).max(10) as usize);
            self.max_scroll = lines.len().saturating_sub(cap);
            let start = ui.scroll.min(self.max_scroll);
            for (i, line) in lines.iter().skip(start).take(cap).enumerate() {
                self.text([x, 72 + i as i32 * 21, w, 21], line, 14, self.ink, false);
            }
            self.button([x, h - 85, 100, 36], "返回", Back);
            self.button([x + 115, h - 85, 90, 36], "向上", Up);
            self.button([x + 218, h - 85, 90, 36], "向下", Down);
            self.text(
                [x + 330, h - 85, w - 330, 36],
                &format!(
                    "预览 {}–{} / {} 行",
                    start + 1,
                    (start + cap).min(lines.len()),
                    lines.len()
                ),
                14,
                self.muted,
                false,
            );
            return;
        }
        self.title(73, "选择要附加的内容");
        let o = ui.options;
        for (i, (a, b, name)) in [
            (Timeline, o.timeline, "详细事件时间线"),
            (System, o.system, "Windows 版本与架构"),
            (Adapter, o.adapter, "适配器与驱动版本"),
            (Displays, o.displays, "屏幕数量与 DPI"),
        ]
        .iter()
        .enumerate()
        {
            let bw = (w - 14) / 2;
            self.button(
                [
                    x + (i % 2) as i32 * (bw + 14),
                    119 + (i / 2) as i32 * 52,
                    bw,
                    41,
                ],
                &format!("{}　{name}", if *b { "已选" } else { "不含" }),
                *a,
            );
        }
        self.title(240, "先预览，再复制或保存");
        self.line(
            277,
            "仅含脱敏统计。诊断包为单个 JSON，另含保留期内各时段的指标。",
        );
        self.line(
            305,
            "分享前请检查内容。复制后，系统剪贴板历史或同步功能可能保留副本。",
        );
        for (i, f) in [
            Format::Summary,
            Format::Ai,
            Format::Markdown,
            Format::Json,
            Format::Bundle,
        ]
        .into_iter()
        .enumerate()
        {
            let bw = (w - 24) / 3;
            self.button(
                [
                    x + (i % 3) as i32 * (bw + 12),
                    355 + (i / 3) as i32 * 55,
                    bw,
                    43,
                ],
                f.label(),
                Preview(f),
            );
        }
    }
    unsafe fn chart(&mut self, y: i32, title: &str, value: impl Fn(&Bucket) -> Option<f64>) {
        let m = &self.app.monitor;
        let range = m.window.range;
        let t = now();
        let (x, w) = (self.x, self.w);
        let duration = [m.started.elapsed().as_secs().max(1), DAY, 7 * DAY][range]
            .min(m.store.settings.keep.seconds());
        self.title(y, title);
        self.button(
            [x + w - 142, y, 142, 33],
            ["本次监控", "最近 24 小时", "最近 7 天"][range],
            Range,
        );
        let series: Vec<_> = m
            .store
            .series
            .iter()
            .filter(|b| (range != 0 || b.current) && t.saturating_sub(b.at) <= duration)
            .filter_map(|b| {
                value(b)
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .map(|v| (b.at, v))
            })
            .collect();
        let peak = series.iter().fold(0f64, |v, p| v.max(p.1));
        let top = (y + 47) as f32;
        let bottom = (self.h - 163).max(y + 100) as f32;
        if series.is_empty() {
            self.line(y + 73, "此时段暂无可用样本");
            return;
        }
        let left = (x + 78) as f32;
        let right = (x + w - 8) as f32;
        for (v, py) in [(peak, top), (0., bottom)] {
            self.g.line(&[(left, py), (right, py)], 1., self.muted);
            self.text(
                [x, py as i32 - 12, 76, 24],
                &format!("{v:.2}"),
                13,
                self.muted,
                false,
            );
        }
        let mut last = None;
        for (at, val) in series.iter().copied() {
            let px = right - (right - left) * t.saturating_sub(at) as f32 / duration as f32;
            let py = bottom - (bottom - top) * (val / peak.max(0.0001)) as f32;
            if let Some((prev, point)) = last {
                if at.saturating_sub(prev) < 600 {
                    self.g.line(&[point, (px, py)], 2., self.accent);
                }
            }
            self.g.dot(px, py, 2.5, self.accent, 1.);
            last = Some((at, (px, py)));
        }
        self.line(
            self.h - 151,
            &format!(
                "{} 至现在　　{} 个有效时段，缺测处留空",
                age(t, t.saturating_sub(duration)),
                series.len()
            ),
        );
    }
}

fn wrap(text: &str, cols: usize) -> Vec<&str> {
    let mut out = vec![];
    for line in text.lines() {
        let mut start = 0;
        let mut n = 0;
        for (i, _) in line.char_indices() {
            if n == cols {
                out.push(&line[start..i]);
                start = i;
                n = 0;
            }
            n += 1;
        }
        out.push(&line[start..]);
    }
    out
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
        max_scroll: 0,
    };
    sheet.render();
    drop(sheet.g);
    let (buttons, max_scroll) = (sheet.buttons, sheet.max_scroll);
    app.scale = system_scale;
    app.monitor.window.controls = buttons;
    app.monitor.window.max_scroll = max_scroll;
    app.monitor.window.scroll = app.monitor.window.scroll.min(max_scroll);
    BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}
