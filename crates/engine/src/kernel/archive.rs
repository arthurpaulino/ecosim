#[path = "archive/reassess.rs"]
mod reassess;
#[derive(Clone)]
pub enum ReportExport {
    History,
    CommunityCensus,
    ForestMap {
        metric: ForestMapMetric,
        ascii: bool,
    },
    CommunityTurnover {
        start: Tick,
        minimum_height_m: f64,
    },
}
use super::*;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<E> {
    version: u32,
    scenario: String,
    events: E,
    parent: Option<(Tick, String)>,
    at: Tick,
    tip: Tick,
    manifest: String,
    state_hash: String,
    provenance: Provenance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observation: Option<Box<RawValue>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Build {
    engine_version: String,
    engine_source_sha256: String,
    cargo_lock_sha256: String,
    compiler: String,
    target: String,
    profile: String,
    opt_level: String,
    target_features: String,
    rustflags_sha256: String,
}

impl Build {
    fn current() -> Self {
        Self {
            engine_version: env!("CARGO_PKG_VERSION").into(),
            engine_source_sha256: env!("ECOSIM_ENGINE_SOURCE").into(),
            cargo_lock_sha256: checksum(include_bytes!("../../../../Cargo.lock")),
            compiler: env!("ECOSIM_RUSTC").into(),
            target: env!("ECOSIM_TARGET").into(),
            profile: env!("ECOSIM_PROFILE").into(),
            opt_level: env!("ECOSIM_OPT_LEVEL").into(),
            target_features: env!("ECOSIM_TARGET_FEATURES").into(),
            rustflags_sha256: env!("ECOSIM_RUSTFLAGS_SHA256").into(),
        }
    }
    fn differences(&self, other: &Self) -> Vec<&'static str> {
        [
            (
                "engine version",
                self.engine_version != other.engine_version,
            ),
            (
                "dependency lock",
                self.cargo_lock_sha256 != other.cargo_lock_sha256,
            ),
            ("compiler", self.compiler != other.compiler),
            ("target", self.target != other.target),
            ("profile", self.profile != other.profile),
            ("optimization level", self.opt_level != other.opt_level),
            (
                "target features",
                self.target_features != other.target_features,
            ),
            (
                "Rust flags",
                self.rustflags_sha256 != other.rustflags_sha256,
            ),
        ]
        .into_iter()
        .filter_map(|(name, differs)| differs.then_some(name))
        .collect()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Provenance {
    build: Build,
    model: String,
    scenario_sha256: String,
    component_sha256: BTreeMap<String, String>,
    observation_bytes: u64,
    observation_limit_bytes: usize,
}

impl Provenance {
    fn changed_components<'a>(&'a self, active: &BTreeMap<&'a str, String>) -> Vec<&'a str> {
        self.component_sha256
            .keys()
            .map(String::as_str)
            .chain(active.keys().copied())
            .filter(|name| self.component_sha256.get(*name) != active.get(*name))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

const ARCHIVE_VERSION: u32 = 1;
const OBSERVATION_LIMIT: usize = 16 * 1024 * 1024;
const LIMIT: usize = 32 * 1024 * 1024;

struct ObservationWriter {
    limit: usize,
    written: u64,
    bytes: Option<Vec<u8>>,
    digest: Sha256,
}

impl Write for ObservationWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.digest.update(bytes);
        self.written += bytes.len() as u64;
        if let Some(buffer) = &mut self.bytes {
            if bytes.len() <= self.limit - buffer.len() {
                buffer.extend_from_slice(bytes);
            } else {
                self.bytes = None;
            }
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture(state: &State, limit: usize) -> Result<ObservationWriter> {
    let mut capture = ObservationWriter {
        limit,
        written: 0,
        bytes: (limit > 0).then(Vec::new),
        digest: Sha256::new(),
    };
    {
        let mut buffered = std::io::BufWriter::new(&mut capture);
        serde_json::to_writer(&mut buffered, state)?;
        buffered.flush()?;
    }
    Ok(capture)
}

impl State {
    /// Hash the same compact JSON used by archives, without retaining the encoded state.
    pub fn hash(&self) -> Result<String> {
        let observation = capture(self, 0)?;
        Ok(format!("{:x}", observation.digest.finalize()))
    }
}

impl Run {
    pub fn save(&self, path: &Path) -> Result<()> {
        self.write_archive(path, OBSERVATION_LIMIT, true)
    }
    fn write_archive(
        &self,
        path: &Path,
        observation_limit: usize,
        replace_existing: bool,
    ) -> Result<()> {
        let state = capture(self.state(), observation_limit)?;
        let observation = state
            .bytes
            .map(|v| RawValue::from_string(String::from_utf8(v).expect("serde_json writes UTF-8")))
            .transpose()?;
        let record = Record {
            version: ARCHIVE_VERSION,
            scenario: self.world.source.clone(),
            events: self.events(),
            parent: self.parent.clone(),
            at: self.current.at,
            tip: self.tip,
            manifest: self.manifest_hash()?,
            state_hash: format!("{:x}", state.digest.finalize()),
            provenance: Provenance {
                build: Build::current(),
                model: self.model().into(),
                observation_bytes: state.written,
                observation_limit_bytes: observation_limit,
                scenario_sha256: self.input_hash.clone(),
                component_sha256: self
                    .component_hashes()
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            },
            observation,
        };
        let bytes = serde_json::to_vec(&record)?;
        // Array delimiters, comma, digest quotes and 64 hexadecimal digits.
        if bytes.len() + 69 > LIMIT {
            return Err(Error::Invalid("archive size"));
        }
        let digest = checksum(&bytes);
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut f = tempfile::NamedTempFile::new_in(parent)?;
        f.write_all(b"[")?;
        f.write_all(&bytes)?;
        write!(f, ",\"{digest}\"]")?;
        f.as_file().sync_all()?;
        if replace_existing {
            f.persist(path)
        } else {
            f.persist_noclobber(path)
        }
        .map_err(|e| e.error)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::load_interruptible(path, || false)
    }
    pub fn load_with_registry(path: &Path, registry: &ProcessRegistry) -> Result<Self> {
        Self::load_with_budget_and_registry(
            path,
            ReplayBudget::from_environment()?,
            registry,
            || false,
        )
    }
    pub fn load_interruptible(path: &Path, cancelled: impl FnMut() -> bool) -> Result<Self> {
        Self::load_with_budget(path, ReplayBudget::from_environment()?, cancelled)
    }
    pub fn load_with_budget(
        path: &Path,
        budget: ReplayBudget,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self> {
        Self::restore_archive(path, None, budget, &ProcessRegistry::new(), cancelled)
    }
    pub fn load_with_budget_and_registry(
        path: &Path,
        budget: ReplayBudget,
        registry: &ProcessRegistry,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self> {
        Self::restore_archive(path, None, budget, registry, cancelled)
    }

    /// Restore another history of the exact same input using already integrated common states.
    pub fn load_related(&self, path: &Path, cancelled: impl FnMut() -> bool) -> Result<Self> {
        Self::restore_archive(
            path,
            Some(self),
            self.replay_budget(),
            &ProcessRegistry::new(),
            cancelled,
        )
    }

    fn restore_archive(
        path: &Path,
        related: Option<&Run>,
        budget: ReplayBudget,
        registry: &ProcessRegistry,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Self> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let r = read_record(path)?;
        r.check_build()?;
        if related.is_some_and(|run| run.world.source != r.scenario) {
            return Err(Error::Invalid("archive belongs to another scenario"));
        }
        let mut events: Vec<Event> = serde_json::from_str(r.events.get())?;
        events.sort_by_key(Event::order);
        let mut run = match related {
            Some(source) => source.clone(),
            None => Self::from_json_with_budget_and_registry(
                r.scenario.as_bytes(),
                budget,
                registry,
                &mut cancelled,
            )?,
        };
        let changed_at = schedule_difference(&run.events, &events, &mut cancelled)?;
        if related.is_some() {
            run.retain_archive_prefix(changed_at, r.at, r.parent.as_ref().map(|p| p.0));
        }
        if changed_at.is_some() {
            run.sites = run.prepare_construction(&events, &mut cancelled)?;
            run.events = events.into();
        }
        run.parent = r.parent;
        run.manifest.take();
        if run.manifest_hash()? != r.manifest {
            let different = r.provenance.changed_components(&run.component_hashes());
            if !different.is_empty() {
                return Err(Error::IncompatibleReplay(format!(
                    "changed components {}",
                    different.join(", ")
                )));
            }
            if r.provenance.build.engine_source_sha256 == env!("ECOSIM_ENGINE_SOURCE") {
                return Err(Error::Corrupt);
            }
            return Err(Error::IncompatibleReplay(format!(
                "branch manifest {} requires the originating engine",
                r.manifest
            )));
        }
        // The source run has already validated its complete schedule, including future events.
        if changed_at.is_some() {
            run.validate_events(&mut cancelled)?;
        }
        run.seek_interruptible(r.at, &mut cancelled)?;
        let reproduced = run.state().hash()?;
        if reproduced != r.state_hash {
            return Err(Error::ReplayMismatch {
                recorded: r.state_hash,
                reproduced,
            });
        }
        // Retain the verified observation while checking the rest of the
        // published history. Each integration boundary is visited once here.
        let cursor = run.snapshot();
        run.seek_interruptible(r.tip, cancelled)?;
        run.current = cursor;
        Ok(run)
    }

    fn retain_archive_prefix(
        &mut self,
        changed_at: Option<Tick>,
        cursor: Tick,
        parent_at: Option<Tick>,
    ) {
        let mut limit = cursor.0.min(self.tip.0);
        if let Some(at) = changed_at {
            // Exclude every event at the first differing timestamp.
            limit = limit.min(at.0.saturating_sub(1));
        }
        // Preserve the restored archive's exact fork checkpoint. If the source no longer
        // retains that instant, replay through it so the run captures it as usual.
        let fork_state = parent_at.filter(|t| t.0 <= limit).and_then(|at| {
            let state = self.state_at_or_before(at);
            if state.at == at {
                Some(state)
            } else {
                limit = limit.min(at.0);
                None
            }
        });
        self.current = self.state_at_or_before(Tick(limit));
        self.tip = self.current.at;
        self.fork_state = fork_state;
        self.checkpoints.retain(|&t, _| t <= self.tip.0);
        self.pinned_checkpoints.retain(|&t, _| t <= self.tip.0);
        if self
            .tip_checkpoint
            .as_ref()
            .is_some_and(|(t, _)| *t > self.tip)
        {
            self.tip_checkpoint = None;
        }
        self.carbon_series.retain(|&t, _| t <= self.tip.0);
    }

    pub fn archive_baseline(path: &Path) -> Result<Self> {
        let record = read_record(path)?;
        record.check_build()?;
        Self::from_json(record.scenario.as_bytes())
    }

    pub fn archive_baseline_with_budget(path: &Path, budget: ReplayBudget) -> Result<Self> {
        let record = read_record(path)?;
        record.check_build()?;
        Self::from_json_with_budget(record.scenario.as_bytes(), budget, || false)
    }

    /// Inspect the recorded branch without instantiating its scientific models.
    pub fn archive_info(path: &Path) -> Result<serde_json::Value> {
        let r = read_record(path)?;
        let build = Build::current();
        let fields = r.provenance.build.differences(&build);
        let same_source = r.provenance.build.engine_source_sha256 == build.engine_source_sha256;
        Ok(serde_json::json!({
            "format_version":r.version, "cursor_utc_s":r.at, "tip_utc_s":r.tip,
            "parent":r.parent, "manifest_sha256":r.manifest,"state_sha256":r.state_hash,
            "scenario_sha256":checksum(r.scenario.as_bytes()),"provenance":r.provenance,
            "current_build":build,"same_engine_source":same_source,"replay_environment_differences": fields,
            "observation": if r.observation.is_some() {"embedded"} else {"exceeds_embedding_limit"},
            "record_checksum_verified":true, "replayed":false,
        }))
    }

    /// Copy one verified part of a record. The scenario is the original source;
    /// the event array includes all interventions on the saved branch.
    pub fn extract_archive_part(path: &Path, part: &str, mut out: impl Write) -> Result<()> {
        let r = read_record(path)?;
        let bytes = match part {
            "state" => r
                .observation
                .as_ref()
                .ok_or(Error::Invalid(
                    "archive has no embedded observation; replay with the originating engine",
                ))?
                .get()
                .as_bytes(),
            "scenario" => r.scenario.as_bytes(),
            "events" => r.events.get().as_bytes(),
            _ => {
                return Err(Error::Invalid(
                    "archive part must be state, scenario or events",
                ));
            }
        };
        out.write_all(bytes)?;
        Ok(())
    }
}

fn schedule_difference(
    a: &[Event],
    b: &[Event],
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<Option<Tick>> {
    for (left, right) in a.iter().zip(b) {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        // Equal dates and sequence IDs can prescribe different doses or recipients.
        if left.order() != right.order() || serde_json::to_vec(left)? != serde_json::to_vec(right)?
        {
            return Ok(Some(Tick(left.at.0.min(right.at.0))));
        }
    }
    let shared = a.len().min(b.len());
    Ok(a.get(shared).or_else(|| b.get(shared)).map(|e| e.at))
}

impl Record<Box<RawValue>> {
    fn check_build(&self) -> Result<()> {
        let differences = self.provenance.build.differences(&Build::current());
        if !differences.is_empty() {
            return Err(Error::IncompatibleReplay(differences.join(", ")));
        }
        Ok(())
    }
}
fn read_record(path: &Path) -> Result<Record<Box<RawValue>>> {
    Ok(read_verified_record(path)?.0)
}

fn read_verified_record(path: &Path) -> Result<(Record<Box<RawValue>>, String)> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(Error::Invalid("archive size"));
    }
    let (raw, digest): (&RawValue, String) = serde_json::from_slice(&bytes)?;
    if checksum(raw.get().as_bytes()) != digest {
        return Err(Error::Corrupt);
    }
    let r: Record<Box<RawValue>> = serde_json::from_str(raw.get())?;
    if r.version != ARCHIVE_VERSION {
        return Err(Error::Unsupported);
    }
    if !r.events.get().trim_start().starts_with('[') || r.tip < r.at {
        return Err(Error::Corrupt);
    }
    if r.provenance.scenario_sha256 != checksum(r.scenario.as_bytes())
        || (r.provenance.observation_bytes <= r.provenance.observation_limit_bytes as u64)
            != r.observation.is_some()
        || r.observation
            .as_ref()
            .is_some_and(|s| s.get().len() as u64 != r.provenance.observation_bytes)
    {
        return Err(Error::Corrupt);
    }
    if let Some(s) = &r.observation {
        #[derive(Deserialize)]
        struct Cursor {
            at: Tick,
        }
        if checksum(s.get().as_bytes()) != r.state_hash
            || serde_json::from_str::<Cursor>(s.get())?.at != r.at
        {
            return Err(Error::Corrupt);
        }
    }
    Ok((r, digest))
}

pub(super) fn read_plan_bytes(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 1024 * 1024 {
        return Err(Error::Invalid("management plan exceeds 1 MiB"));
    }
    Ok(bytes)
}

impl Run {
    /// Stream states through the current cursor while preserving the caller's replay history.
    pub fn export_history(
        &self,
        mut out: impl Write,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<()> {
        let mut run = self.clone();
        let start = run.garden().start().0;
        let end = run.state().at.0;
        let step = run.step_seconds();

        let mut metadata = serde_json::json!({"format":"living-history","build":Build::current(),"parent":run.parent,"events":run.events(),"model":run.model(),"grid":run.garden().grid(),"layer_bottoms_m":run.layer_bottoms_m(),"storage_order":"layer, north row, east column","status":"experimental living model","manifest_sha256":run.manifest_hash()?,"scenario_sha256":run.input_hash(),"component_sha256":run.component_hashes(),"start_utc_s":start,"end_utc_s":end,"step_seconds":step});
        if let Some(seconds) = run.world.scenario.light_sample_seconds {
            metadata["light_sample_seconds"] = seconds.into();
        }
        if let Some(origin) = &run.world.scenario.source_archive_payload_sha256 {
            metadata["source_archive_payload_sha256"] = serde_json::json!(origin);
        }
        if let Some(roof) = &run.world.scenario.roof_routing {
            metadata["roof_routing"] = serde_json::to_value(roof)?;
        }
        if let Some(d) = &run.world.scenario.demography {
            metadata["demography"] = serde_json::to_value(d)?;
        }
        if let Some(movement) = &run.world.scenario.habitat_movement {
            metadata["habitat_movement"] = serde_json::to_value(movement)?;
        }
        if let Some(t) = &run.world.scenario.topsoil_turnover {
            metadata["topsoil_turnover"] = serde_json::to_value(t)?;
        }
        if let Some(decay) = &run.world.scenario.leaf_decay {
            metadata["leaf_decay"] = serde_json::to_value(decay)?;
        }
        if let Some(plan) = &run.world.scenario.pollination {
            metadata["pollination"] = serde_json::to_value(plan)?;
        }
        if !run.leaf_profiles().is_empty() {
            metadata["leaf_profiles"] = serde_json::to_value(run.leaf_profiles())?;
        }
        if !run.direct_leaf_profiles().is_empty() {
            metadata["direct_leaf_profiles"] = serde_json::to_value(run.direct_leaf_profiles())?;
        }
        if let Some(source) = run.garden().forcing_source() {
            metadata["forcing_source"] = serde_json::to_value(source)?;
        }
        if let Some(geo) = run.garden().geometry() {
            metadata["geometry_provenance"] = geo.provenance.as_str().into();
        }
        if let Some(tiles) = run.nitrogen_tiles() {
            metadata["nitrogen_tiles"] = serde_json::to_value(tiles)?;
        }
        if let Some(axes) = run.physical_soil_axes() {
            metadata["soil_property_grid"] = serde_json::to_value(run.soil_property_grid())?;
            metadata["physical_water_axes"] = serde_json::to_value(axes)?;
            metadata["physical_water_order"] = axes.order().into();
        }
        metadata["number_classes"] =
            crate::claim::number_classes(&metadata, crate::claim::ClaimClass::Stated);
        metadata["state_classes"] = serde_json::json!({"computed":"water, light, fluxes, balances and residuals","calibrated":"plant dimensions and stocks unless prescribed","stated":"time, ids, events, prescribed sizes, survival, seed and animal counts"});
        serde_json::to_writer(&mut out, &metadata)?;
        out.write_all(b"\n")?;
        for t in (start..=end).step_by(step as usize) {
            serde_json::to_writer(&mut out, run.seek_interruptible(Tick(t), &mut cancelled)?)?;
            out.write_all(b"\n")?;
        }
        out.flush()?;
        Ok(())
    }

    /// Publish a complete stream atomically. Cancellation discards partial output.
    pub fn export_history_file(&self, path: &Path, cancelled: impl FnMut() -> bool) -> Result<()> {
        self.export_report_file(path, ReportExport::History, cancelled)
    }
    pub fn export_report_file(
        &self,
        path: &Path,
        kind: ReportExport,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let mut out = std::io::BufWriter::new(file.as_file_mut());
        match kind {
            ReportExport::History => self.export_history(&mut out, &mut cancelled)?,
            ReportExport::CommunityTurnover {
                start,
                minimum_height_m,
            } => {
                let report = self.community_turnover_interruptible(
                    start,
                    self.state().at,
                    minimum_height_m,
                    &mut cancelled,
                )?;
                serde_json::to_writer_pretty(
                    &mut out,
                    &crate::claim::labelled(&report, crate::claim::ClaimClass::Stated)?,
                )?;
                writeln!(out)?;
            }
            ReportExport::ForestMap { metric, ascii } => {
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                let map = self.forest_inventory_map(&metric)?;
                if ascii {
                    map.write_ascii(&mut out)?;
                } else {
                    serde_json::to_writer_pretty(
                        &mut out,
                        &crate::claim::labelled(&map, crate::claim::ClaimClass::Stated)?,
                    )?;
                    writeln!(out)?;
                }
            }
            ReportExport::CommunityCensus => {
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                serde_json::to_writer_pretty(
                    &mut out,
                    &crate::claim::labelled(
                        &self.community_census()?,
                        crate::claim::ClaimClass::Stated,
                    )?,
                )?;
                writeln!(out)?;
            }
        }
        out.flush()?;
        drop(out);
        file.as_file().sync_all()?;
        if cancelled() {
            return Err(Error::Cancelled);
        }
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_only_archive_retains_hash_and_schedule() -> Result<()> {
        let mut run = Run::from_json(DEMO)?;
        run.seek(run.garden().end_exclusive())?;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("run.json");
        run.write_archive(&path, 1, false)?;
        let info = Run::archive_info(&path)?;
        assert_eq!(info["observation"], "exceeds_embedding_limit");
        assert!(Run::extract_archive_part(&path, "state", Vec::new()).is_err());
        assert_eq!(Run::load(&path)?.state().hash()?, run.state().hash()?);
        Ok(())
    }
}
