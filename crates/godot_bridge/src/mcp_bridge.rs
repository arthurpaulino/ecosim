//! Opt-in local IPC Agent Bridge (`StudioMcpBridge`) for EcoSim Desktop Studio.
//!
//! Disabled by default. When explicitly enabled by the user (Settings -> Controls & Agent
//! or `--mcp-bridge`), binds a localhost-only IPC socket (Unix domain socket with `0600`
//! permissions on Unix; `127.0.0.1:0` loopback TCP on Windows), generates a random 256-bit
//! bearer token written to `mcp-session.json` (`0600`), and bridges authenticated requests
//! non-blockingly into Godot's `_process` loop.
use godot::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_IPC_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ACTIVE_CONNECTIONS: usize = 8;
const REPLY_TIMEOUT: Duration = Duration::from_secs(25);

struct ActiveConnGuard(Arc<AtomicUsize>);
impl Drop for ActiveConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct IncomingReq {
    req_id: u64,
    method: String,
    params_json: String,
    reply_tx: SyncSender<BridgeReply>,
}

struct BridgeReply {
    result_json: String,
    error: String,
}

struct RunningBridge {
    shutdown: Arc<AtomicBool>,
    session_file: PathBuf,
    socket_path: Option<PathBuf>,
    transport: String,
    address: String,
    rx: Option<Receiver<IncomingReq>>,
    pending: BTreeMap<u64, SyncSender<BridgeReply>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RunningBridge {
    fn shutdown_and_cleanup(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // Drop queued and pending reply senders before joining the accept thread so any
        // active client connection wakes immediately rather than stalling for REPLY_TIMEOUT.
        self.rx = None;
        self.pending.clear();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        let _ = std::fs::remove_file(&self.session_file);
        if let Some(sock) = &self.socket_path {
            let _ = std::fs::remove_file(sock);
        }
    }
}

impl Drop for RunningBridge {
    fn drop(&mut self) {
        self.shutdown_and_cleanup();
    }
}

#[derive(GodotClass)]
#[class(base = RefCounted)]
pub struct StudioMcpBridge {
    base: Base<RefCounted>,
    running: Option<RunningBridge>,
}

#[godot_api]
impl IRefCounted for StudioMcpBridge {
    fn init(base: Base<RefCounted>) -> Self {
        Self {
            base,
            running: None,
        }
    }
}

#[godot_api]
impl StudioMcpBridge {
    /// Start the local IPC Agent Bridge inside `session_dir` (e.g. `ProjectSettings.globalize_path("user://")`).
    #[func]
    fn start(&mut self, session_dir: GString) -> VarDictionary {
        if self.running.is_some() {
            return self.session_info();
        }
        let dir_str = session_dir.to_string();
        let dir = PathBuf::from(dir_str.trim());
        if dir.as_os_str().is_empty() {
            return vdict! { "running" => false, "error" => "session directory must not be empty" };
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return vdict! {
                "running" => false,
                "error" => &GString::from(format!("failed to create session dir: {e}").as_str()),
            };
        }

        let token = generate_session_token();
        let session_file = dir.join("mcp-session.json");
        let shutdown = Arc::new(AtomicBool::new(false));
        let (req_tx, req_rx) = sync_channel::<IncomingReq>(16);

        let started = start_platform_listener(&dir, &session_file, token, shutdown.clone(), req_tx);
        match started {
            Ok((transport, address, socket_path, handle)) => {
                self.running = Some(RunningBridge {
                    shutdown,
                    session_file,
                    socket_path,
                    transport,
                    address,
                    rx: Some(req_rx),
                    pending: BTreeMap::new(),
                    thread: Some(handle),
                });
                self.session_info()
            }
            Err(err) => vdict! {
                "running" => false,
                "error" => &GString::from(err.as_str()),
            },
        }
    }

    #[func]
    fn stop(&mut self) {
        if let Some(mut bridge) = self.running.take() {
            bridge.shutdown_and_cleanup();
        }
    }

    #[func]
    fn is_running(&self) -> bool {
        self.running.is_some()
    }

    #[func]
    fn session_info(&self) -> VarDictionary {
        let Some(b) = &self.running else {
            return vdict! {
                "running" => false,
                "session_file" => "",
                "transport" => "",
                "address" => "",
                "error" => "",
            };
        };
        vdict! {
            "running" => true,
            "session_file" => &GString::from(b.session_file.to_string_lossy().as_ref()),
            "transport" => &GString::from(b.transport.as_str()),
            "address" => &GString::from(b.address.as_str()),
            "error" => "",
        }
    }

    /// Non-blocking poll from GDScript `_process`: returns empty `{}` when idle, or
    /// `{ "req_id": int, "method": String, "params_json": String }` when an authenticated request arrives.
    #[func]
    fn poll_request(&mut self) -> VarDictionary {
        let Some(b) = self.running.as_mut() else {
            return VarDictionary::new();
        };
        let Some(rx) = b.rx.as_ref() else {
            return VarDictionary::new();
        };
        match rx.try_recv() {
            Ok(req) => {
                b.pending.insert(req.req_id, req.reply_tx);
                vdict! {
                    "req_id" => req.req_id as i64,
                    "method" => &GString::from(req.method.as_str()),
                    "params_json" => &GString::from(req.params_json.as_str()),
                }
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => VarDictionary::new(),
        }
    }

    /// Deliver the JSON result (or error message) for a polled `req_id`.
    #[func]
    fn send_response(&mut self, req_id: i64, result_json: GString, error_msg: GString) -> bool {
        let Some(b) = self.running.as_mut() else {
            return false;
        };
        let Ok(id) = u64::try_from(req_id) else {
            return false;
        };
        let Some(tx) = b.pending.remove(&id) else {
            return false;
        };
        tx.send(BridgeReply {
            result_json: result_json.to_string(),
            error: error_msg.to_string(),
        })
        .is_ok()
    }
}

fn generate_session_token() -> String {
    let mut seed = Vec::with_capacity(64);
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 32];
            if f.read_exact(&mut buf).is_ok() {
                seed.extend_from_slice(&buf);
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    // Mix 8 independent RandomState instances (which query the OS CSPRNG on Unix and Windows)
    // plus wall-clock nanos and PID, then derive the 256-bit hex token via SHA-256.
    for i in 0u64..8 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        seed.extend_from_slice(&h.finish().to_le_bytes());
    }
    ecosim::checksum(&seed)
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

fn write_session_file(
    session_file: &PathBuf,
    transport: &str,
    address: &str,
    token: &str,
) -> Result<(), String> {
    let doc = json!({
        "protocol": "ecosim-studio-ipc-v1",
        "transport": transport,
        "address": address,
        "token": token,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = std::fs::remove_file(session_file);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(session_file)
            .map_err(|e| format!("failed to write mcp-session.json: {e}"))?;
        f.write_all(&bytes)
            .map_err(|e| format!("failed to write mcp-session.json: {e}"))?;
        let _ = std::fs::set_permissions(session_file, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        std::fs::write(session_file, &bytes)
            .map_err(|e| format!("failed to write mcp-session.json: {e}"))?;
    }
    Ok(())
}

type ListenerStart = Result<(String, String, Option<PathBuf>, std::thread::JoinHandle<()>), String>;

#[cfg(unix)]
fn start_platform_listener(
    dir: &std::path::Path,
    session_file: &PathBuf,
    token: String,
    shutdown: Arc<AtomicBool>,
    req_tx: SyncSender<IncomingReq>,
) -> ListenerStart {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let candidate = dir.join("mcp-bridge.sock");
    // Unix domain socket paths are limited to SUN_LEN (104 bytes on macOS, 108 on Linux).
    // If `user://` is too long (common on macOS `Application Support/Godot/app_userdata/EcoSim Studio`),
    // place the 0600 socket in XDG_RUNTIME_DIR or temp_dir while keeping `mcp-session.json` in `dir`.
    let sock_path = if candidate.as_os_str().len() < 96 {
        candidate
    } else {
        let short_name = format!(
            "ecosim-mcp-{}-{}.sock",
            std::process::id(),
            &token[..8.min(token.len())]
        );
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(|r| PathBuf::from(r).join(&short_name))
            .filter(|p| p.as_os_str().len() < 96)
            .unwrap_or_else(|| std::env::temp_dir().join(&short_name))
    };
    let _ = std::fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path)
        .map_err(|e| format!("failed to bind Unix socket {}: {e}", sock_path.display()))?;
    let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("failed to set nonblocking Unix socket: {e}"))?;

    let address = sock_path.to_string_lossy().into_owned();
    write_session_file(session_file, "unix", &address, &token)?;

    let handle = std::thread::spawn(move || {
        let active = Arc::new(AtomicUsize::new(0));
        let mut next_seq: u64 = 1;
        while !shutdown.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let prev = active.fetch_add(1, Ordering::SeqCst);
                    if prev >= MAX_ACTIVE_CONNECTIONS {
                        active.fetch_sub(1, Ordering::SeqCst);
                        let _ = write_reply(
                            &mut stream,
                            Value::Null,
                            None,
                            Some("EcoSim Studio Agent Bridge has too many concurrent connections"),
                        );
                        continue;
                    }
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let seq = next_seq;
                    next_seq += 1;
                    let token_c = token.clone();
                    let tx_c = req_tx.clone();
                    let guard = ActiveConnGuard(active.clone());
                    std::thread::spawn(move || {
                        let _guard = guard;
                        handle_connection(&mut stream, seq, &token_c, &tx_c);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    Ok(("unix".to_string(), address, Some(sock_path), handle))
}

#[cfg(not(unix))]
fn start_platform_listener(
    _dir: &std::path::Path,
    session_file: &PathBuf,
    token: String,
    shutdown: Arc<AtomicBool>,
    req_tx: SyncSender<IncomingReq>,
) -> ListenerStart {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("failed to bind localhost TCP MCP bridge: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to query TCP address: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("failed to set nonblocking TCP listener: {e}"))?;

    let address = addr.to_string();
    write_session_file(session_file, "tcp", &address, &token)?;

    let handle = std::thread::spawn(move || {
        let active = Arc::new(AtomicUsize::new(0));
        let mut next_seq: u64 = 1;
        while !shutdown.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let prev = active.fetch_add(1, Ordering::SeqCst);
                    if prev >= MAX_ACTIVE_CONNECTIONS {
                        active.fetch_sub(1, Ordering::SeqCst);
                        let _ = write_reply(
                            &mut stream,
                            Value::Null,
                            None,
                            Some("EcoSim Studio Agent Bridge has too many concurrent connections"),
                        );
                        continue;
                    }
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let seq = next_seq;
                    next_seq += 1;
                    let token_c = token.clone();
                    let tx_c = req_tx.clone();
                    let guard = ActiveConnGuard(active.clone());
                    std::thread::spawn(move || {
                        let _guard = guard;
                        handle_connection(&mut stream, seq, &token_c, &tx_c);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    Ok(("tcp".to_string(), address, None, handle))
}

fn handle_connection<S: std::io::Read + std::io::Write>(
    stream: &mut S,
    seq_id: u64,
    expected_token: &str,
    req_tx: &SyncSender<IncomingReq>,
) {
    let mut line_buf = Vec::new();
    {
        let mut limited =
            std::io::Read::take(std::io::Read::by_ref(stream), MAX_IPC_LINE_BYTES as u64 + 1);
        let mut reader = BufReader::new(&mut limited);
        if reader.read_until(b'\n', &mut line_buf).is_err() || line_buf.is_empty() {
            return;
        }
    }
    if line_buf.len() > MAX_IPC_LINE_BYTES {
        let _ = write_reply(
            stream,
            Value::Null,
            None,
            Some("request exceeds 8 MiB limit"),
        );
        return;
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&line_buf) else {
        let _ = write_reply(stream, Value::Null, None, Some("invalid JSON IPC request"));
        return;
    };
    let client_id = msg.get("id").cloned().unwrap_or(Value::Null);
    let supplied_token = msg.get("token").and_then(Value::as_str).unwrap_or("");
    if !constant_time_eq(supplied_token.as_bytes(), expected_token.as_bytes()) {
        let _ = write_reply(
            stream,
            client_id,
            None,
            Some("unauthorized: invalid MCP bridge bearer token"),
        );
        return;
    }
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        let _ = write_reply(stream, client_id, None, Some("missing `method`"));
        return;
    };
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let params_json = serde_json::to_string(&params).unwrap_or_else(|_| "{}".to_string());

    let (reply_tx, reply_rx) = sync_channel::<BridgeReply>(1);
    let incoming = IncomingReq {
        req_id: seq_id,
        method: method.to_string(),
        params_json,
        reply_tx,
    };
    if req_tx.try_send(incoming).is_err() {
        let _ = write_reply(
            stream,
            client_id,
            None,
            Some("EcoSim Studio Agent Bridge queue is busy"),
        );
        return;
    }
    match reply_rx.recv_timeout(REPLY_TIMEOUT) {
        Ok(reply) => {
            if !reply.error.is_empty() {
                let _ = write_reply(stream, client_id, None, Some(&reply.error));
            } else {
                let parsed: Value = serde_json::from_str(&reply.result_json)
                    .unwrap_or_else(|_| json!({ "raw": reply.result_json }));
                let _ = write_reply(stream, client_id, Some(parsed), None);
            }
        }
        Err(_) => {
            let _ = write_reply(
                stream,
                client_id,
                None,
                Some("EcoSim Studio timed out while handling MCP request"),
            );
        }
    }
}

fn write_reply<S: Write>(
    stream: &mut S,
    id: Value,
    result: Option<Value>,
    error: Option<&str>,
) -> std::io::Result<()> {
    let payload = match error {
        Some(e) => json!({ "id": id, "error": e }),
        None => json!({ "id": id, "result": result.unwrap_or(Value::Null) }),
    };
    let mut text = serde_json::to_string(&payload).unwrap_or_default();
    text.push('\n');
    stream.write_all(text.as_bytes())?;
    stream.flush()
}
