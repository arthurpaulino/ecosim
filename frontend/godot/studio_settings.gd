extends RefCounted
## Persistent display, graphics, and camera settings for EcoSim Studio (`user://settings.json`).
## Defaults to Fullscreen 1920x1080 on desktop while keeping headless/CI runs clean.

const SETTINGS_PATH := "user://settings.json"

const RESOLUTIONS := [
	[1920, 1080, "1920 × 1080 (Full HD · Default)"],
	[2560, 1440, "2560 × 1440 (QHD)"],
	[1600, 900, "1600 × 900 (HD+)"],
	[1280, 720, "1280 × 720 (HD)"],
]

const UI_SCALES := [
	[0.9, "90% (Compact)"],
	[1.0, "100% (Default)"],
	[1.15, "115% (Comfortable)"],
	[1.25, "125% (Large / HiDPI)"],
]

const DEFAULTS := {
	"window_mode": "fullscreen", # "fullscreen" | "maximized" | "windowed"
	"resolution_w": 1920,
	"resolution_h": 1080,
	"ui_scale": 1.0,
	"vsync": true,
	"detail_preset": "balanced", # "low" | "balanced" | "high"
	"enable_sward": true,
	"shadows": "soft",           # "off" | "soft" | "high"
	"msaa": 2,                   # 0 | 2 | 4
	"pan_speed": 7.5,
	"mouse_sensitivity": 0.003,
	"invert_y": false,
	"mcp_bridge": false,
}

static var _cache: Dictionary = {}
static var _startup_applied := false

static func _sanitize(raw: Dictionary) -> Dictionary:
	var cfg := DEFAULTS.duplicate()
	for k in DEFAULTS:
		if raw.has(k):
			cfg[k] = raw[k]
	if str(cfg.window_mode) not in ["fullscreen", "maximized", "windowed"]:
		cfg.window_mode = "fullscreen"
	cfg.resolution_w = clampi(int(cfg.resolution_w), 1024, 7680)
	cfg.resolution_h = clampi(int(cfg.resolution_h), 640, 4320)
	cfg.ui_scale = clampf(float(cfg.ui_scale), 0.75, 2.0)
	cfg.vsync = bool(cfg.vsync)
	if str(cfg.detail_preset) not in ["low", "balanced", "high"]:
		cfg.detail_preset = "balanced"
	cfg.enable_sward = bool(cfg.enable_sward)
	if str(cfg.shadows) not in ["off", "soft", "high"]:
		cfg.shadows = "soft"
	var m := int(cfg.msaa)
	cfg.msaa = m if m in [0, 2, 4] else 2
	cfg.pan_speed = clampf(float(cfg.pan_speed), 1.0, 60.0)
	cfg.mouse_sensitivity = clampf(float(cfg.mouse_sensitivity), 0.0005, 0.015)
	cfg.invert_y = bool(cfg.invert_y)
	cfg.mcp_bridge = bool(cfg.mcp_bridge)
	return cfg

static func load_settings(force_reload := false) -> Dictionary:
	if not _cache.is_empty() and not force_reload:
		return _cache.duplicate()
	var parsed: Variant = null
	if FileAccess.file_exists(SETTINGS_PATH):
		var f := FileAccess.open(SETTINGS_PATH, FileAccess.READ)
		if f != null:
			parsed = JSON.parse_string(f.get_as_text())
			f.close()
	_cache = _sanitize(parsed if typeof(parsed) == TYPE_DICTIONARY else {})
	return _cache.duplicate()

static func save_settings(cfg: Dictionary) -> Dictionary:
	var clean := _sanitize(cfg)
	_cache = clean
	var f := FileAccess.open(SETTINGS_PATH, FileAccess.WRITE)
	if f != null:
		f.store_string(JSON.stringify(clean, "  "))
		f.close()
	return clean.duplicate()

static func reset_defaults() -> Dictionary:
	return save_settings(DEFAULTS)

static func apply_startup(tree: SceneTree) -> void:
	if _startup_applied or tree == null:
		return
	_startup_applied = true
	apply_display(tree, load_settings())

static func apply_display(tree: SceneTree, cfg: Dictionary = {}) -> void:
	if tree == null:
		return
	var s := _sanitize(cfg if not cfg.is_empty() else load_settings())
	var win := tree.root
	if win != null:
		win.content_scale_factor = float(s.ui_scale)
	if DisplayServer.get_name() == "headless":
		return
	DisplayServer.window_set_vsync_mode(
		DisplayServer.VSYNC_ENABLED if bool(s.vsync) else DisplayServer.VSYNC_DISABLED
	)
	var target_size := Vector2i(int(s.resolution_w), int(s.resolution_h))
	match str(s.window_mode):
		"fullscreen":
			if win != null:
				win.content_scale_size = Vector2i(1920, 1080)
			DisplayServer.window_set_mode(DisplayServer.WINDOW_MODE_FULLSCREEN)
		"maximized":
			if win != null:
				win.content_scale_size = Vector2i(1920, 1080)
			DisplayServer.window_set_mode(DisplayServer.WINDOW_MODE_MAXIMIZED)
		_:
			if win != null:
				win.content_scale_size = target_size
			DisplayServer.window_set_mode(DisplayServer.WINDOW_MODE_WINDOWED)
			DisplayServer.window_set_size(target_size)
			var scr := DisplayServer.window_get_current_screen()
			var usable := DisplayServer.screen_get_usable_rect(scr)
			var pos := usable.position + (usable.size - target_size) / 2
			DisplayServer.window_set_position(Vector2i(maxi(usable.position.x, pos.x), maxi(usable.position.y, pos.y)))

static func apply_to_plot(plot: Node, cfg: Dictionary = {}) -> void:
	if plot == null:
		return
	var s := _sanitize(cfg if not cfg.is_empty() else load_settings())
	match str(s.detail_preset):
		"low":
			plot.detail_limit = 24
			plot.max_detail_distance = 40.0
		"high":
			plot.detail_limit = 96
			plot.max_detail_distance = 105.0
		_:
			plot.detail_limit = 48
			plot.max_detail_distance = 65.0
	plot.enable_sward = bool(s.enable_sward)
	plot.mouse_sensitivity = float(s.mouse_sensitivity)
	plot.invert_y = bool(s.invert_y)
	plot.base_pan_speed = float(s.pan_speed)
	var span: float = maxf(float(plot.extent.x), float(plot.extent.y))
	plot.pan_speed = clampf(float(s.pan_speed) * clampf(span / 55.0, 1.0, 14.0), 1.0, 450.0)
	if plot.sun != null:
		plot.user_shadows_enabled = (str(s.shadows) != "off")
		match str(s.shadows):
			"off":
				plot.sun.shadow_enabled = false
			"high":
				plot.sun.shadow_enabled = true
				plot.sun.shadow_blur = 1.0
				plot.sun.shadow_opacity = 0.64
			_:
				plot.sun.shadow_enabled = true
				plot.sun.shadow_blur = 1.6
				plot.sun.shadow_opacity = 0.56
	var view: SubViewport = plot.get_node_or_null("View")
	if view != null:
		match int(s.msaa):
			4:
				view.msaa_3d = Viewport.MSAA_4X
			2:
				view.msaa_3d = Viewport.MSAA_2X
			_:
				view.msaa_3d = Viewport.MSAA_DISABLED
	if not plot.plant_frame.is_empty():
		if bool(plot.is_cohort_landscape):
			plot._update_landscape_lod(true)
		else:
			plot.update_specimens(false)
			plot._update_grass_sward(plot.plant_frame, true)
