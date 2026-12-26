use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[cfg(windows)]
use std::fs::File;
#[cfg(windows)]
use std::io::{Read, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
use crate::bundle::{extract_bundle, read_sfx_payload};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningService {
    pub pid: u32,
    pub exe_name: String,
    pub display_name: &'static str,
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
    pub add_to_path: bool,
    pub register_native_host: bool,
    pub stop_running_services: bool,
}

pub fn classify_service_name(exe_name: &str) -> Option<&'static str> {
    if exe_name.eq_ignore_ascii_case("adm-gui.exe") {
        Some("Arham Download Manager")
    } else if exe_name.eq_ignore_ascii_case("adm-native-host.exe") {
        Some("Browser Native Messaging Host")
    } else if exe_name.eq_ignore_ascii_case("adm.exe") {
        Some("Arham CLI")
    } else {
        None
    }
}

pub fn detect_running_services() -> Vec<RunningService> {
    #[cfg(windows)]
    {
        const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
        const INVALID_HANDLE_VALUE: isize = -1;
        const MAX_PATH: usize = 260;

        #[repr(C)]
        struct ProcessEntry32W {
            dw_size: u32,
            cnt_usage: u32,
            th32_process_id: u32,
            th32_default_heap_id: usize,
            th32_module_id: u32,
            cnt_threads: u32,
            th32_parent_process_id: u32,
            pc_pri_class_base: i32,
            dw_flags: u32,
            sz_exe_file: [u16; MAX_PATH],
        }

        extern "system" {
            fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
            fn Process32FirstW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
            fn Process32NextW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
            fn CloseHandle(h_object: isize) -> i32;
        }

        let self_pid = std::process::id();
        let mut found = Vec::new();

        // Safety: `CreateToolhelp32Snapshot` returns `INVALID_HANDLE_VALUE` on failure.
        // When valid, `ProcessEntry32W.dw_size` is initialized before iteration and the handle
        // is closed exactly once before returning.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE || snapshot == 0 {
                return found;
            }

            let mut entry: ProcessEntry32W = std::mem::zeroed();
            entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;

            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32_process_id != self_pid {
                        let len = entry
                            .sz_exe_file
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.sz_exe_file.len());
                        let exe_name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                        if let Some(display_name) = classify_service_name(&exe_name) {
                            found.push(RunningService {
                                pid: entry.th32_process_id,
                                exe_name,
                                display_name,
                            });
                        }
                    }

                    entry.sz_exe_file = [0; MAX_PATH];
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }

            CloseHandle(snapshot);
        }

        found.sort_by(|a, b| {
            a.exe_name
                .to_ascii_lowercase()
                .cmp(&b.exe_name.to_ascii_lowercase())
                .then_with(|| a.pid.cmp(&b.pid))
        });
        found
    }

    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn stop_running_services() -> Result<usize, String> {
    #[cfg(windows)]
    {
        const PROCESS_TERMINATE: u32 = 0x0001;
        const SYNCHRONIZE: u32 = 0x0010_0000;

        extern "system" {
            fn OpenProcess(access: u32, inherit_handle: i32, process_id: u32) -> isize;
            fn TerminateProcess(process: isize, exit_code: u32) -> i32;
            fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
            fn CloseHandle(handle: isize) -> i32;
        }

        let services = detect_running_services();
        if services.is_empty() {
            return Ok(0);
        }

        let mut stopped = 0usize;
        for svc in &services {
            // Safety: `OpenProcess` returns 0 on failure; valid handles are terminated,
            // waited on, and closed exactly once.
            unsafe {
                let handle = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, svc.pid);
                if handle != 0 {
                    if TerminateProcess(handle, 0) != 0 {
                        WaitForSingleObject(handle, 5_000);
                        stopped += 1;
                    }
                    CloseHandle(handle);
                }
            }
        }

        let mut remaining = detect_running_services();
        for _ in 0..15 {
            if remaining.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            remaining = detect_running_services();
        }

        if !remaining.is_empty() {
            let list = remaining
                .iter()
                .map(|s| format!("{} (PID {})", s.exe_name, s.pid))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "Could not stop running service(s): {list}. Please close them manually (or run Setup as Administrator) and try again."
            ));
        }

        std::thread::sleep(std::time::Duration::from_millis(150));
        Ok(stopped)
    }

    #[cfg(not(windows))]
    {
        Ok(0)
    }
}

#[derive(Debug, Clone)]
pub enum ProgressMsg {
    Status { label: String, fraction: f32 },
    Done { message: String },
    Error(String),
}

pub fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("ArhamDownloadManager");
    }
    PathBuf::from("ArhamDownloadManager")
}

/// Waits up to `timeout_ms` for a running process to exit so locked executables can be replaced.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    #[cfg(windows)]
    {
        if pid == 0 {
            return;
        }
        const SYNCHRONIZE: u32 = 0x0010_0000;
        extern "system" {
            fn OpenProcess(access: u32, inherit_handle: i32, process_id: u32) -> isize;
            fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
            fn CloseHandle(handle: isize) -> i32;
        }
        // Safety: `OpenProcess` returns 0 on failure; valid handles are waited on and closed once.
        unsafe {
            let handle = OpenProcess(SYNCHRONIZE, 0, pid);
            if handle != 0 {
                WaitForSingleObject(handle, timeout_ms);
                CloseHandle(handle);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, timeout_ms);
    }
}

pub fn install_all(opts: InstallOptions, exe_path: PathBuf, tx: Sender<ProgressMsg>) {
    #[cfg(windows)]
    {
        if opts.stop_running_services {
            let _ = tx.send(ProgressMsg::Status {
                label: "Stopping running Arham Download Manager services...".into(),
                fraction: 0.03,
            });
            if let Err(e) = stop_running_services() {
                let _ = tx.send(ProgressMsg::Error(e));
                return;
            }
        }

        let _ = tx.send(ProgressMsg::Status {
            label: "Reading installer package...".into(),
            fraction: 0.05,
        });

        let (stub_len, payload) = match read_sfx_payload(&exe_path) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(ProgressMsg::Error(e));
                return;
            }
        };

        let total_bytes = match extract_bundle(&payload, &opts.install_dir, |name, idx, total| {
            let frac = 0.08 + 0.62 * (idx as f32 / total.max(1) as f32);
            let _ = tx.send(ProgressMsg::Status {
                label: format!("Extracting {name} ({idx}/{total})"),
                fraction: frac,
            });
        }) {
            Ok(b) => b,
            Err(e) => {
                let _ = tx.send(ProgressMsg::Error(e));
                return;
            }
        };

        let _ = tx.send(ProgressMsg::Status {
            label: "Installing uninstaller...".into(),
            fraction: 0.74,
        });
        let uninst_path = opts.install_dir.join("uninstall.exe");
        let _ = copy_stub(&exe_path, stub_len, &uninst_path);

        let gui_exe = opts.install_dir.join("adm-gui.exe");
        if opts.create_start_menu_shortcut {
            let _ = tx.send(ProgressMsg::Status {
                label: "Creating Start Menu shortcut...".into(),
                fraction: 0.80,
            });
            if let Ok(appdata) = std::env::var("APPDATA") {
                let lnk = PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Arham Download Manager.lnk");
                create_shortcut(&lnk, &gui_exe, &opts.install_dir);
            }
        }

        if opts.create_desktop_shortcut {
            let _ = tx.send(ProgressMsg::Status {
                label: "Creating Desktop shortcut...".into(),
                fraction: 0.84,
            });
            if let Ok(profile) = std::env::var("USERPROFILE") {
                let lnk = PathBuf::from(profile)
                    .join("Desktop")
                    .join("Arham Download Manager.lnk");
                create_shortcut(&lnk, &gui_exe, &opts.install_dir);
            }
        }

        if opts.add_to_path {
            let _ = tx.send(ProgressMsg::Status {
                label: "Adding CLI to user PATH...".into(),
                fraction: 0.89,
            });
            update_user_path(&opts.install_dir, true);
        }

        let _ = tx.send(ProgressMsg::Status {
            label: "Registering in Windows Installed Apps...".into(),
            fraction: 0.93,
        });
        register_uninstall_entry(&opts.install_dir, &gui_exe, &uninst_path, total_bytes);

        if opts.register_native_host {
            let _ = tx.send(ProgressMsg::Status {
                label: "Registering browser extension & native host...".into(),
                fraction: 0.97,
            });
            let host = opts.install_dir.join("adm-native-host.exe");
            let ext_dir = opts.install_dir.join("browser-extension");
            if host.exists() {
                let _ = Command::new(host)
                    .creation_flags(CREATE_NO_WINDOW)
                    .args([
                        "--setup-browsers",
                        "--extension-dir",
                        &ext_dir.to_string_lossy(),
                    ])
                    .status();
            }
        }

        let _ = tx.send(ProgressMsg::Done {
            message: format!("Installed cleanly to {}", opts.install_dir.display()),
        });
    }

    #[cfg(not(windows))]
    {
        let _ = (opts, exe_path);
        let _ = tx.send(ProgressMsg::Error(
            "Graphical Setup.exe installer is supported on Windows.".into(),
        ));
    }
}

pub fn uninstall_all(install_dir: PathBuf, stop_services: bool, tx: Sender<ProgressMsg>) {
    #[cfg(windows)]
    {
        if stop_services {
            let _ = tx.send(ProgressMsg::Status {
                label: "Stopping running Arham Download Manager services...".into(),
                fraction: 0.08,
            });
            if let Err(e) = stop_running_services() {
                let _ = tx.send(ProgressMsg::Error(e));
                return;
            }
        }

        let _ = tx.send(ProgressMsg::Status {
            label: "Removing browser native host registration...".into(),
            fraction: 0.20,
        });
        let host = install_dir.join("adm-native-host.exe");
        if host.exists() {
            let _ = Command::new(host)
                .creation_flags(CREATE_NO_WINDOW)
                .arg("--uninstall")
                .status();
        }

        let _ = tx.send(ProgressMsg::Status {
            label: "Removing shortcuts...".into(),
            fraction: 0.40,
        });
        if let Ok(appdata) = std::env::var("APPDATA") {
            let _ = std::fs::remove_file(
                PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Arham Download Manager.lnk"),
            );
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let _ = std::fs::remove_file(
                PathBuf::from(profile)
                    .join("Desktop")
                    .join("Arham Download Manager.lnk"),
            );
        }

        let _ = tx.send(ProgressMsg::Status {
            label: "Updating user PATH...".into(),
            fraction: 0.60,
        });
        update_user_path(&install_dir, false);

        let _ = tx.send(ProgressMsg::Status {
            label: "Removing registry entry...".into(),
            fraction: 0.75,
        });
        let _ = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\ArhamDownloadManager",
                "/f",
            ])
            .status();

        let _ = tx.send(ProgressMsg::Status {
            label: "Removing application files...".into(),
            fraction: 0.90,
        });
        for name in [
            "adm-gui.exe",
            "adm.exe",
            "adm-native-host.exe",
            "README.md",
            "LICENSE",
            "NOTICE",
        ] {
            let _ = std::fs::remove_file(install_dir.join(name));
        }
        let _ = std::fs::remove_dir_all(install_dir.join("browser-extension"));

        // Deferred self-removal of uninstall.exe and the empty install directory.
        let dir_str = install_dir.to_string_lossy().replace('"', "");
        let _ = Command::new("cmd")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/C",
                &format!("ping 127.0.0.1 -n 2 >NUL & rmdir /S /Q \"{dir_str}\""),
            ])
            .spawn();

        let _ = tx.send(ProgressMsg::Done {
            message: "Arham Download Manager has been uninstalled.".into(),
        });
    }

    #[cfg(not(windows))]
    {
        let _ = (install_dir, stop_services);
        let _ = tx.send(ProgressMsg::Error(
            "Graphical uninstaller is supported on Windows.".into(),
        ));
    }
}

pub fn launch_app(install_dir: &Path) {
    let exe = install_dir.join(if cfg!(windows) {
        "adm-gui.exe"
    } else {
        "adm-gui"
    });
    if exe.exists() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

#[cfg(windows)]
fn copy_stub(src_exe: &Path, stub_len: u64, dst_exe: &Path) -> std::io::Result<()> {
    let mut src = File::open(src_exe)?;
    let mut dst = File::create(dst_exe)?;
    let mut remaining = stub_len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = remaining.min(buf.len() as u64) as usize;
        let n = src.read(&mut buf[..to_read])?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn create_shortcut(lnk_path: &Path, target: &Path, work_dir: &Path) {
    let escape = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.IconLocation = '{},0'; \
         $s.Description = 'Arham Download Manager'; \
         $s.Save()",
        escape(lnk_path),
        escape(target),
        escape(work_dir),
        escape(target),
    );
    let _ = Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status();
}

#[cfg(windows)]
fn update_user_path(install_dir: &Path, add: bool) {
    let dir_esc = install_dir.to_string_lossy().replace('\'', "''");
    let script = if add {
        format!(
            "$d = '{dir_esc}'; \
             $p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             if ($null -eq $p) {{ $p = '' }}; \
             $parts = $p -split ';' | Where-Object {{ $_ -ne '' }}; \
             if ($parts -notcontains $d) {{ \
               [Environment]::SetEnvironmentVariable('Path', ((@($parts) + $d) -join ';'), 'User') \
             }}"
        )
    } else {
        format!(
            "$d = '{dir_esc}'; \
             $p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             if ($p) {{ \
               $parts = $p -split ';' | Where-Object {{ $_ -ne '' -and $_ -ne $d }}; \
               [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User') \
             }}"
        )
    };
    let _ = Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status();
}

#[cfg(windows)]
fn register_uninstall_entry(
    install_dir: &Path,
    gui_exe: &Path,
    uninst_exe: &Path,
    total_bytes: u64,
) {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\ArhamDownloadManager";
    let size_kb = (total_bytes / 1024).max(1).to_string();
    let uninst_cmd = format!("\"{}\" --uninstall", uninst_exe.display());
    let icon_val = format!("{},0", gui_exe.display());

    let entries: &[(&str, &str, &str)] = &[
        ("DisplayName", "REG_SZ", "Arham Download Manager"),
        ("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION")),
        ("Publisher", "REG_SZ", "Kamruzzman Shuvo"),
        ("URLInfoAbout", "REG_SZ", "https://github.com/kazishuvo22"),
        ("InstallLocation", "REG_SZ", &install_dir.to_string_lossy()),
        ("DisplayIcon", "REG_SZ", &icon_val),
        ("UninstallString", "REG_SZ", &uninst_cmd),
        ("EstimatedSize", "REG_DWORD", &size_kb),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ];

    for (name, reg_type, val) in entries {
        let _ = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["add", key, "/v", name, "/t", reg_type, "/d", val, "/f"])
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_service_name_matches_known_binaries_case_insensitively() {
        assert_eq!(
            classify_service_name("adm-gui.exe"),
            Some("Arham Download Manager")
        );
        assert_eq!(
            classify_service_name("ADM-GUI.EXE"),
            Some("Arham Download Manager")
        );
        assert_eq!(
            classify_service_name("adm-native-host.exe"),
            Some("Browser Native Messaging Host")
        );
        assert_eq!(classify_service_name("ADM.EXE"), Some("Arham CLI"));
        assert_eq!(classify_service_name("adm-setup.exe"), None);
        assert_eq!(classify_service_name("uninstall.exe"), None);
        assert_eq!(classify_service_name("explorer.exe"), None);
    }

    #[test]
    fn detect_running_services_never_includes_current_process() {
        let self_pid = std::process::id();
        let services = detect_running_services();
        assert!(services.iter().all(|s| s.pid != self_pid));
    }
}
