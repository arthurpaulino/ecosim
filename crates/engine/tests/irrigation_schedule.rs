use ecosim::{
    CellId, Result, Tick,
    living::{Action, Event, IrrigationSchedule, IrrigationTarget, Run},
};
use std::fs;

const SCENE: &[u8] = include_bytes!("../../../data/physical-roots.json");

fn prescription(at: Tick) -> IrrigationSchedule {
    IrrigationSchedule {
        first_at: at,
        applications: 3,
        interval_seconds: Some(1800),
        volume_m3: 0.012,
        target: IrrigationTarget::Area { area: 1 },
    }
}

#[test]
fn repeated_area_applications_match_explicit_events_after_rewind_and_reload() -> Result<()> {
    let mut parent = Run::from_json(SCENE)?;
    let start = parent.garden().start();
    let end = parent.garden().end_exclusive();
    let baseline = parent.seek(end)?.hash()?;
    let mut branch = parent.fork(start)?;
    let mut explicit = parent.fork(start)?;
    let at = Tick(start.0 + branch.step_seconds());
    let first_sequence = branch.next_sequence()?;
    let mut events = Vec::new();
    for i in 0..3 {
        events.push(Event {
            at: Tick(at.0 + i64::from(i) * 1800),
            sequence: first_sequence + i,
            action: Action::IrrigateArea {
                area: 1,
                volume_m3: 0.012,
            },
        });
    }
    explicit.schedule_many(events)?;
    branch.schedule_many(branch.irrigation_events(&prescription(at))?)?;
    assert_eq!(branch.manifest_hash()?, explicit.manifest_hash()?);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("managed.json");
    for (time, applied) in [
        (at.0, 1),
        (at.0 + 900, 1),
        (at.0 + 1800, 2),
        (at.0 + 3600, 3),
    ] {
        let state = branch.seek(Tick(time))?;
        assert_eq!(state.budget.irrigation_m3, f64::from(applied) * 0.012);
        assert!(state.budget.water_residual_m3.abs() < 1e-12);
        assert_eq!(state.hash()?, explicit.seek(Tick(time))?.hash()?);
    }
    let closing = branch.seek(end)?.hash()?;
    branch.seek(at)?;
    branch.save(&path)?;
    let mut restored = Run::load(&path)?;
    assert_eq!(restored.seek(end)?.hash()?, closing);
    assert_eq!(parent.state().hash()?, baseline);
    assert_ne!(closing, baseline);
    Ok(())
}

#[test]
fn invalid_schedules_leave_the_branch_and_event_numbers_available() -> Result<()> {
    let mut run = Run::from_json(SCENE)?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    let sequence = run.next_sequence()?;
    let manifest = run.manifest_hash()?;
    for (n, stride) in [
        (0, None),
        (16384, Some(900)),
        (2, None),
        (2, Some(-900)),
        (2, Some(901)),
        (2, Some(i64::MAX - 7)),
    ] {
        let schedule = IrrigationSchedule {
            applications: n,
            interval_seconds: stride,
            ..prescription(at)
        };
        assert!(run.irrigation_events(&schedule).is_err());
    }
    for time in [
        Tick(at.0 - 900),
        Tick(at.0 + 1),
        run.garden().end_exclusive(),
    ] {
        assert!(run.irrigation_events(&prescription(time)).is_err());
    }
    for target in [
        IrrigationTarget::Point {
            east_m: 10.,
            north_m: 0.,
        },
        IrrigationTarget::Area { area: 99 },
    ] {
        assert!(
            run.irrigation_events(&IrrigationSchedule {
                target,
                ..prescription(at)
            })
            .is_err()
        );
    }
    let only = IrrigationSchedule {
        applications: 1,
        interval_seconds: None,
        target: IrrigationTarget::Point {
            east_m: 2.,
            north_m: 2.,
        },
        ..prescription(at)
    };
    assert_eq!(manifest, run.manifest_hash()?);
    let events = run.irrigation_events(&only)?;
    assert!(matches!(
        events[0].action,
        Action::Irrigate {
            cell: CellId(6),
            ..
        }
    ));
    assert_eq!(events[0].sequence, sequence);
    run.schedule(Event {
        sequence: u32::MAX - 1,
        at,
        action: Action::Irrigate {
            cell: CellId(0),
            volume_m3: 0.01,
        },
    })?;
    assert!(run.irrigation_events(&prescription(at)).is_err());
    assert_eq!(run.irrigation_events(&only)?[0].sequence, u32::MAX);
    Ok(())
}

#[test]
fn file_plan_rejects_misspelled_fields_and_keeps_explicit_lists_readable() -> Result<()> {
    let run = Run::from_json(SCENE)?;
    let first = run.garden().start().0 + run.step_seconds();
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("plan.json");
    let mut doc = serde_json::json!({"protocol":"irrigation-schedule","first_at":first,"applications":1,"target":{"kind":"area","area":1},"volume_m3":0.002});
    fs::write(&file, serde_json::to_vec(&doc)?)?;
    let expected = serde_json::to_vec(&run.read_plan(&file)?)?;
    doc["volume_ml"] = 1.into();
    fs::write(&file, serde_json::to_vec(&doc)?)?;
    assert!(run.read_plan(&file).is_err());
    fs::write(&file, &expected)?;
    assert_eq!(serde_json::to_vec(&run.read_plan(&file)?)?, expected);
    Ok(())
}
