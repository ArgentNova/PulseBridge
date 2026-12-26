use super::*;
use report::{Format, Options};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
pub(super) const EXPORTED: u32 = WM_APP + 9;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Page(usize),
    Event(usize),
    Older,
    Newer,
    Range,
    Metric,
    Toggle,
    Quiet,
    Retention,
    Appearance,
    Clear,
    Timeline,
    System,
    Adapter,
    Displays,
    Preview(Format),
    Back,
    Send,
    Up,
    Down,
    Technical,
}
#[derive(Default)]
pub(super) struct Window {
    pub hwnd: HWND,
    pub page: usize,
    pub range: usize,
    pub metric: usize,
    pub selected: usize,
    pub offset: usize,
    pub controls: Vec<(RECT, Action)>,
    pub focus: Option<usize>,
    pub pressed: Option<Action>,
    pub options: Options,
    pub preview: Option<(Format, String)>,
    pub scroll: usize,
    pub max_scroll: usize,
    pub dark: bool,
}
impl Window {
    fn hit(&self, p: LPARAM) -> Option<Action> {
        let (x, y) = (p as i16 as i32, (p >> 16) as i16 as i32);
        self.controls
            .iter()
            .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|(_, a)| *a)
    }
    fn navigate(&mut self, page: usize) {
        self.page = page;
        self.focus = None;
        self.preview = None;
        self.scroll = 0;
        self.offset = 0;
        self.selected = 0;
        self.controls.clear();
    }
}
pub unsafe fn open() {
    let mut hwnd = APP
        .with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|a| a.as_ref().map(|a| a.monitor.window.hwnd))
        })
        .unwrap_or_default();
    if hwnd.is_null() {
        let class = wide("PulseBridge.Diagnostics.1");
        let module = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let dpi = GetDpiForSystem() as i32;
        let (w, h) = (
            (1020 * dpi / 96).min(work.right - work.left),
            (695 * dpi / 96).min(work.bottom - work.top),
        );
        hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("PulseBridge · 运行监控与诊断").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            (work.right + work.left - w) / 2,
            (work.bottom + work.top - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        APP.with(|c| {
            if let Some(a) = c.borrow_mut().as_mut() {
                a.monitor.window.hwnd = hwnd;
            }
        });
        update_theme(hwnd);
    }
    ShowWindow(
        hwnd,
        if IsIconic(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        },
    );
    SetForegroundWindow(hwnd);
}
unsafe fn update_theme(h: HWND) {
    let dark = APP.with(|cell| {
        let Ok(mut app) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(a) = app.as_mut() else { return false };
        let dark = match a.monitor.store.settings.theme {
            Theme::System => platform::dark(),
            Theme::Dark => true,
            Theme::Light => false,
        };
        a.monitor.window.dark = dark;
        dark
    }) as i32;
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&dark as *const i32).cast(),
        4,
    );
    InvalidateRect(h, null(), 0);
}
unsafe fn perform(hwnd: HWND, cmd: Action) {
    use Action::*;
    let confirm = |s: &str| {
        MessageBoxW(
            hwnd,
            wide(s).as_ptr(),
            wide("运行监控与诊断").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
    };
    let settings = APP.with(|c| c.borrow().as_ref().map(|a| a.monitor.store.settings));
    let Some(old) = settings else { return };
    if (cmd == Clear || (cmd == Toggle && !old.off))
        && !confirm("将清空本次统计和本地监控历史。已导出的文件不会删除。继续吗？")
    {
        return;
    }
    if cmd == Retention
        && old.keep != Keep::Session
        && !confirm("缩短保留时间会清除超期记录。继续吗？")
    {
        return;
    }
    if cmd == Technical {
        let info = APP.with(|c| {
            c.borrow()
                .as_ref()
                .map(|a| format!("{}\n{}\n{}", a.status.label(), a.hint, a.detail))
                .unwrap_or_default()
        });
        MessageBoxW(
            hwnd,
            wide(&info).as_ptr(),
            wide("蓝牙技术信息 · 仅供本机查看").as_ptr(),
            MB_OK,
        );
        return;
    }
    if cmd == Send {
        let preview = APP.with(|c| {
            c.borrow()
                .as_ref()
                .and_then(|a| a.monitor.window.preview.clone())
        });
        if let Some((fmt, text)) = preview {
            report::deliver(hwnd, fmt, text);
        }
        return;
    }
    APP.with(|c| {
        let mut app = c.borrow_mut();
        let Some(a) = app.as_mut() else {
            return;
        };
        let m = &mut a.monitor;
        let w = &mut m.window;
        match cmd {
            Page(i) => w.navigate(i),
            Event(i) => w.selected = i,
            Older => {
                w.offset = (w.offset + 5).min(m.store.events.len().saturating_sub(1));
                w.selected = w.offset;
            }
            Newer => {
                w.offset = w.offset.saturating_sub(5);
                w.selected = w.offset;
            }
            Range => {
                w.range = (w.range + 1)
                    % match m.store.settings.keep {
                        Keep::Week => 3,
                        Keep::Day => 2,
                        Keep::Session => 1,
                    }
            }
            Metric => w.metric = (w.metric + 1) % 5,
            Back => w.navigate(5),
            Up => w.scroll = w.scroll.saturating_sub(8),
            Down => w.scroll = (w.scroll + 8).min(w.max_scroll),
            Timeline => w.options.timeline ^= true,
            System => w.options.system ^= true,
            Adapter => w.options.adapter ^= true,
            Displays => w.options.displays ^= true,
            Preview(fmt) => {
                let options = w.options;
                w.navigate(5);
                m.window.preview = Some((fmt, m.report(fmt, options)));
            }
            Toggle | Clear | Quiet | Retention | Appearance => {
                let s = &mut m.store.settings;
                match cmd {
                    Toggle => s.off ^= true,
                    Quiet => s.quiet ^= true,
                    Retention => {
                        s.keep = match s.keep {
                            Keep::Week => Keep::Day,
                            Keep::Day => Keep::Session,
                            Keep::Session => Keep::Week,
                        }
                    }
                    Appearance => {
                        s.theme = match s.theme {
                            Theme::System => Theme::Light,
                            Theme::Light => Theme::Dark,
                            Theme::Dark => Theme::System,
                        }
                    }
                    _ => {}
                }
                if matches!(cmd, Toggle | Clear) {
                    m.reset();
                    if !m.off() && a.status == Status::Connected {
                        m.stats.listening = true;
                    }
                } else {
                    if cmd == Retention {
                        w.range = 0;
                    }
                    if cmd == Retention && (s.keep == Keep::Session || old.keep == Keep::Session) {
                        m.store.events.clear();
                        m.store.series.clear();
                    }
                    m.store.prune(now());
                    if !m.damaged {
                        m.flush();
                    }
                }
            }
            Technical | Send => {}
        }
        InvalidateRect(a.main, null(), 0);
    });
    if cmd == Appearance {
        update_theme(hwnd);
    }
    InvalidateRect(hwnd, null(), 0);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            let p = &mut *(l as *mut MINMAXINFO);
            let dpi = GetDpiForSystem() as i32;
            p.ptMinTrackSize = POINT {
                x: (860 * dpi / 96).min(GetSystemMetrics(SM_CXSCREEN)),
                y: (600 * dpi / 96).min(GetSystemMetrics(SM_CYSCREEN) - 48),
            };
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_SETTINGCHANGE => {
            update_theme(h);
            return 0;
        }
        WM_CLOSE => {
            DestroyWindow(h);
            return 0;
        }
        EXPORTED => {
            let s = if w == 1 {
                "已保存预览内容。"
            } else {
                "保存失败，请选择可写目录和未使用的文件名。"
            };
            MessageBoxW(h, wide(s).as_ptr(), wide("诊断报告").as_ptr(), MB_OK);
            return 0;
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps = zeroed();
            let dc = if msg == WM_PAINT {
                BeginPaint(h, &mut ps)
            } else {
                w as HDC
            };
            APP.with(|c| {
                if let Ok(mut app) = c.try_borrow_mut() {
                    if let Some(a) = app.as_mut() {
                        paint::draw(a, h, dc);
                    }
                }
            });
            if msg == WM_PAINT {
                EndPaint(h, &ps);
            }
            return 0;
        }
        _ => {}
    }
    let mut cmd = None;
    let handled = APP.with(|cell| {
        let Ok(mut app) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(a) = app.as_mut() else {
            return false;
        };
        let ui = &mut a.monitor.window;
        match msg {
            WM_NCDESTROY => {
                *ui = Window::default();
                return false;
            }
            WM_LBUTTONDOWN => {
                ui.pressed = ui.hit(l);
                ui.focus = None;
            }
            WM_LBUTTONUP => {
                if ui.pressed.take() == ui.hit(l) {
                    cmd = ui.hit(l);
                }
            }
            WM_MOUSEWHEEL if ui.preview.is_some() => {
                if (w >> 16) as i16 > 0 {
                    ui.scroll = ui.scroll.saturating_sub(3);
                } else {
                    ui.scroll = (ui.scroll + 3).min(ui.max_scroll);
                }
            }
            WM_MOUSEWHEEL if ui.page == 4 => {
                cmd = Some(if (w >> 16) as i16 > 0 {
                    Action::Newer
                } else {
                    Action::Older
                });
            }
            WM_KEYDOWN if w == 27 => {
                if ui.preview.is_some() {
                    cmd = Some(Action::Back);
                } else {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
            WM_KEYDOWN if w == 9 && !ui.controls.is_empty() => {
                let n = ui.controls.len();
                ui.focus = Some(if GetKeyState(16) < 0 {
                    (ui.focus.unwrap_or(0) + n - 1) % n
                } else {
                    ui.focus.map_or(0, |i| (i + 1) % n)
                });
            }
            WM_KEYDOWN if matches!(w, 13 | 32) && l & (1 << 30) == 0 => {
                cmd = ui.focus.and_then(|i| ui.controls.get(i).map(|v| v.1))
            }
            WM_KEYDOWN if matches!(w, 33 | 34) && ui.preview.is_some() => {
                cmd = Some(if w == 33 { Action::Up } else { Action::Down })
            }
            _ => return false,
        }
        true
    });
    if let Some(cmd) = cmd {
        perform(h, cmd);
    }
    if handled {
        InvalidateRect(h, null(), 0);
        0
    } else {
        DefWindowProcW(h, msg, w, l)
    }
}
