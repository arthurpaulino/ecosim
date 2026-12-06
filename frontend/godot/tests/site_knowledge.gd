extends SceneTree
## Verify that A6 site knowledge appears in the studio inspector: the soil profile on the
## ground, and rooting depth and the state of the growth calibration on a plant.
##
## ECOSIM_EXPECT_GROWTH_PACE holds the label expected on plant 1. ECOSIM_EXPECT_SITE_SOIL,
## when set to 1, also checks the rooting depth and the soil authored by check-viewer.sh.
func _initialize() -> void:
	check.call_deferred()

func check() -> void:
	var world = load("res://world.tscn").instantiate()
	root.add_child(world)
	world.set_playing(false)
	var deadline := Time.get_ticks_msec() + 15000
	while world.frame.is_empty() and Time.get_ticks_msec() < deadline:
		await process_frame
	var editor = world.world_tools
	var expected_pace := OS.get_environment("ECOSIM_EXPECT_GROWTH_PACE")
	var check_site := OS.get_environment("ECOSIM_EXPECT_SITE_SOIL") == "1"
	if expected_pace.is_empty():
		printerr("ECOSIM_EXPECT_GROWTH_PACE is not set.")
		quit(1)
		return
	editor.details_open = true
	var found_root_depth := false
	var pace_values := PackedStringArray()
	for plant in world.frame.get("plants", []):
		if plant.id != 1:
			continue
		editor.inspect_target({"kind":"plant", "id":plant.id, "east":plant.east_m, "north":plant.north_m})
		var labels: Array = editor.inspector.body.find_children("*", "Label", true, false)
		for i in labels.size():
			var item: Label = labels[i]
			if item.text == "Rooting depth" and i + 1 < labels.size() and labels[i + 1].text.contains("2.00 m"):
				found_root_depth = true
			if item.text == "Growth pace" and i + 1 < labels.size():
				pace_values.append(labels[i + 1].text)
	if pace_values.size() != 1 or pace_values[0] != expected_pace:
		printerr("Inspector growth-pace value is %s, expected \"%s\"." % [pace_values, expected_pace])
		quit(1)
		return
	if check_site:
		if not found_root_depth:
			printerr("Inspector missing the plant's rooting depth.")
			quit(1)
			return
		editor.inspect_target({"kind":"ground", "east":0.5, "north":0.5})
		var found_soil := false
		for item: Label in editor.inspector.body.find_children("*", "Label", true, false):
			if item.text.contains("2.00 m") and item.tooltip_text.contains("loam") and item.tooltip_text.contains("Auger log"):
				found_soil = true
		if not found_soil:
			printerr("Inspector missing site soil depth, texture, or source.")
			quit(1)
			return
	print("Studio inspector verified: %s%s." % [expected_pace, " with site soil and rooting depth" if check_site else ""])
	quit()
