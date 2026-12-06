extends Control
## Standardized modal base class for EcoSim Studio dialogs.
## Locks window width, top-left anchor, and tab button positions across tab switches,
## while adapting modal height cleanly downward to fit the active tab's content.

signal closed

const EditorTheme = preload("res://editor_theme.gd")

const VIEWPORT_MARGIN := 32.0

var backdrop: ColorRect
var card: PanelContainer
var root_col: VBoxContainer
var header_row: HBoxContainer
var tab_row: HBoxContainer
var body_scroll: ScrollContainer
var pages_host: VBoxContainer
var footer_note_box: VBoxContainer
var footer_row: HBoxContainer

var tab_buttons: Dictionary = {}
var tab_pages: Dictionary = {}
var active_tab := ""
var preferred_size := Vector2(560, 480)
var _modal_built := false

func setup_modal(
	title_text: String,
	modal_size: Vector2,
	tab_specs: Array = [],
	note_slot_height: float = 0.0,
) -> void:
	preferred_size = modal_size
	theme = EditorTheme.create()
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	hide()

	backdrop = ColorRect.new()
	backdrop.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	backdrop.color = Color(0.03, 0.06, 0.05, 0.70)
	add_child(backdrop)

	card = PanelContainer.new()
	card.add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	card.clip_contents = true
	add_child(card)

	root_col = VBoxContainer.new()
	root_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	root_col.size_flags_vertical = Control.SIZE_EXPAND_FILL
	root_col.add_theme_constant_override("separation", 8)
	card.add_child(root_col)

	header_row = HBoxContainer.new()
	root_col.add_child(header_row)
	var title := Label.new()
	title.text = title_text
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_TITLE)
	header_row.add_child(title)
	var close_btn := Button.new()
	close_btn.focus_mode = Control.FOCUS_NONE
	close_btn.text = "×"
	EditorTheme.style_button(close_btn, "ghost")
	close_btn.pressed.connect(close_modal)
	header_row.add_child(close_btn)

	if not tab_specs.is_empty():
		tab_row = HBoxContainer.new()
		tab_row.add_theme_constant_override("separation", 4)
		root_col.add_child(tab_row)
		for spec in tab_specs:
			var b := Button.new()
			b.focus_mode = Control.FOCUS_NONE
			b.text = str(spec[1])
			b.toggle_mode = true
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			EditorTheme.style_button(b, "pill")
			var tid := str(spec[0])
			b.pressed.connect(func(): select_tab(tid))
			tab_row.add_child(b)
			tab_buttons[tid] = b

	root_col.add_child(HSeparator.new())

	# Fixed-width scrollable content area: SCROLL_MODE_SHOW_NEVER on X guarantees
	# tab contents can never expand the modal horizontally or shift tab positions.
	body_scroll = ScrollContainer.new()
	body_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	body_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	body_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	body_scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_AUTO
	body_scroll.follow_focus = true
	root_col.add_child(body_scroll)

	pages_host = VBoxContainer.new()
	pages_host.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	pages_host.add_theme_constant_override("separation", 6)
	pages_host.minimum_size_changed.connect(_apply_modal_geometry)
	body_scroll.add_child(pages_host)

	if note_slot_height > 0.0:
		root_col.add_child(HSeparator.new())
		var note_clip := Control.new()
		note_clip.custom_minimum_size = Vector2(0, note_slot_height)
		note_clip.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		note_clip.clip_contents = true
		root_col.add_child(note_clip)
		footer_note_box = VBoxContainer.new()
		footer_note_box.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		footer_note_box.add_theme_constant_override("separation", 2)
		note_clip.add_child(footer_note_box)

	root_col.add_child(HSeparator.new())

	footer_row = HBoxContainer.new()
	footer_row.add_theme_constant_override("separation", 8)
	root_col.add_child(footer_row)

	_modal_built = true
	_apply_modal_geometry()

func add_tab_page(tab_id: String, separation: int = 8) -> VBoxContainer:
	var page := VBoxContainer.new()
	page.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	page.add_theme_constant_override("separation", separation)
	pages_host.add_child(page)
	tab_pages[tab_id] = page
	return page

func select_tab(tab_id: String) -> void:
	active_tab = tab_id
	for k in tab_buttons:
		tab_buttons[k].set_pressed_no_signal(k == tab_id)
	for k in tab_pages:
		tab_pages[k].visible = (k == tab_id)
	if body_scroll != null:
		body_scroll.scroll_vertical = 0
	_apply_modal_geometry()
	_apply_modal_geometry.call_deferred()

func open_modal() -> void:
	show()
	_apply_modal_geometry()
	_apply_modal_geometry.call_deferred()

func close_modal() -> void:
	hide()
	closed.emit()

func _can_close_on_escape() -> bool:
	return true

func _apply_modal_geometry() -> void:
	if not _modal_built or card == null:
		return
	var vp := size
	if vp.x <= 0.0 or vp.y <= 0.0:
		var vpr := get_viewport_rect().size
		vp = vpr if vpr.x > 0.0 and vpr.y > 0.0 else preferred_size + Vector2(VIEWPORT_MARGIN, VIEWPORT_MARGIN)
	var card_w := minf(preferred_size.x, maxf(320.0, vp.x - VIEWPORT_MARGIN))
	var max_h := minf(preferred_size.y, maxf(220.0, vp.y - VIEWPORT_MARGIN))
	# Fixed horizontal center and fixed top anchor keep header & tab buttons stationary across tab changes.
	var fixed_x := floorf((vp.x - card_w) * 0.5)
	var fixed_y := floorf(maxf(VIEWPORT_MARGIN * 0.5, (vp.y - max_h) * 0.5))
	var style := card.get_theme_stylebox("panel")
	var pad_y := (style.get_margin(SIDE_TOP) + style.get_margin(SIDE_BOTTOM)) if style != null else 16.0
	var sep := float(root_col.get_theme_constant("separation"))
	var chrome_h := 0.0
	var visible_children := 0
	for c in root_col.get_children():
		var ctrl := c as Control
		if ctrl == null or not ctrl.visible:
			continue
		visible_children += 1
		if ctrl != body_scroll:
			chrome_h += ctrl.get_combined_minimum_size().y
	if visible_children > 1:
		chrome_h += sep * float(visible_children - 1)
	var page_h := pages_host.get_combined_minimum_size().y
	if tab_pages.has(active_tab):
		var ap: Control = tab_pages[active_tab]
		page_h = maxf(page_h, ap.get_combined_minimum_size().y)
	var card_h := clampf(ceilf(pad_y + chrome_h + page_h + 4.0), 180.0, max_h)
	card.custom_minimum_size = Vector2(card_w, card_h)
	card.size = Vector2(card_w, card_h)
	card.position = Vector2(fixed_x, fixed_y)

func _notification(what: int) -> void:
	if what == NOTIFICATION_RESIZED and _modal_built:
		_apply_modal_geometry()

func _unhandled_input(event: InputEvent) -> void:
	if visible and _can_close_on_escape() and event is InputEventKey and event.pressed and event.keycode == KEY_ESCAPE:
		close_modal()
		get_viewport().set_input_as_handled()
