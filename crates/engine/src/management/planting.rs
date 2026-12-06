//! Resolve planting-stock prescriptions into ordinary branch-local events.
use super::*;

/// One off-site planting-stock description. No position, live identity or on-plot mass.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NurseryStock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown_survey: Option<Arc<CrownSurvey>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub woody_profile: Option<u32>,
    pub id: PlantId,
    pub label: String,
    pub provenance: String,
    pub form: Form,
    pub leaf_profile: Option<u32>,
    pub height_m: f64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<RootShare>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rooting_depth_m: Option<f64>,
}

impl NurseryStock {
    /// Place one individual with the stock defaults. Physical root zones belong to the site.
    pub fn specimen_at(&self, id: PlantId, east_m: f64, north_m: f64) -> Planting {
        Planting {
            crown_survey: self.crown_survey.clone(),
            woody_profile: self.woody_profile,
            id,
            east_m,
            north_m,
            form: self.form,
            leaf_profile: self.leaf_profile,
            height_m: self.height_m,
            structural_mol_c: self.structural_mol_c,
            reserve_mol_c: self.reserve_mol_c,
            roots: self.roots.clone(),
            rooting_depth_m: self.rooting_depth_m,
            root_zone: None,
            cohort: None,
        }
    }
}

impl Scenario {
    pub(super) fn validate_nursery(&self, layers: usize) -> Result<()> {
        if self.nursery_stock.len() > 1024
            || self.nursery_stock.windows(2).any(|p| p[0].id == p[1].id)
        {
            return Err(Error::Invalid(
                "duplicate or excessive nursery stock entries",
            ));
        }
        for stock in &self.nursery_stock {
            if stock.label.trim().is_empty()
                || stock.provenance.trim().is_empty()
                || !positive(stock.height_m)
                || !positive(stock.structural_mol_c)
                || !stock.reserve_mol_c.is_finite()
                || stock.reserve_mol_c < 0.
                || self
                    .plants
                    .binary_search_by_key(&stock.id, |p| p.id)
                    .is_ok()
            {
                return Err(Error::Invalid(
                    "nursery stock dimensions, carbon, source or template ID",
                ));
            }
            if let Some(survey) = &stock.crown_survey {
                survey.validate(stock.form, false, stock.height_m)?;
            }
            self.check_woody_profile(stock.woody_profile, stock.form, false)?;
            self.resolve_leaf(stock.leaf_profile, stock.form)?;
            let layered = self.physical_soil.is_none() && layers > 1;
            if stock.roots.is_some() && stock.rooting_depth_m.is_some() {
                return Err(Error::Invalid(
                    "nursery stock cannot specify both roots and rooting_depth_m",
                ));
            }
            if let Some(depth) = stock.rooting_depth_m
                && (!positive(depth) || depth > 100.0 || self.physical_soil.is_some())
            {
                return Err(Error::Invalid("invalid nursery rooting_depth_m"));
            }
            if (stock.roots.is_some() || (layered && stock.rooting_depth_m.is_some())) != layered {
                return Err(Error::Invalid(
                    "nursery root shares or rooting_depth_m require layered bucket soil",
                ));
            }
            if let Some(roots) = &stock.roots {
                let mut targets = std::collections::BTreeSet::new();
                if roots.is_empty()
                    || roots.len() > 64
                    || roots.iter().any(|r| {
                        r.layer as usize >= layers
                            || r.parts == 0
                            || !targets.insert((r.east_cells, r.north_cells, r.layer))
                    })
                {
                    return Err(Error::Invalid("invalid or duplicate nursery root shares"));
                }
            }
        }
        Ok(())
    }
}

/// Field identity for one tagged transplant. A nursery template height is never a measurement.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantingRecord {
    pub source: String,
    pub tag: String,
    /// Identification recorded for this newly planted stem on the field sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_height_m: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedPlanting {
    pub at: Tick,
    pub template: PlantId,
    pub east_m: f64,
    pub north_m: f64,
    pub action: PlantingMethod,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlantingMethod {
    Transplant {
        root_zone: Option<u32>,
        record: Option<PlantingRecord>,
    },
    Sow {
        taxon: Option<String>,
        count: u32,
        mol_c_per_seed: f64,
    },
}

// Allocate from a namespace only when this batch uses it. The final u32 is usable.
fn allocate(last: &mut Option<u32>, first: impl FnOnce() -> Result<u32>) -> Result<u32> {
    let id = match *last {
        None => first()?,
        Some(id) => id
            .checked_add(1)
            .ok_or(Error::Invalid("planting plan ID exhausted"))?,
    };
    *last = Some(id);
    Ok(id)
}

impl Run {
    pub fn nursery_stock(&self) -> &[NurseryStock] {
        &self.world.scenario.nursery_stock
    }

    fn stock_at(&self, placement: &PlannedPlanting) -> Result<Planting> {
        let id = placement.template;
        if let Ok(i) = self.nursery_stock().binary_search_by_key(&id, |s| s.id) {
            let s = &self.nursery_stock()[i];
            return Ok(s.specimen_at(id, placement.east_m, placement.north_m));
        }
        let stocks = self.planting_templates();
        let i = stocks
            .binary_search_by_key(&id, |s| s.id)
            .map_err(|_| Error::Invalid("unknown planting template"))?;
        let mut specimen = stocks[i].one_stem()?;
        specimen.east_m = placement.east_m;
        specimen.north_m = placement.north_m;
        Ok(specimen)
    }

    /// Resolve against the branch, including reservations for future events and recruits.
    /// The normal schedule validator checks the complete timeline before installation.
    pub fn planting_events(&self, plantings: &[PlannedPlanting]) -> Result<Vec<Event>> {
        if plantings.is_empty() || plantings.len() > 16384 - self.events.len() {
            return Err(Error::Invalid(
                "planting plan size exceeds remaining event limit or is empty",
            ));
        }
        let sequence = self.next_sequence()?;
        let (mut last_stem, mut last_lot) = (None, None);
        let mut events = Vec::with_capacity(plantings.len());
        for (index, p) in plantings.iter().enumerate() {
            let stock = self.stock_at(p)?;
            let action = match p.action {
                PlantingMethod::Transplant {
                    root_zone,
                    ref record,
                } => {
                    let mut specimen = stock;
                    specimen.id =
                        PlantId(allocate(&mut last_stem, || Ok(self.next_plant_id()?.0))?);
                    if let Some(zone) = root_zone {
                        specimen.root_zone = Some(zone);
                    }
                    if let Some(h) = record.as_ref().and_then(|r| r.measured_height_m) {
                        specimen.height_m = h;
                    }
                    Action::Transplant {
                        specimen: Box::new(specimen),
                        record: record.clone(),
                    }
                }
                PlantingMethod::Sow {
                    ref taxon,
                    count,
                    mol_c_per_seed,
                } => Action::Sow {
                    taxon: taxon.clone(),
                    lot: allocate(&mut last_lot, || self.next_seed_lot_id())?,
                    form: stock.form,
                    leaf_profile: stock.leaf_profile,
                    east_m: p.east_m,
                    north_m: p.north_m,
                    count,
                    mol_c_per_seed,
                },
            };
            events.push(Event {
                at: p.at,
                sequence: sequence
                    .checked_add(index as u32)
                    .ok_or(Error::Invalid("event sequence overflow"))?,
                action,
            });
        }
        Ok(events)
    }
}

/// Sow one user-supplied stock across selected, equal-area reporting cells.
/// Cells are the treatment support. Each nonempty cell owns one grouped seed lot.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AreaSowing {
    at: Tick,
    template: PlantId,
    taxon: Option<String>,
    cells: Vec<u32>,
    seeds_per_m2: f64,
    mol_c_per_seed: f64,
}

impl AreaSowing {
    pub(super) fn events(mut self, run: &Run) -> Result<Vec<Event>> {
        let grid = run.garden().grid();
        cell_application::sorted_cells(run, &mut self.cells)?;
        if !positive(self.seeds_per_m2) || !positive(self.mol_c_per_seed) {
            return Err(Error::Invalid(
                "sowing requires positive seed rate and seed carbon",
            ));
        }
        let n = self.cells.len() as u64;
        let width = grid.width_m.0;
        let total = ((n as f64 * width * width) * self.seeds_per_m2).round();
        if !(1. ..=f64::from(u32::MAX)).contains(&total) {
            return Err(Error::Invalid(
                "area sowing must round to 1–4294967295 seeds",
            ));
        }
        let total = total as u64;
        let mut positions = Vec::with_capacity(total.min(n) as usize);
        let mut assigned = 0;
        for (i, cell) in self.cells.into_iter().enumerate() {
            let through = (total * (i as u64 + 1) + n / 2) / n;
            let count = (through - assigned) as u32;
            assigned = through;
            if count > 0 {
                positions.push(PlannedPlanting {
                    at: self.at,
                    template: self.template,
                    east_m: (f64::from(cell % grid.columns) + 0.5) * width,
                    north_m: (f64::from(cell / grid.columns) + 0.5) * width,
                    action: PlantingMethod::Sow {
                        taxon: self.taxon.clone(),
                        count,
                        mol_c_per_seed: self.mol_c_per_seed,
                    },
                });
            }
        }
        run.planting_events(&positions)
    }
}
