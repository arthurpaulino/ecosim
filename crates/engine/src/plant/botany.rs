//! Potential instantaneous leaf gas exchange (`leaf-light-response`).
//!
//! Sources: Posada et al. (2009) p. 798 non-rectangular hyperbola; Potvin, Lechowicz & Tardif (1990)
//! exponential Mitscherlich curve (`curve.rs`).
//! Limits: instantaneous light response only (no photosynthetic induction lag after light transitions);
//! caller supplies all species coefficients explicitly.
pub mod curve;
pub mod pigment;
use crate::{Error, Result};
pub use curve::LeafCurve;
use serde::Deserialize;

pub const MODEL: &str = "leaf-light-response";

#[derive(Clone, Copy, Debug, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafResponse {
    pub quantum_yield_mol_co2_per_mol_photons: f64,
    pub gross_capacity_umol_co2_m2_s: f64,
    pub curvature: f64,
    pub dark_respiration_umol_co2_m2_s: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct LeafFlux {
    pub gross_umol_co2_m2_s: f64,
    pub respiration_umol_co2_m2_s: f64,
    pub net_umol_co2_m2_s: f64,
}

impl LeafResponse {
    /// Incident PPFD on the sampled leaf plane, in µmol photons m⁻² s⁻¹.
    pub fn evaluate(self, incident_ppfd: f64) -> Result<LeafFlux> {
        let phi = self.quantum_yield_mol_co2_per_mol_photons;
        let capacity = self.gross_capacity_umol_co2_m2_s;
        let respiration = self.dark_respiration_umol_co2_m2_s;
        if ![phi, capacity, respiration, incident_ppfd]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
            || capacity == 0.
            || !(0. < self.curvature && self.curvature <= 1.)
        {
            return Err(Error::Invalid("leaf light-response parameters or PPFD"));
        }
        let input = phi * incident_ppfd;
        if !input.is_finite() {
            return Err(Error::Invalid("light-response input overflow"));
        }
        // Rationalize the smaller root, normalizing by the larger flux.
        // The discriminant is a sum of nonnegative terms even at the sharp knee.
        let low = input.min(capacity);
        let ratio = low / input.max(capacity);
        let discriminant = (1. - ratio).powi(2) + 4. * (1. - self.curvature) * ratio;
        let gross = low / ((1. + ratio + discriminant.sqrt()) / 2.);
        Ok(LeafFlux {
            gross_umol_co2_m2_s: gross,
            respiration_umol_co2_m2_s: respiration,
            net_umol_co2_m2_s: gross - respiration,
        })
    }
}
