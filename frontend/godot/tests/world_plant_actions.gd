extends SceneTree

func _initialize() -> void:
	verify.call_deferred()

func settled(world,at: int,managed: bool) -> bool:
	var deadline:=Time.get_ticks_msec()+15000
	while Time.get_ticks_msec()<deadline:
		await process_frame
		if not world.busy and world.frame.get("at")==at and world.frame.managed==managed and world.world_tools.pending.is_empty():
			return true
	return false

func press_named(root_control: Control,title: String) -> bool:
	for b in root_control.find_children("*","Button",true,false):
		if b.text==title:
			b.pressed.emit()
			return true
	return false

func edit(world,verb: String,expected_hash: String) -> bool:
	var ed=world.world_tools
	var start:int=world.layout.start
	var at:int=start+world.layout.step
	var plant: Dictionary=world.frame.plants[0]
	ed.inspect_target({"kind":"plant","id":plant.id,"east":plant.east_m,"north":plant.north_m})
	if not ed.selected_ring.visible or ed.dose.is_inside_tree():
		return false
	if not press_named(ed.inspector.body,verb):
		return false
	var amount: SpinBox=ed.inspector.body.find_children("*","SpinBox",true,false)[0]
	if verb=="Thin stems":
		amount.value=3
		ed.inspector.body.find_children("*","OptionButton",true,false)[0].select(1)
		if not press_named(ed.inspector.body,"Thin selection"):
			return false
	else:
		amount.value=40
		if not press_named(ed.inspector.body,"Prune plant"):
			return false
	if not await settled(world,start,true):
		return false
	ed.seek_to(at)
	if not await settled(world,at,true) or world.frame.hash!=expected_hash:
		return false
	if verb=="Thin stems":
		return world.frame.plants[0].stems==plant.stems-3 and world.frame.stem_removals[0].fate=="leave_on_site"
	return world.frame.harvest>0

func verify() -> void:
	var world=load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await settled(world,world.layout.start,false):
		quit(1)
		return
	var baseline: String=world.frame.manifest
	if not await edit(world,"Thin stems",OS.get_environment("ECOSIM_THIN_HASH")):
		printerr("Selected-cohort thinning differed from the release plan")
		quit(1)
		return
	world.world_tools.switch_to(baseline,world.layout.start)
	if not await settled(world,world.layout.start,false):
		quit(1)
		return
	world.world_tools.close_tools()
	world.world_tools.target_action=""
	if world.world_tools.selected_ring.visible or not await edit(world,"Prune",OS.get_environment("ECOSIM_PRUNE_HASH")):
		printerr("Pruning the selected plant differed from the release plan")
		quit(1)
		return
	print("Context actions matched CLI pruning and retained-stem thinning on independent versions.")
	quit()
