extends Node3D
## Spatial batches for distant silhouettes and conservative bounds for detail selection.
const StandLOD = preload("res://stand_lod.gd")
const TARGET_RECORDS_PER_TILE := 64

class Tile extends StandLOD:
	var plants: Array[Dictionary] = []
	var bounds: AABB

	func add_plant(p: Dictionary) -> void:
		# Enclose the same conservative crown sphere used for the detail decision,
		# including wind-driven motion and crowns crossing plot or tile edges.
		var radius: float = maxf(p.height_m, 0.0001)
		var center: Vector3 = p.position + Vector3.UP * (0.5 * p.height_m)
		var crown := AABB(center - Vector3.ONE * radius, Vector3.ONE * 2.0 * radius)
		if p.has("crown_survey"):
			var surveyed := SurveyedSpecimen.envelope(p)
			surveyed.position += Vector3(p.position)
			crown = crown.merge(surveyed)
		bounds = crown if plants.is_empty() else bounds.merge(crown)
		plants.append(p)

	func intersects_view(planes: Array[Plane]) -> bool:
		var center := bounds.get_center()
		var half_size := bounds.size * 0.5
		for plane in planes:
			if plane.distance_to(center) > plane.normal.abs().dot(half_size):
				return false
		return true

	func update_distant(
		detailed: Dictionary,
		overlay_mode: String = "natural",
		handoff_ids: Dictionary = {},
		fade_near: float = 0.0,
		fade_far: float = 0.0,
		profiles: Dictionary = {},
	) -> void:
		var groups := {}
		var handoff_groups := {}
		for p in plants:
			if not detailed.has(p.id):
				var form := batch_for(p, profiles)
				if not groups.has(form):
					groups[form] = []
				groups[form].append(p)
				if form == "SurveyedStem" and SurveyedSpecimen.has_foliage(p):
					if not groups.has("SurveyedCrown"):
						groups["SurveyedCrown"] = []
					groups["SurveyedCrown"].append(p)
			elif handoff_ids.has(p.id):
				var form := batch_for(p, profiles)
				if not handoff_groups.has(form):
					handoff_groups[form] = []
				handoff_groups[form].append(p)
				if form == "SurveyedStem" and SurveyedSpecimen.has_foliage(p):
					if not handoff_groups.has("SurveyedCrown"):
						handoff_groups["SurveyedCrown"] = []
					handoff_groups["SurveyedCrown"].append(p)
		update_batches(groups, bounds, overlay_mode)
		update_handoff(handoff_groups, bounds, overlay_mode, fade_near, fade_far)

var tiles: Dictionary[Vector2i, Tile] = {}
var tile_for_id: Dictionary[int, Tile] = {}
var meshes := {}

func index_plants(plants: Array, extent: Vector2, skip_grass := false) -> void:
	for tile: Tile in tiles.values():
		tile.plants.clear()
	tile_for_id.clear()
	var divisions := maxi(1, ceili(sqrt(float(plants.size()) / TARGET_RECORDS_PER_TILE)))
	for p: Dictionary in plants:
		if not StandLOD.has_shoot(p):
			continue
		if skip_grass and str(p.get("form", "")) == "Grass":
			continue
		var key := Vector2i(clampi(floori(divisions * p.position.x / extent.x), 0, divisions-1),
			clampi(floori(-divisions * p.position.z / extent.y), 0, divisions-1))
		var tile: Tile = tiles.get(key)
		if tile == null:
			tile = Tile.new()
			tile.meshes = meshes
			add_child(tile)
			tiles[key] = tile
		tile.add_plant(p)
		tile_for_id[p.id] = tile
	for key: Vector2i in tiles.keys():
		var tile := tiles[key]
		if tile.plants.is_empty():
			remove_child(tile)
			tile.queue_free()
			tiles.erase(key)
