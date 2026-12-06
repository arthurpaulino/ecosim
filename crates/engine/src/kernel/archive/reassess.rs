//! Compare a verified saved observation with a fresh application of its effective schedule.
use super::*;
use serde_json::{Value, json};

impl Run {
    /// Run an independent experiment on this build. An optional output is a new
    /// standalone scenario. A saved cursor before the tip is compared at the cursor.
    pub fn reassess_archive(
        path: &Path,
        scenario_out: Option<&Path>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Value> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let (r, payload_hash) = read_verified_record(path)?;
        // Keep numeric tokens and nested source declarations intact. The archive's
        // schedule includes additions, replacements and removals on the saved branch.
        let mut fields: BTreeMap<String, &RawValue> = serde_json::from_str(&r.scenario)?;
        if fields.insert("events".into(), &r.events).is_none() {
            return Err(Error::Invalid("archived scenario has no event schedule"));
        }
        let origin = serde_json::value::to_raw_value(&payload_hash)?;
        fields.insert("source_archive_payload_sha256".into(), &origin);
        let mut bytes = serde_json::to_vec(&fields)?;
        bytes.push(b'\n');
        let mut current =
            Self::from_json_with_budget(&bytes, ReplayBudget::from_environment()?, &mut cancelled)?;
        let at = current.seek_interruptible(r.at, &mut cancelled)?;
        let current_hash = at.hash()?;
        let budgets = cursor_budgets(r.observation.as_deref(), &at.budget)?;
        let tip_hash = if r.tip == r.at {
            current_hash.clone()
        } else {
            current.seek_interruptible(r.tip, &mut cancelled)?.hash()?
        };
        let components = current.component_hashes();
        let build = Build::current();
        let p = &r.provenance;
        let report = json!({
            "format":"archive-reassessment", "comparison_code_sha256":checksum(include_bytes!("reassess.rs")),
            "cursor_utc_s":r.at, "tip_utc_s":r.tip, "state_matches_at_cursor":current_hash == r.state_hash,
            "recorded":{
                "archive_version":r.version, "verified_payload_sha256":payload_hash,
                "scenario_sha256":checksum(r.scenario.as_bytes()), "schedule_sha256":checksum(r.events.get().as_bytes()),
                "manifest_sha256":r.manifest, "parent":r.parent, "cursor_state_sha256":r.state_hash,
                "embedded_observation":r.observation.is_some(), "provenance":p
            },
            "current":{
                "model":current.model(),"build":build,"component_sha256":components,
                "scenario_sha256":current.input_hash(),"manifest_sha256":current.manifest_hash()?,
                "cursor_state_sha256":current_hash,"tip_state_sha256":tip_hash, "scheduled_events":current.events().len()
            },
            "changed_components":p.changed_components(&components),
            "changed_build_settings":p.build.differences(&build),
            "cursor_budgets":budgets
        });
        if cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(out) = scenario_out {
            let parent = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&bytes)?;
            file.as_file().sync_all()?;
            if cancelled() {
                return Err(Error::Cancelled);
            }
            file.persist_noclobber(out).map_err(|e| e.error)?;
        }
        Ok(report)
    }
}

fn cursor_budgets(observation: Option<&RawValue>, budget: &Budget) -> Result<Value> {
    // Older observations can have other organism layouts, or omit these ledgers.
    // Skip the large spatial arrays and only interpret known scalar fields with units.
    #[derive(Deserialize)]
    struct Observation<'a> {
        #[serde(borrow)]
        budget: Option<&'a RawValue>,
    }
    let previous = observation
        .map(|s| serde_json::from_str::<Observation>(s.get()))
        .transpose()?
        .and_then(|s| s.budget)
        .map(|b| serde_json::from_str::<Value>(b.get()))
        .transpose()?;
    let current = serde_json::to_value(budget)?;
    let mut rows = serde_json::Map::new();
    for key in [
        "rain_m3",
        "irrigation_m3",
        "transpiration_m3",
        "drainage_m3",
        "assimilation_mol_c",
        "respiration_mol_c",
        "harvest_mol_c",
        "imported_mol_c",
        "water_residual_m3",
        "carbon_residual_mol_c",
    ] {
        let old = previous
            .as_ref()
            .and_then(|b| b.get(key))
            .and_then(Value::as_f64);
        let now = current[key]
            .as_f64()
            .ok_or(Error::Invalid("nonfinite budget in reassessment"))?;
        rows.insert(
            key.into(),
            json!({"recorded":old,"current":now,"current_minus_recorded":old.map(|v|now-v)}),
        );
    }
    Ok(Value::Object(rows))
}
