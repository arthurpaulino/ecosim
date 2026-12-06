use ecosim::{Result, Tick, living::Run, uptake::PlantId};
use serde_json::{Value, json};

const POPLARS: &[u8] = include_bytes!("../../../data/tilted-poplars.json");

fn scenario(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

#[test]
fn existing_material_reorients_without_changing_length_and_replays_across_a_fork() -> Result<()> {
    let mut run = Run::from_json(POPLARS)?;
    let start = run.state().at;
    let end = run.garden().end_exclusive();
    let middle = Tick((start.0 + end.0) / 2);
    let opening = run.woody_structure(PlantId(1))?;
    let region_length = |graph: &ecosim::living::WoodyStructure<'_>| {
        let count = graph.radial_axis.unwrap().turns_rad.len();
        graph.nodes[..=count]
            .windows(2)
            .map(|p| {
                let a = p[0].east_north_up_m;
                let b = p[1].east_north_up_m;
                (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
            })
            .sum::<f64>()
    };
    let length = region_length(&opening);
    let origin = opening.radial_axis.unwrap().distal_enu_m;
    run.seek(middle)?;
    let mut child = run.fork(middle)?;
    let state = run.seek(end)?;
    let hash = state.hash()?;
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-10);
    assert!(state.budget.water_residual_m3.abs() < 1e-10);
    let graph = run.woody_structure(PlantId(1))?;
    let axis = graph.radial_axis.unwrap();
    assert_eq!(axis.active_seconds, end.0 - start.0);
    assert!(axis.distal_enu_m[0] < origin[0] && axis.distal_enu_m[2] > origin[2]);
    assert!((region_length(&graph) - length).abs() < 1e-12);
    assert!(graph.nodes.last().unwrap().east_north_up_m[2] > axis.distal_enu_m[2]);
    assert_eq!(
        graph.nodes.last().unwrap().east_north_up_m[2],
        run.state().plants[0].height_m
    );
    assert_eq!(child.seek(end)?.hash()?, hash);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("axis.archive");
    child.save(&file)?;
    let loaded = Run::load(&file)?;
    assert_eq!(loaded.state().hash()?, hash);
    assert_eq!(
        serde_json::to_value(loaded.woody_structure(PlantId(1))?)?,
        serde_json::to_value(graph)?
    );
    Ok(())
}

#[test]
fn mirrored_tilts_have_mirrored_posture_and_unfunded_axes_hold_still() -> Result<()> {
    let mut d: Value = serde_json::from_slice(POPLARS)?;
    let path = "/woody_architecture/profiles/1/exemplars/0/nodes/1/east_north_up_m/0";
    let mut r = scenario(&d)?;
    let end = Tick(r.state().at.0 + 86400);
    let axis = r.seek(end)?.plants[0].radial_axis.as_ref().unwrap().clone();
    *d.pointer_mut(path).unwrap() = json!(-d.pointer(path).unwrap().as_f64().unwrap());
    let mut reflected = scenario(&d)?;
    let mirror = reflected.seek(end)?.plants[0].radial_axis.as_ref().unwrap();
    assert_eq!(axis.distal_enu_m[0], -mirror.distal_enu_m[0]);
    assert_eq!(axis.distal_enu_m[2], mirror.distal_enu_m[2]);
    d["growth_fraction"] = json!(0.);
    let mut static_axis = scenario(&d)?;
    let old = serde_json::to_value(&static_axis.state().plants[0].radial_axis)?;
    assert_eq!(
        serde_json::to_value(&static_axis.seek(end)?.plants[0].radial_axis)?,
        old
    );
    Ok(())
}

#[test]
fn equilibrium_converges_to_the_continuous_inclination_profile() -> Result<()> {
    let mut d: Value = serde_json::from_slice(POPLARS)?;
    let mut errors = Vec::new();
    for segments in [4, 16, 64] {
        d["woody_architecture"]["profiles"]["1"]["radial_response"]["segments"] = json!(segments);
        let mut run = scenario(&d)?;
        let end = run.garden().end_exclusive();
        run.seek(end)?;
        let graph = run.woody_structure(PlantId(2))?;
        let a = graph.radial_axis.unwrap();
        let p = graph.radial_response.unwrap();
        let length = a.segment_length_m * f64::from(segments);
        let expected = a.base_angle_rad
            * (-length * p.gravitropic_per_m_s / p.curvature_relaxation_per_s).exp();
        errors.push((a.distal_angle_rad - expected).abs());
    }
    assert!(errors[2] < errors[1] && errors[1] < errors[0]);
    Ok(())
}

#[test]
fn enough_diffuse_light_keeps_new_growth_upright_while_the_tilted_base_moves() -> Result<()> {
    let facade: Value = serde_json::from_slice(include_bytes!("../../../data/facade-shoot.json"))?;
    let mut d: Value = serde_json::from_slice(POPLARS)?;
    d["environment"] = facade["environment"].clone();
    d["step_seconds"] = facade["step_seconds"].clone();
    d["woody_architecture"]["profiles"]["1"]["shoot_response"] =
        facade["woody_architecture"]["profiles"]["1"]["shoot_response"].clone();
    d["plants"].as_array_mut().unwrap().truncate(1);
    d["plants"][0]["east_m"] = json!(5);
    for (diffuse, limited) in [(120., true), (400., false)] {
        d["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(diffuse);
        d["environment"]["forcing"][0]["total_horizontal_ppfd"] = json!(diffuse);
        let mut run = scenario(&d)?;
        let end = run.garden().end_exclusive();
        let before = Tick(end.0 - run.step_seconds());
        run.seek(before)?;
        let p = &run.state().plants[0];
        let tip = p.woody_tip().unwrap();
        let response = &d["woody_architecture"]["profiles"]["1"]["shoot_response"];
        let sensor = run.site_sky_view(
            [p.east_m + tip[0], p.north_m + tip[1], tip[2]].map(ecosim::Metres),
            response["azimuth_sectors"].as_u64().unwrap() as u32,
            response["elevation_bands"].as_u64().unwrap() as u32,
            || false,
        )?;
        run.seek(end)?;
        let p = &run.state().plants[0];
        assert!(
            (p.sampled_ppfd.unwrap() - diffuse * sensor.receiver.horizontal_sky_view_factor).abs()
                < 1e-10
        );
        let axis = p.radial_axis.as_ref().unwrap();
        assert!(axis.distal_angle_rad < axis.base_angle_rad);
        let tip = p.woody_tip().unwrap();
        let new_east = tip[0] - axis.distal_enu_m[0];
        if limited {
            assert!(new_east > 0.);
        } else {
            assert_eq!(new_east, 0.);
        }
        let graph = run.woody_structure(p.id)?;
        assert_eq!(tip, graph.nodes.last().unwrap().east_north_up_m);
        assert_eq!(
            graph.nodes[axis.turns_rad.len()].east_north_up_m,
            axis.distal_enu_m
        );
        assert!(run.state().budget.carbon_residual_mol_c.abs() < 1e-12);
    }
    Ok(())
}
