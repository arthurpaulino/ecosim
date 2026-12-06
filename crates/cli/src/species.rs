//! Inspect source-scale estimates and the parameters actually consumed by the engine.
use ecosim::living::Run;
use serde_json::json;
pub(crate) const NATIVE: &[u8] = include_bytes!("../../../data/native-seedlings.json");

pub(crate) fn trema(
    garden: &Run,
) -> Result<&ecosim::living::LeafProfile, Box<dyn std::error::Error>> {
    garden
        .leaf_profiles()
        .iter()
        .find(|p| {
            p.taxon_uri == "https://powo.science.kew.org/taxon/urn:lsid:ipni.org:names:1018059-2"
        })
        .ok_or_else(|| "missing Trema record".into())
}

pub(crate) fn print(bytes: &[u8], ppfd: Option<f64>) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::botany::LeafCurve;
    if ppfd.is_some_and(|value| !value.is_finite() || value < 0.) {
        return Err("leaf-plane PPFD must be finite and nonnegative".into());
    }
    let run = Run::from_json(bytes)?;
    let mut records = vec![];
    let mut add = |id,
                   source: LeafCurve,
                   effective: LeafCurve,
                   mut record: serde_json::Value|
     -> ecosim::Result<()> {
        record["source_leaf_response"] = json!(source);
        record["effective_leaf_response"] = json!(effective);
        record["active_specimens"] = json!(
            run.state()
                .plants
                .iter()
                .filter(|plant| plant.leaf_profile == Some(id))
                .map(|plant| plant.id)
                .collect::<Vec<_>>()
        );
        if let Some(light) = ppfd {
            let sample = |curve: LeafCurve| -> ecosim::Result<serde_json::Value> {
                let flux = curve.evaluate(light)?;
                Ok(
                    json!({"gross":flux.gross_umol_co2_m2_s,"dark_respiration":flux.respiration_umol_co2_m2_s,"net":flux.net_umol_co2_m2_s}),
                )
            };
            record["potential_leaf_exchange"] = json!({"incident_ppfd_umol_photons_m2_s":light,
                "units":"µmol CO₂ m⁻² s⁻¹","source":sample(source)?,"effective":sample(effective)?});
        }
        records.push(record);
        Ok(())
    };
    for p in run.leaf_profiles() {
        add(
            p.id,
            p.source_response()?.into(),
            p.response()?.into(),
            json!({"source_profile":p,
            "applicability":if p.hypothesis.is_some() {"user hypothesis"} else {"experimental seedling leaf response"}}),
        )?;
    }
    for p in run.direct_leaf_profiles() {
        add(
            p.id,
            p.response,
            p.effective_response()?,
            json!({"source_profile":p,"parameter_model":ecosim::living::DIRECT_PROFILE_MODEL,
            "applicability":if p.hypothesis.is_some() {"user hypothesis"} else {"experimental direct coefficients"}}),
        )?;
    }
    println!(
        "{}",
        crate::report_json(
            &json!({"format":"leaf-profile-catalog","scenario_sha256":run.input_hash(),
        "component_sha256":run.component_hashes(),"profiles":records,
        "planting_stock":run.planting_stock_catalog()?})
        )?
    );
    Ok(())
}

pub(crate) fn print_library(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::{
        living::NitrogenFixer,
        species_library::{Flagship, MODEL, SpeciesLibrary},
    };
    let mut flagship: Option<Flagship> = None;
    let mut id: Option<String> = None;
    let mut sample_seed: Option<u64> = None;
    let mut include_preset = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--flagship" => {
                let raw = args.get(i + 1).ok_or("missing --flagship value")?;
                flagship = Some(Flagship::parse(raw)?);
                i += 2;
            }
            "--id" => {
                id = Some(args.get(i + 1).ok_or("missing --id value")?.clone());
                i += 2;
            }
            "--sample" => {
                sample_seed = Some(args.get(i + 1).ok_or("missing --sample seed")?.parse()?);
                i += 2;
            }
            "--preset" => {
                include_preset = true;
                i += 1;
            }
            other => return Err(format!("unknown species-library option: {other}").into()),
        }
    }
    let lib = SpeciesLibrary::bundled()?;
    let entries: Vec<_> = lib
        .entries
        .iter()
        .filter(|e| flagship.is_none_or(|f| e.flagships.contains(&f)))
        .filter(|e| id.as_deref().is_none_or(|want| e.id == want))
        .collect();
    if let Some(want) = id
        && entries.is_empty()
    {
        return Err(format!("unknown species id `{want}`").into());
    }
    let sampled = if let Some(seed) = sample_seed {
        let mut draws = serde_json::Map::new();
        for entry in &entries {
            let draw = lib.sample_within_uncertainty(seed, &entry.id)?;
            draws.insert(entry.id.clone(), json!(draw));
        }
        Some(json!({ "seed": seed, "draws": draws }))
    } else {
        None
    };
    let biology_preset = if include_preset {
        let mut rules_by_id = serde_json::Map::new();
        let mut seen_forms = std::collections::BTreeSet::new();
        let mut fixers = Vec::new();
        for entry in &entries {
            rules_by_id.insert(entry.id.clone(), json!(entry.allometric_rule()));
            if entry
                .biology_template
                .as_ref()
                .is_some_and(|tpl| tpl.nitrogen_fixer)
                && seen_forms.insert(entry.form)
            {
                fixers.push(NitrogenFixer {
                    plant_id: None,
                    leaf_profile: None,
                    form: Some(entry.form),
                    mg_n_per_mol_c_assimilated: 180.0,
                });
            }
        }
        let mut preset =
            SpeciesLibrary::biology_preset(500.0, "species-library default", true, fixers, None);
        preset["species_allometric_rules"] = json!(rules_by_id);
        Some(preset)
    } else {
        None
    };
    println!(
        "{}",
        crate::report_json(&json!({
            "model": MODEL,
            "version": lib.version,
            "growth_pace_disclaimer": lib.growth_pace_disclaimer,
            "evidence_summary": lib.evidence_summary(),
            "returned_count": entries.len(),
            "entries": entries,
            "sampled_within_uncertainty": sampled,
            "biology_preset": biology_preset,
        }))?
    );
    Ok(())
}
