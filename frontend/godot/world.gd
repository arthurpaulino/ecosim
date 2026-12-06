extends Control
## The studio scene owns its simulation session, playback state, and requested timeline cursor.
const EditorTheme = preload("res://editor_theme.gd")
const ProjectBuilder = preload("res://project_builder.gd")
const Settings = preload("res://studio_settings.gd")

static var pending_launch: Dictionary = {}

var bridge := GardenBridge.new()
var layout := {}
var frame := {}
var cursor: int
var managed := false
var active_branch_id := "baseline"
var branches_state: Dictionary = {}
var busy := false
var editing := false
var playing := false
var elapsed := 0.0
var advance_seconds: int
var seeking := false
var playback_tick := false
var selected_id := -1
var terrain: Node3D
var world_tools
var active_preset := "meadow"
var active_label := "Restoration Meadow"
var active_project_path := ""
var active_source_bytes := PackedByteArray()
var reading_sightline := false
var reading_analysis := false
var force_mcp_bridge := false
var error_card: PanelContainer
var error_message: Label

func _ready() -> void:
	Settings.apply_startup(get_tree())
	theme = EditorTheme.create()
	_setup_error_card()
	var raw_args := OS.get_cmdline_user_args()
	var args := PackedStringArray()
	for a in raw_args:
		if a == "--mcp-bridge":
			force_mcp_bridge = true
		else:
			args.append(a)
	var launch := pending_launch.duplicate()
	pending_launch = {}
	var options := {}
	var error := ""
	var use_meadow_camera := false
	if not args.is_empty():
		if args.size() % 2 or args[0] not in ["--scenario", "--archive"]:
			startup_error("Expected --scenario FILE or --archive FILE.")
			return
		for i in range(2, args.size(), 2):
			if args[i] not in ["--reference-archive", "--terrain"] or options.has(args[i]):
				startup_error("Unsupported or repeated studio option " + args[i])
				return
			options[args[i]] = args[i + 1]
		if args[0] == "--archive":
			error = bridge.configure_archive_pair(options["--reference-archive"], args[1]) if options.has("--reference-archive") else bridge.configure_archive(args[1])
			busy = error.is_empty()
			editing = busy
			active_preset = ""
			active_label = args[1].get_file()
			active_project_path = args[1]
			active_source_bytes = PackedByteArray()
		else:
			if options.has("--reference-archive"):
				startup_error("A reference archive requires a managed archive.")
				return
			var file := FileAccess.open(args[1], FileAccess.READ)
			if file == null or file.get_length() > 32 * 1024 * 1024:
				startup_error("Cannot open scenario or input exceeds 32 MiB.")
				return
			var bytes := file.get_buffer(file.get_length())
			error = bridge.configure(bytes)
			active_preset = ""
			active_label = args[1].get_file()
			active_project_path = args[1]
			active_source_bytes = bytes
	elif not launch.is_empty():
		var kind := str(launch.get("kind", ""))
		match kind:
			"preset":
				var preset_id := str(launch.get("preset", "meadow"))
				error = bridge.configure_preset(preset_id)
				active_preset = preset_id
				active_label = str(launch.get("label", preset_id))
				active_project_path = ""
				active_source_bytes = bridge.preset_json(preset_id)
				use_meadow_camera = (preset_id == "meadow")
			"bytes":
				var bytes: PackedByteArray = launch.get("bytes", PackedByteArray())
				error = bridge.configure(bytes)
				active_preset = str(launch.get("preset", ""))
				active_label = str(launch.get("label", "Untitled Project"))
				active_project_path = str(launch.get("path", ""))
				active_source_bytes = bytes
			"path":
				var path := str(launch.get("path", ""))
				if path.to_lower().ends_with(".archive"):
					error = bridge.configure_archive(path)
					busy = error.is_empty()
					editing = busy
					active_preset = ""
					active_label = path.get_file()
					active_project_path = path
					active_source_bytes = PackedByteArray()
				else:
					var file := FileAccess.open(path, FileAccess.READ)
					if file == null or file.get_length() > 32 * 1024 * 1024:
						startup_error("Cannot open scenario or input exceeds 32 MiB.")
						return
					var bytes := file.get_buffer(file.get_length())
					error = bridge.configure(bytes)
					active_preset = ""
					active_label = path.get_file()
					active_project_path = path
					active_source_bytes = bytes
			_:
				error = bridge.configure_preset("meadow")
				active_preset = "meadow"
				active_label = "Restoration Meadow"
				active_project_path = ""
				active_source_bytes = bridge.preset_json("meadow")
				use_meadow_camera = true
	else:
		error = bridge.configure_preset("meadow")
		active_preset = "meadow"
		active_label = "Restoration Meadow"
		active_project_path = ""
		active_source_bytes = bridge.preset_json("meadow")
		use_meadow_camera = true
	if not error.is_empty():
		startup_error(error)
		return
	layout = bridge.layout()
	if args.is_empty() and not launch.is_empty():
		_record_active_recent()
	%Plot3D.detail_entry_ratio = 0.012
	%Plot3D.setup(layout)
	Settings.apply_to_plot(%Plot3D)
	%Plot3D.animate_rain = playing
	if options.has("--terrain"):
		terrain = preload("res://site_terrain.gd").new()
		error = terrain.configure(options["--terrain"], layout.terrain)
		if not error.is_empty():
			terrain.free()
			startup_error(error)
			return
		%Plot3D.get_node("View").add_child(terrain)
		%Plot3D.camera.far = maxf(%Plot3D.camera.far, 3.0 * terrain.layout.tile_cells * terrain.layout.spacing_m)
	cursor = layout.start
	if not editing and int(layout.get("step", 3600)) <= 43200 and cursor + 43200 < layout.end_exclusive:
		set_cursor(cursor + 43200, false)
	if use_meadow_camera:
		%Plot3D.orbit_pivot = Vector3(23, 0, -19)
		%Plot3D.orbit_distance = 22.0
		%Plot3D.orbit_distance_target = 22.0
		%Plot3D.orbit_yaw = 0.56
		%Plot3D.orbit_pitch = -0.34
		%Plot3D._update_orbit_camera(false)
	world_tools = preload("res://studio_editor.gd").new()
	add_child(world_tools)
	world_tools.setup(self)

func _setup_error_card() -> void:
	error_card = PanelContainer.new()
	error_card.add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	error_card.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	error_card.grow_horizontal = Control.GROW_DIRECTION_BOTH
	error_card.grow_vertical = Control.GROW_DIRECTION_BOTH
	error_card.custom_minimum_size = Vector2(420, 0)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 10)
	error_card.add_child(col)
	var title := Label.new()
	title.text = "Unable to open scenario"
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
	title.add_theme_color_override("font_color", EditorTheme.DANGER)
	col.add_child(title)
	error_message = Label.new()
	error_message.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	error_message.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	col.add_child(error_message)
	var actions := HBoxContainer.new()
	actions.add_theme_constant_override("separation", 8)
	col.add_child(actions)
	var retry := Button.new()
	retry.focus_mode = Control.FOCUS_NONE
	retry.text = "Load Default Meadow"
	EditorTheme.style_button(retry, "primary")
	retry.pressed.connect(func():
		var err := load_preset("meadow")
		if err.is_empty():
			error_card.hide()
			set_process(true)
			if world_tools == null:
				world_tools = preload("res://studio_editor.gd").new()
				add_child(world_tools)
				world_tools.setup(self)
			else:
				world_tools.show()
	)
	var back_btn := Button.new()
	back_btn.focus_mode = Control.FOCUS_NONE
	back_btn.text = "Return to Start Screen"
	EditorTheme.style_button(back_btn, "secondary")
	back_btn.pressed.connect(return_to_start_screen)
	actions.add_child(back_btn)
	actions.add_child(retry)
	error_card.hide()
	add_child(error_card)

func startup_error(message: String) -> void:
	if world_tools != null:
		world_tools.hide()
	if error_message != null:
		error_message.text = message
	if error_card != null:
		error_card.show()
	Input.mouse_mode = Input.MOUSE_MODE_VISIBLE
	set_process(false)
	push_warning(message)

func is_unbounded() -> bool:
	return bool(layout.get("unbounded", false))

func set_cursor(at: int, branch: bool) -> void:
	playback_tick = false
	var next_at := maxi(at, int(layout.start)) if is_unbounded() else clampi(at, int(layout.start), int(layout.end_exclusive))
	if seeking and (cursor != next_at or managed != branch):
		bridge.cancel_seek()
		seeking = false
	cursor = next_at
	managed = branch

func can_navigate() -> bool:
	return not frame.is_empty() and (playback_tick or (not busy and frame.at == cursor and frame.managed == managed))

func can_advance() -> bool:
	return can_navigate() and advance_seconds > 0 and (is_unbounded() or frame.at < layout.end_exclusive)

func can_rewind() -> bool:
	return can_navigate() and advance_seconds > 0 and frame.at > layout.start

func advance_time() -> void:
	if can_advance():
		set_playing(false)
		var next_at := cursor + advance_seconds
		if not is_unbounded():
			next_at = clampi(next_at, int(layout.start), int(layout.end_exclusive))
		if _has_parallel_branches():
			run_parallel_to(next_at, 0)
		else:
			set_cursor(next_at, managed)

func _has_parallel_branches() -> bool:
	var list: Array = branches_state.get("branches", [])
	return list.size() > 1

func run_parallel_to(target_at: int, chunk_seconds := -1) -> bool:
	if busy or frame.is_empty():
		return false
	var clamped := maxi(target_at, int(layout.start)) if is_unbounded() else clampi(target_at, int(layout.start), int(layout.end_exclusive))
	var step_s := maxi(1, int(layout.get("step", 3600)))
	var chunk := chunk_seconds
	if chunk < 0:
		var span := maxi(0, clamped - int(frame.at))
		chunk = maxi(step_s, int(span / 10)) if span > step_s * 12 else 0
	if bridge.advance_parallel(clamped, chunk):
		editing = true
		busy = true
		seeking = true
		return true
	return false

func fork_branch(source_id: String, at: int, branch_name := "", directory := "") -> bool:
	if busy or frame.is_empty():
		return false
	set_playing(false)
	if bridge.fork_branch(source_id, at, branch_name, directory):
		editing = true
		busy = true
		return true
	return false

func switch_branch(branch_id: String, at: int) -> bool:
	if busy or frame.is_empty():
		return false
	set_playing(false)
	var target_at := int(frame.at) if at < 0 else at
	target_at = maxi(target_at, int(layout.start)) if is_unbounded() else clampi(target_at, int(layout.start), int(layout.end_exclusive))
	if bridge.switch_branch(branch_id, target_at):
		editing = true
		busy = true
		return true
	return false

func set_branch_paused(branch_id: String, paused: bool) -> bool:
	if frame.is_empty():
		return false
	return bridge.set_branch_paused(branch_id, paused, int(frame.at))

func rename_branch(branch_id: String, new_name: String) -> bool:
	if frame.is_empty():
		return false
	return bridge.rename_branch(branch_id, new_name, int(frame.at))

func delete_branch(branch_id: String, delete_subtree: bool) -> bool:
	if busy or frame.is_empty():
		return false
	set_playing(false)
	if bridge.delete_branch(branch_id, delete_subtree, int(frame.at)):
		editing = true
		busy = true
		return true
	return false

func step_backward() -> void:
	if can_rewind():
		set_playing(false)
		set_cursor(frame.at - advance_seconds, managed)

func pause_at_frame() -> void:
	set_playing(false)
	if playback_tick:
		set_cursor(frame.at, frame.managed)

func toggle_playback() -> void:
	if playing:
		pause_at_frame()
	elif can_advance():
		set_playing(true)

func set_playing(value: bool) -> void:
	playing = value
	%Plot3D.animate_rain = value
	elapsed = 0.0

func can_edit() -> bool:
	return not busy and not frame.is_empty() and frame.at == cursor and frame.managed == managed and (is_unbounded() or cursor < layout.end_exclusive)

func stage_plan(queued: bool) -> void:
	editing = queued
	busy = queued

func load_preset(kind: String) -> String:
	var error := ""
	var starter_bytes := ProjectBuilder.build_starter_bytes(kind)
	if not starter_bytes.is_empty():
		var label := kind
		for site in ProjectBuilder.EXAMPLE_SITES:
			if str(site.id) == kind:
				label = str(site.title)
				break
		return load_scenario_bytes(starter_bytes, label, "", kind)
	error = bridge.configure_preset(kind)
	if not error.is_empty():
		return error
	active_preset = kind
	active_project_path = ""
	active_source_bytes = bridge.preset_json(kind)
	match kind:
		"meadow":
			active_label = "Restoration Meadow"
		_:
			active_label = kind
	_reinitialize_session()
	_record_active_recent()
	return ""

func load_scenario_bytes(bytes: PackedByteArray, display_name: String, file_path := "", preset_id := "") -> String:
	var error := bridge.configure(bytes)
	if not error.is_empty():
		return error
	active_preset = preset_id
	active_label = display_name if not display_name.is_empty() else "Untitled Project"
	active_project_path = file_path
	active_source_bytes = bytes
	_reinitialize_session()
	_record_active_recent()
	return ""

func load_scenario_path(path: String, preset_id := "", display_name := "") -> String:
	if path.to_lower().ends_with(".archive"):
		return load_archive_path(path)
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null or file.get_length() > 32 * 1024 * 1024:
		return "Cannot open scenario or input exceeds 32 MiB."
	var bytes := file.get_buffer(file.get_length())
	var error := bridge.configure(bytes)
	if not error.is_empty():
		return error
	active_preset = preset_id
	active_label = display_name if not display_name.is_empty() else path.get_file()
	active_project_path = path
	active_source_bytes = bytes
	_reinitialize_session()
	_record_active_recent()
	return ""

func load_archive_path(path: String) -> String:
	var error := bridge.configure_archive(path)
	if not error.is_empty():
		return error
	active_preset = ""
	active_label = path.get_file()
	active_project_path = path
	active_source_bytes = PackedByteArray()
	_reinitialize_session(true)
	_record_active_recent()
	return ""

func save_scenario_json(path: String) -> String:
	if active_source_bytes.is_empty():
		return "Current session was loaded from an archive; save as an EcoSim .archive instead."
	var out_path := path if path.to_lower().ends_with(".json") else path + ".json"
	var f := FileAccess.open(out_path, FileAccess.WRITE)
	if f == null:
		return "Could not write project scenario to " + out_path
	f.store_buffer(active_source_bytes)
	f.close()
	active_project_path = out_path
	active_label = out_path.get_file()
	_record_active_recent()
	if world_tools != null and world_tools.studio_bar != null:
		world_tools.studio_bar.set_project_title(active_label, active_project_path)
	return ""

func _record_active_recent() -> void:
	var meta := ProjectBuilder.describe_layout(layout, active_preset)
	if not active_project_path.is_empty():
		var kind := "archive" if active_project_path.to_lower().ends_with(".archive") else "json"
		ProjectBuilder.record_recent(active_project_path, active_label, kind, meta)
	elif not active_preset.is_empty():
		ProjectBuilder.record_recent_template(active_preset, active_label, meta)

func return_to_start_screen() -> void:
	set_playing(false)
	Input.mouse_mode = Input.MOUSE_MODE_VISIBLE
	pending_launch = {}
	get_tree().change_scene_to_file("res://start_screen.tscn")

func _reinitialize_session(loading_archive := false) -> void:
	set_playing(false)
	seeking = false
	editing = loading_archive
	busy = loading_archive
	reading_sightline = false
	reading_analysis = false
	selected_id = -1
	frame = {}
	managed = false
	active_branch_id = "baseline"
	branches_state = {}
	layout = bridge.layout()
	var prev_ov: String = %Plot3D.overlay_mode
	%Plot3D.setup(layout)
	Settings.apply_to_plot(%Plot3D)
	%Plot3D.overlay_mode = prev_ov if %Plot3D.is_valid_overlay_mode(prev_ov) else "natural"
	cursor = layout.start
	if not loading_archive and int(layout.get("step", 3600)) <= 43200 and cursor + 43200 < layout.end_exclusive:
		set_cursor(cursor + 43200, false)
	if world_tools != null and world_tools.has_method("on_session_reloaded"):
		world_tools.on_session_reloaded()

func _process(delta: float) -> void:
	if playing and not frame.is_empty():
		elapsed += delta
	if terrain != null:
		var eye: Vector3 = %Plot3D.camera.position
		terrain.update_window(eye.x, -eye.z)
	var reply := bridge.poll_frame()
	if not reply.is_empty():
		if reply.has("target_visibility"):
			reading_sightline = false
			world_tools.completed(reply)
			return
		if reply.has("analysis_kind"):
			reading_analysis = false
			world_tools.completed(reply)
			return
		if reply.has("branches_snapshot"):
			var parsed_b: Variant = JSON.parse_string(str(reply.branches_snapshot))
			if typeof(parsed_b) == TYPE_DICTIONARY:
				branches_state = parsed_b
				if world_tools != null and world_tools.has_method("on_branches_updated"):
					world_tools.on_branches_updated(branches_state)
			return
		busy = false
		seeking = false
		var edited := editing
		editing = false
		world_tools.completed(reply)
		if reply.has("error"):
			if frame.is_empty():
				startup_error(reply.error)
				return
			set_playing(false)
			set_cursor(frame.at, frame.managed)
			world_tools.notice(reply.error, "error")
		elif not reply.has("cancelled"):
			if reply.has("branches_json"):
				var parsed_f: Variant = JSON.parse_string(str(reply.branches_json))
				if typeof(parsed_f) == TYPE_DICTIONARY:
					branches_state = parsed_f
			if reply.has("branch_id"):
				active_branch_id = str(reply.branch_id)
			if edited:
				set_cursor(reply.at, reply.managed)
			if reply.at == cursor and reply.managed == managed:
				frame = reply
				playback_tick = false
				%Plot3D.apply_overlay(frame)
				%Plot3D.present(frame, selected_id)
				if world_tools != null and world_tools.has_method("on_branches_updated") and not branches_state.is_empty():
					world_tools.on_branches_updated(branches_state)
	if busy:
		return
	if frame.is_empty() or frame.at != cursor or frame.managed != managed:
		seeking = bridge.request_frame(cursor, managed)
		busy = seeking
		return
	if playing:
		if not is_unbounded() and cursor == layout.end_exclusive:
			set_playing(false)
		elif elapsed >= 1.0:
			var next_at := cursor + advance_seconds
			if not is_unbounded():
				next_at = clampi(next_at, int(layout.start), int(layout.end_exclusive))
			elapsed = fmod(elapsed, 1.0)
			if _has_parallel_branches():
				if run_parallel_to(next_at, 0):
					playback_tick = true
			else:
				set_cursor(next_at, managed)
				playback_tick = true
