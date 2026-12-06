//! Optional interception and evaporation before infiltration on the native soil grid.
use super::*;

pub const MODEL: &str = "wet-weather";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    model: String,
    canopy_mm_per_lai: f64,
    wet_surface: bool,
    provenance: String,
}

impl Settings {
    pub(super) fn validate(&self, s: &Scenario) -> Result<()> {
        if self.model != MODEL
            || !self.canopy_mm_per_lai.is_finite()
            || self.canopy_mm_per_lai < 0.
            || self.provenance.trim().is_empty()
            || s.water_energy_physiology.is_none()
            || s.soil_profile.is_none()
            || s.physical_soil.is_some()
            || s.roof_routing.is_some()
            || s.surface_recession.is_some()
            || s.canopy_grid.is_some()
            || !matches!(
                s.canopy_model,
                Some(
                    canopy::CanopyModel::Horizontal
                        | canopy::CanopyModel::TwoLeaf
                        | canopy::CanopyModel::Layered
                )
            )
        {
            return Err(Error::Invalid(
                "wet-weather requires sourced nonnegative storage, physiology, layered soil and a native canopy model without roof routing",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct WetWeatherBudget {
    pub retained_m3: Vec<f64>,
    pub canopy_evaporation_m3: f64,
    /// Part of soil evaporation, counted once.
    pub wet_surface_evaporation_m3: f64,
}

impl Budget {
    pub fn retained_rain_m3(&self) -> f64 {
        self.wet_weather
            .as_ref()
            .map_or(0., |w| w.retained_m3.iter().sum())
    }
    pub fn canopy_evaporation_m3(&self) -> f64 {
        self.wet_weather
            .as_ref()
            .map_or(0., |w| w.canopy_evaporation_m3)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct WetTime {
    pub canopy: f64,
    pub ground: f64,
}

// A full wet surface uses its share of the interval first. Dry exchange
// resumes when liquid runs out. Never spend more than the available stock.
fn evaporate(stock: f64, potential: f64) -> (f64, f64) {
    let loss = stock.min(potential);
    (loss, if potential > 0. { loss / potential } else { 0. })
}

impl Settings {
    pub(super) fn route(
        &self,
        world: &World,
        next: &mut State,
        rain: f64,
        phys: &WaterEnergyPhysiology,
        air: &physiology::StepAir,
        lai: &[f64],
    ) -> Result<(Vec<WetTime>, Vec<f64>)> {
        let mut heights = vec![0_f64; world.cell_count];
        for p in &next.plants {
            let h = &mut heights[p.cell.0 as usize];
            if p.leaf_area_m2 > 0. {
                *h = h.max(p.height_m);
            }
        }
        let mut wet = Vec::with_capacity(world.cell_count);
        let mut percolation = vec![0.0_f64; world.cell_count];
        let mut budget = next
            .budget
            .wet_weather
            .take()
            .unwrap_or_else(|| WetWeatherBudget {
                retained_m3: vec![0.; world.cell_count],
                canopy_evaporation_m3: 0.,
                wet_surface_evaporation_m3: 0.,
            });
        let seconds = world.scenario.step_seconds;
        for (i, &leaves) in lai.iter().enumerate() {
            let exposed = (-leaves).exp();
            let cover = 1. - exposed;
            let capacity = leaves * world.area * self.canopy_mm_per_lai / 1000.;
            let incoming = budget.retained_m3[i] + rain * cover;
            let stored = incoming.min(capacity);
            let drip = incoming - stored; // includes overflow after leaf shedding
            let potential = if stored > 0. {
                phys.film_depth_m(air, Some(heights[i]), seconds)? * cover * world.area
            } else {
                0.
            };
            let (loss, canopy) = evaporate(stored, potential);
            budget.retained_m3[i] = stored - loss;
            budget.canopy_evaporation_m3 += loss;
            let direct = rain * exposed;
            let (surface, ground) = if self.wet_surface && direct > 0. {
                evaporate(
                    direct,
                    phys.film_depth_m(air, None, seconds)? * exposed * world.area,
                )
            } else {
                (0., 0.)
            };
            budget.wet_surface_evaporation_m3 += surface;
            *next.budget.soil_evaporation_m3.get_or_insert(0.) += surface;
            percolation[i] = world.wet_column(next, i, drip + (direct - surface));
            wet.push(WetTime { canopy, ground });
        }
        next.budget.wet_weather = Some(budget);
        Ok((wet, percolation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn film_limited_and_energy_limited_intervals() {
        assert_eq!(evaporate(1., 4.), (1., 0.25));
        assert_eq!(evaporate(4., 1.), (1., 1.));
        assert_eq!(evaporate(4., 0.), (0., 0.));
    }

    #[test]
    fn wet_weather_supports_two_leaf_and_layered_canopy_with_exact_conservation() {
        let start = 1_704_067_200_i64;
        let forcing: Vec<_> = (0..24)
            .map(|h| {
                let rain_m = if h % 6 == 2 { 0.004 } else { 0.0 };
                let sun = if (6..=18).contains(&h) { 450.0 } else { 0.0 };
                serde_json::json!({
                    "start": start + h * 3600,
                    "end": start + (h + 1) * 3600,
                    "direct_normal_ppfd": sun,
                    "diffuse_horizontal_ppfd": sun * 0.25,
                    "rain_m": rain_m,
                    "wind_east_m_s": 2.0,
                    "wind_north_m_s": 0.5,
                    "air": { "dry_bulb_k": 293.15, "relative_humidity": 0.65 }
                })
            })
            .collect();
        for canopy_model in [TWO_LEAF_CANOPY_MODEL, LAYERED_CANOPY_MODEL] {
            let scene = serde_json::json!({
                "model": "living-garden",
                "step_seconds": 3600,
                "environment": {
                    "schema": 1,
                    "model": "synthetic-garden-environment",
                    "site": { "latitude_deg": 43.74, "longitude_deg": 3.60 },
                    "grid": { "columns": 1, "rows": 1, "width_m": 4.0 },
                    "capacity_m": [0.08],
                    "initial_water_m": [0.05],
                    "forcing": forcing
                },
                "soil_profile": {
                    "texture": "loam",
                    "source": "Unit test layered soil",
                    "surface_thickness_m": 0.30,
                    "lower": [{ "thickness_m": 0.70, "capacity_m": [0.14], "initial_water_m": [0.10] }]
                },
                "canopy_model": canopy_model,
                "water_energy_physiology": {
                    "model": PHYSIOLOGY_MODEL,
                    "provenance": "Unit test physiology",
                    "elevation_m": 200.0
                },
                "wet_weather": {
                    "model": MODEL,
                    "canopy_mm_per_lai": 0.20,
                    "wet_surface": true,
                    "provenance": "Gash (1979) unit test"
                },
                "leaf_response": {
                    "quantum_yield_mol_co2_per_mol_photons": 0.05,
                    "gross_capacity_umol_co2_m2_s": 18.0,
                    "curvature": 0.7,
                    "dark_respiration_umol_co2_m2_s": 1.0
                },
                "leaf_m2_per_mol_structural_c": 0.4,
                "water_m3_per_mol_gross_c": 0.0025,
                "growth_fraction": 0.65,
                "plants": [{
                    "id": 1,
                    "form": "tree",
                    "east_m": 2.0,
                    "north_m": 2.0,
                    "height_m": 6.0,
                    "structural_mol_c": 120.0,
                    "reserve_mol_c": 10.0,
                    "rooting_depth_m": 0.9
                }],
                "events": []
            });
            let mut run = Run::from_json(&serde_json::to_vec(&scene).unwrap())
                .expect("wet-weather canopy run")
                .with_strict_process_guards(true);
            let st = run.seek(Tick(start + 24 * 3600)).expect("seek 24h");
            assert!(
                st.budget.canopy_evaporation_m3() > 0.0,
                "{canopy_model}: canopy interception evaporation must be positive"
            );
            assert!(
                st.budget.water_residual_m3.abs() < 1e-12,
                "{canopy_model}: water residual {}",
                st.budget.water_residual_m3
            );
            assert!(
                st.budget.carbon_residual_mol_c.abs() < 1e-12,
                "{canopy_model}: carbon residual {}",
                st.budget.carbon_residual_mol_c
            );
        }
    }
}
