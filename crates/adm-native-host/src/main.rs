mod install;
mod protocol;

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use adm_core::{default_ipc_endpoint_path, IpcClient, IpcRequest, IpcResponse};
use serde::Deserialize;
use serde_json::json;

use crate::install::{
    build_chromium_manifest_json, install_native_host, setup_browsers, uninstall_native_host,
    DEFAULT_FIREFOX_EXT_ID,
};
use crate::protocol::{read_message, write_message};
use adm_core::browser::HOST_NAME;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BrowserMessage {
    Ping,
    Status,
    Download {
        url: String,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default, alias = "userAgent")]
        user_agent: Option<String>,
        #[serde(default)]
        cookies: Option<String>,
        #[serde(default)]
        connections: Option<usize>,
        #[serde(default, alias = "outputDir")]
        output_dir: Option<String>,
    },
    BatchDownload {
        urls: Vec<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default, alias = "userAgent")]
        user_agent: Option<String>,
        #[serde(default)]
        cookies: Option<String>,
        #[serde(default, alias = "outputDir")]
        output_dir: Option<String>,
    },
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(first) = args.first() {
        match first.as_str() {
            "--version" | "-V" => {
                println!("adm-native-host {}", adm_core::VERSION);
                return;
            }
            "--print-manifest" => {
                let exe = std::env::current_exe().unwrap_or_else(|_| "adm-native-host".into());
                let ids: Vec<String> = find_flag_value(&args, "--extension-id")
                    .map(|s| vec![s.to_string()])
                    .unwrap_or_default();
                println!("{}", build_chromium_manifest_json(&exe, &ids));
                return;
            }
            "--setup-browsers" => {
                let exe = match std::env::current_exe() {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("Failed to locate executable: {e}");
                        std::process::exit(1);
                    }
                };
                let ext_dir = find_flag_value(&args, "--extension-dir").map(Path::new);
                let ext_id = find_flag_value(&args, "--extension-id");
                match setup_browsers(&exe, ext_dir, ext_id) {
                    Ok(actions) => {
                        println!("Configured browser integration for '{HOST_NAME}':");
                        for act in actions {
                            println!("  - {act}");
                        }
                    }
                    Err(e) => {
                        eprintln!("Browser setup failed: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--install" => {
                let exe = match std::env::current_exe() {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("Failed to locate executable: {e}");
                        std::process::exit(1);
                    }
                };
                let ext_id = find_flag_value(&args, "--extension-id");
                match install_native_host(&exe, ext_id, DEFAULT_FIREFOX_EXT_ID) {
                    Ok(targets) => {
                        println!("Installed native host '{HOST_NAME}':");
                        for t in targets {
                            println!("  - {t}");
                        }
                    }
                    Err(e) => {
                        eprintln!("Install failed: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--uninstall" => {
                if let Err(e) = uninstall_native_host() {
                    eprintln!("Uninstall failed: {e}");
                    std::process::exit(1);
                }
                println!("Uninstalled native host '{HOST_NAME}'.");
                return;
            }
            _ => {
                // Browsers pass the extension origin URL as argv[1]; fall through to stdio loop.
            }
        }
    }

    run_stdio_loop();
}

fn find_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn run_stdio_loop() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let endpoint_path = default_ipc_endpoint_path();

    while let Ok(Some(raw_val)) = read_message(&mut reader) {
        let reply = match serde_json::from_value::<BrowserMessage>(raw_val) {
            Ok(msg) => handle_browser_message(&endpoint_path, msg),
            Err(e) => json!({ "ok": false, "error": format!("invalid message: {e}") }),
        };
        if write_message(&mut writer, &reply).is_err() {
            break;
        }
    }
}

fn handle_browser_message(endpoint_path: &Path, msg: BrowserMessage) -> serde_json::Value {
    let (ipc_req, auto_launch) = match msg {
        BrowserMessage::Ping => (IpcRequest::Ping, false),
        BrowserMessage::Status => (IpcRequest::Status, false),
        BrowserMessage::Download {
            url,
            filename,
            referrer,
            user_agent,
            cookies,
            connections,
            output_dir,
        } => (
            IpcRequest::Enqueue {
                url,
                filename,
                referrer,
                user_agent,
                cookies,
                headers: Vec::new(),
                connections,
                output_dir,
            },
            true,
        ),
        BrowserMessage::BatchDownload {
            urls,
            referrer,
            user_agent,
            cookies,
            output_dir,
        } => (
            IpcRequest::EnqueueBatch {
                urls,
                referrer,
                user_agent,
                cookies,
                output_dir,
            },
            true,
        ),
    };

    let mut res = IpcClient::send_sync(endpoint_path, ipc_req.clone());
    if res.is_err() && auto_launch && try_launch_gui(endpoint_path) {
        res = IpcClient::send_sync(endpoint_path, ipc_req);
    }

    match res {
        Ok(IpcResponse::Pong {
            version,
            active_downloads,
        }) => json!({
            "ok": true,
            "type": "pong",
            "version": version,
            "activeDownloads": active_downloads,
        }),
        Ok(IpcResponse::Status {
            active_downloads,
            total_downloads,
            aggregate_speed_bps,
        }) => json!({
            "ok": true,
            "type": "status",
            "activeDownloads": active_downloads,
            "totalDownloads": total_downloads,
            "aggregateSpeedBps": aggregate_speed_bps,
        }),
        Ok(IpcResponse::Enqueued {
            download_id,
            filename,
        }) => json!({
            "ok": true,
            "type": "enqueued",
            "downloadId": download_id,
            "filename": filename,
        }),
        Ok(IpcResponse::BatchEnqueued { download_ids }) => json!({
            "ok": true,
            "type": "batch_enqueued",
            "downloadIds": download_ids,
        }),
        Ok(IpcResponse::Focused) => json!({
            "ok": true,
            "type": "focused",
        }),
        Ok(IpcResponse::Error { message }) => json!({
            "ok": false,
            "error": message,
        }),
        Err(err) => json!({
            "ok": false,
            "error": format!("Arham Download Manager is not running: {err}"),
        }),
    }
}

fn try_launch_gui(endpoint_path: &Path) -> bool {
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    let gui_name = if cfg!(windows) {
        "adm-gui.exe"
    } else {
        "adm-gui"
    };
    let candidate = current.with_file_name(gui_name);
    if !candidate.exists() {
        return false;
    }
    if std::process::Command::new(candidate)
        .arg("--minimized")
        .spawn()
        .is_err()
    {
        return false;
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if endpoint_path.exists() {
            std::thread::sleep(Duration::from_millis(80));
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}
