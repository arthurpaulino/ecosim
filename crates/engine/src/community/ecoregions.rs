//! Spatial scope of forest stems and propagules within a surveyed physical site.
use super::*;
use crate::Grid;
pub const MODEL: &str = "forest-ecoregions";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ForestDomain {
    model: String,
    pub(super) grid: Grid,
    pub(super) rows_north_to_south: Vec<Vec<u32>>,
    regions: Vec<Region>,
    source: String,
    pub(super) import_source: Option<CommunityImportSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    code: u32,
    name: String,
    description: Option<String>,
    active: bool,
    #[serde(skip)]
    cells: usize,
}

#[derive(Debug, Serialize)]
pub struct RegionCensus {
    pub code: u32,
    pub name: String,
    pub description: Option<String>,
    pub active: bool,
    pub cells: usize,
    pub area_m2: f64,
    pub stems: u64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Debug, Serialize)]
pub struct ForestDomainCensus {
    pub source: String,
    pub import_source: Option<CommunityImportSource>,
    pub rows_north_to_south: Vec<Vec<u32>>,
    pub active_area_m2: f64,
    pub inactive_area_m2: f64,
    pub regions: Vec<RegionCensus>,
}

impl ForestDomain {
    pub(super) fn prepare(&mut self, site: &Grid) -> Result<()> {
        let cells = self.grid.cells()?;
        if self.model != MODEL
            || self.source.trim().is_empty()
            || !self.grid.same_extent(site)
            || !positive(self.grid.width_m.0.powi(2) * cells as f64)
            || self.rows_north_to_south.len() != self.grid.rows as usize
            || self
                .rows_north_to_south
                .iter()
                .any(|r| r.len() != self.grid.columns as usize)
        {
            return Err(Error::Invalid(
                "ecoregion model, source, extent or dimensions",
            ));
        }
        if let Some(source) = &self.import_source {
            source.validate(&self.grid)?;
        }
        self.regions.sort_by_key(|r| r.code);
        if self.regions.windows(2).any(|w| w[0].code == w[1].code)
            || self.regions.iter().any(|r| r.name.trim().is_empty())
        {
            return Err(Error::Invalid(
                "unknown ecoregion code or invalid ecoregion legend",
            ));
        }
        for code in self.rows_north_to_south.iter().flatten() {
            let index = self
                .index(*code)
                .ok_or(Error::Invalid("unknown ecoregion map code"))?;
            self.regions[index].cells += 1;
        }
        Ok(())
    }

    fn index(&self, code: u32) -> Option<usize> {
        self.regions.binary_search_by_key(&code, |r| r.code).ok()
    }
    pub(super) fn code(&self, cell: CellId) -> u32 {
        self.rows_north_to_south[(self.grid.rows - 1 - cell.0 / self.grid.columns) as usize]
            [(cell.0 % self.grid.columns) as usize]
    }
    pub(super) fn active(&self, cell: CellId) -> bool {
        self.regions[self
            .index(self.code(cell))
            .expect("validated ecoregion code")]
        .active
    }

    fn areas_m2(&self) -> [f64; 2] {
        let (mut active, mut inactive) = (0usize, 0usize);
        for r in &self.regions {
            if r.active {
                active += r.cells;
            } else {
                inactive += r.cells;
            }
        }
        let area = self.grid.width_m.0.powi(2);
        [active as f64 * area, inactive as f64 * area]
    }

    pub(super) fn census(&self, rows: &[CommunityCensusRow]) -> ForestDomainCensus {
        let mut regions: Vec<_> = self
            .regions
            .iter()
            .map(|r| RegionCensus {
                code: r.code,
                name: r.name.clone(),
                description: r.description.clone(),
                active: r.active,
                cells: r.cells,
                area_m2: r.cells as f64 * self.grid.width_m.0.powi(2),
                stems: 0,
                structural_mol_c: 0.,
                reserve_mol_c: 0.,
            })
            .collect();
        let [active_area_m2, inactive_area_m2] = self.areas_m2();
        for row in rows {
            let region = &mut regions[self
                .index(self.code(row.cell))
                .expect("validated ecoregion code")];
            region.stems += row.stems;
            region.structural_mol_c += row.structural_mol_c;
            region.reserve_mol_c += row.reserve_mol_c;
        }
        ForestDomainCensus {
            source: self.source.clone(),
            import_source: self.import_source.clone(),
            rows_north_to_south: self.rows_north_to_south.clone(),
            regions,
            active_area_m2,
            inactive_area_m2,
        }
    }
}

impl Scenario {
    pub(super) fn forest_cell(&self, garden: &Garden, east: f64, north: f64) -> Option<CellId> {
        let (e, n) = (Metres(east), Metres(north));
        if let Some(domain) = &self.forest_domain
            && !domain.active(domain.grid.locate(e, n)?)
        {
            return None;
        }
        garden.grid().locate(e, n)
    }
}

impl Run {
    /// Active and inactive stem-inventory area within the physical rectangle.
    pub fn forest_areas_m2(&self) -> Option<[f64; 2]> {
        self.world
            .scenario
            .forest_domain
            .as_ref()
            .map(ForestDomain::areas_m2)
    }
}

/// Mark an exact number of standing stems on a committed census for a later intervention.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalThinning {
    pub census_at: Tick,
    pub at: Tick,
    pub region: u32,
    pub stems: u64,
    pub selection_seed: u64,
    pub fate: StemFate,
}

impl Run {
    pub fn regional_thinning_events(&self, plan: &RegionalThinning) -> Result<Vec<Event>> {
        plan.fate
            .validate(self.world.scenario.organ_allocation.is_some())?;
        let domain = self
            .world
            .scenario
            .forest_domain
            .as_ref()
            .ok_or(Error::Invalid(
                "regional thinning requires a forest ecoregion map",
            ))?;
        let region = domain
            .index(plan.region)
            .ok_or(Error::Invalid("unknown thinning ecoregion"))?;
        if !domain.regions[region].active
            || plan.stems == 0
            || plan.census_at != self.state().at
            || plan.at <= plan.census_at
            || !self.garden().covers(plan.at)
            || (plan.at.0 - self.garden().start().0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "regional thinning requires an active region, positive count, current census and future integration boundary",
            ));
        }
        // State order is stable by plant ID. Every live record contributes by its stem count.
        let mut candidates = Vec::new();
        let mut total = 0u64;
        for p in &self.state().plants {
            let cell = domain
                .grid
                .locate(Metres(p.east_m), Metres(p.north_m))
                .ok_or(Error::Invalid("stem outside ecoregion map"))?;
            if domain.code(cell) == plan.region {
                total += u64::from(p.stems());
                candidates.push(p);
            }
        }
        if plan.stems > total {
            return Err(Error::Invalid(
                "thinning exceeds living stems in selected region at marking census",
            ));
        }
        let word = crate::random_word(
            plan.selection_seed,
            "ecoregion-thinning-plan",
            CellId(0),
            plan.census_at,
            u64::from(plan.region),
        );
        let mut allocation = allocation::WeightedCounts::new(plan.stems, total, word);
        let sequence = self.next_sequence()?;
        let mut events = Vec::new();
        for p in candidates {
            let stems = allocation.take(p.stems()) as u32;
            if stems > 0 {
                let offset = events.len() as u32;
                events.push(Event {
                    at: plan.at,
                    sequence: sequence
                        .checked_add(offset)
                        .ok_or(Error::Invalid("event sequence overflow"))?,
                    action: Action::ThinStems {
                        plant: p.id,
                        stems,
                        fate: plan.fate,
                    },
                });
            }
        }
        if events.len() > 16384 - self.events.len() {
            return Err(Error::Invalid(
                "marked stand removals exceed remaining event limit",
            ));
        }
        Ok(events)
    }
}
