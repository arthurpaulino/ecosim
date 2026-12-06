//! Potential horizontal photon exposure at a fixed point, before interception by vegetation.
use super::*;

#[derive(Debug, Serialize)]
pub struct SiteSkyView {
    pub format: &'static str,
    pub status: &'static str,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub report_code_sha256: String,
    pub at_utc_s: Tick,
    pub receiver: crate::garden::SkyView,
}

#[derive(Debug, Serialize)]
pub struct SiteLightExposure {
    pub format: &'static str,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub report_code_sha256: String,
    pub start_utc_s: Tick,
    pub end_utc_s: Tick,
    pub step_seconds: i64,
    pub max_sample_seconds: i64,
    pub samples: u64,
    pub east_m: Metres,
    pub north_m: Metres,
    pub height_above_ground_m: Metres,
    /// Durations classify each sampling interval by the sun at its midpoint.
    pub geometric_daylight_seconds: i64,
    pub solid_shadow_seconds: i64,
    pub open_horizontal_mol_m2: f64,
    pub before_foliage_mol_m2: f64,
    /// None when a positive forcing interval lacks a measured or prescribed partition.
    pub before_foliage_components: Option<SiteLightComponents>,
    /// Time means over all observed seconds, including darkness.
    pub mean_open_horizontal_ppfd_umol_m2_s: f64,
    pub mean_before_foliage_ppfd_umol_m2_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crown_paths: Option<CrownPaths>,
}

#[derive(Debug, Default, Serialize)]
pub struct SiteLightComponents {
    pub direct_horizontal_mol_m2: f64,
    pub diffuse_horizontal_mol_m2: f64,
}

#[derive(Debug, Serialize)]
pub struct CrownPaths {
    pub clear_sun_seconds: i64,
    /// Time with one or more crown-plane crossings, excluding solid shade.
    pub crossing_seconds: i64,
    /// Direct photons incident on those paths, before interception. None if the beam is unresolved.
    pub crossing_beam_mol_m2: Option<f64>,
}

impl Run {
    pub fn site_sky_view(
        &self,
        point: [Metres; 3],
        azimuth_sectors: u32,
        elevation_bands: u32,
        cancelled: impl FnMut() -> bool,
    ) -> Result<SiteSkyView> {
        let receiver =
            self.garden()
                .sky_view(point, azimuth_sectors, elevation_bands, cancelled)?;
        Ok(SiteSkyView {
            format: "site-sky-view",
            status: "experimental horizontal sky view through opaque terrain, walls and buildings",
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            report_code_sha256: crate::garden::SkyView::code_hash(),
            at_utc_s: self.current.at,
            receiver,
        })
    }

    /// Integrate prescribed weather and dated site geometry without advancing the biological state.
    pub fn site_light_exposure(
        &self,
        start: Tick,
        end: Tick,
        point: [Metres; 3],
        max_sample_seconds: Option<i64>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<SiteLightExposure> {
        self.integrate_site_light(start, end, point, max_sample_seconds, false, cancelled)
    }

    pub fn has_crown_light_grid(&self) -> bool {
        self.world.scenario.crown_light.is_some()
    }

    /// Trace the solar ray through foliage and woody planes from each opening step
    /// on this branch. Multiple overlapping planes count as one affected path.
    pub fn crown_path_exposure(
        &self,
        start: Tick,
        end: Tick,
        point: [Metres; 3],
        max_sample_seconds: Option<i64>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<SiteLightExposure> {
        self.integrate_site_light(start, end, point, max_sample_seconds, true, cancelled)
    }

    fn integrate_site_light(
        &self,
        start: Tick,
        end: Tick,
        [east, north, height]: [Metres; 3],
        max_sample_seconds: Option<i64>,
        with_crowns: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<SiteLightExposure> {
        let garden = self.garden();
        let origin = garden.start();
        let step = self.step_seconds();
        let sample = max_sample_seconds.unwrap_or(self.light_sample_seconds());
        if !(1..=step).contains(&sample) {
            return Err(Error::Invalid(
                "site light sampling must be between one second and the biological step",
            ));
        }
        if start < origin || start >= end || !garden.covers(end) {
            return Err(Error::Invalid(
                "site light requires an increasing interval inside the forcing coverage",
            ));
        }
        if garden.grid().locate(east, north).is_none() || !height.0.is_finite() || height.0 < 0. {
            return Err(Error::Invalid(
                "site light requires a point inside the plot and a finite nonnegative sensor height",
            ));
        }
        let mut replay = if with_crowns {
            let grid = self
                .world
                .scenario
                .crown_light
                .as_ref()
                .ok_or(Error::Invalid("crown paths require a crown light grid"))?;
            Some((self.clone(), grid))
        } else {
            None
        };
        let sensor_up = garden
            .geometry()
            .map_or(0., |g| g.elevation(east.0, north.0))
            + height.0;
        if !sensor_up.is_finite() {
            return Err(Error::Invalid("sensor elevation overflow"));
        }
        let mut planes = Vec::new();
        let mut work = 0u64;
        let mut result = SiteLightExposure {
            format: "site-light-exposure",
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            report_code_sha256: checksum(include_bytes!("site_light.rs")),
            start_utc_s: start,
            end_utc_s: end,
            step_seconds: step,
            max_sample_seconds: sample,
            samples: 0,
            east_m: east,
            north_m: north,
            height_above_ground_m: height,
            geometric_daylight_seconds: 0,
            solid_shadow_seconds: 0,
            open_horizontal_mol_m2: 0.,
            before_foliage_mol_m2: 0.,
            before_foliage_components: Some(SiteLightComponents::default()),
            mean_open_horizontal_ppfd_umol_m2_s: 0.,
            mean_before_foliage_ppfd_umol_m2_s: 0.,
            crown_paths: with_crowns.then_some(CrownPaths {
                clear_sun_seconds: 0,
                crossing_seconds: 0,
                crossing_beam_mol_m2: Some(0.),
            }),
        };
        // A fixed point sees the same diffuse sky until a dated site intervention.
        let mut sky_view: Option<(&Garden, f64)> = None;
        let mut at = start.0;
        let first_step = (start.0 - origin.0) / step;
        let last_step = (end.0 - 1 - origin.0) / step;
        while at < end.0 {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            // A receiver can start midway through a step. Use that step's opening crowns
            // and split at its end, where either a management event or forcing may change.
            let offset = (at - origin.0) % step;
            let remaining = (step - offset).min(end.0 - at);
            let duration = garden.sample_duration(Tick(at), sample.min(remaining))?;
            if (at == start.0 || offset == 0)
                && let Some((run, grid)) = &mut replay
            {
                let state = run.seek_interruptible(Tick(at - offset), &mut cancelled)?;
                work += state.plants.len() as u64;
                planes = grid.sun_planes(&state.plants)?;
            }
            if with_crowns {
                work += planes.len() as u64 + 1;
                self.replay_budget()
                    .check((last_step - first_step + 1) as u64, work)?;
            }
            let midpoint = Tick(at + duration / 2);
            let site = self.garden_at(midpoint);
            let conditions = site.conditions(midpoint)?;
            let (shaded, mut ppfd) = conditions.light(east.0, north.0, height.0);
            let components = if let Some(sky) = &self.world.scenario.point_leaf_sky {
                let (beam, diffuse) = conditions.directional_channels()?;
                work = work.saturating_add(1);
                let view = match sky_view {
                    _ if diffuse == 0. => 0.,
                    Some((previous, factor)) if std::ptr::eq(previous, site) => factor,
                    _ => {
                        work = work.saturating_add(sky.rays());
                        self.replay_budget()
                            .check((last_step - first_step + 1) as u64, work)?;
                        let factor =
                            sky.view_factor(site, [east, north, height], &mut cancelled)?;
                        sky_view = Some((site, factor));
                        factor
                    }
                };
                self.replay_budget()
                    .check((last_step - first_step + 1) as u64, work)?;
                let direct = if shaded { 0. } else { beam };
                let diffuse = view * diffuse;
                ppfd = direct + diffuse;
                Some((direct, diffuse))
            } else {
                // A held total with a measured diffuse channel partitions horizontal
                // photons even when its mean beam cannot be assigned a solar direction.
                conditions
                    .diffuse_horizontal_ppfd()
                    .map(|diffuse| (ppfd - diffuse, diffuse))
            };
            if conditions.sun_above_horizon() {
                result.geometric_daylight_seconds += duration;
            }
            if shaded {
                result.solid_shadow_seconds += duration;
            }
            let to_mol = duration as f64 * 1e-6;
            if !shaded
                && conditions.sun_above_horizon()
                && let Some(paths) = &mut result.crown_paths
            {
                let sun = conditions.sun_direction();
                let crossing = planes.iter().any(|(rect, up)| {
                    if *up <= sensor_up {
                        return false;
                    }
                    let distance = (*up - sensor_up) / sun.up;
                    rect.contains(east.0 + distance * sun.east, north.0 + distance * sun.north)
                });
                if crossing {
                    paths.crossing_seconds += duration;
                    paths.crossing_beam_mol_m2 = paths
                        .crossing_beam_mol_m2
                        .zip(conditions.direct_horizontal_ppfd())
                        .map(|(sum, beam)| sum + beam * to_mol);
                } else {
                    paths.clear_sun_seconds += duration;
                }
            }
            match (&mut result.before_foliage_components, components) {
                (Some(sum), Some((direct, diffuse))) => {
                    sum.direct_horizontal_mol_m2 += direct * to_mol;
                    sum.diffuse_horizontal_mol_m2 += diffuse * to_mol;
                }
                (_, None) => result.before_foliage_components = None,
                _ => {}
            }
            result.open_horizontal_mol_m2 += conditions.open_ppfd() * to_mol;
            result.before_foliage_mol_m2 += ppfd * to_mol;
            at += duration;
            result.samples += 1;
        }
        let exposure_per_unit_ppfd = (end.0 - start.0) as f64 * 1e-6;
        result.mean_open_horizontal_ppfd_umol_m2_s =
            result.open_horizontal_mol_m2 / exposure_per_unit_ppfd;
        result.mean_before_foliage_ppfd_umol_m2_s =
            result.before_foliage_mol_m2 / exposure_per_unit_ppfd;
        if !result.mean_open_horizontal_ppfd_umol_m2_s.is_finite()
            || !result.mean_before_foliage_ppfd_umol_m2_s.is_finite()
        {
            return Err(Error::Invalid("site light exposure overflow"));
        }
        Ok(result)
    }
}
