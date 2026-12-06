//! Coupled water-and-energy physiology evaluated inside the living step (`water-energy-physiology`).
//!
//! Replaces constant water-use ratios with coupled net radiation (FAO-56 Eq. 39; two-source
//! canopy/soil split, Norman, Kustas & Humes 1995), Penman–Monteith transpiration & bare-soil
//! evaporation (Sellers et al. 1992 surface resistance; Clapp & Hornberger 1978 saturation),
//! peaked Arrhenius temperature scaling (Kattge & Knorr 2007), Medlyn–Farquhar VPD feedback
//! (Medlyn et al. 2011; Bernacchi et al. 2001), pipe-model sapwood respiration (`Q10 = 2`,
//! Atkin & Tjoelker 2003; Mencuccini et al. 2019), and root-weighted water-stress compensation
//! (Jarvis 1989; Šimůnek & Hopmans 2009).
//!
//! Limits: no snow/frozen soil; leaf temperature equals air temperature; analytical Medlyn–Farquhar
//! VPD closure rather than iterative leaf-energy balance; soil evaporation requires a layered profile
//! and stops at field capacity (no post-rain saturated ponding).
use super::*;
use crate::baselines::{LATENT_HEAT_MJ_PER_KG, sat_vapour_slope_kpa_per_c};
use crate::garden::PpfdTiming;

/// Coupled Medlyn–Farquhar VPD/internal-CO₂ photosynthesis feedback, pipe-model
/// living-sapwood + Q10 woody/root maintenance respiration, and spherical canopy ground
/// exposure (`k_d = 0.719`).
pub const PHYSIOLOGY_MODEL: &str = "water-energy-physiology";

const GAS_CONSTANT_J_MOL_K: f64 = 8.314462618;
const T_REF_K: f64 = 298.15; // 25 °C
const DRY_AIR_GAS_CONST_J_KG_K: f64 = 287.058;
const CP_AIR_J_KG_K: f64 = 1013.0;
const LAMBDA_J_KG: f64 = LATENT_HEAT_MJ_PER_KG * 1.0e6;
const WATER_DENSITY_KG_M3: f64 = 1000.0;
const STEFAN_BOLTZMANN_W_M2_K4: f64 = 5.670_374_419e-8;
const SOLAR_CONSTANT_W_M2: f64 = 1361.0;
/// Photosynthetic photons per joule of global shortwave (PAR ≈ 45 %, 4.57 µmol J⁻¹).
pub const PPFD_UMOL_PER_J_SHORTWAVE: f64 = 2.04;
/// Sun elevation sine below which the clear-sky ratio is not estimated (FAO-56, p. 75).
const LOW_SUN: f64 = 0.15;
/// Relative shortwave assumed for net longwave when the sun is low or down.
const LOW_SUN_RELATIVE_SHORTWAVE: f64 = 0.6;
/// Bare-soil roughness height for the aerodynamic conductance of the exposed surface.
const BARE_SOIL_HEIGHT_M: f64 = 0.12;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterEnergyPhysiology {
    pub model: String,
    pub provenance: String,
    /// Medlyn et al. (2011) stomatal slope g1 (kPa^0.5); Lin et al. (2015) report 2.35–4.45
    /// for woody plant functional types.
    #[serde(default = "default_g1")]
    pub medlyn_g1_kpa_sqrt: f64,
    /// Minimum leaf conductance to water vapour g0 (mol m⁻² s⁻¹).
    #[serde(default = "default_g0")]
    pub medlyn_g0_mol_m2_s: f64,
    /// Ambient CO₂ mole fraction (µmol mol⁻¹).
    #[serde(default = "default_ca")]
    pub ambient_co2_ppm: f64,
    /// Activation energy of light-saturated capacity (J mol⁻¹), Kattge & Knorr (2007).
    #[serde(default = "default_ha")]
    pub photo_ha_j_mol: f64,
    /// Deactivation energy (J mol⁻¹), Kattge & Knorr (2007).
    #[serde(default = "default_hd")]
    pub photo_hd_j_mol: f64,
    /// Entropy term (J mol⁻¹ K⁻¹), Kattge & Knorr (2007) at a 25 °C growth temperature.
    #[serde(default = "default_ds")]
    pub photo_ds_j_mol_k: f64,
    /// Dark respiration Q10 (Atkin & Tjoelker 2003).
    #[serde(default = "default_q10")]
    pub respiration_q10: f64,
    /// Readily available fraction p of plant-available water (FAO-56 Table 22).
    #[serde(default = "default_depletion_p")]
    pub depletion_fraction_p: f64,
    /// Water held at wilting point as a fraction of store capacity (FAO-56 Table 19).
    #[serde(default = "default_wilting_fraction")]
    pub wilting_capacity_fraction: f64,
    /// Root stress index above which wetter roots fully compensate for drier ones
    /// (Jarvis 1989; Šimůnek & Hopmans 2009).
    #[serde(default = "default_compensation")]
    pub compensation_critical_stress: f64,
    /// Shortwave albedo of the vegetated surface (FAO-56 reference value).
    #[serde(default = "default_albedo")]
    pub albedo: f64,
    /// Share of the net radiation reaching bare ground that goes into the soil as heat
    /// (Norman, Kustas & Humes 1995; Kustas & Daughtry 1990).
    #[serde(default = "default_soil_heat_fraction")]
    pub soil_heat_flux_fraction: f64,
    /// Water held at field capacity as a share of the water held at saturation. The soil
    /// stores are sized by field capacity; the surface resistance needs wetness relative
    /// to saturation (Sellers et al. 1992).
    #[serde(default = "default_field_capacity_saturation")]
    pub field_capacity_saturation: f64,
    /// Site elevation above sea level (m) for air pressure.
    #[serde(default)]
    pub elevation_m: f64,
    /// Pipe-model living sapwood carbon per m² leaf area per m height
    /// (mol C m⁻³; Mencuccini et al. 2019 median Huber value 3×10⁻⁴ × 22,000 mol C m⁻³ ≈ 6.6).
    #[serde(default = "default_sapwood_factor")]
    pub sapwood_mol_c_per_m2_leaf_m_height: f64,
}

fn default_g1() -> f64 {
    3.77
}
fn default_g0() -> f64 {
    0.01
}
fn default_ca() -> f64 {
    415.0
}
fn default_ha() -> f64 {
    50_000.0
}
fn default_hd() -> f64 {
    200_000.0
}
fn default_ds() -> f64 {
    640.0
}
fn default_q10() -> f64 {
    2.0
}
fn default_depletion_p() -> f64 {
    0.5
}
/// Default of `wilting_capacity_fraction`.
pub const DEFAULT_WILTING_CAPACITY_FRACTION: f64 = 0.45;
fn default_wilting_fraction() -> f64 {
    DEFAULT_WILTING_CAPACITY_FRACTION
}
fn default_compensation() -> f64 {
    0.5
}
fn default_albedo() -> f64 {
    0.23
}
fn default_soil_heat_fraction() -> f64 {
    0.35
}
fn default_field_capacity_saturation() -> f64 {
    0.55
}
fn default_sapwood_factor() -> f64 {
    6.6
}

impl Default for WaterEnergyPhysiology {
    fn default() -> Self {
        Self {
            model: PHYSIOLOGY_MODEL.into(),
            provenance: "Medlyn et al. (2011), Kattge & Knorr (2007), Atkin & Tjoelker (2003), \
                         Allen et al. (1998, FAO-56), Sellers et al. (1992), Norman et al. (1995), \
                         Jarvis (1989)."
                .into(),
            medlyn_g1_kpa_sqrt: default_g1(),
            medlyn_g0_mol_m2_s: default_g0(),
            ambient_co2_ppm: default_ca(),
            photo_ha_j_mol: default_ha(),
            photo_hd_j_mol: default_hd(),
            photo_ds_j_mol_k: default_ds(),
            respiration_q10: default_q10(),
            depletion_fraction_p: default_depletion_p(),
            wilting_capacity_fraction: default_wilting_fraction(),
            compensation_critical_stress: default_compensation(),
            albedo: default_albedo(),
            soil_heat_flux_fraction: default_soil_heat_fraction(),
            field_capacity_saturation: default_field_capacity_saturation(),
            elevation_m: 0.0,
            sapwood_mol_c_per_m2_leaf_m_height: default_sapwood_factor(),
        }
    }
}

/// Air state and energy supply shared by every plant and soil column in one step.
#[derive(Clone, Copy, Debug)]
pub(super) struct StepAir {
    temp_c: f64,
    temp_k: f64,
    vpd_kpa: f64,
    pressure_kpa: f64,
    wind_m_s: f64,
    /// Net radiation over open ground before any soil heat flux, never negative.
    net_radiation_w_m2: f64,
    open_ppfd: f64,
    photosynthesis_factor: f64,
    respiration_factor: f64,
}

impl StepAir {
    pub(super) fn respiration_factor(&self) -> f64 {
        self.respiration_factor
    }
    pub(super) fn photosynthesis_factor(&self) -> f64 {
        self.photosynthesis_factor
    }
    pub(super) fn temp_c(&self) -> f64 {
        self.temp_c
    }
    pub(super) fn vpd_kpa(&self) -> f64 {
        self.vpd_kpa
    }
}

/// Net radiation over an open horizontal surface (W m⁻²), before any soil heat flux.
///
/// Net longwave follows FAO-56 Eq. 39 with the clear-sky ratio taken from the sun's
/// elevation.
pub fn net_radiation_w_m2(
    albedo: f64,
    elevation_m: f64,
    shortwave_w_m2: f64,
    air: crate::weather::Air,
    sun_elevation_sine: f64,
) -> Result<f64> {
    let sw = shortwave_w_m2.max(0.);
    let clear_sky =
        (0.75 + 2.0e-5 * elevation_m) * SOLAR_CONSTANT_W_M2 * sun_elevation_sine.max(0.);
    let relative = if sun_elevation_sine > LOW_SUN && clear_sky > 0. {
        (sw / clear_sky).clamp(0.3, 1.0)
    } else {
        LOW_SUN_RELATIVE_SHORTWAVE
    };
    let actual_kpa = air.pressures()?.actual_pa / 1000.;
    let net_longwave = STEFAN_BOLTZMANN_W_M2_K4
        * air.dry_bulb_k.powi(4)
        * (0.34 - 0.14 * actual_kpa.sqrt())
        * (1.35 * relative - 0.35);
    let net = (1. - albedo) * sw - net_longwave;
    if !net.is_finite() {
        return Err(Error::Invalid("net radiation overflow"));
    }
    Ok(net)
}

/// Net radiation minus soil heat flux over a reference grass surface (W m⁻²): FAO-56 takes
/// the soil heat flux as 10% of net radiation by day and 50% by night. The Priestley–Taylor
/// rival uses this form. The physiology itself splits net radiation between leaves and
/// ground and charges soil heat to the ground share only.
pub fn available_energy_w_m2(
    albedo: f64,
    elevation_m: f64,
    shortwave_w_m2: f64,
    air: crate::weather::Air,
    sun_elevation_sine: f64,
) -> Result<f64> {
    let net = net_radiation_w_m2(albedo, elevation_m, shortwave_w_m2, air, sun_elevation_sine)?;
    let ground_heat = if net > 0. { 0.1 * net } else { 0.5 * net };
    Ok(net - ground_heat)
}

/// Open-sky shortwave (W m⁻²) and paired air state of the forcing interval at a step midpoint.
pub(super) fn step_shortwave_and_air(
    conditions: &crate::garden::Conditions<'_>,
) -> Result<(f64, crate::weather::Air)> {
    let interval = conditions.weather_interval();
    let air = interval
        .air
        .and_then(crate::weather::AirObservation::paired)
        .ok_or(Error::Invalid(
            "water-energy physiology requires air temperature and humidity in every forcing interval",
        ))?;
    // A measured interval mean describes the same support as held horizontal light.
    // Geometric light already follows the sun, so its own photons give the energy.
    let shortwave = match interval.global_shortwave_w_m2 {
        Some(sw) if interval.ppfd_timing == PpfdTiming::HeldHorizontal => sw,
        _ => conditions.open_ppfd() / PPFD_UMOL_PER_J_SHORTWAVE,
    };
    Ok((shortwave, air))
}

impl WaterEnergyPhysiology {
    pub fn version(&self) -> &'static str {
        PHYSIOLOGY_MODEL
    }

    pub fn validate(&self) -> Result<()> {
        if self.model != PHYSIOLOGY_MODEL
            || self.provenance.trim().is_empty()
            || !positive(self.medlyn_g1_kpa_sqrt)
            || !self.medlyn_g0_mol_m2_s.is_finite()
            || self.medlyn_g0_mol_m2_s < 0.0
            || !positive(self.ambient_co2_ppm)
            || !positive(self.photo_ha_j_mol)
            || !positive(self.photo_hd_j_mol)
            || !positive(self.photo_ds_j_mol_k)
            || !positive(self.respiration_q10)
            || !(0.05..=0.95).contains(&self.depletion_fraction_p)
            || !(0.0..0.95).contains(&self.wilting_capacity_fraction)
            || !(0.05..=1.0).contains(&self.compensation_critical_stress)
            || !(0.0..1.0).contains(&self.albedo)
            || !(0.0..1.0).contains(&self.soil_heat_flux_fraction)
            || !(0.05..=1.0).contains(&self.field_capacity_saturation)
            || !self.sapwood_mol_c_per_m2_leaf_m_height.is_finite()
            || self.sapwood_mol_c_per_m2_leaf_m_height < 0.0
        {
            return Err(Error::Invalid("water-energy physiology parameters"));
        }
        crate::baselines::atmospheric_pressure_kpa(self.elevation_m)?;
        Ok(())
    }

    /// Coupled Medlyn–Farquhar internal-CO₂ / VPD modifier (`water-energy-physiology`).
    ///
    /// Uses Medlyn et al. (2011) Eq. 11 (`c_i / c_a = g_1 / (g_1 + sqrt(D))`) with
    /// reference `Γ*(25 °C) = 42.75 ppm` (Bernacchi et al. 2001) so temperature response is
    /// not double-counted against `temperature_photosynthesis_factor`. Normalized to 1.0 at
    /// humid gas-exchange chamber air (`D_ref = 0.5 kPa`) and bounded in `[0, 1]`.
    pub fn co2_vpd_factor(&self, vpd_kpa: f64) -> f64 {
        const GAMMA_STAR_25: f64 = 42.75;
        const D_REF_KPA: f64 = 0.5;
        let d = vpd_kpa.max(D_REF_KPA);
        let g1 = self.medlyn_g1_kpa_sqrt;
        let ci = self.ambient_co2_ppm * g1 / (g1 + d.sqrt());
        let ci_ref = self.ambient_co2_ppm * g1 / (g1 + D_REF_KPA.sqrt());
        let phi = ((ci - GAMMA_STAR_25) / (ci + 2.0 * GAMMA_STAR_25)).max(0.0);
        let phi_ref = ((ci_ref - GAMMA_STAR_25) / (ci_ref + 2.0 * GAMMA_STAR_25)).max(1e-9);
        (phi / phi_ref).clamp(0.0, 1.0)
    }

    /// Peaked Arrhenius modifier of light-saturated capacity, 1.0 at 25 °C.
    pub fn temperature_photosynthesis_factor(&self, temp_k: f64) -> Result<f64> {
        if !temp_k.is_finite() || !(200.0..=350.0).contains(&temp_k) {
            return Err(Error::Invalid(
                "air temperature outside physiological range",
            ));
        }
        let arrhenius = (self.photo_ha_j_mol * (temp_k - T_REF_K)
            / (GAS_CONSTANT_J_MOL_K * temp_k * T_REF_K))
            .exp();
        let num = 1.0
            + ((T_REF_K * self.photo_ds_j_mol_k - self.photo_hd_j_mol)
                / (GAS_CONSTANT_J_MOL_K * T_REF_K))
                .exp();
        let den = 1.0
            + ((temp_k * self.photo_ds_j_mol_k - self.photo_hd_j_mol)
                / (GAS_CONSTANT_J_MOL_K * temp_k))
                .exp();
        let f = arrhenius * (num / den);
        if !f.is_finite() || f < 0.0 {
            return Err(Error::Invalid("temperature modifier overflow"));
        }
        Ok(f)
    }

    /// Q10 modifier of dark respiration, 1.0 at 25 °C.
    pub fn temperature_respiration_factor(&self, temp_k: f64) -> Result<f64> {
        if !temp_k.is_finite() || !(200.0..=350.0).contains(&temp_k) {
            return Err(Error::Invalid("air temperature outside respiration range"));
        }
        Ok(self.respiration_q10.powf((temp_k - T_REF_K) / 10.0))
    }

    /// Gross fixation after temperature scales the curve's light-saturated capacity.
    ///
    /// Both leaf curves satisfy A(I; f·A_max) = f·A(I/f; A_max). The ratio of the scaled to
    /// the unscaled curve at the plant's mean light is applied to the light model's own
    /// integrated rate, so light-limited leaves keep their quantum yield.
    pub(super) fn thermal_gross(
        &self,
        curve: LeafCurve,
        mean_ppfd: f64,
        gross_umol_m2_s: f64,
        factor: f64,
    ) -> Result<f64> {
        if gross_umol_m2_s <= 0. || mean_ppfd <= 0. || factor < 1e-9 {
            return Ok(0.);
        }
        let base = curve.evaluate(mean_ppfd)?.gross_umol_co2_m2_s;
        if base <= 0. {
            return Ok(gross_umol_m2_s * factor);
        }
        let scaled = factor * curve.evaluate(mean_ppfd / factor)?.gross_umol_co2_m2_s;
        Ok(gross_umol_m2_s * scaled / base)
    }

    /// FAO-56 water stress coefficient in [0, 1] from a store's water and capacity.
    pub fn soil_stress_beta(&self, water: f64, capacity: f64) -> f64 {
        if capacity <= 0.0 || !water.is_finite() {
            return 0.0;
        }
        let frac = (water / capacity).clamp(0.0, 1.0);
        let wp = self.wilting_capacity_fraction;
        let crit = wp + (1.0 - self.depletion_fraction_p) * (1.0 - wp);
        if frac <= wp {
            0.0
        } else if frac >= crit {
            1.0
        } else {
            (frac - wp) / (crit - wp)
        }
    }

    /// Water a root can extract from a store: the volume above wilting point.
    pub(super) fn extractable_m3(&self, water: f64, capacity: f64) -> f64 {
        (water - self.wilting_capacity_fraction * capacity).max(0.)
    }

    /// Medlyn et al. (2011) leaf stomatal conductance to water vapour (mol m⁻² s⁻¹).
    pub fn medlyn_leaf_conductance_mol(
        &self,
        net_assim_umol_m2_s: f64,
        vpd_kpa: f64,
        soil_beta: f64,
    ) -> f64 {
        let a = net_assim_umol_m2_s.max(0.0);
        let d = vpd_kpa.max(0.1);
        let g1 = self.medlyn_g1_kpa_sqrt * soil_beta.clamp(0.0, 1.0);
        self.medlyn_g0_mol_m2_s + 1.6 * (1.0 + g1 / d.sqrt()) * (a / self.ambient_co2_ppm)
    }

    /// Aerodynamic conductance (m s⁻¹) from the logarithmic wind profile (FAO-56 Eq. 4),
    /// with wind referenced 2 m above the surface.
    pub fn aerodynamic_conductance_m_s(&self, wind_m_s: f64, canopy_height_m: f64) -> f64 {
        let h = canopy_height_m.clamp(BARE_SOIL_HEIGHT_M, 35.0);
        let u = wind_m_s.max(0.5);
        let z_meas = h + 2.0;
        let d = 0.67 * h;
        let z0m = 0.123 * h;
        let z0h = 0.1 * z0m;
        let k = 0.41;
        let ra = ((z_meas - d) / z0m).ln() * ((z_meas - d) / z0h).ln() / (k * k * u);
        (1.0 / ra.max(5.0)).clamp(0.002, 0.25)
    }

    /// Penman–Monteith latent heat flux (W m⁻²) for absorbed energy `ae_w_m2` and the
    /// aerodynamic and surface conductances (m s⁻¹).
    pub fn penman_monteith_w_m2(
        &self,
        ae_w_m2: f64,
        temp_c: f64,
        vpd_kpa: f64,
        pressure_kpa: f64,
        g_a_m_s: f64,
        g_s_m_s: f64,
    ) -> Result<f64> {
        if g_s_m_s <= 1e-9 || g_a_m_s <= 0. {
            return Ok(0.0);
        }
        let delta = sat_vapour_slope_kpa_per_c(temp_c)?;
        let gamma = 0.000665 * pressure_kpa;
        let temp_k = temp_c + 273.15;
        let rho_a = (pressure_kpa * 1000.0) / (DRY_AIR_GAS_CONST_J_KG_K * temp_k);
        let num = delta * ae_w_m2.max(0.0) + rho_a * CP_AIR_J_KG_K * vpd_kpa.max(0.0) * g_a_m_s;
        let den = delta + gamma * (1.0 + g_a_m_s / g_s_m_s);
        let le = (num / den).max(0.0);
        if !le.is_finite() {
            return Err(Error::Invalid("Penman-Monteith overflow"));
        }
        Ok(le)
    }

    /// Air state and available energy for the forcing interval sampled at the step midpoint.
    pub(super) fn step_air(&self, conditions: &crate::garden::Conditions<'_>) -> Result<StepAir> {
        let interval = conditions.weather_interval();
        let open_ppfd = conditions.open_ppfd();
        let (shortwave, air) = step_shortwave_and_air(conditions)?;
        let net = net_radiation_w_m2(
            self.albedo,
            self.elevation_m,
            shortwave,
            air,
            conditions.sun_direction().up,
        )?;
        Ok(StepAir {
            temp_c: air.dry_bulb_k - 273.15,
            temp_k: air.dry_bulb_k,
            vpd_kpa: air.pressures()?.deficit_pa / 1000.0,
            pressure_kpa: crate::baselines::atmospheric_pressure_kpa(self.elevation_m)?,
            wind_m_s: interval.wind_east_m_s.hypot(interval.wind_north_m_s),
            net_radiation_w_m2: net.max(0.),
            open_ppfd,
            photosynthesis_factor: self.temperature_photosynthesis_factor(air.dry_bulb_k)?,
            respiration_factor: self.temperature_respiration_factor(air.dry_bulb_k)?,
        })
    }

    /// One plant's photosynthetic potential (mol C), respiration (mol C) and transpiration
    /// demand (m³) for the step.
    ///
    /// `mean_ppfd` and `gross_umol_m2_s` come from the scenario's light model. The plant
    /// absorbs the share of open-sky energy that its leaves receive as light, so shade from
    /// neighbours and buildings lowers its radiation load as well as its photosynthesis.
    /// `column_lai` is the leaf area index over the plant's soil column: leaves in a closed
    /// canopy share one aerodynamic pathway.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn plant_step_fluxes(
        &self,
        air: &StepAir,
        plant: &Plant,
        mean_ppfd: f64,
        gross_umol_m2_s: f64,
        two_leaf: Option<(f64, f64, f64)>,
        soil_beta: f64,
        column_lai: f64,
        step_seconds: i64,
    ) -> Result<(f64, f64, f64)> {
        let beta = soil_beta.clamp(0., 1.);
        let thermal = match two_leaf {
            Some((sunlit_share, sunlit_ppfd, shaded_ppfd)) => {
                let f = air.photosynthesis_factor;
                if f < 1e-9 || mean_ppfd <= 0. {
                    0.
                } else {
                    let g_sun = if sunlit_ppfd > 0. {
                        f * plant
                            .effective_leaf_response
                            .evaluate(sunlit_ppfd / f)?
                            .gross_umol_co2_m2_s
                    } else {
                        0.
                    };
                    let g_sh = if shaded_ppfd > 0. {
                        f * plant
                            .effective_leaf_response
                            .evaluate(shaded_ppfd / f)?
                            .gross_umol_co2_m2_s
                    } else {
                        0.
                    };
                    sunlit_share * g_sun + (1.0 - sunlit_share) * g_sh
                }
            }
            None => self.thermal_gross(
                plant.effective_leaf_response,
                mean_ppfd,
                gross_umol_m2_s,
                air.photosynthesis_factor,
            )?,
        };
        let co2_factor = self.co2_vpd_factor(air.vpd_kpa);
        let n_factor = plant.bio_state.as_ref().map_or(1.0, |b| b.nitrogen_factor);
        let gross_rate = thermal * co2_factor * n_factor * beta;
        let dark_rate = plant.effective_leaf_response.dark_respiration() * air.respiration_factor;
        let scale = plant.leaf_area_m2 * step_seconds as f64 * 1e-6;
        let potential = gross_rate * scale;
        let respiration = dark_rate * scale;
        if plant.leaf_area_m2 <= 0.0 {
            return Ok((potential, respiration, 0.0));
        }
        let net = (gross_rate - dark_rate).max(0.0);
        let gs_mol = self.medlyn_leaf_conductance_mol(net, air.vpd_kpa, beta);
        let molar_density = (air.pressure_kpa * 1000.0) / (GAS_CONSTANT_J_MOL_K * air.temp_k);
        let g_s = gs_mol / molar_density;
        let g_a =
            self.aerodynamic_conductance_m_s(air.wind_m_s, plant.height_m) / column_lai.max(1.0);
        let light_share = if air.open_ppfd > 0. {
            (mean_ppfd / air.open_ppfd).clamp(0., 1.)
        } else {
            0.
        };
        let le = self.penman_monteith_w_m2(
            air.net_radiation_w_m2 * light_share,
            air.temp_c,
            air.vpd_kpa,
            air.pressure_kpa,
            g_a,
            g_s,
        )?;
        let demand =
            le / (LAMBDA_J_KG * WATER_DENSITY_KG_M3) * plant.leaf_area_m2 * step_seconds as f64;
        if !demand.is_finite() {
            return Err(Error::Invalid("transpiration demand overflow"));
        }
        Ok((potential, respiration, demand.max(0.0)))
    }

    /// Potential evaporation from a fully wet patch at zero surface resistance.
    pub(super) fn film_depth_m(
        &self,
        air: &StepAir,
        canopy_height: Option<f64>,
        seconds: i64,
    ) -> Result<f64> {
        let share = if canopy_height.is_some() {
            1.
        } else {
            1. - self.soil_heat_flux_fraction
        };
        let ga = self
            .aerodynamic_conductance_m_s(air.wind_m_s, canopy_height.unwrap_or(BARE_SOIL_HEIGHT_M));
        let le = self.penman_monteith_w_m2(
            air.net_radiation_w_m2 * share,
            air.temp_c,
            air.vpd_kpa,
            air.pressure_kpa,
            ga,
            f64::INFINITY,
        )?;
        Ok(le * seconds as f64 / (LAMBDA_J_KG * WATER_DENSITY_KG_M3))
    }

    /// Evaporation (m³) from one column's surface soil store during the step.
    ///
    /// Only the fraction of ground the canopy leaves exposed evaporates (FAO-56 dual
    /// coefficient). Surface resistance rises as the store dries (Sellers et al. 1992), and
    /// the store can dry to half its wilting-point content (FAO-56 total evaporable water).
    pub(super) fn soil_evaporation_m3(
        &self,
        air: &StepAir,
        column_lai: f64,
        surface_water_m3: f64,
        surface_capacity_m3: f64,
        area_m2: f64,
        step_seconds: i64,
    ) -> Result<f64> {
        let floor = 0.5 * self.wilting_capacity_fraction * surface_capacity_m3;
        let evaporable = surface_water_m3 - floor;
        if evaporable <= 0. || surface_capacity_m3 <= 0. {
            return Ok(0.);
        }
        let exposed = (-super::canopy::SPHERICAL_DIFFUSE_EXTINCTION * column_lai.max(0.)).exp();
        // Sellers' wetness is relative to saturation; a store at field capacity is not saturated.
        let wetness =
            (surface_water_m3 / surface_capacity_m3).clamp(0., 1.) * self.field_capacity_saturation;
        let g_soil = 1. / (8.206 - 4.255 * wetness).exp();
        let g_a = self.aerodynamic_conductance_m_s(air.wind_m_s, BARE_SOIL_HEIGHT_M);
        let le = exposed
            * self.penman_monteith_w_m2(
                (1. - self.soil_heat_flux_fraction) * air.net_radiation_w_m2,
                air.temp_c,
                air.vpd_kpa,
                air.pressure_kpa,
                g_a,
                g_soil,
            )?;
        let volume = le / (LAMBDA_J_KG * WATER_DENSITY_KG_M3) * area_m2 * step_seconds as f64;
        if !volume.is_finite() {
            return Err(Error::Invalid("soil evaporation overflow"));
        }
        Ok(volume.clamp(0., evaporable))
    }

    /// Split a plant's demand across its stores in proportion to roots and local wetness,
    /// so uptake shifts toward wetter soil while the requested total is unchanged.
    pub(super) fn request_compensatory_water(
        &self,
        plant: &Plant,
        plant_index: usize,
        demand_m3: f64,
        soil_m3: &[f64],
        capacity_m3: &[f64],
        demands: &mut Vec<Demand<usize>>,
    ) {
        if plant.root_access.is_empty() {
            demands.push(Demand {
                cell: plant.cell,
                plant: plant_index,
                requested_m3: demand_m3,
            });
            return;
        }
        let mut weights = Vec::with_capacity(plant.root_access.len());
        let mut sum_w = 0.0;
        for access in &plant.root_access {
            let store = access.store as usize;
            let beta = self.soil_stress_beta(soil_m3[store], capacity_m3[store]);
            let w = (access.parts as f64) * (0.01 + beta);
            weights.push((access.store, w));
            sum_w += w;
        }
        if sum_w <= 0.0 {
            soil::request_water(plant, plant_index, demand_m3, demands);
            return;
        }
        for (store, w) in weights {
            let share = demand_m3 * (w / sum_w);
            if share > 0.0 {
                demands.push(Demand {
                    cell: CellId(store),
                    plant: plant_index,
                    requested_m3: share,
                });
            }
        }
    }

    /// Whole-plant water stress in [0, 1]. The root-weighted stress index ω is divided by
    /// the critical value ω_c, so a plant with enough roots in wet soil is unstressed.
    pub(super) fn plant_soil_beta(
        &self,
        plant: &Plant,
        soil_m3: &[f64],
        capacity_m3: &[f64],
    ) -> f64 {
        if plant.root_access.is_empty() {
            let store = plant.cell.0 as usize;
            return self.soil_stress_beta(soil_m3[store], capacity_m3[store]);
        }
        let mut num = 0.0;
        let mut den = 0.0;
        for access in &plant.root_access {
            let store = access.store as usize;
            let beta = self.soil_stress_beta(soil_m3[store], capacity_m3[store]);
            let parts = access.parts as f64;
            num += parts * beta;
            den += parts;
        }
        if den > 0.0 {
            (num / den / self.compensation_critical_stress).min(1.0)
        } else {
            0.0
        }
    }

    pub(super) fn component_hashes(&self, hashes: &mut BTreeMap<&'static str, String>) {
        hashes.insert(PHYSIOLOGY_MODEL, checksum(include_bytes!("physiology.rs")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn co2_vpd_factor_is_unity_at_reference_and_decreases_in_dry_air() {
        let p = WaterEnergyPhysiology {
            model: PHYSIOLOGY_MODEL.into(),
            ..Default::default()
        };
        let at_ref = p.co2_vpd_factor(0.5);
        assert!((at_ref - 1.0).abs() < 1e-12);
        let moderate = p.co2_vpd_factor(1.5);
        let dry = p.co2_vpd_factor(3.5);
        assert!(moderate < at_ref);
        assert!(dry < moderate);
        assert!(dry > 0.7);
    }

    #[test]
    fn stomatal_conductance_decreases_with_vpd_and_soil_drying() {
        let p = WaterEnergyPhysiology::default();
        let wet_low_vpd = p.medlyn_leaf_conductance_mol(12.0, 0.5, 1.0);
        let wet_high_vpd = p.medlyn_leaf_conductance_mol(12.0, 3.0, 1.0);
        let dry_high_vpd = p.medlyn_leaf_conductance_mol(12.0, 3.0, 0.2);
        assert!(wet_low_vpd > wet_high_vpd);
        assert!(wet_high_vpd > dry_high_vpd);
    }

    #[test]
    fn temperature_response_peaks_near_optimum_and_q10_doubles_per_10c() -> Result<()> {
        let p = WaterEnergyPhysiology::default();
        assert!((p.temperature_photosynthesis_factor(298.15)? - 1.0).abs() < 1e-12);
        assert!(p.temperature_photosynthesis_factor(283.15)? < 1.0);
        assert!(p.temperature_photosynthesis_factor(320.15)? < 1.0);
        assert!((p.temperature_respiration_factor(308.15)? - 2.0).abs() < 1e-12);
        assert!((p.temperature_respiration_factor(288.15)? - 0.5).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn temperature_scales_capacity_and_leaves_light_limited_fixation_alone() -> Result<()> {
        let p = WaterEnergyPhysiology::default();
        let curve = LeafCurve::from(LeafResponse {
            quantum_yield_mol_co2_per_mol_photons: 0.05,
            gross_capacity_umol_co2_m2_s: 20.,
            curvature: 0.7,
            dark_respiration_umol_co2_m2_s: 1.,
        });
        let cold = p.temperature_photosynthesis_factor(278.15)?;
        let dim = curve.evaluate(5.)?.gross_umol_co2_m2_s;
        let bright = curve.evaluate(2500.)?.gross_umol_co2_m2_s;
        // Deep shade is limited by photons: cold air barely changes it.
        assert!(p.thermal_gross(curve, 5., dim, cold)? > 0.97 * dim);
        // Full sun is limited by capacity: cold air scales it almost in proportion.
        let cold_bright = p.thermal_gross(curve, 2500., bright, cold)?;
        assert!((cold_bright / bright - cold).abs() < 0.03);
        assert_eq!(p.thermal_gross(curve, 0., 0., cold)?, 0.);
        Ok(())
    }

    #[test]
    fn clouds_cut_available_energy_and_drying_or_shaded_soil_evaporates_less() -> Result<()> {
        // Midday, 25 °C, 50 % humidity, sun 64° above the horizon.
        let air = crate::weather::Air {
            dry_bulb_k: 298.15,
            relative_humidity: 0.5,
        };
        let clear = available_energy_w_m2(0.23, 0., 0.75 * 1361. * 0.9, air, 0.9)?;
        let cloudy = available_energy_w_m2(0.23, 0., 0.25 * 1361. * 0.9, air, 0.9)?;
        let night = available_energy_w_m2(0.23, 0., 0., air, -0.5)?;
        // 0.77 × 919 W m⁻² less about 86 W m⁻² net longwave, less 10 % soil heat flux.
        assert!(
            (clear - 559.).abs() < 15.,
            "clear-sky available energy {clear}"
        );
        assert!(cloudy < 0.4 * clear && cloudy > 0.);
        assert!(night < 0.);

        let p = WaterEnergyPhysiology::default();
        let step = StepAir {
            temp_c: 25.,
            temp_k: 298.15,
            vpd_kpa: 1.6,
            pressure_kpa: 101.3,
            wind_m_s: 2.,
            net_radiation_w_m2: clear / 0.9,
            open_ppfd: 1800.,
            photosynthesis_factor: 1.,
            respiration_factor: 1.,
        };
        let wet = p.soil_evaporation_m3(&step, 0., 0.030, 0.030, 1., 3600)?;
        let half = p.soil_evaporation_m3(&step, 0., 0.015, 0.030, 1., 3600)?;
        let shaded = p.soil_evaporation_m3(&step, 3., 0.030, 0.030, 1., 3600)?;
        let dry = p.soil_evaporation_m3(&step, 0., 0.006, 0.030, 1., 3600)?;
        // Bare soil at field capacity loses a few tenths of a millimetre an hour at noon.
        assert!(
            (0.0001..0.0006).contains(&wet),
            "wet soil evaporation {wet}"
        );
        // Field capacity is 55 % of saturation, so Sellers' resistance is 353 s m⁻¹ there
        // and 1,137 s m⁻¹ at half of field capacity.
        assert!(half < 0.65 * wet && half > 0.3 * wet);
        // A soil taken as saturated at field capacity (resistance 52 s m⁻¹) evaporates far
        // more: the error the third field test found.
        let saturated = WaterEnergyPhysiology {
            field_capacity_saturation: 1.,
            ..WaterEnergyPhysiology::default()
        }
        .soil_evaporation_m3(&step, 0., 0.030, 0.030, 1., 3600)?;
        assert!(saturated > 1.5 * wet, "{saturated} against {wet}");
        // A third of the ground's net radiation goes into the soil as heat.
        let no_soil_heat = WaterEnergyPhysiology {
            soil_heat_flux_fraction: 0.,
            ..WaterEnergyPhysiology::default()
        }
        .soil_evaporation_m3(&step, 0., 0.030, 0.030, 1., 3600)?;
        assert!(no_soil_heat > wet);
        assert!(
            (shaded / wet - (-super::canopy::SPHERICAL_DIFFUSE_EXTINCTION * 3.0).exp()).abs()
                < 1e-12
        );
        assert_eq!(dry, 0.);
        Ok(())
    }
}
