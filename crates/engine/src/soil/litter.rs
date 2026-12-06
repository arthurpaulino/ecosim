//! First-order disappearance of shed leaf litter (`leaf-litter-decay`).
//!
//! Sources: Ferreira et al. (2014) secondary Atlantic Forest litter decay coefficient.
//! Limits: single-substrate exponential mass disappearance without explicit microbial respiration
//! partitioning unless coupled with `active-topsoil-turnover`.
use super::*;

pub const LITTER_MODEL: &str = "leaf-litter-decay";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeafDecay {
    model: String,
    provenance: String,
    per_day: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct LeafLitter {
    pub remaining_mol_c: f64,
    pub unresolved_mol_c: f64,
}

impl LeafDecay {
    pub(super) fn validate(&self) -> Result<()> {
        if self.model != LITTER_MODEL
            || self.provenance.trim().is_empty()
            || !self.per_day.is_finite()
            || self.per_day < 0.
        {
            return Err(Error::Invalid(
                "litter decay coefficient, model or provenance",
            ));
        }
        Ok(())
    }

    /// Empirical observation operator, independent of the field or stock's units.
    pub fn remaining_fraction(&self, elapsed_seconds: i64) -> Result<f64> {
        self.validate()?;
        if elapsed_seconds < 0 {
            return Err(Error::Invalid("negative litter exposure"));
        }
        Ok((-self.per_day * (elapsed_seconds as f64 / 86400.)).exp())
    }

    pub(super) fn advance(&self, nitrogen: &mut Option<Nitrogen>, seconds: i64) -> Result<()> {
        let Some(n) = nitrogen else {
            return Ok(());
        };
        let remaining = self.remaining_fraction(seconds)?;
        for leaf in n
            .surface
            .values_mut()
            .filter_map(|p| p.leaf_litter.as_mut())
        {
            let old = leaf.remaining_mol_c;
            leaf.remaining_mol_c *= remaining;
            leaf.unresolved_mol_c += old - leaf.remaining_mol_c;
        }
        Ok(())
    }
}

impl process::Process for LeafDecay {
    fn id(&self) -> &'static str {
        LITTER_MODEL
    }

    fn phase(&self) -> process::ProcessPhase {
        process::ProcessPhase::BiogeochemistryAndLandscape
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> process::ProcessClock {
        process::ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [process::StateField] {
        &[process::StateField::SurfacePools]
    }

    fn declares_state(&self) -> &'static [process::StateField] {
        &[process::StateField::SurfacePools]
    }

    fn conserves(&self) -> &'static [process::ConservedQuantity] {
        &[
            process::ConservedQuantity::Carbon,
            process::ConservedQuantity::Nitrogen,
        ]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(LITTER_MODEL, checksum(include_bytes!("litter.rs")))])
    }

    fn step(&self, ctx: &mut process::ProcessContext<'_>, state: &mut State) -> Result<()> {
        self.advance(&mut state.nitrogen, ctx.window().elapsed_seconds)
    }
}

impl SurfacePools {
    /// All carbon retained on this support, including litter with unresolved physical fate.
    pub fn stored_carbon_mol(&self) -> f64 {
        self.residue_mol_c
            + self.active_topsoil.as_ref().map_or(0., |p| p.active_mol_c)
            + self
                .dead_tissues
                .as_ref()
                .map_or(0., |d| d.wood_mol_c + d.roots_mol_c)
            + self
                .leaf_litter
                .as_ref()
                .map_or(0., |l| l.remaining_mol_c + l.unresolved_mol_c)
    }
}
