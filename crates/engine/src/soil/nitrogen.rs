//! Prescribed flows of tracked elemental nitrogen, in whole milligrams.
use super::*;
#[path = "nitrogen/field.rs"]
mod field;
pub use field::SurfaceNitrogenField;

pub const NITROGEN_MODEL: &str = "prescribed-nitrogen";

#[derive(Clone, Debug, Default, Serialize)]
pub struct SurfacePools {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_topsoil: Option<ActiveTopsoil>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dead_tissues: Option<DeadTissues>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaf_litter: Option<LeafLitter>,
    pub mineral_mg_n: u64,
    pub residue_mg_n: u64,
    pub residue_mol_c: f64,
}

/// Actual movement for an event at the current boundary. Its sequence identifies
/// the full request in the run's management log.
#[derive(Clone, Debug, Serialize)]
pub struct NitrogenTransfer {
    pub sequence: u32,
    pub moved_mg_n: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Nitrogen {
    #[serde(skip_serializing_if = "zero_n")]
    pub opening_organic_mg_n: u64,
    #[serde(skip_serializing_if = "zero_n")]
    pub in_seeds_mg_n: u64,
    pub boundary_transfers: Vec<NitrogenTransfer>,
    pub surface: BTreeMap<u32, SurfacePools>,
    pub fixed_mg_n: u64,
    pub applied_mg_n: u64,
    pub exported_mg_n: u64,
    #[serde(default, skip_serializing_if = "zero_n")]
    pub leached_mg_n: u64,
    pub mineralized_mg_n: u64,
    pub uptake_mg_n: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "process", rename_all = "snake_case", deny_unknown_fields)]
pub enum NitrogenFlow {
    Exchange {
        from_enu_m: [f64; 2],
        to_enu_m: [f64; 2],
        max_mg_n: u32,
    },
    Fix {
        plant: PlantId,
        mg_n: u32,
    },
    Apply {
        east_m: f64,
        north_m: f64,
        mg_n: u32,
    },
    Mineralize {
        east_m: f64,
        north_m: f64,
        max_mg_n: u32,
    },
    Uptake {
        plant: PlantId,
        east_m: f64,
        north_m: f64,
        max_mg_n: u32,
    },
}

impl World {
    pub(super) fn nitrogen_key(&self, east: f64, north: f64) -> Result<u32> {
        match &self.nitrogen_tiles {
            Some(map) => map.locate(east, north),
            None => self
                .garden
                .grid()
                .locate(Metres(east), Metres(north))
                .map(|id| id.0),
        }
        .ok_or(Error::Invalid("nitrogen pool outside support"))
    }
    pub(super) fn litter_key(&self, p: &Plant) -> Result<u32> {
        self.nitrogen_key(p.east_m, p.north_m)
    }
}
impl NitrogenFlow {
    pub(super) fn valid(&self, w: &World, active: &BTreeMap<PlantId, u32>) -> bool {
        let g = &w.garden;
        let point = |east, north| g.grid().locate(Metres(east), Metres(north)).is_some();
        match *self {
            Self::Exchange {
                from_enu_m,
                to_enu_m,
                max_mg_n,
            } => {
                max_mg_n > 0
                    && w.nitrogen_tiles
                        .as_ref()
                        .and_then(|m| m.face(from_enu_m, to_enu_m))
                        .is_some()
            }
            Self::Fix { plant, mg_n } => active.contains_key(&plant) && mg_n > 0,
            Self::Apply {
                east_m,
                north_m,
                mg_n,
            } => mg_n > 0 && point(east_m, north_m),
            Self::Mineralize {
                east_m,
                north_m,
                max_mg_n,
            } => max_mg_n > 0 && point(east_m, north_m),
            Self::Uptake {
                plant,
                east_m,
                north_m,
                max_mg_n,
            } => active.contains_key(&plant) && max_mg_n > 0 && point(east_m, north_m),
        }
    }
    pub(super) fn apply(
        &self,
        sequence: u32,
        w: &World,
        s: &mut State,
        requests: &mut Requests,
    ) -> Result<()> {
        let n = s.nitrogen.get_or_insert_with(Nitrogen::default);
        let locate = |east, north| {
            w.garden
                .grid()
                .locate(Metres(east), Metres(north))
                .ok_or(Error::Invalid("nitrogen location"))
        };
        let index = |id| {
            s.plants
                .binary_search_by_key(&id, |p| p.id)
                .map_err(|_| Error::Invalid("nitrogen plant"))
        };
        let moved = match *self {
            Self::Exchange {
                from_enu_m,
                to_enu_m,
                max_mg_n,
            } => {
                let (source, dest) = w
                    .nitrogen_tiles
                    .as_ref()
                    .and_then(|m| m.face(from_enu_m, to_enu_m))
                    .ok_or(Error::Invalid("exchange requires adjacent native cells"))?;
                let mut moved = 0;
                if source != dest
                    && let Some(pool) = n.surface.get_mut(&source)
                {
                    moved = pool.mineral_mg_n.min(u64::from(max_mg_n));
                    pool.mineral_mg_n -= moved;
                    if moved > 0 {
                        n.surface.entry(dest).or_default().mineral_mg_n += moved;
                    }
                }
                moved
            }
            Self::Fix { plant, mg_n } => {
                let i = index(plant)?;
                s.plants[i].tracked_mg_n += u64::from(mg_n);
                n.fixed_mg_n += u64::from(mg_n);
                u64::from(mg_n)
            }
            Self::Apply {
                east_m,
                north_m,
                mg_n,
            } => {
                n.surface
                    .entry(w.nitrogen_key(east_m, north_m)?)
                    .or_default()
                    .mineral_mg_n += u64::from(mg_n);
                n.applied_mg_n += u64::from(mg_n);
                u64::from(mg_n)
            }
            Self::Mineralize {
                east_m,
                north_m,
                max_mg_n,
            } => {
                if let Some(pool) = n.surface.get_mut(&w.nitrogen_key(east_m, north_m)?) {
                    let released = pool.residue_mg_n.min(u64::from(max_mg_n));
                    pool.residue_mg_n -= released;
                    if pool.residue_mg_n == 0
                        && let Some(transfer) = pool
                            .active_topsoil
                            .as_mut()
                            .and_then(|s| s.detritus.as_mut())
                    {
                        transfer.pending_organic_mg_n = 0.;
                    }
                    pool.mineral_mg_n += released;
                    n.mineralized_mg_n += released;
                    released
                } else {
                    0
                }
            }
            Self::Uptake {
                plant,
                east_m,
                north_m,
                max_mg_n,
            } => {
                let cell = locate(east_m, north_m)?;
                let i = index(plant)?;
                let p = &mut s.plants[i];
                let access =
                    if let (Some(layout), Some(zone)) = (&w.scenario.physical_soil, p.root_zone) {
                        layout.contains_point(zone, east_m, north_m)
                    } else if p.root_access.is_empty() {
                        p.cell == cell
                    } else {
                        p.root_access.iter().any(|r| r.store == cell.0)
                    };
                if access {
                    let claim = requests
                        .cells
                        .entry(w.nitrogen_key(east_m, north_m)?)
                        .or_default()
                        .entry(i)
                        .or_default();
                    claim.requested += u64::from(max_mg_n);
                    claim.events.push((sequence, max_mg_n));
                } else {
                    n.record(sequence, 0);
                }
                return Ok(());
            }
        };
        n.record(sequence, moved);
        Ok(())
    }
}
impl State {
    pub(super) fn export_seed_n(&mut self, amount: u64) {
        if amount > 0 {
            let n = self.nitrogen.as_mut().expect("seed nitrogen present");
            n.in_seeds_mg_n -= amount;
            n.exported_mg_n += amount;
        }
    }
}
impl Nitrogen {
    pub(super) fn record(&mut self, sequence: u32, moved_mg_n: u64) {
        self.boundary_transfers.push(NitrogenTransfer {
            sequence,
            moved_mg_n,
        });
    }
    pub fn residual_mg_n(&self, plants: &[Plant]) -> i64 {
        // Opening layer cells and event counts are bounded, each contributing at most u32::MAX mg.
        let stored = self
            .surface
            .values()
            .map(|s| {
                s.mineral_mg_n
                    + s.residue_mg_n
                    + s.active_topsoil.as_ref().map_or(0, |p| p.organic_mg_n)
            })
            .sum::<u64>()
            + plants.iter().map(|p| p.tracked_mg_n).sum::<u64>()
            + self.in_seeds_mg_n;
        (stored + self.exported_mg_n + self.leached_mg_n) as i64
            - (self.opening_organic_mg_n + self.applied_mg_n + self.fixed_mg_n) as i64
    }
}

#[derive(Default)]
struct Claim {
    requested: u64,
    granted: u64,
    events: Vec<(u32, u32)>,
}

#[derive(Default)]
pub(super) struct Requests {
    // Plant indices are stable during settlement and ordered by plant ID.
    cells: BTreeMap<u32, BTreeMap<usize, Claim>>,
}

impl Requests {
    pub(super) fn settle(self, state: &mut State) {
        let Some(n) = &mut state.nitrogen else { return };
        for (cell, mut claims) in self.cells {
            let demand: u64 = claims.values().map(|c| c.requested).sum();
            let available = n.surface.get(&cell).map_or(0, |p| p.mineral_mg_n);
            let supply = demand.min(available);
            let mut remaining = supply;
            let mut remainders = Vec::new();
            for (&plant, claim) in &mut claims {
                // A boundary may import multiple u32 pulses. Widen before multiplying.
                let product = u128::from(claim.requested) * u128::from(supply);
                claim.granted = (product / u128::from(demand)) as u64;
                remaining -= claim.granted;
                remainders.push((std::cmp::Reverse(product % u128::from(demand)), plant));
            }
            // Largest remainders receive the remaining whole mg, with ties by plant ID.
            remainders.sort_unstable();
            for (_, plant) in remainders.into_iter().take(remaining as usize) {
                claims.get_mut(&plant).expect("ranked claim").granted += 1;
            }
            if let Some(pool) = n.surface.get_mut(&cell) {
                pool.mineral_mg_n -= supply;
            }
            n.uptake_mg_n += supply;
            for (plant, claim) in claims {
                state.plants[plant].tracked_mg_n += claim.granted;
                // Repeated requests by one plant share its single entitlement.
                let mut grant = claim.granted;
                for (sequence, amount) in claim.events {
                    let moved = grant.min(u64::from(amount));
                    n.record(sequence, moved);
                    grant -= moved;
                }
            }
        }
        n.boundary_transfers.sort_by_key(|t| t.sequence);
    }
}
