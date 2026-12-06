extends "res://studio_modal.gd"
## Modal Settings Dialog shared between Start Screen and Studio (`ECOSIM ▾ → Settings`, `Ctrl+,`).
## Controls Display (window mode, resolution, UI scale, VSync), Graphics (LOD detail budget,
## grass sward, shadows, MSAA), Orbit Controls, and the opt-in local Agent Bridge (MCP).

signal settings_applied(cfg: Dictionary)

const Settings = preload("res://studio_settings.gd")

# Display & Graphics
var mode_picker := OptionButton.new()
var res_picker := OptionButton.new()
var ui_scale_picker := OptionButton.new()
var vsync_check := CheckBox.new()
var detail_picker := OptionButton.new()
var sward_check := CheckBox.new()
var shadows_picker := OptionButton.new()
var msaa_picker := OptionButton.new()

# Controls & Agent Bridge
var speed_spin := SpinBox.new()
var sens_slider := HSlider.new()
var sens_readout := Label.new()
var invert_y_check := CheckBox.new()
var mcp_bridge_check := CheckBox.new()
var mcp_status_lbl := Label.new()

var status_lbl := Label.new()

func _ready() -> void:
	setup_modal(
		"EcoSim Studio Settings",
		Vector2(560, 480),
		[
			["display", "Display & Graphics"],
			["controls", "Controls & Agent"],
		],
		34.0,
	)

	_build_display_tab()
	_build_controls_tab()

	status_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	status_lbl.custom_minimum_size.x = 10
	status_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	status_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	status_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	status_lbl.text = "Resolution applies in Windowed mode; Maximized and Fullscreen adapt automatically to your monitor."
	footer_note_box.add_child(status_lbl)

	var reset_btn := Button.new()
	reset_btn.focus_mode = Control.FOCUS_NONE
	reset_btn.text = "Reset Defaults"
	EditorTheme.style_button(reset_btn, "secondary")
	reset_btn.pressed.connect(_reset_to_defaults)
	footer_row.add_child(reset_btn)
	var sp := Control.new()
	sp.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	footer_row.add_child(sp)
	var cancel_btn := Button.new()
	cancel_btn.focus_mode = Control.FOCUS_NONE
	cancel_btn.text = "Cancel"
	EditorTheme.style_button(cancel_btn, "secondary")
	cancel_btn.pressed.connect(close_dialog)
	footer_row.add_child(cancel_btn)
	var apply_btn := Button.new()
	apply_btn.focus_mode = Control.FOCUS_NONE
	apply_btn.text = "Apply & Save"
	EditorTheme.style_button(apply_btn, "primary")
	apply_btn.pressed.connect(_apply_and_save)
	footer_row.add_child(apply_btn)

	select_tab("display")
	_populate_from(Settings.load_settings())

func _style_opt(o: OptionButton) -> void:
	o.focus_mode = Control.FOCUS_NONE
	o.fit_to_longest_item = false
	o.clip_text = true
	o.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS

func _add_row(parent: Control, label_text: String, field: Control) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	parent.add_child(row)
	var l := Label.new()
	l.text = label_text
	l.custom_minimum_size.x = 148
	l.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	l.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	row.add_child(l)
	field.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(field)

func _build_display_tab() -> void:
	var page := add_tab_page("display", 8)

	_style_opt(mode_picker)
	mode_picker.add_item("Fullscreen (Default)", 0)
	mode_picker.add_item("Maximized Window", 1)
	mode_picker.add_item("Windowed", 2)
	mode_picker.item_selected.connect(func(_i): _sync_res_enabled())
	_add_row(page, "Window Mode", mode_picker)

	_style_opt(res_picker)
	for i in Settings.RESOLUTIONS.size():
		res_picker.add_item(Settings.RESOLUTIONS[i][2], i)
	_add_row(page, "Window Resolution", res_picker)

	_style_opt(ui_scale_picker)
	for i in Settings.UI_SCALES.size():
		ui_scale_picker.add_item(Settings.UI_SCALES[i][1], i)
	_add_row(page, "UI Scale", ui_scale_picker)

	vsync_check.focus_mode = Control.FOCUS_NONE
	vsync_check.text = "Enable vertical sync (VSync)"
	page.add_child(vsync_check)

	page.add_child(HSeparator.new())

	_style_opt(detail_picker)
	detail_picker.add_item("Low (24 detailed plants · 40 m · lowest GPU load)", 0)
	detail_picker.add_item("Balanced (48 detailed plants · 65 m · recommended)", 1)
	detail_picker.add_item("High (96 detailed plants · 105 m)", 2)
	_add_row(page, "Botanical Detail", detail_picker)

	_style_opt(shadows_picker)
	shadows_picker.add_item("Off (fastest)", 0)
	shadows_picker.add_item("Soft (recommended)", 1)
	shadows_picker.add_item("Crisp High", 2)
	_add_row(page, "Sun Shadows", shadows_picker)

	_style_opt(msaa_picker)
	msaa_picker.add_item("Off", 0)
	msaa_picker.add_item("2× MSAA (recommended)", 1)
	msaa_picker.add_item("4× MSAA", 2)
	_add_row(page, "Anti-Aliasing", msaa_picker)

	sward_check.focus_mode = Control.FOCUS_NONE
	sward_check.text = "Render continuous 3D grass sward on site lawns & meadows"
	page.add_child(sward_check)

func _build_controls_tab() -> void:
	var page := add_tab_page("controls", 8)

	speed_spin.min_value = 1.0
	speed_spin.max_value = 60.0
	speed_spin.step = 0.5
	speed_spin.suffix = " m/s"
	_add_row(page, "Pan Speed", speed_spin)

	var sens_row := HBoxContainer.new()
	sens_row.add_theme_constant_override("separation", 8)
	sens_slider.min_value = 0.001
	sens_slider.max_value = 0.009
	sens_slider.step = 0.0005
	sens_slider.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	sens_slider.value_changed.connect(func(v: float):
		sens_readout.text = "%.1f×" % (v / 0.003)
	)
	sens_readout.custom_minimum_size.x = 46
	sens_readout.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	sens_readout.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	EditorTheme.apply_tnum(sens_readout)
	sens_row.add_child(sens_slider)
	sens_row.add_child(sens_readout)
	_add_row(page, "Orbit Sensitivity", sens_row)

	invert_y_check.focus_mode = Control.FOCUS_NONE
	invert_y_check.text = "Invert vertical orbit axis"
	page.add_child(invert_y_check)

	page.add_child(HSeparator.new())

	mcp_bridge_check.focus_mode = Control.FOCUS_NONE
	mcp_bridge_check.text = "Enable local Agent Bridge (MCP)"
	mcp_bridge_check.toggled.connect(func(on: bool): _update_mcp_status_text(on))
	page.add_child(mcp_bridge_check)

	mcp_status_lbl.custom_minimum_size.x = 10
	mcp_status_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	mcp_status_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	mcp_status_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	page.add_child(mcp_status_lbl)

func _update_mcp_status_text(enabled: bool) -> void:
	if enabled:
		mcp_status_lbl.text = "Localhost-only IPC with per-session bearer token (0600); activates when a project is open. Connect external AI agents via `nature mcp --studio`."
		mcp_status_lbl.add_theme_color_override("font_color", EditorTheme.ACCENT)
	else:
		mcp_status_lbl.text = "Disabled (default). No local IPC socket or session token is created."
		mcp_status_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)

func _sync_res_enabled() -> void:
	res_picker.disabled = (mode_picker.selected != 2)

func _populate_from(cfg: Dictionary) -> void:
	var mode_idx := 0 if str(cfg.window_mode) == "fullscreen" else (1 if str(cfg.window_mode) == "maximized" else 2)
	mode_picker.select(mode_idx)
	var res_idx := 0
	for i in Settings.RESOLUTIONS.size():
		if int(Settings.RESOLUTIONS[i][0]) == int(cfg.resolution_w) and int(Settings.RESOLUTIONS[i][1]) == int(cfg.resolution_h):
			res_idx = i
			break
	res_picker.select(res_idx)
	var sc_idx := 1
	for i in Settings.UI_SCALES.size():
		if absf(float(Settings.UI_SCALES[i][0]) - float(cfg.ui_scale)) < 0.03:
			sc_idx = i
			break
	ui_scale_picker.select(sc_idx)
	vsync_check.button_pressed = bool(cfg.vsync)
	detail_picker.select(0 if str(cfg.detail_preset) == "low" else (2 if str(cfg.detail_preset) == "high" else 1))
	shadows_picker.select(0 if str(cfg.shadows) == "off" else (2 if str(cfg.shadows) == "high" else 1))
	msaa_picker.select(0 if int(cfg.msaa) == 0 else (2 if int(cfg.msaa) == 4 else 1))
	sward_check.button_pressed = bool(cfg.enable_sward)
	speed_spin.value = float(cfg.pan_speed)
	sens_slider.value = float(cfg.mouse_sensitivity)
	sens_readout.text = "%.1f×" % (float(cfg.mouse_sensitivity) / 0.003)
	invert_y_check.button_pressed = bool(cfg.invert_y)
	mcp_bridge_check.button_pressed = bool(cfg.get("mcp_bridge", false))
	_update_mcp_status_text(mcp_bridge_check.button_pressed)
	_sync_res_enabled()

func collect_settings() -> Dictionary:
	var modes := ["fullscreen", "maximized", "windowed"]
	var details := ["low", "balanced", "high"]
	var shads := ["off", "soft", "high"]
	var msaas := [0, 2, 4]
	var res: Array = Settings.RESOLUTIONS[clampi(res_picker.selected, 0, Settings.RESOLUTIONS.size() - 1)]
	var sc: Array = Settings.UI_SCALES[clampi(ui_scale_picker.selected, 0, Settings.UI_SCALES.size() - 1)]
	return {
		"window_mode": modes[clampi(mode_picker.selected, 0, 2)],
		"resolution_w": int(res[0]),
		"resolution_h": int(res[1]),
		"ui_scale": float(sc[0]),
		"vsync": bool(vsync_check.button_pressed),
		"detail_preset": details[clampi(detail_picker.selected, 0, 2)],
		"enable_sward": bool(sward_check.button_pressed),
		"shadows": shads[clampi(shadows_picker.selected, 0, 2)],
		"msaa": msaas[clampi(msaa_picker.selected, 0, 2)],
		"pan_speed": float(speed_spin.value),
		"mouse_sensitivity": float(sens_slider.value),
		"invert_y": bool(invert_y_check.button_pressed),
		"mcp_bridge": bool(mcp_bridge_check.button_pressed),
	}

func open_dialog() -> void:
	_populate_from(Settings.load_settings())
	open_modal()

func close_dialog() -> void:
	close_modal()

func _reset_to_defaults() -> void:
	_populate_from(Settings.DEFAULTS)

func _apply_and_save() -> void:
	var saved := Settings.save_settings(collect_settings())
	Settings.apply_display(get_tree(), saved)
	hide()
	settings_applied.emit(saved)
