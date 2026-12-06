//! Read-only, area-weighted projections of the two tracked surface pools.
use super::*;
use crate::Grid;

#[derive(Debug, Serialize)]
pub struct SurfaceNitrogenField {
    pub mineral_mg_n_m2: Vec<f64>,
    pub residue_mg_n_m2: Vec<f64>,
}

impl Run {
    /// Cell means on an ENU grid with the same extent as the plot. A missing
    /// field means this history has no opening or introduced tracked N through the cursor.
    pub fn surface_nitrogen_on(&self, target: &Grid) -> Result<Option<SurfaceNitrogenField>> {
        let cells = target.cells()?;
        if !self.garden().grid().same_extent(target) || !positive(target.width_m.0.powi(2)) {
            return Err(Error::Invalid("surface nitrogen field extent or cell area"));
        }
        let Some(n) = self
            .state()
            .nitrogen
            .as_ref()
            .filter(|n| n.opening_organic_mg_n > 0 || n.fixed_mg_n > 0 || n.applied_mg_n > 0)
        else {
            return Ok(None);
        };
        let mut field = SurfaceNitrogenField {
            mineral_mg_n_m2: vec![0.; cells],
            residue_mg_n_m2: vec![0.; cells],
        };
        let layout = self.nitrogen_tiles();
        let source = layout.map_or(self.garden().grid(), |l| &l.grid);
        let coarse: BTreeMap<_, _> = layout
            .into_iter()
            .flat_map(|l| &l.coarse_tiles)
            .map(|t| (t.south_row * source.columns + t.west_column, t.edge_cells))
            .collect();
        let area = target.width_m.0.powi(2);
        for (&id, pool) in &n.surface {
            if pool.mineral_mg_n == 0 && pool.residue_mg_n == 0 {
                continue;
            }
            let edge = coarse.get(&id).copied().unwrap_or(1);
            let tile_parts = cells as f64 * f64::from(edge).powi(2);
            source.visit_square_overlaps(CellId(id), edge, target, |cell, parts| {
                let fraction = parts as f64 / tile_parts;
                field.mineral_mg_n_m2[cell.0 as usize] += pool.mineral_mg_n as f64 * fraction;
                field.residue_mg_n_m2[cell.0 as usize] += pool.residue_mg_n as f64 * fraction;
            })?;
        }
        for value in field
            .mineral_mg_n_m2
            .iter_mut()
            .chain(&mut field.residue_mg_n_m2)
        {
            *value /= area;
            if !value.is_finite() {
                return Err(Error::Invalid("surface nitrogen density overflow"));
            }
        }
        Ok(Some(field))
    }
}
