use ecosim::{
    Result, Tick,
    living::{EstablishmentOutcome, ExposureStatus, Run},
};
use serde_json::{Value, json};
const SCENE: &[u8] = include_bytes!("../../../data/animal-seed-carriage.json");
fn t(boundary: i64) -> Tick {
    Tick(1718971200 + 900 * boundary)
}
fn fixture() -> Value {
    serde_json::from_slice(SCENE).unwrap()
}
fn run(s: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(s)?)
}

#[test]
fn a_realized_flower_visit_and_two_carrier_edges_move_existing_material() -> Result<()> {
    let mut r = Run::from_json(SCENE)?;
    assert_eq!(
        r.seek(t(2))?.flower_outcomes[0].status,
        ExposureStatus::PollenTransferred
    );
    let s = r.seek(t(5))?;
    let c = &s.seed_carriages[0];
    assert_eq!(
        (c.carriers, c.available_seeds, c.transferred, c.exported),
        (3, 11, 6, 0)
    );
    assert_eq!(s.seed_lots[&20].count, 6);
    assert_eq!(s.seed_lots[&20].parent_lot, Some(19));
    let s = r.seek(t(6))?;
    let c = &s.seed_carriages[0];
    assert_eq!(
        (c.carriers, c.available_seeds, c.transferred, c.exported),
        (3, 6, 3, 3)
    );
    assert_eq!(s.fauna[&8].residual(), 0);
    assert_eq!(s.fauna[&8].emigrated, 4);
    let s = r.seek(t(7))?;
    assert!(s.seed_carriages.is_empty());
    assert_eq!(s.seed_lots[&19].count, 4);
    assert!(!s.seed_lots.contains_key(&20));
    assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
    let n = s.nitrogen.as_ref().unwrap();
    assert_eq!(
        (n.exported_mg_n, n.in_seeds_mg_n, n.residual_mg_n(&s.plants)),
        (8, 8, 0)
    );
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = s.hash()?;
    let file = tempfile::NamedTempFile::new()?;
    r.save(file.path())?;
    assert_eq!(Run::load(file.path())?.state().hash()?, hash);
    Ok(())
}
#[test]
fn absence_at_exposure_keeps_later_carriers_empty_and_rejects_a_dependent_plan() -> Result<()> {
    let mut v = fixture();
    v["habitat_movement"]["immigration"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(run(&v).is_err());
    v["events"].as_array_mut().unwrap().truncate(2);
    let mut r = run(&v)?;
    assert_eq!(
        r.seek(t(2))?.flower_outcomes[0].status,
        ExposureStatus::VectorAbsent
    );
    let s = r.seek(t(5))?;
    assert_eq!(
        (
            s.seed_carriages[0].carriers,
            s.seed_carriages[0].transferred
        ),
        (3, 0)
    );
    assert!(
        r.seek(t(7))?
            .recruitment
            .iter()
            .all(|r| r.outcome == EstablishmentOutcome::NoAvailableSeed)
    );
    // Arriving at the closing boundary is too late for an exposure in the preceding interval.
    v["habitat_movement"]["immigration"][0]["at"] = json!(t(2));
    assert_eq!(
        run(&v)?.seek(t(2))?.flower_outcomes[0].status,
        ExposureStatus::VectorAbsent
    );
    Ok(())
}
#[test]
fn reject_unknown_or_overbooked_routes_and_insufficient_branch_inventory() -> Result<()> {
    for (path, value) in [
        ("/pollination/cohorts/0/exposure/population", json!(11)),
        (
            "/habitat_movement/seed_carriage/0/deposit/east_m",
            json!(0.5),
        ),
        ("/habitat_movement/seed_carriage/1/at", json!(t(5))),
        ("/habitat_movement/seed_carriage/0/at", json!(t(5).0 + 1)),
        ("/habitat_movement/seed_carriage/0/deposit/lot", json!(19)),
        (
            "/habitat_movement/seed_carriage/0/seeds_per_carrier",
            json!(1),
        ),
    ] {
        let mut s = fixture();
        *s.pointer_mut(path).unwrap() = value;
        assert!(run(&s).is_err(), "accepted invalid {path}");
    }
    let mut s = fixture();
    s["habitat_movement"]["immigration"][1]["individuals"] = json!(u32::MAX);
    s["habitat_movement"]["seed_carriage"][0]["seeds_per_carrier"] = json!(u32::MAX);
    s["events"].as_array_mut().unwrap().truncate(2);
    let mut r = run(&s)?;
    let state = r.seek(t(5))?;
    assert_eq!(state.seed_carriages[0].transferred, 11);
    assert_eq!(state.seed_budget.residual(&state.seed_lots), 0);
    Ok(())
}

#[test]
fn carriage_from_sown_inventory_preflights_management_without_demography() -> Result<()> {
    let mut v = fixture();
    v.as_object_mut().unwrap().remove("demography");
    v.as_object_mut().unwrap().remove("pollination");
    v["events"] = json!([
        {"at":t(3),"sequence":1,"action":{"kind":"sow","lot":19,"form":"tree","east_m":0.5,"north_m":0.5,"count":4,"mol_c_per_seed":0.001}},
        {"at":t(7),"sequence":2,"action":{"kind":"collect_seeds","lot":20,"count":1}}
    ]);
    let mut r = run(&v)?;
    let s = r.seek(t(7))?;
    assert_eq!(s.seed_budget.exported, 3);
    assert_eq!(s.seed_budget.collected, 1);
    assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
    v["events"][1]["action"]["count"] = json!(2);
    assert!(run(&v).is_err());
    Ok(())
}

#[test]
fn a_bird_can_enter_excluded_land_while_its_seeds_leave_the_forest_inventory() -> Result<()> {
    let mut v = fixture();
    // Both parent stems remain on forest land. The landing point is in another half-metre cell.
    v["forest_domain"] = json!({"model":"forest-ecoregions","source":"Synthetic pond in a habitat patch",
        "grid":{"columns":4,"rows":2,"width_m":0.5}, "rows_north_to_south":[[1,1,1,1],[1,1,0,1]],
        "regions":[{"code":0,"name":"pond","active":false},{"code":1,"name":"forest","active":true}]});
    let deposit = &mut v["habitat_movement"]["seed_carriage"][0]["deposit"];
    deposit["east_m"] = json!(1.25);
    deposit["north_m"] = json!(0.25);
    // The original managed establishment depends on this very lot. Preflight must catch its loss.
    assert!(run(&v).is_err());
    v["events"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e["action"]["kind"] != "establish");
    let mut r = run(&v)?;
    let s = r.seek(t(5))?;
    let transport = &s.seed_carriages[0];
    let inactive = s.seed_budget.to_inactive_land.as_ref().unwrap();
    let mother_lot = &s.seed_lots[&19];
    assert!(transport.transferred > 0);
    assert_eq!(inactive.count, u64::from(transport.transferred));
    assert_eq!(
        inactive.mg_n,
        inactive.count * u64::from(mother_lot.mg_n_per_seed)
    );
    assert_eq!(
        inactive.mol_c,
        inactive.count as f64 * mother_lot.mol_c_per_seed
    );
    assert_eq!(transport.transferred, transport.exported);
    assert_eq!(s.seed_budget.exported, 0);
    assert!(!s.seed_lots.contains_key(&20));
    assert_eq!(s.fauna[&8].in_patch[&20], transport.carriers);
    assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
    let report = r.interval_balance(t(4), t(5))?;
    let b = &report["balances"];
    for (quantity, tolerance) in [
        ("seed_count", 0.),
        ("tracked_nitrogen_mg", 0.),
        ("carbon_mol_c", 1e-12),
    ] {
        assert!(
            b[quantity]["outputs"]["seeds_to_inactive_land"]["difference"]
                .as_f64()
                .unwrap()
                > 0.
        );
        assert!(b[quantity]["residual"].as_f64().unwrap().abs() <= tolerance);
    }
    assert!(
        r.seek(t(7))?
            .recruitment
            .iter()
            .all(|r| r.outcome == EstablishmentOutcome::NoAvailableSeed)
    );
    Ok(())
}
