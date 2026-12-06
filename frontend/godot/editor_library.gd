extends RefCounted
## Presentation bookmarks live beside ordinary, independently replayable Rust archives.

signal changed
var directory: String
var entries := {}
var removed := {}

func finite_number(value: Variant) -> bool:
	return (value is float or value is int) and is_finite(float(value))

func digest(value: Variant) -> bool:
	return value is String and value.length()==64 and value.is_valid_hex_number(false)

func vector_components(value: Variant) -> bool:
	return value is Array and value.size()==3 and value.all(finite_number)

func valid_marker(id: String, data: Variant) -> bool:
	if not data is Dictionary or not data.get("name") is String:
		return false
	match data.get("kind"):
		"view":
			return (
				vector_components(data.get("orbit_pivot"))
				and finite_number(data.get("orbit_distance"))
				and float(data.get("orbit_distance")) > 0.0
				and finite_number(data.get("orbit_yaw"))
				and finite_number(data.get("orbit_pitch"))
				and typeof(data.get("orthographic", false)) == TYPE_BOOL
			)
		"area":
			return data.get("cells") is Array and data.cells.size()<=65536 and data.cells.all(func(v): return finite_number(v) and v==floor(v) and v>=0 and v<65536)
		"checkpoint":
			return digest(data.get("manifest")) and finite_number(data.get("at"))
		"branch":
			return digest(id) and digest(data.get("parent")) and finite_number(data.get("at"))
	return false

func open(source: String) -> Error:
	entries.clear()
	removed.clear()
	directory = ProjectSettings.globalize_path("user://worlds/"+source)
	var error := DirAccess.make_dir_recursive_absolute(directory)
	if error != OK:
		return error
	for file in DirAccess.get_files_at(directory):
		if file.ends_with(".json"):
			var data: Variant = JSON.parse_string(FileAccess.get_file_as_string(directory.path_join(file)))
			if valid_marker(file.get_basename(),data):
				entries[file.get_basename()] = data
	changed.emit()
	return OK

func put(data: Dictionary, id := "") -> String:
	if id.is_empty():
		id = Crypto.new().generate_random_bytes(16).hex_encode()
	var path := directory.path_join(id+".json")
	var tmp := path+"."+Crypto.new().generate_random_bytes(8).hex_encode()+".tmp"
	var file := FileAccess.open(tmp,FileAccess.WRITE)
	if file == null:
		return ""
	var good := file.store_string(JSON.stringify(data,"",false,true))
	file.close()
	if not good or DirAccess.rename_absolute(tmp,path)!=OK:
		DirAccess.remove_absolute(tmp)
		return ""
	entries[id]=data.duplicate(true)
	changed.emit()
	return id

func remove_marker(id: String) -> bool:
	if not entries.has(id) or entries[id].kind=="branch":
		return false
	if DirAccess.remove_absolute(directory.path_join(id+".json"))!=OK:
		return false
	removed={"id":id,"data":entries[id]}
	entries.erase(id)
	changed.emit()
	return true

func undo_remove() -> bool:
	if removed.is_empty() or put(removed.data,removed.id).is_empty():
		return false
	removed.clear()
	return true

func archive(manifest: String) -> String:
	return directory.path_join(manifest+".archive")

func branch_name(manifest: String) -> String:
	return entries.get(manifest,{}).get("name","Branch "+manifest.left(7))
