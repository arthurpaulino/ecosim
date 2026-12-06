//! Paired observations of management branches at a common committed boundary.
use crate::{
    Error, Result, Tick,
    living::{Event, Form, Plant, PlotBalances, Run, State},
    uptake::PlantId,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Debug, Serialize)]
pub struct Pair {
    pub reference: f64,
    pub managed: f64,
    pub difference: f64,
}
impl Pair {
    fn new(reference: f64, managed: f64) -> Self {
        Self {
            reference,
            managed,
            difference: managed - reference,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PlotComparison {
    pub stored_carbon_mol_c: Pair,
    pub soil_water_m3: Pair,
    pub irrigation_m3: Pair,
    pub transpiration_m3: Pair,
    pub drainage_m3: Pair,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlantMatch {
    SamePlanting,
    DifferentPlanting,
    ReferenceOnly,
    ManagedOnly,
}

#[derive(Debug, Serialize)]
pub struct PlantReading {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planting_record: Option<crate::living::PlantingRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_taxon: Option<String>,
    pub form: Form,
    pub leaf_profile: Option<u32>,
    pub seed_lot: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_parent: Option<crate::living::SeedParent>,
    pub class_taxon: Option<String>,
    pub planted_at: Tick,
    pub east_m: f64,
    pub north_m: f64,
    pub stems: u32,
    pub height_m: f64,
    pub live_carbon_mol_c: f64,
    pub received_m3: f64,
    pub unmet_m3: f64,
}
impl From<&Plant> for PlantReading {
    fn from(p: &Plant) -> Self {
        Self {
            planting_record: p.planting_record.as_deref().cloned(),
            seed_taxon: p.seed_taxon.clone(),
            form: p.form,
            leaf_profile: p.leaf_profile,
            seed_lot: p.seed_lot,
            seed_parent: p.seed_parent,
            class_taxon: p.cohort.as_ref().map(|c| c.taxon.clone()),
            planted_at: p.planted_at,
            east_m: p.east_m,
            north_m: p.north_m,
            stems: p.stems(),
            height_m: p.height_m,
            live_carbon_mol_c: p.structural_mol_c + p.reserve_mol_c,
            received_m3: p.received_m3,
            unmet_m3: p.unmet_m3,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PlantDifference {
    pub stems: i64,
    pub height_m: f64,
    pub live_carbon_mol_c: f64,
    pub received_m3: f64,
    pub unmet_m3: f64,
}

#[derive(Debug, Serialize)]
pub struct PlantComparison {
    pub plant_id: PlantId,
    pub status: PlantMatch,
    pub reference: Option<PlantReading>,
    pub managed: Option<PlantReading>,
    pub difference: Option<PlantDifference>,
}

struct Side {
    state: Arc<State>,
    events: Arc<[Event]>,
    manifest: String,
}
impl Side {
    fn new(run: &Run) -> Result<Self> {
        Ok(Self {
            state: run.snapshot(),
            events: run.schedule_snapshot(),
            manifest: run.manifest_hash()?,
        })
    }
    fn plant(&self, id: PlantId) -> Option<&Plant> {
        self.state
            .plants
            .binary_search_by_key(&id, |p| p.id)
            .ok()
            .map(|i| &self.state.plants[i])
    }
}

pub struct BranchComparison {
    reference: Side,
    managed: Side,
    scenario_sha256: String,
    pub plot: PlotComparison,
}
impl BranchComparison {
    pub fn code_hash() -> String {
        crate::checksum(include_bytes!("comparison.rs"))
    }

    pub fn new(reference: &Run, managed: &Run) -> Result<Self> {
        if reference.input_hash() != managed.input_hash()
            || reference.state().at != managed.state().at
        {
            return Err(Error::Invalid(
                "branch comparison requires the same source scenario and UTC boundary",
            ));
        }
        let r = reference.state();
        let m = managed.state();
        let plot = PlotComparison {
            stored_carbon_mol_c: Pair::new(r.stored_carbon_mol(), m.stored_carbon_mol()),
            soil_water_m3: Pair::new(r.soil_m3.iter().sum(), m.soil_m3.iter().sum()),
            irrigation_m3: Pair::new(r.budget.irrigation_m3, m.budget.irrigation_m3),
            transpiration_m3: Pair::new(r.budget.transpiration_m3, m.budget.transpiration_m3),
            drainage_m3: Pair::new(r.budget.drainage_m3, m.budget.drainage_m3),
        };
        Ok(Self {
            reference: Side::new(reference)?,
            managed: Side::new(managed)?,
            scenario_sha256: reference.input_hash().to_owned(),
            plot,
        })
    }

    fn same_planting(r: &Plant, m: &Plant) -> bool {
        // Source scenario, plant ID and comparison boundary are already shared.
        r.planted_at == m.planted_at
            && r.form == m.form
            && r.leaf_profile == m.leaf_profile
            && r.east_m == m.east_m
            && r.north_m == m.north_m
            && r.seed_lot == m.seed_lot
            && r.naturally_recruited == m.naturally_recruited
            && r.stock_origin == m.stock_origin
    }

    pub fn plant(&self, id: PlantId) -> Result<Option<PlantComparison>> {
        let reference = self.reference.plant(id);
        let managed = self.managed.plant(id);
        let status = match (reference, managed) {
            (None, None) => return Ok(None),
            (None, Some(_)) => PlantMatch::ManagedOnly,
            (Some(_), None) => PlantMatch::ReferenceOnly,
            (Some(r), Some(m)) if Self::same_planting(r, m) => PlantMatch::SamePlanting,
            _ => PlantMatch::DifferentPlanting,
        };
        let reference = reference.map(PlantReading::from);
        let managed = managed.map(PlantReading::from);
        let difference = match (&reference, &managed, status) {
            (Some(r), Some(m), PlantMatch::SamePlanting) => Some(PlantDifference {
                stems: i64::from(m.stems) - i64::from(r.stems),
                live_carbon_mol_c: m.live_carbon_mol_c - r.live_carbon_mol_c,
                height_m: m.height_m - r.height_m,
                received_m3: m.received_m3 - r.received_m3,
                unmet_m3: m.unmet_m3 - r.unmet_m3,
            }),
            _ => None,
        };
        Ok(Some(PlantComparison {
            plant_id: id,
            status,
            reference,
            managed,
            difference,
        }))
    }

    pub fn plant_ids(&self) -> BTreeSet<PlantId> {
        self.reference
            .state
            .plants
            .iter()
            .chain(&self.managed.state.plants)
            .map(|p| p.id)
            .collect()
    }

    pub fn balances(&self) -> Result<PlotBalances> {
        PlotBalances::between(&self.reference.state, &self.managed.state)
    }

    fn schedule_changes(&self) -> Result<Vec<serde_json::Value>> {
        // Sequence numbers are unique within each branch. Show the complete actions
        // on either side, including a new use of the same sequence on a sibling.
        let mut rows = BTreeMap::new();
        for e in self.reference.events.iter() {
            rows.insert(e.sequence, (Some(e), None));
        }
        for e in self.managed.events.iter() {
            rows.entry(e.sequence).or_default().1 = Some(e);
        }
        let mut changes = Vec::new();
        for (sequence, (a, b)) in rows {
            if let (Some(r), Some(m)) = (a, b)
                && (std::ptr::eq(r, m)
                    || (r.at == m.at
                        && serde_json::to_vec(&r.action)? == serde_json::to_vec(&m.action)?))
            {
                continue;
            }
            changes.push(serde_json::json!({"sequence":sequence,"reference":a,"managed":b}));
        }
        Ok(changes)
    }

    pub fn report(&self) -> Result<serde_json::Value> {
        let ids = self.plant_ids();
        let mut plants = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(row) = self.plant(id)? {
                plants.push(row);
            }
        }
        let provenance = |s: &Side| -> Result<serde_json::Value> {
            Ok(serde_json::json!({"manifest_sha256":s.manifest,
            "state_sha256":s.state.hash()?,"water_residual_m3":s.state.budget.water_residual_m3,
            "carbon_residual_mol_c":s.state.budget.carbon_residual_mol_c}))
        };
        Ok(
            serde_json::json!({"format":"branch-comparison","status":"experimental simulation outcomes",
            "at_utc_s":self.reference.state.at,"scenario_sha256":self.scenario_sha256,
            "comparison_code_sha256":Self::code_hash(),
            "accounting_code_sha256":PlotBalances::code_hash(),
            "schedule_changes":self.schedule_changes()?,"difference_convention":"managed minus reference","reference":provenance(&self.reference)?,
            "managed":provenance(&self.managed)?,"plot":self.plot,"balances":self.balances()?,"plants":plants}),
        )
    }
}
