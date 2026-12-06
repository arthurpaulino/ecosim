//! End-to-end stdio integration tests for `nature mcp` and the GIS/CAD/EPW CLI importers.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl McpClient {
    fn spawn() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nature"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn nature mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn send_notification(&mut self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&msg).unwrap();
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&msg).unwrap();
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();

        let mut resp_line = String::new();
        let n = self.stdout.read_line(&mut resp_line).unwrap();
        assert!(n > 0, "MCP server closed stdout unexpectedly for {method}");
        let resp: Value = serde_json::from_str(resp_line.trim()).unwrap();
        assert_eq!(resp["jsonrpc"], "2.0");
        assert_eq!(resp["id"], id);
        resp
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let resp = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(
            resp.get("error").is_none(),
            "JSON-RPC error on {name}: {resp}"
        );
        let result = resp["result"].clone();
        assert_eq!(
            result["isError"], false,
            "Tool `{name}` returned error: {}",
            result["content"][0]["text"]
        );
        result["structuredContent"].clone()
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_full_lifecycle_imports_branching_and_conservation() {
    let tmp = std::env::temp_dir().join(format!("ecosim_mcp_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Write sample GIS/CAD/EPW fixtures on disk.
    let kml_path = tmp.join("parcel.kml");
    std::fs::write(
        &kml_path,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document><name>Mata Atlantica Parcel</name>
    <Placemark><Polygon><outerBoundaryIs><LinearRing><coordinates>
      -46.6338,-23.5508,760 -46.6328,-23.5508,760 -46.6328,-23.5500,760 -46.6338,-23.5500,760 -46.6338,-23.5508,760
    </coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark>
  </Document>
</kml>"#,
    )
    .unwrap();

    let asc_path = tmp.join("dem.asc");
    std::fs::write(
        &asc_path,
        "ncols 3\nnrows 3\nxllcorner 0\nyllcorner 0\ncellsize 20\nNODATA_value -9999\n10 12 14\n8 10 12\n6 8 10\n",
    )
    .unwrap();

    let dxf_path = tmp.join("contours.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n38\n5.0\n10\n0.0\n20\n0.0\n10\n50.0\n20\n0.0\n0\nLWPOLYLINE\n38\n15.0\n10\n0.0\n20\n50.0\n10\n50.0\n20\n50.0\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    let epw_path = tmp.join("sp.epw");
    let mut epw = String::from(
        "LOCATION,Sao Paulo,SP,BRA,INMET,837810,-23.55,-46.63,-3.0,760.0\n\
         DESIGN CONDITIONS,0\nTYPICAL/EXTREME PERIODS,0\nGROUND TEMPERATURES,0\n\
         HOLIDAYS/DAYLIGHT SAVINGS,No,0,0,0\nCOMMENTS 1,Test\nCOMMENTS 2,Test\n\
         DATA PERIODS,1,1,Data,Wednesday,1/1,12/31\n",
    );
    // 10 days (240 hours) of realistic hourly weather
    for day in 1..=10u32 {
        for h in 1..=24u32 {
            let ghi = if (7..=17).contains(&h) { 540.0 } else { 0.0 };
            let dni = if (7..=17).contains(&h) { 420.0 } else { 0.0 };
            let dhi = if (7..=17).contains(&h) { 120.0 } else { 0.0 };
            let rain = if day % 3 == 0 && h == 15 { 6.0 } else { 0.0 };
            epw.push_str(&format!(
                "2025,1,{day},{h},0,?,24.0,18.0,78,101325,0,0,0,{ghi:.0},{dni:.0},{dhi:.0},0,0,0,0,90,2.5,5,5,10,77777,9,999999999,0,0.1,0,88,0,{rain:.1},1\n"
            ));
        }
    }
    std::fs::write(&epw_path, &epw).unwrap();

    let mut mcp = McpClient::spawn();

    // 2. MCP Handshake & Discovery (defaults to 2025-06-18)
    let init = mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "ecosim-test", "version": "1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "ecosim");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(init["result"]["capabilities"]["resources"].is_object());
    assert!(init["result"]["capabilities"]["prompts"].is_object());

    // Notifications produce no response; subsequent ping still lines up on id=2.
    mcp.send_notification("notifications/initialized", json!({}));
    let ping = mcp.request("ping", json!({}));
    assert!(ping["result"].is_object());

    // Tools, Resources, Resource Templates, Prompts
    let tools_list = mcp.request("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        tools_list.len() >= 40,
        "expected >= 40 MCP tools, got {}",
        tools_list.len()
    );

    let res_list = mcp.request("resources/list", json!({}))["result"]["resources"]
        .as_array()
        .unwrap()
        .clone();
    assert!(res_list.len() >= 5);
    let model_spec = mcp.request(
        "resources/read",
        json!({ "uri": "ecosim://models/living-garden" }),
    );
    let spec_json: Value = serde_json::from_str(
        model_spec["result"]["contents"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(spec_json["id"], "living-garden");
    assert_eq!(spec_json["source"], "crates/engine/src/living.rs");

    let prompt_res = mcp.request(
        "prompts/get",
        json!({
            "name": "reforestation-comparison",
            "arguments": { "biome": "mata_atlantica", "horizon_years": "3" }
        }),
    );
    assert!(
        prompt_res["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("mata_atlantica")
    );

    // 3. Direct GIS/CAD/EPW import tools
    let b_imp = mcp.call_tool(
        "import_boundary",
        json!({ "path": kml_path.to_str().unwrap(), "cell_m": 15.0 }),
    );
    assert_eq!(b_imp["boundary"]["format"], "kml");
    assert!(b_imp["rasterized"]["active_cell_count"].as_u64().unwrap() > 10);

    let dxf_imp = mcp.call_tool(
        "import_elevation",
        json!({
            "path": dxf_path.to_str().unwrap(),
            "target_cols": 4,
            "target_rows": 4,
            "width_m": 12.5
        }),
    );
    assert_eq!(dxf_imp["format"], "dxf_contours");
    assert_eq!(dxf_imp["vertex_up_m"].as_array().unwrap().len(), 25);

    let w_imp = mcp.call_tool(
        "import_weather",
        json!({ "path": epw_path.to_str().unwrap() }),
    );
    assert_eq!(w_imp["format"], "epw");
    assert_eq!(w_imp["hourly_interval_count"], 240);

    // 4. Create project combining KML boundary + Esri ASCII DEM + EPW weather!
    let created = mcp.call_tool(
        "project_create",
        json!({
            "name": "SP Restoration Pilot",
            "scale": "site",
            "biome": "mata_atlantica",
            "cell_m": 20.0,
            "soil_texture": "sandy_loam",
            "soil_depth_m": 1.2,
            "fertility": "low",
            "boundary_path": kml_path.to_str().unwrap(),
            "elevation_path": asc_path.to_str().unwrap(),
            "weather_path": epw_path.to_str().unwrap(),
            "unbounded": true
        }),
    );
    assert_eq!(created["scale"], "site");
    assert!(created["imported_boundary"].is_string());
    assert!(created["imported_elevation"].is_string());
    assert!(created["imported_weather"].is_string());

    // 5. Search species library by biome/provenance keyword (accent & underscore folded) & pick a tree
    let sp_mata = mcp.call_tool(
        "species_search",
        json!({ "query": "mata_atlantica", "limit": 10 }),
    );
    assert!(
        sp_mata["matched"].as_u64().unwrap() >= 3,
        "expected mata_atlantica provenance matches, got {sp_mata}"
    );
    let sp = mcp.call_tool("species_search", json!({ "form": "tree", "limit": 5 }));
    let first_sp_id = sp["species"][0]["id"].as_str().unwrap().to_string();
    let dossier = mcp.call_tool("species_get", json!({ "species_id": first_sp_id }));
    assert_eq!(dossier["id"], first_sp_id);

    // 6. Fork counterfactual restoration branch, plant trees TWICE (verifying unique tags!), amend soil, apply mulch, irrigate
    let fork = mcp.call_tool(
        "branch_fork",
        json!({ "source_id": "baseline", "name": "Restored + Compost" }),
    );
    let restored_id = fork["branch_id"].as_str().unwrap().to_string();

    let planted = mcp.call_tool(
        "plant_add",
        json!({
            "species_id": first_sp_id,
            "mode": "rows",
            "west_m": 25.0,
            "east_max_m": 65.0,
            "south_m": 25.0,
            "north_max_m": 65.0,
            "row_spacing_m": 20.0,
            "col_spacing_m": 20.0,
            "height_m": 1.8,
            "branch_id": restored_id
        }),
    );
    let first_count = planted["plant_count"].as_u64().unwrap();
    assert!(first_count >= 4);

    // Second transplant of the SAME species on the same branch must succeed with distinct tags
    let planted2 = mcp.call_tool(
        "plant_add",
        json!({
            "species_id": first_sp_id,
            "mode": "single",
            "east_m": 50.0,
            "north_m": 50.0,
            "height_m": 1.5,
            "branch_id": restored_id
        }),
    );
    assert_eq!(planted2["plant_count"].as_u64().unwrap(), first_count + 1);

    let _ = mcp.call_tool(
        "amend_soil",
        json!({
            "east_m": 45.0,
            "north_m": 45.0,
            "radius_m": 25.0,
            "organic_mol_c_per_m2": 150.0,
            "organic_mg_n_per_m2": 3000,
            "branch_id": restored_id
        }),
    );
    let _ = mcp.call_tool(
        "apply_mulch",
        json!({
            "east_m": 45.0,
            "north_m": 45.0,
            "radius_m": 25.0,
            "mol_c_per_m2": 90.0,
            "branch_id": restored_id
        }),
    );
    let _ = mcp.call_tool(
        "irrigate",
        json!({
            "east_m": 45.0,
            "north_m": 45.0,
            "volume_l": 40.0,
            "applications": 2,
            "interval_hours": 24.0,
            "branch_id": restored_id
        }),
    );

    // 7. Run baseline and restored branches in parallel for 5 days
    let par = mcp.call_tool("branch_run_parallel", json!({ "delta_days": 5.0 }));
    let branches = par["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 2);

    // 8. Compare branches & audit exact mass conservation
    let diff = mcp.call_tool(
        "branch_compare",
        json!({ "reference_id": "baseline", "managed_id": restored_id }),
    );
    assert!(diff.is_object());

    let budgets = mcp.call_tool("get_budgets", json!({ "branch_id": restored_id }));
    let w_res = budgets["water_m3"]["water_residual_m3"]
        .as_f64()
        .unwrap()
        .abs();
    let c_res = budgets["carbon_mol_c"]["carbon_residual_mol_c"]
        .as_f64()
        .unwrap()
        .abs();
    assert!(w_res < 1e-9, "water residual {w_res}");
    assert!(c_res < 1e-9, "carbon residual {c_res}");

    // 9. Diagnostics, exports, and archive save
    let plants = mcp.call_tool("inspect_plants", json!({ "branch_id": restored_id }));
    assert!(plants["total_plants"].as_u64().unwrap() >= 4);

    let soil = mcp.call_tool(
        "inspect_soil",
        json!({ "branch_id": restored_id, "east_m": 45.0, "north_m": 45.0 }),
    );
    assert!(soil["layers"].as_u64().unwrap() >= 1);

    let report = mcp.call_tool("export_report", json!({}));
    assert!(
        report["markdown"]
            .as_str()
            .unwrap()
            .contains("SP Restoration Pilot")
    );

    let archive_path = tmp.join("restored.archive");
    let saved = mcp.call_tool(
        "project_save",
        json!({ "path": archive_path.to_str().unwrap(), "branch_id": restored_id }),
    );
    assert_eq!(saved["format"], "archive");
    assert!(archive_path.is_file());

    // 10. Cohort Landscape creation (annual step), advance, and landscape report
    let ls_created = mcp.call_tool(
        "project_create",
        json!({
            "name": "Amazonia Reserve",
            "scale": "landscape",
            "biome": "amazonia",
            "columns": 4,
            "rows": 4,
            "cell_m": 100.0,
            "topography": "ridge",
            "unbounded": true
        }),
    );
    assert_eq!(ls_created["scale"], "landscape");
    assert_eq!(ls_created["step_seconds"], 365 * 86400);
    let ls_after = mcp.call_tool("sim_seek", json!({ "delta_years": 2.0 }));
    assert!(
        ls_after["cohort_landscape"]["total_stems"]
            .as_u64()
            .unwrap()
            > 0
    );
    let ls_report = mcp.call_tool("export_report", json!({}));
    let ls_md = ls_report["markdown"].as_str().unwrap();
    assert!(ls_md.contains("Cohort Landscape") && ls_md.contains("Bertholletia excelsa"));

    // 11. Strict JSON-RPC 2.0 & MCP error codes
    let bad_method = mcp.request("nonexistent/method", json!({}));
    assert_eq!(bad_method["error"]["code"], -32601);
    let bad_tool = mcp.request(
        "tools/call",
        json!({ "name": "does_not_exist", "arguments": {} }),
    );
    assert_eq!(bad_tool["error"]["code"], -32602);
    let bad_res = mcp.request("resources/read", json!({ "uri": "ecosim://missing" }));
    assert_eq!(bad_res["error"]["code"], -32002);
    let bad_prompt = mcp.request(
        "prompts/get",
        json!({ "name": "reforestation-comparison", "arguments": {} }),
    );
    assert_eq!(bad_prompt["error"]["code"], -32602);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn mcp_version_negotiation_2025_03_26_and_content_length_framing() {
    let mut mcp = McpClient::spawn();
    let init = mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "older-client", "version": "1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");

    // Under 2025-03-26, tools/call must NOT emit `structuredContent` (2025-06-18 field).
    let resp = mcp.request(
        "tools/call",
        json!({ "name": "inspect_site", "arguments": {} }),
    );
    assert!(resp["result"].get("structuredContent").is_none());
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert!(parsed["project_name"].is_string());

    // Reject missing jsonrpc:"2.0" and id:null with -32600
    writeln!(mcp.stdin, "{{\"id\": 99, \"method\": \"ping\"}}").unwrap();
    mcp.stdin.flush().unwrap();
    let mut line = String::new();
    mcp.stdout.read_line(&mut line).unwrap();
    let err1: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(err1["error"]["code"], -32600);

    writeln!(
        mcp.stdin,
        "{{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}}"
    )
    .unwrap();
    mcp.stdin.flush().unwrap();
    line.clear();
    mcp.stdout.read_line(&mut line).unwrap();
    let err2: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(err2["error"]["code"], -32600);

    // Content-Length framed request receives Content-Length framed response
    let body = r#"{"jsonrpc":"2.0","id":77,"method":"ping","params":{}}"#;
    write!(mcp.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
    mcp.stdin.flush().unwrap();
    line.clear();
    mcp.stdout.read_line(&mut line).unwrap();
    assert!(
        line.starts_with("Content-Length:"),
        "expected Content-Length header, got {line:?}"
    );
    let len: usize = line
        .trim()
        .strip_prefix("Content-Length:")
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    line.clear();
    mcp.stdout.read_line(&mut line).unwrap(); // blank separator
    assert!(line.trim().is_empty());
    let mut raw = vec![0u8; len];
    std::io::Read::read_exact(&mut mcp.stdout, &mut raw).unwrap();
    let framed_resp: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(framed_resp["id"], 77);
    assert!(framed_resp["result"].is_object());
}

#[test]
fn cli_import_subcommands_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("ecosim_cli_imp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let asc = tmp.join("slope.asc");
    std::fs::write(
        &asc,
        "ncols 2\nnrows 2\nxllcorner 0\nyllcorner 0\ncellsize 10\nNODATA_value -9999\n5 10\n0 5\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_nature"))
        .args([
            "import-dem",
            asc.to_str().unwrap(),
            "4",
            "4",
            "--width-m",
            "5",
        ])
        .output()
        .expect("run nature import-dem");
    assert!(
        out.status.success(),
        "import-dem failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["format"], "esri_ascii");
    assert_eq!(v["vertex_up_m"].as_array().unwrap().len(), 25);

    // Documented `nature resolution --average-soil` with no scenario arg must succeed on DEMO.
    let res_out = Command::new(env!("CARGO_BIN_EXE_nature"))
        .args(["resolution", "--average-soil"])
        .output()
        .expect("run nature resolution --average-soil");
    assert!(
        res_out.status.success(),
        "resolution --average-soil failed: {}",
        String::from_utf8_lossy(&res_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
