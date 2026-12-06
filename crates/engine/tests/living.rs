use ecosim::{
    CellId, Error, Result, Tick,
    living::{Action, DEMO, Event, Run},
    uptake::PlantId,
};

fn fixture() -> serde_json::Value {
    serde_json::from_slice(DEMO).unwrap()
}
fn run(doc: &serde_json::Value) -> Result<Run> {
    Run::from_json(&serde_json::to_vec(doc)?)
}
#[test]
fn scrub_to_retained_history_reuses_committed_state() -> Result<()> {
    let mut run = Run::from_json(DEMO)?;
    let start = run.garden().start();
    let checkpoint = Tick(start.0 + 2 * 86400);
    let step = run.step_seconds();
    run.seek(checkpoint)?;
    let held = run.snapshot();
    let expected = run.seek(Tick(checkpoint.0 + step))?.hash()?;
    run.seek(run.garden().end_exclusive())?;
    let fork = run.fork(checkpoint)?;
    assert!(std::sync::Arc::ptr_eq(&held, &fork.snapshot()));
    run.seek(start)?;
    // Permit the initial check and one integration step. Replaying from the
    // origin would exhaust the allowance and return a cancellation.
    let mut polls = 0;
    let restored = run.seek_interruptible(Tick(checkpoint.0 + step), || {
        polls += 1;
        polls > 2
    })?;
    assert_eq!(restored.hash()?, expected);
    assert_eq!(polls, 2);
    assert_eq!(held.at, checkpoint);
    Ok(())
}

#[test]
fn interrupted_archive_replay_preserves_disk_history() -> Result<()> {
    let mut run = Run::from_json(DEMO)?;
    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    let final_hash = run.seek(end)?.hash()?;
    let cursor = Tick(start.0 + run.step_seconds());
    let cursor_hash = run.seek(cursor)?.hash()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("history.json");
    run.save(&path)?;
    let before = std::fs::read(&path)?;
    let mut polls = 0;
    let interrupted = Run::load_interruptible(&path, || {
        polls += 1;
        polls == 50
    });
    assert!(matches!(interrupted, Err(Error::Cancelled)));
    assert_eq!(std::fs::read(&path)?, before);
    let mut restored = Run::load(&path)?;
    assert_eq!(restored.state().hash()?, cursor_hash);
    assert_eq!(restored.fork(end)?.state().hash()?, final_hash);
    assert_eq!(restored.seek(end)?.hash()?, final_hash);
    Ok(())
}

#[test]
fn weekly_conservation_and_permanent_ids() -> Result<()> {
    let mut r = Run::from_json(DEMO)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    let step = r.step_seconds();
    let ids: Vec<_> = r.state().plants.iter().map(|p| p.id).collect();
    let mut last = 0.;
    for at in (start.0 + step..=end.0).step_by(step as usize) {
        let s = r.seek(Tick(at))?;
        assert!(s.soil_m3.iter().all(|v| *v >= 0.));
        assert!(
            s.plants
                .iter()
                .all(|p| p.structural_mol_c >= 0. && p.reserve_mol_c >= 0.)
        );
        assert!(s.plants.iter().map(|p| p.id).eq(ids.iter().copied()));
        assert!(s.budget.water_residual_m3.abs() < 1e-12);
        assert!(s.budget.carbon_residual_mol_c.abs() < 1e-11);
        assert!(s.budget.assimilation_mol_c >= last);
        last = s.budget.assimilation_mol_c;
    }
    let b = &r.state().budget;
    assert!(
        b.assimilation_mol_c > 0.
            && b.transpiration_m3 > 0.
            && b.respiration_mol_c > 0.
            && b.harvest_mol_c > 0.
    );
    assert_eq!(b.irrigation_m3, 0.015);
    assert!(r.state().plants.iter().any(|p| p.unmet_m3 > 0.));
    Ok(())
}

#[test]
fn dry_soil_and_dark_prevent_assimilation() -> Result<()> {
    let mut doc = fixture();
    doc["events"] = serde_json::json!([]);
    for w in doc["environment"]["initial_water_m"]
        .as_array_mut()
        .unwrap()
    {
        *w = 0.into();
    }
    for f in doc["environment"]["forcing"].as_array_mut().unwrap() {
        f["rain_m"] = 0.into();
    }
    let mut r = run(&doc)?;
    let start = r.garden().start();
    let end = r.garden().end_exclusive();
    r.seek(Tick(start.0 + r.step_seconds()))?;
    assert_eq!(r.state().budget.assimilation_mol_c, 0.);
    assert!(r.state().budget.respiration_mol_c > 0.);
    r.seek(end)?;
    assert_eq!(r.state().budget.transpiration_m3, 0.);
    assert_eq!(r.state().budget.assimilation_mol_c, 0.);
    assert!(
        r.state()
            .plants
            .iter()
            .all(|p| p.unmet_m3 > 0. && p.unmet_respiration_mol_c > 0. && p.structural_mol_c == 1.)
    );
    Ok(())
}

#[test]
fn stable_order_forks_rewind_and_archive() -> Result<()> {
    let mut doc = fixture();
    doc["plants"].as_array_mut().unwrap().reverse();
    let mut permuted = run(&doc)?;
    let mut base = Run::from_json(DEMO)?;
    let mid = Tick(base.garden().start().0 + 86400);
    let end = base.garden().end_exclusive();
    base.seek(end)?;
    let canonical = base.state().hash()?;
    assert_eq!(permuted.seek(end)?.hash()?, canonical);
    let mut child = base.fork(mid)?;
    let irrigation = Event {
        at: Tick(mid.0 + child.step_seconds()),
        sequence: child.next_sequence()?,
        action: Action::Irrigate {
            cell: CellId(7),
            volume_m3: 0.02,
        },
    };
    base.seek(mid)?;
    assert!(base.schedule(irrigation.clone()).is_err());
    child.schedule(irrigation)?;
    child.seek(end)?;
    let changed = child.state().hash()?;
    assert_ne!(canonical, changed);
    assert_eq!(base.seek(end)?.hash()?, canonical);
    assert!(child.state().plants[2].structural_mol_c > base.state().plants[2].structural_mol_c);
    assert_eq!(
        child.state().plants[0].structural_mol_c,
        base.state().plants[0].structural_mol_c
    );
    child.seek(mid)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("branch.json");
    child.save(&file)?;
    let mut restored = Run::load(&file)?;
    assert_eq!(restored.manifest_hash()?, child.manifest_hash()?);
    assert_eq!(restored.state().hash()?, child.state().hash()?);
    assert_eq!(restored.seek(end)?.hash()?, changed);
    let mut encoded: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
    encoded[0]["tip"] = 0.into();
    std::fs::write(&file, serde_json::to_vec(&encoded)?)?;
    assert!(matches!(Run::load(&file), Err(Error::Corrupt)));
    Ok(())
}
#[test]
fn management_timing_and_invalid_configs() -> Result<()> {
    let mut r = Run::from_json(DEMO)?;
    let at = Tick(r.garden().start().0 + r.step_seconds());
    r.schedule(Event {
        at,
        sequence: r.next_sequence()?,
        action: Action::Prune {
            plant: PlantId(3),
            fraction: 1.,
        },
    })?;
    let s = r.seek(at)?;
    assert_eq!(s.plants[2].leaf_area_m2, 0.);
    assert_eq!(s.plants[2].id, PlantId(3));
    assert_eq!(s.budget.harvest_mol_c, 1.);
    assert!(r.seek(Tick(at.0 + 1)).is_err());
    let mut d = fixture();
    d["plants"][0]["id"] = 2.into();
    assert!(run(&d).is_err());
    let mut d = fixture();
    d["step_seconds"] = 73.into();
    assert!(run(&d).is_err());
    Ok(())
}

#[test]
fn transplant_remove_and_prune_preserve_carbon_and_history() -> Result<()> {
    let mut r = Run::from_json(DEMO)?;
    let start = r.garden().start();
    let step = r.step_seconds();
    let mut template = r.planting_templates()[0].clone();
    template.id = r.next_plant_id()?;
    template.east_m = 8.5;
    let id = template.id;
    let at = Tick(start.0 + step);
    let event = Event {
        at,
        sequence: r.next_sequence()?,
        action: Action::Transplant {
            record: None,
            specimen: Box::new(template.clone()),
        },
    };
    r.schedule(event.clone())?;
    let before = r.manifest_hash()?;
    assert!(
        r.schedule(Event {
            at: Tick(at.0 + step),
            sequence: 25,
            ..event
        })
        .is_err()
    );
    assert_eq!(r.manifest_hash()?, before);
    let planted = r.seek(at)?;
    let p = planted.plants.last().unwrap();
    assert_eq!(p.id, id);
    assert_eq!(p.planted_at, at);
    assert_eq!(p.structural_mol_c, template.structural_mol_c);
    assert!((planted.budget.imported_mol_c - 1.12).abs() < 1e-14);
    let mut branch = r.fork(at)?;
    branch.schedule(Event {
        at: Tick(at.0 + step),
        sequence: branch.next_sequence()?,
        action: Action::Remove { plant: id },
    })?;
    assert!(
        branch
            .schedule(Event {
                at: Tick(at.0 + 2 * step),
                sequence: branch.next_sequence()?,
                action: Action::Prune {
                    plant: id,
                    fraction: 0.1
                }
            })
            .is_err()
    );
    let end = branch.garden().end_exclusive();
    let final_state = branch.seek(end)?;
    assert_eq!(final_state.plants.len(), 6);
    assert!(final_state.budget.harvest_mol_c > 1.);
    assert!(final_state.budget.carbon_residual_mol_c.abs() < 1e-11);
    assert_eq!(branch.seek(at)?.plants.len(), 7);
    assert_eq!(r.seek(end)?.plants.len(), 7);
    Ok(())
}

#[test]
fn rejected_integration_boundary_is_atomic() -> Result<()> {
    let mut r = Run::from_json(DEMO)?;
    let before = r.state().hash()?;
    let at = Tick(r.garden().start().0 + r.step_seconds());
    for sequence in [100, 101] {
        r.schedule(Event {
            at,
            sequence,
            action: Action::Irrigate {
                cell: CellId(1),
                volume_m3: f64::MAX,
            },
        })?;
    }
    assert!(r.seek(at).is_err());
    assert_eq!(r.state().hash()?, before);
    Ok(())
}

#[test]
fn elevated_leaf_sees_over_wall_and_wet_shaded_leaf_fixes_less() -> Result<()> {
    let mut doc = fixture();
    // Same cell and carbon stocks, horizontal leaves on opposite sides of the
    // shadow top. This isolates beam occlusion without changing local water.
    doc["plants"].as_array_mut().unwrap().truncate(2);
    for (i, p) in doc["plants"].as_array_mut().unwrap().iter_mut().enumerate() {
        p["east_m"] = 5.0.into();
        p["north_m"] = 5.0.into();
        p["height_m"] = [0.1, 4.][i].into();
    }
    doc["environment"]["forcing"] = serde_json::json!([{
        "start":1718971200,"end":1718973000,"direct_normal_ppfd":700,"diffuse_horizontal_ppfd":120,"rain_m":0,"wind_east_m_s":1,"wind_north_m_s":0
    }]);
    doc["events"] = serde_json::json!([]);
    let mut r = run(&doc)?;
    let s = r.seek(Tick(1718972100))?;
    assert_eq!(s.plants[0].sampled_ppfd, Some(120.));
    assert!(s.plants[1].sampled_ppfd.unwrap() > 700.);
    assert_eq!(s.plants[0].last_water_fraction, Some(1.));
    assert!(s.plants[1].structural_mol_c > s.plants[0].structural_mol_c);
    Ok(())
}

#[test]
fn annual_rewind_uses_distributed_history_and_retains_an_off_cadence_fork() -> Result<()> {
    let bytes = include_bytes!("../../../data/seasonal.json");
    let mut direct = Run::from_json(bytes)?;
    let start = direct.garden().start();
    let end = direct.garden().end_exclusive();
    let step = direct.step_seconds();
    let fork_at = Tick(start.0 + 150 * 86400 + 3 * step);
    let after_fork = Tick(fork_at.0 + step);
    let expected_fork = direct.seek(fork_at)?.hash()?;
    let expected_after = direct.seek(after_fork)?.hash()?;
    let closing = direct.seek(end)?.hash()?;
    // At this target the old cache only contained checkpoints from December.
    // One preparation check and at most 46 days of hourly integration suffice.
    let mut checks = 0;
    assert_eq!(
        direct
            .seek_interruptible(fork_at, || {
                checks += 1;
                checks > 46 * 24 + 1
            })?
            .hash()?,
        expected_fork
    );
    let held = direct.snapshot();
    let mut child = direct.fork(fork_at)?;
    assert!(std::sync::Arc::ptr_eq(&held, &child.snapshot()));
    assert_eq!(child.seek(end)?.hash()?, closing);
    child.seek(start)?;
    let mut checks = 0;
    assert_eq!(
        child
            .seek_interruptible(after_fork, || {
                checks += 1;
                checks > 2
            })?
            .hash()?,
        expected_after
    );
    child.seek(fork_at)?;
    assert!(std::sync::Arc::ptr_eq(&held, &child.snapshot()));

    // The replay recipe rebuilds the exact branch-point checkpoint on load.
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("annual.json");
    child.save(&file)?;
    let mut restored = Run::load(&file)?;
    restored.seek(start)?;
    let mut checks = 0;
    assert_eq!(
        restored
            .seek_interruptible(after_fork, || {
                checks += 1;
                checks > 2
            })?
            .hash()?,
        expected_after
    );
    Ok(())
}

#[test]
fn short_run_checkpoints_stay_on_steps_and_archive_recovery_makes_one_forward_pass() -> Result<()> {
    let mut doc = fixture();
    let start = Tick(1718971200);
    let step = 11;
    doc["environment"]["forcing"] = serde_json::json!([{
        "start":start,"end":start.0+1001*step,"rain_m":0., "direct_normal_ppfd":0.,
        "diffuse_horizontal_ppfd":0., "wind_east_m_s":0., "wind_north_m_s":0.
    }]);
    doc["step_seconds"] = step.into();
    doc["events"] = serde_json::json!([]);
    let mut r = run(&doc)?;
    let end = r.garden().end_exclusive();
    let cursor = Tick(start.0 + 625 * step);
    let expected = r.seek(cursor)?.hash()?;
    let closing = r.seek(end)?.hash()?;
    let mut polls = 0;
    assert_eq!(
        r.seek_interruptible(cursor, || {
            polls += 1;
            polls > 127
        })?
        .hash()?,
        expected
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("short.json");
    r.save(&path)?;
    let mut polls = 0;
    // 1001 solver steps plus entry, validation and segment cancellation checks.
    // A second integration from the preceding checkpoint exceeds this allowance.
    let mut restored = Run::load_interruptible(&path, || {
        polls += 1;
        polls > 1015
    })?;
    assert_eq!(restored.state().hash()?, expected);
    assert_eq!(restored.seek(end)?.hash()?, closing);
    Ok(())
}

#[test]
fn soil_windows_preserve_row_order_layer_units_and_snapshot_boundary() -> Result<()> {
    let mut run = Run::from_json(include_bytes!("../../../data/layered-resolution.json"))?;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    let closing = run.soil_water_snapshot();
    let grid = closing.grid();
    assert_eq!([grid.columns, grid.rows], [2, 2]);
    let area = grid.width_m.0.powi(2);
    let expected: Vec<_> = run.state().soil_m3.iter().map(|v| v / area).collect();
    // Retain a closing observation across both an independent branch and a rewind.
    let origin = run.garden().start();
    let mut branch = run.fork(origin)?;
    run.seek(origin)?;
    assert_ne!(run.state().soil_m3, branch.seek(end)?.soil_m3);
    for layer in [0, 1] {
        let start = layer as usize * 4;
        let values = &expected[start..start + 4];
        assert_eq!(
            closing.depths_m(layer, [1, 0], [1, 2])?.collect::<Vec<_>>(),
            [values[1], values[3]]
        );
        assert_eq!(
            closing.depths_m(layer, [0, 1], [2, 1])?.collect::<Vec<_>>(),
            values[2..]
        );
        assert_eq!(
            closing.maximum_depth_m(layer)?,
            values.iter().copied().fold(0., f64::max)
        );
    }
    assert!(closing.depths_m(2, [0, 0], [1, 1]).is_err());
    for (first, size) in [
        ([0, 0], [0, 1]),
        ([0, 2], [1, 1]),
        ([1, 0], [2, 1]),
        ([u32::MAX, 1], [2, 1]),
        ([0, 0], [1, u32::MAX]),
    ] {
        assert!(closing.depths_m(0, first, size).is_err());
    }
    Ok(())
}

#[test]
fn single_bucket_rain_routes_excess_from_each_cell_to_drainage() -> Result<()> {
    let mut doc = fixture();
    doc["plants"] = serde_json::json!([]);
    doc["events"] = serde_json::json!([]);
    let env = &mut doc["environment"];
    env["grid"] = serde_json::json!({"columns":3,"rows":1,"width_m":2});
    env["capacity_m"] = serde_json::json!([0.125, 0.25, 0.5]);
    env["initial_water_m"] = serde_json::json!([0.125, 0.1875, 0.0]);
    let mut storm = env["forcing"][0].clone();
    let end = Tick(storm["start"].as_i64().unwrap() + 900);
    storm["end"] = serde_json::json!(end.0);
    storm["rain_m"] = serde_json::json!(0.125);
    env["forcing"] = serde_json::json!([storm]);
    let mut model = run(&doc)?;
    let result = model.seek(end)?;
    assert_eq!(result.soil_m3, [0.5, 1.0, 0.5]);
    assert_eq!(result.budget.rain_m3, 1.5);
    assert_eq!(result.budget.drainage_m3, 0.75);
    assert_eq!(result.budget.water_residual_m3, 0.0);
    Ok(())
}
