use ecosim::{Result, living::Run, uptake::PlantId};
use serde_json::{Value, json};

const SCENE: &[u8] = include_bytes!("../../../data/woody-specimens.json");

#[test]
fn growth_and_branch_recovery_preserve_specimen_structure() -> Result<()> {
    let mut run = Run::from_json(SCENE)?;
    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    let labels: std::collections::BTreeSet<_> = run
        .state()
        .plants
        .iter()
        .map(|p| run.woody_structure(p.id).map(|s| s.exemplar))
        .collect::<Result<_>>()?;
    assert!(labels.len() > 1);
    let id = PlantId(1);
    let opening = serde_json::to_value(run.woody_structure(id)?)?;
    let mut child = run.fork(start)?;
    child.seek(end)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("child.json");
    child.save(&path)?;
    let closed = serde_json::to_value(Run::load(&path)?.woody_structure(id)?)?;
    run.seek(end)?;
    assert_eq!(closed, serde_json::to_value(run.woody_structure(id)?)?);
    assert_eq!(opening["specimen_seed"], closed["specimen_seed"]);
    assert_eq!(opening["exemplar"], closed["exemplar"]);
    let before = opening["nodes"].as_array().unwrap();
    let after = closed["nodes"].as_array().unwrap();
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(after) {
        assert_eq!(a["parent"], b["parent"]);
    }
    let top = |nodes: &[Value]| {
        nodes
            .iter()
            .map(|n| n["east_north_up_m"][2].as_f64().unwrap())
            .fold(0., f64::max)
    };
    assert_ne!(top(before), top(after));
    assert_eq!(top(after), run.state().plants[0].height_m);
    Ok(())
}

#[test]
fn disconnected_graphs_and_unsupported_stock_fail_before_advancing() {
    let base: Value = serde_json::from_slice(SCENE).unwrap();
    for (path, value) in [
        (
            "/woody_architecture/profiles/1/exemplars/0/nodes/1/parent",
            json!(1),
        ),
        (
            "/woody_architecture/profiles/1/exemplars/0/nodes/1/parent",
            Value::Null,
        ),
        ("/plants/0/woody_profile", json!(2)),
        ("/plants/0/form", json!("grass")),
    ] {
        let mut bad = base.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(
            Run::from_json(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{path}"
        );
    }
}

const FACADE: &[u8] = include_bytes!("../../../data/facade-shoot.json");

fn chamber(doc: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}

#[test]
fn a_mirrored_opening_only_biases_light_limited_new_extension() -> Result<()> {
    let west: Value = serde_json::from_slice(FACADE)?;
    let mut east = west.clone();
    east["environment"]["geometry"]["buildings"][0] =
        json!({"min_enu_m":[6.,-15.,0.],"max_enu_m":[10.,25.,9.]});
    for (flux, expect_lean) in [(120., true), (400., false)] {
        let mut tips = Vec::new();
        for mut site in [west.clone(), east.clone()] {
            site["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(flux);
            site["environment"]["forcing"][0]["total_horizontal_ppfd"] = json!(flux);
            let mut r = chamber(&site)?;
            let start = r.garden().start();
            let first = ecosim::Tick(start.0 + 86400);
            let end = r.garden().end_exclusive();
            let id = PlantId(1);
            let opening = serde_json::to_value(r.woody_structure(id)?)?["nodes"]
                .as_array()
                .unwrap()
                .clone();
            let s = r.seek(first)?;
            let l = s.plants[0].leader.as_ref().unwrap();
            assert_eq!(l.tip_enu_m[0], l.initial_tip_enu_m[0]);
            assert!(l.tip_enu_m[2] > l.initial_tip_enu_m[2]);
            let history = l.last_complete.as_ref().unwrap();
            assert_eq!(history.direct_mol_m2, 0.);
            assert!(history.source_moment_en_mol_m2[0].abs() > 0.);
            assert_eq!(history.diffuse_mol_m2 / (86400. * 1e-6) < 100., expect_lean);
            let s = r.seek(end)?;
            assert!(
                s.budget.water_residual_m3.abs() < 1e-12
                    && s.budget.carbon_residual_mol_c.abs() < 1e-12
            );
            let shape = r.woody_structure(id)?;
            let l = shape.leader.unwrap();
            assert!(l.tip_enu_m[2] > l.initial_tip_enu_m[2]);
            let nodes = serde_json::to_value(&shape.nodes)?;
            assert_eq!(&nodes.as_array().unwrap()[..opening.len()], &opening[..]);
            tips.push(l.tip_enu_m);
        }
        if expect_lean {
            assert!(tips[0][0] > 0. && tips[1][0] < 0.);
        } else {
            assert_eq!((tips[0][0], tips[1][0]), (0., 0.));
        }
        assert!((tips[0][0] + tips[1][0]).abs() < 1e-12);
        assert!((tips[0][2] - tips[1][2]).abs() < 1e-12);
    }
    let mut uniform = west;
    uniform["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry");
    uniform["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(60.);
    uniform["environment"]["forcing"][0]["total_horizontal_ppfd"] = json!(60.);
    let mut r = chamber(&uniform)?;
    let s = r.seek(r.garden().end_exclusive())?;
    let l = s.plants[0].leader.as_ref().unwrap();
    assert_eq!(l.lateral_per_vertical_en, [0., 0.]);
    assert!(l.tip_enu_m[2] > l.initial_tip_enu_m[2]);
    Ok(())
}

#[test]
fn beam_and_diffuse_exposure_survive_partial_window_fork_and_reload() -> Result<()> {
    let mut site: Value = serde_json::from_slice(FACADE)?;
    // Unobstructed direct beam, then the same source fully masked by a high roof.
    let geometry = site["environment"]
        .as_object_mut()
        .unwrap()
        .remove("geometry")
        .unwrap();
    site["light_sample_seconds"] = json!(300);
    let forcing = &mut site["environment"]["forcing"][0];
    forcing
        .as_object_mut()
        .unwrap()
        .remove("total_horizontal_ppfd");
    forcing["ppfd_timing"] = json!("geometric_daylight");
    forcing["diffuse_horizontal_ppfd"] = json!(15.);
    forcing["direct_normal_ppfd"] = json!(200.);
    let mut r = chamber(&site)?;
    let end = r.garden().end_exclusive();
    let at = ecosim::Tick(r.garden().start().0 + 43200);
    r.seek(at)?;
    let child = r.fork(at)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("partial");
    child.save(&path)?;
    let mut reopened = Run::load(&path)?;
    let expected = r.seek(end)?.hash()?;
    assert_eq!(reopened.seek(end)?.hash()?, expected);
    let l = r.state().plants[0].leader.as_ref().unwrap();
    assert!(l.last_complete.as_ref().unwrap().direct_mol_m2 > 0.);
    assert!(l.last_complete.as_ref().unwrap().diffuse_mol_m2 > 0.);
    site["environment"]["geometry"] = geometry;
    site["environment"]["geometry"]["buildings"] =
        json!([{"min_enu_m":[-5000.,-5000.,2.],"max_enu_m":[5000.,5000.,3.]}]);
    let mut covered = chamber(&site)?;
    let s = covered.seek(end)?;
    let l = s.plants[0].leader.as_ref().unwrap();
    assert_eq!(l.last_complete.as_ref().unwrap().direct_mol_m2, 0.);
    assert_eq!(l.last_complete.as_ref().unwrap().diffuse_mol_m2, 0.);
    assert_eq!(l.tip_enu_m, l.initial_tip_enu_m);
    Ok(())
}

#[test]
fn reillumination_preserves_the_old_bend_and_extension_length() -> Result<()> {
    let mut site: Value = serde_json::from_slice(FACADE)?;
    let mut high = site["environment"]["forcing"][0].clone();
    let start = high["start"].as_i64().unwrap();
    site["environment"]["forcing"][0]["end"] = json!(start + 86400);
    high["start"] = json!(start + 86400);
    high["total_horizontal_ppfd"] = json!(400.);
    high["diffuse_horizontal_ppfd"] = json!(400.);
    site["environment"]["forcing"]
        .as_array_mut()
        .unwrap()
        .push(high);
    site["canopy_model"] = json!("horizontal-canopy");
    let mut r = chamber(&site)?;
    let second = r.seek(ecosim::Tick(start + 2 * 86400))?;
    let turn = second.plants[0].leader.as_ref().unwrap().tip_enu_m;
    assert!(turn[0] > 0.);
    let s = r.seek(r.garden().end_exclusive())?;
    let l = s.plants[0].leader.as_ref().unwrap();
    assert_eq!(l.tip_enu_m[0], turn[0]);
    assert!(l.tip_enu_m[2] > turn[2]);
    assert!(l.turns_enu_m.contains(&turn));
    let mut prev = l.initial_tip_enu_m;
    let mut length = 0.;
    for &point in l.turns_enu_m.iter().chain(std::iter::once(&l.tip_enu_m)) {
        length += (point[0] - prev[0])
            .hypot(point[1] - prev[1])
            .hypot(point[2] - prev[2]);
        prev = point;
    }
    assert!((l.upright_equivalent_height_m - l.initial_tip_enu_m[2] - length).abs() < 1e-12);
    assert!(l.upright_equivalent_height_m > s.plants[0].height_m);
    let photons = s.photons.as_ref().unwrap();
    assert!(
        (photons.incident_mol - photons.assigned_to_leaves_mol - photons.unassigned_mol).abs()
            < photons.incident_mol * 1e-12
    );
    Ok(())
}

#[test]
fn spread_measures_opposite_sides_and_crossings_above_the_requested_height() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(SCENE)?;
    scene["plants"][0]["height_m"] = json!(4.);
    // A branch crosses the east strip between its nodes, while a long low limb
    // is excluded by the crown base. The spur on the west lies on the strip axis.
    let nodes = json!([
        {"parent":null,"east_north_up_m":[0,0,0]},
        {"parent":0,"east_north_up_m":[0,0,2]},
        {"parent":1,"east_north_up_m":[3,-1,4]},
        {"parent":2,"east_north_up_m":[3,1,4]},
        {"parent":1,"east_north_up_m":[-2,0,4]},
        {"parent":0,"east_north_up_m":[0,-20,1]}
    ]);
    let library = &mut scene["woody_architecture"]["profiles"]["1"];
    library["exemplars"] = json!([{"label":"survey cross section","nodes":nodes}]);
    let run = chamber(&scene)?;
    let graph = run.woody_structure(PlantId(1))?;
    let spread = graph.spread_above(1.)?;
    assert_eq!(spread.radii_ccw_from_east_m.len(), 72);
    assert_eq!(spread.radii_ccw_from_east_m[0], 3.);
    assert_eq!(spread.radii_ccw_from_east_m[36], 2.);
    assert_eq!(spread.maximum_opposed_diameter_m, 5.);
    // From the west spur to either endpoint of the crossing branch.
    let exact_span = 5_f64.hypot(1.);
    let [lower, upper] = spread.horizontal_span_bounds_m;
    assert!(lower <= exact_span && exact_span <= upper);
    assert!(spread.maximum_opposed_diameter_m < lower);
    assert!(graph.spread_above(0.)?.maximum_opposed_diameter_m >= 20.);
    assert!(graph.spread_above(4.).is_err());
    assert!(graph.spread_above(f64::NAN).is_err());

    // Reversing every horizontal coordinate swaps all pairs without changing span.
    for n in scene["woody_architecture"]["profiles"]["1"]["exemplars"][0]["nodes"]
        .as_array_mut()
        .unwrap()
    {
        for k in 0..2 {
            let x = &mut n["east_north_up_m"][k];
            *x = json!(-x.as_f64().unwrap());
        }
    }
    let reversed = chamber(&scene)?;
    let west = reversed.woody_structure(PlantId(1))?.spread_above(1.)?;
    assert_eq!(
        west.maximum_opposed_diameter_m,
        spread.maximum_opposed_diameter_m
    );
    for i in 0..72 {
        assert_eq!(
            west.radii_ccw_from_east_m[(i + 36) % 72],
            spread.radii_ccw_from_east_m[i]
        );
    }
    Ok(())
}

fn carbon_facade() -> Result<Value> {
    let mut scene: Value = serde_json::from_slice(FACADE)?;
    let response = &mut scene["woody_architecture"]["profiles"]["1"]["shoot_response"];
    response
        .as_object_mut()
        .unwrap()
        .remove("adequate_mean_ppfd_umol_m2_s");
    response["carbon_adequacy"] = json!("maintenance");
    // Hold size and the position of the light sensor fixed across treatments.
    scene["growth_fraction"] = json!(0.);
    Ok(scene)
}

#[test]
fn diffuse_carbon_supply_distinguishes_equal_doses_and_water_shortage() -> Result<()> {
    let mut doses = Vec::new();
    for (pulsed, dry) in [(false, false), (true, false), (false, true)] {
        let mut site = carbon_facade()?;
        if dry {
            site["environment"]["initial_water_m"] = json!([0.]);
        }
        let forcing = &mut site["environment"]["forcing"][0];
        let start = forcing["start"].as_i64().unwrap();
        let end = start + 86400;
        let flux = if pulsed { 2400. } else { 100. };
        forcing["diffuse_horizontal_ppfd"] = json!(flux);
        forcing["total_horizontal_ppfd"] = json!(flux);
        forcing["end"] = json!(if pulsed { start + 3600 } else { end });
        if pulsed {
            let mut dark = forcing.clone();
            dark["start"] = json!(start + 3600);
            dark["end"] = json!(end);
            dark["diffuse_horizontal_ppfd"] = json!(0.);
            dark["total_horizontal_ppfd"] = json!(0.);
            site["environment"]["forcing"]
                .as_array_mut()
                .unwrap()
                .push(dark);
        }
        let mut run = chamber(&site)?;
        let split = ecosim::Tick(start + 1800);
        run.seek(split)?;
        let mut branch = run.fork(split)?;
        let s = run.seek(ecosim::Tick(end))?;
        assert_eq!(branch.seek(ecosim::Tick(end))?.hash()?, s.hash()?);
        let leader = s.plants[0].leader.as_ref().unwrap();
        let exposure = leader.last_complete.as_ref().unwrap();
        let carbon = exposure.carbon.as_ref().unwrap();
        doses.push(exposure.diffuse_mol_m2);
        assert_eq!(exposure.direct_mol_m2, 0.);
        assert_eq!(carbon.maintenance_demand_mol_c, s.budget.respiration_mol_c);
        if dry {
            assert_eq!(s.budget.assimilation_mol_c, 0.);
        } else {
            assert!(
                (carbon.potential_assimilation_mol_c - s.budget.assimilation_mol_c).abs() < 1e-12
            );
        }
        assert_eq!(
            carbon.potential_assimilation_mol_c < carbon.maintenance_demand_mol_c,
            pulsed
        );
        assert_eq!(leader.lateral_per_vertical_en[0] > 0., pulsed);
        assert_eq!(leader.tip_enu_m, leader.initial_tip_enu_m);
    }
    assert!(
        doses
            .iter()
            .all(|v| (v - doses[0]).abs() < doses[0] * 1e-12)
    );
    Ok(())
}

#[test]
fn shoot_maintenance_includes_nonphotosynthetic_organs_and_unpaid_demand() -> Result<()> {
    let mut site = carbon_facade()?;
    let stock: Value = serde_json::from_slice(include_bytes!("../../../data/stand-classes.json"))?;
    site["model"] = stock["model"].clone();
    site["organ_allocation"] = stock["organ_allocation"].clone();
    site.as_object_mut()
        .unwrap()
        .remove("leaf_m2_per_mol_structural_c");
    site["plants"][0]["reserve_mol_c"] = json!(0.);
    let start = site["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let f = &mut site["environment"]["forcing"][0];
    f["diffuse_horizontal_ppfd"] = json!(60.);
    f["total_horizontal_ppfd"] = json!(60.);
    let mut leaf_only = site.clone();
    for organ in ["wood_maintenance_per_day", "root_maintenance_per_day"] {
        leaf_only["organ_allocation"][organ] = json!(0.);
    }
    let mut flux = Vec::new();
    for (scenario, whole_plant) in [(leaf_only, false), (site, true)] {
        let mut run = chamber(&scenario)?;
        let s = run.seek(ecosim::Tick(start + 86400))?;
        let leader = s.plants[0].leader.as_ref().unwrap();
        let carbon = leader
            .last_complete
            .as_ref()
            .unwrap()
            .carbon
            .as_ref()
            .unwrap();
        flux.push(carbon.potential_assimilation_mol_c);
        assert_eq!(
            carbon.maintenance_demand_mol_c > s.budget.respiration_mol_c,
            whole_plant
        );
        assert_eq!(leader.lateral_per_vertical_en[0] > 0., whole_plant);
    }
    assert_eq!(flux[0], flux[1]);
    Ok(())
}

#[test]
fn shoot_profile_requires_one_light_adequacy_criterion() -> Result<()> {
    let mut scene = carbon_facade()?;
    let path = "/woody_architecture/profiles/1/shoot_response";
    let profile = scene.pointer_mut(path).unwrap().as_object_mut().unwrap();
    profile.remove("carbon_adequacy");
    assert!(chamber(&scene).is_err());
    let profile = scene.pointer_mut(path).unwrap();
    profile["carbon_adequacy"] = json!("maintenance");
    profile["adequate_mean_ppfd_umol_m2_s"] = json!(100.);
    assert!(chamber(&scene).is_err());
    Ok(())
}
