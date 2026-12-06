use ecosim::{Error, Result, Tick, living::Run, uptake::PlantId};
use serde_json::{Value, json};

fn strip(west_m: f64, east_m: f64) -> ecosim::living::PlotRect {
    ecosim::living::PlotRect {
        west_m,
        east_m,
        south_m: 0.,
        north_m: 1.,
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-13, "{a} versus {b}");
}

#[test]
fn water_attribution_distinguishes_supply_competition_and_closing_interventions() -> Result<()> {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/soil-extraction-example.json"))?;
    scene["water_m3_per_mol_gross_c"] = json!(100.);
    scene["environment"]["initial_water_m"] = json!([0.048, 0.100]);
    scene["physical_soil"]["zones"]["1"]["area"]["east_m"] = json!(2.);
    scene["physical_soil"]["irrigation_areas"]["1"] =
        json!({"west_m":0,"east_m":1,"south_m":0,"north_m":1});
    scene["plants"][1]["root_zone"] = json!(1);
    let mut base = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let start = base.state().at;
    let wet = Tick(start.0 + base.step_seconds());
    let end = Tick(wet.0 + base.step_seconds());
    let mut managed = base.fork(start)?;
    managed.schedule_many(serde_json::from_value(json!([
        {"at":wet,"sequence":1,"action":{"kind":"irrigate_area","area":1,"volume_m3":0.050}},
        {"at":wet,"sequence":2,"action":{"kind":"remove","plant":2}}
    ]))?)?;
    managed.seek(end)?;
    base.seek(end)?;
    let hash = managed.state().hash()?;
    let id = PlantId(1);
    let first = managed.plant_water_use(id, start, wet, || false)?;
    assert_eq!(first.present_steps, 1);
    assert_eq!(first.other_plants.len(), 1);
    near(first.total.received_m3, 0.002);
    near(first.total.shared_store_shortfall_m3, 0.002);
    near(first.total.unavailable_m3, first.total.requested_m3 - 0.004);
    near(first.other_plants[&PlantId(2)].received_m3, 0.002);
    let later = managed.plant_water_use(id, wet, end, || false)?;
    near(later.total.shared_store_shortfall_m3, 0.);
    near(later.total.received_m3, 0.002);
    assert!(later.other_plants.is_empty());
    let whole = managed.plant_water_use(id, start, end, || false)?;
    near(
        whole.total.received_m3,
        managed.state().plants[0].received_m3,
    );
    near(
        whole.total.shared_store_shortfall_m3 + whole.total.unavailable_m3,
        managed.state().plants[0].unmet_m3,
    );
    near(whole.layers[&0].received_m3, whole.total.received_m3);
    let removed = managed.plant_water_use(PlantId(2), start, end, || false)?;
    let districts = managed.planning_water_use(
        start,
        end,
        &[strip(0., 1.), strip(1., 2.), strip(0., 0.5)],
        || false,
    )?;
    let [west, east, half] = districts.areas.as_slice() else {
        panic!("district count")
    };
    near(west.rooted_requested_m3, whole.total.requested_m3);
    near(east.rooted_received_m3, removed.total.received_m3);
    near(
        east.rooted_unmet_m3,
        removed.total.unavailable_m3 + removed.total.shared_store_shortfall_m3,
    );
    near(
        west.soil_withdrawal_m3 + east.soil_withdrawal_m3,
        districts.plot_transpiration_m3,
    );
    near(
        west.received_from_outside_soil_m3,
        east.supplied_to_outside_plants_m3,
    );
    near(
        east.received_from_outside_soil_m3,
        west.supplied_to_outside_plants_m3,
    );
    // The half-column ends at the western plant's position. Its soil supplied
    // plants across that edge, and neither stem belongs to it.
    assert!(half.soil_withdrawal_m3 > 0.);
    near(half.soil_withdrawal_m3, west.soil_withdrawal_m3 / 2.);
    near(half.rooted_requested_m3, 0.);
    // Each stem accessed the same two columns. Their common footprint counts once
    // for either district, even though the eastern plant was removed after one step.
    near(west.requested_soil_footprint_m2, 2.);
    near(east.requested_soil_footprint_m2, 2.);
    near(half.requested_soil_footprint_m2, 0.);
    near(half.rooted_foliage.sampled_photons_mol, 0.);
    near(
        west.rooted_foliage.assimilation_mol_c + east.rooted_foliage.assimilation_mol_c,
        managed.state().budget.assimilation_mol_c,
    );
    let mut unedited = base.clone();
    let opening_leaves = unedited.seek(start)?.plants[1].leaf_area_m2;
    let exposure = &east.rooted_foliage;
    let leaf_seconds = opening_leaves * (wet.0 - start.0) as f64;
    near(exposure.leaf_area_time_m2_s, leaf_seconds);
    near(
        exposure.sampled_photons_mol,
        leaf_seconds * unedited.seek(wet)?.plants[1].sampled_ppfd.unwrap() * 1e-6,
    );
    assert!(exposure.assimilation_mol_c < exposure.potential_assimilation_mol_c);
    near(half.supplied_to_outside_plants_m3, half.soil_withdrawal_m3);
    assert_eq!(districts.closing_state_sha256, hash);
    assert_eq!(removed.present_steps, 1);
    assert!(!removed.present_at_close);
    assert!(
        managed
            .plant_water_use(PlantId(2), wet, end, || false)
            .is_err()
    );
    let unwatered = base.plant_water_use(id, wet, end, || false)?;
    near(unwatered.total.received_m3, 0.);
    near(unwatered.total.shared_store_shortfall_m3, 0.);
    assert!(unwatered.other_plants.contains_key(&PlantId(2)));
    let mut polls = 0;
    assert!(matches!(
        managed.plant_water_use(id, start, end, || {
            polls += 1;
            polls >= 3
        }),
        Err(Error::Cancelled)
    ));
    assert_eq!(managed.state().hash()?, hash);
    let path = tempfile::NamedTempFile::new()?;
    managed.save(path.path())?;
    let restored = Run::load(path.path())?.plant_water_use(id, start, end, || false)?;
    assert_eq!(
        serde_json::to_value(restored)?,
        serde_json::to_value(whole)?
    );
    Ok(())
}

#[test]
fn layered_demands_include_only_competitors_in_the_same_store_and_step() -> Result<()> {
    let mut run = Run::from_json(include_bytes!("../../../data/layered.json"))?;
    let start = run.state().at;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    let u = run.plant_water_use(PlantId(1), start, end, || false)?;
    let districts =
        run.planning_water_use(start, end, &[strip(0., 1.), strip(1., 2.)], || false)?;
    let west = &districts.areas[0];
    // The western tree's deep roots share an eastern store with the eastern tree.
    assert!(u.layers[&1].received_m3 > 0.);
    near(west.received_from_outside_soil_m3, u.layers[&1].received_m3);
    near(west.soil_withdrawal_m3, u.layers[&0].received_m3);
    near(
        districts.areas[1].supplied_to_outside_plants_m3,
        west.received_from_outside_soil_m3,
    );
    near(
        west.rooted_received_m3 + districts.areas[1].rooted_received_m3,
        districts.plot_transpiration_m3,
    );
    assert_eq!(u.layers.len(), 2);
    near(u.layers[&0].shared_store_shortfall_m3, 0.);
    assert!(u.layers[&1].shared_store_shortfall_m3 > 0.);
    near(u.total.received_m3, run.state().plants[0].received_m3);
    near(
        u.other_plants[&PlantId(2)].received_m3,
        run.state().plants[1].received_m3,
    );
    for (a, b) in [
        (start, start),
        (Tick(start.0 + 1), end),
        (start, Tick(end.0 + 1)),
    ] {
        assert!(run.plant_water_use(PlantId(1), a, b, || false).is_err());
    }
    Ok(())
}
