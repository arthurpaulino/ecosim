//! Experimental directional extension of a young tree's leading shoot (`directional-shoot-growth`).
//!
//! Combines projected diffuse sky + beam cues against opaque site geometry (Robinson & Stone 2004,
//! `doi:10.1016/j.solener.2004.05.010`), whole-plant maintenance balance (Baltzer & Thomas 2007),
//! and lateral light vs. gravity motivation (Coutand et al. 2019, `doi:10.1371/journal.pone.0209973`).
//!
//! **Limits:** Omits reflected light, neighbour foliage screening, and blue-light photoreceptor cues.
use super::*;

pub const MODEL: &str = "directional-shoot-growth";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub model: String,
    pub source: String,
    pub life_stage: String,
    pub window_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adequate_mean_ppfd_umol_m2_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon_adequacy: Option<CarbonAdequacy>,
    pub maximum_lateral_per_vertical: f64,
    pub azimuth_sectors: u32,
    pub elevation_bands: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CarbonAdequacy {
    Maintenance,
}

impl Response {
    pub(super) fn validate(&self, s: &Scenario) -> Result<()> {
        if self.model != MODEL
            || self.source.trim().is_empty()
            || self.life_stage.trim().is_empty()
            || self.window_seconds == 0
            || i64::from(self.window_seconds) % s.step_seconds != 0
            || self.adequate_mean_ppfd_umol_m2_s.is_some() == self.carbon_adequacy.is_some()
            || self
                .adequate_mean_ppfd_umol_m2_s
                .is_some_and(|v| !positive(v))
            || !self.maximum_lateral_per_vertical.is_finite()
            || self.maximum_lateral_per_vertical < 0.
            || self.azimuth_sectors < 4
            || !self.azimuth_sectors.is_multiple_of(4)
            || !(1..=1_048_576)
                .contains(&(u64::from(self.azimuth_sectors) * u64::from(self.elevation_bands)))
        {
            return Err(Error::Invalid(
                "directional shoot profile, window, light threshold or sky quadrature",
            ));
        }
        Ok(())
    }
    pub(super) fn work(&self, steps: u64, samples: u64, step_seconds: i64) -> u64 {
        let windows = steps / (i64::from(self.window_seconds) / step_seconds) as u64;
        // Sky rays per temporal sample, and a conservative charge for copying completed
        // turns when appending to the checkpoint-shared path.
        samples * (u64::from(self.azimuth_sectors) * u64::from(self.elevation_bands) + 1)
            + windows * (windows + 1) / 2
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ShootCarbon {
    pub potential_assimilation_mol_c: f64,
    pub maintenance_demand_mol_c: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ShootExposure {
    pub seconds: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carbon: Option<ShootCarbon>,
    pub direct_mol_m2: f64,
    pub diffuse_mol_m2: f64,
    pub source_moment_en_mol_m2: [f64; 2],
}

#[derive(Clone, Debug, Serialize)]
pub struct Leader {
    pub apex_node: usize,
    pub initial_tip_enu_m: [f64; 3],
    /// Stem-relative points where the direction of actual extension changed.
    pub turns_enu_m: Arc<Vec<[f64; 3]>>,
    pub tip_enu_m: [f64; 3],
    pub upright_equivalent_height_m: f64,
    pub lateral_per_vertical_en: [f64; 2],
    pub accumulating: ShootExposure,
    pub last_complete: Option<ShootExposure>,
}

impl Leader {
    /// History is expressed relative to the opening scaffold. When the existing stem
    /// moves, the attached shoot translates in the site axes without changing length.
    pub(super) fn attached_point(&self, p: [f64; 3], radial: Option<&RadialAxis>) -> [f64; 3] {
        radial.map_or(p, |axis| {
            std::array::from_fn(|i| axis.distal_enu_m[i] + (p[i] - self.initial_tip_enu_m[i]))
        })
    }

    pub(super) fn new(apex_node: usize, tip: [f64; 3]) -> Self {
        Self {
            apex_node,
            initial_tip_enu_m: tip,
            turns_enu_m: Arc::default(),
            tip_enu_m: tip,
            upright_equivalent_height_m: tip[2],
            lateral_per_vertical_en: [0.; 2],
            accumulating: ShootExposure::default(),
            last_complete: None,
        }
    }

    fn record(
        &mut self,
        light: &crate::garden::ShootLight,
        seconds: i64,
        transmission: f64,
    ) -> Result<()> {
        let sample = &mut self.accumulating;
        sample.seconds = sample
            .seconds
            .checked_add(seconds as u32)
            .ok_or(Error::Invalid("shoot exposure duration overflow"))?;
        let to_mol = seconds as f64 * 1e-6 * transmission;
        sample.direct_mol_m2 += light.direct * to_mol;
        sample.diffuse_mol_m2 += light.diffuse * to_mol;
        for (total, rate) in sample
            .source_moment_en_mol_m2
            .iter_mut()
            .zip(light.moment_en)
        {
            *total += rate * to_mol;
        }
        if !(sample.direct_mol_m2 + sample.diffuse_mol_m2).is_finite()
            || !sample.source_moment_en_mol_m2.iter().all(|v| v.is_finite())
        {
            return Err(Error::Invalid("shoot exposure overflow"));
        }
        Ok(())
    }

    fn set_slope(&mut self, next_slope: [f64; 2]) {
        if self.lateral_per_vertical_en != next_slope {
            let previous = self.turns_enu_m.last().unwrap_or(&self.initial_tip_enu_m);
            if *previous != self.tip_enu_m {
                Arc::make_mut(&mut self.turns_enu_m).push(self.tip_enu_m);
            }
        }
        self.lateral_per_vertical_en = next_slope;
    }
    pub(super) fn rest(&mut self) {
        self.accumulating = ShootExposure::default();
        self.set_slope([0.; 2]);
    }

    pub(super) fn extend(
        &mut self,
        response: &Response,
        height: f64,
        potential: f64,
        maintenance: f64,
    ) -> Result<()> {
        // These are the same step-integrated flux and pre-payment demand used by
        // the plant budget. Leafless intervals reset the exposure in sample_shoot's caller.
        if response.carbon_adequacy.is_some() && self.accumulating.seconds > 0 {
            let carbon = self
                .accumulating
                .carbon
                .get_or_insert_with(ShootCarbon::default);
            carbon.potential_assimilation_mol_c += potential;
            carbon.maintenance_demand_mol_c += maintenance;
            if !carbon.potential_assimilation_mol_c.is_finite()
                || !carbon.maintenance_demand_mol_c.is_finite()
            {
                return Err(Error::Invalid("shoot carbon exposure overflow"));
            }
        }
        // An upright allometric increment sets the available extension length.
        // Reorient that length so lateral extension also costs growth.
        let length = height - self.upright_equivalent_height_m;
        if !height.is_finite() || length < 0. {
            return Err(Error::Invalid(
                "shoot requires nondecreasing structural growth",
            ));
        }
        let [east, north] = self.lateral_per_vertical_en;
        let norm = east.hypot(north).hypot(1.);
        for (coordinate, component) in self.tip_enu_m.iter_mut().zip([east, north, 1.]) {
            *coordinate += length * (component / norm);
        }
        if !norm.is_finite() || !self.tip_enu_m.iter().all(|v| v.is_finite()) {
            return Err(Error::Invalid("shoot direction or tip coordinate overflow"));
        }
        self.upright_equivalent_height_m = height;
        if self.accumulating.seconds == response.window_seconds {
            let observation = std::mem::take(&mut self.accumulating);
            let dose = observation.direct_mol_m2 + observation.diffuse_mol_m2;
            let shortage = if let Some(threshold) = response.adequate_mean_ppfd_umol_m2_s {
                let mean = dose / (f64::from(observation.seconds) * 1e-6);
                (1. - mean / threshold).max(0.)
            } else {
                let carbon = observation
                    .carbon
                    .as_ref()
                    .ok_or(Error::Invalid("missing shoot carbon exposure"))?;
                if carbon.maintenance_demand_mol_c > carbon.potential_assimilation_mol_c {
                    1. - carbon.potential_assimilation_mol_c / carbon.maintenance_demand_mol_c
                } else {
                    0.
                }
            };
            let next_slope = if dose > 0. && shortage > 0. {
                observation.source_moment_en_mol_m2.map(|v| {
                    (v / dose).clamp(-1., 1.) * shortage * response.maximum_lateral_per_vertical
                })
            } else {
                [0.; 2]
            };
            self.set_slope(next_slope);
            self.last_complete = Some(observation);
        }
        Ok(())
    }
}

impl Run {
    pub(super) fn shoot_work(&self, id: Option<u32>) -> u64 {
        let Some(response) = self
            .world
            .scenario
            .woody_architecture
            .as_ref()
            .and_then(|l| l.response(id))
        else {
            return 0;
        };
        let steps = ((self.world.garden.end_exclusive().0 - self.world.garden.start().0)
            / self.step_seconds()) as u64;
        response.work(
            steps,
            steps + self.world.extra_light_samples,
            self.step_seconds(),
        )
    }
}

impl Plant {
    pub(super) fn sample_shoot(
        &mut self,
        scenario: &Scenario,
        conditions: &crate::garden::Conditions<'_>,
        canopy: Option<&mut canopy::Canopy<'_>>,
        seconds: i64,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<f64> {
        let response = scenario
            .woody_architecture
            .as_ref()
            .and_then(|l| l.response(self.woody_profile))
            .expect("validated shoot profile");
        let [x, y, z] = self.woody_tip().expect("instantiated leader");
        let origin = [
            self.east_m + x,
            self.north_m + y,
            conditions.ground_elevation(self.east_m, self.north_m) + z,
        ];
        if !origin.iter().all(|v| v.is_finite()) {
            return Err(Error::Invalid("shoot position overflow"));
        }
        let sky = conditions.angular_light(
            origin,
            response.azimuth_sectors,
            response.elevation_bands,
            cancelled,
        )?;
        let incident = sky.direct + sky.diffuse;
        let mean = canopy.map_or(incident, |c| c.allocate(self, incident));
        let transmission = if incident > 0. { mean / incident } else { 0. };
        self.leader
            .as_mut()
            .expect("instantiated leader")
            .record(&sky, seconds, transmission)?;
        Ok(mean)
    }
}
