extends PanelContainer
## Airy 38px botanical studio top bar: Project menu + active title + live telemetry,
## primary + extended analytical overlays, persistent Tools toggle, and Shortcuts help trigger.

signal project_action_requested(action: String)
signal overlay_requested(mode: String)
signal help_requested

const EditorTheme = preload("res://editor_theme.gd")

const EXTENDED_LABELS := {
	"ppfd": "Sun/Shade",
	"below_crowns": "Canopy Light",
	"organic": "Organic Soil",
	"residue_n": "Residue N",
	"seeds": "Seed Bank",
}

const PROJECT_MENU_ITEMS := [
	["New Project…  Ctrl+N", "new_project"],
	["Open Project or Archive…  Ctrl+O", "open"],
	["---", ""],
	["Save  Ctrl+S", "save"],
	["Save As…  Ctrl+Shift+S", "save_as"],
	["Export Deterministic Archive…", "export_archive"],
	["Export Time-Series CSV…", "export_csv"],
	["Export Planting BOM & Report…", "export_report"],
	["---", ""],
	["Settings  Ctrl+,", "settings"],
	["Return to Start Screen", "start_screen"],
	["Quit  Ctrl+Q", "quit"],
]

var project_menu := MenuButton.new()
var project_menu_actions: Array[String] = []
var project_label := Label.new()
var ov_box := HBoxContainer.new()
var overlay_buttons: Dictionary = {}
var more_overlays := MenuButton.new()
var more_overlay_ids: Array[String] = []
var telemetry := Label.new()
var tools_button_ref: Button
var help_btn := Button.new()

var active_overlay := "natural"
var _is_landscape := false
var _last_plants := 0
var _last_lai := 0.0
var _last_max_h := 0.0
var _last_ls_ha := 0.0
var _last_ls_stems := 0
var _last_ls_mg_c_ha := 0.0
var _has_telemetry := false
var _last_frame_hash := ""
var _busy_active := false
var _busy_label := ""

func setup(tools_btn: Button) -> void:
	tools_button_ref = tools_btn
	add_theme_stylebox_override("panel", EditorTheme.bar_surface())
	set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE)
	offset_top = 0
	offset_bottom = 38
	custom_minimum_size.y = 38

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 4)
	add_child(row)

	# Brand + Project menu (New / Open / Save / Save As / Export Archive / Start Screen / Quit)
	project_menu.focus_mode = Control.FOCUS_NONE
	project_menu.text = "ECOSIM ▾"
	project_menu.tooltip_text = "EcoSim project menu: New, Open, Save, Export Archive / CSV / Report, Settings, Start Screen, Quit"
	project_menu.flat = false
	EditorTheme.style_button(project_menu, "pill")
	project_menu.add_theme_color_override("font_color", EditorTheme.ACCENT)
	project_menu.add_theme_font_size_override("font_size", EditorTheme.FONT_BODY)
	_build_project_menu()
	project_menu.get_popup().id_pressed.connect(func(i: int):
		if i >= 0 and i < project_menu_actions.size() and not project_menu_actions[i].is_empty():
			project_action_requested.emit(project_menu_actions[i])
	)
	row.add_child(project_menu)

	# Left context zone: active project title + live site telemetry paired tightly together.
	# Plain Control wrapper keeps the bar's minimum width compact while letting full text expand freely.
	var identity_wrap := Control.new()
	identity_wrap.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	identity_wrap.custom_minimum_size = Vector2(148, 28)
	identity_wrap.clip_contents = true
	identity_wrap.mouse_filter = Control.MOUSE_FILTER_IGNORE
	row.add_child(identity_wrap)

	var identity_row := HBoxContainer.new()
	identity_row.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	identity_row.add_theme_constant_override("separation", 6)
	identity_row.alignment = BoxContainer.ALIGNMENT_BEGIN
	identity_row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	identity_wrap.add_child(identity_row)

	project_label.text = "Restoration Meadow"
	project_label.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	project_label.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	project_label.mouse_filter = Control.MOUSE_FILTER_PASS
	project_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	project_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	identity_row.add_child(project_label)

	var id_sep := Label.new()
	id_sep.text = "·"
	id_sep.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	id_sep.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	id_sep.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	identity_row.add_child(id_sep)

	EditorTheme.apply_tnum(telemetry)
	telemetry.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	telemetry.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	telemetry.clip_text = true
	telemetry.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	telemetry.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	telemetry.mouse_filter = Control.MOUSE_FILTER_PASS
	telemetry.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	telemetry.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	telemetry.text = "—"
	identity_row.add_child(telemetry)

	# Unified right-hand command bar ordered by workflow:
	# 1. Diagnostic Overlays (Natural / Water / N / Health / Turf / More ▾)
	# 2. Workspace (Tools / Help)
	ov_box.add_theme_constant_override("separation", 2)
	row.add_child(ov_box)
	more_overlays.focus_mode = Control.FOCUS_NONE
	more_overlays.text = "More ▾"
	more_overlays.tooltip_text = "Extended spatial overlays"
	more_overlays.flat = false
	EditorTheme.style_button(more_overlays, "pill")
	more_overlays.get_popup().id_pressed.connect(func(i: int):
		if i >= 0 and i < more_overlay_ids.size():
			overlay_requested.emit(more_overlay_ids[i])
	)
	_rebuild_primary_overlays(false)

	row.add_child(VSeparator.new())

	var ws_box := HBoxContainer.new()
	ws_box.add_theme_constant_override("separation", 3)
	row.add_child(ws_box)

	tools_btn.focus_mode = Control.FOCUS_NONE
	tools_btn.toggle_mode = true
	EditorTheme.style_button(tools_btn, "pill")
	ws_box.add_child(tools_btn)

	help_btn.focus_mode = Control.FOCUS_NONE
	help_btn.toggle_mode = true
	help_btn.text = "?"
	help_btn.custom_minimum_size.x = 28
	help_btn.tooltip_text = "Keyboard shortcuts & viewport controls (? / F1)"
	EditorTheme.style_button(help_btn, "pill")
	help_btn.pressed.connect(func(): help_requested.emit())
	ws_box.add_child(help_btn)

	resized.connect(_refresh_telemetry_text)

func _build_project_menu() -> void:
	var popup := project_menu.get_popup()
	popup.clear()
	project_menu_actions.clear()
	for spec in PROJECT_MENU_ITEMS:
		var lbl := str(spec[0])
		var act := str(spec[1])
		if lbl == "---":
			popup.add_separator()
		else:
			var idx := project_menu_actions.size()
			project_menu_actions.append(act)
			popup.add_item(lbl, idx)

func set_project_title(display_label: String, project_path := "") -> void:
	var title := display_label.strip_edges()
	if title.is_empty():
		title = "Untitled Project"
	project_label.text = title if title.length() <= 34 else title.left(33) + "…"
	project_label.tooltip_text = project_path if not project_path.is_empty() else title

func _rebuild_primary_overlays(is_landscape: bool) -> void:
	if more_overlays.get_parent() == ov_box:
		ov_box.remove_child(more_overlays)
	for child in ov_box.get_children():
		ov_box.remove_child(child)
		child.queue_free()
	overlay_buttons.clear()
	var specs := (
		[
			["natural", "Natural", "Dominant species forest canopy mosaic"],
			["biomass", "Biomass", "Live forest stand carbon density (Mg C/ha)"],
			["water", "Water", "Landscape cell soil water depth (mm)"],
			["fuel", "Fuel", "Litter & dead wood fire fuel load (Mg C/ha)"],
			["age", "Stand Age", "Dominant stand age (years)"],
		]
		if is_landscape
		else [
			["natural", "Natural", "Clean botanical & architectural presentation"],
			["water", "Water", "Soil water depth overlay (mm)"],
			["nitrogen", "N", "Surface mineral nitrogen overlay"],
			["stress", "Health", "Plant physiological water & nitrogen health heatmap"],
			["groundcover", "Turf", "Clonal grass sward cover & organic mulch overlay"],
		]
	)
	for spec in specs:
		var btn := Button.new()
		btn.focus_mode = Control.FOCUS_NONE
		btn.text = spec[1]
		btn.tooltip_text = spec[2]
		btn.toggle_mode = true
		btn.button_pressed = (spec[0] == active_overlay)
		EditorTheme.style_button(btn, "pill")
		var mode_id: String = spec[0]
		btn.pressed.connect(func(): overlay_requested.emit(mode_id))
		ov_box.add_child(btn)
		overlay_buttons[mode_id] = btn
	ov_box.add_child(more_overlays)

func _rebuild_extended_overlays(layout: Dictionary) -> void:
	var popup := more_overlays.get_popup()
	popup.clear()
	more_overlay_ids.clear()
	var add_ov := func(label: String, id: String, enabled := true):
		var idx := more_overlay_ids.size()
		more_overlay_ids.append(id)
		popup.add_item(label, idx)
		popup.set_item_disabled(idx, not enabled)
	if bool(layout.get("has_cohort_landscape", false)):
		more_overlays.visible = false
		return
	more_overlays.visible = true
	more_overlays.tooltip_text = "Extended spatial overlays: sunlight, under-canopy light, organic carbon, residue N, soil depth layers, seed bank"
	add_ov.call("Surface Sunlight (PPFD)", "ppfd", true)
	add_ov.call("Under-Canopy Light", "below_crowns", bool(layout.get("has_crown_grid", false)))
	add_ov.call("Soil Organic Matter (C)", "organic", true)
	add_ov.call("Organic Residue N", "residue_n", true)
	add_ov.call("Soil Seed Bank", "seeds", true)
	var bottoms: PackedFloat64Array = layout.get("layer_bottoms_m", PackedFloat64Array())
	if bottoms.size() > 1:
		popup.add_separator("Soil Depth Layers")
		var prev := 0.0
		for i in bottoms.size():
			var bottom := float(bottoms[i])
			add_ov.call("Soil Layer %d (%.2f–%.2f m)" % [i + 1, prev, bottom], "soil_layer_%d" % i, true)
			prev = bottom

func set_overlay_mode(mode: String) -> void:
	active_overlay = mode
	var in_primary := overlay_buttons.has(mode)
	for key in overlay_buttons:
		overlay_buttons[key].set_pressed_no_signal(key == mode)
	if in_primary:
		more_overlays.text = "More ▾"
		more_overlays.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	else:
		if mode.begins_with("soil_layer_"):
			var idx := mode.substr("soil_layer_".length()).to_int()
			more_overlays.text = "Soil L%d ▾" % (idx + 1)
		else:
			more_overlays.text = "%s ▾" % str(EXTENDED_LABELS.get(mode, mode.capitalize()))
		more_overlays.add_theme_color_override("font_color", EditorTheme.ACCENT)

func set_tools_open(open: bool) -> void:
	if tools_button_ref != null:
		tools_button_ref.set_pressed_no_signal(open)

func set_help_open(open: bool) -> void:
	help_btn.set_pressed_no_signal(open)

func set_busy(is_busy: bool, label: String = "Computing…") -> void:
	if _busy_active == is_busy and (not is_busy or _busy_label == label):
		return
	_busy_active = is_busy
	_busy_label = label
	_refresh_telemetry_text()

func update_layout(layout: Dictionary, _active_preset := "", display_label := "", project_path := "") -> void:
	_last_frame_hash = ""
	var next_landscape: bool = bool(layout.get("has_cohort_landscape", false))
	if next_landscape != _is_landscape:
		_is_landscape = next_landscape
		active_overlay = "natural"
		_rebuild_primary_overlays(_is_landscape)
	set_project_title(display_label, project_path)
	_rebuild_extended_overlays(layout)
	set_overlay_mode(active_overlay)

func _refresh_telemetry_text() -> void:
	if _busy_active:
		if telemetry.text != _busy_label:
			telemetry.text = _busy_label
		telemetry.add_theme_color_override("font_color", EditorTheme.INFO)
		return
	telemetry.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	if not _has_telemetry:
		return
	var next_txt: String
	if _is_landscape:
		var stem_txt := "%.0fk" % (_last_ls_stems / 1000.0) if _last_ls_stems >= 10000 else str(_last_ls_stems)
		if size.x <= 0.0 or size.x < 1360.0:
			next_txt = "%.0f ha · %s st · %.0f Mg/ha" % [_last_ls_ha, stem_txt, _last_ls_mg_c_ha]
		else:
			next_txt = "%.0f ha · %s stems · %.1f Mg C/ha" % [_last_ls_ha, stem_txt, _last_ls_mg_c_ha]
	else:
		if size.x <= 0.0 or size.x < 1360.0:
			next_txt = "%d pl · LAI %.2f · %.1f m" % [_last_plants, _last_lai, _last_max_h]
		else:
			next_txt = "%d plants · LAI %.2f · Max H %.1f m" % [_last_plants, _last_lai, _last_max_h]
	if telemetry.text != next_txt:
		telemetry.text = next_txt
		telemetry.tooltip_text = next_txt

func update_frame(frame: Dictionary, layout: Dictionary) -> void:
	if frame.is_empty():
		return
	var fhash: String = str(frame.get("hash", ""))
	if fhash == _last_frame_hash and _has_telemetry:
		return
	_last_frame_hash = fhash
	if frame.has("landscape_totals"):
		var lt: Dictionary = frame.landscape_totals
		var l_cols: int = int(layout.get("landscape_columns", 1))
		var l_rows: int = int(layout.get("landscape_rows", 1))
		var l_cell: float = float(layout.get("landscape_cell_m", 100.0))
		_last_ls_ha = float(l_cols * l_rows) * l_cell * l_cell / 10000.0
		_last_ls_stems = int(lt.get("total_stems", 0))
		_last_ls_mg_c_ha = float(lt.get("total_live_c", 0.0)) * 12.011e-6 / maxf(_last_ls_ha, 1e-6)
		_has_telemetry = true
		_refresh_telemetry_text()
		return
	var plants: Array = frame.get("plants", [])
	var n := plants.size()
	var total_la := 0.0
	var max_h := 0.0
	for p in plants:
		total_la += float(p.get("area_m2", 0.0))
		max_h = maxf(max_h, float(p.get("height_m", 0.0)))
	var area := float(layout.get("columns", 1)) * float(layout.get("rows", 1)) * pow(float(layout.get("cell_m", 1.0)), 2.0)
	_last_plants = n
	_last_lai = total_la / maxf(area, 1.0)
	_last_max_h = max_h
	_has_telemetry = true
	_refresh_telemetry_text()
