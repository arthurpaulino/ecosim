use ecosim::{
    Result, Tick,
    living::{DEMO, Run},
};
use serde_json::{Value, json};

#[test]
fn root_uptake_credits_bulk_loss_locally_and_preserves_all_water() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(DEMO)?;
    scene["surface_recession"] = json!({"model":"living-surface-recession","lower_water_m":0,"tau_seconds":3600,"rain_fraction":0.5,"provenance":"synthetic budget test"});
    scene["events"] = json!([]);
    for f in scene["environment"]["forcing"].as_array_mut().unwrap() {
        for key in ["start", "end"] {
            f[key] = json!(f[key].as_i64().unwrap() + 43200);
        }
        f["rain_m"] = json!(0.004);
        f["diffuse_horizontal_ppfd"] = json!(1000);
    }
    let mut leafless = scene.clone();
    leafless["plants"] = json!([]);
    let mut base = Run::from_json(&serde_json::to_vec(&leafless)?)?;
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let end = Tick(run.garden().start().0 + run.step_seconds());
    let no_plants = base.seek(end)?;
    let b = &run.seek(end)?.budget;
    let s = b.surface_water.as_ref().unwrap();
    assert!(s.unresolved_drydown_m3 > 0. && s.drydown_covered_by_uptake_m3 > 0.);
    assert!(s.drydown_covered_by_uptake_m3 <= b.transpiration_m3 + 1e-14);
    assert!((s.unadmitted_rain_m3 - b.rain_m3 / 2.).abs() < 1e-14);
    assert!(
        (s.unresolved_drydown_m3 + s.drydown_covered_by_uptake_m3
            - no_plants
                .budget
                .surface_water
                .as_ref()
                .unwrap()
                .unresolved_drydown_m3)
            .abs()
            < 1e-12
    );
    assert!(b.water_residual_m3.abs() < 1e-12);
    let account = run.interval_balance(run.garden().start(), end)?;
    let water = &account["balances"]["water_m3"];
    assert!(
        water["outputs"]["unadmitted_rain"]["difference"]
            .as_f64()
            .unwrap()
            > 0.
    );
    assert!(
        water["outputs"]["unresolved_drydown"]["difference"]
            .as_f64()
            .unwrap()
            > 0.
    );
    assert!(water["residual"].as_f64().unwrap().abs() < 1e-12);
    scene["surface_recession"]["lower_water_m"] = json!(5.);
    assert!(Run::from_json(&serde_json::to_vec(&scene)?).is_err());
    Ok(())
}

#[test]
fn undifferentiated_loss_cannot_silently_drain_a_layered_profile() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(include_bytes!("../../../data/layered.json"))?;
    scene["surface_recession"] = json!({"model":"living-surface-recession","lower_water_m":0,"tau_seconds":3600,"rain_fraction":1,"provenance":"conservation test"});
    assert!(Run::from_json(&serde_json::to_vec(&scene)?).is_err());
    Ok(())
}
