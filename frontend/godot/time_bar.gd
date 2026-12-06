extends PanelContainer
## Compact floating bottom Time & Branch Pill anchored over the 3D viewport.
## Provides instant branch drop-up switcher, playback transport, direct numeric
## step size + unit drop-up, UTC clock, and toggles for Timeline Studio (T) and Charts (G).

signal timeline_toggled
signal analytics_toggled
signal branch_selected(branch_id: String)
signal branch_flip_requested

const EditorTheme = preload("res://editor_theme.gd")

var world
var branch_menu := MenuButton.new()
var _branch_menu_ids: Array[String] = []
var step_back := Button.new()
var play := Button.new()
var advance := Button.new()
var count := LineEdit.new()
var units := OptionButton.new()
var clock := Button.new()
var timeline_btn := Button.new()
var charts_btn := Button.new()

# Synced navigation interval state (keyboard [ / ] cycles presets; count + units allows any value)
var presets: Array[int] = [1, 60, 900, 3600, 21600, 86400, 604800, 2592000, 7776000, 31536000, 157680000, 315360000, 788400000]
var expanded := false
var analytics_open := false
var last_at: Variant
var last_seconds := -1
var _last_branch_key := ""
var _last_playing := false
var _last_play_disabled := true
var _last_back_disabled := true
var _last_adv_disabled := true
var _updating_step_ui := false
var _step_invalid := false

static var _up_arrow_icon: ImageTexture

static func _make_up_arrow_icon() -> ImageTexture:
	if _up_arrow_icon != null:
		return _up_arrow_icon
	var w := 10
	var h := 7
	var img := Image.create_empty(w, h, false, Image.FORMAT_RGBA8)
	var col := EditorTheme.TEXT_MUTED
	for y in range(1, 6):
		var half := y - 1
		for x in range(5 - half, 5 + half + 1):
			if x >= 0 and x < w:
				img.set_pixel(x, y, col)
	_up_arrow_icon = ImageTexture.create_from_image(img)
	return _up_arrow_icon

func setup(scene) -> void:
	world = scene
	var bar_box := EditorTheme.elevated_surface()
	bar_box.corner_radius_bottom_left = 0
	bar_box.corner_radius_bottom_right = 0
	bar_box.border_width_bottom = 0
	bar_box.content_margin_top = 5
	bar_box.content_margin_bottom = 5
	add_theme_stylebox_override("panel", bar_box)
	mouse_filter = Control.MOUSE_FILTER_STOP

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 5)
	add_child(row)

	# 1. Active branch badge & quick drop-up switcher
	branch_menu.focus_mode = Control.FOCUS_NONE
	branch_menu.flat = false
	branch_menu.text = "● Baseline"
	branch_menu.icon_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	branch_menu.custom_minimum_size = Vector2(114, 28)
	branch_menu.clip_text = true
	branch_menu.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	branch_menu.tooltip_text = "Active simulation branch · Click to switch branches, or press B to flip with Baseline"
	EditorTheme.style_button(branch_menu, "pill")
	var b_popup := branch_menu.get_popup()
	b_popup.about_to_popup.connect(func(): _position_dropup(branch_menu, b_popup))
	b_popup.id_pressed.connect(func(i: int):
		if i == 9999:
			timeline_toggled.emit()
		elif i == 9998:
			branch_flip_requested.emit()
		elif i >= 0 and i < _branch_menu_ids.size():
			branch_selected.emit(_branch_menu_ids[i])
	)
	row.add_child(branch_menu)

	row.add_child(VSeparator.new())

	# 2. Playback transport: step backward | play/pause | step forward
	step_back.focus_mode = Control.FOCUS_NONE
	step_back.custom_minimum_size = Vector2(28, 28)
	step_back.size_flags_horizontal = Control.SIZE_SHRINK_CENTER
	step_back.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	step_back.tooltip_text = "Step backward (Shift+F)"
	EditorTheme.style_button(step_back, "pill")
	step_back.draw.connect(draw_step_back_icon)
	step_back.pressed.connect(world.step_backward)
	row.add_child(step_back)

	play.focus_mode = Control.FOCUS_NONE
	play.custom_minimum_size = Vector2(30, 28)
	play.size_flags_horizontal = Control.SIZE_SHRINK_CENTER
	play.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	EditorTheme.style_button(play, "pill")
	play.draw.connect(draw_playback_icon)
	play.pressed.connect(world.toggle_playback)
	row.add_child(play)

	advance.focus_mode = Control.FOCUS_NONE
	advance.custom_minimum_size = Vector2(28, 28)
	advance.size_flags_horizontal = Control.SIZE_SHRINK_CENTER
	advance.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	advance.tooltip_text = "Step forward (F)"
	EditorTheme.style_button(advance, "pill")
	advance.draw.connect(draw_step_forward_icon)
	advance.pressed.connect(world.advance_time)
	row.add_child(advance)

	# 3. Direct step size: numeric field + drop-up time unit selector
	count.custom_minimum_size = Vector2(48, 28)
	count.max_length = 12
	count.alignment = HORIZONTAL_ALIGNMENT_RIGHT
	count.tooltip_text = "Step size amount (whole seconds required · [ and ] cycle presets)"
	EditorTheme.apply_tnum(count)
	count.text_changed.connect(func(_t): apply_step_controls())
	count.text_submitted.connect(func(_t):
		if world.advance_seconds > 0:
			count.release_focus()
	)
	row.add_child(count)

	units.focus_mode = Control.FOCUS_NONE
	units.custom_minimum_size = Vector2(88, 28)
	units.tooltip_text = "Time unit per step or playback tick"
	units.add_theme_icon_override("arrow", _make_up_arrow_icon())
	for u in [["seconds", 1], ["minutes", 60], ["hours", 3600], ["days", 86400], ["weeks", 604800], ["years", 31536000]]:
		units.add_item(u[0], u[1])
	var u_popup := units.get_popup()
	u_popup.about_to_popup.connect(func(): _position_dropup(units, u_popup))
	units.item_selected.connect(func(_i): apply_step_controls())
	row.add_child(units)

	row.add_child(VSeparator.new())

	# 4. Live UTC clock (clicks open/close Timeline Studio)
	clock.focus_mode = Control.FOCUS_NONE
	clock.custom_minimum_size = Vector2(182, 28)
	EditorTheme.apply_tnum(clock)
	EditorTheme.style_button(clock, "pill")
	clock.tooltip_text = "Current UTC simulation date · Click or press T for Timeline & Branches"
	clock.pressed.connect(func(): timeline_toggled.emit())
	row.add_child(clock)

	# 5. Focused Timeline Studio & Analytics Charts toggles
	timeline_btn.focus_mode = Control.FOCUS_NONE
	timeline_btn.toggle_mode = true
	timeline_btn.text = "Timeline"
	timeline_btn.custom_minimum_size = Vector2(78, 28)
	timeline_btn.tooltip_text = "Open or close Timeline & Branch Studio (T)"
	EditorTheme.style_button(timeline_btn, "pill")
	timeline_btn.pressed.connect(func(): timeline_toggled.emit())
	row.add_child(timeline_btn)

	charts_btn.focus_mode = Control.FOCUS_NONE
	charts_btn.toggle_mode = true
	charts_btn.text = "Charts"
	charts_btn.custom_minimum_size = Vector2(68, 28)
	charts_btn.tooltip_text = "Open or close time-series Analytics & multi-branch comparison charts (G)"
	EditorTheme.style_button(charts_btn, "pill")
	charts_btn.pressed.connect(func(): analytics_toggled.emit())
	row.add_child(charts_btn)

	reconfigure(world.layout)

func _position_dropup(anchor: Control, popup: PopupMenu) -> void:
	var rect := anchor.get_global_rect()
	var est_h := maxf(float(popup.size.y), popup.get_contents_minimum_size().y + 12.0)
	popup.position = Vector2i(int(rect.position.x), maxi(4, int(rect.position.y - est_h - 4.0)))
	_snap_dropup_deferred.call_deferred(anchor, popup)

func _snap_dropup_deferred(anchor: Control, popup: PopupMenu) -> void:
	if not is_instance_valid(anchor) or not is_instance_valid(popup) or not popup.visible:
		return
	var rect := anchor.get_global_rect()
	popup.position = Vector2i(int(rect.position.x), maxi(4, int(rect.position.y) - popup.size.y - 4))

func apply_step_controls() -> void:
	if _updating_step_ui:
		return
	var value := count.text.strip_edges()
	var seconds := value.to_float() * units.get_selected_id()
	if not value.is_valid_float() or not is_finite(seconds) or seconds < 1 or seconds > 1e12 or absf(seconds - roundf(seconds)) > 0.000001:
		world.advance_seconds = 0
		world.set_playing(false)
		_set_step_invalid(true)
	else:
		world.advance_seconds = roundi(seconds)
		_set_step_invalid(false)
	refresh()

func _set_step_invalid(invalid: bool) -> void:
	if invalid == _step_invalid:
		return
	_step_invalid = invalid
	if invalid:
		count.add_theme_stylebox_override("normal", EditorTheme.surface(EditorTheme.BG_INPUT, EditorTheme.DANGER, 7, 5, 4))
		count.add_theme_stylebox_override("focus", EditorTheme.surface(EditorTheme.BG_INPUT, EditorTheme.DANGER, 7, 5, 4))
		count.tooltip_text = "Whole seconds required (e.g. 1, 2.5 hours, 7 days)"
	else:
		count.remove_theme_stylebox_override("normal")
		count.remove_theme_stylebox_override("focus")
		count.tooltip_text = "Step size amount (whole seconds required · [ and ] cycle presets)"

func reconfigure(layout: Dictionary) -> void:
	var native_step: int = maxi(1, int(layout.get("step", 3600)))
	if native_step >= 31536000:
		presets = [31536000, 63072000, 157680000, 315360000, 788400000, 1576800000]
	else:
		presets = [1, 60, 900, 3600, 21600, 86400, 604800, 2592000, 7776000, 31536000, 157680000]
	if native_step not in presets:
		presets.append(native_step)
		presets.sort()
	last_at = null
	last_seconds = -1
	_last_branch_key = ""
	show_interval(native_step)

func show_interval(seconds: int) -> void:
	var clamped := maxi(1, seconds)
	world.advance_seconds = clamped
	_set_step_invalid(false)
	if units.item_count > 0:
		_updating_step_ui = true
		var index := units.item_count - 1
		while index > 0 and clamped % units.get_item_id(index) != 0:
			index -= 1
		units.select(index)
		count.text = str(int(float(clamped) / float(units.get_item_id(index))))
		_updating_step_ui = false
	refresh()

func cycle_interval(larger: bool) -> void:
	if larger:
		for value in presets:
			if value > world.advance_seconds:
				show_interval(value)
				return
	else:
		for i in range(presets.size() - 1, -1, -1):
			if presets[i] < world.advance_seconds:
				show_interval(presets[i])
				return

func set_expanded(value: bool) -> void:
	expanded = value
	timeline_btn.set_pressed_no_signal(value)
	last_at = null
	refresh()

func set_analytics_open(value: bool) -> void:
	analytics_open = value
	charts_btn.set_pressed_no_signal(value)

func update_branches(branches_state: Dictionary, active_name: String, color_idx: int) -> void:
	var branch_arr: Array = branches_state.get("branches", [])
	var active_id := str(branches_state.get("active_id", "baseline"))
	var key := "%s|%d|%d" % [active_name, color_idx, branch_arr.size()]
	if key != _last_branch_key:
		_last_branch_key = key
		var short_name := active_name if active_name.length() <= 14 else active_name.left(13) + "…"
		branch_menu.text = "● %s" % short_name
		branch_menu.icon = _make_up_arrow_icon() if branch_arr.size() > 1 else null
		branch_menu.add_theme_color_override("font_color", EditorTheme.branch_color(color_idx))
	var popup := branch_menu.get_popup()
	popup.clear()
	_branch_menu_ids.clear()
	for i in branch_arr.size():
		var b: Dictionary = branch_arr[i]
		var bid := str(b.get("id", ""))
		var bname := str(b.get("name", bid))
		var paused := bool(b.get("paused", false))
		var prefix := "✓ " if bid == active_id else "   "
		var suffix := "  [Paused]" if paused else ""
		popup.add_item("%s%s%s" % [prefix, bname, suffix], i)
		_branch_menu_ids.append(bid)
	if branch_arr.size() > 1:
		popup.add_separator()
		popup.add_item("Flip Baseline / Branch (B)", 9998)
	popup.add_separator()
	popup.add_item("Open Timeline & Branches (T)", 9999)

func draw_step_back_icon() -> void:
	var center := step_back.size * 0.5
	var ink := step_back.get_theme_color("font_disabled_color" if step_back.disabled else "font_color")
	step_back.draw_rect(Rect2(center + Vector2(-5.5, -5.0), Vector2(2.0, 10.0)), ink)
	step_back.draw_colored_polygon(PackedVector2Array([
		center + Vector2(5.0, -5.0),
		center + Vector2(-2.5, 0.0),
		center + Vector2(5.0, 5.0),
	]), ink)

func draw_step_forward_icon() -> void:
	var center := advance.size * 0.5
	var ink := advance.get_theme_color("font_disabled_color" if advance.disabled else "font_color")
	advance.draw_colored_polygon(PackedVector2Array([
		center + Vector2(-5.0, -5.0),
		center + Vector2(2.5, 0.0),
		center + Vector2(-5.0, 5.0),
	]), ink)
	advance.draw_rect(Rect2(center + Vector2(3.5, -5.0), Vector2(2.0, 10.0)), ink)

func draw_playback_icon() -> void:
	var center := play.size * 0.5
	var ink := play.get_theme_color("font_disabled_color" if play.disabled else "font_color")
	if world.playing:
		for x in [-5, 1]:
			play.draw_rect(Rect2(center + Vector2(x, -6), Vector2(3.5, 12)), ink)
	else:
		play.draw_colored_polygon(PackedVector2Array([
			center + Vector2(-4, -6.5),
			center + Vector2(6.5, 0),
			center + Vector2(-4, 6.5),
		]), ink)

func refresh() -> void:
	if world.frame.is_empty():
		clock.text = "Time"
		step_back.disabled = true
		advance.disabled = true
		play.disabled = true
		if not _last_back_disabled:
			_last_back_disabled = true
			step_back.queue_redraw()
		if not _last_adv_disabled:
			_last_adv_disabled = true
			advance.queue_redraw()
		if not _last_play_disabled:
			_last_play_disabled = true
			play.queue_redraw()
		return
	var can_back: bool = world.can_rewind()
	var can_fwd: bool = world.can_advance()
	var back_dis: bool = not can_back
	var adv_dis: bool = not can_fwd
	var is_playing: bool = bool(world.playing)
	var play_dis: bool = not is_playing and not can_fwd
	step_back.disabled = back_dis
	advance.disabled = adv_dis
	play.disabled = play_dis
	if back_dis != _last_back_disabled:
		_last_back_disabled = back_dis
		step_back.queue_redraw()
	if adv_dis != _last_adv_disabled:
		_last_adv_disabled = adv_dis
		advance.queue_redraw()
	if is_playing != _last_playing or play_dis != _last_play_disabled:
		_last_playing = is_playing
		_last_play_disabled = play_dis
		play.tooltip_text = "Pause parallel playback (P)" if is_playing else "Play simulation (P)"
		play.accessibility_name = "Pause simulation" if is_playing else "Play simulation"
		play.queue_redraw()
	if last_seconds != world.advance_seconds:
		last_seconds = world.advance_seconds
		var lbl := format_interval(last_seconds) if last_seconds > 0 else "step"
		advance.tooltip_text = "Step forward +%s (F)" % lbl
		step_back.tooltip_text = "Step backward -%s (Shift+F)" % lbl
	if last_at != world.frame.at:
		last_at = world.frame.at
		clock.text = Time.get_datetime_string_from_unix_time(world.frame.at, true) + " UTC"

static func format_interval(seconds: int) -> String:
	for unit in [[31536000, "y"], [604800, "w"], [86400, "d"], [3600, "h"], [60, "m"], [1, "s"]]:
		if seconds % unit[0] == 0:
			return "%d %s" % [seconds / unit[0], unit[1]]
	return "%d s" % seconds
