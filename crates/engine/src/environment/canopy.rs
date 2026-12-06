//! Canopy radiative transfer models (`horizontal-canopy`, `layered-canopy`, `two-leaf-canopy`).
//!
//! Sources: Monsi & Saeki (1953/2005) Beer–Lambert attenuation; Botkin et al. (1972) & Bugmann (2001)
//! vertical gap ordering; De Pury & Farquhar (1997) sunlit/shaded two-leaf partition with spherical extinction.
//! Limits: omits multiple scattering, leaf clumping below cell/pixel scale, and specular reflection.
use super::{Error, Plant, PlantId, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CANOPY_MODEL: &str = "horizontal-canopy";
/// The same leaves and the same interception per cell, shared from the tallest plant down.
pub const LAYERED_CANOPY_MODEL: &str = "layered-canopy";
/// Sunlit/shaded two-leaf canopy (De Pury & Farquhar 1997) with spherical extinction.
pub const TWO_LEAF_CANOPY_MODEL: &str = "two-leaf-canopy";

/// Diffuse extinction coefficient for a spherical leaf-angle distribution (De Pury & Farquhar 1997).
pub const SPHERICAL_DIFFUSE_EXTINCTION: f64 = 0.719;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
pub(super) enum CanopyModel {
    #[serde(rename = "horizontal-canopy")]
    Horizontal,
    #[serde(rename = "layered-canopy")]
    Layered,
    #[serde(rename = "two-leaf-canopy")]
    TwoLeaf,
}

impl CanopyModel {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Horizontal => CANOPY_MODEL,
            Self::Layered => LAYERED_CANOPY_MODEL,
            Self::TwoLeaf => TWO_LEAF_CANOPY_MODEL,
        }
    }
}

#[derive(Clone, Default, Debug, Serialize)]
pub struct PhotonBudget {
    /// Portion of incident light captured from rays landing beyond the plot.
    #[serde(skip_serializing_if = "zero")]
    pub lateral_intercepted_mol: f64,
    pub incident_mol: f64,
    pub assigned_to_leaves_mol: f64,
    #[serde(skip_serializing_if = "zero")]
    pub intercepted_by_wood_mol: f64,
    pub unassigned_mol: f64,
}
fn zero(value: &f64) -> bool {
    *value == 0.
}

/// Vertical crown slab list `(lai_above, slab_lai, plant_share)` for a single plant
/// under `two-leaf-canopy` on multi-plant cells.
pub(crate) type PlantTwoLeafSlabs = Vec<(f64, f64, f64)>;

pub(super) struct Canopy<'a> {
    cell_area_m2: f64,
    plant_count: usize,
    cell_lai: Vec<f64>,
    mean_factors: Vec<f64>,
    /// Under the layered model, the factor of each plant with leaves.
    layered: Option<&'a BTreeMap<PlantId, f64>>,
    /// Under `two-leaf-canopy` on cells holding > 1 leaf-bearing plant, vertical crown
    /// slabs `(lai_above, slab_lai, plant_share)` sorted top-down for exact Beer–Lambert
    /// height stratification, indexed directly by plant position in `plants`.
    two_leaf_slabs: Option<&'a [PlantTwoLeafSlabs]>,
    assigned_umol_s: Vec<f64>,
}

/// Top-of-canopy (`L → 0⁺`) unshaded leaf PPFD under `two-leaf-canopy`.
pub fn two_leaf_unshaded_leaf_ppfd(
    local_ppfd: f64,
    direct_horizontal_ppfd: Option<f64>,
    sun_up: f64,
) -> f64 {
    if local_ppfd <= 0.0 {
        return 0.0;
    }
    let (beam, diffuse) = match direct_horizontal_ppfd {
        Some(b) => {
            let ib = b.clamp(0.0, local_ppfd);
            (ib, (local_ppfd - ib).max(0.0))
        }
        None => {
            let fd = spitters_diffuse_fraction(local_ppfd, sun_up);
            let id = local_ppfd * fd;
            ((local_ppfd - id).max(0.0), id)
        }
    };
    let k_b = (0.5 / sun_up.max(0.1)).min(5.0);
    let k_d = SPHERICAL_DIFFUSE_EXTINCTION;
    (k_b * beam + k_d * diffuse).min(local_ppfd)
}

/// Spitters et al. (1986) diffuse fraction from solar elevation sine and horizontal PPFD.
fn spitters_diffuse_fraction(local_ppfd: f64, sun_up: f64) -> f64 {
    if sun_up <= 0.05 || local_ppfd <= 0.0 {
        return 1.0;
    }
    let sw_w_m2 = local_ppfd / super::physiology::PPFD_UMOL_PER_J_SHORTWAVE;
    let extra_w_m2 = 1361.0 * sun_up;
    let kt = (sw_w_m2 / extra_w_m2).clamp(0.0, 1.0);
    let fd = if kt <= 0.22 {
        1.0
    } else if kt <= 0.35 {
        1.0 - 6.4 * (kt - 0.22).powi(2)
    } else if kt < 0.75 {
        1.47 - 1.66 * kt
    } else {
        0.225
    };
    fd.clamp(0.15, 1.0)
}

pub(super) fn mean_factor(lai: f64) -> Result<f64> {
    if !lai.is_finite() || lai < 0. {
        return Err(Error::Invalid("canopy leaf area index overflow"));
    }
    Ok(if lai > 0. { -(-lai).exp_m1() / lai } else { 1. })
}
/// Precompute vertical top-down crown slabs `(lai_above, slab_lai, plant_share)` per plant index
/// for multi-plant cells under `two-leaf-canopy`. Heights and leaf areas stay fixed within a step,
/// so this is computed once per step instead of once per sub-daily light sample.
pub(super) fn two_leaf_slabs(
    plants: &[Plant],
    grid: &crate::Grid,
) -> Result<Vec<PlantTwoLeafSlabs>> {
    let area = grid.width_m.0.powi(2);
    let mut slabs = vec![Vec::new(); plants.len()];
    let mut order: Vec<(usize, &Plant)> = plants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.leaf_area_m2 > 0.)
        .collect();
    order.sort_by(|(_, a), (_, b)| a.canopy_cell.0.cmp(&b.canopy_cell.0).then(a.id.cmp(&b.id)));
    let base = |p: &Plant| (1. - CROWN_DEPTH_FRACTION) * p.height_m;
    for cell_plants in order.chunk_by(|(_, a), (_, b)| a.canopy_cell == b.canopy_cell) {
        if cell_plants.len() <= 1 {
            continue;
        }
        let mut levels: Vec<f64> = cell_plants
            .iter()
            .flat_map(|(_, p)| [p.height_m, base(p)])
            .collect();
        levels.sort_by(|a, b| b.total_cmp(a));
        levels.dedup();
        let density: Vec<f64> = cell_plants
            .iter()
            .map(|(_, p)| {
                let depth = (p.height_m - base(p)).max(1e-9);
                (p.leaf_area_m2 / area) / depth
            })
            .collect();
        let mut lai_above = 0.0_f64;
        for slab in levels.windows(2) {
            let (top, bottom) = (slab[0], slab[1]);
            let thickness = top - bottom;
            if thickness <= 0.0 {
                continue;
            }
            let inside = |p: &Plant| p.height_m >= top && base(p) <= bottom;
            let total_density: f64 = cell_plants
                .iter()
                .zip(&density)
                .filter(|((_, p), _)| inside(p))
                .map(|(_, d)| d)
                .sum();
            if total_density <= 0.0 {
                continue;
            }
            let slab_lai = total_density * thickness;
            for (&(idx, p), &d) in cell_plants.iter().zip(&density) {
                if inside(p) {
                    slabs[idx].push((lai_above, slab_lai, d / total_density));
                }
            }
            lai_above += slab_lai;
        }
    }
    Ok(slabs)
}

impl<'a> Canopy<'a> {
    /// `layered` holds the factors of [`layer_factors`] for the same plants, or nothing
    /// under the horizontal model; `two_leaf_slabs` holds the precomputed [`two_leaf_slabs`].
    pub fn new(
        plants: &[Plant],
        grid: &crate::Grid,
        layered: Option<&'a BTreeMap<PlantId, f64>>,
        two_leaf_slabs: Option<&'a [PlantTwoLeafSlabs]>,
    ) -> Result<Self> {
        let cells = grid.cells()?;
        let area = grid.width_m.0.powi(2);
        let mut cell_lai = vec![0.; cells];
        for plant in plants {
            cell_lai[plant.canopy_cell.0 as usize] += plant.leaf_area_m2 / area;
        }
        let mut factors = vec![0.; cells];
        for (factor, &lai) in factors.iter_mut().zip(&cell_lai) {
            *factor = mean_factor(lai)?;
        }
        Ok(Self {
            cell_area_m2: area,
            plant_count: plants.len(),
            cell_lai,
            mean_factors: factors,
            layered,
            two_leaf_slabs,
            assigned_umol_s: vec![0.; cells],
        })
    }

    pub fn allocate(&mut self, plant: &Plant, local_ppfd: f64) -> f64 {
        let cell = plant.canopy_cell.0 as usize;
        let factor = match self.layered {
            Some(factors) => factors.get(&plant.id).copied().unwrap_or(0.),
            None => self.mean_factors[cell],
        };
        let mean = local_ppfd * factor;
        self.assigned_umol_s[cell] += mean * plant.leaf_area_m2;
        mean
    }

    /// De Pury & Farquhar (1997) sunlit/shaded canopy partitioning for one plant's cell.
    ///
    /// Returns `(mean_ppfd, (sunlit_share, sunlit_ppfd, shaded_ppfd))` while recording
    /// exact photon conservation into `assigned_umol_s`.
    pub fn allocate_two_leaf(
        &mut self,
        plant_idx: usize,
        plant: &Plant,
        local_ppfd: f64,
        direct_horizontal_ppfd: Option<f64>,
        sun_up: f64,
    ) -> (f64, (f64, f64, f64)) {
        let cell = plant.canopy_cell.0 as usize;
        let lai = self.cell_lai[cell];
        if local_ppfd <= 0.0 || lai <= 0.0 {
            return (0.0, (1.0, 0.0, 0.0));
        }
        let (beam, diffuse) = match direct_horizontal_ppfd {
            Some(b) => {
                let ib = b.clamp(0.0, local_ppfd);
                (ib, (local_ppfd - ib).max(0.0))
            }
            None => {
                let fd = spitters_diffuse_fraction(local_ppfd, sun_up);
                let id = local_ppfd * fd;
                ((local_ppfd - id).max(0.0), id)
            }
        };
        let k_b = (0.5 / sun_up.max(0.1)).min(5.0);
        let k_d = SPHERICAL_DIFFUSE_EXTINCTION;
        if let Some(slabs) = self
            .two_leaf_slabs
            .and_then(|s| s.get(plant_idx))
            .filter(|v| !v.is_empty())
        {
            let lai_p = plant.leaf_area_m2 / self.cell_area_m2;
            if lai_p <= 0.0 {
                return (0.0, (1.0, 0.0, 0.0));
            }
            let (mut l_sun, mut q_beam, mut q_diff, mut q_diff_sun) = (0.0, 0.0, 0.0, 0.0);
            for &(above, dl, share) in slabs {
                let eb = (-k_b * above).exp() * -(-k_b * dl).exp_m1();
                let ed = (-k_d * above).exp() * -(-k_d * dl).exp_m1();
                let ebd = (-(k_b + k_d) * above).exp() * -(-(k_b + k_d) * dl).exp_m1();
                l_sun += share * (eb / k_b);
                q_beam += share * beam * eb;
                q_diff += share * diffuse * ed;
                q_diff_sun += share * diffuse * (k_d / (k_b + k_d)) * ebd;
            }
            let l_sun = l_sun.clamp(0.0, lai_p);
            let l_sh = (lai_p - l_sun).max(0.0);
            let q_sun = q_beam + q_diff_sun;
            let q_sh = (q_diff - q_diff_sun).max(0.0);
            let sunlit_share = (l_sun / lai_p).clamp(0.0, 1.0);
            let sunlit_ppfd = if l_sun > 1e-12 { q_sun / l_sun } else { 0.0 };
            let shaded_ppfd = if l_sh > 1e-12 { q_sh / l_sh } else { 0.0 };
            let mean_ppfd = ((q_sun + q_sh) / lai_p).min(local_ppfd);
            self.assigned_umol_s[cell] += mean_ppfd * plant.leaf_area_m2;
            return (mean_ppfd, (sunlit_share, sunlit_ppfd, shaded_ppfd));
        }
        let f_beam = -(-k_b * lai).exp_m1();
        let f_diff = -(-k_d * lai).exp_m1();
        let l_sun = (f_beam / k_b).clamp(0.0, lai);
        let l_sh = (lai - l_sun).max(0.0);
        let q_beam = beam * f_beam;
        let q_diff = diffuse * f_diff;
        let q_diff_sun = diffuse * (k_d / (k_b + k_d)) * -(-(k_b + k_d) * lai).exp_m1();
        let q_sun = q_beam + q_diff_sun;
        let q_sh = (q_diff - q_diff_sun).max(0.0);
        let sunlit_share = (l_sun / lai).clamp(0.0, 1.0);
        let sunlit_ppfd = if l_sun > 1e-12 { q_sun / l_sun } else { 0.0 };
        let shaded_ppfd = if l_sh > 1e-12 { q_sh / l_sh } else { 0.0 };
        let mean_ppfd = ((q_sun + q_sh) / lai).min(local_ppfd);
        self.assigned_umol_s[cell] += mean_ppfd * plant.leaf_area_m2;
        (mean_ppfd, (sunlit_share, sunlit_ppfd, shaded_ppfd))
    }

    pub fn record(self, budget: &mut PhotonBudget, open_ppfd: f64, seconds: i64) -> Result<()> {
        let incident = open_ppfd * self.cell_area_m2;
        for leaf in self.assigned_umol_s {
            budget.record_cell(leaf, 0., incident, seconds, self.plant_count)?;
        }
        Ok(())
    }
}
/// Share of a plant's height that carries its leaves under the layered model.
pub const CROWN_DEPTH_FRACTION: f64 = 0.4;
/// Extinction coefficient of the layered model: leaves without a preferred angle.
pub const LAYERED_EXTINCTION: f64 = 0.5;

/// Mean light per unit leaf area of each plant, as a share of the light above the cell.
///
/// The leaves of a plant are spread evenly over the top `CROWN_DEPTH_FRACTION` of its
/// height. Going down through a cell, a slab holding leaf area index `l` under `above`
/// intercepts `exp(-k * above) * (1 - exp(-k * l))` of the light, with `k` the extinction
/// coefficient, and the plants with leaves in the slab share that in proportion to their
/// leaf area there. The cell intercepts `1 - exp(-k * L)` in all.
pub(super) fn layer_factors(
    plants: &[Plant],
    grid: &crate::Grid,
) -> Result<BTreeMap<PlantId, f64>> {
    let cell_area_m2 = grid.width_m.0.powi(2);
    let mut order: Vec<&Plant> = plants.iter().filter(|p| p.leaf_area_m2 > 0.).collect();
    order.sort_by(|a, b| a.canopy_cell.0.cmp(&b.canopy_cell.0).then(a.id.cmp(&b.id)));
    let base = |p: &Plant| (1. - CROWN_DEPTH_FRACTION) * p.height_m;
    let mut factors = BTreeMap::new();
    for cell in order.chunk_by(|a, b| a.canopy_cell == b.canopy_cell) {
        let mut levels: Vec<f64> = cell.iter().flat_map(|p| [p.height_m, base(p)]).collect();
        levels.sort_by(|a, b| b.total_cmp(a));
        levels.dedup();
        // Optical depth per metre of crown depth.
        let density: Vec<f64> = cell
            .iter()
            .map(|p| LAYERED_EXTINCTION * p.leaf_area_m2 / cell_area_m2 / (p.height_m - base(p)))
            .collect();
        let mut absorbed = vec![0.; cell.len()];
        let mut above = 0_f64;
        for slab in levels.windows(2) {
            let (top, bottom) = (slab[0], slab[1]);
            let inside = |p: &Plant| p.height_m >= top && base(p) <= bottom;
            let total: f64 = cell
                .iter()
                .zip(&density)
                .filter(|(p, _)| inside(p))
                .map(|(_, d)| d)
                .sum();
            if total <= 0. {
                continue;
            }
            let depth = total * (top - bottom);
            let intercepted = (-above).exp() * -(-depth).exp_m1();
            for ((p, d), share) in cell.iter().zip(&density).zip(&mut absorbed) {
                if inside(p) {
                    *share += intercepted * d / total;
                }
            }
            above += depth;
        }
        for (p, share) in cell.iter().zip(absorbed) {
            let factor = share * cell_area_m2 / p.leaf_area_m2;
            if !factor.is_finite() {
                return Err(Error::Invalid("canopy leaf area index overflow"));
            }
            factors.insert(p.id, factor);
        }
    }
    Ok(factors)
}

impl PhotonBudget {
    pub(super) fn record_cell(
        &mut self,
        leaf: f64,
        wood: f64,
        incident_umol_s: f64,
        seconds: i64,
        max_contributors: usize,
    ) -> Result<()> {
        // Preserve the original roundoff allowance for small stands. Each plant adds at
        // most one share per column. This bound affects the check, never the photon flux.
        let tolerance = max_contributors.max(1024) as f64 * f64::EPSILON * incident_umol_s;
        let assigned = leaf + wood;
        if !assigned.is_finite() || assigned - incident_umol_s > tolerance {
            return Err(Error::Invalid("cell photon budget exceeded"));
        }
        let to_mol = seconds as f64 * 1e-6;
        self.incident_mol += incident_umol_s * to_mol;
        self.assigned_to_leaves_mol += leaf * to_mol;
        self.intercepted_by_wood_mol += wood * to_mol;
        self.unassigned_mol += (incident_umol_s - assigned).max(0.) * to_mol;
        if !self.incident_mol.is_finite()
            || !self.assigned_to_leaves_mol.is_finite()
            || !self.intercepted_by_wood_mol.is_finite()
            || !self.unassigned_mol.is_finite()
        {
            return Err(Error::Invalid("photon budget overflow"));
        }
        Ok(())
    }
}
