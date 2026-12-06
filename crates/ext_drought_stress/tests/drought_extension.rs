use ecosim::{
    Error, Result, Tick,
    living::{COHORT_PRODUCTION_MODEL, ProcessRegistry, Run, SECONDS_PER_YEAR},
};
use ecosim_ext_drought_stress::{MODEL, register};
use serde_json::json;

fn landscape_scenario(annual_rain_m: f64, with_extension: bool) -> Vec<u8> {
    let origin = 1_704_067_200_i64; // 2024-01-01T00:00:00Z
    let years = 5_i64;
    let mut forcing = Vec::new();
    for y in 0..years {
        let start = origin + y * SECONDS_PER_YEAR;
        let end = start + SECONDS_PER_YEAR;
        forcing.push(json!({
            "start": start,
            "end": end,
            "direct_normal_ppfd": 650.0,
            "diffuse_horizontal_ppfd": 180.0,
            "air": { "dry_bulb_k": 291.15, "relative_humidity": 0.65 },
            "rain_m": annual_rain_m,
            "wind_east_m_s": 2.0,
            "wind_north_m_s": 0.0
        }));
    }

    let species = json!([
        {
            "taxon": "Pinus taeda test guild",
            "provenance": "Synthetic test species",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.048,
                "gross_capacity_umol_co2_m2_s": 9.5,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.65
            },
            "leaf_m2_per_mol_leaf_c": 0.20,
            "light_extinction_k": 0.50,
            "water_m3_per_mol_gross_c": 0.0022,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.28,
            "root_allocation": 0.25,
            "wood_maintenance_per_year": 0.05,
            "root_maintenance_per_year": 0.30,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.35,
            "max_age_years": 200,
            "annual_background_mortality": 0.01,
            "maturity_age_years": 15,
            "shade_tolerance": 0.30,
            "dispersal_radius_cells": 1,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 15
        }
    ]);
    let layout = json!({
        "kind": "explicit",
        "cell_soil_class": [0, 0, 0, 0],
        "cohorts": [
            { "cell": 0, "species": 0, "age_years": 30, "stems": 500, "leaf_mol_c": 250000.0, "wood_mol_c": 5000000.0, "root_mol_c": 1000000.0, "reserve_mol_c": 600000.0 },
            { "cell": 1, "species": 0, "age_years": 30, "stems": 500, "leaf_mol_c": 250000.0, "wood_mol_c": 5000000.0, "root_mol_c": 1000000.0, "reserve_mol_c": 600000.0 },
            { "cell": 2, "species": 0, "age_years": 30, "stems": 500, "leaf_mol_c": 250000.0, "wood_mol_c": 5000000.0, "root_mol_c": 1000000.0, "reserve_mol_c": 600000.0 },
            { "cell": 3, "species": 0, "age_years": 30, "stems": 500, "leaf_mol_c": 250000.0, "wood_mol_c": 5000000.0, "root_mol_c": 1000000.0, "reserve_mol_c": 600000.0 }
        ]
    });
    let cohort_landscape = json!({
        "model": COHORT_PRODUCTION_MODEL,
        "provenance": "Synthetic 4-cell landscape for external extension crate proof.",
        "grid": { "columns": 2, "rows": 2, "width_m": 100.0 },
        "step_seconds": SECONDS_PER_YEAR,
        "seed": 11,
        "litter_decay_per_year": 0.25,
        "dead_wood_decay_per_year": 0.08,
        "binomial_mortality": true,
        "soil_classes": [
            {
                "name": "loam",
                "provenance": "Synthetic test soil",
                "capacity_m": 0.18,
                "initial_water_m": 0.12,
                "fertility": 0.65
            }
        ],
        "species": species,
        "layout": layout
    });
    let mut scenario = json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_YEAR,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 35.0, "longitude_deg": -81.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 100.0 },
            "capacity_m": [0.15],
            "initial_water_m": [0.10],
            "forcing": forcing
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 10.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.7
        },
        "leaf_m2_per_mol_structural_c": 0.3,
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "plants": [],
        "events": [],
        "cohort_landscape": cohort_landscape
    });

    if with_extension {
        scenario["extensions"] = json!([
            {
                "id": MODEL,
                "config": {
                    "step_seconds": SECONDS_PER_YEAR,
                    "annual_rain_threshold_m": 0.65,
                    "mortality_fraction": 0.20,
                    "seed": 42
                }
            }
        ]);
    }
    serde_json::to_vec(&scenario).expect("serialize scenario")
}

#[test]
fn external_crate_extension_runs_conserves_and_replays_through_public_interface() -> Result<()> {
    let dry_bytes = landscape_scenario(0.35, true);
    let wet_bytes = landscape_scenario(1.10, true);
    let dry_no_ext = landscape_scenario(0.35, false);

    // 1. Plain Run::from_json rejects unregistered scenario extension.
    assert!(matches!(
        Run::from_json(&dry_bytes).err(),
        Some(Error::Invalid(
            "scenario declares unregistered extension process"
        ))
    ));

    let mut registry = ProcessRegistry::new();
    register(&mut registry)?;

    // 2. Dry run triggers drought mortality, conserves carbon/water/stems, and populates receipt.
    let mut dry_run = Run::from_json_with_registry(&dry_bytes, &registry)?;
    assert!(dry_run.component_hashes().contains_key(MODEL));
    let end = Tick(dry_run.garden().start().0 + 5 * SECONDS_PER_YEAR);
    let dry_state = dry_run.seek(end)?.clone();

    let receipt = &dry_state.process_states[MODEL];
    assert_eq!(receipt["drought_events"], 5);
    assert!(receipt["cumulative_killed_stems"].as_u64().unwrap() > 100);
    assert!(receipt["cumulative_killed_carbon_mol_c"].as_f64().unwrap() > 0.0);

    // Conservation closes tightly.
    let c_scale = 1.0 + dry_state.stored_carbon_mol() + dry_state.budget.assimilation_mol_c;
    let w_scale = 1.0 + dry_state.total_soil_water_m3() + dry_state.budget.rain_m3;
    assert!(dry_state.budget.carbon_residual_mol_c.abs() < 1e-12 * c_scale);
    assert!(dry_state.budget.water_residual_m3.abs() < 1e-12 * w_scale);

    // Compare against dry run without extension: drought stress lowers live carbon & raises dead wood.
    let mut base_run = Run::from_json(&dry_no_ext)?;
    let base_state = base_run.seek(end)?.clone();
    let dry_l = dry_state.cohort_landscape.as_ref().unwrap();
    let base_l = base_state.cohort_landscape.as_ref().unwrap();
    assert!(dry_l.total_stems < base_l.total_stems);
    assert!(dry_l.total_live_carbon_mol_c < base_l.total_live_carbon_mol_c);
    assert!(dry_l.total_dead_wood_mol_c > base_l.total_dead_wood_mol_c);

    // 3. Wet control fires zero drought events and kills zero stems via extension.
    let mut wet_run = Run::from_json_with_registry(&wet_bytes, &registry)?;
    let wet_state = wet_run.seek(end)?;
    assert_eq!(wet_state.process_states[MODEL]["drought_events"], 0);
    assert_eq!(
        wet_state.process_states[MODEL]["cumulative_killed_stems"],
        0
    );

    // 4. Deterministic rewind, fork, and archive save/load replay via ProcessRegistry.
    let closing_hash = dry_state.hash()?;
    let start = dry_run.garden().start();
    dry_run.seek(start)?;
    assert_eq!(dry_run.seek(end)?.hash()?, closing_hash);
    let mut forked = dry_run.fork(Tick(start.0 + 2 * SECONDS_PER_YEAR))?;
    assert_eq!(forked.seek(end)?.hash()?, closing_hash);

    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("drought-ext.archive");
    dry_run.save(&archive)?;
    assert!(Run::load(&archive).is_err());
    let restored = Run::load_with_registry(&archive, &registry)?;
    assert_eq!(restored.state().hash()?, closing_hash);
    Ok(())
}
