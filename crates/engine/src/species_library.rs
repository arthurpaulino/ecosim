//! Sourced species parameter library with explicit method, evidence tier, and uncertainty
//! ranges covering tropical (Mata Atlântica, Floresta Amazônica), Mediterranean, Bornean,
//! temperate urban, and North American forest guilds.
//!
//! **Epistemic honesty note:** Library parameters document published bounds, leaf light-response
//! endpoints, and life-history traits with explicit uncertainty and evidence tiers. They do
//! **not** set the pace of growth at a new site; growth forecasts remain uncalibrated without
//! local tree remeasurements or a fitted regional fertility rating.
use crate::{
    CellId, Error, Result, Tick,
    living::{
        AllometricRule, BIOMECHANICAL_GROWTH_MODEL, CROWN_PLASTICITY_MODEL, Form,
        NITROGEN_LIMITATION_MODEL, NitrogenFixer, PHYSIOLOGICAL_MORTALITY_MODEL, PHYSIOLOGY_MODEL,
        TWO_LEAF_CANOPY_MODEL,
    },
    random_word,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MODEL: &str = "species-library";
pub const BUNDLED_JSON: &str = include_str!("../../../data/species-library.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flagship {
    Courtyard,
    District,
    Landscape,
}

impl Flagship {
    pub fn parse(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "courtyard" => Ok(Self::Courtyard),
            "district" => Ok(Self::District),
            "landscape" => Ok(Self::Landscape),
            _ => Err(Error::Invalid(
                "unknown flagship (expected courtyard, district, or landscape)",
            )),
        }
    }
}

/// Strength of empirical backing behind a parameter entry.
/// Keeps measured quantities strictly separate from compilations and model placeholders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceTier {
    /// Directly measured in a primary empirical study with reported dispersion/sample size.
    MeasuredStudy,
    /// Range or central tendency compiled from published monographs, handbooks, or trait databases.
    PublishedCompilation,
    /// Algebraically derived from measured study endpoints under stated assumptions.
    DerivedFromEndpoints,
    /// Model closure or unmeasured default with no primary species-level measurement here.
    AssumedPlaceholder,
}

/// How the parameter value was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterMethod {
    GasExchangeLightCurve,
    FieldInventoryOrScan,
    PublishedMonographRange,
    TraitDatabaseCompilation,
    DerivedFromEndpoints,
    AssumedDefault,
}

/// Explicit uncertainty representation for a single parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Uncertainty {
    StandardError {
        se: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample_size: Option<u32>,
    },
    Range {
        low: f64,
        high: f64,
        basis: String,
    },
    AssumedRange {
        low: f64,
        high: f64,
        rationale: String,
    },
}

impl Uncertainty {
    pub fn validate(&self, value: f64) -> Result<()> {
        match self {
            Self::StandardError { se, sample_size } => {
                if !se.is_finite() || *se < 0.0 {
                    return Err(Error::Invalid(
                        "species parameter standard error must be finite and non-negative",
                    ));
                }
                if sample_size.is_some_and(|n| n == 0) {
                    return Err(Error::Invalid(
                        "species parameter sample_size must be positive when present",
                    ));
                }
            }
            Self::Range { low, high, basis } => {
                if !low.is_finite()
                    || !high.is_finite()
                    || *low > *high
                    || value < *low - 1e-12
                    || value > *high + 1e-12
                    || basis.trim().is_empty()
                {
                    return Err(Error::Invalid(
                        "species parameter range must be finite, ordered, enclose value, and state basis",
                    ));
                }
            }
            Self::AssumedRange {
                low,
                high,
                rationale,
            } => {
                if !low.is_finite()
                    || !high.is_finite()
                    || *low > *high
                    || value < *low - 1e-12
                    || value > *high + 1e-12
                    || rationale.trim().is_empty()
                {
                    return Err(Error::Invalid(
                        "species assumed range must be finite, ordered, enclose value, and state rationale",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Lower and upper sampling interval (`value ± 2*se` clipped at 0 for non-negative values,
    /// or `[low, high]` for range types).
    pub fn bounds(&self, value: f64) -> (f64, f64) {
        match self {
            Self::StandardError { se, .. } => {
                let lo = if value >= 0.0 {
                    (value - 2.0 * se).max(0.0)
                } else {
                    value - 2.0 * se
                };
                (lo, value + 2.0 * se)
            }
            Self::Range { low, high, .. } | Self::AssumedRange { low, high, .. } => (*low, *high),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UncertainParam {
    pub value: f64,
    pub units: String,
    pub uncertainty: Uncertainty,
    pub method: ParameterMethod,
    pub evidence_tier: EvidenceTier,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl UncertainParam {
    pub fn validate(&self) -> Result<()> {
        if !self.value.is_finite() {
            return Err(Error::Invalid("species parameter value must be finite"));
        }
        if self.units.trim().is_empty() || self.source.trim().is_empty() {
            return Err(Error::Invalid(
                "species parameter must state non-empty units and source",
            ));
        }
        self.uncertainty.validate(self.value)?;
        // Enforce honesty: an AssumedPlaceholder must not claim a measured method or standard error,
        // and an AssumedRange must be tagged AssumedPlaceholder or DerivedFromEndpoints.
        match (&self.evidence_tier, &self.uncertainty, &self.method) {
            (EvidenceTier::AssumedPlaceholder, Uncertainty::StandardError { .. }, _) => {
                return Err(Error::Invalid(
                    "assumed placeholder cannot claim a measured standard error",
                ));
            }
            (
                EvidenceTier::AssumedPlaceholder,
                _,
                ParameterMethod::GasExchangeLightCurve | ParameterMethod::FieldInventoryOrScan,
            ) => {
                return Err(Error::Invalid(
                    "assumed placeholder cannot claim a primary measurement method",
                ));
            }
            (EvidenceTier::MeasuredStudy, Uncertainty::AssumedRange { .. }, _) => {
                return Err(Error::Invalid(
                    "measured study parameter cannot use an assumed range",
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Default canopy phenology habit associated with a species template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhenologyHabit {
    Evergreen,
    TropicalRadiationFlush,
    ColdDeciduous,
    DroughtDeciduous,
    Annual,
}

/// Default biophysical growth and ecological trait template for a species.
///
/// Kept separate from `parameters` so model-preset defaults never inflate empirical
/// evidence counts in `SpeciesLibrary::evidence_summary()`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeciesBiologyTemplate {
    /// Representative wood density (g cm⁻³) used to scale `stem_wood_scale_mol_c` under
    /// `allometric-growth` (`2.2 * (rho / 0.50)` for trees).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood_density_g_cm3: Option<f64>,
    /// `allometric-growth` wood-mass scale at ~1 m stature (mol C).
    pub stem_wood_scale_mol_c: f64,
    /// `allometric-growth` biomechanical height-wood exponent (`W ∝ H^(1/β)`).
    pub biomechanical_height_exponent: f64,
    /// Optional air temperature (°C) below which frost triggers foliage/shoot dieback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frost_damage_c: Option<f64>,
    /// Optional lethal frost temperature (°C).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frost_kill_c: Option<f64>,
    /// Whether the species supports symbiotic atmospheric nitrogen fixation (e.g. Fabaceae).
    #[serde(default)]
    pub nitrogen_fixer: bool,
    /// Default canopy phenology habit.
    pub phenology_habit: PhenologyHabit,
    /// Explicit provenance clarifying literature values vs. guild defaults.
    pub provenance: String,
}

impl SpeciesBiologyTemplate {
    pub fn validate(&self) -> Result<()> {
        if !self.stem_wood_scale_mol_c.is_finite() || self.stem_wood_scale_mol_c <= 0.0 {
            return Err(Error::Invalid(
                "species biology template stem_wood_scale_mol_c must be positive",
            ));
        }
        if !self.biomechanical_height_exponent.is_finite()
            || !(0.10..=0.80).contains(&self.biomechanical_height_exponent)
        {
            return Err(Error::Invalid(
                "species biology template biomechanical_height_exponent out of range",
            ));
        }
        if let Some(rho) = self.wood_density_g_cm3
            && (!rho.is_finite() || !(0.05..=1.50).contains(&rho))
        {
            return Err(Error::Invalid(
                "species biology template wood_density_g_cm3 out of range",
            ));
        }
        if let Some(t) = self.frost_damage_c
            && !t.is_finite()
        {
            return Err(Error::Invalid(
                "species biology template frost_damage_c must be finite",
            ));
        }
        if let Some(t) = self.frost_kill_c
            && !t.is_finite()
        {
            return Err(Error::Invalid(
                "species biology template frost_kill_c must be finite",
            ));
        }
        if let (Some(dmg), Some(kill)) = (self.frost_damage_c, self.frost_kill_c)
            && kill > dmg
        {
            return Err(Error::Invalid(
                "species biology template frost_kill_c cannot exceed frost_damage_c",
            ));
        }
        if self.provenance.trim().is_empty() {
            return Err(Error::Invalid(
                "species biology template must state provenance",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeciesRecord {
    pub id: String,
    pub taxon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxon_uri: Option<String>,
    pub common_name: String,
    pub form: Form,
    pub flagships: Vec<Flagship>,
    pub growth_pace_status: String,
    pub parameters: BTreeMap<String, UncertainParam>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biology_template: Option<SpeciesBiologyTemplate>,
}

impl SpeciesRecord {
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(Error::Invalid(
                "species id must be non-empty lowercase ASCII slug",
            ));
        }
        if self.taxon.trim().is_empty()
            || self.common_name.trim().is_empty()
            || self.growth_pace_status.trim().is_empty()
            || self.flagships.is_empty()
            || self.parameters.is_empty()
        {
            return Err(Error::Invalid(
                "species record missing required metadata, flagships, or parameters",
            ));
        }
        for (name, param) in &self.parameters {
            if name.trim().is_empty() {
                return Err(Error::Invalid("empty species parameter name"));
            }
            param.validate()?;
        }
        if let Some(tpl) = &self.biology_template {
            tpl.validate()?;
        }
        Ok(())
    }

    /// Build a promoted `allometric-growth` rule from this species record's bounds and
    /// `biology_template` (scaling `stem_wood_scale_mol_c` by wood density when available).
    pub fn allometric_rule(&self) -> AllometricRule {
        let mut rule = AllometricRule::default_for_form(self.form);
        if let Some(h) = self
            .parameters
            .get("max_height_m")
            .or_else(|| self.parameters.get("surveyed_mean_height_m"))
        {
            rule.max_height_m = h.value;
        }
        if let Some(la) = self.parameters.get("max_leaf_area_m2") {
            rule.max_leaf_area_m2 = la.value;
        }
        if let Some(lt) = self.parameters.get("leaf_turnover_per_day") {
            rule.leaf_turnover_per_day = lt.value;
        }
        if let Some(tpl) = &self.biology_template {
            rule.stem_wood_scale_mol_c = tpl.stem_wood_scale_mol_c;
            rule.biomechanical_height_exponent = tpl.biomechanical_height_exponent;
        } else if let Some(rho) = self.parameters.get("wood_density_g_cm3") {
            rule.stem_wood_scale_mol_c = 2.2 * (rho.value / 0.50);
        }
        rule
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EvidenceSummary {
    pub species_count: usize,
    pub total_parameters: usize,
    pub measured_study: usize,
    pub published_compilation: usize,
    pub derived_from_endpoints: usize,
    pub assumed_placeholder: usize,
    pub flagship_counts: BTreeMap<Flagship, usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeciesLibrary {
    pub model: String,
    pub version: String,
    pub growth_pace_disclaimer: String,
    pub entries: Vec<SpeciesRecord>,
}

impl SpeciesLibrary {
    /// Load and validate the bundled species library (`data/species-library.json`).
    pub fn bundled() -> Result<Self> {
        Self::from_json(BUNDLED_JSON.as_bytes())
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let lib: Self = serde_json::from_slice(bytes)?;
        lib.validate()?;
        Ok(lib)
    }

    pub fn validate(&self) -> Result<()> {
        if self.model != MODEL {
            return Err(Error::Unsupported);
        }
        if self.version.trim().is_empty() || self.growth_pace_disclaimer.trim().is_empty() {
            return Err(Error::Invalid(
                "species library must state version and growth-pace disclaimer",
            ));
        }
        let mut ids = BTreeSet::new();
        let mut covered_flagships = BTreeSet::new();
        for entry in &self.entries {
            entry.validate()?;
            if !ids.insert(entry.id.as_str()) {
                return Err(Error::Invalid("duplicate species id in library"));
            }
            for &f in &entry.flagships {
                covered_flagships.insert(f);
            }
        }
        if !covered_flagships.contains(&Flagship::Courtyard)
            || !covered_flagships.contains(&Flagship::District)
            || !covered_flagships.contains(&Flagship::Landscape)
        {
            return Err(Error::Invalid(
                "species library must cover all three flagships",
            ));
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&SpeciesRecord> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn by_flagship(&self, flagship: Flagship) -> Vec<&SpeciesRecord> {
        self.entries
            .iter()
            .filter(|e| e.flagships.contains(&flagship))
            .collect()
    }

    pub fn evidence_summary(&self) -> EvidenceSummary {
        let mut measured_study = 0;
        let mut published_compilation = 0;
        let mut derived_from_endpoints = 0;
        let mut assumed_placeholder = 0;
        let mut flagship_counts: BTreeMap<Flagship, usize> = BTreeMap::new();
        for entry in &self.entries {
            for &f in &entry.flagships {
                *flagship_counts.entry(f).or_insert(0) += 1;
            }
            for param in entry.parameters.values() {
                match param.evidence_tier {
                    EvidenceTier::MeasuredStudy => measured_study += 1,
                    EvidenceTier::PublishedCompilation => published_compilation += 1,
                    EvidenceTier::DerivedFromEndpoints => derived_from_endpoints += 1,
                    EvidenceTier::AssumedPlaceholder => assumed_placeholder += 1,
                }
            }
        }
        EvidenceSummary {
            species_count: self.entries.len(),
            total_parameters: measured_study
                + published_compilation
                + derived_from_endpoints
                + assumed_placeholder,
            measured_study,
            published_compilation,
            derived_from_endpoints,
            assumed_placeholder,
            flagship_counts,
        }
    }

    /// Deterministically draw one parameter vector for `species_id` within each parameter's
    /// stated uncertainty interval using EcoSim's stateless domain-separated RNG.
    ///
    /// - `StandardError`: normal draw (Box–Muller) clamped to `value ± 2*se`, and to zero from below
    ///   if `value >= 0`. This is a clamp, not a truncated normal: a draw beyond a bound is set to
    ///   the bound, so the bounds carry point mass (about 4.6% of draws for the two-SE clamp).
    /// - `Range` / `AssumedRange`: uniform draw on `[low, high]`.
    pub fn sample_within_uncertainty(
        &self,
        seed: u64,
        species_id: &str,
    ) -> Result<BTreeMap<String, f64>> {
        let record = self
            .get(species_id)
            .ok_or(Error::Invalid("unknown species id"))?;
        let mut out = BTreeMap::new();
        for (idx, (name, param)) in record.parameters.iter().enumerate() {
            let domain = format!("{MODEL}/{species_id}/{name}");
            let u1 = word_to_unit(random_word(seed, &domain, CellId(idx as u32), Tick(0), 0));
            let drawn = match &param.uncertainty {
                Uncertainty::StandardError { se, .. } => {
                    if *se == 0.0 {
                        param.value
                    } else {
                        let u2 = word_to_unit(random_word(
                            seed,
                            &domain,
                            CellId(idx as u32),
                            Tick(0),
                            1,
                        ));
                        let z = ((-2.0 * u1.max(1e-15).ln()).sqrt()
                            * (2.0 * std::f64::consts::PI * u2).cos())
                        .clamp(-2.0, 2.0);
                        let (lo, hi) = param.uncertainty.bounds(param.value);
                        (param.value + z * se).clamp(lo, hi)
                    }
                }
                Uncertainty::Range { low, high, .. }
                | Uncertainty::AssumedRange { low, high, .. } => low + u1 * (high - low),
            };
            out.insert(name.clone(), drawn);
        }
        Ok(out)
    }

    /// Build the default biophysical module block (`two-leaf-canopy`,
    /// `water-energy-physiology`, `allometric-growth`, `physiological-mortality`,
    /// `crown-plasticity`, and optional `nitrogen-limitation`) for a scenario at
    /// `elevation_m`.
    pub fn biology_preset(
        elevation_m: f64,
        provenance_site: &str,
        include_nitrogen: bool,
        fixers: Vec<NitrogenFixer>,
        frost_bounds_c: Option<(f64, f64)>,
    ) -> Value {
        let mut mortality = json!({
            "model": PHYSIOLOGICAL_MORTALITY_MODEL,
            "provenance": format!(
                "Default physiological-mortality preset for {provenance_site} (carbon starvation & hydraulic stress)."
            ),
            "starvation_kill_days": 30.0,
            "hydraulic_kill_days": 45.0,
            "dieback_fraction": 0.35,
        });
        if let Some((damage_c, kill_c)) = frost_bounds_c {
            mortality["frost_damage_c"] = json!(damage_c);
            mortality["frost_kill_c"] = json!(kill_c);
        }
        let mut preset = json!({
            "canopy_model": TWO_LEAF_CANOPY_MODEL,
            "allometric_growth_model": BIOMECHANICAL_GROWTH_MODEL,
            "water_energy_physiology": {
                "model": PHYSIOLOGY_MODEL,
                "provenance": format!(
                    "Default coupled water-energy physiology parameters (`water-energy-physiology`, crates/engine/src/plant/physiology.rs) at the stated elevation of {provenance_site}."
                ),
                "elevation_m": elevation_m,
            },
            "physiological_mortality": mortality,
            "crown_plasticity": {
                "model": CROWN_PLASTICITY_MODEL,
                "provenance": format!(
                    "Default crown-plasticity preset for {provenance_site} (pruned regrowth, wall/neighbour shyness, shade slenderness)."
                ),
            },
        });
        if include_nitrogen {
            preset["nitrogen_limitation"] = json!({
                "model": NITROGEN_LIMITATION_MODEL,
                "provenance": format!(
                    "Default nitrogen-limitation preset for {provenance_site} (stoichiometric root N uptake & symbiotic fixation)."
                ),
                "fixers": fixers,
            });
        }
        preset
    }
}

fn word_to_unit(w: u64) -> f64 {
    // 53-bit uniform in [0, 1).
    ((w >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}
