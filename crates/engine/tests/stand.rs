use ecosim::{Result, Tick, living::Run};
use serde_json::{Value, json};
const SCENE: &[u8] = include_bytes!("../../../data/stand-classes.json");
const START: i64 = 1718971200;
fn make(v: &Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(v)?)
}

#[test]
fn adjacent_census_areas_partition_living_stocks_on_a_boundary() -> Result<()> {
    use ecosim::living::PlotRect;
    let mut run = Run::from_json(SCENE)?;
    let grid = run.garden().grid().clone();
    let state = run.seek(Tick(START + 2700))?;
    let boundary = state.plants[1].east_m;
    let west = PlotRect {
        west_m: 0.,
        south_m: 0.,
        east_m: boundary,
        north_m: grid.width_m.0,
    };
    let east = PlotRect {
        west_m: boundary,
        east_m: f64::from(grid.columns) * grid.width_m.0,
        ..west
    };
    let census =
        |area| Ok::<_, ecosim::Error>(state.height_bands_within(&[], &grid, area)?.remove(0));
    let (left, right) = (census(west)?, census(east)?);
    let total = state.height_bands(&[])?.remove(0);
    assert_eq!(right.stems, u64::from(state.plants[1].stems()));
    assert_eq!(left.stems + right.stems, total.stems);
    assert_eq!(left.records + right.records, total.records);
    assert_eq!(
        left.structural_mol_c + right.structural_mol_c,
        total.structural_mol_c
    );
    assert_eq!(
        left.reserve_mol_c + right.reserve_mol_c,
        total.reserve_mol_c
    );
    assert_eq!(left.leaf_area_m2 + right.leaf_area_m2, total.leaf_area_m2);
    let empty = census(PlotRect {
        north_m: state.plants[0].north_m,
        ..west
    })?;
    assert_eq!((empty.stems, empty.minimum_height_m), (0, None));
    assert!(
        census(PlotRect {
            east_m: west.west_m,
            ..west
        })
        .is_err()
    );
    assert!(
        census(PlotRect {
            south_m: -grid.width_m.0,
            ..west
        })
        .is_err()
    );
    Ok(())
}

#[test]
fn height_census_counts_stems_and_class_totals_at_the_requested_boundary() -> Result<()> {
    use ecosim::Metres;
    let mut run = Run::from_json(SCENE)?;
    let origin = run.state();
    for edges in [
        vec![0.],
        vec![-1.],
        vec![f64::NAN],
        vec![f64::INFINITY],
        vec![1., 1.],
        vec![2., 1.],
    ] {
        assert!(
            origin
                .height_bands(&edges.into_iter().map(Metres).collect::<Vec<_>>())
                .is_err()
        );
    }
    let bins = origin.height_bands(&[Metres(1.2), Metres(1.4)])?;
    assert_eq!((bins[0].stems, bins[0].minimum_height_m), (0, None));
    assert_eq!(
        (bins[1].stems, bins[1].records, bins[1].structural_mol_c),
        (32, 1, 32.)
    );
    assert_eq!(
        (bins[2].stems, bins[2].upper_m, bins[2].maximum_height_m),
        (64, None, Some(1.4))
    );
    assert_eq!(bins[2].minimum_reserve_mol_c_per_stem, Some(0.12));
    let after = run.seek(Tick(START + 2700))?.height_bands(&[])?;
    assert_eq!(after[0].stems, 64);
    assert_eq!(run.seek(Tick(START))?.height_bands(&[])?[0].stems, 96);
    Ok(())
}
#[test]
fn partial_mortality_retains_per_stem_size_and_debits_organs_and_nitrogen() -> Result<()> {
    let mut v: Value = serde_json::from_slice(SCENE)?;
    v["events"] = json!([{"at":START+900,"sequence":1,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":1,"mg_n":17}}}]);
    let mut alive = v.clone();
    alive.as_object_mut().unwrap().remove("demography");
    let mut control = make(&alive)?;
    let mut r = make(&v)?;
    let at = Tick(START + 2700);
    let a = control.seek(at)?;
    let s = r.seek(at)?;
    assert_eq!((s.plants[0].stems(), s.plants[1].stems()), (48, 16));
    assert_eq!(s.survival_censuses[0].classes[0].opening, 64);
    for (p, q) in s.plants.iter().zip(&a.plants) {
        assert!((p.height_m - q.height_m).abs() < 1e-12);
        assert!(
            (p.structural_mol_c / f64::from(p.stems()) - q.structural_mol_c / f64::from(q.stems()))
                .abs()
                < 1e-12
        );
    }
    assert_eq!(s.plants[0].tracked_mg_n, 13);
    let n = s.nitrogen.as_ref().unwrap();
    assert_eq!(n.residual_mg_n(&s.plants), 0);
    assert!(n.surface.values().any(|p| {
        p.dead_tissues
            .as_ref()
            .is_some_and(|d| d.roots_mol_c > 0. && d.wood_mol_c > 0.)
    }));
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = s.hash()?;
    r.seek(Tick(START))?;
    assert_eq!(r.seek(at)?.hash()?, hash);
    Ok(())
}
#[test]
fn billions_need_one_record_and_the_planting_tool_imports_one_stem() -> Result<()> {
    let mut v: Value = serde_json::from_slice(SCENE)?;
    v["plants"][0]["cohort"]["stems"] = json!(u32::MAX);
    let mut r = make(&v)?;
    let p = r.planting_templates()[0].one_stem()?;
    assert_eq!(p.cohort.as_ref().unwrap().stems, 1);
    assert!((p.structural_mol_c * f64::from(u32::MAX) - 64.).abs() < 1e-12);
    let s = r.seek(Tick(START + 2700))?;
    assert_eq!(s.plants.len(), 2);
    assert!(s.plants[0].stems().abs_diff(3221225471) <= 1);
    assert_eq!(
        r.seek(Tick(START))?.height_bands(&[])?[0].stems,
        u64::from(u32::MAX) + 32
    );
    let mut invalid = v.clone();
    invalid["plants"][0]["cohort"]["stems"] = json!(0);
    assert!(make(&invalid).is_err());
    v["demography"]["crops"] = json!([{"lot":7,"at":START+900,"mother":1,"max_seeds":1,"mol_c_per_seed":0.01,"mg_n_per_seed":0,"construction_yield":1,"reserve_fraction":0.5,"provenance":"Individual mother required"}]);
    assert!(make(&v).is_err());
    Ok(())
}

#[test]
fn thinning_after_survival_moves_current_stocks_and_preserves_representative_size() -> Result<()> {
    let mut v: Value = serde_json::from_slice(SCENE)?;
    let at = Tick(START + 2700);
    v["events"] = json!([{"at":START+900,"sequence":0,"action":{"kind":"nitrogen","flow":{"process":"fix","plant":1,"mg_n":17}}}]);
    let mut baseline = make(&v)?;
    let before = baseline.seek(at)?;
    let mut plan: Vec<Value> =
        serde_json::from_slice(include_bytes!("../../../data/stand-thinning-plan.json"))?;
    v["events"].as_array_mut().unwrap().append(&mut plan);
    let mut run = make(&v)?;
    let after = run.seek(at)?;
    assert_eq!(after.stem_removals.len(), 2);
    assert_eq!(after.plants[0].stems(), 36);
    assert_eq!(after.plants[1].stems(), 8);
    for (i, receipt) in after.stem_removals.iter().enumerate() {
        let p = &after.plants[i];
        let q = &before.plants[i];
        assert_eq!(receipt.opening, q.stems());
        assert_eq!(receipt.opening - receipt.removed, p.stems());
        let ratio = f64::from(p.stems()) / f64::from(q.stems());
        assert!((p.height_m - q.height_m).abs() < 1e-12);
        assert!((p.leaf_area_m2 - q.leaf_area_m2 * ratio).abs() < 1e-12);
        assert!((p.reserve_mol_c - q.reserve_mol_c * ratio).abs() < 1e-12);
        assert!((p.structural_mol_c - q.structural_mol_c * ratio).abs() < 1e-12);
        assert_eq!(p.received_m3, q.received_m3);
        assert!(
            (receipt.moved_mol_c - (q.structural_mol_c + q.reserve_mol_c) * (1. - ratio)).abs()
                < 1e-12
        );
    }
    assert!((after.budget.harvest_mol_c - after.stem_removals[0].moved_mol_c).abs() < 1e-12);
    let n = after.nitrogen.as_ref().unwrap();
    let old = before.nitrogen.as_ref().unwrap();
    assert_eq!(n.exported_mg_n, 3);
    assert_eq!(n.residual_mg_n(&after.plants), 0);
    let palm = &before.plants[1];
    let live = palm.organs.as_ref().unwrap();
    let key = palm.cell.0;
    let retained = &n.surface[&key];
    let previous = &old.surface[&key];
    let dead = retained.dead_tissues.as_ref().unwrap();
    let prior_dead = previous.dead_tissues.as_ref().unwrap();
    assert!((dead.wood_mol_c - prior_dead.wood_mol_c - live.wood_mol_c * 0.5).abs() < 1e-12);
    assert!((dead.roots_mol_c - prior_dead.roots_mol_c - live.root_mol_c * 0.5).abs() < 1e-12);
    assert!(
        (retained.leaf_litter.as_ref().unwrap().remaining_mol_c
            - previous.leaf_litter.as_ref().unwrap().remaining_mol_c
            - live.leaf_mol_c * 0.5)
            .abs()
            < 1e-12
    );
    assert!(
        (retained.residue_mol_c - previous.residue_mol_c - palm.reserve_mol_c * 0.5).abs() < 1e-12
    );
    let surface_c = |n: &ecosim::living::Nitrogen| {
        n.surface
            .values()
            .map(|p| p.stored_carbon_mol())
            .sum::<f64>()
    };
    assert!((surface_c(n) - surface_c(old) - after.stem_removals[1].moved_mol_c).abs() < 1e-12);
    assert!(after.budget.carbon_residual_mol_c.abs() < 1e-12);
    let hash = after.hash()?;
    assert!(run.seek(Tick(at.0 + 900))?.stem_removals.is_empty());
    let report = run.interval_balance(Tick(at.0 - 900), Tick(at.0 + 900))?;
    let stems = &report["balances"]["living_stems"];
    assert_eq!(stems["outputs"]["removed_off_site"]["difference"], 12.);
    assert_eq!(stems["outputs"]["removed_on_site"]["difference"], 8.);
    assert_eq!(stems["outputs"]["census_deaths"]["difference"], 32.);
    assert_eq!(stems["stocks"]["live_stems"]["difference"], -52.);
    assert_eq!(stems["residual"], 0.);
    assert_eq!(run.seek(at)?.hash()?, hash);
    Ok(())
}

#[test]
fn invalid_or_overbooked_thinning_fails_before_branch_commit() -> Result<()> {
    use ecosim::{
        living::{Action, Event, StemFate},
        uptake::PlantId,
    };
    let mut r = Run::from_json(SCENE)?;
    let at = Tick(START + 2700);
    let event = |sequence, stems| Event {
        at,
        sequence,
        action: Action::ThinStems {
            plant: PlantId(1),
            stems,
            fate: StemFate::LeaveOnSite,
        },
    };
    let manifest = r.manifest_hash()?;
    for invalid in [
        vec![event(1, 0)],
        vec![event(1, 49)],
        vec![event(1, 40), event(2, 9)],
        vec![event(1, 48), event(2, 1)],
    ] {
        assert!(r.schedule_many(invalid).is_err());
        assert_eq!(r.manifest_hash()?, manifest);
    }
    r.schedule_many(vec![event(1, 40), event(2, 8)])?;
    let s = r.seek(at)?;
    assert_eq!(s.stem_removals[1].opening, 8);
    assert_eq!(s.plants.len(), 1);
    assert_eq!(s.plants[0].id, PlantId(2));
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    Ok(())
}

#[test]
fn unpartitioned_and_large_classes_need_no_per_stem_materialization() -> Result<()> {
    let mut v: Value = serde_json::from_slice(include_bytes!("../../../data/living.json"))?;
    let stand: Value = serde_json::from_slice(SCENE)?;
    let start = v["environment"]["forcing"][0]["start"].as_i64().unwrap();
    let at = Tick(start + v["step_seconds"].as_i64().unwrap());
    v["plants"][0]["cohort"] = stand["plants"][0]["cohort"].clone();
    v["plants"][0]["cohort"]["established_at"] = json!(start);
    v["plants"][0]["cohort"]["stems"] = json!(u32::MAX);
    v["events"] = json!([{"at":at,"sequence":1,"action":{"kind":"thin_stems","plant":1,"stems":u32::MAX-1,"fate":"leave_on_site"}}]);
    let mut r = make(&v)?;
    let s = r.seek(at)?;
    assert_eq!(s.plants[0].stems(), 1);
    assert_eq!(s.stem_removals[0].opening, u32::MAX);
    let pool = s
        .nitrogen
        .as_ref()
        .unwrap()
        .surface
        .values()
        .next()
        .unwrap();
    assert_eq!(pool.residue_mol_c, s.stem_removals[0].moved_mol_c);
    assert!(pool.dead_tissues.is_none());
    assert!(s.budget.carbon_residual_mol_c.abs() < 1e-12);
    Ok(())
}

#[test]
fn patch_uses_area_overlap_and_thinning_reduces_density_on_the_same_ground() -> Result<()> {
    use ecosim::Metres;
    let mut doc: Value = serde_json::from_slice(SCENE)?;
    let optical: Value =
        serde_json::from_slice(include_bytes!("../../../data/crown-overlap.json"))?;
    doc.as_object_mut().unwrap().remove("canopy_model");
    doc.as_object_mut().unwrap().remove("demography");
    doc["plants"].as_array_mut().unwrap().truncate(1);
    doc["crown_light"] = optical["crown_light"].clone();
    doc["growth_fraction"] = json!(0.);
    // At 25 cm resolution x=0.125 and x=1.125 bisect the end pixels.
    let patch = json!({"west_m":0.125,"east_m":1.125,"south_m":0.,"north_m":1.});
    doc["plants"][0]["cohort"]["foliage_patch"] = patch.clone();
    doc["events"] = json!([{"at":START+900,"sequence":1,"action":{"kind":"thin_stems","plant":1,"stems":32,"fate":"export_whole_plants"}}]);
    let mut r = make(&doc)?;
    let one = serde_json::to_value(r.planting_templates()[0].one_stem()?)?;
    assert!(one["cohort"].get("foliage_patch").is_none());
    for (at, expected_leaf) in [(START, 32.), (START + 900, 16.)] {
        let state = r.seek(Tick(at))?;
        assert_eq!(state.plants[0].leaf_area_m2, expected_leaf);
        for (x, fraction) in [(0.01, 0.5), (0.5, 1.), (1.15, 0.5), (1.4, 0.)] {
            let profile = r.crown_profile(Metres(x), Metres(0.5), &[Metres(0.)])?;
            assert_eq!(
                profile.readings[0].leaf_area_index_above,
                expected_leaf * fraction
            );
        }
    }
    let end = r.garden().end_exclusive();
    let state = r.seek(end)?;
    assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
    assert_eq!(
        state.crown_light.as_ref().unwrap().clipped_projection_m2,
        0.
    );
    let hash = state.hash()?;
    r.seek(Tick(START + 900))?;
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("thinned.archive");
    r.save(&archive)?;
    assert_eq!(Run::load(&archive)?.seek(end)?.hash()?, hash);
    for (key, v) in [
        ("west_m", -0.1),
        ("east_m", 2.1),
        ("west_m", 0.51),
        ("east_m", 0.125),
        ("north_m", 0.5),
    ] {
        doc["plants"][0]["cohort"]["foliage_patch"] = patch.clone();
        doc["plants"][0]["cohort"]["foliage_patch"][key] = json!(v);
        assert!(make(&doc).is_err());
    }
    doc["plants"][0]["cohort"]["foliage_patch"] = patch;
    doc.as_object_mut().unwrap().remove("crown_light");
    assert!(make(&doc).is_err());
    Ok(())
}

#[test]
fn selective_recovery_accounts_for_removed_tissues_and_integer_n_once() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(SCENE)?;
    scene["events"] = json!([{"at":START+900,"sequence":0,"action":{"kind":"nitrogen",
        "flow":{"process":"fix","plant":1,"mg_n":101}}}]);
    let mut uncut = make(&scene)?;
    let at = Tick(START + 2700);
    let undisturbed = uncut.seek(at)?;
    let event = json!({"at":at.0,"sequence":1,"action":{"kind":"thin_stems","plant":1,"stems":12,
        "fate":{"recover_tissues":{"parts":4,"wood":3,"leaf":1,"tracked_n":2}}}});
    scene["events"].as_array_mut().unwrap().push(event);
    let mut run = make(&scene)?;
    let after = run.seek(at)?;
    let receipt = &after.stem_removals[0];
    let recovered = receipt.recovery.as_ref().unwrap();
    let original = &undisturbed.plants[0];
    let original_organs = original.organs.as_ref().unwrap();
    let removed_share = 12. / f64::from(original.stems());
    let close = |a: f64, b: f64| {
        assert!(
            (a - b).abs() < 1e-12 * (1. + b.abs()),
            "{a} differs from {b}"
        )
    };
    close(
        recovered.exported_wood_mol_c,
        original_organs.wood_mol_c * removed_share * 0.75,
    );
    close(
        recovered.exported_leaf_mol_c,
        original_organs.leaf_mol_c * removed_share * 0.25,
    );
    close(
        recovered.retained_roots_mol_c,
        original_organs.root_mol_c * removed_share,
    );
    close(
        recovered.retained_reserve_mol_c,
        original.reserve_mol_c * removed_share,
    );
    let exported = recovered.exported_wood_mol_c + recovered.exported_leaf_mol_c;
    let retained = recovered.retained_leaf_mol_c
        + recovered.retained_wood_mol_c
        + recovered.retained_roots_mol_c
        + recovered.retained_reserve_mol_c;
    close(exported + retained, receipt.moved_mol_c);
    close(
        after.budget.harvest_mol_c - undisturbed.budget.harvest_mol_c,
        exported,
    );
    assert!(recovered.exported_mg_n > 0);
    assert_eq!(recovered.exported_mg_n, receipt.moved_mg_n / 2);
    assert_eq!(
        recovered.retained_mg_n + recovered.exported_mg_n,
        receipt.moved_mg_n
    );
    assert_eq!(
        after
            .nitrogen
            .as_ref()
            .unwrap()
            .residual_mg_n(&after.plants),
        0
    );
    let hash = after.hash()?;
    let recovered_wood = recovered.exported_wood_mol_c;
    let end = Tick(at.0 + 900);
    assert!(run.seek(end)?.stem_removals.is_empty());
    let balances = run.interval_balance(Tick(START), end)?;
    let b = &balances["balances"];
    close(
        b["recovered_material"]["wood_mol_c"]["difference"]
            .as_f64()
            .unwrap(),
        recovered_wood,
    );
    assert_eq!(
        b["living_stems"]["outputs"]["felled_for_recovery"]["difference"],
        12.
    );
    assert_eq!(b["living_stems"]["residual"], 0.);
    close(b["carbon_mol_c"]["residual"].as_f64().unwrap(), 0.);
    assert_eq!(run.seek(at)?.hash()?, hash);
    Ok(())
}

#[test]
fn tissue_recovery_needs_resolved_stocks_and_a_valid_destination() -> Result<()> {
    use ecosim::living::{Action, Event, RecoveryShares, StemFate};
    use ecosim::uptake::PlantId;
    let shares = RecoveryShares {
        parts: 2,
        wood: 0,
        leaf: 1,
        tracked_n: 1,
    };
    // A leaf-only recovery in the bare season cannot carry away N.
    let bare = shares.exported(10., 0., 13)?;
    assert_eq!((bare.wood_mol_c, bare.leaf_mol_c, bare.mg_n), (0., 0., 0));
    let mut unpartitioned = Run::from_json(include_bytes!("../../../data/layered.json"))?;
    let event = Event {
        at: Tick(unpartitioned.state().at.0 + unpartitioned.step_seconds()),
        sequence: 150,
        action: Action::ThinStems {
            plant: PlantId(1),
            stems: 1,
            fate: StemFate::RecoverTissues(shares),
        },
    };
    let manifest = unpartitioned.manifest_hash()?;
    assert!(unpartitioned.schedule(event).is_err());
    assert_eq!(unpartitioned.manifest_hash()?, manifest);
    assert!(
        RecoveryShares { wood: 3, ..shares }
            .exported(10., 1., 13)
            .is_err()
    );
    Ok(())
}
