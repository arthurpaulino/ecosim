use super::*;
use std::io::{Seek, Write};

#[test]
fn paged_water_restores_both_grids_across_forks_and_recovers_damaged_files() -> Result<()> {
    let mut input: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../../../data/physical-roots.json"))?;
    input["physical_soil"]["landscape_grid"] =
        serde_json::json!({"columns":128,"rows":128,"width_m":10./128.});
    let start = input["environment"]["forcing"][0]["start"]
        .as_i64()
        .unwrap();
    let step = input["step_seconds"].as_i64().unwrap();
    let at = |i| Tick(start + i * step);
    input["environment"]["forcing"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    input["environment"]["forcing"][0]["end"] = at(16).0.into();
    input["events"][0]["at"] = at(9).0.into();
    input["events"][1]["at"] = at(12).0.into();

    let mut run = Run::from_json(&serde_json::to_vec(&input)?)?;
    let middle = run.seek(at(8))?.hash()?;
    let after_water = run.seek(at(9))?.hash()?;
    let end = run.seek(at(16))?.hash()?;
    let Some(Checkpoint::Paged(cache)) = run.checkpoints.get(&at(8).0) else {
        panic!("both soil grids should have been paged");
    };
    {
        let cached = cache.lock().unwrap();
        assert!(
            cached.remainder.soil_m3.is_empty() && cached.remainder.physical_water_m3.is_none()
        );
        assert!(cached.live.upgrade().is_none());
    }
    assert_ne!(
        run.state().physical_water_m3.as_ref().unwrap().len(),
        run.state().soil_m3.len()
    );

    std::thread::scope(|scope| {
        let first = scope.spawn(|| run.fork(at(8)).unwrap().state().hash().unwrap());
        let second = scope.spawn(|| {
            run.fork(at(8))
                .unwrap()
                .seek(at(9))
                .unwrap()
                .hash()
                .unwrap()
        });
        assert_eq!(first.join().unwrap(), middle);
        assert_eq!(second.join().unwrap(), after_water);
    });

    let mut child = run.fork(at(8))?;
    let held = child.snapshot();
    assert!(Arc::ptr_eq(&held, &run.fork(at(8))?.snapshot()));
    assert_eq!(child.seek(at(16))?.hash()?, end);
    assert_eq!(held.hash()?, middle);
    // Replaying a saved branch in a new run rebuilds its disposable cache.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("branch.json");
    child.save(&path)?;
    assert_eq!(Run::load(&path)?.seek(at(9))?.hash()?, after_water);
    drop(child);
    drop(held);
    // Change a used byte in one checkpoint and truncate its predecessor.
    {
        let mut cached = cache.lock().unwrap();
        let file = &mut cached.water.bytes;
        file.rewind()?;
        file.write_all(&[0xff; 8])?;
    }
    let Some(Checkpoint::Paged(previous)) = run.checkpoints.get(&at(6).0) else {
        panic!("missing preceding water checkpoint");
    };
    previous.lock().unwrap().water.bytes.set_len(1)?;
    assert!(cache.lock().unwrap().restore().is_none());
    assert!(previous.lock().unwrap().restore().is_none());
    assert_eq!(run.seek(at(8))?.hash()?, middle);
    assert_eq!(run.seek(at(9))?.hash()?, after_water);
    assert_eq!(run.seek(at(16))?.hash()?, end);
    Ok(())
}

#[test]
fn water_blocks_preserve_bits_and_spill_only_when_encoded_payload_exceeds_the_limit() -> Result<()>
{
    let long = WATER_BYTES_PER_SLOT / size_of::<f64>() + 3;
    let uniform = vec![-0.; long];
    let mut stored = StoredWater::write(&uniform, None)?;
    assert!(!stored.bytes.is_rolled());
    let (decoded, physical) = stored.read()?;
    assert_eq!(decoded.len(), long);
    assert!(decoded.iter().all(|v| v.to_bits() == (-0.0f64).to_bits()));
    assert!(physical.is_none());

    let mut varied: Vec<_> = (0..long).map(|i| i as f64).collect();
    varied[1] = -0.0;
    let mut stored = StoredWater::write(&uniform, Some(&varied))?;
    assert!(stored.bytes.is_rolled());
    let (first, second) = stored.read()?;
    assert_eq!(first.len(), long);
    assert!(first.iter().all(|v| v.to_bits() == (-0.0f64).to_bits()));
    let second = second.unwrap();
    assert_eq!(varied.len(), second.len());
    assert!(
        varied
            .iter()
            .zip(second)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    Ok(())
}
