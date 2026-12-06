//! One observed surface-water store, with explicit uptake credited against aggregate recession.
use super::*;
use crate::drydown::Drydown;
pub const SURFACE_MODEL: &str = "living-surface-recession";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Parameters {
    model: String,
    lower_water_m: f64,
    tau_seconds: f64,
    rain_fraction: f64,
    pub(super) provenance: String,
}
pub(super) struct Surface {
    recession: Drydown,
    rain_fraction: f64,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct SurfaceBudget {
    pub unadmitted_rain_m3: f64,
    pub unresolved_drydown_m3: f64,
    pub drydown_covered_by_uptake_m3: f64,
}
impl Parameters {
    pub(super) fn prepare(&self, capacity: &[Metres], single_layer: bool) -> Result<Surface> {
        if !single_layer
            || self.model != SURFACE_MODEL
            || self.provenance.trim().is_empty()
            || !(0. ..=1.).contains(&self.rain_fraction)
            || capacity.iter().any(|c| self.lower_water_m > c.0)
        {
            return Err(Error::Invalid(
                "surface recession support, capacity, partition or provenance",
            ));
        }
        Ok(Surface {
            recession: Drydown::new(Metres(self.lower_water_m), self.tau_seconds)?,
            rain_fraction: self.rain_fraction,
        })
    }
}
impl Surface {
    pub(super) fn admit(&self, cell_rain: f64, cells: usize, b: &mut Budget) -> f64 {
        let admitted = cell_rain * self.rain_fraction;
        b.surface_water
            .get_or_insert_with(Default::default)
            .unadmitted_rain_m3 += (cell_rain - admitted) * cells as f64;
        admitted
    }
    pub(super) fn targets(&self, stores: &[f64], area: f64, dt: i64) -> Result<Vec<(f64, f64)>> {
        stores
            .iter()
            .map(|&water| {
                let loss =
                    (self.recession.loss(Metres(water / area), dt as f64)?.0 * area).min(water);
                Ok((water, water - loss))
            })
            .collect()
    }
    pub(super) fn settle(state: &mut State, targets: Vec<(f64, f64)>) {
        let b = state
            .budget
            .surface_water
            .as_mut()
            .expect("surface rainfall accounted");
        for (water, (filled, target)) in state.soil_m3.iter_mut().zip(targets) {
            let extra = (*water - target).max(0.);
            b.unresolved_drydown_m3 += extra;
            b.drydown_covered_by_uptake_m3 += (filled - target).min(filled - *water);
            *water -= extra;
        }
    }
}
