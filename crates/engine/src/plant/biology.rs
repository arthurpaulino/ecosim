//! Integrated biological mechanisms closing key multi-year drift gaps:
//! - `BioState`: per-plant persistent adaptive memory (water stress, canopy shading,
//!   starvation/hydraulic stress days, frost events, foliar N sufficiency, reproductive export).
//! - `PhysiologicalMortality` (`physiological-mortality`): carbon-starvation, hydraulic-failure,
//!   and frost dieback/mortality with exact C/N/stem conservation.
//! - `NitrogenLimitation` (`nitrogen-limitation`): stoichiometric root N uptake, symbiotic N
//!   fixation, and foliar-N photosynthetic & growth limitation with exact N conservation.
//! - `CrownPlasticity` (`crown-plasticity`): post-pruning `CrownSurvey` regrowth, building &
//!   neighbour crown-shyness, and shade-avoidance stem slenderness.
use super::*;
use std::collections::BTreeSet;

pub const PHYSIOLOGICAL_MORTALITY_MODEL: &str = "physiological-mortality";
pub const NITROGEN_LIMITATION_MODEL: &str = "nitrogen-limitation";
pub const CROWN_PLASTICITY_MODEL: &str = "crown-plasticity";

/// Persistent per-plant physiological & morphological adaptation state.
/// Absent (`None`) on minimal scenarios without adaptive biology enabled.
#[derive(Clone, Debug, Serialize)]
pub struct BioState {
    /// 365-day EMA of root-zone soil water availability `β ∈ [0, 1]`.
    pub water_stress_ema: f64,
    /// 30-day daytime EMA of canopy open-sky light share `(0..=1)`.
    pub light_share_ema: f64,
    /// Cumulative days of severe reserve starvation or hydraulic failure.
    pub stress_days: f64,
    /// Cumulative frost dieback events experienced by this plant.
    pub frost_events: u32,
    /// Foliar nitrogen sufficiency factor in `[min_factor, 1.0]`.
    pub nitrogen_factor: f64,
    /// Cumulative carbon allocated to reproduction / rhizosphere exudation (mol C).
    pub reproductive_export_mol_c: f64,
    /// Whether mid-stress partial dieback has already triggered during the current stress episode.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dieback_triggered: bool,
}

impl BioState {
    pub fn opening() -> Self {
        Self {
            water_stress_ema: 1.0,
            light_share_ema: 1.0,
            stress_days: 0.0,
            frost_events: 0,
            nitrogen_factor: 1.0,
            reproductive_export_mol_c: 0.0,
            dieback_triggered: false,
        }
    }

    pub fn update_memory(&mut self, soil_beta: f64, open_ppfd: f64, mean_ppfd: f64, dt_days: f64) {
        if dt_days <= 0.0 {
            return;
        }
        // Annual (365-day) site-aridity acclimation timescale: sets steady-state hydrological
        // carrying capacity without phase-lagging seasonal wet/dry green-up.
        let alpha_w = 1.0 - (-dt_days / 365.0).exp();
        self.water_stress_ema = (self.water_stress_ema
            + alpha_w * (soil_beta.clamp(0.0, 1.0) - self.water_stress_ema))
            .clamp(0.0, 1.0);
        if open_ppfd > 10.0 {
            let share = (mean_ppfd / open_ppfd).clamp(0.0, 1.0);
            let alpha_l = 1.0 - (-dt_days / 30.0).exp();
            self.light_share_ema =
                (self.light_share_ema + alpha_l * (share - self.light_share_ema)).clamp(0.0, 1.0);
        }
    }
}

fn default_starvation_kill_days() -> f64 {
    30.0
}
fn default_hydraulic_kill_days() -> f64 {
    45.0
}
fn default_dieback_fraction() -> f64 {
    0.35
}
fn default_frost_leaf_shed_fraction() -> f64 {
    0.70
}
fn default_frost_wood_dieback_fraction() -> f64 {
    0.35
}

/// Physiological mortality and dieback driven by carbon starvation, hydraulic failure, and frost.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysiologicalMortality {
    pub model: String,
    pub provenance: String,
    /// Cumulative days of reserve exhaustion (unpaid respiration) before mortality.
    #[serde(default = "default_starvation_kill_days")]
    pub starvation_kill_days: f64,
    /// Cumulative days of near-zero water delivery / soil wilting before hydraulic mortality.
    #[serde(default = "default_hydraulic_kill_days")]
    pub hydraulic_kill_days: f64,
    /// Fraction of living foliage & tip wood shed when stress reaches 50% of lethal duration.
    #[serde(default = "default_dieback_fraction")]
    pub dieback_fraction: f64,
    /// Optional air temperature (°C) below which frost triggers foliage & shoot dieback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frost_damage_c: Option<f64>,
    /// Optional air temperature (°C) below which frost kills the plant outright.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frost_kill_c: Option<f64>,
    #[serde(default = "default_frost_leaf_shed_fraction")]
    pub frost_leaf_shed_fraction: f64,
    #[serde(default = "default_frost_wood_dieback_fraction")]
    pub frost_wood_dieback_fraction: f64,
}

impl PhysiologicalMortality {
    pub fn validate(&self) -> Result<()> {
        if self.model != PHYSIOLOGICAL_MORTALITY_MODEL
            || self.provenance.trim().is_empty()
            || !positive(self.starvation_kill_days)
            || !positive(self.hydraulic_kill_days)
            || !self.dieback_fraction.is_finite()
            || !(0.0..=0.95).contains(&self.dieback_fraction)
            || !self.frost_leaf_shed_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.frost_leaf_shed_fraction)
            || !self.frost_wood_dieback_fraction.is_finite()
            || !(0.0..=0.95).contains(&self.frost_wood_dieback_fraction)
        {
            return Err(Error::Invalid("physiological mortality parameters"));
        }
        if let (Some(dmg), Some(kill)) = (self.frost_damage_c, self.frost_kill_c)
            && (!dmg.is_finite() || !kill.is_finite() || kill > dmg)
        {
            return Err(Error::Invalid("frost_kill_c must be <= frost_damage_c"));
        }
        Ok(())
    }

    /// Evaluate physiological stress, partial dieback, frost damage, and mortality for one step.
    /// Every gram of carbon, milligram of nitrogen, and dead stem is conserved in plot pools.
    pub(super) fn advance(
        &self,
        w: &World,
        next: &mut State,
        step_seconds: i64,
        air_temp_c: Option<f64>,
        soil_betas: &[f64],
        unpaid_this_step: &[f64],
    ) -> Result<()> {
        let dt_days = step_seconds as f64 / 86400.0;
        if dt_days <= 0.0 {
            return Ok(());
        }
        let track_leaf_litter = w.scenario.leaf_decay.is_some();
        let mut dead_indices = Vec::new();
        let mut nitrogen = next.nitrogen.take();

        for (idx, p) in next.plants.iter_mut().enumerate() {
            if p.bio_state.is_none() {
                p.bio_state = Some(BioState::opening());
            }

            // 1. Frost kill & damage (checked on air temperature when weather supplies air state).
            if let Some(t_c) = air_temp_c {
                if let Some(kill_c) = self.frost_kill_c
                    && t_c < kill_c
                {
                    dead_indices.push(idx);
                    continue;
                }
                if let Some(dmg_c) = self.frost_damage_c
                    && t_c < dmg_c
                {
                    let key = w.litter_key(p)?;
                    let frac_scale = (dt_days / 0.25).min(1.0);
                    let leaf_shed = (self.frost_leaf_shed_fraction * frac_scale).clamp(0.0, 1.0);
                    if leaf_shed > 0.0 && p.organs.as_ref().is_some_and(|o| o.leaf_mol_c > 0.0) {
                        p.shed_leaves(leaf_shed, &mut nitrogen, key, track_leaf_litter)?;
                    }
                    let wood_shed_frac =
                        (self.frost_wood_dieback_fraction * frac_scale).clamp(0.0, 0.95);
                    if wood_shed_frac > 0.0
                        && let Some(o) = p.organs.as_ref()
                        && o.wood_mol_c > 0.0
                    {
                        let amt = o.wood_mol_c * wood_shed_frac;
                        p.shed_wood_amount(amt, &mut nitrogen, key)?;
                    }
                    if let Some(bio) = p.bio_state.as_mut() {
                        bio.frost_events = bio.frost_events.saturating_add(1);
                    }
                }
            }

            // 2. Carbon starvation & hydraulic failure accumulation.
            let unpaid = unpaid_this_step.get(idx).copied().unwrap_or(0.0);
            let beta = soil_betas.get(idx).copied().unwrap_or(1.0);
            let water_frac = p.last_water_fraction.unwrap_or(1.0);
            let starving = unpaid > 1e-12 || (p.reserve_mol_c <= 1e-12 && p.structural_mol_c > 0.0);
            let hydraulic_fail = beta <= 0.01 || water_frac < 0.05;

            let stress_inc = if starving && hydraulic_fail {
                dt_days * (1.0 / self.starvation_kill_days + 1.0 / self.hydraulic_kill_days)
            } else if starving {
                dt_days / self.starvation_kill_days
            } else if hydraulic_fail {
                dt_days / self.hydraulic_kill_days
            } else {
                // Recover smoothly when carbon and water return.
                -(dt_days / 15.0)
            };
            let (normalized, already_dieback) = {
                let bio = p.bio_state.as_mut().unwrap();
                let norm = (bio.stress_days / self.starvation_kill_days + stress_inc).max(0.0);
                bio.stress_days = norm * self.starvation_kill_days;
                if norm <= 0.1 {
                    bio.dieback_triggered = false;
                }
                (norm, bio.dieback_triggered)
            };

            if normalized >= 0.5 && !already_dieback && self.dieback_fraction > 0.0 {
                let key = w.litter_key(p)?;
                if p.organs.as_ref().is_some_and(|o| o.leaf_mol_c > 0.0) {
                    p.shed_leaves(self.dieback_fraction, &mut nitrogen, key, track_leaf_litter)?;
                }
                if let Some(o) = p.organs.as_ref()
                    && o.wood_mol_c > 0.0
                {
                    let amt = o.wood_mol_c * (0.25 * self.dieback_fraction);
                    p.shed_wood_amount(amt, &mut nitrogen, key)?;
                }
                if let Some(bio) = p.bio_state.as_mut() {
                    bio.dieback_triggered = true;
                }
            }

            if normalized >= 1.0 {
                dead_indices.push(idx);
            }
        }

        // Remove dead plants in reverse index order, depositing all biomass & N into surface pools.
        for &idx in dead_indices.iter().rev() {
            let p = &mut next.plants[idx];
            let stems = p.stems();
            let key = w.litter_key(p)?;
            let pool = nitrogen
                .get_or_insert_with(Nitrogen::default)
                .surface
                .entry(key)
                .or_default();
            p.withdraw_stems(stems)?.deposit(pool);
            next.stem_flows.census_deaths += u64::from(stems);
            next.plants.remove(idx);
        }
        next.nitrogen = nitrogen;
        Ok(())
    }
}

fn default_leaf_mg_n_per_mol_c() -> f64 {
    350.0
}
fn default_root_mg_n_per_mol_c() -> f64 {
    150.0
}
fn default_wood_mg_n_per_mol_c() -> f64 {
    25.0
}
fn default_min_n_photo_factor() -> f64 {
    0.35
}
fn default_max_n_uptake_per_mol_root_day() -> f64 {
    250.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NitrogenFixer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plant_id: Option<PlantId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_profile: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
    /// Symbiotic atmospheric N fixed per mol C assimilated (mg N / mol C).
    pub mg_n_per_mol_c_assimilated: f64,
}

/// Stoichiometric plant nitrogen uptake, symbiotic fixation, and foliar-N photosynthetic limitation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NitrogenLimitation {
    pub model: String,
    pub provenance: String,
    #[serde(default = "default_leaf_mg_n_per_mol_c")]
    pub leaf_mg_n_per_mol_c: f64,
    #[serde(default = "default_root_mg_n_per_mol_c")]
    pub root_mg_n_per_mol_c: f64,
    #[serde(default = "default_wood_mg_n_per_mol_c")]
    pub wood_mg_n_per_mol_c: f64,
    #[serde(default = "default_min_n_photo_factor")]
    pub min_photosynthesis_factor: f64,
    #[serde(default = "default_max_n_uptake_per_mol_root_day")]
    pub max_uptake_mg_n_per_mol_root_day: f64,
    #[serde(default)]
    pub fixers: Vec<NitrogenFixer>,
}

impl NitrogenLimitation {
    pub fn validate(&self) -> Result<()> {
        if self.model != NITROGEN_LIMITATION_MODEL
            || self.provenance.trim().is_empty()
            || !positive(self.leaf_mg_n_per_mol_c)
            || !self.root_mg_n_per_mol_c.is_finite()
            || self.root_mg_n_per_mol_c < 0.0
            || !self.wood_mg_n_per_mol_c.is_finite()
            || self.wood_mg_n_per_mol_c < 0.0
            || !self.min_photosynthesis_factor.is_finite()
            || !(0.05..=1.0).contains(&self.min_photosynthesis_factor)
            || !positive(self.max_uptake_mg_n_per_mol_root_day)
        {
            return Err(Error::Invalid("nitrogen limitation parameters"));
        }
        let mut seen_p = BTreeSet::new();
        let mut seen_l = BTreeSet::new();
        let mut seen_f = BTreeSet::new();
        for f in &self.fixers {
            let sel = u8::from(f.plant_id.is_some())
                + u8::from(f.leaf_profile.is_some())
                + u8::from(f.form.is_some());
            if sel != 1
                || !f.mg_n_per_mol_c_assimilated.is_finite()
                || f.mg_n_per_mol_c_assimilated < 0.0
            {
                return Err(Error::Invalid("nitrogen fixer selector or rate"));
            }
            if let Some(id) = f.plant_id
                && !seen_p.insert(id.0)
            {
                return Err(Error::Invalid("duplicate plant_id in nitrogen fixers"));
            }
            if let Some(lp) = f.leaf_profile
                && !seen_l.insert(lp)
            {
                return Err(Error::Invalid("duplicate leaf_profile in nitrogen fixers"));
            }
            if let Some(form) = f.form
                && !seen_f.insert(form)
            {
                return Err(Error::Invalid("duplicate form in nitrogen fixers"));
            }
        }
        Ok(())
    }

    fn fixer_rate(&self, p: &Plant) -> f64 {
        if let Some(f) = self.fixers.iter().find(|f| f.plant_id == Some(p.id)) {
            return f.mg_n_per_mol_c_assimilated;
        }
        if let Some(lp) = p.leaf_profile
            && let Some(f) = self.fixers.iter().find(|f| f.leaf_profile == Some(lp))
        {
            return f.mg_n_per_mol_c_assimilated;
        }
        if let Some(f) = self.fixers.iter().find(|f| f.form == Some(p.form)) {
            return f.mg_n_per_mol_c_assimilated;
        }
        0.0
    }

    fn target_mg_n(&self, p: &Plant) -> f64 {
        match &p.organs {
            Some(o) => {
                o.leaf_mol_c * self.leaf_mg_n_per_mol_c
                    + o.root_mol_c * self.root_mg_n_per_mol_c
                    + o.wood_mol_c * self.wood_mg_n_per_mol_c
            }
            None => p.structural_mol_c * self.leaf_mg_n_per_mol_c * 0.25,
        }
    }

    /// Perform stoichiometric N fixation and root mineral-N uptake, updating `bio_state.nitrogen_factor`
    /// while preserving exact whole-milligram nitrogen conservation.
    pub(super) fn advance(
        &self,
        w: &World,
        next: &mut State,
        step_seconds: i64,
        gross_by_plant: &[f64],
    ) -> Result<()> {
        let dt_days = step_seconds as f64 / 86400.0;
        if dt_days <= 0.0 {
            return Ok(());
        }
        let mut nitrogen = next.nitrogen.take();
        for (idx, p) in next.plants.iter_mut().enumerate() {
            let target = self.target_mg_n(p);
            let deficit = (target - p.tracked_mg_n as f64).max(0.0);

            // 1. Symbiotic atmospheric N fixation (legume nurse trees).
            let fix_rate = self.fixer_rate(p);
            let gross = gross_by_plant.get(idx).copied().unwrap_or(0.0);
            if fix_rate > 0.0 && gross > 0.0 && deficit > 0.0 {
                let fixed = (gross * fix_rate).min(deficit).floor() as u64;
                if fixed > 0 {
                    let n = nitrogen.get_or_insert_with(Nitrogen::default);
                    p.tracked_mg_n = p
                        .tracked_mg_n
                        .checked_add(fixed)
                        .ok_or(Error::Invalid("plant nitrogen overflow"))?;
                    n.fixed_mg_n = n
                        .fixed_mg_n
                        .checked_add(fixed)
                        .ok_or(Error::Invalid("fixed nitrogen overflow"))?;
                }
            }

            // 2. Root uptake from cell surface mineral N pool.
            let rem_deficit = (target - p.tracked_mg_n as f64).max(0.0);
            let root_c = p
                .organs
                .as_ref()
                .map_or(p.structural_mol_c * 0.25, |o| o.root_mol_c)
                .max(0.05);
            let cap = root_c * self.max_uptake_mg_n_per_mol_root_day * dt_days;
            let want = rem_deficit.min(cap).floor() as u64;
            if want > 0
                && let Some(n) = nitrogen.as_mut()
            {
                let key = w.litter_key(p)?;
                if let Some(pool) = n.surface.get_mut(&key) {
                    let taken = want.min(pool.mineral_mg_n);
                    if taken > 0 {
                        pool.mineral_mg_n -= taken;
                        p.tracked_mg_n = p
                            .tracked_mg_n
                            .checked_add(taken)
                            .ok_or(Error::Invalid("plant nitrogen overflow"))?;
                        n.uptake_mg_n = n
                            .uptake_mg_n
                            .checked_add(taken)
                            .ok_or(Error::Invalid("uptake nitrogen overflow"))?;
                    }
                }
            }

            // 3. Update foliar nitrogen sufficiency factor.
            let ratio = if target > 1e-6 {
                (p.tracked_mg_n as f64 / target).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let factor =
                self.min_photosynthesis_factor + (1.0 - self.min_photosynthesis_factor) * ratio;
            let bio = p.bio_state.get_or_insert_with(BioState::opening);
            bio.nitrogen_factor = factor.clamp(self.min_photosynthesis_factor, 1.0);
        }
        next.nitrogen = nitrogen;
        Ok(())
    }
}

fn default_regrowth_rate_per_year() -> f64 {
    0.35
}
fn default_wall_clearance_m() -> f64 {
    0.25
}
fn default_neighbour_gap_m() -> f64 {
    0.30
}
fn default_shade_avoidance_strength() -> f64 {
    0.20
}

/// Dynamic crown growth, post-pruning regrowth, building/neighbour crown-shyness, and
/// shade-avoidance stem slenderness.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrownPlasticity {
    pub model: String,
    pub provenance: String,
    /// Annual relaxation rate (yr⁻¹) of surveyed crown reaches toward biomechanical target radius.
    #[serde(default = "default_regrowth_rate_per_year")]
    pub regrowth_rate_per_year: f64,
    /// Minimum horizontal clearance (m) kept from solid buildings/walls overlapping the crown.
    #[serde(default = "default_wall_clearance_m")]
    pub wall_clearance_m: f64,
    /// Minimum crown-shyness gap (m) kept from adjacent tree crowns.
    #[serde(default = "default_neighbour_gap_m")]
    pub neighbour_gap_m: f64,
    /// Fractional height-to-wood slenderness boost under chronic lateral shading (`light_share_ema → 0`).
    #[serde(default = "default_shade_avoidance_strength")]
    pub shade_avoidance_strength: f64,
}

impl CrownPlasticity {
    pub fn validate(&self) -> Result<()> {
        if self.model != CROWN_PLASTICITY_MODEL
            || self.provenance.trim().is_empty()
            || !self.regrowth_rate_per_year.is_finite()
            || !(0.0..=5.0).contains(&self.regrowth_rate_per_year)
            || !self.wall_clearance_m.is_finite()
            || self.wall_clearance_m < 0.0
            || !self.neighbour_gap_m.is_finite()
            || self.neighbour_gap_m < 0.0
            || !self.shade_avoidance_strength.is_finite()
            || !(0.0..=1.0).contains(&self.shade_avoidance_strength)
        {
            return Err(Error::Invalid("crown plasticity parameters"));
        }
        Ok(())
    }

    /// Shade-avoidance height-growth multiplier (`>= 1.0`) for laterally shaded stems.
    /// An unshaded crown still self-shades its own interior foliage (mean light share ~0.65),
    /// so photomorphic elongation activates only when crown-mean light drops below 0.65.
    pub(super) fn slenderness_factor(&self, p: &Plant) -> f64 {
        if self.shade_avoidance_strength <= 0.0 {
            return 1.0;
        }
        let light_ema = p.bio_state.as_ref().map_or(1.0, |b| b.light_share_ema);
        const OPEN_CROWN_SHARE: f64 = 0.65;
        let shade = ((OPEN_CROWN_SHARE - light_ema) / OPEN_CROWN_SHARE).clamp(0.0, 1.0);
        1.0 + self.shade_avoidance_strength * shade
    }

    /// Advance surveyed crowns toward biomechanical target radius while respecting solid
    /// building boundaries and neighbour crown-shyness. Uses `Arc::make_mut` so fork/rewind
    /// isolation is preserved.
    pub(super) fn advance(
        &self,
        w: &World,
        next: &mut State,
        step_seconds: i64,
        grew_wood: &[bool],
    ) -> Result<()> {
        if self.regrowth_rate_per_year <= 0.0 || step_seconds <= 0 {
            return Ok(());
        }
        let dt_yr = step_seconds as f64 / (365.25 * 86400.0);
        let relax = 1.0 - (-self.regrowth_rate_per_year * dt_yr).exp();
        if relax <= 0.0 {
            return Ok(());
        }

        // Snapshot positions, heights, and current cardinal reaches for neighbour shyness checks.
        let snapshot: Vec<(PlantId, f64, f64, f64, f64, f64)> = next
            .plants
            .iter()
            .map(|p| {
                let r = p
                    .crown_survey
                    .as_ref()
                    .map(|c| 0.25 * (c.north_m + c.east_m + c.south_m + c.west_m))
                    .unwrap_or_else(|| {
                        p.organs.as_ref().map_or(0.5, |o| {
                            (o.foliated_crown_projection_m2 / std::f64::consts::PI).sqrt()
                        })
                    });
                let ground = p.ground_up_m.unwrap_or(0.0);
                let base = ground
                    + p.crown_survey
                        .as_ref()
                        .map_or(0.3 * p.height_m, |c| c.clearance_m);
                (p.id, p.east_m, p.north_m, ground + p.height_m, base, r)
            })
            .collect();

        let mut building_aabbs: Vec<([f64; 3], [f64; 3])> = w
            .garden
            .geometry()
            .map_or(&[][..], |g| g.buildings.as_slice())
            .iter()
            .map(|b| b.aabb())
            .collect();
        for c in &next.construction {
            if let Some(&[mut bx0, mut by0]) = c.prism.footprint_en_m.first() {
                let (mut bx1, mut by1) = (bx0, by0);
                for &[ex, ny] in &c.prism.footprint_en_m[1..] {
                    bx0 = bx0.min(ex);
                    bx1 = bx1.max(ex);
                    by0 = by0.min(ny);
                    by1 = by1.max(ny);
                }
                building_aabbs.push(([bx0, by0, c.prism.base_up_m], [bx1, by1, c.prism.top_up_m]));
            }
        }

        for (idx, p) in next.plants.iter_mut().enumerate() {
            if !grew_wood.get(idx).copied().unwrap_or(false) {
                continue;
            }
            let Some(survey_arc) = p.crown_survey.as_mut() else {
                continue;
            };
            let proj = p
                .organs
                .as_ref()
                .map_or(p.leaf_area_m2 / 3.0, |o| o.foliated_crown_projection_m2)
                .max(0.1);
            let r_target = (proj / std::f64::consts::PI).sqrt().max(0.2);

            // Compute maximum unobstructed reach in each cardinal direction [N, E, S, W].
            let mut max_reach = [r_target; 4];
            let ground = p.ground_up_m.unwrap_or(0.0);
            let z_lo = ground + survey_arc.clearance_m;
            let z_hi = ground + p.height_m;
            let pe = p.east_m;
            let pn = p.north_m;

            for &([bx0, by0, bz0], [bx1, by1, bz1]) in &building_aabbs {
                if bz1 <= z_lo || bz0 >= z_hi {
                    continue;
                }
                // Building overlaps crown elevation; check cardinal corridors.
                if pe + r_target > bx0 && pe - r_target < bx1 {
                    if by0 > pn {
                        max_reach[0] =
                            max_reach[0].min((by0 - pn - self.wall_clearance_m).max(0.1));
                    } else if by1 < pn {
                        max_reach[2] =
                            max_reach[2].min((pn - by1 - self.wall_clearance_m).max(0.1));
                    }
                }
                if pn + r_target > by0 && pn - r_target < by1 {
                    if bx0 > pe {
                        max_reach[1] =
                            max_reach[1].min((bx0 - pe - self.wall_clearance_m).max(0.1));
                    } else if bx1 < pe {
                        max_reach[3] =
                            max_reach[3].min((pe - bx1 - self.wall_clearance_m).max(0.1));
                    }
                }
            }

            // Neighbour crown-shyness in each cardinal quadrant.
            for &(oid, oe, on, oh, obase, orad) in &snapshot {
                if oid == p.id || oh <= z_lo || obase >= z_hi {
                    continue;
                }
                let de = oe - pe;
                let dn = on - pn;
                let dist = de.hypot(dn);
                if dist <= 1e-6 || dist > r_target + orad + self.neighbour_gap_m {
                    continue;
                }
                let allowed = ((dist - self.neighbour_gap_m) * 0.5)
                    .max(dist - orad - self.neighbour_gap_m)
                    .max(0.1);
                if dn.abs() >= de.abs() {
                    if dn > 0.0 {
                        max_reach[0] = max_reach[0].min(allowed);
                    } else {
                        max_reach[2] = max_reach[2].min(allowed);
                    }
                } else if de > 0.0 {
                    max_reach[1] = max_reach[1].min(allowed);
                } else {
                    max_reach[3] = max_reach[3].min(allowed);
                }
            }

            let c = Arc::make_mut(survey_arc);
            let step_toward = |cur: f64, tgt: f64| {
                if tgt > cur {
                    cur + relax * (tgt - cur)
                } else {
                    cur
                }
            };
            c.north_m = step_toward(c.north_m, max_reach[0]);
            c.east_m = step_toward(c.east_m, max_reach[1]);
            c.south_m = step_toward(c.south_m, max_reach[2]);
            c.west_m = step_toward(c.west_m, max_reach[3]);
            // Keep clearance strictly below height.
            if c.clearance_m >= p.height_m {
                c.clearance_m = (0.5 * p.height_m).max(0.0);
            }
        }
        Ok(())
    }
}
