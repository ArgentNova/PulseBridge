use super::{ble, Message, PostMessageW, Update, DATA, HWND};
use ble::Phone;
use std::{
    cell::Cell,
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub fn setting(file: &str) -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("PulseBridge")
            .join(file),
    )
}
pub fn store(file: &str, value: &str) -> std::io::Result<()> {
    let path = setting(file).ok_or(std::io::ErrorKind::NotFound)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, value)?;
    fs::rename(tmp, path)
}
pub fn load(file: &str) -> Option<String> {
    fs::read_to_string(setting(file)?)
        .ok()
        .filter(|s| !s.is_empty())
}

#[derive(Clone, Debug, Default)]
pub enum Request {
    #[default]
    Auto,
    Choose(String),
    Pair,
    Quit,
}
#[derive(Default)]
pub struct Control {
    pub generation: AtomicUsize,
    request: Mutex<Request>,
    media: Mutex<Option<PendingMedia>>,
    media_pending: AtomicBool,
}

pub struct PendingMedia {
    pub reset: bool,
    pub controls: Option<ble::ams::Controls>,
}
impl Control {
    pub fn change(&self, request: Request) {
        let mut guard = self.request.lock().unwrap();
        *guard = request;
        self.generation.fetch_add(1, Ordering::Release);
        let mut slot = self.media.lock().unwrap();
        slot.take();
        self.media_pending.store(false, Ordering::Release);
    }
    // Coalesce independent of the ANCS queue. Preserve a reset across coalescing
    // so a mouse press on an old subscription cannot finish on the next one.
    pub fn publish_media(&self, generation: usize, controls: Option<ble::ams::Controls>) -> bool {
        let mut slot = self.media.lock().unwrap();
        if generation != self.current() {
            return false;
        }
        let reset = controls.is_none() || slot.as_ref().is_some_and(|p| p.reset);
        self.media_pending.store(true, Ordering::Release);
        slot.replace(PendingMedia { reset, controls }).is_none()
    }
    pub fn media_pending(&self) -> bool {
        self.media_pending.load(Ordering::Acquire)
    }
    pub fn next_message(&self, rx: &mpsc::Receiver<(usize, Message)>) -> Option<(usize, Message)> {
        // Ready is enqueued before a worker can publish. Check the queue under
        // the same lock to avoid consuming media just before its Ready message.
        let mut slot = self.media.lock().unwrap();
        rx.try_recv().ok().or_else(|| {
            let media = slot.take()?;
            self.media_pending.store(false, Ordering::Release);
            Some((self.current(), Message::Media(media)))
        })
    }
    pub fn current(&self) -> usize {
        self.generation.load(Ordering::Acquire)
    }
    fn snapshot(&self) -> (usize, Request) {
        let guard = self.request.lock().unwrap();
        (self.current(), guard.clone())
    }
}

fn choose<'a>(phones: &'a [Phone], saved: Option<&str>) -> Option<&'a Phone> {
    match saved {
        Some(id) => phones.iter().find(|p| p.id.eq_ignore_ascii_case(id)),
        None if phones.len() == 1 => phones.first(),
        _ => None,
    }
}
fn newly_paired<'a>(phones: &'a [Phone], previous: &[Phone]) -> Option<&'a Phone> {
    let mut added = phones
        .iter()
        .filter(|p| choose(previous, Some(&p.id)).is_none());
    let phone = added.next()?;
    added.next().is_none().then_some(phone)
}
fn backoff(n: usize) -> u64 {
    [1, 2, 4, 8, 15][n.min(4)]
}
fn needs_discovery(pairing: bool, target: Option<&str>) -> bool {
    pairing || target.is_none()
}
fn picker_due(last: Option<Instant>, missing: bool, now: Instant) -> bool {
    last.is_none_or(|t| missing && now.duration_since(t) >= Duration::from_secs(60))
}
fn wait(seconds: u64, stop: impl Fn() -> bool) {
    for _ in 0..seconds * 10 {
        if stop() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

// Times are monotonic. A failed GATT request takes time of its own, so retry
// counts alone cannot reliably schedule maintenance after a long absence.
#[derive(Default)]
struct Recovery {
    failures: usize,
    failed_since: Option<Instant>,
    last_broadcast: Option<Instant>,
    awaiting_ble: bool,
}
impl Recovery {
    fn failed(&mut self, now: Instant) {
        self.failed_since.get_or_insert(now);
        self.failures = self.failures.saturating_add(1);
    }
    fn rebuild_due(&self, now: Instant) -> bool {
        self.failures >= 3
            && self
                .failed_since
                .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(60))
    }
    fn reopened(&mut self, now: Instant) {
        // Retain the backoff across failed rebuilds. Only Ready resets it.
        self.failed_since = self.failed_since.map(|_| now);
    }
    fn fresh_discovery(&mut self, reopened: bool, online: bool) -> bool {
        let returned = self.awaiting_ble && online;
        self.awaiting_ble = !online;
        reopened || returned || self.failures.is_multiple_of(2)
    }
    fn start_broadcast(&mut self, now: Instant, connected: bool) -> bool {
        if connected
            || self
                .last_broadcast
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(25))
        {
            return false;
        }
        self.last_broadcast = Some(now);
        true
    }
}

// A failed discovery may return in milliseconds. Keep the solicitation alive
// across retries, stopping on reconnect, cancellation, invalidation or expiry.
#[derive(Default)]
struct Assist(Cell<Option<(Instant, ble::Pairing)>>);
impl Assist {
    fn update(&self, stop: impl FnOnce() -> bool, trace: &Trace) {
        if let Some((start, host)) = self.0.take() {
            if !stop() && start.elapsed() < Duration::from_secs(20) {
                self.0.set(Some((start, host)));
            } else if let Ok(status) = host.diagnostic() {
                trace.record(&format!("end {status}"));
            }
        }
    }
    fn stop(&self, trace: &Trace) {
        self.update(|| true, trace);
    }
}

// Opt-in for unattended return tests. Never pass device IDs, names, raw
// errors (which may contain paths), or ANCS payloads to this writer.
struct Trace(Option<PathBuf>);
impl Trace {
    fn new() -> Self {
        Self(if std::env::args().any(|a| a == "--trace-connection") {
            setting("connection.log")
                .filter(|path| fs::create_dir_all(path.parent().unwrap()).is_ok())
        } else {
            None
        })
    }
    fn record(&self, event: &str) {
        let Some(path) = &self.0 else { return };
        if fs::metadata(path).is_ok_and(|m| m.len() >= 256 * 1024)
            && fs::rename(path, path.with_extension("previous.log")).is_err()
        {
            return;
        }
        if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(path) {
            let t = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let _ = writeln!(f, "{} {event}", t.as_millis());
        }
    }
}

// A background scan only populates the device picker. It never selects a
// different phone, starts a subscription, or blocks the notification loop.
fn refresh_picker(
    hwnd: usize,
    control: Arc<Control>,
    generation: usize,
    tx: SyncSender<(usize, Message)>,
) {
    let _ = thread::Builder::new()
        .name("paired-phones".into())
        .spawn(move || {
            let started = Instant::now();
            let cancelled =
                || control.current() != generation || started.elapsed() >= Duration::from_secs(45);
            if cancelled() || ble::init().is_err() {
                return;
            }
            let list = ble::phones(cancelled);
            unsafe {
                windows::Win32::System::WinRT::RoUninitialize();
            }
            if let Ok(list) = list {
                if !cancelled() && tx.send((generation, Message::Devices(list))).is_ok() {
                    unsafe {
                        PostMessageW(hwnd as HWND, DATA, 0, 0);
                    }
                }
            }
        });
}

fn media_worker(
    revision: &AtomicUsize,
    start: mpsc::Receiver<()>,
    stopped: impl Fn() -> bool,
    publish: impl Fn(Option<ble::ams::Controls>),
    mut listen: impl FnMut(&dyn Fn() -> bool, &dyn Fn(ble::ams::Controls)),
) {
    let mut last = 0;
    while let Ok(()) = start.recv() {
        let current = revision.load(Ordering::Acquire);
        if current == usize::MAX || stopped() {
            break;
        }
        if current == last {
            continue;
        }
        last = current;
        let cancelled = || stopped() || revision.load(Ordering::Acquire) != current;
        if cancelled() {
            continue;
        }
        listen(&cancelled, &|controls| {
            if !cancelled() {
                publish(Some(controls));
            }
        });
        // Also clear when a newer revision cancelled this subscription.
        publish(None);
    }
}

// One media worker per notification link. Only the supervisor owns reconnection.
// A new service revision cancels outstanding AMS work and discards the old receiver.
fn listen_with_media(
    active: &ble::Attachment,
    fresh: bool,
    check: impl Fn() -> bool,
    stopped: impl Fn() -> bool + Send,
    mut emit: impl FnMut(Update),
    publish: impl Fn(Option<ble::ams::Controls>) + Send,
) -> ble::Result<()> {
    let revision = AtomicUsize::new(0);
    let (signal, start) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        let revision = &revision;
        let worker = thread::Builder::new()
            .name("iPhone media".into())
            .spawn_scoped(scope, move || {
                if ble::init().is_ok() {
                    media_worker(revision, start, stopped, publish, |cancelled, send| {
                        let _ = ble::ams::listen(active, cancelled, send);
                    });
                    unsafe {
                        windows::Win32::System::WinRT::RoUninitialize();
                    }
                }
            });
        let result = active.listen(fresh, check, |event| {
            let refresh = matches!(event, Update::Ready(_) | Update::ServicesChanged);
            if !matches!(event, Update::ServicesChanged) {
                emit(event);
            }
            if refresh {
                revision.fetch_add(1, Ordering::Release);
                let _ = signal.try_send(());
            }
        });
        revision.store(usize::MAX, Ordering::Release);
        drop(signal);
        if let Ok(worker) = worker {
            let _ = worker.join();
        }
        result
    })
}

pub fn supervise(hwnd: usize, control: Arc<Control>, tx: SyncSender<(usize, Message)>) {
    let send = |generation, msg| {
        if tx.send((generation, msg)).is_ok() {
            unsafe {
                PostMessageW(hwnd as HWND, DATA, 0, 0);
            }
        }
    };
    if let Err(e) = ble::init() {
        send(0, Message::Offline("无法初始化蓝牙".into(), e.to_string()));
        return;
    }
    let trace = Trace::new();
    trace.record(concat!("start ", env!("CARGO_PKG_VERSION")));
    let mut remembered = load("last-device.txt");
    // A manual selection takes effect for retries immediately; persist it only
    // once both ANCS subscriptions have been verified.
    let mut preferred = remembered.clone();
    loop {
        let (generation, request) = control.snapshot();
        if matches!(request, Request::Quit) {
            break;
        }
        let stopped = || control.current() != generation;
        let post = |msg| send(generation, msg);
        let mut pairing = matches!(request, Request::Pair);
        if let Request::Choose(id) = request {
            preferred = Some(id);
        }
        let mut target = preferred.clone();
        let mut baseline = None;
        let mut host = None;
        let mut attachment: Option<ble::Attachment> = None;
        let assist = Assist::default();
        let mut recovery = Recovery::default();
        let last_scan = Cell::new(None);
        let refresh = |missing: bool| {
            let now = Instant::now();
            if picker_due(last_scan.get(), missing, now) {
                last_scan.set(Some(now));
                trace.record("picker background");
                refresh_picker(hwnd, control.clone(), generation, tx.clone());
            }
        };
        while !stopped() {
            let mut subscribed = false;
            let mut hint = "连接中断，正在自动重试";
            let mut quick = false;
            let mut stage = "radio";
            let outcome = (|| -> ble::Result<()> {
                if !ble::radio_on(|| {
                    assist.update(stopped, &trace);
                    stopped()
                })? {
                    assist.stop(&trace);
                    attachment = None;
                    host = None;
                    hint = "请打开电脑蓝牙";
                    quick = true;
                    return Err(hint.into());
                }
                if needs_discovery(pairing, target.as_deref()) {
                    stage = "enumerate";
                    trace.record("enumerate foreground");
                    let list = ble::phones(stopped)?;
                    if stopped() {
                        return Ok(());
                    }
                    post(Message::Devices(list.clone()));
                    if pairing {
                        let (previous, started) = baseline.get_or_insert_with(|| {
                            post(Message::Wizard);
                            host = ble::Pairing::begin_until(true, stopped).ok();
                            (list.clone(), Instant::now())
                        });
                        if let Some(p) = newly_paired(&list, previous) {
                            target = Some(p.id.clone());
                            preferred = target.clone();
                            pairing = false;
                            recovery = Recovery::default();
                            post(Message::PairDone);
                        } else if started.elapsed() < Duration::from_secs(120) {
                            post(Message::Connecting("请在两端确认配对码".into()));
                            wait(1, stopped);
                            return Ok(());
                        } else {
                            pairing = false;
                            post(Message::PairDone);
                        }
                        host = None;
                    }
                    if list.is_empty() {
                        attachment = None;
                        hint = "点击右上角「配对新 iPhone」开始配对";
                        quick = true;
                        return Err(hint.into());
                    }
                    let Some(phone) = choose(&list, target.as_deref()) else {
                        attachment = None;
                        hint = if target.is_some() {
                            "未找到上次的手机，请选择其他设备"
                        } else {
                            "请从设备列表中选择手机"
                        };
                        quick = true;
                        return Err(hint.into());
                    };
                    target = Some(phone.id.clone());
                    last_scan.set(Some(Instant::now()));
                }
                let id = target.as_deref().expect("selected phone");
                stage = "open";
                if attachment.as_ref().is_some_and(|a| {
                    !a.matches_id(id)
                        || !a.paired().unwrap_or(false)
                        || recovery.rebuild_due(Instant::now())
                }) {
                    trace.record("rebuild attachment");
                    let _ = tx.try_send((generation, Message::Rebuild));
                    assist.stop(&trace);
                    attachment = None;
                }
                let reopened = attachment.is_none();
                if reopened {
                    trace.record("open by-id");
                    hint = "无法打开上次的手机，请检查配对或选择其他设备";
                    let signals = tx.clone();
                    attachment = Some(ble::Attachment::open_observed(
                        id,
                        stopped,
                        move |observed, online| {
                            let msg = if online {
                                Message::Bluetooth(observed.clone())
                            } else {
                                Message::Offline("蓝牙已断开，正在重连".into(), String::new())
                            };
                            if signals.try_send((generation, msg)).is_ok() {
                                unsafe {
                                    PostMessageW(hwnd as HWND, DATA, 0, 0);
                                }
                            }
                        },
                    )?);
                    recovery.reopened(Instant::now());
                }
                if stopped() {
                    return Ok(());
                }
                let active = attachment.as_ref().unwrap();
                let phone = active.phone();
                post(Message::Target(phone.clone()));
                if active.connected() {
                    post(Message::Bluetooth(phone.clone()));
                } else {
                    post(Message::Connecting(phone.name.clone()));
                }
                // Solicitation must be reachable even when service discovery
                // never succeeds. It is optional, non-discoverable and bounded.
                let started = Instant::now();
                let connected = active.ble_connected();
                assist.update(|| connected, &trace);
                if recovery.start_broadcast(started, connected) {
                    post(Message::Rx(Update::Status(
                        "正在请求 iPhone 恢复蓝牙连接…".into(),
                    )));
                    match ble::Pairing::begin_until(false, || {
                        stopped()
                            || active.ble_connected()
                            || started.elapsed() >= Duration::from_secs(4)
                    }) {
                        Ok(host) => {
                            if let Ok(status) = host.diagnostic() {
                                trace.record(&status);
                            }
                            assist.0.set(Some((started, host)));
                        }
                        Err(_) => trace.record("solicitation unavailable or cancelled"),
                    }
                }
                if stopped() {
                    return Ok(());
                }
                let check = || {
                    assist.update(|| stopped() || active.ble_connected(), &trace);
                    stopped()
                };
                stage = "discover";
                let online = active.ble_connected();
                let fresh = recovery.fresh_discovery(reopened, online);
                trace.record(&format!(
                    "discover fresh={fresh} ble={online} retries={}",
                    recovery.failures
                ));
                let result = listen_with_media(
                    active,
                    fresh,
                    check,
                    stopped,
                    |event| {
                        if stopped() {
                            return;
                        }
                        let ready = matches!(event, Update::Ready(_));
                        if ready {
                            assist.stop(&trace);
                            trace.record("ready DS+NS");
                            stage = "listen";
                            subscribed = true;
                            recovery = Recovery::default();
                            preferred = Some(phone.id.clone());
                            if remembered.as_ref() != Some(&phone.id) {
                                if store("last-device.txt", &phone.id).is_err() {
                                    post(Message::SaveFailed);
                                }
                                remembered = Some(phone.id.clone());
                            }
                        }
                        post(Message::Rx(event));
                        if ready {
                            refresh(false);
                        }
                    },
                    |media| {
                        if control.publish_media(generation, media) {
                            unsafe {
                                PostMessageW(hwnd as HWND, DATA, 0, 0);
                            }
                        }
                    },
                );
                if !subscribed {
                    hint = "请让手机靠近电脑并允许共享通知";
                }
                result
            })();
            if stopped() {
                break;
            }
            if let Err(e) = outcome {
                let error = e.to_string();
                if stage == "open" || stage == "discover" {
                    refresh(attachment.is_none());
                }
                if error.contains("0x80000013") {
                    assist.stop(&trace);
                    attachment = None;
                    hint = "正在重新建立蓝牙连接";
                } else if error.contains("独占") {
                    hint = "请关闭占用通知服务的其他程序";
                } else if error.contains("拒绝") || error.contains("授权") {
                    hint = "请在 iPhone 上允许共享系统通知";
                }
                let online = || attachment.as_ref().is_some_and(|a| a.ble_connected());
                let was_online = online();
                if was_online {
                    let reason = if error.contains("独占")
                        || error.contains("拒绝")
                        || error.contains("授权")
                        || error.contains("请允许")
                    {
                        hint
                    } else {
                        "通知未就绪，正在重试"
                    };
                    post(Message::Retry(true, reason.into(), error.clone()));
                } else {
                    post(Message::Retry(false, hint.into(), error.clone()));
                }
                // The phone can come back during a pending GATT request as
                // well as during backoff. Retry with fresh handles in both cases.
                let delay = if quick {
                    2
                } else if stage == "discover" && was_online && recovery.awaiting_ble {
                    0
                } else {
                    backoff(recovery.failures)
                };
                let reason = if let Some(win) = e.downcast_ref::<windows::core::Error>() {
                    format!("0x{:08X}", win.code().0)
                } else if error.contains("暂不可达") {
                    "unreachable".into()
                } else if error.contains("未发现通知服务") {
                    "service-missing".into()
                } else if error.contains("超时") {
                    "timeout".into()
                } else if error.contains("拒绝") || error.contains("请允许") {
                    "denied".into()
                } else if error.contains("独占") {
                    "sharing".into()
                } else {
                    "other".into()
                };
                trace.record(&format!(
                    "retry stage={stage} ble={was_online} delay={delay}s reason={reason}"
                ));
                wait(delay, || {
                    let connected = was_online || online();
                    assist.update(|| connected || stopped(), &trace);
                    stopped() || (!was_online && connected)
                });
                // First recovery after a working subscription always needs
                // fresh handles, especially following GattServicesChanged.
                if !quick && !subscribed {
                    recovery.failed(Instant::now());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_during_start_and_listen_keeps_worker_alive() {
        use ble::ams::{Controls, Player};
        let revision = AtomicUsize::new(1);
        let (signal, start) = mpsc::sync_channel(1);
        signal.send(()).unwrap();
        let signal = std::cell::RefCell::new(Some(signal));
        let refresh = || {
            revision.fetch_add(1, Ordering::Release);
            signal.borrow().as_ref().unwrap().try_send(()).unwrap();
        };
        let mut started = Vec::new();
        let published = std::cell::RefCell::new(Vec::new());
        media_worker(
            &revision,
            start,
            || {
                // Reproduce the interleaving immediately after loading revision 1.
                if revision.load(Ordering::Acquire) == 1 {
                    refresh();
                }
                false
            },
            |m| published.borrow_mut().push(m.is_some()),
            |cancelled, send| {
                let current = revision.load(Ordering::Acquire);
                started.push(current);
                send(Controls::channel(Player::default()).0);
                if current == 2 {
                    refresh();
                    assert!(cancelled());
                    send(Controls::channel(Player::default()).0);
                } else {
                    signal.borrow_mut().take();
                }
            },
        );
        assert_eq!(started, [2, 3]);
        assert_eq!(published.into_inner(), [true, false, true, false]);
    }

    #[test]
    fn pending_media_cannot_cross_a_target_change() {
        let control = Control::default();
        let (_tx, rx) = mpsc::sync_channel(1);
        assert!(control.publish_media(0, Some(ble::ams::Controls::channel(Default::default()).0)));
        assert!(control.media_pending());
        control.change(Request::Choose("new".into()));
        assert!(!control.media_pending());
        assert!(!control.publish_media(0, None));
        assert!(control.next_message(&rx).is_none());
    }
    fn p(id: &str) -> Phone {
        Phone {
            id: id.into(),
            name: "iPhone".into(),
        }
    }
    #[test]
    fn last_phone_survives_reordering() {
        let phones = [p("b"), p("a")];
        assert_eq!(choose(&phones, Some("A")), Some(&p("a")));
        assert_eq!(choose(&phones, None), None);
    }
    #[test]
    fn never_fall_back_to_someone_elses_phone() {
        assert_eq!(choose(&[p("b")], Some("a")), None);
    }
    #[test]
    fn first_pair_and_repair_with_same_count() {
        assert_eq!(choose(&[p("a")], None), Some(&p("a")));
        assert_eq!(newly_paired(&[p("b")], &[p("a")]), Some(&p("b")));
        assert_eq!(newly_paired(&[p("a"), p("b")], &[]), None);
    }
    #[test]
    fn known_device_bypasses_foreground_scan_until_explicit_pairing() {
        assert!(needs_discovery(false, None));
        assert!(needs_discovery(true, Some("a")));
        let now = Instant::now();
        assert!(picker_due(None, false, now));
        for minute in 0..=480 {
            let retry = now + Duration::from_secs(minute * 60);
            assert!(!needs_discovery(false, Some("a")));
            assert!(!picker_due(Some(now), false, retry));
        }
        // Failed ID lookups still let the user select another phone.
        assert!(!picker_due(Some(now), true, now + Duration::from_secs(59)));
        assert!(picker_due(Some(now), true, now + Duration::from_secs(60)));
    }
    #[test]
    fn rebuild_requires_repeated_failures_and_cools_down() {
        let mut r = Recovery::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        r.failed(start);
        r.failed(at(10));
        assert!(!r.rebuild_due(at(60)));
        r.failed(at(20));
        assert!(!r.rebuild_due(at(59)));
        assert!(r.rebuild_due(at(60)));
        r.reopened(at(60));
        assert_eq!(r.failures, 3);
        assert!(!r.rebuild_due(at(119)));
        assert!(r.rebuild_due(at(120)));
    }
    #[test]
    fn solicitation_only_while_offline_and_rate_limited() {
        let mut r = Recovery::default();
        let start = Instant::now();
        assert!(!r.start_broadcast(start, true));
        assert!(r.start_broadcast(start, false));
        assert!(!r.start_broadcast(start + Duration::from_secs(24), false));
        assert!(r.start_broadcast(start + Duration::from_secs(25), false));
        assert!(!r.start_broadcast(start + Duration::from_secs(3600), true));
    }
    #[test]
    fn return_forces_fresh_service_handles_even_on_cached_retry() {
        let mut r = Recovery::default();
        r.failed(Instant::now());
        assert!(!r.fresh_discovery(false, false));
        assert!(r.fresh_discovery(false, true));
        assert!(!r.fresh_discovery(false, true));
        assert!(r.fresh_discovery(true, true));
    }
    #[test]
    fn bounded_retry_and_cancellation() {
        assert_eq!(
            (0..7).map(backoff).collect::<Vec<_>>(),
            [1, 2, 4, 8, 15, 15, 15]
        );
        let c = Control::default();
        let prior = c.current();
        c.change(Request::Pair);
        assert_ne!(prior, c.current());
        assert!(matches!(c.snapshot().1, Request::Pair));
    }
    #[test]
    #[ignore = "requires the GUI closed and the saved iPhone playing a titled track"]
    fn hardware_media_resubscribe() -> ble::Result<()> {
        use std::sync::atomic::AtomicBool;
        let _exclusive = pulsebridge::ExclusiveRun::acquire()?;
        ble::init()?;
        let saved = load("last-device.txt").ok_or("No saved phone")?;
        let attachment = ble::Attachment::open_observed(&saved, || false, |_, _| {})?;
        for fresh in [true, false] {
            let started = Instant::now();
            let ready = AtomicBool::new(false);
            let media = AtomicBool::new(false);
            let stop = || started.elapsed() >= Duration::from_secs(25);
            listen_with_media(
                &attachment,
                fresh,
                stop,
                stop,
                |event| match event {
                    Update::Ready(_) => ready.store(true, Ordering::Release),
                    Update::Data { .. } => println!("ANCS notification received"),
                    _ => {}
                },
                |controls| {
                    let valid = controls.is_some_and(|c| {
                        ready.load(Ordering::Acquire)
                            && c.player.playback.is_some()
                            && !c.player.title.is_empty()
                    });
                    if !stop() && media.swap(valid, Ordering::AcqRel) != valid {
                        println!("ANCS ready with AMS state and title: {valid}");
                    }
                },
            )?;
            assert!(ready.load(Ordering::Acquire) && media.load(Ordering::Acquire));
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a previously subscribed nearby iPhone and the GUI closed"]
    fn hardware_resubscribe() -> ble::Result<()> {
        let _exclusive = pulsebridge::ExclusiveRun::acquire()?;
        ble::init()?;
        let saved = load("last-device.txt").ok_or("No saved phone")?;
        let list = ble::phones(|| false)?;
        let phone = choose(&list, Some(&saved)).ok_or("Saved phone not paired")?;
        let attachment = ble::Attachment::open(phone, || false)?;
        // Reuse the same system connection across three independent sets of
        // event handlers. Closing a shared WinRT object breaks the next pass.
        for fresh in [true, false, true] {
            let ready = std::cell::Cell::new(false);
            let started = Instant::now();
            attachment.listen(
                fresh,
                || ready.get() || started.elapsed() >= Duration::from_secs(30),
                |update| {
                    if let Update::Ready(params) = update {
                        println!("DS + NS subscribed, uncached={fresh}, {params}");
                        ready.set(true);
                    }
                },
            )?;
            assert!(ready.get() && attachment.matches_id(&phone.id));
        }
        Ok(())
    }
}
