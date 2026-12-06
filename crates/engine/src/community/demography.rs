//! Finite census intervals, survival scaling, and resource-limited maternal seed crops (`plant-demography`).
//!
//! Constant-hazard survival scaling follows Sheil et al. (1995); planted census references Gerber
//! et al. (2023, `doi:10.1590/0103-8478cr20220066`); germination microsites reference Silvera et al.
//! (2003); stand maturity thresholds follow Fitts et al. (2022).
//!
//! **Limits:** Prescribes interval hazards and reserve/N-funded seed crops; omits genetics and
//! within-interval mortality causes.
use super::*;
#[path = "demography/sources.rs"]
mod sources;
use sources::Mother;
use std::collections::{BTreeMap, BTreeSet};
pub const DEMOGRAPHY_MODEL: &str = "plant-demography";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Census {
    id: u32,
    start: Tick,
    at: Tick,
    members: Vec<PlantId>,
    survival: Survival,
    provenance: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
enum Survival {
    Interval(f64),
    Reference(crate::cohort::ReferenceSurvival),
    Observed(crate::cohort::ObservedSurvival),
}

impl Survival {
    fn validate(self, start: Tick) -> Result<()> {
        let p = match self {
            Self::Interval(p) => p,
            Self::Reference(r) => r.probability,
            Self::Observed(o) => o.reference_at(start)?.probability,
        };
        if !(0.0..=1.0).contains(&p) {
            return Err(Error::Invalid("census survival probability"));
        }
        Ok(())
    }
    fn for_member(self, start: Tick, at: Tick, planted: Tick) -> Result<Option<f64>> {
        let reference = match self {
            Self::Interval(p) => return Ok((planted <= start).then_some(p)),
            Self::Reference(r) => r,
            Self::Observed(o) => o.reference_at(start)?,
        };
        if planted >= at {
            return Ok(None);
        }
        let seconds = at.0.abs_diff(start.0.max(planted.0));
        Ok(Some(reference.over_seconds(seconds)?))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Crop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seed_taxon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    landings: Vec<Landing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requires_cohort: Option<u32>,
    lot: u32,
    at: Tick,
    mother: Mother,
    max_seeds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_seeds_per_stem: Option<u32>,
    mol_c_per_seed: f64,
    mg_n_per_seed: u32,
    construction_yield: f64,
    reserve_fraction: f64,
    provenance: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Demography {
    #[serde(skip)]
    eligible_cohorts: BTreeSet<u32>,
    model: String,
    seed: u64,
    censuses: Vec<Census>,
    crops: Vec<Crop>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recruitment: Vec<recruitment::Recruitment>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CensusResult {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<ClassSurvival>,
    pub census: u32,
    pub eligible: u32,
    pub died: Vec<PlantId>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PaidCrop {
    pub lot: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_class: Option<PlantId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_plant: Option<PlantId>,
    pub mother_present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_transfer_observed: Option<bool>,
    pub realized: u32,
    pub construction_respiration_mol_c: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeadTissues {
    pub wood_mol_c: f64,
    pub roots_mol_c: f64,
}

impl Demography {
    pub(super) fn requires_individual_mother(&self, id: PlantId) -> bool {
        self.crops
            .iter()
            .any(|c| c.mother.named() == Some(id) && c.max_seeds_per_stem.is_none())
    }
    pub(super) fn check_declarations(
        &self,
        ids: &BTreeSet<PlantId>,
        lots: &BTreeSet<u32>,
    ) -> Result<()> {
        if self
            .censuses
            .iter()
            .flat_map(|c| &c.members)
            .any(|id| !ids.contains(id))
            || self
                .crops
                .iter()
                .filter_map(|c| c.mother.named())
                .any(|id| !ids.contains(&id))
        {
            return Err(Error::Invalid(
                "survival census or seed crop needs a declared plant",
            ));
        }
        if self.recruitment.iter().any(|r| !lots.contains(&r.lot)) {
            return Err(Error::Invalid("recruitment needs a declared seed lot"));
        }
        Ok(())
    }
    pub(super) fn prepare(
        &mut self,
        garden: &Garden,
        step: i64,
        ids: &BTreeSet<PlantId>,
        pollination: Option<&pollination::Pollination>,
        declared_lots: &BTreeSet<u32>,
    ) -> Result<()> {
        self.check_declarations(ids, declared_lots)?;
        let (start, end) = (garden.start(), garden.end_exclusive());
        let aligned = |t: Tick| t >= start && t <= end && (t.0 - start.0) % step == 0;
        if self.model != DEMOGRAPHY_MODEL
            || self.censuses.is_empty() && self.crops.is_empty() && self.recruitment.is_empty()
            || self.recruitment.len() > 1024
            || self.censuses.len() + self.crops.len() + self.recruitment.len() > 16384
        {
            return Err(Error::Invalid("plant demographic model or occasion count"));
        }
        self.censuses.sort_by_key(|c| (c.at.0, c.id));
        self.crops.sort_by_key(|c| (c.at.0, c.lot));
        let mut census_ids = BTreeSet::new();
        let mut last_end = BTreeMap::new();
        for c in &mut self.censuses {
            c.survival.validate(c.start)?;
            if !aligned(c.start)
                || !aligned(c.at)
                || c.start >= c.at
                || c.members.is_empty()
                || c.provenance.trim().is_empty()
                || !census_ids.insert(c.id)
            {
                return Err(Error::Invalid(
                    "survival census interval, probability, ID or source",
                ));
            }
            c.members.sort_unstable();
            for &id in &c.members {
                if last_end.insert(id, c.at).is_some_and(|t| t > c.start) {
                    return Err(Error::Invalid(
                        "unknown plant or overlapping survival exposure",
                    ));
                }
            }
        }
        let exposures: BTreeMap<_, _> = pollination
            .into_iter()
            .flat_map(|p| p.crop_exposures())
            .collect();
        let mut used = BTreeSet::new();
        let mut lots = BTreeSet::new();
        let mut mothers = BTreeSet::new();
        for c in &mut self.crops {
            if let Mother::Stand(source) = &c.mother {
                source.validate(garden.grid())?;
                if c.requires_cohort.is_some()
                    || c.seed_taxon.is_some()
                    || c.max_seeds_per_stem.is_none()
                {
                    return Err(Error::Invalid(
                        "stand crop inherits its source taxon and needs per-stem funding without an individual flower cohort",
                    ));
                }
            }
            c.landings.sort_unstable_by_key(|b| b.lot);
            for b in &c.landings {
                if !lots.insert(b.lot)
                    || b.weight == 0
                    || !b.east_offset_m.is_finite()
                    || !b.north_offset_m.is_finite()
                {
                    return Err(Error::Invalid(
                        "crop landing identity, displacement or weight",
                    ));
                }
            }
            if let Some(id) = c.requires_cohort {
                let Some(&(recipient, exposed, compatible)) = exposures.get(&id) else {
                    return Err(Error::Invalid("unknown flower cohort for seed crop"));
                };
                if Some(recipient) != c.mother.named() || exposed >= c.at || !used.insert(id) {
                    return Err(Error::Invalid(
                        "seed crop requires earlier, distinct maternal flower cohort",
                    ));
                }
                if compatible {
                    self.eligible_cohorts.insert(id);
                }
            }
            if c.seed_taxon
                .as_ref()
                .is_some_and(|name| name.trim().is_empty())
                || !aligned(c.at)
                || c.at <= start
                || c.mother
                    .named()
                    .is_some_and(|id| !mothers.insert((c.at.0, id)))
                || !lots.insert(c.lot)
                || c.max_seeds_per_stem == Some(0)
                || c.max_seeds == 0
                || c.provenance.trim().is_empty()
                || !positive(c.mol_c_per_seed)
                || !positive(c.construction_yield)
                || c.construction_yield > 1.
                || !positive(c.mol_c_per_seed / c.construction_yield)
                || !(0. ..=1.).contains(&c.reserve_fraction)
            {
                return Err(Error::Invalid(
                    "seed crop identity, maturity, budget, seed composition or source",
                ));
            }
        }
        recruitment::Recruitment::prepare(&mut self.recruitment, self.seed, start, end, step)
    }

    pub(super) fn recruits(&self) -> impl Iterator<Item = PlantId> + '_ {
        self.recruitment.iter().map(|r| r.id())
    }
    pub(super) fn last_dynamic_boundary(&self) -> Option<Tick> {
        let last_source = self.crops.iter().rev().find(|c| c.mother.named().is_none());
        self.recruitment
            .last()
            .map(|r| r.at().0)
            .max(last_source.map(|c| c.at.0))
            .map(Tick)
    }

    pub(super) fn first_boundary(&self) -> Tick {
        Tick(
            self.censuses
                .first()
                .map_or(i64::MAX, |c| c.at.0)
                .min(self.crops.first().map_or(i64::MAX, |c| c.at.0))
                .min(self.recruitment.first().map_or(i64::MAX, |r| r.at().0)),
        )
    }

    pub(super) fn crop_lots(&self) -> impl Iterator<Item = u32> + '_ {
        self.crops.iter().flat_map(Crop::reserved_lots)
    }

    pub(super) fn advance(&self, w: &World, s: &mut State) -> Result<()> {
        s.pending_pollination.extend(
            s.flower_outcomes
                .iter()
                .filter(|r| {
                    r.status == ExposureStatus::PollenTransferred
                        && self.eligible_cohorts.contains(&r.cohort)
                })
                .map(|r| r.cohort),
        );
        s.survival_censuses.clear();
        s.seed_crops.clear();
        let at = s.at;
        let first = self.censuses.partition_point(|c| c.at < at);
        for c in self.censuses[first..].iter().take_while(|c| c.at == at) {
            let mut result = CensusResult {
                classes: vec![],
                census: c.id,
                eligible: 0,
                died: vec![],
            };
            for id in &c.members {
                let Ok(i) = s.plants.binary_search_by_key(id, |p| p.id) else {
                    continue;
                };
                let Some(probability) =
                    c.survival.for_member(c.start, at, s.plants[i].planted_at)?
                else {
                    continue;
                };
                result.eligible += 1;
                let p = &mut s.plants[i];
                let opening = p.stems();
                let remaining = stand::surviving(opening, probability, self.seed, c.id, *id, at)?;
                if p.cohort.is_some() {
                    result.classes.push(ClassSurvival {
                        class: *id,
                        opening,
                        surviving: remaining,
                    });
                }
                if remaining < opening {
                    let key = w.litter_key(p)?;
                    let pool = s
                        .nitrogen
                        .get_or_insert_with(Nitrogen::default)
                        .surface
                        .entry(key)
                        .or_default();
                    p.withdraw_stems(opening - remaining)?.deposit(pool);
                    s.stem_flows.census_deaths += u64::from(opening - remaining);
                    if remaining == 0 {
                        s.plants.remove(i);
                        result.died.push(*id);
                    }
                }
            }
            s.survival_censuses.push(result);
        }
        let first = self.crops.partition_point(|c| c.at < at);
        let mut mothers = BTreeSet::new();
        for crop in self.crops[first..].iter().take_while(|c| c.at == at) {
            match &crop.mother {
                Mother::Named(id) => {
                    crop.produce(w, s, *id, 0, self.seed, &mut mothers)?;
                }
                Mother::Stand(source) => {
                    for (slot, id) in source.mothers(s)?.into_iter().enumerate() {
                        crop.produce(w, s, id, slot as u32, self.seed, &mut mothers)?;
                    }
                }
            }
        }
        recruitment::Recruitment::resolve(&self.recruitment, self.seed, w, s)
    }
}

/// Reproduce one individual draw at a finite survival census.
pub fn census_survivor(
    probability: f64,
    seed: u64,
    census: u32,
    plant: PlantId,
    at: Tick,
) -> Result<bool> {
    let draw = (u64::from(census) << 32) | u64::from(plant.0);
    survives(
        probability,
        crate::random_word(seed, DEMOGRAPHY_MODEL, CellId(0), at, draw),
    )
}

/// Conditional on being alive at the opening census. The uniform variate is in [0,1).
pub fn survives(probability: f64, word: u64) -> Result<bool> {
    if !(0. ..=1.).contains(&probability) {
        return Err(Error::Invalid("survival probability"));
    }
    Ok(((word >> 11) as f64) * (1. / 9007199254740992.) < probability)
}

/// Largest whole crop whose actual debit fits, including at floating-point boundaries.
fn affordable_seeds(limit: u32, budget: f64, unit_cost: f64) -> u32 {
    let mut low = 0;
    let mut high = limit;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if f64::from(mid) * unit_cost <= budget {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

impl Crop {
    fn produce(
        &self,
        w: &World,
        s: &mut State,
        mother: PlantId,
        slot: u32,
        seed: u64,
        mothers: &mut BTreeSet<PlantId>,
    ) -> Result<()> {
        if !mothers.insert(mother) {
            return Err(Error::Invalid(
                "multiple seed crops select the same mother at one boundary",
            ));
        }
        let outcome = self.release(s, mother, self.lot + slot)?;
        if outcome.realized > 0 && !self.landings.is_empty() {
            let mut landings = self.landings.clone();
            for bin in &mut landings {
                bin.lot += slot;
            }
            SeedPulse {
                source_lot: outcome.lot,
                count: outcome.realized,
                seed,
                provenance: self.provenance.clone(),
                landings,
            }
            .disperse(s, w, None)?;
        }
        s.seed_crops.push(outcome);
        Ok(())
    }
    fn release(&self, s: &mut State, id: PlantId, lot: u32) -> Result<PaidCrop> {
        let required_transfer_observed = self
            .requires_cohort
            .map(|id| s.pending_pollination.remove(&id));
        let mut out = PaidCrop {
            required_transfer_observed,
            lot,
            source_class: None,
            source_plant: None,
            mother_present: false,
            realized: 0,
            construction_respiration_mol_c: 0.,
        };
        let Ok(i) = s.plants.binary_search_by_key(&id, |p| p.id) else {
            return Ok(out);
        };
        let mother = &mut s.plants[i];
        if matches!(self.mother, Mother::Stand(_)) {
            if mother.cohort.is_some() {
                out.source_class = Some(id);
            } else {
                out.source_plant = Some(id);
            }
        }
        out.mother_present = true;
        if required_transfer_observed == Some(false) {
            return Ok(out);
        }
        let budget = mother.reserve_mol_c * self.reserve_fraction;
        let unit_cost = self.mol_c_per_seed / self.construction_yield;
        let mut count = self.max_seeds;
        if let Some(per_stem) = self.max_seeds_per_stem {
            let stems = u64::from(mother.stems());
            let carbon_limit = affordable_seeds(per_stem, budget / stems as f64, unit_cost);
            let total = if self.mg_n_per_seed == 0 {
                stems * u64::from(carbon_limit)
            } else {
                // Distribute whole mg as evenly as possible among exchangeable living stems.
                let base = mother.tracked_mg_n / stems;
                let extra = mother.tracked_mg_n % stems;
                let per_mother =
                    |n: u64| (n / u64::from(self.mg_n_per_seed)).min(u64::from(carbon_limit));
                (stems - extra) * per_mother(base) + extra * per_mother(base.saturating_add(1))
            };
            count = u64::from(count).min(total) as u32;
        } else if self.mg_n_per_seed > 0 {
            count =
                u64::from(count).min(mother.tracked_mg_n / u64::from(self.mg_n_per_seed)) as u32;
        }
        let low = affordable_seeds(count, budget, unit_cost);
        if low == 0 {
            return Ok(out);
        }
        let cost = f64::from(low) * unit_cost;
        let biomass = f64::from(low) * self.mol_c_per_seed;
        let seed_n = u64::from(low) * u64::from(self.mg_n_per_seed);
        mother.reserve_mol_c -= cost;
        mother.tracked_mg_n -= seed_n;
        if seed_n > 0 {
            s.nitrogen
                .as_mut()
                .ok_or(Error::Invalid("missing seed N ledger"))?
                .in_seeds_mg_n += seed_n;
        }
        out.realized = low;
        out.construction_respiration_mol_c = cost - biomass;
        s.budget.respiration_mol_c += out.construction_respiration_mol_c;
        s.seed_budget.produced += u64::from(low);
        s.seed_lots.insert(
            lot,
            SeedLot {
                taxon: match &self.mother {
                    Mother::Named(_) => self.seed_taxon.clone(),
                    Mother::Stand(source) => Some(source.taxon.clone()),
                },
                stock_origin: mother.stock_origin.offspring(id, lot, s.at),
                maternal_class: mother.cohort.as_ref().map(|_| id),
                maternal_plant: mother.cohort.is_none().then_some(id),
                mg_n_per_seed: self.mg_n_per_seed,
                parent_lot: None,
                landed_at: Some(s.at),
                leaf_profile: mother.leaf_profile,
                form: mother.form,
                sown_at: s.at,
                east_m: mother.east_m,
                north_m: mother.north_m,
                cell: mother.cell,
                count: low,
                mol_c_per_seed: self.mol_c_per_seed,
            },
        );
        Ok(out)
    }
}
