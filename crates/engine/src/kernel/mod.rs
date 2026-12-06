//! Simulation kernel: spatial grids, epistemic provenance (`ClaimClass`), the multi-clock
//! capability-checked `Process` bus, checkpoints, and deterministic replay archives.
pub mod claim;
pub mod spatial;

pub use crate::living::{
    ALLOMETRIC_TURNOVER_PROCESS, CORE_CANOPY_GROWTH_PROCESS, CORE_HYDROLOGY_PROCESS,
    ConservedQuantity, EXTENSION_INTERFACE_MODEL, ExtensionSpec, Process, ProcessClock,
    ProcessContext, ProcessDescriptor, ProcessFactory, ProcessPhase, ProcessRegistry,
    ProcessWindow, ReplayBudget, ReportExport, Run, State, StateField,
};
pub use spatial::{CellOverlap, Grid};
