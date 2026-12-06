//! Mapped species-age occurrence and reported aboveground dry mass at inventory time.
use crate::{Error, Grid, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MODEL: &str = "forest-reference-inventory";

/// Ages are source class labels. Each optional quantity is grams of dry matter per m² of ground.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportedStock {
    pub age_class_years: u32,
    pub aboveground_dry_g_m2: Option<f64>,
    pub wood_dry_g_m2: Option<f64>,
    pub leaf_dry_g_m2: Option<f64>,
}

impl ReportedStock {
    pub(crate) fn validate(&self) -> Result<()> {
        if [
            self.aboveground_dry_g_m2,
            self.wood_dry_g_m2,
            self.leaf_dry_g_m2,
        ]
        .into_iter()
        .flatten()
        .any(|x| !x.is_finite() || x < 0.)
        {
            return Err(Error::Invalid(
                "forest dry biomass density must be finite and nonnegative",
            ));
        }
        Ok(())
    }

    pub fn dry_mass_kg(&self, area_m2: f64) -> Result<DryMass> {
        if !area_m2.is_finite() || area_m2 < 0. {
            return Err(Error::Invalid("invalid inventory area"));
        }
        self.validate()?;
        let mass = |density: Option<f64>| -> Result<Option<f64>> {
            density
                .map(|v| {
                    let kg = v * (area_m2 / 1000.);
                    if kg.is_finite() {
                        Ok(kg)
                    } else {
                        Err(Error::Invalid("forest dry mass overflow"))
                    }
                })
                .transpose()
        };
        Ok(DryMass {
            aboveground_kg: mass(self.aboveground_dry_g_m2)?,
            wood_kg: mass(self.wood_dry_g_m2)?,
            leaf_kg: mass(self.leaf_dry_g_m2)?,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DryMass {
    pub aboveground_kg: Option<f64>,
    pub wood_kg: Option<f64>,
    pub leaf_kg: Option<f64>,
}
impl DryMass {
    fn zero() -> Self {
        Self {
            aboveground_kg: Some(0.),
            wood_kg: Some(0.),
            leaf_kg: Some(0.),
        }
    }
    fn add(&mut self, other: &Self) -> Result<()> {
        for (dst, amount) in [
            (&mut self.aboveground_kg, other.aboveground_kg),
            (&mut self.wood_kg, other.wood_kg),
            (&mut self.leaf_kg, other.leaf_kg),
        ] {
            *dst = dst.zip(amount).map(|(a, b)| a + b);
            if dst.is_some_and(|v| !v.is_finite()) {
                return Err(Error::Invalid("forest dry mass overflow"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ReferenceCohort {
    pub taxon: String,
    pub stock: ReportedStock,
}
#[derive(Debug, Serialize)]
pub struct CommunityArea {
    pub code: u32,
    pub cells: usize,
    pub area_m2: f64,
    pub cohorts: Vec<ReferenceCohort>,
    pub dry_mass: DryMass,
}

#[derive(Debug, Serialize)]
pub struct ForestInventory {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_map: Option<crate::forest_map::ProjectedMapSource>,
    pub model: &'static str,
    pub grid: Grid,
    pub rows_north_to_south: Vec<Vec<Option<u32>>>,
    pub mapped_cells: usize,
    pub nodata_cells: usize,
    pub mapped_area_m2: f64,
    pub nodata_area_m2: f64,
    pub cohort_occurrences: u64,
    pub mapped_dry_mass: Option<DryMass>,
    pub communities: Vec<CommunityArea>,
}

/// A source table can describe communities even when their footprint is unavailable.
#[derive(Debug, Serialize)]
pub struct ReferenceTable {
    communities: BTreeMap<u32, Vec<ReferenceCohort>>,
}
impl ReferenceTable {
    pub fn new(mut communities: BTreeMap<u32, Vec<ReferenceCohort>>) -> Result<Self> {
        if communities.is_empty() {
            return Err(Error::Invalid("empty forest inventory table"));
        }
        for cohorts in communities.values_mut() {
            cohorts.sort_by(|a, b| {
                (&a.taxon, a.stock.age_class_years).cmp(&(&b.taxon, b.stock.age_class_years))
            });
            if cohorts.windows(2).any(|p| {
                p[0].taxon == p[1].taxon && p[0].stock.age_class_years == p[1].stock.age_class_years
            }) {
                return Err(Error::Invalid(
                    "duplicate species-age class in forest inventory",
                ));
            }
            for c in cohorts {
                if c.taxon.trim().is_empty() {
                    return Err(Error::Invalid("empty forest inventory taxon"));
                }
                c.stock.validate()?;
            }
        }
        Ok(Self { communities })
    }

    /// Count identically coded locations once before scaling their stock densities to area.
    pub fn on_grid(self, grid: Grid, rows: Vec<Vec<Option<u32>>>) -> Result<ForestInventory> {
        let communities = self.communities;
        let cells = grid.cells()?;
        let area = grid.width_m.0.powi(2);
        if area <= 0.
            || !(area * cells as f64).is_finite()
            || rows.len() != grid.rows as usize
            || rows.iter().any(|r| r.len() != grid.columns as usize)
        {
            return Err(Error::Invalid("forest inventory grid dimensions or area"));
        }
        let mut counts = BTreeMap::<u32, usize>::new();
        let mut mapped_cells = 0;
        for &code in rows.iter().flatten().flatten() {
            if !communities.contains_key(&code) {
                return Err(Error::Invalid(
                    "map code missing from forest inventory table",
                ));
            }
            *counts.entry(code).or_default() += 1;
            mapped_cells += 1;
        }
        let mut mapped_dry_mass = DryMass::zero();
        let mut cohort_occurrences = 0;
        let mut classes = Vec::new();
        for (code, cohorts) in communities {
            let n = counts.get(&code).copied().unwrap_or(0);
            let area_m2 = n as f64 * area;
            let mut dry_mass = DryMass::zero();
            if n > 0 {
                for c in &cohorts {
                    dry_mass.add(&c.stock.dry_mass_kg(area_m2)?)?;
                }
            }
            mapped_dry_mass.add(&dry_mass)?;
            cohort_occurrences += n as u64 * cohorts.len() as u64;
            classes.push(CommunityArea {
                code,
                cells: n,
                area_m2,
                cohorts,
                dry_mass,
            });
        }
        let nodata_cells = cells - mapped_cells;
        Ok(ForestInventory {
            projected_map: None,
            model: MODEL,
            grid,
            rows_north_to_south: rows,
            mapped_cells,
            nodata_cells,
            mapped_area_m2: area * mapped_cells as f64,
            nodata_area_m2: area * nodata_cells as f64,
            cohort_occurrences,
            mapped_dry_mass: (mapped_cells > 0).then_some(mapped_dry_mass),
            communities: classes,
        })
    }
}
