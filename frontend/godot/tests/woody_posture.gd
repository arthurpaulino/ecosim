extends SceneTree
## Confirm the studio editor uses the saved scientific frame, including its bent stem.
func _initialize() -> void:
	check.call_deferred()

func verify(world) -> bool:
	var path := OS.get_environment("ECOSIM_WOODY_REPORT")
	var record: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(path))
	var graph: Dictionary = record.structure
	world.set_playing(false)
	world.set_cursor(int(graph.at), false)
	var timeout := Time.get_ticks_msec() + 15000
	while world.frame.get("at") != int(graph.at) and Time.get_ticks_msec() < timeout:
		await process_frame
	if world.frame.get("hash") != record.state_sha256:
		return false
	var plot = world.get_node("%Plot3D")
	var id := int(graph.specimen)
	var tree: Dictionary
	for plant: Dictionary in world.frame.plants:
		if plant.id == id:
			tree = plant
			break
	if tree.is_empty():
		return false
	plot.camera.position = tree.position + Vector3(0.4, 0.45, 1.1)
	plot.camera.look_at(tree.position + Vector3.UP * 0.18)
	plot.present(world.frame, id)
	var model = plot.specimens.get(id)
	if model == null or model.kind != "Woody" or not model.wood.visible:
		return false
	var snapshot: Dictionary = world.frame.stand.woody_geometry(id)
	if snapshot.points.size() != graph.nodes.size() or model.wood.multimesh.instance_count != graph.nodes.size() - 1:
		return false
	for i in graph.nodes.size():
		var node: Dictionary = graph.nodes[i]
		var coords: Array = node.east_north_up_m
		var endpoint := Vector3(coords[0], coords[2], -coords[1])
		if not endpoint.is_equal_approx(snapshot.points[i]):
			return false
		if i == 0:
			continue
		if snapshot.parents[i] != int(node.parent):
			return false
		if DisplayServer.get_name() != "headless":
			var pose: Transform3D = model.wood.multimesh.get_instance_transform(i - 1)
			var start: Vector3 = snapshot.points[int(node.parent)]
			if not (pose * (Vector3.DOWN * 0.5)).is_equal_approx(start):
				return false
			if not (pose * (Vector3.UP * 0.5)).is_equal_approx(endpoint):
				return false
	return model.position.is_equal_approx(tree.position) and model.basis.is_equal_approx(Basis.IDENTITY)

func check() -> void:
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	if not await verify(world):
		printerr("Studio editor woody specimen differs from the release archive.")
		quit(1)
		return
	print("Studio editor displayed the archived woody graph at the stem base in site axes.")
	quit()
