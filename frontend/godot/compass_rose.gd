extends PanelContainer
## Floating cartographic Compass Rose & projection widget for EcoSim Studio.
## Displays live world orientation (N/NE/E/SE/S/SW/W/NW), supports clicking all 8
## compass directions or dragging the dial to rotate heading, clicking the center hub
## or Plan pill for an exact -90° North-up flat planting plan, and toggling Orthographic / Perspective.

signal heading_requested(yaw_rad: float)
signal top_plan_toggled
signal orthographic_toggled(enabled: bool)
signal yaw_dragged(delta_yaw: float)

const EditorTheme = preload("res://editor_theme.gd")

const DIAL_SIZE := 96.0
const DIAL_RADIUS := 41.5
const HUB_RADIUS := 9.0
const LABEL_RADIUS := 32.5
const NORTH_COLOR := Color("#ea7668")
const NORTH_LIGHT := Color("#f69c90")
const CARDINAL_LIGHT := Color("#dce6d4")
const CARDINAL_DARK := Color("#789083")
const INTER_LIGHT := Color("#b8c9b5b0")
const INTER_DARK := Color("#6a827598")

const DIRECTIONS := [
	{"id": "N",  "name": "North",     "deg": 0,   "yaw": 0.0,         "cardinal": true},
	{"id": "NE", "name": "Northeast", "deg": 45,  "yaw": -PI * 0.25,  "cardinal": false},
	{"id": "E",  "name": "East",      "deg": 90,  "yaw": -PI * 0.5,   "cardinal": true},
	{"id": "SE", "name": "Southeast", "deg": 135, "yaw": -PI * 0.75,  "cardinal": false},
	{"id": "S",  "name": "South",     "deg": 180, "yaw": PI,          "cardinal": true},
	{"id": "SW", "name": "Southwest", "deg": 225, "yaw": PI * 0.75,   "cardinal": false},
	{"id": "W",  "name": "West",      "deg": 270, "yaw": PI * 0.5,    "cardinal": true},
	{"id": "NW", "name": "Northwest", "deg": 315, "yaw": PI * 0.25,   "cardinal": false},
]

var dial: _CompassDial
var plan_btn := Button.new()
var ortho_btn := Button.new()

var current_yaw := 0.0
var current_pitch := -0.52
var is_orthographic := false
var is_top_plan := false


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_RIGHT)
	grow_horizontal = Control.GROW_DIRECTION_BEGIN
	grow_vertical = Control.GROW_DIRECTION_BEGIN
	var rose_box := EditorTheme.dock_surface()
	rose_box.corner_radius_top_left = 8
	rose_box.corner_radius_top_right = 0
	rose_box.corner_radius_bottom_left = 0
	rose_box.corner_radius_bottom_right = 0
	rose_box.border_width_right = 0
	rose_box.border_width_bottom = 0
	rose_box.content_margin_left = 6
	rose_box.content_margin_right = 5
	rose_box.content_margin_top = 5
	rose_box.content_margin_bottom = 5
	add_theme_stylebox_override("panel", rose_box)
	mouse_filter = Control.MOUSE_FILTER_STOP

	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 4)
	col.alignment = BoxContainer.ALIGNMENT_CENTER
	add_child(col)

	var dial_wrap := CenterContainer.new()
	dial_wrap.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_child(dial_wrap)

	dial = _CompassDial.new()
	dial.owner_widget = self
	dial.custom_minimum_size = Vector2(DIAL_SIZE, DIAL_SIZE)
	dial_wrap.add_child(dial)

	var btn_row := HBoxContainer.new()
	btn_row.add_theme_constant_override("separation", 3)
	btn_row.alignment = BoxContainer.ALIGNMENT_CENTER
	col.add_child(btn_row)

	plan_btn.focus_mode = Control.FOCUS_NONE
	plan_btn.toggle_mode = true
	plan_btn.text = "Plan"
	plan_btn.custom_minimum_size = Vector2(44, 22)
	plan_btn.tooltip_text = "Toggle flat top-down planting plan (-90° North-up · 7)"
	EditorTheme.style_button(plan_btn, "chip")
	plan_btn.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	plan_btn.pressed.connect(func(): top_plan_toggled.emit())
	btn_row.add_child(plan_btn)

	ortho_btn.focus_mode = Control.FOCUS_NONE
	ortho_btn.toggle_mode = true
	ortho_btn.text = "Ortho"
	ortho_btn.custom_minimum_size = Vector2(46, 22)
	ortho_btn.tooltip_text = "Toggle Orthographic / Perspective projection (O)"
	EditorTheme.style_button(ortho_btn, "chip")
	ortho_btn.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	ortho_btn.pressed.connect(func(): orthographic_toggled.emit(not is_orthographic))
	btn_row.add_child(ortho_btn)

	update_orientation(current_yaw, current_pitch, is_orthographic, is_top_plan)


func update_orientation(yaw_rad: float, pitch_rad: float, ortho: bool, top_view: bool) -> void:
	current_yaw = yaw_rad
	current_pitch = pitch_rad
	is_orthographic = ortho
	is_top_plan = top_view
	plan_btn.set_pressed_no_signal(top_view)
	ortho_btn.set_pressed_no_signal(ortho)
	if dial != null:
		dial.sync_state(yaw_rad, pitch_rad, ortho, top_view)


class _CompassDial extends Control:
	var owner_widget: PanelContainer
	var yaw := 0.0
	var pitch := -0.52
	var ortho := false
	var top_view := false
	var hover_zone := ""
	var _pressing := false
	var _dragging := false
	var _press_pos := Vector2.ZERO
	var _last_angle := 0.0

	func _init() -> void:
		mouse_filter = Control.MOUSE_FILTER_STOP
		mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND

	func sync_state(y: float, p: float, o: bool, t: bool) -> void:
		yaw = y
		pitch = p
		ortho = o
		top_view = t
		_update_tooltip()
		queue_redraw()

	func _dir_screen_pos(center: Vector2, bearing_deg: float, dist: float) -> Vector2:
		var ang := yaw + deg_to_rad(bearing_deg)
		return center + Vector2(sin(ang), -cos(ang)) * dist

	func _dir_spec(zone_id: String) -> Dictionary:
		for d: Dictionary in DIRECTIONS:
			if str(d.id) == zone_id:
				return d
		return {}

	func _hit_zone(local_pos: Vector2) -> String:
		var center := size * 0.5
		var delta := local_pos - center
		var r := delta.length()
		if r > DIAL_RADIUS + 5.0:
			return ""
		if r <= HUB_RADIUS + 1.5:
			return "top"
		var rel_bearing := fposmod(atan2(delta.x, -delta.y) - yaw, TAU)
		var sector := int(floor(fposmod(rel_bearing + PI / 8.0, TAU) / (PI * 0.25))) % 8
		return str(DIRECTIONS[sector].id)

	func _update_tooltip() -> void:
		var bearing_deg := int(round(fposmod(-rad_to_deg(yaw), 360.0))) % 360
		var tilt_deg := int(round(clampf(-rad_to_deg(pitch), 0.0, 90.0)))
		var mode_txt := "Orthographic" if ortho else "Perspective"
		var hint := "Click any of the 8 directions to align · Drag dial to rotate · Click center for Top Plan"
		if hover_zone == "top":
			hint = "Click to return to 3D Orbit (7)" if top_view else "Click for flat -90° North-up Plan (7)"
		else:
			var spec := _dir_spec(hover_zone)
			if not spec.is_empty():
				var extra := " · N" if str(spec.id) == "N" else ""
				hint = "Align %s up (%03d°%s)" % [str(spec.name), int(spec.deg), extra]
		tooltip_text = "Heading %03d° · Tilt %d° · %s\n%s" % [bearing_deg, tilt_deg, mode_txt, hint]

	func _notification(what: int) -> void:
		if what == NOTIFICATION_MOUSE_EXIT and not _pressing:
			if not hover_zone.is_empty():
				hover_zone = ""
				_update_tooltip()
				queue_redraw()

	func _gui_input(event: InputEvent) -> void:
		if event is InputEventMouseMotion:
			var mm: InputEventMouseMotion = event
			if _pressing:
				var center := size * 0.5
				if not _dragging and mm.position.distance_to(_press_pos) > 4.0:
					_dragging = true
					_last_angle = (mm.position - center).angle()
				if _dragging:
					var cur_angle: float = (mm.position - center).angle()
					var delta_ang := wrapf(cur_angle - _last_angle, -PI, PI)
					_last_angle = cur_angle
					if owner_widget != null and absf(delta_ang) > 1e-5:
						owner_widget.yaw_dragged.emit(delta_ang)
					accept_event()
					return
			var next_zone := _hit_zone(mm.position)
			if next_zone != hover_zone:
				hover_zone = next_zone
				_update_tooltip()
				queue_redraw()
		elif event is InputEventMouseButton:
			var mb: InputEventMouseButton = event
			if mb.button_index != MOUSE_BUTTON_LEFT:
				return
			if mb.pressed:
				var zone := _hit_zone(mb.position)
				if zone.is_empty():
					return
				_pressing = true
				_dragging = false
				_press_pos = mb.position
				hover_zone = zone
				accept_event()
			else:
				if not _pressing:
					return
				var was_drag := _dragging
				_pressing = false
				_dragging = false
				if not was_drag and owner_widget != null:
					var release_zone := _hit_zone(mb.position)
					if release_zone == "top":
						owner_widget.top_plan_toggled.emit()
					else:
						var spec := _dir_spec(release_zone)
						if not spec.is_empty():
							owner_widget.heading_requested.emit(float(spec.yaw))
				hover_zone = _hit_zone(mb.position)
				_update_tooltip()
				queue_redraw()
				accept_event()

	func _draw() -> void:
		var center := size * 0.5
		var ring_r := DIAL_RADIUS

		# Recessed translucent dial disk + crisp border ring
		draw_circle(center, ring_r, Color("#0c181382"))
		var ring_col := EditorTheme.BORDER_STRONG if (not hover_zone.is_empty() or _dragging) else EditorTheme.BORDER_SUBTLE
		draw_arc(center, ring_r, 0.0, TAU, 48, ring_col, 1.25, true)

		# Subtle fixed reference notch at top (screen-up heading marker)
		draw_colored_polygon(PackedVector2Array([
			center + Vector2(0.0, -ring_r - 1.0),
			center + Vector2(-2.6, -ring_r - 4.2),
			center + Vector2(2.6, -ring_r - 4.2),
		]), EditorTheme.ACCENT)

		# Rotating degree ticks (every 15 deg; emphasize 45 deg and 90 deg)
		for i in 24:
			var ang := yaw + float(i) * (TAU / 24.0)
			var dir := Vector2(sin(ang), -cos(ang))
			var is_cardinal := (i % 6) == 0
			var is_inter := (i % 3) == 0
			var tick_len := 3.2 if is_cardinal else (2.4 if is_inter else 1.5)
			var tick_col := EditorTheme.TEXT_SUBTLE if is_inter else Color("#9fb39a55")
			if i == 0:
				tick_col = NORTH_COLOR
			draw_line(center + dir * (ring_r - tick_len), center + dir * (ring_r - 0.6), tick_col, 1.3 if is_cardinal else 1.0, true)

		# 4 intercardinal star rays (NE / SE / SW / NW — 45°, 135°, 225°, 315°)
		var inter_tip := 18.0
		var inter_base := 3.8
		var inter_ids: Array[String] = ["NE", "SE", "SW", "NW"]
		for i in 4:
			var a := yaw + PI * 0.25 + float(i) * PI * 0.5
			var fwd := Vector2(sin(a), -cos(a))
			var perp := Vector2(cos(a), sin(a))
			var is_hov: bool = hover_zone == inter_ids[i]
			var ic_l := EditorTheme.ACCENT if is_hov else INTER_LIGHT
			var ic_r := EditorTheme.ACCENT_FILL_HOVER if is_hov else INTER_DARK
			draw_colored_polygon(PackedVector2Array([
				center,
				center + fwd * (inter_tip + (1.5 if is_hov else 0.0)),
				center + perp * inter_base,
			]), ic_l)
			draw_colored_polygon(PackedVector2Array([
				center,
				center + fwd * (inter_tip + (1.5 if is_hov else 0.0)),
				center - perp * inter_base,
			]), ic_r)

		# 4 cardinal star facets (faceted cartographic needle: bold coral North, sage E/S/W)
		var card_tip := 21.5
		var card_base := 5.0
		var card_ids: Array[String] = ["N", "E", "S", "W"]
		for i in 4:
			var a := yaw + float(i) * PI * 0.5
			var fwd := Vector2(sin(a), -cos(a))
			var perp := Vector2(cos(a), sin(a))
			var is_hov: bool = hover_zone == card_ids[i]
			var tip_len := (card_tip + 1.5) if i == 0 else (card_tip - 1.5)
			if is_hov:
				tip_len += 1.2
			var col_l := (Color("#ffb0a5") if is_hov else NORTH_LIGHT) if i == 0 else (Color("#f4f6ec") if is_hov else CARDINAL_LIGHT)
			var col_r := NORTH_COLOR if i == 0 else (EditorTheme.ACCENT if is_hov else CARDINAL_DARK)
			draw_colored_polygon(PackedVector2Array([
				center,
				center + fwd * tip_len,
				center + perp * card_base,
			]), col_l)
			draw_colored_polygon(PackedVector2Array([
				center,
				center + fwd * tip_len,
				center - perp * card_base,
			]), col_r)

		# Upright rotating 8-direction labels (N/NE/E/SE/S/SW/W/NW)
		var font := get_theme_default_font()
		for spec: Dictionary in DIRECTIONS:
			var ch: String = str(spec.id)
			var is_card := bool(spec.cardinal)
			var pos := _dir_screen_pos(center, float(spec.deg), LABEL_RADIUS if is_card else (LABEL_RADIUS - 1.0))
			var hovered := hover_zone == ch
			if hovered:
				draw_circle(pos, 7.6 if is_card else 7.0, EditorTheme.ACCENT_SOFT)
			var fsize := 11 if ch == "N" else (10 if is_card else 8)
			var sz := font.get_string_size(ch, HORIZONTAL_ALIGNMENT_CENTER, -1, fsize)
			var baseline := Vector2(pos.x - sz.x * 0.5, pos.y + font.get_ascent(fsize) * 0.36)
			var base_col := NORTH_LIGHT if ch == "N" else (EditorTheme.TEXT_MUTED if is_card else EditorTheme.TEXT_SUBTLE)
			var txt_col: Color = Color("#ffffff") if hovered else base_col
			draw_string(font, baseline + Vector2(0, 1), ch, HORIZONTAL_ALIGNMENT_LEFT, -1, fsize, Color("#0a1510c0"))
			draw_string(font, baseline, ch, HORIZONTAL_ALIGNMENT_LEFT, -1, fsize, txt_col)

		# Center interactive TOP Plan hub
		var hub_fill := EditorTheme.ACCENT_FILL if top_view else (EditorTheme.ACCENT_SOFT if hover_zone == "top" else Color("#12231ce0"))
		var hub_edge := EditorTheme.ACCENT if (top_view or hover_zone == "top") else EditorTheme.BORDER_BTN
		draw_circle(center, HUB_RADIUS, hub_fill)
		draw_arc(center, HUB_RADIUS, 0.0, TAU, 32, hub_edge, 1.3, true)
		if top_view:
			draw_arc(center, 4.2, 0.0, TAU, 20, Color("#f4f6ec"), 1.3, true)
			draw_circle(center, 1.8, Color("#f4f6ec"))
		else:
			var dot_col := Color("#ffffff") if hover_zone == "top" else EditorTheme.TEXT_MUTED
			draw_circle(center, 2.3, dot_col)
			# Subtle tilt horizon bar inside hub reflecting pitch angle
			var tilt_norm := clampf((-pitch) / (PI * 0.5), 0.0, 1.0)
			var bar_y := lerpf(3.2, 0.0, tilt_norm)
			draw_line(center + Vector2(-4.5, bar_y), center + Vector2(4.5, bar_y), Color(dot_col.r, dot_col.g, dot_col.b, 0.55), 1.0, true)
