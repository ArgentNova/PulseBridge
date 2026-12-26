//! Local diagnostics. Only fixed categories and measurements cross the storage boundary.
mod paint;
mod platform;
mod report;
#[cfg(test)]
mod tests;
mod window;
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub use window::open;

pub const TICK: u32 = WM_APP + 7;
pub const STOPPED: u32 = WM_APP + 8;
pub struct ThreadExit(pub usize);
impl Drop for ThreadExit {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.0 as HWND, STOPPED, 0, 0);
        }
    }
}
const DAY: u64 = 86_400;
const VERSION: &str = env!("CARGO_PKG_VERSION");
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Keep {
    Session,
    Day,
    #[default]
    Week,
}
impl Keep {
    fn seconds(self) -> u64 {
        match self {
            Self::Session | Self::Week => 7 * DAY,
            Self::Day => DAY,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Session => "仅本次运行",
            Self::Day => "24 小时",
            Self::Week => "7 天",
        }
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct Settings {
    off: bool,
    quiet: bool,
    keep: Keep,
    theme: Theme,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Exit,
    Unfinished,
    Manual,
    Wake,
    Sleep,
    Change,
    Linked,
    Ready,
    Restored,
    ManualReady,
    WakeReady,
    Lost,
    Unavailable,
    Service,
    Denied,
    Busy,
    Ds,
    Ns,
    Timeout,
    Protocol,
    Retry,
    Rebuild,
    Save,
    Stopped,
    Growth,
}
impl Kind {
    fn label(self) -> &'static str {
        use Kind::*;
        match self {
            Start => "监控开始",
            Exit => "正常结束",
            Unfinished => "上次运行未正常结束",
            Manual => "手动重连",
            Wake => "系统唤醒",
            Sleep => "系统挂起",
            Change => "配对或切换设备",
            Linked => "检测到蓝牙连接",
            Ready => "通知已就绪",
            Restored => "通知恢复（干预未知）",
            ManualReady => "手动重连后就绪",
            WakeReady => "唤醒后就绪",
            Lost => "通知连接中断",
            Unavailable => "设备暂不可达",
            Service => "未取得通知服务",
            Denied => "访问或授权被拒",
            Busy => "服务被占用",
            Ds => "数据源订阅失败",
            Ns => "通知源订阅失败",
            Timeout => "属性响应超时",
            Protocol => "协议或队列异常",
            Retry => "连接重试",
            Rebuild => "重建蓝牙会话",
            Save => "配置保存失败",
            Stopped => "连接线程已结束",
            Growth => "资源持续增长",
        }
    }
    fn advice(self) -> &'static str {
        use Kind::*;
        match self {
            Denied => "检查 Windows 蓝牙权限和 iPhone 的共享系统通知授权。",
            Busy => "检查是否有其他程序正在使用通知服务。",
            Lost | Unavailable => "手机离开范围也会断开；返回后观察通知是否就绪。",
            Unfinished => "强制关机也会留下标记，不能据此判定崩溃。",
            Save => "检查本地设置目录的写入权限。",
            Growth => "在相同负载下继续观察内存和句柄，暂不能判定泄漏。",
            Stopped => "连接任务已停止，请保存报告并在方便时重新打开程序。",
            Service | Ds | Ns | Retry => "检查距离和通知授权；若多次出现，请附上事件时间线。",
            Timeout | Protocol => "检查连接质量，若持续出现请反馈脱敏报告。",
            _ => "结合前后事件判断；就绪只表示两个通知通道均已订阅。",
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Event {
    at: u64,
    kind: Kind,
    wait_ms: Option<u64>,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Usage {
    cpu: Option<f64>,
    private_mb: f64,
    working_mb: f64,
    handles: u32,
    threads: Option<u32>,
    gdi: u32,
    user: u32,
    read_bytes: u64,
    write_bytes: u64,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Bucket {
    at: u64,
    #[serde(skip)]
    current: bool,
    build: [u16; 4],
    count: u32,
    sum_ms: f64,
    shown: u32,
    retries: u32,
    interruptions: u32,
    ready: u32,
    usage: Option<Usage>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    settings: Settings,
    running: bool,
    events: VecDeque<Event>,
    series: VecDeque<Bucket>,
}
impl Store {
    fn prune(&mut self, t: u64) {
        let valid = |at| at <= t && t - at < self.settings.keep.seconds();
        self.series.retain(|b| valid(b.at));
        self.events.retain(|e| valid(e.at));
        while self.series.len() > 2016 {
            self.series.pop_front();
        }
        while self.events.len() > 256 {
            self.events.pop_front();
        }
    }
    fn event(&mut self, kind: Kind, wait_ms: Option<u64>) {
        if self.events.len() >= 256 {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            at: now(),
            kind,
            wait_ms,
        });
    }
    fn bucket(&mut self) -> &mut Bucket {
        let t = now();
        if !self
            .series
            .back()
            .is_some_and(|b| b.current && b.at <= t && t - b.at < 300)
        {
            self.prune(t);
            if self.series.len() >= 2016 {
                self.series.pop_front();
            }
            self.series.push_back(Bucket {
                at: t,
                current: true,
                build: [
                    env!("CARGO_PKG_VERSION_MAJOR"),
                    env!("CARGO_PKG_VERSION_MINOR"),
                    env!("CARGO_PKG_VERSION_PATCH"),
                    env!("CARGO_PKG_VERSION_PRE").trim_start_matches("dev."),
                ]
                .map(|v| v.parse().unwrap_or_default()),
                ..Default::default()
            });
        }
        self.series.back_mut().unwrap()
    }
    fn snapshot(&self) -> Self {
        if self.settings.off || self.settings.keep == Keep::Session {
            Self {
                settings: self.settings,
                ..Default::default()
            }
        } else {
            self.clone()
        }
    }
}

#[derive(Clone, Copy)]
pub enum Outcome {
    Popup,
    Silent,
    Blocked,
    Locked,
    Paused,
    System,
    Error,
}
#[derive(Default)]
struct Stats {
    outcomes: [u64; 7],
    recent: VecDeque<f64>,
    sum: f64,
    max: f64,
    queue: f64,
    first: f64,
    retries: u64,
    rebuilt: u64,
    lost: u64,
    restored: u64,
    manual: u64,
    wakes: u64,
    ready: u64,
    slow: u64,
    denied: u64,
    protocol: u64,
    timeouts: u64,
    saves: u64,
    stopped: bool,
    linked: Option<Instant>,
    waiting: Option<Kind>,
    listening: bool,
    last_wait: Option<u64>,
    startup: Option<u64>,
    samples: u64,
    missed: u64,
    trend: VecDeque<Usage>,
    growing: bool,
    alerted: Option<Instant>,
}
impl Stats {
    fn count(&self) -> u64 {
        self.outcomes.iter().sum()
    }
    fn p95(&self) -> Option<f64> {
        let mut v: Vec<_> = self.recent.iter().copied().collect();
        v.sort_by(f64::total_cmp);
        v.get((v.len() * 95).div_ceil(100).checked_sub(1)?).copied()
    }
    fn sample(&mut self, u: Usage) {
        self.samples += 1;
        if self.trend.len() == 60 {
            self.trend.pop_front();
        }
        self.trend.push_back(u);
        if self.trend.len() == 60 {
            let groups: Vec<_> = self
                .trend
                .make_contiguous()
                .as_chunks::<15>()
                .0
                .iter()
                .map(|g| {
                    g.iter().fold((0., 0.), |(m, h), s| {
                        (m + s.private_mb / 15., h + s.handles as f64 / 15.)
                    })
                })
                .collect();
            self.growing = groups.windows(2).all(|w| w[1].0 > w[0].0 + 4.)
                || groups.windows(2).all(|w| w[1].1 > w[0].1 + 30.);
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, PartialOrd, Ord, Debug)]
enum Level {
    Unknown,
    Normal,
    Watch,
    Problem,
    Severe,
}
impl Level {
    fn label(self) -> &'static str {
        match self {
            Self::Unknown => "数据不足",
            Self::Normal => "正常",
            Self::Watch => "需要关注",
            Self::Problem => "存在异常",
            Self::Severe => "严重异常",
        }
    }
}
struct Check(&'static str, Level, String, &'static str);
pub struct Monitor {
    store: Store,
    stats: Stats,
    started: Instant,
    io: Option<platform::Worker>,
    damaged: bool,
    failed: bool,
    dirty: bool,
    generation: u64,
    ticks: u64,
    pub balloon: bool,
    window: window::Window,
}
impl Monitor {
    pub fn start(hwnd: HWND, test: bool) -> Self {
        let (store, damaged) = if test {
            (Store::default(), false)
        } else {
            platform::load()
        };
        let io = (!test).then(|| platform::Worker::new(hwnd)).flatten();
        let mut m = Self {
            failed: !test && io.is_none(),
            store,
            stats: Stats::default(),
            started: Instant::now(),
            io,
            damaged,
            dirty: false,
            generation: 0,
            ticks: 0,
            balloon: false,
            window: Default::default(),
        };
        m.store.prune(now());
        if !m.off() {
            if m.store.running && !m.store.events.is_empty() {
                m.store.event(Kind::Unfinished, None);
            }
            m.store.running = true;
            m.store.event(Kind::Start, None);
        }
        if !damaged && !m.off() {
            m.flush();
        }
        m
    }
    fn off(&self) -> bool {
        self.store.settings.off
    }
    fn flush(&mut self) {
        if let Some(io) = &self.io {
            self.dirty = !io.send(self.store.snapshot(), self.generation);
        }
    }
    pub fn finish(&mut self) {
        if self.damaged {
            return;
        }
        if !self.off() {
            self.store.event(Kind::Exit, None);
            self.store.running = false;
        }
        if let Some(io) = self.io.take() {
            io.close(self.store.snapshot());
        }
    }
    fn reset(&mut self) {
        self.generation += 1;
        self.stats = Stats::default();
        self.started = Instant::now();
        self.ticks = 0;
        self.store = Store {
            settings: self.store.settings,
            running: !self.off(),
            ..Default::default()
        };
        self.damaged = false;
        self.flush();
    }
    pub fn data(&mut self, how: Outcome, ms: f64, queue: f64, first: f64) {
        if self.off() {
            return;
        }
        let s = &mut self.stats;
        s.outcomes[how as usize] += 1;
        if s.recent.len() == 1024 {
            s.recent.pop_front();
        }
        s.recent.push_back(ms);
        s.sum += ms;
        s.max = s.max.max(ms);
        s.queue += queue;
        s.first += first;
        let b = self.store.bucket();
        b.count = b.count.saturating_add(1);
        b.sum_ms += ms;
        if matches!(how, Outcome::Popup) {
            b.shown = b.shown.saturating_add(1);
        }
    }
    pub fn signal(&mut self, kind: Kind) {
        self.signal_at(kind, Instant::now());
    }
    fn signal_at(&mut self, mut kind: Kind, t: Instant) {
        use Kind::*;
        if self.off() {
            return;
        }
        let s = &mut self.stats;
        let mut wait = None;
        match kind {
            Manual | Change | Sleep | Wake => {
                s.linked = None;
                s.listening = false;
                s.denied = 0;
                s.waiting = match kind {
                    Manual => Some(ManualReady),
                    Wake => Some(WakeReady),
                    _ => None,
                };
                if matches!(kind, Sleep | Wake) {
                    s.trend.clear();
                    s.growing = false;
                }
            }
            Linked => {
                if s.listening || s.linked.is_some() {
                    return;
                }
                s.linked = Some(t);
            }
            Lost => {
                s.linked = None;
                if !s.listening {
                    return;
                }
                s.listening = false;
                s.lost += 1;
                s.waiting = Some(Restored);
                let b = self.store.bucket();
                b.interruptions = b.interruptions.saturating_add(1);
            }
            Ready => {
                if s.listening {
                    return;
                }
                kind = s.waiting.take().unwrap_or(Ready);
                match kind {
                    Restored => s.restored += 1,
                    ManualReady => s.manual += 1,
                    WakeReady => s.wakes += 1,
                    _ => {}
                }
                if s.ready == 0 {
                    s.startup = Some(t.saturating_duration_since(self.started).as_millis() as u64);
                }
                s.ready += 1;
                s.listening = true;
                s.denied = 0;
                wait = s
                    .linked
                    .take()
                    .map(|at| t.saturating_duration_since(at).as_millis() as u64);
                s.last_wait = wait;
                if wait.is_some_and(|ms| ms >= 15000) {
                    s.slow += 1;
                }
                let b = self.store.bucket();
                b.ready = b.ready.saturating_add(1);
            }
            Rebuild => s.rebuilt += 1,
            Save => s.saves += 1,
            Stopped => s.stopped = true,
            _ => {}
        }
        self.store.event(kind, wait);
    }
    pub fn retry(&mut self, online: bool, error: &str) {
        use Kind::*;
        if self.off() {
            return;
        }
        if !online || self.stats.listening {
            self.signal(Lost);
        }
        if online {
            self.signal(Linked);
        }
        let b = self.store.bucket();
        b.retries = b.retries.saturating_add(1);
        let s = &mut self.stats;
        s.retries += 1;
        let denied = error.contains("拒绝") || error.contains("授权") || error.contains("请允许");
        if online && denied {
            s.denied += 1;
        } else {
            s.denied = 0;
        }
        let kind = if error.starts_with("属性响应超时") {
            s.timeouts += 1;
            Timeout
        } else if error.starts_with("DS 订阅失败") {
            Ds
        } else if error.starts_with("NS 订阅失败") {
            Ns
        } else if error.starts_with("DS ")
            || error.starts_with("NS ")
            || error.contains("积压")
            || error.contains("队列已满")
        {
            s.protocol += 1;
            Protocol
        } else if denied {
            Denied
        } else if error.contains("独占") {
            Busy
        } else if error.contains("未发现通知服务") {
            Service
        } else if !online {
            Unavailable
        } else {
            Retry
        };
        if !self
            .store
            .events
            .back()
            .is_some_and(|e| e.kind == kind && now().saturating_sub(e.at) < 300)
        {
            self.store.event(kind, None);
        }
    }
    fn checks(&self) -> [Check; 4] {
        use Level::*;
        let s = &self.stats;
        let pending = s.linked.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let unclean = self
            .store
            .events
            .iter()
            .filter(|e| e.kind == Kind::Unfinished)
            .count();
        [
            Check(
                "连接恢复",
                if s.denied >= 3 {
                    Problem
                } else if pending >= 60 || s.slow > 0 {
                    Watch
                } else if !s.listening {
                    Unknown
                } else {
                    Normal
                },
                format!(
                    "较慢 {} 次，连续拒绝 {} 次，当前等待 {} 秒",
                    s.slow, s.denied, pending
                ),
                "接通后等待 ≥15 秒记慢；持续未就绪请检查授权。",
            ),
            Check(
                "通知处理",
                if s.protocol + s.timeouts >= 3 {
                    Problem
                } else if s.protocol + s.timeouts > 0
                    || (s.count() >= 20 && s.p95().is_some_and(|x| x >= 1000.))
                {
                    Watch
                } else if s.count() < 20 {
                    Unknown
                } else {
                    Normal
                },
                format!(
                    "接收 {}，协议或队列异常 {}，超时 {}，P95 {}",
                    s.count(),
                    s.protocol,
                    s.timeouts,
                    report::ms(s.p95())
                ),
                "少于 20 条先观察。反复超时请检查距离和连接状态。",
            ),
            Check(
                "系统资源",
                if s.growing || s.missed > 0 {
                    Watch
                } else if s.samples < 5 {
                    Unknown
                } else {
                    Normal
                },
                format!(
                    "进程采样 {} 次，失败 {} 次{}",
                    s.samples,
                    s.missed,
                    if s.growing { "，持续增长" } else { "" }
                ),
                "比较相同负载下的趋势，增长不能单独证明泄漏。",
            ),
            Check(
                "运行稳定性",
                if s.stopped {
                    Severe
                } else if self.failed || self.damaged || s.saves > 0 || unclean > 0 {
                    Watch
                } else if s.samples == 0 {
                    Unknown
                } else {
                    Normal
                },
                if s.stopped {
                    "连接线程已停止".into()
                } else if self.failed || self.damaged {
                    "诊断存储异常，请检查设置".into()
                } else {
                    format!("历史未正常结束 {unclean} 次，配置失败 {} 次", s.saves)
                },
                if s.stopped {
                    Kind::Stopped.advice()
                } else {
                    "未正常结束可能由强制关机引起；留意是否反复发生。"
                },
            ),
        ]
    }
    pub fn summary(&self) -> String {
        if self.failed || self.damaged {
            return "诊断存储异常，请检查监控设置".into();
        }
        if self.off() {
            return "监控已关闭，点击查看设置".into();
        }
        let checks = self.checks();
        let n = checks.iter().filter(|c| c.1 >= Level::Watch).count();
        if n > 0 {
            format!("有 {n} 项需要关注，查看诊断建议")
        } else {
            format!(
                "{} · 本次接收 {} 条",
                if checks.iter().any(|c| c.1 == Level::Unknown) {
                    "正在收集数据"
                } else {
                    "运行正常"
                },
                self.stats.count()
            )
        }
    }
}
