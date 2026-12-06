//! Empirical evaluation tools: baseline forecasters and out-of-sample model comparison metrics.
pub mod baselines;
pub mod comparison;

pub use crate::living::{BaselineForecast, BaselineForecastRow};
