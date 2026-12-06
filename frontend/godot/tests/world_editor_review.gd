extends SceneTree
## Capture the live renderer at fixed review poses. Headless runs check framing only.
var output := OS.get_environment("ECOSIM_EDITOR_REVIEW_DIR")

func _initialize() -> void:
	review.call_deferred()

func snapshot(title: String, world, selected := Vector3.INF) -> bool:
	await process_frame
	await process_frame
	for card: PanelContainer in [world.world_tools.inspector,world.world_tools.panel]:
		if not card.visible:
			continue
		var bounds:=card.get_global_rect()
		if not root.get_visible_rect().encloses(bounds) or bounds.position.y>root.get_visible_rect().size.y*0.1:
			printerr(title," card outside the viewport ",bounds)
			return false
		if selected!=Vector3.INF:
			var camera: Camera3D=world.get_node("%Plot3D").camera
			if bounds.has_point(camera.unproject_position(selected)):
				printerr(title," card covers the selected crown")
				return false
	if output.is_empty():
		return true
	await RenderingServer.frame_post_draw
	var frame:=root.get_texture().get_image()
	return frame!=null and not frame.is_empty() and frame.save_png(output.path_join(title+".png"))==OK

func review() -> void:
	if not output.is_empty():
		if DisplayServer.get_name()=="headless" or DirAccess.make_dir_recursive_absolute(output)!=OK:
			printerr("PNG capture requires a graphical Godot session and a writable output directory.")
			quit(1)
			return
	var world=load("res://world.tscn").instantiate()
	root.add_child(world)
	var deadline:=Time.get_ticks_msec()+15000
	while world.frame.is_empty() and Time.get_ticks_msec()<deadline:
		await process_frame
	if world.frame.is_empty() or not await snapshot("01-orbit",world):
		quit(1)
		return
	var editor=world.world_tools
	editor.toggle_time()
	await process_frame
	await process_frame
	var clock: Rect2=editor.time_bar.get_global_rect()
	var strip: Rect2=editor.timeline.get_global_rect()
	var viewport:=root.get_visible_rect()
	if not viewport.encloses(clock) or not viewport.encloses(strip) or strip.end.y>clock.position.y+1.0 or strip.position.y<viewport.size.y*0.25 or clock.position.y<viewport.get_center().y:
		printerr("Time pill and Split Timeline Studio must stack cleanly at bottom without overlap ",clock," / ",strip)
		quit(1)
		return
	editor.toggle_time()
	var plot=world.get_node("%Plot3D")
	var camera: Camera3D=plot.camera
	var tree: Dictionary=world.frame.plants[0]
	var crown: Vector3=tree.position+Vector3.UP*tree.height_m*0.52
	camera.position=crown+Vector3(0.8,0.35,2.4)
	camera.look_at(crown)
	editor.inspect_target(plot.aim())
	if editor.target.get("id")!=tree.id or not await snapshot("02-tree",world,crown):
		quit(1)
		return
	camera.position=Vector3(40,22,4)
	camera.look_at(Vector3(23,0,-20))
	editor.show_page("Area")
	await process_frame
	await process_frame
	if not editor.inspector.visible or editor.inspector.get_global_rect().end.x>editor.panel.get_global_rect().position.x:
		printerr("Target and tools must be accessible in opposite corners")
		quit(1)
		return
	editor.sketch.replace_cells([40,41,42,52,54,64,65,66])
	editor.prepare_treatment()
	editor.rate.text="1"
	editor.carbon.text="0.001"
	editor.area_preview()
	if not await snapshot("03-seed-area",world):
		quit(1)
		return
	var ground: Vector3=tree.position+Vector3(3,0,-1)
	camera.position=ground+Vector3(7,5,8)
	camera.look_at(ground)
	await physics_frame
	editor.inspect_target(plot.aim(false))
	if editor.target.get("kind")!="ground":
		quit(1)
		return
	editor.select_action("Place building")
	editor.inspector.body.find_children("*","SpinBox",true,false)[3].value=30
	if not await snapshot("04-building",world,editor.building.position):
		quit(1)
		return
	print("World editor orbit, tree, treatment and building framing checked" if output.is_empty() else "Wrote four world editor frames to "+output)
	quit(0)
