use ecosim::{Result, living::Run};
use serde_json::{Value, json};

const SOURCE: &[u8] = include_bytes!("../../../data/site-geometry.json");

#[test]
fn site_geometry_changes_direct_light_and_living_flux_under_identical_forcing() -> Result<()> {
    let mut run = Run::from_json(SOURCE)?;
    let mut doc: Value = serde_json::from_slice(SOURCE)?;
    doc["environment"]["geometry"]["buildings"] = json!([]);
    let mut terrain_only = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let origin = run.garden().start();
    let frame = run.garden().frame(origin)?;
    assert_eq!(frame.shadowed, vec![true, false]);
    assert_eq!(frame.horizontal_ppfd[0], 120.);
    assert!(frame.horizontal_ppfd[1] > 120.);
    assert_eq!(
        terrain_only.garden().frame(origin)?.shadowed,
        vec![false, false]
    );
    let end = run.garden().end_exclusive();
    let clear = terrain_only.seek(end)?;
    let closing = run.seek(end)?;
    assert_eq!(closing.plants[0].ground_up_m, Some(0.3));
    assert!(closing.plants[0].received_m3 < clear.plants[0].received_m3);
    assert_eq!(closing.plants[1].received_m3, clear.plants[1].received_m3);
    assert!(closing.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = closing.hash()?;
    run.seek(origin)?;
    assert_eq!(run.seek(end)?.hash()?, hash);
    Ok(())
}

#[test]
fn a_moving_building_shadow_distinguishes_trees_in_the_same_soil_cell() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(SOURCE)?;
    let env = &mut doc["environment"];
    env["grid"] = json!({"columns": 1, "rows": 1, "width_m": 2.});
    env["capacity_m"] = json!([0.01]);
    env["initial_water_m"] = env["capacity_m"].clone();
    env["geometry"].as_object_mut().unwrap().remove("terrain");
    let lower = &mut doc["soil_profile"]["lower"][0];
    lower["capacity_m"] = json!([0.02]);
    lower["initial_water_m"] = json!([0.004]);
    let mut built = Run::from_json(&serde_json::to_vec(&doc)?)?;
    doc["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    let mut open = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let start = built.garden().start();
    let first = ecosim::Tick(built.garden().start().0 + built.step_seconds());
    let point = [0.5, 0.5, 0.3].map(ecosim::Metres);
    let light = built.site_light_exposure(start, first, point, None, || false)?;
    assert_eq!(light.solid_shadow_seconds, light.geometric_daylight_seconds);
    assert_eq!(light.solid_shadow_seconds, built.step_seconds());
    assert!(light.before_foliage_mol_m2 < light.open_horizontal_mol_m2);
    assert!(matches!(
        built.site_light_exposure(start, first, point, None, || true),
        Err(ecosim::Error::Cancelled)
    ));
    assert_eq!(built.state().at, start);
    let exposed = &open.seek(first)?.plants;
    let pair = &built.seek(first)?.plants;
    assert_eq!(pair[0].cell, pair[1].cell);
    assert_eq!(exposed[0].sampled_ppfd, exposed[1].sampled_ppfd);
    assert!(pair[0].sampled_ppfd.unwrap() < exposed[0].sampled_ppfd.unwrap());
    assert_eq!(pair[1].sampled_ppfd, exposed[1].sampled_ppfd);
    let to_mol = (first.0 - start.0) as f64 * 1e-6;
    assert_eq!(
        pair[0].sampled_ppfd.unwrap() * to_mol,
        light.before_foliage_mol_m2
    );
    assert_eq!(
        exposed[0].sampled_ppfd.unwrap() * to_mol,
        light.open_horizontal_mol_m2
    );
    let end = built.garden().end_exclusive();
    let exposed = &open.seek(end)?.plants;
    let pair = &built.seek(end)?.plants;
    assert!(pair[1].sampled_ppfd.unwrap() < exposed[1].sampled_ppfd.unwrap());
    assert!(pair[0].received_m3 < pair[1].received_m3);
    assert_eq!(exposed[0].received_m3, exposed[1].received_m3);
    Ok(())
}

#[test]
fn finer_site_samples_reproduce_a_finer_clock_without_replaying_biology() -> Result<()> {
    use ecosim::Metres;
    let coarse = Run::from_json(SOURCE)?;
    let mut doc: Value = serde_json::from_slice(SOURCE)?;
    doc["step_seconds"] = json!(60);
    let fine = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let start = coarse.garden().start();
    let end = coarse.garden().end_exclusive();
    let point = [1.5, 0.5, 0.3].map(Metres);
    let native = coarse.site_light_exposure(start, end, point, None, || false)?;
    let refined =
        coarse.site_light_exposure(start, end, point, Some(fine.step_seconds()), || false)?;
    let reference = fine.site_light_exposure(start, end, point, None, || false)?;
    assert!(refined.solid_shadow_seconds > native.solid_shadow_seconds);
    assert_eq!(refined.solid_shadow_seconds, reference.solid_shadow_seconds);
    assert_eq!(
        refined.before_foliage_mol_m2,
        reference.before_foliage_mol_m2
    );
    assert_eq!(refined.scenario_sha256, native.scenario_sha256);
    assert_eq!(coarse.state().at, start);
    assert!(
        coarse
            .site_light_exposure(start, end, point, Some(0), || false)
            .is_err()
    );
    let outside = [
        coarse.garden().grid().width_m.0 * f64::from(coarse.garden().grid().columns),
        0.,
        0.,
    ]
    .map(Metres);
    assert!(
        coarse
            .site_light_exposure(start, end, outside, None, || false)
            .is_err()
    );
    Ok(())
}

#[test]
fn invalid_geometry_and_elevation_extent_are_rejected() -> Result<()> {
    let original: Value = serde_json::from_slice(SOURCE)?;
    for (path, value) in [
        ("/environment/geometry/terrain/grid/width_m", json!(2.)),
        (
            "/environment/geometry/terrain/vertex_up_m",
            json!([0, 1, 2]),
        ),
        (
            "/environment/geometry/buildings/0/max_enu_m",
            json!([0, 0, 0]),
        ),
        ("/environment/geometry/provenance", json!("")),
    ] {
        let mut doc = original.clone();
        *doc.pointer_mut(path).unwrap() = value;
        assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
    }
    Ok(())
}

#[test]
fn horizontal_sky_view_matches_published_canyon_and_open_rooftop() -> Result<()> {
    // Chen et al., Table I. Two 20 m walls, 40 m apart, 2 km along the street.
    let mut doc: Value = serde_json::from_slice(SOURCE)?;
    let geometry = &mut doc["environment"]["geometry"];
    geometry.as_object_mut().unwrap().remove("terrain");
    geometry["buildings"] = json!([
        {"min_enu_m":[-20.,-999.5,0.],"max_enu_m":[-19.,1000.5,20.]},
        {"min_enu_m":[21.,-999.5,0.],"max_enu_m":[22.,1000.5,20.]}
    ]);
    let run = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let ground = [1., 0.5, 0.].map(ecosim::Metres);
    let roof_level = [1., 0.5, 20.].map(ecosim::Metres);
    for (sectors, bands) in [(360, 128), (720, 256)] {
        let report = run.garden().sky_view(ground, sectors, bands, || false)?;
        // Half a projected-elevation band bounds midpoint error per skyline direction.
        // Street ends and azimuth sampling contribute to the difference as well.
        assert!(
            (report.horizontal_sky_view_factor - std::f64::consts::FRAC_1_SQRT_2).abs()
                < 0.5 / f64::from(bands)
        );
    }
    let open = run.garden().sky_view(roof_level, 24, 16, || false)?;
    assert_eq!(open.visible_rays, open.total_rays);
    assert!(
        run.garden()
            .sky_view(ground, u32::MAX, 2, || false)
            .is_err()
    );
    assert!(matches!(
        run.garden().sky_view(ground, 120, 256, || true),
        Err(ecosim::Error::Cancelled)
    ));
    Ok(())
}

#[test]
fn an_elevated_roof_leaves_sky_visible_under_its_edges() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(SOURCE)?;
    let geometry = &mut doc["environment"]["geometry"];
    geometry.as_object_mut().unwrap().remove("terrain");
    geometry["buildings"] = json!([{"min_enu_m":[0.,0.,1.],"max_enu_m":[1.,1.,2.]}]);
    let run = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let factor = |h| -> Result<f64> {
        let point = [0.5, 0.5, h].map(ecosim::Metres);
        Ok(run
            .garden()
            .sky_view(point, 180, 128, || false)?
            .horizontal_sky_view_factor)
    };
    assert!(factor(0.)? < 1.);
    assert!(factor(0.)? > factor(0.5)?);
    assert!(factor(0.5)? > 0.);
    assert_eq!(factor(1.5)?, 0.);
    assert_eq!(factor(2.)?, 1.);
    Ok(())
}

#[test]
fn target_visibility_matches_doorway_reference_and_separates_solids_from_crowns() -> Result<()> {
    use ecosim::{
        Tick,
        living::{Run, SIGHTLINE_FORMAT, SightlineTarget},
        uptake::PlantId,
    };

    let base_door = |include_plants| SightlineTarget {
        eye_enu_m: [6.0, 15.0, 1.6],
        target_center_enu_m: [6.0, 30.0, 1.0],
        target_right_axis: [1.0, 0.0, 0.0],
        target_up_axis: [0.0, 0.0, 1.0],
        width_m: 2.0,
        height_m: 2.0,
        samples_u: 100,
        samples_v: 100,
        include_plants,
        omit_plants: vec![],
        extinction: 0.5,
    };

    // Part 1: Exact analytic doorway screen poses (Crown Position Protocol B).
    let courtyard: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/courtyard-july.json"))?;
    for (centre_east, north_min, expected_vis) in [
        (5.0, 22.45, 1.0),
        (5.5, 22.45, 0.5),
        (6.0, 22.45, 0.0),
        (6.5, 22.45, 0.5),
        (7.0, 22.45, 1.0),
        (6.0, 31.0, 1.0), // Behind north facade: must not occlude.
    ] {
        let mut s = courtyard.clone();
        s["environment"]["geometry"]["buildings"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "min_enu_m": [centre_east - 0.5, north_min, 0.8],
                "max_enu_m": [centre_east + 0.5, north_min + 0.1, 1.8]
            }));
        let run = Run::from_json(&serde_json::to_vec(&s)?)?;
        let hash_before = run.state().hash()?;
        let vis = run.target_visibility(&base_door(false), || false)?;
        assert_eq!(vis.format, SIGHTLINE_FORMAT);
        assert_eq!(vis.state_sha256, hash_before);
        assert_eq!(
            vis.visible_rays + vis.solid_blocked_rays + vis.plant_blocked_rays,
            vis.total_rays
        );
        assert!(
            (vis.visible_fraction - expected_vis).abs() <= 0.01,
            "centre {centre_east}, north {north_min}: got {}, expected {expected_vis}",
            vis.visible_fraction
        );
    }

    // Part 2: Surveyed crown ellipsoid screening vs defoliated trunk-only vs omitted plant.
    let mut s = courtyard;
    let mut tree = s["plants"][0].clone();
    tree["id"] = serde_json::json!(1);
    tree["form"] = serde_json::json!("tree");
    tree["east_m"] = serde_json::json!(6.0);
    tree["north_m"] = serde_json::json!(22.5);
    tree["height_m"] = serde_json::json!(4.0);
    tree["crown_survey"] = serde_json::json!({
        "taxon": "Handroanthus chrysotrichus",
        "source": "Synthetic courtyard sightline check",
        "north_m": 1.2,
        "east_m": 1.2,
        "south_m": 1.2,
        "west_m": 1.2,
        "clearance_m": 1.0
    });
    s["plants"] = serde_json::json!([tree]);
    let start = s["environment"]["forcing"][0]["start"].as_i64().unwrap();
    s["events"] = serde_json::json!([
        {"at": start + 3600, "sequence": 1, "action": {"kind": "shed_leaves", "plant": 1, "fraction": 1.0}}
    ]);
    let mut run = Run::from_json(&serde_json::to_vec(&s)?)?;
    let foliated = run.target_visibility(&base_door(true), || false)?;
    assert_eq!(foliated.solid_blocked_rays, 0);
    assert!(foliated.plant_blocked_fraction > 0.30);
    assert_eq!(foliated.plant_contributions.len(), 1);
    assert_eq!(
        foliated.plant_contributions[0].geometry_basis,
        "crown_survey_ellipsoid"
    );
    assert_eq!(
        foliated.plant_contributions[0].exclusive_rays,
        foliated.plant_blocked_rays
    );

    // Omitting plant 1 leaves the doorway completely visible.
    let mut omitted_query = base_door(true);
    omitted_query.omit_plants = vec![PlantId(1)];
    let omitted = run.target_visibility(&omitted_query, || false)?;
    assert_eq!(omitted.visible_fraction, 1.0);
    assert!(omitted.plant_contributions.is_empty());

    // After total leaf shedding, only the thin trunk remains in the sightline.
    run.seek(Tick(start + 3600))?;
    let bare = run.target_visibility(&base_door(true), || false)?;
    assert!(bare.visible_fraction > foliated.visible_fraction + 0.25);
    assert!(bare.plant_blocked_fraction > 0.0 && bare.plant_blocked_fraction < 0.15);
    // Optical porosity lies strictly between opaque crown envelope and bare trunk-only view.
    assert!(foliated.porous_visible_fraction > foliated.visible_fraction);
    assert!(foliated.porous_visible_fraction <= bare.visible_fraction + 1e-9);
    assert!((bare.porous_visible_fraction - bare.visible_fraction).abs() < 1e-12);
    assert!(foliated.plant_contributions[0].leaf_area_density_m2_m3 > 0.0);
    assert!(foliated.plant_contributions[0].mean_chord_m > 0.5);
    assert!((0.0..1.0).contains(&foliated.plant_contributions[0].mean_crown_transmittance));

    // Analytic Beer-Lambert check: ray offset 0.5 m east of stem at z = 2.5 m through r = 1.5 m sphere.
    let mut sphere_s: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/courtyard-july.json"))?;
    let mut sp = sphere_s["plants"][0].clone();
    sp["id"] = serde_json::json!(1);
    sp["form"] = serde_json::json!("tree");
    sp["east_m"] = serde_json::json!(6.0);
    sp["north_m"] = serde_json::json!(22.5);
    sp["height_m"] = serde_json::json!(4.0);
    sp["crown_survey"] = serde_json::json!({
        "taxon": "Handroanthus chrysotrichus",
        "source": "Analytic porosity test",
        "north_m": 1.5,
        "east_m": 1.5,
        "south_m": 1.5,
        "west_m": 1.5,
        "clearance_m": 1.0
    });
    sphere_s["plants"] = serde_json::json!([sp]);
    sphere_s["events"] = serde_json::json!([]);
    let sphere_run = Run::from_json(&serde_json::to_vec(&sphere_s)?)?;
    let leaf_area = sphere_run.state().plants[0].leaf_area_m2;
    let vol = (4.0 / 3.0) * std::f64::consts::PI * 1.5_f64.powi(3);
    let lad = leaf_area / vol;
    let chord = 2.0 * (1.5_f64 * 1.5 - 0.5 * 0.5).sqrt();
    let expected_t = (-0.5 * lad * chord).exp();
    let probe = SightlineTarget {
        eye_enu_m: [6.5, 15.0, 2.5],
        target_center_enu_m: [6.5, 30.0, 2.5],
        target_right_axis: [1.0, 0.0, 0.0],
        target_up_axis: [0.0, 0.0, 1.0],
        width_m: 0.001,
        height_m: 0.001,
        samples_u: 1,
        samples_v: 1,
        include_plants: true,
        omit_plants: vec![],
        extinction: 0.5,
    };
    let analytic = sphere_run.target_visibility(&probe, || false)?;
    assert_eq!(analytic.visible_fraction, 0.0);
    assert!((analytic.porous_visible_fraction - expected_t).abs() < 1e-6);
    assert!((analytic.plant_contributions[0].mean_chord_m - chord).abs() < 1e-6);

    // Cancellation returns Cancelled cleanly.
    assert!(matches!(
        run.target_visibility(&base_door(true), || true),
        Err(ecosim::Error::Cancelled)
    ));
    Ok(())
}

#[test]
fn prune_crown_restores_sightlines_conserves_carbon_and_isolates_forks() -> ecosim::Result<()> {
    use ecosim::{
        Tick,
        living::{Action, Event, Run, SightlineTarget},
        uptake::PlantId,
    };

    let mut s: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/courtyard-july.json"))?;
    let mut tree = s["plants"][0].clone();
    tree["id"] = serde_json::json!(1);
    tree["form"] = serde_json::json!("tree");
    tree["east_m"] = serde_json::json!(6.0);
    tree["north_m"] = serde_json::json!(22.5);
    tree["height_m"] = serde_json::json!(4.2);
    tree["crown_survey"] = serde_json::json!({
        "taxon": "Schinus terebinthifolia",
        "source": "Stage 7 crown-lift test",
        "north_m": 1.6,
        "east_m": 1.6,
        "south_m": 1.6,
        "west_m": 1.6,
        "clearance_m": 0.9
    });
    s["plants"] = serde_json::json!([tree]);
    s["events"] = serde_json::json!([]);
    let start = s["environment"]["forcing"][0]["start"].as_i64().unwrap();

    let door = SightlineTarget {
        eye_enu_m: [6.0, 15.0, 1.6],
        target_center_enu_m: [6.0, 30.0, 1.0],
        target_right_axis: [1.0, 0.0, 0.0],
        target_up_axis: [0.0, 0.0, 1.0],
        width_m: 2.0,
        height_m: 2.0,
        samples_u: 100,
        samples_v: 100,
        include_plants: true,
        omit_plants: vec![],
        extinction: 0.5,
    };

    let mut baseline = Run::from_json(&serde_json::to_vec(&s)?)?;
    let mut pruned = baseline.fork(Tick(start))?;
    pruned.schedule(Event {
        at: Tick(start + 3600),
        sequence: 1,
        action: Action::PruneCrown {
            plant: PlantId(1),
            clearance_m: Some(2.3),
            max_height_m: None,
            north_m: Some(1.3),
            east_m: Some(1.3),
            south_m: Some(1.3),
            west_m: Some(1.3),
            leaf_remove_fraction: None, // inferred from ellipsoid volume cut
            wood_remove_fraction: Some(0.05),
        },
    })?;

    let vis_before = baseline.target_visibility(&door, || false)?;
    baseline.seek(Tick(start + 7200))?;
    pruned.seek(Tick(start + 7200))?;
    let vis_base = baseline.target_visibility(&door, || false)?;
    let vis_pruned = pruned.target_visibility(&door, || false)?;

    // Fork isolation: baseline keeps original clearance and low doorway visibility.
    assert!(
        (baseline.state().plants[0]
            .crown_survey
            .as_ref()
            .unwrap()
            .clearance_m
            - 0.9)
            .abs()
            < 1e-9
    );
    assert!(
        (pruned.state().plants[0]
            .crown_survey
            .as_ref()
            .unwrap()
            .clearance_m
            - 2.3)
            .abs()
            < 1e-9
    );
    assert!(vis_pruned.visible_fraction > vis_base.visible_fraction + 0.50);
    assert!(vis_pruned.porous_visible_fraction > vis_base.porous_visible_fraction + 0.30);
    assert!(vis_before.visible_fraction < 0.25);

    // Exact carbon & water conservation and exported harvest accounting.
    assert!(pruned.state().budget.harvest_mol_c > 0.0);
    assert!(pruned.state().budget.carbon_residual_mol_c.abs() < 1e-9);
    assert!(pruned.state().budget.water_residual_m3.abs() < 1e-9);

    // Rewinding before the cut restores the original unpruned clearance and state hash.
    pruned.seek(Tick(start))?;
    assert_eq!(pruned.state().hash()?, baseline.seek(Tick(start))?.hash()?);
    Ok(())
}

#[test]
fn seasonal_calendars_separate_documented_timing_from_illustrative_colour() -> ecosim::Result<()> {
    use ecosim::{
        Tick,
        living::{Run, SEASONAL_APPEARANCE_FORMAT, SEASONAL_CALENDAR_MODEL},
    };
    let mut s: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/courtyard-july.json"))?;
    let mut p1 = s["plants"][0].clone();
    p1["id"] = serde_json::json!(1);
    p1["crown_survey"] = serde_json::json!({
        "taxon": "Schinus terebinthifolia",
        "source": "Stage 6 calendar check",
        "north_m": 1.2,
        "east_m": 1.2,
        "south_m": 1.2,
        "west_m": 1.2,
        "clearance_m": 1.0
    });
    let mut p2 = s["plants"][0].clone();
    p2["id"] = serde_json::json!(2);
    p2["east_m"] = serde_json::json!(10.0);
    p2["crown_survey"] = serde_json::json!({
        "taxon": "Unknown species",
        "source": "Stage 6 calendar check",
        "north_m": 1.0,
        "east_m": 1.0,
        "south_m": 1.0,
        "west_m": 1.0,
        "clearance_m": 1.0
    });
    s["plants"] = serde_json::json!([p1, p2]);
    s["seasonal_calendars"] = serde_json::json!({
        "model": SEASONAL_CALENDAR_MODEL,
        "entries": [{
            "taxon": "Schinus terebinthifolia",
            "source": "Almeida & Viani (2020), Itu-SP, CC0",
            "region": "Itu, São Paulo, Brazil",
            "observation_years": 2,
            "monthly_flowering_pct": [10, 45, 70, 30, 5, 0, 0, 0, 5, 10, 5, 5],
            "monthly_fruiting_pct": [0, 5, 35, 65, 85, 80, 60, 20, 5, 0, 0, 0],
            "illustrative_appearance": {
                "foliage_rgb": [0.35, 0.55, 0.30],
                "flower_rgb": [0.95, 0.92, 0.72],
                "fruit_rgb": [0.85, 0.25, 0.28],
                "note": "Artist-selected colours for viewer display"
            }
        }]
    });
    let run = Run::from_json(&serde_json::to_vec(&s)?)?;
    let before = run.state().hash()?;
    let rep = run.seasonal_appearance()?;
    assert_eq!(rep.format, SEASONAL_APPEARANCE_FORMAT);
    assert_eq!(rep.state_sha256, before);
    assert_eq!(run.state().hash()?, before);
    assert_eq!(rep.utc_month, 7); // courtyard-july.json starts in July
    assert_eq!(rep.plants[0].calendar_status, "documented_calendar");
    assert_eq!(rep.plants[0].calendar_claim_class, "calibrated_calendar");
    assert_eq!(rep.plants[0].appearance_claim_class, "stated_illustrative");
    assert_eq!(rep.plants[0].flowering_pct, Some(0.0));
    assert_eq!(rep.plants[0].fruiting_pct, Some(60.0));
    assert!(rep.plants[0].viewer_badge.contains("Colour: illustrative"));
    assert_eq!(rep.plants[1].calendar_status, "undocumented_species");
    assert_eq!(rep.plants[1].calendar_claim_class, "unknown");
    assert_eq!(rep.plants[1].flowering_pct, None);
    let _ = Tick(0);
    Ok(())
}
