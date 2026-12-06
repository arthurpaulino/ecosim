extends SceneTree

func _initialize() -> void:
	check.call_deferred()

func settled(scene,at: int,managed: bool) -> bool:
	var until:=Time.get_ticks_msec()+15000
	while Time.get_ticks_msec()<until:
		await process_frame
		if not scene.busy and not scene.frame.is_empty() and scene.frame.at==at and scene.frame.managed==managed and scene.world_tools.pending.is_empty():
			return true
	printerr("Timed out at ",at," / ",managed," · ",scene.world_tools.last_notice)
	return false

func fail(reason: String) -> void:
	printerr(reason)
	quit(1)

func key(code: Key) -> void:
	var e:=InputEventKey.new()
	e.keycode=code
	e.pressed=true
	root.push_input(e)

func hold_key(code: Key, down: bool) -> void:
	var event:=InputEventKey.new()
	event.keycode=code
	event.physical_keycode=code
	event.pressed=down
	Input.parse_input_event(event)
	Input.flush_buffered_events()

func click_at(point: Vector2, button:=MOUSE_BUTTON_LEFT) -> void:
	for pressed in [true,false]:
		var event:=InputEventMouseButton.new()
		event.position=point
		event.global_position=point
		event.button_index=button
		event.pressed=pressed
		root.push_input(event,true)

func motion(point: Vector2) -> void:
	var event:=InputEventMouseMotion.new()
	event.position=point
	event.global_position=point
	event.screen_relative=Vector2(18,7)
	root.push_input(event,true)

func check_pointer(scene,plant: Dictionary) -> bool:
	var editor=scene.world_tools
	var plot=scene.get_node("%Plot3D")
	var camera: Camera3D=plot.camera
	var stem: Vector3=plant.position+Vector3.UP*plant.height_m*0.52
	plot.orbit_pivot = stem + Vector3(-1.0, 0.0, 0.0)
	plot.orbit_distance = 3.0
	plot.orbit_yaw = 0.0
	plot.orbit_pitch = -0.15
	plot._update_orbit_camera()
	var pose:=camera.transform
	var pivot0: Vector3 = plot.orbit_pivot
	var pixel: Vector2=camera.unproject_position(stem)*plot.size/camera.get_viewport().get_visible_rect().size
	if plot.aim().get("id")==plant.id:
		return false
	motion(pixel)
	if editor.panel.visible or not editor.tools_button.visible or not camera.transform.is_equal_approx(pose):
		return false
	# HUD controls keep FOCUS_NONE so WASD pans the Orbit camera cleanly without activating buttons.
	if editor.tools_button.focus_mode != Control.FOCUS_NONE:
		printerr("Tools button should keep FOCUS_NONE")
		return false
	hold_key(KEY_W,true)
	plot._process(0.1)
	hold_key(KEY_W,false)
	if plot.orbit_pivot.z >= pivot0.z or editor.panel.visible:
		printerr("Orbit WASD did not pan North independently of HUD focus")
		return false
	plot.orbit_pivot = pivot0
	plot._update_orbit_camera()
	click_at(pixel)
	if editor.target.get("id")!=plant.id or not editor.inspector.visible or editor.panel.visible:
		printerr("Pointer missed off-center plant at ",pixel)
		return false
	if editor.inspection_readout==null or not editor.inspection_readout.text.contains("Cumulative water"):
		printerr("A single plant click should show its readings in the selection card")
		return false
	await process_frame
	var water: Array=editor.inspector.body.find_children("*","Button",true,false).filter(func(b): return b.text=="Water")
	if water.size()!=1:
		printerr("Missing watering tool for the selected plant")
		return false
	click_at(water[0].get_global_rect().get_center())
	if editor.panel.visible or not editor.inspector.is_ancestor_of(editor.dose) or not editor.inspection_readout.is_visible_in_tree():
		printerr("Watering controls should open alongside the plant readings")
		return false
	click_at(editor.tools_button.get_global_rect().get_center())
	await process_frame
	if editor.page_buttons.has("Selection") or not editor.inspector.is_ancestor_of(editor.dose):
		printerr("Opening general tools displaced the selected plant's controls")
		return false
	var tabs=editor.panel.nav
	for tab in tabs.get_children():
		if tab is Button and tab.text=="Views":
			click_at(tab.get_global_rect().get_center())
	if editor.page!="Views" or editor.target.get("id")!=plant.id or not editor.inspector.visible:
		printerr("Overlay click reached the world or failed to open Views")
		return false
	key(KEY_TAB)
	if editor.panel.visible or not editor.inspector.visible:
		return false
	click_at(editor.tools_button.get_global_rect().get_center())
	if not editor.panel.visible:
		return false
	key(KEY_ESCAPE)
	if editor.panel.visible or editor.inspector.visible:
		return false
	key(KEY_TAB)
	if not editor.panel.visible:
		return false
	key(KEY_TAB)
	return not editor.panel.visible

func polygon(map,coords: Array) -> void:
	for v: Vector2 in coords:
		var e:=InputEventMouseButton.new()
		e.button_index=MOUSE_BUTTON_LEFT
		e.pressed=true
		e.position=map.screen_point(v)
		map._gui_input(e)

func named(editor,title: String) -> String:
	for id in editor.library.entries:
		if editor.library.entries[id].name==title:
			return id
	return ""

func set_interval(bar, amount: String, unit: int) -> void:
	var index: int=bar.units.get_item_index(unit)
	bar.units.select(index)
	bar.units.item_selected.emit(index)
	bar.count.text=amount
	bar.count.text_changed.emit(amount)

func check_live_hud(scene) -> bool:
	var ed=scene.world_tools
	var plot=scene.get_node("%Plot3D")
	ed.inspect_target({"kind":"ground","east":1.0,"north":1.0})
	await process_frame
	var readout: Label=ed.inspection_readout
	var close_button: Button=ed.inspector.nav.get_child(-1)
	if scene.playing:
		printerr("Studio should open paused at native step rather than auto-playing")
		return false
	set_interval(ed.time_bar, "1", 1)
	key(KEY_P)
	var opened: int=scene.frame.at
	var initial_phase: float=plot.rain_distance
	var rain_moved:=false
	var deadline:=Time.get_ticks_msec()+5000
	while scene.frame.at==opened and Time.get_ticks_msec()<deadline:
		await process_frame
		if ed.time_bar.advance.disabled or ed.timeline.add.disabled:
			printerr("A regular playback read disabled an available HUD action")
			return false
		if scene.frame.at==opened and not is_equal_approx(plot.rain_distance,initial_phase):
			rain_moved=true
	await process_frame
	if not rain_moved or not plot.rain.visible or scene.frame.at==opened or not is_instance_valid(readout) or readout!=ed.inspection_readout or not is_instance_valid(close_button):
		printerr("Rain or the inspector readout failed across a running tick")
		return false
	var button_rect: Rect2=ed.time_bar.play.get_global_rect()
	var playing_action: String=ed.time_bar.play.accessibility_name
	key(KEY_P)
	var paused_phase: float=plot.rain_distance
	for i in 3:
		await process_frame
	if scene.playing or plot.rain_distance!=paused_phase or playing_action==ed.time_bar.play.accessibility_name or ed.time_bar.play.get_global_rect()!=button_rect:
		printerr("Pausing changed the transport geometry or left the rain falling")
		return false
	return true

func follows_swale(editor) -> bool:
	# A map-drawn triangle crosses both banks of the meadow swale, away from structures.
	var map=editor.sketch
	map.replace_cells([])
	for corner: Vector2 in [Vector2(6,1),Vector2(36,9),Vector2(15,15)]:
		map.add_corner(corner/map.width_m)
	if not map.finish_polygon():
		return false
	var lines: PackedVector3Array=editor.area_outline.mesh.surface_get_arrays(0)[Mesh.ARRAY_VERTEX]
	var physics: PhysicsDirectSpaceState3D=editor.plot.camera.get_world_3d().direct_space_state
	for i in range(0,lines.size(),2):
		for point: Vector3 in [lines[i],lines[i].lerp(lines[i+1],0.5),lines[i+1]]:
			var ray:=PhysicsRayQueryParameters3D.create(point+Vector3.UP*5,point+Vector3.DOWN*5)
			var hit:=physics.intersect_ray(ray)
			if hit.is_empty() or not hit.collider.get_meta("ground",false):
				return false
			var clearance: float=point.y-hit.position.y
			if clearance<=0 or clearance>0.05:
				return false
	return lines.size()>=6

func check() -> void:
	var d:=OS.get_environment("ECOSIM_EDITOR_REF")
	var s=load("res://world.tscn").instantiate()
	root.add_child(s)
	var at:int=s.layout.start+43200
	var end:=at+90*86400
	if not await settled(s,at,false):
		fail("Default meadow did not open")
		return
	var ed=s.world_tools
	if s.advance_seconds != int(s.layout.step):
		fail("Expected default time step to match scenario native step")
		return
	if not await check_live_hud(s):
		fail("Live clock, rain or inspector did not follow playback")
		return
	var initial_interval: int=s.advance_seconds
	key(KEY_P)
	ed.show_page("Views")
	if not s.playing:
		fail("Opening tools paused the clock")
		return
	key(KEY_P)
	if s.playing:
		fail("P did not pause while the tools were open")
		return
	ed.close_tools()
	ed.seek_to(at)
	if not await settled(s,at,false):
		fail("Could not return to the opening time")
		return
	var plot=s.get_node("%Plot3D")
	if ed.panel.visible:
		fail("World should stay quiet when Tools are closed")
		return
	# Viewport shortcuts select an interval and seek without opening the palette.
	key(KEY_BRACKETRIGHT)
	var larger: int=s.advance_seconds
	key(KEY_F)
	if larger<=initial_interval or not await settled(s,at+larger,false) or ed.panel.visible:
		fail("Forward shortcut missed the chosen interval")
		return
	key(KEY_T)
	key(KEY_P)
	if not await settled(s,at+2*larger,false):
		fail("Playback used a different interval than manual advance")
		return
	ed.time_bar.play.pressed.emit()
	key(KEY_T)
	key(KEY_BRACKETLEFT)
	if s.advance_seconds!=initial_interval:
		fail("Could not return to a single step")
		return
	ed.seek_to(at)
	if not await settled(s,at,false):
		fail("Could not restore the start of the experiment")
		return
	var initial_manifest: String=s.frame.manifest
	var initial_hash: String=s.frame.hash
	var plant: Dictionary=s.frame.plants[0]
	if not await check_pointer(s,plant):
		fail("Free pointer, camera capture or UI input routing failed")
		return
	var stem: Vector3=plant.position+Vector3.UP*plant.height_m*0.52
	plot.orbit_pivot = stem
	plot.orbit_distance = 2.4
	plot.orbit_yaw = 0.0
	plot.orbit_pitch = -0.15
	plot._update_orbit_camera()
	var pose: Transform3D=plot.camera.transform
	key(KEY_V)
	ed.name_input.grab_focus()
	key(KEY_F)
	key(KEY_P)
	hold_key(KEY_W,true)
	plot._process(0.1)
	hold_key(KEY_W,false)
	if s.cursor!=at or s.playing or not plot.camera.transform.is_equal_approx(pose):
		fail("Typing in a viewpoint name moved the camera or changed playback")
		return
	ed.name_input.release_focus()
	ed.name_input.text="Bridge view"
	ed.save_view()
	var view:=named(ed,"Bridge view")
	plot.orbit_pivot += Vector3.UP * 4.0
	plot._update_orbit_camera()
	ed.recall_view(view)
	if not plot.camera.transform.is_equal_approx(pose) or s.frame.hash!=initial_hash:
		fail("View recall changed the world or lost its framing")
		return
	click_at(root.get_visible_rect().get_center())
	if ed.target.get("id")!=plant.id:
		fail("Viewport click missed the centered sapling")
		return
	var bar=ed.time_bar
	key(KEY_T)
	await process_frame
	var initial_sun: Vector3=s.frame.sun_direction
	set_interval(bar,"1",60)
	click_at(bar.advance.get_global_rect().get_center())
	if not await settled(s,at+60,false) or s.frame.state_at!=at or s.frame.hash!=initial_hash or s.frame.sun_direction.is_equal_approx(initial_sun):
		fail("One minute should move sunlight and preserve the last completed living state")
		return
	set_interval(bar,"2.5",3600)
	click_at(bar.advance.get_global_rect().get_center())
	if not await settled(s,at+9060,false) or s.frame.state_at!=at+7200:
		fail("Fractional hours did not advance from the observed minute")
		return
	ed.timeline.target.text="2024-02-30"
	ed.timeline.go.pressed.emit()
	if s.cursor!=at+9060 or not ed.timeline.feedback.visible:
		fail("An invalid calendar date moved the clock or gave no feedback")
		return
	var midnight: int=s.layout.start+86400
	ed.timeline.target.text=Time.get_date_string_from_unix_time(midnight)
	ed.timeline.go.pressed.emit()
	if not await settled(s,midnight,false):
		fail("A date-only fast forward did not reach midnight UTC")
		return
	ed.timeline.target.text=Time.get_datetime_string_from_unix_time(at+60,true)
	ed.timeline.target.text_submitted.emit(ed.timeline.target.text)
	if not await settled(s,at+60,false):
		fail("UTC target did not seek to the exact second")
		return
	click_at(ed.timeline.add.get_global_rect().get_center())
	if not ed.timeline.dialog.visible:
		fail("Bottom timeline did not open checkpoint naming")
		return
	ed.timeline.title_field.text="Before seeding"
	ed.timeline.dialog.get_ok_button().pressed.emit()
	if not await settled(s,at+60,false):
		fail("Could not save time checkpoint")
		return
	var before:=named(ed,"Before seeding")
	ed.show_page("Area")
	await process_frame
	var map=ed.sketch
	polygon(map,[Vector2(0.05,0.05),Vector2(2.95,0.05),Vector2(2.95,1.95),Vector2(0.05,1.95)])
	if ed.map_finish.disabled:
		fail("A four-corner outline could not be finished from the Area card")
		return
	click_at(ed.map_finish.get_global_rect().get_center())
	var included: Array=map.sorted_cells()
	polygon(map,[Vector2(0.1,0.1),Vector2(2.8,0.1)])
	key(KEY_ENTER)
	if map.vertices.size()!=2 or map.sorted_cells()!=included:
		fail("An incomplete outline changed the area or lost its corners")
		return
	polygon(map,[Vector2(2.8,1.8)])
	key(KEY_ENTER)
	if not map.vertices.is_empty() or map.sorted_cells()!=included:
		fail("Enter did not finish the corrected map outline")
		return
	for b in ed.panel.body.find_children("*","Button",true,false):
		if b.text=="Exclude":
			b.pressed.emit()
			break
	polygon(map,[Vector2(1.1,1.1),Vector2(1.9,1.1),Vector2(1.9,1.9),Vector2(1.1,1.9)])
	polygon(map,[Vector2(1.1,1.1)])
	if not map.vertices.is_empty():
		fail("Clicking the first corner should close the exclusion")
		return
	if map.sorted_cells()!=[0,1,2,12,14]:
		fail("Polygon preview or exclusion missed the intended cells")
		return
	var saved_rings: Array=map.saved_outlines()
	if saved_rings.size()!=3 or not saved_rings.back().exclude or ed.area_outline.mesh==null:
		fail("Finishing on the minimap lost the world boundaries")
		return
	ed.name_input.text="West bed"
	ed.save_area()
	ed.prepare_treatment()
	if map.is_inside_tree() or not ed.area_stock.is_visible_in_tree():
		fail("Treatment controls did not replace footprint editing")
		return
	ed.rate.text="1"
	ed.carbon.text="0.001"
	ed.sow_area()
	if not await settled(s,at+60,true):
		fail("Could not fork area sowing between state boundaries")
		return
	var seeded: String=s.frame.manifest
	ed.show_page("History")
	ed.seek_to(at)
	if not await settled(s,at,true):
		fail("Could not align the seasonal comparison")
		return
	set_interval(bar,"90",86400)
	await process_frame
	click_at(bar.advance.get_global_rect().get_center())
	if not await settled(s,end,true):
		fail("Season did not advance")
		return
	var expected: Dictionary=JSON.parse_string(FileAccess.get_file_as_string(d.path_join("area.report")))
	if s.frame.hash!=expected.state_sha256 or s.frame.seed_count!=80 or s.frame.seeds_by_cell[13]!=0 or s.frame.seeds_by_cell[14]!=16:
		fail("Seeded branch differs from release CLI or treated excluded cell")
		return
	ed.switch_to(initial_manifest,-1)
	if not await settled(s,end,false) or s.frame.seed_count!=0 or not plot.camera.transform.is_equal_approx(pose):
		fail("Comparison lost its date, camera or untreated baseline")
		return
	ed.timeline.list.get_popup().id_pressed.emit(ed.timeline.markers.find(before))
	if not await settled(s,at+60,false):
		fail("Time checkpoint failed")
		return
	ed.close_tools()
	key(KEY_T)
	click_at(root.get_visible_rect().get_center())
	ed.select_action("Water")
	ed.dose.text="20"
	ed.water_target()
	if not await settled(s,at+60,true):
		fail("Water fork failed")
		return
	ed.seek_to(end)
	expected=JSON.parse_string(FileAccess.get_file_as_string(d.path_join("water.report")))
	if not await settled(s,end,true) or s.frame.hash!=expected.state_sha256:
		fail("Water branch differs from release CLI")
		return
	ed.switch_to(seeded,-1)
	if not await settled(s,end,true) or s.frame.seed_count!=80 or not plot.camera.transform.is_equal_approx(pose):
		fail("Second sibling replaced first history or changed framing")
		return
	ed.marker_id=before
	ed.marker_action(1)
	if ed.library.entries.has(before) or not ed.library.undo_remove() or not FileAccess.file_exists(ed.library.archive(seeded)):
		fail("Checkpoint removal changed saved history or failed undo")
		return
	root.remove_child(s)
	s.free()
	s=load("res://world.tscn").instantiate()
	root.add_child(s)
	if not await settled(s,at,false):
		fail("Reopen failed")
		return
	ed=s.world_tools
	ed.show_page("Views")
	ed.recall_view(view)
	ed.switch_to(seeded,at+60)
	if not await settled(s,at+60,true) or s.frame.state_at!=at:
		fail("Restoring an archive lost the between-step cursor")
		return
	ed.seek_to(end)
	if not await settled(s,end,true) or not s.get_node("%Plot3D").camera.transform.is_equal_approx(pose):
		fail("Branch or saved camera did not survive reopening")
		return
	ed.switch_to(initial_manifest,at)
	if not await settled(s,at,false):
		fail("Could not return to baseline for an area treatment")
		return
	ed.show_page("Area")
	ed.recall_area(named(ed,"West bed"))
	if ed.sketch.saved_outlines()!=saved_rings or ed.area_outline.mesh==null:
		fail("Reopening a saved area lost its exact boundaries")
		return
	ed.prepare_treatment()
	ed.area_mode=2
	ed.show_page("Area")
	ed.surface_dose.text="20"
	ed.apply_area_material()
	if not await settled(s,at,true):
		fail("Could not apply the area nitrogen dose")
		return
	var applied:int=at+s.layout.step
	ed.seek_to(applied)
	if not await settled(s,applied,true) or s.frame.mineral_n[13]!=0 or not is_equal_approx(s.frame.mineral_n[14]*s.layout.cell_m*s.layout.cell_m,20):
		fail("Restored area did not preserve the exclusion in the fertilizer fork")
		return
	var plot2 = s.get_node("%Plot3D")
	if not follows_swale(ed):
		fail("A map boundary cuts through or floats above the meadow terrain")
		return
	ed.sketch.replace_cells([])
	ed.preparing_treatment=false
	ed.show_page("Area")
	await process_frame
	await physics_frame
	var first:=Vector3(0.3,0,-0.3)
	plot2.orbit_pivot = first
	plot2.orbit_distance = 8.0
	plot2.orbit_yaw = 0.0
	plot2.orbit_pitch = -PI * 0.5
	plot2._update_orbit_camera()
	var ground_pixel: Vector2=ed.trace_pixel(first)
	# Opening Area without arming Draw on ground must NOT hijack normal 3D clicks.
	click_at(ground_pixel)
	if not ed.sketch.vertices.is_empty():
		fail("Area tab hijacked 3D click before Draw on ground was explicitly enabled")
		return
	ed.close_inspector()
	ed.area_drawing=true
	ed.update_mouse_mode()
	click_at(ground_pixel)
	if ed.sketch.vertices.size()!=1 or not ed.sketch.vertices[0].is_equal_approx(Vector2(first.x,-first.z)/s.layout.cell_m) or ed.area_outline.mesh==null:
		fail("Clicking the ground with Draw on ground enabled did not place the same corner on the map")
		return
	var second:=Vector2(3.7,0.3)/float(s.layout.cell_m)
	var map_pixel: Vector2=ed.sketch.global_position+ed.sketch.screen_point(second)
	click_at(map_pixel)
	key(KEY_BACKSPACE)
	if ed.sketch.vertices.size()!=1:
		fail("Backspace undo did not remove a minimap corner")
		return
	click_at(map_pixel)
	ed.start_trace(false)
	if not ed.sketch.is_visible_in_tree() or ed.sketch.vertices.size()!=2:
		fail("Entering ground trace hid the map or discarded the shared draft")
		return
	for corner in [Vector2(3.7,3.7),Vector2(0.3,3.7)]:
		var ground:=Vector3(corner.x,0,-corner.y)
		plot2.orbit_pivot = ground
		plot2._update_orbit_camera()
		click_at(ed.trace_pixel(ground))
	if ed.map_finish.disabled or ed.sketch.vertices.size()!=4:
		fail("Ground clicks did not extend the visible minimap outline")
		return
	plot2.orbit_pivot = first
	plot2._update_orbit_camera()
	click_at(ed.trace_pixel(first))
	if ed.area_drawing or ed.sketch.sorted_cells()!=[0] or ed.sketch.outlines.size()!=1:
		fail("Clicking the first ground corner did not close the mixed-view polygon")
		return
	ed.close_tools()
	if ed.area_outline.mesh==null:
		fail("Closing Tools hid the finished world boundary")
		return
	ed.sketch.replace_cells([0])
	if ed.area_outline.mesh!=null or ed.sketch.sorted_cells()!=[0]:
		fail("A cell-only saved area inherited an unrelated boundary")
		return
	ed.seek_to(int(s.layout.end_exclusive-s.layout.step))
	if not await settled(s,int(s.layout.end_exclusive-s.layout.step),true):
		fail("Could not approach the first-year boundary of the scenario")
		return
	set_interval(ed.time_bar,"2.5",3600)
	key(KEY_F)
	var expected_after := int(s.layout.end_exclusive) + int(1.5 * float(s.layout.step)) if s.is_unbounded() else int(s.layout.end_exclusive)
	if not await settled(s,expected_after,true):
		fail("Advance across the annual boundary did not settle")
		return
	if s.is_unbounded():
		if not s.can_advance() or not bool(s.frame.get("cycled_climatology", false)):
			fail("Unbounded meadow did not stay advanceable in cycled climatology past year 1")
			return
	elif s.can_advance():
		fail("Finite advance did not stop at the last covered boundary")
		return
	print("Studio editor matched independent CLI sowing and watering forks through 90 days and reopen")
	quit(0)
