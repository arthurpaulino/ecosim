use ecosim::{
    Error, Result, Tick, checksum,
    living::{Action, DEMO, Event, Run},
};
use serde_json::{Value, value::RawValue};
use std::{fs, path::Path};

fn extract(path: &Path, part: &str) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    Run::extract_archive_part(path, part, &mut output)?;
    Ok(output)
}

// Simulate a valid archive written by a different build. Retain the original
// byte representation of its stored observation and its digest.
fn write_record(path: &Path, record: &str) -> Result<()> {
    fs::write(
        path,
        format!("[{record},\"{}\"]", checksum(record.as_bytes())),
    )?;
    Ok(())
}

#[test]
fn inspection_recovers_the_actual_branch_cursor_source_and_events() -> Result<()> {
    let mut baseline = Run::from_json(DEMO)?;
    let start = baseline.state().at;
    let step = baseline.step_seconds();
    baseline.seek(Tick(start.0 + step))?;
    let mut branch = baseline.fork(baseline.state().at)?;
    branch.schedule(Event {
        at: Tick(start.0 + 2 * step),
        sequence: branch.next_sequence()?,
        action: Action::Irrigate {
            cell: ecosim::CellId(0),
            volume_m3: 0.03,
        },
    })?;
    let end = branch.garden().end_exclusive();
    let closing = branch.seek(end)?.hash()?;
    let cursor = Tick(start.0 + 3 * step);
    let expected = serde_json::to_vec(branch.seek(cursor)?)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("branch.json");
    branch.save(&path)?;
    let info = Run::archive_info(&path)?;
    assert_eq!(info["format_version"], 1);
    assert_eq!(info["observation"], "embedded");
    assert_eq!(info["record_checksum_verified"], true);
    assert_eq!(info["replayed"], false);
    assert_eq!(info["same_engine_source"], true);
    assert_eq!(info["cursor_utc_s"], cursor.0);
    assert_eq!(info["tip_utc_s"], end.0);
    assert_eq!(info["parent"][1], baseline.manifest_hash()?);
    assert_eq!(
        info["replay_environment_differences"],
        serde_json::json!([])
    );
    assert_eq!(
        info["provenance"]["component_sha256"],
        serde_json::to_value(branch.component_hashes())?
    );
    assert_eq!(extract(&path, "scenario")?, DEMO);
    assert_eq!(
        extract(&path, "events")?,
        serde_json::to_vec(branch.events())?
    );
    assert_eq!(extract(&path, "state")?, expected);
    assert_eq!(info["state_sha256"], checksum(&expected));
    let mut restored = Run::load(&path)?;
    assert_eq!(restored.state().at, cursor);
    assert_eq!(restored.seek(end)?.hash()?, closing);
    Ok(())
}

#[test]
fn verified_observation_is_readable_without_historical_model_or_event_decoder() -> Result<()> {
    let run = Run::from_json(DEMO)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("foreign.json");
    run.save(&path)?;
    let source = fs::read(&path)?;
    let (body, _): (&RawValue, String) = serde_json::from_slice(&source)?;
    let other = body
        .get()
        .replace(env!("ECOSIM_TARGET"), "another-research-platform")
        .replace("\"kind\":\"irrigate\"", "\"kind\":\"retired-intervention\"");
    assert!(other.contains("retired-intervention"));
    write_record(&path, &other)?;
    let info = Run::archive_info(&path)?;
    assert!(
        info["replay_environment_differences"]
            .as_array()
            .unwrap()
            .contains(&Value::from("target"))
    );
    assert_eq!(extract(&path, "state")?, serde_json::to_vec(run.state())?);
    assert!(String::from_utf8_lossy(&extract(&path, "events")?).contains("retired-intervention"));
    let destination = dir.path().join("unsupported.json");
    assert!(Run::reassess_archive(&path, Some(&destination), || false).is_err());
    assert!(!destination.exists());
    assert!(matches!(
        Run::load(&path),
        Err(Error::IncompatibleReplay(_))
    ));
    // Tampering with the inner digest fails even if the outer record is rehashed.
    let bad = other.replace(&run.state().hash()?, "incorrect-observation-digest");
    write_record(&path, &bad)?;
    let mut leaked = Vec::new();
    assert!(matches!(
        Run::extract_archive_part(&path, "state", &mut leaked),
        Err(Error::Corrupt)
    ));
    assert!(leaked.is_empty());
    Ok(())
}

#[test]
fn related_archives_share_only_the_common_published_history() -> Result<()> {
    let mut source = Run::from_json(DEMO)?;
    let start = source.state().at;
    let shared = Tick(start.0 + 86400);
    let changed = Tick(shared.0 + source.step_seconds());
    let end = source.garden().end_exclusive();
    let water = |sequence, amount| Event {
        at: changed,
        sequence,
        action: Action::Irrigate {
            cell: ecosim::CellId(0),
            volume_m3: amount,
        },
    };
    let mut sibling = source.fork(start)?;
    source.schedule_many(vec![water(100, 0.01), water(101, 0.02)])?;
    sibling.schedule_many(vec![water(100, 0.01), water(101, 0.04)])?;
    source.seek(shared)?;
    let shared_state = source.snapshot();
    let original = source.seek(end)?.hash()?;
    let expected = sibling.seek(end)?.hash()?;
    assert_ne!(original, expected);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("sibling.json");
    // A saved observation can precede the first difference, with a published tip after it.
    for cursor in [shared, end] {
        sibling.seek(cursor)?;
        sibling.save(&file)?;
        let mut loaded = source.load_related(&file, || false)?;
        assert_eq!(loaded.state().hash()?, sibling.state().hash()?);
        assert_eq!(loaded.manifest_hash()?, sibling.manifest_hash()?);
        assert_eq!(loaded.carbon_history(), sibling.carbon_history());
        assert_eq!(loaded.fork(end)?.state().hash()?, expected);
        loaded.seek(shared)?;
        assert!(std::sync::Arc::ptr_eq(&shared_state, &loaded.snapshot()));
        assert_eq!(loaded.seek(end)?.hash()?, expected);
        assert_eq!(source.state().hash()?, original);
    }
    let mut pretty_source = DEMO.to_vec();
    pretty_source.push(b'\n');
    let foreign = Run::from_json(&pretty_source)?;
    assert!(matches!(
        foreign.load_related(&file, || false),
        Err(Error::Invalid(_))
    ));
    let mut calls = 0;
    assert!(matches!(
        source.load_related(&file, || {
            calls += 1;
            calls == 3
        }),
        Err(Error::Cancelled)
    ));
    assert_eq!(source.state().hash()?, original);
    Ok(())
}

#[test]
fn fully_shared_cursor_still_verifies_the_archived_observation() -> Result<()> {
    let mut run = Run::from_json(DEMO)?;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wrong.json");
    run.save(&path)?;
    let bytes = fs::read(&path)?;
    let (raw, _): (&RawValue, String) = serde_json::from_slice(&bytes)?;
    let mut record: Value = serde_json::from_str(raw.get())?;
    // A syntactically consistent record with a different observation at the same UTC.
    let replacement = format!("{{\"at\":{}}}", end.0);
    record["observation"] = serde_json::from_str(&replacement)?;
    record["provenance"]["observation_bytes"] = replacement.len().into();
    record["state_hash"] = checksum(replacement.as_bytes()).into();
    write_record(&path, &serde_json::to_string(&record)?)?;
    assert!(matches!(
        run.load_related(&path, || false),
        Err(Error::ReplayMismatch { .. })
    ));
    Ok(())
}

#[test]
fn appended_or_removed_future_event_rebuilds_the_archived_fork_point() -> Result<()> {
    let mut source = Run::from_json(DEMO)?;
    let start = source.garden().start();
    let step = source.step_seconds();
    let branch_at = Tick(start.0 + 23 * step);
    let end = source.garden().end_exclusive();
    let baseline_hash = source.seek(end)?.hash()?;
    let mut branch = source.fork(branch_at)?;
    let fork_hash = branch.state().hash()?;
    branch.schedule(Event {
        at: Tick(end.0 - step),
        sequence: branch.next_sequence()?,
        action: Action::Irrigate {
            cell: ecosim::CellId(0),
            volume_m3: 0.02,
        },
    })?;
    let closing = branch.seek(end)?.hash()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("branch.json");
    branch.save(&file)?;
    let mut restored = source.load_related(&file, || false)?;
    assert_eq!(restored.state().hash()?, closing);
    restored.seek(start)?;
    let mut polls = 0;
    assert_eq!(
        restored
            .seek_interruptible(branch_at, || {
                polls += 1;
                polls > 1
            })?
            .hash()?,
        fork_hash
    );
    source.save(&file)?;
    assert_ne!(baseline_hash, closing);
    assert_eq!(
        branch.load_related(&file, || false)?.state().hash()?,
        baseline_hash
    );
    Ok(())
}

#[test]
fn reassessment_preserves_branch_revisions_and_compares_at_rewound_cursor() -> Result<()> {
    use ecosim::living::{PlanChange, ScheduleRevision};
    let mut base = Run::from_json(include_bytes!("../../../data/layered.json"))?;
    let start = base.garden().start();
    let step = base.step_seconds();
    let end = base.garden().end_exclusive();
    let original = &base.events()[0];
    let revision = ScheduleRevision::Cancel {
        sequence: original.sequence,
        scheduled_at: original.at,
    };
    let mut branch = base.fork(start)?;
    branch.apply_plan_interruptible(PlanChange::Revise(vec![revision]), || false)?;
    let cursor = Tick(start.0 + step);
    branch.schedule(Event {
        at: cursor,
        sequence: branch.next_sequence()?,
        action: Action::Irrigate {
            cell: ecosim::CellId(0),
            volume_m3: 0.017,
        },
    })?;
    let tip_hash = branch.seek(end)?.hash()?;
    assert_ne!(base.seek(end)?.hash()?, tip_hash);
    let cursor_hash = branch.seek(cursor)?.hash()?;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("branch.archive");
    let destination = dir.path().join("fresh.json");
    branch.save(&source)?;
    let before = fs::read(&source)?;
    let (raw, _): (&RawValue, String) = serde_json::from_slice(&before)?;
    // Same process equations under a deliberately different recorded target.
    let other = raw.get().replace(
        &format!("\"target\":\"{}\"", env!("ECOSIM_TARGET")),
        "\"target\":\"foreign-target\"",
    );
    write_record(&source, &other)?;
    let historical = fs::read(&source)?;
    assert!(matches!(
        Run::load(&source),
        Err(Error::IncompatibleReplay(_))
    ));
    let report = Run::reassess_archive(&source, Some(&destination), || false)?;
    assert_eq!(report["state_matches_at_cursor"], true);
    assert_eq!(report["current"]["cursor_state_sha256"], cursor_hash);
    assert_eq!(report["current"]["tip_state_sha256"], tip_hash);
    assert_eq!(
        report["changed_build_settings"],
        serde_json::json!(["target"])
    );
    assert_eq!(report["changed_components"], serde_json::json!([]));
    assert_eq!(
        report["cursor_budgets"]["irrigation_m3"]["current_minus_recorded"],
        0.
    );
    assert_eq!(fs::read(&source)?, historical);
    let bytes = fs::read(&destination)?;
    assert_eq!(checksum(&bytes), report["current"]["scenario_sha256"]);
    let exported: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        exported["source_archive_payload_sha256"],
        checksum(other.as_bytes())
    );
    assert_eq!(exported["events"], serde_json::to_value(branch.events())?);
    let mut fresh = Run::from_json(&bytes)?;
    assert_eq!(fresh.seek(cursor)?.hash()?, cursor_hash);
    assert_eq!(fresh.seek(end)?.hash()?, tip_hash);
    assert!(Run::reassess_archive(&source, Some(&destination), || false).is_err());
    assert_eq!(fs::read(&destination)?, bytes);
    assert!(Run::reassess_archive(&source, Some(&source), || false).is_err());
    assert_eq!(fs::read(&source)?, historical);
    let interrupted = dir.path().join("interrupted.json");
    let mut calls = 0;
    assert!(matches!(
        Run::reassess_archive(&source, Some(&interrupted), || {
            calls += 1;
            calls == 3
        }),
        Err(Error::Cancelled)
    ));
    assert!(!interrupted.exists());
    Ok(())
}

#[test]
fn reassessment_reports_different_recorded_budgets_and_rejects_corruption() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.json");
    let mut current = Run::from_json(DEMO)?;
    current.seek(current.garden().end_exclusive())?;
    current.save(&source)?;
    let bytes = fs::read(&source)?;
    let (raw, _): (&RawValue, String) = serde_json::from_slice(&bytes)?;
    let mut record: Value = serde_json::from_str(raw.get())?;
    let observed = serde_json::json!({"at":current.state().at,"other_field":21,"budget":{"irrigation_m3":0.5}});
    let saved = serde_json::to_vec(&observed)?;
    record["state_hash"] = checksum(&saved).into();
    record["provenance"]["observation_bytes"] = saved.len().into();
    record["observation"] = observed;
    write_record(&source, &serde_json::to_string(&record)?)?;
    let report = Run::reassess_archive(&source, None, || false)?;
    assert_eq!(report["state_matches_at_cursor"], false);
    assert_eq!(
        report["cursor_budgets"]["irrigation_m3"]["current_minus_recorded"],
        current.state().budget.irrigation_m3 - 0.5
    );
    assert!(report["cursor_budgets"]["transpiration_m3"]["current_minus_recorded"].is_null());
    record["observation"]["other_field"] = 22.into();
    write_record(&source, &serde_json::to_string(&record)?)?;
    let dest = dir.path().join("bad.json");
    assert!(matches!(
        Run::reassess_archive(&source, Some(&dest), || false),
        Err(Error::Corrupt)
    ));
    assert!(!dest.exists());
    Ok(())
}
