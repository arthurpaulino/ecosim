//! Compare a living opening census with independently supplied, registered reference layers.
use crate::{
    community_grid::{RegionDefinition, read_regions},
    forest_map::read_raster,
    reference_inventory::read_table,
};
use ecosim::{
    checksum,
    forest_map::CategoricalRaster,
    living::{CommunityCensus, Run},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn check_registration(census: &CommunityCensus, layer: &CategoricalRaster) -> Result<()> {
    if layer.grid.rows != census.grid.rows
        || layer.grid.columns != census.grid.columns
        || layer.grid.width_m != census.grid.width_m
        || layer.projected_map.as_ref().map(|map| map.origin) != census.projected_origin
    {
        return Err("reference layers and the living census must share dimensions, cell width and coordinate registration".into());
    }
    Ok(())
}

#[derive(Default, Serialize)]
struct Coverage {
    both_inactive: usize,
    reference_active_only: usize,
    scenario_active_only: usize,
    active_without_reference_inventory: usize,
    active_with_unidentified_stems: usize,
    active_different: usize,
    active_equal: usize,
}

#[derive(Default)]
struct LivingCell<'a> {
    classes: BTreeSet<(&'a str, u32)>,
    unidentified_stems: u64,
}

struct ReferenceRegions {
    grid: CategoricalRaster,
    legend: BTreeMap<u32, RegionDefinition>,
}

impl ReferenceRegions {
    fn read(census: &CommunityCensus, legend: &[u8], regions: &[u8]) -> Result<Self> {
        let grid = read_raster(regions)?;
        check_registration(census, &grid)?;
        let legend = read_regions(legend)?
            .into_iter()
            .map(|r| (r.code, r))
            .collect();
        Ok(Self { grid, legend })
    }

    fn region(&self, code: Option<u32>) -> Result<&RegionDefinition> {
        let code =
            code.ok_or("reference ecoregion NoData requires an explicit activity assignment")?;
        self.legend
            .get(&code)
            .ok_or_else(|| "undefined reference ecoregion".into())
    }

    fn compare(&self, census: &CommunityCensus) -> Result<RegionCheck> {
        let domain = census.forest_domain.as_ref();
        let scenario_legend: BTreeMap<_, _> = domain
            .into_iter()
            .flat_map(|d| &d.regions)
            .map(|region| (region.code, region))
            .collect();
        let mut counts = BTreeMap::new();
        let mut matched_cells = 0;
        let mut unclassified_cells = 0;
        let mut differences = Vec::new();
        let mut activity_matches = true;
        for (y, row) in self.grid.rows.iter().enumerate() {
            for (x, &code) in row.iter().enumerate() {
                let reference = self.region(code)?;
                let local_code = domain.map(|d| d.rows_north_to_south[y][x]);
                *counts
                    .entry((reference.code, local_code))
                    .or_insert(0_usize) += 1;
                // With no forest-domain map the simulation treats the entire plot as active.
                let local = local_code.map(|code| scenario_legend[&code]);
                activity_matches &= reference.active == local.is_none_or(|r| r.active);
                match local {
                    None => unclassified_cells += 1,
                    Some(r)
                        if r.code == reference.code
                            && r.name == reference.name
                            && r.active == reference.active =>
                    {
                        matched_cells += 1
                    }
                    Some(r) => differences.push(json!({"row_from_north":y,"column_from_west":x,
                        "reference_code":reference.code,"scenario_code":r.code})),
                }
            }
        }
        let cell_area_m2 = census.grid.width_m.0.powi(2);
        let overlaps = counts
            .into_iter()
            .map(|((code, local_code), cells)| {
                let r = &self.legend[&code];
                let local = local_code.map(|code| {
                    let r = scenario_legend[&code];
                    json!({"code":code,"name":r.name,"active":r.active})
                });
                json!({"reference":{"code":code,"name":r.name,"active":r.active},"scenario":local,
                "cells":cells,"area_m2":cells as f64 * cell_area_m2})
            })
            .collect();
        Ok(RegionCheck {
            all_cells_match: unclassified_cells == 0 && differences.is_empty(),
            active_footprint_matches: activity_matches,
            matched_cells,
            unclassified_cells,
            mismatched_cells: differences.len(),
            overlaps,
            differences,
        })
    }
}

#[derive(Serialize)]
struct RegionCheck {
    all_cells_match: bool,
    active_footprint_matches: bool,
    matched_cells: usize,
    unclassified_cells: usize,
    mismatched_cells: usize,
    overlaps: Vec<Value>,
    differences: Vec<Value>,
}

pub(super) fn regions_only(site: &[u8], legend: &[u8], regions: &[u8]) -> Result<Value> {
    let census = Run::from_json(site)?.community_census()?;
    let check = ReferenceRegions::read(&census, legend, regions)?.compare(&census)?;
    Ok(json!({"format":"forest-region-check","at":census.at,
        "grid":census.grid,"projected_origin":census.projected_origin,"ecoregions":check,
        "scenario_sha256":census.scenario_sha256,"manifest_sha256":census.manifest_sha256,
        "state_sha256":census.state_sha256,"reference_sha256":{"ecoregion_legend":checksum(legend),"ecoregion_grid":checksum(regions)},
        "report_code_sha256":checksum(include_bytes!("forest_opening.rs")),"census_code_sha256":census.report_code_sha256}))
}

pub(super) fn compare(
    site: &[u8],
    table: &[u8],
    communities: &[u8],
    legend: &[u8],
    regions: &[u8],
) -> Result<Value> {
    let run = Run::from_json(site)?;
    let census = run.community_census()?;
    let mut community_map = read_raster(communities)?;
    check_registration(&census, &community_map)?;
    let reference = ReferenceRegions::read(&census, legend, regions)?;
    let region_check = reference.compare(&census)?;
    // A community code on excluded land has no inventory meaning. Retain the
    // independent activity grid so an excluded cell cannot become an empty stand.
    for (region, community) in reference
        .grid
        .rows
        .iter()
        .flatten()
        .zip(community_map.rows.iter_mut().flatten())
    {
        if !reference.region(*region)?.active {
            *community = None;
        }
    }
    let inventory = read_table(table)?.on_grid(community_map.grid, community_map.rows)?;
    let reference_classes: BTreeMap<_, BTreeSet<_>> = inventory
        .communities
        .iter()
        .map(|class| {
            (
                class.code,
                class
                    .cohorts
                    .iter()
                    .map(|c| (c.taxon.as_str(), c.stock.age_class_years))
                    .collect(),
            )
        })
        .collect();
    let inactive_regions: BTreeSet<_> = census
        .forest_domain
        .iter()
        .flat_map(|domain| &domain.regions)
        .filter(|region| !region.active)
        .map(|region| region.code)
        .collect();

    let mut living = BTreeMap::<u32, LivingCell>::new();
    for row in &census.rows {
        let cell = living.entry(row.cell.0).or_default();
        if let (Some(taxon), Some(age)) = (row.taxon.as_deref(), row.age_years_at(census.at)?) {
            cell.classes.insert((taxon, age));
        } else {
            cell.unidentified_stems += row.stems;
        }
    }
    let bare = LivingCell::default();
    let mut coverage = Coverage::default();
    let mut differences = Vec::new();
    let mut matched_occurrences = 0;
    for (y, region_row) in reference.grid.rows.iter().enumerate() {
        for (x, region) in region_row.iter().enumerate() {
            let reference_active = reference.region(*region)?.active;
            let scenario_active = census
                .forest_domain
                .as_ref()
                .is_none_or(|domain| !inactive_regions.contains(&domain.rows_north_to_south[y][x]));
            if !scenario_active && !reference_active {
                coverage.both_inactive += 1;
                continue;
            }
            let mut difference = json!({"row_from_north":y,"column_from_west":x});
            if scenario_active != reference_active {
                if reference_active {
                    coverage.reference_active_only += 1;
                } else {
                    coverage.scenario_active_only += 1;
                }
                difference["reference_active"] = json!(reference_active);
                difference["scenario_active"] = json!(scenario_active);
            } else if let Some(code) = inventory.rows_north_to_south[y][x] {
                let expected = &reference_classes[&code];
                let id = (census.grid.rows - 1 - y as u32) * census.grid.columns + x as u32;
                let cell = living.get(&id).unwrap_or(&bare);
                matched_occurrences += expected.intersection(&cell.classes).count();
                if cell.unidentified_stems > 0 {
                    coverage.active_with_unidentified_stems += 1;
                } else if &cell.classes == expected {
                    coverage.active_equal += 1;
                    continue;
                } else {
                    coverage.active_different += 1;
                }
                difference["reference_community_code"] = json!(code);
                difference["reference_occurrences_unconfirmed"] =
                    json!(expected.difference(&cell.classes).collect::<Vec<_>>());
                difference["unexpected_known_occurrences"] =
                    json!(cell.classes.difference(expected).collect::<Vec<_>>());
                difference["unidentified_stems"] = json!(cell.unidentified_stems);
            } else {
                coverage.active_without_reference_inventory += 1;
                difference["reference_inventory_missing"] = json!(true);
            }
            differences.push(difference);
        }
    }
    let inventory_agreement = differences.is_empty() && coverage.active_equal > 0;
    Ok(json!({"format":"forest-opening-check","at":census.at,
        "grid":census.grid,"projected_origin":census.projected_origin,
        "complete_agreement":inventory_agreement && region_check.all_cells_match,
        "inventory_agreement":inventory_agreement,"ecoregions":region_check,
        "coverage_cells":coverage,"matched_species_age_occurrences_on_common_active_land":matched_occurrences,
        "differences":differences,"scenario_sha256":census.scenario_sha256,
        "manifest_sha256":census.manifest_sha256,"state_sha256":census.state_sha256,
        "reference_sha256":{"table":checksum(table),"community_grid":checksum(communities),"ecoregion_legend":checksum(legend),"ecoregion_grid":checksum(regions)},
        "report_code_sha256":checksum(include_bytes!("forest_opening.rs")),"census_code_sha256":census.report_code_sha256}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &[u8] = include_bytes!("../../../data/mapped-forest.json");
    const TABLE: &[u8] = include_bytes!("../../../data/experiments/mapped-forest-stock.csv");
    const MAP: &[u8] = include_bytes!("../../../data/experiments/planting-communities.asc");
    const LEGEND: &[u8] = b"LandisData Ecoregions\nyes 7 Forest";
    const MASK: &[u8] = b"ncols 3 nrows 2 cellsize 100 xllcorner 0 yllcorner 0\n7 7 7\n7 7 7";

    #[test]
    fn missing_reference_coverage_does_not_establish_a_bare_cell() -> Result<()> {
        let baseline = compare(SITE, TABLE, MAP, LEGEND, MASK)?;
        assert_eq!(baseline["inventory_agreement"], true);
        assert_eq!(baseline["complete_agreement"], false);
        assert_eq!(baseline["ecoregions"]["unclassified_cells"], 6);
        assert_eq!(baseline["ecoregions"]["active_footprint_matches"], true);
        let missing =
            b"ncols 3 nrows 2 cellsize 100 xllcorner 0 yllcorner 0\n20 -9999 20\n10 10 20";
        let report = compare(SITE, TABLE, missing, LEGEND, MASK)?;
        assert_eq!(report["inventory_agreement"], false);
        assert_eq!(
            report["coverage_cells"]["active_without_reference_inventory"],
            1
        );
        Ok(())
    }

    #[test]
    fn equal_codes_on_shifted_or_unregistered_grids_cannot_establish_agreement() -> Result<()> {
        let raster = include_bytes!("../../../data/experiments/projected-communities.asc");
        let crs = include_bytes!("../../../data/experiments/nad83-utm16n.projjson");
        let window = include_bytes!("../../../data/experiments/projected-forest-window.json");
        let projected = crate::forest_map::extract(&raster[..], crs, window, "Test window")?;
        let mask = include_bytes!("../../../data/experiments/projected-ecoregions.asc");
        let regions = crate::forest_map::extract(&mask[..], crs, window, "Test domain")?;
        let legend = include_bytes!("../../../data/experiments/forest-ecoregions.txt");
        let base = crate::community_grid::ecoregions(SITE, legend, &regions, "Test domain")?;
        let stock = include_bytes!("../../../data/experiments/mapped-forest-crosswalk.json");
        let site = crate::reference_inventory::derive(&base, TABLE, &projected, stock)?;
        assert_eq!(
            compare(&site, TABLE, &projected, legend, &regions)?["complete_agreement"],
            true
        );
        let local = include_bytes!("../../../data/experiments/forest-ecoregions.asc");
        assert!(compare(&site, TABLE, &projected, legend, local).is_err());
        let mut shifted: Value = serde_json::from_slice(&projected)?;
        shifted["raster"]["projected_map"]["origin"]["west_m"] = json!(0.);
        let shifted = serde_json::to_vec(&shifted)?;
        let err = compare(&site, TABLE, &shifted, legend, &regions).unwrap_err();
        assert!(err.to_string().contains("registration"));
        Ok(())
    }
}
