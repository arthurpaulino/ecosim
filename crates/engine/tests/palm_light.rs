use ecosim::{Metres, Result, living::Run};
use serde_json::{Value, json};

const PALMS: &[u8] = include_bytes!("../../../data/facade-palms.json");

#[test]
fn planted_leaf_receives_the_site_sensor_dose_and_this_drives_carbon() -> Result<()> {
    let mut run = Run::from_json(PALMS)?;
    let mut expected_gross = 0.;
    let mut expected_respiration = 0.;
    let end = run.garden().end_exclusive();
    while run.state().at < end {
        let start = run.state().at;
        let step = run.step_seconds();
        let stop = ecosim::Tick(start.0 + step);
        let mut light = Vec::new();
        for plant in &run.state().plants {
            let sensor = run.site_light_exposure(
                start,
                stop,
                [
                    Metres(plant.east_m),
                    Metres(plant.north_m),
                    Metres(plant.height_m),
                ],
                None,
                || false,
            )?;
            let components = sensor.before_foliage_components.as_ref().unwrap();
            assert!(
                (components.direct_horizontal_mol_m2 + components.diffuse_horizontal_mol_m2
                    - sensor.before_foliage_mol_m2)
                    .abs()
                    < 1e-12
            );
            let ppfd = sensor.mean_before_foliage_ppfd_umol_m2_s;
            let profile = run
                .direct_leaf_profiles()
                .iter()
                .find(|p| Some(p.id) == plant.leaf_profile)
                .unwrap();
            let flux = profile.effective_response()?.evaluate(ppfd)?;
            let area_seconds = plant.leaf_area_m2 * step as f64 * 1e-6;
            expected_gross += flux.gross_umol_co2_m2_s * area_seconds;
            expected_respiration += flux.respiration_umol_co2_m2_s * area_seconds;
            light.push(ppfd);
        }
        let state = run.seek(stop)?;
        for (p, ppfd) in state.plants.iter().zip(light) {
            assert!((p.sampled_ppfd.unwrap() - ppfd).abs() < 1e-10);
        }
    }
    let state = run.state();
    assert!((state.budget.assimilation_mol_c - expected_gross).abs() < 1e-12);
    assert!((state.budget.respiration_mol_c - expected_respiration).abs() < 1e-12);
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert!(state.budget.water_residual_m3.abs() < 1e-12);
    for position in [0, 1] {
        assert!(state.plants[position].reserve_mol_c < state.plants[2 + position].reserve_mol_c);
        assert!(
            state.plants[2 + position].reserve_mol_c < state.plants[4 + position].reserve_mol_c
        );
    }
    let tmp = tempfile::tempdir()?;
    let archive = tmp.path().join("palms.archive");
    run.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, run.state().hash()?);
    Ok(())
}

#[test]
fn diffuse_weather_obeys_visible_sky_and_open_sky_recovers_the_input() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(PALMS)?;
    let run = Run::from_json(PALMS)?;
    let end = run.garden().end_exclusive();
    let start = ecosim::Tick(end.0 - run.step_seconds());
    let point = [Metres(4.5), Metres(20.), Metres(1.)];
    let observed = |run: &Run| run.site_light_exposure(start, end, point, None, || false);
    let dose = observed(&run)?;
    let components = dose.before_foliage_components.as_ref().unwrap();
    assert_eq!(components.direct_horizontal_mol_m2, 0.);
    assert_eq!(
        components.diffuse_horizontal_mol_m2,
        dose.before_foliage_mol_m2
    );
    let sky = run
        .site_sky_view(point, 32, 8, || false)?
        .receiver
        .horizontal_sky_view_factor;
    assert!(sky > 0. && sky < 1.);
    assert!((dose.before_foliage_mol_m2 / dose.open_horizontal_mol_m2 - sky).abs() < 1e-12);
    doc["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    let clear = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let open = observed(&clear)?;
    assert_eq!(open.before_foliage_mol_m2, open.open_horizontal_mol_m2);

    // Add the wall in diffuse-only weather. The previous interval should still see open sky.
    let mut built = clear.fork(clear.state().at)?;
    built.schedule(serde_json::from_value(json!({
        "sequence": 1, "at": start, "action": {"kind":"place_building","prism":{
            "footprint_en_m":[[0,0],[4,0],[4,40],[0,40]], "base_up_m":0,"top_up_m":9
        }}
    }))?)?;
    let before = ecosim::Tick(start.0 - clear.step_seconds());
    let dose_before = |r: &Run| r.site_light_exposure(before, start, point, None, || false);
    assert_eq!(
        dose_before(&built)?.before_foliage_mol_m2,
        dose_before(&clear)?.before_foliage_mol_m2
    );
    let after = observed(&built)?;
    let full = built.site_light_exposure(before, end, point, None, || false)?;
    let summed = dose_before(&clear)?.before_foliage_mol_m2 + after.before_foliage_mol_m2;
    assert!((full.before_foliage_mol_m2 - summed).abs() < 1e-12);
    let built_ppfd = after.mean_before_foliage_ppfd_umol_m2_s;
    assert!(built_ppfd < open.mean_before_foliage_ppfd_umol_m2_s);
    assert!((built.seek(end)?.plants[0].sampled_ppfd.unwrap() - built_ppfd).abs() < 1e-10);
    Ok(())
}

#[test]
fn source_curve_preserves_measured_units_and_rejects_mixed_equations() -> Result<()> {
    let run = Run::from_json(PALMS)?;
    for p in run.direct_leaf_profiles() {
        let params = serde_json::to_value(p.response)?;
        let phi = params["quantum_yield_mol_co2_per_mol_photons"]
            .as_f64()
            .unwrap();
        let capacity = params["gross_capacity_umol_co2_m2_s"].as_f64().unwrap();
        let curve = p.effective_response()?;
        assert_eq!(
            curve.evaluate(0.)?.net_umol_co2_m2_s,
            -curve.dark_respiration()
        );
        let dim = f64::EPSILON * capacity / phi;
        assert!((curve.evaluate(dim)?.gross_umol_co2_m2_s / dim - phi).abs() < phi * 1e-12);
        assert_eq!(curve.evaluate(f64::MAX)?.gross_umol_co2_m2_s, capacity);
    }
    let mut doc: Value = serde_json::from_slice(PALMS)?;
    let params = doc["direct_leaf_profiles"][0]["response"].clone();
    let valid = |d: &Value| Run::from_json(&serde_json::to_vec(d).unwrap()).is_ok();
    doc["direct_leaf_profiles"][0]["response"]["curvature"] = json!(0.8);
    assert!(!valid(&doc));
    doc["direct_leaf_profiles"][0]["response"] = params;
    doc["direct_leaf_profiles"][0]["hypothesis"] = json!({
        "parent_manifest_sha256": run.manifest_hash()?,
        "trial": {"rationale": "change curve family", "response": doc["leaf_response"]}
    });
    assert!(!valid(&doc));
    Ok(())
}

#[test]
fn shade_transfer_assay_distinguishes_missing_support_from_no_pigment_change() -> Result<()> {
    use ecosim::botany::pigment::euterpe_transfer;
    let retained = euterpe_transfer(0.04)?.unwrap();
    assert_eq!(retained.chlorophyll_a_change_ug_per_mg_fresh, 0.);
    assert_eq!(retained.chlorophyll_b_change_ug_per_mg_fresh, 0.);
    for fraction in [0., 1.] {
        assert!(euterpe_transfer(fraction)?.is_none());
    }
    assert!(euterpe_transfer(f64::NAN).is_err());
    Ok(())
}
