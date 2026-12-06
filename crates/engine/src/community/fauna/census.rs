//! Count realized passages while replaying one population on its native patch graph.
use super::*;

pub(in crate::living) struct MovementTally {
    pub(super) population: u32,
    pub(super) counts: BTreeMap<(u32, Destination), u64>,
}

#[derive(Serialize)]
pub struct RouteCount {
    /// None is an explicit departure from the simulated plot.
    pub destination_patch: Option<u32>,
    pub weight: u32,
    pub passages: u64,
}

#[derive(Serialize)]
pub struct PatchCensus {
    pub habitat: String,
    pub west_m: f64,
    pub east_m: f64,
    pub south_m: f64,
    pub north_m: f64,
    pub opening: u64,
    pub closing: u64,
    pub from_other_patches: u64,
    pub to_other_patches: u64,
    pub immigrated: u64,
    pub emigrated: u64,
    pub routes: Vec<RouteCount>,
}

#[derive(Serialize)]
pub struct HabitatCensus {
    pub format: &'static str,
    pub model: &'static str,
    pub population: u32,
    pub taxon: String,
    pub provenance: String,
    pub start_utc_s: Tick,
    pub end_utc_s: Tick,
    pub period_seconds: i64,
    pub movement_occasions: u64,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub opening_state_sha256: String,
    pub closing_state_sha256: String,
    pub report_code_sha256: String,
    pub patches: BTreeMap<u32, PatchCensus>,
    pub immigration: Vec<Arrival>,
}

impl Run {
    pub fn animal_taxa(&self) -> impl Iterator<Item = (u32, &str)> {
        self.world
            .scenario
            .habitat_movement
            .iter()
            .flat_map(|h| h.populations.iter().map(|p| (p.id, p.taxon.as_str())))
    }

    /// Count passages in (start, end]. Both endpoints are committed boundaries.
    /// Replay privately so a cancelled census cannot move the active branch.
    pub fn habitat_census(
        &self,
        population: u32,
        start: Tick,
        end: Tick,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<HabitatCensus> {
        let graph = self
            .world
            .scenario
            .habitat_movement
            .as_ref()
            .ok_or(Error::Invalid("no habitat movement model"))?;
        let pop = graph
            .populations
            .iter()
            .find(|p| p.id == population)
            .ok_or(Error::Invalid("unknown animal population"))?;
        let origin = self.garden().start();
        if start < origin
            || end < start
            || end > self.garden().end_exclusive()
            || (end.0 - origin.0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "habitat census requires ordered, covered integration boundaries",
            ));
        }
        let mut run = self.clone();
        run.seek_interruptible(start, &mut cancelled)?;
        let opening = run.snapshot();
        let mut tally = MovementTally {
            population,
            counts: BTreeMap::new(),
        };
        while run.state().at < end {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            run.current = Arc::new(run.advance(None, Some(&mut tally), None, &mut cancelled)?);
        }
        let a = &opening.fauna[&population];
        let b = &run.state().fauna[&population];
        let mut patches: BTreeMap<_, _> = graph
            .patches
            .iter()
            .map(|p| {
                (
                    p.id,
                    PatchCensus {
                        habitat: p.habitat.clone(),
                        west_m: p.west_m,
                        east_m: p.east_m,
                        south_m: p.south_m,
                        north_m: p.north_m,
                        opening: a.in_patch[&p.id],
                        closing: b.in_patch[&p.id],
                        from_other_patches: 0,
                        to_other_patches: 0,
                        immigrated: 0,
                        emigrated: 0,
                        routes: Vec::new(),
                    },
                )
            })
            .collect();
        let mut between = 0;
        for row in &pop.rows {
            for route in &row.routes {
                let n = tally
                    .counts
                    .get(&(row.patch, route.destination))
                    .copied()
                    .unwrap_or(0);
                let destination = match route.destination {
                    Destination::Outside => None,
                    Destination::Patch(id) => Some(id),
                };
                if let Some(id) = destination
                    && id != row.patch
                {
                    patches.get_mut(&id).unwrap().from_other_patches += n;
                }
                let patch = patches.get_mut(&row.patch).unwrap();
                match destination {
                    None => patch.emigrated += n,
                    Some(id) if id != row.patch => {
                        patch.to_other_patches += n;
                        between += n;
                    }
                    _ => {}
                }
                patch.routes.push(RouteCount {
                    destination_patch: destination,
                    weight: route.weight,
                    passages: n,
                });
            }
        }
        let mut immigration = Vec::new();
        let first = graph.immigration.partition_point(|a| a.at <= start);
        for arrival in graph.immigration[first..]
            .iter()
            .take_while(|a| a.at <= end)
            .filter(|a| a.population == population)
        {
            patches.get_mut(&arrival.patch).unwrap().immigrated += u64::from(arrival.individuals);
            immigration.push(arrival.clone());
        }
        if patches.values().any(|p| {
            p.opening + p.from_other_patches + p.immigrated
                != p.closing + p.to_other_patches + p.emigrated
        }) || patches.values().map(|p| p.immigrated).sum::<u64>() != b.immigrated - a.immigrated
            || patches.values().map(|p| p.emigrated).sum::<u64>() != b.emigrated - a.emigrated
            || between != b.between_patch_transfers - a.between_patch_transfers
        {
            return Err(Error::Invalid(
                "habitat census disagrees with committed abundance or transfers",
            ));
        }
        if cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(HabitatCensus {
            format: "habitat-census",
            model: FAUNA_MODEL,
            population,
            taxon: pop.taxon.clone(),
            provenance: graph.provenance.clone(),
            start_utc_s: start,
            end_utc_s: end,
            period_seconds: graph.period_seconds,
            movement_occasions: (((end.0 - origin.0) / graph.period_seconds)
                - ((start.0 - origin.0) / graph.period_seconds))
                as u64,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            opening_state_sha256: opening.hash()?,
            closing_state_sha256: run.state().hash()?,
            report_code_sha256: checksum(include_bytes!("census.rs")),
            patches,
            immigration,
        })
    }
}
