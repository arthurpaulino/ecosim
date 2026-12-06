extends "res://studio_modal.gd"
## Professional 4-tab New Ecosystem Project creator shared between the Start Screen and Studio.
## Supports Site (individual plants) and Landscape (forest cohorts), WGS 84 / GeoJSON / KML / KMZ /
## Shapefile / ENU coordinate polygon boundaries, topography (GeoTIFF / Esri ASCII / DXF / GeoJSON
## contours / CSV) & runoff, USDA soil texture & layered depth, editable 12-month weather +
## EPW / CSV / JSON import + climate shifts, and disturbance regimes.

signal project_created(spec: Dictionary)

const Builder = preload("res://project_builder.gd")

const MONTH_NAMES := ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

class PolygonPreview extends Control:
	var local_en := PackedVector2Array()
	var active_rows: Array = []
	var grid_cols := 0
	var grid_rows := 0
	var cell_m := 4.0

	func set_projection(proj: Dictionary) -> void:
		local_en = proj.get("local_en", PackedVector2Array())
		active_rows = proj.get("active_rows_north_to_south", [])
		grid_cols = int(proj.get("columns", 0))
		grid_rows = int(proj.get("rows", 0))
		cell_m = float(proj.get("width_m", 4.0))
		queue_redraw()

	func _draw() -> void:
		var rect := Rect2(Vector2.ZERO, size)
		draw_rect(rect, Color("#121d18"), true)
		draw_rect(rect, Color("#2f4a3c"), false, 1.0)
		if grid_cols <= 0 or grid_rows <= 0 or active_rows.is_empty():
			return
		var pad := 8.0
		var avail := Vector2(maxf(size.x - pad * 2.0, 4.0), maxf(size.y - pad * 2.0, 4.0))
		var scale_f := minf(avail.x / float(grid_cols), avail.y / float(grid_rows))
		var ox := pad + (avail.x - float(grid_cols) * scale_f) * 0.5
		var oy := pad + (avail.y - float(grid_rows) * scale_f) * 0.5
		for r_ns in active_rows.size():
			var row_vals: Variant = active_rows[r_ns]
			for c in mini(grid_cols, row_vals.size()):
				var active := int(row_vals[c]) != 0
				var cell_rect := Rect2(ox + float(c) * scale_f, oy + float(r_ns) * scale_f, maxf(scale_f - 0.5, 1.0), maxf(scale_f - 0.5, 1.0))
				draw_rect(cell_rect, Color("#4ea86d") if active else Color("#1e2b25"), true)
		if local_en.size() >= 3:
			var total_w := float(grid_cols) * cell_m
			var total_h := float(grid_rows) * cell_m
			var pts := PackedVector2Array()
			for p in local_en:
				var px := ox + (p.x / maxf(total_w, 1e-3)) * float(grid_cols) * scale_f
				var py := oy + (1.0 - p.y / maxf(total_h, 1e-3)) * float(grid_rows) * scale_f
				pts.append(Vector2(px, py))
			pts.append(pts[0])
			draw_polyline(pts, Color("#d8f6be"), 1.6, true)

# Tab 1: Site & Boundary
var name_input := LineEdit.new()
var scale_picker := OptionButton.new()
var start_year_spin := SpinBox.new()
var boundary_picker := OptionButton.new()
var rect_box := VBoxContainer.new()
var cols_spin := SpinBox.new()
var rows_spin := SpinBox.new()
var cell_spin := SpinBox.new()
var poly_box := VBoxContainer.new()
var poly_crs_picker := OptionButton.new()
var poly_cell_spin := SpinBox.new()
var poly_text := TextEdit.new()
var poly_preview := PolygonPreview.new()
var poly_status := Label.new()
var projected_polygon := {}
var imported_boundary_path := ""

# Tab 2: Terrain & Soil
var topo_picker := OptionButton.new()
var relief_spin := SpinBox.new()
var aspect_spin := SpinBox.new()
var runoff_check := CheckBox.new()
var dem_status := Label.new()
var imported_dem_verts: Array = []
var imported_dem_path := ""
var imported_dem_sig := ""
var texture_picker := OptionButton.new()
var soil_depth_spin := SpinBox.new()
var soil_layer_badge := Label.new()
var wetness_slider := HSlider.new()
var wetness_readout := Label.new()
var fertility_picker := OptionButton.new()

# Tab 3: Weather & Climate
var biome_picker := OptionButton.new()
var timeline_picker := OptionButton.new()
var temp_delta_spin := SpinBox.new()
var rain_scale_spin := SpinBox.new()
var weather_import_status := Label.new()
var imported_forcing: Array = []
var imported_weather_summary := ""
var imported_weather_site := {}
var imported_months_diffuse: Array = []
var month_controls: Array = [] # 12 dicts of {temp, rh, rain, ppfd}

# Tab 4: Vegetation & Disturbances
var cover_picker := OptionButton.new()
var landscape_cover_picker := OptionButton.new()
var landscape_options_box := VBoxContainer.new()
var fire_check := CheckBox.new()
var wind_check := CheckBox.new()
var harvest_check := CheckBox.new()
var regen_check := CheckBox.new()
var save_path_input := LineEdit.new()

# Footer & Dialogs
var summary_label := Label.new()
var error_label := Label.new()
var browse_dialog := FileDialog.new()
var poly_file_dialog := FileDialog.new()
var weather_file_dialog := FileDialog.new()
var dem_file_dialog := FileDialog.new()
var _geo_bridge: GardenBridge = null

func _exit_tree() -> void:
	_geo_bridge = null

func _ensure_geo_bridge() -> GardenBridge:
	if _geo_bridge == null:
		_geo_bridge = GardenBridge.new()
	return _geo_bridge

func _ready() -> void:
	setup_modal(
		"New Ecosystem Project",
		Vector2(620, 560),
		[
			["site", "1. Site & Boundary"],
			["terrain", "2. Terrain & Soil"],
			["weather", "3. Weather & Climate"],
			["vegetation", "4. Vegetation & Save"],
		],
		44.0,
	)

	_build_tab_site(pages_host)
	_build_tab_terrain(pages_host)
	_build_tab_weather(pages_host)
	_build_tab_vegetation(pages_host)

	summary_label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	summary_label.custom_minimum_size.x = 10
	summary_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	summary_label.add_theme_color_override("font_color", EditorTheme.ACCENT)
	summary_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	EditorTheme.apply_tnum(summary_label)
	footer_note_box.add_child(summary_label)

	error_label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	error_label.custom_minimum_size.x = 10
	error_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	error_label.add_theme_color_override("font_color", EditorTheme.DANGER)
	error_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	error_label.hide()
	footer_note_box.add_child(error_label)

	var sp := Control.new()
	sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	footer_row.add_child(sp)
	var cancel_btn := Button.new()
	cancel_btn.focus_mode = Control.FOCUS_NONE
	cancel_btn.text = "Cancel"
	EditorTheme.style_button(cancel_btn, "secondary")
	cancel_btn.pressed.connect(close_wizard)
	footer_row.add_child(cancel_btn)
	var create_btn := Button.new()
	create_btn.focus_mode = Control.FOCUS_NONE
	create_btn.text = "Create Project"
	EditorTheme.style_button(create_btn, "primary")
	create_btn.pressed.connect(_submit)
	footer_row.add_child(create_btn)

	_setup_file_dialogs()
	_load_biome_months(0)
	_sync_scale_mode()
	select_tab("site")
	_refresh_summary()

func _style_option(opt: OptionButton) -> void:
	opt.focus_mode = Control.FOCUS_NONE
	opt.fit_to_longest_item = false
	opt.clip_text = true
	opt.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS

func _build_tab_site(parent: Control) -> void:
	var page := VBoxContainer.new()
	page.add_theme_constant_override("separation", 8)
	parent.add_child(page)
	tab_pages["site"] = page

	name_input.text = "Mata Atlântica Restoration"
	name_input.placeholder_text = "Project title"
	_add_row(page, "Project Name", name_input)

	_style_option(scale_picker)
	scale_picker.add_item("Site · Individual Plants (Garden, Urban, Agroforestry, Restoration)", 0)
	scale_picker.add_item("Landscape · Forest Cohorts (100 – 100,000 ha Reserve, Annual)", 1)
	scale_picker.item_selected.connect(func(_i): _sync_scale_mode())
	_add_row(page, "Simulation Scale", scale_picker)

	start_year_spin.min_value = 1990
	start_year_spin.max_value = 2100
	start_year_spin.value = 2024
	start_year_spin.prefix = "Jan 1, "
	start_year_spin.value_changed.connect(func(_v): _refresh_summary())
	_add_row(page, "Start Date", start_year_spin)

	_style_option(boundary_picker)
	boundary_picker.add_item("Rectangular Grid", 0)
	boundary_picker.add_item("Coordinate Polygon (GeoJSON / KML / KMZ / Shapefile)", 1)
	boundary_picker.item_selected.connect(func(_i): _sync_boundary_mode())
	_add_row(page, "Site Boundary", boundary_picker)

	# Rectangular grid controls
	rect_box.add_theme_constant_override("separation", 6)
	page.add_child(rect_box)
	var grid_row := HBoxContainer.new()
	grid_row.add_theme_constant_override("separation", 6)
	cols_spin.min_value = 4
	cols_spin.max_value = 80
	cols_spin.value = 10
	cols_spin.suffix = " cols"
	cols_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	cols_spin.value_changed.connect(func(_v):
		_sync_imported_dem()
		_refresh_summary()
	)
	rows_spin.min_value = 4
	rows_spin.max_value = 80
	rows_spin.value = 10
	rows_spin.suffix = " rows"
	rows_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	rows_spin.value_changed.connect(func(_v):
		_sync_imported_dem()
		_refresh_summary()
	)
	cell_spin.min_value = 1.0
	cell_spin.max_value = 40.0
	cell_spin.step = 0.5
	cell_spin.value = 4.0
	cell_spin.suffix = " m/cell"
	cell_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	cell_spin.value_changed.connect(func(_v):
		_sync_imported_dem()
		_refresh_summary()
	)
	grid_row.add_child(cols_spin)
	grid_row.add_child(rows_spin)
	grid_row.add_child(cell_spin)
	_add_row(rect_box, "Grid Dimensions", grid_row)

	# Polygon boundary controls
	poly_box.add_theme_constant_override("separation", 6)
	poly_box.hide()
	page.add_child(poly_box)

	var crs_row := HBoxContainer.new()
	crs_row.add_theme_constant_override("separation", 6)
	_style_option(poly_crs_picker)
	poly_crs_picker.add_item("WGS 84 (lat, lon) / GeoJSON", 0)
	poly_crs_picker.add_item("Local ENU (east m, north m)", 1)
	poly_crs_picker.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	poly_cell_spin.min_value = 1.0
	poly_cell_spin.max_value = 50.0
	poly_cell_spin.step = 0.5
	poly_cell_spin.value = 10.0
	poly_cell_spin.suffix = " m/cell"
	poly_cell_spin.custom_minimum_size.x = 122
	poly_cell_spin.value_changed.connect(func(_v): _project_polygon_preview())
	crs_row.add_child(poly_crs_picker)
	crs_row.add_child(poly_cell_spin)
	_add_row(poly_box, "Coordinates", crs_row)

	var poly_btns := HBoxContainer.new()
	poly_btns.add_theme_constant_override("separation", 6)
	poly_box.add_child(poly_btns)
	for spec in [
		["Import KML / SHP / GeoJSON…", func(): poly_file_dialog.popup_centered_ratio(0.55), "secondary"],
		["Load Parcel Sample", _load_sample_polygon, "secondary"],
		["Project & Preview", _project_polygon_preview, "primary"],
	]:
		var btn := Button.new()
		btn.focus_mode = Control.FOCUS_NONE
		btn.text = spec[0]
		EditorTheme.style_button(btn, spec[2])
		btn.pressed.connect(spec[1])
		poly_btns.add_child(btn)

	var split := HBoxContainer.new()
	split.add_theme_constant_override("separation", 8)
	poly_box.add_child(split)
	poly_text.custom_minimum_size = Vector2(360, 118)
	poly_text.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	poly_text.placeholder_text = "Paste GeoJSON Polygon or one vertex per line:\n-25.7492, -53.0614\n-25.7490, -53.0598\n..."
	poly_text.text = Builder.SAMPLE_WGS84_POLYGON
	poly_text.text_changed.connect(func(): imported_boundary_path = "")
	split.add_child(poly_text)
	poly_preview.custom_minimum_size = Vector2(180, 118)
	split.add_child(poly_preview)

	poly_status.custom_minimum_size.x = 540
	poly_status.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	poly_status.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	poly_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	EditorTheme.apply_tnum(poly_status)
	poly_box.add_child(poly_status)

func _build_tab_terrain(parent: Control) -> void:
	var page := VBoxContainer.new()
	page.add_theme_constant_override("separation", 8)
	parent.add_child(page)
	tab_pages["terrain"] = page

	_style_option(topo_picker)
	for i in Builder.TOPOGRAPHY_PRESETS.size():
		topo_picker.add_item(Builder.TOPOGRAPHY_PRESETS[i].label, i)
	topo_picker.item_selected.connect(func(_i):
		if not imported_dem_path.is_empty():
			imported_dem_path = ""
			imported_dem_verts = []
			imported_dem_sig = ""
			dem_status.hide()
		_sync_topography_controls()
	)
	_add_row(page, "Topography", topo_picker)

	var rel_row := HBoxContainer.new()
	rel_row.add_theme_constant_override("separation", 6)
	relief_spin.min_value = 0.0
	relief_spin.max_value = 60.0
	relief_spin.step = 0.5
	relief_spin.value = 4.0
	relief_spin.suffix = " m relief"
	relief_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	relief_spin.value_changed.connect(func(_v): _refresh_summary())
	aspect_spin.min_value = 0.0
	aspect_spin.max_value = 360.0
	aspect_spin.step = 15.0
	aspect_spin.value = 90.0
	aspect_spin.suffix = "° aspect"
	aspect_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var dem_btn := Button.new()
	dem_btn.focus_mode = Control.FOCUS_NONE
	dem_btn.text = "Import DEM / Contours…"
	EditorTheme.style_button(dem_btn, "secondary")
	dem_btn.pressed.connect(func(): dem_file_dialog.popup_centered_ratio(0.55))
	rel_row.add_child(relief_spin)
	rel_row.add_child(aspect_spin)
	rel_row.add_child(dem_btn)
	_add_row(page, "Relief & DEM", rel_row)

	dem_status.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	dem_status.add_theme_color_override("font_color", EditorTheme.INFO)
	dem_status.hide()
	page.add_child(dem_status)

	runoff_check.focus_mode = Control.FOCUS_NONE
	runoff_check.text = "Enable downhill overland runoff & subsurface lateral drainage"
	runoff_check.button_pressed = true
	runoff_check.toggled.connect(func(_v): _refresh_summary())
	page.add_child(runoff_check)

	page.add_child(HSeparator.new())

	_style_option(texture_picker)
	for i in Builder.SOIL_TEXTURES.size():
		texture_picker.add_item(Builder.SOIL_TEXTURES[i].label, i)
	texture_picker.select(2) # Loam
	texture_picker.item_selected.connect(func(_i): _refresh_summary())
	_add_row(page, "Soil Texture", texture_picker)

	var depth_row := HBoxContainer.new()
	depth_row.add_theme_constant_override("separation", 8)
	soil_depth_spin.min_value = 0.30
	soil_depth_spin.max_value = 4.0
	soil_depth_spin.step = 0.1
	soil_depth_spin.value = 1.2
	soil_depth_spin.suffix = " m"
	soil_depth_spin.custom_minimum_size.x = 120
	soil_depth_spin.value_changed.connect(func(_v):
		_sync_soil_depth_label()
		_refresh_summary()
	)
	soil_layer_badge.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	soil_layer_badge.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	soil_layer_badge.add_theme_color_override("font_color", EditorTheme.ACCENT)
	depth_row.add_child(soil_depth_spin)
	depth_row.add_child(soil_layer_badge)
	_add_row(page, "Soil / Root Depth", depth_row)
	_sync_soil_depth_label()

	var wet_row := HBoxContainer.new()
	wet_row.add_theme_constant_override("separation", 8)
	wetness_slider.min_value = 10
	wetness_slider.max_value = 95
	wetness_slider.step = 1
	wetness_slider.value = 78
	wetness_slider.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	wetness_slider.value_changed.connect(func(v: float):
		wetness_readout.text = "%d%% of field capacity" % int(round(v))
		_refresh_summary()
	)
	wetness_readout.text = "78% of field capacity"
	wetness_readout.custom_minimum_size.x = 148
	wetness_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	wetness_readout.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	EditorTheme.apply_tnum(wetness_readout)
	wet_row.add_child(wetness_slider)
	wet_row.add_child(wetness_readout)
	_add_row(page, "Initial Wetness", wet_row)

	_style_option(fertility_picker)
	for i in Builder.FERTILITY_LEVELS.size():
		fertility_picker.add_item(Builder.FERTILITY_LEVELS[i].label, i)
	fertility_picker.select(2) # Medium
	fertility_picker.item_selected.connect(func(_i): _refresh_summary())
	_add_row(page, "Soil Fertility / N", fertility_picker)
	_sync_topography_controls()

func _build_tab_weather(parent: Control) -> void:
	var page := VBoxContainer.new()
	page.add_theme_constant_override("separation", 7)
	parent.add_child(page)
	tab_pages["weather"] = page

	var biome_row := HBoxContainer.new()
	biome_row.add_theme_constant_override("separation", 6)
	_style_option(biome_picker)
	for i in Builder.BIOME_PRESETS.size():
		biome_picker.add_item(Builder.BIOME_PRESETS[i].label, i)
	biome_picker.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	biome_picker.item_selected.connect(_on_biome_selected)
	var imp_w := Button.new()
	imp_w.focus_mode = Control.FOCUS_NONE
	imp_w.text = "Import EPW / CSV / JSON…"
	EditorTheme.style_button(imp_w, "secondary")
	imp_w.pressed.connect(func(): weather_file_dialog.popup_centered_ratio(0.55))
	biome_row.add_child(biome_picker)
	biome_row.add_child(imp_w)
	_add_row(page, "Climate Baseline", biome_row)

	weather_import_status.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	weather_import_status.add_theme_color_override("font_color", EditorTheme.INFO)
	weather_import_status.hide()
	page.add_child(weather_import_status)

	_style_option(timeline_picker)
	timeline_picker.add_item("Open-ended (repeat annual climate cycle indefinitely)", 0)
	timeline_picker.add_item("Finite observed / baseline record", 1)
	timeline_picker.item_selected.connect(func(_i): _refresh_summary())
	_add_row(page, "Timeline Mode", timeline_picker)

	var shift_row := HBoxContainer.new()
	shift_row.add_theme_constant_override("separation", 6)
	temp_delta_spin.min_value = -6.0
	temp_delta_spin.max_value = 8.0
	temp_delta_spin.step = 0.5
	temp_delta_spin.value = 0.0
	temp_delta_spin.prefix = "ΔT "
	temp_delta_spin.suffix = " °C"
	temp_delta_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	temp_delta_spin.value_changed.connect(func(_v): _refresh_summary())
	rain_scale_spin.min_value = 30.0
	rain_scale_spin.max_value = 200.0
	rain_scale_spin.step = 5.0
	rain_scale_spin.value = 100.0
	rain_scale_spin.prefix = "Rain "
	rain_scale_spin.suffix = "%"
	rain_scale_spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	rain_scale_spin.value_changed.connect(func(_v): _refresh_summary())
	shift_row.add_child(temp_delta_spin)
	shift_row.add_child(rain_scale_spin)
	_add_row(page, "Climate Shift", shift_row)

	# Quick Climate Stress-Test presets (drought / heatwave / wet year)
	var stress_row := HBoxContainer.new()
	stress_row.add_theme_constant_override("separation", 4)
	for spec in [
		["Normal", 0.0, 100.0, "Baseline climatology"],
		["Dry Year", 1.5, 70.0, "Stress-test: +1.5 °C warming & -30% rainfall"],
		["Severe Drought", 2.5, 55.0, "Extreme El Niño drought: +2.5 °C & -45% rainfall"],
		["Wet Year", 0.0, 135.0, "High-runoff wet year: +35% rainfall"],
	]:
		var sb := Button.new()
		sb.focus_mode = Control.FOCUS_NONE
		sb.text = spec[0]
		sb.tooltip_text = spec[3]
		sb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		EditorTheme.style_button(sb, "chip")
		var dt_val: float = float(spec[1])
		var rp_val: float = float(spec[2])
		sb.pressed.connect(func():
			temp_delta_spin.value = dt_val
			rain_scale_spin.value = rp_val
			_refresh_summary()
		)
		stress_row.add_child(sb)
	_add_row(page, "Stress Test", stress_row)

	# Compact editable 12-month climate table
	var hdr := GridContainer.new()
	hdr.columns = 5
	hdr.add_theme_constant_override("h_separation", 6)
	page.add_child(hdr)
	for h_spec in [["Month", 44], ["Temp (°C)", 110], ["RH (%)", 100], ["Rain (mm)", 115], ["Direct PPFD", 125]]:
		var hl := Label.new()
		hl.text = h_spec[0]
		hl.custom_minimum_size.x = h_spec[1]
		hl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		hl.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
		hdr.add_child(hl)

	var mgrid := GridContainer.new()
	mgrid.columns = 5
	mgrid.add_theme_constant_override("h_separation", 6)
	mgrid.add_theme_constant_override("v_separation", 3)
	page.add_child(mgrid)
	month_controls.clear()
	for m_idx in 12:
		var ml := Label.new()
		ml.text = MONTH_NAMES[m_idx]
		ml.custom_minimum_size.x = 44
		ml.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
		ml.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		mgrid.add_child(ml)

		var t_sp := SpinBox.new()
		t_sp.min_value = -25.0
		t_sp.max_value = 48.0
		t_sp.step = 0.5
		t_sp.custom_minimum_size.x = 110
		t_sp.value_changed.connect(func(_v): _refresh_summary())
		mgrid.add_child(t_sp)

		var rh_sp := SpinBox.new()
		rh_sp.min_value = 10.0
		rh_sp.max_value = 98.0
		rh_sp.step = 1.0
		rh_sp.custom_minimum_size.x = 100
		mgrid.add_child(rh_sp)

		var r_sp := SpinBox.new()
		r_sp.min_value = 0.0
		r_sp.max_value = 1200.0
		r_sp.step = 5.0
		r_sp.custom_minimum_size.x = 115
		r_sp.value_changed.connect(func(_v): _refresh_summary())
		mgrid.add_child(r_sp)

		var p_sp := SpinBox.new()
		p_sp.min_value = 50.0
		p_sp.max_value = 1400.0
		p_sp.step = 10.0
		p_sp.custom_minimum_size.x = 125
		mgrid.add_child(p_sp)

		month_controls.append({"temp": t_sp, "rh": rh_sp, "rain": r_sp, "ppfd": p_sp})

func _build_tab_vegetation(parent: Control) -> void:
	var page := VBoxContainer.new()
	page.add_theme_constant_override("separation", 8)
	parent.add_child(page)
	tab_pages["vegetation"] = page

	_style_option(cover_picker)
	for i in Builder.COVER_PRESETS.size():
		cover_picker.add_item(Builder.COVER_PRESETS[i].label, i)
	cover_picker.select(2)
	cover_picker.item_selected.connect(func(_i): _refresh_summary())
	_add_row(page, "Initial Cover", cover_picker)

	_style_option(landscape_cover_picker)
	for i in Builder.LANDSCAPE_COVER_PRESETS.size():
		landscape_cover_picker.add_item(Builder.LANDSCAPE_COVER_PRESETS[i].label, i)
	landscape_cover_picker.item_selected.connect(func(_i): _refresh_summary())
	_add_row(page, "Forest Type", landscape_cover_picker)

	landscape_options_box.add_theme_constant_override("separation", 4)
	page.add_child(landscape_options_box)
	var cap := Label.new()
	cap.text = "LANDSCAPE DISTURBANCE & MANAGEMENT PROCESSES"
	cap.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	cap.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	landscape_options_box.add_child(cap)
	for spec in [
		[fire_check, "Wildfire regime (stochastic ignition & fuel-weighted spread)"],
		[wind_check, "Windthrow storms (severity-graded blowdown mortality)"],
		[harvest_check, "Sustainable selective timber harvest (green-up & replanting)"],
		[regen_check, "Forest-floor seedling regeneration bank"],
	]:
		var cb: CheckBox = spec[0]
		cb.focus_mode = Control.FOCUS_NONE
		cb.text = spec[1]
		cb.button_pressed = true
		cb.toggled.connect(func(_v): _refresh_summary())
		landscape_options_box.add_child(cb)

	page.add_child(HSeparator.new())

	var save_row := HBoxContainer.new()
	save_row.add_theme_constant_override("separation", 6)
	save_path_input.placeholder_text = "Optional — leave blank to open unsaved in Studio"
	save_path_input.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var browse_btn := Button.new()
	browse_btn.focus_mode = Control.FOCUS_NONE
	browse_btn.text = "Browse…"
	EditorTheme.style_button(browse_btn, "secondary")
	browse_btn.pressed.connect(func():
		browse_dialog.current_file = _suggested_filename()
		browse_dialog.popup_centered_ratio(0.55)
	)
	save_row.add_child(save_path_input)
	save_row.add_child(browse_btn)
	_add_row(page, "Save JSON File", save_row)

func _setup_file_dialogs() -> void:
	browse_dialog.title = "Save New EcoSim Project"
	browse_dialog.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	browse_dialog.access = FileDialog.ACCESS_FILESYSTEM
	browse_dialog.filters = PackedStringArray(["*.json ; EcoSim Project Scenario JSON"])
	browse_dialog.file_selected.connect(func(path: String):
		save_path_input.text = path if path.to_lower().ends_with(".json") else path + ".json"
	)
	add_child(browse_dialog)

	poly_file_dialog.title = "Import Boundary Polygon (GeoJSON / KML / KMZ / Shapefile / CSV)"
	poly_file_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	poly_file_dialog.access = FileDialog.ACCESS_FILESYSTEM
	poly_file_dialog.filters = PackedStringArray([
		"*.geojson,*.json,*.kml,*.kmz,*.shp,*.zip,*.csv,*.txt ; GIS Boundaries (GeoJSON, KML, KMZ, Shapefile, CSV)",
	])
	poly_file_dialog.file_selected.connect(_on_boundary_file_selected)
	add_child(poly_file_dialog)

	weather_file_dialog.title = "Import Weather Data (EnergyPlus EPW / CSV / JSON)"
	weather_file_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	weather_file_dialog.access = FileDialog.ACCESS_FILESYSTEM
	weather_file_dialog.filters = PackedStringArray([
		"*.epw,*.csv,*.json ; Weather Data (EPW, Monthly CSV, Forcing JSON)",
	])
	weather_file_dialog.file_selected.connect(_on_weather_file_selected)
	add_child(weather_file_dialog)

	dem_file_dialog.title = "Import Terrain DEM or Contours (GeoTIFF / ASC / DXF / GeoJSON / SHP / CSV)"
	dem_file_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	dem_file_dialog.access = FileDialog.ACCESS_FILESYSTEM
	dem_file_dialog.filters = PackedStringArray([
		"*.tif,*.tiff,*.asc,*.dxf,*.geojson,*.json,*.shp,*.zip,*.csv,*.txt ; Elevation DEM & Contours",
	])
	dem_file_dialog.file_selected.connect(_on_dem_file_selected)
	add_child(dem_file_dialog)

func _sync_scale_mode() -> void:
	var is_ls := scale_picker.selected == 1
	boundary_picker.set_item_disabled(1, is_ls)
	if is_ls:
		boundary_picker.select(0)
		cols_spin.min_value = 6
		cols_spin.max_value = 120
		rows_spin.min_value = 6
		rows_spin.max_value = 120
		cell_spin.min_value = 25.0
		cell_spin.max_value = 1000.0
		cell_spin.step = 25.0
		if cols_spin.value < 20 or cell_spin.value < 25.0:
			cols_spin.value = 50
			rows_spin.value = 50
			cell_spin.value = 200.0
		if name_input.text.strip_edges() in ["", "Mata Atlântica Restoration"]:
			name_input.text = "Atlantic Forest Reserve"
	else:
		cols_spin.min_value = 4
		cols_spin.max_value = 80
		rows_spin.min_value = 4
		rows_spin.max_value = 80
		cell_spin.min_value = 1.0
		cell_spin.max_value = 40.0
		cell_spin.step = 0.5
		if cell_spin.value > 40.0:
			cols_spin.value = 12
			rows_spin.value = 12
			cell_spin.value = 4.0
		if name_input.text.strip_edges() == "Atlantic Forest Reserve":
			name_input.text = "Mata Atlântica Restoration"
	if is_ls:
		relief_spin.max_value = 1800.0
		relief_spin.step = 5.0
		if relief_spin.value < 20.0:
			relief_spin.value = 120.0
		soil_depth_spin.min_value = 0.50
		soil_depth_spin.max_value = 3.0
		soil_depth_spin.value = clampf(float(soil_depth_spin.value), 0.50, 3.0)
	else:
		relief_spin.max_value = 60.0
		relief_spin.step = 0.5
		relief_spin.value = minf(relief_spin.value, 60.0)
		soil_depth_spin.min_value = 0.30
		soil_depth_spin.max_value = 4.0
	cover_picker.get_parent().visible = not is_ls
	landscape_cover_picker.get_parent().visible = is_ls
	landscape_options_box.visible = is_ls
	topo_picker.disabled = false
	runoff_check.disabled = false
	_sync_soil_depth_label()
	_sync_weather_import_status()
	_sync_boundary_mode()
	_sync_imported_dem()
	_sync_topography_controls()
	_refresh_summary()

func _sync_boundary_mode() -> void:
	var use_poly := boundary_picker.selected == 1 and scale_picker.selected == 0
	rect_box.visible = not use_poly
	poly_box.visible = use_poly
	if use_poly and projected_polygon.is_empty():
		_project_polygon_preview()
	else:
		_sync_imported_dem()
	_refresh_summary()

func _sync_topography_controls() -> void:
	var is_flat := topo_picker.selected == 0 and imported_dem_verts.is_empty()
	relief_spin.editable = not is_flat
	aspect_spin.editable = (topo_picker.selected == 1)
	runoff_check.disabled = is_flat
	_refresh_summary()

func _sync_soil_depth_label() -> void:
	if scale_picker.selected == 1:
		soil_layer_badge.text = "Single-layer forest soil classes"
		return
	var d := float(soil_depth_spin.value)
	soil_layer_badge.text = "Single-layer bucket" if d <= 0.40 else ("2-layer soil + active topsoil" if d <= 1.25 else "3-layer soil + active topsoil")

func _sync_weather_import_status() -> void:
	if imported_weather_summary.is_empty():
		weather_import_status.hide()
		return
	if scale_picker.selected == 1 and not imported_forcing.is_empty():
		weather_import_status.text = "Hourly forcing applies to Site scale; Landscape uses the 12-month climate table below."
		weather_import_status.add_theme_color_override("font_color", EditorTheme.WARN)
	else:
		weather_import_status.text = imported_weather_summary
		weather_import_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
	weather_import_status.show()

func _current_dem_context() -> Dictionary:
	var use_poly := scale_picker.selected == 0 and boundary_picker.selected == 1 and not projected_polygon.is_empty()
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(biome_picker.selected, 0, Builder.BIOME_PRESETS.size() - 1)]
	var fallback_lat: float = float(imported_weather_site.get("lat", b.lat)) if not imported_weather_site.is_empty() else float(b.lat)
	var fallback_lon: float = float(imported_weather_site.get("lon", b.lon)) if not imported_weather_site.is_empty() else float(b.lon)
	return {
		"cols": int(projected_polygon.get("columns", cols_spin.value)) if use_poly else int(cols_spin.value),
		"rows": int(projected_polygon.get("rows", rows_spin.value)) if use_poly else int(rows_spin.value),
		"width_m": float(projected_polygon.get("width_m", poly_cell_spin.value)) if use_poly else float(cell_spin.value),
		"lat": float(projected_polygon.get("origin_lat", fallback_lat)) if use_poly else fallback_lat,
		"lon": float(projected_polygon.get("origin_lon", fallback_lon)) if use_poly else fallback_lon,
	}

func _dem_sig(ctx: Dictionary) -> String:
	return "%d:%d:%.3f:%.5f:%.5f" % [int(ctx.cols), int(ctx.rows), float(ctx.width_m), float(ctx.lat), float(ctx.lon)]

func _sync_imported_dem() -> void:
	if imported_dem_path.is_empty():
		return
	var ctx := _current_dem_context()
	var target_cols: int = int(ctx.cols)
	var target_rows: int = int(ctx.rows)
	var sig := _dem_sig(ctx)
	if imported_dem_sig == sig and imported_dem_verts.size() == (target_cols + 1) * (target_rows + 1):
		return
	var br := _ensure_geo_bridge()
	var res: Dictionary = br.import_elevation_file(
		imported_dem_path, target_cols, target_rows, float(ctx.width_m), float(ctx.lat), float(ctx.lon)
	)
	if not str(res.get("error", "")).is_empty():
		imported_dem_verts = []
		imported_dem_sig = ""
		dem_status.text = "Grid changed; re-import DEM (" + str(res.error) + ")"
		dem_status.add_theme_color_override("font_color", EditorTheme.WARN)
		dem_status.show()
		_sync_topography_controls()
	else:
		imported_dem_verts = res.vertex_up_m
		imported_dem_sig = sig
		dem_status.text = str(res.summary)
		dem_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
		dem_status.show()
		_sync_topography_controls()

func _on_boundary_file_selected(path: String) -> void:
	var br := _ensure_geo_bridge()
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(biome_picker.selected, 0, Builder.BIOME_PRESETS.size() - 1)]
	var cell_m := float(poly_cell_spin.value)
	var proj: Dictionary = br.import_boundary_file(path, cell_m, float(b.lat), float(b.lon))
	if not str(proj.get("error", "")).is_empty():
		imported_boundary_path = ""
		projected_polygon = {}
		poly_preview.set_projection({})
		poly_status.text = str(proj.error)
		poly_status.add_theme_color_override("font_color", EditorTheme.DANGER)
		_refresh_summary()
		return
	poly_crs_picker.select(0 if bool(proj.get("is_wgs84", true)) else 1)
	poly_text.text = str(proj.get("coords_text", ""))
	imported_boundary_path = path
	projected_polygon = proj
	poly_preview.set_projection(proj)
	var ha := float(proj.active_area_m2) / 10000.0
	poly_status.text = "%s · %d×%d grid (%.1f m/cell) · %d active cells · %.2f ha · origin %.4f°, %.4f°" % [
		str(proj.get("summary", "Imported")), int(proj.columns), int(proj.rows), cell_m,
		int(proj.active_cell_count), ha, float(proj.origin_lat), float(proj.origin_lon),
	]
	poly_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
	_sync_imported_dem()
	_refresh_summary()

func _load_sample_polygon() -> void:
	imported_boundary_path = ""
	poly_crs_picker.select(0)
	poly_cell_spin.value = 10.0
	poly_text.text = Builder.SAMPLE_WGS84_POLYGON
	_project_polygon_preview()

func _project_polygon_preview() -> void:
	var br := _ensure_geo_bridge()
	var cell_m := float(poly_cell_spin.value)
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(biome_picker.selected, 0, Builder.BIOME_PRESETS.size() - 1)]
	if not imported_boundary_path.is_empty():
		var proj_imp: Dictionary = br.import_boundary_file(imported_boundary_path, cell_m, float(b.lat), float(b.lon))
		if not str(proj_imp.get("error", "")).is_empty():
			projected_polygon = {}
			poly_preview.set_projection({})
			poly_status.text = str(proj_imp.error)
			poly_status.add_theme_color_override("font_color", EditorTheme.DANGER)
		else:
			projected_polygon = proj_imp
			poly_preview.set_projection(proj_imp)
			var ha := float(proj_imp.active_area_m2) / 10000.0
			poly_status.text = "%s · %d×%d grid (%.1f m/cell) · %d active cells · %.2f ha · origin %.4f°, %.4f°" % [
				str(proj_imp.get("summary", "Imported")), int(proj_imp.columns), int(proj_imp.rows), cell_m,
				int(proj_imp.active_cell_count), ha, float(proj_imp.origin_lat), float(proj_imp.origin_lon),
			]
			poly_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
		_sync_imported_dem()
		_refresh_summary()
		return
	var assume_wgs := poly_crs_picker.selected == 0
	var parsed := Builder.parse_polygon_text(poly_text.text, assume_wgs)
	if not str(parsed.get("error", "")).is_empty():
		projected_polygon = {}
		poly_preview.set_projection({})
		poly_status.text = str(parsed.error)
		poly_status.add_theme_color_override("font_color", EditorTheme.DANGER)
		_refresh_summary()
		return
	var proj: Dictionary = (
		br.project_wgs84_polygon(parsed.points, cell_m)
		if bool(parsed.is_wgs84)
		else br.rasterize_enu_polygon(parsed.points, cell_m, float(b.lat), float(b.lon))
	)
	if not str(proj.get("error", "")).is_empty():
		projected_polygon = {}
		poly_preview.set_projection({})
		poly_status.text = str(proj.error)
		poly_status.add_theme_color_override("font_color", EditorTheme.DANGER)
	else:
		projected_polygon = proj
		poly_preview.set_projection(proj)
		var ha := float(proj.active_area_m2) / 10000.0
		poly_status.text = "Projected %d×%d grid (%.1f m/cell) · %d active cells · %.2f ha (%.0f m²) · origin %.4f°, %.4f°" % [
			int(proj.columns), int(proj.rows), cell_m, int(proj.active_cell_count), ha, float(proj.active_area_m2),
			float(proj.origin_lat), float(proj.origin_lon),
		]
		poly_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
	_sync_imported_dem()
	_refresh_summary()

func _load_biome_months(idx: int) -> void:
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(idx, 0, Builder.BIOME_PRESETS.size() - 1)]
	var months: Array = b.months
	for i in mini(12, month_controls.size()):
		var row: Dictionary = month_controls[i]
		var m: Array = months[i]
		row.temp.set_value_no_signal(float(m[0]))
		row.rh.set_value_no_signal(round(float(m[1]) * 100.0))
		row.rain.set_value_no_signal(round(float(m[2]) * 1000.0))
		row.ppfd.set_value_no_signal(float(m[3]))
	wetness_slider.value = round(float(b.initial_wetness) * 100.0)

func _collect_custom_months() -> Array:
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(biome_picker.selected, 0, Builder.BIOME_PRESETS.size() - 1)]
	var out: Array = []
	for i in 12:
		var row: Dictionary = month_controls[i]
		var base_diff: float = (
			float(imported_months_diffuse[i])
			if imported_months_diffuse.size() == 12
			else float(b.months[i][4])
		)
		out.append([
			float(row.temp.value),
			clampf(float(row.rh.value) / 100.0, 0.05, 0.99),
			maxf(0.0, float(row.rain.value) / 1000.0),
			float(row.ppfd.value),
			base_diff,
		])
	return out

func _on_weather_file_selected(path: String) -> void:
	var br := _ensure_geo_bridge()
	var res: Dictionary = br.import_weather_file(path)
	if not str(res.get("error", "")).is_empty():
		weather_import_status.text = str(res.error)
		weather_import_status.add_theme_color_override("font_color", EditorTheme.DANGER)
		weather_import_status.show()
		return
	var f_json := str(res.get("forcing_json", ""))
	if not f_json.is_empty():
		var parsed_f: Variant = JSON.parse_string(f_json)
		imported_forcing = parsed_f if typeof(parsed_f) == TYPE_ARRAY else []
	else:
		imported_forcing = []
	imported_months_diffuse = []
	var imp_months: Array = res.get("months", [])
	if imp_months.size() == 12:
		for i in 12:
			var row: Dictionary = month_controls[i]
			var m: Array = imp_months[i]
			row.temp.set_value_no_signal(float(m[0]))
			row.rh.set_value_no_signal(round(float(m[1]) * 100.0))
			row.rain.set_value_no_signal(round(float(m[2]) * 1000.0))
			row.ppfd.set_value_no_signal(float(m[3]))
			imported_months_diffuse.append(float(m[4]) if m.size() > 4 else 135.0)
	imported_weather_site = {}
	if bool(res.get("has_site", false)):
		imported_weather_site["lat"] = float(res.lat)
		imported_weather_site["lon"] = float(res.lon)
	if bool(res.get("has_elevation", false)):
		imported_weather_site["elevation_m"] = float(res.elevation_m)
	imported_weather_summary = str(res.summary)
	_sync_weather_import_status()
	_sync_imported_dem()
	_refresh_summary()

func _on_dem_file_selected(path: String) -> void:
	var ctx := _current_dem_context()
	var br := _ensure_geo_bridge()
	var res: Dictionary = br.import_elevation_file(
		path, int(ctx.cols), int(ctx.rows), float(ctx.width_m), float(ctx.lat), float(ctx.lon)
	)
	if not str(res.get("error", "")).is_empty():
		dem_status.text = str(res.error)
		dem_status.add_theme_color_override("font_color", EditorTheme.DANGER)
		dem_status.show()
		return
	imported_dem_path = path
	imported_dem_verts = res.vertex_up_m
	imported_dem_sig = _dem_sig(ctx)
	dem_status.text = str(res.summary)
	dem_status.add_theme_color_override("font_color", EditorTheme.ACCENT)
	dem_status.show()
	_sync_topography_controls()

func open_wizard() -> void:
	error_label.hide()
	_refresh_summary()
	open_modal()

func close_wizard() -> void:
	close_modal()

func _can_close_on_escape() -> bool:
	return not (browse_dialog.visible or poly_file_dialog.visible or weather_file_dialog.visible or dem_file_dialog.visible)

func _add_row(parent: Control, label_text: String, field: Control) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	parent.add_child(row)
	var l := Label.new()
	l.text = label_text
	l.custom_minimum_size.x = 122
	l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	row.add_child(l)
	field.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(field)

func _on_biome_selected(idx: int) -> void:
	imported_forcing = []
	imported_weather_summary = ""
	imported_weather_site = {}
	imported_months_diffuse = []
	weather_import_status.hide()
	_load_biome_months(idx)
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(idx, 0, Builder.BIOME_PRESETS.size() - 1)]
	match str(b.id):
		"mata_atlantica":
			cover_picker.select(2)
			landscape_cover_picker.select(0)
		"amazonia":
			cover_picker.select(3)
			landscape_cover_picker.select(1)
		"cerrado":
			cover_picker.select(4)
		"temperate_urban":
			cover_picker.select(5)
			landscape_cover_picker.select(2)
		"mediterranean":
			cover_picker.select(1)
			landscape_cover_picker.select(2)
		"desert_arid":
			texture_picker.select(0) # Sand
			fertility_picker.select(0) # Barren / Desert Sand
			cover_picker.select(0) # Bare soil
	_sync_imported_dem()
	_refresh_summary()

func _refresh_summary() -> void:
	if month_controls.is_empty():
		return
	var is_ls := scale_picker.selected == 1
	var tex: Dictionary = Builder.SOIL_TEXTURES[clampi(texture_picker.selected, 0, Builder.SOIL_TEXTURES.size() - 1)]
	var total_rain_mm := 0.0
	for row: Dictionary in month_controls:
		total_rain_mm += float(row.rain.value)
	total_rain_mm *= float(rain_scale_spin.value) / 100.0
	var tl := "Open-ended" if timeline_picker.selected == 0 else "Finite"
	if is_ls:
		var cols := int(cols_spin.value)
		var rows := int(rows_spin.value)
		var cm := float(cell_spin.value)
		var ha := float(cols * rows) * cm * cm / 10000.0
		summary_label.text = "Landscape · %.0f ha (%d×%d @ %.0f m) · %s · %.0f mm/yr · %s annual" % [
			ha, cols, rows, cm, str(tex.id).replace("_", " "), total_rain_mm, tl,
		]
	elif boundary_picker.selected == 1 and not projected_polygon.is_empty():
		var ha := float(projected_polygon.active_area_m2) / 10000.0
		summary_label.text = "Polygon Parcel · %.2f ha (%d active cells) · %s %.1f m · %.0f mm/yr · %s" % [
			ha, int(projected_polygon.active_cell_count), str(tex.id).replace("_", " "), float(soil_depth_spin.value), total_rain_mm, tl,
		]
	else:
		var cols := int(cols_spin.value)
		var rows := int(rows_spin.value)
		var cm := float(cell_spin.value)
		var w := cols * cm
		var d := rows * cm
		var ha := w * d / 10000.0
		var area_txt := "%.2f ha" % ha if ha >= 0.5 else "%.0f m²" % (w * d)
		summary_label.text = "Site · %.0f × %.0f m (%s) · %s %.1f m · %.0f mm/yr · %s hourly" % [
			w, d, area_txt, str(tex.id).replace("_", " "), float(soil_depth_spin.value), total_rain_mm, tl,
		]

func _suggested_filename() -> String:
	var raw := name_input.text.strip_edges().to_lower()
	var slug := ""
	for i in raw.length():
		var ch := raw.substr(i, 1)
		if (ch >= "a" and ch <= "z") or (ch >= "0" and ch <= "9"):
			slug += ch
		elif ch in [" ", "-", "_"] and not slug.ends_with("-"):
			slug += "-"
	slug = slug.strip_edges().trim_prefix("-").trim_suffix("-")
	if slug.is_empty():
		slug = "ecosim-project"
	return slug + ".json"

func build_current_config() -> Dictionary:
	var b: Dictionary = Builder.BIOME_PRESETS[clampi(biome_picker.selected, 0, Builder.BIOME_PRESETS.size() - 1)]
	var c: Dictionary = Builder.COVER_PRESETS[clampi(cover_picker.selected, 0, Builder.COVER_PRESETS.size() - 1)]
	var lc: Dictionary = Builder.LANDSCAPE_COVER_PRESETS[clampi(landscape_cover_picker.selected, 0, Builder.LANDSCAPE_COVER_PRESETS.size() - 1)]
	var tex: Dictionary = Builder.SOIL_TEXTURES[clampi(texture_picker.selected, 0, Builder.SOIL_TEXTURES.size() - 1)]
	var fert: Dictionary = Builder.FERTILITY_LEVELS[clampi(fertility_picker.selected, 0, Builder.FERTILITY_LEVELS.size() - 1)]
	var topo: Dictionary = Builder.TOPOGRAPHY_PRESETS[clampi(topo_picker.selected, 0, Builder.TOPOGRAPHY_PRESETS.size() - 1)]
	var title := name_input.text.strip_edges()
	if title.is_empty():
		title = "Untitled EcoSim Project"
	var is_ls := scale_picker.selected == 1
	var cfg := {
		"name": title,
		"scale_mode": "landscape" if is_ls else "site",
		"biome_id": str(b.id),
		"cover": str(c.id),
		"landscape_cover": str(lc.id),
		"columns": int(cols_spin.value),
		"rows": int(rows_spin.value),
		"cell_m": float(cell_spin.value),
		"start_year": int(start_year_spin.value),
		"soil_texture": str(tex.id),
		"soil_depth_m": float(soil_depth_spin.value),
		"initial_wetness": float(wetness_slider.value) / 100.0,
		"fertility": str(fert.id),
		"topography": str(topo.id),
		"relief_m": float(relief_spin.value),
		"aspect_deg": float(aspect_spin.value),
		"enable_runoff": bool(runoff_check.button_pressed),
		"custom_months": _collect_custom_months(),
		"temp_delta_c": float(temp_delta_spin.value),
		"rain_scale_pct": float(rain_scale_spin.value),
		"timeline_mode": "repeat_annual_cycle" if timeline_picker.selected == 0 else "finite",
		"enable_fire": bool(fire_check.button_pressed),
		"enable_wind": bool(wind_check.button_pressed),
		"enable_harvest": bool(harvest_check.button_pressed),
		"enable_regeneration": bool(regen_check.button_pressed),
	}
	if not imported_forcing.is_empty() and not is_ls:
		cfg["imported_forcing"] = imported_forcing
	if imported_weather_site.has("lat") and imported_weather_site.has("lon"):
		cfg["latitude_deg"] = float(imported_weather_site.lat)
		cfg["longitude_deg"] = float(imported_weather_site.lon)
	if imported_weather_site.has("elevation_m"):
		cfg["elevation_m"] = float(imported_weather_site.elevation_m)
	if not is_ls and boundary_picker.selected == 1 and not projected_polygon.is_empty():
		cfg["columns"] = int(projected_polygon.columns)
		cfg["rows"] = int(projected_polygon.rows)
		cfg["cell_m"] = float(projected_polygon.width_m)
		cfg["latitude_deg"] = float(projected_polygon.origin_lat)
		cfg["longitude_deg"] = float(projected_polygon.origin_lon)
		cfg["active_rows_north_to_south"] = projected_polygon.active_rows_north_to_south
	if not imported_dem_verts.is_empty():
		var expected_v := (int(cfg.columns) + 1) * (int(cfg.rows) + 1)
		if imported_dem_verts.size() == expected_v:
			cfg["vertex_up_m"] = imported_dem_verts
	return cfg

func _submit() -> void:
	error_label.hide()
	if scale_picker.selected == 0 and boundary_picker.selected == 1:
		_project_polygon_preview()
		if projected_polygon.is_empty():
			error_label.text = "Fix polygon coordinates before creating the project."
			error_label.show()
			select_tab("site")
			return
	var cfg := build_current_config()
	var bytes := Builder.build_scenario_bytes(cfg)
	var out_path := save_path_input.text.strip_edges()
	if not out_path.is_empty():
		if not out_path.to_lower().ends_with(".json"):
			out_path += ".json"
		var f := FileAccess.open(out_path, FileAccess.WRITE)
		if f == null:
			error_label.text = "Could not write project file to: " + out_path
			error_label.show()
			return
		f.store_buffer(bytes)
		f.close()
		Builder.record_recent(out_path, str(cfg.name), "json")
	hide()
	project_created.emit({
		"name": str(cfg.name),
		"bytes": bytes,
		"path": out_path,
	})
