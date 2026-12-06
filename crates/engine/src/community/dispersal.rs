//! Discrete seed pulse dispersal in work proportional to landing bins (`discrete-seed-dispersal`).
//!
//! Finite-plot dispersal kernel caveats follow Clark et al. (1999); deterministic low-variance
//! allocation uses systematic resampling (Hol, Schön & Gustafsson 2006).
//!
//! **Limits:** Requires explicit integer-weighted landing bins; ships no fitted species dispersal kernel.
use super::*;
pub const DISPERSAL_MODEL: &str = "discrete-seed-dispersal";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landing {
    pub lot: u32,
    pub east_offset_m: f64,
    pub north_offset_m: f64,
    pub weight: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedPulse {
    pub source_lot: u32,
    pub count: u32,
    pub seed: u64,
    pub provenance: String,
    pub landings: Vec<Landing>,
}

#[derive(Clone, Default, Debug, Serialize)]
pub struct InactiveSeedExport {
    pub count: u64,
    pub mol_c: f64,
    pub mg_n: u64,
}

#[derive(Clone, Default, Debug, Serialize)]
pub struct SeedBalance {
    #[serde(skip_serializing_if = "zero_n")]
    pub produced: u64,
    #[serde(skip_serializing_if = "zero_n")]
    pub failed: u64,
    pub sown: u64,
    pub established: u64,
    pub collected: u64,
    pub dispersed: u64,
    pub exported: u64,
    pub exported_mol_c: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_inactive_land: Option<InactiveSeedExport>,
}
impl SeedBalance {
    pub(super) fn empty(&self) -> bool {
        self.sown == 0 && self.produced == 0
    }
    pub fn residual(&self, lots: &BTreeMap<u32, SeedLot>) -> i128 {
        lots.values().map(|s| i128::from(s.count)).sum::<i128>()
            + i128::from(self.established)
            + i128::from(self.failed)
            + i128::from(self.collected)
            + i128::from(self.exported)
            + i128::from(self.to_inactive_land.as_ref().map_or(0, |e| e.count))
            - i128::from(self.sown)
            - i128::from(self.produced)
    }
}

impl SeedPulse {
    pub(super) fn disperse(&self, s: &mut State, w: &World, event: Option<&Event>) -> Result<()> {
        let source = s
            .seed_lots
            .get(&self.source_lot)
            .ok_or(Error::Invalid("missing dispersal lot"))?;
        let (unit_c, unit_n) = (source.mol_c_per_seed, source.mg_n_per_seed);
        let (off_site, inactive) = self.route(&mut s.seed_lots, w, s.at, event)?;
        record_transport(s, self.count, off_site, inactive, unit_c, unit_n);
        Ok(())
    }
    pub(super) fn route(
        &self,
        lots: &mut BTreeMap<u32, SeedLot>,
        w: &World,
        at: Tick,
        event: Option<&Event>,
    ) -> Result<(u32, u32)> {
        let source = lots
            .get(&self.source_lot)
            .ok_or(Error::Invalid("missing dispersal lot"))?;
        if self.count == 0
            || self.count > source.count
            || self.landings.is_empty()
            || self.provenance.trim().is_empty()
        {
            return Err(Error::Invalid("seed dispersal inventory or provenance"));
        }
        let origin = match event {
            Some(e) => source.stock_origin.after(e)?,
            None => source.stock_origin,
        };
        let mut bins: Vec<_> = self.landings.iter().collect();
        bins.sort_unstable_by_key(|b| b.lot);
        if bins.windows(2).any(|w| w[0].lot == w[1].lot)
            || bins.iter().any(|b| {
                b.weight == 0
                    || lots.contains_key(&b.lot)
                    || !b.east_offset_m.is_finite()
                    || !b.north_offset_m.is_finite()
            })
        {
            return Err(Error::Invalid(
                "duplicate seed destination or invalid dispersal weights",
            ));
        }
        let total: u64 = bins.iter().map(|b| u64::from(b.weight)).sum();
        let draw = (u64::from(self.source_lot) << 32) | u64::from(bins[0].lot);
        // The draw is tied to persistent lot identities, independent of display grid IDs.
        let word = crate::random_word(self.seed, DISPERSAL_MODEL, CellId(0), at, draw);
        let mut allocation = allocation::WeightedCounts::new(u64::from(self.count), total, word);
        let mut landed = Vec::new();
        let (mut off_site, mut inactive) = (0, 0);
        for bin in bins {
            let n = allocation.take(bin.weight) as u32;
            let east = source.east_m + bin.east_offset_m;
            let north = source.north_m + bin.north_offset_m;
            if !east.is_finite() || !north.is_finite() {
                return Err(Error::Invalid("seed displacement overflow"));
            }
            if n == 0 {
                continue;
            }
            if let Some(cell) = w.scenario.forest_cell(&w.garden, east, north) {
                landed.push((
                    bin.lot,
                    SeedLot {
                        stock_origin: origin,
                        parent_lot: Some(self.source_lot),
                        landed_at: Some(at),
                        cell,
                        east_m: east,
                        north_m: north,
                        count: n,
                        ..source.clone()
                    },
                ));
            } else {
                if w.garden
                    .grid()
                    .locate(Metres(east), Metres(north))
                    .is_some()
                {
                    inactive += n;
                } else {
                    off_site += n;
                }
            }
        }
        let remaining = source.count - self.count;
        if remaining == 0 {
            lots.remove(&self.source_lot);
        } else {
            lots.get_mut(&self.source_lot).unwrap().count = remaining;
        }
        lots.extend(landed);
        Ok((off_site, inactive))
    }
}

fn record_transport(
    s: &mut State,
    count: u32,
    off_site: u32,
    inactive: u32,
    unit_c: f64,
    unit_n: u32,
) {
    s.export_seed_n(u64::from(off_site + inactive) * u64::from(unit_n));
    s.seed_budget.dispersed += u64::from(count);
    s.seed_budget.exported += u64::from(off_site);
    s.seed_budget.exported_mol_c += f64::from(off_site) * unit_c;
    if inactive > 0 {
        let ledger = s
            .seed_budget
            .to_inactive_land
            .get_or_insert_with(Default::default);
        ledger.count += u64::from(inactive);
        ledger.mol_c += f64::from(inactive) * unit_c;
        ledger.mg_n += u64::from(inactive) * u64::from(unit_n);
    }
}
/// A measured or hypothesized deposition point on an actual animal route.
pub(super) fn carry_to(
    s: &mut State,
    w: &World,
    source_id: u32,
    count: u32,
    landing: Option<(u32, [f64; 2])>,
) -> Result<u32> {
    let source = s
        .seed_lots
        .get(&source_id)
        .ok_or(Error::Invalid("missing seed carriage lot"))?;
    if count == 0 || count > source.count {
        return Err(Error::Invalid("carriage seed inventory"));
    }
    let n = source.mg_n_per_seed;
    let c = source.mol_c_per_seed;
    let dest = if let Some((lot, [east_m, north_m])) = landing {
        if s.seed_lots.contains_key(&lot) {
            return Err(Error::Invalid("reused carriage lot"));
        }
        let cell = w
            .garden
            .grid()
            .locate(Metres(east_m), Metres(north_m))
            .ok_or(Error::Invalid("carriage landing outside plot"))?;
        w.scenario.forest_cell(&w.garden, east_m, north_m).map(|_| {
            (
                lot,
                SeedLot {
                    parent_lot: Some(source_id),
                    landed_at: Some(s.at),
                    east_m,
                    north_m,
                    cell,
                    count,
                    ..source.clone()
                },
            )
        })
    } else {
        None
    };
    let remaining = source.count - count;
    if remaining == 0 {
        s.seed_lots.remove(&source_id);
    } else {
        s.seed_lots.get_mut(&source_id).unwrap().count = remaining;
    }
    let exported = if let Some((id, d)) = dest {
        s.seed_lots.insert(id, d);
        0
    } else {
        count
    };
    let inactive = if landing.is_some() { exported } else { 0 };
    record_transport(s, count, exported - inactive, inactive, c, n);
    Ok(exported)
}
