//! Landscape windthrow disturbance process (`landscape-wind`).
//!
//! Per-hectare storm event draws and age/exposure-weighted binomial cohort blowdown transferring
//! live wood into dead-wood fuel pools on the `Process` bus with exact carbon conservation.
//! Limits: statistical blowdown hazard; omits gust turbulence and root-plate soil mechanics.
use super::*;
use std::collections::VecDeque;

/// Per-hectare storm rate (`annual_event_rate_per_ha`), stochastic Poisson event draws
/// at all rates (including λ > 50), and binomial cohort stem mortality draws.
pub const LANDSCAPE_WIND_MODEL: &str = "landscape-wind";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrescribedStorm {
    pub year: u32,
    pub cells: Vec<u32>,
    pub severity: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeWindConfig {
    pub model: String,
    pub provenance: String,
    pub step_seconds: i64,
    pub seed: u64,
    /// Expected storms per hectare per year.
    pub annual_event_rate_per_ha: f64,
    pub mean_event_cells: f64,
    pub max_event_cells: u32,
    pub min_severity: u8,
    pub max_severity: u8,
    pub species_wind_tolerance: Vec<f64>,
    #[serde(default)]
    pub prescribed_storms: Vec<PrescribedStorm>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WindReceipt {
    ticks: u64,
    last_tick_events: u64,
    last_tick_affected_cells: u64,
    last_tick_blowdown_stems: u64,
    last_tick_blowdown_wood_mol_c: f64,
    cumulative_events: u64,
    cumulative_affected_cells: u64,
    cumulative_blowdown_stems: u64,
    cumulative_blowdown_wood_mol_c: f64,
    mean_severity: f64,
    severity_cell_sum: u64,
}

impl LandscapeWindConfig {
    pub fn validate(&self, landscape: &CohortLandscapeConfig, scenario_step: i64) -> Result<()> {
        let cells = landscape.grid.cells()?;
        if self.model != LANDSCAPE_WIND_MODEL
            || self.provenance.trim().is_empty()
            || self.step_seconds < 86_400
            || self.step_seconds > cohort_landscape::MAX_STEP_SECONDS
            || self.step_seconds % scenario_step != 0
            || !self.annual_event_rate_per_ha.is_finite()
            || self.annual_event_rate_per_ha < 0.0
            || !self.mean_event_cells.is_finite()
            || self.mean_event_cells < 1.0
            || self.max_event_cells == 0
            || !(1..=5).contains(&self.min_severity)
            || !(1..=5).contains(&self.max_severity)
            || self.min_severity > self.max_severity
            || self.species_wind_tolerance.len() != landscape.species.len()
            || !self
                .species_wind_tolerance
                .iter()
                .all(|&v| v.is_finite() && (0.0..=1.0).contains(&v))
        {
            return Err(Error::Invalid("landscape wind configuration"));
        }
        for storm in &self.prescribed_storms {
            if storm.year == 0
                || !(1..=5).contains(&storm.severity)
                || storm.cells.iter().any(|&c| c as usize >= cells)
            {
                return Err(Error::Invalid("landscape wind prescribed storm entry"));
            }
        }
        Ok(())
    }
}

pub struct LandscapeWindProcess {
    config: LandscapeWindConfig,
}

impl LandscapeWindProcess {
    pub fn new(config: LandscapeWindConfig) -> Self {
        Self { config }
    }
}

impl process::Process for LandscapeWindProcess {
    fn id(&self) -> &'static str {
        LANDSCAPE_WIND_MODEL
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
        BTreeMap::from([(LANDSCAPE_WIND_MODEL, checksum(include_bytes!("wind.rs")))])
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
        let area_ha = lcfg.grid.cell_area_m2() / 10_000.0;
        let mut receipt: WindReceipt = state
            .process_states
            .get(process_id)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        let (wind_e, wind_n) = ctx
            .garden()?
            .conditions(Tick((at.0 - 1).max(ctx.origin().0)))
            .map(|c| {
                let w = c.weather_interval();
                let mag = (w.wind_east_m_s * w.wind_east_m_s + w.wind_north_m_s * w.wind_north_m_s)
                    .sqrt();
                if mag > 1e-6 {
                    (w.wind_east_m_s / mag, w.wind_north_m_s / mag)
                } else {
                    (0.0, 0.0)
                }
            })
            .unwrap_or((0.0, 0.0));

        let mut storm_severity = vec![0u8; cells];
        let mut events_this_tick = 0u64;

        // 1. Stochastic windstorms elongated along prevailing wind direction.
        let total_ha = cells as f64 * area_ha;
        let lambda = cfg.annual_event_rate_per_ha * total_ha * dt_years;
        let n_events = cohort_landscape::poisson_draw(
            lambda,
            cfg.seed,
            "landscape-wind/events",
            CellId(0),
            at,
            0,
        );
        let sev_span = u64::from(cfg.max_severity - cfg.min_severity) + 1;
        for ev in 0..n_events {
            let w_cell = crate::random_word(cfg.seed, "landscape-wind/origin", CellId(ev), at, 0);
            let start_cell = (w_cell % cells as u64) as usize;
            if prev.cell_cohorts(start_cell).is_empty() {
                continue;
            }
            events_this_tick += 1;
            let w_size = crate::random_word(cfg.seed, "landscape-wind/size", CellId(ev), at, 1);
            let u_size = cohort_landscape::unit_f64(w_size).clamp(1e-9, 1.0 - 1e-9);
            let target_cells = ((-u_size.ln()) * cfg.mean_event_cells)
                .ceil()
                .clamp(1.0, f64::from(cfg.max_event_cells)) as usize;
            let w_sev = crate::random_word(cfg.seed, "landscape-wind/sev", CellId(ev), at, 2);
            let base_sev = cfg.min_severity + (w_sev % sev_span) as u8;

            let mut queue = VecDeque::new();
            let mut visited = vec![false; cells];
            visited[start_cell] = true;
            queue.push_back(start_cell);
            let mut count = 0usize;

            while let Some(cell) = queue.pop_front() {
                storm_severity[cell] = storm_severity[cell].max(base_sev);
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
                    let align = (dc as f64) * wind_e + (dr as f64) * wind_n;
                    let p_spread = (0.55 + 0.30 * align).clamp(0.20, 0.90);
                    let w_sp = crate::random_word(
                        cfg.seed,
                        "landscape-wind/spread",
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

        // 2. Prescribed windstorms for deterministic experiments & FIA validation.
        for storm in &cfg.prescribed_storms {
            if storm.year > elapsed_years_start && storm.year <= elapsed_years_end {
                events_this_tick += 1;
                for &cell in &storm.cells {
                    let idx = cell as usize;
                    storm_severity[idx] = storm_severity[idx].max(storm.severity);
                }
            }
        }

        let affected_this_tick = storm_severity.iter().filter(|&&s| s > 0).count() as u64;
        receipt.ticks += 1;
        receipt.last_tick_events = events_this_tick;
        receipt.last_tick_affected_cells = affected_this_tick;
        receipt.last_tick_blowdown_stems = 0;
        receipt.last_tick_blowdown_wood_mol_c = 0.0;

        if affected_this_tick == 0 {
            state
                .process_states
                .insert(process_id.to_owned(), serde_json::to_value(&receipt)?);
            return Ok(());
        }

        // 3. Apply blowdown mortality (100% wood/roots -> dead_wood, leaf/reserve -> litter).
        let mut litter = prev.litter_mol_c.clone();
        let mut dead_wood = prev.dead_wood_mol_c.clone();
        let mut new_offsets = Vec::with_capacity(cells + 1);
        let mut new_cohorts = Vec::with_capacity(prev.cohorts.len());
        new_offsets.push(0u32);

        let mut total_killed_stems = 0u64;
        let mut total_killed_wood = 0.0_f64;
        let mut sev_sum = 0u64;

        for (cell, &sev) in storm_severity.iter().enumerate() {
            let c_slice = prev.cell_cohorts(cell);
            if sev == 0 {
                new_cohorts.extend_from_slice(c_slice);
                new_offsets.push(new_cohorts.len() as u32);
                continue;
            }
            sev_sum += u64::from(sev);
            let sev_frac = f64::from(sev) / 5.0;

            for (c_idx, orig) in c_slice.iter().enumerate() {
                let mut c = *orig;
                let sp = &lcfg.species[usize::from(c.species)];
                let wind_tol = cfg.species_wind_tolerance[usize::from(c.species)];
                let age_vuln = 0.25
                    + 0.75
                        * (f64::from(c.age_years) / f64::from(sp.max_age_years.max(1)))
                            .clamp(0.0, 1.0);
                let sp_vuln = (1.0 - 0.65 * wind_tol).clamp(0.15, 1.0);
                let p_mort = (sev_frac * age_vuln * sp_vuln).clamp(0.0, 1.0);
                let killed = cohort_landscape::binomial_draw(
                    c.stems,
                    p_mort,
                    cfg.seed,
                    "landscape-wind/mortality",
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
                    litter[cell] += dead_leaf + dead_res;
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

        receipt.last_tick_blowdown_stems = total_killed_stems;
        receipt.last_tick_blowdown_wood_mol_c = total_killed_wood;
        receipt.cumulative_events += events_this_tick;
        receipt.cumulative_affected_cells += affected_this_tick;
        receipt.cumulative_blowdown_stems += total_killed_stems;
        receipt.cumulative_blowdown_wood_mol_c += total_killed_wood;
        receipt.severity_cell_sum += sev_sum;
        receipt.mean_severity = if receipt.cumulative_affected_cells > 0 {
            receipt.severity_cell_sum as f64 / receipt.cumulative_affected_cells as f64
        } else {
            0.0
        };

        state
            .process_states
            .insert(process_id.to_owned(), serde_json::to_value(&receipt)?);
        Ok(())
    }
}
