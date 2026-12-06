//! NOAA fractional-year solar geometry (`noaa-fractional-year`).
//!
//! Sources: NOAA Global Monitoring Laboratory (*General Solar Position Calculations*, pp. 1–2);
//! verified against Reda & Andreas (2004) SPA reference coordinates.
//! Limits: analytical fractional-year approximation (~0.5° solar position accuracy); omits
//! atmospheric refraction outside standard sunrise/sunset zenith (90.833°).
use crate::{Error, Result, Tick};
use chrono::{DateTime, Datelike, Timelike};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

pub const MODEL: &str = "noaa-fractional-year";
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
}

/// Unit direction from the observer toward the geometric centre of the sun.
#[derive(Debug, Clone, Copy)]
pub struct Sun {
    pub east: f64,
    pub north: f64,
    pub up: f64,
    pub geometric_daylight_hours: f64,
}

/// Solar-centre threshold for an unobstructed horizon, with daily declination
/// held fixed. Standard sunrise/sunset uses NOAA's nominal disk/refraction allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DaylightConvention {
    GeometricCenter,
    StandardSunriseSunset,
}

impl DaylightConvention {
    fn hours(self, latitude: f64, declination: f64) -> f64 {
        let (sl, cl) = latitude.sin_cos();
        let (sd, cd) = declination.sin_cos();
        let horizon = match self {
            Self::GeometricCenter => 0.,
            Self::StandardSunriseSunset => (-0.833_f64).to_radians().sin(),
        };
        let angle = ((horizon - sl * sd) / (cl * cd)).clamp(-1., 1.).acos();
        48. * angle / TAU
    }
}

impl Site {
    fn terms(self, time: Tick) -> Result<(f64, f64, f64)> {
        if !(-90.0..=90.0).contains(&self.latitude_deg)
            || !(-180.0..=180.0).contains(&self.longitude_deg)
        {
            return Err(Error::Invalid("geographic coordinates"));
        }
        let utc = DateTime::from_timestamp(time.0, 0).ok_or(Error::Invalid("UTC timestamp"))?;
        let minutes = f64::from(utc.num_seconds_from_midnight()) / 60.;
        let days = if utc.date_naive().leap_year() {
            366.
        } else {
            365.
        };
        let gamma = TAU / days * (f64::from(utc.ordinal0()) + minutes / 1440. - 0.5);
        let (s1, c1) = gamma.sin_cos();
        let (s2, c2) = (2. * gamma).sin_cos();
        let (s3, c3) = (3. * gamma).sin_cos();
        let offset_min =
            229.18 * (0.000075 + 0.001868 * c1 - 0.032077 * s1 - 0.014615 * c2 - 0.040849 * s2);
        let decl = 0.006918 - 0.399912 * c1 + 0.070257 * s1 - 0.006758 * c2 + 0.000907 * s2
            - 0.002697 * c3
            + 0.00148 * s3;
        Ok((minutes, offset_min, decl))
    }
    pub fn daylight_hours(self, time: Tick, convention: DaylightConvention) -> Result<f64> {
        let (_, _, declination) = self.terms(time)?;
        Ok(convention.hours(self.latitude_deg.to_radians(), declination))
    }
    pub fn sun(self, time: Tick) -> Result<Sun> {
        let (minutes, offset_min, decl) = self.terms(time)?;
        let hour_angle = ((minutes + offset_min) / 4. + self.longitude_deg - 180.).to_radians();
        let (sh, ch) = hour_angle.sin_cos();
        let (sl, cl) = self.latitude_deg.to_radians().sin_cos();
        let (sd, cd) = decl.sin_cos();
        Ok(Sun {
            east: -cd * sh,
            north: cl * sd - sl * cd * ch,
            up: sl * sd + cl * cd * ch,
            geometric_daylight_hours: DaylightConvention::GeometricCenter
                .hours(self.latitude_deg.to_radians(), decl),
        })
    }
}
