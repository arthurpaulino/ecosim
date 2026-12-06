//! Landscape stand-based harvest process (`landscape-harvest`).
//!
//! Ranked stand selection (Gustafson et al. 2000 concept) with strict area caps, deterministic tie
//! breaking, and explicit wood export vs slash retention into surface fuel pools.
//! Limits: area caps and retention shares are prescribed silvicultural rules, not economic markets.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub const LANDSCAPE_HARVEST_MODEL: &str = "landscape-harvest";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StandMap {
    Explicit {
        cell_stand_id: Vec<u32>,
        cell_management_area: Vec<u16>,
    },
    Blocks {
        stand_width_cells: u32,
        stand_height_cells: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandRanking {
    OldestFirst,
    HighestBiomassFirst,
    LowestStandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplantSpec {
    pub species: u16,
    pub stems_per_cell: u32,
    pub seedling_mol_c: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarvestPrescription {
    pub name: String,
    #[serde(default)]
    pub management_area: Option<u16>,
    pub ranking: StandRanking,
    pub target_area_fraction_per_step: f64,
    #[serde(default)]
    pub target_stands: Option<Vec<u32>>,
    pub min_stand_age_years: u16,
    pub min_reentry_years: u16,
    pub adjacency_green_up_years: u16,
    pub min_cohort_age_years: u16,
    pub species_removal_fraction: Vec<f64>,
    pub wood_export_fraction: f64,
    #[serde(default)]
    pub scheduled_year: Option<u32>,
    #[serde(default)]
    pub replant: Option<ReplantSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeHarvestConfig {
    pub model: String,
    pub provenance: String,
    pub step_seconds: i64,
    pub seed: u64,
    pub stand_map: StandMap,
    pub prescriptions: Vec<HarvestPrescription>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct HarvestReceipt {
    ticks: u64,
    last_tick_harvested_stands: Vec<u32>,
    last_tick_harvested_cells: u64,
    last_tick_exported_wood_mol_c: f64,
    last_tick_slash_mol_c: f64,
    last_tick_harvested_stems: u64,
    last_tick_planted_stems: u64,
    cumulative_harvested_stands: u64,
    cumulative_harvested_cells: u64,
    cumulative_exported_wood_mol_c: f64,
    cumulative_slash_mol_c: f64,
    cumulative_harvested_stems: u64,
    cumulative_planted_stems: u64,
    /// Persistent stand_id -> last harvested elapsed year for adjacency & re-entry rules.
    stand_last_harvest_year: BTreeMap<u32, i64>,
}

impl LandscapeHarvestConfig {
    pub fn validate(&self, landscape: &CohortLandscapeConfig, scenario_step: i64) -> Result<()> {
        let cells = landscape.grid.cells()?;
        if self.model != LANDSCAPE_HARVEST_MODEL
            || self.provenance.trim().is_empty()
            || self.step_seconds < 86_400
            || self.step_seconds > cohort_landscape::MAX_STEP_SECONDS
            || self.step_seconds % scenario_step != 0
            || self.prescriptions.is_empty()
        {
            return Err(Error::Invalid("landscape harvest configuration"));
        }
        match &self.stand_map {
            StandMap::Explicit {
                cell_stand_id,
                cell_management_area,
            } => {
                if cell_stand_id.len() != cells || cell_management_area.len() != cells {
                    return Err(Error::Invalid("explicit stand map cell count mismatch"));
                }
            }
            StandMap::Blocks {
                stand_width_cells,
                stand_height_cells,
            } => {
                if *stand_width_cells == 0 || *stand_height_cells == 0 {
                    return Err(Error::Invalid("block stand dimensions must be positive"));
                }
            }
        }
        for rx in &self.prescriptions {
            if rx.name.trim().is_empty()
                || !rx.target_area_fraction_per_step.is_finite()
                || !(0.0..=1.0).contains(&rx.target_area_fraction_per_step)
                || !rx.wood_export_fraction.is_finite()
                || !(0.0..=1.0).contains(&rx.wood_export_fraction)
                || rx.species_removal_fraction.len() != landscape.species.len()
                || !rx
                    .species_removal_fraction
                    .iter()
                    .all(|&v| v.is_finite() && (0.0..=1.0).contains(&v))
                || rx.scheduled_year == Some(0)
            {
                return Err(Error::Invalid("harvest prescription parameters"));
            }
            if let Some(replant) = &rx.replant
                && (usize::from(replant.species) >= landscape.species.len()
                    || replant.stems_per_cell == 0
                    || !positive(replant.seedling_mol_c))
            {
                return Err(Error::Invalid("harvest replant specification"));
            }
        }
        Ok(())
    }
}

struct StandTopology {
    stand_cells: BTreeMap<u32, Vec<usize>>,
    stand_mgmt: BTreeMap<u32, u16>,
    stand_neighbors: BTreeMap<u32, BTreeSet<u32>>,
}

impl StandTopology {
    fn build(grid: LandscapeGrid, map: &StandMap) -> Self {
        let cols = grid.columns as usize;
        let rows = grid.rows as usize;
        let cells = cols * rows;
        let mut cell_stand = vec![0u32; cells];
        let mut cell_mgmt = vec![0u16; cells];

        match map {
            StandMap::Explicit {
                cell_stand_id,
                cell_management_area,
            } => {
                cell_stand.copy_from_slice(cell_stand_id);
                cell_mgmt.copy_from_slice(cell_management_area);
            }
            StandMap::Blocks {
                stand_width_cells,
                stand_height_cells,
            } => {
                let sw = (*stand_width_cells as usize).max(1);
                let sh = (*stand_height_cells as usize).max(1);
                let s_cols = cols.div_ceil(sw);
                for r in 0..rows {
                    for c in 0..cols {
                        let sid = ((r / sh) * s_cols + (c / sw)) as u32 + 1;
                        cell_stand[r * cols + c] = sid;
                    }
                }
            }
        }

        let mut stand_cells: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        let mut stand_mgmt: BTreeMap<u32, u16> = BTreeMap::new();
        let mut stand_neighbors: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();

        for r in 0..rows {
            for c in 0..cols {
                let cell = r * cols + c;
                let sid = cell_stand[cell];
                if sid == 0 {
                    continue;
                }
                stand_cells.entry(sid).or_default().push(cell);
                stand_mgmt.entry(sid).or_insert(cell_mgmt[cell]);
                let entry = stand_neighbors.entry(sid).or_default();
                for (dc, dr) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nc = c as isize + dc;
                    let nr = r as isize + dr;
                    if nc >= 0 && nc < cols as isize && nr >= 0 && nr < rows as isize {
                        let n_sid = cell_stand[(nr as usize) * cols + (nc as usize)];
                        if n_sid != 0 && n_sid != sid {
                            entry.insert(n_sid);
                        }
                    }
                }
            }
        }

        Self {
            stand_cells,
            stand_mgmt,
            stand_neighbors,
        }
    }
}

pub struct LandscapeHarvestProcess {
    config: LandscapeHarvestConfig,
}

impl LandscapeHarvestProcess {
    pub fn new(config: LandscapeHarvestConfig) -> Self {
        Self { config }
    }
}

impl process::Process for LandscapeHarvestProcess {
    fn id(&self) -> &'static str {
        LANDSCAPE_HARVEST_MODEL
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
        BTreeMap::from([(
            LANDSCAPE_HARVEST_MODEL,
            checksum(include_bytes!("harvest.rs")),
        )])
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
        let at = ctx.step_end();
        let current_year = ((at.0 - ctx.origin().0) as f64 / SECONDS_PER_YEAR as f64)
            .round()
            .max(0.0) as i64;
        let prev_year = ((at.0 - ctx.window().elapsed_seconds - ctx.origin().0) as f64
            / SECONDS_PER_YEAR as f64)
            .round()
            .max(0.0) as i64;

        let mut receipt: HarvestReceipt = state
            .process_states
            .get(LANDSCAPE_HARVEST_MODEL)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        let topo = StandTopology::build(lcfg.grid, &cfg.stand_map);

        // Precompute stand max age and mean woody biomass for deterministic stand ranking.
        let mut stand_max_age: BTreeMap<u32, u16> = BTreeMap::new();
        let mut stand_mean_wood: BTreeMap<u32, f64> = BTreeMap::new();
        for (&sid, s_cells) in &topo.stand_cells {
            let mut max_age = 0u16;
            let mut total_wood = 0.0_f64;
            for &cell in s_cells {
                for c in prev.cell_cohorts(cell) {
                    max_age = max_age.max(c.age_years);
                    total_wood += c.wood_mol_c;
                }
            }
            stand_max_age.insert(sid, max_age);
            stand_mean_wood.insert(sid, total_wood / s_cells.len().max(1) as f64);
        }

        // Map each cell -> index of the prescription selected to harvest it this tick.
        let mut cell_rx: Vec<Option<usize>> = vec![None; cells];
        let mut harvested_stands_this_tick: Vec<u32> = Vec::new();
        let mut entered_this_tick: BTreeSet<u32> = BTreeSet::new();

        for (rx_idx, rx) in cfg.prescriptions.iter().enumerate() {
            if let Some(sched_yr) = rx.scheduled_year {
                let sy = i64::from(sched_yr);
                if !(sy > prev_year && sy <= current_year) {
                    continue;
                }
            }

            let mgmt_total_cells: usize = topo
                .stand_cells
                .iter()
                .filter(|&(sid, _)| {
                    rx.management_area
                        .is_none_or(|ma| topo.stand_mgmt.get(sid).copied() == Some(ma))
                })
                .map(|(_, sc)| sc.len())
                .sum();
            if mgmt_total_cells == 0 {
                continue;
            }
            let area_budget_cells =
                ((mgmt_total_cells as f64) * rx.target_area_fraction_per_step).round() as usize;

            let mut candidates: Vec<u32> = topo
                .stand_cells
                .keys()
                .copied()
                .filter(|&sid| {
                    if entered_this_tick.contains(&sid) {
                        return false;
                    }
                    if let Some(ma) = rx.management_area
                        && topo.stand_mgmt.get(&sid).copied() != Some(ma)
                    {
                        return false;
                    }
                    if let Some(targets) = &rx.target_stands
                        && !targets.contains(&sid)
                    {
                        return false;
                    }
                    if stand_max_age.get(&sid).copied().unwrap_or(0) < rx.min_stand_age_years {
                        return false;
                    }
                    // Minimum re-entry constraint.
                    if rx.min_reentry_years > 0
                        && let Some(&last_yr) = receipt.stand_last_harvest_year.get(&sid)
                        && current_year - last_yr < i64::from(rx.min_reentry_years)
                    {
                        return false;
                    }
                    true
                })
                .collect();

            candidates.sort_by(|&a, &b| match rx.ranking {
                StandRanking::OldestFirst => stand_max_age[&b]
                    .cmp(&stand_max_age[&a])
                    .then_with(|| stand_mean_wood[&b].total_cmp(&stand_mean_wood[&a]))
                    .then_with(|| a.cmp(&b)),
                StandRanking::HighestBiomassFirst => stand_mean_wood[&b]
                    .total_cmp(&stand_mean_wood[&a])
                    .then_with(|| a.cmp(&b)),
                StandRanking::LowestStandId => a.cmp(&b),
            });

            let mut selected_cells = 0usize;
            for sid in candidates {
                if rx.target_stands.is_none() && selected_cells >= area_budget_cells {
                    break;
                }
                // Check 4-neighbor adjacency green-up constraint against both prior ticks and
                // stands already entered earlier in this same tick.
                if rx.adjacency_green_up_years > 0 {
                    let blocked = topo.stand_neighbors.get(&sid).is_some_and(|nbrs| {
                        nbrs.iter().any(|nbr| {
                            entered_this_tick.contains(nbr)
                                || receipt.stand_last_harvest_year.get(nbr).is_some_and(|&ly| {
                                    current_year - ly < i64::from(rx.adjacency_green_up_years)
                                })
                        })
                    });
                    if blocked {
                        continue;
                    }
                }

                entered_this_tick.insert(sid);
                harvested_stands_this_tick.push(sid);
                receipt.stand_last_harvest_year.insert(sid, current_year);
                let s_cells = &topo.stand_cells[&sid];
                for &cell in s_cells {
                    cell_rx[cell] = Some(rx_idx);
                }
                selected_cells += s_cells.len();
            }
        }

        let harvested_cells_this_tick = cell_rx.iter().filter(|r| r.is_some()).count() as u64;
        receipt.ticks += 1;
        receipt.last_tick_harvested_stands = harvested_stands_this_tick.clone();
        receipt.last_tick_harvested_cells = harvested_cells_this_tick;
        receipt.last_tick_exported_wood_mol_c = 0.0;
        receipt.last_tick_slash_mol_c = 0.0;
        receipt.last_tick_harvested_stems = 0;
        receipt.last_tick_planted_stems = 0;

        if harvested_cells_this_tick == 0 {
            state.process_states.insert(
                LANDSCAPE_HARVEST_MODEL.to_owned(),
                serde_json::to_value(&receipt)?,
            );
            return Ok(());
        }

        let mut litter = prev.litter_mol_c.clone();
        let mut dead_wood = prev.dead_wood_mol_c.clone();
        let mut new_offsets = Vec::with_capacity(cells + 1);
        let mut new_cohorts = Vec::with_capacity(prev.cohorts.len());
        new_offsets.push(0u32);

        let mut total_exported_wood = 0.0_f64;
        let mut total_slash = 0.0_f64;
        let mut total_harvested_stems = 0u64;
        let mut total_planted_stems = 0u64;
        let mut total_imported_c = 0.0_f64;

        for (cell, &maybe_rx) in cell_rx.iter().enumerate() {
            let c_slice = prev.cell_cohorts(cell);
            let Some(rx_idx) = maybe_rx else {
                new_cohorts.extend_from_slice(c_slice);
                new_offsets.push(new_cohorts.len() as u32);
                continue;
            };
            let rx = &cfg.prescriptions[rx_idx];

            for (c_idx, orig) in c_slice.iter().enumerate() {
                let mut c = *orig;
                let rem_frac = if c.age_years >= rx.min_cohort_age_years {
                    rx.species_removal_fraction[usize::from(c.species)]
                } else {
                    0.0
                };
                if rem_frac > 0.0 {
                    let expected = f64::from(c.stems) * rem_frac;
                    let w = crate::random_word(
                        cfg.seed,
                        "landscape-harvest/cut",
                        CellId(cell as u32),
                        at,
                        c_idx as u64,
                    );
                    let cut = ((expected.floor() as u32)
                        + u32::from(cohort_landscape::unit_f64(w) < expected.fract()))
                    .min(c.stems);
                    if cut > 0 {
                        let frac = f64::from(cut) / f64::from(c.stems);
                        let cut_leaf = c.leaf_mol_c * frac;
                        let cut_res = c.reserve_mol_c * frac;
                        let cut_wood = c.wood_mol_c * frac;
                        let cut_root = c.root_mol_c * frac;

                        let exported = cut_wood * rx.wood_export_fraction;
                        let slash_wood = cut_wood - exported;
                        total_exported_wood += exported;
                        total_slash += slash_wood + cut_root + cut_leaf + cut_res;

                        litter[cell] += cut_leaf + cut_res;
                        dead_wood[cell] += slash_wood + cut_root;

                        c.leaf_mol_c -= cut_leaf;
                        c.reserve_mol_c -= cut_res;
                        c.wood_mol_c -= cut_wood;
                        c.root_mol_c -= cut_root;
                        c.stems -= cut;
                        total_harvested_stems += u64::from(cut);
                    }
                }
                if c.stems == 0 {
                    litter[cell] += c.total_carbon_mol_c();
                } else {
                    new_cohorts.push(c);
                }
            }

            if let Some(replant) = &rx.replant {
                let planted_c = f64::from(replant.stems_per_cell) * replant.seedling_mol_c;
                let quarter = planted_c * 0.25;
                new_cohorts.push(LandscapeCohort {
                    species: replant.species,
                    age_years: 0,
                    stems: replant.stems_per_cell,
                    leaf_mol_c: quarter,
                    wood_mol_c: quarter,
                    root_mol_c: quarter,
                    reserve_mol_c: planted_c - 3.0 * quarter,
                });
                total_planted_stems += u64::from(replant.stems_per_cell);
                total_imported_c += planted_c;
            }

            new_offsets.push(new_cohorts.len() as u32);
        }

        state.budget.harvest_mol_c += total_exported_wood;
        state.budget.imported_mol_c += total_imported_c;
        state.stem_flows.felled_for_recovery += total_harvested_stems;
        state.stem_flows.transplanted += total_planted_stems;
        state.cohort_landscape = Some(lcfg.rebuild_state(
            prev,
            at,
            prev.soil_water_m3.clone(),
            litter,
            dead_wood,
            new_offsets,
            new_cohorts,
        ));

        receipt.last_tick_exported_wood_mol_c = total_exported_wood;
        receipt.last_tick_slash_mol_c = total_slash;
        receipt.last_tick_harvested_stems = total_harvested_stems;
        receipt.last_tick_planted_stems = total_planted_stems;
        receipt.cumulative_harvested_stands += harvested_stands_this_tick.len() as u64;
        receipt.cumulative_harvested_cells += harvested_cells_this_tick;
        receipt.cumulative_exported_wood_mol_c += total_exported_wood;
        receipt.cumulative_slash_mol_c += total_slash;
        receipt.cumulative_harvested_stems += total_harvested_stems;
        receipt.cumulative_planted_stems += total_planted_stems;

        state.process_states.insert(
            LANDSCAPE_HARVEST_MODEL.to_owned(),
            serde_json::to_value(&receipt)?,
        );
        Ok(())
    }
}
