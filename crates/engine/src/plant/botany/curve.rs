//! Source-specific instantaneous leaf light-response curves (`exponential-leaf-light`).
//!
//! Untagged records use the non-rectangular hyperbola (`plant/botany.rs`). Exponential curves
//! follow Lavinsky et al. (2014, `doi:10.1007/s11099-014-0038-5`, p. 353 & Table 2) for irrigated
//! juvenile *Euterpe edulis* leaflets fitted over 0–600 µmol photons m⁻² s⁻¹.
//!
//! **Limits:** Steady-state chamber curve; omits induction, photoinhibition, and acclimation timescales.
use super::{LeafFlux, LeafResponse};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

pub const MODEL: &str = "exponential-leaf-light";

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LeafCurve {
    Hyperbola(LeafResponse),
    Exponential(Exponential),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "model", deny_unknown_fields)]
pub enum Exponential {
    #[serde(rename = "exponential-leaf-light")]
    Saturating {
        quantum_yield_mol_co2_per_mol_photons: f64,
        gross_capacity_umol_co2_m2_s: f64,
        dark_respiration_umol_co2_m2_s: f64,
    },
}

impl From<LeafResponse> for LeafCurve {
    fn from(value: LeafResponse) -> Self {
        Self::Hyperbola(value)
    }
}

impl LeafCurve {
    pub fn evaluate(self, incident_ppfd: f64) -> Result<LeafFlux> {
        let (phi, capacity, respiration) = match self {
            Self::Hyperbola(curve) => return curve.evaluate(incident_ppfd),
            Self::Exponential(Exponential::Saturating {
                quantum_yield_mol_co2_per_mol_photons: phi,
                gross_capacity_umol_co2_m2_s: capacity,
                dark_respiration_umol_co2_m2_s: respiration,
            }) => (phi, capacity, respiration),
        };
        if ![phi, capacity, respiration, incident_ppfd]
            .iter()
            .all(|n| n.is_finite() && *n >= 0.)
            || capacity == 0.
        {
            return Err(Error::Invalid("exponential leaf parameters or PPFD"));
        }
        let input = phi * incident_ppfd;
        if !input.is_finite() {
            return Err(Error::Invalid("light-response input overflow"));
        }
        let gross = -capacity * (-input / capacity).exp_m1();
        Ok(LeafFlux {
            gross_umol_co2_m2_s: gross,
            respiration_umol_co2_m2_s: respiration,
            net_umol_co2_m2_s: gross - respiration,
        })
    }

    pub fn dark_respiration(self) -> f64 {
        match self {
            Self::Hyperbola(curve) => curve.dark_respiration_umol_co2_m2_s,
            Self::Exponential(Exponential::Saturating {
                dark_respiration_umol_co2_m2_s,
                ..
            }) => dark_respiration_umol_co2_m2_s,
        }
    }
}
