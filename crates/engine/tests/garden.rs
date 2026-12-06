use ecosim::{Tick, garden::Garden};
const INPUT: &[u8] = include_bytes!("../../../data/garden.json");
const NOON: Tick = Tick(1718971200);

#[test]
fn garden_night_wall_and_water_balance() {
    let g = Garden::from_json(INPUT).unwrap();
    let midnight = g.frame(g.start()).unwrap();
    assert!(midnight.horizontal_ppfd.iter().all(|v| *v == 0.));
    assert_eq!(midnight.rain_m3, 0.);
    let frame = g.frame(NOON).unwrap();
    // Wall at north=4; north=5 is inside the shadow, north=7 is beyond it.
    assert!(frame.shadowed[12]);
    assert!(!frame.shadowed[17]);
    assert!(!frame.shadowed[7]);
    assert_eq!(frame.horizontal_ppfd[12], 120.);
    assert!(frame.horizontal_ppfd[17] > 120.);
    assert_eq!(frame.wind_toward_m_s, [1., -0.5]);
    assert_eq!(frame.rain_m3, 1.);
    assert!((frame.drainage_m3 - 0.2).abs() < 1e-14);
    assert!(frame.water_residual_m3.abs() < 1e-14 * frame.rain_m3);
    assert_eq!(frame.water_depth_m[0].0, 0.015);
    assert_eq!(frame.water_depth_m[2].0, 0.02);
    let half = g.frame(Tick(NOON.0 - 21600)).unwrap();
    assert_eq!(half.rain_m3, 0.5);
    let later = g.frame(Tick(NOON.0 + 3600)).unwrap();
    assert_eq!(later.water_depth_m, frame.water_depth_m);
    assert_eq!(
        g.frame(NOON).unwrap().horizontal_ppfd,
        frame.horizontal_ppfd
    );
    assert!(g.frame(g.end_exclusive()).is_err());
}
#[test]
fn weather_gaps_and_invalid_storage_fail() {
    let mut v: serde_json::Value = serde_json::from_slice(INPUT).unwrap();
    v["forcing"][1]["start"] = (NOON.0 + 1).into();
    assert!(Garden::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    v["forcing"][1]["start"] = NOON.0.into();
    v["initial_water_m"][0] = 0.1.into();
    assert!(Garden::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
}

#[test]
fn competing_demands_share_supply_and_replay_in_stable_order() {
    let g = Garden::from_json(INPUT).unwrap();
    let before = g.frame(Tick(NOON.0 - 1)).unwrap();
    assert!(before.uptake.is_empty());
    let frame = g.frame(NOON).unwrap();
    let tolerance = 0.08 * 1e-14;
    assert_eq!(frame.uptake.len(), 2);
    for (allocation, expected) in frame.uptake.iter().zip([0.08 * 2. / 3., 0.08 / 3.]) {
        assert!((allocation.received_m3 - expected).abs() < tolerance);
    }
    assert!(frame.water_depth_m[12].0 < tolerance);
    assert!((frame.uptake_m3 - 0.08).abs() < tolerance);
    let mut doc: serde_json::Value = serde_json::from_slice(INPUT).unwrap();
    doc["forcing"][1]["uptake"]
        .as_array_mut()
        .unwrap()
        .reverse();
    doc["forcing"][1]["rain_m"] = 0.01.into();
    let reordered = Garden::from_json(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let later = reordered.frame(Tick(NOON.0 + 21600)).unwrap();
    assert!((later.water_depth_m[12].0 - 0.005).abs() < tolerance);
    assert_eq!(later.uptake, frame.uptake);
    assert_eq!(
        reordered.frame(NOON).unwrap().water_depth_m,
        frame.water_depth_m
    );
    assert!(later.water_residual_m3.abs() < 1e-14 * later.rain_m3);
}

#[test]
fn old_inputs_and_supply_limits() {
    let mut doc: serde_json::Value = serde_json::from_slice(INPUT).unwrap();
    let forcing = &mut doc["forcing"][1];
    forcing["uptake"][0]["requested_m3"] = 0.01.into();
    forcing["uptake"][1]["cell"] = 13.into();
    let frame = Garden::from_json(&serde_json::to_vec(&doc).unwrap())
        .unwrap()
        .frame(NOON)
        .unwrap();
    assert!(frame.uptake.iter().all(|g| g.received_m3 == g.requested_m3));
    doc["forcing"][1]["uptake"][1]["plant"] = 1.into();
    assert!(Garden::from_json(&serde_json::to_vec(&doc).unwrap()).is_err());
    doc["forcing"][1].as_object_mut().unwrap().remove("uptake");
    let no_uptake = Garden::from_json(&serde_json::to_vec(&doc).unwrap())
        .unwrap()
        .frame(NOON)
        .unwrap();
    assert_eq!(no_uptake.water_depth_m[12].0, 0.02);
    assert!(no_uptake.uptake.is_empty());
}

#[test]
fn instantaneous_fields_match_standalone_observations_through_the_closing_boundary()
-> ecosim::Result<()> {
    let mut doc: serde_json::Value = serde_json::from_slice(INPUT)?;
    doc["forcing"][1]["air"] = serde_json::json!({"dry_bulb_k":295., "relative_humidity":0.6});
    doc["forcing"][1]["global_shortwave_w_m2"] = 450.into();
    let g = Garden::from_json(&serde_json::to_vec(&doc)?)?;
    for at in [g.start(), Tick(NOON.0 - 1), NOON, g.end_exclusive()] {
        let full = g.boundary_frame(at)?;
        let fields = g.light_weather_at_boundary(at)?;
        assert_eq!(full.horizontal_ppfd, fields.horizontal_ppfd);
        assert_eq!(full.shadowed, fields.shadowed);
        assert_eq!(
            full.wind_toward_m_s,
            [
                fields.interval.wind_east_m_s,
                fields.interval.wind_north_m_s
            ]
        );
        assert_eq!(full.rain_rate_m_s, fields.rain_rate_m_s);
        assert_eq!(
            [
                full.sun.east,
                full.sun.north,
                full.sun.up,
                full.sun.geometric_daylight_hours
            ],
            [
                fields.sun.east,
                fields.sun.north,
                fields.sun.up,
                fields.sun.geometric_daylight_hours
            ]
        );
        assert_eq!(
            full.global_shortwave_w_m2,
            fields.interval.global_shortwave_w_m2
        );
        assert_eq!(
            full.air.map(|a| (a.dry_bulb_k, a.relative_humidity)),
            fields
                .interval
                .air
                .map(|a| (a.dry_bulb_k, a.relative_humidity))
        );
        assert_eq!(
            full.vapour_pressure.map(|p| p.deficit_pa),
            fields.vapour_pressure.map(|p| p.deficit_pa)
        );
    }
    for at in [Tick(g.start().0 - 1), Tick(g.end_exclusive().0 + 1)] {
        assert!(g.light_weather_at_boundary(at).is_err());
    }
    let mut samples = 0;
    assert!(matches!(
        g.light_weather_at_boundary_interruptible(NOON, || {
            samples += 1;
            samples > 5
        }),
        Err(ecosim::Error::Cancelled)
    ));
    assert_eq!(
        g.light_weather_at_boundary(NOON)?.horizontal_ppfd,
        g.frame(NOON)?.horizontal_ppfd
    );
    // Prior rainfall can overflow the standalone budget. It has no bearing
    // on the noon shadow, air or wind in the current interval.
    doc["forcing"][0]["rain_m"] = f64::MAX.into();
    let g = Garden::from_json(&serde_json::to_vec(&doc)?)?;
    assert!(g.boundary_frame(NOON).is_err());
    let fields = g.light_weather_at_boundary(NOON)?;
    assert_eq!(
        [
            fields.interval.wind_east_m_s,
            fields.interval.wind_north_m_s
        ],
        [1., -0.5]
    );
    Ok(())
}

#[test]
fn horizontal_sensor_pairs_keep_open_and_shaded_light_in_the_sensor_plane() -> ecosim::Result<()> {
    use serde_json::json;
    let mut scene: serde_json::Value = serde_json::from_slice(INPUT)?;
    for f in scene["forcing"].as_array_mut().unwrap() {
        f.as_object_mut().unwrap().remove("direct_normal_ppfd");
        f["total_horizontal_ppfd"] = json!(500.);
    }
    let load = |d: &serde_json::Value| Garden::from_json(&serde_json::to_vec(d)?);
    let g = load(&scene)?;
    for at in [NOON, Tick(NOON.0 + 7200)] {
        let frame = g.frame(at)?;
        for (value, shaded) in frame.horizontal_ppfd.iter().zip(&frame.shadowed) {
            assert_eq!(*value, if *shaded { 120. } else { 500. });
        }
    }
    assert!(g.frame(g.start())?.horizontal_ppfd.iter().all(|v| *v == 0.));
    let interval = g.weather_at_boundary(NOON)?;
    assert_eq!(interval.total_horizontal_ppfd, Some(500.));
    assert_eq!(interval.direct_normal_ppfd, None);
    for (key, value) in [
        ("direct_normal_ppfd", json!(0)),
        ("total_horizontal_ppfd", json!(100.)),
        ("diffuse_horizontal_ppfd", json!(-1)),
        ("direct_normal_ppfd", json!(null)),
    ] {
        let mut invalid = scene.clone();
        invalid["forcing"][1][key] = value;
        assert!(load(&invalid).is_err());
    }
    scene["forcing"][1]
        .as_object_mut()
        .unwrap()
        .remove("total_horizontal_ppfd");
    assert!(load(&scene).is_err());
    Ok(())
}

#[test]
fn missing_diffuse_is_reported_and_positive_total_needs_a_split_for_solid_shade()
-> ecosim::Result<()> {
    use serde_json::{Value, json};
    let scene: Value = serde_json::from_slice(include_bytes!("../../../data/site-geometry.json"))?;
    let mut env = scene["environment"].clone();
    let f = env["forcing"][0].as_object_mut().unwrap();
    f.remove("diffuse_horizontal_ppfd");
    f.remove("direct_normal_ppfd");
    f.insert("total_horizontal_ppfd".into(), json!(800.));
    let load = |d: &Value| Garden::from_json(&serde_json::to_vec(d)?);
    assert!(load(&env).is_err());
    env["geometry"]["buildings"] = json!([]);
    assert!(load(&env).is_err()); // Ridge without a building.
    env["geometry"]["terrain"]["vertex_up_m"] = json!(vec![0.3; 6]);
    let g = load(&env)?;
    assert_eq!(g.weather_at_boundary(NOON)?.diffuse_horizontal_ppfd, None);
    assert_eq!(g.frame(NOON)?.horizontal_ppfd, vec![800.; 2]);
    env["wall"] = json!({"west_m":0,"east_m":2,"north_m":0.5,"height_m":1});
    assert!(load(&env).is_err());
    env["forcing"][0]["total_horizontal_ppfd"] = json!(0.);
    assert!(
        load(&env)?
            .frame(NOON)?
            .horizontal_ppfd
            .iter()
            .all(|v| *v == 0.)
    );
    Ok(())
}

#[test]
fn weather_coverage_weights_unequal_intervals_and_merges_adjacent_gaps() {
    use serde_json::{Value, json};
    let mut doc: Value = serde_json::from_slice(INPUT).unwrap();
    let template = doc["forcing"][0].clone();
    let mut start = NOON.0;
    let mut rows = Vec::new();
    for (duration, air) in [
        (2, json!({"dry_bulb_k":285.})),
        (3, Value::Null),
        (1, json!({"dry_bulb_k":285.,"relative_humidity":0.})),
        (5, json!({"relative_humidity":1.})),
    ] {
        let mut row = template.clone();
        row["start"] = start.into();
        start += duration;
        row["end"] = start.into();
        row["air"] = air;
        rows.push(row);
    }
    doc["forcing"] = rows.into();
    let garden = Garden::from_json(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let coverage = garden.weather_coverage();
    let deficit = &coverage["air_vpd_pa"];
    assert_eq!(
        (
            deficit.available_seconds,
            deficit.missing_seconds,
            deficit.missing_spans
        ),
        (1, 10, 2)
    );
    assert_eq!(deficit.longest_gap_utc, Some([NOON, Tick(NOON.0 + 5)]));
    assert_eq!(coverage["air.dry_bulb_k"].available_seconds, 3);
    assert_eq!(coverage["air.relative_humidity"].available_seconds, 6);
    assert_eq!(coverage["global_shortwave_w_m2"].missing_seconds, 11);
    let at = |offset| garden.weather_at_boundary(Tick(NOON.0 + offset)).unwrap();
    assert!(at(0).vapour_pressure().unwrap().is_none());
    assert!(at(5).vapour_pressure().unwrap().unwrap().deficit_pa > 0.);
    assert_eq!(at(11).air.unwrap().relative_humidity, Some(1.));
    assert!(at(11).vapour_pressure().unwrap().is_none());
    for invalid in [
        json!({}),
        json!({"dry_bulb_k":null}),
        json!({"dry_bulb_k":0.}),
        json!({"relative_humidity":1.01}),
    ] {
        doc["forcing"][0]["air"] = invalid;
        assert!(Garden::from_json(&serde_json::to_vec(&doc).unwrap()).is_err());
    }
}

#[test]
fn wind_rose_keeps_speed_direction_time_and_rain_paired_on_clipped_intervals() -> ecosim::Result<()>
{
    use serde_json::{Value, json};
    let mut doc: Value = serde_json::from_slice(INPUT)?;
    let base = doc["forcing"][0].clone();
    let mut at = NOON.0;
    let mut rows = Vec::new();
    // North (exactly 2 m/s), calm, southwest (exactly 5 m/s), west.
    for (seconds, east, north, rain) in [
        (20, 0., -2., 0.002),
        (15, -0., 0., 0.003),
        (30, 3., 4., 0.006),
        (5, 1., 0., 0.),
    ] {
        let mut row = base.clone();
        row["start"] = at.into();
        at += seconds;
        row["end"] = at.into();
        row["wind_east_m_s"] = east.into();
        row["wind_north_m_s"] = north.into();
        row["rain_m"] = rain.into();
        rows.push(row);
    }
    doc["forcing"] = json!(rows);
    let g = Garden::from_json(&serde_json::to_vec(&doc)?)?;
    let rose = g.wind_rose(Tick(NOON.0 + 5), Tick(NOON.0 + 50))?;
    assert_eq!(rose.sectors[0].seconds_by_speed, [0, 15, 0]);
    assert_eq!(rose.sectors[5].seconds_by_speed, [0, 0, 15]);
    assert_eq!(rose.calm_seconds, 15);
    assert_eq!(rose.calm_rain_m, 0.003);
    assert_eq!(rose.sectors[0].rain_m, 0.0015);
    assert_eq!(rose.sectors[5].rain_m, 0.003);
    let full = g.wind_rose(g.start(), g.end_exclusive())?;
    assert_eq!(full.sectors[6].seconds_by_speed, [5, 0, 0]);
    assert_eq!(
        full.sectors
            .iter()
            .flat_map(|s| s.seconds_by_speed)
            .sum::<i64>()
            + full.calm_seconds,
        70
    );
    assert!(
        (full.sectors.iter().map(|s| s.rain_m).sum::<f64>() + full.calm_rain_m - 0.011).abs()
            < 1e-15
    );
    for (a, b) in [(0, 0), (1, 0), (-1, 30), (0, 71), (70, 71)] {
        assert!(g.wind_rose(Tick(NOON.0 + a), Tick(NOON.0 + b)).is_err());
    }
    Ok(())
}

#[test]
fn weather_timeline_conserves_partial_depth_and_energy_with_missing_sensors() -> ecosim::Result<()>
{
    use serde_json::{Value, json};
    let mut doc: Value = serde_json::from_slice(INPUT)?;
    let mut a = doc["forcing"][0].clone();
    a["start"] = NOON.0.into();
    a["end"] = (NOON.0 + 5).into();
    a["rain_m"] = json!(0.005);
    a["global_shortwave_w_m2"] = json!(25.);
    a["wind_east_m_s"] = json!(1.);
    a["wind_north_m_s"] = json!(0.);
    let mut b = a.clone();
    b["start"] = a["end"].clone();
    b["end"] = (NOON.0 + 16).into();
    b["rain_m"] = json!(0.022);
    b["wind_east_m_s"] = json!(-3.);
    b["total_horizontal_ppfd"] = json!(250.);
    b.as_object_mut().unwrap().remove("global_shortwave_w_m2");
    b.as_object_mut().unwrap().remove("direct_normal_ppfd");
    doc["forcing"] = json!([a, b]);
    let g = Garden::from_json(&serde_json::to_vec(&doc)?)?;
    let start = Tick(NOON.0 + 2);
    let end = Tick(NOON.0 + 15);
    let bins = g.weather_timeline(start, end, 3)?;
    assert_eq!(
        bins.iter().map(|b| b.end.0 - b.start.0).collect::<Vec<_>>(),
        [4, 4, 5]
    );
    assert_eq!(bins[0].start, start);
    assert_eq!(bins[2].end, end);
    assert_eq!(bins[0].end, bins[1].start);
    assert_eq!(bins[1].end, bins[2].start);
    assert_eq!(bins[0].mean_wind_speed_m_s, 1.5);
    assert!((bins.iter().map(|b| b.rain_m).sum::<f64>() - 0.023).abs() < 1e-15);
    assert_eq!(bins[0].shortwave_j_m2.available_seconds, 3);
    assert_eq!(bins[0].shortwave_j_m2.integral, 75.);
    assert_eq!(bins[1].shortwave_j_m2.available_seconds, 0);
    assert_eq!(bins[0].total_horizontal_photons_mol_m2.available_seconds, 1);
    assert!(
        (bins
            .iter()
            .map(|b| b.total_horizontal_photons_mol_m2.integral)
            .sum::<f64>()
            - 0.0025)
            .abs()
            < 1e-15
    );
    let single = g.weather_timeline(start, end, 1)?;
    assert_eq!(single[0].shortwave_j_m2.integral, 75.);
    for count in [0, 14, 513] {
        assert!(g.weather_timeline(start, end, count).is_err());
    }
    Ok(())
}

#[test]
fn timeline_air_means_respect_individual_coverage_and_original_pressure_pairs() -> ecosim::Result<()>
{
    use ecosim::weather::Air;
    use serde_json::{Value, json};
    let mut doc: Value = serde_json::from_slice(INPUT)?;
    let template = doc["forcing"][0].clone();
    let mut start = NOON.0;
    let mut rows = vec![];
    for (seconds, measurement) in [
        (5, json!({"dry_bulb_k":273.15,"relative_humidity":1.})),
        (10, json!({"dry_bulb_k":303.15,"relative_humidity":0.25})),
        (15, json!({"relative_humidity":0.95})),
        (20, json!({"dry_bulb_k":283.15})),
    ] {
        let mut row = template.clone();
        row["start"] = start.into();
        start += seconds;
        row["end"] = start.into();
        row["air"] = measurement;
        rows.push(row);
    }
    doc["forcing"] = json!(rows);
    let g = Garden::from_json(&serde_json::to_vec(&doc)?)?;
    let bins = g.weather_timeline(NOON, Tick(start), 1)?;
    let b = &bins[0];
    assert_eq!(b.dry_bulb_k.available_seconds, 35);
    assert_eq!(b.relative_humidity.available_seconds, 30);
    assert_eq!(b.air_vpd_pa.available_seconds, 15);
    assert!((b.dry_bulb_k.mean.unwrap() - (273.15 + 500. / 35.)).abs() < 1e-12);
    assert!((b.relative_humidity.mean.unwrap() - 21.75 / 30.).abs() < 1e-12);
    let warm = Air {
        dry_bulb_k: 303.15,
        relative_humidity: 0.25,
    }
    .pressures()?
    .deficit_pa;
    assert!((b.air_vpd_pa.mean.unwrap() - warm * 10. / 15.).abs() < 1e-12);
    let missing = g.weather_timeline(Tick(start - 20), Tick(start), 1)?;
    assert_eq!(missing[0].air_vpd_pa.mean, None);
    assert_eq!(missing[0].relative_humidity.mean, None);
    Ok(())
}
