//! Bounded seed-bank trials at named establishment opportunities.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FailureFate {
    RetainSeed,
    ToLitter,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recruitment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    class_opportunities: Option<u32>,
    at: Tick,
    pub(super) lot: u32,
    seedling: Seedling,
    establishment_probability: f64,
    failure: FailureFate,
    provenance: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EstablishmentOutcome {
    NoAvailableSeed,
    RetainedSeed,
    ToLitter,
    Established,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct RecruitmentCounts {
    pub opportunities: u32,
    pub tested: u32,
    pub established: u32,
    pub to_litter: u32,
    pub retained: u32,
}
#[derive(Clone, Debug, Serialize)]
pub struct RecruitmentResult {
    pub lot: u32,
    pub seedling: PlantId,
    pub outcome: EstablishmentOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<RecruitmentCounts>,
}
impl Recruitment {
    pub(super) fn id(&self) -> PlantId {
        self.seedling.id
    }
    pub(super) fn at(&self) -> Tick {
        self.at
    }
    pub(super) fn prepare(
        trials: &mut [Self],
        seed: u64,
        start: Tick,
        end: Tick,
        step: i64,
    ) -> Result<()> {
        for r in trials.iter() {
            if r.class_opportunities == Some(0)
                || r.at <= start
                || r.at > end
                || (r.at.0 - start.0) % step != 0
                || r.provenance.trim().is_empty()
                || !(0. ..=1.).contains(&r.establishment_probability)
                || !positive(r.seedling.height_m)
                || !positive(r.seedling.structural_mol_c)
            {
                return Err(Error::Invalid(
                    "recruitment interval, lot, seedling or assay",
                ));
            }
        }
        trials.sort_by_cached_key(|r| {
            (
                r.at.0,
                r.lot,
                crate::random_word(
                    seed,
                    "seed-opportunity-order",
                    CellId(0),
                    r.at,
                    u64::from(r.id().0),
                ),
                r.id(),
            )
        });
        Ok(())
    }
    pub(super) fn resolve(trials: &[Self], seed: u64, w: &World, s: &mut State) -> Result<()> {
        let at = s.at;
        let begin = trials.partition_point(|r| r.at < at);
        let end = trials.partition_point(|r| r.at <= at);
        s.recruitment.clear();
        if begin == end {
            return Ok(());
        }
        let mut accesses = s.plants.iter().map(|p| p.root_access.len()).sum();
        for group in trials[begin..end].chunk_by(|a, b| a.lot == b.lot) {
            let lot = group[0].lot;
            let mut untested = s.seed_lots.get(&lot).map_or(0, |l| l.count);
            for trial in group {
                let opportunities = trial.class_opportunities.unwrap_or(1);
                let tested = opportunities.min(untested);
                untested -= tested;
                let mut counts = RecruitmentCounts {
                    opportunities,
                    tested,
                    ..Default::default()
                };
                let outcome = if tested == 0 {
                    EstablishmentOutcome::NoAvailableSeed
                } else {
                    trial.sample(seed, w, s, &mut accesses, &mut counts)?
                };
                s.recruitment.push(RecruitmentResult {
                    lot,
                    seedling: trial.id(),
                    outcome,
                    counts: trial.class_opportunities.map(|_| counts),
                });
            }
        }
        Ok(())
    }
    fn sample(
        &self,
        seed: u64,
        w: &World,
        s: &mut State,
        accesses: &mut usize,
        counts: &mut RecruitmentCounts,
    ) -> Result<EstablishmentOutcome> {
        let batch = s
            .seed_lots
            .get(&self.lot)
            .expect("assigned an opening seed");
        let draw = (u64::from(self.lot) << 32) | u64::from(self.id().0);
        let word = crate::random_word(seed, "seed-establishment", CellId(0), s.at, draw);
        if self.class_opportunities.is_some() && batch.taxon.is_none() {
            return Err(Error::Invalid(
                "grouped establishment needs a declared seed taxon",
            ));
        }
        let expected = f64::from(counts.tested) * self.establishment_probability;
        counts.established = expected.floor() as u32 + u32::from(survives(expected.fract(), word)?);
        let failures = counts.tested - counts.established;
        match self.failure {
            FailureFate::ToLitter => counts.to_litter = failures,
            FailureFate::RetainSeed => counts.retained = failures,
        }
        if counts.established > 0 {
            let class = self
                .class_opportunities
                .map(|_| (counts.established, self.provenance.as_str()));
            let mut p = batch.establish(self.lot, &self.seedling, w, s.at, class)?;
            soil::count_accesses(accesses, p.root_access.len())?;
            p.naturally_recruited = true;
            let i = s.plants.partition_point(|a| a.id < p.id);
            s.plants.insert(i, p);
            s.seed_budget.established += u64::from(counts.established);
            s.stem_flows.naturally_recruited += u64::from(counts.established);
        }
        if counts.to_litter > 0 {
            let key = w.nitrogen_key(batch.east_m, batch.north_m)?;
            let pool = s
                .nitrogen
                .get_or_insert_with(Nitrogen::default)
                .surface
                .entry(key)
                .or_default();
            pool.residue_mol_c += batch.mol_c_per_seed * f64::from(counts.to_litter);
            pool.residue_mg_n += u64::from(batch.mg_n_per_seed) * u64::from(counts.to_litter);
            s.seed_budget.failed += u64::from(counts.to_litter);
        }
        let consumed = counts.established + counts.to_litter;
        if consumed == 0 {
            return Ok(EstablishmentOutcome::RetainedSeed);
        }
        let outcome = if counts.established > 0 {
            EstablishmentOutcome::Established
        } else {
            EstablishmentOutcome::ToLitter
        };
        if batch.mg_n_per_seed > 0 {
            s.nitrogen.as_mut().expect("tracked seed N").in_seeds_mg_n -=
                u64::from(consumed) * u64::from(batch.mg_n_per_seed);
        }
        let batch = s.seed_lots.get_mut(&self.lot).unwrap();
        batch.count -= consumed;
        if batch.count == 0 {
            s.seed_lots.remove(&self.lot);
        }
        Ok(outcome)
    }
}
