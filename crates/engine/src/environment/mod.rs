//! Abiotic site environment: NOAA solar astronomy, air weather & reference ET, geodesy,
//! terrain rasters, site geometry, sky-view, wind, canopy radiative transfer, and roof rain routing.
pub mod garden;
pub mod geodesy;
pub mod solar;
pub mod terrain_raster;
pub mod weather;

pub use crate::living::{
    CANOPY_MODEL, CROWN_MODEL, CrownLight, LAYERED_CANOPY_MODEL, POINT_SKY_MODEL, PhotonBudget,
    ROOF_MODEL, RoofBudget, TWO_LEAF_CANOPY_MODEL, WetWeatherBudget,
};
