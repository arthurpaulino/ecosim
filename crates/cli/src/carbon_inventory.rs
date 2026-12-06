//! Join an external opening carbon ledger to the exact source and tags of a census.
use ecosim::{
    checksum,
    living::{CarbonProvenance, InitialPools, Run},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Write};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HEADER: [&str; 6] = [
    "inventory_source",
    "tag",
    "leaf_mol_c",
    "wood_mol_c",
    "root_mol_c",
    "reserve_mol_c",
];

pub(super) fn derive(input: &[u8], data: &[u8], metadata: &[u8]) -> Result<Vec<u8>> {
    let run = Run::from_json(input)?;
    let provenance: CarbonProvenance = serde_json::from_slice(metadata)?;
    let mut table = csv::Reader::from_reader(data);
    if table.headers()?.iter().ne(HEADER) {
        return Err(format!("carbon CSV requires columns {}", HEADER.join(",")).into());
    }
    let mut entries = BTreeMap::new();
    for row in table.records() {
        let record = row?;
        let pools = InitialPools {
            leaf_mol_c: record[2].parse()?,
            wood_mol_c: record[3].parse()?,
            root_mol_c: record[4].parse()?,
            reserve_mol_c: record[5].parse()?,
        };
        if entries
            .insert((record[0].to_owned(), record[1].to_owned()), pools)
            .is_some()
        {
            return Err(format!(
                "duplicate carbon record for {} in {}",
                &record[1], &record[0]
            )
            .into());
        }
    }
    if entries.is_empty() {
        return Err("carbon CSV has no records".into());
    }
    let digest = checksum(data);
    let mut doc: Value = serde_json::from_slice(input)?;
    let groups = doc["initial_inventories"]
        .as_array_mut()
        .ok_or("carbon input requires a tagged inventory")?;
    for group in groups {
        let source = group["source"]
            .as_str()
            .ok_or("missing inventory source")?
            .to_owned();
        for stem in group["stems"].as_array_mut().ok_or("missing stems")? {
            let tag = stem["tag"].as_str().ok_or("missing inventory tag")?;
            if let Some(pools) = entries.remove(&(source.clone(), tag.to_owned())) {
                if !stem["carbon"].is_null() {
                    return Err(
                        format!("opening carbon already supplied for {tag} in {source}").into(),
                    );
                }
                stem["carbon"] = json!({"pools":pools,"provenance":provenance,
                    "projection_sha256":digest,"base_scenario_sha256":run.input_hash()});
            }
        }
    }
    if let Some(((source, tag), _)) = entries.first_key_value() {
        return Err(format!("unknown initial tag {tag} in {source}").into());
    }
    let derived = serde_json::to_vec_pretty(&doc)?;
    Run::from_json(&derived)?;
    Ok(derived)
}

pub(super) fn import(input: &[u8], data: &[u8], metadata: &[u8]) -> Result<()> {
    std::io::stdout()
        .lock()
        .write_all(&derive(input, data, metadata)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &[u8] = include_bytes!("../../../data/seasonal.json");
    const META: &[u8] = include_bytes!("../../../data/sites/curvelo/provenance.json");

    fn tagged(input: &[u8], source: &str, id: u32) -> Vec<u8> {
        let csv = format!(
            "plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm\n{id},{id},01,tree,,,5,"
        );
        crate::inventory::derive(input, csv.as_bytes(), source, "opening census").unwrap()
    }

    fn table(rows: &str) -> Vec<u8> {
        format!("{}\n{rows}\n", HEADER.join(",")).into_bytes()
    }

    #[test]
    fn opening_carbon_joins_exact_source_and_tag_preserving_planting_templates() {
        let first = tagged(BASE, "east", 1);
        let base = tagged(&first, "west", 2);
        let csv = table("west,01,3,7,11,13\neast,01,0,4,0,2");
        let result = derive(&base, &csv, META).unwrap();
        let run = Run::from_json(&result).unwrap();
        let original = Run::from_json(&base).unwrap();
        assert_eq!(
            serde_json::to_value(run.planting_templates()).unwrap(),
            serde_json::to_value(original.planting_templates()).unwrap()
        );
        for (plant, (leaf, wood, root, reserve)) in run
            .state()
            .plants
            .iter()
            .zip([(0., 4., 0., 2.), (3., 7., 11., 13.)])
        {
            let organs = plant.organs.as_ref().unwrap();
            assert_eq!(
                (
                    organs.leaf_mol_c,
                    organs.wood_mol_c,
                    organs.root_mol_c,
                    plant.reserve_mol_c
                ),
                (leaf, wood, root, reserve)
            );
            assert_eq!(plant.height_m, 5.);
            assert_eq!(plant.structural_mol_c, leaf + wood + root);
        }
        assert_eq!(run.state().plants[0].leaf_area_m2, 0.);
        let record = run.initial_inventories()[0].stems[0]
            .carbon
            .as_ref()
            .unwrap();
        assert_eq!(record.base_scenario_sha256, checksum(&base));
        assert_eq!(record.projection_sha256, checksum(&csv));
        assert!(derive(&result, &csv, META).is_err());
    }

    #[test]
    fn dormant_census_stem_can_flush_and_transplants_use_their_own_carbon() -> Result<()> {
        use ecosim::{
            Tick,
            living::{Action, Event},
        };
        let base = tagged(BASE, "east", 1);
        let mut run = Run::from_json(&derive(&base, &table("east,01,0,4,0,2"), META)?)?;
        let origin = run.garden().start();
        let at = Tick(origin.0 + run.step_seconds());
        let mut stock = run.planting_templates()[0].clone();
        let parent = stock.id;
        stock.id = run.next_plant_id()?;
        run.schedule(Event {
            at,
            sequence: 1,
            action: Action::FlushLeaves {
                plant: parent,
                max_reserve_mol_c: 0.5,
            },
        })?;
        run.schedule(Event {
            at,
            sequence: 2,
            action: Action::Transplant {
                record: None,
                specimen: Box::new(stock.clone()),
            },
        })?;
        let state = run.seek(at)?;
        let parent_organs = state.plants[0].organs.as_ref().unwrap();
        assert_eq!(parent_organs.leaf_mol_c, 0.375);
        assert_eq!(parent_organs.reserve_spent_on_flush_mol_c, 0.5);
        let new = state.plants.last().unwrap();
        assert_eq!(new.id, stock.id);
        assert_eq!(new.structural_mol_c, stock.structural_mol_c);
        assert_eq!(new.reserve_mol_c, stock.reserve_mol_c);
        assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
        assert_eq!(run.seek(origin)?.plants[0].leaf_area_m2, 0.);
        Ok(())
    }

    #[test]
    fn incomplete_ambiguous_or_impossible_stock_is_rejected() {
        let base = tagged(BASE, "east", 1);
        for rows in [
            "east,1,1,1,1,0",
            "west,01,1,1,1,0",
            "east,01,1,1,1,0\neast,01,1,1,1,0",
            "east,01,-1,1,1,1",
            "east,01,1,0,1,1",
            "east,01,1,1,-1,0",
            "east,01,1,1,1,-1",
            "east,01,1,1,1,",
            "east,01,NaN,1,1,0",
            "east,01,1e308,1e308,1e308,0",
        ] {
            assert!(derive(&base, &table(rows), META).is_err(), "{rows}");
        }
        let csv = table("east,01,1,1,1,0");
        let older = tagged(include_bytes!("../../../data/layered.json"), "east", 1);
        assert!(derive(&older, &csv, META).is_err());
        let mut meta: Value = serde_json::from_slice(META).unwrap();
        meta["reserve_basis"] = json!("unknown");
        assert!(derive(&base, &csv, &serde_json::to_vec(&meta).unwrap()).is_err());
    }
}
