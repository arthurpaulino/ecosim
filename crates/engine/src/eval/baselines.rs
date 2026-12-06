//! Selectable simple baseline forecasters for empirical validation and scoreboard comparison.
//!
//! Input-driven baselines (`InputBaseline`) evaluate directly from scenario/forcing inputs.
//! Observation-dependent baselines (`ObservationBaseline`) run in the forecast/evaluation layer
//! so observation replay never enters the core simulation loop.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

pub const MODEL: &str = "baseline-forecasters";
/// Standard Priestley–Taylor equilibrium coefficient for well-watered canopies.
pub const PRIESTLEY_TAYLOR_ALPHA: f64 = 1.26;
/// Latent heat of vaporization of water (MJ kg^-1, equivalent to MJ m^-2 mm^-1).
pub const LATENT_HEAT_MJ_PER_KG: f64 = 2.45;

/// Slope of the saturation vapour pressure curve Delta (kPa / deg C) at air temperature T (deg C).
/// FAO-56 Eq. 13.
pub fn sat_vapour_slope_kpa_per_c(temp_c: f64) -> Result<f64> {
    if !temp_c.is_finite() || temp_c <= -237.3 {
        return Err(Error::Invalid(
            "temperature outside saturation slope domain",
        ));
    }
    let denom = temp_c + 237.3;
    let es = 0.6108 * (17.27 * temp_c / denom).exp();
    let delta = 4098.0 * es / (denom * denom);
    if !delta.is_finite() || delta <= 0.0 {
        return Err(Error::Invalid("saturation slope overflow"));
    }
    Ok(delta)
}

/// Atmospheric pressure (kPa) from elevation above sea level (m). FAO-56 Eq. 7.
pub fn atmospheric_pressure_kpa(elevation_m: f64) -> Result<f64> {
    if !elevation_m.is_finite() || !(-500.0..=9000.0).contains(&elevation_m) {
        return Err(Error::Invalid(
            "elevation outside atmospheric pressure domain",
        ));
    }
    Ok(101.3 * ((293.0 - 0.0065 * elevation_m) / 293.0).powf(5.26))
}

/// Psychrometric constant gamma (kPa / deg C) at elevation (m). FAO-56 Eq. 8.
pub fn psychrometric_kpa_per_c(elevation_m: f64) -> Result<f64> {
    Ok(0.000665 * atmospheric_pressure_kpa(elevation_m)?)
}

/// Uncalibrated Priestley–Taylor evapotranspiration (mm/day) from daily net radiation minus soil
/// heat flux `rn_minus_g_mj_m2_day`, mean air temperature `temp_c`, elevation `elevation_m`, and `alpha`.
pub fn priestley_taylor_mm_day(
    rn_minus_g_mj_m2_day: f64,
    temp_c: f64,
    elevation_m: f64,
    alpha: f64,
) -> Result<f64> {
    if !rn_minus_g_mj_m2_day.is_finite() || !alpha.is_finite() || alpha <= 0.0 {
        return Err(Error::Invalid("invalid Priestley-Taylor inputs"));
    }
    let delta = sat_vapour_slope_kpa_per_c(temp_c)?;
    let gamma = psychrometric_kpa_per_c(elevation_m)?;
    let et = alpha * (delta / (delta + gamma)) * (rn_minus_g_mj_m2_day / LATENT_HEAT_MJ_PER_KG);
    if !et.is_finite() {
        return Err(Error::Invalid("Priestley-Taylor overflow"));
    }
    Ok(et.max(0.0))
}

/// Manabe (1969) bucket evapotranspiration (mm/day) for a run of days.
///
/// One store of `capacity_mm` fills with rain and spills the excess. Each day it loses
/// Priestley–Taylor demand scaled by `min(1, W / (0.75 · capacity))`. The store starts at
/// `initial_fraction` of capacity. This is the simplest rival that knows about rain.
pub fn manabe_bucket_et_mm_day(
    demand_mm_day: &[f64],
    rain_mm_day: &[f64],
    capacity_mm: f64,
    initial_fraction: f64,
) -> Result<(Vec<f64>, f64)> {
    if demand_mm_day.len() != rain_mm_day.len()
        || !capacity_mm.is_finite()
        || capacity_mm <= 0.0
        || !(0.0..=1.0).contains(&initial_fraction)
        || demand_mm_day
            .iter()
            .chain(rain_mm_day)
            .any(|v| !v.is_finite() || *v < 0.0)
    {
        return Err(Error::Invalid("invalid bucket evapotranspiration inputs"));
    }
    let mut water = initial_fraction * capacity_mm;
    let mut et = Vec::with_capacity(demand_mm_day.len());
    for (&demand, &rain) in demand_mm_day.iter().zip(rain_mm_day) {
        water = (water + rain).min(capacity_mm);
        let loss = (demand * (water / (0.75 * capacity_mm)).min(1.0)).min(water);
        water -= loss;
        et.push(loss);
    }
    Ok((et, water / capacity_mm))
}

/// A straight-line rule fitted where measurements exist and applied unchanged where they do
/// not: an intercept and one slope per predictor, by ordinary least squares.
///
/// This is the out-of-sample empirical benchmark of land-surface model evaluation (Best et
/// al. 2015): it shows how much of a measured outcome the inputs alone explain, with no
/// knowledge of the scored site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinearTransfer {
    pub intercept: f64,
    pub slopes: Vec<f64>,
}

impl LinearTransfer {
    pub fn fit<const N: usize>(predictors: &[[f64; N]], observed: &[f64]) -> Result<Self> {
        if N == 0
            || predictors.len() != observed.len()
            || predictors.len() <= N
            || predictors
                .iter()
                .flatten()
                .chain(observed)
                .any(|v| !v.is_finite())
        {
            return Err(Error::Invalid("invalid transfer regression data"));
        }
        let n = observed.len() as f64;
        let mut mean = [0.0; N];
        for row in predictors {
            for (m, v) in mean.iter_mut().zip(row) {
                *m += v / n;
            }
        }
        let mean_y = observed.iter().sum::<f64>() / n;
        // Normal equations on centred predictors, with the right-hand side as a last column.
        let mut a = vec![vec![0.0; N + 1]; N];
        for (row, y) in predictors.iter().zip(observed) {
            for (i, equation) in a.iter_mut().enumerate() {
                let xi = row[i] - mean[i];
                for (j, cell) in equation.iter_mut().take(N).enumerate() {
                    *cell += xi * (row[j] - mean[j]);
                }
                equation[N] += xi * (y - mean_y);
            }
        }
        let largest = (0..N).map(|i| a[i][i]).fold(0.0, f64::max);
        for col in 0..N {
            let pivot = (col..N)
                .max_by(|&p, &q| a[p][col].abs().total_cmp(&a[q][col].abs()))
                .expect("at least one row");
            a.swap(col, pivot);
            let lead = a[col].clone();
            if lead[col].abs() <= 1e-12 * largest {
                return Err(Error::Invalid(
                    "transfer regression predictors are constant or collinear",
                ));
            }
            for (r, equation) in a.iter_mut().enumerate() {
                if r != col {
                    let factor = equation[col] / lead[col];
                    for (cell, v) in equation.iter_mut().zip(&lead).skip(col) {
                        *cell -= factor * v;
                    }
                }
            }
        }
        let slopes: Vec<f64> = (0..N).map(|i| a[i][N] / a[i][i]).collect();
        let intercept = mean_y - slopes.iter().zip(mean).map(|(s, m)| s * m).sum::<f64>();
        if !intercept.is_finite() || slopes.iter().any(|s| !s.is_finite()) {
            return Err(Error::Invalid("transfer regression overflow"));
        }
        Ok(Self { intercept, slopes })
    }

    pub fn predict(&self, predictors: &[f64]) -> Result<f64> {
        if predictors.len() != self.slopes.len() || predictors.iter().any(|v| !v.is_finite()) {
            return Err(Error::Invalid("invalid transfer regression predictors"));
        }
        Ok(self.intercept
            + self
                .slopes
                .iter()
                .zip(predictors)
                .map(|(s, v)| s * v)
                .sum::<f64>())
    }
}

/// Input-driven baseline forecasters selectable directly from scenario/forcing inputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum InputBaseline {
    /// Priestley–Taylor ET (mm/day) from net radiation (MJ m^-2 day^-1) and air temperature (deg C).
    PriestleyTaylor {
        #[serde(default = "default_pt_alpha")]
        alpha: f64,
        #[serde(default)]
        elevation_m: f64,
    },
    /// Linear soil-moisture contrast (VWC) from applied irrigation depth (mm).
    IrrigationDoseRule { slope_vwc_per_mm: f64 },
    /// Rain-only soil bucket (depth in m) with zero transpiration or drydown.
    RainOnlyBucket {
        capacity_m: f64,
        initial_water_m: f64,
    },
}

fn default_pt_alpha() -> f64 {
    PRIESTLEY_TAYLOR_ALPHA
}

impl InputBaseline {
    pub fn validate(&self) -> Result<()> {
        match *self {
            Self::PriestleyTaylor { alpha, elevation_m } => {
                if !alpha.is_finite() || alpha <= 0.0 {
                    return Err(Error::Invalid("Priestley-Taylor alpha must be positive"));
                }
                atmospheric_pressure_kpa(elevation_m)?;
            }
            Self::IrrigationDoseRule { slope_vwc_per_mm } => {
                if !slope_vwc_per_mm.is_finite() {
                    return Err(Error::Invalid("irrigation dose slope must be finite"));
                }
            }
            Self::RainOnlyBucket {
                capacity_m,
                initial_water_m,
            } => {
                if !capacity_m.is_finite()
                    || capacity_m <= 0.0
                    || !(0.0..=capacity_m).contains(&initial_water_m)
                {
                    return Err(Error::Invalid("rain-only bucket bounds"));
                }
            }
        }
        Ok(())
    }

    pub fn predict_et_mm_day(&self, rn_minus_g_mj_m2_day: f64, temp_c: f64) -> Result<f64> {
        match *self {
            Self::PriestleyTaylor { alpha, elevation_m } => {
                priestley_taylor_mm_day(rn_minus_g_mj_m2_day, temp_c, elevation_m, alpha)
            }
            _ => Err(Error::Invalid("baseline does not forecast ET")),
        }
    }

    pub fn predict_irrigation_contrast(&self, dose_mm: f64) -> Result<f64> {
        match *self {
            Self::IrrigationDoseRule { slope_vwc_per_mm } => {
                if !dose_mm.is_finite() || dose_mm < 0.0 {
                    return Err(Error::Invalid("negative or nonfinite irrigation dose"));
                }
                Ok(slope_vwc_per_mm * dose_mm)
            }
            _ => Err(Error::Invalid(
                "baseline does not forecast irrigation contrast",
            )),
        }
    }

    pub fn predict_rain_only_depths(&self, rain_m: &[f64]) -> Result<Vec<f64>> {
        match *self {
            Self::RainOnlyBucket {
                capacity_m,
                initial_water_m,
            } => {
                self.validate()?;
                let mut water = initial_water_m;
                let mut out = Vec::with_capacity(rain_m.len());
                for &r in rain_m {
                    if !r.is_finite() || r < 0.0 {
                        return Err(Error::Invalid("negative or nonfinite rain depth"));
                    }
                    water = (water + r).min(capacity_m);
                    out.push(water);
                }
                Ok(out)
            }
            _ => Err(Error::Invalid("baseline does not forecast soil water")),
        }
    }
}

/// Observation-dependent baseline forecasters executed in the forecast/evaluation layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObservationBaseline {
    /// Yesterday's observed value (or opening value on day 0).
    Persistence { opening: f64 },
    /// Linear extrapolation of the preceding observed increment (e.g., last year's leader extension).
    PriorTrend { previous: f64, prior_delta: f64 },
    /// Constant pooled training mean.
    TrainingMean { mean: f64 },
    /// Constant pooled survival probability over a reference duration.
    PooledRate {
        opening_fraction: f64,
        reference: crate::cohort::ReferenceSurvival,
    },
}

impl ObservationBaseline {
    /// Produce one-step-ahead forecasts aligned to `observed` without peeking at `observed[i]`.
    pub fn forecast_one_step(&self, observed: &[f64]) -> Result<Vec<f64>> {
        match *self {
            Self::Persistence { opening } => {
                if !opening.is_finite() {
                    return Err(Error::Invalid("nonfinite persistence opening"));
                }
                let mut out = Vec::with_capacity(observed.len());
                let mut last = opening;
                for &y in observed {
                    if !y.is_finite() {
                        return Err(Error::Invalid("nonfinite observation"));
                    }
                    out.push(last);
                    last = y;
                }
                Ok(out)
            }
            Self::PriorTrend {
                previous,
                prior_delta,
            } => {
                if !previous.is_finite() || !prior_delta.is_finite() {
                    return Err(Error::Invalid("nonfinite prior trend parameters"));
                }
                let mut out = Vec::with_capacity(observed.len());
                let mut prev = previous;
                let mut delta = prior_delta;
                for &y in observed {
                    if !y.is_finite() {
                        return Err(Error::Invalid("nonfinite observation"));
                    }
                    out.push(prev + delta);
                    delta = y - prev;
                    prev = y;
                }
                Ok(out)
            }
            Self::TrainingMean { mean } => {
                if !mean.is_finite() {
                    return Err(Error::Invalid("nonfinite training mean"));
                }
                Ok(vec![mean; observed.len()])
            }
            Self::PooledRate { .. } => Err(Error::Invalid(
                "pooled rate requires elapsed seconds; call forecast_survival_at",
            )),
        }
    }

    pub fn forecast_survival_at(&self, elapsed_seconds: u64) -> Result<f64> {
        match *self {
            Self::PooledRate {
                opening_fraction,
                reference,
            } => {
                if !(0.0..=1.0).contains(&opening_fraction) {
                    return Err(Error::Invalid("opening survival fraction out of bounds"));
                }
                Ok(opening_fraction * reference.over_seconds(elapsed_seconds)?)
            }
            _ => Err(Error::Invalid("baseline is not a pooled survival rate")),
        }
    }
}

/// Unified forecaster selector for forecast-layer tooling and scenarios.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "layer", rename_all = "snake_case", deny_unknown_fields)]
pub enum ForecasterSelection {
    Mechanistic,
    InputBaseline { baseline: InputBaseline },
    ObservationBaseline { baseline: ObservationBaseline },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priestley_taylor_matches_standard_fao56_constants() -> Result<()> {
        // At 20 deg C, Delta ~= 0.1447 kPa/C; at sea level gamma ~= 0.06736 kPa/C.
        // Delta/(Delta+gamma) ~= 0.6824; for Rn - G = 12 MJ/m2/d and alpha = 1.26:
        // ET ~= 1.26 * 0.6824 * (12 / 2.45) ~= 4.21 mm/day.
        let et = priestley_taylor_mm_day(12.0, 20.0, 0.0, PRIESTLEY_TAYLOR_ALPHA)?;
        assert!((et - 4.21).abs() < 0.03, "got {et}");
        assert_eq!(priestley_taylor_mm_day(-2.0, 20.0, 0.0, 1.26)?, 0.0);
        Ok(())
    }

    #[test]
    fn observation_baselines_never_peek_at_current_observation() -> Result<()> {
        let obs = [2.0, 3.0, 5.0, 4.0];
        let pers = ObservationBaseline::Persistence { opening: 1.5 }.forecast_one_step(&obs)?;
        assert_eq!(pers, vec![1.5, 2.0, 3.0, 5.0]);
        let trend = ObservationBaseline::PriorTrend {
            previous: 1.0,
            prior_delta: 0.5,
        }
        .forecast_one_step(&obs)?;
        assert_eq!(trend, vec![1.5, 3.0, 4.0, 7.0]);
        let mean = ObservationBaseline::TrainingMean { mean: 3.5 }.forecast_one_step(&obs)?;
        assert_eq!(mean, vec![3.5, 3.5, 3.5, 3.5]);
        Ok(())
    }

    #[test]
    fn a_transfer_regression_recovers_a_line_and_refuses_a_constant_predictor() -> Result<()> {
        let rows: Vec<[f64; 2]> = (0..12)
            .map(|i| [f64::from(i) * 25.0, f64::from((i * 7) % 5) - 2.0])
            .collect();
        let observed: Vec<f64> = rows
            .iter()
            .map(|r| 2.0 + 0.03 * r[0] - 1.5 * r[1])
            .collect();
        let fit = LinearTransfer::fit(&rows, &observed)?;
        assert!((fit.intercept - 2.0).abs() < 1e-9, "{fit:?}");
        assert!((fit.slopes[0] - 0.03).abs() < 1e-12 && (fit.slopes[1] + 1.5).abs() < 1e-9);
        assert!((fit.predict(&[100.0, 1.0])? - 3.5).abs() < 1e-9);
        assert!(fit.predict(&[100.0]).is_err());
        let flat: Vec<[f64; 2]> = rows.iter().map(|r| [r[0], 4.0]).collect();
        assert!(LinearTransfer::fit(&flat, &observed).is_err());
        assert!(LinearTransfer::fit(&rows[..2], &observed[..2]).is_err());
        Ok(())
    }
}
