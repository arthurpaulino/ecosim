extends SceneTree
## Comprehensive headless verification of EcoSim Studio UX & engine integration:
## - Airy botanical theme & non-colliding chrome (Tools always visible, FOCUS_NONE)
## - Paused startup at native step, Step Back/Forward, pan_speed 7.5 (no stale override)
## - Unified Orbit camera (-90° North-up Plan, Orthographic lens, Compass Rose), Viewpoint persistence, layered Esc stack
## - Primary + extended overlays (PPFD, Under-Canopy Light, Residue N, Seeds) + Floating Overlay Legend
## - Plant/Ground/Structure inspection, 4 physiology meters, unified Prune (Foliage % + asymmetric Crown Shape)
## - Sightline JSON key fix (solid_blocked_fraction/plant_blocked_fraction), Structure targeting & occluders
## - Botanical Species Library live planting, recurring irrigation, Site Probe, Climate/Wind Rose, Interval Balance,
##   Plant Water Use, Branch Comparison Diff, Scheduled Event cancellation, and Scene Outliner search/dedup.

func _initialize() -> void:
	run_checks.call_deferred()

func fail(reason: String) -> void:
	printerr("studio_cad_ux FAILED: ", reason)
	quit(1)

func wait_frame(world, timeout_ms := 15000) -> bool:
	var deadline := Time.get_ticks_msec() + timeout_ms
	while Time.get_ticks_msec() < deadline:
		await process_frame
		if not world.frame.is_empty() and not world.busy and world.world_tools.pending.is_empty():
			return true
	return false

func wait_condition(check: Callable, timeout_ms := 15000) -> bool:
	var deadline := Time.get_ticks_msec() + timeout_ms
	while Time.get_ticks_msec() < deadline:
		await process_frame
		if check.call():
			return true
	return false

func run_checks() -> void:
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await wait_frame(world):
		fail("Default meadow did not produce an initial frame")
		return
	await process_frame

	var ed = world.world_tools
	var plot = world.get_node("%Plot3D")
	var bar = ed.studio_bar
	if bar == null or not bar.visible:
		fail("Studio top bar missing or hidden")
		return
	if not bar.telemetry.text.contains("LAI"):
		fail("Telemetry strip did not populate: " + bar.telemetry.text)
		return

	# 0. P0 regressions: paused at native step, pan_speed default, Tools always visible with FOCUS_NONE.
	if world.playing:
		fail("Studio should start paused rather than auto-playing at 1 s")
		return
	if world.advance_seconds != int(world.layout.step):
		fail("Expected initial step %d, got %d" % [int(world.layout.step), world.advance_seconds])
		return
	if not is_equal_approx(plot.pan_speed, 7.5):
		fail("Stale world.tscn pan_speed override detected: %.2f" % plot.pan_speed)
		return
	if not ed.tools_button.visible or ed.tools_button.focus_mode != Control.FOCUS_NONE:
		fail("Tools button must remain visible and use FOCUS_NONE")
		return
	if bar.project_menu.focus_mode != Control.FOCUS_NONE or bar.project_menu.text != "ECOSIM ▾":
		fail("ECOSIM project menu button missing, wrong label, or missing FOCUS_NONE: " + bar.project_menu.text)
		return
	if bar.project_menu.get_popup().item_count < 7:
		fail("Project menu missing expected File/Project actions")
		return

	# 0b. Verify compact single-view Start Screen: centered container, compact Recent Projects list rows, 3x2 Templates strip, no tabs, no horizontal overflow.
	var Builder = preload("res://project_builder.gd")
	var had_recent_file := FileAccess.file_exists(Builder.RECENT_PATH)
	var saved_recent_text := ""
	if had_recent_file:
		var rf := FileAccess.open(Builder.RECENT_PATH, FileAccess.READ)
		if rf != null:
			saved_recent_text = rf.get_as_text()
			rf.close()
	Builder.clear_recent()

	var start_scene = load("res://start_screen.tscn").instantiate()
	root.add_child(start_scene)
	await process_frame
	await process_frame
	if start_scene.wizard == null:
		fail("Start screen missing New Project wizard")
		return
	var start_margin: Control = start_scene.get_child(0)
	if start_margin.get_combined_minimum_size().x > 1100.0:
		fail("Start screen overflows 1100 px width: min_x=%.1f" % start_margin.get_combined_minimum_size().x)
		return
	if start_scene.template_grid.get_child_count() != Builder.EXAMPLE_SITES.size():
		fail("Compact templates strip did not render all %d templates (got %d)" % [Builder.EXAMPLE_SITES.size(), start_scene.template_grid.get_child_count()])
		return
	if start_scene.clear_btn.visible or start_scene.filter_input.visible or start_scene.recent_list.get_child_count() != 1:
		fail("Empty recent projects should render single compact banner and hide filter/clear controls")
		return
	# Populate recents with a template + disk project and verify compact list rows, filtering, and removal.
	var tmp_recent := OS.get_user_data_dir().path_join("ecosim_start_recent_check.json")
	var tmp_f := FileAccess.open(tmp_recent, FileAccess.WRITE)
	tmp_f.store_string("{}")
	tmp_f.close()
	Builder.record_recent_template("mata_atlantica_watershed")
	Builder.record_recent(tmp_recent, "Custom Restoration Site", "json", {
		"scale": "Site · 2.4 ha",
		"subtitle": "160 × 150 m · 3 soil layers",
		"mode": "Site",
	})
	start_scene._refresh_recent()
	await process_frame
	if start_scene.recent_list.get_child_count() != 2 or not start_scene.clear_btn.visible or not start_scene.filter_input.visible:
		fail("Compact Recent Projects list did not render 2 rows (count=%d)" % start_scene.recent_list.get_child_count())
		return
	start_scene.filter_input.text = "Restoration"
	start_scene._refresh_recent()
	await process_frame
	if start_scene.recent_list.get_child_count() != 1:
		fail("Recent Projects filter did not narrow rows to 1 match, got %d" % start_scene.recent_list.get_child_count())
		return
	start_scene.filter_input.text = ""
	Builder.remove_recent(tmp_recent)
	start_scene._refresh_recent()
	await process_frame
	if start_scene.recent_list.get_child_count() != 1:
		fail("Removing one recent entry did not leave 1 row, got %d" % start_scene.recent_list.get_child_count())
		return
	DirAccess.remove_absolute(tmp_recent)
	if had_recent_file:
		var wf := FileAccess.open(Builder.RECENT_PATH, FileAccess.WRITE)
		if wf != null:
			wf.store_string(saved_recent_text)
			wf.close()
	else:
		Builder.clear_recent()

	start_scene.wizard.open_wizard()
	await process_frame
	await process_frame
	var wizard_card: Control = start_scene.wizard.card
	if wizard_card.size.x > 640.0 or wizard_card.size.y > 680.0:
		fail("New Project wizard size is oversized: %s" % str(wizard_card.size))
		return
	var wiz_pos0 := wizard_card.global_position
	var wiz_w0: float = wizard_card.size.x
	var wiz_tab_rect0: Rect2 = start_scene.wizard.tab_buttons["site"].get_global_rect()
	for tab_id in ["terrain", "weather", "vegetation", "site"]:
		start_scene.wizard.select_tab(tab_id)
		await process_frame
		await process_frame
		if not wizard_card.global_position.is_equal_approx(wiz_pos0) or not is_equal_approx(wizard_card.size.x, wiz_w0) or not start_scene.wizard.tab_buttons["site"].get_global_rect().is_equal_approx(wiz_tab_rect0):
			fail("New Project wizard shifted top/width/tabs on tab %s: pos %s->%s w %.1f->%.1f" % [tab_id, str(wiz_pos0), str(wizard_card.global_position), wiz_w0, wizard_card.size.x])
			return
	start_scene.wizard.close_wizard()
	start_scene.settings_dialog.open_dialog()
	await process_frame
	await process_frame
	var set_card: Control = start_scene.settings_dialog.card
	var set_pos0 := set_card.global_position
	var set_w0: float = set_card.size.x
	var set_h_display: float = set_card.size.y
	var set_tab_rect0: Rect2 = start_scene.settings_dialog.tab_buttons["display"].get_global_rect()
	start_scene.settings_dialog.select_tab("controls")
	await process_frame
	await process_frame
	if not set_card.global_position.is_equal_approx(set_pos0) or not is_equal_approx(set_card.size.x, set_w0) or not start_scene.settings_dialog.tab_buttons["display"].get_global_rect().is_equal_approx(set_tab_rect0):
		fail("Settings dialog shifted top/width/tabs when switching tab: pos %s->%s w %.1f->%.1f" % [str(set_pos0), str(set_card.global_position), set_w0, set_card.size.x])
		return
	if set_card.size.y >= set_h_display - 40.0:
		fail("Settings Controls tab did not adapt height downward (display=%.1f controls=%.1f)" % [set_h_display, set_card.size.y])
		return
	start_scene.settings_dialog.close_dialog()
	start_scene.queue_free()
	await process_frame

	# 0b-2. Verify in-project Tools panel locks top-left, width, and tab buttons while adapting height to tab content.
	ed.show_page("Scene")
	await process_frame
	await process_frame
	var tools_pos0: Vector2 = ed.panel.global_position
	var tools_w0: float = ed.panel.size.x
	var tools_h_scene: float = ed.panel.size.y
	var tools_tab_rect0: Rect2 = ed.page_buttons["Scene"].get_global_rect()
	var tools_h_views := 0.0
	for p_name in ["Site", "Area", "Views", "History", "Scene"]:
		ed.show_page(p_name)
		await process_frame
		await process_frame
		if not ed.panel.global_position.is_equal_approx(tools_pos0) or not is_equal_approx(ed.panel.size.x, tools_w0) or not ed.page_buttons["Scene"].get_global_rect().is_equal_approx(tools_tab_rect0):
			fail("Tools panel shifted top/width/tabs on tab %s: pos %s->%s w %.1f->%.1f" % [p_name, str(tools_pos0), str(ed.panel.global_position), tools_w0, ed.panel.size.x])
			return
		if p_name == "Views":
			tools_h_views = ed.panel.size.y
	if tools_h_views >= tools_h_scene - 80.0:
		fail("Tools Views tab did not shrink height cleanly compared to Scene (scene=%.1f views=%.1f)" % [tools_h_scene, tools_h_views])
		return
	ed.close_panel()
	await process_frame

	# 0c. Verify top studio bar fits strictly within 1100 px width, has NO camera buttons, and preserves clean sequence.
	if bar.get_combined_minimum_size().x > 1100.0:
		fail("Studio top bar overflows 1100 px width: min_x=%.1f" % bar.get_combined_minimum_size().x)
		return
	for b in bar.find_children("*", "Button", true, false):
		if b.text in ["Orbit", "Flight", "Plan", "Center"]:
			fail("Top studio bar must not contain removed camera button: " + b.text)
			return
	var title_x: float = bar.project_label.global_position.x
	var tel_x: float = bar.telemetry.global_position.x
	var nat_x: float = bar.overlay_buttons["natural"].global_position.x
	var tools_x: float = ed.tools_button.global_position.x
	if not (title_x < tel_x and tel_x < nat_x and nat_x < tools_x):
		fail("Top bar sequence broken: title=%.0f tel=%.0f natural=%.0f tools=%.0f" % [title_x, tel_x, nat_x, tools_x])
		return
	if ed.compass_rose == null or not ed.compass_rose.visible:
		fail("Floating Compass Rose widget missing or hidden")
		return
	if not ed.time_bar.visible or not ed.time_bar.branch_menu.visible or not ed.time_bar.charts_btn.visible:
		fail("Bottom Time Pill with branch menu and Charts button should be visible in Studio")
		return
	if ed.time_bar.charts_btn.global_position.x <= ed.time_bar.timeline_btn.global_position.x:
		fail("Charts button must sit to the right of Timeline button on the bottom bar")
		return
	if not ed.time_bar.count.visible or not ed.time_bar.units.visible:
		fail("Bottom bar missing numeric step field and drop-up unit selector")
		return
	var saved_step: int = world.advance_seconds
	var day_idx: int = ed.time_bar.units.get_item_index(86400)
	ed.time_bar.units.select(day_idx)
	ed.time_bar.units.item_selected.emit(day_idx)
	ed.time_bar.count.text = "3"
	ed.time_bar.count.text_changed.emit("3")
	if world.advance_seconds != 3 * 86400:
		fail("Bottom bar numeric step + drop-up unit selector did not update advance_seconds to 3 days (got %d)" % world.advance_seconds)
		return
	ed.time_bar.show_interval(saved_step)

	# 0d. Verify bundled meadow preset and New Project starters pass GardenBridge.configure().
	var test_bridge := GardenBridge.new()
	var preset_err: String = test_bridge.configure_preset("meadow")
	if not preset_err.is_empty():
		fail("Preset meadow failed to configure: " + preset_err)
		return
	for starter_id in ["residential_garden", "urban_plaza", "mata_atlantica_watershed", "amazonia_agroforestry"]:
		var starter_bytes: PackedByteArray = Builder.build_starter_bytes(starter_id)
		var starter_err: String = test_bridge.configure(starter_bytes)
		if not starter_err.is_empty():
			fail("Starter %s failed engine validation: %s" % [starter_id, starter_err])
			return
	var bare_bytes: PackedByteArray = Builder.build_scenario_bytes({
		"name": "Bare Check",
		"biome_id": "mediterranean",
		"cover": "bare",
		"columns": 6,
		"rows": 6,
		"cell_m": 4.0,
	})
	var bare_err: String = test_bridge.configure(bare_bytes)
	if not bare_err.is_empty():
		fail("New Project bare Mediterranean scenario failed validation: " + bare_err)
		return

	# 1. Step forward and Step backward transport symmetry.
	var t0: int = int(world.frame.at)
	world.advance_time()
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == t0 + int(world.layout.step)):
		fail("Step forward did not advance by native step")
		return
	world.step_backward()
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == t0):
		fail("Step backward did not rewind cleanly to previous timestamp")
		return

	# 2. Verify species_library_json returns 34 species (including Mata Atlântica shrubs & Amazônia trees).
	var lib_parsed = JSON.parse_string(str(world.bridge.species_library_json()))
	if typeof(lib_parsed) != TYPE_DICTIONARY or lib_parsed.entries.size() != 34:
		fail("species_library_json bridge did not return 34 entries (got %d)" % (lib_parsed.entries.size() if typeof(lib_parsed) == TYPE_DICTIONARY and lib_parsed.has("entries") else -1))
		return
	if not lib_parsed.entries[0].has("biology_template"):
		fail("species_library_json entry missing biology_template")
		return
	var saw_shrub := false
	var saw_amazon := false
	for sp in lib_parsed.entries:
		if str(sp.get("id", "")) == "schinus-terebinthifolia" and str(sp.get("form", "")) == "shrub":
			saw_shrub = true
		if str(sp.get("id", "")) == "bertholletia-excelsa":
			saw_amazon = true
	if not saw_shrub or not saw_amazon:
		fail("species_library_json missing expanded Mata Atlântica shrub or Amazônia species")
		return

	# 3. Unified Orbit camera, floating Compass Rose, exact -90° North-up Plan, Auto-Perspective, manual Ortho, and Viewpoints.
	if plot.orthographic or plot.camera.projection != Camera3D.PROJECTION_PERSPECTIVE:
		fail("Expected studio to open in Perspective Orbit by default")
		return
	# Verify Compass Rose and bottom Time Pill sit flush at the very screen edge,
	# and Compass Rose never moves when Tools or Timeline Studio open.
	var cr_pos0: Vector2 = ed.compass_rose.position
	var expected_cr_pos := Vector2(ed.size.x - ed.compass_rose.size.x, ed.size.y - ed.compass_rose.size.y)
	if not cr_pos0.is_equal_approx(expected_cr_pos):
		fail("Compass Rose not flush at very bottom-right edge: got %s expected %s" % [str(cr_pos0), str(expected_cr_pos)])
		return
	if absf(ed.time_bar.get_global_rect().end.y - ed.size.y) > 1.0:
		fail("Bottom bar not flush at very bottom edge: bar_end_y=%.1f vp_y=%.1f" % [ed.time_bar.get_global_rect().end.y, ed.size.y])
		return
	ed.show_page("Scene")
	await process_frame
	await process_frame
	if not ed.compass_rose.position.is_equal_approx(cr_pos0):
		fail("Compass Rose moved when Tools panel opened: %s -> %s" % [str(cr_pos0), str(ed.compass_rose.position)])
		return
	if ed.panel.get_global_rect().intersects(ed.compass_rose.get_global_rect()):
		fail("Tools panel overlapped bottom-right Compass Rose")
		return
	ed.close_panel()
	ed.set_timeline_open(true)
	await process_frame
	await process_frame
	if not ed.compass_rose.position.is_equal_approx(cr_pos0):
		fail("Compass Rose moved when Timeline Studio opened: %s -> %s" % [str(cr_pos0), str(ed.compass_rose.position)])
		return
	ed.set_timeline_open(false)
	await process_frame
	# Save and recall an Orbit viewpoint.
	plot.orbit_pivot = Vector3(14.0, 0.5, -12.0)
	plot.orbit_distance = 17.5
	plot.orbit_yaw = 1.1
	plot.orbit_pitch = -0.45
	plot._update_orbit_camera()
	ed.show_page("Views")
	ed.view_name_input.text = "Orbit check"
	ed.save_view()
	var saved_orbit_id := ""
	for id in ed.library.entries:
		if ed.library.entries[id].name == "Orbit check":
			saved_orbit_id = id
			break
	if saved_orbit_id.is_empty():
		fail("Orbit viewpoint failed to save")
		return
	plot.orbit_pivot = Vector3.ZERO
	plot.orbit_distance = 40.0
	ed.recall_view(saved_orbit_id)
	if not plot.orbit_pivot.is_equal_approx(Vector3(14.0, 0.5, -12.0)) or not is_equal_approx(plot.orbit_distance, 17.5):
		fail("Orbit viewpoint recall lost orbit_pivot or orbit_distance")
		return
	# Esc must clear stamping cleanly.
	ed.stamping = true
	ed.update_mouse_mode()
	if not ed.mode_banner.visible:
		fail("Active mode banner did not appear during stamping")
		return
	var esc := InputEventKey.new()
	esc.keycode = KEY_ESCAPE
	esc.pressed = true
	root.push_input(esc)
	await process_frame
	if ed.stamping or ed.mode_banner.visible:
		fail("Esc failed to exit stamping mode")
		return
	# Modifier-safe shortcuts: Ctrl+C must NOT trigger Center.
	var prev_pivot: Vector3 = plot.orbit_pivot
	var ctrl_c := InputEventKey.new()
	ctrl_c.keycode = KEY_C
	ctrl_c.ctrl_pressed = true
	ctrl_c.pressed = true
	root.push_input(ctrl_c)
	await process_frame
	if not plot.orbit_pivot.is_equal_approx(prev_pivot):
		fail("Ctrl+C incorrectly triggered Center shortcut")
		return

	# Compass Rose Top Plan (-90° exact North-up Orthographic) + unified zoom + Auto-Perspective on orbit drag.
	var prev_dist: float = plot.orbit_distance
	ed.compass_rose.top_plan_toggled.emit()
	await process_frame
	if not plot.orthographic or plot.camera.projection != Camera3D.PROJECTION_ORTHOGONAL or not plot.is_top_view():
		fail("Top Plan did not activate exact -90° Orthographic mode")
		return
	if absf(plot.orbit_yaw) > 0.001 or absf(plot.orbit_pitch - (-PI * 0.5)) > 0.001:
		fail("Top Plan angles not exact North-up -90°: yaw=%.4f pitch=%.4f" % [plot.orbit_yaw, plot.orbit_pitch])
		return
	if not plot.camera.basis.y.is_equal_approx(Vector3(0.0, 0.0, -1.0)) or not plot.camera.basis.z.is_equal_approx(Vector3(0.0, 1.0, 0.0)):
		fail("Top Plan basis gimbal-flipped or non-North-up: y=%s z=%s" % [str(plot.camera.basis.y), str(plot.camera.basis.z)])
		return
	if not is_equal_approx(plot.orbit_distance, prev_dist) or not is_equal_approx(plot.camera.size, plot.ortho_span_m()):
		fail("Top Plan did not preserve unified orbit zoom distance")
		return
	if not ed.compass_rose.plan_btn.button_pressed or not ed.compass_rose.ortho_btn.button_pressed:
		fail("Compass Rose pills did not sync active Top Plan + Ortho state")
		return
	# Simulate right-drag orbiting away from -90° -> Auto-Perspective returns to Perspective cleanly!
	plot._dragging_orbit = true
	var drag_out := InputEventMouseMotion.new()
	drag_out.screen_relative = Vector2(18.0, -25.0)
	plot._input(drag_out)
	plot._dragging_orbit = false
	await process_frame
	if plot.orthographic or plot.camera.projection != Camera3D.PROJECTION_PERSPECTIVE:
		fail("Orbiting away from Top Plan did not auto-return to Perspective")
		return
	# Manual Ortho toggle at oblique angle must stay Orthographic while orbiting!
	ed.compass_rose.orthographic_toggled.emit(true)
	await process_frame
	if not plot.orthographic or plot.camera.projection != Camera3D.PROJECTION_ORTHOGONAL:
		fail("Manual Ortho toggle did not engage Orthographic lens")
		return
	plot._dragging_orbit = true
	plot._input(drag_out)
	plot._dragging_orbit = false
	await process_frame
	if not plot.orthographic:
		fail("Manual isometric Orthographic mode unexpectedly dropped back to Perspective on orbit drag")
		return
	ed.compass_rose.heading_requested.emit(0.0)
	await process_frame
	if absf(plot.orbit_yaw) > 0.001:
		fail("Compass Rose North alignment did not zero orbit_yaw")
		return
	# Verify all 4 intercardinal bisector click shortcuts (NE 45°, SE 135°, SW 225°, NW 315°) directly on the dial.
	var dial = ed.compass_rose.dial
	var dial_c: Vector2 = dial.size * 0.5
	for inter in [
		[45.0, -PI * 0.25, "NE"],
		[135.0, -PI * 0.75, "SE"],
		[225.0, PI * 0.75, "SW"],
		[315.0, PI * 0.25, "NW"],
	]:
		var click_pt: Vector2 = dial._dir_screen_pos(dial_c, float(inter[0]), 31.0)
		for pressed in [true, false]:
			var mb := InputEventMouseButton.new()
			mb.button_index = MOUSE_BUTTON_LEFT
			mb.pressed = pressed
			mb.position = click_pt
			dial._gui_input(mb)
		await process_frame
		var err_yaw := absf(wrapf(plot.orbit_yaw - float(inter[1]), -PI, PI))
		if err_yaw > 0.002:
			fail("Compass Rose %s click did not align yaw to %.3f (got %.3f)" % [str(inter[2]), float(inter[1]), plot.orbit_yaw])
			return
	ed.compass_rose.heading_requested.emit(0.0)
	await process_frame
	ed.compass_rose.orthographic_toggled.emit(false)
	await process_frame
	# Verify Perspective -> Ortho toggle preserves exact camera forward angle even when terrain-clamped,
	# disables fog in Ortho, and avoids excessive pullback occlusion.
	plot.orbit_pivot = Vector3(20.0, 0.0, -20.0)
	plot.orbit_distance = 18.0
	plot.orbit_yaw = 0.8
	plot.orbit_pitch = -0.05
	plot._update_orbit_camera()
	var fwd_persp: Vector3 = -plot.camera.basis.z
	ed.compass_rose.orthographic_toggled.emit(true)
	await process_frame
	var fwd_ortho: Vector3 = -plot.camera.basis.z
	if fwd_persp.dot(fwd_ortho) < 0.998:
		fail("Toggling Ortho jumped camera angle from %s to %s (dot=%.4f)" % [str(fwd_persp), str(fwd_ortho), fwd_persp.dot(fwd_ortho)])
		return
	if plot.sky_env.fog_enabled:
		fail("Atmospheric fog should be disabled in Orthographic projection")
		return
	if plot.camera.position.distance_to(plot.orbit_pivot) > 80.0:
		fail("Oblique close-up Ortho pulled camera excessively far back: %.1f m" % plot.camera.position.distance_to(plot.orbit_pivot))
		return
	# Verify clicking Plan while already looking straight down in Perspective enters Ortho Plan (doesn't exit to oblique).
	ed.compass_rose.orthographic_toggled.emit(false)
	plot.orbit_yaw = 1.2
	plot.orbit_pitch = -PI * 0.5
	plot._update_orbit_camera()
	if plot.is_plan_view() or ed.compass_rose.plan_btn.button_pressed:
		fail("Top-down Perspective should not report Plan mode active")
		return
	ed.compass_rose.top_plan_toggled.emit()
	await process_frame
	if not plot.is_plan_view() or not plot.orthographic or absf(plot.orbit_yaw) > 0.001:
		fail("Clicking Plan from -90° Perspective failed to enter North-up Ortho Plan")
		return
	ed.compass_rose.top_plan_toggled.emit()
	await process_frame
	if plot.orthographic or not plot.sky_env.fog_enabled:
		fail("Exiting Plan did not restore Perspective and atmospheric fog")
		return
	ed.frame_selection_or_site()
	await process_frame

	# 4. Primary + extended overlays & Floating Overlay Legend.
	for mode in ["water", "nitrogen", "stress", "ppfd", "residue_n", "seeds"]:
		ed._on_overlay_requested(mode)
		await process_frame
		if plot.overlay_mode != mode or not ed.overlay_legend.visible:
			fail("Overlay mode or legend failed for " + mode)
			return
	ed._on_overlay_requested("natural")
	await process_frame
	if ed.overlay_legend.visible:
		fail("Overlay legend should hide in Natural mode")
		return

	# 5. Inspect plant #1: physiology meters, clean Leaves/Wood/Roots text, unified Prune + asymmetric Crown Shape.
	var p0: Dictionary = world.frame.plants[0]
	if not p0.has("bio_state") or not p0.has("organs"):
		fail("Meadow plant missing bridged bio_state or organs")
		return
	ed.inspect_target({"kind": "plant", "id": p0.id, "east": p0.east_m, "north": p0.north_m})
	await process_frame
	await process_frame
	for meter_key in ["water", "light", "nitrogen", "reserve"]:
		if not ed.phys_bars.has(meter_key):
			fail("Inspector missing physiology meter: " + meter_key)
			return
	if ed.phys_meta == null or not ed.phys_meta.text.contains("Leaves"):
		fail("Inspector missing human-readable organ carbon breakdown: " + str(ed.phys_meta.text))
		return
	ed.select_action("Crown Lift")
	await process_frame
	if not plot.prune_preview.visible:
		fail("Crown Shape did not activate 3D prune preview")
		return
	# Asymmetric N/E/S/W crown preview
	plot.show_prune_preview(p0.position, 1.5, 4.0, 2.5, 1.2, 2.0, 1.8)
	if not plot.prune_preview.visible:
		fail("Asymmetric N/E/S/W prune preview failed")
		return

	# 6. Scene Outliner: deduplicated #ID, active highlight, search & Environment drawer + Climate & Balance probes.
	ed.env_drawer_open = true
	ed.show_page("Scene")
	await process_frame
	if ed.page != "Scene" or not ed.panel.visible or not ed.tools_button.visible:
		fail("Scene outliner tab did not open cleanly")
		return
	for btn: Button in ed.scene_list_box.get_children():
		if btn.text.count("#%d" % int(p0.id)) > 1:
			fail("Scene outliner duplicated plant ID: " + btn.text)
			return
	ed.climate_result = {}
	if not world.bridge.request_climate_summary():
		fail("Could not queue climate summary probe")
		return
	if not await wait_condition(func(): return not ed.climate_result.is_empty()):
		fail("Climate & Wind Rose probe did not return")
		return
	if not ed.climate_result.has("wind_rose") or not ed.climate_result.has("weather_timeline"):
		fail("Climate summary missing wind_rose or weather_timeline")
		return
	ed.balance_result = {}
	if not world.bridge.request_interval_balance(world.layout.start, world.frame.state_at, world.frame.managed):
		fail("Could not queue interval balance probe")
		return
	if not await wait_condition(func(): return not ed.balance_result.is_empty()):
		fail("Interval mass balance probe did not return")
		return

	# 7. Sightline probe on plant AND Structure + fixed solid/plant_blocked_fraction keys + Site Probe.
	ed.sightline_result = {}
	ed.select_action("Sightline")
	if not await wait_condition(func(): return not ed.sightline_result.is_empty(), 10000):
		fail("Sightline probe did not return report")
		return
	if not ed.sightline_result.has("solid_blocked_fraction") or not ed.sightline_result.has("plant_blocked_fraction"):
		fail("Sightline report missing solid_blocked_fraction or plant_blocked_fraction")
		return
	if not plot.sightline_visual.visible or ed.sightline_readout.text.contains("target-visibility"):
		fail("Sightline frustum missing or leaked internal protocol string")
		return
	ed.inspect_target({"kind": "structure", "point": Vector3(12.0, 2.0, -10.0)})
	ed.select_action("Sightline")
	if not await wait_condition(func(): return not ed.sightline_result.is_empty(), 10000):
		fail("Sightline probe failed on Structure target")
		return
	ed.probe_result = {}
	ed.select_action("Probe")
	if not await wait_condition(func(): return not ed.probe_result.is_empty(), 10000):
		fail("Site sky-view probe did not return")
		return
	if not ed.probe_result.has("sky_view"):
		fail("Site probe missing sky_view report")
		return

	# 8. Plant directly from 34-Species Library + Branch Comparison Diff + Scheduled Events & Cancellation!
	ed.inspect_target({"kind": "ground", "east": 9.0, "north": 9.0, "point": Vector3(9.0, 0.0, -9.0)})
	ed.select_action("Plant")
	ed.stock.select_library_record(lib_parsed.entries[0])
	ed.library_plant_height_m = 2.2
	ed.plant_target()
	if not await wait_frame(world, 20000):
		fail("Species library live transplant did not complete")
		return
	if not world.frame.managed or world.frame.get("events", []).is_empty():
		fail("Species library transplant did not schedule an event on the new branch")
		return
	var planted_ev: Dictionary = world.frame.events[-1]
	if not bool(planted_ev.future):
		fail("Expected newly scheduled transplant event to be marked future")
		return
	# Advance one step and verify the planted species appears with its taxon, then compare branches!
	var after_plant: int = int(world.frame.state_at) + int(world.layout.step)
	ed.seek_to(after_plant)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == after_plant):
		fail("Failed to advance after species library transplant")
		return
	var newest: Dictionary = world.frame.plants[-1]
	if not newest.has("planting_record") or str(newest.planting_record.taxon) != str(lib_parsed.entries[0].taxon):
		fail("Planted species from 34-species library did not carry its taxon identity")
		return
	ed.branch_diff_result = {}
	if not world.bridge.request_branch_comparison(world.frame.state_at):
		fail("Could not queue branch comparison diff")
		return
	if not await wait_condition(func(): return not ed.branch_diff_result.is_empty()):
		fail("Branch comparison diff did not return")
		return
	if not ed.branch_diff_result.has("plot") or not ed.branch_diff_result.has("plants"):
		fail("Branch comparison diff missing plot or plants breakdown")
		return
	# Also verify Plant Water Use trace on plant #1.
	ed.plant_water_result = {}
	if not world.bridge.request_plant_water_use(p0.id, world.layout.start, world.frame.state_at, world.frame.managed):
		fail("Could not queue plant water use report")
		return
	if not await wait_condition(func(): return not ed.plant_water_result.is_empty()):
		fail("Plant water use report did not return")
		return
	# Schedule recurring irrigation (3 applications) and cancel one future event via schedule-revision.
	ed.inspect_target({"kind": "ground", "east": 11.0, "north": 11.0, "point": Vector3(11.0, 0.0, -11.0)})
	ed.select_action("Water")
	ed.dose.text = "15"
	ed.water_schedule_open = true
	ed.water_applications = 3
	ed.water_interval_count = 1
	ed.water_interval_unit = 86400
	ed.water_target()
	if not await wait_frame(world, 20000):
		fail("Recurring irrigation schedule failed")
		return
	var future_evs: Array = world.frame.events.filter(func(ev): return bool(ev.future))
	if future_evs.size() < 3:
		fail("Expected at least 3 future recurring irrigation events, got %d" % future_evs.size())
		return
	var ev_count_before: int = world.frame.events.size()
	ed._cancel_scheduled_event(int(future_evs[-1].sequence), int(future_evs[-1].at))
	if not await wait_frame(world, 20000):
		fail("Schedule cancellation did not complete")
		return
	if world.frame.events.size() != ev_count_before - 1:
		fail("Expected cancelled event to reduce schedule size by 1")
		return

	# 9. Verify biology-driven meadow grass sward grows & culls with distance.
	plot.set_orthographic(false)
	plot.orbit_pivot = Vector3(24.0, 0.5, -24.0)
	plot.orbit_distance = 8.2
	plot.orbit_yaw = 0.0
	plot.orbit_pitch = -0.22
	plot._update_orbit_camera()
	plot._update_grass_sward(world.frame, true)
	if plot.grass_sward == null or not plot.grass_sward.visible or plot.grass_sward.multimesh.visible_instance_count < 20:
		fail("Biology-driven meadow grass sward did not populate for simulated Grass plants")
		return
	var grass_h0 := 0.0
	for p in world.frame.plants:
		if str(p.form) == "Grass":
			grass_h0 = float(p.height_m)
			break
	var later_at: int = mini(int(world.layout.end_exclusive), int(world.frame.at) + 60 * 86400)
	world.set_playing(false)
	world.set_cursor(later_at, false)
	if not await wait_condition(func(): return int(world.frame.at) == later_at and not world.busy, 15000):
		fail("Failed to advance 60 days for grass growth check")
		return
	var grass_h1 := 0.0
	for p in world.frame.plants:
		if str(p.form) == "Grass":
			grass_h1 = float(p.height_m)
			break
	if grass_h1 <= grass_h0 + 0.02:
		fail("Simulated meadow grass did not grow over 60 days (%.3f -> %.3f m)" % [grass_h0, grass_h1])
		return
	plot.camera.position = Vector3(24.0, 20.0, 80.0)
	plot._update_grass_sward(world.frame, true)
	if plot.grass_sward.multimesh.visible_instance_count != 0:
		fail("Expected meadow grass sward to cull completely at 80 m distance")
		return

	# 10. Live preset switch to Urban Plaza (zero restart, clean library isolation & LOD culling).
	var err: String = world.load_preset("urban_plaza")
	if not err.is_empty():
		fail("Urban plaza preset load error: " + err)
		return
	if not await wait_frame(world, 20000):
		fail("Urban plaza preset did not produce a frame")
		return
	if world.frame.plants.is_empty():
		fail("Expected plants in Urban Plaza preset")
		return
	if ed.library.entries.has(saved_orbit_id):
		fail("Switching scenario leaked previous scenario's saved viewpoints into library")
		return
	if not is_instance_valid(ed.building) or not is_instance_valid(ed.selected_ring) or not is_instance_valid(ed.area_outline):
		fail("Persistent editor overlays were freed during preset reload")
		return
	# Verify LOD budget, distance culling, and Orbit frustum culling.
	plot._update_grass_sward(world.frame, true)
	if plot.specimens.size() > plot.detail_limit:
		fail("Detailed specimen count %d exceeded LOD detail budget %d" % [plot.specimens.size(), plot.detail_limit])
		return
	# Close Orbit camera looking AWAY from site must frustum-cull detailed specimens and ground accents.
	plot.camera.position = Vector3(30.0, 5.0, 12.0)
	plot.camera.look_at(Vector3(30.0, 5.0, 40.0), Vector3.UP)
	plot.update_specimens(false)
	plot._update_ground_details(world.frame, true)
	if not plot.specimens.is_empty():
		fail("Expected Orbit frustum culling to drop behind-camera specimens to 0, still had %d" % plot.specimens.size())
		return
	if plot.ground_shadows.multimesh.visible_instance_count != 0:
		fail("Expected Orbit frustum culling to drop behind-camera ground shadows to 0")
		return
	# Point back at site from >95 m away: distance cutoff drops detailed specimens into StandLOD.
	plot.camera.position = Vector3(30.0, 20.0, 110.0)
	plot.camera.look_at(Vector3(30.0, 2.0, -30.0), Vector3.UP)
	plot.update_specimens(false)
	plot._update_grass_sward(world.frame, true)
	if not plot.specimens.is_empty():
		fail("Expected distant site trees (>65 m) to drop into batched StandLOD, still had %d detailed" % plot.specimens.size())
		return

	# 11. Verify Mata Atlântica watershed with Form::Shrub renders cleanly in 3D & Save Project JSON round-trip.
	var ma_err: String = world.load_preset("mata_atlantica_watershed")
	if not ma_err.is_empty():
		fail("Mata Atlântica starter load error: " + ma_err)
		return
	if not await wait_frame(world, 20000):
		fail("Mata Atlântica starter did not produce a frame")
		return
	var found_shrub_3d := false
	for p in world.frame.plants:
		if str(p.form) == "Shrub":
			found_shrub_3d = true
			break
	if not found_shrub_3d:
		fail("Expected Mata Atlântica starter to include live Form::Shrub plants")
		return
	var tmp_save := "user://studio_ux_save_check.json"
	var save_err: String = world.save_scenario_json(tmp_save)
	if not save_err.is_empty():
		fail("save_scenario_json failed: " + save_err)
		return
	var reload_err: String = world.load_scenario_path(tmp_save)
	if not reload_err.is_empty():
		fail("Reloading saved project JSON failed: " + reload_err)
		return
	if not await wait_frame(world, 20000):
		fail("Reloaded saved project JSON did not produce a frame")
		return
	DirAccess.remove_absolute(ProjectSettings.globalize_path(tmp_save))

	# 12. Verify unbounded timeline crosses observed_end into Year 2, pins checkpoint, advances further, and jumps back cleanly.
	var meadow_err: String = world.load_preset("meadow")
	if not meadow_err.is_empty():
		fail("Reload meadow failed: " + meadow_err)
		return
	if not await wait_frame(world, 20000):
		fail("Reloaded meadow did not produce a frame")
		return
	if not world.is_unbounded():
		fail("Expected Restoration Meadow to use unbounded repeat_annual_cycle timeline")
		return
	var y2_at: int = int(world.layout.observed_end) + 15 * 86400
	ed.seek_to(y2_at)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == y2_at, 20000):
		fail("Unbounded seek past observed_end into Year 2 failed")
		return
	if not bool(world.frame.get("cycled_climatology", false)) or not world.can_advance():
		fail("Expected Year 2 frame to report cycled_climatology=true and stay advanceable")
		return
	ed.save_checkpoint("Year 2 milestone")
	if not await wait_frame(world, 15000):
		fail("Saving Year 2 checkpoint failed")
		return
	var cp_id := ""
	for cid in ed.timeline.markers:
		if str(ed.library.entries[cid].name) == "Year 2 milestone" and str(ed.library.entries[cid].manifest) == str(world.frame.manifest):
			cp_id = cid
			break
	if cp_id.is_empty():
		fail("Year 2 milestone did not appear on open-ended timeline")
		return
	var y2_later: int = y2_at + 30 * 86400
	ed.seek_to(y2_later)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == y2_later, 20000):
		fail("Advancing 30 days beyond Year 2 checkpoint failed")
		return
	ed.timeline.visit(cp_id)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == y2_at, 15000):
		fail("Jumping back to pinned Year 2 checkpoint failed")
		return
	# Going back in time must retain an ephemeral Present checkpoint at tip (y2_later) and allow instant return.
	if not ed.timeline.has_ephemeral_present() or ed.timeline.tip != y2_later:
		fail("Expected ephemeral Present checkpoint at timeline tip %d after going back in time (got %d)" % [y2_later, ed.timeline.tip])
		return
	ed.timeline._activate_milestone({"kind": "present", "at": ed.timeline.tip}, false)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == y2_later, 15000):
		fail("Returning to ephemeral Present checkpoint failed")
		return
	if ed.timeline.has_ephemeral_present():
		fail("Ephemeral Present marker should clear once back at the present tip")
		return

	# 13. Verify ground-click highlights selected spot AND soil cell, and clears cleanly on close.
	ed.inspect_target({"kind": "ground", "east": 12.0, "north": 10.0, "point": Vector3(12.0, 0.0, -10.0)})
	await process_frame
	if not ed.selected_ring.visible or plot.ground_highlight_cell < 0 or not plot.ground_cell_outline.visible:
		fail("Clicking ground did not show selection ring and ground cell highlight")
		return
	ed.close_inspector()
	await process_frame
	if ed.selected_ring.visible or plot.ground_highlight_cell >= 0 or plot.ground_cell_outline.visible:
		fail("Closing ground inspector did not clear ground highlight")
		return

	# 14. Verify WGS 84 coordinate polygon projection + GeoJSON parsing + flexible Project Creator build.
	var poly_parsed: Dictionary = Builder.parse_polygon_text(Builder.SAMPLE_WGS84_POLYGON, true)
	if not str(poly_parsed.get("error", "")).is_empty():
		fail("Sample WGS 84 polygon failed parse: " + str(poly_parsed.error))
		return
	var poly_proj: Dictionary = world.bridge.project_wgs84_polygon(poly_parsed.points, 10.0)
	if poly_proj.has("error") or int(poly_proj.get("active_cell_count", 0)) <= 0 or float(poly_proj.get("active_area_m2", 0.0)) < 5000.0:
		fail("project_wgs84_polygon failed: " + str(poly_proj))
		return
	var geojson_sample := '{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[-53.0614,-25.7492],[-53.0598,-25.7490],[-53.0594,-25.7498],[-53.0601,-25.7506],[-53.0615,-25.7505],[-53.0614,-25.7492]]]}}'
	var gj_parsed: Dictionary = Builder.parse_polygon_text(geojson_sample, true)
	if not str(gj_parsed.get("error", "")).is_empty() or gj_parsed.points.size() < 5:
		fail("GeoJSON polygon parse failed: " + str(gj_parsed))
		return
	var custom_poly_bytes: PackedByteArray = Builder.build_scenario_bytes({
		"name": "WGS84 Sloped Parcel",
		"biome_id": "cerrado",
		"cover": "cerrado_mix",
		"columns": int(poly_proj.columns),
		"rows": int(poly_proj.rows),
		"cell_m": float(poly_proj.width_m),
		"latitude_deg": float(poly_proj.origin_lat),
		"longitude_deg": float(poly_proj.origin_lon),
		"active_rows_north_to_south": poly_proj.active_rows_north_to_south,
		"topography": "valley_swale",
		"relief_m": 8.0,
		"enable_runoff": true,
		"soil_texture": "clay_loam",
		"soil_depth_m": 1.6,
		"initial_wetness": 0.65,
		"fertility": "high",
		"temp_delta_c": 1.5,
		"rain_scale_pct": 90.0,
	})
	var custom_err: String = test_bridge.configure(custom_poly_bytes)
	if not custom_err.is_empty():
		fail("Custom WGS 84 sloped polygon scenario failed engine validation: " + custom_err)
		return

	# 15. Verify all 5 realistic multi-scale showcase scenarios validate and render cleanly.
	for site_id in ["residential_garden", "urban_plaza", "amazonia_agroforestry", "mata_atlantica_watershed", "forest_reserve_landscape"]:
		var s_bytes: PackedByteArray = Builder.build_starter_bytes(site_id)
		var s_err: String = test_bridge.configure(s_bytes)
		if not s_err.is_empty():
			fail("Multi-scale showcase %s failed engine validation: %s" % [site_id, s_err])
			return

	# 15a. Load polygon-delimited watershed parcel with topographic runoff live in Studio.
	var ws_err: String = world.load_preset("mata_atlantica_watershed")
	if not ws_err.is_empty() or not await wait_frame(world, 20000):
		fail("Watershed parcel failed to open: " + ws_err)
		return
	if not bool(world.layout.get("has_topographic_runoff", false)):
		fail("Watershed parcel missing topographic-runoff")
		return
	if plot.active_cell_mask.is_empty() or plot.boundary_fence == null or not plot.boundary_fence.visible:
		fail("Watershed parcel did not render active polygon boundary fence")
		return

	# 15b. Load 10,000 ha large-scale forest landscape (cohort-landscape-clock) live in Studio, step 5 years, and inspect cell.
	var fr_err: String = world.load_preset("forest_reserve_landscape")
	if not fr_err.is_empty() or not await wait_frame(world, 20000):
		fail("10,000 ha Forest Reserve failed to open: " + fr_err)
		return
	await process_frame
	if not bool(world.layout.get("has_cohort_landscape", false)) or not plot.is_cohort_landscape:
		fail("Forest Reserve did not activate cohort landscape mode")
		return
	if plot.landscape_tier0_chunks.size() < 4:
		fail("Forest Reserve should partition Tier-0 canopy into spatial chunks (got %d)" % plot.landscape_tier0_chunks.size())
		return
	if plot.landscape_tier0_fade_chunk_count() != 0 or plot.landscape_tier0_mat.distance_fade_mode != BaseMaterial3D.DISTANCE_FADE_DISABLED:
		fail("Zoomed-out 10k ha landscape should keep all chunks on pure opaque Early-Z material")
		return
	var coarse_t0_total: int = plot.landscape_tier0_instance_count()
	if coarse_t0_total > 2500:
		fail("Zoomed-out 10k ha landscape exceeded coarse Tier-0 instance budget: %d" % coarse_t0_total)
		return
	# Verify initial orbit_pivot.y starts strictly on the valley floor (eliminating first-W vertical snap).
	var fr_center_y: float = plot._terrain_height_at(5000.0, 5000.0)
	if absf(plot.orbit_pivot.y - fr_center_y) > 0.15:
		fail("Forest Reserve initial orbit_pivot.y (%.2f) did not match ground height (%.2f)" % [plot.orbit_pivot.y, fr_center_y])
		return
	var pivot_y_before_w: float = plot.orbit_pivot.y
	plot.orbit_distance = 1200.0
	plot._update_orbit_camera(false)
	var w_down := InputEventKey.new()
	w_down.keycode = KEY_W
	w_down.physical_keycode = KEY_W
	w_down.pressed = true
	Input.parse_input_event(w_down)
	Input.flush_buffered_events()
	plot._process(0.05)
	var w_up := InputEventKey.new()
	w_up.keycode = KEY_W
	w_up.physical_keycode = KEY_W
	w_up.pressed = false
	Input.parse_input_event(w_up)
	Input.flush_buffered_events()
	if absf(plot.orbit_pivot.y - pivot_y_before_w) > 3.0:
		fail("Pressing W after zooming in snapped orbit_pivot.y from %.2f to %.2f" % [pivot_y_before_w, plot.orbit_pivot.y])
		return
	if not world.frame.has("landscape_secondary_species") or not world.frame.has("landscape_dominant_share"):
		fail("Bridge did not export per-cell heterogeneous species mix arrays")
		return
	if plot.landscape_canopy_deck == null or not plot.landscape_canopy_deck.visible or plot.landscape_canopy_deck.mesh == null:
		fail("Forest Reserve seamless terrain-conformal canopy deck is missing or hidden")
		return
	if plot.landscape_tier0_instance_count("broadleaf") <= 0:
		fail("Forest Reserve landscape canopy broadleaf chunks are empty or hidden")
		return
	if plot.landscape_tier0_instance_count("araucaria") <= 0:
		fail("Forest Reserve missing distinct Araucaria guild canopy layer")
		return
	if not plot.landscape_specimens.is_empty():
		fail("Aerial Forest Reserve should hold 0 Tier 2 Specimen nodes, found %d" % plot.landscape_specimens.size())
		return
	var t1_aerial: int = plot.landscape_tier1_broadleaf.multimesh.visible_instance_count + plot.landscape_tier1_araucaria.multimesh.visible_instance_count + plot.landscape_tier1_pioneer.multimesh.visible_instance_count
	if t1_aerial != 0:
		fail("Aerial Forest Reserve should hold 0 Tier 1 trees, found %d" % t1_aerial)
		return
	if plot.terrain_relief < 50.0:
		fail("Forest Reserve did not build watershed terrain relief (relief=%.1f m)" % plot.terrain_relief)
		return
	# Verify 3-tier zoom-adaptive LOD & frustum culling across mid zoom (Tier 1), close zoom (Tier 2 Specimens), and zoom-out release.
	var mid_e := 5000.0
	var mid_n := 5000.0
	var mid_y: float = plot._terrain_height_at(mid_e, mid_n)
	plot.orbit_pivot = Vector3(mid_e, mid_y, -mid_n)
	plot.orbit_distance = 260.0
	plot.orbit_pitch = -0.45
	plot._update_orbit_camera()
	await process_frame
	var t1_mid: int = plot.landscape_tier1_broadleaf.multimesh.visible_instance_count + plot.landscape_tier1_araucaria.multimesh.visible_instance_count + plot.landscape_tier1_pioneer.multimesh.visible_instance_count
	if t1_mid <= 0 or t1_mid >= 2800:
		fail("Mid-zoom Forest Reserve (260 m) expected frustum-culled Tier 1 trees in 1..2799, got %d" % t1_mid)
		return
	var fade_chunks_mid: int = plot.landscape_tier0_fade_chunk_count()
	if fade_chunks_mid <= 0 or fade_chunks_mid >= plot.landscape_tier0_chunks.size():
		fail("Mid-zoom Forest Reserve should fade only nearby chunks while keeping distant chunks opaque (got %d/%d)" % [fade_chunks_mid, plot.landscape_tier0_chunks.size()])
		return
	# Verify steep pitch at 360 m 3D distance still engages Tier 1 + selective fade (not gated by camera height).
	plot.orbit_distance = 360.0
	plot.orbit_pitch = -1.42
	plot._update_orbit_camera()
	await process_frame
	var t1_steep: int = plot.landscape_tier1_broadleaf.multimesh.visible_instance_count + plot.landscape_tier1_araucaria.multimesh.visible_instance_count + plot.landscape_tier1_pioneer.multimesh.visible_instance_count
	if t1_steep <= 0 or plot.landscape_tier0_fade_chunk_count() <= 0:
		fail("Steep pitch at 360 m 3D distance failed to engage Tier 1 and selective Tier-0 fade")
		return
	plot.orbit_distance = 28.0
	plot.orbit_pitch = -0.25
	plot._update_orbit_camera()
	await process_frame
	if plot.landscape_specimens.is_empty() or plot.landscape_specimens.size() > plot.detail_limit:
		fail("Close-zoom Forest Reserve (28 m) expected 1..%d Tier 2 Specimens, got %d" % [plot.detail_limit, plot.landscape_specimens.size()])
		return
	if not plot.ground_shadows.visible or plot.ground_shadows.multimesh.visible_instance_count <= 0:
		fail("Close-zoom Forest Reserve did not activate ground contact shadows")
		return
	if plot.field_patches.is_empty() or not (plot.field_patches[0].surface.material_override is ShaderMaterial):
		fail("Natural Forest Reserve ground should use the distance-adaptive multi-scale ground shader")
		return
	if plot.landscape_ferns == null or not plot.landscape_ferns.visible or plot.landscape_ferns.multimesh.visible_instance_count <= 0:
		fail("Close-zoom Forest Reserve (28 m) did not activate 3D forest-floor ferns")
		return
	# Verify shallow grazing pitch at 9.5 km 3D distance keeps all chunks opaque Early-Z and distant chunks coarse
	# (only the single foreground corner chunk within 3.4 km promotes; never tricked by low camera height).
	plot.orbit_distance = 9500.0
	plot.orbit_pitch = -0.08
	plot._update_orbit_camera()
	await process_frame
	if plot.landscape_tier0_fade_chunk_count() != 0 or plot.sun.shadow_enabled or plot.landscape_tier0_instance_count() > 3500:
		fail("Shallow grazing view at 9.5 km 3D distance should stay opaque and mostly coarse (fade=%d shadows=%s inst=%d)" % [plot.landscape_tier0_fade_chunk_count(), str(plot.sun.shadow_enabled), plot.landscape_tier0_instance_count()])
		return
	if plot.landscape_ferns.multimesh.visible_instance_count != 0 or plot.landscape_floor_logs.multimesh.visible_instance_count != 0:
		fail("Zooming out from Forest Reserve did not release 3D forest-floor ferns/logs")
		return
	plot.orbit_pitch = -0.52
	plot._update_orbit_camera()
	await process_frame
	if not plot.landscape_specimens.is_empty():
		fail("Zooming back out from Forest Reserve leaked %d Tier 2 Specimens" % plot.landscape_specimens.size())
		return
	var t1_after: int = plot.landscape_tier1_broadleaf.multimesh.visible_instance_count + plot.landscape_tier1_araucaria.multimesh.visible_instance_count + plot.landscape_tier1_pioneer.multimesh.visible_instance_count
	if t1_after != 0:
		fail("Zooming back out from Forest Reserve left %d Tier 1 trees active" % t1_after)
		return
	if not bar.telemetry.text.contains("ha"):
		fail("Forest Reserve telemetry did not switch to landscape ha / Mg readout: " + bar.telemetry.text)
		return
	if not ed.studio_bar.overlay_buttons.has("age") or ed.studio_bar.more_overlays.visible:
		fail("Landscape overlay bar should promote Stand Age directly and hide empty More menu")
		return
	for ov in ["biomass", "water", "fuel", "age", "natural"]:
		ed._on_overlay_requested(ov)
		await process_frame
	var ls_start: int = int(world.frame.at)
	ed.seek_to(ls_start + 5 * 31536000)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == ls_start + 5 * 31536000, 20000):
		fail("10,000 ha Forest Reserve failed to advance 5 years")
		return
	var ls_cell: Dictionary = world.bridge.landscape_cell_details(1225)
	if ls_cell.is_empty() or not ls_cell.has("cohorts") or str(ls_cell.get("soil_name", "")).is_empty():
		fail("landscape_cell_details returned incomplete data: " + str(ls_cell))
		return
	ed.inspect_target({"kind": "ground", "east": 5000.0, "north": 5000.0, "point": Vector3(5000.0, 0.0, -5000.0)})
	await process_frame
	if not ed.inspector.visible or not ed.selected_ring.visible:
		fail("Forest Reserve ground cell click did not open cell inspector with highlight")
		return
	# Verify interactive terrain elevation & soil-class sculpting on 10,000 ha Forest Reserve!
	var ls_orig_relief: float = ed.sculptor.terrain_relief_m()
	var ls_orig_h: float = plot._terrain_height_at(5000.0, 5000.0)
	if ls_orig_relief < 10.0 or world.layout.terrain.is_empty():
		fail("Forest Reserve should load real engine watershed terrain (relief=%.2f)" % ls_orig_relief)
		return
	ed.show_page("Site")
	await process_frame
	ed.sculptor.mode = "elevation"
	ed.sculptor.elev_tool = "raise"
	ed.sculptor.brush_radius_m = 600.0
	ed.sculptor.elev_strength_m = 80.0
	ed._apply_sculpt_stroke(5000.0, 5000.0, 1.0)
	var ls_live_h: float = plot._terrain_height_at(5000.0, 5000.0)
	if ls_live_h <= ls_orig_h + 40.0 or not ed.sculptor.dirty:
		fail("Live landscape elevation brush did not raise Forest Reserve peak (orig=%.1f, live=%.1f)" % [ls_orig_h, ls_live_h])
		return
	if absf(ed.selected_ring.position.y - (ls_live_h + maxf(0.04, float(plot.field_cell_m) * 0.003))) > 1.0:
		fail("Landscape selection ring did not follow elevated peak")
		return
	ed.sculptor.mode = "soil"
	ed.sculptor.target_soil_class = 2
	ed._apply_sculpt_stroke(1000.0, 1000.0, 1.0)
	# Also verify heterogeneous forest composition brush (Clear Gap + Multi-Species Replace) & per-cell cohort editing!
	ed.sculptor.mode = "forest"
	ed._ensure_landscape_cohorts_loaded()
	ed.sculptor.forest_tool = "clear"
	ed.sculptor.brush_radius_m = 150.0
	ed._apply_sculpt_stroke(1500.0, 1500.0, 1.0) # cell (7, 7)
	ed.sculptor.forest_tool = "replace"
	ed.sculptor.forest_species_enabled.assign([true, true, true, false])
	ed.sculptor.forest_age_years = 60
	ed.sculptor.forest_stems_per_ha = 240.0
	ed._apply_sculpt_stroke(2300.0, 2300.0, 1.0) # cell (11, 11)
	ed.sculptor.add_cohort_to_cell(1225, 0, 95, 80.0)
	ed.sculptor.add_cohort_to_cell(1225, 1, 50, 90.0)
	ed.sculptor.add_cohort_to_cell(1225, 3, 15, 70.0)
	if not plot._sculpt_composition_preview:
		fail("Forest composition brush did not activate live 3D composition preview")
		return
	ed._apply_sculpt_changes()
	if not ed.last_notice.begins_with("Applied"):
		fail("Applying sculpted Forest Reserve failed: " + ed.last_notice)
		return
	if not await wait_frame(world, 25000):
		fail("Applying sculpted Forest Reserve terrain & soil classes did not reload cleanly")
		return
	var ls_applied_h: float = plot._terrain_height_at(5000.0, 5000.0)
	if absf(ls_applied_h - ls_live_h) > 1.0 or not bool(world.layout.get("has_topographic_runoff", false)):
		fail("Reloaded Forest Reserve lost sculpted elevation or watershed runoff (live=%.1f, applied=%.1f)" % [ls_live_h, ls_applied_h])
		return
	var ls_applied_det: Dictionary = world.bridge.landscape_cell_details(1225)
	if absf(float(ls_applied_det.get("elevation_m", 0.0)) - ls_applied_h) > 20.0:
		fail("Landscape cell inspector elevation_m mismatch after Apply: " + str(ls_applied_det))
		return
	var ls_1225_species: Dictionary = {}
	for c_d: Dictionary in ls_applied_det.get("cohorts", []):
		ls_1225_species[int(c_d.species)] = true
	if ls_1225_species.size() < 3:
		fail("Cell 1225 did not persist heterogeneous >=3 species cohorts after Apply: " + str(ls_applied_det.get("cohorts", [])))
		return
	var ls_cleared_det: Dictionary = world.bridge.landscape_cell_details(7 * 50 + 7)
	if int(ls_cleared_det.get("total_stems", -1)) != 0:
		fail("Cleared forest gap cell (7, 7) still had %d stems after Apply" % int(ls_cleared_det.get("total_stems", -1)))
		return
	var ls_mixed_det: Dictionary = world.bridge.landscape_cell_details(11 * 50 + 11)
	var ls_mixed_sp: Dictionary = {}
	for c_d: Dictionary in ls_mixed_det.get("cohorts", []):
		ls_mixed_sp[int(c_d.species)] = true
	if ls_mixed_sp.size() != 3:
		fail("Replaced 3-species heterogeneous cell (11, 11) expected 3 species, got %d" % ls_mixed_sp.size())
		return
	var ls_painted_det: Dictionary = world.bridge.landscape_cell_details(5 * 50 + 5)
	if int(ls_painted_det.get("soil_class", -1)) != 2:
		fail("Landscape painted soil class did not persist after Apply (got %s)" % str(ls_painted_det.get("soil_class")))
		return
	ed.show_page("Scene")
	await process_frame

	# 16. Verify interactive Site Terrain & Soil Sculptor (plants & solid buildings follow live, Discard restores, and Apply reloads cleanly).
	var gd_err: String = world.load_preset("residential_garden")
	if not gd_err.is_empty() or not await wait_frame(world, 20000):
		fail("Residential Botanical Garden failed to open: " + gd_err)
		return
	var orig_relief: float = ed.sculptor.terrain_relief_m()
	var test_plant: Dictionary = world.frame.plants[0]
	var test_pid: int = int(test_plant.id)
	var test_pe: float = float(test_plant.east_m)
	var test_pn: float = float(test_plant.north_m)
	var orig_py: float = float(test_plant.position.y)
	var orig_b0: Dictionary = world.layout.buildings[0]
	var orig_b0_top: float = maxf(float(orig_b0.a.y), float(orig_b0.b.y))
	var orig_b0_rect := Rect2(
		minf(float(orig_b0.a.x), float(orig_b0.b.x)),
		minf(-float(orig_b0.a.z), -float(orig_b0.b.z)),
		absf(float(orig_b0.b.x) - float(orig_b0.a.x)),
		absf(float(orig_b0.b.z) - float(orig_b0.a.z)),
	)
	var SiteSculptorCls = preload("res://site_sculptor.gd")
	var orig_b0_range: Vector2 = SiteSculptorCls.footprint_elevation_range(ed.sculptor.orig_heights, ed.sculptor.cols, ed.sculptor.rows, ed.sculptor.cell_m, orig_b0_rect)
	var orig_b0_h_above: float = orig_b0_top - orig_b0_range.y
	ed.inspect_target({"kind": "plant", "id": test_pid, "east": test_pe, "north": test_pn})
	await process_frame
	ed.show_page("Site")
	await process_frame
	ed.sculptor.mode = "elevation"
	ed.sculptor.elev_tool = "raise"
	ed.sculptor.elev_strength_m = 2.5
	ed._apply_sculpt_stroke(test_pe, test_pn, 1.0)
	ed._apply_sculpt_stroke(orig_b0_rect.get_center().x, orig_b0_rect.get_center().y, 1.0)
	var live_ground_p: float = plot._terrain_height_at(test_pe, test_pn)
	var live_py: float = float(world.frame.plants[0].position.y)
	if live_ground_p <= orig_py + 1.0 or absf(live_py - live_ground_p) > 0.02:
		fail("Live sculpted plant did not follow elevated ground (orig=%.2f, terrain=%.2f, plant=%.2f)" % [orig_py, live_ground_p, live_py])
		return
	if plot.specimens.has(test_pid) and absf(float(plot.specimens[test_pid].position.y) - live_ground_p) > 0.02:
		fail("Live 3D Specimen node did not follow elevated ground (terrain=%.2f, node=%.2f)" % [live_ground_p, float(plot.specimens[test_pid].position.y)])
		return
	if ed.selected_ring.visible and absf(ed.selected_ring.position.y - (live_ground_p + 0.035)) > 0.02:
		fail("Selection ring did not follow elevated plant (terrain=%.2f, ring=%.2f)" % [live_ground_p, ed.selected_ring.position.y])
		return
	var b0_live_mesh := plot.static_buildings.get_child(0) as MeshInstance3D
	var b0_live_range: Vector2 = SiteSculptorCls.footprint_elevation_range(ed.sculptor.draft_heights, ed.sculptor.cols, ed.sculptor.rows, ed.sculptor.cell_m, orig_b0_rect)
	var b0_live_top: float = b0_live_mesh.position.y + (b0_live_mesh.mesh as BoxMesh).size.y * 0.5
	var b0_live_base: float = b0_live_mesh.position.y - (b0_live_mesh.mesh as BoxMesh).size.y * 0.5
	if absf(b0_live_top - (b0_live_range.y + orig_b0_h_above)) > 0.03 or b0_live_base > b0_live_range.x + 0.01:
		fail("Live building did not seat cleanly on sculpted slope (base=%.2f, top=%.2f, terrain=[%.2f..%.2f], h_above=%.2f)" % [b0_live_base, b0_live_top, b0_live_range.x, b0_live_range.y, orig_b0_h_above])
		return
	# Verify Discard restores both plant and building back to original elevations.
	ed._discard_sculpt_changes()
	await process_frame
	if absf(float(world.frame.plants[0].position.y) - orig_py) > 0.02:
		fail("Discard did not restore plant elevation (orig=%.2f, now=%.2f)" % [orig_py, float(world.frame.plants[0].position.y)])
		return
	# Re-sculpt elevation + soil capacity + wetness and Apply reload from Rust engine.
	ed.sculptor.mode = "elevation"
	ed.sculptor.elev_tool = "raise"
	ed.sculptor.elev_strength_m = 2.5
	ed._apply_sculpt_stroke(test_pe, test_pn, 1.0)
	ed._apply_sculpt_stroke(orig_b0_rect.get_center().x, orig_b0_rect.get_center().y, 1.0)
	ed.sculptor.mode = "soil"
	ed.sculptor.soil_tool = "capacity"
	ed.sculptor.target_capacity_mm = 110.0
	ed._apply_sculpt_stroke(12.0, 8.0, 1.0)
	ed.sculptor.soil_tool = "wetness"
	ed.sculptor.target_wetness_pct = 88.0
	ed._apply_sculpt_stroke(12.0, 8.0, 1.0)
	if not ed.sculptor.dirty or ed.sculptor.terrain_relief_m() <= orig_relief + 0.5:
		fail("Site sculptor did not modify terrain relief cleanly (orig=%.2f, now=%.2f)" % [orig_relief, ed.sculptor.terrain_relief_m()])
		return
	ed._apply_sculpt_changes()
	if not ed.last_notice.begins_with("Applied"):
		fail("Applying sculpted site terrain & soil failed: " + ed.last_notice)
		return
	if not await wait_frame(world, 20000):
		fail("Applying sculpted site terrain & soil did not reload cleanly")
		return
	if ed.sculptor.terrain_relief_m() <= orig_relief + 0.5 or not bool(world.layout.get("has_topographic_runoff", false)):
		fail("Reloaded sculpted site lost relief or topographic runoff")
		return
	var applied_ground_p: float = plot._terrain_height_at(test_pe, test_pn)
	var applied_py: float = float(world.frame.plants[0].position.y)
	if applied_py <= orig_py + 1.0 or absf(applied_py - applied_ground_p) > 0.03:
		fail("Reloaded engine plant did not match sculpted terrain (orig=%.2f, terrain=%.2f, plant=%.2f)" % [orig_py, applied_ground_p, applied_py])
		return
	var applied_b0: Dictionary = world.layout.buildings[0]
	var applied_b0_base: float = minf(float(applied_b0.a.y), float(applied_b0.b.y))
	var applied_b0_top: float = maxf(float(applied_b0.a.y), float(applied_b0.b.y))
	var applied_b0_range: Vector2 = SiteSculptorCls.footprint_elevation_range(ed.sculptor.orig_heights, ed.sculptor.cols, ed.sculptor.rows, ed.sculptor.cell_m, orig_b0_rect)
	if absf(applied_b0_top - (applied_b0_range.y + orig_b0_h_above)) > 0.03 or applied_b0_base > applied_b0_range.x + 0.01:
		fail("Reloaded engine building did not persist seated roof/plinth (base=%.2f, top=%.2f, terrain=[%.2f..%.2f], h_above=%.2f)" % [applied_b0_base, applied_b0_top, applied_b0_range.x, applied_b0_range.y, orig_b0_h_above])
		return

	# 17. Verify Studio Settings defaults (1920x1080 fullscreen), persistence, and live apply.
	var Settings = preload("res://studio_settings.gd")
	var def_cfg: Dictionary = Settings.DEFAULTS
	if str(def_cfg.window_mode) != "fullscreen" or int(def_cfg.resolution_w) != 1920 or int(def_cfg.resolution_h) != 1080:
		fail("StudioSettings default must be fullscreen 1920x1080")
		return
	ed._on_project_action("settings")
	await process_frame
	if not ed.settings_dialog.visible:
		fail("Settings dialog did not open from ECOSIM menu action")
		return
	ed.settings_dialog.detail_picker.select(0) # Low detail preset
	ed.settings_dialog.sward_check.button_pressed = false
	ed.settings_dialog.speed_spin.value = 12.0
	ed.settings_dialog._apply_and_save()
	await process_frame
	if ed.settings_dialog.visible or plot.detail_limit != 24 or plot.enable_sward or not is_equal_approx(plot.base_pan_speed, 12.0):
		fail("Applying Settings did not update viewport LOD/sward/speed live")
		return
	Settings.reset_defaults()
	Settings.apply_to_plot(plot)

	# 18. Practitioner UX & Biology Upgrades: Clonal Sward spread, Mow/Mulch, Pattern Plant,
	# Autonomous Germination, Live Analytics Drawer + CSV/BOM export, and Mid-Run Landscape Interventions!
	var rg_err: String = world.load_preset("residential_garden")
	if not rg_err.is_empty() or not await wait_frame(world, 20000):
		fail("Residential Botanical Garden reload failed: " + rg_err)
		return
	if not world.frame.has("groundcover_cover") or float(world.frame.get("groundcover_biomass_mol_c", 0.0)) <= 0.0:
		fail("Residential Garden missing live clonal-sward groundcover_cover / biomass")
		return
	ed._on_overlay_requested("groundcover")
	await process_frame
	if plot.overlay_mode != "groundcover" or not ed.overlay_legend.visible:
		fail("Turf (groundcover) diagnostic overlay did not activate")
		return
	ed._on_overlay_requested("natural")
	# Advance 35 days and verify clonal turf biomass & cover spread autonomously across sunlit cells!
	var gc_bio_0: float = float(world.frame.groundcover_biomass_mol_c)
	var rg_t0: int = int(world.frame.at)
	var rg_t1: int = rg_t0 + 35 * 86400
	ed.seek_to(rg_t1)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == rg_t1, 20000):
		fail("Residential Garden failed to advance 35 days")
		return
	var gc_bio_1: float = float(world.frame.groundcover_biomass_mol_c)
	if gc_bio_1 <= gc_bio_0 * 1.15:
		fail("Clonal turf sward did not spread/grow over 35 days (%.2f -> %.2f mol C)" % [gc_bio_0, gc_bio_1])
		return
	# Verify Plant Inspector plain-English diagnosis line on a live plant.
	var rg_p0: Dictionary = world.frame.plants[0]
	var diag_res: Array = ed._plant_diagnosis(rg_p0)
	if str(diag_res[0]).is_empty():
		fail("Plant diagnosis returned empty message")
		return
	# Apply MowGround (mulch-mow) and ApplyMulch via ground inspector actions.
	ed.inspect_target({"kind": "ground", "east": 12.0, "north": 8.0, "point": Vector3(12.0, 0.0, -8.0)})
	ed.select_action("Mow")
	await process_frame
	var mow_cells: Array = ed._cells_in_radius(12.0, 8.0, 3.0, int(world.layout.columns), int(world.layout.rows), float(world.layout.cell_m))
	ed.apply_events({"kind": "mow_ground", "cells": mow_cells, "target_height_m": 0.04, "remove_clippings": false}, "Test mow")
	if not await wait_frame(world, 20000):
		fail("MowGround action failed to complete")
		return
	if not world.frame.managed or float(world.frame.get("groundcover_mulch_mol_c", 0.0)) <= 0.0:
		fail("Mulch-mowing did not create Managed branch or deposit surface mulch")
		return
	var mulch_before_add: float = float(world.frame.groundcover_mulch_mol_c)
	ed.apply_events({"kind": "apply_mulch", "cells": mow_cells, "mol_c_per_m2": 95.0}, "Test mulch")
	if not await wait_frame(world, 20000):
		fail("ApplyMulch action failed to complete")
		return
	if float(world.frame.groundcover_mulch_mol_c) <= mulch_before_add + 50.0:
		fail("ApplyMulch did not increase surface mulch stock")
		return
	# Pattern Plant (Alley Rows) inside a drawn Area footprint.
	ed.show_page("Area")
	await process_frame
	var area_cells: Array = []
	for gy in range(2, 7):
		for gx in range(3, 10):
			area_cells.append(gy * int(world.layout.columns) + gx)
	ed.sketch.replace_cells(area_cells)
	ed.preparing_treatment = true
	ed.area_mode = 3
	ed.pattern_kind = "rows"
	ed.pattern_row_spacing_m = 2.5
	ed.pattern_col_spacing_m = 2.5
	ed.show_page("Area")
	await process_frame
	var pat_pts: Array[Vector2] = ed._compute_pattern_points()
	if pat_pts.size() < 3:
		fail("Pattern Plant (Alley Rows) computed too few planting spots: %d" % pat_pts.size())
		return
	var plants_before_pat: int = world.frame.plants.size()
	ed._apply_pattern_plant()
	if not await wait_frame(world, 20000):
		fail("Pattern Plant failed to apply")
		return
	var after_pat_at: int = int(world.frame.state_at) + int(world.layout.step)
	ed.seek_to(after_pat_at)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == after_pat_at, 20000):
		fail("Failed to step forward after Pattern Plant")
		return
	if world.frame.plants.size() < plants_before_pat + 3:
		fail("Pattern Plant did not transplant new plants (%d -> %d)" % [plants_before_pat, world.frame.plants.size()])
		return
	# Verify Analytics Drawer (G), Baseline vs Managed capture, CSV export, Planting BOM report, and Esc dismissal.
	ed.toggle_analytics()
	await process_frame
	if not ed.analytics_drawer.visible:
		fail("Analytics Drawer did not open")
		return
	var csv_txt: String = ed.analytics_drawer.build_csv()
	if not csv_txt.contains("baseline,") or not csv_txt.contains("managed,") or not csv_txt.contains("turf_cover_pct"):
		fail("Analytics CSV missing baseline/managed series or turf column: " + csv_txt.left(200))
		return
	var bom_txt: String = ed.analytics_drawer.build_bom_report(str(world.active_label), world.layout, world.frame)
	if not bom_txt.contains("Planting Bill of Materials") or not bom_txt.contains("Clonal Turf Cover") or not bom_txt.contains(" (Tree)"):
		fail("Planting BOM report missing expected sections or species-resolved tree rows: " + bom_txt.left(400))
		return
	var esc_g := InputEventKey.new()
	esc_g.keycode = KEY_ESCAPE
	esc_g.pressed = true
	root.push_input(esc_g)
	await process_frame
	if ed.analytics_drawer.visible:
		fail("Esc did not dismiss Analytics Drawer cleanly")
		return

	# 19. Verify autonomous seed germination on starter site after Action::Sow!
	var sow_area_cells: Array = [3 * int(world.layout.columns) + 4, 3 * int(world.layout.columns) + 5]
	ed.sketch.replace_cells(sow_area_cells)
	ed.area_mode = 0
	ed.rate.text = "15"
	ed.carbon.text = "0.002"
	ed.sow_area()
	if not await wait_frame(world, 20000):
		fail("Area sowing failed before germination check")
		return
	var germ_t: int = int(world.frame.at) + 30 * 86400
	ed.seek_to(germ_t)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == germ_t, 25000):
		fail("Failed to advance 30 days for autonomous germination check")
		return
	if int(world.frame.get("recruited", 0)) <= 0:
		fail("Sown seeds did not autonomously germinate over 30 days (recruited=%d, seeds=%d)" % [int(world.frame.get("recruited", 0)), int(world.frame.get("seed_count", 0))])
		return

	# 20. Verify mid-run t > 0 Landscape Management (Firebreak + Selective Thin) via Area & Site Manage tabs!
	ed._on_overlay_requested("groundcover")
	var fr2_err: String = world.load_preset("forest_reserve_landscape")
	if not fr2_err.is_empty() or not await wait_frame(world, 20000):
		fail("Forest Reserve reload failed for mid-run intervention test: " + fr2_err)
		return
	if plot.overlay_mode != "natural" or bar.active_overlay != "natural":
		fail("Reloading landscape did not reset invalid site overlay or sync studio bar (plot=%s bar=%s)" % [plot.overlay_mode, bar.active_overlay])
		return
	var fr2_y3: int = int(world.frame.at) + 3 * 31536000
	ed.seek_to(fr2_y3)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == fr2_y3, 20000):
		fail("Forest Reserve failed to advance 3 years")
		return
	ed.show_page("Area")
	await process_frame
	ed.sketch.replace_cells([1225, 1226, 1275, 1276])
	ed.preparing_treatment = true
	ed.ls_area_mode = 2 # Cut Firebreak
	ed._apply_area_landscape_manage()
	if not await wait_frame(world, 20000):
		fail("Mid-run Landscape CutFirebreak failed")
		return
	if not world.frame.managed:
		fail("Mid-run Landscape CutFirebreak did not create a Managed branch")
		return
	var fb_det: Dictionary = world.bridge.landscape_cell_details(1225)
	if int(fb_det.get("total_stems", -1)) != 0:
		fail("Mid-run CutFirebreak did not clear stems in cell 1225 (got %d)" % int(fb_det.get("total_stems", -1)))
		return
	ed.show_page("Site")
	ed.sculptor.mode = "manage"
	ed.ls_manage_tool = "thin"
	ed.ls_thin_pct = 50
	ed.sculptor.brush_radius_m = 250.0
	ed._apply_landscape_manage_brush(2000.0, 2000.0)
	if not await wait_frame(world, 20000):
		fail("Mid-run Landscape Manage brush (SelectiveThin) failed")
		return
	var ls_csv: String = ed.analytics_drawer.build_csv()
	if not ls_csv.contains("biomass_mg_c_ha") or not ls_csv.contains("managed,"):
		fail("Landscape Analytics CSV missing biomass/managed columns")
		return

	# 21. Verify unified Timeline & Parallel Branch Studio: Split/Expanded modes, parallel multi-branch
	# execution with per-branch pause, auto-fork on past edit, zoom/fit, rename, multi-branch Analytics,
	# leaf/subtree delete, and Baseline protection.
	var tl_rg_err: String = world.load_preset("residential_garden")
	if not tl_rg_err.is_empty() or not await wait_frame(world, 20000):
		fail("Residential garden reload failed for Parallel Timeline Studio test: " + tl_rg_err)
		return
	ed.set_timeline_open(true)
	await process_frame
	await process_frame
	if not ed.timeline.visible or ed.timeline.expanded_mode:
		fail("Timeline Studio should open in Split Mode by default")
		return
	var vp_rect: Rect2 = root.get_visible_rect()
	var split_rect: Rect2 = ed.timeline.get_global_rect()
	var pill_rect: Rect2 = ed.time_bar.get_global_rect()
	if split_rect.end.y > pill_rect.position.y + 1.0 or split_rect.position.y < vp_rect.size.y * 0.25:
		fail("Split Timeline Studio geometry invalid: split=%s pill=%s" % [str(split_rect), str(pill_rect)])
		return
	ed.timeline.set_expanded_mode(true)
	await process_frame
	await process_frame
	var exp_rect: Rect2 = ed.timeline.get_global_rect()
	if not ed.timeline.expanded_mode or exp_rect.size.y <= split_rect.size.y:
		fail("Expanded Timeline Studio mode should grow taller than Split Mode: split=%s exp=%s" % [str(split_rect), str(exp_rect)])
		return
	ed.timeline.set_expanded_mode(false)
	await process_frame

	# Fork two parallel branches from Baseline at start
	var t_origin: int = int(world.frame.at)
	world.fork_branch("baseline", t_origin, "5 L/day")
	if not await wait_condition(func(): return not world.busy and world.branches_state.get("branches", []).size() == 2, 15000):
		fail("Forking first parallel branch failed")
		return
	var b1_id: String = world.active_branch_id
	world.fork_branch("baseline", t_origin, "10 L/day")
	if not await wait_condition(func(): return not world.busy and world.branches_state.get("branches", []).size() == 3, 15000):
		fail("Forking second parallel branch failed")
		return
	var b2_id: String = world.active_branch_id
	if b1_id == b2_id or b1_id == "baseline" or b2_id == "baseline":
		fail("Forked branches did not get distinct IDs: %s / %s" % [b1_id, b2_id])
		return

	# Pause b1, then run all unpaused branches in parallel forward by 7 days
	world.set_branch_paused(b1_id, true)
	if not await wait_condition(func():
		for raw_b in world.branches_state.get("branches", []):
			var b: Dictionary = raw_b
			if str(b.get("id", "")) == b1_id:
				return bool(b.get("paused", false))
		return false
	, 10000):
		fail("Pausing branch %s did not propagate" % b1_id)
		return
	var par_target: int = t_origin + 7 * 86400
	world.run_parallel_to(par_target)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == par_target, 25000):
		fail("Parallel multi-branch advance failed to reach target")
		return
	var tips_by_id := {}
	for raw_b in world.branches_state.get("branches", []):
		var b: Dictionary = raw_b
		tips_by_id[str(b.get("id", ""))] = int(b.get("tip", 0))
	if int(tips_by_id.get("baseline", 0)) < par_target or int(tips_by_id.get(b2_id, 0)) < par_target:
		fail("Unpaused branches did not advance in parallel to %d: %s" % [par_target, str(tips_by_id)])
		return
	if int(tips_by_id.get(b1_id, 0)) != t_origin:
		fail("Paused branch %s should have stayed frozen at %d (got %d)" % [b1_id, t_origin, int(tips_by_id.get(b1_id, 0))])
		return

	# Verify Analytics Drawer tracks multiple live branches
	if ed.analytics_drawer.series_data.size() < 2:
		fail("Analytics Drawer did not record multi-branch parallel trajectories (got %d)" % ed.analytics_drawer.series_data.size())
		return

	# Auto-fork when editing in the past of already-simulated b2_id
	var past_t: int = t_origin + 2 * 86400
	ed.seek_to(past_t)
	if not await wait_condition(func(): return not world.busy and int(world.frame.at) == past_t, 15000):
		fail("Seeking into past of branch failed before auto-fork check")
		return
	var pre_fork_count: int = world.branches_state.get("branches", []).size()
	ed.inspect_target({"kind": "ground", "east": 2.0, "north": 2.0, "point": Vector3(2.0, 0.0, -2.0)})
	await process_frame
	ed.select_action("Water")
	ed.dose.text = "10"
	ed.water_target()
	if not await wait_condition(func(): return not world.busy and world.branches_state.get("branches", []).size() == pre_fork_count + 1, 20000):
		fail("Editing in the past of a simulated branch did not auto-fork a child branch")
		return
	var child_id: String = world.active_branch_id
	var b2_preserved_tip := 0
	var child_parent_id := ""
	for raw_b in world.branches_state.get("branches", []):
		var b: Dictionary = raw_b
		if str(b.get("id", "")) == b2_id:
			b2_preserved_tip = int(b.get("tip", 0))
		elif str(b.get("id", "")) == child_id:
			child_parent_id = str(b.get("parent_id", ""))
	if b2_preserved_tip < par_target or child_parent_id != b2_id:
		fail("Auto-fork did not preserve parent tip (%d) or parent linkage (%s != %s)" % [b2_preserved_tip, child_parent_id, b2_id])
		return

	# Rename, Zoom/Fit, Switch, Delete leaf & subtree, and protect Baseline
	world.rename_branch(child_id, "Late Irrigation")
	if not await wait_condition(func():
		for raw_b in world.branches_state.get("branches", []):
			var b: Dictionary = raw_b
			if str(b.get("id", "")) == child_id:
				return str(b.get("name", "")) == "Late Irrigation"
		return false
	, 10000):
		fail("Renaming branch failed")
		return
	var span_before: float = ed.timeline.view_end - ed.timeline.view_start
	ed.timeline.zoom_by(0.5)
	if (ed.timeline.view_end - ed.timeline.view_start) >= span_before:
		fail("Timeline zoom_by(0.5) did not zoom in")
		return
	ed.timeline.fit_all()
	world.switch_branch(b1_id, t_origin)
	if not await wait_condition(func(): return not world.busy and world.active_branch_id == b1_id, 15000):
		fail("Switching back to paused branch failed")
		return
	# Delete leaf branch b1_id
	world.delete_branch(b1_id, false)
	if not await wait_condition(func(): return not world.busy and world.branches_state.get("branches", []).size() == 3, 15000):
		fail("Deleting leaf branch failed")
		return
	# Delete b2_id + its child subtree
	world.delete_branch(b2_id, true)
	if not await wait_condition(func(): return not world.busy and world.branches_state.get("branches", []).size() == 1 and world.active_branch_id == "baseline", 15000):
		fail("Deleting branch subtree did not return cleanly to Baseline")
		return
	# Baseline cannot be deleted
	world.delete_branch("baseline", true)
	if not await wait_condition(func(): return not world.busy, 10000):
		fail("Refused Baseline deletion left studio busy")
		return
	if world.branches_state.get("branches", []).size() != 1:
		fail("Baseline branch must be protected from deletion")
		return
	ed.set_timeline_open(false)
	await process_frame

	# 20. Soil Quality, Organic Matter, Desert Sand vs Humus 3D Visuals & Mid-Run AmendSoil
	var sand_bytes: PackedByteArray = Builder.build_scenario_bytes({
		"name": "Desert Sand Verification",
		"biome_id": "desert_arid",
		"columns": 8,
		"rows": 8,
		"cell_m": 2.0,
		"soil_texture": "sand",
		"soil_depth_m": 1.0,
		"initial_wetness": 0.28,
		"fertility": "arid_barren",
		"cover": "bare",
		"start_year": 2024,
	})
	var load_err: String = world.load_scenario_bytes(sand_bytes, "Desert Sand Verification")
	if not load_err.is_empty():
		fail("Desert sand scenario failed to load: " + load_err)
		return
	if not await wait_condition(func(): return not world.busy and not world.frame.is_empty() and str(world.layout.get("soil_texture", "")) == "sand", 15000):
		fail("Desert sand scenario failed to open or export soil_texture='sand'")
		return
	if plot.field_patches.is_empty() or plot.sand_mineral_albedo_tex == null or plot.sand_mineral_normal_tex == null:
		fail("Desert sand 3D procedural sand textures or field patches missing")
		return
	var sand_patch = plot.field_patches[0]
	var sand_px: Color = sand_patch.image.get_pixel(2, 2)
	var sand_prop: Color = sand_patch.prop_image.get_pixel(2, 2)
	if sand_px.r < 0.65 or sand_px.r <= sand_px.b or sand_prop.r < 0.80 or sand_prop.g > 0.12:
		fail("Desert sand ground pixel or soil_prop_tex did not reflect pale arid sand (col=%s prop=%s)" % [str(sand_px), str(sand_prop)])
		return
	var cap_before_arr: PackedFloat64Array = world.frame.get("effective_capacity_m", PackedFloat64Array())
	var org_before_arr: PackedFloat64Array = world.frame.get("active_topsoil_c_m2", PackedFloat64Array())
	var target_cell: int = 2 + 2 * 8
	if target_cell >= cap_before_arr.size() or target_cell >= org_before_arr.size():
		fail("Frame missing effective_capacity_m or active_topsoil_c_m2 arrays")
		return
	var cap_before: float = float(cap_before_arr[target_cell])
	var org_before: float = float(org_before_arr[target_cell])
	# Mid-run compost amendment on cell (2,2) must raise organic C, boost water capacity, and visibly darken soil!
	ed.apply_events({
		"kind": "amend_soil",
		"cells": [target_cell],
		"organic_mol_c_per_m2": 180.0,
		"organic_mg_n_per_m2": 3600,
	}, "Amend desert test cell")
	if not await wait_condition(func():
		if world.busy or world.frame.is_empty():
			return false
		var arr: PackedFloat64Array = world.frame.get("active_topsoil_c_m2", PackedFloat64Array())
		return target_cell < arr.size() and float(arr[target_cell]) > org_before + 100.0
	, 15000):
		fail("Mid-run AmendSoil did not raise active_topsoil_c_m2 on amended desert cell")
		return
	var cap_after: float = float(world.frame.effective_capacity_m[target_cell])
	if cap_after <= cap_before + 0.003:
		fail("Mid-run AmendSoil did not boost effective surface water capacity (%.4f -> %.4f m)" % [cap_before, cap_after])
		return
	var amended_px: Color = sand_patch.image.get_pixel(2, 2)
	var amended_prop: Color = sand_patch.prop_image.get_pixel(2, 2)
	var unamended_px: Color = sand_patch.image.get_pixel(6, 6)
	if amended_px.get_luminance() >= unamended_px.get_luminance() - 0.14:
		fail("Amended compost cell did not visibly darken relative to bare sand (amended=%s vs sand=%s)" % [str(amended_px), str(unamended_px)])
		return
	if amended_prop.g < 0.85 or amended_prop.r >= sand_prop.r - 0.35:
		fail("Amended cell soil_prop_tex did not shift from sand to rich humus (prop=%s)" % str(amended_prop))
		return
	# Verify 'organic' analytical overlay switches cleanly and reports a valid legend.
	ed._on_overlay_requested("organic")
	await process_frame
	if plot.overlay_mode != "organic" or str(plot.last_overlay_legend.get("mode", "")) != "organic":
		fail("Organic Matter analytical overlay did not activate cleanly")
		return
	ed._on_overlay_requested("natural")
	await process_frame

	if had_recent_file:
		var wf_end := FileAccess.open(Builder.RECENT_PATH, FileAccess.WRITE)
		if wf_end != null:
			wf_end.store_string(saved_recent_text)
			wf_end.close()
	else:
		Builder.clear_recent()

	print("EcoSim Studio Start Screen, Settings (1920x1080 Fullscreen), 4-tab Project Creator, WGS 84 Polygon & GeoJSON, 5 Multi-Scale Scenarios (Garden to 10,000 ha Forest Reserve), Clonal Grass Spread, Autonomous Germination, Mow/Mulch, Pattern Plant, Live Analytics & CSV/BOM Export, Mid-Run Landscape Interventions, Site Sculptor, Unbounded Timeline, and Parallel Branch Timeline Studio verified.")
	quit(0)
