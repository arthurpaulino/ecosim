//! Production-grade Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio`.
//!
//! Run headless via `nature mcp` or attached to a live Desktop Studio via
//! `nature mcp --studio [SESSION_FILE]`.
mod prompts;
mod resources;
mod scenario_builder;
mod studio_client;
mod tools;
mod workspace;

use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use studio_client::StudioClient;
use workspace::McpWorkspace;

const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_VERSION: &str = "2025-06-18";

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut connect_studio = false;
    let mut session_path: Option<String> = None;
    let mut initial_scenario: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--studio" => {
                connect_studio = true;
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    session_path = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--scenario" if i + 1 < args.len() => {
                initial_scenario = Some(args[i + 1].clone());
                i += 2;
            }
            "--help" | "-h" => {
                eprintln!(
                    "usage: nature mcp [--studio [SESSION_FILE]] [--scenario FILE]\n\
                     Runs the EcoSim Model Context Protocol (MCP) server over stdio (JSON-RPC 2.0)."
                );
                return Ok(());
            }
            other => {
                return Err(format!(
                    "unknown mcp option `{other}` (usage: nature mcp [--studio [SESSION_FILE]] [--scenario FILE])"
                )
                .into());
            }
        }
    }

    let studio = if connect_studio {
        match StudioClient::discover(session_path.as_deref().map(Path::new), true) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[ecosim-mcp] studio connection warning: {e}");
                None
            }
        }
    } else {
        None
    };

    let mut ws = McpWorkspace::new(studio)?;
    if let Some(p) = initial_scenario {
        ws.open_path(Path::new(&p))?;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());

    serve_stdio(&mut ws, &mut reader, &mut writer)?;
    Ok(())
}

fn serve_stdio(
    ws: &mut McpWorkspace,
    reader: &mut impl BufRead,
    writer: &mut impl Write,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break; // EOF
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Gracefully accept LSP-style Content-Length framing as well as standard MCP NDJSON.
        let (framed, payload) = if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let Ok(len) = rest.trim().parse::<usize>() else {
                write_frame(
                    writer,
                    true,
                    &json_error(Value::Null, -32700, "invalid Content-Length header"),
                )?;
                continue;
            };
            // Drain remaining headers until blank line.
            loop {
                let mut hdr = String::new();
                if reader.read_line(&mut hdr)? == 0 || hdr.trim().is_empty() {
                    break;
                }
            }
            if len > 16 * 1024 * 1024 {
                write_frame(
                    writer,
                    true,
                    &json_error(Value::Null, -32700, "message exceeds 16 MiB limit"),
                )?;
                break; // stop cleanly so the byte stream never desynchronizes
            }
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf)?;
            (true, String::from_utf8_lossy(&buf).into_owned())
        } else {
            (false, trimmed.to_string())
        };

        let req: Value = match serde_json::from_str(&payload) {
            Ok(v) => v,
            Err(e) => {
                write_frame(
                    writer,
                    framed,
                    &json_error(Value::Null, -32700, &format!("Parse error: {e}")),
                )?;
                continue;
            }
        };

        if let Some(response) = handle_request(ws, &req) {
            write_frame(writer, framed, &response)?;
        }
    }
    Ok(())
}

fn handle_request(ws: &mut McpWorkspace, req: &Value) -> Option<Value> {
    let Some(obj) = req.as_object() else {
        return Some(json_error(
            Value::Null,
            -32600,
            "Invalid Request: expected JSON object",
        ));
    };
    let id = obj.get("id").cloned();
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        let err_id = id.filter(|v| !v.is_null()).unwrap_or(Value::Null);
        return Some(json_error(
            err_id,
            -32600,
            "Invalid Request: expected \"jsonrpc\": \"2.0\"",
        ));
    }
    if let Some(ref raw_id) = id
        && (raw_id.is_null() || !(raw_id.is_string() || raw_id.is_i64() || raw_id.is_u64()))
    {
        return Some(json_error(
            Value::Null,
            -32600,
            "Invalid Request: `id` must be a non-null string or integer",
        ));
    }
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return id.map(|req_id| json_error(req_id, -32600, "Invalid Request: missing method"));
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications have no `id` and MUST NOT produce a JSON-RPC response.
    let req_id = id?;

    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_VERSION);
            let negotiated = if SUPPORTED_VERSIONS.contains(&client_ver) {
                client_ver
            } else {
                DEFAULT_VERSION
            };
            ws.protocol_version = negotiated.to_string();
            Ok(json!({
                "protocolVersion": negotiated,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false },
                    "prompts": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "ecosim",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "EcoSim is a deterministic, mass-conserving terrestrial ecosystem simulation engine. \
                    Use `project_create` or `project_open` to initialize sites (supporting GeoJSON, KML, KMZ, Shapefile, GeoTIFF, Esri ASC, DXF contours, and EPW weather), \
                    `species_search` to choose empirical species traits, `branch_fork` + `branch_run_parallel` + `branch_compare` for counterfactual intervention experiments, \
                    `get_budgets` to verify exact water/carbon conservation residuals and epistemic ClaimClass provenance, and `studio_connect` + `studio_*` when an opt-in live Desktop Studio session is running."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list_tools()),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                return Some(json_error(
                    req_id,
                    -32602,
                    "Invalid params: missing tool `name`",
                ));
            };
            let tool_args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            tools::call_tool(ws, tool_name, &tool_args).map_err(|e| (-32602, e))
        }
        "resources/list" => Ok(resources::list_resources()),
        "resources/templates/list" => Ok(resources::list_resource_templates()),
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(json_error(
                    req_id,
                    -32602,
                    "Invalid params: missing resource `uri`",
                ));
            };
            resources::read_resource(ws, uri).map_err(|e| (-32002, e))
        }
        "prompts/list" => Ok(prompts::list_prompts()),
        "prompts/get" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(json_error(
                    req_id,
                    -32602,
                    "Invalid params: missing prompt `name`",
                ));
            };
            let p_args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            prompts::get_prompt(name, &p_args).map_err(|e| (-32602, e))
        }
        other => Err((-32601, format!("Method not found: `{other}`"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": res
        }),
        Err((code, msg)) => json_error(req_id, code, &msg),
    })
}

fn json_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn write_frame(writer: &mut impl Write, framed: bool, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_string(msg).unwrap_or_default();
    if framed {
        write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    } else {
        writer.write_all(body.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    writer.flush()
}
