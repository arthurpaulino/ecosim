//! Landscape fire disturbance process (`landscape-fire`).
//!
//! Per-hectare Poisson ignition draws, fuel/moisture spread probability, and binomial cohort stem
//! mortality conserving live/litter/dead-wood carbon to atmospheric emission on the `Process` bus.
//! Limits: stochastic cellular spread without explicit wind-driven fireline physics or ember spotting.
use super::*;
use std::collections::VecDeque;

/// Per-hectare ignition rate (`annual_ignition_rate_per_ha`), stochastic Poisson ignition draws
/// at all rates (including λ > 50), and binomial cohort stem mortality draws.
pub const LANDSCAPE_FIRE_MODEL: &str = "landscape-fire";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrescribedBurn {
    pub year: u32,
    pub cells: Vec<u32>,
    pub severity: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeFireConfig {
    pub model: String,
    pub provenance: String,
    pub step_seconds: i64,
    pub seed: u64,
    /// Expected ignitions per hectare per year.
    pub annual_ignition_rate_per_ha: f64,
    pub mean_fire_cells: f64,
    pub max_fire_cells: u32,
    pub base_spread_probability: f64,
    pub litter_combustion_fraction: f64,
    pub dead_wood_combustion_fraction: f64,
    pub foliage_combustion_fraction: f64,
    pub species_fire_tolerance: Vec<f64>,
    #[serde(default)]
    pub prescribed_burns: Vec<PrescribedBurn>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FireReceipt {
    ticks: u64,
    last_tick_events: u64,
    last_tick_burned_cells: u64,
    last_tick_killed_stems: u64,
    last_tick_combusted_mol_c: f64,
    cumulative_events: u64,
    cumulative_burned_cells: u64,
    cumulative_killed_stems: u64,
    cumulative_combusted_mol_c: f64,
    cumulative_killed_wood_mol_c: f64,
    mean_severity: f64,
    severity_cell_sum: u64,
}

impl LandscapeFireConfig {
    pub fn validate(&self, landscape: &CohortLandscapeConfig, scenario_step: i64) -> Result<()> {
        let cells = landscape.grid.cells()?;
        if self.model != LANDSCAPE_FIRE_MODEL
            || self.provenance.trim().is_empty()
            || self.step_seconds < 86_400
            || self.step_seconds > cohort_landscape::MAX_STEP_SECONDS
            || self.step_seconds % scenario_step != 0
            || !self.annual_ignition_rate_per_ha.is_finite()
            || self.annual_ignition_rate_per_ha < 0.0
            || !self.mean_fire_cells.is_finite()
            || self.mean_fire_cells < 1.0
            || self.max_fire_cells == 0
            || !(0.0..=1.0).contains(&self.base_spread_probability)
            || !(0.0..=1.0).contains(&self.litter_combustion_fraction)
            || !(0.0..=1.0).contains(&self.dead_wood_combustion_fraction)
            || !(0.0..=1.0).contains(&self.foliage_combustion_fraction)
            || self.species_fire_tolerance.len() != landscape.species.len()
            || !self
                .species_fire_tolerance
                .iter()
                .all(|&v| v.is_finite() && (0.0..=1.0).contains(&v))
        {
            return Err(Error::Invalid("landscape fire configuration"));
        }
        for burn in &self.prescribed_burns {
            if burn.year == 0
                || !(1..=5).contains(&burn.severity)
                || burn.cells.iter().any(|&c| c as usize >= cells)
            {
                return Err(Error::Invalid("landscape fire prescribed burn entry"));
            }
        }
        Ok(())
    }
}

pub struct LandscapeFireProcess {
    config: LandscapeFireConfig,
}

impl LandscapeFireProcess {
    pub fn new(config: LandscapeFireConfig) -> Self {
        Self { config }
    }
}

impl process::Process for LandscapeFireProcess {
    fn id(&self) -> &'static str {
        LANDSCAPE_FIRE_MODEL
    }

    fn phase(&self) -> process::ProcessPhase {
        process::ProcessPhase::BiogeochemistryAndLandscape
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> process::ProcessClock {
        process::ProcessClock::Interval {
            seconds: self.config.step_seconds,
        }
    }

    fn reads(&self) -> &'static [process::StateField] {
        &[
            process::StateField::Site,
            process::StateField::Weather,
            process::StateField::CohortLandscape,
            process::StateField::ProcessState,
        ]
    }

    fn declares_state(&self) -> &'static [process::StateField] {
        &[
            process::StateField::CohortLandscape,
            process::StateField::Budget,
            process::StateField::ProcessState,
        ]
    }

    fn conserves(&self) -> &'static [process::ConservedQuantity] {
        &[
            process::ConservedQuantity::Carbon,
            process::ConservedQuantity::Stems,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(LANDSCAPE_FIRE_MODEL, checksum(include_bytes!("fire.rs")))])
    }

    fn step(&self, ctx: &mut process::ProcessContext<'_>, state: &mut State) -> Result<()> {
        let (Some(prev), Some(lcfg)) = (
            state.cohort_landscape.as_ref(),
            ctx.cohort_landscape_config()?,
        ) else {
            return Ok(());
        };
        let cfg = &self.config;
        let cells = prev.soil_water_m3.len();
        let cols = lcfg.grid.columns as i64;
        let rows = lcfg.grid.rows as i64;
        let area_m2 = lcfg.grid.cell_area_m2();
        let area_ha = area_m2 / 10_000.0;
        let dt_years = ctx.window().elapsed_seconds as f64 / SECONDS_PER_YEAR as f64;
        let at = ctx.step_end();
        let elapsed_years_end = ((at.0 - ctx.origin().0) as f64 / SECONDS_PER_YEAR as f64)
            .round()
            .max(0.0) as u32;
        let elapsed_years_start = ((at.0 - ctx.window().elapsed_seconds - ctx.origin().0) as f64
            / SECONDS_PER_YEAR as f64)
            .round()
            .max(0.0) as u32;

        let process_id = self.id();
        let mut receipt: FireReceipt = state
            .process_states
            .get(process_id)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        // Map burned cells -> severity (1..=5). Zero means unburned this tick.
        let mut burned_severity = vec![0u8; cells];
        let mut events_this_tick = 0u64;
        let cell_elev = lcfg.terrain.as_ref().map(|t| t.cell_elevations(&lcfg.grid));
        let cell_w = lcfg.grid.width_m.0.max(1e-6);

        // 1. Stochastic wildfires with fuel- and soil-moisture-modulated 4-neighbor spread.
        let total_ha = cells as f64 * area_ha;
        let lambda = cfg.annual_ignition_rate_per_ha * total_ha * dt_years;
        let n_ignitions = cohort_landscape::poisson_draw(
            lambda,
            cfg.seed,
            "landscape-fire/ignitions",
            CellId(0),
            at,
            0,
        );
        for ev in 0..n_ignitions {
            let w_cell =
                crate::random_word(cfg.seed, "landscape-fire/ignition-cell", CellId(ev), at, 0);
            let start_cell = (w_cell % cells as u64) as usize;
            if prev.cell_cohorts(start_cell).is_empty()
                && prev.litter_mol_c[start_cell] + prev.dead_wood_mol_c[start_cell] <= 1.0
            {
                continue;
            }
            events_this_tick += 1;
            let w_size = crate::random_word(cfg.seed, "landscape-fire/size", CellId(ev), at, 1);
            let u_size = cohort_landscape::unit_f64(w_size).clamp(1e-9, 1.0 - 1e-9);
            let target_cells = ((-u_size.ln()) * cfg.mean_fire_cells)
                .ceil()
                .clamp(1.0, f64::from(cfg.max_fire_cells)) as usize;

            let mut queue = VecDeque::new();
            let mut visited = vec![false; cells];
            visited[start_cell] = true;
            queue.push_back(start_cell);
            let mut count = 0usize;

            while let Some(cell) = queue.pop_front() {
                let soil_cap =
                    lcfg.soil_classes[usize::from(prev.cell_soil_class[cell])].capacity_m * area_m2;
                let wetness = if soil_cap > 0.0 {
                    (prev.soil_water_m3[cell] / soil_cap).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let fuel_load = prev.litter_mol_c[cell] + prev.dead_wood_mol_c[cell];
                let fuel_norm = (fuel_load / (350_000.0 * area_ha.max(0.01))).clamp(0.0, 1.0);
                let dryness = (1.15 - wetness).clamp(0.15, 1.0);
                let sev = (1.0 + 4.0 * (0.55 * fuel_norm + 0.45 * dryness))
                    .round()
                    .clamp(1.0, 5.0) as u8;
                burned_severity[cell] = burned_severity[cell].max(sev);
                count += 1;
                if count >= target_cells {
                    break;
                }

                let c_col = (cell as i64) % cols;
                let c_row = (cell as i64) / cols;
                for (dir_idx, (dc, dr)) in
                    [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().enumerate()
                {
                    let nc = c_col + dc;
                    let nr = c_row + dr;
                    if nc < 0 || nc >= cols || nr < 0 || nr >= rows {
                        continue;
                    }
                    let n_cell = (nr * cols + nc) as usize;
                    if visited[n_cell] {
                        continue;
                    }
                    let n_fuel = prev.litter_mol_c[n_cell] + prev.dead_wood_mol_c[n_cell];
                    let fuel_factor = (n_fuel / (200_000.0 * area_ha.max(0.01))).clamp(0.25, 1.5);
                    // Convective upslope preheating accelerates uphill fire spread (Rothermel 1972).
                    let slope_factor = cell_elev.as_ref().map_or(1.0, |elev| {
                        let grad = (elev[n_cell] - elev[cell]) / cell_w;
                        (1.0 + 3.0 * grad).clamp(0.45, 2.2)
                    });
                    let p_spread = (cfg.base_spread_probability
                        * fuel_factor
                        * (0.5 + 0.8 * dryness)
                        * slope_factor)
                        .clamp(0.0, 1.0);
                    let w_sp = crate::random_word(
                        cfg.seed,
                        "landscape-fire/spread",
                        CellId(n_cell as u32),
                        at,
                        (u64::from(ev) << 4) | (dir_idx as u64),
                    );
                    if cohort_landscape::unit_f64(w_sp) < p_spread {
                        visited[n_cell] = true;
                        queue.push_back(n_cell);
                    }
                }
            }
        }

        // 2. Prescribed burns scheduled inside (elapsed_years_start, elapsed_years_end].
        for burn in &cfg.prescribed_burns {
            if burn.year > elapsed_years_start && burn.year <= elapsed_years_end {
                events_this_tick += 1;
                for &cell in &burn.cells {
                    let idx = cell as usize;
                    burned_severity[idx] = burned_severity[idx].max(burn.severity);
                }
            }
        }

        let burned_cells_this_tick: u64 = burned_severity.iter().filter(|&&s| s > 0).count() as u64;
        receipt.ticks += 1;
        receipt.last_tick_events = events_this_tick;
        receipt.last_tick_burned_cells = burned_cells_this_tick;
        receipt.last_tick_killed_stems = 0;
        receipt.last_tick_combusted_mol_c = 0.0;

        if burned_cells_this_tick == 0 {
            state
                .process_states
                .insert(process_id.to_owned(), serde_json::to_value(&receipt)?);
            return Ok(());
        }

        // 3. Apply fire mortality and fuel combustion with exact carbon & stem conservation.
        let mut litter = prev.litter_mol_c.clone();
        let mut dead_wood = prev.dead_wood_mol_c.clone();
        let mut new_offsets = Vec::with_capacity(cells + 1);
        let mut new_cohorts = Vec::with_capacity(prev.cohorts.len());
        new_offsets.push(0u32);

        let mut total_combusted = 0.0_f64;
        let mut total_killed_stems = 0u64;
        let mut total_killed_wood = 0.0_f64;
        let mut sev_sum = 0u64;

        for (cell, &sev) in burned_severity.iter().enumerate() {
            let c_slice = prev.cell_cohorts(cell);
            if sev == 0 {
                new_cohorts.extend_from_slice(c_slice);
                new_offsets.push(new_cohorts.len() as u32);
                continue;
            }
            sev_sum += u64::from(sev);
            let sev_frac = f64::from(sev) / 5.0;

            let combust_lit = litter[cell] * cfg.litter_combustion_fraction * sev_frac;
            litter[cell] -= combust_lit;
            let combust_dw = dead_wood[cell] * cfg.dead_wood_combustion_fraction * sev_frac;
            dead_wood[cell] -= combust_dw;
            total_combusted += combust_lit + combust_dw;

            for (c_idx, orig) in c_slice.iter().enumerate() {
                let mut c = *orig;
                let sp = &lcfg.species[usize::from(c.species)];
                let fire_tol = cfg.species_fire_tolerance[usize::from(c.species)];
                let age_prot = (f64::from(c.age_years) / f64::from(sp.max_age_years.max(1)))
                    .clamp(0.0, 1.0)
                    .sqrt();
                let resist = (0.65 * fire_tol + 0.35 * age_prot).clamp(0.0, 0.98);
                let p_mort = (sev_frac.powf(1.35) * (1.0 - 0.85 * resist)).clamp(0.0, 1.0);
                let killed = cohort_landscape::binomial_draw(
                    c.stems,
                    p_mort,
                    cfg.seed,
                    "landscape-fire/mortality",
                    CellId(cell as u32),
                    at,
                    c_idx as u64,
                );
                if killed > 0 {
                    let frac = f64::from(killed) / f64::from(c.stems);
                    let dead_leaf = c.leaf_mol_c * frac;
                    let dead_res = c.reserve_mol_c * frac;
                    let dead_w = c.wood_mol_c * frac;
                    let dead_r = c.root_mol_c * frac;
                    let leaf_burned = dead_leaf * cfg.foliage_combustion_fraction * sev_frac;
                    total_combusted += leaf_burned;
                    litter[cell] += (dead_leaf - leaf_burned) + dead_res;
                    dead_wood[cell] += dead_w + dead_r;
                    total_killed_wood += dead_w;
                    c.leaf_mol_c -= dead_leaf;
                    c.reserve_mol_c -= dead_res;
                    c.wood_mol_c -= dead_w;
                    c.root_mol_c -= dead_r;
                    c.stems -= killed;
                    total_killed_stems += u64::from(killed);
                }
                if c.stems == 0 {
                    litter[cell] += c.total_carbon_mol_c();
                } else {
                    new_cohorts.push(c);
                }
            }
            new_offsets.push(new_cohorts.len() as u32);
        }

        state.budget.respiration_mol_c += total_combusted;
        state.stem_flows.census_deaths += total_killed_stems;
        state.cohort_landscape = Some(lcfg.rebuild_state(
            prev,
            at,
            prev.soil_water_m3.clone(),
            litter,
            dead_wood,
            new_offsets,
            new_cohorts,
        ));

        receipt.last_tick_killed_stems = total_killed_stems;
        receipt.last_tick_combusted_mol_c = total_combusted;
        receipt.cumulative_events += events_this_tick;
        receipt.cumulative_burned_cells += burned_cells_this_tick;
        receipt.cumulative_killed_stems += total_killed_stems;
        receipt.cumulative_combusted_mol_c += total_combusted;
        receipt.cumulative_killed_wood_mol_c += total_killed_wood;
        receipt.severity_cell_sum += sev_sum;
        receipt.mean_severity = if receipt.cumulative_burned_cells > 0 {
            receipt.severity_cell_sum as f64 / receipt.cumulative_burned_cells as f64
        } else {
            0.0
        };

        state
            .process_states
            .insert(process_id.to_owned(), serde_json::to_value(&receipt)?);
        Ok(())
    }
}
