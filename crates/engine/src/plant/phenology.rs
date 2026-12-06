//! Prescribed day-length crossing leaf pulses (`photoperiod-leaf-pulses`).
//!
//! Sources: Borchert & Rivera (2001) photoperiodic bud break; Lubke, Corrêa & Filippi (2021).
//! Limits: static form-level crossings and instantaneous mass transfers without temperature or
//! moisture gating; thresholds and fractions are scenario inputs, not calibrated calendars.
use super::*;
use crate::solar::DaylightConvention;

pub const PHOTOPERIOD_MODEL: &str = "photoperiod-leaf-pulses";

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Photoperiod {
    model: String,
    convention: DaylightConvention,
    forms: Vec<Form>,
    shortening_hours: f64,
    lengthening_hours: f64,
    shed_leaf_fraction: f64,
    flush_reserve_fraction: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeasonalTransfer {
    pub plant: PlantId,
    pub sample_utc_s: Tick,
    pub daylight_hours: f64,
    #[serde(flatten)]
    pub movement: LeafMovement,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "process", rename_all = "snake_case")]
pub enum LeafMovement {
    Shed {
        litter_mol_c: f64,
        litter_mg_n: u64,
    },
    Flush {
        reserve_spent_mol_c: f64,
        leaf_built_mol_c: f64,
        respiration_mol_c: f64,
    },
}

impl Photoperiod {
    pub(super) fn validate(&self) -> Result<()> {
        if self.model != PHOTOPERIOD_MODEL
            || self.forms.is_empty()
            || self.forms.len() > 6
            || self
                .forms
                .iter()
                .enumerate()
                .any(|(i, f)| self.forms[..i].contains(f))
            || ![self.shortening_hours, self.lengthening_hours]
                .iter()
                .all(|v| (0. ..=24.).contains(v))
            || ![self.shed_leaf_fraction, self.flush_reserve_fraction]
                .iter()
                .all(|v| (0. ..=1.).contains(v))
        {
            return Err(Error::Invalid("photoperiod response parameters"));
        }
        Ok(())
    }
    pub(super) fn apply_at_noon(
        &self,
        world: &World,
        noon: Tick,
        s: &mut State,
        allocation: &organs::Allocation,
    ) -> Result<()> {
        let site = world.garden.site();
        let hours = site.daylight_hours(noon, self.convention)?;
        let previous = site.daylight_hours(Tick(noon.0 - 86400), self.convention)?;
        let shed = previous > self.shortening_hours && hours <= self.shortening_hours;
        let flush = previous < self.lengthening_hours && hours >= self.lengthening_hours;
        if !(shed || flush) {
            return Ok(());
        }
        for p in &mut s.plants {
            if !self.forms.contains(&p.form) {
                continue;
            }
            let movement = if shed {
                let (c, n) = p.shed_leaves(
                    self.shed_leaf_fraction,
                    &mut s.nitrogen,
                    world.litter_key(p)?,
                    world.scenario.leaf_decay.is_some(),
                )?;
                LeafMovement::Shed {
                    litter_mol_c: c,
                    litter_mg_n: n,
                }
            } else {
                let limit = p.reserve_mol_c * self.flush_reserve_fraction;
                let (spent, built, respired) = p.flush_leaves(
                    limit,
                    allocation,
                    world.scenario.allometric_growth.as_ref(),
                    &mut s.budget,
                )?;
                LeafMovement::Flush {
                    reserve_spent_mol_c: spent,
                    leaf_built_mol_c: built,
                    respiration_mol_c: respired,
                }
            };
            s.seasonal_transfers.push(SeasonalTransfer {
                plant: p.id,
                sample_utc_s: noon,
                daylight_hours: hours,
                movement,
            });
        }
        Ok(())
    }
}

impl process::Process for Photoperiod {
    fn id(&self) -> &'static str {
        PHOTOPERIOD_MODEL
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
            process::StateField::Plants,
            process::StateField::OrganAllocation,
        ]
    }

    fn declares_state(&self) -> &'static [process::StateField] {
        &[
            process::StateField::Plants,
            process::StateField::SurfacePools,
            process::StateField::SeasonalTransfers,
            process::StateField::Budget,
        ]
    }

    fn conserves(&self) -> &'static [process::ConservedQuantity] {
        &[
            process::ConservedQuantity::Carbon,
            process::ConservedQuantity::Nitrogen,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(PHOTOPERIOD_MODEL, checksum(include_bytes!("phenology.rs")))])
    }

    fn on_step_start(&self, state: &mut State) {
        state.seasonal_transfers.clear();
    }

    fn step(&self, ctx: &mut process::ProcessContext<'_>, state: &mut State) -> Result<()> {
        let world = ctx.world();
        let Some(allocation) = &world.scenario.organ_allocation else {
            return Ok(());
        };
        self.apply_at_noon(world, ctx.window().sample_at, state, allocation)
    }
}
