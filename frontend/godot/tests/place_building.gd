extends SceneTree
## Compare the preview, committed mesh and restored baseline from one camera pose.

func _initialize() -> void:
	run_check.call_deferred()

func settled(world, at: int, branch: bool) -> bool:
	var deadline:=Time.get_ticks_msec()+15000
	while Time.get_ticks_msec()<deadline:
		await process_frame
		if not world.busy and world.frame.get("at")==at and world.frame.managed==branch:
			return true
	return false

func verify(world) -> bool:
	var editor=world.world_tools
	var plot=world.get_node("%Plot3D")
	var start: int=world.layout.start
	var at: int=start+world.layout.step
	if not await settled(world,start,false):
		return false
	var baseline: String=world.frame.manifest
	var pose: Transform3D=plot.camera.transform
	editor.inspect_target({"kind":"ground","east":7.5,"north":7.5,"point":Vector3(7.5,0,-7.5)})
	editor.select_action("Place building")
	var fields:=editor.inspector.body.find_children("*","SpinBox",true,false) as Array
	fields[0].value=2.0
	fields[1].value=1.0
	fields[3].value=35.0
	var draft=editor.building
	var corner: Vector3=draft.transform*Vector3(-1,-draft.height_m*0.5,0.5)
	if not draft.visible or plot.placed_buildings.get_child_count()!=0:
		return false
	for button in editor.inspector.body.find_children("*","Button",true,false):
		if button.text=="Place building":
			button.pressed.emit()
			break
	if not await settled(world,at,true) or draft.visible or plot.placed_buildings.get_child_count()!=1:
		return false
	var shape: Dictionary=world.frame.placed_buildings[0]
	if not shape.footprint[0].is_equal_approx(Vector2(corner.x,-corner.z)):
		return false
	var shaded: float=world.frame.ppfd[3]
	var branch: String=world.frame.manifest
	var recovered:=GardenBridge.new()
	if not recovered.configure_archive(editor.library.archive(branch)).is_empty():
		return false
	var deadline:=Time.get_ticks_msec()+15000
	var reply: Dictionary={}
	while reply.is_empty() and Time.get_ticks_msec()<deadline:
		await process_frame
		reply=recovered.poll_frame()
	if reply.get("hash")!=world.frame.hash or reply.get("at")!=at:
		return false
	editor.switch_to(baseline,at)
	if not await settled(world,at,false) or plot.placed_buildings.get_child_count()!=0 or world.frame.ppfd[3]<=shaded:
		return false
	editor.switch_to(branch,at)
	return await settled(world,at,true) and plot.placed_buildings.get_child_count()==1 and world.frame.ppfd[3]==shaded and plot.camera.transform==pose

func run_check() -> void:
	var world=load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await verify(world):
		printerr("Building preview, archive, shade or comparison pose failed")
		quit(1)
		return
	print("Rotated preview and dated roof recovered at the same camera pose and solar time.")
	quit()
