extends RefCounted
## Airy translucent botanical design system for EcoSim Studio.
## Single source of truth for surface tiers, semantic colors, typography,
## button hierarchy, 2D canvas charts, and 3D gizmo colors.

# --- Surface & Elevation Tiers (airy translucent botanical glass) ---
const BG_DEEP := Color("#0c18139e")
const BG_SURFACE := Color("#13241db8")
const BG_DOCK := Color("#12221bac")
const BG_ELEVATED := Color("#152720e8")
const BG_INPUT := Color("#0d1b15a8")
const BG_BTN := Color("#1f382e8c")
const BG_BTN_PILL := Color("#1b312776")
const BG_BTN_GHOST := Color("#182c2348")
const BG_BTN_DISABLED := Color("#17261f38")
const BG_BANNER := Color("#142a21e0")

# --- Borders ---
const BORDER_SUBTLE := Color("#b8d4b03d")
const BORDER_BTN := Color("#b8d4b064")
const BORDER_STRONG := Color("#dcf0c492")

# --- Semantic Accents ---
const ACCENT := Color("#b8deb0")
const ACCENT_FILL := Color("#88b87c66")
const ACCENT_FILL_HOVER := Color("#99c98c84")
const ACCENT_SOFT := Color("#adc9a53d")
const INFO := Color("#89d0ea")
const INFO_FILL := Color("#5aa8c448")
const WARN := Color("#ecc26e")
const WARN_FILL := Color("#c89d4745")
const DANGER := Color("#ea8278")
const DANGER_FILL := Color("#c8574f4c")
const DANGER_FILL_HOVER := Color("#d8635a6c")
const DANGER_BORDER := Color("#ea82788c")

# --- Typography Colors ---
const TEXT_PRIMARY := Color("#f4f6ec")
const TEXT_MUTED := Color("#c7d6c0")
const TEXT_SUBTLE := Color("#9fb39a")
const TEXT_OUTLINE := Color("#0f1e17c8")

# --- Typography Scale (4-step CAD ramp) ---
const FONT_CAPTION := 11
const FONT_META := 12
const FONT_BODY := 13
const FONT_TITLE := 17

# --- Unified 2D Canvas & Timeline Tokens ---
const TIMELINE_TRACK := Color("#8ba394")
const TIMELINE_PLAYHEAD := Color("#bfe4f5")
const TIMELINE_MARKER_ACTIVE := Color("#ecc26e")
const TIMELINE_MARKER_INACTIVE := Color("#a8a293")
const BRANCH_ACTIVE := Color("#b8deb0")
const BRANCH_INACTIVE := Color("#7d9689")
const BRANCH_COLORS: Array[Color] = [
	Color("#72bfe6"), # 0: Baseline (sky slate)
	Color("#83de87"), # 1: Branch 1 (leaf green)
	Color("#ecc26e"), # 2: Branch 2 (warm amber)
	Color("#ef8d7c"), # 3: Branch 3 (terracotta)
	Color("#c69cf2"), # 4: Branch 4 (lavender)
	Color("#66d9be"), # 5: Branch 5 (mint teal)
	Color("#e89ec9"), # 6: Branch 6 (orchid)
	Color("#b8d975"), # 7: Branch 7 (chartreuse)
]

static func branch_color(idx: int) -> Color:
	if idx <= 0:
		return BRANCH_COLORS[0]
	var palette_n := BRANCH_COLORS.size() - 1
	return BRANCH_COLORS[1 + ((idx - 1) % palette_n)]

# --- Unified 2D Area Sketch & 3D Outline Tokens ---
const AREA_INCLUDED := Color("#c7f299")
const AREA_EXCLUDED := Color("#f29177")
const AREA_DRAFT := Color("#f2d58a")
const AREA_CLOSE_LINE := Color("#dfc488")
const MAP_BG := Color("#23362e")
const MAP_GRID := Color("#455c50")
const MAP_CELL_SELECTED := Color("#9ebd6c")
const MAP_BUILDING := Color("#b89c7d")
const MAP_PLANT_DOT := Color("#e6edd2")

# --- Unified 3D Viewport Gizmo Tokens ---
const GIZMO_SELECTION := Color("#cce8a2")
const GIZMO_SIGHTLINE := Color("#66d9b0")
const GIZMO_PRUNE := Color("#ecc26e")
const GIZMO_BUILDING := Color(0.72, 0.88, 0.69, 0.45)
const GIZMO_CELL_MASK := Color(0.92, 0.79, 0.28, 0.48)

static var _cached_tnum: FontVariation


static func surface(
	fill: Color,
	edge: Color,
	pad_x: int,
	radius: int = 6,
	pad_y: int = -1,
) -> StyleBoxFlat:
	var py := pad_x if pad_y < 0 else pad_y
	var box := StyleBoxFlat.new()
	box.bg_color = fill
	box.border_color = edge
	box.set_border_width_all(1 if edge.a > 0.0 else 0)
	box.set_corner_radius_all(radius)
	box.content_margin_left = pad_x
	box.content_margin_right = pad_x
	box.content_margin_top = py
	box.content_margin_bottom = py
	return box


static func dock_surface() -> StyleBoxFlat:
	return surface(BG_DOCK, BORDER_SUBTLE, 6, 6, 4)


static func elevated_surface() -> StyleBoxFlat:
	return surface(BG_ELEVATED, BORDER_STRONG, 10, 8, 8)


static func bar_surface() -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = BG_DOCK
	box.border_color = BORDER_SUBTLE
	box.border_width_bottom = 1
	box.content_margin_left = 10
	box.content_margin_right = 10
	box.content_margin_top = 4
	box.content_margin_bottom = 4
	return box


static func banner_surface() -> StyleBoxFlat:
	return surface(BG_BANNER, BORDER_STRONG, 12, 16, 5)


static func toast_surface(tone: String = "info") -> StyleBoxFlat:
	var box := surface(BG_ELEVATED, BORDER_SUBTLE, 12, 6, 7)
	box.border_width_left = 3
	match tone:
		"success":
			box.border_color = ACCENT
		"warn":
			box.border_color = WARN
		"error":
			box.border_color = DANGER
		_:
			box.border_color = INFO
	return box


static func badge_surface(tone: String = "neutral") -> StyleBoxFlat:
	match tone:
		"accent":
			return surface(ACCENT_FILL, BORDER_STRONG, 6, 4, 2)
		"info":
			return surface(INFO_FILL, Color("#89d0ea77"), 6, 4, 2)
		"warn":
			return surface(WARN_FILL, Color("#ecc26e77"), 6, 4, 2)
		"danger":
			return surface(DANGER_FILL, DANGER_BORDER, 6, 4, 2)
		_:
			return surface(BG_BTN, BORDER_SUBTLE, 6, 4, 2)


static func meter_style(color: Color) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(3)
	return box


static func tnum_font(control: Control) -> FontVariation:
	if _cached_tnum == null:
		_cached_tnum = FontVariation.new()
		_cached_tnum.base_font = control.get_theme_font("font")
		_cached_tnum.opentype_features = {
			TextServerManager.get_primary_interface().name_to_tag("tnum"): 1
		}
	return _cached_tnum


static func apply_tnum(control: Control) -> void:
	control.add_theme_font_override("font", tnum_font(control))


static func style_button(btn: Button, role: String = "secondary") -> void:
	btn.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	var focus_box := surface(Color.TRANSPARENT, BORDER_STRONG, 10, 5, 5)
	btn.add_theme_stylebox_override("focus", focus_box)
	match role:
		"primary":
			btn.add_theme_stylebox_override("normal", surface(ACCENT_FILL, BORDER_STRONG, 12, 5, 5))
			btn.add_theme_stylebox_override("hover", surface(ACCENT_FILL_HOVER, ACCENT, 12, 5, 5))
			btn.add_theme_stylebox_override("pressed", surface(ACCENT_FILL_HOVER, ACCENT, 12, 5, 5))
			btn.add_theme_stylebox_override("hover_pressed", surface(ACCENT_FILL_HOVER, ACCENT, 12, 5, 5))
			btn.add_theme_stylebox_override("disabled", surface(BG_BTN_DISABLED, BORDER_SUBTLE, 12, 5, 5))
			btn.add_theme_color_override("font_color", Color("#f8faee"))
		"danger":
			btn.add_theme_stylebox_override("normal", surface(DANGER_FILL, DANGER_BORDER, 10, 5, 5))
			btn.add_theme_stylebox_override("hover", surface(DANGER_FILL_HOVER, DANGER, 10, 5, 5))
			btn.add_theme_stylebox_override("pressed", surface(DANGER_FILL_HOVER, DANGER, 10, 5, 5))
			btn.add_theme_stylebox_override("hover_pressed", surface(DANGER_FILL_HOVER, DANGER, 10, 5, 5))
			btn.add_theme_stylebox_override("disabled", surface(BG_BTN_DISABLED, BORDER_SUBTLE, 10, 5, 5))
			btn.add_theme_color_override("font_color", Color("#ffdcd8"))
		"pill":
			btn.add_theme_stylebox_override("normal", surface(BG_BTN_PILL, BORDER_SUBTLE, 8, 5, 4))
			btn.add_theme_stylebox_override("hover", surface(ACCENT_SOFT, BORDER_STRONG, 8, 5, 4))
			btn.add_theme_stylebox_override("pressed", surface(ACCENT_FILL, BORDER_STRONG, 8, 5, 4))
			btn.add_theme_stylebox_override("hover_pressed", surface(ACCENT_FILL_HOVER, ACCENT, 8, 5, 4))
			btn.add_theme_stylebox_override("disabled", surface(BG_BTN_DISABLED, Color("#b8d4b01f"), 8, 5, 4))
			btn.add_theme_color_override("font_color", TEXT_PRIMARY)
		"ghost":
			# Subtle icon / disclosure button — visibly framed so it still reads as an interactive button.
			btn.add_theme_stylebox_override("normal", surface(BG_BTN_GHOST, Color("#b8d4b036"), 7, 4, 3))
			btn.add_theme_stylebox_override("hover", surface(ACCENT_SOFT, BORDER_BTN, 7, 4, 3))
			btn.add_theme_stylebox_override("pressed", surface(ACCENT_FILL, BORDER_STRONG, 7, 4, 3))
			btn.add_theme_stylebox_override("hover_pressed", surface(ACCENT_FILL, BORDER_STRONG, 7, 4, 3))
			btn.add_theme_stylebox_override("disabled", surface(Color.TRANSPARENT, Color("#b8d4b018"), 7, 4, 3))
			btn.add_theme_color_override("font_color", TEXT_PRIMARY)
		"chip":
			btn.add_theme_stylebox_override("normal", surface(BG_BTN_PILL, BORDER_BTN, 8, 4, 2))
			btn.add_theme_stylebox_override("hover", surface(ACCENT_SOFT, BORDER_STRONG, 8, 4, 2))
			btn.add_theme_stylebox_override("pressed", surface(ACCENT_FILL, BORDER_STRONG, 8, 4, 2))
			btn.add_theme_stylebox_override("hover_pressed", surface(ACCENT_FILL_HOVER, ACCENT, 8, 4, 2))
			btn.add_theme_stylebox_override("disabled", surface(BG_BTN_DISABLED, Color("#b8d4b01f"), 8, 4, 2))
			btn.add_theme_font_size_override("font_size", FONT_META)
			btn.add_theme_color_override("font_color", TEXT_PRIMARY)
		_:
			btn.add_theme_stylebox_override("normal", surface(BG_BTN, BORDER_BTN, 10, 5, 5))
			btn.add_theme_stylebox_override("hover", surface(ACCENT_SOFT, BORDER_STRONG, 10, 5, 5))
			btn.add_theme_stylebox_override("pressed", surface(ACCENT_FILL, BORDER_STRONG, 10, 5, 5))
			btn.add_theme_stylebox_override("hover_pressed", surface(ACCENT_FILL_HOVER, ACCENT, 10, 5, 5))
			btn.add_theme_stylebox_override("disabled", surface(BG_BTN_DISABLED, BORDER_SUBTLE, 10, 5, 5))
			btn.add_theme_color_override("font_color", TEXT_PRIMARY)


static func create() -> Theme:
	var palette := Theme.new()
	palette.default_font_size = FONT_BODY

	# Buttons (standardized tactile hairline-bordered buttons across the entire app)
	var normal := surface(BG_BTN, BORDER_BTN, 10, 5, 5)
	var disabled := surface(BG_BTN_DISABLED, BORDER_SUBTLE, 10, 5, 5)
	var hover := surface(ACCENT_SOFT, BORDER_STRONG, 10, 5, 5)
	var selected := surface(ACCENT_FILL, BORDER_STRONG, 10, 5, 5)
	var focus := surface(Color.TRANSPARENT, BORDER_STRONG, 10, 5, 5)
	for control in ["Button", "MenuButton", "OptionButton"]:
		palette.set_stylebox("normal", control, normal)
		palette.set_stylebox("disabled", control, disabled)
		palette.set_stylebox("hover", control, hover)
		palette.set_stylebox("pressed", control, selected)
		palette.set_stylebox("hover_pressed", control, selected)
		palette.set_stylebox("focus", control, focus)
		palette.set_color("font_color", control, TEXT_PRIMARY)
		palette.set_color("font_hover_color", control, Color("#ffffff"))
		palette.set_color("font_pressed_color", control, Color("#f8faee"))
		palette.set_color("font_hover_pressed_color", control, Color("#ffffff"))
		palette.set_color("font_disabled_color", control, Color("#c3cfc088"))
		palette.set_constant("outline_size", control, 0)

	# CheckBox / CheckButton
	for toggle in ["CheckBox", "CheckButton"]:
		palette.set_stylebox("normal", toggle, surface(Color.TRANSPARENT, Color.TRANSPARENT, 4, 4, 3))
		palette.set_stylebox("hover", toggle, surface(ACCENT_SOFT, BORDER_SUBTLE, 4, 4, 3))
		palette.set_stylebox("pressed", toggle, surface(Color.TRANSPARENT, Color.TRANSPARENT, 4, 4, 3))
		palette.set_stylebox("hover_pressed", toggle, surface(ACCENT_SOFT, BORDER_SUBTLE, 4, 4, 3))
		palette.set_stylebox("focus", toggle, focus)
		palette.set_color("font_color", toggle, TEXT_PRIMARY)
		palette.set_color("font_hover_color", toggle, Color("#ffffff"))
		palette.set_color("font_pressed_color", toggle, ACCENT)
		palette.set_constant("outline_size", toggle, 0)

	# Panels & Popups
	palette.set_stylebox("panel", "PanelContainer", surface(BG_SURFACE, BORDER_SUBTLE, 10, 7, 9))
	palette.set_stylebox("panel", "PopupMenu", surface(BG_ELEVATED, BORDER_STRONG, 6, 6, 6))
	palette.set_stylebox("hover", "PopupMenu", surface(ACCENT_SOFT, BORDER_SUBTLE, 6, 4, 4))
	var popup_sep := StyleBoxLine.new()
	popup_sep.color = BORDER_SUBTLE
	popup_sep.thickness = 1
	palette.set_stylebox("separator", "PopupMenu", popup_sep)
	palette.set_color("font_color", "PopupMenu", TEXT_PRIMARY)
	palette.set_color("font_hover_color", "PopupMenu", Color("#ffffff"))
	palette.set_color("font_disabled_color", "PopupMenu", Color("#c3cfc077"))
	palette.set_color("font_separator_color", "PopupMenu", TEXT_SUBTLE)
	palette.set_constant("item_start_padding", "PopupMenu", 6)
	palette.set_constant("item_end_padding", "PopupMenu", 8)
	palette.set_constant("v_separation", "PopupMenu", 4)

	# Text Inputs & SpinBox
	palette.set_stylebox("normal", "LineEdit", surface(BG_INPUT, BORDER_SUBTLE, 7, 5, 4))
	palette.set_stylebox("focus", "LineEdit", surface(BG_INPUT, BORDER_STRONG, 7, 5, 4))
	palette.set_stylebox("read_only", "LineEdit", surface(BG_DEEP, Color("#b8d4b022"), 7, 5, 4))
	palette.set_color("font_color", "LineEdit", TEXT_PRIMARY)
	palette.set_color("font_placeholder_color", "LineEdit", Color("#c7d6c080"))
	palette.set_color("caret_color", "LineEdit", ACCENT)
	palette.set_color("selection_color", "LineEdit", ACCENT_FILL)
	palette.set_color("clear_button_color", "LineEdit", TEXT_MUTED)
	palette.set_color("clear_button_color_pressed", "LineEdit", TEXT_PRIMARY)

	# SpinBox buttons
	var spin_up := surface(BG_BTN, BORDER_SUBTLE, 4, 3, 1)
	var spin_hover := surface(ACCENT_SOFT, BORDER_STRONG, 4, 3, 1)
	var spin_press := surface(ACCENT_FILL, BORDER_STRONG, 4, 3, 1)
	for spin_state in ["up_background", "down_background"]:
		palette.set_stylebox(spin_state, "SpinBox", spin_up)
	for spin_state in ["up_background_hovered", "down_background_hovered"]:
		palette.set_stylebox(spin_state, "SpinBox", spin_hover)
	for spin_state in ["up_background_pressed", "down_background_pressed"]:
		palette.set_stylebox(spin_state, "SpinBox", spin_press)
	for spin_state in ["up_background_disabled", "down_background_disabled"]:
		palette.set_stylebox(spin_state, "SpinBox", disabled)

	# ItemList (Stock Picker & Library lists)
	palette.set_stylebox("panel", "ItemList", surface(BG_INPUT, BORDER_SUBTLE, 4, 5, 4))
	palette.set_stylebox("focus", "ItemList", surface(BG_INPUT, BORDER_STRONG, 4, 5, 4))
	palette.set_stylebox("selected", "ItemList", surface(ACCENT_FILL, BORDER_STRONG, 6, 4, 3))
	palette.set_stylebox("selected_focus", "ItemList", surface(ACCENT_FILL, BORDER_STRONG, 6, 4, 3))
	palette.set_stylebox("hovered", "ItemList", surface(ACCENT_SOFT, Color.TRANSPARENT, 6, 4, 3))
	palette.set_stylebox("hovered_selected", "ItemList", surface(ACCENT_FILL_HOVER, BORDER_STRONG, 6, 4, 3))
	palette.set_stylebox("hovered_selected_focus", "ItemList", surface(ACCENT_FILL_HOVER, BORDER_STRONG, 6, 4, 3))
	palette.set_color("font_color", "ItemList", TEXT_PRIMARY)
	palette.set_color("font_hovered_color", "ItemList", Color("#ffffff"))
	palette.set_color("font_selected_color", "ItemList", Color("#ffffff"))
	palette.set_color("font_hovered_selected_color", "ItemList", Color("#ffffff"))
	palette.set_color("guide_color", "ItemList", Color("#b8d4b018"))
	palette.set_constant("v_separation", "ItemList", 3)

	# Slim Translucent ScrollBars
	var scroll_bg := surface(Color("#0c181344"), Color.TRANSPARENT, 2, 4, 2)
	var grabber := surface(Color("#b8d4b044"), Color.TRANSPARENT, 2, 4, 2)
	var grabber_hi := surface(Color("#b8d4b078"), Color.TRANSPARENT, 2, 4, 2)
	var grabber_pr := surface(ACCENT_FILL_HOVER, Color.TRANSPARENT, 2, 4, 2)
	for bar in ["VScrollBar", "HScrollBar"]:
		palette.set_stylebox("scroll", bar, scroll_bg)
		palette.set_stylebox("scroll_focus", bar, scroll_bg)
		palette.set_stylebox("grabber", bar, grabber)
		palette.set_stylebox("grabber_highlight", bar, grabber_hi)
		palette.set_stylebox("grabber_pressed", bar, grabber_pr)

	# Tooltips
	palette.set_stylebox("panel", "TooltipPanel", surface(BG_ELEVATED, BORDER_STRONG, 8, 5, 5))
	palette.set_color("font_color", "TooltipLabel", TEXT_PRIMARY)
	palette.set_color("font_shadow_color", "TooltipLabel", Color.TRANSPARENT)
	palette.set_font_size("font_size", "TooltipLabel", FONT_META)

	# Dialogs & FileDialog (Window / AcceptDialog / ConfirmationDialog / FileDialog)
	var win_panel := surface(BG_ELEVATED, BORDER_STRONG, 12, 8, 10)
	for dlg in ["AcceptDialog", "ConfirmationDialog", "FileDialog"]:
		palette.set_stylebox("panel", dlg, win_panel)
	palette.set_stylebox("embedded_border", "Window", surface(BG_ELEVATED, BORDER_STRONG, 8, 8, 8))
	palette.set_stylebox("embedded_unfocused_border", "Window", surface(BG_SURFACE, BORDER_SUBTLE, 8, 8, 8))
	palette.set_color("title_color", "Window", TEXT_PRIMARY)
	palette.set_constant("title_outline_size", "Window", 0)
	palette.set_color("folder_icon_color", "FileDialog", ACCENT)
	palette.set_color("file_icon_color", "FileDialog", TEXT_MUTED)
	palette.set_color("file_disabled_color", "FileDialog", TEXT_SUBTLE)

	# Tree (used inside FileDialog)
	palette.set_stylebox("panel", "Tree", surface(BG_INPUT, BORDER_SUBTLE, 4, 5, 4))
	palette.set_stylebox("selected", "Tree", surface(ACCENT_FILL, BORDER_STRONG, 4, 4, 2))
	palette.set_stylebox("selected_focus", "Tree", surface(ACCENT_FILL, BORDER_STRONG, 4, 4, 2))
	palette.set_color("font_color", "Tree", TEXT_PRIMARY)
	palette.set_color("font_selected_color", "Tree", Color("#ffffff"))

	# ProgressBar & Separators
	palette.set_stylebox("background", "ProgressBar", meter_style(Color("#0c181388")))
	palette.set_stylebox("fill", "ProgressBar", meter_style(ACCENT))
	var sep := StyleBoxLine.new()
	sep.color = BORDER_SUBTLE
	sep.thickness = 1
	palette.set_stylebox("separator", "HSeparator", sep)
	palette.set_stylebox("separator", "VSeparator", sep)

	# Labels & Containers (crisp glass typography without global outlines)
	palette.set_color("font_color", "Label", TEXT_PRIMARY)
	palette.set_color("font_outline_color", "Label", TEXT_OUTLINE)
	palette.set_constant("outline_size", "Label", 0)
	palette.set_constant("separation", "VBoxContainer", 5)
	palette.set_constant("separation", "HBoxContainer", 5)
	return palette

## Loads res://icon.png cleanly in both exported .pck builds and unimported dev checkouts.
static func load_app_icon(target_px: int = 0) -> Texture2D:
	var img: Image = null
	if ResourceLoader.exists("res://icon.png", "Texture2D"):
		var tex := load("res://icon.png") as Texture2D
		if tex != null:
			if target_px <= 0:
				return tex
			img = tex.get_image()
	if img == null:
		var abs_path := ProjectSettings.globalize_path("res://icon.png")
		if FileAccess.file_exists(abs_path):
			img = Image.load_from_file(abs_path)
	if img == null or img.is_empty():
		return null
	if target_px > 0 and (img.get_width() != target_px or img.get_height() != target_px):
		img = img.duplicate()
		if img.is_compressed():
			img.decompress()
		img.resize(target_px, target_px, Image.INTERPOLATE_LANCZOS)
	else:
		img.generate_mipmaps()
	return ImageTexture.create_from_image(img)
