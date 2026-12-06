use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

const EXAMPLE: &[u8] = include_bytes!("../../../data/topsoil-turnover.json");

#[test]
fn only_wet_topsoil_releases_carbon_and_supplies_root_uptake_on_its_cell() -> Result<()> {
    let mut run = Run::from_json(EXAMPLE)?;
    let start = run.state().at;
    let end = run.garden().end_exclusive();
    let opening = run.snapshot();
    let s = run.seek(end)?;
    let n = s.nitrogen.as_ref().unwrap();
    let wet = n.surface[&0].active_topsoil.as_ref().unwrap();
    let dry = n.surface[&1].active_topsoil.as_ref().unwrap();
    let opening_pools = &opening.nitrogen.as_ref().unwrap().surface;
    assert!(wet.respired_mol_c > 0.);
    assert!(
        (opening_pools[&0]
            .active_topsoil
            .as_ref()
            .unwrap()
            .active_mol_c
            - wet.active_mol_c
            - wet.respired_mol_c)
            .abs()
            < 1e-12
    );
    assert_eq!(dry.respired_mol_c, 0.);
    assert_eq!(
        dry.organic_mg_n,
        opening_pools[&1]
            .active_topsoil
            .as_ref()
            .unwrap()
            .organic_mg_n
    );
    assert!(n.uptake_mg_n > 0);
    assert_eq!(n.uptake_mg_n, n.mineralized_mg_n);
    assert_eq!(s.plants[0].tracked_mg_n, n.uptake_mg_n);
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    assert_eq!(n.fixed_mg_n + n.applied_mg_n, 0);
    let closing_hash = s.hash()?;
    let report = run.interval_balance(start, end)?;
    for (domain, eps) in [("carbon_mol_c", 1e-10), ("tracked_nitrogen_mg", 0.)] {
        let ledger = &report["balances"][domain];
        assert!(
            ledger["stocks"]["active_topsoil"]["difference"]
                .as_f64()
                .unwrap()
                < 0.
        );
        assert!(ledger["residual"].as_f64().unwrap().abs() <= eps);
    }
    let half = Tick(start.0 + (end.0 - start.0) / 2);
    let mut branch = run.fork(half)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("topsoil.json");
    branch.save(&path)?;
    let mut reopened = Run::load(&path)?;
    assert_eq!(reopened.seek(end)?.hash()?, closing_hash);
    assert_eq!(branch.seek(end)?.hash()?, closing_hash);
    Ok(())
}

#[test]
fn weather_intervals_and_fractional_milligrams_survive_changing_step_size() -> Result<()> {
    let mut v: Value = serde_json::from_slice(EXAMPLE)?;
    v["plants"] = json!([]);
    v["events"] = json!([]);
    v["topsoil_turnover"]["cells"][0]["organic_mg_n"] = json!(200);
    // Less than one mg is released in each hour. A warmer second half
    // crosses the coarse biological step; both clocks must see both records.
    let mut early = v["environment"]["forcing"][0].clone();
    let mut late = early.clone();
    let split = early["start"].as_i64().unwrap() + 13 * 3600;
    early["end"] = split.into();
    late["start"] = split.into();
    late["air"]["dry_bulb_k"] = json!(303.15);
    v["environment"]["forcing"] = json!([early, late]);
    v["light_sample_seconds"] = json!(3600);
    let simulate = |doc: &Value| -> Result<(u64, f64)> {
        let mut r = Run::from_json(&serde_json::to_vec(doc)?)?;
        let end = r.garden().end_exclusive();
        let n = r.seek(end)?.nitrogen.as_ref().unwrap();
        Ok((
            n.mineralized_mg_n,
            n.surface[&0]
                .active_topsoil
                .as_ref()
                .unwrap()
                .respired_mol_c,
        ))
    };
    let hourly = simulate(&v)?;
    assert!(hourly.0 > 0);
    v["step_seconds"] = json!(86400);
    let daily = simulate(&v)?;
    assert_eq!(daily.0, hourly.0);
    assert!((daily.1 - hourly.1).abs() < 1e-12);
    v["environment"]["forcing"][1]["air"] = v["environment"]["forcing"][0]["air"].clone();
    assert!(simulate(&v)?.1 < daily.1);
    Ok(())
}

#[test]
fn incompatible_depth_duplicate_cells_and_missing_temperature_are_rejected_at_load() {
    let scene: Value = serde_json::from_slice(EXAMPLE).unwrap();
    for (pointer, value) in [
        ("/topsoil_turnover/surface_depth_m", json!(0.2)),
        ("/topsoil_turnover/cells/1/cell", json!(0)),
        ("/topsoil_turnover/cells/1/cell", json!(2)),
        (
            "/environment/forcing/0/air",
            json!({"relative_humidity":0.5}),
        ),
    ] {
        let mut v = scene.clone();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(
            Run::from_json(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{pointer}"
        );
    }
}

const DETRITUS: &[u8] = include_bytes!("../../../data/topsoil-detritus.json");

#[test]
fn retained_tissues_age_from_deposition_and_release_n_to_another_plant() -> Result<()> {
    let mut r = Run::from_json(DETRITUS)?;
    let start = r.state().at;
    let step = r.step_seconds();
    let end = r.garden().end_exclusive();
    let shed = r.seek(Tick(start.0 + step))?;
    let p = &shed.nitrogen.as_ref().unwrap().surface[&0];
    assert!(p.leaf_litter.unwrap().remaining_mol_c > 0.);
    assert_eq!(p.active_topsoil.as_ref().unwrap().active_mol_c, 0.);
    let carried_n = shed.plants[0].tracked_mg_n;
    let removed = r.seek(Tick(start.0 + 2 * step))?;
    let n = removed.nitrogen.as_ref().unwrap();
    assert_eq!(
        n.boundary_transfers
            .iter()
            .find(|t| t.sequence == 3)
            .unwrap()
            .moved_mg_n,
        carried_n
    );
    let p = &n.surface[&0];
    let w = p.dead_tissues.as_ref().unwrap().wood_mol_c;
    let roots = p.dead_tissues.as_ref().unwrap().roots_mol_c;
    assert!(w > 0. && roots > 0. && p.active_topsoil.as_ref().unwrap().active_mol_c > 0.);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("retained.archive");
    r.save(&path)?;
    let mut replay = Run::load(&path)?;
    let s = r.seek(end)?;
    let n = s.nitrogen.as_ref().unwrap();
    let p = &n.surface[&0];
    let d = p.dead_tissues.as_ref().unwrap();
    assert!(d.wood_mol_c < w && d.roots_mol_c / roots < d.wood_mol_c / w);
    let soil = p.active_topsoil.as_ref().unwrap();
    let t = soil.detritus.as_ref().unwrap();
    assert!(t.respired_mol_c > 0. && soil.respired_mol_c > 0.);
    assert!((soil.active_mol_c + soil.respired_mol_c - t.incorporated_mol_c).abs() < 1e-12);
    assert!(s.plants[0].tracked_mg_n > 0);
    assert_eq!(s.plants[0].tracked_mg_n, n.uptake_mg_n);
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    assert_eq!(replay.seek(end)?.hash()?, s.hash()?);
    let b = r.interval_balance(start, end)?;
    assert!(
        b["balances"]["carbon_mol_c"]["residual"]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-12
    );
    assert_eq!(b["balances"]["tracked_nitrogen_mg"]["residual"], 0.);
    Ok(())
}

#[test]
fn bulk_assay_tracks_soil_stock_changes_once_over_the_same_support() -> Result<()> {
    use ecosim::{CellId, living::TopsoilAssay};
    let mut r = Run::from_json(EXAMPLE)?;
    let start = r.state().at;
    let end = r.garden().end_exclusive();
    r.seek(end)?;
    let assay = TopsoilAssay {
        source: "synthetic bulk stock".into(),
        stock_basis: ecosim::living::SoilStockBasis::FixedDepth,
        support_id: "wet cell".into(),
        cell: CellId(0),
        at: start,
        cell_area_m2: 1.,
        surface_depth_m: 0.1,
        soc_kg_c_m2: Some(2.),
        total_n_kg_n_m2: Some(0.2),
    };
    let mut equivalent_mass = serde_json::to_value(&assay)?;
    equivalent_mass["stock_basis"] = json!("equivalent_soil_mass");
    assert!(serde_json::from_value::<TopsoilAssay>(equivalent_mass).is_err());
    let pre_uptake = r.project_topsoil_assay(&assay, Tick(end.0 - r.step_seconds()))?;
    assert!(pre_uptake.soc_kg_c_m2.unwrap().tracked_change < 0.);
    assert_eq!(pre_uptake.total_n_kg_n_m2.unwrap().tracked_change, 0.);
    let projected = r.project_topsoil_assay(&assay, end)?;
    let plant_uptake = r.state().nitrogen.as_ref().unwrap().uptake_mg_n as f64 * 1e-6;
    assert!(
        (projected.total_n_kg_n_m2.as_ref().unwrap().bulk_stock + plant_uptake
            - assay.total_n_kg_n_m2.unwrap())
        .abs()
            < 1e-14
    );
    let respiration = r.state().nitrogen.as_ref().unwrap().surface[&0]
        .active_topsoil
        .as_ref()
        .unwrap()
        .respired_mol_c;
    assert!(
        (projected.soc_kg_c_m2.as_ref().unwrap().bulk_stock + respiration * 0.012011
            - assay.soc_kg_c_m2.unwrap())
        .abs()
            < 1e-14
    );
    for bad in [
        TopsoilAssay {
            surface_depth_m: 0.15,
            ..assay.clone()
        },
        TopsoilAssay {
            cell_area_m2: 4.,
            ..assay.clone()
        },
        TopsoilAssay {
            soc_kg_c_m2: Some(0.),
            ..assay.clone()
        },
    ] {
        assert!(r.project_topsoil_assay(&bad, end).is_err());
    }
    let mut later = TopsoilAssay {
        at: end,
        ..assay.clone()
    };
    let paired = r.compare_topsoil_assays(&assay, &later)?;
    assert_eq!(
        paired
            .soc_error_kg_c_m2
            .as_ref()
            .unwrap()
            .persistence_minus_observed,
        0.
    );
    assert!(
        paired
            .soc_error_kg_c_m2
            .as_ref()
            .unwrap()
            .engine_minus_observed
            < 0.
    );
    later.soc_kg_c_m2 = Some(4.);
    later.total_n_kg_n_m2 = None;
    assert!(
        r.compare_topsoil_assays(&assay, &later)?
            .total_n_error_kg_n_m2
            .is_none()
    );
    assert_eq!(
        r.compare_topsoil_assays(&assay, &later)?
            .projection
            .soc_kg_c_m2
            .as_ref()
            .unwrap()
            .bulk_stock,
        projected.soc_kg_c_m2.as_ref().unwrap().bulk_stock
    );
    later.support_id = "adjacent dry plot".into();
    assert!(r.compare_topsoil_assays(&assay, &later).is_err());
    assert_eq!(r.state().at, end);
    Ok(())
}

#[test]
fn detritus_processing_has_a_single_owner_and_requires_explicit_rates() -> Result<()> {
    let scene: Value = serde_json::from_slice(DETRITUS)?;
    for (field, value) in [
        ("model", json!("unknown-topsoil-model")),
        ("detritus", Value::Null),
    ] {
        let mut v = scene.clone();
        v["topsoil_turnover"][field] = value;
        assert!(Run::from_json(&serde_json::to_vec(&v)?).is_err());
    }
    let mut v = scene;
    let litter: Value = serde_json::from_slice(include_bytes!("../../../data/leaf-litter.json"))?;
    v["leaf_decay"] = litter["leaf_decay"].clone();
    assert!(Run::from_json(&serde_json::to_vec(&v)?).is_err());
    Ok(())
}
