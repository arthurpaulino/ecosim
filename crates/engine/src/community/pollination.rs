//! Count distinct flower cohorts once, using the living population at exposure time.
use super::*;
use std::collections::BTreeSet;

pub const POLLINATION_MODEL: &str = "flower-exposure";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    start: Tick,
    end: Tick,
}

impl Window {
    fn contains(&self, t: Tick) -> bool {
        self.start <= t && t < self.end
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FruitCount {
    pub fruits: u32,
    pub flowers: u32,
}

impl FruitCount {
    pub fn fraction(self) -> Result<f64> {
        if self.flowers == 0 || self.fruits > self.flowers {
            return Err(Error::Invalid("fruit-set counts"));
        }
        Ok(f64::from(self.fruits) / f64::from(self.flowers))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandCalibration {
    provenance: String,
    self_pollination: FruitCount,
    cross_pollination: FruitCount,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compatibility {
    Uncharacterized,
    Compatible,
    Incompatible,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pollen {
    donor: Donor,
    shedding: Window,
    compatibility: Compatibility,
}

/// A local donor remains subject to management. Off-site cross pollen has
/// a source description and can originate from more than one plant.
#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Donor {
    Local(PlantId),
    External { external_cross_source: String },
}

impl Donor {
    fn local(&self) -> Option<PlantId> {
        match self {
            Self::Local(id) => Some(*id),
            Self::External { .. } => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum Exposure {
    Hand {
        pollen: Pollen,
    },
    Visit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        population: Option<u32>,
        guild: String,
        activity: Window,
    },
    VectorTransfer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        population: Option<u32>,
        guild: String,
        activity: Window,
        pollen: Pollen,
    },
}

impl Exposure {
    fn vector(&self) -> Option<(&str, &Window)> {
        match self {
            Self::Hand { .. } => None,
            Self::Visit {
                guild, activity, ..
            }
            | Self::VectorTransfer {
                guild, activity, ..
            } => Some((guild, activity)),
        }
    }
    fn population(&self) -> Option<u32> {
        match self {
            Self::Hand { .. } => None,
            Self::Visit { population, .. } | Self::VectorTransfer { population, .. } => *population,
        }
    }
    fn pollen(&self) -> Option<&Pollen> {
        match self {
            Self::Visit { .. } => None,
            Self::Hand { pollen } | Self::VectorTransfer { pollen, .. } => Some(pollen),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cohort {
    id: u32,
    recipient: PlantId,
    flowers: u32,
    receptive: Window,
    at: Tick,
    exposure: Exposure,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pollination {
    model: String,
    taxon: String,
    provenance: String,
    hand_calibration: Option<HandCalibration>,
    cohorts: Vec<Cohort>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExposureStatus {
    RecipientAbsent,
    Unreceptive,
    InactiveVector,
    VectorAbsent,
    VisitOnly,
    DonorAbsent,
    NoFreshPollen,
    Incompatible,
    PollenTransferred,
}

#[derive(Debug, Clone, Serialize)]
pub struct FlowerOutcome {
    pub cohort: u32,
    pub at: Tick,
    pub recipient: PlantId,
    pub flowers: u32,
    pub status: ExposureStatus,
    /// Expected eventual fruit set for this whole cohort, when the assay has support.
    pub expected_fruits: Option<f64>,
}

impl Pollination {
    pub(super) fn names_plant(&self, id: PlantId) -> bool {
        self.cohorts.iter().any(|c| {
            c.recipient == id || c.exposure.pollen().and_then(|p| p.donor.local()) == Some(id)
        })
    }
    pub(super) fn crop_exposures(&self) -> impl Iterator<Item = (u32, (PlantId, Tick, bool))> + '_ {
        self.cohorts.iter().map(|c| {
            (
                c.id,
                (
                    c.recipient,
                    c.at,
                    c.exposure
                        .pollen()
                        .is_some_and(|p| p.compatibility == Compatibility::Compatible),
                ),
            )
        })
    }
    pub(super) fn check_plants(&self, ids: &BTreeSet<PlantId>) -> Result<()> {
        if self.cohorts.iter().any(|c| {
            !ids.contains(&c.recipient)
                || c.exposure
                    .pollen()
                    .and_then(|p| p.donor.local())
                    .is_some_and(|id| !ids.contains(&id))
        }) {
            return Err(Error::Invalid(
                "flower cohort needs a declared recipient and pollen donor",
            ));
        }
        Ok(())
    }
    pub(super) fn prepare(
        &mut self,
        start: Tick,
        end: Tick,
        plants: &BTreeSet<PlantId>,
        habitat: Option<&fauna::HabitatMovement>,
    ) -> Result<()> {
        self.check_plants(plants)?;
        if self.model != POLLINATION_MODEL
            || self.taxon.trim().is_empty()
            || self.provenance.trim().is_empty()
            || self.cohorts.is_empty()
            || self.cohorts.len() > 16384
        {
            return Err(Error::Invalid(
                "flower exposure model, taxon, provenance or cohort count",
            ));
        }
        if let Some(c) = &self.hand_calibration {
            if c.provenance.trim().is_empty() {
                return Err(Error::Invalid("hand treatment calibration provenance"));
            }
            c.self_pollination.fraction()?;
            c.cross_pollination.fraction()?;
        }
        let mut ids = BTreeSet::new();
        for c in &self.cohorts {
            if let Some(id) = c.exposure.population()
                && !habitat.is_some_and(|h| h.has_population(id))
            {
                return Err(Error::Invalid("unknown pollinator population"));
            }
            if c.at < start
                || c.at >= end
                || c.receptive.end <= c.receptive.start
                || c.flowers == 0
                || !ids.insert(c.id)
            {
                return Err(Error::Invalid(
                    "invalid flower cohort, plant, window or exposure time",
                ));
            }
            if c.exposure.vector().is_some_and(|(guild, window)| {
                guild.trim().is_empty() || window.end <= window.start
            }) {
                return Err(Error::Invalid("flower visitor identity or activity window"));
            }
            if let Some(pollen) = c.exposure.pollen() {
                if pollen.shedding.end <= pollen.shedding.start {
                    return Err(Error::Invalid("pollen donor or shedding window"));
                }
                if let Donor::External {
                    external_cross_source,
                } = &pollen.donor
                    && external_cross_source.trim().is_empty()
                {
                    return Err(Error::Invalid("external cross pollen requires a source"));
                }
            }
        }
        self.cohorts.sort_unstable_by_key(|c| (c.at.0, c.id));
        Ok(())
    }

    pub(super) fn assess(
        &self,
        from: Tick,
        next: &mut State,
        habitat: Option<&fauna::HabitatMovement>,
    ) -> Result<()> {
        let present = |id| next.plants.binary_search_by_key(&id, |p| p.id).is_ok();
        let first = self.cohorts.partition_point(|c| c.at < from);
        next.flower_outcomes.clear();
        for c in self.cohorts[first..].iter().take_while(|c| c.at < next.at) {
            let vector_present = c.exposure.population().is_none_or(|id| {
                let Ok(i) = next.plants.binary_search_by_key(&c.recipient, |p| p.id) else {
                    return false;
                };
                let plant = &next.plants[i];
                habitat
                    .and_then(|h| h.patch_at(plant.east_m, plant.north_m))
                    .and_then(|patch| next.fauna.get(&id)?.in_patch.get(&patch))
                    .is_some_and(|n| *n > 0)
            });
            let status = c.status(present, vector_present);
            let expected_fruits = match (&self.hand_calibration, &c.exposure, status) {
                (Some(fit), Exposure::Hand { pollen }, ExposureStatus::PollenTransferred)
                    if pollen.compatibility == Compatibility::Uncharacterized =>
                {
                    let observed = if pollen.donor.local() == Some(c.recipient) {
                        fit.self_pollination
                    } else {
                        fit.cross_pollination
                    };
                    Some(f64::from(c.flowers) * observed.fraction()?)
                }
                _ => None,
            };
            next.flower_outcomes.push(FlowerOutcome {
                cohort: c.id,
                at: c.at,
                recipient: c.recipient,
                flowers: c.flowers,
                status,
                expected_fruits,
            });
        }
        Ok(())
    }
}

impl Cohort {
    fn status(&self, present: impl Fn(PlantId) -> bool, vector_present: bool) -> ExposureStatus {
        if !present(self.recipient) {
            return ExposureStatus::RecipientAbsent;
        }
        if !self.receptive.contains(self.at) {
            return ExposureStatus::Unreceptive;
        }
        if self
            .exposure
            .vector()
            .is_some_and(|(_, w)| !w.contains(self.at))
        {
            return ExposureStatus::InactiveVector;
        }
        if !vector_present {
            return ExposureStatus::VectorAbsent;
        }
        let Some(pollen) = self.exposure.pollen() else {
            return ExposureStatus::VisitOnly;
        };
        if pollen.donor.local().is_some_and(|id| !present(id)) {
            return ExposureStatus::DonorAbsent;
        }
        if !pollen.shedding.contains(self.at) {
            return ExposureStatus::NoFreshPollen;
        }
        if pollen.compatibility == Compatibility::Incompatible {
            return ExposureStatus::Incompatible;
        }
        ExposureStatus::PollenTransferred
    }
}
