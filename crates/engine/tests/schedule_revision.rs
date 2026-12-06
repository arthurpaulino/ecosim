use ecosim::{
    Error, Result, Tick,
    living::{Event, PlanChange, Run, ScheduleRevision},
};
use serde_json::json;

const BASE: &[u8] = include_bytes!("../../../data/layered.json");

fn change(run: &mut Run, revisions: Vec<ScheduleRevision>) -> Result<()> {
    run.apply_plan_interruptible(PlanChange::Revise(revisions), || false)
}

#[test]
fn moved_watering_preserves_prefix_identity_timing_and_archive() -> Result<()> {
    let mut base = Run::from_json(BASE)?;
    let original = base.schedule_snapshot();
    let start = base.garden().start();
    let from = original[0].at;
    let end = base.garden().end_exclusive();
    let before = base.seek(Tick(from.0 - base.step_seconds()))?.hash()?;
    let closing = base.seek(end)?.hash()?;
    let mut moved = base.fork(Tick(from.0 - base.step_seconds()))?;
    change(
        &mut moved,
        vec![ScheduleRevision::Move {
            sequence: 1,
            scheduled_at: from,
            to: end,
        }],
    )?;
    assert_eq!(moved.state().hash()?, before);
    assert_eq!(original[0].at, from);
    assert_eq!(moved.events()[0].sequence, original[0].sequence);
    assert_eq!(
        serde_json::to_value(&moved.events()[0].action)?,
        serde_json::to_value(&original[0].action)?
    );
    assert_eq!(moved.seek(from)?.budget.irrigation_m3, 0.);
    assert_eq!(moved.seek(end)?.budget.irrigation_m3, 0.04);
    assert_ne!(moved.state().hash()?, closing);
    let path = tempfile::tempdir()?;
    let archive = path.path().join("moved.json");
    moved.save(&archive)?;
    let mut replay = Run::load(&archive)?;
    assert_eq!(replay.manifest_hash()?, moved.manifest_hash()?);
    assert_eq!(replay.state().hash()?, moved.state().hash()?);
    let mut cancel = replay.fork(from)?;
    change(
        &mut cancel,
        vec![ScheduleRevision::Cancel {
            sequence: 1,
            scheduled_at: end,
        }],
    )?;
    assert!(cancel.events().is_empty());
    assert_eq!(cancel.seek(end)?.budget.irrigation_m3, 0.);
    assert_eq!(replay.seek(start)?.hash()?, base.seek(start)?.hash()?);
    assert_eq!(base.seek(end)?.hash()?, closing);
    Ok(())
}

#[test]
fn revisions_validate_dependencies_atomically_and_reject_stale_or_published_dates() -> Result<()> {
    let mut r = Run::from_json(BASE)?;
    let start = r.garden().start();
    let sown = Tick(1718972100);
    let collected = Tick(1718973900);
    let end = r.garden().end_exclusive();
    r.schedule_many(serde_json::from_slice::<Vec<Event>>(include_bytes!(
        "../../../data/sowing.json"
    ))?)?;
    let original = r.schedule_snapshot();
    let manifest = r.manifest_hash()?;
    let cancel = ScheduleRevision::Cancel {
        sequence: 10,
        scheduled_at: sown,
    };
    let later = ScheduleRevision::Move {
        sequence: 10,
        scheduled_at: sown,
        to: end,
    };
    for revisions in [
        vec![cancel],
        vec![later],
        vec![cancel, cancel],
        vec![ScheduleRevision::Cancel {
            sequence: 99,
            scheduled_at: sown,
        }],
        vec![ScheduleRevision::Cancel {
            sequence: 10,
            scheduled_at: collected,
        }],
        vec![ScheduleRevision::Move {
            sequence: 10,
            scheduled_at: sown,
            to: start,
        }],
        vec![ScheduleRevision::Move {
            sequence: 10,
            scheduled_at: sown,
            to: Tick(sown.0 + 1),
        }],
    ] {
        assert!(change(&mut r, revisions).is_err());
        assert_eq!(r.manifest_hash()?, manifest);
        assert!(std::sync::Arc::ptr_eq(&original, &r.schedule_snapshot()));
    }
    let both = vec![
        later,
        ScheduleRevision::Move {
            sequence: 11,
            scheduled_at: collected,
            to: end,
        },
    ];
    let mut calls = 0;
    assert!(matches!(
        r.apply_plan_interruptible(PlanChange::Revise(both.clone()), || {
            calls += 1;
            calls >= 3
        }),
        Err(Error::Cancelled)
    ));
    assert_eq!(r.manifest_hash()?, manifest);
    change(&mut r, both)?;
    assert_eq!(r.seek(end)?.seed_lots[&42].count, 17);
    assert!(
        change(
            &mut r,
            vec![ScheduleRevision::Cancel {
                sequence: 11,
                scheduled_at: end
            }]
        )
        .is_err()
    );
    r.seek(start)?;
    assert!(
        change(
            &mut r,
            vec![ScheduleRevision::Cancel {
                sequence: 11,
                scheduled_at: end
            }]
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn a_revision_cannot_orphan_the_donor_of_a_flower_cohort() -> Result<()> {
    let mut s: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../data/flower-exposure.json"))?;
    let donor = s["plants"].as_array_mut().unwrap().pop().unwrap();
    let t = Tick(
        s["environment"]["forcing"][0]["start"].as_i64().unwrap()
            + s["step_seconds"].as_i64().unwrap(),
    );
    s["events"] = json!([{"at":t,"sequence":27,"action":{"kind":"transplant","specimen":donor}}]);
    let mut run = Run::from_json(&serde_json::to_vec(&s)?)?;
    assert!(
        change(
            &mut run,
            vec![ScheduleRevision::Cancel {
                sequence: 27,
                scheduled_at: t
            }]
        )
        .is_err()
    );
    assert_eq!(run.events().len(), 1);
    Ok(())
}
