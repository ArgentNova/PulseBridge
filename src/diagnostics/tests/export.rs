use super::*;

#[test]
fn export_is_allowlisted_and_relative() {
    let mut m = monitor();
    m.retry(
        true,
        r"NS 订阅失败：PRIVATE_NAME C:\Users\PRIVATE_NAME AA:BB:CC:DD:EE:FF",
    );
    let stored = serde_json::to_string(&m.store).unwrap();
    assert!(!stored.contains("PRIVATE_NAME"));
    let doc = m.report(now()).unwrap().json();
    let text = doc.to_string();
    for token in [
        "PRIVATE_NAME",
        "AA:BB:CC",
        "Users",
        &m.store.events[0].at.to_string(),
    ] {
        assert!(!text.contains(token));
    }
    assert!(text.contains("通知源订阅失败"));
    assert_eq!(doc["schema"], 2);
    assert_eq!(doc["version"], VERSION);
    assert_eq!(doc["history"][0]["retries"], 1);
    assert_eq!(doc["events"][0]["event"], "Ns");
    assert!(doc.get("environment").is_none());
}

#[test]
fn export_respects_cutoffs_and_freezes_before_writing() {
    let mut m = monitor();
    let t = now();
    m.store.events.clear();
    for at in [t - 7 * DAY, t - DAY, t - 1, t + 1] {
        m.store.events.push_back(Event {
            at,
            kind: Kind::Ready,
            wait_ms: Some(30),
        });
        m.store.series.push_back(Bucket {
            at,
            count: 10,
            shown: 7,
            ..Default::default()
        });
    }
    let week = m.report(t).unwrap().json();
    assert_eq!(week["oldest_seconds_ago"], DAY);
    assert_eq!(week["summary"]["received"], 20);
    assert_eq!(week["events"].as_array().unwrap().len(), 2);
    m.store.settings.keep = Keep::Day;
    let session = |age| m.report_at(t, age).unwrap().json()["session"].is_object();
    assert!(session(DAY - 1));
    assert!(!session(DAY + 1));
    let snapshot = m.report_at(t, DAY).unwrap();
    m.reset();
    let file = std::env::temp_dir().join(format!("pb-export-{}-{t}.json", std::process::id()));
    snapshot.save(&file).unwrap();
    let error = m.report(t).unwrap().save(&file).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    let day: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(day["summary"]["popup"], 7);
    assert_eq!(day["oldest_seconds_ago"], 1);
    assert!(day["session"].is_null());
    assert_eq!(day["events"].as_array().unwrap().len(), 1);
}
