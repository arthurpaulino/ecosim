//! End-to-end integration and conservation tests for the new biological mechanisms:
//! - `physiological-mortality` (carbon starvation, hydraulic failure, frost dieback & kill)
//! - `nitrogen-limitation` (stoichiometric root N uptake, symbiotic N fixation, foliar N scaling)
//! - `crown-plasticity` (post-pruning `CrownSurvey` regrowth, building & neighbour shyness, fork isolation)
//! - `seasonal-canopy` `RadiationFlush` (tropical evergreen sunlit dry-season leaf exchange)
use ecosim::{
    Tick,
    living::{
        BIOMECHANICAL_GROWTH_MODEL, CROWN_PLASTICITY_MODEL, NITROGEN_LIMITATION_MODEL,
        PHYSIOLOGICAL_MORTALITY_MODEL, PHYSIOLOGY_MODEL, Run, SEASONAL_CANOPY_MODEL,
        TWO_LEAF_CANOPY_MODEL,
    },
};
use serde_json::json;

fn base_scenario(
    days: i64,
    forcing_fn: impl Fn(i64) -> serde_json::Value,
    plants: serde_json::Value,
    events: serde_json::Value,
) -> serde_json::Value {
    let start = 1_704_067_200_i64;
    let forcing: Vec<_> = (0..days).map(forcing_fn).collect();
    let _ = start;
    json!({
        "model": "living-garden",
        "step_seconds": 86_400,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.7, "longitude_deg": -53.1 },
            "grid": { "columns": 4, "rows": 4, "width_m": 4.0 },
            "capacity_m": vec![0.35; 16],
            "initial_water_m": vec![0.30; 16],
            "forcing": forcing,
        },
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
            "provenance": "biology mechanisms integration test"
        },
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.20, "root_fraction": 0.20 },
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
        "plants": plants,
        "events": events,
    })
}

#[test]
fn physiological_mortality_kills_starved_plants_and_handles_frost_dieback_with_exact_conservation()
{
    let start = 1_704_067_200_i64;
    // 1. Carbon starvation in total darkness -> mortality & exact mass/stem conservation.
    let mut dark = base_scenario(
        120,
        |d| {
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 0.0,
                "diffuse_horizontal_ppfd": 0.0,
                "air": { "dry_bulb_k": 298.15, "relative_humidity": 0.75 },
                "rain_m": 0.005,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        },
        json!([{
            "id": 1, "form": "tree", "east_m": 2.0, "north_m": 2.0,
            "height_m": 1.2, "structural_mol_c": 12.0, "reserve_mol_c": 0.5
        }]),
        json!([]),
    );
    dark["physiological_mortality"] = json!({
        "model": PHYSIOLOGICAL_MORTALITY_MODEL,
        "provenance": "starvation test",
        "starvation_kill_days": 15.0,
        "hydraulic_kill_days": 45.0,
        "dieback_fraction": 0.35
    });
    let mut run = Run::from_json(&serde_json::to_vec(&dark).unwrap()).unwrap();
    let end = run.seek(Tick(start + 120 * 86_400)).unwrap();
    assert!(end.plants.is_empty(), "starved tree should die in darkness");
    assert!(end.budget.carbon_residual_mol_c.abs() < 1e-8);
    assert!(end.budget.water_residual_m3.abs() < 1e-8);
    let balances = run
        .interval_balance(Tick(start), Tick(start + 120 * 86_400))
        .unwrap();
    let b = &balances["balances"];
    assert!(b["carbon_mol_c"]["residual"].as_f64().unwrap().abs() < 1e-10);
    assert_eq!(
        b["living_stems"]["outputs"]["census_deaths"]["difference"].as_f64(),
        Some(1.0)
    );
    assert_eq!(b["living_stems"]["residual"].as_f64(), Some(0.0));

    // 2. Frost snap triggers foliage shed + tip wood dieback + height drop, then recovery.
    let mut frost = base_scenario(
        180,
        |d| {
            let temp_k = if (60..63).contains(&d) {
                271.15 // -2 °C frost snap
            } else {
                296.15 // +23 °C warm growing weather
            };
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1100.0,
                "diffuse_horizontal_ppfd": 200.0,
                "air": { "dry_bulb_k": temp_k, "relative_humidity": 0.70 },
                "rain_m": 0.005,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        },
        json!([{
            "id": 1, "form": "tree", "east_m": 2.0, "north_m": 2.0,
            "height_m": 1.5, "structural_mol_c": 15.0, "reserve_mol_c": 3.0
        }]),
        json!([]),
    );
    frost["physiological_mortality"] = json!({
        "model": PHYSIOLOGICAL_MORTALITY_MODEL,
        "provenance": "Parana frost test",
        "frost_damage_c": 0.0,
        "frost_kill_c": -6.0,
        "frost_leaf_shed_fraction": 0.65,
        "frost_wood_dieback_fraction": 0.30
    });
    let mut frun = Run::from_json(&serde_json::to_vec(&frost).unwrap()).unwrap();
    let pre = frun.seek(Tick(start + 59 * 86_400)).unwrap().clone();
    let post = frun.seek(Tick(start + 62 * 86_400)).unwrap().clone();
    let rec = frun.seek(Tick(start + 180 * 86_400)).unwrap().clone();
    assert_eq!(post.plants.len(), 1);
    assert!(
        post.plants[0].leaf_area_m2 < pre.plants[0].leaf_area_m2 * 0.5,
        "frost should shed foliage ({:.2} -> {:.2})",
        pre.plants[0].leaf_area_m2,
        post.plants[0].leaf_area_m2
    );
    assert!(
        post.plants[0].height_m < pre.plants[0].height_m,
        "frost tip dieback should reduce height ({:.2} -> {:.2})",
        pre.plants[0].height_m,
        post.plants[0].height_m
    );
    assert!(post.plants[0].bio_state.as_ref().unwrap().frost_events >= 2);
    assert!(
        rec.plants[0].height_m > post.plants[0].height_m,
        "surviving tree should regrow after warm weather returns"
    );
    assert!(rec.budget.carbon_residual_mol_c.abs() < 1e-10);
}

#[test]
fn nitrogen_limitation_constrains_low_n_plants_and_symbiotic_fixer_conserves_nitrogen() {
    let start = 1_704_067_200_i64;
    let mut s = base_scenario(
        180,
        |d| {
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1200.0,
                "diffuse_horizontal_ppfd": 200.0,
                "air": { "dry_bulb_k": 298.15, "relative_humidity": 0.70 },
                "rain_m": 0.005,
                "wind_east_m_s": 1.2,
                "wind_north_m_s": 0.0,
            })
        },
        json!([
            {
                "id": 1, "form": "tree", "east_m": 2.0, "north_m": 2.0,
                "height_m": 1.0, "structural_mol_c": 10.0, "reserve_mol_c": 2.0
            },
            {
                "id": 2, "form": "tree", "east_m": 10.0, "north_m": 2.0,
                "height_m": 1.0, "structural_mol_c": 10.0, "reserve_mol_c": 2.0
            }
        ]),
        json!([{
            "at": start + 86_400,
            "sequence": 1,
            "action": {
                "kind": "nitrogen",
                "flow": { "process": "apply", "east_m": 10.0, "north_m": 2.0, "mg_n": 100 }
            }
        }]),
    );
    s["nitrogen_limitation"] = json!({
        "model": NITROGEN_LIMITATION_MODEL,
        "provenance": "degraded Latosol N-fixer contrast",
        "min_photosynthesis_factor": 0.35,
        "fixers": [{ "plant_id": 1, "mg_n_per_mol_c_assimilated": 220.0 }]
    });
    let mut run = Run::from_json(&serde_json::to_vec(&s).unwrap()).unwrap();
    let end = run.seek(Tick(start + 180 * 86_400)).unwrap();
    let fixer = &end.plants[0];
    let non_fixer = &end.plants[1];
    assert!(
        fixer.height_m > non_fixer.height_m * 1.25,
        "N-fixer ({:.2} m) should outgrow N-starved neighbour ({:.2} m)",
        fixer.height_m,
        non_fixer.height_m
    );
    assert!(
        fixer.bio_state.as_ref().unwrap().nitrogen_factor
            > non_fixer.bio_state.as_ref().unwrap().nitrogen_factor + 0.3
    );
    assert!(end.nitrogen.as_ref().unwrap().fixed_mg_n > 0);
    let bal = run
        .interval_balance(Tick(start), Tick(start + 180 * 86_400))
        .unwrap();
    let b = &bal["balances"];
    assert_eq!(b["tracked_nitrogen_mg"]["residual"].as_f64(), Some(0.0));
    assert!(b["carbon_mol_c"]["residual"].as_f64().unwrap().abs() < 1e-10);
}

#[test]
fn crown_plasticity_regrows_pruned_crown_respects_buildings_and_neighbours_and_isolates_forks() {
    let start = 1_704_067_200_i64;
    let mut s = base_scenario(
        730,
        |d| {
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1200.0,
                "diffuse_horizontal_ppfd": 200.0,
                "air": { "dry_bulb_k": 297.15, "relative_humidity": 0.70 },
                "rain_m": 0.005,
                "wind_east_m_s": 1.2,
                "wind_north_m_s": 0.0,
            })
        },
        json!([
            {
                "id": 1, "form": "tree", "east_m": 6.0, "north_m": 8.0,
                "height_m": 4.5, "structural_mol_c": 180.0, "reserve_mol_c": 30.0,
                "crown_survey": {
                    "taxon": "Schinus terebinthifolia",
                    "source": "synthetic courtyard tree",
                    "north_m": 2.5, "east_m": 2.5, "south_m": 2.5, "west_m": 2.5,
                    "clearance_m": 1.0
                }
            },
            {
                "id": 2, "form": "tree", "east_m": 9.8, "north_m": 8.0,
                "height_m": 5.0, "structural_mol_c": 220.0, "reserve_mol_c": 35.0,
                "crown_survey": {
                    "taxon": "Schinus terebinthifolia",
                    "source": "east neighbour",
                    "north_m": 2.0, "east_m": 2.0, "south_m": 2.0, "west_m": 2.0,
                    "clearance_m": 1.2
                }
            }
        ]),
        json!([{
            "at": start + 10 * 86_400,
            "sequence": 1,
            "action": {
                "kind": "prune_crown",
                "plant": 1,
                "clearance_m": 2.3,
                "north_m": 0.8, "east_m": 0.8, "south_m": 0.8, "west_m": 0.8
            }
        }]),
    );
    // North building face at y = 9.5 m -> max allowed north reach from y = 8.0 m is 1.5 - 0.25 = 1.25 m.
    s["environment"]["geometry"] = json!({
        "model": "site-beam-visibility",
        "provenance": "courtyard north facade test",
        "buildings": [{ "min_enu_m": [0.0, 9.5, 0.0], "max_enu_m": [16.0, 12.0, 8.0] }]
    });
    s["crown_plasticity"] = json!({
        "model": CROWN_PLASTICITY_MODEL,
        "provenance": "courtyard regrowth & shyness test",
        "regrowth_rate_per_year": 0.8,
        "wall_clearance_m": 0.25,
        "neighbour_gap_m": 0.30,
        "shade_avoidance_strength": 0.20
    });

    let mut run = Run::from_json(&serde_json::to_vec(&s).unwrap()).unwrap();
    let after_prune = run.seek(Tick(start + 10 * 86_400)).unwrap().clone();
    let mut fork = run.fork(Tick(start + 10 * 86_400)).unwrap();
    let end = run.seek(Tick(start + 730 * 86_400)).unwrap().clone();
    let c0 = after_prune.plants[0].crown_survey.as_ref().unwrap();
    let c1 = end.plants[0].crown_survey.as_ref().unwrap();

    // Open south & west sides regrow substantially past pruned 0.8 m.
    assert!(
        c1.south_m > c0.south_m + 0.35,
        "south reach should regrow: {:.2} -> {:.2}",
        c0.south_m,
        c1.south_m
    );
    assert!(
        c1.west_m > c0.west_m + 0.35,
        "west reach should regrow: {:.2} -> {:.2}",
        c0.west_m,
        c1.west_m
    );
    // Building crown-shyness caps north reach strictly <= 1.25 m (9.5 - 8.0 - 0.25).
    assert!(
        c1.north_m <= 1.25 + 1e-9,
        "north reach violated building clearance: {:.3}",
        c1.north_m
    );
    // Neighbour crown-shyness keeps east reach strictly <= open west reach.
    assert!(
        c1.east_m <= c1.west_m + 1e-9,
        "east reach ({:.2}) should stay shy of neighbour vs west ({:.2})",
        c1.east_m,
        c1.west_m
    );
    // Fork isolation: fork still holds the pre-regrowth pruned crown survey.
    let cf = fork.seek(Tick(start + 10 * 86_400)).unwrap().plants[0]
        .crown_survey
        .as_ref()
        .unwrap();
    assert!((cf.south_m - 0.8).abs() < 1e-9);
    assert!(end.budget.carbon_residual_mol_c.abs() < 1e-8);
    assert!(end.budget.water_residual_m3.abs() < 1e-8);
}

#[test]
fn crown_plasticity_uses_terrain_elevation_when_checking_building_clearance() {
    let start = 1_704_067_200_i64;
    let make_scene = |building_z: [f64; 2]| {
        let mut s = base_scenario(
            730,
            |d| {
                json!({
                    "start": start + d * 86_400,
                    "end": start + (d + 1) * 86_400,
                    "direct_normal_ppfd": 1200.0,
                    "diffuse_horizontal_ppfd": 200.0,
                    "air": { "dry_bulb_k": 297.15, "relative_humidity": 0.70 },
                    "rain_m": 0.005,
                    "wind_east_m_s": 1.2,
                    "wind_north_m_s": 0.0,
                })
            },
            json!([{
                "id": 1, "form": "tree", "east_m": 6.0, "north_m": 8.0,
                "height_m": 4.5, "structural_mol_c": 180.0, "reserve_mol_c": 30.0,
                "crown_survey": {
                    "taxon": "Schinus terebinthifolia",
                    "source": "elevated terrace tree",
                    "north_m": 2.5, "east_m": 2.5, "south_m": 2.5, "west_m": 2.5,
                    "clearance_m": 1.0
                }
            }]),
            json!([{
                "at": start + 10 * 86_400,
                "sequence": 1,
                "action": {
                    "kind": "prune_crown",
                    "plant": 1,
                    "clearance_m": 2.3,
                    "north_m": 0.5, "east_m": 0.5, "south_m": 0.5, "west_m": 0.5
                }
            }]),
        );
        // Uniform 6.0 m elevated terrace: tree crown occupies absolute Up 8.3..10.5 m.
        // Building south wall at y = 9.0 m -> 1.0 m north of stem -> clearance cap = 0.75 m.
        s["environment"]["geometry"] = json!({
            "model": "site-beam-visibility",
            "provenance": "elevated terrace clearance test",
            "terrain": {
                "grid": { "columns": 4, "rows": 4, "width_m": 4.0 },
                "vertex_up_m": vec![6.0; 25],
            },
            "buildings": [{
                "min_enu_m": [0.0, 9.0, building_z[0]],
                "max_enu_m": [16.0, 12.0, building_z[1]]
            }]
        });
        s["crown_plasticity"] = json!({
            "model": CROWN_PLASTICITY_MODEL,
            "provenance": "elevated terrace clearance test",
            "regrowth_rate_per_year": 0.8,
            "wall_clearance_m": 0.25,
            "neighbour_gap_m": 0.30,
            "shade_avoidance_strength": 0.20
        });
        s
    };

    // Low building below the terrace (roof at 4.0 m < stem base 6.0 m) must NOT block north regrowth.
    let low_scene = make_scene([0.0, 4.0]);
    let mut low_run = Run::from_json(&serde_json::to_vec(&low_scene).unwrap()).unwrap();
    let low_end = low_run.seek(Tick(start + 730 * 86_400)).unwrap().clone();
    let low_c = low_end.plants[0].crown_survey.as_ref().unwrap();
    assert!(
        low_c.north_m > 1.0 && (low_c.north_m - low_c.south_m).abs() < 1e-6,
        "building roof 2 m below stem base should not cap north crown reach (north={:.3}, south={:.3})",
        low_c.north_m,
        low_c.south_m
    );

    // Seated hillside building (5.5..12.0 m) overlaps the terrace crown and MUST cap north reach <= 0.75 m.
    let seated_scene = make_scene([5.5, 12.0]);
    let mut seated_run = Run::from_json(&serde_json::to_vec(&seated_scene).unwrap()).unwrap();
    let seated_end = seated_run.seek(Tick(start + 730 * 86_400)).unwrap().clone();
    let seated_c = seated_end.plants[0].crown_survey.as_ref().unwrap();
    assert!(
        seated_c.north_m <= 0.75 + 1e-9 && seated_c.north_m < low_c.north_m - 0.25,
        "terrace-seated building must cap north crown reach <= 0.75 m (seated={:.3}, low={:.3})",
        seated_c.north_m,
        low_c.north_m
    );
}

#[test]
fn radiation_flush_triggers_tropical_sunlit_leaf_exchange_and_conserves_carbon() {
    let start = 1_704_067_200_i64;
    let mut s = base_scenario(
        180,
        |d| {
            // 90 cloudy wet days (low PPFD) followed by 90 bright dry days (high PPFD).
            let dir = if d < 90 { 300.0 } else { 1550.0 };
            let dif = 250.0;
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": dir,
                "diffuse_horizontal_ppfd": dif,
                "air": { "dry_bulb_k": 299.15, "relative_humidity": 0.82 },
                "rain_m": 0.015,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        },
        json!([{
            "id": 1, "form": "tree", "east_m": 2.0, "north_m": 2.0,
            "height_m": 10.0, "structural_mol_c": 1500.0, "reserve_mol_c": 220.0
        }]),
        json!([]),
    );
    s["environment"]["site"] = json!({ "latitude_deg": -3.0, "longitude_deg": -55.0 });
    s["environment"]["grid"]["width_m"] = json!(8.0);
    s["organ_allocation"]["initial"] = json!({ "leaf_fraction": 0.04, "root_fraction": 0.04 });
    s["seasonal_canopy"] = json!({
        "model": SEASONAL_CANOPY_MODEL,
        "provenance": "tropical radiation flush test",
        "rules": [{
            "plant_id": 1,
            "trigger": {
                "kind": "radiation_flush",
                "shed_below_ppfd": 850.0,
                "flush_above_ppfd": 1150.0,
                "smoothing_days": 14.0
            },
            "shed_leaf_fraction": 0.25,
            "flush_reserve_fraction": 0.40
        }]
    });
    let mut run = Run::from_json(&serde_json::to_vec(&s).unwrap()).unwrap();
    let cloudy = run.seek(Tick(start + 85 * 86_400)).unwrap().clone();
    let sunny = run.seek(Tick(start + 170 * 86_400)).unwrap().clone();
    assert!(
        sunny.plants[0].leaf_area_m2 > cloudy.plants[0].leaf_area_m2 * 1.10,
        "sunlit dry season ({:.2} m²) should flush above cloudy wet season ({:.2} m²)",
        sunny.plants[0].leaf_area_m2,
        cloudy.plants[0].leaf_area_m2
    );
    assert!(sunny.budget.carbon_residual_mol_c.abs() < 1e-10);
}

#[test]
fn clonal_sward_spreads_rapidly_across_sunlit_soil_and_responds_to_mowing_and_mulch() {
    use ecosim::living::{Action, CLONAL_SWARD_MODEL, Event};

    let start = 1_704_067_200_i64;
    let mut s = base_scenario(
        120,
        |d| {
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1200.0,
                "diffuse_horizontal_ppfd": 260.0,
                "air": { "dry_bulb_k": 297.15, "relative_humidity": 0.72 },
                "rain_m": 0.008,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
            })
        },
        json!([{
            "id": 1, "form": "grass", "east_m": 0.5, "north_m": 0.5,
            "height_m": 0.16, "structural_mol_c": 0.45, "reserve_mol_c": 0.12
        }]),
        json!([]),
    );
    s["environment"]["grid"] = json!({ "columns": 5, "rows": 1, "width_m": 1.0 });
    s["environment"]["capacity_m"] = json!([0.12, 0.12, 0.12, 0.12, 0.12]);
    s["environment"]["initial_water_m"] = json!([0.09, 0.09, 0.09, 0.09, 0.09]);
    s["clonal_sward"] = json!({
        "model": CLONAL_SWARD_MODEL,
        "provenance": "clonal spread test",
        "initial_biomass_mol_c_m2": [4.0, 0.0, 0.0, 0.0, 0.0]
    });

    let mut run = Run::from_json(&serde_json::to_vec(&s).unwrap()).unwrap();
    let mid = run.seek(Tick(start + 60 * 86_400)).unwrap().clone();
    let gc = mid.groundcover.as_ref().expect("groundcover active");
    assert!(
        gc.cell_cover(1) > 0.15 && gc.cell_cover(2) > 0.02,
        "clonal grass should spread outward across sunlit wet neighbors (c0={:.3}, c1={:.3}, c2={:.3})",
        gc.cell_cover(0),
        gc.cell_cover(1),
        gc.cell_cover(2)
    );
    assert!(mid.budget.carbon_residual_mol_c.abs() < 1e-9);
    assert!(mid.budget.water_residual_m3.abs() < 1e-9);

    // Fork at day 60: mow cells 0..2 to 5 cm (mulch-mow) and apply heavy mulch on cell 4.
    let mut managed = run.fork(Tick(start + 60 * 86_400)).unwrap();
    managed
        .schedule_many(vec![
            Event {
                at: Tick(start + 61 * 86_400),
                sequence: 1,
                action: Action::MowGround {
                    cells: vec![0, 1],
                    target_height_m: 0.05,
                    remove_clippings: false,
                },
            },
            Event {
                at: Tick(start + 61 * 86_400),
                sequence: 2,
                action: Action::ApplyMulch {
                    cells: vec![4],
                    mol_c_per_m2: 110.0,
                },
            },
        ])
        .unwrap();
    let after_mow = managed.seek(Tick(start + 61 * 86_400)).unwrap().clone();
    let gc_mow = after_mow.groundcover.as_ref().unwrap();
    assert!(
        gc_mow.cell_height_m(0) <= 0.055 && gc_mow.cell_mulch_cover(0) > 0.0,
        "mulch-mow should trim height to ~5 cm and deposit clippings as mulch (h={:.3}, mulch={:.3})",
        gc_mow.cell_height_m(0),
        gc_mow.cell_mulch_cover(0)
    );
    assert!(
        gc_mow.evaporation_multiplier(4) < 0.50,
        "organic mulch on cell 4 should suppress bare-soil evaporation"
    );
    let end = managed.seek(Tick(start + 100 * 86_400)).unwrap().clone();
    assert!(end.budget.carbon_residual_mol_c.abs() < 1e-9);
    assert!(end.budget.water_residual_m3.abs() < 1e-9);
}

#[test]
fn autonomous_germination_sprouts_sown_seeds_and_disperses_maternal_rain() {
    use ecosim::living::{AUTONOMOUS_GERMINATION_MODEL, Action, Event, Form};

    let start = 1_704_067_200_i64;
    let mut s = base_scenario(
        180,
        |d| {
            json!({
                "start": start + d * 86_400,
                "end": start + (d + 1) * 86_400,
                "direct_normal_ppfd": 1200.0,
                "diffuse_horizontal_ppfd": 280.0,
                "air": { "dry_bulb_k": 296.15, "relative_humidity": 0.78 },
                "rain_m": 0.008,
                "wind_east_m_s": 0.8,
                "wind_north_m_s": 0.2,
            })
        },
        json!([{
            "id": 1, "form": "shrub", "east_m": 2.0, "north_m": 2.0,
            "height_m": 1.6, "structural_mol_c": 18.0, "reserve_mol_c": 3.5
        }]),
        json!([]),
    );
    s["environment"]["grid"] = json!({ "columns": 4, "rows": 4, "width_m": 2.0 });
    s["environment"]["capacity_m"] = json!(vec![0.12; 16]);
    s["environment"]["initial_water_m"] = json!(vec![0.09; 16]);
    s["autonomous_germination"] = json!({
        "model": AUTONOMOUS_GERMINATION_MODEL,
        "provenance": "autonomous germination test",
        "seed": 42,
        "daily_germination_rate": 0.14
    });

    let mut run = Run::from_json(&serde_json::to_vec(&s).unwrap()).unwrap();
    run.schedule(Event {
        at: Tick(start + 86_400),
        sequence: 1,
        action: Action::Sow {
            taxon: Some("Trema micrantha".into()),
            leaf_profile: None,
            lot: 10,
            form: Form::Tree,
            east_m: 5.0,
            north_m: 5.0,
            count: 25,
            mol_c_per_seed: 0.012,
        },
    })
    .unwrap();

    let end = run.seek(Tick(start + 150 * 86_400)).unwrap().clone();
    assert!(
        end.plants.len() > 1 && end.seed_budget.established > 0,
        "sown seeds should germinate autonomously into living plants (plants={}, established={})",
        end.plants.len(),
        end.seed_budget.established
    );
    assert!(
        end.seed_budget.produced > 0,
        "mature shrub should produce autonomous maternal seed rain"
    );
    assert_eq!(end.seed_budget.residual(&end.seed_lots), 0);
    assert!(end.budget.carbon_residual_mol_c.abs() < 1e-9);
}

#[test]
fn landscape_mid_run_management_interventions_branch_and_conserve_carbon_and_stems() {
    use ecosim::living::{Action, Event, LandscapeIntervention, SECONDS_PER_YEAR};

    let start = 1_704_067_200_i64;
    let forcing: Vec<_> = (0..12)
        .map(|y| {
            json!({
                "start": start + y * SECONDS_PER_YEAR,
                "end": start + (y + 1) * SECONDS_PER_YEAR,
                "direct_normal_ppfd": 900.0,
                "diffuse_horizontal_ppfd": 240.0,
                "rain_m": 1.45,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": 0.0,
                "air": { "dry_bulb_k": 292.15, "relative_humidity": 0.78 }
            })
        })
        .collect();
    let cohorts: Vec<_> = (0..16u32)
        .map(|c| {
            json!({
                "cell": c, "species": 0, "age_years": 60, "stems": 200,
                "leaf_mol_c": 35000.0, "wood_mol_c": 900000.0, "root_mol_c": 180000.0, "reserve_mol_c": 65000.0
            })
        })
        .collect();
    let ls_block = json!({
        "model": "cohort-landscape-clock",
        "provenance": "mid-run management test",
        "grid": { "columns": 4, "rows": 4, "width_m": 100.0 },
        "step_seconds": SECONDS_PER_YEAR,
        "seed": 7,
        "litter_decay_per_year": 0.4,
        "dead_wood_decay_per_year": 0.09,
        "soil_classes": [{
            "name": "Clay Loam", "provenance": "test",
            "capacity_m": 0.25, "initial_water_m": 0.20, "fertility": 0.85
        }],
        "species": [
            {
                "taxon": "Araucaria angustifolia", "provenance": "test",
                "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.045, "gross_capacity_umol_co2_m2_s": 11.5, "curvature": 0.75, "dark_respiration_umol_co2_m2_s": 0.7 },
                "leaf_m2_per_mol_leaf_c": 0.18, "light_extinction_k": 0.52, "water_m3_per_mol_gross_c": 0.0024,
                "growth_fraction": 0.65, "leaf_allocation": 0.28, "root_allocation": 0.22,
                "wood_maintenance_per_year": 0.04, "root_maintenance_per_year": 0.25, "construction_yield": 0.75,
                "leaf_turnover_per_year": 0.32, "max_age_years": 250, "annual_background_mortality": 0.01,
                "maturity_age_years": 15, "shade_tolerance": 0.55, "dispersal_radius_cells": 1,
                "seed_mol_c": 2.0, "max_recruits_per_cell": 12
            },
            {
                "taxon": "Trema micrantha", "provenance": "test",
                "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.045, "gross_capacity_umol_co2_m2_s": 19.0, "curvature": 0.75, "dark_respiration_umol_co2_m2_s": 0.7 },
                "leaf_m2_per_mol_leaf_c": 0.35, "light_extinction_k": 0.52, "water_m3_per_mol_gross_c": 0.0024,
                "growth_fraction": 0.65, "leaf_allocation": 0.28, "root_allocation": 0.22,
                "wood_maintenance_per_year": 0.04, "root_maintenance_per_year": 0.25, "construction_yield": 0.75,
                "leaf_turnover_per_year": 0.90, "max_age_years": 65, "annual_background_mortality": 0.015,
                "maturity_age_years": 8, "shade_tolerance": 0.15, "dispersal_radius_cells": 2,
                "seed_mol_c": 2.0, "max_recruits_per_cell": 25
            }
        ],
        "layout": {
            "kind": "explicit",
            "cell_soil_class": vec![0u16; 16],
            "cohorts": cohorts
        }
    });
    let scene = json!({
        "model": "living-garden",
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.4, "longitude_deg": -49.2 },
            "grid": { "columns": 1, "rows": 1, "width_m": 1.0 },
            "capacity_m": [0.2],
            "initial_water_m": [0.15],
            "forcing": forcing
        },
        "step_seconds": SECONDS_PER_YEAR,
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.045,
            "gross_capacity_umol_co2_m2_s": 14.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.7
        },
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "plants": [],
        "events": [],
        "cohort_landscape": ls_block
    });

    let mut base = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let yr3 = base
        .seek(Tick(start + 3 * SECONDS_PER_YEAR))
        .unwrap()
        .clone();
    let mut managed = base.fork(Tick(start + 3 * SECONDS_PER_YEAR)).unwrap();
    managed
        .schedule_many(vec![
            Event {
                at: Tick(start + 4 * SECONDS_PER_YEAR),
                sequence: 1,
                action: Action::LandscapeManage {
                    cells: vec![0, 1],
                    intervention: LandscapeIntervention::CutFirebreak,
                },
            },
            Event {
                at: Tick(start + 4 * SECONDS_PER_YEAR),
                sequence: 2,
                action: Action::LandscapeManage {
                    cells: vec![2, 3],
                    intervention: LandscapeIntervention::SelectiveThin {
                        removal_fraction: 0.45,
                        wood_export_fraction: 0.80,
                    },
                },
            },
            Event {
                at: Tick(start + 4 * SECONDS_PER_YEAR),
                sequence: 3,
                action: Action::LandscapeManage {
                    cells: vec![4],
                    intervention: LandscapeIntervention::EnrichPlant {
                        species: 1,
                        stems_per_cell: 180,
                        age_years: 8,
                    },
                },
            },
            Event {
                at: Tick(start + 4 * SECONDS_PER_YEAR),
                sequence: 4,
                action: Action::LandscapeManage {
                    cells: vec![5],
                    intervention: LandscapeIntervention::PrescribedBurn { severity: 1 },
                },
            },
        ])
        .unwrap();

    let yr4_m = managed
        .seek(Tick(start + 4 * SECONDS_PER_YEAR))
        .unwrap()
        .clone();
    let ls_m = yr4_m.cohort_landscape.as_ref().unwrap();
    assert!(
        ls_m.cell_cohorts(0).is_empty(),
        "firebreak cell 0 should be cleared"
    );
    assert!(
        ls_m.cell_cohorts(4).iter().any(|c| c.species == 1),
        "enrichment planting should add species 1 cohort to cell 4"
    );
    assert!(yr4_m.budget.harvest_mol_c > yr3.budget.harvest_mol_c);
    let yr10_m = managed
        .seek(Tick(start + 10 * SECONDS_PER_YEAR))
        .unwrap()
        .clone();
    assert!(yr10_m.budget.carbon_residual_mol_c.abs() < 1e-6);
    assert!(yr10_m.budget.water_residual_m3.abs() < 1e-6);
}
