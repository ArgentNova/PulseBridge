#![windows_subsystem = "windows"]
mod apps;
mod connection;
mod diagnostics;
use diagnostics::{Kind, Monitor, Outcome};
mod updates;
mod view;
mod wechat;
use connection::{Control, Request};
use pulsebridge::{
    ancs::{self, Preview},
    ble::{self, Phone, Update},
    APPLICATION_MUTEX,
};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        mpsc::{self, Receiver},
        Arc,
    },
    thread,
};
use view::{Visuals, THEMES};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*, Threading::CreateMutexW},
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::*,
        Input::KeyboardAndMouse::{
            GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent,
            TME_LEAVE, TRACKMOUSEEVENT,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const DATA: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const MENU: u32 = WM_APP + 3;
const WIZARD: u32 = WM_APP + 4;
const EDIT_APP: u32 = WM_APP + 5;
const APP_PAGE: usize = 30;
const HELP: usize = 1;
const RETRY: usize = 2;
const PAIR: usize = 3;
const PAIR_LABEL: &str = "配对新 iPhone";
const SETTINGS: usize = 4;
const TEST: usize = 5;
const MUTE: usize = 6;
const EXIT: usize = 7;
const DETAILS: usize = 8;
const DISMISS: usize = 9;
const SHOW: usize = 10;
const MINIMIZE: usize = 11;
const HIDE: usize = 12;
const THEME: usize = 20;
const FOLD: usize = 28;
const OPEN_WECHAT: usize = usize::MAX;
const FRAME: usize = 2;
const WECHAT_RESULT: usize = 3;
const DEVICE: usize = 100;
const W: i32 = 880;
const H: i32 = 680;
const OW: i32 = 328;
const OH: i32 = 94;
const PREVIEW_MARGIN: i32 = 10;
const TW: i32 = 448;
const TH: i32 = 482;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn rgb(c: u32) -> u32 {
    (c & 255) << 16 | (c & 0xff00) | (c >> 16)
}

enum Message {
    Offline(String, String),
    Connecting(String),
    Bluetooth(Phone),
    Target(Phone),
    Retry(bool, String, String),
    Rebuild,
    Devices(Vec<Phone>),
    Media(connection::PendingMedia),
    Rx(Update),
    Wizard,
    PairDone,
    SaveFailed,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Offline,
    Connecting,
    Linked,
    Connected,
}
impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Offline => "未连接",
            Self::Connecting => "连接中",
            Self::Linked | Self::Connected => "已连接",
        }
    }
}
struct App {
    main: HWND,
    popup: HWND,
    tutorial: HWND,
    scale: f32,
    ui: Visuals,
    taskbar: u32,
    control: Arc<Control>,
    rx: Receiver<(usize, Message)>,
    status: Status,
    phone: String,
    active_id: String,
    hint: String,
    detail: String,
    phones: Vec<Phone>,
    media: Option<ble::ams::Controls>,
    pairing: bool,
    paused: bool,
    locked: bool,
    ui_test: bool,
    save_failed: bool,
    content: Option<Preview>,
    apps: apps::Rules,
    updates: updates::Updates,
    monitor: Monitor,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}

impl App {
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    unsafe fn text(&self, dc: HDC, r: RECT, s: &str, style: (i32, u32, bool), flags: u32) -> i32 {
        self.draw_text(
            dc,
            r,
            s,
            style,
            flags,
            if s.is_ascii() {
                "Segoe UI"
            } else {
                "Microsoft YaHei UI"
            },
        )
    }
    unsafe fn draw_text(
        &self,
        dc: HDC,
        mut r: RECT,
        s: &str,
        (size, color, bold): (i32, u32, bool),
        flags: u32,
        face: &str,
    ) -> i32 {
        let font = CreateFontW(
            -self.px(size),
            0,
            0,
            0,
            if bold { 650 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide(face).as_ptr(),
        );
        let old = SelectObject(dc, font);
        SetTextColor(dc, rgb(color));
        SetBkMode(dc, TRANSPARENT as i32);
        let height = DrawTextW(
            dc,
            wide(s).as_mut_ptr(),
            -1,
            &mut r,
            flags
                | DT_NOPREFIX
                | if flags & DT_CALCRECT == 0 {
                    DT_END_ELLIPSIS
                } else {
                    0
                },
        );
        SelectObject(dc, old);
        DeleteObject(font);
        height
    }
    unsafe fn show_tutorial(&self) {
        let mut owner: RECT = zeroed();
        GetWindowRect(self.main, &mut owner);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromWindow(self.main, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let area = monitor.rcWork;
        let (w, h) = (self.px(TW), self.px(TH));
        let x =
            ((owner.left + owner.right - w) / 2).clamp(area.left, (area.right - w).max(area.left));
        let y =
            ((owner.top + owner.bottom - h) / 2).clamp(area.top, (area.bottom - h).max(area.top));
        SetWindowPos(self.tutorial, HWND_TOP, x, y, w, h, SWP_SHOWWINDOW);
        InvalidateRect(self.tutorial, null(), 0);
        SetForegroundWindow(self.tutorial);
    }
    unsafe fn tray(&self, action: u32) {
        let mut n: NOTIFYICONDATAW = zeroed();
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.main;
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = TRAY;
        n.hIcon = self.ui.tray_icon();
        let tip = wide(&format!(
            "PulseBridge · {}{}{}",
            self.status.label(),
            if self.paused {
                " · 弹窗已关闭"
            } else {
                ""
            },
            if self.updates.release().is_some() {
                " · 有新版本"
            } else {
                ""
            }
        ));
        n.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(action, &n);
    }
    unsafe fn display(&mut self, p: Preview, test: bool) {
        self.try_display(p, test);
    }
    unsafe fn try_display(&mut self, mut p: Preview, test: bool) -> Outcome {
        if !self.apps.apply(&mut p) {
            if self.content.as_ref().is_some_and(|old| old.uid == p.uid) {
                self.hide_preview();
            }
            return Outcome::Blocked;
        }
        if self.locked || self.paused {
            return if self.locked {
                Outcome::Locked
            } else {
                Outcome::Paused
            };
        }
        let mut state = 0;
        if !test
            && (SHQueryUserNotificationState(&mut state) < 0 || state != QUNS_ACCEPTS_NOTIFICATIONS)
        {
            return Outcome::System;
        }
        let mut work: RECT = zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
            return Outcome::Error;
        }
        let height = self.layout_preview(&p, work.bottom - work.top);
        self.content = Some(p);
        let x = work.right - self.px(OW) - self.px(PREVIEW_MARGIN);
        let y = work.bottom - height - self.px(PREVIEW_MARGIN);
        self.enter_preview(x, y, height, test);
        Outcome::Popup
    }
    unsafe fn restart(&mut self, request: Request) {
        self.monitor.signal(if matches!(request, Request::Auto) {
            Kind::Manual
        } else {
            Kind::Change
        });
        self.restart_link(request);
    }
    unsafe fn restart_link(&mut self, request: Request) {
        self.clear_media();
        self.hide_preview();
        self.active_id.clear();
        self.phone.clear();
        self.pairing = matches!(request, Request::Pair);
        if self.pairing || matches!(request, Request::Choose(_)) {
            self.ui.show_devices();
        }
        self.status = Status::Connecting;
        self.hint = if self.pairing {
            "正在启动配对"
        } else {
            "正在寻找手机"
        }
        .into();
        self.detail.clear();
        self.control.change(request);
        self.monitor_changed();
        self.tray(NIM_MODIFY);
    }
    unsafe fn messages(&mut self) {
        let before = self.status;
        while let Some((generation, msg)) = self.control.next_message(&self.rx) {
            if generation != self.control.current() {
                continue;
            }
            match msg {
                Message::Offline(h, d) => {
                    self.clear_media();
                    self.monitor.signal(Kind::Lost);
                    self.hide_preview();
                    self.status = Status::Offline;
                    self.hint = h;
                    self.detail = d;
                }
                Message::Connecting(name) => {
                    if self.status == Status::Linked {
                        continue;
                    }
                    self.status = Status::Connecting;
                    self.phone = name.clone();
                    self.hint = name;
                }
                Message::Target(phone) => {
                    if !self
                        .phones
                        .iter()
                        .any(|p| p.id.eq_ignore_ascii_case(&phone.id))
                    {
                        self.phones.push(phone.clone());
                    }
                    self.active_id = phone.id;
                    self.phone = phone.name;
                }
                Message::Bluetooth(phone) => {
                    self.monitor.signal(Kind::Linked);
                    if self.status != Status::Connected {
                        self.status = Status::Linked;
                        self.phone = phone.name;
                        self.active_id = phone.id;
                        self.hint = "正在启用通知…".into();
                    }
                }
                Message::Rebuild => self.monitor.signal(Kind::Rebuild),
                Message::Retry(online, h, d) => {
                    self.clear_media();
                    self.monitor.retry(online, &d);
                    self.hide_preview();
                    self.status = if online {
                        Status::Linked
                    } else {
                        Status::Offline
                    };
                    self.hint = h;
                    self.detail = d;
                }
                Message::Devices(list) => self.phones = list,
                Message::Media(media) => {
                    if media.reset {
                        self.clear_media();
                    }
                    if self.status == Status::Connected {
                        self.update_media(media.controls);
                    }
                }
                Message::Rx(Update::ServicesChanged) => self.clear_media(),
                Message::Wizard => {
                    PostMessageW(self.main, WIZARD, generation, 0);
                }
                Message::PairDone => self.pairing = false,
                Message::SaveFailed => {
                    self.save_failed = true;
                    self.monitor.signal(Kind::Save);
                }
                Message::Rx(Update::Status(s)) => self.detail = s,
                Message::Rx(Update::Ready(s)) => {
                    self.monitor.signal(Kind::Ready);
                    self.status = Status::Connected;
                    self.pairing = false;
                    self.hint = "通知已就绪".into();
                    self.detail = s;
                }
                Message::Rx(Update::Remove(id)) => {
                    if self.content.as_ref().is_some_and(|p| p.uid == id) {
                        self.hide_preview();
                    }
                }
                Message::Rx(Update::Data {
                    preview,
                    silent,
                    parse_ms,
                    queue_ms,
                    first_ms,
                    ..
                }) => {
                    let outcome = if silent {
                        self.apps.observe(&preview.app);
                        Outcome::Silent
                    } else {
                        self.try_display(preview, false)
                    };
                    self.monitor.data(outcome, parse_ms, queue_ms, first_ms);
                }
            }
        }
        if self.status != before {
            self.tray(NIM_MODIFY);
        }
    }
    fn hit(&self, hwnd: HWND, x: i32, y: i32) -> usize {
        let scale = if hwnd == self.main {
            self.ui.dashboard_scale
        } else {
            self.scale
        };
        let pt = (
            (x as f32 / scale).floor() as i32,
            (y as f32 / scale).floor() as i32,
        );
        if hwnd == self.tutorial {
            return match pt {
                (385..429, 16..60) => 6,
                (25..423, 420..464) => 7,
                _ => 0,
            };
        }
        if hwnd == self.popup {
            return self.preview_hit(x, y);
        }
        self.ui.hit(pt)
    }
    unsafe fn activate(&mut self, id: usize) {
        match id {
            1 => self.command(HELP),
            2 => self.command(MUTE),
            3 => {
                PostMessageW(self.main, MENU, 0, 0);
            }
            4 => self.command(MINIMIZE),
            5 => self.command(HIDE),
            6 | 7 => {
                ShowWindow(self.tutorial, SW_HIDE);
                SetForegroundWindow(self.main);
                self.hover(0);
            }
            _ => self.dashboard_action(id),
        }
    }
    unsafe fn command(&mut self, id: usize) {
        match id {
            HELP => self.show_tutorial(),
            updates::ABOUT => {
                self.update_action(updates::ABOUT);
                self.command(SHOW);
            }
            MINIMIZE => {
                ShowWindow(self.main, SW_MINIMIZE);
            }
            HIDE => {
                PostMessageW(self.main, WM_CLOSE, 0, 0);
            }
            n if (THEME..THEME + THEMES.len()).contains(&n) => {
                let i = n - THEME;
                if !self.ui.select(self.main, i) {
                    return;
                }
                self.tray(NIM_MODIFY);
                InvalidateRect(self.tutorial, null(), 0);
                self.monitor_changed();
                self.refresh_preview();
                self.animate();
                if !self.ui_test && connection::store("theme.txt", THEMES[i]).is_err() {
                    self.save_failed = true;
                    self.monitor.signal(Kind::Save);
                }
            }
            SHOW => {
                ShowWindow(self.main, SW_RESTORE);
                SetForegroundWindow(self.main);
            }
            MUTE => {
                self.paused = !self.paused;
                self.toggle();
                self.hide_preview();
                self.tray(NIM_MODIFY);
                if !self.ui_test
                    && connection::store("popups.txt", if self.paused { "off" } else { "on" })
                        .is_err()
                {
                    self.save_failed = true;
                    self.monitor.signal(Kind::Save);
                }
            }
            TEST => {
                if let Ok(p) = ancs::replay(0, 13) {
                    self.display(p, true);
                }
            }
            13 if self.ui_test => self.display(
                Preview {
                    uid: 1,
                    app: "com.tencent.xin".into(),
                    title: "项目组".into(),
                    body: "明天的会议改到上午十点，地点还是上次的会议室，记得带上资料。".into(),
                },
                true,
            ),
            14 if self.ui_test => self.display(
                Preview {
                    uid: 2,
                    app: "com.apple.mobilemail".into(),
                    title: "关于下周产品设计评审会议的时间安排和会议材料说明".into(),
                    body: String::new(),
                },
                true,
            ),
            15 if self.ui_test => self.display(
                Preview {
                    uid: 3,
                    app: "PulseBridge".into(),
                    title: "回复已就绪".into(),
                    body: "iPhone 通知低延迟转发至 Windows".into(),
                },
                true,
            ),
            16 if self.ui_test => self.long_example(),
            17 if self.ui_test => self.display(
                Preview {
                    uid: 5,
                    app: "com.apple.MobileSMS".into(),
                    title: "项目文档链接".into(),
                    body: format!(
                        "https://example.com/reports/{}end-of-document",
                        "project-2026/weekly-summary/windows-notification-delivery-and-design/"
                            .repeat(12)
                    ),
                },
                true,
            ),
            18 if self.ui_test => self.display(
                Preview {
                    uid: 6,
                    app: "org.example.River".into(),
                    title: "行程提醒".into(),
                    body: "下午三点出发。".into(),
                },
                true,
            ),
            DISMISS => self.dismiss(),
            RETRY => self.restart(Request::Auto),
            PAIR => self.restart(Request::Pair),
            SETTINGS => {
                ShellExecuteW(
                    self.main,
                    wide("open").as_ptr(),
                    wide("ms-settings:bluetooth").as_ptr(),
                    null(),
                    null(),
                    SW_SHOW,
                );
            }
            EXIT => {
                self.hide_preview();
                self.tray(NIM_DELETE);
                self.control.change(Request::Quit);
                PostQuitMessage(0);
            }
            _ => {}
        }
    }
}

// Open modal Windows UI outside the thread-local borrow; its nested message
// loop must continue to dispatch connection and dismissal events.
unsafe fn menu(hwnd: HWND, tray: bool) {
    let (phones, paused, visible, theme) = APP.with(|cell| {
        let a = cell.borrow();
        let a = a.as_ref().unwrap();
        (a.phones.clone(), a.paused, a.content.is_some(), a.ui.theme)
    });
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let item = |id, label: &str| {
        AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
    };
    let sep = || {
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
    };
    if tray {
        item(SHOW, "打开 PulseBridge");
    }
    if visible {
        item(DISMISS, "关闭当前通知");
    }
    item(
        MUTE,
        if paused {
            "开启弹窗"
        } else {
            "关闭弹窗"
        },
    );
    if !paused {
        item(TEST, "测试弹窗");
    }
    let themes = CreatePopupMenu();
    if !themes.is_null() {
        for (index, name) in THEMES.iter().enumerate() {
            let checked = if index == theme { MF_CHECKED } else { 0 };
            AppendMenuW(
                themes,
                MF_STRING | checked,
                THEME + index,
                wide(name).as_ptr(),
            );
        }
        AppendMenuW(menu, MF_POPUP, themes as usize, wide("外观").as_ptr());
    }
    sep();
    item(RETRY, "重新连接");
    item(PAIR, PAIR_LABEL);
    for (i, p) in phones.iter().enumerate() {
        item(
            DEVICE + i,
            &format!("连接 {}  ·  {}", i + 1, p.name.replace('&', "&&")),
        );
    }
    item(SETTINGS, "蓝牙设置");
    item(DETAILS, "运行监控与诊断");
    item(updates::ABOUT, "关于与更新");
    sep();
    item(EXIT, "退出程序");
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    if !tray {
        let mut r: RECT = zeroed();
        GetClientRect(hwnd, &mut r);
        let dpi = GetDpiForWindow(hwnd) as i32;
        pt.x = r.right - 123 * dpi / 96;
        pt.y = 51 * dpi / 96;
        ClientToScreen(hwnd, &mut pt);
    }
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    ) as usize;
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    if cmd >= DEVICE {
        if let Some(p) = phones.get(cmd - DEVICE) {
            APP.with(|cell| {
                cell.borrow_mut()
                    .as_mut()
                    .unwrap()
                    .restart(Request::Choose(p.id.clone()))
            });
            InvalidateRect(hwnd, null(), 0);
        }
    } else if cmd != 0 {
        PostMessageW(hwnd, WM_COMMAND, cmd, 0);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        if APP.with(|cell| {
            cell.try_borrow().is_ok_and(|g| {
                g.as_ref().is_some_and(|a| {
                    hwnd != a.popup && pt.y < a.px(56) && a.hit(hwnd, pt.x, pt.y) == 0
                })
            })
        }) {
            return HTCAPTION as isize;
        }
    }
    if msg == WM_COMMAND && w == DETAILS {
        diagnostics::open();
        return 0;
    }
    if msg == EDIT_APP
        && APP.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|a| a.as_ref().is_some_and(|a| a.main == hwnd))
        })
    {
        apps::edit(hwnd, w, l);
        return 0;
    }
    if msg == MENU {
        menu(hwnd, w != 0);
        return 0;
    }
    if msg == WIZARD {
        if APP.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|a| a.pairing && a.control.current() == w && !a.ui_test)
        }) {
            let mut root = [0u16; 512];
            let n = windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
                root.as_mut_ptr(),
                root.len() as u32,
            ) as usize;
            if n == 0
                || n >= root.len()
                || std::process::Command::new(
                    std::path::PathBuf::from(String::from_utf16_lossy(&root[..n]))
                        .join("DevicePairingWizard.exe"),
                )
                .spawn()
                .is_err()
            {
                PostMessageW(hwnd, WM_COMMAND, SETTINGS, 0);
            }
        }
        return 0;
    }
    let done = APP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(a) = guard.as_mut() else {
            return false;
        };
        let hit = || a.hit(hwnd, l as i16 as i32, (l >> 16) as i16 as i32);
        match msg {
            WM_PAINT => {
                let mut ps = zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                if hwnd != a.popup {
                    a.paint(hwnd, dc);
                }
                EndPaint(hwnd, &ps);
                return true;
            }
            WM_PRINTCLIENT if w != 0 => {
                a.paint(hwnd, w as HDC);
                return true;
            }
            WM_ERASEBKGND => return true,
            WM_SIZE if hwnd == a.main => {
                InvalidateRect(hwnd, null(), 0);
                return true;
            }
            WM_MOUSEWHEEL if hwnd == a.popup => {
                a.scroll_preview(-i32::from((w >> 16) as i16) * a.px(44) / 120);
                return true;
            }
            WM_MOUSEWHEEL if hwnd == a.main && matches!(a.ui.page, 11 | APP_PAGE) => {
                a.scroll_devices(if (w >> 16) as i16 > 0 { -1 } else { 1 });
            }
            WM_TIMER if hwnd == a.main && w == FRAME => {
                a.frame();
                return true;
            }
            WM_TIMER if hwnd == a.main && w == updates::TIMER => a.check_updates(false),
            updates::READY if hwnd == a.main => a.update_ready(),
            WM_TIMER if hwnd == a.popup && w == WECHAT_RESULT => a.wechat_result(),
            WM_TIMER if hwnd == a.popup && w == 1 && a.preview_expires() => a.dismiss(),
            WM_SETTINGCHANGE => {
                a.ui.animation_policy();
                a.sync_preview_policy();
            }
            WM_MOUSEMOVE => {
                let id = hit();
                if id != 0 && a.ui.hot != id {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    });
                }
                a.hover(id);
                return true;
            }
            WM_MOUSELEAVE => {
                a.hover(0);
                return true;
            }
            WM_LBUTTONDOWN => {
                let id = hit();
                a.ui.down = id;
                a.ui.focus = 0;
                if id != 0 {
                    SetCapture(hwnd);
                }
                a.animate();
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                a.ui.down = 0;
                a.animate();
                return false;
            }
            WM_KILLFOCUS => {
                a.ui.focus = 0;
            }
            WM_WTSSESSION_CHANGE => {
                if w == WTS_SESSION_LOCK as usize {
                    a.locked = true;
                    a.hide_preview();
                } else if w == WTS_SESSION_UNLOCK as usize {
                    a.locked = false;
                }
            }
            WM_POWERBROADCAST if hwnd == a.main && w == PBT_APMSUSPEND as usize => {
                a.monitor.signal(Kind::Sleep)
            }
            WM_POWERBROADCAST if hwnd == a.main && w == PBT_APMRESUMEAUTOMATIC as usize => {
                a.monitor.signal(Kind::Wake);
                a.restart_link(Request::Auto)
            }
            WM_CLOSE if hwnd == a.main => {
                a.hover(0);
                ShowWindow(a.tutorial, SW_HIDE);
                ShowWindow(hwnd, SW_HIDE);
            }
            WM_CLOSE | WM_KEYDOWN if hwnd == a.tutorial => {
                if msg == WM_CLOSE || matches!(w, 13 | 27 | 32) {
                    a.activate(7);
                }
            }
            WM_KEYDOWN if hwnd == a.popup => {
                match w {
                    13 | 32 if a.can_expand() && l & (1 << 30) == 0 => a.toggle_preview(),
                    13 | 27 | 32 if l & (1 << 30) == 0 => a.dismiss(),
                    38 => a.scroll_preview(-a.px(22)),
                    40 => a.scroll_preview(a.px(22)),
                    33 => a.scroll_preview(-a.preview_page()),
                    34 => a.scroll_preview(a.preview_page()),
                    36 => a.scroll_preview(i32::MIN),
                    35 => a.scroll_preview(i32::MAX),
                    _ => {}
                }
                return true;
            }
            WM_LBUTTONUP if hwnd == a.popup => {
                let id = hit();
                let down = std::mem::take(&mut a.ui.down);
                if down != 0 {
                    ReleaseCapture();
                }
                if down == id {
                    match id {
                        FOLD => a.toggle_preview(),
                        8 => a.dismiss(),
                        OPEN_WECHAT => a.open_wechat(),
                        _ if !a.expanded() => a.dismiss(),
                        _ => {}
                    }
                }
                a.animate();
            }
            WM_CLOSE | WM_RBUTTONUP if hwnd == a.popup => a.dismiss(),
            WM_LBUTTONUP => {
                let id = hit();
                let down = std::mem::take(&mut a.ui.down);
                if down != 0 {
                    ReleaseCapture();
                }
                if id == down {
                    a.activate(id);
                }
                a.animate();
            }
            WM_COMMAND => a.command(w),
            WM_KEYDOWN => match w {
                9 => {
                    a.ui.next_focus(GetKeyState(16) < 0);
                }
                13 | 32 if a.ui.focus != 0 && l & (1 << 30) == 0 => a.activate(a.ui.focus),
                0x1b => a.dismiss(),
                0x70 => {
                    PostMessageW(hwnd, WM_COMMAND, HELP, 0);
                }
                0x5d => {
                    PostMessageW(hwnd, MENU, 0, 0);
                }
                _ => return false,
            },
            WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
                let mut p: POINT = zeroed();
                GetCursorPos(&mut p);
                ScreenToClient(hwnd, &mut p);
                SetCursor(LoadCursorW(
                    null_mut(),
                    if (hwnd == a.popup && !a.expanded()) || a.hit(hwnd, p.x, p.y) != 0 {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    },
                ));
                return true;
            }
            DATA => {
                a.messages();
                a.monitor_changed();
            }
            diagnostics::TICK => {
                a.monitor.poll();
                a.monitor_changed();
            }
            diagnostics::STOPPED => {
                a.monitor.signal(Kind::Stopped);
                a.monitor_changed();
            }
            TRAY if l as u32 == WM_LBUTTONUP => a.command(SHOW),
            TRAY if l as u32 == NIN_BALLOONUSERCLICK && a.monitor.balloon => {
                PostMessageW(hwnd, WM_COMMAND, DETAILS, 0);
            }
            TRAY if l as u32 == NIN_BALLOONUSERCLICK => a.command(updates::ABOUT),
            TRAY if l as u32 == WM_RBUTTONUP => {
                PostMessageW(hwnd, MENU, 1, 0);
            }
            m if m == a.taskbar => a.tray(NIM_ADD),
            _ => return false,
        }
        InvalidateRect(a.main, null(), 0);
        true
    });
    if done {
        if msg == WM_SETCURSOR || msg == WM_ERASEBKGND {
            1
        } else {
            0
        }
    } else {
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let class = wide("PulseBridge.Window.1");
        let title = wide("PulseBridge");
        // Synthetic UI runs never start the BLE supervisor. Keep their single-instance
        // check separate so a test desktop cannot activate the live application.
        let ui_test = std::env::args().any(|a| a == "--ui-test");
        let mutex = if ui_test {
            windows_sys::w!("Local\\PulseBridge.UiTest")
        } else {
            APPLICATION_MUTEX
        };
        let instance = CreateMutexW(null(), 0, mutex);
        if !instance.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(class.as_ptr(), title.as_ptr());
            if !other.is_null() {
                ShowWindow(other, SW_RESTORE);
                SetForegroundWindow(other);
            }
            return;
        }
        let Some(_graphics) = view::Graphics::start() else {
            MessageBoxW(
                null_mut(),
                wide("无法启动 Windows 图形服务").as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
            return;
        };
        let scale = GetDpiForSystem() as f32 / 96.;
        let module = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let style = WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: (W as f32 * scale).round() as i32,
            bottom: (H as f32 * scale).round() as i32,
        };
        AdjustWindowRect(&mut rect, style, 0);
        let mut work: RECT = zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
            work.right = GetSystemMetrics(SM_CXSCREEN);
            work.bottom = GetSystemMetrics(SM_CYSCREEN);
        }
        let width = (rect.right - rect.left).min(work.right - work.left);
        let height = (rect.bottom - rect.top).min(work.bottom - work.top);
        let main = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        let popup = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class.as_ptr(),
            wide("PulseBridge Preview").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        let tutorial = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("PulseBridge · 使用教程").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            main,
            null_mut(),
            module,
            null(),
        );
        if main.is_null() || popup.is_null() || tutorial.is_null() {
            MessageBoxW(
                null_mut(),
                wide("无法创建桌面窗口").as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
            return;
        }
        for hwnd in [main, tutorial] {
            view::round_window(hwnd);
        }
        let control = Arc::new(Control::default());
        let (tx, rx) = mpsc::sync_channel(512);
        let paused = !ui_test && connection::load("popups.txt").as_deref() == Some("off");
        let Some(ui) = Visuals::new(paused, ui_test) else {
            MessageBoxW(
                main,
                wide("无法加载应用图标").as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
            return;
        };
        ui.install_logo(main);
        let a = App {
            main,
            popup,
            tutorial,
            scale,
            ui,
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            control: control.clone(),
            rx,
            status: Status::Connecting,
            phone: String::new(),
            active_id: String::new(),
            hint: "正在寻找手机".into(),
            detail: String::new(),
            phones: vec![],
            media: None,
            pairing: false,
            paused,
            ui_test,
            locked: false,
            save_failed: false,
            content: None,
            apps: apps::Rules::load(ui_test),
            updates: updates::Updates::load(ui_test),
            monitor: Monitor::start(main, ui_test),
        };
        a.tray(NIM_ADD);
        APP.with(|cell| *cell.borrow_mut() = Some(a));
        WTSRegisterSessionNotification(main, NOTIFY_FOR_THIS_SESSION);
        ShowWindow(main, SW_SHOW);
        let hwnd = main as usize;
        if ui_test {
            if std::env::args().any(|a| a == "--offline") {
                tx.send((
                    0,
                    Message::Offline(format!("点击左侧「+」{PAIR_LABEL}"), String::new()),
                ))
                .unwrap();
            } else {
                let phone = Phone {
                    id: "demo".into(),
                    name: "iPhone".into(),
                };
                let mut list = vec![phone.clone()];
                if std::env::args().any(|a| a == "--multiple") {
                    list.extend((2..=8).map(|i| Phone {
                        id: format!("demo-{i}"),
                        name: format!("iPhone {i}"),
                    }));
                }
                tx.send((0, Message::Devices(list))).unwrap();
                tx.send((0, Message::Bluetooth(phone))).unwrap();
                tx.send((0, Message::Rx(Update::Ready("模拟测试".into()))))
                    .unwrap();
            }
            SendMessageW(main, DATA, 0, 0);
        } else {
            let control = control.clone();
            thread::spawn(move || {
                let _guard = diagnostics::ThreadExit(hwnd);
                connection::supervise(hwnd, control, tx)
            });
            SetTimer(main, updates::TIMER, 86_400_000, None);
            PostMessageW(main, WM_TIMER, updates::TIMER, 0);
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            // If the Windows message queue was full, PostMessageW could not
            // wake us. Drain the pending state as soon as dispatch resumes.
            if control.media_pending() {
                SendMessageW(main, DATA, 0, 0);
            }
        }
        WTSUnRegisterSessionNotification(main);
        let mut app = APP.with(|cell| cell.borrow_mut().take());
        if let Some(a) = app.as_mut() {
            a.monitor.finish();
        }
        DestroyWindow(tutorial);
        DestroyWindow(popup);
        DestroyWindow(main);
        drop(app);
    }
}
