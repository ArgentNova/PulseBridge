use super::{ble, Message, PostMessageW, Update, DATA, HWND};
use ble::Phone;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::SyncSender,
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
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
}
impl Control {
    pub fn change(&self, request: Request) {
        let mut guard = self.request.lock().unwrap();
        *guard = request;
        self.generation.fetch_add(1, Ordering::Release);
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
fn wait(seconds: u64, stop: impl Fn() -> bool) {
    for _ in 0..seconds * 10 {
        if stop() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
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
        let mut retries = 0;
        while !stopped() {
            let mut subscribed = false;
            let mut hint = "连接中断，正在自动重试";
            let mut quick = false;
            let outcome = (|| -> ble::Result<()> {
                if !ble::radio_on(stopped)? {
                    attachment = None;
                    host = None;
                    hint = "请打开电脑蓝牙";
                    quick = true;
                    return Err(hint.into());
                }
                let list = ble::scan_phones(stopped, |phone| {
                    // Report the saved phone as soon as Windows identifies it,
                    // before the slower enumeration of registered services.
                    if !pairing
                        && attachment.is_none()
                        && target
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&phone.id))
                    {
                        post(Message::Bluetooth(phone.clone()));
                    }
                })?;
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
                        retries = 0;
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
                post(Message::Target(phone.clone()));
                if !attachment.as_ref().is_some_and(|a| a.connected()) {
                    post(Message::Connecting(phone.name.clone()));
                }
                // The first attempt also works before Windows has cached ANCS.
                // Alternate with cached subscriptions on subsequent retries.
                let fresh = retries % 2 == 0;
                if attachment.as_ref().is_none_or(|a| !a.matches(phone))
                    || (retries > 0 && retries % 6 == 0)
                {
                    attachment = None;
                    let signals = tx.clone();
                    let observed = phone.clone();
                    attachment = Some(ble::Attachment::open_observed(
                        phone,
                        stopped,
                        move |online| {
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
                }
                if stopped() {
                    return Ok(());
                }
                let active = attachment.as_ref().unwrap();
                if active.connected() {
                    post(Message::Bluetooth(phone.clone()));
                }
                let result = active.listen(fresh, stopped, |event| {
                    if stopped() {
                        return;
                    }
                    if matches!(event, Update::Ready(_)) {
                        subscribed = true;
                        retries = 0;
                        preferred = Some(phone.id.clone());
                        if remembered.as_ref() != Some(&phone.id) {
                            if store("last-device.txt", &phone.id).is_err() {
                                post(Message::SaveFailed);
                            }
                            remembered = Some(phone.id.clone());
                        }
                    }
                    post(Message::Rx(event));
                });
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
                if error.contains("0x80000013") {
                    attachment = None;
                    hint = "正在重新建立蓝牙连接";
                } else if error.contains("独占") {
                    hint = "请关闭占用通知服务的其他程序";
                } else if error.contains("拒绝") || error.contains("授权") {
                    hint = "请在 iPhone 上允许共享系统通知";
                }
                let online = || attachment.as_ref().is_some_and(|a| a.connected());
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
                    post(Message::Pending(reason.into(), error));
                } else {
                    post(Message::Offline(hint.into(), error));
                }
                wait(if quick { 2 } else { backoff(retries) }, || {
                    stopped() || (!was_online && online())
                });
                // First recovery after a working subscription always needs
                // fresh handles, especially following GattServicesChanged.
                if !quick && !subscribed {
                    retries = retries.saturating_add(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    #[ignore = "requires a previously subscribed nearby iPhone and the GUI closed"]
    fn hardware_resubscribe() -> ble::Result<()> {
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
            assert!(ready.get() && attachment.matches(phone));
        }
        Ok(())
    }
}
