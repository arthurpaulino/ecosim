use ecosim::{
    Result, Tick,
    living::{LeafMovement, PHOTOPERIOD_MODEL, Run, SeasonalTransfer},
    solar::{DaylightConvention, Site},
};
use serde_json::{Value, json};

fn dark_year() -> Value {
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/seasonal.json")).unwrap();
    doc["step_seconds"] = 21600.into();
    let weather = &mut doc["environment"]["forcing"][0];
    weather["direct_normal_ppfd"] = 0.into();
    weather["diffuse_horizontal_ppfd"] = 0.into();
    doc["organ_allocation"]["wood_maintenance_per_day"] = 0.into();
    doc["organ_allocation"]["root_maintenance_per_day"] = 0.into();
    doc["leaf_response"]["dark_respiration_umol_co2_m2_s"] = 0.into();
    doc
}

fn run(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

fn through_year(r: &mut Run) -> Result<Vec<SeasonalTransfer>> {
    let step = r.step_seconds();
    let end = r.garden().end_exclusive();
    let mut pulses = vec![];
    for t in (r.state().at.0 + step..=end.0).step_by(step as usize) {
        let s = r.seek(Tick(t))?;
        for receipt in &s.seasonal_transfers {
            assert!(t - step < receipt.sample_utc_s.0 && receipt.sample_utc_s.0 <= t);
            assert_eq!(receipt.plant.0, 1);
            pulses.push(receipt.clone());
        }
        close(s.budget.carbon_residual_mol_c, 0.);
        assert!(s.budget.water_residual_m3.abs() < 1e-10);
    }
    Ok(pulses)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} vs {b}");
}

#[test]
fn crossings_account_for_carbon_nitrogen_and_replay() -> Result<()> {
    let mut doc = dark_year();
    doc["events"] = json!([{"at":1704088800,"sequence":1,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":1,"mg_n":224}}}]);
    let mut r = run(&doc)?;
    assert!(r.component_hashes().contains_key(PHOTOPERIOD_MODEL));
    let pulses = through_year(&mut r)?;
    let [shed, flush] = pulses.as_slice() else {
        panic!("expected two pulses")
    };
    match shed.movement {
        LeafMovement::Shed {
            litter_mol_c,
            litter_mg_n,
        } => {
            close(litter_mol_c, 0.125);
            assert_eq!(litter_mg_n, 25);
        }
        _ => panic!("expected shedding"),
    }
    match flush.movement {
        LeafMovement::Flush {
            reserve_spent_mol_c,
            leaf_built_mol_c,
            respiration_mol_c,
        } => {
            close(reserve_spent_mol_c, 0.03);
            close(leaf_built_mol_c, 0.0225);
            close(respiration_mol_c, 0.0075);
        }
        _ => panic!("expected flushing"),
    }
    let s = r.state();
    let tree = &s.plants[0];
    close(tree.organs.as_ref().unwrap().leaf_mol_c, 0.1475);
    close(tree.reserve_mol_c, 0.09);
    close(s.plants[1].organs.as_ref().unwrap().leaf_mol_c, 0.25);
    let n = s.nitrogen.as_ref().unwrap();
    assert_eq!(tree.tracked_mg_n, 199);
    assert_eq!(n.surface[&0].residue_mg_n, 25);
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    close(n.surface[&0].residue_mol_c, 0.125);
    let hash = s.hash()?;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("archive");
    r.save(&path)?;
    assert_eq!(Run::load(&path)?.state().hash()?, hash);
    let mut branch = r.fork(r.garden().start())?;
    through_year(&mut branch)?;
    assert_eq!(branch.state().hash()?, hash);
    Ok(())
}

#[test]
fn timing_uses_daily_samples_across_step_sizes_latitudes_and_horizons() -> Result<()> {
    let mut doc = dark_year();
    let south = through_year(&mut run(&doc)?)?;
    doc["step_seconds"] = 86400.into();
    let daily = through_year(&mut run(&doc)?)?;
    assert_eq!(serde_json::to_value(&south)?, serde_json::to_value(daily)?);
    assert_eq!(south.len(), 2);
    assert!(
        south
            .iter()
            .all(|p| p.sample_utc_s.0.rem_euclid(86400) == 15 * 3600 + 32 * 60)
    );
    doc["photoperiod"]["convention"] = "standard_sunrise_sunset".into();
    let standard = through_year(&mut run(&doc)?)?;
    assert_eq!(standard.len(), 2);
    assert!(south[0].sample_utc_s < standard[0].sample_utc_s);
    assert!(south[1].sample_utc_s > standard[1].sample_utc_s);
    doc["environment"]["site"]["latitude_deg"] = 26.into();
    let north = through_year(&mut run(&doc)?)?;
    assert_eq!(north.len(), 2);
    assert!(matches!(north[0].movement, LeafMovement::Flush { .. }));
    assert!(matches!(north[1].movement, LeafMovement::Shed { .. }));
    doc["environment"]["site"]["latitude_deg"] = 0.into();
    assert!(through_year(&mut run(&doc)?)?.is_empty());
    Ok(())
}

#[test]
fn incoming_plants_miss_the_current_pulse_and_midseason_starts_wait() -> Result<()> {
    let mut doc = dark_year();
    let mut replacement = doc["plants"][0].clone();
    replacement["id"] = 3.into();
    let boundary = 1712772000; // 18:00 UTC, first six-hour boundary after April 10 noon at the site
    doc["events"] = json!([
       {"at":boundary,"sequence":1,"action":{"kind":"remove","plant":1}},
       {"at":boundary,"sequence":2,"action":{"kind":"transplant","specimen":replacement}}
    ]);
    let mut r = run(&doc)?;
    let s = r.seek(Tick(boundary))?;
    assert_eq!(s.seasonal_transfers.len(), 1);
    assert_eq!(s.seasonal_transfers[0].plant.0, 1);
    let incoming = &s.plants[1];
    assert_eq!(incoming.id.0, 3);
    close(incoming.organs.as_ref().unwrap().leaf_mol_c, 0.25);
    close(s.budget.carbon_residual_mol_c, 0.);
    doc["environment"]["forcing"][0]["start"] = boundary.into();
    doc["events"] = json!([]);
    let remaining = through_year(&mut run(&doc)?)?;
    assert_eq!(remaining.len(), 1);
    assert!(matches!(remaining[0].movement, LeafMovement::Flush { .. }));
    Ok(())
}

#[test]
fn configuration_and_daylight_limits_are_explicit() -> Result<()> {
    for (key, value) in [
        ("model", json!("unknown-photoperiod")),
        ("convention", json!("twilight")),
        ("shortening_hours", json!(-0.1)),
        ("lengthening_hours", json!(24.1)),
        ("forms", json!(["tree", "tree"])),
        ("forms", json!([])),
        ("flush_reserve_fraction", json!(1.1)),
        ("shed_leaf_fraction", json!(-0.1)),
    ] {
        let mut doc = dark_year();
        doc["photoperiod"][key] = value;
        assert!(run(&doc).is_err(), "{key}");
    }
    let mut doc = dark_year();
    doc["photoperiod"]
        .as_object_mut()
        .unwrap()
        .remove("convention");
    assert!(run(&doc).is_err());
    doc.as_object_mut().unwrap().remove("photoperiod");
    let mut r = run(&doc)?;
    assert!(!r.component_hashes().contains_key(PHOTOPERIOD_MODEL));
    assert!(through_year(&mut r)?.is_empty());
    let pole = Site {
        latitude_deg: 90.,
        longitude_deg: 0.,
    };
    for convention in [
        DaylightConvention::StandardSunriseSunset,
        DaylightConvention::GeometricCenter,
    ] {
        close(pole.daylight_hours(Tick(1718971200), convention)?, 24.);
        close(pole.daylight_hours(Tick(1734782400), convention)?, 0.);
    }
    Ok(())
}
