extends MeshInstance3D
## Drape area boundaries over the same triangles used by the plot and its ground collider.
const Sketch = preload("res://treatment_map.gd")
const EditorTheme = preload("res://editor_theme.gd")
var terrain: Dictionary
var cell_m: float

func configure(layout: Dictionary) -> void:
	terrain = layout.terrain
	var is_ls: bool = bool(layout.get("has_cohort_landscape", false))
	cell_m = float(layout.get("landscape_cell_m", layout.cell_m)) if is_ls else float(layout.cell_m)
	var ink := StandardMaterial3D.new()
	ink.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	ink.vertex_color_use_as_albedo = true
	material_override = ink
	cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF

func ground_point(corner: Vector2) -> Vector3:
	var en:=corner*cell_m
	var height:=0.0
	if not terrain.is_empty():
		var uv: Vector2=en/terrain.width_m
		var x:=clampi(floori(uv.x),0,terrain.columns-1)
		var y:=clampi(floori(uv.y),0,terrain.rows-1)
		var u:=clampf(uv.x-x,0,1)
		var v:=clampf(uv.y-y,0,1)
		var stride: int=terrain.columns+1
		var i:=y*stride+x
		var h: PackedFloat64Array=terrain.up_m
		height=h[i]*(1-maxf(u,v))+h[i+stride+1]*minf(u,v)+h[i+1]*maxf(u-v,0)+h[i+stride]*maxf(v-u,0)
	return Vector3(en.x,height,-en.y)

func add_crossings(cuts: Array[float], a: float, b: float) -> void:
	for line in range(floori(minf(a,b))+1,ceili(maxf(a,b))):
		cuts.append((line-a)/(b-a))

func edge(surface: SurfaceTool, a: Vector2, b: Vector2, color: Color) -> void:
	var cuts: Array[float]=[1.0]
	if not terrain.is_empty():
		var start: Vector2=a*cell_m/terrain.width_m
		var end: Vector2=b*cell_m/terrain.width_m
		add_crossings(cuts,start.x,end.x)
		add_crossings(cuts,start.y,end.y)
		add_crossings(cuts,start.x-start.y,end.x-end.y)
		cuts.sort()
	var lift := Vector3.UP * maxf(0.025, cell_m * 0.004)
	var previous:=ground_point(a)+lift
	surface.set_color(color)
	for t in cuts:
		var next:=ground_point(a.lerp(b,t))+lift
		if next!=previous:
			surface.add_vertex(previous)
			surface.add_vertex(next)
			previous=next

func redraw(sketch: Sketch) -> void:
	mesh=null
	if sketch.outlines.is_empty() and sketch.vertices.is_empty():
		return
	var surface:=SurfaceTool.new()
	surface.begin(Mesh.PRIMITIVE_LINES)
	for ring in sketch.outlines:
		var points: PackedVector2Array=ring.points
		for i in points.size():
			edge(surface,points[i],points[(i+1)%points.size()],Sketch.EXCLUDED if ring.exclude else Sketch.INCLUDED)
	var draft:=sketch.vertices
	var ink:=sketch.draft_color()
	for i in draft.size():
		if i>0:
			edge(surface,draft[i-1],draft[i],ink)
		# The first corner is a larger cross so the closing target is visible.
		var radius:=clampf(cell_m*0.04,0.08,0.6)/cell_m
		if i==0:
			radius*=1.6
		for axis: Vector2 in [Vector2.RIGHT,Vector2.UP]:
			edge(surface,(draft[i]-axis*radius).clamp(Vector2.ZERO,Vector2(sketch.grid)),
				(draft[i]+axis*radius).clamp(Vector2.ZERO,Vector2(sketch.grid)),ink)
	if draft.size()>=3:
		edge(surface,draft[-1],draft[0],EditorTheme.AREA_CLOSE_LINE)
	mesh=surface.commit()
