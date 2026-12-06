use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/organs.json")).unwrap()
}
fn run(d: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(d)?)
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} vs {b}");
}
fn dark() -> Value {
    let mut d = fixture();
    d["environment"]["forcing"][0]["direct_normal_ppfd"] = 0.into();
    d["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = 0.into();
    d
}

#[test]
fn leaf_light_observes_the_integrated_interval_across_shedding_and_flush() -> Result<()> {
    let crown: Value = serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    let mut point = fixture();
    point.as_object_mut().unwrap().remove("canopy_model");
    for doc in [point, fixture(), crown, dark()] {
        let mut r = run(&doc)?;
        let start = r.garden().start().0;
        let shed = &r.seek(Tick(start + 900))?.plants[0];
        close(shed.leaf_area_m2, 0.);
        let ppfd = shed
            .sampled_ppfd
            .expect("leaves were present before shedding");
        if doc == dark() {
            close(ppfd, 0.);
        } else {
            assert!(ppfd > 0.);
        }
        let maintenance = shed.organs.as_ref().unwrap().paid_maintenance_mol_c;
        let bare = &r.seek(Tick(start + 1800))?.plants[0];
        assert_eq!(bare.sampled_ppfd, None);
        assert!(bare.organs.as_ref().unwrap().paid_maintenance_mol_c > maintenance);
        let flush = &r.seek(Tick(start + 2700))?.plants[0];
        assert!(flush.leaf_area_m2 > 0.);
        assert_eq!(flush.sampled_ppfd, None);
        let end = r.seek(Tick(start + 3600))?;
        assert!(end.plants[0].sampled_ppfd.is_some());
        close(end.budget.carbon_residual_mol_c, 0.);
        close(end.budget.water_residual_m3, 0.);
        let expected = end.hash()?;
        r.seek(Tick(start))?;
        assert_eq!(r.seek(Tick(start + 3600))?.hash()?, expected);
    }
    Ok(())
}

#[test]
fn defoliation_and_refoliation_reconcile_every_transfer_in_darkness() -> Result<()> {
    let d = dark();
    let mut r = run(&d)?;
    let start = r.garden().start().0;
    let s = r.seek(Tick(start + 900))?;
    let p = &s.plants[0];
    let o = p.organs.as_ref().unwrap();
    close(o.wood_mol_c, 0.5);
    close(o.root_mol_c, 0.25);
    close(o.leaf_mol_c, 0.);
    close(o.foliated_crown_projection_m2, 0.);
    close(p.height_m, 1.4);
    close(s.nitrogen.as_ref().unwrap().surface[&0].residue_mol_c, 0.25);
    close(s.budget.carbon_residual_mol_c, 0.);
    let before = r.seek(Tick(start + 1800))?.plants[0].reserve_mol_c;
    let s = r.seek(Tick(start + 2700))?;
    let p = &s.plants[0];
    let o = p.organs.as_ref().unwrap();
    close(o.leaf_mol_c, 0.075);
    close(o.wood_mol_c, 0.5);
    close(o.root_mol_c, 0.25);
    close(o.foliated_crown_projection_m2, 0.075);
    close(p.height_m, 1.4);
    close(o.construction_respiration_mol_c, 0.025);
    close(
        p.reserve_mol_c,
        before - 0.1 - (0.5 * 0.02 + 0.25 * 0.04) * 900. / 86400.,
    );
    close(s.budget.assimilation_mol_c, 0.);
    close(s.budget.carbon_residual_mol_c, 0.);
    let mut half = d;
    half["step_seconds"] = 450.into();
    let mut fine = run(&half)?;
    let step = fine.seek(Tick(start + 2700))?;
    close(step.plants[0].reserve_mol_c, p.reserve_mol_c);
    close(step.budget.respiration_mol_c, s.budget.respiration_mol_c);
    Ok(())
}

#[test]
fn water_shortage_and_empty_reserves_bound_growth_and_flush() -> Result<()> {
    let mut d = fixture();
    d["environment"]["initial_water_m"] = json!([0, 0]);
    d["soil_profile"]["lower"][0]["initial_water_m"] = json!([0, 0]);
    d["plants"][0]["reserve_mol_c"] = 0.into();
    d["events"].as_array_mut().unwrap().remove(0); // no irrigation
    let mut r = run(&d)?;
    let end = r.garden().end_exclusive();
    let s = r.seek(end)?;
    let p = &s.plants[0];
    let o = p.organs.as_ref().unwrap();
    assert!(p.unmet_respiration_mol_c > 0. && p.unmet_m3 > 0.);
    close(o.reserve_spent_on_flush_mol_c, 0.);
    close(o.leaf_mol_c, 0.);
    close(o.wood_mol_c, 0.5);
    close(s.budget.assimilation_mol_c, 0.);
    close(s.budget.carbon_residual_mol_c, 0.);
    Ok(())
}

#[test]
fn growth_allocation_pruning_and_replay_preserve_pools() -> Result<()> {
    let mut d = fixture();
    d["events"] =
        json!([{"at":1718973000,"sequence":1,"action":{"kind":"prune","plant":1,"fraction":1.}}]);
    let mut r = run(&d)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    let s = r.seek(Tick(start.0 + 900))?;
    let o = s.plants[0].organs.as_ref().unwrap();
    assert!(o.leaf_mol_c > 0.25 && o.wood_mol_c > 0.5 && o.root_mol_c > 0.25);
    close((o.leaf_mol_c - 0.25) * 2., o.root_mol_c - 0.25);
    let s = r.seek(Tick(start.0 + 1800))?;
    let o = s.plants[0].organs.as_ref().unwrap();
    close(o.leaf_mol_c, 0.);
    close(o.wood_mol_c, 0.);
    assert!(o.root_mol_c > 0.25);
    close(s.budget.carbon_residual_mol_c, 0.);
    let hash = r.seek(end)?.hash()?;
    let mut child = r.fork(start)?;
    assert_eq!(child.seek(end)?.hash()?, hash);
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("replay");
    r.save(&path)?;
    assert_eq!(Run::load(&path)?.state().hash()?, hash);
    Ok(())
}

#[test]
fn versions_and_allocation_parameters_are_explicit() {
    let mut d = fixture();
    d["model"] = json!("unknown-garden-model");
    assert!(run(&d).is_err());
    let mut d = fixture();
    d["leaf_m2_per_mol_structural_c"] = 1.into();
    assert!(run(&d).is_err());
    let mut d = fixture();
    d["organ_allocation"]["initial"]["root_fraction"] = 0.9.into();
    assert!(run(&d).is_err());
    let mut d = fixture();
    d["organ_allocation"]["construction_yield"] = 0.into();
    assert!(run(&d).is_err());
    let mut d: Value =
        serde_json::from_slice(include_bytes!("../../../data/layered.json")).unwrap();
    d["events"] = fixture()["events"].clone();
    assert!(run(&d).is_err());
}

#[test]
fn same_boundary_shed_flush_and_incorporation_conserve_tracked_n_and_carbon() -> Result<()> {
    let mut doc = dark();
    doc["events"] = json!([
        {"at":1718972100,"sequence":1,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":1,"mg_n":120}}},
        {"at":1718972100,"sequence":2,"action":{"kind":"shed_leaves","plant":1,"fraction":1}},
        {"at":1718972100,"sequence":3,"action":{"kind":"flush_leaves","plant":1,"max_reserve_mol_c":1000}},
        {"at":1718973000,"sequence":4,"action":{"kind":"incorporate","plant":1}}
    ]);
    let mut r = run(&doc)?;
    let first = r.seek(Tick(1718972100))?;
    close(first.plants[0].reserve_mol_c, 0.);
    assert!(first.plants[0].organs.as_ref().unwrap().leaf_mol_c > 0.);
    let n = first.nitrogen.as_ref().unwrap();
    assert!(n.surface[&0].residue_mg_n > 0 && first.plants[0].tracked_mg_n > 0);
    assert_eq!(n.residual_mg_n(&first.plants), 0);
    close(first.budget.carbon_residual_mol_c, 0.);
    let end = r.seek(Tick(1718973000))?;
    let n = end.nitrogen.as_ref().unwrap();
    assert_eq!(n.surface[&0].residue_mg_n, 120);
    assert_eq!(end.plants.len(), 1);
    close(end.budget.carbon_residual_mol_c, 0.);
    Ok(())
}

#[test]
fn leafless_opening_keeps_wood_and_can_flush_from_reserves() -> Result<()> {
    let mut doc = dark();
    doc["organ_allocation"]["initial"]["leaf_fraction"] = json!(0.);
    doc["events"] = json!([{"sequence":1,"at":1718972100,"action":{"kind":"flush_leaves","plant":1,"max_reserve_mol_c":0.05}}]);
    let mut r = run(&doc)?;
    let before = &r.state().plants[0];
    let organs = before.organs.as_ref().unwrap();
    assert_eq!(organs.leaf_mol_c, 0.);
    assert_eq!(organs.wood_mol_c, 0.75);
    assert_eq!(before.leaf_area_m2, 0.);
    let state = r.seek(Tick(1718972100))?;
    let o = state.plants[0].organs.as_ref().unwrap();
    close(o.leaf_mol_c, 0.05 * 0.75);
    close(o.wood_mol_c, 0.75);
    close(state.budget.carbon_residual_mol_c, 0.);
    Ok(())
}

fn daily_fixture() -> Value {
    serde_json::from_slice(include_bytes!("../../../data/daily-allocation.json")).unwrap()
}

#[test]
fn daily_construction_spends_only_net_production_at_shared_boundaries() -> Result<()> {
    for step in [3600, 1800] {
        let mut doc = daily_fixture();
        doc["step_seconds"] = json!(step);
        let mut garden = run(&doc)?;
        assert!(
            garden
                .component_hashes()
                .contains_key(ecosim::living::DAILY_ALLOCATION)
        );
        let start = garden.garden().start().0;
        let mut opening = garden.state().plants[0].clone();
        let mut opening_gross = 0.;
        for hour in 1..=54 {
            let state = garden.seek(Tick(start + hour * 3600))?;
            let p = &state.plants[0];
            let parts = p.organs.as_ref().unwrap();
            let previous = opening.organs.as_ref().unwrap();
            let gross = state.budget.assimilation_mol_c - opening_gross;
            let paid = parts.paid_maintenance_mol_c - previous.paid_maintenance_mol_c;
            let net = gross - paid - (p.unmet_respiration_mol_c - opening.unmet_respiration_mol_c);
            if hour % 24 == 0 {
                let spend = (net.max(0.) * 0.65).min(opening.reserve_mol_c + gross - paid);
                assert!(spend > 0.);
                close(p.structural_mol_c - opening.structural_mol_c, spend * 0.75);
                close(
                    parts.construction_respiration_mol_c - previous.construction_respiration_mol_c,
                    spend * 0.25,
                );
                close(
                    p.reserve_mol_c,
                    opening.reserve_mol_c + gross - paid - spend,
                );
                assert_eq!(p.daily_net_before_construction_mol_c, Some(0.));
                opening = p.clone();
                opening_gross = state.budget.assimilation_mol_c;
            } else {
                close(p.daily_net_before_construction_mol_c.unwrap(), net);
                assert_eq!(p.structural_mol_c, opening.structural_mol_c);
            }
            close(state.budget.carbon_residual_mol_c, 0.);
            close(state.budget.water_residual_m3, 0.);
        }
        let final_hash = garden.state().hash()?;
        garden.seek(Tick(start + 7 * 3600))?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mid-window.archive");
        garden.save(&path)?;
        let mut restored = Run::load(&path)?;
        assert_eq!(restored.state().hash()?, garden.state().hash()?);
        assert_eq!(restored.seek(Tick(start + 54 * 3600))?.hash()?, final_hash);
        let mut fork = garden.fork(Tick(start + 5 * 3600))?;
        assert_eq!(fork.seek(Tick(start + 54 * 3600))?.hash()?, final_hash);
    }
    Ok(())
}

#[test]
fn short_daylight_pulse_cannot_fund_growth_against_a_daily_deficit() -> Result<()> {
    let mut d = daily_fixture();
    let start = d["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let mut light = d["environment"]["forcing"][0].clone();
    let mut dark = light.clone();
    light["end"] = json!(start + 3600);
    dark["start"] = light["end"].clone();
    dark["end"] = json!(start + 86400);
    dark["direct_normal_ppfd"] = json!(0.);
    dark["diffuse_horizontal_ppfd"] = json!(0.);
    d["environment"]["forcing"] = json!([light, dark]);
    d["plants"][0]["reserve_mol_c"] = json!(0.);
    let mut daily = run(&d)?;
    d["organ_allocation"]
        .as_object_mut()
        .unwrap()
        .remove("timing");
    let mut immediate = run(&d)?;
    assert!(
        daily.seek(Tick(start + 3600))?.plants[0]
            .daily_net_before_construction_mol_c
            .unwrap()
            > 0.
    );
    let end = Tick(start + 86400);
    let p = &daily.seek(end)?.plants[0];
    assert_eq!(p.structural_mol_c, 1.);
    assert!(p.unmet_respiration_mol_c > 0.);
    assert!(immediate.seek(end)?.plants[0].structural_mol_c > p.structural_mol_c);
    Ok(())
}

#[test]
fn partial_class_removal_carries_only_the_survivors_pending_production() -> Result<()> {
    let mut doc = daily_fixture();
    let start = doc["environment"]["forcing"][0]["start"].as_i64().unwrap();
    doc["plants"][0]["cohort"] = json!({"model":ecosim::living::STAND_MODEL,"stock_basis":"class_total","taxon":"synthetic","established_at":start,"stems":4,"provenance":"timing test"});
    let mut whole = run(&doc)?;
    doc["events"] = json!([{"at":start+3600,"sequence":1,"action":{"kind":"thin_stems","plant":1,"stems":3,"fate":"export_whole_plants"}}]);
    let mut thinned = run(&doc)?;
    let at = Tick(start + 3600);
    let group = &whole.seek(at)?.plants[0];
    let remaining = &thinned.seek(at)?.plants[0];
    assert_ne!(group.daily_net_before_construction_mol_c, Some(0.));
    close(
        remaining.daily_net_before_construction_mol_c.unwrap(),
        group.daily_net_before_construction_mol_c.unwrap() / 4.,
    );
    close(remaining.height_m, group.height_m);
    close(
        thinned
            .seek(Tick(start + 86400))?
            .budget
            .carbon_residual_mol_c,
        0.,
    );
    for invalid in [json!(0), json!(5400 + 1)] {
        doc["step_seconds"] = invalid;
        assert!(run(&doc).is_err());
    }
    Ok(())
}

#[test]
fn measured_projected_area_follows_the_profile_through_shedding_flush_and_replay() -> Result<()> {
    let mut d = fixture();
    // The profile uses the same physiology as the control. Only needle structure differs.
    let structure = json!({"projected_area_cm2_per_g_dry":100., "carbon_fraction_dry_mass":0.5,
        "area_source":"synthetic unit conversion", "carbon_source":"synthetic dry mass",
        "study_support":"green projected foliage in this test"});
    d["direct_leaf_profiles"] = json!([{"id":1,"form":"tree","taxon":"Test pine",
        "basis":"assumed","source":"test","study_support":"fixture leaf curve",
        "structure":structure,"response":d["leaf_response"]}]);
    d["plants"][0]["leaf_profile"] = json!(1);
    let mut r = run(&d)?;
    let start = r.garden().start();
    for step in 0..=4 {
        let state = r.seek(Tick(start.0 + 900 * step))?;
        for p in &state.plants {
            let leaf_c = p.organs.as_ref().unwrap().leaf_mol_c;
            if p.leaf_profile.is_some() {
                let grams_dry = leaf_c * 12.011 / 0.5;
                close(p.leaf_area_m2 * 10_000., grams_dry * 100.);
            } else {
                close(
                    p.leaf_area_m2,
                    leaf_c
                        * d["organ_allocation"]["leaf_m2_per_mol_leaf_c"]
                            .as_f64()
                            .unwrap(),
                );
            }
        }
        close(state.budget.carbon_residual_mol_c, 0.);
    }
    let end = r.garden().end_exclusive();
    let expected = r.seek(end)?.hash()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stand.archive");
    r.save(&path)?;
    assert_eq!(Run::load(&path)?.seek(end)?.hash()?, expected);
    for (key, bad) in [
        ("carbon_fraction_dry_mass", json!(0)),
        ("carbon_fraction_dry_mass", json!(1.1)),
        ("projected_area_cm2_per_g_dry", json!(-1)),
        ("area_source", json!(" ")),
    ] {
        let mut invalid = d.clone();
        invalid["direct_leaf_profiles"][0]["structure"][key] = bad;
        assert!(run(&invalid).is_err());
    }
    Ok(())
}
