extends Node3D
## Distant botanical silhouettes. One instanced buffer per silhouette in this tile.
const SurveyedSpecimen = preload("res://surveyed_specimen.gd")
const Specimen = preload("res://specimen.gd")
var batches := {}
var handoff_batches := {}
var handoff_shadows := {}
var handoff_mats := {}
var meshes := {}

static func batch_for(p: Dictionary, profiles: Dictionary = {}) -> String:
	if p.has("crown_survey"):
		return "SurveyedStem"
	var form: String = p.form
	if form=="Tree" and p.area_m2>0.0:
		match Specimen.tree_guild(p, profiles):
			"araucaria": return "TreeAraucaria"
			"pioneer": return "TreePioneer"
			"candelabra": return "TreeCandelabra"
			"conifer": return "TreeConifer"
	if form=="Sunflower" and Specimen.sunflower_opening(p)>=0.5:
		form = "SunflowerOpen"
	return form+"Bare" if p.area_m2==0.0 else form

static func has_shoot(p: Dictionary) -> bool:
	return p.height_m>0.0 and (p.form!="Grass" or p.area_m2>0.0)
const STEM := Color("#705c43")
const LEAF := Color("#508044")
const FLOWER := Color("#eabe48")

static func triangle(s: SurfaceTool, a: Vector3, b: Vector3, c: Vector3, tint: Color) -> void:
	var normal := (c-a).cross(b-a).normalized()
	for point in [a,b,c]:
		s.set_normal(normal)
		s.set_color(tint)
		s.add_vertex(point)

static func ring(s: SurfaceTool, y0: float, r0: float, y1: float, r1: float, tint: Color, top_offset := Vector3.ZERO) -> void:
	for i in 6:
		var a := Vector3(cos(i*TAU/6),0,sin(i*TAU/6))
		var b := Vector3(cos((i+1)*TAU/6),0,sin((i+1)*TAU/6))
		var lo := Vector3.UP*y0
		var hi := Vector3.UP*y1+top_offset
		if r0>0:
			triangle(s,lo+a*r0,lo+b*r0,hi+a*r1,tint)
		if r1>0:
			triangle(s,lo+b*r0,hi+b*r1,hi+a*r1,tint)

static func blade(s: SurfaceTool, y: float, angle: float, length_m: float, tip_up: float, width: float, tint: Color, offset: Vector3 = Vector3.ZERO) -> void:
	var along := Vector3(cos(angle),0,sin(angle))
	var across := Vector3(-along.z,0,along.x)
	var base := offset+Vector3.UP*y
	var mid := base+length_m*0.48*along+Vector3.UP*(tip_up*0.45+0.06)
	var tip := base+length_m*along+Vector3.UP*tip_up
	triangle(s,base,mid+width*across,tip,tint)
	triangle(s,base,tip,mid-width*across,tint)

static func crown_lobe(s: SurfaceTool, center: Vector3, rx: float, ry: float, tint_lo: Color, tint_hi: Color) -> void:
	var base := Vector3(center.x, 0.0, center.z)
	for i in 6:
		var a0 := float(i) * TAU / 6.0
		var a1 := float(i + 1) * TAU / 6.0
		var v0 := Vector3(cos(a0) * rx, 0.0, sin(a0) * rx)
		var v1 := Vector3(cos(a1) * rx, 0.0, sin(a1) * rx)
		var bot := base + Vector3.UP * (center.y - ry * 0.72)
		var mid := base + Vector3.UP * center.y
		var top := base + Vector3.UP * (center.y + ry)
		triangle(s, bot, mid + v1, mid + v0, tint_lo)
		triangle(s, mid + v0, mid + v1, top, tint_hi)

static func mesh_for(batch: String) -> Mesh:
	if batch in ["SurveyedStem", "SurveyedCrown"]:
		return SurveyedSpecimen.mesh_for(batch == "SurveyedCrown", false)
	var form := batch.trim_suffix("Bare")
	var leafy := batch==form
	var s := SurfaceTool.new()
	s.begin(Mesh.PRIMITIVE_TRIANGLES)
	if form!="Grass":
		var stem_col := STEM
		var stem_top := 0.78 if form=="Tree" else 0.91
		var stem_base := 0.038 if form in ["Tree","TreeAraucaria","TreePioneer","TreeCandelabra","TreeConifer","Palm"] else 0.018
		match form:
			"TreeAraucaria":
				stem_col = Color("#5c4636")
				stem_top = 0.88
			"TreePioneer":
				stem_col = Color("#7d684f")
				stem_top = 0.76
			"TreeCandelabra":
				stem_col = Color("#918c7e")
				stem_top = 0.76
				stem_base = 0.030
			"TreeConifer":
				stem_col = Color("#684e38")
				stem_top = 0.94
			"Tree":
				stem_col = Color("#6c543c")
		ring(s,0,stem_base,stem_top,0.011,stem_col)
	match form:
		"TreeAraucaria":
			# Flat-topped candelabra silhouette matching Specimen("araucaria").
			var a_lo := Color("#264d2c")
			var a_hi := Color("#366b3d")
			for k in 6:
				var az := float(k) * TAU / 6.0 + 0.25
				var c := Vector3(cos(az) * 0.30, 0.80, sin(az) * 0.30)
				ring(s, 0.68, 0.013, 0.80, 0.005, Color("#5c4636"), Vector3(c.x * 0.88, 0.0, c.z * 0.88))
				crown_lobe(s, c, 0.145, 0.065, a_lo, a_hi)
			crown_lobe(s, Vector3(0.0, 0.91, 0.0), 0.32, 0.075, a_lo.lightened(0.05), a_hi.lightened(0.10))
		"TreePioneer":
			# Open spreading layered tiers matching Specimen("pioneer").
			var p_leaf := Color("#588d48")
			for k in 6:
				var frac := float(k) / 5.0
				var az := float(k) * 2.3999632 + 0.3
				var span := 0.26 * (1.0 - 0.35 * frac)
				var y := 0.44 + 0.38 * frac
				var c := Vector3(cos(az) * span, y, sin(az) * span)
				ring(s, y - 0.08, 0.013, y, 0.004, Color("#7d684f"), Vector3(c.x * 0.8, 0.0, c.z * 0.8))
				crown_lobe(s, c, 0.165, 0.105, p_leaf.darkened(0.22), p_leaf.lightened(0.06))
			crown_lobe(s, Vector3(0.0, 0.88, 0.0), 0.19, 0.11, p_leaf.darkened(0.08), p_leaf.lightened(0.12))
		"TreeCandelabra":
			# Slender Cecropia silhouette with sparse upper palmate forks matching Specimen("candelabra").
			var c_leaf := Color("#628f53")
			for k in 5:
				var az := float(k) * TAU / 5.0 + 0.3
				var c := Vector3(cos(az) * 0.24, 0.86 + 0.03 * float(k % 2), sin(az) * 0.24)
				ring(s, 0.64, 0.013, c.y, 0.005, Color("#918c7e"), Vector3(c.x * 0.9, 0.0, c.z * 0.9))
				crown_lobe(s, c, 0.15, 0.075, c_leaf.darkened(0.18), c_leaf.lightened(0.08))
			crown_lobe(s, Vector3(0.0, 0.94, 0.0), 0.14, 0.07, c_leaf.darkened(0.08), c_leaf.lightened(0.10))
		"TreeConifer":
			# Tapered descending whorled conifer matching Specimen("conifer").
			var f_leaf := Color("#365f3d")
			for tier in 5:
				var frac := float(tier) / 4.0
				var y := 0.30 + frac * 0.56
				var rad := 0.30 * (1.0 - frac * 0.68)
				crown_lobe(s, Vector3(0.0, y, 0.0), rad, 0.11, f_leaf.darkened(0.24), f_leaf.lightened(0.05))
			crown_lobe(s, Vector3(0.0, 0.92, 0.0), 0.10, 0.09, f_leaf.darkened(0.08), f_leaf.lightened(0.10))
		"Tree":
			if leafy:
				# Multi-lobe broadleaf hardwood matching Specimen("hardwood") palette & silhouette.
				var h_leaf := Color("#457a40")
				for k in 5:
					var az := float(k) * 2.3999632 + 0.4
					var y_off := 0.56 + 0.06 * float(k % 3)
					var dist := 0.17 + 0.04 * float(k % 2)
					var c := Vector3(cos(az) * dist, y_off, sin(az) * dist)
					ring(s, 0.44 + 0.04 * float(k % 2), 0.015, y_off, 0.006, Color("#6c543c"), Vector3(c.x * 0.75, 0.0, c.z * 0.75))
					crown_lobe(s, c, 0.18, 0.145, h_leaf.darkened(0.22), h_leaf.darkened(0.02))
				crown_lobe(s, Vector3(0.05, 0.76, -0.04), 0.195, 0.15, h_leaf.darkened(0.12), h_leaf.lightened(0.06))
				crown_lobe(s, Vector3(-0.04, 0.85, 0.03), 0.165, 0.14, h_leaf.darkened(0.05), h_leaf.lightened(0.11))
			else:
				for i in 9:
					var y := 0.33+0.065*i
					var tip := Vector3(cos(i*2.4),0,-sin(i*2.4))*0.25*(1.0-i/15.0)
					ring(s,y,0.017,y+0.17,0,STEM,tip)
		"Shrub":
			if leafy:
				for k in 5:
					var az := float(k) * 2.3999632 + 0.2
					var c := Vector3(cos(az) * 0.22, 0.48 + 0.08 * float(k % 2), sin(az) * 0.22)
					ring(s, 0.04, 0.014, c.y, 0.005, STEM, Vector3(c.x * 0.75, 0.0, c.z * 0.75))
					crown_lobe(s, c, 0.21, 0.16, LEAF.darkened(0.22), LEAF.darkened(0.03))
				crown_lobe(s, Vector3(0.0, 0.72, 0.0), 0.22, 0.16, LEAF.darkened(0.10), LEAF.lightened(0.08))
			else:
				for k in 5:
					var az := float(k) * TAU / 5.0
					ring(s, 0.04, 0.015, 0.68, 0.004, STEM, Vector3(cos(az) * 0.26, 0.0, sin(az) * 0.26))
		"Palm":
			if leafy:
				for i in 9:
					blade(s,0.91,i*TAU/9,0.57,-0.13,0.09,LEAF)
		"Sunflower","SunflowerOpen":
			if leafy:
				for i in 5:
					blade(s,0.2+0.11*i,i*2.4,0.24,-0.05,0.07,LEAF)
			if form=="SunflowerOpen":
				for i in 10:
					blade(s,0.92,i*TAU/10,0.19,-0.03,0.05,FLOWER)
			else:
				ring(s,0.88,0,0.92,0.08,LEAF)
			ring(s,0.92,0.08,1.0,0,Color("#604433"))
		"Sensitive" when leafy:
			for i in 7:
				var angle:=i*2.4
				var y:=0.23+0.1*i
				blade(s,y,angle,0.40,0.10,0.017,LEAF)
				for j in 3:
					var offset:=Vector3(cos(angle),0,sin(angle))*(j+1)*0.10
					for side in [-1.,1.]:
						blade(s,y+0.023*(j+1),angle+side,0.1,0.025,0.023,LEAF,offset)
		"Bean" when leafy:
			for i in 5:
				for j in [-0.65,0.,0.65]:
					blade(s,0.18+i*0.16,i*2.4+j,0.22,0.06,0.06,LEAF)
		"Grass":
			for i in 11:
				blade(s,0,i*2.4,0.22+0.12*(i%3),0.60+0.10*(i%5),0.04,LEAF)
	var mat := StandardMaterial3D.new()
	mat.vertex_color_use_as_albedo = true
	mat.roughness = 0.88
	mat.metallic_specular = 0.14
	mat.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
	mat.backlight_enabled = true
	mat.backlight = Color("#4c6e32")
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	s.set_material(mat)
	return s.commit()

static func pose(p: Dictionary, batch := "") -> Transform3D:
	if batch in ["SurveyedStem", "SurveyedCrown"]:
		var local_pose := SurveyedSpecimen.pose_for(p, batch == "SurveyedCrown")
		local_pose.origin += Vector3(p.position)
		return local_pose
	var h := maxf(p.height_m, 0.0001)
	var pid := int(p.id)
	var sx := lerpf(0.84, 1.20, Specimen.plant_hash(pid, 7)) if str(p.form) in ["Tree", "Shrub", "Palm", "Bean", "Grass"] else 1.0
	var sz := lerpf(0.84, 1.20, Specimen.plant_hash(pid, 13)) if str(p.form) in ["Tree", "Shrub", "Palm", "Bean", "Grass"] else 1.0
	var basis := Basis(Vector3.UP,fmod(pid*2.4,TAU)).scaled(Vector3(h * sx, h, h * sz))
	return Transform3D(basis,p.position)

static func instance_tint(p: Dictionary, batch: String, overlay_mode: String) -> Color:
	if batch == "SurveyedStem":
		return Color.WHITE
	return Specimen.physiology_color(Color.WHITE, p, overlay_mode)

func update_batches(groups: Dictionary, bounds := AABB(), overlay_mode: String = "natural") -> void:
	for form in batches:
		if not groups.has(form):
			batches[form].multimesh.visible_instance_count = 0
	for form in groups:
		if not batches.has(form):
			var instance := MultiMeshInstance3D.new()
			instance.multimesh = MultiMesh.new()
			instance.multimesh.transform_format = MultiMesh.TRANSFORM_3D
			instance.multimesh.use_colors = true
			if not meshes.has(form):
				meshes[form] = mesh_for(form)
			instance.multimesh.mesh = meshes[form]
			add_child(instance)
			batches[form] = instance
		var data: MultiMesh = batches[form].multimesh
		data.custom_aabb = bounds
		var count: int = groups[form].size()
		if data.instance_count<count:
			data.instance_count=count
		data.visible_instance_count=count
		for i in count:
			var p: Dictionary = groups[form][i]
			data.set_instance_transform(i,pose(p,form))
			data.set_instance_color(i,instance_tint(p,form,overlay_mode))

func update_handoff(
	groups: Dictionary,
	bounds := AABB(),
	overlay_mode: String = "natural",
	fade_near: float = 0.0,
	fade_far: float = 0.0,
) -> void:
	for form in handoff_batches:
		if not groups.has(form) or fade_far <= fade_near:
			handoff_batches[form].multimesh.visible_instance_count = 0
	for form in handoff_shadows:
		if not groups.has(form) or fade_far <= fade_near:
			handoff_shadows[form].multimesh.visible_instance_count = 0
	if fade_far <= fade_near:
		return
	for form in groups:
		if not handoff_batches.has(form):
			if not meshes.has(form):
				meshes[form] = mesh_for(form)
			var base_mat := meshes[form].surface_get_material(0) as StandardMaterial3D
			var mat := base_mat.duplicate() as StandardMaterial3D if base_mat != null else StandardMaterial3D.new()
			mat.distance_fade_mode = BaseMaterial3D.DISTANCE_FADE_PIXEL_DITHER
			handoff_mats[form] = mat
			# Visual cross-fade mesh never writes into the shadow map (avoids dithered shadow noise).
			var instance := MultiMeshInstance3D.new()
			instance.multimesh = MultiMesh.new()
			instance.multimesh.transform_format = MultiMesh.TRANSFORM_3D
			instance.multimesh.use_colors = true
			instance.multimesh.mesh = meshes[form]
			instance.material_override = mat
			instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
			add_child(instance)
			handoff_batches[form] = instance
			# Opaque non-dithered shadow proxy keeps ground shadows rock-steady across the fade band.
			var sh := MultiMeshInstance3D.new()
			sh.multimesh = MultiMesh.new()
			sh.multimesh.transform_format = MultiMesh.TRANSFORM_3D
			sh.multimesh.mesh = meshes[form]
			sh.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_SHADOWS_ONLY
			add_child(sh)
			handoff_shadows[form] = sh
		var hmat: StandardMaterial3D = handoff_mats[form]
		if not is_equal_approx(hmat.distance_fade_min_distance, fade_near) or not is_equal_approx(hmat.distance_fade_max_distance, fade_far):
			hmat.distance_fade_min_distance = fade_near
			hmat.distance_fade_max_distance = fade_far
		var data: MultiMesh = handoff_batches[form].multimesh
		var sdata: MultiMesh = handoff_shadows[form].multimesh
		data.custom_aabb = bounds
		sdata.custom_aabb = bounds
		var count: int = groups[form].size()
		if data.instance_count < count:
			data.instance_count = count
		if sdata.instance_count < count:
			sdata.instance_count = count
		data.visible_instance_count = count
		sdata.visible_instance_count = count
		for i in count:
			var p: Dictionary = groups[form][i]
			var xf := pose(p, form)
			data.set_instance_transform(i, xf)
			data.set_instance_color(i, instance_tint(p, form, overlay_mode))
			sdata.set_instance_transform(i, xf)
