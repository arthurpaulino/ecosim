extends SceneTree
## Choose one source specimen, then verify the planted form and the remembered choice on reopen.

func _initialize() -> void:
	check.call_deferred()

func settled(world,at: int,branch: bool) -> bool:
	var deadline:=Time.get_ticks_msec()+15000
	while Time.get_ticks_msec()<deadline:
		await process_frame
		if not world.busy and world.frame.get("at")==at and world.frame.managed==branch:
			return true
	return false

func press(parent: Control,title: String) -> bool:
	for b in parent.find_children("*","Button",true,false):
		if b.text==title:
			b.pressed.emit()
			return true
	return false

func verify(world) -> bool:
	var at: int=world.layout.start+43200
	if not await settled(world,at,false):
		return false
	var ed=world.world_tools
	ed.inspect_target({"kind":"ground","east":8.0,"north":8.0,"point":Vector3(8,0,-8)})
	if not press(ed.inspector.body,"Plant"):
		return false
	var picker=ed.stock
	picker.summary.pressed.emit()
	var palm_group:=-1
	for i in picker.results.item_count:
		var value: Variant=picker.results.get_item_metadata(i)
		if value is String and value=="Palm":
			if palm_group!=-1: return false
			palm_group=i
	if palm_group==-1:
		return false
	picker.results.item_clicked.emit(palm_group,Vector2.ZERO,MOUSE_BUTTON_LEFT)
	if picker.results.item_count!=3:
		return false
	if picker.results.get_item_text(1)==picker.results.get_item_text(2):
		return false
	picker.query.text="palm #4"
	picker.query.text_changed.emit(picker.query.text)
	if picker.results.item_count!=1 or picker.results.get_item_metadata(0)!=4:
		return false
	var enter:=InputEventKey.new()
	enter.keycode=KEY_ENTER
	enter.pressed=true
	root.push_input(enter)
	if picker.selected_id!=4 or not picker.selected_title.contains("#4") or not press(ed.inspector.body,"Plant here"):
		return false
	if not await settled(world,at,true) or picker.recent.front()!=4:
		return false
	ed.seek_to(at+world.layout.step)
	if not await settled(world,at+world.layout.step,true):
		return false
	var planted: Dictionary=world.frame.plants.back()
	if planted.form!="Palm" or planted.east_m!=8 or planted.north_m!=8:
		return false
	ed.inspect_target({"kind":"plant","id":planted.id,"east":planted.east_m,"north":planted.north_m})
	if ed.panel.visible or not ed.inspection_readout.text.contains("Cumulative water") or ed.stock.is_inside_tree() or not press(ed.inspector.body,"Prune"):
		printerr("Changing the selection did not replace the ground tools with plant tools")
		return false
	root.remove_child(world)
	world.free()
	world=load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await settled(world,at,false):
		return false
	ed=world.world_tools
	ed.show_page("Area")
	ed.sketch.replace_cells([0])
	ed.prepare_treatment()
	picker=ed.area_stock
	picker.summary.pressed.emit()
	return picker.selected_id==4 and picker.results.get_item_metadata(0)==4 and picker.results.get_item_text(0).begins_with("Recent")

func check() -> void:
	var world=load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await verify(world):
		printerr("Planting catalog selection, identity or recent stock recovery failed.")
		quit(1)
		return
	print("Selected a distinct palm by search, planted it and recovered its stock in area sowing.")
	quit()
