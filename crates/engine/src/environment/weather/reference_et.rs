//! FAO-56 daily temperature-based grass reference demand (equations 20–25, 52).
use crate::{Error, Result};
use chrono::{Datelike, NaiveDate};
use std::f64::consts::{PI, TAU};

pub const MODEL: &str = "fao56-hargreaves-daily";

pub fn extraterrestrial_mj_m2_day(latitude_deg: f64, date: NaiveDate) -> Result<f64> {
    if !(-90. ..=90.).contains(&latitude_deg) {
        return Err(Error::Invalid("latitude for daily radiation"));
    }
    let phi = latitude_deg.to_radians();
    let phase = TAU * f64::from(date.ordinal()) / 365.;
    let distance = 1. + 0.033 * phase.cos();
    let dec = 0.409 * (phase - 1.39).sin();
    let sunset = (-phi.tan() * dec.tan()).clamp(-1., 1.).acos();
    let integral = sunset * phi.sin() * dec.sin() + phi.cos() * dec.cos() * sunset.sin();
    Ok((1440. / PI) * 0.0820 * distance * integral.max(0.))
}

pub fn daily_mm(latitude_deg: f64, date: NaiveDate, min_c: f64, max_c: f64) -> Result<f64> {
    let mean = 0.5 * min_c + 0.5 * max_c;
    if !min_c.is_finite() || !max_c.is_finite() || min_c < -273.15 || max_c < min_c || mean < -17.8
    {
        return Err(Error::Invalid(
            "temperature outside daily reference ET domain",
        ));
    }
    let ra = extraterrestrial_mj_m2_day(latitude_deg, date)?;
    let mm = 0.0023 * (mean + 17.8) * (max_c - min_c).sqrt() * (0.408 * ra);
    if !mm.is_finite() {
        return Err(Error::Invalid("daily reference ET overflow"));
    }
    Ok(mm)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_examples_and_invalid_extrema() -> Result<()> {
        let sept = NaiveDate::from_yo_opt(2025, 246).unwrap();
        assert!((extraterrestrial_mj_m2_day(-20., sept)? - 32.2).abs() < 0.05);
        let july = NaiveDate::from_yo_opt(2025, 196).unwrap();
        assert!((daily_mm(45. + 43. / 60., july, 14.8, 26.6)? - 5.0).abs() < 0.05);
        assert_eq!(daily_mm(-90., july, 0., 10.)?, 0.);
        assert_eq!(daily_mm(45., july, 10., 10.)?, 0.);
        for (lat, low, high) in [
            (91., 10., 20.),
            (45., 20., 10.),
            (45., f64::NAN, 10.),
            (45., -40., -30.),
        ] {
            assert!(daily_mm(lat, july, low, high).is_err());
        }
        Ok(())
    }
}
