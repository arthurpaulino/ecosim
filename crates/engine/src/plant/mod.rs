//! Individual plant physiology, growth, architecture, and adaptation: leaf light-response curves,
//! PSII photoinhibition, hourly coupled water-energy physiology, organ carbon allocation,
//! allometric and biomechanical growth, woody posture, phenology, seasonal canopy dormancy,
//! nitrogen limitation, crown plasticity, and physiological mortality.
pub mod allometry;
pub mod botany;

pub use crate::living::{
    AllometricGrowth, AllometricRule, BIOMECHANICAL_GROWTH_MODEL, BioState, CROWN_PLASTICITY_MODEL,
    CrownSurvey, DAILY_ALLOCATION, DIRECT_PROFILE_MODEL, DirectLeafProfile, Form,
    GrowthCalibration, LeafProfile, NITROGEN_LIMITATION_MODEL, NitrogenFixer, ORGAN_MODEL,
    OrganPools, PHOTOPERIOD_MODEL, PHYSIOLOGICAL_MORTALITY_MODEL, PHYSIOLOGY_MODEL, PSII_MODEL,
    Plant, PsiiActivity, RADIAL_MODEL, RadialAxis, SEASONAL_CANOPY_MODEL, SHOOT_MODEL,
    SeasonalCanopyConfig, SeasonalTransfer, ShootLeader, WOODY_MODEL, WaterEnergyPhysiology,
};
