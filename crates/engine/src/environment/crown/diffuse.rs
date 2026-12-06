//! Read-only diffuse transmission through the current horizontal crown planes.
use super::*;
use std::{f64::consts::TAU, sync::OnceLock};

const BANDS: usize = 8;
const AZIMUTHS: usize = 8;
const RAYS: usize = BANDS * AZIMUTHS;

struct Ray {
    east: f64,
    north: f64,
    secant: f64,
}

// Uniform in cos²(zenith) gives equal incident energy on a horizontal surface
// under isotropic sky radiance. Stagger successive rings to avoid radial spokes.
fn rays() -> &'static [Ray; RAYS] {
    static SKY: OnceLock<[Ray; RAYS]> = OnceLock::new();
    SKY.get_or_init(|| {
        std::array::from_fn(|i| {
            let band = i / AZIMUTHS;
            let mu2 = (band as f64 + 0.5) / BANDS as f64;
            let slope = ((1. - mu2) / mu2).sqrt();
            let offset = (band as f64 + 0.5) / BANDS as f64;
            let angle = TAU * ((i % AZIMUTHS) as f64 + offset) / AZIMUTHS as f64;
            let (sin, cos) = angle.sin_cos();
            Ray {
                east: slope * cos,
                north: slope * sin,
                secant: 1. / mu2.sqrt(),
            }
        })
    })
}

/// Fractions of open diffuse horizontal irradiance. Both use the same sky.
/// Horizontal leaves keep optical depth constant along intersecting rays.
/// Spherical leaf orientations increase depth by the ray's path length factor.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct DiffuseTransmission {
    pub horizontal: f64,
    pub spherical: f64,
}

impl DiffuseTransmission {
    /// Area mean for a repeating single foliage layer with uniform optical depth
    /// inside its covered fraction. Translating its shadow preserves that fraction.
    /// Supply vertical optical depth *within* cover, not averaged over gaps.
    pub fn repeating_layer(cover: f64, depth: f64) -> Result<Self> {
        if !(0. ..=1.).contains(&cover) || !depth.is_finite() || depth < 0. {
            return Err(Error::Invalid("diffuse cover or optical depth"));
        }
        let spherical = rays()
            .iter()
            .step_by(AZIMUTHS)
            .map(|ray| (-depth * ray.secant).exp())
            .sum::<f64>()
            / BANDS as f64;
        Ok(Self {
            horizontal: (1. - cover) + cover * (-depth).exp(),
            spherical: (1. - cover) + cover * spherical,
        })
    }
}

impl Run {
    /// Sample a horizontal receiver above local ground at the current state.
    /// Only crown foliage and woody area attenuate the sky. Outside the plot is
    /// open. This diagnostic excludes terrain and building shadows and never
    /// changes the photon ledger, physiology or the direct beam.
    pub fn diffuse_sky(
        &self,
        east: Metres,
        north: Metres,
        height: Metres,
    ) -> Result<DiffuseTransmission> {
        let crown = self
            .world
            .scenario
            .crown_light
            .as_ref()
            .ok_or(Error::Invalid("diffuse sky requires a crown grid"))?;
        crown
            .grid
            .locate(east, north)
            .ok_or(Error::Invalid("diffuse receiver outside plot"))?;
        let at = self.state().at;
        let garden = self.garden_at(at);
        let up = garden.conditions(at)?.ground_elevation(east.0, north.0) + height.0;
        if height.0 < 0. || !up.is_finite() {
            return Err(Error::Invalid("diffuse receiver height"));
        }
        let (planes, _) = crown.footprints(&self.state().plants)?;
        let mut depth = [0.; RAYS];
        for plane in planes.iter().take_while(|p| p.up_m > up) {
            let dz = plane.up_m - up;
            let tau = crown.extinction * (plane.leaf_m2 / plane.inside_m2 + plane.woody_index);
            for (ray, d) in rays().iter().zip(&mut depth) {
                if plane
                    .rect
                    .contains(east.0 + dz * ray.east, north.0 + dz * ray.north)
                {
                    *d += tau;
                }
            }
        }
        let mut horizontal = 0.;
        let mut spherical = 0.;
        for (ray, d) in rays().iter().zip(depth) {
            horizontal += (-d).exp();
            spherical += (-d * ray.secant).exp();
        }
        Ok(DiffuseTransmission {
            horizontal: horizontal / RAYS as f64,
            spherical: spherical / RAYS as f64,
        })
    }
}
