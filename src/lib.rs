pub mod ancs;
pub mod ble;

pub const APPLICATION_MUTEX: windows_sys::core::PCWSTR =
    windows_sys::w!("Local\\PulseBridge.Application");

/// Keep hardware tests and the GUI from subscribing to the same phone concurrently.
pub struct ExclusiveRun(windows_sys::Win32::Foundation::HANDLE);

impl ExclusiveRun {
    pub fn acquire() -> ble::Result<Self> {
        use windows_sys::Win32::{
            Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
            System::Threading::CreateMutexW,
        };
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, APPLICATION_MUTEX);
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = Self(handle);
            if already_running {
                return Err("Exit PulseBridge and any running media probe first".into());
            }
            Ok(guard)
        }
    }
}

impl Drop for ExclusiveRun {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}
