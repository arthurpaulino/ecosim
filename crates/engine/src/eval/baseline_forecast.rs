//! The forecast of a scenario's declared input baseline, made from the scenario's own inputs.
//!
//! A scenario may name a simple rival (`baseline_forecaster`). This module runs that rival
//! over the same forcing and events the simulation sees, so the two forecasts can be laid
//! side by side. It reads the scenario and never touches simulation state.
use super::*;
use crate::baselines::{InputBaseline, priestley_taylor_mm_day};

/// One forecast value over `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct BaselineForecastRow {
    pub start: Tick,
    pub end: Tick,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BaselineForecast {
    pub method: &'static str,
    pub quantity: &'static str,
    pub units: &'static str,
    /// One row per day counted from the scenario start, or per watering for the dose rule.
    pub rows: Vec<BaselineForecastRow>,
}

/// Reference-surface albedo of the Priestley–Taylor rival (FAO-56 grass).
const REFERENCE_ALBEDO: f64 = 0.23;

impl Run {
    /// Forecast of the baseline the scenario declares, or `None` when it declares none.
    ///
    /// - Priestley–Taylor: evapotranspiration (mm) per day from the forcing's light and air.
    /// - Rain-only bucket: stored water depth (m) at the end of each day from the forcing's rain.
    /// - Irrigation dose rule: change in volumetric water content for each watering event.
    pub fn baseline_forecast(&self) -> Result<Option<BaselineForecast>> {
        let w = &self.world;
        let s = &w.scenario;
        let Some(baseline) = &s.baseline_forecaster else {
            return Ok(None);
        };
        let (start, end) = (w.garden.start(), w.garden.end_exclusive());
        let step = s.step_seconds;
        // Whole steps only, as the simulation takes them.
        let steps = (end.0 - start.0) / step;
        let day_of = |at: i64| (at - start.0).div_euclid(86_400);
        let mut rows: Vec<BaselineForecastRow> = Vec::new();
        let mut daily = |from: i64, to: i64, add: f64, hold: bool| match rows.last_mut() {
            Some(row) if day_of(row.start.0) == day_of(from) => {
                row.end = Tick(to);
                row.value = if hold { add } else { row.value + add };
            }
            _ => rows.push(BaselineForecastRow {
                start: Tick(from),
                end: Tick(to),
                value: add,
            }),
        };
        let forecast = match *baseline {
            InputBaseline::PriestleyTaylor { alpha, elevation_m } => {
                for i in 0..steps {
                    let from = start.0 + i * step;
                    let mid = Tick(from + step / 2);
                    let conditions = self.garden_at(mid).conditions(mid)?;
                    let (shortwave, air) = physiology::step_shortwave_and_air(&conditions)?;
                    let energy = physiology::available_energy_w_m2(
                        REFERENCE_ALBEDO,
                        elevation_m,
                        shortwave,
                        air,
                        conditions.sun_direction().up,
                    )?;
                    let mm_day = priestley_taylor_mm_day(
                        (energy * 0.0864).max(0.),
                        air.dry_bulb_k - 273.15,
                        elevation_m,
                        alpha,
                    )?;
                    daily(from, from + step, mm_day * step as f64 / 86_400., false);
                }
                BaselineForecast {
                    method: "priestley_taylor",
                    quantity: "evapotranspiration",
                    units: "mm",
                    rows,
                }
            }
            InputBaseline::RainOnlyBucket {
                capacity_m,
                initial_water_m,
            } => {
                let mut water = initial_water_m;
                for i in 0..steps {
                    let from = start.0 + i * step;
                    let rain = w.garden.interval_rain(Tick(from), Tick(from + step))?;
                    water = (water + rain).min(capacity_m);
                    daily(from, from + step, water, true);
                }
                BaselineForecast {
                    method: "rain_only_bucket",
                    quantity: "stored_water_depth",
                    units: "m",
                    rows,
                }
            }
            InputBaseline::IrrigationDoseRule { .. } => {
                for event in self.events.iter() {
                    // Depth over the watered cell: a soil column, or a prescribed footprint cell.
                    let dose_mm = match &event.action {
                        Action::Irrigate { volume_m3, .. } => volume_m3 / w.area,
                        Action::IrrigateFootprint {
                            grid, volume_m3, ..
                        } => volume_m3 / (grid.width_m.0 * grid.width_m.0),
                        _ => continue,
                    } * 1000.;
                    rows.push(BaselineForecastRow {
                        start: event.at,
                        end: event.at,
                        value: baseline.predict_irrigation_contrast(dose_mm)?,
                    });
                }
                BaselineForecast {
                    method: "irrigation_dose_rule",
                    quantity: "volumetric_water_content_change",
                    units: "m3/m3",
                    rows,
                }
            }
        };
        Ok(Some(forecast))
    }
}
