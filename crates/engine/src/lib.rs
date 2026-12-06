//! # EcoSim — Deterministic Biophysical Ecosystem Simulation Engine
//!
//! `ecosim` is a pure-Rust, headless (`#![forbid(unsafe_code)]`) terrestrial ecosystem simulation
//! engine designed for ecological restoration planning, forest stewardship, landscape architecture,
//! urban canopy design, and scripted computational ecology experiments.
//!
//! ## Ecological Domain Architecture
//!
//! The engine is organized into six real-world domains plus a species trait library and empirical
//! evaluation layer:
//!
//! - [`kernel`] — Spatial grids, epistemic [`claim::ClaimClass`] provenance, the multi-clock
//!   capability-checked [`living::Process`] bus (`ProcessPhase`, `reads`, `declares_state`,
//!   `conserves`), checkpoints, branching, and deterministic replay archives.
//! - [`environment`] — NOAA solar astronomy, weather & reference ET, geodesy, terrain rasters,
//!   site geometry & buildings, sky-view, wind, two-leaf & 2D crown light, and roof rain routing.
//! - [`soil`] — Layered and 3D physical root-zone hydrology, proportional root uptake, surface
//!   drydown, nitrogen pools & tiles, leaf-litter decay, and active topsoil turnover.
//! - [`plant`] — Leaf light-response curves, PSII photoinhibition, hourly water-energy physiology,
//!   organ carbon allocation, biomechanical/allometric growth, woody architecture, phenology,
//!   seasonal canopy dormancy, nitrogen limitation, crown plasticity, and physiological mortality.
//! - [`community`] — Demography, pollination, seed dispersal & recruitment, fauna habitat
//!   movement, stand size classes, forest ecoregions, landscape cohort succession, and fire,
//!   windthrow, and timber harvest disturbances.
//! - [`management`] — Planting plans, nursery stock, irrigation, pruning, thinning, schedules,
//!   sightlines, planning-area metrics, water-use tracing, and carbon/water/nitrogen mass balance.
//! - [`formats`] — Pure-Rust geospatial, CAD, and weather importers (GeoTIFF, Esri ASCII, KML/KMZ,
//!   Shapefile `.shp`/`.zip`, GeoJSON & DXF contours, and EnergyPlus `.epw`).
//! - [`species_library`] — Empirically sourced species trait library with explicit uncertainty
//!   ranges and evidence tiers.
//! - [`eval`] — Baseline forecasters and empirical error/comparison scoring.
//!
//! ## Quick Example
//!
//! ```rust
//! use ecosim::{Tick, living::Run};
//!
//! # fn main() -> ecosim::Result<()> {
//! // Load a bundled deterministic scenario and advance 24 hours.
//! let mut run = Run::from_json(ecosim::living::DEMO)?;
//! let start = run.garden().start();
//! let day_later = Tick(start.0 + 24 * 3600);
//! let state = run.seek(day_later)?;
//! assert!(state.budget.carbon_residual_mol_c.abs() < 1e-9);
//! assert!(state.budget.water_residual_m3.abs() < 1e-9);
//! let expected_hash = state.hash()?;
//!
//! // Fork a counterfactual branch from the opening state with zero mutation to the parent.
//! let mut branch = run.fork(start)?;
//! assert_eq!(branch.seek(day_later)?.hash()?, expected_hash);
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]

pub mod community;
pub mod environment;
pub mod eval;
pub mod formats;
pub mod kernel;
pub mod living;
pub mod management;
pub mod plant;
pub mod soil;
pub mod species_library;

// Domain module re-exports at crate root for concise library imports.
pub use community::{cohort, forest_inventory, forest_map};
pub use environment::{garden, geodesy, solar, terrain_raster, weather};
pub use eval::{baselines, comparison};
pub use kernel::claim;
pub use kernel::spatial::{CellOverlap, Grid};
pub use management::planting_stock;
pub use plant::{allometry, botany};
pub use soil::{drydown, tiles, uptake};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("timeline seek cancelled")]
    Cancelled,
    #[error("invalid input: {0}")]
    Invalid(&'static str),
    #[error(
        "living replay work limit: estimated {estimated} work units over {steps} steps, maximum {limit}"
    )]
    ReplayWorkLimit {
        steps: u64,
        estimated: u64,
        limit: u64,
    },
    #[error("unsupported schema or model")]
    Unsupported,
    #[error("checksum or snapshot mismatch")]
    Corrupt,
    #[error("incompatible replay environment ({0})")]
    IncompatibleReplay(String),
    #[error(
        "replayed observation differs from archive (recorded {recorded}, reproduced {reproduced})"
    )]
    ReplayMismatch {
        recorded: String,
        reproduced: String,
    },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Workers(#[from] rayon::ThreadPoolBuildError),
}
pub type Result<T> = std::result::Result<T, Error>;
macro_rules! quantity {
    ($name:ident,$t:ty) => {
        #[derive(Debug, Copy, Clone, PartialEq, PartialOrd, Serialize, Deserialize)]
        pub struct $name(pub $t);
    };
}
quantity!(Tick, i64);
quantity!(CellId, u32);
quantity!(Metres, f64);

/// Concise catalog entry for a registered biophysical, ecological, or data model in `ecosim`.
///
/// Full equations, invariants, and domain-of-validity limits live in the implementing
/// Rust module's `//!` documentation (`source`), with full bibliographic entries in
/// `references.bib`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ModelSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub domain: &'static str,
    pub source: &'static str,
    pub citations: &'static str,
    pub limits: &'static str,
}

/// Registered model identifiers and their implementing source modules.
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: forest_inventory::MODEL,
        title: "Forest reference inventory",
        domain: "community",
        source: "crates/engine/src/community/forest_inventory.rs",
        citations: "Flanagan et al. (2025) doi:10.1016/j.mex.2025.103765; Karam (2011)",
        limits: "Preserves source age-class biomass records only; adds no age-to-size or C/dry-mass crosswalk.",
    },
    ModelSpec {
        id: living::FOREST_DOMAIN_MODEL,
        title: "Forest ecoregions",
        domain: "community",
        source: "crates/engine/src/community/ecoregions.rs",
        citations: "Scheller et al. (2007) doi:10.1016/j.ecolmodel.2006.10.009",
        limits: "Spatial active/inactive mask over a surveyed site grid; does not infer climate or soil properties.",
    },
    ModelSpec {
        id: allometry::MODEL,
        title: "Aboveground dry mass of individual tropical trees (Chave 2014)",
        domain: "plant",
        source: "crates/engine/src/plant/allometry.rs",
        citations: "Chave et al. (2014) Eq. 4 doi:10.1111/gcb.12629; Burt et al. (2021) doi:10.1098/rsos.201458",
        limits: "Fitted to 5–212 cm DBH old-growth/secondary tropical trees (log RSE 0.357); excludes plantations and open-grown ornamentals.",
    },
    ModelSpec {
        id: cohort::MODEL,
        title: "Conditional survival of a planted cohort",
        domain: "community",
        source: "crates/engine/src/community/cohort.rs",
        citations: "Sheil et al. (1995)",
        limits: "Closed-cohort constant-hazard scaling; omits shared shocks, replacements, and age/density dependence.",
    },
    ModelSpec {
        id: tiles::MODEL,
        title: "Static mixed-resolution nutrient stores",
        domain: "soil",
        source: "crates/engine/src/soil/tiles.rs",
        citations: "Berger & Colella (1989) §3 doi:10.1016/0021-9991(89)90035-1",
        limits: "Perfectly mixed coarse/fine stores with explicit boundary transfers; closed exterior.",
    },
    ModelSpec {
        id: garden::HELD_HORIZONTAL_MODEL,
        title: "Held horizontal photon flux",
        domain: "environment",
        source: "crates/engine/src/environment/garden.rs",
        citations: "LI-COR LI-1500 DLI integration note",
        limits: "Piecewise-constant horizontal PPFD across forcing interval; requires explicit hold assumption for point sensors.",
    },
    ModelSpec {
        id: solar::MODEL,
        title: "NOAA fractional-year solar geometry",
        domain: "environment",
        source: "crates/engine/src/environment/solar.rs",
        citations: "NOAA GML Solar Calculations; Reda & Andreas (2004) NREL/TP-560-34302",
        limits: "Low-precision Fourier approximation (~1 deg engineering tolerance); omits atmospheric refraction on beams and parallax.",
    },
    ModelSpec {
        id: weather::reference_et::MODEL,
        title: "FAO-56 Hargreaves daily reference ET",
        domain: "environment",
        source: "crates/engine/src/environment/weather.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 3 Eqs. 20–25, 52",
        limits: "Temperature-only reference grass ET (mean T > -17.8 C); omits wind and humidity effects.",
    },
    ModelSpec {
        id: weather::AIR_MODEL,
        title: "FAO-56 interval air vapour pressure",
        domain: "environment",
        source: "crates/engine/src/environment/weather.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 3 Eqs. 10–11",
        limits: "Saturation pressure over liquid water from interval mean T and RH; omits ice saturation and dew/leaf cooling.",
    },
    ModelSpec {
        id: botany::MODEL,
        title: "Non-rectangular hyperbola leaf light response",
        domain: "plant",
        source: "crates/engine/src/plant/botany.rs",
        citations: "Posada et al. (2009) p. 798",
        limits: "Steady-state instantaneous PPFD curve; omits photosynthetic induction, photoinhibition, and acclimation.",
    },
    ModelSpec {
        id: living::EXTRACTION_MODEL,
        title: "Root extraction limit",
        domain: "soil",
        source: "crates/engine/src/soil/extraction.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 8 Eq. 82",
        limits: "Hard lower water-content extraction floor; progressive hydraulic stress requires water-energy-physiology.",
    },
    ModelSpec {
        id: living::SURFACE_MODEL,
        title: "Living surface-soil recession coupling",
        domain: "soil",
        source: "crates/engine/src/soil/surface.rs",
        citations: "McColl et al. (2017) §2.3 doi:10.1002/2017GL072819",
        limits: "Single-layer exponential drydown partition; may double-count losses if paired with explicit plant uptake.",
    },
    ModelSpec {
        id: drydown::MODEL,
        title: "Exponential surface-soil drydown",
        domain: "soil",
        source: "crates/engine/src/soil/drydown.rs",
        citations: "McColl et al. (2017) §2.3 doi:10.1002/2017GL072819",
        limits: "Lumps ET and drainage into one rain-free decay timescale tau over an assumed uniform layer depth.",
    },
    ModelSpec {
        id: living::DEMOGRAPHY_MODEL,
        title: "Plant survival and maternal seed budgets",
        domain: "community",
        source: "crates/engine/src/community/demography.rs",
        citations: "Sheil et al. (1995); Gerber et al. (2023) doi:10.1590/0103-8478cr20220066; Silvera et al. (2003); Fitts et al. (2022)",
        limits: "Prescribed interval/constant-hazard censuses and reserve/N-funded maternal seed lots; exact mortality timing unresolved.",
    },
    ModelSpec {
        id: living::FAUNA_MODEL,
        title: "Animal populations on a habitat graph",
        domain: "community",
        source: "crates/engine/src/community/fauna.rs",
        citations: "Pires et al. (2002) doi:10.1016/S0006-3207(02)00109-X; Nathan et al. (2008) doi:10.1073/pnas.0800375105",
        limits: "Prescribed patch-to-patch transition rows; omits age/sex structure, home-range paths, and animal births/deaths.",
    },
    ModelSpec {
        id: living::COUPLED_TOPSOIL_MODEL,
        title: "Coupled active topsoil turnover",
        domain: "soil",
        source: "crates/engine/src/soil/turnover.rs",
        citations: "Coleman & Jenkinson (RothC); Mäkipää et al. (2024) doi:10.1007/s10533-024-01170-y",
        limits: "Single active topsoil pool with fixed retention fraction; omits multi-fraction humic stability and microbial biomass.",
    },
    ModelSpec {
        id: living::LITTER_MODEL,
        title: "First-order leaf litter decay",
        domain: "soil",
        source: "crates/engine/src/soil/litter.rs",
        citations: "Ferreira et al. (2014) doi:10.1590/S0100-67622014000400002",
        limits: "Constant first-order decay rate without temperature/moisture scaling unless coupled to topsoil turnover.",
    },
    ModelSpec {
        id: living::POLLINATION_MODEL,
        title: "Flower cohort pollination exposure",
        domain: "community",
        source: "crates/engine/src/community/pollination.rs",
        citations: "Embrapa pollination exposure calibration",
        limits: "Conditional fruit-set exposure on contemporaneous vector occupancy; omits weather-driven visits and pollen storage.",
    },
    ModelSpec {
        id: living::DISPERSAL_MODEL,
        title: "Discrete seed dispersal on a finite plot",
        domain: "community",
        source: "crates/engine/src/community/dispersal.rs",
        citations: "Clark et al. (1999); Hol et al. (2006) systematic resampling",
        limits: "Explicit integer-weighted kernel bins via low-variance systematic draw; no built-in fitted species dispersal kernel.",
    },
    ModelSpec {
        id: living::PROFILE_MODEL,
        title: "Seedling leaf gas exchange from study endpoints",
        domain: "plant",
        source: "crates/engine/src/plant/profile.rs",
        citations: "Calzavara et al. (2019) Table 2 doi:10.32615/ps.2019.061; Silvestrini et al. (2007)",
        limits: "Reconstructs hyperbola from nursery seedling endpoints with assumed curvature; field transfer to adult canopies requires evidence.",
    },
    ModelSpec {
        id: living::PSII_MODEL,
        title: "First-order leaf PSII photoinactivation and repair",
        domain: "plant",
        source: "crates/engine/src/plant/photoinhibition.rs",
        citations: "Yi et al. (2022) doi:10.1111/nph.18165; Lavinsky et al. (2014) doi:10.1007/s11099-014-0038-5",
        limits: "Tracks representative-leaf functional PSII fraction with constant repair knots; does not directly reduce assimilation.",
    },
    ModelSpec {
        id: botany::pigment::MODEL,
        title: "Juvenile Euterpe shade-transfer pigment contrast",
        domain: "plant",
        source: "crates/engine/src/plant/botany/pigment.rs",
        citations: "Nakazono et al. (2001) Table 3",
        limits: "Endpoint contrast for Euterpe edulis seedlings transferred from 4% sunlight over 110 days (n = 3 per treatment).",
    },
    ModelSpec {
        id: botany::curve::MODEL,
        title: "Exponential leaf light response",
        domain: "plant",
        source: "crates/engine/src/plant/botany/curve.rs",
        citations: "Lavinsky et al. (2014) p. 353 Table 2 doi:10.1007/s11099-014-0038-5",
        limits: "Irrigated juvenile Euterpe edulis chamber fit over 0–600 PPFD; omits induction and acclimation timescales.",
    },
    ModelSpec {
        id: living::DIRECT_PROFILE_MODEL,
        title: "Direct leaf light-response profiles",
        domain: "plant",
        source: "crates/engine/src/plant/profile.rs",
        citations: "Posada et al. (2009); Lavinsky et al. (2014)",
        limits: "Prescribed per-species steady-state leaf light curve parameters supplied directly by the scenario.",
    },
    ModelSpec {
        id: living::MODEL,
        title: "Living-garden core conservation solver",
        domain: "kernel",
        source: "crates/engine/src/living.rs",
        citations: "Posada et al. (2009); Atamian et al. (2016); Allen et al. (1998) FAO-56",
        limits: "Exact carbon, water, and nitrogen closure over declared biological steps; coarse steps pool within-step rain.",
    },
    ModelSpec {
        id: living::BIOMECHANICAL_GROWTH_MODEL,
        title: "Biomechanical allometric growth and organ turnover",
        domain: "plant",
        source: "crates/engine/src/plant/allometric_growth.rs",
        citations: "Chave et al. (2014) doi:10.1111/gcb.12629; Körner (2015); Litton et al. (2007)",
        limits: "Saturating height/leaf/root targets, reserve sink feedback, and first-order organ turnover; growth pace requires local calibration.",
    },
    ModelSpec {
        id: living::SEASONAL_CANOPY_MODEL,
        title: "Plant-specific seasonal canopy phenology",
        domain: "plant",
        source: "crates/engine/src/plant/seasonal_canopy.rs",
        citations: "Saleska et al. (2016); Wu et al. (2016); Borchert & Rivera (2001)",
        limits: "Photoperiod, thermal, moisture, and radiation-flush triggers; does not model chilling-unit accumulation.",
    },
    ModelSpec {
        id: living::LANDSCAPE_FIRE_MODEL,
        title: "Landscape fire disturbance process",
        domain: "community",
        source: "crates/engine/src/community/fire.rs",
        citations: "Rothermel (1972); Scheller et al. (2007) LANDIS-II; Fulé et al. (2022)",
        limits: "Cell-scale probabilistic spread and bark-thickness cohort mortality; omits spotting and sub-hourly wind shifts.",
    },
    ModelSpec {
        id: living::LANDSCAPE_WIND_MODEL,
        title: "Landscape windthrow disturbance process",
        domain: "community",
        source: "crates/engine/src/community/wind.rs",
        citations: "Scheller et al. (2007) LANDIS-II Base Wind; Mitchell (2013)",
        limits: "Cell-scale event spread and age/height-weighted mortality; omits local topographic sheltering and gust turbulence.",
    },
    ModelSpec {
        id: living::LANDSCAPE_HARVEST_MODEL,
        title: "Landscape stand-based harvest process",
        domain: "community",
        source: "crates/engine/src/community/harvest.rs",
        citations: "Gustafson et al. (2000); Scheller et al. (2007) LANDIS-II",
        limits: "Prescribed stand/cell partial-cut and clearcut rules with explicit wood export and slash residue accounting.",
    },
    ModelSpec {
        id: living::POINT_SKY_MODEL,
        title: "Horizontal leaf-plane sky exposure",
        domain: "environment",
        source: "crates/engine/src/environment/point_sky.rs",
        citations: "Steyn (1980) doi:10.1080/07055900.1980.9649091; Robinson & Stone (2004) doi:10.1016/j.solener.2004.05.010",
        limits: "Isotropic diffuse sky projection against opaque geometry; omits surface reflections and leaf angle distribution.",
    },
    ModelSpec {
        id: living::RADIAL_MODEL,
        title: "Gravity-driven radial stem posture",
        domain: "plant",
        source: "crates/engine/src/plant/radial_stem.rs",
        citations: "Coutand et al. (2019) Eq. 1 & Table 1 doi:10.1371/journal.pone.0209973",
        limits: "Pure gravitropic straightening of an initially straight planar woody axis under isotropic light; no phototropism.",
    },
    ModelSpec {
        id: living::SHOOT_MODEL,
        title: "Directional leading shoot extension",
        domain: "plant",
        source: "crates/engine/src/plant/shoot.rs",
        citations: "Coutand et al. (2019) doi:10.1371/journal.pone.0209973; Baltzer & Thomas (2007); Robinson & Stone (2004)",
        limits: "Experimental tip-light phototropism against opaque site geometry; omits neighbour foliage screening and blue-light cues.",
    },
    ModelSpec {
        id: living::WOODY_MODEL,
        title: "Woody specimen skeleton architecture",
        domain: "plant",
        source: "crates/engine/src/plant/architecture.rs",
        citations: "TreeML (2024) Table 3 doi:10.1038/s41597-023-02873-x",
        limits: "Endpoint graph scaling without attributing cylinder volume, branch diameter, or separate carbon stocks to segments.",
    },
    ModelSpec {
        id: living::FOOTPRINT_MODEL,
        title: "Prescribed physical root zones",
        domain: "soil",
        source: "crates/engine/src/soil/footprint.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 8 Eq. 82",
        limits: "Static rectangular rooting footprints with uniform root density and simultaneous water competition.",
    },
    ModelSpec {
        id: living::STAND_MODEL,
        title: "Living stand size classes",
        domain: "community",
        source: "crates/engine/src/community/stand.rs",
        citations: "Moorcroft et al. (2001); Longo et al. (2019) ED-2.2 doi:10.5194/gmd-12-4309-2019",
        limits: "Horizontally uniform exchangeable stems per class; omits within-class covariance and crown clumping.",
    },
    ModelSpec {
        id: living::COMMUNITY_MODEL,
        title: "Mapped opening forest communities",
        domain: "community",
        source: "crates/engine/src/community/communities.rs",
        citations: "Esri ASCII raster convention; LANDIS-II initialization",
        limits: "Installs mapped integer raster codes into opening size classes via explicit legend; adds no implicit crosswalk.",
    },
    ModelSpec {
        id: living::CROWN_MODEL,
        title: "2D overlapping crown light grid",
        domain: "environment",
        source: "crates/engine/src/environment/crown.rs",
        citations: "Monsi & Saeki (1953); Cescatti (1997) doi:10.1016/S0304-3800(97)00055-0; Lindberg & Grimmond (2011); CLM5",
        limits: "Horizontal crown sheets with optional oblique direct beam; omits internal crown scattering and off-site trees.",
    },
    ModelSpec {
        id: living::CANOPY_MODEL,
        title: "Horizontal big-leaf canopy",
        domain: "environment",
        source: "crates/engine/src/environment/canopy.rs",
        citations: "Monsi & Saeki (1953)",
        limits: "Homogeneous opaque horizontal leaf idealization (k = 1); over-intercepts relative to spherical/two-leaf canopies.",
    },
    ModelSpec {
        id: living::LAYERED_CANOPY_MODEL,
        title: "Vertically stratified layered canopy",
        domain: "environment",
        source: "crates/engine/src/environment/canopy.rs",
        citations: "Monsi & Saeki (1953); Botkin et al. (1972) doi:10.2307/2258570; Bugmann (2001) doi:10.1023/A:1012525626267",
        limits: "Vertical 1D column per cell with fixed extinction k = 0.5; omits sloped rays and neighbour-cell crown overlap.",
    },
    ModelSpec {
        id: living::NITROGEN_MODEL,
        title: "Prescribed elemental nitrogen ledger",
        domain: "soil",
        source: "crates/engine/src/soil/nitrogen.rs",
        citations: "Jensen (1994); Mayer et al. (2003) doi:10.1016/S0038-0717(02)00212-2",
        limits: "Integer-mg tracked N balance across residue, mineral soil, and plant uptake; omits gaseous denitrification/volatilization.",
    },
    ModelSpec {
        id: living::PHOTOPERIOD_MODEL,
        title: "Photoperiod-triggered foliage pulses",
        domain: "plant",
        source: "crates/engine/src/plant/phenology.rs",
        citations: "Borchert & Rivera (2001) doi:10.1093/treephys/21.4.213; Lubke et al. (2021)",
        limits: "Instantaneous day-length threshold transfers at growth-form level without temperature or water cues.",
    },
    ModelSpec {
        id: living::DAILY_ALLOCATION,
        title: "Daily net carbon allocation timing",
        domain: "plant",
        source: "crates/engine/src/plant/organs.rs",
        citations: "Golinkoff (2010) Biome-BGC v4.2 pp. 48–49",
        limits: "Pools sub-daily assimilation and maintenance over a day before structural growth; omits deficit repayment schedules.",
    },
    ModelSpec {
        id: living::ORGAN_MODEL,
        title: "Explicit leaf, wood, and fine-root organ pools",
        domain: "plant",
        source: "crates/engine/src/plant/organs.rs",
        citations: "Landsberg & Waring (1997) §2 & Fig. 1 doi:10.1016/S0378-1127(97)00026-1",
        limits: "Tracks leaf, wood, and fine-root carbon in mol C with scenario-declared SLA, maintenance, and construction yield.",
    },
    ModelSpec {
        id: living::LAYERED_MODEL,
        title: "Layered soil water cascade",
        domain: "soil",
        source: "crates/engine/src/living.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 8",
        limits: "Tipping-bucket vertical percolation with fixed root weights; omits capillary rise and Richards-equation matric flow.",
    },
    ModelSpec {
        id: garden::geometry::MODEL,
        title: "Site terrain and opaque building beam visibility",
        domain: "environment",
        source: "crates/engine/src/environment/garden/geometry.rs",
        citations: "Amanatides & Woo (1987); Pharr, Jakob & Humphreys (PBRT); Steyn (1980) doi:10.1080/07055900.1980.9649091",
        limits: "Direct beam and sky-view rays over triangulated DEM and BVH building prisms; open sky beyond footprint.",
    },
    ModelSpec {
        id: garden::MODEL,
        title: "Synthetic garden environment driver",
        domain: "environment",
        source: "crates/engine/src/environment/garden.rs",
        citations: "Allen et al. (1998) FAO-56 Ch. 8 Eqs. 85, 88",
        limits: "Piecewise-constant weather forcing and bucket soil-water accounting; no groundwater or lateral exchange unless coupled.",
    },
    ModelSpec {
        id: living::ROOF_MODEL,
        title: "Impermeable roof rainfall routing",
        domain: "environment",
        source: "crates/engine/src/environment/roof.rs",
        citations: "US EPA SWMM 5.2 §3.2.2; FAO Rainfall-Runoff §3.6",
        limits: "Instantaneous area-weighted transfer from impermeable roof polygons to outlets or receiving cells; no roof detention.",
    },
    ModelSpec {
        id: living::TOPOGRAPHIC_RUNOFF_MODEL,
        title: "Topographic overland runoff and lateral subsurface drainage",
        domain: "soil",
        source: "crates/engine/src/soil/topographic_runoff.rs",
        citations: "Quinn et al. (1991); Beven & Kirkby (1979)",
        limits: "Multi-direction slope routing of saturation excess and subsurface drainage; omits open-channel river hydraulics.",
    },
    ModelSpec {
        id: living::COHORT_PRODUCTION_MODEL,
        title: "Landscape age-structured cohort clock",
        domain: "community",
        source: "crates/engine/src/community/cohort_landscape.rs",
        citations: "Landsberg & Waring (1997) 3-PG; Lloyd et al. (2010); Scheller et al. (2007)",
        limits: "Annual/multi-year 3-sublayer cohort growth scaled by regional soil fertility; omits sub-daily stomatal coupling.",
    },
    ModelSpec {
        id: living::REGENERATION_BANK_MODEL,
        title: "Landscape understory seedling regeneration bank",
        domain: "community",
        source: "crates/engine/src/community/cohort_landscape.rs",
        citations: "USDA USFS FIA ingrowth evaluation (6 eastern US states)",
        limits: "Guild-level seedling establishment, mortality, and graduation rates gated by understory light and moisture.",
    },
    ModelSpec {
        id: baselines::MODEL,
        title: "Selectable empirical baseline forecasters",
        domain: "eval",
        source: "crates/engine/src/eval/baselines.rs",
        citations: "Manabe (1969); Best et al. (2015)",
        limits: "Simple non-mechanistic benchmarks (persistence, development mean, Manabe bucket, OLS transfer) for held-out scoring.",
    },
    ModelSpec {
        id: living::PHYSIOLOGY_MODEL,
        title: "Coupled water-energy physiology",
        domain: "plant",
        source: "crates/engine/src/plant/physiology.rs",
        citations: "Medlyn et al. (2011); Norman et al. (1995); Sellers et al. (1992); Kattge & Knorr (2007); Atkin & Tjoelker (2003); Bernacchi et al. (2001); Jarvis (1989); Mencuccini et al. (2019)",
        limits: "Two-source Penman–Monteith ET, Arrhenius/VPD photosynthesis, Q10 sapwood respiration; omits leaf heat capacitance and cavitation.",
    },
    ModelSpec {
        id: living::TWO_LEAF_CANOPY_MODEL,
        title: "Two-leaf sunlit/shaded canopy",
        domain: "environment",
        source: "crates/engine/src/environment/canopy.rs",
        citations: "De Pury & Farquhar (1997); Spitters et al. (1986)",
        limits: "Separates direct sunlit and diffuse shaded foliage with spherical extinction; omits clumping index and leaf-angle variation.",
    },
    ModelSpec {
        id: living::CLONAL_SWARD_MODEL,
        title: "Clonal herbaceous groundcover and surface mulch",
        domain: "plant",
        source: "crates/engine/src/plant/clonal_sward.rs",
        citations: "Cell-scale carbon/water conserving vegetative sward and mulch evaporation shield",
        limits: "O(cells) continuous sward biomass and mulch thickness; omits individual tiller geometry and root-depth partitioning.",
    },
    ModelSpec {
        id: living::SOIL_QUALITY_MODEL,
        title: "Dynamic soil organic matter and texture hydraulic coupling",
        domain: "soil",
        source: "crates/engine/src/soil/quality.rs",
        citations: "Rawls et al. (2003); Saxton & Rawls (2006); Minasny & McBratney (2018); Di & Cameron (2002)",
        limits: "Pedotransfer AWC expansion from organic carbon and convective nitrate leaching; omits pH, P/K, and salinity.",
    },
    ModelSpec {
        id: living::AUTONOMOUS_GERMINATION_MODEL,
        title: "Autonomous site germination and maternal seed rain",
        domain: "community",
        source: "crates/engine/src/community/germination.rs",
        citations: "Silvera et al. (2003); Clark et al. (1999)",
        limits: "Deterministic density- and moisture-gated site recruitment from local maternal plants and seed bank.",
    },
    ModelSpec {
        id: living::EXTENSION_INTERFACE_MODEL,
        title: "Capability-checked multi-clock process extension interface",
        domain: "kernel",
        source: "crates/engine/src/kernel/process.rs",
        citations: "EcoSim kernel contract (read/write guards & conservation enforcement)",
        limits: "Processes must be deterministic, declare reads/writes/conservation, and pass WriteGuard and residual checks.",
    },
    ModelSpec {
        id: living::WET_WEATHER_MODEL,
        title: "Canopy rainfall interception and wet-surface evaporation",
        domain: "environment",
        source: "crates/engine/src/environment/wet_weather.rs",
        citations: "Gash (1979); Limousin et al. (2008); Shuttleworth (2007)",
        limits: "LAI-proportional canopy interception storage and wet-time evaporation across horizontal, two-leaf, and layered canopies; omits stemflow routing.",
    },
    ModelSpec {
        id: living::PHYSIOLOGICAL_MORTALITY_MODEL,
        title: "Carbon-starvation and hydraulic-stress plant mortality",
        domain: "plant",
        source: "crates/engine/src/plant/biology.rs",
        citations: "McDowell et al. (2008); Sala et al. (2012)",
        limits: "Deterministic non-structural carbohydrate depletion and chronic soil-moisture deficit mortality with exact dead-biomass routing to detritus.",
    },
    ModelSpec {
        id: living::NITROGEN_LIMITATION_MODEL,
        title: "Stoichiometric root nitrogen uptake and photosynthetic coupling",
        domain: "plant",
        source: "crates/engine/src/plant/biology.rs",
        citations: "Vitousek & Howarth (1991); Reich et al. (2006)",
        limits: "Demand-driven mineral N uptake, symbiotic fixation, and leaf N:C scaling of assimilation; omits phosphorus and cation co-limitation.",
    },
    ModelSpec {
        id: living::CROWN_PLASTICITY_MODEL,
        title: "Photomorphic shade-avoidance slenderness and crown plasticity",
        domain: "plant",
        source: "crates/engine/src/plant/biology.rs",
        citations: "Poorter et al. (2003); Valladares & Niinemets (2008)",
        limits: "Light-share exponential moving average modulating height-to-wood slenderness and lateral crown asymmetry; omits mechanical wind sway.",
    },
    ModelSpec {
        id: species_library::MODEL,
        title: "Sourced species parameter library",
        domain: "data",
        source: "crates/engine/src/species_library.rs",
        citations: "Calzavara et al. (2019); Wright et al. (2004); Lavinsky et al. (2014); Parhizgar et al. (2025); Burns & Honkala (1990)",
        limits: "Provides published bounds and evidence tiers only; does not calibrate local site growth pace without remeasurements.",
    },
];

pub fn model_spec(id: &str) -> Result<&'static ModelSpec> {
    MODELS
        .iter()
        .find(|spec| spec.id == id)
        .ok_or(Error::Unsupported)
}

pub fn checksum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Stateless, domain-separated draw. Fixed-width integers use little endian.
pub fn random_word(seed: u64, model: &str, cell: CellId, time: Tick, draw: u64) -> u64 {
    let mut h = Sha256::new();
    h.update(b"ecosim.random.v1");
    h.update((model.len() as u64).to_le_bytes());
    h.update(model);
    h.update(seed.to_le_bytes());
    h.update(cell.0.to_le_bytes());
    h.update(time.0.to_le_bytes());
    h.update(draw.to_le_bytes());
    u64::from_le_bytes(h.finalize()[..8].try_into().expect("eight bytes"))
}
