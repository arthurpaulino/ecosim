//! Conditional moments for survival of an exchangeable cohort from a known initial census.
use crate::{Error, Result, Tick};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;
pub const MODEL: &str = "cohort-survival";

/// Survival measured over a declared elapsed time. Transferring it to other
/// durations assumes the conditional mortality hazard is constant.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceSurvival {
    pub probability: f64,
    pub reference_seconds: NonZeroU64,
}

impl ReferenceSurvival {
    pub fn over_seconds(self, seconds: u64) -> Result<f64> {
        survival_over(
            self.probability,
            seconds as f64 / self.reference_seconds.get() as f64,
        )
    }
}

/// Fractions of the same originally planted stock alive at two dated censuses.
/// A rise can reflect replacements or a changed denominator, outside this model.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedSurvival {
    pub observed_from: Tick,
    pub observed_to: Tick,
    pub opening_fraction_alive: f64,
    pub closing_fraction_alive: f64,
}

impl ObservedSurvival {
    pub fn reference_at(self, forecast_origin: Tick) -> Result<ReferenceSurvival> {
        if self.observed_from >= self.observed_to || self.observed_to > forecast_origin {
            return Err(Error::Invalid(
                "survival observations must precede or end at forecast origin",
            ));
        }
        if !(0. ..=1.).contains(&self.opening_fraction_alive)
            || self.opening_fraction_alive == 0.
            || !(0. ..=self.opening_fraction_alive).contains(&self.closing_fraction_alive)
        {
            return Err(Error::Invalid(
                "survival observations require a nonempty, non-increasing risk set",
            ));
        }
        Ok(ReferenceSurvival {
            probability: self.closing_fraction_alive / self.opening_fraction_alive,
            reference_seconds: NonZeroU64::new(self.observed_to.0.abs_diff(self.observed_from.0))
                .expect("distinct census dates"),
        })
    }
}

fn survival_over(probability: f64, periods: f64) -> Result<f64> {
    if !(0.0..=1.0).contains(&probability) {
        return Err(Error::Invalid("cohort survival probability"));
    }
    Ok(probability.powf(periods))
}

#[derive(Debug, Copy, Clone, Serialize)]
pub struct Projection {
    pub interval_survival: f64,
    pub expected_survivors: f64,
    pub variance_survivors: f64,
}
impl Projection {
    /// Equal-duration exposures with a constant individual probability. No entrants or replacements.
    pub fn new(opening_count: u32, probability: f64, intervals: u32) -> Result<Self> {
        let p = survival_over(probability, f64::from(intervals))?;
        let expected = f64::from(opening_count) * p;
        Ok(Self {
            interval_survival: p,
            expected_survivors: expected,
            variance_survivors: expected * (1. - p),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_interval_recovers_its_end_stock_and_composes_over_time() -> Result<()> {
        let interval = ObservedSurvival {
            observed_from: Tick(-100),
            observed_to: Tick(100),
            opening_fraction_alive: 0.8,
            closing_fraction_alive: 0.6,
        };
        let rate = interval.reference_at(interval.observed_to)?;
        assert_eq!(
            interval.opening_fraction_alive * rate.over_seconds(200)?,
            interval.closing_fraction_alive
        );
        let split = rate.over_seconds(60)? * rate.over_seconds(140)?;
        assert!((split - rate.probability).abs() < f64::EPSILON);
        for closing in [0., interval.opening_fraction_alive] {
            let observed = ObservedSurvival {
                closing_fraction_alive: closing,
                ..interval
            };
            let measured = observed.reference_at(interval.observed_to)?;
            assert_eq!(measured.over_seconds(0)?, 1.);
            assert_eq!(
                measured.over_seconds(400)?,
                if closing == 0. { 0. } else { 1. }
            );
        }
        Ok(())
    }
    #[test]
    fn moments_cover_empty_large_and_certain_cohorts() -> Result<()> {
        let x = Projection::new(100, 0.5, 2)?;
        assert_eq!((x.expected_survivors, x.variance_survivors), (25., 18.75));
        assert_eq!(
            Projection::new(u32::MAX, 0., 0)?.expected_survivors,
            f64::from(u32::MAX)
        );
        assert_eq!(
            Projection::new(u32::MAX, 1., u32::MAX)?.variance_survivors,
            0.
        );
        assert_eq!(Projection::new(0, 0.75, 3)?.expected_survivors, 0.);
        assert!(Projection::new(10, f64::NAN, 3).is_err());
        Ok(())
    }
}
