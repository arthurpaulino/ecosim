//! Scenario-local species profiles. Keep source-scale observations in the archive.
use super::*;
#[path = "profile/trial.rs"]
mod trial;

pub const PROFILE_MODEL: &str = "seedling-leaf-endpoints";
pub const DIRECT_PROFILE_MODEL: &str = "direct-leaf-response";

/// Projected area of live foliage per unit dry mass with its carbon basis.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafStructure {
    pub projected_area_cm2_per_g_dry: f64,
    pub carbon_fraction_dry_mass: f64,
    pub area_source: String,
    pub carbon_source: String,
    pub study_support: String,
}

impl LeafStructure {
    fn m2_per_mol_c(&self) -> f64 {
        // Conventional molar mass in g C/mol, with 10,000 cm²/m².
        (self.projected_area_cm2_per_g_dry / 10_000.) * 12.011 / self.carbon_fraction_dry_mass
    }

    pub(super) fn validate(&self) -> Result<()> {
        if !positive(self.projected_area_cm2_per_g_dry)
            || !positive(self.carbon_fraction_dry_mass)
            || self.carbon_fraction_dry_mass > 1.
            || !positive(self.m2_per_mol_c())
            || [&self.area_source, &self.carbon_source, &self.study_support]
                .iter()
                .any(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid(
                "leaf structure unit conversion or provenance",
            ));
        }
        Ok(())
    }
}

/// The original coefficients and their scope stay available after a user trial.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectLeafProfile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<LeafStructure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photoinhibition: Option<Arc<photoinhibition::Parameters>>,
    pub id: u32,
    pub taxon: String,
    pub form: Form,
    pub source: String,
    pub study_support: String,
    pub basis: ParameterBasis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_data_sha256: Option<String>,
    pub response: LeafCurve,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hypothesis: Option<LeafHypothesis<LeafCurve>>,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterBasis {
    Fitted,
    Published,
    Assumed,
}

impl DirectLeafProfile {
    pub fn effective_response(&self) -> Result<LeafCurve> {
        if [&self.taxon, &self.source, &self.study_support]
            .iter()
            .any(|s| s.trim().is_empty())
            || self
                .source_data_sha256
                .as_deref()
                .is_some_and(|s| !is_digest(s))
        {
            return Err(Error::Invalid(
                "direct leaf coefficients need a taxon, source, support and valid optional digest",
            ));
        }
        self.response.evaluate(0.)?;
        if let Some(h) = &self.hypothesis {
            h.validate()?;
            if std::mem::discriminant(&h.trial.response) != std::mem::discriminant(&self.response) {
                return Err(Error::Invalid(
                    "leaf coefficient trial must preserve the curve family",
                ));
            }
            h.trial.response.evaluate(0.)?;
            return Ok(h.trial.response);
        }
        Ok(self.response)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Estimate {
    pub mean: f64,
    pub se: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafProfile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<LeafStructure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photoinhibition: Option<Arc<photoinhibition::Parameters>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hypothesis: Option<LeafHypothesis>,
    pub id: u32,
    pub model: String,
    pub taxon: String,
    pub taxon_uri: String,
    pub published_name: String,
    pub form: Form,
    pub source: String,
    pub study_support: String,
    pub sample_size: u32,
    pub quantum_yield_mol_mol: Estimate,
    pub dark_respiration_umol_m2_s: Estimate,
    pub saturation_ppfd_umol_m2_s: Estimate,
    pub net_at_saturation_umol_m2_s: Estimate,
    pub assumed_curvature: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafTrial<R = LeafResponse> {
    pub rationale: String,
    pub response: R,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafHypothesis<R = LeafResponse> {
    pub parent_manifest_sha256: String,
    pub trial: LeafTrial<R>,
}

fn is_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|v| v.is_ascii_hexdigit())
}

impl<R> LeafHypothesis<R> {
    fn validate(&self) -> Result<()> {
        if self.trial.rationale.trim().is_empty() || !is_digest(&self.parent_manifest_sha256) {
            return Err(Error::Invalid("leaf hypothesis rationale or lineage"));
        }
        Ok(())
    }
}

fn effective(
    base: LeafResponse,
    hypothesis: Option<&LeafHypothesis>,
    check_ppfd: f64,
) -> Result<LeafResponse> {
    let Some(h) = hypothesis else {
        return Ok(base);
    };
    h.validate()?;
    h.trial.response.evaluate(check_ppfd)?;
    Ok(h.trial.response)
}

impl LeafProfile {
    pub fn response(&self) -> Result<LeafResponse> {
        effective(
            self.source_response()?,
            self.hypothesis.as_ref(),
            self.saturation_ppfd_umol_m2_s.mean,
        )
    }
    pub fn source_response(&self) -> Result<LeafResponse> {
        if self.model != PROFILE_MODEL
            || self.sample_size < 2
            || [&self.taxon, &self.published_name, &self.study_support]
                .iter()
                .any(|s| s.trim().is_empty())
            || [&self.source, &self.taxon_uri]
                .iter()
                .any(|s| !s.starts_with("https://") || s.len() <= 8)
            || [
                &self.quantum_yield_mol_mol,
                &self.dark_respiration_umol_m2_s,
                &self.saturation_ppfd_umol_m2_s,
                &self.net_at_saturation_umol_m2_s,
            ]
            .iter()
            .any(|v| !v.mean.is_finite() || v.mean < 0. || !v.se.is_finite() || v.se < 0.)
        {
            return Err(Error::Invalid("leaf profile provenance or estimates"));
        }
        let phi = self.quantum_yield_mol_mol.mean;
        let respiration = self.dark_respiration_umol_m2_s.mean;
        let gross = self.net_at_saturation_umol_m2_s.mean + respiration;
        let input = phi * self.saturation_ppfd_umol_m2_s.mean;
        if !positive(gross) || !input.is_finite() || input <= gross {
            return Err(Error::Invalid("unattainable gross leaf endpoint"));
        }
        // Rearrange the same nonrectangular hyperbola used in LeafResponse::evaluate.
        let response = LeafResponse {
            quantum_yield_mol_co2_per_mol_photons: phi,
            gross_capacity_umol_co2_m2_s: gross
                * ((input - self.assumed_curvature * gross) / (input - gross)),
            dark_respiration_umol_co2_m2_s: respiration,
            curvature: self.assumed_curvature,
        };
        response.evaluate(self.saturation_ppfd_umol_m2_s.mean)?;
        Ok(response)
    }
}

impl Scenario {
    pub(super) fn resolve_leaf(
        &self,
        id: Option<u32>,
        form: Form,
    ) -> Result<(LeafCurve, Option<f64>)> {
        let (mut curve, structure) = self.base_leaf(id, form)?;
        if let Some(code) = &self.tree_capacity_region
            && form == Form::Tree
        {
            let row = crate::claim::region(code)?
                .ok_or(Error::Invalid("unknown tree capacity region"))?;
            let LeafCurve::Hyperbola(ref mut r) = curve else {
                return Err(Error::Invalid(
                    "inventory capacity needs hyperbolic leaf response",
                ));
            };
            r.gross_capacity_umol_co2_m2_s = row.capacity_umol_m2_s;
        }
        Ok((curve, structure))
    }
    fn base_leaf(&self, id: Option<u32>, form: Form) -> Result<(LeafCurve, Option<f64>)> {
        match id {
            None => Ok((self.leaf_response.into(), None)),
            Some(id) => {
                if let Ok(i) = self.leaf_profiles.binary_search_by_key(&id, |p| p.id) {
                    let p = &self.leaf_profiles[i];
                    if p.form == form {
                        return Ok((
                            p.response()?.into(),
                            p.structure.as_ref().map(LeafStructure::m2_per_mol_c),
                        ));
                    }
                } else if let Ok(i) = self
                    .direct_leaf_profiles
                    .binary_search_by_key(&id, |p| p.id)
                {
                    let p = &self.direct_leaf_profiles[i];
                    if p.form == form {
                        return Ok((
                            p.effective_response()?,
                            p.structure.as_ref().map(LeafStructure::m2_per_mol_c),
                        ));
                    }
                }
                Err(Error::Invalid("unknown or incompatible leaf profile"))
            }
        }
    }
}
