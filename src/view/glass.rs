//! The scrim fades independently. Only the antialiased perimeter of the
//! notification has partial coverage after the entrance transition.
use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;

const OPEN_MS: f32 = 350.;
const MASK_MS: f32 = 210.;
const CLOSE_MS: f32 = 180.;
const MASK_ALPHA: f32 = 22.;

// CSS cubic-bezier(.2,.8,.2,1): solve x(u) before evaluating y(u).
fn ease(x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..18 {
        let u = (lo + hi) * 0.5;
        if u * (0.6 + u * (-0.6 + u)) < x {
            lo = u;
        } else {
            hi = u;
        }
    }
    let u = (lo + hi) * 0.5;
    u * (2.4 + u * (-1.8 + 0.4 * u))
}

#[derive(Default, Copy, Clone)]
struct Phase {
    panel: f32,
    mask: f32,
}
impl Phase {
    const OPEN: Self = Self {
        panel: 1.,
        mask: 1.,
    };
    fn advance(self, closing: bool, ms: f32) -> Self {
        if closing {
            let remaining = 1. - (ms / CLOSE_MS).min(1.);
            Self {
                panel: self.panel * remaining,
                mask: self.mask * remaining,
            }
        } else {
            Self {
                panel: (self.panel + ms / OPEN_MS).min(1.),
                mask: (self.mask + ms / MASK_MS).min(1.),
            }
        }
    }
}
struct Transition {
    start: Instant,
    from: Phase,
    closing: bool,
}

#[derive(Default)]
pub(super) struct Panel {
    origin: POINT,
    pub(super) height: i32,
    previous: HWND,
    previous_focus: HWND,
    phase: Phase,
    transition: Option<Transition>,
    surface: Option<Surface>,
    hover: [u8; 2],
    pub(super) layout: PreviewLayout,
    resize: Option<Tween>,
    wechat: bool,
    opening: Option<wechat::Request>,
    pub(super) open_error: Option<wechat::Error>,
}
impl Panel {
    fn set_source(&mut self, app: &str, test: bool) {
        self.wechat = !test && app == "com.tencent.xin";
        self.opening = None;
        self.open_error = None;
    }
    fn can_expand(&self) -> bool {
        self.layout.full > self.layout.compact || self.layout.max_scroll > 0
    }
    fn hit(&self, x: i32, y: i32, scale: f32) -> usize {
        // The layered window itself is scaled during entry.
        let factor = 0.97 + 0.03 * ease(self.phase.panel);
        let width = ((OW as f32 * scale).round() * factor).round() as i32;
        let height = (self.height as f32 * factor).round() as i32;
        if self.closing() || !(0..width).contains(&x) || !(0..height).contains(&y) {
            return 0;
        }
        let x = x * OW / width;
        let y = (y as f32 / (scale * factor)) as i32;
        if x >= OW - 40 && y < 40 {
            8
        } else if self.can_expand() && (OW - 102..OW - 40).contains(&x) && (4..39).contains(&y) {
            FOLD
        } else if self.wechat {
            OPEN_WECHAT
        } else {
            0
        }
    }
    fn resize_to(&mut self, height: i32) {
        self.origin.y += self.height - height;
        self.height = height;
    }
    pub(super) fn running(&self) -> bool {
        self.transition.is_some() || self.resize.is_some()
    }
    fn closing(&self) -> bool {
        self.transition.as_ref().is_some_and(|t| t.closing)
    }
}

// One full-size image and one reusable resampling buffer per notification.
struct Surface {
    dc: HDC,
    old: HGDIOBJ,
    _bitmap: Bitmap,
    bits: *mut u32,
    width: usize,
    height: usize,
    original: Vec<u32>,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteDC(self.dc);
        }
    }
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = Bitmap(CreateDIBSection(
            null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            null_mut(),
            0,
        ));
        if bitmap.0.is_null() || bits.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let old = SelectObject(dc, bitmap.0);
        if old.is_null() {
            DeleteDC(dc);
            return None;
        }
        Some(Self {
            dc,
            old,
            _bitmap: bitmap,
            bits: bits.cast(),
            width: w as usize,
            height: h as usize,
            original: vec![0; (w * h) as usize],
        })
    }
    unsafe fn draw(&mut self, app: &App, msg: &Preview) {
        let p = &PALETTES[app.ui.theme];
        let w = self.width as f32;
        let h = self.height as f32;
        let scale = app.scale;
        let radius = 14. * scale;
        const BASE: u32 = 0xf5f7fa;
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, self.original.len());
        pixels.fill(BASE);
        app.preview(self.dc, p, msg);
        GdiFlush();
        for (i, &raw) in pixels.iter().enumerate() {
            let x = (i % self.width) as f32 + 0.5;
            let y = (i / self.width) as f32 + 0.5;
            let dx = (radius - x.min(w - x)).max(0.);
            let dy = (radius - y.min(h - y)).max(0.);
            let edge = if dx > 0. && dy > 0. {
                radius - (dx * dx + dy * dy).sqrt()
            } else {
                x.min(w - x).min(y.min(h - y))
            };
            let coverage = (edge + 0.5).clamp(0., 1.);
            // A cool keyline and white inner reflection on a flat opaque fill.
            let mut color = raw & 0xffffff;
            if edge < 2. * scale + 0.5 {
                color = mix(color, 0xffffff, (2. * scale + 0.5 - edge).clamp(0., 1.));
                color = mix(color, 0xd5dfea, (0.75 * scale + 0.5 - edge).clamp(0., 1.));
            }
            let a = (coverage * 255.).round() as u32;
            self.original[i] = (a << 24) | premultiply(color, a);
        }
    }
    unsafe fn present(&self, hwnd: HWND, origin: POINT, offset: i32, t: f32) -> bool {
        let factor = 0.97 + 0.03 * t;
        let w = (self.width as f32 * factor).round() as usize;
        let h = (self.height as f32 * factor).round() as usize;
        let pos = POINT {
            x: origin.x + ((self.width - w) / 2) as i32,
            y: origin.y + ((self.height - h) / 2) as i32 + offset,
        };
        let size = SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (255. * t).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let dest = std::slice::from_raw_parts_mut(self.bits, self.original.len());
        if w == self.width && h == self.height {
            dest.copy_from_slice(&self.original);
        } else {
            for y in 0..h {
                let sy = y * (self.height - 1) * 256 / (h - 1);
                let row = (sy >> 8) * self.width;
                let next = (row + self.width).min((self.height - 1) * self.width);
                for x in 0..w {
                    let sx = x * (self.width - 1) * 256 / (w - 1);
                    let col = sx >> 8;
                    let right = (col + 1).min(self.width - 1);
                    let sample = |r: usize| {
                        lerp(
                            self.original[r + col],
                            self.original[r + right],
                            (sx & 255) as u32,
                        )
                    };
                    dest[y * self.width + x] = lerp(sample(row), sample(next), (sy & 255) as u32);
                }
            }
        }
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &pos,
            &size,
            self.dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}
fn premultiply(color: u32, alpha: u32) -> u32 {
    let c = |shift: u32| (((color >> shift) & 255) * alpha + 127) / 255;
    (c(16) << 16) | (c(8) << 8) | c(0)
}
fn lerp(a: u32, b: u32, k: u32) -> u32 {
    let pair = |x: u32, y: u32| (((x & 0xff00ff) * (256 - k) + (y & 0xff00ff) * k) >> 8) & 0xff00ff;
    pair(a, b) | (pair(a >> 8, b >> 8) << 8)
}

impl App {
    pub(crate) fn preview_hit(&self, x: i32, y: i32) -> usize {
        self.ui.glass.hit(x, y, self.scale)
    }
    pub(crate) fn can_expand(&self) -> bool {
        self.ui.glass.can_expand()
    }
    pub(crate) fn preview_expires(&self) -> bool {
        !self.expanded() && self.ui.glass.opening.is_none()
    }
    unsafe fn cancel_press(&mut self) {
        if self.ui.down == OPEN_WECHAT {
            self.ui.down = 0;
            if GetCapture() == self.popup {
                ReleaseCapture();
            }
        }
    }
    pub(crate) unsafe fn open_wechat(&mut self) {
        let panel = &mut self.ui.glass;
        if !panel.wechat || panel.closing() || panel.opening.is_some() {
            return;
        }
        if SetTimer(self.popup, WECHAT_RESULT, 50, None) != 0 {
            if let Ok(request) = wechat::Request::start() {
                KillTimer(self.popup, 1);
                panel.opening = Some(request);
                panel.open_error = None;
                self.refresh_preview();
                return;
            }
        }
        self.finish_open(Err(wechat::Error::Failed));
    }
    pub(crate) unsafe fn wechat_result(&mut self) {
        if let Some(result) = self
            .ui
            .glass
            .opening
            .as_ref()
            .and_then(wechat::Request::poll)
        {
            self.finish_open(result);
        }
    }
    unsafe fn finish_open(&mut self, result: Result<(), wechat::Error>) {
        KillTimer(self.popup, WECHAT_RESULT);
        self.ui.glass.opening = None;
        if let Err(error) = result {
            self.ui.glass.open_error = Some(error);
            self.refresh_preview();
            if self.content.is_some() && !self.expanded() {
                self.preview_timeout();
            }
        } else {
            // Never restore the previous foreground window over WeChat.
            self.ui.glass.previous = null_mut();
            self.ui.glass.previous_focus = null_mut();
            self.dismiss();
        }
    }
    pub(crate) fn expanded(&self) -> bool {
        self.ui.glass.layout.expanded
    }
    pub(crate) fn preview_page(&self) -> i32 {
        (self.ui.glass.layout.full - self.px(TITLE_TOP + 12 + BODY_LINE)).max(self.px(BODY_LINE))
    }
    pub(crate) unsafe fn scroll_preview(&mut self, delta: i32) {
        self.cancel_press();
        let l = &mut self.ui.glass.layout;
        let next = l.scroll.saturating_add(delta).clamp(0, l.max_scroll);
        if l.expanded && l.scroll != next {
            l.scroll = next;
            self.refresh_preview();
        }
    }
    unsafe fn preview_timeout(&mut self) {
        if SetTimer(self.popup, 1, 6500, None) == 0 {
            self.hide_preview();
        }
    }
    pub(crate) unsafe fn toggle_preview(&mut self) {
        if !self.can_expand() || self.ui.glass.closing() {
            return;
        }
        let panel = &mut self.ui.glass;
        let l = &mut panel.layout;
        l.expanded = !l.expanded;
        l.scroll = 0;
        let target = if l.expanded { l.full } else { l.compact };
        if self.ui.motion && panel.height != target && SetTimer(self.main, FRAME, 10, None) != 0 {
            panel.resize = Some(Tween {
                from: panel.height as f32,
                ..Tween::still(target as f32)
            });
        } else {
            panel.resize = None;
            panel.resize_to(target);
        }
        KillTimer(self.popup, 1);
        self.refresh_preview();
        if self.content.is_some() && self.preview_expires() {
            self.preview_timeout();
        }
    }
    fn preview_hover(&self) -> [u8; 2] {
        [8, FOLD].map(|id| (self.ui.strength(id) * 100.) as u8)
    }
    pub(crate) unsafe fn enter_preview(
        &mut self,
        work: RECT,
        x: i32,
        y: i32,
        height: i32,
        test: bool,
    ) {
        self.cancel_press();
        KillTimer(self.popup, WECHAT_RESULT);
        let fresh = IsWindowVisible(self.popup) == 0;
        let opening = fresh || self.ui.glass.closing();
        let panel = &mut self.ui.glass;
        let Some(content) = &self.content else {
            return;
        };
        panel.set_source(&content.app, test);
        panel.origin = POINT { x, y };
        panel.resize = None;
        panel.height = height;
        if fresh {
            panel.previous = GetForegroundWindow();
            panel.previous_focus = GetFocus();
        }
        if opening {
            panel.transition = None;
            if self.ui.motion && SetTimer(self.main, FRAME, 10, None) != 0 {
                panel.transition = Some(Transition {
                    from: panel.phase,
                    start: Instant::now(),
                    closing: false,
                });
            } else {
                panel.phase = Phase::OPEN;
            }
        }
        if fresh {
            SetLayeredWindowAttributes(self.mask, 0, 0, LWA_ALPHA);
            SetWindowPos(
                self.mask,
                HWND_TOPMOST,
                work.left,
                work.top,
                work.right - work.left,
                work.bottom - work.top,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
        self.refresh_preview();
        if self.content.is_none() {
            return;
        }
        if fresh {
            // Submit the transparent start pose before activation. Do not wait
            // for a timer or for opacity to reach a visibility threshold.
            SetWindowPos(
                self.popup,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.popup);
            SetFocus(self.popup);
        }
        if opening {
            if let Some(t) = self.ui.glass.transition.as_mut() {
                t.start = Instant::now();
            }
        }
        self.preview_timeout();
    }
    pub(crate) unsafe fn refresh_preview(&mut self) {
        let Some(msg) = &self.content else {
            return;
        };
        let width = self.px(OW);
        let height = self.ui.glass.height;
        let cached = self
            .ui
            .glass
            .surface
            .take()
            .filter(|s| s.height == height as usize && s.width == width as usize);
        let Some(mut image) = cached.or_else(|| Surface::new(width, height)) else {
            self.hide_preview();
            return;
        };
        image.draw(self, msg);
        self.ui.glass.hover = self.preview_hover();
        self.ui.glass.surface = Some(image);
        self.present_preview();
    }
    unsafe fn present_preview(&mut self) {
        let panel = &self.ui.glass;
        let t = ease(panel.phase.panel);
        let dy = (8. * self.scale * (1. - t)).round() as i32;
        SetLayeredWindowAttributes(
            self.mask,
            0,
            (MASK_ALPHA * panel.phase.mask).round() as u8,
            LWA_ALPHA,
        );
        if !panel
            .surface
            .as_ref()
            .is_some_and(|s| s.present(self.popup, panel.origin, dy, t))
        {
            self.hide_preview();
        }
    }
    pub(crate) unsafe fn dismiss(&mut self) {
        if self.content.is_none() || self.ui.glass.closing() {
            return;
        }
        self.cancel_press();
        KillTimer(self.popup, WECHAT_RESULT);
        self.ui.glass.opening = None;
        KillTimer(self.popup, 1);
        self.ui.glass.resize = None;
        if !self.ui.motion || SetTimer(self.main, FRAME, 10, None) == 0 {
            self.hide_preview();
            return;
        }
        self.ui.glass.transition = Some(Transition {
            from: self.ui.glass.phase,
            start: Instant::now(),
            closing: true,
        });
    }
    pub(crate) unsafe fn hide_preview(&mut self) {
        self.cancel_press();
        KillTimer(self.popup, WECHAT_RESULT);
        KillTimer(self.popup, 1);
        let previous = self.ui.glass.previous;
        let focus = self.ui.glass.previous_focus;
        self.content = None;
        self.ui.glass = Panel::default();
        ShowWindow(self.mask, SW_HIDE);
        if !self.locked
            && GetForegroundWindow() == self.popup
            && IsWindowVisible(previous) != 0
            && IsIconic(previous) == 0
        {
            SetForegroundWindow(previous);
        } else if !self.locked
            && GetFocus() == self.popup
            && GetForegroundWindow() == previous
            && IsWindowVisible(focus) != 0
            && IsIconic(focus) == 0
        {
            // Foreground activation was denied. Restore only our thread's focus.
            SetFocus(focus);
        }
        ShowWindow(self.popup, SW_HIDE);
    }
    pub(crate) unsafe fn sync_preview_policy(&mut self) {
        if !self.ui.motion && self.ui.glass.running() {
            if self.ui.glass.closing() {
                self.hide_preview();
            } else {
                self.ui.glass.transition = None;
                self.ui.glass.phase = Phase::OPEN;
                if let Some(t) = self.ui.glass.resize.take() {
                    self.ui.glass.resize_to(t.to as i32);
                }
                self.refresh_preview();
            }
        }
    }
    pub(super) unsafe fn preview_tick(&mut self) {
        if self.content.is_none() {
            return;
        }
        let mut repaint = self.ui.glass.hover != self.preview_hover();
        if let Some(t) = self.ui.glass.resize {
            let h = if t.running() {
                t.value().round() as i32
            } else {
                self.ui.glass.resize = None;
                t.to as i32
            };
            repaint |= self.ui.glass.height != h;
            self.ui.glass.resize_to(h);
        }
        if let Some(t) = &self.ui.glass.transition {
            let ms = t.start.elapsed().as_secs_f32() * 1000.;
            if t.closing && ms >= CLOSE_MS {
                self.hide_preview();
                return;
            }
            self.ui.glass.phase = t.from.advance(t.closing, ms);
            if !t.closing && ms >= OPEN_MS {
                self.ui.glass.transition = None;
            }
        } else if !repaint {
            return;
        }
        if repaint {
            self.refresh_preview();
        } else {
            self.present_preview();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wechat_body_includes_margins_but_excludes_buttons_and_outside() {
        for scale in [1., 1.25, 1.5, 2.] {
            let px = |n: i32| (n as f32 * scale).round() as i32;
            let mut p = Panel {
                phase: Phase::OPEN,
                ..Default::default()
            };
            p.set_source("com.tencent.xin", false);
            p.layout.compact = px(116);
            p.layout.full = px(320);
            for expanded in [false, true] {
                p.layout.expanded = expanded;
                p.height = if expanded {
                    p.layout.full
                } else {
                    p.layout.compact
                };
                for (x, y) in [
                    (26, 22),
                    (52, 22),
                    (60, 48),
                    (60, 76),
                    (1, 52),
                    (327, 65),
                    (180, 1),
                ] {
                    assert_eq!(p.hit(px(x), px(y), scale), OPEN_WECHAT);
                }
                assert_eq!(p.hit(px(110), p.height - 1, scale), OPEN_WECHAT);
                assert_eq!(p.hit(px(250), px(22), scale), FOLD);
                assert_eq!(p.hit(px(304), px(22), scale), 8);
                assert_eq!(p.hit(-1, px(50), scale), 0);
                assert_eq!(p.hit(px(50), p.height, scale), 0);
                assert_eq!(p.hit(px(OW), px(60), scale), 0);
            }
        }
    }
    #[test]
    fn only_real_exact_source_and_no_stale_error() {
        let mut p = Panel {
            phase: Phase::OPEN,
            height: OH,
            ..Default::default()
        };
        p.set_source("com.tencent.xin", false);
        assert_eq!(p.hit(245, 22, 1.), OPEN_WECHAT);
        for (app, test) in [
            ("com.tencent.xin", true),
            ("com.tencent.xin.extra", false),
            ("微信", false),
            ("com.apple.mobilemail", false),
        ] {
            p.open_error = Some(wechat::Error::Failed);
            p.set_source(app, test);
            assert!(p.open_error.is_none());
            assert_eq!(p.hit(50, 65, 1.), 0);
            assert_eq!(p.hit(304, 22, 1.), 8);
        }
    }
    #[test]
    fn independent_timelines_and_reverse() {
        let start = Phase::default();
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        assert!((ease(0.275) - 0.8).abs() < 0.0001);
        assert_eq!(start.advance(false, 105.).mask, 0.5);
        assert_eq!(start.advance(false, 210.).mask, 1.);
        assert!(start.advance(false, 210.).panel < 1.);
        assert_eq!(start.advance(false, 175.).panel, 0.5);
        assert_eq!(start.advance(false, 350.).panel, 1.);
        for ms in 0..=180 {
            let reverse = Phase::OPEN.advance(true, ms as f32);
            let f = 1. - ms as f32 / 180.;
            assert!((ease(reverse.panel) - ease(f)).abs() < 0.0001);
            assert_eq!(reverse.mask, f);
        }
    }
    #[test]
    fn interrupted_animation_preserves_position() {
        let current = Phase::default().advance(false, 80.).advance(true, 45.);
        assert_eq!(current.advance(false, 0.).panel, current.panel);
        assert_eq!(current.advance(true, 0.).mask, current.mask);
        assert_eq!(current.advance(true, 180.).panel, 0.);
        assert_eq!(current.advance(false, MASK_MS).mask, 1.);
    }
}
