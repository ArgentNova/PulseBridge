use super::{buffer, timed, Attachment, Result};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::GUID,
    Devices::Bluetooth::{BluetoothCacheMode, GenericAttributeProfile::*},
    Foundation::TypedEventHandler,
    Storage::Streams::DataReader,
};

const SERVICE: GUID = GUID::from_u128(0x89d3502b_0f36_433a_8ef4_c502ad55f8dc);
const REMOTE: GUID = GUID::from_u128(0x9b3c81d8_57b1_4a8a_b8df_0e56f7ca51c2);
const ENTITY_UPDATE: GUID = GUID::from_u128(0x2f7cabce_808d_411f_9a0c_bb92ba96c102);
const PLAYER_PLAYBACK: [u8; 2] = [0, 1];
const PLAYER_VOLUME: [u8; 2] = [0, 2];
const TRACK_TITLE: [u8; 2] = [2, 2];
const TRACK_ARTIST: [u8; 2] = [2, 0];
const UPDATE_CAPACITY: usize = 64;
const COMMAND_TTL: Duration = Duration::from_secs(2);
const READ_BUDGET: Duration = Duration::from_millis(1250);
const ATTRIBUTE: GUID = GUID::from_u128(0xc6b2f38c_23ab_46d8_a6ab_a3a870bbd5d7);

fn read_attribute(
    c: &GattCharacteristic,
    attribute: &[u8; 2],
    stop: impl Fn() -> bool,
) -> Result<Vec<u8>> {
    write(c, attribute, "Select AMS attribute", &stop)?;
    let reply = timed(
        c.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?,
        3,
        stop,
    )?;
    check_status("Read AMS attribute", reply.Status()?)?;
    let reader = DataReader::FromBuffer(&reply.Value()?)?;
    let mut bytes = vec![0; reader.UnconsumedBufferLength()? as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Command {
    Play = 0,
    Pause = 1,
    Toggle = 2,
    Next = 3,
    Previous = 4,
    VolumeUp = 5,
    VolumeDown = 6,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Playback {
    Paused,
    Playing,
    Rewinding,
    FastForwarding,
}

// Keep metadata out of Debug and diagnostics. None and an empty list differ:
// a connected player can omit the initial notification entirely.
#[derive(Clone, Default, Eq, PartialEq)]
pub struct Player {
    pub playback: Option<Playback>,
    pub volume: Option<u8>,
    pub title: String,
    pub artist: String,
    available: Option<Vec<Command>>,
}

pub const BUTTON_COUNT: usize = 5;

impl Player {
    pub fn buttons(&self) -> [Option<Command>; BUTTON_COUNT] {
        let allowed = |command| {
            self.available.as_ref().map_or(
                matches!(self.playback, Some(Playback::Playing | Playback::Paused)),
                |list| list.contains(&command),
            )
        };
        let center = match self.playback {
            Some(Playback::Playing) => Some(Command::Pause),
            Some(Playback::Paused) => Some(Command::Play),
            _ => None,
        };
        [
            allowed(Command::Previous).then_some(Command::Previous),
            center.filter(|c| allowed(*c)).or_else(|| {
                (self.available.is_some() && allowed(Command::Toggle)).then_some(Command::Toggle)
            }),
            allowed(Command::Next).then_some(Command::Next),
            allowed(Command::VolumeDown).then_some(Command::VolumeDown),
            allowed(Command::VolumeUp).then_some(Command::VolumeUp),
        ]
    }

    fn apply(&mut self, key: [u8; 2], bytes: &[u8]) {
        let text = || {
            String::from_utf8_lossy(bytes)
                .chars()
                .filter(|c| !c.is_control())
                .take(512)
                .collect()
        };
        match key {
            PLAYER_PLAYBACK => self.playback = playback(bytes),
            PLAYER_VOLUME => {
                self.volume = std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|v| (0.0..=1.0).contains(v))
                    .map(|v| (v * 100.).round() as u8);
            }
            TRACK_TITLE => self.title = text(),
            TRACK_ARTIST => self.artist = text(),
            _ => {}
        }
    }
}

pub struct Controls {
    pub player: Player,
    sender: mpsc::SyncSender<Press>,
}

struct Press {
    at: Instant,
    command: Command,
    playback: Option<Playback>,
}

pub struct Requests(mpsc::Receiver<Press>);

impl Requests {
    pub fn next_allowed(&self, player: &Player) -> Option<Command> {
        while let Ok(Press {
            at,
            command,
            playback,
        }) = self.0.try_recv()
        {
            if at.elapsed() < COMMAND_TTL
                && player.buttons().contains(&Some(command))
                && (command != Command::Toggle || playback == player.playback)
            {
                return Some(command);
            }
        }
        None
    }
}

impl Controls {
    pub fn channel(player: Player) -> (Self, Requests) {
        let (sender, receiver) = mpsc::sync_channel(16);
        (Self { player, sender }, Requests(receiver))
    }

    pub fn press(&self, button: usize) {
        if let Some(Some(command)) = self.player.buttons().get(button) {
            let _ = self.sender.try_send(Press {
                at: Instant::now(),
                command: *command,
                playback: self.player.playback,
            });
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Observation {
    Commands(Vec<Command>),
    Playback(Playback),
    VolumeUpdated,
    TrackTitleUpdated,
    TrackArtistUpdated,
    RefreshingSubscriptions,
    CommandForwarded(Command),
    CommandRejected(Command),
    CommandWithdrawn(Command),
}

// Both values can invalidate a queued press. Coalesce them outside the bounded
// metadata queue and serialize their arrival with starting a remote write.
#[derive(Default)]
struct CommandState {
    available: Option<Vec<Command>>,
    playback_packet: Option<Vec<u8>>,
}

#[derive(Default)]
struct Capabilities(Mutex<CommandState>);

impl Capabilities {
    fn replace(&self, bytes: &[u8]) {
        self.0.lock().unwrap().available = Some(commands(bytes));
    }

    fn entity(&self, tx: &mpsc::SyncSender<Vec<u8>>, bytes: Vec<u8>) -> bool {
        if bytes.len() >= 3 && bytes.starts_with(&PLAYER_PLAYBACK) {
            self.0.lock().unwrap().playback_packet = Some(bytes);
            true
        } else {
            tx.try_send(bytes).is_ok()
        }
    }

    fn take_playback(&self) -> Option<Vec<u8>> {
        self.0.lock().unwrap().playback_packet.take()
    }

    fn update(&self, player: &mut Player) -> Option<Observation> {
        let latest = self.0.lock().unwrap();
        if latest.available == player.available {
            return None;
        }
        player.available.clone_from(&latest.available);
        player.available.clone().map(Observation::Commands)
    }

    // Serialize the final capability check with starting the async write only.
    // Never wait for a GATT response while holding the callback's lock.
    fn begin<T>(
        &self,
        command: Command,
        expected: Option<Playback>,
        start: impl FnOnce() -> Result<T>,
    ) -> Result<Option<T>> {
        let latest = self.0.lock().unwrap();
        if latest
            .available
            .as_ref()
            .is_some_and(|list| !list.contains(&command))
        {
            return Ok(None);
        }
        // A callback can arrive even after the session selected a command.
        // Ignore matching position updates; a truncated state is not evidence
        // that Toggle still means the same thing.
        if let Some(packet) = &latest.playback_packet {
            let state = playback(&packet[3..]);
            if (command == Command::Toggle || latest.available.is_none())
                && (packet[2] & 1 != 0 || state.is_none() || state != expected)
            {
                return Ok(None);
            }
        }
        start().map(Some)
    }
}

fn commands(bytes: &[u8]) -> Vec<Command> {
    [
        Command::Play,
        Command::Pause,
        Command::Toggle,
        Command::Next,
        Command::Previous,
        Command::VolumeUp,
        Command::VolumeDown,
    ]
    .into_iter()
    .filter(|command| bytes.contains(&(*command as u8)))
    .collect()
}

fn playback(value: &[u8]) -> Option<Playback> {
    let (state, _) = std::str::from_utf8(value).ok()?.split_once(',')?;
    match state {
        "0" => Some(Playback::Paused),
        "1" => Some(Playback::Playing),
        "2" => Some(Playback::Rewinding),
        "3" => Some(Playback::FastForwarding),
        _ => None,
    }
}

struct Subscription(GattCharacteristic, i64);

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.0.RemoveValueChanged(self.1);
    }
}

fn check_status(stage: &str, status: GattCommunicationStatus) -> Result<()> {
    if status == GattCommunicationStatus::Success {
        return Ok(());
    }
    Err(format!("{stage} failed (GATT status {})", status.0).into())
}

fn write(
    characteristic: &GattCharacteristic,
    bytes: &[u8],
    stage: &str,
    stop: impl Fn() -> bool,
) -> Result<()> {
    if stop() {
        return Err("AMS session ended before write".into());
    }
    let result = timed(
        characteristic.WriteValueWithResultAndOptionAsync(
            &buffer(bytes)?,
            GattWriteOption::WriteWithResponse,
        )?,
        4,
        stop,
    )
    .map_err(|_| format!("{stage} did not complete"))?;
    check_status(stage, result.Status()?)
}

fn configure_notifications(
    characteristic: &GattCharacteristic,
    value: GattClientCharacteristicConfigurationDescriptorValue,
    stop: impl Fn() -> bool,
) -> Result<()> {
    if stop() {
        return Err("AMS session ended before subscription change".into());
    }
    let result = timed(
        characteristic.WriteClientCharacteristicConfigurationDescriptorWithResultAsync(value)?,
        5,
        stop,
    )
    .map_err(|_| "AMS subscription change did not complete")?;
    check_status("AMS subscription change", result.Status()?)
}

fn renew_notifications(characteristic: &GattCharacteristic, stop: impl Fn() -> bool) -> Result<()> {
    configure_notifications(
        characteristic,
        GattClientCharacteristicConfigurationDescriptorValue::None,
        &stop,
    )?;
    configure_notifications(
        characteristic,
        GattClientCharacteristicConfigurationDescriptorValue::Notify,
        stop,
    )
}

/// The CLI waits for an explicit command list. Its diagnostic output never includes titles.
pub fn probe(
    attachment: &Attachment,
    mut command: Option<Command>,
    stop: impl Fn() -> bool,
    mut observe: impl FnMut(Observation),
) -> Result<()> {
    let mut advertised = false;
    let mut observed = false;
    let mut rejected = false;
    let mut withdrawn = false;
    run(
        attachment,
        stop,
        |event| {
            advertised |= matches!(event, Observation::Commands(_));
            observed |= !matches!(event, Observation::RefreshingSubscriptions);
            rejected |= matches!(event, Observation::CommandRejected(_));
            withdrawn |= matches!(event, Observation::CommandWithdrawn(_));
            observe(event);
        },
        |player| {
            if command.is_some_and(|c| {
                player
                    .available
                    .as_ref()
                    .is_some_and(|list| list.contains(&c))
            }) {
                command.take()
            } else {
                None
            }
        },
    )?;
    if withdrawn {
        return Err("Player state or available commands changed; nothing was sent".into());
    }
    if rejected {
        return Err("The iPhone rejected the requested command".into());
    }
    if command.is_some() {
        return Err(if advertised {
            "The player did not advertise the requested command; nothing was sent"
        } else {
            "No AMS command list arrived; nothing was sent"
        }
        .into());
    }
    if !observed {
        return Err("No AMS updates arrived".into());
    }
    Ok(())
}

/// Each subscription owns a separate command receiver. Never carry a press across reconnects.
pub fn listen(
    attachment: &Attachment,
    stop: impl Fn() -> bool,
    mut publish: impl FnMut(Controls),
) -> Result<()> {
    let (controls, requests) = Controls::channel(Player::default());
    let mut last = None;
    run(
        attachment,
        stop,
        |_| {},
        |player| {
            if last.as_ref() != Some(player) {
                last = Some(player.clone());
                publish(Controls {
                    player: player.clone(),
                    sender: controls.sender.clone(),
                });
            }
            requests.next_allowed(player)
        },
    )
}

fn run(
    attachment: &Attachment,
    stop: impl Fn() -> bool,
    observe: impl FnMut(Observation),
    next: impl FnMut(&Player) -> Option<Command>,
) -> Result<()> {
    let disconnects = attachment.disconnects.load(Ordering::Acquire);
    let stop = || stop() || attachment.disconnects.load(Ordering::Acquire) != disconnects;
    if stop() {
        return Err("AMS session ended before discovery".into());
    }
    let found = timed(
        attachment
            .dev
            .GetGattServicesForUuidWithCacheModeAsync(SERVICE, BluetoothCacheMode::Uncached)?,
        8,
        stop,
    )
    .map_err(|_| "AMS discovery did not complete")?;
    check_status("AMS discovery", found.Status()?)?;
    let services = found.Services()?;
    if services.Size()? == 0 {
        return Err("The connected iPhone did not publish AMS".into());
    }
    let service = services.GetAt(0)?;
    let opened = timed(
        service.OpenAsync(GattSharingMode::SharedReadAndWrite)?,
        5,
        stop,
    )
    .map_err(|_| "AMS shared open did not complete")?;
    if !matches!(
        opened,
        GattOpenStatus::Success | GattOpenStatus::AlreadyOpened
    ) {
        return Err(format!("AMS shared open failed (status {})", opened.0).into());
    }

    let found = timed(
        service.GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached)?,
        5,
        stop,
    )
    .map_err(|_| "AMS characteristic discovery did not complete")?;
    check_status("AMS characteristic discovery", found.Status()?)?;
    let characteristics = found.Characteristics()?;
    let find = |uuid| -> Result<GattCharacteristic> {
        for index in 0..characteristics.Size()? {
            let characteristic = characteristics.GetAt(index)?;
            if characteristic.Uuid()? == uuid {
                return Ok(characteristic);
            }
        }
        Err("AMS is missing Remote Command or Entity Update".into())
    };
    let remote = find(REMOTE)?;
    let update = find(ENTITY_UPDATE)?;
    let attribute = find(ATTRIBUTE).ok();
    let (tx, rx) = mpsc::sync_channel(UPDATE_CAPACITY);
    let capabilities = Arc::new(Capabilities::default());
    let overflow = Arc::new(AtomicBool::new(false));
    let register = |characteristic: &GattCharacteristic, is_remote| -> Result<Subscription> {
        let tx = tx.clone();
        let capabilities = capabilities.clone();
        let overflow = overflow.clone();
        let token = characteristic.ValueChanged(&TypedEventHandler::<
            GattCharacteristic,
            GattValueChangedEventArgs,
        >::new(move |_, args| {
            let reader = DataReader::FromBuffer(&args.ok()?.CharacteristicValue()?)?;
            let mut bytes = vec![0; reader.UnconsumedBufferLength()? as usize];
            reader.ReadBytes(&mut bytes)?;
            if is_remote {
                capabilities.replace(&bytes);
            } else if !capabilities.entity(&tx, bytes) {
                overflow.store(true, Ordering::Release);
            }
            Ok(())
        }))?;
        let subscription = Subscription(characteristic.clone(), token);
        configure_notifications(
            characteristic,
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
            stop,
        )?;
        Ok(subscription)
    };
    let _remote = register(&remote, true)?;
    let _update = register(&update, false)?;
    let register_entities = || {
        write(&update, &[0, 1, 2], "Register playback and volume", stop)?;
        write(&update, &[2, 2, 0], "Register track updates", stop)
    };
    register_entities()?;

    let result = session(
        (&rx, &capabilities),
        || stop() || overflow.load(Ordering::Acquire),
        |key| {
            // Limit the combined select + read wait so a press during an optional
            // read still has time to run before its two-second expiry.
            let started = Instant::now();
            read_attribute(attribute.as_ref()?, &key, || {
                stop() || started.elapsed() >= READ_BUDGET
            })
            .ok()
        },
        || {
            renew_notifications(&update, stop)?;
            register_entities()
        },
        |action, expected| {
            if !attachment.ble_connected() || overflow.load(Ordering::Acquire) {
                return Err("AMS disconnected or observations lost".into());
            }
            let stage = "Forward media command";
            let payload = buffer(&[action as u8])?;
            let Some(write) = capabilities.begin(action, expected, || {
                if stop() || overflow.load(Ordering::Acquire) {
                    return Err("AMS session ended before write".into());
                }
                Ok(remote.WriteValueWithResultAndOptionAsync(
                    &payload,
                    GattWriteOption::WriteWithResponse,
                )?)
            })?
            else {
                return Ok(Observation::CommandWithdrawn(action));
            };
            let status = timed(write, 4, stop)
                .map_err(|_| "Forward media command did not complete")?
                .Status()?;
            // A player can reject an individual command. Don't retry it or tear
            // down the subscription when other controls may still work.
            if status == GattCommunicationStatus::ProtocolError {
                return Ok(Observation::CommandRejected(action));
            }
            check_status(stage, status)?;
            Ok(Observation::CommandForwarded(action))
        },
        observe,
        next,
    );
    if overflow.load(Ordering::Acquire) {
        return Err("AMS observations overflowed".into());
    }
    result
}

fn apply_attribute(player: &mut Player, key: [u8; 2], value: &[u8]) -> Option<Observation> {
    player.apply(key, value);
    match key {
        PLAYER_PLAYBACK => player.playback.map(Observation::Playback),
        PLAYER_VOLUME => player.volume.map(|_| Observation::VolumeUpdated),
        TRACK_TITLE => Some(Observation::TrackTitleUpdated),
        TRACK_ARTIST => Some(Observation::TrackArtistUpdated),
        _ => None,
    }
}

fn session(
    (rx, capabilities): (&mpsc::Receiver<Vec<u8>>, &Capabilities),
    stop: impl Fn() -> bool,
    mut read: impl FnMut([u8; 2]) -> Option<Vec<u8>>,
    mut renew: impl FnMut() -> Result<()>,
    mut send: impl FnMut(Command, Option<Playback>) -> Result<Observation>,
    mut observe: impl FnMut(Observation),
    mut next: impl FnMut(&Player) -> Option<Command>,
) -> Result<()> {
    let mut player = Player::default();
    let mut missing = vec![PLAYER_PLAYBACK, TRACK_TITLE, TRACK_ARTIST, PLAYER_VOLUME];
    let mut truncated = Vec::new();
    let mut volume_check = None;
    let initial_at = Instant::now() + Duration::from_millis(450);
    let refresh_at = Instant::now() + Duration::from_secs(2);
    let mut refreshed = false;
    let mut saw_entity = false;
    while !stop() {
        let first = match rx.recv_timeout(Duration::from_millis(75)) {
            Ok(update) => Some(update),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Drain at most one queue's worth, then apply the latest command list.
        // No GATT reads in this loop: even a continuous stream must yield to input.
        let batch = first.into_iter().chain(rx.try_iter()).take(UPDATE_CAPACITY);
        // Take the playback packet *after* the batch, including changes that
        // arrived during processing. Don't hold the callback lock while parsing.
        let latest = std::iter::once_with(|| capabilities.take_playback()).flatten();
        for bytes in batch.chain(latest) {
            let Some((&[entity, id, flags], value)) = bytes.split_first_chunk::<3>() else {
                continue;
            };
            let key = [entity, id];
            if !matches!(
                key,
                PLAYER_PLAYBACK | PLAYER_VOLUME | TRACK_TITLE | TRACK_ARTIST
            ) {
                continue;
            }
            saw_entity = true;
            missing.retain(|&k| k != key);
            truncated.retain(|&k| k != key);
            if key == PLAYER_VOLUME {
                volume_check = None;
            }
            if flags & 1 != 0 {
                truncated.push(key);
                if matches!(key, PLAYER_VOLUME | PLAYER_PLAYBACK) {
                    // A numeric prefix can parse successfully but be wrong.
                    player.apply(key, &[]);
                    continue;
                }
            }
            if let Some(event) = apply_attribute(&mut player, key, value) {
                observe(event);
            }
        }
        if let Some(event) = capabilities.update(&mut player) {
            observe(event);
        }
        if stop() {
            break;
        }
        if let Some(action) = next(&player) {
            let result = send(action, player.playback)?;
            if matches!(
                result,
                Observation::CommandForwarded(Command::VolumeDown | Command::VolumeUp)
            ) {
                volume_check = Some(Instant::now() + Duration::from_millis(500));
            }
            observe(result);
            continue;
        }
        let now = Instant::now();
        let key = if volume_check.is_some_and(|at| now >= at) {
            volume_check = None;
            PLAYER_VOLUME
        } else if !truncated.is_empty() {
            truncated.remove(0)
        } else if !refreshed && !saw_entity && now >= refresh_at {
            // A bonded iPhone can retain the CCCD without sending initial values.
            refreshed = true;
            observe(Observation::RefreshingSubscriptions);
            renew()?;
            continue;
        } else if !missing.is_empty() && now >= initial_at {
            missing.remove(0)
        } else {
            continue;
        };
        if let Some(event) = read(key).and_then(|value| apply_attribute(&mut player, key, &value)) {
            observe(event);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn capability_revoked_after_full_entity_batch_prevents_dispatch() {
        for initial in [None, Some(vec![Command::Next])] {
            let capabilities = Capabilities::default();
            if initial.is_some() {
                capabilities.replace(&[Command::Next as u8]);
            }
            let (controls, requests) = Controls::channel(Player {
                playback: Some(Playback::Playing),
                available: initial,
                ..Default::default()
            });
            controls.press(2);
            let (tx, rx) = mpsc::sync_channel(UPDATE_CAPACITY);
            assert!(capabilities.entity(&tx, b"\x00\x01\x001,1,0".to_vec()));
            for _ in 0..UPDATE_CAPACITY {
                tx.try_send(b"\x00\x02\x000.5".to_vec()).unwrap();
            }
            let done = Cell::new(false);
            let mut events = 0;
            session(
                (&rx, &capabilities),
                || done.get(),
                |_| None,
                || unreachable!(),
                |_, _| panic!("command sent after revocation"),
                |event| {
                    if matches!(event, Observation::VolumeUpdated) {
                        events += 1;
                        if events == 1 {
                            // The 65th callback arrives after the first slot opens.
                            capabilities.replace(&[]);
                        }
                    }
                },
                |player| {
                    assert_eq!(player.playback, Some(Playback::Playing));
                    assert_eq!(player.buttons(), [None; BUTTON_COUNT]);
                    done.set(true);
                    requests.next_allowed(player)
                },
            )
            .unwrap();
            assert_eq!(events, UPDATE_CAPACITY);
            assert_eq!(requests.next_allowed(&controls.player), None);
        }
    }

    #[test]
    fn withdrawal_between_selection_and_write_is_checked_again() {
        let caps = Capabilities::default();
        caps.replace(&[3, 6]);
        let mut player = Player::default();
        caps.update(&mut player);
        let next = player.buttons()[2].unwrap();
        caps.replace(&[6]);
        assert_eq!(
            caps.begin::<()>(next, None, || unreachable!()).unwrap(),
            None
        );
        assert_eq!(
            caps.begin(Command::VolumeDown, None, || Ok(1)).unwrap(),
            Some(1)
        );
    }

    #[test]
    fn toggle_sees_playback_change_after_full_batch_before_dispatch() {
        let caps = Capabilities::default();
        caps.replace(&[Command::Toggle as u8]);
        let (tx, rx) = mpsc::sync_channel(UPDATE_CAPACITY);
        let (controls, requests) = Controls::channel(Player {
            playback: Some(Playback::Playing),
            available: Some(vec![Command::Toggle]),
            ..Default::default()
        });
        controls.press(1);
        assert!(caps.entity(&tx, b"\x00\x01\x001,1,0".to_vec()));
        for _ in 0..UPDATE_CAPACITY {
            assert!(caps.entity(&tx, b"\x00\x02\x000.5".to_vec()));
        }
        let done = Cell::new(false);
        let mut count = 0;
        session(
            (&rx, &caps),
            || done.get(),
            |_| None,
            || unreachable!(),
            |_, _| panic!("stale Toggle sent after phone paused"),
            |event| {
                if event == Observation::VolumeUpdated {
                    count += 1;
                    if count == 1 {
                        // A normal entity queue would defer this 65th update.
                        assert!(caps.entity(&tx, b"\x00\x01\x000,0,1".to_vec()));
                    }
                }
            },
            |player| {
                assert_eq!(player.playback, Some(Playback::Paused));
                assert_eq!(player.buttons()[1], Some(Command::Toggle));
                done.set(true);
                requests.next_allowed(player)
            },
        )
        .unwrap();
        assert_eq!(count, UPDATE_CAPACITY);
        assert_eq!(requests.next_allowed(&controls.player), None);
    }

    #[test]
    fn toggle_rechecks_callbacks_between_selection_and_write() {
        let caps = Capabilities::default();
        caps.replace(&[Command::Toggle as u8]);
        let (tx, _rx) = mpsc::sync_channel(1);
        let playing = Some(Playback::Playing);
        for packet in [
            b"\x00\x01\x000,0,1".as_slice(),
            b"\x00\x01\x011,1",
            b"\x00\x01\x00?",
        ] {
            assert!(caps.entity(&tx, packet.to_vec()));
            assert_eq!(
                caps.begin::<()>(Command::Toggle, playing, || unreachable!())
                    .unwrap(),
                None
            );
        }
        assert!(caps.entity(&tx, b"\x00\x01\x001,1,22".to_vec()));
        assert_eq!(
            caps.begin(Command::Toggle, playing, || Ok(1)).unwrap(),
            Some(1)
        );
    }

    #[test]
    fn queued_toggle_cannot_reverse_a_phone_playback_change() {
        let (controls, requests) = Controls::channel(Player {
            playback: Some(Playback::Playing),
            available: Some(vec![Command::Toggle]),
            ..Default::default()
        });
        controls.press(1);
        let mut paused = controls.player.clone();
        paused.playback = Some(Playback::Paused);
        assert_eq!(paused.buttons()[1], Some(Command::Toggle));
        assert_eq!(requests.next_allowed(&paused), None);
        controls.press(1);
        assert_eq!(
            requests.next_allowed(&controls.player),
            Some(Command::Toggle)
        );
    }

    #[test]
    fn continuous_events_yield_to_commands_and_recheck_capabilities() {
        let player = Player {
            playback: Some(Playback::Playing),
            ..Default::default()
        };
        let (controls, requests) = Controls::channel(player);
        let (tx, rx) = mpsc::sync_channel(UPDATE_CAPACITY);
        let event = b"\x00\x02\x000.5".to_vec();
        let capabilities = Capabilities::default();
        assert!(capabilities.entity(&tx, b"\x00\x01\x001,1,0".to_vec()));
        tx.send(event.clone()).unwrap();
        controls.press(2);
        controls.press(3);
        let count = Cell::new(0);
        let mut sent = Vec::new();
        session(
            (&rx, &capabilities),
            || count.get() >= 3 * UPDATE_CAPACITY,
            |_| None,
            || unreachable!(),
            |command, _| {
                sent.push(command);
                assert_eq!(count.get(), UPDATE_CAPACITY);
                capabilities.replace(&[]);
                Ok(Observation::CommandRejected(command))
            },
            |e| {
                if matches!(e, Observation::VolumeUpdated) {
                    count.set(count.get() + 1);
                    tx.send(event.clone()).unwrap();
                }
            },
            |p| requests.next_allowed(p),
        )
        .unwrap();
        assert_eq!(sent, [Command::Next]);
        assert_eq!(requests.next_allowed(&controls.player), None);
    }

    #[test]
    fn truncated_volume_requires_full_read_and_recovers_on_push() {
        for (full, expected) in [(None, None), (Some(b"0.625".to_vec()), Some(63))] {
            let (tx, rx) = mpsc::channel();
            tx.send(b"\x00\x02\x000.9".to_vec()).unwrap();
            tx.send(b"\x00\x02\x010.6".to_vec()).unwrap();
            let mut snapshots = Vec::new();
            let done = Cell::new(false);
            session(
                (&rx, &Capabilities::default()),
                || done.get(),
                |key| {
                    assert_eq!(key, PLAYER_VOLUME);
                    tx.send(vec![]).unwrap();
                    full.clone()
                },
                || unreachable!(),
                |_, _| unreachable!(),
                |_| {},
                |player| {
                    snapshots.push(player.volume);
                    match snapshots.len() {
                        1 => {}
                        2 => tx.send(b"\x00\x02\x000.5".to_vec()).unwrap(),
                        _ => done.set(true),
                    }
                    None
                },
            )
            .unwrap();
            assert_eq!(snapshots, [None, expected, Some(50)]);
        }
    }

    #[test]
    fn initial_track_reads_emit_only_content_free_observations() {
        let (_tx, rx) = mpsc::channel();
        let mut observed = Vec::new();
        let done = Cell::new(false);
        session(
            (&rx, &Capabilities::default()),
            || done.get(),
            |key| match key {
                TRACK_TITLE | TRACK_ARTIST => Some(b"test".to_vec()),
                PLAYER_VOLUME => {
                    done.set(true);
                    None
                }
                _ => None,
            },
            || Ok(()),
            |_, _| unreachable!(),
            |event| observed.push(event),
            |_| None,
        )
        .unwrap();
        assert_eq!(
            observed,
            [
                Observation::TrackTitleUpdated,
                Observation::TrackArtistUpdated
            ]
        );
    }

    #[test]
    fn input_during_attribute_read_runs_before_next_read_and_stays_bounded() {
        let (tx, rx) = mpsc::channel();
        let capabilities = Capabilities::default();
        capabilities.replace(&[6]);
        tx.send(vec![2, 2, 1]).unwrap();
        tx.send(vec![2, 0, 1]).unwrap();
        let (controls, requests) = Controls::channel(Player {
            available: Some(vec![Command::VolumeDown]),
            ..Default::default()
        });
        let sent = Cell::new(false);
        session(
            (&rx, &capabilities),
            || sent.get(),
            |key| {
                assert_eq!(key, TRACK_TITLE);
                for _ in 0..100 {
                    controls.press(3);
                }
                tx.send(vec![]).unwrap();
                None
            },
            || unreachable!(),
            |action, _| {
                assert_eq!(action, Command::VolumeDown);
                sent.set(true);
                Ok(Observation::CommandForwarded(action))
            },
            |_| {},
            |p| requests.next_allowed(p),
        )
        .unwrap();
        assert_eq!(requests.0.try_iter().count(), 15);
    }

    #[test]
    fn command_list_ignores_unknown_values_and_duplicates() {
        assert_eq!(
            commands(&[255, 3, 3, 1, 6, 4, 2, 0, 5]),
            [
                Command::Play,
                Command::Pause,
                Command::Toggle,
                Command::Next,
                Command::Previous,
                Command::VolumeUp,
                Command::VolumeDown,
            ]
        );
        assert!(commands(&[7, 8]).is_empty());
    }

    #[test]
    fn missing_list_falls_back_only_with_known_playback() {
        use Command::*;
        let mut player = Player::default();
        assert_eq!(player.buttons(), [None; BUTTON_COUNT]);
        player.apply(PLAYER_PLAYBACK, b"1,1.0,12.5");
        assert_eq!(
            player.buttons(),
            [
                Some(Previous),
                Some(Pause),
                Some(Next),
                Some(VolumeDown),
                Some(VolumeUp)
            ]
        );
        player.apply(PLAYER_PLAYBACK, b"0,0.0,12.5");
        assert_eq!(player.buttons()[1], Some(Play));
        player.available = Some(vec![Toggle, Next]);
        assert_eq!(
            player.buttons(),
            [None, Some(Toggle), Some(Next), None, None]
        );
        player.available = Some(vec![]);
        assert_eq!(player.buttons(), [None; BUTTON_COUNT]);
        player.available = None;
        player.apply(PLAYER_PLAYBACK, b"9,0,0");
        assert_eq!(player.buttons(), [None; BUTTON_COUNT]);
    }

    #[test]
    fn volume_uses_only_valid_phone_readings_and_independent_capabilities() {
        let mut player = Player::default();
        for (s, expected) in [("0", 0), ("0.0625", 6), ("0.375", 38), ("1.0", 100)] {
            player.apply(PLAYER_VOLUME, s.as_bytes());
            assert_eq!(player.volume, Some(expected));
        }
        for s in ["NaN", "-0.2", "1.1", "inf", "", "32%"] {
            player.apply(PLAYER_VOLUME, s.as_bytes());
            assert_eq!(player.volume, None);
        }
        player.apply(PLAYER_VOLUME, b"0.5");
        assert_eq!(player.buttons(), [None; BUTTON_COUNT]);
        player.available = Some(commands(&[6]));
        let (controls, requests) = Controls::channel(player);
        controls.press(4);
        assert!(requests.0.try_recv().is_err());
        controls.press(3);
        assert_eq!(
            requests.next_allowed(&controls.player),
            Some(Command::VolumeDown)
        );
        assert_eq!(controls.player.volume, Some(50));
        assert_eq!(requests.next_allowed(&controls.player), None);
    }

    #[test]
    fn metadata_is_bounded_and_commands_are_explicit() {
        let mut player = Player::default();
        player.apply(TRACK_TITLE, "曲目🎵\n\0".as_bytes());
        player.apply(TRACK_ARTIST, &vec![b'a'; 700]);
        assert_eq!(player.title, "曲目🎵");
        assert_eq!(player.artist.len(), 512);
        let (mut controls, requests) = Controls::channel(player);
        controls.press(1);
        assert!(requests.0.try_recv().is_err());
        controls.player.playback = Some(Playback::Playing);
        controls.press(1);
        assert_eq!(
            requests.next_allowed(&controls.player),
            Some(Command::Pause)
        );
        drop(requests);
        controls.press(2);
    }

    #[test]
    fn queued_commands_expire_and_never_move_to_a_new_subscription() {
        let mut player = Player {
            playback: Some(Playback::Playing),
            ..Default::default()
        };
        let (old, requests) = Controls::channel(player.clone());
        old.sender
            .try_send(Press {
                at: Instant::now() - Duration::from_secs(3),
                command: Command::Next,
                playback: player.playback,
            })
            .unwrap();
        assert_eq!(requests.next_allowed(&player), None);
        old.press(1);
        player.playback = Some(Playback::Paused);
        assert_eq!(requests.next_allowed(&player), None);
        old.press(2);
        player.available = Some(vec![Command::Play]);
        assert_eq!(requests.next_allowed(&player), None);
        old.press(0);
        drop(requests);
        let (new, requests) = Controls::channel(player.clone());
        old.press(1);
        assert!(requests.0.try_recv().is_err());
        new.press(1);
        assert_eq!(requests.next_allowed(&player), Some(Command::Play));
    }
}
