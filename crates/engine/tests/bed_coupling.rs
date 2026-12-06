use ecosim::{
    Tick,
    living::{
        Action, BedWateringTarget, CouplingTier, Event, FIXED_ROOT_SHARE_NOTE,
        OPENING_STATE_CROWNS, PlotRect, Run, TIER3_CLASSIFICATION, WateringRegret,
    },
    uptake::PlantId,
};
use serde_json::{Value, json};

const CROWN_FIXTURE: &[u8] = include_bytes!("../../../data/crown-overlap.json");

fn rect(west_m: f64, south_m: f64, east_m: f64, north_m: f64) -> Value {
    json!({"west_m": west_m, "south_m": south_m, "east_m": east_m, "north_m": north_m})
}

fn plot_rect(west_m: f64, south_m: f64, east_m: f64, north_m: f64) -> PlotRect {
    PlotRect {
        west_m,
        south_m,
        east_m,
        north_m,
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} versus {b}");
}

fn make_plant(
    id: u32,
    east_m: f64,
    north_m: f64,
    height_m: f64,
    structural_mol_c: f64,
    root_zone: u32,
) -> Value {
    json!({
        "id": id,
        "form": "tree",
        "east_m": east_m,
        "north_m": north_m,
        "height_m": height_m,
        "structural_mol_c": structural_mol_c,
        "reserve_mol_c": 0.25 * structural_mol_c,
        "root_zone": root_zone
    })
}

fn survey(n: f64, e: f64, s: f64, w: f64) -> Value {
    json!({
        "taxon": "Synthetic urban tree",
        "source": "Synthetic coupling fixture",
        "north_m": n,
        "east_m": e,
        "south_m": s,
        "west_m": w,
        "clearance_m": 0.5
    })
}

fn district_scene(cohort_tier3: bool, include_tier2: bool) -> (Value, Vec<BedWateringTarget>) {
    let mut d: Value = serde_json::from_slice(CROWN_FIXTURE).unwrap();
    let start = 1_718_928_000_i64; // 2024-06-21 00:00:00 UTC
    let end = start + 86_400;

    d["step_seconds"] = json!(1800);
    d["environment"]["grid"] = json!({"columns": 4, "rows": 4, "width_m": 10});
    d["environment"]["wall"] = Value::Null;
    d["environment"]["geometry"] = json!({
        "model": "site-beam-visibility",
        "provenance": "Synthetic 12 m building shading the west facade bed.",
        "buildings": [
            {"min_enu_m": [4.0, 16.0, 0.0], "max_enu_m": [10.0, 24.0, 12.0]}
        ]
    });
    d["environment"]["capacity_m"] = json!(vec![0.04; 16]);
    d["environment"]["initial_water_m"] = json!(vec![0.0; 16]);
    d["environment"]["forcing"] = json!([{
        "start": start,
        "end": end,
        "direct_normal_ppfd": 900.0,
        "diffuse_horizontal_ppfd": 120.0,
        "rain_m": 0.0,
        "wind_east_m_s": 0.5,
        "wind_north_m_s": 0.0
    }]);
    d["soil_profile"] = json!({
        "surface_thickness_m": 0.1,
        "lower": [{"thickness_m": 0.3, "capacity_m": vec![0.04; 16], "initial_water_m": vec![0.0; 16]}]
    });
    d["organ_allocation"]["timing"] = json!("daily-net-allocation");
    d["crown_light"] = json!({
        "model": "crown-light-grid",
        "grid": {"columns": 20, "rows": 20, "width_m": 2.0},
        "extinction": 1.0,
        "boundary": "confine_foliage_to_plot",
        "provenance": "Synthetic 2 m optical grid for bed-to-district coupling tests."
    });
    d["events"] = json!([]);

    // Zones:
    // 1: facade bed [10,14]x[18,22]
    // 2: open bed   [26,30]x[18,22]
    // 10: Tier 1 root competitor overlapping east half of facade bed [12,16]x[18,22]
    // 11: Tier 1 overtopping crown (disjoint roots) [26,30]x[22,26]
    // 20: Tier 2 optical overtopper of Tier 1 root competitor (disjoint roots) [16,20]x[20,24]
    // 30: Tier 3 south tall tree [26,30]x[10,14]
    // 31: Tier 3 southwest strip [0,8]x[0,8]
    // 32: Tier 3 northeast strip [32,40]x[32,40]
    let zones = json!({
        "1":  {"area": rect(10.0, 18.0, 14.0, 22.0), "depth_m": 0.1},
        "2":  {"area": rect(26.0, 18.0, 30.0, 22.0), "depth_m": 0.1},
        "10": {"area": rect(12.0, 18.0, 16.0, 22.0), "depth_m": 0.1},
        "11": {"area": rect(26.0, 22.0, 30.0, 26.0), "depth_m": 0.1},
        "20": {"area": rect(16.0, 20.0, 20.0, 24.0), "depth_m": 0.1},
        "30": {"area": rect(26.0, 10.0, 30.0, 14.0), "depth_m": 0.1},
        "31": {"area": rect(0.0, 0.0, 8.0, 8.0), "depth_m": 0.1},
        "32": {"area": rect(32.0, 32.0, 40.0, 40.0), "depth_m": 0.1}
    });
    let irrigation_areas = json!({
        "1": rect(10.0, 18.0, 14.0, 22.0),
        "2": rect(26.0, 18.0, 30.0, 22.0)
    });
    d["physical_soil"] = json!({
        "model": "physical-root-zones",
        "subdivision": "cell_local",
        "zones": zones,
        "irrigation_areas": irrigation_areas
    });

    let mut plants = vec![
        // Facade decision bed
        make_plant(1, 11.0, 19.0, 3.0, 8.0, 1),
        make_plant(2, 13.0, 21.0, 3.0, 8.0, 1),
        // Open decision bed
        make_plant(3, 27.0, 19.0, 3.0, 8.0, 2),
        make_plant(4, 29.0, 21.0, 3.0, 8.0, 2),
        // Tier 1 root competitor sharing east half of facade bed
        make_plant(10, 15.0, 20.0, 4.0, 12.0, 10),
    ];

    // Tier 1 overtopping crown over the open bed's northern pixels
    let mut t1_crown = make_plant(11, 28.0, 23.0, 7.0, 14.0, 11);
    t1_crown["crown_survey"] = survey(1.0, 1.5, 2.5, 1.5);
    plants.push(t1_crown);

    if include_tier2 {
        // Tier 2 crown overtopping Tier 1 root competitor (id 10 at x=15, y=20)
        // without touching the facade bed (x < 14).
        let mut t2_crown = make_plant(20, 17.0, 21.0, 8.0, 20.0, 20);
        t2_crown["crown_survey"] = survey(1.5, 1.0, 2.0, 2.5);
        plants.push(t2_crown);
    }

    // Tier 3 tall tree south of the open bed: disjoint roots and disjoint vertical optical pixels,
    // but crosses the open bed's noon solar ray (latitude 52N, June 21: sun ~61.4 deg south).
    let mut south_t3 = make_plant(30, 28.0, 12.0, 15.0, 18.0, 30);
    south_t3["crown_survey"] = survey(1.5, 2.0, 1.5, 2.0);
    plants.push(south_t3);

    // Tier 3 background strips: 8 stems in SW strip, 8 stems in NE strip.
    if cohort_tier3 {
        let mut sw = make_plant(31, 4.0, 4.0, 5.0, 8.0 * 8.0, 31);
        sw["cohort"] = json!({
            "model": "stand-size-class",
            "stock_basis": "class_total",
            "stems": 8,
            "taxon": "Synthetic urban tree",
            "provenance": "Synthetic Tier 3 southwest background strip.",
            "foliage_patch": rect(0.0, 0.0, 8.0, 8.0)
        });
        let mut ne = make_plant(32, 36.0, 36.0, 5.0, 8.0 * 8.0, 32);
        ne["cohort"] = json!({
            "model": "stand-size-class",
            "stock_basis": "class_total",
            "stems": 8,
            "taxon": "Synthetic urban tree",
            "provenance": "Synthetic Tier 3 northeast background strip.",
            "foliage_patch": rect(32.0, 32.0, 40.0, 40.0)
        });
        plants.push(sw);
        plants.push(ne);
    } else {
        let mut id = 100;
        for &(bx, by, zone) in &[(0.0, 0.0, 31_u32), (32.0, 32.0, 32_u32)] {
            for iy in 0..2 {
                for ix in 0..4 {
                    plants.push(make_plant(
                        id,
                        bx + 1.0 + f64::from(ix) * 2.0,
                        by + 2.0 + f64::from(iy) * 4.0,
                        5.0,
                        8.0,
                        zone,
                    ));
                    id += 1;
                }
            }
        }
    }

    d["plants"] = Value::Array(plants);
    let beds = vec![
        BedWateringTarget {
            name: "facade".into(),
            bounds: plot_rect(10.0, 18.0, 14.0, 22.0),
            irrigation_area: Some(1),
        },
        BedWateringTarget {
            name: "open".into(),
            bounds: plot_rect(26.0, 18.0, 30.0, 22.0),
            irrigation_area: Some(2),
        },
    ];
    (d, beds)
}

fn run_branches(scene: &Value, beds: &[BedWateringTarget], dose_m3: f64) -> Vec<Run> {
    let base = Run::from_json(&serde_json::to_vec(scene).unwrap()).unwrap();
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let dose_at = Tick(start.0 + base.step_seconds());
    let mut runs = Vec::new();
    for area in [None, beds[0].irrigation_area, beds[1].irrigation_area] {
        let mut branch = base.fork(start).unwrap();
        if let Some(area) = area {
            branch
                .schedule(Event {
                    at: dose_at,
                    sequence: 1,
                    action: Action::IrrigateArea {
                        area,
                        volume_m3: dose_m3,
                    },
                })
                .unwrap();
        }
        branch.seek(end).unwrap();
        runs.push(branch);
    }
    runs
}

#[test]
fn arm2_tier3_cohorting_preserves_decision_bed_states_exactly() {
    let (arm1_scene, beds) = district_scene(false, true);
    let (arm2_scene, _) = district_scene(true, true);

    let arm1_open = Run::from_json(&serde_json::to_vec(&arm1_scene).unwrap()).unwrap();
    let arm2_open = Run::from_json(&serde_json::to_vec(&arm2_scene).unwrap()).unwrap();
    let start = arm1_open.garden().start();
    let end = arm1_open.garden().end_exclusive();

    let c1 = arm1_open
        .bed_coupling(&beds, Some(end), None, || false)
        .unwrap();
    let c2 = arm2_open
        .bed_coupling(&beds, Some(end), None, || false)
        .unwrap();

    assert_eq!(c1.decision_bed_records, 4);
    assert_eq!(c1.tier1_records, 2);
    assert_eq!(c1.tier2_records, 1);
    assert_eq!(c1.tier3_records, 17);
    assert_eq!(c2.decision_bed_records, 4);
    assert_eq!(c2.tier1_records, 2);
    assert_eq!(c2.tier2_records, 1);
    assert_eq!(c2.tier3_records, 3);
    assert_eq!(c2.tier1_cohorts, 0);
    assert_eq!(c2.tier2_cohorts, 0);
    assert_eq!(c2.tier3_cohorts, 2);
    assert!(c2.cohort_overlap_warnings.is_empty());
    assert!(!c2.grid_coarseness_warning);

    let tier_of = |report: &ecosim::living::BedCouplingReport, id: u32| {
        report
            .plants
            .iter()
            .find(|p| p.plant_id == PlantId(id))
            .unwrap()
            .tier
    };
    assert_eq!(tier_of(&c1, 1), CouplingTier::DecisionBed);
    assert_eq!(tier_of(&c1, 10), CouplingTier::Tier1);
    assert_eq!(tier_of(&c1, 11), CouplingTier::Tier1);
    assert_eq!(tier_of(&c1, 20), CouplingTier::Tier2);
    assert_eq!(tier_of(&c1, 30), CouplingTier::Tier3);
    assert_eq!(tier_of(&c2, 31), CouplingTier::Tier3);
    assert_eq!(tier_of(&c2, 32), CouplingTier::Tier3);

    // Run the 3 watering branches (unwatered, water facade, water open) on Arm 1 and Arm 2.
    let dose_m3 = 0.020;
    let arm1_branches = run_branches(&arm1_scene, &beds, dose_m3);
    let arm2_branches = run_branches(&arm2_scene, &beds, dose_m3);
    let rects: Vec<_> = beds.iter().map(|b| b.bounds).collect();

    for (b1, b2) in arm1_branches.iter().zip(&arm2_branches) {
        let s1 = b1.state();
        let s2 = b2.state();
        close(s1.budget.water_residual_m3, 0.);
        close(s2.budget.water_residual_m3, 0.);
        close(s1.budget.carbon_residual_mol_c, 0.);
        close(s2.budget.carbon_residual_mol_c, 0.);

        // Arm 2 invariant: every explicit decision-bed tree reproduces identically.
        for id in [1_u32, 2, 3, 4] {
            let p1 = s1.plants.iter().find(|p| p.id == PlantId(id)).unwrap();
            let p2 = s2.plants.iter().find(|p| p.id == PlantId(id)).unwrap();
            assert_eq!(p1.received_m3, p2.received_m3);
            assert_eq!(p1.unmet_m3, p2.unmet_m3);
            assert_eq!(p1.reserve_mol_c, p2.reserve_mol_c);
            assert_eq!(p1.structural_mol_c, p2.structural_mol_c);
            assert_eq!(p1.leaf_area_m2, p2.leaf_area_m2);
            assert_eq!(p1.height_m, p2.height_m);
        }

        let w1 = b1.planning_water_use(start, end, &rects, || false).unwrap();
        let w2 = b2.planning_water_use(start, end, &rects, || false).unwrap();
        for (a1, a2) in w1.areas.iter().zip(&w2.areas) {
            assert_eq!(a1.rooted_received_m3, a2.rooted_received_m3);
            assert_eq!(a1.soil_withdrawal_m3, a2.soil_withdrawal_m3);
            assert_eq!(
                a1.supplied_to_outside_plants_m3,
                a2.supplied_to_outside_plants_m3
            );
            assert_eq!(a1.soil_storage[0].closing_m3, a2.soil_storage[0].closing_m3);
        }
    }

    // Confirm decision regret is identically zero and the watering branches actually respond.
    let bed_uptake = |branches: &[Run], bed_idx: usize| -> f64 {
        let unwatered = branches[0]
            .planning_water_use(start, end, &rects, || false)
            .unwrap()
            .areas[bed_idx]
            .rooted_received_m3;
        let watered = branches[bed_idx + 1]
            .planning_water_use(start, end, &rects, || false)
            .unwrap()
            .areas[bed_idx]
            .rooted_received_m3;
        watered - unwatered
    };
    let ref_facade = bed_uptake(&arm1_branches, 0);
    let ref_open = bed_uptake(&arm1_branches, 1);
    let arm2_facade = bed_uptake(&arm2_branches, 0);
    let arm2_open = bed_uptake(&arm2_branches, 1);
    assert!(ref_facade > 0. && ref_open > 0.);
    assert_eq!(ref_facade, arm2_facade);
    assert_eq!(ref_open, arm2_open);

    let best = ref_facade.max(ref_open);
    let chosen = if arm2_open >= arm2_facade {
        ref_open
    } else {
        ref_facade
    };
    let regret = WateringRegret::evaluate(dose_m3, best, chosen).unwrap();
    assert_eq!(regret.regret_m3, 0.0);
    assert!(!regret.exceeds_threshold);
}

#[test]
fn tier2_overtopping_neighbor_genuinely_affects_decision_bed_uptake() {
    let (with_t2, beds) = district_scene(true, true);
    let (without_t2, _) = district_scene(true, false);

    // Use a tight dose (5 L) on the facade bed so the facade trees and Tier 1 competitor (id 10)
    // actively compete in the shared store.
    let dose_m3 = 0.005;
    let b_with = run_branches(&with_t2, &beds, dose_m3);
    let b_without = run_branches(&without_t2, &beds, dose_m3);

    let target_uptake = |run: &Run| -> f64 {
        run.state()
            .plants
            .iter()
            .filter(|p| matches!(p.id, PlantId(1) | PlantId(2)))
            .map(|p| p.received_m3)
            .sum()
    };
    let t1_uptake = |run: &Run| -> f64 {
        run.state()
            .plants
            .iter()
            .find(|p| p.id == PlantId(10))
            .unwrap()
            .received_m3
    };

    // Removing the Tier 2 tree unshades Tier 1 competitor 10, increasing its demand in the shared
    // store and strictly reducing water delivered to the explicit facade decision bed.
    assert!(t1_uptake(&b_without[1]) > t1_uptake(&b_with[1]));
    assert!(target_uptake(&b_without[1]) < target_uptake(&b_with[1]));
}

#[test]
fn caveat1_pooled_union_patch_covering_bed_is_promoted_to_tier1_with_warning() {
    let (mut scene, beds) = district_scene(true, true);
    // Replace the two disjoint Tier 3 strips with one pooled cohort whose foliage_patch
    // spans across the open decision bed (Caveat 1: tiers must be computed on pooled supports).
    scene["plants"]
        .as_array_mut()
        .unwrap()
        .retain(|p| !matches!(p["id"].as_u64(), Some(31 | 32)));
    scene["physical_soil"]["zones"]["33"] =
        json!({"area": rect(20.0, 24.0, 26.0, 28.0), "depth_m": 0.1});
    let mut ring = make_plant(99, 25.0, 25.0, 5.0, 128.0, 33);
    ring["cohort"] = json!({
        "model": "stand-size-class",
        "stock_basis": "class_total",
        "stems": 16,
        "taxon": "Synthetic urban tree",
        "provenance": "Synthetic pooled ring patch spanning the open bed.",
        "foliage_patch": rect(20.0, 14.0, 34.0, 28.0)
    });
    scene["plants"].as_array_mut().unwrap().push(ring);

    let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let report = run.bed_coupling(&beds, None, None, || false).unwrap();
    let pooled = report
        .plants
        .iter()
        .find(|p| p.plant_id == PlantId(99))
        .unwrap();
    assert_eq!(pooled.tier, CouplingTier::Tier1);
    assert!(pooled.overtopping_bed_pixels > 0);
    assert_eq!(report.tier1_cohorts, 1);
    assert_eq!(report.cohort_overlap_warnings.len(), 1);
    assert!(
        report.cohort_overlap_warnings[0]
            .message
            .contains("within-class exposure and root distribution are unknown")
    );
}

#[test]
fn caveat2_coarse_grid_triggers_coarseness_warning_and_expands_tier1() {
    let (mut scene, beds) = district_scene(true, true);
    scene["crown_light"]["grid"] = json!({"columns": 1, "rows": 1, "width_m": 40.0});
    let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let report = run.bed_coupling(&beds, None, None, || false).unwrap();
    assert!(report.grid_coarseness_warning);
    assert_eq!(report.tier3_records, 0);
    assert!(report.tier1_cohorts >= 2);
}

#[test]
fn horizontal_canopy_warning_uses_the_light_grid_width() {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/physical-roots.json")).unwrap();
    scene["canopy_model"] = json!("horizontal-canopy");
    let bed = BedWateringTarget {
        name: "test bed".into(),
        bounds: plot_rect(6., 6., 8., 8.),
        irrigation_area: None,
    };
    for (columns, width, expected_warning) in [(5, 2., false), (1, 10., true)] {
        scene["canopy_grid"] = json!({"columns":columns,"rows":columns,"width_m":width});
        let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
        let report = run
            .bed_coupling(std::slice::from_ref(&bed), None, None, || false)
            .unwrap();
        assert_eq!(report.beds[0].coarsest_optical_width_m, Some(width));
        assert_eq!(report.grid_coarseness_warning, expected_warning);
    }
}

#[test]
fn soil_warning_clears_only_when_the_bed_columns_are_refined_in_both_axes() {
    let original: Value =
        serde_json::from_slice(include_bytes!("../../../data/physical-roots.json")).unwrap();
    let bed = BedWateringTarget {
        name: "small bed".into(),
        bounds: plot_rect(6.9, 6.9, 7.1, 7.1),
        irrigation_area: None,
    };
    for subdivision in ["plot_wide", "cell_local"] {
        let mut scene = original.clone();
        scene["physical_soil"]["subdivision"] = json!(subdivision);
        for (area, expected_warning) in [
            (rect(6.9, 6., 7.1, 8.), true),
            (rect(6., 6.9, 8., 7.1), true),
            (serde_json::to_value(bed.bounds).unwrap(), false),
        ] {
            scene["physical_soil"]["irrigation_areas"]["2"] = area;
            let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
            let report = run
                .bed_coupling(std::slice::from_ref(&bed), None, None, || false)
                .unwrap();
            assert_eq!(report.grid_coarseness_warning, expected_warning);
        }
    }
}

#[test]
fn caveat3_tier3_south_tree_is_flagged_on_oblique_sun_path() {
    let (scene, beds) = district_scene(true, true);
    let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let end = run.garden().end_exclusive();
    let report = run.bed_coupling(&beds, Some(end), None, || false).unwrap();

    assert_eq!(report.tier3_classification, TIER3_CLASSIFICATION);
    assert!(report.oblique_sun_path_checked);
    let screen = report.sun_path_screen.unwrap();
    assert_eq!(screen.start_utc_s, report.at_utc_s);
    assert_eq!(screen.end_utc_s, end);
    assert_eq!(screen.crown_supports, OPENING_STATE_CROWNS);
    assert!(
        report
            .unmodelled_processes
            .contains(&"oblique_tree_to_tree_shade")
    );
    assert!(
        report
            .unmodelled_processes
            .contains(&"lateral_soil_water_flow")
    );
    let flag = report
        .tier3_oblique_sun_path_flags
        .iter()
        .find(|f| f.bed_name == "open" && f.tier3_plant_id == PlantId(30))
        .expect("tall south Tier 3 tree should be flagged on open bed direct solar path");
    assert!(flag.crossing_seconds > 0);
    assert!(flag.crossing_beam_mol_m2.unwrap() > 0.);
}

#[test]
fn partial_root_footprint_warning_and_fixed_root_share_note() {
    let (mut scene, beds) = district_scene(true, true);
    // Extend facade bed zone 1 halfway outside irrigation area 1.
    scene["physical_soil"]["zones"]["1"]["area"] = rect(10.0, 18.0, 18.0, 22.0);
    let run = Run::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let report = run.bed_coupling(&beds, None, None, || false).unwrap();

    assert_eq!(report.fixed_root_share_note, FIXED_ROOT_SHARE_NOTE);
    let facade = report.beds.iter().find(|b| b.name == "facade").unwrap();
    let open = report.beds.iter().find(|b| b.name == "open").unwrap();
    assert!(facade.partial_root_footprint_warning);
    close(facade.min_inside_irrigation_root_share.unwrap(), 0.5);
    assert!(!open.partial_root_footprint_warning);
    close(open.min_inside_irrigation_root_share.unwrap(), 1.0);
}

#[test]
fn watering_regret_threshold_matches_max_2pct_dose_and_10pct_best() {
    // Near-zero uptake noise: 0.10 L lost on 25 L dose is below 2% of dose (0.50 L).
    let small = WateringRegret::evaluate(0.025, 0.0002, 0.0001).unwrap();
    close(small.threshold_m3, 0.0005);
    assert!(!small.exceeds_threshold);

    // Claude's 25 L scale: 5.3 L best vs 3.8 L chosen -> 1.5 L lost > max(0.50 L, 0.53 L).
    let partial = WateringRegret::evaluate(0.025, 0.0053, 0.0038).unwrap();
    close(partial.threshold_m3, 0.00053);
    assert!(partial.exceeds_threshold);

    // Dry 100 L case: 60 L best vs 55 L chosen -> 5 L <= 6 L (10% of best).
    let tie = WateringRegret::evaluate(0.100, 0.060, 0.055).unwrap();
    close(tie.threshold_m3, 0.006);
    assert!(!tie.exceeds_threshold);

    // Dry 100 L case: 60 L best vs 50 L chosen -> 10 L > 6 L.
    let miss = WateringRegret::evaluate(0.100, 0.060, 0.050).unwrap();
    assert!(miss.exceeds_threshold);

    assert!(WateringRegret::evaluate(0.0, 0.01, 0.01).is_err());
    assert!(WateringRegret::evaluate(0.025, 0.005, 0.006).is_err());
}

/// Tier assignments describe the cursor state even when the caller requests a two-day
/// solar screen for a scenario with per-step allocation.
#[test]
fn classification_is_scoped_to_its_instant_whatever_the_window_or_allocation_timing() {
    let mut run = Run::from_json(include_bytes!("../../../data/physical-roots.json")).unwrap();
    let bed = BedWateringTarget {
        name: "bed".into(),
        bounds: plot_rect(6., 6., 8., 8.),
        irrigation_area: None,
    };
    let opening = run.state().at;
    let end = Tick(opening.0 + 48 * 3600);
    let report = run
        .bed_coupling(std::slice::from_ref(&bed), Some(end), None, || false)
        .unwrap();
    assert_eq!(report.format, "bed-coupling");
    assert_eq!(report.allocation_timing, "per-step");
    assert_eq!(report.at_utc_s, opening);
    assert_eq!(report.tier3_classification, TIER3_CLASSIFICATION);
    // This scenario has no crown planes, so no sun-path screen is reported.
    assert!(!report.oblique_sun_path_checked);
    assert!(report.sun_path_screen.is_none());
    let json = serde_json::to_value(&report).unwrap();
    assert!(json.get("tier3_certificate").is_none());
    assert!(json.get("window_end_utc_s").is_none());

    // Requesting a solar window must not change which tier each plant occupies at the cursor.
    let unscreened = run
        .bed_coupling(std::slice::from_ref(&bed), None, None, || false)
        .unwrap();
    assert!(unscreened.sun_path_screen.is_none());
    assert!(!unscreened.oblique_sun_path_checked);
    assert!(
        report
            .plants
            .iter()
            .map(|p| (p.plant_id, p.tier))
            .eq(unscreened.plants.iter().map(|p| (p.plant_id, p.tier)))
    );

    // A later cursor is a new classification of a different state.
    let later = Tick(opening.0 + 25 * 3600);
    run.seek(later).unwrap();
    let reclassified = run
        .bed_coupling(std::slice::from_ref(&bed), None, None, || false)
        .unwrap();
    assert_eq!(reclassified.at_utc_s, later);
    assert_ne!(reclassified.state_sha256, report.state_sha256);
}
