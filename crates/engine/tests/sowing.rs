use ecosim::{
    Result, Tick,
    living::{Action, Event, Run},
};
use serde_json::{Value, json};

const BASE: &[u8] = include_bytes!("../../../data/layered.json");
const PLAN: &[u8] = include_bytes!("../../../data/sowing.json");

#[test]
fn forks_inherit_work_limits_and_archives_require_the_readers_budget() -> Result<()> {
    use ecosim::{Error, living::ReplayBudget};
    let open = |budget| Run::from_json_with_budget(BASE, budget, || false);
    let Err(Error::ReplayWorkLimit { estimated, .. }) = open(ReplayBudget(1.try_into().unwrap()))
    else {
        panic!("expected the work estimate for the opening plot");
    };
    let opening_budget = ReplayBudget(estimated.try_into().unwrap());
    let mut base = open(opening_budget)?;
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let mut limited = base.fork(start)?;
    let before = limited.manifest_hash()?;
    let plan: Vec<Event> = serde_json::from_slice(PLAN)?;
    assert!(matches!(
        limited.schedule_many(plan.clone()),
        Err(Error::ReplayWorkLimit { .. })
    ));
    assert_eq!(limited.manifest_hash()?, before);

    let mut larger = open(ReplayBudget::default())?;
    assert_eq!(base.manifest_hash()?, larger.manifest_hash()?);
    assert_eq!(base.seek(end)?.hash()?, larger.seek(end)?.hash()?);
    let mut planted = larger.fork(start)?;
    planted.schedule_many(plan)?;
    let expected = planted.seek(end)?.hash()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("planted.archive");
    planted.save(&path)?;
    assert!(matches!(
        Run::load_with_budget(&path, opening_budget, || false),
        Err(Error::ReplayWorkLimit { .. })
    ));
    let replay = Run::load_with_budget(&path, ReplayBudget::default(), || false)?;
    assert_eq!(replay.state().hash()?, expected);
    Ok(())
}

#[test]
fn bare_plot_seed_accounting_and_disk_replay() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(BASE)?;
    doc["plants"] = json!([]);
    let mut base = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let mut branch = base.fork(start)?;
    let mut plan: Vec<Event> = serde_json::from_slice(PLAN)?;
    plan.reverse();
    branch.schedule_many(plan)?;
    let first = branch.seek(Tick(start.0 + 900))?;
    assert_eq!(first.seed_lots[&42].count, 20);
    assert_eq!(first.budget.imported_mol_c, 0.02);
    let s = branch.seek(end)?;
    assert_eq!(s.seed_lots[&42].count, 17);
    assert_eq!(s.seed_lots[&42].cell.0, 0);
    assert_eq!(s.stored_carbon_mol(), 0.017);
    assert_eq!(s.budget.harvest_mol_c, 0.003);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-15);
    let hash = s.hash()?;
    assert!(base.seek(end)?.seed_lots.is_empty());
    assert!(branch.seek(start)?.seed_lots.is_empty());
    assert_eq!(branch.seek(end)?.hash()?, hash);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sowing.json");
    branch.save(&path)?;
    assert_eq!(Run::load(&path)?.state().hash()?, hash);
    Ok(())
}

#[test]
fn overdraw_future_conflicts_and_reused_lots_reject_the_entire_plan() -> Result<()> {
    let mut r = Run::from_json(BASE)?;
    let plan: Vec<Event> = serde_json::from_slice(PLAN)?;
    r.schedule_many(plan.clone())?;
    let manifest = r.manifest_hash()?;
    for action in [
        Action::CollectSeeds { lot: 42, count: 20 },
        Action::CollectSeeds { lot: 43, count: 1 },
        Action::CollectSeeds { lot: 42, count: 0 },
        plan[0].action.clone(),
    ] {
        assert!(
            r.schedule(Event {
                at: plan[0].at,
                sequence: 12,
                action
            })
            .is_err()
        );
        assert_eq!(r.manifest_hash()?, manifest);
    }
    let end = r.garden().end_exclusive();
    r.schedule(Event {
        at: end,
        sequence: 13,
        action: Action::CollectSeeds { lot: 42, count: 17 },
    })?;
    assert!(
        r.schedule(Event {
            at: end,
            sequence: 14,
            action: plan[0].action.clone()
        })
        .is_err()
    );
    assert!(r.seek(end)?.seed_lots.is_empty());
    Ok(())
}

const ESTABLISH: &[u8] = include_bytes!("../../../data/establishment.json");

#[test]
fn established_seed_transfers_carbon_and_grows_after_its_boundary() -> Result<()> {
    let mut parent = Run::from_json(BASE)?;
    parent.schedule_many(serde_json::from_slice(PLAN)?)?;
    let fork_at = Tick(1718972100);
    parent.seek(fork_at)?;
    let mut branch = parent.fork(fork_at)?;
    branch.schedule_many(serde_json::from_slice(ESTABLISH)?)?;
    assert_eq!(branch.next_plant_id()?.0, 4);
    let boundary = Tick(1718973000);
    let origin = parent.seek(boundary)?;
    let s = branch.seek(boundary)?;
    assert_eq!(s.seed_lots[&42].count, 19);
    let p = &s.plants[2];
    assert_eq!(p.seed_lot, Some(42));
    assert_eq!(p.cell, s.seed_lots[&42].cell);
    assert_eq!(p.structural_mol_c + p.reserve_mol_c, 0.001);
    assert_eq!(p.received_m3, 0.);
    assert_eq!(p.sampled_ppfd, None);
    assert_eq!(s.budget.imported_mol_c, origin.budget.imported_mol_c);
    assert!((s.stored_carbon_mol() - origin.stored_carbon_mol()).abs() < 1e-14);
    let end = branch.garden().end_exclusive();
    let state = branch.seek(end)?;
    assert_eq!(state.seed_lots[&42].count, 16);
    assert!(state.plants[2].structural_mol_c > 0.0007);
    assert!(state.plants[2].received_m3 > 0.);
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-14);
    let hash = state.hash()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("established.json");
    branch.save(&path)?;
    let mut replay = Run::load(&path)?;
    assert_eq!(replay.seek(fork_at)?.plants.len(), 2);
    assert_eq!(replay.seek(end)?.hash()?, hash);
    Ok(())
}

#[test]
fn establishment_rejects_insufficient_stock_and_invalid_specimens() -> Result<()> {
    let mut r = Run::from_json(BASE)?;
    r.schedule_many(serde_json::from_slice(PLAN)?)?;
    let manifest = r.manifest_hash()?;
    for (pointer, value) in [
        ("/action/seedling/id", json!(1)),
        ("/action/seedling/structural_mol_c", json!(0.002)),
        ("/action/seedling/roots/0/east_cells", json!(-1)),
        ("/action/lot", json!(99)),
        ("/action/seedling/height_m", json!(0)),
    ] {
        let mut doc: Vec<Value> = serde_json::from_slice(ESTABLISH)?;
        *doc[0].pointer_mut(pointer).unwrap() = value;
        assert!(
            r.schedule_many(serde_json::from_value(json!(doc))?)
                .is_err()
        );
        assert_eq!(r.manifest_hash()?, manifest);
    }
    let mut plan: Vec<Event> = serde_json::from_slice(ESTABLISH)?;
    plan.push(Event {
        at: Tick(1718973000),
        sequence: 19,
        action: Action::CollectSeeds { lot: 42, count: 20 },
    });
    assert!(r.schedule_many(plan).is_err());
    Ok(())
}
