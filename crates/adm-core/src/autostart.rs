//! Cross-platform OS login auto-start registration (Windows Run key,
//! macOS LaunchAgents plist, and Linux XDG autostart `.desktop` entry).

use std::path::{Path, PathBuf};

/// CLI flag passed to `adm-gui` when launched automatically on OS login.
pub const AUTOSTART_ARG: &str = "--autostart";
/// Windows HKCU Run subkey path (relative to `HKEY_CURRENT_USER`).
pub const WINDOWS_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Windows Run registry value name.
pub const WINDOWS_RUN_VALUE: &str = "ArhamDownloadManager";
/// macOS LaunchAgent reverse-DNS label.
pub const MACOS_AGENT_LABEL: &str = "com.arham.download-manager";
/// Linux XDG autostart desktop entry filename.
pub const LINUX_DESKTOP_FILE: &str = "arham-download-manager.desktop";

/// Formats the Windows `HKCU\...\Run` command string with proper quoting.
pub fn format_windows_run_command(exe_path: &Path) -> String {
    format!("\"{}\" {}", exe_path.display(), AUTOSTART_ARG)
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders a valid macOS LaunchAgent plist launching `exe_path --autostart`.
pub fn render_macos_launch_agent_plist(exe_path: &Path) -> String {
    let escaped_exe = escape_xml(&exe_path.to_string_lossy());
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\">\n",
            "<dict>\n",
            "  <key>Label</key>\n",
            "  <string>{label}</string>\n",
            "  <key>ProgramArguments</key>\n",
            "  <array>\n",
            "    <string>{exe}</string>\n",
            "    <string>{arg}</string>\n",
            "  </array>\n",
            "  <key>RunAtLoad</key>\n",
            "  <true/>\n",
            "  <key>KeepAlive</key>\n",
            "  <false/>\n",
            "  <key>ProcessType</key>\n",
            "  <string>Interactive</string>\n",
            "</dict>\n",
            "</plist>\n",
        ),
        label = MACOS_AGENT_LABEL,
        exe = escaped_exe,
        arg = AUTOSTART_ARG,
    )
}

fn escape_desktop_exec_arg(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders a Freedesktop XDG autostart `.desktop` entry launching `exe_path --autostart`.
pub fn render_linux_desktop_entry(exe_path: &Path) -> String {
    let escaped_exe = escape_desktop_exec_arg(&exe_path.to_string_lossy());
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name=Arham Download Manager\n\
Comment=Lightweight multi-threaded download manager\n\
Exec=\"{escaped_exe}\" {AUTOSTART_ARG}\n\
Icon=arham-download-manager\n\
Terminal=false\n\
Categories=Network;FileTransfer;\n\
StartupWMClass=adm-gui\n\
X-GNOME-Autostart-enabled=true\n"
    )
}

/// Computes the macOS LaunchAgent plist path relative to `home`.
pub fn macos_plist_path_from(home: Option<&Path>) -> Option<PathBuf> {
    home.filter(|p| !p.as_os_str().is_empty()).map(|h| {
        h.join("Library")
            .join("LaunchAgents")
            .join(format!("{MACOS_AGENT_LABEL}.plist"))
    })
}

/// Computes the Linux XDG autostart desktop entry path, preferring `XDG_CONFIG_HOME`.
pub fn linux_autostart_path_from(
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg_config_home.filter(|p| !p.as_os_str().is_empty()) {
        return Some(xdg.join("autostart").join(LINUX_DESKTOP_FILE));
    }
    home.filter(|p| !p.as_os_str().is_empty())
        .map(|h| h.join(".config").join("autostart").join(LINUX_DESKTOP_FILE))
}

/// Resolves the executable path that should be registered for auto-start.
pub fn resolve_gui_executable() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(appimage);
        if p.exists() {
            return Ok(p);
        }
    }

    let current = std::env::current_exe()
        .map_err(|e| format!("Failed to resolve current executable path: {e}"))?;
    let expected_name = if cfg!(windows) {
        "adm-gui.exe"
    } else {
        "adm-gui"
    };
    let is_gui = current
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(expected_name));
    if !is_gui {
        let sibling = current.with_file_name(expected_name);
        if sibling.exists() {
            return Ok(sibling);
        }
    }
    Ok(current)
}

#[cfg(target_os = "macos")]
fn macos_plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    macos_plist_path_from(home.as_deref())
}

#[cfg(target_os = "linux")]
fn linux_autostart_path() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    linux_autostart_path_from(xdg.as_deref(), home.as_deref())
}

fn validate_autostart_exe(exe: &Path) -> Result<(), String> {
    let raw = exe.to_string_lossy();
    if raw.trim().is_empty() {
        return Err("Auto-start executable path cannot be empty.".into());
    }
    if !exe.is_absolute() {
        return Err("Auto-start executable path must be absolute.".into());
    }
    if raw.contains('\0') || raw.contains('\r') || raw.contains('\n') {
        return Err("Auto-start executable path contains invalid control characters.".into());
    }
    Ok(())
}

/// Enables or disables OS auto-start on user login.
pub fn set_autostart(enabled: bool, exe_path: Option<&Path>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if enabled {
            let exe = match exe_path {
                Some(p) => p.to_path_buf(),
                None => resolve_gui_executable()?,
            };
            validate_autostart_exe(&exe)?;
            let cmd = format_windows_run_command(&exe);
            win_reg::set_run_value(WINDOWS_RUN_KEY, WINDOWS_RUN_VALUE, &cmd)
        } else {
            win_reg::delete_run_value(WINDOWS_RUN_KEY, WINDOWS_RUN_VALUE)
        }
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_plist_path()
            .ok_or_else(|| "Could not determine HOME directory for LaunchAgents.".to_string())?;
        if enabled {
            let exe = match exe_path {
                Some(p) => p.to_path_buf(),
                None => resolve_gui_executable()?,
            };
            validate_autostart_exe(&exe)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create LaunchAgents directory: {e}"))?;
            }
            let plist = render_macos_launch_agent_plist(&exe);
            std::fs::write(&path, plist)
                .map_err(|e| format!("Failed to write LaunchAgent plist: {e}"))
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("Failed to remove LaunchAgent plist: {e}")),
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let path = linux_autostart_path()
            .ok_or_else(|| "Could not determine XDG autostart directory.".to_string())?;
        if enabled {
            let exe = match exe_path {
                Some(p) => p.to_path_buf(),
                None => resolve_gui_executable()?,
            };
            validate_autostart_exe(&exe)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create autostart directory: {e}"))?;
            }
            let entry = render_linux_desktop_entry(&exe);
            std::fs::write(&path, entry)
                .map_err(|e| format!("Failed to write autostart desktop entry: {e}"))
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("Failed to remove autostart desktop entry: {e}")),
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (enabled, exe_path);
        Err("Auto-start on login is not supported on this platform.".into())
    }
}

/// Returns whether OS login auto-start is currently registered for this user.
pub fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        win_reg::has_run_value(WINDOWS_RUN_KEY, WINDOWS_RUN_VALUE)
    }

    #[cfg(target_os = "macos")]
    {
        macos_plist_path().is_some_and(|p| p.exists())
    }

    #[cfg(target_os = "linux")]
    {
        linux_autostart_path().is_some_and(|p| p.exists())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
mod win_reg {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const HKEY_CURRENT_USER: isize = -2_147_483_647;
    const KEY_QUERY_VALUE: u32 = 0x0001;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const core::ffi::c_void,
            phk_result: *mut isize,
            lpdw_disposition: *mut u32,
        ) -> i32;

        fn RegOpenKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;

        fn RegSetValueExW(
            hkey: isize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;

        fn RegDeleteValueW(hkey: isize, lp_value_name: *const u16) -> i32;

        fn RegQueryValueExW(
            hkey: isize,
            lp_value_name: *const u16,
            lp_reserved: *const u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;

        fn RegCloseKey(hkey: isize) -> i32;
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn set_run_value(sub_key: &str, value_name: &str, data: &str) -> Result<(), String> {
        let sub_key_w = to_wide_nul(sub_key);
        let value_name_w = to_wide_nul(value_name);
        let data_w = to_wide_nul(data);
        let mut hkey: isize = 0;

        // Safety: all wide string buffers are NUL-terminated and live across the Win32 call;
        // `hkey` is closed before returning when `RegCreateKeyExW` succeeds.
        unsafe {
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sub_key_w.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to open Windows startup registry key (error {status})"
                ));
            }

            let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
            let write_status = RegSetValueExW(
                hkey,
                value_name_w.as_ptr(),
                0,
                REG_SZ,
                data_w.as_ptr() as *const u8,
                byte_len,
            );
            RegCloseKey(hkey);

            if write_status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to write Windows startup registry value (error {write_status})"
                ));
            }
        }
        Ok(())
    }

    pub fn delete_run_value(sub_key: &str, value_name: &str) -> Result<(), String> {
        let sub_key_w = to_wide_nul(sub_key);
        let value_name_w = to_wide_nul(value_name);
        let mut hkey: isize = 0;

        // Safety: all wide string buffers are NUL-terminated; `hkey` is closed once when opened.
        unsafe {
            let open_status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_key_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            );
            if open_status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if open_status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to open Windows startup registry key (error {open_status})"
                ));
            }

            let del_status = RegDeleteValueW(hkey, value_name_w.as_ptr());
            RegCloseKey(hkey);

            if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!(
                    "Failed to delete Windows startup registry value (error {del_status})"
                ))
            }
        }
    }

    pub fn has_run_value(sub_key: &str, value_name: &str) -> bool {
        let sub_key_w = to_wide_nul(sub_key);
        let value_name_w = to_wide_nul(value_name);
        let mut hkey: isize = 0;
        let mut value_type: u32 = 0;
        let mut byte_len: u32 = 0;

        // Safety: querying with a null `lp_data` buffer only returns required byte size.
        unsafe {
            let open_status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_key_w.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            );
            if open_status != ERROR_SUCCESS {
                return false;
            }

            let query_status = RegQueryValueExW(
                hkey,
                value_name_w.as_ptr(),
                std::ptr::null(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut byte_len,
            );
            RegCloseKey(hkey);

            query_status == ERROR_SUCCESS && byte_len > 2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_run_command_quotes_path_with_spaces_and_flag() {
        let path = Path::new(r"C:\Program Files\Arham Download Manager\adm-gui.exe");
        assert_eq!(
            format_windows_run_command(path),
            r#""C:\Program Files\Arham Download Manager\adm-gui.exe" --autostart"#
        );
    }

    #[test]
    fn macos_plist_renders_valid_xml_with_escaping() {
        let path = Path::new("/Applications/Arham & Co <1>.app/Contents/MacOS/adm-gui");
        let plist = render_macos_launch_agent_plist(path);
        assert!(plist.contains("<string>com.arham.download-manager</string>"));
        assert!(plist.contains("Arham &amp; Co &lt;1&gt;.app/Contents/MacOS/adm-gui"));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(plist.contains("<key>KeepAlive</key>\n  <false/>"));
    }

    #[test]
    fn linux_desktop_entry_escapes_special_exec_characters() {
        let path = Path::new("/opt/arham $100% \"app\"\\adm-gui");
        let entry = render_linux_desktop_entry(path);
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains(r#"Exec="/opt/arham \$100%% \"app\"\\adm-gui" --autostart"#));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
        assert!(entry.contains("StartupWMClass=adm-gui"));
    }

    #[test]
    fn path_resolvers_respect_xdg_and_home_fallbacks() {
        let home = Path::new("/home/alice");
        let xdg = Path::new("/custom/config");

        assert_eq!(
            macos_plist_path_from(Some(home)),
            Some(home.join("Library/LaunchAgents/com.arham.download-manager.plist"))
        );
        assert_eq!(macos_plist_path_from(None), None);
        assert_eq!(macos_plist_path_from(Some(Path::new(""))), None);

        assert_eq!(
            linux_autostart_path_from(Some(xdg), Some(home)),
            Some(xdg.join("autostart/arham-download-manager.desktop"))
        );
        assert_eq!(
            linux_autostart_path_from(Some(Path::new("")), Some(home)),
            Some(home.join(".config/autostart/arham-download-manager.desktop"))
        );
        assert_eq!(
            linux_autostart_path_from(None, Some(home)),
            Some(home.join(".config/autostart/arham-download-manager.desktop"))
        );
        assert_eq!(linux_autostart_path_from(None, None), None);
    }

    #[test]
    fn is_autostart_enabled_does_not_panic() {
        let _ = is_autostart_enabled();
    }

    #[test]
    fn validate_autostart_exe_rejects_relative_and_control_chars() {
        assert!(validate_autostart_exe(Path::new("")).is_err());
        assert!(validate_autostart_exe(Path::new("   ")).is_err());
        assert!(validate_autostart_exe(Path::new("adm-gui")).is_err());
        #[cfg(windows)]
        {
            assert!(validate_autostart_exe(Path::new(r"C:\Arham\adm-gui.exe")).is_ok());
            assert!(validate_autostart_exe(Path::new("C:\\Arham\\adm\ngui.exe")).is_err());
            assert!(validate_autostart_exe(Path::new("C:\\Arham\\adm\rgui.exe")).is_err());
            assert!(validate_autostart_exe(Path::new("C:\\Arham\\adm\0gui.exe")).is_err());
        }
        #[cfg(unix)]
        {
            assert!(validate_autostart_exe(Path::new("/usr/bin/adm-gui")).is_ok());
            assert!(validate_autostart_exe(Path::new("/usr/bin/adm\ngui")).is_err());
            assert!(validate_autostart_exe(Path::new("/usr/bin/adm\rgui")).is_err());
            assert!(validate_autostart_exe(Path::new("/usr/bin/adm\0gui")).is_err());
        }
    }
}
