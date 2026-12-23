//! The same transparent artwork is used by GDI+, the taskbar and the tray.
use super::*;
use windows::core::{IUnknown, Interface};

// CreateIconFromResourceEx expects DWORD-aligned PNG data.
#[repr(align(4))]
struct Png<const N: usize>([u8; N]);
const ART: [&[u8]; THEMES.len()] = [
    &Png(*include_bytes!("../assets/Ocean.png")).0,
    &Png(*include_bytes!("../assets/Jade.png")).0,
    &Png(*include_bytes!("../assets/Violet.png")).0,
];

pub(super) struct Logo {
    bitmap: *mut gd::GpBitmap,
    // GDI+ may read the stream until GdipDisposeImage.
    _stream: IUnknown,
    small: HICON,
    large: HICON,
}

impl Drop for Logo {
    fn drop(&mut self) {
        unsafe {
            gd::GdipDisposeImage(self.bitmap.cast());
            for icon in [self.small, self.large] {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
    }
}

impl Logo {
    pub(super) unsafe fn load(index: usize) -> Option<Self> {
        let png = ART[index];
        let len = png.len() as u32;
        let stream = SHCreateMemStream(png.as_ptr(), len);
        if stream.is_null() {
            return None;
        }
        let stream = IUnknown::from_raw(stream);
        let mut bitmap = null_mut();
        if gd::GdipCreateBitmapFromStream(stream.as_raw(), &mut bitmap) != gd::Ok {
            return None;
        }
        let icon = |metric| {
            let side = GetSystemMetrics(metric);
            CreateIconFromResourceEx(png.as_ptr(), len, 1, 0x30000, side, side, LR_DEFAULTCOLOR)
        };
        let logo = Self {
            bitmap,
            _stream: stream,
            small: icon(SM_CXSMICON),
            large: icon(SM_CXICON),
        };
        (!logo.small.is_null() && !logo.large.is_null()).then_some(logo)
    }

    pub(super) unsafe fn draw(&self, g: &Canvas, x: f32, y: f32, side: f32) {
        let mut old = 0;
        gd::GdipGetInterpolationMode(g.0, &mut old);
        gd::GdipSetInterpolationMode(g.0, gd::InterpolationModeHighQualityBicubic);
        gd::GdipDrawImageRect(
            g.0,
            self.bitmap.cast(),
            x - side / 2.,
            y - side / 2.,
            side,
            side,
        );
        gd::GdipSetInterpolationMode(g.0, old);
    }

    unsafe fn install(&self, hwnd: HWND) {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, self.small as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, self.large as isize);
    }
}

impl Visuals {
    pub(crate) fn tray_icon(&self) -> HICON {
        self.logo.small
    }

    pub(crate) unsafe fn install_logo(&self, hwnd: HWND) {
        self.logo.install(hwnd);
    }

    pub(crate) unsafe fn select(&mut self, hwnd: HWND, index: usize) -> bool {
        if self.theme != index {
            let Some(next) = Logo::load(index) else {
                return false;
            };
            // Replace both window handles before destroying the previous icons.
            next.install(hwnd);
            self.logo = next;
            self.theme = index;
        }
        true
    }
}
