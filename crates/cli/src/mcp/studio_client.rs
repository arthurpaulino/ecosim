//! Pure-`std` local IPC client for connecting `nature mcp` to an opt-in live EcoSim Desktop Studio.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioSessionInfo {
    pub protocol: String,
    pub transport: String,
    pub address: String,
    pub token: String,
    pub pid: u32,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct StudioClient {
    pub session_path: PathBuf,
    pub info: StudioSessionInfo,
    pub mirror_mode: bool,
    next_id: u64,
}

impl StudioClient {
    /// Discover and connect to a running EcoSim Studio Agent Bridge session.
    pub fn discover(explicit_path: Option<&Path>, mirror_mode: bool) -> Result<Self, String> {
        let candidates = if let Some(p) = explicit_path {
            vec![p.to_path_buf()]
        } else {
            default_session_candidates()
        };
        let mut last_err = String::from(
            "No running EcoSim Desktop Studio Agent Bridge found. Enable Settings -> Controls & Agent -> Enable local Agent Bridge (MCP) in Studio, or pass --studio SESSION_FILE.",
        );
        for path in candidates {
            if !path.is_file() {
                continue;
            }
            match Self::from_session_file(&path, mirror_mode) {
                Ok(mut client) => {
                    // Verify the Studio process is actually alive and accepting our token.
                    if let Err(e) = client.call("studio_ping", json!({})) {
                        last_err = format!("Found stale session at {}: {e}", path.display());
                        continue;
                    }
                    return Ok(client);
                }
                Err(e) => {
                    last_err = format!("Failed to read {}: {e}", path.display());
                }
            }
        }
        Err(last_err)
    }

    pub fn from_session_file(path: &Path, mirror_mode: bool) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("could not read session file: {e}"))?;
        let info: StudioSessionInfo =
            serde_json::from_str(&raw).map_err(|e| format!("invalid session JSON: {e}"))?;
        if info.protocol != "ecosim-studio-ipc-v1" {
            return Err(format!(
                "unsupported Studio IPC protocol `{}`",
                info.protocol
            ));
        }
        if info.token.len() < 16 {
            return Err("Studio session token missing or too short".into());
        }
        Ok(Self {
            session_path: path.to_path_buf(),
            info,
            mirror_mode,
            next_id: 1,
        })
    }

    /// Send one authenticated JSON-RPC request to the live Studio bridge and await its reply.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "token": self.info.token,
            "id": id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload)
            .map_err(|e| format!("failed to serialize Studio IPC request: {e}"))?;
        line.push('\n');

        let timeout = Duration::from_secs(30);
        let reply_line = match self.info.transport.as_str() {
            #[cfg(unix)]
            "unix" => {
                use std::os::unix::net::UnixStream;
                let mut stream = UnixStream::connect(&self.info.address)
                    .map_err(|e| format!("Studio Unix socket connect failed: {e}"))?;
                let _ = stream.set_read_timeout(Some(timeout));
                let _ = stream.set_write_timeout(Some(timeout));
                stream
                    .write_all(line.as_bytes())
                    .map_err(|e| format!("Studio IPC write failed: {e}"))?;
                stream
                    .flush()
                    .map_err(|e| format!("Studio IPC flush failed: {e}"))?;
                let mut reader = BufReader::new(stream);
                let mut buf = String::new();
                reader
                    .read_line(&mut buf)
                    .map_err(|e| format!("Studio IPC read failed: {e}"))?;
                buf
            }
            "tcp" => {
                let mut stream = std::net::TcpStream::connect(&self.info.address)
                    .map_err(|e| format!("Studio TCP connect failed: {e}"))?;
                let _ = stream.set_read_timeout(Some(timeout));
                let _ = stream.set_write_timeout(Some(timeout));
                stream
                    .write_all(line.as_bytes())
                    .map_err(|e| format!("Studio IPC write failed: {e}"))?;
                stream
                    .flush()
                    .map_err(|e| format!("Studio IPC flush failed: {e}"))?;
                let mut reader = BufReader::new(stream);
                let mut buf = String::new();
                reader
                    .read_line(&mut buf)
                    .map_err(|e| format!("Studio IPC read failed: {e}"))?;
                buf
            }
            other => return Err(format!("unsupported Studio IPC transport `{other}`")),
        };

        if reply_line.trim().is_empty() {
            return Err("Studio closed IPC connection without a response".into());
        }
        let resp: Value = serde_json::from_str(reply_line.trim())
            .map_err(|e| format!("invalid JSON response from Studio: {e}"))?;
        if let Some(err) = resp.get("error").and_then(Value::as_str)
            && !err.is_empty()
        {
            return Err(err.to_string());
        }
        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
    }
}

pub fn default_session_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(env_path) = std::env::var("ECOSIM_MCP_SESSION")
        && !env_path.trim().is_empty()
    {
        out.push(PathBuf::from(env_path.trim()));
    }
    if let Ok(env_dir) = std::env::var("ECOSIM_MCP_SESSION_DIR")
        && !env_dir.trim().is_empty()
    {
        out.push(PathBuf::from(env_dir.trim()).join("mcp-session.json"));
    }
    // `project.godot` uses `config/name="EcoSim Studio"`, so Godot stores `user://`
    // under `app_userdata/EcoSim Studio/` (check it first, then `EcoSim/` as fallback).
    const APP_DIRS: [&str; 2] = ["EcoSim Studio", "EcoSim"];
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        for app in APP_DIRS {
            out.push(
                PathBuf::from(&xdg)
                    .join("godot")
                    .join("app_userdata")
                    .join(app)
                    .join("mcp-session.json"),
            );
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        let h = PathBuf::from(home);
        for app in APP_DIRS {
            out.push(
                h.join(".local/share/godot/app_userdata")
                    .join(app)
                    .join("mcp-session.json"),
            );
            out.push(
                h.join("Library/Application Support/Godot/app_userdata")
                    .join(app)
                    .join("mcp-session.json"),
            );
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        for app in APP_DIRS {
            out.push(
                PathBuf::from(&appdata)
                    .join("Godot")
                    .join("app_userdata")
                    .join(app)
                    .join("mcp-session.json"),
            );
        }
    }
    out
}
