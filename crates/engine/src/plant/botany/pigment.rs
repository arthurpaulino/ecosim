//! Experimental endpoint contrast for shade-acclimated juvenile Euterpe edulis.
//! Concentrations are micrograms of extracted pigment per milligram of fresh leaf.
use crate::{Error, Result};
use serde::Serialize;

pub const MODEL: &str = "euterpe-shade-transfer-pigment";
pub const SOURCE: &str = "https://doi.org/10.1590/S0100-84042001000200007";
pub const RESPONSE_DAYS: i64 = 110;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PigmentContrast {
    pub chlorophyll_a_change_ug_per_mg_fresh: f64,
    pub chlorophyll_b_change_ug_per_mg_fresh: f64,
}

/// Difference from a parallel group retained at 4% sunlight after 107 days at 4%.
/// A physical exposure outside the studied transfer range yields no estimate.
pub fn euterpe_transfer(relative_light: f64) -> Result<Option<PigmentContrast>> {
    if !(0.0..=1.0).contains(&relative_light) {
        return Err(Error::Invalid(
            "relative photon exposure must be a finite fraction",
        ));
    }
    if !(0.04..=0.30).contains(&relative_light) {
        return Ok(None);
    }
    // Nakazono et al., Table 3. Interpolate differences within each experiment.
    // Average 2% and 6% to estimate the constant-screen reference at 4%.
    // Keep the two assays' *different* absolute concentrations at 20% separate.
    let change = |[two, six, twenty]: [f64; 3], [bright_twenty, thirty]: [f64; 2]| {
        let reference = (two + six) / 2.;
        if relative_light <= 0.06 {
            (relative_light - 0.04) / (0.06 - 0.04) * (six - reference)
        } else {
            let first = (relative_light.min(0.20) - 0.06) / (0.20 - 0.06) * (twenty - six);
            let second = (relative_light - 0.20).max(0.) / (0.30 - 0.20) * (thirty - bright_twenty);
            six - reference + first + second
        }
    };
    Ok(Some(PigmentContrast {
        chlorophyll_a_change_ug_per_mg_fresh: change([1.88, 1.79, 1.49], [1.25, 1.25]),
        chlorophyll_b_change_ug_per_mg_fresh: change([3.02, 2.81, 2.21], [1.52, 1.49]),
    }))
}
