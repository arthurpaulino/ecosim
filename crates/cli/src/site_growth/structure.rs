//! Retrospective multiple-outcome comparison on already examined pooled censuses.
use super::*;
use crate::leaf_evaluation::Errors;
use ecosim::living::{MODEL, Plant, Run};
use serde::Deserialize;
use std::io::Write;

const STRUCTURE: &[u8] = include_bytes!("../../../../data/sites/dois-vizinhos/structure.csv");
const TRAITS: &[&str; 3] = &["height_m", "collar_cm", "crown_m2"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    age_months: u32,
    n: u32,
    collar_cm: f64,
    crown_m2: f64,
}

fn read_structure(bytes: &[u8]) -> Result<BTreeMap<u32, Row>> {
    let mut records = BTreeMap::new();
    for row in csv::Reader::from_reader(bytes).deserialize::<Row>() {
        let row = row?;
        if row.n == 0
            || ![row.collar_cm, row.crown_m2]
                .iter()
                .all(|x| x.is_finite() && *x > 0.)
        {
            return Err("invalid stand census".into());
        }
        if records.insert(row.age_months, row).is_some() {
            return Err("duplicate stand census".into());
        }
    }
    if records.keys().copied().ne([24, 30, 36, 42]) {
        return Err("expected four six-monthly stand censuses".into());
    }
    Ok(records)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arm {
    Frozen,
    Organs,
    Seasonal,
    OrgansTrema,
    SeasonalTrema,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Frozen => "size_and_canopy",
            Self::Organs => "organs",
            Self::Seasonal => "organs_and_day_length",
            Self::OrgansTrema => "organs_and_trema_leaf",
            Self::SeasonalTrema => "organs_day_length_and_trema_leaf",
        }
    }
}

fn input(initial_height: f64, arm: Arm) -> Result<Vec<u8>> {
    let frozen = scenario(initial_height, RAIN)?;
    if arm == Arm::Frozen {
        return Ok(frozen);
    }
    let mut doc: Value = serde_json::from_slice(&frozen)?;
    let assumptions: Value = serde_json::from_slice(crate::seasonal::DEMO)?;
    let mut allocation = assumptions["organ_allocation"].clone();
    let number = |v: &Value| {
        v.as_f64()
            .ok_or("expected numeric initialization parameter")
    };
    let leaf = number(&allocation["initial"]["leaf_fraction"])?;
    let root = number(&allocation["initial"]["root_fraction"])?;
    // In the frozen structural baseline the bounding cone supplied a proxy for all structural C.
    // Here it supplies wood only. Preserve initial height, leaf area and crown footprint.
    let wood = number(&doc["plants"][0]["structural_mol_c"])?;
    let leaf_area = wood * number(&doc["leaf_m2_per_mol_structural_c"])?;
    let structural = wood / (1. - leaf - root);
    doc["plants"][0]["structural_mol_c"] = json!(structural);
    allocation["leaf_m2_per_mol_leaf_c"] = json!(leaf_area / (leaf * structural));
    allocation["one_sided_leaf_m2_per_crown_m2"] = json!(1.);
    doc.as_object_mut()
        .unwrap()
        .remove("leaf_m2_per_mol_structural_c");
    doc["organ_allocation"] = allocation;
    doc["model"] = json!(MODEL);
    if matches!(arm, Arm::Seasonal | Arm::SeasonalTrema) {
        doc["photoperiod"] = assumptions["photoperiod"].clone();
    }
    if matches!(arm, Arm::OrgansTrema | Arm::SeasonalTrema) {
        let catalog = Run::from_json(crate::species::NATIVE)?;
        let profile = crate::species::trema(&catalog)?;
        doc["leaf_profiles"] = json!([profile]);
        doc["plants"][0]["leaf_profile"] = json!(profile.id);
    }
    let mut bytes = serde_json::to_vec_pretty(&doc)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn trema_from_height(height_m: f64) -> Result<Run> {
    Ok(Run::from_json(&input(height_m, Arm::OrgansTrema)?)?)
}

fn wood(p: &Plant) -> f64 {
    p.organs
        .as_ref()
        .map_or(p.structural_mol_c, |o| o.wood_mol_c)
}

fn dimensions(p: &Plant, origin: &Plant, initial_collar_cm: f64) -> [f64; 3] {
    // Invert the same constant-density cone used at initialization: V ∝ D² H.
    let diameter =
        initial_collar_cm * (wood(p) / wood(origin) * origin.height_m / p.height_m).sqrt();
    let crown = p
        .organs
        .as_ref()
        .map_or(p.leaf_area_m2, |o| o.foliated_crown_projection_m2);
    [p.height_m, diameter, crown]
}

fn evaluate_arm(
    arm: Arm,
    observations: &BTreeMap<u32, Row>,
    h: &BTreeMap<u32, f64>,
) -> Result<Value> {
    let initial = &observations[&30];
    let mut run = Run::from_json(&input(h[&30], arm)?)?;
    let origin = run.state().plants[0].clone();
    let start = dimensions(&origin, &origin, initial.collar_cm);
    if (start[2] - initial.crown_m2).abs() > 1e-10 {
        return Err("initial site files disagree on crown projection".into());
    }
    let mut metrics: [[Errors; 3]; 3] = Default::default();
    let mut censuses = vec![];
    let mut cues = vec![];
    let mut max_carbon_residual = 0_f64;
    let mut max_water_residual = 0_f64;
    let mut empty_reserve_seconds = 0;
    let dt = run.step_seconds();
    let prior = &observations[&24];
    let trend_origin = [h[&24], prior.collar_cm, prior.crown_m2];
    for age in [36, 42] {
        let end = midnight(census(age));
        for at in (run.state().at.0 + dt..=end.0).step_by(dt as usize) {
            let s = run.seek(Tick(at))?;
            if s.plants[0].reserve_mol_c == 0. {
                empty_reserve_seconds += dt;
            }
            max_carbon_residual = max_carbon_residual.max(s.budget.carbon_residual_mol_c.abs());
            max_water_residual = max_water_residual.max(s.budget.water_residual_m3.abs());
            if !s.seasonal_transfers.is_empty() {
                cues.push(json!({"boundary_utc_s":at,"transfers":s.seasonal_transfers}));
            }
        }
        let s = run.state();
        let p = &s.plants[0];
        let pred = dimensions(p, &origin, initial.collar_cm);
        let row = &observations[&age];
        let obs = [h[&age], row.collar_cm, row.crown_m2];
        let mut comparison = json!({});
        for (i, trait_name) in TRAITS.iter().enumerate() {
            let trend = start[i] + f64::from(age - 30) / 6. * (start[i] - trend_origin[i]);
            let values = [pred[i], start[i], trend];
            for (score, value) in metrics[i].iter_mut().zip(values) {
                score.add(value, obs[i]);
            }
            comparison[*trait_name] = json!({
                "observed": obs[i], "predicted": pred[i], "error": pred[i]-obs[i],
                "persistence": start[i], "prior_trend": trend
            });
        }
        censuses.push(json!({
            "age_months":age, "nominal_date":census(age).to_string(), "field_n":row.n,
            "traits":comparison, "organs":p.organs, "reserve_mol_c":p.reserve_mol_c,
            "fraction_of_steps_ending_with_empty_reserve":empty_reserve_seconds as f64 / (end.0-run.garden().start().0) as f64,
            "unmet_respiration_mol_c":p.unmet_respiration_mol_c, "budget":s.budget, "state_sha256":s.hash()?
        }));
    }
    let mut scores = json!({});
    for (name, [model, persistence, trend]) in TRAITS.iter().zip(metrics) {
        scores[*name] = json!({"model":model.metrics()?, "persistence":persistence.metrics()?, "prior_trend":trend.metrics()?});
    }
    Ok(json!({
        "arm":arm.name(), "manifest_sha256":run.manifest_hash()?, "scenario_sha256":run.input_hash(),
        "initial_plant":origin, "censuses":censuses, "scores":scores, "seasonal_cues":cues,
        "max_abs_carbon_residual_mol_c":max_carbon_residual, "max_abs_water_residual_m3":max_water_residual
    }))
}

pub(crate) fn report() -> Result<Value> {
    let h = heights(HEIGHT)?;
    let measurements = read_structure(STRUCTURE)?;
    let size: Value = serde_json::from_slice(SIZE)?;
    if size["mean_root_collar_diameter_cm"] != measurements[&30].collar_cm
        || size["mean_crown_projection_m2"] != measurements[&30].crown_m2
    {
        return Err("month-30 size records disagree".into());
    }
    let mut arms = vec![];
    for arm in [
        Arm::Frozen,
        Arm::Organs,
        Arm::Seasonal,
        Arm::OrgansTrema,
        Arm::SeasonalTrema,
    ] {
        arms.push(evaluate_arm(arm, &measurements, &h)?);
    }
    let garden = Run::from_json(crate::species::NATIVE)?;
    let study = json!({
        "protocol":"dois-vizinhos-trema-structure",
        "status":"experimental retrospective development comparison",
        "scientific_support":"Pooled means of trees across four plots. The model represents one tree. Both later censuses were previously examined. Individual trajectories, reserve measurements and plot-level uncertainty are unavailable.",
        "measurement_methods":{"height_m":"total height","collar_cm":"root-collar diameter, modeled by inversion of a constant-density cone","crown_m2":"ellipse from two cross-cutting field diameters, modeled with a foliated-footprint proxy and synthetic leaf packing"},
        "design":"Initialize from month 30 and run continuously to month 42. Prior trend uses months 24 and 30. Give each of the two subsequent means equal weight within each trait.",
        "assumptions":"Site forcing and cone material conversions. Organ arms assign the initial stem proxy to wood, add synthetic leaf and root stocks and preserve starting leaf area and footprint. Reserve, maintenance, allocation and day-length response are experimental.",
        "sources":{"field":HEIGHT_SOURCE,"locator":"Data collection and Table 2, rows ht, dc, sc and N","rain":RAIN_SOURCE,"stem_material":CARBON_SOURCE},
        "sha256":{"height":checksum(HEIGHT),"rain":checksum(RAIN),"initial_size":checksum(SIZE),"structure":checksum(STRUCTURE),
            "seasonal_template":checksum(crate::seasonal::DEMO),"site_template":checksum(TEMPLATE),
            "comparison_code":checksum(include_bytes!("structure.rs")),"site_builder":checksum(include_bytes!("../site_growth.rs")),
            "scoring":checksum(include_bytes!("../leaf_evaluation.rs")),
            "leaf_library":checksum(crate::species::NATIVE)},
        "results_sha256":checksum(&serde_json::to_vec(&arms)?),
        "arms":arms,
        "transferred_seedling_profile":crate::species::trema(&garden)?,
        "leaf_transfer_limits":"Experimental nursery seedling to field tree transfer. No acclimation to canopy position, weather or tree age. Censuses used previously for development."
    });
    Ok(study)
}

pub(crate) fn print(export: bool) -> Result<()> {
    if export {
        let bytes = input(heights(HEIGHT)?[&30], Arm::SeasonalTrema)?;
        Run::from_json(&bytes)?;
        std::io::stdout().lock().write_all(&bytes)?;
    } else {
        println!("{}", crate::report_json(&report()?)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_field_values_change_only_scores_and_observations() -> Result<()> {
        let h = heights(HEIGHT)?;
        let mut records = read_structure(STRUCTURE)?;
        let baseline = evaluate_arm(Arm::Seasonal, &records, &h)?;
        records.get_mut(&36).unwrap().crown_m2 += 10.;
        records.get_mut(&42).unwrap().collar_cm *= 2.;
        let altered = evaluate_arm(Arm::Seasonal, &records, &h)?;
        assert_eq!(baseline["manifest_sha256"], altered["manifest_sha256"]);
        assert_eq!(baseline["seasonal_cues"], altered["seasonal_cues"]);
        for i in 0..2 {
            let a = &baseline["censuses"][i];
            let b = &altered["censuses"][i];
            assert_eq!(a["state_sha256"], b["state_sha256"]);
            for t in TRAITS {
                for k in ["predicted", "prior_trend", "persistence"] {
                    assert_eq!(a["traits"][t][k], b["traits"][t][k]);
                }
            }
        }
        assert_ne!(
            baseline["scores"]["crown_m2"],
            altered["scores"]["crown_m2"]
        );
        assert_ne!(
            baseline["scores"]["collar_cm"],
            altered["scores"]["collar_cm"]
        );
        Ok(())
    }

    #[test]
    fn matched_controls_anchor_the_same_field_dimensions() -> Result<()> {
        for (measured, control) in [
            (Arm::OrgansTrema, Arm::Organs),
            (Arm::SeasonalTrema, Arm::Seasonal),
        ] {
            let mut doc: Value = serde_json::from_slice(&input(4.65, measured)?)?;
            let profile = doc
                .as_object_mut()
                .unwrap()
                .remove("leaf_profiles")
                .unwrap();
            assert_eq!(
                doc["plants"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("leaf_profile"),
                Some(profile[0]["id"].clone())
            );
            assert_eq!(
                doc,
                serde_json::from_slice::<Value>(&input(4.65, control)?)?
            );
        }
        let baseline = Run::from_json(&input(4.65, Arm::Frozen)?)?;
        let tree = &baseline.state().plants[0];
        let mut with: Value = serde_json::from_slice(&input(4.65, Arm::Seasonal)?)?;
        with.as_object_mut().unwrap().remove("photoperiod").unwrap();
        assert_eq!(
            with,
            serde_json::from_slice::<Value>(&input(4.65, Arm::Organs)?)?
        );
        let with = Run::from_json(&serde_json::to_vec(&with)?)?;
        let p = &with.state().plants[0];
        assert!((wood(p) - tree.structural_mol_c).abs() < 1e-12);
        for (x, y) in dimensions(p, p, 9.12).into_iter().zip([4.65, 9.12, 17.61]) {
            assert!((x - y).abs() < 1e-12);
        }
        assert_eq!(p.reserve_mol_c, tree.reserve_mol_c);
        Ok(())
    }

    #[test]
    fn projected_records_and_comparison_budgets() -> Result<()> {
        let data = std::str::from_utf8(STRUCTURE)?;
        for replacement in ["24,0,7.91,12.08", "24,66,NaN,12.08", "30,66,7.91,12.08"] {
            assert!(
                read_structure(data.replace("24,66,7.91,12.08", replacement).as_bytes()).is_err()
            );
        }
        let report = report()?;
        for arm in report["arms"].as_array().unwrap() {
            assert!(arm["max_abs_water_residual_m3"].as_f64().unwrap() < 1e-10);
            assert!(arm["max_abs_carbon_residual_mol_c"].as_f64().unwrap() < 1e-8);
            for trait_name in TRAITS {
                assert_eq!(arm["scores"][trait_name]["model"]["n"], 2);
            }
        }
        let mut baseline_run = Run::from_json(&scenario(heights(HEIGHT)?[&30], RAIN)?)?;
        let final_state = baseline_run.seek(midnight(census(42)))?;
        let frozen = &report["arms"][0];
        assert_eq!(frozen["arm"], "size_and_canopy");
        assert_eq!(frozen["censuses"][1]["state_sha256"], final_state.hash()?);
        assert_eq!(
            report["arms"][2]["seasonal_cues"].as_array().unwrap().len(),
            2
        );
        Ok(())
    }
}
