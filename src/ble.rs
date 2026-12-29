pub mod ams;

use crate::ancs::*;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Result as WinResult, GUID},
    Devices::{
        Bluetooth::{Advertisement::*, GenericAttributeProfile::*, *},
        Enumeration::DeviceInformation,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
// MaintainConnection can leave a pending GATT operation waiting indefinitely.
// Use the completion callback for immediate wakeup; cancellation is best effort.
fn timed<T: windows::core::RuntimeType + Send + 'static>(
    op: windows_future::IAsyncOperation<T>,
    seconds: u64,
    stop: impl Fn() -> bool,
) -> Result<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    op.when(move |v| {
        let _ = tx.try_send(v);
    })?;
    let start = Instant::now();
    loop {
        if stop() || start.elapsed() >= Duration::from_secs(seconds) {
            let _ = op.Cancel();
            return Err("连接超时。请在 iPhone 打开蓝牙设置，确认已连接并允许共享通知。".into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => return Ok(v?),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("Windows 蓝牙请求被中断".into()),
        }
    }
}
pub fn init() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    Ok(())
}

pub fn adapter() -> Result<String> {
    let a = timed(BluetoothAdapter::GetDefaultAsync()?, 5, || false)?;
    let radio = timed(a.GetRadioAsync()?, 5, || false)?;
    Ok(format!(
        "{}  ·  BLE {}  ·  外设 {}  ·  中心 {}",
        if radio.State()? == windows::Devices::Radios::RadioState::On {
            "蓝牙已开"
        } else {
            "蓝牙已关"
        },
        yn(a.IsLowEnergySupported()?),
        yn(a.IsPeripheralRoleSupported()?),
        yn(a.IsCentralRoleSupported()?)
    ))
}
fn yn(v: bool) -> &'static str {
    if v {
        "支持"
    } else {
        "不支持"
    }
}

pub fn devices() -> Result<Vec<DeviceInformation>> {
    registered_devices(|| false)
}

fn registered_devices(stop: impl Fn() -> bool) -> Result<Vec<DeviceInformation>> {
    let selector = GattDeviceService::GetDeviceSelectorFromUuid(GUID::from_u128(SERVICE))?;
    let entries = timed(
        DeviceInformation::FindAllAsyncAqsFilter(&selector)?,
        5,
        stop,
    )?;
    let mut list = Vec::new();
    for i in 0..entries.Size()? {
        list.push(entries.GetAt(i)?);
    }
    Ok(list)
}

// A newly bonded iPhone may have no registered ANCS service yet. Enumerate
// paired BLE phones independently of the Windows GATT cache. Keep the device
// alive between service discovery and CCCD subscription.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Phone {
    pub id: String,
    pub name: String,
}

pub fn phones(stop: impl Fn() -> bool) -> Result<Vec<Phone>> {
    let query = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let entries = timed(DeviceInformation::FindAllAsyncAqsFilter(&query)?, 5, &stop)?;
    let category = BluetoothLEAppearanceCategories::Phone()?;
    let mut phones = Vec::new();
    for i in 0..entries.Size()? {
        if stop() {
            break;
        }
        let entry = entries.GetAt(i)?;
        let id = entry.Id()?;
        let Ok(dev) = BluetoothLEDevice::FromIdAsync(&id)
            .map_err(Into::into)
            .and_then(|op| timed(op, 3, &stop))
        else {
            continue;
        };
        let name = dev.Name().unwrap_or_default().to_string();
        if dev.Appearance().and_then(|a| a.Category()).ok() == Some(category)
            || name.to_ascii_lowercase().contains("iphone")
        {
            let phone = Phone {
                id: id.to_string(),
                name: if name.is_empty() {
                    "iPhone".into()
                } else {
                    name
                },
            };
            phones.push(phone);
        }
    }
    // Some iOS versions expose an uncategorized device with a custom name.
    // Include these when Windows already knows they provide ANCS.
    for info in registered_devices(&stop).unwrap_or_default() {
        if stop() {
            break;
        }
        let Ok(svc) = GattDeviceService::FromIdAsync(&info.Id()?)
            .map_err(Into::into)
            .and_then(|op| timed(op, 3, &stop))
        else {
            continue;
        };
        if let Ok(dev) = svc.Device() {
            if let Ok(id) = dev.DeviceId() {
                if dev
                    .DeviceInformation()
                    .and_then(|d| d.Pairing())
                    .and_then(|p| p.IsPaired())
                    .unwrap_or(false)
                    && !phones
                        .iter()
                        .any(|p| p.id.eq_ignore_ascii_case(&id.to_string()))
                {
                    phones.push(Phone {
                        id: id.to_string(),
                        name: dev.Name().unwrap_or_default().to_string(),
                    });
                }
            }
        }
        // A service can share an underlying WinRT object with an attachment.
        // Release this reference without invalidating other references.
    }
    phones.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(phones)
}

pub fn radio_on(stop: impl Fn() -> bool) -> Result<bool> {
    let adapter = timed(BluetoothAdapter::GetDefaultAsync()?, 4, &stop)?;
    Ok(timed(adapter.GetRadioAsync()?, 4, stop)?.State()?
        == windows::Devices::Radios::RadioState::On)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub paired: bool,
    pub connected: bool,
    pub session_active: bool,
}

pub fn state(info: &DeviceInformation) -> Result<State> {
    let svc = timed(GattDeviceService::FromIdAsync(&info.Id()?)?, 4, || false)?;
    let dev = svc.Device()?;
    let result = State {
        paired: dev.DeviceInformation()?.Pairing()?.IsPaired()?,
        connected: dev.ConnectionStatus()? == BluetoothConnectionStatus::Connected,
        session_active: svc.Session()?.SessionStatus()? == GattSessionStatus::Active,
    };
    let _ = svc.Close();
    Ok(result)
}

pub fn has_live_device() -> Result<bool> {
    for d in devices()? {
        if state(&d).is_ok_and(|s| s.paired && (s.connected || s.session_active)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn buffer(v: &[u8]) -> WinResult<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(v)?;
    writer.DetachBuffer()
}

// Auxiliary advertising for pairing or reconnect. The local service has no access to
// messages: an encrypted read returns only the protocol version.
pub struct Pairing {
    host: GattServiceProvider,
    local: GattLocalCharacteristic,
    token: i64,
    solicitation: BluetoothLEAdvertisementPublisher,
    error: Arc<AtomicI32>,
    status_token: i64,
}
impl Pairing {
    pub fn begin(discoverable: bool) -> Result<Self> {
        Self::begin_until(discoverable, || false)
    }
    pub fn begin_until(discoverable: bool, stop: impl Fn() -> bool) -> Result<Self> {
        if !timed(BluetoothAdapter::GetDefaultAsync()?, 5, &stop)?.IsPeripheralRoleSupported()? {
            return Err("适配器不支持外设模式，请通过系统配对".into());
        }
        let result = timed(
            GattServiceProvider::CreateAsync(GUID::from_u128(
                0xe28876f0_93d9_4ee2_bd10_9af4b72517a0,
            ))?,
            5,
            &stop,
        )?;
        if result.Error()? != BluetoothError::Success {
            return Err(format!("GATT 服务创建失败 {:?}", result.Error()?).into());
        }
        let host = result.ServiceProvider()?;
        let p = GattLocalCharacteristicParameters::new()?;
        p.SetCharacteristicProperties(GattCharacteristicProperties::Read)?;
        p.SetReadProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
        let local = timed(
            host.Service()?.CreateCharacteristicAsync(
                GUID::from_u128(0xe28876f1_93d9_4ee2_bd10_9af4b72517a0),
                &p,
            )?,
            5,
            &stop,
        )?
        .Characteristic()?;
        let token = local.ReadRequested(&TypedEventHandler::<
            GattLocalCharacteristic,
            GattReadRequestedEventArgs,
        >::new(|_, a| {
            if let Some(args) = a.as_ref() {
                let d = args.GetDeferral()?;
                let response = args
                    .GetRequestAsync()?
                    .join()
                    .and_then(|r| r.RespondWithValue(&buffer(&[1])?));
                d.Complete()?;
                response?;
            }
            Ok(())
        }))?;
        let ad = BluetoothLEAdvertisement::new()?;
        ad.DataSections()?
            .Append(&BluetoothLEAdvertisementDataSection::Create(
                0x15,
                &buffer(&SERVICE.to_le_bytes())?,
            )?)?;
        let solicitation = BluetoothLEAdvertisementPublisher::Create(&ad)?;
        let error = Arc::new(AtomicI32::new(0));
        let state = error.clone();
        let status_token = host.AdvertisementStatusChanged(&TypedEventHandler::<
            GattServiceProvider,
            GattServiceProviderAdvertisementStatusChangedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let code = args.Error()?.0;
                if code != 0 {
                    state.store(code, Ordering::Relaxed);
                }
            }
            Ok(())
        }))?;
        let pair = Self {
            host,
            local,
            token,
            solicitation,
            error,
            status_token,
        };
        let p = GattServiceProviderAdvertisingParameters::new()?;
        let pause = |steps| -> Result<()> {
            for _ in 0..steps {
                if stop() {
                    return Err("配对已取消".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        };
        p.SetIsConnectable(true)?;
        p.SetIsDiscoverable(discoverable)?;
        pair.host.StartAdvertisingWithParameters(&p)?;
        pause(6)?;
        pair.solicitation.Start()?;
        // Some Windows controllers preempt the first advertising request.
        for _ in 0..2 {
            pause(10)?;
            if pair.active()? {
                break;
            }
            let status = pair.host.AdvertisementStatus()?;
            if status == GattServiceProviderAdvertisementStatus::Aborted
                || (!discoverable
                    && matches!(
                        status,
                        GattServiceProviderAdvertisementStatus::Stopped
                            | GattServiceProviderAdvertisementStatus::Created
                    ))
            {
                pair.host.StopAdvertising()?;
                pause(4)?;
                pair.host.StartAdvertisingWithParameters(&p)?;
            }
            if !discoverable
                && matches!(
                    pair.solicitation.Status()?,
                    BluetoothLEAdvertisementPublisherStatus::Aborted
                        | BluetoothLEAdvertisementPublisherStatus::Stopped
                )
            {
                pair.solicitation.Start()?;
            }
        }
        Ok(pair)
    }
    pub fn active(&self) -> Result<bool> {
        Ok(matches!(
            self.host.AdvertisementStatus()?,
            GattServiceProviderAdvertisementStatus::Started
                | GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData
        ) && self.solicitation.Status()? == BluetoothLEAdvertisementPublisherStatus::Started)
    }
    pub fn diagnostic(&self) -> Result<String> {
        Ok(format!(
            "GATT={} solicitation={} error={}",
            match self.host.AdvertisementStatus()? {
                GattServiceProviderAdvertisementStatus::Started => "Started",
                GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData =>
                    "StartedPartial",
                GattServiceProviderAdvertisementStatus::Aborted => "Aborted",
                GattServiceProviderAdvertisementStatus::Stopped => "Stopped",
                GattServiceProviderAdvertisementStatus::Created => "Created",
                _ => "NotStarted",
            },
            match self.solicitation.Status()? {
                BluetoothLEAdvertisementPublisherStatus::Started => "Started",
                BluetoothLEAdvertisementPublisherStatus::Aborted => "Aborted",
                BluetoothLEAdvertisementPublisherStatus::Waiting => "Waiting",
                _ => "NotStarted",
            },
            self.error.load(Ordering::Relaxed)
        ))
    }
}
impl Drop for Pairing {
    fn drop(&mut self) {
        let _ = self
            .host
            .RemoveAdvertisementStatusChanged(self.status_token);
        let _ = self.solicitation.Stop();
        let _ = self.host.StopAdvertising();
        let _ = self.local.RemoveReadRequested(self.token);
    }
}

pub enum Update {
    Status(String),
    Ready(String),
    ServicesChanged,
    Remove(u32),
    Data {
        preview: Preview,
        silent: bool,
        queue_ms: f64,
        first_ms: f64,
        parse_ms: f64,
        received: Instant,
    },
}
enum Raw {
    Ns(Instant, Vec<u8>),
    Ds(Instant, Vec<u8>),
    Lost,
    ServicesChanged,
}

fn same_handles(
    old_service: u16,
    new_service: u16,
    expected: [(GUID, u16); 3],
    found: &[(GUID, u16)],
) -> bool {
    old_service == new_service && expected.iter().all(|pair| found.contains(pair))
}

// Never query the cache between an ANCS request and its last response fragment.
fn refresh_due(
    pending: &mut bool,
    in_flight: Option<Duration>,
    check: impl FnOnce() -> Result<bool>,
) -> Result<bool> {
    if in_flight.is_some_and(|age| age > Duration::from_secs(4)) {
        return Err("属性响应超时，将重新订阅".into());
    }
    if !*pending || in_flight.is_some() {
        return Ok(false);
    }
    if !check().unwrap_or(false) {
        return Err("通知服务已变化".into());
    }
    *pending = false;
    Ok(true)
}

struct Link {
    svc: GattDeviceService,
    session: GattSession,
    dev: BluetoothLEDevice,
    handlers: Vec<(GattCharacteristic, i64)>,
    connection: Option<i64>,
    services: Option<i64>,
}
impl Drop for Link {
    fn drop(&mut self) {
        for (c, t) in self.handlers.drain(..) {
            let _ = c.RemoveValueChanged(t);
        }
        if let Some(t) = self.connection {
            let _ = self.dev.RemoveConnectionStatusChanged(t);
        }
        if let Some(t) = self.services {
            let _ = self.dev.RemoveGattServicesChanged(t);
        }
        // The supervisor may still hold the device and the same GATT session.
        // Drop COM references; Close would invalidate them across retries.
    }
}
impl Link {
    // Windows reports changes for the entire device, including optional services.
    // Keep the notification stream only when the cache still identifies the same ANCS.
    fn same_ancs(
        &self,
        expected: [&GattCharacteristic; 3],
        stop: impl Fn() -> bool,
    ) -> Result<bool> {
        let found = timed(
            self.dev.GetGattServicesForUuidWithCacheModeAsync(
                GUID::from_u128(SERVICE),
                BluetoothCacheMode::Cached,
            )?,
            1,
            &stop,
        )?;
        if found.Status()? != GattCommunicationStatus::Success || found.Services()?.Size()? != 1 {
            return Ok(false);
        }
        let svc = found.Services()?.GetAt(0)?;
        let found = timed(
            svc.GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Cached)?,
            1,
            stop,
        )?;
        if found.Status()? != GattCommunicationStatus::Success {
            return Ok(false);
        }
        let chars = found.Characteristics()?;
        let identity =
            |c: &GattCharacteristic| -> Result<_> { Ok((c.Uuid()?, c.AttributeHandle()?)) };
        let [ns, ds, cp] = expected;
        let mut cached = Vec::new();
        for i in 0..chars.Size()? {
            cached.push(identity(&chars.GetAt(i)?)?);
        }
        Ok(same_handles(
            self.svc.AttributeHandle()?,
            svc.AttributeHandle()?,
            [identity(ns)?, identity(ds)?, identity(cp)?],
            &cached,
        ))
    }
    fn open(info: &DeviceInformation) -> Result<Self> {
        let svc = timed(GattDeviceService::FromIdAsync(&info.Id()?)?, 6, || false)
            .map_err(|_| "ANCS 无法打开，请确认设备已配对并授权")?;
        let dev = svc.Device()?;
        Self::from_service(dev, svc)
    }
    fn from_service(dev: BluetoothLEDevice, svc: GattDeviceService) -> Result<Self> {
        let session = svc.Session()?;
        if session.CanMaintainConnection()? {
            session.SetMaintainConnection(true)?;
        }
        Ok(Self {
            svc,
            session,
            dev,
            handlers: Vec::new(),
            connection: None,
            services: None,
        })
    }
    fn describe(&self) -> String {
        let ci = self
            .dev
            .GetConnectionParameters()
            .and_then(|p| p.ConnectionInterval())
            .ok()
            .filter(|i| *i > 0)
            .map(|i| format!("{} ms", f32::from(i) * 1.25))
            .unwrap_or_else(|| "未知".into());
        format!(
            "CI {}  ·  MTU {}",
            ci,
            self.session.MaxPduSize().unwrap_or_default()
        )
    }
    fn register(
        &mut self,
        c: &GattCharacteristic,
        ns: bool,
        tx: SyncSender<Raw>,
        overflow: Arc<AtomicBool>,
        stop: impl Fn() -> bool,
    ) -> Result<()> {
        let h = c.ValueChanged(&TypedEventHandler::<
            GattCharacteristic,
            GattValueChangedEventArgs,
        >::new(move |_, a| {
            let time = Instant::now();
            if let Some(a) = a.as_ref() {
                let reader = DataReader::FromBuffer(&a.CharacteristicValue()?)?;
                let mut data = vec![0; reader.UnconsumedBufferLength()? as usize];
                reader.ReadBytes(&mut data)?;
                if tx
                    .try_send(if ns {
                        Raw::Ns(time, data)
                    } else {
                        Raw::Ds(time, data)
                    })
                    .is_err()
                {
                    overflow.store(true, Ordering::Release);
                }
            }
            Ok(())
        }))?;
        self.handlers.push((c.clone(), h));
        let result = timed(
            c.WriteClientCharacteristicConfigurationDescriptorWithResultAsync(
                GattClientCharacteristicConfigurationDescriptorValue::Notify,
            )?,
            8,
            stop,
        )?;
        let status = result.Status()?;
        if status != GattCommunicationStatus::Success {
            let channel = if ns { "NS" } else { "DS" };
            let detail = match status {
                GattCommunicationStatus::Unreachable => {
                    "通知用的低功耗蓝牙未接通。请在 iPhone 设置中关闭再开启蓝牙。".to_owned()
                }
                GattCommunicationStatus::AccessDenied => {
                    "访问被拒绝，请检查 Windows 蓝牙权限及手机的共享系统通知。".to_owned()
                }
                _ => match result.ProtocolError().and_then(|e| e.Value()).ok() {
                    Some(5 | 8 | 15) => {
                        "手机要求认证或授权，请解锁并确认允许共享系统通知。".to_owned()
                    }
                    Some(code) => format!("蓝牙协议错误 ATT 0x{code:02X}，请重新连接。"),
                    None => format!("蓝牙通信错误 {}，请重新连接。", status.0),
                },
            };
            return Err(format!("{channel} 订阅失败：{detail}").into());
        }
        Ok(())
    }
}

pub fn listen(
    info: &DeviceInformation,
    refresh: bool,
    stop: impl Fn() -> bool,
    mut emit: impl FnMut(Update),
) -> Result<()> {
    let link = Link::open(info)?;
    // The command-line probe starts from a registered service. The desktop
    // supervisor instead starts its bounded solicitation *before* discovery.
    let mut host = if link.dev.ConnectionStatus()? != BluetoothConnectionStatus::Connected {
        Pairing::begin_until(false, &stop).ok()
    } else {
        None
    };
    run_link(link, refresh, stop, |event| {
        if matches!(event, Update::Ready(_)) {
            host = None;
        }
        emit(event);
    })
}

// Owned by the supervisor, not by an individual subscription attempt. Windows
// can complete the connection while discovery is backing off between attempts.
pub struct Attachment {
    phone: Phone,
    dev: BluetoothLEDevice,
    keep: Option<GattSession>,
    connection_token: Option<i64>,
    session_token: Option<i64>,
    disconnects: Arc<AtomicUsize>,
}
impl Attachment {
    pub fn open(phone: &Phone, stop: impl Fn() -> bool) -> Result<Self> {
        Self::open_observed(&phone.id, stop, |_, _| {})
    }
    pub fn open_observed(
        id: &str,
        stop: impl Fn() -> bool,
        notify: impl Fn(&Phone, bool) + Send + Sync + 'static,
    ) -> Result<Self> {
        let dev = timed(
            BluetoothLEDevice::FromIdAsync(&windows::core::HSTRING::from(id))?,
            5,
            &stop,
        )?;
        if !dev.DeviceId()?.to_string().eq_ignore_ascii_case(id)
            || !dev.DeviceInformation()?.Pairing()?.IsPaired()?
        {
            return Err("手机配对已失效".into());
        }
        let name = dev.Name().unwrap_or_default().to_string();
        let phone = Phone {
            id: id.to_owned(),
            name: if name.is_empty() {
                "iPhone".into()
            } else {
                name
            },
        };
        // Subscribe before sampling, including the entire discovery and retry
        // window. ANCS authorization can take seconds after LE connects.
        let observed = phone.clone();
        let notify = Arc::new(move |online| notify(&observed, online));
        let changed = notify.clone();
        // Invalidate queued media actions in the callback, even if the link is
        // already back by the time the notification worker handles Raw::Lost.
        let disconnects = Arc::new(AtomicUsize::new(0));
        let losses = disconnects.clone();
        let connection_token = dev.ConnectionStatusChanged(&TypedEventHandler::<
            BluetoothLEDevice,
            windows::core::IInspectable,
        >::new(move |d, _| {
            if let Some(status) = d.as_ref().and_then(|d| d.ConnectionStatus().ok()) {
                if status != BluetoothConnectionStatus::Connected {
                    losses.fetch_add(1, Ordering::Release);
                }
                changed(status == BluetoothConnectionStatus::Connected);
            }
            Ok(())
        }))?;
        if dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected) {
            notify(true);
        }
        let keep = (|| -> Result<GattSession> {
            let session = timed(
                GattSession::FromDeviceIdAsync(&dev.BluetoothDeviceId()?)?,
                4,
                &stop,
            )?;
            if session.CanMaintainConnection()? {
                session.SetMaintainConnection(true)?;
            }
            Ok(session)
        })()
        .ok();
        let active = notify.clone();
        let session_token = keep.as_ref().and_then(|s| {
            s.SessionStatusChanged(&TypedEventHandler::<
                GattSession,
                GattSessionStatusChangedEventArgs,
            >::new(move |session, _| {
                if session.as_ref().and_then(|s| s.SessionStatus().ok())
                    == Some(GattSessionStatus::Active)
                {
                    active(true);
                }
                Ok(())
            }))
            .ok()
        });
        Ok(Self {
            phone,
            dev,
            keep,
            connection_token: Some(connection_token),
            session_token,
            disconnects,
        })
    }
    pub fn matches_id(&self, id: &str) -> bool {
        self.phone.id.eq_ignore_ascii_case(id)
            && self.dev.ConnectionStatus().is_ok()
            && self.keep.as_ref().is_none_or(|s| s.SessionStatus().is_ok())
    }
    pub fn phone(&self) -> &Phone {
        &self.phone
    }
    pub fn paired(&self) -> Result<bool> {
        Ok(self.dev.DeviceInformation()?.Pairing()?.IsPaired()?)
    }
    pub fn ble_connected(&self) -> bool {
        self.dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected)
    }
    pub fn connected(&self) -> bool {
        self.ble_connected()
            || self.keep.as_ref().and_then(|s| s.SessionStatus().ok())
                == Some(GattSessionStatus::Active)
    }
    pub fn listen(
        &self,
        uncached: bool,
        stop: impl Fn() -> bool,
        mut emit: impl FnMut(Update),
    ) -> Result<()> {
        let dev = &self.dev;
        if !self.paired()? {
            return Err("手机配对已失效".into());
        }
        let mode = if uncached {
            BluetoothCacheMode::Uncached
        } else {
            BluetoothCacheMode::Cached
        };
        emit(Update::Status(
            if uncached {
                "正在主动发现手机通知服务…"
            } else {
                "正在恢复上次连接…"
            }
            .into(),
        ));
        let discovered = timed(
            dev.GetGattServicesForUuidWithCacheModeAsync(GUID::from_u128(SERVICE), mode)?,
            12,
            &stop,
        )?;
        if stop() {
            return Ok(());
        }
        if discovered.Status()? == GattCommunicationStatus::AccessDenied {
            return Err("请允许共享系统通知".into());
        }
        if discovered.Status()? == GattCommunicationStatus::Unreachable {
            return Err("已配对的 iPhone 暂不可达，正在等待蓝牙恢复".into());
        }
        if discovered.Status()? != GattCommunicationStatus::Success
            || discovered.Services()?.Size()? == 0
        {
            return Err("未发现通知服务，请让手机靠近电脑并允许共享系统通知".into());
        }
        let svc = discovered.Services()?.GetAt(0)?;
        let status = timed(
            svc.OpenAsync(GattSharingMode::SharedReadAndWrite)?,
            6,
            &stop,
        )?;
        match status {
            GattOpenStatus::Success | GattOpenStatus::AlreadyOpened => {}
            GattOpenStatus::SharingViolation => return Err("通知服务被其他蓝牙客户端独占".into()),
            GattOpenStatus::AccessDenied => return Err("Windows 拒绝访问通知服务".into()),
            _ => return Err(format!("打开通知服务失败（{}）", status.0).into()),
        }
        let link = Link::from_service(dev.clone(), svc)?;
        run_link(link, uncached, stop, emit)
    }
}
impl Drop for Attachment {
    fn drop(&mut self) {
        if let Some(token) = self.connection_token.take() {
            let _ = self.dev.RemoveConnectionStatusChanged(token);
        }
        if let Some(s) = self.keep.take() {
            if let Some(token) = self.session_token.take() {
                let _ = s.RemoveSessionStatusChanged(token);
            }
            let _ = s.SetMaintainConnection(false);
        }
    }
}

fn run_link(
    mut link: Link,
    refresh: bool,
    stop: impl Fn() -> bool,
    mut emit: impl FnMut(Update),
) -> Result<()> {
    let offline = link.dev.ConnectionStatus()? != BluetoothConnectionStatus::Connected;
    // Re-discover the phone's service instead of relying solely on the cached
    // service path. An iPhone reconnect can change the GATT service instance.
    if refresh && offline && !stop() {
        let fresh = timed(
            link.dev.GetGattServicesForUuidWithCacheModeAsync(
                GUID::from_u128(SERVICE),
                BluetoothCacheMode::Uncached,
            )?,
            10,
            &stop,
        )?;
        if fresh.Status()? == GattCommunicationStatus::Success && fresh.Services()?.Size()? > 0 {
            let svc = fresh.Services()?.GetAt(0)?;
            let session = svc.Session()?;
            let _ = link.session.SetMaintainConnection(false);
            link.session = session;
            link.svc = svc;
            if link.session.CanMaintainConnection()? {
                link.session.SetMaintainConnection(true)?;
            }
        } else if link.dev.ConnectionStatus()? != BluetoothConnectionStatus::Connected {
            return Err(
                "低功耗蓝牙未接通。请在 iPhone「设置 → 蓝牙」关闭再开启蓝牙，点选电脑。".into(),
            );
        }
    }
    if stop() {
        return Ok(());
    }
    let mode = if refresh {
        BluetoothCacheMode::Uncached
    } else {
        BluetoothCacheMode::Cached
    };
    emit(Update::Status(
        if refresh {
            "正在重新发现手机上的 ANCS 服务…"
        } else {
            "正在读取 Windows 保存的 ANCS 服务…"
        }
        .into(),
    ));
    let found = timed(
        link.svc.GetCharacteristicsWithCacheModeAsync(mode)?,
        10,
        &stop,
    )?;
    if found.Status()? != GattCommunicationStatus::Success {
        if found.Status()? == GattCommunicationStatus::Unreachable {
            return Err(
                "已登记的 iPhone 暂不可达。在手机蓝牙页点选电脑，确认已连接并开启共享。".into(),
            );
        }
        return Err(format!(
            "ANCS 不可达 ({})，请确认手机在附近并已授权",
            found.Status()?.0
        )
        .into());
    }
    let chars = found.Characteristics()?;
    let find = |uuid| -> Result<GattCharacteristic> {
        for n in 0..chars.Size()? {
            let c = chars.GetAt(n)?;
            if c.Uuid()? == GUID::from_u128(uuid) {
                return Ok(c);
            }
        }
        Err("ANCS 缺少必要特征".into())
    };
    let ns = find(NS)?;
    let ds = find(DS)?;
    let cp = find(CP)?;
    let (tx, rx) = mpsc::sync_channel(256);
    let overflow = Arc::new(AtomicBool::new(false));
    let disconnected = tx.clone();
    let lost_overflow = overflow.clone();
    link.connection = Some(link.dev.ConnectionStatusChanged(&TypedEventHandler::<
        BluetoothLEDevice,
        windows::core::IInspectable,
    >::new(move |dev, _| {
        if dev.as_ref().and_then(|d| d.ConnectionStatus().ok())
            != Some(BluetoothConnectionStatus::Connected)
            && disconnected.try_send(Raw::Lost).is_err()
        {
            lost_overflow.store(true, Ordering::Release);
        }
        Ok(())
    }))?);
    let changed = tx.clone();
    let changed_overflow = overflow.clone();
    link.services = Some(
        link.dev
            .GattServicesChanged(&TypedEventHandler::new(move |_, _| {
                if changed.try_send(Raw::ServicesChanged).is_err() {
                    changed_overflow.store(true, Ordering::Release);
                }
                Ok(())
            }))?,
    );
    if stop() {
        return Ok(());
    }
    emit(Update::Status("正在订阅通知数据通道（DS）…".into()));
    link.register(&ds, false, tx.clone(), overflow.clone(), &stop)?;
    emit(Update::Status("正在订阅通知事件通道（NS）…".into()));
    link.register(&ns, true, tx, overflow.clone(), &stop)?;
    if link.session.SessionStatus()? != GattSessionStatus::Active
        && link.dev.ConnectionStatus()? != BluetoothConnectionStatus::Connected
    {
        return Err("订阅返回时低功耗蓝牙已断开".into());
    }
    emit(Update::Ready(link.describe()));
    let mut engine = Engine::default();
    let mut sent = None;
    let mut first = None;
    let mut closed_since = None;
    let mut services_changed = false;
    while !stop() {
        if overflow.load(Ordering::Acquire) {
            return Err("回调积压，重建会话".into());
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Raw::Lost) | Err(RecvTimeoutError::Disconnected) => {
                return Err("连接或服务已变化".into())
            }
            Ok(Raw::ServicesChanged) => services_changed = true,
            Ok(Raw::Ns(t, b)) => {
                if let Some(id) = engine.event(&b, t)? {
                    emit(Update::Remove(id));
                }
            }
            Ok(Raw::Ds(t, b)) => {
                let Some(start) = sent else { continue };
                let first_byte = *first.get_or_insert(t);
                if let Some((e, preview)) = engine.push(&b)? {
                    sent = None;
                    if let Some(preview) = preview {
                        emit(Update::Data {
                            preview,
                            silent: e.silent,
                            queue_ms: ms(start, e.received),
                            first_ms: ms(first_byte, start),
                            parse_ms: ms(Instant::now(), e.received),
                            received: e.received,
                        });
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // A missed disconnect callback can leave a stale Active session.
                // Tolerate a brief lag between Windows' two status signals.
                let session = link.session.SessionStatus()? == GattSessionStatus::Active;
                let ble = link.dev.ConnectionStatus()? == BluetoothConnectionStatus::Connected;
                if session && ble {
                    closed_since = None;
                } else if (!session && !ble)
                    || closed_since.get_or_insert_with(Instant::now).elapsed()
                        >= Duration::from_secs(2)
                {
                    return Err("蓝牙已断开".into());
                }
            }
        }
        if refresh_due(&mut services_changed, sent.map(|s| s.elapsed()), || {
            link.same_ancs([&ns, &ds, &cp], &stop)
        })? {
            emit(Update::ServicesChanged);
        }
        if let Some(e) = engine.start() {
            let req = buffer(&request(e.uid))?;
            first = None;
            sent = Some(Instant::now());
            let reply = timed(
                cp.WriteValueWithResultAndOptionAsync(&req, GattWriteOption::WriteWithResponse)?,
                4,
                &stop,
            )?;
            if reply.Status()? != GattCommunicationStatus::Success {
                if reply.ProtocolError().and_then(|e| e.Value()).ok() == Some(0xa2) {
                    engine.abort();
                    sent = None;
                } else {
                    return Err("属性读取失败，请检查授权或关闭其他 ANCS 客户端后重试".into());
                }
            }
        }
    }
    Ok(())
}
fn ms(end: Instant, start: Instant) -> f64 {
    end.saturating_duration_since(start).as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancs_requires_matching_service_uuids_and_handles_in_any_order() {
        let old = [
            (GUID::from_u128(NS), 1),
            (GUID::from_u128(DS), 2),
            (GUID::from_u128(CP), 3),
        ];
        let [ns, ds, cp] = old;
        assert!(same_handles(4, 4, old, &[ds, cp, ns]));
        assert!(!same_handles(4, 5, old, &old));
        assert!(!same_handles(4, 4, old, &[ns, ds]));
        assert!(!same_handles(4, 4, old, &[ns, ds, (cp.0, 9)]));
        assert!(!same_handles(4, 4, old, &[ns, ds, (ds.0, 3)]));
    }

    #[test]
    fn service_changes_wait_for_ancs_and_refresh_once_or_rebuild() {
        let mut pending = true;
        assert!(!refresh_due(
            &mut pending,
            Some(Duration::from_secs(1)),
            || unreachable!()
        )
        .unwrap());
        assert!(pending);
        assert!(refresh_due(&mut pending, None, || Ok(true)).unwrap());
        assert!(!refresh_due(&mut pending, None, || unreachable!()).unwrap());
        pending = true;
        assert!(refresh_due(
            &mut pending,
            Some(Duration::from_secs(5)),
            || unreachable!()
        )
        .is_err());
        assert!(refresh_due(&mut pending, None, || Ok(false)).is_err());
        assert!(refresh_due(&mut pending, None, || Err("cache failure".into())).is_err());
    }
}
