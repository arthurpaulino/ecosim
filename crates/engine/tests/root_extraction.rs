use ecosim::{Metres, Result, Tick, living::Run, uptake::PlantId};
use serde_json::{Value, json};

const EXAMPLE: &[u8] = include_bytes!("../../../data/soil-extraction-example.json");
const LAYERED: &[u8] = include_bytes!("../../../data/layered.json");

fn load(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}
fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-13,
        "{actual} versus {expected}"
    );
}

#[test]
fn fao_example_37_opening_water_and_depletion() -> Result<()> {
    let run = Run::from_json(EXAMPLE)?;
    let soil = run.soil_water_snapshot();
    for (id, stored, available) in [(1, 0.256, 0.160), (2, 0.201, 0.105)] {
        let zone = soil.root_zone_water(PlantId(id))?;
        near(zone.stored_water_m3, stored);
        near(zone.extractable_water_m3.unwrap(), available);
        let half = soil.soil_sample(
            Metres(f64::from(id) - 0.5),
            Metres(0.5),
            Metres(0.2),
            Metres(0.6),
        )?;
        near(half.extractable_water_depth_m.unwrap(), available / 2.);
    }
    Ok(())
}

#[test]
fn overlapping_roots_share_extractable_water_before_spatial_averaging() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(EXAMPLE)?;
    doc["environment"]["initial_water_m"] = json!([0.048, 0.100]);
    doc["water_m3_per_mol_gross_c"] = json!(100.);
    doc["physical_soil"]["zones"]["1"]["area"]["east_m"] = json!(2);
    doc["plants"][1]["root_zone"] = json!(1);
    // An unoccupied shallow zone splits both horizontal and vertical storage.
    doc["physical_soil"]["zones"]["2"]["area"]["west_m"] = json!(1.5);
    doc["physical_soil"]["zones"]["2"]["depth_m"] = json!(0.3);
    doc["physical_soil"]["irrigation_areas"]["1"] =
        json!({"west_m":0,"east_m":1,"south_m":0,"north_m":1});
    for grid in [json!(null), json!({"width_m":0.5,"columns":4,"rows":2})] {
        doc["physical_soil"]["landscape_grid"] = grid;
        let mut base = load(&doc)?;
        let start = base.garden().start();
        let step = base.step_seconds();
        let mut irrigated = base.fork(start)?;
        irrigated.schedule(serde_json::from_value(json!({
            "at":start.0 + step,"sequence":1,"action":{"kind":"irrigate_area","area":1,"volume_m3":0.050}
        }))?)?;
        let opening = base.soil_water_snapshot().root_zone_water(PlantId(1))?;
        near(opening.stored_water_m3, 0.148);
        near(opening.extractable_water_m3.unwrap(), 0.004);
        let end = Tick(start.0 + 2 * step);
        for (run, total) in [(&mut base, 0.004), (&mut irrigated, 0.006)] {
            run.seek(end)?;
            let s = run.state();
            near(s.budget.transpiration_m3, total);
            near(s.budget.water_residual_m3, 0.);
            for p in &s.plants {
                near(p.received_m3, total / 2.);
                assert!(p.unmet_m3 > 0.);
            }
            let zone = run.soil_water_snapshot().root_zone_water(PlantId(1))?;
            near(zone.extractable_water_m3.unwrap(), 0.);
            let digest = s.hash()?;
            let file = tempfile::NamedTempFile::new()?;
            run.save(file.path())?;
            let replay = Run::load(file.path())?;
            assert_eq!(digest, replay.state().hash()?);
            near(
                replay
                    .soil_water_snapshot()
                    .root_zone_water(PlantId(1))?
                    .extractable_water_m3
                    .unwrap(),
                0.,
            );
            run.seek(start)?;
            assert_eq!(run.seek(end)?.hash()?, digest);
        }
    }
    Ok(())
}

#[test]
fn individual_layer_limits_preserve_dry_opening_stores_and_reject_invalid_profiles() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(LAYERED)?;
    let example: Value = serde_json::from_slice(EXAMPLE)?;
    let field = "root_extraction_limit";
    doc["soil_profile"][field] = example["soil_profile"][field].clone();
    doc["soil_profile"][field]["theta_m3_m3"] = json!([0.02, 0.02]);
    let mut r = load(&doc)?;
    let first = Tick(r.garden().start().0 + r.step_seconds());
    near(r.seek(first)?.budget.transpiration_m3, 0.);
    near(r.state().soil_m3.iter().sum(), 0.00501);
    r.seek(r.garden().end_exclusive())?;
    assert!(r.state().budget.transpiration_m3 > 0.);
    near(r.state().budget.water_residual_m3, 0.);
    for bad in [
        json!([]),
        json!([0.02]),
        json!([-0.1, 0.01]),
        json!([0.02, 0.1]),
    ] {
        doc["soil_profile"][field]["theta_m3_m3"] = bad;
        assert!(load(&doc).is_err());
    }
    doc["soil_profile"][field]["theta_m3_m3"] = json!([0., 0.]);
    let mut zero = load(&doc)?;
    let mut baseline = Run::from_json(LAYERED)?;
    assert_eq!(
        zero.seek(zero.garden().end_exclusive())?.hash()?,
        baseline.seek(baseline.garden().end_exclusive())?.hash()?
    );
    assert_ne!(zero.manifest_hash()?, baseline.manifest_hash()?);
    Ok(())
}
