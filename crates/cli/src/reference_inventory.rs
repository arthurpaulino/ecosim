//! Join a reference table and raster. Living stock settings are separate inputs.
use crate::community_grid::{install, read_raster};
use ecosim::{
    Tick, checksum,
    forest_inventory::{ForestInventory, ReferenceCohort, ReferenceTable, ReportedStock},
    living::CommunityImportSource,
    uptake::PlantId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, btree_map::Entry};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct SourceRow {
    map_code: u32,
    species_name: Option<String>,
    cohort_age: Option<u32>,
    cohort_biomass: Option<f64>,
    wood_biomass: Option<f64>,
    leaf_biomass: Option<f64>,
}

fn read_landis_ages<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Result<ReferenceTable> {
    let mut classes = BTreeMap::<u32, Vec<ReferenceCohort>>::new();
    let mut current = None;
    for (index, line) in lines {
        let fields = crate::community_grid::landis_fields(line)?;
        let number = index + 1;
        if fields[0] == "MapCode" {
            if fields.len() != 2 {
                return Err(format!("line {number}: expected MapCode and one code").into());
            }
            let code = fields[1].parse()?;
            if classes.insert(code, Vec::new()).is_some() {
                return Err(format!("line {number}: repeated MapCode {code}").into());
            }
            current = Some(code);
            continue;
        }
        let cohorts = current
            .and_then(|code| classes.get_mut(&code))
            .ok_or_else(|| format!("line {number}: species before MapCode"))?;
        if fields.len() < 2 {
            return Err(format!("line {number}: species requires at least one age").into());
        }
        for age in &fields[1..] {
            let age_class_years = age.parse::<u32>().ok().filter(|age| *age > 0)
                .ok_or_else(|| format!("line {number}: expected a positive integer age, found {age:?}; annotated biomass requires an explicit density table"))?;
            cohorts.push(ReferenceCohort {
                taxon: fields[0].clone(),
                stock: ReportedStock {
                    age_class_years,
                    aboveground_dry_g_m2: None,
                    wood_dry_g_m2: None,
                    leaf_dry_g_m2: None,
                },
            });
        }
    }
    Ok(ReferenceTable::new(classes)?)
}

pub(super) fn read_table(table: &[u8]) -> Result<ReferenceTable> {
    let text = std::str::from_utf8(table)?.trim_start_matches('\u{feff}');
    let mut lines = text.lines().enumerate().filter(|(_, line)| {
        let line = line.trim();
        !line.is_empty() && !line.starts_with(">>") && !line.starts_with("<<")
    });
    if let Some((_, header)) = lines.next()
        && header.split_whitespace().next() == Some("LandisData")
    {
        if crate::community_grid::landis_fields(header)? != ["LandisData", "Initial Communities"] {
            return Err("expected LandisData \"Initial Communities\"".into());
        }
        return read_landis_ages(lines);
    }
    let mut csv = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(table);
    let mut headers = csv.headers()?.iter().collect::<Vec<_>>();
    headers.sort_unstable();
    if ![
        vec!["CohortAge", "MapCode", "SpeciesName"],
        vec!["CohortAge", "CohortBiomass", "MapCode", "SpeciesName"],
        vec![
            "CohortAge",
            "CohortBiomass",
            "LeafBiomass",
            "MapCode",
            "SpeciesName",
            "WoodBiomass",
        ],
    ]
    .contains(&headers)
    {
        return Err("expected MapCode,SpeciesName,CohortAge with optional CohortBiomass or all three RICB biomass columns".into());
    }
    let mut classes: BTreeMap<u32, Vec<ReferenceCohort>> = BTreeMap::new();
    for row in csv.deserialize() {
        let row: SourceRow = row?;
        match (row.species_name, row.cohort_age) {
            (Some(taxon), Some(age_class_years)) => {
                let cohort = ReferenceCohort {
                    taxon,
                    stock: ReportedStock {
                        age_class_years,
                        aboveground_dry_g_m2: row.cohort_biomass,
                        wood_dry_g_m2: row.wood_biomass,
                        leaf_dry_g_m2: row.leaf_biomass,
                    },
                };
                match classes.entry(row.map_code) {
                    Entry::Occupied(mut e) if !e.get().is_empty() => e.get_mut().push(cohort),
                    Entry::Vacant(e) => {
                        e.insert(vec![cohort]);
                    }
                    _ => return Err("bare community also contains cohorts".into()),
                }
            }
            (None, None)
                if [row.cohort_biomass, row.wood_biomass, row.leaf_biomass]
                    .iter()
                    .all(Option::is_none) =>
            {
                if classes.insert(row.map_code, Vec::new()).is_some() {
                    return Err("duplicate or occupied bare community".into());
                }
            }
            _ => {
                return Err(
                    "each occupied community row requires a species name and source age class"
                        .into(),
                );
            }
        }
    }
    Ok(ReferenceTable::new(classes)?)
}

fn read(table: &[u8], raster: &[u8]) -> Result<ForestInventory> {
    let map = read_raster(raster)?;
    let mut inventory = read_table(table)?.on_grid(map.grid, map.rows)?;
    inventory.projected_map = map.projected_map;
    Ok(inventory)
}

pub(crate) fn report(
    table: &[u8],
    table_source: &str,
    raster: Option<(&[u8], &str)>,
) -> Result<Value> {
    if table_source.trim().is_empty() {
        return Err("identify the inventory table source".into());
    }
    let mut report = json!({
        "model":ecosim::forest_inventory::MODEL,
        "table_source":table_source,
        "table_sha256":checksum(table),
        "implementation_sha256":checksum(include_bytes!("../../engine/src/community/forest_inventory.rs")),
        "importer_sha256":checksum(include_bytes!("reference_inventory.rs")),
        "landis_text_reader_sha256":checksum(include_bytes!("community_grid.rs"))
    });
    if let Some((bytes, source)) = raster {
        if source.trim().is_empty() {
            return Err("identify the map source".into());
        }
        report["inventory"] = serde_json::to_value(read(table, bytes)?)?;
        report["map_source"] = json!(source);
        report["raster_sha256"] = json!(checksum(bytes));
        report["raster_reader_sha256"] = json!(checksum(include_bytes!("forest_map.rs")));
    } else {
        report["table"] = serde_json::to_value(read_table(table)?)?;
    }
    Ok(report)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StockCrosswalk {
    protocol: String,
    table_source: String,
    map_source: String,
    stock_source: String,
    cell_width_m: f64,
    first_plant_id: PlantId,
    cohorts: Vec<StockAssignment>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StockAssignment {
    code: u32,
    taxon: String,
    age_class_years: u32,
    established_at: Option<Tick>,
    stock_id: PlantId,
    stems_per_cell: u32,
    root_zone: Option<u32>,
}

pub(crate) fn derive(
    base: &[u8],
    table: &[u8],
    raster: &[u8],
    crosswalk: &[u8],
) -> Result<Vec<u8>> {
    let x: StockCrosswalk = serde_json::from_slice(crosswalk)?;
    if x.protocol != "forest-stock-crosswalk"
        || [&x.table_source, &x.map_source, &x.stock_source]
            .iter()
            .any(|s| s.trim().is_empty())
    {
        return Err("forest stock crosswalk requires a supported protocol and separate table, map and stocking sources".into());
    }
    let inventory = read(table, raster)?;
    if inventory.grid.width_m.0 != x.cell_width_m {
        return Err("stocking cell width differs from the mapped inventory".into());
    }
    let mut assignments = BTreeMap::new();
    for a in x.cohorts {
        if assignments
            .insert((a.code, a.taxon.clone(), a.age_class_years), a)
            .is_some()
        {
            return Err("duplicate forest stock assignment".into());
        }
    }
    let mut communities = Vec::new();
    for class in inventory.communities.into_iter().filter(|c| c.cells > 0) {
        let mut cohorts = Vec::new();
        for c in class.cohorts {
            let key = (class.code, c.taxon, c.stock.age_class_years);
            let a = assignments.remove(&key).ok_or_else(|| {
                format!(
                    "missing stock for map code {}, taxon {}, source age class {}",
                    key.0, key.1, key.2
                )
            })?;
            let mut cohort = json!({"taxon":a.taxon,"stock_id":a.stock_id,"stems_per_cell":a.stems_per_cell,
                "established_at":a.established_at,"reference_stock":c.stock});
            if let Some(zone) = a.root_zone {
                cohort["root_zone"] = json!(zone);
            }
            cohorts.push(cohort);
        }
        communities.push(json!({"code":class.code,"cohorts":cohorts}));
    }
    if !assignments.is_empty() {
        return Err("stock assignment has no matching mapped species-age cohort".into());
    }
    let map = json!({"model":ecosim::living::COMMUNITY_MODEL,"source":x.stock_source,"first_plant_id":x.first_plant_id,"grid":inventory.grid,
        "rows_north_to_south":inventory.rows_north_to_south,"communities":communities,
        "reference_inventory":{"table_source":x.table_source,"map_source":x.map_source, "table_sha256":checksum(table)},
        "import_source": CommunityImportSource{base_scenario_sha256:checksum(base),legend_sha256:checksum(crosswalk),raster_sha256:checksum(raster),projected_map:inventory.projected_map}});
    install(
        &mut serde_json::from_slice(base)?,
        "opening_communities",
        map,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecosim::living::Run;

    const BASE: &[u8] = include_bytes!("../../../data/mapped-forest.json");
    const MAP: &[u8] = include_bytes!("../../../data/experiments/planting-communities.asc");
    const TABLE: &[u8] = include_bytes!("../../../data/experiments/mapped-forest-stock.csv");
    const STOCK: &[u8] = include_bytes!("../../../data/experiments/mapped-forest-crosswalk.json");

    #[test]
    fn fully_resolving_a_mapped_class_preserves_reference_stock_through_removal() -> Result<()> {
        let mut x: Value = serde_json::from_slice(STOCK)?;
        x["cohorts"][0]["stems_per_cell"] = json!(2);
        let base = derive(BASE, TABLE, MAP, &serde_json::to_vec(&x)?)?;
        let csv = "plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm,included_in_class\n500,100,A,Synthetic broadleaf class,25,25,,,100\n501,100,B,Synthetic broadleaf class,75,75,,,100\n";
        let site = crate::inventory::derive(&base, csv.as_bytes(), "mapped survey", "origin")?;
        let mut doc: Value = serde_json::from_slice(&site)?;
        doc["events"] =
            json!([{"at":1719792000,"sequence":1,"action":{"kind":"remove","plant":500}}]);
        let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
        let before = Run::from_json(&base)?;
        assert_eq!(
            run.state().stored_carbon_mol(),
            before.state().stored_carbon_mol()
        );
        assert!(!run.state().plants.iter().any(|p| p.id.0 == 100));
        let report = run.community_census()?;
        let row = &report.reference_inventory.as_ref().unwrap().rows[0];
        assert_eq!((row.opening_stems, row.living_stems), (2, 2));
        let original = before.community_census()?.reference_inventory.unwrap();
        assert_eq!(row.living_wood_mol_c, original.rows[0].living_wood_mol_c);
        assert_eq!(row.living_leaf_mol_c, original.rows[0].living_leaf_mol_c);
        assert_eq!(
            report
                .rows
                .iter()
                .filter(|r| r.cell == row.cell
                    && r.established_at == row.established_at
                    && r.taxon.as_ref() == Some(&row.taxon))
                .map(|r| r.stems)
                .sum::<u64>(),
            2
        );
        run.seek(Tick(1719792000))?;
        let closing = run.community_census()?.reference_inventory.unwrap();
        assert_eq!(
            (closing.rows[0].living_stems, closing.unlinked_living_stems),
            (1, 0)
        );
        for invalid in [
            csv.replace("75,75", "125,75"),
            csv.replace("501,100,B,Synthetic broadleaf class", "501,100,B,other"),
            format!("{csv}502,100,C,Synthetic broadleaf class,5,5,,,100\n"),
        ] {
            assert!(
                crate::inventory::derive(&base, invalid.as_bytes(), "survey", "opening").is_err()
            );
        }
        doc["events"][0]["action"]["plant"] = json!(100);
        assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
        Ok(())
    }

    #[test]
    fn native_age_lists_and_csv_initialize_the_same_living_inventory() -> Result<()> {
        let native = b">> example\nLandisData \"Initial Communities\"\r\nMapCode 0\nMapCode 10\n\"Synthetic broadleaf class\" 2\n\"Synthetic palm class\" 1\nMapCode 20 << mixed ages\n\"Synthetic broadleaf class\" 1 3\n";
        let from_native = Run::from_json(&derive(BASE, native, MAP, STOCK)?)?;
        let from_csv = Run::from_json(&derive(BASE, TABLE, MAP, STOCK)?)?;
        assert_eq!(from_native.state().hash()?, from_csv.state().hash()?);
        let census = from_native.community_census()?.reference_inventory.unwrap();
        assert_eq!(census.source.table_sha256, checksum(native));
        Ok(())
    }

    #[test]
    fn native_inventory_rejects_ambiguous_codes_ages_and_biomass_annotations() {
        for rows in [
            "MapCode 1\nMapCode 1",
            "Birch 10",
            "MapCode 1\nBirch",
            "MapCode 1\nBirch 5 5",
            "MapCode 1\nBirch 10 (50)",
        ] {
            let input = format!("LandisData \"Initial Communities\"\n{rows}");
            assert!(read_table(input.as_bytes()).is_err(), "{rows}");
        }
    }

    #[test]
    fn maps_independent_dry_stocks_over_known_area() {
        let map = b"ncols 4 nrows 1 cellsize 10 xllcorner 0 yllcorner 0\n1 1 0 -9999";
        let table = b"MapCode,SpeciesName,CohortAge,CohortBiomass,WoodBiomass,LeafBiomass\n1,A,5,50,40,0\n1,A,10,30,20,\n0,,,,,\n";
        let census = read(table, map).unwrap();
        assert_eq!(census.cohort_occurrences, 4);
        assert_eq!((census.mapped_area_m2, census.nodata_area_m2), (300., 100.));
        let mass = census.mapped_dry_mass.unwrap();
        assert_eq!(
            (mass.aboveground_kg, mass.wood_kg, mass.leaf_kg),
            (Some(16.), Some(12.), None)
        );
        assert_eq!(
            census.communities[1].cohorts[0].stock.leaf_dry_g_m2,
            Some(0.)
        );
        let unknown = read(
            table,
            b"ncols 1 nrows 1 cellsize 10 xllcorner 0 yllcorner 0 -9999",
        )
        .unwrap();
        assert!(unknown.mapped_dry_mass.is_none());
    }

    #[test]
    fn rejects_ambiguous_communities_and_impossible_densities() {
        let map = b"ncols 1 nrows 1 cellsize 10 xllcorner 0 yllcorner 0 1";
        for rows in [
            "1,A,5,1\n1,A,5,2",
            "1,,,\n1,A,5,1",
            "2,A,5,1",
            "1,A,5,-1",
            "1,A,,1",
            "1,A,5,NaN",
        ] {
            let table = format!("MapCode,SpeciesName,CohortAge,CohortBiomass\n{rows}");
            assert!(read(table.as_bytes(), map).is_err(), "{rows}");
        }
    }

    #[test]
    fn retains_opening_evidence_after_removal_without_imputing_biomass() {
        let derived = derive(BASE, TABLE, MAP, STOCK).unwrap();
        let mut site: Value = serde_json::from_slice(&derived).unwrap();
        site["events"] =
            json!([{"at":1719792000,"sequence":1,"action":{"kind":"remove","plant":100}}]);
        let mut run = Run::from_json(&serde_json::to_vec(&site).unwrap()).unwrap();
        let before = run.community_census().unwrap().reference_inventory.unwrap();
        assert_eq!(before.source.table_sha256, checksum(TABLE));
        assert_eq!(
            before.rows.iter().map(|r| r.living_stems).sum::<u32>(),
            1600
        );
        run.seek(Tick(1735689600)).unwrap();
        let after = run.community_census().unwrap().reference_inventory.unwrap();
        let removed = &after.rows[0];
        assert_eq!(after.rows.len(), before.rows.len());
        assert_eq!(after.opening_at, before.opening_at);
        assert_eq!(removed.living_stems, 0);
        assert_eq!(removed.opening_stems, before.rows[0].living_stems);
        assert_eq!(
            removed.reported_stock.age_class_years,
            before.rows[0].reported_stock.age_class_years
        );
        assert!(
            removed
                .reported_dry_mass_kg_at_opening
                .aboveground_kg
                .is_none()
        );
        assert_eq!(after.unlinked_living_stems, 0);
        assert_eq!(
            after.rows.iter().map(|r| r.living_stems).sum::<u32>(),
            1600 - removed.opening_stems
        );
    }

    #[test]
    fn requires_complete_stocking_at_the_original_cell_width() {
        let x: Value = serde_json::from_slice(STOCK).unwrap();
        for change in ["missing", "duplicate", "wrong area", "unmatched"] {
            let mut edited = x.clone();
            match change {
                "missing" => {
                    edited["cohorts"].as_array_mut().unwrap().pop();
                }
                "duplicate" => {
                    let row = edited["cohorts"][0].clone();
                    edited["cohorts"].as_array_mut().unwrap().push(row);
                }
                "wrong area" => edited["cell_width_m"] = json!(50),
                _ => edited["cohorts"][0]["age_class_years"] = json!(99),
            }
            assert!(
                derive(BASE, TABLE, MAP, &serde_json::to_vec(&edited).unwrap()).is_err(),
                "{change}"
            );
        }
    }
}
