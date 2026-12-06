//! First-order PSII photoinactivation and repair for a representative leaf (`leaf-psii-activity`).
//!
//! Kinetic formulation follows Yi et al. (2022, `doi:10.1111/nph.18165`); palm transfer comparison
//! references Lavinsky et al. (2014, `doi:10.1007/s11099-014-0038-5`).
//!
//! **Limits:** Holds declared repair knots constant during prolonged illumination (omitting repair
//! decline under sustained bright light) and reports functional PSII fraction without directly
//! attenuating carbon assimilation.
use super::*;

pub const MODEL: &str = "leaf-psii-activity";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepairRate {
    pub ppfd_umol_m2_s: f64,
    pub repair_per_hour: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    pub model: String,
    pub source: String,
    pub acclimation_and_stage: String,
    pub initial_functional_fraction: f64,
    /// Inactivation per incident mol of photons per square metre.
    pub inactivation_m2_per_mol_photons: f64,
    pub repair_curve: Vec<RepairRate>,
}

impl Parameters {
    pub(super) fn validate(&self) -> Result<()> {
        if self.model != MODEL
            || self.source.trim().is_empty()
            || self.acclimation_and_stage.trim().is_empty()
            || !(0.0..=1.0).contains(&self.initial_functional_fraction)
            || !self.inactivation_m2_per_mol_photons.is_finite()
            || self.inactivation_m2_per_mol_photons < 0.
            || !(2..=64).contains(&self.repair_curve.len())
            || self.repair_curve[0].ppfd_umol_m2_s != 0.
            || self.repair_curve.iter().any(|r| {
                !r.ppfd_umol_m2_s.is_finite()
                    || !r.repair_per_hour.is_finite()
                    || r.repair_per_hour < 0.
            })
            || self
                .repair_curve
                .windows(2)
                .any(|w| w[1].ppfd_umol_m2_s <= w[0].ppfd_umol_m2_s)
        {
            return Err(Error::Invalid(
                "PSII profile needs provenance, bounded opening activity and ordered repair rates starting in darkness",
            ));
        }
        Ok(())
    }

    fn repair(&self, ppfd: f64) -> f64 {
        let i = self
            .repair_curve
            .partition_point(|p| p.ppfd_umol_m2_s < ppfd);
        let Some(b) = self.repair_curve.get(i) else {
            return self.repair_curve[i - 1].repair_per_hour;
        };
        if i == 0 {
            return b.repair_per_hour;
        }
        let a = &self.repair_curve[i - 1];
        let w = (ppfd - a.ppfd_umol_m2_s) / (b.ppfd_umol_m2_s - a.ppfd_umol_m2_s);
        (1. - w) * a.repair_per_hour + w * b.repair_per_hour
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Activity {
    #[serde(skip)]
    parameters: Arc<Parameters>,
    pub functional_fraction: Option<f64>,
    pub photon_dose_mol_m2: f64,
    pub seconds_above_repair_curve: u64,
}

impl Activity {
    pub(super) fn new(parameters: &Arc<Parameters>) -> Box<Self> {
        Box::new(Self {
            parameters: Arc::clone(parameters),
            functional_fraction: None,
            photon_dose_mol_m2: 0.,
            seconds_above_repair_curve: 0,
        })
    }
    pub(super) fn foliage(&mut self, has_leaves: bool) {
        if !has_leaves {
            self.functional_fraction = None;
            self.photon_dose_mol_m2 = 0.;
            self.seconds_above_repair_curve = 0;
        } else if self.functional_fraction.is_none() {
            self.functional_fraction = Some(self.parameters.initial_functional_fraction);
        }
    }
    pub(super) fn expose(&mut self, ppfd: f64, seconds: i64) -> Result<()> {
        let Some(active) = self.functional_fraction.as_mut() else {
            return Ok(());
        };
        let flux = ppfd * 1e-6;
        let damage = flux * self.parameters.inactivation_m2_per_mol_photons;
        let repair = self.parameters.repair(ppfd) / 3600.;
        let turnover = damage + repair;
        let dose = self.photon_dose_mol_m2 + flux * seconds as f64;
        if !turnover.is_finite() || !dose.is_finite() {
            return Err(Error::Invalid("PSII dose or rate overflow"));
        }
        if turnover > 0. {
            // Exact solution of df/dt = repair * (1-f) - damage * f for held rates.
            let w = -(-turnover * seconds as f64).exp_m1();
            *active = (1. - w) * *active + w * (repair / turnover);
        }
        self.photon_dose_mol_m2 = dose;
        if ppfd
            > self
                .parameters
                .repair_curve
                .last()
                .expect("validated repair curve")
                .ppfd_umol_m2_s
        {
            self.seconds_above_repair_curve += seconds as u64;
        }
        Ok(())
    }
}

impl Scenario {
    pub(super) fn psii_parameters(&self, id: Option<u32>) -> Option<&Arc<Parameters>> {
        let id = id?;
        if let Ok(i) = self.leaf_profiles.binary_search_by_key(&id, |p| p.id) {
            self.leaf_profiles[i].photoinhibition.as_ref()
        } else {
            let i = self
                .direct_leaf_profiles
                .binary_search_by_key(&id, |p| p.id)
                .ok()?;
            self.direct_leaf_profiles[i].photoinhibition.as_ref()
        }
    }
}
