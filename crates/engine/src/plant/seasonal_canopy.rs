//! Plant-specific seasonal canopy loss and regrowth (`seasonal-canopy`).
//!
//! Runs daily at local mean noon on the `Process` bus (`plant_id > leaf_profile > form`):
//! - `cold_deciduous`: smoothed local-noon air temperature hysteresis.
//! - `drought_deciduous`: root-zone relative soil wetness hysteresis.
//! - `radiation_flush`: smoothed local-noon open-sky PPFD hysteresis for tropical sunlit dry-season
//!   leaf flush (Saleska et al. 2009; Restrepo-Coupe et al. 2013; evaluated at Amazon `BR-Sa3`).
//!
//! Limits: dormancy suppresses new leaf regrowth only (retained leaves keep photosynthesizing);
//! cold/drought trigger thresholds are scenario inputs rather than globally calibrated calendars.
use super::*;
use crate::solar::DaylightConvention;
use std::collections::{BTreeMap, BTreeSet};

pub const SEASONAL_CANOPY_MODEL: &str = "seasonal-canopy";

fn default_smoothing_days() -> f64 {
    7.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeasonalCanopyConfig {
    pub model: String,
    pub provenance: String,
    pub rules: Vec<SeasonalCanopyRule>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeasonalCanopyRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plant_id: Option<PlantId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_profile: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
    pub trigger: SeasonalCanopyTrigger,
    pub shed_leaf_fraction: f64,
    pub flush_reserve_fraction: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SeasonalCanopyTrigger {
    /// Cold-season deciduous rule driven by an exponential moving average of daily air
    /// temperature (°C) at local noon, with hysteresis (`flush_above_c > shed_below_c`).
    ColdDeciduous {
        shed_below_c: f64,
        flush_above_c: f64,
        #[serde(default = "default_smoothing_days")]
        smoothing_days: f64,
    },
    /// Dry-season / drought-deciduous rule driven by each plant's own root-zone relative
    /// soil wetness (water / capacity in `[0, 1]`), with hysteresis
    /// (`flush_above_wetness > shed_below_wetness`).
    DroughtDeciduous {
        shed_below_wetness: f64,
        flush_above_wetness: f64,
    },
    /// Radiation-driven evergreen leaf exchange (Wu et al. 2016): deep-rooted tropical
    /// evergreens flush new foliage during sunlit dry seasons (`ppfd_ema > flush_above_ppfd`)
    /// and shed aging foliage during cloudy wet seasons (`ppfd_ema < shed_below_ppfd`).
    RadiationFlush {
        shed_below_ppfd: f64,
        flush_above_ppfd: f64,
        #[serde(default = "default_smoothing_days")]
        smoothing_days: f64,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeasonalCanopyState {
    pub temp_ema_c: BTreeMap<usize, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ppfd_ema: BTreeMap<usize, f64>,
    pub dormant_plants: BTreeSet<u32>,
    pub cumulative_sheds: u64,
    pub cumulative_flushes: u64,
    pub last_sample_utc_s: i64,
}

impl SeasonalCanopyRule {
    pub fn validate(&self) -> Result<()> {
        let selectors = u8::from(self.plant_id.is_some())
            + u8::from(self.leaf_profile.is_some())
            + u8::from(self.form.is_some());
        if selectors != 1
            || !self.shed_leaf_fraction.is_finite()
            || !(0.0 < self.shed_leaf_fraction && self.shed_leaf_fraction <= 1.0)
            || !self.flush_reserve_fraction.is_finite()
            || !(0.0 < self.flush_reserve_fraction && self.flush_reserve_fraction <= 1.0)
        {
            return Err(Error::Invalid("seasonal canopy rule selector or fractions"));
        }
        match self.trigger {
            SeasonalCanopyTrigger::ColdDeciduous {
                shed_below_c,
                flush_above_c,
                smoothing_days,
            } => {
                if !shed_below_c.is_finite()
                    || !flush_above_c.is_finite()
                    || !smoothing_days.is_finite()
                    || flush_above_c <= shed_below_c
                    || !(1.0..=90.0).contains(&smoothing_days)
                {
                    return Err(Error::Invalid("cold-deciduous seasonal canopy thresholds"));
                }
            }
            SeasonalCanopyTrigger::DroughtDeciduous {
                shed_below_wetness,
                flush_above_wetness,
            } => {
                if !shed_below_wetness.is_finite()
                    || !flush_above_wetness.is_finite()
                    || !(0.0..=1.0).contains(&shed_below_wetness)
                    || !(0.0..=1.0).contains(&flush_above_wetness)
                    || flush_above_wetness <= shed_below_wetness
                {
                    return Err(Error::Invalid(
                        "drought-deciduous seasonal canopy thresholds",
                    ));
                }
            }
            SeasonalCanopyTrigger::RadiationFlush {
                shed_below_ppfd,
                flush_above_ppfd,
                smoothing_days,
            } => {
                if !shed_below_ppfd.is_finite()
                    || !flush_above_ppfd.is_finite()
                    || !smoothing_days.is_finite()
                    || shed_below_ppfd < 0.0
                    || flush_above_ppfd <= shed_below_ppfd
                    || !(1.0..=90.0).contains(&smoothing_days)
                {
                    return Err(Error::Invalid("radiation-flush seasonal canopy thresholds"));
                }
            }
        }
        Ok(())
    }

    pub fn kind_label(&self) -> &'static str {
        match self.trigger {
            SeasonalCanopyTrigger::ColdDeciduous { .. } => "cold_deciduous",
            SeasonalCanopyTrigger::DroughtDeciduous { .. } => "drought_deciduous",
            SeasonalCanopyTrigger::RadiationFlush { .. } => "radiation_flush",
        }
    }
}

impl SeasonalCanopyConfig {
    pub fn validate(&self, has_organs: bool) -> Result<()> {
        if self.model != SEASONAL_CANOPY_MODEL
            || self.provenance.trim().is_empty()
            || self.rules.is_empty()
            || self.rules.len() > 1024
        {
            return Err(Error::Invalid("seasonal canopy configuration"));
        }
        if !has_organs {
            return Err(Error::Invalid(
                "seasonal-canopy requires organ_allocation (living-garden)",
            ));
        }
        let mut seen_plants = BTreeSet::new();
        let mut seen_profiles = BTreeSet::new();
        let mut seen_forms = BTreeSet::new();
        for rule in &self.rules {
            rule.validate()?;
            if let Some(id) = rule.plant_id
                && !seen_plants.insert(id.0)
            {
                return Err(Error::Invalid("duplicate plant_id in seasonal_canopy"));
            }
            if let Some(profile) = rule.leaf_profile
                && !seen_profiles.insert(profile)
            {
                return Err(Error::Invalid("duplicate leaf_profile in seasonal_canopy"));
            }
            if let Some(form) = rule.form
                && !seen_forms.insert(form)
            {
                return Err(Error::Invalid("duplicate form in seasonal_canopy"));
            }
        }
        Ok(())
    }

    /// Resolve the highest-precedence seasonal rule matching a plant (`plant_id > leaf_profile > form`).
    pub fn rule_for_plant(
        &self,
        id: PlantId,
        leaf_profile: Option<u32>,
        form: Form,
    ) -> Option<(usize, &SeasonalCanopyRule)> {
        if let Some(hit) = self
            .rules
            .iter()
            .enumerate()
            .find(|(_, r)| r.plant_id == Some(id))
        {
            return Some(hit);
        }
        if let Some(profile) = leaf_profile
            && let Some(hit) = self
                .rules
                .iter()
                .enumerate()
                .find(|(_, r)| r.leaf_profile == Some(profile))
        {
            return Some(hit);
        }
        self.rules
            .iter()
            .enumerate()
            .find(|(_, r)| r.form == Some(form))
    }
}

/// Fast check used by `allometric_growth` and inspection helpers to test whether a plant
/// is currently held in seasonal canopy dormancy.
pub fn is_plant_dormant_in(
    process_states: &BTreeMap<String, serde_json::Value>,
    id: PlantId,
) -> bool {
    let Some(val) = process_states.get(SEASONAL_CANOPY_MODEL) else {
        return false;
    };
    val.get("dormant_plants")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| arr.iter().any(|x| x.as_u64() == Some(u64::from(id.0))))
}

pub fn is_plant_dormant(state: &State, id: PlantId) -> bool {
    is_plant_dormant_in(&state.process_states, id)
}

/// Root-zone relative soil wetness in `[0, 1]` for a single plant, weighted by its root shares.
fn plant_root_zone_wetness(world: &World, state: &State, plant: &Plant) -> f64 {
    let (water, capacity): (&[f64], &[f64]) = match (&state.physical_water_m3, &world.mesh) {
        (Some(phys), Some(mesh)) => (phys.as_slice(), mesh.capacities()),
        _ => (state.soil_m3.as_slice(), world.capacity.as_slice()),
    };
    if plant.root_access.is_empty() {
        let idx = plant.cell.0 as usize;
        let cap = capacity.get(idx).copied().unwrap_or(0.0);
        let w = water.get(idx).copied().unwrap_or(0.0);
        return if cap > 0.0 {
            (w / cap).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    let mut weighted_sum = 0.0;
    let mut parts_sum = 0.0;
    for access in &plant.root_access {
        let idx = access.store as usize;
        let cap = capacity.get(idx).copied().unwrap_or(0.0);
        let w = water.get(idx).copied().unwrap_or(0.0);
        if cap > 0.0 && access.parts > 0 {
            let weight = f64::from(access.parts);
            weighted_sum += weight * (w / cap).clamp(0.0, 1.0);
            parts_sum += weight;
        }
    }
    if parts_sum > 0.0 {
        (weighted_sum / parts_sum).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub struct SeasonalCanopyProcess {
    config: SeasonalCanopyConfig,
}

impl SeasonalCanopyProcess {
    pub fn new(config: SeasonalCanopyConfig) -> Self {
        Self { config }
    }
}

impl process::Process for SeasonalCanopyProcess {
    fn id(&self) -> &'static str {
        SEASONAL_CANOPY_MODEL
    }

    fn phase(&self) -> process::ProcessPhase {
        process::ProcessPhase::BiogeochemistryAndLandscape
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> process::ProcessClock {
        process::ProcessClock::DailyLocalNoon
    }

    fn reads(&self) -> &'static [process::StateField] {
        &[
            process::StateField::Site,
            process::StateField::Weather,
            process::StateField::Plants,
            process::StateField::SoilWater,
            process::StateField::OrganAllocation,
            process::StateField::SurfacePools,
            process::StateField::ProcessState,
        ]
    }

    fn declares_state(&self) -> &'static [process::StateField] {
        &[
            process::StateField::Plants,
            process::StateField::SurfacePools,
            process::StateField::SeasonalTransfers,
            process::StateField::Budget,
            process::StateField::ProcessState,
        ]
    }

    fn conserves(&self) -> &'static [process::ConservedQuantity] {
        &[
            process::ConservedQuantity::Carbon,
            process::ConservedQuantity::Nitrogen,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(
            SEASONAL_CANOPY_MODEL,
            checksum(include_bytes!("seasonal_canopy.rs")),
        )])
    }

    fn on_step_start(&self, state: &mut State) {
        state.seasonal_transfers.clear();
    }

    fn step(&self, ctx: &mut process::ProcessContext<'_>, state: &mut State) -> Result<()> {
        let world = ctx.world();
        let Some(allocation) = &world.scenario.organ_allocation else {
            return Ok(());
        };
        let noon = ctx.window().sample_at;
        let daylight_hours = world
            .garden
            .site()
            .daylight_hours(noon, DaylightConvention::StandardSunriseSunset)?;

        let mut tracker: SeasonalCanopyState = state
            .process_states
            .get(SEASONAL_CANOPY_MODEL)
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();

        // Read daily air temperature if any cold-deciduous rule is active.
        let needs_temp = self
            .config
            .rules
            .iter()
            .any(|r| matches!(r.trigger, SeasonalCanopyTrigger::ColdDeciduous { .. }));
        let air_temp_c = if needs_temp {
            let cond = ctx.garden()?.conditions(noon)?;
            let air = cond.weather_interval().air.ok_or(Error::Invalid(
                "cold-deciduous rule requires air temperature",
            ))?;
            let dry_bulb_k = air.dry_bulb_k.ok_or(Error::Invalid(
                "cold-deciduous rule requires dry-bulb temperature",
            ))?;
            Some(dry_bulb_k - 273.15)
        } else {
            None
        };

        // Update exponential moving average once per cold-deciduous rule per day.
        if let Some(temp_c) = air_temp_c {
            for (idx, rule) in self.config.rules.iter().enumerate() {
                if let SeasonalCanopyTrigger::ColdDeciduous { smoothing_days, .. } = rule.trigger {
                    let alpha = 1.0 / smoothing_days;
                    let ema = match tracker.temp_ema_c.get(&idx).copied() {
                        Some(prev) => prev + alpha * (temp_c - prev),
                        None => temp_c,
                    };
                    tracker.temp_ema_c.insert(idx, ema);
                }
            }
        }

        // Read daily noon open PPFD if any radiation-flush rule is active.
        let needs_ppfd = self
            .config
            .rules
            .iter()
            .any(|r| matches!(r.trigger, SeasonalCanopyTrigger::RadiationFlush { .. }));
        if needs_ppfd {
            let cond = ctx.garden()?.conditions(noon)?;
            let ppfd = cond.open_ppfd();
            for (idx, rule) in self.config.rules.iter().enumerate() {
                if let SeasonalCanopyTrigger::RadiationFlush { smoothing_days, .. } = rule.trigger {
                    let alpha = 1.0 / smoothing_days;
                    let ema = match tracker.ppfd_ema.get(&idx).copied() {
                        Some(prev) => prev + alpha * (ppfd - prev),
                        None => ppfd,
                    };
                    tracker.ppfd_ema.insert(idx, ema);
                }
            }
        }

        // Prune dormant flags for plants that no longer exist on this branch.
        let live_ids: BTreeSet<u32> = state.plants.iter().map(|p| p.id.0).collect();
        tracker.dormant_plants.retain(|id| live_ids.contains(id));

        // Precompute root-zone wetness for each plant before borrowing `state.plants` mutably.
        let wetness_by_index: Vec<f64> = state
            .plants
            .iter()
            .map(|p| plant_root_zone_wetness(world, state, p))
            .collect();

        let track_leaf_litter = world.scenario.leaf_decay.is_some();
        let mut nitrogen = state.nitrogen.take();
        let mut transfers = Vec::new();
        for (idx, plant) in state.plants.iter_mut().enumerate() {
            let Some((rule_idx, rule)) =
                self.config
                    .rule_for_plant(plant.id, plant.leaf_profile, plant.form)
            else {
                continue;
            };
            let dormant = tracker.dormant_plants.contains(&plant.id.0);
            let (should_shed, should_flush) = match rule.trigger {
                SeasonalCanopyTrigger::ColdDeciduous {
                    shed_below_c,
                    flush_above_c,
                    ..
                } => {
                    let ema = tracker.temp_ema_c.get(&rule_idx).copied().unwrap_or(20.0);
                    (
                        !dormant && ema < shed_below_c,
                        dormant && ema > flush_above_c,
                    )
                }
                SeasonalCanopyTrigger::DroughtDeciduous {
                    shed_below_wetness,
                    flush_above_wetness,
                } => {
                    let wetness = wetness_by_index[idx];
                    (
                        !dormant && wetness < shed_below_wetness,
                        dormant && wetness > flush_above_wetness,
                    )
                }
                SeasonalCanopyTrigger::RadiationFlush {
                    shed_below_ppfd,
                    flush_above_ppfd,
                    ..
                } => {
                    let ema = tracker.ppfd_ema.get(&rule_idx).copied().unwrap_or(1000.0);
                    (
                        !dormant && ema < shed_below_ppfd,
                        dormant && ema > flush_above_ppfd,
                    )
                }
            };
            if should_shed {
                let (c, n) = plant.shed_leaves(
                    rule.shed_leaf_fraction,
                    &mut nitrogen,
                    world.litter_key(plant)?,
                    track_leaf_litter,
                )?;
                tracker.dormant_plants.insert(plant.id.0);
                tracker.cumulative_sheds += 1;
                transfers.push(SeasonalTransfer {
                    plant: plant.id,
                    sample_utc_s: noon,
                    daylight_hours,
                    movement: LeafMovement::Shed {
                        litter_mol_c: c,
                        litter_mg_n: n,
                    },
                });
            } else if should_flush {
                let limit = plant.reserve_mol_c * rule.flush_reserve_fraction;
                let (spent, built, respired) = plant.flush_leaves(
                    limit,
                    allocation,
                    world.scenario.allometric_growth.as_ref(),
                    &mut state.budget,
                )?;
                tracker.dormant_plants.remove(&plant.id.0);
                tracker.cumulative_flushes += 1;
                transfers.push(SeasonalTransfer {
                    plant: plant.id,
                    sample_utc_s: noon,
                    daylight_hours,
                    movement: LeafMovement::Flush {
                        reserve_spent_mol_c: spent,
                        leaf_built_mol_c: built,
                        respiration_mol_c: respired,
                    },
                });
            }
        }
        state.nitrogen = nitrogen;
        state.seasonal_transfers.extend(transfers);
        tracker.last_sample_utc_s = noon.0;
        state.process_states.insert(
            SEASONAL_CANOPY_MODEL.to_owned(),
            serde_json::to_value(&tracker)?,
        );
        Ok(())
    }
}
