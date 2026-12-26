//! Generate a fresh, frozen allow-listed preview. Never include App::detail or serialize Store.
use super::*;
use serde_json::{json, Value};
use std::{fmt::Write, os::windows::ffi::OsStringExt};
use windows_sys::Win32::{
    System::{DataExchange::*, Memory::*, Registry::*},
    UI::Controls::Dialogs::*,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Options {
    pub timeline: bool,
    pub system: bool,
    pub adapter: bool,
    pub displays: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Summary,
    Ai,
    Markdown,
    Json,
    Bundle,
}
impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Summary => "复制摘要",
            Self::Ai => "复制 AI 报告",
            Self::Markdown => "导出 Markdown",
            Self::Json => "导出 JSON",
            Self::Bundle => "导出诊断包",
        }
    }
    pub fn copy(self) -> bool {
        matches!(self, Self::Summary | Self::Ai)
    }
}

fn registry(key: &str, name: &str) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 128];
        let mut n = 256;
        if RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut n,
        ) != 0
        {
            return None;
        }
        Some(String::from_utf16_lossy(
            &buf[..buf.iter().position(|v| *v == 0)?],
        ))
    }
}
fn numeric(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.split('.')
            .all(|p| p.parse::<u32>().is_ok() && p.bytes().all(|b| b.is_ascii_digit()))
}
fn adapter() -> String {
    for n in 0..32 {
        let key = format!(
            r"SYSTEM\CurrentControlSet\Control\Class\{{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}}\{n:04}"
        );
        let Some(desc) = registry(&key, "DriverDesc") else {
            continue;
        };
        for name in [
            "Realtek Bluetooth Adapter",
            "Intel(R) Wireless Bluetooth(R)",
            "MediaTek Bluetooth Adapter",
            "Generic Bluetooth Adapter",
            "Qualcomm Atheros Bluetooth 4.0",
        ] {
            if desc.eq_ignore_ascii_case(name) {
                let v = registry(&key, "DriverVersion")
                    .filter(|x| numeric(x))
                    .unwrap_or_else(|| "未知".into());
                return format!("{name} / {v}（已安装，未确认在用）");
            }
        }
    }
    "未识别".into()
}
impl Options {
    fn environment(self) -> Vec<String> {
        let mut v = vec![];
        if self.system {
            let build = registry(
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                "CurrentBuildNumber",
            )
            .filter(|x| numeric(x))
            .unwrap_or_else(|| "未知".into());
            v.push(format!(
                "Windows build {build} / {}",
                std::env::consts::ARCH
            ));
        }
        if self.adapter {
            v.push(format!("蓝牙驱动：{}", adapter()));
        }
        if self.displays {
            unsafe {
                v.push(format!(
                    "显示器 {}，系统 DPI {}",
                    GetSystemMetrics(SM_CMONITORS),
                    GetDpiForSystem()
                ));
            }
        }
        v
    }
}
pub(super) fn ms(x: Option<f64>) -> String {
    x.map_or_else(|| "—".into(), |n| format!("{n:.1} ms"))
}
pub(super) fn cpu(x: Option<f64>) -> String {
    x.map_or_else(|| "—".into(), |n| format!("{n:.2}%"))
}
pub(super) fn age(t: u64, at: u64) -> String {
    let d = t.saturating_sub(at);
    format!("-{:02}:{:02}:{:02}", d / 3600, d / 60 % 60, d % 60)
}
impl Monitor {
    pub(super) fn report(&self, fmt: Format, opt: Options) -> String {
        if self.off() {
            return String::new();
        }
        let t = now();
        let s = &self.stats;
        let n = s.count();
        let avg = |v: f64| (n > 0).then(|| v / n as f64);
        let elapsed = self.started.elapsed().as_secs();
        let checks = self.checks();
        let env = opt.environment();
        let [popup, silent, blocked, locked, paused, system, error] = s.outcomes;
        let mut text=format!("# PulseBridge {VERSION} 运行诊断\n\n{}\n\n本次监控 {elapsed} 秒。接收 {n} 条，触发弹窗 {popup}，静默 {silent}，规则拦截 {blocked}，锁屏 {locked}，暂停 {paused}，系统限制或查询失败 {system}，工作区错误 {error}。\n",self.summary());
        let _=writeln!(text,"\n解析平均 {}，最近 {}，最大 {}，最近 {} 条 P95 {}。排队平均 {}，提交请求到首段平均 {}。",
            ms(avg(s.sum)),ms(s.recent.back().copied()),ms((n>0).then_some(s.max)),s.recent.len(),ms(s.p95()),ms(avg(s.queue)),ms(avg(s.first)));
        let _=writeln!(text,"\n就绪 {} 次，中断 {} 次，重试 {} 次，重建 {} 次。恢复（干预未知）{} 次，手动重连后就绪 {} 次，唤醒后就绪 {} 次。最近接通至就绪 {}。\n",
            s.ready,s.lost,s.retries,s.rebuilt,s.restored,s.manual,s.wakes,ms(s.last_wait.map(|x|x as f64)));
        if let Some(u) = s.trend.back() {
            let _ = writeln!(
                text,
                "最近采样：CPU {}，私有内存 {:.1} MiB，工作集 {:.1} MiB，句柄 {}，线程 {}。\n",
                cpu(u.cpu),
                u.private_mb,
                u.working_mb,
                u.handles,
                u.threads.map_or_else(|| "未知".into(), |x| x.to_string())
            );
        }
        for Check(name, level, fact, tip) in &checks {
            let _ = writeln!(text, "- {name}（{}）：{fact}。{tip}", level.label());
        }
        text.push_str("\n解析从电脑收到 ANCS 事件计到生成预览。无法判断手机端送达率、端到端延迟、用户是否看到弹窗或系统外部干预。\n");
        for line in &env {
            let _ = writeln!(text, "- {line}");
        }
        let mut timeline = vec![];
        if opt.timeline {
            let _ = writeln!(
                text,
                "\n## 保留期内最近事件（最多 64 条，距报告生成的时:分:秒）"
            );
            for (i, e) in self
                .store
                .events
                .iter()
                .rev()
                .filter(|e| t.saturating_sub(e.at) < self.store.settings.keep.seconds())
                .take(64)
                .enumerate()
            {
                let detail = e
                    .wait_ms
                    .map(|d| format!("，接通至就绪 {d} ms"))
                    .unwrap_or_default();
                let _ = writeln!(
                    text,
                    "- E{} {} {}{}",
                    i + 1,
                    age(t, e.at),
                    e.kind.label(),
                    detail
                );
                timeline.push(json!({"id":i+1,"seconds_ago":t.saturating_sub(e.at),"event":e.kind,"wait_ms":e.wait_ms}));
            }
        }
        match fmt {
            Format::Ai=>format!("请分析下列脱敏报告。按证据列出已确认事实、可能原因、无法确定项、用户建议和验证步骤。引用指标或事件编号；不要推断通知内容，不把蓝牙接通等同于通知恢复。\n\n{text}"),
            Format::Markdown|Format::Summary=>text,
            Format::Json|Format::Bundle=>{
                let mut doc=json!({
                    "schema":1,"version":VERSION,"monitor_seconds":elapsed,"summary":text,"received":n,
                    "outcomes":{"popup":popup,"silent":silent,"blocked":blocked,"locked":locked,"paused":paused,"system":system,"error":error},
                    "mean_ms":avg(s.sum),"recent_p95_ms":s.p95(),"p95_count":s.recent.len(),
                    "mean_queue_ms":avg(s.queue),"mean_first_ds_ms":avg(s.first),"timeouts":s.timeouts,"protocol_errors":s.protocol,
                    "ready":s.ready,"lost":s.lost,"retries":s.retries,"rebuilds":s.rebuilt,
                    "restored_unknown":s.restored,"manual_ready":s.manual,"resume_ready":s.wakes,
                    "first_ready_ms":s.startup,"last_wait_ms":s.last_wait,"listening":s.listening && !s.stopped,
                    "samples":s.samples,"sample_failures":s.missed,"latest":s.trend.back(),"environment":env,"events":timeline
                });
                if fmt==Format::Bundle{
                    doc["history"]=Value::Array(self.store.series.iter()
                        .filter(|b|t.saturating_sub(b.at)<self.store.settings.keep.seconds())
                        .map(|b|json!({"build":b.build,"seconds_ago":t.saturating_sub(b.at),
                            "received":b.count,"sum_ms":b.sum_ms,"popup":b.shown,"retries":b.retries,
                            "lost":b.interruptions,"ready":b.ready,"last_sample":b.usage})).collect());
                }
                serde_json::to_string_pretty(&doc).unwrap_or_default()
            }
        }
    }
}
unsafe fn copy(hwnd: HWND, text: &str) -> bool {
    let buf = wide(text);
    let h = GlobalAlloc(GMEM_MOVEABLE, buf.len() * 2);
    if h.is_null() {
        return false;
    }
    let ptr = GlobalLock(h);
    if !ptr.is_null() {
        std::ptr::copy_nonoverlapping(buf.as_ptr(), ptr.cast(), buf.len());
        GlobalUnlock(h);
        if OpenClipboard(hwnd) != 0 {
            let ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
            CloseClipboard();
            if ok {
                return true;
            }
        }
    }
    GlobalFree(h);
    false
}
pub(super) unsafe fn deliver(hwnd: HWND, fmt: Format, text: String) {
    if text.is_empty() {
        return;
    }
    let title = wide("PulseBridge · 诊断报告");
    if fmt.copy() {
        let msg = if copy(hwnd, &text) {
            "已复制预览内容。请仅分享给可信的接收方。"
        } else {
            "无法打开剪贴板，请重试。"
        };
        MessageBoxW(hwnd, wide(msg).as_ptr(), title.as_ptr(), MB_OK);
        return;
    }
    let ext = if fmt == Format::Markdown {
        "md"
    } else {
        "json"
    };
    let def = wide(ext);
    let filter = wide(&format!("诊断报告 (*.{ext})\0*.{ext}\0"));
    let mut file = [0u16; 32768];
    let name = wide(&format!(
        "PulseBridge-{}.{ext}",
        if fmt == Format::Bundle {
            "bundle"
        } else {
            "report"
        }
    ));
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
        return;
    }
    let path =
        std::ffi::OsString::from_wide(&file[..file.iter().position(|c| *c == 0).unwrap_or(0)]);
    let target = hwnd as usize;
    if thread::Builder::new()
        .name("diagnostic-export".into())
        .spawn(move || {
            use std::io::Write;
            let ok = std::fs::File::create_new(path)
                .and_then(|mut f| f.write_all(text.as_bytes()))
                .is_ok();
            PostMessageW(target as HWND, window::EXPORTED, ok as usize, 0);
        })
        .is_err()
    {
        PostMessageW(hwnd, window::EXPORTED, 0, 0);
    }
}
