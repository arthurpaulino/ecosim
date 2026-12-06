extends SceneTree
## Check that the real editor transforms the survey into Godot axes and preserves the
## same extremities and leaf clearance when switching between close-up and distant meshes.
func _initialize() -> void:
	check.call_deferred()

func verify(world) -> bool:
	world.set_playing(false)
	var deadline := Time.get_ticks_msec() + 15000
	while world.frame.get("plants", []).is_empty() and Time.get_ticks_msec() < deadline:
		await process_frame
	var site: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(OS.get_cmdline_user_args()[1]))
	var plot = world.get_node("%Plot3D")
	if world.frame.get("plants", []).size() != site.plants.size():
		return false
	for i in site.plants.size():
		var source: Dictionary = site.plants[i]
		var survey: Dictionary = source.crown_survey
		var plant: Dictionary = world.frame.plants[i]
		if plant.id != int(source.id) or plant.crown_survey.source != survey.source:
			return false
		plot.camera.position = plant.position + Vector3(0, 10, 18)
		plot.camera.look_at(plant.position + Vector3.UP * 8)
		plot.present(world.frame, plant.id)
		var model = plot.specimens.get(plant.id)
		if model == null or model.kind != "Surveyed" or not model.crown.visible:
			return false
		# Unit sphere bounds in the two renderer paths. Read actual node transforms.
		var close_pose: Transform3D = model.global_transform * model.crown.transform
		var distant_pose := preload("res://stand_lod.gd").pose(plant, "SurveyedCrown")
		if not close_pose.is_equal_approx(distant_pose):
			return false
		var bounds := close_pose * AABB(-Vector3.ONE * 0.5, Vector3.ONE)
		var lower: Vector3 = plant.position + Vector3(-survey.west_m, survey.clearance_m, -survey.north_m)
		var upper: Vector3 = plant.position + Vector3(survey.east_m, plant.height_m, survey.south_m)
		if not bounds.position.is_equal_approx(lower) or not bounds.end.is_equal_approx(upper):
			return false
	var first: Dictionary = world.frame.plants[0]
	var editor = world.world_tools
	editor.inspect_target({"kind":"plant", "id":first.id, "east":first.east_m, "north":first.north_m})
	return editor.inspection_readout.text.contains(first.crown_survey.taxon) and editor.inspection_readout.tooltip_text == first.crown_survey.source

func check() -> void:
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await verify(world):
		printerr("Surveyed crown differs from the scientific inventory in the studio editor.")
		quit(1)
		return
	print("Studio editor recovered the surveyed crown extents and source for the six Croydon planes.")
	quit()
