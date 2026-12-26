use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[cfg(windows)]
use std::fs::File;
#[cfg(windows)]
use std::io::{Read, Write};
#[cfg(windows)]
use std::process::Command;

#[cfg(windows)]
use crate::bundle::{extract_bundle, read_sfx_payload};

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
    pub add_to_path: bool,
    pub register_native_host: bool,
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

pub fn uninstall_all(install_dir: PathBuf, tx: Sender<ProgressMsg>) {
    #[cfg(windows)]
    {
        let _ = tx.send(ProgressMsg::Status {
            label: "Removing browser native host registration...".into(),
            fraction: 0.20,
        });
        let host = install_dir.join("adm-native-host.exe");
        if host.exists() {
            let _ = Command::new(host).arg("--uninstall").status();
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
        let _ = install_dir;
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
            .args(["add", key, "/v", name, "/t", reg_type, "/d", val, "/f"])
            .status();
    }
}
