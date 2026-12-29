use pulsebridge::{
    ble::{
        self,
        ams::{self, Command, Observation},
        Attachment, Result, Update,
    },
    ExclusiveRun,
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const USAGE: &str = "ams [--action play|pause|toggle|next|previous] [--seconds 1..120]";

struct Options {
    command: Option<Command>,
    duration: Duration,
}

fn options(args: &[String]) -> Result<Options> {
    let (pairs, remainder) = args.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(USAGE.into());
    }
    let mut command = None;
    let mut seconds = None;
    for [key, value] in pairs {
        match key.as_str() {
            "--action" if command.is_none() => {
                command = Some(match value.as_str() {
                    "play" => Command::Play,
                    "pause" => Command::Pause,
                    "toggle" => Command::Toggle,
                    "next" => Command::Next,
                    "previous" => Command::Previous,
                    _ => return Err(USAGE.into()),
                });
            }
            "--seconds" if seconds.is_none() => {
                let value = value.parse::<u64>()?;
                if !(1..=120).contains(&value) {
                    return Err(USAGE.into());
                }
                seconds = Some(value);
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok(Options {
        command,
        duration: Duration::from_secs(seconds.unwrap_or(60)),
    })
}

fn notification_listener(
    ready: mpsc::SyncSender<()>,
    changed: &AtomicBool,
) -> impl FnMut(Update) + '_ {
    let mut notifications = 0usize;
    move |event| match event {
        Update::Ready(_) => {
            println!("ANCS ready; send a new test notification during this run");
            let _ = ready.try_send(());
        }
        Update::Data { .. } => {
            notifications += 1;
            println!("ANCS notification #{notifications} received");
        }
        Update::ServicesChanged => changed.store(true, Ordering::Release),
        _ => {}
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    if args == ["--help"] {
        println!("{USAGE}\nUses the last successful iPhone. Omit --action to observe only.");
        return Ok(());
    }
    let options = options(args)?;
    let _exclusive = ExclusiveRun::acquire()?;
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or("LOCALAPPDATA is unavailable")?
        .join("PulseBridge")
        .join("last-device.txt");
    let device = fs::read_to_string(path)
        .ok()
        .filter(|id| !id.is_empty())
        .ok_or("No saved iPhone. Connect it in PulseBridge before testing.")?;
    ble::init()?;
    let deadline = Instant::now() + options.duration;
    let attachment = Attachment::open_observed(&device, || Instant::now() >= deadline, |_, _| {})
        .map_err(|_| "Could not open the saved paired iPhone")?;

    let stop = AtomicBool::new(false);
    let services_changed = AtomicBool::new(false);
    let expired = || {
        stop.load(Ordering::Acquire)
            || services_changed.load(Ordering::Acquire)
            || Instant::now() >= deadline
    };
    thread::scope(|scope| -> Result<()> {
        let (ready, waiting) = mpsc::sync_channel(1);
        let listener = scope.spawn(|| {
            let result = ble::init().and_then(|()| {
                attachment.listen(
                    true,
                    expired,
                    notification_listener(ready, &services_changed),
                )
            });
            let result = if expired() { Ok(()) } else { result };
            stop.store(true, Ordering::Release);
            result.map_err(|_| "ANCS listener stopped before the probe ended")
        });
        let media = waiting
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| "ANCS did not become ready before the probe deadline".into())
            .and_then(|()| {
                ams::probe(&attachment, options.command, expired, |event| match event {
                    Observation::Commands(commands) => println!("AMS commands: {commands:?}"),
                    Observation::Playback(state) => println!("AMS playback: {state:?}"),
                    Observation::VolumeUpdated => println!("AMS volume update received"),
                    Observation::TrackTitleUpdated => println!("AMS track title update received"),
                    Observation::TrackArtistUpdated => println!("AMS artist update received"),
                    Observation::RefreshingSubscriptions => {
                        println!("Refreshing silent AMS subscriptions once")
                    }
                    Observation::CommandForwarded(action) => {
                        println!("AMS forwarded {action:?}; confirm the effect on the iPhone");
                    }
                    Observation::CommandRejected(action) => println!("AMS rejected {action:?}"),
                    Observation::CommandWithdrawn(action) => {
                        println!("AMS state changed; cancelled {action:?} before dispatch")
                    }
                })
            });
        stop.store(true, Ordering::Release);
        let ancs = listener.join().map_err(|_| "ANCS listener panicked")?;
        if services_changed.load(Ordering::Acquire) {
            return Err("GATT services changed; this AMS observation ended. Check the phone before starting a new probe. No command was retried.".into());
        }
        media?;
        Ok(ancs?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_service_cancels_observation_without_another_start() {
        let changed = AtomicBool::new(false);
        let (tx, rx) = mpsc::sync_channel(1);
        let mut listener = notification_listener(tx, &changed);
        listener(Update::Ready(String::new()));
        assert!(rx.try_recv().is_ok());
        assert!(!changed.load(Ordering::Acquire));
        listener(Update::ServicesChanged);
        assert!(changed.load(Ordering::Acquire));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn probe_does_not_send_by_default_and_rejects_ambiguous_arguments() {
        assert_eq!(options(&[]).unwrap().command, None);
        let parse =
            |args: &[&str]| options(&args.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(
            parse(&["--action", "next"]).unwrap().command,
            Some(Command::Next)
        );
        for args in [
            &["--action"][..],
            &["--seconds", "0"],
            &["--action", "next", "--action", "pause"],
            &["--action", "unsupported"],
        ] {
            assert!(parse(args).is_err());
        }
    }
}
