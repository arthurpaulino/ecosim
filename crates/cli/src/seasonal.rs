//! Compare a scenario's prescribed pulse response against two matched controls.
use ecosim::{
    Tick, checksum,
    living::{PHOTOPERIOD_MODEL, Run},
    solar::DaylightConvention,
};
use serde_json::{Value, json};
use std::time::Instant;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) const DEMO: &[u8] = include_bytes!("../../../data/seasonal.json");

fn treatment(bytes: &[u8], name: &str) -> Result<(Value, f64)> {
    let mut run = Run::from_json(bytes)?;
    let mut transfers = vec![];
    let mut max_water_residual = 0_f64;
    let mut max_carbon_residual = 0_f64;
    let step = run.step_seconds();
    let end = run.garden().end_exclusive();
    let start = run.state().at;
    let clock = Instant::now();
    for t in (start.0 + step..=end.0).step_by(step as usize) {
        let state = run.seek(Tick(t))?;
        if !state.seasonal_transfers.is_empty() {
            transfers.push(json!({"applied_utc_s":t,"transfers":state.seasonal_transfers}));
        }
        max_water_residual = max_water_residual.max(state.budget.water_residual_m3.abs());
        max_carbon_residual = max_carbon_residual.max(state.budget.carbon_residual_mol_c.abs());
    }
    let elapsed = clock.elapsed().as_secs_f64();
    let state = run.state();
    let live_c: f64 = state
        .plants
        .iter()
        .map(|p| p.structural_mol_c + p.reserve_mol_c)
        .sum();
    let litter_c: f64 = state
        .nitrogen
        .iter()
        .flat_map(|n| n.surface.values())
        .map(|cell| cell.stored_carbon_mol())
        .sum();
    let plants: Vec<_> = state
        .plants
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "leaf_area_m2": p.leaf_area_m2,
                "organs": p.organs,
                "reserve_mol_c": p.reserve_mol_c,
                "unmet_respiration_mol_c": p.unmet_respiration_mol_c
            })
        })
        .collect();
    let result = json!({
        "treatment": name,
        "scenario_sha256": run.input_hash(),
        "manifest_sha256": run.manifest_hash()?,
        "state_sha256": state.hash()?,
        "step_seconds": step,
        "start_utc_s": start,
        "end_utc_s": end,
        "closing_total_mol_c": state.stored_carbon_mol(),
        "closing_live_plant_mol_c": live_c,
        "closing_surface_residue_mol_c": litter_c,
        "budget": state.budget,
        "max_abs_water_residual_m3": max_water_residual,
        "max_abs_carbon_residual_mol_c": max_carbon_residual,
        "cues": transfers,
        "closing_plants": plants
    });
    Ok((result, elapsed))
}

pub(super) fn print(bytes: &[u8]) -> Result<()> {
    let mut doc: Value = serde_json::from_slice(bytes)?;
    let convention: DaylightConvention =
        serde_json::from_value(doc["photoperiod"]["convention"].clone())?;
    let other = match convention {
        DaylightConvention::GeometricCenter => DaylightConvention::StandardSunriseSunset,
        DaylightConvention::StandardSunriseSunset => DaylightConvention::GeometricCenter,
    };
    let (configured, t1) = treatment(bytes, "configured")?;
    doc["photoperiod"]["convention"] = serde_json::to_value(other)?;
    let (alternative, t2) = treatment(&serde_json::to_vec(&doc)?, "alternate horizon")?;
    doc.as_object_mut()
        .ok_or("expected scenario object")?
        .remove("photoperiod");
    let (control, t3) = treatment(&serde_json::to_vec(&doc)?, "pulses disabled")?;
    let results = [configured, alternative, control];
    let report = json!({
        "experiment": "seasonal-leaf-comparison",
        "status": "experimental sensitivity",
        "component": PHOTOPERIOD_MODEL,
        "runner_sha256": checksum(include_bytes!("seasonal.rs")),
        "configured_convention": convention,
        "alternate_convention": other,
        "results_sha256": checksum(&serde_json::to_vec(&results)?),
        "results": results,
        "integration_seconds": {"configured": t1, "alternate": t2, "disabled": t3},
        "process_peak_rss_kib": crate::process_peak_rss_kib()
    });
    println!("{}", crate::report_json(&report)?);
    Ok(())
}
