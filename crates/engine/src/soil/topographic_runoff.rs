//! Strictly water-conserving multi-direction (Quinn 1991) overland saturation-excess runoff
//! and slope-scaled subsurface lateral soil drainage (`topographic-runoff`).
use super::*;
use crate::garden::geometry::Terrain;

pub const TOPOGRAPHIC_RUNOFF_MODEL: &str = "topographic-runoff";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TopographicRunoff {
    pub model: String,
    pub provenance: String,
    /// Fraction of surface excess above capacity routed downslope as overland run-on (0..=1).
    #[serde(default = "default_surface_runoff_fraction")]
    pub surface_runoff_fraction: f64,
    /// Slope-scaled daily rate of subsurface lateral soil-water drainage above field capacity (0..=1).
    #[serde(default = "default_lateral_drainage_per_day")]
    pub lateral_drainage_per_day: f64,
    /// Soil wetness fraction above which subsurface water is mobile for lateral drainage (0..=1).
    #[serde(default = "default_field_capacity_fraction")]
    pub field_capacity_fraction: f64,
}

fn default_surface_runoff_fraction() -> f64 {
    0.75
}

fn default_lateral_drainage_per_day() -> f64 {
    0.06
}

/// Because EcoSim's soil store capacity represents field capacity, restrict heuristic wet-zone
/// subsurface lateral interflow to the wettest 20% above 0.80 * capacity by default.
fn default_field_capacity_fraction() -> f64 {
    0.80
}

impl TopographicRunoff {
    pub fn validate(&self) -> Result<()> {
        if self.model != TOPOGRAPHIC_RUNOFF_MODEL
            || self.provenance.trim().is_empty()
            || !self.surface_runoff_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.surface_runoff_fraction)
            || !self.lateral_drainage_per_day.is_finite()
            || !(0.0..=1.0).contains(&self.lateral_drainage_per_day)
            || !self.field_capacity_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.field_capacity_fraction)
        {
            return Err(Error::Invalid("invalid topographic-runoff configuration"));
        }
        Ok(())
    }
}

/// Precomputed multi-direction downslope routing graph in descending elevation order.
pub(super) struct PreparedRunoff {
    pub(super) config: TopographicRunoff,
    /// Cell indices ordered strictly from highest to lowest center elevation.
    pub(super) order: Vec<usize>,
    /// Per-cell normalized downslope neighbors `(neighbor_cell, weight)` summing to 1.0.
    pub(super) downslope: Vec<Vec<(usize, f64)>>,
    /// Per-cell mean positive downslope gradient (m/m) across downslope neighbors.
    pub(super) mean_gradient: Vec<f64>,
    pub(super) has_slope: bool,
}

impl PreparedRunoff {
    pub(super) fn build(
        config: TopographicRunoff,
        grid: &crate::Grid,
        terrain: Option<&Terrain>,
    ) -> Result<Self> {
        config.validate()?;
        let cols = grid.columns as usize;
        let rows = grid.rows as usize;
        let n = cols * rows;
        let Some(terrain) = terrain else {
            return Ok(Self {
                config,
                order: Vec::new(),
                downslope: Vec::new(),
                mean_gradient: Vec::new(),
                has_slope: false,
            });
        };
        let w = grid.width_m.0;
        let mut elev = vec![0.0_f64; n];
        for r in 0..rows {
            for c in 0..cols {
                let east = (c as f64 + 0.5) * w;
                let north = (r as f64 + 0.5) * w;
                elev[r * cols + c] = terrain.elevation(east, north).unwrap_or(0.0);
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| elev[b].total_cmp(&elev[a]).then_with(|| a.cmp(&b)));

        let mut downslope = vec![Vec::new(); n];
        let mut mean_gradient = vec![0.0_f64; n];
        let mut has_slope = false;
        let diag = w * std::f64::consts::SQRT_2;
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
                    mean_gradient[idx] = sum_slope / edges.len() as f64;
                    for (_, s) in &mut edges {
                        *s /= sum_slope;
                    }
                    downslope[idx] = edges;
                }
            }
        }
        Ok(Self {
            config,
            order,
            downslope,
            mean_gradient,
            has_slope,
        })
    }

    /// Route rainfall + upslope overland saturation-excess runoff from ridges to valleys.
    /// Returns per-cell downward percolation volume (`m³`) leaving layer 0.
    pub(super) fn apply_overland(&self, w: &World, next: &mut State, rain_cell: f64) -> Vec<f64> {
        let mut runon = vec![0.0_f64; w.cell_count];
        let mut percolation = vec![0.0_f64; w.cell_count];
        let runoff_frac = self.config.surface_runoff_fraction;
        for &cell in &self.order {
            let input = rain_cell + runon[cell];
            let neighbors = &self.downslope[cell];
            let surface_cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
            if w.bottoms_m.is_empty() {
                let excess = fill(&mut next.soil_m3[cell], surface_cap, input);
                if excess > 0.0 {
                    if !neighbors.is_empty() && runoff_frac > 0.0 {
                        let routed = excess * runoff_frac;
                        let perc = excess - routed;
                        next.budget.drainage_m3 += perc;
                        percolation[cell] += perc;
                        for &(nb, weight) in neighbors {
                            runon[nb] += routed * weight;
                        }
                    } else {
                        next.budget.drainage_m3 += excess;
                        percolation[cell] += excess;
                    }
                }
            } else {
                let surface_excess = fill(&mut next.soil_m3[cell], surface_cap, input);
                if surface_excess > 0.0 {
                    let (routed, percolate) = if !neighbors.is_empty() && runoff_frac > 0.0 {
                        let r = surface_excess * runoff_frac;
                        (r, surface_excess - r)
                    } else {
                        (0.0, surface_excess)
                    };
                    if routed > 0.0 {
                        for &(nb, weight) in neighbors {
                            runon[nb] += routed * weight;
                        }
                    }
                    if percolate > 0.0 {
                        w.percolate_below_surface(next, cell, percolate);
                        percolation[cell] += percolate;
                    }
                }
            }
        }
        percolation
    }

    /// Route slope-scaled subsurface lateral soil water from wet upper cells into drier
    /// downslope neighbors (strictly water-conserving: every m³ leaving a cell enters a
    /// downslope cell's free pore space).
    pub(super) fn apply_lateral_drainage(&self, w: &World, next: &mut State, step_seconds: i64) {
        let k_day = self.config.lateral_drainage_per_day;
        if !self.has_slope || k_day <= 0.0 {
            return;
        }
        let dt_days = step_seconds as f64 / 86_400.0;
        let fc = self.config.field_capacity_fraction;
        for &cell in &self.order {
            let neighbors = &self.downslope[cell];
            if neighbors.is_empty() {
                continue;
            }
            let cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
            let mobile = (next.soil_m3[cell] - fc * cap).max(0.0);
            if mobile <= 1e-15 {
                continue;
            }
            let grad = self.mean_gradient[cell].min(1.0);
            let frac = 1.0 - (-k_day * grad * dt_days).exp();
            let desired = mobile * frac;
            if desired <= 1e-15 {
                continue;
            }
            let mut moved = 0.0;
            for &(nb, weight) in neighbors {
                let want = desired * weight;
                let nb_cap = soil_quality::effective_surface_capacity_m3(w, next, nb);
                let room = (nb_cap - next.soil_m3[nb]).max(0.0);
                let transfer = want.min(room);
                if transfer > 0.0 {
                    next.soil_m3[nb] += transfer;
                    moved += transfer;
                }
            }
            next.soil_m3[cell] = (next.soil_m3[cell] - moved).max(0.0);
        }
    }
}
