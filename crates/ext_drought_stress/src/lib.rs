//! External EcoSim process crate proving Extension Interface 1.0 (`extension-interface`).
//!
//! Lives completely outside `ecosim` with zero access to private engine internals.
//! Implements an illustrative drought-stress cohort mortality process (`ext-drought-stress`)
//! that reads rainfall and cohort state through permission-checked `ProcessContext` accessors,
//! conserves carbon, water, and stems strictly, and replays deterministically from archives.
//!
//! **Scientific caveat:** Thresholds and mortality fractions are illustrative capability inputs
//! with no field validation claim.
#![forbid(unsafe_code)]

use ecosim::{
    CellId, Error, Result, checksum,
    living::{
        ConservedQuantity, LandscapeCohort, Process, ProcessClock, ProcessContext, ProcessFactory,
        ProcessRegistry, SECONDS_PER_YEAR, State, StateField,
    },
    random_word,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub const MODEL: &str = "ext-drought-stress";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DroughtStressConfig {
    #[serde(default = "default_step_seconds")]
    pub step_seconds: i64,
    /// Annualized precipitation threshold (m/yr) below which drought mortality triggers.
    pub annual_rain_threshold_m: f64,
    /// Expected fraction of living stems killed during a drought window (0..=1).
    pub mortality_fraction: f64,
    #[serde(default = "default_seed")]
    pub seed: u64,
}

fn default_step_seconds() -> i64 {
    SECONDS_PER_YEAR
}

fn default_seed() -> u64 {
    1
}

impl DroughtStressConfig {
    pub fn validate(&self) -> Result<()> {
        if self.step_seconds < 86_400
            || !self.annual_rain_threshold_m.is_finite()
            || self.annual_rain_threshold_m <= 0.0
            || !self.mortality_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.mortality_fraction)
        {
            return Err(Error::Invalid("invalid drought-stress extension config"));
        }
        Ok(())
    }
}

pub struct DroughtStressProcess {
    config: DroughtStressConfig,
}

impl DroughtStressProcess {
    pub fn new(config: DroughtStressConfig) -> Result<Self> {
        config.validate()?;
        Ok(Self { config })
    }
}

impl Process for DroughtStressProcess {
    fn id(&self) -> &'static str {
        MODEL
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::Interval {
            seconds: self.config.step_seconds,
        }
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Weather,
            StateField::CohortLandscape,
            StateField::ProcessState,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::CohortLandscape, StateField::ProcessState]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Stems,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(MODEL, checksum(include_bytes!("lib.rs")))])
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        let Some(lcfg) = ctx.cohort_landscape_config()?.cloned() else {
            return Ok(());
        };
        let Some(prev) = ctx.read_cohort_landscape(state)?.cloned() else {
            return Ok(());
        };

        let rain_m = ctx.interval_rain_m()?;
        let years = (ctx.window().elapsed_seconds as f64 / SECONDS_PER_YEAR as f64).max(1e-6);
        let annual_rain_m = rain_m / years;

        let prev_receipt = ctx.read_process_state(state, self.id())?;
        let mut drought_events = prev_receipt
            .and_then(|v| v["drought_events"].as_u64())
            .unwrap_or(0);
        let mut cumulative_killed_stems = prev_receipt
            .and_then(|v| v["cumulative_killed_stems"].as_u64())
            .unwrap_or(0);
        let mut cumulative_killed_carbon_mol_c = prev_receipt
            .and_then(|v| v["cumulative_killed_carbon_mol_c"].as_f64())
            .unwrap_or(0.0);

        let mut step_killed_stems = 0u64;
        let mut step_killed_carbon = 0.0f64;

        if annual_rain_m < self.config.annual_rain_threshold_m
            && self.config.mortality_fraction > 0.0
        {
            drought_events += 1;
            let cells = prev.soil_water_m3().len();
            let soil_water_m3 = prev.soil_water_m3().to_vec();
            let mut litter_mol_c = prev.litter_mol_c().to_vec();
            let mut dead_wood_mol_c = prev.dead_wood_mol_c().to_vec();
            let mut cell_offsets = Vec::with_capacity(cells + 1);
            let mut new_cohorts = Vec::new();
            cell_offsets.push(0u32);

            let severity = ((self.config.annual_rain_threshold_m - annual_rain_m)
                / self.config.annual_rain_threshold_m)
                .clamp(0.0, 1.0);
            let p_die = (self.config.mortality_fraction * (0.5 + 0.5 * severity)).clamp(0.0, 1.0);

            for cell in 0..cells {
                for (ci, c) in prev.cell_cohorts(cell).iter().enumerate() {
                    if c.stems == 0 {
                        continue;
                    }
                    // Deterministic stochastic rounding of killed stems per cohort.
                    let expected = f64::from(c.stems) * p_die;
                    let base = expected.floor() as u32;
                    let frac = expected - f64::from(base);
                    let w = random_word(
                        self.config.seed,
                        MODEL,
                        CellId(cell as u32),
                        ctx.step_end(),
                        ci as u64,
                    );
                    let u = ((w >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
                    let killed = (base + u32::from(u < frac)).min(c.stems);

                    if killed == 0 {
                        new_cohorts.push(*c);
                        continue;
                    }
                    let kill_frac = f64::from(killed) / f64::from(c.stems);
                    let d_leaf = c.leaf_mol_c * kill_frac;
                    let d_wood = c.wood_mol_c * kill_frac;
                    let d_root = c.root_mol_c * kill_frac;
                    let d_res = c.reserve_mol_c * kill_frac;

                    litter_mol_c[cell] += d_leaf + d_res;
                    dead_wood_mol_c[cell] += d_wood + d_root;
                    step_killed_stems += u64::from(killed);
                    step_killed_carbon += d_leaf + d_wood + d_root + d_res;

                    let surviving = c.stems - killed;
                    if surviving > 0 {
                        new_cohorts.push(LandscapeCohort {
                            species: c.species,
                            age_years: c.age_years,
                            stems: surviving,
                            leaf_mol_c: c.leaf_mol_c - d_leaf,
                            wood_mol_c: c.wood_mol_c - d_wood,
                            root_mol_c: c.root_mol_c - d_root,
                            reserve_mol_c: c.reserve_mol_c - d_res,
                        });
                    }
                }
                cell_offsets.push(new_cohorts.len() as u32);
            }

            if step_killed_stems > 0 {
                state.record_stem_deaths(step_killed_stems);
                state.cohort_landscape = Some(lcfg.rebuild_state(
                    &prev,
                    ctx.step_end(),
                    soil_water_m3,
                    litter_mol_c,
                    dead_wood_mol_c,
                    cell_offsets,
                    new_cohorts,
                ));
            }
        }

        cumulative_killed_stems += step_killed_stems;
        cumulative_killed_carbon_mol_c += step_killed_carbon;

        state.process_states.insert(
            self.id().into(),
            json!({
                "last_annual_rain_m": annual_rain_m,
                "drought_events": drought_events,
                "step_killed_stems": step_killed_stems,
                "cumulative_killed_stems": cumulative_killed_stems,
                "cumulative_killed_carbon_mol_c": cumulative_killed_carbon_mol_c,
            }),
        );
        Ok(())
    }
}

pub struct DroughtStressFactory;

impl ProcessFactory for DroughtStressFactory {
    fn id(&self) -> &'static str {
        MODEL
    }

    fn build(&self, config: &Value) -> Result<Arc<dyn Process>> {
        let cfg: DroughtStressConfig = serde_json::from_value(config.clone())?;
        Ok(Arc::new(DroughtStressProcess::new(cfg)?))
    }
}

pub fn register(registry: &mut ProcessRegistry) -> Result<&mut ProcessRegistry> {
    registry.register(Arc::new(DroughtStressFactory))
}
