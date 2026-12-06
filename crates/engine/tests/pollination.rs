use ecosim::{
    Tick,
    living::{Action, Event, ExposureStatus as Status, POLLINATION_MODEL, Run},
    uptake::PlantId,
};
use serde_json::{Value, json};

fn scenario() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/flower-exposure.json")).unwrap()
}
fn run(v: &Value) -> Run {
    Run::from_json(&serde_json::to_vec(v).unwrap()).unwrap()
}

#[test]
fn flower_overlap_compatibility_and_observed_visits_are_separate() {
    let mut v = scenario();
    let mut cases = vec![];
    for i in 0..8 {
        let mut c = v["pollination"]["cohorts"][1].clone();
        c["id"] = i.into();
        let t = c["at"].clone();
        let pollen = c["exposure"]["pollen"].clone();
        let activity = c["receptive"].clone();
        match i {
            0 => c["receptive"]["end"] = t,
            1 => c["exposure"]["pollen"]["shedding"]["start"] = json!(t.as_i64().unwrap() + 1),
            2 => c["exposure"]["pollen"]["compatibility"] = "incompatible".into(),
            3 => {
                c["exposure"] =
                    json!({"method":"visit","guild":"carpenter bee","activity":activity})
            }
            4 => {
                c["exposure"] = json!({"method":"vector_transfer","guild":"carpenter bee","activity":activity,"pollen":pollen})
            }
            5 => {
                c["exposure"] = json!({"method":"vector_transfer","guild":"carpenter bee","activity":{"start":0,"end":t},"pollen":pollen})
            }
            6 => c["exposure"]["pollen"]["compatibility"] = "compatible".into(),
            _ => c["exposure"]["pollen"]["donor"] = 1.into(),
        }
        cases.push(c);
    }
    cases.reverse();
    v["pollination"]["cohorts"] = cases.into();
    let mut r = run(&v);
    assert!(r.component_hashes().contains_key(POLLINATION_MODEL));
    let at = Tick(r.state().at.0 + r.step_seconds());
    let out = &r.seek(at).unwrap().flower_outcomes;
    assert_eq!(
        out.iter().map(|r| r.status).collect::<Vec<_>>(),
        [
            Status::Unreceptive,
            Status::NoFreshPollen,
            Status::Incompatible,
            Status::VisitOnly,
            Status::PollenTransferred,
            Status::InactiveVector,
            Status::PollenTransferred,
            Status::PollenTransferred
        ]
    );
    assert!(out[..7].iter().all(|r| r.expected_fruits.is_none()));
    assert_eq!(out[7].expected_fruits, Some(0.));
    assert!(
        r.seek(Tick(at.0 + r.step_seconds()))
            .unwrap()
            .flower_outcomes
            .is_empty()
    );
}

#[test]
fn exposure_at_management_boundary_uses_new_population_on_rewind_and_fork() {
    let mut v = scenario();
    let start = v["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let boundary = Tick(start + 900);
    let end = Tick(start + 1800);
    for c in v["pollination"]["cohorts"].as_array_mut().unwrap() {
        c["at"] = boundary.0.into();
    }
    let mut r = run(&v);
    assert!(r.seek(boundary).unwrap().flower_outcomes.is_empty());
    let initial_hash = r.seek(end).unwrap().hash().unwrap();
    let mut child = r.fork(Tick(start)).unwrap();
    child
        .schedule(Event {
            at: boundary,
            sequence: 20,
            action: Action::Remove { plant: PlantId(2) },
        })
        .unwrap();
    let s = child.seek(end).unwrap();
    assert_eq!(s.flower_outcomes[0].status, Status::PollenTransferred);
    assert_eq!(s.flower_outcomes[1].status, Status::DonorAbsent);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flowers.json");
    child.save(&file).unwrap();
    assert_eq!(
        Run::load(&file).unwrap().state().hash().unwrap(),
        child.state().hash().unwrap()
    );
    let mut history = vec![];
    child.export_history(&mut history, || false).unwrap();
    let lines: Vec<Value> = String::from_utf8(history)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["pollination"]["taxon"], v["pollination"]["taxon"]);
    assert_eq!(lines[3]["flower_outcomes"][1]["status"], "donor_absent");
    r.seek(Tick(start)).unwrap();
    assert_eq!(r.seek(end).unwrap().hash().unwrap(), initial_hash);
    // Moving the integration boundary leaves the assay result at a given exposure unchanged.
    v["step_seconds"] = 450.into();
    let mut fine = run(&v);
    assert_eq!(
        fine.seek(Tick(boundary.0 + 450)).unwrap().flower_outcomes[1].expected_fruits,
        r.state().flower_outcomes[1].expected_fruits
    );
}

#[test]
fn external_pollen_needs_provenance_and_respects_freshness_and_compatibility() {
    let mut v = scenario();
    v["plants"].as_array_mut().unwrap().truncate(1);
    let mut c = v["pollination"]["cohorts"][1].clone();
    c["exposure"]["pollen"]["donor"] =
        json!({"external_cross_source":"Neighboring orchard; fresh anthers from other plants."});
    v["pollination"]["cohorts"] = json!([c]);
    let mut r = run(&v);
    let at = Tick(r.state().at.0 + r.step_seconds());
    let s = r.seek(at).unwrap();
    assert_eq!(s.flower_outcomes[0].status, Status::PollenTransferred);
    assert!(s.flower_outcomes[0].expected_fruits.unwrap() > 0.);
    assert_eq!(s.plants.len(), 1);
    assert!(s.seed_lots.is_empty());

    let base = v.clone();
    v["pollination"]["cohorts"][0]["exposure"]["pollen"]["shedding"]["end"] = c["at"].clone();
    assert_eq!(
        run(&v).seek(at).unwrap().flower_outcomes[0].status,
        Status::NoFreshPollen
    );
    v = base;
    let pollen = &mut v["pollination"]["cohorts"][0]["exposure"]["pollen"];
    pollen["compatibility"] = json!("incompatible");
    assert_eq!(
        run(&v).seek(at).unwrap().flower_outcomes[0].status,
        Status::Incompatible
    );
    for source in [
        json!({"external_cross_source":" "}),
        json!({"external_cross_source":"neighbor", "local":2}),
        json!(2),
    ] {
        v["pollination"]["cohorts"][0]["exposure"]["pollen"]["donor"] = source;
        assert!(Run::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}

#[test]
fn invalid_flower_assays_rejected_during_import() {
    for i in 0..7 {
        let mut v = scenario();
        let plan = &mut v["pollination"];
        match i {
            0 => plan["cohorts"][1]["id"] = 1.into(),
            1 => plan["cohorts"][0]["recipient"] = 1000.into(),
            2 => plan["cohorts"][0]["exposure"]["pollen"]["donor"] = 1000.into(),
            3 => plan["cohorts"][0]["receptive"]["end"] = 0.into(),
            4 => plan["cohorts"][0]["at"] = 0.into(),
            5 => plan["hand_calibration"]["self_pollination"]["flowers"] = 0.into(),
            _ => plan["hand_calibration"]["cross_pollination"]["fruits"] = 200.into(),
        }
        assert!(Run::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}
