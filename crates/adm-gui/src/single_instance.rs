//! Cross-platform single-instance lock and existing-window activation for `adm-gui`.

use std::path::Path;
use std::time::Duration;

use adm_core::{read_endpoint, IpcClient, IpcRequest, IpcResponse};

#[cfg(windows)]
const WINDOWS_MUTEX_NAME: &str = r"Local\ArhamDownloadManager_SingleInstance";

/// OS-level handle holding the single-instance lock for the lifetime of `adm-gui`.
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: isize,
    #[cfg(unix)]
    _file: std::fs::File,
}

impl SingleInstanceGuard {
    /// Attempts to acquire the global single-instance lock.
    /// Returns `None` if another `adm-gui` instance is already running.
    pub fn try_acquire() -> Option<Self> {
        #[cfg(windows)]
        {
            Self::try_acquire_named(WINDOWS_MUTEX_NAME)
        }
        #[cfg(unix)]
        {
            let lock_path = adm_core::default_ipc_endpoint_path().with_file_name("adm_gui.lock");
            Self::try_acquire_lock_file(&lock_path)
        }
        #[cfg(not(any(windows, unix)))]
        {
            Some(Self {})
        }
    }

    #[cfg(windows)]
    pub(crate) fn try_acquire_named(name: &str) -> Option<Self> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        const ERROR_ALREADY_EXISTS: u32 = 183;

        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                lp_mutex_attributes: *const core::ffi::c_void,
                b_initial_owner: i32,
                lp_name: *const u16,
            ) -> isize;
            fn GetLastError() -> u32;
            fn CloseHandle(h_object: isize) -> i32;
        }

        let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        // Safety: `wide` is NUL-terminated and valid for the duration of `CreateMutexW`.
        // Returned handle is closed immediately on duplicate or on `Drop`.
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
            if handle == 0 {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }

    #[cfg(unix)]
    pub(crate) fn try_acquire_lock_file(path: &Path) -> Option<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;

        const LOCK_EX: i32 = 2;
        const LOCK_NB: i32 = 4;

        extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
            .ok()?;
        // Safety: `file.as_raw_fd()` is a valid open file descriptor owned by `file`.
        let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
        if rc == 0 {
            Some(Self { _file: file })
        } else {
            None
        }
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(h_object: isize) -> i32;
        }
        if self.handle != 0 {
            // Safety: `self.handle` is a live mutex handle owned exclusively by this guard.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = 0;
        }
    }
}

/// Grants the running instance permission to bring its window to the foreground on Windows.
pub fn allow_foreground_window(pid: u32) {
    #[cfg(windows)]
    {
        if pid == 0 {
            return;
        }
        #[link(name = "user32")]
        extern "system" {
            fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
        }
        // Safety: harmless Win32 permission hint for an existing process ID.
        unsafe {
            let _ = AllowSetForegroundWindow(pid);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}

/// Notifies an already-running `adm-gui` instance to focus its main window (or enqueue a link).
pub fn activate_existing_instance(
    endpoint_path: &Path,
    initial_url: Option<&str>,
    start_minimized: bool,
) -> bool {
    if initial_url.is_none() && start_minimized {
        return true;
    }

    let request = if let Some(url) = initial_url {
        IpcRequest::Enqueue {
            url: url.to_string(),
            filename: None,
            referrer: None,
            user_agent: None,
            cookies: None,
            headers: Vec::new(),
            connections: None,
            output_dir: None,
        }
    } else {
        IpcRequest::FocusMain
    };

    for attempt in 0..15 {
        if let Ok(ep) = read_endpoint(endpoint_path) {
            allow_foreground_window(ep.pid);
            if matches!(
                IpcClient::send_sync(endpoint_path, request.clone()),
                Ok(IpcResponse::Focused | IpcResponse::Enqueued { .. })
            ) {
                return true;
            }
        }
        if attempt < 14 {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn single_instance_mutex_blocks_second_acquire_until_dropped() {
        let name = format!(
            r"Local\ArhamDownloadManager_TestMutex_{}",
            std::process::id()
        );
        let first = SingleInstanceGuard::try_acquire_named(&name);
        assert!(first.is_some(), "first acquire should succeed");

        let second = SingleInstanceGuard::try_acquire_named(&name);
        assert!(
            second.is_none(),
            "second acquire while held must return None"
        );

        drop(first);
        let third = SingleInstanceGuard::try_acquire_named(&name);
        assert!(third.is_some(), "re-acquire after drop should succeed");
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_flock_blocks_second_acquire_until_dropped() {
        let path = std::env::temp_dir().join(format!("adm_gui_test_{}.lock", std::process::id()));
        let first = SingleInstanceGuard::try_acquire_lock_file(&path);
        assert!(first.is_some(), "first acquire should succeed");

        let second = SingleInstanceGuard::try_acquire_lock_file(&path);
        assert!(
            second.is_none(),
            "second acquire while held must return None"
        );

        drop(first);
        let third = SingleInstanceGuard::try_acquire_lock_file(&path);
        assert!(third.is_some(), "re-acquire after drop should succeed");
        let _ = std::fs::remove_file(&path);
    }
}
