//! Transfer the existing carbon-to-water rule to a separately logged low-light acquisition.
use super::{Errors, Result, Value, json, light};
use ecosim::{checksum, living::Run};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::Write};

const DATA: &[u8] = include_bytes!("../../../../data/observations/chamber-transpiration.csv");
const TRAIN_SOURCE: &str =
    "https://raw.githubusercontent.com/cdmuir/photosynthesis/master/inst/extdata/A_Ci_Q_data_1.csv";
const HOLDOUT_SOURCE: &str =
    "https://raw.githubusercontent.com/cdmuir/photosynthesis/master/inst/extdata/AQcurve.csv";
const WATER_KG_PER_MOL: f64 = 0.0180153;
const WATER_KG_PER_M3: f64 = 1000.0;

#[derive(Deserialize, Serialize)]
struct Reading {
    acquisition: String,
    obs: usize,
    ppfd: f64,
    co2_s: f64,
    leaf_vpd_kpa: f64,
    e_mol_m2_s: f64,
    stable_items: Option<u32>,
    tracked_items: Option<u32>,
    area_cm2: Option<f64>,
}

fn readings() -> Result<Vec<Reading>> {
    Ok(csv::Reader::from_reader(DATA)
        .deserialize()
        .collect::<std::result::Result<_, _>>()?)
}

fn scenario(row: &Reading, fit: &Value) -> Result<Vec<u8>> {
    let mut site: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    let seconds = site["step_seconds"]
        .as_i64()
        .ok_or("missing integration step")?;
    let env = &mut site["environment"];
    let start = env["forcing"][0]["start"]
        .as_i64()
        .ok_or("missing opening clock")?;
    env["grid"] = json!({"columns":1,"rows":1,"width_m":1.0});
    env["wall"] = Value::Null;
    env["initial_water_m"] = json!([0.1]);
    env["capacity_m"] = env["initial_water_m"].clone();
    env["forcing"] = json!([{"start":start,"end":start+seconds,"total_horizontal_ppfd":row.ppfd,
        "ppfd_timing":"held_horizontal","rain_m":0.,"wind_east_m_s":0.,"wind_north_m_s":0.}]);
    let area = row.area_cm2.ok_or("missing instrument leaf area")? * 1e-4;
    // One illustrative mol of structural C supplies exactly the chamber leaf area.
    // Only its opening area enters the flux from this single numerical step.
    site["leaf_m2_per_mol_structural_c"] = json!(area);
    site["plants"] = json!([{"id":1,"form":"sunflower","height_m":1.,"east_m":0.5,"north_m":0.5,
        "structural_mol_c":1.,"reserve_mol_c":0.,"leaf_profile":1}]);
    site["direct_leaf_profiles"] = json!([{"id":1,"taxon":"Sunflower training specimen","form":"sunflower","basis":"fitted",
        "response":fit["acquisition_holdout"]["parameters"], "source_data_sha256":fit["training_projection_sha256"],
        "source":TRAIN_SOURCE,"study_support":"Carbon response fitted to the training sunflower acquisition. Identity of the reserved chamber specimen is unverified. Light held at the measured leaf-plane PPFD, ample synthetic soil water, synthetic clock and stocks."}]);
    site["events"] = json!([]);
    let mut bytes = serde_json::to_vec_pretty(&site)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn export(obs: usize) -> Result<()> {
    let row = readings()?
        .into_iter()
        .find(|r| r.acquisition == "aq20191110" && r.obs == obs)
        .ok_or("no such observation in the reserved acquisition")?;
    Ok(std::io::stdout()
        .lock()
        .write_all(&scenario(&row, &light::chamber_transfer()?)?)?)
}

pub(crate) fn report(fit: &Value) -> Result<Value> {
    let readings = readings()?;
    let mut levels = BTreeMap::<i32, (usize, f64)>::new();
    for r in readings.iter().filter(|r| r.acquisition == "sunflower") {
        let entry = levels.entry(r.ppfd.round() as i32).or_default();
        entry.0 += 1;
        entry.1 += r.e_mol_m2_s * 1000.;
    }
    let (mut model, mut control) = (Errors::default(), Errors::default());
    let (mut stable_model, mut stable_control) = (Errors::default(), Errors::default());
    let mut pairs = vec![];
    for r in readings.iter().filter(|r| r.acquisition == "aq20191110") {
        let mut run = Run::from_json(&scenario(r, fit)?)?;
        let end = run.garden().end_exclusive();
        let opening_area = run.state().plants[0].leaf_area_m2;
        let seconds = run.step_seconds() as f64;
        let manifest = run.manifest_hash()?;
        let state = run.seek(end)?;
        let water = state.budget.transpiration_m3;
        if state.plants[0].unmet_m3 != 0. || state.plants[0].sampled_ppfd != Some(r.ppfd) {
            return Err("chamber replay lost its prescribed light or water supply".into());
        }
        let closing_state = state.hash()?;
        let estimated =
            water * WATER_KG_PER_M3 / WATER_KG_PER_MOL * 1000. / (opening_area * seconds);
        let (&level, &(n, sum)) = levels
            .iter()
            .min_by(|(a, _), (b, _)| {
                (f64::from(**a) - r.ppfd)
                    .abs()
                    .total_cmp(&(f64::from(**b) - r.ppfd).abs())
            })
            .ok_or("missing training light levels")?;
        let reference = sum / n as f64;
        let measured = r.e_mol_m2_s * 1000.;
        model.add(estimated, measured);
        control.add(reference, measured);
        if r.tracked_items
            .is_some_and(|n| n > 0 && r.stable_items == Some(n))
        {
            stable_model.add(estimated, measured);
            stable_control.add(reference, measured);
        }
        pairs.push(json!({"source":r,"observed_mmol_m2_s":measured,"predicted_mmol_m2_s":estimated,
            "baseline_mmol_m2_s":reference,"baseline_training_ppfd_level":level,"baseline_training_rows":n,
            "signed_error_mmol_m2_s":estimated-measured,"water_m3":water,"leaf_area_m2":opening_area,
            "step_seconds":run.step_seconds(),"manifest_sha256":manifest,"scenario_sha256":run.input_hash(),"closing_state_sha256":closing_state}));
    }
    let comparison = json!({"target":"Low-light leaf transpiration","units":"mmol H₂O m⁻² leaf s⁻¹",
        "support":"ten readings in one separate chamber acquisition at sample CO₂ 395–425 µmol/mol; plant identity unverified",
        "model":model.metrics()?,"baselines":{"training_mean_at_nearest_light_level":control.metrics()?}});
    Ok(
        json!({"protocol":"chamber-water-transfer","training_source":TRAIN_SOURCE,"evaluation_source":HOLDOUT_SOURCE,
        "data_sha256":checksum(DATA),"scorer_sha256":checksum(include_bytes!("chamber_water.rs")),
        "training_carbon_data_sha256":fit["training_projection_sha256"],"fitted_leaf_response":fit["acquisition_holdout"]["parameters"],
        "water_m3_per_mol_gross_c":serde_json::from_slice::<Value>(ecosim::living::DEMO)?["water_m3_per_mol_gross_c"],
        "water_kg_per_mol":WATER_KG_PER_MOL,"assumed_liquid_water_kg_m3":WATER_KG_PER_M3,
        "garden_template_sha256":checksum(ecosim::living::DEMO),
        "instrument_definitions":"https://www.licor.com/support/LI-6800/topics/symbols.html",
        "molar_mass_source":"https://webbook.nist.gov/cgi/cbook.cgi?ID=C7732185",
        "density_convention":"https://www.usgs.gov/water-science-school/science/water-density",
        "comparison":comparison,"all_logged_stability_criteria_met":{"model":stable_model.metrics()?,"baseline":stable_control.metrics()?},
        "pairs":pairs,"scope":"Experimental leaf-scale transfer with ample soil water. A one-step volume is normalized to an instantaneous rate. Logged readings share an acquisition. Soil limitation and district irrigation demand remain untested."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_measurement_inputs_enter_the_frozen_scenario() -> Result<()> {
        let fit = light::chamber_transfer()?;
        let mut row = readings()?
            .into_iter()
            .find(|r| r.acquisition == "aq20191110")
            .unwrap();
        let original = scenario(&row, &fit)?;
        row.e_mol_m2_s *= 2.;
        row.stable_items = None;
        assert_eq!(original, scenario(&row, &fit)?);
        row.ppfd /= 2.;
        assert_ne!(original, scenario(&row, &fit)?);
        Ok(())
    }
}
