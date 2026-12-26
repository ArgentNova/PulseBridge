use super::*;
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::mpsc::RecvTimeoutError,
};
use windows_sys::Win32::System::{
    Diagnostics::ToolHelp::*, ProcessStatus::*, Registry::*, Threading::*,
};

const FILE: &str = "diagnostics-v1.json";
const LIMIT: usize = 2 * 1024 * 1024;
fn read(path: &Path) -> io::Result<Store> {
    let mut bytes = vec![];
    fs::File::open(path)?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data: Store = serde_json::from_slice(&bytes)?;
    if data.events.len() > 256 || data.series.len() > 2016 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    data = data.snapshot();
    Ok(data)
}
pub(super) fn load() -> (Store, bool) {
    match connection::setting(FILE)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
        .and_then(|p| read(&p))
    {
        Ok(d) => (d, false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Store::default(), false),
        _ => {
            let mut d = Store::default();
            d.settings.off = true;
            (d, true)
        }
    }
}
fn write(data: &Store) -> io::Result<()> {
    let bytes = serde_json::to_string(data)?;
    if bytes.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let result = connection::store(FILE, &bytes);
    if result.is_err() {
        if let Some(path) = connection::setting(FILE) {
            let _ = fs::remove_file(path.with_extension("tmp"));
        }
    }
    result
}

fn threads() -> Option<u32> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..zeroed()
        };
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 && entry.th32ProcessID != GetCurrentProcessId() {
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
        (ok != 0).then_some(entry.cntThreads)
    }
}
fn sample(prev: &mut Option<(Instant, u64)>) -> Option<Usage> {
    unsafe {
        let p = GetCurrentProcess();
        let mut handles = 0;
        let mut mem: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        let mut io: IO_COUNTERS = zeroed();
        let mut times = [FILETIME::default(); 4];
        if GetProcessMemoryInfo(
            p,
            (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ) == 0
            || GetProcessHandleCount(p, &mut handles) == 0
            || GetProcessIoCounters(p, &mut io) == 0
            || GetProcessTimes(
                p,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            ) == 0
        {
            return None;
        }
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        let total = ticks(times[2]) + ticks(times[3]);
        let at = Instant::now();
        let cpu = prev.replace((at, total)).and_then(|(last, n)| {
            let seconds = at.duration_since(last).as_secs_f64();
            let cores = thread::available_parallelism().ok()?.get() as f64;
            (1.0..90.)
                .contains(&seconds)
                .then(|| (total.saturating_sub(n) as f64 / 100_000. / seconds / cores).min(100.))
        });
        Some(Usage {
            cpu,
            private_mb: mem.PrivateUsage as f64 / 1048576.,
            working_mb: mem.WorkingSetSize as f64 / 1048576.,
            handles,
            threads: threads(),
            gdi: GetGuiResources(p, GR_GDIOBJECTS),
            user: GetGuiResources(p, GR_USEROBJECTS),
            read_bytes: io.ReadTransferCount,
            write_bytes: io.WriteTransferCount,
        })
    }
}

enum Reply {
    Saved(bool),
    Sample(u64, Option<Usage>),
}
struct Job(Store, u64, bool);
pub(super) struct Worker {
    tx: mpsc::SyncSender<Job>,
    rx: Receiver<Reply>,
    done: Receiver<()>,
}
impl Worker {
    pub(super) fn new(hwnd: HWND) -> Option<Self> {
        let hwnd = hwnd as usize;
        let (tx, requests) = mpsc::sync_channel::<Job>(2);
        let (answers, rx) = mpsc::channel();
        let (exit, done) = mpsc::channel();
        thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || {
                let reply = |value| {
                    if answers.send(value).is_ok() {
                        unsafe {
                            PostMessageW(hwnd as HWND, TICK, 0, 0);
                        }
                    }
                };
                let mut prev = None;
                let mut active = None;
                let mut due = Instant::now();
                loop {
                    let result = if active.is_some() {
                        requests.recv_timeout(due.saturating_duration_since(Instant::now()))
                    } else {
                        requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    match result {
                        Ok(Job(data, epoch, last)) => {
                            let enabled = (!data.settings.off).then_some(epoch);
                            if enabled != active {
                                prev = None;
                                due = Instant::now();
                                active = enabled;
                            }
                            let ok = write(&data).is_ok();
                            if last {
                                break;
                            }
                            reply(Reply::Saved(ok));
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            if let Some(epoch) = active {
                                reply(Reply::Sample(epoch, sample(&mut prev)));
                            }
                            due = Instant::now() + Duration::from_secs(60);
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                let _ = exit.send(());
            })
            .ok()?;
        Some(Self { tx, rx, done })
    }
    pub(super) fn send(&self, data: Store, epoch: u64) -> bool {
        self.tx.try_send(Job(data, epoch, false)).is_ok()
    }
    pub(super) fn close(self, data: Store) {
        let _ = self.tx.send(Job(data, 0, true));
        let _ = self.done.recv_timeout(Duration::from_secs(2));
    }
}
impl Monitor {
    pub fn poll(&mut self) {
        while let Some(reply) = self.io.as_ref().and_then(|io| io.rx.try_recv().ok()) {
            match reply {
                Reply::Saved(ok) => {
                    self.failed = !ok;
                    if self.dirty {
                        self.flush();
                    }
                }
                Reply::Sample(epoch, usage) if epoch == self.generation && !self.off() => {
                    self.store.prune(now());
                    if let Some(u) = usage {
                        let growing = self.stats.growing;
                        self.stats.sample(u);
                        if self.stats.growing && !growing {
                            self.store.event(Kind::Growth, None);
                        }
                        self.store.bucket().usage = Some(u);
                    } else {
                        self.stats.missed += 1;
                    }
                    self.ticks += 1;
                    if self.ticks > 1
                        && (self.ticks - 1).is_multiple_of(5)
                        && self.store.settings.keep != Keep::Session
                    {
                        self.flush();
                    }
                }
                _ => {}
            }
        }
    }
    pub fn alert_due(&mut self, at: Instant) -> bool {
        if self.off()
            || self.store.settings.quiet
            || !self.stats.stopped
            || self
                .stats
                .alerted
                .is_some_and(|t| at.saturating_duration_since(t) < Duration::from_secs(3600))
        {
            return false;
        }
        self.stats.alerted = Some(at);
        true
    }
}
impl App {
    pub unsafe fn monitor_changed(&mut self) {
        let mut state = 0;
        if !self.ui_test
            && !self.paused
            && !self.locked
            && self.monitor.stats.stopped
            && SHQueryUserNotificationState(&mut state) >= 0
            && state == QUNS_ACCEPTS_NOTIFICATIONS
            && self.monitor.alert_due(Instant::now())
        {
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.main;
            n.uID = 1;
            n.uFlags = NIF_INFO;
            n.dwInfoFlags = NIIF_WARNING | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
            let title = wide("PulseBridge · 连接任务已停止");
            let body = wide("请查看运行监控与诊断，保存报告后重新打开程序。");
            n.szInfoTitle[..title.len()].copy_from_slice(&title);
            n.szInfo[..body.len()].copy_from_slice(&body);
            self.monitor.balloon = Shell_NotifyIconW(NIM_MODIFY, &n) != 0;
        }
        let h = self.monitor.window.hwnd;
        if !h.is_null() {
            PostMessageW(h, window::REFRESH_TITLE, 0, 0);
            InvalidateRect(h, null(), 0);
        }
    }
}

pub(super) fn dark() -> bool {
    unsafe {
        let mut value = 1u32;
        let mut size = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        ) == 0
            && value == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_sample() {
        let mut prev = None;
        let u = sample(&mut prev).unwrap();
        assert!(u.cpu.is_none() && u.handles > 0 && u.private_mb > 0.);
    }
    #[test]
    fn corrupt_and_oversize() {
        let p = std::env::temp_dir().join(format!("pb-diag-{}-test.json", std::process::id()));
        fs::write(&p, "{").unwrap();
        assert!(read(&p).is_err());
        fs::write(&p, vec![32; LIMIT + 1]).unwrap();
        assert!(read(&p).is_err());
        fs::remove_file(p).unwrap();
    }
}
