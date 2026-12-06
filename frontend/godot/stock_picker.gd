extends VBoxContainer
## Keep the exact Rust template ID even when several specimens share a display name.
## Optionally browse the bundled botanical species library alongside scenario planting stock.
signal history_error
signal chosen(id: int)
signal library_chosen(record: Dictionary)
signal source_changed(mode: String)

const Labels = preload("res://plant_labels.gd")
const EditorTheme = preload("res://editor_theme.gd")
const RECENT_LIMIT := 5

var selected_id: int = -1
var selected_title: String = ""
var selected_source: String = "stock" # "stock" | "library"
var selected_library_record: Dictionary = {}
var allow_library := false
var library_records: Array = []

var source_row := HBoxContainer.new()
var stock_tab := Button.new()
var library_tab := Button.new()
var summary := Button.new()
var query := LineEdit.new()
var results := ItemList.new()
var options: Dictionary = {}
var groups: Dictionary = {}
var recent: Array[int] = []
var group: String = ""
var prefs: String = ""

func configure(layout: Dictionary, directory: String, species_entries: Array = []) -> void:
	options.clear()
	groups.clear()
	recent.clear()
	group = ""
	library_records = species_entries
	allow_library = not library_records.is_empty()
	prefs = directory.path_join("recent-stock.cfg") if not directory.is_empty() else ""
	for t: Dictionary in layout.templates:
		var name: String = t.get("label", t.get("source_taxon", Labels.stock_name(t, layout.leaf_profiles)))
		var title := Labels.stock_title(t, layout)
		var short_meta := "%s · %.2f m" % [str(t.form), float(t.height_m)]
		var detail := "%.2f m tall" % float(t.height_m)
		if t.has("east_m"):
			detail += " · %.1f m E, %.1f m N" % [float(t.east_m), float(t.north_m)]
		var profile: Dictionary = layout.leaf_profiles.get(t.leaf_profile, {})
		var search := "%s %s %s %s %s %s %s" % [
			title, detail, t.form, t.get("source_taxon", ""), t.get("field_tag", ""),
			profile.get("taxon", ""), t.get("provenance", ""),
		]
		options[int(t.id)] = {
			"title": title,
			"short_meta": short_meta,
			"detail": detail,
			"search": search.to_lower(),
		}
		if not groups.has(name):
			groups[name] = []
		groups[name].append(int(t.id))
	var config := ConfigFile.new()
	if not prefs.is_empty() and FileAccess.file_exists(prefs) and config.load(prefs) == OK:
		var saved: Variant = config.get_value("picker", "recent", [])
		if saved is Array:
			for id in saved:
				if id is int and options.has(id) and not recent.has(id) and recent.size() < RECENT_LIMIT:
					recent.append(id)
	setup_controls()

func configure_from(source) -> void:
	options = source.options
	groups = source.groups
	recent = source.recent
	prefs = source.prefs
	allow_library = false
	library_records = []
	setup_controls()

func setup_controls() -> void:
	if summary.get_parent() == null:
		source_row.add_theme_constant_override("separation", 3)
		stock_tab.focus_mode = Control.FOCUS_NONE
		stock_tab.toggle_mode = true
		stock_tab.text = "Site stock"
		stock_tab.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		EditorTheme.style_button(stock_tab, "pill")
		stock_tab.pressed.connect(func(): _set_source("stock"))
		library_tab.focus_mode = Control.FOCUS_NONE
		library_tab.toggle_mode = true
		library_tab.text = "Species library"
		library_tab.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		EditorTheme.style_button(library_tab, "pill")
		library_tab.pressed.connect(func(): _set_source("library"))
		source_row.add_child(stock_tab)
		source_row.add_child(library_tab)
		add_child(source_row)
		add_child(summary)
		add_child(query)
		add_child(results)
		summary.focus_mode = Control.FOCUS_NONE
		summary.alignment = HORIZONTAL_ALIGNMENT_LEFT
		summary.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		summary.pressed.connect(toggle_search)
		query.placeholder_text = "Search species, form, tag or #ID"
		query.clear_button_enabled = true
		query.text_changed.connect(func(_text):
			group = ""
			populate())
		query.text_submitted.connect(func(_text): activate_current())
		query.gui_input.connect(query_input)
		results.custom_minimum_size.y = 148
		results.allow_reselect = true
		results.item_clicked.connect(func(index, _position, mouse):
			if mouse == MOUSE_BUTTON_LEFT:
				choose(index))
		results.item_activated.connect(choose)
	source_row.visible = allow_library
	if selected_source == "library" and not allow_library:
		selected_source = "stock"
	stock_tab.set_pressed_no_signal(selected_source == "stock")
	library_tab.set_pressed_no_signal(selected_source == "library")
	if not options.is_empty():
		select_stock(recent.front() if not recent.is_empty() else options.keys()[0])
		summary.disabled = false
	elif allow_library:
		_set_source("library")
		summary.disabled = false
	else:
		summary.text = "No planting stock"
		summary.disabled = true
	collapse()

func _set_source(mode: String) -> void:
	selected_source = mode
	stock_tab.set_pressed_no_signal(mode == "stock")
	library_tab.set_pressed_no_signal(mode == "library")
	group = ""
	if mode == "library" and selected_library_record.is_empty() and not library_records.is_empty():
		select_library_record(library_records[0])
	elif mode == "stock" and selected_id >= 0 and options.has(selected_id):
		select_stock(selected_id)
	if query.visible:
		populate()
	source_changed.emit(mode)

func collapse() -> void:
	query.hide()
	results.hide()

func toggle_search() -> void:
	if query.visible:
		collapse()
		return
	query.clear()
	group = ""
	populate()
	query.show()
	results.show()
	query.grab_focus()

func select_stock(id: int) -> void:
	if not options.has(id):
		return
	selected_source = "stock"
	stock_tab.set_pressed_no_signal(true)
	library_tab.set_pressed_no_signal(false)
	selected_id = id
	selected_title = options[id].title
	summary.text = selected_title + "  ▾"
	summary.tooltip_text = options[id].detail

func select_library_record(rec: Dictionary) -> void:
	selected_source = "library"
	stock_tab.set_pressed_no_signal(false)
	library_tab.set_pressed_no_signal(true)
	selected_library_record = rec
	selected_title = "%s (%s)" % [str(rec.get("common_name", rec.get("taxon", ""))), str(rec.get("taxon", ""))]
	summary.text = selected_title + "  ▾"
	var form_name := str(rec.get("form", "tree")).capitalize()
	summary.tooltip_text = "%s · %s" % [form_name, str(rec.get("taxon", ""))]

func add_choice(text: String, value: Variant, detail: String = "") -> void:
	var i := results.add_item(text)
	results.set_item_metadata(i, value)
	results.set_item_tooltip(i, detail if not detail.is_empty() else text)

func populate() -> void:
	results.clear()
	var terms := Array(query.text.strip_edges().to_lower().split(" ", false))
	if selected_source == "library":
		for rec: Dictionary in library_records:
			var hay := "%s %s %s %s" % [
				str(rec.get("id", "")),
				str(rec.get("common_name", "")),
				str(rec.get("taxon", "")),
				str(rec.get("form", "")),
			]
			hay = hay.to_lower()
			if terms.all(func(term: String): return hay.contains(term)):
				var form_lbl := str(rec.get("form", "")).capitalize()
				var title := "%s · %s" % [str(rec.get("common_name", "")), form_lbl]
				var detail := "%s (%s)" % [str(rec.get("taxon", "")), form_lbl]
				add_choice(title, rec, detail)
		if results.item_count == 0:
			add_choice("No matching species", null)
			results.set_item_disabled(0, true)
		else:
			results.select(0)
		return
	if not terms.is_empty():
		for id: int in options:
			var haystack: String = options[id].search
			if terms.all(func(term: String):
				if term.begins_with("#") and term.substr(1).is_valid_int():
					return id == term.substr(1).to_int()
				return haystack.contains(term)):
				add_choice("%s · %s" % [options[id].title, options[id].short_meta], id, options[id].detail)
	elif not group.is_empty():
		add_choice("‹ All stock", null)
		for id: int in groups[group]:
			add_choice("%s · %s" % [options[id].title, options[id].short_meta], id, options[id].detail)
	else:
		for id in recent:
			add_choice("Recent · %s" % options[id].title, id, options[id].detail)
		for name: String in groups:
			var members: Array = groups[name]
			if members.size() > 1:
				add_choice("%s · %d specimens ›" % [name, members.size()], name)
			elif not recent.has(members[0]):
				var oid: int = members[0]
				add_choice("%s · %s" % [options[oid].title, options[oid].short_meta], oid, options[oid].detail)
	if results.item_count == 0:
		add_choice("No matching stock", null)
		results.set_item_disabled(0, true)
	else:
		results.select(0)

func query_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and event.keycode in [KEY_DOWN, KEY_UP]:
		var rows := results.get_selected_items()
		if not rows.is_empty():
			results.select(clampi(rows[0] + (1 if event.keycode == KEY_DOWN else -1), 0, results.item_count - 1))
			results.ensure_current_is_visible()
		query.accept_event()

func activate_current() -> void:
	var rows := results.get_selected_items()
	if not rows.is_empty():
		choose(rows[0])

func choose(index: int) -> void:
	if index < 0 or index >= results.item_count or results.is_item_disabled(index):
		return
	var value: Variant = results.get_item_metadata(index)
	if value is Dictionary:
		select_library_record(value)
		library_chosen.emit(value)
		collapse()
		query.release_focus()
	elif value is int:
		select_stock(value)
		chosen.emit(value)
		collapse()
		if remember(value) != OK:
			history_error.emit()
		query.release_focus()
	else:
		group = "" if value == null else str(value)
		populate()
		if not group.is_empty() and results.item_count > 1:
			results.select(1)
		query.grab_focus()

func remember(id: int) -> Error:
	if not options.has(id):
		return ERR_INVALID_PARAMETER
	if not recent.is_empty() and recent.front() == id:
		return OK
	recent.erase(id)
	recent.push_front(id)
	if recent.size() > RECENT_LIMIT:
		recent.pop_back()
	if prefs.is_empty():
		return OK
	var config := ConfigFile.new()
	config.set_value("picker", "recent", recent)
	var tmp := prefs + "." + Crypto.new().generate_random_bytes(8).hex_encode() + ".tmp"
	var error := config.save(tmp)
	if error == OK:
		error = DirAccess.rename_absolute(tmp, prefs)
	if error != OK:
		DirAccess.remove_absolute(tmp)
	return error
