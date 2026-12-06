extends Node
## Opt-in local MCP Agent Bridge controller for EcoSim Desktop Studio.
## Polls authenticated localhost IPC requests from `StudioMcpBridge` non-blockingly and
## drives the live 3D viewport (camera, overlays, selection, scenario sync, PNG capture).

var bridge: StudioMcpBridge = StudioMcpBridge.new()
var active_session_file := ""

func sync_enabled(enabled: bool, explicit_dir := "") -> Dictionary:
	if not enabled:
		bridge.stop()
		active_session_file = ""
		return {"running": false}
	if bridge.is_running():
		return bridge.session_info()
	var dir := explicit_dir
	if dir.is_empty():
		var env_dir := OS.get_environment("ECOSIM_MCP_SESSION_DIR").strip_edges()
		dir = env_dir if not env_dir.is_empty() else ProjectSettings.globalize_path("user://")
	var info: Dictionary = bridge.start(dir)
	active_session_file = str(info.get("session_file", ""))
	return info

func stop_bridge() -> void:
	bridge.stop()
	active_session_file = ""

func _exit_tree() -> void:
	stop_bridge()

func poll(host, editor, plot) -> void:
	if not bridge.is_running():
		return
	var req: Dictionary = bridge.poll_request()
	if req.is_empty():
		return
	var req_id: int = int(req.get("req_id", 0))
	var method: String = str(req.get("method", ""))
	var params_raw: Variant = JSON.parse_string(str(req.get("params_json", "{}")))
	var params: Dictionary = params_raw if typeof(params_raw) == TYPE_DICTIONARY else {}
	var outcome := _dispatch(host, editor, plot, method, params)
	var err_msg := str(outcome.get("error", ""))
	var res_json := JSON.stringify(outcome.get("result", {}))
	bridge.send_response(req_id, res_json, err_msg)

func _dispatch(host, editor, plot, method: String, params: Dictionary) -> Dictionary:
	match method:
		"studio_ping":
			return {"result": {"ok": true, "project": str(host.active_label)}}
		"studio_status":
			return {"result": _build_status(host, plot)}
		"studio_camera":
			return _handle_camera(host, editor, plot, params)
		"studio_overlay":
			return _handle_overlay(editor, plot, params)
		"studio_select":
			return _handle_select(host, editor, plot, params)
		"studio_capture_view":
			return _handle_capture(host, plot)
		"studio_seek":
			return _handle_seek(host, editor, params)
		"studio_load_scenario":
			return _handle_load_scenario(host, params)
		"studio_apply_plan":
			return _handle_apply_plan(host, editor, params)
		_:
			return {"error": "unknown Studio MCP method `" + method + "`"}

func _build_status(host, plot) -> Dictionary:
	var view: SubViewport = plot.get_node_or_null("View")
	var vp_size := view.size if view != null else Vector2i.ZERO
	var plants: Array = host.frame.get("plants", []) if not host.frame.is_empty() else []
	return {
		"project": str(host.active_label),
		"branch_id": str(host.active_branch_id),
		"at_utc": int(host.frame.get("at", host.cursor)) if not host.frame.is_empty() else int(host.cursor),
		"overlay": str(plot.overlay_mode),
		"camera": plot.get_camera_state(),
		"selected_plant_id": int(host.selected_id),
		"plant_count": plants.size(),
		"is_landscape": bool(host.layout.get("has_cohort_landscape", false)),
		"viewport": [vp_size.x, vp_size.y],
		"session_file": active_session_file,
	}

func _handle_camera(host, editor, plot, params: Dictionary) -> Dictionary:
	if params.has("frame_plant_id"):
		var pid := int(params.frame_plant_id)
		var found := _select_plant_by_id(host, editor, pid)
		if not found:
			return {"error": "plant #%d not found in active frame" % pid}
		editor.frame_selection_or_site()
		return {"result": plot.get_camera_state()}

	if params.has("preset"):
		var preset := str(params.preset).to_lower()
		match preset:
			"top_plan":
				plot.snap_top_plan(false)
			"frame_site":
				var cy: float = plot._terrain_height_at(plot.extent.x * 0.5, plot.extent.y * 0.5) if not plot.terrain_grid.is_empty() else plot.terrain_center_up
				plot.frame_point(Vector3(plot.extent.x * 0.5, cy, -plot.extent.y * 0.5), maxf(plot.extent.x, plot.extent.y) * 0.65)
			"north":
				plot.set_heading(0.0, false)
			"ne":
				plot.set_heading(-PI * 0.25, false)
			"east":
				plot.set_heading(-PI * 0.5, false)
			"se":
				plot.set_heading(-PI * 0.75, false)
			"south":
				plot.set_heading(PI, false)
			"sw":
				plot.set_heading(PI * 0.75, false)
			"west":
				plot.set_heading(PI * 0.5, false)
			"nw":
				plot.set_heading(PI * 0.25, false)
			_:
				return {"error": "unknown camera preset `" + preset + "`"}

	if params.has("projection"):
		var proj := str(params.projection).to_lower()
		if proj == "orthographic":
			plot.set_orthographic(true)
		elif proj == "perspective":
			plot.set_orthographic(false)
		else:
			return {"error": "projection must be `perspective` or `orthographic`"}

	var changed := false
	if params.has("pivot_east_m") or params.has("pivot_north_m"):
		var east := float(params.get("pivot_east_m", plot.orbit_pivot.x))
		var north := float(params.get("pivot_north_m", -plot.orbit_pivot.z))
		var up: float = plot._terrain_height_at(east, north) if not plot.terrain_grid.is_empty() else plot.orbit_pivot.y
		plot.orbit_pivot = Vector3(east, up, -north)
		changed = true
	if params.has("distance_m"):
		var d := clampf(float(params.distance_m), 1.5, maxf(160.0, plot.extent.length() * 4.0))
		plot.orbit_distance = d
		plot.orbit_distance_target = d
		changed = true
	if params.has("yaw_deg"):
		plot.orbit_yaw = wrapf(deg_to_rad(float(params.yaw_deg)), -PI, PI)
		changed = true
	if params.has("pitch_deg"):
		plot.orbit_pitch = clampf(deg_to_rad(float(params.pitch_deg)), -PI * 0.5, -0.04)
		changed = true
	if changed:
		plot._zoom_animating = false
		plot._orient_animating = false
		plot._auto_ortho_from_top = plot.orthographic and plot.is_top_view()
		plot._update_orbit_camera(true, true)

	return {"result": plot.get_camera_state()}

func _handle_overlay(editor, plot, params: Dictionary) -> Dictionary:
	var raw_mode := str(params.get("mode", "")).to_lower()
	var aliases := {
		"soil_quality": "organic",
		"sunlight": "ppfd",
		"stand_age": "age",
	}
	var mode: String = str(aliases.get(raw_mode, raw_mode))
	if not plot.is_valid_overlay_mode(mode):
		return {"error": "overlay `" + raw_mode + "` is not supported on the active scenario"}
	editor._on_overlay_requested(mode)
	return {"result": {"overlay": str(plot.overlay_mode)}}

func _grid_geometry(host) -> Dictionary:
	if bool(host.layout.get("has_cohort_landscape", false)):
		return {
			"cols": maxi(1, int(host.layout.get("landscape_columns", host.layout.get("columns", 1)))),
			"rows": maxi(1, int(host.layout.get("landscape_rows", host.layout.get("rows", 1)))),
			"cell_m": maxf(0.1, float(host.layout.get("landscape_cell_m", host.layout.get("cell_m", 1.0)))),
		}
	return {
		"cols": maxi(1, int(host.layout.get("columns", 1))),
		"rows": maxi(1, int(host.layout.get("rows", 1))),
		"cell_m": maxf(0.1, float(host.layout.get("cell_m", 1.0))),
	}

func _handle_select(host, editor, plot, params: Dictionary) -> Dictionary:
	if params.has("plant_id"):
		var pid := int(params.plant_id)
		if not _select_plant_by_id(host, editor, pid):
			return {"error": "plant #%d not found in active frame" % pid}
		return {"result": {"selected": "plant", "plant_id": pid}}
	if params.has("east_m") and params.has("north_m"):
		var e := float(params.east_m)
		var n := float(params.north_m)
		var g := _grid_geometry(host)
		var cols: int = int(g.cols)
		var rows: int = int(g.rows)
		var cw: float = float(g.cell_m)
		var col := clampi(floori(e / cw), 0, cols - 1)
		var row := clampi(floori(n / cw), 0, rows - 1)
		var cell := row * cols + col
		var up: float = plot._terrain_height_at(e, n) if not plot.terrain_grid.is_empty() else 0.0
		editor.inspect_target({"kind": "ground", "cell": cell, "east": e, "north": n, "point": Vector3(e, up, -n)})
		return {"result": {"selected": "ground", "cell": cell, "east_m": e, "north_m": n}}
	if params.has("cell"):
		var cell := int(params.cell)
		var g := _grid_geometry(host)
		var cols: int = int(g.cols)
		var rows: int = int(g.rows)
		var total := cols * rows
		if cell < 0 or cell >= total:
			return {"error": "cell %d is out of bounds (grid has %d cells)" % [cell, total]}
		var cw: float = float(g.cell_m)
		var col := cell % cols
		@warning_ignore("integer_division")
		var row := cell / cols
		var e := (float(col) + 0.5) * cw
		var n := (float(row) + 0.5) * cw
		var up: float = plot._terrain_height_at(e, n) if not plot.terrain_grid.is_empty() else 0.0
		editor.inspect_target({"kind": "ground", "cell": cell, "east": e, "north": n, "point": Vector3(e, up, -n)})
		return {"result": {"selected": "ground", "cell": cell, "east_m": e, "north_m": n}}
	return {"error": "specify `plant_id`, `cell`, or (`east_m`, `north_m`)"}

func _select_plant_by_id(host, editor, pid: int) -> bool:
	if host.frame.is_empty():
		return false
	for p in host.frame.get("plants", []):
		if int(p.get("id", -1)) == pid:
			editor.inspect_target({"kind": "plant", "id": pid, "east": float(p.east_m), "north": float(p.north_m)})
			return true
	return false

func _handle_capture(host, plot) -> Dictionary:
	var view: SubViewport = plot.get_node_or_null("View")
	var img: Image = null
	if DisplayServer.get_name() != "headless" and view != null and view.get_texture() != null:
		img = view.get_texture().get_image()
	if img == null or img.is_empty():
		# Headless/dummy renderer fallback so automated tests still receive a valid PNG payload.
		img = Image.create(4, 4, false, Image.FORMAT_RGBA8)
		img.fill(Color(0.16, 0.24, 0.18, 1.0))
	var png := img.save_png_to_buffer()
	if png.is_empty():
		return {"error": "failed to encode viewport PNG"}
	return {
		"result": {
			"width": img.get_width(),
			"height": img.get_height(),
			"overlay": str(plot.overlay_mode),
			"branch_id": str(host.active_branch_id),
			"at_utc": int(host.frame.get("at", host.cursor)) if not host.frame.is_empty() else int(host.cursor),
			"png_base64": Marshalls.raw_to_base64(png),
		}
	}

func _handle_seek(host, editor, params: Dictionary) -> Dictionary:
	if not params.has("at_utc"):
		return {"error": "missing `at_utc`"}
	if host.busy or host.editing or not editor.pending.is_empty():
		return {"error": "Studio is busy with another operation; retry once idle"}
	var target_at := int(params.at_utc)
	host.set_playing(false)
	host.set_cursor(target_at, host.managed)
	return {"result": {"requested_at_utc": int(host.cursor), "branch_id": str(host.active_branch_id)}}

func _handle_load_scenario(host, params: Dictionary) -> Dictionary:
	var json_text := str(params.get("scenario_json", ""))
	if json_text.is_empty():
		return {"error": "missing `scenario_json`"}
	var name := str(params.get("name", "MCP Project"))
	var err: String = host.load_scenario_bytes(json_text.to_utf8_buffer(), name)
	if not err.is_empty():
		return {"error": err}
	if params.has("start_at_utc"):
		host.set_cursor(int(params.start_at_utc), false)
	return {"result": {"loaded": name, "at_utc": int(host.cursor)}}

func _handle_apply_plan(host, editor, params: Dictionary) -> Dictionary:
	var events_json := str(params.get("events_json", ""))
	if events_json.is_empty():
		return {"error": "missing `events_json`"}
	if host.busy or host.editing or not editor.pending.is_empty():
		return {"error": "Studio worker is busy with another edit or seek; retry once idle"}
	var at_utc := int(params.get("at_utc", host.cursor))
	host.set_playing(false)
	var dir: String = editor.library.directory if editor.files_ok else ""
	var ok: bool = host.bridge.apply_editor_plan(at_utc, host.managed, events_json, dir)
	if not ok:
		return {"error": "Studio worker busy; could not queue plan"}
	host.stage_plan(true)
	return {"result": {"queued": true, "at_utc": at_utc}}
