//! Interval-average near-surface air vapour pressure diagnostics (`fao56-air-vapour-pressure`).
//!
//! Sources: FAO-56 Ch. 3 Eqs. 10–11 (Allen et al. 1998), verified against tabulated 15 °C and 24.5 °C examples.
//! Limits: liquid-water saturation only (no ice/frost curve, dew, or supersaturation); nonlinear
//! hourly-mean approximation; leaves missing interval air data absent rather than imputing.
pub mod reference_et;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

pub const AIR_MODEL: &str = "fao56-air-vapour-pressure";

/// Air temperature (kelvin) and relative humidity (fraction over liquid water)
/// on the same spatial and temporal support.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Air {
    pub dry_bulb_k: f64,
    pub relative_humidity: f64,
}

/// Independently available interval means. Pressure diagnostics require a complete pair.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AirObservation {
    #[serde(
        default,
        deserialize_with = "reading",
        skip_serializing_if = "Option::is_none"
    )]
    pub dry_bulb_k: Option<f64>,
    #[serde(
        default,
        deserialize_with = "reading",
        skip_serializing_if = "Option::is_none"
    )]
    pub relative_humidity: Option<f64>,
}

fn reading<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<f64>, D::Error> {
    f64::deserialize(d).map(Some)
}

impl AirObservation {
    pub fn paired(self) -> Option<Air> {
        Some(Air {
            dry_bulb_k: self.dry_bulb_k?,
            relative_humidity: self.relative_humidity?,
        })
    }
    pub fn validate(self) -> Result<()> {
        if self.dry_bulb_k.is_none() && self.relative_humidity.is_none()
            || self.dry_bulb_k.is_some_and(|k| !k.is_finite() || k <= 0.)
            || self
                .relative_humidity
                .is_some_and(|rh| !(0. ..=1.).contains(&rh))
        {
            return Err(Error::Invalid("empty or invalid air observation"));
        }
        if let Some(pair) = self.paired() {
            pair.pressures()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct VapourPressure {
    pub saturation_pa: f64,
    pub actual_pa: f64,
    pub deficit_pa: f64,
}

impl Air {
    pub fn pressures(self) -> Result<VapourPressure> {
        let t = self.dry_bulb_k - 273.15;
        if !t.is_finite() || t <= -237.3 || !(0. ..=1.).contains(&self.relative_humidity) {
            return Err(Error::Invalid(
                "air temperature or relative humidity outside model domain",
            ));
        }
        let saturation_pa = 610.8 * (17.27 * (t / (t + 237.3))).exp();
        if !saturation_pa.is_finite() || saturation_pa <= 0. {
            return Err(Error::Invalid(
                "saturation vapour pressure outside numeric range",
            ));
        }
        Ok(VapourPressure {
            saturation_pa,
            actual_pa: self.relative_humidity * saturation_pa,
            deficit_pa: (1. - self.relative_humidity) * saturation_pa,
        })
    }
}

/// Origin of the weather projection and the variables completed by a scenario.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForcingSource {
    pub provider: String,
    pub station: String,
    pub source_url: String,
    pub projection_sha256: String,
    pub interval_support: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station_import: Option<StationImport>,
    pub measured_variables: Vec<String>,
    pub assumed_variables: Vec<String>,
}

/// Input bytes and station position for an explicit station-to-plot weather import.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StationImport {
    pub station_site: crate::solar::Site,
    pub station_file_sha256: String,
    pub base_scenario_sha256: String,
}

impl ForcingSource {
    pub(crate) fn validate(&self) -> Result<()> {
        let mut variables = std::collections::BTreeSet::new();
        let valid = self
            .measured_variables
            .iter()
            .chain(&self.assumed_variables)
            .all(|s| !s.trim().is_empty() && variables.insert(s));
        let digest = |s: &str| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit());
        if let Some(import) = &self.station_import
            && (!digest(&import.station_file_sha256)
                || !digest(&import.base_scenario_sha256)
                || !(-90.0..=90.0).contains(&import.station_site.latitude_deg)
                || !(-180.0..=180.0).contains(&import.station_site.longitude_deg))
        {
            return Err(Error::Invalid("station input provenance or coordinates"));
        }
        if !valid
            || variables.is_empty()
            || !digest(&self.projection_sha256)
            || [
                &self.provider,
                &self.station,
                &self.source_url,
                &self.interval_support,
            ]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid("incomplete or ambiguous forcing provenance"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fao56_worked_example_and_humidity_endpoints() -> Result<()> {
        for (t, kpa) in [(15., 1.705), (24.5, 3.075)] {
            for rh in [0., 0.7, 1.] {
                let p = Air {
                    dry_bulb_k: 273.15 + t,
                    relative_humidity: rh,
                }
                .pressures()?;
                assert!((p.saturation_pa - kpa * 1000.).abs() < 0.5);
                assert!((p.actual_pa + p.deficit_pa - p.saturation_pa).abs() < 1e-12);
                assert_eq!(p.deficit_pa, (1. - rh) * p.saturation_pa);
            }
        }
        for (k, rh) in [(0., 0.5), (290., 1.01), (f64::NAN, 0.5), (290., -0.1)] {
            assert!(
                Air {
                    dry_bulb_k: k,
                    relative_humidity: rh
                }
                .pressures()
                .is_err()
            );
        }
        Ok(())
    }
}
