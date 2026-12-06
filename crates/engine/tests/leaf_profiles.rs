use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

const DATA: &[u8] = include_bytes!("../../../data/native-seedlings.json");

#[test]
fn published_endpoints_and_individual_fluxes() -> Result<()> {
    let mut run = Run::from_json(DATA)?;
    for profile in run.leaf_profiles() {
        let curve = profile.response()?;
        assert_eq!(
            curve.evaluate(0.)?.net_umol_co2_m2_s,
            -profile.dark_respiration_umol_m2_s.mean
        );
        assert!(
            (curve
                .evaluate(profile.saturation_ppfd_umol_m2_s.mean)?
                .net_umol_co2_m2_s
                - profile.net_at_saturation_umol_m2_s.mean)
                .abs()
                < 1e-12
        );
    }
    let end = run.garden().end_exclusive();
    let state = run.seek(end)?;
    let plants = &state.plants;
    assert!(plants[0].received_m3 > plants[1].received_m3);
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert!(state.budget.water_residual_m3.abs() < 1e-12);
    Ok(())
}

#[test]
fn profile_is_inherited_by_seeds_and_replayed_from_archive() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(DATA)?;
    let mut sow: Vec<Value> = serde_json::from_slice(include_bytes!("../../../data/sowing.json"))?;
    sow[0]["action"]["form"] = json!("tree");
    sow[0]["action"]["leaf_profile"] = json!(2);
    let establish: Vec<Value> =
        serde_json::from_slice(include_bytes!("../../../data/establishment.json"))?;
    sow.extend(establish);
    doc["events"] = json!(sow);
    let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let end = run.garden().end_exclusive();
    // The same coefficients supplied directly must reach both the opening
    // plants and the later seedling through the ordinary profile lookup.
    let response = run
        .leaf_profiles()
        .iter()
        .find(|p| p.id == 2)
        .unwrap()
        .response()?;
    doc["direct_leaf_profiles"] = json!([{"id":2,"form":"tree","taxon":"Test tree",
        "basis":"assumed","source":"Test projection","study_support":"Same parameters as the endpoint fit","response":response}]);
    assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
    doc["leaf_profiles"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["id"] != 2);
    let mut direct = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let s = run.seek(end)?;
    assert_eq!(s.seed_lots[&42].leaf_profile, Some(2));
    assert_eq!(s.plants[2].leaf_profile, Some(2));
    let original = s.hash()?;
    assert_eq!(direct.seek(end)?.hash()?, original);
    let archive = tempfile::NamedTempFile::new()?;
    run.save(archive.path())?;
    let mut replay = Run::load(archive.path())?;
    let start = replay.garden().start();
    replay.seek(start)?;
    assert_eq!(replay.seek(end)?.hash()?, original);
    let mut branch = run.fork(Tick(end.0 - run.step_seconds()))?;
    assert_eq!(branch.seek(end)?.hash()?, original);
    Ok(())
}

#[test]
fn rejects_unknown_incompatible_and_unattainable_profiles() -> Result<()> {
    let original: Value = serde_json::from_slice(DATA)?;
    for (path, value) in [
        ("/plants/0/leaf_profile", json!(99)),
        ("/plants/1/form", json!("grass")),
        ("/leaf_profiles/1/id", json!(1)),
        (
            "/leaf_profiles/0/net_at_saturation_umol_m2_s/mean",
            json!(500.),
        ),
        ("/leaf_profiles/0/dark_respiration_umol_m2_s/se", json!(-1.)),
    ] {
        let mut doc = original.clone();
        *doc.pointer_mut(path).unwrap() = value;
        assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
    }
    Ok(())
}

#[test]
fn derived_trial_keeps_field_estimates_plan_and_parent_but_changes_effective_flux() -> Result<()> {
    use ecosim::{botany::LeafResponse, living::LeafTrial};
    let mut parent = Run::from_json(DATA)?;
    parent.schedule_many(serde_json::from_slice(include_bytes!(
        "../../../data/seed-dispersal-plan.json"
    ))?)?;
    let end = parent.garden().end_exclusive();
    let original = parent.seek(end)?.hash()?;
    let output = tempfile::tempdir()?;
    let path = output.path().join("new.json");
    let trial = || LeafTrial {
        rationale: "Synthetic leaf-capacity sensitivity".into(),
        response: LeafResponse {
            quantum_yield_mol_co2_per_mol_photons: 0.025,
            gross_capacity_umol_co2_m2_s: 4.,
            curvature: 0.5,
            dark_respiration_umol_co2_m2_s: 0.5,
        },
    };
    let mut invalid = trial();
    invalid.response.curvature = 0.;
    assert!(parent.save_leaf_trial(&path, 1, invalid).is_err());
    assert!(!path.exists());
    parent.save_leaf_trial(&path, 1, trial())?;
    let bytes = std::fs::read(&path)?;
    assert!(parent.save_leaf_trial(&path, 2, trial()).is_err());
    assert_eq!(std::fs::read(&path)?, bytes);
    let mut derived = Run::from_json(&bytes)?;
    let comparison = parent.compare_leaf_trial(1, &trial(), end, || false)?;
    assert_eq!(comparison["parent"]["state_sha256"], original);
    assert_eq!(
        comparison["trial"]["scenario_sha256"],
        ecosim::checksum(&bytes)
    );
    assert_eq!(
        comparison["trial"]["manifest_sha256"],
        derived.manifest_hash()?
    );
    let independently_run = derived.seek(end)?;
    assert_eq!(
        comparison["trial"]["state_sha256"],
        independently_run.hash()?
    );
    // An established seedling inherits the same profile as its source lot.
    assert_eq!(comparison["trial"]["profile_living_stems"], 2);
    let paired = &comparison["measures"]["plot_assimilation_mol_c"];
    assert_eq!(paired["trial"], independently_run.budget.assimilation_mol_c);
    assert_eq!(
        paired["difference"],
        independently_run.budget.assimilation_mol_c - parent.state().budget.assimilation_mol_c
    );
    let profile = &derived.leaf_profiles()[0];
    assert_eq!(
        profile.hypothesis.as_ref().unwrap().parent_manifest_sha256,
        parent.manifest_hash()?
    );
    assert_eq!(
        serde_json::to_value(profile.source_response()?)?,
        serde_json::to_value(parent.leaf_profiles()[0].source_response()?)?
    );
    assert_eq!(
        serde_json::to_value(derived.events())?,
        serde_json::to_value(parent.events())?
    );
    assert!(derived.leaf_profiles()[1].hypothesis.is_none());
    assert_ne!(derived.seek(end)?.hash()?, original);
    assert_eq!(parent.state().hash()?, original);
    let record = output.path().join("trial.archive");
    derived.save(&record)?;
    assert_eq!(Run::load(&record)?.state().hash()?, derived.state().hash()?);
    Ok(())
}

#[test]
fn unplanted_and_unchanged_traits_have_zero_effect_and_preview_preserves_history() -> Result<()> {
    use ecosim::{Error, living::LeafTrial};
    let mut run = Run::from_json(DATA)?;
    let start = run.state().at;
    let end = run.garden().end_exclusive();
    let original = run.state().hash()?;
    for id in [1, 3] {
        let mut response = run.leaf_profiles()[(id - 1) as usize].response()?;
        if id == 3 {
            response.gross_capacity_umol_co2_m2_s *= 0.5;
        }
        let hypothesis = LeafTrial {
            rationale: "Control for the sensitivity calculation".into(),
            response,
        };
        let report = run.compare_leaf_trial(id, &hypothesis, end, || false)?;
        assert_eq!(report["trial"]["profile_living_stems"], u32::from(id == 1));
        let changes = if id == 3 {
            json!(["gross_capacity_umol_co2_m2_s"])
        } else {
            json!([])
        };
        assert_eq!(report["changed_parameters"], changes);
        assert_eq!(
            report["parent"]["state_sha256"],
            report["trial"]["state_sha256"]
        );
        assert_ne!(
            report["parent"]["scenario_sha256"],
            report["trial"]["scenario_sha256"]
        );
        assert!(
            report["measures"]
                .as_object()
                .unwrap()
                .values()
                .all(|p| p["difference"] == 0.)
        );
        assert!(matches!(
            run.compare_leaf_trial(id, &hypothesis, end, || true),
            Err(Error::Cancelled)
        ));
        assert!(
            run.compare_leaf_trial(id, &hypothesis, Tick(start.0 + 1), || false)
                .is_err()
        );
        assert_eq!(run.state().hash()?, original);
        assert!(run.fork(end).is_err());
    }
    run.seek(end)?;
    assert_ne!(run.state().hash()?, original);
    Ok(())
}
