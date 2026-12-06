//! Restrict root extraction while retaining the full water stock for storage and drainage.
use super::*;

pub const MODEL: &str = "root-extraction-limit";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RootExtractionLimit {
    model: String,
    pub basis: StockBasis,
    pub provenance: String,
    pub theta_m3_m3: Vec<f64>,
}

pub(super) struct Extraction {
    pub profile: RootExtractionLimit,
    retained_m3: Vec<f64>,
}

impl RootExtractionLimit {
    pub(super) fn prepare(
        self,
        bottoms: &[f64],
        cells: usize,
        area: f64,
        capacities: &[f64],
        mesh: Option<&footprint::Mesh>,
    ) -> Result<Extraction> {
        if self.model != MODEL
            || self.provenance.trim().is_empty()
            || self.theta_m3_m3.len() != bottoms.len()
            || self.theta_m3_m3.iter().any(|v| !(0. ..=1.).contains(v))
        {
            return Err(Error::Invalid(
                "root extraction model, horizon limits or provenance",
            ));
        }
        let capacities = mesh.map_or(capacities, |m| m.capacities());
        let mut retained_m3 = Vec::with_capacity(capacities.len());
        for (store, &capacity) in capacities.iter().enumerate() {
            let (layer, volume) = if let Some(mesh) = mesh {
                (mesh.layer(store), mesh.bulk_volume(store))
            } else {
                let layer = store / cells;
                let top = if layer == 0 { 0. } else { bottoms[layer - 1] };
                (layer, area * (bottoms[layer] - top))
            };
            let floor = self.theta_m3_m3[layer] * volume;
            // Capacity and threshold may reach the same volume through different unit conversions.
            if !positive(volume)
                || !floor.is_finite()
                || floor - capacity > 8. * f64::EPSILON * capacity
            {
                return Err(Error::Invalid(
                    "root extraction limit exceeds soil capacity",
                ));
            }
            retained_m3.push(floor.min(capacity));
        }
        Ok(Extraction {
            profile: self,
            retained_m3,
        })
    }
}

impl Extraction {
    pub(super) fn available(&self, store: usize, water_m3: f64) -> f64 {
        (water_m3 - self.retained_m3[store]).max(0.)
    }
}
