extends RefCounted
## Project builder, realistic multi-scale showcase scenarios, polygon text parsing,
## and recent-project persistence for EcoSim Studio (binary/GIS/EPW file imports run in Rust).
## Generates strictly schema-valid `living-garden` (individual-plant Site) and
## `living-garden` + `cohort-landscape-clock` (large-scale Forest Landscape) scenarios.

const RECENT_PATH := "user://recent_projects.json"
const MAX_RECENT := 12
const SECONDS_PER_YEAR := 31536000

const EXAMPLE_SITES := [
	{
		"id": "residential_garden",
		"title": "Residential Botanical Garden",
		"scale": "Garden · 0.06 ha",
		"biome": "Garden · 24 × 24 m",
		"subtitle": "House & pergola · roof rain garden · native ornamentals",
		"description": "Intimate residential landscape with roof-rain routing to a bioswale bed, gentle sculpted front berm, layered loam, palms, fruit shrubs, and lawn.",
		"kind": "starter",
	},
	{
		"id": "urban_plaza",
		"title": "Urban Avenue & Public Plaza",
		"scale": "Urbanism · 0.36 ha",
		"biome": "Urban · 60 × 60 m",
		"subtitle": "3 city blocks · street tree pits vs paved corridors",
		"description": "Multi-wing urban canyon (14 m, 10 m, 7 m buildings) with compacted sidewalks, deep permeable street-tree pits, shade gradients, and open-ended cycling.",
		"kind": "starter",
	},
	{
		"id": "amazonia_agroforestry",
		"title": "Amazônia Agroforestry Field",
		"scale": "Agroforestry · 1.44 ha",
		"biome": "Pará, Brazil · 120 × 120 m",
		"subtitle": "Alley cropping · contoured swale · Castanheira & Cacau",
		"description": "Equatorial agroforestry stand with topographic runoff into an açaí-lined swale, emergent Bertholletia & Ceiba rows, Cedrela timber, and understory cacao.",
		"kind": "starter",
	},
	{
		"id": "mata_atlantica_watershed",
		"title": "Mata Atlântica Watershed Parcel",
		"scale": "Reforestation · 4.0 ha",
		"biome": "Paraná, Brazil · Polygon",
		"subtitle": "Polygon parcel · 12 m valley runoff · active topsoil",
		"description": "Irregular coordinate-polygon restoration parcel on a sloped watershed draining to a wet riparian corridor, with nucleated native Atlantic forest islands.",
		"kind": "starter",
	},
	{
		"id": "forest_reserve_landscape",
		"title": "Atlantic Forest Reserve",
		"scale": "Large Forest · 10,000 ha",
		"biome": "10 × 10 km · Cohorts",
		"subtitle": "2,500 stands · fire, windthrow & selective harvest",
		"description": "Landscape-scale multi-cohort forest reserve (50 × 50 cells @ 200 m, annual clock) with ridge-to-riparian soils, wildfire, storms, and sustainable forestry.",
		"kind": "starter",
	},
	{
		"id": "meadow",
		"title": "Restoration Meadow",
		"scale": "Plot · 0.19 ha",
		"biome": "Mata Atlântica · 48 × 40 m",
		"subtitle": "52 plants · footbridge & dry swale · classic reference",
		"description": "Reference subtropical meadow with pioneer trees, palms, footbridge, and biology-driven grass sward.",
		"kind": "preset",
	},
]

const BIOME_PRESETS := [
	{
		"id": "mata_atlantica",
		"label": "Mata Atlântica · Subtropical Humid (Brazil)",
		"lat": -25.75,
		"lon": -53.06,
		"elevation_m": 550.0,
		"initial_wetness": 0.78,
		"provenance": "Synthetic subtropical Mata Atlântica climate cycle (southern Brazil seasonal insolation & rainfall).",
		# Monthly [temp_c, rh, rain_m, direct_ppfd, diffuse_ppfd] (Jan..Dec)
		"months": [
			[24.5, 0.78, 0.195, 760.0, 155.0],
			[24.2, 0.79, 0.175, 740.0, 150.0],
			[23.0, 0.78, 0.145, 710.0, 140.0],
			[20.4, 0.77, 0.120, 650.0, 130.0],
			[17.2, 0.79, 0.130, 580.0, 120.0],
			[15.6, 0.80, 0.125, 540.0, 115.0],
			[15.4, 0.77, 0.105, 560.0, 115.0],
			[17.1, 0.73, 0.095, 620.0, 120.0],
			[18.8, 0.74, 0.140, 660.0, 135.0],
			[21.0, 0.76, 0.185, 710.0, 145.0],
			[22.6, 0.75, 0.155, 750.0, 150.0],
			[23.8, 0.77, 0.175, 770.0, 155.0],
		],
	},
	{
		"id": "amazonia",
		"label": "Floresta Amazônica · Equatorial Rainforest (Brazil)",
		"lat": -3.02,
		"lon": -54.97,
		"elevation_m": 120.0,
		"initial_wetness": 0.85,
		"provenance": "Synthetic equatorial Amazonian climate cycle (Santarém wet/dry seasonal rainfall & radiation).",
		"months": [
			[26.2, 0.87, 0.240, 620.0, 185.0],
			[25.9, 0.88, 0.285, 600.0, 190.0],
			[25.8, 0.89, 0.320, 590.0, 195.0],
			[26.0, 0.88, 0.300, 610.0, 185.0],
			[26.1, 0.86, 0.255, 640.0, 175.0],
			[26.3, 0.84, 0.155, 700.0, 155.0],
			[26.6, 0.81, 0.105, 760.0, 145.0],
			[27.4, 0.77, 0.060, 820.0, 135.0],
			[28.0, 0.75, 0.055, 840.0, 135.0],
			[28.1, 0.76, 0.070, 820.0, 140.0],
			[27.6, 0.80, 0.115, 740.0, 155.0],
			[26.8, 0.84, 0.180, 660.0, 175.0],
		],
	},
	{
		"id": "cerrado",
		"label": "Cerrado · Tropical Savanna (Brazil)",
		"lat": -15.79,
		"lon": -47.88,
		"elevation_m": 1050.0,
		"initial_wetness": 0.68,
		"provenance": "Synthetic Brazilian Cerrado seasonal wet/dry savanna climate cycle (Brasília plateau).",
		"months": [
			[22.4, 0.76, 0.245, 740.0, 150.0],
			[22.6, 0.75, 0.215, 750.0, 145.0],
			[22.5, 0.74, 0.190, 740.0, 140.0],
			[22.1, 0.68, 0.120, 760.0, 125.0],
			[20.6, 0.60, 0.032, 770.0, 110.0],
			[19.2, 0.54, 0.008, 780.0, 100.0],
			[19.3, 0.48, 0.006, 800.0, 95.0],
			[21.4, 0.42, 0.014, 840.0, 105.0],
			[23.5, 0.48, 0.048, 820.0, 120.0],
			[23.6, 0.63, 0.165, 780.0, 140.0],
			[22.6, 0.74, 0.230, 750.0, 150.0],
			[22.3, 0.77, 0.255, 730.0, 155.0],
		],
	},
	{
		"id": "temperate_urban",
		"label": "Temperate Urban · Maritime Climate",
		"lat": 48.85,
		"lon": 2.35,
		"elevation_m": 60.0,
		"initial_wetness": 0.72,
		"provenance": "Synthetic temperate urban maritime seasonal climate cycle.",
		"months": [
			[4.5, 0.82, 0.055, 340.0, 80.0],
			[5.4, 0.78, 0.048, 430.0, 95.0],
			[8.6, 0.74, 0.052, 560.0, 115.0],
			[11.6, 0.70, 0.054, 670.0, 130.0],
			[15.4, 0.71, 0.065, 740.0, 145.0],
			[18.6, 0.70, 0.058, 790.0, 150.0],
			[20.8, 0.67, 0.060, 800.0, 145.0],
			[20.5, 0.69, 0.056, 750.0, 140.0],
			[17.0, 0.74, 0.054, 640.0, 125.0],
			[12.8, 0.80, 0.064, 490.0, 105.0],
			[8.0, 0.84, 0.058, 370.0, 85.0],
			[5.2, 0.84, 0.062, 310.0, 75.0],
		],
	},
	{
		"id": "mediterranean",
		"label": "Mediterranean · Dry-Summer Woodland",
		"lat": 43.74,
		"lon": 3.60,
		"elevation_m": 270.0,
		"initial_wetness": 0.65,
		"provenance": "Synthetic Mediterranean dry-summer climate cycle (wet autumn-spring, dry summer drought).",
		"months": [
			[6.2, 0.74, 0.075, 480.0, 90.0],
			[7.2, 0.70, 0.065, 580.0, 105.0],
			[10.2, 0.66, 0.070, 690.0, 120.0],
			[12.8, 0.65, 0.080, 780.0, 130.0],
			[16.8, 0.64, 0.065, 860.0, 135.0],
			[21.0, 0.56, 0.032, 920.0, 130.0],
			[24.0, 0.50, 0.015, 950.0, 120.0],
			[23.6, 0.53, 0.028, 890.0, 125.0],
			[19.5, 0.64, 0.095, 760.0, 125.0],
			[15.0, 0.74, 0.130, 620.0, 110.0],
			[10.0, 0.76, 0.105, 500.0, 95.0],
			[7.0, 0.76, 0.085, 440.0, 85.0],
		],
	},
	{
		"id": "desert_arid",
		"label": "Arid Desert · Degraded Sand (Dryland)",
		"lat": -9.40,
		"lon": -40.50,
		"elevation_m": 380.0,
		"initial_wetness": 0.28,
		"provenance": "Synthetic semi-arid / desert dryland climate cycle (~120 mm/yr rainfall, high VPD & insolation).",
		"months": [
			[31.5, 0.34, 0.022, 920.0, 115.0],
			[31.8, 0.36, 0.028, 910.0, 120.0],
			[31.0, 0.38, 0.026, 890.0, 120.0],
			[29.8, 0.35, 0.012, 860.0, 110.0],
			[28.2, 0.31, 0.005, 840.0, 100.0],
			[26.8, 0.29, 0.003, 830.0, 95.0],
			[26.5, 0.27, 0.002, 850.0, 95.0],
			[27.8, 0.25, 0.002, 890.0, 100.0],
			[29.6, 0.24, 0.003, 930.0, 105.0],
			[31.4, 0.25, 0.005, 950.0, 110.0],
			[32.2, 0.28, 0.009, 950.0, 115.0],
			[32.0, 0.31, 0.014, 935.0, 115.0],
		],
	},
]

const SOIL_TEXTURES := [
	{"id": "sand", "label": "Sand (desert / fast drainage, high leaching)", "fc": 0.10, "wp": 0.04},
	{"id": "sandy_loam", "label": "Sandy Loam (light, moderate drainage)", "fc": 0.20, "wp": 0.08},
	{"id": "loam", "label": "Loam (balanced garden & forest soil)", "fc": 0.27, "wp": 0.12},
	{"id": "silt_loam", "label": "Silt Loam (deep alluvial retention)", "fc": 0.32, "wp": 0.14},
	{"id": "clay_loam", "label": "Clay Loam (dense forest subsoil)", "fc": 0.36, "wp": 0.19},
	{"id": "clay", "label": "Clay / Oxisol (tightly bound, low leaching)", "fc": 0.40, "wp": 0.25},
]

const FERTILITY_LEVELS := [
	{"id": "arid_barren", "label": "Barren / Desert Sand (minimal organic mass)", "org_n_mg_m2": 120, "active_c_mol_m2": 2.5, "ls_fertility": 0.22},
	{"id": "low", "label": "Low (degraded / sandy subsoil)", "org_n_mg_m2": 1800, "active_c_mol_m2": 36.0, "ls_fertility": 0.62},
	{"id": "medium", "label": "Medium (typical forest / urban soil)", "org_n_mg_m2": 4200, "active_c_mol_m2": 82.0, "ls_fertility": 0.85},
	{"id": "high", "label": "High (rich humus / compost-amended soil)", "org_n_mg_m2": 8200, "active_c_mol_m2": 155.0, "ls_fertility": 1.00},
]

const TOPOGRAPHY_PRESETS := [
	{"id": "flat", "label": "Flat Terrain"},
	{"id": "gentle_slope", "label": "Gentle Hillslope"},
	{"id": "valley_swale", "label": "Watershed Valley & Riparian Swale"},
	{"id": "ridge_hillside", "label": "Undulating Ridge & Hills"},
]

const COVER_PRESETS := [
	{"id": "bare", "label": "Bare Soil (empty site — plant from species library)"},
	{"id": "meadow", "label": "Herbaceous Grass Sward"},
	{"id": "mata_atlantica_mix", "label": "Mata Atlântica Native Mix (Trema, Inga, Schinus, Ipê, Araucária)"},
	{"id": "amazonia_mix", "label": "Floresta Amazônica Agroforestry (Castanheira, Açaí, Sumaúma, Cedro, Cacau)"},
	{"id": "cerrado_mix", "label": "Cerrado Savanna Mix (Pequi, Ipê-amarelo, Copaíba, native grasses)"},
	{"id": "urban_avenue", "label": "Urban Street & Plaza Canopy (shade trees + pocket turf)"},
]

const LANDSCAPE_COVER_PRESETS := [
	{"id": "atlantic_reserve", "label": "Mata Atlântica Multi-Species Reserve (Araucária, Ipê, Cedro, Trema)"},
	{"id": "amazonia_reserve", "label": "Amazônia Terra Firme & Várzea Reserve (Castanheira, Sumaúma, Cedro, Açaí)"},
	{"id": "temperate_reserve", "label": "Temperate Mixed Conifer–Hardwood Reserve (Pine, Oak, Maple, Birch)"},
]

const SAMPLE_WGS84_POLYGON := "-25.74920, -53.06140\n-25.74905, -53.05985\n-25.74985, -53.05940\n-25.75065, -53.06010\n-25.75050, -53.06155\n-25.74975, -53.06180"

static func _biome_by_id(id: String) -> Dictionary:
	for b in BIOME_PRESETS:
		if b.id == id:
			return b
	return BIOME_PRESETS[0]

static func _texture_by_id(id: String) -> Dictionary:
	for t in SOIL_TEXTURES:
		if t.id == id:
			return t
	return SOIL_TEXTURES[2] # loam

static func _fertility_by_id(id: String) -> Dictionary:
	for f in FERTILITY_LEVELS:
		if f.id == id:
			return f
	return FERTILITY_LEVELS[2] # medium

static func _start_unix_for_year(year: int) -> int:
	return Time.get_unix_time_from_datetime_dict({
		"year": clampi(year, 1970, 2200),
		"month": 1,
		"day": 1,
		"hour": 0,
		"minute": 0,
		"second": 0,
	})

static func _build_forcing_from_months(months: Array, start_unix: int, temp_delta_c := 0.0, rain_scale_pct := 100.0) -> Array:
	var forcing: Array = []
	var month_days := [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
	var t := start_unix
	var r_mul := clampf(rain_scale_pct / 100.0, 0.05, 5.0)
	for m_idx in 12:
		var md: int = month_days[m_idx]
		var m: Array = months[m_idx]
		var t_end := t + md * 86400
		forcing.append({
			"start": t,
			"end": t_end,
			"direct_normal_ppfd": maxf(0.0, float(m[3])),
			"diffuse_horizontal_ppfd": maxf(0.0, float(m[4])),
			"rain_m": snappedf(maxf(0.0, float(m[2]) * r_mul), 0.0001),
			"wind_east_m_s": 1.2,
			"wind_north_m_s": -0.6,
			"air": {
				"dry_bulb_k": snappedf(273.15 + float(m[0]) + temp_delta_c, 0.01),
				"relative_humidity": clampf(float(m[1]), 0.05, 0.99),
			},
		})
		t = t_end
	return forcing

static func _build_annual_landscape_forcing(months: Array, start_unix: int, temp_delta_c := 0.0, rain_scale_pct := 100.0) -> Array:
	var annual_rain := 0.0
	var mean_temp := 0.0
	var mean_rh := 0.0
	var mean_dir := 0.0
	var mean_diff := 0.0
	for m_idx in 12:
		var m: Array = months[m_idx]
		mean_temp += float(m[0]) / 12.0
		mean_rh += float(m[1]) / 12.0
		annual_rain += float(m[2])
		mean_dir += float(m[3]) / 12.0
		mean_diff += float(m[4]) / 12.0
	var r_mul := clampf(rain_scale_pct / 100.0, 0.05, 5.0)
	# 10-year repeating ENSO-like climate sequence (wet/normal/dry interannual variability).
	var rain_factors := [1.04, 1.14, 0.96, 0.78, 0.88, 1.08, 1.18, 0.94, 0.82, 1.02]
	var temp_offsets := [0.0, -0.3, 0.2, 0.9, 0.5, -0.2, -0.4, 0.3, 0.7, 0.1]
	var forcing: Array = []
	var t := start_unix
	for y in 10:
		var t_end := t + SECONDS_PER_YEAR
		var rf: float = rain_factors[y]
		var toff: float = temp_offsets[y]
		forcing.append({
			"start": t,
			"end": t_end,
			"direct_normal_ppfd": snappedf(mean_dir, 0.1),
			"diffuse_horizontal_ppfd": snappedf(mean_diff, 0.1),
			"rain_m": snappedf(maxf(0.05, annual_rain * r_mul * rf), 0.001),
			"wind_east_m_s": 2.4 + (0.9 if y % 4 == 3 else 0.0),
			"wind_north_m_s": -0.8,
			"air": {
				"dry_bulb_k": snappedf(273.15 + mean_temp + temp_delta_c + toff, 0.01),
				"relative_humidity": clampf(mean_rh * (0.94 if rf < 0.85 else 1.0), 0.15, 0.98),
			},
		})
		t = t_end
	return forcing

static func build_terrain_vertices(topo_kind: String, cols: int, rows: int, cell_m: float, relief_m: float, aspect_deg := 90.0) -> Array:
	if topo_kind == "flat" or relief_m <= 0.01:
		return []
	var vx := cols + 1
	var vy := rows + 1
	var verts: Array = []
	verts.resize(vx * vy)
	var rad := deg_to_rad(aspect_deg)
	var dx := sin(rad)
	var dy := cos(rad)
	var min_z := INF
	var max_z := -INF
	var raw: Array[float] = []
	raw.resize(vx * vy)
	for r in vy:
		var v := float(r) / float(maxi(rows, 1))
		for c in vx:
			var u := float(c) / float(maxi(cols, 1))
			var z := 0.0
			match topo_kind:
				"gentle_slope":
					z = -(u - 0.5) * dx - (v - 0.5) * dy
				"valley_swale":
					# Central valley running N-S (u=0.52) with longitudinal fall toward south (v=0)
					var swale_u := 0.52 + 0.08 * sin(v * PI * 1.4)
					var dist_axis := absf(u - swale_u)
					var bank := pow(clampf(dist_axis * 2.0, 0.0, 1.0), 1.45)
					z = bank * 0.78 + v * 0.28 + 0.06 * sin(u * PI * 2.5) * cos(v * PI * 2.0)
				"ridge_hillside":
					z = 0.55 * sin(u * PI * 1.6 + 0.4) * cos(v * PI * 1.3 - 0.2) + 0.35 * (1.0 - u) + 0.22 * v
				_:
					z = 0.0
			raw[r * vx + c] = z
			min_z = minf(min_z, z)
			max_z = maxf(max_z, z)
	var span := maxf(max_z - min_z, 1e-6)
	for i in raw.size():
		verts[i] = snappedf((raw[i] - min_z) / span * relief_m, 0.01)
	return verts

static func parse_polygon_text(raw_text: String, assume_wgs84 := true) -> Dictionary:
	var txt := raw_text.strip_edges()
	if txt.is_empty():
		return {"error": "Enter at least 3 polygon vertices or import a KML / KMZ / Shapefile / GeoJSON / CSV file."}
	# Attempt GeoJSON first if it looks like JSON.
	if txt.begins_with("{") or txt.begins_with("["):
		var parsed: Variant = JSON.parse_string(txt)
		if parsed != null:
			var ring := _extract_geojson_ring(parsed)
			if ring.size() >= 3:
				var pts := PackedVector2Array()
				for coord in ring:
					if coord is Array and coord.size() >= 2:
						# GeoJSON standard is [lon, lat]; project_wgs84_polygon expects Vector2(lat, lon).
						pts.append(Vector2(float(coord[1]), float(coord[0])))
				if pts.size() >= 3:
					return {"points": pts, "is_wgs84": true, "error": ""}
			return {"error": "JSON did not contain a Polygon or FeatureCollection with at least 3 coordinates."}
	var pts := PackedVector2Array()
	for line in txt.split("\n", false):
		var cleaned := line.strip_edges()
		if cleaned.is_empty() or cleaned.begins_with("#"):
			continue
		var parts := cleaned.replace(";", ",").replace("\t", ",").split(",", false)
		if parts.size() < 2:
			parts = cleaned.split(" ", false)
		if parts.size() < 2:
			continue
		var a := parts[0].strip_edges()
		var b := parts[1].strip_edges()
		if not a.is_valid_float() or not b.is_valid_float():
			continue # skip header row
		pts.append(Vector2(a.to_float(), b.to_float()))
	if pts.size() >= 4 and pts[0].distance_to(pts[pts.size() - 1]) < 1e-7:
		pts.remove_at(pts.size() - 1)
	if pts.size() < 3:
		return {"error": "Need at least 3 valid coordinate pairs (one per line: lat, lon or east, north)."}
	return {"points": pts, "is_wgs84": assume_wgs84, "error": ""}

static func _extract_geojson_ring(node: Variant) -> Array:
	if typeof(node) == TYPE_DICTIONARY:
		var d: Dictionary = node
		var t := str(d.get("type", ""))
		if t == "FeatureCollection" and d.get("features") is Array:
			for f in d.features:
				var r := _extract_geojson_ring(f)
				if r.size() >= 3:
					return r
		elif t == "Feature" and d.has("geometry"):
			return _extract_geojson_ring(d.geometry)
		elif t == "Polygon" and d.get("coordinates") is Array and not d.coordinates.is_empty():
			if d.coordinates[0] is Array:
				return d.coordinates[0]
		elif t == "MultiPolygon" and d.get("coordinates") is Array and not d.coordinates.is_empty():
			if d.coordinates[0] is Array and not d.coordinates[0].is_empty():
				return d.coordinates[0][0]
	return []

static func _make_profile(pid: int, taxon: String, form: String, a_max: float, qy: float, rd: float, src: String) -> Dictionary:
	return {
		"id": pid,
		"taxon": taxon,
		"form": form,
		"source": src,
		"study_support": "Bundled EcoSim v0.1 species-library leaf response baseline.",
		"basis": "published",
		"response": {
			"quantum_yield_mol_co2_per_mol_photons": qy,
			"gross_capacity_umol_co2_m2_s": a_max,
			"curvature": 0.75,
			"dark_respiration_umol_co2_m2_s": rd,
		},
	}

static func _cell_is_active(east_m: float, north_m: float, cols: int, rows: int, cell_m: float, active_rows_ns: Array) -> bool:
	if active_rows_ns.is_empty():
		return true
	var cx := clampi(int(east_m / cell_m), 0, cols - 1)
	var cy := clampi(int(north_m / cell_m), 0, rows - 1)
	var row_ns := rows - 1 - cy
	if row_ns < 0 or row_ns >= active_rows_ns.size():
		return false
	var row_data: Variant = active_rows_ns[row_ns]
	if cx < 0 or cx >= row_data.size():
		return false
	return int(row_data[cx]) != 0

static func _point_in_buildings(east_m: float, north_m: float, buildings: Array) -> bool:
	for b: Dictionary in buildings:
		if b.has("min_enu_m") and b.has("max_enu_m"):
			var mn: Array = b.min_enu_m
			var mx: Array = b.max_enu_m
			if east_m >= float(mn[0]) - 0.6 and east_m <= float(mx[0]) + 0.6 and north_m >= float(mn[1]) - 0.6 and north_m <= float(mx[1]) + 0.6:
				return true
	return false

static func _rooting_depth_for(form: String, soil_depth_m: float) -> float:
	match form:
		"grass":
			return minf(0.30, soil_depth_m)
		"shrub":
			return minf(0.75, soil_depth_m)
		"palm":
			return minf(0.95, soil_depth_m)
		_:
			return minf(1.50, soil_depth_m)

static func _add_sward_grass(
	plants: Array,
	next_id: int,
	width_m: float,
	depth_m: float,
	step_m: float,
	cols: int,
	rows: int,
	cell_m: float,
	active_rows_ns: Array = [],
	buildings: Array = [],
	layered := false,
	soil_depth_m := 1.0,
	max_total := 42,
) -> int:
	var id := next_id
	var y := step_m * 0.65
	var row := 0
	while y < depth_m - step_m * 0.45 and plants.size() < max_total:
		var x := step_m * (0.55 if row % 2 == 0 else 0.95)
		while x < width_m - step_m * 0.45 and plants.size() < max_total:
			var jitter_x := sin(float(id) * 1.7) * step_m * 0.14
			var jitter_y := cos(float(id) * 2.3) * step_m * 0.14
			var px := clampf(x + jitter_x, 0.8, width_m - 0.8)
			var py := clampf(y + jitter_y, 0.8, depth_m - 0.8)
			if _cell_is_active(px, py, cols, rows, cell_m, active_rows_ns) and not _point_in_buildings(px, py, buildings):
				var entry := {
					"id": id,
					"form": "grass",
					"east_m": snappedf(px, 0.01),
					"north_m": snappedf(py, 0.01),
					"height_m": snappedf(0.15 + 0.04 * fposmod(sin(float(id) * 3.1) + 1.0, 1.0), 0.01),
					"structural_mol_c": 0.80,
					"reserve_mol_c": 0.12,
				}
				if layered:
					entry["rooting_depth_m"] = _rooting_depth_for("grass", soil_depth_m)
				plants.append(entry)
				id += 1
			x += step_m
		y += step_m
		row += 1
	return id

static func build_scenario(config: Dictionary) -> Dictionary:
	if str(config.get("scale_mode", "site")) == "landscape":
		return _build_landscape_scenario(config)
	return _build_site_scenario(config)

static func _build_site_scenario(config: Dictionary) -> Dictionary:
	var biome := _biome_by_id(str(config.get("biome_id", "mata_atlantica")))
	var tex := _texture_by_id(str(config.get("soil_texture", "loam")))
	var fert := _fertility_by_id(str(config.get("fertility", "medium")))
	var active_rows_ns: Array = config.get("active_rows_north_to_south", [])
	var cols := clampi(int(config.get("columns", 10)), 4, 80)
	var rows := clampi(int(config.get("rows", 10)), 4, 80)
	var cell_m := clampf(float(config.get("cell_m", 4.0)), 0.5, 50.0)
	if not active_rows_ns.is_empty():
		rows = active_rows_ns.size()
		var first_row: Variant = active_rows_ns[0]
		if first_row is Array or first_row is PackedInt32Array:
			cols = maxi(1, first_row.size())
	var start_year := clampi(int(config.get("start_year", 2024)), 1970, 2200)
	var cover := str(config.get("cover", "mata_atlantica_mix"))
	var site_name := str(config.get("name", "Untitled EcoSim Project")).strip_edges()
	if site_name.is_empty():
		site_name = "Untitled EcoSim Project"

	var lat_deg := float(config.get("latitude_deg", biome.lat))
	var lon_deg := float(config.get("longitude_deg", biome.lon))
	var elev_m := float(config.get("elevation_m", biome.elevation_m))
	var soil_depth_m := clampf(float(config.get("soil_depth_m", 0.35)), 0.25, 4.0)
	var wetness := clampf(float(config.get("initial_wetness", biome.initial_wetness)), 0.10, 0.98)
	var use_layered := soil_depth_m > 0.40
	var buildings: Array = config.get("buildings", [])
	var roof_routing: Variant = config.get("roof_routing", null)
	var topo_kind := str(config.get("topography", "flat"))
	var relief_m := clampf(float(config.get("relief_m", 0.0)), 0.0, 80.0)
	var aspect_deg := float(config.get("aspect_deg", 90.0))
	var enable_runoff := bool(config.get("enable_runoff", topo_kind != "flat" and relief_m > 0.05))
	var terrain_verts: Array = config.get("vertex_up_m", [])
	if terrain_verts.is_empty() and topo_kind != "flat" and relief_m > 0.05:
		terrain_verts = build_terrain_vertices(topo_kind, cols, rows, cell_m, relief_m, aspect_deg)

	var width_m := float(cols) * cell_m
	var depth_m := float(rows) * cell_m
	var n_cells := cols * rows
	var fc: float = float(tex.fc)
	var surf_thick := 0.30 if use_layered else soil_depth_m
	var surf_cap := snappedf(minf(fc * surf_thick, surf_thick * 0.85), 0.0005)
	var capacity_arr: Array = config.get("custom_capacity_m", [])
	var water_arr: Array = config.get("custom_initial_water_m", [])
	if capacity_arr.size() != n_cells:
		capacity_arr = []
		capacity_arr.resize(n_cells)
		for i in n_cells:
			capacity_arr[i] = surf_cap
	if water_arr.size() != n_cells:
		water_arr = []
		water_arr.resize(n_cells)
		for i in n_cells:
			water_arr[i] = snappedf(float(capacity_arr[i]) * wetness, 0.0005)

	var direct_profiles: Array = config.get("custom_profiles", [])
	var plants: Array = config.get("custom_plants", [])
	if plants.is_empty():
		var next_id := 1
		var specs: Array = []
		match cover:
			"bare":
				pass
			"meadow":
				next_id = _add_sward_grass(plants, next_id, width_m, depth_m, maxf(width_m / 5.0, 5.5), cols, rows, cell_m, active_rows_ns, buildings, use_layered, soil_depth_m)
			"mata_atlantica_mix":
				direct_profiles = [
					_make_profile(1, "Trema micrantha", "tree", 22.0, 0.045, 1.3, "EcoSim Species Library · Dois Vizinhos pioneer baseline"),
					_make_profile(2, "Inga vera", "tree", 16.5, 0.042, 1.0, "EcoSim Species Library · Mata Atlântica N-fixing riparian tree"),
					_make_profile(3, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.9, "EcoSim Species Library · Mata Atlântica native shrub"),
					_make_profile(4, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Ipê-amarelo secondary canopy"),
					_make_profile(5, "Araucaria angustifolia", "tree", 11.5, 0.035, 0.75, "EcoSim Species Library · Mixed Ombrophilous Forest emergent"),
				]
				specs = [
					[1, "tree", 0.22, 0.25, 2.6, 2.2, 0.25],
					[1, "tree", 0.74, 0.28, 2.4, 2.0, 0.22],
					[2, "tree", 0.36, 0.44, 2.1, 1.8, 0.22],
					[2, "tree", 0.64, 0.60, 2.2, 1.9, 0.22],
					[3, "shrub", 0.28, 0.64, 1.1, 0.9, 0.14],
					[3, "shrub", 0.52, 0.30, 1.0, 0.85, 0.14],
					[3, "shrub", 0.76, 0.54, 1.2, 0.95, 0.15],
					[4, "tree", 0.48, 0.54, 2.3, 2.1, 0.24],
					[4, "tree", 0.70, 0.74, 2.0, 1.8, 0.20],
					[5, "tree", 0.32, 0.76, 2.8, 2.5, 0.28],
					[5, "tree", 0.56, 0.76, 2.5, 2.2, 0.25],
				]
			"amazonia_mix":
				direct_profiles = [
					_make_profile(1, "Bertholletia excelsa", "tree", 14.0, 0.040, 0.9, "EcoSim Species Library · Amazon emergent Brazil nut"),
					_make_profile(2, "Euterpe oleracea", "palm", 13.0, 0.038, 0.8, "EcoSim Species Library · Amazon floodplain açaí palm"),
					_make_profile(3, "Ceiba pentandra", "tree", 20.0, 0.044, 1.2, "EcoSim Species Library · Amazon fast-growing emergent sumaúma"),
					_make_profile(4, "Cedrela odorata", "tree", 15.5, 0.040, 0.95, "EcoSim Species Library · Neotropical cedar"),
					_make_profile(5, "Theobroma cacao", "shrub", 9.5, 0.042, 0.65, "EcoSim Species Library · Shade-tolerant understory cacao"),
				]
				specs = [
					[1, "tree", 0.26, 0.28, 3.2, 3.0, 0.35],
					[1, "tree", 0.72, 0.72, 3.0, 2.8, 0.32],
					[2, "palm", 0.24, 0.68, 2.6, 1.8, 0.22],
					[2, "palm", 0.76, 0.32, 2.8, 2.0, 0.24],
					[2, "palm", 0.50, 0.74, 2.4, 1.7, 0.20],
					[3, "tree", 0.52, 0.45, 3.6, 3.4, 0.38],
					[4, "tree", 0.30, 0.54, 2.4, 2.1, 0.24],
					[4, "tree", 0.72, 0.52, 2.5, 2.2, 0.25],
					[5, "shrub", 0.40, 0.34, 1.3, 1.1, 0.16],
					[5, "shrub", 0.62, 0.38, 1.2, 1.0, 0.15],
					[5, "shrub", 0.42, 0.62, 1.35, 1.15, 0.16],
					[5, "shrub", 0.64, 0.58, 1.25, 1.05, 0.15],
				]
			"cerrado_mix":
				direct_profiles = [
					_make_profile(1, "Caryocar brasiliense", "tree", 14.5, 0.039, 0.90, "EcoSim Species Library · Cerrado pequi savanna tree"),
					_make_profile(2, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Cerrado golden ipê"),
					_make_profile(3, "Copaifera langsdorffii", "tree", 13.5, 0.038, 0.85, "EcoSim Species Library · Cerrado copaíba"),
					_make_profile(4, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.90, "EcoSim Species Library · Savanna woodland shrub"),
				]
				specs = [
					[1, "tree", 0.28, 0.32, 2.6, 2.5, 0.30],
					[1, "tree", 0.68, 0.64, 2.8, 2.7, 0.32],
					[2, "tree", 0.48, 0.52, 2.4, 2.1, 0.24],
					[2, "tree", 0.72, 0.30, 2.2, 1.9, 0.22],
					[3, "tree", 0.32, 0.70, 2.7, 2.4, 0.28],
					[4, "shrub", 0.44, 0.28, 1.1, 0.9, 0.14],
					[4, "shrub", 0.58, 0.72, 1.2, 1.0, 0.15],
				]
			"urban_avenue":
				direct_profiles = [
					_make_profile(1, "Platanus × acerifolia", "tree", 15.5, 0.041, 1.0, "EcoSim Species Library · Urban street plane tree"),
					_make_profile(2, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Flowering avenue tree"),
					_make_profile(3, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.9, "EcoSim Species Library · Ornamental urban shrub"),
				]
				specs = [
					[1, "tree", 0.25, 0.22, 4.2, 4.8, 0.55],
					[1, "tree", 0.25, 0.50, 4.5, 5.2, 0.60],
					[1, "tree", 0.25, 0.78, 4.1, 4.6, 0.52],
					[2, "tree", 0.75, 0.22, 3.8, 4.0, 0.46],
					[2, "tree", 0.75, 0.50, 4.0, 4.4, 0.50],
					[2, "tree", 0.75, 0.78, 3.7, 3.8, 0.44],
					[3, "shrub", 0.50, 0.36, 1.1, 0.9, 0.14],
					[3, "shrub", 0.50, 0.64, 1.2, 0.95, 0.15],
				]
		for s in specs:
			var px := snappedf(clampf(width_m * float(s[2]), 1.2, width_m - 1.2), 0.01)
			var py := snappedf(clampf(depth_m * float(s[3]), 1.2, depth_m - 1.2), 0.01)
			if not _cell_is_active(px, py, cols, rows, cell_m, active_rows_ns) or _point_in_buildings(px, py, buildings):
				continue
			var entry := {
				"id": next_id,
				"form": s[1],
				"leaf_profile": s[0],
				"east_m": px,
				"north_m": py,
				"height_m": float(s[4]),
				"structural_mol_c": float(s[5]),
				"reserve_mol_c": float(s[6]),
			}
			if use_layered:
				entry["rooting_depth_m"] = _rooting_depth_for(str(s[1]), soil_depth_m)
			plants.append(entry)
			next_id += 1
		if cover in ["mata_atlantica_mix", "amazonia_mix", "cerrado_mix", "urban_avenue"]:
			next_id = _add_sward_grass(plants, next_id, width_m, depth_m, maxf(width_m / 3.8, 7.5), cols, rows, cell_m, active_rows_ns, buildings, use_layered, soil_depth_m)

	var forcing: Array = config.get("imported_forcing", [])
	if forcing.is_empty():
		var months: Array = config.get("custom_months", biome.months)
		if months.size() != 12:
			months = biome.months
		forcing = _build_forcing_from_months(
			months,
			_start_unix_for_year(start_year),
			float(config.get("temp_delta_c", 0.0)),
			float(config.get("rain_scale_pct", 100.0)),
		)

	var env := {
		"schema": 1,
		"model": "synthetic-garden-environment",
		"site": {
			"latitude_deg": lat_deg,
			"longitude_deg": lon_deg,
		},
		"grid": {
			"columns": cols,
			"rows": rows,
			"width_m": cell_m,
		},
		"capacity_m": capacity_arr,
		"initial_water_m": water_arr,
		"forcing": forcing,
	}
	if str(config.get("timeline_mode", "repeat_annual_cycle")) == "repeat_annual_cycle":
		env["forcing_extension"] = "repeat_annual_cycle"
	if not terrain_verts.is_empty() or not buildings.is_empty():
		var geo := {
			"model": "site-beam-visibility",
			"provenance": "%s site topography and structures." % site_name,
			"buildings": buildings,
		}
		if not terrain_verts.is_empty():
			geo["terrain"] = {
				"grid": {"columns": cols, "rows": rows, "width_m": cell_m},
				"vertex_up_m": terrain_verts,
			}
		env["geometry"] = geo

	var scenario := {
		"model": "living-garden",
		"step_seconds": 3600,
		"environment": env,
		"leaf_response": {
			"quantum_yield_mol_co2_per_mol_photons": 0.04,
			"gross_capacity_umol_co2_m2_s": 18.0,
			"curvature": 0.75,
			"dark_respiration_umol_co2_m2_s": 1.0,
		},
		"water_m3_per_mol_gross_c": 0.012,
		"growth_fraction": 0.65,
		"plants": plants,
		"events": [],
		"canopy_model": "two-leaf-canopy",
		"organ_allocation": {
			"initial": {"leaf_fraction": 0.25, "root_fraction": 0.25},
			"growth": {"leaf_fraction": 0.25, "root_fraction": 0.50},
			"leaf_m2_per_mol_leaf_c": 2.0,
			"one_sided_leaf_m2_per_crown_m2": 2.0,
			"wood_maintenance_per_day": 0.00035,
			"root_maintenance_per_day": 0.002,
			"construction_yield": 0.75,
		},
		"allometric_growth": {
			"model": "allometric-growth",
			"forms": {
				"grass": {
					"max_height_m": 0.55,
					"max_leaf_area_m2": 12.0,
					"height_exponent": 0.35,
					"leaf_area_exponent": 1.6,
					"root_to_leaf_ratio": 1.1,
					"leaf_turnover_per_day": 0.004,
					"root_turnover_per_day": 0.004,
					"max_reserve_fraction": 0.2,
					"stem_wood_scale_mol_c": 0.65,
					"biomechanical_height_exponent": 0.42,
					"drought_shed_per_day": 0.025,
					"hydrological_lai_scaling": 0.65,
					"root_plasticity_exponent": 0.5,
					"mature_reproductive_fraction": 0.3,
					"wood_turnover_per_day": 0.0,
					"shade_self_pruning_per_day": 0.01,
				},
			},
			"species": [],
		},
		"water_energy_physiology": {
			"model": "water-energy-physiology",
			"elevation_m": elev_m,
			"wilting_capacity_fraction": snappedf(clampf(float(tex.get("wp", 0.12)) / maxf(fc, 0.05), 0.15, 0.70), 0.01),
			"provenance": "%s (%s)" % [site_name, str(biome.provenance)],
		},
		"soil_quality": {
			"model": "soil-quality",
			"texture": str(tex.id),
			"provenance": "%s dynamic organic water retention, coarse drainage, and nitrate leaching (Rawls et al. 2003; Saxton & Rawls 2006; Di & Cameron 2002)." % site_name,
		},
		"physiological_mortality": {
			"model": "physiological-mortality",
			"provenance": "Standard physiological mortality guard (carbon starvation & hydraulic stress).",
			"starvation_kill_days": 30.0,
			"hydraulic_kill_days": 45.0,
			"dieback_fraction": 0.35,
		},
		"crown_plasticity": {
			"model": "crown-plasticity",
			"provenance": "Standard crown plasticity (pruned regrowth, neighbour shyness, shade slenderness).",
		},
		"autonomous_germination": {
			"model": "autonomous-germination",
			"provenance": "Autonomous germination of sown and naturally dispersed seeds gated by soil moisture, temperature, and mulch.",
			"seed": int(config.get("seed", 42)),
			"daily_germination_rate": 0.08,
			"min_soil_moisture_fraction": 0.20,
			"min_temp_k": 281.15,
			"max_recruits_total": 180,
			"seed_rain_enabled": true,
			"seed_batch_mol_c": 0.16,
		},
	}

	# Continuous clonal herbaceous groundcover & organic mulch layer (stolons/rhizomes spread across sunlit soil).
	var init_sward: Array = []
	init_sward.resize(n_cells)
	for i in n_cells:
		init_sward[i] = 0.0
	for pl in plants:
		if str(pl.get("form", "")).to_lower() == "grass":
			var gx := clampi(floori(float(pl.get("east_m", 0.0)) / cell_m), 0, cols - 1)
			var gy := clampi(floori(float(pl.get("north_m", 0.0)) / cell_m), 0, rows - 1)
			init_sward[gy * cols + gx] = maxf(float(init_sward[gy * cols + gx]), 4.5)
	scenario["clonal_sward"] = {
		"model": "clonal-sward",
		"provenance": "Vegetative clonal herbaceous groundcover (stolons/rhizomes) and surface organic mulch layer.",
		"max_biomass_mol_c_m2": 18.0,
		"max_height_m": 0.45,
		"spread_rate_per_day": 0.24,
		"growth_rate_per_day": 0.16,
		"initial_biomass_mol_c_m2": init_sward,
	}

	# Wire stoichiometric N limitation + symbiotic atmospheric N fixation for legume profiles (Inga, Mimosa, Bean, etc.).
	var n_fixers: Array = []
	for prof in direct_profiles:
		var tx := str(prof.get("taxon", "")).to_lower()
		if tx.contains("inga") or tx.contains("mimosa") or tx.contains("acacia") or tx.contains("anadenanthera") or tx.contains("dahlstedtia") or tx.contains("schizolobium") or tx.contains("phaseolus") or tx.contains("enterolobium"):
			n_fixers.append({
				"leaf_profile": int(prof.id),
				"mg_n_per_mol_c_assimilated": 420.0,
			})
	if not n_fixers.is_empty() or (use_layered and bool(config.get("enable_topsoil", true))):
		scenario["nitrogen_limitation"] = {
			"model": "nitrogen-limitation",
			"provenance": "Stoichiometric root N uptake and symbiotic atmospheric N fixation by leguminous species.",
			"fixers": n_fixers,
		}

	if use_layered:
		var lower_layers: Array = []
		var remaining := soil_depth_m - 0.30
		var sub_fc := fc * 0.92
		var thicknesses: Array = [remaining] if remaining <= 0.95 else [0.60, snappedf(remaining - 0.60, 0.01)]
		var layer_min_thetas: Array[float] = []
		var surf_min_theta := INF
		for i in n_cells:
			surf_min_theta = minf(surf_min_theta, float(capacity_arr[i]) / 0.30)
		layer_min_thetas.append(surf_min_theta)
		for th in thicknesses:
			var l_cap := snappedf(minf(sub_fc * th, th * 0.85), 0.0005)
			var l_wat := snappedf(l_cap * wetness, 0.0005)
			var l_cap_arr: Array = []
			var l_wat_arr: Array = []
			l_cap_arr.resize(n_cells)
			l_wat_arr.resize(n_cells)
			var l_min_theta := INF
			for i in n_cells:
				# Scale subsoil proportionally where surface soil was compacted (e.g., urban sidewalks).
				var ratio := clampf(float(capacity_arr[i]) / maxf(surf_cap, 1e-6), 0.25, 1.35)
				var cc := snappedf(minf(l_cap * ratio, th * 0.85), 0.0005)
				l_cap_arr[i] = cc
				l_wat_arr[i] = snappedf(cc * wetness, 0.0005)
				l_min_theta = minf(l_min_theta, cc / maxf(float(th), 0.01))
			layer_min_thetas.append(l_min_theta)
			lower_layers.append({
				"thickness_m": snappedf(th, 0.01),
				"capacity_m": l_cap_arr,
				"initial_water_m": l_wat_arr,
			})
		var profile_dict := {
			"texture": str(tex.id),
			"source": "%s (%s · %.2f m rooting depth)" % [site_name, str(tex.label), soil_depth_m],
			"surface_thickness_m": 0.30,
			"lower": lower_layers,
		}
		var wp_theta := float(tex.get("wp", 0.12))
		var can_apply_wp := true
		for min_th in layer_min_thetas:
			if wp_theta > min_th - 1e-4:
				can_apply_wp = false
				break
		if can_apply_wp:
			var wp_arr: Array = []
			for _li in layer_min_thetas.size():
				wp_arr.append(snappedf(wp_theta, 0.001))
			profile_dict["root_extraction_limit"] = {
				"model": "root-extraction-limit",
				"basis": "inferred",
				"provenance": "Saxton & Rawls (2006) volumetric permanent wilting point for %s." % str(tex.id),
				"theta_m3_m3": wp_arr,
			}
		scenario["soil_profile"] = profile_dict
		if bool(config.get("enable_topsoil", true)):
			var cell_area := cell_m * cell_m
			var org_n := mini(int(round(float(fert.org_n_mg_m2) * cell_area)), 4000000000)
			var act_c := snappedf(float(fert.active_c_mol_m2) * cell_area, 0.1)
			var ts_cells: Array = []
			ts_cells.resize(n_cells)
			for i in n_cells:
				ts_cells[i] = {"cell": i, "active_mol_c": act_c, "organic_mg_n": org_n}
			scenario["topsoil_turnover"] = {
				"model": "active-topsoil-turnover",
				"provenance": "%s active topsoil organic C & N (%s fertility)." % [site_name, str(fert.id)],
				"surface_depth_m": 0.30,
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

	if enable_runoff and not terrain_verts.is_empty():
		scenario["topographic_runoff"] = {
			"model": "topographic-runoff",
			"provenance": "%s multi-direction downslope overland runoff and subsurface lateral flow." % site_name,
			"surface_runoff_fraction": 0.78,
			"lateral_drainage_per_day": 0.08,
			"field_capacity_fraction": 0.48,
		}

	if not active_rows_ns.is_empty():
		var plain_rows: Array = []
		for r_arr in active_rows_ns:
			var row_ints: Array = []
			for v in r_arr:
				row_ints.append(int(v))
			plain_rows.append(row_ints)
		scenario["forest_domain"] = {
			"model": "forest-ecoregions",
			"grid": {"columns": cols, "rows": rows, "width_m": cell_m},
			"rows_north_to_south": plain_rows,
			"regions": [
				{"code": 0, "name": "Exterior Buffer", "active": false},
				{"code": 1, "name": "Project Parcel", "active": true},
			],
			"source": "%s coordinate parcel boundary" % site_name,
		}

	if roof_routing is Dictionary and not roof_routing.is_empty():
		scenario["roof_routing"] = roof_routing

	if not direct_profiles.is_empty():
		scenario["direct_leaf_profiles"] = direct_profiles

	return scenario

static func _landscape_species_entry(
	taxon: String,
	a_max: float,
	leaf_m2_mol: float,
	turnover: float,
	max_age: int,
	shade: float,
	dispersal_r: int,
	max_rec: int,
) -> Dictionary:
	return {
		"taxon": taxon,
		"provenance": "EcoSim v0.1 landscape cohort parameterization",
		"leaf_response": {
			"quantum_yield_mol_co2_per_mol_photons": 0.045,
			"gross_capacity_umol_co2_m2_s": a_max,
			"curvature": 0.75,
			"dark_respiration_umol_co2_m2_s": 0.70,
		},
		"leaf_m2_per_mol_leaf_c": leaf_m2_mol,
		"light_extinction_k": 0.52,
		"water_m3_per_mol_gross_c": 0.0024,
		"growth_fraction": 0.65,
		"leaf_allocation": 0.28,
		"root_allocation": 0.22,
		"wood_maintenance_per_year": 0.042,
		"root_maintenance_per_year": 0.25,
		"construction_yield": 0.75,
		"leaf_turnover_per_year": turnover,
		"max_age_years": max_age,
		"annual_background_mortality": 0.011,
		"maturity_age_years": 15,
		"shade_tolerance": shade,
		"dispersal_radius_cells": dispersal_r,
		"seed_mol_c": 2.0,
		"max_recruits_per_cell": max_rec,
	}

static func _build_landscape_scenario(config: Dictionary) -> Dictionary:
	var biome := _biome_by_id(str(config.get("biome_id", "mata_atlantica")))
	var tex := _texture_by_id(str(config.get("soil_texture", "clay_loam")))
	var fert := _fertility_by_id(str(config.get("fertility", "medium")))
	var cols := clampi(int(config.get("columns", 50)), 6, 120)
	var rows := clampi(int(config.get("rows", 50)), 6, 120)
	var cell_m := clampf(float(config.get("cell_m", 200.0)), 25.0, 1000.0)
	var start_year := clampi(int(config.get("start_year", 2024)), 1970, 2200)
	var site_name := str(config.get("name", "Atlantic Forest Reserve")).strip_edges()
	if site_name.is_empty():
		site_name = "Atlantic Forest Reserve"
	var ls_cover := str(config.get("landscape_cover", "atlantic_reserve"))
	var wetness := clampf(float(config.get("initial_wetness", biome.initial_wetness)), 0.15, 0.96)
	var base_cap := clampf(float(tex.fc) * clampf(float(config.get("soil_depth_m", 1.2)), 0.5, 3.0), 0.12, 0.60)
	var base_fert := float(fert.ls_fertility)

	var species: Array = []
	var fire_tols: Array = []
	var wind_tols: Array = []
	var harvest_fracs: Array = []
	match ls_cover:
		"amazonia_reserve":
			species = [
				_landscape_species_entry("Bertholletia excelsa", 13.5, 0.24, 0.45, 350, 0.62, 2, 12),
				_landscape_species_entry("Ceiba pentandra", 18.0, 0.30, 0.85, 220, 0.25, 3, 18),
				_landscape_species_entry("Cedrela odorata", 14.5, 0.28, 0.78, 180, 0.42, 2, 16),
				_landscape_species_entry("Euterpe oleracea", 12.0, 0.22, 0.40, 120, 0.75, 2, 24),
			]
			fire_tols = [0.68, 0.45, 0.52, 0.35]
			wind_tols = [0.76, 0.52, 0.64, 0.78]
			harvest_fracs = [0.0, 0.25, 0.45, 0.15]
		"temperate_reserve":
			species = [
				_landscape_species_entry("Pinus sylvestris", 10.5, 0.16, 0.38, 220, 0.25, 2, 20),
				_landscape_species_entry("Quercus petraea", 12.5, 0.26, 0.95, 280, 0.58, 1, 14),
				_landscape_species_entry("Acer pseudoplatanus", 11.5, 0.34, 0.95, 190, 0.78, 2, 22),
				_landscape_species_entry("Betula pendula", 14.0, 0.36, 0.98, 110, 0.18, 3, 28),
			]
			fire_tols = [0.62, 0.72, 0.40, 0.30]
			wind_tols = [0.58, 0.80, 0.70, 0.62]
			harvest_fracs = [0.55, 0.35, 0.25, 0.40]
		_:
			species = [
				_landscape_species_entry("Araucaria angustifolia", 11.5, 0.18, 0.32, 300, 0.55, 1, 14),
				_landscape_species_entry("Handroanthus chrysotrichus", 14.0, 0.28, 0.88, 180, 0.45, 2, 18),
				_landscape_species_entry("Cedrela fissilis", 15.0, 0.30, 0.90, 170, 0.48, 2, 16),
				_landscape_species_entry("Trema micrantha", 19.5, 0.38, 0.95, 65, 0.15, 3, 30),
			]
			fire_tols = [0.74, 0.58, 0.52, 0.28]
			wind_tols = [0.78, 0.68, 0.64, 0.50]
			harvest_fracs = [0.0, 0.30, 0.45, 0.20]

	var soil_classes := [
		{
			"name": "Upland Ridge Oxisol",
			"provenance": "Well-drained ridge soil class",
			"texture": "oxisol",
			"capacity_m": snappedf(base_cap * 0.72, 0.01),
			"initial_water_m": snappedf(base_cap * 0.72 * wetness * 0.85, 0.01),
			"fertility": snappedf(clampf(base_fert * 0.80, 0.35, 1.0), 0.02),
		},
		{
			"name": "Mid-Slope Clay Loam",
			"provenance": "Deep forest slope soil class",
			"texture": "clay_loam",
			"capacity_m": snappedf(base_cap, 0.01),
			"initial_water_m": snappedf(base_cap * wetness, 0.01),
			"fertility": snappedf(clampf(base_fert, 0.40, 1.0), 0.02),
		},
		{
			"name": "Riparian Valley Alluvium",
			"provenance": "Moisture-retaining valley corridor soil class",
			"texture": "alluvium",
			"capacity_m": snappedf(minf(base_cap * 1.32, 0.65), 0.01),
			"initial_water_m": snappedf(minf(base_cap * 1.32, 0.65) * minf(wetness * 1.08, 0.95), 0.01),
			"fertility": snappedf(clampf(base_fert * 1.12, 0.50, 1.0), 0.02),
		},
		{
			"name": "Degraded Sandy Clearing",
			"provenance": "Coarse, low-humus sandy soil class",
			"texture": "sand",
			"capacity_m": snappedf(maxf(base_cap * 0.42, 0.09), 0.01),
			"initial_water_m": snappedf(maxf(base_cap * 0.42, 0.09) * minf(wetness * 0.55, 0.50), 0.01),
			"fertility": 0.28,
		},
	]

	var n_cells := cols * rows
	var area_ha := cell_m * cell_m / 10000.0
	var cell_soil_class: Array = []
	cell_soil_class.resize(n_cells)
	var cohorts: Array = []
	for r in rows:
		var v := float(r) / float(maxi(rows - 1, 1))
		var river_u := 0.52 + 0.14 * sin(v * PI * 2.1 + 0.4)
		for c in cols:
			var u := float(c) / float(maxi(cols - 1, 1))
			var idx := r * cols + c
			var d_river := absf(u - river_u)
			var sc := 2 if d_river < 0.13 else (0 if (u < 0.24 or u > 0.82 or d_river > 0.34) else 1)
			cell_soil_class[idx] = sc
			# Deterministic spatial mosaic of old-growth, mature secondary, and recent pioneer patches.
			var h := fposmod(sin(float(c) * 12.9898 + float(r) * 78.233) * 43758.5453, 1.0)
			var patch_wave := sin(u * 9.0 + 0.7) * cos(v * 8.0 - 0.3)
			if patch_wave < -0.68 and h < 0.45:
				# Early post-disturbance pioneer opening
				var stems_p := int(round(180.0 * area_ha))
				var wood_p := 180000.0 * area_ha
				cohorts.append({
					"cell": idx, "species": 3, "age_years": 12 + int(h * 14.0), "stems": maxi(stems_p, 8),
					"leaf_mol_c": wood_p * 0.06, "wood_mol_c": wood_p, "root_mol_c": wood_p * 0.22, "reserve_mol_c": wood_p * 0.08,
				})
				continue
			var primary_sp := 0 if sc == 0 else (2 if sc == 2 else (1 if h < 0.52 else 0))
			var secondary_sp := 1 if primary_sp == 0 else (3 if sc == 2 else 2)
			var age1 := (75 if sc == 2 else 55) + int(h * 55.0)
			var wood1 := (1_450_000.0 if sc == 2 else (920_000.0 if sc == 0 else 1_200_000.0)) * area_ha * (0.82 + 0.36 * h)
			cohorts.append({
				"cell": idx, "species": primary_sp, "age_years": age1, "stems": maxi(int(round(160.0 * area_ha)), 10),
				"leaf_mol_c": snappedf(wood1 * 0.032, 1.0), "wood_mol_c": snappedf(wood1, 1.0),
				"root_mol_c": snappedf(wood1 * 0.20, 1.0), "reserve_mol_c": snappedf(wood1 * 0.075, 1.0),
			})
			var age2 := 18 + int(fposmod(h * 7.3, 1.0) * 28.0)
			var wood2 := 340_000.0 * area_ha * (0.75 + 0.5 * fposmod(h * 3.7, 1.0))
			cohorts.append({
				"cell": idx, "species": secondary_sp, "age_years": age2, "stems": maxi(int(round(210.0 * area_ha)), 12),
				"leaf_mol_c": snappedf(wood2 * 0.055, 1.0), "wood_mol_c": snappedf(wood2, 1.0),
				"root_mol_c": snappedf(wood2 * 0.22, 1.0), "reserve_mol_c": snappedf(wood2 * 0.08, 1.0),
			})

	var months: Array = config.get("custom_months", biome.months)
	if months.size() != 12:
		months = biome.months
	var forcing := _build_annual_landscape_forcing(
		months,
		_start_unix_for_year(start_year),
		float(config.get("temp_delta_c", 0.0)),
		float(config.get("rain_scale_pct", 100.0)),
	)

	var ls_block := {
		"model": "cohort-landscape-clock",
		"provenance": "%s multi-cohort forest landscape." % site_name,
		"grid": {"columns": cols, "rows": rows, "width_m": cell_m},
		"step_seconds": SECONDS_PER_YEAR,
		"seed": int(config.get("seed", 42)),
		"litter_decay_per_year": 0.42,
		"dead_wood_decay_per_year": 0.09,
		"soil_classes": soil_classes,
		"species": species,
		"layout": {
			"kind": "explicit",
			"cell_soil_class": cell_soil_class,
			"cohorts": cohorts,
		},
		"binomial_mortality": true,
	}
	var topo_kind := str(config.get("topography", "flat"))
	var relief_m := float(config.get("relief_m", 0.0))
	var aspect_deg := float(config.get("aspect_deg", 90.0))
	var enable_runoff := bool(config.get("enable_runoff", topo_kind != "flat" and relief_m > 0.05))
	var ls_verts: Array = config.get("vertex_up_m", [])
	if ls_verts.is_empty():
		if topo_kind == "watershed_natural":
			var vx := cols + 1
			var vy := rows + 1
			var raw := PackedFloat64Array()
			raw.resize(vx * vy)
			var span_m := maxf(float(cols), float(rows)) * cell_m
			var target_relief := relief_m if relief_m > 1.0 else clampf(span_m * 0.014, 24.0, 160.0)
			for gy in vy:
				var v := float(gy) / float(maxi(rows, 1))
				for gx in vx:
					var u := float(gx) / float(maxi(cols, 1))
					var sum_h := 0.0
					var cnt := 0.0
					for dy in [-1, 0]:
						for dx in [-1, 0]:
							var cx := clampi(gx + dx, 0, cols - 1)
							var cy := clampi(gy + dy, 0, rows - 1)
							var sc_i := int(cell_soil_class[cy * cols + cx])
							sum_h += 1.0 if sc_i == 0 else (0.48 if sc_i == 1 else 0.0)
							cnt += 1.0
					var base_h := sum_h / maxf(cnt, 1.0)
					var undul := 0.14 * sin(u * PI * 3.2 + 0.5) * cos(v * PI * 2.6 - 0.3) + 0.10 * v
					raw[gy * vx + gx] = base_h + undul
			for _pass in 3:
				var nxt := raw.duplicate()
				for gy in vy:
					for gx in vx:
						var acc := 0.0
						var cnt := 0.0
						for oy in [-1, 0, 1]:
							var ny := clampi(gy + oy, 0, vy - 1)
							for ox in [-1, 0, 1]:
								var nx := clampi(gx + ox, 0, vx - 1)
								acc += float(raw[ny * vx + nx])
								cnt += 1.0
						nxt[gy * vx + gx] = acc / cnt
				raw = nxt
			var lo := float(raw[0])
			var hi := lo
			for z in raw:
				lo = minf(lo, float(z))
				hi = maxf(hi, float(z))
			var rng := maxf(hi - lo, 1e-6)
			ls_verts.resize(vx * vy)
			for i in raw.size():
				ls_verts[i] = snappedf((float(raw[i]) - lo) / rng * target_relief, 0.1)
		elif topo_kind != "flat" and relief_m > 0.05:
			ls_verts = build_terrain_vertices(topo_kind, cols, rows, cell_m, relief_m, aspect_deg)
	if ls_verts.size() == (cols + 1) * (rows + 1):
		ls_block["terrain"] = {
			"vertex_up_m": ls_verts,
			"lapse_rate_c_per_km": float(config.get("lapse_rate_c_per_km", 6.5)),
			"surface_runoff_fraction": 0.72 if enable_runoff else 0.0,
		}
	if bool(config.get("enable_regeneration", true)):
		var reg_sp: Array = []
		for i in species.size():
			reg_sp.append({
				"seedlings_per_ha_year": 140.0 + float(i) * 45.0,
				"annual_seedling_mortality": 0.26,
				"annual_graduation": 0.14,
				"recruit_mol_c": 420.0,
			})
		ls_block["regeneration"] = {
			"model": "regeneration-bank",
			"provenance": "Standard forest floor seedling bank",
			"species": reg_sp,
			"light_exponent": 1.4,
			"graduation_scale": 1.0,
		}

	var env := {
		"schema": 1,
		"model": "synthetic-garden-environment",
		"site": {
			"latitude_deg": float(config.get("latitude_deg", biome.lat)),
			"longitude_deg": float(config.get("longitude_deg", biome.lon)),
		},
		"grid": {"columns": 1, "rows": 1, "width_m": cell_m},
		"capacity_m": [snappedf(base_cap, 0.01)],
		"initial_water_m": [snappedf(base_cap * wetness, 0.01)],
		"forcing": forcing,
	}
	if str(config.get("timeline_mode", "repeat_annual_cycle")) == "repeat_annual_cycle":
		env["forcing_extension"] = "repeat_annual_cycle"

	var scenario := {
		"model": "living-garden",
		"step_seconds": SECONDS_PER_YEAR,
		"environment": env,
		"leaf_response": {
			"quantum_yield_mol_co2_per_mol_photons": 0.045,
			"gross_capacity_umol_co2_m2_s": 13.0,
			"curvature": 0.75,
			"dark_respiration_umol_co2_m2_s": 0.70,
		},
		"leaf_m2_per_mol_structural_c": 0.30,
		"water_m3_per_mol_gross_c": 0.0024,
		"growth_fraction": 0.65,
		"cohort_landscape": ls_block,
		"plants": [],
		"events": [],
	}

	if bool(config.get("enable_fire", true)):
		scenario["landscape_fire"] = {
			"model": "landscape-fire",
			"provenance": "Regional stochastic wildfire ignition & fuel-weighted spread regime",
			"step_seconds": SECONDS_PER_YEAR,
			"seed": 107,
			"annual_ignition_rate_per_ha": 0.00018,
			"mean_fire_cells": 14.0,
			"max_fire_cells": 90,
			"base_spread_probability": 0.48,
			"litter_combustion_fraction": 0.75,
			"dead_wood_combustion_fraction": 0.35,
			"foliage_combustion_fraction": 0.60,
			"species_fire_tolerance": fire_tols,
		}
	if bool(config.get("enable_wind", true)):
		scenario["landscape_wind"] = {
			"model": "landscape-wind",
			"provenance": "Regional convective storm windthrow regime",
			"step_seconds": SECONDS_PER_YEAR,
			"seed": 211,
			"annual_event_rate_per_ha": 0.00014,
			"mean_event_cells": 10.0,
			"max_event_cells": 60,
			"min_severity": 1,
			"max_severity": 4,
			"species_wind_tolerance": wind_tols,
		}
	if bool(config.get("enable_harvest", true)):
		scenario["landscape_harvest"] = {
			"model": "landscape-harvest",
			"provenance": "Sustainable block-based selective timber management with adjacency green-up",
			"step_seconds": SECONDS_PER_YEAR,
			"seed": 313,
			"stand_map": {
				"kind": "blocks",
				"stand_width_cells": maxi(2, cols / 10),
				"stand_height_cells": maxi(2, rows / 10),
			},
			"prescriptions": [{
				"name": "Selective shelterwood thinning",
				"ranking": "oldest_first",
				"target_area_fraction_per_step": 0.025,
				"min_stand_age_years": 45,
				"min_reentry_years": 25,
				"adjacency_green_up_years": 10,
				"min_cohort_age_years": 30,
				"species_removal_fraction": harvest_fracs,
				"wood_export_fraction": 0.72,
				"replant": {
					"species": 2,
					"stems_per_cell": maxi(int(round(65.0 * area_ha)), 10),
					"seedling_mol_c": 420.0,
				},
			}],
		}

	return scenario

static func build_scenario_bytes(config: Dictionary) -> PackedByteArray:
	return JSON.stringify(build_scenario(config), "  ").to_utf8_buffer()

static func build_starter_bytes(starter_id: String) -> PackedByteArray:
	match starter_id:
		"residential_garden":
			return _build_residential_garden_bytes()
		"urban_plaza":
			return _build_urban_plaza_bytes()
		"amazonia_agroforestry":
			return _build_amazonia_agroforestry_bytes()
		"mata_atlantica_watershed":
			return _build_mata_atlantica_watershed_bytes()
		"forest_reserve_landscape":
			return build_scenario_bytes({
				"name": "Atlantic Forest Reserve",
				"scale_mode": "landscape",
				"biome_id": "mata_atlantica",
				"landscape_cover": "atlantic_reserve",
				"columns": 50,
				"rows": 50,
				"cell_m": 200.0,
				"soil_texture": "clay_loam",
				"soil_depth_m": 1.3,
				"initial_wetness": 0.78,
				"fertility": "medium",
				"topography": "watershed_natural",
				"relief_m": 140.0,
				"enable_runoff": true,
				"enable_fire": true,
				"enable_wind": true,
				"enable_harvest": true,
				"enable_regeneration": true,
				"start_year": 2024,
			})
		_:
			return PackedByteArray()

static func _build_residential_garden_bytes() -> PackedByteArray:
	# 24 × 24 m (0.06 ha) residential garden: L-shaped house + garden terrace,
	# roof rain routed to a native rain-garden bed, gentle 0.9 m sculpted front berm.
	var cols := 12
	var rows := 12
	var cell_m := 2.0
	var vx := cols + 1
	var vy := rows + 1
	var verts: Array = []
	verts.resize(vx * vy)
	for r in vy:
		var north_m := float(r) * cell_m
		for c in vx:
			var east_m := float(c) * cell_m
			# Subtle berm in SW garden corner + gentle drainage fall toward rain-garden bed at (11, 13).
			var d_berm := Vector2(east_m - 6.0, north_m - 5.0).length()
			var berm := 0.85 * exp(-(d_berm * d_berm) / 28.0)
			var d_swale := Vector2(east_m - 12.0, north_m - 13.0).length()
			var basin := -0.28 * exp(-(d_swale * d_swale) / 14.0)
			verts[r * vx + c] = snappedf(0.30 + berm + basin, 0.01)
	var buildings := [
		{"min_enu_m": [1.5, 16.0, 0.0], "max_enu_m": [14.0, 22.5, 5.8]},
		{"min_enu_m": [14.0, 14.5, 0.0], "max_enu_m": [20.0, 22.5, 3.4]},
	]
	var profiles := [
		_make_profile(1, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Ornamental Ipê-amarelo"),
		_make_profile(2, "Euterpe edulis", "palm", 12.5, 0.038, 0.80, "EcoSim Species Library · Native Juçara palm"),
		_make_profile(3, "Eugenia uniflora", "shrub", 14.0, 0.040, 0.85, "EcoSim Species Library · Pitanga native fruit shrub"),
		_make_profile(4, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.90, "EcoSim Species Library · Aroeira ornamental shrub"),
	]
	var specs := [
		[1, "tree", 18.5, 6.2, 4.2, 4.4, 0.50],
		[2, "palm", 5.5, 12.5, 3.6, 2.4, 0.28],
		[2, "palm", 7.8, 13.8, 3.1, 2.0, 0.24],
		[2, "palm", 21.5, 12.0, 3.8, 2.5, 0.30],
		[3, "shrub", 4.0, 4.2, 1.35, 1.1, 0.16],
		[3, "shrub", 6.5, 3.2, 1.25, 1.0, 0.15],
		[3, "shrub", 11.2, 12.8, 1.40, 1.2, 0.17],
		[4, "shrub", 13.0, 11.8, 1.30, 1.05, 0.15],
		[4, "shrub", 21.2, 4.8, 1.50, 1.3, 0.18],
		[3, "shrub", 21.6, 8.2, 1.20, 0.95, 0.14],
	]
	var plants: Array = []
	var pid := 1
	for s in specs:
		plants.append({
			"id": pid,
			"form": s[1],
			"leaf_profile": s[0],
			"east_m": float(s[2]),
			"north_m": float(s[3]),
			"height_m": float(s[4]),
			"structural_mol_c": float(s[5]),
			"reserve_mol_c": float(s[6]),
			"rooting_depth_m": _rooting_depth_for(str(s[1]), 1.2),
		})
		pid += 1
	_add_sward_grass(plants, pid, 24.0, 24.0, 3.6, cols, rows, cell_m, [], buildings, true, 1.2, 34)
	return build_scenario_bytes({
		"name": "Residential Botanical Garden",
		"biome_id": "mata_atlantica",
		"columns": cols,
		"rows": rows,
		"cell_m": cell_m,
		"soil_texture": "loam",
		"soil_depth_m": 1.2,
		"initial_wetness": 0.78,
		"fertility": "high",
		"vertex_up_m": verts,
		"enable_runoff": true,
		"buildings": buildings,
		"roof_routing": {
			"model": "roof-rain-routing",
			"provenance": "House roof gutter drained into central native rain-garden bed.",
			"roofs": [{
				"building_index": 0,
				"outlet": {"kind": "soil", "area": {"west_m": 10.0, "east_m": 14.0, "south_m": 10.0, "north_m": 14.0}},
			}],
		},
		"custom_profiles": profiles,
		"custom_plants": plants,
		"start_year": 2024,
	})

static func _build_urban_plaza_bytes() -> PackedByteArray:
	# 60 × 60 m (0.36 ha) urban avenue & public plaza with 3 perimeter blocks and
	# heterogeneous soil (compacted paved sidewalks vs deep permeable street-tree pits).
	var cols := 15
	var rows := 15
	var cell_m := 4.0
	var n := cols * rows
	var buildings := [
		{"min_enu_m": [2.0, 44.0, 0.0], "max_enu_m": [24.0, 58.0, 14.0]},
		{"min_enu_m": [36.0, 44.0, 0.0], "max_enu_m": [58.0, 58.0, 10.0]},
		{"min_enu_m": [2.0, 4.0, 0.0], "max_enu_m": [16.0, 28.0, 7.0]},
	]
	var cap_arr: Array = []
	var wat_arr: Array = []
	cap_arr.resize(n)
	wat_arr.resize(n)
	for r in rows:
		for c in cols:
			var i := r * cols + c
			var east_m := (float(c) + 0.5) * cell_m
			var north_m := (float(r) + 0.5) * cell_m
			# Permeable avenue tree pits & central green plaza vs compacted paved corridors.
			var in_plaza := east_m >= 22.0 and east_m <= 50.0 and north_m >= 10.0 and north_m <= 36.0
			var in_avenue_strip := (east_m >= 24.0 and east_m <= 36.0)
			var cap := 0.088 if (in_plaza or in_avenue_strip) else 0.024
			cap_arr[i] = cap
			wat_arr[i] = snappedf(cap * 0.72, 0.0005)
	var profiles := [
		_make_profile(1, "Platanus × acerifolia", "tree", 15.5, 0.041, 1.0, "EcoSim Species Library · Urban street plane tree"),
		_make_profile(2, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Avenue flowering ipê"),
		_make_profile(3, "Tipuana tipu", "tree", 16.0, 0.042, 1.05, "EcoSim Species Library · Broad-canopy urban shade tree"),
		_make_profile(4, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.90, "EcoSim Species Library · Plaza border shrub"),
	]
	var specs := [
		# Street-tree avenue along East=26 m and East=34 m
		[1, "tree", 25.5, 10.0, 6.2, 8.5, 0.90],
		[1, "tree", 25.5, 22.0, 6.8, 9.5, 1.00],
		[1, "tree", 25.5, 34.0, 6.4, 8.8, 0.92],
		[1, "tree", 25.5, 46.0, 5.8, 7.6, 0.80],
		[2, "tree", 34.5, 10.0, 5.2, 6.4, 0.70],
		[2, "tree", 34.5, 22.0, 5.6, 7.0, 0.76],
		[2, "tree", 34.5, 34.0, 5.4, 6.8, 0.72],
		[2, "tree", 34.5, 46.0, 5.0, 6.0, 0.65],
		# Plaza shade cluster
		[3, "tree", 44.0, 16.0, 7.2, 11.0, 1.20],
		[3, "tree", 48.0, 28.0, 6.9, 10.2, 1.10],
		[2, "tree", 42.0, 32.0, 5.1, 6.2, 0.68],
		[4, "shrub", 40.0, 12.0, 1.4, 1.2, 0.17],
		[4, "shrub", 52.0, 20.0, 1.3, 1.1, 0.16],
		[4, "shrub", 46.0, 36.0, 1.35, 1.15, 0.16],
	]
	var plants: Array = []
	var pid := 1
	for s in specs:
		plants.append({
			"id": pid,
			"form": s[1],
			"leaf_profile": s[0],
			"east_m": float(s[2]),
			"north_m": float(s[3]),
			"height_m": float(s[4]),
			"structural_mol_c": float(s[5]),
			"reserve_mol_c": float(s[6]),
			"rooting_depth_m": _rooting_depth_for(str(s[1]), 1.4),
		})
		pid += 1
	# Pocket turf only in the central green plaza.
	for gy in [14.0, 20.0, 26.0, 32.0]:
		for gx in [38.0, 44.0, 50.0]:
			plants.append({
				"id": pid, "form": "grass", "east_m": gx, "north_m": gy,
				"height_m": 0.14, "structural_mol_c": 0.78, "reserve_mol_c": 0.12,
				"rooting_depth_m": 0.30,
			})
			pid += 1
	return build_scenario_bytes({
		"name": "Urban Avenue & Public Plaza",
		"biome_id": "mata_atlantica",
		"columns": cols,
		"rows": rows,
		"cell_m": cell_m,
		"soil_texture": "sandy_loam",
		"soil_depth_m": 1.4,
		"initial_wetness": 0.72,
		"fertility": "medium",
		"custom_capacity_m": cap_arr,
		"custom_initial_water_m": wat_arr,
		"buildings": buildings,
		"custom_profiles": profiles,
		"custom_plants": plants,
		"start_year": 2024,
	})

static func _build_amazonia_agroforestry_bytes() -> PackedByteArray:
	# 120 × 120 m (1.44 ha) equatorial agroforestry alley-cropping field on gentle contoured slope.
	var cols := 20
	var rows := 20
	var cell_m := 6.0
	var verts := build_terrain_vertices("valley_swale", cols, rows, cell_m, 4.2)
	var profiles := [
		_make_profile(1, "Bertholletia excelsa", "tree", 14.0, 0.040, 0.90, "EcoSim Species Library · Amazon Brazil nut emergent"),
		_make_profile(2, "Euterpe oleracea", "palm", 13.0, 0.038, 0.80, "EcoSim Species Library · Swale-adapted açaí palm"),
		_make_profile(3, "Ceiba pentandra", "tree", 20.0, 0.044, 1.20, "EcoSim Species Library · Emergent shade canopy sumaúma"),
		_make_profile(4, "Cedrela odorata", "tree", 15.5, 0.040, 0.95, "EcoSim Species Library · Agroforestry cedar timber"),
		_make_profile(5, "Theobroma cacao", "shrub", 9.5, 0.042, 0.65, "EcoSim Species Library · Shade-tolerant understory cacao"),
	]
	var plants: Array = []
	var pid := 1
	# Structured alley rows across 120 × 120 m: canopy rows + cacao understory + wet-swale açaí corridor.
	for row_idx in 4:
		var north_m := 18.0 + float(row_idx) * 28.0
		for col_idx in 5:
			var east_m := 14.0 + float(col_idx) * 23.0
			var near_swale := absf(east_m - 62.0) < 16.0
			var prof_id := 2 if near_swale else (1 if (row_idx + col_idx) % 3 == 0 else (3 if (row_idx + col_idx) % 3 == 1 else 4))
			var form := "palm" if prof_id == 2 else "tree"
			var h := 4.8 if prof_id == 3 else (4.1 if prof_id == 1 else (3.6 if prof_id == 2 else 3.8))
			plants.append({
				"id": pid, "form": form, "leaf_profile": prof_id,
				"east_m": snappedf(east_m, 0.1), "north_m": snappedf(north_m, 0.1),
				"height_m": h, "structural_mol_c": h * 1.15, "reserve_mol_c": h * 0.14,
				"rooting_depth_m": _rooting_depth_for(form, 1.8),
			})
			pid += 1
			# Understory cacao planted inside the shaded alleys between canopy rows.
			if row_idx < 3:
				plants.append({
					"id": pid, "form": "shrub", "leaf_profile": 5,
					"east_m": snappedf(east_m + 5.0, 0.1), "north_m": snappedf(north_m + 14.0, 0.1),
					"height_m": 1.65, "structural_mol_c": 1.45, "reserve_mol_c": 0.20,
					"rooting_depth_m": 0.75,
				})
				pid += 1
	return build_scenario_bytes({
		"name": "Amazônia Agroforestry Field",
		"biome_id": "amazonia",
		"columns": cols,
		"rows": rows,
		"cell_m": cell_m,
		"soil_texture": "clay_loam",
		"soil_depth_m": 1.8,
		"initial_wetness": 0.84,
		"fertility": "medium",
		"vertex_up_m": verts,
		"enable_runoff": true,
		"custom_profiles": profiles,
		"custom_plants": plants,
		"start_year": 2024,
	})

static func _build_mata_atlantica_watershed_bytes() -> PackedByteArray:
	# 200 × 200 m (4.0 ha) irregular coordinate-polygon restoration parcel with 12 m valley runoff!
	var cols := 20
	var rows := 20
	var cell_m := 10.0
	var poly := PackedVector2Array([
		Vector2(30.0, 18.0),
		Vector2(148.0, 22.0),
		Vector2(186.0, 82.0),
		Vector2(174.0, 168.0),
		Vector2(102.0, 188.0),
		Vector2(24.0, 152.0),
		Vector2(14.0, 74.0),
	])
	var active_rows_ns: Array = []
	for r_ns in rows:
		var r := rows - 1 - r_ns
		var cy := (float(r) + 0.5) * cell_m
		var row_vals: Array = []
		for c in cols:
			var cx := (float(c) + 0.5) * cell_m
			row_vals.append(1 if Geometry2D.is_point_in_polygon(Vector2(cx, cy), poly) else 0)
		active_rows_ns.append(row_vals)
	var verts := build_terrain_vertices("valley_swale", cols, rows, cell_m, 12.0)
	var profiles := [
		_make_profile(1, "Trema micrantha", "tree", 22.0, 0.045, 1.30, "EcoSim Species Library · Fast-canopy pioneer"),
		_make_profile(2, "Inga vera", "tree", 16.5, 0.042, 1.00, "EcoSim Species Library · Riparian N-fixing tree"),
		_make_profile(3, "Schinus terebinthifolia", "shrub", 15.0, 0.040, 0.90, "EcoSim Species Library · Bird-dispersed pioneer shrub"),
		_make_profile(4, "Handroanthus chrysotrichus", "tree", 14.5, 0.038, 0.95, "EcoSim Species Library · Secondary Ipê-amarelo"),
		_make_profile(5, "Araucaria angustifolia", "tree", 11.5, 0.035, 0.75, "EcoSim Species Library · Upland emergent Araucária"),
	]
	var plants: Array = []
	var pid := 1
	# Anderson restoration nuclei: riparian Inga along central valley (x~100 m), Araucaria on high flanks, Trema/Schinus pioneers.
	var nuclei := [
		[104.0, 48.0, 2, "tree", 3.4], [108.0, 82.0, 2, "tree", 3.8], [98.0, 118.0, 2, "tree", 3.6], [102.0, 154.0, 2, "tree", 3.2],
		[48.0, 56.0, 5, "tree", 4.2], [44.0, 114.0, 5, "tree", 4.5], [156.0, 64.0, 5, "tree", 4.0], [154.0, 128.0, 5, "tree", 4.4],
		[74.0, 68.0, 1, "tree", 3.6], [132.0, 74.0, 1, "tree", 3.5], [76.0, 134.0, 1, "tree", 3.8], [134.0, 142.0, 1, "tree", 3.4],
		[66.0, 96.0, 4, "tree", 3.1], [136.0, 106.0, 4, "tree", 3.3], [92.0, 166.0, 4, "tree", 2.9], [118.0, 42.0, 4, "tree", 3.0],
		[58.0, 44.0, 3, "shrub", 1.5], [86.0, 88.0, 3, "shrub", 1.4], [122.0, 92.0, 3, "shrub", 1.6], [148.0, 96.0, 3, "shrub", 1.4],
		[60.0, 144.0, 3, "shrub", 1.5], [126.0, 160.0, 3, "shrub", 1.4],
	]
	for n_spec in nuclei:
		var px := float(n_spec[0])
		var py := float(n_spec[1])
		if not _cell_is_active(px, py, cols, rows, cell_m, active_rows_ns):
			continue
		var h := float(n_spec[4])
		plants.append({
			"id": pid, "form": n_spec[3], "leaf_profile": n_spec[2],
			"east_m": px, "north_m": py, "height_m": h,
			"structural_mol_c": snappedf(h * 1.1, 0.1), "reserve_mol_c": snappedf(h * 0.13, 0.05),
			"rooting_depth_m": _rooting_depth_for(str(n_spec[3]), 2.0),
		})
		pid += 1
	return build_scenario_bytes({
		"name": "Mata Atlântica Watershed Parcel",
		"biome_id": "mata_atlantica",
		"columns": cols,
		"rows": rows,
		"cell_m": cell_m,
		"soil_texture": "clay_loam",
		"soil_depth_m": 2.0,
		"initial_wetness": 0.78,
		"fertility": "medium",
		"vertex_up_m": verts,
		"enable_runoff": true,
		"active_rows_north_to_south": active_rows_ns,
		"custom_profiles": profiles,
		"custom_plants": plants,
		"start_year": 2024,
	})

static func find_example_site(site_id: String) -> Dictionary:
	for site in EXAMPLE_SITES:
		if str(site.get("id", "")) == site_id:
			return site
	return {}

static func _format_area_ha(area_m2: float) -> String:
	var ha := area_m2 / 10000.0
	if ha >= 100.0:
		var whole := int(round(ha))
		var s := str(whole)
		var out := ""
		var rem := s.length() % 3
		for i in s.length():
			if i > 0 and (i - rem) % 3 == 0:
				out += ","
			out += s[i]
		return "%s ha" % out
	if ha >= 1.0:
		return "%.1f ha" % ha
	if ha >= 0.01:
		return "%.2f ha" % ha
	return "%d m²" % int(round(area_m2))

static func describe_layout(layout: Dictionary, example_id := "") -> Dictionary:
	if not example_id.is_empty():
		var site := find_example_site(example_id)
		if not site.is_empty():
			return {
				"scale": str(site.get("scale", "")),
				"subtitle": "%s · %s" % [str(site.get("biome", "")), str(site.get("subtitle", ""))],
				"description": str(site.get("description", "")),
				"mode": "Landscape" if bool(layout.get("has_cohort_landscape", false)) else "Site",
			}
	if layout.is_empty():
		return {}
	var is_ls := bool(layout.get("has_cohort_landscape", false))
	var cols: int = int(layout.get("landscape_columns", layout.get("columns", 0))) if is_ls else int(layout.get("columns", 0))
	var rows: int = int(layout.get("landscape_rows", layout.get("rows", 0))) if is_ls else int(layout.get("rows", 0))
	var cell_m: float = float(layout.get("landscape_cell_m", layout.get("cell_m", 0.0))) if is_ls else float(layout.get("cell_m", 0.0))
	var mask: PackedByteArray = layout.get("active_cell_mask", PackedByteArray())
	var active_cells := cols * rows
	if not mask.is_empty():
		active_cells = 0
		for b in mask:
			if b != 0:
				active_cells += 1
	var area_m2 := float(active_cells) * cell_m * cell_m
	var w_m := float(cols) * cell_m
	var h_m := float(rows) * cell_m
	var dim_str := ""
	if w_m >= 1000.0 or h_m >= 1000.0:
		dim_str = "%.1f × %.1f km" % [w_m / 1000.0, h_m / 1000.0]
	else:
		dim_str = "%d × %d m" % [int(round(w_m)), int(round(h_m))]
	var parts: Array = [dim_str]
	if is_ls:
		parts.append("%d forest cells" % active_cells)
	else:
		var layer_bottoms: PackedFloat64Array = layout.get("layer_bottoms_m", PackedFloat64Array())
		if layer_bottoms.size() > 1:
			parts.append("%d soil layers" % layer_bottoms.size())
		var bldgs: Variant = layout.get("buildings", [])
		if typeof(bldgs) == TYPE_ARRAY and (bldgs as Array).size() > 0:
			var nb := (bldgs as Array).size()
			parts.append("%d %s" % [nb, "building" if nb == 1 else "buildings"])
		if not mask.is_empty() and active_cells < cols * rows:
			parts.append("polygon parcel")
	var mode_label := "Forest" if is_ls else "Site"
	return {
		"scale": "%s · %s" % [mode_label, _format_area_ha(area_m2)],
		"subtitle": " · ".join(parts),
		"description": "",
		"mode": "Landscape" if is_ls else "Site",
	}

static func _write_recent(entries: Array) -> void:
	var f := FileAccess.open(RECENT_PATH, FileAccess.WRITE)
	if f != null:
		f.store_string(JSON.stringify(entries, "  "))

static func load_recent() -> Array:
	if not FileAccess.file_exists(RECENT_PATH):
		return []
	var f := FileAccess.open(RECENT_PATH, FileAccess.READ)
	if f == null:
		return []
	var parsed: Variant = JSON.parse_string(f.get_as_text())
	if typeof(parsed) != TYPE_ARRAY:
		return []
	var cleaned: Array = []
	var seen: Dictionary = {}
	for raw_item in parsed:
		if typeof(raw_item) != TYPE_DICTIONARY:
			continue
		var item: Dictionary = raw_item
		var kind := str(item.get("kind", "json"))
		if kind == "template":
			var preset_id := str(item.get("preset", ""))
			var site := find_example_site(preset_id)
			if site.is_empty():
				continue
			var key := "template:" + preset_id
			if seen.has(key):
				continue
			seen[key] = true
			var entry := item.duplicate()
			entry["key"] = key
			entry["path"] = ""
			entry["preset"] = preset_id
			if str(entry.get("label", "")).is_empty():
				entry["label"] = str(site.get("title", preset_id))
			if str(entry.get("scale", "")).is_empty():
				entry["scale"] = str(site.get("scale", ""))
			if str(entry.get("subtitle", "")).is_empty():
				entry["subtitle"] = "%s · %s" % [str(site.get("biome", "")), str(site.get("subtitle", ""))]
			if str(entry.get("description", "")).is_empty():
				entry["description"] = str(site.get("description", ""))
			cleaned.append(entry)
		else:
			var p := str(item.get("path", ""))
			if p.is_empty() or not FileAccess.file_exists(p) or seen.has(p):
				continue
			seen[p] = true
			var entry := item.duplicate()
			entry["key"] = p
			cleaned.append(entry)
	return cleaned

static func record_recent(path: String, label: String, kind := "json", meta: Dictionary = {}) -> void:
	if path.is_empty():
		return
	var current := load_recent()
	var entry := {
		"key": path,
		"path": path,
		"preset": "",
		"label": label if not label.is_empty() else path.get_file(),
		"kind": kind,
		"scale": str(meta.get("scale", "")),
		"subtitle": str(meta.get("subtitle", "")),
		"description": str(meta.get("description", "")),
		"mode": str(meta.get("mode", "")),
		"opened_at": int(Time.get_unix_time_from_system()),
	}
	var updated: Array = [entry]
	for raw_item in current:
		var item: Dictionary = raw_item
		if str(item.get("key", item.get("path", ""))) != path and updated.size() < MAX_RECENT:
			updated.append(item)
	_write_recent(updated)

static func record_recent_template(site_id: String, label := "", meta: Dictionary = {}) -> void:
	var site := find_example_site(site_id)
	if site.is_empty():
		return
	var key := "template:" + site_id
	var current := load_recent()
	var title := label if not label.is_empty() else str(site.get("title", site_id))
	var entry := {
		"key": key,
		"path": "",
		"preset": site_id,
		"label": title,
		"kind": "template",
		"scale": str(meta.get("scale", site.get("scale", ""))),
		"subtitle": str(meta.get("subtitle", "%s · %s" % [str(site.get("biome", "")), str(site.get("subtitle", ""))])),
		"description": str(meta.get("description", site.get("description", ""))),
		"mode": str(meta.get("mode", "Landscape" if site_id == "forest_reserve_landscape" else "Site")),
		"opened_at": int(Time.get_unix_time_from_system()),
	}
	var updated: Array = [entry]
	for raw_item in current:
		var item: Dictionary = raw_item
		if str(item.get("key", item.get("path", ""))) != key and updated.size() < MAX_RECENT:
			updated.append(item)
	_write_recent(updated)

static func remove_recent(key: String) -> void:
	if key.is_empty():
		return
	var updated: Array = []
	for raw_item in load_recent():
		var item: Dictionary = raw_item
		if str(item.get("key", item.get("path", ""))) != key:
			updated.append(item)
	_write_recent(updated)

static func clear_recent() -> void:
	_write_recent([])
