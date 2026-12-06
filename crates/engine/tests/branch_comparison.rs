use ecosim::{
    Result, Tick,
    comparison::{BranchComparison, PlantMatch},
    living::{Action, Event, Run},
    uptake::PlantId,
};
use serde_json::json;

const BASE: &[u8] = include_bytes!("../../../data/irrigation-crossover.json");

#[test]
fn opposite_water_responses_survive_equal_plot_totals_and_rewind() -> Result<()> {
    let mut reference = Run::from_json(BASE)?;
    let mut managed = reference.fork(reference.garden().start())?;
    let plan = managed.read_plan_change(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/experiments/swap-watering.json"
    )))?;
    managed.apply_plan_interruptible(plan, || false)?;
    let open = BranchComparison::new(&reference, &managed)?;
    let at = Tick(1718973900);
    reference.seek(at)?;
    assert!(BranchComparison::new(&reference, &managed).is_err());
    managed.seek(at)?;
    let paired = BranchComparison::new(&reference, &managed)?;
    assert_eq!(paired.plot.transpiration_m3.difference, 0.);
    assert_eq!(paired.plot.irrigation_m3.difference, 0.);
    assert_eq!(paired.plot.soil_water_m3.difference, 0.);
    assert_eq!(paired.plot.stored_carbon_mol_c.difference, 0.);
    let west = paired.plant(PlantId(1))?.unwrap();
    let east = paired.plant(PlantId(2))?.unwrap();
    assert_eq!(west.status, PlantMatch::SamePlanting);
    let gain = east.difference.unwrap().received_m3;
    assert!(gain > 0.);
    assert_eq!(west.difference.unwrap().received_m3, -gain);
    assert_eq!(gain, paired.plot.transpiration_m3.managed);
    assert_eq!(
        open.plant(PlantId(2))?
            .unwrap()
            .difference
            .unwrap()
            .received_m3,
        0.
    );
    let report = paired.report()?;
    let changes = report["schedule_changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["sequence"], 1);
    assert_eq!(changes[0]["reference"]["at"], 1718972100);
    assert_eq!(changes[0]["managed"]["at"], 1718974800);
    let reverse = BranchComparison::new(&managed, &reference)?;
    assert_eq!(
        reverse
            .plant(PlantId(1))?
            .unwrap()
            .difference
            .unwrap()
            .received_m3,
        gain
    );
    managed.seek(managed.garden().start())?;
    assert_eq!(paired.report()?, report);
    assert_eq!(
        report["reference"]["state_sha256"],
        reference.state().hash()?
    );
    assert_eq!(report["plants"].as_array().unwrap().len(), 2);
    let mut changed = BASE.to_vec();
    changed.push(b' ');
    let mut other = Run::from_json(&changed)?;
    other.seek(at)?;
    assert!(BranchComparison::new(&reference, &other).is_err());
    Ok(())
}

#[test]
fn alternative_stock_with_the_same_id_is_distinguished_from_absence_and_thinning() -> Result<()> {
    let mut base = Run::from_json(BASE)?;
    let start = base.garden().start();
    let at = Tick(start.0 + base.step_seconds());
    let mut a = base.fork(start)?;
    let mut b = base.fork(start)?;
    let mut stock = base.planting_templates()[0].clone();
    stock.id = PlantId(9);
    let event = |stock| Event {
        at,
        sequence: 3,
        action: Action::Transplant {
            record: None,
            specimen: Box::new(stock),
        },
    };
    a.schedule(event(stock.clone()))?;
    stock.reserve_mol_c *= 2.;
    b.schedule_many(vec![
        event(stock),
        Event {
            at,
            sequence: 4,
            action: Action::Remove { plant: PlantId(1) },
        },
    ])?;
    a.seek(at)?;
    b.seek(at)?;
    base.seek(at)?;
    let paired = BranchComparison::new(&a, &b)?;
    let stems = paired.balances()?.living_stems;
    assert_eq!(stems.inputs["transplanted"].first, 1.);
    assert_eq!(stems.inputs["transplanted"].difference, 0.);
    assert_eq!(stems.outputs["removed_off_site"].difference, 1.);
    assert_eq!(stems.stocks["live_stems"].difference, -1.);
    assert_eq!(stems.residual, 0.);
    let replaced = paired.plant(PlantId(9))?.unwrap();
    assert_eq!(replaced.status, PlantMatch::DifferentPlanting);
    assert!(
        replaced.reference.is_some() && replaced.managed.is_some() && replaced.difference.is_none()
    );
    assert_eq!(
        paired.plant(PlantId(1))?.unwrap().status,
        PlantMatch::ReferenceOnly
    );
    assert!(paired.plant(PlantId(72))?.is_none());
    assert_eq!(
        BranchComparison::new(&base, &b)?
            .plant(PlantId(9))?
            .unwrap()
            .status,
        PlantMatch::ManagedOnly
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("transplant.json");
    a.save(&path)?;
    assert_eq!(
        BranchComparison::new(&a, &Run::load(&path)?)?
            .plant(PlantId(9))?
            .unwrap()
            .status,
        PlantMatch::SamePlanting
    );

    let mut group = Run::from_json(include_bytes!("../../../data/stand-classes.json"))?;
    let mut reduced = group.fork(group.garden().start())?;
    let at = Tick(group.garden().start().0 + group.step_seconds());
    let id = group
        .state()
        .plants
        .iter()
        .find(|p| p.stems() > 1)
        .unwrap()
        .id;
    reduced.schedule(serde_json::from_value(json!({"at":at,"sequence":reduced.next_sequence()?,"action":{"kind":"thin_stems","plant":id,"stems":1,"fate":"leave_on_site"}}))?)?;
    group.seek(at)?;
    reduced.seek(at)?;
    let row = BranchComparison::new(&group, &reduced)?.plant(id)?.unwrap();
    assert_eq!(row.status, PlantMatch::SamePlanting);
    let delta = row.difference.unwrap();
    assert_eq!(delta.stems, -1);
    assert!(delta.live_carbon_mol_c < 0.);
    assert_eq!(delta.received_m3, 0.);
    Ok(())
}

#[test]
fn established_seedlings_and_natural_trials_can_be_compared_across_replay() -> Result<()> {
    let mut reference = Run::from_json(include_bytes!("../../../data/demography.json"))?;
    let at = reference.garden().end_exclusive();
    reference.seek(at)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("demography.json");
    reference.save(&file)?;
    let pair = BranchComparison::new(&reference, &Run::load(&file)?)?;
    let mut natural = 0;
    let mut planted = 0;
    for p in &reference.state().plants {
        if p.seed_lot.is_some() {
            if p.naturally_recruited {
                natural += 1;
            } else {
                planted += 1;
            }
            let row = pair.plant(p.id)?.unwrap();
            assert_eq!(row.status, PlantMatch::SamePlanting);
            assert_eq!(row.difference.unwrap().received_m3, 0.);
        }
    }
    assert!(natural > 0 && planted > 0);
    assert_eq!(pair.report()?["schedule_changes"], json!([]));
    Ok(())
}

#[test]
fn retained_and_exported_tissues_have_distinct_stocks_and_boundary_flows() -> Result<()> {
    let mut retained = Run::from_json(include_bytes!("../../../data/nitrogen.json"))?;
    let mut exported = retained.fork(retained.garden().start())?;
    retained.schedule_many(serde_json::from_slice(include_bytes!(
        "../../../data/nitrogen-retain.json"
    ))?)?;
    exported.schedule_many(serde_json::from_slice(include_bytes!(
        "../../../data/nitrogen-export.json"
    ))?)?;
    let at = Tick(1718973000);
    retained.seek(at)?;
    exported.seek(at)?;
    let pair = BranchComparison::new(&retained, &exported)?;
    let balances = pair.balances()?;
    let n = balances.tracked_nitrogen_mg.unwrap();
    assert_eq!(n.outputs["exported"].difference, 95.);
    assert_eq!(n.stocks["surface_residue"].difference, -95.);
    assert_eq!(n.residual, 0.);
    let account = balances.carbon_mol_c;
    let harvest = account.outputs["harvest"].difference;
    assert!(harvest > 0.);
    assert_eq!(account.stocks["surface_residue"].difference, -harvest);
    assert_eq!(account.stocks["living_plants"].difference, 0.);
    assert!(account.residual.abs() < 1e-13);
    let reversed = BranchComparison::new(&exported, &retained)?.balances()?;
    assert_eq!(
        reversed.carbon_mol_c.outputs["harvest"].difference,
        -harvest
    );
    Ok(())
}

#[test]
fn seedlings_from_different_sowings_do_not_pair_after_source_lot_is_exhausted() -> Result<()> {
    let run = Run::from_json(include_bytes!("../../../data/native-seedlings.json"))?;
    let plan: Vec<Event> =
        serde_json::from_slice(include_bytes!("../../../data/seed-dispersal-plan.json"))?;
    let mut changed = plan.clone();
    let Action::Sow { mol_c_per_seed, .. } = &mut changed[0].action else {
        panic!("expected sowing")
    };
    *mol_c_per_seed *= 2.;
    let end = plan.last().unwrap().at;
    let branch = |plan| -> Result<Run> {
        let mut branch = run.fork(run.garden().start())?;
        branch.schedule_many(plan)?;
        branch.seek(end)?;
        Ok(branch)
    };
    let original = branch(plan.clone())?;
    let different = branch(changed)?;
    assert!(!original.state().seed_lots.contains_key(&42));
    let row = BranchComparison::new(&original, &different)?
        .plant(PlantId(3))?
        .unwrap();
    assert_eq!(row.status, PlantMatch::DifferentPlanting);
    assert!(row.difference.is_none());

    let mut watered = plan;
    watered.push(serde_json::from_value(json!({"at":end,"sequence":32,
        "action":{"kind":"irrigate","cell":1,"volume_m3":0.002}}))?);
    let row = BranchComparison::new(&original, &branch(watered)?)?
        .plant(PlantId(3))?
        .unwrap();
    assert_eq!(row.status, PlantMatch::SamePlanting);
    Ok(())
}

#[test]
fn maternal_planting_follows_animal_carriage_and_natural_recruitment() -> Result<()> {
    use ecosim::living::{PlanChange, ScheduleRevision};
    let mut scenario: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/animal-seed-carriage.json"))?;
    let mut mother = scenario["plants"][0].clone();
    mother["id"] = json!(9);
    scenario["events"].as_array_mut().unwrap().push(json!({
        "at":1718972100,"sequence":9,"action":{"kind":"transplant","specimen":mother}
    }));
    let crop = scenario["demography"]["crops"][0].as_object_mut().unwrap();
    crop.insert("mother".into(), json!(9));
    crop.remove("requires_cohort");
    crop.insert("mg_n_per_seed".into(), json!(0));
    let mut reference = Run::from_json(&serde_json::to_vec(&scenario)?)?;
    let mut managed = reference.fork(reference.garden().start())?;
    managed.apply_plan_interruptible(
        PlanChange::Revise(vec![ScheduleRevision::Move {
            sequence: 9,
            scheduled_at: Tick(1718972100),
            to: Tick(1718973000),
        }]),
        || false,
    )?;
    let end = reference.garden().end_exclusive();
    managed.seek(end)?;
    reference.seek(end)?;
    let pair = BranchComparison::new(&reference, &managed)?;
    for id in [3, 4] {
        let row = pair.plant(PlantId(id))?.unwrap();
        assert_eq!(row.status, PlantMatch::DifferentPlanting);
        assert!(row.difference.is_none());
    }
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("carried.json");
    managed.save(&archive)?;
    let replay = BranchComparison::new(&managed, &Run::load(&archive)?)?;
    assert_eq!(
        replay.plant(PlantId(4))?.unwrap().status,
        PlantMatch::SamePlanting
    );
    Ok(())
}
