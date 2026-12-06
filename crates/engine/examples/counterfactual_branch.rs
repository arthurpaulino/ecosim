//! Counterfactual management experiment: fork a run at an intervention point, apply a
//! pruning action to the child branch, and compare carbon and canopy trajectories against
//! the unmodified baseline.
//!
//! Run with: `cargo run --release -p ecosim --example counterfactual_branch`
use ecosim::{
    Result, Tick,
    living::{Action, Event, Run},
};

fn main() -> Result<()> {
    let mut baseline = Run::from_json(ecosim::living::DEMO)?;
    let start = baseline.garden().start();
    let intervene_at = Tick(start.0 + 6 * 3600);
    let horizon = Tick(start.0 + 48 * 3600);

    baseline.seek(intervene_at)?;
    let target_plant = baseline.state().plants[0].id;

    // Fork a deterministic counterfactual branch without mutating the baseline history.
    let mut pruned = baseline.fork(intervene_at)?;
    let seq = pruned.next_sequence()?;
    pruned.schedule(Event {
        at: Tick(intervene_at.0 + pruned.step_seconds()),
        sequence: seq,
        action: Action::Prune {
            plant: target_plant,
            fraction: 0.35,
        },
    })?;

    let base_end = baseline.seek(horizon)?.clone();
    let pruned_end = pruned.seek(horizon)?.clone();
    let base_p = base_end
        .plants
        .iter()
        .find(|p| p.id == target_plant)
        .unwrap();
    let pruned_p = pruned_end
        .plants
        .iter()
        .find(|p| p.id == target_plant)
        .unwrap();

    println!("Plant {} after 48h:", target_plant.0);
    println!(
        "  baseline: leaf_area={:.3} m², assimilation={:.4} mol C, state={}…",
        base_p.leaf_area_m2,
        base_end.budget.assimilation_mol_c,
        &base_end.hash()?[..12],
    );
    println!(
        "  pruned:   leaf_area={:.3} m², assimilation={:.4} mol C, harvest={:.4} mol C, state={}…",
        pruned_p.leaf_area_m2,
        pruned_end.budget.assimilation_mol_c,
        pruned_end.budget.harvest_mol_c,
        &pruned_end.hash()?[..12],
    );
    println!(
        "Pruned residuals: carbon={:.2e} mol C, water={:.2e} m³",
        pruned_end.budget.carbon_residual_mol_c, pruned_end.budget.water_residual_m3
    );
    assert!(pruned_p.leaf_area_m2 < base_p.leaf_area_m2);
    assert!(pruned_end.budget.carbon_residual_mol_c.abs() < 1e-9);
    Ok(())
}
