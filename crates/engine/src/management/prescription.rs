//! Mark whole cohorts at a committed census using a management map independent of habitat.
use super::stand_selection::{OldestFirst, StandAllocation};
use super::*;
use crate::forest_map::CategoricalRaster;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForestPrescription {
    pub source: String,
    pub census_at: Tick,
    pub at: Tick,
    pub area_map: CategoricalRaster,
    pub area_codes: BTreeSet<u32>,
    /// Each named taxon has one interval of completed UTC calendar years.
    pub taxa: BTreeMap<String, AgeRange>,
    pub fate: StemFate,
    pub oldest_first: Option<OldestFirst>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgeRange {
    pub min_years: Option<u16>,
    pub max_years: Option<u16>,
}

#[derive(Serialize, Default)]
pub struct Marking {
    pub stems_in_selected_areas: u64,
    pub unidentified_taxon_stems: u64,
    pub unresolved_age_stems: u64,
    pub marked_stems: u64,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stand_allocation: Option<StandAllocation>,
}

/// Undated stems are at least as old as their time observed alive on site.
impl AgeRange {
    fn includes(&self, p: &Plant, at: Tick) -> Result<Option<bool>> {
        let birth = p.establishment_date();
        let age = communities::completed_years(birth.unwrap_or(p.planted_at), at)?;
        if self.max_years.is_some_and(|max| age > u32::from(max)) {
            return Ok(Some(false));
        }
        let old_enough = age >= u32::from(self.min_years.unwrap_or(0));
        Ok(if birth.is_some() {
            Some(old_enough)
        } else if old_enough && self.max_years.is_none() {
            Some(true)
        } else {
            None
        })
    }
}

impl Run {
    pub(super) fn check_management_map(&self, map: &CategoricalRaster) -> Result<()> {
        map.grid.cells()?;
        if !map.grid.same_extent(self.garden().grid())
            || map.rows.len() != map.grid.rows as usize
            || map
                .rows
                .iter()
                .any(|r| r.len() != map.grid.columns as usize)
            || map.projected_map.as_ref().map(|m| m.origin) != self.forest_projected_origin()
        {
            return Err(Error::Invalid(
                "management map must match the forest footprint and origin",
            ));
        }
        if let Some(registration) = &map.projected_map {
            registration.validate(&map.grid)?;
        }
        Ok(())
    }

    pub fn mark_forest(&self, plan: &ForestPrescription) -> Result<Marking> {
        plan.fate
            .validate(self.world.scenario.organ_allocation.is_some())?;
        let map = &plan.area_map;
        self.check_management_map(map)?;
        let codes: BTreeSet<_> = map.rows.iter().flatten().flatten().copied().collect();
        if plan.source.trim().is_empty()
            || plan.area_codes.is_empty()
            || !plan.area_codes.is_subset(&codes)
            || plan.taxa.is_empty()
            || plan.taxa.iter().any(|(taxon, age)| {
                taxon.trim().is_empty()
                    || age.min_years.zip(age.max_years).is_some_and(|(a, b)| a > b)
            })
        {
            return Err(Error::Invalid(
                "forest marking needs a source, mapped management areas and ordered taxon age intervals",
            ));
        }
        if plan.census_at != self.state().at
            || plan.at <= plan.census_at
            || !self.garden().covers(plan.at)
            || (plan.at.0 - self.garden().start().0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "forest marking requires the displayed census and a later integration boundary",
            ));
        }
        let known = self.inventory_taxa();
        let mut report = Marking::default();
        let mut eligible = Vec::new();
        for p in &self.state().plants {
            let cell = map
                .grid
                .locate(Metres(p.east_m), Metres(p.north_m))
                .ok_or(Error::Invalid("stem outside management map"))?
                .0;
            let code = map.rows[(map.grid.rows - 1 - cell / map.grid.columns) as usize]
                [(cell % map.grid.columns) as usize];
            if !code.is_some_and(|c| plan.area_codes.contains(&c)) {
                continue;
            }
            let stems = u64::from(p.stems());
            report.stems_in_selected_areas += stems;
            let Some(taxon) = p.census_taxon(&known) else {
                report.unidentified_taxon_stems += stems;
                continue;
            };
            let Some(range) = plan.taxa.get(taxon) else {
                continue;
            };
            match range.includes(p, plan.census_at)? {
                None => report.unresolved_age_stems += stems,
                Some(false) => {}
                Some(true) => eligible.push(p),
            }
        }
        if let Some(selection) = &plan.oldest_first {
            report.stand_allocation = Some(selection.allocate(self, plan, &mut eligible)?);
        }
        let sequence = self.next_sequence()?;
        for p in eligible {
            let offset = report.events.len() as u32;
            report.events.push(Event {
                at: plan.at,
                sequence: sequence
                    .checked_add(offset)
                    .ok_or(Error::Invalid("event sequence overflow"))?,
                action: Action::ThinStems {
                    plant: p.id,
                    stems: p.stems(),
                    fate: plan.fate,
                },
            });
            report.marked_stems += u64::from(p.stems());
        }
        Ok(report)
    }
}
