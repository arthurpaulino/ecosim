use ecosim::{
    Result, Tick,
    living::{CANOPY_MODEL, DEMO, Run},
};
use serde_json::{Value, json};

fn open_plot() -> Value {
    let mut doc: Value =
        serde_json::from_slice(include_bytes!("../../../data/layered.json")).unwrap();
    doc["environment"].as_object_mut().unwrap().remove("wall");
    doc["canopy_model"] = json!(CANOPY_MODEL);
    doc["plants"][1]["east_m"] = json!(0.5);
    doc["plants"][1]["structural_mol_c"] = json!(3.);
    doc["events"] = json!([{"at":1718972100,"sequence":1,"action":{"kind":"remove","plant":2}}]);
    doc
}

fn run(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12 * (1. + b.abs()), "{a} vs {b}");
}

#[test]
fn shared_canopy_counts_only_occupied_area_and_updates_after_removal() -> Result<()> {
    let mut doc = open_plot();
    let mut r = run(&doc)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    let step = r.step_seconds();
    let mut incident = 0.;
    let mut assigned = 0.;
    for t in (start.0..end.0).step_by(step as usize) {
        let light = r.garden().frame(Tick(t + step / 2))?.horizontal_ppfd[0];
        let lai: f64 = r.state().plants.iter().map(|p| p.leaf_area_m2).sum(); // 1 m² cell
        let expected_ppfd = light * (1. - (-lai).exp()) / lai;
        incident += light * 2. * step as f64 * 1e-6; // two cells, one empty
        assigned += expected_ppfd * lai * step as f64 * 1e-6;
        let state = r.seek(Tick(t + step))?;
        close(state.plants[0].sampled_ppfd.unwrap(), expected_ppfd);
        let b = state.photons.as_ref().unwrap();
        close(b.incident_mol, incident);
        close(b.assigned_to_leaves_mol, assigned);
        close(b.unassigned_mol, incident - assigned);
    }
    let hash = r.state().hash()?;
    doc["plants"].as_array_mut().unwrap().reverse();
    assert_eq!(run(&doc)?.seek(end)?.hash()?, hash);
    r.seek(start)?;
    assert_eq!(r.seek(end)?.hash()?, hash);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("canopy.json");
    r.save(&path)?;
    assert_eq!(Run::load(&path)?.state().hash()?, hash);
    Ok(())
}

#[test]
fn shade_and_night_limit_assigned_photons() -> Result<()> {
    let mut doc: Value = serde_json::from_slice(DEMO)?;
    doc["events"] = json!([]);
    doc["canopy_model"] = json!(CANOPY_MODEL);
    let mut shaded = run(&doc)?;
    doc["environment"].as_object_mut().unwrap().remove("wall");
    let mut clear = run(&doc)?;
    let start = clear.garden().start();
    let step = clear.step_seconds();
    let night = clear.seek(Tick(start.0 + step))?;
    assert_eq!(night.photons.as_ref().unwrap().incident_mol, 0.);
    assert!(night.plants.iter().all(|p| p.sampled_ppfd == Some(0.)));
    let end = Tick(start.0 + 86400);
    let shaded_light = shaded.seek(end)?.photons.as_ref().unwrap();
    let clear_light = clear.seek(end)?.photons.as_ref().unwrap();
    assert!(shaded_light.assigned_to_leaves_mol < clear_light.assigned_to_leaves_mol);
    close(shaded_light.incident_mol, clear_light.incident_mol);
    close(
        shaded_light.incident_mol,
        shaded_light.assigned_to_leaves_mol + shaded_light.unassigned_mol,
    );
    Ok(())
}

#[test]
fn layered_canopy_favours_the_taller_plant_and_intercepts_the_same_cell_total() -> Result<()> {
    use ecosim::living::LAYERED_CANOPY_MODEL;
    // A 1.4 m tree and a 1.2 m palm share one square-metre cell.
    let mut doc = open_plot();
    doc["canopy_model"] = json!(LAYERED_CANOPY_MODEL);
    doc["events"] = json!([]);
    let mut r = run(&doc)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    let step = r.step_seconds();
    let mut assigned = 0.;
    let mut lit_steps = 0;
    for t in (start.0..end.0).step_by(step as usize) {
        let light = r.garden().frame(Tick(t + step / 2))?.horizontal_ppfd[0];
        let lai: f64 = r.state().plants.iter().map(|p| p.leaf_area_m2).sum();
        // Extinction 0.5: the cell intercepts 1 - exp(-L / 2), however the plants share it.
        assigned += light * (1. - (-0.5 * lai).exp()) * step as f64 * 1e-6;
        let state = r.seek(Tick(t + step))?;
        let (tall, short) = (
            state.plants[0].sampled_ppfd.unwrap(),
            state.plants[1].sampled_ppfd.unwrap(),
        );
        if light > 0. {
            assert!(tall > short, "{tall} vs {short}");
            assert!(tall <= 0.5 * light * (1. + 1e-12));
            lit_steps += 1;
        }
        close(
            state.photons.as_ref().unwrap().assigned_to_leaves_mol,
            assigned,
        );
    }
    assert!(lit_steps > 0);
    let hash = r.state().hash()?;
    assert!(r.component_hashes().contains_key(LAYERED_CANOPY_MODEL));

    // The order of plants in the file does not matter, and equal heights share equally.
    doc["plants"].as_array_mut().unwrap().reverse();
    assert_eq!(run(&doc)?.seek(end)?.hash()?, hash);
    doc["plants"][0]["height_m"] = doc["plants"][1]["height_m"].clone();
    let mut level = run(&doc)?;
    for t in (start.0..end.0).step_by(step as usize) {
        let state = level.seek(Tick(t + step))?;
        let (a, b) = (
            state.plants[0].sampled_ppfd.unwrap(),
            state.plants[1].sampled_ppfd.unwrap(),
        );
        if a > 0. {
            // Heights part ways once the plants grow, so only the first lit step is level.
            close(a, b);
            break;
        }
    }
    Ok(())
}
