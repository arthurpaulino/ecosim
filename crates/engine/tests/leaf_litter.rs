use ecosim::{Tick, living::Run};
use serde_json::{Value, json};

fn scenario() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/leaf-litter.json")).unwrap()
}
fn run(v: &Value) -> Run {
    Run::from_json(&serde_json::to_vec(v).unwrap()).unwrap()
}

#[test]
fn fresh_residue_starts_at_deposition_and_stays_separate_from_other_tissues() {
    let mut v = scenario();
    v["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"at":1718972100,"sequence":4,"action":{"kind":"incorporate","plant":2}}));
    let mut r = run(&v);
    let boundary = Tick(1718972100);
    let end = Tick(1718974800);
    let s = r.seek(boundary).unwrap();
    let n = s.nitrogen.as_ref().unwrap();
    let initial = n.surface[&0].leaf_litter.unwrap();
    assert!(initial.remaining_mol_c > 0.);
    assert_eq!(initial.unresolved_mol_c, 0.);
    let incorporated = n.surface[&1].residue_mol_c;
    assert!(incorporated > 0.);
    let s = r.seek(end).unwrap();
    let n = s.nitrogen.as_ref().unwrap();
    let leaf = n.surface[&0].leaf_litter.unwrap();
    assert!(
        (leaf.remaining_mol_c - initial.remaining_mol_c * (-0.0027_f64 * 2700. / 86400.).exp())
            .abs()
            < 1e-14
    );
    assert!((leaf.unresolved_mol_c + leaf.remaining_mol_c - initial.remaining_mol_c).abs() < 1e-14);
    assert_eq!(n.surface[&1].residue_mol_c, incorporated);
    assert!(n.surface[&1].leaf_litter.is_none());
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = s.hash().unwrap();
    r.seek(boundary).unwrap();
    assert_eq!(r.seek(end).unwrap().hash().unwrap(), hash);
}

#[test]
fn optional_leaf_decay_requires_valid_provenance_and_explicit_leaf_stocks() {
    let mut v = scenario();
    v["leaf_decay"]["per_day"] = (-0.1).into();
    assert!(Run::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    let mut other: Value = serde_json::from_slice(ecosim::living::DEMO).unwrap();
    other["leaf_decay"] = scenario()["leaf_decay"].clone();
    assert!(Run::from_json(&serde_json::to_vec(&other).unwrap()).is_err());
    v["leaf_decay"]["per_day"] = 0.into();
    let mut r = run(&v);
    let end = r.garden().end_exclusive();
    assert_eq!(
        r.seek(end).unwrap().nitrogen.as_ref().unwrap().surface[&0]
            .leaf_litter
            .unwrap()
            .unresolved_mol_c,
        0.
    );
}
