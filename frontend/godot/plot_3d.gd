extends SubViewportContainer

signal camera_orientation_changed(yaw: float, pitch: float, orthographic: bool, is_top: bool)
const EditorTheme = preload("res://editor_theme.gd")
const Specimen = preload("res://specimen.gd")
const WoodySpecimen = preload("res://woody_specimen.gd")
const SurveyedSpecimen = preload("res://surveyed_specimen.gd")
const StandTiles = preload("res://stand_tiles.gd")
const SiteSculptor = preload("res://site_sculptor.gd")
const DETAIL_LIMIT := 16
## Detailed models shown at once. A close study of a small site can raise it.
var detail_limit := DETAIL_LIMIT
# Fraction of the view used to enter detail. A visible incumbent keeps its place
# until a challenger is 25% larger or its own size falls below 0.8% of the view.
const DETAIL_ENTRY_RATIO := 0.01
var detail_entry_ratio := DETAIL_ENTRY_RATIO
const DETAIL_RETENTION := 1.25
var max_detail_distance := INF
const LOD_BLEND_NEAR := 22.0
const LOD_BLEND_FAR := 48.0
var enable_sward := false
const SWARD_FULL_RADIUS := 18.0
const SWARD_MAX_RADIUS := 28.0
const TUFT_MAX_DISTANCE := 30.0
const SHADOW_MAX_DISTANCE := 68.0
var distant: StandTiles
var plant_frame := {}
var selected_plant := -1
var lod_elapsed := 0.0
var specimens := {}
var camera: Camera3D
const ORBIT_FOV := 54.0
const PITCH_MIN := -PI * 0.5
const PITCH_MAX := -0.05
const ORIENT_DAMP_RATE := 16.0
var orthographic := false
var _auto_ortho_from_top := false
var _has_pre_plan_pose := false
var _pre_plan_yaw := 0.65
var _pre_plan_pitch := -0.52
var _orient_animating := false
var _orient_yaw_target := 0.65
var _orient_pitch_target := -0.52
var overlay_mode := "natural"
var last_overlay_legend := {}
var orbit_pivot := Vector3.ZERO
var orbit_distance := 28.0
var orbit_distance_target := 28.0
var orbit_yaw := 0.65
var orbit_pitch := -0.52
var _effective_pitch := -0.52
var _effective_distance := 28.0
var _base_shadow_max_distance := 90.0
var _zoom_animating := false
const ZOOM_DAMP_RATE := 13.0
var _dragging_orbit := false
var _dragging_pan := false
var sightline_visual: MeshInstance3D
var prune_preview: MeshInstance3D
var ground_cell_outline: MeshInstance3D
var ground_cell_fill: MeshInstance3D
var ground_highlight_cell := -1
var boundary_fence: MeshInstance3D
var sculpt_brush_ring: MeshInstance3D
var active_cell_mask := PackedByteArray()
var is_cohort_landscape := false
var landscape_canopy_deck: MeshInstance3D
var landscape_tier0_chunks: Array = []
var landscape_tier1_broadleaf: MultiMeshInstance3D
var landscape_tier1_araucaria: MultiMeshInstance3D
var landscape_tier1_pioneer: MultiMeshInstance3D
var landscape_tier1_handoff_broadleaf: MultiMeshInstance3D
var landscape_tier1_handoff_araucaria: MultiMeshInstance3D
var landscape_tier1_handoff_pioneer: MultiMeshInstance3D
var landscape_shadow_broadleaf: MultiMeshInstance3D
var landscape_shadow_araucaria: MultiMeshInstance3D
var landscape_shadow_pioneer: MultiMeshInstance3D
var landscape_tier0_mat: StandardMaterial3D
var landscape_tier0_fade_mat: StandardMaterial3D
var landscape_deck_mat: StandardMaterial3D
var landscape_deck_fade_mat: StandardMaterial3D
var landscape_tier1_mat: StandardMaterial3D
var landscape_tier1_handoff_mat: StandardMaterial3D
var canopy_deck_albedo_tex: ImageTexture
var canopy_deck_normal_tex: ImageTexture
var landscape_guild_meshes: Dictionary = {}
var landscape_tree_meshes: Dictionary = {}
var landscape_species_guilds: Array[String] = []
var landscape_species_colors: Array[Color] = []
var landscape_specimens: Dictionary = {}
var _last_site_handoff_ids: Dictionary = {}
var _landscape_lod_anchor := Vector3(INF, INF, INF)
var _landscape_lod_forward := Vector3.ZERO
var _landscape_terrain_built := false
var _landscape_tier0_dirty := true
var _landscape_bounds := AABB()
var user_shadows_enabled := true
var _sculpt_preview_active := false
var _sculpt_soil_classes := PackedInt32Array()
var _sculpt_composition_preview := false
var _sculpt_live_landscape: Dictionary = {}
var _terrain_preview_active := false
@export var pan_speed := 7.5
var base_pan_speed := 7.5
@export var mouse_sensitivity := 0.003
var invert_y := false
var layout_leaf_profiles: Dictionary = {}
var has_crown_grid := false
var soil_layer_count := 1
var site_soil_texture := ""
var landscape_soil_meta: Array = []
var sky_env := Environment.new()
var sky_mat := ProceduralSkyMaterial.new()
var ground_detail_tex: ImageTexture
var floor_litter_albedo_tex: ImageTexture
var floor_litter_normal_tex: ImageTexture
var sand_mineral_albedo_tex: ImageTexture
var sand_mineral_normal_tex: ImageTexture
var ground_natural_shader: Shader
var contact_shadow_tex: ImageTexture
var basal_tuft_mesh: ArrayMesh
var fern_rosette_mesh: ArrayMesh
var fallen_log_mesh: ArrayMesh
var sward_patch_mesh: ArrayMesh
var ground_shadows: MultiMeshInstance3D
var ground_tufts: MultiMeshInstance3D
var landscape_ferns: MultiMeshInstance3D
var landscape_floor_logs: MultiMeshInstance3D
var grass_sward: MultiMeshInstance3D
var terrain_grid := {}
var field_rows := 0
var field_cell_m := 1.0
var static_exclusions: Array = []
var placed_exclusions: Array = []
var sward_anchor := Vector3(INF, INF, INF)
var sward_forward := Vector3.ZERO
var detail_anchor := Vector3(INF, INF, INF)
var detail_forward := Vector3.ZERO

var sun: DirectionalLight3D
# Textures use the solver's south-to-north row order on both the mesh and the map.
const FIELD_TILE_EDGE := 128
class FieldPatch:
	var rect: Rect2i
	var image: Image
	var texture: ImageTexture
	var prop_image: Image
	var prop_texture: ImageTexture
	var surface: MeshInstance3D
	var overlay: StandardMaterial3D
	var material := StandardMaterial3D.new()
	var natural_material: ShaderMaterial

	func _init(bounds: Rect2i) -> void:
		rect = bounds
		image = Image.create_empty(rect.size.x,rect.size.y,false,Image.FORMAT_RGBA8)
		texture = ImageTexture.create_from_image(image)
		prop_image = Image.create_empty(rect.size.x,rect.size.y,false,Image.FORMAT_RGBA8)
		prop_image.fill(Color(0.18, 0.45, 0.25, 0.50))
		prop_texture = ImageTexture.create_from_image(prop_image)
		material.albedo_texture = texture
		material.texture_repeat = false
		material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		material.roughness = 0.94

	func use_natural_shader(
		shader: Shader,
		litter_tex: ImageTexture,
		normal_tex: ImageTexture,
		sand_tex: ImageTexture,
		sand_normal_tex: ImageTexture,
		is_forest_floor: bool,
	) -> void:
		if natural_material == null:
			natural_material = ShaderMaterial.new()
			natural_material.shader = shader
			natural_material.set_shader_parameter("cell_tex", texture)
			natural_material.set_shader_parameter("soil_prop_tex", prop_texture)
			natural_material.set_shader_parameter("litter_tex", litter_tex)
			natural_material.set_shader_parameter("litter_normal_tex", normal_tex)
			natural_material.set_shader_parameter("sand_tex", sand_tex)
			natural_material.set_shader_parameter("sand_normal_tex", sand_normal_tex)
		natural_material.set_shader_parameter("is_forest", 1.0 if is_forest_floor else 0.0)
		if surface != null and surface.material_override != natural_material:
			surface.material_override = natural_material

	func use_flat_overlay() -> void:
		if surface != null and surface.material_override != material:
			surface.material_override = material

var field_patches: Array[FieldPatch] = []
var field_columns: int
var terrain_center_up := 0.0
var terrain_relief := 0.0
var rain: MultiMeshInstance3D
# Presentation distances and speed for streaks, independent of the water budget.
const RAIN_HEIGHT:=5.0
const RAIN_FALL_SPEED:=4.5
var rain_distance:=0.0
var animate_rain:=false
var static_buildings: Node3D
var static_building_specs: Array = []
var orig_terrain_heights := PackedFloat64Array()
var layout_wall := PackedVector2Array()
var layout_wall_height := 0.0
var placed_buildings: Node3D
var placed_shapes: Array = []
var extent := Vector2.ZERO

func make_pickable(mesh: MeshInstance3D, ground := false) -> void:
	var body := StaticBody3D.new()
	var shape := CollisionShape3D.new()
	shape.shape = mesh.mesh.create_trimesh_shape()
	body.set_meta("ground", ground)
	body.collision_layer = 3 if ground else 1
	mesh.add_child(body)
	body.add_child(shape)

func aim(pick_plants := true, screen_point := Vector2.INF, ground_only := false) -> Dictionary:
	var pixel := camera.get_viewport().get_visible_rect().size*0.5
	if screen_point!=Vector2.INF:
		var local := get_global_transform_with_canvas().affine_inverse()*screen_point
		if not Rect2(Vector2.ZERO,size).has_point(local):
			return {}
		pixel=local*camera.get_viewport().get_visible_rect().size/size
	var origin := camera.project_ray_origin(pixel)
	var direction := camera.project_ray_normal(pixel)
	var query := PhysicsRayQueryParameters3D.create(origin,origin+direction*camera.far)
	query.hit_back_faces=true
	if ground_only:
		query.collision_mask = 2
	var hit := camera.get_world_3d().direct_space_state.intersect_ray(query)
	var max_distance := camera.far if hit.is_empty() else origin.distance_to(hit.position)
	var best := max_distance
	var target := {}
	for p: Dictionary in (plant_frame.get("plants",[]) if pick_plants else []):
		if p.has("crown_survey") and SurveyedSpecimen.has_foliage(p) and not p.has("woody_profile"):
			# Use the same ellipsoid and site axes as the close and distant crowns.
			var pose := SurveyedSpecimen.pose_for(p, true)
			pose.origin += Vector3(p.position)
			var local := pose.affine_inverse()
			var intersections := Geometry3D.segment_intersects_sphere(local * origin,
				local * (origin + direction * best), Vector3.ZERO, 0.5)
			if not intersections.is_empty():
				best = origin.distance_to(pose * intersections[0])
				target = {"kind":"plant", "id":p.id, "east":p.east_m, "north":p.north_m}
		var height := maxf(p.height_m,0.05)
		var center: Vector3=p.position+Vector3.UP*height*0.52
		var along := (center-origin).dot(direction)
		if along<=0 or along>best:
			continue
		var nearest := origin+direction*along
		var dx := Vector2(nearest.x-center.x,nearest.z-center.z).length()
		if dx<=maxf(0.12,height*0.24) and absf(nearest.y-center.y)<=height*0.52:
			target={"kind":"plant","id":p.id,"east":p.east_m,"north":p.north_m}
			best=along
	if not target.is_empty():
		return target
	if hit.is_empty():
		return {}
	var point: Vector3=hit.position
	if hit.collider.get_meta("ground",false) and Rect2(Vector2.ZERO,extent).has_point(Vector2(point.x,-point.z)):
		return {"kind":"ground","east":point.x,"north":-point.z,"point":point}
	return {"kind":"structure","point":point}

func box(dimensions: Vector3, position_m: Vector3, material: StandardMaterial3D, parent: Node3D = null) -> void:
	var mesh := BoxMesh.new()
	mesh.size = dimensions
	var instance := MeshInstance3D.new()
	instance.mesh = mesh
	instance.material_override = material
	instance.position = position_m
	instance.set_meta("surface_role", "building")
	(parent if parent != null else $View).add_child(instance)
	make_pickable(instance)

func add_building_prism(building: Dictionary, material: StandardMaterial3D, parent: Node3D = null) -> void:
	var footprint: PackedVector2Array = building.footprint
	var bottom := PackedVector3Array()
	var top := PackedVector3Array()
	for point in footprint:
		bottom.append(Vector3(point.x, building.base_up_m, -point.y))
		top.append(Vector3(point.x, building.top_up_m, -point.y))
	var surface := SurfaceTool.new()
	surface.begin(Mesh.PRIMITIVE_TRIANGLES)
	surface.set_smooth_group(-1)
	for i in range(1, top.size() - 1):
		for vertex in [top[0], top[i+1], top[i], bottom[0], bottom[i], bottom[i+1]]:
			surface.add_vertex(vertex)
	for i in top.size():
		var j := (i+1) % top.size()
		for vertex in [bottom[i], top[i], top[j], bottom[i], top[j], bottom[j]]:
			surface.add_vertex(vertex)
	surface.generate_normals()
	var instance := MeshInstance3D.new()
	instance.mesh = surface.commit()
	instance.material_override = material
	instance.set_meta("surface_role", "building")
	(parent if parent!=null else $View).add_child(instance)
	make_pickable(instance)

func clear_scene() -> void:
	for child in $View.get_children():
		$View.remove_child(child)
		if not child.get_meta("persistent_overlay", false):
			child.queue_free()
	field_patches.clear()
	specimens.clear()
	placed_shapes.clear()
	plant_frame = {}
	selected_plant = -1
	orthographic = false
	_auto_ortho_from_top = false
	_has_pre_plan_pose = false
	_orient_animating = false
	_zoom_animating = false
	sightline_visual = null
	prune_preview = null
	ground_cell_outline = null
	ground_cell_fill = null
	ground_highlight_cell = -1
	boundary_fence = null
	sculpt_brush_ring = null
	active_cell_mask = PackedByteArray()
	is_cohort_landscape = false
	layout_leaf_profiles.clear()
	has_crown_grid = false
	soil_layer_count = 1
	site_soil_texture = ""
	landscape_soil_meta = []
	landscape_canopy_deck = null
	landscape_tier0_chunks.clear()
	landscape_tier1_broadleaf = null
	landscape_tier1_araucaria = null
	landscape_tier1_pioneer = null
	landscape_tier1_handoff_broadleaf = null
	landscape_tier1_handoff_araucaria = null
	landscape_tier1_handoff_pioneer = null
	landscape_shadow_broadleaf = null
	landscape_shadow_araucaria = null
	landscape_shadow_pioneer = null
	landscape_tier0_mat = null
	landscape_tier0_fade_mat = null
	landscape_deck_mat = null
	landscape_deck_fade_mat = null
	landscape_tier1_mat = null
	landscape_tier1_handoff_mat = null
	landscape_species_guilds.clear()
	landscape_species_colors.clear()
	landscape_specimens.clear()
	_last_site_handoff_ids.clear()
	_landscape_lod_anchor = Vector3(INF, INF, INF)
	_landscape_lod_forward = Vector3.ZERO
	_landscape_terrain_built = false
	_landscape_tier0_dirty = true
	_landscape_bounds = AABB()
	_sculpt_preview_active = false
	_sculpt_soil_classes = PackedInt32Array()
	_sculpt_composition_preview = false
	_sculpt_live_landscape = {}
	_terrain_preview_active = false
	orbit_yaw = 0.65
	orbit_pitch = -0.52
	static_buildings = null
	static_building_specs.clear()
	orig_terrain_heights = PackedFloat64Array()
	layout_wall = PackedVector2Array()
	layout_wall_height = 0.0
	placed_buildings = null
	ground_shadows = null
	ground_tufts = null
	landscape_ferns = null
	landscape_floor_logs = null
	grass_sward = null
	terrain_grid = {}
	static_exclusions.clear()
	placed_exclusions.clear()
	sward_anchor = Vector3(INF, INF, INF)
	sward_forward = Vector3.ZERO
	detail_anchor = Vector3(INF, INF, INF)
	detail_forward = Vector3.ZERO
	distant = null
	rain = null
	sun = null
	camera = null

func _make_ground_detail_texture() -> ImageTexture:
	var n := 256
	var img := Image.create_empty(n, n, false, Image.FORMAT_RGBA8)
	for y in n:
		for x in n:
			var h1 := fposmod(sin(float(x) * 12.9898 + float(y) * 78.233) * 43758.5453, 1.0)
			var h2 := sin(float(x) * 0.24) * cos(float(y) * 0.24) * 0.5 + 0.5
			var h3 := sin(float(x + y) * 0.09) * 0.5 + 0.5
			var v := clampf(0.89 + 0.07 * h1 + 0.04 * h2 + 0.03 * h3, 0.86, 1.0)
			img.set_pixel(x, y, Color(v, minf(1.0, v * 1.01), v * 0.985, 1.0))
	return ImageTexture.create_from_image(img)

func _ensure_canopy_deck_textures() -> void:
	if canopy_deck_albedo_tex != null and canopy_deck_normal_tex != null:
		return
	var n := 128
	var inv_n := 1.0 / float(n)
	# Seamless toroidal canopy heightfield made of overlapping rounded tree crowns.
	var crowns: Array = []
	for k in 44:
		var fk := float(k)
		var cx := fposmod(sin(fk * 12.9898 + 1.3) * 43758.5453, 1.0)
		var cy := fposmod(sin(fk * 78.233 + 2.7) * 28461.7131, 1.0)
		var rad := lerpf(0.085, 0.165, fposmod(sin(fk * 37.719 + 0.5) * 19231.7, 1.0))
		var peak := lerpf(0.68, 1.0, fposmod(sin(fk * 19.31 + 4.1) * 31991.1, 1.0))
		crowns.append([cx, cy, rad, peak])
	var heights := PackedFloat32Array()
	heights.resize(n * n)
	for y in n:
		var v := (float(y) + 0.5) * inv_n
		for x in n:
			var u := (float(x) + 0.5) * inv_n
			var h_max := 0.0
			for cr in crowns:
				var dx: float = absf(u - float(cr[0]))
				if dx > 0.5:
					dx = 1.0 - dx
				var dy: float = absf(v - float(cr[1]))
				if dy > 0.5:
					dy = 1.0 - dy
				var r: float = float(cr[2])
				var d2 := dx * dx + dy * dy
				var r2 := r * r
				if d2 < r2:
					var dome := sqrt(maxf(0.0, 1.0 - d2 / r2)) * float(cr[3])
					if dome > h_max:
						h_max = dome
			var micro := 0.06 * sin(u * TAU * 8.0 + v * TAU * 5.0) * cos(v * TAU * 7.0 - u * TAU * 4.0)
			heights[y * n + x] = clampf(h_max + micro, 0.0, 1.0)
	var alb := Image.create_empty(n, n, true, Image.FORMAT_RGBA8)
	var nrm := Image.create_empty(n, n, true, Image.FORMAT_RGBA8)
	var bump_strength := 2.6
	for y in n:
		var ym := (y + n - 1) % n
		var yp := (y + 1) % n
		for x in n:
			var xm := (x + n - 1) % n
			var xp := (x + 1) % n
			var h := heights[y * n + x]
			var lum := lerpf(0.66, 1.08, h)
			var warm := lerpf(0.95, 1.04, h)
			alb.set_pixel(x, y, Color(clampf(lum * warm * 0.98, 0.0, 1.0), clampf(lum * 1.02, 0.0, 1.0), clampf(lum * 0.92, 0.0, 1.0), 1.0))
			var dhx := (heights[y * n + xp] - heights[y * n + xm]) * bump_strength
			var dhy := (heights[yp * n + x] - heights[ym * n + x]) * bump_strength
			var nv := Vector3(-dhx, -dhy, 1.0).normalized()
			nrm.set_pixel(x, y, Color(nv.x * 0.5 + 0.5, nv.y * 0.5 + 0.5, nv.z * 0.5 + 0.5, 1.0))
	alb.generate_mipmaps()
	nrm.generate_mipmaps()
	canopy_deck_albedo_tex = ImageTexture.create_from_image(alb)
	canopy_deck_normal_tex = ImageTexture.create_from_image(nrm)

func _ensure_forest_floor_assets() -> void:
	if floor_litter_albedo_tex == null or floor_litter_normal_tex == null:
		var n := 128
		var inv_n := 1.0 / float(n)
		# Periodic organic forest-floor heightfield: humus clods + overlapping fallen leaves + fine twigs.
		var leaves: Array = []
		for k in 96:
			var fk := float(k)
			var cx := fposmod(sin(fk * 12.9898 + 0.7) * 43758.5453, 1.0)
			var cy := fposmod(sin(fk * 78.233 + 1.9) * 28461.7131, 1.0)
			var rx := lerpf(0.026, 0.064, fposmod(sin(fk * 37.719 + 3.1) * 19231.7, 1.0))
			var ry := rx * lerpf(0.45, 0.78, fposmod(sin(fk * 53.17 + 0.4) * 24117.3, 1.0))
			var ang := fposmod(fk * 2.3999632, TAU)
			var tone := fposmod(sin(fk * 19.31 + 2.2) * 31991.1, 1.0)
			leaves.append([cx, cy, rx, ry, cos(ang), sin(ang), tone])
		var hfield := PackedFloat32Array()
		hfield.resize(n * n)
		var alb := Image.create_empty(n, n, true, Image.FORMAT_RGBA8)
		for y in n:
			var v := (float(y) + 0.5) * inv_n
			for x in n:
				var u := (float(x) + 0.5) * inv_n
				# Multi-frequency soil mound & humus base undulation (toroidally periodic).
				var mound := 0.44 \
					+ 0.14 * sin(u * TAU * 2.0 + v * TAU * 1.0) * cos(v * TAU * 2.0 - u * TAU * 1.0) \
					+ 0.10 * sin(u * TAU * 5.0 - v * TAU * 3.0) \
					+ 0.07 * cos(u * TAU * 9.0 + v * TAU * 7.0)
				var grain := (fposmod(sin(float(x) * 12.9898 + float(y) * 78.233) * 43758.5453, 1.0) - 0.5) * 0.10
				var base_h := clampf(mound + grain, 0.08, 0.82)
				# Humus & damp soil base modulation centered near neutral-warm ~0.88 so cell biology tints cleanly.
				var cr := clampf(0.84 + (base_h - 0.45) * 0.36, 0.56, 1.0)
				var cg := clampf(0.82 + (base_h - 0.45) * 0.34, 0.54, 1.0)
				var cb := clampf(0.76 + (base_h - 0.45) * 0.28, 0.48, 0.96)
				var leaf_h := base_h
				for lf in leaves:
					var dx: float = u - float(lf[0])
					if dx > 0.5:
						dx -= 1.0
					elif dx < -0.5:
						dx += 1.0
					var dy: float = v - float(lf[1])
					if dy > 0.5:
						dy -= 1.0
					elif dy < -0.5:
						dy += 1.0
					var lx := (dx * float(lf[4]) + dy * float(lf[5])) / float(lf[2])
					var ly := (-dx * float(lf[5]) + dy * float(lf[4])) / float(lf[3])
					var d2 := lx * lx + ly * ly
					if d2 < 1.0:
						var edge := sqrt(1.0 - d2)
						var lh := clampf(0.62 + edge * 0.36, 0.0, 1.0)
						if lh >= leaf_h:
							leaf_h = lh
							var t: float = float(lf[6])
							if t < 0.35:
								# Warm chestnut / sienna fallen leaf
								cr = lerpf(cr, 1.00, 0.62 * edge)
								cg = lerpf(cg, 0.85, 0.62 * edge)
								cb = lerpf(cb, 0.66, 0.62 * edge)
							elif t < 0.72:
								# Golden ochre / dry leaf litter
								cr = lerpf(cr, 1.00, 0.58 * edge)
								cg = lerpf(cg, 0.92, 0.58 * edge)
								cb = lerpf(cb, 0.72, 0.58 * edge)
							else:
								# Damp mossy / dark humus patch
								cr = lerpf(cr, 0.72, 0.55 * edge)
								cg = lerpf(cg, 0.84, 0.55 * edge)
								cb = lerpf(cb, 0.62, 0.55 * edge)
				hfield[y * n + x] = leaf_h
				alb.set_pixel(x, y, Color(clampf(cr, 0.0, 1.0), clampf(cg, 0.0, 1.0), clampf(cb, 0.0, 1.0), 1.0))
		var nrm := Image.create_empty(n, n, true, Image.FORMAT_RGBA8)
		var bump_k := 2.4
		for y in n:
			var ym := (y + n - 1) % n
			var yp := (y + 1) % n
			for x in n:
				var xm := (x + n - 1) % n
				var xp := (x + 1) % n
				var dhx := (hfield[y * n + xp] - hfield[y * n + xm]) * bump_k
				var dhy := (hfield[yp * n + x] - hfield[ym * n + x]) * bump_k
				var nv := Vector3(-dhx, -dhy, 1.0).normalized()
				var cav := clampf(hfield[y * n + x], 0.0, 1.0)
				nrm.set_pixel(x, y, Color(nv.x * 0.5 + 0.5, nv.y * 0.5 + 0.5, cav, 1.0))
		alb.generate_mipmaps()
		nrm.generate_mipmaps()
		floor_litter_albedo_tex = ImageTexture.create_from_image(alb)
		floor_litter_normal_tex = ImageTexture.create_from_image(nrm)

	if sand_mineral_albedo_tex == null or sand_mineral_normal_tex == null:
		var sn := 128
		var inv_sn := 1.0 / float(sn)
		var sh := PackedFloat32Array()
		sh.resize(sn * sn)
		var salb := Image.create_empty(sn, sn, true, Image.FORMAT_RGBA8)
		for y in sn:
			var v := (float(y) + 0.5) * inv_sn
			for x in sn:
				var u := (float(x) + 0.5) * inv_sn
				# Periodic wind-rippled quartz sand + fine mineral grain speckling.
				var warp := 0.24 * sin(v * TAU * 2.0 + u * TAU * 1.0) + 0.10 * cos(v * TAU * 4.0 - u * TAU * 2.0)
				var ripple := 0.50 + 0.24 * sin((u * 6.0 + warp) * TAU) + 0.09 * sin((u * 12.0 - v * 2.0 + warp * 1.4) * TAU)
				var grain1 := fposmod(sin(float(x) * 12.9898 + float(y) * 78.233) * 43758.5453, 1.0)
				var grain2 := fposmod(sin(float(x) * 39.346 + float(y) * 11.135) * 24634.6345, 1.0)
				var micro := (grain1 - 0.5) * 0.14 + (grain2 - 0.5) * 0.08
				var h := clampf(ripple + micro, 0.05, 0.96)
				sh[y * sn + x] = h
				# Neutral-warm mineral brightness modulation (centered near ~0.94 so pale sand stays crisp).
				var bright := 0.89 + (h - 0.50) * 0.24
				var sparkle := 0.04 if grain1 > 0.93 else (-0.035 if grain2 < 0.08 else 0.0)
				var cr := clampf(bright + sparkle + 0.015, 0.65, 1.0)
				var cg := clampf(bright + sparkle, 0.62, 1.0)
				var cb := clampf(bright + sparkle - 0.03, 0.56, 0.97)
				salb.set_pixel(x, y, Color(cr, cg, cb, 1.0))
		var snrm := Image.create_empty(sn, sn, true, Image.FORMAT_RGBA8)
		var sbump := 1.65
		for y in sn:
			var ym := (y + sn - 1) % sn
			var yp := (y + 1) % sn
			for x in sn:
				var xm := (x + sn - 1) % sn
				var xp := (x + 1) % sn
				var dhx := (sh[y * sn + xp] - sh[y * sn + xm]) * sbump
				var dhy := (sh[yp * sn + x] - sh[ym * sn + x]) * sbump
				var nv := Vector3(-dhx, -dhy, 1.0).normalized()
				var cav := clampf(sh[y * sn + x], 0.0, 1.0)
				snrm.set_pixel(x, y, Color(nv.x * 0.5 + 0.5, nv.y * 0.5 + 0.5, cav, 1.0))
		salb.generate_mipmaps()
		snrm.generate_mipmaps()
		sand_mineral_albedo_tex = ImageTexture.create_from_image(salb)
		sand_mineral_normal_tex = ImageTexture.create_from_image(snrm)

	if ground_natural_shader == null:
		ground_natural_shader = Shader.new()
		ground_natural_shader.code = """
shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_lambert_wrap, specular_schlick_ggx;

uniform sampler2D cell_tex : source_color, filter_linear, repeat_disable;
uniform sampler2D soil_prop_tex : hint_default_white, filter_linear, repeat_disable;
uniform sampler2D litter_tex : source_color, filter_linear_mipmap, repeat_enable;
uniform sampler2D litter_normal_tex : hint_default_white, filter_linear_mipmap, repeat_enable;
uniform sampler2D sand_tex : source_color, filter_linear_mipmap, repeat_enable;
uniform sampler2D sand_normal_tex : hint_default_white, filter_linear_mipmap, repeat_enable;
uniform float is_forest = 1.0;

varying vec3 v_world_pos;
varying vec3 v_world_nrm;

void vertex() {
	v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	v_world_nrm = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
}

void fragment() {
	vec3 macro_col = texture(cell_tex, UV).rgb;
	vec4 sp = texture(soil_prop_tex, UV);
	float sand_w = sp.r;
	float humus_w = sp.g;
	float litter_w = sp.b;
	float wet_w = sp.a;
	float cam_dist = length(CAMERA_POSITION_WORLD - v_world_pos);
	vec2 wp = v_world_pos.xz;

	// Broad organic & mineral ground variation across hills and clearings.
	float macro_var = 0.5
		+ 0.28 * sin(wp.x * 0.017 + wp.y * 0.013) * cos(wp.y * 0.019 - wp.x * 0.011)
		+ 0.22 * sin(wp.x * 0.053 - wp.y * 0.047);

	// True 3D camera-distance multi-scale world-space detail blending (zero UV stretching).
	float far_w = smoothstep(1400.0, 260.0, cam_dist);
	float mid_w = smoothstep(320.0, 48.0, cam_dist);
	float close_w = smoothstep(68.0, 10.0, cam_dist);

	// Blend between wind-rippled quartz sand grain and humus/leaf-litter clod textures per cell.
	float sand_surface = clamp(sand_w * (1.0 - 0.72 * litter_w) * (1.0 - 0.65 * humus_w), 0.0, 1.0);

	vec3 lit_far = mix(texture(litter_tex, wp / 54.0).rgb, texture(sand_tex, wp / 44.0).rgb, sand_surface);
	vec3 lit_mid = mix(texture(litter_tex, wp / 13.5).rgb, texture(sand_tex, wp / 11.0).rgb, sand_surface);
	vec3 lit_close = mix(texture(litter_tex, wp / 2.6).rgb, texture(sand_tex, wp / 2.1).rgb, sand_surface);

	vec3 n_mid_raw = mix(texture(litter_normal_tex, wp / 13.5).rgb, texture(sand_normal_tex, wp / 11.0).rgb, sand_surface);
	vec3 n_close_raw = mix(texture(litter_normal_tex, wp / 2.6).rgb, texture(sand_normal_tex, wp / 2.1).rgb, sand_surface);

	float var_amp = mix(0.12, 0.06, sand_surface);
	vec3 col = macro_col * mix(1.0 - var_amp, 1.0 + var_amp, macro_var);
	if (is_forest > 0.5 && sand_surface < 0.75) {
		// Organic humus / fallen-litter / mossy floor drift variation in wooded stands (suppressed on bare sand).
		vec3 humus_warm = vec3(0.32, 0.21, 0.12);
		vec3 moss_cool = vec3(0.16, 0.22, 0.11);
		float org_mix = (1.0 - sand_surface) * clamp(0.25 + 0.75 * litter_w, 0.0, 1.0);
		col = mix(col, mix(humus_warm, moss_cool, smoothstep(0.30, 0.74, macro_var)), 0.22 * far_w * org_mix);
	}

	// Steep slope mineral & weathered rock exposure on sharp hillsides.
	float slope = 1.0 - clamp(v_world_nrm.y, 0.0, 1.0);
	float steep_w = smoothstep(0.08, 0.34, slope);
	vec3 slope_earth = mix(
		mix(vec3(0.36, 0.24, 0.15), vec3(0.28, 0.24, 0.20), macro_var),
		mix(vec3(0.68, 0.58, 0.42), vec3(0.54, 0.46, 0.35), macro_var),
		sand_surface
	);
	col = mix(col, slope_earth, steep_w * 0.55);

	// Distance-staged leaf-litter, humus crumb, or quartz sand grain contrast.
	vec3 detail_mul = vec3(1.0);
	float gain_scale = mix(1.0, 0.78, sand_surface);
	detail_mul = mix(detail_mul, lit_far * mix(1.14, 1.06, sand_surface), far_w * 0.36 * gain_scale);
	detail_mul = mix(detail_mul, detail_mul * (lit_mid * mix(1.18, 1.07, sand_surface)), mid_w * 0.56 * gain_scale);
	detail_mul = mix(detail_mul, detail_mul * (lit_close * mix(1.20, 1.08, sand_surface)), close_w * 0.66 * gain_scale);
	col *= clamp(detail_mul, vec3(0.46), vec3(1.42));

	// Close-range micro-cavity AO and moisture- & humus-driven soil roughness.
	float cav_lo = mix(0.80, 0.89, sand_surface);
	float cavity = mix(1.0, mix(cav_lo, 1.06, n_close_raw.b), close_w);
	ALBEDO = clamp(col * cavity, vec3(0.02), vec3(0.95));
	float dry_rough = mix(0.93, 0.96, sand_surface);
	float wet_rough = mix(0.70, 0.80, sand_surface);
	float base_rough = mix(dry_rough, wet_rough, wet_w);
	ROUGHNESS = clamp(mix(base_rough, base_rough - 0.10, (1.0 - n_close_raw.b) * close_w * (0.45 + 0.45 * humus_w)), 0.64, 0.97);
	SPECULAR = mix(0.09, 0.16, wet_w * (0.4 + 0.6 * humus_w));

	// World-space multi-scale normal relief strengthening progressively with camera proximity.
	float nrm_strength = mix(1.0, 0.62, sand_surface);
	vec2 dn_mid = (n_mid_raw.rg * 2.0 - 1.0) * (0.44 * mid_w * nrm_strength);
	vec2 dn_close = (n_close_raw.rg * 2.0 - 1.0) * (0.64 * close_w * mix(1.0, 0.78, sand_surface));
	vec2 dn = dn_mid + dn_close;
	vec3 wn = normalize(v_world_nrm + vec3(dn.x, 0.0, dn.y));
	NORMAL = normalize((VIEW_MATRIX * vec4(wn, 0.0)).xyz);
}
"""

func _make_fern_rosette_mesh() -> ArrayMesh:
	# 7-frond arching rainforest fern rosette (~42 tris) matching the trees' botanical craft.
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	var c_base := Color("#2a4d22")
	var c_mid := Color("#467a31")
	var c_tip := Color("#65983e")
	var fronds := 7
	for i in fronds:
		var ang := float(i) * TAU / float(fronds) + 0.18 * float(i % 2)
		var along := Vector3(cos(ang), 0.0, sin(ang))
		var across := Vector3(-along.z, 0.0, along.x)
		var len_f := lerpf(0.72, 1.04, float((i * 3 + 1) % 5) / 4.0)
		var arch_h := lerpf(0.32, 0.54, float((i * 2 + 1) % 4) / 3.0)
		var w0 := 0.055 * len_f
		var w1 := 0.165 * len_f
		var w2 := 0.115 * len_f
		var p0 := along * 0.04 + Vector3.UP * 0.02
		var p1 := along * (0.38 * len_f) + Vector3.UP * (arch_h * 0.88)
		var p2 := along * (0.74 * len_f) + Vector3.UP * (arch_h * 0.96)
		var p3 := along * len_f + Vector3.UP * (arch_h * 0.56)
		var n0 := Vector3.UP
		var n1 := (Vector3.UP * 0.85 + along * 0.35).normalized()
		var n2 := (Vector3.UP * 0.72 + along * 0.55).normalized()
		var v0l := p0 - across * w0
		var v0r := p0 + across * w0
		var v1l := p1 - across * w1
		var v1r := p1 + across * w1
		var v2l := p2 - across * w2
		var v2r := p2 + across * w2
		for tri in [
			[[v0l, n0, c_base], [v1r, n1, c_mid], [v1l, n1, c_mid]],
			[[v0l, n0, c_base], [v0r, n0, c_base], [v1r, n1, c_mid]],
			[[v1l, n1, c_mid], [v2r, n2, c_mid.lightened(0.08)], [v2l, n2, c_mid.lightened(0.08)]],
			[[v1l, n1, c_mid], [v1r, n1, c_mid], [v2r, n2, c_mid.lightened(0.08)]],
			[[v2l, n2, c_mid.lightened(0.08)], [v2r, n2, c_mid.lightened(0.08)], [p3, n2, c_tip]],
		]:
			for pt in tri:
				surf.set_normal(pt[1])
				surf.set_color(pt[2])
				surf.add_vertex(pt[0])
	return surf.commit()

func _make_fallen_log_mesh() -> ArrayMesh:
	# Weathered mossy deadwood log (~30 tris, unit length along X, seated cleanly on terrain slope).
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	var sides := 5
	var r0 := 0.085
	var r1 := 0.062
	var c_bark_dark := Color("#3a2a1d")
	var c_bark_mid := Color("#533d2b")
	var c_moss := Color("#4b6130")
	var x0 := -0.5
	var x1 := 0.5
	for i in sides:
		var a0 := float(i) * TAU / float(sides)
		var a1 := float(i + 1) * TAU / float(sides)
		var d0 := Vector3(0.0, sin(a0), cos(a0))
		var d1 := Vector3(0.0, sin(a1), cos(a1))
		var col0 := c_moss if d0.y > 0.52 else (c_bark_dark if d0.y < -0.2 else c_bark_mid)
		var col1 := c_moss if d1.y > 0.52 else (c_bark_dark if d1.y < -0.2 else c_bark_mid)
		var p00 := Vector3(x0, r0 * 0.72, 0.0) + d0 * r0
		var p01 := Vector3(x0, r0 * 0.72, 0.0) + d1 * r0
		var p10 := Vector3(x1, r1 * 0.72, 0.0) + d0 * r1
		var p11 := Vector3(x1, r1 * 0.72, 0.0) + d1 * r1
		for pt in [[p00, d0, col0], [p11, d1, col1], [p01, d1, col1], [p00, d0, col0], [p10, d0, col0], [p11, d1, col1]]:
			surf.set_normal(pt[1])
			surf.set_color(pt[2])
			surf.add_vertex(pt[0])
		# End caps
		var cap0 := Vector3(x0, r0 * 0.72, 0.0)
		var cap1 := Vector3(x1, r1 * 0.72, 0.0)
		for pt in [[cap0, Vector3.LEFT, c_bark_dark], [p01, Vector3.LEFT, c_bark_dark], [p00, Vector3.LEFT, c_bark_dark]]:
			surf.set_normal(pt[1])
			surf.set_color(pt[2])
			surf.add_vertex(pt[0])
		for pt in [[cap1, Vector3.RIGHT, c_bark_dark], [p10, Vector3.RIGHT, c_bark_dark], [p11, Vector3.RIGHT, c_bark_dark]]:
			surf.set_normal(pt[1])
			surf.set_color(pt[2])
			surf.add_vertex(pt[0])
	return surf.commit()

func _make_contact_shadow_texture() -> ImageTexture:
	var n := 64
	var img := Image.create_empty(n, n, false, Image.FORMAT_RGBA8)
	for y in n:
		for x in n:
			var u := (float(x) + 0.5) / float(n) * 2.0 - 1.0
			var v := (float(y) + 0.5) / float(n) * 2.0 - 1.0
			var r := sqrt(u * u + v * v)
			var falloff := exp(-r * r * 4.2) * smoothstep(1.0, 0.28, r)
			var alpha := clampf(falloff * 0.52, 0.0, 0.52)
			img.set_pixel(x, y, Color(0.08, 0.11, 0.06, alpha))
	return ImageTexture.create_from_image(img)

func _make_basal_tuft_mesh() -> ArrayMesh:
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	# Five tapered grass/sedge blades radiating from the root collar.
	for i in 5:
		var az := float(i) * 2.3999632 + 0.35
		var dir := Vector3(cos(az), 0.0, sin(az))
		var side := Vector3(-dir.z, 0.0, dir.x)
		var base_r := 0.02 + 0.03 * fposmod(float(i) * 0.618, 1.0)
		var h := 0.12 + 0.09 * fposmod(float(i) * 0.43 + 0.17, 1.0)
		var reach := 0.08 + 0.06 * fposmod(float(i) * 0.71, 1.0)
		var w := 0.022
		var p0 := dir * base_r - side * w
		var p1 := dir * base_r + side * w
		var pm := dir * (base_r + reach * 0.55) + Vector3.UP * (h * 0.68)
		var pt := dir * (base_r + reach) + Vector3.UP * h
		var c_root := Color("#364a28")
		var c_mid := Color("#546e38")
		var c_tip := Color("#6f8a4c")
		var verts: Array[Vector3] = [p0, p1, pm, p0, pm, pt, pm, p1, pt]
		var cols: Array[Color] = [c_root, c_root, c_mid, c_root, c_mid, c_tip, c_mid, c_root, c_tip]
		for k in verts.size():
			surf.set_color(cols[k])
			surf.add_vertex(verts[k])
	# Three small fallen-leaf litter chips resting near the soil surface.
	var litter_colors: Array[Color] = [Color("#7c6340"), Color("#8c7048"), Color("#6b5638")]
	for j in 3:
		var az := float(j) * TAU / 3.0 + 0.9
		var c := Vector3(cos(az) * 0.09, 0.018, sin(az) * 0.09)
		var d := Vector3(cos(az + 0.7), 0.08, sin(az + 0.7)).normalized() * 0.065
		var s := Vector3(-d.z, 0.0, d.x).normalized() * 0.036
		var col := litter_colors[j]
		for v: Vector3 in [c - d, c + s, c + d, c - d, c + d, c - s]:
			surf.set_color(col)
			surf.add_vertex(v)
	surf.generate_normals()
	return surf.commit()

func _make_sward_patch_mesh() -> ArrayMesh:
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	# Fine-bladed turf sub-patch normalized to 1.0 m vertical height so Y-scale = exact plant.height_m.
	for i in 24:
		var fi := float(i)
		var az := fi * 2.3999632 + 0.17
		var u := fposmod(fi * 0.6180339 + 0.09, 1.0)
		var rad := 0.56 * sqrt(u)
		var base_pos := Vector3(cos(az) * rad, 0.0, sin(az) * rad)
		var lean_az := az + sin(fi * 3.7) * 1.35
		var dir := Vector3(cos(lean_az), 0.0, sin(lean_az))
		var side := Vector3(-dir.z, 0.0, dir.x)
		var h := 0.78 + 0.42 * fposmod(fi * 0.43 + 0.29, 1.0)
		var reach := 0.06 + 0.09 * fposmod(fi * 0.71 + 0.07, 1.0)
		var w := 0.0065
		var p0 := base_pos - side * w
		var p1 := base_pos + side * w
		var pm := base_pos + dir * (reach * 0.52) + Vector3.UP * (h * 0.64)
		var pt := base_pos + dir * reach + Vector3.UP * h
		var v_warm := fposmod(sin(fi * 17.3 + 0.9) * 43758.5453, 1.0)
		var v_lum := fposmod(sin(fi * 31.1 + 2.3) * 28461.71, 1.0)
		var lum := lerpf(0.90, 1.10, v_lum)
		var r_s := lerpf(0.94, 1.07, v_warm)
		var g_s := lerpf(0.96, 1.05, v_lum)
		var b_s := lerpf(0.90, 1.03, 1.0 - v_warm)
		# Neutral AO + micro-variation; MultiMesh instance color supplies exact simulated physiology color.
		var c_root := Color(0.56 * r_s * lum, 0.58 * g_s * lum, 0.48 * b_s * lum, 1.0)
		var c_mid := Color(0.86 * r_s * lum, 0.88 * g_s * lum, 0.80 * b_s * lum, 1.0)
		var c_tip := Color(1.06 * r_s * lum, 1.07 * g_s * lum, 0.95 * b_s * lum, 1.0)
		var verts: Array[Vector3] = [p0, p1, pm, p0, pm, pt, pm, p1, pt]
		var cols: Array[Color] = [c_root, c_root, c_mid, c_root, c_mid, c_tip, c_mid, c_root, c_tip]
		for k in verts.size():
			surf.set_color(cols[k])
			surf.add_vertex(verts[k])
	surf.generate_normals()
	return surf.commit()

func _terrain_height_at(east_m: float, north_m: float) -> float:
	if terrain_grid.is_empty():
		return 0.0
	var cols: int = terrain_grid.columns
	var rows: int = terrain_grid.rows
	var w: float = terrain_grid.width_m
	var heights: PackedFloat64Array = terrain_grid.up_m
	var fx := clampf(east_m / w, 0.0, float(cols))
	var fy := clampf(north_m / w, 0.0, float(rows))
	var cx := clampi(floori(fx), 0, cols - 1)
	var cy := clampi(floori(fy), 0, rows - 1)
	var tx := clampf(fx - float(cx), 0.0, 1.0)
	var ty := clampf(fy - float(cy), 0.0, 1.0)
	var stride := cols + 1
	var h00: float = heights[cy * stride + cx]
	var h10: float = heights[cy * stride + cx + 1]
	var h01: float = heights[(cy + 1) * stride + cx]
	var h11: float = heights[(cy + 1) * stride + cx + 1]
	# Match the exact (0,0)-(1,1) triangle diagonal of _build_terrain_mesh and Rust Terrain::tile_height.
	if tx >= ty:
		return (1.0 - tx) * h00 + (tx - ty) * h10 + ty * h11
	return (1.0 - ty) * h00 + (ty - tx) * h01 + tx * h11

func _point_in_building(east_m: float, north_m: float) -> bool:
	var pt := Vector2(east_m, north_m)
	for excl in static_exclusions:
		if excl is Rect2:
			if excl.has_point(pt):
				return true
		elif excl is PackedVector2Array:
			if Geometry2D.is_point_in_polygon(pt, excl):
				return true
	for excl in placed_exclusions:
		if excl is Rect2:
			if excl.has_point(pt):
				return true
		elif excl is PackedVector2Array:
			if Geometry2D.is_point_in_polygon(pt, excl):
				return true
	return false

func _terrain_normal_at(east_m: float, north_m: float) -> Vector3:
	if terrain_grid.is_empty():
		return Vector3.UP
	var cols: int = terrain_grid.columns
	var rows: int = terrain_grid.rows
	var w: float = terrain_grid.width_m
	var heights: PackedFloat64Array = terrain_grid.up_m
	var fx := clampf(east_m / w, 0.0, float(cols))
	var fy := clampf(north_m / w, 0.0, float(rows))
	var cx := clampi(floori(fx), 0, cols - 1)
	var cy := clampi(floori(fy), 0, rows - 1)
	var tx := clampf(fx - float(cx), 0.0, 1.0)
	var ty := clampf(fy - float(cy), 0.0, 1.0)
	var stride := cols + 1
	var h00: float = heights[cy * stride + cx]
	var h10: float = heights[cy * stride + cx + 1]
	var h01: float = heights[(cy + 1) * stride + cx]
	var h11: float = heights[(cy + 1) * stride + cx + 1]
	var dh_de: float = (h10 - h00) / w if tx >= ty else (h11 - h01) / w
	var dh_dn: float = (h11 - h10) / w if tx >= ty else (h01 - h00) / w
	return Vector3(-dh_de, 1.0, dh_dn).normalized()

func _add_faceted_prism(surf: SurfaceTool, center: Vector3, r_bot: float, r_top: float, y0: float, y1: float, sides: int, c_bot: Color, c_top: Color, angle_off := 0.0) -> void:
	for i in sides:
		var a0 := angle_off + float(i) * TAU / float(sides)
		var a1 := angle_off + float(i + 1) * TAU / float(sides)
		var d0 := Vector3(cos(a0), 0.0, sin(a0))
		var d1 := Vector3(cos(a1), 0.0, sin(a1))
		var b0 := Vector3(center.x, y0, center.z) + d0 * r_bot
		var b1 := Vector3(center.x, y0, center.z) + d1 * r_bot
		var t0 := Vector3(center.x, y1, center.z) + d0 * r_top
		var t1 := Vector3(center.x, y1, center.z) + d1 * r_top
		if r_top > 0.0005:
			var side_v: Array[Vector3] = [b0, b1, t1, b0, t1, t0]
			var side_c: Array[Color] = [c_bot, c_bot, c_top, c_bot, c_top, c_top]
			for k in side_v.size():
				surf.set_color(side_c[k])
				surf.add_vertex(side_v[k])
			# Crisp flat top cap
			var top_ctr := Vector3(center.x, y1 + r_top * 0.14, center.z)
			for v: Vector3 in [t0, t1, top_ctr]:
				surf.set_color(c_top)
				surf.add_vertex(v)
		else:
			var apex := Vector3(center.x, y1, center.z)
			var cone_v: Array[Vector3] = [b0, b1, apex]
			var cone_c: Array[Color] = [c_bot, c_bot, c_top]
			for k in 3:
				surf.set_color(cone_c[k])
				surf.add_vertex(cone_v[k])

func _camera_frustum_planes() -> Array[Plane]:
	if camera == null or not camera.is_inside_tree():
		return []
	var vp := camera.get_viewport()
	if vp == null:
		return []
	var vp_size := vp.get_visible_rect().size
	if vp_size.x <= 0.0 or vp_size.y <= 0.0:
		return []
	return camera.get_frustum()

static func _sphere_in_frustum(planes: Array[Plane], center: Vector3, radius: float) -> bool:
	for plane in planes:
		if plane.distance_to(center) > radius:
			return false
	return true

static func _point_to_aabb_distance(p: Vector3, box: AABB) -> float:
	var closest := Vector3(
		clampf(p.x, box.position.x, box.end.x),
		clampf(p.y, box.position.y, box.end.y),
		clampf(p.z, box.position.z, box.end.z),
	)
	return p.distance_to(closest)

func _add_rounded_crown_dome(
	surf: SurfaceTool,
	center: Vector3,
	r_bot: float,
	r_mid: float,
	y_bot: float,
	y_mid: float,
	y_top: float,
	sides: int,
	c_bot: Color,
	c_mid: Color,
	c_top: Color,
	angle_off := 0.0,
) -> void:
	# Smooth-shaded rounded 2-band dome (sides*3 tris, e.g. 5 sides = 15 tris): soft organic canopy silhouette.
	var apex := Vector3(center.x, y_top, center.z)
	for i in sides:
		var a0 := angle_off + float(i) * TAU / float(sides)
		var a1 := angle_off + float(i + 1) * TAU / float(sides)
		var d0 := Vector3(cos(a0), 0.0, sin(a0))
		var d1 := Vector3(cos(a1), 0.0, sin(a1))
		var b0 := Vector3(center.x, y_bot, center.z) + d0 * r_bot
		var b1 := Vector3(center.x, y_bot, center.z) + d1 * r_bot
		var m0 := Vector3(center.x, y_mid, center.z) + d0 * r_mid
		var m1 := Vector3(center.x, y_mid, center.z) + d1 * r_mid
		var nb0 := (d0 + Vector3(0.0, -0.15, 0.0)).normalized()
		var nb1 := (d1 + Vector3(0.0, -0.15, 0.0)).normalized()
		var nm0 := (d0 * 0.85 + Vector3(0.0, 0.52, 0.0)).normalized()
		var nm1 := (d1 * 0.85 + Vector3(0.0, 0.52, 0.0)).normalized()
		for pt in [[b0, nb0, c_bot], [b1, nb1, c_bot], [m1, nm1, c_mid], [b0, nb0, c_bot], [m1, nm1, c_mid], [m0, nm0, c_mid]]:
			surf.set_normal(pt[1])
			surf.set_color(pt[2])
			surf.add_vertex(pt[0])
		for pt in [[m0, nm0, c_mid], [m1, nm1, c_mid], [apex, Vector3.UP, c_top]]:
			surf.set_normal(pt[1])
			surf.set_color(pt[2])
			surf.add_vertex(pt[0])

func _make_landscape_guild_mesh(guild: String) -> ArrayMesh:
	# Smooth-shaded rounded billowing multi-lobe emergent canopy cluster (~60-85 tris per instance).
	# Soft rounded domes with deep-to-sunlit AO shading look organic from aerial and mid distances.
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	var offsets: Array[Vector2] = [
		Vector2(0.0, 0.0),
		Vector2(0.34, 0.18),
		Vector2(-0.32, 0.20),
		Vector2(0.06, -0.34),
	]
	for i in offsets.size():
		var fi := float(i)
		var seed_v := fi * 19.7 + (11.0 if guild == "araucaria" else (29.0 if guild == "pioneer" else 3.0))
		var ctr := Vector3(offsets[i].x, 0.0, offsets[i].y)
		var is_main := i == 0
		var h_var := lerpf(0.96, 1.08, fposmod(sin(seed_v * 3.17) * 19231.7, 1.0)) if is_main else lerpf(0.72, 0.94, fposmod(sin(seed_v * 3.17) * 19231.7, 1.0))
		var r_var := lerpf(1.12, 1.26, fposmod(sin(seed_v * 5.71) * 28117.3, 1.0)) if is_main else lerpf(0.92, 1.14, fposmod(sin(seed_v * 5.71) * 28117.3, 1.0))
		var ang := fposmod(seed_v * 2.3999632, TAU)
		var lum := lerpf(0.84, 1.14, fposmod(sin(seed_v * 7.13) * 14173.9, 1.0))
		var warm := lerpf(0.94, 1.06, fposmod(sin(seed_v * 11.31) * 31991.1, 1.0))
		var c_deep := Color(0.36 * lum * warm, 0.44 * lum, 0.32 * lum, 1.0)
		var c_mid := Color(0.76 * lum * warm, 0.85 * lum, 0.70 * lum, 1.0)
		var c_top := Color(1.04 * lum * warm, 1.10 * lum, 0.94 * lum, 1.0)

		match guild:
			"araucaria":
				if i < 2:
					# Iconic flat-topped Araucaria emergent crown rising over surrounding broadleafs.
					var h := 1.08 * h_var
					var r := 0.35 * r_var
					_add_rounded_crown_dome(surf, ctr, r * 0.42, r * 1.10, -0.38, h * 0.84, h * 0.98, 5, c_deep, c_mid, c_top, ang)
				else:
					var h := 0.82 * h_var
					var r := 0.34 * r_var
					_add_rounded_crown_dome(surf, ctr, r * 0.86, r * 1.05, -0.42, h * 0.62, h * 0.96, 5, c_deep, c_mid, c_top, ang)
			"pioneer":
				var h := 0.90 * h_var
				var r := 0.34 * r_var
				_add_rounded_crown_dome(surf, ctr, r * 0.92, r * 0.98, -0.42, h * 0.56, h * 0.98, 5, c_deep, c_mid, c_top, ang)
			_:
				var h := 0.96 * h_var
				var r := 0.37 * r_var
				_add_rounded_crown_dome(surf, ctr, r * 0.88, r * 1.08, -0.44, h * 0.64, h * 0.98, 5, c_deep, c_mid, c_top, ang)
	return surf.commit()

func _make_landscape_tree_mesh(guild: String) -> ArrayMesh:
	# Tier 1 individual tree mesh (height 1.0, crown radius ~0.38-0.44) matching Specimen silhouettes
	# so mid-zoom batched MultiMesh trees transition seamlessly into full-detail Tier 2 Specimens.
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	surf.set_smooth_group(-1)
	var c_bark_lo := Color(0.24, 0.18, 0.13, 1.0)
	var c_bark_hi := Color(0.36, 0.27, 0.19, 1.0)
	var c_deep := Color(0.42, 0.48, 0.38, 1.0)
	var c_mid := Color(0.80, 0.86, 0.76, 1.0)
	var c_top := Color(1.06, 1.10, 0.98, 1.0)
	match guild:
		"araucaria":
			# Tall clear bole + upturned candelabra scaffold + flat-topped umbrella tiers.
			_add_faceted_prism(surf, Vector3.ZERO, 0.050, 0.022, 0.0, 0.88, 5, c_bark_lo, c_bark_hi, 0.2)
			for k in 6:
				var az := float(k) * TAU / 6.0 + 0.2
				var tip := Vector3(cos(az) * 0.34, 0.0, sin(az) * 0.34)
				_add_faceted_prism(surf, tip * 0.55, 0.018, 0.012, 0.68, 0.78, 4, c_bark_lo, c_bark_hi, az)
				_add_faceted_prism(surf, tip, 0.10, 0.145, 0.74, 0.86, 5, c_deep, c_mid, az + 0.4)
			_add_faceted_prism(surf, Vector3.ZERO, 0.20, 0.36, 0.76, 0.89, 7, c_deep, c_mid, 0.1)
			_add_faceted_prism(surf, Vector3.ZERO, 0.36, 0.43, 0.87, 0.99, 7, c_mid, c_top, 0.45)
		"pioneer":
			# Slender pale trunk + staggered open spreading foliage tiers.
			_add_faceted_prism(surf, Vector3.ZERO, 0.044, 0.018, 0.0, 0.68, 5, c_bark_lo * 1.15, c_bark_hi * 1.15, 0.1)
			for k in 4:
				var az := float(k) * TAU / 4.0 + 0.4
				var c := Vector3(cos(az) * 0.18, 0.0, sin(az) * 0.18)
				var y0 := 0.40 + 0.08 * float(k % 2)
				_add_faceted_prism(surf, c, 0.24, 0.15, y0, y0 + 0.28, 5, c_deep, c_mid, az)
			_add_faceted_prism(surf, Vector3.ZERO, 0.30, 0.18, 0.64, 0.96, 6, c_mid, c_top, 0.3)
		_:
			# Broadleaf tropical/subtropical hardwood: flared trunk + asymmetrical billowing canopy.
			_add_faceted_prism(surf, Vector3.ZERO, 0.064, 0.026, 0.0, 0.58, 5, c_bark_lo, c_bark_hi, 0.15)
			for k in 5:
				var az := float(k) * 2.3999632 + 0.35
				var dist := 0.16 + 0.05 * float(k % 2)
				var c := Vector3(cos(az) * dist, 0.0, sin(az) * dist)
				var y0 := 0.38 + 0.07 * float(k % 3)
				var y1 := y0 + 0.36
				_add_faceted_prism(surf, c, 0.21, 0.25, y0, lerpf(y0, y1, 0.58), 6, c_deep, c_mid, az)
				_add_faceted_prism(surf, c, 0.24, 0.11, lerpf(y0, y1, 0.54), y1, 6, c_mid, c_top, az + 0.35)
			_add_faceted_prism(surf, Vector3(0.03, 0.0, -0.02), 0.26, 0.14, 0.68, 1.00, 6, c_mid, c_top, 0.6)
	surf.generate_normals()
	return surf.commit()

func setup(layout: Dictionary) -> void:
	if camera != null:
		clear_scene()
	static_buildings = Node3D.new()
	$View.add_child(static_buildings)
	placed_buildings=Node3D.new()
	$View.add_child(placed_buildings)
	distant = StandTiles.new()
	$View.add_child(distant)
	is_cohort_landscape = bool(layout.get("has_cohort_landscape", false))
	layout_leaf_profiles = layout.get("leaf_profiles", {})
	has_crown_grid = bool(layout.get("has_crown_grid", false))
	site_soil_texture = str(layout.get("soil_texture", "")).strip_edges().to_lower()
	landscape_soil_meta = layout.get("landscape_soil_classes", [])
	var layer_bottoms: PackedFloat64Array = layout.get("layer_bottoms_m", PackedFloat64Array())
	soil_layer_count = maxi(1, layer_bottoms.size())
	if not is_valid_overlay_mode(overlay_mode):
		overlay_mode = "natural"
	active_cell_mask = layout.get("active_cell_mask", PackedByteArray())
	var cols: int = int(layout.get("landscape_columns", layout.columns)) if is_cohort_landscape else int(layout.columns)
	var rows: int = int(layout.get("landscape_rows", layout.rows)) if is_cohort_landscape else int(layout.rows)
	var size_m: float = float(layout.get("landscape_cell_m", layout.cell_m)) if is_cohort_landscape else float(layout.cell_m)
	extent = Vector2(cols, rows) * size_m
	field_columns = cols
	field_rows = rows
	field_cell_m = size_m
	static_exclusions.clear()
	placed_exclusions.clear()
	static_building_specs.clear()
	if layout.terrain.is_empty():
		orig_terrain_heights = PackedFloat64Array()
		terrain_relief = 0.0
		terrain_center_up = 0.0
		for row in range(0, rows, FIELD_TILE_EDGE):
			for col in range(0, cols, FIELD_TILE_EDGE):
				var bounds := Rect2i(col, row, mini(FIELD_TILE_EDGE, cols - col), mini(FIELD_TILE_EDGE, rows - row))
				setup_flat_patch(bounds, size_m)
	else:
		orig_terrain_heights = layout.terrain.up_m.duplicate()
		setup_terrain(layout)
		if is_cohort_landscape:
			_landscape_terrain_built = true
	for building in layout.buildings:
		if building.has("footprint"):
			var fp: PackedVector2Array = building.footprint
			var orig_r := SiteSculptor.footprint_elevation_range(orig_terrain_heights, cols, rows, size_m, fp)
			static_building_specs.append({
				"kind": "prism",
				"footprint": fp,
				"orig_base": float(building.get("base_up_m", 0.0)),
				"orig_top": float(building.get("top_up_m", 3.0)),
				"orig_range": orig_r,
			})
		else:
			var a: Vector3 = building.a
			var b: Vector3 = building.b
			var min_e := minf(a.x, b.x)
			var max_e := maxf(a.x, b.x)
			var min_n := minf(-a.z, -b.z)
			var max_n := maxf(-a.z, -b.z)
			var fp := Rect2(min_e, min_n, max_e - min_e, max_n - min_n)
			var orig_r := SiteSculptor.footprint_elevation_range(orig_terrain_heights, cols, rows, size_m, fp)
			static_building_specs.append({
				"kind": "box",
				"rect": fp,
				"orig_base": minf(a.y, b.y),
				"orig_top": maxf(a.y, b.y),
				"orig_range": orig_r,
			})
	layout_wall = layout.wall
	layout_wall_height = float(layout.wall_height)
	_rebuild_static_buildings(orig_terrain_heights)
	sun = DirectionalLight3D.new()
	sun.shadow_enabled = true
	sun.shadow_bias = 0.08
	sun.shadow_normal_bias = 2.0
	sun.shadow_blur = 1.6
	sun.shadow_opacity = 0.56
	sun.directional_shadow_mode = DirectionalLight3D.SHADOW_PARALLEL_4_SPLITS
	sun.directional_shadow_blend_splits = true
	# Fixed cascade extent per scene prevents shadow splits from swimming/flickering while zooming.
	_base_shadow_max_distance = 360.0 if is_cohort_landscape else maxf(90.0, maxf(extent.x, extent.y) * 2.2)
	sun.directional_shadow_max_distance = _base_shadow_max_distance
	$View.add_child(sun)
	var sky := Sky.new()
	sky_mat.sky_top_color = Color("#4c82b8")
	sky_mat.sky_horizon_color = Color("#c6dce6")
	sky_mat.sky_curve = 0.14
	sky_mat.ground_bottom_color = Color("#4b5642")
	sky_mat.ground_horizon_color = Color("#8f9a82")
	sky_mat.ground_curve = 0.05
	sky_mat.sun_angle_max = 18.0
	sky_mat.sun_curve = 0.12
	sky.sky_material = sky_mat
	var environment := sky_env
	environment.background_mode = Environment.BG_SKY
	environment.sky = sky
	environment.background_color = Color("#b6d3dd")
	environment.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	environment.ambient_light_sky_contribution = 0.85
	environment.ambient_light_color = Color("#b8c9d4")
	environment.ambient_light_energy = 0.62
	environment.tonemap_mode = Environment.TONE_MAPPER_FILMIC
	environment.tonemap_exposure = 1.0
	environment.tonemap_white = 4.0
	environment.fog_enabled = true
	environment.fog_light_color = Color("#c6dce6")
	environment.fog_light_energy = 0.72
	environment.fog_density = 0.0016
	environment.fog_aerial_perspective = 0.55
	environment.fog_sky_affect = 0.12
	var world := WorldEnvironment.new()
	world.environment = environment
	$View.add_child(world)
	if ground_detail_tex == null:
		ground_detail_tex = _make_ground_detail_texture()
	_ensure_forest_floor_assets()
	camera = Camera3D.new()
	camera.projection = Camera3D.PROJECTION_PERSPECTIVE
	camera.fov = ORBIT_FOV
	var span := maxf(maxf(extent.x,extent.y),terrain_relief)
	environment.fog_density = clampf(0.0016 * (60.0 / maxf(span, 60.0)), 0.000018, 0.0016)
	pan_speed = clampf(base_pan_speed * clampf(span / 55.0, 1.0, 14.0), 1.0, 450.0)
	camera.far = maxf(camera.far, 5.0 * span)
	var focus_y := _terrain_height_at(extent.x * 0.5, extent.y * 0.5) if not terrain_grid.is_empty() else terrain_center_up
	var focus := Vector3(extent.x * 0.5, focus_y, -extent.y * 0.5)
	orbit_pivot = focus
	orbit_distance = maxf(8.0, 1.05 * span)
	orbit_distance_target = orbit_distance
	_zoom_animating = false
	_orient_animating = false
	$View.add_child(camera)
	_update_orbit_camera(false)
	sightline_visual = MeshInstance3D.new()
	var sight_mat := StandardMaterial3D.new()
	sight_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	sight_mat.albedo_color = EditorTheme.GIZMO_SIGHTLINE
	sight_mat.no_depth_test = true
	sightline_visual.material_override = sight_mat
	sightline_visual.hide()
	$View.add_child(sightline_visual)
	prune_preview = MeshInstance3D.new()
	var prune_mat := StandardMaterial3D.new()
	prune_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	prune_mat.albedo_color = EditorTheme.GIZMO_PRUNE
	prune_preview.material_override = prune_mat
	prune_preview.hide()
	$View.add_child(prune_preview)
	ground_cell_outline = MeshInstance3D.new()
	var gc_out_mat := StandardMaterial3D.new()
	gc_out_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	gc_out_mat.albedo_color = EditorTheme.GIZMO_SELECTION
	ground_cell_outline.material_override = gc_out_mat
	ground_cell_outline.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	ground_cell_outline.hide()
	$View.add_child(ground_cell_outline)
	ground_cell_fill = MeshInstance3D.new()
	var gc_fill_mat := StandardMaterial3D.new()
	gc_fill_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	gc_fill_mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	gc_fill_mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	gc_fill_mat.albedo_color = Color(EditorTheme.GIZMO_SELECTION.r, EditorTheme.GIZMO_SELECTION.g, EditorTheme.GIZMO_SELECTION.b, 0.22)
	ground_cell_fill.material_override = gc_fill_mat
	ground_cell_fill.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	ground_cell_fill.hide()
	$View.add_child(ground_cell_fill)
	sculpt_brush_ring = MeshInstance3D.new()
	var br_mat := StandardMaterial3D.new()
	br_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	br_mat.albedo_color = EditorTheme.ACCENT
	br_mat.no_depth_test = true
	sculpt_brush_ring.material_override = br_mat
	sculpt_brush_ring.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	sculpt_brush_ring.hide()
	$View.add_child(sculpt_brush_ring)
	boundary_fence = MeshInstance3D.new()
	var bf_mat := StandardMaterial3D.new()
	bf_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	bf_mat.albedo_color = Color("#8fe6b0")
	boundary_fence.material_override = bf_mat
	boundary_fence.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	boundary_fence.hide()
	$View.add_child(boundary_fence)
	if not active_cell_mask.is_empty():
		_rebuild_boundary_fence(active_cell_mask)
	if is_cohort_landscape:
		_setup_landscape_canopy(layout)
	var streak := BoxMesh.new()
	streak.size = Vector3(0.012,0.16,0.012)
	var drop_material := StandardMaterial3D.new()
	drop_material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	drop_material.albedo_color = Color("#8fbcd4")
	streak.material = drop_material
	rain = MultiMeshInstance3D.new()
	rain.multimesh = MultiMesh.new()
	rain.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	rain.multimesh.mesh = streak
	rain.multimesh.instance_count = 96
	rain.hide()
	$View.add_child(rain)
	if contact_shadow_tex == null:
		contact_shadow_tex = _make_contact_shadow_texture()
	if basal_tuft_mesh == null:
		basal_tuft_mesh = _make_basal_tuft_mesh()
	var shadow_quad := PlaneMesh.new()
	shadow_quad.size = Vector2(1.0, 1.0)
	var shadow_mat := StandardMaterial3D.new()
	shadow_mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	shadow_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	shadow_mat.albedo_texture = contact_shadow_tex
	shadow_mat.vertex_color_use_as_albedo = true
	ground_shadows = MultiMeshInstance3D.new()
	ground_shadows.multimesh = MultiMesh.new()
	ground_shadows.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	ground_shadows.multimesh.use_colors = true
	ground_shadows.multimesh.mesh = shadow_quad
	ground_shadows.material_override = shadow_mat
	ground_shadows.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	$View.add_child(ground_shadows)
	var tuft_mat := StandardMaterial3D.new()
	tuft_mat.vertex_color_use_as_albedo = true
	tuft_mat.roughness = 0.90
	tuft_mat.metallic_specular = 0.10
	tuft_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	tuft_mat.backlight_enabled = true
	tuft_mat.backlight = Color("#46642e")
	tuft_mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	ground_tufts = MultiMeshInstance3D.new()
	ground_tufts.multimesh = MultiMesh.new()
	ground_tufts.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	ground_tufts.multimesh.use_colors = true
	ground_tufts.multimesh.mesh = basal_tuft_mesh
	ground_tufts.material_override = tuft_mat
	ground_tufts.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	$View.add_child(ground_tufts)
	if fern_rosette_mesh == null:
		fern_rosette_mesh = _make_fern_rosette_mesh()
	var fern_mat := StandardMaterial3D.new()
	fern_mat.vertex_color_use_as_albedo = true
	fern_mat.roughness = 0.86
	fern_mat.metallic_specular = 0.12
	fern_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	fern_mat.backlight_enabled = true
	fern_mat.backlight = Color("#4c7432")
	fern_mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	landscape_ferns = MultiMeshInstance3D.new()
	landscape_ferns.multimesh = MultiMesh.new()
	landscape_ferns.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	landscape_ferns.multimesh.use_colors = true
	landscape_ferns.multimesh.mesh = fern_rosette_mesh
	landscape_ferns.material_override = fern_mat
	landscape_ferns.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	landscape_ferns.visible = false
	$View.add_child(landscape_ferns)
	if fallen_log_mesh == null:
		fallen_log_mesh = _make_fallen_log_mesh()
	var log_mat := StandardMaterial3D.new()
	log_mat.vertex_color_use_as_albedo = true
	log_mat.roughness = 0.92
	log_mat.metallic_specular = 0.08
	log_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	landscape_floor_logs = MultiMeshInstance3D.new()
	landscape_floor_logs.multimesh = MultiMesh.new()
	landscape_floor_logs.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	landscape_floor_logs.multimesh.use_colors = true
	landscape_floor_logs.multimesh.mesh = fallen_log_mesh
	landscape_floor_logs.material_override = log_mat
	landscape_floor_logs.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	landscape_floor_logs.visible = false
	$View.add_child(landscape_floor_logs)
	if sward_patch_mesh == null:
		sward_patch_mesh = _make_sward_patch_mesh()
	var sward_mat := StandardMaterial3D.new()
	sward_mat.vertex_color_use_as_albedo = true
	sward_mat.roughness = 0.90
	sward_mat.metallic_specular = 0.08
	sward_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	sward_mat.backlight_enabled = true
	sward_mat.backlight = Color("#46642e")
	sward_mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	grass_sward = MultiMeshInstance3D.new()
	grass_sward.multimesh = MultiMesh.new()
	grass_sward.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	grass_sward.multimesh.use_colors = true
	grass_sward.multimesh.mesh = sward_patch_mesh
	grass_sward.material_override = sward_mat
	grass_sward.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	grass_sward.visible = false
	$View.add_child(grass_sward)

func attach_field(bounds: Rect2i, ground: Mesh) -> void:
	var patch := FieldPatch.new(bounds)
	var mesh := MeshInstance3D.new()
	patch.surface=mesh
	mesh.mesh = ground
	mesh.material_override = patch.material
	mesh.set_meta("surface_role", "ground")
	$View.add_child(mesh)
	make_pickable(mesh,true)
	field_patches.append(patch)

func setup_flat_patch(bounds: Rect2i, cell_m: float) -> void:
	var surface := SurfaceTool.new()
	surface.begin(Mesh.PRIMITIVE_TRIANGLES)
	for uv: Vector2 in [Vector2.ZERO,Vector2.ONE,Vector2.RIGHT,Vector2.ZERO,Vector2.DOWN,Vector2.ONE]:
		var point := (Vector2(bounds.position) + uv * Vector2(bounds.size)) * cell_m
		surface.set_uv(uv)
		surface.set_normal(Vector3.UP)
		surface.add_vertex(Vector3(point.x,0.0,-point.y))
	attach_field(bounds,surface.commit())

func _make_landscape_multimesh(
	guild: String,
	mat: StandardMaterial3D,
	is_tier1 := false,
	shadow_mode: GeometryInstance3D.ShadowCastingSetting = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF,
) -> MultiMeshInstance3D:
	var cache := landscape_tree_meshes if is_tier1 else landscape_guild_meshes
	if not cache.has(guild):
		cache[guild] = _make_landscape_tree_mesh(guild) if is_tier1 else _make_landscape_guild_mesh(guild)
	var mmi := MultiMeshInstance3D.new()
	mmi.multimesh = MultiMesh.new()
	mmi.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	mmi.multimesh.use_colors = true
	mmi.multimesh.mesh = cache[guild]
	mmi.material_override = mat
	mmi.cast_shadow = shadow_mode
	mmi.visible = false
	$View.add_child(mmi)
	return mmi

func _setup_landscape_canopy(layout: Dictionary) -> void:
	var palette: Array[Color] = [
		Color("#245230"), # Deep Araucaria / conifer emergent
		Color("#3c6e35"), # Subtropical broadleaf canopy
		Color("#2a5d40"), # Riparian humid canopy
		Color("#5a8238"), # Pioneer sunlit emerald
		Color("#4a793d"), # Mid-canopy forest green
		Color("#336848"), # Palm / Atlantic shade canopy
	]
	landscape_species_colors.clear()
	landscape_species_guilds.clear()
	var sp_list: Array = layout.get("landscape_species", [])
	for i in maxi(sp_list.size(), 1):
		landscape_species_colors.append(palette[i % palette.size()])
		var taxon := str(sp_list[i].get("taxon", "")).to_lower() if i < sp_list.size() else ""
		if taxon.contains("araucaria") or taxon.contains("pinus") or taxon.contains("picea") or taxon.contains("abies"):
			landscape_species_guilds.append("araucaria")
		elif taxon.contains("trema") or taxon.contains("betula") or taxon.contains("euterpe") or taxon.contains("cecropia") or taxon.contains("ceiba"):
			landscape_species_guilds.append("pioneer")
		else:
			landscape_species_guilds.append("broadleaf")
	# Matched lighting (DIFFUSE_LAMBERT_WRAP + subtle backlight) across Tier 0, Tier 1, and Tier 2
	# prevents brightness pops. Distant chunks stay on pure opaque Early-Z materials; only chunks
	# within Tier-1 3D distance switch to pixel-dither fade materials.
	_ensure_canopy_deck_textures()
	landscape_tier0_mat = StandardMaterial3D.new()
	landscape_tier0_mat.vertex_color_use_as_albedo = true
	landscape_tier0_mat.roughness = 0.88
	landscape_tier0_mat.metallic_specular = 0.08
	landscape_tier0_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	landscape_tier0_mat.backlight_enabled = true
	landscape_tier0_mat.backlight = Color("#45662e")
	landscape_tier0_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_DISABLED

	landscape_tier0_fade_mat = landscape_tier0_mat.duplicate() as StandardMaterial3D
	landscape_tier0_fade_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
	landscape_tier0_fade_mat.distance_fade_min_distance = 240.0
	landscape_tier0_fade_mat.distance_fade_max_distance = 385.0

	landscape_deck_mat = landscape_tier0_mat.duplicate() as StandardMaterial3D
	landscape_deck_mat.detail_enabled = true
	landscape_deck_mat.detail_albedo = canopy_deck_albedo_tex
	landscape_deck_mat.detail_blend_mode = BaseMaterial3D.BLEND_MODE_MUL
	landscape_deck_mat.normal_enabled = true
	landscape_deck_mat.normal_texture = canopy_deck_normal_tex
	landscape_deck_mat.normal_scale = 0.85

	landscape_deck_fade_mat = landscape_deck_mat.duplicate() as StandardMaterial3D
	landscape_deck_fade_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
	landscape_deck_fade_mat.distance_fade_min_distance = 240.0
	landscape_deck_fade_mat.distance_fade_max_distance = 385.0

	landscape_canopy_deck = MeshInstance3D.new()
	landscape_canopy_deck.material_override = landscape_deck_mat
	landscape_canopy_deck.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	landscape_canopy_deck.visible = false
	$View.add_child(landscape_canopy_deck)

	# Partition Tier-0 emergent clusters into 10x10-cell spatial chunks for native frustum culling
	# and true per-chunk 3D camera-distance LOD + selective Early-Z dither handoff.
	landscape_tier0_chunks.clear()
	var chunk_cells := 10
	var cy0 := 0
	while cy0 < maxi(1, field_rows):
		var ch := mini(chunk_cells, maxi(1, field_rows) - cy0)
		var cx0 := 0
		while cx0 < maxi(1, field_columns):
			var cw := mini(chunk_cells, maxi(1, field_columns) - cx0)
			landscape_tier0_chunks.append({
				"cx0": cx0,
				"cy0": cy0,
				"cw": cw,
				"ch": ch,
				"bounds": AABB(),
				"mmi": {
					"broadleaf": _make_landscape_multimesh("broadleaf", landscape_tier0_mat, false),
					"araucaria": _make_landscape_multimesh("araucaria", landscape_tier0_mat, false),
					"pioneer": _make_landscape_multimesh("pioneer", landscape_tier0_mat, false),
				},
				"coarse": {"broadleaf": 0, "araucaria": 0, "pioneer": 0},
				"full": {"broadleaf": 0, "araucaria": 0, "pioneer": 0},
			})
			cx0 += chunk_cells
		cy0 += chunk_cells
	_landscape_tier0_dirty = true

	landscape_tier1_mat = StandardMaterial3D.new()
	landscape_tier1_mat.vertex_color_use_as_albedo = true
	landscape_tier1_mat.roughness = 0.88
	landscape_tier1_mat.metallic_specular = 0.10
	landscape_tier1_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	landscape_tier1_mat.backlight_enabled = true
	landscape_tier1_mat.backlight = Color("#45662e")
	landscape_tier1_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
	# Reversed fade: smoothly dithers IN from 470 m -> 300 m while Tier 0 stays solid down to 330 m.
	landscape_tier1_mat.distance_fade_min_distance = 470.0
	landscape_tier1_mat.distance_fade_max_distance = 300.0
	# Dither-fading visual MultiMeshes never write into the shadow map (Godot evaluates distance_fade
	# in sun-view space during shadow passes). Dedicated opaque SHADOWS_ONLY MultiMeshes cast clean,
	# flicker-free shadows for every Tier 1 and transitioning Tier 2 tree.
	landscape_tier1_broadleaf = _make_landscape_multimesh("broadleaf", landscape_tier1_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
	landscape_tier1_araucaria = _make_landscape_multimesh("araucaria", landscape_tier1_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
	landscape_tier1_pioneer = _make_landscape_multimesh("pioneer", landscape_tier1_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)

	landscape_tier1_handoff_mat = landscape_tier1_mat.duplicate() as StandardMaterial3D
	landscape_tier1_handoff_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
	landscape_tier1_handoff_mat.distance_fade_min_distance = 48.0
	landscape_tier1_handoff_mat.distance_fade_max_distance = 74.0
	landscape_tier1_handoff_broadleaf = _make_landscape_multimesh("broadleaf", landscape_tier1_handoff_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
	landscape_tier1_handoff_araucaria = _make_landscape_multimesh("araucaria", landscape_tier1_handoff_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
	landscape_tier1_handoff_pioneer = _make_landscape_multimesh("pioneer", landscape_tier1_handoff_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)

	var shadow_mat := StandardMaterial3D.new()
	landscape_shadow_broadleaf = _make_landscape_multimesh("broadleaf", shadow_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_SHADOWS_ONLY)
	landscape_shadow_araucaria = _make_landscape_multimesh("araucaria", shadow_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_SHADOWS_ONLY)
	landscape_shadow_pioneer = _make_landscape_multimesh("pioneer", shadow_mat, true, GeometryInstance3D.SHADOW_CASTING_SETTING_SHADOWS_ONLY)

func _build_landscape_watershed_relief(frame: Dictionary) -> void:
	if _landscape_terrain_built or not frame.has("landscape_soil_class"):
		return
	_landscape_terrain_built = true
	var scls: PackedInt32Array = frame.landscape_soil_class
	if scls.size() != field_columns * field_rows:
		return
	var vx := field_columns + 1
	var vy := field_rows + 1
	var raw := PackedFloat64Array()
	raw.resize(vx * vy)
	var span := maxf(extent.x, extent.y)
	var relief := clampf(span * 0.014, 14.0, 140.0)
	for gy in vy:
		var v := float(gy) / float(maxi(field_rows, 1))
		for gx in vx:
			var u := float(gx) / float(maxi(field_columns, 1))
			# Sample surrounding cells' soil class: 0 = Upland Ridge, 1 = Mid-Slope, 2 = Riparian Valley.
			var sum_h := 0.0
			var cnt := 0.0
			for dy in [-1, 0]:
				for dx in [-1, 0]:
					var cx := clampi(gx + dx, 0, field_columns - 1)
					var cy := clampi(gy + dy, 0, field_rows - 1)
					var sc := int(scls[cy * field_columns + cx])
					sum_h += 1.0 if sc == 0 else (0.48 if sc == 1 else 0.0)
					cnt += 1.0
			var base_h := sum_h / maxf(cnt, 1.0)
			# Gentle watershed ridges + downstream longitudinal grade.
			var undul := 0.14 * sin(u * PI * 3.2 + 0.5) * cos(v * PI * 2.6 - 0.3) + 0.10 * v
			raw[gy * vx + gx] = base_h + undul
	# 3 passes of 3x3 smoothing for organic hillslopes.
	for _pass in 3:
		var nxt := raw.duplicate()
		for gy in vy:
			for gx in vx:
				var acc := 0.0
				var c := 0.0
				for oy in [-1, 0, 1]:
					var ny := clampi(gy + oy, 0, vy - 1)
					for ox in [-1, 0, 1]:
						var nx := clampi(gx + ox, 0, vx - 1)
						acc += float(raw[ny * vx + nx])
						c += 1.0
				nxt[gy * vx + gx] = acc / c
		raw = nxt
	var lo := float(raw[0])
	var hi := lo
	for z in raw:
		lo = minf(lo, float(z))
		hi = maxf(hi, float(z))
	var rng := maxf(hi - lo, 1e-6)
	for i in raw.size():
		raw[i] = snappedf((float(raw[i]) - lo) / rng * relief, 0.1)
	preview_terrain_heights(raw, false)
	orbit_pivot.y = _terrain_height_at(clampf(orbit_pivot.x, 0.0, extent.x), clampf(-orbit_pivot.z, 0.0, extent.y))
	_update_orbit_camera(false)

func _rebuild_boundary_fence(mask: PackedByteArray) -> void:
	if boundary_fence == null:
		return
	if mask.size() != field_columns * field_rows:
		boundary_fence.hide()
		return
	var pts := PackedVector3Array()
	var lift_lo := maxf(0.06, field_cell_m * 0.008)
	var lift_hi := maxf(0.32, field_cell_m * 0.045)
	var add_edge := func(e0: float, n0: float, e1: float, n1: float):
		var y0 := _terrain_height_at(e0, n0)
		var y1 := _terrain_height_at(e1, n1)
		pts.append(Vector3(e0, y0 + lift_lo, -n0))
		pts.append(Vector3(e1, y1 + lift_lo, -n1))
		pts.append(Vector3(e0, y0 + lift_hi, -n0))
		pts.append(Vector3(e1, y1 + lift_hi, -n1))
		pts.append(Vector3(e0, y0 + lift_lo, -n0))
		pts.append(Vector3(e0, y0 + lift_hi, -n0))
	for r in field_rows:
		for c in field_columns:
			if mask[r * field_columns + c] == 0:
				continue
			var e0 := float(c) * field_cell_m
			var e1 := float(c + 1) * field_cell_m
			var n0 := float(r) * field_cell_m
			var n1 := float(r + 1) * field_cell_m
			if r == 0 or mask[(r - 1) * field_columns + c] == 0:
				add_edge.call(e0, n0, e1, n0)
			if r == field_rows - 1 or mask[(r + 1) * field_columns + c] == 0:
				add_edge.call(e0, n1, e1, n1)
			if c == 0 or mask[r * field_columns + (c - 1)] == 0:
				add_edge.call(e0, n0, e0, n1)
			if c == field_columns - 1 or mask[r * field_columns + (c + 1)] == 0:
				add_edge.call(e1, n0, e1, n1)
	if pts.is_empty():
		boundary_fence.hide()
		return
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = pts
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, arrays)
	boundary_fence.mesh = mesh
	boundary_fence.show()

func highlight_ground_cell(cell_idx: int) -> void:
	ground_highlight_cell = cell_idx
	if ground_cell_outline == null or ground_cell_fill == null:
		return
	if cell_idx < 0 or cell_idx >= field_columns * field_rows:
		ground_cell_outline.hide()
		ground_cell_fill.hide()
		return
	var cx: int = cell_idx % field_columns
	var cy: int = cell_idx / field_columns
	var e0 := float(cx) * field_cell_m
	var e1 := float(cx + 1) * field_cell_m
	var n0 := float(cy) * field_cell_m
	var n1 := float(cy + 1) * field_cell_m
	var lift := maxf(0.035, field_cell_m * 0.0025)
	var p00 := Vector3(e0, _terrain_height_at(e0, n0) + lift, -n0)
	var p10 := Vector3(e1, _terrain_height_at(e1, n0) + lift, -n0)
	var p11 := Vector3(e1, _terrain_height_at(e1, n1) + lift, -n1)
	var p01 := Vector3(e0, _terrain_height_at(e0, n1) + lift, -n1)
	var line_arr := []
	line_arr.resize(Mesh.ARRAY_MAX)
	line_arr[Mesh.ARRAY_VERTEX] = PackedVector3Array([p00, p10, p10, p11, p11, p01, p01, p00])
	var lmesh := ArrayMesh.new()
	lmesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, line_arr)
	ground_cell_outline.mesh = lmesh
	ground_cell_outline.show()
	var fill_arr := []
	fill_arr.resize(Mesh.ARRAY_MAX)
	fill_arr[Mesh.ARRAY_VERTEX] = PackedVector3Array([p00, p11, p10, p00, p01, p11])
	var fmesh := ArrayMesh.new()
	fmesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, fill_arr)
	ground_cell_fill.mesh = fmesh
	ground_cell_fill.show()

func show_brush_ring(east_m: float, north_m: float, radius_m: float, ring_color: Color = EditorTheme.ACCENT) -> void:
	if sculpt_brush_ring == null:
		return
	var r := maxf(radius_m, 0.25)
	var segs := 40
	var pts := PackedVector3Array()
	var lift := maxf(0.08, field_cell_m * 0.01)
	for i in segs:
		var a0 := float(i) * TAU / float(segs)
		var a1 := float(i + 1) * TAU / float(segs)
		var e0 := clampf(east_m + cos(a0) * r, 0.0, extent.x)
		var n0 := clampf(north_m + sin(a0) * r, 0.0, extent.y)
		var e1 := clampf(east_m + cos(a1) * r, 0.0, extent.x)
		var n1 := clampf(north_m + sin(a1) * r, 0.0, extent.y)
		pts.append(Vector3(e0, _terrain_height_at(e0, n0) + lift, -n0))
		pts.append(Vector3(e1, _terrain_height_at(e1, n1) + lift, -n1))
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = pts
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, arrays)
	sculpt_brush_ring.mesh = mesh
	(sculpt_brush_ring.material_override as StandardMaterial3D).albedo_color = ring_color
	sculpt_brush_ring.show()

func hide_brush_ring() -> void:
	if sculpt_brush_ring != null:
		sculpt_brush_ring.hide()

func _build_terrain_mesh(cols: int, rows: int, width_m: float, heights: PackedFloat64Array) -> ArrayMesh:
	# Indexed terrain mesh with smooth finite-difference normals matching landscape_canopy_deck's
	# (0,0)-(1,1) diagonal triangulation (eliminates harsh flat-triangle grid creases on hillsides).
	var v_cols := cols + 1
	var v_rows := rows + 1
	var v_count := v_cols * v_rows
	var verts := PackedVector3Array()
	var norms := PackedVector3Array()
	var uvs := PackedVector2Array()
	verts.resize(v_count)
	norms.resize(v_count)
	uvs.resize(v_count)
	var inv_c := 1.0 / float(maxi(cols, 1))
	var inv_r := 1.0 / float(maxi(rows, 1))
	for y in v_rows:
		var n_m := float(y) * width_m
		for x in v_cols:
			var idx := y * v_cols + x
			var h := float(heights[idx])
			verts[idx] = Vector3(float(x) * width_m, h, -n_m)
			uvs[idx] = Vector2(float(x) * inv_c, float(y) * inv_r)
	for y in v_rows:
		var yd := maxi(y - 1, 0)
		var yu := mini(y + 1, v_rows - 1)
		var dz := float(yu - yd) * width_m
		for x in v_cols:
			var xl := maxi(x - 1, 0)
			var xr := mini(x + 1, v_cols - 1)
			var dx := float(xr - xl) * width_m
			var dh_de := (verts[y * v_cols + xr].y - verts[y * v_cols + xl].y) / maxf(dx, 1e-4)
			var dh_dn := (verts[yu * v_cols + x].y - verts[yd * v_cols + x].y) / maxf(dz, 1e-4)
			norms[y * v_cols + x] = Vector3(-dh_de, 1.0, dh_dn).normalized()
	var indices := PackedInt32Array()
	indices.resize(cols * rows * 6)
	var k := 0
	for row in rows:
		var r0 := row * v_cols
		for col in cols:
			var q00 := r0 + col
			var q10 := q00 + 1
			var q01 := q00 + v_cols
			var q11 := q01 + 1
			indices[k] = q00
			indices[k + 1] = q11
			indices[k + 2] = q10
			indices[k + 3] = q00
			indices[k + 4] = q01
			indices[k + 5] = q11
			k += 6
	var arr := []
	arr.resize(Mesh.ARRAY_MAX)
	arr[Mesh.ARRAY_VERTEX] = verts
	arr[Mesh.ARRAY_NORMAL] = norms
	arr[Mesh.ARRAY_TEX_UV] = uvs
	arr[Mesh.ARRAY_INDEX] = indices
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arr)
	return mesh

func _rebuild_static_buildings(heights: PackedFloat64Array) -> void:
	if static_buildings == null:
		return
	for child in static_buildings.get_children():
		static_buildings.remove_child(child)
		child.queue_free()
	static_exclusions.clear()
	for spec: Dictionary in static_building_specs:
		var material := StandardMaterial3D.new()
		material.albedo_color = Color("#bab6aa")
		material.roughness = 0.90
		material.metallic_specular = 0.16
		if str(spec.kind) == "prism":
			var fp: PackedVector2Array = spec.footprint
			var new_r := SiteSculptor.footprint_elevation_range(heights, field_columns, field_rows, field_cell_m, fp)
			var seated := SiteSculptor.compute_seated_vertical(float(spec.orig_base), float(spec.orig_top), spec.orig_range, new_r)
			add_building_prism({"footprint": fp, "base_up_m": seated.x, "top_up_m": seated.y}, material, static_buildings)
			if seated.x < new_r.y + 0.25:
				static_exclusions.append(fp)
		else:
			var rect: Rect2 = spec.rect
			var new_r := SiteSculptor.footprint_elevation_range(heights, field_columns, field_rows, field_cell_m, rect)
			var seated := SiteSculptor.compute_seated_vertical(float(spec.orig_base), float(spec.orig_top), spec.orig_range, new_r)
			var dims := Vector3(rect.size.x, seated.y - seated.x, rect.size.y)
			var center := Vector3(rect.position.x + rect.size.x * 0.5, (seated.x + seated.y) * 0.5, -(rect.position.y + rect.size.y * 0.5))
			box(dims, center, material, static_buildings)
			if seated.x < new_r.y + 0.25:
				static_exclusions.append(rect.grow(0.32))
	if layout_wall.size() == 2:
		var wa: Vector2 = layout_wall[0]
		var wb: Vector2 = layout_wall[1]
		var w_rect := Rect2(minf(wa.x, wb.x), minf(wa.y, wb.y), absf(wb.x - wa.x), absf(wb.y - wa.y))
		var w_orig_r := SiteSculptor.footprint_elevation_range(orig_terrain_heights, field_columns, field_rows, field_cell_m, w_rect)
		var w_new_r := SiteSculptor.footprint_elevation_range(heights, field_columns, field_rows, field_cell_m, w_rect)
		var w_seated := SiteSculptor.compute_seated_vertical(0.0, layout_wall_height, w_orig_r, w_new_r)
		var wall_material := StandardMaterial3D.new()
		wall_material.albedo_color = Color("#cfd4cb")
		wall_material.roughness = 0.90
		wall_material.metallic_specular = 0.16
		# Small visual thickness lets the zero-thickness scientific wall be seen edge-on.
		var w_dims := Vector3(maxf(absf(wb.x - wa.x), 0.08), w_seated.y - w_seated.x, maxf(absf(wb.y - wa.y), 0.08))
		var w_center := Vector3((wa.x + wb.x) * 0.5, (w_seated.x + w_seated.y) * 0.5, -(wa.y + wb.y) * 0.5)
		box(w_dims, w_center, wall_material, static_buildings)
		static_exclusions.append(w_rect.grow(0.20))

func _rebuild_placed_buildings(heights: PackedFloat64Array) -> void:
	if placed_buildings == null:
		return
	for child in placed_buildings.get_children():
		placed_buildings.remove_child(child)
		child.queue_free()
	placed_exclusions.clear()
	if placed_shapes.is_empty():
		return
	var material := StandardMaterial3D.new()
	material.albedo_color = Color("#afab9e")
	material.roughness = 0.90
	material.metallic_specular = 0.16
	for shape in placed_shapes:
		if shape.has("footprint"):
			var fp: PackedVector2Array = shape.footprint
			var orig_r := SiteSculptor.footprint_elevation_range(orig_terrain_heights, field_columns, field_rows, field_cell_m, fp)
			var new_r := SiteSculptor.footprint_elevation_range(heights, field_columns, field_rows, field_cell_m, fp)
			var seated := SiteSculptor.compute_seated_vertical(float(shape.get("base_up_m", 0.0)), float(shape.get("top_up_m", 3.0)), orig_r, new_r)
			add_building_prism({"footprint": fp, "base_up_m": seated.x, "top_up_m": seated.y}, material, placed_buildings)
			if seated.x < new_r.y + 0.25:
				placed_exclusions.append(fp)
		else:
			add_building_prism(shape, material, placed_buildings)

func _reseat_plants_to_terrain() -> void:
	if is_cohort_landscape or plant_frame.is_empty():
		return
	for p: Dictionary in plant_frame.get("plants", []):
		var pe: float = float(p.east_m)
		var pn: float = float(p.north_m)
		p["position"] = Vector3(pe, _terrain_height_at(pe, pn), -pn)

func preview_terrain_heights(heights: PackedFloat64Array, refresh_landscape := true) -> void:
	var expected := (field_columns + 1) * (field_rows + 1)
	if heights.size() != expected:
		return
	terrain_grid = {
		"columns": field_columns,
		"rows": field_rows,
		"width_m": field_cell_m,
		"up_m": heights,
	}
	var lo := float(heights[0])
	var hi := lo
	for h in heights:
		lo = minf(lo, float(h))
		hi = maxf(hi, float(h))
	terrain_relief = hi - lo
	terrain_center_up = lo + 0.5 * terrain_relief
	if is_cohort_landscape:
		_landscape_terrain_built = true
		_landscape_tier0_dirty = true
	else:
		_terrain_preview_active = true
		_reseat_plants_to_terrain()
		_rebuild_static_buildings(heights)
		if not placed_shapes.is_empty():
			_rebuild_placed_buildings(heights)
	var mesh := _build_terrain_mesh(field_columns, field_rows, field_cell_m, heights)
	if field_patches.size() == 1 and field_patches[0].rect == Rect2i(0, 0, field_columns, field_rows):
		var patch := field_patches[0]
		patch.surface.mesh = mesh
		for c in patch.surface.get_children():
			patch.surface.remove_child(c)
			c.queue_free()
		make_pickable(patch.surface, true)
		if is_cohort_landscape:
			if refresh_landscape and not plant_frame.is_empty():
				_update_landscape_lod(true)
		elif not plant_frame.is_empty():
			update_specimens(true)
			_update_ground_details(plant_frame, true)
			_update_grass_sward(plant_frame, true)
	else:
		for patch in field_patches:
			if is_instance_valid(patch.surface):
				patch.surface.get_parent().remove_child(patch.surface)
				patch.surface.queue_free()
		field_patches.clear()
		attach_field(Rect2i(0, 0, field_columns, field_rows), mesh)
		if not plant_frame.is_empty() and (not is_cohort_landscape or refresh_landscape):
			apply_overlay(plant_frame)
	if not active_cell_mask.is_empty():
		_rebuild_boundary_fence(active_cell_mask)
	if ground_highlight_cell >= 0:
		highlight_ground_cell(ground_highlight_cell)
	if camera != null and not orthographic:
		var ground_cam := _terrain_height_at(clampf(camera.position.x, 0.0, extent.x), clampf(-camera.position.z, 0.0, extent.y))
		if camera.position.y < ground_cam + 1.5:
			_update_orbit_camera(false)

func preview_soil_classes(classes: PackedInt32Array) -> void:
	_sculpt_preview_active = true
	_sculpt_soil_classes = classes.duplicate()
	_landscape_tier0_dirty = true
	var palette: Array[Color] = [
		Color("#b8894c"), # Upland Ridge
		Color("#688c4b"), # Mid-Slope Clay Loam
		Color("#4695a8"), # Riparian Valley Alluvium
		Color("#9d76a8"),
		Color("#c4a852"),
	]
	for patch in field_patches:
		for y in patch.rect.size.y:
			var first := (patch.rect.position.y + y) * field_columns + patch.rect.position.x
			for x in patch.rect.size.x:
				var i := first + x
				var sc := int(classes[i]) if i < classes.size() else 0
				patch.image.set_pixel(x, y, palette[sc % palette.size()])
		patch.use_flat_overlay()
		patch.material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		patch.material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		patch.material.detail_enabled = false
		patch.texture.update(patch.image)
	if is_cohort_landscape and not plant_frame.is_empty():
		_update_landscape_lod(true)

func preview_landscape_composition(live: Dictionary) -> void:
	if not is_cohort_landscape:
		return
	_sculpt_composition_preview = true
	_sculpt_live_landscape = live.duplicate()
	_landscape_tier0_dirty = true
	if not plant_frame.is_empty():
		_apply_landscape_overlay(plant_frame)

func preview_soil_field(values: PackedFloat64Array, lo: float, hi: float, tint: Color) -> void:
	_sculpt_preview_active = true
	var span := maxf(hi - lo, 1e-6)
	for patch in field_patches:
		for y in patch.rect.size.y:
			var first := (patch.rect.position.y + y) * field_columns + patch.rect.position.x
			for x in patch.rect.size.x:
				var i := first + x
				var v := clampf((float(values[i]) - lo) / span, 0.0, 1.0) if i < values.size() else 0.0
				var col := Color("#23312e").lerp(tint, v)
				if not active_cell_mask.is_empty() and i < active_cell_mask.size() and active_cell_mask[i] == 0:
					col = col.lerp(Color("#2a2f2d"), 0.65)
				patch.image.set_pixel(x, y, col)
		patch.use_flat_overlay()
		patch.material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		patch.material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		patch.material.detail_enabled = false
		patch.texture.update(patch.image)

func preview_active_mask(mask: PackedByteArray) -> void:
	active_cell_mask = mask.duplicate()
	_rebuild_boundary_fence(active_cell_mask)
	if not _sculpt_preview_active and not plant_frame.is_empty():
		apply_overlay(plant_frame)

func clear_sculpt_preview(keep_composition := false) -> void:
	_sculpt_preview_active = false
	_sculpt_soil_classes = PackedInt32Array()
	if not keep_composition:
		_sculpt_composition_preview = false
		_sculpt_live_landscape = {}
	_landscape_tier0_dirty = true
	hide_brush_ring()
	if not plant_frame.is_empty():
		apply_overlay(plant_frame)

func setup_terrain(layout: Dictionary) -> void:
	var grid: Dictionary = layout.terrain
	terrain_grid = grid
	var heights: PackedFloat64Array = grid.up_m
	var lo: float = heights[0]
	var hi := lo
	for height in heights:
		lo = minf(lo,height)
		hi = maxf(hi,height)
	terrain_relief = hi-lo
	terrain_center_up = lo+0.5*terrain_relief
	var g_cols: int = int(grid.columns)
	var g_rows: int = int(grid.rows)
	attach_field(Rect2i(0, 0, g_cols, g_rows), _build_terrain_mesh(g_cols, g_rows, float(grid.width_m), heights))

const ORGANIC_C_LAYER := 4
const MINERAL_N := 5
const RESIDUE_N := 6
const SEEDS_LAYER := -1
const GROUNDCOVER_LAYER := -2
const FIRST_SOIL_LAYER := 7

static func _soil_texture_visual(tex_id: String) -> Dictionary:
	match tex_id.strip_edges().to_lower():
		"sand", "desert_sand", "coarse_sand":
			return {"dry": Color("#d9c294"), "wet": Color("#a98e5e"), "sandiness": 1.0}
		"sandy_loam", "loamy_sand":
			return {"dry": Color("#b5986d"), "wet": Color("#7d6442"), "sandiness": 0.62}
		"silt_loam", "alluvium", "alluvial":
			return {"dry": Color("#8b7b63"), "wet": Color("#524636"), "sandiness": 0.12}
		"clay_loam":
			return {"dry": Color("#8d6142"), "wet": Color("#5a3b26"), "sandiness": 0.08}
		"clay", "oxisol":
			return {"dry": Color("#9c5837"), "wet": Color("#663620"), "sandiness": 0.0}
		_:
			return {"dry": Color("#826a4d"), "wet": Color("#4f3e2b"), "sandiness": 0.18}

func field_values(frame: Dictionary, layer: int) -> PackedFloat64Array:
	match layer:
		2: return frame.water_m
		3: return frame.below_crowns
		ORGANIC_C_LAYER: return frame.get("active_topsoil_c_m2", PackedFloat64Array())
		MINERAL_N: return frame.mineral_n
		RESIDUE_N: return frame.residue_n
	return frame.ppfd

func update_field(frame: Dictionary, layer: int, maximum: float) -> void:
	var water: PackedFloat64Array = frame.water_m
	var act_c: PackedFloat64Array = frame.get("active_topsoil_c_m2", PackedFloat64Array())
	var eff_cap: PackedFloat64Array = frame.get("effective_capacity_m", PackedFloat64Array())
	var tex_vis := _soil_texture_visual(site_soil_texture)
	var base_dry: Color = tex_vis.dry
	var base_wet: Color = tex_vis.wet
	var base_sand: float = float(tex_vis.sandiness)
	var is_soil := layer >= FIRST_SOIL_LAYER
	var is_seeds := layer == SEEDS_LAYER
	var is_groundcover := layer == GROUNDCOVER_LAYER
	var seeds: PackedInt64Array = frame.get("seeds_by_cell", PackedInt64Array()) if is_seeds else PackedInt64Array()
	var gc_cover: PackedFloat32Array = frame.get("groundcover_cover", PackedFloat32Array())
	var gc_mulch: PackedFloat32Array = frame.get("groundcover_mulch", PackedFloat32Array())
	var values := PackedFloat64Array() if (is_soil or is_seeds or is_groundcover) else field_values(frame, layer)
	var tint := Color("#71c6e8") if layer == 2 or layer >= FIRST_SOIL_LAYER else Color("#ece083")
	if layer == ORGANIC_C_LAYER:
		tint = Color("#d49a4a")
	elif layer == MINERAL_N or layer == RESIDUE_N:
		tint = Color("#97dca0") if layer == MINERAL_N else Color("#deab7c")
	elif is_seeds:
		tint = Color("#6ee0b8")
	for patch in field_patches:
		if is_soil:
			values = frame.soil_layers.water_window_m(layer - FIRST_SOIL_LAYER, patch.rect.position.x, patch.rect.position.y, patch.rect.size.x, patch.rect.size.y)
		for y in patch.rect.size.y:
			var first := (patch.rect.position.y + y) * field_columns + patch.rect.position.x
			for x in patch.rect.size.x:
				var i := first + x
				var colour: Color
				if layer == 0:
					var cap_ref: float = maxf(float(eff_cap[i]) if i < eff_cap.size() else 0.05, 0.015)
					var wet_f: float = clampf(float(water[i]) / cap_ref, 0.0, 1.0) if i < water.size() else 0.5
					if overlay_mode == "stress":
						colour = Color("#242b31").lerp(Color("#2e373f"), wet_f)
					else:
						var org_c_m2: float = float(act_c[i]) if i < act_c.size() else 0.0
						var humus_f: float = clampf(org_c_m2 / 155.0, 0.0, 1.0)
						var dry_c: Color = base_dry.lerp(Color("#3e2e1e"), humus_f * 0.78)
						var wet_c: Color = base_wet.lerp(Color("#241b12"), humus_f * 0.78)
						colour = dry_c.lerp(wet_c, wet_f)
						var cov_f: float = float(gc_cover[i]) if i < gc_cover.size() else 0.0
						var mul_f: float = float(gc_mulch[i]) if i < gc_mulch.size() else 0.0
						if cov_f > 0.04:
							colour = colour.lerp(Color("#3f672c"), clampf(cov_f * 0.74, 0.0, 0.74))
						if mul_f > 0.05:
							colour = colour.lerp(Color("#523b24"), clampf(mul_f * 0.88, 0.0, 0.88))
						var cell_sand: float = clampf(base_sand * (1.0 - 0.75 * humus_f) * (1.0 - 0.85 * mul_f) * (1.0 - 0.65 * cov_f), 0.0, 1.0)
						var cell_litter: float = clampf(maxf(mul_f, humus_f * 0.45 + cov_f * 0.35), 0.0, 1.0)
						patch.prop_image.set_pixel(x, y, Color(cell_sand, humus_f, cell_litter, wet_f))
				elif is_groundcover:
					var cov_f := float(gc_cover[i]) if i < gc_cover.size() else 0.0
					var mul_f := float(gc_mulch[i]) if i < gc_mulch.size() else 0.0
					colour = Color("#242b29")
					if cov_f > 0.01:
						colour = colour.lerp(Color("#69c85e"), clampf(cov_f, 0.0, 1.0))
					if mul_f > 0.02:
						colour = colour.lerp(Color("#c9944c"), clampf(mul_f * 0.90, 0.0, 0.90))
				elif is_seeds:
					var count_f := float(seeds[i]) if i < seeds.size() else 0.0
					colour = Color("#202e29").lerp(tint, clampf(count_f / maximum, 0.0, 1.0) if maximum > 0.0 else 0.0)
				else:
					var idx := y * patch.rect.size.x + x if is_soil else i
					var val := values[idx] if idx < values.size() else 0.0
					var base_ov := Color("#342c24") if layer == ORGANIC_C_LAYER else Color("#23312e")
					colour = base_ov.lerp(tint, clampf(val / maximum, 0.0, 1.0) if maximum > 0.0 else 0.0)
				if not active_cell_mask.is_empty() and i < active_cell_mask.size() and active_cell_mask[i] == 0:
					colour = colour.lerp(Color("#2a2f2d"), 0.62)
				patch.image.set_pixel(x, y, colour)
		patch.texture.update(patch.image)
		if layer == 0 and overlay_mode != "stress" and ground_natural_shader != null:
			patch.prop_texture.update(patch.prop_image)
			patch.use_natural_shader(ground_natural_shader, floor_litter_albedo_tex, floor_litter_normal_tex, sand_mineral_albedo_tex, sand_mineral_normal_tex, false)
		else:
			patch.use_flat_overlay()
			patch.material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_LINEAR if layer == 0 else BaseMaterial3D.TEXTURE_FILTER_NEAREST
			patch.material.shading_mode = BaseMaterial3D.SHADING_MODE_PER_PIXEL if layer == 0 else BaseMaterial3D.SHADING_MODE_UNSHADED
			patch.material.metallic_specular = 0.12
			patch.material.detail_enabled = false
	var show_ground_accents := (layer == 0 and overlay_mode == "natural")
	if ground_shadows != null:
		ground_shadows.visible = show_ground_accents
	if ground_tufts != null:
		ground_tufts.visible = show_ground_accents
	if grass_sward != null:
		grass_sward.visible = (layer == 0 and overlay_mode in ["natural", "stress"]) and enable_sward and (not orthographic or ortho_span_m() <= 26.0)

func _landscape_source_frame(frame: Dictionary) -> Dictionary:
	if not _sculpt_composition_preview or _sculpt_live_landscape.is_empty():
		return frame
	var merged := frame.duplicate()
	for k in _sculpt_live_landscape:
		merged[k] = _sculpt_live_landscape[k]
	return merged

func _apply_landscape_overlay(raw_frame: Dictionary) -> void:
	var frame := _landscape_source_frame(raw_frame)
	_build_landscape_watershed_relief(frame)
	_landscape_tier0_dirty = true
	var biomass: PackedFloat64Array = frame.get("landscape_biomass_mol_c", PackedFloat64Array())
	var stems: PackedInt64Array = frame.get("landscape_stems", PackedInt64Array())
	var water: PackedFloat64Array = frame.get("landscape_soil_water_m", PackedFloat64Array())
	var fuel: PackedFloat64Array = frame.get("landscape_fuel_mol_c", PackedFloat64Array())
	var ages: PackedInt32Array = frame.get("landscape_max_age_yr", PackedInt32Array())
	var scls: PackedInt32Array = frame.get("landscape_soil_class", PackedInt32Array())
	var area_ha := field_cell_m * field_cell_m / 10000.0
	var mg_factor := 12.011e-6 / maxf(area_ha, 1e-6)
	var hi := 1.0
	var low_col := Color("#23312e")
	var high_col := Color("#71c6e8")
	match overlay_mode:
		"biomass":
			hi = 1.0
			for v in biomass:
				hi = maxf(hi, float(v) * mg_factor)
			low_col = Color("#282e24")
			high_col = Color("#74d46c")
			last_overlay_legend = {
				"mode": "biomass",
				"title": "Stand Biomass Density",
				"min_label": "0 Mg C/ha",
				"max_label": "%.0f Mg C/ha" % hi,
				"low_color": low_col,
				"high_color": high_col,
			}
		"water":
			hi = 0.001
			for v in water:
				hi = maxf(hi, float(v))
			low_col = Color("#3a3225")
			high_col = Color("#63c4eb")
			last_overlay_legend = {
				"mode": "water",
				"title": "Landscape Soil Water",
				"min_label": "0 mm",
				"max_label": "%.0f mm" % (hi * 1000.0),
				"low_color": low_col,
				"high_color": high_col,
			}
		"fuel":
			hi = 1.0
			for v in fuel:
				hi = maxf(hi, float(v) * mg_factor)
			low_col = Color("#24302c")
			high_col = Color("#e8804a")
			last_overlay_legend = {
				"mode": "fuel",
				"title": "Litter & Dead Wood Fuel",
				"min_label": "0 Mg C/ha",
				"max_label": "%.0f Mg C/ha" % hi,
				"low_color": low_col,
				"high_color": high_col,
			}
		"age":
			hi = 10.0
			for a in ages:
				hi = maxf(hi, float(a))
			low_col = Color("#9cc954")
			high_col = Color("#246858")
			last_overlay_legend = {
				"mode": "age",
				"title": "Dominant Stand Age",
				"min_label": "0 yr",
				"max_label": "%d yr" % int(round(hi)),
				"low_color": low_col,
				"high_color": high_col,
			}
		_:
			last_overlay_legend = {}
	for patch in field_patches:
		for y in patch.rect.size.y:
			var first := (patch.rect.position.y + y) * field_columns + patch.rect.position.x
			for x in patch.rect.size.x:
				var i := first + x
				var colour: Color
				match overlay_mode:
					"biomass":
						var val := float(biomass[i]) * mg_factor if i < biomass.size() else 0.0
						colour = low_col.lerp(high_col, clampf(val / hi, 0.0, 1.0))
					"water":
						var val := float(water[i]) if i < water.size() else 0.0
						colour = low_col.lerp(high_col, clampf(val / hi, 0.0, 1.0))
					"fuel":
						var val := float(fuel[i]) * mg_factor if i < fuel.size() else 0.0
						colour = low_col.lerp(high_col, clampf(val / hi, 0.0, 1.0))
					"age":
						var val := float(ages[i]) if i < ages.size() else 0.0
						colour = low_col.lerp(high_col, clampf(val / hi, 0.0, 1.0))
					_:
						var w := float(water[i]) if i < water.size() else 0.12
						var sc := int(scls[i]) if i < scls.size() else 0
						var st_cnt := int(stems[i]) if i < stems.size() else 0
						var f_mg := float(fuel[i]) * mg_factor if i < fuel.size() else 0.0
						var b_mg := float(biomass[i]) * mg_factor if i < biomass.size() else 0.0
						var sc_tex := ""
						var sc_fert := 0.80
						var sc_cap := 0.25
						if sc >= 0 and sc < landscape_soil_meta.size():
							var scd: Dictionary = landscape_soil_meta[sc]
							sc_tex = str(scd.get("texture", ""))
							sc_fert = float(scd.get("fertility", 0.80))
							sc_cap = maxf(float(scd.get("capacity_m", 0.25)), 0.04)
							if sc_tex.is_empty():
								var sname := str(scd.get("name", "")).to_lower()
								if sname.contains("sand"):
									sc_tex = "sand"
								elif sname.contains("alluv") or sname.contains("riparian"):
									sc_tex = "alluvium"
								elif sname.contains("oxisol") or sname.contains("ridge"):
									sc_tex = "oxisol"
								else:
									sc_tex = "clay_loam"
						var tvis := _soil_texture_visual(sc_tex)
						var wet_f := clampf(w / sc_cap, 0.0, 1.0)
						var humus_f := clampf(sc_fert * (0.35 + 0.65 * clampf(b_mg / 90.0, 0.0, 1.0)), 0.0, 1.0)
						var litter_f := clampf(f_mg / 14.0, 0.0, 1.0)
						if st_cnt <= 0:
							# Bare or cleared soil driven by its actual mineral texture and fertility.
							var dry_c: Color = (tvis.dry as Color).lerp(Color("#493724"), humus_f * 0.45)
							var wet_c: Color = (tvis.wet as Color).lerp(Color("#2d2217"), humus_f * 0.45)
							colour = dry_c.lerp(wet_c, wet_f)
						else:
							# Woodland floor: texture base darkened by humus & canopy shade, warmed by leaf litter.
							var dry_c: Color = (tvis.dry as Color).lerp(Color("#473724"), clampf(0.45 + 0.45 * humus_f, 0.0, 0.90))
							var wet_c: Color = (tvis.wet as Color).lerp(Color("#2d2a1b"), clampf(0.48 + 0.42 * humus_f, 0.0, 0.90))
							colour = dry_c.lerp(wet_c, wet_f)
							colour = colour.lerp(Color("#694c2f"), clampf(litter_f * 0.34, 0.0, 0.34))
							var shade_f := lerpf(1.06, 0.84, clampf(b_mg / 160.0, 0.0, 1.0))
							colour = Color(clampf(colour.r * shade_f, 0.0, 1.0), clampf(colour.g * shade_f, 0.0, 1.0), clampf(colour.b * shade_f, 0.0, 1.0), 1.0)
						var cell_sand := clampf(float(tvis.sandiness) * (1.0 - 0.65 * litter_f) * (1.0 - 0.45 * humus_f), 0.0, 1.0)
						var cell_lit := clampf(maxf(litter_f, 0.55 if st_cnt > 0 and cell_sand < 0.5 else 0.0), 0.0, 1.0)
						patch.prop_image.set_pixel(x, y, Color(cell_sand, humus_f, cell_lit, wet_f))
				patch.image.set_pixel(x, y, colour)
		patch.texture.update(patch.image)
		var is_nat := overlay_mode == "natural"
		if is_nat and ground_natural_shader != null:
			patch.prop_texture.update(patch.prop_image)
			patch.use_natural_shader(ground_natural_shader, floor_litter_albedo_tex, floor_litter_normal_tex, sand_mineral_albedo_tex, sand_mineral_normal_tex, true)
		else:
			patch.use_flat_overlay()
			patch.material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_LINEAR if is_nat else BaseMaterial3D.TEXTURE_FILTER_NEAREST
			patch.material.shading_mode = BaseMaterial3D.SHADING_MODE_PER_PIXEL if is_nat else BaseMaterial3D.SHADING_MODE_UNSHADED
			patch.material.detail_enabled = false
	if grass_sward != null:
		grass_sward.visible = false
	_update_landscape_lod(true)

func _fill_multimesh(mmi: MultiMeshInstance3D, xfs: Array[Transform3D], cols: Array[Color]) -> void:
	if mmi == null:
		return
	var mm := mmi.multimesh
	if mm.instance_count < xfs.size():
		mm.instance_count = xfs.size()
	mm.visible_instance_count = xfs.size()
	for idx in xfs.size():
		mm.set_instance_transform(idx, xfs[idx])
		mm.set_instance_color(idx, cols[idx])
	mmi.visible = not xfs.is_empty()

func _clear_landscape_close_detail() -> void:
	var empty_xfs: Array[Transform3D] = []
	var empty_cols: Array[Color] = []
	_fill_multimesh(landscape_tier1_broadleaf, empty_xfs, empty_cols)
	_fill_multimesh(landscape_tier1_araucaria, empty_xfs, empty_cols)
	_fill_multimesh(landscape_tier1_pioneer, empty_xfs, empty_cols)
	_fill_multimesh(landscape_tier1_handoff_broadleaf, empty_xfs, empty_cols)
	_fill_multimesh(landscape_tier1_handoff_araucaria, empty_xfs, empty_cols)
	_fill_multimesh(landscape_tier1_handoff_pioneer, empty_xfs, empty_cols)
	_fill_multimesh(landscape_shadow_broadleaf, empty_xfs, empty_cols)
	_fill_multimesh(landscape_shadow_araucaria, empty_xfs, empty_cols)
	_fill_multimesh(landscape_shadow_pioneer, empty_xfs, empty_cols)
	if ground_shadows != null:
		ground_shadows.multimesh.visible_instance_count = 0
		ground_shadows.visible = false
	if ground_tufts != null:
		ground_tufts.multimesh.visible_instance_count = 0
		ground_tufts.visible = false
	if landscape_ferns != null:
		landscape_ferns.multimesh.visible_instance_count = 0
		landscape_ferns.visible = false
	if landscape_floor_logs != null:
		landscape_floor_logs.multimesh.visible_instance_count = 0
		landscape_floor_logs.visible = false
	if not landscape_specimens.is_empty():
		for model: Node3D in landscape_specimens.values():
			if is_instance_valid(model):
				model.queue_free()
		landscape_specimens.clear()

func _landscape_cell_color(
	sp: int,
	bio_mg: float,
	w_val: float,
	fuel_mg: float,
	age_yr: int,
	max_bio: float,
	max_water: float,
	max_fuel: float,
	max_age: float,
) -> Color:
	match overlay_mode:
		"biomass":
			return Color("#34442a").lerp(Color("#74d46c"), clampf(bio_mg / max_bio, 0.0, 1.0))
		"water":
			return Color("#6e5638").lerp(Color("#63c4eb"), clampf(w_val / max_water, 0.0, 1.0))
		"fuel":
			return Color("#364e44").lerp(Color("#e8804a"), clampf(fuel_mg / max_fuel, 0.0, 1.0))
		"age":
			return Color("#9cc954").lerp(Color("#246858"), clampf(float(age_yr) / max_age, 0.0, 1.0))
		_:
			var base_col := landscape_species_colors[sp % landscape_species_colors.size()] if sp >= 0 and not landscape_species_colors.is_empty() else Color("#3e7236")
			var age_shade := lerpf(1.16, 0.86, clampf(float(age_yr) / 130.0, 0.0, 1.0))
			return Color(clampf(base_col.r * age_shade, 0.0, 1.0), clampf(base_col.g * age_shade, 0.0, 1.0), clampf(base_col.b * age_shade, 0.0, 1.0), 1.0)

func _rebuild_landscape_tier0(
	biomass: PackedFloat64Array,
	stems: PackedInt64Array,
	dom: PackedInt32Array,
	sec: PackedInt32Array,
	dom_share: PackedFloat32Array,
	water: PackedFloat64Array,
	fuel: PackedFloat64Array,
	ages: PackedInt32Array,
	n: int,
	mg_factor: float,
	max_bio: float,
	max_water: float,
	max_fuel: float,
	max_age: float,
) -> void:
	_landscape_tier0_dirty = false
	var sc_pal: Array[Color] = [Color("#b8894c"), Color("#688c4b"), Color("#4695a8"), Color("#9d76a8"), Color("#c4a852")]
	var has_sec := sec.size() == n and dom_share.size() == n

	# Precompute per-cell stocking, canopy height, and blended canopy color once for both Layer 0A & 0B.
	var cell_cov := PackedFloat32Array()
	var cell_h := PackedFloat32Array()
	var cell_dens := PackedFloat32Array()
	var cell_col: Array[Color] = []
	cell_cov.resize(n)
	cell_h.resize(n)
	cell_dens.resize(n)
	cell_col.resize(n)
	for i in n:
		var st := int(stems[i])
		var bio_mg := float(biomass[i]) * mg_factor
		if st <= 0 or bio_mg < 0.2:
			cell_cov[i] = 0.0
			cell_h[i] = 0.0
			cell_dens[i] = 0.0
			cell_col[i] = Color("#354a24")
			continue
		var density_f := clampf(log(1.0 + bio_mg / 16.0) / log(1.0 + 160.0 / 16.0), 0.28, 1.30)
		cell_dens[i] = density_f
		cell_cov[i] = clampf(log(1.0 + bio_mg / 8.0) / log(1.0 + 90.0 / 8.0), 0.35, 1.0)
		cell_h[i] = clampf(18.0 + density_f * 20.0, 14.0, 42.0)
		var sp_d := int(dom[i])
		var base_c := _landscape_cell_color(sp_d, bio_mg, float(water[i]), float(fuel[i]) * mg_factor, int(ages[i]), max_bio, max_water, max_fuel, max_age)
		if overlay_mode == "natural" and has_sec and int(sec[i]) >= 0:
			var share_d := clampf(float(dom_share[i]), 0.35, 1.0)
			var sec_c := _landscape_cell_color(int(sec[i]), bio_mg, float(water[i]), float(fuel[i]) * mg_factor, int(ages[i]), max_bio, max_water, max_fuel, max_age)
			base_c = base_c.lerp(sec_c, (1.0 - share_d) * 0.72)
		if _sculpt_preview_active and i < _sculpt_soil_classes.size():
			base_c = base_c.lerp(sc_pal[int(_sculpt_soil_classes[i]) % sc_pal.size()], 0.72)
		cell_col[i] = base_c

	# Layer 0A: Seamless continuous terrain-conformal canopy deck (sub = 2 -> vertices on every terrain
	# corner, midpoint, and cell center with identical (0,0)-(1,1) triangulation so mountains NEVER poke
	# through and cell seams NEVER crack open).
	if landscape_canopy_deck != null and field_columns > 0 and field_rows > 0:
		var g_cols := field_columns * 2
		var g_rows := field_rows * 2
		var v_cols := g_cols + 1
		var v_rows := g_rows + 1
		var v_count := v_cols * v_rows
		var step_m := field_cell_m * 0.5
		var verts := PackedVector3Array()
		var norms := PackedVector3Array()
		var uvs := PackedVector2Array()
		var tangents := PackedFloat32Array()
		var cols_v := PackedColorArray()
		verts.resize(v_count)
		norms.resize(v_count)
		uvs.resize(v_count)
		tangents.resize(v_count * 4)
		cols_v.resize(v_count)
		var organic_warp := (overlay_mode == "natural" and not _sculpt_preview_active)
		var any_stocked := false
		var min_y := INF
		var max_y := -INF
		var uv_tile_m := 96.0
		for vy in v_rows:
			var n_m := float(vy) * step_m
			var vc_base := float(vy) * 0.5 - 0.5
			var ey_edge := clampf(minf(float(vy), float(g_rows - vy)) * 0.5, 0.0, 1.0)
			for vx in v_cols:
				var e_m := float(vx) * step_m
				var gy := _terrain_height_at(e_m, n_m)
				var uc_base := float(vx) * 0.5 - 0.5
				var u_samp := uc_base
				var v_samp := vc_base
				if organic_warp:
					var edge_fade := minf(ey_edge, clampf(minf(float(vx), float(g_cols - vx)) * 0.5, 0.0, 1.0))
					u_samp += 0.22 * sin(float(vy) * 0.73 + 0.4) * cos(float(vx) * 0.51 - 0.2) * edge_fade
					v_samp += 0.22 * cos(float(vx) * 0.67 - 0.5) * sin(float(vy) * 0.59 + 0.3) * edge_fade
				var u_cl := clampf(u_samp, 0.0, float(field_columns - 1))
				var v_cl := clampf(v_samp, 0.0, float(field_rows - 1))
				var c0 := clampi(floori(u_cl), 0, field_columns - 1)
				var r0 := clampi(floori(v_cl), 0, field_rows - 1)
				var c1 := mini(c0 + 1, field_columns - 1)
				var r1 := mini(r0 + 1, field_rows - 1)
				var fx := u_cl - float(c0)
				var fy := v_cl - float(r0)
				var w00 := (1.0 - fx) * (1.0 - fy)
				var w10 := fx * (1.0 - fy)
				var w01 := (1.0 - fx) * fy
				var w11 := fx * fy
				var i00 := r0 * field_columns + c0
				var i10 := r0 * field_columns + c1
				var i01 := r1 * field_columns + c0
				var i11 := r1 * field_columns + c1
				var cov := cell_cov[i00] * w00 + cell_cov[i10] * w10 + cell_cov[i01] * w01 + cell_cov[i11] * w11
				var h_eff := cell_h[i00] * w00 + cell_h[i10] * w10 + cell_h[i01] * w01 + cell_h[i11] * w11
				var c_r := cell_col[i00].r * w00 + cell_col[i10].r * w10 + cell_col[i01].r * w01 + cell_col[i11].r * w11
				var c_g := cell_col[i00].g * w00 + cell_col[i10].g * w10 + cell_col[i01].g * w01 + cell_col[i11].g * w11
				var c_b := cell_col[i00].b * w00 + cell_col[i10].b * w10 + cell_col[i01].b * w01 + cell_col[i11].b * w11
				var billow := clampf(0.5 + 0.28 * sin(e_m * 0.041 + n_m * 0.029) * cos(n_m * 0.037 - e_m * 0.019) + 0.22 * cos((e_m - n_m) * 0.063), 0.0, 1.0)
				var y_pos := gy - 2.2
				if cov >= 0.08:
					any_stocked = true
					var lift_f := smoothstep(0.06, 0.48, cov)
					y_pos = gy + h_eff * lerpf(0.28, 0.48, billow) * lift_f - 2.2 * (1.0 - lift_f)
				min_y = minf(min_y, y_pos)
				max_y = maxf(max_y, y_pos + 36.0)
				var ao := lerpf(0.56, 0.90, billow) * lerpf(0.74, 1.0, smoothstep(0.08, 0.55, cov))
				var vidx := vy * v_cols + vx
				verts[vidx] = Vector3(e_m, y_pos, -n_m)
				uvs[vidx] = Vector2(e_m / uv_tile_m, n_m / uv_tile_m)
				cols_v[vidx] = Color(clampf(c_r * ao, 0.0, 1.0), clampf(c_g * ao, 0.0, 1.0), clampf(c_b * ao, 0.0, 1.0), 1.0)
		if any_stocked:
			_landscape_bounds = AABB(Vector3(0.0, min_y, -extent.y), Vector3(extent.x, maxf(40.0, max_y - min_y), extent.y))
			for vy in v_rows:
				var vy_d := maxi(vy - 1, 0)
				var vy_u := mini(vy + 1, v_rows - 1)
				var dz := float(vy_u - vy_d) * step_m
				for vx in v_cols:
					var vx_l := maxi(vx - 1, 0)
					var vx_r := mini(vx + 1, v_cols - 1)
					var dx := float(vx_r - vx_l) * step_m
					var dh_de := (verts[vy * v_cols + vx_r].y - verts[vy * v_cols + vx_l].y) / maxf(dx, 1e-4)
					var dh_dn := (verts[vy_u * v_cols + vx].y - verts[vy_d * v_cols + vx].y) / maxf(dz, 1e-4)
					var nrm := Vector3(-dh_de, 1.0, dh_dn).normalized()
					var vidx := vy * v_cols + vx
					norms[vidx] = nrm
					var tang := Vector3(1.0, dh_de, 0.0).normalized()
					tangents[vidx * 4] = tang.x
					tangents[vidx * 4 + 1] = tang.y
					tangents[vidx * 4 + 2] = tang.z
					tangents[vidx * 4 + 3] = 1.0
			var indices := PackedInt32Array()
			indices.resize(g_cols * g_rows * 6)
			var k := 0
			for qy in g_rows:
				var row_off := qy * v_cols
				for qx in g_cols:
					var q00 := row_off + qx
					var q10 := q00 + 1
					var q01 := q00 + v_cols
					var q11 := q01 + 1
					indices[k] = q00
					indices[k + 1] = q11
					indices[k + 2] = q10
					indices[k + 3] = q00
					indices[k + 4] = q01
					indices[k + 5] = q11
					k += 6
			var arr := []
			arr.resize(Mesh.ARRAY_MAX)
			arr[Mesh.ARRAY_VERTEX] = verts
			arr[Mesh.ARRAY_NORMAL] = norms
			arr[Mesh.ARRAY_TANGENT] = tangents
			arr[Mesh.ARRAY_TEX_UV] = uvs
			arr[Mesh.ARRAY_COLOR] = cols_v
			arr[Mesh.ARRAY_INDEX] = indices
			var deck_mesh := ArrayMesh.new()
			deck_mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arr)
			landscape_canopy_deck.mesh = deck_mesh
			landscape_canopy_deck.visible = true
		else:
			_landscape_bounds = AABB(Vector3(0.0, 0.0, -extent.y), Vector3(extent.x, maxf(40.0, terrain_relief + 40.0), extent.y))
			landscape_canopy_deck.mesh = null
			landscape_canopy_deck.visible = false

	# Toggle canopy micro-texture & normal map cleanly (on in natural view, off on analytical overlays).
	var want_deck_tex := (overlay_mode == "natural" and not _sculpt_preview_active)
	for dmat: StandardMaterial3D in [landscape_deck_mat, landscape_deck_fade_mat]:
		if dmat != null:
			dmat.detail_enabled = want_deck_tex and canopy_deck_albedo_tex != null
			dmat.normal_enabled = want_deck_tex and canopy_deck_normal_tex != null

	# Layer 0B: Spatially chunked, symmetric two-pass emergent crown clusters:
	# - Pass 0 (slot 0): 1 broad smooth-shaded emergent cluster/cell for distant horizon chunks (>3.4 km 3D).
	# - Pass 1 (slots 1..4): all 4 symmetric 2x2 sub-quadrant clusters/cell for mid-range chunks (<=3.4 km 3D).
	var sub_m := field_cell_m * 0.5
	var quad_offsets: Array[Vector2] = [
		Vector2(0.50, 0.50),
		Vector2(0.24, 0.24),
		Vector2(0.76, 0.24),
		Vector2(0.24, 0.76),
		Vector2(0.76, 0.76),
	]
	for chunk: Dictionary in landscape_tier0_chunks:
		var cx0: int = int(chunk.cx0)
		var cy0: int = int(chunk.cy0)
		var cw: int = int(chunk.cw)
		var ch: int = int(chunk.ch)
		var b_xfs: Array[Transform3D] = []
		var b_cols: Array[Color] = []
		var a_xfs: Array[Transform3D] = []
		var a_cols: Array[Color] = []
		var p_xfs: Array[Transform3D] = []
		var p_cols: Array[Color] = []
		var c_min_y := INF
		var c_max_y := -INF
		for pass_idx in 2:
			var slot_start := 0 if pass_idx == 0 else 1
			var slot_end := 1 if pass_idx == 0 else quad_offsets.size()
			for cy in range(cy0, mini(field_rows, cy0 + ch)):
				var cell_n0 := float(cy) * field_cell_m
				for cx in range(cx0, mini(field_columns, cx0 + cw)):
					var i := cy * field_columns + cx
					if i >= n or cell_cov[i] <= 0.0:
						continue
					var cell_e0 := float(cx) * field_cell_m
					var bio_mg := float(biomass[i]) * mg_factor
					var density_f := cell_dens[i]
					var h_sc := cell_h[i]
					var sp_dom := int(dom[i])
					var sp_sec := int(sec[i]) if has_sec else -1
					var share_d := clampf(float(dom_share[i]), 0.35, 1.0) if has_sec else 1.0
					var col_dom := _landscape_cell_color(sp_dom, bio_mg, float(water[i]), float(fuel[i]) * mg_factor, int(ages[i]), max_bio, max_water, max_fuel, max_age)
					var col_sec := _landscape_cell_color(sp_sec, bio_mg, float(water[i]), float(fuel[i]) * mg_factor, int(ages[i]), max_bio, max_water, max_fuel, max_age) if sp_sec >= 0 else col_dom
					if _sculpt_preview_active and i < _sculpt_soil_classes.size():
						var sc_c := sc_pal[int(_sculpt_soil_classes[i]) % sc_pal.size()]
						col_dom = col_dom.lerp(sc_c, 0.72)
						col_sec = col_sec.lerp(sc_c, 0.72)
					for slot in range(slot_start, slot_end):
						var uid := i * 8 + slot
						var jx := (Specimen.plant_hash(uid, 1) - 0.5) * sub_m * 0.64
						var jz := (Specimen.plant_hash(uid, 2) - 0.5) * sub_m * 0.64
						var qoff := quad_offsets[slot]
						var te := clampf(cell_e0 + qoff.x * field_cell_m + jx, 1.0, extent.x - 1.0)
						var tn := clampf(cell_n0 + qoff.y * field_cell_m + jz, 1.0, extent.y - 1.0)
						var gy := _terrain_height_at(te, tn)
						var use_sec := sp_sec >= 0 and Specimen.plant_hash(uid, 3) >= share_d
						var sp_c := sp_sec if use_sec else sp_dom
						var guild := landscape_species_guilds[sp_c] if (sp_c >= 0 and sp_c < landscape_species_guilds.size()) else "broadleaf"
						var base_c := col_sec if use_sec else col_dom
						var lum := lerpf(0.88, 1.12, Specimen.plant_hash(uid, 9))
						var col := Color(clampf(base_c.r * lum, 0.0, 1.0), clampf(base_c.g * lum, 0.0, 1.0), clampf(base_c.b * lum, 0.0, 1.0), 1.0)
						var base_w := 0.72 if pass_idx == 0 else 0.56
						var w_sc := field_cell_m * lerpf(base_w * 0.90, base_w * 1.12, Specimen.plant_hash(uid, 6)) * lerpf(0.88, 1.08, clampf(density_f, 0.0, 1.0))
						var h_mul := lerpf(0.96, 1.24, Specimen.plant_hash(uid, 5)) if guild == "araucaria" else lerpf(0.82, 1.14, Specimen.plant_hash(uid, 5))
						var h_c := h_sc * h_mul
						c_min_y = minf(c_min_y, gy - 12.0)
						c_max_y = maxf(c_max_y, gy + h_c + 6.0)
						var yaw_c := Specimen.plant_hash(uid, 7) * TAU
						var xf := Transform3D(Basis(Vector3.UP, yaw_c) * Basis.from_scale(Vector3(w_sc, h_c, w_sc)), Vector3(te, gy + 1.2, -tn))
						match guild:
							"araucaria":
								a_xfs.append(xf)
								a_cols.append(col)
							"pioneer":
								p_xfs.append(xf)
								p_cols.append(col)
							_:
								b_xfs.append(xf)
								b_cols.append(col)
			if pass_idx == 0:
				chunk.coarse = {"broadleaf": b_xfs.size(), "araucaria": a_xfs.size(), "pioneer": p_xfs.size()}
		chunk.full = {"broadleaf": b_xfs.size(), "araucaria": a_xfs.size(), "pioneer": p_xfs.size()}
		var pad := field_cell_m * 0.65
		var x0 := maxf(0.0, float(cx0) * field_cell_m - pad)
		var x1 := minf(extent.x, float(cx0 + cw) * field_cell_m + pad)
		var n0 := maxf(0.0, float(cy0) * field_cell_m - pad)
		var n1 := minf(extent.y, float(cy0 + ch) * field_cell_m + pad)
		if c_min_y == INF:
			c_min_y = 0.0
			c_max_y = 40.0
		var box := AABB(Vector3(x0, c_min_y, -n1), Vector3(maxf(1.0, x1 - x0), maxf(10.0, c_max_y - c_min_y), maxf(1.0, n1 - n0)))
		chunk.bounds = box
		var mmi_map: Dictionary = chunk.mmi
		_fill_multimesh(mmi_map["broadleaf"], b_xfs, b_cols)
		_fill_multimesh(mmi_map["araucaria"], a_xfs, a_cols)
		_fill_multimesh(mmi_map["pioneer"], p_xfs, p_cols)
		for gkey in ["broadleaf", "araucaria", "pioneer"]:
			var mmi: MultiMeshInstance3D = mmi_map[gkey]
			mmi.multimesh.custom_aabb = box

func landscape_tier0_instance_count(guild := "") -> int:
	var total := 0
	for chunk: Dictionary in landscape_tier0_chunks:
		var mmi_map: Dictionary = chunk.mmi
		for gkey: String in ["broadleaf", "araucaria", "pioneer"]:
			if not guild.is_empty() and gkey != guild:
				continue
			var mmi: MultiMeshInstance3D = mmi_map[gkey]
			if mmi != null and mmi.visible:
				total += mmi.multimesh.visible_instance_count
	return total

func landscape_tier0_fade_chunk_count() -> int:
	var total := 0
	for chunk: Dictionary in landscape_tier0_chunks:
		var mmi_map: Dictionary = chunk.mmi
		var mmi: MultiMeshInstance3D = mmi_map["broadleaf"]
		if mmi != null and mmi.visible and mmi.material_override == landscape_tier0_fade_mat:
			total += 1
	return total

func _update_landscape_lod(force := false) -> void:
	if not is_cohort_landscape or landscape_tier0_chunks.is_empty() or camera == null or not plant_frame.has("landscape_biomass_mol_c"):
		return
	var frame := _landscape_source_frame(plant_frame)
	_build_landscape_watershed_relief(frame)
	var eye := camera.position
	var fwd := -camera.basis.z
	var is_persp := not orthographic
	var ortho_span := ortho_span_m()
	var view_ref_dist := ortho_span * 0.65 if not is_persp else (minf(_point_to_aabb_distance(eye, _landscape_bounds), orbit_distance) if _landscape_bounds.size.length_squared() > 0.0 else orbit_distance)
	if not force and not _landscape_tier0_dirty:
		var move_thresh := clampf(view_ref_dist * 0.025, 1.4, 22.0)
		if _landscape_lod_anchor.distance_to(eye) < move_thresh and _landscape_lod_forward.dot(fwd) > 0.996:
			return
	_landscape_lod_anchor = eye
	_landscape_lod_forward = fwd

	var tier2_radius := clampf((max_detail_distance if max_detail_distance < INF else 85.0) * 1.45, 55.0, 145.0)
	var t2_near := tier2_radius * 0.65
	var t2_handoff_near := tier2_radius * 0.60
	var t2_handoff_far := t2_near + (tier2_radius - t2_near) * 0.45
	if landscape_tier1_mat != null:
		landscape_tier1_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER if is_persp else BaseMaterial3D.DISTANCE_FADE_DISABLED
	if landscape_tier1_handoff_mat != null:
		landscape_tier1_handoff_mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER if is_persp else BaseMaterial3D.DISTANCE_FADE_DISABLED
		landscape_tier1_handoff_mat.distance_fade_min_distance = t2_handoff_near
		landscape_tier1_handoff_mat.distance_fade_max_distance = t2_handoff_far

	var planes := _camera_frustum_planes()
	var has_planes := planes.size() == 6
	var biomass: PackedFloat64Array = frame.landscape_biomass_mol_c
	var stems: PackedInt64Array = frame.landscape_stems
	var dom: PackedInt32Array = frame.landscape_dominant_species
	var sec: PackedInt32Array = frame.get("landscape_secondary_species", PackedInt32Array())
	var dom_share: PackedFloat32Array = frame.get("landscape_dominant_share", PackedFloat32Array())
	var water: PackedFloat64Array = frame.landscape_soil_water_m
	var fuel: PackedFloat64Array = frame.landscape_fuel_mol_c
	var ages: PackedInt32Array = frame.landscape_max_age_yr
	var n := mini(field_columns * field_rows, biomass.size())
	var has_sec := sec.size() == n and dom_share.size() == n
	var area_ha := field_cell_m * field_cell_m / 10000.0
	var mg_factor := 12.011e-6 / maxf(area_ha, 1e-6)
	var max_bio := 1.0
	var max_water := 0.001
	var max_fuel := 1.0
	var max_age := 10.0
	for i in n:
		max_bio = maxf(max_bio, float(biomass[i]) * mg_factor)
		max_water = maxf(max_water, float(water[i]))
		max_fuel = maxf(max_fuel, float(fuel[i]) * mg_factor)
		max_age = maxf(max_age, float(ages[i]))

	# 1. Rebuild continuous terrain-conformal Tier 0 deck + spatial emergent chunks ONLY when dirty.
	if _landscape_tier0_dirty:
		_rebuild_landscape_tier0(biomass, stems, dom, sec, dom_share, water, fuel, ages, n, mg_factor, max_bio, max_water, max_fuel, max_age)

	# 2. Per-cell true 3D Euclidean distance staging for Tier 1 (independent of camera height/pitch).
	var promoted_cells: Dictionary = {}
	var tier1_enter_radius := clampf(field_cell_m * 2.65, 380.0, 540.0)
	if not is_persp and ortho_span <= 460.0:
		tier1_enter_radius = maxf(tier1_enter_radius, ortho_span * 0.90)
	var nearest_cell_dist := INF
	var search_plan_ok := is_persp or ortho_span <= 720.0
	if search_plan_ok:
		# Any cell within 3D distance R of `eye` has horizontal distance <= R from `(eye.x, -eye.z)`,
		# so searching around `eye` in perspective (and `orbit_pivot` in orthogonal plan) is exact.
		var detail_center := eye if is_persp else orbit_pivot
		var cell_rad := ceili(tier1_enter_radius / maxf(field_cell_m, 1.0)) + 1
		var c_east := clampf(detail_center.x, 0.0, extent.x)
		var c_north := clampf(-detail_center.z, 0.0, extent.y)
		var ccx := clampi(floori(c_east / field_cell_m), 0, field_columns - 1)
		var ccy := clampi(floori(c_north / field_cell_m), 0, field_rows - 1)
		var cell_cands: Array = []
		for cy in range(maxi(0, ccy - cell_rad), mini(field_rows, ccy + cell_rad + 1)):
			for cx in range(maxi(0, ccx - cell_rad), mini(field_columns, ccx + cell_rad + 1)):
				var idx := cy * field_columns + cx
				if idx >= n or int(stems[idx]) <= 0 or float(biomass[idx]) * mg_factor < 0.2:
					continue
				var ce := (float(cx) + 0.5) * field_cell_m
				var cn := (float(cy) + 0.5) * field_cell_m
				var cpos := Vector3(ce, _terrain_height_at(ce, cn) + 16.0, -cn)
				var d_eye := eye.distance_to(cpos)
				var d_eval := d_eye if is_persp else detail_center.distance_to(cpos)
				if d_eval > tier1_enter_radius:
					continue
				if has_planes and not _sphere_in_frustum(planes, cpos, field_cell_m * 0.95):
					continue
				nearest_cell_dist = minf(nearest_cell_dist, d_eye)
				cell_cands.append([idx, d_eval, d_eye])
		cell_cands.sort_custom(func(a: Array, b: Array) -> bool: return float(a[1]) < float(b[1]))
		var max_promoted := 20 if not is_persp else 18
		for k in mini(cell_cands.size(), max_promoted):
			var c_idx: int = int(cell_cands[k][0])
			promoted_cells[c_idx] = true

	var has_close_detail := not promoted_cells.is_empty()
	if is_persp:
		var near_basis := nearest_cell_dist if nearest_cell_dist < INF else maxf(20.0, _point_to_aabb_distance(eye, _landscape_bounds))
		camera.near = clampf(near_basis * 0.008, 0.12, 6.0)
	if sun != null:
		var need_ls_shadows := user_shadows_enabled and has_close_detail
		if sun.shadow_enabled != need_ls_shadows:
			sun.shadow_enabled = need_ls_shadows

	# 3. Update canopy deck & each spatial Tier-0 chunk strictly by its true 3D camera distance.
	# Distant chunks (>520 m) stay pure opaque Early-Z; only nearby chunks cross-dissolve into Tier 1.
	var show_tier0 := is_persp or ortho_span > 460.0
	if landscape_canopy_deck != null:
		landscape_canopy_deck.visible = show_tier0 and landscape_canopy_deck.mesh != null
		landscape_canopy_deck.material_override = landscape_deck_fade_mat if (is_persp and has_close_detail) else landscape_deck_mat
	for chunk: Dictionary in landscape_tier0_chunks:
		var box: AABB = chunk.bounds
		var cdist := _point_to_aabb_distance(eye, box) if is_persp else ortho_span
		var use_fade := is_persp and cdist <= 520.0
		var use_coarse := (is_persp and cdist > 3400.0) or (not is_persp and ortho_span > 3800.0)
		var mat_for_chunk: StandardMaterial3D = landscape_tier0_fade_mat if use_fade else landscape_tier0_mat
		var mmi_map: Dictionary = chunk.mmi
		var counts: Dictionary = chunk.coarse if use_coarse else chunk.full
		for gkey: String in ["broadleaf", "araucaria", "pioneer"]:
			var t0_mmi: MultiMeshInstance3D = mmi_map[gkey]
			if t0_mmi != null:
				if t0_mmi.material_override != mat_for_chunk:
					t0_mmi.material_override = mat_for_chunk
				var want_n: int = int(counts.get(gkey, 0))
				t0_mmi.multimesh.visible_instance_count = mini(want_n, t0_mmi.multimesh.instance_count)
				t0_mmi.visible = show_tier0 and t0_mmi.multimesh.visible_instance_count > 0

	if not has_close_detail:
		_clear_landscape_close_detail()
		return

	# 3. Tier 1 (Mid Zoom individual trees) & Tier 2 (Close full-detail Specimen trees + understory shrubs).
	# Per-tree distance triggers + staggered pixel-dither handoff remove abrupt Tier 1 <-> Tier 2 pops.
	var allow_tier2 := is_persp or ortho_span <= 115.0
	var visible_trees: Array = []
	var tier2_tree_cands: Array = []
	var tier2_shrub_cands: Array = []
	var shrub_radius := minf(42.0, tier2_radius * 0.52)
	var want_shrubs := allow_tier2 and is_persp
	var sc_pal: Array[Color] = [Color("#b8894c"), Color("#688c4b"), Color("#4695a8"), Color("#9d76a8"), Color("#c4a852")]

	for c_idx: int in promoted_cells.keys():
		var cx := c_idx % field_columns
		var cy := c_idx / field_columns
		var bio_mg := float(biomass[c_idx]) * mg_factor
		var sp_dom := int(dom[c_idx])
		var sp_sec := int(sec[c_idx]) if has_sec else -1
		var share_d := clampf(float(dom_share[c_idx]), 0.35, 1.0) if has_sec else 1.0
		var col_dom := _landscape_cell_color(sp_dom, bio_mg, float(water[c_idx]), float(fuel[c_idx]) * mg_factor, int(ages[c_idx]), max_bio, max_water, max_fuel, max_age)
		var col_sec := _landscape_cell_color(sp_sec, bio_mg, float(water[c_idx]), float(fuel[c_idx]) * mg_factor, int(ages[c_idx]), max_bio, max_water, max_fuel, max_age) if sp_sec >= 0 else col_dom
		if _sculpt_preview_active and c_idx < _sculpt_soil_classes.size():
			var sc_c := sc_pal[int(_sculpt_soil_classes[c_idx]) % sc_pal.size()]
			col_dom = col_dom.lerp(sc_c, 0.72)
			col_sec = col_sec.lerp(sc_c, 0.72)
		var density_f := clampf(log(1.0 + bio_mg / 16.0) / log(1.0 + 160.0 / 16.0), 0.25, 1.30)
		var h_sc := clampf(18.0 + density_f * 20.0, 14.0, 42.0)
		var side_n := clampi(int(round(lerpf(8.0, 13.0, clampf(density_f, 0.0, 1.0)))), 7, 13)
		var spacing := field_cell_m / float(side_n)
		var cell_e0 := float(cx) * field_cell_m
		var cell_n0 := float(cy) * field_cell_m

		for gy in side_n:
			for gx in side_n:
				var local_k := gy * 16 + gx
				var uid := c_idx * 1024 + local_k
				var jx := (Specimen.plant_hash(uid, 1) - 0.5) * spacing * 0.80
				var jz := (Specimen.plant_hash(uid, 2) - 0.5) * spacing * 0.80
				var te := clampf(cell_e0 + (float(gx) + 0.5) * spacing + jx, 1.0, extent.x - 1.0)
				var tn := clampf(cell_n0 + (float(gy) + 0.5) * spacing + jz, 1.0, extent.y - 1.0)
				var ty := _terrain_height_at(te, tn)
				var pos := Vector3(te, ty, -tn)

				var g_roll := Specimen.plant_hash(uid, 3)
				var use_sec := sp_sec >= 0 and g_roll >= share_d
				var sp_t := sp_sec if use_sec else sp_dom
				var t_guild := landscape_species_guilds[sp_t] if (sp_t >= 0 and sp_t < landscape_species_guilds.size()) else "broadleaf"
				var t_col := col_sec if use_sec else col_dom
				if sp_sec < 0 and overlay_mode == "natural":
					# Pure single-species cell still retains minor natural understory variety.
					if t_guild == "araucaria" and g_roll > 0.72:
						t_guild = "broadleaf"
						t_col = t_col.lerp(Color("#3e7236"), 0.55)

				var h_tree := h_sc * lerpf(0.74, 1.12, Specimen.plant_hash(uid, 5))
				if t_guild == "araucaria":
					h_tree = h_sc * lerpf(0.88, 1.24, Specimen.plant_hash(uid, 5))
				elif t_guild == "pioneer":
					h_tree = h_sc * lerpf(0.58, 0.94, Specimen.plant_hash(uid, 5))
				elif Specimen.plant_hash(uid, 4) < 0.32:
					# Dense sub-canopy broadleaf stratum filling the middle forest story.
					h_tree = h_sc * lerpf(0.48, 0.76, Specimen.plant_hash(uid, 5))

				if has_planes and not _sphere_in_frustum(planes, pos + Vector3.UP * (h_tree * 0.5), h_tree * 0.78):
					continue

				if overlay_mode == "natural":
					var lum_t := lerpf(0.86, 1.14, Specimen.plant_hash(uid, 9))
					t_col = Color(clampf(t_col.r * lum_t, 0.0, 1.0), clampf(t_col.g * lum_t, 0.0, 1.0), clampf(t_col.b * lum_t, 0.0, 1.0), 1.0)

				var dist := eye.distance_to(pos) if is_persp else orbit_pivot.distance_to(pos)
				var rec := [uid, pos, te, tn, h_tree, t_guild, t_col, dist]
				visible_trees.append(rec)
				if allow_tier2:
					var cutoff := tier2_radius * (1.06 if landscape_specimens.has(uid) else 1.0)
					if dist <= cutoff:
						var score := dist * (0.86 if landscape_specimens.has(uid) else 1.0)
						tier2_tree_cands.append([rec, score])

		if want_shrubs:
			# Understory woody forest shrubs ease smoothly up in scale & pixel-dither as you approach.
			for sk in 24:
				var suid := c_idx * 1024 + 512 + sk
				var se := clampf(cell_e0 + Specimen.plant_hash(suid, 1) * field_cell_m, 1.0, extent.x - 1.0)
				var sn := clampf(cell_n0 + Specimen.plant_hash(suid, 2) * field_cell_m, 1.0, extent.y - 1.0)
				var sy := _terrain_height_at(se, sn)
				var spos := Vector3(se, sy, -sn)
				var sdist := eye.distance_to(spos)
				if sdist > shrub_radius:
					continue
				var sh := lerpf(1.4, 3.6, Specimen.plant_hash(suid, 5))
				if has_planes and not _sphere_in_frustum(planes, spos + Vector3.UP * (sh * 0.5), sh * 0.85):
					continue
				var scol := col_dom.lerp(Color("#3e7036"), 0.45) if overlay_mode == "natural" else col_dom
				var sscale := lerpf(0.22, 1.0, smoothstep(shrub_radius, shrub_radius * 0.52, sdist))
				var sscore := sdist * (0.86 if landscape_specimens.has(suid) else 1.0)
				tier2_shrub_cands.append([{
					"id": suid,
					"form": "Shrub",
					"position": spos,
					"east_m": se,
					"north_m": sn,
					"height_m": sh,
					"scale_factor": sscale,
					"area_m2": sh * sh * 0.85,
					"override_foliage_color": scol,
				}, sscore])

	# 4. Promote closest visible trees (+ understory shrubs) to real Specimen nodes, capped by detail_limit.
	var tier2_selected: Dictionary = {}
	if allow_tier2:
		tier2_shrub_cands.sort_custom(func(a: Array, b: Array) -> bool: return float(a[1]) < float(b[1]))
		var shrub_budget := mini(tier2_shrub_cands.size(), mini(10, detail_limit / 4)) if want_shrubs else 0
		var tree_budget := maxi(0, detail_limit - shrub_budget)
		tier2_tree_cands.sort_custom(func(a: Array, b: Array) -> bool: return float(a[1]) < float(b[1]))
		for k in mini(tier2_tree_cands.size(), tree_budget):
			var rec: Array = tier2_tree_cands[k][0]
			var uid: int = int(rec[0])
			var t_guild: String = str(rec[5])
			var h_tree: float = float(rec[4])
			tier2_selected[uid] = {
				"id": uid,
				"form": "Tree",
				"canopy_guild": "hardwood" if t_guild == "broadleaf" else t_guild,
				"position": rec[1],
				"east_m": float(rec[2]),
				"north_m": float(rec[3]),
				"height_m": h_tree,
				"area_m2": h_tree * h_tree * 0.65,
				"override_foliage_color": rec[6],
				"_cam_dist": float(rec[7]),
			}
		for k in shrub_budget:
			var sdict: Dictionary = tier2_shrub_cands[k][0]
			tier2_selected[int(sdict.id)] = sdict

	# 5. Submit non-promoted trees to Tier 1 MultiMeshes, transitioning Tier 2 trees to Tier 1
	# visual handoff, and ALL trees without a solid close Specimen shadow to opaque SHADOWS_ONLY MultiMeshes.
	var t1_b_xfs: Array[Transform3D] = []
	var t1_b_cols: Array[Color] = []
	var t1_a_xfs: Array[Transform3D] = []
	var t1_a_cols: Array[Color] = []
	var t1_p_xfs: Array[Transform3D] = []
	var t1_p_cols: Array[Color] = []
	var h1_b_xfs: Array[Transform3D] = []
	var h1_b_cols: Array[Color] = []
	var h1_a_xfs: Array[Transform3D] = []
	var h1_a_cols: Array[Color] = []
	var h1_p_xfs: Array[Transform3D] = []
	var h1_p_cols: Array[Color] = []
	var s1_b_xfs: Array[Transform3D] = []
	var s1_b_cols: Array[Color] = []
	var s1_a_xfs: Array[Transform3D] = []
	var s1_a_cols: Array[Color] = []
	var s1_p_xfs: Array[Transform3D] = []
	var s1_p_cols: Array[Color] = []
	var shadow_xfs: Array[Transform3D] = []
	var shadow_cols: Array[Color] = []
	var tuft_xfs: Array[Transform3D] = []
	var tuft_cols: Array[Color] = []
	var fern_xfs: Array[Transform3D] = []
	var fern_cols: Array[Color] = []
	var log_xfs: Array[Transform3D] = []
	var log_cols: Array[Color] = []
	var show_ground_accents := (overlay_mode == "natural")
	# Distance-staged 3D forest floor flora (ferns, fallen mossy logs, and floor sedge tufts)
	# evaluated strictly by 3D camera distance and view frustum inside promoted cells.
	if show_ground_accents and (is_persp or ortho_span <= 95.0):
		var floor_cell_cutoff := field_cell_m * 0.85 + 84.0
		var scls_floor: PackedInt32Array = frame.get("landscape_soil_class", PackedInt32Array())
		for c_idx: int in promoted_cells.keys():
			var cx := c_idx % field_columns
			var cy := c_idx / field_columns
			var cell_e0 := float(cx) * field_cell_m
			var cell_n0 := float(cy) * field_cell_m
			var c_mid_e := cell_e0 + field_cell_m * 0.5
			var c_mid_n := cell_n0 + field_cell_m * 0.5
			var c_mid := Vector3(c_mid_e, _terrain_height_at(c_mid_e, c_mid_n), -c_mid_n)
			if is_persp and eye.distance_to(c_mid) > floor_cell_cutoff:
				continue
			var sc_c := int(scls_floor[c_idx]) if c_idx < scls_floor.size() else 1
			var bio_mg := float(biomass[c_idx]) * mg_factor
			var fuel_mg := float(fuel[c_idx]) * mg_factor
			var sc_is_sandy := false
			var sc_fert_f := 0.80
			if sc_c >= 0 and sc_c < landscape_soil_meta.size():
				var sc_md: Dictionary = landscape_soil_meta[sc_c]
				sc_fert_f = float(sc_md.get("fertility", 0.80))
				sc_is_sandy = str(sc_md.get("texture", "")).to_lower().contains("sand") or str(sc_md.get("name", "")).to_lower().contains("sand")
			var has_wood_canopy := int(stems[c_idx]) > 0 and bio_mg >= 2.0
			var fern_count := 0
			if has_wood_canopy and not sc_is_sandy and sc_fert_f >= 0.38:
				fern_count = 44 if sc_c == 2 else (34 if sc_c == 1 else 24)
			var log_count := 0
			if fuel_mg >= 0.8 and not sc_is_sandy:
				log_count = clampi(int(round(3.0 + fuel_mg * 0.85)), 2, 16)
			var floor_tuft_count := 0 if (sc_is_sandy and not has_wood_canopy) else (36 if has_wood_canopy else 12)
			# 1. Arching rainforest ferns (fade & scale smoothly in from 78 m -> 36 m 3D distance)
			for fk in fern_count:
				var fuid := c_idx * 2048 + 100 + fk
				var fe := clampf(cell_e0 + Specimen.plant_hash(fuid, 1) * field_cell_m, 1.0, extent.x - 1.0)
				var fn := clampf(cell_n0 + Specimen.plant_hash(fuid, 2) * field_cell_m, 1.0, extent.y - 1.0)
				var fpos := Vector3(fe, _terrain_height_at(fe, fn), -fn)
				var fdist := eye.distance_to(fpos)
				if is_persp and fdist > 78.0:
					continue
				if has_planes and not _sphere_in_frustum(planes, fpos + Vector3.UP * 0.6, 1.8):
					continue
				var dist_scale := 1.0 if not is_persp else smoothstep(78.0, 36.0, fdist)
				if dist_scale <= 0.04:
					continue
				var nrm := _terrain_normal_at(fe, fn)
				var align := Basis(Quaternion(Vector3.UP, nrm))
				var fsc := lerpf(0.85, 1.75, Specimen.plant_hash(fuid, 5)) * dist_scale
				var fyaw := Specimen.plant_hash(fuid, 7) * TAU
				fern_xfs.append(Transform3D(align * Basis(Vector3.UP, fyaw) * Basis.from_scale(Vector3(fsc, fsc * lerpf(0.82, 1.16, Specimen.plant_hash(fuid, 6)), fsc)), fpos - nrm * 0.02))
				var lum := lerpf(0.80, 1.14, Specimen.plant_hash(fuid, 9))
				fern_cols.append(Color(clampf(0.94 * lum, 0.0, 1.0), clampf(1.0 * lum, 0.0, 1.0), clampf(0.86 * lum, 0.0, 1.0), 1.0))
			# 2. Weathered mossy fallen deadwood logs (proportional to stand fuel load, 72 m -> 38 m)
			for lk in log_count:
				var luid := c_idx * 2048 + 400 + lk
				var le := clampf(cell_e0 + Specimen.plant_hash(luid, 1) * field_cell_m, 2.0, extent.x - 2.0)
				var ln := clampf(cell_n0 + Specimen.plant_hash(luid, 2) * field_cell_m, 2.0, extent.y - 2.0)
				var lpos := Vector3(le, _terrain_height_at(le, ln), -ln)
				var ldist := eye.distance_to(lpos)
				if is_persp and ldist > 72.0:
					continue
				if has_planes and not _sphere_in_frustum(planes, lpos + Vector3.UP * 0.25, 2.6):
					continue
				var l_fade := 1.0 if not is_persp else smoothstep(72.0, 38.0, ldist)
				if l_fade <= 0.05:
					continue
				var nrm := _terrain_normal_at(le, ln)
				var align := Basis(Quaternion(Vector3.UP, nrm))
				var l_len := lerpf(2.0, 4.8, Specimen.plant_hash(luid, 5)) * l_fade
				var l_rad := lerpf(1.3, 2.6, Specimen.plant_hash(luid, 6)) * lerpf(0.85, 1.25, clampf(bio_mg / 140.0, 0.0, 1.0)) * l_fade
				var lyaw := Specimen.plant_hash(luid, 7) * TAU
				log_xfs.append(Transform3D(align * Basis(Vector3.UP, lyaw) * Basis.from_scale(Vector3(l_len, l_rad, l_rad)), lpos - nrm * 0.03))
				var llum := lerpf(0.82, 1.12, Specimen.plant_hash(luid, 9))
				log_cols.append(Color(clampf(llum, 0.0, 1.0), clampf(llum, 0.0, 1.0), clampf(llum * 0.96, 0.0, 1.0), 1.0))
			# 3. Understory floor sedge/moss tufts distributed across the forest floor (48 m -> 22 m)
			for tk in floor_tuft_count:
				var tuid := c_idx * 2048 + 700 + tk
				var te_f := clampf(cell_e0 + Specimen.plant_hash(tuid, 1) * field_cell_m, 1.0, extent.x - 1.0)
				var tn_f := clampf(cell_n0 + Specimen.plant_hash(tuid, 2) * field_cell_m, 1.0, extent.y - 1.0)
				var tpos := Vector3(te_f, _terrain_height_at(te_f, tn_f), -tn_f)
				var tdist := eye.distance_to(tpos)
				if is_persp and tdist > 48.0:
					continue
				if has_planes and not _sphere_in_frustum(planes, tpos + Vector3.UP * 0.3, 1.1):
					continue
				var t_fade := 1.0 if not is_persp else smoothstep(48.0, 22.0, tdist)
				if t_fade <= 0.05:
					continue
				var nrm := _terrain_normal_at(te_f, tn_f)
				var align := Basis(Quaternion(Vector3.UP, nrm))
				var tsc := lerpf(1.0, 2.1, Specimen.plant_hash(tuid, 5)) * t_fade
				tuft_xfs.append(Transform3D(align * Basis(Vector3.UP, Specimen.plant_hash(tuid, 7) * TAU) * Basis.from_scale(Vector3(tsc, tsc, tsc)), tpos))
				var tlum := lerpf(0.76, 1.08, Specimen.plant_hash(tuid, 9))
				tuft_cols.append(Color(clampf(0.86 * tlum, 0.0, 1.0), clampf(0.95 * tlum, 0.0, 1.0), clampf(0.78 * tlum, 0.0, 1.0), 1.0))
	for rec: Array in visible_trees:
		var uid: int = int(rec[0])
		var pos: Vector3 = rec[1]
		var te: float = float(rec[2])
		var tn: float = float(rec[3])
		var h_tree: float = float(rec[4])
		var t_guild: String = str(rec[5])
		var t_col: Color = rec[6]
		var dist: float = float(rec[7])
		var is_t2 := tier2_selected.has(uid)
		var is_solid_t2 := is_t2 and (not is_persp or dist <= t2_handoff_near)
		if not is_solid_t2:
			var heading := fmod(float(uid) * 2.4, TAU)
			var sx := lerpf(1.04, 1.44, Specimen.plant_hash(uid, 7))
			var sz := lerpf(1.04, 1.44, Specimen.plant_hash(uid, 13))
			var xf := Transform3D(Basis(Vector3.UP, heading).scaled(Vector3(h_tree * sx, h_tree, h_tree * sz)), pos)
			if is_t2:
				match t_guild:
					"araucaria":
						h1_a_xfs.append(xf)
						h1_a_cols.append(t_col)
					"pioneer":
						h1_p_xfs.append(xf)
						h1_p_cols.append(t_col)
					_:
						h1_b_xfs.append(xf)
						h1_b_cols.append(t_col)
			else:
				match t_guild:
					"araucaria":
						t1_a_xfs.append(xf)
						t1_a_cols.append(t_col)
					"pioneer":
						t1_p_xfs.append(xf)
						t1_p_cols.append(t_col)
					_:
						t1_b_xfs.append(xf)
						t1_b_cols.append(t_col)
			if dist <= 345.0:
				match t_guild:
					"araucaria":
						s1_a_xfs.append(xf)
						s1_a_cols.append(Color.WHITE)
					"pioneer":
						s1_p_xfs.append(xf)
						s1_p_cols.append(Color.WHITE)
					_:
						s1_b_xfs.append(xf)
						s1_b_cols.append(Color.WHITE)
		if show_ground_accents and dist <= SHADOW_MAX_DISTANCE * 1.4:
			var normal := _terrain_normal_at(te, tn)
			var align := Basis(Quaternion(Vector3.UP, normal))
			var diam := clampf(h_tree * 0.56, 3.0, 16.0)
			var sf := clampf(1.0 - maxf(0.0, dist - 55.0) / 40.0, 0.0, 1.0)
			shadow_xfs.append(Transform3D(align * Basis.from_scale(Vector3(diam, 1.0, diam)), pos + normal * 0.05))
			shadow_cols.append(Color(1.0, 1.0, 1.0, 0.78 * sf))
			if dist <= TUFT_MAX_DISTANCE * 1.25:
				var tf := clampf(1.0 - maxf(0.0, dist - 24.0) / 14.0, 0.0, 1.0)
				for k in 4:
					var sv := float(uid * 19 + k * 7)
					var az := float(k) * TAU / 4.0 + fposmod(sin(sv * 12.9898) * 43758.5453, 1.0) * 1.1
					var r_off := lerpf(0.5, 2.2, fposmod(sin(sv * 78.233) * 28461.71, 1.0))
					var w_off := align * Vector3(cos(az) * r_off, 0.0, sin(az) * r_off)
					var sc := clampf(1.4 * tf * lerpf(0.8, 1.3, fposmod(sv * 0.618, 1.0)), 0.2, 2.2)
					tuft_xfs.append(Transform3D(align * Basis(Vector3.UP, fposmod(sv * 2.4, TAU)) * Basis.from_scale(Vector3(sc, sc, sc)), pos + w_off))
					tuft_cols.append(Color(0.92, 0.98, 0.88, 1.0))

	_fill_multimesh(landscape_tier1_broadleaf, t1_b_xfs, t1_b_cols)
	_fill_multimesh(landscape_tier1_araucaria, t1_a_xfs, t1_a_cols)
	_fill_multimesh(landscape_tier1_pioneer, t1_p_xfs, t1_p_cols)
	_fill_multimesh(landscape_tier1_handoff_broadleaf, h1_b_xfs, h1_b_cols)
	_fill_multimesh(landscape_tier1_handoff_araucaria, h1_a_xfs, h1_a_cols)
	_fill_multimesh(landscape_tier1_handoff_pioneer, h1_p_xfs, h1_p_cols)
	_fill_multimesh(landscape_shadow_broadleaf, s1_b_xfs, s1_b_cols)
	_fill_multimesh(landscape_shadow_araucaria, s1_a_xfs, s1_a_cols)
	_fill_multimesh(landscape_shadow_pioneer, s1_p_xfs, s1_p_cols)
	if ground_shadows != null:
		_fill_multimesh(ground_shadows, shadow_xfs, shadow_cols)
	if ground_tufts != null:
		_fill_multimesh(ground_tufts, tuft_xfs, tuft_cols)
	if landscape_ferns != null:
		_fill_multimesh(landscape_ferns, fern_xfs, fern_cols)
	if landscape_floor_logs != null:
		_fill_multimesh(landscape_floor_logs, log_xfs, log_cols)

	# 6. Reconcile pooled Tier 2 Specimen nodes (reusing matching kinds to avoid alloc/free churn).
	var outgoing: Dictionary = {}
	for uid in landscape_specimens.keys():
		if not tier2_selected.has(uid):
			var model: Node3D = landscape_specimens[uid]
			if not outgoing.has(model.kind):
				outgoing[model.kind] = []
			outgoing[model.kind].append(model)
			landscape_specimens.erase(uid)
	for uid in tier2_selected:
		var p_dict: Dictionary = tier2_selected[uid]
		var kind: String = Specimen.kind_for(p_dict)
		if landscape_specimens.has(uid) and landscape_specimens[uid].kind != kind:
			landscape_specimens[uid].queue_free()
			landscape_specimens.erase(uid)
		var model: Node3D
		if landscape_specimens.has(uid):
			model = landscape_specimens[uid]
		else:
			if outgoing.has(kind) and not outgoing[kind].is_empty():
				model = outgoing[kind].pop_back()
			else:
				model = Specimen.new()
				$View.add_child(model)
				model.configure(p_dict)
			landscape_specimens[uid] = model
		model.update_pose(p_dict, frame)
		model.apply_physiology_tint(p_dict, overlay_mode)
		var d_cam: float = float(p_dict.get("_cam_dist", eye.distance_to(p_dict.position)))
		var is_shrub := str(p_dict.form) == "Shrub"
		var is_fading: bool = is_persp and (d_cam > (shrub_radius * 0.56 if is_shrub else t2_handoff_near))
		if model.has_method("set_distance_fade"):
			if is_fading:
				if is_shrub:
					model.set_distance_fade(shrub_radius * 0.62, shrub_radius)
				else:
					model.set_distance_fade(t2_near, tier2_radius)
			else:
				model.set_distance_fade(0.0, 0.0)
		if model.has_method("set_shadow_casting"):
			# Never let a dither-fading Specimen cast shadows; opaque shadow proxy covers it cleanly.
			model.set_shadow_casting(not is_fading)
	for models in outgoing.values():
		for m: Node3D in models:
			m.queue_free()

func apply_overlay(frame: Dictionary) -> void:
	if frame.is_empty():
		return
	last_overlay_legend = {}
	if is_cohort_landscape and frame.has("landscape_biomass_mol_c"):
		_apply_landscape_overlay(frame)
		return
	if overlay_mode.begins_with("soil_layer_"):
		var idx := overlay_mode.substr("soil_layer_".length()).to_int()
		if frame.get("soil_layers") != null:
			var hi := 0.0001
			for patch in field_patches:
				var vals: PackedFloat64Array = frame.soil_layers.water_window_m(idx, patch.rect.position.x, patch.rect.position.y, patch.rect.size.x, patch.rect.size.y)
				for v in vals:
					hi = maxf(hi, v)
			update_field(frame, FIRST_SOIL_LAYER + idx, hi)
			last_overlay_legend = {
				"mode": overlay_mode,
				"title": "Soil Layer %d Water" % (idx + 1),
				"min_label": "0.0 mm",
				"max_label": "%.1f mm" % (hi * 1000.0),
				"low_color": Color("#23312e"),
				"high_color": Color("#71c6e8"),
			}
		else:
			update_field(frame, 0, 1.0)
	else:
		match overlay_mode:
			"water":
				var hi := 0.0001
				for v in frame.water_m:
					hi = maxf(hi, v)
				update_field(frame, 2, hi)
				last_overlay_legend = {
					"mode": "water",
					"title": "Soil Water Depth",
					"min_label": "0.0 mm",
					"max_label": "%.1f mm" % (hi * 1000.0),
					"low_color": Color("#23312e"),
					"high_color": Color("#71c6e8"),
				}
			"nitrogen":
				if frame.mineral_n.is_empty():
					update_field(frame, 0, 1.0)
					last_overlay_legend = {
						"mode": "nitrogen",
						"title": "Mineral Nitrogen",
						"min_label": "Unavailable",
						"max_label": "—",
						"low_color": Color("#23312e"),
						"high_color": Color("#97dca0"),
					}
				else:
					var hi := 0.001
					for v in frame.mineral_n:
						hi = maxf(hi, v)
					update_field(frame, MINERAL_N, hi)
					last_overlay_legend = {
						"mode": "nitrogen",
						"title": "Surface Mineral N",
						"min_label": "0 mg/m²",
						"max_label": "%.0f mg/m²" % hi,
						"low_color": Color("#23312e"),
						"high_color": Color("#97dca0"),
					}
			"organic":
				var org_vals: PackedFloat64Array = frame.get("active_topsoil_c_m2", PackedFloat64Array())
				if org_vals.is_empty():
					update_field(frame, 0, 1.0)
					last_overlay_legend = {
						"mode": "organic",
						"title": "Soil Organic Matter (C)",
						"min_label": "Unavailable",
						"max_label": "—",
						"low_color": Color("#342c24"),
						"high_color": Color("#d49a4a"),
					}
				else:
					var hi := 10.0
					for v in org_vals:
						hi = maxf(hi, float(v))
					update_field(frame, ORGANIC_C_LAYER, hi)
					last_overlay_legend = {
						"mode": "organic",
						"title": "Soil Organic Carbon (Topsoil)",
						"min_label": "0 mol C/m² (Barren)",
						"max_label": "%.0f mol C/m²" % hi,
						"low_color": Color("#342c24"),
						"high_color": Color("#d49a4a"),
					}
			"residue_n":
				if frame.residue_n.is_empty():
					update_field(frame, 0, 1.0)
					last_overlay_legend = {
						"mode": "residue_n",
						"title": "Organic Residue N",
						"min_label": "Unavailable",
						"max_label": "—",
						"low_color": Color("#23312e"),
						"high_color": Color("#deab7c"),
					}
				else:
					var hi := 0.001
					for v in frame.residue_n:
						hi = maxf(hi, v)
					update_field(frame, RESIDUE_N, hi)
					last_overlay_legend = {
						"mode": "residue_n",
						"title": "Organic Residue N",
						"min_label": "0 mg/m²",
						"max_label": "%.0f mg/m²" % hi,
						"low_color": Color("#23312e"),
						"high_color": Color("#deab7c"),
					}
			"ppfd":
				var hi := 1.0
				for v in frame.ppfd:
					hi = maxf(hi, v)
				update_field(frame, 1, hi)
				last_overlay_legend = {
					"mode": "ppfd",
					"title": "Surface Sunlight (PPFD)",
					"min_label": "0 µmol m⁻² s⁻¹",
					"max_label": "%.0f µmol m⁻² s⁻¹" % hi,
					"low_color": Color("#23312e"),
					"high_color": Color("#ece083"),
				}
			"below_crowns":
				if frame.below_crowns.is_empty():
					update_field(frame, 0, 1.0)
					last_overlay_legend = {
						"mode": "below_crowns",
						"title": "Under-Canopy Light",
						"min_label": "Unavailable",
						"max_label": "—",
						"low_color": Color("#23312e"),
						"high_color": Color("#ece083"),
					}
				else:
					var hi := 1.0
					for v in frame.below_crowns:
						hi = maxf(hi, v)
					update_field(frame, 3, hi)
					last_overlay_legend = {
						"mode": "below_crowns",
						"title": "Under-Canopy Light",
						"min_label": "0 µmol m⁻² s⁻¹",
						"max_label": "%.0f µmol m⁻² s⁻¹" % hi,
						"low_color": Color("#23312e"),
						"high_color": Color("#ece083"),
					}
			"seeds":
				var hi := 1.0
				var cells_with_seeds := 0
				for v in frame.get("seeds_by_cell", PackedInt64Array()):
					if v > 0:
						cells_with_seeds += 1
						hi = maxf(hi, float(v))
				update_field(frame, SEEDS_LAYER, hi)
				last_overlay_legend = {
					"mode": "seeds",
					"title": "Soil Seed Bank (%d cells)" % cells_with_seeds,
					"min_label": "0 seeds",
					"max_label": "%d seeds/cell" % int(round(hi)) if cells_with_seeds > 0 else "Empty",
					"low_color": Color("#202e29"),
					"high_color": Color("#6ee0b8"),
				}
			"groundcover":
				update_field(frame, GROUNDCOVER_LAYER, 1.0)
				var has_gc := frame.has("groundcover_cover")
				last_overlay_legend = {
					"mode": "groundcover",
					"title": "Clonal Grass Sward & Mulch",
					"min_label": "Bare / Mulch" if has_gc else "Inactive",
					"max_label": "100% Turf Cover" if has_gc else "—",
					"low_color": Color("#c9944c"),
					"high_color": Color("#69c85e"),
				}
			"stress":
				update_field(frame, 0, 1.0)
				last_overlay_legend = {
					"mode": "stress",
					"title": "Plant Health & Stress",
					"min_label": "Healthy",
					"max_label": "Critical Stress",
					"low_color": Color("#6eb055"),
					"high_color": Color("#d9534f"),
				}
			_:
				update_field(frame, 0, 1.0)
	if not plant_frame.is_empty():
		update_specimens(true)
		_update_ground_details(plant_frame, true)
		_update_grass_sward(plant_frame, true)

func is_valid_overlay_mode(mode: String) -> bool:
	if is_cohort_landscape:
		return mode in ["natural", "biomass", "water", "fuel", "age"]
	if mode == "below_crowns":
		return has_crown_grid
	if mode in ["natural", "water", "nitrogen", "organic", "stress", "groundcover", "ppfd", "residue_n", "seeds"]:
		return true
	if mode.begins_with("soil_layer_"):
		var suffix := mode.substr("soil_layer_".length())
		if suffix.is_valid_int():
			var idx := suffix.to_int()
			return soil_layer_count > 1 and idx >= 0 and idx < soil_layer_count
	return false

func set_overlay_mode(mode: String, frame: Dictionary = {}) -> void:
	if not is_valid_overlay_mode(mode):
		return
	overlay_mode = mode
	if not frame.is_empty():
		plant_frame = frame
	if not plant_frame.is_empty():
		apply_overlay(plant_frame)

func _update_specimen_lod_tiers(detailed: Dictionary) -> void:
	if camera == null:
		return
	var is_persp := camera.projection == Camera3D.PROJECTION_PERSPECTIVE
	var cam_pos := camera.position if is_persp else orbit_pivot
	var use_fade := (is_persp and max_detail_distance < INF)
	var fade_far := max_detail_distance if use_fade else 0.0
	var fade_near := max_detail_distance * 0.68 if use_fade else 0.0
	var handoff_boundary := max_detail_distance * 0.64 if use_fade else 0.0
	for id in specimens:
		var model: Node3D = specimens[id]
		var p: Dictionary = detailed.get(id, {})
		if p.is_empty():
			continue
		var dist := cam_pos.distance_to(p.position) if is_persp else maxf(orbit_distance * 0.65, cam_pos.distance_to(p.position))
		# Only activate pixel-dither on plants strictly outside handoff_boundary (inside it they are
		# 100% solid with dither OFF and cast their own crisp non-dithered shadows).
		var is_fading: bool = use_fade and int(id) != selected_plant and dist > handoff_boundary
		if model.has_method("set_distance_fade"):
			if is_fading:
				model.set_distance_fade(fade_near, fade_far)
			else:
				model.set_distance_fade(0.0, 0.0)
		if model.has_method("set_shadow_casting"):
			model.set_shadow_casting(not is_fading)
		if max_detail_distance < INF and model.has_method("set_detail_blend"):
			var blend := 1.0 if id == selected_plant else clampf(1.0 - (dist - LOD_BLEND_NEAR) / (LOD_BLEND_FAR - LOD_BLEND_NEAR), 0.0, 1.0)
			model.set_detail_blend(blend)

func update_specimens(pose_changed: bool = true) -> void:
	if is_cohort_landscape:
		return
	var candidates := []
	var planes := _camera_frustum_planes()
	var has_planes := planes.size() == 6
	var is_perspective := camera.projection == Camera3D.PROJECTION_PERSPECTIVE
	var view_span_per_metre := 2.0*tan(deg_to_rad(camera.fov)*0.5)
	var plan_zoomed_out := (not is_perspective and max_detail_distance < INF and camera.size > maxf(max_detail_distance * 1.35, 90.0))
	if pose_changed:
		distant.index_plants(plant_frame.plants, extent, enable_sward)
	for tile: StandTiles.Tile in distant.tiles.values():
		if has_planes and not tile.intersects_view(planes):
			continue
		for p in tile.plants:
			var position_m: Vector3 = p.position
			var visibility_radius: float = p.height_m
			if p.has("crown_survey"):
				var survey: Dictionary = p.crown_survey
				visibility_radius = maxf(visibility_radius, Vector2(maxf(survey.east_m, survey.west_m), maxf(survey.north_m, survey.south_m)).length() + 0.5 * p.height_m)
			var center: Vector3 = position_m + Vector3.UP * (0.5 * p.height_m)
			if has_planes and not _sphere_in_frustum(planes, center, visibility_radius):
				continue
			var size_ratio: float = p.height_m / maxf(camera.size, 0.001)
			var cam_dist := camera.position.distance_to(position_m)
			if is_perspective:
				var depth := -camera.basis.z.dot(center - camera.position)
				size_ratio = p.height_m / (view_span_per_metre * maxf(depth, camera.near))
				if max_detail_distance < INF and p.id != selected_plant:
					var dist_cutoff := max_detail_distance * (1.12 if specimens.has(p.id) else 1.0)
					if cam_dist > dist_cutoff:
						continue
			elif plan_zoomed_out and p.id != selected_plant:
				continue
			var priority := size_ratio * (DETAIL_RETENTION if specimens.has(p.id) else 1.0)
			if p.id == selected_plant or priority >= detail_entry_ratio or (not is_perspective and not plan_zoomed_out and plant_frame.plants.size() <= detail_limit):
				candidates.append([p, INF if p.id == selected_plant else priority])
	candidates.sort_custom(func(a,b): return a[0].id<b[0].id if a[1]==b[1] else a[1]>b[1])
	var detailed := {}
	for i in mini(candidates.size(),detail_limit):
		var plant: Dictionary = candidates[i][0]
		detailed[plant.id] = plant

	# Compute staggered StandLOD handoff overlap band so coarse silhouettes dissolve smoothly
	# while detailed Specimens solidify in front of them, with exactly one opaque shadow caster
	# at every distance (StandLOD handoff shadow proxy > handoff_boundary; solid Specimen <= it).
	var use_handoff := is_perspective and max_detail_distance < INF
	var spec_fade_near := max_detail_distance * 0.68 if use_handoff else 0.0
	var coarse_fade_near := max_detail_distance * 0.64 if use_handoff else 0.0
	var coarse_fade_far := (spec_fade_near + (max_detail_distance - spec_fade_near) * 0.45) if use_handoff else 0.0
	var handoff_ids: Dictionary = {}
	if use_handoff:
		for id in detailed:
			if id == selected_plant:
				continue
			var dp: Dictionary = detailed[id]
			if camera.position.distance_to(dp.position) > coarse_fade_near:
				handoff_ids[id] = true

	var dirty_tiles := {}
	if not pose_changed:
		for id in _last_site_handoff_ids:
			if not handoff_ids.has(id) and distant.tile_for_id.has(id):
				dirty_tiles[distant.tile_for_id[id]] = true
		for id in handoff_ids:
			if not _last_site_handoff_ids.has(id) and distant.tile_for_id.has(id):
				dirty_tiles[distant.tile_for_id[id]] = true
	_last_site_handoff_ids = handoff_ids

	if not pose_changed and detailed.size()==specimens.size() and detailed.keys().all(func(id): return specimens.has(id)):
		_update_specimen_lod_tiers(detailed)
		for tile: StandTiles.Tile in dirty_tiles.keys():
			tile.update_distant(detailed, overlay_mode, handoff_ids, coarse_fade_near, coarse_fade_far, layout_leaf_profiles)
		return
	# Detailed geometry depends on form. Reassign outgoing models of the same form
	# during this refresh, then release all leftovers.
	var outgoing := {}
	for id in specimens.keys():
		if not detailed.has(id):
			if not pose_changed:
				dirty_tiles[distant.tile_for_id[id]] = true
			var model: Node3D = specimens[id]
			if not outgoing.has(model.kind):
				outgoing[model.kind] = []
			outgoing[model.kind].append(model)
			specimens.erase(id)
	for p: Dictionary in detailed.values():
		var kind: String = Specimen.kind_for(p, layout_leaf_profiles)
		if p.has("woody_profile"):
			kind = "Woody"
		elif p.has("crown_survey"):
			kind = "Surveyed"
		if specimens.has(p.id) and specimens[p.id].kind!=kind:
			specimens[p.id].queue_free()
			specimens.erase(p.id)
		if not specimens.has(p.id):
			if not pose_changed:
				dirty_tiles[distant.tile_for_id[p.id]] = true
			var model: Node3D
			if outgoing.has(kind) and not outgoing[kind].is_empty():
				model = outgoing[kind].pop_back()
			else:
				match kind:
					"Woody": model = WoodySpecimen.new()
					"Surveyed": model = SurveyedSpecimen.new()
					_: model = Specimen.new()
				$View.add_child(model)
				model.configure(p, layout_leaf_profiles)
			specimens[p.id] = model
			model.update_pose(p,plant_frame)
			if model.has_method("apply_physiology_tint"):
				model.apply_physiology_tint(p, overlay_mode)
		elif pose_changed:
			specimens[p.id].update_pose(p,plant_frame)
			if specimens[p.id].has_method("apply_physiology_tint"):
				specimens[p.id].apply_physiology_tint(p, overlay_mode)
	_update_specimen_lod_tiers(detailed)
	for models in outgoing.values():
		for model in models:
			model.queue_free()
	for tile: StandTiles.Tile in (distant.tiles.values() if pose_changed else dirty_tiles.keys()):
		tile.update_distant(detailed, overlay_mode, handoff_ids, coarse_fade_near, coarse_fade_far, layout_leaf_profiles)

func _detail_eye() -> Vector3:
	if camera == null:
		return Vector3(extent.x * 0.5, 0.0, -extent.y * 0.5)
	if orthographic:
		return orbit_pivot
	return camera.position

func _update_ground_details(frame: Dictionary, force := false) -> void:
	if is_cohort_landscape or ground_shadows == null or ground_tufts == null:
		return
	var show_accents := (overlay_mode == "natural" and not frame.is_empty())
	ground_shadows.visible = show_accents
	ground_tufts.visible = show_accents
	if not show_accents:
		return
	var eye := _detail_eye()
	var fwd := -camera.basis.z if camera != null else Vector3.FORWARD
	if not force and detail_anchor.distance_to(eye) < 1.8 and detail_forward.dot(fwd) > 0.992:
		return
	detail_anchor = eye
	detail_forward = fwd
	var planes := _camera_frustum_planes()
	var has_planes := planes.size() == 6
	var cull_by_dist := not orthographic
	var plants: Array = frame.get("plants", [])
	var sun_dir: Vector3 = frame.get("sun_direction", Vector3.UP)
	var day_factor := smoothstep(-0.05, 0.30, sun_dir.y)
	var shadow_xfs: Array[Transform3D] = []
	var shadow_cols: Array[Color] = []
	var tuft_xfs: Array[Transform3D] = []
	var tuft_cols: Array[Color] = []
	for p: Dictionary in plants:
		var h: float = float(p.get("height_m", 0.0))
		if h <= 0.02:
			continue
		var east_m: float = float(p.east_m)
		var north_m: float = float(p.north_m)
		var pos: Vector3 = p.position
		var dist_cam := eye.distance_to(pos)
		if cull_by_dist and dist_cam > SHADOW_MAX_DISTANCE:
			continue
		if has_planes and not _sphere_in_frustum(planes, pos, maxf(2.0, h * 0.6)):
			continue
		var normal := _terrain_normal_at(east_m, north_m)
		var align := Basis(Quaternion(Vector3.UP, normal))
		var form: String = str(p.get("form", ""))
		var area_m2: float = float(p.get("area_m2", 0.0))
		var is_woody: bool = form in ["Tree", "Shrub", "Palm"] or p.has("woody_profile") or p.has("crown_survey")
		var rad := 0.24
		if p.has("organs") and float(p.organs.get("crown_area_m2", 0.0)) > 0.04:
			rad = clampf(sqrt(float(p.organs.crown_area_m2) / PI) * 0.78, maxf(0.22, h * 0.14), maxf(0.75, h * 0.46))
		elif p.has("crown_survey"):
			var sv: Dictionary = p.crown_survey
			var avg_r := 0.25 * (float(sv.east_m) + float(sv.west_m) + float(sv.north_m) + float(sv.south_m))
			rad = clampf(avg_r * 0.72, 0.35, 3.2)
		else:
			rad = clampf(h * (0.36 if is_woody else 0.44), 0.16, 1.9)
		var density := clampf(area_m2 / maxf(rad * rad * 1.4, 0.20), 0.0, 1.0)
		var shadow_fade := 1.0 if not cull_by_dist else clampf(1.0 - maxf(0.0, dist_cam - 48.0) / (SHADOW_MAX_DISTANCE - 48.0), 0.0, 1.0)
		var alpha := lerpf(0.36, 0.92, density) * lerpf(0.45, 1.0, day_factor) * shadow_fade
		var diam := rad * 2.0
		shadow_xfs.append(Transform3D(align * Basis.from_scale(Vector3(diam, 1.0, diam)), pos + normal * 0.018))
		shadow_cols.append(Color(1.0, 1.0, 1.0, alpha))
		if is_woody and h >= 0.40 and (not cull_by_dist or dist_cam <= TUFT_MAX_DISTANCE):
			var pid: int = int(p.id)
			var inner_r := clampf(h * 0.055, 0.09, 0.30)
			var outer_r := clampf(h * 0.14, 0.20, 0.72)
			var tuft_fade := 1.0 if not cull_by_dist else clampf(1.0 - maxf(0.0, dist_cam - 22.0) / (TUFT_MAX_DISTANCE - 22.0), 0.0, 1.0)
			var base_scale := clampf(0.62 + h * 0.11, 0.65, 1.40) * tuft_fade
			for k in 4:
				var seed_v := float(pid * 19 + k * 7)
				var az := float(k) * TAU / 4.0 + fposmod(sin(seed_v * 12.9898) * 43758.5453, 1.0) * 1.1
				var dist := lerpf(inner_r, outer_r, fposmod(sin(seed_v * 78.233) * 28461.71, 1.0))
				var local_off := Vector3(cos(az) * dist, 0.0, sin(az) * dist)
				var world_off := align * local_off
				var te := clampf(east_m + world_off.x, 0.0, extent.x)
				var tn := clampf(north_m - world_off.z, 0.0, extent.y)
				var t_pos := Vector3(te, _terrain_height_at(te, tn), -tn)
				var t_align := Basis(Quaternion(Vector3.UP, _terrain_normal_at(te, tn)))
				var yaw_t := fposmod(seed_v * 2.3999632, TAU)
				var sc := base_scale * lerpf(0.78, 1.24, fposmod(seed_v * 0.6180339, 1.0))
				tuft_xfs.append(Transform3D(t_align * Basis(Vector3.UP, yaw_t) * Basis.from_scale(Vector3(sc, sc, sc)), t_pos))
				var tone := fposmod(sin(seed_v * 31.7) * 43758.5453, 1.0)
				tuft_cols.append(Color(lerpf(0.88, 1.08, tone), lerpf(0.90, 1.05, 1.0 - tone), lerpf(0.84, 1.00, tone), 1.0))
	var smm := ground_shadows.multimesh
	if smm.instance_count < shadow_xfs.size():
		smm.instance_count = shadow_xfs.size()
	smm.visible_instance_count = shadow_xfs.size()
	for i in shadow_xfs.size():
		smm.set_instance_transform(i, shadow_xfs[i])
		smm.set_instance_color(i, shadow_cols[i])
	var tmm := ground_tufts.multimesh
	if tmm.instance_count < tuft_xfs.size():
		tmm.instance_count = tuft_xfs.size()
	tmm.visible_instance_count = tuft_xfs.size()
	for i in tuft_xfs.size():
		tmm.set_instance_transform(i, tuft_xfs[i])
		tmm.set_instance_color(i, tuft_cols[i])

func _update_grass_sward(frame: Dictionary, force := false) -> void:
	if is_cohort_landscape or grass_sward == null:
		return
	var show_sward := enable_sward and overlay_mode in ["natural", "stress"] and not frame.is_empty() and (not orthographic or ortho_span_m() <= 26.0)
	grass_sward.visible = show_sward
	if not show_sward:
		return
	var eye := _detail_eye()
	var fwd := -camera.basis.z if camera != null else Vector3.FORWARD
	if not force and sward_anchor.distance_to(eye) < 1.2 and sward_forward.dot(fwd) > 0.992:
		return
	sward_anchor = eye
	sward_forward = fwd
	var planes := _camera_frustum_planes()
	var has_planes := planes.size() == 6
	var plants: Array = frame.get("plants", [])
	var xfs: Array[Transform3D] = []
	var cols: Array[Color] = []
	var margin := 0.20
	for p: Dictionary in plants:
		if str(p.get("form", "")) != "Grass":
			continue
		var h_m: float = float(p.get("height_m", 0.0))
		var area_m2: float = float(p.get("area_m2", 0.0))
		if h_m <= 0.005 or area_m2 <= 0.001:
			continue
		var patch_area := float(p.get("foliage_patch_m2", 0.0))
		if patch_area <= 0.0 and p.has("organs"):
			patch_area = float(p.organs.get("crown_area_m2", 0.0))
		if patch_area <= 0.0:
			patch_area = area_m2 * 0.55
		# Footprint scales strictly from simulated crown/leaf area so grass visibly spreads as it grows.
		var rad := clampf(sqrt(maxf(patch_area, 0.08) / PI) * 1.45, 0.34, 2.85)
		var center_pos: Vector3 = p.position
		if eye.distance_to(center_pos) > SWARD_MAX_RADIUS + rad:
			continue
		if has_planes and not _sphere_in_frustum(planes, center_pos, rad + 1.0):
			continue
		var pid: int = int(p.id)
		var base_col := Specimen.physiology_color(Color("#5c853f"), p, overlay_mode)
		# Sub-patch count tracks real leaf area density so sparse seedlings thicken as LAI rises.
		var density_factor := clampf(area_m2 / maxf(patch_area * 0.8, 0.25), 0.35, 1.65)
		var sub_count := clampi(int(round(rad * rad * 2.6 * density_factor)), 3, 20)
		var center_e: float = float(p.east_m)
		var center_n: float = float(p.north_m)
		for k in sub_count:
			var seed_v := float(pid * 97 + k * 29)
			var u := (float(k) + 0.5) / float(sub_count)
			var az := float(k) * 2.3999632 + fposmod(sin(seed_v * 12.9898) * 43758.5453, 1.0) * 0.9
			var r := rad * sqrt(u) * lerpf(0.82, 1.08, fposmod(sin(seed_v * 78.233) * 28461.71, 1.0))
			var east_m := center_e + cos(az) * r
			var north_m := center_n + sin(az) * r
			if east_m < margin or east_m > extent.x - margin or north_m < margin or north_m > extent.y - margin:
				continue
			if _point_in_building(east_m, north_m):
				continue
			var up_y := _terrain_height_at(east_m, north_m)
			var world_pos := Vector3(east_m, up_y, -north_m)
			var dist := eye.distance_to(world_pos)
			if dist > SWARD_MAX_RADIUS:
				continue
			if has_planes and not _sphere_in_frustum(planes, world_pos, 1.0):
				continue
			var dist_fade := clampf(1.0 - maxf(0.0, dist - SWARD_FULL_RADIUS) / (SWARD_MAX_RADIUS - SWARD_FULL_RADIUS), 0.0, 1.0)
			var edge_fade := lerpf(1.0, 0.68, clampf(r / maxf(rad, 0.1), 0.0, 1.0))
			var h_var := fposmod(sin(seed_v * 2.13 + 0.7) * 19134.17, 1.0)
			var w_var := fposmod(sin(seed_v * 0.73 + 4.1) * 37123.31, 1.0)
			var sx := clampf(rad * 0.52, 0.55, 1.25) * lerpf(0.84, 1.18, w_var) * lerpf(0.75, 1.0, dist_fade)
			var sy := h_m * edge_fade * lerpf(0.84, 1.16, h_var) * dist_fade
			if sy < 0.008:
				continue
			var normal := _terrain_normal_at(east_m, north_m)
			var align := Basis(Quaternion(Vector3.UP, normal))
			var yaw_s := fposmod(seed_v * 2.3999632, TAU)
			xfs.append(Transform3D(align * Basis(Vector3.UP, yaw_s) * Basis.from_scale(Vector3(sx, sy, sx)), world_pos))
			var v_lum := lerpf(0.92, 1.08, h_var)
			cols.append(Color(base_col.r * v_lum, base_col.g * v_lum, base_col.b * v_lum, 1.0))

	# Render continuous clonal spreading groundcover sward across all colonized cells.
	var gc_cover: PackedFloat32Array = frame.get("groundcover_cover", PackedFloat32Array())
	var gc_height: PackedFloat32Array = frame.get("groundcover_height_m", PackedFloat32Array())
	if not gc_cover.is_empty() and gc_cover.size() == field_columns * field_rows:
		var cell_n := gc_cover.size()
		var base_sward_col := Color("#5b863e") if overlay_mode != "stress" else Color("#578852")
		for ci in cell_n:
			var cov := float(gc_cover[ci])
			var h_c := float(gc_height[ci]) if ci < gc_height.size() else 0.0
			if cov < 0.03 or h_c < 0.01:
				continue
			var cx := ci % field_columns
			var cy := ci / field_columns
			var ce := (float(cx) + 0.5) * field_cell_m
			var cn := (float(cy) + 0.5) * field_cell_m
			var cpos := Vector3(ce, _terrain_height_at(ce, cn), -cn)
			var cdist := eye.distance_to(cpos)
			if cdist > SWARD_MAX_RADIUS + field_cell_m:
				continue
			if has_planes and not _sphere_in_frustum(planes, cpos, field_cell_m * 0.9):
				continue
			var tufts := clampi(int(round(cov * clampf(field_cell_m * field_cell_m * 0.85, 2.0, 14.0))), 2, 14)
			var cell_e0 := float(cx) * field_cell_m
			var cell_n0 := float(cy) * field_cell_m
			for k in tufts:
				var sv := float(ci * 131 + k * 37)
				var te := clampf(cell_e0 + fposmod(sin(sv * 12.9898) * 43758.5453, 1.0) * field_cell_m, margin, extent.x - margin)
				var tn := clampf(cell_n0 + fposmod(sin(sv * 78.233) * 28461.71, 1.0) * field_cell_m, margin, extent.y - margin)
				if _point_in_building(te, tn):
					continue
				var ty := _terrain_height_at(te, tn)
				var wpos := Vector3(te, ty, -tn)
				var d_w := eye.distance_to(wpos)
				if d_w > SWARD_MAX_RADIUS:
					continue
				var df := clampf(1.0 - maxf(0.0, d_w - SWARD_FULL_RADIUS) / (SWARD_MAX_RADIUS - SWARD_FULL_RADIUS), 0.0, 1.0)
				var h_var := fposmod(sin(sv * 2.13 + 0.7) * 19134.17, 1.0)
				var w_var := fposmod(sin(sv * 0.73 + 4.1) * 37123.31, 1.0)
				var sx := clampf(field_cell_m * 0.24, 0.45, 1.35) * lerpf(0.75, 1.20, w_var) * lerpf(0.65, 1.0, cov) * lerpf(0.75, 1.0, df)
				var sy := h_c * lerpf(0.80, 1.18, h_var) * df
				if sy < 0.008:
					continue
				var norm := _terrain_normal_at(te, tn)
				var align := Basis(Quaternion(Vector3.UP, norm))
				var yaw_s := fposmod(sv * 2.3999632, TAU)
				xfs.append(Transform3D(align * Basis(Vector3.UP, yaw_s) * Basis.from_scale(Vector3(sx, sy, sx)), wpos))
				var v_lum := lerpf(0.88, 1.10, h_var)
				cols.append(Color(base_sward_col.r * v_lum, base_sward_col.g * v_lum, base_sward_col.b * v_lum, 1.0))

	var gmm := grass_sward.multimesh
	if gmm.instance_count < xfs.size():
		gmm.instance_count = xfs.size()
	gmm.visible_instance_count = xfs.size()
	for i in xfs.size():
		gmm.set_instance_transform(i, xfs[i])
		gmm.set_instance_color(i, cols[i])

func present(frame: Dictionary, selected_id: int = -1) -> void:
	var shapes: Array=frame.get("placed_buildings",[])
	if shapes!=placed_shapes:
		placed_shapes = shapes
		var cur_heights: PackedFloat64Array = terrain_grid.get("up_m", orig_terrain_heights) if not terrain_grid.is_empty() else orig_terrain_heights
		_rebuild_placed_buildings(cur_heights)
	var previous_date: Variant=plant_frame.get("at")
	var previous_branch: Variant=plant_frame.get("manifest")
	plant_frame = frame
	selected_plant = selected_id
	if _terrain_preview_active and not is_cohort_landscape:
		_reseat_plants_to_terrain()
	if is_cohort_landscape and frame.has("landscape_biomass_mol_c"):
		_landscape_tier0_dirty = true
		_update_landscape_lod(true)
	else:
		update_specimens()
		_update_ground_details(frame, true)
		_update_grass_sward(frame, true)
	var direction: Vector3 = Vector3(0.58, 0.62, -0.52).normalized() if is_cohort_landscape else frame.sun_direction
	sun.visible = direction.y > 0.0
	var day := smoothstep(-0.08, 0.24, direction.y)
	var high := smoothstep(0.0, 0.45, direction.y)
	sky_env.background_color = Color("#202b3b").lerp(Color("#b6d3dd"),clampf(direction.y*2.4,0,1))
	sky_mat.sky_top_color = Color("#121a28").lerp(Color("#4c82b8"), day)
	sky_mat.sky_horizon_color = Color("#242e3b").lerp(Color("#dfb994").lerp(Color("#c6dce6"), high), day)
	sky_mat.ground_bottom_color = Color("#161b18").lerp(Color("#4b5642"), day)
	sky_mat.ground_horizon_color = Color("#202624").lerp(Color("#8f9a82"), day)
	sky_env.fog_light_color = sky_mat.sky_horizon_color
	sky_env.ambient_light_energy = lerpf(0.28, 0.64, day)
	sun.light_energy = lerpf(0.32, 1.05, high)
	sun.light_color = Color("#ffbe84").lerp(Color("#fff8ea"), smoothstep(0.0, 0.55, direction.y))
	if sun.visible:
		sun.look_at(-direction,Vector3.FORWARD if absf(direction.y)>0.999 else Vector3.UP)
	var was_raining:=rain.visible
	rain.visible=frame.rain_rate_m_s>0
	if rain.visible:
		if not was_raining or previous_branch!=frame.get("manifest") or (not animate_rain and previous_date!=frame.at):
			rain_distance=fposmod(float(int(frame.at)%86400)*RAIN_FALL_SPEED,RAIN_HEIGHT)
		draw_rain()

func draw_rain() -> void:
	var wind: Vector2=plant_frame.wind
	var streak:=Basis(Quaternion(Vector3.UP,Vector3(-wind.x,RAIN_FALL_SPEED,wind.y).normalized()))
	for i in rain.multimesh.instance_count:
		var height:=fposmod(i*0.73-rain_distance,RAIN_HEIGHT)
		var x:=fposmod(i*2.137-height*wind.x/RAIN_FALL_SPEED,extent.x)
		var z:=-fposmod(i*1.719-height*wind.y/RAIN_FALL_SPEED,extent.y)
		rain.multimesh.set_instance_transform(i,Transform3D(streak,Vector3(x,terrain_center_up+height,z)))

func ortho_span_m() -> float:
	return 2.0 * orbit_distance * tan(deg_to_rad(ORBIT_FOV) * 0.5)

func is_top_view() -> bool:
	return orbit_pitch <= PITCH_MIN + 0.015

func is_plan_view() -> bool:
	if not orthographic:
		return false
	if _orient_animating:
		return _orient_pitch_target <= PITCH_MIN + 0.015
	return is_top_view()

func _ortho_pullback(ortho_span: float) -> float:
	var half_h := ortho_span * 0.5
	var sin_p := maxf(0.08, -sin(orbit_pitch))
	var cos_p := cos(orbit_pitch)
	var ground_front := minf(half_h * (cos_p / sin_p), orbit_distance * 1.6)
	var canopy_headroom := (32.0 if is_cohort_landscape else 14.0) * sin_p
	var terrain_max_y := terrain_center_up + 0.5 * terrain_relief
	var top_relief_clear := maxf(0.0, (terrain_max_y + 45.0) - orbit_pivot.y) * smoothstep(0.60, 0.94, sin_p)
	var pullback := maxf(orbit_distance, ground_front + canopy_headroom + 4.0)
	return maxf(pullback, top_relief_clear)

func _emit_orientation() -> void:
	var shown_pitch := orbit_pitch if orthographic else _effective_pitch
	camera_orientation_changed.emit(orbit_yaw, shown_pitch, orthographic, is_plan_view())

func _update_orbit_camera(refresh_lod := true, force_lod := false) -> void:
	if camera == null:
		return
	if not _zoom_animating:
		orbit_distance_target = orbit_distance
	orbit_pitch = clampf(orbit_pitch, PITCH_MIN, PITCH_MAX)
	# Gimbal-lock-free orbit basis: valid continuously down to exact -90° (-PI/2) North-up.
	var cam_basis := Basis(Vector3.UP, orbit_yaw) * Basis(Vector3.RIGHT, orbit_pitch)
	if orthographic:
		camera.projection = Camera3D.PROJECTION_ORTHOGONAL
		var span_m := ortho_span_m()
		camera.size = span_m
		var pullback := _ortho_pullback(span_m)
		camera.basis = cam_basis
		camera.position = orbit_pivot + cam_basis.z * pullback
		camera.near = 0.05
		camera.far = maxf(maxf(5.0 * maxf(extent.x, extent.y), 400.0), pullback * 2.5 + extent.length() * 2.0)
		_effective_pitch = orbit_pitch
		_effective_distance = orbit_distance
		sky_env.fog_enabled = false
		if sun != null:
			sun.directional_shadow_max_distance = maxf(_base_shadow_max_distance, pullback + span_m * 1.25)
	else:
		camera.projection = Camera3D.PROJECTION_PERSPECTIVE
		camera.fov = ORBIT_FOV
		camera.basis = cam_basis
		camera.position = orbit_pivot + cam_basis.z * orbit_distance
		_effective_pitch = orbit_pitch
		_effective_distance = orbit_distance
		if not terrain_grid.is_empty():
			var ground_cam := _terrain_height_at(clampf(camera.position.x, 0.0, extent.x), clampf(-camera.position.z, 0.0, extent.y))
			var margin := 1.5 if is_cohort_landscape else 0.55
			if camera.position.y < ground_cam + margin:
				camera.position.y = ground_cam + margin
				var to_cam := camera.position - orbit_pivot
				var horiz := Vector2(to_cam.x, to_cam.z).length()
				_effective_pitch = clampf(-atan2(to_cam.y, maxf(horiz, 0.001)), PITCH_MIN, PITCH_MAX)
				_effective_distance = to_cam.length()
				if camera.position.distance_squared_to(orbit_pivot) > 0.01 and orbit_pitch > -1.45:
					camera.look_at(orbit_pivot, Vector3.UP)
		sky_env.fog_enabled = true
		if sun != null:
			sun.directional_shadow_max_distance = _base_shadow_max_distance
	_emit_orientation()
	if refresh_lod and not plant_frame.is_empty():
		if is_cohort_landscape:
			_update_landscape_lod(force_lod)
		else:
			update_specimens(false)
			_update_ground_details(plant_frame, force_lod)
			_update_grass_sward(plant_frame, force_lod)

func set_orthographic(enabled: bool) -> void:
	_orient_animating = false
	if orthographic == enabled and not _auto_ortho_from_top:
		_emit_orientation()
		return
	if enabled and not orthographic:
		# Lock exact effective viewing angle & framing so terrain-clamped Perspective transitions seamlessly.
		orbit_pitch = clampf(_effective_pitch, PITCH_MIN, PITCH_MAX)
		orbit_distance = clampf(_effective_distance, 1.5, maxf(160.0, extent.length() * 4.0))
		orbit_distance_target = orbit_distance
		_zoom_animating = false
	orthographic = enabled
	_auto_ortho_from_top = false
	_update_orbit_camera(true, true)

func _animate_orientation(target_yaw: float, target_pitch: float, animate := true, force_lod := false) -> void:
	var clamped_pitch := clampf(target_pitch, PITCH_MIN, PITCH_MAX)
	var wrapped_yaw := wrapf(target_yaw, -PI, PI)
	if not animate or DisplayServer.get_name() == "headless":
		_orient_animating = false
		orbit_yaw = wrapped_yaw
		orbit_pitch = clamped_pitch
		_update_orbit_camera(true, force_lod)
		return
	_orient_yaw_target = wrapped_yaw
	_orient_pitch_target = clamped_pitch
	_orient_animating = true
	_update_orbit_camera(true, force_lod)

func snap_top_plan(animate := true) -> void:
	if not is_top_view():
		_pre_plan_yaw = orbit_yaw
		_pre_plan_pitch = _effective_pitch if not orthographic else orbit_pitch
		_has_pre_plan_pose = true
	var proj_changed := not orthographic
	orthographic = true
	_auto_ortho_from_top = true
	_animate_orientation(0.0, PITCH_MIN, animate, proj_changed)

func toggle_top_plan(animate := true) -> void:
	if is_plan_view():
		var restore_yaw := _pre_plan_yaw if _has_pre_plan_pose else 0.65
		var restore_pitch := clampf(_pre_plan_pitch if _has_pre_plan_pose else -0.52, -1.42, PITCH_MAX)
		var proj_changed := orthographic
		orthographic = false
		_auto_ortho_from_top = false
		_animate_orientation(restore_yaw, restore_pitch, animate, proj_changed)
	else:
		snap_top_plan(animate)

func set_heading(target_yaw: float, animate := true) -> void:
	var keep_pitch := _orient_pitch_target if _orient_animating else orbit_pitch
	_animate_orientation(target_yaw, keep_pitch, animate, false)

func reset_north(animate := true) -> void:
	set_heading(0.0, animate)

func nudge_orbit_yaw(delta_yaw: float) -> void:
	_orient_animating = false
	orbit_yaw = wrapf(orbit_yaw + delta_yaw, -PI, PI)
	_update_orbit_camera()

func frame_point(point: Vector3, span: float) -> void:
	var clamped_span := maxf(span, 2.0)
	orbit_pivot = point
	orbit_distance = clampf(clamped_span * 2.2, 3.0, maxf(90.0, extent.length() * 2.2))
	orbit_distance_target = orbit_distance
	_zoom_animating = false
	_update_orbit_camera()

func show_sightline(eye_enu: Vector3, center_enu: Vector3, width_m: float, height_m: float) -> void:
	if sightline_visual == null:
		return
	var eye := Vector3(eye_enu.x, eye_enu.z, -eye_enu.y)
	var center := Vector3(center_enu.x, center_enu.z, -center_enu.y)
	var horiz := Vector2(center.x - eye.x, center.z - eye.z)
	var right := Vector3(1, 0, 0)
	if horiz.length() > 1e-4:
		var n := horiz.normalized()
		right = Vector3(-n.y, 0.0, n.x)
	var up := Vector3.UP
	var hw := right * (0.5 * width_m)
	var hh := up * (0.5 * height_m)
	var c0 := center - hw - hh
	var c1 := center + hw - hh
	var c2 := center + hw + hh
	var c3 := center - hw + hh
	var pts := PackedVector3Array([
		eye, center,
		eye, c0, eye, c1, eye, c2, eye, c3,
		c0, c1, c1, c2, c2, c3, c3, c0,
	])
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = pts
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, arrays)
	sightline_visual.mesh = mesh
	sightline_visual.show()

func clear_sightline() -> void:
	if sightline_visual != null:
		sightline_visual.hide()

func get_camera_state() -> Dictionary:
	return {
		"orbit_pivot": [orbit_pivot.x, orbit_pivot.y, orbit_pivot.z],
		"orbit_distance": orbit_distance,
		"orbit_yaw": orbit_yaw,
		"orbit_pitch": orbit_pitch,
		"orthographic": orthographic,
	}

func apply_camera_state(v: Dictionary) -> void:
	if v.has("orbit_pivot") and v.orbit_pivot is Array and v.orbit_pivot.size() == 3:
		orbit_pivot = Vector3(float(v.orbit_pivot[0]), float(v.orbit_pivot[1]), float(v.orbit_pivot[2]))
	orbit_distance = clampf(float(v.get("orbit_distance", orbit_distance)), 1.5, maxf(160.0, extent.length() * 4.0))
	orbit_distance_target = orbit_distance
	orbit_yaw = wrapf(float(v.get("orbit_yaw", orbit_yaw)), -PI, PI)
	orbit_pitch = clampf(float(v.get("orbit_pitch", orbit_pitch)), PITCH_MIN, PITCH_MAX)
	orthographic = bool(v.get("orthographic", false))
	_auto_ortho_from_top = orthographic and is_top_view()
	_zoom_animating = false
	_orient_animating = false
	_update_orbit_camera(true, true)

func show_prune_preview(
	pos: Vector3,
	clearance_m: float,
	max_height_m: float,
	reach_n: float,
	reach_e: float = -1.0,
	reach_s: float = -1.0,
	reach_w: float = -1.0,
) -> void:
	if prune_preview == null:
		return
	var rn := maxf(reach_n, 0.25)
	var re := rn if reach_e < 0.0 else maxf(reach_e, 0.25)
	var rs := rn if reach_s < 0.0 else maxf(reach_s, 0.25)
	var rw := rn if reach_w < 0.0 else maxf(reach_w, 0.25)
	var pts := PackedVector3Array()
	var segs := 32
	var cl := maxf(clearance_m, 0.02)
	var mh := maxf(max_height_m, cl + 0.1)
	var ring_pt := func(angle: float, y: float) -> Vector3:
		var ca := cos(angle)
		var sa := sin(angle)
		var rx := re if ca >= 0.0 else rw
		var rz := rs if sa >= 0.0 else rn
		return pos + Vector3(ca * rx, y, sa * rz)
	for y in [cl, mh]:
		for i in segs:
			var a0 := float(i) * TAU / segs
			var a1 := float(i + 1) * TAU / segs
			pts.append(ring_pt.call(a0, y))
			pts.append(ring_pt.call(a1, y))
	for a in [0.0, PI * 0.5, PI, PI * 1.5]:
		pts.append(ring_pt.call(a, cl))
		pts.append(ring_pt.call(a, mh))
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = pts
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, arrays)
	prune_preview.mesh = mesh
	prune_preview.show()

func clear_prune_preview() -> void:
	if prune_preview != null:
		prune_preview.hide()

func window_focused() -> bool:
	var win := get_window()
	return win != null and Window.get_focused_window() == win and win.get_last_exclusive_window() == win

func _notification(what: int) -> void:
	if what in [NOTIFICATION_APPLICATION_FOCUS_OUT, NOTIFICATION_WM_WINDOW_FOCUS_OUT]:
		_dragging_orbit = false
		_dragging_pan = false

func nav_keys_available() -> bool:
	if not window_focused():
		return false
	var focus := get_viewport().gui_get_focus_owner()
	return not (focus is LineEdit or focus is TextEdit)

func _orbit_ground_right() -> Vector3:
	return Vector3(cos(orbit_yaw), 0.0, -sin(orbit_yaw))

func _orbit_ground_forward() -> Vector3:
	return Vector3(-sin(orbit_yaw), 0.0, -cos(orbit_yaw))

func _input(event: InputEvent) -> void:
	if camera == null:
		return
	if event is InputEventMouseButton:
		var hovered := get_viewport().gui_get_hovered_control()
		var over_ui := hovered != null and hovered != self and not hovered.is_ancestor_of(self)
		if event.button_index in [MOUSE_BUTTON_MIDDLE, MOUSE_BUTTON_RIGHT]:
			if event.pressed and not over_ui:
				_orient_animating = false
				if event.button_index == MOUSE_BUTTON_MIDDLE or event.shift_pressed:
					_dragging_pan = true
				else:
					_dragging_orbit = true
				get_viewport().set_input_as_handled()
			elif not event.pressed:
				_dragging_orbit = false
				_dragging_pan = false
		elif event.pressed and not over_ui and event.button_index in [MOUSE_BUTTON_WHEEL_UP, MOUSE_BUTTON_WHEEL_DOWN]:
			var wheel_steps := clampf(event.factor if event.factor > 0.0 else 1.0, 0.15, 2.5)
			var step_ratio := (0.78 if event.shift_pressed else 0.90) if event.button_index == MOUSE_BUTTON_WHEEL_UP else (1.28 if event.shift_pressed else 1.11)
			var factor := pow(step_ratio, wheel_steps)
			if not _zoom_animating:
				orbit_distance_target = orbit_distance
			orbit_distance_target = clampf(orbit_distance_target * factor, 1.5, maxf(160.0, extent.length() * 4.0))
			_zoom_animating = true
			get_viewport().set_input_as_handled()
	elif event is InputEventMouseMotion:
		if _dragging_orbit:
			_orient_animating = false
			var sens := mouse_sensitivity * 2.0
			var y_sign := -1.0 if invert_y else 1.0
			orbit_yaw = wrapf(orbit_yaw - event.screen_relative.x * sens, -PI, PI)
			orbit_pitch = clampf(orbit_pitch - event.screen_relative.y * sens * y_sign, PITCH_MIN, PITCH_MAX)
			var force_lod := false
			if _auto_ortho_from_top and orthographic and orbit_pitch > PITCH_MIN + 0.04:
				orthographic = false
				_auto_ortho_from_top = false
				force_lod = true
			_update_orbit_camera(true, force_lod)
			get_viewport().set_input_as_handled()
		elif _dragging_pan:
			var scale_m := (ortho_span_m() / maxf(size.y, 1.0)) if orthographic else (orbit_distance * 0.0014)
			var right := _orbit_ground_right()
			var forward := _orbit_ground_forward()
			orbit_pivot += (-right * event.screen_relative.x + forward * event.screen_relative.y) * scale_m
			if not terrain_grid.is_empty():
				var target_y := _terrain_height_at(clampf(orbit_pivot.x, 0.0, extent.x), clampf(-orbit_pivot.z, 0.0, extent.y))
				orbit_pivot.y = lerpf(orbit_pivot.y, target_y, 0.35)
			_update_orbit_camera()
			get_viewport().set_input_as_handled()

func _process(delta: float) -> void:
	if animate_rain and rain != null and rain.visible and is_visible_in_tree():
		rain_distance = fposmod(rain_distance + delta * RAIN_FALL_SPEED, RAIN_HEIGHT)
		draw_rain()
	if camera == null:
		return
	var cam_dirty := false
	var settled := false
	var dt := minf(delta, 0.1)
	if _zoom_animating:
		var alpha := 1.0 - exp(-ZOOM_DAMP_RATE * dt)
		var cur_log := log(maxf(orbit_distance, 0.01))
		var tgt_log := log(maxf(orbit_distance_target, 0.01))
		if absf(tgt_log - cur_log) < 0.0008:
			orbit_distance = orbit_distance_target
			_zoom_animating = false
			settled = true
		else:
			orbit_distance = exp(lerpf(cur_log, tgt_log, alpha))
		cam_dirty = true
	if _orient_animating:
		var o_alpha := 1.0 - exp(-ORIENT_DAMP_RATE * dt)
		var dyaw := absf(wrapf(_orient_yaw_target - orbit_yaw, -PI, PI))
		var dpitch := absf(_orient_pitch_target - orbit_pitch)
		if dyaw < 0.0006 and dpitch < 0.0006:
			orbit_yaw = _orient_yaw_target
			orbit_pitch = _orient_pitch_target
			_orient_animating = false
			settled = true
		else:
			orbit_yaw = wrapf(lerp_angle(orbit_yaw, _orient_yaw_target, o_alpha), -PI, PI)
			orbit_pitch = lerpf(orbit_pitch, _orient_pitch_target, o_alpha)
		cam_dirty = true
	if nav_keys_available():
		var side := float(Input.is_physical_key_pressed(KEY_D)) - float(Input.is_physical_key_pressed(KEY_A))
		var forward := float(Input.is_physical_key_pressed(KEY_W)) - float(Input.is_physical_key_pressed(KEY_S))
		if side != 0.0 or forward != 0.0:
			var right := _orbit_ground_right()
			var fwd := _orbit_ground_forward()
			var speed_scale := clampf(base_pan_speed / 7.5, 0.2, 6.0)
			var base_pan := clampf(orbit_distance * 0.36 * speed_scale, 2.5 * speed_scale, maxf(48.0, pan_speed * 2.4))
			var move_speed := base_pan * (2.5 if Input.is_physical_key_pressed(KEY_SHIFT) else 1.0)
			orbit_pivot += (right * side + fwd * forward).limit_length(1.0) * move_speed * dt
			if not terrain_grid.is_empty():
				var target_y := _terrain_height_at(clampf(orbit_pivot.x, 0.0, extent.x), clampf(-orbit_pivot.z, 0.0, extent.y))
				var y_alpha := 1.0 - exp(-10.0 * dt)
				orbit_pivot.y = lerpf(orbit_pivot.y, target_y, y_alpha)
			cam_dirty = true
	if cam_dirty:
		lod_elapsed += delta
		var do_lod := settled or lod_elapsed >= 0.08
		if do_lod:
			lod_elapsed = 0.0
		_update_orbit_camera(do_lod)


# Purely visual mask on the existing ground geometry, including terrain slopes.
func mark_cells(selected: Dictionary, mask_color: Color = EditorTheme.GIZMO_CELL_MASK) -> void:
	for patch in field_patches:
		if selected.is_empty():
			patch.surface.material_overlay = null
			continue
		var mask := Image.create_empty(patch.rect.size.x, patch.rect.size.y, false, Image.FORMAT_RGBA8)
		var occupied := false
		for y in patch.rect.size.y:
			var offset: int = (y + patch.rect.position.y) * field_columns + patch.rect.position.x
			for x in patch.rect.size.x:
				if selected.has(offset + x):
					mask.set_pixel(x, y, mask_color)
					occupied = true
		if not occupied:
			patch.surface.material_overlay=null
			continue
		if patch.overlay==null:
			patch.overlay=StandardMaterial3D.new()
			patch.overlay.transparency=BaseMaterial3D.TRANSPARENCY_ALPHA
			patch.overlay.shading_mode=BaseMaterial3D.SHADING_MODE_UNSHADED
			patch.overlay.texture_filter=BaseMaterial3D.TEXTURE_FILTER_NEAREST
		patch.overlay.albedo_texture=ImageTexture.create_from_image(mask)
		patch.surface.material_overlay=patch.overlay
