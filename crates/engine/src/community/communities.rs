//! Install mapped opening communities as ordinary size classes before the origin is committed.
use super::*;
use crate::{
    Grid,
    forest_inventory::{DryMass, ReportedStock},
};

pub const MODEL: &str = "opening-communities";

/// Sparse stock totals at a committed boundary. An absent taxon or establishment date is unknown.
#[derive(Debug, Serialize)]
pub struct CommunityCensusRow {
    pub cell: CellId,
    pub opening_code: Option<u32>,
    pub taxon: Option<String>,
    pub established_at: Option<Tick>,
    pub records: usize,
    pub stems: u64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Debug, Serialize)]
pub struct CommunityCensus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_origin: Option<crate::forest_map::ProjectedOrigin>,
    pub format: &'static str,
    pub at: Tick,
    pub grid: Grid,
    pub opening_map_source: Option<String>,
    pub import_source: Option<CommunityImportSource>,
    pub opening_codes_north_to_south: Option<Vec<Vec<Option<u32>>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forest_domain: Option<ForestDomainCensus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_inventory: Option<ReferenceStockCensus>,
    pub rows: Vec<CommunityCensusRow>,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub state_sha256: String,
    pub report_code_sha256: String,
}

/// Whole UTC calendar years; a February 29 anniversary falls on February 28 in a common year.
pub(super) fn completed_years(entry: Tick, at: Tick) -> Result<u32> {
    use chrono::{DateTime, Datelike, Months};
    let date = |tick: Tick| {
        DateTime::from_timestamp(tick.0, 0).ok_or(Error::Invalid("unsupported forest age date"))
    };
    let (entry, at) = (date(entry)?, date(at)?);
    if at < entry {
        return Err(Error::Invalid("forest age precedes establishment"));
    }
    let years = (at.year() - entry.year()) as u32;
    let anniversary = entry
        .checked_add_months(Months::new(12 * years))
        .ok_or(Error::Invalid("unsupported forest anniversary"))?;
    Ok(years - u32::from(at < anniversary))
}

impl Plant {
    pub(super) fn establishment_date(&self) -> Option<Tick> {
        self.cohort
            .as_ref()
            .and_then(|c| c.established_at)
            .or_else(|| self.opening_class.as_ref()?.established_at)
            .or_else(|| self.seed_lot.map(|_| self.planted_at))
    }

    pub(super) fn census_taxon<'a>(
        &'a self,
        observed: &BTreeMap<PlantId, &'a str>,
    ) -> Option<&'a str> {
        self.cohort
            .as_ref()
            .map(|c| c.taxon.as_str())
            .or(self.seed_taxon.as_deref())
            .or_else(|| self.planting_record.as_ref()?.taxon.as_deref())
            .or_else(|| observed.get(&self.id).copied())
    }
}
impl Run {
    pub fn forest_projected_origin(&self) -> Option<crate::forest_map::ProjectedOrigin> {
        let scenario = &self.world.scenario;
        [
            scenario
                .opening_communities
                .as_ref()
                .and_then(|s| s.import_source.as_ref()),
            scenario
                .forest_domain
                .as_ref()
                .and_then(|s| s.import_source.as_ref()),
        ]
        .into_iter()
        .flatten()
        .find_map(|s| s.projected_map.as_ref().map(|m| m.origin))
    }
    pub(super) fn community_grid(&self) -> &Grid {
        let s = &self.world.scenario;
        s.opening_communities
            .as_ref()
            .map(|m| &m.grid)
            .or_else(|| s.forest_domain.as_ref().map(|d| &d.grid))
            .unwrap_or(self.garden().grid())
    }
    pub(super) fn inventory_taxa(&self) -> BTreeMap<PlantId, &str> {
        self.initial_inventories()
            .iter()
            .flat_map(|i| i.stems.iter().map(|s| (s.plant_id, s.taxon.as_str())))
            .collect()
    }
    pub fn community_census(&self) -> Result<CommunityCensus> {
        let map = self.world.scenario.opening_communities.as_ref();
        let domain = self.world.scenario.forest_domain.as_ref();
        let grid = self.community_grid();
        let observed = self.inventory_taxa();
        let mut groups = BTreeMap::new();
        for p in &self.state().plants {
            let cell = grid
                .locate(Metres(p.east_m), Metres(p.north_m))
                .ok_or(Error::Invalid("live stem outside census extent"))?;
            let taxon = p.census_taxon(&observed);
            let established = p.establishment_date();
            let row = groups
                .entry((cell.0, taxon, established.map(|t| t.0)))
                .or_insert_with(|| CommunityCensusRow {
                    cell,
                    opening_code: map.and_then(|m| {
                        m.rows_north_to_south[(grid.rows - 1 - cell.0 / grid.columns) as usize]
                            [(cell.0 % grid.columns) as usize]
                    }),
                    taxon: taxon.map(str::to_owned),
                    established_at: established,
                    records: 0,
                    stems: 0,
                    structural_mol_c: 0.,
                    reserve_mol_c: 0.,
                });
            row.records += 1;
            row.stems += u64::from(p.stems());
            row.structural_mol_c += p.structural_mol_c;
            row.reserve_mol_c += p.reserve_mol_c;
            if !row.structural_mol_c.is_finite() || !row.reserve_mol_c.is_finite() {
                return Err(Error::Invalid("community census stock overflow"));
            }
        }
        let rows: Vec<_> = groups.into_values().collect();
        Ok(CommunityCensus {
            projected_origin: self.forest_projected_origin(),
            format: "forest-community-census",
            at: self.state().at,
            grid: grid.clone(),
            opening_map_source: map.map(|m| m.source.clone()),
            import_source: map.and_then(|m| m.import_source.clone()),
            opening_codes_north_to_south: map.map(|m| m.rows_north_to_south.clone()),
            forest_domain: domain.map(|d| d.census(&rows)),
            reference_inventory: map.map(|m| m.reference_census(self)).transpose()?.flatten(),
            rows,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            state_sha256: self.state().hash()?,
            report_code_sha256: checksum(include_bytes!("communities.rs")),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpeningCommunities {
    pub(super) reference_inventory: Option<ReferenceInventorySource>,
    #[serde(skip)]
    last_mapped_id: Option<PlantId>,
    #[serde(skip)]
    reference_by_id: BTreeMap<PlantId, (usize, usize)>,
    import_source: Option<CommunityImportSource>,
    model: String,
    source: String,
    pub(super) grid: Grid,
    first_plant_id: PlantId,
    rows_north_to_south: Vec<Vec<Option<u32>>>,
    communities: Vec<Community>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommunityImportSource {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_map: Option<crate::forest_map::ProjectedMapSource>,
    pub base_scenario_sha256: String,
    pub legend_sha256: String,
    pub raster_sha256: String,
}

impl CommunityImportSource {
    pub(super) fn validate(&self, grid: &Grid) -> Result<()> {
        if let Some(map) = &self.projected_map {
            map.validate(grid)?;
        }
        if [
            &self.base_scenario_sha256,
            &self.legend_sha256,
            &self.raster_sha256,
        ]
        .iter()
        .any(|digest| digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::Invalid("map import SHA-256 metadata"));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Community {
    code: u32,
    cohorts: Vec<MappedCohort>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MappedCohort {
    reference_stock: Option<ReportedStock>,
    taxon: String,
    established_at: Option<Tick>,
    stems_per_cell: u32,
    stock_id: PlantId,
    root_zone: Option<u32>,
}

impl OpeningCommunities {
    pub(super) fn install(
        &mut self,
        garden: &Garden,
        domain: Option<&ecoregions::ForestDomain>,
        nursery: &[NurseryStock],
        plants: &mut Vec<Planting>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<()> {
        self.grid.cells()?;
        if let Some(source) = &self.import_source {
            source.validate(&self.grid)?;
        }
        if let (Some(a), Some(b)) = (
            self.import_source
                .as_ref()
                .and_then(|s| s.projected_map.as_ref()),
            domain
                .and_then(|d| d.import_source.as_ref())
                .and_then(|s| s.projected_map.as_ref()),
        ) && a.origin != b.origin
        {
            return Err(Error::Invalid(
                "community and ecoregion maps have different projected origins or CRS",
            ));
        }
        if let Some(reference) = &self.reference_inventory
            && (reference.table_source.trim().is_empty()
                || reference.map_source.trim().is_empty()
                || reference.table_sha256.len() != 64
                || !reference
                    .table_sha256
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit())
                || self.import_source.is_none())
        {
            return Err(Error::Invalid(
                "reference inventory needs identified table, map and import digests",
            ));
        }
        if domain
            .is_some_and(|d| d.grid.columns != self.grid.columns || d.grid.rows != self.grid.rows)
        {
            return Err(Error::Invalid(
                "community and ecoregion maps require the same forest inventory cells",
            ));
        }
        if self.model != MODEL
            || self.source.trim().is_empty()
            || !self.grid.same_extent(garden.grid())
            || self.rows_north_to_south.len() != self.grid.rows as usize
            || self
                .rows_north_to_south
                .iter()
                .any(|row| row.len() != self.grid.columns as usize)
        {
            return Err(Error::Invalid(
                "opening community model, source, extent or row dimensions",
            ));
        }
        let stocks: BTreeMap<_, _> = nursery.iter().map(|s| (s.id, s)).collect();
        let mut lookup = BTreeMap::new();
        for (index, community) in self.communities.iter().enumerate() {
            if lookup.insert(community.code, index).is_some() {
                return Err(Error::Invalid("duplicate community map code"));
            }
            let mut labels = std::collections::BTreeSet::new();
            for c in &community.cohorts {
                if c.reference_stock.is_some() != self.reference_inventory.is_some() {
                    return Err(Error::Invalid(
                        "reference stock and inventory provenance must be supplied together",
                    ));
                }
                if let Some(stock) = &c.reference_stock {
                    stock.dry_mass_kg(self.grid.width_m.0.powi(2))?;
                    if !labels.insert((&c.taxon, stock.age_class_years)) {
                        return Err(Error::Invalid("duplicate reference species-age class"));
                    }
                }
                if c.taxon.trim().is_empty()
                    || c.stems_per_cell == 0
                    || c.established_at.is_some_and(|date| date > garden.start())
                    || !stocks.contains_key(&c.stock_id)
                {
                    return Err(Error::Invalid(
                        "opening cohort needs a taxon, count, establishment time and known per-stem stock",
                    ));
                }
            }
        }
        // Assign one ID per cohort location in southwest-first order, never one per stem.
        let mut ids = self.first_plant_id.0..=u32::MAX;
        let mut expanded_bytes = 0;
        for (row, codes) in self.rows_north_to_south.iter().rev().enumerate() {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            for (col, code) in codes.iter().enumerate() {
                let cell = CellId((row * self.grid.columns as usize + col) as u32);
                if domain.is_some_and(|d| !d.active(cell)) {
                    if code.is_some_and(|c| {
                        !lookup
                            .get(&c)
                            .is_some_and(|&i| self.communities[i].cohorts.is_empty())
                    }) {
                        return Err(Error::Invalid(
                            "inactive land requires NoData or a defined empty community",
                        ));
                    }
                    continue;
                }
                let code =
                    code.ok_or(Error::Invalid("missing opening community on active land"))?;
                let &index = lookup
                    .get(&code)
                    .ok_or(Error::Invalid("undefined opening community map code"))?;
                let east = (col as f64 + 0.5) * self.grid.width_m.0;
                let north = (row as f64 + 0.5) * self.grid.width_m.0;
                for (member, c) in self.communities[index].cohorts.iter().enumerate() {
                    if plants.len() >= super::MAX_OPENING_PLANTS {
                        return Err(Error::Invalid(
                            "mapped stand exceeds opening plant record limit",
                        ));
                    }
                    let id = ids
                        .next()
                        .ok_or(Error::Invalid("mapped community plant IDs exhausted"))?;
                    let stock = stocks[&c.stock_id];
                    let mut plant = stock.specimen_at(PlantId(id), east, north);
                    let n = f64::from(c.stems_per_cell);
                    plant.structural_mol_c *= n;
                    plant.reserve_mol_c *= n;
                    plant.root_zone = c.root_zone;
                    plant.cohort = Some(SizeClass::opening(
                        c.taxon.clone(),
                        c.established_at,
                        c.stems_per_cell,
                        format!(
                            "opening_communities code {code}, nursery_stock {}",
                            stock.id.0
                        ),
                    ));
                    expanded_bytes += serde_json::to_vec(&plant)?.len();
                    if expanded_bytes > crate::garden::MAX_SCENARIO_BYTES {
                        return Err(Error::Invalid(
                            "mapped cohort expansion exceeds the living input byte limit",
                        ));
                    }
                    if c.reference_stock.is_some() {
                        self.reference_by_id.insert(PlantId(id), (index, member));
                    }
                    self.last_mapped_id = Some(plant.id);
                    plants.push(plant);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceInventorySource {
    pub table_source: String,
    pub map_source: String,
    pub table_sha256: String,
}

#[derive(Debug, Serialize)]
pub struct ReferenceStockCensus {
    pub source: ReferenceInventorySource,
    pub opening_at: Tick,
    pub unlinked_living_stems: u64,
    pub rows: Vec<ReferenceStockRow>,
}

#[derive(Debug, Serialize)]
pub struct ReferenceStockRow {
    pub plant_id: PlantId,
    pub cell: CellId,
    pub opening_code: u32,
    pub taxon: String,
    pub reported_stock: ReportedStock,
    pub reported_dry_mass_kg_at_opening: DryMass,
    pub stock_id: PlantId,
    pub established_at: Option<Tick>,
    pub opening_stems: u32,
    pub living_stems: u32,
    pub living_wood_mol_c: Option<f64>,
    pub living_leaf_mol_c: Option<f64>,
}

impl OpeningCommunities {
    pub(super) fn owns_class(&self, id: PlantId) -> bool {
        self.first_plant_id <= id && self.last_mapped_id.is_some_and(|last| id <= last)
    }

    fn reference_census(&self, run: &Run) -> Result<Option<ReferenceStockCensus>> {
        let Some(source) = &self.reference_inventory else {
            return Ok(None);
        };
        let origin = &run.world.origin;
        // A fully resolved source can disappear from the live stand while its
        // published inventory row remains. Roll up surviving members by source ID.
        let mut living = BTreeMap::<PlantId, (u32, f64, f64)>::new();
        let mut unlinked_living_stems = 0;
        for plant in &run.state().plants {
            let id = plant.opening_class.as_ref().map_or(plant.id, |c| c.id);
            if !self.reference_by_id.contains_key(&id) {
                unlinked_living_stems += u64::from(plant.stems());
                continue;
            }
            let group = living.entry(id).or_default();
            group.0 += plant.stems();
            if let Some(organs) = &plant.organs {
                group.1 += organs.wood_mol_c;
                group.2 += organs.leaf_mol_c;
            }
        }
        let templates = run.planting_templates();
        let tracks_organs = run.world.scenario.organ_allocation.is_some();
        let area = self.grid.width_m.0.powi(2);
        let mut rows = Vec::with_capacity(self.reference_by_id.len());
        for (&plant_id, &(index, member)) in &self.reference_by_id {
            let class = &self.communities[index];
            let c = &class.cohorts[member];
            let stock = c
                .reference_stock
                .as_ref()
                .ok_or(Error::Invalid("missing opening reference stock"))?;
            let i = templates
                .binary_search_by_key(&plant_id, |p| p.id)
                .map_err(|_| Error::Invalid("missing opening reference cohort"))?;
            let opening = &templates[i];
            let cell = self
                .grid
                .locate(Metres(opening.east_m), Metres(opening.north_m))
                .ok_or(Error::Invalid("reference cohort outside forest grid"))?;
            let (stems, wood, leaf) = living.get(&plant_id).copied().unwrap_or_default();
            rows.push(ReferenceStockRow {
                plant_id,
                cell,
                opening_code: class.code,
                taxon: c.taxon.clone(),
                reported_stock: stock.clone(),
                reported_dry_mass_kg_at_opening: stock.dry_mass_kg(area)?,
                stock_id: c.stock_id,
                established_at: c.established_at,
                opening_stems: c.stems_per_cell,
                living_stems: stems,
                living_wood_mol_c: tracks_organs.then_some(wood),
                living_leaf_mol_c: tracks_organs.then_some(leaf),
            });
        }
        Ok(Some(ReferenceStockCensus {
            source: source.clone(),
            opening_at: origin.at,
            unlinked_living_stems,
            rows,
        }))
    }
}
