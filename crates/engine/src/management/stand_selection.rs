//! Allocate a fixed treatment area to whole mapped stands in descending order of census age.
use super::*;
use crate::forest_map::CategoricalRaster;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldestFirst {
    pub stand_map: CategoricalRaster,
    pub max_area_m2: f64,
}

#[derive(Serialize)]
pub struct StandAllocation {
    pub max_area_m2: f64,
    pub selected_area_m2: f64,
    pub eligible_stems_without_stand: u64,
    pub stands: Vec<StandDecision>,
}

#[derive(Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum StandStatus {
    Selected,
    ExceedsRemainingArea,
    UnknownAge,
    NoEligibleStems,
}

#[derive(Serialize)]
pub struct StandDecision {
    pub code: u32,
    pub area_code: u32,
    pub active_cells: u32,
    pub area_m2: f64,
    pub eligible_stems: u64,
    pub unknown_age_cells: u32,
    pub mean_oldest_years: Option<f64>,
    pub status: StandStatus,
}

#[derive(Default)]
struct Stock {
    area_code: u32,
    cells: u32,
    unknown: u32,
    age_sum: u64,
    eligible: u64,
}

impl OldestFirst {
    pub(super) fn allocate(
        &self,
        run: &Run,
        plan: &ForestPrescription,
        eligible: &mut Vec<&Plant>,
    ) -> Result<StandAllocation> {
        let map = &self.stand_map;
        run.check_management_map(map)?;
        let grid = run.community_grid();
        let areas = &plan.area_map;
        if map.grid.columns != grid.columns
            || map.grid.rows != grid.rows
            || map.grid.width_m != grid.width_m
            || !grid.columns.is_multiple_of(areas.grid.columns)
            || !grid.rows.is_multiple_of(areas.grid.rows)
        {
            return Err(Error::Invalid(
                "stand raster must use the forest cells and management areas must nest whole forest cells",
            ));
        }
        let cell_area = grid.width_m.0.powi(2);
        if !positive(cell_area)
            || !(cell_area * grid.cells()? as f64).is_finite()
            || !self.max_area_m2.is_finite()
            || self.max_area_m2 < 0.
        {
            return Err(Error::Invalid("invalid stand area budget or cell area"));
        }
        let cell_for = |p: &Plant| {
            grid.locate(Metres(p.east_m), Metres(p.north_m))
                .ok_or(Error::Invalid("stem outside stand raster"))
        };
        let stand_for = |cell: CellId| {
            map.rows[(grid.rows - 1 - cell.0 / grid.columns) as usize]
                [(cell.0 % grid.columns) as usize]
        };

        // A known bare site contributes zero. One undated living stem makes the cell maximum uncertain.
        let mut ages = vec![Some(0u32); grid.cells()?];
        for p in &run.state().plants {
            let cell = cell_for(p)?;
            let oldest = &mut ages[cell.0 as usize];
            if let Some(age) = oldest {
                match p.establishment_date() {
                    Some(entry) => {
                        *age = (*age).max(communities::completed_years(entry, plan.census_at)?)
                    }
                    None => *oldest = None,
                }
            }
        }

        let mut stocks = BTreeMap::<u32, Stock>::new();
        let mut owners = BTreeMap::new();
        let domain = run.world.scenario.forest_domain.as_ref();
        for (i, age) in ages.into_iter().enumerate() {
            let cell = CellId(i as u32);
            let Some(code) = stand_for(cell) else {
                continue;
            };
            if domain.is_some_and(|d| !d.active(cell)) {
                continue;
            }
            let x = cell.0 % grid.columns;
            let y = grid.rows - 1 - cell.0 / grid.columns;
            let owner = areas.rows[(y / (grid.rows / areas.grid.rows)) as usize]
                [(x / (grid.columns / areas.grid.columns)) as usize];
            if let Some(previous) = owners.insert(code, owner)
                && previous != owner
                && [previous, owner]
                    .into_iter()
                    .flatten()
                    .any(|c| plan.area_codes.contains(&c))
            {
                return Err(Error::Invalid(
                    "a whole active stand crosses management area boundaries",
                ));
            }
            let Some(area_code) = owner.filter(|v| plan.area_codes.contains(v)) else {
                continue;
            };
            let stock = stocks.entry(code).or_insert_with(|| Stock {
                area_code,
                ..Stock::default()
            });
            stock.cells += 1;
            if let Some(age) = age {
                stock.age_sum += u64::from(age);
            } else {
                stock.unknown += 1;
            }
        }
        let mut assignments = Vec::with_capacity(eligible.len());
        let mut without = 0;
        for p in eligible.drain(..) {
            let code = stand_for(cell_for(p)?);
            if let Some(stock) = code.and_then(|c| stocks.get_mut(&c)) {
                stock.eligible += u64::from(p.stems());
            } else {
                without += u64::from(p.stems());
            }
            assignments.push((p, code));
        }
        let mut stands: Vec<_> = stocks.into_iter().collect();
        stands.sort_by(|(a, left), (b, right)| {
            let ranked_left = (left.unknown == 0).then_some(left.age_sum * u64::from(right.cells));
            let ranked_right =
                (right.unknown == 0).then_some(right.age_sum * u64::from(left.cells));
            ranked_right.cmp(&ranked_left).then_with(|| a.cmp(b))
        });
        let mut selected = BTreeSet::new();
        let mut cells_used = 0;
        let mut decisions = Vec::with_capacity(stands.len());
        for (code, stock) in stands {
            let status = if stock.eligible == 0 {
                StandStatus::NoEligibleStems
            } else if stock.unknown != 0 {
                StandStatus::UnknownAge
            } else if f64::from(cells_used + stock.cells) * cell_area > self.max_area_m2 {
                StandStatus::ExceedsRemainingArea
            } else {
                selected.insert(code);
                cells_used += stock.cells;
                StandStatus::Selected
            };
            decisions.push(StandDecision {
                code,
                area_code: stock.area_code,
                active_cells: stock.cells,
                area_m2: f64::from(stock.cells) * cell_area,
                eligible_stems: stock.eligible,
                unknown_age_cells: stock.unknown,
                mean_oldest_years: (stock.unknown == 0)
                    .then(|| stock.age_sum as f64 / f64::from(stock.cells)),
                status,
            });
        }
        eligible.extend(
            assignments
                .into_iter()
                .filter_map(|(p, code)| code.is_some_and(|c| selected.contains(&c)).then_some(p)),
        );
        Ok(StandAllocation {
            max_area_m2: self.max_area_m2,
            selected_area_m2: f64::from(cells_used) * cell_area,
            eligible_stems_without_stand: without,
            stands: decisions,
        })
    }
}
