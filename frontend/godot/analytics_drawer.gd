extends PanelContainer
## Live Multi-Branch Time-Series Analytics & Comparison Drawer.
## Automatically records trajectories across Baseline and ALL active parallel branches
## using matching Timeline Studio lane colors, renders vector comparison charts,
## and builds CSV / Planting BOM reports for export.

signal close_requested
signal export_csv_requested
signal export_report_requested

const EditorTheme = preload("res://editor_theme.gd")

class ChartCanvas extends Control:
	# Array of { "id": String, "name": String, "color": Color, "dashed": bool, "pts": Array[Vector2] }
	var series_list: Array = []
	var x_start_label := ""
	var x_end_label := ""
	var cur_x_norm := -1.0

	func _init() -> void:
		custom_minimum_size = Vector2(440, 128)
		size_flags_horizontal = Control.SIZE_EXPAND_FILL
		size_flags_vertical = Control.SIZE_EXPAND_FILL

	func _draw() -> void:
		var rect := Rect2(Vector2.ZERO, size)
		draw_rect(rect, Color(0.06, 0.09, 0.08, 0.55), true)
		var pad_l := 54.0
		var pad_r := 12.0
		var pad_t := 10.0
		var pad_b := 20.0
		var plot_w := maxf(10.0, size.x - pad_l - pad_r)
		var plot_h := maxf(10.0, size.y - pad_t - pad_b)
		var font := ThemeDB.fallback_font
		var fsize := 10

		var any_pts := false
		var lo := INF
		var hi := -INF
		for s_raw in series_list:
			var s: Dictionary = s_raw
			for pt: Vector2 in s.pts:
				any_pts = true
				lo = minf(lo, pt.y)
				hi = maxf(hi, pt.y)
		if not any_pts:
			draw_string(font, Vector2(pad_l + 12.0, pad_t + plot_h * 0.52), "Step or play the simulation to populate time-series curves.", HORIZONTAL_ALIGNMENT_LEFT, -1, 11, EditorTheme.TEXT_MUTED)
			return
		if absf(hi - lo) < 1e-6:
			lo = maxf(0.0, lo * 0.85)
			hi = maxf(lo + 1.0, hi * 1.15)
		else:
			var pad_y := (hi - lo) * 0.08
			lo = maxf(0.0, lo - pad_y)
			hi = hi + pad_y

		for k in 4:
			var frac := float(k) / 3.0
			var y := pad_t + plot_h * (1.0 - frac)
			var val := lerpf(lo, hi, frac)
			draw_line(Vector2(pad_l, y), Vector2(pad_l + plot_w, y), Color(0.75, 0.86, 0.78, 0.12), 1.0)
			var lbl := "%.1f" % val if absf(hi) < 100.0 else "%.0f" % val
			draw_string(font, Vector2(4.0, y + 3.5), lbl, HORIZONTAL_ALIGNMENT_RIGHT, pad_l - 8.0, fsize, EditorTheme.TEXT_SUBTLE)

		if not x_start_label.is_empty():
			draw_string(font, Vector2(pad_l, size.y - 5.0), x_start_label, HORIZONTAL_ALIGNMENT_LEFT, 120.0, fsize, EditorTheme.TEXT_SUBTLE)
		if not x_end_label.is_empty():
			draw_string(font, Vector2(pad_l + plot_w - 110.0, size.y - 5.0), x_end_label, HORIZONTAL_ALIGNMENT_RIGHT, 110.0, fsize, EditorTheme.TEXT_SUBTLE)
		if cur_x_norm >= 0.0 and cur_x_norm <= 1.0:
			var cx := pad_l + cur_x_norm * plot_w
			draw_line(Vector2(cx, pad_t), Vector2(cx, pad_t + plot_h), Color(0.85, 0.94, 0.88, 0.28), 1.0)

		var map_pt := func(pt: Vector2) -> Vector2:
			var x := pad_l + clampf(pt.x, 0.0, 1.0) * plot_w
			var y := pad_t + plot_h * (1.0 - clampf((pt.y - lo) / maxf(hi - lo, 1e-9), 0.0, 1.0))
			return Vector2(x, y)

		for s_raw in series_list:
			var s: Dictionary = s_raw
			_draw_series(s.pts, map_pt, s.color, bool(s.dashed))

	func _draw_series(pts: Array, map_pt: Callable, col: Color, dashed: bool) -> void:
		if pts.is_empty():
			return
		var mapped := PackedVector2Array()
		for pt: Vector2 in pts:
			mapped.append(map_pt.call(pt))
		if mapped.size() == 1:
			draw_circle(mapped[0], 3.5, col)
			return
		if dashed:
			for i in mapped.size() - 1:
				draw_dashed_line(mapped[i], mapped[i + 1], col, 2.0, 5.0)
		else:
			draw_polyline(mapped, col, 2.2, true)
		for p in mapped:
			draw_circle(p, 2.4, col)

var is_landscape := false
var active_metric := "carbon"
var series_data: Dictionary = {} # branch_id -> { at_int: sample_dict }
var branch_meta: Dictionary = {} # branch_id -> { "name": String, "color_idx": int, "is_baseline": bool }
var active_branch_id := "baseline"
var last_at := 0
var metric_buttons: Dictionary = {}
var tab_row := HBoxContainer.new()
var delta_label := Label.new()
var legend_label := Label.new()
var canvas := ChartCanvas.new()

func _init() -> void:
	add_theme_stylebox_override("panel", EditorTheme.elevated_surface())
	custom_minimum_size = Vector2(560, 224)
	clip_contents = true
	mouse_filter = Control.MOUSE_FILTER_STOP
	hide()

	var root_col := VBoxContainer.new()
	root_col.add_theme_constant_override("separation", 6)
	add_child(root_col)

	var header := HBoxContainer.new()
	header.add_theme_constant_override("separation", 6)
	root_col.add_child(header)

	var title := Label.new()
	title.text = "ANALYTICS & COMPARISON"
	title.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	title.add_theme_color_override("font_color", EditorTheme.ACCENT)
	header.add_child(title)

	tab_row.add_theme_constant_override("separation", 3)
	tab_row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	header.add_child(tab_row)

	var csv_btn := Button.new()
	csv_btn.focus_mode = Control.FOCUS_NONE
	csv_btn.text = "CSV"
	csv_btn.tooltip_text = "Export recorded multi-branch time-series data as CSV"
	EditorTheme.style_button(csv_btn, "chip")
	csv_btn.pressed.connect(func(): export_csv_requested.emit())
	header.add_child(csv_btn)

	var bom_btn := Button.new()
	bom_btn.focus_mode = Control.FOCUS_NONE
	bom_btn.text = "Report / BOM"
	bom_btn.tooltip_text = "Export site summary, Planting Bill of Materials, and carbon/water KPIs"
	EditorTheme.style_button(bom_btn, "chip")
	bom_btn.pressed.connect(func(): export_report_requested.emit())
	header.add_child(bom_btn)

	var close_btn := Button.new()
	close_btn.focus_mode = Control.FOCUS_NONE
	close_btn.text = "×"
	close_btn.tooltip_text = "Close Analytics drawer (G / Esc)"
	EditorTheme.style_button(close_btn, "ghost")
	close_btn.pressed.connect(func(): close_requested.emit())
	header.add_child(close_btn)

	var meta_row := HBoxContainer.new()
	meta_row.add_theme_constant_override("separation", 10)
	root_col.add_child(meta_row)

	delta_label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	delta_label.custom_minimum_size.x = 10
	delta_label.clip_text = true
	delta_label.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	delta_label.add_theme_font_size_override("font_size", EditorTheme.FONT_META)
	delta_label.add_theme_color_override("font_color", EditorTheme.TEXT_PRIMARY)
	EditorTheme.apply_tnum(delta_label)
	meta_row.add_child(delta_label)

	legend_label.add_theme_font_size_override("font_size", EditorTheme.FONT_CAPTION)
	legend_label.add_theme_color_override("font_color", EditorTheme.TEXT_MUTED)
	legend_label.text = "--- Baseline"
	meta_row.add_child(legend_label)

	root_col.add_child(canvas)
	_rebuild_tabs()

func reset_for_layout(layout: Dictionary) -> void:
	is_landscape = bool(layout.get("has_cohort_landscape", false))
	series_data = {"baseline": {}}
	branch_meta = {"baseline": {"name": "Baseline", "color_idx": 0, "is_baseline": true}}
	active_branch_id = "baseline"
	last_at = int(layout.get("start", 0))
	active_metric = "carbon"
	_rebuild_tabs()
	_refresh_chart()

func _rebuild_tabs() -> void:
	for c in tab_row.get_children():
		tab_row.remove_child(c)
		c.queue_free()
	metric_buttons.clear()
	var specs := (
		[
			["carbon", "Biomass (Mg C/ha)"],
			["water", "Soil Water (mm)"],
			["fuel", "Fire Fuel (Mg/ha)"],
			["stems", "Stems (k)"],
		]
		if is_landscape
		else [
			["carbon", "Carbon (kg CO₂e)"],
			["water", "Soil Water (mm)"],
			["cover", "Turf & Canopy (%)"],
			["stems", "Plants & Recruits"],
		]
	)
	for sp in specs:
		var b := Button.new()
		b.focus_mode = Control.FOCUS_NONE
		b.text = sp[1]
		b.toggle_mode = true
		EditorTheme.style_button(b, "pill")
		var m_id: String = sp[0]
		b.set_pressed_no_signal(m_id == active_metric)
		b.pressed.connect(func():
			active_metric = m_id
			for k in metric_buttons:
				metric_buttons[k].set_pressed_no_signal(k == active_metric)
			_refresh_chart()
		)
		tab_row.add_child(b)
		metric_buttons[m_id] = b

func record_branches_snapshot(state_dict: Dictionary) -> void:
	if state_dict.is_empty():
		return
	var raw_branches: Array = state_dict.get("branches", [])
	var live_ids: Dictionary = {}
	for raw_b in raw_branches:
		var b: Dictionary = raw_b
		var bid := str(b.get("id", ""))
		if bid.is_empty():
			continue
		live_ids[bid] = true
		branch_meta[bid] = {
			"name": str(b.get("name", bid)),
			"color_idx": int(b.get("color_idx", 0)),
			"is_baseline": bool(b.get("is_baseline", bid == "baseline")),
		}
		if not series_data.has(bid):
			series_data[bid] = {}
		var kpi: Dictionary = b.get("kpi", {})
		var kat := int(kpi.get("at", 0))
		if kat > 0 and not (series_data[bid] as Dictionary).has(kat):
			if is_landscape:
				(series_data[bid] as Dictionary)[kat] = {
					"at": kat,
					"carbon": float(kpi.get("landscape_biomass_mg_c_ha", 0.0)),
					"water": float(kpi.get("soil_water_mm", 0.0)),
					"fuel": float(kpi.get("landscape_fuel_mg_ha", 0.0)),
					"stems": float(int(kpi.get("landscape_stems", 0))) / 1000.0,
					"recruits": 0,
					"turf_pct": 0.0,
					"mulch_pct": 0.0,
				}
			else:
				(series_data[bid] as Dictionary)[kat] = {
					"at": kat,
					"carbon": float(kpi.get("carbon_kg_co2e", 0.0)),
					"water": float(kpi.get("soil_water_mm", 0.0)),
					"cover": float(kpi.get("groundcover_pct", 0.0)),
					"stems": float(int(kpi.get("plant_count", 0))),
					"recruits": 0,
					"turf_pct": float(kpi.get("groundcover_pct", 0.0)),
					"mulch_pct": 0.0,
					"canopy_pct": 0.0,
				}
	# Prune deleted branches from chart series cleanly
	for existing_id in series_data.keys():
		if not live_ids.has(existing_id):
			series_data.erase(existing_id)
			branch_meta.erase(existing_id)
	active_branch_id = str(state_dict.get("active_id", active_branch_id))
	if visible:
		_refresh_chart()

func record_frame(frame: Dictionary, layout: Dictionary) -> void:
	if frame.is_empty():
		return
	var bid := str(frame.get("branch_id", "managed" if bool(frame.get("managed", false)) else "baseline"))
	var bname := str(frame.get("branch_name", "Baseline" if bid == "baseline" else bid))
	var cidx := int(frame.get("branch_color_idx", 0 if bid == "baseline" else 1))
	active_branch_id = bid
	branch_meta[bid] = {
		"name": bname,
		"color_idx": cidx,
		"is_baseline": (bid == "baseline"),
	}
	if not series_data.has(bid):
		series_data[bid] = {}
	var at_s := int(frame.get("at", 0))
	last_at = at_s
	var sample := _extract_sample(frame, layout)
	(series_data[bid] as Dictionary)[at_s] = sample
	if visible:
		_refresh_chart()

func _extract_sample(frame: Dictionary, layout: Dictionary) -> Dictionary:
	if is_landscape:
		var cols := int(layout.get("landscape_columns", 1))
		var rows := int(layout.get("landscape_rows", 1))
		var cell_m := float(layout.get("landscape_cell_m", 100.0))
		var total_ha := maxf(float(cols * rows) * cell_m * cell_m / 10000.0, 0.01)
		var lt: Dictionary = frame.get("landscape_totals", {})
		var live_c := float(lt.get("total_live_c", 0.0))
		var lit_c := float(lt.get("total_litter_c", 0.0))
		var dw_c := float(lt.get("total_dead_wood_c", 0.0))
		var mg_c_ha := live_c * 12.011e-6 / total_ha
		var fuel_mg_ha := (lit_c + dw_c) * 12.011e-6 / total_ha
		var sw_arr: PackedFloat64Array = frame.get("landscape_soil_water_m", PackedFloat64Array())
		var sw_mm := 0.0
		if not sw_arr.is_empty():
			for v in sw_arr:
				sw_mm += float(v)
			sw_mm = sw_mm / float(sw_arr.size()) * 1000.0
		var stems_k := float(int(lt.get("total_stems", 0))) / 1000.0
		return {
			"at": int(frame.get("at", 0)),
			"carbon": mg_c_ha,
			"water": sw_mm,
			"fuel": fuel_mg_ha,
			"stems": stems_k,
			"recruits": int(lt.get("total_seedlings", 0)),
			"turf_pct": 0.0,
			"mulch_pct": 0.0,
		}
	var cols_s := int(layout.get("columns", 1))
	var rows_s := int(layout.get("rows", 1))
	var cell_ms := float(layout.get("cell_m", 1.0))
	var site_area := maxf(float(cols_s * rows_s) * cell_ms * cell_ms, 1.0)
	var plants: Array = frame.get("plants", [])
	var live_mol := 0.0
	var crown_area := 0.0
	var stems_total := 0
	for p: Dictionary in plants:
		live_mol += float(p.get("structural", 0.0)) + float(p.get("reserve", 0.0))
		stems_total += int(p.get("stems", 1))
		if p.has("organs") and float(p.organs.get("crown_area_m2", 0.0)) > 0.0:
			crown_area += float(p.organs.crown_area_m2)
		else:
			crown_area += float(p.get("area_m2", 0.0)) * 0.5
	var gc_bio := float(frame.get("groundcover_biomass_mol_c", 0.0))
	live_mol += gc_bio
	var co2e_kg := live_mol * 0.04401
	var w_arr: PackedFloat64Array = frame.get("water_m", PackedFloat64Array())
	var w_mm := 0.0
	if not w_arr.is_empty():
		for v in w_arr:
			w_mm += float(v)
		w_mm = w_mm / float(w_arr.size()) * 1000.0
	var gc_cov: PackedFloat32Array = frame.get("groundcover_cover", PackedFloat32Array())
	var gc_mul: PackedFloat32Array = frame.get("groundcover_mulch", PackedFloat32Array())
	var turf_pct := 0.0
	if not gc_cov.is_empty():
		for v in gc_cov:
			turf_pct += float(v)
		turf_pct = turf_pct / float(gc_cov.size()) * 100.0
	var mulch_pct := 0.0
	if not gc_mul.is_empty():
		for v in gc_mul:
			mulch_pct += float(v)
		mulch_pct = mulch_pct / float(gc_mul.size()) * 100.0
	var canopy_pct := clampf(crown_area / site_area * 100.0, 0.0, 100.0)
	var cover_pct := clampf(maxf(canopy_pct, turf_pct), 0.0, 100.0)
	return {
		"at": int(frame.get("at", 0)),
		"carbon": co2e_kg,
		"water": w_mm,
		"cover": cover_pct,
		"stems": float(stems_total),
		"recruits": int(frame.get("recruited", 0)),
		"turf_pct": turf_pct,
		"mulch_pct": mulch_pct,
		"canopy_pct": canopy_pct,
	}

func _refresh_chart() -> void:
	var t_min := 9223372036854775807
	var t_max := -9223372036854775807
	for bid in series_data:
		var m: Dictionary = series_data[bid]
		for k in m:
			t_min = mini(t_min, int(k))
			t_max = maxi(t_max, int(k))
	if t_min > t_max:
		canvas.series_list = []
		delta_label.text = "No samples recorded yet — step or play forward to graph changes."
		legend_label.text = "--- Baseline"
		canvas.queue_redraw()
		return
	var span := float(maxi(1, t_max - t_min))
	var out_list: Array = []
	var legend_parts: Array[String] = []
	var ids: Array = series_data.keys()
	ids.sort_custom(func(a, b):
		if str(a) == "baseline":
			return true
		if str(b) == "baseline":
			return false
		return str(a) < str(b)
	)
	for raw_id in ids:
		var bid := str(raw_id)
		var m: Dictionary = series_data[bid]
		if m.is_empty():
			continue
		var meta: Dictionary = branch_meta.get(bid, {"name": bid, "color_idx": 0, "is_baseline": bid == "baseline"})
		var keys: Array = m.keys()
		keys.sort()
		var pts: Array = []
		for k in keys:
			var d: Dictionary = m[k]
			var xn := float(int(k) - t_min) / span if t_max > t_min else 0.5
			pts.append(Vector2(xn, float(d.get(active_metric, 0.0))))
		var is_base := bool(meta.get("is_baseline", false))
		out_list.append({
			"id": bid,
			"name": str(meta.get("name", bid)),
			"color": EditorTheme.branch_color(int(meta.get("color_idx", 0))),
			"dashed": is_base,
			"pts": pts,
		})
		if legend_parts.size() < 4:
			legend_parts.append(("--- " if is_base else "— ") + str(meta.get("name", bid)))
	if out_list.size() > 4:
		legend_parts.append("+%d" % (out_list.size() - 4))
	canvas.series_list = out_list
	canvas.x_start_label = Time.get_date_string_from_unix_time(t_min)
	canvas.x_end_label = Time.get_date_string_from_unix_time(t_max)
	canvas.cur_x_norm = clampf(float(last_at - t_min) / span, 0.0, 1.0) if t_max > t_min else 0.5
	legend_label.text = "   ".join(legend_parts)
	canvas.queue_redraw()

	var base_map: Dictionary = series_data.get("baseline", {})
	var compare_id := active_branch_id if active_branch_id != "baseline" and series_data.has(active_branch_id) else ""
	if compare_id.is_empty():
		for bid in ids:
			if str(bid) != "baseline" and not (series_data[bid] as Dictionary).is_empty():
				compare_id = str(bid)
				break
	var latest_b: Dictionary = _latest_sample(base_map)
	var latest_a: Dictionary = _latest_sample(series_data.get(compare_id, {})) if not compare_id.is_empty() else {}
	if not latest_b.is_empty() and not latest_a.is_empty():
		var dc := float(latest_a.carbon) - float(latest_b.carbon)
		var dw := float(latest_a.water) - float(latest_b.water)
		var ds := float(latest_a.stems) - float(latest_b.stems)
		var c_unit := "Mg C/ha" if is_landscape else "kg CO₂e"
		var s_unit := "k stems" if is_landscape else "stems"
		var aname := str((branch_meta.get(compare_id, {}) as Dictionary).get("name", "Branch"))
		delta_label.text = "%s vs Baseline · Carbon %+.1f %s · Water %+.1f mm · %+.1f %s" % [aname, dc, c_unit, dw, ds, s_unit]
	else:
		var cur: Dictionary = latest_a if not latest_a.is_empty() else latest_b
		if is_landscape:
			delta_label.text = "Biomass %.1f Mg C/ha · Soil Water %.0f mm · Fuel %.1f Mg/ha · %.1fk stems" % [
				float(cur.carbon), float(cur.water), float(cur.fuel), float(cur.stems),
			]
		else:
			delta_label.text = "Carbon %.1f kg CO₂e · Water %.1f mm · Turf %.0f%% · Mulch %.0f%% · Recruits %d" % [
				float(cur.carbon), float(cur.water), float(cur.turf_pct), float(cur.mulch_pct), int(cur.recruits),
			]

func _latest_sample(m: Dictionary) -> Dictionary:
	if m.is_empty():
		return {}
	if m.has(last_at):
		return m[last_at]
	var keys: Array = m.keys()
	keys.sort()
	return m[keys[-1]]

func build_csv() -> String:
	var lines := PackedStringArray()
	if is_landscape:
		lines.append("branch,utc_date,timestamp_s,biomass_mg_c_ha,soil_water_mm,fuel_mg_c_ha,stems_k,seedlings")
	else:
		lines.append("branch,utc_date,timestamp_s,carbon_kg_co2e,soil_water_mm,canopy_pct,turf_cover_pct,mulch_cover_pct,stems,naturally_recruited")
	var ids: Array = series_data.keys()
	ids.sort_custom(func(a, b):
		if str(a) == "baseline":
			return true
		if str(b) == "baseline":
			return false
		return str(a) < str(b)
	)
	for raw_id in ids:
		var bid := str(raw_id)
		var m: Dictionary = series_data[bid]
		var csv_branch := "baseline" if bid == "baseline" else ("managed" if ids.size() == 2 else bid)
		var keys: Array = m.keys()
		keys.sort()
		for k in keys:
			var d: Dictionary = m[k]
			var dt := Time.get_datetime_string_from_unix_time(int(k), true)
			if is_landscape:
				lines.append("%s,%s,%d,%.3f,%.2f,%.3f,%.3f,%d" % [
					csv_branch, dt, int(k), float(d.carbon), float(d.water), float(d.fuel), float(d.stems), int(d.recruits),
				])
			else:
				lines.append("%s,%s,%d,%.3f,%.2f,%.2f,%.2f,%.2f,%.0f,%d" % [
					csv_branch, dt, int(k), float(d.carbon), float(d.water), float(d.get("canopy_pct", 0.0)),
					float(d.turf_pct), float(d.mulch_pct), float(d.stems), int(d.recruits),
				])
	return "\n".join(lines) + "\n"

func build_bom_report(project_title: String, layout: Dictionary, frame: Dictionary) -> String:
	var out := PackedStringArray()
	out.append("# EcoSim Studio — Site & Planting Report")
	out.append("")
	out.append("- **Project:** %s" % project_title)
	out.append("- **Date (UTC):** %s" % Time.get_datetime_string_from_unix_time(int(frame.get("at", 0)), true))
	out.append("- **Branch:** %s" % str(frame.get("branch_name", "Alternative (Managed)" if bool(frame.get("managed", false)) else "Baseline")))
	out.append("- **State SHA-256:** `%s`" % str(frame.get("hash", "")).left(16))
	out.append("")
	if is_landscape:
		var cols := int(layout.get("landscape_columns", 0))
		var rows := int(layout.get("landscape_rows", 0))
		var cm := float(layout.get("landscape_cell_m", 100.0))
		var ha := float(cols * rows) * cm * cm / 10000.0
		var lt: Dictionary = frame.get("landscape_totals", {})
		out.append("## Landscape Summary")
		out.append("- **Extent:** %d × %d cells (%.0f m grid · %.0f ha)" % [cols, rows, cm, ha])
		out.append("- **Total Stems:** %d (Seedlings: %d)" % [int(lt.get("total_stems", 0)), int(lt.get("total_seedlings", 0))])
		out.append("- **Live Carbon:** %.1f Mg C/ha (%.1f t CO₂e/ha)" % [
			float(lt.get("total_live_c", 0.0)) * 12.011e-6 / maxf(ha, 0.01),
			float(lt.get("total_live_c", 0.0)) * 44.01e-6 / maxf(ha, 0.01),
		])
		out.append("")
		out.append("## Species Composition")
		out.append("| Taxon | Cohorts | Stems | Live Carbon (Mg C) |")
		out.append("|---|---:|---:|---:|")
		for sp: Dictionary in lt.get("species_summaries", []):
			out.append("| %s | %d | %d | %.1f |" % [
				str(sp.get("taxon", "")), int(sp.get("cohorts", 0)), int(sp.get("stems", 0)),
				float(sp.get("live_mol_c", 0.0)) * 12.011e-6,
			])
	else:
		var cols := int(layout.get("columns", 0))
		var rows := int(layout.get("rows", 0))
		var cm := float(layout.get("cell_m", 1.0))
		var area_m2 := float(cols * rows) * cm * cm
		var sample := _extract_sample(frame, layout)
		out.append("## Site KPIs")
		out.append("- **Site Area:** %.0f m² (%d × %d @ %.1f m)" % [area_m2, cols, rows, cm])
		out.append("- **Live Carbon Stored:** %.1f kg CO₂e" % float(sample.carbon))
		out.append("- **Mean Soil Water:** %.1f mm" % float(sample.water))
		out.append("- **Canopy Cover:** %.1f%% · **Clonal Turf Cover:** %.1f%% · **Surface Mulch:** %.1f%%" % [
			float(sample.get("canopy_pct", 0.0)), float(sample.turf_pct), float(sample.mulch_pct),
		])
		out.append("- **Natural Recruits:** %d · **Soil Seed Bank:** %d seeds" % [int(sample.recruits), int(frame.get("seed_count", 0))])
		out.append("")
		out.append("## Planting Bill of Materials (BOM)")
		var bom: Dictionary = {}
		var profiles: Dictionary = layout.get("leaf_profiles", {})
		var init_inv: Dictionary = layout.get("initial_inventory", {})
		for p: Dictionary in frame.get("plants", []):
			var form_name := str(p.get("form", "Plant"))
			var taxon := ""
			if p.has("planting_record") and p.planting_record is Dictionary:
				taxon = str(p.planting_record.get("taxon", ""))
			elif init_inv.has(p.id) and init_inv[p.id] is Dictionary:
				taxon = str(init_inv[p.id].get("taxon", ""))
			elif p.get("class_taxon") != null:
				taxon = str(p.class_taxon)
			elif p.get("seed_taxon") != null:
				taxon = str(p.seed_taxon)
			elif p.has("crown_survey") and p.crown_survey is Dictionary:
				taxon = str(p.crown_survey.get("taxon", ""))
			if taxon.is_empty():
				var lp: Variant = p.get("leaf_profile")
				if lp != null and profiles.has(lp) and profiles[lp] is Dictionary:
					taxon = str(profiles[lp].get("taxon", ""))
			var key := "%s (%s)" % [taxon, form_name] if not taxon.is_empty() else form_name
			if not bom.has(key):
				bom[key] = {"count": 0, "stems": 0, "max_h": 0.0}
			var rec: Dictionary = bom[key]
			rec.count = int(rec.count) + 1
			rec.stems = int(rec.stems) + int(p.get("stems", 1))
			rec.max_h = maxf(float(rec.max_h), float(p.get("height_m", 0.0)))
		out.append("| Species / Form | Individuals | Stems | Max Height (m) |")
		out.append("|---|---:|---:|---:|")
		var bkeys: Array = bom.keys()
		bkeys.sort()
		for k in bkeys:
			var r: Dictionary = bom[k]
			out.append("| %s | %d | %d | %.2f |" % [str(k), int(r.count), int(r.stems), float(r.max_h)])
	out.append("")
	return "\n".join(out)
