//! Integration tests for site knowledge:
//! - plant-specific cold-deciduous and drought-deciduous seasonal canopy loss (`seasonal-canopy`)
//! - declarative `rooting_depth_m` resolution across layered soils
//! - site soil depth/texture/source summaries and strict carbon/water conservation.
use ecosim::{
    Tick,
    living::{
        BIOMECHANICAL_GROWTH_MODEL, LAYERED_CANOPY_MODEL, MODEL, PHYSIOLOGY_MODEL, Run,
        SEASONAL_CANOPY_MODEL, is_plant_dormant,
    },
    uptake::PlantId,
};
use serde_json::json;

fn daily_forcing(
    start_s: i64,
    days: i64,
    profile: impl Fn(i64) -> (f64, f64),
) -> Vec<serde_json::Value> {
    let mut forcing = Vec::with_capacity(days as usize);
    for d in 0..days {
        let a = start_s + d * 86_400;
        let b = a + 86_400;
        let (temp_c, rain_m) = profile(d);
        forcing.push(json!({
            "start": a,
            "end": b,
            "direct_normal_ppfd": 900.0,
            "diffuse_horizontal_ppfd": 250.0,
            "air": {
                "dry_bulb_k": temp_c + 273.15,
                "relative_humidity": 0.65,
            },
            "rain_m": rain_m,
            "wind_east_m_s": 2.0,
            "wind_north_m_s": 0.0,
        }));
    }
    forcing
}

#[test]
fn cold_deciduous_sheds_stays_dormant_flushes_and_conserves_carbon() {
    let start_s: i64 = 1_704_067_200; // 2024-01-01T00:00:00Z
    // 10 warm days (20 C), 20 cold days (-2 C), 25 warm spring days (20 C).
    let forcing = daily_forcing(start_s, 55, |d| {
        if (10..30).contains(&d) {
            (-2.0, 0.002)
        } else {
            (20.0, 0.004)
        }
    });

    let scenario = json!({
        "model": MODEL,
        "step_seconds": 86_400,
        "canopy_model": LAYERED_CANOPY_MODEL,
        "water_energy_physiology": {
            "model": PHYSIOLOGY_MODEL,
            "provenance": "A6 cold-deciduous seasonal canopy test",
            "elevation_m": 100.0
        },
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 42.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
            "capacity_m": [0.25],
            "initial_water_m": [0.20],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 11.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.5,
        },
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.10, "root_fraction": 0.15 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.20 },
            "leaf_m2_per_mol_leaf_c": 0.30,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.0001,
            "root_maintenance_per_day": 0.0005,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {},
            "species": [],
        },
        "seasonal_canopy": {
            "model": SEASONAL_CANOPY_MODEL,
            "provenance": "Plant 1 cold-deciduous oak alongside Plant 2 evergreen pine",
            "rules": [{
                "plant_id": 1,
                "trigger": {
                    "kind": "cold_deciduous",
                    "shed_below_c": 5.0,
                    "flush_above_c": 12.0,
                    "smoothing_days": 3.0
                },
                "shed_leaf_fraction": 0.95,
                "flush_reserve_fraction": 0.40
            }]
        },
        "plants": [
            {
                "id": 1, "form": "tree", "east_m": 3.0, "north_m": 5.0,
                "height_m": 6.0, "structural_mol_c": 300.0, "reserve_mol_c": 40.0
            },
            {
                "id": 2, "form": "tree", "east_m": 7.0, "north_m": 5.0,
                "height_m": 6.0, "structural_mol_c": 300.0, "reserve_mol_c": 40.0
            }
        ],
        "events": [],
    });

    let bytes = serde_json::to_vec(&scenario).unwrap();
    let mut run = Run::from_json(&bytes).unwrap();
    let initial_leaf_1 = run.state().plants[0].organs.as_ref().unwrap().leaf_mol_c;
    let initial_leaf_2 = run.state().plants[1].organs.as_ref().unwrap().leaf_mol_c;

    // Mid-winter (day 28): Plant 1 must be dormant & nearly leafless; Plant 2 stays evergreen.
    let winter = run.seek(Tick(start_s + 28 * 86_400)).unwrap().clone();
    assert!(is_plant_dormant(&winter, PlantId(1)));
    assert!(!is_plant_dormant(&winter, PlantId(2)));
    let winter_leaf_1 = winter.plants[0].organs.as_ref().unwrap().leaf_mol_c;
    let winter_leaf_2 = winter.plants[1].organs.as_ref().unwrap().leaf_mol_c;
    assert!(
        winter_leaf_1 < 0.15 * initial_leaf_1,
        "deciduous plant should stay leafless while dormant: {winter_leaf_1} vs {initial_leaf_1}"
    );
    assert!(
        winter_leaf_2 > 0.70 * initial_leaf_2,
        "evergreen plant should retain its canopy in winter: {winter_leaf_2} vs {initial_leaf_2}"
    );

    // Late spring (day 54): Plant 1 must flush out of dormancy from reserves.
    let spring = run.seek(Tick(start_s + 54 * 86_400)).unwrap().clone();
    assert!(!is_plant_dormant(&spring, PlantId(1)));
    let spring_leaf_1 = spring.plants[0].organs.as_ref().unwrap().leaf_mol_c;
    assert!(
        spring_leaf_1 > winter_leaf_1 * 4.0,
        "deciduous plant should flush leaves in spring: {spring_leaf_1} vs {winter_leaf_1}"
    );

    // Exact carbon and water conservation + rewind reproducibility.
    let c_scale = 1.0 + spring.stored_carbon_mol().abs() + spring.budget.assimilation_mol_c.abs();
    let w_scale = 1.0 + spring.total_soil_water_m3().abs() + spring.budget.rain_m3.abs();
    assert!(spring.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
    assert!(spring.budget.water_residual_m3.abs() / w_scale < 1e-12);

    let winter_hash = winter.hash().unwrap();
    let spring_hash = spring.hash().unwrap();
    assert_eq!(
        run.seek(Tick(start_s + 28 * 86_400))
            .unwrap()
            .hash()
            .unwrap(),
        winter_hash
    );
    assert_eq!(
        run.seek(Tick(start_s + 54 * 86_400))
            .unwrap()
            .hash()
            .unwrap(),
        spring_hash
    );

    // A saved archive replays to the same state, dormancy record included.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("seasonal.json");
    run.save(&path).unwrap();
    let replayed = Run::load(&path).unwrap();
    assert_eq!(replayed.state().hash().unwrap(), spring_hash);
    assert!(
        replayed
            .state()
            .process_states
            .contains_key(SEASONAL_CANOPY_MODEL)
    );
}

#[test]
fn a_flush_stops_at_the_leaf_area_target_and_leaves_the_rest_in_reserve() {
    #[derive(serde::Deserialize)]
    struct Rules {
        allometric_growth: ecosim::living::AllometricGrowth,
    }
    let start_s: i64 = 1_704_067_200;
    // Five warm days, 35 cold days, then spring. The tree holds a reserve large enough to
    // build far more leaf than its rule allows.
    let forcing = daily_forcing(start_s, 60, |d| {
        if (5..40).contains(&d) {
            (-2.0, 0.004)
        } else {
            (20.0, 0.004)
        }
    });
    let scenario = json!({
        "model": MODEL,
        "step_seconds": 86_400,
        "canopy_model": LAYERED_CANOPY_MODEL,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 42.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
            "capacity_m": [0.25],
            "initial_water_m": [0.20],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 11.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.5,
        },
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.02, "root_fraction": 0.03 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.20 },
            "leaf_m2_per_mol_leaf_c": 0.30,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.0001,
            "root_maintenance_per_day": 0.0005,
            "construction_yield": 0.75,
        },
        "allometric_growth": { "model": BIOMECHANICAL_GROWTH_MODEL, "forms": {}, "species": [] },
        "seasonal_canopy": {
            "model": SEASONAL_CANOPY_MODEL,
            "provenance": "Flush against the leaf-area ceiling",
            "rules": [{
                "form": "tree",
                "trigger": {
                    "kind": "cold_deciduous",
                    "shed_below_c": 5.0,
                    "flush_above_c": 12.0,
                    "smoothing_days": 3.0
                },
                "shed_leaf_fraction": 0.95,
                "flush_reserve_fraction": 0.5
            }]
        },
        "plants": [{
            "id": 1, "form": "tree", "east_m": 5.0, "north_m": 5.0,
            "height_m": 20.0, "structural_mol_c": 12000.0, "reserve_mol_c": 2500.0
        }],
        "events": [],
    });
    let bytes = serde_json::to_vec(&scenario).unwrap();
    let rules: Rules = serde_json::from_slice(&bytes).unwrap();
    let mut run = Run::from_json(&bytes).unwrap();
    let opening = run.state().plants[0].clone();
    let rule = rules
        .allometric_growth
        .rule_for(opening.form, opening.leaf_profile);

    let mut flushed = false;
    let mut previous_reserve = opening.reserve_mol_c;
    for day in 1..=60 {
        let state = run.seek(Tick(start_s + day * 86_400)).unwrap().clone();
        let plant = &state.plants[0];
        let wood = plant.organs.as_ref().unwrap().wood_mol_c;
        let target = rule.target_leaf_area(plant.height_m, wood);
        assert!(
            plant.leaf_area_m2 <= rule.max_leaf_area_m2 * (1.0 + 1e-9),
            "day {day}: leaf area {} above the ceiling {}",
            plant.leaf_area_m2,
            rule.max_leaf_area_m2
        );
        for transfer in &state.seasonal_transfers {
            if let ecosim::living::LeafMovement::Flush {
                reserve_spent_mol_c,
                ..
            } = transfer.movement
            {
                flushed = true;
                assert!(
                    plant.leaf_area_m2 <= target * (1.0 + 1e-9),
                    "day {day}: flushed to {} against a target of {target}",
                    plant.leaf_area_m2
                );
                // Half the reserve was on offer; the target took less.
                assert!(reserve_spent_mol_c < 0.5 * previous_reserve * 0.9);
            }
        }
        previous_reserve = plant.reserve_mol_c;
        let scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
        assert!(state.budget.carbon_residual_mol_c.abs() / scale < 1e-12);
    }
    assert!(flushed, "the spring flush never happened");
}

#[test]
fn drought_deciduous_shallow_grass_dies_back_while_deep_tree_stays_green() {
    let start_s: i64 = 1_717_200_000; // 2024-06-01T00:00:00Z
    // 25 dry hot days, then 15 wet days to recharge surface soil.
    let forcing = daily_forcing(start_s, 40, |d| {
        if d < 25 { (30.0, 0.0) } else { (25.0, 0.025) }
    });

    let scenario = json!({
        "model": MODEL,
        "step_seconds": 86_400,
        "canopy_model": LAYERED_CANOPY_MODEL,
        "water_energy_physiology": {
            "model": PHYSIOLOGY_MODEL,
            "provenance": "A6 drought-deciduous rooting depth test",
            "elevation_m": 100.0
        },
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 32.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
            // Thin 0.25 m surface layer starting fairly dry (40% full), deep 2.75 m moist subsoil (85% full).
            "capacity_m": [0.04],
            "initial_water_m": [0.016],
            "forcing": forcing,
        },
        "soil_profile": {
            "texture": "sandy_loam",
            "source": "Site auger log 2026-06",
            "surface_thickness_m": 0.25,
            "lower": [{
                "thickness_m": 2.75,
                "capacity_m": [0.55],
                "initial_water_m": [0.47],
            }]
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 12.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.5,
        },
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "growth": { "leaf_fraction": 0.30, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.35,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.0001,
            "root_maintenance_per_day": 0.0005,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {},
            "species": [],
        },
        "seasonal_canopy": {
            "model": SEASONAL_CANOPY_MODEL,
            "provenance": "Savanna dry-season grass vs deep-rooted tree",
            "rules": [
                {
                    "form": "grass",
                    "trigger": {
                        "kind": "drought_deciduous",
                        "shed_below_wetness": 0.28,
                        "flush_above_wetness": 0.55
                    },
                    "shed_leaf_fraction": 0.90,
                    "flush_reserve_fraction": 0.40
                },
                {
                    "form": "tree",
                    "trigger": {
                        "kind": "drought_deciduous",
                        "shed_below_wetness": 0.28,
                        "flush_above_wetness": 0.55
                    },
                    "shed_leaf_fraction": 0.90,
                    "flush_reserve_fraction": 0.40
                }
            ]
        },
        "plants": [
            {
                "id": 1, "form": "grass", "east_m": 2.0, "north_m": 5.0,
                "height_m": 0.35, "structural_mol_c": 2.0, "reserve_mol_c": 0.5,
                "rooting_depth_m": 0.25
            },
            {
                "id": 2, "form": "tree", "east_m": 7.0, "north_m": 5.0,
                "height_m": 8.0, "structural_mol_c": 400.0, "reserve_mol_c": 50.0,
                "rooting_depth_m": 3.0
            }
        ],
        "events": [],
    });

    let bytes = serde_json::to_vec(&scenario).unwrap();
    let mut run = Run::from_json(&bytes).unwrap();

    // Verify soil summary and resolved rooting depths.
    let soil = run.site_soil_summary();
    assert_eq!(soil.total_depth_m, Some(3.0));
    assert_eq!(soil.texture.as_deref(), Some("sandy_loam"));
    assert_eq!(soil.source.as_deref(), Some("Site auger log 2026-06"));
    assert!((soil.mean_capacity_mm - 590.0).abs() < 1e-6);

    assert_eq!(
        run.plant_rooting_depth_m(&run.state().plants[0]),
        Some(0.25)
    );
    assert_eq!(run.state().plants[0].root_access.len(), 1);
    assert_eq!(run.plant_rooting_depth_m(&run.state().plants[1]), Some(3.0));
    assert_eq!(run.state().plants[1].root_access.len(), 2);

    // End of dry spell (day 24): shallow grass is dormant while deep-rooted tree stays green.
    let dry = run.seek(Tick(start_s + 24 * 86_400)).unwrap().clone();
    assert!(
        is_plant_dormant(&dry, PlantId(1)),
        "shallow-rooted grass should go drought-dormant"
    );
    assert!(
        !is_plant_dormant(&dry, PlantId(2)),
        "deep-rooted tree tapping moist subsoil should stay green"
    );
    let dry_grass_leaf = dry.plants[0].organs.as_ref().unwrap().leaf_mol_c;

    // After rainstorm (day 39): surface layer recharges and grass flushes out of dormancy.
    let wet = run.seek(Tick(start_s + 39 * 86_400)).unwrap().clone();
    assert!(
        !is_plant_dormant(&wet, PlantId(1)),
        "shallow grass should flush after rain recharges surface soil"
    );
    let wet_grass_leaf = wet.plants[0].organs.as_ref().unwrap().leaf_mol_c;
    assert!(wet_grass_leaf > dry_grass_leaf * 2.0);

    let c_scale = 1.0 + wet.stored_carbon_mol().abs() + wet.budget.assimilation_mol_c.abs();
    let w_scale = 1.0 + wet.total_soil_water_m3().abs() + wet.budget.rain_m3.abs();
    assert!(wet.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
    assert!(wet.budget.water_residual_m3.abs() / w_scale < 1e-12);
}

#[test]
fn rejects_conflicting_root_specs_and_invalid_seasonal_hysteresis() {
    let base = include_str!("../../../data/layered.json");
    let mut doc: serde_json::Value = serde_json::from_str(base).unwrap();
    // Adding rooting_depth_m alongside explicit roots must fail validation.
    doc["plants"][0]["rooting_depth_m"] = json!(1.5);
    assert!(Run::from_json(&serde_json::to_vec(&doc).unwrap()).is_err());

    // A rooting depth below the bottom of the 0.4 m soil must fail, not be cut short.
    let mut too_deep: serde_json::Value = serde_json::from_str(base).unwrap();
    for plant in too_deep["plants"].as_array_mut().unwrap() {
        plant.as_object_mut().unwrap().remove("roots");
        plant["rooting_depth_m"] = json!(0.4);
    }
    assert!(Run::from_json(&serde_json::to_vec(&too_deep).unwrap()).is_ok());
    too_deep["plants"][0]["rooting_depth_m"] = json!(5.0);
    assert!(Run::from_json(&serde_json::to_vec(&too_deep).unwrap()).is_err());

    // Invalid cold-deciduous hysteresis (flush_above_c <= shed_below_c) must fail.
    let mut bad_hysteresis: serde_json::Value = serde_json::from_str(base).unwrap();
    bad_hysteresis["model"] = json!(MODEL);
    bad_hysteresis
        .as_object_mut()
        .unwrap()
        .remove("leaf_m2_per_mol_structural_c");
    bad_hysteresis["organ_allocation"] = json!({
        "initial": { "leaf_fraction": 0.15, "root_fraction": 0.20 },
        "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
        "leaf_m2_per_mol_leaf_c": 0.30,
        "one_sided_leaf_m2_per_crown_m2": 3.0,
        "wood_maintenance_per_day": 0.0001,
        "root_maintenance_per_day": 0.0005,
        "construction_yield": 0.75
    });
    bad_hysteresis["seasonal_canopy"] = json!({
        "model": SEASONAL_CANOPY_MODEL,
        "provenance": "Invalid hysteresis test",
        "rules": [{
            "form": "tree",
            "trigger": {
                "kind": "cold_deciduous",
                "shed_below_c": 10.0,
                "flush_above_c": 8.0
            },
            "shed_leaf_fraction": 0.9,
            "flush_reserve_fraction": 0.3
        }]
    });
    assert!(Run::from_json(&serde_json::to_vec(&bad_hysteresis).unwrap()).is_err());
}
