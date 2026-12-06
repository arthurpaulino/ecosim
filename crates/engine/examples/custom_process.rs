//! Attach a custom external `Process` on an interval clock without modifying engine source.
//! The engine enforces declared read/write capabilities and conservation laws automatically.
//!
//! Run with: `cargo run --release -p ecosim --example custom_process`
use ecosim::{
    Result, Tick, checksum,
    living::{ConservedQuantity, Process, ProcessClock, ProcessContext, Run, State, StateField},
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

struct CanopyMonitor {
    interval_seconds: i64,
}

impl Process for CanopyMonitor {
    fn id(&self) -> &'static str {
        "example-canopy-monitor"
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::Interval {
            seconds: self.interval_seconds,
        }
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::SoilWater]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::ProcessState]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Water]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(self.id(), checksum(b"example-canopy-monitor"))])
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        let plants = ctx.read_plants(state)?;
        let water_m3: f64 = ctx.read_soil_water(state)?.iter().sum();
        let leaf_area_m2: f64 = plants.iter().map(|p| p.leaf_area_m2).sum();
        let samples = state
            .process_states
            .get(self.id())
            .and_then(|v| v["samples"].as_u64())
            .unwrap_or(0);
        state.process_states.insert(
            self.id().into(),
            json!({
                "samples": samples + 1,
                "utc_s": ctx.window().sample_at.0,
                "total_leaf_area_m2": leaf_area_m2,
                "total_soil_water_m3": water_m3,
            }),
        );
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut run = Run::from_json(ecosim::living::DEMO)?.with_process(Arc::new(CanopyMonitor {
        interval_seconds: 6 * 3600,
    }))?;
    let start = run.garden().start();
    let state = run.seek(Tick(start.0 + 24 * 3600))?;
    println!(
        "Monitor telemetry after 24h:\n{}",
        serde_json::to_string_pretty(&state.process_states["example-canopy-monitor"])?
    );
    Ok(())
}
