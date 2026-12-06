use ecosim::{
    Result, Tick,
    living::{Event, Run},
};
use serde_json::{Value, json};
const SCENE: &[u8] = include_bytes!("../../../data/native-seedlings.json");
const PLAN: &[u8] = include_bytes!("../../../data/seed-dispersal-plan.json");

fn execute(plan: &Value) -> Result<Run> {
    let mut run = Run::from_json(SCENE)?;
    let events: Vec<Event> = serde_json::from_value(plan.clone())?;
    run.schedule_many(events)?;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    Ok(run)
}

#[test]
fn finite_kernel_exports_carbon_and_preserves_parentage() -> Result<()> {
    let mut plan: Value = serde_json::from_slice(PLAN)?;
    let mut run = execute(&plan)?;
    let s = run.state();
    assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
    assert_eq!(
        (
            s.seed_budget.dispersed,
            s.seed_budget.exported,
            s.seed_budget.established
        ),
        (20, 5, 1)
    );
    assert!((s.seed_budget.exported_mol_c - 0.005).abs() < 1e-15);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert_eq!(s.seed_lots[&52].parent_lot, Some(42));
    assert_eq!(s.seed_lots[&52].count, 9);
    assert_eq!(s.plants[2].seed_lot, Some(52));
    assert_eq!(s.plants[2].leaf_profile, Some(1));
    let hash = s.hash()?;
    let start = Tick(1718972100); // The sowing at this boundary is already in opening storage.
    let end = Tick(1718973000);
    let report = run.interval_balance(start, end)?;
    let seeds = &report["balances"]["seed_count"];
    assert_eq!(seeds["stocks"]["sown_origin"]["first"], 20.);
    assert_eq!(seeds["stocks"]["sown_origin"]["second"], 15.);
    assert_eq!(seeds["inputs"]["sown"]["difference"], 0.);
    assert_eq!(seeds["outputs"]["dispersed_off_site"]["difference"], 5.);
    assert_eq!(
        seeds["internal_transfers"]["on_site_landings"]["difference"],
        15.
    );
    assert_eq!(seeds["residual"], 0.);
    let carbon = &report["balances"]["carbon_mol_c"];
    assert_eq!(carbon["inputs"]["imported"]["difference"], 0.);
    assert_eq!(carbon["outputs"]["dispersed_off_site"]["difference"], 0.005);
    let seed_change = carbon["stocks"]["seeds"]["difference"].as_f64().unwrap();
    assert!((seed_change + 0.005).abs() < 1e-15);
    assert!(carbon["residual"].as_f64().unwrap().abs() < 1e-12);
    assert!(run.interval_balance(end, start).is_err());
    assert!(run.interval_balance(end, end).is_err());
    assert!(run.interval_balance(Tick(start.0 + 1), end).is_err());
    assert!(
        run.interval_balance(start, Tick(run.state().at.0 + run.step_seconds()))
            .is_err()
    );
    assert_eq!(run.state().hash()?, hash);
    let mut polls = 0;
    assert!(matches!(
        run.interval_balance_interruptible(start, end, || {
            polls += 1;
            polls >= 2
        }),
        Err(ecosim::Error::Cancelled)
    ));
    assert_eq!(run.state().hash()?, hash);
    let archive = tempfile::NamedTempFile::new()?;
    run.save(archive.path())?;
    assert_eq!(Run::load(archive.path())?.state().hash()?, hash);
    assert_eq!(
        Run::load(archive.path())?.interval_balance(start, end)?,
        report
    );
    run.seek(Tick(1718972100))?;
    assert_eq!(run.seek(Tick(1718974800))?.hash()?, hash);
    plan[1]["action"]["pulse"]["landings"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let reordered = execute(&plan)?;
    assert_eq!(reordered.state().hash()?, hash);
    let comparison = ecosim::comparison::BranchComparison::new(&run, &reordered)?;
    assert_eq!(
        comparison
            .plant(ecosim::uptake::PlantId(3))?
            .unwrap()
            .status,
        ecosim::comparison::PlantMatch::SamePlanting
    );
    Ok(())
}

#[test]
fn large_counts_follow_seeded_phase_and_invalid_plans_are_atomic() -> Result<()> {
    let mut plan: Value = serde_json::from_slice(PLAN)?;
    plan.as_array_mut().unwrap().pop();
    plan[0]["action"]["count"] = json!(u32::MAX);
    plan[1]["action"]["pulse"]["count"] = json!(u32::MAX);
    let mut outcomes = std::collections::BTreeSet::new();
    for seed in 0..16 {
        plan[1]["action"]["pulse"]["seed"] = json!(seed);
        let run = execute(&plan)?;
        let s = run.state();
        assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
        outcomes.insert((
            s.seed_lots[&51].count,
            s.seed_lots[&52].count,
            s.seed_budget.exported,
        ));
    }
    assert!(outcomes.len() > 1);
    let mut run = Run::from_json(SCENE)?;
    let before = run.manifest_hash()?;
    for (path, val) in [
        ("/1/action/pulse/landings/0/lot", json!(42)),
        ("/1/action/pulse/landings/1/lot", json!(53)),
        ("/1/action/pulse/landings/0/weight", json!(0)),
    ] {
        let mut invalid = plan.clone();
        *invalid.pointer_mut(path).unwrap() = val;
        assert!(run.schedule_many(serde_json::from_value(invalid)?).is_err());
        assert_eq!(run.manifest_hash()?, before);
    }
    Ok(())
}

#[test]
fn cancelled_history_export_leaves_cursor_and_previous_file_intact() -> Result<()> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    let run = execute(&plan)?;
    let hash = run.state().hash()?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), b"previous")?;
    let mut calls = 0;
    assert!(
        run.export_history_file(file.path(), || {
            calls += 1;
            calls > 3
        })
        .is_err()
    );
    assert_eq!(std::fs::read(file.path())?, b"previous");
    assert_eq!(run.state().hash()?, hash);
    run.export_history_file(file.path(), || false)?;
    let records = std::fs::read_to_string(file.path())?;
    let rows: Vec<Value> = records
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<_>>()?;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0]["leaf_profiles"][0]["sample_size"], 5);
    assert_eq!(rows.last().unwrap()["seed_budget"]["exported"], 5);
    Ok(())
}
