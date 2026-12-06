use ecosim::{Tick, living::Run};
use serde_json::{Value, json};
fn scenario() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/habitat-movement.json")).unwrap()
}
fn run(v: &Value) -> Run {
    Run::from_json(&serde_json::to_vec(v).unwrap()).unwrap()
}
#[test]
fn movement_is_simultaneous_conservative_and_open_to_explicit_immigration() {
    let mut r = run(&scenario());
    let t = Tick(r.state().at.0 + 900);
    let s = r.seek(t).unwrap();
    let mammal = &s.fauna[&1];
    assert_eq!(
        (
            mammal.in_patch[&10],
            mammal.in_patch[&20],
            mammal.emigrated,
            mammal.between_patch_transfers,
            mammal.residual()
        ),
        (70, 20, 10, 20, 0)
    );
    let bird = &s.fauna[&2];
    assert_eq!(
        (
            bird.initial,
            bird.immigrated,
            bird.in_patch[&20],
            bird.between_patch_transfers,
            bird.residual()
        ),
        (0, 3, 3, 0, 0)
    );
    let end = r.garden().end_exclusive();
    let hash = r.seek(end).unwrap().hash().unwrap();
    assert_eq!(r.state().fauna[&1].in_patch[&10], 59);
    assert_eq!(r.state().fauna[&1].in_patch[&20], 24);
    assert_eq!(r.state().fauna[&1].emigrated, 17);
    assert_eq!(r.state().fauna[&2].in_patch[&10], 3);
    let mut child = r.fork(t).unwrap();
    assert_eq!(child.seek(end).unwrap().hash().unwrap(), hash);
    r.seek(t).unwrap();
    assert_eq!(r.seek(end).unwrap().hash().unwrap(), hash);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fauna.json");
    r.save(&path).unwrap();
    assert_eq!(Run::load(&path).unwrap().state().hash().unwrap(), hash);
}
#[test]
fn keyed_flux_is_independent_of_row_order_grid_width_and_integration_subdivision() {
    let mut v = scenario();
    v["habitat_movement"]["populations"][0]["rows"][0]["initial"] = 4_000_000_003u32.into();
    let mut a = run(&v);
    let end = a.garden().end_exclusive();
    let expected = serde_json::to_value(&a.seek(end).unwrap().fauna).unwrap();
    let graph = &mut v["habitat_movement"];
    graph["populations"].as_array_mut().unwrap().reverse();
    graph["patches"].as_array_mut().unwrap().reverse();
    for p in graph["populations"].as_array_mut().unwrap() {
        p["rows"].as_array_mut().unwrap().reverse();
        for row in p["rows"].as_array_mut().unwrap() {
            row["routes"].as_array_mut().unwrap().reverse();
        }
    }
    v["step_seconds"] = 450.into();
    v["environment"]["grid"] = json!({"columns":4,"rows":2,"width_m":1});
    v["environment"]["capacity_m"] = json!(vec![0.015; 8]);
    v["environment"]["initial_water_m"] = json!(vec![0.002; 8]);
    let mut b = run(&v);
    assert_eq!(
        serde_json::to_value(&b.seek(end).unwrap().fauna).unwrap(),
        expected
    );
    assert_eq!(b.state().fauna[&1].residual(), 0);
}
#[test]
fn invalid_corridors_patch_geometry_and_external_arrivals_rejected() {
    for i in 0..8 {
        let mut v = scenario();
        let m = &mut v["habitat_movement"];
        match i {
            0 => m["patches"][1]["west_m"] = 1.into(),
            1 => m["patches"][1]["north_m"] = 9.into(),
            2 => m["populations"][0]["rows"][1]["patch"] = 10.into(),
            3 => m["populations"][0]["rows"][0]["routes"][0]["destination"] = json!({"patch":999}),
            4 => m["populations"][0]["rows"][0]["routes"][1]["destination"] = json!({"patch":10}),
            5 => m["period_seconds"] = 899.into(),
            6 => m["immigration"][0]["at"] = 1718928901.into(),
            _ => m["immigration"][0]["source"] = " ".into(),
        }
        assert!(Run::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}

#[test]
fn interval_census_counts_actual_routes_and_balances_each_patch() -> ecosim::Result<()> {
    let mut scene = scenario();
    scene["step_seconds"] = json!(450);
    let mut r = run(&scene);
    let origin = r.state().at;
    let at = |step: i64| Tick(origin.0 + step * 450);
    let end_hash = r.seek(at(4))?.hash()?;
    let c = r.habitat_census(1, origin, at(4), || false)?;
    assert_eq!(c.closing_state_sha256, end_hash);
    assert_eq!(c.movement_occasions, 2);
    let west = &c.patches[&10];
    assert_eq!(
        (
            west.opening,
            west.closing,
            west.from_other_patches,
            west.to_other_patches,
            west.emigrated
        ),
        (100, 59, 10, 34, 17)
    );
    assert_eq!(
        west.routes
            .iter()
            .map(|r| (r.destination_patch, r.passages))
            .collect::<Vec<_>>(),
        [(None, 17), (Some(10), 119), (Some(20), 34)]
    );
    let bird = r.habitat_census(2, at(1), at(3), || false)?;
    assert_eq!(bird.movement_occasions, 1);
    assert_eq!(
        serde_json::to_value(&bird.immigration)?[0]["source"],
        "synthetic regional bird population"
    );
    assert_eq!(bird.patches[&20].immigrated, 3);
    assert_eq!(bird.patches[&20].routes[0].passages, 0);
    let second = r.habitat_census(2, at(2), at(4), || false)?;
    assert!(second.immigration.is_empty());
    assert_eq!(second.patches[&10].closing, 3);
    assert_eq!(second.patches[&20].routes[0].passages, 3);
    let instant = r.habitat_census(2, at(2), at(2), || false)?;
    assert_eq!(instant.patches[&20].opening, 3);
    assert_eq!(instant.movement_occasions, 0);
    assert_eq!(instant.opening_state_sha256, instant.closing_state_sha256);
    for (id, start, end) in [
        (8, origin, at(4)),
        (1, at(4), at(1)),
        (1, Tick(origin.0 + 1), at(2)),
        (1, origin, at(5)),
    ] {
        assert!(r.habitat_census(id, start, end, || false).is_err());
    }
    let mut calls = 0;
    assert!(matches!(
        r.habitat_census(1, origin, at(4), || {
            calls += 1;
            calls == 3
        }),
        Err(ecosim::Error::Cancelled)
    ));
    assert_eq!(r.state().hash()?, end_hash);
    Ok(())
}
