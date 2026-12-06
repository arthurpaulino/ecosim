use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/layered.json")).unwrap()
}

fn run(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-14, "{a} vs {b}");
}

#[test]
fn rain_and_irrigation_cascade_across_three_layers() -> Result<()> {
    let mut doc = fixture();
    let forcing = &mut doc["environment"]["forcing"][0];
    forcing["rain_m"] = json!(0.02);
    forcing["direct_normal_ppfd"] = json!(0);
    forcing["diffuse_horizontal_ppfd"] = json!(0);
    doc["soil_profile"]["lower"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "thickness_m":0.2,"capacity_m":[0.003,0.003],"initial_water_m":[0,0]
        }));
    let mut r = run(&doc)?;
    let end = r.garden().end_exclusive();
    let s = r.seek(end)?;
    // Two square metres, 20 mm of rain each, 40 litres of irrigation in cell 0.
    close(s.budget.rain_m3, 0.04);
    close(s.budget.irrigation_m3, 0.04);
    for (value, want) in s.soil_m3.iter().zip([0.01, 0.01, 0.02, 0.01001, 0.003, 0.]) {
        close(*value, want);
    }
    for (flux, want) in s.layer_fluxes.iter().zip([0.061, 0.035, 0.032]) {
        close(flux.downward_m3, want);
        close(flux.uptake_m3, 0.);
    }
    close(s.budget.drainage_m3, 0.032);
    close(s.budget.water_residual_m3, 0.);
    Ok(())
}

#[test]
fn adjacent_plants_share_a_deep_store_in_proportion_to_root_demand() -> Result<()> {
    let mut doc = fixture();
    doc["environment"]["initial_water_m"] = json!([0, 0]);
    let mut r = run(&doc)?;
    let tick = Tick(r.garden().start().0 + r.step_seconds());
    let s = r.seek(tick)?;
    // Same light and leaf area. Half of plant one's demand and all of plant two's
    // demand target the shared store. The unrooted wet store stays untouched.
    close(s.plants[0].received_m3, 0.00001 / 3.);
    close(s.plants[1].received_m3, 0.00001 * 2. / 3.);
    close(s.soil_m3[2], 0.004);
    close(s.soil_m3[3], 0.);
    close(s.layer_fluxes[1].uptake_m3, 0.00001);
    assert!(s.plants.iter().all(|p| p.unmet_m3 > 0.));
    let end = r.garden().end_exclusive();
    let hash = r.seek(end)?.hash()?;
    doc["plants"][0]["roots"].as_array_mut().unwrap().reverse();
    doc["plants"].as_array_mut().unwrap().reverse();
    assert_eq!(run(&doc)?.seek(end)?.hash()?, hash);
    r.seek(tick)?;
    assert_eq!(r.seek(end)?.hash()?, hash);
    Ok(())
}

#[test]
fn layer_balances_close_at_every_boundary_and_replay_from_archive() -> Result<()> {
    let mut r = run(&fixture())?;
    let initial = r.state().soil_m3.clone();
    let end = r.garden().end_exclusive();
    let start = r.garden().start();
    let step = r.step_seconds();
    for t in (start.0 + step..=end.0).step_by(step as usize) {
        let s = r.seek(Tick(t))?;
        let mut incoming = s.budget.rain_m3 + s.budget.irrigation_m3;
        for ((layer, original), flux) in s
            .soil_m3
            .chunks(2)
            .zip(initial.chunks(2))
            .zip(&s.layer_fluxes)
        {
            close(
                layer.iter().sum::<f64>() - original.iter().sum::<f64>(),
                incoming - flux.downward_m3 - flux.uptake_m3,
            );
            incoming = flux.downward_m3;
        }
        close(incoming, s.budget.drainage_m3);
        close(s.budget.carbon_residual_mol_c, 0.);
    }
    let hash = r.state().hash()?;
    let directory = tempfile::tempdir()?;
    let archive = directory.path().join("layered.json");
    r.save(&archive)?;
    let mut restored = Run::load(&archive)?;
    std::fs::remove_file(archive)?;
    assert_eq!(restored.state().hash()?, hash);
    restored.seek(start)?;
    assert_eq!(restored.seek(end)?.hash()?, hash);
    Ok(())
}

#[test]
fn invalid_soil_roots_and_transplant_support_are_rejected() {
    for (pointer, value) in [
        ("/plants/0/roots", json!([])),
        ("/plants/0/roots/1/layer", json!(2)),
        ("/plants/0/roots/1/parts", json!(0)),
        ("/plants/0/roots/1/east_cells", json!(-1)),
        ("/soil_profile/lower/0/thickness_m", json!(-1)),
        ("/soil_profile/lower/0/capacity_m", json!([0.5, 0.1])),
        ("/soil_profile/lower/0/initial_water_m", json!([0.3])),
    ] {
        let mut doc = fixture();
        *doc.pointer_mut(pointer).unwrap() = value;
        assert!(run(&doc).is_err(), "{pointer}");
    }
    let mut doc = fixture();
    doc["plants"][0]["roots"][1] = doc["plants"][0]["roots"][0].clone();
    assert!(run(&doc).is_err());
    let mut doc = fixture();
    let mut moved = doc["plants"][0].clone();
    moved["id"] = json!(3);
    moved["east_m"] = json!(1.5);
    doc["events"][0]["action"] = json!({"kind":"transplant","specimen":moved});
    assert!(run(&doc).is_err());
}
