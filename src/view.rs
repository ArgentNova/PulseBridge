//! Native double-buffered painting and short, interruptible transitions.
use super::*;
mod dashboard;
mod glass;
mod icons;
mod logo;
use std::time::Instant;
use windows_sys::Win32::Graphics::{Dwm::*, GdiPlus as gd};

const PREVIEW_FONT_SIZE: i32 = 14;
const BODY_TOP: i32 = 61;
const BODY_LINE: i32 = 22;
const BODY_WIDTH: i32 = OW - 32;
const BODY_FLAGS: u32 = DT_WORDBREAK | DT_EDITCONTROL;
const TITLE_TOP: i32 = BODY_TOP - BODY_LINE;
const TITLE_STYLE: (i32, u32, bool) = (PREVIEW_FONT_SIZE, 0x101114, true);
const BODY_STYLE: (i32, u32, bool) = (PREVIEW_FONT_SIZE, 0x505056, false);

#[derive(Default)]
struct PreviewLayout {
    compact: i32,
    full: i32,
    title_height: i32,
    body_height: i32,
    max_scroll: i32,
    scroll: i32,
    expanded: bool,
}
fn preview_title(msg: &Preview) -> &str {
    if msg.title.is_empty() {
        "iPhone 通知"
    } else {
        &msg.title
    }
}
fn preview_body(msg: &Preview) -> &str {
    if msg.body.is_empty() {
        "未提供正文预览"
    } else {
        &msg.body
    }
}

pub const THEMES: [&str; 3] = ["海蓝", "青绿", "紫罗兰"];
const LIGHT: Palette = Palette {
    base: 0xffffff,
    ink: 0x141b2c,
    secondary: 0x50586a,
    accent: 0x076bd9,
    online: 0x07875f,
};
const PALETTES: [Palette; 3] = [
    LIGHT,
    Palette {
        accent: 0x00836c,
        ..LIGHT
    },
    Palette {
        accent: 0x7452cf,
        ..LIGHT
    },
];

struct Palette {
    base: u32,
    ink: u32,
    secondary: u32,
    accent: u32,
    online: u32,
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |s: u32| {
        let a = ((a >> s) & 255) as f32;
        let b = ((b >> s) & 255) as f32;
        ((a + (b - a) * t).round() as u32) << s
    };
    channel(0) | channel(8) | channel(16)
}

pub struct Graphics(usize);
impl Graphics {
    pub unsafe fn start() -> Option<Self> {
        let mut token = 0;
        let input = gd::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        (gd::GdiplusStartup(&mut token, &input, null_mut()) == gd::Ok).then(|| Self(token))
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { gd::GdiplusShutdown(self.0) }
    }
}

pub unsafe fn round_window(hwnd: HWND) {
    let preference = DWMWCP_ROUND;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&preference as *const i32).cast(),
        size_of::<i32>() as u32,
    );
}

pub(crate) struct Canvas(*mut gd::GpGraphics);
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            gd::GdipDeleteGraphics(self.0);
        }
    }
}
impl Canvas {
    pub(crate) unsafe fn new(dc: HDC, scale: f32) -> Self {
        let mut g = null_mut();
        gd::GdipCreateFromHDC(dc, &mut g);
        gd::GdipSetSmoothingMode(g, gd::SmoothingModeAntiAlias8x8);
        gd::GdipSetPixelOffsetMode(g, gd::PixelOffsetModeHalf);
        gd::GdipScaleWorldTransform(g, scale, scale, gd::MatrixOrderAppend);
        Self(g)
    }
    pub(crate) unsafe fn panel(&self, [x, y, w, h]: [f32; 4], r: f32, c: u32, opacity: f32) {
        let mut path = null_mut();
        let mut brush = null_mut();
        let d = 2. * r;
        gd::GdipCreatePath(gd::FillModeAlternate, &mut path);
        for (u, v, a) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            gd::GdipAddPathArc(path, u, v, d, d, a, 90.);
        }
        gd::GdipClosePathFigure(path);
        gd::GdipCreateSolidFill(c | (((opacity * 255.).round() as u32) << 24), &mut brush);
        gd::GdipFillPath(self.0, brush.cast(), path);
        gd::GdipDeleteBrush(brush.cast());
        gd::GdipDeletePath(path);
    }
    pub(crate) unsafe fn dot(&self, x: f32, y: f32, r: f32, c: u32, alpha: f32) {
        self.panel([x - r, y - r, 2. * r, 2. * r], r, c, alpha);
    }
    pub(crate) unsafe fn line(&self, points: &[(f32, f32)], width: f32, c: u32) {
        let mut pen = null_mut();
        gd::GdipCreatePen1(c | 0xff000000, width, gd::UnitPixel, &mut pen);
        gd::GdipSetPenLineCap197819(pen, gd::LineCapRound, gd::LineCapRound, gd::DashCapRound);
        for pair in points.windows(2) {
            gd::GdipDrawLine(self.0, pen, pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
        gd::GdipDeletePen(pen);
    }
    unsafe fn gradient(&self, [x, y, w, h]: [f32; 4], r: f32, from: u32, to: u32) {
        let mut path = null_mut();
        let mut brush = null_mut();
        let d = 2. * r;
        // Start just outside the shape, or tiling repeats a line on its edge.
        gd::GdipCreateLineBrush(
            &gd::PointF {
                X: x - 1.,
                Y: y - 1.,
            },
            &gd::PointF {
                X: x + w + 1.,
                Y: y + h + 1.,
            },
            from | 0xff000000,
            to | 0xff000000,
            gd::WrapModeTileFlipXY,
            &mut brush,
        );
        gd::GdipCreatePath(gd::FillModeAlternate, &mut path);
        for (u, v, a) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            gd::GdipAddPathArc(path, u, v, d, d, a, 90.);
        }
        gd::GdipClosePathFigure(path);
        gd::GdipFillPath(self.0, brush.cast(), path);
        gd::GdipDeleteBrush(brush.cast());
        gd::GdipDeletePath(path);
    }
    // GDI+ has no blur. Stacked translucent panels give a soft edge.
    unsafe fn shadow(&self, [x, y, w, h]: [f32; 4], r: f32) {
        for i in 1..=6 {
            let d = 1.6 * i as f32;
            self.panel(
                [x - d, y - d + 4., w + 2. * d, h + 2. * d],
                r + d,
                0x5a6a94,
                0.012,
            );
        }
    }
    unsafe fn cross(&self, x: f32, y: f32, c: u32) {
        for i in [-5., 5.] {
            self.line(&[(x - 5., y - i), (x + 5., y + i)], 1.55, c);
        }
    }
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

// Changing direction halfway through a transition starts at the current value.
#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: Instant,
}
impl Tween {
    fn still(to: f32) -> Self {
        Self {
            from: to,
            to,
            start: Instant::now(),
        }
    }
    fn value(self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / 0.17).min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
    fn set(&mut self, to: f32, motion: bool) {
        if self.to != to {
            *self = Self {
                from: if motion { self.value() } else { to },
                ..Self::still(to)
            };
        }
    }
    fn running(self) -> bool {
        self.from != self.to && self.start.elapsed().as_millis() < 170
    }
}

pub struct Visuals {
    // The hit map uses the same transform as the last painted dashboard.
    pub(super) dashboard_scale: f32,
    pub theme: usize,
    logo: logo::Logo,
    pub page: usize,
    pub connected_only: bool,
    pub offset: usize,
    buttons: Vec<(usize, [i32; 4])>,
    targets: Vec<String>,
    max_offset: usize,
    rail: Tween,
    filter: Tween,
    motion: bool,
    switch: Tween,
    hover: [Tween; DEVICE + ble::ams::BUTTON_COUNT],
    pub hot: usize,
    pub down: usize,
    pub focus: usize,
    glass: glass::Panel,
    main_buffer: Option<(i32, i32, Bitmap)>,
    repaint_controls: bool,
}
impl Visuals {
    pub unsafe fn new(paused: bool, test: bool) -> Option<Self> {
        let theme = if test {
            0
        } else {
            connection::load("theme.txt")
                .and_then(|v| THEMES.iter().position(|s| s == &v))
                .unwrap_or(0)
        };
        let mut ui = Self {
            dashboard_scale: 1.,
            theme,
            logo: logo::Logo::load(theme)?,
            page: 11,
            connected_only: false,
            offset: 0,
            buttons: vec![],
            targets: vec![],
            max_offset: 0,
            rail: Tween::still(0.),
            filter: Tween::still(0.),
            motion: false,
            switch: Tween::still(if paused { 0. } else { 1. }),
            hover: [Tween::still(0.); DEVICE + ble::ams::BUTTON_COUNT],
            hot: 0,
            down: 0,
            focus: 0,
            glass: glass::Panel::default(),
            main_buffer: None,
            repaint_controls: false,
        };
        ui.animation_policy();
        Some(ui)
    }
    pub unsafe fn animation_policy(&mut self) {
        let mut enabled = 0i32;
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
        self.motion = enabled != 0 && !std::env::args().any(|a| a == "--reduce-motion");
    }
    #[cfg(test)]
    pub(crate) fn disable_test_motion(&mut self) {
        self.motion = false;
    }
    pub fn show_devices(&mut self) {
        self.page = 11;
        self.offset = 0;
        self.connected_only = false;
        self.filter = Tween::still(0.);
    }
    fn strength(&self, i: usize) -> f32 {
        if self.down == i {
            1.7
        } else if self.focus == i {
            1.
        } else {
            self.hover[i].value()
        }
    }
}

impl App {
    pub(super) unsafe fn hover(&mut self, id: usize) {
        if self.ui.hot == id {
            return;
        }
        self.ui.hot = id;
        for (i, t) in self.ui.hover.iter_mut().enumerate() {
            t.set(if i == id && i != 0 { 1. } else { 0. }, self.ui.motion);
        }
        self.animate();
    }
    pub(super) unsafe fn toggle(&mut self) {
        self.ui
            .switch
            .set(if self.paused { 0. } else { 1. }, self.ui.motion);
        self.animate();
    }
    pub(crate) unsafe fn long_example(&mut self) {
        self.display(Preview {
            uid:4,app:"PulseBridge".into(),
            title:"关于下周产品设计评审会议的时间调整与资料准备说明".into(),
            body:"原定于周一下午的设计评审改到周二上午十点，地点为三楼会议室。请各位同事提前整理好本周的反馈，并带上最新的演示材料。无法到场的同事可以通过日历邀请中的链接线上参加。".into(),
        },true);
    }
    pub(super) unsafe fn layout_preview(&mut self, msg: &Preview, work_height: i32) -> i32 {
        let dc = GetDC(self.popup);
        if dc.is_null() {
            self.ui.glass.layout = PreviewLayout::default();
            return self.px(OH + BODY_LINE);
        }
        let measure = |s: &str, style, flags| {
            self.text(
                dc,
                self.rect(16, 0, BODY_WIDTH, BODY_LINE),
                s,
                style,
                DT_CALCRECT | flags,
            )
        };
        let title = preview_title(msg);
        let body = preview_body(msg);
        let th = measure(title, TITLE_STYLE, BODY_FLAGS);
        let bh = measure(body, BODY_STYLE, BODY_FLAGS);
        let title_line = measure(title, TITLE_STYLE, DT_SINGLELINE);
        let body_line = measure(body, BODY_STYLE, DT_SINGLELINE);
        ReleaseDC(self.popup, dc);
        let compact = self.px(if bh > body_line { OH + BODY_LINE } else { OH });
        let title_height = th.max(self.px(BODY_LINE));
        let natural = self.px(TITLE_TOP) + title_height + self.px(3) + bh + self.px(12);
        let limit = self.px(320).min(work_height - 2 * self.px(PREVIEW_MARGIN));
        let overflow = th > title_line || bh > 2 * body_line;
        let full = if overflow {
            natural.min(limit).max(compact)
        } else {
            compact
        };
        let max_scroll = if overflow { (natural - full).max(0) } else { 0 };
        self.ui.glass.layout = PreviewLayout {
            compact,
            full,
            title_height,
            body_height: bh,
            max_scroll,
            ..Default::default()
        };
        compact
    }
    pub(super) unsafe fn animate(&mut self) {
        if !self.ui.motion {
            self.preview_tick();
        }
        if self.ui.motion && !self.ui.repaint_controls {
            self.ui.repaint_controls = true;
            if !self.ui.glass.running() {
                SetTimer(self.main, FRAME, 16, None);
            }
        }
        self.redraw();
    }
    unsafe fn redraw(&self) {
        for hwnd in [self.main, self.tutorial] {
            if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
                InvalidateRect(hwnd, null(), 0);
            }
        }
    }
    pub(super) unsafe fn frame(&mut self) {
        self.preview_tick();
        // Moving a popup alone does not change the dashboard's contents.
        if self.ui.repaint_controls {
            self.redraw();
            self.ui.repaint_controls = self.ui.switch.running()
                || self.ui.rail.running()
                || self.ui.filter.running()
                || self.ui.hover.iter().any(|h| h.running());
        }
        if !self.ui.glass.running() && !self.ui.repaint_controls {
            KillTimer(self.main, FRAME);
        }
    }
    pub(super) unsafe fn paint(&mut self, hwnd: HWND, target: HDC) {
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        let (w, h) = (rect.right, rect.bottom);
        if w <= 0 || h <= 0 {
            return;
        }
        let cached = self
            .ui
            .main_buffer
            .take_if(|(bw, bh, _)| hwnd == self.main && (*bw, *bh) == (w, h));
        let bmp = cached
            .map(|(_, _, b)| b)
            .unwrap_or_else(|| Bitmap(CreateCompatibleBitmap(target, w, h)));
        if bmp.0.is_null() {
            return;
        }
        let dc = CreateCompatibleDC(target);
        if dc.is_null() {
            return;
        }
        let old = SelectObject(dc, bmp.0);
        let p = &PALETTES[self.ui.theme];
        let brush = CreateSolidBrush(rgb(p.base));
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            brush,
        );
        DeleteObject(brush);
        if hwnd == self.main {
            // Fit the smallest usable layout into high-DPI work areas, including
            // the space reserved for the taskbar. Popups keep their system DPI.
            let system_scale = self.scale;
            self.scale = system_scale.min(w as f32 / 512.).min(h as f32 / 350.);
            self.ui.dashboard_scale = self.scale;
            self.dashboard(dc, p);
            self.scale = system_scale;
        } else if hwnd == self.tutorial {
            self.guide(dc, p);
        } else if let Some(msg) = &self.content {
            self.preview(dc, p, msg);
        }
        BitBlt(target, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteDC(dc);
        if hwnd == self.main {
            self.ui.main_buffer = Some((w, h, bmp));
        }
    }
    unsafe fn label(&self, dc: HDC, r: [i32; 4], s: &str, style: (i32, u32, bool), align: u32) {
        self.text(
            dc,
            self.rect(r[0], r[1], r[2], r[3]),
            s,
            style,
            DT_SINGLELINE | DT_VCENTER | align,
        );
    }
    unsafe fn symbol(&self, dc: HDC, [x, y, w, h]: [i32; 4], s: &str, size: i32, c: u32) {
        self.draw_text(
            dc,
            self.rect(x, y, w, h),
            s,
            (size, c, false),
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
            "Segoe Fluent Icons",
        );
    }
    unsafe fn guide(&self, dc: HDC, p: &Palette) {
        let g = Canvas::new(dc, self.scale);
        self.ui.logo.draw(&g, 41., 39., 28.);
        g.panel(
            [385., 16., 44., 44.],
            12.,
            p.ink,
            0.09 * self.ui.strength(6),
        );
        g.cross(407., 38., p.ink);
        let faint = mix(p.base, p.accent, 0.17);
        g.line(&[(41., 95.), (41., 271.)], 1.45, faint);
        for y in [95., 183., 271.] {
            g.dot(41., y, 14., faint, 1.);
        }
        g.panel([25., 349., 398., 55.], 12., p.accent, 0.085);
        g.panel(
            [25., 420., 398., 44.],
            12.,
            mix(p.accent, p.base, 0.09 * self.ui.strength(7)),
            1.,
        );
        drop(g);
        self.label(dc, [67, 16, 230, 46], "使用教程", (21, p.ink, true), 0);
        let path = format!("点主窗口左侧的「+」{PAIR_LABEL}。");
        for (i, (title, first, second)) in [
            (
                "打开蓝牙",
                "打开电脑和 iPhone 的蓝牙。解锁手机，",
                "停留在「设置 → 蓝牙」页面。",
            ),
            (
                "首次配对（已配对可跳过）",
                path.as_str(),
                "选择手机，核对两端配对码后确认。",
            ),
            (
                "允许共享通知",
                "在手机上允许「共享系统通知」。",
                "看到「通知已就绪」后，发一条新消息测试。",
            ),
        ]
        .iter()
        .enumerate()
        {
            let y = 81 + 88 * i as i32;
            self.label(
                dc,
                [27, y, 28, 28],
                &(i + 1).to_string(),
                (15, p.accent, true),
                DT_CENTER,
            );
            self.label(dc, [72, y, 350, 28], title, (16, p.ink, true), 0);
            for (dy, s) in [(30, first), (52, second)] {
                self.label(dc, [72, y + dy, 355, 22], s, (14, p.secondary, false), 0);
            }
        }
        self.symbol(dc, [37, 349, 26, 55], "\u{E946}", 18, p.accent);
        self.label(
            dc,
            [72, 354, 347, 22],
            "收不到通知？在 iPhone 蓝牙页点电脑旁的 ⓘ，",
            (14, p.secondary, false),
            0,
        );
        self.label(
            dc,
            [72, 376, 347, 22],
            "检查「共享系统通知」是否已打开。",
            (14, p.secondary, false),
            0,
        );
        self.label(
            dc,
            [25, 420, 398, 44],
            "知道了",
            (15, p.base, true),
            DT_CENTER,
        );
    }
    unsafe fn preview(&self, dc: HDC, p: &Palette, msg: &Preview) {
        let g = Canvas::new(dc, self.scale);
        let letter = g.source_icon(self, &msg.app, 26., 22., 20.);
        let layout = &self.ui.glass.layout;
        let fold = self.can_expand();
        if fold {
            g.panel(
                [228., 9., 57., 26.],
                8.,
                p.accent,
                0.09 * self.ui.strength(FOLD),
            );
            let dy = if layout.expanded { -2. } else { 2. };
            g.line(
                &[(269., 22. - dy), (273., 22. + dy), (277., 22. - dy)],
                1.4,
                p.accent,
            );
        }
        if layout.expanded && layout.max_scroll > 0 {
            let track = (self.ui.glass.height - self.px(TITLE_TOP + 12)) as f32 / self.scale;
            let thumb = (track * track / (track + layout.max_scroll as f32 / self.scale)).max(16.);
            let y = TITLE_TOP as f32
                + (track - thumb) * layout.scroll as f32 / layout.max_scroll as f32;
            g.panel([319., y, 3., thumb], 1.5, p.secondary, 0.38);
        }
        g.dot(
            (OW - 24) as f32,
            22.,
            11.,
            p.ink,
            0.09 + 0.1 * self.ui.strength(8),
        );
        let cx = (OW - 24) as f32;
        for d in [-3.5, 3.5] {
            g.line(
                &[(cx - 3.5, 22. - d), (cx + 3.5, 22. + d)],
                1.45,
                p.secondary,
            );
        }
        drop(g);
        if let Some(ch) = letter {
            self.label(
                dc,
                [16, 12, 20, 20],
                &ch.to_string(),
                (12, 0xffffff, true),
                DT_CENTER,
            );
        }
        let name = apps::name(&msg.app);
        self.label(
            dc,
            [44, 8, if fold { 180 } else { OW - 86 }, 28],
            name,
            (13, mix(p.accent, p.ink, 0.22), true),
            0,
        );
        if let Some(error) = self.ui.glass.open_error {
            self.label(
                dc,
                [82, 8, 142, 28],
                error.message(),
                (13, 0xb42318, false),
                0,
            );
        }
        if fold {
            self.label(
                dc,
                [231, 8, 37, 28],
                if layout.expanded { "收起" } else { "展开" },
                (13, p.accent, false),
                DT_CENTER,
            );
        }
        if layout.expanded {
            let state = SaveDC(dc);
            let mut area = self.rect(16, TITLE_TOP, BODY_WIDTH, 0);
            IntersectClipRect(
                dc,
                area.left,
                area.top,
                area.right,
                self.ui.glass.height - self.px(12),
            );
            area.top -= layout.scroll;
            area.bottom = area.top + layout.title_height;
            self.text(dc, area, preview_title(msg), TITLE_STYLE, BODY_FLAGS);
            area.top = area.bottom + self.px(3);
            area.bottom = area.top + layout.body_height;
            self.text(dc, area, preview_body(msg), BODY_STYLE, BODY_FLAGS);
            RestoreDC(dc, state);
            return;
        }
        self.label(
            dc,
            [16, TITLE_TOP, BODY_WIDTH, BODY_LINE],
            preview_title(msg),
            TITLE_STYLE,
            0,
        );
        self.text(
            dc,
            self.rect(16, BODY_TOP, BODY_WIDTH, BODY_LINE * 2),
            preview_body(msg),
            BODY_STYLE,
            BODY_FLAGS,
        );
    }
}
