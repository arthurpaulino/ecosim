//! Finite seed loads attached to a specified movement between two habitat patches.
use super::*;
type Edge = (u32, u32, Destination);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Deposit {
    lot: u32,
    east_m: f64,
    north_m: f64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Carriage {
    pub(super) id: u32,
    pub(super) at: Tick,
    population: u32,
    feeding_patch: u32,
    destination: Destination,
    source_lot: u32,
    seeds_per_carrier: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deposit: Option<Deposit>,
    provenance: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct SeedCarriageResult {
    pub carriage: u32,
    pub carriers: u64,
    pub available_seeds: u32,
    pub transferred: u32,
    pub exported: u32,
}
impl Carriage {
    fn edge(&self) -> Edge {
        (self.population, self.feeding_patch, self.destination)
    }
    pub(super) fn deposit_lot(&self) -> Option<u32> {
        self.deposit.as_ref().map(|d| d.lot)
    }
}
impl HabitatMovement {
    pub(in crate::living) fn carried_lots(&self) -> impl Iterator<Item = u32> + '_ {
        self.seed_carriage.iter().filter_map(Carriage::deposit_lot)
    }
    pub(in crate::living) fn first_carriage(&self) -> Option<Tick> {
        self.seed_carriage.first().map(|c| c.at)
    }
    pub(in crate::living) fn check_source_lots(&self, lots: &BTreeSet<u32>) -> Result<()> {
        if self
            .seed_carriage
            .iter()
            .any(|c| !lots.contains(&c.source_lot))
        {
            return Err(Error::Invalid("seed carriage needs a declared source lot"));
        }
        Ok(())
    }
    pub(super) fn prepare_carriage(
        &mut self,
        start: Tick,
        end: Tick,
        lots: &BTreeSet<u32>,
    ) -> Result<()> {
        self.check_source_lots(lots)?;
        if self.seed_carriage.len() > 16384 {
            return Err(Error::Invalid("seed carriage limit"));
        }
        self.seed_carriage.sort_unstable_by_key(|c| (c.at.0, c.id));
        let mut ids = BTreeSet::new();
        for group in self.seed_carriage.chunk_by(|a, b| a.at == b.at) {
            let mut edges = BTreeSet::new();
            let mut sources = BTreeSet::new();
            let deposited: BTreeSet<_> = group.iter().filter_map(Carriage::deposit_lot).collect();
            for c in group {
                let valid_route = self
                    .populations
                    .iter()
                    .find(|p| p.id == c.population)
                    .and_then(|p| p.rows.iter().find(|r| r.patch == c.feeding_patch))
                    .is_some_and(|r| {
                        r.routes
                            .iter()
                            .any(|route| route.destination == c.destination)
                    });
                let valid_deposit = match (c.destination, &c.deposit) {
                    (Destination::Outside, None) => true,
                    (Destination::Patch(p), Some(d)) => {
                        self.patch_at(d.east_m, d.north_m) == Some(p)
                    }
                    _ => false,
                };
                if !ids.insert(c.id)
                    || !valid_route
                    || !valid_deposit
                    || !edges.insert(c.edge())
                    || !sources.insert(c.source_lot)
                    || deposited.contains(&c.source_lot)
                    || c.at <= start
                    || c.at > end
                    || (c.at.0 - start.0) % self.period_seconds != 0
                    || c.seeds_per_carrier == 0
                    || c.provenance.trim().is_empty()
                {
                    return Err(Error::Invalid(
                        "carriage occasion, single-hop route, seed lot, deposition, load or source",
                    ));
                }
            }
        }
        Ok(())
    }
    pub(super) fn carriage_rows(&self, at: Tick) -> &[Carriage] {
        let a = self.seed_carriage.partition_point(|c| c.at < at);
        let b = self.seed_carriage.partition_point(|c| c.at <= at);
        &self.seed_carriage[a..b]
    }
    pub(super) fn tapped_routes(&self, at: Tick) -> BTreeMap<Edge, u64> {
        self.carriage_rows(at)
            .iter()
            .map(|c| (c.edge(), 0))
            .collect()
    }
    pub(super) fn carry_seeds(
        &self,
        s: &mut State,
        w: &World,
        flows: &BTreeMap<Edge, u64>,
    ) -> Result<()> {
        for c in self.carriage_rows(s.at) {
            let carriers = flows[&c.edge()];
            let available = s
                .seed_lots
                .get(&c.source_lot)
                .filter(|lot| self.patch_at(lot.east_m, lot.north_m) == Some(c.feeding_patch))
                .map_or(0, |l| l.count);
            let n = u128::from(available)
                .min(u128::from(carriers) * u128::from(c.seeds_per_carrier))
                as u32;
            let exported = if n > 0 {
                let landing = c.deposit.as_ref().map(|d| (d.lot, [d.east_m, d.north_m]));
                dispersal::carry_to(s, w, c.source_lot, n, landing)?
            } else {
                0
            };
            s.seed_carriages.push(SeedCarriageResult {
                carriage: c.id,
                carriers,
                available_seeds: available,
                transferred: n,
                exported,
            });
        }
        Ok(())
    }
}
