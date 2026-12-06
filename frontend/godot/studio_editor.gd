extends Control
## EcoSim Studio desktop editor: 3-tier progressive-disclosure CAD & ecological UI.
## The Rust worker owns every dated scientific operation and archive.
const Library = preload("res://editor_library.gd")
const Sketch = preload("res://treatment_map.gd")
const StudioBar = preload("res://studio_bar.gd")
const EditorTheme = preload("res://editor_theme.gd")
const EditorCard = preload("res://editor_card.gd")
const OverlayLegend = preload("res://overlay_legend.gd")
const Labels = preload("res://plant_labels.gd")
const ProjectBuilder = preload("res://project_builder.gd")
const NewProjectWizard = preload("res://new_project_dialog.gd")
const SiteSculptor = preload("res://site_sculptor.gd")
const Settings = preload("res://studio_settings.gd")
const SettingsDialog = preload("res://settings_dialog.gd")
const AnalyticsDrawer = preload("res://analytics_drawer.gd")
const CompassRose = preload("res://compass_rose.gd")
const StudioMcp = preload("res://studio_mcp.gd")

const LABEL_COL_W := 116.0

var host
var plot
var library := Library.new()
var studio_bar := StudioBar.new()
var analytics_drawer := AnalyticsDrawer.new()
var open_dialog := FileDialog.new()
var save_dialog := FileDialog.new()
var export_dialog := FileDialog.new()
var csv_dialog := FileDialog.new()
var report_dialog := FileDialog.new()
var new_project_dialog := NewProjectWizard.new()
var settings_dialog := SettingsDialog.new()
var mcp_controller := StudioMcp.new()
var _pending_save_binds_path := false
var _last_analytics_hash := ""
var panel := EditorCard.new()
var inspector := EditorCard.new()
var body := panel.body
var page_buttons: Dictionary = {}

# Non-colliding floating HUD elements
var dock := HBoxContainer.new()
var mode_banner := PanelContainer.new()
var mode_banner_label := Label.new()
var mode_banner_finish := Button.new()
var mode_banner_cancel := Button.new()
var overlay_legend := OverlayLegend.new()
var compass_rose := CompassRose.new()
var toast_panel := PanelContainer.new()
var toast_label := Label.new()
var toast_timer := 0.0
var _busy_elapsed := 0.0
var _last_legend := {}
var help_popover := PanelContainer.new()

var tools_button: Button
var time_bar = preload("res://time_bar.gd").new()
var timeline = preload("res://timeline_studio.gd").new()
var menu := PopupMenu.new()
var rename_dialog := ConfirmationDialog.new()
var new_name := LineEdit.new()
var marker_id := ""
var page := ""
var observed_hash := ""
var scene_observed_hash := ""
var target := {}
var target_action := ""

# Tool state & previews
var building := preload("res://building_draft.gd").new()
var prune_mode := "foliage" # "foliage" | "crown"
var prune_percent := 25
var lift_clearance_m := 2.3
var lift_max_height_m := 0.0
var lift_reach_m := 0.0
var lift_directional := false
var lift_reach_n := 2.0
var lift_reach_e := 2.0
var lift_reach_s := 2.0
var lift_reach_w := 2.0

var sightline_readout: Label
var sightline_occluders_box: VBoxContainer
var sightline_result := {}
var sightline_window_open := false
var sightline_w_m := 2.0
var sightline_h_m := 2.0
var sightline_z_m := 1.0
var sightline_ext := 0.5

var probe_height_m := 1.5
var probe_result := {}
var probe_readout: Label

var plant_water_result := {}
var plant_water_readout: Label
var shed_fraction_pct := 50
var flush_reserve_mol := 2.0

var water_schedule_open := false
var water_applications := 1
var water_interval_count := 1
var water_interval_unit := 86400
var water_area_id := -1

var plant_adv_open := false
var library_plant_height_m := 2.0
var point_sow_count := 25
var point_sow_carbon := 0.001
var plant_tag_text := ""
var species_library_entries: Array = []

var phys_bars: Dictionary = {}
var phys_meta: Label
var details_open := false
var env_drawer_open := false
var models_drawer_open := false
var events_drawer_open := false
var climate_result := {}
var climate_readout: Label
var balance_result := {}
var balance_readout: Label
var branch_diff_result := {}
var branch_diff_readout: Label
var scene_filter := "all" # "all" | "stressed" | "woody"
var scene_search := LineEdit.new()
var scene_list_box: VBoxContainer
var _scene_row_ids: Array[int] = []
var _scene_row_buttons: Dictionary = {}

var material_dose := LineEdit.new()
var selected_ring: MeshInstance3D
var pending := {}
var sketch := Sketch.new()
var rate := LineEdit.new()
var carbon := LineEdit.new()
var preview := Label.new()
var stock := preload("res://stock_picker.gd").new()
var area_stock := preload("res://stock_picker.gd").new()
var target_position: Label
var inspection_readout: Label
var dose := LineEdit.new()
var zone := OptionButton.new()
var area_name_input := LineEdit.new()
var view_name_input := LineEdit.new()
var name_input: LineEdit
var map_finish: Button
var area_drawing := false
var sculptor := SiteSculptor.new()
var sculpt_painting := false
var _sculpt_dragging := false
var sculpt_status_lbl: Label
var sculpt_discard_btn: Button
var sculpt_apply_btn: Button
var cell_add_species_idx := 0
var cell_add_age_yr := 45
var cell_add_stems_ha := 120.0
var mow_height_cm := 5.0
var mow_radius_m := 2.0
var mow_remove_clippings := false
var mulch_mol_c_m2 := 95.0
var mulch_radius_m := 2.0
var amend_mol_c_m2 := 120.0
var amend_mg_n_m2 := 2400
var amend_radius_m := 2.0
var pattern_kind := "rows" # "rows" | "grid" | "nuclei"
var pattern_row_spacing_m := 4.0
var pattern_col_spacing_m := 2.5
var pattern_east_west := true
var ls_area_mode := 0 # 0=thin, 1=enrich, 2=firebreak, 3=burn
var ls_manage_tool := "thin" # "thin" | "enrich" | "firebreak" | "burn"
var ls_thin_pct := 40
var ls_export_pct := 80
var ls_enrich_species := 0
var ls_enrich_stems := 180
var ls_enrich_age_yr := 12
var ls_burn_severity := 1
var area_outline := preload("res://area_outline.gd").new()
var files_ok := false
var stamping := false
var area_mode := 0
var preparing_treatment := false
var show_saved_areas := false
var surface_dose := LineEdit.new()
var timeline_readout: Label
var target_at := -1
var target_stems := 0
var target_height: Label
var last_alternative := ""
var last_notice := ""

func setup(scene) -> void:
	host = scene
	theme = EditorTheme.create()
	plot = host.get_node("%Plot3D")
	name_input = view_name_input
	_load_species_library()
	files_ok = library.open(host.layout.source_sha256) == OK
	stock.configure(host.layout, library.directory if files_ok else "", species_library_entries)
	area_stock.configure_from(stock)
	stock.chosen.connect(func(id: int):
		area_stock.select_stock(id)
		if inspector.visible and target_action == "Plant":
			rebuild_inspector()
	)
	area_stock.chosen.connect(stock.select_stock)
	stock.library_chosen.connect(_on_library_species_chosen)
	stock.source_changed.connect(func(_m: String):
		if inspector.visible and target_action == "Plant":
			rebuild_inspector()
	)
	for picker in [stock, area_stock]:
		picker.history_error.connect(func(): notice("Could not save recent stock.", "warn"))
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE

	# Left Selection Inspector card
	add_child(inspector)
	inspector.setup(false)

	# Right Workspace Tools card
	add_child(panel)
	panel.setup(true)
	for tab in ["Scene", "Site", "Area", "Views", "History"]:
		var tab_button := _make_button(panel.nav, tab, show_page.bind(tab), "pill")
		tab_button.toggle_mode = true
		page_buttons[tab] = tab_button
	sculptor.configure(host.layout)
	var spacer := Control.new()
	spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	panel.nav.add_child(spacer)
	var close_p := _make_button(panel.nav, "×", close_panel, "ghost")
	close_p.tooltip_text = "Close tools (Tab / Esc)"

	# Persistent 3D editor overlays
	selected_ring = make_selection_ring()
	area_outline.set_meta("persistent_overlay", true)
	building.set_meta("persistent_overlay", true)
	selected_ring.set_meta("persistent_overlay", true)
	plot.get_node("View").add_child(area_outline)
	area_outline.configure(host.layout)
	if not plot.terrain_grid.is_empty():
		area_outline.terrain = plot.terrain_grid
	sketch.changed.connect(area_outline.redraw.bind(sketch))
	plot.get_node("View").add_child(building)
	plot.get_node("View").add_child(selected_ring)

	# Context menu & rename dialog
	add_child(menu)
	menu.add_item("Rename", 0)
	menu.add_item("Remove", 1)
	menu.id_pressed.connect(marker_action)
	rename_dialog.title = "Rename item"
	rename_dialog.add_child(new_name)
	new_name.custom_minimum_size.x = 260
	rename_dialog.register_text_enter(new_name)
	add_child(rename_dialog)
	rename_dialog.confirmed.connect(func():
		var value := new_name.text.strip_edges()
		if library.entries.has(marker_id) and not value.is_empty():
			var data: Dictionary = library.entries[marker_id].duplicate()
			data.name = value.left(100)
			if library.put(data, marker_id).is_empty():
				notice("Could not save the new name.", "error")
			elif panel.visible:
				show_page(page)
	)

	# Top Studio Bar
	tools_button = Button.new()
	tools_button.text = "Tools"
	tools_button.tooltip_text = "Toggle workspace panel (Tab)"
	tools_button.pressed.connect(toggle_tools_panel)
	add_child(studio_bar)
	studio_bar.setup(tools_button)
	studio_bar.update_layout(host.layout, host.active_preset, host.active_label, host.active_project_path)
	studio_bar.set_overlay_mode(plot.overlay_mode)
	studio_bar.project_action_requested.connect(_on_project_action)
	studio_bar.overlay_requested.connect(_on_overlay_requested)
	studio_bar.help_requested.connect(toggle_help_popover)

	# File dialogs (Open, Save As, Export Archive) & New Project Wizard
	open_dialog.title = "Open EcoSim Project or Archive"
	open_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	open_dialog.access = FileDialog.ACCESS_FILESYSTEM
	open_dialog.filters = PackedStringArray([
		"*.json,*.archive ; EcoSim Project or Archive",
		"*.json ; EcoSim Project Scenario JSON",
		"*.archive ; EcoSim Simulation Archive",
	])
	open_dialog.file_selected.connect(func(path: String):
		var err: String = host.load_scenario_path(path)
		if not err.is_empty():
			notice(err, "error")
		else:
			notice("Loaded " + path.get_file(), "success")
	)
	add_child(open_dialog)

	save_dialog.title = "Save EcoSim Project As"
	save_dialog.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	save_dialog.access = FileDialog.ACCESS_FILESYSTEM
	save_dialog.filters = PackedStringArray([
		"*.archive ; EcoSim Simulation Archive (full state & branches)",
		"*.json ; EcoSim Baseline Scenario JSON",
	])
	save_dialog.file_selected.connect(_on_save_dialog_selected)
	add_child(save_dialog)

	export_dialog.title = "Export Deterministic Archive"
	export_dialog.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	export_dialog.access = FileDialog.ACCESS_FILESYSTEM
	export_dialog.filters = PackedStringArray(["*.archive ; EcoSim Simulation Archive"])
	export_dialog.file_selected.connect(func(path: String):
		if host.frame.is_empty():
			return
		var out_path := path if path.to_lower().ends_with(".archive") else path + ".archive"
		_pending_save_binds_path = false
		if host.bridge.export_archive(out_path, host.frame.state_at, host.frame.managed):
			host.reading_analysis = true
			notice("Exporting archive…", "info")
		else:
			notice("Could not queue archive export.", "warn")
	)
	add_child(export_dialog)

	csv_dialog.title = "Export Time-Series CSV"
	csv_dialog.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	csv_dialog.access = FileDialog.ACCESS_FILESYSTEM
	csv_dialog.filters = PackedStringArray(["*.csv ; Comma-Separated Values"])
	csv_dialog.file_selected.connect(func(path: String):
		var out_path := path if path.to_lower().ends_with(".csv") else path + ".csv"
		_write_text_file(out_path, analytics_drawer.build_csv(), "CSV time-series")
	)
	add_child(csv_dialog)

	report_dialog.title = "Export Planting BOM & Ecological Report"
	report_dialog.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	report_dialog.access = FileDialog.ACCESS_FILESYSTEM
	report_dialog.filters = PackedStringArray(["*.md ; Markdown Report"])
	report_dialog.file_selected.connect(func(path: String):
		if host.frame.is_empty():
			return
		var out_path := path if path.to_lower().ends_with(".md") else path + ".md"
		_write_text_file(out_path, analytics_drawer.build_bom_report(str(host.active_label), host.layout, host.frame), "Planting BOM & Report")
	)
	add_child(report_dialog)

	new_project_dialog.project_created.connect(func(spec: Dictionary):
		var err: String = host.load_scenario_bytes(spec.bytes, str(spec.name), str(spec.get("path", "")))
		if not err.is_empty():
			notice(err, "error")
		else:
			notice("Created project " + str(spec.name), "success")
		update_mouse_mode()
	)
	new_project_dialog.closed.connect(update_mouse_mode)
	add_child(new_project_dialog)

	settings_dialog.settings_applied.connect(func(cfg: Dictionary):
		Settings.apply_to_plot(plot, cfg)
		_sync_mcp_bridge(bool(cfg.get("mcp_bridge", false)) or bool(host.force_mcp_bridge))
		notice("Settings saved and applied.", "success")
		update_mouse_mode()
	)
	settings_dialog.closed.connect(update_mouse_mode)
	add_child(settings_dialog)

	add_child(mcp_controller)
	var init_cfg := Settings.load_settings()
	_sync_mcp_bridge(bool(init_cfg.get("mcp_bridge", false)) or bool(host.force_mcp_bridge))

	# Compact Centered Floating Time Pill (bottom-center) + Unified Timeline & Branch Studio (T)
	add_child(dock)
	dock.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	dock.offset_left = 12
	dock.offset_right = -12
	dock.offset_bottom = 0
	dock.add_theme_constant_override("separation", 0)
	dock.mouse_filter = Control.MOUSE_FILTER_IGNORE
	dock.grow_vertical = Control.GROW_DIRECTION_BEGIN
	var dock_left_sp := Control.new()
	dock_left_sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	dock_left_sp.mouse_filter = Control.MOUSE_FILTER_IGNORE
	dock.add_child(dock_left_sp)
	dock.add_child(time_bar)
	time_bar.size_flags_vertical = Control.SIZE_SHRINK_END
	var dock_right_sp := Control.new()
	dock_right_sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	dock_right_sp.mouse_filter = Control.MOUSE_FILTER_IGNORE
	dock.add_child(dock_right_sp)
	time_bar.setup(host)
	time_bar.timeline_toggled.connect(toggle_time)
	time_bar.analytics_toggled.connect(toggle_analytics)
	time_bar.branch_selected.connect(func(bid: String): _on_branch_selected(bid, -1))
	time_bar.branch_flip_requested.connect(_toggle_branch)
	dock.minimum_size_changed.connect(_sync_floating_layout)
	resized.connect(_sync_floating_layout)

	add_child(timeline)
	timeline.setup(host, host.layout, library, time_bar)
	timeline.seek_requested.connect(seek_to)
	timeline.branch_switch_requested.connect(_on_branch_selected)
	timeline.fork_requested.connect(_on_fork_branch)
	timeline.pause_toggled.connect(_on_branch_pause_toggled)
	timeline.rename_requested.connect(_on_branch_rename)
	timeline.delete_requested.connect(_on_branch_delete)
	timeline.run_horizon_requested.connect(_on_run_horizon)
	timeline.save_checkpoint_requested.connect(save_checkpoint)
	timeline.recall_checkpoint_requested.connect(switch_to)
	timeline.manage_checkpoint_requested.connect(open_marker_menu)
	timeline.save_archive_requested.connect(_on_branch_save_archive)
	timeline.compare_requested.connect(_open_branch_compare)
	timeline.close_requested.connect(func(): set_timeline_open(false))
	timeline.mode_changed.connect(_sync_floating_layout.call_deferred)
	timeline.dialog.about_to_popup.connect(func():
		host.pause_at_frame()
		timeline.dialog.get_ok_button().disabled = not host.can_navigate()
	)
	sketch.finish_requested.connect(finish_area)

	# Setup floating layers: Analytics Drawer, Mode Banner, Overlay Legend, Auto-Dismissing Toast, Shortcuts Popover
	add_child(analytics_drawer)
	analytics_drawer.reset_for_layout(host.layout)
	analytics_drawer.close_requested.connect(func(): set_analytics_open(false))
	analytics_drawer.export_csv_requested.connect(func(): _on_project_action("export_csv"))
	analytics_drawer.export_report_requested.connect(func(): _on_project_action("export_report"))
	_setup_mode_banner()
	add_child(overlay_legend)
	add_child(compass_rose)
	compass_rose.heading_requested.connect(func(y: float): plot.set_heading(y))
	compass_rose.top_plan_toggled.connect(func(): plot.toggle_top_plan())
	compass_rose.orthographic_toggled.connect(func(on: bool): plot.set_orthographic(on))
	compass_rose.yaw_dragged.connect(func(dyaw: float): plot.nudge_orbit_yaw(dyaw))
	plot.camera_orientation_changed.connect(compass_rose.update_orientation)
	compass_rose.update_orientation(plot.orbit_yaw, plot.orbit_pitch, plot.orthographic, plot.is_plan_view())
	_setup_toast()
	_setup_help_popover()

	scene_search.placeholder_text = "Search plants by name, taxon or #ID"
	scene_search.clear_button_enabled = true
	scene_search.text_changed.connect(func(_t): _rebuild_scene_list())

	close_tools()
	_sync_floating_layout.call_deferred()
	_sync_initial_hover.call_deferred()
	if not files_ok:
		notice("World storage unavailable. Check the Godot user-data directory.", "warn")

func _sync_initial_hover() -> void:
	var vp := get_viewport()
	if vp != null:
		vp.update_mouse_cursor_state()

func _load_species_library() -> void:
	species_library_entries = []
	var parsed: Variant = JSON.parse_string(str(host.bridge.species_library_json()))
	if typeof(parsed) == TYPE_DICTIONARY and parsed.get("entries") is Array:
		species_library_entries = parsed.entries

func _on_library_species_chosen(rec: Dictionary) -> void:
	match str(rec.get("form", "tree")).to_lower():
		"tree":
			library_plant_height_m = 2.0
		"shrub":
			library_plant_height_m = 0.85
		"palm":
			library_plant_height_m = 2.5
		"grass":
			library_plant_height_m = 0.25
		_:
			library_plant_height_m = 0.6
	if inspector.visible and target_action == "Plant":
		rebuild_inspector()

func _setup_mode_banner() -> void:
	mode_banner.add_theme_stylebox_override("panel", EditorTheme.banner_surface())
	mode_banner.set_anchors_and_offsets_preset(Control.PRESET_CENTER_TOP)
	mode_banner.grow_horizontal = Control.GROW_DIRECTION_BOTH
	mode_banner.offset_top = 46
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	mode_banner.add_child(row)
	mode_banner_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	mode_banner_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	row.add_child(mode_banner_label)
	mode_banner_finish.focus_mode = Control.FOCUS_NONE
	mode_banner_finish.text = "Finish"
	EditorTheme.style_button(mode_banner_finish, "primary")
	mode_banner_finish.pressed.connect(finish_area)
	row.add_child(mode_banner_finish)
	mode_banner_cancel.focus_mode = Control.FOCUS_NONE
	mode_banner_cancel.text = "Done (Esc)"
	EditorTheme.style_button(mode_banner_cancel, "secondary")
	mode_banner_cancel.pressed.connect(_cancel_active_modal)
	row.add_child(mode_banner_cancel)
	mode_banner.hide()
	add_child(mode_banner)

func _setup_toast() -> void:
	toast_panel.add_theme_stylebox_override("panel", EditorTheme.toast_surface("info"))
	toast_panel.mouse_filter = Control.MOUSE_FILTER_PASS
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	toast_panel.add_child(row)
	toast_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	toast_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	row.add_child(toast_label)
	var dismiss := Button.new()
	dismiss.focus_mode = Control.FOCUS_NONE
	dismiss.text = "×"
	EditorTheme.style_button(dismiss, "ghost")
	dismiss.pressed.connect(dismiss_toast)
	row.add_child(dismiss)
	toast_panel.hide()
	add_child(toast_panel)

func _setup_help_popover() -> void:
	help_popover.add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	help_popover.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	help_popover.grow_horizontal = Control.GROW_DIRECTION_BOTH
	help_popover.grow_vertical = Control.GROW_DIRECTION_BOTH
	help_popover.custom_minimum_size = Vector2(460, 0)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 8)
	help_popover.add_child(col)
	var hdr := HBoxContainer.new()
	col.add_child(hdr)
	var title := Label.new()
	title.text = "Keyboard Shortcuts & Viewport Controls"
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
	hdr.add_child(title)
	var close_b := _make_button(hdr, "×", func(): set_help_open(false), "ghost")
	close_b.tooltip_text = "Close (Esc)"
	col.add_child(HSeparator.new())
	var sections := [
		["NAVIGATION", [
			["RMB drag", "Orbit camera (down to -90° top-down)"],
			["MMB / Shift+RMB drag", "Pan across site"],
			["WASD / Shift+WASD", "Pan / Fast pan across site"],
			["Scroll / Shift+Scroll", "Smooth zoom / Fast zoom"],
			["7 / Numpad 7", "Toggle flat top-down Plan (-90° North-up Ortho)"],
			["O / Numpad 5", "Toggle Orthographic / Perspective projection"],
			["N", "Align camera North up"],
			["C", "Center on selected unit or whole site"],
			["Double-click plant", "Inspect and center on plant"],
		]],
		["EDITING & TOOLS", [
			["Q / E", "Rotate building footprint before placement"],
			["Enter / Backspace", "Finish / undo vertex while drawing an area"],
			["Tab / V", "Toggle Tools panel / Views tab"],
			["? / F1", "Toggle this shortcuts reference"],
		]],
		["SIMULATION & WORKSPACE", [
			["P", "Play / Pause simulation"],
			["F / Shift+F", "Step forward / Step backward"],
			["[ / ]", "Decrease / Increase step interval"],
			["T", "Toggle Timeline & Branch Studio"],
			["B", "Compare Baseline vs active Branch"],
			["G", "Toggle Analytics charts & A/B comparison"],
			["Esc", "Cancel active tool or close panel / inspector"],
		]],
		["PROJECT", [
			["Ctrl+N / Ctrl+O", "New project wizard / Open project or archive"],
			["Ctrl+S / Ctrl+Shift+S", "Save project / Save project as…"],
			["Ctrl+, / Ctrl+Q", "Studio settings / Quit EcoSim Studio"],
		]],
	]
	for sec in sections:
		var cap := Label.new()
		cap.text = sec[0]
		cap.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		cap.add_theme_color_override("font_color", EditorTheme.ACCENT)
		col.add_child(cap)
		for pair in sec[1]:
			var r := HBoxContainer.new()
			r.add_theme_constant_override("separation", 10)
			var k := Label.new()
			k.text = pair[0]
			k.custom_minimum_size.x = 148
			k.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
			k.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
			EditorTheme.apply_tnum(k)
			var d := Label.new()
			d.text = pair[1]
			d.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			d.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
			d.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
			r.add_child(k)
			r.add_child(d)
			col.add_child(r)
	help_popover.hide()
	add_child(help_popover)

func set_help_open(open: bool) -> void:
	help_popover.visible = open
	studio_bar.set_help_open(open)
	update_mouse_mode()

func toggle_help_popover() -> void:
	set_help_open(not help_popover.visible)

func set_analytics_open(open: bool) -> void:
	if open and timeline.visible:
		set_timeline_open(false)
	analytics_drawer.visible = open
	time_bar.set_analytics_open(open)
	if open and not host.frame.is_empty():
		analytics_drawer.record_frame(host.frame, host.layout)
		if not host.branches_state.is_empty():
			analytics_drawer.record_branches_snapshot(host.branches_state)
	_sync_floating_layout.call_deferred()
	update_mouse_mode()

func toggle_analytics() -> void:
	set_analytics_open(not analytics_drawer.visible)

func _write_text_file(path: String, content: String, label_txt: String) -> void:
	var f := FileAccess.open(path, FileAccess.WRITE)
	if f == null:
		notice("Could not write %s to %s." % [label_txt, path.get_file()], "error")
		return
	f.store_string(content)
	f.close()
	notice("Exported %s to %s" % [label_txt, path.get_file()], "success")

func _sync_floating_layout() -> void:
	var dock_h := dock.get_combined_minimum_size().y
	dock.offset_top = dock.offset_bottom - dock_h
	var vp := size
	if vp.x <= 0.0 or vp.y <= 0.0:
		return
	var timeline_split_h := 0.0
	if timeline.visible:
		timeline.fit_to_parent()
		if not timeline.expanded_mode:
			timeline_split_h = timeline.size.y + 8.0
	var extra_bottom := maxf(0.0, dock_h - 42.0) + timeline_split_h
	var legend_extra := (overlay_legend.get_combined_minimum_size().y + 10.0) if (overlay_legend.visible and not timeline.visible) else 0.0
	var compass_extra := 0.0
	var compass_left_edge := vp.x - 12.0
	if compass_rose.visible:
		compass_rose.reset_size()
		compass_rose.position = Vector2(vp.x - compass_rose.size.x, vp.y - compass_rose.size.y)
		compass_left_edge = compass_rose.position.x - 12.0
		compass_extra = maxf(0.0, compass_rose.size.y + 8.0 - 64.0)
	inspector.set_bottom_clearance(extra_bottom + legend_extra)
	panel.set_bottom_clearance(maxf(extra_bottom, compass_extra))
	var above_dock_y := vp.y - dock_h - 8.0 - timeline_split_h
	if overlay_legend.visible:
		overlay_legend.reset_size()
		overlay_legend.position = Vector2(12.0, above_dock_y - overlay_legend.size.y)
	var center_bottom_y := above_dock_y
	if analytics_drawer.visible:
		var left_pad := (inspector.size.x + 20.0) if inspector.visible else 24.0
		var right_pad := maxf((panel.size.x + 20.0) if panel.visible else 24.0, vp.x - compass_left_edge)
		var avail_w := maxf(460.0, vp.x - left_pad - right_pad)
		var drawer_w := clampf(avail_w, 460.0, 720.0)
		var drawer_h := 224.0
		analytics_drawer.size = Vector2(drawer_w, drawer_h)
		var ideal_x := (vp.x - drawer_w) * 0.5
		var min_x := left_pad
		var max_x := maxf(min_x, vp.x - right_pad - drawer_w)
		analytics_drawer.position = Vector2(clampf(ideal_x, min_x, max_x), above_dock_y - drawer_h)
		center_bottom_y = analytics_drawer.position.y - 8.0
	if toast_panel.visible:
		toast_panel.reset_size()
		toast_panel.position = Vector2((vp.x - toast_panel.size.x) * 0.5, center_bottom_y - toast_panel.size.y)
	if mode_banner.visible:
		mode_banner.reset_size()
		mode_banner.position = Vector2((vp.x - mode_banner.size.x) * 0.5, 46.0)

func _refresh_mode_banner() -> void:
	if stamping:
		mode_banner_label.text = "Stamping %s · Click ground to place" % stock.selected_title
		mode_banner_finish.hide()
		mode_banner_cancel.text = "Done (Esc)"
		mode_banner.show()
	elif area_drawing:
		var kind := "Exclude" if sketch.excluding else "Include"
		mode_banner_label.text = "Drawing %s Area · Click ground · Backspace undo · Enter finish" % kind
		mode_banner_finish.visible = sketch.vertices.size() >= 3
		mode_banner_cancel.text = "Cancel (Esc)"
		mode_banner.show()
	elif sculpt_painting:
		if sculptor.has_cohort_landscape and sculptor.mode == "manage":
			var m_lbl := "Selective Thin" if ls_manage_tool == "thin" else ("Enrich Plant" if ls_manage_tool == "enrich" else ("Cut Firebreak" if ls_manage_tool == "firebreak" else "Prescribed Burn"))
			mode_banner_label.text = "Forest Action (%s) · Click forest to apply t > 0 Managed branch" % m_lbl
		else:
			var mode_lbl := "Elevation (%s)" % sculptor.elev_tool.capitalize() if sculptor.mode == "elevation" else ("Forest (%s)" % ("Add / Mix" if sculptor.forest_tool == "blend" else ("Replace" if sculptor.forest_tool == "replace" else "Clear Gap")) if sculptor.mode == "forest" else ("Soil Class" if (sculptor.mode == "soil" and sculptor.has_cohort_landscape) else ("Soil (%s)" % sculptor.soil_tool.capitalize() if sculptor.mode == "soil" else "Parcel Boundary (%s)" % sculptor.boundary_tool.capitalize())))
			mode_banner_label.text = "Sculpting %s · Click or drag ground · Apply in Site tab" % mode_lbl
		mode_banner_finish.hide()
		mode_banner_cancel.text = "Stop (Esc)"
		mode_banner.show()
	elif building.visible:
		mode_banner_label.text = "Placing Building · Click ground to move · Q / E rotate"
		mode_banner_finish.hide()
		mode_banner_cancel.text = "Cancel (Esc)"
		mode_banner.show()
	else:
		mode_banner.hide()
	_sync_floating_layout.call_deferred()

func _cancel_active_modal() -> void:
	if stamping:
		stamping = false
		notice("Plant stamping finished.", "info")
		update_mouse_mode()
		return
	if area_drawing:
		area_drawing = false
		sketch.cancel_draft()
		if panel.visible and page == "Area":
			show_page("Area")
		else:
			update_mouse_mode()
		return
	if sculpt_painting:
		sculpt_painting = false
		_sculpt_dragging = false
		plot.hide_brush_ring()
		if panel.visible and page == "Site":
			show_page("Site")
		else:
			update_mouse_mode()
		return
	if building.visible:
		building.hide()
		if target_action == "Place building":
			target_action = ""
			rebuild_inspector()
		update_mouse_mode()

func make_selection_ring() -> MeshInstance3D:
	var ring := MeshInstance3D.new()
	var shape := TorusMesh.new()
	shape.inner_radius = 0.46
	shape.outer_radius = 0.50
	shape.rings = 48
	shape.ring_segments = 6
	ring.mesh = shape
	var mat := StandardMaterial3D.new()
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.albedo_color = EditorTheme.GIZMO_SELECTION
	ring.material_override = mat
	ring.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	ring.hide()
	return ring

# --- Unified UI Helpers ---
func _make_button(parent: Control, title: String, action: Callable, role := "secondary") -> Button:
	var b := Button.new()
	b.focus_mode = Control.FOCUS_NONE
	b.text = title
	EditorTheme.style_button(b, role)
	parent.add_child(b)
	b.pressed.connect(action)
	return b

func label(parent: Control, title: String) -> Label:
	var l := Label.new()
	l.text = title
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	parent.add_child(l)
	return l

func _section_caption(parent: Control, title: String) -> Label:
	var l := Label.new()
	l.text = title.to_upper()
	l.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	l.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	parent.add_child(l)
	return l

func _badge(parent: Control, text: String, tone := "neutral") -> PanelContainer:
	var p := PanelContainer.new()
	p.add_theme_stylebox_override("panel", EditorTheme.badge_surface(tone))
	var l := Label.new()
	l.text = text
	l.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	match tone:
		"accent":
			l.add_theme_color_override("font_color", EditorTheme.ACCENT)
		"info":
			l.add_theme_color_override("font_color", EditorTheme.INFO)
		"warn":
			l.add_theme_color_override("font_color", EditorTheme.WARN)
		"danger":
			l.add_theme_color_override("font_color", EditorTheme.DANGER)
		_:
			l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	p.add_child(l)
	parent.add_child(p)
	return p

func _key_value_row(parent: Control, key_text: String, val_text: String, tooltip := "") -> Label:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)
	parent.add_child(row)
	var k := Label.new()
	k.text = key_text
	k.custom_minimum_size.x = LABEL_COL_W
	k.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	k.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	row.add_child(k)
	var v := Label.new()
	v.text = val_text
	v.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	v.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	v.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	v.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(v)
	if not tooltip.is_empty():
		row.tooltip_text = tooltip
		k.mouse_filter = Control.MOUSE_FILTER_PASS
		k.tooltip_text = tooltip
		v.mouse_filter = Control.MOUSE_FILTER_PASS
		v.tooltip_text = tooltip
	row.add_child(v)
	return v

func _disclosure_header(parent: Control, title: String, is_open: bool, on_toggle: Callable) -> Button:
	var b := _make_button(parent, ("▾ " if is_open else "▸ ") + title, on_toggle, "ghost")
	b.alignment = HORIZONTAL_ALIGNMENT_LEFT
	b.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	b.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	return b

func input_row(parent: Control, title: String, field: Control) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)
	parent.add_child(row)
	var l := Label.new()
	l.text = title
	l.custom_minimum_size.x = LABEL_COL_W
	l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	row.add_child(l)
	field.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	if field is LineEdit or field is SpinBox:
		EditorTheme.apply_tnum(field)
	if field is OptionButton:
		field.focus_mode = Control.FOCUS_NONE
	row.add_child(field)

func clear_card(card: EditorCard, retained: Array) -> void:
	for field in retained:
		if is_instance_valid(field) and field.get_parent() != null:
			field.get_parent().remove_child(field)
	for child in card.body.get_children():
		card.body.remove_child(child)
		child.queue_free()

func _exit_tree() -> void:
	for keep in [
		sketch, rate, carbon, stock, area_stock, preview, dose, zone,
		area_name_input, view_name_input, surface_dose, material_dose,
		scene_search, area_outline, building, selected_ring,
	]:
		if is_instance_valid(keep) and keep.get_parent() == null:
			keep.free()

func update_mouse_mode() -> void:
	Input.mouse_mode = Input.MOUSE_MODE_VISIBLE
	studio_bar.set_tools_open(panel.visible)
	_refresh_mode_banner()

func _suggested_save_stem() -> String:
	var stem: String = host.active_project_path.get_file().get_basename() if not host.active_project_path.is_empty() else str(host.active_label).to_lower()
	var slug := ""
	for i in stem.length():
		var ch := stem.substr(i, 1).to_lower()
		if (ch >= "a" and ch <= "z") or (ch >= "0" and ch <= "9"):
			slug += ch
		elif ch in [" ", "-", "_", "."] and not slug.ends_with("-"):
			slug += "-"
	slug = slug.trim_prefix("-").trim_suffix("-")
	return slug if not slug.is_empty() else "ecosim-project"

func _open_save_as_dialog() -> void:
	var managed_branch: bool = not host.frame.is_empty() and bool(host.frame.get("managed", false))
	var prefer_archive: bool = managed_branch or host.active_source_bytes.is_empty() or str(host.active_project_path).to_lower().ends_with(".archive")
	save_dialog.current_file = _suggested_save_stem() + (".archive" if prefer_archive else ".json")
	save_dialog.popup_centered_ratio(0.55)

func _on_save_dialog_selected(path: String) -> void:
	if path.to_lower().ends_with(".json"):
		if not host.frame.is_empty() and bool(host.frame.get("managed", false)):
			notice("Baseline scenario saved to JSON. To include active branch edits, save as .archive.", "warn")
		var err: String = host.save_scenario_json(path)
		if not err.is_empty():
			notice(err, "error")
		else:
			notice("Saved " + path.get_file(), "success")
		return
	if host.frame.is_empty():
		notice("Wait for a frame before saving an archive.", "warn")
		return
	var out_path := path if path.to_lower().ends_with(".archive") else path + ".archive"
	_pending_save_binds_path = true
	if host.bridge.export_archive(out_path, host.frame.state_at, host.frame.managed):
		host.reading_analysis = true
		notice("Saving archive…", "info")
	else:
		_pending_save_binds_path = false
		notice("Could not queue archive save.", "warn")

func _on_project_action(action: String) -> void:
	match action:
		"new_project":
			host.pause_at_frame()
			new_project_dialog.open_wizard()
			update_mouse_mode()
		"open":
			host.pause_at_frame()
			open_dialog.popup_centered_ratio(0.55)
		"save":
			var cur_path: String = str(host.active_project_path)
			var managed_branch: bool = not host.frame.is_empty() and bool(host.frame.get("managed", false))
			if cur_path.to_lower().ends_with(".archive") and not host.frame.is_empty():
				_pending_save_binds_path = true
				if host.bridge.export_archive(cur_path, host.frame.state_at, host.frame.managed):
					host.reading_analysis = true
					notice("Saving " + cur_path.get_file() + "…", "info")
				else:
					_pending_save_binds_path = false
					notice("Could not queue archive save.", "warn")
			elif cur_path.to_lower().ends_with(".json") and not managed_branch and not host.active_source_bytes.is_empty():
				var err: String = host.save_scenario_json(cur_path)
				if not err.is_empty():
					notice(err, "error")
				else:
					notice("Saved " + cur_path.get_file(), "success")
			else:
				_open_save_as_dialog()
		"save_as":
			_open_save_as_dialog()
		"export_archive":
			if host.frame.is_empty():
				notice("Wait for a frame before exporting an archive.", "warn")
				return
			export_dialog.current_file = _suggested_save_stem() + ".archive"
			export_dialog.popup_centered_ratio(0.55)
		"export_csv":
			if host.frame.is_empty():
				notice("Wait for a frame before exporting CSV.", "warn")
				return
			analytics_drawer.record_frame(host.frame, host.layout)
			csv_dialog.current_file = _suggested_save_stem() + "-timeseries.csv"
			csv_dialog.popup_centered_ratio(0.55)
		"export_report":
			if host.frame.is_empty():
				notice("Wait for a frame before exporting a report.", "warn")
				return
			analytics_drawer.record_frame(host.frame, host.layout)
			report_dialog.current_file = _suggested_save_stem() + "-report.md"
			report_dialog.popup_centered_ratio(0.55)
		"settings":
			host.pause_at_frame()
			settings_dialog.open_dialog()
			update_mouse_mode()
		"start_screen":
			host.return_to_start_screen()
		"quit":
			get_tree().quit()

func _on_overlay_requested(mode: String) -> void:
	plot.set_overlay_mode(mode, host.frame)
	studio_bar.set_overlay_mode(mode)
	overlay_legend.update_legend(plot.last_overlay_legend)
	_sync_floating_layout.call_deferred()

func _toggle_branch() -> void:
	if host.frame.is_empty():
		return
	if host.frame.managed:
		last_alternative = str(host.frame.get("branch_id", host.frame.manifest))
		_on_branch_selected("baseline", -1)
	elif not last_alternative.is_empty():
		_on_branch_selected(last_alternative, -1)
	else:
		var brs: Array = host.branches_state.get("branches", [])
		if brs.size() > 1:
			_on_branch_selected(str((brs[1] as Dictionary).get("id", "")), -1)
		else:
			notice("Fork a branch in Timeline (T) or apply an intervention to compare with Baseline.", "info")

func _on_branch_selected(branch_id: String, when: int) -> void:
	if host.busy or host.frame.is_empty() or not pending.is_empty():
		return
	if branch_id == "baseline" and host.active_branch_id != "baseline":
		last_alternative = host.active_branch_id
	elif branch_id != "baseline":
		last_alternative = branch_id
	if host.switch_branch(branch_id, when):
		pending = {"kind": "restore"}

func _on_fork_branch(source_id: String, at: int, branch_name: String) -> void:
	if host.busy or host.frame.is_empty() or not pending.is_empty():
		return
	var dir := library.directory if files_ok else ""
	if host.fork_branch(source_id, at, branch_name, dir):
		pending = {"kind": "fork", "name": branch_name}
		notice("Forking branch…", "info")

func _on_branch_pause_toggled(branch_id: String, paused: bool) -> void:
	host.set_branch_paused(branch_id, paused)

func _on_branch_rename(branch_id: String, new_label: String) -> void:
	if host.rename_branch(branch_id, new_label):
		notice("Renamed branch to %s" % new_label, "success")

func _on_branch_delete(branch_id: String, delete_subtree: bool) -> void:
	if host.delete_branch(branch_id, delete_subtree):
		if branch_id == last_alternative:
			last_alternative = ""
		branch_diff_result = {}
		notice("Deleted branch." if not delete_subtree else "Deleted branch and child branches.", "info")

func _on_run_horizon(target_at: int) -> void:
	if host.busy or host.frame.is_empty() or not pending.is_empty():
		return
	host.set_playing(false)
	if host.run_parallel_to(target_at):
		notice("Simulating unpaused branches in parallel…", "info")

func _on_branch_save_archive(branch_id: String) -> void:
	if branch_id != host.active_branch_id:
		_on_branch_selected(branch_id, -1)
	_on_project_action("export_archive")

func _open_branch_compare() -> void:
	show_page("History")
	if not host.frame.is_empty() and host.bridge.request_branch_comparison(host.frame.state_at):
		host.reading_analysis = true

func on_branches_updated(state_dict: Dictionary) -> void:
	if state_dict.is_empty():
		return
	timeline.update_branches(state_dict)
	var active_id := str(state_dict.get("active_id", "baseline"))
	var active_name := "Baseline"
	var active_color := 0
	for raw_b in state_dict.get("branches", []):
		var b: Dictionary = raw_b
		if str(b.get("id", "")) == active_id:
			active_name = str(b.get("name", active_id))
			active_color = int(b.get("color_idx", 0))
			break
	time_bar.update_branches(state_dict, active_name, active_color)
	analytics_drawer.record_branches_snapshot(state_dict)

func frame_selection_or_site() -> void:
	if host.frame.is_empty():
		return
	var plant := selected_plant()
	if not plant.is_empty():
		var h := maxf(float(plant.height_m), 1.0)
		plot.frame_point(plant.position + Vector3.UP * (h * 0.45), h * 1.4)
	elif target.get("kind") == "structure" and target.has("point"):
		plot.frame_point(target.point, 6.0)
	elif target.get("kind") == "ground" and target.has("point"):
		plot.frame_point(target.point, maxf(6.0, plot.field_cell_m * 3.0))
	else:
		var center_y: float = plot._terrain_height_at(plot.extent.x * 0.5, plot.extent.y * 0.5) if not plot.terrain_grid.is_empty() else plot.terrain_center_up
		var center := Vector3(plot.extent.x * 0.5, center_y, -plot.extent.y * 0.5)
		plot.frame_point(center, maxf(plot.extent.x, plot.extent.y) * 0.65)

func on_session_reloaded() -> void:
	pending = {}
	target = {}
	target_action = ""
	observed_hash = ""
	scene_observed_hash = ""
	last_alternative = ""
	sightline_result = {}
	probe_result = {}
	plant_water_result = {}
	climate_result = {}
	balance_result = {}
	branch_diff_result = {}
	stamping = false
	area_drawing = false
	sculpt_painting = false
	_sculpt_dragging = false
	close_tools()
	sculptor.configure(host.layout)
	plot.hide_brush_ring()
	files_ok = library.open(host.layout.source_sha256) == OK
	stock.configure(host.layout, library.directory if files_ok else "", species_library_entries)
	area_stock.configure_from(stock)
	if is_instance_valid(area_outline) and area_outline.get_parent() == null:
		plot.get_node("View").add_child(area_outline)
	if is_instance_valid(area_outline):
		area_outline.configure(host.layout)
		if not plot.terrain_grid.is_empty():
			area_outline.terrain = plot.terrain_grid
	if is_instance_valid(building) and building.get_parent() == null:
		plot.get_node("View").add_child(building)
	if is_instance_valid(selected_ring) and selected_ring.get_parent() == null:
		plot.get_node("View").add_child(selected_ring)
	if is_instance_valid(selected_ring):
		selected_ring.hide()
	sketch.replace_cells([])
	_last_analytics_hash = ""
	analytics_drawer.reset_for_layout(host.layout)
	set_timeline_open(false)
	time_bar.reconfigure(host.layout)
	timeline.reconfigure(host.layout, library)
	studio_bar.update_layout(host.layout, host.active_preset, host.active_label, host.active_project_path)
	studio_bar.set_overlay_mode(plot.overlay_mode)
	compass_rose.update_orientation(plot.orbit_yaw, plot.orbit_pitch, plot.orthographic, plot.is_plan_view())
	overlay_legend.update_legend(plot.last_overlay_legend)
	update_mouse_mode()

func set_timeline_open(open: bool) -> void:
	if open and host.frame.is_empty():
		return
	if open and analytics_drawer.visible:
		set_analytics_open(false)
	timeline.visible = open
	time_bar.set_expanded(open)
	if open:
		if not host.branches_state.is_empty():
			timeline.update_branches(host.branches_state)
		timeline.fit_to_parent()
	update_mouse_mode()
	_sync_floating_layout.call_deferred()

func toggle_time() -> void:
	set_timeline_open(not timeline.visible)

func toggle_tools_panel() -> void:
	if panel.visible:
		close_panel()
	else:
		open_last_tool()

func notice(message: String, tone := "info") -> void:
	last_notice = message
	toast_label.text = message
	toast_panel.add_theme_stylebox_override("panel", EditorTheme.toast_surface(tone))
	toast_panel.show()
	toast_timer = 7.5 if tone in ["warn", "error"] else 4.5
	_sync_floating_layout.call_deferred()

func dismiss_toast() -> void:
	toast_panel.hide()
	toast_timer = 0.0

func close_inspector() -> void:
	if is_instance_valid(building):
		building.hide()
	plot.clear_prune_preview()
	plot.clear_sightline()
	if target_action in ["Place building", "Crown Lift", "Prune", "Sightline"]:
		target_action = ""
	if is_instance_valid(selected_ring):
		selected_ring.hide()
	plot.highlight_ground_cell(-1)
	inspector.hide()
	if analytics_drawer.visible:
		_sync_floating_layout.call_deferred()
	update_mouse_mode()

func close_panel() -> void:
	area_drawing = false
	sculpt_painting = false
	_sculpt_dragging = false
	plot.hide_brush_ring()
	if page == "Site":
		plot.clear_sculpt_preview(sculptor.cohorts_dirty)
	panel.hide()
	plot.mark_cells({})
	menu.hide()
	_sync_floating_layout.call_deferred()
	update_mouse_mode()

func close_tools() -> void:
	close_inspector()
	close_panel()

func open_last_tool() -> void:
	show_page(page if not page.is_empty() else "Scene")

func inspect_target(hit: Dictionary) -> void:
	var prev_id: int = int(target.get("id", -1)) if target.get("kind") == "plant" else -1
	var next_id: int = int(hit.get("id", -1)) if hit.get("kind") == "plant" else -1
	target = hit
	target_action = ""
	sightline_result = {}
	probe_result = {}
	if prev_id != next_id:
		plant_water_result = {}
	inspector.reset_scroll()
	inspector.show()
	rebuild_inspector()
	if panel.visible and page == "Scene":
		_rebuild_scene_list()
	if analytics_drawer.visible:
		_sync_floating_layout.call_deferred()
	update_mouse_mode()

func rebuild_inspector() -> void:
	if is_instance_valid(selected_ring):
		selected_ring.hide()
	plot.highlight_ground_cell(-1)
	stock.collapse()
	clear_card(inspector, [stock, dose, zone, material_dose])
	inspection_readout = null
	sightline_readout = null
	sightline_occluders_box = null
	probe_readout = null
	plant_water_readout = null
	target_at = host.frame.at if not host.frame.is_empty() else -1
	target_page()
	inspector.fit.call_deferred()

func show_page(which: String) -> void:
	if host.frame.is_empty():
		return
	if page == "Area" and which != "Area":
		plot.mark_cells({})
		area_drawing = false
	elif page == "Site" and which != "Site":
		sculpt_painting = false
		_sculpt_dragging = false
		plot.clear_sculpt_preview(sculptor.cohorts_dirty)
	elif which == "Area" and building.visible:
		select_action("")
	page = which
	panel.reset_scroll()
	panel.show()
	for tab in page_buttons:
		page_buttons[tab].set_pressed_no_signal(tab == which)
	area_stock.collapse()
	clear_card(panel, [sketch, rate, carbon, area_stock, preview, area_name_input, view_name_input, surface_dose, scene_search])
	map_finish = null
	timeline_readout = null
	scene_list_box = null
	sculpt_status_lbl = null
	sculpt_discard_btn = null
	sculpt_apply_btn = null
	_scene_row_ids.clear()
	_scene_row_buttons.clear()
	climate_readout = null
	balance_readout = null
	branch_diff_readout = null
	match page:
		"Scene":
			scene_page()
		"Site":
			site_page()
		"Area":
			name_input = area_name_input
			area_page()
		"Views":
			name_input = view_name_input
			views_page()
		"History":
			history_page()
	panel.fit.call_deferred()
	_sync_floating_layout.call_deferred()
	update_mouse_mode()

# World clicks run after GUI dispatch. Buttons, menus, and text fields get first use.
func _unhandled_input(e: InputEvent) -> void:
	if not visible or host == null or host.frame.is_empty():
		return
	if not e is InputEventMouseButton or not e.pressed:
		return
	if e.button_index != MOUSE_BUTTON_LEFT:
		return
	var actively_drawing: bool = area_drawing and not preparing_treatment and not building.visible and not stamping
	var pixel: Vector2 = e.position
	if actively_drawing:
		ground_corner(pixel)
	elif sculpt_painting:
		var hit: Dictionary = plot.aim(false, pixel, true)
		if hit.get("kind") == "ground":
			if sculptor.has_cohort_landscape and sculptor.mode == "manage":
				_apply_landscape_manage_brush(float(hit.east), float(hit.north))
			else:
				_sculpt_dragging = true
				_apply_sculpt_stroke(float(hit.east), float(hit.north), 1.0)
	elif building.visible:
		var hit: Dictionary = plot.aim(false, pixel)
		if hit.get("kind") == "ground" and pending.is_empty():
			target = hit
			if inspection_readout != null:
				update_inspection(host.frame, {})
			building.anchor = hit.point
			building.refresh()
	elif stamping:
		stamp_tree(pixel)
	else:
		var hit: Dictionary = plot.aim(true, pixel)
		if not hit.is_empty():
			inspect_target(hit)
			if e.double_click and hit.get("kind") == "plant":
				frame_selection_or_site()
	get_viewport().set_input_as_handled()

func ground_corner(pixel: Vector2) -> void:
	var hit: Dictionary = plot.aim(false, pixel)
	if hit.get("kind") != "ground":
		return
	var click_point: Vector2 = plot.get_global_rect().get_center() if pixel == Vector2.INF else pixel
	if sketch.is_inside_tree():
		sketch.grab_focus()
	if sketch.vertices.size() >= 3:
		var first := area_outline.ground_point(sketch.vertices[0])
		if not plot.camera.is_position_behind(first) and click_point.distance_to(trace_pixel(first)) <= Sketch.CLOSE_RADIUS:
			finish_area()
			return
	sketch.add_corner(Vector2(hit.east, hit.north) / sketch.width_m)
	_refresh_mode_banner()

func _input(e: InputEvent) -> void:
	if not visible or host == null:
		return
	if sculpt_painting:
		if e is InputEventMouseButton and e.button_index == MOUSE_BUTTON_LEFT and not e.pressed:
			_sculpt_dragging = false
		elif e is InputEventMouseMotion:
			var hovered := get_viewport().gui_get_hovered_control()
			var over_ui: bool = hovered != null and hovered != plot and not hovered.is_ancestor_of(plot)
			if over_ui and not _sculpt_dragging:
				plot.hide_brush_ring()
			else:
				var hit: Dictionary = plot.aim(false, e.position, true)
				if hit.get("kind") == "ground":
					plot.show_brush_ring(float(hit.east), float(hit.north), sculptor.brush_radius_m, _sculpt_brush_color())
					if _sculpt_dragging:
						_apply_sculpt_stroke(float(hit.east), float(hit.north), 0.35)
				else:
					plot.hide_brush_ring()
	if not e is InputEventKey or not e.pressed or e.echo:
		return
	if menu.visible or rename_dialog.visible or timeline.dialog.visible or timeline.rename_branch_dialog.visible or timeline.delete_branch_dialog.visible or open_dialog.visible or save_dialog.visible or export_dialog.visible or csv_dialog.visible or report_dialog.visible or new_project_dialog.visible or settings_dialog.visible:
		return
	var focus := get_viewport().gui_get_focus_owner()
	if focus is LineEdit or focus is TextEdit:
		if e.keycode == KEY_ESCAPE:
			focus.release_focus()
			get_viewport().set_input_as_handled()
		return
	if e.is_command_or_control_pressed() and not e.alt_pressed:
		match e.keycode:
			KEY_N:
				_on_project_action("new_project")
				get_viewport().set_input_as_handled()
				return
			KEY_O:
				_on_project_action("open")
				get_viewport().set_input_as_handled()
				return
			KEY_S:
				_on_project_action("save_as" if e.shift_pressed else "save")
				get_viewport().set_input_as_handled()
				return
			KEY_COMMA:
				_on_project_action("settings")
				get_viewport().set_input_as_handled()
				return
			KEY_Q:
				_on_project_action("quit")
				get_viewport().set_input_as_handled()
				return
		return
	if e.alt_pressed or e.meta_pressed:
		return
	if e.keycode == KEY_ESCAPE:
		_handle_escape()
		get_viewport().set_input_as_handled()
		return
	if e.keycode == KEY_TAB:
		if stamping:
			stamping = false
			select_action("Plant")
		else:
			toggle_tools_panel()
		get_viewport().set_input_as_handled()
		return
	if area_drawing and not sketch.vertices.is_empty():
		match e.keycode:
			KEY_ENTER, KEY_KP_ENTER:
				finish_area()
				get_viewport().set_input_as_handled()
				return
			KEY_BACKSPACE:
				sketch.undo_corner()
				_refresh_mode_banner()
				get_viewport().set_input_as_handled()
				return
	if building.visible and e.keycode in [KEY_Q, KEY_E]:
		var delta_deg := -15.0 if e.keycode == KEY_Q else 15.0
		building.angle_deg = wrapf(building.angle_deg + delta_deg, -180.0, 180.0)
		building.refresh()
		if inspector.visible and target_action == "Place building":
			rebuild_inspector()
		get_viewport().set_input_as_handled()
		return
	match e.keycode:
		KEY_7, KEY_KP_7:
			plot.toggle_top_plan()
		KEY_O, KEY_KP_5:
			plot.set_orthographic(not plot.orthographic)
		KEY_N:
			plot.reset_north()
		KEY_C:
			frame_selection_or_site()
		KEY_B:
			if not host.frame.is_empty():
				_toggle_branch()
		KEY_G:
			if not host.frame.is_empty():
				toggle_analytics()
		KEY_T:
			toggle_time()
		KEY_V:
			if panel.visible and page == "Views":
				close_panel()
			else:
				show_page("Views")
		KEY_P:
			host.toggle_playback()
		KEY_F:
			if e.shift_pressed:
				host.step_backward()
			else:
				host.advance_time()
		KEY_BRACKETLEFT:
			time_bar.cycle_interval(false)
		KEY_BRACKETRIGHT:
			time_bar.cycle_interval(true)
		KEY_F1:
			toggle_help_popover()
		KEY_SLASH:
			if e.shift_pressed:
				toggle_help_popover()
			else:
				return
		_:
			return
	get_viewport().set_input_as_handled()

func _handle_escape() -> void:
	# Deterministic layered Escape stack across Orbit tools and drawers
	if help_popover.visible:
		set_help_open(false)
		return
	if stamping:
		stamping = false
		notice("Plant stamping finished.", "info")
		update_mouse_mode()
		return
	if area_drawing:
		area_drawing = false
		sketch.cancel_draft()
		if panel.visible and page == "Area":
			show_page("Area")
		else:
			update_mouse_mode()
		return
	if sculpt_painting:
		sculpt_painting = false
		_sculpt_dragging = false
		plot.hide_brush_ring()
		if panel.visible and page == "Site":
			show_page("Site")
		else:
			update_mouse_mode()
		return
	if building.visible:
		building.hide()
		if target_action == "Place building":
			target_action = ""
			rebuild_inspector()
		update_mouse_mode()
		return
	if timeline.visible:
		set_timeline_open(false)
		return
	if analytics_drawer.visible:
		set_analytics_open(false)
		return
	if panel.visible or inspector.visible:
		close_tools()
		return

func ready_to_act() -> bool:
	if not files_ok or not host.can_edit() or not pending.is_empty():
		notice("Wait for the current operation or seek to an earlier date within the scenario.", "warn")
		return false
	return true

func apply_plan(plan: Variant, title: String) -> bool:
	if not ready_to_act():
		return false
	var f: Dictionary = host.frame
	host.set_playing(false)
	var queued: bool = host.bridge.apply_editor_plan(f.at, f.managed, JSON.stringify(plan, "", false, true), library.directory)
	if queued:
		pending = {"kind": "branch", "name": title, "parent": f.manifest, "at": f.state_at}
		host.stage_plan(true)
		notice("Applying %s…" % title, "info")
	else:
		notice("Could not queue the intervention.", "error")
	return queued

func completed(reply: Dictionary) -> void:
	if reply.has("target_visibility"):
		var parsed: Variant = JSON.parse_string(str(reply.target_visibility))
		if typeof(parsed) == TYPE_DICTIONARY:
			sightline_result = parsed
			if sightline_readout != null and is_instance_valid(sightline_readout):
				_render_sightline_readout()
		return
	if reply.has("analysis_kind"):
		_handle_analysis_reply(str(reply.analysis_kind), str(reply.get("analysis_json", "")))
		return
	if pending.is_empty():
		return
	var request := pending
	pending = {}
	if reply.has("error") or reply.has("cancelled"):
		notice(str(reply.get("error", "Operation cancelled.")), "error")
		return
	if not reply.has("manifest"):
		return
	var text: String
	var tone := "success"
	if reply.managed:
		last_alternative = str(reply.get("branch_id", reply.manifest))
	if request.kind == "branch":
		var planted: int = request.get("stock_id", -1)
		var id := library.put(request, reply.manifest)
		var when := Time.get_datetime_string_from_unix_time(int(request.at + host.layout.step), true)
		text = "%s scheduled for %s UTC · Saved in Timeline" % [request.name, when] if not id.is_empty() else "Change scheduled · Could not save display name"
		if request.get("show_placement", false):
			close_inspector()
			if not id.is_empty():
				text = "Building placed · Press B to compare with Baseline"
		if planted >= 0 and stock.remember(planted) != OK:
			text += " · Could not save recent stock"
		branch_diff_result = {}
	elif request.kind == "fork":
		text = "Forked branch %s" % str(reply.get("branch_name", ""))
		branch_diff_result = {}
	elif request.kind == "checkpoint":
		var id := library.put(request)
		text = "Checkpoint saved." if not id.is_empty() else "Could not save checkpoint."
		if id.is_empty():
			tone = "warn"
	else:
		text = "Switched branch."
		branch_diff_result = {}
	notice(text, tone)
	if panel.visible and page in ["History", "Scene"]:
		show_page.call_deferred(page)

func _handle_analysis_reply(kind: String, raw_json: String) -> void:
	var parsed: Variant = JSON.parse_string(raw_json)
	if typeof(parsed) != TYPE_DICTIONARY:
		return
	match kind:
		"export_archive":
			var out_path := str(parsed.get("path", ""))
			if _pending_save_binds_path and not out_path.is_empty():
				_pending_save_binds_path = false
				host.active_project_path = out_path
				host.active_label = out_path.get_file()
				studio_bar.set_project_title(host.active_label, host.active_project_path)
				ProjectBuilder.record_recent(out_path, host.active_label, "archive", ProjectBuilder.describe_layout(host.layout, host.active_preset))
				notice("Saved archive to %s" % out_path.get_file(), "success")
			else:
				_pending_save_binds_path = false
				notice("Exported archive to %s" % out_path.get_file(), "success")
		"site_probe":
			probe_result = parsed
			if probe_readout != null and is_instance_valid(probe_readout):
				_render_site_probe()
		"plant_water_use":
			plant_water_result = parsed
			if plant_water_readout != null and is_instance_valid(plant_water_readout):
				_render_plant_water_use()
		"climate_summary":
			climate_result = parsed
			if climate_readout != null and is_instance_valid(climate_readout):
				_render_climate_summary()
		"interval_balance":
			balance_result = parsed
			if balance_readout != null and is_instance_valid(balance_readout):
				_render_interval_balance()
		"branch_comparison":
			branch_diff_result = parsed
			if branch_diff_readout != null and is_instance_valid(branch_diff_readout):
				_render_branch_diff()

func selected_plant() -> Dictionary:
	if target.get("kind") == "plant" and not host.frame.is_empty():
		var index: int = host.frame.plants.find_custom(func(p): return p.id == target.id)
		if index >= 0:
			return host.frame.plants[index]
	return {}

func _plant_health_status(plant: Dictionary) -> Array:
	if plant.has("bio_state"):
		var bio: Dictionary = plant.bio_state
		if bool(bio.get("dieback_triggered", false)):
			return ["Dieback", "danger"]
		var worst := minf(float(bio.get("water_stress_ema", 1.0)), float(bio.get("nitrogen_factor", 1.0)))
		if worst < 0.35:
			return ["Critical", "danger"]
		if worst < 0.60:
			return ["Stressed", "warn"]
	if bool(plant.get("canopy_dormant", false)):
		return ["Dormant", "info"]
	return ["Healthy", "accent"]

func _plant_diagnosis(plant: Dictionary) -> Array:
	if bool(plant.get("canopy_dormant", false)):
		return ["Dormant season — foliage paused until warm/wet window", "info"]
	if not plant.has("bio_state"):
		return ["", "neutral"]
	var bio: Dictionary = plant.bio_state
	if bool(bio.get("dieback_triggered", false)):
		return ["Severe dieback — prolonged drought or deep shade exceeded tolerance", "danger"]
	var w := float(bio.get("water_stress_ema", 1.0))
	var l := float(bio.get("light_share_ema", 1.0))
	var n := float(bio.get("nitrogen_factor", 1.0))
	if w < 0.35:
		return ["Severe water deficit — irrigate or apply surface mulch", "danger"]
	if w < 0.55:
		return ["Water-limited — irrigate or add organic mulch to slow evaporation", "warn"]
	if l < 0.32:
		return ["Shade-suppressed under taller canopy — prune overhead crowns", "warn"]
	if n < 0.70:
		return ["Low foliar N — fertilize or interplant a leguminous N-fixer", "warn"]
	if int(bio.get("frost_events", 0)) > 0:
		return ["Frost exposure recorded — consider sheltered microsite", "info"]
	return ["Thriving — balanced soil moisture, light, and nitrogen", "accent"]

func _is_n_fixing_plant(plant: Dictionary) -> bool:
	var hay := Labels.individual_title(plant, host.layout).to_lower()
	if plant.has("planting_record") and plant.planting_record is Dictionary:
		hay += " " + str(plant.planting_record.get("taxon", "")).to_lower()
	for genus in [
		"inga", "mimosa", "acacia", "anadenanthera", "albizia", "erythrina",
		"enterolobium", "piptadenia", "caesalpinia", "paubrasilia", "dalbergia",
		"dahlstedtia", "schizolobium",
		"phaseolus", "leucaena", "gliricidia", "trifolium", "clover", "lupin",
		"tachigali", "swartzia", "dipteryx", "pau-brasil", "bracatinga",
	]:
		if hay.contains(genus):
			return true
	return false

# --- Left Selection Inspector (Tier 2 Above-the-Fold + Tier 3 Collapsible Details) ---
func _rebuild_inspector_nav(kind_badge: String, badge_tone: String) -> void:
	for c in inspector.nav.get_children():
		inspector.nav.remove_child(c)
		c.queue_free()
	_badge(inspector.nav, kind_badge, badge_tone)
	var sp := Control.new()
	sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	inspector.nav.add_child(sp)
	if not target.is_empty():
		var ctr := _make_button(inspector.nav, "Center", frame_selection_or_site, "ghost")
		ctr.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		ctr.tooltip_text = "Center camera on selection (C)"
	var cls := _make_button(inspector.nav, "×", close_inspector, "ghost")
	cls.tooltip_text = "Close selection (Esc)"

func target_page() -> void:
	if host.frame.is_empty():
		return
	observed_hash = host.frame.hash
	target_stems = 0
	target_height = null
	var f: Dictionary = host.frame
	var plant := selected_plant()
	host.selected_id = plant.get("id", -1)
	if plot.selected_plant != host.selected_id:
		plot.selected_plant = host.selected_id
		plot.update_specimens(false)
	if target.is_empty():
		_rebuild_inspector_nav("SELECTION", "neutral")
		label(inspector.body, "Click a plant, the ground, or a building to inspect.")
		return
	if target.kind == "structure":
		_rebuild_inspector_nav("STRUCTURE", "info")
		var st_title := label(inspector.body, "Site Structure")
		st_title.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
		var pt: Vector3 = target.point
		_key_value_row(inspector.body, "Position", "%.1f m E · %.1f m N · %.1f m Up" % [pt.x, -pt.z, pt.y])
		inspector.body.add_child(HSeparator.new())
		var st_row := HFlowContainer.new()
		inspector.body.add_child(st_row)
		for verb in ["Sightline", "Probe"]:
			var ch := _make_button(st_row, verb, select_action.bind(verb), "pill")
			ch.toggle_mode = true
			ch.set_pressed_no_signal(verb == target_action)
		if target_action != "Sightline":
			plot.clear_sightline()
		match target_action:
			"Sightline":
				_sightline_page({})
			"Probe":
				_site_probe_page(pt.x, -pt.z, maxf(pt.y, 0.2))
		return
	if target.kind == "plant" and plant.is_empty():
		_rebuild_inspector_nav("PLANT", "neutral")
		label(inspector.body, "This plant is not present at the current date.")
		return
	if target.kind == "plant":
		selected_ring.position = plant.position + Vector3.UP * 0.035
		var diameter := clampf(float(plant.height_m) * 0.55, 0.35, 3.0)
		selected_ring.scale = Vector3(diameter, 1, diameter)
		selected_ring.show()
	elif target.kind == "ground" and target.has("point"):
		var pt: Vector3 = target.point
		var f_cell_m: float = float(plot.field_cell_m)
		var f_cols: int = int(plot.field_columns)
		var f_rows: int = int(plot.field_rows)
		var lift: float = maxf(0.04, f_cell_m * 0.003)
		selected_ring.position = pt + Vector3.UP * lift
		var ring_d: float = clampf(f_cell_m * 0.45, 0.65, maxf(2.4, f_cell_m * 0.55))
		selected_ring.scale = Vector3(ring_d, 1.0, ring_d)
		selected_ring.show()
		var gx: int = clampi(int(float(target.east) / f_cell_m), 0, f_cols - 1)
		var gy: int = clampi(int(float(target.north) / f_cell_m), 0, f_rows - 1)
		var g_cell: int = gx + gy * f_cols
		plot.highlight_ground_cell(g_cell)
		if bool(host.layout.get("has_cohort_landscape", false)):
			_build_landscape_cell_inspector(g_cell, f)
			return

	var is_plant := not plant.is_empty()
	_rebuild_inspector_nav("PLANT" if is_plant else "GROUND", "accent" if is_plant else "neutral")

	# Header title + status chip
	var title_row := HBoxContainer.new()
	title_row.add_theme_constant_override("separation", 6)
	inspector.body.add_child(title_row)
	var title_lbl := Label.new()
	title_lbl.text = Labels.individual_title(plant, host.layout) if is_plant else "Ground"
	title_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	title_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	title_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
	title_row.add_child(title_lbl)
	if is_plant:
		var st := _plant_health_status(plant)
		_badge(title_row, st[0], st[1])
		var diag := _plant_diagnosis(plant)
		if not str(diag[0]).is_empty():
			var diag_l := label(inspector.body, str(diag[0]))
			diag_l.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
			var diag_col := EditorTheme.ACCENT if diag[1] == "accent" else (EditorTheme.DANGER if diag[1] == "danger" else (EditorTheme.WARN if diag[1] == "warn" else (EditorTheme.INFO if diag[1] == "info" else EditorTheme.TEXT_MUTED)))
			diag_l.add_theme_color_override("font_color", diag_col)
		var is_recruit: bool = plant.get("maternal_plant") != null or plant.get("seed_lot") != null
		var is_fixer: bool = _is_n_fixing_plant(plant)
		if is_recruit or is_fixer:
			var tag_row := HFlowContainer.new()
			tag_row.add_theme_constant_override("h_separation", 4)
			inspector.body.add_child(tag_row)
			if is_recruit:
				_badge(tag_row, "Natural Recruit", "info")
			if is_fixer:
				_badge(tag_row, "N-Fixing Legume", "accent")

	# Core Vitals (compact, scannable, tabular)
	if is_plant:
		target_stems = plant.stems
		target_height = _key_value_row(inspector.body, "Height", "%.2f m" % float(plant.height_m))
		if plant.stems > 1:
			_key_value_row(inspector.body, "Stems", "%d" % int(plant.stems))
		if plant.has("organs") and float(plant.organs.get("crown_area_m2", 0.0)) > 0.01:
			_key_value_row(inspector.body, "Crown area", "%.2f m²" % float(plant.organs.crown_area_m2))
		target_position = _key_value_row(inspector.body, "Position", "")
	else:
		target_position = _key_value_row(inspector.body, "Position", "")
		if host.layout.has("site_soil"):
			var soil_info: Dictionary = host.layout.site_soil
			var soil_val := "%.0f mm PAW (%d layers)" % [float(soil_info.mean_plant_available_mm), int(soil_info.layers)]
			if soil_info.total_depth_m != null:
				soil_val = "%.2f m · %.0f mm PAW (%d layers)" % [float(soil_info.total_depth_m), float(soil_info.mean_plant_available_mm), int(soil_info.layers)]
			var soil_notes := PackedStringArray(["Stored at field capacity: %.0f mm" % float(soil_info.mean_capacity_mm)])
			if soil_info.has("texture"):
				soil_notes.append("Texture: " + str(soil_info.texture))
			if soil_info.has("source"):
				soil_notes.append("Source: " + str(soil_info.source))
			_key_value_row(inspector.body, "Soil", soil_val, "\n".join(soil_notes))
		if target.has("east") and target.has("north"):
			var gc_cell := clampi(int(float(target.east) / float(host.layout.cell_m)) + int(float(target.north) / float(host.layout.cell_m)) * int(host.layout.columns), 0, maxi(0, int(host.layout.columns) * int(host.layout.rows) - 1))
			var soil_tex_id: String = str(host.layout.get("soil_texture", ""))
			if not soil_tex_id.is_empty():
				_key_value_row(inspector.body, "Soil texture", soil_tex_id.replace("_", " ").capitalize())
			var act_c_arr: PackedFloat64Array = f.get("active_topsoil_c_m2", PackedFloat64Array())
			var eff_cap_arr: PackedFloat64Array = f.get("effective_capacity_m", PackedFloat64Array())
			var base_cap_arr: PackedFloat64Array = host.layout.get("surface_capacity_m", PackedFloat64Array())
			if gc_cell < act_c_arr.size():
				var org_c: float = float(act_c_arr[gc_cell])
				# Convert active C (mol C/m²) in top 0.30 m (~405 kg/m² mineral soil) to approximate % SOM
				var som_pct: float = (org_c * 0.012011 * 1.9 / 405.0) * 100.0
				var q_lbl: String = "Barren" if org_c < 10.0 else ("Poor" if org_c < 45.0 else ("Moderate" if org_c < 110.0 else "Rich Humus"))
				var q_role: String = "danger" if org_c < 10.0 else ("warn" if org_c < 45.0 else ("neutral" if org_c < 110.0 else "accent"))
				var org_row := HBoxContainer.new()
				org_row.add_theme_constant_override("separation", 6)
				inspector.body.add_child(org_row)
				var ok_l := Label.new()
				ok_l.text = "Organic mass"
				ok_l.custom_minimum_size.x = 104
				ok_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
				ok_l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
				org_row.add_child(ok_l)
				var ov_l := Label.new()
				ov_l.text = "%.1f mol C/m² (~%.1f%%)" % [org_c, som_pct]
				ov_l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
				ov_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
				EditorTheme.apply_tnum(ov_l)
				org_row.add_child(ov_l)
				_badge(org_row, q_lbl, q_role)
			if gc_cell < eff_cap_arr.size():
				var eff_mm: float = float(eff_cap_arr[gc_cell]) * 1000.0
				var base_mm: float = float(base_cap_arr[gc_cell]) * 1000.0 if gc_cell < base_cap_arr.size() else eff_mm
				var bonus_mm: float = maxf(0.0, eff_mm - base_mm)
				var cap_txt := "%.0f mm (+%.0f mm humus)" % [eff_mm, bonus_mm] if bonus_mm >= 0.5 else "%.0f mm" % eff_mm
				_key_value_row(inspector.body, "Topsoil cap.", cap_txt, "Effective surface water-holding capacity including organic-matter retention bonus (Rawls et al. 2003).")
			var leached_n: int = int(f.get("leached_mg_n", 0))
			if leached_n > 0:
				_key_value_row(inspector.body, "Leached N", "%d mg N (plot total)" % leached_n, "Cumulative mineral nitrate leached below the active topsoil by percolation.")
			if f.has("groundcover_cover"):
				var gc_cov: PackedFloat32Array = f.groundcover_cover
				var gc_h: PackedFloat32Array = f.get("groundcover_height_m", PackedFloat32Array())
				var gc_mul: PackedFloat32Array = f.get("groundcover_mulch", PackedFloat32Array())
				if gc_cell < gc_cov.size():
					var h_cm := (float(gc_h[gc_cell]) * 100.0) if gc_cell < gc_h.size() else 0.0
					_key_value_row(inspector.body, "Clonal turf", "%.0f%% cover · %.0f cm" % [float(gc_cov[gc_cell]) * 100.0, h_cm])
				if gc_cell < gc_mul.size():
					_key_value_row(inspector.body, "Surface mulch", "%.0f%% cover (evap shield)" % [float(gc_mul[gc_cell]) * 100.0])
			if f.has("seeds_by_cell"):
				var sc_arr: PackedInt64Array = f.seeds_by_cell
				if gc_cell < sc_arr.size() and int(sc_arr[gc_cell]) > 0:
					_key_value_row(inspector.body, "Soil seeds", "%d seeds in bank" % int(sc_arr[gc_cell]))

	# Physiology Meters (always visible on plants)
	phys_bars.clear()
	phys_meta = null
	if is_plant and (plant.has("bio_state") or plant.has("organs")):
		inspector.body.add_child(HSeparator.new())
		_section_caption(inspector.body, "Physiology")
		if plant.has("bio_state"):
			phys_bars["water"] = _add_phys_meter(inspector.body, "Water")
			phys_bars["light"] = _add_phys_meter(inspector.body, "Light")
			phys_bars["nitrogen"] = _add_phys_meter(inspector.body, "Foliar N")
		phys_bars["reserve"] = _add_phys_meter(inspector.body, "Reserve")
		phys_meta = label(inspector.body, "")
		phys_meta.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		phys_meta.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		EditorTheme.apply_tnum(phys_meta)

	# Above-the-fold Action Strip (immediately reachable without scrolling!)
	inspector.body.add_child(HSeparator.new())
	var row := HFlowContainer.new()
	inspector.body.add_child(row)
	var actions := PackedStringArray()
	if not is_plant:
		if not host.layout.templates.is_empty() or not species_library_entries.is_empty():
			actions.append("Plant")
		actions.append_array(["Water", "Fertilize", "Amend", "Mow", "Mulch", "Place building", "Sightline", "Probe"])
	else:
		actions.append_array(["Water", "Fertilize", "Prune", "Sightline", "More"])
		actions.append("Thin stems" if plant.stems > 1 else "Remove")
	for verb in actions:
		var caption := "Build" if verb == "Place building" else verb
		var active_match := (verb == target_action) or (verb == "Prune" and target_action == "Crown Lift")
		var role := "danger" if verb in ["Remove", "Thin stems"] and active_match else "pill"
		var choice := _make_button(row, caption, select_action.bind(verb), role)
		choice.toggle_mode = true
		choice.set_pressed_no_signal(active_match)
		if verb in ["Remove", "Thin stems"] and not active_match:
			choice.add_theme_color_override("font_color", EditorTheme.DANGER)

	if target_action not in ["Crown Lift", "Prune"] or (target_action == "Prune" and prune_mode != "crown"):
		plot.clear_prune_preview()
	if target_action != "Sightline":
		plot.clear_sightline()

	# Active Action Form
	match target_action:
		"Water":
			_water_action_page()
		"Fertilize":
			_fertilize_action_page()
		"Amend":
			_amend_action_page()
		"Mow":
			_mow_action_page()
		"Mulch":
			_mulch_action_page()
		"Plant":
			_plant_action_page(f)
		"Place building":
			building_page()
		"Prune":
			_prune_action_page(plant)
		"Crown Lift":
			prune_mode = "crown"
			_prune_action_page(plant)
		"Sightline":
			_sightline_page(plant)
		"Probe":
			_site_probe_page(float(target.east), float(target.north), probe_height_m)
		"More":
			_plant_more_page(plant)
		"Thin stems", "Remove":
			_remove_action_page(plant)

	# Core live readout + Tier-3 Collapsible Details & Provenance
	inspector.body.add_child(HSeparator.new())
	inspection_readout = label(inspector.body, "")
	inspection_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	inspection_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(inspection_readout)

	if is_plant:
		_disclosure_header(inspector.body, "Details & Provenance", details_open, func():
			details_open = not details_open
			rebuild_inspector()
		)
		if details_open:
			_append_plant_provenance(plant)

	update_inspection(f, plant)

func _ensure_landscape_cohorts_loaded() -> bool:
	if not sculptor.has_cohort_landscape:
		return false
	if host.frame.has("landscape_soil_class"):
		sculptor.configure_landscape_soil_classes(host.frame.landscape_soil_class)
	if not sculptor.cohorts_loaded:
		return sculptor.load_landscape_cohorts_from_source(host.active_source_bytes, host.bridge)
	return true

func _build_landscape_cell_inspector(cell_idx: int, f: Dictionary) -> void:
	_rebuild_inspector_nav("FOREST CELL", "accent")
	var det: Dictionary = host.bridge.landscape_cell_details(cell_idx)
	if det.is_empty():
		label(inspector.body, "Forest cell #%d data unavailable." % cell_idx)
		return
	var editable_baseline: bool = not host.active_source_bytes.is_empty() and _ensure_landscape_cohorts_loaded()
	var area_ha: float = pow(float(plot.field_cell_m), 2.0) / 10000.0
	var mg_factor: float = 12.011e-6 / maxf(area_ha, 1e-6)
	var c_east: float = (float(det.col) + 0.5) * float(plot.field_cell_m)
	var c_north: float = (float(det.row) + 0.5) * float(plot.field_cell_m)
	var elev_m: float = plot._terrain_height_at(c_east, c_north) if not plot.terrain_grid.is_empty() else float(det.get("elevation_m", 0.0))
	var title_lbl := Label.new()
	title_lbl.text = "Forest Cell (%d, %d)" % [int(det.col), int(det.row)]
	title_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
	inspector.body.add_child(title_lbl)

	# Show draft cohorts when user has pending composition edits on this baseline; otherwise live frame cohorts.
	var show_draft: bool = editable_baseline and sculptor.cohorts_dirty
	var cohorts: Array = sculptor.get_cell_cohorts(cell_idx) if show_draft else det.get("cohorts", [])
	var live_mol_c := 0.0
	var total_st := 0
	for item in cohorts:
		var c: Dictionary = item
		live_mol_c += float(c.get("total_mol_c", float(c.get("leaf_mol_c", 0.0)) + float(c.get("wood_mol_c", 0.0)) + float(c.get("root_mol_c", 0.0)) + float(c.get("reserve_mol_c", 0.0))))
		total_st += int(c.get("stems", 0))

	_key_value_row(inspector.body, "Cell area", "%.2f ha (%d × %d m)" % [area_ha, int(plot.field_cell_m), int(plot.field_cell_m)])
	_key_value_row(inspector.body, "Elevation", "%.1f m" % elev_m)
	_key_value_row(inspector.body, "Soil class", str(det.soil_name))
	_key_value_row(inspector.body, "Soil water", "%.1f / %.0f mm" % [float(det.soil_water_m) * 1000.0, float(det.soil_capacity_m) * 1000.0])
	_key_value_row(inspector.body, "Live biomass", "%.1f Mg C/ha" % (live_mol_c * mg_factor))
	_key_value_row(inspector.body, "Total stems", "%d stems" % total_st)
	var fuel_mg := (float(det.litter_mol_c) + float(det.dead_wood_mol_c)) * mg_factor
	_key_value_row(inspector.body, "Surface fuel", "%.1f Mg C/ha (litter + CWD)" % fuel_mg)
	inspector.body.add_child(HSeparator.new())
	var cap_txt := "Draft Cohorts (%d / %d)" % [cohorts.size(), SiteSculptor.MAX_COHORTS_PER_CELL] if show_draft else "Active Cohorts (%d / %d)" % [cohorts.size(), SiteSculptor.MAX_COHORTS_PER_CELL]
	_section_caption(inspector.body, cap_txt)
	if cohorts.is_empty():
		var empty_l := label(inspector.body, "Open gap / clearing (no tally-size cohorts).")
		empty_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		empty_l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	else:
		var sp_meta: Array = sculptor.landscape_species
		for ci in cohorts.size():
			var c: Dictionary = cohorts[ci]
			var sp_i := int(c.get("species", 0))
			var sp_name := str(c.get("taxon", ""))
			if sp_name.is_empty() and sp_i >= 0 and sp_i < sp_meta.size():
				sp_name = str((sp_meta[sp_i] as Dictionary).get("taxon", "Species %d" % sp_i))
			var tot_c := float(c.get("total_mol_c", float(c.get("leaf_mol_c", 0.0)) + float(c.get("wood_mol_c", 0.0)) + float(c.get("root_mol_c", 0.0)) + float(c.get("reserve_mol_c", 0.0))))
			var c_mg := tot_c * mg_factor
			var c_row := HBoxContainer.new()
			c_row.add_theme_constant_override("separation", 4)
			inspector.body.add_child(c_row)
			var k_lbl := Label.new()
			k_lbl.text = sp_name
			k_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			k_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
			k_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
			k_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
			c_row.add_child(k_lbl)
			var v_lbl := Label.new()
			v_lbl.text = "%d yr · %d st · %.0f Mg" % [int(c.age_years), int(c.stems), c_mg]
			v_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
			v_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
			EditorTheme.apply_tnum(v_lbl)
			c_row.add_child(v_lbl)
			if editable_baseline:
				var del_i := ci
				var rm_b := _make_button(c_row, "×", func():
					if sculptor.remove_cohort_from_cell(cell_idx, del_i):
						plot.preview_landscape_composition(sculptor.build_live_landscape_arrays())
						_update_sculpt_status_label()
						rebuild_inspector()
				, "ghost")
				rm_b.tooltip_text = "Remove this cohort from cell (%d, %d)" % [int(det.col), int(det.row)]

	# Mid-run t > 0 silvicultural & firebreak actions (branches live without rebuilding from t = 0!)
	inspector.body.add_child(HSeparator.new())
	_section_caption(inspector.body, "Mid-Run Action (Branches at Current Year)")
	var ls_species: Array = host.layout.get("landscape_species", [])
	if not ls_species.is_empty():
		var enr_sp_opt := OptionButton.new()
		for i in ls_species.size():
			var sd: Dictionary = ls_species[i]
			enr_sp_opt.add_item(str(sd.get("taxon", "Species %d" % i)), i)
		cell_add_species_idx = clampi(cell_add_species_idx, 0, ls_species.size() - 1)
		enr_sp_opt.select(cell_add_species_idx)
		enr_sp_opt.item_selected.connect(func(idx: int): cell_add_species_idx = idx)
		input_row(inspector.body, "Species", enr_sp_opt)
	var mr_row1 := HBoxContainer.new()
	mr_row1.add_theme_constant_override("separation", 4)
	inspector.body.add_child(mr_row1)
	var thin_b := _make_button(mr_row1, "Thin 40%", func():
		apply_events({"kind": "landscape_manage", "cells": [cell_idx], "intervention": {"kind": "selective_thin", "removal_fraction": 0.4, "wood_export_fraction": 0.8}}, "Selective thin (%d,%d)" % [int(det.col), int(det.row)])
	, "secondary")
	thin_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	thin_b.tooltip_text = "Selectively thin 40% of stems in this cell and export 80% timber on a Managed branch"
	var enr_b := _make_button(mr_row1, "Enrich +180", func():
		var sp_idx := clampi(cell_add_species_idx, 0, maxi(0, ls_species.size() - 1))
		apply_events({"kind": "landscape_manage", "cells": [cell_idx], "intervention": {"kind": "enrich_plant", "species": sp_idx, "stems_per_cell": 180, "age_years": 12}}, "Enrich plant (%d,%d)" % [int(det.col), int(det.row)])
	, "secondary")
	enr_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	enr_b.tooltip_text = "Enrichment-plant 180 stems (12 yr) of the selected species into this cell on a Managed branch"
	var mr_row2 := HBoxContainer.new()
	mr_row2.add_theme_constant_override("separation", 4)
	inspector.body.add_child(mr_row2)
	var fb_b := _make_button(mr_row2, "Cut Firebreak", func():
		apply_events({"kind": "landscape_manage", "cells": [cell_idx], "intervention": {"kind": "cut_firebreak"}}, "Cut firebreak (%d,%d)" % [int(det.col), int(det.row)])
	, "secondary")
	fb_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	fb_b.tooltip_text = "Clear live stand and 85% of surface fuel to establish a mineral-soil firebreak"
	var pb_b := _make_button(mr_row2, "Presc. Burn", func():
		apply_events({"kind": "landscape_manage", "cells": [cell_idx], "intervention": {"kind": "prescribed_burn", "severity": 1}}, "Prescribed burn (%d,%d)" % [int(det.col), int(det.row)])
	, "secondary")
	pb_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	pb_b.tooltip_text = "Run a low-severity controlled fuel-reduction burn in this cell"

	if editable_baseline and not sculptor.landscape_species.is_empty():
		inspector.body.add_child(HSeparator.new())
		_section_caption(inspector.body, "Edit Cell Composition (Up to 16 Mixed Cohorts)")
		var age_sb := SpinBox.new()
		age_sb.min_value = 1
		age_sb.max_value = 280
		age_sb.step = 1
		age_sb.suffix = " yr"
		age_sb.value = cell_add_age_yr
		age_sb.value_changed.connect(func(v: float): cell_add_age_yr = int(v))
		input_row(inspector.body, "Cohort age", age_sb)

		var st_sb := SpinBox.new()
		st_sb.min_value = 5.0
		st_sb.max_value = 1200.0
		st_sb.step = 5.0
		st_sb.suffix = " /ha"
		st_sb.value = cell_add_stems_ha
		st_sb.value_changed.connect(func(v: float): cell_add_stems_ha = v)
		input_row(inspector.body, "Density", st_sb)

		var edit_btns := HBoxContainer.new()
		edit_btns.add_theme_constant_override("separation", 6)
		inspector.body.add_child(edit_btns)
		var add_b := _make_button(edit_btns, "+ Add Cohort", func():
			if sculptor.add_cohort_to_cell(cell_idx, cell_add_species_idx, cell_add_age_yr, cell_add_stems_ha):
				plot.preview_landscape_composition(sculptor.build_live_landscape_arrays())
				_update_sculpt_status_label()
				rebuild_inspector()
		, "secondary")
		add_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var clr_b := _make_button(edit_btns, "Clear Cell", func():
			if sculptor.clear_cell_cohorts(cell_idx):
				plot.preview_landscape_composition(sculptor.build_live_landscape_arrays())
				_update_sculpt_status_label()
				rebuild_inspector()
		, "secondary")
		clr_b.disabled = cohorts.is_empty()

		if sculptor.cohorts_dirty:
			var commit_row := HBoxContainer.new()
			commit_row.add_theme_constant_override("separation", 6)
			inspector.body.add_child(commit_row)
			_make_button(commit_row, "Discard", func():
				_discard_sculpt_changes()
				rebuild_inspector()
			, "secondary")
			var app_b := _make_button(commit_row, "Apply Composition", _apply_sculpt_changes, "primary")
			app_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL

	var seedlings: PackedInt64Array = det.get("seedlings", PackedInt64Array())
	var sd_sum := 0
	for s in seedlings:
		sd_sum += int(s)
	if sd_sum > 0:
		_key_value_row(inspector.body, "Seedling bank", "%d seedlings" % sd_sum)
	var lt: Dictionary = f.get("landscape_totals", {})
	var pjson: String = str(lt.get("process_states_json", ""))
	if not pjson.is_empty():
		var pstates: Variant = JSON.parse_string(pjson)
		if typeof(pstates) == TYPE_DICTIONARY and not pstates.is_empty():
			inspector.body.add_child(HSeparator.new())
			_section_caption(inspector.body, "Landscape Disturbances (Cumulative)")
			_append_landscape_disturbances(inspector.body, pstates)

func _append_landscape_disturbances(parent: Control, pstates: Dictionary) -> void:
	for k in pstates:
		var val: Variant = pstates[k]
		if typeof(val) != TYPE_DICTIONARY:
			continue
		var d: Dictionary = val
		if str(k).begins_with("landscape-fire"):
			_key_value_row(parent, "Wildfire", "%d events · %d burned cells" % [int(d.get("cumulative_events", 0)), int(d.get("cumulative_burned_cells", 0))])
		elif str(k).begins_with("landscape-wind"):
			_key_value_row(parent, "Windthrow", "%d storms · %d cells" % [int(d.get("cumulative_events", 0)), int(d.get("cumulative_affected_cells", 0))])
		elif str(k).begins_with("landscape-harvest"):
			var exp_mg := float(d.get("cumulative_exported_wood_mol_c", 0.0)) * 12.011e-6
			_key_value_row(parent, "Timber harvest", "%d stands · %.0f Mg C" % [int(d.get("cumulative_harvested_stands", 0)), exp_mg])

func _append_plant_provenance(plant: Dictionary) -> void:
	var stem: Dictionary = host.layout.initial_inventory.get(plant.id, {})
	if stem.has("previous_dbh") and not plant.has("planting_record"):
		var prior: Dictionary = stem.previous_dbh
		var tip := "%s · %s\n%s · %s\nMeasured at %s m on the stem" % [
			Time.get_date_string_from_unix_time(prior.at), prior.source,
			Time.get_date_string_from_unix_time(prior.opening_at), stem.source, stem.dbh_height_m,
		]
		_key_value_row(inspector.body, "Measured DBH", "%s → %s cm" % [prior.cm, stem.dbh_cm], tip)
	if plant.has("rooting_depth_m"):
		_key_value_row(inspector.body, "Rooting depth", "%.2f m" % float(plant.rooting_depth_m))
	if stem.has("aboveground_dry_kg"):
		_key_value_row(inspector.body, "Aboveground mass", "%.1f kg dry" % float(stem.aboveground_dry_kg), str(stem.get("biomass_support", "")))
	if plant.has("tracked_mg_n") and int(plant.tracked_mg_n) > 0:
		_key_value_row(inspector.body, "Tracked nitrogen", "%d mg N" % int(plant.tracked_mg_n))
	if plant.has("maternal_plant"):
		_key_value_row(inspector.body, "Recruited from", "Plant #%d" % int(plant.maternal_plant))
	if host.layout.has("growth_calibration"):
		var cal: Dictionary = host.layout.growth_calibration
		var tip := "Fitted capacity %.2f µmol m⁻² s⁻¹ (×%.2f)\nMeasured %.2f vs simulated %.2f cm/yr over %.0f yr · in-sample RMSE %.2f cm/yr" % [
			float(cal.fitted_gross_capacity_umol_co2_m2_s), float(cal.pace_multiplier),
			float(cal.mean_observed_cm_per_year), float(cal.mean_simulated_cm_per_year),
			float(cal.simulated_years), float(cal.rmse_cm_per_year),
		]
		_key_value_row(inspector.body, "Growth pace", "Fitted (%d local trees)" % int(cal.fitted_trees), tip)
	else:
		_key_value_row(inspector.body, "Growth pace", "Uncalibrated", "Generic leaf parameters. Calibration requires at least 10 tagged trees with two diameter visits >= 1 year apart.")

# --- Inspector Action Sub-Pages ---
func _water_action_page() -> void:
	if dose.text.is_empty():
		dose.text = "20"
	input_row(inspector.body, "Volume (L)", dose)
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 4)
	inspector.body.add_child(chips)
	for preset_l in ["5", "20", "50", "100"]:
		var ch := _make_button(chips, preset_l + " L", func(): dose.text = preset_l, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var areas: PackedInt64Array = host.layout.get("irrigation_areas", PackedInt64Array())
	if not areas.is_empty():
		var tgt := OptionButton.new()
		tgt.focus_mode = Control.FOCUS_NONE
		tgt.add_item("Selected point", -1)
		var sel := 0
		for a_id in areas:
			tgt.add_item("Irrigation zone #%d" % int(a_id), int(a_id))
			if int(a_id) == water_area_id:
				sel = tgt.item_count - 1
		tgt.select(sel)
		tgt.item_selected.connect(func(i): water_area_id = tgt.get_item_id(i))
		input_row(inspector.body, "Target", tgt)
	else:
		water_area_id = -1
	_disclosure_header(inspector.body, "Repeat schedule", water_schedule_open, func():
		water_schedule_open = not water_schedule_open
		rebuild_inspector()
	)
	if water_schedule_open:
		var apps := SpinBox.new()
		apps.min_value = 1
		apps.max_value = 120
		apps.value = water_applications
		apps.value_changed.connect(func(v): water_applications = int(v))
		input_row(inspector.body, "Applications", apps)
		var iv_row := HBoxContainer.new()
		iv_row.add_theme_constant_override("separation", 4)
		var iv_n := SpinBox.new()
		iv_n.min_value = 1
		iv_n.max_value = 90
		iv_n.value = water_interval_count
		iv_n.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		iv_n.value_changed.connect(func(v): water_interval_count = int(v))
		iv_row.add_child(iv_n)
		var iv_u := OptionButton.new()
		iv_u.focus_mode = Control.FOCUS_NONE
		for u in [["hours", 3600], ["days", 86400], ["weeks", 604800]]:
			iv_u.add_item(u[0], u[1])
		iv_u.select(0 if water_interval_unit == 3600 else (2 if water_interval_unit == 604800 else 1))
		iv_u.item_selected.connect(func(i): water_interval_unit = iv_u.get_item_id(i))
		iv_row.add_child(iv_u)
		input_row(inspector.body, "Every", iv_row)
	_make_button(inspector.body, "Apply water", water_target, "primary")

func _fertilize_action_page() -> void:
	if material_dose.text.is_empty():
		material_dose.text = "500"
	input_row(inspector.body, "Mineral N (mg)", material_dose)
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 4)
	inspector.body.add_child(chips)
	for preset_mg in ["100", "500", "2000"]:
		var ch := _make_button(chips, preset_mg + " mg", func(): material_dose.text = preset_mg, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_make_button(inspector.body, "Apply nitrogen", apply_nitrogen.bind(material_dose), "primary")

func _cells_in_radius(east_m: float, north_m: float, radius_m: float, cols: int, rows: int, cell_m: float) -> Array:
	var out: Array = []
	var cx := clampi(int(east_m / cell_m), 0, cols - 1)
	var cy := clampi(int(north_m / cell_m), 0, rows - 1)
	if radius_m <= 0.01:
		return [cy * cols + cx]
	var r2 := radius_m * radius_m
	var span := ceili(radius_m / cell_m) + 1
	for gy in range(maxi(0, cy - span), mini(rows, cy + span + 1)):
		var cn := (float(gy) + 0.5) * cell_m
		for gx in range(maxi(0, cx - span), mini(cols, cx + span + 1)):
			var ce := (float(gx) + 0.5) * cell_m
			var de := ce - east_m
			var dn := cn - north_m
			if de * de + dn * dn <= r2:
				out.append(gy * cols + gx)
	if out.is_empty():
		out.append(cy * cols + cx)
	return out

func _mow_action_page() -> void:
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 3)
	inspector.body.add_child(chips)
	for spec in [["Lawn 5 cm", 5.0], ["Trim 8 cm", 8.0], ["Weed 1 cm", 1.0]]:
		var h_cm: float = spec[1]
		var ch := _make_button(chips, spec[0], func():
			mow_height_cm = h_cm
			rebuild_inspector()
		, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var h_sb := SpinBox.new()
	h_sb.min_value = 0.5
	h_sb.max_value = 40.0
	h_sb.step = 0.5
	h_sb.suffix = " cm"
	h_sb.value = mow_height_cm
	h_sb.value_changed.connect(func(v: float): mow_height_cm = v)
	input_row(inspector.body, "Cut height", h_sb)
	var r_sb := SpinBox.new()
	r_sb.min_value = 0.0
	r_sb.max_value = 25.0
	r_sb.step = 0.5
	r_sb.suffix = " m"
	r_sb.value = mow_radius_m
	r_sb.value_changed.connect(func(v: float): mow_radius_m = v)
	input_row(inspector.body, "Radius", r_sb)
	var rm_cb := CheckBox.new()
	rm_cb.focus_mode = Control.FOCUS_NONE
	rm_cb.text = "Export clippings off-site (unchecked = mulch-mow)"
	rm_cb.button_pressed = mow_remove_clippings
	rm_cb.toggled.connect(func(v: bool): mow_remove_clippings = v)
	inspector.body.add_child(rm_cb)
	_make_button(inspector.body, "Apply Mow / Weed", func():
		var cells := _cells_in_radius(float(target.east), float(target.north), mow_radius_m, int(host.layout.columns), int(host.layout.rows), float(host.layout.cell_m))
		apply_events({
			"kind": "mow_ground",
			"cells": cells,
			"target_height_m": mow_height_cm / 100.0,
			"remove_clippings": mow_remove_clippings,
		}, "Mow / Weed %.0f cm (%d cells)" % [mow_height_cm, cells.size()])
	, "primary")

func _mulch_action_page() -> void:
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 3)
	inspector.body.add_child(chips)
	for spec in [["Light 3 cm", 45.0], ["Standard 6 cm", 95.0], ["Heavy 10 cm", 150.0]]:
		var dose_c: float = spec[1]
		var ch := _make_button(chips, spec[0], func():
			mulch_mol_c_m2 = dose_c
			rebuild_inspector()
		, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var d_sb := SpinBox.new()
	d_sb.min_value = 10.0
	d_sb.max_value = 250.0
	d_sb.step = 5.0
	d_sb.suffix = " mol C/m²"
	d_sb.value = mulch_mol_c_m2
	d_sb.value_changed.connect(func(v: float): mulch_mol_c_m2 = v)
	input_row(inspector.body, "Mulch load", d_sb)
	var r_sb := SpinBox.new()
	r_sb.min_value = 0.0
	r_sb.max_value = 25.0
	r_sb.step = 0.5
	r_sb.suffix = " m"
	r_sb.value = mulch_radius_m
	r_sb.value_changed.connect(func(v: float): mulch_radius_m = v)
	input_row(inspector.body, "Radius", r_sb)
	var tip := label(inspector.body, "Reduces bare-soil evaporation up to 65% and suppresses clonal weed expansion as it slowly decays.")
	tip.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	tip.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	_make_button(inspector.body, "Apply Organic Mulch", func():
		var cells := _cells_in_radius(float(target.east), float(target.north), mulch_radius_m, int(host.layout.columns), int(host.layout.rows), float(host.layout.cell_m))
		apply_events({
			"kind": "apply_mulch",
			"cells": cells,
			"mol_c_per_m2": mulch_mol_c_m2,
		}, "Apply mulch (%d cells)" % cells.size())
	, "primary")

func _amend_action_page() -> void:
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 3)
	inspector.body.add_child(chips)
	for spec in [["Topdress 40", 40.0, 800], ["Compost 120", 120.0, 2400], ["Deep Humus 240", 240.0, 4800]]:
		var dose_c: float = float(spec[1])
		var dose_n: int = int(spec[2])
		var ch := _make_button(chips, str(spec[0]), func():
			amend_mol_c_m2 = dose_c
			amend_mg_n_m2 = dose_n
			rebuild_inspector()
		, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var c_sb := SpinBox.new()
	c_sb.min_value = 5.0
	c_sb.max_value = 400.0
	c_sb.step = 5.0
	c_sb.suffix = " mol C/m²"
	c_sb.value = amend_mol_c_m2
	c_sb.value_changed.connect(func(v: float): amend_mol_c_m2 = v)
	input_row(inspector.body, "Organic C", c_sb)
	var n_sb := SpinBox.new()
	n_sb.min_value = 0
	n_sb.max_value = 25000
	n_sb.step = 200
	n_sb.suffix = " mg N/m²"
	n_sb.value = amend_mg_n_m2
	n_sb.value_changed.connect(func(v: float): amend_mg_n_m2 = int(v))
	input_row(inspector.body, "Organic N", n_sb)
	var r_sb := SpinBox.new()
	r_sb.min_value = 0.0
	r_sb.max_value = 25.0
	r_sb.step = 0.5
	r_sb.suffix = " m"
	r_sb.value = amend_radius_m
	r_sb.value_changed.connect(func(v: float): amend_radius_m = v)
	input_row(inspector.body, "Radius", r_sb)
	var tip := label(inspector.body, "Incorporates compost/humus into active topsoil: raises water-holding capacity, curbs sandy leaching, darkens soil, and slowly mineralizes organic N.")
	tip.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	tip.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	_make_button(inspector.body, "Amend Soil (Compost)", func():
		var cells := _cells_in_radius(float(target.east), float(target.north), amend_radius_m, int(host.layout.columns), int(host.layout.rows), float(host.layout.cell_m))
		apply_events({
			"kind": "amend_soil",
			"cells": cells,
			"organic_mol_c_per_m2": amend_mol_c_m2,
			"organic_mg_n_per_m2": amend_mg_n_m2,
		}, "Amend soil +%.0f mol C/m² (%d cells)" % [amend_mol_c_m2, cells.size()])
	, "primary")

func _plant_action_page(f: Dictionary) -> void:
	inspector.body.add_child(stock)
	if stock.selected_source == "library":
		var h_box := SpinBox.new()
		h_box.min_value = 0.05
		h_box.max_value = 30.0
		h_box.step = 0.1
		h_box.value = library_plant_height_m
		h_box.value_changed.connect(func(v): library_plant_height_m = float(v))
		input_row(inspector.body, "Height (m)", h_box)
	zone.clear()
	if host.layout.physical_soil and f.soil_layers != null:
		for z in f.soil_layers.planting_zones_at(target.east, target.north):
			zone.add_item("Zone #%d" % z.id, z.id)
		input_row(inspector.body, "Root zone", zone)
	var btn_row := HBoxContainer.new()
	btn_row.add_theme_constant_override("separation", 6)
	inspector.body.add_child(btn_row)
	var plant_btn := _make_button(btn_row, "Plant here", plant_target, "primary")
	plant_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var stamp_btn := _make_button(btn_row, "Stamp plants", arm_stock, "secondary")
	stamp_btn.tooltip_text = "Click repeatedly on ground to plant multiple specimens (Esc to finish)"

	# Tier-3 Advanced: Field tag & Point Sow
	if stock.selected_source == "stock":
		_disclosure_header(inspector.body, "Field tag & point sowing", plant_adv_open, func():
			plant_adv_open = not plant_adv_open
			rebuild_inspector()
		)
		if plant_adv_open:
			var tag_edit := LineEdit.new()
			tag_edit.text = plant_tag_text
			tag_edit.placeholder_text = "Optional field tag (e.g. T-042)"
			tag_edit.text_changed.connect(func(t): plant_tag_text = t)
			input_row(inspector.body, "Field tag", tag_edit)
			var sow_n := SpinBox.new()
			sow_n.min_value = 1
			sow_n.max_value = 10000
			sow_n.value = point_sow_count
			sow_n.value_changed.connect(func(v): point_sow_count = int(v))
			input_row(inspector.body, "Point seeds", sow_n)
			_make_button(inspector.body, "Sow seeds here", sow_point_target, "secondary")

func _prune_action_page(plant: Dictionary) -> void:
	var supports_crown: bool = plant.has("crown_survey") or str(plant.get("form", "")) == "Tree"
	if not supports_crown:
		prune_mode = "foliage"
	if supports_crown:
		var seg := HBoxContainer.new()
		seg.add_theme_constant_override("separation", 3)
		inspector.body.add_child(seg)
		for spec in [["foliage", "Foliage %"], ["crown", "Crown Shape"]]:
			var b := _make_button(seg, spec[1], func():
				prune_mode = spec[0]
				rebuild_inspector()
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(prune_mode == spec[0])
	if prune_mode == "crown" and supports_crown:
		_crown_lift_page(plant)
		return
	plot.clear_prune_preview()
	var amount := SpinBox.new()
	amount.min_value = 1
	amount.max_value = 100
	amount.value = prune_percent
	amount.value_changed.connect(func(v): prune_percent = int(v))
	input_row(inspector.body, "Remove (%)", amount)
	var chips := HBoxContainer.new()
	chips.add_theme_constant_override("separation", 4)
	inspector.body.add_child(chips)
	for pct in [15, 25, 50]:
		var ch := _make_button(chips, "%d%%" % pct, func():
			prune_percent = pct
			amount.value = pct
		, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_make_button(inspector.body, "Prune plant", func():
		apply_events({"kind": "prune", "plant": target.id, "fraction": prune_percent / 100.0}, "Prune %d%% of #%d" % [prune_percent, target.id])
	, "primary")

func _remove_action_page(plant: Dictionary) -> void:
	var stems := SpinBox.new()
	stems.min_value = 1
	stems.max_value = plant.stems
	input_row(inspector.body, "Stems to remove", stems)
	stems.get_parent().visible = plant.stems > 1
	var fate := OptionButton.new()
	fate.focus_mode = Control.FOCUS_NONE
	fate.add_item("Export off site")
	fate.add_item("Leave as surface residue")
	input_row(inspector.body, "Biomass fate", fate)
	var cta := "Thin selection" if plant.stems > 1 else "Remove plant"
	_make_button(inspector.body, cta, func():
		apply_events({
			"kind": "thin_stems",
			"plant": plant.id,
			"stems": int(stems.value),
			"fate": "export_whole_plants" if fate.selected == 0 else "leave_on_site",
		}, "Remove %d from #%d" % [int(stems.value), plant.id])
	, "danger")

func _plant_more_page(plant: Dictionary) -> void:
	_section_caption(inspector.body, "Water Use & Competition")
	plant_water_readout = label(inspector.body, "Run a trace from scenario start to current date.")
	plant_water_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	plant_water_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(plant_water_readout)
	if not plant_water_result.is_empty():
		_render_plant_water_use()
	_make_button(inspector.body, "Analyze plant water use", func():
		if host.frame.state_at <= host.layout.start:
			notice("Advance at least one simulation step to trace water use.", "warn")
			return
		if host.bridge.request_plant_water_use(plant.id, host.layout.start, host.frame.state_at, host.frame.managed):
			host.reading_analysis = true
			plant_water_readout.text = "Tracing water uptake and neighbor competition…"
		else:
			notice("Simulation worker is busy.", "warn")
	, "secondary")

	if bool(host.layout.get("has_organ_allocation", false)):
		inspector.body.add_child(HSeparator.new())
		_section_caption(inspector.body, "Phenology Interventions")
		var shed_box := SpinBox.new()
		shed_box.min_value = 5
		shed_box.max_value = 100
		shed_box.step = 5
		shed_box.value = shed_fraction_pct
		shed_box.value_changed.connect(func(v): shed_fraction_pct = int(v))
		input_row(inspector.body, "Shed leaves (%)", shed_box)
		_make_button(inspector.body, "Shed foliage to litter", func():
			apply_events({"kind": "shed_leaves", "plant": plant.id, "fraction": shed_fraction_pct / 100.0}, "Shed %d%% leaves #%d" % [shed_fraction_pct, plant.id])
		, "secondary")
		var flush_box := SpinBox.new()
		flush_box.min_value = 0.1
		flush_box.max_value = 500.0
		flush_box.step = 0.5
		flush_box.value = flush_reserve_mol
		flush_box.value_changed.connect(func(v): flush_reserve_mol = float(v))
		input_row(inspector.body, "Flush (mol C)", flush_box)
		_make_button(inspector.body, "Flush leaves from reserve", func():
			apply_events({"kind": "flush_leaves", "plant": plant.id, "max_reserve_mol_c": flush_reserve_mol}, "Flush leaves #%d" % plant.id)
		, "secondary")

	inspector.body.add_child(HSeparator.new())
	_make_button(inspector.body, "Incorporate whole plant as residue", func():
		apply_events({"kind": "incorporate", "plant": plant.id}, "Incorporate #%d" % plant.id)
	, "danger")

func _render_plant_water_use() -> void:
	var tot: Dictionary = plant_water_result.get("total", {})
	var req_l := float(tot.get("requested_m3", 0.0)) * 1000.0
	var rec_l := float(tot.get("received_m3", 0.0)) * 1000.0
	var unav_l := float(tot.get("unavailable_m3", 0.0)) * 1000.0
	var comp_l := float(tot.get("shared_store_shortfall_m3", 0.0)) * 1000.0
	var others: Dictionary = plant_water_result.get("other_plants", {})
	var lines := PackedStringArray([
		"Requested %.1f L · Received %.1f L" % [req_l, rec_l],
		"Dry-soil deficit %.1f L · Competition %.1f L" % [unav_l, comp_l],
		"Shared root stores with %d neighbor%s" % [others.size(), "" if others.size() == 1 else "s"],
	])
	plant_water_readout.text = "\n".join(lines)

func _site_probe_page(east_m: float, north_m: float, default_h: float) -> void:
	var hb := SpinBox.new()
	hb.min_value = 0.0
	hb.max_value = 50.0
	hb.step = 0.25
	hb.value = default_h
	hb.value_changed.connect(func(v): probe_height_m = float(v))
	input_row(inspector.body, "Sensor height (m)", hb)
	probe_readout = label(inspector.body, "Computing sky-view factor and canopy light…")
	probe_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	probe_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(probe_readout)
	if not probe_result.is_empty():
		_render_site_probe()
	var run_probe := func():
		if host.bridge.request_site_probe(host.frame.state_at, host.frame.managed, east_m, north_m, hb.value):
			host.reading_analysis = true
			probe_readout.text = "Computing sky-view factor and canopy light…"
	_make_button(inspector.body, "Re-measure at sensor height", run_probe, "primary")
	if probe_result.is_empty():
		run_probe.call()

func _render_site_probe() -> void:
	var lines := PackedStringArray()
	var sv: Dictionary = probe_result.get("sky_view", {})
	var rec: Dictionary = sv.get("receiver", {})
	if not rec.is_empty():
		var svf := float(rec.get("horizontal_sky_view_factor", 0.0)) * 100.0
		lines.append("Sky-view factor · %.1f%% (%d / %d rays)" % [svf, int(rec.get("visible_rays", 0)), int(rec.get("total_rays", 0))])
	var cp: Variant = probe_result.get("crown_profile", null)
	if cp is Dictionary and cp.has("readings"):
		lines.append("Open PPFD · %.0f µmol m⁻² s⁻¹" % float(cp.get("open_ppfd", 0.0)))
		for rd in cp.readings:
			var hm := float(rd.get("height_m", 0.0))
			var pp := float(rd.get("ppfd", 0.0))
			var lai_a := float(rd.get("leaf_area_index_above", 0.0))
			lines.append("  %.1f m · %.0f µmol m⁻² s⁻¹ (LAI above %.2f)" % [hm, pp, lai_a])
	probe_readout.text = "\n".join(lines) if not lines.is_empty() else "No probe data returned."

func building_page() -> void:
	building.anchor = target.point
	building.refresh()
	var tip := label(inspector.body, "Click ground to move preview · Q / E rotates 15° · Roof rain drains off site.")
	tip.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	tip.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	for setting in [["Width (m)", "width_m"], ["Depth (m)", "depth_m"], ["Height (m)", "height_m"], ["Rotation (°)", "angle_deg"]]:
		var field := SpinBox.new()
		var angle: bool = setting[1] == "angle_deg"
		field.min_value = -180.0 if angle else 0.1
		field.max_value = 180.0 if angle else 1000.0
		field.allow_greater = not angle
		field.step = 1.0 if angle else 0.1
		field.value = building.get(setting[1])
		field.value_changed.connect(resize_building.bind(setting[1]))
		input_row(inspector.body, setting[0], field)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)
	inspector.body.add_child(row)
	var ok_b := _make_button(row, "Place building", commit_building, "primary")
	ok_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_make_button(row, "Cancel", _cancel_active_modal, "secondary")

func resize_building(value: float, property: String) -> void:
	building.set(property, value)
	building.refresh()

func commit_building() -> void:
	if not pending.is_empty() or not building.visible:
		return
	apply_events({"kind": "place_building", "prism": building.prism()}, "Place building")
	if not pending.is_empty():
		pending["show_placement"] = true

func select_action(verb: String) -> void:
	if verb == "Place building" and panel.visible and page == "Area":
		close_panel()
	if verb == "Crown Lift":
		prune_mode = "crown"
		target_action = "Prune"
	elif verb == target_action:
		target_action = ""
	else:
		target_action = verb
	sightline_result = {}
	probe_result = {}
	inspector.show()
	building.hide()
	rebuild_inspector()
	update_mouse_mode()

func apply_nitrogen(field: LineEdit) -> void:
	if not field.text.is_valid_int() or field.text.to_int() < 1 or field.text.to_int() > 4294967295:
		notice("Enter a positive whole number of milligrams N.", "warn")
		return
	apply_events({"kind": "nitrogen", "flow": {"process": "apply", "east_m": target.east, "north_m": target.north, "mg_n": field.text.to_int()}}, "Fertilize ground")

func apply_events(action: Dictionary, title: String) -> void:
	if host.frame.next_sequence == null:
		notice("The event sequence is full.", "warn")
		return
	apply_plan([{"sequence": host.frame.next_sequence, "at": host.frame.state_at + host.layout.step, "action": action}], title)

func water_target() -> void:
	var litres := dose.text.to_float()
	if not dose.text.is_valid_float() or not is_finite(litres) or litres <= 0:
		notice("Enter a positive water volume in litres.", "warn")
		return
	var apps := water_applications if water_schedule_open else 1
	var tgt_dict := {"kind": "area", "area": water_area_id} if water_area_id >= 0 else {"kind": "point", "east_m": target.east, "north_m": target.north}
	var plan := {
		"protocol": "irrigation-schedule",
		"first_at": host.frame.state_at + host.layout.step,
		"applications": apps,
		"target": tgt_dict,
		"volume_m3": litres / 1000.0,
	}
	if apps > 1:
		var stride := water_interval_count * water_interval_unit
		var step_s := int(host.layout.step)
		stride = maxi(step_s, int(round(float(stride) / float(step_s))) * step_s)
		plan["interval_seconds"] = stride
	var title := "Water %.1f L" % litres if apps == 1 else "Water %.1f L × %d" % [litres, apps]
	apply_plan(plan, title)

func stock_ready(picker) -> bool:
	if picker.selected_source == "library":
		if picker.selected_library_record.is_empty() or picker.query.visible:
			notice("Choose a species first.", "warn")
			return false
		return true
	if picker.selected_id < 0 or picker.query.visible:
		notice("Choose planting stock first.", "warn")
		return false
	return true

func plant_target() -> void:
	if not stock_ready(stock):
		return
	if stock.selected_source == "library":
		if not ready_to_act():
			return
		var f: Dictionary = host.frame
		var rec: Dictionary = stock.selected_library_record
		var rz := zone.get_selected_id() if (host.layout.physical_soil and zone.selected >= 0) else -1
		if host.layout.physical_soil and rz < 0:
			notice("This position has no modeled rooting zone.", "warn")
			return
		host.set_playing(false)
		var queued: bool = host.bridge.plant_species_from_library(
			f.at, f.managed, str(rec.id), float(target.east), float(target.north),
			library_plant_height_m, rz, library.directory,
		)
		if queued:
			pending = {"kind": "branch", "name": "Plant " + str(rec.common_name), "parent": f.manifest, "at": f.state_at}
			host.stage_plan(true)
			notice("Planting %s…" % str(rec.common_name), "info")
		else:
			notice("Could not queue planting.", "error")
		return
	var action := {"kind": "transplant"}
	if host.layout.physical_soil:
		if zone.selected < 0:
			notice("This position has no modeled rooting zone.", "warn")
			return
		action.root_zone = zone.get_selected_id()
	if not plant_tag_text.strip_edges().is_empty():
		action.record = {"source": "studio", "tag": plant_tag_text.strip_edges()}
	if apply_plan({
		"protocol": "planting-plan",
		"plantings": [{
			"at": host.frame.state_at + host.layout.step,
			"template": stock.selected_id,
			"east_m": target.east,
			"north_m": target.north,
			"action": action,
		}],
	}, "Plant " + stock.selected_title):
		pending["stock_id"] = stock.selected_id

func sow_point_target() -> void:
	if not stock_ready(stock) or stock.selected_source != "stock":
		return
	apply_plan({
		"protocol": "planting-plan",
		"plantings": [{
			"at": host.frame.state_at + host.layout.step,
			"template": stock.selected_id,
			"east_m": target.east,
			"north_m": target.north,
			"action": {"kind": "sow", "count": point_sow_count, "mol_c_per_seed": point_sow_carbon},
		}],
	}, "Sow %d seeds" % point_sow_count)

func arm_stock() -> void:
	if not stock_ready(stock):
		return
	stamping = true
	close_tools()
	notice("Click ground to plant %s · Esc to finish" % stock.selected_title, "info")

func stamp_tree(pixel: Vector2) -> void:
	if not ready_to_act():
		return
	var hit: Dictionary = plot.aim(false, pixel)
	if hit.get("kind") != "ground":
		notice("Click ground inside the site.", "warn")
		return
	target = hit
	if host.layout.physical_soil:
		var zones: Array = host.frame.soil_layers.planting_zones_at(target.east, target.north)
		if zones.size() != 1:
			stamping = false
			select_action("Plant")
			notice("Choose a covering root zone before planting.", "warn")
			return
		zone.clear()
		zone.add_item("Root zone", zones[0].id)
	plant_target()

# --- Right Panel: Site Terrain, Soil & Boundary Sculptor ---
func _sculpt_brush_color() -> Color:
	if sculptor.mode == "elevation":
		return Color("#7ee081") if sculptor.elev_tool == "raise" else (Color("#f09b6c") if sculptor.elev_tool == "lower" else Color("#79c6ec"))
	if sculptor.mode == "forest":
		return Color("#e67c73") if sculptor.forest_tool == "clear" else (Color("#7ee081") if sculptor.forest_tool == "blend" else Color("#79c6ec"))
	if sculptor.mode == "manage":
		return Color("#e67c73") if ls_manage_tool in ["firebreak", "burn"] else (Color("#7ee081") if ls_manage_tool == "enrich" else Color("#f0c06c"))
	if sculptor.mode == "soil":
		return Color("#63c4eb") if sculptor.soil_tool == "wetness" else (Color("#8a5c32") if sculptor.soil_tool == "organic" else Color("#d9c26f"))
	return Color("#7ee081") if sculptor.boundary_tool == "include" else Color("#e67c73")

func _build_landscape_intervention_dict(tool_name: String) -> Dictionary:
	match tool_name:
		"thin":
			return {
				"kind": "selective_thin",
				"removal_fraction": clampf(float(ls_thin_pct) / 100.0, 0.05, 0.95),
				"wood_export_fraction": clampf(float(ls_export_pct) / 100.0, 0.0, 1.0),
			}
		"enrich":
			var max_sp := maxi(0, host.layout.get("landscape_species", []).size() - 1)
			return {
				"kind": "enrich_plant",
				"species": clampi(ls_enrich_species, 0, max_sp),
				"stems_per_cell": maxi(1, ls_enrich_stems),
				"age_years": clampi(ls_enrich_age_yr, 1, 120),
			}
		"firebreak":
			return {"kind": "cut_firebreak"}
		_:
			return {"kind": "prescribed_burn", "severity": clampi(ls_burn_severity, 1, 3)}

func _landscape_tool_title(tool_name: String) -> String:
	match tool_name:
		"thin":
			return "Selective thin %d%%" % ls_thin_pct
		"enrich":
			return "Enrich plant (+%d stems/cell)" % ls_enrich_stems
		"firebreak":
			return "Cut firebreak"
		_:
			return "Prescribed burn (sev %d)" % ls_burn_severity

func _apply_landscape_manage_brush(east_m: float, north_m: float) -> void:
	var cells := _cells_in_radius(east_m, north_m, sculptor.brush_radius_m, sculptor.cols, sculptor.rows, sculptor.cell_m)
	if cells.is_empty():
		return
	apply_events(
		{"kind": "landscape_manage", "cells": cells, "intervention": _build_landscape_intervention_dict(ls_manage_tool)},
		"%s (%d cells)" % [_landscape_tool_title(ls_manage_tool), cells.size()],
	)

func _sync_overlays_to_terrain() -> void:
	if is_instance_valid(selected_ring) and selected_ring.visible:
		if target.get("kind") == "plant":
			var p := selected_plant()
			if not p.is_empty():
				selected_ring.position = p.position + Vector3.UP * 0.035
		elif target.get("kind") == "ground" and target.has("east") and target.has("north"):
			var ge: float = float(target.east)
			var gn: float = float(target.north)
			var pt := Vector3(ge, plot._terrain_height_at(ge, gn), -gn)
			target["point"] = pt
			var lift: float = maxf(0.04, float(plot.field_cell_m) * 0.003)
			selected_ring.position = pt + Vector3.UP * lift
	if area_outline != null and is_instance_valid(area_outline):
		area_outline.terrain = plot.terrain_grid
		if not sketch.outlines.is_empty() or not sketch.vertices.is_empty():
			area_outline.redraw(sketch)

func _refresh_sculpt_preview() -> void:
	if sculptor.mode == "soil":
		if sculptor.has_cohort_landscape:
			if host.frame.has("landscape_soil_class"):
				sculptor.configure_landscape_soil_classes(host.frame.landscape_soil_class)
			plot.preview_soil_classes(sculptor.draft_soil_class)
		elif sculptor.soil_tool == "capacity":
			plot.preview_soil_field(sculptor.draft_capacity_m, 0.0, sculptor.max_surface_capacity_mm() / 1000.0, Color("#e2c766"))
		elif sculptor.soil_tool == "organic":
			if host.frame.has("active_topsoil_c_m2"):
				sculptor.configure_organic_c_m2(host.frame.active_topsoil_c_m2)
			plot.preview_soil_field(sculptor.draft_organic_c_m2, 0.0, 220.0, Color("#5c3a1e"))
		else:
			var pcts := PackedFloat64Array()
			pcts.resize(sculptor.draft_water_m.size())
			for i in pcts.size():
				var cap := maxf(float(sculptor.draft_capacity_m[i]), 1e-6)
				pcts[i] = float(sculptor.draft_water_m[i]) / cap
			plot.preview_soil_field(pcts, 0.0, 1.0, Color("#63c4eb"))
	elif sculptor.mode == "forest":
		_ensure_landscape_cohorts_loaded()
		plot.clear_sculpt_preview(sculptor.cohorts_dirty)
		if sculptor.cohorts_dirty:
			plot.preview_landscape_composition(sculptor.build_live_landscape_arrays())
	elif sculptor.mode == "boundary":
		plot.clear_sculpt_preview()
		plot.preview_active_mask(sculptor.draft_mask)
	else:
		plot.clear_sculpt_preview(sculptor.cohorts_dirty)
		plot.preview_terrain_heights(sculptor.draft_heights)
		_sync_overlays_to_terrain()

func _apply_sculpt_stroke(east_m: float, north_m: float, stroke_scale: float) -> void:
	if sculptor.has_cohort_landscape:
		if host.frame.has("landscape_soil_class"):
			sculptor.configure_landscape_soil_classes(host.frame.landscape_soil_class)
		if sculptor.mode == "forest":
			_ensure_landscape_cohorts_loaded()
	elif sculptor.mode == "soil" and sculptor.soil_tool == "organic" and host.frame.has("active_topsoil_c_m2"):
		sculptor.configure_organic_c_m2(host.frame.active_topsoil_c_m2)
	if not sculptor.apply_brush(east_m, north_m, stroke_scale):
		return
	if sculptor.mode == "elevation":
		plot.preview_terrain_heights(sculptor.draft_heights)
		_sync_overlays_to_terrain()
	elif sculptor.mode == "forest":
		plot.preview_landscape_composition(sculptor.build_live_landscape_arrays())
		if inspector.visible and target.get("kind") == "ground":
			rebuild_inspector()
	elif sculptor.mode == "soil":
		_refresh_sculpt_preview()
	else:
		plot.preview_active_mask(sculptor.draft_mask)
	plot.show_brush_ring(east_m, north_m, sculptor.brush_radius_m, _sculpt_brush_color())
	_update_sculpt_status_label()

func _update_sculpt_status_label() -> void:
	if sculpt_discard_btn != null and is_instance_valid(sculpt_discard_btn):
		sculpt_discard_btn.disabled = not sculptor.dirty
	if sculpt_apply_btn != null and is_instance_valid(sculpt_apply_btn):
		sculpt_apply_btn.disabled = not sculptor.dirty
	if sculpt_status_lbl == null or not is_instance_valid(sculpt_status_lbl):
		return
	var relief := sculptor.terrain_relief_m()
	var state_str := "Draft modified · Apply rebuilds from t = 0" if sculptor.dirty else "No pending site edits"
	if sculptor.has_cohort_landscape:
		var total_ha := float(sculptor.cols * sculptor.rows) * pow(sculptor.cell_m, 2.0) / 10000.0
		sculpt_status_lbl.text = "%s\nRelief %.1f m · %d × %d cells (%.0f ha)" % [state_str, relief, sculptor.cols, sculptor.rows, total_ha]
	else:
		var active_cnt := 0
		for b in sculptor.draft_mask:
			active_cnt += int(b)
		sculpt_status_lbl.text = "%s\nRelief %.2f m · Active cells %d / %d" % [state_str, relief, active_cnt, sculptor.draft_mask.size()]
	sculpt_status_lbl.add_theme_color_override("font_color", EditorTheme.ACCENT if sculptor.dirty else EditorTheme.TEXT_MUTED)

func _discard_sculpt_changes() -> void:
	sculpt_painting = false
	_sculpt_dragging = false
	sculptor.reset_draft()
	plot.hide_brush_ring()
	if not host.layout.terrain.is_empty():
		plot.preview_terrain_heights(sculptor.orig_heights)
	elif not plot.terrain_grid.is_empty():
		plot.preview_terrain_heights(sculptor.orig_heights)
	plot._terrain_preview_active = false
	_sync_overlays_to_terrain()
	if not sculptor.has_cohort_landscape:
		plot.preview_active_mask(sculptor.orig_mask if sculptor.had_forest_domain else PackedByteArray())
	plot.clear_sculpt_preview(false)
	notice("Discarded draft site edits.", "info")
	if panel.visible and page == "Site":
		show_page("Site")

func _apply_sculpt_changes() -> void:
	var res: Dictionary = sculptor.build_modified_scenario_bytes(host.active_source_bytes)
	if not str(res.get("error", "")).is_empty():
		notice(str(res.error), "error")
		return
	sculpt_painting = false
	_sculpt_dragging = false
	plot.hide_brush_ring()
	var err: String = host.load_scenario_bytes(res.bytes, str(host.active_label), str(host.active_project_path), str(host.active_preset))
	if not err.is_empty():
		notice("Engine rejected sculpted site: " + err, "error")
		return
	var msg := "Applied landscape topography, forest & soil edits (rebuilt from t = 0)." if sculptor.has_cohort_landscape else "Applied site terrain & soil edits (rebuilt from t = 0)."
	var excl := int(res.get("excluded_plants", 0))
	if excl > 0:
		msg += " Excluded %d plant%s outside boundary." % [excl, "" if excl == 1 else "s"]
	notice(msg, "success")

func site_page() -> void:
	var is_ls: bool = bool(host.layout.get("has_cohort_landscape", false))
	if is_ls and host.frame.has("landscape_soil_class"):
		sculptor.configure_landscape_soil_classes(host.frame.landscape_soil_class)
	if host.active_source_bytes.is_empty() and not is_ls:
		var note := label(body, "This session was opened from a simulation archive. Open or create a baseline JSON scenario to sculpt site terrain, soil, or boundaries.")
		note.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		note.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		return
	if is_ls and host.active_source_bytes.is_empty():
		sculptor.mode = "manage"

	# Mode switcher: Elevation | Forest | Soil | Manage (on landscapes) or Elevation | Soil | Boundary (on sites)
	var mode_row := HBoxContainer.new()
	mode_row.add_theme_constant_override("separation", 3)
	body.add_child(mode_row)
	var mode_specs: Array = [["elevation", "Elevation"], ["forest", "Forest"], ["soil", "Soil"], ["manage", "Manage"]] if is_ls else [["elevation", "Elevation"], ["soil", "Soil"], ["boundary", "Boundary"]]
	if is_ls and sculptor.mode == "boundary":
		sculptor.mode = "elevation"
	elif not is_ls and sculptor.mode in ["forest", "manage"]:
		sculptor.mode = "elevation"
	for spec in mode_specs:
		var m_key: String = spec[0]
		var b := _make_button(mode_row, spec[1], func():
			sculptor.mode = m_key
			if m_key != "manage":
				_refresh_sculpt_preview()
			else:
				plot.clear_sculpt_preview(sculptor.cohorts_dirty)
			show_page("Site")
		, "pill")
		b.toggle_mode = true
		b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		b.disabled = host.active_source_bytes.is_empty() and m_key != "manage"
		b.set_pressed_no_signal(sculptor.mode == m_key)

	# Tool buttons for active mode
	var tool_row := HBoxContainer.new()
	tool_row.add_theme_constant_override("separation", 3)
	body.add_child(tool_row)
	if sculptor.mode == "elevation":
		for spec in [["raise", "Raise +"], ["lower", "Lower −"], ["flatten", "Flatten"], ["smooth", "Smooth"]]:
			var b := _make_button(tool_row, spec[1], func():
				sculptor.elev_tool = spec[0]
				show_page("Site")
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(sculptor.elev_tool == spec[0])
	elif sculptor.mode == "forest" and is_ls:
		_ensure_landscape_cohorts_loaded()
		for spec in [["blend", "Add / Mix"], ["replace", "Replace"], ["clear", "Clear Gap"]]:
			var b := _make_button(tool_row, spec[1], func():
				sculptor.forest_tool = spec[0]
				show_page("Site")
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(sculptor.forest_tool == spec[0])
	elif sculptor.mode == "manage" and is_ls:
		for spec in [["thin", "Thin"], ["enrich", "Enrich"], ["firebreak", "Firebreak"], ["burn", "Burn"]]:
			var t_key: String = spec[0]
			var b := _make_button(tool_row, spec[1], func():
				ls_manage_tool = t_key
				show_page("Site")
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(ls_manage_tool == t_key)
	elif sculptor.mode == "soil" and not is_ls:
		for spec in [["capacity", "Capacity"], ["wetness", "Wetness"], ["organic", "Organic C"]]:
			var b := _make_button(tool_row, spec[1], func():
				sculptor.soil_tool = spec[0]
				_refresh_sculpt_preview()
				show_page("Site")
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(sculptor.soil_tool == spec[0])
	elif sculptor.mode == "boundary":
		for spec in [["include", "Include Parcel"], ["exclude", "Exclude Buffer"]]:
			var b := _make_button(tool_row, spec[1], func():
				sculptor.boundary_tool = spec[0]
				show_page("Site")
			, "pill")
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.set_pressed_no_signal(sculptor.boundary_tool == spec[0])
	else:
		tool_row.hide()

	# Explicit Paint toggle
	var paint_label := ("Stop Action Brush (Esc)" if sculpt_painting else "Click Forest to Apply") if (is_ls and sculptor.mode == "manage") else ("Stop Sculpting (Esc)" if sculpt_painting else "Paint on Ground")
	var paint_btn := _make_button(body, paint_label, func():
		sculpt_painting = not sculpt_painting
		_sculpt_dragging = false
		if not sculpt_painting:
			plot.hide_brush_ring()
		elif sculptor.mode != "manage":
			_refresh_sculpt_preview()
		update_mouse_mode()
		show_page("Site")
	, "primary" if sculpt_painting else "secondary")
	paint_btn.tooltip_text = "Click anywhere on the 3D forest to apply this silvicultural or firebreak intervention as a live Managed branch" if (is_ls and sculptor.mode == "manage") else ("Click or drag on the 3D terrain to sculpt elevation, paint heterogeneous species mixes, or edit soil classes" if is_ls else "Click or drag on the 3D ground to sculpt terrain, paint soil properties, or edit the parcel mask")

	# Brush settings
	var rad_sb := SpinBox.new()
	rad_sb.min_value = maxf(0.5, sculptor.cell_m * 0.5)
	rad_sb.max_value = maxf(25.0, float(maxi(sculptor.cols, sculptor.rows)) * sculptor.cell_m * 0.5)
	rad_sb.step = maxf(0.5, snappedf(sculptor.cell_m * 0.25, 0.5)) if is_ls else 0.5
	rad_sb.suffix = " m"
	rad_sb.value = sculptor.brush_radius_m
	rad_sb.value_changed.connect(func(v: float): sculptor.brush_radius_m = v)
	input_row(body, "Brush radius", rad_sb)

	if sculptor.mode == "elevation":
		if sculptor.elev_tool in ["raise", "lower"]:
			var st_sb := SpinBox.new()
			st_sb.min_value = 1.0 if is_ls else 0.05
			st_sb.max_value = 150.0 if is_ls else 5.0
			st_sb.step = 1.0 if is_ls else 0.05
			st_sb.suffix = " m"
			st_sb.value = sculptor.elev_strength_m
			st_sb.value_changed.connect(func(v: float): sculptor.elev_strength_m = v)
			input_row(body, "Step height", st_sb)
		elif sculptor.elev_tool == "flatten":
			var te_sb := SpinBox.new()
			te_sb.min_value = -100.0 if is_ls else -20.0
			te_sb.max_value = 2500.0 if is_ls else 80.0
			te_sb.step = 5.0 if is_ls else 0.25
			te_sb.suffix = " m"
			te_sb.value = sculptor.target_elev_m
			te_sb.value_changed.connect(func(v: float): sculptor.target_elev_m = v)
			input_row(body, "Target elev.", te_sb)

		var runoff_cb := CheckBox.new()
		runoff_cb.focus_mode = Control.FOCUS_NONE
		runoff_cb.text = "Watershed runoff (Quinn MFD), 6.5 °C/km lapse cooling & uphill fire bias" if is_ls else "Topographic downhill runoff & lateral drainage"
		runoff_cb.button_pressed = sculptor.enable_runoff
		runoff_cb.toggled.connect(func(v: bool):
			sculptor.enable_runoff = v
			sculptor.dirty = true
			_update_sculpt_status_label()
		)
		body.add_child(runoff_cb)

		_section_caption(body, "Quick Topography Generators")
		var pre_row := HBoxContainer.new()
		pre_row.add_theme_constant_override("separation", 3)
		body.add_child(pre_row)
		var default_relief := clampf(float(maxi(sculptor.cols, sculptor.rows)) * sculptor.cell_m * 0.016, 40.0, 240.0) if is_ls else maxf(3.0, float(maxi(sculptor.cols, sculptor.rows)) * sculptor.cell_m * 0.06)
		for spec in [["flat", "Flat"], ["gentle_slope", "Slope"], ["valley_swale", "Valley"], ["ridge_hillside", "Hills"]]:
			var pb := _make_button(pre_row, spec[1], func():
				sculptor.apply_terrain_preset(spec[0], default_relief)
				plot.preview_terrain_heights(sculptor.draft_heights)
				_sync_overlays_to_terrain()
				show_page("Site")
			, "chip")
			pb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	elif sculptor.mode == "forest" and is_ls:
		if sculptor.forest_tool != "clear":
			_section_caption(body, "Species Mix (Check Multiple for Heterogeneous Stands)")
			var sp_box := VBoxContainer.new()
			sp_box.add_theme_constant_override("separation", 2)
			body.add_child(sp_box)
			var sp_palette: Array[Color] = plot.landscape_species_colors
			for idx in sculptor.landscape_species.size():
				var sd: Dictionary = sculptor.landscape_species[idx]
				var cb := CheckBox.new()
				cb.focus_mode = Control.FOCUS_NONE
				cb.text = "● %s" % str(sd.get("taxon", "Species %d" % idx))
				cb.button_pressed = idx < sculptor.forest_species_enabled.size() and sculptor.forest_species_enabled[idx]
				if idx < sp_palette.size():
					cb.add_theme_color_override("font_color", sp_palette[idx].lightened(0.28))
				var sp_i := idx
				cb.toggled.connect(func(v: bool):
					if sp_i < sculptor.forest_species_enabled.size():
						sculptor.forest_species_enabled[sp_i] = v
				)
				sp_box.add_child(cb)

			var mix_chips := HBoxContainer.new()
			mix_chips.add_theme_constant_override("separation", 3)
			body.add_child(mix_chips)
			var all_btn := _make_button(mix_chips, "All Species", func():
				for i in sculptor.forest_species_enabled.size():
					sculptor.forest_species_enabled[i] = true
				show_page("Site")
			, "chip")
			all_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			var og_btn := _make_button(mix_chips, "Old-Growth Mix", func():
				for i in sculptor.forest_species_enabled.size():
					sculptor.forest_species_enabled[i] = (i < mini(3, sculptor.forest_species_enabled.size()))
				sculptor.forest_age_years = 85
				sculptor.forest_stems_per_ha = 220.0
				show_page("Site")
			, "chip")
			og_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			var pio_btn := _make_button(mix_chips, "Pioneer", func():
				var last_i := maxi(0, sculptor.forest_species_enabled.size() - 1)
				for i in sculptor.forest_species_enabled.size():
					sculptor.forest_species_enabled[i] = (i == last_i)
				sculptor.forest_age_years = 14
				sculptor.forest_stems_per_ha = 260.0
				show_page("Site")
			, "chip")
			pio_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL

			var age_sb := SpinBox.new()
			age_sb.min_value = 1
			age_sb.max_value = 280
			age_sb.step = 1
			age_sb.suffix = " yr"
			age_sb.value = sculptor.forest_age_years
			age_sb.value_changed.connect(func(v: float): sculptor.forest_age_years = int(v))
			input_row(body, "Stand age", age_sb)

			var dens_sb := SpinBox.new()
			dens_sb.min_value = 10.0
			dens_sb.max_value = 1200.0
			dens_sb.step = 5.0
			dens_sb.suffix = " /ha"
			dens_sb.value = sculptor.forest_stems_per_ha
			dens_sb.value_changed.connect(func(v: float): sculptor.forest_stems_per_ha = v)
			input_row(body, "Density", dens_sb)
		else:
			var cl_note := label(body, "Clears all cohorts inside the brush to create open clearings or regeneration gaps.")
			cl_note.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
			cl_note.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		var tip_f := label(body, "Tip: click any forest cell in the 3D view to add or remove individual cohorts directly.")
		tip_f.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		tip_f.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	elif sculptor.mode == "manage" and is_ls:
		_append_landscape_manage_params(body, ls_manage_tool)
		var m_tip := label(body, "Applies live at the current simulation year on a Managed branch — press B or open Charts (G) to compare with Baseline. For custom corridors, use Tools → Area.")
		m_tip.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		m_tip.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		if not sculptor.dirty:
			return
	elif sculptor.mode == "soil":
		if is_ls:
			_section_caption(body, "Target Landscape Soil Class")
			var cls_box := VBoxContainer.new()
			cls_box.add_theme_constant_override("separation", 3)
			body.add_child(cls_box)
			var cls_swatches: Array[String] = ["● ", "● ", "● ", "● ", "● "]
			var cls_colors: Array[Color] = [Color("#b8894c"), Color("#688c4b"), Color("#4695a8"), Color("#9d76a8"), Color("#c4a852")]
			for idx in sculptor.landscape_soil_classes.size():
				var sc_d: Dictionary = sculptor.landscape_soil_classes[idx]
				var cap_mm := int(round(float(sc_d.get("capacity_m", 0.2)) * 1000.0))
				var fert_v := float(sc_d.get("fertility", 1.0))
				var txt := "%s%s (%d mm · fert %.2f)" % [cls_swatches[idx % cls_swatches.size()], str(sc_d.get("name", "Soil %d" % idx)), cap_mm, fert_v]
				var ch := _make_button(cls_box, txt, func():
					sculptor.target_soil_class = idx
					show_page("Site")
				, "pill")
				ch.toggle_mode = true
				ch.alignment = HORIZONTAL_ALIGNMENT_LEFT
				ch.set_pressed_no_signal(sculptor.target_soil_class == idx)
				if sculptor.target_soil_class != idx:
					ch.add_theme_color_override("font_color", cls_colors[idx % cls_colors.size()])
		elif sculptor.soil_tool == "capacity":
			var cap_sb := SpinBox.new()
			cap_sb.min_value = 5.0
			cap_sb.max_value = sculptor.max_surface_capacity_mm()
			cap_sb.step = 5.0
			cap_sb.suffix = " mm"
			cap_sb.value = sculptor.target_capacity_mm
			cap_sb.value_changed.connect(func(v: float): sculptor.target_capacity_mm = v)
			input_row(body, "Target cap.", cap_sb)
			var chips := HBoxContainer.new()
			chips.add_theme_constant_override("separation", 3)
			body.add_child(chips)
			for spec in [["Paved 18mm", 18.0], ["Sandy 45mm", 45.0], ["Loam 80mm", 80.0], ["Pit 120mm", 120.0]]:
				var c_val := minf(float(spec[1]), sculptor.max_surface_capacity_mm())
				var ch := _make_button(chips, spec[0], func():
					sculptor.target_capacity_mm = c_val
					cap_sb.value = c_val
				, "chip")
				ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		elif sculptor.soil_tool == "organic":
			var org_sb := SpinBox.new()
			org_sb.min_value = 0.0
			org_sb.max_value = 350.0
			org_sb.step = 5.0
			org_sb.suffix = " mol C/m²"
			org_sb.value = sculptor.target_organic_c_m2
			org_sb.value_changed.connect(func(v: float): sculptor.target_organic_c_m2 = v)
			input_row(body, "Organic C", org_sb)
			var chips := HBoxContainer.new()
			chips.add_theme_constant_override("separation", 3)
			body.add_child(chips)
			for spec in [["Sand 3", 3.0], ["Poor 30", 30.0], ["Loam 85", 85.0], ["Humus 180", 180.0]]:
				var o_val: float = float(spec[1])
				var ch := _make_button(chips, str(spec[0]), func():
					sculptor.target_organic_c_m2 = o_val
					org_sb.value = o_val
				, "chip")
				ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		else:
			var wet_sb := SpinBox.new()
			wet_sb.min_value = 5.0
			wet_sb.max_value = 98.0
			wet_sb.step = 5.0
			wet_sb.suffix = "%"
			wet_sb.value = sculptor.target_wetness_pct
			wet_sb.value_changed.connect(func(v: float): sculptor.target_wetness_pct = v)
			input_row(body, "Initial wet.", wet_sb)
			var chips := HBoxContainer.new()
			chips.add_theme_constant_override("separation", 3)
			body.add_child(chips)
			for spec in [["Dry 25%", 25.0], ["Moist 65%", 65.0], ["Wet 90%", 90.0]]:
				var w_val: float = spec[1]
				var ch := _make_button(chips, spec[0], func():
					sculptor.target_wetness_pct = w_val
					wet_sb.value = w_val
				, "chip")
				ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		_refresh_sculpt_preview()

	body.add_child(HSeparator.new())
	sculpt_status_lbl = label(body, "")
	sculpt_status_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	EditorTheme.apply_tnum(sculpt_status_lbl)
	_update_sculpt_status_label()

	var act_row := HBoxContainer.new()
	act_row.add_theme_constant_override("separation", 6)
	body.add_child(act_row)
	sculpt_discard_btn = _make_button(act_row, "Discard", _discard_sculpt_changes, "secondary")
	sculpt_discard_btn.disabled = not sculptor.dirty
	sculpt_apply_btn = _make_button(act_row, "Apply Site Changes", _apply_sculpt_changes, "primary")
	sculpt_apply_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	sculpt_apply_btn.disabled = not sculptor.dirty

# --- Right Panel: Area Tab (2-Step Breadcrumb + Explicit Draw Toggle) ---
func area_page() -> void:
	sketch.configure(host.layout, host.frame)
	plot.mark_cells(sketch.cells, EditorTheme.GIZMO_CELL_MASK)
	if not sketch.selection_changed.is_connected(update_selection_overlay):
		sketch.selection_changed.connect(update_selection_overlay)
	if not sketch.changed.is_connected(area_preview):
		sketch.changed.connect(area_preview)

	# 2-Step Breadcrumb
	var steps_row := HBoxContainer.new()
	steps_row.add_theme_constant_override("separation", 4)
	body.add_child(steps_row)
	var step1 := _make_button(steps_row, "1. Footprint", func():
		preparing_treatment = false
		show_page("Area")
	, "pill")
	step1.toggle_mode = true
	step1.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	step1.set_pressed_no_signal(not preparing_treatment)
	var step2 := _make_button(steps_row, "2. Treatment", prepare_treatment, "pill")
	step2.toggle_mode = true
	step2.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	step2.set_pressed_no_signal(preparing_treatment)

	if preparing_treatment:
		treatment_page()
		return

	# Include / Exclude + Explicit Draw on Ground toggle
	var mode_row := HBoxContainer.new()
	mode_row.add_theme_constant_override("separation", 4)
	body.add_child(mode_row)
	var inc_b := _make_button(mode_row, "Include", func():
		sketch.excluding = false
		show_page("Area")
	, "pill")
	inc_b.toggle_mode = true
	inc_b.set_pressed_no_signal(not sketch.excluding)
	var exc_b := _make_button(mode_row, "Exclude", func():
		sketch.excluding = true
		show_page("Area")
	, "pill")
	exc_b.toggle_mode = true
	exc_b.set_pressed_no_signal(sketch.excluding)
	var draw_b := _make_button(mode_row, "Stop drawing" if area_drawing else "Draw on ground", func():
		if area_drawing:
			area_drawing = false
			update_mouse_mode()
			show_page("Area")
		else:
			area_drawing = true
			update_mouse_mode()
			show_page("Area")
	, "primary" if area_drawing else "secondary")
	draw_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL

	var inst := label(body, "Click map directly or arm Draw on ground. After 3 corners, click first corner or press Enter. Backspace undoes.")
	inst.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	inst.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	body.add_child(sketch)

	var act_row := HBoxContainer.new()
	act_row.add_theme_constant_override("separation", 6)
	body.add_child(act_row)
	map_finish = _make_button(act_row, "Finish polygon", finish_area, "primary")
	map_finish.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_make_button(act_row, "Clear", func(): sketch.replace_cells([]), "danger")

	preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(preview)
	body.add_child(preview)
	area_preview()

	_make_button(body, "Next: Choose treatment →", prepare_treatment, "primary")

	_disclosure_header(body, "Saved areas", show_saved_areas, func():
		show_saved_areas = not show_saved_areas
		show_page("Area")
	)
	if show_saved_areas:
		for id in library.entries:
			if library.entries[id].kind == "area":
				_bookmark_row(id, library.entries[id].name, recall_area.bind(id), true)
		area_name_input.placeholder_text = "Area name"
		input_row(body, "Area name", area_name_input)
		_make_button(body, "Save area", save_area, "secondary")
		undo_button()

func prepare_treatment() -> void:
	if sketch.cells.is_empty() or not sketch.vertices.is_empty():
		notice("Finish a nonempty footprint first.", "warn")
		return
	area_drawing = false
	preparing_treatment = true
	show_page("Area")

func _append_landscape_manage_params(parent: Control, tool_name: String) -> void:
	if tool_name == "thin":
		var rm_sb := SpinBox.new()
		rm_sb.min_value = 10
		rm_sb.max_value = 90
		rm_sb.step = 5
		rm_sb.suffix = "%"
		rm_sb.value = ls_thin_pct
		rm_sb.value_changed.connect(func(v: float): ls_thin_pct = int(v))
		input_row(parent, "Remove stems", rm_sb)
		var ex_sb := SpinBox.new()
		ex_sb.min_value = 0
		ex_sb.max_value = 100
		ex_sb.step = 10
		ex_sb.suffix = "%"
		ex_sb.value = ls_export_pct
		ex_sb.value_changed.connect(func(v: float): ls_export_pct = int(v))
		input_row(parent, "Export timber", ex_sb)
	elif tool_name == "enrich":
		var sp_list: Array = host.layout.get("landscape_species", [])
		if not sp_list.is_empty():
			var sp_opt := OptionButton.new()
			sp_opt.focus_mode = Control.FOCUS_NONE
			for i in sp_list.size():
				var sd: Dictionary = sp_list[i]
				sp_opt.add_item(str(sd.get("taxon", "Species %d" % i)), i)
			ls_enrich_species = clampi(ls_enrich_species, 0, sp_list.size() - 1)
			sp_opt.select(ls_enrich_species)
			sp_opt.item_selected.connect(func(i: int): ls_enrich_species = i)
			input_row(parent, "Species", sp_opt)
		var st_sb := SpinBox.new()
		st_sb.min_value = 10
		st_sb.max_value = 2000
		st_sb.step = 10
		st_sb.suffix = " /cell"
		st_sb.value = ls_enrich_stems
		st_sb.value_changed.connect(func(v: float): ls_enrich_stems = int(v))
		input_row(parent, "Stems", st_sb)
		var ag_sb := SpinBox.new()
		ag_sb.min_value = 1
		ag_sb.max_value = 80
		ag_sb.step = 1
		ag_sb.suffix = " yr"
		ag_sb.value = ls_enrich_age_yr
		ag_sb.value_changed.connect(func(v: float): ls_enrich_age_yr = int(v))
		input_row(parent, "Cohort age", ag_sb)
	elif tool_name == "firebreak":
		var fb_note := label(parent, "Clears live cohorts and 85% of surface litter & coarse woody debris to create a fire-resistant fuelbreak.")
		fb_note.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		fb_note.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	else:
		var sev_opt := OptionButton.new()
		sev_opt.focus_mode = Control.FOCUS_NONE
		sev_opt.add_item("Low — Understory fuel reduction", 1)
		sev_opt.add_item("Moderate — Mixed stand thinning", 2)
		sev_opt.add_item("High — Stand-replacing burn", 3)
		sev_opt.select(clampi(ls_burn_severity - 1, 0, 2))
		sev_opt.item_selected.connect(func(i: int): ls_burn_severity = i + 1)
		input_row(parent, "Burn severity", sev_opt)

func treatment_page() -> void:
	var is_ls: bool = bool(host.layout.get("has_cohort_landscape", false))
	if is_ls:
		var ls_opt := OptionButton.new()
		ls_opt.focus_mode = Control.FOCUS_NONE
		for title in ["Selective thin", "Enrich plant", "Cut firebreak", "Prescribed burn"]:
			ls_opt.add_item(title)
		ls_area_mode = clampi(ls_area_mode, 0, 3)
		ls_opt.select(ls_area_mode)
		input_row(body, "Intervention", ls_opt)
		ls_opt.item_selected.connect(func(i: int):
			ls_area_mode = i
			show_page("Area")
		)
		var tool_name: String = ["thin", "enrich", "firebreak", "burn"][ls_area_mode]
		_append_landscape_manage_params(body, tool_name)
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Apply " + _landscape_tool_title(tool_name), _apply_area_landscape_manage, "primary")
		return

	var mode := OptionButton.new()
	mode.focus_mode = Control.FOCUS_NONE
	for title in ["Sow seeds", "Water area", "Fertilize area", "Pattern plant", "Mow / Weed area", "Apply organic mulch", "Amend soil (compost)"]:
		mode.add_item(title)
	area_mode = clampi(area_mode, 0, 6)
	mode.select(area_mode)
	input_row(body, "Treatment", mode)
	mode.item_selected.connect(func(i):
		area_mode = i
		surface_dose.clear()
		show_page("Area")
	)
	if area_mode in [1, 2]:
		if surface_dose.text.is_empty():
			surface_dose.placeholder_text = "e.g. 20" if area_mode == 1 else "e.g. 500"
		input_row(body, "L per cell" if area_mode == 1 else "mg N per cell", surface_dose)
		if not surface_dose.text_changed.is_connected(rate_changed):
			surface_dose.text_changed.connect(rate_changed)
		var chips := HBoxContainer.new()
		chips.add_theme_constant_override("separation", 4)
		body.add_child(chips)
		for v in (["5", "20", "50"] if area_mode == 1 else ["100", "500", "2000"]):
			var ch := _make_button(chips, v + (" L" if area_mode == 1 else " mg"), func():
				surface_dose.text = v
				area_preview()
			, "chip")
			ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Apply water to area" if area_mode == 1 else "Apply nitrogen to area", apply_area_material, "primary")
		return

	if area_mode == 3:
		body.add_child(area_stock)
		var pat_row := HBoxContainer.new()
		pat_row.add_theme_constant_override("separation", 3)
		body.add_child(pat_row)
		for spec in [["rows", "Alley Rows"], ["grid", "Grid / Grove"], ["nuclei", "Nuclei"]]:
			var pk: String = spec[0]
			var pb := _make_button(pat_row, spec[1], func():
				pattern_kind = pk
				show_page("Area")
			, "pill")
			pb.toggle_mode = true
			pb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			pb.set_pressed_no_signal(pattern_kind == pk)
		var r_sp := SpinBox.new()
		r_sp.min_value = 0.8
		r_sp.max_value = 40.0
		r_sp.step = 0.5
		r_sp.suffix = " m"
		r_sp.value = pattern_row_spacing_m
		r_sp.value_changed.connect(func(v: float):
			pattern_row_spacing_m = v
			area_preview()
		)
		input_row(body, "Row spacing", r_sp)
		var c_sp := SpinBox.new()
		c_sp.min_value = 0.6
		c_sp.max_value = 30.0
		c_sp.step = 0.5
		c_sp.suffix = " m"
		c_sp.value = pattern_col_spacing_m
		c_sp.value_changed.connect(func(v: float):
			pattern_col_spacing_m = v
			area_preview()
		)
		input_row(body, "In-row spacing", c_sp)
		if pattern_kind == "rows":
			var ori_cb := CheckBox.new()
			ori_cb.focus_mode = Control.FOCUS_NONE
			ori_cb.text = "East–West rows (unchecked = North–South)"
			ori_cb.button_pressed = pattern_east_west
			ori_cb.toggled.connect(func(v: bool):
				pattern_east_west = v
				area_preview()
			)
			body.add_child(ori_cb)
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Plant pattern in area", _apply_pattern_plant, "primary")
		return

	if area_mode == 4:
		var m_chips := HBoxContainer.new()
		m_chips.add_theme_constant_override("separation", 3)
		body.add_child(m_chips)
		for spec in [["Lawn 5 cm", 5.0], ["Trim 8 cm", 8.0], ["Weed 1 cm", 1.0]]:
			var h_cm: float = spec[1]
			var ch := _make_button(m_chips, spec[0], func():
				mow_height_cm = h_cm
				show_page("Area")
			, "chip")
			ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var mh_sb := SpinBox.new()
		mh_sb.min_value = 0.5
		mh_sb.max_value = 40.0
		mh_sb.step = 0.5
		mh_sb.suffix = " cm"
		mh_sb.value = mow_height_cm
		mh_sb.value_changed.connect(func(v: float): mow_height_cm = v)
		input_row(body, "Cut height", mh_sb)
		var rm_cb := CheckBox.new()
		rm_cb.focus_mode = Control.FOCUS_NONE
		rm_cb.text = "Export clippings (unchecked = mulch-mow)"
		rm_cb.button_pressed = mow_remove_clippings
		rm_cb.toggled.connect(func(v: bool): mow_remove_clippings = v)
		body.add_child(rm_cb)
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Mow / Weed selected area", func():
			apply_events({
				"kind": "mow_ground",
				"cells": sketch.sorted_cells(),
				"target_height_m": mow_height_cm / 100.0,
				"remove_clippings": mow_remove_clippings,
			}, "Mow / Weed " + _entry_name(area_name_input, "area"))
		, "primary")
		return

	if area_mode == 5:
		var mc := HBoxContainer.new()
		mc.add_theme_constant_override("separation", 3)
		body.add_child(mc)
		for spec in [["Light 3 cm", 45.0], ["Std 6 cm", 95.0], ["Heavy 10 cm", 150.0]]:
			var mv: float = spec[1]
			var ch := _make_button(mc, spec[0], func():
				mulch_mol_c_m2 = mv
				show_page("Area")
			, "chip")
			ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var md_sb := SpinBox.new()
		md_sb.min_value = 10.0
		md_sb.max_value = 250.0
		md_sb.step = 5.0
		md_sb.suffix = " mol C/m²"
		md_sb.value = mulch_mol_c_m2
		md_sb.value_changed.connect(func(v: float): mulch_mol_c_m2 = v)
		input_row(body, "Mulch load", md_sb)
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Apply organic mulch to area", func():
			apply_events({
				"kind": "apply_mulch",
				"cells": sketch.sorted_cells(),
				"mol_c_per_m2": mulch_mol_c_m2,
			}, "Mulch " + _entry_name(area_name_input, "area"))
		, "primary")
		return

	if area_mode == 6:
		var ac := HBoxContainer.new()
		ac.add_theme_constant_override("separation", 3)
		body.add_child(ac)
		for spec in [["Topdress 40", 40.0, 800], ["Compost 120", 120.0, 2400], ["Humus 240", 240.0, 4800]]:
			var av_c: float = float(spec[1])
			var av_n: int = int(spec[2])
			var ch := _make_button(ac, str(spec[0]), func():
				amend_mol_c_m2 = av_c
				amend_mg_n_m2 = av_n
				show_page("Area")
			, "chip")
			ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var ac_sb := SpinBox.new()
		ac_sb.min_value = 5.0
		ac_sb.max_value = 400.0
		ac_sb.step = 5.0
		ac_sb.suffix = " mol C/m²"
		ac_sb.value = amend_mol_c_m2
		ac_sb.value_changed.connect(func(v: float):
			amend_mol_c_m2 = v
			area_preview()
		)
		input_row(body, "Organic C", ac_sb)
		var an_sb := SpinBox.new()
		an_sb.min_value = 0
		an_sb.max_value = 25000
		an_sb.step = 200
		an_sb.suffix = " mg N/m²"
		an_sb.value = amend_mg_n_m2
		an_sb.value_changed.connect(func(v: float): amend_mg_n_m2 = int(v))
		input_row(body, "Organic N", an_sb)
		preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		EditorTheme.apply_tnum(preview)
		body.add_child(preview)
		area_preview()
		_make_button(body, "Amend soil in selected area", func():
			apply_events({
				"kind": "amend_soil",
				"cells": sketch.sorted_cells(),
				"organic_mol_c_per_m2": amend_mol_c_m2,
				"organic_mg_n_per_m2": amend_mg_n_m2,
			}, "Amend soil " + _entry_name(area_name_input, "area"))
		, "primary")
		return

	body.add_child(area_stock)
	if rate.text.is_empty():
		rate.text = "1"
	input_row(body, "Seeds / m²", rate)
	carbon.placeholder_text = "Seed mass (mol C)"
	input_row(body, "mol C / seed", carbon)
	var presets_row := HBoxContainer.new()
	presets_row.add_theme_constant_override("separation", 3)
	body.add_child(presets_row)
	for preset in [["Grass 0.05m", "0.00005"], ["Herb 1m", "0.001"], ["Tree 50m", "0.05"]]:
		var ch := _make_button(presets_row, preset[0], func():
			carbon.text = preset[1]
		, "chip")
		ch.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		ch.tooltip_text = "Set %s mol C per seed" % preset[1]
	if not rate.text_changed.is_connected(rate_changed):
		rate.text_changed.connect(rate_changed)
	preview.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(preview)
	preview.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	body.add_child(preview)
	area_preview()
	_make_button(body, "Sow selected area", sow_area, "primary")
	var note := label(body, "Sowing adds seed lots to the soil seed bank. Emergence follows the scenario’s recruitment rules.")
	note.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	note.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)

func rate_changed(_value: String) -> void:
	area_preview()

func finish_area() -> void:
	if not sketch.finish_polygon():
		var message := "Add at least three corners." if sketch.vertices.size() < 3 else "Outline cannot cross itself. Press Backspace to undo a corner."
		notice(message, "warn")
		return
	if area_drawing:
		end_trace()
	else:
		_refresh_mode_banner()

func update_selection_overlay() -> void:
	if page == "Area" and panel.visible:
		plot.mark_cells(sketch.cells, EditorTheme.GIZMO_CELL_MASK)

func area_preview() -> void:
	var is_ls: bool = bool(host.layout.get("has_cohort_landscape", false))
	var area: float = sketch.cells.size() * sketch.width_m * sketch.width_m
	var area_txt := ("%.1f ha" % (area / 10000.0)) if is_ls else ("%.2f m²" % area)
	if not preparing_treatment or is_ls:
		preview.text = "%d selected cells · %s" % [sketch.cells.size(), area_txt]
	elif area_mode == 0:
		var total := roundf(area * rate.text.to_float())
		preview.text = "%d cells · %s · %s seeds" % [
			sketch.cells.size(), area_txt,
			str(int(total)) if rate.text.is_valid_float() and is_finite(total) and total >= 0 and total <= 4294967295 else "—",
		]
	elif area_mode == 3:
		var pts := _compute_pattern_points()
		preview.text = "%d cells · %s · %d plants (%s)" % [sketch.cells.size(), area_txt, pts.size(), pattern_kind]
	elif area_mode == 4:
		preview.text = "%d cells · %s · Mow to %.0f cm" % [sketch.cells.size(), area_txt, mow_height_cm]
	elif area_mode == 5:
		preview.text = "%d cells · %s · %.0f mol C/m² mulch" % [sketch.cells.size(), area_txt, mulch_mol_c_m2]
	elif area_mode == 6:
		preview.text = "%d cells · %s · +%.0f mol C/m² compost" % [sketch.cells.size(), area_txt, amend_mol_c_m2]
	else:
		var dose_str := surface_dose.text.strip_edges()
		if dose_str.is_valid_float() and dose_str.to_float() > 0.0:
			var quantity := dose_str.to_float() * sketch.cells.size()
			preview.text = "%d cells · %s · %.1f %s total" % [sketch.cells.size(), area_txt, quantity, "L" if area_mode == 1 else "mg N"]
		else:
			preview.text = "%d cells · %s · —" % [sketch.cells.size(), area_txt]
	if not sketch.vertices.is_empty():
		preview.text += " · %d corners" % sketch.vertices.size()
	if map_finish != null and is_instance_valid(map_finish):
		map_finish.disabled = sketch.vertices.size() < 3

func _point_blocked_by_building(pe: float, pn: float) -> bool:
	for b: Dictionary in sketch.buildings:
		if b.has("footprint"):
			var fp: PackedVector2Array = b.footprint
			if fp.size() >= 3 and Geometry2D.is_point_in_polygon(Vector2(pe, pn), fp):
				return true
		elif b.has("a") and b.has("b"):
			var a: Vector3 = b.a
			var z: Vector3 = b.b
			if pe >= minf(a.x, z.x) and pe <= maxf(a.x, z.x) and pn >= minf(-a.z, -z.z) and pn <= maxf(-a.z, -z.z):
				return true
	return false

func _compute_pattern_points() -> Array[Vector2]:
	var out: Array[Vector2] = []
	if sketch.cells.is_empty():
		return out
	var cols: int = sketch.grid.x
	var rows: int = sketch.grid.y
	var cm: float = maxf(sketch.width_m, 0.1)
	var min_x := cols
	var max_x := 0
	var min_y := rows
	var max_y := 0
	for id: int in sketch.cells:
		@warning_ignore("integer_division")
		var gx := id % cols
		@warning_ignore("integer_division")
		var gy := id / cols
		min_x = mini(min_x, gx)
		max_x = maxi(max_x, gx)
		min_y = mini(min_y, gy)
		max_y = maxi(max_y, gy)
	var e0 := float(min_x) * cm + 0.35
	var e1 := float(max_x + 1) * cm - 0.35
	var n0 := float(min_y) * cm + 0.35
	var n1 := float(max_y + 1) * cm - 0.35
	var max_e := float(cols) * cm - 0.15
	var max_n := float(rows) * cm - 0.15
	var r_step := maxf(0.6, pattern_row_spacing_m)
	var c_step := maxf(0.5, pattern_col_spacing_m)

	var try_add := func(pe: float, pn: float) -> void:
		if out.size() >= 250 or pe < 0.15 or pn < 0.15 or pe > max_e or pn > max_n:
			return
		var cx := clampi(int(pe / cm), 0, cols - 1)
		var cy := clampi(int(pn / cm), 0, rows - 1)
		var cid := cy * cols + cx
		if not sketch.cells.has(cid):
			return
		if not plot.active_cell_mask.is_empty() and cid < plot.active_cell_mask.size() and plot.active_cell_mask[cid] == 0:
			return
		if _point_blocked_by_building(pe, pn):
			return
		out.append(Vector2(snappedf(pe, 0.05), snappedf(pn, 0.05)))

	if pattern_kind == "nuclei":
		var n_step := maxf(2.0, r_step * 1.8)
		var nuc_r := clampf(c_step * 0.45, 0.5, 1.5)
		var ny := n0 + nuc_r
		while ny <= n1:
			var nx := e0 + nuc_r
			while nx <= e1:
				for k in 3:
					var ang := float(k) * TAU / 3.0 + 0.3
					try_add.call(nx + cos(ang) * nuc_r, ny + sin(ang) * nuc_r)
				nx += n_step
			ny += n_step
	elif pattern_kind == "grid":
		var row_i := 0
		var y := n0
		while y <= n1:
			var x := e0 + (c_step * 0.5 if (row_i % 2) == 1 else 0.0)
			while x <= e1:
				try_add.call(x, y)
				x += c_step
			y += r_step
			row_i += 1
	else: # "rows"
		if pattern_east_west:
			var y := n0
			while y <= n1:
				var x := e0
				while x <= e1:
					try_add.call(x, y)
					x += c_step
				y += r_step
		else:
			var x := e0
			while x <= e1:
				var y := n0
				while y <= n1:
					try_add.call(x, y)
					y += c_step
				x += r_step
	return out

func _apply_pattern_plant() -> void:
	if not stock_ready(area_stock):
		return
	if sketch.cells.is_empty() or not sketch.vertices.is_empty():
		notice("Finish the treatment area first.", "warn")
		return
	var pts := _compute_pattern_points()
	if pts.is_empty():
		notice("No open planting positions fit inside this area at the chosen spacing.", "warn")
		return
	var plantings: Array = []
	var at_tick: int = int(host.frame.state_at) + int(host.layout.step)
	for pt: Vector2 in pts:
		var action := {"kind": "transplant"}
		if host.layout.physical_soil and host.frame.soil_layers != null:
			var zones: Array = host.frame.soil_layers.planting_zones_at(pt.x, pt.y)
			if zones.is_empty():
				continue
			action["root_zone"] = zones[0].id
		plantings.append({
			"at": at_tick,
			"template": area_stock.selected_id,
			"east_m": pt.x,
			"north_m": pt.y,
			"action": action,
		})
	if plantings.is_empty():
		notice("No valid root zones found inside this area.", "warn")
		return
	if apply_plan({
		"protocol": "planting-plan",
		"plantings": plantings,
	}, "Pattern plant %d × %s" % [plantings.size(), area_stock.selected_title]):
		pending["stock_id"] = area_stock.selected_id

func _apply_area_landscape_manage() -> void:
	if sketch.cells.is_empty() or not sketch.vertices.is_empty():
		notice("Finish the landscape polygon first.", "warn")
		return
	var tool_name: String = ["thin", "enrich", "firebreak", "burn"][clampi(ls_area_mode, 0, 3)]
	var cells := sketch.sorted_cells()
	apply_events(
		{"kind": "landscape_manage", "cells": cells, "intervention": _build_landscape_intervention_dict(tool_name)},
		"%s (%d cells)" % [_landscape_tool_title(tool_name), cells.size()],
	)

func save_area() -> void:
	if (sketch.cells.is_empty() and sketch.outlines.is_empty()) or not sketch.vertices.is_empty():
		notice("Finish a nonempty area first.", "warn")
		return
	if library.put({"kind": "area", "name": _entry_name(area_name_input, "Planting area"), "cells": sketch.sorted_cells(), "outlines": sketch.saved_outlines()}).is_empty():
		notice("Could not save this area.", "error")
		return
	area_name_input.clear()
	show_page("Area")

func recall_area(id: String) -> void:
	var entry: Dictionary = library.entries[id]
	sketch.replace_cells(entry.cells, entry.get("outlines", []))

func apply_area_material() -> void:
	if sketch.cells.is_empty() or not sketch.vertices.is_empty():
		notice("Finish the treatment area first.", "warn")
		return
	var material: Dictionary
	if area_mode == 1 and surface_dose.text.is_valid_float() and is_finite(surface_dose.text.to_float()) and surface_dose.text.to_float() > 0:
		material = {"kind": "water", "litres_per_cell": surface_dose.text.to_float()}
	elif area_mode == 2 and surface_dose.text.is_valid_int() and surface_dose.text.to_int() > 0 and surface_dose.text.to_int() <= 4294967295:
		material = {"kind": "mineral_n", "mg_per_cell": surface_dose.text.to_int()}
	else:
		notice("Enter positive litres or whole milligrams per cell.", "warn")
		return
	apply_plan({
		"protocol": "cell-application",
		"cells": sketch.sorted_cells(),
		"at": host.frame.state_at + host.layout.step,
		"material": material,
	}, ("Water " if area_mode == 1 else "Fertilize ") + _entry_name(area_name_input, "area"))

func sow_area() -> void:
	if not stock_ready(area_stock):
		return
	if sketch.cells.is_empty() or not sketch.vertices.is_empty():
		notice("Select a stock and finish the treatment area.", "warn")
		return
	if not carbon.text.is_valid_float() or not is_finite(carbon.text.to_float()) or carbon.text.to_float() <= 0 or not rate.text.is_valid_float() or not is_finite(rate.text.to_float()) or rate.text.to_float() <= 0:
		notice("Enter positive seed carbon and a positive sowing rate.", "warn")
		return
	if apply_plan({
		"protocol": "area-sowing",
		"at": host.frame.state_at + host.layout.step,
		"template": area_stock.selected_id,
		"cells": sketch.sorted_cells(),
		"seeds_per_m2": rate.text.to_float(),
		"mol_c_per_seed": carbon.text.to_float(),
	}, "Sow " + _entry_name(area_name_input, "area")):
		pending["stock_id"] = area_stock.selected_id

func _entry_name(field: LineEdit, fallback: String) -> String:
	var value := field.text.strip_edges()
	return fallback if value.is_empty() else value.left(100)

func _bookmark_row(id: String, title: String, on_select: Callable, removable: bool, badge_text := "") -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 3)
	body.add_child(row)
	var b := _make_button(row, title, on_select, "secondary")
	b.alignment = HORIZONTAL_ALIGNMENT_LEFT
	b.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	b.gui_input.connect(func(e):
		if e is InputEventMouseButton and e.button_index == MOUSE_BUTTON_RIGHT and e.pressed:
			open_marker_menu(id)
			b.accept_event()
	)
	if not badge_text.is_empty():
		_badge(row, badge_text, "neutral")
	var ren := _make_button(row, "✎", func():
		marker_id = id
		marker_action(0)
	, "ghost")
	ren.tooltip_text = "Rename"
	if removable:
		var del := _make_button(row, "×", func():
			marker_id = id
			marker_action(1)
		, "ghost")
		del.tooltip_text = "Remove"
		del.add_theme_color_override("font_color", EditorTheme.DANGER)

func open_marker_menu(id: String) -> void:
	marker_id = id
	menu.set_item_disabled(1, library.entries[id].kind == "branch")
	menu.position = Vector2i(get_viewport().get_mouse_position())
	menu.popup()

func marker_action(action: int) -> void:
	if not library.entries.has(marker_id):
		return
	if action == 1:
		if not library.remove_marker(marker_id):
			notice("Could not remove this item.", "warn")
	else:
		new_name.text = library.entries[marker_id].name
		rename_dialog.popup_centered()
		new_name.grab_focus()
		new_name.select_all()
		return
	if panel.visible:
		show_page(page)

# --- Right Panel: Views Tab ---
func views_page() -> void:
	view_name_input.placeholder_text = "Viewpoint name"
	input_row(body, "View name", view_name_input)
	_make_button(body, "Save current viewpoint", save_view, "primary")
	var has_views := false
	for id in library.entries:
		if library.entries[id].kind == "view":
			if not has_views:
				body.add_child(HSeparator.new())
				_section_caption(body, "Saved Viewpoints")
				has_views = true
			var entry: Dictionary = library.entries[id]
			var is_o := bool(entry.get("orthographic", false))
			var is_t := float(entry.get("orbit_pitch", -0.5)) <= -PI * 0.5 + 0.02
			var mode_tag := "Plan" if (is_o and is_t) else ("Ortho" if is_o else "3D")
			_bookmark_row(id, entry.name, recall_view.bind(id), true, mode_tag)
	undo_button()

func save_view() -> void:
	var state: Dictionary = plot.get_camera_state()
	state["kind"] = "view"
	state["name"] = _entry_name(view_name_input, "View %d" % [library.entries.size() + 1])
	if library.put(state).is_empty():
		notice("Could not save this viewpoint.", "error")
		return
	view_name_input.clear()
	show_page("Views")

func recall_view(id: String) -> void:
	if not library.entries.has(id):
		return
	var v: Dictionary = library.entries[id]
	plot.apply_camera_state(v)
	close_panel()

func undo_button() -> void:
	if not library.removed.is_empty():
		_make_button(body, "Undo removal", func():
			if not library.undo_remove():
				notice("Could not restore this item.", "warn")
			show_page(page)
		, "secondary")

# --- Right Panel: History & Audit Tab (Links to Timeline Studio + Live Diff + Climate/Balance) ---
func history_page() -> void:
	timeline_readout = label(body, "")
	timeline_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(timeline_readout)
	var intro := label(body, "Manage parallel branches, zoomable time navigation, and checkpoints in the Timeline Studio (T).")
	intro.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	intro.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	var open_tl_row := HBoxContainer.new()
	open_tl_row.add_theme_constant_override("separation", 6)
	body.add_child(open_tl_row)
	var open_tl_btn := _make_button(open_tl_row, "Open Timeline Studio (T)", func(): set_timeline_open(true), "primary")
	open_tl_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_make_button(open_tl_row, "+ Fork", func(): _on_fork_branch(host.active_branch_id, int(host.frame.at), ""), "pill")

	# Baseline vs Branch Numeric Diff (Bucket 3 Engine Bridge!)
	if host.frame.managed or not last_alternative.is_empty():
		body.add_child(HSeparator.new())
		_section_caption(body, "Baseline vs Branch Comparison")
		branch_diff_readout = label(body, "Click Compare to compute exact Baseline vs Branch deltas.")
		branch_diff_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		branch_diff_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		EditorTheme.apply_tnum(branch_diff_readout)
		if not branch_diff_result.is_empty():
			_render_branch_diff()
		var cmp_row := HBoxContainer.new()
		cmp_row.add_theme_constant_override("separation", 6)
		body.add_child(cmp_row)
		var cmp_b := _make_button(cmp_row, "Compare at date", func():
			if host.bridge.request_branch_comparison(host.frame.state_at):
				host.reading_analysis = true
				branch_diff_readout.text = "Computing exact branch comparison…"
			else:
				notice("No active branch loaded to compare.", "warn")
		, "secondary")
		cmp_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		_make_button(cmp_row, "Charts (G)", toggle_analytics, "pill")
		_make_button(cmp_row, "Flip (B)", _toggle_branch, "pill")

	# Collapsible Scheduled Events viewer + Cancel future events (schedule-revision)
	var evs: Array = host.frame.get("events", [])
	body.add_child(HSeparator.new())
	_disclosure_header(body, "Scheduled Events (%d)" % evs.size(), events_drawer_open, func():
		events_drawer_open = not events_drawer_open
		show_page("History")
	)
	if events_drawer_open:
		if evs.is_empty():
			var empty_l := label(body, "No scheduled management events on this branch.")
			empty_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
			empty_l.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
		else:
			var shown := 0
			for ev: Dictionary in evs:
				if shown >= 24:
					var more_l := label(body, "… and %d more events" % (evs.size() - shown))
					more_l.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
					more_l.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
					break
				shown += 1
				var erow := HBoxContainer.new()
				erow.add_theme_constant_override("separation", 4)
				body.add_child(erow)
				var stamp := Time.get_datetime_string_from_unix_time(int(ev.at), true).left(16)
				var txt := Label.new()
				txt.text = "%s · %s" % [stamp, str(ev.summary)]
				txt.size_flags_horizontal = Control.SIZE_EXPAND_FILL
				txt.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
				txt.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
				txt.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY if bool(ev.future) else EditorTheme.TEXT_SUBTLE)
				EditorTheme.apply_tnum(txt)
				erow.add_child(txt)
				if bool(ev.future):
					var seq_id: int = int(ev.sequence)
					var at_utc: int = int(ev.at)
					var cancel_b := _make_button(erow, "×", func(): _cancel_scheduled_event(seq_id, at_utc), "ghost")
					cancel_b.tooltip_text = "Cancel scheduled event #%d" % seq_id
					cancel_b.add_theme_color_override("font_color", EditorTheme.DANGER)

	body.add_child(HSeparator.new())
	_section_caption(body, "Branches at Displayed Date")
	var base_b := _make_button(body, "Baseline", switch_to.bind(host.frame.reference_manifest, -1), "primary" if not host.frame.managed else "secondary")
	base_b.alignment = HORIZONTAL_ALIGNMENT_LEFT
	var seen := {}
	for id in library.entries:
		var data: Dictionary = library.entries[id]
		if data.kind == "branch":
			seen[id] = true
			var parent_name: String = "Baseline" if data.parent == host.frame.reference_manifest else library.branch_name(data.parent)
			var meta := label(body, "%s ↳ %s" % [parent_name, Time.get_date_string_from_unix_time(int(data.at))])
			meta.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
			meta.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
			_bookmark_row(id, data.name, switch_to.bind(id, -1), false, "Active" if id == host.frame.manifest else "")
	for file in DirAccess.get_files_at(library.directory):
		var id := file.get_basename()
		if file.ends_with(".archive") and not seen.has(id) and id != host.frame.reference_manifest:
			var ab := _make_button(body, library.branch_name(id), switch_to.bind(id, -1), "secondary")
			ab.alignment = HORIZONTAL_ALIGNMENT_LEFT

	var has_cp := false
	for id in library.entries:
		var data: Dictionary = library.entries[id]
		if data.kind == "checkpoint":
			if not has_cp:
				body.add_child(HSeparator.new())
				_section_caption(body, "Checkpoints")
				has_cp = true
			_bookmark_row(id, data.name, switch_to.bind(data.manifest, int(data.at)), true)
	undo_button()

func _cancel_scheduled_event(seq_id: int, scheduled_at: int) -> void:
	apply_plan({
		"protocol": "schedule-revision",
		"changes": [{
			"operation": "cancel",
			"sequence": seq_id,
			"scheduled_at": scheduled_at,
		}],
	}, "Cancel event #%d" % seq_id)

func _render_branch_diff() -> void:
	var plot_diff: Dictionary = branch_diff_result.get("plot", {})
	if plot_diff.is_empty():
		branch_diff_readout.text = "No comparison data."
		return
	var fmt_delta := func(key: String, scale: float, unit: String) -> String:
		var pair: Dictionary = plot_diff.get(key, {})
		var d := float(pair.get("difference", 0.0)) * scale
		var sign := "+" if d > 1e-9 else ""
		return "%s%.2f %s" % [sign, d, unit]
	var plants: Array = branch_diff_result.get("plants", [])
	var changed_plants := 0
	for p: Dictionary in plants:
		if str(p.get("status", "")) != "same_planting":
			changed_plants += 1
		else:
			var d: Variant = p.get("difference", null)
			if d is Dictionary and (absf(float(d.get("live_carbon_mol_c", 0.0))) > 1e-4 or int(d.get("stems", 0)) != 0):
				changed_plants += 1
	var lines := PackedStringArray([
		"Δ Carbon %s · Δ Soil water %s" % [fmt_delta.call("stored_carbon_mol_c", 1.0, "mol C"), fmt_delta.call("soil_water_m3", 1000.0, "L")],
		"Δ Irrigation %s · Δ Uptake %s" % [fmt_delta.call("irrigation_m3", 1000.0, "L"), fmt_delta.call("transpiration_m3", 1000.0, "L")],
		"Changed plants · %d of %d" % [changed_plants, plants.size()],
	])
	branch_diff_readout.text = "\n".join(lines)

func seek_to(at: int) -> void:
	if not pending.is_empty() or host.editing:
		return
	host.set_playing(false)
	host.set_cursor(at, host.managed)

func save_checkpoint(title: String) -> void:
	if host.busy or host.frame.is_empty() or host.frame.at != host.cursor or not pending.is_empty() or not files_ok:
		return
	host.set_playing(false)
	var f: Dictionary = host.frame
	var record := {
		"kind": "checkpoint",
		"name": title if not title.is_empty() else "Checkpoint " + Time.get_datetime_string_from_unix_time(f.at, true).left(16),
		"manifest": f.manifest,
		"at": f.at,
	}
	if host.bridge.save_archive(library.archive(f.manifest), f.state_at, f.managed):
		host.busy = true
		pending = record

func switch_to(manifest: String, when: int) -> void:
	if host.busy or host.frame.is_empty() or not pending.is_empty():
		return
	host.set_playing(false)
	var at: int = host.frame.at if when < 0 else when
	if manifest == host.frame.reference_manifest or manifest == "baseline":
		if host.active_branch_id != "baseline":
			last_alternative = host.active_branch_id
		if host.switch_branch("baseline", at):
			pending = {"kind": "restore"}
		return
	if manifest == host.frame.manifest or manifest == host.active_branch_id:
		host.set_cursor(at, manifest != host.frame.reference_manifest)
		return
	for raw_b in host.branches_state.get("branches", []):
		var b: Dictionary = raw_b
		if str(b.get("id", "")) == manifest or str(b.get("manifest", "")) == manifest:
			if host.switch_branch(str(b.get("id", "")), at):
				pending = {"kind": "restore"}
			return
	if host.bridge.recall_branch_at(library.archive(manifest), at):
		pending = {"kind": "restore"}
		host.stage_plan(true)

func start_trace(exclude: bool) -> void:
	preparing_treatment = false
	stamping = false
	close_inspector()
	area_drawing = true
	sketch.excluding = exclude
	show_page("Area")

func end_trace() -> void:
	area_drawing = false
	notice("Area footprint updated.", "success")
	show_page("Area")

func trace_pixel(point: Vector3) -> Vector2:
	var vp: Vector2 = plot.camera.get_viewport().get_visible_rect().size
	return plot.global_position + plot.camera.unproject_position(point) * plot.size / vp

# --- Live Inspection Readout & Physiology Meters ---
func update_inspection(frame: Dictionary, plant: Dictionary) -> void:
	if inspection_readout == null or not is_instance_valid(inspection_readout):
		return
	inspection_readout.tooltip_text = ""
	if target_position != null and is_instance_valid(target_position) and target.has("east"):
		target_position.text = "%.1f m E · %.1f m N" % [float(target.east), float(target.north)]
	if not target.has("east"):
		return
	var cell := clampi(int(target.east / host.layout.cell_m) + int(target.north / host.layout.cell_m) * int(host.layout.columns), 0, frame.water_m.size() - 1)
	var elev_str := ""
	if target.has("point") and not plot.terrain_grid.is_empty():
		elev_str = " · Elev %.2f m" % float(target.point.y)
	var mask_str := ""
	if not plot.active_cell_mask.is_empty() and cell < plot.active_cell_mask.size():
		mask_str = " · Inside parcel" if plot.active_cell_mask[cell] != 0 else " · Outside parcel boundary"
	var lines := PackedStringArray(["Soil water %.1f mm · Surface light %.1f µmol m⁻² s⁻¹%s%s" % [1000.0 * frame.water_m[cell], frame.ppfd[cell], elev_str, mask_str]])
	if plant.is_empty() and frame.has("groundcover_cover"):
		var gc_cov: PackedFloat32Array = frame.groundcover_cover
		var gc_h: PackedFloat32Array = frame.get("groundcover_height_m", PackedFloat32Array())
		var gc_mul: PackedFloat32Array = frame.get("groundcover_mulch", PackedFloat32Array())
		if cell < gc_cov.size():
			var h_cm := (float(gc_h[cell]) * 100.0) if cell < gc_h.size() else 0.0
			var mul_pct := (float(gc_mul[cell]) * 100.0) if cell < gc_mul.size() else 0.0
			lines.append("Clonal turf %.0f%% (%.0f cm) · Mulch %.0f%%" % [float(gc_cov[cell]) * 100.0, h_cm, mul_pct])
	if not plant.is_empty():
		lines.append("Cumulative water · %.3f L uptake · %.3f L unmet" % [1000.0 * plant.uptake, 1000.0 * plant.unmet])
		if plant.get("leaf_ppfd") != null:
			lines.append("Leaf light · %.1f µmol m⁻² s⁻¹" % float(plant.leaf_ppfd))
		if plant.has("crown_survey"):
			var survey: Dictionary = plant.crown_survey
			lines.append("%s · surveyed crown (clearance %.1f m)" % [survey.taxon, float(survey.clearance_m)])
			lines.append("Reach · N %.1f · E %.1f · S %.1f · W %.1f m" % [survey.north_m, survey.east_m, survey.south_m, survey.west_m])
			inspection_readout.tooltip_text = survey.source
		if plant.has("seasonal"):
			var s: Dictionary = plant.seasonal
			lines.append(String(s.badge))
			if float(s.get("flowering_pct", 0.0)) > 0.0 or float(s.get("fruiting_pct", 0.0)) > 0.0:
				lines.append("Phenology · Flowering %.0f%% · Fruiting %.0f%%" % [float(s.get("flowering_pct", 0.0)), float(s.get("fruiting_pct", 0.0))])
			if inspection_readout.tooltip_text.is_empty() and s.has("source"):
				inspection_readout.tooltip_text = String(s.source)
		if plant.form == "Sunflower":
			var opening := preload("res://specimen.gd").sunflower_opening(plant)
			var stage: String = "Growing stem · daily tracking" if opening == 0 else ("Open head · faces east" if opening == 1 else "Opening head · tracking diminishes")
			if opening < 1 and frame.sunrise_cycle_fraction == null:
				stage = "Growing tip upright · no sunrise–sunset cycle"
			lines.append(stage)
			inspection_readout.tooltip_text = "Illustrative display stage inferred from structural carbon per stem."
	inspection_readout.text = "\n".join(lines)
	_update_phys_meters(plant)

func _add_phys_meter(parent: Control, caption: String) -> Dictionary:
	var r := HBoxContainer.new()
	r.add_theme_constant_override("separation", 6)
	parent.add_child(r)
	var name_l := Label.new()
	name_l.text = caption
	name_l.custom_minimum_size.x = 64
	name_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	name_l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	r.add_child(name_l)
	var bar := ProgressBar.new()
	bar.min_value = 0.0
	bar.max_value = 100.0
	bar.show_percentage = false
	bar.custom_minimum_size = Vector2(120, 8)
	bar.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	bar.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	r.add_child(bar)
	var val_l := Label.new()
	val_l.custom_minimum_size.x = 46
	val_l.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	val_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(val_l)
	r.add_child(val_l)
	return {"bar": bar, "val": val_l}

func _set_meter(key: String, frac: float, warn_lo := 0.55, crit_lo := 0.30) -> void:
	if not phys_bars.has(key):
		return
	var entry: Dictionary = phys_bars[key]
	var pct := clampf(frac * 100.0, 0.0, 100.0)
	var bar: ProgressBar = entry.bar
	var val_l: Label = entry.val
	bar.value = pct
	val_l.text = "%d%%" % roundi(pct)
	var col := EditorTheme.ACCENT if frac >= warn_lo else (EditorTheme.WARN if frac >= crit_lo else EditorTheme.DANGER)
	bar.add_theme_stylebox_override("fill", EditorTheme.meter_style(col))

func _update_phys_meters(plant: Dictionary) -> void:
	if plant.is_empty() or phys_bars.is_empty():
		return
	if plant.has("bio_state"):
		var bio: Dictionary = plant.bio_state
		_set_meter("water", float(bio.get("water_stress_ema", 1.0)), 0.55, 0.25)
		_set_meter("light", float(bio.get("light_share_ema", 1.0)), 0.40, 0.15)
		_set_meter("nitrogen", float(bio.get("nitrogen_factor", 1.0)), 0.70, 0.45)
	var structural := maxf(float(plant.get("structural", 1.0)), 1e-6)
	var reserve_share := float(plant.get("reserve", 0.0)) / structural
	_set_meter("reserve", clampf(reserve_share / 0.25, 0.0, 1.0), 0.40, 0.20)
	if phys_bars.has("reserve"):
		phys_bars["reserve"].val.text = "%.1f%%" % (reserve_share * 100.0)
	if phys_meta != null and is_instance_valid(phys_meta):
		var bits := PackedStringArray()
		if plant.has("organs"):
			var o: Dictionary = plant.organs
			bits.append("Leaves %.1f · Wood %.1f · Roots %.1f mol C" % [float(o.leaf_mol_c), float(o.wood_mol_c), float(o.root_mol_c)])
		if plant.has("bio_state"):
			var bio: Dictionary = plant.bio_state
			var extra := PackedStringArray()
			if float(bio.stress_days) > 0.05:
				extra.append("Stress %.1f d" % float(bio.stress_days))
			if int(bio.frost_events) > 0:
				extra.append("Frost ×%d" % int(bio.frost_events))
			if float(bio.reproductive_export_mol_c) > 0.05:
				extra.append("Reproduction %.1f mol C" % float(bio.reproductive_export_mol_c))
			if not extra.is_empty():
				bits.append(" · ".join(extra))
		phys_meta.text = "\n".join(bits)

# --- Crown Shape (Symmetric + Asymmetric N/E/S/W) ---
func _crown_lift_page(plant: Dictionary) -> void:
	var h := float(plant.height_m)
	var survey: Dictionary = plant.get("crown_survey", {})
	var cur_clear := float(survey.get("clearance_m", minf(1.0, h * 0.25)))
	var cur_n := float(survey.get("north_m", maxf(0.8, h * 0.35)))
	var cur_e := float(survey.get("east_m", cur_n))
	var cur_s := float(survey.get("south_m", cur_n))
	var cur_w := float(survey.get("west_m", cur_n))
	lift_clearance_m = clampf(cur_clear + 0.5, 0.1, maxf(0.2, h - 0.3))
	lift_max_height_m = h
	lift_reach_m = cur_n
	lift_reach_n = cur_n
	lift_reach_e = cur_e
	lift_reach_s = cur_s
	lift_reach_w = cur_w

	var update_preview := func():
		if lift_directional:
			plot.show_prune_preview(plant.position, lift_clearance_m, lift_max_height_m, lift_reach_n, lift_reach_e, lift_reach_s, lift_reach_w)
		else:
			plot.show_prune_preview(plant.position, lift_clearance_m, lift_max_height_m, lift_reach_m)
	update_preview.call()

	var cl := SpinBox.new()
	cl.min_value = 0.0
	cl.max_value = maxf(0.5, h - 0.1)
	cl.step = 0.1
	cl.value = lift_clearance_m
	var mh := SpinBox.new()
	mh.min_value = 0.5
	mh.max_value = maxf(h, 1.0)
	mh.step = 0.1
	mh.value = lift_max_height_m
	cl.value_changed.connect(func(v):
		lift_clearance_m = minf(v, maxf(0.0, lift_max_height_m - 0.1))
		if absf(cl.value - lift_clearance_m) > 0.001:
			cl.set_value_no_signal(lift_clearance_m)
		update_preview.call()
	)
	mh.value_changed.connect(func(v):
		lift_max_height_m = maxf(v, lift_clearance_m + 0.1)
		if absf(mh.value - lift_max_height_m) > 0.001:
			mh.set_value_no_signal(lift_max_height_m)
		update_preview.call()
	)
	input_row(inspector.body, "Clearance (m)", cl)
	input_row(inspector.body, "Max height (m)", mh)

	if not lift_directional:
		var rc := SpinBox.new()
		rc.min_value = 0.2
		rc.max_value = maxf(cur_n * 1.5, 6.0)
		rc.step = 0.1
		rc.value = lift_reach_m
		rc.value_changed.connect(func(v):
			lift_reach_m = v
			update_preview.call()
		)
		input_row(inspector.body, "Lateral reach (m)", rc)

	_disclosure_header(inspector.body, "Directional reach (N / E / S / W)", lift_directional, func():
		lift_directional = not lift_directional
		rebuild_inspector()
	)
	if lift_directional:
		for spec in [["North reach (m)", "lift_reach_n"], ["East reach (m)", "lift_reach_e"], ["South reach (m)", "lift_reach_s"], ["West reach (m)", "lift_reach_w"]]:
			var sb := SpinBox.new()
			sb.min_value = 0.2
			sb.max_value = maxf(cur_n * 1.5, 8.0)
			sb.step = 0.1
			sb.value = get(spec[1])
			var prop: String = spec[1]
			sb.value_changed.connect(func(v):
				set(prop, float(v))
				update_preview.call()
			)
			input_row(inspector.body, spec[0], sb)

	_make_button(inspector.body, "Apply crown shape", func():
		var action := {
			"kind": "prune_crown",
			"plant": plant.id,
			"clearance_m": lift_clearance_m,
			"max_height_m": lift_max_height_m,
			"north_m": lift_reach_n if lift_directional else lift_reach_m,
			"east_m": lift_reach_e if lift_directional else lift_reach_m,
			"south_m": lift_reach_s if lift_directional else lift_reach_m,
			"west_m": lift_reach_w if lift_directional else lift_reach_m,
		}
		apply_events(action, "Crown lift #%d to %.1f m" % [plant.id, lift_clearance_m])
		plot.clear_prune_preview()
	, "primary")

# --- Sightline Visibility Probe (Fixed Keys + Structure Support + Occluding Plants) ---
func _sightline_page(plant: Dictionary) -> void:
	var eye_pos: Vector3 = plot.camera.position
	var eye_enu := Vector3(eye_pos.x, -eye_pos.z, maxf(eye_pos.y, 0.2))
	var tgt_e := float(target.east) if target.has("east") else float(target.point.x)
	var tgt_n := float(target.north) if target.has("north") else -float(target.point.z)
	if not sightline_window_open:
		if target.get("kind") == "structure" and target.has("point"):
			sightline_z_m = maxf(float(target.point.y), 0.2)
		else:
			sightline_z_m = 1.0 if plant.is_empty() else clampf(float(plant.height_m) * 0.45, 0.5, 4.0)
	var center_enu := Vector3(tgt_e, tgt_n, sightline_z_m)
	plot.show_sightline(eye_enu, center_enu, sightline_w_m, sightline_h_m)

	var hint_l := label(inspector.body, "Eye (%.1f, %.1f, %.1f m) → Target (%.1f, %.1f, %.1f m)" % [eye_enu.x, eye_enu.y, eye_enu.z, center_enu.x, center_enu.y, center_enu.z])
	hint_l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	hint_l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(hint_l)

	sightline_readout = label(inspector.body, "Computing sightline visibility…")
	sightline_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(sightline_readout)

	sightline_occluders_box = VBoxContainer.new()
	sightline_occluders_box.add_theme_constant_override("separation", 3)
	inspector.body.add_child(sightline_occluders_box)

	if not sightline_result.is_empty():
		_render_sightline_readout()

	_disclosure_header(inspector.body, "Target window & ray settings", sightline_window_open, func():
		sightline_window_open = not sightline_window_open
		rebuild_inspector()
	)
	if sightline_window_open:
		for spec in [
			["Width (m)", "sightline_w_m", 0.2, 30.0, 0.2],
			["Height (m)", "sightline_h_m", 0.2, 30.0, 0.2],
			["Elevation (m)", "sightline_z_m", 0.1, 40.0, 0.2],
			["Extinction k", "sightline_ext", 0.1, 1.5, 0.05],
		]:
			var sb := SpinBox.new()
			sb.min_value = spec[2]
			sb.max_value = spec[3]
			sb.step = spec[4]
			sb.value = get(spec[1])
			var prop: String = spec[1]
			sb.value_changed.connect(func(v):
				set(prop, float(v))
				plot.show_sightline(eye_enu, Vector3(tgt_e, tgt_n, sightline_z_m), sightline_w_m, sightline_h_m)
			)
			input_row(inspector.body, spec[0], sb)

	_make_button(inspector.body, "Measure from camera", func():
		var c: Vector3 = plot.camera.position
		var e_now := Vector3(c.x, -c.z, maxf(c.y, 0.2))
		var c_now := Vector3(tgt_e, tgt_n, sightline_z_m)
		plot.show_sightline(e_now, c_now, sightline_w_m, sightline_h_m)
		sightline_result = {}
		sightline_readout.text = "Computing sightline visibility…"
		host.reading_sightline = host.bridge.target_visibility(host.frame.state_at, host.frame.managed, e_now, c_now, sightline_w_m, sightline_h_m, 32, sightline_ext)
	, "primary")
	host.reading_sightline = host.bridge.target_visibility(host.frame.state_at, host.frame.managed, eye_enu, center_enu, sightline_w_m, sightline_h_m, 32, sightline_ext)

func _render_sightline_readout() -> void:
	var opaque := float(sightline_result.get("visible_fraction", 0.0)) * 100.0
	var porous := float(sightline_result.get("porous_visible_fraction", opaque / 100.0)) * 100.0
	var bld := float(sightline_result.get("solid_blocked_fraction", 0.0)) * 100.0
	var plt := float(sightline_result.get("plant_blocked_fraction", 0.0)) * 100.0
	sightline_readout.text = "Opaque visible · %.1f%%\nPorous visible (Beer–Lambert) · %.1f%%\nBlocked · Solids %.1f%% · Crowns %.1f%%" % [opaque, porous, bld, plt]
	if sightline_occluders_box == null or not is_instance_valid(sightline_occluders_box):
		return
	for c in sightline_occluders_box.get_children():
		sightline_occluders_box.remove_child(c)
		c.queue_free()
	var contribs: Array = sightline_result.get("plant_contributions", [])
	if contribs.is_empty():
		return
	var cap := Label.new()
	cap.text = "TOP BLOCKING CROWNS (CLICK TO INSPECT)"
	cap.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	cap.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	sightline_occluders_box.add_child(cap)
	var count := 0
	for item: Dictionary in contribs:
		if count >= 5:
			break
		var frac := float(item.get("blocked_fraction", 0.0)) * 100.0
		if frac < 0.1:
			continue
		count += 1
		var pid := int(item.get("plant_id", -1))
		var name_str := str(item.get("taxon", item.get("form", "Plant")))
		var b := _make_button(sightline_occluders_box, "%s · #%d  (%.1f%% blocked)" % [name_str, pid, frac], func():
			for p: Dictionary in host.frame.get("plants", []):
				if int(p.id) == pid:
					inspect_target({"kind": "plant", "id": p.id, "east": p.east_m, "north": p.north_m})
					frame_selection_or_site()
					break
		, "secondary")
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		EditorTheme.apply_tnum(b)

# --- Right Panel: Scene Tab (Environment & Budgets + Searchable Outliner) ---
func scene_page() -> void:
	var f: Dictionary = host.frame
	scene_observed_hash = f.hash
	if bool(host.layout.get("has_cohort_landscape", false)):
		_landscape_scene_page(f)
		return
	var plants: Array = f.get("plants", [])
	var hdr_txt := "SITE · %d × %d cells (%.1f m) · %d buildings" % [
		int(host.layout.columns), int(host.layout.rows), float(host.layout.cell_m), host.layout.buildings.size(),
	]
	if host.layout.has("active_forest_m2"):
		hdr_txt += " · %.2f ha parcel" % (float(host.layout.active_forest_m2) / 10000.0)
	if bool(host.layout.get("has_topographic_runoff", false)):
		hdr_txt += " · Runoff"
	var hdr := label(body, hdr_txt)
	hdr.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	hdr.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	EditorTheme.apply_tnum(hdr)

	# Tier-3 Collapsible Environment, Weather & Mass Budgets (already in every frame!)
	_disclosure_header(body, "Environment & Site Budgets", env_drawer_open, func():
		env_drawer_open = not env_drawer_open
		show_page("Scene")
	)
	if env_drawer_open:
		_build_environment_drawer(f)

	# Collapsible Human-Readable Simulation Stack
	var models: PackedStringArray = host.layout.get("active_models", PackedStringArray())
	if not models.is_empty():
		_disclosure_header(body, "Active Simulation Submodels (%d)" % models.size(), models_drawer_open, func():
			models_drawer_open = not models_drawer_open
			show_page("Scene")
		)
		if models_drawer_open:
			var readable := PackedStringArray()
			for m in models:
				var clean := String(m).replace("-", " ").capitalize()
				if clean not in readable:
					readable.append(clean)
			var ml := label(body, " · ".join(readable))
			ml.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
			ml.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)

	body.add_child(HSeparator.new())
	_section_caption(body, "Plants (%d)" % plants.size())
	body.add_child(scene_search)

	var flt_row := HBoxContainer.new()
	flt_row.add_theme_constant_override("separation", 3)
	body.add_child(flt_row)
	for spec in [["all", "All"], ["stressed", "Stressed"], ["woody", "Woody"]]:
		var fb := _make_button(flt_row, spec[1], func():
			scene_filter = spec[0]
			show_page("Scene")
		, "pill")
		fb.toggle_mode = true
		fb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		fb.set_pressed_no_signal(scene_filter == spec[0])

	scene_list_box = VBoxContainer.new()
	scene_list_box.add_theme_constant_override("separation", 3)
	body.add_child(scene_list_box)
	_rebuild_scene_list()

func _landscape_scene_page(f: Dictionary) -> void:
	var l_cols: int = int(host.layout.get("landscape_columns", 1))
	var l_rows: int = int(host.layout.get("landscape_rows", 1))
	var l_cell: float = float(host.layout.get("landscape_cell_m", 100.0))
	var area_ha := float(l_cols * l_rows) * l_cell * l_cell / 10000.0
	var hdr := label(body, "FOREST LANDSCAPE · %d × %d cells (%.0f m) · %.0f ha" % [l_cols, l_rows, l_cell, area_ha])
	hdr.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	hdr.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	EditorTheme.apply_tnum(hdr)

	var lt: Dictionary = f.get("landscape_totals", {})
	var mg_per_mol := 12.011e-6
	var live_mg := float(lt.get("total_live_c", 0.0)) * mg_per_mol
	var fuel_mg := (float(lt.get("total_litter_c", 0.0)) + float(lt.get("total_dead_wood_c", 0.0))) * mg_per_mol
	_key_value_row(body, "Standing stems", "%d" % int(lt.get("total_stems", 0)))
	if int(lt.get("total_seedlings", 0)) > 0:
		_key_value_row(body, "Seedling bank", "%d" % int(lt.get("total_seedlings", 0)))
	_key_value_row(body, "Live biomass", "%.1f Mg C/ha" % (live_mg / maxf(area_ha, 1e-6)))
	_key_value_row(body, "Surface fuel", "%.1f Mg C/ha" % (fuel_mg / maxf(area_ha, 1e-6)))
	_key_value_row(body, "Landscape water", "%.1f mm mean" % (float(lt.get("total_soil_water_m3", 0.0)) / maxf(area_ha * 10000.0, 1.0) * 1000.0))

	var pjson: String = str(lt.get("process_states_json", ""))
	if not pjson.is_empty():
		var pstates: Variant = JSON.parse_string(pjson)
		if typeof(pstates) == TYPE_DICTIONARY and not pstates.is_empty():
			body.add_child(HSeparator.new())
			_section_caption(body, "Disturbance & Harvest Regimes")
			_append_landscape_disturbances(body, pstates)

	body.add_child(HSeparator.new())
	_section_caption(body, "Species Composition")
	var sp_sums: Array = lt.get("species_summaries", [])
	for s: Dictionary in sp_sums:
		var sp_mg := float(s.get("live_mol_c", 0.0)) * mg_per_mol / maxf(area_ha, 1e-6)
		_key_value_row(body, str(s.taxon), "%d st · %.1f Mg/ha" % [int(s.stems), sp_mg])

	body.add_child(HSeparator.new())
	var tip := label(body, "Click any cell on the 3D landscape to inspect soil class, moisture, fuel load, and active age cohorts.")
	tip.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	tip.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)

func _build_environment_drawer(f: Dictionary) -> void:
	if f.get("air_k") != null:
		var temp_c := float(f.air_k) - 273.15
		var rh := float(f.relative_humidity) * 100.0 if f.get("relative_humidity") != null else -1.0
		var vpd := float(f.vpd_pa) / 1000.0 if f.get("vpd_pa") != null else -1.0
		var w_txt := "%.1f °C" % temp_c
		if rh >= 0.0:
			w_txt += " · RH %.0f%%" % rh
		if vpd >= 0.0:
			w_txt += " · VPD %.2f kPa" % vpd
		_key_value_row(body, "Air", w_txt)
	var wind_v: Vector2 = f.get("wind", Vector2.ZERO)
	var rain_mm_h := float(f.get("rain_rate_m_s", 0.0)) * 3600.0 * 1000.0
	_key_value_row(body, "Wind / Rain", "%.1f m/s · %.1f mm/h" % [wind_v.length(), rain_mm_h])
	_key_value_row(body, "Water budget", "Rain %.1f · Irrig %.1f · Uptake %.1f m³" % [float(f.get("rain_m3", 0.0)), float(f.get("irrigation_m3", 0.0)), float(f.get("uptake_m3", 0.0))])
	var net_c := float(f.get("assimilation", 0.0)) - float(f.get("respiration", 0.0))
	var net_sign := "+" if net_c > 1e-9 else ""
	_key_value_row(body, "Net carbon", "%s%.1f mol C (Harvest %.1f)" % [net_sign, net_c, float(f.get("harvest", 0.0))])
	_key_value_row(body, "Seeds / Recruits", "%d in soil · %d recruited" % [int(f.get("seed_count", 0)), int(f.get("recruited", 0))])

	var probe_btns := HBoxContainer.new()
	probe_btns.add_theme_constant_override("separation", 4)
	body.add_child(probe_btns)
	var clim_b := _make_button(probe_btns, "Climate & Wind Rose", func():
		if host.bridge.request_climate_summary():
			host.reading_analysis = true
			if climate_readout != null:
				climate_readout.text = "Computing climate & wind rose…"
				climate_readout.show()
	, "chip")
	clim_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var bal_b := _make_button(probe_btns, "Mass Balance", func():
		if host.frame.state_at <= host.layout.start:
			notice("Advance at least one step for interval mass balance.", "warn")
			return
		if host.bridge.request_interval_balance(host.layout.start, host.frame.state_at, host.frame.managed):
			host.reading_analysis = true
			if balance_readout != null:
				balance_readout.text = "Computing interval mass balance…"
				balance_readout.show()
	, "chip")
	bal_b.size_flags_horizontal = Control.SIZE_EXPAND_FILL

	climate_readout = label(body, "")
	climate_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	climate_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(climate_readout)
	climate_readout.visible = not climate_result.is_empty()
	if not climate_result.is_empty():
		_render_climate_summary()

	balance_readout = label(body, "")
	balance_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	balance_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(balance_readout)
	balance_readout.visible = not balance_result.is_empty()
	if not balance_result.is_empty():
		_render_interval_balance()

func _render_climate_summary() -> void:
	var rose: Dictionary = climate_result.get("wind_rose", {})
	var bins: Array = climate_result.get("weather_timeline", [])
	var lines := PackedStringArray()
	if rose.has("sectors"):
		var top_dir := "Calm"
		var top_s := int(rose.get("calm_seconds", 0))
		var total_s := top_s
		for sec: Dictionary in rose.sectors:
			var s_sum := 0
			for band in sec.get("seconds_by_speed", []):
				s_sum += int(band)
			total_s += s_sum
			if s_sum > top_s:
				top_s = s_sum
				top_dir = str(sec.get("from", ""))
		var pct := 100.0 * float(top_s) / maxf(1.0, float(total_s))
		lines.append("Prevailing wind · From %s (%.0f%%)" % [top_dir, pct])
	if not bins.is_empty():
		var total_rain_mm := 0.0
		var t_sum := 0.0
		var t_cnt := 0
		for b: Dictionary in bins:
			total_rain_mm += float(b.get("rain_m", 0.0)) * 1000.0
			var db: Dictionary = b.get("dry_bulb_k", {})
			if db.get("mean") != null:
				t_sum += float(db.mean) - 273.15
				t_cnt += 1
		var mean_t := "%.1f °C" % (t_sum / float(t_cnt)) if t_cnt > 0 else "—"
		lines.append("Horizon climate · Mean %s · Rain %.1f mm" % [mean_t, total_rain_mm])
	climate_readout.text = "\n".join(lines)
	climate_readout.show()

func _render_interval_balance() -> void:
	var b: Dictionary = balance_result.get("balances", {})
	var wb: Dictionary = b.get("water_m3", {})
	var cb: Dictionary = b.get("carbon_mol_c", {})
	if wb.is_empty() and cb.is_empty():
		return
	var w_res := float(wb.get("residual", 0.0))
	var c_res := float(cb.get("residual", 0.0))
	var w_soil := float(wb.get("stocks", {}).get("soil", {}).get("difference", 0.0))
	var c_live := float(cb.get("stocks", {}).get("living_plants", {}).get("difference", 0.0))
	var w_sign := "+" if w_soil > 1e-9 else ""
	var c_sign := "+" if c_live > 1e-9 else ""
	balance_readout.text = "Interval balance · Δ Soil water %s%.2f m³ (res %s)\nΔ Live carbon %s%.2f mol C (res %s)" % [
		w_sign, w_soil, String.num_scientific(w_res),
		c_sign, c_live, String.num_scientific(c_res),
	]
	balance_readout.show()

func _rebuild_scene_list() -> void:
	if scene_list_box == null or not is_instance_valid(scene_list_box) or host.frame.is_empty():
		return
	var terms := Array(scene_search.text.strip_edges().to_lower().split(" ", false))
	var plants: Array = host.frame.get("plants", [])
	var matching: Array = []
	var next_ids: Array[int] = []
	for p: Dictionary in plants:
		var title: String = Labels.individual_title(p, host.layout)
		var health := _plant_health_status(p)
		if scene_filter == "stressed" and health[0] not in ["Stressed", "Critical", "Dieback"]:
			continue
		if scene_filter == "woody" and str(p.get("form", "")) not in ["Tree", "Palm", "Shrub"]:
			continue
		if not terms.is_empty():
			var hay := ("%s %s %s #%d" % [title, str(p.get("form", "")), health[0], int(p.id)]).to_lower()
			if not terms.all(func(t: String): return hay.contains(t)):
				continue
		var pid: int = int(p.id)
		next_ids.append(pid)
		matching.append({"plant": p, "id": pid, "text": "%s  (%.1f m · %s)" % [title, float(p.height_m), health[0]], "selected": pid == host.selected_id})

	# Fast path: same visible plant IDs -> update labels/styles in-place with zero flicker.
	if next_ids == _scene_row_ids and not next_ids.is_empty() and _scene_row_buttons.size() == next_ids.size():
		for item: Dictionary in matching:
			var btn: Button = _scene_row_buttons.get(item.id)
			if btn != null and is_instance_valid(btn):
				if btn.text != item.text:
					btn.text = item.text
				var was_sel: bool = bool(btn.get_meta("is_selected", false))
				if was_sel != item.selected:
					btn.set_meta("is_selected", item.selected)
					EditorTheme.style_button(btn, "primary" if item.selected else "secondary")
		return

	_scene_row_ids = next_ids
	_scene_row_buttons.clear()
	for c in scene_list_box.get_children():
		scene_list_box.remove_child(c)
		c.queue_free()
	for item: Dictionary in matching:
		var p: Dictionary = item.plant
		var b := _make_button(scene_list_box, item.text, func():
			inspect_target({"kind": "plant", "id": p.id, "east": p.east_m, "north": p.north_m})
			frame_selection_or_site()
		, "primary" if item.selected else "secondary")
		b.set_meta("is_selected", item.selected)
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		b.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		EditorTheme.apply_tnum(b)
		_scene_row_buttons[item.id] = b
	if matching.is_empty():
		var none := label(scene_list_box, "No matching plants.")
		none.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		none.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)

# --- Live Frame Sync ---
func refresh_target() -> void:
	var frame: Dictionary = host.frame
	if observed_hash == frame.hash and (inspection_readout == null or target_at == frame.at):
		return
	target_at = frame.at
	observed_hash = frame.hash
	var plant := selected_plant()
	if target.get("kind") == "plant":
		if plant.get("stems", 0) != target_stems:
			target_stems = plant.get("stems", 0)
			target_action = ""
			rebuild_inspector()
			return
		if inspector.visible and target_height != null and is_instance_valid(target_height):
			target_height.text = "%.2f m" % float(plant.height_m)
	if target.get("kind") == "ground" and bool(host.layout.get("has_cohort_landscape", false)):
		if inspector.visible:
			rebuild_inspector()
		return
	if inspector.visible and inspection_readout != null:
		update_inspection(frame, plant)

func _sync_mcp_bridge(enabled: bool) -> void:
	var info := mcp_controller.sync_enabled(enabled)
	var err := str(info.get("error", ""))
	if not err.is_empty():
		notice("Agent Bridge error: " + err, "error")

func _process(delta: float) -> void:
	mcp_controller.poll(host, self, plot)
	if toast_timer > 0.0:
		toast_timer -= delta
		if toast_timer <= 0.0:
			dismiss_toast()
	time_bar.refresh()
	studio_bar.update_frame(host.frame, host.layout)
	if not host.frame.is_empty():
		var f_hash := str(host.frame.get("hash", ""))
		if f_hash != _last_analytics_hash:
			_last_analytics_hash = f_hash
			analytics_drawer.record_frame(host.frame, host.layout)
	var is_busy_now: bool = (host.busy and not host.playback_tick) or host.reading_sightline or host.reading_analysis
	if is_busy_now:
		_busy_elapsed += delta
	else:
		_busy_elapsed = 0.0
	var busy_text := "Seeking…" if host.seeking else ("Analyzing…" if (host.reading_sightline or host.reading_analysis) else "Computing…")
	studio_bar.set_busy(is_busy_now and _busy_elapsed >= 0.25, busy_text)
	if not host.frame.is_empty() and plot.last_overlay_legend != _last_legend:
		_last_legend = plot.last_overlay_legend.duplicate()
		if not _last_legend.is_empty():
			overlay_legend.update_legend(_last_legend)
		elif overlay_legend.visible:
			overlay_legend.hide()
	var can_mark: bool = files_ok and pending.is_empty() and host.can_navigate()
	timeline.update_frame(host.frame, can_mark)
	if timeline.dialog.visible:
		timeline.dialog.get_ok_button().disabled = not can_mark
	if inspector.visible and not host.frame.is_empty():
		refresh_target()
	if visible and panel.visible and page == "Scene" and not host.frame.is_empty() and scene_observed_hash != host.frame.hash:
		scene_observed_hash = host.frame.hash
		if bool(host.layout.get("has_cohort_landscape", false)):
			show_page("Scene")
		else:
			_rebuild_scene_list()
	if not visible or not panel.visible or page != "History" or timeline_readout == null or host.frame.is_empty():
		return
	var f: Dictionary = host.frame
	var bname: String = str(f.get("branch_name", library.branch_name(f.manifest) if f.managed else "Baseline"))
	if bool(host.layout.get("has_cohort_landscape", false)):
		var lt: Dictionary = f.get("landscape_totals", {})
		timeline_readout.text = "%s · %d stems · %d seedlings" % [bname, int(lt.get("total_stems", 0)), int(lt.get("total_seedlings", 0))]
	else:
		timeline_readout.text = "%s · %d seeds in soil · %d plants" % [bname, f.seed_count, f.plants.size()]
