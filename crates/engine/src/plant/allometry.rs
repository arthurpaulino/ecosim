//! Aboveground oven-dry mass of an individual tropical tree at its census (`chave-2014-agb`).
//!
//! Sources: Chave et al. (2014) Eq. 4 (`0.0673 * (rho * D^2 * H)^0.976`), valid for `5 <= DBH <= 212 cm`;
//! cross-checked against Burt et al. (2021) destructive tropical harvests.
//! Limits: excludes palms, lianas, hollow/buttressed anomalies, and trees outside calibrated DBH range.
use crate::living::{Form, StemObservation};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MODEL: &str = "chave-2014-agb";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WoodDensity {
    pub basic_kg_m3: f64,
    pub source: String,
    pub support: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryAllometry {
    pub model: String,
    pub application_note: String,
    pub wood_density: BTreeMap<String, WoodDensity>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BiomassEstimate {
    Estimated { aboveground_dry_kg: f64 },
    UnsupportedForm,
    MissingMeasuredDimensions,
    MissingWoodDensity,
    DiameterOutsideCalibration,
    InvalidQuantity,
}

/// Chave et al. (2014), equation 4. Convert basic wood density to g/cm³ for the published fit.
pub fn aboveground_mass(dbh_cm: f64, height_m: f64, basic_kg_m3: f64) -> BiomassEstimate {
    if [dbh_cm, height_m, basic_kg_m3]
        .into_iter()
        .any(|x| !x.is_finite() || x <= 0.)
    {
        return BiomassEstimate::InvalidQuantity;
    }
    if !(5.0..=212.0).contains(&dbh_cm) {
        return BiomassEstimate::DiameterOutsideCalibration;
    }
    let mass = 0.0673 * ((basic_kg_m3 / 1000.) * dbh_cm.powi(2) * height_m).powf(0.976);
    if mass.is_finite() && mass > 0. {
        BiomassEstimate::Estimated {
            aboveground_dry_kg: mass,
        }
    } else {
        BiomassEstimate::InvalidQuantity
    }
}

impl InventoryAllometry {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.model != MODEL {
            return Err(Error::Unsupported);
        }
        if self.application_note.trim().is_empty()
            || self.wood_density.is_empty()
            || self.wood_density.iter().any(|(taxon, density)| {
                taxon.trim().is_empty()
                    || !density.basic_kg_m3.is_finite()
                    || density.basic_kg_m3 <= 0.
                    || density.source.trim().is_empty()
                    || density.support.trim().is_empty()
            })
        {
            return Err(Error::Invalid(
                "an inventory wood density needs positive basic kg/m³, taxon, source and measurement support",
            ));
        }
        Ok(())
    }

    pub(crate) fn estimate(&self, stem: &StemObservation, form: Form) -> BiomassEstimate {
        if form != Form::Tree {
            return BiomassEstimate::UnsupportedForm;
        }
        let (Some(d), Some(h)) = (stem.dbh_cm, stem.height_m) else {
            return BiomassEstimate::MissingMeasuredDimensions;
        };
        let Some(density) = self.wood_density.get(&stem.taxon) else {
            return BiomassEstimate::MissingWoodDensity;
        };
        aboveground_mass(d, h, density.basic_kg_m3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diameter_domain_is_closed_and_mass_is_finite() {
        for d in [5., 212.] {
            assert!(matches!(
                aboveground_mass(d, 16., 500.),
                BiomassEstimate::Estimated { .. }
            ));
        }
        for d in [4.999, 212.001] {
            assert_eq!(
                aboveground_mass(d, 16., 500.),
                BiomassEstimate::DiameterOutsideCalibration
            );
        }
        for (d, h, rho) in [
            (f64::NAN, 5., 400.),
            (5., 0., 400.),
            (5., 15., f64::INFINITY),
            (212., f64::MAX, f64::MAX),
        ] {
            assert_eq!(
                aboveground_mass(d, h, rho),
                BiomassEstimate::InvalidQuantity
            );
        }
    }
}
