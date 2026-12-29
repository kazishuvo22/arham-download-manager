use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write as StdWrite};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader as AsyncBufReader};
use tokio::net::{TcpListener, TcpStream as AsyncTcpStream};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::config::DownloadConfig;
use crate::error::{AdmError, Result};
use crate::probe::{clean_filename, extract_filename};
use crate::queue::{CompletedDuplicatePrompt, DownloadManager, DuplicateMatch};

const IPC_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_IPC_LINE_BYTES: usize = 256 * 1024;

/// Connection descriptor persisted so `adm-native-host` can authenticate to `adm-gui`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcEndpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

/// Authenticated envelope transmitted over loopback TCP (newline-delimited JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcEnvelope {
    pub token: String,
    pub request: IpcRequest,
}

/// Commands accepted by the local IPC server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    Status,
    FocusMain,
    Enqueue {
        url: String,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default)]
        cookies: Option<String>,
        #[serde(default)]
        headers: Vec<(String, String)>,
        #[serde(default)]
        connections: Option<usize>,
        #[serde(default)]
        output_dir: Option<String>,
    },
    EnqueueBatch {
        urls: Vec<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default)]
        cookies: Option<String>,
        #[serde(default)]
        output_dir: Option<String>,
    },
}

/// Responses returned by the local IPC server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong {
        version: String,
        active_downloads: usize,
    },
    Enqueued {
        download_id: String,
        filename: String,
    },
    BatchEnqueued {
        download_ids: Vec<String>,
    },
    Status {
        active_downloads: usize,
        total_downloads: usize,
        aggregate_speed_bps: f64,
    },
    Focused,
    Error {
        message: String,
    },
}

/// Returns the default OS app-data path for `ipc_endpoint.json`.
pub fn default_ipc_endpoint_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(app_data)
            .join("ArhamDownloadManager")
            .join("ipc_endpoint.json");
    }

    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("ArhamDownloadManager")
            .join("ipc_endpoint.json");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(xdg)
                .join("arham-download-manager")
                .join("ipc_endpoint.json");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("arham-download-manager")
                .join("ipc_endpoint.json");
        }
    }

    PathBuf::from(".adm_ipc_endpoint.json")
}

/// Incoming download handed off from an external client for user confirmation.
#[derive(Debug, Clone)]
pub struct IncomingDownload {
    pub url: String,
    pub filename: String,
    pub output_dir: PathBuf,
    pub config: DownloadConfig,
}

/// Authenticated loopback TCP server owned by `adm-gui`.
pub struct IpcServer {
    port: u16,
    pid: u32,
    endpoint_path: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl IpcServer {
    /// Binds to `127.0.0.1:0`, writes `endpoint_path`, and accepts authenticated requests.
    pub fn start(
        manager: DownloadManager,
        default_dir: PathBuf,
        endpoint_path: PathBuf,
        rt: &Handle,
        notify_tx: Option<mpsc::UnboundedSender<String>>,
    ) -> Result<Self> {
        Self::start_with_incoming(
            manager,
            default_dir,
            endpoint_path,
            rt,
            notify_tx,
            None,
            None,
            None,
        )
    }

    /// Starts the IPC server with an optional confirmation channel for incoming single links
    /// and a wake callback invoked whenever a link arrives.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_incoming(
        manager: DownloadManager,
        default_dir: PathBuf,
        endpoint_path: PathBuf,
        rt: &Handle,
        notify_tx: Option<mpsc::UnboundedSender<String>>,
        incoming_tx: Option<mpsc::UnboundedSender<IncomingDownload>>,
        prompt_enabled: Option<Arc<AtomicBool>>,
        on_wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self> {
        Self::start_with_focus(
            manager,
            default_dir,
            endpoint_path,
            rt,
            notify_tx,
            incoming_tx,
            prompt_enabled,
            None,
            on_wake,
        )
    }

    /// Starts the IPC server with confirmation, focus, and wake channels.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_focus(
        manager: DownloadManager,
        default_dir: PathBuf,
        endpoint_path: PathBuf,
        rt: &Handle,
        notify_tx: Option<mpsc::UnboundedSender<String>>,
        incoming_tx: Option<mpsc::UnboundedSender<IncomingDownload>>,
        prompt_enabled: Option<Arc<AtomicBool>>,
        focus_tx: Option<mpsc::UnboundedSender<()>>,
        on_wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self> {
        let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        let _guard = rt.enter();
        let listener = TcpListener::from_std(std_listener)?;
        drop(_guard);
        let pid = std::process::id();
        let token = generate_token(port, pid);

        let endpoint = IpcEndpoint {
            port,
            token: token.clone(),
            pid,
        };
        write_endpoint_atomic(&endpoint_path, &endpoint)?;

        let expected_token = Arc::new(token);
        let task = rt.spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let mgr = manager.clone();
                let dir = default_dir.clone();
                let tok = Arc::clone(&expected_token);
                let notify = notify_tx.clone();
                let incoming = incoming_tx.clone();
                let prompt_flag = prompt_enabled.clone();
                let focus = focus_tx.clone();
                let wake = on_wake.clone();
                tokio::spawn(async move {
                    let _ = handle_client(
                        stream,
                        mgr,
                        dir,
                        &tok,
                        notify,
                        incoming,
                        prompt_flag,
                        focus,
                        wake,
                    )
                    .await;
                });
            }
        });

        Ok(Self {
            port,
            pid,
            endpoint_path,
            task,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn endpoint_path(&self) -> &Path {
        &self.endpoint_path
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.task.abort();
        // Only remove the endpoint file if it still points to this server instance.
        if let Ok(raw) = std::fs::read_to_string(&self.endpoint_path) {
            if let Ok(ep) = serde_json::from_str::<IpcEndpoint>(&raw) {
                if ep.pid == self.pid && ep.port == self.port {
                    let _ = std::fs::remove_file(&self.endpoint_path);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_client(
    stream: AsyncTcpStream,
    manager: DownloadManager,
    default_dir: PathBuf,
    expected_token: &str,
    notify_tx: Option<mpsc::UnboundedSender<String>>,
    incoming_tx: Option<mpsc::UnboundedSender<IncomingDownload>>,
    prompt_enabled: Option<Arc<AtomicBool>>,
    focus_tx: Option<mpsc::UnboundedSender<()>>,
    on_wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> std::io::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = AsyncBufReader::new(read_half);

    let Some(line) = read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES).await? else {
        return Ok(());
    };

    let response = match serde_json::from_str::<IpcEnvelope>(&line) {
        Ok(env) => {
            if !constant_time_eq(env.token.as_bytes(), expected_token.as_bytes()) {
                IpcResponse::Error {
                    message: "unauthorized".into(),
                }
            } else {
                dispatch_request(
                    env.request,
                    &manager,
                    &default_dir,
                    notify_tx.as_ref(),
                    incoming_tx.as_ref(),
                    prompt_enabled.as_deref(),
                    focus_tx.as_ref(),
                    on_wake.as_deref(),
                )
            }
        }
        Err(e) => IpcResponse::Error {
            message: format!("invalid request JSON: {e}"),
        },
    };

    let mut payload = serde_json::to_vec(&response)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    payload.push(b'\n');
    write_half.write_all(&payload).await?;
    write_half.flush().await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn dispatch_request(
    req: IpcRequest,
    manager: &DownloadManager,
    default_dir: &Path,
    notify_tx: Option<&mpsc::UnboundedSender<String>>,
    incoming_tx: Option<&mpsc::UnboundedSender<IncomingDownload>>,
    prompt_enabled: Option<&AtomicBool>,
    focus_tx: Option<&mpsc::UnboundedSender<()>>,
    on_wake: Option<&(dyn Fn() + Send + Sync)>,
) -> IpcResponse {
    match req {
        IpcRequest::Ping => IpcResponse::Pong {
            version: crate::VERSION.to_string(),
            active_downloads: manager.active_count(),
        },
        IpcRequest::Status => IpcResponse::Status {
            active_downloads: manager.active_count(),
            total_downloads: manager.list_items().len(),
            aggregate_speed_bps: manager.aggregate_speed_bps(),
        },
        IpcRequest::FocusMain => {
            if let Some(tx) = focus_tx {
                let _ = tx.send(());
            }
            if let Some(wake) = on_wake {
                wake();
            }
            IpcResponse::Focused
        }
        IpcRequest::Enqueue {
            url,
            filename,
            referrer,
            user_agent,
            cookies,
            headers,
            connections,
            output_dir,
        } => {
            let url = url.trim().to_string();
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return IpcResponse::Error {
                    message: format!("URL must start with http:// or https://: {url}"),
                };
            }

            let mut merged_headers = headers;
            if let Some(ref r) = referrer {
                if !r.trim().is_empty() {
                    merged_headers.push(("Referer".into(), r.trim().into()));
                }
            }
            if let Some(ref c) = cookies {
                if !c.trim().is_empty() {
                    merged_headers.push(("Cookie".into(), c.trim().into()));
                }
            }

            let mut cfg = DownloadConfig {
                max_connections: connections.unwrap_or_else(|| manager.default_connections()),
                headers: merged_headers,
                ..Default::default()
            };
            if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
                cfg.user_agent = ua;
            }
            if let Err(e) = cfg.validate() {
                return IpcResponse::Error {
                    message: e.to_string(),
                };
            }

            let dest_dir = output_dir
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| default_dir.to_path_buf());
            let resolved_name = filename
                .as_deref()
                .map(clean_filename)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| extract_filename(None, &url));

            let should_prompt = incoming_tx.is_some()
                && prompt_enabled.is_none_or(|flag| flag.load(Ordering::Relaxed));
            if should_prompt {
                if let Some(tx) = incoming_tx {
                    let _ = tx.send(IncomingDownload {
                        url,
                        filename: resolved_name.clone(),
                        output_dir: dest_dir,
                        config: cfg,
                    });
                    if let Some(wake) = on_wake {
                        wake();
                    }
                    return IpcResponse::Enqueued {
                        download_id: "pending-confirm".into(),
                        filename: resolved_name,
                    };
                }
            }

            if let Some(dup) = manager.find_duplicate(&url, &dest_dir, Some(&resolved_name)) {
                match dup {
                    DuplicateMatch::AlreadyActive {
                        existing_id,
                        filename,
                    } => {
                        if let Some(tx) = notify_tx {
                            let _ = tx.send(existing_id.clone());
                        }
                        if let Some(wake) = on_wake {
                            wake();
                        }
                        return IpcResponse::Enqueued {
                            download_id: existing_id,
                            filename,
                        };
                    }
                    DuplicateMatch::Resumable {
                        existing_id,
                        filename,
                        existing_url,
                        ..
                    } => {
                        let candidate = (url != existing_url).then_some((url, cfg));
                        let _ = manager.try_resume_existing(&existing_id, candidate);
                        if let Some(tx) = notify_tx {
                            let _ = tx.send(existing_id.clone());
                        }
                        if let Some(wake) = on_wake {
                            wake();
                        }
                        return IpcResponse::Enqueued {
                            download_id: existing_id,
                            filename,
                        };
                    }
                    DuplicateMatch::AlreadyCompleted {
                        existing_id,
                        filename,
                        file_path,
                        file_size,
                    } => {
                        manager.push_completed_duplicate_prompt(CompletedDuplicatePrompt {
                            existing_id,
                            filename: filename.clone(),
                            file_path,
                            file_size,
                            new_url: url,
                            output_dir: dest_dir,
                            new_config: cfg,
                        });
                        if let Some(wake) = on_wake {
                            wake();
                        }
                        return IpcResponse::Enqueued {
                            download_id: "duplicate-confirm".into(),
                            filename,
                        };
                    }
                }
            }

            match manager.enqueue_with_filename(
                url,
                dest_dir,
                Some(resolved_name.clone()),
                Some(cfg),
            ) {
                Ok(id) => {
                    if let Some(tx) = notify_tx {
                        let _ = tx.send(id.clone());
                    }
                    if let Some(wake) = on_wake {
                        wake();
                    }
                    IpcResponse::Enqueued {
                        download_id: id,
                        filename: resolved_name,
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            }
        }
        IpcRequest::EnqueueBatch {
            urls,
            referrer,
            user_agent,
            cookies,
            output_dir,
        } => {
            let mut headers = Vec::new();
            if let Some(ref r) = referrer {
                if !r.trim().is_empty() {
                    headers.push(("Referer".into(), r.trim().into()));
                }
            }
            if let Some(ref c) = cookies {
                if !c.trim().is_empty() {
                    headers.push(("Cookie".into(), c.trim().into()));
                }
            }
            let mut cfg = DownloadConfig {
                max_connections: manager.default_connections(),
                headers,
                ..Default::default()
            };
            if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
                cfg.user_agent = ua;
            }

            let dest_dir = output_dir
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| default_dir.to_path_buf());

            let results = manager.enqueue_batch(urls, dest_dir, Some(cfg));
            let mut ids = Vec::new();
            for res in results.into_iter().flatten() {
                if let Some(tx) = notify_tx {
                    let _ = tx.send(res.clone());
                }
                ids.push(res);
            }
            if !ids.is_empty() {
                if let Some(wake) = on_wake {
                    wake();
                }
            }
            IpcResponse::BatchEnqueued { download_ids: ids }
        }
    }
}

/// Client helpers for communicating with a running `IpcServer`.
pub struct IpcClient;

impl IpcClient {
    /// Async request helper using Tokio networking.
    pub async fn send(endpoint_path: &Path, request: IpcRequest) -> Result<IpcResponse> {
        let ep = read_endpoint(endpoint_path)?;
        let addr = SocketAddr::from(([127, 0, 0, 1], ep.port));
        let stream = tokio::time::timeout(IPC_TIMEOUT, AsyncTcpStream::connect(addr))
            .await
            .map_err(|_| AdmError::InvalidConfig("IPC connect timeout".into()))??;

        let (read_half, mut write_half) = stream.into_split();
        let envelope = IpcEnvelope {
            token: ep.token,
            request,
        };
        let mut buf = serde_json::to_vec(&envelope)
            .map_err(|e| AdmError::InvalidConfig(format!("IPC serialize error: {e}")))?;
        buf.push(b'\n');
        write_half.write_all(&buf).await?;
        write_half.flush().await?;

        let mut reader = AsyncBufReader::new(read_half);
        let line = read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES)
            .await
            .map_err(|e| AdmError::InvalidConfig(format!("IPC read error: {e}")))?
            .ok_or_else(|| AdmError::InvalidConfig("IPC server closed connection".into()))?;

        serde_json::from_str::<IpcResponse>(&line)
            .map_err(|e| AdmError::InvalidConfig(format!("IPC invalid response: {e}")))
    }

    /// Pure-std blocking request helper (lets `adm-native-host` avoid linking Tokio).
    pub fn send_sync(endpoint_path: &Path, request: IpcRequest) -> Result<IpcResponse> {
        let ep = read_endpoint(endpoint_path)?;
        let addr = SocketAddr::from(([127, 0, 0, 1], ep.port));
        let mut stream = TcpStream::connect_timeout(&addr, IPC_TIMEOUT)?;
        let _ = stream.set_read_timeout(Some(IPC_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IPC_TIMEOUT));

        let envelope = IpcEnvelope {
            token: ep.token,
            request,
        };
        let mut buf = serde_json::to_vec(&envelope)
            .map_err(|e| AdmError::InvalidConfig(format!("IPC serialize error: {e}")))?;
        buf.push(b'\n');
        stream.write_all(&buf)?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let line = read_bounded_line_sync(&mut reader, MAX_IPC_LINE_BYTES)?;

        serde_json::from_str::<IpcResponse>(&line)
            .map_err(|e| AdmError::InvalidConfig(format!("IPC invalid response: {e}")))
    }
}

async fn read_bounded_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut AsyncBufReader<R>,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    let mut line = String::new();
    let n = tokio::time::timeout(
        IPC_TIMEOUT,
        reader.take((max_bytes + 1) as u64).read_line(&mut line),
    )
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "IPC read timeout"))??;
    if n == 0 {
        return Ok(None);
    }
    if line.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "IPC frame exceeds maximum allowed size",
        ));
    }
    Ok(Some(line))
}

fn read_bounded_line_sync(
    reader: &mut BufReader<TcpStream>,
    max_bytes: usize,
) -> std::io::Result<String> {
    let mut line = String::new();
    reader.take((max_bytes + 1) as u64).read_line(&mut line)?;
    if line.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "IPC frame exceeds maximum allowed size",
        ));
    }
    Ok(line)
}

pub fn read_endpoint(path: &Path) -> Result<IpcEndpoint> {
    let raw = std::fs::read_to_string(path)?;
    serde_json::from_str::<IpcEndpoint>(&raw)
        .map_err(|e| AdmError::InvalidConfig(format!("invalid IPC endpoint file: {e}")))
}

fn write_endpoint_atomic(path: &Path, endpoint: &IpcEndpoint) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(endpoint)
        .map_err(|e| AdmError::InvalidConfig(format!("failed to serialize endpoint: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&data)?;
        file.flush()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, data)?;
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn generate_token(port: u16, pid: u32) -> String {
    let mut hasher = Sha256::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    hasher.update(port.to_le_bytes());
    for i in 0u64..4 {
        let state = RandomState::new();
        let mut h = state.build_hasher();
        h.write_u64(i);
        hasher.update(h.finish().to_le_bytes());
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_compare_works() {
        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn token_is_64_hex_chars() {
        let t1 = generate_token(8080, 123);
        let t2 = generate_token(8080, 123);
        assert_eq!(t1.len(), 64);
        assert!(t1.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(t1, t2);
    }
}
