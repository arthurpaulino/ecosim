use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

const COTTON: &[u8] = include_bytes!("../../../data/cotton-psii.json");

fn pulse(first: u32, second: u32, step: u32) -> Result<Run> {
    let mut input: Value = serde_json::from_slice(COTTON)?;
    let begin = input["environment"]["forcing"][0]["start"]
        .as_i64()
        .unwrap();
    let mut stages = vec![input["environment"]["forcing"][0].clone(); 2];
    for (i, rate) in [first, second].iter().enumerate() {
        stages[i]["total_horizontal_ppfd"] = json!(rate);
        stages[i]["start"] = json!(begin + i as i64 * 3600);
        stages[i]["end"] = json!(begin + (i as i64 + 1) * 3600);
    }
    input["environment"]["forcing"] = json!(stages);
    input["step_seconds"] = json!(step);
    input["light_sample_seconds"] = json!(step);
    Run::from_json(&serde_json::to_vec(&input)?)
}

fn activity(r: &Run) -> f64 {
    r.state().plants[0]
        .psii
        .as_ref()
        .unwrap()
        .functional_fraction
        .unwrap()
}

#[test]
fn light_history_survives_replay_and_prescribed_treatment_boundaries() -> Result<()> {
    let mut recovery = pulse(2200, 526, 900)?;
    let start = recovery.garden().start();
    let end = recovery.garden().end_exclusive();
    recovery.seek(Tick(start.0 + 3600))?;
    let stressed = activity(&recovery);
    let mut fork = recovery.fork(recovery.state().at)?;
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("recovery.archive");
    fork.save(&archive)?;
    let mut resumed = Run::load(&archive)?;
    for r in [&mut recovery, &mut fork, &mut resumed] {
        r.seek(end)?;
    }
    assert_eq!(recovery.state().hash()?, fork.state().hash()?);
    assert_eq!(recovery.state().hash()?, resumed.state().hash()?);
    let leaf = recovery.state().plants[0].psii.as_ref().unwrap();
    assert_eq!(leaf.seconds_above_repair_curve, 3600);
    assert!(stressed < activity(&recovery) && activity(&recovery) < 1.);

    let mut reversed = pulse(526, 2200, 900)?;
    reversed.seek(end)?;
    let reversed_dose = reversed.state().plants[0]
        .psii
        .as_ref()
        .unwrap()
        .photon_dose_mol_m2;
    assert!((leaf.photon_dose_mol_m2 - reversed_dose).abs() < 1e-12);
    assert!(activity(&reversed) < activity(&recovery));

    // A single biological step crosses the treatment change. Do not feed the
    // interval's mean light into a rate law that depends on exposure history.
    let mut coarse = pulse(2200, 526, 7200)?;
    coarse.seek(end)?;
    assert!((activity(&coarse) - activity(&recovery)).abs() < 1e-12);
    Ok(())
}

#[test]
fn refoliation_opens_a_new_leaf_record_even_within_one_boundary() -> Result<()> {
    let cotton: Value = serde_json::from_slice(COTTON)?;
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    doc["direct_leaf_profiles"] = cotton["direct_leaf_profiles"].clone();
    doc["plants"][0]["leaf_profile"] = json!(1);
    let start = doc["environment"]["forcing"][0]["start"].as_i64().unwrap();
    doc["events"] = json!([
        {"at":start+1800, "sequence":1,"action":{"kind":"shed_leaves","plant":1,"fraction":1}},
        {"at":start+1800, "sequence":2,"action":{"kind":"flush_leaves","plant":1,"max_reserve_mol_c":0.1}}
    ]);
    let mut r = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let s = r.seek(Tick(start + 900))?;
    let leaf = &s.plants[0];
    assert!(leaf.psii.as_ref().unwrap().functional_fraction.unwrap() < 1.);
    assert!(
        (leaf.psii.as_ref().unwrap().photon_dose_mol_m2 - leaf.sampled_ppfd.unwrap() * 900e-6)
            .abs()
            < 1e-12
    );
    assert!(s.plants[1].psii.is_none());
    let band = s.height_bands(&[])?.pop().unwrap();
    let summary = band.psii.unwrap();
    assert_eq!(summary.stems, 1);
    assert!(band.stems > summary.stems);
    assert_eq!(summary.leaf_area_m2, leaf.leaf_area_m2);
    assert_eq!(
        summary.mean_by_leaf_area,
        leaf.psii.as_ref().unwrap().functional_fraction.unwrap()
    );
    r.seek(Tick(start + 1800))?;
    assert_eq!(activity(&r), 1.);
    assert_eq!(
        r.state().plants[0]
            .psii
            .as_ref()
            .unwrap()
            .photon_dose_mol_m2,
        0.
    );
    r.seek(r.garden().end_exclusive())?;
    assert!(activity(&r) < 1.);
    Ok(())
}
