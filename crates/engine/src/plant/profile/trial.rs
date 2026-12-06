//! Construct and compare experimental responses on a fixed site and event history.
use super::*;

impl Run {
    fn leaf_trial_bytes(&self, id: u32, trial: &LeafTrial<impl Serialize>) -> Result<Vec<u8>> {
        let mut doc: serde_json::Value = serde_json::from_str(&self.world.source)?;
        let collection = if self
            .direct_leaf_profiles()
            .binary_search_by_key(&id, |p| p.id)
            .is_ok()
        {
            "direct_leaf_profiles"
        } else {
            "leaf_profiles"
        };
        let record = doc[collection]
            .as_array_mut()
            .and_then(|rows| {
                rows.iter_mut()
                    .find(|p| p["id"].as_u64() == Some(u64::from(id)))
            })
            .ok_or(Error::Invalid("unknown leaf profile for trial"))?;
        record["hypothesis"] = serde_json::json!({
            "parent_manifest_sha256": self.manifest_hash()?,
            "trial": trial,
        });
        doc["events"] = serde_json::to_value(self.events())?;
        let mut bytes = serde_json::to_vec(&doc)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Export a new experimental scenario starting at the original epoch with
    /// this branch's complete schedule. Source-scale observations stay intact.
    pub fn save_leaf_trial(
        &self,
        path: &std::path::Path,
        id: u32,
        trial: LeafTrial<impl Serialize>,
    ) -> Result<()> {
        use std::io::Write;
        let bytes = self.leaf_trial_bytes(id, &trial)?;
        Run::from_json_with_budget(&bytes, self.replay_budget(), || false)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }

    /// Compare the current branch and exactly the scenario that the editor would export.
    /// Trait changes take effect at the origin. Both observations end at the requested boundary.
    pub fn compare_leaf_trial(
        &self,
        id: u32,
        trial: &LeafTrial<impl Serialize>,
        at: Tick,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<serde_json::Value> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let (taxon, source, support, response) =
            if let Some(p) = self.leaf_profiles().iter().find(|p| p.id == id) {
                (&p.taxon, &p.source, &p.study_support, p.response()?.into())
            } else if let Some(p) = self.direct_leaf_profiles().iter().find(|p| p.id == id) {
                (
                    &p.taxon,
                    &p.source,
                    &p.study_support,
                    p.effective_response()?,
                )
            } else {
                return Err(Error::Invalid("unknown leaf profile for trial"));
            };
        let bytes = self.leaf_trial_bytes(id, trial)?;
        let mut experiment =
            Run::from_json_with_budget(&bytes, self.replay_budget(), &mut cancelled)?;
        let mut parent = self.clone();
        let a = parent.seek_interruptible(at, &mut cancelled)?;
        let b = experiment.seek_interruptible(at, &mut cancelled)?;
        let pair = |reference: f64, trial: f64| {
            serde_json::json!({
                "parent":reference, "trial":trial, "difference":trial-reference
            })
        };
        let stock = |s: &State| {
            s.plants
                .iter()
                .filter(|p| p.leaf_profile == Some(id))
                .map(|p| p.structural_mol_c + p.reserve_mol_c)
                .sum::<f64>()
        };
        let stems = |s: &State| {
            s.plants
                .iter()
                .filter(|p| p.leaf_profile == Some(id))
                .map(|p| u64::from(p.stems()))
                .sum::<u64>()
        };
        let measures = serde_json::json!({
            "profile_living_carbon_mol_c": pair(stock(a), stock(b)),
            "plot_stored_carbon_mol_c": pair(a.stored_carbon_mol(), b.stored_carbon_mol()),
            "plot_assimilation_mol_c": pair(a.budget.assimilation_mol_c, b.budget.assimilation_mol_c),
            "plot_respiration_mol_c": pair(a.budget.respiration_mol_c, b.budget.respiration_mol_c),
            "plot_transpiration_m3": pair(a.budget.transpiration_m3, b.budget.transpiration_m3),
        });
        let side = |r: &Run| -> Result<serde_json::Value> {
            Ok(
                serde_json::json!({"scenario_sha256":r.input_hash(), "manifest_sha256":r.manifest_hash()?,
                "state_sha256":r.state().hash()?, "profile_living_stems":stems(r.state()),
                "water_residual_m3":r.state().budget.water_residual_m3,
                "carbon_residual_mol_c":r.state().budget.carbon_residual_mol_c}),
            )
        };
        let parent_response = serde_json::to_value(response)?;
        let trial_response = serde_json::to_value(&trial.response)?;
        let changes: Vec<_> = parent_response
            .as_object()
            .expect("LeafResponse serializes as an object")
            .iter()
            .filter(|(name, value)| trial_response.get(*name) != Some(value))
            .map(|(name, _)| name)
            .collect();
        Ok(serde_json::json!({
            "format":"leaf-trial-comparison", "status":"experimental parameter sensitivity",
            "comparison_code_sha256":crate::checksum(include_bytes!("trial.rs")),
            "start_utc_s":self.garden().start(), "at_utc_s":at, "profile_id":id,
            "taxon":taxon, "source":source, "study_support":support,
            "parent_response":parent_response, "hypothesis":trial, "changed_parameters":changes,
            "difference_convention":"trial minus parent",
            "parent":side(&parent)?, "trial":side(&experiment)?, "measures":measures
        }))
    }
}
