//! Lightweight multi-clock cohort landscape succession & regeneration (`cohort-landscape-clock`, `regeneration-bank`).
//!
//! Sources: Landsberg & Waring (1997) 3-PG fertility-rated stand production; Waring et al. (1998) &
//! Collalti & Prentice (2019) CUE (~0.47); White et al. (2000) root:leaf allocation; Scheller et al.
//! (2007) LANDIS-II multi-clock landscape architecture.
//! Limits: constant guild CUE ignores age-related CUE decline (DeLucia et al. 2007); cold-season
//! thresholds and regeneration gates are parameterized empirically against FIA plots (`data/sites/fia-*/`).
//!
//! Built on the `Process` bus (`kernel/process.rs`), separating compact cell-level cohort state from
//! individual site plants so 100,000+ ha landscapes run on annual/multi-year clocks with strict conservation.
use super::*;
use rayon::prelude::*;
use sha2::{Digest, Sha256};

/// Production from monthly light with a fixed share of gross fixation kept as growth, and
/// each cohort's leaf carbon following its own wood. No stand wood ceiling.
pub const COHORT_PRODUCTION_MODEL: &str = "cohort-landscape-clock";
/// Seedling bank below the tally size: establishment, survival and graduation into cohorts.
pub const REGENERATION_BANK_MODEL: &str = "regeneration-bank";
pub const SECONDS_PER_YEAR: i64 = 31_536_000;
pub const MAX_STEP_SECONDS: i64 = 10 * SECONDS_PER_YEAR;
pub const MAX_LANDSCAPE_CELLS: usize = 10_000_000;
const CHUNK_CELLS: usize = 1024;
const MAX_COHORTS_PER_CELL: usize = 16;
/// Stems that graduate from the seedling bank join the species' youngest cohort while that
/// cohort is younger than this, so a cell does not gain a cohort per species per year.
const RECRUIT_COHORT_BIN_YEARS: u16 = 10;
/// Shares of a graduating stem's carbon by pool: wood, leaf, coarse root, reserve.
const RECRUIT_POOL_SHARES: [f64; 4] = [0.70, 0.08, 0.154, 0.066];
/// Vertical photosynthetic nitrogen extinction coefficient across canopy LAI (Lloyd et al. 2010).
const CANOPY_N_DECAY_KN: f64 = 0.35;
/// Closed-canopy stand leaf-area ceiling (m^2/m^2, Asner et al. 2003).
const MAX_STAND_LAI: f64 = 5.5;
/// Non-structural reserve ceiling and mobilization buffer as fractions of structural carbon.
const MAX_RESERVE_FRACTION: f64 = 0.15;
const RESERVE_BUFFER_FRACTION: f64 = 0.08;
/// Net primary production as a share of gross (Waring, Landsberg & Williams 1998).
const CARBON_USE_EFFICIENCY: f64 = 0.47;
/// Exponent of leaf carbon on wood carbon as a cohort grows. Foliage against wood carbon of
/// 8,767 inventory trees at three sites gave 0.60 to 0.71 (`data/sites/fia-trees`).
const LEAF_ON_WOOD_EXPONENT: f64 = 0.7;
/// Monthly mean air temperature below which canopies fix nothing, and above which the
/// temperature does not limit them (deg C).
const COLD_LIMIT_C: (f64, f64) = (6.0, 10.0);
/// Carbon built into fine roots per unit built into leaves (White et al. 2000).
const FINE_ROOT_PER_LEAF: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeGrid {
    pub columns: u32,
    pub rows: u32,
    pub width_m: Metres,
}

impl LandscapeGrid {
    pub fn cells(&self) -> Result<usize> {
        let n = u64::from(self.columns) * u64::from(self.rows);
        if n == 0
            || n > MAX_LANDSCAPE_CELLS as u64
            || !self.width_m.0.is_finite()
            || self.width_m.0 <= 0.
            || !(self.width_m.0 * f64::from(self.columns.max(self.rows))).is_finite()
        {
            return Err(Error::Invalid("cohort landscape grid bounds"));
        }
        Ok(n as usize)
    }

    pub fn cell_area_m2(&self) -> f64 {
        self.width_m.0 * self.width_m.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeSoilClass {
    pub name: String,
    pub provenance: String,
    pub capacity_m: f64,
    pub initial_water_m: f64,
    /// Share of potential fixation that stands on this soil realise: the fertility rating
    /// of 3-PG (Landsberg & Waring 1997). A region's value is fitted to its
    /// remeasured inventory plots; without one the forecast is uncalibrated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fertility: Option<f64>,
    /// Optional soil texture descriptor (`sand`, `sandy_loam`, `loam`, `alluvium`, `clay_loam`,
    /// `clay`, `oxisol`) used for visual and ecological soil reporting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeSpecies {
    pub taxon: String,
    pub provenance: String,
    pub leaf_response: LeafResponse,
    pub leaf_m2_per_mol_leaf_c: f64,
    pub light_extinction_k: f64,
    pub water_m3_per_mol_gross_c: f64,
    pub growth_fraction: f64,
    pub leaf_allocation: f64,
    pub root_allocation: f64,
    pub wood_maintenance_per_year: f64,
    pub root_maintenance_per_year: f64,
    pub construction_yield: f64,
    pub leaf_turnover_per_year: f64,
    pub max_age_years: u16,
    pub annual_background_mortality: f64,
    pub maturity_age_years: u16,
    pub shade_tolerance: f64,
    pub dispersal_radius_cells: u16,
    pub seed_mol_c: f64,
    pub max_recruits_per_cell: u32,
}

/// Regeneration rates of one species, in the order of the landscape's species list.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegenerationSpecies {
    /// Seedlings entering the bank per hectare and year where seed arrives, with every gate
    /// open.
    pub seedlings_per_ha_year: f64,
    /// Share of the bank that dies in a year.
    pub annual_seedling_mortality: f64,
    /// Share of the bank that reaches the tally size in a year in full light and a year-long
    /// growing season.
    pub annual_graduation: f64,
    /// Carbon of one stem at the tally size, all pools.
    pub recruit_mol_c: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialSeedlings {
    pub cell: u32,
    pub species: u16,
    pub stems: u32,
}

/// A seedling bank per cell and species (`regeneration-bank`).
///
/// Seedlings establish where seed of their species arrives, die at a fixed rate and graduate
/// into cohorts at the tally size. Establishment is gated by light at the forest floor, by
/// the length of the warm season and by soil water; graduation by light and the warm season.
/// A seedling carries no carbon in the ledger: the carbon of a graduating stem is booked as
/// assimilation in the year it graduates.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeRegeneration {
    pub model: String,
    pub provenance: String,
    pub species: Vec<RegenerationSpecies>,
    /// The light gate is `floor_light ^ (light_exponent * (1 - shade_tolerance))`.
    pub light_exponent: f64,
    /// A region's rating of graduation, fitted to its remeasured plots; 1 without one.
    #[serde(default = "one")]
    pub graduation_scale: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_seedlings: Vec<InitialSeedlings>,
}

fn one() -> f64 {
    1.0
}

fn default_lapse_rate_c_per_km() -> f64 {
    6.5
}

fn default_landscape_runoff_fraction() -> f64 {
    0.72
}

/// Optional topographic surface on a cohort landscape grid (`(columns + 1) * (rows + 1)` vertices,
/// SW-first, split SW to NE — matching `site-beam-visibility` terrain conventions).
///
/// Couples large-scale landscapes to:
/// - environmental adiabatic temperature lapse (`lapse_rate_c_per_km`, standard ISA 6.5 °C/km),
/// - strictly water-conserving multi-direction (Quinn 1991) downslope saturation-excess runoff,
/// - topographic uphill/downhill wildfire spread bias in `landscape-fire`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeTerrain {
    pub vertex_up_m: Vec<f64>,
    #[serde(default = "default_lapse_rate_c_per_km")]
    pub lapse_rate_c_per_km: f64,
    #[serde(default = "default_landscape_runoff_fraction")]
    pub surface_runoff_fraction: f64,
}

impl LandscapeTerrain {
    fn tile_height(&self, cols: usize, col: usize, row: usize, x: f64, y: f64) -> f64 {
        let stride = cols + 1;
        let i = row * stride + col;
        let h = &self.vertex_up_m;
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        if x >= y {
            (1.0 - x) * h[i] + (x - y) * h[i + 1] + y * h[i + stride + 1]
        } else {
            (1.0 - y) * h[i] + (y - x) * h[i + stride] + x * h[i + stride + 1]
        }
    }

    /// Interpolated elevation (m) at `(east, north)` on the `(0,0)-(1,1)` triangle mesh.
    pub fn elevation(&self, grid: &LandscapeGrid, east: f64, north: f64) -> Option<f64> {
        let w = grid.width_m.0;
        let cols = grid.columns as usize;
        let rows = grid.rows as usize;
        if !(0.0..=w * cols as f64).contains(&east) || !(0.0..=w * rows as f64).contains(&north) {
            return None;
        }
        let x = east / w;
        let y = north / w;
        let col = (x as usize).min(cols - 1);
        let row = (y as usize).min(rows - 1);
        Some(self.tile_height(cols, col, row, x - col as f64, y - row as f64))
    }

    /// Cell-center elevations in SW-first row-major cell order.
    pub fn cell_elevations(&self, grid: &LandscapeGrid) -> Vec<f64> {
        let cols = grid.columns as usize;
        let rows = grid.rows as usize;
        let mut out = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                out.push(self.tile_height(cols, c, r, 0.5, 0.5));
            }
        }
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialLandscapeCohort {
    pub cell: u32,
    pub species: u16,
    pub age_years: u16,
    pub stems: u32,
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProceduralCohortSpec {
    pub species: u16,
    pub age_years: u16,
    pub stems: u32,
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProceduralCommunity {
    pub weight: f64,
    pub cohorts: Vec<ProceduralCohortSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LandscapeLayout {
    Explicit {
        cell_soil_class: Vec<u16>,
        cohorts: Vec<InitialLandscapeCohort>,
    },
    Procedural {
        soil_weights: Vec<f64>,
        communities: Vec<ProceduralCommunity>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlotLocation {
    pub plot_id: String,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CohortLandscapeConfig {
    /// Compact storage order for independent geolocated samples.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventory_plots: Vec<PlotLocation>,
    /// Probability of a seed reaching a sunlit microsite in a dark cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_fraction: Option<f64>,
    pub model: String,
    pub provenance: String,
    pub grid: LandscapeGrid,
    pub step_seconds: i64,
    pub seed: u64,
    pub litter_decay_per_year: f64,
    pub dead_wood_decay_per_year: f64,
    pub soil_classes: Vec<LandscapeSoilClass>,
    pub species: Vec<LandscapeSpecies>,
    pub layout: LandscapeLayout,
    /// When true, cohort mortality uses a binomial draw `Binomial(stems, p_mort)` instead of
    /// `floor(expected) + Bernoulli(fract(expected))`. Defaults to false so earlier scored
    /// scenarios reproduce byte-for-byte.
    #[serde(default)]
    pub binomial_mortality: bool,
    /// A seedling bank in place of immediate establishment from seed. Absent, the clock
    /// keeps the rule its scored versions ran with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regeneration: Option<LandscapeRegeneration>,
    /// Optional elevation surface for orographic cooling, downslope watershed runoff, and
    /// topographic wildfire spread. Absent, the landscape stays flat and reproduces prior runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<LandscapeTerrain>,
}

/// Compact 40-byte cohort record packed in CSR order by cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandscapeCohort {
    pub species: u16,
    pub age_years: u16,
    pub stems: u32,
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub reserve_mol_c: f64,
}

// Keep a bounded age distribution without letting the first species to
// reproduce monopolise every slot. Only combine the same taxon. Keep the
// older age so merging cannot reset the longevity clock.
fn make_gap_slot(cohorts: &mut Vec<LandscapeCohort>, start: usize) {
    let cell = &cohorts[start..];
    let mut best = None;
    for (i, a) in cell.iter().enumerate() {
        for (j, b) in cell[..i].iter().enumerate() {
            if a.species == b.species && a.stems.checked_add(b.stems).is_some() {
                // Prefer pairs within a canopy column over pairs across it.
                let pair = (
                    (a.age_years < 10) != (b.age_years < 10),
                    a.age_years.abs_diff(b.age_years),
                    i,
                    j,
                );
                if best.is_none_or(|old| pair < old) {
                    best = Some(pair);
                }
            }
        }
    }
    if let Some((_, _, i, j)) = best {
        let a = cohorts.remove(start + i);
        let b = &mut cohorts[start + j];
        b.age_years = b.age_years.max(a.age_years);
        b.stems += a.stems;
        b.leaf_mol_c += a.leaf_mol_c;
        b.wood_mol_c += a.wood_mol_c;
        b.root_mol_c += a.root_mol_c;
        b.reserve_mol_c += a.reserve_mol_c;
    }
}

impl LandscapeCohort {
    #[inline]
    pub fn total_carbon_mol_c(&self) -> f64 {
        self.leaf_mol_c + self.wood_mol_c + self.root_mol_c + self.reserve_mol_c
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LandscapeSpeciesSummary {
    pub species_index: u16,
    pub taxon: String,
    pub cohorts: u64,
    pub stems: u64,
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub reserve_mol_c: f64,
}

/// Lightweight cohort landscape state stored separately from detailed sub-daily site plants.
/// Wrapped in `Arc` on `State` so intermediate sub-daily steps share it with zero cloning.
#[derive(Clone, Debug)]
pub struct CohortLandscapeState {
    pub grid: LandscapeGrid,
    pub ticks_executed: u64,
    pub last_tick_at: Tick,
    /// Stems of tally size, in cohorts. Seedlings of a bank are counted apart.
    pub total_stems: u64,
    /// Seedlings below the tally size; zero without a seedling bank.
    pub total_seedlings: u64,
    pub total_live_carbon_mol_c: f64,
    pub total_litter_mol_c: f64,
    pub total_dead_wood_mol_c: f64,
    pub total_soil_water_m3: f64,
    pub species_summaries: Vec<LandscapeSpeciesSummary>,
    /// Cryptographic commitment to every cell's water, dead organic pools, and packed cohorts.
    pub cell_state_sha256: String,
    pub(crate) cell_soil_class: Arc<[u16]>,
    pub(crate) soil_water_m3: Vec<f64>,
    pub(crate) litter_mol_c: Vec<f64>,
    pub(crate) dead_wood_mol_c: Vec<f64>,
    pub(crate) cell_offsets: Vec<u32>,
    pub(crate) cohorts: Vec<LandscapeCohort>,
    /// Seedling bank; empty vectors when the scenario declares no regeneration.
    pub(crate) bank: SeedlingBank,
}

/// Seedlings below the tally size, per cell and species, and the running count of stems
/// that graduated into cohorts.
#[derive(Clone, Debug, Default)]
pub(crate) struct SeedlingBank {
    pub(crate) seedlings: Arc<Vec<u32>>,
    pub(crate) graduated: Arc<Vec<u32>>,
}

impl CohortLandscapeState {
    /// Seedlings of each species in a cell; empty without a seedling bank.
    pub fn cell_seedlings(&self, cell: usize) -> &[u32] {
        let n = self.species_summaries.len();
        self.bank
            .seedlings
            .get(cell * n..(cell + 1) * n)
            .unwrap_or(&[])
    }

    /// Stems of each species that have graduated from the bank into cohorts in a cell since
    /// the run opened; empty without a seedling bank.
    pub fn cell_graduated(&self, cell: usize) -> &[u32] {
        let n = self.species_summaries.len();
        self.bank
            .graduated
            .get(cell * n..(cell + 1) * n)
            .unwrap_or(&[])
    }

    #[inline]
    pub fn total_carbon_mol_c(&self) -> f64 {
        self.total_live_carbon_mol_c + self.total_litter_mol_c + self.total_dead_wood_mol_c
    }

    pub fn cell_cohorts(&self, cell: usize) -> &[LandscapeCohort] {
        let start = self.cell_offsets[cell] as usize;
        let end = self.cell_offsets[cell + 1] as usize;
        &self.cohorts[start..end]
    }

    pub fn cell_soil_class(&self) -> &[u16] {
        &self.cell_soil_class
    }

    pub fn soil_water_m3(&self) -> &[f64] {
        &self.soil_water_m3
    }

    pub fn litter_mol_c(&self) -> &[f64] {
        &self.litter_mol_c
    }

    pub fn dead_wood_mol_c(&self) -> &[f64] {
        &self.dead_wood_mol_c
    }
}

/// Interactive mid-run silvicultural & disturbance interventions applied to a set of landscape cells.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LandscapeIntervention {
    /// Remove a fraction of stems from every cohort in target cells; export timber and leave slash.
    SelectiveThin {
        removal_fraction: f64,
        wood_export_fraction: f64,
    },
    /// Plant a new cohort of `species` into target cells (imports seedling carbon cleanly).
    EnrichPlant {
        species: u16,
        stems_per_cell: u32,
        age_years: u16,
    },
    /// Clear live cohorts and remove 85% of surface fuel to establish a firebreak corridor.
    CutFirebreak,
    /// Controlled fuel-reduction burn at severity 1 (low), 2 (moderate), or 3 (high).
    PrescribedBurn { severity: u8 },
}

impl LandscapeIntervention {
    pub fn validate(&self, cfg: &CohortLandscapeConfig) -> Result<()> {
        match *self {
            Self::SelectiveThin {
                removal_fraction,
                wood_export_fraction,
            } => {
                if !removal_fraction.is_finite()
                    || !(0.01..=1.0).contains(&removal_fraction)
                    || !wood_export_fraction.is_finite()
                    || !(0.0..=1.0).contains(&wood_export_fraction)
                {
                    return Err(Error::Invalid("landscape selective thin parameters"));
                }
            }
            Self::EnrichPlant {
                species,
                stems_per_cell,
                age_years,
            } => {
                if usize::from(species) >= cfg.species.len()
                    || stems_per_cell == 0
                    || stems_per_cell > 50_000
                    || age_years == 0
                {
                    return Err(Error::Invalid("landscape enrichment plant parameters"));
                }
            }
            Self::CutFirebreak => {}
            Self::PrescribedBurn { severity } => {
                if !(1..=3).contains(&severity) {
                    return Err(Error::Invalid("prescribed burn severity must be 1..=3"));
                }
            }
        }
        Ok(())
    }
}

impl CohortLandscapeConfig {
    /// Apply an interactive management intervention to `cells`, conserving carbon and stems exactly.
    pub(super) fn apply_management_intervention(
        &self,
        prev: &CohortLandscapeState,
        at: Tick,
        cells: &[u32],
        intervention: &LandscapeIntervention,
        budget: &mut Budget,
        stem_flows: &mut stand::StemFlows,
    ) -> Result<Arc<CohortLandscapeState>> {
        let total_cells = self.grid.cells()?;
        let mut selected = vec![false; total_cells];
        for &c in cells {
            let idx = c as usize;
            if idx >= total_cells {
                return Err(Error::Invalid("landscape intervention cell out of bounds"));
            }
            selected[idx] = true;
        }
        let mut litter = prev.litter_mol_c.clone();
        let mut dead_wood = prev.dead_wood_mol_c.clone();
        let soil_water = prev.soil_water_m3.clone();
        let mut new_offsets = Vec::with_capacity(total_cells + 1);
        let mut new_cohorts = Vec::with_capacity(prev.cohorts.len() + cells.len());
        new_offsets.push(0u32);

        for cell in 0..total_cells {
            let start = new_cohorts.len();
            if !selected[cell] {
                new_cohorts.extend_from_slice(prev.cell_cohorts(cell));
                new_offsets.push(new_cohorts.len() as u32);
                continue;
            }
            match *intervention {
                LandscapeIntervention::SelectiveThin {
                    removal_fraction,
                    wood_export_fraction,
                } => {
                    for &orig in prev.cell_cohorts(cell) {
                        let cut = ((f64::from(orig.stems) * removal_fraction).round() as u32)
                            .min(orig.stems);
                        if cut == 0 {
                            new_cohorts.push(orig);
                            continue;
                        }
                        let frac = f64::from(cut) / f64::from(orig.stems);
                        let cut_leaf = orig.leaf_mol_c * frac;
                        let cut_res = orig.reserve_mol_c * frac;
                        let cut_wood = orig.wood_mol_c * frac;
                        let cut_root = orig.root_mol_c * frac;
                        let exported = cut_wood * wood_export_fraction;
                        let slash_wood = cut_wood - exported;
                        budget.harvest_mol_c += exported;
                        litter[cell] += cut_leaf + cut_res;
                        dead_wood[cell] += slash_wood + cut_root;
                        stem_flows.removed_off_site += u64::from(cut);
                        let rem = orig.stems - cut;
                        if rem > 0 {
                            new_cohorts.push(LandscapeCohort {
                                stems: rem,
                                leaf_mol_c: orig.leaf_mol_c - cut_leaf,
                                wood_mol_c: orig.wood_mol_c - cut_wood,
                                root_mol_c: orig.root_mol_c - cut_root,
                                reserve_mol_c: orig.reserve_mol_c - cut_res,
                                ..orig
                            });
                        }
                    }
                }
                LandscapeIntervention::EnrichPlant {
                    species,
                    stems_per_cell,
                    age_years,
                } => {
                    new_cohorts.extend_from_slice(prev.cell_cohorts(cell));
                    let sp_max_age = self.species[usize::from(species)].max_age_years.max(2);
                    let age = age_years.clamp(1, sp_max_age - 1);
                    let age_frac = (f64::from(age) / 90.0).clamp(0.03, 1.8);
                    let wood_per_stem =
                        (160.0 + 7000.0 * age_frac.powf(1.35)).clamp(80.0, 20_000.0);
                    let wood = (f64::from(stems_per_cell) * wood_per_stem).round();
                    let leaf_frac = 0.065 - 0.033 * (f64::from(age) / 100.0).clamp(0.0, 1.0);
                    let leaf = (wood * leaf_frac).round();
                    let root = (wood * 0.21).round();
                    let reserve = (wood * 0.075).round();
                    budget.imported_mol_c += leaf + wood + root + reserve;
                    stem_flows.transplanted += u64::from(stems_per_cell);
                    let added = LandscapeCohort {
                        species,
                        age_years: age,
                        stems: stems_per_cell,
                        leaf_mol_c: leaf,
                        wood_mol_c: wood,
                        root_mol_c: root,
                        reserve_mol_c: reserve,
                    };
                    if new_cohorts.len() - start >= MAX_COHORTS_PER_CELL {
                        make_gap_slot(&mut new_cohorts, start);
                    }
                    if new_cohorts.len() - start < MAX_COHORTS_PER_CELL {
                        new_cohorts.push(added);
                    } else if let Some(slot) = new_cohorts[start..].first_mut() {
                        slot.stems = slot.stems.saturating_add(added.stems);
                        slot.leaf_mol_c += added.leaf_mol_c;
                        slot.wood_mol_c += added.wood_mol_c;
                        slot.root_mol_c += added.root_mol_c;
                        slot.reserve_mol_c += added.reserve_mol_c;
                    }
                    new_cohorts[start..].sort_by_key(|c| (c.species, c.age_years));
                }
                LandscapeIntervention::CutFirebreak => {
                    let cleared_lit = litter[cell] * 0.85;
                    let cleared_dw = dead_wood[cell] * 0.85;
                    litter[cell] -= cleared_lit;
                    dead_wood[cell] -= cleared_dw;
                    // Cleared surface fuels and non-merchantable corridor slash/stumps oxidize
                    // (pile-burn/clearing loss); only merchantable stem wood (85%) counts as harvest.
                    budget.respiration_mol_c += cleared_lit + cleared_dw;
                    for &orig in prev.cell_cohorts(cell) {
                        let exported_wood = orig.wood_mol_c * 0.85;
                        let slash_wood = orig.wood_mol_c - exported_wood;
                        budget.harvest_mol_c += exported_wood;
                        budget.respiration_mol_c +=
                            orig.leaf_mol_c + orig.reserve_mol_c + orig.root_mol_c + slash_wood;
                        stem_flows.removed_off_site += u64::from(orig.stems);
                    }
                }
                LandscapeIntervention::PrescribedBurn { severity } => {
                    let sev_frac = match severity {
                        1 => 0.28,
                        2 => 0.56,
                        _ => 0.88,
                    };
                    let lit_burn = litter[cell] * (0.45 + 0.45 * sev_frac);
                    let dw_burn = dead_wood[cell] * (0.18 + 0.42 * sev_frac);
                    litter[cell] -= lit_burn;
                    dead_wood[cell] -= dw_burn;
                    budget.respiration_mol_c += lit_burn + dw_burn;
                    for &orig in prev.cell_cohorts(cell) {
                        let age_shield = (f64::from(orig.age_years) / 80.0).clamp(0.15, 0.70);
                        let mort = (sev_frac * (1.0 - age_shield * 0.65)).clamp(0.02, 0.96);
                        let killed =
                            ((f64::from(orig.stems) * mort).round() as u32).min(orig.stems);
                        let frac = if orig.stems > 0 {
                            f64::from(killed) / f64::from(orig.stems)
                        } else {
                            0.0
                        };
                        let k_leaf = orig.leaf_mol_c * frac;
                        let k_res = orig.reserve_mol_c * frac;
                        let k_wood = orig.wood_mol_c * frac;
                        let k_root = orig.root_mol_c * frac;
                        let comb = k_leaf * 0.70 + k_res * 0.50;
                        budget.respiration_mol_c += comb;
                        litter[cell] += (k_leaf + k_res) - comb;
                        dead_wood[cell] += k_wood + k_root;
                        stem_flows.census_deaths += u64::from(killed);
                        let rem = orig.stems - killed;
                        if rem > 0 {
                            new_cohorts.push(LandscapeCohort {
                                stems: rem,
                                leaf_mol_c: orig.leaf_mol_c - k_leaf,
                                wood_mol_c: orig.wood_mol_c - k_wood,
                                root_mol_c: orig.root_mol_c - k_root,
                                reserve_mol_c: orig.reserve_mol_c - k_res,
                                ..orig
                            });
                        }
                    }
                }
            }
            new_offsets.push(new_cohorts.len() as u32);
        }

        Ok(Arc::new(finalize_state(
            prev.grid,
            &self.species,
            prev.ticks_executed,
            at,
            Arc::clone(&prev.cell_soil_class),
            soil_water,
            litter,
            dead_wood,
            new_offsets,
            new_cohorts,
            prev.bank.clone(),
        )))
    }
}

/// Compact serializable view of `CohortLandscapeState` used for `State::hash()` and archive observations.
/// `cell_state_sha256` commits cryptographically to every cell and cohort record.
impl Serialize for CohortLandscapeState {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Summary<'a> {
            grid: LandscapeGrid,
            cells: usize,
            cohorts: usize,
            ticks_executed: u64,
            last_tick_at: Tick,
            total_stems: u64,
            total_live_carbon_mol_c: f64,
            total_litter_mol_c: f64,
            total_dead_wood_mol_c: f64,
            total_soil_water_m3: f64,
            species_summaries: &'a [LandscapeSpeciesSummary],
            cell_state_sha256: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            seedlings: Option<u64>,
        }
        let banked = !self.bank.seedlings.is_empty();
        Summary {
            grid: self.grid,
            cells: self.soil_water_m3.len(),
            cohorts: self.cohorts.len(),
            ticks_executed: self.ticks_executed,
            last_tick_at: self.last_tick_at,
            total_stems: self.total_stems,
            total_live_carbon_mol_c: self.total_live_carbon_mol_c,
            total_litter_mol_c: self.total_litter_mol_c,
            total_dead_wood_mol_c: self.total_dead_wood_mol_c,
            total_soil_water_m3: self.total_soil_water_m3,
            species_summaries: &self.species_summaries,
            cell_state_sha256: &self.cell_state_sha256,
            seedlings: banked.then_some(self.total_seedlings),
        }
        .serialize(serializer)
    }
}

impl CohortLandscapeConfig {
    /// Rebuild a `CohortLandscapeState` from updated cell pools and packed cohorts, recomputing
    /// exact landscape summaries and `cell_state_sha256`. Used by built-in and extension processes.
    #[allow(clippy::too_many_arguments)]
    pub fn rebuild_state(
        &self,
        prev: &CohortLandscapeState,
        at: Tick,
        soil_water_m3: Vec<f64>,
        litter_mol_c: Vec<f64>,
        dead_wood_mol_c: Vec<f64>,
        cell_offsets: Vec<u32>,
        cohorts: Vec<LandscapeCohort>,
    ) -> Arc<CohortLandscapeState> {
        Arc::new(finalize_state(
            self.grid,
            &self.species,
            prev.ticks_executed,
            at,
            Arc::clone(&prev.cell_soil_class),
            soil_water_m3,
            litter_mol_c,
            dead_wood_mol_c,
            cell_offsets,
            cohorts,
            prev.bank.clone(),
        ))
    }

    pub(super) fn validate(&self, scenario_step_seconds: i64) -> Result<()> {
        let cells = self.grid.cells()?;
        if self
            .gap_fraction
            .is_some_and(|v| !(0.0..1.0).contains(&v) || self.regeneration.is_some())
        {
            return Err(Error::Invalid(
                "gap fraction requires immediate establishment and probability in [0,1)",
            ));
        }
        if !self.inventory_plots.is_empty() {
            let mut ids = std::collections::BTreeSet::new();
            if self.inventory_plots.len() != cells
                || !matches!(self.layout, LandscapeLayout::Explicit { .. })
                || self.species.iter().any(|sp| sp.dispersal_radius_cells != 0)
                || self.inventory_plots.iter().any(|p| {
                    p.plot_id.is_empty()
                        || !ids.insert(&p.plot_id)
                        || !(-90.0..=90.0).contains(&p.latitude_deg)
                        || !(-180.0..=180.0).contains(&p.longitude_deg)
                })
            {
                return Err(Error::Invalid(
                    "independent inventory plots require unique ids, valid coordinates and local dispersal",
                ));
            }
        }
        if self.model != COHORT_PRODUCTION_MODEL
            || self.provenance.trim().is_empty()
            || self.step_seconds < 86400
            || self.step_seconds > MAX_STEP_SECONDS
            || self.step_seconds % scenario_step_seconds != 0
            || !self.litter_decay_per_year.is_finite()
            || self.litter_decay_per_year < 0.
            || !self.dead_wood_decay_per_year.is_finite()
            || self.dead_wood_decay_per_year < 0.
            || self.soil_classes.is_empty()
            || self.soil_classes.len() > u16::MAX as usize
            || self.species.is_empty()
            || self.species.len() > u16::MAX as usize
        {
            return Err(Error::Invalid("cohort landscape configuration"));
        }
        for soil in &self.soil_classes {
            if soil.name.trim().is_empty()
                || soil.provenance.trim().is_empty()
                || !positive(soil.capacity_m)
                || !soil.initial_water_m.is_finite()
                || !(0.0..=soil.capacity_m).contains(&soil.initial_water_m)
                || soil
                    .fertility
                    .is_some_and(|f| !f.is_finite() || f <= 0.0 || f > 2.0)
            {
                return Err(Error::Invalid("cohort landscape soil class"));
            }
        }
        for sp in &self.species {
            sp.leaf_response.evaluate(0.)?;
            if sp.taxon.trim().is_empty()
                || sp.provenance.trim().is_empty()
                || !positive(sp.leaf_m2_per_mol_leaf_c)
                || !positive(sp.light_extinction_k)
                || !positive(sp.water_m3_per_mol_gross_c)
                || !(0.0..=1.0).contains(&sp.growth_fraction)
                || !(0.0..=1.0).contains(&sp.leaf_allocation)
                || !(0.0..=1.0).contains(&sp.root_allocation)
                || sp.leaf_allocation + sp.root_allocation > 1.0
                || !sp.wood_maintenance_per_year.is_finite()
                || sp.wood_maintenance_per_year < 0.
                || !sp.root_maintenance_per_year.is_finite()
                || sp.root_maintenance_per_year < 0.
                || !positive(sp.construction_yield)
                || sp.construction_yield > 1.0
                || !sp.leaf_turnover_per_year.is_finite()
                || sp.leaf_turnover_per_year < 0.
                || sp.max_age_years == 0
                || !(0.0..=1.0).contains(&sp.annual_background_mortality)
                || !(0.0..=1.0).contains(&sp.shade_tolerance)
                || !positive(sp.seed_mol_c)
            {
                return Err(Error::Invalid("cohort landscape species parameters"));
            }
        }
        if let Some(regen) = &self.regeneration {
            let rate = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
            if regen.model != REGENERATION_BANK_MODEL
                || regen.provenance.trim().is_empty()
                || regen.species.len() != self.species.len()
                || !regen.light_exponent.is_finite()
                || regen.light_exponent < 0.0
                || !positive(regen.graduation_scale)
                || regen.graduation_scale > 100.0
                || regen.species.iter().any(|r| {
                    !r.seedlings_per_ha_year.is_finite()
                        || r.seedlings_per_ha_year < 0.0
                        || !rate(r.annual_seedling_mortality)
                        || !rate(r.annual_graduation)
                        || !positive(r.recruit_mol_c)
                })
                || regen.initial_seedlings.iter().any(|i| {
                    i.cell as usize >= cells || usize::from(i.species) >= self.species.len()
                })
            {
                return Err(Error::Invalid("cohort landscape regeneration"));
            }
        }
        if let Some(terrain) = &self.terrain {
            let expected_verts = (self.grid.columns as usize + 1) * (self.grid.rows as usize + 1);
            if terrain.vertex_up_m.len() != expected_verts
                || !terrain.vertex_up_m.iter().all(|v| v.is_finite())
                || !terrain.lapse_rate_c_per_km.is_finite()
                || !(0.0..=15.0).contains(&terrain.lapse_rate_c_per_km)
                || !terrain.surface_runoff_fraction.is_finite()
                || !(0.0..=1.0).contains(&terrain.surface_runoff_fraction)
            {
                return Err(Error::Invalid("cohort landscape terrain"));
            }
        }
        match &self.layout {
            LandscapeLayout::Explicit {
                cell_soil_class,
                cohorts,
            } => {
                if cell_soil_class.len() != cells
                    || cell_soil_class
                        .iter()
                        .any(|&s| usize::from(s) >= self.soil_classes.len())
                {
                    return Err(Error::Invalid("explicit landscape soil class assignments"));
                }
                for c in cohorts {
                    if c.cell as usize >= cells
                        || usize::from(c.species) >= self.species.len()
                        || c.stems == 0
                        || ![c.leaf_mol_c, c.wood_mol_c, c.root_mol_c, c.reserve_mol_c]
                            .iter()
                            .all(|v| v.is_finite() && *v >= 0.)
                    {
                        return Err(Error::Invalid("explicit opening landscape cohort"));
                    }
                }
            }
            LandscapeLayout::Procedural {
                soil_weights,
                communities,
            } => {
                if soil_weights.len() != self.soil_classes.len()
                    || soil_weights.iter().any(|w| !w.is_finite() || *w < 0.)
                    || soil_weights.iter().sum::<f64>() <= 0.
                    || communities.is_empty()
                    || communities
                        .iter()
                        .any(|c| !c.weight.is_finite() || c.weight < 0.)
                    || communities.iter().map(|c| c.weight).sum::<f64>() <= 0.
                {
                    return Err(Error::Invalid("procedural landscape weights"));
                }
                for community in communities {
                    if community.cohorts.len() > MAX_COHORTS_PER_CELL {
                        return Err(Error::Invalid("too many cohorts in procedural community"));
                    }
                    for c in &community.cohorts {
                        if usize::from(c.species) >= self.species.len()
                            || c.stems == 0
                            || ![c.leaf_mol_c, c.wood_mol_c, c.root_mol_c, c.reserve_mol_c]
                                .iter()
                                .all(|v| v.is_finite() && *v >= 0.)
                        {
                            return Err(Error::Invalid("procedural opening cohort"));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn work_units(&self, start: Tick, end: Tick) -> Result<u64> {
        let cells = self.grid.cells()? as u64;
        let ticks = ((end.0 - start.0).max(0) / self.step_seconds) as u64;
        Ok(ticks.saturating_mul(cells))
    }

    pub(super) fn initialize(
        &self,
        origin: Tick,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Arc<CohortLandscapeState>> {
        let cells = self.grid.cells()?;
        let area = self.grid.cell_area_m2();
        let (cell_soil_class, cell_offsets, cohorts) = match &self.layout {
            LandscapeLayout::Explicit {
                cell_soil_class,
                cohorts,
            } => {
                let mut by_cell: Vec<Vec<LandscapeCohort>> = vec![Vec::new(); cells];
                for c in cohorts {
                    by_cell[c.cell as usize].push(LandscapeCohort {
                        species: c.species,
                        age_years: c.age_years,
                        stems: c.stems,
                        leaf_mol_c: c.leaf_mol_c,
                        wood_mol_c: c.wood_mol_c,
                        root_mol_c: c.root_mol_c,
                        reserve_mol_c: c.reserve_mol_c,
                    });
                }
                let mut offsets = Vec::with_capacity(cells + 1);
                let mut flat = Vec::with_capacity(cohorts.len());
                offsets.push(0u32);
                for mut list in by_cell {
                    if list.len() > MAX_COHORTS_PER_CELL {
                        return Err(Error::Invalid("cell exceeds maximum cohorts"));
                    }
                    list.sort_by_key(|c| (c.species, c.age_years));
                    flat.extend(list);
                    offsets.push(flat.len() as u32);
                }
                (
                    Arc::<[u16]>::from(cell_soil_class.as_slice()),
                    offsets,
                    flat,
                )
            }
            LandscapeLayout::Procedural {
                soil_weights,
                communities,
            } => {
                let soil_cdf = build_cdf(soil_weights);
                let comm_weights: Vec<f64> = communities.iter().map(|c| c.weight).collect();
                let comm_cdf = build_cdf(&comm_weights);
                let num_chunks = cells.div_ceil(CHUNK_CELLS);
                let chunks: Vec<(Vec<u16>, Vec<u32>, Vec<LandscapeCohort>)> = (0..num_chunks)
                    .into_par_iter()
                    .map(|chunk_idx| {
                        let start = chunk_idx * CHUNK_CELLS;
                        let end = (start + CHUNK_CELLS).min(cells);
                        let len = end - start;
                        let mut soils = Vec::with_capacity(len);
                        let mut counts = Vec::with_capacity(len);
                        let mut local_cohorts = Vec::with_capacity(len * 3);
                        for cell in start..end {
                            let w_soil = crate::random_word(
                                self.seed,
                                "cohort-landscape/init-soil",
                                CellId(cell as u32),
                                origin,
                                0,
                            );
                            let soil_idx = sample_cdf(&soil_cdf, unit_f64(w_soil)) as u16;
                            soils.push(soil_idx);
                            let w_comm = crate::random_word(
                                self.seed,
                                "cohort-landscape/init-community",
                                CellId(cell as u32),
                                origin,
                                1,
                            );
                            let comm_idx = sample_cdf(&comm_cdf, unit_f64(w_comm));
                            let comm = &communities[comm_idx];
                            let mut cell_list: Vec<LandscapeCohort> = comm
                                .cohorts
                                .iter()
                                .map(|c| LandscapeCohort {
                                    species: c.species,
                                    age_years: c.age_years,
                                    stems: c.stems,
                                    leaf_mol_c: c.leaf_mol_c,
                                    wood_mol_c: c.wood_mol_c,
                                    root_mol_c: c.root_mol_c,
                                    reserve_mol_c: c.reserve_mol_c,
                                })
                                .collect();
                            cell_list.sort_by_key(|c| (c.species, c.age_years));
                            counts.push(cell_list.len() as u32);
                            local_cohorts.extend(cell_list);
                        }
                        (soils, counts, local_cohorts)
                    })
                    .collect();
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                let total_cohorts: usize = chunks.iter().map(|(_, _, c)| c.len()).sum();
                let mut soils = Vec::with_capacity(cells);
                let mut offsets = Vec::with_capacity(cells + 1);
                let mut flat = Vec::with_capacity(total_cohorts);
                offsets.push(0u32);
                let mut running = 0u32;
                for (s, counts, c) in chunks {
                    soils.extend(s);
                    for count in counts {
                        running += count;
                        offsets.push(running);
                    }
                    flat.extend(c);
                }
                (Arc::<[u16]>::from(soils), offsets, flat)
            }
        };

        let soil_water_m3: Vec<f64> = cell_soil_class
            .iter()
            .map(|&s| self.soil_classes[usize::from(s)].initial_water_m * area)
            .collect();
        let litter_mol_c = vec![0.; cells];
        let dead_wood_mol_c = vec![0.; cells];
        let bank = self
            .regeneration
            .as_ref()
            .map_or_else(SeedlingBank::default, |regen| {
                let n = self.species.len();
                let mut seedlings = vec![0u32; cells * n];
                for i in &regen.initial_seedlings {
                    let slot = &mut seedlings[i.cell as usize * n + usize::from(i.species)];
                    *slot = slot.saturating_add(i.stems);
                }
                SeedlingBank {
                    seedlings: Arc::new(seedlings),
                    graduated: Arc::new(vec![0u32; cells * n]),
                }
            });

        Ok(Arc::new(finalize_state(
            self.grid,
            &self.species,
            0,
            origin,
            cell_soil_class,
            soil_water_m3,
            litter_mol_c,
            dead_wood_mol_c,
            cell_offsets,
            cohorts,
            bank,
        )))
    }
}

fn build_cdf(weights: &[f64]) -> Vec<f64> {
    let total: f64 = weights.iter().sum();
    let mut cdf = Vec::with_capacity(weights.len());
    let mut acc = 0.;
    for &w in weights {
        acc += w / total;
        cdf.push(acc);
    }
    if let Some(last) = cdf.last_mut() {
        *last = 1.0;
    }
    cdf
}

#[inline]
fn sample_cdf(cdf: &[f64], u: f64) -> usize {
    let idx = cdf.partition_point(|&v| v <= u);
    idx.min(cdf.len() - 1)
}

#[inline]
pub(super) fn unit_f64(word: u64) -> f64 {
    // 53 bits of uniform precision in [0, 1).
    ((word >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

/// Deterministic standard normal N(0, 1) draw via Box-Muller from two keyed random words.
#[inline]
pub(super) fn normal_01(seed: u64, domain: &str, cell: CellId, at: Tick, salt: u64) -> f64 {
    let w1 = crate::random_word(seed, domain, cell, at, salt);
    let w2 = crate::random_word(seed, domain, cell, at, salt ^ 0x9e37_79b9_7f4a_7c15);
    let u1 = unit_f64(w1).max(1e-15);
    let u2 = unit_f64(w2);
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

/// Stochastic Poisson(lambda) draw for any finite `lambda >= 0`:
/// - exact Knuth algorithm for `lambda <= 30.0`,
/// - normal approximation with continuity rounding for `lambda > 30.0` (never collapsed to a constant).
pub(super) fn poisson_draw(
    lambda: f64,
    seed: u64,
    domain: &str,
    cell: CellId,
    at: Tick,
    salt: u64,
) -> u32 {
    if !lambda.is_finite() || lambda <= 0.0 {
        return 0;
    }
    if lambda > 30.0 {
        let z = normal_01(seed, domain, cell, at, salt);
        return (lambda + lambda.sqrt() * z)
            .round()
            .clamp(0.0, u32::MAX as f64) as u32;
    }
    let limit = (-lambda).exp();
    let mut prod = 1.0;
    let mut k = 0u32;
    loop {
        let w = crate::random_word(
            seed,
            domain,
            cell,
            at,
            salt.wrapping_mul(1_009).wrapping_add(u64::from(k)),
        );
        prod *= unit_f64(w).max(1e-15);
        if prod <= limit || k >= 1_000 {
            return k;
        }
        k += 1;
    }
}

/// Stochastic Binomial(n, p) draw for cohort stem deaths:
/// - exact sum of `n` independent Bernoulli(p) trials for `n <= 64`,
/// - Poisson tail approximation when `min(np, n(1-p)) < 10`,
/// - normal approximation otherwise.
pub(super) fn binomial_draw(
    n: u32,
    p: f64,
    seed: u64,
    domain: &str,
    cell: CellId,
    at: Tick,
    salt: u64,
) -> u32 {
    if n == 0 || !p.is_finite() || p <= 0.0 {
        return 0;
    }
    if p >= 1.0 {
        return n;
    }
    if n <= 64 {
        let mut count = 0u32;
        for i in 0..n {
            let w = crate::random_word(
                seed,
                domain,
                cell,
                at,
                salt.wrapping_mul(131).wrapping_add(u64::from(i)),
            );
            if unit_f64(w) < p {
                count += 1;
            }
        }
        return count;
    }
    let nf = f64::from(n);
    let mean = nf * p;
    let q_mean = nf * (1.0 - p);
    if mean < 10.0 {
        return poisson_draw(mean, seed, domain, cell, at, salt).min(n);
    }
    if q_mean < 10.0 {
        return n.saturating_sub(poisson_draw(q_mean, seed, domain, cell, at, salt).min(n));
    }
    let sd = (mean * (1.0 - p)).sqrt();
    let z = normal_01(seed, domain, cell, at, salt);
    (mean + sd * z).round().clamp(0.0, nf) as u32
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finalize_state(
    grid: LandscapeGrid,
    species: &[LandscapeSpecies],
    ticks_executed: u64,
    last_tick_at: Tick,
    cell_soil_class: Arc<[u16]>,
    soil_water_m3: Vec<f64>,
    litter_mol_c: Vec<f64>,
    dead_wood_mol_c: Vec<f64>,
    cell_offsets: Vec<u32>,
    cohorts: Vec<LandscapeCohort>,
    bank: SeedlingBank,
) -> CohortLandscapeState {
    let cells = soil_water_m3.len();
    let num_chunks = cells.div_ceil(CHUNK_CELLS);
    let n_species = species.len();

    struct ChunkSummary {
        stems: u64,
        live_c: f64,
        litter_c: f64,
        dead_wood_c: f64,
        water: f64,
        sp_cohorts: Vec<u64>,
        sp_stems: Vec<u64>,
        sp_leaf: Vec<f64>,
        sp_wood: Vec<f64>,
        sp_root: Vec<f64>,
        sp_reserve: Vec<f64>,
        digest: [u8; 32],
    }

    let chunk_summaries: Vec<ChunkSummary> = (0..num_chunks)
        .into_par_iter()
        .map(|chunk_idx| {
            let start = chunk_idx * CHUNK_CELLS;
            let end = (start + CHUNK_CELLS).min(cells);
            let mut stems = 0u64;
            let mut live_c = 0.0f64;
            let mut litter_c = 0.0f64;
            let mut dead_wood_c = 0.0f64;
            let mut water = 0.0f64;
            let mut sp_cohorts = vec![0u64; n_species];
            let mut sp_stems = vec![0u64; n_species];
            let mut sp_leaf = vec![0.0f64; n_species];
            let mut sp_wood = vec![0.0f64; n_species];
            let mut sp_root = vec![0.0f64; n_species];
            let mut sp_reserve = vec![0.0f64; n_species];
            let mut hasher = Sha256::new();
            hasher.update(b"ecosim.cohort_landscape.chunk.v1");
            hasher.update((chunk_idx as u64).to_le_bytes());

            for cell in start..end {
                let w = soil_water_m3[cell];
                let lit = litter_mol_c[cell];
                let dw = dead_wood_mol_c[cell];
                water += w;
                litter_c += lit;
                dead_wood_c += dw;
                hasher.update(w.to_bits().to_le_bytes());
                hasher.update(lit.to_bits().to_le_bytes());
                hasher.update(dw.to_bits().to_le_bytes());
                let c_start = cell_offsets[cell] as usize;
                let c_end = cell_offsets[cell + 1] as usize;
                hasher.update(((c_end - c_start) as u32).to_le_bytes());
                for c in &cohorts[c_start..c_end] {
                    stems += u64::from(c.stems);
                    live_c += c.total_carbon_mol_c();
                    let si = usize::from(c.species);
                    sp_cohorts[si] += 1;
                    sp_stems[si] += u64::from(c.stems);
                    sp_leaf[si] += c.leaf_mol_c;
                    sp_wood[si] += c.wood_mol_c;
                    sp_root[si] += c.root_mol_c;
                    sp_reserve[si] += c.reserve_mol_c;
                    hasher.update(c.species.to_le_bytes());
                    hasher.update(c.age_years.to_le_bytes());
                    hasher.update(c.stems.to_le_bytes());
                    hasher.update(c.leaf_mol_c.to_bits().to_le_bytes());
                    hasher.update(c.wood_mol_c.to_bits().to_le_bytes());
                    hasher.update(c.root_mol_c.to_bits().to_le_bytes());
                    hasher.update(c.reserve_mol_c.to_bits().to_le_bytes());
                }
            }
            ChunkSummary {
                stems,
                live_c,
                litter_c,
                dead_wood_c,
                water,
                sp_cohorts,
                sp_stems,
                sp_leaf,
                sp_wood,
                sp_root,
                sp_reserve,
                digest: hasher.finalize().into(),
            }
        })
        .collect();

    let mut total_stems = 0u64;
    let mut total_live_carbon_mol_c = 0.0f64;
    let mut total_litter_mol_c = 0.0f64;
    let mut total_dead_wood_mol_c = 0.0f64;
    let mut total_soil_water_m3 = 0.0f64;
    let mut species_summaries: Vec<LandscapeSpeciesSummary> = species
        .iter()
        .enumerate()
        .map(|(i, sp)| LandscapeSpeciesSummary {
            species_index: i as u16,
            taxon: sp.taxon.clone(),
            cohorts: 0,
            stems: 0,
            leaf_mol_c: 0.,
            wood_mol_c: 0.,
            root_mol_c: 0.,
            reserve_mol_c: 0.,
        })
        .collect();
    let mut root_hasher = Sha256::new();
    root_hasher.update(b"ecosim.cohort_landscape.root.v1");
    root_hasher.update((cells as u64).to_le_bytes());

    for cs in chunk_summaries {
        total_stems += cs.stems;
        total_live_carbon_mol_c += cs.live_c;
        total_litter_mol_c += cs.litter_c;
        total_dead_wood_mol_c += cs.dead_wood_c;
        total_soil_water_m3 += cs.water;
        root_hasher.update(cs.digest);
        for (i, summary) in species_summaries.iter_mut().enumerate() {
            summary.cohorts += cs.sp_cohorts[i];
            summary.stems += cs.sp_stems[i];
            summary.leaf_mol_c += cs.sp_leaf[i];
            summary.wood_mol_c += cs.sp_wood[i];
            summary.root_mol_c += cs.sp_root[i];
            summary.reserve_mol_c += cs.sp_reserve[i];
        }
    }

    // A seedling bank joins the commitment only where one is declared, so runs without one
    // keep their hashes.
    let mut total_seedlings = 0u64;
    if !bank.seedlings.is_empty() {
        root_hasher.update(b"ecosim.cohort_landscape.seedling_bank.v1");
        for &n in bank.seedlings.iter() {
            root_hasher.update(n.to_le_bytes());
            total_seedlings += u64::from(n);
        }
        for &n in bank.graduated.iter() {
            root_hasher.update(n.to_le_bytes());
        }
    }

    CohortLandscapeState {
        grid,
        ticks_executed,
        last_tick_at,
        total_stems,
        total_seedlings,
        total_live_carbon_mol_c,
        total_litter_mol_c,
        total_dead_wood_mol_c,
        total_soil_water_m3,
        species_summaries,
        cell_state_sha256: format!("{:x}", root_hasher.finalize()),
        cell_soil_class,
        soil_water_m3,
        litter_mol_c,
        dead_wood_mol_c,
        cell_offsets,
        cohorts,
        bank,
    }
}

/// Yearly or multi-year cohort succession process registered on the C1 process interface.
pub(super) struct CohortSuccessionProcess {
    grid: LandscapeGrid,
    step_seconds: i64,
    seed: u64,
    litter_decay_per_year: f64,
    dead_wood_decay_per_year: f64,
    soil_capacities_m3: Vec<f64>,
    soil_fertility: Vec<f64>,
    species: Vec<LandscapeSpecies>,
    binomial_mortality: bool,
    gap_fraction: Option<f64>,
    regeneration: Option<LandscapeRegeneration>,
    cell_elev_m: Vec<f64>,
    mean_elev_m: f64,
    terrain_lapse_rate: f64,
    surface_runoff_fraction: f64,
    runoff_order: Vec<usize>,
    runoff_downslope: Vec<Vec<(usize, f64)>>,
    has_runoff_slope: bool,
}

fn warmth_from_celsius(celsius: f64) -> f64 {
    ((celsius - COLD_LIMIT_C.0) / (COLD_LIMIT_C.1 - COLD_LIMIT_C.0)).clamp(0.0, 1.0)
}

struct RunoffGraph {
    order: Vec<usize>,
    downslope: Vec<Vec<(usize, f64)>>,
    has_slope: bool,
}

fn build_landscape_runoff_graph(grid: &LandscapeGrid, elev: &[f64]) -> RunoffGraph {
    let cols = grid.columns as usize;
    let rows = grid.rows as usize;
    let n = cols * rows;
    let w = grid.width_m.0;
    let diag = w * std::f64::consts::SQRT_2;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| elev[b].total_cmp(&elev[a]).then_with(|| a.cmp(&b)));
    let mut downslope = vec![Vec::new(); n];
    let mut has_slope = false;
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let z = elev[idx];
            let mut sum_slope = 0.0;
            let mut edges = Vec::new();
            for dr in -1_isize..=1 {
                for dc in -1_isize..=1 {
                    if dr == 0 && dc == 0 {
                        continue;
                    }
                    let nr = r as isize + dr;
                    let nc = c as isize + dc;
                    if nr < 0 || nr >= rows as isize || nc < 0 || nc >= cols as isize {
                        continue;
                    }
                    let nb = nr as usize * cols + nc as usize;
                    let dz = z - elev[nb];
                    if dz > 1e-9 {
                        let dist = if dr != 0 && dc != 0 { diag } else { w };
                        let s = dz / dist;
                        sum_slope += s;
                        edges.push((nb, s));
                    }
                }
            }
            if !edges.is_empty() && sum_slope > 0.0 {
                has_slope = true;
                for (_, s) in &mut edges {
                    *s /= sum_slope;
                }
                downslope[idx] = edges;
            }
        }
    }
    RunoffGraph {
        order,
        downslope,
        has_slope,
    }
}

impl CohortSuccessionProcess {
    pub(super) fn from_config(cfg: &CohortLandscapeConfig) -> Self {
        let area = cfg.grid.cell_area_m2();
        let soil_capacities_m3 = cfg
            .soil_classes
            .iter()
            .map(|s| s.capacity_m * area)
            .collect();
        let (
            cell_elev_m,
            mean_elev_m,
            terrain_lapse_rate,
            surface_runoff_fraction,
            runoff_order,
            runoff_downslope,
            has_runoff_slope,
        ) = if let Some(t) = &cfg.terrain {
            let elev = t.cell_elevations(&cfg.grid);
            let mean = if elev.is_empty() {
                0.0
            } else {
                elev.iter().sum::<f64>() / elev.len() as f64
            };
            let graph = if t.surface_runoff_fraction > 0.0 {
                build_landscape_runoff_graph(&cfg.grid, &elev)
            } else {
                RunoffGraph {
                    order: Vec::new(),
                    downslope: Vec::new(),
                    has_slope: false,
                }
            };
            (
                elev,
                mean,
                t.lapse_rate_c_per_km,
                t.surface_runoff_fraction,
                graph.order,
                graph.downslope,
                graph.has_slope,
            )
        } else {
            (Vec::new(), 0.0, 0.0, 0.0, Vec::new(), Vec::new(), false)
        };
        Self {
            grid: cfg.grid,
            step_seconds: cfg.step_seconds,
            seed: cfg.seed,
            litter_decay_per_year: cfg.litter_decay_per_year,
            dead_wood_decay_per_year: cfg.dead_wood_decay_per_year,
            soil_capacities_m3,
            soil_fertility: cfg
                .soil_classes
                .iter()
                .map(|s| s.fertility.unwrap_or(1.0))
                .collect(),
            species: cfg.species.clone(),
            binomial_mortality: cfg.binomial_mortality,
            gap_fraction: cfg.gap_fraction,
            regeneration: cfg.regeneration.as_ref().map(|r| LandscapeRegeneration {
                initial_seedlings: Vec::new(),
                ..r.clone()
            }),
            cell_elev_m,
            mean_elev_m,
            terrain_lapse_rate,
            surface_runoff_fraction,
            runoff_order,
            runoff_downslope,
            has_runoff_slope,
        }
    }

    #[inline]
    fn cell_warmth(&self, part: &PartLight, cell: usize) -> f64 {
        if self.terrain_lapse_rate > 0.0
            && !self.cell_elev_m.is_empty()
            && let Some(c_ref) = part.mean_celsius
        {
            let delta_c =
                self.terrain_lapse_rate * (self.cell_elev_m[cell] - self.mean_elev_m) / 1000.0;
            warmth_from_celsius(c_ref - delta_c)
        } else {
            part.warmth
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_cell_canopy(
        &self,
        cell: usize,
        c_slice: &[LandscapeCohort],
        area: f64,
        fertility: f64,
        part_light: &[PartLight],
        order: &mut Vec<usize>,
        part_potential: &mut Vec<f64>,
        part_demand_m3: &mut [f64],
    ) -> Result<([f64; 2], f64)> {
        let n_c = c_slice.len();
        let n_parts = part_light.len();
        order.clear();
        order.extend(0..n_c);
        // Tallest/largest woody cohorts shade shorter cohorts deterministically.
        order.sort_by(|&a, &b| {
            let ca = &c_slice[a];
            let cb = &c_slice[b];
            let ha = ca.wood_mol_c / f64::from(ca.stems);
            let hb = cb.wood_mol_c / f64::from(cb.stems);
            hb.total_cmp(&ha)
                .then_with(|| ca.species.cmp(&cb.species))
                .then_with(|| ca.age_years.cmp(&cb.age_years))
        });

        part_potential.clear();
        part_potential.resize(n_c * n_parts, 0.0);
        part_demand_m3.fill(0.0);

        let gap = self.gap_fraction.unwrap_or(0.);
        let young = |c: &LandscapeCohort| usize::from(gap > 0. && c.age_years < 10);
        let column_area = [area * (1. - gap), area * gap];
        let young_stems = if gap > 0. {
            c_slice
                .iter()
                .filter(|c| young(c) == 1)
                .map(|c| f64::from(c.stems))
                .sum::<f64>()
        } else {
            0.
        };
        let patch_area = |c: &LandscapeCohort| {
            if young(c) == 1 {
                column_area[1] * f64::from(c.stems) / young_stems
            } else {
                column_area[0]
            }
        };
        let mut column_lai = [0.0f64; 2];

        let stand_wood_mol_c: f64 = c_slice.iter().map(|c| c.wood_mol_c).sum();
        let mature_wood = if gap == 0. {
            stand_wood_mol_c
        } else {
            c_slice
                .iter()
                .filter(|c| young(c) == 0)
                .map(|c| c.wood_mol_c)
                .sum()
        };
        for &idx in order.iter() {
            let c = &c_slice[idx];
            let sp = &self.species[usize::from(c.species)];
            let column = young(c);

            let area = patch_area(c);
            let cum_lai = if column == 1 { 0. } else { column_lai[column] };
            let leaf_area = c.leaf_mol_c * sp.leaf_m2_per_mol_leaf_c;
            let struct_c = c.leaf_mol_c + c.wood_mol_c + c.root_mol_c;
            let max_res = MAX_RESERVE_FRACTION * struct_c;
            let sink_factor = if max_res > 0.0 {
                ((max_res - c.reserve_mol_c)
                    / (0.05 * struct_c).max(if column == 1 { f64::MIN_POSITIVE } else { 1.0 }))
                .clamp(0.0, 1.0)
            } else {
                1.0
            };
            if leaf_area > 0.0 {
                let lai = leaf_area / area;

                for (m, light) in part_light.iter().enumerate() {
                    let warmth = self.cell_warmth(light, cell);
                    if light.ppfd <= 0.0 || warmth <= 0.0 {
                        continue;
                    }
                    let mut gross_sum = 0.0f64;
                    for layer in 0..3 {
                        let depth = cum_lai + lai * (f64::from(layer) + 0.5) / 3.0;
                        let i_layer = light.ppfd * (-sp.light_extinction_k * depth).exp();
                        let n_scale = (-CANOPY_N_DECAY_KN * depth).exp().max(0.05);
                        let leaf = sp.leaf_response.evaluate(i_layer / n_scale)?;
                        gross_sum += leaf.gross_umol_co2_m2_s * n_scale;
                    }
                    let fixed = (gross_sum / 3.0)
                        * leaf_area
                        * light.lit_seconds
                        * 1e-6
                        * warmth
                        * fertility
                        * sink_factor;
                    part_potential[idx * n_parts + m] = fixed;
                    part_demand_m3[m] += fixed * sp.water_m3_per_mol_gross_c;
                }
                column_lai[column] += lai;
            }
        }
        Ok((column_lai, mature_wood))
    }

    /// For each month-long part of the window: mean open PPFD while the sun is up on the
    /// part's middle day, the lit share of that day, and the cold-season factor from the
    /// mean air temperature of the same day. Weather without air temperature is not limited.
    fn light_by_part(
        garden: &Garden,
        start: Tick,
        end: Tick,
        parts: usize,
    ) -> Result<Vec<PartLight>> {
        let span = end.0 - start.0;
        (0..parts as i64)
            .map(|i| {
                let centre = start.0 + (span * (2 * i + 1)) / (2 * parts as i64);
                let mut sum = 0.0;
                let mut lit = 0u32;
                let mut kelvin = 0.0;
                let mut readings = 0u32;
                for hour in 0..24 {
                    let t = (centre - 43200 + hour * 3600 + 1800).clamp(start.0, end.0 - 1);
                    let conditions = garden.conditions(Tick(t))?;
                    let ppfd = conditions.open_ppfd();
                    if ppfd > 0.0 {
                        sum += ppfd;
                        lit += 1;
                    }
                    if let Some(k) = conditions.weather_interval().air.and_then(|a| a.dry_bulb_k) {
                        kelvin += k;
                        readings += 1;
                    }
                }
                let (mean_celsius, warmth) = if readings == 0 {
                    (None, 1.0)
                } else {
                    let celsius = kelvin / f64::from(readings) - 273.15;
                    (Some(celsius), warmth_from_celsius(celsius))
                };
                Ok(PartLight {
                    ppfd: if lit == 0 { 0.0 } else { sum / f64::from(lit) },
                    lit_seconds: f64::from(lit) / 24.0 * (span as f64 / parts as f64),
                    warmth,
                    mean_celsius,
                })
            })
            .collect()
    }

    /// Rain volume per cell for each month-long part of the window.
    ///
    /// Filling the soil store once a year would spill almost a whole year of rain as
    /// drainage and leave one store of water for a year of transpiration.
    fn rain_by_part(
        garden: &Garden,
        start: Tick,
        end: Tick,
        cell_area_m2: f64,
    ) -> Result<Vec<f64>> {
        let span = end.0 - start.0;
        let parts = ((span as f64 / SECONDS_PER_YEAR as f64) * 12.0)
            .round()
            .max(1.0) as i64;
        (0..parts)
            .map(|i| {
                let a = Tick(start.0 + span * i / parts);
                let b = Tick(start.0 + span * (i + 1) / parts);
                Ok(garden.interval_rain(a, b)? * cell_area_m2)
            })
            .collect()
    }
}

struct PartLight {
    ppfd: f64,
    lit_seconds: f64,
    warmth: f64,
    mean_celsius: Option<f64>,
}

struct SeedPacket {
    dest_cell: u32,
    species: u16,
    seeds: u32,
    carbon_mol_c: f64,
}

struct ChunkStepResult {
    soil_water_m3: Vec<f64>,
    litter_mol_c: Vec<f64>,
    dead_wood_mol_c: Vec<f64>,
    floor_light_frac: Vec<f64>,
    moisture: Vec<f64>,
    cohort_counts: Vec<u32>,
    cohorts: Vec<LandscapeCohort>,
    seeds: Vec<SeedPacket>,
    rain_m3: f64,
    drainage_m3: f64,
    transpiration_m3: f64,
    assimilation_mol_c: f64,
    respiration_mol_c: f64,
    deaths: u64,
}

impl process::Process for CohortSuccessionProcess {
    fn id(&self) -> &'static str {
        COHORT_PRODUCTION_MODEL
    }

    fn phase(&self) -> process::ProcessPhase {
        process::ProcessPhase::BiogeochemistryAndLandscape
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> process::ProcessClock {
        process::ProcessClock::Interval {
            seconds: self.step_seconds,
        }
    }

    fn reads(&self) -> &'static [process::StateField] {
        &[
            process::StateField::Site,
            process::StateField::Weather,
            process::StateField::CohortLandscape,
        ]
    }

    fn declares_state(&self) -> &'static [process::StateField] {
        &[
            process::StateField::CohortLandscape,
            process::StateField::Demography,
            process::StateField::Budget,
        ]
    }

    fn conserves(&self) -> &'static [process::ConservedQuantity] {
        &[
            process::ConservedQuantity::Carbon,
            process::ConservedQuantity::Water,
            process::ConservedQuantity::Stems,
            process::ConservedQuantity::Seeds,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        let mut hashes = BTreeMap::from([(
            COHORT_PRODUCTION_MODEL,
            checksum(include_bytes!("cohort_landscape.rs")),
        )]);
        if self.regeneration.is_some() {
            hashes.insert(
                REGENERATION_BANK_MODEL,
                checksum(include_bytes!("cohort_landscape.rs")),
            );
        }
        hashes
    }

    fn step(&self, ctx: &mut process::ProcessContext<'_>, state: &mut State) -> Result<()> {
        let Some(prev) = state.cohort_landscape.as_ref() else {
            return Ok(());
        };
        let window = ctx.window();
        let dt_s = window.elapsed_seconds as f64;
        let dt_years = dt_s / SECONDS_PER_YEAR as f64;
        let age_increment = dt_years.round().max(1.0) as u16;
        let window_start = Tick((ctx.step_end().0 - window.elapsed_seconds).max(ctx.origin().0));
        let garden = ctx.garden()?;
        let area = self.grid.cell_area_m2();
        let rain_parts = Self::rain_by_part(garden, window_start, ctx.step_end(), area)?;
        let rain_per_cell: f64 = rain_parts.iter().sum();
        let part_light =
            Self::light_by_part(garden, window_start, ctx.step_end(), rain_parts.len())?;
        let n_parts = rain_parts.len();
        let cols = self.grid.columns as i64;
        let rows = self.grid.rows as i64;
        let cells = prev.soil_water_m3.len();
        let num_chunks = cells.div_ceil(CHUNK_CELLS);
        let litter_decay_frac = 1.0 - (-self.litter_decay_per_year * dt_years).exp();
        let dead_wood_decay_frac = 1.0 - (-self.dead_wood_decay_per_year * dt_years).exp();
        let at = ctx.step_end();

        let use_routed_hydrology = self.has_runoff_slope && self.surface_runoff_fraction > 0.0;

        // When sloped watershed topography is active, run an exact water-conserving Quinn (1991)
        // multi-direction downslope hydrology pass before final cohort integration.
        struct CellCanopyEval {
            potential: Vec<f64>,
            column_lai: [f64; 2],
            mature_wood: f64,
        }
        struct ChunkPreEval {
            demands: Vec<f64>,
            evals: Vec<CellCanopyEval>,
        }
        struct RoutedHydrology {
            met_ratios: Vec<f64>,
            end_water: Vec<f64>,
            eff_water_ratios: Vec<f64>,
            chunk_evals: Vec<Vec<CellCanopyEval>>,
            drainage_m3: f64,
            transpiration_m3: f64,
        }
        let routed_hydrology: Option<RoutedHydrology> = if use_routed_hydrology {
            let chunk_pre: Result<Vec<ChunkPreEval>> = (0..num_chunks)
                .into_par_iter()
                .map(|chunk_idx| {
                    let start = chunk_idx * CHUNK_CELLS;
                    let end = (start + CHUNK_CELLS).min(cells);
                    let len = end - start;
                    let mut demands = vec![0.0f64; len * n_parts];
                    let mut evals = Vec::with_capacity(len);
                    let mut order = Vec::with_capacity(MAX_COHORTS_PER_CELL);
                    for (local_i, cell) in (start..end).enumerate() {
                        let fertility =
                            self.soil_fertility[usize::from(prev.cell_soil_class[cell])];
                        let c_slice = prev.cell_cohorts(cell);
                        let mut potential = Vec::new();
                        let (column_lai, mature_wood) = self.evaluate_cell_canopy(
                            cell,
                            c_slice,
                            area,
                            fertility,
                            &part_light,
                            &mut order,
                            &mut potential,
                            &mut demands[local_i * n_parts..(local_i + 1) * n_parts],
                        )?;
                        evals.push(CellCanopyEval {
                            potential,
                            column_lai,
                            mature_wood,
                        });
                    }
                    Ok(ChunkPreEval { demands, evals })
                })
                .collect();
            let chunk_pre = chunk_pre?;
            let mut all_demands = Vec::with_capacity(cells * n_parts);
            let mut chunk_evals = Vec::with_capacity(num_chunks);
            for pre in chunk_pre {
                all_demands.extend(pre.demands);
                chunk_evals.push(pre.evals);
            }

            let mut end_water = prev.soil_water_m3.clone();
            let mut met_ratios = vec![0.0f64; cells * n_parts];
            let mut granted_total = vec![0.0f64; cells];
            let mut demand_total = vec![0.0f64; cells];
            let mut runon = vec![0.0f64; cells];
            let mut routed_drainage = 0.0f64;
            let mut routed_transpiration = 0.0f64;
            let runoff_frac = self.surface_runoff_fraction;

            for (m, &rain) in rain_parts.iter().enumerate() {
                runon.fill(0.0);
                for &cell in &self.runoff_order {
                    let cap = self.soil_capacities_m3[usize::from(prev.cell_soil_class[cell])];
                    let inflow = rain + runon[cell];
                    let retained = inflow.min((cap - end_water[cell]).max(0.0));
                    end_water[cell] += retained;
                    let excess = inflow - retained;
                    if excess > 0.0 {
                        let neighbors = &self.runoff_downslope[cell];
                        if !neighbors.is_empty() {
                            let routed = excess * runoff_frac;
                            routed_drainage += excess - routed;
                            for &(nb, weight) in neighbors {
                                runon[nb] += routed * weight;
                            }
                        } else {
                            routed_drainage += excess;
                        }
                    }
                    let wanted = all_demands[cell * n_parts + m];
                    let grant = end_water[cell].min(wanted);
                    end_water[cell] -= grant;
                    routed_transpiration += grant;
                    granted_total[cell] += grant;
                    demand_total[cell] += wanted;
                    met_ratios[cell * n_parts + m] = if wanted > 0.0 {
                        (grant / wanted).min(1.0)
                    } else {
                        0.0
                    };
                }
            }
            let eff_water_ratios: Vec<f64> = (0..cells)
                .map(|c| {
                    if demand_total[c] > 0.0 {
                        (granted_total[c] / demand_total[c]).min(1.0)
                    } else {
                        0.0
                    }
                })
                .collect();
            Some(RoutedHydrology {
                met_ratios,
                end_water,
                eff_water_ratios,
                chunk_evals,
                drainage_m3: routed_drainage,
                transpiration_m3: routed_transpiration,
            })
        } else {
            None
        };

        // Phase 1: parallel per-chunk cell integration (100% independent of thread count).
        let chunk_results: Result<Vec<ChunkStepResult>> = (0..num_chunks)
            .into_par_iter()
            .map(|chunk_idx| {
                let start = chunk_idx * CHUNK_CELLS;
                let end = (start + CHUNK_CELLS).min(cells);
                let len = end - start;
                let mut soil_water = Vec::with_capacity(len);
                let mut litter_vec = Vec::with_capacity(len);
                let mut dead_wood_vec = Vec::with_capacity(len);
                let mut floor_light = Vec::with_capacity(len);
                let mut moisture = Vec::with_capacity(len);
                let mut cohort_counts = Vec::with_capacity(len);
                let prev_cohorts_in_chunk =
                    prev.cell_offsets[end] as usize - prev.cell_offsets[start] as usize;
                let mut out_cohorts = Vec::with_capacity(prev_cohorts_in_chunk);
                let mut out_seeds = Vec::new();

                let mut chunk_rain = 0.0f64;
                let mut chunk_drainage = 0.0f64;
                let mut chunk_transpiration = 0.0f64;
                let mut chunk_assimilation = 0.0f64;
                let mut chunk_respiration = 0.0f64;
                let mut chunk_deaths = 0u64;

                // Reused scratch buffers per thread chunk (zero allocations per cell).
                let mut order: Vec<usize> = Vec::with_capacity(MAX_COHORTS_PER_CELL);
                // Potential fixation of each cohort in each part of the window.
                let mut part_potential: Vec<f64> = Vec::new();
                let mut part_demand_m3: Vec<f64> = vec![0.0; n_parts];
                let gap = self.gap_fraction.unwrap_or(0.);

                for (local_i, cell) in (start..end).enumerate() {
                    let cap = self.soil_capacities_m3[usize::from(prev.cell_soil_class[cell])];
                    let fertility = self.soil_fertility[usize::from(prev.cell_soil_class[cell])];
                    let mut water = prev.soil_water_m3[cell];
                    chunk_rain += rain_per_cell;

                    let mut litter = prev.litter_mol_c[cell];
                    let mut dead_wood = prev.dead_wood_mol_c[cell];

                    let c_slice = prev.cell_cohorts(cell);
                    let n_c = c_slice.len();
                    let young = |c: &LandscapeCohort| usize::from(gap > 0. && c.age_years < 10);
                    let column_area = [area * (1. - gap), area * gap];
                    let young_stems = if gap > 0. {
                        c_slice
                            .iter()
                            .filter(|c| young(c) == 1)
                            .map(|c| f64::from(c.stems))
                            .sum::<f64>()
                    } else {
                        0.
                    };
                    let patch_area = |c: &LandscapeCohort| {
                        if young(c) == 1 {
                            column_area[1] * f64::from(c.stems) / young_stems
                        } else {
                            column_area[0]
                        }
                    };

                    let (column_lai, mature_wood, total_demand, eff_water_ratio) =
                        if let Some(rh) = &routed_hydrology {
                            let eval = &rh.chunk_evals[chunk_idx][local_i];
                            part_potential.clear();
                            part_potential.extend_from_slice(&eval.potential);
                            let col_lai = eval.column_lai;
                            let mat_wood = eval.mature_wood;
                            let mut any_demand = false;
                            for m in 0..n_parts {
                                let met = rh.met_ratios[cell * n_parts + m];
                                if met > 0.0 {
                                    any_demand = true;
                                }
                                for idx in 0..n_c {
                                    part_potential[idx * n_parts + m] *= met;
                                }
                            }
                            water = rh.end_water[cell];
                            let eff = rh.eff_water_ratios[cell];
                            (
                                col_lai,
                                mat_wood,
                                if any_demand || eff > 0.0 { 1.0 } else { 0.0 },
                                eff,
                            )
                        } else {
                            let (col_lai, mat_wood) = self.evaluate_cell_canopy(
                                cell,
                                c_slice,
                                area,
                                fertility,
                                &part_light,
                                &mut order,
                                &mut part_potential,
                                &mut part_demand_m3,
                            )?;
                            // Rain arrives and is used part by part through the window.
                            let mut granted = 0.0f64;
                            for (m, &rain) in rain_parts.iter().enumerate() {
                                let retained = rain.min((cap - water).max(0.0));
                                water += retained;
                                chunk_drainage += rain - retained;
                                let wanted = part_demand_m3[m];
                                let grant = water.min(wanted);
                                water -= grant;
                                granted += grant;
                                // The part's fixation is cut by the share of its demand not met.
                                let met = if wanted > 0.0 {
                                    (grant / wanted).min(1.0)
                                } else {
                                    0.0
                                };
                                for idx in 0..n_c {
                                    part_potential[idx * n_parts + m] *= met;
                                }
                            }
                            chunk_transpiration += granted;
                            let tot_d: f64 = part_demand_m3.iter().sum();
                            let eff = if tot_d > 0.0 {
                                (granted / tot_d).min(1.0)
                            } else {
                                0.0
                            };
                            (col_lai, mat_wood, tot_d, eff)
                        };

                    let col = (cell as i64) % cols;
                    let row = (cell as i64) / cols;
                    let mut surviving = 0u32;

                    for (idx, orig) in c_slice.iter().enumerate() {
                        let sp = &self.species[usize::from(orig.species)];
                        let mut c = *orig;
                        let column = young(orig);
                        let area = patch_area(orig);
                        let lai = if column == 1 {
                            c.leaf_mol_c * sp.leaf_m2_per_mol_leaf_c / area
                        } else {
                            column_lai[column]
                        };
                        let lai_room = (MAX_STAND_LAI - lai).max(0.);
                        let room_share = if column == 1 {
                            1.
                        } else {
                            c.wood_mol_c / mature_wood.max(1.0)
                        };
                        let gross: f64 = part_potential[idx * n_parts..(idx + 1) * n_parts]
                            .iter()
                            .sum();
                        c.reserve_mol_c += gross;
                        chunk_assimilation += gross;

                        let maint_demand = (1.0 - CARBON_USE_EFFICIENCY) * gross;
                        let paid_maint = maint_demand.min(c.reserve_mol_c);
                        c.reserve_mol_c -= paid_maint;
                        chunk_respiration += paid_maint;
                        let mut starved = maint_demand > paid_maint + 1e-12;

                        // Mobilize net surplus plus non-structural reserves above buffer.
                        let struct_c = c.leaf_mol_c + c.wood_mol_c + c.root_mol_c;
                        let net_surplus = (gross - paid_maint).max(0.0);
                        let reserve_surplus =
                            (c.reserve_mol_c - RESERVE_BUFFER_FRACTION * struct_c).max(0.0);
                        let growth_budget = (net_surplus * sp.growth_fraction)
                            .max(reserve_surplus)
                            .min(c.reserve_mol_c);
                        let built_cap = growth_budget;

                        // Allometric leaf and root targets keep foliage within stand LAI bounds.
                        let shed_frac = 1.0 - (-sp.leaf_turnover_per_year * dt_years).exp();
                        // Coarse roots follow wood; fine roots are built and shed within the step
                        // in lockstep with leaves.
                        let target_root = 0.22 * c.wood_mol_c;
                        let root_need = (target_root - c.root_mol_c).max(0.0);
                        let kept = (1.0 - shed_frac).max(0.05);
                        // Replace the leaves that turnover takes, with their fine roots.
                        // Then let leaf carbon follow wood:
                        // closing leaf = opening leaf * (closing wood / opening wood)^0.7,
                        // within the cohort's share of the room under the stand ceiling.
                        let replace = c.leaf_mol_c / kept - c.leaf_mol_c;
                        let turnover = replace * (1.0 + FINE_ROOT_PER_LEAF);
                        let paid = turnover.min(built_cap);
                        starved |= paid < turnover - 1e-12;
                        let replaced = paid / (1.0 + FINE_ROOT_PER_LEAF);
                        let fine_root = paid - replaced;
                        let rest = built_cap - paid;
                        let root_add = (rest * sp.root_allocation).min(root_need);
                        let wood_first = rest - root_add;
                        let room = (lai_room * area / sp.leaf_m2_per_mol_leaf_c) * room_share;
                        let expansion = if c.wood_mol_c > 0.0 {
                            (c.leaf_mol_c
                                * ((1.0 + wood_first / c.wood_mol_c).powf(LEAF_ON_WOOD_EXPONENT)
                                    - 1.0))
                                .min(room)
                        } else {
                            0.0
                        };
                        let leaf_add = replaced + (expansion / kept).min(wood_first);
                        let wood_add = (built_cap - leaf_add - root_add - fine_root).max(0.0);
                        litter += fine_root;

                        let built_total = leaf_add + root_add + wood_add + fine_root;
                        let growth_spent = built_total.min(growth_budget);
                        c.reserve_mol_c -= growth_spent;
                        c.leaf_mol_c += leaf_add;
                        c.root_mol_c += root_add;
                        c.wood_mol_c += wood_add;

                        // Annual leaf turnover (internal carbon transfer).
                        let shed_c = c.leaf_mol_c * shed_frac;
                        c.leaf_mol_c -= shed_c;
                        litter += shed_c;

                        // Aging & mortality (deterministic keyed draw).
                        c.age_years = c.age_years.saturating_add(age_increment);
                        let p_surv = if c.age_years >= sp.max_age_years {
                            0.0
                        } else {
                            let age_ratio = f64::from(c.age_years) / f64::from(sp.max_age_years);
                            let senescence = if age_ratio > 0.8 {
                                (age_ratio - 0.8) / 0.2 * 0.25
                            } else {
                                0.0
                            };
                            let stress = if starved {
                                0.12 * (1.0 - 0.65 * sp.shade_tolerance)
                            } else {
                                0.0
                            };
                            let annual_mort =
                                (sp.annual_background_mortality + senescence + stress)
                                    .clamp(0.0, 1.0);
                            (1.0 - annual_mort).powf(dt_years)
                        };
                        let p_mort = (1.0 - p_surv).clamp(0.0, 1.0);
                        let died = if self.binomial_mortality {
                            binomial_draw(
                                c.stems,
                                p_mort,
                                self.seed,
                                "cohort-landscape/mortality",
                                CellId(cell as u32),
                                at,
                                idx as u64,
                            )
                        } else {
                            let expected_deaths = f64::from(c.stems) * p_mort;
                            let draw_word = crate::random_word(
                                self.seed,
                                "cohort-landscape/mortality",
                                CellId(cell as u32),
                                at,
                                idx as u64,
                            );
                            ((expected_deaths.floor() as u32)
                                + u32::from(unit_f64(draw_word) < expected_deaths.fract()))
                            .min(c.stems)
                        };
                        if died > 0 {
                            let frac = f64::from(died) / f64::from(c.stems);
                            let dead_leaf = c.leaf_mol_c * frac;
                            let dead_res = c.reserve_mol_c * frac;
                            let dead_w = c.wood_mol_c * frac;
                            let dead_r = c.root_mol_c * frac;
                            litter += dead_leaf + dead_res;
                            dead_wood += dead_w + dead_r;
                            c.leaf_mol_c -= dead_leaf;
                            c.reserve_mol_c -= dead_res;
                            c.wood_mol_c -= dead_w;
                            c.root_mol_c -= dead_r;
                            c.stems -= died;
                            chunk_deaths += u64::from(died);
                        }

                        if c.stems == 0 {
                            // Transfer any floating-point dust to litter so zero carbon is lost.
                            litter += c.total_carbon_mol_c();
                            continue;
                        }

                        // Mature seed production & deterministic dispersal packet.
                        if c.age_years >= sp.maturity_age_years
                            && sp.max_recruits_per_cell > 0
                            && c.reserve_mol_c >= 2.0 * sp.seed_mol_c
                        {
                            let n_seeds = ((c.reserve_mol_c * 0.05) / sp.seed_mol_c)
                                .floor()
                                .min(f64::from(sp.max_recruits_per_cell))
                                as u32;
                            if n_seeds > 0 {
                                let seed_c = f64::from(n_seeds) * sp.seed_mol_c;
                                c.reserve_mol_c -= seed_c;
                                let r = i64::from(sp.dispersal_radius_cells);
                                let dest_cell = if r == 0 {
                                    cell as u32
                                } else {
                                    let span = 2 * r + 1;
                                    let w_dx = crate::random_word(
                                        self.seed,
                                        "cohort-landscape/dispersal-x",
                                        CellId(cell as u32),
                                        at,
                                        idx as u64,
                                    );
                                    let w_dy = crate::random_word(
                                        self.seed,
                                        "cohort-landscape/dispersal-y",
                                        CellId(cell as u32),
                                        at,
                                        idx as u64,
                                    );
                                    let dx = (w_dx % (span as u64)) as i64 - r;
                                    let dy = (w_dy % (span as u64)) as i64 - r;
                                    let nx = (col + dx).clamp(0, cols - 1);
                                    let ny = (row + dy).clamp(0, rows - 1);
                                    (ny * cols + nx) as u32
                                };
                                out_seeds.push(SeedPacket {
                                    dest_cell,
                                    species: c.species,
                                    seeds: n_seeds,
                                    carbon_mol_c: seed_c,
                                });
                            }
                        }

                        out_cohorts.push(c);
                        surviving += 1;
                    }

                    // First-order litter and dead-wood decay -> respired carbon.
                    let dec_lit = litter * litter_decay_frac;
                    litter -= dec_lit;
                    let dec_dw = dead_wood * dead_wood_decay_frac;
                    dead_wood -= dec_dw;
                    chunk_respiration += dec_lit + dec_dw;

                    // Recompute post-step canopy LAI for establishment light check.
                    let post_start = out_cohorts.len() - surviving as usize;
                    let post_lai: f64 = out_cohorts[post_start..]
                        .iter()
                        .map(|c| {
                            c.leaf_mol_c
                                * self.species[usize::from(c.species)].leaf_m2_per_mol_leaf_c
                                / area
                        })
                        .sum();
                    floor_light.push((-0.5 * post_lai).exp());
                    // Share of the stand's water demand that was met; on bare ground, how
                    // full the soil is.
                    moisture.push(if total_demand > 0.0 {
                        eff_water_ratio
                    } else {
                        (water / cap).clamp(0.0, 1.0)
                    });
                    soil_water.push(water);
                    litter_vec.push(litter);
                    dead_wood_vec.push(dead_wood);
                    cohort_counts.push(surviving);
                }

                Ok(ChunkStepResult {
                    soil_water_m3: soil_water,
                    litter_mol_c: litter_vec,
                    dead_wood_mol_c: dead_wood_vec,
                    floor_light_frac: floor_light,
                    moisture,
                    cohort_counts,
                    cohorts: out_cohorts,
                    seeds: out_seeds,
                    rain_m3: chunk_rain,
                    drainage_m3: chunk_drainage,
                    transpiration_m3: chunk_transpiration,
                    assimilation_mol_c: chunk_assimilation,
                    respiration_mol_c: chunk_respiration,
                    deaths: chunk_deaths,
                })
            })
            .collect();

        let chunk_results = chunk_results?;
        if ctx.is_cancelled() {
            return Err(Error::Cancelled);
        }

        // Phase 2: deterministic merge in canonical cell order + seed establishment.
        let mut soil_water_m3 = Vec::with_capacity(cells);
        let mut litter_mol_c = Vec::with_capacity(cells);
        let mut dead_wood_mol_c = Vec::with_capacity(cells);
        let mut floor_light_frac = Vec::with_capacity(cells);
        let mut moisture = Vec::with_capacity(cells);
        let mut base_offsets = Vec::with_capacity(cells + 1);
        let total_surviving: usize = chunk_results.iter().map(|c| c.cohorts.len()).sum();
        let mut base_cohorts = Vec::with_capacity(total_surviving);
        let total_seed_packets: usize = chunk_results.iter().map(|c| c.seeds.len()).sum();
        let mut all_seeds = Vec::with_capacity(total_seed_packets);

        let mut total_rain = 0.0f64;
        let mut total_drainage = routed_hydrology.as_ref().map_or(0.0, |rh| rh.drainage_m3);
        let mut total_transpiration = routed_hydrology
            .as_ref()
            .map_or(0.0, |rh| rh.transpiration_m3);
        let mut total_assimilation = 0.0f64;
        let mut total_respiration = 0.0f64;
        let mut total_deaths = 0u64;

        base_offsets.push(0u32);
        let mut running = 0u32;
        for chunk in chunk_results {
            total_rain += chunk.rain_m3;
            total_drainage += chunk.drainage_m3;
            total_transpiration += chunk.transpiration_m3;
            total_assimilation += chunk.assimilation_mol_c;
            total_respiration += chunk.respiration_mol_c;
            total_deaths += chunk.deaths;
            soil_water_m3.extend(chunk.soil_water_m3);
            litter_mol_c.extend(chunk.litter_mol_c);
            dead_wood_mol_c.extend(chunk.dead_wood_mol_c);
            floor_light_frac.extend(chunk.floor_light_frac);
            moisture.extend(chunk.moisture);
            for count in chunk.cohort_counts {
                running += count;
                base_offsets.push(running);
            }
            base_cohorts.extend(chunk.cohorts);
            all_seeds.extend(chunk.seeds);
        }

        // Sort incoming seed packets deterministically by (dest_cell, species).
        all_seeds.sort_unstable_by_key(|p| (p.dest_cell, p.species));

        let mut total_produced = 0u64;
        let mut total_recruits = 0u64;
        let mut total_established = 0u64;
        let mut total_failed = 0u64;

        let mut bank = prev.bank.clone();
        let (final_offsets, final_cohorts) = if let Some(regen) = &self.regeneration {
            // Seedling bank: seedlings establish where seed arrives, die, and graduate into
            // cohorts at the tally size. Seed carbon goes to litter.
            let n_sp = self.species.len();
            let mut seedlings = bank.seedlings.as_ref().clone();
            let mut graduated = bank.graduated.as_ref().clone();
            let base_warm = if part_light.is_empty() {
                1.0
            } else {
                part_light.iter().map(|p| p.warmth).sum::<f64>() / part_light.len() as f64
            };
            let use_cell_lapse = self.terrain_lapse_rate > 0.0 && !self.cell_elev_m.is_empty();
            let over = |annual: f64| 1.0 - (1.0 - annual.clamp(0.0, 1.0)).powf(dt_years);
            let area_ha = area / 10_000.0;
            let mut new_offsets = Vec::with_capacity(cells + 1);
            let mut new_cohorts = Vec::with_capacity(base_cohorts.len() + cells.min(1024));
            new_offsets.push(0u32);
            let mut seed_cursor = 0usize;
            let mut arrived = vec![false; n_sp];
            for cell in 0..cells {
                let warm = if use_cell_lapse && !part_light.is_empty() {
                    part_light
                        .iter()
                        .map(|p| self.cell_warmth(p, cell))
                        .sum::<f64>()
                        / part_light.len() as f64
                } else {
                    base_warm
                };
                let c_start = base_offsets[cell] as usize;
                let c_end = base_offsets[cell + 1] as usize;
                let cell_start_out = new_cohorts.len();
                new_cohorts.extend_from_slice(&base_cohorts[c_start..c_end]);
                arrived.fill(false);
                while seed_cursor < all_seeds.len()
                    && all_seeds[seed_cursor].dest_cell as usize == cell
                {
                    let packet = &all_seeds[seed_cursor];
                    arrived[usize::from(packet.species)] = true;
                    litter_mol_c[cell] += packet.carbon_mol_c;
                    seed_cursor += 1;
                }
                let light = floor_light_frac[cell].clamp(0.0, 1.0);
                let id = CellId(cell as u32);
                for (si, (sp, rs)) in self.species.iter().zip(&regen.species).enumerate() {
                    let slot = cell * n_sp + si;
                    let salt = si as u64;
                    let gate = light.powf(regen.light_exponent * (1.0 - sp.shade_tolerance));
                    let mut n = seedlings[slot];
                    let died = binomial_draw(
                        n,
                        over(rs.annual_seedling_mortality),
                        self.seed,
                        "regeneration-bank/deaths",
                        id,
                        at,
                        salt,
                    );
                    n -= died;
                    total_deaths += u64::from(died);
                    let leaving = binomial_draw(
                        n,
                        over(rs.annual_graduation * regen.graduation_scale * gate * warm),
                        self.seed,
                        "regeneration-bank/graduates",
                        id,
                        at,
                        salt,
                    );
                    if leaving > 0 {
                        // The species' youngest cohort takes them while it is young; else a
                        // new cohort, or the youngest again when the cell is full.
                        let cell_now = &mut new_cohorts[cell_start_out..];
                        let youngest = cell_now
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| usize::from(c.species) == si)
                            .min_by_key(|(_, c)| c.age_years)
                            .map(|(i, c)| (i, c.age_years));
                        let full = cell_now.len() >= MAX_COHORTS_PER_CELL;
                        let target = match youngest {
                            Some((i, age)) if age < RECRUIT_COHORT_BIN_YEARS || full => Some(i),
                            _ => None,
                        };
                        if target.is_some() || !full {
                            let carbon = f64::from(leaving) * rs.recruit_mol_c;
                            let [wood, leaf, root, _] = RECRUIT_POOL_SHARES.map(|s| s * carbon);
                            let reserve = carbon - wood - leaf - root;
                            match target {
                                Some(i) => {
                                    let c = &mut cell_now[i];
                                    c.stems += leaving;
                                    c.wood_mol_c += wood;
                                    c.leaf_mol_c += leaf;
                                    c.root_mol_c += root;
                                    c.reserve_mol_c += reserve;
                                }
                                None => new_cohorts.push(LandscapeCohort {
                                    species: si as u16,
                                    age_years: 0,
                                    stems: leaving,
                                    leaf_mol_c: leaf,
                                    wood_mol_c: wood,
                                    root_mol_c: root,
                                    reserve_mol_c: reserve,
                                }),
                            }
                            // The stem fixed this carbon as a seedling; the ledger books it
                            // in the year it reaches the tally size.
                            total_assimilation += carbon;
                            n -= leaving;
                            graduated[slot] = graduated[slot].saturating_add(leaving);
                        }
                    }
                    if arrived[si] {
                        let expected = rs.seedlings_per_ha_year
                            * area_ha
                            * dt_years
                            * gate
                            * warm
                            * moisture[cell];
                        let entered = poisson_draw(
                            expected,
                            self.seed,
                            "regeneration-bank/establishment",
                            id,
                            at,
                            salt,
                        );
                        n = n.saturating_add(entered);
                        // In the ledgers a seedling is a stem from the day it enters, and
                        // the seed it came from is the only seed counted: seed that fails
                        // is carbon in the litter, not a number.
                        let entered = u64::from(entered);
                        total_recruits += entered;
                        total_produced += entered;
                        total_established += entered;
                    }
                    seedlings[slot] = n;
                }
                new_offsets.push(new_cohorts.len() as u32);
            }
            bank = SeedlingBank {
                seedlings: Arc::new(seedlings),
                graduated: Arc::new(graduated),
            };
            (new_offsets, new_cohorts)
        } else if all_seeds.is_empty() {
            (base_offsets, base_cohorts)
        } else {
            let mut new_offsets = Vec::with_capacity(cells + 1);
            let mut new_cohorts =
                Vec::with_capacity(base_cohorts.len() + all_seeds.len().min(cells));
            new_offsets.push(0u32);
            let mut seed_cursor = 0usize;
            for cell in 0..cells {
                let c_start = base_offsets[cell] as usize;
                let c_end = base_offsets[cell + 1] as usize;
                let cell_start_out = new_cohorts.len();
                new_cohorts.extend_from_slice(&base_cohorts[c_start..c_end]);

                let light = floor_light_frac[cell];
                while seed_cursor < all_seeds.len()
                    && all_seeds[seed_cursor].dest_cell as usize == cell
                {
                    let sp_idx = all_seeds[seed_cursor].species;
                    let mut sum_seeds = 0u64;
                    let mut sum_c = 0.0f64;
                    while seed_cursor < all_seeds.len()
                        && all_seeds[seed_cursor].dest_cell as usize == cell
                        && all_seeds[seed_cursor].species == sp_idx
                    {
                        sum_seeds += u64::from(all_seeds[seed_cursor].seeds);
                        sum_c += all_seeds[seed_cursor].carbon_mol_c;
                        seed_cursor += 1;
                    }
                    total_produced += sum_seeds;
                    let sp = &self.species[usize::from(sp_idx)];
                    // Shade-tolerant species establish in closed-canopy understory light (~2–10% full sun).
                    let min_light = (1.0 - sp.shade_tolerance).powi(2);

                    // In a hectare the cell mean can be dark while some seed
                    // lands in a gap. Only incoming seed can use these sites.
                    let eligible = if light >= min_light {
                        sum_seeds
                    } else if let Some(f) = self.gap_fraction {
                        u64::from(binomial_draw(
                            sum_seeds.min(u64::from(u32::MAX)) as u32,
                            f,
                            self.seed,
                            "cohort-landscape/gap",
                            CellId(cell as u32),
                            at,
                            u64::from(sp_idx),
                        ))
                    } else {
                        0
                    };
                    let gaps = self.gap_fraction.unwrap_or_default() > 0.;
                    let young = gaps
                        && new_cohorts[cell_start_out..]
                            .iter()
                            .any(|c| c.species == sp_idx && c.age_years < 10);
                    if gaps
                        && !young
                        && eligible > 0
                        && sp.max_recruits_per_cell > 0
                        && new_cohorts.len() - cell_start_out == MAX_COHORTS_PER_CELL
                    {
                        make_gap_slot(&mut new_cohorts, cell_start_out);
                    }
                    let can_establish = eligible > 0
                        && !young
                        && sp.max_recruits_per_cell > 0
                        && new_cohorts.len() - cell_start_out < MAX_COHORTS_PER_CELL;
                    if can_establish {
                        let estab = eligible.min(u64::from(sp.max_recruits_per_cell)) as u32;
                        let failed = sum_seeds - u64::from(estab);
                        let estab_frac = f64::from(estab) / sum_seeds as f64;
                        let estab_c = sum_c * estab_frac;
                        let fail_c = sum_c - estab_c;
                        litter_mol_c[cell] += fail_c;
                        total_recruits += u64::from(estab);
                        total_established += u64::from(estab);
                        total_failed += failed;
                        let quarter = estab_c * 0.25;
                        new_cohorts.push(LandscapeCohort {
                            species: sp_idx,
                            age_years: 0,
                            stems: estab,
                            leaf_mol_c: quarter,
                            wood_mol_c: quarter,
                            root_mol_c: quarter,
                            reserve_mol_c: estab_c - 3.0 * quarter,
                        });
                    } else {
                        litter_mol_c[cell] += sum_c;
                        total_failed += sum_seeds;
                    }
                }
                new_offsets.push(new_cohorts.len() as u32);
            }
            (new_offsets, new_cohorts)
        };

        state.budget.rain_m3 += total_rain;
        state.budget.drainage_m3 += total_drainage;
        state.budget.transpiration_m3 += total_transpiration;
        state.budget.assimilation_mol_c += total_assimilation;
        state.budget.respiration_mol_c += total_respiration;
        state.stem_flows.census_deaths += total_deaths;
        state.stem_flows.naturally_recruited += total_recruits;
        state.seed_budget.produced += total_produced;
        state.seed_budget.established += total_established;
        state.seed_budget.failed += total_failed;

        let next_landscape = finalize_state(
            self.grid,
            &self.species,
            prev.ticks_executed + 1,
            at,
            Arc::clone(&prev.cell_soil_class),
            soil_water_m3,
            litter_mol_c,
            dead_wood_mol_c,
            final_offsets,
            final_cohorts,
            bank,
        );
        state.cohort_landscape = Some(Arc::new(next_landscape));
        Ok(())
    }
}
