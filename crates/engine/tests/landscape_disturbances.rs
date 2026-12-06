use ecosim::{
    Tick,
    living::{
        COHORT_PRODUCTION_MODEL, LANDSCAPE_FIRE_MODEL, LANDSCAPE_HARVEST_MODEL,
        LANDSCAPE_WIND_MODEL, LandscapeFireConfig, LandscapeFireProcess, PrescribedBurn, Run,
        SECONDS_PER_YEAR,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

fn base_landscape_json(cols: u32, rows: u32, years: u32, extra: Value) -> Vec<u8> {
    let start = 1_704_067_200_i64;
    let forcing: Vec<Value> = (0..years)
        .map(|y| {
            let t0 = start + i64::from(y) * SECONDS_PER_YEAR;
            json!({
                "start": t0,
                "end": t0 + SECONDS_PER_YEAR,
                "direct_normal_ppfd": 650.0,
                "diffuse_horizontal_ppfd": 120.0,
                "rain_m": 1.15,
                "wind_east_m_s": 3.5,
                "wind_north_m_s": 0.5,
            })
        })
        .collect();

    let n_cells = (cols * rows) as usize;
    let mut cohorts = Vec::new();
    for cell in 0..n_cells {
        // Species 0: thick-barked fire-adapted pine (age 70); Species 1: thin-barked maple (age 20).
        cohorts.push(json!({
            "cell": cell as u32,
            "species": 0,
            "age_years": 70,
            "stems": 240,
            "leaf_mol_c": 85_000.0,
            "wood_mol_c": 3_200_000.0,
            "root_mol_c": 650_000.0,
            "reserve_mol_c": 250_000.0,
        }));
        cohorts.push(json!({
            "cell": cell as u32,
            "species": 1,
            "age_years": 20,
            "stems": 320,
            "leaf_mol_c": 60_000.0,
            "wood_mol_c": 900_000.0,
            "root_mol_c": 180_000.0,
            "reserve_mol_c": 70_000.0,
        }));
    }

    let mut root = json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_YEAR,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 40.0, "longitude_deg": -74.5 },
            "grid": { "columns": 1, "rows": 1, "width_m": 100.0 },
            "capacity_m": [0.22],
            "initial_water_m": [0.15],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 11.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.65,
        },
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "cohort_landscape": {
            "model": COHORT_PRODUCTION_MODEL,
            "provenance": "Synthetic disturbance integration test",
            "grid": { "columns": cols, "rows": rows, "width_m": 100.0 },
            "step_seconds": SECONDS_PER_YEAR,
            "seed": 42,
            "litter_decay_per_year": 0.40,
            "dead_wood_decay_per_year": 0.08,
            "soil_classes": [{
                "name": "loam",
                "provenance": "test",
                "capacity_m": 0.22,
                "initial_water_m": 0.14,
            }],
            "species": [
                {
                    "taxon": "Pinus rigida",
                    "provenance": "test",
                    "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.045, "gross_capacity_umol_co2_m2_s": 9.0, "curvature": 0.72, "dark_respiration_umol_co2_m2_s": 0.60 },
                    "leaf_m2_per_mol_leaf_c": 0.16,
                    "light_extinction_k": 0.50,
                    "water_m3_per_mol_gross_c": 0.0022,
                    "growth_fraction": 0.65,
                    "leaf_allocation": 0.26,
                    "root_allocation": 0.22,
                    "wood_maintenance_per_year": 0.045,
                    "root_maintenance_per_year": 0.28,
                    "construction_yield": 0.75,
                    "leaf_turnover_per_year": 0.40,
                    "max_age_years": 200,
                    "annual_background_mortality": 0.010,
                    "maturity_age_years": 15,
                    "shade_tolerance": 0.25,
                    "dispersal_radius_cells": 1,
                    "seed_mol_c": 2.0,
                    "max_recruits_per_cell": 15,
                },
                {
                    "taxon": "Acer rubrum",
                    "provenance": "test",
                    "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.052, "gross_capacity_umol_co2_m2_s": 10.5, "curvature": 0.75, "dark_respiration_umol_co2_m2_s": 0.65 },
                    "leaf_m2_per_mol_leaf_c": 0.34,
                    "light_extinction_k": 0.56,
                    "water_m3_per_mol_gross_c": 0.0025,
                    "growth_fraction": 0.65,
                    "leaf_allocation": 0.32,
                    "root_allocation": 0.22,
                    "wood_maintenance_per_year": 0.050,
                    "root_maintenance_per_year": 0.30,
                    "construction_yield": 0.75,
                    "leaf_turnover_per_year": 0.95,
                    "max_age_years": 180,
                    "annual_background_mortality": 0.010,
                    "maturity_age_years": 15,
                    "shade_tolerance": 0.75,
                    "dispersal_radius_cells": 1,
                    "seed_mol_c": 2.0,
                    "max_recruits_per_cell": 15,
                }
            ],
            "layout": {
                "kind": "explicit",
                "cell_soil_class": vec![0u16; n_cells],
                "cohorts": cohorts,
            },
        },
        "plants": [],
        "events": [],
    });
    if let Some(obj) = extra.as_object() {
        let map = root.as_object_mut().unwrap();
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    }
    serde_json::to_vec(&root).unwrap()
}

#[test]
fn fire_process_differentiates_species_tolerance_combusts_fuel_and_conserves_mass() {
    let bytes = base_landscape_json(
        4,
        4,
        10,
        json!({
            "landscape_fire": {
                "model": LANDSCAPE_FIRE_MODEL,
                "provenance": "test",
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 101,
                "annual_ignition_rate_per_ha": 0.04,
                "mean_fire_cells": 4.0,
                "max_fire_cells": 8,
                "base_spread_probability": 0.65,
                "litter_combustion_fraction": 0.80,
                "dead_wood_combustion_fraction": 0.35,
                "foliage_combustion_fraction": 0.70,
                "species_fire_tolerance": [0.88, 0.15],
                "prescribed_burns": [{ "year": 2, "cells": [0, 1, 2, 3], "severity": 4 }],
            }
        }),
    );

    let mut run = Run::from_json(&bytes).expect("valid fire scenario");
    let end = run.garden().end_exclusive();
    run.seek(end).expect("10-year fire run succeeds");
    let state = run.state();

    let receipt = &state.process_states[LANDSCAPE_FIRE_MODEL];
    assert!(receipt["cumulative_burned_cells"].as_u64().unwrap() >= 4);
    assert!(receipt["cumulative_combusted_mol_c"].as_f64().unwrap() > 0.0);
    assert!(receipt["cumulative_killed_stems"].as_u64().unwrap() > 0);

    // Thick-barked pine (species 0) must retain a higher survival share than thin-barked maple on burned cells.
    let landscape = state.cohort_landscape.as_ref().unwrap();
    let pine_stems = landscape.species_summaries[0].stems;
    let maple_stems = landscape.species_summaries[1].stems;
    assert!(
        pine_stems > 0,
        "fire-adapted pine should survive moderate burns"
    );
    assert!(
        pine_stems as f64 / (16.0 * 240.0) > maple_stems as f64 / (16.0 * 320.0),
        "pine survival fraction should exceed thin-barked maple"
    );

    let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
    assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-11);
    assert!(run.component_hashes().contains_key(LANDSCAPE_FIRE_MODEL));
}

#[test]
fn a_prescribed_storm_blows_down_stems_and_the_carbon_balance_closes() {
    let bytes = base_landscape_json(
        4,
        4,
        5,
        json!({
            "landscape_wind": {
                "model": LANDSCAPE_WIND_MODEL,
                "provenance": "test",
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 202,
                "annual_event_rate_per_ha": 0.025,
                "mean_event_cells": 4.0,
                "max_event_cells": 8,
                "min_severity": 2,
                "max_severity": 4,
                "species_wind_tolerance": [0.40, 0.50],
                "prescribed_storms": [{ "year": 2, "cells": [0, 1, 2, 3, 4, 5], "severity": 4 }],
            }
        }),
    );

    let mut run = Run::from_json(&bytes).expect("valid wind scenario");
    let end = run.garden().end_exclusive();
    run.seek(end).expect("5-year wind run succeeds");
    let state = run.state();

    let receipt = &state.process_states[LANDSCAPE_WIND_MODEL];
    assert!(receipt["cumulative_affected_cells"].as_u64().unwrap() >= 6);
    assert!(receipt["cumulative_blowdown_stems"].as_u64().unwrap() > 0);
    assert!(receipt["cumulative_blowdown_wood_mol_c"].as_f64().unwrap() > 0.0);

    let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
    assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-11);
    assert!(run.component_hashes().contains_key(LANDSCAPE_WIND_MODEL));
}

#[test]
fn harvest_enforces_adjacency_green_up_reentry_export_and_replanting() {
    // 2x2 blocks of 1x1 cell stands: Stand 1=(0,0), Stand 2=(1,0), Stand 3=(0,1), Stand 4=(1,1).
    // Stands 1 and 4 are diagonally opposite (non-adjacent); 2 and 3 are 4-adjacent to 1.
    let bytes = base_landscape_json(
        2,
        2,
        6,
        json!({
            "landscape_harvest": {
                "model": LANDSCAPE_HARVEST_MODEL,
                "provenance": "test",
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 303,
                "stand_map": { "kind": "blocks", "stand_width_cells": 1, "stand_height_cells": 1 },
                "prescriptions": [{
                    "name": "clearcut-with-adjacency",
                    "ranking": "lowest_stand_id",
                    "target_area_fraction_per_step": 1.0,
                    "min_stand_age_years": 40,
                    "min_reentry_years": 5,
                    "adjacency_green_up_years": 3,
                    "min_cohort_age_years": 10,
                    "species_removal_fraction": [0.85, 0.50],
                    "wood_export_fraction": 0.70,
                    "replant": { "species": 0, "stems_per_cell": 150, "seedling_mol_c": 10.0 },
                }],
            }
        }),
    );

    let mut run = Run::from_json(&bytes).expect("valid harvest scenario");
    let origin = run.garden().start();

    // Year 1: Stand 1 enters, blocking adjacent Stands 2 and 3; diagonal Stand 4 enters.
    run.seek(Tick(origin.0 + SECONDS_PER_YEAR)).unwrap();
    let r1 = &run.state().process_states[LANDSCAPE_HARVEST_MODEL];
    let stands_y1: Vec<u64> = r1["last_tick_harvested_stands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(stands_y1, vec![1, 4]);
    assert!(run.state().budget.harvest_mol_c > 0.0);
    assert!(run.state().budget.imported_mol_c > 0.0);

    // Year 2 & Year 3: Stands 2 and 3 are still blocked by 3-year adjacency green-up!
    run.seek(Tick(origin.0 + 3 * SECONDS_PER_YEAR)).unwrap();
    let r3 = &run.state().process_states[LANDSCAPE_HARVEST_MODEL];
    assert!(
        r3["last_tick_harvested_stands"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Year 4: 3 years have elapsed since Year 1 -> Stands 2 and 3 become eligible!
    run.seek(Tick(origin.0 + 4 * SECONDS_PER_YEAR)).unwrap();
    let r4 = &run.state().process_states[LANDSCAPE_HARVEST_MODEL];
    let stands_y4: Vec<u64> = r4["last_tick_harvested_stands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(stands_y4, vec![2, 3]);

    // Conservation closes tightly across harvest export, slash, and replanting.
    let state = run.state();
    let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
    assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-11);
    assert!(run.component_hashes().contains_key(LANDSCAPE_HARVEST_MODEL));
}

#[test]
fn disturbance_process_can_attach_externally_via_with_process() {
    let bytes = base_landscape_json(2, 2, 3, json!({}));
    let fire_cfg = LandscapeFireConfig {
        model: LANDSCAPE_FIRE_MODEL.to_owned(),
        provenance: "attached externally via Run::with_process".to_owned(),
        step_seconds: SECONDS_PER_YEAR,
        seed: 7,
        annual_ignition_rate_per_ha: 0.0,
        mean_fire_cells: 1.0,
        max_fire_cells: 4,
        base_spread_probability: 0.5,
        litter_combustion_fraction: 0.7,
        dead_wood_combustion_fraction: 0.3,
        foliage_combustion_fraction: 0.6,
        species_fire_tolerance: vec![0.8, 0.2],
        prescribed_burns: vec![PrescribedBurn {
            year: 2,
            cells: vec![0, 1],
            severity: 3,
        }],
    };
    let mut run = Run::from_json(&bytes)
        .unwrap()
        .with_process(Arc::new(LandscapeFireProcess::new(fire_cfg)))
        .unwrap();
    let end = run.garden().end_exclusive();
    run.seek(end).unwrap();
    let receipt = &run.state().process_states[LANDSCAPE_FIRE_MODEL];
    assert_eq!(receipt["cumulative_burned_cells"].as_u64(), Some(2));
}

fn base_landscape(
    cols: u32,
    rows: u32,
    years: u32,
    seed: u64,
    binomial_mortality: bool,
    extra: Value,
) -> Vec<u8> {
    let mut doc: Value =
        serde_json::from_slice(&base_landscape_json(cols, rows, years, extra)).unwrap();
    doc["cohort_landscape"]["model"] = json!(COHORT_PRODUCTION_MODEL);
    doc["cohort_landscape"]["seed"] = json!(seed);
    doc["cohort_landscape"]["binomial_mortality"] = json!(binomial_mortality);
    doc["cohort_landscape"]["soil_classes"][0]["fertility"] = json!(0.75);
    if let Some(forcing) = doc["environment"]["forcing"].as_array_mut() {
        for f in forcing {
            f["air"] = json!({ "dry_bulb_k": 291.15, "relative_humidity": 0.70 });
        }
    }
    serde_json::to_vec(&doc).unwrap()
}

#[test]
fn fire_scales_with_area_and_draws_poisson_above_50() {
    let make = |cols: u32, rows: u32, seed: u64, rate_per_ha: f64| {
        base_landscape(
            cols,
            rows,
            1,
            seed,
            true,
            json!({
                "landscape_fire": {
                    "model": LANDSCAPE_FIRE_MODEL,
                    "provenance": "B9 per-ha ignition rate and Poisson > 50 test",
                    "step_seconds": SECONDS_PER_YEAR,
                    "seed": seed,
                    "annual_ignition_rate_per_ha": rate_per_ha,
                    "mean_fire_cells": 1.0,
                    "max_fire_cells": 2,
                    "base_spread_probability": 0.0,
                    "litter_combustion_fraction": 0.5,
                    "dead_wood_combustion_fraction": 0.2,
                    "foliage_combustion_fraction": 0.4,
                    "species_fire_tolerance": [0.8, 0.2],
                }
            }),
        )
    };

    let end = Tick(1_704_067_200 + SECONDS_PER_YEAR);
    let mut counts_100 = Vec::new();
    for seed in 1..=20 {
        let mut run = Run::from_json(&make(10, 10, seed, 0.80)).unwrap();
        let state = run.seek(end).unwrap();
        let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
        assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
        counts_100.push(
            state.process_states[LANDSCAPE_FIRE_MODEL]["cumulative_events"]
                .as_u64()
                .unwrap(),
        );
    }
    let min_c = *counts_100.iter().min().unwrap();
    let max_c = *counts_100.iter().max().unwrap();
    assert!(
        max_c > min_c + 10,
        "Poisson draw at lambda=80 should vary stochastically across seeds: {counts_100:?}"
    );

    let mean_small: f64 = (1..=12)
        .map(|seed| {
            let mut run = Run::from_json(&make(5, 5, seed, 0.20)).unwrap();
            run.seek(end).unwrap().process_states[LANDSCAPE_FIRE_MODEL]["cumulative_events"]
                .as_u64()
                .unwrap() as f64
        })
        .sum::<f64>()
        / 12.0;
    let mean_large: f64 = (1..=12)
        .map(|seed| {
            let mut run = Run::from_json(&make(10, 10, seed, 0.20)).unwrap();
            run.seek(end).unwrap().process_states[LANDSCAPE_FIRE_MODEL]["cumulative_events"]
                .as_u64()
                .unwrap() as f64
        })
        .sum::<f64>()
        / 12.0;
    let ratio = mean_large / mean_small.max(1e-6);
    assert!(
        (2.5..=6.0).contains(&ratio),
        "4x larger grid should produce ~4x more ignitions under per-ha rate: {mean_small} -> {mean_large} (ratio {ratio})"
    );

    let bad_fire = base_landscape_json(
        2,
        2,
        1,
        json!({
            "landscape_fire": {
                "model": "unknown-fire-model",
                "provenance": "invalid fire model",
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 1,
                "annual_ignition_rate_per_ha": 0.1,
                "mean_fire_cells": 1.0,
                "max_fire_cells": 2,
                "base_spread_probability": 0.5,
                "litter_combustion_fraction": 0.5,
                "dead_wood_combustion_fraction": 0.2,
                "foliage_combustion_fraction": 0.4,
                "species_fire_tolerance": [0.8, 0.2],
            }
        }),
    );
    assert!(Run::from_json(&bad_fire).is_err());
}

#[test]
fn wind_and_cohort_clock_draw_binomial_mortality_with_variance() {
    let end = Tick(1_704_067_200 + SECONDS_PER_YEAR);
    let mut wind_killed = Vec::new();
    for seed in 1..=20 {
        let bytes = base_landscape(
            2,
            2,
            1,
            seed,
            true,
            json!({
                "landscape_wind": {
                    "model": LANDSCAPE_WIND_MODEL,
                    "provenance": "B9 binomial wind mortality test",
                    "step_seconds": SECONDS_PER_YEAR,
                    "seed": seed,
                    "annual_event_rate_per_ha": 0.0,
                    "mean_event_cells": 1.0,
                    "max_event_cells": 4,
                    "min_severity": 3,
                    "max_severity": 3,
                    "species_wind_tolerance": [0.5, 0.5],
                    "prescribed_storms": [{ "year": 1, "cells": [0, 1, 2, 3], "severity": 3 }]
                }
            }),
        );
        let mut run = Run::from_json(&bytes).unwrap();
        let state = run.seek(end).unwrap();
        let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
        assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
        wind_killed.push(
            state.process_states[LANDSCAPE_WIND_MODEL]["cumulative_blowdown_stems"]
                .as_u64()
                .unwrap(),
        );
    }
    let min_k = *wind_killed.iter().min().unwrap();
    let max_k = *wind_killed.iter().max().unwrap();
    assert!(
        max_k > min_k + 15,
        "Binomial wind mortality must vary across seeds: {wind_killed:?}"
    );

    let mut bg_stems = Vec::new();
    for seed in 1..=20 {
        let bytes = base_landscape(2, 2, 1, seed, true, json!({}));
        let mut run = Run::from_json(&bytes).unwrap();
        let state = run.seek(end).unwrap();
        bg_stems.push(state.cohort_landscape.as_ref().unwrap().total_stems);
    }
    assert!(
        bg_stems.iter().max().unwrap() > bg_stems.iter().min().unwrap(),
        "Binomial background mortality should produce non-zero spread across seeds: {bg_stems:?}"
    );
}

#[test]
fn pioneer_species_persists_under_disturbance_on_cohort_clock() {
    let years = 80u32;
    let end = Tick(1_704_067_200 + i64::from(years) * SECONDS_PER_YEAR);
    let make_scenario = |with_fire: bool| {
        let extra = if with_fire {
            json!({
                "landscape_fire": {
                    "model": LANDSCAPE_FIRE_MODEL,
                    "provenance": "B9 pioneer persistence check",
                    "step_seconds": SECONDS_PER_YEAR,
                    "seed": 77,
                    "annual_ignition_rate_per_ha": 0.015,
                    "mean_fire_cells": 6.0,
                    "max_fire_cells": 25,
                    "base_spread_probability": 0.65,
                    "litter_combustion_fraction": 0.70,
                    "dead_wood_combustion_fraction": 0.25,
                    "foliage_combustion_fraction": 0.60,
                    "species_fire_tolerance": [0.85, 0.15],
                }
            })
        } else {
            json!({})
        };
        let mut doc: Value =
            serde_json::from_slice(&base_landscape(10, 10, years, 77, true, extra)).unwrap();
        doc["cohort_landscape"]["species"][0]["shade_tolerance"] = json!(0.15);
        doc["cohort_landscape"]["species"][0]["max_age_years"] = json!(75);
        doc["cohort_landscape"]["species"][0]["dispersal_radius_cells"] = json!(2);
        doc["cohort_landscape"]["species"][1]["shade_tolerance"] = json!(0.85);
        doc["cohort_landscape"]["species"][1]["max_age_years"] = json!(240);
        if let Some(cohorts) = doc["cohort_landscape"]["layout"]["cohorts"].as_array_mut() {
            for c in cohorts {
                c["age_years"] = json!(15);
            }
        }
        serde_json::to_vec(&doc).unwrap()
    };

    let mut undisturbed = Run::from_json(&make_scenario(false)).unwrap();
    let s_und = undisturbed.seek(end).unwrap();
    let und_pioneer = s_und.cohort_landscape.as_ref().unwrap().species_summaries[0].stems;

    let mut disturbed = Run::from_json(&make_scenario(true)).unwrap();
    let s_dist = disturbed.seek(end).unwrap();
    let dist_pioneer = s_dist.cohort_landscape.as_ref().unwrap().species_summaries[0].stems;
    let dist_tolerant = s_dist.cohort_landscape.as_ref().unwrap().species_summaries[1].stems;
    let burned = s_dist.process_states[LANDSCAPE_FIRE_MODEL]["cumulative_burned_cells"]
        .as_u64()
        .unwrap();

    let c_scale = 1.0 + s_dist.stored_carbon_mol().abs() + s_dist.budget.assimilation_mol_c.abs();
    assert!(s_dist.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
    assert!(
        burned > 50,
        "fire regime should burn canopy gaps over 80 years: burned={burned}"
    );
    assert!(
        dist_pioneer > 0 && dist_tolerant > 0,
        "both pioneer ({dist_pioneer}) and shade-tolerant ({dist_tolerant}) guilds should coexist under fire"
    );
    assert!(
        dist_pioneer > und_pioneer,
        "pioneer guild should persist better under fire ({dist_pioneer}) than undisturbed ({und_pioneer})"
    );
}
