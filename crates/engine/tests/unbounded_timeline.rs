//! Verification of unbounded timelines (`ForcingExtension::RepeatAnnualCycle`),
//! pinned checkpoint/fork jump-back, conservation across cycle wraps, archive replay,
//! and strict preservation of finite-horizon observed-only mode.
use ecosim::{
    CellId, Tick,
    garden::ForcingExtension,
    living::{Action, Event, ReplayBudget, Run},
};
use serde_json::Value;

fn unbounded_meadow_bytes() -> Vec<u8> {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/flight-meadow.json")).unwrap();
    scene["environment"]["forcing_extension"] = Value::String("repeat_annual_cycle".into());
    serde_json::to_vec(&scene).unwrap()
}

#[test]
fn finite_default_still_rejects_seeks_past_end_exclusive() {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/flight-meadow.json")).unwrap();
    scene["environment"]
        .as_object_mut()
        .unwrap()
        .remove("forcing_extension");
    let bytes = serde_json::to_vec(&scene).unwrap();
    let mut run = Run::from_json(&bytes).unwrap();
    assert_eq!(run.garden().forcing_extension(), ForcingExtension::Finite);
    assert!(!run.garden().is_unbounded());
    let past = Tick(run.garden().end_exclusive().0 + run.step_seconds());
    assert!(run.seek(past).is_err());
}

#[test]
fn unbounded_repeat_annual_cycle_conserves_pins_forks_and_archives_across_years() {
    let bytes = unbounded_meadow_bytes();
    let budget = ReplayBudget(200_000_000.try_into().unwrap());
    let mut run = Run::from_json_with_budget(&bytes, budget, || false).unwrap();

    assert_eq!(
        run.garden().forcing_extension(),
        ForcingExtension::RepeatAnnualCycle
    );
    assert!(run.garden().is_unbounded());
    let start = run.garden().start();
    let obs_end = run.garden().observed_end();
    let cycle_s = obs_end.0 - start.0;
    assert!(cycle_s >= 365 * 86_400);
    assert!(!run.garden().is_cycled_at(start));
    assert!(run.garden().is_cycled_at(obs_end));

    // Advance 60 days past the end of Year 1 (into Year 2 cycled climatology) and pin a checkpoint.
    let y1_plus_60 = Tick(obs_end.0 + 60 * 86_400);
    let state_y1 = run.seek(y1_plus_60).unwrap();
    assert!(
        state_y1.budget.carbon_residual_mol_c.abs() < 1e-6,
        "y1 carbon residual {}",
        state_y1.budget.carbon_residual_mol_c
    );
    assert!(
        state_y1.budget.water_residual_m3.abs() < 1e-6,
        "y1 water residual {} (rain={}, evap={:?}, trans={}, drain={})",
        state_y1.budget.water_residual_m3,
        state_y1.budget.rain_m3,
        state_y1.budget.soil_evaporation_m3,
        state_y1.budget.transpiration_m3,
        state_y1.budget.drainage_m3
    );
    let y1_hash = state_y1.hash().unwrap();
    run.pin_checkpoint();

    // Check weather interval timestamps shift cleanly into Year 2 and clear station_hour.
    let w_y2 = run.garden().weather_at_boundary(y1_plus_60).unwrap();
    assert!(w_y2.start <= y1_plus_60 && y1_plus_60 < w_y2.end);
    assert!(w_y2.station_hour.is_none());

    // Advance into Year 3 (2 full cycles + 15 days).
    let y3 = Tick(start.0 + 2 * cycle_s + 15 * 86_400);
    let state_y3 = run.seek(y3).unwrap();
    assert!(
        state_y3.budget.carbon_residual_mol_c.abs() < 1e-6,
        "y3 carbon residual {}",
        state_y3.budget.carbon_residual_mol_c
    );
    assert!(
        state_y3.budget.water_residual_m3.abs() < 1e-6
            && state_y3.budget.water_residual_m3.abs() <= 1e-10 * state_y3.budget.rain_m3.max(1.0),
        "y3 water residual {} (rain {})",
        state_y3.budget.water_residual_m3,
        state_y3.budget.rain_m3
    );
    let y3_hash = state_y3.hash().unwrap();
    assert_eq!(run.tip(), y3);

    // Independent fresh run seeking straight to y3 reproduces the exact hash bit-for-bit.
    let mut fresh = Run::from_json_with_budget(&bytes, budget, || false).unwrap();
    assert_eq!(fresh.seek(y3).unwrap().hash().unwrap(), y3_hash);

    // Jump back to the pinned Year 1+60d checkpoint: exact state hash, instant restore.
    assert_eq!(run.seek(y1_plus_60).unwrap().hash().unwrap(), y1_hash);

    // Stepping backward from y3 captured an ephemeral tip checkpoint at y3:
    // jumping back to Origin and returning straight to y3 restores the exact y3 hash cleanly.
    assert_eq!(run.seek(start).unwrap().at, start);
    assert_eq!(run.tip(), y3);
    assert_eq!(run.seek(y3).unwrap().hash().unwrap(), y3_hash);
    assert_eq!(run.seek(y1_plus_60).unwrap().hash().unwrap(), y1_hash);

    // Fork at y1_plus_60 and schedule an irrigation intervention past observed_end.
    let mut branch = run.fork(y1_plus_60).unwrap();
    let irrigate_at = Tick(y1_plus_60.0 + run.step_seconds());
    branch
        .schedule(Event {
            at: irrigate_at,
            sequence: 1,
            action: Action::Irrigate {
                cell: CellId(12),
                volume_m3: 0.25,
            },
        })
        .unwrap();
    let after_irr = Tick(irrigate_at.0 + 7 * 86_400);
    let branch_state = branch.seek(after_irr).unwrap();
    assert!(branch_state.budget.irrigation_m3 >= 0.25 - 1e-12);
    assert!(branch_state.budget.carbon_residual_mol_c.abs() < 1e-6);
    assert!(branch_state.budget.water_residual_m3.abs() < 1e-6);
    let branch_hash = branch_state.hash().unwrap();

    // Save & reload the unbounded multi-year archive deterministically.
    let dir = std::env::temp_dir().join(format!("ecosim-unbounded-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("y2-branch.archive");
    branch.save(&archive).unwrap();
    let reloaded = Run::load_with_budget(&archive, budget, || false).unwrap();
    assert_eq!(reloaded.state().at, after_irr);
    assert_eq!(reloaded.state().hash().unwrap(), branch_hash);
    let _ = std::fs::remove_dir_all(&dir);
}
