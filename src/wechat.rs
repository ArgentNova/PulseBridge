//! Local Windows client only. No notification data crosses this boundary.
use crate::wide;
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::size_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
    process::{Child, Command},
    ptr::{null, null_mut},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Cryptography::*, WinTrust::*},
    Storage::FileSystem::*,
    System::{
        Diagnostics::ToolHelp::*, Registry::*, RemoteDesktop::ProcessIdToSessionId, Threading::*,
    },
    UI::{
        HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Missing,
    Failed,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Missing => "未找到电脑版微信",
            Self::Failed => "无法打开电脑版微信",
        }
    }
}
use Error::Failed;

pub struct Request {
    result: mpsc::Receiver<Result<(), Error>>,
    _active: Arc<()>,
    started: Instant,
}
impl Request {
    pub fn start() -> io::Result<Self> {
        let (tx, result) = mpsc::channel();
        let active = Arc::new(());
        let owner = Arc::downgrade(&active);
        thread::Builder::new().spawn(move || {
            let _ = tx.send(open(|| owner.strong_count() != 0));
        })?;
        Ok(Self {
            result,
            _active: active,
            started: Instant::now(),
        })
    }
    pub fn poll(&self) -> Option<Result<(), Error>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) if self.started.elapsed() < Duration::from_secs(10) => {
                None
            }
            Err(_) => Some(Err(Failed)),
        }
    }
}

fn open(active: impl Fn() -> bool) -> Result<(), Error> {
    open_with(
        processes,
        || installed(candidates()),
        |pids| activate(pids, &active),
        |(path, _file)| {
            if !active() {
                return Err(Failed);
            }
            let mut child = Command::new(&path)
                .current_dir(path.parent().ok_or(Failed)?)
                .spawn()
                .map_err(|_| Failed)?;
            drop(_file);
            // A launcher can exit before the actual client creates its window.
            let start = Instant::now();
            let target = wait_window(
                || active() && start.elapsed() < Duration::from_secs(8),
                || {
                    thread::sleep(Duration::from_millis(150));
                    let exited = child.try_wait().map_err(|_| Failed)?.is_some();
                    let pids = processes()?;
                    Ok(window(&pids).ok().filter(|&(hwnd, pid)| {
                        (!exited || pid != child.id()) && unsafe { IsWindowVisible(hwnd) != 0 }
                    }))
                },
            )?;
            focus(target, &active)
        },
    )
}

fn wait_window<T: Copy + Eq>(
    mut active: impl FnMut() -> bool,
    mut observe: impl FnMut() -> Result<Option<T>, Error>,
) -> Result<T, Error> {
    let mut previous = None;
    while active() {
        let current = observe()?;
        if let Some(target) = current {
            if previous == current {
                return Ok(target);
            }
        }
        previous = current;
    }
    Err(Failed)
}

fn open_with<T>(
    mut processes: impl FnMut() -> Result<Vec<u32>, Error>,
    locate: impl FnOnce() -> Result<T, Error>,
    activate: impl FnOnce(&[u32]) -> Result<(), Error>,
    launch: impl FnOnce(T) -> Result<(), Error>,
) -> Result<(), Error> {
    let pids = processes()?;
    if !pids.is_empty() {
        return activate(&pids);
    }
    let client = locate()?;
    // Verification can take time. Recheck before creating a process.
    let pids = processes()?;
    if !pids.is_empty() {
        return activate(&pids);
    }
    launch(client)
}

fn client_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("Weixin.exe") || name.eq_ignore_ascii_case("WeChat.exe")
}
fn processes() -> Result<Vec<u32>, Error> {
    unsafe {
        let mut session = 0;
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut session) == 0 {
            return Err(Failed);
        }
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Err(Failed);
        }
        let mut pids = Vec::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let name = &entry.szExeFile;
            let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            if len == "Weixin.exe".len() && client_name(&String::from_utf16_lossy(&name[..len])) {
                let mut id = 0;
                if ProcessIdToSessionId(entry.th32ProcessID, &mut id) != 0 && id == session {
                    pids.push(entry.th32ProcessID);
                }
            }
            ok = Process32NextW(snap, &mut entry);
        }
        let complete = GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snap);
        complete.then_some(pids).ok_or(Failed)
    }
}

fn image(pid: u32) -> Result<PathBuf, Error> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(Failed);
        }
        let mut buf = vec![0u16; 32768];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if ok == 0 {
            return Err(Failed);
        }
        Ok(OsString::from_wide(&buf[..size as usize]).into())
    }
}

type Rank = (bool, bool, i64);
struct Search<'a> {
    pids: &'a [u32],
    best: Option<(Rank, HWND, u32)>,
}
fn rank(
    class: &str,
    title: &str,
    visible: bool,
    width: i32,
    height: i32,
    dpi: u32,
) -> Option<Rank> {
    let classic = matches!(class, "WeChatMainWndForPC" | "WeChatLoginWndForPC");
    // Qt also creates a blank Weixin window (~174 x 198 DIPs). Never show it,
    // even if it is the only candidate or was made visible by a prior version.
    let min_side = 220 * i64::from(dpi.max(96));
    let qt = class.starts_with("Qt")
        && class.ends_with("QWindowIcon")
        && i64::from(width.min(height)) * 96 >= min_side
        && matches!(
            title,
            "微信" | "微信登录" | "Weixin" | "WeChat" | "WeChat Login"
        );
    (classic || qt).then_some((visible, classic, i64::from(width) * i64::from(height)))
}
unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> windows_sys::core::BOOL {
    let search = &mut *(data as *mut Search<'_>);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if !search.pids.contains(&pid)
        || IsWindowEnabled(hwnd) == 0
        || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0
        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        || GetWindowPlacement(hwnd, &mut placement) == 0
    {
        return 1;
    }
    let mut class = [0; 128];
    let mut title = [0; 32];
    let nc = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
    let nt = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) as usize;
    // Compare restored sizes even when the main window is minimized.
    let rect = placement.rcNormalPosition;
    if let Some(score) = rank(
        &String::from_utf16_lossy(&class[..nc]),
        &String::from_utf16_lossy(&title[..nt]),
        IsWindowVisible(hwnd) != 0,
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
        GetDpiForWindow(hwnd),
    ) {
        if search.best.is_none_or(|(best, ..)| score > best) {
            search.best = Some((score, hwnd, pid));
        }
    }
    1
}
fn window(pids: &[u32]) -> Result<(HWND, u32), Error> {
    let mut search = Search { pids, best: None };
    unsafe {
        if EnumWindows(Some(visit), (&mut search as *mut Search<'_>) as LPARAM) == 0 {
            return Err(Failed);
        }
    }
    search.best.map(|(_, hwnd, pid)| (hwnd, pid)).ok_or(Failed)
}
fn activate(pids: &[u32], active: impl Fn() -> bool) -> Result<(), Error> {
    let start = Instant::now();
    let mut target = window(pids);
    while target.is_err() && active() && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(150));
        target = window(&processes()?);
    }
    focus(target?, active)
}
fn wake_command(path: &Path) -> Result<Command, Error> {
    if !path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("Weixin.exe"))
    {
        return Err(Failed);
    }
    // Use only the verified executable; never dispatch through a URI handler.
    let mut command = Command::new(path);
    command
        .current_dir(path.parent().ok_or(Failed)?)
        .arg("weixin://");
    Ok(command)
}

// Retain an unfinished handoff across cancellation or timeout. Never launch
// another helper while this one is alive, and never terminate a user's client.
static HANDOFF: Mutex<Option<Child>> = Mutex::new(None);

fn handoff_done(child: &mut Option<Child>) -> Result<bool, Error> {
    if let Some(running) = child {
        // Weixin 4.2.1.11 also exits non-zero on a successful handoff.
        if running.try_wait().map_err(|_| Failed)?.is_none() {
            return Ok(false);
        }
        *child = None;
    }
    Ok(true)
}

fn focus((hwnd, pid): (HWND, u32), active: impl Fn() -> bool) -> Result<(), Error> {
    let path = image(pid)?;
    let _file = verified(&path).map_err(|_| Failed)?;
    unsafe {
        let current = || {
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, &mut owner);
            owner == pid && active()
        };
        let mut helper = HANDOFF.try_lock().map_err(|_| Failed)?;
        if !current() || !handoff_done(&mut helper)? {
            return Err(Failed);
        }
        let ready =
            || IsIconic(hwnd) == 0 && IsWindowVisible(hwnd) != 0 && IsWindowEnabled(hwnd) != 0;
        if !ready() {
            let hidden = IsWindowVisible(hwnd) == 0;
            if hidden
                && path
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Weixin.exe"))
            {
                // Weixin restores its own Qt state. Forcing the HWND visible breaks dragging.
                let mut command = wake_command(&path)?;
                if !current() || IsWindowVisible(hwnd) != 0 {
                    return Err(Failed);
                }
                *helper = Some(command.spawn().map_err(|_| Failed)?);
            } else if (!hidden && IsIconic(hwnd) == 0) || ShowWindowAsync(hwnd, SW_RESTORE) == 0 {
                return Err(Failed);
            }
            let start = Instant::now();
            loop {
                if !current() || start.elapsed() >= Duration::from_secs(2) {
                    return Err(Failed);
                }
                if handoff_done(&mut helper)? && ready() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        if !current() || !ready() {
            return Err(Failed);
        }
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
        }
        let start = Instant::now();
        while current() && ready() && start.elapsed() < Duration::from_millis(500) {
            if GetForegroundWindow() == hwnd {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(Failed)
    }
}

fn registry(root: HKEY, key: &str, value: &str, view: u32) -> Result<PathBuf, Error> {
    let mut buf = vec![0u16; 32768];
    let mut bytes = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | view,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match ok {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Err(Error::Missing),
        _ => return Err(Failed),
    }
    let n = buf.iter().position(|&c| c == 0).ok_or(Failed)?;
    let s = String::from_utf16(&buf[..n]).map_err(|_| Failed)?;
    Ok(s.trim_matches('"').into())
}
fn candidates() -> Vec<Result<PathBuf, Error>> {
    let mut paths = Vec::new();
    for name in ["Weixin", "WeChat"] {
        let exe = format!("{name}.exe");
        let key = format!(r"Software\Tencent\{name}");
        let app = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
                paths.push(registry(root, &key, "InstallPath", view).map(|dir| dir.join(&exe)));
                paths.push(registry(root, &app, "", view));
            }
        }
        for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(dir) = std::env::var_os(root) {
                paths.push(Ok(PathBuf::from(dir).join("Tencent").join(name).join(&exe)));
            }
        }
    }
    paths
}
fn installed(paths: Vec<Result<PathBuf, Error>>) -> Result<(PathBuf, File), Error> {
    let mut error = Error::Missing;
    for path in paths {
        match path.and_then(|p| verified(&p).map(|f| (p, f))) {
            Ok(client) => return Ok(client),
            Err(Failed) => error = Failed,
            Err(Error::Missing) => {}
        }
    }
    Err(error)
}

fn verified(path: &Path) -> Result<File, Error> {
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(client_name)
    {
        return Err(Error::Missing);
    }
    // Keep the file open without write/delete sharing through process creation.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                Error::Missing
            } else {
                Failed
            }
        })?;
    let name = wide(path.to_str().ok_or(Failed)?);
    unsafe {
        if signed_by_tencent(&name, &file) && client_product(&name) {
            return Ok(file);
        }
    }
    Err(Failed)
}

unsafe fn signed_by_tencent(path: &[u16], file: &File) -> bool {
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: file.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let ok = WinVerifyTrust(
        INVALID_HANDLE_VALUE,
        &mut action,
        (&mut data as *mut WINTRUST_DATA).cast(),
    ) == 0
        && publisher(data.hWVTStateData);
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(
        INVALID_HANDLE_VALUE,
        &mut action,
        (&mut data as *mut WINTRUST_DATA).cast(),
    );
    ok
}
unsafe fn publisher(state: HANDLE) -> bool {
    let provider = WTHelperProvDataFromStateData(state);
    if provider.is_null() {
        return false;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if signer.is_null() {
        return false;
    }
    let Some(cert) = WTHelperGetProvCertFromChain(signer, 0).as_ref() else {
        return false;
    };
    let mut buf = [0u16; 256];
    let n = CertGetNameStringW(
        cert.pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        null(),
        buf.as_mut_ptr(),
        buf.len() as u32,
    ) as usize;
    n > 1
        && matches!(
            String::from_utf16_lossy(&buf[..n - 1]).as_str(),
            "Tencent Technology (Shenzhen) Company Limited"
                | "Shenzhen Tencent Computer Systems Company Limited"
        )
}

unsafe fn client_product(path: &[u16]) -> bool {
    let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
    if size == 0 || size > 1024 * 1024 {
        return false;
    }
    let mut bytes = vec![0u32; size.div_ceil(4) as usize];
    let block = bytes.as_mut_ptr().cast();
    if GetFileVersionInfoW(path.as_ptr(), 0, size, block) == 0 {
        return false;
    }
    let mut ptr = null_mut();
    let mut len = 0;
    if VerQueryValueW(
        block,
        wide(r"\VarFileInfo\Translation").as_ptr(),
        &mut ptr,
        &mut len,
    ) == 0
        || len < 4
    {
        return false;
    }
    let lang = ptr.cast::<u16>();
    let key = wide(&format!(
        r"\StringFileInfo\{:04x}{:04x}\ProductName",
        *lang,
        *lang.add(1)
    ));
    if VerQueryValueW(block, key.as_ptr(), &mut ptr, &mut len) == 0 || !(2..=64).contains(&len) {
        return false;
    }
    let name = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize - 1);
    matches!(
        String::from_utf16_lossy(name).as_str(),
        "微信" | "WeChat" | "Weixin" | "WeChat for Windows"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_start_waits_for_stable_main_or_login_and_allows_handoff() {
        let run = |events: &[Option<u32>]| {
            let mut steps = 0..events.len();
            let mut iter = events.iter().copied();
            wait_window(|| steps.next().is_some(), || Ok(iter.next().unwrap()))
        };
        assert_eq!(run(&[None, None]), Err(Failed));
        assert_eq!(run(&[Some(1), None]), Err(Failed));
        assert_eq!(run(&[None, Some(1), Some(1)]), Ok(1));
        assert_eq!(run(&[Some(1), None, Some(2), Some(2)]), Ok(2));
    }

    #[test]
    fn handoff_waits_for_exit_even_with_nonzero_status() {
        use std::process::Stdio;
        let mut helper = Some(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "wechat::tests::handoff_child"])
                .env("PB_TEST_HANDOFF", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        assert_eq!(handoff_done(&mut helper), Ok(false));
        let status = helper.as_mut().unwrap().wait().unwrap();
        assert_eq!(status.code(), Some(7));
        assert_eq!(handoff_done(&mut helper), Ok(true));
        assert!(helper.is_none());
    }

    #[test]
    fn handoff_child() {
        if std::env::var_os("PB_TEST_HANDOFF").is_some() {
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(7);
        }
    }

    #[test]
    fn hidden_client_uses_only_fixed_empty_uri() {
        let path = Path::new(r"C:\Program Files\Tencent\Weixin.exe");
        let cmd = wake_command(path).unwrap();
        assert_eq!(cmd.get_program(), path);
        assert_eq!(cmd.get_current_dir(), path.parent());
        assert!(cmd.get_args().eq(["weixin://"]));
        assert!(wake_command(Path::new(r"C:\Other.exe")).is_err());
    }

    #[test]
    fn running_never_cold_starts_even_on_switch_failure() {
        for outcome in [Ok(()), Err(Failed)] {
            let result = open_with(
                || Ok(vec![42]),
                || panic!("unexpected lookup"),
                |pids| {
                    assert_eq!(pids, [42]);
                    outcome
                },
                |_: ()| panic!("second instance"),
            );
            assert_eq!(result, outcome);
        }
        let mut snapshots = [vec![], vec![42]].into_iter();
        assert_eq!(
            open_with(
                || Ok(snapshots.next().unwrap()),
                || Ok(()),
                |_| Ok(()),
                |_| panic!("started during verification")
            ),
            Ok(())
        );
    }

    #[test]
    fn only_launch_when_found_and_still_stopped() {
        for outcome in [Ok(()), Err(Failed)] {
            assert_eq!(
                open_with(
                    || Ok(vec![]),
                    || Ok(()),
                    |_| panic!("no window"),
                    |_| outcome
                ),
                outcome
            );
        }
        assert_eq!(
            open_with(
                || Ok(vec![]),
                || Err(Error::Missing),
                |_| panic!("no window"),
                |_: ()| panic!("no client")
            ),
            Err(Error::Missing)
        );
    }

    #[test]
    fn main_or_login_only() {
        assert!(rank("WeChatMainWndForPC", "", false, 800, 600, 96).is_some());
        assert!(rank("WeChatLoginWndForPC", "", true, 280, 380, 96).is_some());
        let qt = "Qt51514QWindowIcon";
        let main = rank(qt, "微信", false, 963, 926, 120);
        let login = rank(qt, "Weixin", true, 350, 475, 120);
        assert!(main.is_some() && login > main);
        assert!(rank(qt, "other", true, 900, 900, 96).is_none());
        assert!(rank(
            "Qt51514WxTrayIconMessageWindowClass",
            "微信",
            true,
            1920,
            1010,
            120
        )
        .is_none());
    }

    #[test]
    fn blank_weixin_helper_never_wins_even_when_visible_or_alone() {
        for (w, h, dpi) in [
            (174, 198, 96),
            (218, 247, 120),
            (348, 396, 192),
            (300, 32, 96),
        ] {
            for visible in [true, false] {
                assert_eq!(
                    rank("Qt51514QWindowIcon", "Weixin", visible, w, h, dpi),
                    None
                );
            }
        }
    }

    #[test]
    fn no_arbitrary_executable_or_arguments() {
        assert!(client_name("WECHAT.EXE") && client_name("Weixin.exe"));
        assert!(!client_name("WeChatAppEx.exe"));
        let paths = [
            "WeChat.exe",
            r"\\server\app\Weixin.exe",
            r"C:\app\WeChat.exe --open",
            r"C:\app\other.exe",
        ];
        assert_eq!(
            installed(paths.map(|p| Ok(PathBuf::from(p))).into()).unwrap_err(),
            Error::Missing
        );
        assert_eq!(
            installed(vec![Err(Failed), Err(Error::Missing)]).unwrap_err(),
            Failed
        );
        assert_eq!(Error::Missing.message(), "未找到电脑版微信");
        assert_eq!(Failed.message(), "无法打开电脑版微信");
    }

    #[test]
    #[ignore = "requires a running, installed Windows client; never activates it"]
    fn passive_client_discovery() {
        let (_, pid) = window(&processes().unwrap()).unwrap();
        assert!(
            verified(&image(pid).unwrap()).is_ok(),
            "running client verification"
        );
        assert!(
            installed(candidates()).is_ok(),
            "installed client verification"
        );
    }
}
