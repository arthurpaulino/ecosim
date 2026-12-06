use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

const INPUT: &[u8] = include_bytes!("../../../data/roof-rain.json");

fn fixture() -> Value {
    serde_json::from_slice(INPUT).unwrap()
}
fn run(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-13, "{a} versus {b}");
}

#[test]
fn clipped_roofs_route_the_storm_once_and_replay() -> Result<()> {
    let mut r = Run::from_json(INPUT)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    let state = r.seek(end)?;
    let roof = state.budget.roof_water.as_ref().unwrap();
    close(roof.exported_m3, 0.2);
    close(roof.runon_m3, 0.15);
    close(state.budget.rain_m3, 1.);
    close(state.budget.drainage_m3, 0.);
    close(state.budget.water_residual_m3, 0.);
    for (&water, expected) in state
        .soil_m3
        .iter()
        .zip([0.1, 0.4, 0.05, 0.25, 0., 0., 0., 0.])
    {
        close(water, expected);
    }
    let hash = state.hash()?;
    let account = r.interval_balance(start, end)?;
    let water = &account["balances"]["water_m3"];
    close(water["stocks"]["soil"]["difference"].as_f64().unwrap(), 0.8);
    close(water["inputs"]["rain"]["difference"].as_f64().unwrap(), 1.);
    close(
        water["outputs"]["roof_export"]["difference"]
            .as_f64()
            .unwrap(),
        0.2,
    );
    close(water["residual"].as_f64().unwrap(), 0.);
    let half = Tick((start.0 + end.0) / 2);
    close(
        r.seek(half)?.budget.roof_water.as_ref().unwrap().runon_m3,
        0.075,
    );
    let mut child = r.fork(half)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("roof.json");
    child.save(&path)?;
    assert_eq!(child.seek(end)?.hash()?, hash);
    assert_eq!(Run::load(&path)?.seek(end)?.hash()?, hash);
    let mut reversed = fixture();
    reversed["roof_routing"]["roofs"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(run(&reversed)?.seek(end)?.hash()?, hash);
    Ok(())
}

#[test]
fn roof_and_receiver_edges_survive_landscape_aggregation() -> Result<()> {
    let mut doc = fixture();
    for width in [1, 2, 5, 10] {
        doc["physical_soil"] = json!({"model":"physical-root-zones","zones":{},"irrigation_areas":{},"landscape_grid":{"columns":10/width,"rows":10/width,"width_m":width}});
        let mut r = run(&doc)?;
        let axes = serde_json::to_value(r.physical_soil_axes().unwrap())?;
        let edges = |key: &str| -> Vec<f64> {
            axes[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect()
        };
        let (xs, ys) = (edges("east_edges_m"), edges("north_edges_m"));
        let s = r.seek(r.garden().end_exclusive())?;
        let native = s.physical_water_m3.as_ref().unwrap();
        for (j, y) in ys.windows(2).enumerate() {
            for (i, x) in xs.windows(2).enumerate() {
                let depth = if (x[0] < 3. && y[0] < 5.) || (x[0] < 4. && y[0] >= 5.) {
                    0.
                } else if x[0] >= 5. && y[0] < 5. {
                    0.016
                } else {
                    0.01
                };
                close(
                    native[j * (xs.len() - 1) + i],
                    depth * (x[1] - x[0]) * (y[1] - y[0]),
                );
            }
        }
        close(s.soil_m3.iter().sum(), 0.8);
        close(s.budget.water_residual_m3, 0.);
    }
    Ok(())
}

#[test]
fn local_soil_subcolumns_follow_their_roof_and_downspout() -> Result<()> {
    let mut doc = fixture();
    // The strip crosses the roof edge, the open yard and the receiving bed.
    doc["physical_soil"] = json!({"model":"physical-root-zones","subdivision":"cell_local","zones":{},
        "irrigation_areas":{"1":{"west_m":1,"east_m":7,"south_m":1,"north_m":3}}});
    let mut run = run(&doc)?;
    run.seek(run.garden().end_exclusive())?;
    let soil = run.soil_water_snapshot();
    for (x, expected) in [(2., 0.), (4., 0.01), (6., 0.016)] {
        let sample = soil.sample_layer(ecosim::Metres(x), ecosim::Metres(2.), 0)?;
        close(sample.water_depth_m, expected);
    }
    close(run.state().budget.water_residual_m3, 0.);
    Ok(())
}

#[test]
fn roof_shelter_changes_existing_root_water_supply() -> Result<()> {
    let mut doc = fixture();
    let other: Value = serde_json::from_slice(include_bytes!("../../../data/layered.json"))?;
    let mut plant = other["plants"][0].clone();
    plant.as_object_mut().unwrap().remove("roots");
    plant["root_zone"] = json!(1);
    doc["plants"] = json!([plant]);
    doc["physical_soil"] = json!({"model":"physical-root-zones","zones":{"1":{"area":{"west_m":0,"east_m":3,"south_m":0,"north_m":5},"depth_m":0.1}},"irrigation_areas":{}});
    let mut routed = run(&doc)?;
    doc.as_object_mut().unwrap().remove("roof_routing");
    let mut control = run(&doc)?;
    let end = routed.garden().end_exclusive();
    let sheltered = &routed.seek(end)?.plants[0];
    assert_eq!(sheltered.received_m3, 0.);
    assert!(sheltered.unmet_m3 > 0.);
    assert!(control.seek(end)?.plants[0].received_m3 > 0.);
    assert!(control.state().budget.roof_water.is_none());
    Ok(())
}

#[test]
fn receiving_soil_admission_and_deep_drainage_close_separately() -> Result<()> {
    let mut doc = fixture();
    doc["model"] = json!("living-garden");
    doc.as_object_mut().unwrap().remove("soil_profile");
    doc["environment"]["capacity_m"] = json!([0.001, 0.001, 0.001, 0.001]);
    doc["surface_recession"] = json!({"model":"living-surface-recession","provenance":"Synthetic half-admission test","lower_water_m":0,"tau_seconds":100000,"rain_fraction":0.5});
    let mut r = run(&doc)?;
    let b = &r.seek(r.garden().end_exclusive())?.budget;
    close(b.surface_water.as_ref().unwrap().unadmitted_rain_m3, 0.4);
    close(b.roof_water.as_ref().unwrap().exported_m3, 0.2);
    assert!(b.drainage_m3 > 0.);
    close(b.water_residual_m3, 0.);
    Ok(())
}

#[test]
fn ambiguous_or_out_of_domain_plumbing_fails_at_load() {
    for mutate in 0..6 {
        let mut v = fixture();
        match mutate {
            0 => v["roof_routing"]["roofs"][1]["building_index"] = json!(0),
            1 => v["roof_routing"]["roofs"][0]["outlet"]["area"]["west_m"] = json!(2),
            2 => v["roof_routing"]["roofs"][0]["outlet"]["area"]["east_m"] = json!(11),
            3 => v["roof_routing"]["roofs"][0]["building_index"] = json!(255),
            4 => v["roof_routing"]["provenance"] = json!(" "),
            _ => v["roof_routing"]["roofs"][1]["outlet"]["area"] = json!({}),
        }
        assert!(run(&v).is_err(), "accepted invalid case {mutate}");
    }
}

const TRIANGLE: &[u8] = include_bytes!("../../../data/oblique-roof.json");

#[test]
fn oblique_roof_has_matching_beam_mask_and_fractional_rain_area() -> Result<()> {
    let mut scenario: Value = serde_json::from_slice(TRIANGLE)?;
    let mut base = run(&scenario)?;
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let samples = base.garden().frame(start)?;
    assert_eq!(samples.horizontal_ppfd[0], 120.);
    assert!(samples.horizontal_ppfd[3] > 120.);
    let state = base.seek(end)?;
    assert_eq!(state.soil_m3, [0., 0.125, 0.125, 0.25, 0., 0., 0., 0.]);
    let hash = state.hash()?;
    let mut branch = base.fork(start)?;
    assert_eq!(branch.seek(end)?.hash()?, hash);
    // Explicitly closed clockwise ring describes the same building.
    scenario["environment"]["geometry"]["buildings"][0]["footprint_en_m"] =
        json!([[0, 0], [0, 10], [10, 0], [0, 0]]);
    assert_eq!(run(&scenario)?.seek(end)?.hash()?, hash);
    for width in [1, 2, 5, 10] {
        scenario["physical_soil"] = json!({"model":"physical-root-zones","zones":{},"irrigation_areas":{},"landscape_grid":{"columns":10/width,"rows":10/width,"width_m":width}});
        let mut regridded = run(&scenario)?;
        let state = regridded.seek(end)?;
        close(state.budget.rain_m3, 1.);
        close(state.budget.roof_water.as_ref().unwrap().exported_m3, 0.5);
        close(state.soil_m3.iter().sum(), 0.5);
        close(state.budget.water_residual_m3, 0.);
    }
    Ok(())
}

#[test]
fn roof_mask_handles_touching_triangles_outlets_and_plot_clipping() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(TRIANGLE)?;
    let end = run(&doc)?.garden().end_exclusive();
    let buildings = &mut doc["environment"]["geometry"]["buildings"];
    buildings
        .as_array_mut()
        .unwrap()
        .push(json!({"footprint_en_m":[[10,10],[0,10],[10,0]],"base_up_m":0,"top_up_m":2}));
    doc["roof_routing"]["roofs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"building_index":1,"outlet":{"kind":"outside"}}));
    close(
        run(&doc)?
            .seek(end)?
            .budget
            .roof_water
            .as_ref()
            .unwrap()
            .exported_m3,
        1.,
    );
    doc["environment"]["geometry"]["buildings"][1]["footprint_en_m"][1] = json!([0, 9]);
    assert!(run(&doc).is_err());
    let mut doc: Value = serde_json::from_slice(TRIANGLE)?;
    doc["roof_routing"]["roofs"][0]["outlet"] =
        json!({"kind":"soil","area":{"west_m":8,"east_m":10,"south_m":8,"north_m":10}});
    let mut onplot = run(&doc)?;
    let state = onplot.seek(end)?;
    close(state.budget.roof_water.as_ref().unwrap().runon_m3, 0.5);
    close(state.soil_m3[3], 0.75);
    // The part west of the plot contributes no water (6 x 6 / 2 on-plot).
    doc["environment"]["geometry"]["buildings"][0]["footprint_en_m"] =
        json!([[-4, 0], [6, 0], [-4, 10]]);
    close(
        run(&doc)?
            .seek(end)?
            .budget
            .roof_water
            .as_ref()
            .unwrap()
            .runon_m3,
        0.18,
    );
    Ok(())
}

#[test]
fn malformed_prisms_fail_at_load() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(TRIANGLE)?;
    for ring in [
        json!([[0, 0], [1, 0]]),
        json!([[0, 0], [5, 0], [10, 0], [0, 10]]),
        json!([[0, 0], [10, 0], [1, 1], [0, 10]]),
        json!([[0, 0], [5, 5], [0, 5], [5, 0]]),
        json!([[0, 0], [10, 0], [0, 10], [10, 0]]),
    ] {
        doc["environment"]["geometry"]["buildings"][0]["footprint_en_m"] = ring;
        assert!(run(&doc).is_err());
    }
    doc["environment"]["geometry"]["buildings"][0]["footprint_en_m"] =
        json!([[0, 0], [10, 0], [0, 10]]);
    doc["environment"]["geometry"]["buildings"][0]["top_up_m"] = json!(0);
    assert!(run(&doc).is_err());
    Ok(())
}

#[test]
fn dated_construction_casts_shade_at_placement_and_routes_only_later_rain() -> Result<()> {
    use ecosim::living::{Event, PlotRect};
    let mut doc: Value = serde_json::from_slice(TRIANGLE)?;
    let stock: Value = serde_json::from_slice(include_bytes!("../../../data/layered.json"))?;
    doc["plants"] = json!([stock["plants"][0]]);
    doc["light_sample_seconds"] = json!(300);
    let prism = doc["environment"]["geometry"]["buildings"][0].clone();
    let mut permanent = run(&doc)?;
    doc["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    doc.as_object_mut().unwrap().remove("roof_routing");
    let mut open = run(&doc)?;
    let start = open.garden().start();
    let end = open.garden().end_exclusive();
    let at = Tick((start.0 + end.0) / 2);
    let event: Event = serde_json::from_value(json!({
        "sequence":1,"at":at,"action":{"kind":"place_building","prism":prism}
    }))?;
    let mut built = open.fork(start)?;
    built.schedule(event.clone())?;
    let manifest = built.manifest_hash()?;
    let mut overlapping = event;
    overlapping.sequence += 1;
    assert!(built.schedule(overlapping).is_err());
    assert_eq!(built.manifest_hash()?, manifest);

    let before = Tick(at.0 - open.step_seconds());
    assert_eq!(built.seek(before)?.hash()?, open.seek(before)?.hash()?);
    let reference = permanent.garden().light_weather_at_boundary(at)?;
    let clear = open.garden().light_weather_at_boundary(at)?;
    assert_ne!(reference.shadowed, clear.shadowed);
    built.seek(at)?;
    assert_eq!(
        built
            .garden()
            .light_weather_at_boundary(at)?
            .horizontal_ppfd,
        reference.horizontal_ppfd
    );
    assert_eq!(built.state().soil_m3, open.seek(at)?.soil_m3);
    assert_eq!(
        built
            .state()
            .budget
            .roof_water
            .as_ref()
            .unwrap()
            .exported_m3,
        0.
    );
    let point = [2.5, 2.5, 0.].map(ecosim::Metres);
    let dose = |r: &Run, a, b| -> Result<f64> {
        Ok(r.site_light_exposure(a, b, point, None, || false)?
            .before_foliage_mol_m2)
    };
    close(
        dose(&built, start, end)?,
        dose(&open, start, at)? + dose(&permanent, at, end)?,
    );

    let hash = built.seek(end)?.hash()?;
    close(built.state().budget.water_residual_m3, 0.);
    let exported = built
        .state()
        .budget
        .roof_water
        .as_ref()
        .unwrap()
        .exported_m3;
    let permanent_export = permanent
        .seek(end)?
        .budget
        .roof_water
        .as_ref()
        .unwrap()
        .exported_m3;
    close(exported, permanent_export / 2.);
    let shaded = built.state().plants[0].sampled_ppfd.unwrap();
    assert_eq!(shaded, permanent.state().plants[0].sampled_ppfd.unwrap());
    assert!(shaded < open.seek(end)?.plants[0].sampled_ppfd.unwrap());
    let plot = PlotRect {
        west_m: 0.,
        south_m: 0.,
        east_m: 10.,
        north_m: 10.,
    };
    close(
        built
            .planning_area(plot)?
            .rain_since_opening
            .exported_from_these_roofs_m3,
        exported,
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("placed.archive");
    built.save(&path)?;
    let mut restored = open.load_related(&path, || false)?;
    assert_eq!(restored.state().hash()?, hash);
    restored.seek(start)?;
    assert!(restored.garden().geometry().is_none());
    assert_eq!(restored.seek(end)?.hash()?, hash);
    Ok(())
}
