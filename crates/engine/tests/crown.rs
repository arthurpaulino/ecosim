use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};
const SCENE: &[u8] = include_bytes!("../../../data/crown-overlap.json");
const START: i64 = 1718971200;
fn scenario() -> Value {
    serde_json::from_slice(SCENE).unwrap()
}
fn run(v: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(v)?)
}
#[test]
fn adjacent_stem_cells_share_light_and_leaf_loss_releases_the_lower_crown() -> Result<()> {
    let mut v = scenario();
    v["events"] = json!([]);
    let mut a = run(&v)?;
    let mut lone = v.clone();
    lone["plants"].as_array_mut().unwrap().remove(0);
    let mut b = run(&lone)?;
    let t = Tick(START + 900);
    let s = a.seek(t)?;
    assert!(s.plants[0].cell != s.plants[1].cell);
    let lower = s.plants[1].sampled_ppfd.unwrap();
    assert!(lower < b.seek(t)?.plants[0].sampled_ppfd.unwrap());
    let sample = s.crown_light.as_ref().unwrap();
    assert_eq!(sample.midpoint, Tick(START + 450));
    assert_eq!(sample.ground_ppfd.len(), 32);
    let photons = s.photons.as_ref().unwrap();
    let ground: f64 = sample.ground_ppfd.iter().sum::<f64>() * 0.25 * 0.25 * 900. * 1e-6;
    assert!((ground - photons.unassigned_mol).abs() < 1e-12);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let mut shed = Run::from_json(SCENE)?;
    assert!(
        shed.seek(Tick(START + 1800))?.plants[1]
            .sampled_ppfd
            .unwrap()
            > a.seek(Tick(START + 1800))?.plants[1].sampled_ppfd.unwrap()
    );
    Ok(())
}
#[test]
fn ties_permutation_bounds_and_rewind() -> Result<()> {
    let mut v = scenario();
    v["plants"][0]["height_m"] = json!(1.2);
    v["plants"][0]["east_m"] = json!(0.02);
    v["plants"][1]["east_m"] = json!(0.02);
    let mut a = run(&v)?;
    v["plants"].as_array_mut().unwrap().reverse();
    let mut b = run(&v)?;
    let t = Tick(START + 900);
    let s = a.seek(t)?;
    assert!(s.crown_light.as_ref().unwrap().clipped_projection_m2 > 0.);
    assert_eq!(s.plants[0].sampled_ppfd, s.plants[1].sampled_ppfd);
    let hash = s.hash()?;
    assert_eq!(b.seek(t)?.hash()?, hash);
    a.seek(Tick(START + 3600))?;
    assert_eq!(a.seek(t)?.hash()?, hash);
    for (key, bad) in [
        ("extinction", json!(0)),
        ("provenance", json!("")),
        ("boundary", json!("unknown")),
        ("grid", json!({"columns":1,"rows":1,"width_m":1.})),
    ] {
        let mut copy = v.clone();
        copy["crown_light"][key] = bad;
        assert!(run(&copy).is_err());
    }
    v["canopy_model"] = json!("horizontal-canopy");
    assert!(run(&v).is_err());
    Ok(())
}

#[test]
fn tiled_ground_field_matches_point_profiles_across_seams_and_leaf_changes() -> Result<()> {
    use ecosim::Metres;
    let mut doc = scenario();
    // Non-square extent and a partial final tile on both axes.
    doc["environment"]["grid"]["width_m"] = json!(19.);
    doc["crown_light"]["grid"] = json!({"columns":38,"rows":19,"width_m":1.});
    let patch = json!({
        "model":"stand-size-class","stock_basis":"class_total","stems":4,"taxon":"synthetic",
        "established_at":START,"provenance":"synthetic overlap across tile boundaries",
        "foliage_patch":{"west_m":14.25,"east_m":33.75,"south_m":14.,"north_m":18.75},
        "woody_area_index":1.
    });
    doc["plants"][0]["east_m"] = json!(15.);
    doc["plants"][0]["north_m"] = json!(16.);
    doc["plants"][0]["cohort"] = patch;
    doc["plants"][1]["east_m"] = json!(32.);
    doc["plants"][1]["north_m"] = json!(16.);
    let mut r = run(&doc)?;
    // Stop within the first optical pass, after the entry and pre-step checks.
    let origin = r.snapshot();
    let mut checks = 0;
    let cancelled = r.seek_interruptible(Tick(START + 900), || {
        checks += 1;
        checks == 3
    });
    assert!(matches!(cancelled, Err(ecosim::Error::Cancelled)));
    assert!(std::sync::Arc::ptr_eq(&r.snapshot(), &origin));
    for step in 1..=4 {
        let mut expected = Vec::new();
        for row in 0..19 {
            for col in 0..38 {
                let p = r.crown_profile(
                    Metres(f64::from(col) + 0.5),
                    Metres(f64::from(row) + 0.5),
                    &[Metres(0.)],
                )?;
                expected.push(p.readings[0].ppfd);
            }
        }
        let s = r.seek(Tick(START + step * 900))?;
        assert_eq!(s.crown_light.as_ref().unwrap().ground_ppfd, expected);
        assert!(s.budget.water_residual_m3.abs() < 1e-12);
        assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    }
    Ok(())
}

#[test]
fn optical_support_is_independent_of_water_cells_and_maps_conservatively() -> Result<()> {
    let mut v = scenario();
    v.as_object_mut().unwrap().remove("soil_profile");
    v["events"] = json!([]);
    for p in v["plants"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("roots");
    }
    let mut a = run(&v)?;
    v["environment"]["grid"] = json!({"columns":4,"rows":2,"width_m":0.5});
    v["environment"]["capacity_m"] = json!(vec![0.01; 8]);
    v["environment"]["initial_water_m"] = json!(vec![0.001; 8]);
    let mut b = run(&v)?;
    let t = Tick(START + 900);
    let grid = a.garden().grid().clone();
    let s = a.seek(t)?;
    let field = s.crown_light.as_ref().unwrap();
    assert_eq!(
        field.ground_ppfd,
        b.seek(t)?.crown_light.as_ref().unwrap().ground_ppfd
    );
    let coarse = field.mean_ground_on(&grid)?;
    assert_eq!(coarse.len(), 2);
    assert!(
        (coarse.iter().sum::<f64>() - field.ground_ppfd.iter().sum::<f64>() / 16.).abs() < 1e-11
    );
    v["environment"]["forcing"][0]["start"] = json!(1718928000);
    v["environment"]["forcing"][0]["end"] = json!(1718931600);
    let mut dark = run(&v)?;
    let s = dark.seek(Tick(1718928900))?;
    assert_eq!(s.budget.assimilation_mol_c, 0.);
    assert!(
        s.crown_light
            .as_ref()
            .unwrap()
            .ground_ppfd
            .iter()
            .all(|&p| p == 0.)
    );
    Ok(())
}

#[test]
fn profile_uses_the_same_foliage_and_timing_as_growth() -> Result<()> {
    use ecosim::Metres;
    let mut r = Run::from_json(SCENE)?;
    let x = Metres(0.875);
    let y = Metres(0.375);
    let heights = [
        Metres(1.3),
        Metres(0.),
        Metres(1.4),
        Metres(1.2),
        Metres(0.),
    ];
    let before = r.state().hash()?;
    let p = r.crown_profile(x, y, &heights)?;
    assert_eq!(p.interval_start, Tick(START));
    assert_eq!(p.midpoint, Tick(START + 450));
    assert_eq!(p.interval_end, Tick(START + 900));
    assert_eq!(r.state().hash()?, before);
    for (reading, lai) in p.readings.iter().zip([2., 3.2, 0., 2., 3.2]) {
        assert!((reading.leaf_area_index_above - lai).abs() < 1e-12);
        assert!((reading.foliage_transmission - (-lai).exp()).abs() < 1e-12);
        assert!((reading.ppfd / p.open_ppfd - (-lai).exp()).abs() < 1e-12);
    }
    let end = r.seek(p.interval_end)?;
    let field = end.crown_light.as_ref().unwrap();
    assert_eq!(field.ground_ppfd[p.cell.0 as usize], p.readings[1].ppfd);
    let observed = field.ground_ppfd.clone();
    // The leaf-shedding action at the closing boundary affects the following interval.
    let after = r.crown_profile(x, y, &[Metres(1.3)])?;
    assert_eq!(after.readings[0].foliage_transmission, 1.);
    r.seek(Tick(START))?;
    for (i, ground) in observed.into_iter().enumerate() {
        let x = Metres((i % 8) as f64 * 0.25 + 0.125);
        let y = Metres((i / 8) as f64 * 0.25 + 0.125);
        assert_eq!(
            r.crown_profile(x, y, &[Metres(0.)])?.readings[0].ppfd,
            ground
        );
    }
    Ok(())
}

#[test]
fn sensors_resolve_solid_shade_and_reject_unavailable_support() -> Result<()> {
    use ecosim::Metres;
    let mut v = scenario();
    v["environment"]["wall"] = json!({"west_m":0.,"east_m":2.,"north_m":0.1,"height_m":1.});
    let mut r = run(&v)?;
    let x = Metres(0.875);
    let y = Metres(0.375);
    let sample = r.crown_profile(x, y, &[Metres(0.), Metres(3.)])?;
    assert!(sample.readings[0].solid_shadow);
    assert_eq!(sample.readings[0].ppfd_before_foliage, 120.);
    assert!(!sample.readings[1].solid_shadow);
    assert_eq!(sample.readings[1].ppfd, sample.open_ppfd);
    assert!(r.crown_profile(Metres(2.), y, &[Metres(0.)]).is_err());
    assert!(r.crown_profile(x, y, &[]).is_err());
    for h in [-1., f64::NAN, f64::INFINITY] {
        assert!(r.crown_profile(x, y, &[Metres(h)]).is_err());
    }
    let night = 1718928000;
    v["environment"]["forcing"][0]["start"] = json!(night);
    v["environment"]["forcing"][0]["end"] = json!(night + 3600);
    v["events"] = json!([]);
    let dark = run(&v)?.crown_profile(x, y, &[Metres(0.)])?;
    assert_eq!(dark.open_ppfd, 0.);
    assert_eq!(dark.readings[0].ppfd, 0.);
    assert!(dark.readings[0].foliage_transmission < 1.);
    r.seek(r.garden().end_exclusive())?;
    assert!(r.crown_profile(x, y, &[Metres(0.)]).is_err());
    let mixed = Run::from_json(include_bytes!("../../../data/seasonal.json"))?;
    assert!(mixed.crown_profile(x, y, &[Metres(0.)]).is_err());
    Ok(())
}

#[test]
fn exposure_integrates_midpoints_across_management_and_leaves_the_branch_intact() -> Result<()> {
    use ecosim::Metres;
    let mut r = Run::from_json(SCENE)?;
    let x = Metres(0.875);
    let y = Metres(0.375);
    let heights = [Metres(1.3), Metres(3.)];
    let end = r.garden().end_exclusive();
    let hash = r.state().hash()?;
    let manifest = r.manifest_hash()?;
    let dose = r.crown_exposure(end, x, y, &heights)?;
    assert_eq!(dose.samples, 4);
    assert_eq!(dose.interval_start, Tick(START));
    assert_eq!(dose.interval_end, end);
    assert_eq!(r.state().hash()?, hash);
    assert_eq!(r.manifest_hash()?, manifest);
    assert!(dose.readings[0].received_mol_m2 < dose.open_mol_m2);
    assert_eq!(dose.readings[1].received_mol_m2, dose.open_mol_m2);
    let mut total = 0.;
    for i in 0..4 {
        r.seek(Tick(START + 900 * i))?;
        let p = r.crown_profile(x, y, &heights)?;
        total += p.readings[0].ppfd * 900. / 1_000_000.;
    }
    assert!((total - dose.readings[0].received_mol_m2).abs() < 1e-14);
    r.seek(Tick(START))?;
    for t in [START, START + 1, end.0 + 900] {
        assert!(r.crown_exposure(Tick(t), x, y, &heights).is_err());
    }
    let mut v = scenario();
    v["events"] = json!([]);
    let control = run(&v)?.crown_exposure(end, x, y, &heights)?;
    assert_eq!(control.open_mol_m2, dose.open_mol_m2);
    assert!(dose.readings[0].received_mol_m2 > control.readings[0].received_mol_m2);
    Ok(())
}

#[test]
fn day_integral_over_the_ground_and_leaves_accounts_for_incident_photons() -> Result<()> {
    use ecosim::Metres;
    let mut v = scenario();
    let start = 1718928000;
    let end = Tick(start + 86400);
    v["environment"]["forcing"][0]["start"] = json!(start);
    v["environment"]["forcing"][0]["end"] = json!(end.0);
    v["environment"]["wall"] = Value::Null;
    let mut run = run(&v)?;
    let grid = run
        .crown_profile(Metres(0.), Metres(0.), &[Metres(0.)])?
        .grid;
    let width = grid.width_m.0;
    let mut ground_mol = 0.;
    let mut open_mol = 0.;
    for row in 0..grid.rows {
        for col in 0..grid.columns {
            let profile = run.crown_exposure(
                end,
                Metres((f64::from(col) + 0.5) * width),
                Metres((f64::from(row) + 0.5) * width),
                &[Metres(0.)],
            )?;
            assert_eq!(profile.samples, 96);
            ground_mol += profile.readings[0].received_mol_m2 * width.powi(2);
            open_mol += profile.open_mol_m2 * width.powi(2);
        }
    }
    let photons = run.seek(end)?.photons.as_ref().unwrap();
    assert!(ground_mol > 0. && ground_mol < open_mol);
    assert!(photons.assigned_to_leaves_mol > 0.);
    assert!((open_mol - photons.incident_mol).abs() < 1e-10);
    assert!((ground_mol - photons.unassigned_mol).abs() < 1e-10);
    assert!((ground_mol + photons.assigned_to_leaves_mol - open_mol).abs() < 1e-10);
    Ok(())
}

#[test]
fn leaf_and_wood_share_light_without_assigning_woody_interception_to_photosynthesis() -> Result<()>
{
    use ecosim::Metres;
    let mut doc = scenario();
    doc["plants"].as_array_mut().unwrap().truncate(1);
    doc["environment"]["wall"] = Value::Null;
    doc["growth_fraction"] = json!(0.);
    doc["plants"][0]["cohort"] = json!({
        "model":"stand-size-class","stock_basis":"class_total","stems":4,"taxon":"synthetic",
        "established_at":START,"provenance":"synthetic unit test",
        "foliage_patch":{"west_m":0.,"east_m":1.,"south_m":0.,"north_m":1.},"woody_area_index":1.0
    });
    doc["events"] = json!([
        {"at":START+900,"sequence":1,"action":{"kind":"shed_leaves","plant":1,"fraction":1.}},
        {"at":START+1800,"sequence":2,"action":{"kind":"thin_stems","plant":1,"stems":2,"fate":"export_whole_plants"}},
        {"at":START+2700,"sequence":3,"action":{"kind":"prune","plant":1,"fraction":0.5}}
    ]);
    let mut r = run(&doc)?;
    let us = r.planting_templates()[0].one_stem()?;
    assert_eq!(us.cohort.unwrap().woody_area_index, None);
    let lai = r.state().plants[0].leaf_area_m2; // The class patch covers exactly one square metre.
    let mut old_wood = 0.;
    let mut old_leaf = 0.;
    for (step, leaf, wood) in [(0, lai, 1.), (1, 0., 1.), (2, 0., 0.5), (3, 0., 0.25)] {
        let height = r.state().plants[0].height_m;
        let p = r.crown_profile(Metres(0.51), Metres(0.51), &[Metres(0.), Metres(height)])?;
        let reading = &p.readings[0];
        let through = (-(leaf + wood)).exp();
        assert_eq!(reading.leaf_area_index_above, leaf);
        assert_eq!(reading.woody_area_index_above, wood);
        assert_eq!(reading.foliage_transmission, (-leaf).exp());
        assert_eq!(reading.canopy_transmission, through);
        assert_eq!(p.readings[1].canopy_transmission, 1.);
        let outside = r.crown_profile(Metres(1.01), Metres(0.51), &[Metres(0.)])?;
        assert_eq!(outside.readings[0].woody_area_index_above, 0.);
        let open = p.open_ppfd;
        let before = r.state().budget.assimilation_mol_c;
        let s = r.seek(Tick(START + (step + 1) * 900))?;
        let budget = s.photons.as_ref().unwrap();
        let expected_interception = open * 900e-6 * (1. - through);
        assert!(
            (budget.intercepted_by_wood_mol
                - old_wood
                - expected_interception * wood / (leaf + wood))
                .abs()
                < 1e-12
        );
        assert!(
            (budget.assigned_to_leaves_mol
                - old_leaf
                - expected_interception * leaf / (leaf + wood))
                .abs()
                < 1e-12
        );
        assert!(
            (budget.incident_mol
                - budget.assigned_to_leaves_mol
                - budget.intercepted_by_wood_mol
                - budget.unassigned_mol)
                .abs()
                < 1e-12
        );
        if leaf == 0. {
            assert_eq!(s.budget.assimilation_mol_c, before);
            assert_eq!(s.plants[0].sampled_ppfd, None);
        }
        assert!((s.crown_light.as_ref().unwrap().ground_ppfd[0] - open * through).abs() < 1e-10);
        old_leaf = budget.assigned_to_leaves_mol;
        old_wood = budget.intercepted_by_wood_mol;
    }
    let hash = r.state().hash()?;
    r.seek(Tick(START + 900))?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("leafless.archive");
    r.save(&path)?;
    assert_eq!(Run::load(&path)?.seek(Tick(START + 3600))?.hash()?, hash);
    doc["plants"][0]["cohort"]["woody_area_index"] = json!(-1.);
    assert!(run(&doc).is_err());
    doc["plants"][0]["cohort"]["woody_area_index"] = json!(1.);
    doc["plants"][0]["cohort"]
        .as_object_mut()
        .unwrap()
        .remove("foliage_patch");
    assert!(run(&doc).is_err());
    Ok(())
}

#[test]
fn a_leafless_overstory_shades_the_lower_tree_until_the_class_is_removed() -> Result<()> {
    let mut doc = scenario();
    doc["growth_fraction"] = json!(0.);
    doc["environment"]["wall"] = Value::Null;
    doc["plants"][1]["east_m"] = json!(0.5);
    doc["plants"][0]["cohort"] = json!({
        "model":"stand-size-class","stock_basis":"class_total","stems":1,"taxon":"synthetic",
        "established_at":START,"provenance":"synthetic layered optical test",
        "foliage_patch":{"west_m":0.,"east_m":1.,"south_m":0.,"north_m":1.},"woody_area_index":1.
    });
    doc["events"] = json!([
        {"at":START+900,"sequence":1,"action":{"kind":"shed_leaves","plant":1,"fraction":1.}},
        {"at":START+1800,"sequence":2,"action":{"kind":"remove","plant":1}}
    ]);
    let mut treatment = run(&doc)?;
    doc["plants"][0]["cohort"]
        .as_object_mut()
        .unwrap()
        .remove("woody_area_index");
    let mut control = run(&doc)?;
    for (step, through) in [(2, (-1_f64).exp()), (3, 1.)] {
        let at = Tick(START + step * 900);
        let leaf_light = |r: &mut Run| -> Result<f64> {
            let s = r.seek(at)?;
            Ok(s.plants
                .iter()
                .find(|p| p.id.0 == 2)
                .unwrap()
                .sampled_ppfd
                .unwrap())
        };
        assert!((leaf_light(&mut treatment)? / leaf_light(&mut control)? - through).abs() < 1e-12);
    }
    Ok(())
}

#[test]
fn planning_boundaries_split_light_by_area_and_assign_each_stem_once() -> Result<()> {
    use ecosim::living::PlotRect;
    let mut r = Run::from_json(SCENE)?;
    let bounds = PlotRect {
        west_m: 0.,
        east_m: 2.,
        south_m: 0.,
        north_m: 1.,
    };
    assert!(r.planning_area(bounds)?.ground_light.is_none());
    r.seek(Tick(START + r.step_seconds()))?;
    let whole = r.planning_area(bounds)?;
    // Split an optical cell through a rooted tree. The eastern rectangle owns that tree.
    let split = r.state().plants[0].east_m;
    let west = r.planning_area(PlotRect {
        east_m: split,
        ..bounds
    })?;
    let east = r.planning_area(PlotRect {
        west_m: split,
        ..bounds
    })?;
    assert_eq!(west.stand.stems, 0);
    assert_eq!(east.stand.stems, whole.stand.stems);
    let w = west.ground_light.unwrap();
    let e = east.ground_light.unwrap();
    let all = whole.ground_light.unwrap();
    let flux = west.area_m2 * w.mean_received_ppfd + east.area_m2 * e.mean_received_ppfd;
    let field = r.state().crown_light.as_ref().unwrap();
    let expected = field.ground_ppfd.iter().sum::<f64>() * field.grid.width_m.0.powi(2);
    assert!((flux - expected).abs() < 1e-10);
    assert!((flux - whole.area_m2 * all.mean_received_ppfd).abs() < 1e-10);
    Ok(())
}

#[test]
fn tree_cover_counts_overlapping_projections_across_a_parcel_boundary() -> Result<()> {
    use ecosim::living::PlotRect;
    let mut scene = scenario();
    // Two half-metre squares whose centres are a quarter metre apart.
    scene["plants"][0]["east_m"] = json!(0.875);
    scene["plants"][1]["east_m"] = json!(1.125);
    let whole = PlotRect {
        west_m: 0.,
        east_m: 2.,
        south_m: 0.,
        north_m: 1.,
    };
    let west = PlotRect {
        east_m: 0.75,
        ..whole
    };
    let east = PlotRect {
        west_m: west.east_m,
        ..whole
    };
    for width in [0.25, 1.0] {
        scene["crown_light"]["grid"] =
            json!({"columns":(2./width) as u32, "rows":(1./width) as u32, "width_m":width});
        let mut r = run(&scene)?;
        let snapshot = r.stand_snapshot();
        let parcels = r.planning_areas(&[whole, west, east])?;
        let cover = |i: usize| parcels[i].tree_cover.as_ref().unwrap().individual_crown_m2;
        assert_eq!(cover(0), 0.75 * 0.5);
        assert_eq!(cover(1), 0.125 * 0.5);
        assert_eq!(parcels[1].stand.stems, 0);
        assert_eq!(cover(0), cover(1) + cover(2));
        assert_eq!(
            parcels[0]
                .tree_cover
                .as_ref()
                .unwrap()
                .additional_cohort_support_m2,
            0.
        );
        r.seek(Tick(START + 900))?;
        // The first tree has just shed its leaves. The old snapshot retains both crowns.
        assert_eq!(
            r.planning_area(west)?
                .tree_cover
                .unwrap()
                .individual_crown_m2,
            0.
        );
        assert_eq!(
            snapshot
                .tree_cover(Some(west))?
                .unwrap()
                .individual_crown_m2,
            cover(1)
        );
    }
    Ok(())
}

#[test]
fn cohort_support_only_adds_area_outside_resolved_foliated_tree_crowns() -> Result<()> {
    let mut scene = scenario();
    scene["plants"][0]["east_m"] = json!(0.875);
    scene["plants"][1]["cohort"] = json!({
        "model":"stand-size-class", "stock_basis":"class_total", "stems":8,
        "taxon":"test palms", "provenance":"synthetic shared patch",
        "foliage_patch":{"west_m":0.75,"east_m":1.5,"south_m":0,"north_m":1},
        "woody_area_index":1
    });
    scene["events"][1]["action"]["plant"] = json!(2);
    let mut r = run(&scene)?;
    let opening = r.stand_snapshot().tree_cover(None)?.unwrap();
    assert_eq!(opening.individual_crown_m2, 0.5 * 0.5);
    assert_eq!(opening.additional_cohort_support_m2, 0.75 - 0.375 * 0.5);
    r.seek(Tick(START + 900))?;
    let shed = r.stand_snapshot().tree_cover(None)?.unwrap();
    assert_eq!(shed.additional_cohort_support_m2, 0.); // bare wood remains
    assert!(shed.individual_crown_m2 > 0.);
    scene["plants"][0]["form"] = json!("grass");
    scene["plants"].as_array_mut().unwrap().truncate(1);
    scene["events"] = json!([]);
    assert_eq!(
        run(&scene)?
            .stand_snapshot()
            .tree_cover(None)?
            .unwrap()
            .individual_crown_m2,
        0.
    );
    scene.as_object_mut().unwrap().remove("crown_light");
    assert!(run(&scene)?.stand_snapshot().tree_cover(None)?.is_none());
    Ok(())
}

#[test]
fn oblique_sun_paths_follow_the_branch_and_exclude_solid_shadows() -> Result<()> {
    use ecosim::{
        Metres,
        living::{Action, Event},
        uptake::PlantId,
    };
    let mut v = scenario();
    v["environment"]["grid"]["width_m"] = json!(10);
    v["environment"].as_object_mut().unwrap().remove("wall");
    v["crown_light"]["grid"] = json!({"columns":20,"rows":10,"width_m":1});
    v["events"] = json!([]);
    for p in v["plants"].as_array_mut().unwrap() {
        p["east_m"] = json!(5);
        p["north_m"] = json!(5);
        p["height_m"] = json!(4);
        p["structural_mol_c"] = json!(16);
        p["roots"] = json!([{"east_cells":0,"north_cells":0,"layer":0,"parts":1}]);
    }
    let base = run(&v)?;
    let start = base.state().at;
    let step = base.step_seconds();
    let end = Tick(start.0 + 2 * step);
    let read = |run: &Run, y, h| {
        run.crown_path_exposure(
            start,
            end,
            [Metres(5.), Metres(y), Metres(h)],
            Some(60),
            || false,
        )
    };
    let mut branch = base.fork(start)?;
    for plant in [1, 2] {
        branch.schedule(Event {
            at: Tick(start.0 + step),
            sequence: plant,
            action: Action::Remove {
                plant: PlantId(plant),
            },
        })?;
    }
    let before = branch.state().hash()?;
    let managed = read(&branch, 7., 0.)?;
    let paths = managed.crown_paths.unwrap();
    assert_eq!(
        (paths.crossing_seconds, paths.clear_sun_seconds),
        (step, step)
    );
    assert!(paths.crossing_beam_mol_m2.unwrap() > 0.);
    // A sensor integrates on both sides of the removal even when neither end
    // of its observation lies on the biological clock.
    let before_removal = step / 3;
    let after_removal = step / 2;
    let removal = start.0 + step;
    let interval = branch.crown_path_exposure(
        Tick(removal - before_removal),
        Tick(removal + after_removal),
        [5., 7., 0.].map(Metres),
        None,
        || false,
    )?;
    let partial = interval.crown_paths.unwrap();
    assert_eq!(interval.samples, 2);
    assert_eq!(partial.crossing_seconds, before_removal);
    assert_eq!(partial.clear_sun_seconds, after_removal);
    assert_eq!(branch.state().hash()?, before);
    assert_eq!(
        read(&base, 7., 0.)?.crown_paths.unwrap().crossing_seconds,
        2 * step
    );
    for (y, h) in [(3., 0.), (7., 5.)] {
        assert_eq!(read(&base, y, h)?.crown_paths.unwrap().crossing_seconds, 0);
    }

    v["environment"]["wall"] = json!({"west_m":0,"east_m":10,"north_m":6,"height_m":5});
    let solid = read(&run(&v)?, 7., 0.)?;
    let paths = solid.crown_paths.unwrap();
    assert_eq!(solid.solid_shadow_seconds, solid.geometric_daylight_seconds);
    assert_eq!(
        (
            paths.clear_sun_seconds,
            paths.crossing_seconds,
            paths.crossing_beam_mol_m2
        ),
        (0, 0, Some(0.))
    );

    v["environment"].as_object_mut().unwrap().remove("wall");
    let forcing = v["environment"]["forcing"][0].as_object_mut().unwrap();
    forcing.remove("direct_normal_ppfd");
    forcing.remove("diffuse_horizontal_ppfd");
    forcing.insert("total_horizontal_ppfd".into(), json!(500));
    let unresolved = read(&run(&v)?, 7., 0.)?;
    assert!(
        unresolved
            .crown_paths
            .unwrap()
            .crossing_beam_mol_m2
            .is_none()
    );
    v["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(100);
    let crossing = read(&run(&v)?, 7., 0.)?.crown_paths.unwrap();
    let expected = (500. - 100.) * crossing.crossing_seconds as f64 * 1e-6;
    assert!((crossing.crossing_beam_mol_m2.unwrap() - expected).abs() < 1e-12);
    v["environment"]["forcing"][0]["ppfd_timing"] = json!("held_horizontal");
    let held = read(&run(&v)?, 7., 0.)?.crown_paths.unwrap();
    assert_eq!(held.crossing_seconds, crossing.crossing_seconds);
    assert!(held.crossing_beam_mol_m2.is_none());
    v["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(500);
    let diffuse = read(&run(&v)?, 7., 0.)?.crown_paths.unwrap();
    assert_eq!(diffuse.crossing_beam_mol_m2, Some(0.));
    v["environment"]["geometry"] = json!({
        "model":"site-beam-visibility", "provenance":"Synthetic north-rising terrain",
        "buildings":[], "terrain":{"grid":v["environment"]["grid"],"vertex_up_m":[0,0,0,30,30,30]}
    });
    // Two metres north, the receiver is now six metres above the stem base and above its crown.
    let uphill = read(&run(&v)?, 7., 0.)?;
    assert_eq!(
        uphill.crown_paths.unwrap().clear_sun_seconds,
        uphill.geometric_daylight_seconds
    );
    Ok(())
}

#[test]
fn identical_crown_elevations_give_identical_light_on_sloping_and_level_ground() -> Result<()> {
    use ecosim::Metres;
    let mut slope = scenario();
    slope["events"] = json!([]);
    slope["environment"]["wall"] = Value::Null;
    // Isolate the two crown planes from terrain-cast beam shade.
    slope["environment"]["forcing"][0]["direct_normal_ppfd"] = json!(0.);
    slope["environment"]["geometry"] = json!({
        "model":"site-beam-visibility","provenance":"Synthetic east-rising slope",
        "buildings":[],"terrain":{"grid":slope["environment"]["grid"],
        "vertex_up_m":[0.,2.,4.,0.,2.,4.]}
    });
    let mut on_slope = run(&slope)?;
    let mut level = slope.clone();
    level["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    for (plant, positioned) in level["plants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(&on_slope.state().plants)
    {
        plant["height_m"] = json!(positioned.height_m + positioned.ground_up_m.unwrap());
    }
    let mut on_level = run(&level)?;
    let (east, north) = (Metres(0.875), Metres(0.375));
    let sensor_up = Metres(3.3); // Between the two crown planes in the common site datum.
    let local_height = Metres(
        sensor_up.0
            - on_slope
                .garden()
                .geometry()
                .unwrap()
                .elevation(east.0, north.0),
    );
    let level_probe = on_level.crown_profile(east, north, &[sensor_up])?;
    let slope_probe = on_slope.crown_profile(east, north, &[local_height])?;
    assert!(level_probe.readings[0].leaf_area_index_above > 0.);
    assert_eq!(level_probe.readings[0].ppfd, slope_probe.readings[0].ppfd);
    let end = level_probe.interval_end;
    for (a, b) in on_slope
        .seek(end)?
        .plants
        .iter()
        .zip(&on_level.seek(end)?.plants)
    {
        assert_eq!(a.sampled_ppfd, b.sampled_ppfd);
    }
    Ok(())
}

#[test]
fn uphill_ground_and_an_overhanging_roof_bound_the_illuminated_crown() -> Result<()> {
    use ecosim::Metres;
    let mut v = scenario();
    v["plants"].as_array_mut().unwrap().truncate(1);
    v["plants"][0]["height_m"] = json!(0.4);
    v["events"] = json!([]);
    v["environment"]["wall"] = Value::Null;
    v["organ_allocation"]["one_sided_leaf_m2_per_crown_m2"] = json!(0.1);
    v["environment"]["geometry"] = json!({
        "model":"site-beam-visibility","provenance":"Synthetic roof and east-rising bed",
        "buildings":[],"terrain":{"grid":v["environment"]["grid"],
        "vertex_up_m":[0.,2.,4.,0.,2.,4.]}
    });
    let mut exposed = run(&v)?;
    // The crown is above the west sample but below ground on the east.
    let west = exposed.crown_profile(Metres(0.375), Metres(0.375), &[Metres(0.)])?;
    let east = exposed.crown_profile(Metres(1.625), Metres(0.375), &[Metres(0.)])?;
    assert!(west.readings[0].foliage_transmission < 1.);
    assert_eq!(east.readings[0].foliage_transmission, 1.);
    let state = exposed.seek(west.interval_end)?;
    let ground = &state.crown_light.as_ref().unwrap().ground_ppfd;
    assert_eq!(ground[west.cell.0 as usize], west.readings[0].ppfd);
    assert_eq!(ground[east.cell.0 as usize], east.readings[0].ppfd);
    let unshaded = state.plants[0].sampled_ppfd;
    // A roof just below the horizontal foliage plane cannot shade the foliage anywhere.
    v["environment"]["geometry"]["buildings"] =
        json!([{"min_enu_m":[-5.,-5.,2.0],"max_enu_m":[5.,5.,2.1]}]);
    let mut roof = run(&v)?;
    assert!(
        roof.crown_profile(Metres(0.375), Metres(0.375), &[Metres(0.)])?
            .readings[0]
            .solid_shadow
    );
    assert_eq!(
        roof.seek(west.interval_end)?.plants[0].sampled_ppfd,
        unshaded
    );
    Ok(())
}

#[test]
fn a_crown_across_the_refinement_edge_shares_one_photon_supply() -> Result<()> {
    use ecosim::{Grid, Metres, living::PlotRect};
    let mut scene = scenario();
    scene["environment"]["wall"] = Value::Null;
    scene["events"] = json!([]);
    let mut fine = run(&scene)?;
    scene["crown_light"]["grid"] = scene["environment"]["grid"].clone();
    scene["crown_light"]["refinements"] = json!([{"cell":0,"divisions":4}]);
    let mut mixed = run(&scene)?;
    let start = mixed.garden().start();
    let end = Tick(start.0 + mixed.step_seconds());
    // Compare two sensors on opposite sides of a fine-pixel face; the
    // adjoining coarse cell sees part of the very same crowns.
    for x in [0.6, 0.85] {
        let read = |r: &Run| r.crown_profile(Metres(x), Metres(0.5), &[Metres(0.)]);
        let got = read(&mixed)?;
        assert!(got.refined_pixel.is_some());
        assert_eq!(got.readings[0].ppfd, read(&fine)?.readings[0].ppfd);
    }
    assert!(
        mixed
            .crown_profile(Metres(1.), Metres(0.5), &[Metres(0.)])?
            .refined_pixel
            .is_none()
    );
    let opening = mixed.snapshot();
    let state = mixed.seek(end)?;
    let hash = state.hash()?;
    let field = state.crown_light.as_ref().unwrap();
    let report_grid = Grid {
        columns: 8,
        rows: 4,
        width_m: Metres(0.25),
    };
    let map = field.mean_ground_on(&report_grid)?;
    let reference = fine.seek(end)?.crown_light.as_ref().unwrap();
    for row in 0..4 {
        assert_eq!(
            map[row * 8..row * 8 + 4],
            reference.ground_ppfd[row * 8..row * 8 + 4]
        );
    }
    let photons = state.photons.as_ref().unwrap();
    let duration = (end.0 - start.0) as f64 * 1e-6;
    let ground = map.iter().sum::<f64>() * report_grid.width_m.0.powi(2) * duration;
    let on_leaves: f64 = state
        .plants
        .iter()
        .zip(&opening.plants)
        .map(|(after, before)| after.sampled_ppfd.unwrap() * before.leaf_area_m2 * duration)
        .sum();
    assert!((on_leaves + ground - photons.incident_mol).abs() < 1e-12);
    let bed = PlotRect {
        west_m: 0.25,
        east_m: 0.9,
        south_m: 0.2,
        north_m: 0.7,
    };
    let observed = mixed.planning_area(bed)?.ground_light.unwrap();
    let expected = fine.planning_area(bed)?.ground_light.unwrap();
    assert_eq!(observed.optical_cell_width_m.0, 0.25);
    assert_eq!(observed.mean_received_ppfd, expected.mean_received_ppfd);
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("local-light.archive");
    mixed.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, hash);
    for invalid in [
        json!([{"cell":2,"divisions":4}]),
        json!([{"cell":0,"divisions":256}]),
        json!([{"cell":0,"divisions":2},{"cell":0,"divisions":3}]),
    ] {
        scene["crown_light"]["refinements"] = invalid;
        assert!(run(&scene).is_err());
    }
    Ok(())
}

#[test]
fn a_surveyed_crown_intercepts_light_on_its_measured_side_and_carries_no_extra_leaf_area()
-> Result<()> {
    use ecosim::{Metres, living::PlotRect};
    let mut site = scenario();
    site["events"] = json!([]);
    site["plants"].as_array_mut().unwrap().truncate(1);
    site.as_object_mut().unwrap().remove("soil_profile");
    site["plants"][0].as_object_mut().unwrap().remove("roots");
    site["plants"][0]["east_m"] = json!(1.);
    site["plants"][0]["crown_survey"] = json!({
        "source":"Constructed mirrored crown", "taxon":"test tree",
        "west_m":0., "east_m":1.5, "south_m":0.5, "north_m":0.5, "clearance_m":0.
    });
    let mut east = run(&site)?;
    site["plants"][0]["crown_survey"]["west_m"] = json!(1.5);
    site["plants"][0]["crown_survey"]["east_m"] = json!(0.);
    let mut west = run(&site)?;
    let bed = PlotRect {
        west_m: 1.,
        east_m: 2.,
        south_m: 0.,
        north_m: 1.,
    };
    assert_eq!(
        east.stand_snapshot()
            .tree_cover(Some(bed))?
            .unwrap()
            .individual_crown_m2,
        1.
    );
    assert_eq!(
        west.stand_snapshot()
            .tree_cover(Some(bed))?
            .unwrap()
            .individual_crown_m2,
        0.
    );
    let sensor = |r: &Run| r.crown_profile(Metres(1.5), Metres(0.5), &[Metres(0.)]);
    assert!(sensor(&east)?.readings[0].ppfd < sensor(&west)?.readings[0].ppfd);
    let at = Tick(START + 900);
    let a = east.seek(at)?;
    let b = west.seek(at)?;
    assert_eq!(a.crown_light.as_ref().unwrap().clipped_projection_m2, 0.5);
    assert_eq!(a.plants[0].leaf_area_m2, b.plants[0].leaf_area_m2);
    assert!(a.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert!(a.budget.water_residual_m3.abs() < 1e-12);
    let hash = a.hash()?;
    east.seek(Tick(START))?;
    assert_eq!(east.seek(at)?.hash()?, hash);
    Ok(())
}

#[test]
fn a_transplanted_survey_follows_its_new_stem_on_only_the_planted_branch() -> Result<()> {
    use ecosim::{
        living::{PlannedPlanting, PlantingMethod, PlotRect},
        uptake::PlantId,
    };
    let site = include_bytes!("../../../data/croydon-planes.json");
    let mut base = Run::from_json(site)?;
    let start = base.garden().start();
    let at = Tick(start.0 + base.step_seconds());
    let source = &base.planting_templates()[0];
    let survey = source.crown_survey.as_ref().unwrap();
    assert_eq!(
        base.planting_stock_catalog()?[0].source_taxon,
        Some(survey.taxon.as_str())
    );
    let new_east = 30.;
    let new_north = 6.;
    let bounds = survey.bounds(new_east, new_north)?;
    let mut child = base.fork(start)?;
    let events = child.planting_events(&[PlannedPlanting {
        at,
        template: source.id,
        east_m: new_east,
        north_m: new_north,
        action: PlantingMethod::Transplant {
            root_zone: None,
            record: None,
        },
    }])?;
    child.schedule_many(events)?;
    child.seek(at)?;
    let area = PlotRect {
        west_m: new_east,
        east_m: new_east + 1.,
        south_m: new_north,
        north_m: new_north + 1.,
    };
    base.seek(at)?;
    assert_eq!(
        base.stand_snapshot()
            .tree_cover(Some(area))?
            .unwrap()
            .individual_crown_m2,
        0.
    );
    assert_eq!(
        child
            .stand_snapshot()
            .tree_cover(Some(area))?
            .unwrap()
            .individual_crown_m2,
        1.
    );
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("branch.archive");
    child.save(&path)?;
    let loaded = Run::load(&path)?;
    let tree = loaded
        .state()
        .plants
        .iter()
        .find(|p| p.id == PlantId(7))
        .unwrap();
    assert_eq!(
        tree.crown_survey
            .as_ref()
            .unwrap()
            .bounds(tree.east_m, tree.north_m)?,
        bounds
    );
    assert_eq!(loaded.state().hash()?, child.state().hash()?);
    Ok(())
}

#[test]
fn diffuse_sky_accumulates_overlap_without_changing_the_scene() -> Result<()> {
    use ecosim::{Metres, living::DiffuseTransmission};
    let mut scene = scenario();
    scene["plants"][1]["height_m"] = json!(1.4);
    let r = run(&scene)?;
    let hash = r.state().hash()?;
    let read = |z| r.diffuse_sky(Metres(1.), Metres(0.5), Metres(z));
    // Every ray intersects both 0.5 m squares immediately below their planes.
    let both = read(1.39)?;
    let expected = DiffuseTransmission::repeating_layer(1., 4.)?;
    assert!((both.horizontal - (-4_f64).exp()).abs() < 1e-12);
    assert!((both.spherical - expected.spherical).abs() < 1e-12);
    let gaps = read(1.0)?;
    assert!(gaps.horizontal > both.horizontal && gaps.horizontal < 1.);
    assert!(gaps.spherical <= gaps.horizontal);
    assert_eq!(read(1.4)?.horizontal, 1.);
    assert_eq!(read(2.)?.spherical, 1.);
    assert!(read(-0.1).is_err());
    assert!(read(f64::NAN).is_err());
    assert!(r.diffuse_sky(Metres(3.), Metres(0.5), Metres(0.)).is_err());
    assert_eq!(hash, r.state().hash()?);
    Ok(())
}

#[test]
fn diffuse_layer_obeys_bounds_and_matches_fine_sky_integral() -> Result<()> {
    use ecosim::living::DiffuseTransmission as Sky;
    assert!(Sky::repeating_layer(1.01, 1.).is_err());
    assert!(Sky::repeating_layer(1., -1.).is_err());
    assert!(Sky::repeating_layer(1., f64::INFINITY).is_err());
    assert_eq!(Sky::repeating_layer(0., 1.)?.spherical, 1.);
    assert_eq!(Sky::repeating_layer(0.5, 0.)?.horizontal, 1.);
    for tau in [1., 1.5, 2., 3.7] {
        let sky = Sky::repeating_layer(0.8, tau)?;
        let n = 4096;
        let fine = (0..n)
            .map(|i| {
                let mu = (f64::from(i) + 0.5) / f64::from(n);
                2. * mu * (-tau / mu).exp()
            })
            .sum::<f64>()
            / f64::from(n);
        assert!((sky.spherical - (0.2 + 0.8 * fine)).abs() < 0.001);
        assert!(0.2 <= sky.spherical && sky.spherical <= sky.horizontal);
    }
    Ok(())
}

#[test]
fn point_and_optical_exclusion_respect_edges_and_leave_state_intact() -> Result<()> {
    use ecosim::{Metres, living::CrownSensor, uptake::PlantId};
    let point = CrownSensor {
        point: true,
        omit: None,
    };
    let mut s = scenario();
    let heights = [Metres(0.), Metres(1.4)];
    assert!(
        run(&s)?
            .crown_profile_with(Metres(1.), Metres(0.5), &heights, point)
            .is_err()
    );
    s["environment"].as_object_mut().unwrap().remove("wall");
    s["events"] = json!([]);
    s["crown_light"]["directional"] = json!(true);
    s["environment"]["forcing"][0]["direct_normal_ppfd"] = json!(0.);
    s["plants"][0]["east_m"] = json!(1.);
    s["plants"][0]["roots"][1]["east_cells"] = json!(0);
    let tree = run(&s)?;
    let before = tree.state().hash()?;
    let omit = CrownSensor {
        point: true,
        omit: Some(PlantId(2)),
    };
    let read = |x, sensor| tree.crown_profile_with(Metres(x), Metres(0.5), &heights, sensor);
    // Each square has side 0.5 m and LAI 2. Both cover x=1.
    for (x, sensor, lai) in [
        (1., point, 4.),
        (1., omit, 2.),
        (0.75, omit, 2.),
        (1.25, omit, 0.),
    ] {
        let p = read(x, sensor)?;
        assert!((p.readings[0].leaf_area_index_above - lai).abs() < 1e-10);
        assert!((p.readings[0].ppfd - 120. * (-lai).exp()).abs() < 1e-10);
        assert_eq!(p.readings[1].ppfd, 120.);
    }
    assert!(
        read(
            1.,
            CrownSensor {
                point: true,
                omit: Some(PlantId(99))
            }
        )
        .is_err()
    );
    let exposure =
        tree.crown_exposure_with(Tick(START + 900), Metres(1.), Metres(0.5), &heights, omit)?;
    assert!((exposure.readings[0].received_mol_m2 - 120. * (-2_f64).exp() * 900e-6).abs() < 1e-10);
    assert_eq!(tree.state().hash()?, before);
    // Half a crown remains on the plot, with all of its leaf area.
    s["plants"][0]["east_m"] = json!(0.);
    let edge = run(&s)?.crown_profile_with(Metres(0.), Metres(0.5), &heights, omit)?;
    assert!((edge.readings[0].leaf_area_index_above - 4.).abs() < 1e-10);
    Ok(())
}

#[test]
fn directional_crowns_combine_with_buildings_and_conserve_photons() -> Result<()> {
    use ecosim::{Metres, living::CrownSensor};
    let mut s = scenario();
    s["events"] = json!([]);
    s["crown_light"]["directional"] = json!(true);
    // Use an explicit south-side building that casts solid shadow north at noon (northern hemisphere).
    s["environment"].as_object_mut().unwrap().remove("wall");
    s["environment"]["geometry"] = json!({
        "model": "site-beam-visibility",
        "provenance": "Synthetic directional crown + building verification",
        "buildings": [
            {"min_enu_m": [0.0, 0.0, 0.0], "max_enu_m": [0.75, 0.25, 4.0]}
        ]
    });
    // Place plant 0 in the building's north shadow (west half) and plant 1 in sunlit east half.
    s["plants"][0]["east_m"] = json!(0.375);
    s["plants"][0]["north_m"] = json!(0.625);
    s["plants"][0]["height_m"] = json!(1.2);
    s["plants"][1]["east_m"] = json!(1.5);
    s["plants"][1]["north_m"] = json!(0.5);
    s["plants"][1]["height_m"] = json!(1.4);

    let mut with_building = run(&s)?;
    let mut open = s.clone();
    open["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    let mut without_building = run(&open)?;

    let t = Tick(START + 900);
    // Point and pixel profiles in solid shadow vs sunlit ground before stepping.
    let shaded_px = with_building.crown_profile(Metres(0.375), Metres(0.625), &[Metres(0.)])?;
    assert!(shaded_px.readings[0].solid_shadow);
    assert_eq!(shaded_px.readings[0].ppfd_before_foliage, 120.);
    let shaded_pt = with_building.crown_profile_with(
        Metres(0.375),
        Metres(0.625),
        &[Metres(0.)],
        CrownSensor {
            point: true,
            omit: None,
        },
    )?;
    assert!(shaded_pt.readings[0].solid_shadow);
    assert!(
        (shaded_pt.readings[0].ppfd - 120. * shaded_pt.readings[0].canopy_transmission).abs()
            < 1e-10
    );

    // Every cell center's pixel crown_profile matches the integrated ground_ppfd.
    let mut expected_ground = Vec::new();
    for row in 0..4 {
        for col in 0..8 {
            let p = with_building.crown_profile(
                Metres(f64::from(col) * 0.25 + 0.125),
                Metres(f64::from(row) * 0.25 + 0.125),
                &[Metres(0.)],
            )?;
            expected_ground.push(p.readings[0].ppfd);
        }
    }

    let s_b = with_building.seek(t)?;
    let s_o = without_building.seek(t)?;
    let field = s_b.crown_light.as_ref().unwrap();
    for (got, exp) in field.ground_ppfd.iter().zip(&expected_ground) {
        assert!((got - exp).abs() < 1e-9, "ground {got} vs profile {exp}");
    }
    // Building reduces direct light on the shaded western plant, while the sunlit eastern plant matches open.
    assert!(s_b.plants[0].sampled_ppfd.unwrap() < s_o.plants[0].sampled_ppfd.unwrap());
    assert!(
        (s_b.plants[1].sampled_ppfd.unwrap() - s_o.plants[1].sampled_ppfd.unwrap()).abs() < 1e-10
    );
    let photons = s_b.photons.as_ref().unwrap();
    let balance =
        photons.assigned_to_leaves_mol + photons.intercepted_by_wood_mol + photons.unassigned_mol
            - photons.incident_mol;
    assert!(balance.abs() < 1e-10);
    assert!(s_b.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert!(s_b.budget.water_residual_m3.abs() < 1e-12);

    // Rewind and archive replay reproduce the exact state hash.
    let hash = s_b.hash()?;
    let tmp = tempfile::tempdir()?;
    let archive = tmp.path().join("building-directional.archive");
    with_building.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, hash);

    // Sloped terrain remains rejected in directional crown mode.
    let mut sloped = s.clone();
    sloped["environment"]["geometry"]["terrain"] = json!({
        "grid": {"columns": 2, "rows": 1, "width_m": 1.0},
        "vertex_up_m": [0.0, 0.5, 1.0, 0.0, 0.5, 1.0]
    });
    assert!(run(&sloped).is_err());
    Ok(())
}
