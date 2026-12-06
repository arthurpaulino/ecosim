extends MeshInstance3D
## A placement preview in the same east/north coordinate system as the Rust prism.
var width_m := 4.0
var depth_m := 3.0
var height_m := 3.0
var angle_deg := 0.0
var anchor := Vector3.ZERO

const EditorTheme = preload("res://editor_theme.gd")

func _init() -> void:
	mesh=BoxMesh.new()
	var material:=StandardMaterial3D.new()
	material.transparency=BaseMaterial3D.TRANSPARENCY_ALPHA
	material.albedo_color=EditorTheme.GIZMO_BUILDING
	material_override=material
	cast_shadow=GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	hide()

func refresh() -> void:
	mesh.size=Vector3(width_m,height_m,depth_m)
	position=anchor+Vector3.UP*height_m*0.5
	rotation.y=deg_to_rad(angle_deg)
	show()

func prism() -> Dictionary:
	var corners: Array=[]
	for corner: Vector2 in [Vector2(-1,-1),Vector2(1,-1),Vector2(1,1),Vector2(-1,1)]:
		var en:=Vector2(anchor.x,-anchor.z)+(corner*Vector2(width_m,depth_m)*0.5).rotated(rotation.y)
		corners.append([en.x,en.y])
	return {"footprint_en_m":corners,"base_up_m":anchor.y,"top_up_m":anchor.y+height_m}
