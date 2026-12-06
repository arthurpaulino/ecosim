//! Verification of `topographic-runoff`: downhill overland run-on, subsurface lateral drainage,
//! hillslope moisture gradients (valley wetter than ridge), flat-terrain equivalence, and strict
//! water/carbon conservation across both bucket and layered soil profiles.
use ecosim::living::Run;
use serde_json::json;

fn sloped_hillside_scenario(with_runoff: bool, sloped: bool, layered: bool) -> Vec<u8> {
    let cols = 5_usize;
    let rows = 5_usize;
    let n = cols * rows;
    // Vertices: (cols+1) x (rows+1) = 6 x 6. Slope descends smoothly from west (col 0: 8 m) to east (col 5: 0 m).
    let mut vertices = Vec::with_capacity((cols + 1) * (rows + 1));
    for _r in 0..=rows {
        for c in 0..=cols {
            let z = if sloped { (cols - c) as f64 * 1.6 } else { 0.0 };
            vertices.push(z);
        }
    }
    let start = 1_704_067_200_i64;
    // Day 1: intense storm (25 mm) -> triggers overland run-on & lateral flow; Days 2-7: dry weather.
    let mut scene = json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.0, "longitude_deg": -53.0 },
            "grid": { "columns": cols, "rows": rows, "width_m": 4.0 },
            "capacity_m": vec![0.02; n],
            "initial_water_m": vec![0.014; n],
            "forcing": [
                {
                    "start": start,
                    "end": start + 86400,
                    "direct_normal_ppfd": 450.0,
                    "diffuse_horizontal_ppfd": 120.0,
                    "rain_m": 0.025,
                    "wind_east_m_s": 1.0,
                    "wind_north_m_s": 0.0,
                    "air": { "dry_bulb_k": 295.15, "relative_humidity": 0.75 }
                },
                {
                    "start": start + 86400,
                    "end": start + 7 * 86400,
                    "direct_normal_ppfd": 850.0,
                    "diffuse_horizontal_ppfd": 140.0,
                    "rain_m": 0.0,
                    "wind_east_m_s": 1.2,
                    "wind_north_m_s": 0.0,
                    "air": { "dry_bulb_k": 299.15, "relative_humidity": 0.55 }
                }
            ],
            "geometry": {
                "model": "site-beam-visibility",
                "provenance": "Synthetic hillslope test",
                "terrain": {
                    "grid": { "columns": cols, "rows": rows, "width_m": 4.0 },
                    "vertex_up_m": vertices
                },
                "buildings": []
            }
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0
        },
        "water_m3_per_mol_gross_c": 0.012,
        "growth_fraction": 0.65,
        "canopy_model": "two-leaf-canopy",
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.50 },
            "leaf_m2_per_mol_leaf_c": 2.0,
            "one_sided_leaf_m2_per_crown_m2": 2.0,
            "wood_maintenance_per_day": 0.00035,
            "root_maintenance_per_day": 0.002,
            "construction_yield": 0.75
        },
        "water_energy_physiology": {
            "model": "water-energy-physiology",
            "elevation_m": 500.0,
            "provenance": "Hillslope conservation test"
        },
        "plants": [
            { "id": 1, "form": "tree", "east_m": 2.0,  "north_m": 10.0, "height_m": 2.5, "structural_mol_c": 2.0, "reserve_mol_c": 0.25 },
            { "id": 2, "form": "tree", "east_m": 18.0, "north_m": 10.0, "height_m": 2.5, "structural_mol_c": 2.0, "reserve_mol_c": 0.25 }
        ],
        "events": []
    });
    if with_runoff {
        scene["topographic_runoff"] = json!({
            "model": "topographic-runoff",
            "provenance": "Unit test multi-direction hillslope routing",
            "surface_runoff_fraction": 0.80,
            "lateral_drainage_per_day": 0.15,
            "field_capacity_fraction": 0.45
        });
    }
    if layered {
        scene["soil_profile"] = json!({
            "texture": "loam",
            "source": "Synthetic layered hillslope test",
            "surface_thickness_m": 0.3,
            "lower": [
                {
                    "thickness_m": 1.2,
                    "capacity_m": vec![0.08; n],
                    "initial_water_m": vec![0.04; n]
                }
            ]
        });
        for p in scene["plants"].as_array_mut().unwrap() {
            p["rooting_depth_m"] = json!(1.2);
        }
    }
    serde_json::to_vec(&scene).unwrap()
}

#[test]
fn hillslope_runoff_wets_valley_over_ridge_and_conserves_water() {
    let mut run = Run::from_json(&sloped_hillside_scenario(true, true, false)).unwrap();
    assert!(run.has_topographic_runoff());
    assert!(run.component_hashes().contains_key("topographic-runoff"));
    let end = run.garden().end_exclusive();
    let state = run.seek(end).unwrap();

    // Row 2: col 0 (cell 10) is ridge top (elev ~7.2 m); col 4 (cell 14) is valley bottom (elev ~0.8 m).
    let ridge_water = state.soil_m3[10];
    let valley_water = state.soil_m3[14];
    assert!(
        valley_water > ridge_water + 1e-3,
        "expected valley ({valley_water:.5} m³) to hold more soil water than ridge ({ridge_water:.5} m³)"
    );
    assert!(
        state.budget.water_residual_m3.abs() < 1e-10,
        "water residual {}",
        state.budget.water_residual_m3
    );
    assert!(
        state.budget.carbon_residual_mol_c.abs() < 1e-10,
        "carbon residual {}",
        state.budget.carbon_residual_mol_c
    );
}

#[test]
fn flat_terrain_matches_vertical_hydrology_and_layered_conserves() {
    let mut flat_with = Run::from_json(&sloped_hillside_scenario(true, false, false)).unwrap();
    let mut flat_without = Run::from_json(&sloped_hillside_scenario(false, false, false)).unwrap();
    let end = flat_with.garden().end_exclusive();
    let s1 = flat_with.seek(end).unwrap();
    let s2 = flat_without.seek(end).unwrap();
    for (a, b) in s1.soil_m3.iter().zip(&s2.soil_m3) {
        assert!((a - b).abs() < 1e-12);
    }

    // Layered soil with topographic runoff strictly conserves water and routes runoff into valley.
    let mut layered = Run::from_json(&sloped_hillside_scenario(true, true, true)).unwrap();
    let ls = layered.seek(end).unwrap();
    assert!(ls.soil_m3[14] > ls.soil_m3[10]);
    assert!(
        ls.budget.water_residual_m3.abs() < 1e-10,
        "layered water residual {}",
        ls.budget.water_residual_m3
    );
    assert!(ls.budget.carbon_residual_mol_c.abs() < 1e-10);
}
