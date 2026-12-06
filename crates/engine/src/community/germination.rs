//! Autonomous site-scale seed germination and maternal seed rain.
//!
//! Closes the missing site-scale reproduction loop:
//! 1. Seeds sown by a practitioner (`Action::Sow`) or dispersed naturally germinate stochastically
//!    when soil moisture, air temperature, mulch barrier, and light cross ecological thresholds.
//! 2. Mature healthy plants periodically invest surplus reserve carbon into dispersed `SeedLot`s
//!    within form-appropriate dispersal distances, enabling genuine multi-year gap colonization.
//!
//! All carbon, seed counts, living stem counts, and nitrogen are conserved identically.
use super::*;
use crate::living::process::{
    ConservedQuantity, Process, ProcessClock, ProcessContext, ProcessPhase, StateField,
};

pub const AUTONOMOUS_GERMINATION_MODEL: &str = "autonomous-germination";
const AUTO_ID_BASE: u32 = 1_000_000;

fn default_daily_germination_rate() -> f64 {
    0.08
}
fn default_min_soil_moisture_fraction() -> f64 {
    0.20
}
fn default_min_temp_k() -> f64 {
    281.15 // 8 °C
}
fn default_max_recruits_total() -> usize {
    180
}
fn default_seed_rain_enabled() -> bool {
    true
}
fn default_seed_batch_mol_c() -> f64 {
    0.16
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutonomousGerminationConfig {
    pub model: String,
    pub provenance: String,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_daily_germination_rate")]
    pub daily_germination_rate: f64,
    #[serde(default = "default_min_soil_moisture_fraction")]
    pub min_soil_moisture_fraction: f64,
    #[serde(default = "default_min_temp_k")]
    pub min_temp_k: f64,
    #[serde(default = "default_max_recruits_total")]
    pub max_recruits_total: usize,
    #[serde(default = "default_seed_rain_enabled")]
    pub seed_rain_enabled: bool,
    #[serde(default = "default_seed_batch_mol_c")]
    pub seed_batch_mol_c: f64,
}

fn default_seed() -> u64 {
    17
}

impl AutonomousGerminationConfig {
    pub fn validate(&self) -> Result<()> {
        if self.model != AUTONOMOUS_GERMINATION_MODEL
            || self.provenance.trim().is_empty()
            || !self.daily_germination_rate.is_finite()
            || !(0.0..=1.0).contains(&self.daily_germination_rate)
            || !self.min_soil_moisture_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.min_soil_moisture_fraction)
            || !positive(self.min_temp_k)
            || self.max_recruits_total == 0
            || !positive(self.seed_batch_mol_c)
        {
            return Err(Error::Invalid("autonomous germination parameters"));
        }
        Ok(())
    }
}

pub(super) struct AutonomousGerminationProcess {
    cfg: AutonomousGerminationConfig,
}

impl AutonomousGerminationProcess {
    pub(super) fn new(cfg: AutonomousGerminationConfig) -> Self {
        Self { cfg }
    }
}

fn unit_f64(word: u64) -> f64 {
    ((word >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

fn opening_height_for(form: Form) -> f64 {
    match form {
        Form::Tree => 0.22,
        Form::Palm => 0.25,
        Form::Shrub => 0.14,
        Form::Sunflower | Form::Bean => 0.10,
        Form::Sensitive => 0.08,
        Form::Grass => 0.07,
    }
}

fn dispersal_radius_for(form: Form) -> (f64, f64) {
    match form {
        Form::Tree => (2.5, 11.0),
        Form::Palm => (2.0, 8.0),
        Form::Shrub => (1.2, 5.5),
        Form::Grass => (0.6, 3.2),
        Form::Sunflower | Form::Bean | Form::Sensitive => (0.5, 2.8),
    }
}

fn maturity_height_for(form: Form, w: &World, lp: Option<u32>) -> f64 {
    w.scenario.allometric_growth.as_ref().map_or(
        match form {
            Form::Tree => 8.0,
            Form::Palm => 6.0,
            Form::Shrub => 1.8,
            Form::Grass => 0.40,
            Form::Sunflower => 1.5,
            Form::Bean | Form::Sensitive => 0.7,
        },
        |a| a.rule_for(form, lp).max_height_m,
    )
}

impl Process for AutonomousGerminationProcess {
    fn id(&self) -> &'static str {
        AUTONOMOUS_GERMINATION_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Demography
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::DailyLocalNoon
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Site,
            StateField::Weather,
            StateField::Plants,
            StateField::SoilWater,
            StateField::CanopyLight,
            StateField::SurfacePools,
            StateField::Demography,
            StateField::ProcessState,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SurfacePools,
            StateField::Demography,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
            ConservedQuantity::Seeds,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Site)?;
        ctx.require_read(StateField::Weather)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SoilWater)?;
        ctx.require_read(StateField::Demography)?;

        let w = ctx.world();
        if w.scenario.cohort_landscape.is_some() || next.physical_water_m3.is_some() {
            return Ok(());
        }
        let dt_days = (ctx.window().elapsed_seconds as f64 / 86400.0).max(1.0);
        let air_k = ctx
            .conditions()
            .weather_interval()
            .air
            .and_then(|a| a.dry_bulb_k)
            .unwrap_or(293.15);
        if air_k < self.cfg.min_temp_k {
            return Ok(());
        }

        let grid = w.garden.grid();
        let geom = w.garden.geometry();
        let max_e = f64::from(grid.columns) * grid.width_m.0;
        let max_n = f64::from(grid.rows) * grid.width_m.0;

        // 1. Autonomous maternal seed rain: mature healthy plants invest surplus reserve carbon
        //    into dispersed seed lots (strictly conserving carbon & seed counts).
        if self.cfg.seed_rain_enabled
            && next.seed_lots.len() < 128
            && next.plants.len() < self.cfg.max_recruits_total
        {
            let mut next_lot_id = next
                .seed_lots
                .keys()
                .copied()
                .max()
                .unwrap_or(0)
                .max(AUTO_ID_BASE)
                .saturating_add(1);
            let mut new_lots: Vec<(u32, SeedLot)> = Vec::new();
            let batch_c = self.cfg.seed_batch_mol_c;
            let dormant_ids: Vec<PlantId> = next
                .plants
                .iter()
                .filter(|p| seasonal_canopy::is_plant_dormant(next, p.id))
                .map(|p| p.id)
                .collect();
            for p in &mut next.plants {
                if next.seed_lots.len() + new_lots.len() >= 128 {
                    break;
                }
                if dormant_ids.binary_search(&p.id).is_ok() || p.reserve_mol_c < batch_c * 3.0 {
                    continue;
                }
                let mat_h = maturity_height_for(p.form, w, p.leaf_profile);
                if p.height_m < mat_h * 0.45 {
                    continue;
                }
                let daily_p: f64 = match p.form {
                    Form::Grass | Form::Bean | Form::Sunflower | Form::Sensitive => 0.022,
                    Form::Shrub => 0.010,
                    Form::Tree | Form::Palm => 0.006,
                };
                let prob = 1.0 - (1.0 - daily_p).powf(dt_days);
                let w_roll = crate::random_word(
                    self.cfg.seed,
                    "autonomous-seed-rain/roll",
                    p.cell,
                    next.at,
                    u64::from(p.id.0),
                );
                if unit_f64(w_roll) >= prob {
                    continue;
                }
                let w_ang = crate::random_word(
                    self.cfg.seed,
                    "autonomous-seed-rain/angle",
                    p.cell,
                    next.at,
                    u64::from(p.id.0),
                );
                let w_rad = crate::random_word(
                    self.cfg.seed,
                    "autonomous-seed-rain/radius",
                    p.cell,
                    next.at,
                    u64::from(p.id.0),
                );
                let (r_min, r_max) = dispersal_radius_for(p.form);
                let ang = unit_f64(w_ang) * std::f64::consts::TAU;
                let dist = r_min + unit_f64(w_rad) * (r_max - r_min);
                let land_e = (p.east_m + ang.cos() * dist).clamp(0.1, (max_e - 0.1).max(0.1));
                let land_n = (p.north_m + ang.sin() * dist).clamp(0.1, (max_n - 0.1).max(0.1));
                let Some(land_cell) = w.scenario.forest_cell(&w.garden, land_e, land_n) else {
                    continue;
                };
                let in_bldg = geom.is_some_and(|g| {
                    g.buildings.iter().any(|b| {
                        let (bmin, bmax) = b.aabb();
                        land_e >= bmin[0]
                            && land_e <= bmax[0]
                            && land_n >= bmin[1]
                            && land_n <= bmax[1]
                    })
                }) || next.construction.iter().any(|c| {
                    c.prism.footprint_en_m.len() >= 3
                        && clonal_sward::point_in_poly_2d(land_e, land_n, &c.prism.footprint_en_m)
                });
                if in_bldg || w.capacity[land_cell.0 as usize] / w.area < 0.025 {
                    continue;
                }
                let count = match p.form {
                    Form::Grass => 16u32,
                    Form::Tree | Form::Palm => 6u32,
                    _ => 10u32,
                };
                let mol_c_per_seed = batch_c / f64::from(count);
                let taxon = p
                    .planting_record
                    .as_ref()
                    .and_then(|r| r.taxon.clone())
                    .or_else(|| p.seed_taxon.clone())
                    .or_else(|| {
                        p.leaf_profile.and_then(|lp| {
                            w.scenario
                                .direct_leaf_profiles
                                .iter()
                                .find(|d| d.id == lp)
                                .map(|d| d.taxon.clone())
                                .or_else(|| {
                                    w.scenario
                                        .leaf_profiles
                                        .iter()
                                        .find(|d| d.id == lp)
                                        .map(|d| d.taxon.clone())
                                })
                        })
                    })
                    .or_else(|| Some(format!("{:?}", p.form)));
                p.reserve_mol_c -= batch_c;
                let lot_id = next_lot_id;
                next_lot_id = next_lot_id.saturating_add(1);
                new_lots.push((
                    lot_id,
                    SeedLot {
                        stock_origin: p.stock_origin,
                        taxon,
                        maternal_plant: Some(p.id),
                        maternal_class: None,
                        mg_n_per_seed: 0,
                        parent_lot: None,
                        landed_at: Some(next.at),
                        leaf_profile: p.leaf_profile,
                        form: p.form,
                        sown_at: next.at,
                        east_m: land_e,
                        north_m: land_n,
                        cell: land_cell,
                        count,
                        mol_c_per_seed,
                    },
                ));
                next.seed_budget.produced += u64::from(count);
            }
            for (lot_id, lot) in new_lots {
                next.seed_lots.insert(lot_id, lot);
            }
        }

        // 2. Autonomous germination of eligible seed lots (both user `Action::Sow` and natural rain).
        if next.seed_lots.is_empty() || next.plants.len() >= self.cfg.max_recruits_total {
            return Ok(());
        }
        let mut next_pid = next
            .plants
            .iter()
            .map(|p| p.id.0)
            .max()
            .unwrap_or(0)
            .max(AUTO_ID_BASE)
            .saturating_add(1);
        let mut accesses: usize = next.plants.iter().map(|p| p.root_access.len()).sum();
        let lot_ids: Vec<u32> = next.seed_lots.keys().copied().collect();
        let temp_f = ((air_k - self.cfg.min_temp_k) / 14.0).clamp(0.15, 1.0);

        for lot_id in lot_ids {
            if next.plants.len() >= self.cfg.max_recruits_total {
                break;
            }
            let Some(lot_snapshot) = next.seed_lots.get(&lot_id).cloned() else {
                continue;
            };
            if lot_snapshot.count == 0 {
                continue;
            }
            let cidx = lot_snapshot.cell.0 as usize;
            if cidx >= w.cell_count || w.capacity[cidx] <= 1e-12 {
                continue;
            }
            let beta = (next.soil_m3[cidx] / w.capacity[cidx]).clamp(0.0, 1.0);
            if beta < self.cfg.min_soil_moisture_fraction {
                continue;
            }
            let mulch_cov = next
                .groundcover
                .as_ref()
                .map_or(0.0, |gc| gc.cell_mulch_cover(cidx));
            if mulch_cov >= 0.78 {
                continue;
            }
            let moist_f = ((beta - self.cfg.min_soil_moisture_fraction)
                / (1.0 - self.cfg.min_soil_moisture_fraction).max(0.05))
            .clamp(0.15, 1.0);
            let p_germ = (1.0
                - (1.0
                    - self.cfg.daily_germination_rate
                        * moist_f
                        * temp_f
                        * (1.0 - 0.85 * mulch_cov))
                    .clamp(0.0, 1.0)
                    .powf(dt_days))
            .clamp(0.0, 0.95);
            let draw = crate::random_word(
                self.cfg.seed,
                "autonomous-germination/draw",
                lot_snapshot.cell,
                next.at,
                u64::from(lot_id),
            );
            let expected = f64::from(lot_snapshot.count) * p_germ;
            let mut k = expected.floor() as u32 + u32::from(unit_f64(draw) < expected.fract());
            k = k.min(lot_snapshot.count);
            if k == 0 {
                continue;
            }
            if lot_snapshot.taxon.is_none() {
                // Untagged lots establish as individual plants so SizeClass taxon invariant stays valid.
                k = 1;
            }
            let struct_c = (lot_snapshot.mol_c_per_seed * 0.72).max(1e-6);
            if struct_c > lot_snapshot.mol_c_per_seed {
                continue;
            }
            let seedling_roots = (w.bottoms_m.len() > 1).then(|| {
                vec![RootShare {
                    east_cells: 0,
                    north_cells: 0,
                    layer: 0,
                    parts: 1,
                }]
            });
            let seedling = Seedling {
                woody_profile: None,
                root_zone: None,
                id: PlantId(next_pid),
                height_m: opening_height_for(lot_snapshot.form),
                structural_mol_c: struct_c,
                roots: seedling_roots,
            };
            let class = (k > 1).then_some((k, self.cfg.provenance.as_str()));
            let Ok(mut plant) = lot_snapshot.establish(lot_id, &seedling, w, next.at, class) else {
                continue;
            };
            if soil::count_accesses(&mut accesses, plant.root_access.len()).is_err() {
                break;
            }
            next_pid = next_pid.saturating_add(1);
            plant.naturally_recruited = true;
            if let Some(ref taxon) = lot_snapshot.taxon {
                plant.planting_record = Some(Arc::new(PlantingRecord {
                    source: "natural_germination".into(),
                    tag: format!("recruit-{}", plant.id.0),
                    taxon: Some(taxon.clone()),
                    measured_height_m: None,
                }));
            }
            let insert_at = next.plants.partition_point(|a| a.id < plant.id);
            next.plants.insert(insert_at, plant);
            if lot_snapshot.mg_n_per_seed > 0
                && let Some(n) = next.nitrogen.as_mut()
            {
                n.in_seeds_mg_n = n
                    .in_seeds_mg_n
                    .saturating_sub(u64::from(k) * u64::from(lot_snapshot.mg_n_per_seed));
            }
            next.seed_budget.established += u64::from(k);
            next.stem_flows.naturally_recruited += u64::from(k);
            if let Some(lot_mut) = next.seed_lots.get_mut(&lot_id) {
                lot_mut.count -= k;
                if lot_mut.count == 0 {
                    next.seed_lots.remove(&lot_id);
                }
            }
        }
        Ok(())
    }
}
