//! Updates run independently of the BLE worker and never start a downloaded program.
mod github;
use super::*;
use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

const DAY: u64 = 86_400;
const FILE: &str = "updates.txt";
const REPO: &str = "https://github.com/ArgentNova/PulseBridge/releases";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const READY: u32 = WM_APP + 6;
pub const TIMER: usize = 3;
// Dashboard rows reserve 31..=93. Tray device commands start at 100.
pub const ABOUT: usize = 94;
pub const CHECK: usize = 95;
pub const AUTO: usize = 96;
pub const OPEN: usize = 97;
pub const LATER: usize = 98;
pub const SKIP: usize = 99;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);
impl Version {
    // Only the locally built binary can have a prerelease suffix. Remote tags
    // must still pass the strict numeric parser below.
    fn current() -> Self {
        Self::parse(concat!(
            env!("CARGO_PKG_VERSION_MAJOR"),
            ".",
            env!("CARGO_PKG_VERSION_MINOR"),
            ".",
            env!("CARGO_PKG_VERSION_PATCH")
        ))
        .unwrap()
    }
    fn newer_than(self, local: Self, prerelease: bool) -> bool {
        self > local || (prerelease && self == local)
    }
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut numbers = [0; 3];
        for n in &mut numbers {
            let part = parts.next()?;
            if (part.len() > 1 && part.starts_with('0'))
                || !part.bytes().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            *n = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(numbers))
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "v{a}.{b}.{c}")
    }
}

pub struct Release {
    pub version: Version,
    pub kib: u64,
    pub notes: Vec<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, PartialEq)]
struct Preferences {
    auto: bool,
    skipped: Option<Version>,
    later: Option<Version>,
    until: u64,
    notified: Option<Version>,
    last: u64,
}
impl Preferences {
    fn read(text: &str) -> Self {
        let mut lines = text.lines();
        let mut next = || lines.next().unwrap_or_default();
        let version = |s: &str| s.strip_prefix('v').and_then(Version::parse);
        Self {
            auto: next() != "off",
            skipped: version(next()),
            later: version(next()),
            until: next().parse().unwrap_or(0),
            notified: version(next()),
            last: next().parse().unwrap_or(0),
        }
    }
    fn encode(&self) -> String {
        let tag = |v: Option<Version>| v.map(|v| v.to_string()).unwrap_or_default();
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            if self.auto { "on" } else { "off" },
            tag(self.skipped),
            tag(self.later),
            self.until,
            tag(self.notified),
            self.last
        )
    }
    fn hidden(&self, v: Version, t: u64) -> bool {
        self.skipped == Some(v) || (self.later == Some(v) && t < self.until)
    }
    fn notify(&mut self, v: Version, t: u64) -> bool {
        if !self.auto
            || self.hidden(v, t)
            || (self.notified == Some(v) && t >= self.last && t - self.last < DAY)
        {
            return false;
        }
        self.notified = Some(v);
        self.last = t;
        true
    }
}

struct Pending {
    rx: Receiver<Option<Release>>,
    manual: bool,
}
pub struct Updates {
    prefs: Preferences,
    pending: Option<Pending>,
    available: Option<Release>,
    pub status: &'static str,
    pub save_error: bool,
}
impl Updates {
    pub fn load(test: bool) -> Self {
        let text = if test { None } else { connection::load(FILE) };
        Self {
            prefs: Preferences::read(&text.unwrap_or_default()),
            pending: None,
            available: None,
            status: "尚未检查更新",
            save_error: false,
        }
    }
    pub fn auto(&self) -> bool {
        self.prefs.auto
    }
    pub fn checking(&self) -> bool {
        self.pending.is_some()
    }
    pub fn release(&self) -> Option<&Release> {
        self.available.as_ref()
    }
    #[cfg(test)]
    pub(crate) fn set_test_release(&mut self) {
        self.available = Some(Release {
            version: Version([99, 0, 0]),
            kib: 812,
            notes: vec!["测试更新内容".into(); 3],
        });
    }
    fn save(&mut self, test: bool) {
        self.save_error = !test && connection::store(FILE, &self.prefs.encode()).is_err();
    }
    fn start(&mut self, hwnd: HWND, manual: bool, test: bool) {
        if !manual && !self.auto() {
            return;
        }
        if let Some(job) = &mut self.pending {
            job.manual |= manual;
            return;
        }
        let (tx, rx) = mpsc::channel();
        let window = hwnd as usize;
        let worker = thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let result = if test {
                    if std::env::args().any(|a| a == "--update-failed") {
                        None
                    } else {
                        let mut version = Version::current();
                        if std::env::args().any(|a| a == "--update-available") {
                            version.0[2] += 1;
                        } else if !env!("CARGO_PKG_VERSION_PRE").is_empty() {
                            // Simulate no newer stable release for a development build.
                            version = Version([0, 0, 0]);
                        }
                        Some(Release {
                            version,
                            kib: 812,
                            notes: vec![
                                "优化蓝牙断开后的自动重连".into(),
                                "改进长消息的滚动阅读体验".into(),
                                "修复高分屏下的图标显示问题".into(),
                            ],
                        })
                    }
                } else {
                    github::latest()
                };
                if tx.send(result).is_ok() {
                    unsafe {
                        PostMessageW(window as HWND, READY, 0, 0);
                    }
                }
            });
        if worker.is_ok() {
            self.pending = Some(Pending { rx, manual });
            self.status = "正在检查更新…";
        } else {
            self.status = "无法启动检查，请稍后重试";
        }
    }
    fn finish(&mut self, test: bool) -> bool {
        let Some(job) = &self.pending else {
            return false;
        };
        let manual = job.manual;
        let Ok(result) = job.rx.try_recv() else {
            return false;
        };
        self.pending = None;
        if !manual && !self.auto() {
            self.status = "自动检查已关闭";
            return false;
        }
        let Some(release) = result else {
            self.status = "未能获取版本信息，请检查网络或稍后重试";
            return false;
        };
        self.available = None;
        let v = release.version;
        if !v.newer_than(
            Version::current(),
            !env!("CARGO_PKG_VERSION_PRE").is_empty(),
        ) {
            self.status = "当前已是最新版本";
            return false;
        }
        let t = now();
        if !manual && self.prefs.hidden(v, t) {
            self.status = if self.prefs.skipped == Some(v) {
                "已跳过此版本，可手动检查"
            } else {
                "已暂缓提醒，可手动检查"
            };
            return false;
        }
        self.available = Some(release);
        self.status = "发现新版本";
        let notify = !manual && self.prefs.notify(v, t);
        if notify {
            self.save(test);
        }
        notify
    }
    fn defer(&mut self, skip: bool, test: bool) {
        let Some(r) = self.available.take() else {
            return;
        };
        if skip {
            self.prefs.skipped = Some(r.version);
            self.status = "已跳过此版本，可手动检查";
        } else {
            self.prefs.skipped = None;
            self.prefs.later = Some(r.version);
            self.prefs.until = now() + DAY;
            self.status = "已暂缓提醒 24 小时";
        }
        self.save(test);
    }
}

impl App {
    pub unsafe fn check_updates(&mut self, manual: bool) {
        self.updates.start(self.main, manual, self.ui_test);
    }
    pub unsafe fn update_ready(&mut self) {
        let notify = self.updates.finish(self.ui_test);
        self.tray(NIM_MODIFY);
        if notify && !self.locked && !self.ui_test {
            self.monitor.balloon = false;
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.main;
            n.uID = 1;
            n.uFlags = NIF_INFO;
            n.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
            let title = wide("PulseBridge · 发现新版本");
            let body = wide(&format!(
                "{} 已发布。点击查看更新内容和下载方式。",
                self.updates.release().unwrap().version
            ));
            n.szInfoTitle[..title.len()].copy_from_slice(&title);
            n.szInfo[..body.len()].copy_from_slice(&body);
            Shell_NotifyIconW(NIM_MODIFY, &n);
        }
    }
    pub unsafe fn update_action(&mut self, id: usize) {
        match id {
            ABOUT => {
                self.ui.page = ABOUT;
                self.ui.offset = 0;
            }
            CHECK => self.check_updates(true),
            AUTO => {
                self.updates.prefs.auto = !self.updates.auto();
                self.updates.save(self.ui_test);
                if self.updates.auto() {
                    self.check_updates(false);
                }
            }
            SKIP | LATER => {
                self.updates.defer(id == SKIP, self.ui_test);
                self.tray(NIM_MODIFY);
            }
            OPEN if !self.ui_test => {
                let url = self
                    .updates
                    .release()
                    .map(|r| format!("{REPO}/tag/{}", r.version))
                    .unwrap_or_else(|| format!("{REPO}/latest"));
                if ShellExecuteW(
                    self.main,
                    wide("open").as_ptr(),
                    wide(&url).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                ) as isize
                    <= 32
                {
                    self.updates.status = "无法打开浏览器，请在 GitHub 查看 Releases";
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_build_supersedes_its_development_build() {
        let local = Version([0, 4, 1]);
        assert!(local.newer_than(local, true));
        assert!(!local.newer_than(local, false));
        assert!(!Version([0, 4, 0]).newer_than(local, true));
    }
    #[test]
    fn stable_versions_are_numeric() {
        assert!(Version::parse("0.10.0").unwrap() > Version::parse("0.9.99").unwrap());
        for s in [
            "0.1",
            "0.1.2.3",
            "1.02.0",
            "1.0.0-beta",
            "1.0.0/..",
            "+1.2.3",
            "4294967296.0.0",
        ] {
            assert_eq!(Version::parse(s), None);
        }
    }
    #[test]
    fn suppression_is_version_specific_and_persistent() {
        let v = Version([1, 0, 0]);
        let newer = Version([1, 0, 1]);
        let mut p = Preferences::read("");
        assert!(p.notify(v, 1));
        assert!(!p.notify(v, DAY));
        assert!(p.notify(v, DAY + 1));
        p.skipped = Some(v);
        assert!(!p.notify(v, DAY * 3));
        assert!(p.notify(newer, DAY * 3));
        p.later = Some(newer);
        p.until = DAY * 5;
        assert_eq!(Preferences::read(&p.encode()), p);
        assert!(!p.notify(newer, DAY * 4));
        assert!(p.notify(newer, DAY * 5));
        p.auto = false;
        assert!(!p.notify(newer, DAY * 8));
        assert_eq!(Preferences::read(&p.encode()), p);
    }
    #[test]
    fn disabled_auto_never_starts_a_worker() {
        let mut u = Updates::load(true);
        u.prefs.auto = false;
        u.start(null_mut(), false, true);
        assert!(!u.checking());
    }
}
