use ecosim::{
    Result, Tick,
    living::{Event, Run},
};
use serde_json::{Value, json};

const PLOT: &[u8] = include_bytes!("../../../data/nitrogen.json");
const RETAIN: &[u8] = include_bytes!("../../../data/nitrogen-retain.json");
const EXPORT: &[u8] = include_bytes!("../../../data/nitrogen-export.json");
const INPUT: Tick = Tick(1718972100);
const HARVEST: Tick = Tick(1718973000);
const RECOVERY: Tick = Tick(1718973900);
const END: Tick = Tick(1718974800);

#[test]
fn residue_and_export_branches_close_at_every_boundary_and_replay() -> Result<()> {
    let mut parent = Run::from_json(PLOT)?;
    let common_hash = parent.seek(INPUT)?.hash()?;
    let common = parent.state();
    let n = common.nitrogen.as_ref().unwrap();
    assert_eq!((n.fixed_mg_n, n.applied_mg_n), (80, 20));
    assert_eq!(common.plants[0].tracked_mg_n, 95);
    assert_eq!(n.surface[&0].mineral_mg_n, 5);
    assert_eq!(n.surface[&0].residue_mg_n, 0);
    assert_eq!(n.residual_mg_n(&common.plants), 0);
    for (plan, exported, mineralized, uptake, mineral, residue) in
        [(RETAIN, 0, 40, 30, 15, 55), (EXPORT, 95, 0, 5, 0, 0)]
    {
        let mut child = parent.fork(INPUT)?;
        child.schedule_many(serde_json::from_slice(plan)?)?;
        for tick in [HARVEST, RECOVERY, END] {
            let state = child.seek(tick)?;
            let ledger = state.nitrogen.as_ref().unwrap();
            assert_eq!(ledger.residual_mg_n(&state.plants), 0);
            assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
            assert_eq!(ledger.exported_mg_n, exported);
            let pool = &ledger.surface[&0];
            assert_eq!(pool.residue_mol_c > 0., exported == 0);
            let receipts: Vec<_> = ledger
                .boundary_transfers
                .iter()
                .map(|r| (r.sequence, r.moved_mg_n))
                .collect();
            if tick == HARVEST {
                assert_eq!(receipts, [(4, 95)]);
                assert_eq!((pool.mineral_mg_n, pool.residue_mg_n), (5, 95 - exported));
            } else {
                assert_eq!(ledger.mineralized_mg_n, mineralized);
                assert_eq!(ledger.uptake_mg_n, 15 + uptake);
                assert_eq!(state.plants.len(), 1);
                assert_eq!(state.plants[0].tracked_mg_n, uptake);
                assert_eq!((pool.mineral_mg_n, pool.residue_mg_n), (mineral, residue));
                if tick == RECOVERY {
                    assert_eq!(receipts, [(5, mineralized), (6, uptake)]);
                } else {
                    assert!(receipts.is_empty());
                }
            }
        }
        let final_hash = child.state().hash()?;
        let receipt_hash = child.seek(RECOVERY)?.hash()?;
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("garden.json");
        child.save(&archive)?;
        let mut replay = Run::load(&archive)?;
        assert_eq!(replay.state().hash()?, receipt_hash);
        assert_eq!(replay.seek(INPUT)?.hash()?, common_hash);
        assert_eq!(replay.seek(END)?.hash()?, final_hash);
    }
    assert_eq!(parent.state().hash()?, common_hash);
    Ok(())
}

#[test]
fn mineral_n_requires_a_surface_root_in_the_source_cell() -> Result<()> {
    for (east_cells, layer) in [(-1, 1), (0, 0)] {
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        doc["plants"][1]["roots"][0]["layer"] = json!(layer);
        doc["plants"][1]["roots"][0]["east_cells"] = json!(east_cells);
        let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
        run.schedule_many(serde_json::from_slice(RETAIN)?)?;
        let state = run.seek(RECOVERY)?;
        assert_eq!(state.plants[0].tracked_mg_n, 0);
        let n = state.nitrogen.as_ref().unwrap();
        assert_eq!(n.surface[&0].mineral_mg_n, 45);
        assert_eq!(n.boundary_transfers[1].moved_mg_n, 0);
    }
    Ok(())
}

#[test]
fn invalid_plan_rolls_back_and_uptake_settles_after_mineralization() -> Result<()> {
    let mut run = Run::from_json(PLOT)?;
    run.schedule_many(serde_json::from_slice(EXPORT)?)?;
    let before = run.manifest_hash()?;
    for flow in [
        json!({"process":"fix","plant":1,"mg_n":1}),
        json!({"process":"apply","east_m":2,"north_m":0.5,"mg_n":1}),
        json!({"process":"uptake","plant":2,"east_m":0.5,"north_m":0.5,"max_mg_n":0}),
    ] {
        let event: Event = serde_json::from_value(json!({
            "at":HARVEST,"sequence":9,"action":{"kind":"nitrogen","flow":flow}
        }))?;
        assert!(run.schedule(event).is_err());
        assert_eq!(run.manifest_hash()?, before);
    }
    let mut doc: Value = serde_json::from_slice(PLOT)?;
    // Even a mineralization event sequenced after uptake supplies the shared allocation phase.
    doc["events"][3]["sequence"] = json!(7);
    let mut ordered = Run::from_json(&serde_json::to_vec(&doc)?)?;
    ordered.schedule_many(serde_json::from_slice(RETAIN)?)?;
    let state = ordered.seek(RECOVERY)?;
    assert_eq!(state.plants[0].tracked_mg_n, 30);
    assert_eq!(
        state.nitrogen.as_ref().unwrap().surface[&0].mineral_mg_n,
        15
    );
    Ok(())
}

#[test]
fn single_layer_pruning_exports_n_and_fixation_does_not_deposit_in_soil() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(PLOT)?;
    doc["model"] = json!("living-garden");
    doc.as_object_mut().unwrap().remove("soil_profile");
    for p in doc["plants"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("roots");
    }
    doc["events"] = json!([
        {"at":INPUT,"sequence":1,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":1,"mg_n":100}}},
        {"at":HARVEST,"sequence":2,"action":{"kind":"prune","plant":1,"fraction":0.5}}
    ]);
    let mut reference = Run::from_json(&serde_json::to_vec(&doc)?)?;
    assert!(reference.state().nitrogen.is_none());
    let initial = reference.seek(INPUT)?.nitrogen.as_ref().unwrap();
    assert!(initial.surface.is_empty());
    let state = reference.seek(HARVEST)?;
    let plant = &state.plants[0];
    let removed = state.budget.harvest_mol_c;
    let expected =
        (100. * removed / (plant.reserve_mol_c + plant.structural_mol_c + removed)).round() as u64;
    let ledger = state.nitrogen.as_ref().unwrap();
    assert!(expected > 0 && expected < 100);
    assert_eq!(ledger.exported_mg_n, expected);
    assert_eq!(plant.tracked_mg_n, 100 - expected);
    assert_eq!(ledger.residual_mg_n(&state.plants), 0);
    Ok(())
}

#[test]
fn scarce_mineral_supply_is_shared_by_plant_independent_of_sequence_and_request_splitting()
-> Result<()> {
    for (supply, expected) in [(5, [3, 2]), (8, [4, 4]), (10, [4, 4])] {
        for sequences in [[1, 2, 3], [3, 2, 1]] {
            let mut doc: Value = serde_json::from_slice(PLOT)?;
            let uptake = |plant, seq, max| {
                json!({
                    "at":INPUT,"sequence":seq,"action":{"kind":"nitrogen","flow":{
                        "process":"uptake","plant":plant,"east_m":0.5,"north_m":0.5,"max_mg_n":max}}
                })
            };
            doc["events"] = json!([
                uptake(2,sequences[0],4), uptake(1,sequences[1],3), uptake(1,sequences[2],1),
                {"at":INPUT,"sequence":4,"action":{"kind":"nitrogen","flow":{
                    "process":"apply","east_m":0.5,"north_m":0.5,"mg_n":supply}}}
            ]);
            let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
            let s = run.seek(INPUT)?;
            assert_eq!(
                [s.plants[0].tracked_mg_n, s.plants[1].tracked_mg_n],
                expected
            );
            let n = s.nitrogen.as_ref().unwrap();
            assert_eq!(
                n.surface[&0].mineral_mg_n,
                supply - expected.iter().sum::<u64>()
            );
            assert_eq!(n.residual_mg_n(&s.plants), 0);
            assert_eq!(
                n.boundary_transfers
                    .iter()
                    .filter(|r| r.sequence != 4)
                    .map(|r| r.moved_mg_n)
                    .sum::<u64>(),
                n.uptake_mg_n
            );
        }
    }
    Ok(())
}

#[test]
fn unequal_demands_use_fractional_remainders_even_for_large_inventories() -> Result<()> {
    // Five large requests from two plants require a product wider than u64.
    // Each pulse has the same size, so the exact allocation ratio is 2:3.
    let amount = u32::MAX;
    let mut doc: Value = serde_json::from_slice(PLOT)?;
    let mut events = Vec::new();
    for (seq, mg_n) in [amount, amount, 2].into_iter().enumerate() {
        events.push(
            json!({"at":INPUT,"sequence":seq,"action":{"kind":"nitrogen","flow":{
                "process":"apply","east_m":0.5,"north_m":0.5,"mg_n":mg_n
            }}}),
        );
    }
    for (seq, plant) in [1, 2, 1, 2, 2].into_iter().enumerate() {
        events.push(
            json!({"at":INPUT,"sequence":seq+3,"action":{"kind":"nitrogen","flow":{
                "process":"uptake","plant":plant,"east_m":0.5,"north_m":0.5,"max_mg_n":amount
            }}}),
        );
    }
    doc["events"] = json!(events);
    let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let s = run.seek(INPUT)?;
    // 8,589,934,592 * (2/5, 3/5) ends in (.8, .2).
    assert_eq!(s.plants[0].tracked_mg_n, 3_435_973_837);
    assert_eq!(s.plants[1].tracked_mg_n, 5_153_960_755);
    let n = s.nitrogen.as_ref().unwrap();
    assert_eq!(n.surface[&0].mineral_mg_n, 0);
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    Ok(())
}

const TILED: &[u8] = include_bytes!("../../../data/nutrient-tiles.json");

#[test]
fn two_fine_faces_share_one_coarse_stock_and_replay_exactly() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(TILED)?;
    for coarse in [true, false] {
        if !coarse {
            doc["nitrogen_tiles"]["coarse_tiles"] = json!([]);
        }
        let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
        let s = run.seek(HARVEST)?;
        let n = s.nitrogen.as_ref().unwrap();
        assert_eq!(n.surface[&2].mineral_mg_n, 25);
        assert_eq!(n.surface[&12].mineral_mg_n, 15);
        assert_eq!(
            n.boundary_transfers
                .iter()
                .map(|t| t.moved_mg_n)
                .collect::<Vec<_>>(),
            [25, 15]
        );
        assert_eq!(n.residual_mg_n(&s.plants), 0);
        let s = run.seek(END)?;
        let n = s.nitrogen.as_ref().unwrap();
        assert_eq!(n.applied_mg_n, 50);
        assert_eq!(n.uptake_mg_n, if coarse { 12 } else { 0 });
        assert_eq!(n.surface[&2].mineral_mg_n, 20);
        assert_eq!(n.residual_mg_n(&s.plants), 0);
        assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
        let hash = s.hash()?;
        let mut child = run.fork(HARVEST)?;
        assert_eq!(child.seek(END)?.hash()?, hash);
        run.seek(INPUT)?;
        assert_eq!(run.seek(END)?.hash()?, hash);
    }
    Ok(())
}

#[test]
fn tile_inputs_reject_ambiguous_faces_and_overlapping_supports() -> Result<()> {
    let original: Value = serde_json::from_slice(TILED)?;
    let bad = |x, y, w| json!({"west_column":x,"south_row":y,"edge_cells":w});
    for t in [
        bad(2, 0, 3),
        bad(1, 0, 2),
        bad(8, 8, 4),
        bad(0, 0, 0),
        bad(0, 0, 2),
        bad(u32::MAX - 1, 0, 2),
    ] {
        let mut d = original.clone();
        d["nitrogen_tiles"]["coarse_tiles"]
            .as_array_mut()
            .unwrap()
            .push(t);
        assert!(Run::from_json(&serde_json::to_vec(&d)?).is_err());
    }
    for dest in [
        json!([-1., 1.5]),
        json!([3.5, 0.5]),
        json!([2.5, 1.5]),
        json!([1.5, 0.5]),
    ] {
        let mut d = original.clone();
        d["events"][2]["action"]["flow"]["to_enu_m"] = dest;
        assert!(Run::from_json(&serde_json::to_vec(&d)?).is_err());
    }
    let mut d = original;
    d["events"][2]["action"]["flow"]["to_enu_m"] = json!([0.5, 0.5]);
    d["events"][3]["action"]["flow"]["max_mg_n"] = json!(200);
    let mut run = Run::from_json(&serde_json::to_vec(&d)?)?;
    let state = run.seek(HARVEST)?;
    let n = state.nitrogen.as_ref().unwrap();
    assert_eq!(
        n.boundary_transfers
            .iter()
            .map(|t| t.moved_mg_n)
            .collect::<Vec<_>>(),
        [0, 50]
    );
    assert_eq!(n.residual_mg_n(&state.plants), 0);
    Ok(())
}

#[test]
fn prescribed_physical_roots_reach_the_same_surface_points_at_every_landscape_scale() -> Result<()>
{
    let mut source: Value =
        serde_json::from_slice(include_bytes!("../../../data/physical-roots.json"))?;
    let at = Tick(1718928900);
    // The first root zone spans [1,3) east and [6,8) north. The stem is at (2,7).
    // The fixed 2 m nutrient tiles deliberately put some accessible and inaccessible
    // points in the same mixed stock.
    source["nitrogen_tiles"] = json!({
        "model":"static-nutrient-tiles","grid":{"columns":10,"rows":10,"width_m":1},
        "coarse_tiles":[{"west_column":2,"south_row":6,"edge_cells":2}],
        "provenance":"synthetic boundary check"
    });
    let mut events = Vec::new();
    for (i, (east, north)) in [(1., 6.), (2.75, 7.), (3., 7.), (2., 8.)]
        .into_iter()
        .enumerate()
    {
        let flow = |sequence, body: Value| json!({"at":at,"sequence":sequence,"action":{"kind":"nitrogen","flow":body}});
        events.push(flow(
            i,
            json!({"process":"apply","east_m":east,"north_m":north,"mg_n":10}),
        ));
        events.push(flow(
            4 + i,
            json!({"process":"uptake","plant":1,"east_m":east,"north_m":north,"max_mg_n":10}),
        ));
    }
    source["events"] = events.into();
    for width in [1, 2, 5, 10] {
        source["physical_soil"]["landscape_grid"] =
            json!({"columns":10/width,"rows":10/width,"width_m":width});
        let mut run = Run::from_json(&serde_json::to_vec(&source)?)?;
        let state = run.seek(at)?;
        let nitrogen = state.nitrogen.as_ref().unwrap();
        let receipts: Vec<_> = nitrogen
            .boundary_transfers
            .iter()
            .filter(|r| r.sequence >= 4)
            .map(|r| r.moved_mg_n)
            .collect();
        assert_eq!(receipts, [10, 10, 0, 0], "landscape width {width}");
        assert_eq!(state.plants[0].tracked_mg_n, 20);
        assert_eq!(nitrogen.residual_mg_n(&state.plants), 0);
    }
    Ok(())
}

#[test]
fn mixed_surface_fields_preserve_both_stocks_across_non_nested_boundaries() -> Result<()> {
    use ecosim::{Grid, Metres};
    let mut doc: Value = serde_json::from_slice(TILED)?;
    // A 4 × 4 m store crosses the 5 m display grid at x=5. A second stock
    // occupies a single 1 m² cell at the opposite corner.
    doc["nitrogen_tiles"]["coarse_tiles"] = json!([{"west_column":4,"south_row":0,"edge_cells":4}]);
    doc["events"] = json!([
      {"at":INPUT,"sequence":0,"action":{"kind":"nitrogen","flow":{"process":"apply","east_m":4.5,"north_m":1.,"mg_n":40}}},
      {"at":INPUT,"sequence":1,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":2,"mg_n":16}}},
      {"at":INPUT,"sequence":2,"action":{"kind":"incorporate","plant":2}},
      {"at":INPUT,"sequence":3,"action":{"kind":"nitrogen","flow":{"process":"apply","east_m":9.5,"north_m":9.5,"mg_n":5}}}
    ]);
    let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
    assert!(run.surface_nitrogen_on(run.garden().grid())?.is_none());
    run.seek(INPUT)?;
    let hash = run.state().hash()?;
    let field = run.surface_nitrogen_on(run.garden().grid())?.unwrap();
    assert_eq!(field.mineral_mg_n_m2, [0.4, 1.2, 0., 0.2]);
    assert_eq!(field.residue_mg_n_m2, [0.16, 0.48, 0., 0.]);
    for columns in [1, 2, 4, 5, 10, 20] {
        let width = 10. / f64::from(columns);
        let target = Grid {
            columns,
            rows: columns,
            width_m: Metres(width),
        };
        let field = run.surface_nitrogen_on(&target)?.unwrap();
        for (observed, mg) in [(field.mineral_mg_n_m2, 45.), (field.residue_mg_n_m2, 16.)] {
            assert!((observed.iter().sum::<f64>() * width.powi(2) - mg).abs() < 1e-12);
        }
    }
    assert_eq!(run.state().hash()?, hash);
    assert!(
        run.surface_nitrogen_on(&Grid {
            columns: 1,
            rows: 1,
            width_m: Metres(1.)
        })
        .is_err()
    );
    Ok(())
}
