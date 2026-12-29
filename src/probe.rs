#[path = "probe/media.rs"]
mod media;

use pulsebridge::{
    ancs,
    ble::{self, Result, Update},
};
use std::{
    fs::OpenOptions,
    io::Write,
    time::{Duration, Instant},
};

fn main() {
    if let Err(e) = run() {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("doctor");
    if command == "ams" {
        return media::run(&args[1..]);
    }
    let arg = |k: &str| args.windows(2).find(|a| a[0] == k).map(|a| a[1].as_str());
    let count: usize = arg("--count").unwrap_or("100").parse()?;
    let seconds: u64 = arg("--seconds").unwrap_or("60").parse()?;
    if command == "replay" {
        let t = Instant::now();
        for n in 0..count {
            let p = ancs::replay(n as u32, 1 + n % 64)?;
            assert_eq!(p.uid, n as u32);
        }
        println!(
            "PASS: {count} synthetic notifications, {:?} (parser only; no BLE or UI)",
            t.elapsed()
        );
        return Ok(());
    }
    ble::init()?;
    if command == "pair" {
        if ble::has_live_device()? {
            println!("ANCS device is already connected; use connect to verify subscriptions.");
            return Ok(());
        }
        let pair = ble::Pairing::begin(true)?;
        println!("Pair in iPhone Settings > Bluetooth; confirm codes on both devices. Advertising for up to 90s.");
        for n in 0..arg("--seconds").unwrap_or("90").parse::<u64>()?.min(90) {
            std::thread::sleep(Duration::from_secs(1));
            if n == 1 {
                println!(
                    "Advertising active: {} ({})",
                    pair.active()?,
                    pair.diagnostic()?
                );
            }
            if ble::has_live_device()? {
                println!("Paired BLE link connected; use connect to verify subscriptions.");
                return Ok(());
            }
        }
        return Err("No live paired ANCS device. Check iPhone Bluetooth settings.".into());
    }
    println!("{}", ble::adapter()?);
    if command == "connect" && args.iter().any(|s| s == "--direct") {
        let started = Instant::now();
        let ready = std::cell::Cell::new(false);
        let stop = || ready.get() || started.elapsed() >= Duration::from_secs(seconds);
        let phones = ble::phones(stop)?;
        println!("Paired phone candidates: {}", phones.len());
        if phones.len() > 1 && arg("--device").is_none() {
            return Err("Select a phone with --device N".into());
        }
        let index: usize = arg("--device").unwrap_or("1").parse()?;
        let phone = phones
            .get(index.wrapping_sub(1))
            .ok_or("No matching paired BLE phone")?;
        let attachment = ble::Attachment::open(phone, stop)?;
        println!("BLE or GATT connected: {}", attachment.connected());
        attachment.listen(true, stop, |event| match event {
            Update::Status(s) => println!("{s}"),
            Update::Ready(params) => {
                println!("READY: DS + NS subscribed, {params}");
                ready.set(true);
            }
            _ => {}
        })?;
        if !ready.get() {
            return Err("connection timed out".into());
        }
        return Ok(());
    }
    let list = ble::devices()?;
    println!("Registered ANCS services: {}", list.len());
    if command == "doctor" {
        for (i, d) in list.iter().enumerate() {
            match ble::state(d) {
                Ok(s) => println!(
                    "Device {}: paired={} BLE_connected={} GATT_active={}",
                    i + 1,
                    s.paired,
                    s.connected,
                    s.session_active
                ),
                Err(e) => println!("Device {}: {e}", i + 1),
            }
        }
        return Ok(());
    }
    if command == "devices" {
        for (i, d) in list.iter().enumerate() {
            println!("{}: {}", i + 1, d.Name()?);
        }
        return Ok(());
    }
    if !matches!(command, "listen" | "benchmark" | "connect") {
        return Err("doctor | devices | pair | connect | listen | benchmark | replay | ams".into());
    }
    if list.len() > 1 && arg("--device").is_none() {
        return Err("Select one device with --device N".into());
    }
    let idx: usize = arg("--device").unwrap_or("1").parse()?;
    let device = list
        .get(idx.wrapping_sub(1))
        .ok_or("No registered ANCS service. Pair and enable Share System Notifications.")?;
    let mut csv = arg("--export")
        .map(|path| OpenOptions::new().write(true).create_new(true).open(path))
        .transpose()?;
    if let Some(f) = &mut csv {
        writeln!(f, "seq,queue_ms,first_ds_ms,ns_to_preview_ms")?;
    }
    let t = Instant::now();
    let finished = std::cell::Cell::new(false);
    let mut latencies = Vec::new();
    let mut io_error = None;
    ble::listen(
        device,
        args.iter().any(|s| s == "--refresh"),
        || finished.get() || t.elapsed() >= Duration::from_secs(seconds),
        |event| match event {
            Update::Ready(params) => {
                println!("READY: DS + NS subscribed, {params}");
                if command == "connect" {
                    finished.set(true);
                }
            }
            Update::Status(text) => println!("{text}"),
            Update::Data {
                queue_ms,
                first_ms,
                parse_ms,
                ..
            } => {
                latencies.push(parse_ms);
                let n = latencies.len();
                println!("#{n} queue={queue_ms:.2}ms first_ds={first_ms:.2}ms NS_to_preview={parse_ms:.2}ms");
                if let Some(f) = &mut csv {
                    if let Err(e) = writeln!(f, "{n},{queue_ms:.3},{first_ms:.3},{parse_ms:.3}") {
                        io_error = Some(e);
                        finished.set(true);
                    }
                }
                if n >= count {
                    finished.set(true);
                }
            }
            _ => {}
        },
    )?;
    if let Some(e) = io_error {
        return Err(e.into());
    }
    if command == "connect" && !finished.get() {
        return Err("connection timed out".into());
    }
    if command != "connect" {
        if latencies.is_empty() {
            return Err("No new notification observed during test".into());
        }
        latencies.sort_by(f64::total_cmp);
        let pct = |p: usize| latencies[(latencies.len() * p).div_ceil(100) - 1];
        println!(
            "Internal only: n={} P50={:.2} P95={:.2} P99={:.2} ms",
            latencies.len(),
            pct(50),
            pct(95),
            pct(99)
        );
        if command == "benchmark" && latencies.len() < count {
            return Err("Incomplete benchmark".into());
        }
    }
    Ok(())
}
