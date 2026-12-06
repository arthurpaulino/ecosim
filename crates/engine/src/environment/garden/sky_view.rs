//! Cosine-weighted view of the sky from a horizontal receiver amid opaque site geometry.
use super::*;
use std::f64::consts::TAU;

#[derive(Debug, Serialize)]
pub struct SkyView {
    pub receiver_enu_m: [Metres; 3],
    pub height_above_ground_m: Metres,
    pub azimuth_sectors: u32,
    pub elevation_bands: u32,
    pub visible_rays: u32,
    pub total_rays: u32,
    pub horizontal_sky_view_factor: f64,
}

impl SkyView {
    pub fn code_hash() -> String {
        crate::checksum(include_bytes!("sky_view.rs"))
    }
}

impl Garden {
    /// Azimuth and sin²(elevation) partition the projected hemisphere into equal weights.
    /// Classify each midpoint ray separately, including gaps underneath elevated obstacles.
    pub fn sky_view(
        &self,
        [east, north, height]: [Metres; 3],
        azimuth_sectors: u32,
        elevation_bands: u32,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<SkyView> {
        let total_rays = azimuth_sectors
            .checked_mul(elevation_bands)
            .filter(|n| (1..=1_048_576).contains(n))
            .ok_or(Error::Invalid(
                "sky view needs 1 to 1048576 angular samples",
            ))?;
        if self.grid().locate(east, north).is_none() || !height.0.is_finite() || height.0 < 0. {
            return Err(Error::Invalid(
                "sky view requires a point inside the plot and nonnegative height",
            ));
        }
        let up = self.geometry().map_or(0., |g| g.elevation(east.0, north.0)) + height.0;
        if !up.is_finite() {
            return Err(Error::Invalid("sky view receiver elevation overflow"));
        }
        let origin = [east.0, north.0, up];
        let (visible_rays, _) = projected_sky(
            azimuth_sectors,
            elevation_bands,
            |dir| {
                solid_obstruction(
                    self.wall(),
                    self.geometry(),
                    self.building_index.as_ref(),
                    origin,
                    dir,
                )
            },
            &mut cancelled,
        )?;
        Ok(SkyView {
            receiver_enu_m: origin.map(Metres),
            height_above_ground_m: height,
            azimuth_sectors,
            elevation_bands,
            visible_rays,
            total_rays,
            horizontal_sky_view_factor: f64::from(visible_rays) / f64::from(total_rays),
        })
    }
}

// Each ray represents the same projected solid angle at a horizontal receiver.
// The horizontal moment points toward the source. Opposite rays cancel exactly
// in an unobstructed hemisphere. The growth model uses even azimuth counts.
fn projected_sky(
    sectors: u32,
    bands: u32,
    mut blocked: impl FnMut([f64; 3]) -> bool,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<(u32, [f64; 2])> {
    let mut visible = 0;
    let mut moment = [0.; 2];
    for az in 0..sectors {
        let (east, north) = (TAU * (f64::from(az) + 0.5) / f64::from(sectors)).sin_cos();
        for band in 0..bands {
            if band % 256 == 0 && cancelled() {
                return Err(Error::Cancelled);
            }
            let z2 = (f64::from(band) + 0.5) / f64::from(bands);
            let h = (1. - z2).sqrt();
            let dir = [east * h, north * h, z2.sqrt()];
            if blocked(dir) {
                // The discrete horizontal moment of the complete regular circle is zero.
                // Subtract the obscured portion to preserve an exact open-sky zero.
                moment[0] -= dir[0];
                moment[1] -= dir[1];
            } else {
                visible += 1;
            }
        }
    }
    if visible == 0 {
        moment = [0.; 2];
    }
    Ok((visible, moment))
}

pub(crate) struct ShootLight {
    pub direct: f64,
    pub diffuse: f64,
    pub moment_en: [f64; 2],
}

impl Conditions<'_> {
    pub(crate) fn directional_channels(&self) -> Result<(f64, f64)> {
        let open = self.open_ppfd();
        let diffuse = self.diffuse_horizontal_ppfd().ok_or(Error::Invalid(
            "directional light requires a resolved diffuse PPFD channel",
        ))?;
        let beam = self.direct_horizontal_ppfd().ok_or(Error::Invalid(
            "directional light requires directionally resolved beam forcing",
        ))?;
        if (open - diffuse - beam).abs() > 16. * f64::EPSILON * open {
            return Err(Error::Invalid(
                "directional forcing cannot place the held beam at this solar position",
            ));
        }
        Ok((beam, diffuse))
    }

    /// Horizontal incident PPFD and its horizontal angular first moment.
    /// The prescribed diffuse channel is distributed over an isotropic sky.
    pub(crate) fn angular_light(
        &self,
        origin: [f64; 3],
        sectors: u32,
        bands: u32,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<ShootLight> {
        let (beam, diffuse) = self.directional_channels()?;
        let sun = self.sun;
        let blocked =
            |dir| solid_obstruction(self.wall, self.geometry, self.building_index, origin, dir);
        let direct = if beam > 0. && blocked([sun.east, sun.north, sun.up]) {
            0.
        } else {
            beam
        };
        let (rays, moment) = if diffuse > 0. {
            projected_sky(sectors, bands, blocked, cancelled)?
        } else {
            (0, [0.; 2])
        };
        let count = f64::from(sectors * bands);
        Ok(ShootLight {
            direct,
            diffuse: (f64::from(rays) / count) * diffuse,
            moment_en: [
                direct * sun.east + (moment[0] / count) * diffuse,
                direct * sun.north + (moment[1] / count) * diffuse,
            ],
        })
    }
}
