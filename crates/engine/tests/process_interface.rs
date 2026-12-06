use ecosim::{
    Error, Result, Tick, checksum,
    living::{
        ConservedQuantity, Process, ProcessClock, ProcessContext, ProcessFactory, ProcessRegistry,
        Run, State, StateField,
    },
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// Third-party process defined completely outside `living.rs`.
struct PeriodicReserveAudit {
    interval_seconds: i64,
}

impl Process for PeriodicReserveAudit {
    fn id(&self) -> &'static str {
        "custom-reserve-audit"
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::Interval {
            seconds: self.interval_seconds,
        }
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::ProcessState]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Water]
    }

    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(self.id(), checksum(b"custom-reserve-audit/impl"))])
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        let prev_ticks = state
            .process_states
            .get(self.id())
            .and_then(|v| v["ticks"].as_u64())
            .unwrap_or(0);
        let reserve_total: f64 = state.plants.iter().map(|p| p.reserve_mol_c).sum();
        state.process_states.insert(
            self.id().into(),
            json!({
                "ticks": prev_ticks + 1,
                "last_sample_utc_s": ctx.window().sample_at.0,
                "elapsed_seconds": ctx.window().elapsed_seconds,
                "reserve_mol_c": reserve_total,
            }),
        );
        Ok(())
    }
}

/// Deliberately buggy process that leaks carbon despite declaring carbon conservation.
struct LeakyCarbonProcess;

impl Process for LeakyCarbonProcess {
    fn id(&self) -> &'static str {
        "leaky-carbon-test"
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon]
    }

    fn step(&self, _ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        if let Some(p) = state.plants.first_mut() {
            p.reserve_mol_c += 1.0;
        }
        Ok(())
    }
}

#[test]
fn external_process_attaches_without_editing_living_rs_and_replays_deterministically() -> Result<()>
{
    let base = Run::from_json(ecosim::living::DEMO)?;
    let base_manifest = base.manifest_hash()?;
    let step = base.step_seconds();
    let start = base.garden().start();

    let process = Arc::new(PeriodicReserveAudit {
        interval_seconds: step * 2,
    });
    let mut run = base.with_process(process.clone())?;

    // Duplicate registration is rejected.
    assert!(run.clone().with_process(process).is_err());

    // Component hash and manifest reflect the attached process.
    assert!(run.component_hashes().contains_key("custom-reserve-audit"));
    assert_ne!(run.manifest_hash()?, base_manifest);

    // After 1 step (900 s), the 1800 s interval clock has not fired yet.
    let s1 = run.seek(Tick(start.0 + step))?;
    assert!(!s1.process_states.contains_key("custom-reserve-audit"));

    // Registering a process after advancing is rejected.
    assert!(
        run.clone()
            .with_process(Arc::new(LeakyCarbonProcess))
            .is_err()
    );

    // After 2 steps (1800 s), clock fires once.
    let s2 = run.seek(Tick(start.0 + 2 * step))?;
    assert_eq!(s2.process_states["custom-reserve-audit"]["ticks"], 1);
    assert_eq!(
        s2.process_states["custom-reserve-audit"]["elapsed_seconds"],
        2 * step
    );

    // After 3 steps (2700 s), still 1 tick.
    let s3 = run.seek(Tick(start.0 + 3 * step))?;
    assert_eq!(s3.process_states["custom-reserve-audit"]["ticks"], 1);

    // After 4 steps (3600 s), clock fires a second time.
    let t4 = Tick(start.0 + 4 * step);
    let s4 = run.seek(t4)?;
    assert_eq!(s4.process_states["custom-reserve-audit"]["ticks"], 2);
    let hash4 = s4.hash()?;

    // Backward seek and fork reproduce the exact state hash.
    run.seek(start)?;
    assert_eq!(run.seek(t4)?.hash()?, hash4);
    let mut branch = run.fork(Tick(start.0 + 2 * step))?;
    assert_eq!(branch.seek(t4)?.hash()?, hash4);
    Ok(())
}

#[test]
fn process_violating_declared_conservation_is_rejected() -> Result<()> {
    let mut run =
        Run::from_json(ecosim::living::DEMO)?.with_process(Arc::new(LeakyCarbonProcess))?;
    let next = Tick(run.garden().start().0 + run.step_seconds());
    let err = run.seek(next).unwrap_err();
    assert!(matches!(
        err,
        Error::Invalid("process carbon conservation violated")
    ));
    Ok(())
}

/// Attempts to read weather without declaring `StateField::Weather`.
struct UndeclaredReadProcess;
impl Process for UndeclaredReadProcess {
    fn id(&self) -> &'static str {
        "undeclared-read-test"
    }
    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }
    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }
    fn declares_state(&self) -> &'static [StateField] {
        &[]
    }
    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[]
    }
    fn step(&self, ctx: &mut ProcessContext<'_>, _state: &mut State) -> Result<()> {
        let _ = ctx.interval_rain_m()?;
        Ok(())
    }
}

/// Mutates `state.plants` despite declaring only `StateField::ProcessState`.
struct UndeclaredWriteProcess;
impl Process for UndeclaredWriteProcess {
    fn id(&self) -> &'static str {
        "undeclared-write-test"
    }
    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }
    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }
    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::ProcessState]
    }
    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[]
    }
    fn step(&self, _ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        if let Some(p) = state.plants.first_mut() {
            p.reserve_mol_c += 0.01;
        }
        Ok(())
    }
}

/// Mutates another process's key inside `state.process_states`.
struct ForeignProcessStateWriter;
impl Process for ForeignProcessStateWriter {
    fn id(&self) -> &'static str {
        "foreign-writer-test"
    }
    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }
    fn reads(&self) -> &'static [StateField] {
        &[StateField::ProcessState]
    }
    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::ProcessState]
    }
    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[]
    }
    fn step(&self, _ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        state
            .process_states
            .insert("some-other-process".into(), json!({"tampered": true}));
        Ok(())
    }
}

/// Illegally declares a read-only environment field (`Weather`) as writable.
struct ReadOnlyWritableProcess;
impl Process for ReadOnlyWritableProcess {
    fn id(&self) -> &'static str {
        "readonly-writable-test"
    }
    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }
    fn reads(&self) -> &'static [StateField] {
        &[StateField::Weather]
    }
    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Weather]
    }
    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[]
    }
    fn step(&self, _ctx: &mut ProcessContext<'_>, _state: &mut State) -> Result<()> {
        Ok(())
    }
}

struct AuditFactory;
impl ProcessFactory for AuditFactory {
    fn id(&self) -> &'static str {
        "custom-reserve-audit"
    }
    fn build(&self, config: &Value) -> Result<Arc<dyn Process>> {
        let interval_seconds = config
            .get("interval_seconds")
            .and_then(Value::as_i64)
            .ok_or(Error::Invalid("missing interval_seconds"))?;
        Ok(Arc::new(PeriodicReserveAudit { interval_seconds }))
    }
}

#[test]
fn extension_interface_enforces_declared_reads_writes_and_isolation() -> Result<()> {
    // 1. Read-only domain declared writable is rejected at registration.
    let err = Run::from_json(ecosim::living::DEMO)?
        .with_process(Arc::new(ReadOnlyWritableProcess))
        .err()
        .expect("should reject read-only writable declaration");
    assert!(matches!(
        err,
        Error::Invalid("process cannot declare read-only state field as writable")
    ));

    // 2. Undeclared read fails at tick time.
    let mut read_run =
        Run::from_json(ecosim::living::DEMO)?.with_process(Arc::new(UndeclaredReadProcess))?;
    let next = Tick(read_run.garden().start().0 + read_run.step_seconds());
    assert!(matches!(
        read_run.seek(next).unwrap_err(),
        Error::Invalid("process read undeclared state field")
    ));

    // 3. Undeclared state mutation fails at tick time.
    let mut write_run =
        Run::from_json(ecosim::living::DEMO)?.with_process(Arc::new(UndeclaredWriteProcess))?;
    assert!(matches!(
        write_run.seek(next).unwrap_err(),
        Error::Invalid("process mutated undeclared state field")
    ));

    // 4. Mutating another process's key in process_states fails at tick time.
    let mut foreign_run =
        Run::from_json(ecosim::living::DEMO)?.with_process(Arc::new(ForeignProcessStateWriter))?;
    assert!(matches!(
        foreign_run.seek(next).unwrap_err(),
        Error::Invalid("process mutated foreign process state")
    ));
    Ok(())
}

#[test]
fn scenario_named_extension_loads_via_registry_and_replays_from_archive() -> Result<()> {
    let mut scenario: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    scenario["extensions"] = json!([
        {
            "id": "custom-reserve-audit",
            "config": { "interval_seconds": 1800 }
        }
    ]);
    let bytes = serde_json::to_vec(&scenario)?;

    // Without a registry, loading a scenario that names an extension fails cleanly.
    assert!(matches!(
        Run::from_json(&bytes).err(),
        Some(Error::Invalid(
            "scenario declares unregistered extension process"
        ))
    ));

    let mut registry = ProcessRegistry::new();
    registry.register(Arc::new(AuditFactory))?;
    assert_eq!(registry.ids(), vec!["custom-reserve-audit"]);

    let mut run = Run::from_json_with_registry(&bytes, &registry)?;
    let target = Tick(run.garden().start().0 + 3600);
    let state = run.seek(target)?;
    assert_eq!(state.process_states["custom-reserve-audit"]["ticks"], 2);
    let closing_hash = state.hash()?;

    let dir = tempfile::tempdir()?;
    let archive_path = dir.path().join("ext-run.archive");
    run.save(&archive_path)?;

    // Loading archive without registry fails; with registry reproduces byte-identical closing hash.
    assert!(Run::load(&archive_path).is_err());
    let restored = Run::load_with_registry(&archive_path, &registry)?;
    assert_eq!(restored.state().hash()?, closing_hash);
    assert_eq!(
        restored.state().process_states["custom-reserve-audit"]["ticks"],
        2
    );
    Ok(())
}

#[test]
fn all_builtin_ecological_processes_pass_strict_write_guards_and_phase_order() -> Result<()> {
    for bytes in [
        include_bytes!("../../../data/living.json").as_slice(),
        include_bytes!("../../../data/flight-meadow.json").as_slice(),
        include_bytes!("../../../data/demography.json").as_slice(),
        include_bytes!("../../../data/habitat-movement.json").as_slice(),
        include_bytes!("../../../data/flower-exposure.json").as_slice(),
        include_bytes!("../../../data/topsoil-turnover.json").as_slice(),
    ] {
        let mut run = Run::from_json(bytes)?.with_strict_process_guards(true);
        let descs = run.process_descriptors();
        assert!(descs.len() >= 2);
        // Phases are monotonically non-decreasing across the entire pipeline.
        for pair in descs.windows(2) {
            assert!(pair[0].phase <= pair[1].phase);
        }
        let target = Tick(run.garden().start().0 + 2 * run.step_seconds());
        let state = run.seek(target)?;
        assert!(state.budget.carbon_residual_mol_c.abs() < 1e-8);
        assert!(state.budget.water_residual_m3.abs() < 1e-8);
    }
    Ok(())
}
