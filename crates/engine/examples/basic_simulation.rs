//! Basic headless simulation: load a scenario, inspect the active Process pipeline,
//! advance 48 hours, and verify carbon and water conservation residuals.
//!
//! Run with: `cargo run --release -p ecosim --example basic_simulation`
use ecosim::{Result, Tick, living::Run};

fn main() -> Result<()> {
    let mut run = Run::from_json(ecosim::living::DEMO)?;
    println!("Active ecological processes:");
    for p in run.process_descriptors() {
        println!(
            "  - {:28} phase={:?} clock={:?} conserves={:?}",
            p.id, p.phase, p.clock, p.conserves
        );
    }

    let start = run.garden().start();
    let end = Tick(start.0 + 48 * 3600);
    let state = run.seek(end)?;

    println!("\nAfter 48h (state SHA-256 {}…):", &state.hash()?[..12]);
    for plant in &state.plants {
        println!(
            "  plant {:>2} ({:?}): height={:.2} m, leaf_area={:.2} m², reserve={:.4} mol C",
            plant.id.0, plant.form, plant.height_m, plant.leaf_area_m2, plant.reserve_mol_c
        );
    }
    println!(
        "Conservation residuals: carbon={:.3e} mol C, water={:.3e} m³",
        state.budget.carbon_residual_mol_c, state.budget.water_residual_m3
    );
    Ok(())
}
