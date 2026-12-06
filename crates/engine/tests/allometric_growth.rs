use ecosim::{
    Tick,
    living::{BIOMECHANICAL_GROWTH_MODEL, Form, Run},
};
use serde_json::json;

fn allometric_scenario_json(days: i64) -> Vec<u8> {
    let start = 1_704_067_200_i64; // 2024-01-01T00:00:00Z
    let step = 86_400_i64;
    let forcing: Vec<_> = (0..days)
        .map(|d| {
            json!({
                "start": start + d * step,
                "end": start + (d + 1) * step,
                "direct_normal_ppfd": 520.0,
                "diffuse_horizontal_ppfd": 140.0,
                "rain_m": 0.006,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "model": "living-garden",
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -23.31, "longitude_deg": -51.16 },
            "grid": { "columns": 6, "rows": 1, "width_m": 4.0 },
            "capacity_m": [0.42, 0.42, 0.42, 0.42, 0.42, 0.42],
            "initial_water_m": [0.34, 0.34, 0.34, 0.34, 0.34, 0.34],
            "forcing": forcing,
        },
        "step_seconds": step,
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0,
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "growth": { "leaf_fraction": 0.30, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.40,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.0005,
            "root_maintenance_per_day": 0.0020,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {},
            "species": [],
        },
        "plants": [
            { "id": 1, "form": "tree", "east_m": 2.0, "north_m": 2.0, "height_m": 2.0, "structural_mol_c": 40.0, "reserve_mol_c": 4.0 },
            { "id": 2, "form": "palm", "east_m": 6.0, "north_m": 2.0, "height_m": 1.8, "structural_mol_c": 25.0, "reserve_mol_c": 2.5 },
            { "id": 3, "form": "sunflower", "east_m": 10.0, "north_m": 2.0, "height_m": 0.4, "structural_mol_c": 0.8, "reserve_mol_c": 0.1 },
            { "id": 4, "form": "bean", "east_m": 14.0, "north_m": 2.0, "height_m": 0.35, "structural_mol_c": 0.6, "reserve_mol_c": 0.1 },
            { "id": 5, "form": "sensitive", "east_m": 18.0, "north_m": 2.0, "height_m": 0.2, "structural_mol_c": 0.3, "reserve_mol_c": 0.05 },
            { "id": 6, "form": "grass", "east_m": 22.0, "north_m": 2.0, "height_m": 0.15, "structural_mol_c": 0.25, "reserve_mol_c": 0.04 },
            { "id": 7, "form": "shrub", "east_m": 23.0, "north_m": 2.0, "height_m": 0.6, "structural_mol_c": 1.4, "reserve_mol_c": 0.2 },
        ],
        "events": [],
    }))
    .unwrap()
}

#[test]
fn all_seven_forms_stay_within_allometric_bounds_and_conserve_mass() {
    let days = 365 * 4;
    let bytes = allometric_scenario_json(days);
    let mut run = Run::from_json(&bytes).expect("valid allometric scenario");
    let end = Tick(1_704_067_200 + days * 86_400);
    let state = run.seek(end).expect("4-year seek succeeds");

    let expected_limits = [
        (Form::Tree, 25.0, 120.0),
        (Form::Palm, 12.0, 22.0),
        (Form::Sunflower, 2.2, 1.2),
        (Form::Bean, 2.4, 1.5),
        (Form::Sensitive, 0.75, 0.45),
        (Form::Grass, 0.55, 0.40),
        (Form::Shrub, 4.5, 14.0),
    ];

    for (plant, (form, max_h, max_la)) in state.plants.iter().zip(expected_limits) {
        assert_eq!(plant.form, form);
        assert!(
            plant.height_m > 0.0 && plant.height_m <= max_h,
            "{form:?} height {:.3} exceeded max {max_h}",
            plant.height_m
        );
        assert!(
            plant.leaf_area_m2 > 0.0 && plant.leaf_area_m2 <= max_la * 1.01,
            "{form:?} leaf area {:.3} exceeded max {max_la}",
            plant.leaf_area_m2
        );
        let organs = plant.organs.as_ref().expect("organ pools");
        assert!(
            organs.shed_to_litter_mol_c > 0.0,
            "{form:?} should shed leaf litter over 4 years"
        );
    }

    assert!(
        state.budget.carbon_residual_mol_c.abs() < 1e-9,
        "carbon residual too large: {}",
        state.budget.carbon_residual_mol_c
    );
    assert!(
        state.budget.water_residual_m3.abs() < 1e-9,
        "water residual too large: {}",
        state.budget.water_residual_m3
    );

    let hashes = run.component_hashes();
    assert!(hashes.contains_key(BIOMECHANICAL_GROWTH_MODEL));

    let balances = run
        .interval_balance(Tick(1_704_067_200), end)
        .expect("balances close");
    let residual = |ledger: &str| {
        balances["balances"][ledger]["residual"]
            .as_f64()
            .unwrap()
            .abs()
    };
    assert!(residual("carbon_mol_c") < 1e-9);
    assert!(residual("water_m3") < 1e-9);
}

#[test]
fn rejects_allometric_growth_without_organ_allocation() {
    let start = 1_704_067_200_i64;
    let step = 86_400_i64;
    let bytes = serde_json::to_vec(&json!({
        "model": "living-garden",
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 0.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 4.0 },
            "capacity_m": [0.35],
            "initial_water_m": [0.25],
            "forcing": [{
                "start": start,
                "end": start + step,
                "direct_normal_ppfd": 300.0,
                "diffuse_horizontal_ppfd": 100.0,
                "rain_m": 0.002,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            }],
        },
        "step_seconds": step,
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 15.0,
            "curvature": 0.7,
            "dark_respiration_umol_co2_m2_s": 1.0,
        },
        "leaf_m2_per_mol_structural_c": 0.5,
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.5,
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {},
            "species": [],
        },
        "plants": [{ "id": 1, "form": "grass", "east_m": 2.0, "north_m": 2.0, "height_m": 0.2, "structural_mol_c": 0.3, "reserve_mol_c": 0.05 }],
        "events": [],
    }))
    .unwrap();
    assert!(Run::from_json(&bytes).is_err());
}

/// One tree of 2 m with 20 mol of wood, 10 mol of leaf and 10 mol of fine root.
fn one_tree(model: &str, rule: serde_json::Value) -> Vec<u8> {
    let mut doc: serde_json::Value =
        serde_json::from_slice(&allometric_scenario_json(365)).unwrap();
    doc["allometric_growth"]["model"] = serde_json::json!(model);
    doc["allometric_growth"]["forms"] = serde_json::json!({ "tree": rule });
    doc["plants"].as_array_mut().unwrap().truncate(1);
    serde_json::to_vec(&doc).unwrap()
}

/// A tree already at its height ceiling, with a leaf target it already meets.
fn rule_at_the_ceiling() -> serde_json::Value {
    serde_json::json!({
        "max_height_m": 2.0,
        "max_leaf_area_m2": 4.0,
        "height_exponent": 0.30,
        "leaf_area_exponent": 1.85,
        "root_to_leaf_ratio": 0.80,
        "leaf_turnover_per_day": 0.0018,
        "root_turnover_per_day": 0.0020,
        "max_reserve_fraction": 0.25,
    })
}

fn wood_after_a_year(bytes: &[u8]) -> (f64, f64, Run) {
    let mut run = Run::from_json(bytes).expect("valid scenario");
    let state = run
        .seek(Tick(1_704_067_200 + 365 * 86_400))
        .expect("one-year seek");
    let tree = &state.plants[0];
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-9);
    (
        tree.organs.as_ref().expect("organ pools").wood_mol_c,
        tree.leaf_area_m2,
        run,
    )
}

#[test]
fn wood_keeps_building_at_the_height_ceiling() {
    let (open, _, run) =
        wood_after_a_year(&one_tree(BIOMECHANICAL_GROWTH_MODEL, rule_at_the_ceiling()));
    assert!(open > 20.0 + 1e-3, "built no wood at ceiling: {open}");
    let hashes = run.component_hashes();
    assert!(hashes.contains_key(BIOMECHANICAL_GROWTH_MODEL));
}

#[test]
fn leaf_target_from_wood_bounds_leaf_area() {
    let mut rule = rule_at_the_ceiling();
    rule["max_leaf_area_m2"] = serde_json::json!(120.0);
    rule["leaf_area_from_wood"] = serde_json::json!({ "coefficient_m2": 0.3, "exponent": 0.7 });
    let (wood, leaf_area, _) = wood_after_a_year(&one_tree(BIOMECHANICAL_GROWTH_MODEL, rule));
    // The opening 4 m² of leaf exceed the target of about 2.4 m² and fall towards it; new
    // leaf is built only up to the target.
    let target = 0.3 * wood.powf(0.7);
    assert!(
        leaf_area > 0.0 && leaf_area <= target * 1.02,
        "{leaf_area} vs {target}"
    );
}

/// A 12 m tree at its height ceiling, alone in a 10 m cell, through eight years of weather
/// with a dim season, in six-hour steps so that nights draw on the reserve. Its leaf area is
/// capped, and what its leaves fix in a year is close to the respiration due.
fn tree_at_its_ceiling_through_dark_seasons(model: &str) -> Vec<u8> {
    let start = 1_704_067_200_i64;
    let forcing: Vec<serde_json::Value> = (0..8 * 365)
        .map(|d| {
            let season = (2.0 * std::f64::consts::PI * d as f64 / 365.0).cos();
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 500.0 + 450.0 * season,
                "diffuse_horizontal_ppfd": 150.0 + 100.0 * season,
                "rain_m": 0.004,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "model": "living-garden",
        "step_seconds": 21_600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 35.0, "longitude_deg": 0.0 },
            "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
            "capacity_m": [0.30],
            "initial_water_m": [0.25],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 5.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0,
        },
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.02, "root_fraction": 0.02 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.40,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.00035,
            "root_maintenance_per_day": 0.002,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": model,
            "forms": { "tree": {
                "max_height_m": 12.5,
                "max_leaf_area_m2": 30.0,
                "height_exponent": 0.30,
                "leaf_area_exponent": 1.85,
                "root_to_leaf_ratio": 0.80,
                "leaf_turnover_per_day": 0.0018,
                "root_turnover_per_day": 0.0020,
                "max_reserve_fraction": 0.25,
            } },
            "species": [],
        },
        "plants": [{
            "id": 1, "form": "tree", "east_m": 5.0, "north_m": 5.0,
            "height_m": 12.0, "structural_mol_c": 5000.0, "reserve_mol_c": 625.0
        }],
        "events": [],
    }))
    .unwrap()
}

/// Lowest reserve share of structure over the run after the first year, the respiration
/// left unpaid, and closing wood carbon.
fn reserve_record(model: &str) -> (f64, f64, f64) {
    let start = 1_704_067_200_i64;
    let mut run = Run::from_json(&tree_at_its_ceiling_through_dark_seasons(model)).unwrap();
    let mut lowest = f64::INFINITY;
    for day in (365..=8 * 365).step_by(5) {
        let state = run.seek(Tick(start + day * 86_400)).unwrap();
        let tree = &state.plants[0];
        lowest = lowest.min(tree.reserve_mol_c / tree.structural_mol_c);
        assert!(state.budget.carbon_residual_mol_c.abs() < 1e-8);
    }
    let tree = &run.state().plants[0];
    (
        lowest,
        tree.unmet_respiration_mol_c,
        tree.organs.as_ref().unwrap().wood_mol_c,
    )
}

#[test]
fn reserve_buffer_keeps_respiration_funded_through_dark_seasons() {
    let (low, unpaid, wood) = reserve_record(BIOMECHANICAL_GROWTH_MODEL);
    // Growth draws wood only above the 50% reserve buffer, so nights and dim seasons
    // stay well above the survival floor and all maintenance respiration is paid.
    assert!(low >= 0.08, "reserve fell too low: {low}");
    assert_eq!(unpaid, 0.0);
    assert!(wood > 0.0);
    let run = Run::from_json(&tree_at_its_ceiling_through_dark_seasons(
        BIOMECHANICAL_GROWTH_MODEL,
    ))
    .unwrap();
    let hashes = run.component_hashes();
    assert!(hashes.contains_key(BIOMECHANICAL_GROWTH_MODEL));
}

#[test]
fn accepts_leaf_target_from_wood_and_refuses_unknown_models() {
    let mut rule = rule_at_the_ceiling();
    rule["max_leaf_area_m2"] = serde_json::json!(120.0);
    rule["leaf_area_from_wood"] = serde_json::json!({ "coefficient_m2": 0.3, "exponent": 0.7 });
    assert!(Run::from_json(&one_tree(BIOMECHANICAL_GROWTH_MODEL, rule.clone())).is_ok());
    for bad in ["unknown-allometric-growth", "allometric-growth-invalid"] {
        assert!(Run::from_json(&one_tree(bad, rule.clone())).is_err());
    }
}

#[test]
fn biomechanical_sapwood_two_leaf_and_drought_conserve_mass() {
    use ecosim::living::{PHYSIOLOGY_MODEL, TWO_LEAF_CANOPY_MODEL};
    let start = 1_704_067_200_i64;
    let step = 3_600_i64;
    let days = 180;
    let forcing: Vec<_> = (0..days)
        .map(|d| {
            // 90 wet days followed by 60 dry days and 30 recovery days.
            let rain = if (90..150).contains(&d) { 0.0 } else { 0.006 };
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1200.0,
                "diffuse_horizontal_ppfd": 200.0,
                "air": { "dry_bulb_k": 298.15, "relative_humidity": 0.65 },
                "rain_m": rain,
                "wind_east_m_s": 1.5,
                "wind_north_m_s": 0.0,
            })
        })
        .collect();
    let bytes = serde_json::to_vec(&json!({
        "model": "living-garden",
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.7, "longitude_deg": -53.1 },
            "grid": { "columns": 1, "rows": 1, "width_m": 2.5 },
            "capacity_m": [0.18],
            "initial_water_m": [0.16],
            "forcing": forcing,
        },
        "step_seconds": step,
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0,
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "canopy_model": TWO_LEAF_CANOPY_MODEL,
        "water_energy_physiology": {
            "model": PHYSIOLOGY_MODEL,
            "provenance": "integration test"
        },
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.15, "root_fraction": 0.15 },
            "growth": { "leaf_fraction": 0.30, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.40,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.00035,
            "root_maintenance_per_day": 0.0020,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {},
            "species": [],
        },
        "plants": [{
            "id": 1, "form": "tree", "east_m": 1.25, "north_m": 1.25,
            "height_m": 0.4, "structural_mol_c": 1.3, "reserve_mol_c": 0.25
        }],
        "events": [],
    }))
    .unwrap();

    let mut run = Run::from_json(&bytes).unwrap();
    // Exact continuity at t = 0.
    assert!((run.state().plants[0].height_m - 0.4).abs() < 1e-12);

    let s_wet = run.seek(Tick(start + 90 * 86_400)).unwrap().clone();
    assert!(
        s_wet.plants[0].height_m > 0.6,
        "expected vigorous wet sapling height growth, got {:.3} m",
        s_wet.plants[0].height_m
    );

    let s_end = run.seek(Tick(start + days * 86_400)).unwrap().clone();
    assert!(s_end.budget.carbon_residual_mol_c.abs() < 1e-10);
    assert!(s_end.budget.water_residual_m3.abs() < 1e-10);
    let hashes = run.component_hashes();
    assert!(hashes.contains_key(PHYSIOLOGY_MODEL));
    assert!(hashes.contains_key(TWO_LEAF_CANOPY_MODEL));
    assert!(hashes.contains_key(BIOMECHANICAL_GROWTH_MODEL));
}
