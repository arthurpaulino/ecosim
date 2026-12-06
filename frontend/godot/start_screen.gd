extends Control
## EcoSim Studio Start Screen: Compact centered single-view Project Manager.
## Features a top command bar, compact Recent Projects list rows, and a tight 3x2 Templates strip.
## Automatically hands off directly to res://world.tscn when invoked with CLI scenario/archive arguments.

const EditorTheme = preload("res://editor_theme.gd")
const Builder = preload("res://project_builder.gd")
const NewProjectWizard = preload("res://new_project_dialog.gd")
const Settings = preload("res://studio_settings.gd")
const SettingsDialog = preload("res://settings_dialog.gd")
const WorldScene = preload("res://world.gd")

const MAX_CONTENT_WIDTH := 980.0

var open_dialog: FileDialog
var wizard: Control
var settings_dialog: Control
var center_col: VBoxContainer
var recent_count_badge: PanelContainer
var recent_count_label: Label
var filter_input: LineEdit
var clear_btn: Button
var recent_list: VBoxContainer
var template_grid: GridContainer

func _ready() -> void:
	Settings.apply_startup(get_tree())
	# If launched from CLI with --scenario or --archive, bypass Start Screen directly into Studio.
	if not OS.get_cmdline_user_args().is_empty():
		get_tree().change_scene_to_file.call_deferred("res://world.tscn")
		return

	Input.mouse_mode = Input.MOUSE_MODE_VISIBLE
	theme = EditorTheme.create()
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_build_ui()
	_update_center_width()
	_refresh_recent()
	_sync_initial_hover.call_deferred()

func _sync_initial_hover() -> void:
	var vp := get_viewport()
	if vp != null:
		vp.update_mouse_cursor_state()

func _notification(what: int) -> void:
	if what == NOTIFICATION_RESIZED and center_col != null:
		_update_center_width()

func _update_center_width() -> void:
	var avail := maxf(640.0, size.x - 48.0)
	center_col.custom_minimum_size.x = minf(MAX_CONTENT_WIDTH, avail)

func _draw() -> void:
	# Subtle architectural-botanical contour & coordinate backdrop.
	var rect := Rect2(Vector2.ZERO, size)
	draw_rect(rect, Color("#0b1511"), true)
	var step := 48.0
	var grid_col := Color(0.72, 0.87, 0.69, 0.045)
	var x := 0.0
	while x < size.x:
		draw_line(Vector2(x, 0.0), Vector2(x, size.y), grid_col, 1.0)
		x += step
	var y := 0.0
	while y < size.y:
		draw_line(Vector2(0.0, y), Vector2(size.x, y), grid_col, 1.0)
		y += step
	# Soft botanical glow ellipse in top-right quadrant.
	draw_circle(Vector2(size.x * 0.78, size.y * 0.18), minf(size.x, size.y) * 0.42, Color(0.45, 0.68, 0.48, 0.06))

func _build_ui() -> void:
	var margin := MarginContainer.new()
	margin.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	margin.add_theme_constant_override("margin_left", 24)
	margin.add_theme_constant_override("margin_right", 24)
	margin.add_theme_constant_override("margin_top", 24)
	margin.add_theme_constant_override("margin_bottom", 16)
	add_child(margin)

	var frame_row := HBoxContainer.new()
	frame_row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	frame_row.size_flags_vertical = Control.SIZE_EXPAND_FILL
	margin.add_child(frame_row)

	var left_pad := Control.new()
	left_pad.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	frame_row.add_child(left_pad)

	center_col = VBoxContainer.new()
	center_col.custom_minimum_size.x = MAX_CONTENT_WIDTH
	center_col.size_flags_vertical = Control.SIZE_EXPAND_FILL
	center_col.add_theme_constant_override("separation", 12)
	frame_row.add_child(center_col)

	var right_pad := Control.new()
	right_pad.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	frame_row.add_child(right_pad)

	# --- Compact Header: Brand (left) | Primary Actions (right) ---
	var header := HBoxContainer.new()
	header.add_theme_constant_override("separation", 14)
	center_col.add_child(header)

	var brand_row := HBoxContainer.new()
	brand_row.add_theme_constant_override("separation", 12)
	brand_row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	header.add_child(brand_row)

	var icon_tex := EditorTheme.load_app_icon()
	if icon_tex != null:
		var icon_rect := TextureRect.new()
		icon_rect.texture = icon_tex
		icon_rect.custom_minimum_size = Vector2(46, 46)
		icon_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		icon_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		icon_rect.texture_filter = CanvasItem.TEXTURE_FILTER_LINEAR_WITH_MIPMAPS
		icon_rect.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		icon_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
		brand_row.add_child(icon_rect)

	var brand_col := VBoxContainer.new()
	brand_col.add_theme_constant_override("separation", 2)
	brand_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	brand_col.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	brand_row.add_child(brand_col)

	var title_row := HBoxContainer.new()
	title_row.add_theme_constant_override("separation", 8)
	brand_col.add_child(title_row)

	var wordmark := Label.new()
	wordmark.text = "ECOSIM STUDIO"
	wordmark.add_theme_font_size_override("font_size", 21)
	wordmark.add_theme_color_override("font_color", EditorTheme.ACCENT)
	title_row.add_child(wordmark)

	var ver_badge := PanelContainer.new()
	ver_badge.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	ver_badge.add_theme_stylebox_override("panel", EditorTheme.badge_surface("accent"))
	var ver_lbl := Label.new()
	ver_lbl.text = "v0.1.0"
	ver_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	ver_lbl.add_theme_color_override("font_color", EditorTheme.ACCENT)
	ver_badge.add_child(ver_lbl)
	title_row.add_child(ver_badge)

	var tagline := Label.new()
	tagline.text = "Deterministic terrestrial ecosystem simulation."
	tagline.custom_minimum_size.x = 10
	tagline.clip_text = true
	tagline.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	tagline.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	tagline.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	brand_col.add_child(tagline)

	var actions_row := HBoxContainer.new()
	actions_row.add_theme_constant_override("separation", 8)
	actions_row.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	header.add_child(actions_row)

	var new_btn := Button.new()
	new_btn.focus_mode = Control.FOCUS_NONE
	new_btn.text = "+ New Project"
	new_btn.tooltip_text = "Create a new ecosystem project (Ctrl+N)"
	new_btn.custom_minimum_size = Vector2(0, 32)
	EditorTheme.style_button(new_btn, "primary")
	new_btn.pressed.connect(func(): wizard.open_wizard())
	actions_row.add_child(new_btn)

	var open_btn := Button.new()
	open_btn.focus_mode = Control.FOCUS_NONE
	open_btn.text = "Open"
	open_btn.tooltip_text = "Open a .json project scenario or .archive file (Ctrl+O)"
	open_btn.custom_minimum_size = Vector2(70, 32)
	EditorTheme.style_button(open_btn, "secondary")
	open_btn.pressed.connect(func(): open_dialog.popup_centered_ratio(0.55))
	actions_row.add_child(open_btn)

	var settings_btn := Button.new()
	settings_btn.focus_mode = Control.FOCUS_NONE
	settings_btn.text = "Settings"
	settings_btn.tooltip_text = "Display, camera, and simulation settings (Ctrl+,)"
	settings_btn.custom_minimum_size = Vector2(78, 32)
	EditorTheme.style_button(settings_btn, "secondary")
	settings_btn.pressed.connect(func(): settings_dialog.open_dialog())
	actions_row.add_child(settings_btn)

	var quit_btn := Button.new()
	quit_btn.focus_mode = Control.FOCUS_NONE
	quit_btn.text = "Quit"
	quit_btn.tooltip_text = "Quit EcoSim Studio (Ctrl+Q)"
	quit_btn.custom_minimum_size = Vector2(64, 32)
	EditorTheme.style_button(quit_btn, "secondary")
	quit_btn.pressed.connect(func(): get_tree().quit())
	actions_row.add_child(quit_btn)

	center_col.add_child(HSeparator.new())

	# --- Section 1: Recent Projects (compact list rows, primary expandable focus) ---
	var recent_hdr := HBoxContainer.new()
	recent_hdr.add_theme_constant_override("separation", 8)
	center_col.add_child(recent_hdr)

	var recent_cap := Label.new()
	recent_cap.text = "RECENT PROJECTS"
	recent_cap.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	recent_cap.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	recent_cap.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	recent_hdr.add_child(recent_cap)

	recent_count_badge = PanelContainer.new()
	recent_count_badge.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	recent_count_badge.add_theme_stylebox_override("panel", EditorTheme.badge_surface("accent"))
	recent_count_label = Label.new()
	recent_count_label.text = "0"
	recent_count_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	recent_count_label.add_theme_color_override("font_color", EditorTheme.ACCENT)
	EditorTheme.apply_tnum(recent_count_label)
	recent_count_badge.add_child(recent_count_label)
	recent_hdr.add_child(recent_count_badge)

	var rh_spacer := Control.new()
	rh_spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	recent_hdr.add_child(rh_spacer)

	filter_input = LineEdit.new()
	filter_input.placeholder_text = "Filter…"
	filter_input.clear_button_enabled = true
	filter_input.custom_minimum_size = Vector2(180, 26)
	filter_input.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	filter_input.text_changed.connect(func(_t: String): _refresh_recent())
	recent_hdr.add_child(filter_input)

	clear_btn = Button.new()
	clear_btn.focus_mode = Control.FOCUS_NONE
	clear_btn.text = "Clear"
	clear_btn.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	clear_btn.tooltip_text = "Clear recent projects history (does not delete files on disk)"
	EditorTheme.style_button(clear_btn, "chip")
	clear_btn.pressed.connect(func():
		Builder.clear_recent()
		filter_input.text = ""
		_refresh_recent()
	)
	recent_hdr.add_child(clear_btn)

	var recent_scroll := ScrollContainer.new()
	recent_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	recent_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	recent_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	center_col.add_child(recent_scroll)

	recent_list = VBoxContainer.new()
	recent_list.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	recent_list.add_theme_constant_override("separation", 5)
	recent_scroll.add_child(recent_list)

	# --- Section 2: Compact Templates Strip (3x2 quick-start tiles) ---
	center_col.add_child(HSeparator.new())

	var tpl_hdr := HBoxContainer.new()
	tpl_hdr.add_theme_constant_override("separation", 8)
	center_col.add_child(tpl_hdr)

	var tpl_cap := Label.new()
	tpl_cap.text = "TEMPLATES"
	tpl_cap.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	tpl_cap.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	tpl_cap.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	tpl_hdr.add_child(tpl_cap)

	var tpl_hint := Label.new()
	tpl_hint.text = "Garden → 10,000 ha Forest"
	tpl_hint.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	tpl_hint.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	EditorTheme.apply_tnum(tpl_hint)
	tpl_hdr.add_child(tpl_hint)

	template_grid = GridContainer.new()
	template_grid.columns = 3
	template_grid.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	template_grid.add_theme_constant_override("h_separation", 8)
	template_grid.add_theme_constant_override("v_separation", 8)
	center_col.add_child(template_grid)

	for site in Builder.EXAMPLE_SITES:
		template_grid.add_child(_build_template_tile(site))

	# --- Compact Footer ---
	var footer := HBoxContainer.new()
	center_col.add_child(footer)

	var footer_spacer := Control.new()
	footer_spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	footer.add_child(footer_spacer)

	var hint := Label.new()
	hint.text = "Ctrl+N New · Ctrl+O Open · Ctrl+, Settings · Ctrl+Q Quit"
	hint.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	hint.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	footer.add_child(hint)

	# --- Dialogs ---
	open_dialog = FileDialog.new()
	open_dialog.title = "Open EcoSim Project or Archive"
	open_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	open_dialog.access = FileDialog.ACCESS_FILESYSTEM
	open_dialog.filters = PackedStringArray([
		"*.json,*.archive ; EcoSim Project or Archive",
		"*.json ; EcoSim Project Scenario JSON",
		"*.archive ; EcoSim Simulation Archive",
	])
	open_dialog.file_selected.connect(launch_path)
	add_child(open_dialog)

	wizard = NewProjectWizard.new()
	wizard.project_created.connect(_on_wizard_created)
	add_child(wizard)

	settings_dialog = SettingsDialog.new()
	add_child(settings_dialog)

func _format_relative_time(opened_at: int) -> String:
	if opened_at <= 0:
		return ""
	var delta := maxi(0, int(Time.get_unix_time_from_system()) - opened_at)
	if delta < 60:
		return "Just now"
	if delta < 3600:
		@warning_ignore("integer_division")
		return "%dm ago" % (delta / 60)
	if delta < 86400:
		@warning_ignore("integer_division")
		return "%dh ago" % (delta / 3600)
	@warning_ignore("integer_division")
	var days := delta / 86400
	if days == 1:
		return "Yesterday"
	if days < 14:
		return "%dd ago" % days
	var dt := Time.get_datetime_dict_from_unix_time(opened_at)
	var months := ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
	var m_idx := clampi(int(dt.get("month", 1)) - 1, 0, 11)
	return "%s %d" % [months[m_idx], int(dt.get("day", 1))]

func _shorten_path(path: String) -> String:
	var home := OS.get_environment("HOME")
	if not home.is_empty() and path.begins_with(home + "/"):
		return "~" + path.substr(home.length())
	return path

func _build_recent_row(item: Dictionary) -> HBoxContainer:
	var key := str(item.get("key", item.get("path", "")))
	var kind := str(item.get("kind", "json"))
	var path := str(item.get("path", ""))
	var label := str(item.get("label", path.get_file()))
	var scale := str(item.get("scale", ""))
	var subtitle := str(item.get("subtitle", ""))
	var opened_at := int(item.get("opened_at", 0))

	var row := HBoxContainer.new()
	row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_theme_constant_override("separation", 4)

	var open_btn := Button.new()
	open_btn.focus_mode = Control.FOCUS_NONE
	open_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	open_btn.custom_minimum_size = Vector2(0, 48)
	open_btn.tooltip_text = path if not path.is_empty() else ("%s — %s" % [label, subtitle])
	EditorTheme.style_button(open_btn, "secondary")
	open_btn.pressed.connect(launch_recent.bind(item))
	row.add_child(open_btn)

	var inner := MarginContainer.new()
	inner.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	inner.mouse_filter = Control.MOUSE_FILTER_IGNORE
	inner.add_theme_constant_override("margin_left", 12)
	inner.add_theme_constant_override("margin_right", 12)
	inner.add_theme_constant_override("margin_top", 6)
	inner.add_theme_constant_override("margin_bottom", 6)
	open_btn.add_child(inner)

	var content := HBoxContainer.new()
	content.mouse_filter = Control.MOUSE_FILTER_IGNORE
	content.add_theme_constant_override("separation", 10)
	inner.add_child(content)

	var text_col := VBoxContainer.new()
	text_col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	text_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	text_col.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	text_col.add_theme_constant_override("separation", 2)
	content.add_child(text_col)

	var top_line := HBoxContainer.new()
	top_line.mouse_filter = Control.MOUSE_FILTER_IGNORE
	top_line.add_theme_constant_override("separation", 8)
	text_col.add_child(top_line)

	var title_lbl := Label.new()
	title_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	title_lbl.text = label
	title_lbl.clip_text = true
	title_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	title_lbl.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	title_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_BODY)
	title_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	top_line.add_child(title_lbl)

	var kind_color := EditorTheme.ACCENT if kind == "json" else (EditorTheme.INFO if kind == "archive" else EditorTheme.TEXT_MUTED)
	var kind_lbl := Label.new()
	kind_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	kind_lbl.text = "TEMPLATE" if kind == "template" else kind.to_upper()
	kind_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	kind_lbl.add_theme_color_override("font_color", kind_color)
	top_line.add_child(kind_lbl)

	if not scale.is_empty():
		var scale_lbl := Label.new()
		scale_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		scale_lbl.text = "· " + scale
		scale_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		scale_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
		EditorTheme.apply_tnum(scale_lbl)
		top_line.add_child(scale_lbl)

	var sub_parts: Array = []
	if not path.is_empty():
		sub_parts.append(_shorten_path(path))
	if not subtitle.is_empty():
		sub_parts.append(subtitle)
	if not sub_parts.is_empty():
		var sub_lbl := Label.new()
		sub_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		sub_lbl.text = " · ".join(sub_parts)
		sub_lbl.clip_text = true
		sub_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		sub_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		sub_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
		EditorTheme.apply_tnum(sub_lbl)
		text_col.add_child(sub_lbl)

	var when := _format_relative_time(opened_at)
	if not when.is_empty():
		var time_lbl := Label.new()
		time_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		time_lbl.text = when
		time_lbl.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		time_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
		time_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
		EditorTheme.apply_tnum(time_lbl)
		content.add_child(time_lbl)

	var remove_btn := Button.new()
	remove_btn.focus_mode = Control.FOCUS_NONE
	remove_btn.text = "×"
	remove_btn.custom_minimum_size = Vector2(28, 28)
	remove_btn.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	remove_btn.tooltip_text = "Remove from recent projects"
	EditorTheme.style_button(remove_btn, "ghost")
	remove_btn.pressed.connect(func():
		Builder.remove_recent(key)
		_refresh_recent()
	)
	row.add_child(remove_btn)

	return row

func _build_template_tile(site: Dictionary) -> Button:
	var btn := Button.new()
	btn.focus_mode = Control.FOCUS_NONE
	btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	btn.custom_minimum_size = Vector2(0, 52)
	btn.tooltip_text = "%s\n%s\n\n%s" % [
		str(site.get("title", "")),
		str(site.get("subtitle", "")),
		str(site.get("description", "")),
	]
	EditorTheme.style_button(btn, "secondary")
	btn.pressed.connect(launch_example.bind(site))

	var inner := MarginContainer.new()
	inner.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	inner.mouse_filter = Control.MOUSE_FILTER_IGNORE
	inner.add_theme_constant_override("margin_left", 10)
	inner.add_theme_constant_override("margin_right", 10)
	inner.add_theme_constant_override("margin_top", 6)
	inner.add_theme_constant_override("margin_bottom", 6)
	btn.add_child(inner)

	var col := VBoxContainer.new()
	col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	col.add_theme_constant_override("separation", 2)
	inner.add_child(col)

	var title := Label.new()
	title.mouse_filter = Control.MOUSE_FILTER_IGNORE
	title.text = str(site.get("title", ""))
	title.clip_text = true
	title.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_BODY)
	title.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	col.add_child(title)

	var meta_row := HBoxContainer.new()
	meta_row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	meta_row.add_theme_constant_override("separation", 5)
	col.add_child(meta_row)

	var scale_lbl := Label.new()
	scale_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	scale_lbl.text = str(site.get("scale", ""))
	scale_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	scale_lbl.add_theme_color_override("font_color", EditorTheme.ACCENT)
	EditorTheme.apply_tnum(scale_lbl)
	meta_row.add_child(scale_lbl)

	var biome_lbl := Label.new()
	biome_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	biome_lbl.text = "· " + str(site.get("biome", ""))
	biome_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	biome_lbl.clip_text = true
	biome_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	biome_lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	biome_lbl.add_theme_color_override("font_color", EditorTheme.TEXT_SUBTLE)
	meta_row.add_child(biome_lbl)

	return btn

func _build_empty_banner(query: String) -> PanelContainer:
	var panel := PanelContainer.new()
	panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	panel.add_theme_stylebox_override("panel", EditorTheme.surface(EditorTheme.BG_SURFACE, EditorTheme.BORDER_SUBTLE, 16, 8, 16))

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 12)
	panel.add_child(row)

	var lbl := Label.new()
	lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	lbl.custom_minimum_size.x = 10
	lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	lbl.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	lbl.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	if query.is_empty():
		lbl.text = "No recent projects yet. Create a new project, open a .json / .archive file from disk, or start from a template below."
	else:
		lbl.text = "No recent projects match \"%s\"." % query
	row.add_child(lbl)

	if not query.is_empty():
		var reset_btn := Button.new()
		reset_btn.focus_mode = Control.FOCUS_NONE
		reset_btn.text = "Reset"
		reset_btn.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		EditorTheme.style_button(reset_btn, "chip")
		reset_btn.pressed.connect(func():
			filter_input.text = ""
			_refresh_recent()
		)
		row.add_child(reset_btn)

	return panel

func _refresh_recent() -> void:
	for child in recent_list.get_children():
		recent_list.remove_child(child)
		child.queue_free()

	var all_recent := Builder.load_recent()
	var has_any := not all_recent.is_empty()
	recent_count_badge.visible = has_any
	recent_count_label.text = str(all_recent.size())
	filter_input.visible = has_any
	clear_btn.visible = has_any

	if not has_any:
		recent_list.add_child(_build_empty_banner(""))
		return

	var query := filter_input.text.strip_edges().to_lower()
	var filtered: Array = []
	for raw_item in all_recent:
		var item: Dictionary = raw_item
		if query.is_empty():
			filtered.append(item)
			continue
		var hay := "%s %s %s %s %s" % [
			str(item.get("label", "")),
			str(item.get("path", "")),
			str(item.get("scale", "")),
			str(item.get("subtitle", "")),
			str(item.get("kind", "")),
		]
		if hay.to_lower().contains(query):
			filtered.append(item)

	if filtered.is_empty():
		recent_list.add_child(_build_empty_banner(filter_input.text.strip_edges()))
		return

	for raw_item in filtered:
		var item: Dictionary = raw_item
		recent_list.add_child(_build_recent_row(item))

func _unhandled_input(event: InputEvent) -> void:
	if wizard.visible or open_dialog.visible or settings_dialog.visible:
		return
	if event is InputEventKey and event.pressed and not event.echo:
		if event.keycode == KEY_ESCAPE and filter_input.has_focus():
			if not filter_input.text.is_empty():
				filter_input.text = ""
				_refresh_recent()
			filter_input.release_focus()
			get_viewport().set_input_as_handled()
			return
		if event.is_command_or_control_pressed():
			match event.keycode:
				KEY_N:
					wizard.open_wizard()
					get_viewport().set_input_as_handled()
				KEY_O:
					open_dialog.popup_centered_ratio(0.55)
					get_viewport().set_input_as_handled()
				KEY_COMMA:
					settings_dialog.open_dialog()
					get_viewport().set_input_as_handled()
				KEY_Q:
					get_tree().quit()
					get_viewport().set_input_as_handled()

func launch_recent(item: Dictionary) -> void:
	var kind := str(item.get("kind", "json"))
	if kind == "template":
		var site := Builder.find_example_site(str(item.get("preset", "")))
		if not site.is_empty():
			launch_example(site)
			return
	var path := str(item.get("path", ""))
	if not path.is_empty():
		launch_path(path)

func launch_example(site: Dictionary) -> void:
	if str(site.kind) == "starter":
		var bytes := Builder.build_starter_bytes(str(site.id))
		WorldScene.pending_launch = {
			"kind": "bytes",
			"bytes": bytes,
			"label": str(site.title),
			"preset": str(site.id),
			"path": "",
		}
	else:
		WorldScene.pending_launch = {
			"kind": "preset",
			"preset": str(site.id),
			"label": str(site.title),
		}
	get_tree().change_scene_to_file("res://world.tscn")

func launch_path(path: String) -> void:
	WorldScene.pending_launch = {
		"kind": "path",
		"path": path,
	}
	get_tree().change_scene_to_file("res://world.tscn")

func _on_wizard_created(spec: Dictionary) -> void:
	WorldScene.pending_launch = {
		"kind": "bytes",
		"bytes": spec.bytes,
		"label": str(spec.name),
		"path": str(spec.get("path", "")),
	}
	get_tree().change_scene_to_file("res://world.tscn")
