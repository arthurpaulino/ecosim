//! Scrub a completed history. Time only seeks, and verify their results
//! against observations collected during an independent chronological pass.
use ecosim::{Result, Tick, living::Run};
use std::{path::PathBuf, time::Instant};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).filter(|arg| arg != "--bench");
    let path = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err(ecosim::Error::Invalid(
            "timeline_seek accepts one scenario path",
        ));
    }
    let (path, input) = match path {
        Some(path) => {
            let input = std::fs::read(&path)?;
            (path, input)
        }
        None => (
            PathBuf::from("data/seasonal.json"),
            include_bytes!("../../../data/seasonal.json").to_vec(),
        ),
    };
    let mut reference = Run::from_json(&input)?;
    let start = reference.garden().start();
    let end = reference.garden().end_exclusive();
    let step = reference.step_seconds();
    let steps = (end.0 - start.0) / step;
    let times = [1, 2, 3].map(|q| Tick(start.0 + (steps * q / 4) * step));
    let mut expected = Vec::new();
    for at in times {
        expected.push(reference.seek(at)?.hash()?);
    }
    let expected_closing = reference.seek(end)?.hash()?;
    drop(reference);
    let mut run = Run::from_json(&input)?;
    let closing = run.seek(end)?.hash()?;
    assert_eq!(closing, expected_closing);
    let mut durations = Vec::new();
    for repeat in 0..8 {
        run.seek(end)?;
        let mut elapsed = std::time::Duration::ZERO;
        for i in (0..times.len()).rev() {
            let clock = Instant::now();
            let observed = run.seek(times[i])?;
            elapsed += clock.elapsed();
            assert_eq!(observed.hash()?, expected[i]);
        }
        if repeat > 0 {
            durations.push(elapsed.as_secs_f64() * 1000.);
        }
    }
    durations.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "scenario":path,"scenario_sha256":run.input_hash(),
            "integration_steps":steps,"closing_state_sha256":closing,
            "seek_utc_s":times.iter().rev().collect::<Vec<_>>(),
            "state_sha256":expected.iter().rev().collect::<Vec<_>>(),
            "three_seeks_ms":{"min":durations[0],"median":durations[3],"max":durations[6]},
            "warmup":1,"repetitions":durations.len()
        }))?
    );
    Ok(())
}
