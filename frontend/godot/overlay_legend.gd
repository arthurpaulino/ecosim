extends PanelContainer
## Floating analytical overlay scale legend anchored cleanly above the bottom dock.
const EditorTheme = preload("res://editor_theme.gd")

var title_label := Label.new()
var bar := Control.new()
var min_label := Label.new()
var max_label := Label.new()
var low_color := Color("#23312e")
var high_color := Color("#71c6e8")

func _init() -> void:
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	custom_minimum_size = Vector2(216, 0)
	var col := VBoxContainer.new()
	col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_theme_constant_override("separation", 4)
	add_child(col)

	title_label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	title_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	title_label.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	col.add_child(title_label)

	bar.mouse_filter = Control.MOUSE_FILTER_IGNORE
	bar.custom_minimum_size = Vector2(196, 10)
	bar.draw.connect(_draw_gradient)
	col.add_child(bar)

	var scale_row := HBoxContainer.new()
	scale_row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_child(scale_row)
	min_label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	min_label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	min_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	min_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	EditorTheme.apply_tnum(min_label)
	scale_row.add_child(min_label)

	max_label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	max_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	max_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	max_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	EditorTheme.apply_tnum(max_label)
	scale_row.add_child(max_label)
	hide()

func update_legend(info: Dictionary) -> void:
	if info.is_empty():
		hide()
		return
	title_label.text = str(info.get("title", "")).to_upper()
	min_label.text = str(info.get("min_label", ""))
	max_label.text = str(info.get("max_label", ""))
	low_color = info.get("low_color", Color("#23312e"))
	high_color = info.get("high_color", Color("#71c6e8"))
	bar.queue_redraw()
	show()

func _draw_gradient() -> void:
	var w := bar.size.x
	var h := bar.size.y
	if w <= 2.0 or h <= 2.0:
		return
	var steps := 32
	var step_w := w / float(steps)
	for i in steps:
		var t := float(i) / float(steps - 1)
		var c := low_color.lerp(high_color, t)
		bar.draw_rect(Rect2(float(i) * step_w, 0.0, step_w + 0.75, h), c)
	bar.draw_rect(Rect2(0.0, 0.0, w, h), EditorTheme.BORDER_SUBTLE, false, 1.0)
