//! Fixed-boundary synthetic garden. Quantities of carbon are in mol C.
use crate::{
    CellId, Error, Metres, Result, Tick,
    botany::{LeafCurve, LeafResponse},
    checksum,
    garden::Garden,
    uptake::{self, Demand, PlantId},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const MODEL: &str = "living-garden";
pub const LAYERED_MODEL: &str = "layered-soil";
#[path = "plant/establishment.rs"]
mod establishment;
#[path = "management/water_use.rs"]
mod water_use;
#[path = "environment/wet_weather.rs"]
mod wet_weather;
pub use water_use::{OtherWaterUse, PlantWaterUse, WaterDemandBalance};
pub use wet_weather::{MODEL as WET_WEATHER_MODEL, WetWeatherBudget};
#[path = "management/area_water.rs"]
mod area_water;
pub use area_water::{AreaLayerWater, AreaWaterUse, FoliageExposure, PlanningWaterReport};
#[path = "soil/bed_coupling.rs"]
mod bed_coupling;
pub use bed_coupling::{
    BED_COUPLING_FORMAT, BedCouplingReport, BedCouplingSummary, BedWateringTarget,
    CohortOverlapWarning, CouplingTier, FIXED_ROOT_SHARE_NOTE, OPENING_STATE_CROWNS,
    ObliqueSunPathFlag, PlantCoupling, SunPathScreen, TIER3_CLASSIFICATION, WateringRegret,
};
#[path = "management/planning_area.rs"]
mod planning_area;
pub use planning_area::{AreaGroundLight, AreaRain, PlanningArea, StandSnapshot, TreeCover};
#[path = "soil/turnover.rs"]
mod soil_turnover;
pub use soil_turnover::{ActiveTopsoil, COUPLED_TOPSOIL_MODEL, DetritusTransfers};
#[path = "soil/quality.rs"]
mod soil_quality;
pub use soil_quality::{SOIL_QUALITY_MODEL, SoilQualityConfig, TextureDefaults, texture_defaults};
#[path = "soil/assay.rs"]
mod soil_assay;
pub use soil_assay::{
    ProjectedStock, SoilStockBasis, StockError, TopsoilAssay, TopsoilComparison, TopsoilProjection,
};
#[path = "management/balance.rs"]
mod balance;
pub use balance::{BalanceLine, MassBalance, PlotBalances};
#[path = "management/cell_application.rs"]
mod cell_application;
#[path = "management/planting.rs"]
mod planting;
pub use planting::{NurseryStock, PlannedPlanting, PlantingMethod, PlantingRecord};
#[path = "management/irrigation.rs"]
mod irrigation;
pub use irrigation::{IrrigationSchedule, IrrigationTarget};
#[path = "management/inventory_partition.rs"]
mod inventory_partition;
pub use inventory_partition::OpeningClass;
#[path = "management/inventory.rs"]
mod inventory;
pub use inventory::{
    CarbonProvenance, DiameterProjection, GeographicInventory, InitialInventory, InitialPools,
    InventoryBasalArea, PreviousDbh, StemCarbon, StemDiameter, StemObservation, StockBasis,
    dbh_basal_area_m2,
};
#[path = "plant/allocation.rs"]
mod allocation;
#[path = "kernel/checkpoints.rs"]
mod checkpoints;
#[path = "kernel/replay_budget.rs"]
mod replay_budget;
pub use replay_budget::ReplayBudget;
#[path = "community/communities.rs"]
mod communities;
#[path = "management/stem_map.rs"]
mod stem_map;
pub use stem_map::{ForestInventoryMap, ForestMapMetric, ForestStemMap};
#[path = "community/turnover.rs"]
mod turnover;
pub use turnover::{CommunityTurnover, TurnoverCounts, TurnoverRow};
#[path = "community/ecoregions.rs"]
mod ecoregions;
#[path = "management/prescription.rs"]
mod prescription;
#[path = "management/stand_selection.rs"]
mod stand_selection;
pub use communities::{
    CommunityCensus, CommunityCensusRow, CommunityImportSource, MODEL as COMMUNITY_MODEL,
    ReferenceInventorySource, ReferenceStockCensus, ReferenceStockRow,
};
pub use ecoregions::{
    ForestDomainCensus, MODEL as FOREST_DOMAIN_MODEL, RegionCensus, RegionalThinning,
};
pub use prescription::{AgeRange, ForestPrescription, Marking};
pub use stand_selection::{OldestFirst, StandAllocation, StandDecision, StandStatus};
#[path = "community/recruitment.rs"]
mod recruitment;
pub use recruitment::{EstablishmentOutcome, RecruitmentCounts, RecruitmentResult};
#[path = "community/demography.rs"]
mod demography;
pub use demography::{
    CensusResult, DEMOGRAPHY_MODEL, DeadTissues, PaidCrop, census_survivor, survives,
};
#[path = "community/fauna.rs"]
mod fauna;
pub use fauna::{AnimalPopulation, FAUNA_MODEL, HabitatCensus, SeedCarriageResult};
#[path = "soil/litter.rs"]
mod litter;
pub use litter::{LITTER_MODEL, LeafDecay, LeafLitter};
#[path = "soil/topographic_runoff.rs"]
mod topographic_runoff;
pub use topographic_runoff::{TOPOGRAPHIC_RUNOFF_MODEL, TopographicRunoff};
#[path = "kernel/process.rs"]
mod process;
pub use process::{
    ConservedQuantity, EXTENSION_INTERFACE_MODEL, ExtensionSpec, Process, ProcessClock,
    ProcessContext, ProcessDescriptor, ProcessFactory, ProcessPhase, ProcessRegistry,
    ProcessWindow, StateField,
};
#[path = "kernel/builtin_processes.rs"]
mod builtin_processes;
pub use builtin_processes::{
    ALLOMETRIC_TURNOVER_PROCESS, CORE_CANOPY_GROWTH_PROCESS, CORE_HYDROLOGY_PROCESS,
};
#[path = "community/cohort_landscape.rs"]
mod cohort_landscape;
pub use cohort_landscape::{
    COHORT_PRODUCTION_MODEL, CohortLandscapeConfig, CohortLandscapeState, InitialLandscapeCohort,
    InitialSeedlings, LandscapeCohort, LandscapeGrid, LandscapeIntervention, LandscapeLayout,
    LandscapeRegeneration, LandscapeSoilClass, LandscapeSpecies, LandscapeSpeciesSummary,
    LandscapeTerrain, ProceduralCohortSpec, ProceduralCommunity, REGENERATION_BANK_MODEL,
    RegenerationSpecies, SECONDS_PER_YEAR,
};
#[path = "plant/clonal_sward.rs"]
mod clonal_sward;
pub use clonal_sward::{CLONAL_SWARD_MODEL, ClonalSwardConfig, GroundcoverState};
#[path = "community/germination.rs"]
mod germination;
pub use germination::{AUTONOMOUS_GERMINATION_MODEL, AutonomousGerminationConfig};
#[path = "community/fire.rs"]
mod landscape_fire;
pub use landscape_fire::{
    LANDSCAPE_FIRE_MODEL, LandscapeFireConfig, LandscapeFireProcess, PrescribedBurn,
};
#[path = "community/wind.rs"]
mod landscape_wind;
pub use landscape_wind::{
    LANDSCAPE_WIND_MODEL, LandscapeWindConfig, LandscapeWindProcess, PrescribedStorm,
};
#[path = "community/harvest.rs"]
mod landscape_harvest;
pub use landscape_harvest::{
    HarvestPrescription, LANDSCAPE_HARVEST_MODEL, LandscapeHarvestConfig, LandscapeHarvestProcess,
    ReplantSpec, StandMap, StandRanking,
};
#[path = "eval/baseline_forecast.rs"]
mod baseline_forecast;
pub use baseline_forecast::{BaselineForecast, BaselineForecastRow};
#[path = "plant/physiology.rs"]
mod physiology;
pub use physiology::{
    DEFAULT_WILTING_CAPACITY_FRACTION, PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE,
    WaterEnergyPhysiology, available_energy_w_m2, net_radiation_w_m2,
};
#[path = "community/pollination.rs"]
mod pollination;
pub use pollination::{ExposureStatus, FlowerOutcome, FruitCount, POLLINATION_MODEL};
#[path = "community/dispersal.rs"]
mod dispersal;
pub use dispersal::{DISPERSAL_MODEL, InactiveSeedExport, Landing, SeedBalance, SeedPulse};
#[path = "plant/profile.rs"]
mod profile;
pub use profile::{
    DIRECT_PROFILE_MODEL, DirectLeafProfile, Estimate, LeafHypothesis, LeafProfile, LeafStructure,
    LeafTrial, PROFILE_MODEL, ParameterBasis,
};
#[path = "plant/phenology.rs"]
mod phenology;
pub use phenology::{LeafMovement, PHOTOPERIOD_MODEL, SeasonalTransfer};
#[path = "plant/seasonal_canopy.rs"]
mod seasonal_canopy;
pub use seasonal_canopy::{
    SEASONAL_CANOPY_MODEL, SeasonalCanopyConfig, SeasonalCanopyRule, SeasonalCanopyState,
    SeasonalCanopyTrigger, is_plant_dormant,
};
#[path = "plant/organs.rs"]
mod organs;
pub use organs::{DAILY_ALLOCATION, ORGAN_MODEL, OrganPools};
#[path = "plant/allometric_growth.rs"]
mod allometric_growth;
pub use allometric_growth::{
    AllometricGrowth, AllometricRule, BIOMECHANICAL_GROWTH_MODEL, LeafAreaFromWood,
    SpeciesAllometryRule,
};
#[path = "plant/biology.rs"]
mod biology;
pub use biology::{
    BioState, CROWN_PLASTICITY_MODEL, CrownPlasticity, NITROGEN_LIMITATION_MODEL, NitrogenFixer,
    NitrogenLimitation, PHYSIOLOGICAL_MORTALITY_MODEL, PhysiologicalMortality,
};
#[path = "community/stand.rs"]
mod stand;
pub use stand::{
    ClassSurvival, HeightBand, HeightBasis, PsiiSummary, RecoveredMaterial, RecoveryShares,
    STAND_MODEL, SizeClass, StemFate, StemRemoval, TissueRecovery,
};
#[path = "plant/photoinhibition.rs"]
mod photoinhibition;
pub use photoinhibition::{
    Activity as PsiiActivity, MODEL as PSII_MODEL, Parameters as PsiiParameters, RepairRate,
};
#[path = "environment/point_sky.rs"]
mod point_sky;
pub use point_sky::MODEL as POINT_SKY_MODEL;
#[path = "plant/radial_stem.rs"]
mod radial_stem;
pub use radial_stem::{Axis as RadialAxis, MODEL as RADIAL_MODEL};
#[path = "plant/shoot.rs"]
mod shoot;
pub use shoot::{
    CarbonAdequacy, Leader as ShootLeader, MODEL as SHOOT_MODEL, Response as ShootResponse,
    ShootCarbon, ShootExposure,
};
#[path = "plant/woody_spread.rs"]
mod woody_spread;
pub use woody_spread::WoodySpread;
#[path = "plant/architecture.rs"]
mod architecture;
pub use architecture::{MODEL as WOODY_MODEL, Node as WoodyNode, WoodyStructure};
#[path = "environment/crown.rs"]
mod crown;
pub use crown::diffuse::DiffuseTransmission;
pub use crown::{
    CROWN_MODEL, CrownExposure, CrownLight, CrownProfile, CrownSensor, CrownSurvey, LightExposure,
    LightReading,
};
#[path = "environment/canopy.rs"]
mod canopy;
pub use canopy::{
    CANOPY_MODEL, LAYERED_CANOPY_MODEL, LAYERED_EXTINCTION, PhotonBudget, TWO_LEAF_CANOPY_MODEL,
};
#[path = "soil/nitrogen.rs"]
mod nitrogen;
pub use nitrogen::{
    NITROGEN_MODEL, Nitrogen, NitrogenFlow, NitrogenTransfer, SurfaceNitrogenField, SurfacePools,
};
#[path = "soil/footprint.rs"]
mod footprint;
#[path = "environment/roof.rs"]
mod roof;
pub use footprint::{FOOTPRINT_MODEL, Rect as PlotRect, RootZoneWater, SoilMeshAxes};
pub use roof::{MODEL as ROOF_MODEL, RoofBudget};
#[path = "soil/extraction.rs"]
mod extraction;
pub use extraction::{MODEL as EXTRACTION_MODEL, RootExtractionLimit};
#[path = "soil/surface.rs"]
mod surface;
pub use surface::{SURFACE_MODEL, SurfaceBudget};
#[path = "kernel/calendar.rs"]
mod calendar;
#[path = "management/sightline.rs"]
mod sightline;
#[path = "environment/site_light.rs"]
mod site_light;
#[path = "soil/hydrology.rs"]
mod soil;
#[path = "soil/survey.rs"]
mod soil_survey;
pub use calendar::{
    IllustrativeAppearance, PlantSeasonalAppearance, SEASONAL_APPEARANCE_FORMAT,
    SEASONAL_CALENDAR_MODEL, SeasonalAppearanceReport, SeasonalCalendars, SpeciesCalendar,
};
pub use sightline::{PlantOcclusion, SIGHTLINE_FORMAT, SightlineTarget, TargetVisibility};
pub use site_light::{CrownPaths, SiteLightComponents, SiteLightExposure, SiteSkyView};
pub use soil::{LayerFlux, RootAccess, RootShare, SoilPortion, SoilSample, SoilWaterSnapshot};
pub use soil_survey::{SoilReading, SoilSurvey};
pub const DEMO: &[u8] = include_bytes!("../../../data/living.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Tree,
    Shrub,
    Palm,
    Sunflower,
    Sensitive,
    Bean,
    Grass,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown_survey: Option<Arc<CrownSurvey>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub woody_profile: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cohort: Option<SizeClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_profile: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_zone: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<RootShare>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rooting_depth_m: Option<f64>,
    pub id: PlantId,
    pub form: Form,
    pub east_m: f64,
    pub north_m: f64,
    pub height_m: f64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Impermeable roof with discharge outside the plot.
    PlaceBuilding {
        prism: crate::garden::geometry::Prism,
    },
    Disperse {
        pulse: SeedPulse,
    },
    ShedLeaves {
        plant: PlantId,
        fraction: f64,
    },
    FlushLeaves {
        plant: PlantId,
        max_reserve_mol_c: f64,
    },
    Nitrogen {
        flow: NitrogenFlow,
    },
    Incorporate {
        plant: PlantId,
    },
    Sow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        taxon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leaf_profile: Option<u32>,
        lot: u32,
        form: Form,
        east_m: f64,
        north_m: f64,
        count: u32,
        mol_c_per_seed: f64,
    },
    Establish {
        lot: u32,
        seedling: Seedling,
    },
    CollectSeeds {
        lot: u32,
        count: u32,
    },
    IrrigateArea {
        area: u32,
        volume_m3: f64,
    },
    Irrigate {
        cell: CellId,
        volume_m3: f64,
    },
    /// A cell on the grid where watering was prescribed, independent of bucket size.
    IrrigateFootprint {
        grid: crate::Grid,
        cell: CellId,
        volume_m3: f64,
    },
    Prune {
        plant: PlantId,
        fraction: f64,
    },
    /// Geometric crown pruning (crown lifting, heading, lateral reach trim) with mass conservation.
    PruneCrown {
        plant: PlantId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clearance_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        north_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        east_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        south_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        west_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leaf_remove_fraction: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wood_remove_fraction: Option<f64>,
    },
    Transplant {
        specimen: Box<Planting>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        record: Option<PlantingRecord>,
    },
    ThinStems {
        plant: PlantId,
        stems: u32,
        fate: StemFate,
    },
    Remove {
        plant: PlantId,
    },
    /// Trim clonal groundcover sward and grass plants in `cells` to `target_height_m`.
    MowGround {
        cells: Vec<u32>,
        target_height_m: f64,
        remove_clippings: bool,
    },
    /// Apply decaying organic surface mulch (reduces soil evaporation and weed emergence).
    ApplyMulch {
        cells: Vec<u32>,
        mol_c_per_m2: f64,
    },
    /// Incorporate compost or humus into surface topsoil (increases organic C, organic N,
    /// and effective water-holding capacity when `soil_quality` is active).
    AmendSoil {
        cells: Vec<u32>,
        organic_mol_c_per_m2: f64,
        organic_mg_n_per_m2: u32,
    },
    /// Interactive mid-run silvicultural or disturbance intervention on cohort landscape cells.
    LandscapeManage {
        cells: Vec<u32>,
        intervention: LandscapeIntervention,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at: Tick,
    pub sequence: u32,
    pub action: Action,
}

/// Maternal ancestry and management introductions within a common source scenario.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StockOrigin([u8; 32]);

impl StockOrigin {
    fn offspring(self, mother: PlantId, lot: u32, at: Tick) -> Self {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"ecosim-maternal-origin-v1");
        hash.update(self.0);
        hash.update(mother.0.to_le_bytes());
        hash.update(lot.to_le_bytes());
        hash.update(at.0.to_le_bytes());
        Self(hash.finalize().into())
    }
    fn after(self, event: &Event) -> Result<Self> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"ecosim-management-origin-v1");
        hash.update(self.0);
        // Routing uses permanent destination IDs, independent of input array order.
        let normalized;
        let event = if let Action::Disperse { pulse } = &event.action
            && !pulse.landings.is_sorted_by_key(|b| b.lot)
        {
            let mut pulse = pulse.clone();
            pulse.landings.sort_unstable_by_key(|b| b.lot);
            normalized = Event {
                action: Action::Disperse { pulse },
                at: event.at,
                sequence: event.sequence,
            };
            &normalized
        } else {
            event
        };
        serde_json::to_writer(&mut hash, event)?;
        Ok(Self(hash.finalize().into()))
    }
}

impl Event {
    // Resolve all management at a boundary before allocating its shared resources.
    fn order(&self) -> (i64, bool, u32) {
        let uptake = matches!(
            self.action,
            Action::Nitrogen {
                flow: NitrogenFlow::Uptake { .. }
            }
        );
        (self.at.0, uptake, self.sequence)
    }
}

/// The only status a growth calibration may carry.
pub const GROWTH_CALIBRATION_STATUS: &str = "calibrated_to_local_trees";
/// Fewest trees with paired diameters a calibration may rest on. Chosen, not sourced: one
/// value fitted to a handful of stems mostly records their measurement error.
pub const MIN_CALIBRATION_TREES: u32 = 10;
/// Shortest measured interval, and shortest simulated window, in years. A shorter span
/// annualises part of a season.
pub const MIN_CALIBRATION_YEARS: f64 = 1.0;
/// Largest accepted gap between the simulated and the measured mean rate, as a share of the
/// measured mean. A larger gap means the fit did not converge.
pub const MAX_CALIBRATION_MEAN_GAP: f64 = 0.10;

/// Provenance of site-level growth-pace calibration fitted to local remeasured trees (A6).
/// The fit is in-sample: it has not been scored against trees it did not see.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrowthCalibration {
    pub protocol: String,
    pub status: String,
    pub fitted_trees: u32,
    /// Shortest interval between the paired diameter visits of a fitted tree.
    pub shortest_measured_interval_years: f64,
    /// Length of the simulated window whose mean rate was matched.
    pub simulated_years: f64,
    pub pace_multiplier: f64,
    pub fitted_gross_capacity_umol_co2_m2_s: f64,
    pub mean_observed_cm_per_year: f64,
    pub mean_simulated_cm_per_year: f64,
    pub rmse_cm_per_year: f64,
    pub base_scenario_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note: Option<String>,
}

impl GrowthCalibration {
    fn validate(&self) -> Result<()> {
        if self.protocol.trim().is_empty()
            || self.status != GROWTH_CALIBRATION_STATUS
            || self.fitted_trees < MIN_CALIBRATION_TREES
            || !self.shortest_measured_interval_years.is_finite()
            || self.shortest_measured_interval_years < MIN_CALIBRATION_YEARS
            || !self.simulated_years.is_finite()
            || self.simulated_years < MIN_CALIBRATION_YEARS
            || !positive(self.mean_observed_cm_per_year)
            || (self.mean_simulated_cm_per_year - self.mean_observed_cm_per_year).abs()
                > MAX_CALIBRATION_MEAN_GAP * self.mean_observed_cm_per_year
            || !positive(self.pace_multiplier)
            || !positive(self.fitted_gross_capacity_umol_co2_m2_s)
            || !self.mean_observed_cm_per_year.is_finite()
            || !self.mean_simulated_cm_per_year.is_finite()
            || !self.rmse_cm_per_year.is_finite()
            || self.rmse_cm_per_year < 0.0
            || self.base_scenario_sha256.len() != 64
            || !self
                .base_scenario_sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit())
        {
            return Err(Error::Invalid("growth calibration metadata"));
        }
        Ok(())
    }
}

/// Summary of the project's declared site soil depth, water capacity, and provenance.
#[derive(Clone, Debug, Serialize)]
pub struct SiteSoilSummary {
    pub total_depth_m: Option<f64>,
    pub layer_bottoms_m: Vec<f64>,
    pub mean_capacity_mm: f64,
    pub layer_mean_capacity_mm: Vec<f64>,
    /// Water roots can take from the full profile: the capacity above the wilting point of
    /// the water and energy physiology, or above a declared extraction limit. Equal to the
    /// capacity where neither applies.
    pub mean_plant_available_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    tree_capacity_region: Option<String>,
    establishment: Option<establishment::Establishment>,
    woody_architecture: Option<architecture::Library>,
    forest_domain: Option<ecoregions::ForestDomain>,
    opening_communities: Option<communities::OpeningCommunities>,
    #[serde(default)]
    nursery_stock: Vec<NurseryStock>,
    source_archive_payload_sha256: Option<String>,
    #[serde(default)]
    initial_soil_surveys: Vec<SoilSurvey>,
    #[serde(default)]
    initial_inventories: Vec<InitialInventory>,
    inventory_allometry: Option<crate::allometry::InventoryAllometry>,
    roof_routing: Option<roof::Parameters>,
    topographic_runoff: Option<TopographicRunoff>,
    surface_recession: Option<surface::Parameters>,
    demography: Option<demography::Demography>,
    habitat_movement: Option<fauna::HabitatMovement>,
    pollination: Option<pollination::Pollination>,
    leaf_decay: Option<LeafDecay>,
    topsoil_turnover: Option<soil_turnover::TopsoilTurnover>,
    #[serde(default)]
    soil_quality: Option<soil_quality::SoilQualityConfig>,
    cohort_landscape: Option<CohortLandscapeConfig>,
    landscape_fire: Option<LandscapeFireConfig>,
    landscape_wind: Option<LandscapeWindConfig>,
    landscape_harvest: Option<LandscapeHarvestConfig>,
    wet_weather: Option<wet_weather::Settings>,
    water_energy_physiology: Option<WaterEnergyPhysiology>,
    baseline_forecaster: Option<crate::baselines::InputBaseline>,
    nitrogen_tiles: Option<crate::tiles::Layout>,
    #[serde(default)]
    leaf_profiles: Vec<LeafProfile>,
    #[serde(default)]
    direct_leaf_profiles: Vec<DirectLeafProfile>,
    photoperiod: Option<phenology::Photoperiod>,
    #[serde(default)]
    seasonal_calendars: Option<calendar::SeasonalCalendars>,
    #[serde(default)]
    seasonal_canopy: Option<SeasonalCanopyConfig>,
    #[serde(default)]
    physiological_mortality: Option<biology::PhysiologicalMortality>,
    #[serde(default)]
    nitrogen_limitation: Option<biology::NitrogenLimitation>,
    #[serde(default)]
    crown_plasticity: Option<biology::CrownPlasticity>,
    #[serde(default)]
    clonal_sward: Option<ClonalSwardConfig>,
    #[serde(default)]
    autonomous_germination: Option<AutonomousGerminationConfig>,
    #[serde(default)]
    extensions: Vec<ExtensionSpec>,
    #[serde(default)]
    growth_calibration: Option<GrowthCalibration>,
    physical_soil: Option<footprint::Layout>,
    root_share_grid: Option<crate::Grid>,
    organ_allocation: Option<organs::Allocation>,
    allometric_growth: Option<AllometricGrowth>,
    point_leaf_sky: Option<point_sky::PointSky>,
    crown_light: Option<crown::CrownGrid>,
    canopy_model: Option<canopy::CanopyModel>,
    canopy_grid: Option<crate::Grid>,
    soil_profile: Option<soil::Profile>,
    model: String,
    // Move the decoded fields into Garden once when preparing the shared world.
    environment: Option<crate::garden::Config>,
    step_seconds: i64,
    light_sample_seconds: Option<i64>,
    leaf_response: LeafResponse,
    leaf_m2_per_mol_structural_c: Option<f64>,
    water_m3_per_mol_gross_c: f64,
    growth_fraction: f64,
    plants: Vec<Planting>,
    events: Vec<Event>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seedling {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub woody_profile: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_zone: Option<u32>,
    pub id: PlantId,
    pub height_m: f64,
    pub structural_mol_c: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<RootShare>>,
}
fn zero_u32(value: &u32) -> bool {
    *value == 0
}
fn zero_n(value: &u64) -> bool {
    *value == 0
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SeedParent {
    Individual(PlantId),
    SizeClass(PlantId),
}

#[derive(Clone, Debug, Serialize)]
pub struct Plant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root_limit_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown_survey: Option<Arc<CrownSurvey>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radial_axis: Option<Box<RadialAxis>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub psii: Option<Box<PsiiActivity>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader: Option<Box<ShootLeader>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub woody_profile: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opening_class: Option<Box<OpeningClass>>,
    /// Rebuilt from the archived transplant event, like the branch origin of this stock.
    #[serde(skip)]
    pub planting_record: Option<Arc<PlantingRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_parent: Option<SeedParent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_taxon: Option<String>,
    #[serde(skip)]
    pub(crate) stock_origin: StockOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cohort: Option<SizeClass>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub naturally_recruited: bool,
    #[serde(skip)]
    effective_leaf_response: LeafCurve,
    #[serde(skip)]
    profile_leaf_m2_per_mol_c: Option<f64>,
    #[serde(skip)]
    canopy_cell: CellId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground_up_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_profile: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_zone: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rooting_depth_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bio_state: Option<BioState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organs: Option<OrganPools>,
    #[serde(skip_serializing_if = "zero_n")]
    pub tracked_mg_n: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_lot: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub root_access: Vec<RootAccess>,
    pub planted_at: Tick,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_net_before_construction_mol_c: Option<f64>,
    initial_height_m: f64,
    initial_structural_mol_c: f64,
    pub id: PlantId,
    pub form: Form,
    pub east_m: f64,
    pub north_m: f64,
    pub cell: CellId,
    pub height_m: f64,
    pub leaf_area_m2: f64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
    /// Time-weighted representative horizontal leaf-plane PPFD for the previous step.
    /// Absent before the first step or when the plant had no leaves during that interval.
    pub sampled_ppfd: Option<f64>,
    pub last_water_fraction: Option<f64>,
    pub received_m3: f64,
    pub unmet_m3: f64,
    pub unmet_respiration_mol_c: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Budget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wet_weather: Option<WetWeatherBudget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roof_water: Option<RoofBudget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_water: Option<SurfaceBudget>,
    pub rain_m3: f64,
    pub irrigation_m3: f64,
    pub transpiration_m3: f64,
    /// Evaporation from exposed surface soil. Present under water-energy physiology.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soil_evaporation_m3: Option<f64>,
    pub drainage_m3: f64,
    pub assimilation_mol_c: f64,
    pub respiration_mol_c: f64,
    pub harvest_mol_c: f64,
    pub imported_mol_c: f64,
    pub water_residual_m3: f64,
    pub carbon_residual_mol_c: f64,
}
/// A sown batch is keyed by its persistent, scenario-local lot ID.
#[derive(Clone, Debug, Serialize)]
pub struct SeedLot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    #[serde(skip)]
    stock_origin: StockOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maternal_plant: Option<PlantId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maternal_class: Option<PlantId>,
    #[serde(skip_serializing_if = "zero_u32")]
    pub mg_n_per_seed: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_lot: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landed_at: Option<Tick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_profile: Option<u32>,
    pub form: Form,
    pub sown_at: Tick,
    pub east_m: f64,
    pub north_m: f64,
    pub cell: CellId,
    pub count: u32,
    pub mol_c_per_seed: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub construction: Vec<Construction>,
    #[serde(skip)]
    stem_flows: stand::StemFlows,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recruitment: Vec<RecruitmentResult>,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub pending_pollination: std::collections::BTreeSet<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub survival_censuses: Vec<CensusResult>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stem_removals: Vec<StemRemoval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered_material: Option<RecoveredMaterial>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seed_crops: Vec<PaidCrop>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seed_carriages: Vec<SeedCarriageResult>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fauna: BTreeMap<u32, AnimalPopulation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flower_outcomes: Vec<FlowerOutcome>,
    #[serde(skip_serializing_if = "SeedBalance::empty")]
    pub seed_budget: SeedBalance,
    /// Autonomous transfers at this boundary. User management has a separate event log.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seasonal_transfers: Vec<SeasonalTransfer>,
    /// Authoritative slab-major water volumes when physical rooting zones are enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical_water_m3: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photons: Option<PhotonBudget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crown_light: Option<CrownLight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nitrogen: Option<Nitrogen>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub seed_lots: BTreeMap<u32, SeedLot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layer_fluxes: Vec<LayerFlux>,
    /// Lightweight landscape cohort state advanced on its own process clock.
    /// Shared via `Arc` across intermediate sub-daily steps with zero copying.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cohort_landscape: Option<Arc<CohortLandscapeState>>,
    /// Per-cell clonal herbaceous groundcover and surface organic mulch layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groundcover: Option<Arc<GroundcoverState>>,
    /// Auxiliary state owned by registered processes, keyed by process ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub process_states: BTreeMap<String, serde_json::Value>,
    pub at: Tick,
    pub plants: Vec<Plant>,
    pub soil_m3: Vec<f64>,
    pub budget: Budget,
}
impl State {
    /// Record stem deaths caused by a cohort or plant mortality process so `ConservedQuantity::Stems`
    /// closes accurately across built-in and extension processes.
    pub fn record_stem_deaths(&mut self, deaths: u64) {
        self.stem_flows.census_deaths += deaths;
    }

    pub fn total_soil_water_m3(&self) -> f64 {
        let site: f64 = self
            .physical_water_m3
            .as_ref()
            .unwrap_or(&self.soil_m3)
            .iter()
            .sum();
        site + self
            .cohort_landscape
            .as_ref()
            .map_or(0., |l| l.total_soil_water_m3)
    }
    pub fn total_living_stems(&self) -> u64 {
        self.plants
            .iter()
            .map(|p| u64::from(p.stems()))
            .sum::<u64>()
            + self
                .cohort_landscape
                .as_ref()
                .map_or(0, |l| l.total_stems + l.total_seedlings)
    }
    pub fn stored_carbon_mol(&self) -> f64 {
        let site: f64 = self
            .plants
            .iter()
            .map(|p| p.structural_mol_c + p.reserve_mol_c)
            .chain(
                self.seed_lots
                    .values()
                    .map(|lot| f64::from(lot.count) * lot.mol_c_per_seed),
            )
            .chain(
                self.nitrogen
                    .iter()
                    .flat_map(|n| n.surface.values().map(SurfacePools::stored_carbon_mol)),
            )
            .sum();
        site + self
            .cohort_landscape
            .as_ref()
            .map_or(0., |l| l.total_carbon_mol_c())
            + self
                .groundcover
                .as_ref()
                .map_or(0., |g| g.total_biomass_mol_c() + g.total_mulch_mol_c())
    }
}
impl Planting {
    fn instantiate(
        &self,
        g: &Garden,
        scenario: &Scenario,
        layer_bottoms_m: &[f64],
        at: Tick,
        census: Option<&InitialPools>,
    ) -> Result<Plant> {
        let layers = layer_bottoms_m.len().max(1);
        let p = self;
        let cell = scenario
            .forest_cell(g, p.east_m, p.north_m)
            .ok_or(Error::Invalid("plant outside active growing area"))?;
        if !positive(p.structural_mol_c)
            || !positive(p.height_m)
            || !p.reserve_mol_c.is_finite()
            || p.reserve_mol_c < 0.
        {
            return Err(Error::Invalid("plant pools or dimensions"));
        }
        let root_access = match (&scenario.physical_soil, p.root_zone) {
            (Some(layout), Some(zone))
                if p.roots.is_none()
                    && p.rooting_depth_m.is_none()
                    && layout.contains_point(zone, p.east_m, p.north_m) =>
            {
                vec![]
            }
            (None, None) => {
                if let Some(depth_m) = p.rooting_depth_m {
                    if p.roots.is_some() {
                        return Err(Error::Invalid(
                            "plant cannot specify both roots and rooting_depth_m",
                        ));
                    }
                    soil::resolve_rooting_depth(
                        depth_m,
                        [Metres(p.east_m), Metres(p.north_m)],
                        g.grid(),
                        layer_bottoms_m,
                    )?
                } else {
                    let source = scenario.root_share_grid.as_ref().unwrap_or(g.grid());
                    soil::resolve_roots(
                        &p.roots,
                        [Metres(p.east_m), Metres(p.north_m)],
                        source,
                        g.grid(),
                        layers,
                    )?
                }
            }
            _ => {
                return Err(Error::Invalid(
                    "plant needs one valid root representation and stem within zone",
                ));
            }
        };
        if let Some(c) = &p.cohort {
            c.validate(p, scenario, at, g.grid())?;
        }
        let (organs, initial_structural) = match census {
            Some(c) => {
                let organs = OrganPools::from_amounts(c.leaf_mol_c, c.wood_mol_c, c.root_mol_c)?;
                let total = organs.total();
                (Some(organs), total)
            }
            None => (
                scenario
                    .organ_allocation
                    .as_ref()
                    .map(|a| a.initialize(p.structural_mol_c))
                    .transpose()?,
                p.structural_mol_c,
            ),
        };
        scenario.check_woody_profile(p.woody_profile, p.form, p.cohort.is_some())?;
        if let Some(survey) = &p.crown_survey {
            survey.validate(p.form, p.cohort.is_some(), p.height_m)?;
            let bounds = survey.bounds(p.east_m, p.north_m)?;
            if let Some(grid) = &scenario.crown_light {
                grid.on_plot(bounds)?;
            }
        }
        let (effective_leaf_response, profile_leaf_m2_per_mol_c) =
            scenario.resolve_leaf(p.leaf_profile, p.form)?;
        let mut plant = Plant {
            root_limit_m: scenario
                .establishment
                .as_ref()
                .and_then(|e| e.roots.as_ref())
                .and(p.rooting_depth_m),
            crown_survey: p.crown_survey.clone(),
            radial_axis: scenario
                .woody_architecture
                .as_ref()
                .map(|lib| lib.radial_axis(p))
                .transpose()?
                .flatten()
                .map(Box::new),
            psii: scenario
                .psii_parameters(p.leaf_profile)
                .map(PsiiActivity::new),
            woody_profile: p.woody_profile,
            leader: scenario
                .woody_architecture
                .as_ref()
                .and_then(|l| l.leader(p))
                .map(Box::new),
            opening_class: None,
            planting_record: None,
            seed_parent: None,
            seed_taxon: None,
            stock_origin: StockOrigin::default(),
            canopy_cell: match &scenario.canopy_grid {
                Some(grid) => grid
                    .locate(Metres(p.east_m), Metres(p.north_m))
                    .ok_or(Error::Invalid("stem outside canopy grid"))?,
                None => cell,
            },
            cohort: p.cohort.clone(),
            naturally_recruited: false,
            ground_up_m: g
                .geometry()
                .and_then(|geo| geo.terrain.as_ref())
                .and_then(|t| t.elevation(p.east_m, p.north_m)),
            leaf_profile: p.leaf_profile,
            effective_leaf_response,
            profile_leaf_m2_per_mol_c,
            root_zone: p.root_zone,
            rooting_depth_m: p.rooting_depth_m,
            bio_state: scenario.uses_bio_state().then(BioState::opening),
            organs,
            tracked_mg_n: 0,
            seed_lot: None,
            root_access,
            planted_at: at,
            daily_net_before_construction_mol_c: scenario
                .organ_allocation
                .as_ref()
                .and_then(|a| a.timing.as_ref())
                .map(|_| 0.),
            initial_height_m: p.height_m,
            initial_structural_mol_c: initial_structural,
            id: p.id,
            form: p.form,
            east_m: p.east_m,
            north_m: p.north_m,
            cell,
            height_m: p.height_m,
            leaf_area_m2: 0.,
            structural_mol_c: initial_structural,
            reserve_mol_c: census.map_or(p.reserve_mol_c, |c| c.reserve_mol_c),
            sampled_ppfd: None,
            last_water_fraction: None,
            received_m3: 0.,
            unmet_m3: 0.,
            unmet_respiration_mol_c: 0.,
        };
        scenario.dimensions(&mut plant)?;
        if let Some(e) = &scenario.establishment {
            e.apply(&mut plant, at, g.grid(), layer_bottoms_m)?;
        }
        if !positive(plant.leaf_area_m2)
            && !plant
                .organs
                .as_ref()
                .is_some_and(|o| o.leaf_mol_c == 0. && plant.leaf_area_m2 == 0.)
        {
            return Err(Error::Invalid("initial leaf area"));
        }
        Ok(plant)
    }
}
impl Scenario {
    fn seed_lot_ids(&self, events: &[Event]) -> Result<std::collections::BTreeSet<u32>> {
        if let Some(d) = &self.demography {
            d.check_source_ranges()?;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut add = |id| {
            if ids.insert(id) {
                Ok(())
            } else {
                Err(Error::Invalid("reused seed lot identity"))
            }
        };
        for id in self
            .demography
            .iter()
            .flat_map(|d| d.crop_lots())
            .chain(self.habitat_movement.iter().flat_map(|h| h.carried_lots()))
        {
            add(id)?;
        }
        for e in events {
            match &e.action {
                Action::Sow { lot, .. } => add(*lot)?,
                Action::Disperse { pulse } => {
                    for b in &pulse.landings {
                        add(b.lot)?;
                    }
                }
                _ => {}
            }
        }
        Ok(ids)
    }
    fn uses_bio_state(&self) -> bool {
        self.allometric_growth.is_some()
            || self.physiological_mortality.is_some()
            || self.nitrogen_limitation.is_some()
            || self.crown_plasticity.is_some()
    }
    fn scaled_height(&self, p: &Plant) -> f64 {
        let base = match &self.allometric_growth {
            Some(model) => model.scaled_height(p),
            None => p.height_basis().scaled_height(),
        };
        if let Some(cp) = &self.crown_plasticity {
            // Photomorphic shade-avoidance elongation acts only on new apical height growth
            // above the already-lignified opening trunk (`p.initial_height_m`).
            let growth = (base - p.initial_height_m).max(0.0);
            let scaled = if growth > 0.0 {
                p.initial_height_m + growth * cp.slenderness_factor(p)
            } else {
                base
            };
            match &self.allometric_growth {
                Some(model) => scaled.min(model.rule_for(p.form, p.leaf_profile).max_height_m),
                None => scaled,
            }
        } else {
            base
        }
    }
    fn dimensions(&self, p: &mut Plant) -> Result<()> {
        let height = self.scaled_height(p);
        if let Some(model) = &self.organ_allocation {
            model.dimensions(p, height)?;
        } else {
            p.height_m = height;
            p.leaf_area_m2 = p.structural_mol_c
                * self
                    .leaf_m2_per_mol_structural_c
                    .ok_or(Error::Invalid("missing structural leaf area ratio"))?;
        }
        if let Some(psii) = &mut p.psii {
            psii.foliage(p.leaf_area_m2 > 0.);
        }
        if let Some(tip) = p.woody_tip() {
            p.height_m = tip[2];
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Construction {
    pub at: Tick,
    pub prism: crate::garden::geometry::Prism,
    /// Gross plot rain already received when the building became active.
    pub prior_rain_m3: f64,
}
struct SitePhase {
    garden: Arc<Garden>,
    roof: roof::RainField,
}
struct World {
    has_photoinhibition: bool,
    shoot_forcing_resolved: bool,
    extra_light_samples: u64,
    replay_budget: ReplayBudget,
    extraction: Option<extraction::Extraction>,
    roof_rain: Option<roof::RainField>,
    topographic_runoff: Option<topographic_runoff::PreparedRunoff>,
    surface: Option<surface::Surface>,
    nitrogen_tiles: Option<crate::tiles::TileMap>,
    soil_property_grid: crate::Grid,
    soil_assignments: soil_survey::Assignments,
    mesh: Option<footprint::Mesh>,
    cell_count: usize,
    bottoms_m: Vec<f64>,
    soil_texture: Option<String>,
    soil_source: Option<String>,
    source: String,
    garden: Arc<Garden>,
    scenario: Scenario,
    capacity: Vec<f64>,
    area: f64,
    origin: Arc<State>,
}
#[derive(Clone)]
pub struct Run {
    sites: Arc<BTreeMap<i64, SitePhase>>,
    world: Arc<World>,
    processes: Arc<[Arc<dyn Process>]>,
    strict_process_guards: bool,
    events: Arc<[Event]>,
    current: Arc<State>,
    checkpoints: BTreeMap<i64, checkpoints::Checkpoint>,
    pinned_checkpoints: BTreeMap<i64, checkpoints::Checkpoint>,
    tip_checkpoint: Option<(Tick, checkpoints::Checkpoint)>,
    checkpoint_spacing_s: i64,
    fork_state: Option<Arc<State>>,
    carbon_series: BTreeMap<i64, f64>,
    input_hash: String,
    tip: Tick,
    parent: Option<(Tick, String)>,
    // Provenance follows the event schedule and ancestry, independently of the time cursor.
    manifest: std::sync::OnceLock<String>,
}
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.
}
const MAX_OPENING_PLANTS: usize = 1024;
impl Run {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        Self::from_json_with_budget_and_registry(
            bytes,
            ReplayBudget::from_environment()?,
            &ProcessRegistry::new(),
            || false,
        )
    }
    /// Open a scenario that may declare `"extensions": [...]` resolved through `registry`.
    pub fn from_json_with_registry(bytes: &[u8], registry: &ProcessRegistry) -> Result<Self> {
        Self::from_json_with_budget_and_registry(
            bytes,
            ReplayBudget::from_environment()?,
            registry,
            || false,
        )
    }
    /// Open a scenario with an explicit host budget, also used by derived branches.
    pub fn from_json_with_budget(
        bytes: &[u8],
        budget: ReplayBudget,
        cancel: impl FnMut() -> bool,
    ) -> Result<Self> {
        Self::from_json_with_budget_and_registry(bytes, budget, &ProcessRegistry::new(), cancel)
    }
    /// Open a scenario with an explicit host budget and extension `ProcessRegistry`.
    pub fn from_json_with_budget_and_registry(
        bytes: &[u8],
        budget: ReplayBudget,
        registry: &ProcessRegistry,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<Self> {
        let cancelled = &mut cancel;
        if bytes.len() > crate::garden::MAX_SCENARIO_BYTES {
            return Err(Error::Invalid("living input byte limit"));
        }
        let mut s: Scenario = serde_json::from_slice(bytes)?;
        if s.source_archive_payload_sha256
            .as_ref()
            .is_some_and(|v| v.len() != 64 || !v.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(Error::Invalid("source archive payload SHA-256"));
        }
        if s.model != MODEL
            || s.organ_allocation.is_some() == s.leaf_m2_per_mol_structural_c.is_some()
        {
            return Err(Error::Unsupported);
        }
        if let Some(decay) = &s.leaf_decay {
            if s.organ_allocation.is_none() {
                return Err(Error::Invalid("leaf decay requires organ pools"));
            }
            decay.validate()?;
        }
        if let Some(photo) = &s.photoperiod {
            if s.organ_allocation.is_none() {
                return Err(Error::Invalid("photoperiod requires organ pools"));
            }
            photo.validate()?;
        }
        if let Some(calendars) = &s.seasonal_calendars {
            calendars.validate()?;
        }
        if let Some(seasonal) = &s.seasonal_canopy {
            seasonal.validate(s.organ_allocation.is_some())?;
        }
        if let Some(cal) = &s.growth_calibration {
            cal.validate()?;
        }
        if let Some(model) = &s.organ_allocation {
            model.validate(s.step_seconds)?;
        }
        if let Some(model) = &s.allometric_growth {
            model.validate(s.organ_allocation.is_some())?;
        }
        let mut g = Garden::from_config(
            s.environment
                .take()
                .ok_or(Error::Invalid("missing garden environment"))?,
        )?;
        if let Some(domain) = &mut s.forest_domain {
            domain.prepare(g.grid())?;
        }
        if let Some(map) = &mut s.opening_communities {
            map.install(
                &g,
                s.forest_domain.as_ref(),
                &s.nursery_stock,
                &mut s.plants,
                cancelled,
            )?;
        }
        if let Some(grid) = &s.root_share_grid {
            grid.cells()?;
            if s.soil_profile.is_none() || s.physical_soil.is_some() || !grid.same_extent(g.grid())
            {
                return Err(Error::Invalid(
                    "root share grid requires layered cell roots over the same plot",
                ));
            }
        }
        if let Some(crown) = &mut s.crown_light {
            crown.refinements.sort_unstable_by_key(|r| r.cell.0);
        }
        if let Some(crown) = &s.crown_light {
            crown.validate(&s, g.grid())?;
            if crown.directional {
                if !crown.refinements.is_empty() || g.has_sloped_terrain() {
                    return Err(Error::Invalid(
                        "directional crowns require a uniform grid and level terrain",
                    ));
                }
                g.check_directional_forcing()?;
            }
        }
        if let Some(sky) = &s.point_leaf_sky {
            sky.validate(&s, &g)?;
        }
        if let Some(grid) = &s.canopy_grid {
            grid.cells()?;
            if s.canopy_model.is_none()
                || !grid.same_extent(g.grid())
                || !positive(grid.width_m.0.powi(2))
            {
                return Err(Error::Invalid(
                    "canopy grid requires horizontal canopy over the same plot",
                ));
            }
        }
        let max_step = if s.cohort_landscape.is_some()
            && s.plants.is_empty()
            && s.organ_allocation.is_none()
            && s.photoperiod.is_none()
            && s.demography.is_none()
            && s.habitat_movement.is_none()
            && s.pollination.is_none()
            && s.crown_light.is_none()
            && s.surface_recession.is_none()
            && s.events
                .iter()
                .all(|e| matches!(e.action, Action::LandscapeManage { .. }))
        {
            cohort_landscape::MAX_STEP_SECONDS
        } else {
            86400
        };
        if !(2..=max_step).contains(&s.step_seconds)
            || s.light_sample_seconds
                .is_some_and(|t| !(1..=s.step_seconds).contains(&t))
            || !g.compatible_steps(s.step_seconds, s.light_sample_seconds.is_some())
            || (!g.is_unbounded() && (g.end_exclusive().0 - g.start().0) / s.step_seconds > 100_000)
            || s.plants.len() > MAX_OPENING_PLANTS
            || s.events.len() > 16384
            || s.leaf_m2_per_mol_structural_c.is_some_and(|v| !positive(v))
            || !positive(s.water_m3_per_mol_gross_c)
            || !(0.0..=1.).contains(&s.growth_fraction)
        {
            return Err(Error::Invalid(
                "living scenario bounds or forcing alignment",
            ));
        }
        if let Some(landscape) = &s.cohort_landscape {
            landscape.validate(s.step_seconds)?;
            if !landscape.inventory_plots.is_empty()
                && (s
                    .landscape_fire
                    .as_ref()
                    .is_some_and(|f| f.max_fire_cells > 1)
                    || s.landscape_wind
                        .as_ref()
                        .is_some_and(|w| w.max_event_cells > 1)
                    || s.landscape_harvest.as_ref().is_some_and(|h| {
                        !matches!(
                            h.stand_map,
                            landscape_harvest::StandMap::Blocks {
                                stand_width_cells: 1,
                                stand_height_cells: 1
                            }
                        ) || h
                            .prescriptions
                            .iter()
                            .any(|p| p.adjacency_green_up_years > 0)
                    }))
            {
                return Err(Error::Invalid(
                    "independent inventory plots cannot use spatial disturbance or harvest adjacency",
                ));
            }
            if let Some(fire) = &s.landscape_fire {
                fire.validate(landscape, s.step_seconds)?;
            }
            if let Some(wind) = &s.landscape_wind {
                wind.validate(landscape, s.step_seconds)?;
            }
            if let Some(harvest) = &s.landscape_harvest {
                harvest.validate(landscape, s.step_seconds)?;
            }
        } else if s.landscape_fire.is_some()
            || s.landscape_wind.is_some()
            || s.landscape_harvest.is_some()
        {
            return Err(Error::Invalid(
                "landscape disturbance and harvest processes require cohort_landscape",
            ));
        }
        if let Some(model) = &s.wet_weather {
            model.validate(&s)?;
        }
        if let Some(phys) = &s.water_energy_physiology {
            phys.validate()?;
            if !g.has_air_throughout() {
                return Err(Error::Invalid(
                    "water-energy physiology requires air temperature and humidity in every forcing interval",
                ));
            }
        }
        if let Some(mort) = &s.physiological_mortality {
            mort.validate()?;
        }
        if let Some(nlim) = &s.nitrogen_limitation {
            nlim.validate()?;
        }
        if let Some(cp) = &s.crown_plasticity {
            cp.validate()?;
        }
        if let Some(cs) = &s.clonal_sward {
            cs.validate(g.grid().cells()?)?;
        }
        if let Some(sq) = &s.soil_quality {
            sq.validate()?;
        }
        if let Some(ag) = &s.autonomous_germination {
            ag.validate()?;
        }
        if let Some(baseline) = &s.baseline_forecaster {
            baseline.validate()?;
        }
        s.leaf_response.evaluate(0.)?;
        if let Some(library) = &s.woody_architecture {
            library.validate(&s)?;
        }
        s.leaf_profiles.sort_by_key(|p| p.id);
        if s.leaf_profiles.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(Error::Invalid("duplicate leaf profile ID"));
        }
        for profile in &s.leaf_profiles {
            profile.response()?;
        }
        s.direct_leaf_profiles.sort_by_key(|p| p.id);
        if s.direct_leaf_profiles
            .windows(2)
            .any(|p| p[0].id == p[1].id)
        {
            return Err(Error::Invalid("duplicate direct leaf profile ID"));
        }
        for p in &s.direct_leaf_profiles {
            if s.leaf_profiles
                .binary_search_by_key(&p.id, |q| q.id)
                .is_ok()
            {
                return Err(Error::Invalid(
                    "leaf profile IDs must be unique across both sources",
                ));
            }
            p.effective_response()?;
        }
        for structure in s
            .leaf_profiles
            .iter()
            .filter_map(|p| p.structure.as_ref())
            .chain(
                s.direct_leaf_profiles
                    .iter()
                    .filter_map(|p| p.structure.as_ref()),
            )
        {
            if s.organ_allocation.is_none() {
                return Err(Error::Invalid(
                    "leaf structure requires foliage carbon pools",
                ));
            }
            structure.validate()?;
        }
        for params in s
            .leaf_profiles
            .iter()
            .filter_map(|p| p.photoinhibition.as_ref())
            .chain(
                s.direct_leaf_profiles
                    .iter()
                    .filter_map(|p| p.photoinhibition.as_ref()),
            )
        {
            params.validate()?;
        }
        s.plants.sort_by_key(|p| p.id);
        if s.plants.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(Error::Invalid("duplicate plant ID"));
        }
        if let Some(model) = &s.inventory_allometry {
            model.validate()?;
        }
        let area = g.grid().width_m.0.powi(2);
        let soil_property_grid = g.grid().clone();
        let routes = s
            .roof_routing
            .as_ref()
            .map(|p| p.routes(g.grid(), g.geometry()))
            .transpose()?;
        let (depth, cap) = g.initial_soil();
        let surface = s
            .surface_recession
            .as_ref()
            .map(|p| p.prepare(cap, s.soil_profile.is_none() && s.physical_soil.is_none()))
            .transpose()?;
        let mut soil_m3: Vec<_> = depth.iter().map(|m| m.0 * area).collect();
        let mut capacity: Vec<_> = cap.iter().map(|m| m.0 * area).collect();
        let opening_nitrogen = s
            .topsoil_turnover
            .as_ref()
            .map(|t| t.initialize(&s, &g))
            .transpose()?;
        if let Some(e) = &s.establishment {
            e.validate(&s)?;
        }
        let (bottoms_m, limit, soil_texture, soil_source) = match s.soil_profile.take() {
            Some(profile) => (
                profile.append(&mut soil_m3, &mut capacity, area, s.physical_soil.is_some())?,
                profile.root_extraction_limit,
                profile.texture,
                profile.source,
            ),
            None => (vec![], None, None, None),
        };
        let layers = bottoms_m.len().max(1);
        s.nursery_stock.sort_by_key(|p| p.id);
        s.validate_nursery(layers)?;
        if !positive(area)
            || capacity.iter().any(|x| !positive(*x))
            || !capacity.iter().sum::<f64>().is_finite()
        {
            return Err(Error::Invalid("soil volume"));
        }
        let soil_assignments = soil_survey::initialize(
            &s.initial_soil_surveys,
            g.grid(),
            &bottoms_m,
            &mut soil_m3,
            &capacity,
        )?;
        if !soil_assignments.is_empty() {
            let n = g.grid().cells()?;
            g.set_surface_grid(g.grid().clone(), &soil_m3[..n], &capacity[..n])?;
        }
        let (mesh, physical_water_m3) = s
            .physical_soil
            .as_ref()
            .map(|layout| {
                footprint::Mesh::build(
                    layout,
                    g.grid(),
                    &bottoms_m,
                    &capacity,
                    &soil_m3,
                    routes.as_ref(),
                )
            })
            .transpose()?
            .unzip();
        let extraction = limit
            .map(|p| {
                p.prepare(
                    &bottoms_m,
                    g.grid().cells()?,
                    area,
                    &capacity,
                    mesh.as_ref(),
                )
            })
            .transpose()?;
        if let Some(target) = s
            .physical_soil
            .as_ref()
            .and_then(|p| p.landscape_grid.as_ref())
        {
            let cells = target.cells()?;
            let m = mesh.as_ref().expect("physical soil constructed");
            soil_m3.resize(cells * layers, 0.);
            capacity.resize(cells * layers, 0.);
            m.project_volumes(physical_water_m3.as_ref().unwrap(), &mut soil_m3, cells);
            m.project_volumes(m.capacities(), &mut capacity, cells);
            g.set_surface_grid(target.clone(), &soil_m3[..cells], &capacity[..cells])?;
        }
        let area = g.grid().width_m.0.powi(2);
        let cell_count = g.grid().cells()?;
        let roof_rain = routes
            .map(|routes| routes.soil_field(g.grid(), mesh.as_ref()))
            .transpose()?;
        let nitrogen_tiles = s
            .nitrogen_tiles
            .as_ref()
            .map(|layout| crate::tiles::TileMap::build(layout, g.grid()))
            .transpose()?;
        let carbon = inventory::validate(&s, g.start())?;
        let mut plants = Vec::new();
        let mut opening_accesses = 0;
        for p in &s.plants {
            let plant = p.instantiate(&g, &s, &bottoms_m, g.start(), carbon.get(&p.id).copied())?;
            soil::count_accesses(&mut opening_accesses, plant.root_access.len())?;
            plants.push(plant);
        }
        inventory_partition::reconcile(&s, &mut plants)?;
        let declared_lots = s.seed_lot_ids(&s.events)?;
        if s.pollination.is_some() || s.demography.is_some() {
            let mut ids: std::collections::BTreeSet<_> = s
                .plants
                .iter()
                .map(|p| p.id)
                .chain(s.events.iter().filter_map(|e| match &e.action {
                    Action::Transplant { specimen, .. } => Some(specimen.id),
                    Action::Establish { seedling, .. } => Some(seedling.id),
                    _ => None,
                }))
                .collect();
            if let Some(d) = &s.demography {
                for id in d.recruits() {
                    if !ids.insert(id) {
                        return Err(Error::Invalid("duplicate recruitment ID"));
                    }
                }
            }
            if let Some(model) = &mut s.pollination {
                model.prepare(
                    g.start(),
                    g.end_exclusive(),
                    &ids,
                    s.habitat_movement.as_ref(),
                )?;
            }
            if let Some(d) = &mut s.demography {
                if s.organ_allocation.is_none() {
                    return Err(Error::Invalid("demography requires organ stocks"));
                }
                d.prepare(
                    &g,
                    s.step_seconds,
                    &ids,
                    s.pollination.as_ref(),
                    &declared_lots,
                )?;
            }
        }
        let fauna = match &mut s.habitat_movement {
            Some(m) => m.prepare(
                g.grid(),
                g.start(),
                g.end_exclusive(),
                s.step_seconds,
                &declared_lots,
                budget,
            )?,
            None => BTreeMap::new(),
        };
        let cohort_landscape = s
            .cohort_landscape
            .as_ref()
            .map(|l| l.initialize(g.start(), cancelled))
            .transpose()?;
        let groundcover = s
            .clonal_sward
            .as_ref()
            .map(|cs| Arc::new(cs.initialize(cell_count, area)));
        let origin = Arc::new(State {
            construction: vec![],
            stem_flows: stand::StemFlows {
                opening: plants.iter().map(|p| u64::from(p.stems())).sum::<u64>()
                    + cohort_landscape
                        .as_ref()
                        .map_or(0, |l| l.total_stems + l.total_seedlings),
                ..Default::default()
            },
            seed_carriages: vec![],
            recruitment: vec![],
            pending_pollination: Default::default(),
            survival_censuses: vec![],
            stem_removals: vec![],
            recovered_material: None,
            seed_crops: vec![],
            fauna,
            flower_outcomes: vec![],
            seed_budget: SeedBalance::default(),
            seasonal_transfers: vec![],
            physical_water_m3,
            crown_light: None,
            photons: (s.canopy_model.is_some() || s.crown_light.is_some())
                .then(PhotonBudget::default),
            nitrogen: opening_nitrogen,
            seed_lots: BTreeMap::new(),
            layer_fluxes: vec![LayerFlux::default(); bottoms_m.len()],
            cohort_landscape,
            groundcover,
            process_states: BTreeMap::new(),
            at: g.start(),
            plants,
            soil_m3,
            budget: Budget {
                roof_water: roof_rain.as_ref().map(|_| RoofBudget::default()),
                ..Budget::default()
            },
        });
        if !origin.stored_carbon_mol().is_finite() {
            return Err(Error::Invalid("initial carbon"));
        }
        let mut events = std::mem::take(&mut s.events);
        events.sort_by_key(Event::order);
        let topographic_runoff = s
            .topographic_runoff
            .clone()
            .map(|cfg| {
                topographic_runoff::PreparedRunoff::build(
                    cfg,
                    g.grid(),
                    g.geometry().and_then(|geom| geom.terrain.as_deref()),
                )
            })
            .transpose()?;
        let processes: Arc<[Arc<dyn Process>]> = process::builtin_processes(&s, registry)?.into();
        let mut run = Self {
            sites: Default::default(),
            processes,
            strict_process_guards: false,
            checkpoint_spacing_s: checkpoints::spacing(
                g.start(),
                g.end_exclusive(),
                s.step_seconds,
            ),
            fork_state: None,
            carbon_series: BTreeMap::from([(origin.at.0, origin.stored_carbon_mol())]),
            current: origin.clone(),
            tip: origin.at,
            parent: None,
            manifest: Default::default(),
            world: Arc::new(World {
                has_photoinhibition: s.leaf_profiles.iter().any(|p| p.photoinhibition.is_some())
                    || s.direct_leaf_profiles
                        .iter()
                        .any(|p| p.photoinhibition.is_some()),
                shoot_forcing_resolved: !s
                    .woody_architecture
                    .as_ref()
                    .is_some_and(|l| l.has_response())
                    || g.check_directional_forcing().is_ok(),
                extra_light_samples: s
                    .light_sample_seconds
                    .map_or(0, |sample| g.extra_light_samples(s.step_seconds, sample)),
                replay_budget: budget,
                extraction,
                roof_rain,
                topographic_runoff,
                surface,
                nitrogen_tiles,
                soil_property_grid,
                soil_assignments,
                mesh,
                cell_count,
                bottoms_m,
                soil_texture,
                soil_source,
                source: std::str::from_utf8(bytes)
                    .map_err(|_| Error::Invalid("scenario UTF-8"))?
                    .to_owned(),
                garden: Arc::new(g),
                scenario: s,
                capacity,
                area,
                origin,
            }),
            events: events.into(),
            checkpoints: BTreeMap::new(),
            pinned_checkpoints: BTreeMap::new(),
            tip_checkpoint: None,
            input_hash: checksum(bytes),
        };
        run.sites = run.prepare_construction(&run.events, cancelled)?;
        run.validate_events(cancelled)?;
        Ok(run)
    }
    pub fn garden(&self) -> &Garden {
        self.garden_at(self.current.at)
    }
    pub fn garden_at(&self, at: Tick) -> &Garden {
        self.sites
            .range(..=at.0)
            .next_back()
            .map_or(&self.world.garden, |(_, site)| &site.garden)
    }
    pub fn replay_budget(&self) -> ReplayBudget {
        self.world.replay_budget
    }
    pub fn has_topographic_runoff(&self) -> bool {
        self.world.topographic_runoff.is_some()
            || self
                .world
                .scenario
                .cohort_landscape
                .as_ref()
                .and_then(|c| c.terrain.as_ref())
                .is_some_and(|t| t.surface_runoff_fraction > 0.0)
    }
    pub fn cohort_landscape_config(&self) -> Option<&CohortLandscapeConfig> {
        self.world.scenario.cohort_landscape.as_ref()
    }
    pub fn has_landscape_fire(&self) -> bool {
        self.world.scenario.landscape_fire.is_some()
    }
    pub fn has_landscape_wind(&self) -> bool {
        self.world.scenario.landscape_wind.is_some()
    }
    pub fn has_landscape_harvest(&self) -> bool {
        self.world.scenario.landscape_harvest.is_some()
    }
    /// Southwest-first active-cell mask from `forest-ecoregions`, if declared.
    pub fn active_cell_mask(&self) -> Option<Vec<bool>> {
        let domain = self.world.scenario.forest_domain.as_ref()?;
        let n = domain.grid.cells().ok()?;
        let mut mask = Vec::with_capacity(n);
        for cell in 0..n {
            mask.push(domain.active(CellId(cell as u32)));
        }
        Some(mask)
    }
    /// Surface-layer soil water holding capacity (m) per SW-first cell.
    pub fn surface_capacity_m(&self) -> Vec<f64> {
        let n = self.world.cell_count.min(self.world.capacity.len());
        let area = self.world.area.max(1e-12);
        self.world.capacity[..n].iter().map(|v| v / area).collect()
    }
    /// Effective surface-layer soil water holding capacity (m) per SW-first cell, including
    /// any organic-matter capacity bonus when `soil_quality` is active.
    pub fn effective_surface_capacity_m(&self) -> Vec<f64> {
        let n = self.world.cell_count.min(self.world.capacity.len());
        let area = self.world.area.max(1e-12);
        (0..n)
            .map(|cell| {
                soil_quality::effective_surface_capacity_m3(&self.world, &self.current, cell) / area
            })
            .collect()
    }
    /// Current per-cell active topsoil organic carbon (`mol C / m²`) and organic nitrogen
    /// (`mg N / m²`) in SW-first cell order.
    pub fn surface_active_topsoil_m2(&self) -> (Vec<f64>, Vec<f64>) {
        let n = self.world.cell_count;
        let area = self.world.area.max(1e-12);
        let mut c_m2 = vec![0.0_f64; n];
        let mut n_m2 = vec![0.0_f64; n];
        if let Some(nitro) = &self.current.nitrogen {
            for (&cell_id, pool) in &nitro.surface {
                let idx = cell_id as usize;
                if idx < n
                    && let Some(soil) = &pool.active_topsoil
                {
                    c_m2[idx] = soil.active_mol_c / area;
                    n_m2[idx] = soil.organic_mg_n as f64 / area;
                }
            }
        }
        (c_m2, n_m2)
    }
    /// Resolved soil mineral texture identifier (`sand`, `sandy_loam`, `loam`, `silt_loam`,
    /// `clay_loam`, `clay`), if declared on `soil_quality` or `soil_profile`.
    pub fn soil_texture(&self) -> Option<&str> {
        self.world
            .scenario
            .soil_quality
            .as_ref()
            .and_then(|q| q.texture.as_deref())
            .or(self.world.soil_texture.as_deref())
    }
    /// Initial surface-layer soil water depth (m) per SW-first cell at `t = 0`.
    pub fn initial_surface_water_m(&self) -> Vec<f64> {
        let n = self.world.cell_count.min(self.world.origin.soil_m3.len());
        let area = self.world.area.max(1e-12);
        self.world.origin.soil_m3[..n]
            .iter()
            .map(|v| v / area)
            .collect()
    }
    /// Share the immutable site and forcing with independent observation readers.
    pub fn shared_garden(&self) -> Arc<Garden> {
        self.sites
            .range(..=self.current.at.0)
            .next_back()
            .map_or_else(|| self.world.garden.clone(), |(_, s)| s.garden.clone())
    }
    pub fn surface_water_source(&self) -> Option<&str> {
        self.world
            .scenario
            .surface_recession
            .as_ref()
            .map(|p| p.provenance.as_str())
    }
    pub fn soil_property_grid(&self) -> &crate::Grid {
        &self.world.soil_property_grid
    }
    pub fn horizontal_canopy_grid(&self) -> Option<&crate::Grid> {
        let s = &self.world.scenario;
        s.canopy_model
            .as_ref()
            .map(|_| s.canopy_grid.as_ref().unwrap_or(self.garden().grid()))
    }
    pub fn physical_soil_axes(&self) -> Option<&SoilMeshAxes> {
        self.world.mesh.as_ref().map(|m| &m.axes)
    }
    pub fn has_organ_allocation(&self) -> bool {
        self.world.scenario.organ_allocation.is_some()
    }
    pub fn layer_bottoms_m(&self) -> &[f64] {
        &self.world.bottoms_m
    }
    pub fn seasonal_canopy(&self) -> Option<&SeasonalCanopyConfig> {
        self.world.scenario.seasonal_canopy.as_ref()
    }
    pub fn growth_calibration(&self) -> Option<&GrowthCalibration> {
        self.world.scenario.growth_calibration.as_ref()
    }
    pub fn is_plant_canopy_dormant(&self, id: PlantId) -> bool {
        seasonal_canopy::is_plant_dormant(&self.current, id)
    }
    pub fn plant_rooting_depth_m(&self, plant: &Plant) -> Option<f64> {
        if let Some(d) = plant.rooting_depth_m {
            return Some(d);
        }
        if self.world.bottoms_m.is_empty() || plant.root_access.is_empty() {
            return None;
        }
        let n = self.world.cell_count as u32;
        if n == 0 {
            return None;
        }
        let max_layer = plant
            .root_access
            .iter()
            .map(|r| (r.store / n) as usize)
            .max()?;
        self.world.bottoms_m.get(max_layer).copied()
    }
    pub fn site_soil_summary(&self) -> SiteSoilSummary {
        let cells = self.world.cell_count.max(1);
        let layers = self.world.bottoms_m.len().max(1);
        let area = self.world.area.max(1e-12);
        let mut layer_mean_capacity_mm = Vec::with_capacity(layers);
        for layer in 0..layers {
            let start = layer * cells;
            let end = (start + cells).min(self.world.capacity.len());
            let slice = &self.world.capacity[start..end];
            let mean_m3 = if slice.is_empty() {
                0.0
            } else {
                slice.iter().sum::<f64>() / slice.len() as f64
            };
            layer_mean_capacity_mm.push((mean_m3 / area) * 1000.0);
        }
        let mean_capacity_mm = layer_mean_capacity_mm.iter().sum();
        // The same rule the uptake step applies to a store, evaluated at capacity.
        let available_m3: f64 = self
            .world
            .capacity
            .iter()
            .enumerate()
            .map(|(store, &capacity)| {
                match (
                    &self.world.extraction,
                    &self.world.scenario.water_energy_physiology,
                ) {
                    (Some(model), _) => model.available(store, capacity),
                    (None, Some(phys)) if self.world.mesh.is_none() => {
                        phys.extractable_m3(capacity, capacity)
                    }
                    _ => capacity,
                }
            })
            .sum();
        let mean_plant_available_mm = available_m3 / (cells as f64 * area) * 1000.0;
        SiteSoilSummary {
            total_depth_m: self.world.bottoms_m.last().copied(),
            layer_bottoms_m: self.world.bottoms_m.clone(),
            mean_capacity_mm,
            layer_mean_capacity_mm,
            mean_plant_available_mm,
            texture: self.world.soil_texture.clone(),
            source: self.world.soil_source.clone(),
        }
    }
    pub fn nitrogen_tiles(&self) -> Option<&crate::tiles::Layout> {
        self.world.scenario.nitrogen_tiles.as_ref()
    }
    /// Key in the surface nutrient ledger at a physical ENU location.
    pub fn nitrogen_surface_id(&self, east: Metres, north: Metres) -> Result<u32> {
        self.world.nitrogen_key(east.0, north.0)
    }
    pub fn leaf_profiles(&self) -> &[LeafProfile] {
        &self.world.scenario.leaf_profiles
    }
    pub fn direct_leaf_profiles(&self) -> &[DirectLeafProfile] {
        &self.world.scenario.direct_leaf_profiles
    }
    pub fn model(&self) -> &'static str {
        if self.world.scenario.organ_allocation.is_some() {
            ORGAN_MODEL
        } else if !self.world.bottoms_m.is_empty() {
            LAYERED_MODEL
        } else {
            MODEL
        }
    }
    /// Maximum time between samples of solar position and the leaf response within a committed step.
    pub fn light_sample_seconds(&self) -> i64 {
        self.world
            .scenario
            .light_sample_seconds
            .unwrap_or(self.step_seconds())
    }
    pub fn step_seconds(&self) -> i64 {
        self.world.scenario.step_seconds
    }
    /// Unshaded top-of-canopy leaf PPFD (µmol photons m⁻² s⁻¹) for the step ending at `step_end`,
    /// matching the scenario's active canopy extinction law.
    pub fn unshaded_leaf_ppfd(&self, step_end: Tick) -> Result<f64> {
        let mid = Tick(step_end.0 - self.world.scenario.step_seconds / 2);
        let conditions = self.garden_at(mid).conditions(mid)?;
        let open = conditions.open_ppfd();
        Ok(match self.world.scenario.canopy_model {
            Some(canopy::CanopyModel::TwoLeaf) => canopy::two_leaf_unshaded_leaf_ppfd(
                open,
                conditions.direct_horizontal_ppfd(),
                conditions.sun_direction().up,
            ),
            Some(canopy::CanopyModel::Layered) => canopy::LAYERED_EXTINCTION * open,
            Some(canopy::CanopyModel::Horizontal) | None => {
                if self.world.scenario.crown_light.is_some() {
                    canopy::LAYERED_EXTINCTION * open
                } else {
                    open
                }
            }
        })
    }
    /// Attach a process to an unstarted run without editing `living.rs`.
    /// Must be called before advancing from the scenario origin.
    pub fn with_process(mut self, process: Arc<dyn Process>) -> Result<Self> {
        if self.current.at != self.world.origin.at || self.tip != self.world.origin.at {
            return Err(Error::Invalid(
                "processes must be registered before advancing the run",
            ));
        }
        process::validate_process(process.as_ref())?;
        if self.processes.iter().any(|p| p.id() == process.id()) {
            return Err(Error::Invalid("duplicate process ID"));
        }
        let mut list = self.processes.to_vec();
        list.push(process);
        list.sort_by_key(|p| p.phase());
        self.processes = list.into();
        self.manifest.take();
        Ok(self)
    }

    /// Enable full `WriteGuard` isolation checking for built-in processes as well as external
    /// extensions. External extension crates are always write-guarded unconditionally.
    pub fn with_strict_process_guards(mut self, enabled: bool) -> Self {
        self.strict_process_guards = enabled;
        self
    }

    /// Inspectable descriptors of all active processes registered on this run.
    pub fn process_descriptors(&self) -> Vec<ProcessDescriptor> {
        self.processes.iter().map(|p| p.descriptor()).collect()
    }

    /// Input-driven baseline forecaster declared in the scenario, if any.
    pub fn input_baseline(&self) -> Option<&crate::baselines::InputBaseline> {
        self.world.scenario.baseline_forecaster.as_ref()
    }

    pub fn state(&self) -> &State {
        &self.current
    }
    /// Furthest integration boundary simulated so far on this branch.
    pub fn tip(&self) -> Tick {
        self.tip
    }
    /// Fork boundary and parent manifest hash if this run was forked from another branch.
    pub fn parent(&self) -> Option<(Tick, &str)> {
        self.parent.as_ref().map(|(t, h)| (*t, h.as_str()))
    }
    /// Retain this committed boundary for an independent reader while the run advances.
    pub fn snapshot(&self) -> Arc<State> {
        Arc::clone(&self.current)
    }
    pub fn fork(&self, at: Tick) -> Result<Self> {
        self.fork_interruptible(at, || false)
    }
    pub fn fork_interruptible(&self, at: Tick, cancelled: impl FnMut() -> bool) -> Result<Self> {
        if at > self.tip {
            return Err(Error::Invalid("fork beyond history"));
        }
        let mut child = self.clone();
        child.seek_interruptible(at, cancelled)?;
        child.tip = at;
        child.fork_state = Some(child.snapshot());
        child.checkpoints.retain(|&t, _| t <= at.0);
        child.pinned_checkpoints.retain(|&t, _| t <= at.0);
        child.tip_checkpoint = None;
        child.carbon_series.retain(|&t, _| t <= at.0);
        child.parent = Some((at, self.manifest_hash()?));
        child.manifest.take();
        Ok(child)
    }
    pub fn seek(&mut self, at: Tick) -> Result<&State> {
        self.seek_interruptible(at, || false)
    }
    /// Observe cancellation before restoring history, between steps, and inside large optical grids.
    /// A cancelled seek leaves a resumable state at a complete integration boundary.
    pub fn seek_interruptible(
        &mut self,
        at: Tick,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<&State> {
        let start = self.garden().start();
        if !self.garden().covers(at) || (at.0 - start.0) % self.step_seconds() != 0 {
            return Err(Error::Invalid(
                "seek requires a covered integration boundary",
            ));
        }
        if cancelled() {
            return Err(Error::Cancelled);
        }
        if at < self.current.at && self.current.at == self.tip && self.tip > self.world.origin.at {
            // Leaving the present moment: retain an ephemeral checkpoint at the timeline tip
            // so returning to the present is O(1) without re-simulating.
            self.capture_tip_checkpoint();
        }
        if at != self.current.at && (at < self.current.at || self.current.at < self.tip) {
            self.current = self.state_at_or_before(at);
        }
        if self.garden().is_unbounded() && at > self.current.at {
            let steps = ((at.0 - self.current.at.0) / self.step_seconds()) as u64;
            let per_step = (self.world.capacity.len()
                + self.world.mesh.as_ref().map_or(0, |m| m.stores())
                + self.current.plants.len())
            .max(1) as u64;
            self.world
                .replay_budget
                .check(steps, steps.saturating_mul(per_step))?;
        }
        while self.current.at < at {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let next = self.advance(None, None, None, &mut cancelled)?;
            let new_day = (next.at.0 - start.0) / 86400 != (self.current.at.0 - start.0) / 86400;
            if new_day {
                self.carbon_series
                    .insert(next.at.0, next.stored_carbon_mol());
                if self.carbon_series.len() > 4096 {
                    // Thin older entries symmetrically so multi-decade runs stay in constant memory.
                    let mut keep = true;
                    let origin_t = self.world.origin.at.0;
                    let latest_t = next.at.0;
                    self.carbon_series.retain(|&t, _| {
                        if t == origin_t || t == latest_t {
                            return true;
                        }
                        keep = !keep;
                        keep
                    });
                }
            }
            self.commit(next, new_day);
        }
        Ok(&self.current)
    }
    #[allow(clippy::too_many_arguments)]
    fn sample_leaf_light(
        &self,
        next: &mut State,
        midpoint: Tick,
        conditions: &crate::garden::Conditions<'_>,
        seconds: i64,
        layers: Option<&BTreeMap<PlantId, f64>>,
        slabs: Option<&[canopy::PlantTwoLeafSlabs]>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Vec<crown::Exposure>> {
        if let Some(crown) = &self.world.scenario.crown_light {
            let sample = crown.sample(
                &next.plants,
                conditions,
                midpoint,
                next.photons
                    .as_mut()
                    .ok_or(Error::Invalid("missing photon ledger"))?,
                seconds,
                cancelled,
            )?;
            if self.world.has_photoinhibition {
                for (p, light) in next.plants.iter_mut().zip(&sample.plants) {
                    if let Some(psii) = &mut p.psii {
                        psii.expose(light.ppfd, seconds)?;
                    }
                }
            }
            next.crown_light = Some(sample.ground);
            return Ok(sample.plants);
        }
        let mut canopy = self
            .horizontal_canopy_grid()
            .map(|grid| canopy::Canopy::new(&next.plants, grid, layers, slabs))
            .transpose()?;
        let mut exposures = Vec::with_capacity(next.plants.len());
        for (i, p) in next.plants.iter_mut().enumerate() {
            if i > 0 && i.is_multiple_of(256) && cancelled() {
                return Err(Error::Cancelled);
            }
            let mut light = crown::Exposure::default();
            if p.leaf_area_m2 > 0. {
                if p.leader.is_some() {
                    light.ppfd = p.sample_shoot(
                        &self.world.scenario,
                        conditions,
                        canopy.as_mut(),
                        seconds,
                        cancelled,
                    )?;
                } else {
                    let [east, north] = if let Some(axis) = &p.radial_axis {
                        let [x, y, _] = axis.tip(p.axial_extension());
                        [p.east_m + x, p.north_m + y]
                    } else {
                        [p.east_m, p.north_m]
                    };
                    let up = conditions.ground_elevation(p.east_m, p.north_m) + p.height_m;
                    let local = match &self.world.scenario.point_leaf_sky {
                        Some(sky) => sky.incident(conditions, [east, north, up], cancelled)?,
                        None => conditions.light_at_elevation(east, north, up).1,
                    };
                    if self.world.scenario.canopy_model == Some(canopy::CanopyModel::TwoLeaf) {
                        if let Some(c) = canopy.as_mut() {
                            let (mean, split) = c.allocate_two_leaf(
                                i,
                                p,
                                local,
                                conditions.direct_horizontal_ppfd(),
                                conditions.sun_direction().up,
                            );
                            light.ppfd = mean;
                            light.two_leaf = Some(split);
                        } else {
                            light.ppfd = local;
                        }
                    } else {
                        light.ppfd = canopy.as_mut().map_or(local, |c| c.allocate(p, local));
                    }
                }
                if let Some(psii) = &mut p.psii {
                    psii.expose(light.ppfd, seconds)?;
                }
                light.gross = match light.two_leaf {
                    Some((sun_share, sun_ppfd, sh_ppfd)) => {
                        let g_sun = if sun_ppfd > 0. {
                            p.effective_leaf_response
                                .evaluate(sun_ppfd)?
                                .gross_umol_co2_m2_s
                        } else {
                            0.
                        };
                        let g_sh = if sh_ppfd > 0. {
                            p.effective_leaf_response
                                .evaluate(sh_ppfd)?
                                .gross_umol_co2_m2_s
                        } else {
                            0.
                        };
                        sun_share * g_sun + (1.0 - sun_share) * g_sh
                    }
                    None => {
                        p.effective_leaf_response
                            .evaluate(light.ppfd)?
                            .gross_umol_co2_m2_s
                    }
                };
            } else if let Some(leader) = &mut p.leader {
                // Resume with a fresh observation window when foliage returns.
                leader.rest();
            }
            exposures.push(light);
        }
        if let (Some(canopy), Some(budget)) = (canopy, &mut next.photons) {
            canopy.record(budget, conditions.open_ppfd(), seconds)?;
        }
        Ok(exposures)
    }

    fn interval_leaf_light(
        &self,
        next: &mut State,
        mid: Tick,
        conditions: &crate::garden::Conditions<'_>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<(Vec<crown::Exposure>, f64)> {
        let step = self.step_seconds();
        let sample = self.light_sample_seconds();
        // Heights and leaf areas hold for the whole step, so the vertical order is found once.
        let layers = match (
            self.world.scenario.canopy_model,
            self.horizontal_canopy_grid(),
        ) {
            (Some(canopy::CanopyModel::Layered), Some(grid)) => {
                Some(canopy::layer_factors(&next.plants, grid)?)
            }
            _ => None,
        };
        let slabs = match (
            self.world.scenario.canopy_model,
            self.horizontal_canopy_grid(),
        ) {
            (Some(canopy::CanopyModel::TwoLeaf), Some(grid)) => {
                Some(canopy::two_leaf_slabs(&next.plants, grid)?)
            }
            _ => None,
        };
        let layers = layers.as_ref();
        let slabs = slabs.as_deref();
        if sample == step && conditions.covers(self.state().at, next.at) {
            let exposures =
                self.sample_leaf_light(next, mid, conditions, step, layers, slabs, cancelled)?;
            return Ok((exposures, conditions.open_ppfd()));
        }
        let can_skip_dark = self.world.scenario.crown_light.is_none()
            && !self.world.has_photoinhibition
            && next.photons.is_none()
            && next.plants.iter().all(|p| p.leader.is_none());
        let mut means = vec![crown::Exposure::default(); next.plants.len()];
        let mut mean_open_ppfd = 0.0_f64;
        let mut at = next.at.0 - step;
        while at < next.at.0 {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let duration = self
                .garden()
                .sample_duration(Tick(at), sample.min(next.at.0 - at))?;
            let midpoint = Tick(at + duration / 2);
            let sky = self.garden().conditions(midpoint)?;
            let sky_open = sky.open_ppfd();
            if can_skip_dark && sky_open <= 0.0 {
                at += duration;
                continue;
            }
            let weight = duration as f64 / step as f64;
            mean_open_ppfd += weight * sky_open;
            let exposures =
                self.sample_leaf_light(next, midpoint, &sky, duration, layers, slabs, cancelled)?;
            for (mean, local) in means.iter_mut().zip(exposures) {
                mean.ppfd += weight * local.ppfd;
                mean.gross += weight * local.gross;
            }
            at += duration;
        }
        if means
            .iter()
            .any(|m| !m.ppfd.is_finite() || !m.gross.is_finite())
        {
            return Err(Error::Invalid("integrated leaf light or fixation overflow"));
        }
        Ok((means, mean_open_ppfd))
    }

    fn advance(
        &self,
        checks: Option<&mut management::PlanChecks>,
        movements: Option<&mut fauna::MovementTally>,
        water_observation: Option<water_use::WaterObservation<'_>>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<State> {
        let w = &self.world;
        let s = &w.scenario;
        let mut next = self.state().clone();
        let mid = Tick(next.at.0 + s.step_seconds / 2);
        next.at.0 += s.step_seconds;
        let garden = self.garden_at(mid);
        let conditions = garden.conditions(mid)?;
        let mut scratch = process::StepScratch::new(mid);
        let mut observers = process::ActiveObservers {
            water: water_observation,
            movements,
        };
        process::run_processes(
            &self.processes,
            self,
            w,
            garden,
            &conditions,
            &self.current,
            &mut next,
            &mut scratch,
            &mut observers,
            self.strict_process_guards,
            cancelled,
        )?;
        if let Some(checks) = checks {
            checks.boundary(self, &next)?;
        }
        self.apply_events(&mut next)?;
        if let Some(mesh) = &w.mesh {
            mesh.project(&mut next, w.cell_count);
        }
        let mut live_stems = next
            .cohort_landscape
            .as_ref()
            .map_or(0, |l| l.total_stems + l.total_seedlings);
        for p in &mut next.plants {
            live_stems += u64::from(p.stems());
            s.dimensions(p)?;
            if let Some(e) = &s.establishment {
                e.apply(p, next.at, w.garden.grid(), &w.bottoms_m)?;
            }
            if !p.height_m.is_finite()
                || !p.leaf_area_m2.is_finite()
                || p.reserve_mol_c < 0.
                || !p.unmet_respiration_mol_c.is_finite()
                || !p.unmet_m3.is_finite()
            {
                return Err(Error::Invalid("plant state outside numeric range"));
            }
        }
        if next
            .nitrogen
            .as_ref()
            .is_some_and(|n| n.residual_mg_n(&next.plants) != 0)
        {
            return Err(Error::Invalid("nitrogen budget"));
        }
        if s.demography.is_some()
            && next
                .seed_lots
                .values()
                .map(|l| u64::from(l.count) * u64::from(l.mg_n_per_seed))
                .sum::<u64>()
                != next.nitrogen.as_ref().map_or(0, |n| n.in_seeds_mg_n)
        {
            return Err(Error::Invalid("seed nitrogen inventory"));
        }
        if !next
            .stem_flows
            .closes(live_stems, next.seed_budget.established)
        {
            return Err(Error::Invalid("living stem count budget"));
        }
        if next.seed_budget.residual(&next.seed_lots) != 0 {
            return Err(Error::Invalid("seed count budget"));
        }
        let carbon = next.stored_carbon_mol();
        let landscape_water_delta = match (&next.cohort_landscape, &w.origin.cohort_landscape) {
            (Some(curr), Some(orig)) => curr.total_soil_water_m3 - orig.total_soil_water_m3,
            _ => 0.,
        };
        let b = &mut next.budget;
        b.carbon_residual_mol_c =
            carbon - w.origin.stored_carbon_mol() - b.imported_mol_c - b.assimilation_mol_c
                + b.respiration_mol_c
                + b.harvest_mol_c
                + next.seed_budget.exported_mol_c
                + next
                    .seed_budget
                    .to_inactive_land
                    .as_ref()
                    .map_or(0., |e| e.mol_c);
        b.water_residual_m3 = next
            .soil_m3
            .iter()
            .zip(&w.origin.soil_m3)
            .map(|(v, o)| v - o)
            .sum::<f64>()
            + landscape_water_delta
            - b.rain_m3
            - b.irrigation_m3
            + b.transpiration_m3
            + b.soil_evaporation_m3.unwrap_or(0.)
            + b.drainage_m3;
        if b.wet_weather.is_some() {
            b.water_residual_m3 += b.retained_rain_m3() + b.canopy_evaporation_m3();
        }
        if let Some(surface) = &b.surface_water {
            b.water_residual_m3 += surface.unadmitted_rain_m3 + surface.unresolved_drydown_m3;
        }
        if let Some(roof) = &b.roof_water {
            b.water_residual_m3 += roof.exported_m3;
        }
        if !b.carbon_residual_mol_c.is_finite() || !b.water_residual_m3.is_finite() {
            return Err(Error::Invalid("budget overflow"));
        }
        Ok(next)
    }
}
fn fill(store: &mut f64, cap: f64, addition: f64) -> f64 {
    let retained = addition.min(cap - *store);
    *store += retained;
    addition - retained
}

#[path = "kernel/archive.rs"]
mod archive;
pub use archive::ReportExport;
#[path = "management/plan.rs"]
mod management;
pub use management::{PlanChange, ScheduleRevision};
impl Run {
    pub fn input_hash(&self) -> &str {
        &self.input_hash
    }
    /// Display series at daily integration boundaries and the current observation.
    pub fn carbon_history(&self) -> Vec<(Tick, f64)> {
        let past = self.carbon_series.range(..self.current.at.0);
        let stride = past.clone().count().div_ceil(120).max(1);
        let mut trace: Vec<_> = past.step_by(stride).map(|(&t, &c)| (Tick(t), c)).collect();
        trace.push((self.current.at, self.current.stored_carbon_mol()));
        trace
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    /// Shared immutable agenda in execution order, suitable for a committed viewer frame.
    pub fn schedule_snapshot(&self) -> Arc<[Event]> {
        Arc::clone(&self.events)
    }
    pub fn next_sequence(&self) -> Result<u32> {
        self.events
            .iter()
            .map(|e| e.sequence)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Invalid("event sequence overflow"))
    }
    pub fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        let mut hashes = BTreeMap::from([
            (
                "uniform-grid",
                checksum(include_bytes!("kernel/spatial.rs")),
            ),
            (NITROGEN_MODEL, checksum(include_bytes!("soil/nitrogen.rs"))),
            (
                "layered-bucket",
                checksum(include_bytes!("soil/hydrology.rs")),
            ),
            (self.model(), checksum(include_bytes!("living.rs"))),
            (
                crate::garden::MODEL,
                checksum(include_bytes!("environment/garden.rs")),
            ),
            (
                crate::botany::MODEL,
                checksum(include_bytes!("plant/botany.rs")),
            ),
            (
                crate::solar::MODEL,
                checksum(include_bytes!("environment/solar.rs")),
            ),
            (
                "proportional-water",
                checksum(include_bytes!("soil/uptake.rs")),
            ),
        ]);
        if self.world.scenario.establishment.is_some() {
            hashes.insert(
                "planting-establishment",
                checksum(include_bytes!("plant/establishment.rs")),
            );
        }
        if self.world.scenario.tree_capacity_region.is_some() {
            hashes.insert(
                "regional-calibration",
                checksum(include_bytes!("../../../data/regional-calibration.json")),
            );
        }
        if !self.nursery_stock().is_empty() {
            hashes.insert(
                "nursery-stock",
                checksum(include_bytes!("management/planting.rs")),
            );
        }
        if self.world.scenario.root_share_grid.is_some() {
            hashes.insert(
                "root-share-grid/overlap",
                checksum(include_bytes!("kernel/spatial.rs")),
            );
        }
        if self.world.origin.plants.iter().any(|p| p.cohort.is_some())
            || self
                .events
                .iter()
                .any(|e| matches!(e.action, Action::ThinStems { .. }))
            || self.events.iter().any(
                |e| matches!(&e.action,Action::Transplant { specimen, .. } if specimen.cohort.is_some()),
            )
        {
            hashes.insert(STAND_MODEL, checksum(include_bytes!("community/stand.rs")));
        }
        if self.garden().uses_held_horizontal() {
            hashes.insert(
                crate::garden::HELD_HORIZONTAL_MODEL,
                checksum(include_bytes!("environment/garden.rs")),
            );
        }
        if self.world.extraction.is_some() {
            hashes.insert(
                EXTRACTION_MODEL,
                checksum(include_bytes!("soil/extraction.rs")),
            );
        }
        if self.world.surface.is_some() {
            hashes.insert(SURFACE_MODEL, checksum(include_bytes!("soil/surface.rs")));
            hashes.insert(
                crate::drydown::MODEL,
                checksum(include_bytes!("soil/drydown.rs")),
            );
        }
        if let Some(d) = &self.world.scenario.demography {
            if d.uses_stand_sources() {
                hashes.insert(
                    "plant-demography/stand-sources",
                    checksum(include_bytes!("community/demography/sources.rs")),
                );
            }
            hashes.insert(
                "seed-establishment",
                checksum(include_bytes!("community/recruitment.rs")),
            );
            hashes.insert(
                DEMOGRAPHY_MODEL,
                checksum(include_bytes!("community/demography.rs")),
            );
            hashes.insert("keyed-draw", checksum(include_bytes!("lib.rs")));
            hashes.insert(
                "seed-count-ledger",
                checksum(include_bytes!("community/dispersal.rs")),
            );
        }
        if let Some(habitat) = &self.world.scenario.habitat_movement {
            if habitat.first_carriage().is_some() {
                hashes.insert(
                    "seed-count-ledger",
                    checksum(include_bytes!("community/dispersal.rs")),
                );
            }
            hashes.insert(
                "habitat-movement/seed-carriage",
                checksum(include_bytes!("community/fauna/carriage.rs")),
            );
            hashes.insert(FAUNA_MODEL, checksum(include_bytes!("community/fauna.rs")));
            hashes.insert(
                "systematic-counts",
                checksum(include_bytes!("plant/allocation.rs")),
            );
            hashes.insert("keyed-draw", checksum(include_bytes!("lib.rs")));
        }
        if self.world.scenario.wet_weather.is_some() {
            hashes.insert(
                wet_weather::MODEL,
                checksum(include_bytes!("environment/wet_weather.rs")),
            );
        }
        if let Some(phys) = &self.world.scenario.water_energy_physiology {
            phys.component_hashes(&mut hashes);
        }
        if self.world.scenario.physiological_mortality.is_some() {
            hashes.insert(
                PHYSIOLOGICAL_MORTALITY_MODEL,
                checksum(include_bytes!("plant/biology.rs")),
            );
        }
        if self.world.scenario.nitrogen_limitation.is_some() {
            hashes.insert(
                NITROGEN_LIMITATION_MODEL,
                checksum(include_bytes!("plant/biology.rs")),
            );
        }
        if self.world.scenario.crown_plasticity.is_some() {
            hashes.insert(
                CROWN_PLASTICITY_MODEL,
                checksum(include_bytes!("plant/biology.rs")),
            );
        }
        if self.world.scenario.clonal_sward.is_some() {
            hashes.insert(
                CLONAL_SWARD_MODEL,
                checksum(include_bytes!("plant/clonal_sward.rs")),
            );
        }
        if self.world.scenario.soil_quality.is_some() {
            hashes.insert(
                SOIL_QUALITY_MODEL,
                checksum(include_bytes!("soil/quality.rs")),
            );
        }
        if self.world.scenario.autonomous_germination.is_some() {
            hashes.insert(
                AUTONOMOUS_GERMINATION_MODEL,
                checksum(include_bytes!("community/germination.rs")),
            );
        }
        for process in self.processes.iter() {
            let ph = process.component_hashes();
            if ph.is_empty() {
                hashes
                    .entry(process.id())
                    .or_insert_with(|| checksum(format!("{:?}", process.descriptor()).as_bytes()));
            } else {
                hashes.extend(ph);
            }
        }
        if self.world.scenario.pollination.is_some() {
            hashes.insert(
                POLLINATION_MODEL,
                checksum(include_bytes!("community/pollination.rs")),
            );
        }
        if self.nitrogen_tiles().is_some() {
            hashes.insert(
                crate::tiles::MODEL,
                checksum(include_bytes!("soil/tiles.rs")),
            );
        }
        if self.events.iter().any(|e| {
            matches!(
                e.action,
                Action::Sow { .. }
                    | Action::Disperse { .. }
                    | Action::Establish { .. }
                    | Action::CollectSeeds { .. }
            )
        }) {
            hashes.insert(
                "seed-count-ledger",
                checksum(include_bytes!("community/dispersal.rs")),
            );
        }
        if self
            .events
            .iter()
            .any(|e| matches!(e.action, Action::Disperse { .. }))
        {
            hashes.insert("keyed-draw", checksum(include_bytes!("lib.rs")));
            hashes.insert(
                "systematic-counts",
                checksum(include_bytes!("plant/allocation.rs")),
            );
            hashes.insert(
                DISPERSAL_MODEL,
                checksum(include_bytes!("community/dispersal.rs")),
            );
        }
        if self.world.scenario.forest_domain.is_some() {
            hashes.insert(
                FOREST_DOMAIN_MODEL,
                checksum(include_bytes!("community/ecoregions.rs")),
            );
        }
        if let Some(map) = &self.world.scenario.opening_communities {
            if map.reference_inventory.is_some() {
                hashes.insert(
                    crate::forest_inventory::MODEL,
                    checksum(include_bytes!("community/forest_inventory.rs")),
                );
            }
            hashes.insert(
                COMMUNITY_MODEL,
                checksum(include_bytes!("community/communities.rs")),
            );
        }
        if self.world.roof_rain.is_some() || !self.sites.is_empty() {
            hashes.insert(
                "roof-rain-routing/rectangles",
                checksum(include_bytes!("soil/footprint.rs")),
            );
            hashes.insert(roof::MODEL, checksum(include_bytes!("environment/roof.rs")));
        }
        if self.world.topographic_runoff.is_some() {
            hashes.insert(
                TOPOGRAPHIC_RUNOFF_MODEL,
                checksum(include_bytes!("soil/topographic_runoff.rs")),
            );
        }
        let final_garden = self
            .sites
            .last_key_value()
            .map_or(&self.world.garden, |(_, s)| &s.garden);
        if let Some(geometry) = final_garden.geometry() {
            hashes.insert(
                "site-beam-visibility/building-index",
                checksum(include_bytes!("environment/garden/geometry/index.rs")),
            );
            if geometry
                .buildings
                .iter()
                .any(|b| matches!(b, crate::garden::geometry::BuildingVolume::Prism(_)))
            {
                hashes.insert(
                    "site-beam-visibility/convex-footprint",
                    checksum(include_bytes!("environment/garden/geometry/prism.rs")),
                );
            }
            hashes.insert(
                crate::garden::geometry::MODEL,
                checksum(include_bytes!("environment/garden/geometry.rs")),
            );
        }
        if self.world.scenario.point_leaf_sky.is_some() {
            hashes.insert(
                POINT_SKY_MODEL,
                checksum(include_bytes!("environment/point_sky.rs")),
            );
            hashes.insert(
                "point-leaf-sky/sky",
                checksum(include_bytes!("environment/garden/sky_view.rs")),
            );
        }
        if self.world.has_photoinhibition {
            hashes.insert(
                PSII_MODEL,
                checksum(include_bytes!("plant/photoinhibition.rs")),
            );
        }
        if !self.leaf_profiles().is_empty() {
            hashes.insert(PROFILE_MODEL, checksum(include_bytes!("plant/profile.rs")));
        }
        if self
            .direct_leaf_profiles()
            .iter()
            .any(|p| matches!(p.response, LeafCurve::Exponential(_)))
        {
            hashes.insert(
                crate::botany::curve::MODEL,
                checksum(include_bytes!("plant/botany/curve.rs")),
            );
        }
        if !self.direct_leaf_profiles().is_empty() {
            hashes.insert(
                DIRECT_PROFILE_MODEL,
                checksum(include_bytes!("plant/profile.rs")),
            );
        }
        if self.garden().has_air() {
            hashes.insert(
                crate::weather::AIR_MODEL,
                checksum(include_bytes!("environment/weather.rs")),
            );
        }
        if self
            .world
            .scenario
            .woody_architecture
            .as_ref()
            .is_some_and(|lib| lib.has_response())
        {
            hashes.insert(SHOOT_MODEL, checksum(include_bytes!("plant/shoot.rs")));
            hashes.insert(
                "directional-shoot-growth/sky",
                checksum(include_bytes!("environment/garden/sky_view.rs")),
            );
        }
        if self
            .world
            .scenario
            .woody_architecture
            .as_ref()
            .is_some_and(|lib| lib.has_radial())
        {
            hashes.insert(
                RADIAL_MODEL,
                checksum(include_bytes!("plant/radial_stem.rs")),
            );
        }
        if self.world.scenario.woody_architecture.is_some() {
            hashes.insert(
                WOODY_MODEL,
                checksum(include_bytes!("plant/architecture.rs")),
            );
        }
        if self.world.mesh.is_some() {
            hashes.insert(
                FOOTPRINT_MODEL,
                checksum(include_bytes!("soil/footprint.rs")),
            );
        }
        if self.world.scenario.organ_allocation.is_some() {
            hashes.insert(
                "organ-allocation",
                checksum(include_bytes!("plant/organs.rs")),
            );
        }
        if self.world.scenario.allometric_growth.is_some() {
            hashes.insert(
                BIOMECHANICAL_GROWTH_MODEL,
                checksum(include_bytes!("plant/allometric_growth.rs")),
            );
        }
        if self
            .world
            .scenario
            .organ_allocation
            .as_ref()
            .is_some_and(|a| a.timing.is_some())
        {
            hashes.insert(DAILY_ALLOCATION, checksum(include_bytes!("living.rs")));
        }
        if self.world.scenario.crown_light.is_some() {
            hashes.insert(
                CROWN_MODEL,
                checksum(include_bytes!("environment/crown.rs")),
            );
            hashes.insert(
                "crown-light-grid/footprint",
                checksum(include_bytes!("soil/footprint.rs")),
            );
            hashes.insert(
                "crown-light-grid/attenuation",
                checksum(include_bytes!("environment/canopy.rs")),
            );
        }
        if let Some(model) = self.world.scenario.canopy_model {
            hashes.insert(
                model.id(),
                checksum(include_bytes!("environment/canopy.rs")),
            );
        }
        if !self.initial_inventories().is_empty() {
            hashes.insert(
                "initial-inventory",
                checksum(include_bytes!("management/inventory.rs")),
            );
            if self
                .initial_inventories()
                .iter()
                .flat_map(|i| &i.stems)
                .any(|stem| stem.included_in_class.is_some())
            {
                hashes.insert(
                    "initial-inventory/partition",
                    checksum(include_bytes!("management/inventory_partition.rs")),
                );
            }
        }
        if self.inventory_allometry().is_some() {
            hashes.insert(
                crate::allometry::MODEL,
                checksum(include_bytes!("plant/allometry.rs")),
            );
        }
        hashes
    }
    pub fn manifest_hash(&self) -> Result<String> {
        if let Some(digest) = self.manifest.get() {
            return Ok(digest.clone());
        }
        let digest = checksum(&serde_json::to_vec(&(
            self.model(),
            env!("CARGO_PKG_VERSION"),
            env!("ECOSIM_PROFILE"),
            env!("ECOSIM_TARGET"),
            &self.input_hash,
            self.events(),
            &self.parent,
            self.component_hashes(),
            checksum(include_bytes!("living.rs")),
            checksum(include_bytes!("soil/nitrogen.rs")),
            checksum(include_bytes!("management/plan.rs")),
            checksum(include_bytes!("kernel/process.rs")),
            checksum(include_bytes!("../../../Cargo.lock")),
        ))?);
        Ok(self.manifest.get_or_init(|| digest).clone())
    }
}
