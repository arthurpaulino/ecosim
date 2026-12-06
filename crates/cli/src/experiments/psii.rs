//! Acclimation-specific leaf assays and the spatial support of a PSII observation.
use super::{Result, Value, json};
use ecosim::living::Run;

const COTTON: &[u8] = include_bytes!("../../../../data/cotton-psii.json");
const SICOT_SOURCE: &str = "https://doi.org/10.1111/nph.18165";
const DELTAPINE_SOURCE: &str = "https://pubmed.ncbi.nlm.nih.gov/23589088/";

pub(crate) fn scenario(case: &str) -> Result<Value> {
    let mut doc: Value = serde_json::from_slice(COTTON)?;
    match case {
        "sicot-moderate" => doc["environment"]["forcing"][0]["total_horizontal_ppfd"] = json!(526),
        "sicot-bright" => {}
        "deltapine-transfer" => {
            // Keep the Sicot coefficients frozen across the cultivar and temperature change.
            doc["step_seconds"] = json!(60);
            let forcing = &mut doc["environment"]["forcing"][0];
            let start = forcing["start"].as_i64().ok_or("missing assay clock")?;
            forcing["end"] = json!(start + 72 * 60);
            forcing["total_horizontal_ppfd"] = json!(1800);
            doc["direct_leaf_profiles"][0]["study_support"] = json!(
                "Transfer of the Sicot profile to the published Deltapine light challenge. Immersion and leaf temperature differ. Only irradiance, opening normalized activity and duration are matched."
            );
        }
        "patch-pooled" | "patch-stratified" | "patch-individuals" => {
            let mut stand = crate::stand_resolution::scenario(case)?;
            let profile = &mut doc["direct_leaf_profiles"][0];
            profile["taxon"] = json!("Synthetic broadleaf class");
            profile["study_support"] = json!(
                "Numerical comparison on a constructed stand. Borrowed cotton response rates and the original stand's carbon curve; no species-transfer claim."
            );
            profile["response"] = stand["leaf_response"].clone();
            stand["direct_leaf_profiles"] = json!([profile]);
            for p in stand["plants"]
                .as_array_mut()
                .ok_or("missing stand plants")?
            {
                p["leaf_profile"] = json!(1);
            }
            return Ok(stand);
        }
        _ => return Err("unknown PSII experiment".into()),
    }
    Ok(doc)
}

fn simulate(case: &str) -> Result<Run> {
    let mut run = Run::from_json(&serde_json::to_vec(&scenario(case)?)?)?;
    run.seek(run.garden().end_exclusive())?;
    Ok(run)
}

pub(crate) fn report() -> Result<Value> {
    let mut assays = Vec::new();
    // Approximate fractions explicitly stated in the papers, not digitised points.
    for (case, observed, source) in [
        ("sicot-moderate", 0.86, SICOT_SOURCE),
        ("sicot-bright", 0.50, SICOT_SOURCE),
        ("deltapine-transfer", 0.50, DELTAPINE_SOURCE),
    ] {
        let run = simulate(case)?;
        let p = &run.state().plants[0];
        let psii = p.psii.as_ref().ok_or("missing assay activity")?;
        let f = psii.functional_fraction.ok_or("assay leaf absent")?;
        assays.push(
            json!({"case":case,"source":source,"target_fraction_approx":observed,
            "predicted_functional_fraction":f,"signed_difference":f-observed,
            "opening_persistence":1.0,"persistence_signed_difference":1.-observed,
            "photon_dose_mol_m2":psii.photon_dose_mol_m2,"scenario_sha256":run.input_hash(),
            "state_sha256":run.state().hash()?}),
        );
    }
    let mut stands = Vec::new();
    for case in ["patch-individuals", "patch-stratified", "patch-pooled"] {
        let run = simulate(case)?;
        let s = run.state();
        let band = s.height_bands(&[])?.pop().ok_or("missing stand census")?;
        let psii = band.psii.ok_or("missing stand activity")?;
        stands.push(
            json!({"case":case,"records":band.records,"stems":band.stems,
            "psii":psii,
            "carbon_residual_mol_c":s.budget.carbon_residual_mol_c,
            "water_residual_m3":s.budget.water_residual_m3,
            "scenario_sha256":run.input_hash(),"state_sha256":s.hash()?}),
        );
    }
    Ok(
        json!({"model":ecosim::living::PSII_MODEL,"assays":assays,"patches":stands,
        "support":"Sicot endpoints are approximate values from the study that supplied the initial rate coefficients. Deltapine is a different acquisition and cultivar at about 15 °C in submerged discs. Replicate-level endpoints are unavailable here. The stand experiment borrows cotton rates for a synthetic spatial comparison."}),
    )
}
