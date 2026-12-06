use ecosim::{Metres, Result, Tick, garden::Garden, living::Run};
use serde_json::{Value, json};

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-12, "{a} versus {b}");
}

#[test]
fn held_exposure_agrees_with_forcing_and_leaf_allocation_through_dawn() -> Result<()> {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    let start = Tick(1718928000);
    let end = Tick(start.0 + 6 * 3600);
    scene["events"] = json!([]);
    scene["environment"].as_object_mut().unwrap().remove("wall");
    scene["environment"]["forcing"] = json!([{"start":start,"end":end,"total_horizontal_ppfd":80.,"ppfd_timing":"held_horizontal","rain_m":0.,"wind_east_m_s":0.,"wind_north_m_s":0.}]);
    for step in [900, 3600] {
        scene["step_seconds"] = json!(step);
        let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
        assert!(run.garden().light_weather_at_boundary(start)?.sun.up < 0.);
        assert!(run.garden().light_weather_at_boundary(end)?.sun.up > 0.);
        let exposure = run.crown_exposure(end, Metres(0.5), Metres(0.5), &[Metres(10.)])?;
        let forcing = run.garden().weather_timeline(start, end, 1)?;
        let site =
            run.site_light_exposure(start, end, [0.5, 0.5, 0.].map(Metres), Some(111), || false)?;
        near(
            site.before_foliage_mol_m2,
            forcing[0].total_horizontal_photons_mol_m2.integral,
        );
        assert!(site.before_foliage_components.is_none());
        assert_eq!(site.solid_shadow_seconds, 0);
        assert!((1..end.0 - start.0).contains(&site.geometric_daylight_seconds));
        near(exposure.open_mol_m2, 1.728);
        near(
            exposure.open_mol_m2,
            forcing[0].total_horizontal_photons_mol_m2.integral,
        );
        near(exposure.readings[0].received_mol_m2, exposure.open_mol_m2);
        let night = run.seek(Tick(start.0 + step))?;
        assert!(
            night
                .plants
                .iter()
                .any(|p| p.sampled_ppfd.is_some_and(|v| v > 0.))
        );
        assert!(night.budget.assimilation_mol_c > 0.);
        let last = run.seek(end)?;
        near(last.photons.as_ref().unwrap().incident_mol, 2. * 1.728);
        let hash = last.hash()?;
        let file = tempfile::NamedTempFile::new()?;
        run.save(file.path())?;
        assert_eq!(Run::load(file.path())?.state().hash()?, hash);
    }
    scene["environment"]["forcing"][0]
        .as_object_mut()
        .unwrap()
        .remove("ppfd_timing");
    let mut default_timing = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let mid = Tick(start.0 + 3600);
    assert_eq!(default_timing.seek(mid)?.budget.assimilation_mol_c, 0.);
    Ok(())
}

#[test]
fn receiver_integrates_only_observed_seconds_on_each_side_of_a_forcing_change() -> Result<()> {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    scene["events"] = json!([]);
    scene["environment"].as_object_mut().unwrap().remove("wall");
    let start = scene["environment"]["forcing"][0]["start"]
        .as_i64()
        .unwrap();
    let step = scene["step_seconds"].as_i64().unwrap();
    let change = start + step;
    let interval = |a, b, light: f64| {
        json!({"start":a,"end":b,"total_horizontal_ppfd":light,
        "ppfd_timing":"held_horizontal","rain_m":0.,"wind_east_m_s":0.,"wind_north_m_s":0.})
    };
    let (early, late) = (80., 200.);
    scene["environment"]["forcing"] = json!([
        interval(start, change, early),
        interval(change, change + step, late)
    ]);
    let run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let (leading, trailing) = (step / 4, step / 2);
    for sample in [step, step / 7] {
        let report = run.site_light_exposure(
            Tick(change - leading),
            Tick(change + trailing),
            [0.5, 0.5, 0.].map(Metres),
            Some(sample),
            || false,
        )?;
        let expected = (early * leading as f64 + late * trailing as f64) * 1e-6;
        near(report.before_foliage_mol_m2, expected);
        near(report.open_horizontal_mol_m2, expected);
        let mean = (early * leading as f64 + late * trailing as f64) / (leading + trailing) as f64;
        near(report.mean_before_foliage_ppfd_umol_m2_s, mean);
        near(report.mean_open_horizontal_ppfd_umol_m2_s, mean);
    }
    Ok(())
}

#[test]
fn directional_beam_uses_sun_while_held_diffuse_light_reaches_the_shadow() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(include_bytes!("../../../data/garden.json"))?;
    for row in scene["forcing"].as_array_mut().unwrap() {
        row["ppfd_timing"] = json!("held_horizontal");
        row["diffuse_horizontal_ppfd"] = json!(12.);
        row["direct_normal_ppfd"] = json!(500.);
    }
    let load = |v: &Value| Garden::from_json(&serde_json::to_vec(v)?);
    let garden = load(&scene)?;
    let night = garden.frame(garden.start())?;
    assert!(night.sun.up < 0. && night.horizontal_ppfd.iter().all(|v| *v == 12.));
    let day = garden.frame(Tick(1718971200))?;
    assert!(day.shadowed.iter().any(|b| *b));
    for (shade, ppfd) in day.shadowed.iter().zip(day.horizontal_ppfd) {
        near(ppfd, if *shade { 12. } else { 12. + 500. * day.sun.up });
    }
    let first = &mut scene["forcing"][0];
    first.as_object_mut().unwrap().remove("direct_normal_ppfd");
    first["total_horizontal_ppfd"] = json!(20.);
    assert!(load(&scene).is_err());
    scene["forcing"][0]["total_horizontal_ppfd"] = json!(12.);
    assert!(load(&scene).is_ok());
    scene["forcing"][0]["ppfd_timing"] = json!("unknown");
    assert!(load(&scene).is_err());
    Ok(())
}

#[test]
fn timeline_counts_time_support_at_the_actual_policy_change() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(include_bytes!("../../../data/garden.json"))?;
    scene.as_object_mut().unwrap().remove("wall");
    let start = 1718928000;
    let interval = |a: i64, b: i64| json!({"start":a,"end":b,"total_horizontal_ppfd":100.,"rain_m":0.,"wind_east_m_s":0.,"wind_north_m_s":0.});
    let first = interval(start, start + 120);
    let mut second = interval(start + 120, start + 300);
    second["ppfd_timing"] = json!("held_horizontal");
    scene["forcing"] = json!([first, second]);
    let g = Garden::from_json(&serde_json::to_vec(&scene)?)?;
    let bins = g.weather_timeline(Tick(start), Tick(start + 300), 2)?;
    assert_eq!(
        bins.iter()
            .map(|b| b.held_total_horizontal_seconds)
            .collect::<Vec<_>>(),
        [30, 150]
    );
    near(bins[0].total_horizontal_photons_mol_m2.integral, 0.015);
    assert_eq!(g.frame(Tick(start + 119))?.horizontal_ppfd[0], 0.);
    assert_eq!(g.frame(Tick(start + 120))?.horizontal_ppfd[0], 100.);
    Ok(())
}
