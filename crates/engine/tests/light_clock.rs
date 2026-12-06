use ecosim::{
    Error, Metres, Result, Tick,
    living::{ReplayBudget, Run},
};
use serde_json::{Value, json};

fn run(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

fn close(a: f64, b: f64) {
    let tolerance = a.abs().max(b.abs()) * 1e-12;
    assert!((a - b).abs() <= tolerance, "{a} vs {b}");
}

#[test]
fn moving_shade_drives_leaf_response_and_demand_on_its_own_clock() -> Result<()> {
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/site-geometry.json"))?;
    // Hold leaf area fixed and supply enough water to satisfy both trees throughout the hour.
    doc["growth_fraction"] = json!(0);
    doc["step_seconds"] = json!(3600);
    for canopy in [false, true] {
        if canopy {
            doc["canopy_model"] = json!("horizontal-canopy");
        }
        doc["step_seconds"] = json!(3600);
        doc.as_object_mut().unwrap().remove("light_sample_seconds");
        let mut coarse = run(&doc)?;
        doc["light_sample_seconds"] = json!(60);
        let mut sampled = run(&doc)?;
        doc["step_seconds"] = json!(60);
        let mut fine = run(&doc)?;
        let start = sampled.garden().start();
        let end = sampled.garden().end_exclusive();
        let fine = fine.seek(end)?;
        let reference = coarse.seek(end)?;
        let state = sampled.seek(end)?;
        assert!(state.budget.assimilation_mol_c < reference.budget.assimilation_mol_c);
        close(
            state.budget.assimilation_mol_c,
            fine.budget.assimilation_mol_c,
        );
        for (plant, observed) in state.plants.iter().zip(&fine.plants) {
            close(plant.received_m3, observed.received_m3);
            assert_eq!(plant.unmet_m3, 0.);
        }
        let digest = state.hash()?;
        sampled.seek(start)?;
        assert_eq!(sampled.seek(end)?.hash()?, digest);
    }
    Ok(())
}

#[test]
fn irregular_light_and_rain_records_are_integrated_once_within_a_crown_step() -> Result<()> {
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    doc["events"] = json!([]);
    doc["growth_fraction"] = json!(0.);
    doc["environment"]["initial_water_m"] = json!([0.008, 0.008]);
    doc["soil_profile"]["lower"][0]["initial_water_m"] = json!([0.019, 0.019]);
    let start = doc["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let intervals: Vec<_> = [
        (0, 300, 0., 0.),
        (300, 1080, 500., 0.001),
        (1080, 3600, 0., 0.),
    ]
    .into_iter()
    .map(|(a, b, ppfd, rain)| {
        json!({"start":start+a,"end":start+b,
            "ppfd_timing":"held_horizontal","total_horizontal_ppfd":ppfd,
            "diffuse_horizontal_ppfd":ppfd,"rain_m":rain,"wind_east_m_s":0.,"wind_north_m_s":0.})
    })
    .collect();
    doc["environment"]["forcing"] = json!(intervals);
    doc["step_seconds"] = json!(3600);
    // The pulse misses the hourly midpoint entirely.
    assert!(run(&doc).is_err());
    doc["light_sample_seconds"] = json!(3600);
    let mut hourly = run(&doc)?;
    doc["step_seconds"] = json!(60);
    doc.as_object_mut().unwrap().remove("light_sample_seconds");
    let mut minute = run(&doc)?;
    let point = [0.875, 0.375, 0.].map(Metres);
    let end = Tick(start + 3600);
    let site = hourly.site_light_exposure(Tick(start), end, point, None, || false)?;
    let dose = 500. * (1080. - 300.) * 1e-6;
    close(site.open_horizontal_mol_m2, dose);
    let bar = hourly.crown_exposure(end, point[0], point[1], &[point[2]])?;
    let fine = minute.crown_exposure(end, point[0], point[1], &[point[2]])?;
    assert_eq!(bar.samples, 3);
    close(bar.open_mol_m2, dose);
    close(
        bar.readings[0].received_mol_m2,
        fine.readings[0].received_mol_m2,
    );
    assert!(bar.readings[0].received_mol_m2 < dose);
    let hourly = hourly.seek(end)?;
    let minute = minute.seek(end)?;
    close(hourly.budget.rain_m3, 0.001 * 2.);
    close(
        hourly.budget.assimilation_mol_c,
        minute.budget.assimilation_mol_c,
    );
    close(
        hourly.budget.transpiration_m3,
        minute.budget.transpiration_m3,
    );
    let a = hourly.photons.as_ref().unwrap();
    let b = minute.photons.as_ref().unwrap();
    close(a.incident_mol, dose * 2.);
    close(a.assigned_to_leaves_mol, b.assigned_to_leaves_mol);
    close(a.assigned_to_leaves_mol + a.unassigned_mol, a.incident_mol);
    // The map is a snapshot of the final dark sample. Its time must identify that reading.
    let ground = hourly.crown_light.as_ref().unwrap();
    assert_eq!(ground.midpoint, Tick(start + (1080 + 3600) / 2));
    assert!(ground.ground_ppfd.iter().all(|&light| light == 0.));
    Ok(())
}

#[test]
fn optical_work_counts_against_the_host_allowance_and_cancel_preserves_state() -> Result<()> {
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/site-geometry.json"))?;
    doc["step_seconds"] = json!(3600);
    doc["light_sample_seconds"] = json!(1);
    let budget = ReplayBudget(100.try_into().unwrap());
    assert!(matches!(
        Run::from_json_with_budget(&serde_json::to_vec(&doc)?, budget, || false),
        Err(Error::ReplayWorkLimit { .. })
    ));
    let mut trial = run(&doc)?;
    let before = trial.state().hash()?;
    let mut calls = 0;
    assert!(matches!(
        trial.seek_interruptible(trial.garden().end_exclusive(), || {
            calls += 1;
            calls > 10
        }),
        Err(Error::Cancelled)
    ));
    assert_eq!(trial.state().hash()?, before);
    for invalid in [0, 3601] {
        doc["light_sample_seconds"] = json!(invalid);
        assert!(run(&doc).is_err());
    }
    Ok(())
}
