//! Only fixed categories and numeric measurements leave the monitor.
use super::*;
use serde_json::{json, Value};
use std::{io::Write, os::windows::ffi::OsStringExt, path::Path};
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub(super) fn ms(x: Option<f64>) -> String {
    x.map_or_else(|| "—".into(), |n| format!("{n:.1} ms"))
}
pub(super) fn cpu(x: Option<f64>) -> String {
    x.map_or_else(|| "—".into(), |n| format!("{n:.2} %"))
}
pub(super) fn age(t: u64, at: u64) -> String {
    let d = t.saturating_sub(at);
    match d {
        0 => "现在".into(),
        1..60 => format!("{d} 秒前"),
        60..3600 => format!("{} 分钟前", d / 60),
        3600..86400 => format!("{} 小时 {} 分前", d / 3600, d / 60 % 60),
        _ => format!("{} 天 {} 小时前", d / DAY, d / 3600 % 24),
    }
}

pub(super) struct Report {
    at: u64,
    keep: Keep,
    session: Option<Value>,
    events: Vec<Event>,
    history: Vec<Bucket>,
}
impl Monitor {
    pub(super) fn report(&self, at: u64) -> Option<Report> {
        self.report_at(at, self.started.elapsed().as_secs())
    }
    pub(super) fn report_at(&self, at: u64, elapsed: u64) -> Option<Report> {
        if self.off() {
            return None;
        }
        let keep = self.store.settings.keep;
        let valid = |t| t <= at && at - t < keep.seconds();
        // Cumulative counters cannot be split at the retention boundary.
        let session = (elapsed < keep.seconds()).then(|| {
            let s = &self.stats;
            let n = s.count();
            let avg = |v: f64| (n > 0).then(|| v / n as f64);
            let [popup, silent, blocked, locked, paused, system, error] = s.outcomes;
            let checks: Vec<_> = self.checks_at(at).into_iter().map(|Check(name, level, fact, tip)|
                json!({"name":name,"status":level.label(),"fact":fact,"advice":tip})).collect();
            json!({
                "seconds":elapsed,"received":n,"checks":checks,
                "outcomes":{"popup":popup,"silent":silent,"blocked":blocked,"locked":locked,"paused":paused,"system":system,"error":error},
                "mean_ms":avg(s.sum),"max_ms":(n>0).then_some(s.max),"recent_p95_ms":s.p95(),"p95_count":s.recent.len(),
                "mean_queue_ms":avg(s.queue),"mean_first_ds_ms":avg(s.first),"timeouts":s.timeouts,"protocol_errors":s.protocol,
                "ready":s.ready,"lost":s.lost,"retries":s.retries,"rebuilds":s.rebuilt,
                "restored_unknown":s.restored,"manual_ready":s.manual,"resume_ready":s.wakes,
                "first_ready_ms":s.startup,"last_wait_ms":s.last_wait,"listening":s.listening && !s.stopped,
                "samples":s.samples,"sample_failures":s.missed,"latest":s.trend.back(),
                "thread_stopped":s.stopped,"save_failures":s.saves,"storage_error":self.failed || self.damaged
            })
        });
        Some(Report {
            at,
            keep,
            session,
            events: self
                .store
                .events
                .iter()
                .rev()
                .filter(|e| valid(e.at))
                .copied()
                .collect(),
            history: self
                .store
                .series
                .iter()
                .filter(|b| valid(b.at))
                .cloned()
                .collect(),
        })
    }
}
impl Report {
    pub(super) fn json(&self) -> Value {
        let events: Vec<_> = self.events.iter().enumerate().map(|(i,e)|
            json!({"id":i+1,"seconds_ago":self.at-e.at,"event":e.kind,"label":e.kind.label(),"wait_ms":e.wait_ms})).collect();
        let history: Vec<_> = self.history.iter().map(|b|json!({
            "build":b.build,"seconds_ago":self.at-b.at,"received":b.count,"sum_ms":b.sum_ms,
            "popup":b.shown,"retries":b.retries,"lost":b.interruptions,"ready":b.ready,"last_sample":b.usage
        })).collect();
        let received: u64 = self.history.iter().map(|b| u64::from(b.count)).sum();
        let popup: u64 = self.history.iter().map(|b| u64::from(b.shown)).sum();
        let oldest = self
            .events
            .iter()
            .map(|e| e.at)
            .chain(self.history.iter().map(|b| b.at))
            .min();
        json!({
            "schema":2,"version":VERSION,"requested_days":7,"retention":self.keep.label(),
            "oldest_seconds_ago":oldest.map(|t|self.at-t),
            "summary":{"intervals":history.len(),"received":received,"popup":popup},
            "scope":"summary 仅统计保留的约五分钟时段，缺测不补零。session 是本次监控累计，与历史重叠，超出保留期时省略为 null。事件从新到旧，时间为距导出的秒数。",
            "units":"耗时为毫秒，从电脑收到事件到生成预览。内存单位 MiB，CPU 为百分比，I/O 为进程累计字节。",
            "limits":"system 包括系统限制和通知状态查询失败。触发弹窗不保证可见，连接就绪不证明通知送达。无法判断外部干预或手机端发送总数。",
            "session":self.session,"events":events,"history":history
        })
    }
    pub(super) fn save(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.json())?;
        std::fs::File::create_new(path)?.write_all(&bytes)
    }
}

pub(super) unsafe fn export(hwnd: HWND) {
    let title = wide("导出近 7 日日志报告");
    let def = wide("json");
    let filter = wide("日志报告 (*.json)\0*.json\0");
    let mut file = [0u16; 32768];
    let name = wide("PulseBridge-近7日日志报告.json");
    file[..name.len()].copy_from_slice(&name);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: def.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_NOTESTFILECREATE,
        ..zeroed()
    };
    if GetSaveFileNameW(&mut dialog) == 0 {
        if CommDlgExtendedError() != 0 {
            PostMessageW(hwnd, window::EXPORTED, 0, 0);
        }
        return;
    }
    let Some(report) = APP.with(|c| c.borrow().as_ref()?.monitor.report(now())) else {
        return;
    };
    let path =
        std::ffi::OsString::from_wide(&file[..file.iter().position(|c| *c == 0).unwrap_or(0)]);
    let target = hwnd as usize;
    if thread::Builder::new()
        .name("diagnostic-export".into())
        .spawn(move || {
            let ok = report.save(Path::new(&path)).is_ok();
            PostMessageW(target as HWND, window::EXPORTED, ok as usize, 0);
        })
        .is_err()
    {
        PostMessageW(hwnd, window::EXPORTED, 0, 0);
    }
}
