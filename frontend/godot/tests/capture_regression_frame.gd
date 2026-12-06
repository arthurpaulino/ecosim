extends SceneTree
## Capture a rendered frame of a living scenario (default: the M1 six-form regression garden).
var world: Control
var frames_after_ready := 0
var out_path := ""

func _init() -> void:
	out_path = OS.get_environment("ECOSIM_CAPTURE_OUT")
	if out_path.is_empty():
		printerr("ECOSIM_CAPTURE_OUT must be set")
		quit(1)
		return
	var scene: PackedScene = load("res://world.tscn")
	world = scene.instantiate()
	root.add_child(world)

func _process(_delta: float) -> bool:
	if world == null:
		return true
	if not world.frame.is_empty():
		# Hide the interactive HUD overlay if ECOSIM_HIDE_HUD=1, otherwise keep full scene.
		if OS.get_environment("ECOSIM_HIDE_HUD") == "1" and world.world_tools != null:
			world.world_tools.hide()
		world.set_playing(false)
		frames_after_ready += 1
		if frames_after_ready >= 6:
			var img := root.get_texture().get_image()
			var err := img.save_png(out_path)
			if err != OK:
				printerr("Failed to save PNG to %s (err=%d)" % [out_path, err])
				quit(1)
				return true
			print("CAPTURED %s (%dx%d)" % [out_path, img.get_width(), img.get_height()])
			quit(0)
			return true
	return false
