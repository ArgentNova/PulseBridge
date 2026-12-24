//! Read public release metadata. Never accept a URL or executable from the response.
use super::{Release, Version};
use crate::wide;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(h: *mut c_void) -> Option<Self> {
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

const ENDPOINT: &str = "/repos/ArgentNova/PulseBridge/releases/latest";
const MAX_JSON: usize = 512 * 1024;
fn fetch() -> Option<String> {
    let start = Instant::now();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("PulseBridge").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 8000, 8000, 10000) == 0 {
            return None;
        }
        let host = Handle::new(WinHttpConnect(
            session.0,
            wide("api.github.com").as_ptr(),
            443,
            0,
        ))?;
        let req = Handle::new(WinHttpOpenRequest(
            host.0,
            wide("GET").as_ptr(),
            wide(ENDPOINT).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disable =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disable as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            if start.elapsed() > Duration::from_secs(30)
                || WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0
                || data.len() + n as usize > MAX_JSON
            {
                return None;
            }
            if n == 0 {
                return String::from_utf8(data).ok();
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
    }
}

fn decode(text: &str) -> Option<Release> {
    let object: serde_json::Value = serde_json::from_str(text).ok()?;
    if object["draft"].as_bool()? || object["prerelease"].as_bool()? {
        return None;
    }
    let tag = object["tag_name"].as_str()?;
    let version = Version::parse(tag.strip_prefix('v')?)?;
    let zip = object["assets"].as_array()?.iter().find_map(|item| {
        if item["name"] != "PulseBridge-Windows-x64.zip" || item["state"] != "uploaded" {
            return None;
        }
        let bytes = item["size"].as_u64()?;
        (bytes > 0).then_some(bytes.div_ceil(1024))
    })?;
    let body = object["body"].as_str().unwrap_or_default();
    let notes = body
        .lines()
        .filter_map(|s| s.trim().strip_prefix("- "))
        .filter(|s| !s.is_empty())
        .take(3)
        .map(|line| line.chars().filter(|c| !c.is_control()).take(120).collect())
        .collect();
    Some(Release {
        version,
        kib: zip,
        notes,
    })
}

pub(super) fn latest() -> Option<Release> {
    decode(&fetch()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_published_stable_release_and_windows_asset() {
        let sample = r###"{"draft":false,"prerelease":false,"tag_name":"v0.10.0","body":"## 变化\r\n- 更新提醒\n- 本地设置","assets":[{"name":"PulseBridge-Windows-x64.zip","size":1025,"state":"uploaded"}]}"###;
        let info = decode(sample).unwrap();
        assert_eq!(info.kib, 2);
        assert_eq!(info.notes, ["更新提醒", "本地设置"]);
        for (a, b) in [
            ("false", "true"),
            ("v0.10.0", "v0.10.0-beta"),
            ("x64", "arm64"),
            ("uploaded", "starter"),
            ("1025", "0"),
        ] {
            assert!(decode(&sample.replace(a, b)).is_none());
        }
        assert!(decode("<html>error</html>").is_none());
    }
    #[test]
    #[ignore = "requires access to the public GitHub release API"]
    fn live_release() {
        let r = latest().expect("GitHub release metadata");
        println!("{} ({} KiB)", r.version, r.kib);
    }
}
