extends Node3D

# Only the scientific plot owns wetness and PPFD. Surrounding terrain uses a neutral material.
var reader := SiteTerrainStream.new()
var layout: Dictionary
var plot_cells: Vector2i
var visible_tiles := {}
var required := {}
var failures := {}
var in_flight := false
var terrain_material := StandardMaterial3D.new()
var centre_tile := Vector2i(-2147483647,-2147483647)

func configure(path: String, plot: Dictionary) -> String:
	if plot.is_empty():
		return "Import the matching plot elevations with nature import-terrain first."
	layout = reader.configure(path,plot.columns,plot.rows,plot.width_m,plot.up_m)
	if layout.has("error"):
		return layout.error
	plot_cells = Vector2i(plot.columns,plot.rows)
	terrain_material.albedo_color = Color("#9b9985")
	return ""

func update_window(east_m: float,north_m: float) -> void:
	var size: int = layout.tile_cells
	var centre := Vector2i(floori((east_m/layout.spacing_m+layout.anchor_x)/size),floori((north_m/layout.spacing_m+layout.anchor_y)/size))
	if centre != centre_tile:
		centre_tile = centre
		required.clear()
		# Queue the tile under the eye before its neighbours.
		for offset: Vector2i in [Vector2i.ZERO,Vector2i.LEFT,Vector2i.RIGHT,Vector2i.UP,Vector2i.DOWN,Vector2i(-1,-1),Vector2i(1,1),Vector2i(-1,1),Vector2i(1,-1)]:
			var tile := centre+offset
			if tile.x>=0 and tile.y>=0 and tile.x*size<layout.columns and tile.y*size<layout.rows:
				required[tile] = true
		for tile in visible_tiles.keys():
			if not required.has(tile):
				if visible_tiles[tile] != null:
					visible_tiles[tile].queue_free()
				visible_tiles.erase(tile)
		for tile in failures.keys():
			if not required.has(tile):
				failures.erase(tile)
	var reply := reader.poll_tile()
	if not reply.is_empty():
		in_flight = false
		var id := Vector2i(reply.x,reply.y)
		if required.has(id):
			if reply.has("error"):
				failures[id] = "Terrain tile %s · %s" % [id,reply.error]
			else:
				visible_tiles[id] = draw_tile(reply)
	if not in_flight:
		for tile in required:
			if not visible_tiles.has(tile) and not failures.has(tile):
				in_flight = reader.request_tile(tile.x,tile.y)
				break

func draw_tile(tile: Dictionary) -> MeshInstance3D:
	var surface := SurfaceTool.new()
	surface.begin(Mesh.PRIMITIVE_TRIANGLES)
	var offsets := [Vector2i.ZERO,Vector2i.ONE,Vector2i.RIGHT,Vector2i.ZERO,Vector2i.DOWN,Vector2i.ONE]
	var any := false
	for row in tile.rows:
		for col in tile.columns:
			var ix: int = tile.first_x+col-layout.anchor_x
			var iy: int = tile.first_y+row-layout.anchor_y
			if ix>=0 and ix<plot_cells.x and iy>=0 and iy<plot_cells.y:
				continue
			any = true
			for point: Vector2i in offsets:
				var z: float = tile.up_m[(row+point.y)*(tile.columns+1)+col+point.x]
				surface.add_vertex(Vector3((ix+point.x)*layout.spacing_m,z,-(iy+point.y)*layout.spacing_m))
	if not any:
		return null
	surface.generate_normals()
	var ground := MeshInstance3D.new()
	ground.mesh = surface.commit()
	ground.material_override = terrain_material
	add_child(ground)
	return ground
