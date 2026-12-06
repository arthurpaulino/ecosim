extends SceneTree
## A reopened project should identify the two actual visits in the studio inspector.
func _initialize() -> void:
	check.call_deferred()

func check() -> void:
	var report: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(OS.get_environment("ECOSIM_DBH_REPORT")))
	var row: Dictionary = report.stems[0]
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	world.set_playing(false)
	var deadline := Time.get_ticks_msec() + 15000
	while world.frame.is_empty() and Time.get_ticks_msec() < deadline:
		await process_frame
	for plant in world.frame.get("plants", []):
		if plant.id != int(row.plant_id):
			continue
		var editor = world.world_tools
		editor.details_open = true
		editor.inspect_target({"kind":"plant", "id":plant.id, "east":plant.east_m, "north":plant.north_m})
		for item in editor.inspector.body.find_children("*", "Label", true, false):
			if item.text.contains("%s → %s cm" % [row.previous.dbh_cm, row.opening_dbh_cm]):
				if item.tooltip_text.contains(row.previous.source) and item.tooltip_text.contains(row.opening_source):
					print("Studio inspector recovered both tagged diameter visits from the archive.")
					quit()
					return
	printerr("Studio inspector lost the previous or opening field measurement.")
	quit(1)
