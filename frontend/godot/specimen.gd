extends Node3D
## Illustrative geometry in units of specimen height. The core supplies position and scale.
var stem := StandardMaterial3D.new()
var blade := StandardMaterial3D.new()
var bark := StandardMaterial3D.new()
var petals: Array[Node3D] = []
var leaflet_pairs: Array[Array] = []
var kind := ""
# Build one surface per articulation and material, then release the builders.
var surfaces := {}
var foliage: Array[Node3D] = []
var mesh_parts: Array[MeshInstance3D] = []
var body: Node3D
var limbs: Array[Node3D] = []
var limb_base_rot: Array[Vector3] = []
var sunflower_tip: Node3D
var sunflower_head: Node3D
var base_blade_color := Color("#4f8746")
var base_bark_color := Color("#765d40")
var _fade_near := -1.0
var _fade_far := -1.0
var _shadow_enabled := true

static func plant_hash(id: int, salt: int) -> float:
	return fposmod(sin(float(id) * 127.1 + float(salt) * 311.7) * 43758.5453, 1.0)

static func individual_tint(base: Color, plant: Dictionary) -> Color:
	var pid := int(plant.get("id", 0))
	var warm := plant_hash(pid, 11)
	var lum := plant_hash(pid, 23)
	var sat := plant_hash(pid, 37)
	var h := fposmod(base.h + lerpf(-0.028, 0.028, warm), 1.0)
	var s := clampf(base.s * lerpf(0.86, 1.14, sat), 0.0, 1.0)
	var v := clampf(base.v * lerpf(0.88, 1.13, lum), 0.0, 1.0)
	return Color.from_hsv(h, s, v, base.a)

static func physiology_color(base: Color, plant: Dictionary, overlay_mode: String) -> Color:
	var bio: Dictionary = plant.get("bio_state", {})
	if overlay_mode == "stress":
		if bio.is_empty():
			return Color("#3db88b")
		var w := float(bio.get("water_stress_ema", 1.0))
		var n := float(bio.get("nitrogen_factor", 1.0))
		var sdays := float(bio.get("stress_days", 0.0))
		var health := clampf(minf(w, n) - clampf(sdays / 30.0, 0.0, 0.5), 0.0, 1.0)
		if health >= 0.65:
			return Color("#dca048").lerp(Color("#3db88b"), clampf((health - 0.65) / 0.35, 0.0, 1.0))
		return Color("#d9534f").lerp(Color("#dca048"), clampf(health / 0.65, 0.0, 1.0))
	var col := individual_tint(base, plant)
	if plant.has("seasonal"):
		var s: Dictionary = plant.seasonal
		col = s.get("foliage_color", base)
		var flw := clampf(float(s.get("flowering_pct", 0.0)) / 100.0, 0.0, 1.0)
		var frt := clampf(float(s.get("fruiting_pct", 0.0)) / 100.0, 0.0, 1.0)
		if s.has("flower_color") and flw > 0.0:
			col = col.lerp(s.flower_color, 0.72 * flw)
		elif s.has("fruit_color") and frt > 0.0:
			col = col.lerp(s.fruit_color, 0.45 * frt)
	if not bio.is_empty():
		var w := float(bio.get("water_stress_ema", 1.0))
		if w < 0.65:
			col = col.lerp(Color("#9e9453"), clampf((0.65 - w) / 0.55, 0.0, 0.65))
		var n := float(bio.get("nitrogen_factor", 1.0))
		if n < 0.75:
			col = col.lerp(Color("#b8be56"), clampf((0.75 - n) / 0.55, 0.0, 0.55))
		if int(bio.get("frost_events", 0)) > 0:
			col = col.lerp(Color("#8c6b48"), 0.32)
	return col

func apply_physiology_tint(plant: Dictionary, overlay_mode: String) -> void:
	if blade != null:
		if plant.has("override_foliage_color"):
			var ov: Color = plant.override_foliage_color
			blade.albedo_color = individual_tint(ov, plant) if overlay_mode == "natural" else ov
		else:
			blade.albedo_color = physiology_color(base_blade_color, plant, overlay_mode)

func set_distance_fade(fade_near: float, fade_far: float) -> void:
	if is_equal_approx(_fade_near, fade_near) and is_equal_approx(_fade_far, fade_far):
		return
	_fade_near = fade_near
	_fade_far = fade_far
	var enable := fade_far > fade_near and fade_far > 0.0
	for mat: StandardMaterial3D in [blade, bark, stem]:
		if mat == null:
			continue
		if enable:
			mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
			# Reversed range: 100% opaque at <= fade_near, smoothly dithers out by fade_far.
			mat.distance_fade_min_distance = fade_far
			mat.distance_fade_max_distance = fade_near
		else:
			mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_DISABLED

func set_shadow_casting(enabled: bool) -> void:
	if _shadow_enabled == enabled:
		return
	_shadow_enabled = enabled
	var mode := GeometryInstance3D.SHADOW_CASTING_SETTING_ON if enabled else GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	for mp in mesh_parts:
		if is_instance_valid(mp):
			mp.cast_shadow = mode

func material(colour: String, translucent := false) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.albedo_color = Color(colour)
	m.roughness = 0.88 if translucent else 0.92
	m.metallic_specular = 0.14
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	if translucent:
		m.vertex_color_use_as_albedo = true
		m.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
		m.backlight_enabled = true
		m.backlight = Color("#4c6e32")
	return m

func part(parent: Node3D, mesh: Mesh, mat: Material, pos: Vector3) -> MeshInstance3D:
	var node := MeshInstance3D.new()
	node.mesh = mesh
	node.material_override = mat
	parent.add_child(node)
	node.position = pos
	mesh_parts.append(node)
	return node

func surface_for(parent: Node3D, mat: Material) -> SurfaceTool:
	if not surfaces.has(parent):
		surfaces[parent] = {}
	if not surfaces[parent].has(mat):
		var builder := SurfaceTool.new()
		builder.begin(Mesh.PRIMITIVE_TRIANGLES)
		surfaces[parent][mat] = builder
	return surfaces[parent][mat]

func axis(parent: Node3D, a: Vector3, b: Vector3, base: float, tip: float, mat: Material) -> void:
	var v := b-a
	var cylinder := CylinderMesh.new()
	cylinder.radial_segments = 7
	cylinder.rings = 0
	cylinder.height = v.length()
	cylinder.top_radius = tip
	cylinder.bottom_radius = base
	var pose := Transform3D(Basis(Quaternion(Vector3.UP,v.normalized())),(a+b)/2.0)
	surface_for(parent,mat).append_from(cylinder,0,pose)

func ellipsoid(parent: Node3D, pos: Vector3, dims: Vector3, mat: Material) -> MeshInstance3D:
	var mesh := SphereMesh.new()
	mesh.radial_segments = 10
	mesh.rings = 5
	mesh.radius = 0.5
	mesh.height = 1
	var node := part(parent,mesh,mat,pos)
	node.scale = dims
	return node

func joint(parent: Node3D,pos: Vector3,angle: float) -> Node3D:
	var node := Node3D.new()
	parent.add_child(node)
	node.position = pos
	node.rotation.y = angle
	return node

func limb_joint(parent: Node3D, pos: Vector3, angle: float) -> Node3D:
	var node := joint(parent, pos, angle)
	limbs.append(node)
	limb_base_rot.append(node.rotation)
	return node

## A tapered, creased leaf with a bent midrib. Local leaf direction is +X.
func append_blade(surf: SurfaceTool, pos: Vector3, length: float, width: float, rise: float, angle: float,
		base_col := Color.WHITE, mid_col := Color.WHITE, tip_col := Color.WHITE) -> void:
	var rotation_basis := Basis(Vector3.UP,angle)
	var root := Vector3.ZERO
	var ridge := Vector3(length*0.47,rise*0.65+width*0.32,0)
	var left := Vector3(length*0.43,rise*0.62,width/2)
	var right := Vector3(length*0.43,rise*0.62,-width/2)
	var tip := Vector3(length,rise,0)
	var verts: Array[Vector3] = [root,ridge,left,root,right,ridge,ridge,tip,left,ridge,right,tip]
	var cols: Array[Color] = [base_col,mid_col,mid_col,base_col,mid_col,mid_col,mid_col,tip_col,mid_col,mid_col,mid_col,tip_col]
	for idx in verts.size():
		surf.set_color(cols[idx])
		surf.add_vertex(pos+rotation_basis*verts[idx])

func leaf(parent: Node3D, pos: Vector3, length: float, width: float, rise: float, angle: float, is_grass := false) -> void:
	var h_seed := pos.x * 37.1 + pos.y * 91.7 + pos.z * 53.3 + angle * 17.9
	var v_lum := fposmod(sin(h_seed) * 43758.5453, 1.0)
	var v_warm := fposmod(sin(h_seed * 1.37 + 2.1) * 28461.71, 1.0)
	var r_shift := lerpf(0.92, 1.09, v_warm)
	var g_shift := lerpf(0.95, 1.06, v_lum)
	var b_shift := lerpf(0.88, 1.04, 1.0 - v_warm)
	var base_c: Color
	var mid_c: Color
	var tip_c: Color
	if is_grass:
		var m := lerpf(0.90, 1.08, v_lum)
		base_c = Color(0.66 * r_shift * m, 0.68 * g_shift * m, 0.58 * b_shift * m, 1.0)
		mid_c = Color(0.94 * r_shift * m, 0.96 * g_shift * m, 0.90 * b_shift * m, 1.0)
		tip_c = Color(1.08 * r_shift * m, 1.08 * g_shift * m, 0.96 * b_shift * m, 1.0)
	else:
		var y_world := (0.0 if parent == self else parent.position.y) + pos.y
		var r_world := Vector2(pos.x, pos.z).length()
		var height_ao := lerpf(0.68, 1.07, clampf((y_world - 0.16) / 0.78, 0.0, 1.0))
		var radial_ao := lerpf(0.80, 1.06, clampf(r_world / 0.32, 0.0, 1.0))
		var ao := clampf((height_ao * 0.65 + radial_ao * 0.35) * lerpf(0.92, 1.08, v_lum), 0.62, 1.14)
		base_c = Color(ao * 0.84 * r_shift, ao * 0.85 * g_shift, ao * 0.82 * b_shift, 1.0)
		mid_c = Color(ao * 0.98 * r_shift, ao * 0.99 * g_shift, ao * 0.96 * b_shift, 1.0)
		tip_c = Color(ao * 1.06 * r_shift, ao * 1.06 * g_shift, ao * 1.01 * b_shift, 1.0)
	append_blade(surface_for(parent,blade),pos,length,width,rise,angle,base_c,mid_c,tip_c)

static func _taxon_string(plant: Dictionary, profiles: Dictionary = {}) -> String:
	var parts := PackedStringArray()
	if plant.has("planting_record") and plant.planting_record is Dictionary:
		parts.append(str(plant.planting_record.get("taxon", "")))
	parts.append(str(plant.get("class_taxon", "")))
	parts.append(str(plant.get("seed_taxon", "")))
	if plant.has("crown_survey") and plant.crown_survey is Dictionary:
		parts.append(str(plant.crown_survey.get("taxon", "")))
	var lp: Variant = plant.get("leaf_profile")
	if lp != null and profiles.has(lp):
		var prof: Variant = profiles[lp]
		if prof is Dictionary:
			parts.append(str(prof.get("taxon", "")))
	return " ".join(parts).strip_edges().to_lower()

static func tree_guild(plant: Dictionary, profiles: Dictionary = {}) -> String:
	var explicit := str(plant.get("canopy_guild", ""))
	if not explicit.is_empty():
		return explicit
	var tax := _taxon_string(plant, profiles)
	if tax.contains("araucaria"):
		return "araucaria"
	if tax.contains("cecropia") or tax.contains("embauba"):
		return "candelabra"
	if tax.contains("pinus") or tax.contains("pine") or tax.contains("picea") or tax.contains("abies") or tax.contains("conifer"):
		return "conifer"
	if tax.contains("trema") or tax.contains("heliocarpus") or tax.contains("schizolobium") or tax.contains("betula") or tax.contains("pioneer"):
		return "pioneer"
	return "hardwood"

static func kind_for(plant: Dictionary, profiles: Dictionary = {}) -> String:
	var f: String = str(plant.form)
	return f + ":" + tree_guild(plant, profiles) if f == "Tree" else f

func _leaf_tuft(parent: Node3D, center: Vector3, count: int, blade_len: float, blade_wid: float, spread: float, seed_off: float) -> void:
	for k in count:
		var az := (k + seed_off) * 2.3999632
		var r := spread * (0.25 + 0.75 * fmod((k + seed_off) * 0.6180339, 1.0))
		var dy := (fmod((k + seed_off) * 0.37, 1.0) - 0.35) * spread * 0.75
		var pos := center + Vector3(cos(az) * r, dy, sin(az) * r)
		leaf(parent, pos, blade_len, blade_wid, blade_len * (0.28 * cos(k * 1.3)), az)

func build_tree(guild := "hardwood") -> void:
	body = Node3D.new()
	add_child(body)
	match guild:
		"candelabra":
			# Slender pale-barked Cecropia-type pioneer with sparse upper forks & palmate leaf rosettes.
			axis(body, Vector3.ZERO, Vector3(0.015, 0.40, 0.008), 0.036, 0.025, bark)
			axis(body, Vector3(0.015, 0.40, 0.008), Vector3(-0.006, 0.76, 0.010), 0.025, 0.017, bark)
			for i in 5:
				var az := i * TAU / 5.0 + 0.3
				var start_y := 0.62 + 0.035 * float(i % 3)
				var b := limb_joint(body, Vector3(0.004, start_y, 0.009), az)
				var mid := Vector3(0.14, 0.16, 0)
				var tip := Vector3(0.24, 0.28, 0)
				axis(b, Vector3.ZERO, mid, 0.014, 0.009, bark)
				axis(b, mid, tip, 0.009, 0.005, bark)
				for j in 7:
					leaf(b, tip, 0.17, 0.082, -0.03, j * TAU / 7.0)
			_leaf_tuft(body, Vector3(-0.006, 0.94, 0.010), 8, 0.16, 0.08, 0.06, 1.0)
		"araucaria":
			# Brazilian Paraná pine (Araucaria angustifolia): tall clear straight bole
			# crowned by upturned candelabra limb whorls and flat-topped needle umbrellas.
			axis(body, Vector3.ZERO, Vector3(0.008, 0.56, -0.005), 0.048, 0.028, bark)
			axis(body, Vector3(0.008, 0.56, -0.005), Vector3(0.0, 0.92, 0.0), 0.028, 0.011, bark)
			var whorls := [
				[0.68, 0.34, 6, 0.14],
				[0.80, 0.39, 7, 0.13],
				[0.90, 0.27, 6, 0.09],
			]
			for w_idx in whorls.size():
				var w: Array = whorls[w_idx]
				var wy: float = float(w[0])
				var span: float = float(w[1])
				var count_b: int = int(w[2])
				var upturn: float = float(w[3])
				for k in count_b:
					var az := float(k) * TAU / float(count_b) + float(w_idx) * 0.52
					var b := limb_joint(body, Vector3(0.003 * (1.0 - float(w_idx) * 0.4), wy, 0.0), az)
					var mid := Vector3(span * 0.62, -0.015, 0.0)
					var tip := Vector3(span, upturn, 0.0)
					axis(b, Vector3.ZERO, mid, 0.014, 0.009, bark)
					axis(b, mid, tip, 0.009, 0.004, bark)
					_leaf_tuft(b, mid + Vector3(0.03, 0.04, 0.0), 5, 0.11, 0.045, 0.055, w_idx * 13 + k)
					_leaf_tuft(b, tip, 9, 0.125, 0.052, 0.075, w_idx * 17 + k)
			_leaf_tuft(body, Vector3(0.0, 0.96, 0.0), 12, 0.13, 0.055, 0.11, 7.0)
		"conifer":
			# Central tapered leader with whorled descending tiers.
			axis(body, Vector3.ZERO, Vector3(0.010, 0.50, -0.006), 0.044, 0.024, bark)
			axis(body, Vector3(0.010, 0.50, -0.006), Vector3(0.0, 0.96, 0.0), 0.024, 0.008, bark)
			for tier in 6:
				var frac := float(tier) / 5.0
				var y := 0.28 + frac * 0.58
				var span := 0.30 * (1.0 - frac * 0.72)
				var branches := 5 if tier < 4 else 4
				for k in branches:
					var b := limb_joint(body, Vector3.UP * y, k * TAU / branches + tier * 0.55)
					var tip := Vector3(span, -0.04 * (1.0 - frac), 0)
					axis(b, Vector3.ZERO, tip, 0.012 * (1.0 - 0.5 * frac), 0.004, bark)
					_leaf_tuft(b, tip * 0.65, 5, 0.11, 0.055, 0.05, tier * 7 + k)
					_leaf_tuft(b, tip, 6, 0.10, 0.05, 0.045, tier * 11 + k)
			_leaf_tuft(body, Vector3(0, 0.94, 0), 6, 0.09, 0.045, 0.03, 5.0)
		"pioneer":
			# Open, spreading layered tiers (Trema / Heliocarpus style).
			axis(body, Vector3.ZERO, Vector3(0.018, 0.38, -0.010), 0.044, 0.028, bark)
			axis(body, Vector3(0.018, 0.38, -0.010), Vector3(-0.008, 0.78, 0.012), 0.028, 0.014, bark)
			for i in 8:
				var frac := float(i) / 7.0
				var b := limb_joint(body, Vector3(lerpf(0.016, -0.006, frac), 0.36 + 0.42 * frac, lerpf(-0.008, 0.010, frac)), i * 2.3999632)
				var span := 0.34 * (1.0 - 0.42 * frac)
				var mid := Vector3(span * 0.55, 0.09, 0)
				var tip := Vector3(span, 0.14 + 0.04 * frac, 0)
				axis(b, Vector3.ZERO, mid, 0.016, 0.010, bark)
				axis(b, mid, tip, 0.010, 0.004, bark)
				for side in [-1.0, 1.0]:
					var twig := mid + Vector3(span * 0.32, 0.06, side * span * 0.30)
					axis(b, mid, twig, 0.008, 0.003, bark)
					_leaf_tuft(b, twig, 6, 0.125, 0.072, 0.055, i * 5 + side)
				_leaf_tuft(b, tip, 8, 0.13, 0.075, 0.065, i * 9)
			_leaf_tuft(body, Vector3(-0.008, 0.90, 0.012), 10, 0.13, 0.075, 0.09, 3.0)
		_:
			# Broadleaf canopy hardwood: flared curved bole, bifurcating scaffold limbs, dense rounded crown.
			axis(body, Vector3.ZERO, Vector3(0.012, 0.15, 0.006), 0.062, 0.046, bark)
			axis(body, Vector3(0.012, 0.15, 0.006), Vector3(-0.014, 0.62, 0.015), 0.046, 0.022, bark)
			axis(body, Vector3(-0.014, 0.62, 0.015), Vector3(0.006, 0.86, -0.005), 0.022, 0.009, bark)
			for i in 7:
				var frac := float(i) / 6.0
				var b := limb_joint(body, Vector3(lerpf(0.005, -0.008, frac), 0.34 + 0.38 * frac, lerpf(0.010, 0.005, frac)), i * 2.3999632)
				var span := 0.28 * (1.0 - 0.30 * frac)
				var fork := Vector3(span * 0.55, 0.14, 0)
				axis(b, Vector3.ZERO, fork, 0.020 * (1.0 - 0.3 * frac), 0.011, bark)
				for side in [-1.0, 1.0]:
					var sub := fork + Vector3(span * 0.48, 0.12 + 0.03 * frac, side * span * 0.36)
					axis(b, fork, sub, 0.010, 0.004, bark)
					_leaf_tuft(b, sub, 9, 0.135, 0.082, 0.075, i * 7 + side * 3.0)
			_leaf_tuft(body, Vector3(0.006, 0.90, -0.005), 12, 0.14, 0.085, 0.10, 11.0)

func build_shrub() -> void:
	body = Node3D.new()
	add_child(body)
	# Multi-stemmed spreading woody shrub with low forked stems and dense overlapping foliage clusters.
	for i in 5:
		var az := float(i) * TAU / 5.0 + 0.25
		var b := limb_joint(body, Vector3(0.0, 0.04, 0.0), az)
		var mid := Vector3(0.16, 0.34 + 0.04 * float(i % 2), 0.0)
		var tip := Vector3(0.32, 0.72 + 0.06 * float(i % 3), 0.0)
		axis(b, Vector3.ZERO, mid, 0.022, 0.013, bark)
		axis(b, mid, tip, 0.013, 0.005, bark)
		for side in [-1.0, 1.0]:
			var fork := mid + Vector3(0.11, 0.16, side * 0.14)
			axis(b, mid, fork, 0.009, 0.004, bark)
			_leaf_tuft(b, fork, 7, 0.125, 0.070, 0.075, i * 6 + side)
		_leaf_tuft(b, tip, 9, 0.130, 0.075, 0.085, i * 11)
	_leaf_tuft(body, Vector3(0.0, 0.86, 0.0), 10, 0.130, 0.075, 0.11, 2.0)

func build_palm() -> void:
	body = Node3D.new()
	add_child(body)
	axis(body, Vector3.ZERO, Vector3(0.024, 0.42, 0.010), 0.044, 0.035, bark)
	axis(body, Vector3(0.024, 0.42, 0.010), Vector3(0.008, 0.78, 0.018), 0.035, 0.028, bark)
	axis(body, Vector3(0.008, 0.78, 0.018), Vector3(0.004, 0.90, 0.016), 0.030, 0.026, stem)
	for i in 11:
		var f := limb_joint(body, Vector3(0.004, 0.88, 0.016), i * TAU / 11.0)
		foliage.append(f)
		var last := Vector3.ZERO
		for j in range(1, 8):
			var t := j / 7.0
			var p := Vector3(0.55 * t, 0.40 * t - 0.58 * t * t, 0)
			axis(f, last, p, 0.010 * (1.1 - t), 0.005 * (1.1 - t), stem)
			for sign_z in [-1.0, 1.0]:
				leaf(f, p, 0.18 * (1.2 - t), 0.026, -0.07, sign_z * 0.95)
			last = p

func build_flower() -> void:
	axis(self,Vector3.ZERO,Vector3.UP*0.72,0.019,0.014,stem)
	for i in 5:
		leaf(self,Vector3.UP*(0.18+i*0.10),0.28-i*0.016,0.14,-0.06,i*2.4)
	sunflower_tip = joint(self,Vector3.UP*0.72,0)
	axis(sunflower_tip,Vector3.ZERO,Vector3.UP*0.21,0.014,0.012,stem)
	leaf(sunflower_tip,Vector3.UP*0.04,0.20,0.14,-0.06,5*2.4)
	sunflower_head = joint(sunflower_tip,Vector3.UP*0.21,0)
	var gold := material("#edb92f", true)
	var centre := material("#59432a")
	var petal_builder := SurfaceTool.new()
	petal_builder.begin(Mesh.PRIMITIVE_TRIANGLES)
	append_blade(petal_builder,Vector3.ZERO,0.205,0.068,-0.02,0.,Color(0.82,0.74,0.68),Color(0.98,0.96,0.92),Color(1.06,1.04,0.96))
	petal_builder.generate_normals()
	var petal_mesh := petal_builder.commit()
	for i in 19:
		var petal := part(sunflower_head,petal_mesh,gold,Vector3.ZERO)
		petal.rotation.y = i*TAU/19
		petals.append(petal)
	ellipsoid(sunflower_head,Vector3.UP*0.017,Vector3(0.19,0.063,0.19),centre)

func build_sensitive() -> void:
	axis(self,Vector3.ZERO,Vector3.UP*0.88,0.02,0.01,stem)
	for i in 9:
		var twig := joint(self,Vector3.UP*(0.24+i*0.073),i*2.4)
		foliage.append(twig)
		twig.rotation.z = atan2(0.13,0.45)+0.12
		axis(twig,Vector3.ZERO,Vector3.RIGHT*Vector2(0.45,0.13).length(),0.012,0.003,stem)
		# Both ranks hinge around the rachis. Each row shares one transform,
		# keeping every leaflet base fixed along that axis during closure.
		var pair: Array[Node3D] = []
		for side: float in [-1.0,1.0]:
			var row := joint(twig,Vector3.ZERO,0)
			pair.append(row)
			for j in 7:
				leaf(row,Vector3.RIGHT*(0.063*j),0.13-j*0.007,0.046,0.015,side*1.12)
		leaflet_pairs.append(pair)

func build_bean() -> void:
	axis(self,Vector3.ZERO,Vector3.UP,0.013,0.012,bark)
	var last := Vector3(0.037,0,0)
	for i in range(1,25):
		var t := i/24.0
		var point := Vector3(0.037*cos(t*TAU*3),t,0.037*sin(t*TAU*3))
		axis(self,last,point,0.012,0.01,stem)
		if i%4==0:
			var sprig := joint(self,point,i*0.73)
			for angle in [-0.7,0.0,0.7]:
				leaf(sprig,Vector3.ZERO,0.21,0.095,0.025,angle)
		last = point

func build_grass() -> void:
	for i in 56:
		var a := i * 2.3999632
		var u := fmod(i * 0.6180339, 1.0)
		var radius := 0.54 * sqrt(u)
		var edge_fade := lerpf(1.0, 0.52, clampf(radius / 0.54, 0.0, 1.0))
		leaf(
			self,
			Vector3(cos(a) * radius, 0, sin(a) * radius),
			(0.22 + 0.42 * fmod(i * 0.37, 1.0)) * edge_fade,
			0.024,
			(0.56 + 0.44 * fmod(i * 0.73, 1.0)) * edge_fade,
			a + sin(float(i) * 1.9) * 0.35,
			true,
		)

func configure(plant: Dictionary, profiles: Dictionary = {}) -> void:
	kind = kind_for(plant, profiles)
	var form_name: String = str(plant.form)
	stem = material("#55783d")
	var guild := tree_guild(plant, profiles) if form_name == "Tree" else ""
	var leaf_hex := "#4f8746"
	var bark_hex := "#765d40"
	if form_name == "Grass":
		leaf_hex = "#699044"
	elif form_name == "Tree":
		match guild:
			"candelabra":
				leaf_hex = "#628f53"
				bark_hex = "#918c7e"
			"pioneer":
				leaf_hex = "#588d48"
				bark_hex = "#7d684f"
			"araucaria":
				leaf_hex = "#2c5b33"
				bark_hex = "#5c4636"
			"conifer":
				leaf_hex = "#365f3d"
				bark_hex = "#684e38"
			_:
				leaf_hex = "#457a40"
				bark_hex = "#6c543c"
	base_blade_color = Color(leaf_hex)
	base_bark_color = Color(bark_hex)
	blade = material(leaf_hex, true)
	bark = material(bark_hex, false)
	match form_name:
		"Tree": build_tree(guild)
		"Shrub": build_shrub()
		"Palm": build_palm()
		"Sunflower": build_flower()
		"Sensitive": build_sensitive()
		"Bean": build_bean()
		"Grass": build_grass()
	for parent: Node3D in surfaces:
		for mat: Material in surfaces[parent]:
			var builder: SurfaceTool = surfaces[parent][mat]
			if mat == blade:
				builder.generate_normals()
			var piece := part(parent, builder.commit(), mat, Vector3.ZERO)
			if mat == blade:
				piece.set_meta("surface_role", "foliage")
			elif mat == bark:
				piece.set_meta("surface_role", "wood")
			else:
				piece.set_meta("surface_role", "stem")
			if mat == blade and not foliage.has(parent):
				foliage.append(piece)
	for petal in petals:
		petal.set_meta("surface_role", "flower")
	surfaces.clear()

static func sunflower_opening(plant: Dictionary) -> float:
	return smoothstep(1.1,1.6,float(plant.structural)/float(plant.stems))

func update_pose(plant: Dictionary, frame: Dictionary) -> void:
	for piece in foliage:
		piece.visible = plant.area_m2 > 0.0
	var key: int = plant.id
	position = plant.position
	var heading := fmod(key*2.4,TAU)
	var attitude := Basis(Vector3.UP,heading)
	var h_m := maxf(float(plant.height_m) * float(plant.get("scale_factor", 1.0)), 0.0001)
	# East is +X and north is -Z. Bend about the planted base in world axes.
	var wind_v: Vector2 = frame.get("wind", Vector2.ZERO)
	var wind := Vector3(wind_v.x, 0.0, -wind_v.y)
	var phase := float(int(frame.get("at", 0)) % 86400) / 3600.0
	if not wind.is_zero_approx():
		var lean := 0.015*(0.5+0.5*sin(phase+key))*minf(wind.length(),4.0)
		attitude = Basis(Vector3.UP.cross(wind.normalized()),lean)*attitude
	var form_name: String = str(plant.form)
	if form_name in ["Tree", "Shrub", "Palm", "Bean", "Grass"]:
		var sx := lerpf(0.84, 1.20, plant_hash(key, 7))
		var sz := lerpf(0.84, 1.20, plant_hash(key, 13))
		basis = attitude.scaled(Vector3(h_m * sx, h_m, h_m * sz))
		if body != null:
			var lean_dir := plant_hash(key, 3) * TAU
			var lean_mag := lerpf(0.015, 0.068, plant_hash(key, 5))
			body.basis = Basis(Vector3(cos(lean_dir), 0.0, sin(lean_dir)), lean_mag)
		if bark != null:
			bark.albedo_color = individual_tint(base_bark_color, plant)
		for idx in limbs.size():
			var limb := limbs[idx]
			var base_r := limb_base_rot[idx]
			var dyaw := lerpf(-0.42, 0.42, plant_hash(key, 100 + idx * 3))
			var dpitch := lerpf(-0.20, 0.22, plant_hash(key, 101 + idx * 3))
			var lscale := lerpf(0.76, 1.26, plant_hash(key, 102 + idx * 3))
			limb.rotation = Vector3(base_r.x, base_r.y + dyaw, base_r.z + dpitch)
			limb.scale = Vector3(lscale, lerpf(0.86, 1.16, plant_hash(key, 103 + idx * 3)), lscale)
	else:
		basis = attitude.scaled(Vector3.ONE * h_m)
	if kind=="Sensitive":
		var fold := (PI/2)*clampf(-frame.sun_direction.y*6,0,1)
		for pair in leaflet_pairs:
			pair[0].rotation.x = -fold
			pair[1].rotation.x = fold
	elif kind=="Sunflower":
		var opening := sunflower_opening(plant)
		for petal in petals:
			petal.scale = Vector3(0.3+0.7*opening,1,0.45+0.55*opening)
		# Illustrative bend in the east-up plane. Dawn and dusk are the turning
		# points. With no sunrise/sunset cycle the growing tip stays upright.
		var phase_fraction = frame.sunrise_cycle_fraction
		var east_lean := 0.0 if phase_fraction==null else cos(TAU*float(phase_fraction))
		var local_east := Vector3.RIGHT.rotated(Vector3.UP,-heading)
		var bend := atan(east_lean)*(1.0-opening)
		var bend_axis := Vector3.UP.cross(local_east)
		sunflower_tip.quaternion = Quaternion(bend_axis,bend)
		sunflower_head.quaternion = Quaternion(bend_axis,opening*atan2(0.96,0.28))
