//! Soil hydrology and biogeochemistry: layered and 3D physical root-zone water, proportional
//! root uptake, surface recession drydown, nitrogen pools & tiles, litter decay, and active
//! topsoil mineralization.
pub mod drydown;
pub mod tiles;
pub mod uptake;

pub use crate::living::{
    ActiveTopsoil, BED_COUPLING_FORMAT, BedCouplingReport, BedCouplingSummary, BedWateringTarget,
    COUPLED_TOPSOIL_MODEL, DetritusTransfers, EXTRACTION_MODEL, FOOTPRINT_MODEL, LAYERED_MODEL,
    LITTER_MODEL, LayerFlux, LeafDecay, LeafLitter, NITROGEN_MODEL, Nitrogen, ProjectedStock,
    SOIL_QUALITY_MODEL, SURFACE_MODEL, SiteSoilSummary, SoilMeshAxes, SoilQualityConfig,
    SoilStockBasis, SoilSurvey, StockError, SurfaceBudget, SurfacePools, TOPOGRAPHIC_RUNOFF_MODEL,
    TextureDefaults, TopographicRunoff, TopsoilAssay, TopsoilComparison, TopsoilProjection,
    texture_defaults,
};
