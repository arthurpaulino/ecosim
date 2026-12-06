//! Northeastern US single-agent FIA disturbance evaluation (`landscape-fire`, `landscape-wind`,
//! `landscape-harvest`) scored through `ecosim::living::Run`.
//!
//! Dataset provenance, terms, and split log: `data/sites/fia-disturbances/PROVENANCE.md`.
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{
        COHORT_PRODUCTION_MODEL, LANDSCAPE_FIRE_MODEL, LANDSCAPE_HARVEST_MODEL,
        LANDSCAPE_WIND_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run, SECONDS_PER_YEAR,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-ne-disturbances";

const EVENTS_CSV: &str = include_str!("../../../../data/sites/fia-disturbances/events.csv");
const COHORTS_CSV: &str = include_str!("../../../../data/sites/fia-disturbances/cohorts.csv");
const WEATHER_CSV: &str = include_str!("../../../../data/sites/fia-nj/nasa-power-daily.csv");

const LAT_DEG: f64 = 39.95;
const LON_DEG: f64 = -74.55;
const MOL_C_PER_MG: f64 = 1.0e6 / 12.011;

const GUILDS: [&str; 6] = [
    "pitch_yellow_pine",
    "other_conifer",
    "oak_hickory",
    "red_maple_sweetgum",
    "birch_tulip_pioneer",
    "beech_sugar_maple_tolerant",
];

fn guild_index(name: &str) -> Result<usize> {
    GUILDS
        .iter()
        .position(|&g| g == name)
        .ok_or_else(|| format!("unknown guild {name}").into())
}

#[derive(Clone, Debug)]
struct CohortRow {
    guild: usize,
    stems_ha: f64,
    agb_c_mg_ha: f64,
    bg_c_mg_ha: f64,
    foliage_c_mg_ha: f64,
}

#[derive(Clone, Debug)]
struct EventRow {
    held_out: bool,
    regime: String,
    dstrbcd1: u32,
    invyr_1: i32,
    remper_yr: f64,
    stand_age_1: u16,
    agb_c_1: f64,
    agb_c_2: f64,
    stems_1: f64,
    stems_2: f64,
    open_cohorts: Vec<CohortRow>,
}

fn load_events() -> Result<Vec<EventRow>> {
    let mut open_map: BTreeMap<String, Vec<CohortRow>> = BTreeMap::new();
    for row in csv::Reader::from_reader(COHORTS_CSV.as_bytes()).records() {
        let r = row?;
        if r[1].parse::<u8>()? != 1 {
            continue;
        }
        open_map
            .entry(r[0].to_owned())
            .or_default()
            .push(CohortRow {
                guild: guild_index(&r[2])?,
                stems_ha: r[3].parse()?,
                agb_c_mg_ha: r[4].parse()?,
                bg_c_mg_ha: r[5].parse()?,
                foliage_c_mg_ha: r[6].parse()?,
            });
    }

    let mut out = Vec::new();
    for row in csv::Reader::from_reader(EVENTS_CSV.as_bytes()).records() {
        let r = row?;
        let id = r[0].to_owned();
        let held_out = match &r[3] {
            "development" => false,
            "held_out" => true,
            other => return Err(format!("unknown split {other}").into()),
        };
        let open_cohorts = open_map
            .remove(&id)
            .ok_or_else(|| format!("missing visit-1 cohorts for {id}"))?;
        out.push(EventRow {
            held_out,
            regime: r[4].to_owned(),
            dstrbcd1: r[5].parse()?,
            invyr_1: r[7].parse()?,
            remper_yr: r[9].parse()?,
            stand_age_1: r[10].parse::<u16>()?.clamp(5, 250),
            agb_c_1: r[11].parse()?,
            agb_c_2: r[12].parse()?,
            stems_1: r[13].parse()?,
            stems_2: r[14].parse()?,
            open_cohorts,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct DailyWeather {
    doy: u32,
    t_mean_c: f64,
    rain_mm: f64,
    rh_pct: f64,
    sw_mj_m2_day: f64,
    wind_m_s: f64,
}

fn load_weather_by_year() -> Result<BTreeMap<i32, Vec<DailyWeather>>> {
    let data_start = WEATHER_CSV
        .find("YEAR,")
        .ok_or("missing NASA POWER header")?;
    let mut reader = csv::Reader::from_reader(&WEATHER_CSV.as_bytes()[data_start..]);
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

fn sine_seconds(doy: u32) -> (f64, f64) {
    let phi = LAT_DEG.to_radians();
    let dec = 0.409 * (2.0 * std::f64::consts::PI * f64::from(doy) / 365.0 - 1.39).sin();
    let sunset = (-phi.tan() * dec.tan()).clamp(-1.0, 1.0).acos();
    let daylight = (2.0 * sunset * 86_400.0) / (2.0 * std::f64::consts::PI);
    let integral = (86_400.0 / std::f64::consts::PI)
        * (sunset * phi.sin() * dec.sin() + phi.cos() * dec.cos() * sunset.sin());
    (daylight, integral)
}

fn build_monthly_forcing(
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    start_year: i32,
    years: i64,
) -> Result<(i64, Vec<Value>)> {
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
                    let (daylight, integral) = sine_seconds(d.doy);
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
            let active_scale = if mean_t < 6.0 {
                0.0
            } else if mean_t < 10.0 {
                (mean_t - 6.0) / 4.0
            } else {
                1.0
            };
            forcing.push(json!({
                "start": a,
                "end": b,
                "direct_normal_ppfd": ((sum_beam_w / n) * PPFD_UMOL_PER_J_SHORTWAVE * active_scale * 10.0).round() / 10.0,
                "diffuse_horizontal_ppfd": ((sum_diff_w / n) * PPFD_UMOL_PER_J_SHORTWAVE * active_scale * 10.0).round() / 10.0,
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
    Ok((cursor, forcing))
}

fn guild_species() -> Value {
    // Identical published Eastern US temperate guild traits used in `fia_succession.rs` (B3).
    json!([
        {
            "taxon": "Pinus rigida / yellow pine guild",
            "provenance": "Burns & Honkala (1990); Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.045, "gross_capacity_umol_co2_m2_s": 8.5, "curvature": 0.72, "dark_respiration_umol_co2_m2_s": 0.65 },
            "leaf_m2_per_mol_leaf_c": 0.16, "light_extinction_k": 0.50, "water_m3_per_mol_gross_c": 0.0022,
            "growth_fraction": 0.65, "leaf_allocation": 0.28, "root_allocation": 0.25,
            "wood_maintenance_per_year": 0.050, "root_maintenance_per_year": 0.30, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.40, "max_age_years": 200, "annual_background_mortality": 0.011,
            "maturity_age_years": 15, "shade_tolerance": 0.20, "dispersal_radius_cells": 0, "seed_mol_c": 2.0, "max_recruits_per_cell": 20
        },
        {
            "taxon": "Chamaecyparis / tolerant conifer guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.048, "gross_capacity_umol_co2_m2_s": 7.5, "curvature": 0.75, "dark_respiration_umol_co2_m2_s": 0.55 },
            "leaf_m2_per_mol_leaf_c": 0.18, "light_extinction_k": 0.52, "water_m3_per_mol_gross_c": 0.0020,
            "growth_fraction": 0.65, "leaf_allocation": 0.26, "root_allocation": 0.25,
            "wood_maintenance_per_year": 0.045, "root_maintenance_per_year": 0.28, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.30, "max_age_years": 250, "annual_background_mortality": 0.009,
            "maturity_age_years": 20, "shade_tolerance": 0.75, "dispersal_radius_cells": 0, "seed_mol_c": 2.0, "max_recruits_per_cell": 20
        },
        {
            "taxon": "Quercus / Carya upland oak-hickory guild",
            "provenance": "Burns & Honkala (1990); Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.050, "gross_capacity_umol_co2_m2_s": 11.5, "curvature": 0.74, "dark_respiration_umol_co2_m2_s": 0.75 },
            "leaf_m2_per_mol_leaf_c": 0.30, "light_extinction_k": 0.55, "water_m3_per_mol_gross_c": 0.0024,
            "growth_fraction": 0.65, "leaf_allocation": 0.34, "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.050, "root_maintenance_per_year": 0.32, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95, "max_age_years": 250, "annual_background_mortality": 0.010,
            "maturity_age_years": 25, "shade_tolerance": 0.45, "dispersal_radius_cells": 0, "seed_mol_c": 2.5, "max_recruits_per_cell": 18
        },
        {
            "taxon": "Acer rubrum / Liquidambar / Nyssa generalist guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.052, "gross_capacity_umol_co2_m2_s": 10.5, "curvature": 0.75, "dark_respiration_umol_co2_m2_s": 0.70 },
            "leaf_m2_per_mol_leaf_c": 0.34, "light_extinction_k": 0.56, "water_m3_per_mol_gross_c": 0.0025,
            "growth_fraction": 0.65, "leaf_allocation": 0.34, "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.052, "root_maintenance_per_year": 0.32, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95, "max_age_years": 180, "annual_background_mortality": 0.011,
            "maturity_age_years": 15, "shade_tolerance": 0.70, "dispersal_radius_cells": 0, "seed_mol_c": 2.0, "max_recruits_per_cell": 25
        },
        {
            "taxon": "Liriodendron / Betula pioneer hardwood guild",
            "provenance": "Burns & Honkala (1990); Reich et al. (1998); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.054, "gross_capacity_umol_co2_m2_s": 13.5, "curvature": 0.72, "dark_respiration_umol_co2_m2_s": 0.85 },
            "leaf_m2_per_mol_leaf_c": 0.38, "light_extinction_k": 0.52, "water_m3_per_mol_gross_c": 0.0028,
            "growth_fraction": 0.68, "leaf_allocation": 0.32, "root_allocation": 0.22,
            "wood_maintenance_per_year": 0.055, "root_maintenance_per_year": 0.34, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95, "max_age_years": 150, "annual_background_mortality": 0.014,
            "maturity_age_years": 15, "shade_tolerance": 0.25, "dispersal_radius_cells": 0, "seed_mol_c": 2.0, "max_recruits_per_cell": 25
        },
        {
            "taxon": "Fagus / Acer saccharum tolerant hardwood guild",
            "provenance": "Burns & Honkala (1990); Wright et al. (2004); DeLucia et al. (2007)",
            "leaf_response": { "quantum_yield_mol_co2_per_mol_photons": 0.052, "gross_capacity_umol_co2_m2_s": 9.8, "curvature": 0.76, "dark_respiration_umol_co2_m2_s": 0.65 },
            "leaf_m2_per_mol_leaf_c": 0.36, "light_extinction_k": 0.58, "water_m3_per_mol_gross_c": 0.0023,
            "growth_fraction": 0.65, "leaf_allocation": 0.34, "root_allocation": 0.24,
            "wood_maintenance_per_year": 0.045, "root_maintenance_per_year": 0.28, "construction_yield": 0.75,
            "leaf_turnover_per_year": 0.95, "max_age_years": 260, "annual_background_mortality": 0.009,
            "maturity_age_years": 25, "shade_tolerance": 0.85, "dispersal_radius_cells": 0, "seed_mol_c": 2.0, "max_recruits_per_cell": 20
        }
    ])
}

#[derive(Clone, Copy)]
struct SimOut {
    agb_2: f64,
    stems_2: f64,
}

fn simulate_batch(
    events: &[&EventRow],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    regime: &str,
    with_disturbance: bool,
) -> Result<(Vec<SimOut>, f64, f64)> {
    let mut groups: BTreeMap<(i32, i64), Vec<usize>> = BTreeMap::new();
    for (idx, ev) in events.iter().enumerate() {
        let years = ev.remper_yr.round().clamp(1.0, 12.0) as i64;
        groups.entry((ev.invyr_1, years)).or_default().push(idx);
    }

    let mut results: Vec<Option<SimOut>> = vec![None; events.len()];
    let mut max_c_res = 0.0_f64;
    let mut max_w_res = 0.0_f64;

    for ((start_year, years), member_indices) in groups {
        let (end_s, forcing) = build_monthly_forcing(weather, start_year, years)?;
        let n_cells = member_indices.len();
        let mut init_cohorts = Vec::new();
        for (cell_idx, &ev_idx) in member_indices.iter().enumerate() {
            let ev = events[ev_idx];
            for c in &ev.open_cohorts {
                let leaf_mol = (c.foliage_c_mg_ha * MOL_C_PER_MG).max(1.0);
                let wood_mol = (c.agb_c_mg_ha - c.foliage_c_mg_ha).max(0.05) * MOL_C_PER_MG;
                let root_mol = (c.bg_c_mg_ha * MOL_C_PER_MG).max(1.0);
                let reserve_mol = 0.08 * (wood_mol + root_mol);
                init_cohorts.push(json!({
                    "cell": cell_idx as u32,
                    "species": c.guild as u16,
                    "age_years": ev.stand_age_1,
                    "stems": c.stems_ha.round().max(1.0) as u32,
                    "leaf_mol_c": leaf_mol,
                    "wood_mol_c": wood_mol,
                    "root_mol_c": root_mol,
                    "reserve_mol_c": reserve_mol,
                }));
            }
        }

        let mut scenario = json!({
            "model": "living-garden",
            "step_seconds": SECONDS_PER_YEAR / 12,
            "environment": {
                "schema": 1,
                "model": "synthetic-garden-environment",
                "site": { "latitude_deg": LAT_DEG, "longitude_deg": LON_DEG },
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
                "model": COHORT_PRODUCTION_MODEL,
                "provenance": "Northeastern US USFS FIA disturbance validation run (B4-B6).",
                "grid": { "columns": n_cells as u32, "rows": 1, "width_m": 100.0 },
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 20261206_u64.wrapping_add(start_year as u64 * 100 + years as u64),
                "litter_decay_per_year": 0.45,
                "dead_wood_decay_per_year": 0.08,
                "soil_classes": [{
                    "name": "ne-temperate-loam",
                    "provenance": "USDA NRCS Northeastern US loam available water capacity (0.22 m)",
                    "capacity_m": 0.22,
                    "initial_water_m": 0.16,
                }],
                "species": guild_species(),
                "layout": {
                    "kind": "explicit",
                    "cell_soil_class": vec![0u16; n_cells],
                    "cohorts": init_cohorts,
                },
            },
            "plants": [],
            "events": [],
        });

        let mid_year = (years / 2).max(1) as u32;
        if with_disturbance {
            let map = scenario.as_object_mut().unwrap();
            match regime {
                "fire" => {
                    // Published NJ Pinelands surface/ground fire tolerances (Burns & Honkala 1990):
                    // pitch pine 0.88 (thick bark), oak-hickory 0.62, other conifer 0.35,
                    // red maple 0.28, birch/tulip 0.25, beech/sugar maple 0.20.
                    let mut sev2_cells = Vec::new();
                    let mut sev3_cells = Vec::new();
                    for (cell_idx, &ev_idx) in member_indices.iter().enumerate() {
                        if events[ev_idx].dstrbcd1 == 31 {
                            sev2_cells.push(cell_idx as u32);
                        } else {
                            sev3_cells.push(cell_idx as u32);
                        }
                    }
                    let mut burns = Vec::new();
                    if !sev2_cells.is_empty() {
                        burns.push(json!({ "year": mid_year, "cells": sev2_cells, "severity": 2 }));
                    }
                    if !sev3_cells.is_empty() {
                        burns.push(json!({ "year": mid_year, "cells": sev3_cells, "severity": 3 }));
                    }
                    map.insert(
                        "landscape_fire".to_owned(),
                        json!({
                            "model": LANDSCAPE_FIRE_MODEL,
                            "provenance": "Northeastern FIA ground/general fire regime (B4).",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 401_u64.wrapping_add(start_year as u64),
                            "annual_ignition_rate_per_ha": 0.0,
                            "mean_fire_cells": 1.0,
                            "max_fire_cells": n_cells as u32,
                            "base_spread_probability": 0.5,
                            "litter_combustion_fraction": 0.70,
                            "dead_wood_combustion_fraction": 0.25,
                            "foliage_combustion_fraction": 0.60,
                            "species_fire_tolerance": [0.88, 0.35, 0.62, 0.28, 0.25, 0.20],
                            "prescribed_burns": burns,
                        }),
                    );
                }
                "wind" => {
                    // Northeastern partial blowdown storm (severity 1; windfirm oak/pine vs
                    // shallower-rooted conifer/maple/pioneer).
                    let all_cells: Vec<u32> = (0..n_cells as u32).collect();
                    map.insert(
                        "landscape_wind".to_owned(),
                        json!({
                            "model": LANDSCAPE_WIND_MODEL,
                            "provenance": "Northeastern FIA partial windthrow regime (B5).",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 501_u64.wrapping_add(start_year as u64),
                            "annual_event_rate_per_ha": 0.0,
                            "mean_event_cells": 1.0,
                            "max_event_cells": n_cells as u32,
                            "min_severity": 1,
                            "max_severity": 2,
                            "species_wind_tolerance": [0.65, 0.40, 0.75, 0.50, 0.45, 0.55],
                            "prescribed_storms": [{ "year": mid_year, "cells": all_cells, "severity": 1 }],
                        }),
                    );
                }
                "harvest" => {
                    // Standard Northeastern US partial-harvest / shelterwood commercial cut
                    // removing ~38% of commercial overstorey stems, 75% wood exported off-site.
                    let stand_ids: Vec<u32> = (1..=n_cells as u32).collect();
                    map.insert(
                        "landscape_harvest".to_owned(),
                        json!({
                            "model": LANDSCAPE_HARVEST_MODEL,
                            "provenance": "Northeastern US FIA partial-cut harvest prescription (B6).",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 601_u64.wrapping_add(start_year as u64),
                            "stand_map": {
                                "kind": "explicit",
                                "cell_stand_id": stand_ids.clone(),
                                "cell_management_area": vec![1u16; n_cells],
                            },
                            "prescriptions": [{
                                "name": "ne-partial-cut",
                                "management_area": 1,
                                "ranking": "lowest_stand_id",
                                "target_area_fraction_per_step": 1.0,
                                "target_stands": stand_ids,
                                "min_stand_age_years": 0,
                                "min_reentry_years": 10,
                                "adjacency_green_up_years": 0,
                                "min_cohort_age_years": 10,
                                "species_removal_fraction": [0.38, 0.38, 0.38, 0.38, 0.38, 0.38],
                                "wood_export_fraction": 0.75,
                                "scheduled_year": mid_year,
                            }],
                        }),
                    );
                }
                _ => return Err(format!("unknown regime {regime}").into()),
            }
        }

        let bytes = serde_json::to_vec(&scenario)?;
        let mut run = Run::from_json(&bytes)?;
        let state = run.seek(Tick(end_s))?;
        let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
        let w_scale = 1.0 + state.total_soil_water_m3().abs() + state.budget.rain_m3.abs();
        max_c_res = max_c_res.max(state.budget.carbon_residual_mol_c.abs() / c_scale);
        max_w_res = max_w_res.max(state.budget.water_residual_m3.abs() / w_scale);

        let landscape = state
            .cohort_landscape
            .as_ref()
            .ok_or("missing cohort landscape")?;
        for (cell_idx, &ev_idx) in member_indices.iter().enumerate() {
            let cohorts = landscape.cell_cohorts(cell_idx);
            let mut agb_mg = 0.0_f64;
            let mut stems = 0.0_f64;
            for c in cohorts {
                agb_mg += (c.wood_mol_c + c.leaf_mol_c) / MOL_C_PER_MG;
                stems += f64::from(c.stems);
            }
            results[ev_idx] = Some(SimOut {
                agb_2: agb_mg,
                stems_2: stems,
            });
        }
    }

    let out = results
        .into_iter()
        .map(|r| r.ok_or_else(|| "missing simulated disturbance plot".into()))
        .collect::<Result<Vec<_>>>()?;
    Ok((out, max_c_res, max_w_res))
}

fn score_regime(
    all_events: &[EventRow],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    regime: &str,
    held_out: bool,
) -> Result<Value> {
    let dev_events: Vec<&EventRow> = all_events
        .iter()
        .filter(|e| e.regime == regime && !e.held_out)
        .collect();
    let dev_mean_dagb = dev_events
        .iter()
        .map(|e| e.agb_c_2 - e.agb_c_1)
        .sum::<f64>()
        / dev_events.len() as f64;
    let dev_mean_dstems = dev_events
        .iter()
        .map(|e| e.stems_2 - e.stems_1)
        .sum::<f64>()
        / dev_events.len() as f64;

    let eval_one = |subset: &[&EventRow], role: &str| -> Result<Value> {
        let (dist_sim, max_c_res, max_w_res) = simulate_batch(subset, weather, regime, true)?;
        let (undist_sim, _, _) = simulate_batch(subset, weather, regime, false)?;

        let mut e_agb = Errors::default();
        let mut b_zero = Errors::default();
        let mut b_undist = Errors::default();
        let mut b_devmean = Errors::default();
        let mut e_stems = Errors::default();
        let mut b_stems_zero = Errors::default();
        let mut b_stems_dev = Errors::default();

        let mut sum_obs_dagb = 0.0;
        let mut sum_sim_dagb = 0.0;
        let mut sum_undist_dagb = 0.0;
        let mut sum_obs_dstems = 0.0;
        let mut sum_sim_dstems = 0.0;

        for ((ev, sim), und) in subset.iter().zip(&dist_sim).zip(&undist_sim) {
            let obs_dagb = ev.agb_c_2 - ev.agb_c_1;
            let sim_dagb = sim.agb_2 - ev.agb_c_1;
            let und_dagb = und.agb_2 - ev.agb_c_1;
            e_agb.add(sim_dagb, obs_dagb);
            b_zero.add(0.0, obs_dagb);
            b_undist.add(und_dagb, obs_dagb);
            b_devmean.add(dev_mean_dagb, obs_dagb);

            let obs_dstems = ev.stems_2 - ev.stems_1;
            let sim_dstems = sim.stems_2 - ev.stems_1;
            e_stems.add(sim_dstems, obs_dstems);
            b_stems_zero.add(0.0, obs_dstems);
            b_stems_dev.add(dev_mean_dstems, obs_dstems);

            sum_obs_dagb += obs_dagb;
            sum_sim_dagb += sim_dagb;
            sum_undist_dagb += und_dagb;
            sum_obs_dstems += obs_dstems;
            sum_sim_dstems += sim_dstems;
        }

        let n = subset.len() as f64;
        let m_eng = e_agb.metrics()?;
        let m_zero = b_zero.metrics()?;
        let m_und = b_undist.metrics()?;
        let m_dev = b_devmean.metrics()?;

        let floor_ok = max_c_res < 1e-9 && max_w_res < 1e-9 && sum_sim_dagb < sum_undist_dagb;

        let process_name = match regime {
            "fire" => LANDSCAPE_FIRE_MODEL,
            "wind" => LANDSCAPE_WIND_MODEL,
            _ => LANDSCAPE_HARVEST_MODEL,
        };

        Ok(json!({
            "regime": regime,
            "role": role,
            "events": subset.len(),
            "mean_obs_dagb_mg_ha": sum_obs_dagb / n,
            "mean_sim_dagb_mg_ha": sum_sim_dagb / n,
            "mean_undisturbed_dagb_mg_ha": sum_undist_dagb / n,
            "mean_obs_dstems_ha": sum_obs_dstems / n,
            "mean_sim_dstems_ha": sum_sim_dstems / n,
            "max_relative_carbon_residual": max_c_res,
            "max_relative_water_residual": max_w_res,
            "floor_met": floor_ok,
            "comparisons": {
                "agb_change": {
                    "target": format!("fia-ne {regime} ({role}) post-disturbance AGB change"),
                    "units": "Mg C/ha",
                    "support": format!("{role} Northeastern US FIA {regime} plots, {process_name} through Run"),
                    "model": m_eng,
                    "baselines": {
                        "no_change": m_zero,
                        "undisturbed_engine": m_und,
                        "development_mean": m_dev,
                    },
                },
                "stem_change": {
                    "target": format!("fia-ne {regime} ({role}) post-disturbance stem change"),
                    "units": "stems/ha",
                    "support": format!("{role} Northeastern US FIA {regime} plots, {process_name} through Run"),
                    "model": e_stems.metrics()?,
                    "baselines": {
                        "no_change": b_stems_zero.metrics()?,
                        "development_mean": b_stems_dev.metrics()?,
                    },
                },
            },
        }))
    };

    let dev_res = eval_one(&dev_events, "development")?;
    let held_res = if held_out {
        let held_events: Vec<&EventRow> = all_events
            .iter()
            .filter(|e| e.regime == regime && e.held_out)
            .collect();
        Some(eval_one(&held_events, "held_out")?)
    } else {
        None
    };
    Ok(json!({ "development": dev_res, "held_out": held_res }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let events = load_events()?;
    let weather = load_weather_by_year()?;
    Ok(json!({
        "protocol": PROTOCOL,
        "source": "USDA Forest Service FIA DataMart (NJ, NH, MA, CT, MD)",
        "fire": score_regime(&events, &weather, "fire", held_out)?,
        "wind": score_regime(&events, &weather, "wind", held_out)?,
        "harvest": score_regime(&events, &weather, "harvest", held_out)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_disturbance_splits_run_through_processes_and_conserve_mass() -> Result<()> {
        let rep = report(false)?;
        for regime in ["fire", "wind", "harvest"] {
            assert!(rep[regime]["held_out"].is_null());
            let dev = &rep[regime]["development"];
            assert_eq!(dev["floor_met"].as_bool(), Some(true));
            assert!(dev["events"].as_u64().unwrap() >= 14);
        }
        Ok(())
    }
}
