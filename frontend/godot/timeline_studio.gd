extends PanelContainer
## Unified Scenario Timeline & Parallel Branch Studio (toggle with T).
## Merges zoomable multi-lane DAG navigation, per-branch pause/fork/rename/delete,
## synchronized parallel stepping, Step interval & UTC jump controls, Checkpoints,
## and a live multi-branch KPI comparison strip in fixed Split or Expanded geometry.

signal seek_requested(at: int)
signal branch_switch_requested(branch_id: String, at: int)
signal fork_requested(source_id: String, at: int, name: String)
signal pause_toggled(branch_id: String, paused: bool)
signal rename_requested(branch_id: String, new_name: String)
signal delete_requested(branch_id: String, delete_subtree: bool)
signal run_horizon_requested(target_at: int)
signal save_checkpoint_requested(title: String)
signal recall_checkpoint_requested(manifest: String, at: int)
signal manage_checkpoint_requested(id: String)
signal save_archive_requested(branch_id: String)
signal compare_requested
signal close_requested
signal mode_changed

const EditorTheme = preload("res://editor_theme.gd")

const LANE_H := 32.0
const HEADER_W := 214.0
const RULER_H := 22.0
const CANVAS_PAD_L := 16.0
const CANVAS_PAD_R := 24.0

class RulerCanvas extends Control:
	var studio

	func _init() -> void:
		custom_minimum_size = Vector2(180, RULER_H)
		size_flags_horizontal = Control.SIZE_EXPAND_FILL
		mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
		clip_contents = true

	func _draw() -> void:
		if studio != null:
			studio._draw_ruler(self)

	func _gui_input(event: InputEvent) -> void:
		if studio != null:
			studio._ruler_input(event, self)

class DagCanvas extends Control:
	var studio

	func _init() -> void:
		custom_minimum_size = Vector2(180, 120)
		size_flags_horizontal = Control.SIZE_EXPAND_FILL
		mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
		clip_contents = true

	func _draw() -> void:
		if studio != null:
			studio._draw_dag(self)

	func _gui_input(event: InputEvent) -> void:
		if studio != null:
			studio._dag_input(event, self)

var world
var layout: Dictionary = {}
var library
var time_bar_ref

var expanded_mode := false
var view_start := 0.0
var view_end := 86400.0
var _auto_fit := true
var _panning := false
var _scrubbing := false
var _pan_anchor_x := 0.0
var _pan_anchor_start := 0.0
var _right_pressed := false
var _right_press_pos := Vector2.ZERO
var _right_press_lane := -1
var _hover_pos := Vector2(-1, -1)
var _hover_lane := -1
var _last_draw_key := ""

# Tree & milestone state
var branches_state: Dictionary = {}
var ordered_lanes: Array = [] # Array of { branch: Dict, depth: int, parent_row: int }
var markers: Array[String] = []
var active_branch_id := "baseline"
var active_manifest := ""
var reference_manifest := ""
var observed := 0
var tip := 0
var cycled_climatology := false
var _last_ephemeral_tip := -1
var _last_tree_sig := ""

# Exposed controls (clean API for studio_editor & headless tests)
var branch_count_label := Label.new()
var fork_btn := Button.new()
var add := Button.new() # + Checkpoint
var list := MenuButton.new() # Checkpoints ▾
var run_all_btn := Button.new()
var pause_all_btn := Button.new()
var horizon_box := HBoxContainer.new()
var expand_btn := Button.new()

var target := LineEdit.new()
var go := Button.new()
var feedback := Label.new()
var span_label := Label.new()
var date_pattern := RegEx.new()

var ruler_canvas := RulerCanvas.new()
var lane_scroll := ScrollContainer.new()
var lane_headers := VBoxContainer.new()
var dag_canvas := DagCanvas.new()
var compare_strip := HBoxContainer.new()

# Dialogs
var dialog := ConfirmationDialog.new() # Checkpoint naming
var title_field := LineEdit.new()
var branch_menu := PopupMenu.new()
var _menu_branch_id := ""
var rename_branch_dialog := ConfirmationDialog.new()
var rename_branch_field := LineEdit.new()
var _renaming_branch_id := ""
var delete_branch_dialog := ConfirmationDialog.new()
var _deleting_branch_id := ""
var _deleting_has_children := false
var _delete_subtree_btn: Button

func setup(scene, scenario: Dictionary, records, pill) -> void:
	world = scene
	layout = scenario
	library = records
	time_bar_ref = pill
	date_pattern.compile("^(\\d{4})-(\\d{2})-(\\d{2})(?:[ T](\\d{2}):(\\d{2})(?::(\\d{2}))?)?$")

	add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	clip_contents = true
	mouse_filter = Control.MOUSE_FILTER_STOP
	ruler_canvas.studio = self
	dag_canvas.studio = self

	var root := VBoxContainer.new()
	root.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	root.size_flags_vertical = Control.SIZE_EXPAND_FILL
	root.add_theme_constant_override("separation", 6)
	add_child(root)

	# --- Row 1: Title, Branch & Parallel Run Controls ---
	var row1 := HBoxContainer.new()
	row1.add_theme_constant_override("separation", 6)
	root.add_child(row1)

	var title := Label.new()
	title.text = "TIMELINE"
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	title.add_theme_color_override("font_color", EditorTheme.ACCENT)
	row1.add_child(title)

	var count_badge := PanelContainer.new()
	count_badge.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	count_badge.add_theme_stylebox_override("panel", EditorTheme.badge_surface("accent"))
	branch_count_label.text = "1 branch"
	branch_count_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	branch_count_label.add_theme_color_override("font_color", EditorTheme.ACCENT)
	EditorTheme.apply_tnum(branch_count_label)
	count_badge.add_child(branch_count_label)
	row1.add_child(count_badge)

	fork_btn.focus_mode = Control.FOCUS_NONE
	fork_btn.text = "+ Fork"
	fork_btn.tooltip_text = "Fork a parallel branch from the active branch at the current playhead"
	EditorTheme.style_button(fork_btn, "primary")
	fork_btn.pressed.connect(func(): fork_requested.emit(active_branch_id, observed, ""))
	row1.add_child(fork_btn)

	add.focus_mode = Control.FOCUS_NONE
	add.text = "+ Checkpoint"
	add.tooltip_text = "Pin a named checkpoint at the current date and branch"
	EditorTheme.style_button(add, "pill")
	add.pressed.connect(start_naming)
	row1.add_child(add)

	list.focus_mode = Control.FOCUS_NONE
	list.text = "Checkpoints ▾"
	list.flat = false
	EditorTheme.style_button(list, "pill")
	list.get_popup().id_pressed.connect(func(i: int):
		var popup := list.get_popup()
		var item_idx := popup.get_item_index(i)
		if item_idx >= 0:
			var meta: Variant = popup.get_item_metadata(item_idx)
			if meta is Dictionary:
				_activate_milestone(meta, false)
	)
	row1.add_child(list)

	row1.add_child(VSeparator.new())

	run_all_btn.focus_mode = Control.FOCUS_NONE
	run_all_btn.text = "Run All"
	run_all_btn.tooltip_text = "Play or pause synchronized parallel simulation across all unpaused branches (P)"
	EditorTheme.style_button(run_all_btn, "pill")
	run_all_btn.pressed.connect(func(): world.toggle_playback())
	row1.add_child(run_all_btn)

	pause_all_btn.focus_mode = Control.FOCUS_NONE
	pause_all_btn.text = "Pause All"
	pause_all_btn.tooltip_text = "Pause or resume every branch lane"
	EditorTheme.style_button(pause_all_btn, "chip")
	pause_all_btn.pressed.connect(_toggle_pause_all)
	row1.add_child(pause_all_btn)

	horizon_box.add_theme_constant_override("separation", 3)
	row1.add_child(horizon_box)

	var r1_sp := Control.new()
	r1_sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row1.add_child(r1_sp)

	expand_btn.focus_mode = Control.FOCUS_NONE
	expand_btn.text = "Expand"
	expand_btn.tooltip_text = "Toggle between Split view (live 3D above) and Full Focused Timeline window"
	EditorTheme.style_button(expand_btn, "pill")
	expand_btn.pressed.connect(func(): set_expanded_mode(not expanded_mode))
	row1.add_child(expand_btn)

	var close_btn := Button.new()
	close_btn.focus_mode = Control.FOCUS_NONE
	close_btn.text = "×"
	close_btn.tooltip_text = "Close Timeline Studio (T / Esc)"
	EditorTheme.style_button(close_btn, "ghost")
	close_btn.pressed.connect(func(): close_requested.emit())
	row1.add_child(close_btn)

	# --- Row 2: UTC Jump & Timeline Zoom Bar ---
	var row2 := HBoxContainer.new()
	row2.add_theme_constant_override("separation", 6)
	root.add_child(row2)

	var utc_lbl := Label.new()
	utc_lbl.text = "UTC"
	utc_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	utc_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	row2.add_child(utc_lbl)

	target.custom_minimum_size = Vector2(142, 26)
	target.placeholder_text = "YYYY-MM-DD HH:MM"
	target.tooltip_text = "Jump to a specific UTC date (optional HH:MM[:SS])"
	EditorTheme.apply_tnum(target)
	row2.add_child(target)

	go.focus_mode = Control.FOCUS_NONE
	go.text = "Go"
	EditorTheme.style_button(go, "secondary")
	go.pressed.connect(jump_to_target)
	target.text_submitted.connect(func(_t): jump_to_target())
	row2.add_child(go)

	feedback.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	feedback.add_theme_color_override("font_color", EditorTheme.WARN)
	feedback.hide()
	row2.add_child(feedback)

	var r2_sp := Control.new()
	r2_sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row2.add_child(r2_sp)

	span_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	span_label.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	EditorTheme.apply_tnum(span_label)
	row2.add_child(span_label)

	for zspec in [
		["−", "Zoom out timeline", func(): zoom_by(1.4)],
		["Fit", "Fit all branches & history in view", func(): fit_all()],
		["Tip", "Jump to furthest simulated present", func(): jump_to_tip()],
		["+", "Zoom in timeline", func(): zoom_by(0.7)],
	]:
		var zb := Button.new()
		zb.focus_mode = Control.FOCUS_NONE
		zb.text = zspec[0]
		zb.tooltip_text = zspec[1]
		EditorTheme.style_button(zb, "chip")
		zb.pressed.connect(zspec[2])
		row2.add_child(zb)

	root.add_child(HSeparator.new())

	# --- Header Row above Lanes: Left "BRANCHES" + Right Adaptive Calendar Ruler ---
	var header_strip := HBoxContainer.new()
	header_strip.add_theme_constant_override("separation", 0)
	root.add_child(header_strip)

	var left_hdr := Label.new()
	left_hdr.text = "BRANCHES · RIGHT-CLICK TO EDIT"
	left_hdr.custom_minimum_size = Vector2(HEADER_W, RULER_H)
	left_hdr.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	left_hdr.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	left_hdr.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	header_strip.add_child(left_hdr)
	header_strip.add_child(ruler_canvas)

	# --- Scrollable Synchronized Multi-Lane Track Area ---
	lane_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	lane_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	lane_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	lane_scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_AUTO
	root.add_child(lane_scroll)

	var lanes_hbox := HBoxContainer.new()
	lanes_hbox.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	lanes_hbox.add_theme_constant_override("separation", 0)
	lane_scroll.add_child(lanes_hbox)

	lane_headers.custom_minimum_size.x = HEADER_W
	lane_headers.add_theme_constant_override("separation", 0)
	lanes_hbox.add_child(lane_headers)
	lanes_hbox.add_child(dag_canvas)

	root.add_child(HSeparator.new())

	# --- Bottom Live Multi-Branch KPI Comparison Strip ---
	var bottom_row := HBoxContainer.new()
	bottom_row.add_theme_constant_override("separation", 8)
	root.add_child(bottom_row)

	var cmp_scroll := ScrollContainer.new()
	cmp_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	cmp_scroll.custom_minimum_size.y = 26
	cmp_scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	cmp_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	bottom_row.add_child(cmp_scroll)

	compare_strip.add_theme_constant_override("separation", 10)
	compare_strip.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	cmp_scroll.add_child(compare_strip)

	# --- Dialogs & Menus ---
	add_child(dialog)
	dialog.title = "Save checkpoint"
	dialog.ok_button_text = "Save"
	dialog.register_text_enter(title_field)
	dialog.add_child(title_field)
	title_field.max_length = 100
	title_field.custom_minimum_size.x = 280
	dialog.confirmed.connect(func(): save_checkpoint_requested.emit(title_field.text.strip_edges()))

	add_child(branch_menu)
	branch_menu.id_pressed.connect(_on_branch_menu_selected)

	add_child(rename_branch_dialog)
	rename_branch_dialog.title = "Rename Branch"
	rename_branch_dialog.ok_button_text = "Rename"
	rename_branch_dialog.register_text_enter(rename_branch_field)
	rename_branch_dialog.add_child(rename_branch_field)
	rename_branch_field.max_length = 64
	rename_branch_field.custom_minimum_size.x = 260
	rename_branch_dialog.confirmed.connect(func():
		var next_name := rename_branch_field.text.strip_edges()
		if not next_name.is_empty() and not _renaming_branch_id.is_empty():
			rename_requested.emit(_renaming_branch_id, next_name)
	)

	add_child(delete_branch_dialog)
	delete_branch_dialog.title = "Delete Branch"
	delete_branch_dialog.ok_button_text = "Delete Branch"
	_delete_subtree_btn = delete_branch_dialog.add_button("Delete Branch & Children", false, "delete_subtree")
	delete_branch_dialog.confirmed.connect(func():
		if not _deleting_branch_id.is_empty():
			delete_requested.emit(_deleting_branch_id, false)
	)
	delete_branch_dialog.custom_action.connect(func(action: StringName):
		if action == &"delete_subtree" and not _deleting_branch_id.is_empty():
			delete_branch_dialog.hide()
			delete_requested.emit(_deleting_branch_id, true)
	)

	library.changed.connect(refresh_markers)
	reconfigure(layout, library)
	hide()

func is_unbounded() -> bool:
	return bool(layout.get("unbounded", false))

func has_ephemeral_present() -> bool:
	return tip > observed

func set_expanded_mode(value: bool) -> void:
	expanded_mode = value
	expand_btn.text = "Split" if expanded_mode else "Expand"
	fit_to_parent()
	mode_changed.emit()

func fit_to_parent() -> void:
	var p := get_parent_control()
	if p == null or p.size.x <= 0.0 or p.size.y <= 0.0:
		return
	var vp := p.size
	if expanded_mode:
		var w := clampf(vp.x * 0.74, minf(vp.x - 40.0, 860.0), 1180.0)
		var h := clampf(vp.y * 0.62, 340.0, 620.0)
		custom_minimum_size = Vector2(w, h)
		size = Vector2(w, h)
		position = Vector2((vp.x - w) * 0.5, 44.0 + maxf(0.0, (vp.y - 108.0 - h) * 0.5))
	else:
		var w := clampf(vp.x * 0.58, minf(vp.x - 24.0, 820.0), 1020.0)
		var h := clampf(vp.y * 0.25, 214.0, 272.0)
		custom_minimum_size = Vector2(w, h)
		size = Vector2(w, h)
		position = Vector2((vp.x - w) * 0.5, vp.y - h - 46.0)
	ruler_canvas.queue_redraw()
	dag_canvas.queue_redraw()

func reconfigure(scenario: Dictionary, records) -> void:
	layout = scenario
	library = records
	observed = int(scenario.get("start", 0))
	tip = observed
	cycled_climatology = false
	active_branch_id = "baseline"
	active_manifest = ""
	reference_manifest = ""
	_last_tree_sig = ""
	_auto_fit = true
	branches_state = {}
	_rebuild_step_and_horizon_chips()
	var start_t := float(scenario.get("start", 0))
	var step_s := float(maxi(1, int(scenario.get("step", 3600))))
	var init_span := float(maxi(int(step_s * 24.0), int(scenario.get("end_exclusive", int(start_t) + 86400)) - int(start_t)))
	view_start = start_t
	view_end = start_t + init_span
	set_feedback("")
	refresh_markers()
	_update_span_label()

func _rebuild_step_and_horizon_chips() -> void:
	for c in horizon_box.get_children():
		horizon_box.remove_child(c)
		c.queue_free()
	var native_step: int = maxi(1, int(layout.get("step", 3600)))
	var h_lbl := Label.new()
	h_lbl.text = "Run:"
	h_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	h_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	horizon_box.add_child(h_lbl)
	var horizon_specs := (
		[["+5 y", 157680000], ["+15 y", 473040000], ["+30 y", 946080000], ["+50 y", 1576800000]]
		if native_step >= 31536000
		else [["+30 d", 2592000], ["+90 d", 7776000], ["+1 y", 31536000], ["+5 y", 157680000]]
	)
	for sp in horizon_specs:
		var chip := Button.new()
		chip.focus_mode = Control.FOCUS_NONE
		chip.text = sp[0]
		chip.tooltip_text = "Simulate all unpaused branches in parallel forward by %s" % sp[0]
		EditorTheme.style_button(chip, "chip")
		var secs: int = sp[1]
		chip.pressed.connect(func():
			run_horizon_requested.emit(observed + secs)
		)
		horizon_box.add_child(chip)

func set_feedback(msg: String) -> void:
	feedback.text = msg
	feedback.visible = not msg.is_empty()

func jump_to_target() -> void:
	var parsed := date_pattern.search(target.text.strip_edges())
	if parsed == null:
		set_feedback("Use YYYY-MM-DD [HH:MM].")
		return
	var fields := {}
	var names := ["year", "month", "day", "hour", "minute", "second"]
	for i in names.size():
		fields[names[i]] = parsed.get_string(i + 1).to_int()
	if fields.month < 1 or fields.month > 12 or fields.day < 1 or fields.day > 31 or fields.hour > 23 or fields.minute > 59 or fields.second > 59:
		set_feedback("Invalid UTC date.")
		return
	var first := fields.duplicate()
	first.day = 1
	var at := Time.get_unix_time_from_datetime_dict(first) + 86400 * (int(fields.day) - 1)
	var check := Time.get_datetime_dict_from_unix_time(at)
	for field in names:
		if check[field] != fields[field]:
			set_feedback("Invalid UTC date.")
			return
	if at < int(layout.get("start", 0)) or (not is_unbounded() and at > int(layout.get("end_exclusive", 0))):
		set_feedback("Date outside coverage.")
		return
	set_feedback("")
	target.release_focus()
	seek_requested.emit(at)

func start_naming() -> void:
	title_field.text = "Checkpoint " + Time.get_datetime_string_from_unix_time(observed, true).left(16)
	dialog.popup_centered()
	title_field.grab_focus()
	title_field.select_all()

func _toggle_pause_all() -> void:
	var all_paused := true
	for item in ordered_lanes:
		if not bool((item.branch as Dictionary).get("paused", false)):
			all_paused = false
			break
	pause_toggled.emit("__all__", not all_paused)

func update_branches(state_dict: Dictionary) -> void:
	if state_dict.is_empty():
		return
	branches_state = state_dict
	active_branch_id = str(state_dict.get("active_id", active_branch_id))
	_rebuild_ordered_lanes()
	var n := ordered_lanes.size()
	branch_count_label.text = "%d %s" % [n, "branch" if n == 1 else "branches"]
	var all_paused := n > 0
	for item in ordered_lanes:
		if not bool((item.branch as Dictionary).get("paused", false)):
			all_paused = false
			break
	pause_all_btn.text = "Resume All" if all_paused else "Pause All"
	if _auto_fit:
		fit_all(false)
	_rebuild_lane_headers()
	_rebuild_compare_strip()
	dag_canvas.custom_minimum_size.y = maxf(68.0, float(n) * LANE_H + 6.0)
	_last_draw_key = ""
	if visible:
		ruler_canvas.queue_redraw()
		dag_canvas.queue_redraw()

func update_frame(frame: Dictionary, ready: bool) -> void:
	add.disabled = not ready
	fork_btn.disabled = not ready
	var want_run_lbl := "Pause" if world.playing else "Run All"
	if run_all_btn.text != want_run_lbl:
		run_all_btn.text = want_run_lbl
	if frame.is_empty():
		return
	var next_tip: int = int(frame.get("tip", frame.at))
	var next_cycled: bool = bool(frame.get("cycled_climatology", false))
	if reference_manifest != str(frame.reference_manifest):
		reference_manifest = str(frame.reference_manifest)
		refresh_markers()
	observed = int(frame.at)
	tip = next_tip
	cycled_climatology = next_cycled
	active_manifest = str(frame.manifest)
	active_branch_id = str(frame.get("branch_id", active_branch_id))
	var expected_ephemeral := tip if has_ephemeral_present() else -1
	if expected_ephemeral != _last_ephemeral_tip:
		refresh_markers()
	if _auto_fit and (float(observed) > view_end or float(tip) > view_end):
		fit_all(false)
	var draw_key := "%d|%d|%s|%s" % [observed, tip, active_branch_id, active_manifest]
	if visible and draw_key != _last_draw_key:
		_last_draw_key = draw_key
		ruler_canvas.queue_redraw()
		dag_canvas.queue_redraw()

func _rebuild_ordered_lanes() -> void:
	ordered_lanes.clear()
	var raw_list: Array = branches_state.get("branches", [])
	if raw_list.is_empty():
		return
	var by_id: Dictionary = {}
	var children: Dictionary = {}
	var roots: Array = []
	for raw_b in raw_list:
		var b: Dictionary = raw_b
		var bid := str(b.get("id", ""))
		by_id[bid] = b
	for raw_b in raw_list:
		var b: Dictionary = raw_b
		var bid := str(b.get("id", ""))
		var pid := str(b.get("parent_id", ""))
		if pid.is_empty() or not by_id.has(pid):
			roots.append(bid)
		else:
			if not children.has(pid):
				children[pid] = []
			(children[pid] as Array).append(bid)
	for rid in roots:
		_append_branch_dfs(str(rid), 0, -1, by_id, children)

func _append_branch_dfs(bid: String, depth: int, parent_row: int, by_id: Dictionary, children: Dictionary) -> void:
	var row_idx := ordered_lanes.size()
	ordered_lanes.append({
		"branch": by_id[bid],
		"depth": depth,
		"parent_row": parent_row,
	})
	for cid in children.get(bid, []):
		_append_branch_dfs(str(cid), depth + 1, row_idx, by_id, children)

func _rebuild_lane_headers() -> void:
	var sig_parts: Array[String] = []
	for item in ordered_lanes:
		var b: Dictionary = item.branch
		sig_parts.append("%s|%s|%d|%d|%s|%d" % [
			str(b.get("id", "")),
			str(b.get("name", "")),
			int(b.get("tip", 0)),
			int(b.get("color_idx", 0)),
			str(b.get("paused", false)),
			1 if str(b.get("id", "")) == active_branch_id else 0,
		])
	var sig := ";".join(sig_parts)
	if sig == _last_tree_sig:
		return
	_last_tree_sig = sig

	for c in lane_headers.get_children():
		lane_headers.remove_child(c)
		c.queue_free()

	for item in ordered_lanes:
		var b: Dictionary = item.branch
		var depth := int(item.depth)
		var bid := str(b.get("id", ""))
		var bname := str(b.get("name", bid))
		var is_active := (bid == active_branch_id)
		var paused := bool(b.get("paused", false))
		var is_base := bool(b.get("is_baseline", false))
		var bcol := EditorTheme.branch_color(int(b.get("color_idx", 0)))
		var btip := int(b.get("tip", 0))

		var row_panel := PanelContainer.new()
		row_panel.custom_minimum_size = Vector2(HEADER_W, LANE_H)
		var fill := Color(bcol.r, bcol.g, bcol.b, 0.14) if is_active else Color(0.08, 0.14, 0.11, 0.35)
		var edge := Color(bcol.r, bcol.g, bcol.b, 0.55) if is_active else Color(0.72, 0.83, 0.69, 0.12)
		row_panel.add_theme_stylebox_override("panel", EditorTheme.surface(fill, edge, 6, 4, 2))
		row_panel.gui_input.connect(func(ev: InputEvent):
			if ev is InputEventMouseButton and ev.pressed and ev.button_index == MOUSE_BUTTON_RIGHT:
				_open_branch_menu_at(bid, is_base, get_viewport().get_mouse_position())
				row_panel.accept_event()
		)
		lane_headers.add_child(row_panel)

		var row := HBoxContainer.new()
		row.add_theme_constant_override("separation", 3)
		row_panel.add_child(row)

		if depth > 0:
			var indent := Control.new()
			indent.custom_minimum_size.x = float(mini(depth, 4) * 10)
			row.add_child(indent)

		var select_btn := Button.new()
		select_btn.focus_mode = Control.FOCUS_NONE
		select_btn.flat = true
		select_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		select_btn.alignment = HORIZONTAL_ALIGNMENT_LEFT
		select_btn.clip_text = true
		select_btn.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		var prefix := ("└ " if depth > 0 else "") + "● "
		var status_tag := " (paused)" if paused else ""
		select_btn.text = "%s%s%s" % [prefix, bname, status_tag]
		select_btn.tooltip_text = "%s\nSimulated to: %s UTC\nLeft-click to inspect · Right-click to rename, save, compare, or delete" % [
			bname, Time.get_datetime_string_from_unix_time(btip, true),
		]
		select_btn.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		select_btn.add_theme_color_override("font_color", bcol if is_active else (EditorTheme.TEXT_SUBTLE if paused else EditorTheme.TEXT_PRIMARY))
		select_btn.pressed.connect(func(): branch_switch_requested.emit(bid, observed))
		select_btn.gui_input.connect(func(ev: InputEvent):
			if ev is InputEventMouseButton and ev.pressed and ev.button_index == MOUSE_BUTTON_RIGHT:
				_open_branch_menu_at(bid, is_base, get_viewport().get_mouse_position())
				select_btn.accept_event()
		)
		row.add_child(select_btn)

		var pause_b := Button.new()
		pause_b.focus_mode = Control.FOCUS_NONE
		pause_b.custom_minimum_size = Vector2(24, 22)
		pause_b.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		pause_b.tooltip_text = "Resume this branch in parallel runs" if paused else "Pause this branch (freezes it during parallel runs)"
		pause_b.accessibility_name = "Resume branch" if paused else "Pause branch"
		EditorTheme.style_button(pause_b, "ghost")
		pause_b.draw.connect(func(): _draw_lane_pause_icon(pause_b, paused))
		pause_b.pressed.connect(func(): pause_toggled.emit(bid, not paused))
		row.add_child(pause_b)

		var fk_b := Button.new()
		fk_b.focus_mode = Control.FOCUS_NONE
		fk_b.custom_minimum_size = Vector2(24, 22)
		fk_b.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		fk_b.tooltip_text = "Fork a new child branch from %s at current playhead" % bname
		fk_b.accessibility_name = "Fork branch"
		EditorTheme.style_button(fk_b, "ghost")
		fk_b.draw.connect(func(): _draw_lane_fork_icon(fk_b))
		fk_b.pressed.connect(func(): fork_requested.emit(bid, observed, ""))
		row.add_child(fk_b)

func _draw_lane_pause_icon(btn: Button, is_paused: bool) -> void:
	var c := btn.size * 0.5
	var ink := btn.get_theme_color("font_disabled_color" if btn.disabled else "font_color")
	if is_paused:
		btn.draw_colored_polygon(PackedVector2Array([
			c + Vector2(-3.0, -4.8),
			c + Vector2(5.0, 0.0),
			c + Vector2(-3.0, 4.8),
		]), ink)
	else:
		btn.draw_rect(Rect2(c + Vector2(-4.0, -4.5), Vector2(2.6, 9.0)), ink)
		btn.draw_rect(Rect2(c + Vector2(1.4, -4.5), Vector2(2.6, 9.0)), ink)

func _draw_lane_fork_icon(btn: Button) -> void:
	var c := btn.size * 0.5
	var ink := btn.get_theme_color("font_disabled_color" if btn.disabled else "font_color")
	var base := c + Vector2(0.0, 4.5)
	var mid := c + Vector2(0.0, 0.2)
	var left_tip := c + Vector2(-3.6, -4.2)
	var right_tip := c + Vector2(3.6, -4.2)
	btn.draw_line(base, mid, ink, 1.6, true)
	btn.draw_line(mid, left_tip, ink, 1.6, true)
	btn.draw_line(mid, right_tip, ink, 1.6, true)
	btn.draw_circle(base, 1.5, ink)
	btn.draw_circle(left_tip, 1.5, ink)
	btn.draw_circle(right_tip, 1.5, ink)

func _open_branch_menu_at(bid: String, is_base: bool, screen_pos: Vector2) -> void:
	_menu_branch_id = bid
	branch_menu.clear()
	branch_menu.add_item("Rename Branch…", 0)
	branch_menu.set_item_disabled(0, is_base)
	branch_menu.add_item("Save Archive…", 1)
	if not is_base:
		branch_menu.add_item("Compare vs Baseline", 2)
	branch_menu.add_separator()
	branch_menu.add_item("Delete Branch…", 3)
	branch_menu.set_item_disabled(branch_menu.get_item_index(3), is_base)
	branch_menu.position = Vector2i(int(screen_pos.x), int(screen_pos.y))
	branch_menu.popup()

func _on_branch_menu_selected(id: int) -> void:
	if _menu_branch_id.is_empty():
		return
	var target_b := _find_branch(_menu_branch_id)
	match id:
		0:
			_renaming_branch_id = _menu_branch_id
			rename_branch_field.text = str(target_b.get("name", ""))
			rename_branch_dialog.popup_centered()
			rename_branch_field.grab_focus()
			rename_branch_field.select_all()
		1:
			save_archive_requested.emit(_menu_branch_id)
		2:
			branch_switch_requested.emit(_menu_branch_id, observed)
			compare_requested.emit()
		3:
			_deleting_branch_id = _menu_branch_id
			_deleting_has_children = _has_children(_menu_branch_id)
			var bname := str(target_b.get("name", _menu_branch_id))
			if _deleting_has_children:
				delete_branch_dialog.dialog_text = "Branch \"%s\" has child branches.\nDelete only this branch (reparenting children) or delete its entire subtree?" % bname
				delete_branch_dialog.ok_button_text = "Delete Branch Only"
				_delete_subtree_btn.visible = true
			else:
				delete_branch_dialog.dialog_text = "Delete branch \"%s\" from this session?" % bname
				delete_branch_dialog.ok_button_text = "Delete Branch"
				_delete_subtree_btn.visible = false
			delete_branch_dialog.popup_centered()

func _find_branch(bid: String) -> Dictionary:
	for item in ordered_lanes:
		var b: Dictionary = item.branch
		if str(b.get("id", "")) == bid:
			return b
	return {}

func _has_children(bid: String) -> bool:
	for item in ordered_lanes:
		var b: Dictionary = item.branch
		if str(b.get("parent_id", "")) == bid:
			return true
	return false

func _rebuild_compare_strip() -> void:
	for c in compare_strip.get_children():
		compare_strip.remove_child(c)
		c.queue_free()
	if ordered_lanes.is_empty():
		return
	var is_ls := bool(layout.get("has_cohort_landscape", false))
	var base_b: Dictionary = ordered_lanes[0].branch
	var base_kpi: Dictionary = base_b.get("kpi", {})
	var base_c := float(base_kpi.get("landscape_biomass_mg_c_ha", 0.0)) if is_ls else float(base_kpi.get("carbon_kg_co2e", 0.0))

	for i in ordered_lanes.size():
		var b: Dictionary = ordered_lanes[i].branch
		var kpi: Dictionary = b.get("kpi", {})
		var bcol := EditorTheme.branch_color(int(b.get("color_idx", 0)))
		var bname := str(b.get("name", ""))
		var paused := bool(b.get("paused", false))
		var lbl := Label.new()
		EditorTheme.apply_tnum(lbl)
		lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		lbl.add_theme_color_override("font_color", bcol)
		if is_ls:
			var bm := float(kpi.get("landscape_biomass_mg_c_ha", 0.0))
			var st := int(kpi.get("landscape_stems", 0))
			var delta_str := ""
			if i > 0 and base_c > 1e-3:
				delta_str = " (%+.1f%%)" % ((bm - base_c) / base_c * 100.0)
			var p_str := " [Paused %s]" % Time.get_date_string_from_unix_time(int(kpi.get("at", 0))) if paused else ""
			lbl.text = "● %s: %.1f Mg C/ha%s · %d st%s" % [bname, bm, delta_str, st, p_str]
		else:
			var c_kg := float(kpi.get("carbon_kg_co2e", 0.0))
			var sw := float(kpi.get("soil_water_mm", 0.0))
			var pc := int(kpi.get("plant_count", 0))
			var delta_str := ""
			if i > 0 and base_c > 1e-3:
				delta_str = " (%+.1f%%)" % ((c_kg - base_c) / base_c * 100.0)
			var p_str := " [Paused %s]" % Time.get_date_string_from_unix_time(int(kpi.get("at", 0))) if paused else ""
			lbl.text = "● %s: %.1f kg CO₂e%s · %.0f mm · %d pl%s" % [bname, c_kg, delta_str, sw, pc, p_str]
		compare_strip.add_child(lbl)

# --- Checkpoints & Milestones ---

func refresh_markers() -> void:
	markers.clear()
	for id in library.entries:
		var rec: Dictionary = library.entries[id]
		if rec.kind == "checkpoint":
			markers.append(id)
	markers.sort_custom(func(a, b):
		var earlier: Dictionary = library.entries[a]
		var later: Dictionary = library.entries[b]
		return earlier.at < later.at if earlier.at != later.at else earlier.name.naturalnocasecmp_to(later.name) < 0)

	var popup := list.get_popup()
	popup.clear()
	const ID_PRESENT := 10000
	const ID_ORIGIN := 10001
	if has_ephemeral_present():
		_last_ephemeral_tip = tip
		popup.add_item("Present (ephemeral) · %s UTC" % Time.get_datetime_string_from_unix_time(tip, true), ID_PRESENT)
		popup.set_item_metadata(popup.get_item_index(ID_PRESENT), {"kind": "present", "at": tip})
		if not markers.is_empty() or is_unbounded():
			popup.add_separator()
	else:
		_last_ephemeral_tip = -1
	for i in markers.size():
		var id := markers[i]
		popup.add_item(description(id), i)
		popup.set_item_metadata(popup.get_item_index(i), {"kind": "checkpoint", "id": id})
	if is_unbounded():
		if not markers.is_empty():
			popup.add_separator()
		var start_t := int(layout.get("start", 0))
		popup.add_item("Origin · %s UTC" % Time.get_datetime_string_from_unix_time(start_t, true), ID_ORIGIN)
		popup.set_item_metadata(popup.get_item_index(ID_ORIGIN), {"kind": "origin", "at": start_t})
		list.disabled = false
	else:
		list.disabled = markers.is_empty() and not has_ephemeral_present()
	dag_canvas.queue_redraw()

func description(id: String) -> String:
	var record: Dictionary = library.entries[id]
	var bname := "Baseline"
	if record.manifest != reference_manifest:
		bname = library.branch_name(record.manifest)
		for item in ordered_lanes:
			var b: Dictionary = item.branch
			if str(b.get("manifest", "")) == str(record.manifest):
				bname = str(b.get("name", bname))
				break
	return "%s · %s UTC · %s" % [record.name, Time.get_datetime_string_from_unix_time(int(record.at), true), bname]

func visit(id: String) -> void:
	if not library.entries.has(id):
		return
	var record: Dictionary = library.entries[id]
	recall_checkpoint_requested.emit(str(record.manifest), int(record.at))

func _activate_milestone(meta: Dictionary, editing: bool) -> void:
	var kind := str(meta.get("kind", ""))
	if kind == "checkpoint":
		var id := str(meta.get("id", ""))
		if editing:
			manage_checkpoint_requested.emit(id)
		else:
			visit(id)
	elif kind in ["present", "origin"]:
		seek_requested.emit(int(meta.get("at", observed)))

# --- Zoom, Pan & Time Coordinate Mapping ---

func _content_horizon() -> float:
	var start_t := float(layout.get("start", 0))
	var step_s := float(maxi(1, int(layout.get("step", 3600))))
	var hi := maxf(start_t + step_s * 12.0, maxf(float(observed), float(tip)))
	if not is_unbounded():
		hi = maxf(hi, float(layout.get("end_exclusive", int(hi))))
	for item in ordered_lanes:
		var b: Dictionary = item.branch
		hi = maxf(hi, float(b.get("tip", 0)))
		hi = maxf(hi, float(b.get("fork_at", 0)))
		for ev in b.get("events", []):
			hi = maxf(hi, float((ev as Dictionary).get("at", 0)))
	for id in markers:
		hi = maxf(hi, float(library.entries[id].at))
	return hi

func fit_all(reset_auto := true) -> void:
	if reset_auto:
		_auto_fit = true
	var start_t := float(layout.get("start", 0))
	var hi := _content_horizon()
	var span := maxf(float(maxi(3600, int(layout.get("step", 3600)) * 4)), (hi - start_t) * 1.12)
	view_start = start_t
	view_end = start_t + span
	_update_span_label()
	ruler_canvas.queue_redraw()
	dag_canvas.queue_redraw()

func jump_to_tip() -> void:
	var best_tip := tip
	for item in ordered_lanes:
		best_tip = maxi(best_tip, int((item.branch as Dictionary).get("tip", 0)))
	seek_requested.emit(best_tip)

func zoom_by(factor: float, anchor_frac := 0.5) -> void:
	_auto_fit = false
	var start_limit := float(layout.get("start", 0))
	var step_s := float(maxi(1, int(layout.get("step", 3600))))
	var min_span := maxf(7200.0, step_s * 2.0)
	var max_span := 500.0 * 31536000.0
	var old_span := maxf(min_span, view_end - view_start)
	var new_span := clampf(old_span * factor, min_span, max_span)
	var anchor_t := view_start + old_span * clampf(anchor_frac, 0.0, 1.0)
	view_start = maxf(start_limit, anchor_t - new_span * clampf(anchor_frac, 0.0, 1.0))
	view_end = view_start + new_span
	_update_span_label()
	ruler_canvas.queue_redraw()
	dag_canvas.queue_redraw()

func _update_span_label() -> void:
	var s := maxf(1.0, view_end - view_start)
	if s >= 31536000.0:
		span_label.text = "Span: %.1f y" % (s / 31536000.0)
	elif s >= 86400.0:
		span_label.text = "Span: %.0f d" % (s / 86400.0)
	else:
		span_label.text = "Span: %.1f h" % (s / 3600.0)

func _x_for_time(t: float, canvas_w: float) -> float:
	var usable := maxf(10.0, canvas_w - CANVAS_PAD_L - CANVAS_PAD_R)
	var span := maxf(1.0, view_end - view_start)
	return CANVAS_PAD_L + ((t - view_start) / span) * usable

func _time_for_x(x: float, canvas_w: float) -> int:
	var usable := maxf(10.0, canvas_w - CANVAS_PAD_L - CANVAS_PAD_R)
	var frac := (x - CANVAS_PAD_L) / usable
	var raw := view_start + frac * maxf(1.0, view_end - view_start)
	var start_t := int(layout.get("start", 0))
	var step_s := maxi(1, int(layout.get("step", 3600)))
	var snapped := start_t + roundi(maxf(0.0, raw - float(start_t)) / float(step_s)) * step_s
	if not is_unbounded():
		snapped = clampi(snapped, start_t, int(layout.get("end_exclusive", snapped)))
	return snapped

func _pick_tick_interval(canvas_w: float) -> int:
	var usable := maxf(120.0, canvas_w - CANVAS_PAD_L - CANVAS_PAD_R)
	var target_ticks := maxf(3.0, usable / 110.0)
	var ideal_step := (view_end - view_start) / target_ticks
	var candidates := [
		3600, 21600, 43200, 86400, 259200, 604800,
		2592000, 7776000, 15552000, 31536000, 63072000,
		157680000, 315360000, 788400000, 1576800000,
	]
	for c in candidates:
		if float(c) >= ideal_step:
			return c
	return 3153600000

func _format_tick(ts: int, tick_step: int) -> String:
	var s := Time.get_datetime_string_from_unix_time(ts, true)
	if tick_step >= 31536000:
		return s.left(4)
	if tick_step >= 2592000:
		return s.left(7)
	if tick_step >= 86400:
		return s.left(10)
	return s.substr(5, 11)

# --- Custom Drawing ---

func _draw_ruler(ctrl: Control) -> void:
	var w := ctrl.size.x
	var h := ctrl.size.y
	if w <= 24.0:
		return
	ctrl.draw_rect(Rect2(Vector2.ZERO, ctrl.size), Color(0.05, 0.10, 0.08, 0.65), true)
	var tick_step := _pick_tick_interval(w)
	var first_t := int(floor(view_start / float(tick_step))) * tick_step
	var font := EditorTheme.tnum_font(ctrl)
	var t := first_t
	while float(t) <= view_end + float(tick_step):
		var x := _x_for_time(float(t), w)
		if x >= CANVAS_PAD_L - 4.0 and x <= w - 4.0:
			ctrl.draw_line(Vector2(x, h - 7.0), Vector2(x, h), Color("#b8d4b055"), 1.0)
			ctrl.draw_string(font, Vector2(x + 3.0, h - 8.0), _format_tick(t, tick_step), HORIZONTAL_ALIGNMENT_LEFT, 96.0, EditorTheme.FONT_CAPTION, EditorTheme.TEXT_SUBTLE)
		t += tick_step

	# Playhead badge on ruler
	var px := _x_for_time(float(observed), w)
	if px >= 0.0 and px <= w:
		ctrl.draw_colored_polygon(PackedVector2Array([
			Vector2(px - 5.0, h - 8.0),
			Vector2(px + 5.0, h - 8.0),
			Vector2(px, h),
		]), EditorTheme.TIMELINE_PLAYHEAD)

func _draw_dag(ctrl: Control) -> void:
	var w := ctrl.size.x
	var h := ctrl.size.y
	if w <= 24.0:
		return
	ctrl.draw_rect(Rect2(Vector2.ZERO, ctrl.size), Color(0.04, 0.08, 0.06, 0.55), true)

	# Vertical calendar gridlines
	var tick_step := _pick_tick_interval(w)
	var first_t := int(floor(view_start / float(tick_step))) * tick_step
	var gt := first_t
	while float(gt) <= view_end + float(tick_step):
		var gx := _x_for_time(float(gt), w)
		if gx >= CANVAS_PAD_L and gx <= w:
			ctrl.draw_line(Vector2(gx, 0.0), Vector2(gx, h), Color(0.72, 0.87, 0.69, 0.06), 1.0)
		gt += tick_step

	# Epistemic boundary marker (observed weather -> cyclic climatology)
	var start_t := int(layout.get("start", 0))
	var obs_end := int(layout.get("observed_end", layout.get("end_exclusive", start_t)))
	if is_unbounded() and obs_end > start_t:
		var ox := _x_for_time(float(obs_end), w)
		if ox >= CANVAS_PAD_L and ox <= w:
			ctrl.draw_dashed_line(Vector2(ox, 0.0), Vector2(ox, h), Color("#89d0ea44"), 1.0, 4.0)

	# Lane backgrounds & fork connectors + simulated bars
	for i in ordered_lanes.size():
		var item: Dictionary = ordered_lanes[i]
		var b: Dictionary = item.branch
		var parent_row := int(item.parent_row)
		var bid := str(b.get("id", ""))
		var is_active := (bid == active_branch_id)
		var paused := bool(b.get("paused", false))
		var bcol := EditorTheme.branch_color(int(b.get("color_idx", 0)))
		var y_top := float(i) * LANE_H
		var y_mid := y_top + LANE_H * 0.5

		if is_active:
			ctrl.draw_rect(Rect2(0.0, y_top, w, LANE_H), Color(bcol.r, bcol.g, bcol.b, 0.11), true)
		elif i == _hover_lane:
			ctrl.draw_rect(Rect2(0.0, y_top, w, LANE_H), Color(0.85, 0.94, 0.88, 0.04), true)
		elif i % 2 == 1:
			ctrl.draw_rect(Rect2(0.0, y_top, w, LANE_H), Color(0.0, 0.0, 0.0, 0.12), true)
		ctrl.draw_line(Vector2(0.0, y_top + LANE_H), Vector2(w, y_top + LANE_H), Color(0.72, 0.87, 0.69, 0.07), 1.0)

		var x_fork := _x_for_time(float(b.get("fork_at", start_t)), w)
		var x_tip := _x_for_time(float(b.get("tip", start_t)), w)

		# Curved/elbow fork connector from parent lane
		if parent_row >= 0:
			var py := float(parent_row) * LANE_H + LANE_H * 0.5
			var conn_col := Color(bcol.r, bcol.g, bcol.b, 0.72 if is_active else 0.45)
			var pts := PackedVector2Array([
				Vector2(x_fork, py),
				Vector2(x_fork, y_mid - 7.0),
				Vector2(x_fork + 4.0, y_mid - 2.0),
				Vector2(x_fork + 10.0, y_mid),
			])
			ctrl.draw_polyline(pts, conn_col, 1.8, true)
			ctrl.draw_circle(Vector2(x_fork, py), 3.0, conn_col)

		# Simulated progress track (fork_at -> tip)
		var track_col := Color(bcol.r, bcol.g, bcol.b, 0.42) if paused else (bcol if is_active else Color(bcol.r, bcol.g, bcol.b, 0.72))
		var bar_w := maxf(4.0, x_tip - x_fork)
		ctrl.draw_line(Vector2(x_fork, y_mid), Vector2(x_fork + bar_w, y_mid), track_col, 4.0 if is_active else 2.8)
		ctrl.draw_circle(Vector2(x_fork, y_mid), 3.6, track_col)

		# Open forward ray beyond tip for unpaused unbounded branches
		if is_unbounded() and not paused:
			var ray_end := minf(w - 6.0, x_fork + bar_w + 18.0)
			if ray_end > x_fork + bar_w + 4.0:
				ctrl.draw_line(Vector2(x_fork + bar_w, y_mid), Vector2(ray_end - 4.0, y_mid), Color(bcol.r, bcol.g, bcol.b, 0.35), 1.4)
				ctrl.draw_colored_polygon(PackedVector2Array([
					Vector2(ray_end, y_mid),
					Vector2(ray_end - 5.0, y_mid - 3.0),
					Vector2(ray_end - 5.0, y_mid + 3.0),
				]), Color(bcol.r, bcol.g, bcol.b, 0.55))
		elif paused:
			# Crisp pause cap bars at tip
			ctrl.draw_rect(Rect2(x_fork + bar_w + 2.0, y_mid - 4.0, 2.0, 8.0), Color(bcol.r, bcol.g, bcol.b, 0.65), true)
			ctrl.draw_rect(Rect2(x_fork + bar_w + 6.0, y_mid - 4.0, 2.0, 8.0), Color(bcol.r, bcol.g, bcol.b, 0.65), true)

		# Intervention event pips directly on the lane
		for raw_ev in b.get("events", []):
			var ev: Dictionary = raw_ev
			var ex := _x_for_time(float(ev.get("at", 0)), w)
			if ex < CANVAS_PAD_L - 6.0 or ex > w + 6.0:
				continue
			var ekind := str(ev.get("kind", ""))
			var pcol := _event_pip_color(ekind)
			ctrl.draw_circle(Vector2(ex, y_mid), 4.5, Color("#0b1511"))
			ctrl.draw_circle(Vector2(ex, y_mid), 3.3, pcol)

		# Ephemeral Present marker on active lane if viewing earlier than tip
		if is_active and has_ephemeral_present():
			var tip_pt := Vector2(x_tip, y_mid)
			var ring := PackedVector2Array([
				tip_pt + Vector2.UP * 6.5,
				tip_pt + Vector2.RIGHT * 5.5,
				tip_pt + Vector2.DOWN * 6.5,
				tip_pt + Vector2.LEFT * 5.5,
				tip_pt + Vector2.UP * 6.5,
			])
			ctrl.draw_polyline(ring, EditorTheme.INFO, 1.8, true)

	# Saved checkpoint diamonds on their owning lane
	for id in markers:
		var rec: Dictionary = library.entries[id]
		var lane_i := _lane_index_for_manifest(str(rec.manifest))
		if lane_i < 0:
			continue
		var cx := _x_for_time(float(rec.at), w)
		var cy := float(lane_i) * LANE_H + LANE_H * 0.5
		var pt := Vector2(cx, cy)
		var tint := EditorTheme.TIMELINE_MARKER_ACTIVE if str(rec.manifest) == active_manifest else EditorTheme.TIMELINE_MARKER_INACTIVE
		ctrl.draw_colored_polygon(PackedVector2Array([
			pt + Vector2.UP * 6.0,
			pt + Vector2.RIGHT * 5.0,
			pt + Vector2.DOWN * 6.0,
			pt + Vector2.LEFT * 5.0,
		]), tint)

	# Shared vertical playhead spanning all lanes
	var px := _x_for_time(float(observed), w)
	if px >= 0.0 and px <= w:
		ctrl.draw_line(Vector2(px, 0.0), Vector2(px, h), EditorTheme.TIMELINE_PLAYHEAD, 1.8)

func _event_pip_color(kind: String) -> Color:
	match kind:
		"Water":
			return EditorTheme.INFO
		"Build":
			return EditorTheme.WARN
		"Prune", "Thin / Remove", "Remove", "Selective Thin", "Cut Firebreak", "Prescribed Burn":
			return EditorTheme.DANGER
		_:
			return EditorTheme.ACCENT

func _lane_index_for_manifest(manifest: String) -> int:
	if manifest == reference_manifest:
		return 0
	for i in ordered_lanes.size():
		if str((ordered_lanes[i].branch as Dictionary).get("manifest", "")) == manifest:
			return i
	return 0 if not ordered_lanes.is_empty() else -1

# --- Interactive Mouse Zoom, Pan, Scrub, Lane Click & Tooltips ---

func _ruler_input(event: InputEvent, ctrl: Control) -> void:
	if event is InputEventMouseButton:
		if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
			var frac := clampf((event.position.x - CANVAS_PAD_L) / maxf(10.0, ctrl.size.x - CANVAS_PAD_L - CANVAS_PAD_R), 0.0, 1.0)
			zoom_by(0.78, frac)
			ctrl.accept_event()
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
			var frac := clampf((event.position.x - CANVAS_PAD_L) / maxf(10.0, ctrl.size.x - CANVAS_PAD_L - CANVAS_PAD_R), 0.0, 1.0)
			zoom_by(1.28, frac)
			ctrl.accept_event()
		elif event.button_index == MOUSE_BUTTON_LEFT:
			_scrubbing = event.pressed
			if event.pressed:
				seek_requested.emit(_time_for_x(event.position.x, ctrl.size.x))
			ctrl.accept_event()
	elif event is InputEventMouseMotion and _scrubbing:
		seek_requested.emit(_time_for_x(event.position.x, ctrl.size.x))
		ctrl.accept_event()

func _dag_input(event: InputEvent, ctrl: Control) -> void:
	if event is InputEventMouseMotion:
		_hover_pos = event.position
		var next_lane := int(floor(event.position.y / LANE_H))
		if next_lane != _hover_lane:
			_hover_lane = next_lane
			ctrl.queue_redraw()
		if _right_pressed and not _panning and event.position.distance_to(_right_press_pos) >= 6.0:
			_panning = true
			_auto_fit = false
			_pan_anchor_x = _right_press_pos.x
			_pan_anchor_start = view_start
		if _panning:
			var dx: float = event.position.x - _pan_anchor_x
			var usable := maxf(10.0, ctrl.size.x - CANVAS_PAD_L - CANVAS_PAD_R)
			var span := maxf(1.0, view_end - view_start)
			var dt := -(dx / usable) * span
			var start_limit := float(layout.get("start", 0))
			view_start = maxf(start_limit, _pan_anchor_start + dt)
			view_end = view_start + span
			ruler_canvas.queue_redraw()
			dag_canvas.queue_redraw()
			ctrl.accept_event()
			return
		_update_canvas_tooltip(event.position, ctrl)
		return

	if not event is InputEventMouseButton:
		return

	if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
		var frac := clampf((event.position.x - CANVAS_PAD_L) / maxf(10.0, ctrl.size.x - CANVAS_PAD_L - CANVAS_PAD_R), 0.0, 1.0)
		zoom_by(0.78, frac)
		ctrl.accept_event()
		return
	if event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
		var frac := clampf((event.position.x - CANVAS_PAD_L) / maxf(10.0, ctrl.size.x - CANVAS_PAD_L - CANVAS_PAD_R), 0.0, 1.0)
		zoom_by(1.28, frac)
		ctrl.accept_event()
		return

	if event.button_index == MOUSE_BUTTON_MIDDLE or (event.button_index == MOUSE_BUTTON_LEFT and event.shift_pressed):
		_panning = event.pressed
		if event.pressed:
			_auto_fit = false
			_pan_anchor_x = event.position.x
			_pan_anchor_start = view_start
		ctrl.accept_event()
		return

	if event.button_index == MOUSE_BUTTON_RIGHT and not event.pressed:
		var was_panning := _panning
		var press_lane := _right_press_lane
		_panning = false
		_right_pressed = false
		_right_press_lane = -1
		if not was_panning and press_lane >= 0 and press_lane < ordered_lanes.size():
			var rb: Dictionary = ordered_lanes[press_lane].branch
			_open_branch_menu_at(str(rb.get("id", "")), bool(rb.get("is_baseline", false)), get_viewport().get_mouse_position())
		ctrl.accept_event()
		return

	if not event.pressed:
		return

	var lane_idx := int(floor(event.position.y / LANE_H))
	if lane_idx < 0 or lane_idx >= ordered_lanes.size():
		return
	var b: Dictionary = ordered_lanes[lane_idx].branch
	var bid := str(b.get("id", ""))
	var bman := str(b.get("manifest", ""))

	# Hit-test saved checkpoints on this lane first
	for id in markers:
		var rec: Dictionary = library.entries[id]
		if _lane_index_for_manifest(str(rec.manifest)) == lane_idx:
			if absf(_x_for_time(float(rec.at), ctrl.size.x) - event.position.x) <= 8.0:
				if event.button_index == MOUSE_BUTTON_RIGHT:
					manage_checkpoint_requested.emit(id)
				elif event.button_index == MOUSE_BUTTON_LEFT:
					visit(id)
				ctrl.accept_event()
				return

	# Right-click opens branch context menu on release; dragging >= 6px smoothly pans.
	if event.button_index == MOUSE_BUTTON_RIGHT:
		_right_pressed = true
		_right_press_pos = event.position
		_right_press_lane = lane_idx
		ctrl.accept_event()
		return

	if event.button_index == MOUSE_BUTTON_LEFT:
		# Snap to intervention pip if clicked directly
		var target_t := _time_for_x(event.position.x, ctrl.size.x)
		for raw_ev in b.get("events", []):
			var ev: Dictionary = raw_ev
			if absf(_x_for_time(float(ev.get("at", 0)), ctrl.size.x) - event.position.x) <= 7.0:
				target_t = int(ev.get("at", target_t))
				break
		if bid == active_branch_id and bman == active_manifest:
			seek_requested.emit(target_t)
		else:
			branch_switch_requested.emit(bid, target_t)
		ctrl.accept_event()

func _update_canvas_tooltip(pos: Vector2, ctrl: Control) -> void:
	var lane_idx := int(floor(pos.y / LANE_H))
	if lane_idx < 0 or lane_idx >= ordered_lanes.size():
		ctrl.tooltip_text = "Scroll to zoom · Middle-drag or Shift-drag to pan"
		return
	var b: Dictionary = ordered_lanes[lane_idx].branch
	for id in markers:
		var rec: Dictionary = library.entries[id]
		if _lane_index_for_manifest(str(rec.manifest)) == lane_idx:
			if absf(_x_for_time(float(rec.at), ctrl.size.x) - pos.x) <= 8.0:
				ctrl.tooltip_text = "Checkpoint: %s\nLeft-click to jump · Right-click to rename/remove" % description(id)
				return
	for raw_ev in b.get("events", []):
		var ev: Dictionary = raw_ev
		if absf(_x_for_time(float(ev.get("at", 0)), ctrl.size.x) - pos.x) <= 7.0:
			ctrl.tooltip_text = "%s UTC\n%s: %s" % [
				Time.get_datetime_string_from_unix_time(int(ev.get("at", 0)), true),
				str(ev.get("kind", "")),
				str(ev.get("summary", "")),
			]
			return
	var hover_t := _time_for_x(pos.x, ctrl.size.x)
	ctrl.tooltip_text = "%s · %s UTC\nLeft-click to inspect · Right-click to edit branch · Wheel to zoom · Drag to pan" % [
		str(b.get("name", "")),
		Time.get_datetime_string_from_unix_time(hover_t, true),
	]
