//! Field observations used to initialize individual stems. Kept outside time-varying plant state.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialInventory {
    pub source: String,
    pub observation_period: String,
    pub projection_sha256: String,
    pub base_scenario_sha256: String,
    /// Registration of the original geographic sheet, before conversion to local metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgs84: Option<GeographicInventory>,
    pub stems: Vec<StemObservation>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeographicInventory {
    pub origin: crate::geodesy::Wgs84Point,
    pub sheet_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StemObservation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<StemCarbon>,
    /// Explicit assertion that this tagged tree was already counted in the named class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub included_in_class: Option<PlantId>,
    pub plant_id: PlantId,
    /// Opening individual or off-site nursery entry supplying stock defaults.
    pub stock_id: PlantId,
    /// Optional assignment to a prescribed physical zone in the base site layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_root_zone: Option<u32>,
    pub tag: String,
    pub taxon: String,
    pub east_m: Option<f64>,
    pub north_m: Option<f64>,
    pub height_m: Option<f64>,
    /// Recorded diameter at breast height. An observation only.
    pub dbh_cm: Option<f64>,
    /// Height on the stem where DBH was recorded, when documented by the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dbh_height_m: Option<f64>,
    /// Earlier DBH on the same tagged stem, paired with this inventory's opening DBH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_dbh: Option<PreviousDbh>,
    /// Additional diameter at the measurement point described by the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stem_diameter: Option<StemDiameter>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StemDiameter {
    pub cm: f64,
    pub measurement_point: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviousDbh {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_sha256: Option<String>,
    pub at_utc_s: Tick,
    pub opening_at_utc_s: Tick,
    pub dbh_cm: f64,
    pub dbh_height_m: f64,
}

#[derive(Debug, Serialize)]
pub struct DiameterProjection<'a> {
    pub plant_id: PlantId,
    pub tag: &'a str,
    pub opening_source: &'a str,
    pub previous: &'a PreviousDbh,
    pub opening_dbh_cm: f64,
    pub increment_since_opening_cm: f64,
    /// Absent if continuing a measured decline would produce a nonpositive diameter.
    pub projected_dbh_cm: Option<f64>,
}

impl StemDiameter {
    pub fn validate(&self) -> Result<()> {
        if !positive(self.cm) || self.measurement_point.trim().is_empty() {
            return Err(Error::Invalid(
                "stem diameter needs positive cm and a measurement point description",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct InventoryBasalArea {
    pub tagged_stems: usize,
    pub stems_with_dbh: usize,
    /// Sum over stems with a recorded DBH in this inventory only.
    pub measured_dbh_subtotal_m2: Option<f64>,
}

impl InitialInventory {
    pub fn basal_area(&self) -> Result<InventoryBasalArea> {
        let mut stems_with_dbh = 0;
        let mut subtotal = 0.;
        for cm in self.stems.iter().filter_map(|s| s.dbh_cm) {
            subtotal += dbh_basal_area_m2(cm)?;
            if !subtotal.is_finite() {
                return Err(Error::Invalid("DBH basal area outside numeric range"));
            }
            stems_with_dbh += 1;
        }
        Ok(InventoryBasalArea {
            tagged_stems: self.stems.len(),
            stems_with_dbh,
            measured_dbh_subtotal_m2: (stems_with_dbh > 0).then_some(subtotal),
        })
    }
}

pub fn dbh_basal_area_m2(cm: f64) -> Result<f64> {
    let area = std::f64::consts::PI * (cm / 200.).powi(2);
    if !positive(cm) || !positive(area) {
        return Err(Error::Invalid("DBH basal area outside numeric range"));
    }
    Ok(area)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockBasis {
    Measured,
    Inferred,
    Assumed,
}

impl StockBasis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Inferred => "inferred",
            Self::Assumed => "assumed",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarbonProvenance {
    pub source: String,
    pub tissue_basis: StockBasis,
    pub reserve_basis: StockBasis,
    pub partition_note: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialPools {
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StemCarbon {
    pub pools: InitialPools,
    pub provenance: CarbonProvenance,
    pub projection_sha256: String,
    pub base_scenario_sha256: String,
}

pub(super) fn validate(s: &Scenario, start: Tick) -> Result<BTreeMap<PlantId, &InitialPools>> {
    let mut pools = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut tags = BTreeSet::new();
    let mut origin = None;
    for inventory in &s.initial_inventories {
        let digest = |v: &str| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit());
        if let Some(registration) = &inventory.wgs84 {
            registration.origin.validate()?;
            if !digest(&registration.sheet_sha256)
                || origin
                    .replace(registration.origin)
                    .is_some_and(|p| p != registration.origin)
            {
                return Err(Error::Invalid(
                    "invalid geographic inventory checksum or conflicting plot origins",
                ));
            }
        }
        if inventory.source.trim().is_empty()
            || inventory.observation_period.trim().is_empty()
            || !digest(&inventory.projection_sha256)
            || !digest(&inventory.base_scenario_sha256)
            || inventory.stems.is_empty()
        {
            return Err(Error::Invalid("incomplete initial inventory source"));
        }
        for obs in &inventory.stems {
            if let Some(prior) = &obs.previous_dbh
                && (prior.source.trim().is_empty()
                    || prior
                        .projection_sha256
                        .as_deref()
                        .is_some_and(|v| !digest(v))
                    || prior.at_utc_s >= prior.opening_at_utc_s
                    || prior.opening_at_utc_s > start
                    || !positive(prior.dbh_cm)
                    || obs.dbh_cm.is_none()
                    || obs.dbh_height_m != Some(prior.dbh_height_m))
            {
                return Err(Error::Invalid(
                    "previous DBH requires sourced, ordered visits by the scenario origin and a matching measurement height",
                ));
            }
            if let Some(diameter) = &obs.stem_diameter {
                diameter.validate()?;
            }
            let index = s
                .plants
                .binary_search_by_key(&obs.plant_id, |p| p.id)
                .map_err(|_| Error::Invalid("initial inventory has no matching plant"))?;
            let p = &s.plants[index];
            match s.plants.binary_search_by_key(&obs.stock_id, |p| p.id) {
                Ok(i)
                    if s.plants[i].cohort.is_some()
                        && obs.included_in_class != Some(obs.stock_id) =>
                {
                    return Err(Error::Invalid("a tagged stem needs individual stock"));
                }
                Err(_)
                    if s.nursery_stock
                        .binary_search_by_key(&obs.stock_id, |p| p.id)
                        .is_err() =>
                {
                    return Err(Error::Invalid(
                        "initial inventory has no matching base stock",
                    ));
                }
                Err(_) if obs.east_m.is_none() || obs.north_m.is_none() => {
                    return Err(Error::Invalid(
                        "off-site stock requires a mapped opening stem",
                    ));
                }
                _ => {}
            }
            if let Some(c) = &obs.carbon {
                if s.organ_allocation.is_none()
                    || c.provenance.source.trim().is_empty()
                    || c.provenance.partition_note.trim().is_empty()
                    || !digest(&c.projection_sha256)
                    || !digest(&c.base_scenario_sha256)
                    || !c.pools.reserve_mol_c.is_finite()
                    || c.pools.reserve_mol_c < 0.
                {
                    return Err(Error::Invalid("invalid initial carbon inventory or model"));
                }
                pools.insert(obs.plant_id, &c.pools);
            }
            if p.cohort.is_some()
                || obs
                    .assigned_root_zone
                    .is_some_and(|zone| p.root_zone != Some(zone))
                || obs.tag.trim().is_empty()
                || obs.taxon.trim().is_empty()
                || !ids.insert(obs.plant_id)
                || !tags.insert((inventory.source.as_str(), obs.tag.as_str()))
                || (inventory.wgs84.is_some() && obs.east_m.is_none())
                || obs.east_m.is_some() != obs.north_m.is_some()
                || (obs.east_m.is_none()
                    && obs.height_m.is_none()
                    && obs.dbh_cm.is_none()
                    && obs.stem_diameter.is_none())
                || obs
                    .height_m
                    .is_some_and(|h| !positive(h) || h != p.height_m)
                || obs.dbh_cm.is_some_and(|d| !positive(d))
                || obs
                    .dbh_height_m
                    .is_some_and(|h| !positive(h) || obs.dbh_cm.is_none())
                || obs.east_m.is_some_and(|x| x != p.east_m)
                || obs.north_m.is_some_and(|y| y != p.north_m)
            {
                return Err(Error::Invalid(
                    "invalid, duplicate or inconsistent initial stem observation",
                ));
            }
        }
    }
    Ok(pools)
}

impl Run {
    /// Project the last observed DBH increment at its measured rate, conditional on
    /// the stem surviving. Only tagged stems with a comparable earlier visit appear.
    pub fn previous_interval_dbh(&self, at: Tick) -> Result<Vec<DiameterProjection<'_>>> {
        if at < self.garden().start() {
            return Err(Error::Invalid(
                "diameter forecast precedes the scenario origin",
            ));
        }
        let mut rows = Vec::new();
        for inventory in self.initial_inventories() {
            for stem in &inventory.stems {
                let Some(prior) = &stem.previous_dbh else {
                    continue;
                };
                let opening = stem.dbh_cm.expect("validated paired DBH");
                let elapsed = at.0.abs_diff(prior.opening_at_utc_s.0) as f64;
                let interval = prior.opening_at_utc_s.0.abs_diff(prior.at_utc_s.0) as f64;
                let increment = (opening - prior.dbh_cm) * (elapsed / interval);
                let diameter = opening + increment;
                if !diameter.is_finite() {
                    return Err(Error::Invalid("diameter projection outside numeric range"));
                }
                rows.push(DiameterProjection {
                    plant_id: stem.plant_id,
                    tag: &stem.tag,
                    opening_source: &inventory.source,
                    previous: prior,
                    opening_dbh_cm: opening,
                    increment_since_opening_cm: increment,
                    projected_dbh_cm: (diameter > 0.).then_some(diameter),
                });
            }
        }
        Ok(rows)
    }

    pub fn inventory_allometry(&self) -> Option<&crate::allometry::InventoryAllometry> {
        self.world.scenario.inventory_allometry.as_ref()
    }

    pub fn inventory_biomass(&self) -> BTreeMap<PlantId, crate::allometry::BiomassEstimate> {
        let mut values = BTreeMap::new();
        if let Some(model) = self.inventory_allometry() {
            let plants = self.planting_templates();
            for stem in self
                .initial_inventories()
                .iter()
                .flat_map(|group| &group.stems)
            {
                let i = plants
                    .binary_search_by_key(&stem.plant_id, |p| p.id)
                    .expect("validated census plant");
                values.insert(stem.plant_id, model.estimate(stem, plants[i].form));
            }
        }
        values
    }

    pub fn initial_inventories(&self) -> &[InitialInventory] {
        &self.world.scenario.initial_inventories
    }
}
