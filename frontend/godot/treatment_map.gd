extends Control
## A north-up sketch snaps treatment to cell centers. Preview exactly those cells.
signal changed
signal selection_changed
signal finish_requested
const CLOSE_RADIUS:=7.0
var grid := Vector2i.ONE
var width_m := 1.0
var plants := PackedVector2Array()
var buildings: Array = []
var landscape_biomass := PackedFloat64Array()
var is_landscape := false
var cells := {}
var vertices := PackedVector2Array()
var outlines: Array[Dictionary] = []
const EditorTheme = preload("res://editor_theme.gd")
const INCLUDED := EditorTheme.AREA_INCLUDED
const EXCLUDED := EditorTheme.AREA_EXCLUDED
const DRAFT := EditorTheme.AREA_DRAFT
var excluding := false:
	set(value):
		if excluding==value:
			return
		excluding=value
		refresh()

func draft_color() -> Color:
	return EXCLUDED if excluding else DRAFT

func refresh() -> void:
	queue_redraw()
	changed.emit()

func add_corner(point: Vector2) -> void:
	if vertices.size()<256:
		vertices.append(point)
		refresh()

func undo_corner() -> void:
	if not vertices.is_empty():
		vertices.remove_at(vertices.size()-1)
		refresh()

func cancel_draft() -> void:
	vertices.clear()
	refresh()

func configure(layout: Dictionary, frame: Dictionary) -> void:
	is_landscape = bool(layout.get("has_cohort_landscape", false))
	if is_landscape:
		grid = Vector2i(int(layout.get("landscape_columns", layout.columns)), int(layout.get("landscape_rows", layout.rows)))
		width_m = float(layout.get("landscape_cell_m", layout.cell_m))
		buildings = []
		plants.clear()
		landscape_biomass = frame.get("landscape_biomass_mol_c", PackedFloat64Array())
	else:
		grid = Vector2i(int(layout.columns), int(layout.rows))
		width_m = float(layout.cell_m)
		buildings = layout.buildings.duplicate()
		buildings.append_array(frame.get("placed_buildings", []))
		landscape_biomass = PackedFloat64Array()
		plants.clear()
		for p in frame.plants:
			plants.append(Vector2(p.east_m, p.north_m) / width_m)
	custom_minimum_size = Vector2(330, 205)
	mouse_default_cursor_shape = Control.CURSOR_CROSS
	focus_mode = Control.FOCUS_ALL
	queue_redraw()

func bounds() -> Rect2:
	var scale_m := minf((size.x-12)/grid.x,(size.y-12)/grid.y)
	var span := Vector2(grid)*scale_m
	return Rect2((size-span)/2,span)

func screen_point(p: Vector2) -> Vector2:
	var box := bounds()
	return box.position+Vector2(p.x,grid.y-p.y)*box.size/Vector2(grid)

func _gui_input(e: InputEvent) -> void:
	if e is InputEventKey and e.pressed and not e.echo:
		match e.keycode:
			KEY_ENTER, KEY_KP_ENTER: finish_requested.emit()
			KEY_BACKSPACE: undo_corner()
			_: return
		accept_event()
	elif e is InputEventMouseButton and e.pressed:
		var box := bounds()
		if e.button_index==MOUSE_BUTTON_LEFT and box.has_point(e.position):
			grab_focus()
			if vertices.size()>=3 and e.position.distance_to(screen_point(vertices[0]))<=CLOSE_RADIUS:
				finish_requested.emit()
				accept_event()
				return
			var pos: Vector2=(e.position-box.position)*Vector2(grid)/box.size
			add_corner(Vector2(pos.x,grid.y-pos.y))
		elif e.button_index==MOUSE_BUTTON_RIGHT:
			undo_corner()
		else:
			return
		accept_event()

func finish_polygon() -> bool:
	if vertices.size()<3 or Geometry2D.triangulate_polygon(vertices).is_empty():
		return false
	# Reject crossings before applying a polygon, including self-touching strokes.
	for i in vertices.size():
		var a := vertices[i]
		var b := vertices[(i+1)%vertices.size()]
		if a.is_equal_approx(b):
			return false
		for j in range(i+2,vertices.size()):
			if i==0 and j==vertices.size()-1:
				continue
			if Geometry2D.segment_intersects_segment(a,b,vertices[j],vertices[(j+1)%vertices.size()])!=null:
				return false
	var region := Rect2(vertices[0],Vector2.ZERO)
	for p in vertices:
		region=region.expand(p)
	for y in range(maxi(0,floori(region.position.y)),mini(grid.y,ceili(region.end.y))):
		for x in range(maxi(0,floori(region.position.x)),mini(grid.x,ceili(region.end.x))):
			if Geometry2D.is_point_in_polygon(Vector2(x+0.5,y+0.5),vertices):
				var id := y*grid.x+x
				if excluding:
					cells.erase(id)
				else:
					cells[id]=true
	outlines.append({"points":vertices.duplicate(),"exclude":excluding})
	vertices.clear()
	selection_changed.emit()
	refresh()
	return true

func saved_outlines() -> Array:
	var saved: Array=[]
	for ring in outlines:
		var points: Array=[]
		for p: Vector2 in ring.points:
			points.append([p.x,p.y])
		saved.append({"points":points,"exclude":ring.exclude})
	return saved

func restore_points(raw: Array) -> PackedVector2Array:
	var points:=PackedVector2Array()
	if raw.size()<3 or raw.size()>256:
		return points
	for pair in raw:
		if not pair is Array or pair.size()!=2:
			return PackedVector2Array()
		for coordinate in pair:
			if typeof(coordinate) not in [TYPE_FLOAT,TYPE_INT] or not is_finite(coordinate):
				return PackedVector2Array()
		var p:=Vector2(pair[0],pair[1])
		if p!=p.clamp(Vector2.ZERO,Vector2(grid)):
			return PackedVector2Array()
		points.append(p)
	return points

func replace_cells(ids: Array, saved: Variant=[]) -> void:
	outlines.clear()
	if saved is Array:
		for ring in saved:
			if ring is Dictionary and ring.get("points") is Array and ring.get("exclude") is bool:
				var points:=restore_points(ring.points)
				if not points.is_empty():
					outlines.append({"points":points,"exclude":ring.exclude})
	cells.clear()
	vertices.clear()
	for id in ids:
		if int(id)>=0 and int(id)<grid.x*grid.y:
			cells[int(id)]=true
	selection_changed.emit()
	refresh()

func sorted_cells() -> Array:
	var result := cells.keys()
	result.sort()
	return result

func _draw() -> void:
	var box := bounds()
	draw_rect(box, EditorTheme.MAP_BG)
	var pixel := box.size / Vector2(grid)
	if is_landscape and landscape_biomass.size() == grid.x * grid.y:
		var hi := 1.0
		for v in landscape_biomass:
			hi = maxf(hi, float(v))
		for id in landscape_biomass.size():
			var frac := clampf(float(landscape_biomass[id]) / hi, 0.0, 1.0)
			if frac > 0.01:
				@warning_ignore("integer_division")
				var r := Rect2(screen_point(Vector2(id % grid.x, id / grid.x + 1)), pixel)
				draw_rect(r, Color(0.24, 0.44, 0.28, 0.14 + 0.46 * frac))
	for id: int in cells:
		@warning_ignore("integer_division")
		draw_rect(Rect2(screen_point(Vector2(id % grid.x, id / grid.x + 1)), pixel), EditorTheme.MAP_CELL_SELECTED)
	if minf(pixel.x, pixel.y) > 7:
		for x in range(1, grid.x):
			draw_line(screen_point(Vector2(x, 0)), screen_point(Vector2(x, grid.y)), EditorTheme.MAP_GRID)
		for y in range(1, grid.y):
			draw_line(screen_point(Vector2(0, y)), screen_point(Vector2(grid.x, y)), EditorTheme.MAP_GRID)
	for b: Dictionary in buildings:
		var shape := PackedVector2Array()
		if b.has("footprint"):
			for p: Vector2 in b.footprint:
				shape.append(screen_point(p / width_m))
		else:
			var a: Vector3 = b.a
			var z: Vector3 = b.b
			for p: Vector2 in [Vector2(a.x, -a.z), Vector2(a.x, -z.z), Vector2(z.x, -z.z), Vector2(z.x, -a.z)]:
				shape.append(screen_point(p / width_m))
		draw_colored_polygon(shape, EditorTheme.MAP_BUILDING)
	for p in plants:
		draw_circle(screen_point(p), 2, EditorTheme.MAP_PLANT_DOT)
	for ring in outlines:
		var boundary := PackedVector2Array()
		for p: Vector2 in ring.points:
			boundary.append(screen_point(p))
		boundary.append(boundary[0])
		draw_polyline(boundary, EXCLUDED if ring.exclude else INCLUDED, 2, true)
	var line := PackedVector2Array()
	for p in vertices:
		line.append(screen_point(p))
		draw_circle(line[-1], 3, Color.WHITE)
	if line.size() > 1:
		draw_polyline(line, draft_color(), 1.5, true)
	if line.size() >= 3:
		draw_dashed_line(line[-1], line[0], EditorTheme.AREA_CLOSE_LINE, 1, 5)
		draw_arc(line[0], CLOSE_RADIUS, 0, TAU, 24, draft_color(), 2, true)
	draw_rect(box, EditorTheme.BORDER_STRONG, false)
