extends SceneTree
## Headless Godot 4.7.2 verification of Stage 6 seasonal calendar badges/tints and
## Stage 7 PruneCrown live geometry updates in the studio editor.
func _initialize() -> void:
	check.call_deferred()

func wait_frame(world, target_at: int) -> bool:
	var deadline := Time.get_ticks_msec() + 15000
	while Time.get_ticks_msec() < deadline:
		if not world.frame.get("plants", []).is_empty() and int(world.frame.get("at", -1)) == target_at:
			return true
		await process_frame
	return false

func verify(world) -> bool:
	world.set_playing(false)
	var deadline := Time.get_ticks_msec() + 15000
	while world.frame.get("plants", []).is_empty() and Time.get_ticks_msec() < deadline:
		await process_frame
	if world.frame.get("plants", []).is_empty():
		printerr("No plants loaded.")
		return false

	var plot = world.get_node("%Plot3D")
	var first: Dictionary = world.frame.plants[0]
	if not first.has("seasonal"):
		printerr("Expected seasonal calendar metadata on plant 1.")
		return false
	var s: Dictionary = first.seasonal
	if not String(s.badge).contains("Colour: illustrative"):
		printerr("Missing illustrative provenance badge: ", s.badge)
		return false

	plot.camera.position = first.position + Vector3(0, 3, 10)
	plot.camera.look_at(first.position + Vector3.UP * 2.0)
	plot.present(world.frame, first.id)
	var model = plot.specimens.get(first.id)
	if model == null or model.kind != "Surveyed":
		printerr("Expected SurveyedSpecimen for plant 1.")
		return false

	# Verify inspector readout shows documented calendar badge explicitly.
	var editor = world.world_tools
	editor.inspect_target({"kind": "plant", "id": first.id, "east": first.east_m, "north": first.north_m})
	if not editor.inspection_readout.text.contains("Colour: illustrative"):
		printerr("Inspector readout missing seasonal provenance badge: ", editor.inspection_readout.text)
		return false

	# Rewind to scenario start (before PruneCrown at start + 3600) and check opening clearance 0.9 m.
	var opening_at: int = int(world.layout.start)
	world.set_cursor(opening_at, world.managed)
	if not await wait_frame(world, opening_at):
		printerr("Timed out waiting for opening frame at ", opening_at)
		return false
	first = world.frame.plants[0]
	var opening_clearance: float = float(first.crown_survey.clearance_m)
	if absf(opening_clearance - 0.9) > 1e-4:
		printerr("Unexpected opening clearance: ", opening_clearance)
		return false
	plot.present(world.frame, first.id)
	var mat := model.crown.mesh.surface_get_material(0) as StandardMaterial3D
	if mat == null or mat.albedo_color.is_equal_approx(Color("#659053")):
		printerr("Expected seasonal illustrative albedo tint on crown.")
		return false

	# Advance past the scheduled PruneCrown lift (clearance 0.9 -> 2.3 m) at opening_at + 3600.
	var after_at := opening_at + 3600
	world.set_cursor(after_at, world.managed)
	if not await wait_frame(world, after_at):
		printerr("Timed out waiting for post-prune frame.")
		return false
	var pruned: Dictionary = world.frame.plants[0]
	if absf(float(pruned.crown_survey.clearance_m) - 2.3) > 1e-4:
		printerr("PruneCrown did not update clearance_m: ", pruned.crown_survey.clearance_m)
		return false
	plot.present(world.frame, pruned.id)
	var close_pose: Transform3D = model.global_transform * model.crown.transform
	var bounds := close_pose * AABB(-Vector3.ONE * 0.5, Vector3.ONE)
	if absf(bounds.position.y - (pruned.position.y + 2.3)) > 1e-3:
		printerr("Godot mesh lower clearance did not rise to 2.3 m: ", bounds.position.y)
		return false
	return true

func check() -> void:
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await verify(world):
		quit(1)
		return
	print("Godot 4.7.2 verified Stage 6 seasonal calendar badges/tints and Stage 7 PruneCrown lift.")
	quit()
