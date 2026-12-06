//! Author a dated watering plan as ordinary, fully resolved management events.
use super::*;
use std::path::Path;

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IrrigationTarget {
    Point { east_m: f64, north_m: f64 },
    Area { area: u32 },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IrrigationSchedule {
    pub target: IrrigationTarget,
    pub volume_m3: f64,
    pub first_at: Tick,
    pub applications: u32,
    pub interval_seconds: Option<i64>,
}

#[derive(Deserialize)]
#[serde(tag = "protocol", deny_unknown_fields)]
enum Plan {
    #[serde(rename = "irrigation-schedule")]
    Irrigation(IrrigationSchedule),
    #[serde(rename = "planting-plan")]
    Planting { plantings: Vec<PlannedPlanting> },
    #[serde(rename = "area-sowing")]
    AreaSowing(planting::AreaSowing),
    #[serde(rename = "cell-application")]
    CellApplication(cell_application::CellApplication),
    #[serde(rename = "ecoregion-thinning-plan")]
    ThinRegion(ecoregions::RegionalThinning),
    #[serde(rename = "forest-prescription")]
    Forest(Box<ForestPrescription>),
    #[serde(rename = "schedule-revision")]
    Revision { changes: Vec<ScheduleRevision> },
}

impl Run {
    /// Read explicit events, or resolve a prescription against this branch and reporting grid.
    pub fn read_plan(&self, path: &Path) -> Result<Vec<Event>> {
        match self.read_plan_change(path)? {
            PlanChange::Add(events) => Ok(events),
            PlanChange::Revise(_) => Err(Error::Invalid(
                "schedule revision requires applying a plan change",
            )),
        }
    }

    pub fn read_plan_change(&self, path: &Path) -> Result<PlanChange> {
        self.plan_change_from_json(&archive::read_plan_bytes(path)?)
    }

    /// Resolve the same immutable plan input against each branch's own census.
    pub fn plan_change_from_json(&self, bytes: &[u8]) -> Result<PlanChange> {
        if bytes.len() > 1024 * 1024 {
            return Err(Error::Invalid("management plan exceeds 1 MiB"));
        }
        if bytes.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{') {
            match serde_json::from_slice(bytes)? {
                Plan::Irrigation(schedule) => {
                    Ok(PlanChange::Add(self.irrigation_events(&schedule)?))
                }
                Plan::CellApplication(plan) => Ok(PlanChange::Add(plan.events(self)?)),
                Plan::AreaSowing(plan) => Ok(PlanChange::Add(plan.events(self)?)),
                Plan::Planting { plantings } => {
                    Ok(PlanChange::Add(self.planting_events(&plantings)?))
                }
                Plan::ThinRegion(plan) => {
                    Ok(PlanChange::Add(self.regional_thinning_events(&plan)?))
                }
                Plan::Forest(plan) => {
                    let marked = self.mark_forest(&plan)?;
                    if marked.events.is_empty() {
                        return Err(Error::Invalid(
                            "no stems confirmed eligible at marking census",
                        ));
                    }
                    Ok(PlanChange::Add(marked.events))
                }
                Plan::Revision { changes } => Ok(PlanChange::Revise(changes)),
            }
        } else {
            Ok(PlanChange::Add(serde_json::from_slice(bytes)?))
        }
    }

    pub fn forest_marking_report(&self, path: &Path) -> Result<serde_json::Value> {
        let bytes = archive::read_plan_bytes(path)?;
        let Plan::Forest(plan) = serde_json::from_slice(&bytes)? else {
            return Err(Error::Invalid("expected a forest-prescription plan"));
        };
        let marking = self.mark_forest(&plan)?;
        Ok(serde_json::json!({
            "format": "forest-marking", "census_at": plan.census_at, "at":plan.at,
            "source":plan.source, "plan_sha256":checksum(&bytes),
            "scenario_sha256":self.input_hash(), "manifest_sha256":self.manifest_hash()?,
            "state_sha256":self.state().hash()?, "implementation_sha256":checksum(include_bytes!("prescription.rs")),
            "stand_selection_code_sha256":plan.oldest_first.as_ref().map(|_| checksum(include_bytes!("stand_selection.rs"))),
            "marking": marking
        }))
    }

    pub fn irrigation_area_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.world
            .scenario
            .physical_soil
            .iter()
            .flat_map(|layout| layout.irrigation_areas.keys().copied())
    }

    pub fn irrigation_events(&self, schedule: &IrrigationSchedule) -> Result<Vec<Event>> {
        let count = schedule.applications;
        if count == 0 || count as usize > 16384 - self.events.len() || !positive(schedule.volume_m3)
        {
            return Err(Error::Invalid(
                "irrigation requires a positive volume and an application count within the remaining event limit",
            ));
        }
        let first = schedule.first_at.0;
        let end = self.garden().end_exclusive().0;
        let unbounded = self.garden().is_unbounded();
        if first <= self.current.at.0
            || (!unbounded && first > end)
            || (first - self.garden().start().0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "first irrigation must follow the cursor on a covered integration boundary",
            ));
        }
        let stride = match schedule.interval_seconds {
            Some(seconds) if seconds > 0 && seconds % self.step_seconds() == 0 => seconds,
            None if count == 1 => 0,
            _ => {
                return Err(Error::Invalid(
                    "irrigation interval must be a positive whole number of integration steps",
                ));
            }
        };
        if count > 1 {
            if unbounded {
                if stride
                    .checked_mul(i64::from(count - 1))
                    .and_then(|span| first.checked_add(span))
                    .is_none()
                {
                    return Err(Error::Invalid("irrigation schedule timestamp overflow"));
                }
            } else if stride > (end - first) / i64::from(count - 1) {
                return Err(Error::Invalid(
                    "irrigation schedule extends beyond the forcing horizon",
                ));
            }
        }
        let sequence = self.next_sequence()?;
        sequence
            .checked_add(count - 1)
            .ok_or(Error::Invalid("event sequence overflow"))?;
        let volume_m3 = schedule.volume_m3;
        let action = match schedule.target {
            IrrigationTarget::Point { east_m, north_m } => Action::Irrigate {
                cell: self
                    .garden()
                    .grid()
                    .locate(Metres(east_m), Metres(north_m))
                    .ok_or(Error::Invalid("irrigation position outside garden"))?,
                volume_m3,
            },
            IrrigationTarget::Area { area } => {
                if !self.irrigation_area_ids().any(|id| id == area) {
                    return Err(Error::Invalid("unknown physical irrigation area"));
                }
                Action::IrrigateArea { area, volume_m3 }
            }
        };
        Ok((0..count)
            .map(|i| Event {
                at: Tick(first + i64::from(i) * stride),
                sequence: sequence + i,
                action: action.clone(),
            })
            .collect())
    }
}
