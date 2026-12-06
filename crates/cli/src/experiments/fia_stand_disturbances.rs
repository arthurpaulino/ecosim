//! Single-agent disturbance evaluation (`landscape-fire`, `landscape-wind`, `landscape-harvest`)
//! on USFS FIA VT/WV/SC plots running on `cohort-landscape-clock` (`binomial_mortality: true`).
//!
//! Dataset provenance, terms, and split log: `data/sites/fia-stands-disturbances/PROVENANCE.md`.
use super::Result;
use super::fia_succession::{
    DailyWeather, Region, build_monthly_forcing, guild_index, load_weather_by_year,
    nj_guild_species,
};
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{
        COHORT_PRODUCTION_MODEL, LANDSCAPE_FIRE_MODEL, LANDSCAPE_HARVEST_MODEL,
        LANDSCAPE_WIND_MODEL, Run, SECONDS_PER_YEAR,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-stand-disturbances";

const EVENTS_CSV: &str = include_str!("../../../../data/sites/fia-stands-disturbances/events.csv");
const COHORTS_CSV: &str =
    include_str!("../../../../data/sites/fia-stands-disturbances/cohorts.csv");
const MOL_C_PER_MG: f64 = 1.0e6 / 12.011;
const SITE_QUALITY_EXPONENT: f64 = 0.3;

struct StateMeta {
    code: &'static str,
    latitude_deg: f64,
    longitude_deg: f64,
    /// Regional fertility rating fitted in B8 on undisturbed development plots.
    fertility: f64,
    weather_csv: &'static str,
}

const STATES: [StateMeta; 3] = [
    StateMeta {
        code: "VT",
        latitude_deg: 44.14,
        longitude_deg: -72.60,
        fertility: 0.804,
        weather_csv: include_str!("../../../../data/sites/fia-trees/nasa-power-vt.csv"),
    },
    StateMeta {
        code: "WV",
        latitude_deg: 38.64,
        longitude_deg: -80.17,
        fertility: 0.819,
        weather_csv: include_str!("../../../../data/sites/fia-trees/nasa-power-wv.csv"),
    },
    StateMeta {
        code: "SC",
        latitude_deg: 34.03,
        longitude_deg: -81.06,
        fertility: 0.587,
        weather_csv: include_str!("../../../../data/sites/fia-trees/nasa-power-sc.csv"),
    },
];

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
    state_idx: usize,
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
    site_quality: f64,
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
        let state_idx = STATES
            .iter()
            .position(|s| s.code == &r[1])
            .ok_or_else(|| format!("unknown state {}", &r[1]))?;
        let held_out = match &r[2] {
            "development" => false,
            "held_out" => true,
            other => return Err(format!("unknown split {other}").into()),
        };
        let open_cohorts = open_map
            .remove(&id)
            .ok_or_else(|| format!("missing visit-1 cohorts for {id}"))?;
        out.push(EventRow {
            state_idx,
            held_out,
            regime: r[3].to_owned(),
            dstrbcd1: r[4].parse()?,
            invyr_1: r[6].parse()?,
            remper_yr: r[8].parse()?,
            stand_age_1: r[9].parse::<u16>()?.clamp(5, 250),
            agb_c_1: r[10].parse()?,
            agb_c_2: r[11].parse()?,
            stems_1: r[12].parse()?,
            stems_2: r[13].parse()?,
            site_quality: 1.0,
            open_cohorts,
        });
    }

    // Site quality from opening biomass/age relative to each state's development plots (matching B8).
    for s_idx in 0..STATES.len() {
        let dev_rates: Vec<f64> = out
            .iter()
            .filter(|e| e.state_idx == s_idx && !e.held_out)
            .map(|e| e.agb_c_1 / f64::from(e.stand_age_1))
            .collect();
        if dev_rates.is_empty() {
            continue;
        }
        let mean = dev_rates.iter().sum::<f64>() / dev_rates.len() as f64;
        for ev in out.iter_mut().filter(|e| e.state_idx == s_idx) {
            let ratio = ((ev.agb_c_1 / f64::from(ev.stand_age_1)) / mean).clamp(0.1, 10.0);
            ev.site_quality = ratio.powf(SITE_QUALITY_EXPONENT);
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct SimOut {
    agb_2: f64,
    stems_2: f64,
}

fn simulate_batch(
    events: &[&EventRow],
    weather_by_state: &[BTreeMap<i32, Vec<DailyWeather>>],
    regime: &str,
    with_disturbance: bool,
) -> Result<(Vec<SimOut>, f64, f64)> {
    // Group by (state_idx, invyr_1, whole_years) so each calendar window runs in one `Run`.
    let mut groups: BTreeMap<(usize, i32, i64), Vec<usize>> = BTreeMap::new();
    for (idx, ev) in events.iter().enumerate() {
        let years = ev.remper_yr.round().clamp(1.0, 10.0) as i64;
        groups
            .entry((ev.state_idx, ev.invyr_1, years))
            .or_default()
            .push(idx);
    }

    let mut results: Vec<Option<SimOut>> = vec![None; events.len()];
    let mut max_c_res = 0.0_f64;
    let mut max_w_res = 0.0_f64;

    for ((state_idx, start_year, years), member_indices) in groups {
        let st = &STATES[state_idx];
        let region = Region {
            latitude_deg: st.latitude_deg,
            longitude_deg: st.longitude_deg,
            model: COHORT_PRODUCTION_MODEL,
            fertility: Some(st.fertility),
        };
        let (_origin, end_s, forcing) =
            build_monthly_forcing(&weather_by_state[state_idx], start_year, years, &region)?;
        let n_cells = member_indices.len();

        let mut soil_classes = Vec::with_capacity(n_cells);
        let mut cell_soil_class = Vec::with_capacity(n_cells);
        let mut init_cohorts = Vec::new();
        for (cell_idx, &ev_idx) in member_indices.iter().enumerate() {
            let ev = events[ev_idx];
            let fert = (st.fertility * ev.site_quality).clamp(0.15, 2.5);
            soil_classes.push(json!({
                "name": format!("{}-plot-{cell_idx}", st.code),
                "provenance": "B8 regional fertility rating scaled by opening biomass/age^0.3.",
                "capacity_m": 0.22,
                "initial_water_m": 0.16,
                "fertility": (fert * 10_000.0).round() / 10_000.0,
            }));
            cell_soil_class.push(cell_idx as u16);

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
                "site": { "latitude_deg": st.latitude_deg, "longitude_deg": st.longitude_deg },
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
                "provenance": "B9 disturbance validation on cohort-landscape-clock.",
                "grid": { "columns": n_cells as u32, "rows": 1, "width_m": 100.0 },
                "step_seconds": SECONDS_PER_YEAR,
                "seed": 20261209_u64.wrapping_add(state_idx as u64 * 10_000 + start_year as u64 * 10 + years as u64),
                "litter_decay_per_year": 0.45,
                "dead_wood_decay_per_year": 0.08,
                "soil_classes": soil_classes,
                "species": nj_guild_species(),
                "binomial_mortality": true,
                "layout": {
                    "kind": "explicit",
                    "cell_soil_class": cell_soil_class,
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
                    let mut sev1_cells = Vec::new();
                    let mut sev2_cells = Vec::new();
                    for (cell_idx, &ev_idx) in member_indices.iter().enumerate() {
                        if events[ev_idx].dstrbcd1 == 31 {
                            sev1_cells.push(cell_idx as u32);
                        } else {
                            sev2_cells.push(cell_idx as u32);
                        }
                    }
                    let mut burns = Vec::new();
                    if !sev1_cells.is_empty() {
                        burns.push(json!({ "year": mid_year, "cells": sev1_cells, "severity": 1 }));
                    }
                    if !sev2_cells.is_empty() {
                        burns.push(json!({ "year": mid_year, "cells": sev2_cells, "severity": 2 }));
                    }
                    map.insert(
                        "landscape_fire".to_owned(),
                        json!({
                            "model": LANDSCAPE_FIRE_MODEL,
                            "provenance": "B9 ground/general fire test on cohort-landscape-clock.",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 901_u64.wrapping_add(start_year as u64),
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
                    let all_cells: Vec<u32> = (0..n_cells as u32).collect();
                    map.insert(
                        "landscape_wind".to_owned(),
                        json!({
                            "model": LANDSCAPE_WIND_MODEL,
                            "provenance": "B9 windthrow test on cohort-landscape-clock.",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 902_u64.wrapping_add(start_year as u64),
                            "annual_event_rate_per_ha": 0.0,
                            "mean_event_cells": 1.0,
                            "max_event_cells": n_cells as u32,
                            "min_severity": 1,
                            "max_severity": 2,
                            "species_wind_tolerance": [0.65, 0.40, 0.75, 0.50, 0.45, 0.55],
                            "prescribed_storms": [{ "year": mid_year, "cells": all_cells, "severity": 2 }],
                        }),
                    );
                }
                "harvest" => {
                    let stand_ids: Vec<u32> = (1..=n_cells as u32).collect();
                    map.insert(
                        "landscape_harvest".to_owned(),
                        json!({
                            "model": LANDSCAPE_HARVEST_MODEL,
                            "provenance": "B9 regional commercial harvest test on cohort-landscape-clock.",
                            "step_seconds": SECONDS_PER_YEAR,
                            "seed": 903_u64.wrapping_add(start_year as u64),
                            "stand_map": {
                                "kind": "explicit",
                                "cell_stand_id": stand_ids.clone(),
                                "cell_management_area": vec![1u16; n_cells],
                            },
                            "prescriptions": [{
                                "name": "b9-regional-cut",
                                "management_area": 1,
                                "ranking": "lowest_stand_id",
                                "target_area_fraction_per_step": 1.0,
                                "target_stands": stand_ids,
                                "min_stand_age_years": 0,
                                "min_reentry_years": 10,
                                "adjacency_green_up_years": 0,
                                "min_cohort_age_years": 5,
                                "species_removal_fraction": [0.50, 0.50, 0.50, 0.50, 0.50, 0.50],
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
    weather_by_state: &[BTreeMap<i32, Vec<DailyWeather>>],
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
    // The proportional rival: the development plots' total change over their total opening
    // stock, times the plot's own opening stock. Added in review on 7 December 2026, after
    // the held-out plots were scored: a rule that removes a share of what stands is the
    // simplest forecast of a harvest, and the three declared rivals did not include one.
    let dev_ratio_agb = dev_events
        .iter()
        .map(|e| e.agb_c_2 - e.agb_c_1)
        .sum::<f64>()
        / dev_events.iter().map(|e| e.agb_c_1).sum::<f64>();
    let dev_ratio_stems = dev_events
        .iter()
        .map(|e| e.stems_2 - e.stems_1)
        .sum::<f64>()
        / dev_events.iter().map(|e| e.stems_1).sum::<f64>();

    let eval_one = |subset: &[&EventRow], role: &str| -> Result<Value> {
        let (dist_sim, max_c_res, max_w_res) =
            simulate_batch(subset, weather_by_state, regime, true)?;
        let (undist_sim, _, _) = simulate_batch(subset, weather_by_state, regime, false)?;

        let mut e_agb = Errors::default();
        let mut b_zero = Errors::default();
        let mut b_undist = Errors::default();
        let mut b_devmean = Errors::default();
        let mut b_devratio = Errors::default();

        let mut e_stems = Errors::default();
        let mut b_stems_zero = Errors::default();
        let mut b_stems_undist = Errors::default();
        let mut b_stems_dev = Errors::default();
        let mut b_stems_ratio = Errors::default();

        let mut sum_obs_dagb = 0.0;
        let mut sum_sim_dagb = 0.0;
        let mut sum_undist_dagb = 0.0;
        let mut sum_obs_dstems = 0.0;
        let mut sum_sim_dstems = 0.0;
        let mut sum_undist_dstems = 0.0;

        for ((ev, sim), und) in subset.iter().zip(&dist_sim).zip(&undist_sim) {
            let obs_dagb = ev.agb_c_2 - ev.agb_c_1;
            let sim_dagb = sim.agb_2 - ev.agb_c_1;
            let und_dagb = und.agb_2 - ev.agb_c_1;
            e_agb.add(sim_dagb, obs_dagb);
            b_zero.add(0.0, obs_dagb);
            b_undist.add(und_dagb, obs_dagb);
            b_devmean.add(dev_mean_dagb, obs_dagb);
            b_devratio.add(dev_ratio_agb * ev.agb_c_1, obs_dagb);

            let obs_dstems = ev.stems_2 - ev.stems_1;
            let sim_dstems = sim.stems_2 - ev.stems_1;
            let und_dstems = und.stems_2 - ev.stems_1;
            e_stems.add(sim_dstems, obs_dstems);
            b_stems_zero.add(0.0, obs_dstems);
            b_stems_undist.add(und_dstems, obs_dstems);
            b_stems_dev.add(dev_mean_dstems, obs_dstems);
            b_stems_ratio.add(dev_ratio_stems * ev.stems_1, obs_dstems);

            sum_obs_dagb += obs_dagb;
            sum_sim_dagb += sim_dagb;
            sum_undist_dagb += und_dagb;
            sum_obs_dstems += obs_dstems;
            sum_sim_dstems += sim_dstems;
            sum_undist_dstems += und_dstems;
        }

        let n = subset.len() as f64;
        let m_eng = e_agb.metrics()?;
        let m_zero = b_zero.metrics()?;
        let m_und = b_undist.metrics()?;
        let m_dev = b_devmean.metrics()?;
        let m_ratio = b_devratio.metrics()?;

        let floor_ok = max_c_res < 1e-9 && max_w_res < 1e-9 && sum_sim_dagb < sum_undist_dagb;

        let process_name = match regime {
            "fire" => LANDSCAPE_FIRE_MODEL,
            "wind" => LANDSCAPE_WIND_MODEL,
            _ => LANDSCAPE_HARVEST_MODEL,
        };
        let states_label = STATES
            .iter()
            .enumerate()
            .filter(|(idx, _)| subset.iter().any(|e| e.state_idx == *idx))
            .map(|(_, s)| s.code)
            .collect::<Vec<_>>()
            .join("/");

        Ok(json!({
            "regime": regime,
            "role": role,
            "events": subset.len(),
            "mean_obs_dagb_mg_ha": sum_obs_dagb / n,
            "mean_sim_dagb_mg_ha": sum_sim_dagb / n,
            "mean_undisturbed_dagb_mg_ha": sum_undist_dagb / n,
            "mean_obs_dstems_ha": sum_obs_dstems / n,
            "mean_sim_dstems_ha": sum_sim_dstems / n,
            "mean_undisturbed_dstems_ha": sum_undist_dstems / n,
            "max_relative_carbon_residual": max_c_res,
            "max_relative_water_residual": max_w_res,
            "floor_met": floor_ok,
            "comparisons": {
                "agb_change": {
                    "target": format!("fia-stands {regime} ({role}) post-disturbance AGB change"),
                    "units": "Mg C/ha",
                    "support": format!("{role} {states_label} FIA {regime} plots, {process_name} on cohort-landscape-clock through Run"),
                    "model": m_eng,
                    "baselines": {
                        "no_change": m_zero,
                        "undisturbed_engine": m_und,
                        "development_mean": m_dev,
                        "development_ratio": m_ratio,
                    },
                },
                "stem_change": {
                    "target": format!("fia-stands {regime} ({role}) post-disturbance stem change"),
                    "units": "stems/ha",
                    "support": format!("{role} {states_label} FIA {regime} plots, {process_name} on cohort-landscape-clock through Run"),
                    "model": e_stems.metrics()?,
                    "baselines": {
                        "no_change": b_stems_zero.metrics()?,
                        "undisturbed_engine": b_stems_undist.metrics()?,
                        "development_mean": b_stems_dev.metrics()?,
                        "development_ratio": b_stems_ratio.metrics()?,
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
    let weather_by_state: Vec<BTreeMap<i32, Vec<DailyWeather>>> = STATES
        .iter()
        .map(|s| load_weather_by_year(s.weather_csv))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "protocol": PROTOCOL,
        "clock": COHORT_PRODUCTION_MODEL,
        "source": "USDA Forest Service FIA DataMart (VT, WV, SC; strictly single-agent disturbances)",
        "rivals_note": "development_ratio was added in review on 7 December 2026, after the held-out plots were scored against the three initial baselines.",
        "fire": score_regime(&events, &weather_by_state, "fire", held_out)?,
        "wind": score_regime(&events, &weather_by_state, "wind", held_out)?,
        "harvest": score_regime(&events, &weather_by_state, "harvest", held_out)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_clock_disturbance_splits_conserve_mass() -> Result<()> {
        let rep = report(false)?;
        for regime in ["fire", "wind", "harvest"] {
            assert!(rep[regime]["held_out"].is_null());
            let dev = &rep[regime]["development"];
            assert_eq!(dev["floor_met"].as_bool(), Some(true));
            assert!(dev["events"].as_u64().unwrap() >= 25);
        }
        Ok(())
    }
}
