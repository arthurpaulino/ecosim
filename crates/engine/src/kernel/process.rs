//! Extension interface 1.0 (`extension-interface`) for multi-clock, read/write-enforced,
//! conservation-checked living processes.
//!
//! Processes declare their cadence (`ProcessClock`), read dependencies (`StateField`),
//! writable state domains (`declares_state`), and conserved quantities (`ConservedQuantity`).
//! Both built-in processes and external crate extensions registered via `ProcessRegistry`
//! run through this exact contract:
//! - Undeclared reads on `ProcessContext` fail with `Error::Invalid("process read undeclared state field")`.
//! - Undeclared mutations on `State` fail with `Error::Invalid("process mutated undeclared state field")`.
//! - Mutations to another process's entry in `state.process_states` fail with
//!   `Error::Invalid("process mutated foreign process state")`.
//! - Declared conservation laws are verified after every process tick.
use super::*;
use sha2::{Digest, Sha256};

pub const EXTENSION_INTERFACE_MODEL: &str = "extension-interface";

/// Cadence on which a process advances relative to the scenario origin and site longitude.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cadence", rename_all = "snake_case")]
pub enum ProcessClock {
    /// Runs on every integration step (`step_seconds`).
    EveryStep,
    /// Runs once per solar day when local mean noon falls in `(step_start, step_end]`.
    DailyLocalNoon,
    /// Runs whenever elapsed time since scenario origin crosses a multiple of `seconds`.
    Interval { seconds: i64 },
}

/// Time window supplied to a process when its clock fires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessWindow {
    /// Elapsed seconds covered by this process tick.
    pub elapsed_seconds: i64,
    /// Nominal sample instant (local mean noon for `DailyLocalNoon`, or `step_end` otherwise).
    pub sample_at: Tick,
}

impl ProcessClock {
    pub fn validate(self) -> Result<()> {
        if let Self::Interval { seconds } = self
            && seconds <= 0
        {
            return Err(Error::Invalid("process clock interval must be positive"));
        }
        Ok(())
    }

    pub fn due(
        self,
        origin: Tick,
        start: Tick,
        end: Tick,
        site_longitude_deg: f64,
    ) -> Option<ProcessWindow> {
        if end <= start {
            return None;
        }
        match self {
            Self::EveryStep => Some(ProcessWindow {
                elapsed_seconds: end.0 - start.0,
                sample_at: end,
            }),
            Self::DailyLocalNoon => {
                // Local mean noon within the step interval; matches photoperiod timing.
                let offset = 43200 - (site_longitude_deg * 240.).round() as i64;
                let noon = Tick((end.0 - offset).div_euclid(86400) * 86400 + offset);
                (noon > start).then_some(ProcessWindow {
                    elapsed_seconds: 86400,
                    sample_at: noon,
                })
            }
            Self::Interval { seconds } => {
                if seconds <= 0 {
                    return None;
                }
                let prev = (start.0 - origin.0).div_euclid(seconds);
                let curr = (end.0 - origin.0).div_euclid(seconds);
                (curr > prev).then_some(ProcessWindow {
                    elapsed_seconds: (curr - prev) * seconds,
                    sample_at: end,
                })
            }
        }
    }
}

/// Canonical execution phase of a registered process within a single integration step.
///
/// Built-in ecological subsystems and external extension crates execute in deterministic phase
/// order so hydrological supply precedes canopy uptake/growth, physiological feedback precedes
/// biogeochemical turnover, and demographic censuses observe committed step fluxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPhase {
    /// Rainfall admission, canopy interception, roof runoff, infiltration, and soil evaporation.
    Hydrology,
    /// Canopy radiative transfer, gas exchange, root water uptake, allocation, and woody growth.
    CanopyAndGrowth,
    /// Post-growth organ turnover, nitrogen limitation, crown plasticity, and physiological mortality.
    PhysiologyFeedback,
    /// Soil turnover, litter decay, phenology, seasonal canopy, cohort succession, and disturbances.
    BiogeochemistryAndLandscape,
    /// External extension processes (default phase for third-party `Process` crates).
    Extension,
    /// Pollination, fauna movement, seed dispersal, and demographic censuses.
    Demography,
}

/// State domains that a process reads or owns/mutates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateField {
    Site,
    Weather,
    Plants,
    SoilWater,
    SurfacePools,
    CanopyLight,
    OrganAllocation,
    SeasonalTransfers,
    CohortLandscape,
    Demography,
    Budget,
    ProcessState,
}

impl StateField {
    /// Returns true for immutable environment/scenario domains that no process may declare writable.
    pub fn is_read_only(self) -> bool {
        matches!(self, Self::Site | Self::Weather | Self::OrganAllocation)
    }
}

/// Conservation laws declared by a process and verified by the engine after each process tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConservedQuantity {
    Carbon,
    Water,
    Nitrogen,
    Stems,
    Seeds,
}

/// Inspectable metadata describing one registered process on a `Run`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProcessDescriptor {
    pub id: &'static str,
    pub phase: ProcessPhase,
    pub clock: ProcessClock,
    pub reads: &'static [StateField],
    pub declares_state: &'static [StateField],
    pub conserves: &'static [ConservedQuantity],
}

fn default_extension_config() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

/// Scenario declaration naming an external process to instantiate via `ProcessRegistry`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionSpec {
    pub id: String,
    #[serde(default = "default_extension_config")]
    pub config: serde_json::Value,
}

/// Factory supplied by an external extension crate to build a `Process` from scenario JSON config.
pub trait ProcessFactory: Send + Sync {
    /// Stable versioned process ID matching `ExtensionSpec::id` and `Process::id()`.
    fn id(&self) -> &'static str;

    /// Validate `config` and instantiate the extension process.
    fn build(&self, config: &serde_json::Value) -> Result<Arc<dyn Process>>;
}

/// Registry of external `ProcessFactory` implementations used to load scenarios that declare
/// `"extensions": [...]`.
#[derive(Clone, Default)]
pub struct ProcessRegistry {
    factories: BTreeMap<&'static str, Arc<dyn ProcessFactory>>,
}

impl ProcessRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a `ProcessFactory`. Rejects invalid or duplicate versioned IDs.
    pub fn register(&mut self, factory: Arc<dyn ProcessFactory>) -> Result<&mut Self> {
        let id = factory.id();
        validate_process_id(id)?;
        if self.factories.contains_key(id) {
            return Err(Error::Invalid("duplicate process factory ID in registry"));
        }
        self.factories.insert(id, factory);
        Ok(self)
    }

    pub fn ids(&self) -> Vec<&'static str> {
        self.factories.keys().copied().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.factories.is_empty()
    }

    pub fn build(&self, spec: &ExtensionSpec) -> Result<Arc<dyn Process>> {
        validate_process_id(&spec.id)?;
        let factory = self.factories.get(spec.id.as_str()).ok_or(Error::Invalid(
            "scenario declares unregistered extension process",
        ))?;
        let process = factory.build(&spec.config)?;
        if process.id() != spec.id {
            return Err(Error::Invalid(
                "extension factory returned process with mismatched ID",
            ));
        }
        validate_process(process.as_ref())?;
        Ok(process)
    }
}

pub(super) fn validate_process_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        });
    if !valid {
        return Err(Error::Invalid("process ID must be a lowercase identifier"));
    }
    Ok(())
}

pub(super) fn validate_process(process: &dyn Process) -> Result<()> {
    validate_process_id(process.id())?;
    process.clock().validate()?;
    if process.declares_state().iter().any(|f| f.is_read_only()) {
        return Err(Error::Invalid(
            "process cannot declare read-only state field as writable",
        ));
    }
    Ok(())
}

/// Ephemeral per-step coupling buffers exchanged between built-in physical and biological phases.
pub(super) struct StepScratch {
    pub(super) mid: Tick,
    pub(super) step_air: Option<physiology::StepAir>,
    pub(super) column_lai: Vec<f64>,
    pub(super) wet_time: Vec<wet_weather::WetTime>,
    pub(super) surface_targets: Option<Vec<(f64, f64)>>,
    pub(super) soil_betas: Vec<f64>,
    pub(super) shaded_negatives: Vec<bool>,
    pub(super) unpaid_this_step: Vec<f64>,
    pub(super) gross_by_plant: Vec<f64>,
    pub(super) grew_wood: Vec<bool>,
}

impl StepScratch {
    pub(super) fn new(mid: Tick) -> Self {
        Self {
            mid,
            step_air: None,
            column_lai: Vec::new(),
            wet_time: Vec::new(),
            surface_targets: None,
            soil_betas: Vec::new(),
            shaded_negatives: Vec::new(),
            unpaid_this_step: Vec::new(),
            gross_by_plant: Vec::new(),
            grew_wood: Vec::new(),
        }
    }
}

/// Type-erased observer callbacks for optional water-use and fauna-movement tracing during a step.
pub(super) trait StepObservers {
    fn begin_water(&mut self, plants: &[Plant]);
    fn allocate_group(
        &mut self,
        store: usize,
        layer: usize,
        group: &[Demand<usize>],
        plants: &[Plant],
        available: f64,
        delivered: &mut [f64],
    ) -> Result<f64>;
    fn record_foliage(&mut self, plant: &Plant, step_seconds: i64, potential: f64, gross: f64);
    fn movements_mut(&mut self) -> Option<&mut fauna::MovementTally>;
}

pub(super) struct ActiveObservers<'a> {
    pub(super) water: Option<water_use::WaterObservation<'a>>,
    pub(super) movements: Option<&'a mut fauna::MovementTally>,
}

impl StepObservers for ActiveObservers<'_> {
    fn begin_water(&mut self, plants: &[Plant]) {
        if let Some(water_use::WaterObservation::Plant(trace)) = &mut self.water {
            trace.begin(plants);
        }
    }

    fn allocate_group(
        &mut self,
        store: usize,
        layer: usize,
        group: &[Demand<usize>],
        plants: &[Plant],
        available: f64,
        delivered: &mut [f64],
    ) -> Result<f64> {
        match &mut self.water {
            Some(water_use::WaterObservation::Plant(trace)) => {
                let mut matched = trace.matches(group).then_some(trace);
                uptake::allocate(group, available, |r, grant| {
                    delivered[r.plant] += grant;
                    if let Some(t) = matched.as_deref_mut() {
                        t.record(plants[r.plant].id, layer, r.requested_m3, available, grant);
                    }
                })
            }
            Some(water_use::WaterObservation::Areas(areas)) => {
                uptake::allocate(group, available, |r, grant| {
                    delivered[r.plant] += grant;
                    areas.record(store, &plants[r.plant], r.requested_m3, grant);
                })
            }
            None => uptake::allocate(group, available, |r, grant| {
                delivered[r.plant] += grant;
            }),
        }
    }

    fn record_foliage(&mut self, plant: &Plant, step_seconds: i64, potential: f64, gross: f64) {
        if let Some(water_use::WaterObservation::Areas(areas)) = &mut self.water {
            areas.record_foliage(plant, step_seconds, potential, gross);
        }
    }

    fn movements_mut(&mut self) -> Option<&mut fauna::MovementTally> {
        self.movements.as_deref_mut()
    }
}

/// Read-only, permission-enforced context supplied to a process during its tick.
pub struct ProcessContext<'a> {
    run: &'a Run,
    world: &'a World,
    garden: &'a Garden,
    conditions: &'a crate::garden::Conditions<'a>,
    opening: &'a State,
    step_end: Tick,
    window: ProcessWindow,
    reads: &'static [StateField],
    scratch: &'a mut StepScratch,
    observers: &'a mut dyn StepObservers,
    cancelled: &'a mut dyn FnMut() -> bool,
}

impl<'a> ProcessContext<'a> {
    pub fn origin(&self) -> Tick {
        self.world.origin.at
    }

    pub fn step_start(&self) -> Tick {
        self.opening.at
    }

    pub(super) fn opening_surface(&self, cell: u32) -> Result<Option<&SurfacePools>> {
        self.require_read(StateField::SurfacePools)?;
        Ok(self
            .opening
            .nitrogen
            .as_ref()
            .and_then(|n| n.surface.get(&cell)))
    }

    pub fn step_end(&self) -> Tick {
        self.step_end
    }

    pub fn window(&self) -> ProcessWindow {
        self.window
    }

    /// Verify that this process declared read access to `field`.
    pub fn require_read(&self, field: StateField) -> Result<()> {
        if self.reads.contains(&field) {
            Ok(())
        } else {
            Err(Error::Invalid("process read undeclared state field"))
        }
    }

    pub fn site(&self) -> Result<crate::solar::Site> {
        self.require_read(StateField::Site)?;
        Ok(self.garden.site())
    }

    pub fn garden(&self) -> Result<&Garden> {
        self.require_read(StateField::Weather)?;
        Ok(self.garden)
    }

    /// Rain depth (metres) accumulated across this process's elapsed window ending at `step_end`.
    pub fn interval_rain_m(&self) -> Result<f64> {
        self.require_read(StateField::Weather)?;
        let window_start =
            Tick((self.step_end.0 - self.window.elapsed_seconds).max(self.origin().0));
        self.garden.interval_rain(window_start, self.step_end)
    }

    pub fn read_plants<'s>(&self, state: &'s State) -> Result<&'s [Plant]> {
        self.require_read(StateField::Plants)?;
        Ok(&state.plants)
    }

    pub fn read_soil_water<'s>(&self, state: &'s State) -> Result<&'s [f64]> {
        self.require_read(StateField::SoilWater)?;
        Ok(state.physical_water_m3.as_deref().unwrap_or(&state.soil_m3))
    }

    pub fn read_cohort_landscape<'s>(
        &self,
        state: &'s State,
    ) -> Result<Option<&'s CohortLandscapeState>> {
        self.require_read(StateField::CohortLandscape)?;
        Ok(state.cohort_landscape.as_deref())
    }

    pub fn read_process_state<'s>(
        &self,
        state: &'s State,
        id: &str,
    ) -> Result<Option<&'s serde_json::Value>> {
        self.require_read(StateField::ProcessState)?;
        Ok(state.process_states.get(id))
    }

    pub fn cohort_landscape_config(&self) -> Result<Option<&CohortLandscapeConfig>> {
        self.require_read(StateField::CohortLandscape)?;
        Ok(self.world.scenario.cohort_landscape.as_ref())
    }

    pub fn is_cancelled(&mut self) -> bool {
        (self.cancelled)()
    }

    pub(super) fn run(&self) -> &Run {
        self.run
    }

    pub(super) fn world(&self) -> &World {
        self.world
    }

    pub(super) fn conditions(&self) -> &crate::garden::Conditions<'_> {
        self.conditions
    }

    pub(super) fn scratch(&self) -> &StepScratch {
        self.scratch
    }

    pub(super) fn scratch_mut(&mut self) -> &mut StepScratch {
        self.scratch
    }

    pub(super) fn world_and_parts(&mut self) -> (&World, &mut StepScratch, &mut dyn StepObservers) {
        (self.world, self.scratch, self.observers)
    }

    pub(super) fn interval_leaf_light(
        &mut self,
        next: &mut State,
    ) -> Result<(Vec<crown::Exposure>, f64)> {
        self.run
            .interval_leaf_light(next, self.scratch.mid, self.conditions, self.cancelled)
    }
}

/// Extension interface 1.0 process trait.
///
/// Both built-in engine processes and external extension crates implement this trait.
pub trait Process: Send + Sync {
    /// Stable versioned identifier (e.g. `"leaf-litter-decay"`).
    fn id(&self) -> &'static str;

    /// Execution phase within a step. Third-party extension crates default to `ProcessPhase::Extension`.
    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Extension
    }

    /// True for built-in engine processes; external extensions leave this false so full
    /// `WriteGuard` isolation is always enforced unconditionally at runtime.
    fn is_builtin(&self) -> bool {
        false
    }

    /// Cadence at which this process executes.
    fn clock(&self) -> ProcessClock;

    /// State domains this process reads (enforced on `ProcessContext` read accessors).
    fn reads(&self) -> &'static [StateField];

    /// State domains this process owns or mutates (enforced by engine `WriteGuard` after every tick).
    fn declares_state(&self) -> &'static [StateField];

    /// Conservation invariants checked by the engine after each tick of this process.
    fn conserves(&self) -> &'static [ConservedQuantity];

    /// Source checksums included in `Run::component_hashes()` and manifest provenance.
    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::new()
    }

    /// Optional per-step hook invoked at the start of every engine step (e.g. clearing step receipts).
    fn on_step_start(&self, _state: &mut State) {}

    /// Advance this process for the active clock window.
    fn step(&self, ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()>;

    fn descriptor(&self) -> ProcessDescriptor {
        ProcessDescriptor {
            id: self.id(),
            phase: self.phase(),
            clock: self.clock(),
            reads: self.reads(),
            declares_state: self.declares_state(),
            conserves: self.conserves(),
        }
    }
}

fn digest_json<T: Serialize + ?Sized>(value: &T) -> Result<[u8; 32]> {
    struct HashWriter(Sha256);
    impl std::io::Write for HashWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut w = HashWriter(Sha256::new());
    serde_json::to_writer(&mut w, value)?;
    Ok(w.0.finalize().into())
}

fn digest_foreign_process_states(
    process_states: &BTreeMap<String, serde_json::Value>,
    own_id: &str,
) -> Result<[u8; 32]> {
    let mut h = Sha256::new();
    for (k, v) in process_states {
        if k == own_id {
            continue;
        }
        h.update((k.len() as u64).to_le_bytes());
        h.update(k.as_bytes());
        h.update(digest_json(v)?);
    }
    Ok(h.finalize().into())
}

/// Captures compact fingerprints of every `StateField` NOT declared writable by a process,
/// plus all foreign keys in `state.process_states`, so undeclared mutations are caught deterministically.
struct WriteGuard {
    plants: Option<[u8; 32]>,
    soil_water: Option<[u8; 32]>,
    surface_pools: Option<[u8; 32]>,
    canopy_light: Option<[u8; 32]>,
    seasonal_transfers: Option<[u8; 32]>,
    cohort_landscape: Option<Option<(usize, String)>>,
    demography: Option<[u8; 32]>,
    stem_flows: Option<[u8; 32]>,
    budget: Option<[u8; 32]>,
    all_process_states: Option<[u8; 32]>,
    foreign_process_states: Option<[u8; 32]>,
}

fn digest_demography(state: &State) -> Result<[u8; 32]> {
    digest_json(&(
        &state.pending_pollination,
        &state.flower_outcomes,
        &state.fauna,
        &state.seed_carriages,
        &state.survival_censuses,
        &state.seed_crops,
        &state.seed_lots,
        &state.seed_budget,
        &state.recruitment,
    ))
}

impl WriteGuard {
    fn capture(state: &State, process_id: &str, declares: &[StateField]) -> Result<Self> {
        let plants = if !declares.contains(&StateField::Plants) {
            Some(digest_json(&state.plants)?)
        } else {
            None
        };
        let soil_water = if !declares.contains(&StateField::SoilWater) {
            Some(digest_json(&(
                &state.soil_m3,
                &state.physical_water_m3,
                &state.layer_fluxes,
            ))?)
        } else {
            None
        };
        let surface_pools = if !declares.contains(&StateField::SurfacePools) {
            Some(digest_json(&(&state.nitrogen, &state.groundcover))?)
        } else {
            None
        };
        let canopy_light = if !declares.contains(&StateField::CanopyLight) {
            Some(digest_json(&(&state.photons, &state.crown_light))?)
        } else {
            None
        };
        let seasonal_transfers = if !declares.contains(&StateField::SeasonalTransfers) {
            Some(digest_json(&state.seasonal_transfers)?)
        } else {
            None
        };
        let cohort_landscape = if !declares.contains(&StateField::CohortLandscape) {
            Some(
                state
                    .cohort_landscape
                    .as_ref()
                    .map(|l| (Arc::as_ptr(l) as usize, l.cell_state_sha256.clone())),
            )
        } else {
            None
        };
        let demography = if !declares.contains(&StateField::Demography) {
            Some(digest_demography(state)?)
        } else {
            None
        };
        let stem_flows = if !declares.contains(&StateField::Demography)
            && !declares.contains(&StateField::CohortLandscape)
        {
            Some(digest_json(&state.stem_flows)?)
        } else {
            None
        };
        let budget = if !declares.contains(&StateField::Budget) {
            Some(digest_json(&state.budget)?)
        } else {
            None
        };
        let (all_process_states, foreign_process_states) =
            if !declares.contains(&StateField::ProcessState) {
                (Some(digest_json(&state.process_states)?), None)
            } else {
                (
                    None,
                    Some(digest_foreign_process_states(
                        &state.process_states,
                        process_id,
                    )?),
                )
            };
        Ok(Self {
            plants,
            soil_water,
            surface_pools,
            canopy_light,
            seasonal_transfers,
            cohort_landscape,
            demography,
            stem_flows,
            budget,
            all_process_states,
            foreign_process_states,
        })
    }

    fn verify(&self, state: &State, process_id: &str) -> Result<()> {
        if let Some(before) = self.plants
            && digest_json(&state.plants)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.soil_water
            && digest_json(&(
                &state.soil_m3,
                &state.physical_water_m3,
                &state.layer_fluxes,
            ))? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.surface_pools
            && digest_json(&(&state.nitrogen, &state.groundcover))? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.canopy_light
            && digest_json(&(&state.photons, &state.crown_light))? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.seasonal_transfers
            && digest_json(&state.seasonal_transfers)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = &self.cohort_landscape {
            let changed = match (before, state.cohort_landscape.as_ref()) {
                (None, None) => false,
                (Some((ptr, hash)), Some(curr)) => {
                    Arc::as_ptr(curr) as usize != *ptr && curr.cell_state_sha256 != *hash
                }
                _ => true,
            };
            if changed {
                return Err(Error::Invalid("process mutated undeclared state field"));
            }
        }
        if let Some(before) = self.demography
            && digest_demography(state)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.stem_flows
            && digest_json(&state.stem_flows)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.budget
            && digest_json(&state.budget)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.all_process_states
            && digest_json(&state.process_states)? != before
        {
            return Err(Error::Invalid("process mutated undeclared state field"));
        }
        if let Some(before) = self.foreign_process_states
            && digest_foreign_process_states(&state.process_states, process_id)? != before
        {
            return Err(Error::Invalid("process mutated foreign process state"));
        }
        Ok(())
    }
}

struct ConservationSnapshot {
    carbon_balance: f64,
    water_balance: f64,
}

impl ConservationSnapshot {
    fn capture(state: &State, conserves: &[ConservedQuantity]) -> Option<Self> {
        if conserves.is_empty() {
            return None;
        }
        let carbon_balance = if conserves.contains(&ConservedQuantity::Carbon) {
            carbon_balance_expr(state)
        } else {
            0.
        };
        let water_balance = if conserves.contains(&ConservedQuantity::Water) {
            water_balance_expr(state)
        } else {
            0.
        };
        Some(Self {
            carbon_balance,
            water_balance,
        })
    }

    fn verify(&self, state: &State, conserves: &[ConservedQuantity]) -> Result<()> {
        for &qty in conserves {
            match qty {
                ConservedQuantity::Carbon => {
                    let after = carbon_balance_expr(state);
                    let scale = 1.0
                        + state.stored_carbon_mol().abs()
                        + state.budget.assimilation_mol_c.abs()
                        + state.budget.respiration_mol_c.abs()
                        + state.budget.imported_mol_c.abs()
                        + state.budget.harvest_mol_c.abs();
                    if !after.is_finite() || (after - self.carbon_balance).abs() > 1e-9 * scale {
                        return Err(Error::Invalid("process carbon conservation violated"));
                    }
                }
                ConservedQuantity::Water => {
                    let after = water_balance_expr(state);
                    let scale = 1.0
                        + state.total_soil_water_m3().abs()
                        + state.budget.rain_m3.abs()
                        + state.budget.irrigation_m3.abs()
                        + state.budget.transpiration_m3.abs()
                        + state.budget.soil_evaporation_m3.unwrap_or(0.).abs()
                        + state.budget.drainage_m3.abs();
                    if !after.is_finite() || (after - self.water_balance).abs() > 1e-9 * scale {
                        return Err(Error::Invalid("process water conservation violated"));
                    }
                }
                ConservedQuantity::Nitrogen => {
                    if state
                        .nitrogen
                        .as_ref()
                        .is_some_and(|n| n.residual_mg_n(&state.plants) != 0)
                    {
                        return Err(Error::Invalid("process nitrogen conservation violated"));
                    }
                }
                ConservedQuantity::Stems => {
                    if !state
                        .stem_flows
                        .closes(state.total_living_stems(), state.seed_budget.established)
                    {
                        return Err(Error::Invalid("process stem conservation violated"));
                    }
                }
                ConservedQuantity::Seeds => {
                    if state.seed_budget.residual(&state.seed_lots) != 0 {
                        return Err(Error::Invalid("process seed conservation violated"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn carbon_balance_expr(state: &State) -> f64 {
    let b = &state.budget;
    state.stored_carbon_mol() - b.imported_mol_c - b.assimilation_mol_c
        + b.respiration_mol_c
        + b.harvest_mol_c
        + state.seed_budget.exported_mol_c
        + state
            .seed_budget
            .to_inactive_land
            .as_ref()
            .map_or(0., |e| e.mol_c)
}

fn water_balance_expr(state: &State) -> f64 {
    let b = &state.budget;
    let mut residual = state.total_soil_water_m3() - b.rain_m3 - b.irrigation_m3
        + b.transpiration_m3
        + b.soil_evaporation_m3.unwrap_or(0.)
        + b.drainage_m3;
    residual += b.retained_rain_m3() + b.canopy_evaporation_m3();
    if let Some(surface) = &b.surface_water {
        residual += surface.unadmitted_rain_m3 + surface.unresolved_drydown_m3;
    }
    if let Some(roof) = &b.roof_water {
        residual += roof.exported_m3;
    }
    residual
}

pub(super) fn builtin_processes(
    scenario: &Scenario,
    registry: &ProcessRegistry,
) -> Result<Vec<Arc<dyn Process>>> {
    let mut list: Vec<Arc<dyn Process>> = vec![
        Arc::new(builtin_processes::CoreHydrologyProcess),
        Arc::new(builtin_processes::CanopyGrowthProcess),
    ];
    if scenario.allometric_growth.is_some() {
        list.push(Arc::new(builtin_processes::AllometricTurnoverProcess));
    }
    if scenario.nitrogen_limitation.is_some() {
        list.push(Arc::new(builtin_processes::NitrogenLimitationProcess));
    }
    if scenario.crown_plasticity.is_some() {
        list.push(Arc::new(builtin_processes::CrownPlasticityProcess));
    }
    if scenario.physiological_mortality.is_some() {
        list.push(Arc::new(builtin_processes::PhysiologicalMortalityProcess));
    }
    if let Some(turnover) = &scenario.topsoil_turnover {
        list.push(Arc::new(turnover.clone()));
    }
    if let Some(decay) = &scenario.leaf_decay {
        list.push(Arc::new(decay.clone()));
    }
    if let Some(photo) = &scenario.photoperiod {
        list.push(Arc::new(photo.clone()));
    }
    if let Some(seasonal) = &scenario.seasonal_canopy {
        list.push(Arc::new(seasonal_canopy::SeasonalCanopyProcess::new(
            seasonal.clone(),
        )));
    }
    if let Some(landscape) = &scenario.cohort_landscape {
        list.push(Arc::new(
            cohort_landscape::CohortSuccessionProcess::from_config(landscape),
        ));
    }
    if let Some(fire) = &scenario.landscape_fire {
        list.push(Arc::new(landscape_fire::LandscapeFireProcess::new(
            fire.clone(),
        )));
    }
    if let Some(wind) = &scenario.landscape_wind {
        list.push(Arc::new(landscape_wind::LandscapeWindProcess::new(
            wind.clone(),
        )));
    }
    if let Some(harvest) = &scenario.landscape_harvest {
        list.push(Arc::new(landscape_harvest::LandscapeHarvestProcess::new(
            harvest.clone(),
        )));
    }
    for spec in &scenario.extensions {
        let ext = registry.build(spec)?;
        if list.iter().any(|p| p.id() == ext.id()) {
            return Err(Error::Invalid("duplicate process ID"));
        }
        list.push(ext);
    }
    if let Some(cs) = &scenario.clonal_sward {
        list.push(Arc::new(clonal_sward::ClonalSwardProcess::new(cs.clone())));
    }
    if scenario.pollination.is_some() {
        list.push(Arc::new(builtin_processes::PollinationProcess));
    }
    if scenario.habitat_movement.is_some() {
        list.push(Arc::new(builtin_processes::HabitatMovementProcess));
    }
    if scenario.demography.is_some() {
        list.push(Arc::new(builtin_processes::DemographyProcess));
    }
    if let Some(ag) = &scenario.autonomous_germination {
        list.push(Arc::new(germination::AutonomousGerminationProcess::new(
            ag.clone(),
        )));
    }
    list.sort_by_key(|p| p.phase());
    for p in &list {
        validate_process(p.as_ref())?;
    }
    Ok(list)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_processes(
    processes: &[Arc<dyn Process>],
    run: &Run,
    world: &World,
    garden: &Garden,
    conditions: &crate::garden::Conditions<'_>,
    opening: &State,
    state: &mut State,
    scratch: &mut StepScratch,
    observers: &mut dyn StepObservers,
    strict_guards: bool,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<()> {
    for process in processes {
        let check_guard = !process.is_builtin() || strict_guards;
        let guard = if check_guard {
            Some(WriteGuard::capture(
                state,
                process.id(),
                process.declares_state(),
            )?)
        } else {
            None
        };
        process.on_step_start(state);
        if let Some(guard) = guard {
            guard.verify(state, process.id())?;
        }
    }
    let lon = garden.site().longitude_deg;
    for process in processes {
        let Some(window) = process
            .clock()
            .due(world.origin.at, opening.at, state.at, lon)
        else {
            continue;
        };
        let conserves = process.conserves();
        let check_guard = !process.is_builtin() || strict_guards;
        let guard = if check_guard {
            Some(WriteGuard::capture(
                state,
                process.id(),
                process.declares_state(),
            )?)
        } else {
            None
        };
        let snapshot = ConservationSnapshot::capture(state, conserves);
        let mut ctx = ProcessContext {
            run,
            world,
            garden,
            conditions,
            opening,
            step_end: state.at,
            window,
            reads: process.reads(),
            scratch,
            observers,
            cancelled,
        };
        process.step(&mut ctx, state)?;
        if let Some(guard) = guard {
            guard.verify(state, process.id())?;
        }
        if let Some(before) = snapshot {
            before.verify(state, conserves)?;
        }
    }
    Ok(())
}
