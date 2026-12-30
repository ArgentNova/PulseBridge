mod export;
use super::*;
use window::Action;

fn monitor() -> Monitor {
    Monitor::start(null_mut(), true)
}

#[test]
fn repeated_offline_is_not_a_fault_or_proof_of_automatic_recovery() {
    let mut m = monitor();
    m.signal(Kind::Ready);
    for _ in 0..40 {
        m.retry(false, "蓝牙已断开");
    }
    assert_eq!(m.stats.lost, 1);
    assert_eq!(m.stats.retries, 40);
    assert_eq!(m.checks()[0].1, Level::Unknown);
    assert_eq!(m.store.events.len(), 4);
    let t = Instant::now();
    m.signal_at(Kind::Linked, t);
    m.signal_at(Kind::Linked, t + Duration::from_secs(12));
    m.signal_at(Kind::Ready, t + Duration::from_secs(15));
    assert_eq!(m.stats.last_wait, Some(15000));
    assert_eq!(m.checks()[0].1, Level::Watch);
    assert_eq!(m.store.events.back().unwrap().kind, Kind::Restored);
    for k in [Kind::Manual, Kind::Wake] {
        m.signal(k);
        m.signal(Kind::Ready);
    }
    assert_eq!((m.stats.restored, m.stats.manual, m.stats.wakes), (1, 1, 1));
    assert_eq!(m.stats.count(), 0);
}

#[test]
fn evidence_and_reminder_limits() {
    let mut m = monitor();
    let t = Instant::now();
    for _ in 0..3 {
        m.retry(true, "DS 订阅失败：拒绝");
    }
    assert_eq!(m.checks()[0].1, Level::Problem);
    assert!(!m.alert_due(t));
    m.signal(Kind::Ready);
    assert_eq!(m.checks()[0].1, Level::Normal);
    for _ in 0..3 {
        m.retry(true, "属性响应超时");
    }
    assert_eq!(m.checks()[1].1, Level::Problem);
    m.signal(Kind::Stopped);
    assert_eq!(m.checks()[3].1, Level::Severe);
    assert!(m.alert_due(t));
    assert!(!m.alert_due(t + Duration::from_secs(3599)));
    m.store.settings.quiet = true;
    assert!(!m.alert_due(t + Duration::from_secs(3600)));
}

#[test]
fn outcomes_and_bounded_percentile() {
    let mut m = monitor();
    assert_eq!(m.stats.p95(), None);
    for outcome in [
        Outcome::Silent,
        Outcome::Blocked,
        Outcome::Locked,
        Outcome::Paused,
        Outcome::System,
        Outcome::Error,
    ] {
        m.data(outcome, 9999., 0., 0.);
    }
    assert_eq!(m.checks()[1].1, Level::Unknown);
    for i in 1..=1024 {
        m.data(Outcome::Popup, i as f64, 1., 2.);
    }
    assert_eq!(m.stats.p95(), Some(973.));
    assert_eq!(m.stats.count(), 1030);
    assert_eq!(m.store.series[0].shown, 1024);
    assert_eq!(m.checks()[1].1, Level::Normal);
    for _ in 0..60 {
        m.data(Outcome::Silent, 1500., 0., 0.);
    }
    assert_eq!(m.checks()[1].1, Level::Watch);
}

#[test]
fn growth_needs_sustained_samples() {
    let mut m = monitor();
    for i in 0..60 {
        m.stats.sample(Usage {
            private_mb: 10. + f64::from(i),
            ..Default::default()
        });
    }
    assert_eq!(m.checks()[2].1, Level::Watch);
    m.signal(Kind::Wake);
    assert!(m.stats.trend.is_empty() && !m.stats.growing);
}

#[test]
fn retention_restart_reset_and_disable() {
    let mut m = monitor();
    let t = now();
    for at in [t - DAY * 7, t - DAY, t - 1, t + 1] {
        m.store.series.push_back(Bucket {
            at,
            ..Default::default()
        });
    }
    m.store.prune(t);
    assert_eq!(m.store.series.len(), 2);
    m.store.settings.keep = Keep::Day;
    m.store.prune(t);
    assert_eq!(m.store.series.len(), 1);
    m.data(Outcome::Silent, 10., 1., 1.);
    assert_eq!(m.store.series.len(), 2);
    m.store = serde_json::from_slice(&serde_json::to_vec(&m.store).unwrap()).unwrap();
    m.data(Outcome::Popup, 20., 1., 1.);
    assert_eq!(m.store.series.len(), 3);
    m.store.settings.keep = Keep::Session;
    let snap = m.store.snapshot();
    assert!(snap.series.is_empty() && snap.events.is_empty() && !snap.running);
    m.store.settings.off = true;
    m.reset();
    m.signal(Kind::Ready);
    m.retry(false, "ignored");
    m.data(Outcome::Popup, 1., 1., 1.);
    assert!(m.store.events.is_empty() && m.store.series.is_empty() && m.stats.count() == 0);
    assert!(m.report(now()).is_none());
}

#[test]
fn full_week_size_and_cost() {
    let mut m = monitor();
    let t = now();
    let start = Instant::now();
    for i in 0..2016 {
        m.store.event(Kind::Ready, Some(345));
        m.store.series.push_back(Bucket {
            at: t - i * 300,
            count: 10,
            sum_ms: 2034.,
            shown: 8,
            usage: Some(Usage {
                cpu: Some(0.0123456789),
                private_mb: 12.1234,
                working_mb: 21.3456,
                handles: 452,
                threads: Some(14),
                gdi: 34,
                user: 33,
                read_bytes: 1000000,
                write_bytes: 2000000,
            }),
            ..Default::default()
        });
    }
    m.store.prune(t);
    assert_eq!(m.store.events.len(), 256);
    let doc = m.report(t + 1).unwrap().json();
    assert_eq!(doc["history"].as_array().unwrap().len(), 2016);
    assert_eq!(doc["events"].as_array().unwrap().len(), 256);
    let data = serde_json::to_vec(&m.store.snapshot()).unwrap();
    let resident = size_of::<Monitor>()
        + m.store.series.capacity() * size_of::<Bucket>()
        + m.store.events.capacity() * size_of::<Event>();
    println!(
        "Synthetic week: {} bytes JSON, {resident} bytes core structures, {:?} fill + serialize",
        data.len(),
        start.elapsed()
    );
    assert!(data.len() < 2 * 1024 * 1024 && resident < 1024 * 1024);
}

// Only an invisible STATIC control and synthetic measurements. No app mutex,
// BLE worker, settings I/O, clipboard, real window capture or focus changes.
#[test]
fn offscreen_pages_and_stale_batch() {
    unsafe {
        let _graphics = view::Graphics::start().unwrap();
        let (tx, rx) = mpsc::sync_channel(4);
        let mut app = App {
            main: null_mut(),
            popup: null_mut(),
            tutorial: null_mut(),
            scale: 1.,
            ui: Visuals::new(false, true).unwrap(),
            taskbar: 0,
            control: Arc::new(Control::default()),
            rx,
            status: Status::Connected,
            phone: String::new(),
            active_id: String::new(),
            hint: "通知已就绪".into(),
            detail: String::new(),
            phones: vec![],
            media: None,
            pairing: false,
            paused: false,
            ui_test: true,
            locked: false,
            save_failed: false,
            content: None,
            apps: apps::Rules::load(true),
            updates: updates::Updates::load(true),
            monitor: monitor(),
        };
        tx.send((1, Message::Rebuild)).unwrap();
        tx.send((0, Message::Rx(Update::Ready(String::new()))))
            .unwrap();
        app.messages();
        assert_eq!(app.monitor.stats.rebuilt, 0);
        assert_eq!(app.monitor.stats.ready, 1);
        let h = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            1020,
            650,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!h.is_null());
        let dc = CreateCompatibleDC(null_mut());
        let mut pixels = null_mut();
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 1020;
        info.bmiHeader.biHeight = -650;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        assert!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        let m = &mut app.monitor;
        m.window.range = 1;
        let times = [
            120.6, 121.3, 119.8, 120.5, 122.4, 120.3, 121.7, 124.8, 121.2, 120.4,
        ];
        for (i, ms) in times.into_iter().enumerate() {
            let v = Usage {
                private_mb: 15. + (i % 4) as f64,
                cpu: Some(0.02),
                handles: 250,
                working_mb: 25.,
                ..Default::default()
            };
            m.stats.sample(v);
            m.data(
                if i < 7 {
                    Outcome::Popup
                } else {
                    Outcome::System
                },
                ms,
                0.1,
                ms - 0.1,
            );
            let b = m.store.bucket();
            b.usage = Some(v);
            b.at -= 300 * (10 - i as u64);
        }
        m.signal(Kind::Lost);
        m.signal(Kind::Linked);
        m.signal(Kind::Ready);
        for page in 0..6 {
            let w = &mut app.monitor.window;
            w.page = page;
            w.dark = page % 2 == 1;
            paint::draw(&mut app, h, dc);
            GdiFlush();
            if page == 2 {
                // 779 logical pixels, 70% triggered, starting at x=200.
                let color = |x| GetPixel(dc, x, 129);
                assert_ne!(color(730), color(760));
                assert_eq!(color(300), color(730));
                assert_eq!(color(760), color(935));
            }
            let controls = &app.monitor.window.controls;
            assert_eq!(
                controls
                    .iter()
                    .filter(|(_, a)| *a == Action::Export)
                    .count(),
                1
            );
            assert_eq!(
                controls.iter().any(|(_, a)| *a == Action::Axis),
                matches!(page, 2 | 3)
            );
            for (i, (_, a)) in controls.iter().take(6).enumerate() {
                assert!(*a == Action::Page(i));
            }
            for (r, _) in &app.monitor.window.controls {
                assert!(r.left >= 0 && r.top >= 0 && r.bottom <= 650 && r.right <= 1020);
            }
            if let Some(dir) = std::env::var_os("PB_TEST_FRAMES") {
                std::fs::write(
                    std::path::PathBuf::from(dir).join(format!("page-{page}.bgra")),
                    std::slice::from_raw_parts(pixels.cast::<u8>(), 1020 * 650 * 4),
                )
                .unwrap();
            }
        }
        app.monitor.store.settings.off = true;
        app.monitor.window.page = 2;
        paint::draw(&mut app, h, dc);
        assert!(!app
            .monitor
            .window
            .controls
            .iter()
            .any(|(_, a)| *a == Action::Export));
        app.monitor.store.settings.off = false;
        app.main = h;
        check_media_dashboard(&mut app, dc, &tx);
        check_short_dashboard(&mut app, dc);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        DestroyWindow(h);
    }
}

unsafe fn check_short_dashboard(app: &mut App, dc: HDC) {
    use crate::updates::{ABOUT, AUTO, CHECK, LATER, OPEN, SKIP};
    app.scale = 1.;
    app.ui.disable_test_motion();
    app.updates.set_test_release();
    app.ui.page = ABOUT;
    for height in [240, 260, 270, 350, 432] {
        assert_ne!(MoveWindow(app.main, 0, 0, 680, height, 0), 0);
        app.paint(app.main, dc);
        app.ui.assert_dashboard_bounds(680, height);
        let scale = (height as f32 / 350.).min(1.);
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let (nav_y, action_y) = if height <= 350 {
            (215, 296)
        } else {
            (253, 371)
        };
        assert_eq!(app.hit(app.main, px(36), px(nav_y)), ABOUT);
        for (x, id) in [
            (px(162), SKIP),
            (680 - px(224), LATER),
            (680 - px(109), OPEN),
        ] {
            assert_eq!(app.hit(app.main, x, px(action_y)), id);
        }
        app.ui.focus = CHECK;
        for id in [AUTO, SKIP, LATER, OPEN] {
            app.ui.next_focus(false);
            assert_eq!(app.ui.focus, id);
        }
    }
    app.activate(10);
    assert_ne!(MoveWindow(app.main, 0, 0, 512, 390, 0), 0);
    app.paint(app.main, dc);
    for (x, id) in [(278, SKIP), (356, LATER), (434, OPEN)] {
        assert_eq!(app.hit(app.main, x, 321), id);
    }
    app.activate(app.hit(app.main, 356, 321));
    assert!(app.updates.status.contains("暂缓"));
    app.updates.set_test_release();
    app.activate(app.hit(app.main, 278, 321));
    assert!(app.updates.status.contains("跳过"));
    app.updates.set_test_release();
    app.ui.page = APP_PAGE;
    app.apps.0 = ["com.tencent.xin", "com.apple.MobileSMS"]
        .into_iter()
        .map(|id| apps::Rule {
            id: id.into(),
            ..Default::default()
        })
        .collect();
    app.paint(app.main, dc);
    for (y, key) in [(202, 31), (312, 34)] {
        for (x, id) in [(276, key + 2), (356, key + 1), (436, key)] {
            assert_eq!(app.hit(app.main, x, y), id);
        }
    }
    app.activate(app.hit(app.main, 436, 202));
    let mut edit: MSG = zeroed();
    assert_ne!(
        PeekMessageW(&mut edit, app.main, EDIT_APP, EDIT_APP, PM_REMOVE),
        0
    );
    assert_eq!((edit.wParam, edit.lParam), (1, 0));
    app.ui.focus = 35;
    app.ui.next_focus(false);
    assert_eq!(app.ui.focus, 34);
    app.activate(app.ui.focus);
    assert_ne!(
        PeekMessageW(&mut edit, app.main, EDIT_APP, EDIT_APP, PM_REMOVE),
        0
    );
    assert_eq!((edit.wParam, edit.lParam), (0, 0));
    for (w, h) in [(480, 240), (480, 260), (480, 270), (512, 540)] {
        assert_ne!(MoveWindow(app.main, 0, 0, w, h, 0), 0);
        for page in [11, 12, 13, 15, ABOUT, APP_PAGE] {
            app.ui.page = page;
            app.paint(app.main, dc);
            app.ui.assert_dashboard_bounds(w, h);
            assert_eq!(app.scale, 1.);
        }
    }
    app.activate(10);
    app.ui.page = 12;
    app.paused = false;
    for height in [350, 390] {
        assert_ne!(MoveWindow(app.main, 0, 0, 680, height, 0), 0);
        app.paint(app.main, dc);
        let manage_y = if height == 350 { 315 } else { 351 };
        assert_eq!(app.hit(app.main, 580, manage_y), APP_PAGE);
        app.ui.focus = 2;
        for id in [19, 29, APP_PAGE] {
            app.ui.next_focus(false);
            assert_eq!(app.ui.focus, id);
        }
    }
    app.ui.page = 11;
    for (width, height) in [(680, 350), (W, H), (1080, 560)] {
        assert_ne!(MoveWindow(app.main, 0, 0, width, height, 0), 0);
        app.paint(app.main, dc);
        let manage_y = if height == 350 { 329 } else { 427 };
        let right = width - 28;
        assert_eq!(app.hit(app.main, right - 50, manage_y), APP_PAGE);
        app.ui.assert_dashboard_bounds(width, height);
        if width >= W {
            assert_eq!(app.hit(app.main, width - 60, 69), 2);
            app.ui.focus = 18;
            app.ui.next_focus(false);
            assert_eq!(app.ui.focus, 2);
        } else {
            assert_eq!(app.hit(app.main, right - 32, 69), 18);
        }
    }
}

unsafe fn check_media_dashboard(app: &mut App, dc: HDC, tx: &mpsc::SyncSender<(usize, Message)>) {
    use ble::ams::{Command, Controls, Playback, Player};
    app.active_id = "demo".into();
    app.phone = "iPhone".into();
    app.phones = (0..12)
        .map(|i| Phone {
            id: format!("other-{i}"),
            name: "iPhone".into(),
        })
        .collect();
    let mut player = Player::default();
    player.playback = Some(Playback::Playing);
    player.volume = Some(100);
    player.title = "仅用作界面测试的长标题".repeat(25);
    let (controls, requests) = Controls::channel(player.clone());
    for _ in 0..4 {
        tx.try_send((1, Message::Rebuild)).unwrap();
    }
    assert!(tx.try_send((1, Message::Rebuild)).is_err());
    app.ui.down = DEVICE;
    assert!(app.control.publish_media(0, None));
    assert!(!app.control.publish_media(0, Some(controls)));
    assert!(!app.control.publish_media(1, None));
    assert!(app.control.media_pending());
    app.messages();
    assert!(!app.control.media_pending());
    assert_eq!(app.ui.down, 0);
    for (width, height, scale) in [
        (W, H, 1.),
        (1020, 650, 1.),
        (1020, 650, 1.25),
        (1020, 650, 1.5),
    ] {
        assert_ne!(MoveWindow(app.main, 0, 0, width, height, 0), 0);
        app.scale = scale;
        app.paint(app.main, dc);
        app.ui.assert_dashboard_bounds(width, height);
        let x = width - app.px(334);
        let y = app.px(if scale == 1. { 326 } else { 290 });
        let prev = app.hit(app.main, x, y);
        assert_eq!(prev, DEVICE, "media button at scale {scale}");
        app.ui.focus = prev;
        for (offset, command) in [
            (334, Command::Previous),
            (282, Command::Pause),
            (230, Command::Next),
            (168, Command::VolumeDown),
            (64, Command::VolumeUp),
        ] {
            let id = app.hit(app.main, width - app.px(offset), y);
            assert_eq!(app.ui.focus, id);
            app.activate(id);
            assert_eq!(requests.next_allowed(&player), Some(command));
            app.ui.next_focus(false);
        }
        assert_eq!(app.media.as_ref().unwrap().player.volume, Some(100));
        assert_eq!(
            app.media.as_ref().unwrap().player.playback,
            Some(Playback::Playing)
        );
        app.locked = true;
        app.paint(app.main, dc);
        assert_ne!(app.hit(app.main, x, y), prev);
        app.activate(prev);
        assert_eq!(requests.next_allowed(&player), None);
        app.locked = false;
    }
    app.scale = 1.;
    app.ui.disable_test_motion();
    for h in [240, 260, 270] {
        assert_ne!(MoveWindow(app.main, 0, 0, 480, h, 0), 0);
        app.paint(app.main, dc);
        app.ui.assert_dashboard_bounds(480, h);
        let px = |n: i32| (n as f32 * h as f32 / 350.).round() as i32;
        assert_eq!(app.hit(app.main, 480 - px(282), px(264)), DEVICE + 1);
        assert_eq!(app.hit(app.main, 480 - px(78), px(329)), APP_PAGE);
        app.ui.focus = DEVICE + 4;
        app.ui.next_focus(false);
        assert_eq!(app.ui.focus, APP_PAGE);
    }
    app.activate(10);
    assert_ne!(MoveWindow(app.main, 0, 0, 512, 390, 0), 0);
    app.paint(app.main, dc);
    for (i, command) in [
        Command::Previous,
        Command::Pause,
        Command::Next,
        Command::VolumeDown,
        Command::VolumeUp,
    ]
    .into_iter()
    .enumerate()
    {
        let id = app.hit(app.main, 260 + i as i32 * 48, 264);
        assert_eq!(id, DEVICE + i);
        app.activate(id);
        assert_eq!(requests.next_allowed(&player), Some(command));
    }
    app.activate(10);
    for playback in [Playback::Paused, Playback::Playing] {
        app.ui.down = DEVICE + 1;
        let mut updated = player.clone();
        updated.playback = Some(playback);
        assert!(app
            .control
            .publish_media(0, Some(Controls::channel(updated).0)));
        app.messages();
        assert_eq!(
            app.ui.down, 0,
            "release must not reverse the phone's change"
        );
    }
    app.ui.down = DEVICE + 1;
    player.volume = Some(90);
    assert!(app
        .control
        .publish_media(0, Some(Controls::channel(player).0)));
    app.messages();
    assert_eq!(app.ui.down, DEVICE + 1, "unrelated volume update");
    let count = app.monitor.stats.count();
    app.ui.focus = DEVICE;
    app.ui.down = DEVICE + 1;
    for _ in 0..3 {
        tx.try_send((1, Message::Rebuild)).unwrap();
    }
    tx.send((
        0,
        Message::Rx(Update::Data {
            preview: ancs::replay(42, 3).unwrap(),
            silent: true,
            queue_ms: 0.,
            first_ms: 1.,
            parse_ms: 2.,
            received: Instant::now(),
        }),
    ))
    .unwrap();
    assert!(tx.try_send((1, Message::Rebuild)).is_err());
    assert!(app.control.publish_media(0, None));
    app.messages();
    assert!(app.media.is_none() && app.status == Status::Connected);
    assert_eq!((app.ui.down, app.ui.focus), (0, 0));
    assert_eq!(app.monitor.stats.count(), count + 1);
}
