use ecosim::{
    Result, Tick,
    baselines::InputBaseline,
    living::{PHYSIOLOGY_MODEL, Run, WaterEnergyPhysiology},
};
use serde_json::{Value, json};

fn layered_with_air(
    temp_k: f64,
    rh: f64,
    surface_water: f64,
    deep_water: f64,
    with_phys: bool,
) -> Vec<u8> {
    let mut doc = json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 40.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 2.0 },
            "capacity_m": [0.05],
            "initial_water_m": [surface_water],
            "forcing": [{
                "start": 1718964000,
                "end": 1718978400,
                "direct_normal_ppfd": 900.0,
                "diffuse_horizontal_ppfd": 150.0,
                "global_shortwave_w_m2": 650.0,
                "rain_m": 0.0,
                "wind_east_m_s": 2.0,
                "wind_north_m_s": 0.0,
                "air": { "dry_bulb_k": temp_k, "relative_humidity": rh }
            }]
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0
        },
        "leaf_m2_per_mol_structural_c": 0.8,
        "water_m3_per_mol_gross_c": 0.012,
        "growth_fraction": 0.65,
        "soil_profile": {
            "surface_thickness_m": 0.2,
            "lower": [{
                "thickness_m": 0.5,
                "capacity_m": [0.15],
                "initial_water_m": [deep_water]
            }]
        },
        "plants": [{
            "id": 1,
            "form": "tree",
            "east_m": 1.0,
            "north_m": 1.0,
            "height_m": 2.0,
            "structural_mol_c": 5.0,
            "reserve_mol_c": 1.0,
            "roots": [
                { "east_cells": 0, "north_cells": 0, "layer": 0, "parts": 1 },
                { "east_cells": 0, "north_cells": 0, "layer": 1, "parts": 1 }
            ]
        }],
        "events": [],
        "baseline_forecaster": {
            "method": "priestley_taylor",
            "alpha": 1.26,
            "elevation_m": 0.0
        }
    });
    if with_phys {
        doc["water_energy_physiology"] =
            serde_json::to_value(WaterEnergyPhysiology::default()).unwrap();
    }
    serde_json::to_vec(&doc).unwrap()
}

#[test]
fn physiology_responds_to_vpd_temperature_and_shifts_roots_to_wet_layer() -> Result<()> {
    // Dry surface (15% of capacity, below wilting fraction 0.25) + wet deep layer (90% of capacity).
    let fixed_bytes = layered_with_air(298.15, 0.45, 0.0075, 0.135, false);
    let phys_bytes = layered_with_air(298.15, 0.45, 0.0075, 0.135, true);

    let mut fixed = Run::from_json(&fixed_bytes)?;
    let mut phys = Run::from_json(&phys_bytes)?;

    // Scenario baseline_forecaster is readable from Run without altering simulation state.
    assert_eq!(
        phys.input_baseline(),
        Some(&InputBaseline::PriestleyTaylor {
            alpha: 1.26,
            elevation_m: 0.0
        })
    );
    assert!(phys.component_hashes().contains_key(PHYSIOLOGY_MODEL));

    let end = phys.garden().end_exclusive();
    fixed.seek(end)?;
    phys.seek(end)?;

    // Compensatory root uptake draws predominantly from the wet deep layer (layer 1) instead of 50/50.
    let fixed_l0 = fixed.state().layer_fluxes[0].uptake_m3;
    let fixed_l1 = fixed.state().layer_fluxes[1].uptake_m3;
    let phys_l0 = phys.state().layer_fluxes[0].uptake_m3;
    let phys_l1 = phys.state().layer_fluxes[1].uptake_m3;
    assert!(
        (fixed_l0 - fixed_l1).abs() < 1e-12,
        "fixed shares stay 50/50"
    );
    assert!(
        phys_l1 > 10.0 * phys_l0,
        "compensatory uptake must shift toward wet deep layer: l0={phys_l0}, l1={phys_l1}"
    );

    // Exact water and carbon conservation under water-energy physiology.
    assert!(phys.state().budget.water_residual_m3.abs() < 1e-12);
    assert!(phys.state().budget.carbon_residual_mol_c.abs() < 1e-12);

    // Higher VPD (drier air: RH 0.25 vs 0.85) increases evaporative demand in Penman-Monteith.
    let mut humid = Run::from_json(&layered_with_air(298.15, 0.85, 0.045, 0.135, true))?;
    let mut dry_air = Run::from_json(&layered_with_air(298.15, 0.25, 0.045, 0.135, true))?;
    humid.seek(end)?;
    dry_air.seek(end)?;
    assert!(
        dry_air.state().budget.transpiration_m3 > humid.state().budget.transpiration_m3,
        "higher VPD increases Penman-Monteith transpiration"
    );

    // Cooler air (283 K vs 298 K) reduces gross carbon assimilation via Arrhenius modifier.
    let mut cool = Run::from_json(&layered_with_air(283.15, 0.60, 0.045, 0.135, true))?;
    let mut warm = Run::from_json(&layered_with_air(298.15, 0.60, 0.045, 0.135, true))?;
    cool.seek(end)?;
    warm.seek(end)?;
    assert!(
        warm.state().budget.assimilation_mol_c > cool.state().budget.assimilation_mol_c,
        "photosynthesis increases from 10 C to 25 C"
    );

    // Archive save + strict replay reproduces exact state hash.
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("phys.json");
    phys.save(&path)?;
    assert_eq!(Run::load(&path)?.state().hash()?, phys.state().hash()?);
    Ok(())
}

#[test]
fn exposed_surface_soil_evaporates_and_roots_stop_at_wilting_point() -> Result<()> {
    let mut wet = Run::from_json(&layered_with_air(298.15, 0.45, 0.045, 0.135, true))?;
    let end = wet.garden().end_exclusive();
    wet.seek(end)?;
    let b = &wet.state().budget;
    assert!(b.soil_evaporation_m3.expect("evaporation ledger line") > 0.);
    assert!(b.water_residual_m3.abs() < 1e-12);

    // The ledger line exists only under the physiology block.
    let mut fixed = Run::from_json(&layered_with_air(298.15, 0.45, 0.045, 0.135, false))?;
    fixed.seek(end)?;
    assert!(fixed.state().budget.soil_evaporation_m3.is_none());

    // Both layers below wilting point (45 % of capacity): no uptake and no fixation,
    // while the surface can still dry further by evaporation.
    let mut dry = Run::from_json(&layered_with_air(298.15, 0.45, 0.020, 0.060, true))?;
    dry.seek(end)?;
    let b = &dry.state().budget;
    assert_eq!(b.transpiration_m3, 0.);
    assert_eq!(b.assimilation_mol_c, 0.);
    assert!(b.soil_evaporation_m3.unwrap() > 0.);
    assert!(b.water_residual_m3.abs() < 1e-12);
    Ok(())
}

#[test]
fn physiology_refuses_forcing_without_air_temperature_and_humidity() {
    let mut doc: Value =
        serde_json::from_slice(&layered_with_air(298.15, 0.45, 0.045, 0.135, true)).unwrap();
    doc["environment"]["forcing"][0]
        .as_object_mut()
        .unwrap()
        .remove("air");
    assert!(Run::from_json(&serde_json::to_vec(&doc).unwrap()).is_err());
}

#[test]
fn a_declared_baseline_forecasts_from_the_scenario_inputs() -> Result<()> {
    let bytes = layered_with_air(298.15, 0.45, 0.0075, 0.135, true);
    let mut doc: Value = serde_json::from_slice(&bytes).unwrap();

    // Priestley–Taylor: four sunny hours give one day row of a few tenths of a millimetre,
    // read from the scenario without advancing the run.
    let run = Run::from_json(&bytes)?;
    let forecast = run.baseline_forecast()?.expect("declared baseline");
    assert_eq!(
        (forecast.method, forecast.units),
        ("priestley_taylor", "mm")
    );
    assert_eq!(forecast.rows.len(), 1);
    assert_eq!(forecast.rows[0].start, Tick(1718964000));
    assert_eq!(forecast.rows[0].end, Tick(1718978400));
    assert!(forecast.rows[0].value > 0.2 && forecast.rows[0].value < 4.0);

    // Rain-only bucket: the scenario's rain fills the store up to its capacity.
    doc["environment"]["forcing"][0]["rain_m"] = json!(0.03);
    doc["baseline_forecaster"] =
        json!({"method": "rain_only_bucket", "capacity_m": 0.05, "initial_water_m": 0.03});
    let forecast = Run::from_json(&serde_json::to_vec(&doc).unwrap())?
        .baseline_forecast()?
        .expect("declared baseline");
    assert_eq!(forecast.quantity, "stored_water_depth");
    assert_eq!(forecast.rows.last().unwrap().value, 0.05);

    // Dose rule: 8 litres on a 2 m × 2 m column is 2 mm.
    doc["baseline_forecaster"] =
        json!({"method": "irrigation_dose_rule", "slope_vwc_per_mm": 0.01});
    doc["events"] = json!([{"at": 1718967600, "sequence": 0,
        "action": {"kind": "irrigate", "cell": 0, "volume_m3": 0.008}}]);
    let forecast = Run::from_json(&serde_json::to_vec(&doc).unwrap())?
        .baseline_forecast()?
        .expect("declared baseline");
    assert_eq!(forecast.rows.len(), 1);
    assert!((forecast.rows[0].value - 0.02).abs() < 1e-12);

    // No declaration, no forecast.
    doc.as_object_mut().unwrap().remove("baseline_forecaster");
    assert!(
        Run::from_json(&serde_json::to_vec(&doc).unwrap())?
            .baseline_forecast()?
            .is_none()
    );
    Ok(())
}
