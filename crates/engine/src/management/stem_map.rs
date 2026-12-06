//! Spatial support of a modeled living stem inventory, including excluded and unidentified cells.
use super::*;
use crate::{Grid, forest_map::ProjectedOrigin};
use std::io::Write;

impl CommunityCensusRow {
    /// Age of this group in completed UTC calendar years, when establishment is known.
    pub fn age_years_at(&self, at: Tick) -> Result<Option<u32>> {
        self.established_at
            .map(|entry| communities::completed_years(entry, at))
            .transpose()
    }
}

/// Metrics are defined over the modeled inventory at the committed cursor.
#[derive(Debug, Clone)]
pub enum ForestMapMetric {
    Stems(Option<String>),
    Presence(String),
    Richness,
    Oldest(Option<String>),
}

#[derive(Debug, Serialize)]
pub struct ForestInventoryMap {
    pub format: &'static str,
    pub at: Tick,
    pub taxon: Option<String>,
    pub grid: Grid,
    pub origin: Option<ProjectedOrigin>,
    pub rows_north_to_south: Vec<Vec<Option<u64>>>,
    pub inactive_cells: usize,
    pub unidentified_cells: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_coverage: Option<AgeCoverage>,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub state_sha256: String,
    pub report_code_sha256: String,
}

/// Reasons an active cell could not report an exact oldest age. Unknown taxon takes precedence.
#[derive(Default, Debug, Serialize)]
pub struct AgeCoverage {
    pub no_matching_stems_cells: usize,
    pub unknown_establishment_cells: usize,
}

pub type ForestStemMap = ForestInventoryMap;

impl ForestInventoryMap {
    pub fn write_ascii(&self, mut out: impl Write) -> Result<()> {
        let (west, south) = self
            .origin
            .map(|p| (p.west_m, p.south_m))
            .unwrap_or((0., 0.));
        writeln!(
            out,
            "ncols {}\nnrows {}\nxllcorner {}\nyllcorner {}\ncellsize {}\nNODATA_value -9999",
            self.grid.columns, self.grid.rows, west, south, self.grid.width_m.0
        )?;
        for row in &self.rows_north_to_south {
            for (i, value) in row.iter().enumerate() {
                if i > 0 {
                    write!(out, " ")?;
                }
                if let Some(number) = value {
                    write!(out, "{number}")?;
                } else {
                    write!(out, "-9999")?;
                }
            }
            writeln!(out)?;
        }
        Ok(())
    }
}

impl Run {
    pub fn forest_stem_map(&self, taxon: Option<&str>) -> Result<ForestStemMap> {
        self.forest_inventory_map(&ForestMapMetric::Stems(taxon.map(str::to_owned)))
    }

    pub fn forest_inventory_map(&self, metric: &ForestMapMetric) -> Result<ForestInventoryMap> {
        let (format, taxon) = match metric {
            ForestMapMetric::Stems(name) => ("forest-stem-map", name.as_deref()),
            ForestMapMetric::Presence(name) => ("forest-presence-map", Some(name.as_str())),
            ForestMapMetric::Richness => ("forest-richness-map", None),
            ForestMapMetric::Oldest(name) => ("forest-oldest-map", name.as_deref()),
        };
        if taxon.is_some_and(|s| s.trim().is_empty()) {
            return Err(Error::Invalid("empty taxon in forest map selection"));
        }
        let census = self.community_census()?;
        let grid = &census.grid;
        let domain = self.world.scenario.forest_domain.as_ref();
        let mut cells = vec![Some(0u64); grid.cells()?];
        let mut inactive_cells = 0;
        if let Some(domain) = domain {
            for (i, count) in cells.iter_mut().enumerate() {
                if !domain.active(CellId(i as u32)) {
                    *count = None;
                    inactive_cells += 1;
                }
            }
        }
        let mut oldest_dates: BTreeMap<u32, Option<Tick>> = BTreeMap::new();
        let mut seen_taxa = std::collections::BTreeSet::new();
        let mut unidentified = std::collections::BTreeSet::new();
        for row in &census.rows {
            let cell = &mut cells[row.cell.0 as usize];
            let Some(value) = cell else {
                continue;
            };
            if row.taxon.is_none()
                && (taxon.is_some() || matches!(metric, ForestMapMetric::Richness))
            {
                unidentified.insert(row.cell.0 as usize);
                continue;
            }
            let name = row.taxon.as_deref();
            match metric {
                ForestMapMetric::Stems(_) if taxon.is_none() || name == taxon => {
                    *value = value
                        .checked_add(row.stems)
                        .ok_or(Error::Invalid("forest stem count overflow"))?;
                }
                ForestMapMetric::Oldest(_) if taxon.is_none() || name == taxon => {
                    oldest_dates
                        .entry(row.cell.0)
                        .and_modify(|date| {
                            *date = date
                                .zip(row.established_at)
                                .map(|(a, b)| Tick(a.0.min(b.0)));
                        })
                        .or_insert(row.established_at);
                }
                ForestMapMetric::Presence(_) if name == taxon => *value = 1,
                ForestMapMetric::Richness if seen_taxa.insert((row.cell.0, name)) => *value += 1,
                _ => {}
            }
        }
        let mut unidentified_cells = 0;
        for i in unidentified {
            // A positively identified occurrence establishes presence even among unknown stems.
            if !matches!(metric, ForestMapMetric::Presence(_)) || cells[i] != Some(1) {
                cells[i] = None;
                unidentified_cells += 1;
            }
        }
        let mut age_coverage = None;
        if matches!(metric, ForestMapMetric::Oldest(_)) {
            let mut coverage = AgeCoverage::default();
            for (i, value) in cells.iter_mut().enumerate().filter(|(_, v)| v.is_some()) {
                *value = match oldest_dates.get(&(i as u32)) {
                    Some(Some(entry)) => {
                        Some(u64::from(communities::completed_years(*entry, census.at)?))
                    }
                    Some(None) => {
                        coverage.unknown_establishment_cells += 1;
                        None
                    }
                    None => {
                        coverage.no_matching_stems_cells += 1;
                        None
                    }
                };
            }
            age_coverage = Some(coverage);
        }
        Ok(ForestInventoryMap {
            format,
            at: census.at,
            taxon: taxon.map(str::to_owned),
            origin: self.forest_projected_origin(),
            rows_north_to_south: cells
                .chunks(grid.columns as usize)
                .rev()
                .map(<[_]>::to_vec)
                .collect(),
            grid: census.grid,
            inactive_cells,
            unidentified_cells,
            age_coverage,
            scenario_sha256: census.scenario_sha256,
            manifest_sha256: census.manifest_sha256,
            state_sha256: census.state_sha256,
            report_code_sha256: checksum(include_bytes!("stem_map.rs")),
        })
    }
}
