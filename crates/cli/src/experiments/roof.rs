//! Compare one published paired-period depth with discharge from an ideal roof.
//! Observed runoff enters only the score. The forcing uses the paired precipitation total.
use super::*;
use ecosim::living::Run;
use serde::Deserialize;
const OBSERVATION: &[u8] =
    include_bytes!("../../../../data/observations/penn-state-asphalt-roofs.json");

#[derive(Deserialize)]
struct Depths {
    matched_precipitation_mm: f64,
    mean_asphalt_runoff_mm: f64,
}

pub(crate) fn report() -> Result<Value> {
    let depths: Depths = serde_json::from_slice(OBSERVATION)?;
    let observation: Value = serde_json::from_slice(OBSERVATION)?;
    // Evaluate depths on one square metre. The time coordinate belongs to this
    // accounting interval and has no interpretation as a monitored storm date.
    let mut scenario: Value =
        serde_json::from_slice(include_bytes!("../../../../data/roof-rain.json"))?;
    scenario["model"] = json!("living-garden");
    scenario
        .as_object_mut()
        .ok_or("expected roof fixture")?
        .remove("soil_profile");
    let env = &mut scenario["environment"];
    env["grid"] = json!({"columns":1,"rows":1,"width_m":1});
    env["initial_water_m"] = json!([0]);
    env["capacity_m"] = json!([1]);
    env["geometry"]["buildings"] = json!([{"min_enu_m":[0,0,0],"max_enu_m":[1,1,1]}]);
    env["geometry"]["provenance"] =
        json!("One square metre of projected roof used for the aggregate depth comparison.");
    env["forcing"][0]["rain_m"] = json!(depths.matched_precipitation_mm / 1000.);
    scenario["step_seconds"] = json!(3600);
    scenario["roof_routing"]["roofs"] = json!([{"building_index":0,"outlet":{"kind":"outside"}}]);
    scenario["roof_routing"]["provenance"] =
        json!("Full collection at an external outlet on the normalized roof.");
    let mut run = Run::from_json(&serde_json::to_vec(&scenario)?)?;
    let manifest = run.manifest_hash()?;
    let state = run.seek(run.garden().end_exclusive())?;
    let predicted = 1000.
        * state
            .budget
            .roof_water
            .as_ref()
            .ok_or("missing roof ledger")?
            .exported_m3;
    let mut error = Errors::default();
    error.add(predicted, depths.mean_asphalt_runoff_mm);
    Ok(json!({
        "protocol":"conventional-roof-discharge","observation":observation,
        "observation_sha256":ecosim::checksum(OBSERVATION),"implementation_sha256":ecosim::checksum(include_bytes!("roof.rs")),
        "manifest_sha256":manifest,"state_sha256":state.hash()?,"predicted_runoff_mm":predicted,
        "observed_collection_fraction":depths.mean_asphalt_runoff_mm/depths.matched_precipitation_mm,
        "scenario":scenario,"water_residual_m3":state.budget.water_residual_m3,
        "comparison":{"target":"Conventional roof outlet discharge","support":"One matched cumulative depth, mean of two asphalt controls at one site; 72 monitored events including winter precipitation.",
            "units":"mm","model":error.metrics()?,"baselines":{},"status":"Experimental full-delivery limit. No separate predictive baseline or fitted losses."},
        "limitations":"Published aggregate water equivalents include frozen precipitation. One nominal integration interval represents the aggregate. Storm timing, individual roof depths, snowmelt and roof losses are unresolved."
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_matched_period_and_scores_one_control_mean() -> Result<()> {
        let r = report()?;
        assert_eq!(r["observation"]["events_with_runoff"], 72);
        assert_eq!(r["comparison"]["model"]["n"], 1);
        let rain = r["observation"]["matched_precipitation_mm"]
            .as_f64()
            .unwrap();
        assert!((r["predicted_runoff_mm"].as_f64().unwrap() - rain).abs() < 1e-10);
        assert_eq!(r["water_residual_m3"], 0.);
        Ok(())
    }
}
