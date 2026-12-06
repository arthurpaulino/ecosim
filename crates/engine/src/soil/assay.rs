//! Fixed-depth bulk-stock projection anchored once to a field inventory.
use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SoilStockBasis {
    FixedDepth,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TopsoilAssay {
    pub source: String,
    /// Stable plot and treatment identifier shared by both surveys.
    pub support_id: String,
    pub stock_basis: SoilStockBasis,
    pub cell: CellId,
    pub at: Tick,
    pub cell_area_m2: f64,
    pub surface_depth_m: f64,
    pub soc_kg_c_m2: Option<f64>,
    pub total_n_kg_n_m2: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct ProjectedStock {
    pub tracked_change: f64,
    pub bulk_stock: f64,
}

#[derive(Debug, Serialize)]
pub struct TopsoilProjection {
    pub at: Tick,
    pub soc_kg_c_m2: Option<ProjectedStock>,
    pub total_n_kg_n_m2: Option<ProjectedStock>,
}

#[derive(Debug, Serialize)]
pub struct StockError {
    pub engine_minus_observed: f64,
    pub persistence_minus_observed: f64,
}

#[derive(Debug, Serialize)]
pub struct TopsoilComparison {
    pub projection: TopsoilProjection,
    pub soc_error_kg_c_m2: Option<StockError>,
    pub total_n_error_kg_n_m2: Option<StockError>,
}

impl TopsoilAssay {
    fn validate(&self) -> Result<()> {
        if self.source.trim().is_empty()
            || self.support_id.trim().is_empty()
            || (self.soc_kg_c_m2.is_none() && self.total_n_kg_n_m2.is_none())
            || [self.soc_kg_c_m2, self.total_n_kg_n_m2]
                .into_iter()
                .flatten()
                .any(|s| !s.is_finite() || s < 0.)
        {
            return Err(Error::Invalid(
                "bulk assay requires a source, plot identifier and at least one nonnegative finite stock",
            ));
        }
        Ok(())
    }
}

fn project(measured: Option<f64>, opening: f64, closing: f64) -> Result<Option<ProjectedStock>> {
    let Some(measured) = measured else {
        return Ok(None);
    };
    if !opening.is_finite() || opening > measured {
        return Err(Error::Invalid(
            "invalid tracked opening stock or stock exceeds bulk soil assay",
        ));
    }
    let bulk_stock = (measured - opening) + closing;
    if !bulk_stock.is_finite() {
        return Err(Error::Invalid("bulk soil projection outside numeric range"));
    }
    Ok(Some(ProjectedStock {
        tracked_change: closing - opening,
        bulk_stock,
    }))
}

impl Run {
    pub fn compare_topsoil_assays(
        &self,
        opening: &TopsoilAssay,
        closing: &TopsoilAssay,
    ) -> Result<TopsoilComparison> {
        closing.validate()?;
        if opening.at >= closing.at
            || opening.cell != closing.cell
            || opening.cell_area_m2 != closing.cell_area_m2
            || opening.surface_depth_m != closing.surface_depth_m
            || opening.support_id != closing.support_id
        {
            return Err(Error::Invalid(
                "paired soil assays must measure the same plot, cell, area and depth on separate ordered dates",
            ));
        }
        let projection = self.project_topsoil_assay(opening, closing.at)?;
        let error = |first: Option<f64>,
                     last: Option<f64>,
                     predicted: Option<&ProjectedStock>|
         -> Option<StockError> {
            let observed = last?;
            Some(StockError {
                engine_minus_observed: predicted?.bulk_stock - observed,
                persistence_minus_observed: first? - observed,
            })
        };
        let soc_error_kg_c_m2 = error(
            opening.soc_kg_c_m2,
            closing.soc_kg_c_m2,
            projection.soc_kg_c_m2.as_ref(),
        );
        let total_n_error_kg_n_m2 = error(
            opening.total_n_kg_n_m2,
            closing.total_n_kg_n_m2,
            projection.total_n_kg_n_m2.as_ref(),
        );
        if soc_error_kg_c_m2.is_none() && total_n_error_kg_n_m2.is_none() {
            return Err(Error::Invalid(
                "soil assays have no measured element in common",
            ));
        }
        Ok(TopsoilComparison {
            projection,
            soc_error_kg_c_m2,
            total_n_error_kg_n_m2,
        })
    }

    /// Hold the unrepresented background constant and propagate changes on the measured support.
    pub fn project_topsoil_assay(
        &self,
        assay: &TopsoilAssay,
        at: Tick,
    ) -> Result<TopsoilProjection> {
        assay.validate()?;
        if self.layer_bottoms_m().first() != Some(&assay.surface_depth_m)
            || self.garden().grid().width_m.0.powi(2) != assay.cell_area_m2
            || at < assay.at
            || at > self.state().at
        {
            return Err(Error::Invalid(
                "topsoil assay requires matching cell area and surface depth, and ordered covered dates by the cursor",
            ));
        }
        let mut run = self.clone();
        let mut stocks = |time| -> Result<(f64, f64)> {
            let p = run
                .seek(time)?
                .nitrogen
                .as_ref()
                .and_then(|n| n.surface.get(&assay.cell.0))
                .ok_or(Error::Invalid("no topsoil inventory for assay cell"))?;
            let soil = p
                .active_topsoil
                .as_ref()
                .ok_or(Error::Invalid("no active topsoil on assay cell"))?;
            Ok((
                soil.active_mol_c * 0.012011 / assay.cell_area_m2,
                (soil.organic_mg_n + p.mineral_mg_n) as f64 * 1e-6 / assay.cell_area_m2,
            ))
        };
        let (opening_c, opening_n) = stocks(assay.at)?;
        let (closing_c, closing_n) = stocks(at)?;
        Ok(TopsoilProjection {
            at,
            soc_kg_c_m2: project(assay.soc_kg_c_m2, opening_c, closing_c)?,
            total_n_kg_n_m2: project(assay.total_n_kg_n_m2, opening_n, closing_n)?,
        })
    }
}
