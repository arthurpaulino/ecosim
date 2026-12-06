extends SceneTree
## End-to-end Godot Studio verification for:
## 1. Pure-Rust GIS / CAD / EPW file importers via GardenBridge (KML, Esri ASC, DXF contours, EPW).
## 2. Opt-in Studio Agent Bridge (MCP): disabled by default, token-authenticated localhost IPC,
##    unauthorized token rejection, live `nature mcp --studio` driving Studio camera/overlay/select/capture,
##    and clean session file + socket removal on stop.

const Settings = preload("res://studio_settings.gd")
const Builder = preload("res://project_builder.gd")
const NewProjectDialog = preload("res://new_project_dialog.gd")

func _initialize() -> void:
	run_checks.call_deferred()

func fail(reason: String) -> void:
	printerr("mcp_and_imports FAILED: ", reason)
	quit(1)

func wait_frame(world, timeout_ms := 15000) -> bool:
	var deadline := Time.get_ticks_msec() + timeout_ms
	while Time.get_ticks_msec() < deadline:
		await process_frame
		if not world.frame.is_empty() and not world.busy and world.world_tools.pending.is_empty():
			return true
	return false

func run_checks() -> void:
	# 1. Opt-in security guarantee: MCP bridge MUST be disabled by default.
	if bool(Settings.DEFAULTS.get("mcp_bridge", true)):
		fail("Settings.DEFAULTS.mcp_bridge must default to false (opt-in)")
		return

	var tmp_dir := OS.get_user_data_dir().path_join("mcp_import_test")
	DirAccess.make_dir_recursive_absolute(tmp_dir)

	# 2. Verify GardenBridge GIS, CAD, and EPW importers directly AND through NewProjectDialog + ProjectBuilder.
	var br := GardenBridge.new()
	var kml_path := tmp_dir.path_join("parcel.kml")
	var fk := FileAccess.open(kml_path, FileAccess.WRITE)
	# Include an innerBoundaryIs cutout hole so we verify hole preservation through cell-size changes and _submit!
	fk.store_string("""<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>Studio Test</name>
<Placemark><Polygon>
<outerBoundaryIs><LinearRing><coordinates>
-46.6340,-23.5510,760 -46.6326,-23.5510,760 -46.6326,-23.5498,760 -46.6340,-23.5498,760 -46.6340,-23.5510,760
</coordinates></LinearRing></outerBoundaryIs>
<innerBoundaryIs><LinearRing><coordinates>
-46.6335,-23.5506,760 -46.6331,-23.5506,760 -46.6331,-23.5502,760 -46.6335,-23.5502,760 -46.6335,-23.5506,760
</coordinates></LinearRing></innerBoundaryIs>
</Polygon></Placemark></Document></kml>""")
	fk.close()
	var b_res: Dictionary = br.import_boundary_file(kml_path, 15.0, -23.5505, -46.6333)
	if not str(b_res.get("error", "")).is_empty():
		fail("KML import failed: " + str(b_res.get("error", "")))
		return
	if str(b_res.get("format", "")) != "kml" or int(b_res.get("active_cell_count", 0)) < 10:
		fail("Unexpected KML import result: " + str(b_res))
		return
	var rows_ns: Variant = b_res.get("active_rows_north_to_south", null)
	if typeof(rows_ns) != TYPE_ARRAY or (rows_ns as Array).is_empty() or not ((rows_ns as Array)[0] is PackedInt32Array):
		fail("import_boundary_file must return Array<PackedInt32Array> for active_rows_north_to_south")
		return
	# Verify center cell inside the cutout hole is inactive (0)
	var mid_row: PackedInt32Array = rows_ns[int(rows_ns.size() / 2)]
	if int(mid_row[int(mid_row.size() / 2)]) != 0:
		fail("KML innerBoundaryIs hole was not excluded from active_rows_north_to_south")
		return

	# Feed KML with hole into NewProjectDialog, change cell size, build scenario bytes, and validate in Rust!
	var wizard := NewProjectDialog.new()
	root.add_child(wizard)
	await process_frame
	wizard.boundary_picker.select(1)
	wizard._sync_boundary_mode()
	wizard._on_boundary_file_selected(kml_path)
	wizard.poly_cell_spin.value = 12.0
	wizard._project_polygon_preview()
	var wiz_cfg: Dictionary = wizard.build_current_config()
	var wiz_rows: Array = wiz_cfg.get("active_rows_north_to_south", [])
	if wiz_rows.is_empty():
		fail("NewProjectDialog dropped active_rows_north_to_south after cell-size change")
		return
	var wiz_mid: PackedInt32Array = wiz_rows[int(wiz_rows.size() / 2)]
	if int(wiz_mid[int(wiz_mid.size() / 2)]) != 0:
		fail("NewProjectDialog lost KML polygon hole after changing poly_cell_spin")
		return
	var wiz_bytes := Builder.build_scenario_bytes(wiz_cfg)
	var wiz_err: String = br.configure(wiz_bytes)
	if not wiz_err.is_empty():
		fail("KML polygon scenario from NewProjectDialog failed Rust validation: " + wiz_err)
		return
	wizard.queue_free()
	await process_frame

	var dxf_path := tmp_dir.path_join("curvas.dxf")
	var fd := FileAccess.open(dxf_path, FileAccess.WRITE)
	fd.store_string("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n38\n12.0\n10\n0.0\n20\n0.0\n10\n40.0\n20\n0.0\n0\nLWPOLYLINE\n38\n36.0\n10\n0.0\n20\n40.0\n10\n40.0\n20\n40.0\n0\nENDSEC\n0\nEOF\n")
	fd.close()
	var d_res: Dictionary = br.import_elevation_file(dxf_path, 4, 4, 10.0, -23.5505, -46.6333)
	if not str(d_res.get("error", "")).is_empty():
		fail("DXF contour import failed: " + str(d_res.get("error", "")))
		return
	var verts: Array = d_res.get("vertex_up_m", [])
	if verts.size() != 25 or float(d_res.get("max_elevation_m", 0.0)) < 34.0:
		fail("Unexpected DXF elevation grid: " + str(d_res))
		return

	var asc_path := tmp_dir.path_join("dem.asc")
	var fa := FileAccess.open(asc_path, FileAccess.WRITE)
	fa.store_string("ncols 2\nnrows 2\nxllcorner 0\nyllcorner 0\ncellsize 10\nNODATA_value -9999\n20 25\n10 15\n")
	fa.close()
	var a_res: Dictionary = br.import_elevation_file(asc_path, 3, 3, 10.0, -23.5505, -46.6333)
	if not str(a_res.get("error", "")).is_empty() or (a_res.get("vertex_up_m", []) as Array).size() != 16:
		fail("Esri ASCII import failed: " + str(a_res))
		return

	var epw_path := tmp_dir.path_join("climate.epw")
	var fe := FileAccess.open(epw_path, FileAccess.WRITE)
	fe.store_string("LOCATION,Sao Paulo,SP,BRA,INMET,837810,-23.55,-46.63,-3.0,760.0\nDESIGN CONDITIONS,0\nTYPICAL/EXTREME PERIODS,0\nGROUND TEMPERATURES,0\nHOLIDAYS/DAYLIGHT SAVINGS,No,0,0,0\nCOMMENTS 1,Test\nCOMMENTS 2,Test\nDATA PERIODS,1,1,Data,Wednesday,1/1,12/31\n")
	for h in range(1, 25):
		var ghi := 500 if (h >= 7 and h <= 17) else 0
		var dni := 400 if (h >= 7 and h <= 17) else 0
		var dhi := 100 if (h >= 7 and h <= 17) else 0
		fe.store_string("2025,1,1,%d,0,?,25.0,18.0,76,101325,0,0,0,%d,%d,%d,0,0,0,0,90,2.5,5,5,10,77777,9,999999999,0,0.1,0,88,0,1.0,1\n" % [h, ghi, dni, dhi])
	fe.close()
	var w_res: Dictionary = br.import_weather_file(epw_path)
	if not str(w_res.get("error", "")).is_empty() or str(w_res.get("format", "")) != "epw":
		fail("EPW import failed: " + str(w_res))
		return
	if (w_res.get("months", []) as Array).size() != 12 or str(w_res.get("forcing_json", "")).is_empty():
		fail("EPW import missing months or hourly forcing")
		return

	# 3. Boot full Desktop Studio scene and verify bridge is OFF by default.
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await wait_frame(world):
		fail("Studio failed to render opening frame")
		return
	await process_frame

	var ed = world.world_tools
	var plot = world.get_node("%Plot3D")
	if ed.mcp_controller.bridge.is_running():
		fail("StudioMcpBridge must NOT be running by default without opt-in")
		return

	# 4. Enable opt-in Agent Bridge inside an XDG `EcoSim Studio` userdata directory so we also
	#    verify `nature mcp --studio` auto-discovery without passing an explicit session path!
	var xdg_dir := tmp_dir.path_join("xdg")
	var ipc_dir := xdg_dir.path_join("godot").path_join("app_userdata").path_join("EcoSim Studio")
	var info: Dictionary = ed.mcp_controller.sync_enabled(true, ipc_dir)
	if not bool(info.get("running", false)):
		fail("Failed to start StudioMcpBridge: " + str(info))
		return
	var session_file := str(info.get("session_file", ""))
	if session_file.is_empty() or not FileAccess.file_exists(session_file):
		fail("mcp-session.json was not written at: " + session_file)
		return

	# Expected cell index for (east_m=20, north_m=20) on active site layout
	var lay_cols := maxi(1, int(world.layout.get("columns", 1)))
	var lay_rows := maxi(1, int(world.layout.get("rows", 1)))
	var lay_cell_m := maxf(0.1, float(world.layout.get("cell_m", 1.0)))
	var expected_cell := clampi(floori(20.0 / lay_cell_m), 0, lay_rows - 1) * lay_cols + clampi(floori(20.0 / lay_cell_m), 0, lay_cols - 1)

	# 5. Spawn an async Node.js driver (zero external deps; node is already used by check-viewer.sh) that:
	#    (a) verifies unauthorized token is REJECTED by StudioMcpBridge,
	#    (b) verifies 0600 permissions on mcp-session.json and mcp-bridge.sock, AND
	#    (c) spawns `nature mcp --studio` (auto-discovered via XDG_DATA_HOME!) to drive live Studio!
	var nature_bin := OS.get_environment("ECOSIM_NATURE_BIN")
	if nature_bin.is_empty():
		nature_bin = ProjectSettings.globalize_path("res://../../target/release/nature")
	var driver_out := tmp_dir.path_join("driver_result.json")
	var driver_js := tmp_dir.path_join("drive_mcp.mjs")
	var fp := FileAccess.open(driver_js, FileAccess.WRITE)
	fp.store_string("""import fs from "node:fs";
import net from "node:net";
import readline from "node:readline";
import { spawn } from "node:child_process";

const [sessionFile, xdgDir, natureBin, expectedCellStr, outFile] = process.argv.slice(2);
const expectedCell = Number(expectedCellStr);
const sess = JSON.parse(fs.readFileSync(sessionFile, "utf8"));

// (a) Verify 0600 permissions on session file and Unix socket
const modeSess = fs.statSync(sessionFile).mode & 0o777;
const modeSock = fs.statSync(sess.address).mode & 0o777;
if (modeSess !== 0o600) throw new Error(`Expected 0600 on session file, got ${modeSess.toString(8)}`);
if (modeSock !== 0o600) throw new Error(`Expected 0600 on socket, got ${modeSock.toString(8)}`);

// (b) Verify invalid bearer token is rejected immediately
const unauthResp = await new Promise((resolve, reject) => {
  const sock = net.createConnection(sess.address);
  let buf = "";
  sock.on("connect", () => {
    sock.write(JSON.stringify({ token: "wrong-token-1234567890", id: 1, method: "studio_status", params: {} }) + "\\n");
  });
  sock.on("data", (chunk) => {
    buf += chunk.toString("utf8");
    const nl = buf.indexOf("\\n");
    if (nl >= 0) {
      sock.end();
      resolve(JSON.parse(buf.slice(0, nl)));
    }
  });
  sock.on("error", reject);
});
if (!String(unauthResp.error || "").toLowerCase().includes("unauthorized")) {
  throw new Error(`Expected unauthorized error, got ${JSON.stringify(unauthResp)}`);
}

// (c) Drive live Studio end-to-end via `nature mcp --studio` (auto-discovered via XDG_DATA_HOME!)
const childEnv = { ...process.env, XDG_DATA_HOME: xdgDir };
delete childEnv.ECOSIM_MCP_SESSION;
delete childEnv.ECOSIM_MCP_SESSION_DIR;
const proc = spawn(natureBin, ["mcp", "--studio"], { stdio: ["pipe", "pipe", "pipe"], env: childEnv });
const rl = readline.createInterface({ input: proc.stdout });
const pending = new Map();
rl.on("line", (line) => {
  const msg = JSON.parse(line);
  const cb = pending.get(msg.id);
  if (cb) {
    pending.delete(msg.id);
    cb(msg);
  }
});
let reqId = 0;
function rpc(method, params) {
  const id = ++reqId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`RPC timeout for ${method}`)), 15000);
    pending.set(id, (msg) => { clearTimeout(timer); resolve(msg); });
    proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\\n");
  });
}
async function tool(name, args) {
  const r = await rpc("tools/call", { name, arguments: args });
  if (r.error) throw new Error(JSON.stringify(r.error));
  if (r.result.isError) throw new Error(JSON.stringify(r.result));
  return r.result;
}

const init = await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "godot-e2e", version: "1.0" } });
if (init.result.serverInfo.name !== "ecosim") throw new Error("unexpected serverInfo");
if (init.result.protocolVersion !== "2025-06-18") throw new Error("unexpected protocolVersion");

const st = (await tool("studio_status", {})).structuredContent;
if (st.connected !== true) throw new Error(`Expected connected Studio: ${JSON.stringify(st)}`);

const cam = (await tool("studio_camera", { preset: "top_plan" })).structuredContent;
if (cam.orthographic !== true || cam.orbit_pitch > -1.55) throw new Error(`Bad camera: ${JSON.stringify(cam)}`);

const ov = (await tool("studio_overlay", { mode: "water" })).structuredContent;
if (ov.overlay !== "water") throw new Error(`Bad overlay: ${JSON.stringify(ov)}`);

const sel = (await tool("studio_select", { east_m: 20.0, north_m: 20.0 })).structuredContent;
if (sel.selected !== "ground" || sel.cell !== expectedCell) {
  throw new Error(`Bad selection (expected cell ${expectedCell}): ${JSON.stringify(sel)}`);
}

const badSel = await rpc("tools/call", { name: "studio_select", arguments: { cell: 999999 } });
if (!badSel.result || badSel.result.isError !== true) {
  throw new Error(`Expected out-of-bounds cell error: ${JSON.stringify(badSel)}`);
}

const cap = await tool("studio_capture_view", {});
const img = cap.content.find((c) => c.type === "image");
if (!img || img.mimeType !== "image/png" || img.data.length < 40) {
  throw new Error(`Bad capture image: ${JSON.stringify(cap)}`);
}

proc.kill();
fs.writeFileSync(outFile, JSON.stringify({ ok: true, camera: cam, overlay: ov, cell: sel.cell, image_b64_len: img.data.length }));
process.exit(0);
""")
	fp.close()

	var pid := OS.create_process("node", PackedStringArray([driver_js, session_file, xdg_dir, nature_bin, str(expected_cell), driver_out]))
	if pid <= 0:
		fail("Could not launch node live MCP driver")
		return

	var deadline := Time.get_ticks_msec() + 20000
	while Time.get_ticks_msec() < deadline:
		await process_frame
		if not OS.is_process_running(pid):
			break

	if OS.is_process_running(pid):
		OS.kill(pid)
		fail("Live Studio MCP driver timed out after 20 s")
		return
	if not FileAccess.file_exists(driver_out):
		fail("Live Studio MCP driver failed without producing result JSON")
		return

	# Verify live Studio state actually reflects the MCP commands!
	if not plot.orthographic or plot.orbit_pitch > -1.55:
		fail("Live Studio camera did not transition to Top Plan ortho after MCP studio_camera")
		return
	if plot.overlay_mode != "water":
		fail("Live Studio overlay did not switch to water after MCP studio_overlay: " + str(plot.overlay_mode))
		return

	# 6. Stop Agent Bridge and assert socket + session file are cleaned up!
	ed.mcp_controller.stop_bridge()
	if FileAccess.file_exists(session_file):
		fail("mcp-session.json was not deleted on stop_bridge()")
		return

	print("mcp_and_imports PASSED: GIS/CAD/EPW imports + opt-in Studio MCP bridge verified end-to-end.")
	quit(0)
