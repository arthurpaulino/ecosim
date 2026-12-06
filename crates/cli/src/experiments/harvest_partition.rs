//! Estimate one operational wood share at Curvelo. Keep tree and stand observations on their native supports.
use super::*;
use ecosim::living::RecoveryShares;
use serde::Deserialize;
use std::collections::BTreeSet;

const TRAIN: &[u8] = include_bytes!("../../../../data/sites/curvelo/stem-training.csv");
const HELD: &[u8] = include_bytes!("../../../../data/sites/curvelo/harvest.csv");
const STANDS: &[u8] = include_bytes!("../../../../data/sites/federal-district/woody-carbon.csv");
const KG_C_PER_MOL: f64 = 12.011 / 1000.;

#[derive(Deserialize)]
struct Tree {
    tree_id: u32,
    stem_kg: f64,
    bark_kg: f64,
    branch_kg: f64,
    stem_c_pct: f64,
    leaf_c_pct: f64,
    branch_c_pct: f64,
}
impl Tree {
    fn carbon(&self) -> (f64, f64) {
        let stem = self.stem_kg * self.stem_c_pct / 100.;
        let bark_pct = (self.stem_c_pct + self.branch_c_pct + self.leaf_c_pct) / 3.;
        (
            stem,
            stem + (self.bark_kg * bark_pct + self.branch_kg * self.branch_c_pct) / 100.,
        )
    }
}

#[derive(Deserialize)]
struct Stand {
    stand: String,
    age_years: u32,
    stem_megagrams_c_ha: f64,
    bark_megagrams_c_ha: f64,
    branch_megagrams_c_ha: f64,
}

fn panel(
    shares: RecoveryShares,
    observations: Vec<(String, f64, f64)>,
    kg_per_unit: f64,
    units: &str,
    support: &str,
) -> Result<Value> {
    let mut model = Errors::default();
    let mut whole = Errors::default();
    let mut rows = Vec::new();
    for (id, stem, wood) in observations {
        let recovered = shares.exported(wood * kg_per_unit / KG_C_PER_MOL, 0., 0)?;
        let estimate = recovered.wood_mol_c * KG_C_PER_MOL / kg_per_unit;
        model.add(estimate, stem);
        whole.add(wood, stem);
        rows.push(json!({"id":id,"stem_c":stem,"combined_woody_c":wood,"exported_c":estimate}));
    }
    Ok(
        json!({"rows":rows,"comparison":{"target":"debarked stem carbon conditional on combined woody carbon",
        "units":units,"support":support,"model":model.metrics()?,"baselines":{"all_woody_carbon":whole.metrics()?}}}),
    )
}

pub(crate) fn report() -> Result<Value> {
    let mut ids = BTreeSet::new();
    let (mut pooled_stem, mut pooled_wood) = (0., 0.);
    for row in csv::Reader::from_reader(TRAIN).deserialize::<Tree>() {
        let t = row?;
        if !ids.insert(t.tree_id) {
            return Err("duplicate calibration tree".into());
        }
        let (stem, wood) = t.carbon();
        pooled_stem += stem;
        pooled_wood += wood;
    }
    let calibration_ids = ids.clone();
    let grams = |kg: f64| -> Result<u32> {
        let g = (kg * 1000.).round();
        if !(1. ..=f64::from(u32::MAX)).contains(&g) {
            return Err("invalid calibration mass".into());
        }
        Ok(g as u32)
    };
    let shares = RecoveryShares {
        parts: grams(pooled_wood)?,
        wood: grams(pooled_stem)?,
        leaf: 0,
        tracked_n: 0,
    };
    let mut trees = Vec::new();
    for row in csv::Reader::from_reader(HELD).deserialize::<Tree>() {
        let t = row?;
        if !ids.insert(t.tree_id) {
            return Err("overlapping or duplicate Curvelo holdout".into());
        }
        let (stem, wood) = t.carbon();
        trees.push((t.tree_id.to_string(), stem, wood));
    }
    let mut stands = Vec::new();
    for row in csv::Reader::from_reader(STANDS).deserialize::<Stand>() {
        let t = row?;
        let total = t.stem_megagrams_c_ha + t.bark_megagrams_c_ha + t.branch_megagrams_c_ha;
        stands.push((
            format!("{} ({} years)", t.stand, t.age_years),
            t.stem_megagrams_c_ha,
            total,
        ));
    }
    let held = panel(
        shares,
        trees,
        1.,
        "kg C per tree",
        "nine distinct trees in the calibration plantation",
    )?;
    let transfer = panel(
        shares,
        stands,
        1000.,
        "Mg C/ha",
        "two stand estimates in one independent Federal District study",
    )?;
    let m = &held["comparison"]["model"];
    let pass = m["mae"]
        .as_f64()
        .ok_or("missing holdout mean absolute error")?
        < held["comparison"]["baselines"]["all_woody_carbon"]["mae"]
            .as_f64()
            .ok_or("missing control mean absolute error")?
        && m["over"].as_u64().unwrap_or(0) > 0
        && m["under"].as_u64().unwrap_or(0) > 0;
    Ok(
        json!({"protocol":"stem-carbon-partition","status":"experimental conditional partition",
        "shares":shares,"calibration_tree_ids":calibration_ids,"curvelo":held,"federal_district":transfer,"within_site_criterion_met":pass,
        "training_sha256":ecosim::checksum(TRAIN),"curvelo_holdout_sha256":ecosim::checksum(HELD),"transfer_sha256":ecosim::checksum(STANDS),
        "engine_code_sha256":ecosim::checksum(include_bytes!("../../../engine/src/community/stand.rs")),"evaluation_code_sha256":ecosim::checksum(include_bytes!("harvest_partition.rs"))}),
    )
}
