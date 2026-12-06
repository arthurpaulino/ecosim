extends RefCounted

static func stock_name(t: Dictionary, profiles: Dictionary) -> String:
	if t.has("label"):
		return t.label
	if t.has("source_taxon"):
		return t.source_taxon+" · "+t.field_tag if t.has("field_tag") else t.source_taxon
	if t.leaf_profile != null:
		return profiles[t.leaf_profile].taxon+" leaf profile"
	return t.form

static func specimen_name(plant: Dictionary,layout: Dictionary) -> String:
	if plant.has("planting_record"):
		var record: Dictionary = plant.planting_record
		return "%s · %s" % [record.get("taxon",plant.form),record.tag]
	if layout.initial_inventory.has(plant.id):
		var stem: Dictionary = layout.initial_inventory[plant.id]
		return "%s · %s" % [stem.taxon, stem.tag]
	if plant.get("class_taxon")!=null:
		return "%s · %d stems" % [plant.class_taxon,plant.stems]
	if plant.get("seed_taxon")!=null:
		return plant.seed_taxon
	if plant.leaf_profile == null:
		return plant.form
	return "%s · %s leaf profile" % [plant.form, layout.leaf_profiles[plant.leaf_profile].taxon]

## Opening stock and living individuals use the same plot-local names.
static func location_name(stem: Dictionary, layout: Dictionary) -> String:
	var x: float=stem.east_m/(layout.columns*layout.cell_m)
	var y: float=stem.north_m/(layout.rows*layout.cell_m)
	var ns := "north" if y>2.0/3 else ("south" if y<1.0/3 else "")
	var ew := "east" if x>2.0/3 else ("west" if x<1.0/3 else "")
	var place := ns+ew
	return "%s %s" % ["Central" if place.is_empty() else place.capitalize(),str(stem.form).to_lower()]

static func stock_title(stem: Dictionary, layout: Dictionary) -> String:
	var title:=stock_name(stem,layout.leaf_profiles)
	if stem.has("east_m") and title==stem.form:
		title=location_name(stem,layout)
	return "%s · #%d" % [title,stem.id]

static func individual_title(stem: Dictionary, layout: Dictionary) -> String:
	var title:=specimen_name(stem,layout)
	if title==stem.form:
		title=location_name(stem,layout)
	return "%s · #%d" % [title,stem.id]
