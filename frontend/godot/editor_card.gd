extends PanelContainer
## Standardized docked CAD workspace card (Tools drawer & Selection Inspector).
## Locks top-left placement, width, and tab bar button positions across tab switches,
## while adapting height cleanly downward to fit the active content without wasted space.

const TOP_OFFSET := 46.0
const SIDE_MARGIN := 12.0
const CARD_WIDTH := 376.0
const PREFERRED_HEIGHT := 620.0
const BOTTOM_RESERVE := 64.0

var nav := HBoxContainer.new()
var _rule := HSeparator.new()
var scroll := ScrollContainer.new()
var body := VBoxContainer.new()
var docked_right := false
var preferred_width := CARD_WIDTH
var preferred_height := PREFERRED_HEIGHT
var extra_bottom_clearance := 0.0

func setup(right: bool, width_px: float = CARD_WIDTH, height_px: float = PREFERRED_HEIGHT) -> void:
	docked_right = right
	preferred_width = width_px
	preferred_height = height_px
	clip_contents = true

	var column := VBoxContainer.new()
	column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	column.size_flags_vertical = Control.SIZE_EXPAND_FILL
	column.add_theme_constant_override("separation", 6)
	add_child(column)

	nav.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	nav.add_theme_constant_override("separation", 4)
	column.add_child(nav)

	column.add_child(_rule)

	# SCROLL_MODE_SHOW_NEVER on X prevents wide child widgets from propagating minimum width
	# upward and shifting the docked card horizontally when switching tabs.
	scroll.follow_focus = true
	scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_AUTO
	column.add_child(scroll)

	body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	body.add_theme_constant_override("separation", 6)
	body.minimum_size_changed.connect(fit)
	scroll.add_child(body)

	var parent_ctrl := get_parent_control()
	if parent_ctrl != null:
		parent_ctrl.resized.connect(fit)
	visibility_changed.connect(func():
		if visible:
			fit()
	)
	hide()

func reset_scroll() -> void:
	scroll.scroll_vertical = 0
	scroll.scroll_horizontal = 0

func set_bottom_clearance(px: float) -> void:
	var clamped := maxf(0.0, px)
	if not is_equal_approx(extra_bottom_clearance, clamped):
		extra_bottom_clearance = clamped
		if visible:
			fit()

func fit() -> void:
	if not visible:
		return
	var parent_ctrl := get_parent_control()
	if parent_ctrl == null:
		return
	var viewport_size := parent_ctrl.size
	if viewport_size.x <= 0.0 or viewport_size.y <= 0.0:
		return
	var max_w := maxf(240.0, viewport_size.x - SIDE_MARGIN * 2.0)
	var max_h := minf(preferred_height, maxf(180.0, viewport_size.y - TOP_OFFSET - BOTTOM_RESERVE - extra_bottom_clearance))
	var card_w := minf(preferred_width, max_w)
	# Apply fixed width first so autowrapped labels compute their true height for card_w.
	if not is_equal_approx(size.x, card_w):
		custom_minimum_size.x = card_w
		size.x = card_w
	var style := get_theme_stylebox("panel")
	var pad_y := (style.get_margin(SIDE_TOP) + style.get_margin(SIDE_BOTTOM)) if style != null else 18.0
	var chrome_h := nav.get_combined_minimum_size().y + _rule.get_combined_minimum_size().y + 12.0
	var needed_h := ceilf(pad_y + chrome_h + body.get_combined_minimum_size().y + 6.0)
	var card_h := clampf(needed_h, 110.0, max_h)
	custom_minimum_size = Vector2(card_w, card_h)
	size = Vector2(card_w, card_h)
	position = Vector2(
		viewport_size.x - card_w - SIDE_MARGIN if docked_right else SIDE_MARGIN,
		TOP_OFFSET,
	)
