extends Node3D
## The bounding dimensions are surveyed. The crown surface and stem diameter are illustrative.
const kind := "Surveyed"
var trunk := MeshInstance3D.new()
var crown := MeshInstance3D.new()

static func mesh_for(is_crown: bool, detailed := true) -> Mesh:
	var material := StandardMaterial3D.new()
	if is_crown:
		var leaves := SphereMesh.new()
		leaves.radial_segments = 32 if detailed else 20
		leaves.rings = 16 if detailed else 10
		leaves.radius = 0.5
		leaves.height = 1
		material.albedo_color = Color("#588649")
		material.roughness = 0.86
		material.metallic_specular = 0.14
		material.diffuse_mode = BaseMaterial3D.DIFFUSE_LAMBERT_WRAP
		material.backlight_enabled = true
		material.backlight = Color("#4c6e32")
		leaves.material = material
		return leaves
	var wood := CylinderMesh.new()
	wood.radial_segments = 12 if detailed else 8
	wood.top_radius = 0.8
	wood.bottom_radius = 1
	wood.height = 1
	material.albedo_color = Color("#745b43")
	material.roughness = 0.92
	material.metallic_specular = 0.15
	wood.material = material
	return wood

func configure(_plant: Dictionary, _profiles: Dictionary = {}) -> void:
	trunk.mesh = mesh_for(false)
	crown.mesh = mesh_for(true)
	add_child(trunk)
	add_child(crown)

## The local Godot frame uses +X east and -Z north.
static func envelope(plant: Dictionary) -> AABB:
	var survey: Dictionary = plant.crown_survey
	var bottom := minf(survey.clearance_m, plant.height_m)
	return AABB(Vector3(-survey.west_m, bottom, -survey.north_m),
		Vector3(survey.east_m + survey.west_m, plant.height_m - bottom, survey.north_m + survey.south_m))

static func pose_for(plant: Dictionary, is_crown: bool) -> Transform3D:
	var shape := envelope(plant)
	if is_crown:
		return Transform3D(Basis.from_scale(shape.size), shape.get_center())
	var height := maxf(0.001, shape.get_center().y)
	var radius := maxf(0.005, 0.012 * plant.height_m)
	return Transform3D(Basis.from_scale(Vector3(radius, height, radius)), Vector3.UP * (0.5 * height))

static func has_foliage(plant: Dictionary) -> bool:
	return plant.area_m2 > 0 and plant.height_m > plant.crown_survey.clearance_m

func update_pose(plant: Dictionary, _frame: Dictionary) -> void:
	position = plant.position
	crown.visible = has_foliage(plant)
	if crown.visible:
		crown.transform = pose_for(plant, true)
	trunk.transform = pose_for(plant, false)

func apply_physiology_tint(plant: Dictionary, overlay_mode: String) -> void:
	var mat := crown.mesh.surface_get_material(0) as StandardMaterial3D
	if mat != null:
		mat.albedo_color = preload("res://specimen.gd").physiology_color(Color("#659053"), plant, overlay_mode)
