//! Optional projected sky for horizontal point-leaf receivers in a living scenario.
use super::*;

pub const MODEL: &str = "point-leaf-sky";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PointSky {
    model: String,
    azimuth_sectors: u32,
    elevation_bands: u32,
}

impl PointSky {
    pub(super) fn rays(&self) -> u64 {
        u64::from(self.azimuth_sectors) * u64::from(self.elevation_bands)
    }

    pub(super) fn validate(&self, scenario: &Scenario, garden: &Garden) -> Result<()> {
        if self.model != MODEL || !(1..=1_048_576).contains(&self.rays()) {
            return Err(Error::Invalid("point leaf sky model or quadrature"));
        }
        if scenario.crown_light.is_some() {
            return Err(Error::Invalid(
                "point leaf sky requires point or horizontal-canopy optics",
            ));
        }
        garden.check_directional_forcing()
    }

    pub(super) fn view_factor(
        &self,
        garden: &Garden,
        point: [Metres; 3],
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<f64> {
        Ok(garden
            .sky_view(point, self.azimuth_sectors, self.elevation_bands, cancelled)?
            .horizontal_sky_view_factor)
    }

    pub(super) fn incident(
        &self,
        conditions: &crate::garden::Conditions<'_>,
        origin: [f64; 3],
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<f64> {
        if !origin.iter().all(|v| v.is_finite()) {
            return Err(Error::Invalid("point leaf receiver elevation overflow"));
        }
        let sky = conditions.angular_light(
            origin,
            self.azimuth_sectors,
            self.elevation_bands,
            cancelled,
        )?;
        Ok(sky.direct + sky.diffuse)
    }
}
