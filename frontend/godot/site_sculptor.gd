extends RefCounted
## Interactive Site Terrain, Soil & Boundary Sculptor draft state and scenario JSON mutator.
## Produces real-time 3D preview fields and cleanly rebuilds schema-valid baseline scenario JSON from t = 0.

const Builder = preload("res://project_builder.gd")

static func terrain_height_on(heights: PackedFloat64Array, c: int, r: int, w: float, east_m: float, north_m: float) -> float:
	if heights.is_empty() or c <= 0 or r <= 0 or w <= 0.0 or heights.size() != (c + 1) * (r + 1):
		return 0.0
	var fx := clampf(east_m / w, 0.0, float(c))
	var fy := clampf(north_m / w, 0.0, float(r))
	var cx := clampi(floori(fx), 0, c - 1)
	var cy := clampi(floori(fy), 0, r - 1)
	var tx := clampf(fx - float(cx), 0.0, 1.0)
	var ty := clampf(fy - float(cy), 0.0, 1.0)
	var stride := c + 1
	var h00: float = heights[cy * stride + cx]
	var h10: float = heights[cy * stride + cx + 1]
	var h01: float = heights[(cy + 1) * stride + cx]
	var h11: float = heights[(cy + 1) * stride + cx + 1]
	# Match exact (0,0)-(1,1) triangle split of Rust Terrain::tile_height and Plot3D terrain mesh.
	if tx >= ty:
		return (1.0 - tx) * h00 + (tx - ty) * h10 + ty * h11
	return (1.0 - ty) * h00 + (ty - tx) * h01 + tx * h11

static func footprint_elevation_range(heights: PackedFloat64Array, c: int, r: int, w: float, footprint: Variant) -> Vector2:
	if heights.is_empty() or c <= 0 or r <= 0 or w <= 0.0 or heights.size() != (c + 1) * (r + 1):
		return Vector2.ZERO
	var poly := PackedVector2Array()
	var is_rect := false
	var rect := Rect2()
	if footprint is Rect2:
		is_rect = true
		rect = footprint
		poly = PackedVector2Array([
			Vector2(rect.position.x, rect.position.y),
			Vector2(rect.end.x, rect.position.y),
			Vector2(rect.end.x, rect.end.y),
			Vector2(rect.position.x, rect.end.y),
		])
	elif footprint is PackedVector2Array:
		poly = footprint
	elif footprint is Array:
		for pt in footprint:
			if pt is Vector2:
				poly.append(pt)
			elif pt is Array and pt.size() >= 2:
				poly.append(Vector2(float(pt[0]), float(pt[1])))
	if poly.is_empty():
		return Vector2.ZERO
	var min_e: float = poly[0].x
	var max_e: float = poly[0].x
	var min_n: float = poly[0].y
	var max_n: float = poly[0].y
	for p in poly:
		min_e = minf(min_e, p.x)
		max_e = maxf(max_e, p.x)
		min_n = minf(min_n, p.y)
		max_n = maxf(max_n, p.y)
	var lo := INF
	var hi := -INF
	var step_m := maxf(w * 0.25, 0.25)
	var n_pts := poly.size()
	for i in n_pts:
		var a: Vector2 = poly[i]
		var b: Vector2 = poly[(i + 1) % n_pts]
		var segs := maxi(1, ceili(a.distance_to(b) / step_m))
		for s in segs:
			var pt := a.lerp(b, float(s) / float(segs))
			var z := terrain_height_on(heights, c, r, w, pt.x, pt.y)
			lo = minf(lo, z)
			hi = maxf(hi, z)
	# Include every terrain vertex strictly inside the building footprint so interior hills/valleys are exact.
	var gx0 := clampi(floori(min_e / w), 0, c)
	var gx1 := clampi(ceili(max_e / w), 0, c)
	var gy0 := clampi(floori(min_n / w), 0, r)
	var gy1 := clampi(ceili(max_n / w), 0, r)
	var stride := c + 1
	for gy in range(gy0, gy1 + 1):
		var vn := float(gy) * w
		for gx in range(gx0, gx1 + 1):
			var ve := float(gx) * w
			var inside := false
			if is_rect:
				inside = ve >= rect.position.x - 1e-5 and ve <= rect.end.x + 1e-5 and vn >= rect.position.y - 1e-5 and vn <= rect.end.y + 1e-5
			else:
				inside = Geometry2D.is_point_in_polygon(Vector2(ve, vn), poly)
			if inside:
				var z: float = float(heights[gy * stride + gx])
				lo = minf(lo, z)
				hi = maxf(hi, z)
	if lo > hi:
		return Vector2.ZERO
	return Vector2(lo, hi)

static func compute_seated_vertical(orig_base: float, orig_top: float, orig_range: Vector2, new_range: Vector2) -> Vector2:
	if absf(new_range.x - orig_range.x) < 0.002 and absf(new_range.y - orig_range.y) < 0.002:
		return Vector2(orig_base, orig_top)
	# Elevated structures (bridges / overhangs) preserve their vertical clearance above grade.
	if orig_base > orig_range.y + 0.05:
		var dz := new_range.y - orig_range.y
		return Vector2(snappedf(orig_base + dz, 0.005), snappedf(orig_top + dz, 0.005))
	# Ground-seated solid buildings preserve a strictly level roof above the uphill grade
	# and extend a solid foundation plinth down to (and slightly into) the downhill grade.
	var h_above := orig_top - orig_range.y
	if h_above < 0.5:
		h_above = maxf(orig_top - orig_base, 0.5)
	var new_top := snappedf(new_range.y + h_above, 0.005)
	var embed := 0.15 if (new_range.y - new_range.x) > 0.005 else 0.0
	var new_base := snappedf(minf(new_range.x - embed, new_top - 0.5), 0.005)
	return Vector2(new_base, new_top)

var cols := 0
var rows := 0
var cell_m := 1.0
var is_layered := false
var surface_thickness_m := 0.30
var has_cohort_landscape := false

var mode := "elevation" # "elevation" | "forest" | "manage" | "soil" | "boundary"
var elev_tool := "raise" # "raise" | "lower" | "flatten" | "smooth"
var forest_tool := "blend" # "blend" | "replace" | "clear"
var soil_tool := "capacity" # "capacity" | "wetness" | "organic"
var boundary_tool := "include" # "include" | "exclude"

const MAX_COHORTS_PER_CELL := 16

var brush_radius_m := 8.0
var elev_strength_m := 0.45
var target_elev_m := 1.0
var target_capacity_mm := 90.0
var target_wetness_pct := 75.0
var target_organic_c_m2 := 120.0
var target_soil_class := 0
var forest_species_enabled: Array[bool] = []
var forest_stems_per_ha := 180.0
var forest_age_years := 45
var lapse_rate_c_per_km := 6.5
var landscape_soil_classes: Array = []
var landscape_species: Array = []
var enable_runoff := false
var dirty := false
var cohorts_loaded := false
var cohorts_dirty := false
var organic_dirty := false

var orig_heights := PackedFloat64Array()
var draft_heights := PackedFloat64Array()
var orig_capacity_m := PackedFloat64Array()
var draft_capacity_m := PackedFloat64Array()
var orig_water_m := PackedFloat64Array()
var draft_water_m := PackedFloat64Array()
var orig_organic_c_m2 := PackedFloat64Array()
var draft_organic_c_m2 := PackedFloat64Array()
var orig_soil_class := PackedInt32Array()
var draft_soil_class := PackedInt32Array()
var orig_cell_cohorts: Dictionary = {}
var draft_cell_cohorts: Dictionary = {}
var orig_mask := PackedByteArray()
var draft_mask := PackedByteArray()
var had_forest_domain := false

func configure(layout: Dictionary) -> void:
	has_cohort_landscape = bool(layout.get("has_cohort_landscape", false))
	cols = int(layout.get("landscape_columns", layout.get("columns", 0))) if has_cohort_landscape else int(layout.get("columns", 0))
	rows = int(layout.get("landscape_rows", layout.get("rows", 0))) if has_cohort_landscape else int(layout.get("rows", 0))
	cell_m = float(layout.get("landscape_cell_m", layout.get("cell_m", 1.0))) if has_cohort_landscape else float(layout.get("cell_m", 1.0))
	var bottoms: PackedFloat64Array = layout.get("layer_bottoms_m", PackedFloat64Array())
	is_layered = bottoms.size() > 1
	surface_thickness_m = float(bottoms[0]) if not bottoms.is_empty() else 0.50
	brush_radius_m = clampf(cell_m * 2.5, maxf(1.5, cell_m * 0.75), maxf(12.0, float(maxi(cols, rows)) * cell_m * 0.25))
	elev_strength_m = snappedf(clampf(cell_m * 0.14, 1.0, 40.0), 1.0) if has_cohort_landscape else 0.45
	target_elev_m = 60.0 if has_cohort_landscape else 1.0
	enable_runoff = bool(layout.get("has_topographic_runoff", false))
	lapse_rate_c_per_km = float(layout.get("landscape_lapse_rate_c_per_km", 6.5))
	landscape_soil_classes = layout.get("landscape_soil_classes", [])
	landscape_species = layout.get("landscape_species", [])
	forest_species_enabled.clear()
	for i in landscape_species.size():
		# Default to a heterogeneous 2-species stand mix ready to paint immediately.
		forest_species_enabled.append(i < 2)
	forest_tool = "blend"
	forest_stems_per_ha = 180.0
	forest_age_years = 45
	target_soil_class = 0
	if has_cohort_landscape and mode == "boundary":
		mode = "elevation"
	elif not has_cohort_landscape and mode in ["forest", "manage"]:
		mode = "elevation"
	dirty = false
	cohorts_loaded = false
	cohorts_dirty = false
	organic_dirty = false
	orig_cell_cohorts.clear()
	draft_cell_cohorts.clear()

	var n_verts := (cols + 1) * (rows + 1)
	var terrain: Dictionary = layout.get("terrain", {})
	if not terrain.is_empty() and terrain.has("up_m") and terrain.up_m.size() == n_verts:
		orig_heights = terrain.up_m.duplicate()
	else:
		orig_heights = PackedFloat64Array()
		orig_heights.resize(n_verts)
		for i in n_verts:
			orig_heights[i] = 0.0
	draft_heights = orig_heights.duplicate()

	var n_cells := cols * rows
	orig_soil_class = PackedInt32Array()
	draft_soil_class = PackedInt32Array()
	if has_cohort_landscape:
		orig_capacity_m = PackedFloat64Array()
		orig_water_m = PackedFloat64Array()
		draft_capacity_m = PackedFloat64Array()
		draft_water_m = PackedFloat64Array()
		had_forest_domain = false
		orig_mask = PackedByteArray()
		draft_mask = PackedByteArray()
		return

	var sc: PackedFloat64Array = layout.get("surface_capacity_m", PackedFloat64Array())
	var sw: PackedFloat64Array = layout.get("initial_surface_water_m", PackedFloat64Array())
	orig_capacity_m = sc.duplicate() if sc.size() == n_cells else _filled_f64(n_cells, 0.04)
	orig_water_m = sw.duplicate() if sw.size() == n_cells else _filled_f64(n_cells, 0.03)
	draft_capacity_m = orig_capacity_m.duplicate()
	draft_water_m = orig_water_m.duplicate()
	orig_organic_c_m2 = _filled_f64(n_cells, 0.0)
	draft_organic_c_m2 = orig_organic_c_m2.duplicate()

	var am: PackedByteArray = layout.get("active_cell_mask", PackedByteArray())
	had_forest_domain = am.size() == n_cells
	if had_forest_domain:
		orig_mask = am.duplicate()
	else:
		orig_mask = PackedByteArray()
		orig_mask.resize(n_cells)
		for i in n_cells:
			orig_mask[i] = 1
	draft_mask = orig_mask.duplicate()

	if not orig_capacity_m.is_empty():
		target_capacity_mm = clampf(round(float(orig_capacity_m[0]) * 1000.0), 10.0, max_surface_capacity_mm())

func configure_landscape_soil_classes(scls: PackedInt32Array) -> void:
	if not has_cohort_landscape or scls.size() != cols * rows:
		return
	if orig_soil_class.is_empty():
		orig_soil_class = scls.duplicate()
		draft_soil_class = scls.duplicate()

func configure_organic_c_m2(org_c: PackedFloat64Array) -> void:
	if has_cohort_landscape or org_c.size() != cols * rows or organic_dirty:
		return
	orig_organic_c_m2 = org_c.duplicate()
	draft_organic_c_m2 = org_c.duplicate()

static func _clone_cohort_map(src: Dictionary) -> Dictionary:
	var out: Dictionary = {}
	for k in src:
		var lst: Array = src[k]
		var copy_l: Array = []
		for item in lst:
			copy_l.append((item as Dictionary).duplicate())
		out[int(k)] = copy_l
	return out

func load_landscape_cohorts_from_source(source_bytes: PackedByteArray, bridge: Object = null) -> bool:
	if not has_cohort_landscape:
		return false
	if cohorts_loaded:
		return true
	orig_cell_cohorts.clear()
	var n_cells := cols * rows
	var parsed_ok := false
	if not source_bytes.is_empty():
		var parsed: Variant = JSON.parse_string(source_bytes.get_string_from_utf8())
		if typeof(parsed) == TYPE_DICTIONARY and parsed.has("cohort_landscape") and typeof(parsed.cohort_landscape) == TYPE_DICTIONARY:
			var ls: Dictionary = parsed.cohort_landscape
			if ls.has("layout") and typeof(ls.layout) == TYPE_DICTIONARY and str(ls.layout.get("kind", "")) == "explicit":
				var raw_cohorts: Array = ls.layout.get("cohorts", [])
				for raw in raw_cohorts:
					if typeof(raw) != TYPE_DICTIONARY:
						continue
					var d: Dictionary = raw
					var c_idx := int(d.get("cell", -1))
					if c_idx < 0 or c_idx >= n_cells:
						continue
					if not orig_cell_cohorts.has(c_idx):
						orig_cell_cohorts[c_idx] = []
					(orig_cell_cohorts[c_idx] as Array).append({
						"species": int(d.get("species", 0)),
						"age_years": int(d.get("age_years", 10)),
						"stems": maxi(1, int(d.get("stems", 1))),
						"leaf_mol_c": maxf(0.0, float(d.get("leaf_mol_c", 0.0))),
						"wood_mol_c": maxf(0.0, float(d.get("wood_mol_c", 0.0))),
						"root_mol_c": maxf(0.0, float(d.get("root_mol_c", 0.0))),
						"reserve_mol_c": maxf(0.0, float(d.get("reserve_mol_c", 0.0))),
					})
				parsed_ok = true
	if not parsed_ok and bridge != null and bridge.has_method("landscape_cell_details"):
		for c_idx in n_cells:
			var det: Dictionary = bridge.landscape_cell_details(c_idx)
			var raw_c: Array = det.get("cohorts", [])
			if raw_c.is_empty():
				continue
			var lst: Array = []
			for raw in raw_c:
				var d: Dictionary = raw
				lst.append({
					"species": int(d.get("species", 0)),
					"age_years": int(d.get("age_years", 10)),
					"stems": maxi(1, int(d.get("stems", 1))),
					"leaf_mol_c": maxf(0.0, float(d.get("leaf_mol_c", 0.0))),
					"wood_mol_c": maxf(0.0, float(d.get("wood_mol_c", 0.0))),
					"root_mol_c": maxf(0.0, float(d.get("root_mol_c", 0.0))),
					"reserve_mol_c": maxf(0.0, float(d.get("reserve_mol_c", 0.0))),
				})
			orig_cell_cohorts[c_idx] = lst
		parsed_ok = true
	if parsed_ok:
		draft_cell_cohorts = _clone_cohort_map(orig_cell_cohorts)
		cohorts_loaded = true
	return cohorts_loaded

func _make_cohort_dict(sp_idx: int, age_yr: int, stems_ha: float) -> Dictionary:
	var area_ha := maxf(cell_m * cell_m / 10000.0, 0.01)
	var sp_clamped := clampi(sp_idx, 0, maxi(landscape_species.size() - 1, 0))
	var max_age := 180
	if sp_clamped < landscape_species.size() and typeof(landscape_species[sp_clamped]) == TYPE_DICTIONARY:
		max_age = maxi(10, int((landscape_species[sp_clamped] as Dictionary).get("max_age_years", 180)))
	var clamped_age := clampi(age_yr, 1, maxi(max_age - 1, 1))
	var stems := maxi(1, int(round(maxf(stems_ha, 1.0) * area_ha)))
	var age_frac := clampf(float(clamped_age) / 90.0, 0.04, 1.8)
	var wood_per_stem := clampf(220.0 + 7400.0 * pow(age_frac, 1.35), 180.0, 22000.0)
	var wood := snappedf(float(stems) * wood_per_stem, 1.0)
	var leaf_frac := lerpf(0.065, 0.032, clampf(float(clamped_age) / 100.0, 0.0, 1.0))
	return {
		"species": sp_clamped,
		"age_years": clamped_age,
		"stems": stems,
		"leaf_mol_c": snappedf(wood * leaf_frac, 1.0),
		"wood_mol_c": wood,
		"root_mol_c": snappedf(wood * 0.21, 1.0),
		"reserve_mol_c": snappedf(wood * 0.075, 1.0),
	}

func _merge_or_append_cohort(list: Array, cohort: Dictionary, max_same_stems := 0) -> bool:
	var sp := int(cohort.species)
	var age := int(cohort.age_years)
	for i in list.size():
		var ex: Dictionary = list[i]
		if int(ex.species) == sp and absi(int(ex.age_years) - age) <= 12:
			if max_same_stems > 0 and int(ex.stems) >= max_same_stems:
				return false
			var add_stems := int(cohort.stems)
			var scale := 1.0
			if max_same_stems > 0 and int(ex.stems) + add_stems > max_same_stems:
				var allowed := maxi(0, max_same_stems - int(ex.stems))
				if allowed <= 0:
					return false
				scale = float(allowed) / float(maxi(add_stems, 1))
				add_stems = allowed
			ex["age_years"] = maxi(int(ex.age_years), age)
			ex["stems"] = int(ex.stems) + add_stems
			ex["leaf_mol_c"] = snappedf(float(ex.leaf_mol_c) + float(cohort.leaf_mol_c) * scale, 1.0)
			ex["wood_mol_c"] = snappedf(float(ex.wood_mol_c) + float(cohort.wood_mol_c) * scale, 1.0)
			ex["root_mol_c"] = snappedf(float(ex.root_mol_c) + float(cohort.root_mol_c) * scale, 1.0)
			ex["reserve_mol_c"] = snappedf(float(ex.reserve_mol_c) + float(cohort.reserve_mol_c) * scale, 1.0)
			return true
	if list.size() < MAX_COHORTS_PER_CELL:
		list.append(cohort)
		return true
	# Merge into closest-age cohort of same species if full.
	var best_i := -1
	var best_diff := 999999
	for i in list.size():
		var ex: Dictionary = list[i]
		if int(ex.species) == sp:
			var diff := absi(int(ex.age_years) - age)
			if diff < best_diff:
				best_diff = diff
				best_i = i
	if best_i >= 0:
		var ex: Dictionary = list[best_i]
		ex["age_years"] = maxi(int(ex.age_years), age)
		ex["stems"] = int(ex.stems) + int(cohort.stems)
		ex["leaf_mol_c"] = snappedf(float(ex.leaf_mol_c) + float(cohort.leaf_mol_c), 1.0)
		ex["wood_mol_c"] = snappedf(float(ex.wood_mol_c) + float(cohort.wood_mol_c), 1.0)
		ex["root_mol_c"] = snappedf(float(ex.root_mol_c) + float(cohort.root_mol_c), 1.0)
		ex["reserve_mol_c"] = snappedf(float(ex.reserve_mol_c) + float(cohort.reserve_mol_c), 1.0)
		return true
	return false

func get_enabled_forest_species() -> Array[int]:
	var out: Array[int] = []
	for i in mini(forest_species_enabled.size(), landscape_species.size()):
		if forest_species_enabled[i]:
			out.append(i)
	return out

func get_cell_cohorts(cell_idx: int) -> Array:
	if not cohorts_loaded or not draft_cell_cohorts.has(cell_idx):
		return []
	return draft_cell_cohorts[cell_idx]

func add_cohort_to_cell(cell_idx: int, sp_idx: int, age_yr: int, stems_ha: float) -> bool:
	if not has_cohort_landscape or not cohorts_loaded or cell_idx < 0 or cell_idx >= cols * rows:
		return false
	if not draft_cell_cohorts.has(cell_idx):
		draft_cell_cohorts[cell_idx] = []
	var lst: Array = draft_cell_cohorts[cell_idx]
	var c := _make_cohort_dict(sp_idx, age_yr, stems_ha)
	if not _merge_or_append_cohort(lst, c, 0):
		return false
	cohorts_dirty = true
	dirty = true
	return true

func remove_cohort_from_cell(cell_idx: int, cohort_pos: int) -> bool:
	if not has_cohort_landscape or not cohorts_loaded or not draft_cell_cohorts.has(cell_idx):
		return false
	var lst: Array = draft_cell_cohorts[cell_idx]
	if cohort_pos < 0 or cohort_pos >= lst.size():
		return false
	lst.remove_at(cohort_pos)
	if lst.is_empty():
		draft_cell_cohorts.erase(cell_idx)
	cohorts_dirty = true
	dirty = true
	return true

func clear_cell_cohorts(cell_idx: int) -> bool:
	if not has_cohort_landscape or not cohorts_loaded or not draft_cell_cohorts.has(cell_idx):
		return false
	var lst: Array = draft_cell_cohorts[cell_idx]
	if lst.is_empty():
		return false
	draft_cell_cohorts.erase(cell_idx)
	cohorts_dirty = true
	dirty = true
	return true

func build_live_landscape_arrays() -> Dictionary:
	var n := cols * rows
	var biomass := PackedFloat64Array()
	var stems := PackedInt64Array()
	var dom := PackedInt32Array()
	var sec := PackedInt32Array()
	var dom_share := PackedFloat32Array()
	var max_age := PackedInt32Array()
	biomass.resize(n)
	stems.resize(n)
	dom.resize(n)
	sec.resize(n)
	dom_share.resize(n)
	max_age.resize(n)
	for i in n:
		var lst: Array = draft_cell_cohorts.get(i, [])
		var cell_c := 0.0
		var cell_st := 0
		var oldest := 0
		var sp_totals: Dictionary = {}
		for item in lst:
			var c: Dictionary = item
			var cc := float(c.leaf_mol_c) + float(c.wood_mol_c) + float(c.root_mol_c) + float(c.reserve_mol_c)
			cell_c += cc
			cell_st += int(c.stems)
			oldest = maxi(oldest, int(c.age_years))
			var sp_id := int(c.species)
			sp_totals[sp_id] = float(sp_totals.get(sp_id, 0.0)) + cc
		var best_sp := -1
		var best_c := 0.0
		var second_sp := -1
		var second_c := 0.0
		for sp_k in sp_totals:
			var sc := float(sp_totals[sp_k])
			if sc > best_c:
				second_sp = best_sp
				second_c = best_c
				best_sp = int(sp_k)
				best_c = sc
			elif sc > second_c:
				second_sp = int(sp_k)
				second_c = sc
		biomass[i] = cell_c
		stems[i] = cell_st
		dom[i] = best_sp
		sec[i] = second_sp
		dom_share[i] = (best_c / cell_c) if cell_c > 0.0 else 1.0
		max_age[i] = oldest
	return {
		"landscape_biomass_mol_c": biomass,
		"landscape_stems": stems,
		"landscape_dominant_species": dom,
		"landscape_secondary_species": sec,
		"landscape_dominant_share": dom_share,
		"landscape_max_age_yr": max_age,
	}

func _filled_f64(n: int, v: float) -> PackedFloat64Array:
	var a := PackedFloat64Array()
	a.resize(n)
	for i in n:
		a[i] = v
	return a

func max_surface_capacity_mm() -> float:
	return clampf(surface_thickness_m * 850.0, 40.0, 450.0) if is_layered else 450.0

func reset_draft() -> void:
	draft_heights = orig_heights.duplicate()
	draft_capacity_m = orig_capacity_m.duplicate()
	draft_water_m = orig_water_m.duplicate()
	draft_organic_c_m2 = orig_organic_c_m2.duplicate()
	draft_soil_class = orig_soil_class.duplicate()
	draft_cell_cohorts = _clone_cohort_map(orig_cell_cohorts)
	draft_mask = orig_mask.duplicate()
	cohorts_dirty = false
	organic_dirty = false
	dirty = false

func terrain_relief_m() -> float:
	if draft_heights.is_empty():
		return 0.0
	var lo := float(draft_heights[0])
	var hi := lo
	for z in draft_heights:
		lo = minf(lo, float(z))
		hi = maxf(hi, float(z))
	return hi - lo

func has_nonflat_terrain() -> bool:
	if draft_heights.is_empty():
		return false
	for z in draft_heights:
		if absf(float(z)) > 0.005:
			return true
	return false

func has_inactive_cells() -> bool:
	for b in draft_mask:
		if b == 0:
			return true
	return false

func apply_terrain_preset(preset_id: String, relief_m := 6.0) -> void:
	if cols <= 0 or rows <= 0:
		return
	var n_verts := (cols + 1) * (rows + 1)
	if preset_id == "flat":
		for i in n_verts:
			draft_heights[i] = 0.0
		enable_runoff = false
	else:
		var verts := Builder.build_terrain_vertices(preset_id, cols, rows, cell_m, relief_m, 90.0)
		if verts.size() == n_verts:
			for i in n_verts:
				draft_heights[i] = float(verts[i])
			enable_runoff = true
	dirty = true

func apply_brush(east_m: float, north_m: float, stroke_scale := 1.0) -> bool:
	if cols <= 0 or rows <= 0:
		return false
	var r := maxf(brush_radius_m, cell_m * 0.5)
	var changed := false
	match mode:
		"elevation":
			var vx := cols + 1
			var vy := rows + 1
			var z_min := -100.0 if has_cohort_landscape else -40.0
			var z_max := 2500.0 if has_cohort_landscape else 120.0
			var snap_step := 0.1 if has_cohort_landscape else 0.005
			var prev := draft_heights.duplicate() if elev_tool == "smooth" else PackedFloat64Array()
			for gy in vy:
				var vn := float(gy) * cell_m
				if absf(vn - north_m) > r:
					continue
				for gx in vx:
					var ve := float(gx) * cell_m
					var d := Vector2(ve - east_m, vn - north_m).length()
					if d > r:
						continue
					var w := 0.5 * (1.0 + cos(PI * d / r))
					var idx := gy * vx + gx
					var cur := float(draft_heights[idx])
					var next_z := cur
					match elev_tool:
						"raise":
							next_z = clampf(cur + elev_strength_m * stroke_scale * w, z_min, z_max)
						"lower":
							next_z = clampf(cur - elev_strength_m * stroke_scale * w, z_min, z_max)
						"flatten":
							next_z = lerpf(cur, target_elev_m, clampf(0.45 * stroke_scale * w, 0.0, 1.0))
						"smooth":
							var sum_n := float(prev[idx])
							var cnt := 1.0
							if gx > 0:
								sum_n += float(prev[idx - 1])
								cnt += 1.0
							if gx < cols:
								sum_n += float(prev[idx + 1])
								cnt += 1.0
							if gy > 0:
								sum_n += float(prev[idx - vx])
								cnt += 1.0
							if gy < rows:
								sum_n += float(prev[idx + vx])
								cnt += 1.0
							next_z = lerpf(cur, sum_n / cnt, clampf(0.55 * stroke_scale * w, 0.0, 1.0))
					if absf(next_z - cur) > 1e-5:
						draft_heights[idx] = snappedf(next_z, snap_step)
						changed = true
			if changed and terrain_relief_m() > 0.05:
				enable_runoff = true
		"forest":
			if not has_cohort_landscape or not cohorts_loaded:
				return false
			var sp_list := get_enabled_forest_species()
			if forest_tool != "clear" and sp_list.is_empty():
				return false
			var area_ha := maxf(cell_m * cell_m / 10000.0, 0.01)
			var hit_cx := clampi(floori(east_m / cell_m), 0, cols - 1)
			var hit_cy := clampi(floori(north_m / cell_m), 0, rows - 1)
			for cy in rows:
				var cn := (float(cy) + 0.5) * cell_m
				if absf(cn - north_m) > r + cell_m * 0.5 and cy != hit_cy:
					continue
				for cx in cols:
					var ce := (float(cx) + 0.5) * cell_m
					var d := Vector2(ce - east_m, cn - north_m).length()
					if d > r and not (cx == hit_cx and cy == hit_cy):
						continue
					var idx := cy * cols + cx
					if forest_tool == "clear":
						if draft_cell_cohorts.has(idx) and not (draft_cell_cohorts[idx] as Array).is_empty():
							draft_cell_cohorts.erase(idx)
							changed = true
					elif forest_tool == "replace":
						var per_sp_ha := maxf(5.0, forest_stems_per_ha / float(sp_list.size()))
						var fresh: Array = []
						for sp_i in sp_list:
							fresh.append(_make_cohort_dict(sp_i, forest_age_years, per_sp_ha))
						draft_cell_cohorts[idx] = fresh
						changed = true
					else:
						# "blend": Add / Mix selected species into existing cohorts (true heterogeneous stands).
						if not draft_cell_cohorts.has(idx):
							draft_cell_cohorts[idx] = []
						var lst: Array = draft_cell_cohorts[idx]
						var per_sp_target := maxf(10.0, forest_stems_per_ha / float(sp_list.size()))
						var add_ha := maxf(8.0, per_sp_target * clampf(stroke_scale, 0.35, 1.0))
						var cap_stems := maxi(1, int(round(maxf(per_sp_target * 1.4, 240.0) * area_ha)))
						for sp_i in sp_list:
							var c := _make_cohort_dict(sp_i, forest_age_years, add_ha)
							if _merge_or_append_cohort(lst, c, cap_stems):
								changed = true
			if changed:
				cohorts_dirty = true
		"soil":
			if has_cohort_landscape:
				if draft_soil_class.size() != cols * rows or landscape_soil_classes.is_empty():
					return false
				var want_cls := clampi(target_soil_class, 0, landscape_soil_classes.size() - 1)
				for cy in rows:
					var cn := (float(cy) + 0.5) * cell_m
					if absf(cn - north_m) > r + cell_m * 0.5:
						continue
					for cx in cols:
						var ce := (float(cx) + 0.5) * cell_m
						var d := Vector2(ce - east_m, cn - north_m).length()
						if d > r:
							continue
						var idx := cy * cols + cx
						if int(draft_soil_class[idx]) != want_cls:
							draft_soil_class[idx] = want_cls
							changed = true
			else:
				var max_cap_m := max_surface_capacity_mm() / 1000.0
				for cy in rows:
					var cn := (float(cy) + 0.5) * cell_m
					if absf(cn - north_m) > r + cell_m * 0.5:
						continue
					for cx in cols:
						var ce := (float(cx) + 0.5) * cell_m
						var d := Vector2(ce - east_m, cn - north_m).length()
						if d > r:
							continue
						var w := 0.5 * (1.0 + cos(PI * d / r))
						var idx := cy * cols + cx
						if soil_tool == "capacity":
							var tgt_m := clampf(target_capacity_mm / 1000.0, 0.005, max_cap_m)
							var cur_c := float(draft_capacity_m[idx])
							var next_c := clampf(lerpf(cur_c, tgt_m, clampf(0.65 * stroke_scale * w + 0.25, 0.0, 1.0)), 0.005, max_cap_m)
							if absf(next_c - cur_c) > 1e-5:
								draft_capacity_m[idx] = snappedf(next_c, 0.0005)
								draft_water_m[idx] = minf(float(draft_water_m[idx]), float(draft_capacity_m[idx]))
								changed = true
						elif soil_tool == "organic":
							if draft_organic_c_m2.size() == cols * rows:
								var tgt_o := clampf(target_organic_c_m2, 0.0, 400.0)
								var cur_o := float(draft_organic_c_m2[idx])
								var next_o := clampf(lerpf(cur_o, tgt_o, clampf(0.65 * stroke_scale * w + 0.25, 0.0, 1.0)), 0.0, 400.0)
								if absf(next_o - cur_o) > 0.05:
									draft_organic_c_m2[idx] = snappedf(next_o, 0.5)
									organic_dirty = true
									changed = true
						else:
							var cap_m := float(draft_capacity_m[idx])
							var tgt_w := cap_m * clampf(target_wetness_pct / 100.0, 0.02, 0.98)
							var cur_w := float(draft_water_m[idx])
							var next_w := clampf(lerpf(cur_w, tgt_w, clampf(0.65 * stroke_scale * w + 0.25, 0.0, 1.0)), 0.0, cap_m)
							if absf(next_w - cur_w) > 1e-5:
								draft_water_m[idx] = snappedf(next_w, 0.0005)
								changed = true
		"boundary":
			if has_cohort_landscape:
				return false
			var active_before := 0
			for b in draft_mask:
				active_before += int(b)
			for cy in rows:
				var cn := (float(cy) + 0.5) * cell_m
				if absf(cn - north_m) > r + cell_m * 0.5:
					continue
				for cx in cols:
					var ce := (float(cx) + 0.5) * cell_m
					var d := Vector2(ce - east_m, cn - north_m).length()
					if d > r:
						continue
					var idx := cy * cols + cx
					var want := 1 if boundary_tool == "include" else 0
					if int(draft_mask[idx]) != want:
						if want == 0 and active_before <= 1:
							continue
						draft_mask[idx] = want
						active_before += 1 if want == 1 else -1
						changed = true
	if changed:
		dirty = true
	return changed

static func _normalize_json_numbers(v: Variant) -> Variant:
	# Godot's JSON.parse_string() stores all JSON numbers as float; converting exact whole
	# floats back to int ensures JSON.stringify() emits clean integer tokens that serde_json
	# accepts for both integer (u16/u32/i64) and float (f64) fields in Rust.
	match typeof(v):
		TYPE_FLOAT:
			var f: float = float(v)
			if is_finite(f) and f == floor(f) and absf(f) <= 9007199254740991.0:
				return int(f)
			return f
		TYPE_ARRAY:
			var arr: Array = v
			for i in arr.size():
				arr[i] = _normalize_json_numbers(arr[i])
			return arr
		TYPE_DICTIONARY:
			var d: Dictionary = v
			for k in d.keys():
				d[k] = _normalize_json_numbers(d[k])
			return d
		_:
			return v

func build_modified_scenario_bytes(source_bytes: PackedByteArray) -> Dictionary:
	if source_bytes.is_empty():
		return {"error": "Current session was opened from an archive; open or save a baseline JSON scenario to sculpt site terrain."}
	var parsed: Variant = JSON.parse_string(source_bytes.get_string_from_utf8())
	if typeof(parsed) != TYPE_DICTIONARY:
		return {"error": "Could not parse baseline scenario JSON."}
	var scene: Dictionary = parsed
	if has_cohort_landscape:
		if not scene.has("cohort_landscape") or typeof(scene.cohort_landscape) != TYPE_DICTIONARY:
			return {"error": "Scenario JSON missing cohort_landscape block."}
		var ls: Dictionary = scene.cohort_landscape
		if has_nonflat_terrain():
			var verts: Array = []
			verts.resize(draft_heights.size())
			for i in draft_heights.size():
				verts[i] = snappedf(float(draft_heights[i]), 0.1)
			ls["terrain"] = {
				"vertex_up_m": verts,
				"lapse_rate_c_per_km": lapse_rate_c_per_km,
				"surface_runoff_fraction": 0.72 if (enable_runoff and terrain_relief_m() > 0.05) else 0.0,
			}
		else:
			ls.erase("terrain")
		if cohorts_dirty or (ls.has("layout") and typeof(ls.layout) == TYPE_DICTIONARY and str(ls.layout.get("kind", "")) == "explicit" and draft_soil_class.size() == cols * rows):
			if not ls.has("layout") or typeof(ls.layout) != TYPE_DICTIONARY:
				ls["layout"] = {"kind": "explicit", "cell_soil_class": [], "cohorts": []}
			if str(ls.layout.get("kind", "")) != "explicit":
				ls["layout"] = {"kind": "explicit", "cell_soil_class": [], "cohorts": []}
			if draft_soil_class.size() == cols * rows:
				var cls_out: Array = []
				cls_out.resize(draft_soil_class.size())
				for i in draft_soil_class.size():
					cls_out[i] = int(draft_soil_class[i])
				ls.layout["cell_soil_class"] = cls_out
			if cohorts_dirty:
				var cohorts_out: Array = []
				var n_cells := cols * rows
				for c_idx in n_cells:
					if not draft_cell_cohorts.has(c_idx):
						continue
					var lst: Array = (draft_cell_cohorts[c_idx] as Array).duplicate()
					lst.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
						if int(a.species) != int(b.species):
							return int(a.species) < int(b.species)
						return int(a.age_years) < int(b.age_years)
					)
					var count_added := 0
					for item in lst:
						if count_added >= MAX_COHORTS_PER_CELL:
							break
						var c: Dictionary = item
						var st := int(c.get("stems", 0))
						if st <= 0:
							continue
						cohorts_out.append({
							"cell": c_idx,
							"species": int(c.species),
							"age_years": int(c.age_years),
							"stems": st,
							"leaf_mol_c": maxf(0.0, float(c.leaf_mol_c)),
							"wood_mol_c": maxf(0.0, float(c.wood_mol_c)),
							"root_mol_c": maxf(0.0, float(c.root_mol_c)),
							"reserve_mol_c": maxf(0.0, float(c.reserve_mol_c)),
						})
						count_added += 1
				ls.layout["cohorts"] = cohorts_out
		return {
			"bytes": JSON.stringify(_normalize_json_numbers(scene), "  ").to_utf8_buffer(),
			"excluded_plants": 0,
			"error": "",
		}
	if not scene.has("environment") or typeof(scene.environment) != TYPE_DICTIONARY:
		return {"error": "Scenario JSON missing environment block."}
	var env: Dictionary = scene.environment
	var n_cells := cols * rows
	var max_cap_m := max_surface_capacity_mm() / 1000.0

	# 1. Surface soil capacity & initial water (strictly 0 <= initial_water <= capacity <= surface_thickness)
	var cap_out: Array = []
	var wat_out: Array = []
	cap_out.resize(n_cells)
	wat_out.resize(n_cells)
	for i in n_cells:
		var c := clampf(float(draft_capacity_m[i]), 0.005, max_cap_m)
		var w := clampf(float(draft_water_m[i]), 0.0, c)
		cap_out[i] = snappedf(c, 0.0005)
		wat_out[i] = snappedf(w, 0.0005)
	env["capacity_m"] = cap_out
	env["initial_water_m"] = wat_out

	# 1b. Active topsoil organic carbon & N (when sculpted on layered/topsoil sites)
	if organic_dirty and draft_organic_c_m2.size() == n_cells:
		var cell_area := cell_m * cell_m
		var ts_cells: Array = []
		ts_cells.resize(n_cells)
		for i in n_cells:
			var c_m2 := clampf(float(draft_organic_c_m2[i]), 0.0, 400.0)
			var c_tot := snappedf(c_m2 * cell_area, 0.1)
			var n_tot := 0 if c_tot <= 0.0 else mini(int(round(c_m2 * 50.0 * cell_area)), 4000000000)
			ts_cells[i] = {"cell": i, "active_mol_c": c_tot, "organic_mg_n": n_tot}
		if scene.has("topsoil_turnover") and typeof(scene.topsoil_turnover) == TYPE_DICTIONARY:
			(scene.topsoil_turnover as Dictionary)["cells"] = ts_cells
		elif scene.has("soil_profile") and typeof(scene.soil_profile) == TYPE_DICTIONARY and not scene.has("leaf_decay") and not scene.has("physical_soil") and not scene.has("nitrogen_tiles"):
			var sp_d: Dictionary = scene.soil_profile
			scene["topsoil_turnover"] = {
				"model": "active-topsoil-turnover",
				"provenance": "Sculpted active topsoil organic C & N in EcoSim Studio.",
				"surface_depth_m": float(sp_d.get("surface_thickness_m", surface_thickness_m)),
				"per_day_at_reference": 0.0012,
				"reference_temperature_k": 293.15,
				"q10": 2.0,
				"detritus": {
					"nonwoody_per_day_at_reference": 0.006,
					"wood_per_day_at_reference": 0.0005,
					"retained_c_fraction": 0.45,
				},
				"cells": ts_cells,
			}
		if not scene.has("soil_quality"):
			scene["soil_quality"] = {
				"model": "soil-quality",
				"provenance": "EcoSim Studio dynamic soil quality & organic matter water retention.",
			}

	# 2. Terrain geometry & topographic runoff
	if has_nonflat_terrain():
		var verts: Array = []
		verts.resize(draft_heights.size())
		for i in draft_heights.size():
			verts[i] = snappedf(float(draft_heights[i]), 0.005)
		if not env.has("geometry") or typeof(env.geometry) != TYPE_DICTIONARY:
			env["geometry"] = {
				"model": "site-beam-visibility",
				"provenance": "Sculpted site topography in EcoSim Studio.",
				"buildings": [],
			}
		env.geometry["terrain"] = {
			"grid": {"columns": cols, "rows": rows, "width_m": cell_m},
			"vertex_up_m": verts,
		}
		if enable_runoff and terrain_relief_m() > 0.005:
			scene["topographic_runoff"] = {
				"model": "topographic-runoff",
				"provenance": "EcoSim Studio sculpted hillslope runoff & subsurface lateral drainage.",
				"surface_runoff_fraction": 0.78,
				"lateral_drainage_per_day": 0.08,
				"field_capacity_fraction": 0.48,
			}
		else:
			scene.erase("topographic_runoff")
	else:
		if env.has("geometry") and typeof(env.geometry) == TYPE_DICTIONARY:
			env.geometry.erase("terrain")
			if env.geometry.get("buildings", []).is_empty():
				env.erase("geometry")
		scene.erase("topographic_runoff")

	# Re-seat solid buildings on the updated terrain (level roof above uphill grade + grounded plinth).
	if env.has("geometry") and typeof(env.geometry) == TYPE_DICTIONARY and env.geometry.has("buildings") and env.geometry.buildings is Array:
		var b_list: Array = env.geometry.buildings
		for b in b_list:
			if typeof(b) != TYPE_DICTIONARY:
				continue
			if b.has("min_enu_m") and b.has("max_enu_m") and b.min_enu_m is Array and b.max_enu_m is Array and b.min_enu_m.size() == 3 and b.max_enu_m.size() == 3:
				var min_e: float = minf(float(b.min_enu_m[0]), float(b.max_enu_m[0]))
				var max_e: float = maxf(float(b.min_enu_m[0]), float(b.max_enu_m[0]))
				var min_n: float = minf(float(b.min_enu_m[1]), float(b.max_enu_m[1]))
				var max_n: float = maxf(float(b.min_enu_m[1]), float(b.max_enu_m[1]))
				var fp := Rect2(min_e, min_n, max_e - min_e, max_n - min_n)
				var orig_r := footprint_elevation_range(orig_heights, cols, rows, cell_m, fp)
				var new_r := footprint_elevation_range(draft_heights, cols, rows, cell_m, fp)
				var seated := compute_seated_vertical(float(b.min_enu_m[2]), float(b.max_enu_m[2]), orig_r, new_r)
				b.min_enu_m[2] = seated.x
				b.max_enu_m[2] = seated.y
			elif b.has("footprint_en_m") and b.footprint_en_m is Array:
				var orig_r := footprint_elevation_range(orig_heights, cols, rows, cell_m, b.footprint_en_m)
				var new_r := footprint_elevation_range(draft_heights, cols, rows, cell_m, b.footprint_en_m)
				var seated := compute_seated_vertical(float(b.get("base_up_m", 0.0)), float(b.get("top_up_m", 3.0)), orig_r, new_r)
				b["base_up_m"] = seated.x
				b["top_up_m"] = seated.y

	# 3. Active parcel boundary mask (`forest-ecoregions`)
	var excluded_plants := 0
	if has_inactive_cells() or had_forest_domain:
		var rows_ns: Array = []
		for r_ns in rows:
			var r := rows - 1 - r_ns
			var row_vals: Array = []
			for c in cols:
				row_vals.append(int(draft_mask[r * cols + c]))
			rows_ns.append(row_vals)
		scene["forest_domain"] = {
			"model": "forest-ecoregions",
			"grid": {"columns": cols, "rows": rows, "width_m": cell_m},
			"rows_north_to_south": rows_ns,
			"regions": [
				{"code": 0, "name": "Exterior Buffer", "active": false},
				{"code": 1, "name": "Active Site Parcel", "active": true},
			],
			"source": "Edited active site parcel boundary in EcoSim Studio",
		}
		# Ensure opening plants respect the edited active parcel mask.
		if scene.has("plants") and scene.plants is Array:
			var kept: Array = []
			for p in scene.plants:
				if typeof(p) == TYPE_DICTIONARY and p.has("east_m") and p.has("north_m"):
					var px := clampi(int(float(p.east_m) / cell_m), 0, cols - 1)
					var py := clampi(int(float(p.north_m) / cell_m), 0, rows - 1)
					if int(draft_mask[py * cols + px]) != 0:
						kept.append(p)
					else:
						excluded_plants += 1
				else:
					kept.append(p)
			scene["plants"] = kept
	else:
		scene.erase("forest_domain")

	return {
		"bytes": JSON.stringify(_normalize_json_numbers(scene), "  ").to_utf8_buffer(),
		"excluded_plants": excluded_plants,
		"error": "",
	}
