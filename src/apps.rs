//! Per-source popup settings. Discovered sources without overrides stay in memory.
use super::*;
use std::{fmt::Write, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{Graphics::GdiPlus as gd, UI::Controls::Dialogs::*};

const SETTINGS_FILE: &str = "apps.tsv";
const CATALOG: &[(&str, &str)] = &[
    ("com.tencent.xin", "微信"),
    ("com.apple.MobileSMS", "信息"),
    ("com.apple.mobilemail", "邮件"),
    ("com.tencent.mqq", "QQ"),
    ("com.tencent.ww", "企业微信"),
    ("com.laiwang.DingTalk", "钉钉"),
    ("com.ss.iphone.lark", "飞书"),
    ("com.alipay.iphoneclient", "支付宝"),
    ("com.taobao.taobao4iphone", "淘宝"),
    ("com.xingin.discover", "小红书"),
    ("com.ss.iphone.ugc.Aweme", "抖音"),
    ("net.whatsapp.WhatsApp", "WhatsApp"),
    ("ph.telegra.Telegraph", "Telegram"),
    ("com.google.Gmail", "Gmail"),
    ("com.microsoft.Office.Outlook", "Outlook"),
];
pub const MODES: [&str; 3] = ["完整内容", "仅标题", "仅应用"];
pub fn name(id: &str) -> &str {
    if id.is_empty() {
        return "iPhone";
    }
    CATALOG
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(id))
        .map_or(id, |(_, s)| *s)
}

#[derive(Default)]
pub struct Rule {
    pub id: String,
    pub blocked: bool,
    pub mode: usize,
    pub icon: Option<Icon>,
}
pub struct Rules(pub Vec<Rule>);
impl Rules {
    pub fn load(test: bool) -> Self {
        let saved = if test {
            None
        } else {
            connection::load(SETTINGS_FILE)
        };
        Self::parse(saved.as_deref().unwrap_or_default())
    }
    fn parse(text: &str) -> Self {
        let mut rules = Self(Vec::new());
        for (id, _) in CATALOG.iter().rev() {
            rules.observe(id);
        }
        for row in text.lines() {
            let mut parts = row.split('\t');
            let (Some(id), Some(enabled), Some(mode)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if let Some(r) = rules.observe(id) {
                r.blocked = enabled == "off";
                r.mode = mode
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < MODES.len())
                    .unwrap_or(0);
                r.icon = parts.next().and_then(Icon::decode);
            }
        }
        rules
    }
    fn serialize(&self) -> String {
        let mut text = String::new();
        for r in &self.0 {
            if !r.blocked && r.mode == 0 && r.icon.is_none() {
                continue;
            }
            let _ = write!(
                text,
                "{}\t{}\t{}\t",
                r.id,
                if r.blocked { "off" } else { "on" },
                r.mode
            );
            if let Some(icon) = &r.icon {
                for pixel in &icon.0 {
                    let _ = write!(text, "{pixel:08x}");
                }
            }
            text.push('\n');
        }
        text
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.0.iter().position(|r| r.id.eq_ignore_ascii_case(id))
    }
    pub fn get(&self, id: &str) -> Option<&Rule> {
        self.index(id).map(|i| &self.0[i])
    }
    pub fn observe(&mut self, id: &str) -> Option<&mut Rule> {
        if id.is_empty()
            || id.len() > 512
            || id.chars().any(char::is_control)
            || id == "PulseBridge"
        {
            return None;
        }
        let i = self.index(id).unwrap_or_else(|| {
            self.0.push(Rule {
                id: id.to_string(),
                ..Default::default()
            });
            self.0.len() - 1
        });
        self.0.get_mut(i)
    }
    pub fn apply(&mut self, p: &mut Preview) -> bool {
        let Some(rule) = self.observe(&p.app) else {
            return true;
        };
        if rule.blocked {
            return false;
        }
        match rule.mode {
            1 => p.body = "已隐藏正文".into(),
            2 => {
                p.title = "新通知".into();
                p.body = "已隐藏通知内容".into();
            }
            _ => {}
        }
        true
    }
}

// Keep only the resized image, never the source path, original bytes or metadata.
const SIDE: i32 = 48;
const ARGB: i32 = 0x26200a;
pub struct Icon(Vec<u32>);
struct Image(*mut gd::GpImage);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            gd::GdipDisposeImage(self.0);
        }
    }
}
impl Icon {
    fn decode(text: &str) -> Option<Self> {
        if text.len() != (SIDE * SIDE * 8) as usize || !text.is_ascii() {
            return None;
        }
        let pixels = (0..text.len())
            .step_by(8)
            .map(|i| u32::from_str_radix(&text[i..i + 8], 16).ok())
            .collect::<Option<_>>()?;
        Some(Self(pixels))
    }
    unsafe fn bitmap(pixels: *const u32) -> Option<Image> {
        let mut bitmap = null_mut();
        (gd::GdipCreateBitmapFromScan0(SIDE, SIDE, SIDE * 4, ARGB, pixels.cast(), &mut bitmap) == 0)
            .then(|| Image(bitmap.cast()))
    }
    unsafe fn read(file: &[u16]) -> Option<Self> {
        let path = PathBuf::from(std::ffi::OsString::from_wide(
            &file[..file.iter().position(|&c| c == 0)?],
        ));
        if !matches!(
            path.extension()?.to_str()?.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg"
        ) || path.metadata().ok()?.len() > 8 * 1024 * 1024
        {
            return None;
        }
        let mut src = null_mut();
        if gd::GdipLoadImageFromFile(file.as_ptr(), &mut src) != 0 {
            return None;
        }
        let src = Image(src);
        let (mut w, mut h) = (0, 0);
        gd::GdipGetImageWidth(src.0, &mut w);
        gd::GdipGetImageHeight(src.0, &mut h);
        if w.min(h) == 0 || w.max(h) > 4096 {
            return None;
        }
        let mut icon = Self(vec![0; (SIDE * SIDE) as usize]);
        let dest = Self::bitmap(icon.0.as_mut_ptr())?;
        let mut g = null_mut();
        if gd::GdipGetImageGraphicsContext(dest.0, &mut g) != 0 {
            return None;
        }
        gd::GdipSetInterpolationMode(g, gd::InterpolationModeHighQualityBicubic);
        let d = w.min(h);
        let status = gd::GdipDrawImageRectRect(
            g,
            src.0,
            0.,
            0.,
            SIDE as f32,
            SIDE as f32,
            (w - d) as f32 / 2.,
            (h - d) as f32 / 2.,
            d as f32,
            d as f32,
            gd::UnitPixel,
            null(),
            0,
            null_mut(),
        );
        gd::GdipDeleteGraphics(g);
        drop(dest);
        // Match the built-in round corners while respecting source transparency.
        let radius = SIDE as f32 * 0.24;
        for (i, pixel) in icon.0.iter_mut().enumerate() {
            let inset = |n: i32| (radius - n.min(SIDE - 1 - n) as f32 - 0.5).max(0.);
            let dx = inset(i as i32 % SIDE);
            let dy = inset(i as i32 / SIDE);
            let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.);
            let alpha = ((*pixel >> 24) as f32 * coverage).round() as u32;
            *pixel = (*pixel & 0xffffff) | (alpha << 24);
        }
        (status == 0).then_some(icon)
    }
    pub unsafe fn draw(&self, g: *mut gd::GpGraphics, x: f32, y: f32, size: f32) -> bool {
        let Some(img) = Self::bitmap(self.0.as_ptr()) else {
            return false;
        };
        gd::GdipDrawImageRect(g, img.0, x, y, size, size) == 0
    }
}

unsafe fn pick(hwnd: HWND) -> Option<Icon> {
    let mut file = [0u16; 32768];
    let title = wide("选择通知图标");
    let filter = wide("图片 (*.png;*.jpg;*.jpeg)\0*.png;*.jpg;*.jpeg\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT,
        ..zeroed()
    };
    if GetOpenFileNameW(&mut dialog) == 0 {
        return None;
    }
    let icon = Icon::read(&file);
    if icon.is_none() {
        MessageBoxW(
            hwnd,
            wide("请选择不超过 8 MB、边长不超过 4096 像素的有效 PNG 或 JPG 图片。").as_ptr(),
            title.as_ptr(),
            MB_ICONWARNING,
        );
    }
    icon
}
unsafe fn choices(hwnd: HWND, labels: &[&str], current: Option<usize>) -> Option<usize> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    for (i, label) in labels.iter().enumerate() {
        AppendMenuW(
            menu,
            MF_STRING | if current == Some(i) { MF_CHECKED } else { 0 },
            i + 1,
            wide(label).as_ptr(),
        );
    }
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    let result = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    (result as usize).checked_sub(1)
}
// Rules are append-only so an incoming notification cannot retarget an open picker.
pub unsafe fn edit(hwnd: HWND, index: usize, action: isize) {
    let Some((custom, mode)) = APP.with(|cell| {
        let guard = cell.borrow();
        let a = guard.as_ref()?;
        if a.ui.page != APP_PAGE {
            return None;
        }
        let r = a.apps.0.get(index)?;
        Some((r.icon.is_some(), r.mode))
    }) else {
        return;
    };
    enum Change {
        Toggle,
        Mode(usize),
        Picture(Option<Icon>),
    }
    let change = match action {
        0 => Change::Toggle,
        1 => match choices(hwnd, &MODES, Some(mode)) {
            Some(i) if i < MODES.len() => Change::Mode(i),
            _ => return,
        },
        2 => {
            let selected = if custom {
                choices(hwnd, &["选择其他图片…", "恢复默认图标"], None)
            } else {
                Some(0)
            };
            match selected {
                Some(0) => match pick(hwnd) {
                    Some(icon) => Change::Picture(Some(icon)),
                    None => return,
                },
                Some(1) => Change::Picture(None),
                _ => return,
            }
        }
        _ => return,
    };
    APP.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(a) = guard.as_mut() else {
            return;
        };
        let r = &mut a.apps.0[index];
        let visible = a
            .content
            .as_ref()
            .is_some_and(|p| p.app.eq_ignore_ascii_case(&r.id));
        let picture = matches!(change, Change::Picture(_));
        match change {
            Change::Toggle => r.blocked = !r.blocked,
            Change::Mode(i) => r.mode = i,
            Change::Picture(icon) => r.icon = icon,
        }
        if visible {
            if picture {
                a.refresh_preview();
            } else {
                a.hide_preview();
            }
        }
        if !a.ui_test && connection::store(SETTINGS_FILE, &a.apps.serialize()).is_err() {
            a.save_failed = true;
            a.monitor.signal(Kind::Save);
        }
        InvalidateRect(hwnd, null(), 0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(id: &str) -> Preview {
        Preview {
            uid: 9,
            app: id.into(),
            title: "private heading".into(),
            body: "private message".into(),
        }
    }
    #[test]
    fn match_exact_source_and_redact_before_display() {
        let mut rules = Rules::parse(
            "com.tencent.xin\toff\t0\t\norg.example.Chat\ton\t1\t\norg.example.News\ton\t2\t\n",
        );
        assert!(!rules.apply(&mut sample("com.tencent.Xin")));
        assert!(rules.apply(&mut sample("com.tencent.xin.extra")));
        for (app, heading) in [
            ("org.example.Chat", "private heading"),
            ("org.example.News", "新通知"),
        ] {
            let mut msg = sample(app);
            assert!(rules.apply(&mut msg));
            assert_eq!(msg.title, heading);
            assert!(!msg.body.contains("private"));
        }
        let saved = rules.serialize();
        assert!(!saved.contains("private") && !saved.contains("extra"));
        assert_eq!(saved, Rules::parse(&saved).serialize());
    }
    #[test]
    fn custom_icon_roundtrip_and_reset() {
        let mut rules = Rules::parse("");
        let id = "org.example.Chat";
        let pixels = vec![0xff287cc1; (SIDE * SIDE) as usize];
        rules.observe(id).unwrap().icon = Some(Icon(pixels.clone()));
        let mut loaded = Rules::parse(&rules.serialize());
        assert_eq!(loaded.get(id).unwrap().icon.as_ref().unwrap().0, pixels);
        loaded.observe(id).unwrap().icon = None;
        assert!(loaded.serialize().is_empty());
        assert!(
            Rules::parse("org.example.Chat\toff\t0\tbad image")
                .get(id)
                .unwrap()
                .blocked
        );
    }
}
