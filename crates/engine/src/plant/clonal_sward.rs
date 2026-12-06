//! Continuous clonal herbaceous groundcover (grasses/forbs) and surface organic mulch layer.
//!
//! Models vegetative lateral spread (stolons, rhizomes, tillering) at `O(cells)` cost while
//! strictly conserving carbon and water across cells, shading under woody crowns, competing
//! for topsoil water, and responding to mowing/weeding and organic mulching.
use super::*;
use crate::living::process::{
    ConservedQuantity, Process, ProcessClock, ProcessContext, ProcessPhase, StateField,
};

pub const CLONAL_SWARD_MODEL: &str = "clonal-sward";

fn default_max_biomass_mol_c_m2() -> f64 {
    18.0
}
fn default_max_height_m() -> f64 {
    0.45
}
fn default_max_lai() -> f64 {
    4.0
}
fn default_growth_rate_per_day() -> f64 {
    0.16
}
fn default_spread_rate_per_day() -> f64 {
    0.22
}
fn default_water_m3_per_mol_gross_c() -> f64 {
    0.0022
}
fn default_turnover_per_day() -> f64 {
    0.0045
}
fn default_shade_half_ppfd() -> f64 {
    145.0
}
fn default_mulch_decay_per_day() -> f64 {
    0.0018
}
fn default_mulch_full_mol_c_m2() -> f64 {
    120.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClonalSwardConfig {
    pub model: String,
    pub provenance: String,
    #[serde(default = "default_max_biomass_mol_c_m2")]
    pub max_biomass_mol_c_m2: f64,
    #[serde(default = "default_max_height_m")]
    pub max_height_m: f64,
    #[serde(default = "default_max_lai")]
    pub max_lai: f64,
    #[serde(default = "default_growth_rate_per_day")]
    pub growth_rate_per_day: f64,
    #[serde(default = "default_spread_rate_per_day")]
    pub spread_rate_per_day: f64,
    #[serde(default = "default_water_m3_per_mol_gross_c")]
    pub water_m3_per_mol_gross_c: f64,
    #[serde(default = "default_turnover_per_day")]
    pub turnover_per_day: f64,
    #[serde(default = "default_shade_half_ppfd")]
    pub shade_half_ppfd: f64,
    #[serde(default = "default_mulch_decay_per_day")]
    pub mulch_decay_per_day: f64,
    #[serde(default = "default_mulch_full_mol_c_m2")]
    pub mulch_full_mol_c_m2: f64,
    /// Optional per-cell opening sward biomass (`mol C / m²`). Cells with `Form::Grass` plants
    /// also seed clonal colonization naturally from their carbon reserves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_biomass_mol_c_m2: Vec<f64>,
    /// Optional per-cell opening surface organic mulch (`mol C / m²`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_mulch_mol_c_m2: Vec<f64>,
}

impl ClonalSwardConfig {
    pub fn validate(&self, cell_count: usize) -> Result<()> {
        if self.model != CLONAL_SWARD_MODEL
            || self.provenance.trim().is_empty()
            || !positive(self.max_biomass_mol_c_m2)
            || !positive(self.max_height_m)
            || !positive(self.max_lai)
            || !self.growth_rate_per_day.is_finite()
            || !(0.0..=1.5).contains(&self.growth_rate_per_day)
            || !self.spread_rate_per_day.is_finite()
            || !(0.0..=2.0).contains(&self.spread_rate_per_day)
            || !positive(self.water_m3_per_mol_gross_c)
            || !self.turnover_per_day.is_finite()
            || !(0.0..=0.5).contains(&self.turnover_per_day)
            || !positive(self.shade_half_ppfd)
            || !self.mulch_decay_per_day.is_finite()
            || !(0.0..=0.5).contains(&self.mulch_decay_per_day)
            || !positive(self.mulch_full_mol_c_m2)
        {
            return Err(Error::Invalid("clonal sward parameters"));
        }
        if !self.initial_biomass_mol_c_m2.is_empty()
            && (self.initial_biomass_mol_c_m2.len() != cell_count
                || self
                    .initial_biomass_mol_c_m2
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.0))
        {
            return Err(Error::Invalid("clonal sward initial biomass"));
        }
        if !self.initial_mulch_mol_c_m2.is_empty()
            && (self.initial_mulch_mol_c_m2.len() != cell_count
                || self
                    .initial_mulch_mol_c_m2
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.0))
        {
            return Err(Error::Invalid("clonal sward initial mulch"));
        }
        Ok(())
    }

    pub(super) fn initialize(&self, cell_count: usize, cell_area_m2: f64) -> GroundcoverState {
        let mut biomass_mol_c = vec![0.0; cell_count];
        for (dst, src) in biomass_mol_c
            .iter_mut()
            .zip(self.initial_biomass_mol_c_m2.iter())
        {
            *dst = (*src).min(self.max_biomass_mol_c_m2) * cell_area_m2;
        }
        let mut mulch_mol_c = vec![0.0; cell_count];
        for (dst, src) in mulch_mol_c
            .iter_mut()
            .zip(self.initial_mulch_mol_c_m2.iter())
        {
            *dst = *src * cell_area_m2;
        }
        GroundcoverState {
            biomass_mol_c,
            mulch_mol_c,
            max_biomass_mol_c_m2: self.max_biomass_mol_c_m2,
            max_height_m: self.max_height_m,
            max_lai: self.max_lai,
            mulch_full_mol_c_m2: self.mulch_full_mol_c_m2,
            cell_area_m2,
        }
    }
}

/// Per-cell live clonal herbaceous groundcover and surface organic mulch pools.
#[derive(Clone, Debug, Serialize)]
pub struct GroundcoverState {
    pub biomass_mol_c: Vec<f64>,
    pub mulch_mol_c: Vec<f64>,
    pub max_biomass_mol_c_m2: f64,
    pub max_height_m: f64,
    pub max_lai: f64,
    pub mulch_full_mol_c_m2: f64,
    pub cell_area_m2: f64,
}

impl GroundcoverState {
    pub fn total_biomass_mol_c(&self) -> f64 {
        self.biomass_mol_c.iter().sum()
    }

    pub fn total_mulch_mol_c(&self) -> f64 {
        self.mulch_mol_c.iter().sum()
    }

    #[inline]
    pub fn cell_cover(&self, cell: usize) -> f64 {
        let cap = (self.max_biomass_mol_c_m2 * self.cell_area_m2).max(1e-9);
        self.biomass_mol_c
            .get(cell)
            .map_or(0.0, |b| (b / cap).clamp(0.0, 1.0))
    }

    #[inline]
    pub fn cell_height_m(&self, cell: usize) -> f64 {
        let cov = self.cell_cover(cell);
        if cov <= 1e-6 {
            0.0
        } else {
            self.max_height_m * cov.powf(0.65)
        }
    }

    #[inline]
    pub fn cell_lai(&self, cell: usize) -> f64 {
        self.max_lai * self.cell_cover(cell)
    }

    #[inline]
    pub fn cell_mulch_cover(&self, cell: usize) -> f64 {
        let cap = (self.mulch_full_mol_c_m2 * self.cell_area_m2).max(1e-9);
        self.mulch_mol_c
            .get(cell)
            .map_or(0.0, |m| (m / cap).clamp(0.0, 1.0))
    }

    /// FAO-56 inspired bare-soil evaporation attenuation under surface mulch (up to 65% reduction).
    #[inline]
    pub fn evaporation_multiplier(&self, cell: usize) -> f64 {
        1.0 - 0.65 * self.cell_mulch_cover(cell)
    }

    /// Trim sward biomass in `cell` down to `target_height_m`. Returns removed carbon (mol C).
    pub fn mow_cell(&mut self, cell: usize, target_height_m: f64) -> f64 {
        let Some(bio) = self.biomass_mol_c.get_mut(cell) else {
            return 0.0;
        };
        let target_cov = (target_height_m.max(0.0) / self.max_height_m.max(1e-6))
            .clamp(0.0, 1.0)
            .powf(1.0 / 0.65);
        let cap = self.max_biomass_mol_c_m2 * self.cell_area_m2;
        let target_bio = target_cov * cap;
        if *bio > target_bio {
            let removed = *bio - target_bio;
            *bio = target_bio;
            removed
        } else {
            0.0
        }
    }
}

pub(super) struct ClonalSwardProcess {
    cfg: ClonalSwardConfig,
}

impl ClonalSwardProcess {
    pub(super) fn new(cfg: ClonalSwardConfig) -> Self {
        Self { cfg }
    }
}

impl Process for ClonalSwardProcess {
    fn id(&self) -> &'static str {
        CLONAL_SWARD_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::CanopyAndGrowth
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Site,
            StateField::Weather,
            StateField::Plants,
            StateField::SoilWater,
            StateField::CanopyLight,
            StateField::SurfacePools,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SoilWater,
            StateField::SurfacePools,
            StateField::Budget,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Water, ConservedQuantity::Carbon]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Site)?;
        ctx.require_read(StateField::Weather)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SoilWater)?;
        ctx.require_read(StateField::SurfacePools)?;

        let w = ctx.world();
        let dt_days = w.scenario.step_seconds as f64 / 86400.0;
        if dt_days <= 0.0 || next.physical_water_m3.is_some() {
            return Ok(());
        }
        let Some(gc_arc) = next.groundcover.as_ref() else {
            return Ok(());
        };
        let mut gc = (**gc_arc).clone();
        let grid = w.garden.grid();
        let cols = grid.columns as usize;
        let rows = grid.rows as usize;
        let n = w.cell_count;
        let area = w.area;
        let max_cell_c = (self.cfg.max_biomass_mol_c_m2 * area).max(1e-9);

        // 1. Living Form::Grass individuals vegetatively inoculate their home cell from reserve carbon
        //    so even a single planted or germinated grass tuft initiates rapid clonal turf spread.
        for p in &mut next.plants {
            if p.form != Form::Grass {
                continue;
            }
            let cidx = p.cell.0 as usize;
            if cidx < n && gc.biomass_mol_c[cidx] < max_cell_c * 0.04 && p.reserve_mol_c > 0.04 {
                let inoc = (p.reserve_mol_c * 0.25).min(0.03).min(max_cell_c * 0.06);
                if inoc > 0.0 {
                    p.reserve_mol_c -= inoc;
                    gc.biomass_mol_c[cidx] += inoc;
                }
            }
        }

        // 2. Compute ambient temperature, open PPFD, overhead woody LAI, and active/non-building mask.
        let (open_ppfd, temp_f) = {
            let cond = ctx.conditions();
            let ppfd = cond.open_ppfd().max(0.0);
            let tf = match cond.weather_interval().air.and_then(|a| a.dry_bulb_k) {
                Some(tk) => {
                    let tc = tk - 273.15;
                    if tc <= 3.0 {
                        0.0
                    } else if tc < 22.0 {
                        (tc - 3.0) / 19.0
                    } else if tc < 38.0 {
                        1.0 - (tc - 22.0) / 32.0
                    } else {
                        0.25
                    }
                }
                None => 0.85,
            };
            (ppfd, tf)
        };

        let mut woody_lai = vec![0.0; n];
        for p in &next.plants {
            if p.form != Form::Grass {
                let cidx = p.cell.0 as usize;
                if cidx < n {
                    woody_lai[cidx] += p.leaf_area_m2 / area;
                }
            }
        }

        let geom = w.garden.geometry();
        let remapped_ground_ppfd = next
            .crown_light
            .as_ref()
            .and_then(|cl| cl.mean_ground_on(grid).ok());
        let mut growable = vec![true; n];
        let mut light_f = vec![0.0; n];
        let mut moist_f = vec![0.0; n];
        let mut mulch_cov = vec![0.0; n];

        for cell in 0..n {
            let cx = cell % cols;
            let cy = cell / cols;
            let east = (cx as f64 + 0.5) * grid.width_m.0;
            let north = (cy as f64 + 0.5) * grid.width_m.0;
            let active_land = w.scenario.forest_cell(&w.garden, east, north).is_some();
            let under_building = geom.is_some_and(|g| {
                g.buildings.iter().any(|b| {
                    let (bmin, bmax) = b.aabb();
                    east >= bmin[0] && east <= bmax[0] && north >= bmin[1] && north <= bmax[1]
                })
            }) || next.construction.iter().any(|c| {
                c.prism.footprint_en_m.len() >= 3
                    && point_in_poly_2d(east, north, &c.prism.footprint_en_m)
            });
            // Compacted/paved cells (< 25 mm storage capacity) resist turf establishment.
            let eff_cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
            let cap_depth_m = eff_cap / area;
            growable[cell] = active_land && !under_building && cap_depth_m >= 0.025;

            let cell_ppfd = remapped_ground_ppfd
                .as_ref()
                .and_then(|v| v.get(cell).copied())
                .unwrap_or_else(|| open_ppfd * (-0.55 * woody_lai[cell]).exp());
            light_f[cell] = if cell_ppfd > 0.0 {
                cell_ppfd / (cell_ppfd + self.cfg.shade_half_ppfd)
            } else {
                0.0
            };

            let beta = if eff_cap > 1e-12 {
                (next.soil_m3[cell] / eff_cap).clamp(0.0, 1.0)
            } else {
                0.0
            };
            moist_f[cell] = ((beta - 0.08) / 0.52).clamp(0.0, 1.0);
            mulch_cov[cell] = gc.cell_mulch_cover(cell);
        }

        // 3. Assimilation, water uptake, respiration, and turnover per cell (mass & water conserved).
        let humify_frac = w
            .scenario
            .soil_quality
            .as_ref()
            .map_or(0.0, |sq| sq.mulch_humification_fraction);
        for cell in 0..n {
            // Mulch decays slowly even on bare cells; when soil_quality is enabled, a fraction
            // humifies into active_topsoil carbon and the rest is respired.
            if gc.mulch_mol_c[cell] > 0.0 {
                let decay = gc.mulch_mol_c[cell]
                    * self.cfg.mulch_decay_per_day
                    * dt_days
                    * (0.30 + 0.70 * moist_f[cell])
                    * temp_f.max(0.15);
                let actual = decay.min(gc.mulch_mol_c[cell]);
                gc.mulch_mol_c[cell] -= actual;
                if humify_frac > 0.0 && actual > 0.0 && w.nitrogen_tiles.is_none() {
                    let humified = actual * humify_frac;
                    let respired = actual - humified;
                    let n_state = next.nitrogen.get_or_insert_with(Nitrogen::default);
                    let pool = n_state.surface.entry(cell as u32).or_default();
                    let soil = pool.active_topsoil.get_or_insert_with(|| ActiveTopsoil {
                        detritus: Some(DetritusTransfers::default()),
                        active_mol_c: 0.0,
                        organic_mg_n: 0,
                        pending_mineral_mg_n: 0.0,
                        respired_mol_c: 0.0,
                    });
                    soil.active_mol_c += humified;
                    next.budget.respiration_mol_c += respired;
                } else {
                    next.budget.respiration_mol_c += actual;
                }
            }

            let bio = gc.biomass_mol_c[cell];
            if bio <= 0.0 {
                continue;
            }
            let cov = (bio / max_cell_c).clamp(0.0, 1.0);
            let room = (1.0 - cov).max(0.0);
            let mulch_supp = (1.0 - 0.85 * mulch_cov[cell]).clamp(0.10, 1.0);

            let gross = if growable[cell] && light_f[cell] > 0.0 && temp_f > 0.0 {
                let pot_gross = bio
                    * self.cfg.growth_rate_per_day
                    * dt_days
                    * light_f[cell]
                    * moist_f[cell]
                    * temp_f
                    * mulch_supp
                    * (0.28 + 0.72 * room);
                let eff_cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
                let avail_w = (next.soil_m3[cell] - 0.03 * eff_cap).max(0.0);
                let max_gross_w = avail_w / self.cfg.water_m3_per_mol_gross_c;
                pot_gross.min(max_gross_w)
            } else {
                0.0
            };

            if gross > 0.0 {
                let transp = gross * self.cfg.water_m3_per_mol_gross_c;
                next.soil_m3[cell] = (next.soil_m3[cell] - transp).max(0.0);
                if let Some(top) = next.layer_fluxes.first_mut() {
                    top.uptake_m3 += transp;
                }
                next.budget.transpiration_m3 += transp;
                next.budget.assimilation_mol_c += gross;
            }

            // Shade/mulch stress raises turnover so turf thins out naturally beneath closed tree canopy or heavy mulch.
            let shade_extra = if open_ppfd > 40.0 && light_f[cell] < 0.14 {
                0.014
            } else {
                0.0
            };
            let mulch_extra = if mulch_cov[cell] > 0.55 {
                0.025 * mulch_cov[cell]
            } else {
                0.0
            };
            let drought_extra = if moist_f[cell] < 0.10 { 0.008 } else { 0.0 };
            let resp = (gross * 0.28
                + bio
                    * (self.cfg.turnover_per_day + shade_extra + mulch_extra + drought_extra)
                    * dt_days)
                .min(bio + gross);
            gc.biomass_mol_c[cell] = (bio + gross - resp).max(0.0);
            next.budget.respiration_mol_c += resp;
        }

        // 4. Vegetative clonal lateral spread (stolons / rhizomes / tillering) to 4-connected neighbors.
        //    Exact zero-sum internal transfer: sum(deltas) == 0.0 identically.
        if self.cfg.spread_rate_per_day > 0.0 && temp_f > 0.0 {
            let mut deltas = vec![0.0; n];
            let mut nb_idx = [0usize; 4];
            let mut nb_w = [0.0f64; 4];
            for cell in 0..n {
                let bio = gc.biomass_mol_c[cell];
                let cov_i = (bio / max_cell_c).clamp(0.0, 1.0);
                if cov_i <= 0.03 || !growable[cell] || moist_f[cell] <= 0.05 {
                    continue;
                }
                let cx = cell % cols;
                let cy = cell / cols;
                let mut cnt = 0usize;
                let mut total_w = 0.0;
                let cands = [
                    (cx > 0).then(|| cell - 1),
                    (cx + 1 < cols).then(|| cell + 1),
                    (cy > 0).then(|| cell - cols),
                    (cy + 1 < rows).then(|| cell + cols),
                ];
                for cand in cands.into_iter().flatten() {
                    if !growable[cand] || mulch_cov[cand] >= 0.72 {
                        continue;
                    }
                    let cov_j = (gc.biomass_mol_c[cand] / max_cell_c).clamp(0.0, 1.0);
                    let diff = cov_i - cov_j;
                    if diff <= 0.01 {
                        continue;
                    }
                    let sun_j = if open_ppfd > 10.0 {
                        light_f[cand].max(0.10)
                    } else {
                        0.50
                    };
                    let w_j = diff * sun_j * moist_f[cand].max(0.15) * (1.0 - mulch_cov[cand]);
                    if w_j > 0.0 {
                        nb_idx[cnt] = cand;
                        nb_w[cnt] = w_j;
                        total_w += w_j;
                        cnt += 1;
                    }
                }
                if cnt == 0 || total_w <= 0.0 {
                    continue;
                }
                let sun_i = if open_ppfd > 10.0 {
                    light_f[cell].max(0.15)
                } else {
                    0.50
                };
                let export =
                    (bio * self.cfg.spread_rate_per_day * dt_days * sun_i * moist_f[cell] * temp_f)
                        .min(bio * 0.16);
                if export <= 0.0 {
                    continue;
                }
                deltas[cell] -= export;
                for k in 0..cnt {
                    deltas[nb_idx[k]] += export * (nb_w[k] / total_w);
                }
            }
            for (bio, delta) in gc.biomass_mol_c.iter_mut().zip(deltas.iter()) {
                *bio = (*bio + *delta).max(0.0);
            }
        }

        next.groundcover = Some(Arc::new(gc));
        Ok(())
    }
}

pub(crate) fn point_in_poly_2d(px: f64, py: f64, poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let mut j = poly.len().saturating_sub(1);
    for i in 0..poly.len() {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        let intersect =
            ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-18) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}
