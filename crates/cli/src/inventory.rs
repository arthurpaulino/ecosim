//! Bind a tagged census to the plot's explicit stock settings at the scenario origin.
use ecosim::{
    checksum,
    geodesy::Wgs84Point,
    living::{GeographicInventory, InitialInventory, Run, StemDiameter, StemObservation},
};
use serde_json::{Value, json};
use std::io::Write;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HEADER: [&str; 8] = [
    "plant_id", "stock_id", "tag", "taxon", "east_m", "north_m", "height_m", "dbh_cm",
];

/// Both opening and follow-up field sheets accept the same optional diameter columns.
pub(super) fn census_rows<'a, T: serde::de::DeserializeOwned>(
    bytes: &'a [u8],
    columns: &[&str],
    optional_columns: &[&str],
) -> Result<impl Iterator<Item = Result<(T, Option<StemDiameter>)>> + 'a> {
    let mut reader = csv::Reader::from_reader(bytes);
    let header = reader.headers()?;
    let mut base = csv::StringRecord::from(columns.to_vec());
    for &field in optional_columns {
        if header.get(base.len()) == Some(field) {
            base.push_field(field);
        }
    }
    let mut extended = base.clone();
    extended.push_field("stem_diameter_cm");
    extended.push_field("diameter_point");
    if header != &base && header != &extended {
        return Err(format!(
            "expected {}, optionally followed by stem_diameter_cm,diameter_point",
            base.iter().collect::<Vec<_>>().join(",")
        )
        .into());
    }
    Ok(reader.into_records().map(move |record| {
        let mut row = record?;
        let diameter = match (row.get(base.len()), row.get(base.len() + 1)) {
            (None, None) | (Some(""), Some("")) => None,
            (Some(value), Some(point)) => {
                let d = StemDiameter {
                    cm: value.parse()?,
                    measurement_point: point.into(),
                };
                d.validate()?;
                Some(d)
            }
            _ => return Err("incomplete stem diameter columns".into()),
        };
        row.truncate(base.len());
        Ok((row.deserialize(Some(&base))?, diameter))
    }))
}

pub(super) fn derive(input: &[u8], csv: &[u8], source: &str, period: &str) -> Result<Vec<u8>> {
    derive_registered(input, csv, source, period, None)
}

/// Attach earlier diameter measurements to explicitly identified opening survey stems.
pub(super) fn with_dbh_history(input: &[u8], csv: &[u8], source: &str) -> Result<Vec<u8>> {
    #[derive(serde::Deserialize)]
    struct Visit {
        plant_id: u32,
        tag: String,
        at_utc_s: ecosim::Tick,
        opening_at_utc_s: ecosim::Tick,
        dbh_cm: f64,
        dbh_height_m: f64,
    }
    Run::from_json(input)?;
    let mut doc: Value = serde_json::from_slice(input)?;
    let groups = doc["initial_inventories"]
        .as_array_mut()
        .ok_or("an opening inventory is required")?;
    let mut reader = csv::Reader::from_reader(csv);
    let header = [
        "plant_id",
        "tag",
        "at_utc_s",
        "opening_at_utc_s",
        "dbh_cm",
        "dbh_height_m",
    ];
    if !reader.headers()?.iter().eq(header) {
        return Err(format!("expected {}", header.join(",")).into());
    }
    let mut visits = std::collections::BTreeMap::new();
    for visit in reader.deserialize::<Visit>() {
        let visit = visit?;
        if visits.insert(visit.plant_id, visit).is_some() {
            return Err("duplicate plant ID in DBH history".into());
        }
    }
    if visits.is_empty() {
        return Err("empty DBH history".into());
    }
    let hash = checksum(csv);
    for group in groups {
        for stem in group["stems"]
            .as_array_mut()
            .ok_or("inventory stems are required")?
        {
            let id: u32 = serde_json::from_value(stem["plant_id"].clone())?;
            if let Some(visit) = visits.remove(&id) {
                if stem["tag"] != visit.tag || !stem["previous_dbh"].is_null() {
                    return Err(
                        format!("tag mismatch or history already present for plant {id}").into(),
                    );
                }
                stem["previous_dbh"] = json!({
                    "at_utc_s":visit.at_utc_s, "opening_at_utc_s":visit.opening_at_utc_s,
                    "dbh_cm":visit.dbh_cm, "dbh_height_m":visit.dbh_height_m,
                    "source":source, "projection_sha256":hash
                });
            }
        }
    }
    if let Some(id) = visits.keys().next() {
        return Err(format!("no opening inventory stem for plant {id}").into());
    }
    let bytes = serde_json::to_vec(&doc)?;
    Run::from_json(&bytes)?;
    Ok(bytes)
}

fn derive_registered(
    input: &[u8],
    csv: &[u8],
    source: &str,
    period: &str,
    wgs84: Option<GeographicInventory>,
) -> Result<Vec<u8>> {
    let base = Run::from_json(input)?;
    let stock = base.planting_templates();
    let mut doc: Value = serde_json::from_slice(input)?;
    // Mapped cohorts are reconstructed by the engine. Only rewrite the explicit stock list.
    let explicit: Vec<ecosim::living::Planting> = serde_json::from_value(doc["plants"].clone())?;
    let mut plants: std::collections::BTreeMap<_, _> =
        explicit.into_iter().map(|p| (p.id, p)).collect();
    let mut stems = Vec::new();
    for record in census_rows::<StemObservation>(
        csv,
        &HEADER,
        &["assigned_root_zone", "dbh_height_m", "included_in_class"],
    )? {
        let (mut obs, diameter) = record?;
        obs.stem_diameter = diameter;
        if [
            obs.east_m,
            obs.north_m,
            obs.height_m,
            obs.dbh_cm,
            obs.dbh_height_m,
        ]
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite())
        {
            return Err("inventory measurements must be finite".into());
        }
        let find = |id| stock.binary_search_by_key(&id, |p| p.id);
        let existing = find(obs.plant_id).ok();
        if existing.is_some() && obs.plant_id != obs.stock_id {
            return Err(format!(
                "stem {} already exists; bind its own stock ID",
                obs.plant_id.0
            )
            .into());
        }
        let position = obs.east_m.zip(obs.north_m);
        let mut plant = if let Ok(index) = find(obs.stock_id) {
            let specimen = &stock[index];
            if specimen.cohort.is_some() && obs.included_in_class != Some(obs.stock_id) {
                return Err("a tagged individual requires individual stock settings".into());
            }
            let mut plant = specimen.one_stem()?;
            plant.cohort = None;
            if let Some((east, north)) = position {
                plant.east_m = east;
                plant.north_m = north;
            } else if existing.is_none() {
                return Err(format!("new stem {} needs both local coordinates; prepare an explicitly positioned base stem for an unmapped tree",obs.tag).into());
            }
            plant
        } else {
            let catalog = base.nursery_stock();
            let index = catalog
                .binary_search_by_key(&obs.stock_id, |s| s.id)
                .map_err(|_| format!("unknown base stock ID {}", obs.stock_id.0))?;
            let (east, north) = position.ok_or("off-site stock requires both local coordinates")?;
            catalog[index].specimen_at(obs.plant_id, east, north)
        };
        if let Some(h) = obs.height_m {
            plant.height_m = h;
        }
        if let Some(zone) = obs.assigned_root_zone {
            plant.root_zone = Some(zone);
        }
        plant.id = obs.plant_id;
        plants.insert(plant.id, plant);
        if plants.len() > 1024 || stems.len() >= 1024 {
            return Err("initial inventory exceeds 1024 plants".into());
        }
        stems.push(obs);
    }
    let inventory = InitialInventory {
        source: source.into(),
        observation_period: period.into(),
        projection_sha256: checksum(csv),
        base_scenario_sha256: base.input_hash().into(),
        wgs84,
        stems,
    };
    let inventories = doc
        .as_object_mut()
        .unwrap()
        .entry("initial_inventories")
        .or_insert_with(|| json!([]));
    inventories
        .as_array_mut()
        .ok_or("expected an inventory list")?
        .push(serde_json::to_value(inventory)?);
    doc["plants"] = serde_json::to_value(plants.into_values().collect::<Vec<_>>())?;
    let mut bytes = serde_json::to_vec(&doc)?;
    bytes.push(b'\n');
    Run::from_json(&bytes)?;
    Ok(bytes)
}

pub(super) fn import(input: &[u8], csv: &[u8], source: &str, period: &str) -> Result<()> {
    let derived = derive(input, csv, source, period)?;
    std::io::stdout().lock().write_all(&derived)?;
    Ok(())
}

/// Normalize coordinates only. The ordinary census importer validates stock, optional
/// measurement columns and plot membership and preserves the checksum of the local sheet.
pub(super) fn import_geographic(
    input: &[u8],
    sheet: &[u8],
    source: &str,
    period: &str,
    origin: Wgs84Point,
) -> Result<()> {
    let local = local_sheet(sheet, origin)?;
    let registration = GeographicInventory {
        origin,
        sheet_sha256: checksum(sheet),
    };
    let derived = derive_registered(input, &local, source, period, Some(registration))?;
    std::io::stdout().lock().write_all(&derived)?;
    Ok(())
}

fn local_sheet(sheet: &[u8], origin: Wgs84Point) -> Result<Vec<u8>> {
    origin.validate()?;
    let mut reader = csv::Reader::from_reader(sheet);
    let mut writer = csv::Writer::from_writer(Vec::new());
    let header = reader.headers()?;
    if header.get(4) != Some("latitude_deg") || header.get(5) != Some("longitude_deg") {
        return Err(
            "geographic inventory requires latitude_deg,longitude_deg in place of east_m,north_m"
                .into(),
        );
    }
    writer.write_record(header.iter().enumerate().map(|(i, value)| match i {
        4 => "east_m",
        5 => "north_m",
        _ => value,
    }))?;
    for record in reader.records() {
        let record = record?;
        let point = Wgs84Point {
            latitude_deg: record[4].parse()?,
            longitude_deg: record[5].parse()?,
        };
        let [east, north] = point.east_north_from(origin)?.map(|m| m.0.to_string());
        writer.write_record(record.iter().enumerate().map(|(i, value)| match i {
            4 => &east,
            5 => &north,
            _ => value,
        }))?;
    }
    Ok(writer.into_inner()?)
}

pub(super) fn opening_basal_areas(r: &Run) -> Result<Value> {
    let mut areas = Vec::new();
    for inventory in r.initial_inventories() {
        areas.push(
            json!({"source":inventory.source,"observation_period":inventory.observation_period,
            "projection_sha256":inventory.projection_sha256,"basal_area":inventory.basal_area()?}),
        );
    }
    Ok(Value::Array(areas))
}

pub(super) fn inspect(input: &[u8]) -> Result<()> {
    let r = Run::from_json(input)?;
    let mut report = json!({"format":"initial-inventory","scenario_sha256":r.input_hash(),"origin_utc_s":r.garden().start(),
        "inventories":r.initial_inventories(),"initial_plants":r.planting_templates(),"basal_area_by_inventory":opening_basal_areas(&r)?});
    let mut initialized = serde_json::Map::new();
    for stem in r
        .initial_inventories()
        .iter()
        .flat_map(|g| &g.stems)
        .filter(|s| s.carbon.is_some())
    {
        let i = r
            .state()
            .plants
            .binary_search_by_key(&stem.plant_id, |p| p.id)
            .expect("validated initial plant");
        let plant = &r.state().plants[i];
        initialized.insert(stem.plant_id.0.to_string(),json!({"organs":plant.organs,"reserve_mol_c":plant.reserve_mol_c,"structural_mol_c":plant.structural_mol_c}));
    }
    if !initialized.is_empty() {
        report["initial_plants_support"] = json!(
            "Base planting templates. Per-stem opening carbon appears in initialized_carbon_by_plant_id."
        );
        report["initialized_carbon_by_plant_id"] = Value::Object(initialized);
    }
    let mut members = std::collections::BTreeMap::<_, Vec<_>>::new();
    for plant in &r.state().plants {
        if let Some(class) = &plant.opening_class {
            members.entry(class.id).or_default().push(plant.id);
        }
    }
    if !members.is_empty() {
        let mut partitions = Vec::new();
        for (id, tagged) in members {
            let inputs = r.planting_templates();
            let source = &inputs[inputs
                .binary_search_by_key(&id, |p| p.id)
                .expect("inclusive class template")];
            let plants = &r.state().plants;
            let remainder = plants.binary_search_by_key(&id, |p| p.id).ok().map(|i| {
                let plant = &plants[i];
                json!({"stems":plant.stems(),"structural_mol_c":plant.structural_mol_c,
                    "reserve_mol_c":plant.reserve_mol_c,"organs":plant.organs})
            });
            partitions.push(json!({"class_id":id,"original_stems":source.cohort.as_ref().unwrap().stems,
                "original_structural_mol_c":source.structural_mol_c,"original_reserve_mol_c":source.reserve_mol_c,
                "tagged_plant_ids":tagged,"remaining_class":remainder}));
        }
        report["opening_class_partitions"] = json!(partitions);
        report["initial_plants_support"] = json!(
            "Declared stock templates include inclusive source counts. Opening class partitions give each live remainder after assigning tagged members. See initialized_carbon_by_plant_id when a field sheet supplies individual tissue stocks."
        );
    }
    if let Some(config) = r.inventory_allometry() {
        report["inventory_allometry"] = serde_json::to_value(config)?;
        report["initial_biomass_by_plant_id"] = serde_json::to_value(r.inventory_biomass())?;
    }
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &[u8] = include_bytes!("../../../data/layered.json");

    #[test]
    fn diameter_history_projects_the_tagged_stems_own_interval() -> Result<()> {
        let at = Run::from_json(BASE)?.garden().start().0;
        let opening = derive(BASE, b"plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm,dbh_height_m\n1,1,A,Example,,,,12,1.3\n2,2,B,Example,,,,8,1.3\n", "opening sheet", "opening visit")?;
        let year = 365 * 86400;
        let header = "plant_id,tag,at_utc_s,opening_at_utc_s,dbh_cm,dbh_height_m";
        let sheet = |id, tag, prior, opening, height| {
            format!("{header}\n{id},{tag},{prior},{opening},10,{height}\n")
        };
        let history = sheet(1, "A", at - 2 * year, at, 1.3);
        let input = with_dbh_history(&opening, history.as_bytes(), "earlier sheet")?;
        let run = Run::from_json(&input)?;
        let target = ecosim::Tick(at + 3 * year);
        let rows = run.previous_interval_dbh(target)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tag, "A");
        assert_eq!(
            rows[0].previous.projection_sha256,
            Some(checksum(history.as_bytes()))
        );
        assert_eq!(rows[0].projected_dbh_cm, Some(15.));
        assert_eq!(
            run.previous_interval_dbh(ecosim::Tick(at))?[0].projected_dbh_cm,
            Some(12.)
        );
        assert!(
            Run::from_json(&opening)?
                .previous_interval_dbh(target)?
                .is_empty()
        );
        assert_eq!(
            Run::from_json(&opening)?.state().hash()?,
            run.state().hash()?
        );
        assert!(with_dbh_history(&input, history.as_bytes(), "duplicate").is_err());
        for bad in [
            sheet(1, "B", at - year, at, 1.3),
            sheet(3, "A", at - year, at, 1.3),
            sheet(1, "A", at, at, 1.3),
            sheet(1, "A", at - year, at + 1, 1.3),
            sheet(1, "A", at - year, at, 1.5),
        ] {
            assert!(with_dbh_history(&opening, bad.as_bytes(), "earlier sheet").is_err());
        }
        Ok(())
    }

    #[test]
    fn an_observed_tree_debits_each_opening_tissue_and_preserves_class_age() -> Result<()> {
        let base = include_bytes!("../../../data/stand-classes.json");
        let csv = b"plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm,included_in_class\n17,1,A,Synthetic broadleaf class,0.5,0.5,1.8,,1\n";
        let members = derive(base, csv, "field", "opening")?;
        let measured = b"inventory_source,tag,leaf_mol_c,wood_mol_c,root_mol_c,reserve_mol_c\nfield,A,1,2,0.5,0.25\n";
        let meta = include_bytes!("../../../data/sites/curvelo/provenance.json");
        let funded = crate::carbon_inventory::derive(&members, measured, meta)?;
        let run = Run::from_json(&funded)?;
        let original = Run::from_json(base)?;
        let plant = |id| run.state().plants.iter().find(|p| p.id.0 == id).unwrap();
        let source = &original.state().plants[0];
        let remaining = plant(1);
        let tagged = plant(17);
        assert_eq!(remaining.stems() + tagged.stems(), source.stems());
        assert_eq!(tagged.height_m, 1.8);
        assert_eq!(
            tagged.opening_class.as_ref().unwrap().established_at,
            source.cohort.as_ref().unwrap().established_at
        );
        let parts = |p: &ecosim::living::Plant| {
            let o = p.organs.as_ref().unwrap();
            [o.wood_mol_c, o.leaf_mol_c, o.root_mol_c, p.reserve_mol_c]
        };
        for ((left, assigned), total) in parts(remaining)
            .into_iter()
            .zip(parts(tagged))
            .zip(parts(source))
        {
            assert!((left + assigned - total).abs() <= total * f64::EPSILON);
        }
        assert_eq!(parts(tagged), [2., 1., 0.5, 0.25]);
        // A stand-wide release at maturity must trace the surveyed mother to its
        // individual ID, alongside the remaining mothers represented by the class.
        let mut scenario: Value = serde_json::from_slice(&funded)?;
        let release = ecosim::Tick(run.state().at.0 + run.step_seconds());
        scenario["plants"][0]["cohort"]["established_at"] =
            json!(run.state().at.0 - 2 * 366 * 86400);
        scenario["demography"] = json!({
            "model":"plant-demography", "seed":1, "censuses":[], "crops":[{
                "at":release,"lot":500,"mother":{
                    "taxon":"Synthetic broadleaf class","minimum_age_years":1,"max_classes":2,
                    "area":{"west_m":0,"east_m":1,"south_m":0,"north_m":1}
                }, "max_seeds":64,"max_seeds_per_stem":1,"mol_c_per_seed":0.001,
                "reserve_fraction":1,"mg_n_per_seed":0,"construction_yield":1,
                "provenance":"Synthetic test of maternal identity."}]
        });
        let mut with_crop = Run::from_json(&serde_json::to_vec(&scenario)?)?;
        let state = with_crop.seek(release)?;
        let [group, individual] = &state.seed_crops[..] else {
            panic!("expected two maternal sources");
        };
        assert_eq!(group.source_class, Some(remaining.id));
        assert_eq!(individual.source_class, None);
        assert_eq!(individual.source_plant, Some(tagged.id));
        assert_eq!(individual.realized, 1);
        assert_eq!(
            state.seed_lots[&individual.lot].maternal_plant,
            Some(tagged.id)
        );
        let mut excessive = String::from_utf8(measured.to_vec())?;
        // Aggregate carbon would fit, but the available leaf carbon would be overdrawn.
        excessive = excessive.replace("field,A,1,2", "field,A,17,2");
        assert!(crate::carbon_inventory::derive(&members, excessive.as_bytes(), meta).is_err());
        Ok(())
    }

    #[test]
    fn geographic_sheet_preserves_identity_and_rejects_mixed_frames() -> Result<()> {
        let base = include_bytes!("../../../data/bare-garden.json");
        let origin = Wgs84Point {
            latitude_deg: 0.,
            longitude_deg: 0.,
        };
        let header = "plant_id,stock_id,tag,taxon,latitude_deg,longitude_deg,height_m,dbh_cm,assigned_root_zone";
        // Use a nursery stock and retain a quoted name and leading zeros in the field ID.
        let csv = format!("{header}\n7,1,007,\"tree, unspecified\",0.000025,0.000043,,,4\n");
        let local = local_sheet(csv.as_bytes(), origin)?;
        let registration = |origin| {
            Some(GeographicInventory {
                origin,
                sheet_sha256: checksum(csv.as_bytes()),
            })
        };
        let bytes =
            derive_registered(base, &local, "test survey", "opening", registration(origin))?;
        let run = Run::from_json(&bytes)?;
        let sheet = &run.initial_inventories()[0];
        assert_eq!(sheet.projection_sha256, checksum(&local));
        assert_eq!(
            sheet.wgs84.as_ref().unwrap().sheet_sha256,
            checksum(csv.as_bytes())
        );
        let tree = &sheet.stems[0];
        assert_eq!(
            (&*tree.tag, &*tree.taxon, tree.height_m),
            ("007", "tree, unspecified", None)
        );
        assert!((4.7..4.9).contains(&tree.east_m.unwrap()));
        assert!((2.7..2.9).contains(&tree.north_m.unwrap()));
        let second = String::from_utf8(local)?.replace("7,1,007", "8,1,008");
        assert!(
            derive_registered(
                &bytes,
                second.as_bytes(),
                "second",
                "opening",
                registration(origin)
            )
            .is_ok()
        );
        let another = Wgs84Point {
            longitude_deg: 1.,
            ..origin
        };
        assert!(
            derive_registered(
                &bytes,
                second.as_bytes(),
                "second",
                "opening",
                registration(another)
            )
            .is_err()
        );
        for invalid in [
            csv.replace("0.000025", ""),
            csv.replace("0.000025", "NaN"),
            csv.replace("latitude_deg", "east_m"),
        ] {
            assert!(local_sheet(invalid.as_bytes(), origin).is_err());
        }
        Ok(())
    }

    #[test]
    fn tagged_inventory_can_share_a_cell_with_mapped_classes_without_reinstantiating_them()
    -> Result<()> {
        let base = include_bytes!("../../../data/mapped-forest.json");
        let csv = b"plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm\n500,1,seedling-A,Recorded individual taxon,50,50,1.2,\n";
        let scenario = derive(base, csv, "Synthetic tag sheet", "opening visit")?;
        let run = Run::from_json(&scenario)?;
        let census = run.community_census()?;
        assert_eq!(
            run.state().plants.len(),
            Run::from_json(base)?.state().plants.len() + 1
        );
        let observed = census
            .rows
            .iter()
            .find(|r| r.taxon.as_deref() == Some("Recorded individual taxon"))
            .unwrap();
        assert_eq!(
            (observed.stems, observed.cell.0, observed.established_at),
            (1, 0, None)
        );
        Ok(())
    }
    const CAMPUS: &[u8] = include_bytes!("../../../data/sites/dois-vizinhos/campus-stems.csv");

    fn import_rows(input: &[u8], rows: &str) -> Result<Vec<u8>> {
        derive(
            input,
            format!("{}\n{rows}", HEADER.join(",")).as_bytes(),
            "field book",
            "spring census",
        )
    }

    #[test]
    fn only_recorded_dbh_contributes_to_inventory_basal_area_and_allometry() -> Result<()> {
        let mut base: Value = serde_json::from_slice(BASE)?;
        base["inventory_allometry"] = serde_json::from_slice(include_bytes!(
            "../../../data/sites/dois-vizinhos/campus-allometry.json"
        ))?;
        let bytes = serde_json::to_vec(&base)?;
        let header = format!("{},stem_diameter_cm,diameter_point", HEADER.join(","));
        let input = |rows: &str| {
            derive(
                &bytes,
                format!("{header}\n{rows}").as_bytes(),
                "field",
                "visit",
            )
        };
        let known = "1,1,A,Cariniana legalis,,,1.4,,20,root collar";
        let second = "2,2,B,palm,,,1.2,20,,";
        let mut r = Run::from_json(&input(&format!("{known}\n{second}"))?)?;
        let group = &r.initial_inventories()[0];
        assert_eq!(
            group.stems[0]
                .stem_diameter
                .as_ref()
                .unwrap()
                .measurement_point,
            "root collar"
        );
        let summary = group.basal_area()?;
        assert_eq!((summary.tagged_stems, summary.stems_with_dbh), (2, 1));
        assert!(
            (summary.measured_dbh_subtotal_m2.unwrap() - std::f64::consts::PI * 0.01).abs() < 1e-15
        );
        assert_eq!(
            r.inventory_biomass()[&group.stems[0].plant_id],
            ecosim::allometry::BiomassEstimate::MissingMeasuredDimensions
        );
        let end = r.garden().end_exclusive();
        assert_eq!(
            r.seek(end)?.hash()?,
            Run::from_json(&bytes)?.seek(end)?.hash()?
        );
        let only = Run::from_json(&input("1,1,A,tree,,,,,5,unspecified")?)?;
        assert_eq!(
            only.initial_inventories()[0]
                .basal_area()?
                .measured_dbh_subtotal_m2,
            None
        );
        for reading in [
            "4,",
            "0,root collar",
            "NaN,unspecified",
            ",root collar",
            "-1,unspecified",
        ] {
            assert!(input(&format!("1,1,A,tree,,,,,{reading}")).is_err());
        }
        Ok(())
    }

    #[test]
    fn individual_measurements_keep_their_units_and_source() {
        let mut base: Value =
            serde_json::from_slice(include_bytes!("../../../data/living.json")).unwrap();
        base["events"] = json!([]);
        let tree = base["plants"][0].clone();
        for p in base["plants"].as_array_mut().unwrap() {
            let original = p.clone();
            *p = tree.clone();
            for key in ["id", "east_m", "north_m"] {
                p[key] = original[key].clone();
            }
        }
        let bytes = serde_json::to_vec(&base).unwrap();
        let original = Run::from_json(&bytes).unwrap();
        let output = derive(&bytes, CAMPUS, "Lima Table 2", "date unspecified").unwrap();
        assert_eq!(
            output,
            derive(&bytes, CAMPUS, "Lima Table 2", "date unspecified").unwrap()
        );
        let run = Run::from_json(&output).unwrap();
        let inventory = &run.initial_inventories()[0];
        assert_eq!(inventory.base_scenario_sha256, checksum(&bytes));
        assert_eq!(inventory.projection_sha256, checksum(CAMPUS));
        assert_eq!(inventory.stems.len(), 6);
        for (i, (stem, (height, diameter))) in inventory
            .stems
            .iter()
            .zip([
                (21.5, 51.4),
                (23.1, 62.4),
                (22.6, 53.4),
                (20.6, 52.6),
                (18.9, 32.7),
                (22.9, 59.9),
            ])
            .enumerate()
        {
            assert_eq!(stem.tag, format!("A{}", i + 1));
            assert_eq!(stem.taxon, "Cariniana legalis");
            assert_eq!((stem.height_m, stem.dbh_cm), (Some(height), Some(diameter)));
            assert_eq!(stem.dbh_height_m, Some(1.30));
            assert_eq!((stem.east_m, stem.north_m), (None, None));
            let mut expected = serde_json::to_value(&original.planting_templates()[i]).unwrap();
            expected["height_m"] = json!(height);
            assert_eq!(
                serde_json::to_value(&run.planting_templates()[i]).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn new_stems_inherit_the_original_selected_stock() {
        let derived = import_rows(BASE, "1,1,A,tree,,,4,\n3,1,B,tree,0.6,0.4,,5").unwrap();
        let orig: Value = serde_json::from_slice(BASE).unwrap();
        let doc: Value = serde_json::from_slice(&derived).unwrap();
        let original = Run::from_json(BASE).unwrap();
        let mut expected = serde_json::to_value(&original.planting_templates()[0]).unwrap();
        expected["id"] = json!(3);
        expected["east_m"] = json!(0.6);
        expected["north_m"] = json!(0.4);
        assert_eq!(doc["plants"][2], expected);
        assert_eq!(doc["plants"][0]["height_m"], 4.);
        assert_eq!(
            doc["plants"][1],
            serde_json::to_value(&original.planting_templates()[1]).unwrap()
        );
        assert_eq!(doc["environment"], orig["environment"]);
        assert_eq!(doc["events"], orig["events"]);
        assert_eq!(doc["soil_profile"], orig["soil_profile"]);
        assert!(import_rows(&derived, "2,2,A,tree,,,1,").is_err());
        assert!(import_rows(&derived, "1,1,Z,tree,,,1,").is_err());
        assert!(import_rows(&derived, "2,2,C,tree,,,1,").is_ok());
        for (key, value) in [
            ("height_m", json!(8)),
            ("east_m", json!(0.7)),
            ("stock_id", json!(99)),
        ] {
            let mut invalid = doc.clone();
            invalid["initial_inventories"][0]["stems"][1][key] = value;
            assert!(
                Run::from_json(&serde_json::to_vec(&invalid).unwrap()).is_err(),
                "{key}"
            );
        }
    }

    #[test]
    fn opening_inventory_can_use_off_site_stock_on_bare_ground() -> Result<()> {
        let base = include_bytes!("../../../data/bare-garden.json");
        let rows = |stems: &str| format!("{},assigned_root_zone\n{stems}", HEADER.join(","));
        let import = |input: &[u8], stems: &str| {
            derive(input, rows(stems).as_bytes(), "mapped census", "opening")
        };
        let first = import(base, "7,1,A,tree,2,7,1.8,,1")?;
        let bytes = import(&first, "8,1,B,tree,7,7,,,2")?;
        let mut run = Run::from_json(&bytes)?;
        let ids = |r: &Run| r.state().plants.iter().map(|p| p.id.0).collect::<Vec<_>>();
        assert_eq!(ids(&run), [7, 8]);
        assert_eq!(run.nursery_stock().len(), 1);
        assert_eq!(run.planting_templates()[0].height_m, 1.8);
        assert_eq!(
            run.planting_templates()[1].height_m,
            run.nursery_stock()[0].height_m
        );
        assert_eq!(run.initial_inventories()[1].stems[0].height_m, None);
        let end = run.garden().end_exclusive();
        let state = serde_json::to_vec(run.seek(end)?)?;
        run.seek(run.garden().start())?;
        assert_eq!(serde_json::to_vec(run.seek(end)?)?, state);
        for invalid in [
            "7,1,A,tree,,,1.8,,1",
            "7,1,A,tree,2,7,1.8,,",
            "1,1,A,tree,2,7,1.8,,1",
        ] {
            assert!(import(base, invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn mapped_stem_can_use_site_roots_independently_of_stock() -> Result<()> {
        let base = include_bytes!("../../../data/physical-roots.json");
        let rows = |zone: &str, point: &str| {
            format!(
                "{},assigned_root_zone,stem_diameter_cm,diameter_point\n7,1,A,tree,{point},1.2,,{zone},2,root collar",
                HEADER.join(",")
            )
        };
        let import = |csv: String| {
            derive(
                base,
                csv.as_bytes(),
                "synthetic mapped positions",
                "opening",
            )
        };
        let csv = rows("2", "6.5,7");
        let bytes = import(csv.clone())?;
        let r = Run::from_json(&bytes)?;
        let inventory = &r.initial_inventories()[0];
        assert_eq!(inventory.projection_sha256, checksum(csv.as_bytes()));
        assert_eq!(inventory.stems[0].assigned_root_zone, Some(2));
        assert_eq!(inventory.stems[0].stock_id.0, 1);
        let added = &r.planting_templates()[6];
        assert_eq!(added.root_zone, Some(2));
        assert_eq!(added.form, r.planting_templates()[0].form);
        let opening = r.soil_water_snapshot();
        let shared = opening.root_zone_water(added.id)?;
        assert_eq!(
            shared.stored_water_m3,
            opening
                .root_zone_water(ecosim::uptake::PlantId(2))?
                .stored_water_m3
        );
        for invalid in [
            rows("1", "6.5,7"),
            rows("99", "6.5,7"),
            rows("", "6.5,7"),
            rows("2", "8,7"),
        ] {
            assert!(import(invalid).is_err());
        }
        let inherited = Run::from_json(&import(rows("", "2,7"))?)?;
        assert_eq!(inherited.planting_templates()[6].root_zone, Some(1));
        assert_eq!(
            inherited.initial_inventories()[0].stems[0].assigned_root_zone,
            None
        );
        assert!(derive(BASE, rows("2", "0.5,0.5").as_bytes(), "field", "opening").is_err());
        let mut changed: Value = serde_json::from_slice(&bytes)?;
        changed["initial_inventories"][0]["stems"][0]["assigned_root_zone"] = json!(1);
        assert!(Run::from_json(&serde_json::to_vec(&changed)?).is_err());
        Ok(())
    }

    #[test]
    fn contradictory_or_nonfinite_observations_are_rejected() {
        let classes = include_bytes!("../../../data/stand-classes.json");
        assert!(import_rows(classes, "1,1,A,T,,,2,").is_err());
        for rows in [
            "",
            "1,2,A,T,,,3,",
            "1,1,A,T,,,,",
            "1,1,A,T,0.5,,2,",
            "3,1,A,T,,,2,",
            "3,99,A,T,0.5,0.5,2,",
            "1,1,A,T,16,14,2,",
            "1,1,A,T,,,1,0",
            "1,1,A,T,,,1,NaN",
            "1,1,A,T,,,inf,1",
            "1,1,A,T,,,1,\n2,2,A,T,,,2,",
            "1,1,A,T,,,1,\n1,1,B,T,,,2,",
        ] {
            assert!(import_rows(BASE, rows).is_err(), "{rows}");
        }
    }

    #[test]
    fn a_dbh_record_alone_preserves_the_entire_growth_trajectory() {
        let derived = import_rows(BASE, "1,1,A,tree,,,,42").unwrap();
        let mut base = Run::from_json(BASE).unwrap();
        let mut with_census = Run::from_json(&derived).unwrap();
        let end = base.garden().end_exclusive();
        for at in [end, base.garden().start(), end] {
            assert_eq!(
                serde_json::to_vec(base.seek(at).unwrap()).unwrap(),
                serde_json::to_vec(with_census.seek(at).unwrap()).unwrap()
            );
        }
        assert_eq!(
            with_census.initial_inventories()[0].stems[0].dbh_cm,
            Some(42.)
        );
    }

    #[test]
    fn allometry_uses_census_dimensions_and_a_declared_taxon_density() -> Result<()> {
        use ecosim::allometry::{BiomassEstimate::*, MODEL};
        use ecosim::uptake::PlantId;
        let mut base: Value = serde_json::from_slice(BASE)?;
        let config: Value = serde_json::from_slice(include_bytes!(
            "../../../data/sites/dois-vizinhos/campus-allometry.json"
        ))?;
        base["inventory_allometry"] = config.clone();
        let bytes = serde_json::to_vec(&base)?;
        let rows = "1,1,A,Cariniana legalis,,,23.1,62.4\n2,2,B,Cariniana legalis,,,10,12\n3,1,C,Unknown,0.5,0.5,4,10\n4,1,D,Cariniana legalis,0.5,0.5,,20\n5,1,E,Cariniana legalis,0.5,0.5,1,3";
        let configured = import_rows(&bytes, rows)?;
        let plain = import_rows(BASE, rows)?;
        let mut run = Run::from_json(&configured)?;
        let mut control = Run::from_json(&plain)?;
        assert!(control.inventory_biomass().is_empty());
        assert!(run.component_hashes().contains_key(MODEL));
        let at = run.garden().end_exclusive();
        assert_eq!(run.seek(at)?.hash()?, control.seek(at)?.hash()?);
        let values = run.inventory_biomass();
        let Estimated { aboveground_dry_kg } = values[&PlantId(1)] else {
            panic!("expected estimate")
        };
        // Independent unit check against Chave et al. eq. 4, which uses basic
        // density in g/cm³. The campus file supplies 474 kg/m³ for this taxon.
        let rho_g_cm3 = 0.474;
        let (dbh_cm, height_m) = (62.4_f64, 23.1);
        let paper_kg = 0.0673 * (rho_g_cm3 * dbh_cm.powi(2) * height_m).powf(0.976);
        assert!((aboveground_dry_kg - paper_kg).abs() < 1e-8);
        for (id, reason) in [
            (2, UnsupportedForm),
            (3, MissingWoodDensity),
            (4, MissingMeasuredDimensions),
            (5, DiameterOutsideCalibration),
        ] {
            assert_eq!(values[&PlantId(id)], reason);
        }
        for (field, value) in [
            ("basic_kg_m3", json!(0)),
            ("source", json!("")),
            ("support", json!("   ")),
        ] {
            let mut invalid = base.clone();
            invalid["inventory_allometry"]["wood_density"]["Cariniana legalis"][field] = value;
            assert!(Run::from_json(&serde_json::to_vec(&invalid)?).is_err());
        }
        base["inventory_allometry"]["model"] = json!("unknown");
        assert!(Run::from_json(&serde_json::to_vec(&base)?).is_err());
        Ok(())
    }
}
