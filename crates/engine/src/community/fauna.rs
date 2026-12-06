//! Synchronous movement of whole individuals among named physical habitat patches.
use super::*;
#[path = "fauna/carriage.rs"]
mod carriage;
#[path = "fauna/census.rs"]
mod census;
pub use carriage::SeedCarriageResult;
pub use census::HabitatCensus;
pub(super) use census::MovementTally;
use std::collections::BTreeSet;

pub const FAUNA_MODEL: &str = "habitat-movement";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Habitat {
    id: u32,
    habitat: String,
    west_m: f64,
    east_m: f64,
    south_m: f64,
    north_m: f64,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Destination {
    Outside,
    Patch(u32),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    destination: Destination,
    weight: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    patch: u32,
    initial: u32,
    routes: Vec<Route>,
    #[serde(skip)]
    total_weight: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Population {
    id: u32,
    taxon: String,
    rows: Vec<Row>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrival {
    id: u32,
    at: Tick,
    population: u32,
    patch: u32,
    individuals: u32,
    source: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HabitatMovement {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    seed_carriage: Vec<carriage::Carriage>,
    model: String,
    provenance: String,
    seed: u64,
    period_seconds: i64,
    patches: Vec<Habitat>,
    populations: Vec<Population>,
    immigration: Vec<Arrival>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnimalPopulation {
    pub in_patch: BTreeMap<u32, u64>,
    pub initial: u64,
    pub immigrated: u64,
    pub emigrated: u64,
    pub between_patch_transfers: u64,
}

impl AnimalPopulation {
    pub fn residual(&self) -> i128 {
        i128::from(self.in_patch.values().sum::<u64>()) + i128::from(self.emigrated)
            - i128::from(self.initial)
            - i128::from(self.immigrated)
    }
}

impl HabitatMovement {
    pub(super) fn has_population(&self, id: u32) -> bool {
        self.populations.iter().any(|p| p.id == id)
    }
    pub(super) fn patch_at(&self, east: f64, north: f64) -> Option<u32> {
        self.patches
            .iter()
            .find(|p| {
                p.west_m <= east && east < p.east_m && p.south_m <= north && north < p.north_m
            })
            .map(|p| p.id)
    }
    pub(super) fn prepare(
        &mut self,
        grid: &crate::Grid,
        start: Tick,
        end: Tick,
        step: i64,
        lots: &BTreeSet<u32>,
        budget: ReplayBudget,
    ) -> Result<BTreeMap<u32, AnimalPopulation>> {
        if self.model != FAUNA_MODEL
            || self.provenance.trim().is_empty()
            || self.period_seconds < step
            || self.period_seconds % step != 0
            || self.patches.is_empty()
            || self.patches.len() > 256
            || self.populations.is_empty()
            || self.populations.len() > 128
            || self.immigration.len() > 16384
        {
            return Err(Error::Invalid("habitat movement configuration"));
        }
        let mut ids = BTreeSet::new();
        for (i, p) in self.patches.iter().enumerate() {
            if !ids.insert(p.id)
                || p.habitat.trim().is_empty()
                || !(0. <= p.west_m
                    && p.west_m < p.east_m
                    && p.east_m <= f64::from(grid.columns) * grid.width_m.0
                    && 0. <= p.south_m
                    && p.south_m < p.north_m
                    && p.north_m <= f64::from(grid.rows) * grid.width_m.0)
                || self.patches[..i].iter().any(|q| {
                    p.west_m < q.east_m
                        && q.west_m < p.east_m
                        && p.south_m < q.north_m
                        && q.south_m < p.north_m
                })
            {
                return Err(Error::Invalid("habitat ID, extent or overlap"));
            }
        }
        let mut populations = BTreeMap::new();
        let mut n_routes = 0;
        for pop in &mut self.populations {
            if pop.taxon.trim().is_empty() || pop.rows.len() != ids.len() {
                return Err(Error::Invalid("animal population or transition rows"));
            }
            let mut counts = BTreeMap::new();
            for row in &mut pop.rows {
                if !ids.contains(&row.patch)
                    || counts.insert(row.patch, u64::from(row.initial)).is_some()
                    || row.routes.is_empty()
                {
                    return Err(Error::Invalid("missing or duplicate habitat movement row"));
                }
                row.routes.sort_by_key(|r| r.destination);
                if row
                    .routes
                    .windows(2)
                    .any(|r| r[0].destination == r[1].destination)
                    || row.routes.iter().any(|r| {
                        r.weight == 0
                            || matches!(r.destination,Destination::Patch(id) if !ids.contains(&id))
                    })
                {
                    return Err(Error::Invalid(
                        "unknown destination or invalid movement weights",
                    ));
                }
                row.total_weight = row.routes.iter().map(|r| u64::from(r.weight)).sum();
                n_routes += row.routes.len() as u64;
            }
            let initial = counts.values().sum();
            if populations
                .insert(
                    pop.id,
                    AnimalPopulation {
                        in_patch: counts,
                        initial,
                        immigrated: 0,
                        emigrated: 0,
                        between_patch_transfers: 0,
                    },
                )
                .is_some()
            {
                return Err(Error::Invalid("duplicate animal population"));
            }
        }
        // Each step also copies the sparse abundance maps into its candidate state.
        let duration = (end.0 - start.0) as u64;
        let steps = duration / step as u64;
        let work = n_routes * (duration / self.period_seconds as u64)
            + steps * (self.patches.len() * self.populations.len()) as u64;
        budget.check(steps, work)?;
        let mut arrivals = BTreeSet::new();
        for a in &self.immigration {
            if !arrivals.insert(a.id)
                || !ids.contains(&a.patch)
                || !populations.contains_key(&a.population)
                || a.source.trim().is_empty()
                || a.individuals == 0
                || a.at <= start
                || a.at > end
                || (a.at.0 - start.0) % self.period_seconds != 0
            {
                return Err(Error::Invalid(
                    "immigration identity, source, count, patch or occasion",
                ));
            }
        }
        self.immigration.sort_by_key(|a| (a.at.0, a.id));
        self.prepare_carriage(start, end, lots)?;
        Ok(populations)
    }

    pub(super) fn advance(
        &self,
        w: &World,
        next: &mut State,
        mut tally: Option<&mut MovementTally>,
    ) -> Result<()> {
        next.seed_carriages.clear();
        if (next.at.0 - w.origin.at.0) % self.period_seconds != 0 {
            return Ok(());
        }
        let mut flows = self.tapped_routes(next.at);
        for pop in &self.populations {
            let state = next.fauna.get_mut(&pop.id).expect("prepared population");
            let mut observed = tally.as_deref_mut().filter(|t| t.population == pop.id);
            let mut arriving = state.in_patch.clone();
            arriving.values_mut().for_each(|n| *n = 0);
            for row in &pop.rows {
                let count = state.in_patch[&row.patch];
                if count == 0 {
                    continue;
                }
                let draw = (u64::from(pop.id) << 32) | u64::from(row.patch);
                let word = crate::random_word(self.seed, FAUNA_MODEL, CellId(0), next.at, draw);
                let mut allocation = allocation::WeightedCounts::new(count, row.total_weight, word);
                for route in &row.routes {
                    let n = allocation.take(route.weight);
                    if let Some(t) = &mut observed {
                        *t.counts.entry((row.patch, route.destination)).or_default() += n;
                    }
                    if let Some(flow) = flows.get_mut(&(pop.id, row.patch, route.destination)) {
                        *flow = n;
                    }
                    match route.destination {
                        Destination::Outside => state.emigrated += n,
                        Destination::Patch(id) => {
                            *arriving.get_mut(&id).expect("prepared patch") += n;
                            if row.patch != id {
                                state.between_patch_transfers += n;
                            }
                        }
                    }
                }
            }
            state.in_patch = arriving;
        }
        self.carry_seeds(next, w, &flows)?;
        let first = self.immigration.partition_point(|a| a.at < next.at);
        for a in self.immigration[first..]
            .iter()
            .take_while(|a| a.at == next.at)
        {
            let state = next
                .fauna
                .get_mut(&a.population)
                .expect("prepared population");
            state.immigrated += u64::from(a.individuals);
            *state.in_patch.get_mut(&a.patch).expect("prepared patch") += u64::from(a.individuals);
        }
        if next.fauna.values().any(|s| s.residual() != 0) {
            return Err(Error::Invalid("animal count budget"));
        }
        Ok(())
    }
}
