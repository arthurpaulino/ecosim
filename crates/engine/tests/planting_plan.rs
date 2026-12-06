use ecosim::{
    Metres, Result, Tick,
    living::{Action, Run},
};
use serde_json::{Value, json};
use std::path::Path;

const PLOT: &[u8] = include_bytes!("../../../data/physical-roots.json");
const PLAN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/experiments/planting-sites.json"
);

#[test]
fn placements_resolve_stock_sites_and_branch_reservations() -> Result<()> {
    let mut base = Run::from_json(PLOT)?;
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    let options = |x, y| {
        base.soil_water_snapshot()
            .planting_zones_at(Metres(x), Metres(y))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    assert_eq!(options(5., 3.), [3, 4]);
    assert_eq!(options(6.4, 3.), [5]);
    assert!(options(9., 9.).is_empty());
    let mut branch = base.fork(start)?;
    let events = branch.read_plan(Path::new(PLAN))?;
    assert_eq!(
        events.iter().map(|e| e.sequence).collect::<Vec<_>>(),
        [3, 4, 5]
    );
    assert!(
        matches!(&events[0].action,Action::Transplant { specimen, .. } if specimen.id.0==7 && specimen.root_zone==Some(4))
    );
    assert!(matches!(
        &events[1].action,
        Action::Sow {
            lot: 1,
            count: 7,
            ..
        }
    ));
    branch.schedule_many(events)?;
    // A new plan on a child must reserve past the parent's pending plant and lot IDs.
    let mut child = branch.fork(start)?;
    let more = child.read_plan(Path::new(PLAN))?;
    assert!(matches!(&more[0].action,Action::Transplant { specimen, .. } if specimen.id.0==9));
    assert!(matches!(&more[1].action, Action::Sow { lot: 2, .. }));
    child.schedule_many(more)?;
    assert_eq!(child.seek(end)?.plants.len(), 10);
    let state = branch.seek(end)?;
    assert_eq!(state.plants.len(), 8);
    assert_eq!(state.seed_lots[&1].count, 7);
    assert!((state.budget.imported_mol_c - (2. * 1.12 + 0.014)).abs() < 1e-12);
    let hash = state.hash()?;
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("planting.json");
    branch.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, hash);
    branch.seek(start)?;
    assert_eq!(branch.seek(end)?.hash()?, hash);
    assert_eq!(base.seek(end)?.plants.len(), 6);
    Ok(())
}

#[test]
fn invalid_batch_leaves_parent_schedule_and_stocks_intact() -> Result<()> {
    let mut run = Run::from_json(PLOT)?;
    let prior_manifest = run.manifest_hash()?;
    let prior_state = run.state().hash()?;
    let plan: Value = serde_json::from_slice(&std::fs::read(PLAN)?)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plan.json");
    for (key, value) in [
        ("/plantings/2/at", json!(1718929799)),
        ("/plantings/2/template", json!(99)),
        ("/plantings/2/action/root_zone", json!(1)),
        ("/plantings/2/action/root_zone", json!(999)),
        ("/plantings/1/action/count", json!(0)),
        ("/plantings/0/east_m", json!(6.4)),
    ] {
        let mut bad = plan.clone();
        *bad.pointer_mut(key).unwrap() = value;
        std::fs::write(&path, serde_json::to_vec(&bad)?)?;
        let result = run
            .read_plan(&path)
            .and_then(|events| run.schedule_many(events));
        assert!(result.is_err(), "{key}");
        assert_eq!(run.manifest_hash()?, prior_manifest);
        assert_eq!(run.state().hash()?, prior_state);
    }
    let mut bad = plan;
    bad["plantings"][1]["action"]["root_zone"] = json!(4);
    std::fs::write(&path, serde_json::to_vec(&bad)?)?;
    assert!(run.read_plan(&path).is_err());
    assert!(
        run.seek(Tick(run.garden().start().0 + 900))?
            .seed_lots
            .is_empty()
    );
    Ok(())
}

#[test]
fn bare_ground_imports_only_the_stock_that_crosses_the_boundary() -> Result<()> {
    let bytes = include_bytes!("../../../data/bare-garden.json");
    let mut base = Run::from_json(bytes)?;
    let start = base.garden().start();
    let end = base.garden().end_exclusive();
    assert!(base.planting_templates().is_empty());
    assert_eq!(base.nursery_stock()[0].id.0, 1);
    let mut branch = base.fork(start)?;
    branch.schedule_many(branch.read_plan(Path::new(PLAN))?)?;
    let opening = branch.state();
    assert!(opening.plants.is_empty() && opening.seed_lots.is_empty());
    assert_eq!(opening.stored_carbon_mol(), 0.);
    let first = branch.seek(Tick(start.0 + 900))?;
    assert_eq!(first.plants.len(), 1);
    assert_eq!(first.plants[0].id.0, 1);
    assert_eq!(first.plants[0].root_zone, Some(4));
    assert!((first.budget.imported_mol_c - 1.134).abs() < 1e-12);
    let closing = branch.seek(end)?;
    assert_eq!(closing.plants.len(), 2);
    assert!((closing.budget.imported_mol_c - 2.254).abs() < 1e-12);
    assert!(closing.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert_eq!(base.seek(end)?.stored_carbon_mol(), 0.);
    let mut doc: Value = serde_json::from_slice(bytes)?;
    for (key, value) in [
        ("provenance", json!(" ")),
        ("leaf_profile", json!(99)),
        ("height_m", json!(-1)),
        ("roots", json!([])),
    ] {
        let mut invalid = doc.clone();
        invalid["nursery_stock"][0][key] = value;
        assert!(
            Run::from_json(&serde_json::to_vec(&invalid)?).is_err(),
            "{key}"
        );
    }
    let old: Value = serde_json::from_slice(PLOT)?;
    doc["plants"] = json!([old["plants"][0]]);
    assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
    Ok(())
}

#[test]
fn field_tags_belong_to_one_individual_for_the_lifetime_of_each_branch() -> Result<()> {
    use ecosim::living::{Event, PlantingRecord};
    let mut base = Run::from_json(include_bytes!("../../../data/bare-garden.json"))?;
    let end = base.garden().end_exclusive();
    let path = Path::new(PLAN).with_file_name("tagged-planting.json");
    let events = base.read_plan(&path)?;
    let first = events[0].clone();
    let mut history = base.fork(base.garden().start())?;
    history.schedule_many(events.clone())?;
    let planted = history.seek(first.at)?;
    assert_eq!(planted.plants[0].height_m, 1.25);
    assert!((planted.budget.imported_mol_c - 1.12).abs() < 1e-12);
    assert_eq!(history.seek(end)?.plants.len(), 2);
    assert!(base.seek(end)?.plants.is_empty());

    let Action::Transplant {
        specimen,
        record: Some(r),
    } = &first.action
    else {
        panic!("missing tag")
    };
    let mut reopened = history.fork(first.at)?;
    reopened.schedule(Event {
        at: events[1].at,
        sequence: 10,
        action: Action::Remove { plant: specimen.id },
    })?;
    let mut another = specimen.clone();
    another.id = reopened.next_plant_id()?;
    let prior = reopened.manifest_hash()?;
    let mut later = Event {
        at: end,
        sequence: 11,
        action: Action::Transplant {
            specimen: another.clone(),
            record: Some(r.clone()),
        },
    };
    assert!(reopened.schedule(later.clone()).is_err());
    assert_eq!(reopened.manifest_hash()?, prior);
    let Action::Transplant { record, .. } = &mut later.action else {
        unreachable!()
    };
    *record = Some(PlantingRecord {
        source: "Another synthetic sheet".into(),
        tag: r.tag.clone(),
        taxon: None,
        measured_height_m: None,
    });
    reopened.schedule(later)?;
    assert_eq!(reopened.seek(end)?.plants.len(), 2);

    let mut opening: Value = serde_json::from_slice(PLOT)?;
    opening["initial_inventories"] = json!([{"source":r.source,"observation_period":"synthetic opening","projection_sha256":"a".repeat(64),"base_scenario_sha256":"b".repeat(64),"stems":[{"plant_id":1,"stock_id":1,"tag":r.tag,"taxon":"synthetic","height_m":opening["plants"][0]["height_m"]}]}]);
    let mut plot = Run::from_json(&serde_json::to_vec(&opening)?)?;
    let set = plot.read_plan(&path)?;
    assert!(plot.schedule_many(set).is_err());

    for (key, value) in [
        ("tag", json!(" ")),
        ("taxon", json!(" ")),
        ("source", json!("")),
        ("measured_height_m", json!(1.5)),
    ] {
        let mut event = serde_json::to_value(&first)?;
        event["action"]["record"][key] = value;
        let mut fresh = base.fork(base.garden().start())?;
        assert!(
            fresh.schedule(serde_json::from_value(event)?).is_err(),
            "{key}"
        );
    }
    Ok(())
}

#[test]
fn catalog_describes_the_transplanted_stem_even_after_a_survival_census() -> Result<()> {
    use ecosim::living::{PlannedPlanting, PlantingMethod};

    let mut run = Run::from_json(include_bytes!("../../../data/stand-classes.json"))?;
    let end = run.garden().end_exclusive();
    let opening = serde_json::to_value(run.planting_stock_catalog()?)?;
    let after_census = Tick(end.0 - run.step_seconds());
    run.seek(after_census)?;
    let mut branch = run.fork(after_census)?;
    let catalog = run.planting_stock_catalog()?;
    assert_eq!(serde_json::to_value(&catalog)?, opening);
    let entry = &catalog[0];
    let source = &run.planting_templates()[0];
    let opening_stems = source.cohort.as_ref().unwrap().stems;
    assert!(run.state().plants[0].stems() < opening_stems);
    assert_eq!(entry.source_class_stems, Some(opening_stems));
    let events = branch.planting_events(&[PlannedPlanting {
        at: end,
        template: entry.id,
        east_m: source.east_m,
        north_m: source.north_m,
        action: PlantingMethod::Transplant {
            root_zone: None,
            record: None,
        },
    }])?;
    branch.schedule_many(events)?;
    let closing = branch.seek(end)?;
    assert_eq!(closing.plants.len(), run.state().plants.len() + 1);
    let specimen = closing.plants.last().unwrap();
    let cohort = specimen.cohort.as_ref().unwrap();
    assert_eq!(cohort.stems, 1);
    assert_eq!(entry.source_taxon, Some(cohort.taxon.as_str()));
    assert_eq!(
        entry.structural_mol_c_per_stem,
        source.structural_mol_c / f64::from(opening_stems)
    );
    assert_eq!(entry.structural_mol_c_per_stem, specimen.structural_mol_c);
    assert_eq!(entry.reserve_mol_c_per_stem, specimen.reserve_mol_c);
    assert_eq!(entry.height_m, specimen.height_m);
    Ok(())
}

#[test]
fn a_full_opening_inventory_can_establish_reserved_and_scheduled_seedlings() -> Result<()> {
    let mut site: Value =
        serde_json::from_slice(include_bytes!("../../../data/stand-classes.json"))?;
    let opening = 1024;
    let plants: Vec<_> = (0..opening)
        .map(|i| {
            let mut p = site["plants"][i % 2].clone();
            p["id"] = json!(100 + i);
            p
        })
        .collect();
    site["plants"] = json!(plants);
    let mut events: Vec<Value> =
        serde_json::from_slice(include_bytes!("../../../data/sowing.json"))?;
    let establish: Vec<Value> =
        serde_json::from_slice(include_bytes!("../../../data/establishment.json"))?;
    let mut recruitment = serde_json::from_slice::<Value>(include_bytes!(
        "../../../data/demography.json"
    ))?["demography"]["recruitment"][0]
        .clone();
    recruitment["at"] = events[1]["at"].clone();
    recruitment["lot"] = events[0]["action"]["lot"].clone();
    events.extend(establish);
    site["events"] = json!(events);
    site["demography"]["recruitment"] = json!([recruitment]);
    site["demography"]["censuses"] = json!([]);
    let mut run = Run::from_json(&serde_json::to_vec(&site)?)?;
    let end = run.garden().end_exclusive();
    let closing = run.seek(end)?;
    assert_eq!(closing.plants.len(), opening + 2);
    let lot = events[0]["action"]["lot"].as_u64().unwrap() as u32;
    assert_eq!(
        closing
            .plants
            .iter()
            .filter(|p| p.seed_lot == Some(lot))
            .count(),
        2
    );
    let hash = closing.hash()?;
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("established.archive");
    run.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, hash);
    // A scheduled planting cannot take even an unrealized demographic reservation.
    site["demography"]["recruitment"][0]["establishment_probability"] = json!(0);
    site["demography"]["recruitment"][0]["seedling"]["id"] =
        events[2]["action"]["seedling"]["id"].clone();
    assert!(Run::from_json(&serde_json::to_vec(&site)?).is_err());
    Ok(())
}

#[test]
fn area_sowing_distributes_a_rounded_total_and_rejects_ambiguous_cells() -> Result<()> {
    let mut run = Run::from_json(include_bytes!("../../../data/bare-garden.json"))?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    // Five four-square-metre cells at 0.125 seed/m² give 2.5 seeds on the plot.
    let mut plan = json!({"protocol":"area-sowing","at":at.0,"template":1,
        "cells":[6,1,9,2,3],"seeds_per_m2":0.125,"mol_c_per_seed":0.001});
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("area.json");
    std::fs::write(&path, serde_json::to_vec(&plan)?)?;
    let events = run.read_plan(&path)?;
    plan["cells"] = json!([1, 2, 3, 6, 9]);
    std::fs::write(&path, serde_json::to_vec(&plan)?)?;
    assert_eq!(
        serde_json::to_vec(&events)?,
        serde_json::to_vec(&run.read_plan(&path)?)?
    );
    for (field, value) in [
        ("cells", json!([0, 0])),
        ("cells", json!([25])),
        ("cells", json!([])),
        ("seeds_per_m2", json!(0.001)),
        ("mol_c_per_seed", json!(0.0)),
    ] {
        let mut invalid = plan.clone();
        invalid[field] = value;
        std::fs::write(&path, serde_json::to_vec(&invalid)?)?;
        assert!(run.read_plan(&path).is_err());
    }
    run.schedule_many(events)?;
    let state = run.seek(at)?;
    assert_eq!(state.seed_budget.sown, 3);
    assert_eq!(state.seed_lots.len(), 3);
    assert!(
        state
            .seed_lots
            .values()
            .all(|lot| [1, 2, 3, 6, 9].contains(&lot.cell.0) && lot.count == 1)
    );
    assert!((state.budget.imported_mol_c - 0.003).abs() < 1e-12);
    Ok(())
}

#[test]
fn area_material_doses_reach_only_the_selected_cells() -> Result<()> {
    let mut run = Run::from_json(include_bytes!("../../../data/flight-meadow.json"))?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("application.json");
    for material in [
        json!({"kind":"water","litres_per_cell":2.0}),
        json!({"kind":"mineral_n","mg_per_cell":20}),
    ] {
        let plan =
            json!({"protocol":"cell-application","at":at.0,"cells":[2,0],"material":material});
        std::fs::write(&path, serde_json::to_vec(&plan)?)?;
        let events = run.read_plan(&path)?;
        assert_eq!(events.len(), 2);
        run.schedule_many(events)?;
    }
    let state = run.seek(at)?;
    assert!((state.budget.irrigation_m3 - 0.004).abs() < 1e-12);
    let nitrogen = state.nitrogen.as_ref().unwrap();
    assert_eq!(nitrogen.applied_mg_n, 40);
    assert_eq!(nitrogen.surface[&0].mineral_mg_n, 20);
    assert_eq!(nitrogen.surface[&2].mineral_mg_n, 20);
    assert!(!nitrogen.surface.contains_key(&1));
    Ok(())
}
