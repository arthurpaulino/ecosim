use ecosim::{
    Result, Tick,
    living::{EstablishmentOutcome, Event, Run},
    uptake::PlantId,
};
use serde_json::{Value, json};
const SCENE: &[u8] = include_bytes!("../../../data/demography.json");
const START: i64 = 1718971200;
fn boundary(step: i64) -> Tick {
    Tick(START + step * 900)
}
fn fixture() -> Value {
    serde_json::from_slice(SCENE).unwrap()
}
fn run(v: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(v)?)
}
fn remove_donor() -> Result<Event> {
    Ok(serde_json::from_value(
        json!({"at":boundary(1),"sequence":13,"action":{"kind":"remove","plant":2}}),
    )?)
}

#[test]
fn cancelling_a_plan_during_demographic_replay_keeps_the_active_branch() -> Result<()> {
    let mut run = Run::from_json(SCENE)?;
    let mut control = run.clone();
    let manifest = run.manifest_hash()?;
    let added = Event {
        at: boundary(8),
        sequence: run.next_sequence()?,
        action: ecosim::living::Action::Irrigate {
            cell: ecosim::CellId(0),
            volume_m3: 0.001,
        },
    };
    let mut polls = 0;
    let check = run.schedule_many_interruptible(vec![added.clone()], || {
        polls += 1;
        polls == 5
    });
    assert!(matches!(check, Err(ecosim::Error::Cancelled)));
    assert_eq!(run.manifest_hash()?, manifest);
    assert_eq!(run.state().at, boundary(0));
    assert_eq!(
        run.clone().seek(boundary(8))?.hash()?,
        control.seek(boundary(8))?.hash()?
    );
    run.schedule(added)?;
    assert_ne!(run.manifest_hash()?, manifest);
    assert!(run.seek(boundary(8))?.budget.irrigation_m3 > control.state().budget.irrigation_m3);
    Ok(())
}

#[test]
fn paid_seeds_move_carbon_nitrogen_and_parentage_through_the_life_cycle() -> Result<()> {
    let mut r = Run::from_json(SCENE)?;
    let s = r.seek(boundary(4))?;
    let crop = &s.seed_crops[0];
    assert_eq!(
        (crop.required_transfer_observed, crop.realized),
        (Some(true), 11)
    );
    assert!((crop.construction_respiration_mol_c - 0.00275).abs() < 1e-14);
    assert_eq!(s.seed_lots[&19].maternal_plant, Some(PlantId(1)));
    let s = r.seek(boundary(5))?;
    assert_eq!(s.survival_censuses[0].eligible, 1);
    assert_eq!(s.survival_censuses[0].died, vec![PlantId(2)]);
    let n = s.nitrogen.as_ref().unwrap();
    let dead = n
        .surface
        .values()
        .find_map(|c| c.dead_tissues.as_ref())
        .unwrap();
    assert!(dead.wood_mol_c > 0. && dead.roots_mol_c > 0.);
    assert_eq!(n.surface.values().map(|c| c.residue_mg_n).sum::<u64>(), 7);
    assert_eq!(s.seed_lots[&20].parent_lot, Some(19));
    assert_eq!(s.seed_lots[&20].maternal_plant, Some(PlantId(1)));
    let s = r.seek(boundary(7))?;
    let b = &s.seed_budget;
    assert_eq!(
        (b.produced, b.established, b.failed, b.collected, b.exported),
        (11, 2, 1, 1, 4)
    );
    assert_eq!(b.residual(&s.seed_lots), 0);
    assert_eq!((s.seed_lots[&19].count, s.seed_lots[&20].count), (2, 1));
    assert!(!s.plants[1].naturally_recruited);
    assert!(s.plants[2].naturally_recruited);
    assert_eq!(s.plants[2].tracked_mg_n, 2);
    assert_eq!(s.plants[2].seed_lot, Some(20));
    let n = s.nitrogen.as_ref().unwrap();
    assert_eq!(
        (n.in_seeds_mg_n, n.fixed_mg_n, n.exported_mg_n),
        (6, 30, 10)
    );
    assert_eq!(n.surface.values().map(|c| c.residue_mg_n).sum::<u64>(), 9);
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = s.hash()?;
    let archive = tempfile::NamedTempFile::new()?;
    r.save(archive.path())?;
    assert_eq!(Run::load(archive.path())?.state().hash()?, hash);
    r.seek(boundary(2))?;
    assert_eq!(r.seek(boundary(7))?.hash()?, hash);
    let mut reordered = fixture();
    reordered["demography"]["recruitment"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(run(&reordered)?.seek(boundary(7))?.hash()?, hash);
    Ok(())
}

#[test]
fn branch_checks_contingent_harvest_before_committing_the_plan() -> Result<()> {
    let mut parent = Run::from_json(SCENE)?;
    let original = parent.seek(boundary(7))?.hash()?;
    let mut child = parent.fork(boundary(0))?;
    let manifest = child.manifest_hash()?;
    assert!(child.schedule(remove_donor()?).is_err());
    assert_eq!(child.manifest_hash()?, manifest);
    assert_eq!(child.seek(boundary(7))?.hash()?, original);
    let mut v = fixture();
    v["events"].as_array_mut().unwrap().truncate(2);
    v["demography"]["recruitment"]
        .as_array_mut()
        .unwrap()
        .clear();
    let mut child = run(&v)?;
    child.schedule(remove_donor()?)?;
    let s = child.seek(boundary(4))?;
    assert_eq!(s.seed_crops[0].required_transfer_observed, Some(false));
    assert_eq!(s.seed_budget.produced, 0);
    assert!(s.seed_lots.is_empty());
    assert!(
        child.seek(boundary(5))?.survival_censuses[0]
            .died
            .is_empty()
    );
    assert_eq!(parent.state().hash()?, original);
    Ok(())
}

#[test]
fn limited_seed_inventory_cannot_be_sampled_twice_at_one_boundary() -> Result<()> {
    let mut v = fixture();
    v["events"].as_array_mut().unwrap().truncate(2);
    v["demography"]["crops"][0]["max_seeds"] = json!(1);
    for trial in v["demography"]["recruitment"].as_array_mut().unwrap() {
        trial["lot"] = json!(19);
        trial["failure"] = json!("retain_seed");
        trial["establishment_probability"] = json!(0);
    }
    let mut r = run(&v)?;
    let s = r.seek(boundary(7))?;
    let count = |outcome| {
        s.recruitment
            .iter()
            .filter(|r| r.outcome == outcome)
            .count()
    };
    assert_eq!(count(EstablishmentOutcome::NoAvailableSeed), 1);
    assert_eq!(count(EstablishmentOutcome::RetainedSeed), 1);
    assert_eq!(s.seed_lots[&19].count, 1);
    assert_eq!(s.seed_budget.residual(&s.seed_lots), 0);
    v["demography"]["crops"][0]["reserve_fraction"] = json!(0.);
    let mut r = run(&v)?;
    let s = r.seek(boundary(7))?;
    assert_eq!(s.seed_budget.produced, 0);
    assert!(
        s.recruitment
            .iter()
            .all(|r| r.outcome == EstablishmentOutcome::NoAvailableSeed)
    );
    Ok(())
}

#[test]
fn survival_applies_only_to_the_named_full_interval_cohort() -> Result<()> {
    let mut v = fixture();
    v["demography"]["censuses"].as_array_mut().unwrap().push(json!({
        "id":17,"start":boundary(0),"at":boundary(8),"members":[1,3,4],"survival":1,"provenance":"unit test"
    }));
    let mut r = run(&v)?;
    let s = r.seek(boundary(8))?;
    assert_eq!(s.survival_censuses[0].eligible, 1);
    assert!(s.survival_censuses[0].died.is_empty());
    for (pointer, value) in [
        ("/demography/censuses/1/members", json!([2])),
        ("/demography/recruitment/0/seedling/id", json!(1)),
        ("/demography/recruitment/0/lot", json!(91)),
        ("/demography/crops/0/requires_cohort", json!(71)),
        ("/demography/crops/0/mother", json!(2)),
        ("/events/4/at", json!(boundary(5).0 + 1)),
    ] {
        let mut bad = v.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(run(&bad).is_err(), "accepted {pointer}");
    }
    Ok(())
}

#[test]
fn seed_rain_uses_only_the_realized_crop_and_precedes_recruitment() -> Result<()> {
    let mut v = fixture();
    let bins = v["events"][2]["action"]["pulse"]["landings"].clone();
    v["demography"]["crops"][0]["landings"] = bins;
    v["events"].as_array_mut().unwrap().truncate(2);
    for trial in v["demography"]["recruitment"].as_array_mut().unwrap() {
        trial["at"] = json!(boundary(4));
    }
    let mut r = run(&v)?;
    let s = r.seek(boundary(4))?;
    let b = &s.seed_budget;
    assert_eq!(
        (b.produced, b.dispersed, b.established, b.failed),
        (11, 11, 1, 1)
    );
    assert!((5..=6).contains(&b.exported));
    assert!(!s.seed_lots.contains_key(&19));
    assert_eq!(s.seed_lots[&20].parent_lot, Some(19));
    assert_eq!(s.seed_lots[&20].maternal_plant, Some(PlantId(1)));
    assert_eq!(b.residual(&s.seed_lots), 0);
    assert_eq!(s.nitrogen.as_ref().unwrap().residual_mg_n(&s.plants), 0);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let original = s.hash()?;
    v["demography"]["crops"][0]["landings"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(run(&v)?.seek(boundary(4))?.hash()?, original);
    v["demography"]["crops"][0]["landings"][0]["lot"] = json!(19);
    assert!(run(&v).is_err());
    Ok(())
}

#[test]
fn seed_bank_closes_across_recruitment_and_collection_of_the_last_seeds() -> Result<()> {
    use ecosim::comparison::BranchComparison;
    let mut reference = Run::from_json(SCENE)?;
    let mut collected = reference.fork(boundary(0))?;
    for (sequence, lot, count) in [(10, 19, 2), (11, 20, 1)] {
        collected.schedule(serde_json::from_value(json!({
            "at":boundary(8), "sequence":sequence,
            "action":{"kind":"collect_seeds","lot":lot,"count":count}
        }))?)?;
    }
    assert!(
        BranchComparison::new(&reference, &collected)?
            .balances()?
            .seed_count
            .is_none()
    );
    collected.seek(boundary(8))?;
    reference.seek(boundary(8))?;
    let report = collected.interval_balance(boundary(0), boundary(8))?;
    let stems = &report["balances"]["living_stems"];
    assert_eq!(stems["stocks"]["live_stems"]["first"], 2.);
    assert_eq!(stems["stocks"]["live_stems"]["second"], 3.);
    assert_eq!(stems["inputs"]["managed_establishment"]["difference"], 1.);
    assert_eq!(stems["inputs"]["natural_recruitment"]["difference"], 1.);
    assert_eq!(stems["outputs"]["census_deaths"]["difference"], 1.);
    assert_eq!(stems["residual"], 0.);
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("seed-collection.archive");
    collected.save(&archive)?;
    assert_eq!(
        Run::load(&archive)?.interval_balance(boundary(0), boundary(8))?,
        report
    );
    let bank = &report["balances"]["seed_count"];
    assert_eq!(bank["inputs"]["produced"]["difference"], 11.);
    assert_eq!(bank["outputs"]["established"]["difference"], 2.);
    assert_eq!(bank["outputs"]["failed_to_litter"]["difference"], 1.);
    assert_eq!(bank["outputs"]["collected"]["difference"], 4.);
    assert_eq!(bank["outputs"]["dispersed_off_site"]["difference"], 4.);
    assert_eq!(bank["stocks"]["maternal_origin"]["second"], 0.);
    assert_eq!(bank["residual"], 0.);
    let paired = BranchComparison::new(&reference, &collected)?
        .balances()?
        .seed_count
        .unwrap();
    assert_eq!(paired.stocks["maternal_origin"].difference, -3.);
    assert_eq!(paired.outputs["collected"].difference, 3.);
    assert_eq!(paired.residual, 0.);
    Ok(())
}

#[test]
fn grouped_seed_trials_keep_carried_taxon_and_never_retest_retained_seeds_at_one_boundary()
-> Result<()> {
    let mut scene: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/animal-seed-carriage.json"))?;
    scene["events"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e["action"]["kind"] == "nitrogen");
    scene["demography"]["crops"][0]["seed_taxon"] = serde_json::json!("Recorded seed taxon");
    let mut trial = scene["demography"]["recruitment"][0].clone();
    trial["class_opportunities"] = serde_json::json!(u32::MAX);
    trial["establishment_probability"] = serde_json::json!(0.);
    let mut second = trial.clone();
    second["seedling"]["id"] = serde_json::json!(5);
    let mut later = trial.clone();
    later["at"] = serde_json::json!(1718978400);
    later["seedling"]["id"] = serde_json::json!(6);
    later["establishment_probability"] = serde_json::json!(0.5);
    later["failure"] = serde_json::json!("to_litter");
    scene["demography"]["recruitment"] = serde_json::json!([trial, second, later]);
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let available = run.seek(Tick(1718976600))?.seed_lots[&20].count;
    let retained = run.seek(Tick(1718977500))?;
    assert_eq!(
        retained
            .recruitment
            .iter()
            .map(|r| r.counts.as_ref().unwrap().tested)
            .sum::<u32>(),
        available
    );
    assert_eq!(retained.seed_lots[&20].count, available);
    let unit_n = retained.seed_lots[&20].mg_n_per_seed;
    let end = run.seek(Tick(1718978400))?;
    let result = end.recruitment[0].counts.as_ref().unwrap();
    assert_eq!(result.to_litter + result.established, result.tested);
    let p = end.plants.iter().find(|p| p.id == PlantId(6)).unwrap();
    assert_eq!(p.stems(), result.established);
    assert_eq!(p.seed_taxon.as_deref(), Some("Recorded seed taxon"));
    assert_eq!(p.tracked_mg_n, u64::from(unit_n) * u64::from(p.stems()));
    assert!(!end.seed_lots.contains_key(&20));
    assert_eq!(end.seed_budget.residual(&end.seed_lots), 0);
    Ok(())
}

#[test]
fn timed_survival_includes_only_the_actual_exposure_of_late_plantings() -> Result<()> {
    let mut v = fixture();
    // By boundary seven, the mother and two younger seedlings are alive.
    let mut reference = run(&v)?;
    let eligible: Vec<_> = reference
        .seek(boundary(7))?
        .plants
        .iter()
        .filter(|p| [1, 3, 4].contains(&p.id.0))
        .map(|p| (p.id, p.planted_at))
        .collect();
    assert!(eligible.iter().any(|(_, at)| *at > boundary(0)));
    let p: f64 = 0.4;
    let event = json!({"id":17,"start":boundary(0),"at":boundary(8),"members":[1,3,4],
        "survival":{"probability":p,"reference_seconds":7200},"provenance":"Compare with separate whole-exposure censuses."});
    v["demography"]["censuses"]
        .as_array_mut()
        .unwrap()
        .push(event);
    let seed = v["demography"]["seed"].as_u64().unwrap();
    let mut r = run(&v)?;
    let s = r.seek(boundary(8))?;
    let result = &s.survival_censuses[0];
    assert_eq!(result.eligible as usize, eligible.len());
    for (id, planted) in eligible {
        let elapsed = boundary(8).0 - planted.0.max(boundary(0).0);
        let survived = ecosim::living::census_survivor(
            p.powf(elapsed as f64 / 7200.),
            seed,
            17,
            id,
            boundary(8),
        )?;
        assert_eq!(!result.died.contains(&id), survived);
    }
    let closing = s.hash()?;
    r.seek(boundary(0))?;
    assert_eq!(r.seek(boundary(8))?.hash()?, closing);
    let observation = json!({"observed_from":START-7200, "observed_to":START,
        "opening_fraction_alive":0.5, "closing_fraction_alive":p*0.5});
    v["demography"]["censuses"][1]["survival"] = observation.clone();
    assert_eq!(run(&v)?.seek(boundary(8))?.hash()?, closing);
    for (field, invalid) in [
        ("observed_to", json!(START + 1)),
        ("observed_from", json!(START)),
        ("opening_fraction_alive", json!(0)),
        ("closing_fraction_alive", json!(0.75)),
    ] {
        let mut bad = observation.clone();
        bad[field] = invalid;
        v["demography"]["censuses"][1]["survival"] = bad;
        assert!(run(&v).is_err());
    }
    for invalid in [
        json!({"probability":1.1,"reference_seconds":7200}),
        json!({"probability":1.0,"reference_seconds":0}),
        json!({"probability":0.5}),
    ] {
        v["demography"]["censuses"][1]["survival"] = invalid;
        assert!(run(&v).is_err());
    }
    Ok(())
}
