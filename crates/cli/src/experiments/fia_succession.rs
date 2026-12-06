//! Repeat forest inventory succession evaluation on USFS FIA New Jersey plots scored through
//! `ecosim::living::Run` (`cohort-landscape-clock`).
//!
//! Dataset provenance, terms, and split log: `data/sites/fia-nj/PROVENANCE.md`.
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{COHORT_PRODUCTION_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run, SECONDS_PER_YEAR},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-nj-cohort-succession";

const PLOTS_CSV: &str = include_str!("../../../../data/sites/fia-nj/plots.csv");
const COHORTS_CSV: &str = include_str!("../../../../data/sites/fia-nj/cohorts.csv");
pub(super) const WEATHER_CSV: &str =
    include_str!("../../../../data/sites/fia-nj/nasa-power-daily.csv");

/// Where a set of plots is, and which cohort clock runs them.
pub(super) struct Region {
    pub(super) latitude_deg: f64,
    pub(super) longitude_deg: f64,
    pub(super) model: &'static str,
    /// Fertility rating of the soil class.
    pub(super) fertility: Option<f64>,
}

pub(super) const NEW_JERSEY: Region = Region {
    latitude_deg: 39.95,
    longitude_deg: -74.55,
    model: COHORT_PRODUCTION_MODEL,
    fertility: None,
};
const MOL_C_PER_MG: f64 = 1.0e6 / 12.011;

pub(super) const GUILDS: [&str; 6] = [
    "pitch_yellow_pine",
    "other_conifer",
    "oak_hickory",
    "red_maple_sweetgum",
    "birch_tulip_pioneer",
    "beech_sugar_maple_tolerant",
];

pub(crate) fn guild_index(name: &str) -> Result<usize> {
    GUILDS
        .iter()
        .position(|&g| g == name)
        .ok_or_else(|| format!("unknown guild {name}").into())
}

#[derive(Clone, Debug)]
pub(super) struct CohortRow {
    pub(super) guild: usize,
    pub(super) stems_ha: f64,
    pub(super) agb_c_mg_ha: f64,
    pub(super) bg_c_mg_ha: f64,
    pub(super) foliage_c_mg_ha: f64,
}

#[derive(Clone, Debug)]
pub(super) struct PlotRow {
    pub(super) held_out: bool,
    pub(super) invyr_1: i32,
    pub(super) remper_yr: f64,
    pub(super) stand_age_1: u16,
    pub(super) agb_c_1: f64,
    pub(super) agb_c_2: f64,
    pub(super) stems_1: f64,
    pub(super) stems_2: f64,
    pub(super) open_cohorts: Vec<CohortRow>,
    pub(super) close_guild_agb: [f64; 6],
    /// Multiplier on the region's fertility rating for this plot (1 where none is stated).
    pub(super) site_quality: f64,
    /// Seedlings below the tally size at the opening visit, stems/ha by guild. Used only by
    /// runs that declare a seedling bank.
    pub(super) open_seedlings: [f64; 6],
}

pub(super) fn load_undisturbed_plots() -> Result<Vec<PlotRow>> {
    let mut open_map: BTreeMap<String, Vec<CohortRow>> = BTreeMap::new();
    let mut close_map: BTreeMap<String, [f64; 6]> = BTreeMap::new();

    for row in csv::Reader::from_reader(COHORTS_CSV.as_bytes()).records() {
        let r = row?;
        let loc = r[0].to_owned();
        let visit: u8 = r[1].parse()?;
        let guild = guild_index(&r[2])?;
        let stems_ha: f64 = r[3].parse()?;
        let agb_c_mg_ha: f64 = r[4].parse()?;
        let bg_c_mg_ha: f64 = r[5].parse()?;
        let foliage_c_mg_ha: f64 = r[6].parse()?;
        if visit == 1 {
            open_map.entry(loc).or_default().push(CohortRow {
                guild,
                stems_ha,
                agb_c_mg_ha,
                bg_c_mg_ha,
                foliage_c_mg_ha,
            });
        } else if visit == 2 {
            close_map.entry(loc).or_insert([0.0; 6])[guild] += agb_c_mg_ha;
        }
    }

    let mut plots = Vec::new();
    for row in csv::Reader::from_reader(PLOTS_CSV.as_bytes()).records() {
        let r = row?;
        if &r[2] != "undisturbed" {
            continue;
        }
        let loc = r[0].to_owned();
        let held_out = match &r[1] {
            "development" => false,
            "held_out" => true,
            other => return Err(format!("unknown split {other}").into()),
        };
        let open_cohorts = open_map
            .remove(&loc)
            .ok_or_else(|| format!("missing visit-1 cohorts for {loc}"))?;
        let close_guild_agb = close_map.remove(&loc).unwrap_or([0.0; 6]);
        plots.push(PlotRow {
            held_out,
            invyr_1: r[7].parse()?,
            remper_yr: r[9].parse()?,
            stand_age_1: r[10].parse::<u16>()?.clamp(5, 250),
            agb_c_1: r[11].parse()?,
            agb_c_2: r[12].parse()?,
            stems_1: r[15].parse()?,
            stems_2: r[16].parse()?,
            open_cohorts,
            close_guild_agb,
            site_quality: 1.0,
            open_seedlings: [0.0; 6],
        });
    }
    Ok(plots)
}

#[derive(Clone, Copy)]
pub(crate) struct DailyWeather {
    pub(crate) doy: u32,
    pub(crate) t_mean_c: f64,
    pub(crate) rain_mm: f64,
    pub(crate) rh_pct: f64,
    pub(crate) sw_mj_m2_day: f64,
    pub(crate) wind_m_s: f64,
}

pub(crate) fn load_weather_by_year(csv: &str) -> Result<BTreeMap<i32, Vec<DailyWeather>>> {
    let data_start = csv
        .find("YEAR,")
        .ok_or("missing NASA POWER header in inventory weather")?;
    let mut reader = csv::Reader::from_reader(&csv.as_bytes()[data_start..]);
    let mut by_year: BTreeMap<i32, Vec<DailyWeather>> = BTreeMap::new();
    let mut prev = [6.0_f64, 18.0, 3.0, 70.0, 14.0, 2.0];
    for row in reader.records() {
        let r = row?;
        let year: i32 = r[0].trim().parse()?;
        let doy: u32 = r[1].trim().parse()?;
        let mut vals = [0.0_f64; 6];
        for (k, v) in vals.iter_mut().enumerate() {
            let parsed: f64 = r[k + 2].trim().parse()?;
            *v = if parsed <= -900.0 { prev[k] } else { parsed };
        }
        prev = vals;
        by_year.entry(year).or_default().push(DailyWeather {
            doy,
            t_mean_c: 0.5 * (vals[0] + vals[1]),
            rain_mm: vals[2].max(0.0),
            rh_pct: vals[3].clamp(10.0, 99.0),
            sw_mj_m2_day: vals[4].max(0.5),
            wind_m_s: vals[5].max(0.2),
        });
    }
    Ok(by_year)
}

/// FAO-56 Eq. 21 daylight duration (s) and solar elevation sine integral (s) at a latitude.
fn sine_seconds(doy: u32, latitude_deg: f64) -> (f64, f64) {
    let phi = latitude_deg.to_radians();
    let dec = 0.409 * (2.0 * std::f64::consts::PI * f64::from(doy) / 365.0 - 1.39).sin();
    let sunset = (-phi.tan() * dec.tan()).clamp(-1.0, 1.0).acos();
    let daylight = (2.0 * sunset * 86_400.0) / (2.0 * std::f64::consts::PI);
    let integral = (86_400.0 / std::f64::consts::PI)
        * (sunset * phi.sin() * dec.sin() + phi.cos() * dec.cos() * sunset.sin());
    (daylight, integral)
}

/// Build monthly forcing intervals covering `years` whole 365-day years from `start_year`.
/// Each year uses the real NASA POWER daily observations for that calendar year (clamped to
/// available records), divided into 12 equal-duration windows summing to `SECONDS_PER_YEAR`.
/// The cohort clock reads air temperature directly and receives measured irradiance.
pub(super) fn build_monthly_forcing(
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    start_year: i32,
    years: i64,
    region: &Region,
) -> Result<(i64, i64, Vec<Value>)> {
    let origin = chrono::NaiveDate::from_ymd_opt(start_year, 1, 1)
        .ok_or("invalid start year")?
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp();
    let min_yr = *weather.keys().next().ok_or("empty weather")?;
    let max_yr = *weather.keys().next_back().ok_or("empty weather")?;

    let mut forcing = Vec::with_capacity((years * 12) as usize);
    let mut cursor = origin;

    for y_off in 0..years {
        let cal_year = (start_year + y_off as i32).clamp(min_yr, max_yr);
        let days = &weather[&cal_year];
        let year_start = origin + y_off * SECONDS_PER_YEAR;
        for m in 0..12_i64 {
            let a = year_start + (SECONDS_PER_YEAR * m) / 12;
            let b = year_start + (SECONDS_PER_YEAR * (m + 1)) / 12;
            let doy_start = (m * 365 / 12) as u32 + 1;
            let doy_end = ((m + 1) * 365 / 12) as u32;
            let mut n = 0.0_f64;
            let mut sum_beam_w = 0.0;
            let mut sum_diff_w = 0.0;
            let mut sum_rain_m = 0.0;
            let mut sum_t = 0.0;
            let mut sum_rh = 0.0;
            let mut sum_wind = 0.0;
            for d in days {
                if d.doy >= doy_start && d.doy <= doy_end {
                    let (daylight, integral) = sine_seconds(d.doy, region.latitude_deg);
                    let diff_mj = 0.35 * d.sw_mj_m2_day;
                    let dir_mj = (d.sw_mj_m2_day - diff_mj).max(0.0);
                    sum_diff_w += (diff_mj * 1e6) / daylight;
                    sum_beam_w += (dir_mj * 1e6) / integral;
                    sum_rain_m += d.rain_mm / 1000.0;
                    sum_t += d.t_mean_c;
                    sum_rh += d.rh_pct / 100.0;
                    sum_wind += d.wind_m_s;
                    n += 1.0;
                }
            }
            let n = n.max(1.0);
            let mean_t = sum_t / n;
            forcing.push(json!({
                "start": a,
                "end": b,
                "direct_normal_ppfd": ((sum_beam_w / n) * PPFD_UMOL_PER_J_SHORTWAVE * 10.0).round() / 10.0,
                "diffuse_horizontal_ppfd": ((sum_diff_w / n) * PPFD_UMOL_PER_J_SHORTWAVE * 10.0).round() / 10.0,
                "air": {
                    "dry_bulb_k": ((mean_t + 273.15) * 100.0).round() / 100.0,
                    "relative_humidity": ((sum_rh / n) * 10_000.0).round() / 10_000.0,
                },
                "rain_m": (sum_rain_m * 100_000.0).round() / 100_000.0,
                "wind_east_m_s": ((sum_wind / n) * 100.0).round() / 100.0,
                "wind_north_m_s": 0.0,
            }));
            cursor = b;
        }
    }
    Ok((origin, cursor, forcing))
}

/// Published Eastern US temperate forest guild traits (Burns & Honkala 1990 Silvics of North
/// America; Reich et al. 1998; Wright et al. 2004 GLOPNET; DeLucia et al. 2007 temperate forest
/// autotrophic respiration CUE ~0.45). Nothing fitted to NJ FIA plots.
pub(crate) fn nj_guild_species() -> Value {
    json!([
        {
            "taxon": "Pinus rigida / yellow pine guild",
            "provenance": "Burns & Honkala (1990) Silvics; Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.045,
                "gross_capacity_umol_co2_m2_s": 8.5,
                "curvature": 0.72,
                "dark_respiration_umol_co2_m2_s": 0.65
            },
            "leaf_m2_per_mol_leaf_c": 0.16,
            "light_extinction_k": 0.50,
            "water_m3_per_mol_gross_c": 0.0022,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.28,
            "root_allocation": 0.25,
            "wood_maintenance_per_year": 0.050,
            "root_maintenance_per_year": 0.30,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.40,
            "max_age_years": 200,
            "annual_background_mortality": 0.011,
            "maturity_age_years": 15,
            "shade_tolerance": 0.20,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 20
        },
        {
            "taxon": "Chamaecyparis / tolerant conifer guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.048,
                "gross_capacity_umol_co2_m2_s": 7.5,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.55
            },
            "leaf_m2_per_mol_leaf_c": 0.18,
            "light_extinction_k": 0.52,
            "water_m3_per_mol_gross_c": 0.0020,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.26,
            "root_allocation": 0.25,
            "wood_maintenance_per_year": 0.045,
            "root_maintenance_per_year": 0.28,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.30,
            "max_age_years": 250,
            "annual_background_mortality": 0.009,
            "maturity_age_years": 20,
            "shade_tolerance": 0.75,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 20
        },
        {
            "taxon": "Quercus / Carya upland oak-hickory guild",
            "provenance": "Burns & Honkala (1990); Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.050,
                "gross_capacity_umol_co2_m2_s": 11.5,
                "curvature": 0.74,
                "dark_respiration_umol_co2_m2_s": 0.75
            },
            "leaf_m2_per_mol_leaf_c": 0.30,
            "light_extinction_k": 0.55,
            "water_m3_per_mol_gross_c": 0.0024,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.34,
            "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.050,
            "root_maintenance_per_year": 0.32,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95,
            "max_age_years": 250,
            "annual_background_mortality": 0.010,
            "maturity_age_years": 25,
            "shade_tolerance": 0.45,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.5,
            "max_recruits_per_cell": 18
        },
        {
            "taxon": "Acer rubrum / Liquidambar / Nyssa generalist guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.052,
                "gross_capacity_umol_co2_m2_s": 10.5,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.70
            },
            "leaf_m2_per_mol_leaf_c": 0.34,
            "light_extinction_k": 0.56,
            "water_m3_per_mol_gross_c": 0.0025,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.34,
            "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.052,
            "root_maintenance_per_year": 0.32,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95,
            "max_age_years": 180,
            "annual_background_mortality": 0.011,
            "maturity_age_years": 15,
            "shade_tolerance": 0.70,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 25
        },
        {
            "taxon": "Liriodendron / Betula pioneer hardwood guild",
            "provenance": "Burns & Honkala (1990); Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.054,
                "gross_capacity_umol_co2_m2_s": 13.5,
                "curvature": 0.72,
                "dark_respiration_umol_co2_m2_s": 0.85
            },
            "leaf_m2_per_mol_leaf_c": 0.38,
            "light_extinction_k": 0.52,
            "water_m3_per_mol_gross_c": 0.0028,
            "growth_fraction": 0.68,
            "leaf_allocation": 0.32,
            "root_allocation": 0.22,
            "wood_maintenance_per_year": 0.055,
            "root_maintenance_per_year": 0.34,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95,
            "max_age_years": 150,
            "annual_background_mortality": 0.014,
            "maturity_age_years": 15,
            "shade_tolerance": 0.25,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 25
        },
        {
            "taxon": "Fagus / Acer saccharum tolerant hardwood guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.052,
                "gross_capacity_umol_co2_m2_s": 9.8,
                "curvature": 0.76,
                "dark_respiration_umol_co2_m2_s": 0.65
            },
            "leaf_m2_per_mol_leaf_c": 0.36,
            "light_extinction_k": 0.58,
            "water_m3_per_mol_gross_c": 0.0023,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.34,
            "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.045,
            "root_maintenance_per_year": 0.28,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95,
            "max_age_years": 260,
            "annual_background_mortality": 0.009,
            "maturity_age_years": 25,
            "shade_tolerance": 0.85,
            "dispersal_radius_cells": 0,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 20
        }
    ])
}

pub(super) struct PlotSimulation {
    pub(super) sim_agb_2: f64,
    pub(super) sim_stems_2: f64,
    pub(super) sim_guild_agb: [f64; 6],
    pub(super) sim_wood_total: f64,
    pub(super) sim_reserve_total: f64,
    /// Stems that graduated from the seedling bank over the interval, by guild; zero without
    /// a bank.
    pub(super) sim_graduated: [f64; 6],
    /// Seedlings in the bank at the close, by guild; zero without a bank.
    pub(super) sim_seedlings: [f64; 6],
}

pub(super) fn simulate_plots(
    plots: &[&PlotRow],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    region: &Region,
) -> Result<(Vec<PlotSimulation>, f64, f64)> {
    simulate_plots_with(plots, weather, region, None)
}

/// As `simulate_plots`; with `regeneration`, every plot opens a seedling bank from its
/// counted seedlings under those rules (`regeneration-bank`, without `initial_seedlings`).
pub(super) fn simulate_plots_with(
    plots: &[&PlotRow],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    region: &Region,
    regeneration: Option<&Value>,
) -> Result<(Vec<PlotSimulation>, f64, f64)> {
    // Group plots by (invyr_1, whole_years) so each calendar window runs in one `Run`.
    let mut groups: BTreeMap<(i32, i64), Vec<usize>> = BTreeMap::new();
    for (idx, p) in plots.iter().enumerate() {
        let years = p.remper_yr.round().clamp(1.0, 12.0) as i64;
        groups.entry((p.invyr_1, years)).or_default().push(idx);
    }

    let mut out: Vec<Option<PlotSimulation>> = (0..plots.len()).map(|_| None).collect();
    let mut max_carbon_res = 0.0_f64;
    let mut max_water_res = 0.0_f64;

    for ((start_year, years), member_indices) in groups {
        let (_origin, end_s, forcing) = build_monthly_forcing(weather, start_year, years, region)?;
        let n_cells = member_indices.len();
        let mut init_cohorts = Vec::new();
        for (cell_idx, &plot_idx) in member_indices.iter().enumerate() {
            let p = plots[plot_idx];
            for c in &p.open_cohorts {
                let leaf_mol = (c.foliage_c_mg_ha * MOL_C_PER_MG).max(1.0);
                let wood_mol = (c.agb_c_mg_ha - c.foliage_c_mg_ha).max(0.05) * MOL_C_PER_MG;
                let root_mol = (c.bg_c_mg_ha * MOL_C_PER_MG).max(1.0);
                let reserve_mol = 0.08 * (wood_mol + root_mol);
                init_cohorts.push(json!({
                    "cell": cell_idx as u32,
                    "species": c.guild as u16,
                    "age_years": p.stand_age_1,
                    "stems": c.stems_ha.round().max(1.0) as u32,
                    "leaf_mol_c": leaf_mol,
                    "wood_mol_c": wood_mol,
                    "root_mol_c": root_mol,
                    "reserve_mol_c": reserve_mol,
                }));
            }
        }

        // One soil for every plot, optionally scaled by per-plot fertility rating.
        let soil = |quality: f64| {
            let mut soil = json!({
                "name": "coastal-plain-upland-loam",
                "provenance": "USDA NRCS NJ sandy loam / silt loam available water capacity (0.22 m over 1.5 m root zone)",
                "capacity_m": 0.22,
                "initial_water_m": 0.16,
            });
            if let Some(fertility) = region.fertility {
                soil["fertility"] = json!((fertility * quality).clamp(0.05, 2.0));
            }
            soil
        };
        let (soil_classes, cell_soil_class): (Vec<Value>, Vec<u16>) = if region.fertility.is_some()
        {
            (
                member_indices
                    .iter()
                    .map(|&i| soil(plots[i].site_quality))
                    .collect(),
                (0..n_cells as u16).collect(),
            )
        } else {
            (vec![soil(1.0)], vec![0u16; n_cells])
        };
        let mut scenario = json!({
            "model": "living-garden",
            "step_seconds": SECONDS_PER_YEAR / 12,
            "environment": {
                "schema": 1,
                "model": "synthetic-garden-environment",
                "site": { "latitude_deg": region.latitude_deg, "longitude_deg": region.longitude_deg },
                "grid": { "columns": 1, "rows": 1, "width_m": 100.0 },
                "capacity_m": [0.22],
                "initial_water_m": [0.16],
                "forcing": forcing,
            },
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.05,
                "gross_capacity_umol_co2_m2_s": 12.0,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.5,
            },
            "leaf_m2_per_mol_structural_c": 0.3,
            "water_m3_per_mol_gross_c": 0.0024,
            "growth_fraction": 0.65,
            "cohort_landscape": {
                "model": region.model,
                "provenance": "USFS FIA repeat inventory succession run.",
                "grid": { "columns": n_cells as u32, "rows": 1, "width_m": 100.0 },
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 20261206_u64.wrapping_add(start_year as u64 * 100 + years as u64),
                "litter_decay_per_year": 0.45,
                "dead_wood_decay_per_year": 0.08,
                "soil_classes": soil_classes,
                "species": nj_guild_species(),
                "layout": {
                    "kind": "explicit",
                    "cell_soil_class": cell_soil_class,
                    "cohorts": init_cohorts,
                },
            },
            "plants": [],
            "events": [],
        });

        if let Some(rules) = regeneration {
            let mut rules = rules.clone();
            let mut initial = Vec::new();
            for (cell_idx, &plot_idx) in member_indices.iter().enumerate() {
                for (guild, &stems) in plots[plot_idx].open_seedlings.iter().enumerate() {
                    if stems >= 0.5 {
                        initial.push(json!({
                            "cell": cell_idx as u32,
                            "species": guild as u16,
                            "stems": stems.round() as u32,
                        }));
                    }
                }
            }
            rules["initial_seedlings"] = json!(initial);
            scenario["cohort_landscape"]["regeneration"] = rules;
        }

        let bytes = serde_json::to_vec(&scenario)?;
        let mut run = Run::from_json(&bytes)?;
        let state = run.seek(Tick(end_s))?;
        max_carbon_res = max_carbon_res.max(state.budget.carbon_residual_mol_c.abs());
        max_water_res = max_water_res.max(state.budget.water_residual_m3.abs());

        let landscape = state
            .cohort_landscape
            .as_ref()
            .ok_or("missing cohort landscape state")?;
        for (cell_idx, &plot_idx) in member_indices.iter().enumerate() {
            let cohorts = landscape.cell_cohorts(cell_idx);
            let mut guild_agb = [0.0_f64; 6];
            let mut stems = 0.0_f64;
            let mut wood = 0.0_f64;
            let mut reserve = 0.0_f64;
            for c in cohorts {
                let agb_mg = (c.wood_mol_c + c.leaf_mol_c) / MOL_C_PER_MG;
                guild_agb[usize::from(c.species)] += agb_mg;
                stems += f64::from(c.stems);
                wood += c.wood_mol_c;
                reserve += c.reserve_mol_c;
            }
            let total_agb: f64 = guild_agb.iter().sum();
            // Scale simulated change linearly to exact plot REMPER if fractional years differ slightly.
            let p = plots[plot_idx];
            let year_scale = p.remper_yr / (years as f64);
            let adj_agb = p.agb_c_1 + (total_agb - p.agb_c_1) * year_scale;
            let adj_stems = (p.stems_1 + (stems - p.stems_1) * year_scale).max(0.0);
            let mut sim_graduated = [0.0_f64; 6];
            let mut sim_seedlings = [0.0_f64; 6];
            for (guild, &n) in landscape.cell_graduated(cell_idx).iter().enumerate() {
                sim_graduated[guild] = f64::from(n) * year_scale;
            }
            for (guild, &n) in landscape.cell_seedlings(cell_idx).iter().enumerate() {
                sim_seedlings[guild] = f64::from(n);
            }
            out[plot_idx] = Some(PlotSimulation {
                sim_graduated,
                sim_seedlings,
                sim_agb_2: adj_agb,
                sim_stems_2: adj_stems,
                sim_guild_agb: guild_agb,
                sim_wood_total: wood,
                sim_reserve_total: reserve,
            });
        }
    }

    let sims = out
        .into_iter()
        .map(|s| s.ok_or_else(|| "missing simulated plot".into()))
        .collect::<Result<Vec<_>>>()?;
    Ok((sims, max_carbon_res, max_water_res))
}

struct DevBaseline {
    mean_dagb: f64,
    mean_dagb_per_yr: f64,
    mean_dstems: f64,
    mean_dstems_per_yr: f64,
}

fn fit_dev_baseline(dev_plots: &[&PlotRow]) -> DevBaseline {
    let n = dev_plots.len() as f64;
    let sum_dagb: f64 = dev_plots.iter().map(|p| p.agb_c_2 - p.agb_c_1).sum();
    let sum_yr: f64 = dev_plots.iter().map(|p| p.remper_yr).sum();
    let sum_dstems: f64 = dev_plots.iter().map(|p| p.stems_2 - p.stems_1).sum();
    DevBaseline {
        mean_dagb: sum_dagb / n,
        mean_dagb_per_yr: sum_dagb / sum_yr,
        mean_dstems: sum_dstems / n,
        mean_dstems_per_yr: sum_dstems / sum_yr,
    }
}

fn score_split(
    plots: &[&PlotRow],
    dev_base: &DevBaseline,
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    role: &str,
) -> Result<Value> {
    let (sims, max_c_res, max_w_res) = simulate_plots(plots, weather, &NEW_JERSEY)?;

    let mut e_agb = Errors::default();
    let mut b_zero_agb = Errors::default();
    let mut b_mean_agb = Errors::default();
    let mut b_rate_agb = Errors::default();

    let mut e_stems = Errors::default();
    let mut b_zero_stems = Errors::default();
    let mut b_mean_stems = Errors::default();
    let mut b_rate_stems = Errors::default();

    let mut e_comp = Errors::default();
    let mut b_zero_comp = Errors::default();

    let mut sum_obs_agb1 = 0.0;
    let mut sum_obs_agb2 = 0.0;
    let mut sum_sim_agb2 = 0.0;
    let mut sum_obs_stems1 = 0.0;
    let mut sum_obs_stems2 = 0.0;
    let mut sum_sim_stems2 = 0.0;
    let mut sum_wood = 0.0;
    let mut sum_reserve = 0.0;
    let mut extinct_plots = 0usize;

    for (p, sim) in plots.iter().zip(&sims) {
        let obs_dagb = p.agb_c_2 - p.agb_c_1;
        let sim_dagb = sim.sim_agb_2 - p.agb_c_1;
        e_agb.add(sim_dagb, obs_dagb);
        b_zero_agb.add(0.0, obs_dagb);
        b_mean_agb.add(dev_base.mean_dagb, obs_dagb);
        b_rate_agb.add(dev_base.mean_dagb_per_yr * p.remper_yr, obs_dagb);

        let obs_dstems = p.stems_2 - p.stems_1;
        let sim_dstems = sim.sim_stems_2 - p.stems_1;
        e_stems.add(sim_dstems, obs_dstems);
        b_zero_stems.add(0.0, obs_dstems);
        b_mean_stems.add(dev_base.mean_dstems, obs_dstems);
        b_rate_stems.add(dev_base.mean_dstems_per_yr * p.remper_yr, obs_dstems);

        let mut open_guild = [0.0_f64; 6];
        for c in &p.open_cohorts {
            open_guild[c.guild] += c.agb_c_mg_ha;
        }
        for (g, &open_val) in open_guild.iter().enumerate() {
            e_comp.add(sim.sim_guild_agb[g], p.close_guild_agb[g]);
            b_zero_comp.add(open_val, p.close_guild_agb[g]);
        }

        sum_obs_agb1 += p.agb_c_1;
        sum_obs_agb2 += p.agb_c_2;
        sum_sim_agb2 += sim.sim_agb_2;
        sum_obs_stems1 += p.stems_1;
        sum_obs_stems2 += p.stems_2;
        sum_sim_stems2 += sim.sim_stems_2;
        sum_wood += sim.sim_wood_total;
        sum_reserve += sim.sim_reserve_total;
        if sim.sim_stems_2 <= 0.0 {
            extinct_plots += 1;
        }
    }

    let n = plots.len() as f64;
    let m_agb = e_agb.metrics()?;
    let m_zero_agb = b_zero_agb.metrics()?;
    let m_mean_agb = b_mean_agb.metrics()?;
    let m_rate_agb = b_rate_agb.metrics()?;

    let mean_obs_agb2 = sum_obs_agb2 / n;
    let mean_sim_agb2 = sum_sim_agb2 / n;
    let reserve_to_wood = sum_reserve / sum_wood.max(1e-9);
    let floor_ok =
        max_c_res < 1e-4 && max_w_res < 1e-6 && reserve_to_wood < 1.0 && extinct_plots == 0;

    Ok(json!({
        "role": role,
        "plots": plots.len(),
        "mean_open_agb_c_mg_ha": sum_obs_agb1 / n,
        "mean_obs_close_agb_c_mg_ha": mean_obs_agb2,
        "mean_sim_close_agb_c_mg_ha": mean_sim_agb2,
        "mean_obs_dagb_c_mg_ha": (sum_obs_agb2 - sum_obs_agb1) / n,
        "mean_sim_dagb_c_mg_ha": (sum_sim_agb2 - sum_obs_agb1) / n,
        "closing_bias_pct": (mean_sim_agb2 - mean_obs_agb2) / mean_obs_agb2 * 100.0,
        "mean_open_stems_ha": sum_obs_stems1 / n,
        "mean_obs_close_stems_ha": sum_obs_stems2 / n,
        "mean_sim_close_stems_ha": sum_sim_stems2 / n,
        "reserve_to_wood_ratio": reserve_to_wood,
        "extinct_plots": extinct_plots,
        "max_carbon_residual_mol_c": max_c_res,
        "max_water_residual_m3": max_w_res,
        "floor_met": floor_ok,
        "comparisons": {
            "agb_change": {
                "target": format!("fia-nj ({role}) live AGB carbon change"),
                "units": "Mg C/ha",
                "support": format!("{role} undisturbed NJ FIA plots (~5 yr remeasurement), cohort-landscape-clock through Run"),
                "model": m_agb,
                "baselines": {
                    "no_change": m_zero_agb,
                    "development_mean": m_mean_agb,
                    "development_rate": m_rate_agb,
                },
            },
            "stem_change": {
                "target": format!("fia-nj ({role}) live stem density change"),
                "units": "stems/ha",
                "support": format!("{role} undisturbed NJ FIA plots (~5 yr remeasurement), cohort-landscape-clock through Run"),
                "model": e_stems.metrics()?,
                "baselines": {
                    "no_change": b_zero_stems.metrics()?,
                    "development_mean": b_mean_stems.metrics()?,
                    "development_rate": b_rate_stems.metrics()?,
                },
            },
            "guild_composition": {
                "target": format!("fia-nj ({role}) guild closing AGB carbon"),
                "units": "Mg C/ha",
                "support": format!("{role} undisturbed NJ FIA plots (6 guilds), cohort-landscape-clock through Run"),
                "model": e_comp.metrics()?,
                "baselines": {
                    "no_change": b_zero_comp.metrics()?,
                },
            },
        },
    }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let plots = load_undisturbed_plots()?;
    let weather = load_weather_by_year(WEATHER_CSV)?;
    let dev_plots: Vec<&PlotRow> = plots.iter().filter(|p| !p.held_out).collect();
    let dev_base = fit_dev_baseline(&dev_plots);
    let dev = score_split(&dev_plots, &dev_base, &weather, "development")?;
    let held = if held_out {
        let held_plots: Vec<&PlotRow> = plots.iter().filter(|p| p.held_out).collect();
        Some(score_split(&held_plots, &dev_base, &weather, "held_out")?)
    } else {
        None
    };

    Ok(json!({
        "protocol": PROTOCOL,
        "landscape_model": COHORT_PRODUCTION_MODEL,
        "source": "USDA Forest Service FIA DataMart (NJ_PLOT/COND/TREE)",
        "weather_source": "NASA POWER daily (MERRA-2, CERES SYN1deg), 39.95 N 74.55 W",
        "development": dev,
        "held_out": held,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_plots_run_through_cohort_engine_and_conserve_mass() -> Result<()> {
        let rep = report(false)?;
        assert!(rep["held_out"].is_null());
        let dev = &rep["development"];
        assert_eq!(dev["plots"].as_u64().unwrap(), 105);
        assert_eq!(dev["floor_met"].as_bool(), Some(true));
        Ok(())
    }
}
