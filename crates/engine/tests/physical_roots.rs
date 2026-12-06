use ecosim::{
    Tick,
    living::{Action, Event, Run},
};
use serde_json::{Value, json};
const FIXTURE: &[u8] = include_bytes!("../../../data/physical-roots.json");

fn scene() -> Value {
    let mut d: Value = serde_json::from_slice(FIXTURE).unwrap();
    d["environment"]["grid"] = json!({"columns":1,"rows":1,"width_m":10});
    d["environment"]["initial_water_m"] = json!([0.002]);
    d["environment"]["capacity_m"] = json!([0.02]);
    for f in d["environment"]["forcing"].as_array_mut().unwrap() {
        f["rain_m"] = json!(0);
    }
    d["plants"].as_array_mut().unwrap().truncate(1);
    d["plants"][0]["east_m"] = json!(1.5);
    d["plants"][0]["north_m"] = json!(1);
    let rect = json!({"west_m":0,"east_m":2,"south_m":0,"north_m":2});
    d["physical_soil"]["zones"] = json!({"1":{"area":rect,"depth_m":0.05}});
    d["physical_soil"]["irrigation_areas"] =
        json!({"1":rect,"2":{"west_m":2,"east_m":4,"south_m":0,"north_m":2}});
    d["events"] = json!([]);
    d
}
fn run(d: &Value) -> Run {
    Run::from_json(&serde_json::to_vec(d).unwrap()).unwrap()
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-12, "{x} versus {y}");
}

#[test]
fn shallow_overlapping_roots_only_deplete_the_union_and_share_it() {
    let mut d = scene();
    let mut single = run(&d);
    let end = single.garden().end_exclusive();
    close(single.seek(end).unwrap().plants[0].received_m3, 0.002);
    let mut plant = d["plants"][0].clone();
    plant["id"] = json!(2);
    plant["root_zone"] = json!(2);
    d["plants"].as_array_mut().unwrap().push(plant);
    d["physical_soil"]["zones"]["2"] =
        json!({"area":{"west_m":1,"east_m":3,"south_m":0,"north_m":2},"depth_m":0.05});
    let mut both = run(&d);
    let s = both.seek(end).unwrap();
    // Union 6 m² x 1/4 of soil depth x 0.002 m initial water.
    close(s.budget.transpiration_m3, 0.003);
    for p in &s.plants {
        close(p.received_m3, 0.0015);
        assert!(p.unmet_m3 > 0.);
    }
    close(s.soil_m3[0], 0.197);
    close(s.budget.water_residual_m3, 0.);
    let hash = s.hash().unwrap();
    d["plants"].as_array_mut().unwrap().reverse();
    assert_eq!(run(&d).seek(end).unwrap().hash().unwrap(), hash);
}

#[test]
fn water_outside_roots_stays_outside_in_the_same_cell_and_replays() {
    let mut d = scene();
    d["environment"]["initial_water_m"] = json!([0]);
    let mut base = run(&d);
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let at = Tick(start.0 + base.step_seconds());
    base.seek(at).unwrap();
    for (area, expected) in [(1, 0.01), (2, 0.)] {
        let mut child = base.fork(at).unwrap();
        child
            .schedule(Event {
                at: Tick(at.0 + child.step_seconds()),
                sequence: 1,
                action: Action::IrrigateArea {
                    area,
                    volume_m3: 0.04,
                },
            })
            .unwrap();
        let s = child.seek(end).unwrap();
        close(s.plants[0].received_m3, expected);
        close(s.soil_m3[0], 0.04 - expected);
        close(s.budget.water_residual_m3, 0.);
        let hash = s.hash().unwrap();
        let bounds =
            serde_json::from_value(json!({"west_m":0,"east_m":1,"south_m":0,"north_m":2})).unwrap();
        let report = child
            .planning_water_use(at, end, &[bounds], || false)
            .unwrap();
        let water = &report.areas[0];
        // Half of zone 1 in the same coarse cell as zone 2. Only the wetted
        // zone has stored water at the close, including water below the roots.
        close(water.soil_storage[0].opening_m3, 0.);
        close(
            water.soil_storage[0].closing_m3 + water.soil_withdrawal_m3,
            if area == 1 { 0.02 } else { 0. },
        );
        child.seek(start).unwrap();
        assert_eq!(child.seek(end).unwrap().hash().unwrap(), hash);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("branch.json");
        child.save(&path).unwrap();
        assert_eq!(Run::load(&path).unwrap().state().hash().unwrap(), hash);
    }
    close(base.seek(end).unwrap().budget.transpiration_m3, 0.);
}

#[test]
fn partial_depth_and_overflow_are_booked_to_the_original_layers() {
    let mut d = scene();
    d["environment"]["initial_water_m"] = json!([0]);
    d["soil_profile"]["lower"] =
        json!([{"thickness_m":0.2,"capacity_m":[0.02],"initial_water_m":[0.]}]);
    d["physical_soil"]["zones"]["1"]["depth_m"] = json!(0.25);
    let mut r = run(&d);
    let t = Tick(r.garden().start().0 + r.step_seconds());
    r.schedule(Event {
        at: t,
        sequence: 1,
        action: Action::IrrigateArea {
            area: 1,
            volume_m3: 0.20,
        },
    })
    .unwrap();
    let s = r.seek(t).unwrap();
    close(s.layer_fluxes[0].downward_m3, 0.12);
    close(s.layer_fluxes[1].downward_m3, 0.04);
    close(s.budget.drainage_m3, 0.04);
    close(s.soil_m3[0], 0.08);
    close(s.soil_m3[1], 0.08);
    let end = r.garden().end_exclusive();
    let s = r.seek(end).unwrap();
    assert!(s.layer_fluxes[1].uptake_m3 > 0.);
    assert!(s.layer_fluxes[1].uptake_m3 <= 0.02 + 1e-12);
    close(s.budget.water_residual_m3, 0.);
}

#[test]
fn contradictory_roots_or_invalid_site_geometry_fail_at_load() {
    for (path, v) in [
        ("/plants/0/root_zone", json!(99)),
        ("/plants/0/east_m", json!(5)),
        ("/physical_soil/zones/1/area/east_m", json!(12)),
        ("/physical_soil/zones/1/depth_m", json!(0.3)),
        ("/physical_soil/irrigation_areas/1/east_m", json!(0)),
    ] {
        let mut d = scene();
        *d.pointer_mut(path).unwrap() = v;
        assert!(Run::from_json(&serde_json::to_vec(&d).unwrap()).is_err());
    }
    let mut d = scene();
    d["plants"][0]["roots"] = json!([]);
    assert!(Run::from_json(&serde_json::to_vec(&d).unwrap()).is_err());
}

#[test]
fn management_uses_site_zones_for_transplants_and_established_seeds_with_organs() {
    let mut d = scene();
    let organs: Value =
        serde_json::from_slice(include_bytes!("../../../data/organs.json")).unwrap();
    d["model"] = json!("living-garden");
    d.as_object_mut()
        .unwrap()
        .remove("leaf_m2_per_mol_structural_c");
    d["organ_allocation"] = organs["organ_allocation"].clone();
    let mut specimen = d["plants"][0].clone();
    specimen["id"] = json!(2);
    let start = d["environment"]["forcing"][0]["start"].as_i64().unwrap();
    d["events"] = json!([
        {"at":start+900,"sequence":1,"action":{"kind":"sow","lot":8,"form":"bean","east_m":1,"north_m":1,"count":1,"mol_c_per_seed":0.1}},
        {"at":start+1800,"sequence":2,"action":{"kind":"establish","lot":8,"seedling":{"id":3,"height_m":0.1,"structural_mol_c":0.05,"root_zone":1}}},
        {"at":start+1800,"sequence":3,"action":{"kind":"transplant","specimen":specimen}}
    ]);
    let mut r = run(&d);
    let end = r.garden().end_exclusive();
    let s = r.seek(end).unwrap();
    assert_eq!(s.plants.len(), 3);
    for p in &s.plants {
        assert_eq!(p.root_zone, Some(1));
        assert!(p.received_m3 > 0.);
    }
    close(s.budget.transpiration_m3, 0.002);
    close(s.budget.carbon_residual_mol_c, 0.);
    close(s.budget.water_residual_m3, 0.);
}

#[test]
fn retained_soils_project_each_layer_onto_a_different_landscape() {
    let mut d: Value = serde_json::from_slice(FIXTURE).unwrap();
    let native: ecosim::Grid = serde_json::from_value(d["environment"]["grid"].clone()).unwrap();
    let target = ecosim::Grid {
        columns: 2,
        rows: 2,
        width_m: ecosim::Metres(5.),
    };
    let lower: Vec<_> = (0..25).map(|i| 0.001 * f64::from(i)).collect();
    d["soil_profile"]["lower"] =
        json!([{"thickness_m":0.2,"capacity_m":vec![0.05;25],"initial_water_m":lower}]);
    d["physical_soil"]["landscape_grid"] = json!(target);
    let mut expected = [0.; 4];
    for (i, depth) in lower.into_iter().enumerate() {
        for overlap in native.overlaps(ecosim::CellId(i as u32), &target).unwrap() {
            expected[overlap.target.0 as usize] += depth * 4. * overlap.source_fraction;
        }
    }
    let mut r = run(&d);
    assert_eq!(r.garden().grid().columns, 2);
    let s = r.state();
    assert_eq!(s.soil_m3.len(), 8);
    for (v, e) in s.soil_m3[4..].iter().zip(expected) {
        close(*v, e);
    }
    for p in &s.plants {
        assert_eq!(
            p.cell,
            target
                .locate(ecosim::Metres(p.east_m), ecosim::Metres(p.north_m))
                .unwrap()
        );
    }
    let end = r.garden().end_exclusive();
    let s = r.seek(end).unwrap();
    close(s.budget.water_residual_m3, 0.);
    close(
        s.soil_m3.iter().sum(),
        s.physical_water_m3.as_ref().unwrap().iter().sum(),
    );
    let hash = s.hash().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("grid.json");
    r.save(&file).unwrap();
    assert_eq!(Run::load(&file).unwrap().state().hash().unwrap(), hash);
    d["physical_soil"]["landscape_grid"]["rows"] = json!(3);
    assert!(Run::from_json(&serde_json::to_vec(&d).unwrap()).is_err());
}

#[test]
fn interrupted_replay_resumes_exactly_across_daily_checkpoints() {
    let mut r = Run::from_json(FIXTURE).unwrap();
    let end = r.garden().end_exclusive();
    let start = r.garden().start();
    let step = r.step_seconds();
    let mut checks = 0;
    let result = r.seek_interruptible(end, || {
        checks += 1;
        checks == 110
    });
    assert!(matches!(result, Err(ecosim::Error::Cancelled)));
    let cursor = r.state().at;
    assert!(cursor.0 >= start.0 + 86400 && cursor < end);
    assert_eq!((cursor.0 - start.0) % step, 0);
    let mut reference = Run::from_json(FIXTURE).unwrap();
    assert_eq!(
        r.state().hash().unwrap(),
        reference.seek(cursor).unwrap().hash().unwrap()
    );
    assert!(matches!(
        r.seek_interruptible(start, || true),
        Err(ecosim::Error::Cancelled)
    ));
    assert_eq!(r.state().at, cursor);
    assert_eq!(
        r.seek(end).unwrap().hash().unwrap(),
        reference.seek(end).unwrap().hash().unwrap()
    );
    assert_eq!(
        r.seek(start).unwrap().hash().unwrap(),
        reference.seek(start).unwrap().hash().unwrap()
    );
}

#[test]
fn native_probes_retain_the_opening_layer_and_resolve_later_root_depletion() {
    use ecosim::Metres;
    let mut d = scene();
    d["environment"]["grid"] = json!({"columns":2,"rows":2,"width_m":5});
    d["environment"]["initial_water_m"] = json!([0., 0., 0., 0.]);
    d["environment"]["capacity_m"] = json!(vec![0.02; 4]);
    d["physical_soil"]["landscape_grid"] = json!({"columns":1,"rows":1,"width_m":10});
    d["initial_soil_surveys"] = json!([{
        "source":"synthetic probe test","observation_period":"opening","support_note":"one cell per probe",
        "projection_sha256":"a".repeat(64),"base_scenario_sha256":"b".repeat(64),
        "readings":[{"column":0,"row":0,"layer":0,"sensor_depth_m":0.05,"theta_m3_m3":0.01},
                    {"column":1,"row":0,"layer":0,"sensor_depth_m":0.10,"theta_m3_m3":0.03}]
    }]);
    let mut r = run(&d);
    let before = r.soil_water_snapshot();
    let read = |s: &ecosim::living::SoilWaterSnapshot, x, z0, z1| {
        s.soil_sample(Metres(x), Metres(1.), Metres(z0), Metres(z1))
            .unwrap()
    };
    close(
        before.depths_m(0, [0, 0], [1, 1]).unwrap().next().unwrap(),
        0.002,
    );
    close(read(&before, 1., 0., 0.05).theta_m3_m3, 0.01);
    r.seek(r.garden().end_exclusive()).unwrap();
    let end = r.soil_water_snapshot();
    close(read(&end, 1., 0., 0.05).theta_m3_m3, 0.);
    close(read(&end, 1., 0.05, 0.2).theta_m3_m3, 0.01);
    let covered = read(&end, 1., 0., 0.2);
    close(covered.theta_m3_m3, 0.0075);
    close(covered.water_depth_m, 0.0015);
    assert_eq!((covered.west_m, covered.east_m), (0., 2.));
    close(
        end.opening_reading(&covered, 0).unwrap().1.theta_m3_m3,
        0.01,
    );
    close(read(&end, 2., 0., 0.2).theta_m3_m3, 0.01);
    let east = read(&end, 5., 0., 0.2);
    close(east.theta_m3_m3, 0.03);
    assert_eq!(end.opening_reading(&east, 0).unwrap().1.column, 1);
    close(read(&before, 1., 0., 0.05).theta_m3_m3, 0.01);
    close(r.state().soil_m3[0], 0.198);
    close(r.state().budget.water_residual_m3, 0.);
    for (x, top, bottom) in [
        (10., 0., 0.2),
        (f64::NAN, 0., 0.1),
        (1., 0.2, 0.2),
        (1., -0.1, 0.1),
        (1., 0., 0.3),
    ] {
        assert!(
            end.soil_sample(Metres(x), Metres(1.), Metres(top), Metres(bottom))
                .is_err()
        );
    }
}

#[test]
fn sparse_footprints_can_share_a_large_mesh_while_dense_targets_remain_bounded() {
    // 16,384 stores and 1,600 declared footprints. A global cross product would
    // reject the sparse case even though it needs only 1,600 target entries.
    let mut d = scene();
    let env = &mut d["environment"];
    env["grid"] = json!({"columns":128,"rows":128,"width_m":1});
    env["initial_water_m"] = json!(vec![0.; 128 * 128]);
    env["capacity_m"] = json!(vec![0.02; 128 * 128]);
    let mut weather = env["forcing"][1].clone();
    let start = weather["start"].as_i64().unwrap();
    weather["end"] = json!(start + 3600);
    env["forcing"] = json!([weather]);
    d["physical_soil"]["zones"] = json!({});
    d["physical_soil"]["irrigation_areas"] = json!({});
    for i in 0..800 {
        let x = i % 128;
        let y = i / 128;
        let rect = json!({"west_m":x,"east_m":x+1,"south_m":y,"north_m":y+1});
        let id = (i + 1).to_string();
        d["physical_soil"]["zones"][&id] = json!({"area":rect,"depth_m":0.2});
        d["physical_soil"]["irrigation_areas"][&id] = rect;
    }
    let plant = &mut d["plants"][0];
    plant["east_m"] = json!(31.5);
    plant["north_m"] = json!(6.5);
    plant["root_zone"] = json!(800);
    d["events"] = json!([{"at":start+900,"sequence":1,"action":{"kind":"irrigate_area","area":800,"volume_m3":0.01}}]);
    let mut sparse = run(&d);
    let state = sparse.seek(Tick(start + 3600)).unwrap();
    let soil = state.physical_water_m3.as_ref().unwrap();
    assert_eq!(soil.len(), 128 * 128);
    assert_eq!(soil.iter().filter(|&&v| v > 0.).count(), 1);
    assert!(state.plants[0].received_m3 > 0.);
    close(soil[799] + state.plants[0].received_m3, 0.01);
    close(state.budget.water_residual_m3, 0.);
    // The limit still counts actual memberships, including unused zones.
    for i in 1..=64 {
        d["physical_soil"]["zones"][i.to_string()]["area"] =
            json!({"west_m":0,"east_m":128,"south_m":0,"north_m":128});
    }
    assert!(matches!(
        Run::from_json(&serde_json::to_vec(&d).unwrap()),
        Err(ecosim::Error::Invalid("physical soil target limit"))
    ));
}

#[test]
fn rooted_water_integrates_unequal_stores_at_the_observed_boundary() {
    use ecosim::{Metres, uptake::PlantId};
    let mut d = scene();
    let env = &mut d["environment"];
    env["grid"] = json!({"rows":2,"columns":2,"width_m":5});
    env["initial_water_m"] = json!([0.01, 0.03, 0., 0.]);
    env["capacity_m"] = json!([0.05, 0.05, 0.05, 0.05]);
    let area = json!({"west_m":1,"east_m":7,"south_m":0,"north_m":2});
    d["physical_soil"]["zones"] =
        json!({"1":{"area":area,"depth_m":0.15},"2":{"area":area,"depth_m":0.05}});
    let mut other = d["plants"][0].clone();
    other["id"] = json!(2);
    other["root_zone"] = json!(2);
    d["plants"].as_array_mut().unwrap().push(other);
    let start = d["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let removal = Tick(start + 900);
    d["events"] = json!([{"at":removal,"sequence":1,"action":{"kind":"remove","plant":1}}]);
    for width in [1, 5, 10] {
        d["physical_soil"]["landscape_grid"] =
            json!({"columns":10/width,"rows":10/width,"width_m":width});
        let mut r = run(&d);
        let opening = r.soil_water_snapshot();
        let sample = opening.root_zone_water(PlantId(1)).unwrap();
        close(sample.soil_volume_m3, 1.8);
        close(sample.stored_water_m3, 0.15);
        close(sample.theta_m3_m3, 0.15 / 1.8);
        close(
            opening.root_zone_water(PlantId(2)).unwrap().stored_water_m3,
            0.05,
        );
        close(
            opening
                .soil_sample(Metres(1.5), Metres(1.), Metres(0.), Metres(0.15))
                .unwrap()
                .theta_m3_m3,
            0.05,
        );
        r.seek(removal).unwrap();
        assert!(r.soil_water_snapshot().root_zone_water(PlantId(1)).is_err());
        close(
            opening.root_zone_water(PlantId(1)).unwrap().stored_water_m3,
            0.15,
        );
    }
    let cell_roots = Run::from_json(include_bytes!("../../../data/layered.json")).unwrap();
    assert!(
        cell_roots
            .soil_water_snapshot()
            .root_zone_water(PlantId(1))
            .is_err()
    );
}

#[test]
fn local_cuts_across_cell_edges_preserve_probe_and_layer_water() {
    use ecosim::Metres;
    let mut d = scene();
    d["environment"]["grid"] = json!({"columns":2,"rows":2,"width_m":5});
    d["environment"]["initial_water_m"] = json!([0.002, 0.004, 0.006, 0.008]);
    d["environment"]["capacity_m"] = json!(vec![0.02; 4]);
    d["physical_soil"]["irrigation_areas"]["2"] =
        json!({"west_m":4,"east_m":6,"south_m":1,"north_m":3});
    let at = d["environment"]["forcing"][0]["start"].as_i64().unwrap() + 900;
    d["events"] = json!([{"at":at,"sequence":1,"action":{"kind":"irrigate_area","area":2,"volume_m3":0.012}}]);
    let mut reference = run(&d);
    d["physical_soil"]["subdivision"] = json!("cell_local");
    let mut local = run(&d);
    for r in [&mut reference, &mut local] {
        r.seek(Tick(at)).unwrap();
    }
    let before = reference.soil_water_snapshot();
    let after = local.soil_water_snapshot();
    // Includes exact cut edges, both sides of the reporting boundary and untouched soil.
    for (east, north) in [(4., 1.), (5., 2.), (6., 2.), (5., 3.), (0., 5.), (9., 9.)] {
        let sample = |s: &ecosim::living::SoilWaterSnapshot| {
            s.sample_layer(Metres(east), Metres(north), 0).unwrap()
        };
        let a = sample(&before);
        let b = sample(&after);
        close(a.water_depth_m, b.water_depth_m);
        assert_eq!(
            (a.property_row, a.property_column),
            (b.property_row, b.property_column)
        );
        if north >= 5. {
            close((b.east_m - b.west_m) * (b.north_m - b.south_m), 25.);
        }
    }
    for (&a, &b) in reference.state().soil_m3.iter().zip(&local.state().soil_m3) {
        close(a, b);
    }
    close(local.state().budget.water_residual_m3, 0.);
}
