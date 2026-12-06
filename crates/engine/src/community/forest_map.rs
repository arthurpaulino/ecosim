//! Registration of an inventory grid in a projected, east/north metre coordinate system.
use crate::{Error, Grid, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectedOrigin {
    pub epsg: u32,
    pub west_m: f64,
    pub south_m: f64,
}

impl ProjectedOrigin {
    pub fn validate(&self, grid: &Grid) -> Result<()> {
        grid.cells()?;
        // Distinct neighbouring cell boundaries must remain representable at both ends.
        for (origin, size) in [(self.west_m, grid.columns), (self.south_m, grid.rows)] {
            let width = grid.width_m.0;
            let end = origin + f64::from(size) * width;
            if self.epsg == 0 || !end.is_finite() || origin + width <= origin || end - width >= end
            {
                return Err(Error::Invalid("unrepresentable projected forest grid"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectedMapSource {
    pub origin: ProjectedOrigin,
    pub source: String,
    pub source_raster_sha256: String,
    pub source_crs_sha256: String,
    pub source_columns: u32,
    pub source_rows: u32,
    pub column_from_west: u32,
    pub row_from_south: u32,
}

impl ProjectedMapSource {
    pub fn validate(&self, grid: &Grid) -> Result<()> {
        self.origin.validate(grid)?;
        if self.source.trim().is_empty()
            || self
                .source_columns
                .checked_sub(self.column_from_west)
                .is_none_or(|n| n < grid.columns)
            || self
                .source_rows
                .checked_sub(self.row_from_south)
                .is_none_or(|n| n < grid.rows)
            || [&self.source_raster_sha256, &self.source_crs_sha256]
                .into_iter()
                .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::Invalid(
                "projected forest map source or window bounds",
            ));
        }
        Ok(())
    }
}

/// A plot-local categorical layer, stored north first, with optional projected registration.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoricalRaster {
    pub grid: Grid,
    pub rows: Vec<Vec<Option<u32>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_map: Option<ProjectedMapSource>,
}
