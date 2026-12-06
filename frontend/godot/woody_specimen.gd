extends Node3D
## The engine supplies topology and metre coordinates. Tapered pipe-model radii and
## multi-blade botanical leaf sprays are illustrative geometry anchored to that skeleton.
const kind := "Woody"
const SOLID_SEGMENT_LIMIT := 2048
const SpecimenUtil = preload("res://specimen.gd")
static var _shared_cylinder: CylinderMesh
static var _shared_sprig: ArrayMesh
var wood := MultiMeshInstance3D.new()
var foliage := MultiMeshInstance3D.new()
var wire := MeshInstance3D.new()
var bark_mat := StandardMaterial3D.new()
var leaf_mat := StandardMaterial3D.new()
var base_bark_color := Color("#6e553e")
var base_leaf_color := Color("#4d7e3f")
var detail_blend := 1.0
var _fade_near := -1.0
var _fade_far := -1.0
var _shadow_enabled := true
var primary_count := 0
var base_foliage_xfs: Array[Transform3D] = []

static func _append_leaf_blade(surf: SurfaceTool, pos: Vector3, dir_basis: Basis, length: float, width: float, arch: float,
		base_col := Color.WHITE, mid_col := Color.WHITE, tip_col := Color.WHITE) -> void:
	var root := Vector3.ZERO
	var ridge := Vector3(length * 0.48, arch * 0.68 + width * 0.28, 0.0)
	var left := Vector3(length * 0.44, arch * 0.62, width * 0.5)
	var right := Vector3(length * 0.44, arch * 0.62, -width * 0.5)
	var tip := Vector3(length, arch, 0.0)
	var verts: Array[Vector3] = [root, ridge, left, root, right, ridge, ridge, tip, left, ridge, right, tip]
	var cols: Array[Color] = [base_col, mid_col, mid_col, base_col, mid_col, mid_col, mid_col, tip_col, mid_col, mid_col, mid_col, tip_col]
	for idx in verts.size():
		surf.set_color(cols[idx])
		surf.add_vertex(pos + dir_basis * verts[idx])

static func _build_leaf_sprig_mesh() -> ArrayMesh:
	var surf := SurfaceTool.new()
	surf.begin(Mesh.PRIMITIVE_TRIANGLES)
	var golden := 2.3999632
	for i in 22:
		var frac := float(i) / 21.0
		var az := float(i) * golden
		var pitch := -0.45 + frac * 1.05
		var roll := sin(float(i) * 2.1) * 0.55
		var rad := 0.12 + 0.34 * sin(frac * PI)
		var offset := Vector3(
			cos(az) * rad,
			(frac - 0.38) * 0.56,
			sin(az) * rad
		)
		var b := Basis(Vector3.UP, az) * Basis(Vector3.FORWARD, pitch) * Basis(Vector3.RIGHT, roll)
		var len_m := 0.54 + 0.22 * (1.0 - absf(frac - 0.5) * 1.3)
		var wid_m := len_m * 0.64
		# Soft within-sprig AO (darker core/bottom, sunlit outer/upper blades) + leaf micro-variation.
		var sprig_ao := lerpf(0.76, 1.08, clampf(frac * 0.65 + (rad / 0.46) * 0.35, 0.0, 1.0))
		var v_warm := fposmod(sin(float(i) * 19.37 + 1.4) * 43758.5453, 1.0)
		var v_lum := fposmod(sin(float(i) * 41.13 + 3.7) * 28461.71, 1.0)
		var lum := sprig_ao * lerpf(0.93, 1.07, v_lum)
		var r_s := lerpf(0.92, 1.09, v_warm)
		var g_s := lerpf(0.96, 1.05, v_lum)
		var b_s := lerpf(0.89, 1.04, 1.0 - v_warm)
		var base_c := Color(lum * 0.84 * r_s, lum * 0.85 * g_s, lum * 0.82 * b_s, 1.0)
		var mid_c := Color(lum * 0.98 * r_s, lum * 0.99 * g_s, lum * 0.96 * b_s, 1.0)
		var tip_c := Color(lum * 1.06 * r_s, lum * 1.06 * g_s, lum * 1.01 * b_s, 1.0)
		_append_leaf_blade(surf, offset, b, len_m, wid_m, -0.11, base_c, mid_c, tip_c)
	surf.generate_normals()
	return surf.commit()

func configure(plant: Dictionary, profiles: Dictionary = {}) -> void:
	if _shared_cylinder == null:
		_shared_cylinder = CylinderMesh.new()
		_shared_cylinder.height = 1.0
		_shared_cylinder.top_radius = 0.78
		_shared_cylinder.bottom_radius = 1.0
		_shared_cylinder.radial_segments = 8
		_shared_cylinder.rings = 0
	if _shared_sprig == null:
		_shared_sprig = _build_leaf_sprig_mesh()
	var cylinder := _shared_cylinder
	var sprig := _shared_sprig

	var bark_hex := "#6e553e"
	var leaf_hex := "#4d7e3f"
	var tax := preload("res://specimen.gd")._taxon_string(plant, profiles)
	if tax.contains("cecropia") or tax.contains("embauba"):
		bark_hex = "#918c7d"; leaf_hex = "#669156"
	elif tax.contains("trema"):
		bark_hex = "#7a664e"; leaf_hex = "#5a8e49"
	elif tax.contains("heliocarpus") or tax.contains("schizolobium"):
		bark_hex = "#7f6a51"; leaf_hex = "#62944d"
	elif tax.contains("araucaria") or tax.contains("pinus") or tax.contains("picea") or tax.contains("abies"):
		bark_hex = "#5e4635"; leaf_hex = "#2d5b33"
	elif tax.contains("cariniana") or tax.contains("bertholletia") or tax.contains("cabralea"):
		bark_hex = "#5f4936"; leaf_hex = "#3d6e39"
	elif tax.contains("dahlstedtia") or tax.contains("inga") or tax.contains("mimosa") or tax.contains("anadenanthera"):
		bark_hex = "#6a533c"; leaf_hex = "#4c8444"
	elif tax.contains("platanus"):
		bark_hex = "#877d6c"; leaf_hex = "#528240"
	base_bark_color = Color(bark_hex)
	base_leaf_color = Color(leaf_hex)

	bark_mat = StandardMaterial3D.new()
	bark_mat.albedo_color = base_bark_color
	bark_mat.roughness = 0.92
	bark_mat.metallic_specular = 0.15
	bark_mat.vertex_color_use_as_albedo = true
	wood.multimesh = MultiMesh.new()
	wood.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	wood.multimesh.use_colors = true
	wood.multimesh.mesh = cylinder
	wood.material_override = bark_mat
	wood.set_meta("surface_role", "wood")
	add_child(wood)

	leaf_mat = StandardMaterial3D.new()
	leaf_mat.albedo_color = base_leaf_color
	leaf_mat.roughness = 0.86
	leaf_mat.metallic_specular = 0.14
	leaf_mat.vertex_color_use_as_albedo = true
	leaf_mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	leaf_mat.backlight_enabled = true
	leaf_mat.backlight = Color("#4c6e32")
	leaf_mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	foliage.multimesh = MultiMesh.new()
	foliage.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	foliage.multimesh.use_colors = true
	foliage.multimesh.mesh = sprig
	foliage.material_override = leaf_mat
	foliage.set_meta("surface_role", "foliage")
	add_child(foliage)

	wire.material_override = bark_mat
	wire.set_meta("surface_role", "wood")
	add_child(wire)

func apply_physiology_tint(plant: Dictionary, overlay_mode: String) -> void:
	leaf_mat.albedo_color = SpecimenUtil.physiology_color(base_leaf_color, plant, overlay_mode)
	bark_mat.albedo_color = SpecimenUtil.individual_tint(base_bark_color, plant)

func _apply_detail_blend() -> void:
	var total := base_foliage_xfs.size()
	if total == 0:
		return
	var mm := foliage.multimesh
	var primary_boost := lerpf(1.16, 1.0, detail_blend)
	for i in primary_count:
		var xf := base_foliage_xfs[i]
		mm.set_instance_transform(i, Transform3D(xf.basis.scaled(Vector3.ONE * primary_boost), xf.origin))
	if detail_blend <= 0.02:
		mm.visible_instance_count = primary_count
	else:
		mm.visible_instance_count = total
		var sec_scale := smoothstep(0.0, 1.0, detail_blend)
		for i in range(primary_count, total):
			var xf := base_foliage_xfs[i]
			mm.set_instance_transform(i, Transform3D(xf.basis.scaled(Vector3.ONE * sec_scale), xf.origin))

func set_detail_blend(blend: float) -> void:
	var clamped := clampf(blend, 0.0, 1.0)
	if absf(clamped - detail_blend) < 0.04 and not (clamped <= 0.02 and detail_blend > 0.02) and not (clamped >= 0.98 and detail_blend < 0.98):
		return
	detail_blend = clamped
	_apply_detail_blend()

func set_distance_fade(fade_near: float, fade_far: float) -> void:
	if is_equal_approx(_fade_near, fade_near) and is_equal_approx(_fade_far, fade_far):
		return
	_fade_near = fade_near
	_fade_far = fade_far
	var enable := fade_far > fade_near and fade_far > 0.0
	for mat: StandardMaterial3D in [leaf_mat, bark_mat]:
		if mat == null:
			continue
		if enable:
			mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
			mat.distance_fade_min_distance = fade_far
			mat.distance_fade_max_distance = fade_near
		else:
			mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_DISABLED

func set_shadow_casting(enabled: bool) -> void:
	if _shadow_enabled == enabled:
		return
	_shadow_enabled = enabled
	var mode := GeometryInstance3D.SHADOW_CASTING_SETTING_ON if enabled else GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	wood.cast_shadow = mode
	foliage.cast_shadow = mode
	wire.cast_shadow = mode

func update_pose(plant: Dictionary, frame: Dictionary) -> void:
	position = plant.position
	var geometry: Dictionary = frame.stand.woody_geometry(plant.id)
	if geometry.is_empty():
		hide()
		return
	show()
	var points: PackedVector3Array = geometry.points
	var parents: PackedInt32Array = geometry.parents
	var count := parents.size()
	var solid := count - 1 <= SOLID_SEGMENT_LIMIT
	wood.visible = solid
	wire.visible = not solid
	foliage.visible = solid and plant.area_m2 > 0.0
	if not solid:
		var indices := PackedInt32Array()
		indices.resize(2 * (count - 1))
		for i in range(1, count):
			indices[2 * (i - 1)] = parents[i]
			indices[2 * (i - 1) + 1] = i
		var arrays := []
		arrays.resize(Mesh.ARRAY_MAX)
		arrays[Mesh.ARRAY_VERTEX] = points
		arrays[Mesh.ARRAY_INDEX] = indices
		var mesh := ArrayMesh.new()
		mesh.add_surface_from_arrays(Mesh.PRIMITIVE_LINES, arrays)
		wire.mesh = mesh
		return
	wire.mesh = null

	var has_child := PackedByteArray()
	has_child.resize(count)
	for i in range(1, count):
		has_child[parents[i]] = 1

	# Pipe-model subtree weights (parents[i] < i guaranteed by woody-specimen-architecture).
	var tip_weight := PackedFloat32Array()
	tip_weight.resize(count)
	for i in range(count - 1, -1, -1):
		if has_child[i] == 0:
			tip_weight[i] = 1.0
		if i > 0:
			tip_weight[parents[i]] += tip_weight[i]
	var root_weight := maxf(tip_weight[0], 1.0)
	var height_m := maxf(float(plant.height_m), 0.1)
	var base_radius := clampf(height_m * 0.025, 0.012, 0.42)
	var min_radius := clampf(height_m * 0.0028, 0.004, 0.025)

	var max_rad := 0.35
	wood.multimesh.instance_count = count - 1
	for i in range(1, count):
		var a := points[parents[i]]
		var b := points[i]
		var delta := b - a
		max_rad = maxf(max_rad, Vector2(b.x, b.z).length())
		var weight_ratio := clampf(tip_weight[i] / root_weight, 0.0, 1.0)
		var radius := clampf(base_radius * pow(weight_ratio, 0.44), min_radius, base_radius)
		var rotation_basis := Basis.IDENTITY
		if not delta.is_zero_approx():
			rotation_basis = Basis(Quaternion(Vector3.UP, delta.normalized()))
		var axes := rotation_basis * Basis.from_scale(Vector3(radius, delta.length(), radius))
		wood.multimesh.set_instance_transform(i - 1, Transform3D(axes, (a + b) * 0.5))
		var bark_ao := lerpf(0.76, 1.03, clampf(((a.y + b.y) * 0.5) / (height_m * 0.45), 0.0, 1.0))
		wood.multimesh.set_instance_color(i - 1, Color(bark_ao, bark_ao, bark_ao, 1.0))

	if foliage.visible:
		var primary_anchors: Array[Array] = []
		var secondary_anchors: Array[Array] = []
		var pid := int(plant.id)
		for i in range(1, count):
			var is_tip := has_child[i] == 0
			var is_outer_twig := (not is_tip) and tip_weight[i] <= 3.0 and points[i].y > height_m * 0.32
			if is_tip:
				var p := points[i]
				var parent_p := points[parents[i]]
				var branch_dir := (p - parent_p).normalized()
				# Primary sprig anchors the outer crown silhouette; secondary sprigs enrich close-up density.
				primary_anchors.append([p, branch_dir, 1.02, i * 31 + pid * 13])
				secondary_anchors.append([p.lerp(parent_p, 0.35), branch_dir, 0.86, i * 31 + pid * 13 + 7])
				secondary_anchors.append([p + Vector3(0.0, 0.12, 0.0), branch_dir, 0.82, i * 31 + pid * 13 + 19])
			elif is_outer_twig:
				var p := points[i]
				var parent_p := points[parents[i]]
				secondary_anchors.append([p.lerp(parent_p, 0.45), (p - parent_p).normalized(), 0.78, i * 43 + pid * 11])
		if primary_anchors.is_empty():
			# Fallback for a 2-node straight axis (e.g. radial-stem test specimens).
			var top_i := count - 1
			primary_anchors.append([points[top_i], Vector3.UP, 1.0, pid * 17])

		primary_count = primary_anchors.size()
		var anchors: Array[Array] = []
		anchors.append_array(primary_anchors)
		anchors.append_array(secondary_anchors)
		foliage.multimesh.instance_count = anchors.size()
		base_foliage_xfs.clear()
		base_foliage_xfs.resize(anchors.size())
		var crown_variation := lerpf(0.84, 1.18, SpecimenUtil.plant_hash(pid, 59))
		var base_scale := clampf(
			sqrt(float(plant.area_m2) / float(anchors.size())) * 1.48 * crown_variation,
			height_m * 0.06,
			height_m * 0.26
		)
		for idx in anchors.size():
			var item: Array = anchors[idx]
			var pos: Vector3 = item[0]
			var dir: Vector3 = item[1]
			var mul: float = item[2]
			var h: int = item[3]
			var yaw := fmod(float(h) * 2.3999632, TAU)
			var tilt := sin(float(h) * 1.17) * 0.35
			var s := base_scale * mul * (0.88 + 0.24 * fmod(float(h) * 0.6180339, 1.0))
			var align := Basis.IDENTITY
			if dir.length_squared() > 0.01:
				var blended := (dir * 0.45 + Vector3.UP * 0.55).normalized()
				align = Basis(Quaternion(Vector3.UP, blended))
			var rot := align * Basis(Vector3.UP, yaw) * Basis(Vector3.RIGHT, tilt)
			var xf := Transform3D(rot * Basis.from_scale(Vector3(s, s * 0.82, s)), pos)
			base_foliage_xfs[idx] = xf
			foliage.multimesh.set_instance_transform(idx, xf)
			# Canopy-wide soft AO (lower/inner sprigs darker, upper/outer sunlit tips brighter) + per-sprig tint.
			var h_frac := clampf((pos.y - height_m * 0.25) / maxf(height_m * 0.72, 0.25), 0.0, 1.0)
			var r_frac := clampf(Vector2(pos.x, pos.z).length() / max_rad, 0.0, 1.0)
			var ao := lerpf(0.68, 1.08, h_frac * 0.65 + r_frac * 0.35)
			var w_var := fposmod(sin(float(h) * 12.9898) * 43758.5453, 1.0)
			var c_var := fposmod(sin(float(h) * 78.233 + 1.7) * 28461.71, 1.0)
			var lum := ao * lerpf(0.93, 1.07, c_var)
			foliage.multimesh.set_instance_color(idx, Color(
				lum * lerpf(0.94, 1.07, w_var),
				lum * lerpf(0.96, 1.05, c_var),
				lum * lerpf(0.90, 1.03, 1.0 - w_var),
				1.0
			))
		_apply_detail_blend()
