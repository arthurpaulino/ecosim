//! Tagged-tree 2-year height-increment evaluation (age 7 -> 9, 2013-2014) on *Shorea macrophylla*
//! in Central Kalimantan, scored through `Run` (`biomechanical-growth` + `water-energy-physiology`
//! forced by NASA POWER daily meteorology).
//!
//! Dataset provenance, terms, and split log: `data/sites/shorea-macrophylla/PROVENANCE.md`.
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{BIOMECHANICAL_GROWTH_MODEL, PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run},
};
use serde_json::{Value, json};

pub(crate) const PROTOCOL: &str = "shorea-height-increment";

const PHENO_RAW: &str = include_str!("../../../../data/sites/shorea-macrophylla/pheno_raw.csv");
const WEATHER_CSV: &str =
    include_str!("../../../../data/sites/shorea-macrophylla/nasa-power-daily.csv");

/// PT. Sari Bumi Kusuma forest concession, Central Kalimantan (UTM 49S -> WGS84).
const LAT_DEG: f64 = -0.678;
const LON_DEG: f64 = 112.205;
const ELEVATION_M: f64 = 315.75;
/// 3 m × 3 m plantation spacing directly observed in `pheno_raw.csv` UTM coordinates.
const CELL_M: f64 = 3.0;
const SURFACE_M: f64 = 0.15;
const LOWER_M: f64 = 1.85;
const FIELD_CAPACITY: f64 = 0.32;
const INITIAL_WATER_FRAC: f64 = 0.28;

/// Published Shorea macrophylla / Bornean Dipterocarpaceae traits (not fitted to trial data):
/// - Wood density 0.40 g/cm^3 (light red meranti, Zanne et al. 2009 Global Wood Density Database)
/// - Mature height 45 m (Ashton 1982 Flora Malesiana; Appanah & Turnbull 1998)
/// - SLA ~12 m^2/kg DM -> 0.307 m^2/mol C at 47% C (Kenzo et al. 2004; Wright et al. 2004)
const WOOD_DENSITY_G_CM3: f64 = 0.40;
const CARBON_FRACTION: f64 = 0.47;
const MOLAR_MASS_C_KG: f64 = 0.012011;
const LEAF_M2_PER_MOL_C: f64 = 0.307;
const INITIAL_LEAF_FRACTION: f64 = 0.04;
const INITIAL_ROOT_FRACTION: f64 = 0.06;
const MAX_HEIGHT_M: f64 = 45.0;
const MAX_LEAF_AREA_M2: f64 = 180.0;
const SCORE_START_YEAR: i32 = 2013;
const SCORE_END_YEAR: i32 = 2014;

struct TreeRecord {
    code: u32,
    held_out: bool,
    d7_cm: Option<f64>,
    h4_m: f64,
    h7_m: f64,
    h9_m: f64,
}

fn parse_opt(field: &str) -> Option<f64> {
    let trimmed = field.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("n/a")
        || trimmed.eq_ignore_ascii_case("na")
    {
        return None;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn load_trees() -> Result<Vec<TreeRecord>> {
    let mut reader = csv::Reader::from_reader(PHENO_RAW.as_bytes());
    let mut out = Vec::new();
    for row in reader.records() {
        let r = row?;
        let code: u32 = r[0].trim().parse()?;
        let (Some(h4_m), Some(h7_m), Some(h9_m)) =
            (parse_opt(&r[15]), parse_opt(&r[16]), parse_opt(&r[17]))
        else {
            continue;
        };
        let d7_cm = parse_opt(&r[8]);
        out.push(TreeRecord {
            code,
            held_out: code % 2 == 1,
            d7_cm,
            h4_m,
            h7_m,
            h9_m,
        });
    }
    Ok(out)
}

/// FAO-56 Eq. 21 daylight duration (s) and solar elevation sine integral (s) for a day of year.
fn sine_seconds(doy: u32) -> (f64, f64) {
    let phi = LAT_DEG.to_radians();
    let dec = 0.409 * (2.0 * std::f64::consts::PI * f64::from(doy) / 365.0 - 1.39).sin();
    let sunset = (-phi.tan() * dec.tan()).clamp(-1.0, 1.0).acos();
    let daylight = (2.0 * sunset * 86_400.0) / (2.0 * std::f64::consts::PI);
    let integral = (86_400.0 / std::f64::consts::PI)
        * (sunset * phi.sin() * dec.sin() + phi.cos() * dec.cos() * sunset.sin());
    (daylight, integral)
}

fn load_forcing(start_year: i32, end_year: i32) -> Result<(i64, i64, Vec<Value>)> {
    let data_start = WEATHER_CSV
        .find("YEAR,")
        .ok_or("missing NASA POWER CSV header")?;
    let mut reader = csv::Reader::from_reader(&WEATHER_CSV.as_bytes()[data_start..]);
    let mut forcing = Vec::new();
    let mut first_at = None;
    let mut last_end = 0_i64;
    let mut prev = [22.0_f64, 29.0, 8.0, 88.0, 16.0, 0.5];

    for row in reader.records() {
        let r = row?;
        let year: i32 = r[0].trim().parse()?;
        if year < start_year || year > end_year {
            continue;
        }
        let doy: u32 = r[1].trim().parse()?;
        let mut vals = [0.0_f64; 6];
        for (k, v) in vals.iter_mut().enumerate() {
            let parsed: f64 = r[k + 2].trim().parse()?;
            *v = if parsed <= -900.0 { prev[k] } else { parsed };
        }
        prev = vals;
        let [t_min, t_max, rain_mm, rh_pct, sw_mj_m2_day, wind_m_s] = vals;
        let date = chrono::NaiveDate::from_yo_opt(year, doy).ok_or("invalid NASA POWER doy")?;
        // Align daily window to local Kalimantan midnight (UTC+8).
        let at = date
            .and_hms_opt(0, 0, 0)
            .expect("midnight")
            .and_utc()
            .timestamp()
            - 8 * 3600;
        first_at.get_or_insert(at);
        last_end = at + 86_400;

        // Equatorial diffuse fraction ~0.40 of all-sky shortwave (Spitters et al. 1986).
        let (daylight, integral) = sine_seconds(doy);
        let diffuse_mj = 0.40 * sw_mj_m2_day;
        let direct_mj = (sw_mj_m2_day - diffuse_mj).max(0.0);
        let diffuse_w = (diffuse_mj * 1e6) / daylight;
        let beam_w = (direct_mj * 1e6) / integral;
        let air_k = 0.5 * (t_min + t_max) + 273.15;
        let rh = (rh_pct / 100.0).clamp(0.05, 0.99);

        forcing.push(json!({
            "start": at,
            "end": at + 86_400,
            "direct_normal_ppfd": (beam_w * PPFD_UMOL_PER_J_SHORTWAVE * 10.0).round() / 10.0,
            "diffuse_horizontal_ppfd": (diffuse_w * PPFD_UMOL_PER_J_SHORTWAVE * 10.0).round() / 10.0,
            "air": {
                "dry_bulb_k": (air_k * 100.0).round() / 100.0,
                "relative_humidity": (rh * 10_000.0).round() / 10_000.0,
            },
            "rain_m": ((rain_mm / 1000.0) * 100_000.0).round() / 100_000.0,
            "wind_east_m_s": wind_m_s.max(0.2),
            "wind_north_m_s": 0.0,
        }));
    }
    let start = first_at.ok_or("no NASA POWER records in score years")?;
    Ok((start, last_end, forcing))
}

/// Chave et al. (2014) pan-tropical aboveground biomass -> opening structural carbon (mol C).
fn initial_structural_mol_c(h7_m: f64, d7_cm: Option<f64>) -> f64 {
    let dbh_cm = d7_cm.unwrap_or(1.25 * h7_m);
    let agb_kg = 0.0673 * (WOOD_DENSITY_G_CM3 * dbh_cm * dbh_cm * h7_m).powf(0.976);
    let wood_mol_c = (agb_kg * CARBON_FRACTION) / MOLAR_MASS_C_KG;
    wood_mol_c / (1.0 - INITIAL_LEAF_FRACTION - INITIAL_ROOT_FRACTION)
}

/// Mean observed increment of the development trees: the pooled-rate rival. It uses no
/// held-out measurement and no model.
fn development_mean_increment(trees: &[TreeRecord]) -> f64 {
    let dev: Vec<f64> = trees
        .iter()
        .filter(|t| !t.held_out)
        .map(|t| t.h9_m - t.h7_m)
        .collect();
    dev.iter().sum::<f64>() / dev.len() as f64
}

fn score_split(trees: &[&TreeRecord], role: &str, pooled_dh: f64) -> Result<Value> {
    let (start_s, end_s, forcing) = load_forcing(SCORE_START_YEAR, SCORE_END_YEAR)?;
    let n = trees.len();
    let surface_cap = vec![SURFACE_M * FIELD_CAPACITY; n];
    let surface_init = vec![SURFACE_M * INITIAL_WATER_FRAC; n];
    let lower_cap = vec![LOWER_M * FIELD_CAPACITY; n];
    let lower_init = vec![LOWER_M * INITIAL_WATER_FRAC; n];

    let roots = json!([
        { "east_cells": 0, "north_cells": 0, "layer": 0, "parts": 3 },
        { "east_cells": 0, "north_cells": 0, "layer": 1, "parts": 7 }
    ]);

    let plants: Vec<Value> = trees
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let structural = initial_structural_mol_c(t.h7_m, t.d7_cm);
            json!({
                "id": t.code,
                "form": "tree",
                "east_m": (i as f64 + 0.5) * CELL_M,
                "north_m": 0.5 * CELL_M,
                "height_m": t.h7_m,
                "structural_mol_c": structural,
                "reserve_mol_c": 0.12 * structural,
                "roots": roots,
            })
        })
        .collect();

    let scenario = json!({
        "model": "living-garden",
        "step_seconds": 86_400,
        "light_sample_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": LAT_DEG, "longitude_deg": LON_DEG },
            "grid": { "columns": n, "rows": 1, "width_m": CELL_M },
            "capacity_m": surface_cap,
            "initial_water_m": surface_init,
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.055,
            "gross_capacity_umol_co2_m2_s": 15.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.45,
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "canopy_model": "horizontal-canopy",
        "soil_profile": {
            "surface_thickness_m": SURFACE_M,
            "lower": [{
                "thickness_m": LOWER_M,
                "capacity_m": lower_cap,
                "initial_water_m": lower_init,
            }],
        },
        "organ_allocation": {
            "initial": { "leaf_fraction": INITIAL_LEAF_FRACTION, "root_fraction": INITIAL_ROOT_FRACTION },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": LEAF_M2_PER_MOL_C,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.00010,
            "root_maintenance_per_day": 0.0010,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {
                "tree": {
                    "max_height_m": MAX_HEIGHT_M,
                    "max_leaf_area_m2": MAX_LEAF_AREA_M2,
                    "height_exponent": 0.30,
                    "leaf_area_exponent": 1.85,
                    "root_to_leaf_ratio": 0.80,
                    "leaf_turnover_per_day": 0.0018,
                    "root_turnover_per_day": 0.0020,
                    "max_reserve_fraction": 0.25,
                }
            },
            "species": [],
        },
        "water_energy_physiology": {
            "model": PHYSIOLOGY_MODEL,
            "provenance": "Defaults of `water-energy-physiology` (crates/engine/src/plant/physiology.rs) at PT. Sari Bumi Kusuma elevation.",
            "elevation_m": ELEVATION_M,
        },
        "plants": plants,
        "events": [],
    });

    let bytes = serde_json::to_vec(&scenario)?;
    let mut run = Run::from_json(&bytes)?;
    let state = run.seek(Tick(end_s))?;

    let mut engine_err = Errors::default();
    let mut leader_err = Errors::default();
    let mut zero_err = Errors::default();
    let mut pooled_err = Errors::default();
    let (mut pairs_pred, mut pairs_obs) = (Vec::with_capacity(n), Vec::with_capacity(n));
    let mut sum_obs = 0.0;
    let mut sum_pred = 0.0;
    let mut sum_leader = 0.0;

    for (tree, plant) in trees.iter().zip(&state.plants) {
        debug_assert_eq!(plant.id.0, tree.code);
        let obs_dh = tree.h9_m - tree.h7_m;
        let pred_dh = plant.height_m - tree.h7_m;
        // Prior 3-year interval rate persisted over the 2-year target interval.
        let leader_dh = (2.0 / 3.0) * (tree.h7_m - tree.h4_m);
        engine_err.add(pred_dh, obs_dh);
        leader_err.add(leader_dh, obs_dh);
        zero_err.add(0.0, obs_dh);
        pooled_err.add(pooled_dh, obs_dh);
        pairs_pred.push(pred_dh);
        pairs_obs.push(obs_dh);
        sum_obs += obs_dh;
        sum_pred += pred_dh;
        sum_leader += leader_dh;
    }

    let m_engine = engine_err.metrics()?;
    let m_leader = leader_err.metrics()?;
    let m_zero = zero_err.metrics()?;
    let m_pooled = pooled_err.metrics()?;
    let pooled_rmse = m_pooled["rmse"].as_f64().unwrap_or(f64::NAN);
    // Does the engine rank trees at all? Pearson correlation of predicted and observed increments.
    let (mean_pred, mean_obs) = (sum_pred / n as f64, sum_obs / n as f64);
    let (mut cov, mut var_pred, mut var_obs) = (0.0, 0.0, 0.0);
    for (p, o) in pairs_pred.iter().zip(&pairs_obs) {
        cov += (p - mean_pred) * (o - mean_obs);
        var_pred += (p - mean_pred).powi(2);
        var_obs += (o - mean_obs).powi(2);
    }
    let correlation = if var_pred > 0.0 && var_obs > 0.0 {
        cov / (var_pred * var_obs).sqrt()
    } else {
        0.0
    };
    let engine_rmse = m_engine["rmse"].as_f64().unwrap_or(f64::NAN);
    let leader_rmse = m_leader["rmse"].as_f64().unwrap_or(f64::NAN);
    let reduction_pct = if leader_rmse > 0.0 {
        (leader_rmse - engine_rmse) / leader_rmse * 100.0
    } else {
        0.0
    };

    Ok(json!({
        "role": role,
        "trees": n,
        "days": (end_s - start_s) / 86_400,
        "mean_observed_increment_m": sum_obs / n as f64,
        "mean_engine_increment_m": sum_pred / n as f64,
        "mean_leader_increment_m": sum_leader / n as f64,
        "rmse_reduction_vs_leader_pct": reduction_pct,
        "beats_development_mean": engine_rmse < pooled_rmse,
        "increment_correlation": correlation,
        "carbon_residual_mol_c": state.budget.carbon_residual_mol_c,
        "water_residual_m3": state.budget.water_residual_m3,
        "comparison": {
            "target": format!("shorea-macrophylla ({role}) 2-yr height increment"),
            "units": "m",
            "support": format!(
                "{role} tagged Shorea macrophylla trees (age 7->9, 2013-2014), Central Kalimantan, scored through Run"
            ),
            "model": m_engine,
            "baselines": {
                "prior_leader": m_leader,
                "zero_growth": m_zero,
                "development_mean": m_pooled,
            },
        },
    }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let trees = load_trees()?;
    let dev_trees: Vec<&TreeRecord> = trees.iter().filter(|t| !t.held_out).collect();
    let pooled = development_mean_increment(&trees);
    let dev = score_split(&dev_trees, "development", pooled)?;
    let test = if held_out {
        let held_trees: Vec<&TreeRecord> = trees.iter().filter(|t| t.held_out).collect();
        Some(score_split(&held_trees, "held_out", pooled)?)
    } else {
        None
    };

    Ok(json!({
        "protocol": PROTOCOL,
        "allometric_model": BIOMECHANICAL_GROWTH_MODEL,
        "physiology": PHYSIOLOGY_MODEL,
        "source": "Tani et al. 2023, Dryad 10.5061/dryad.kkwh70s8d / Zenodo 10048943 (CC0)",
        "weather_source": "NASA POWER daily (MERRA-2, CERES SYN1deg), -0.678 S 112.205 E",
        "rival_added_after_scoring": "development_mean (pooled increment of the development trees), added on review because prior_leader is worse than zero growth on these trees",
        "development": dev,
        "held_out": test,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_split_runs_through_engine_and_conserves_mass() -> Result<()> {
        let rep = report(false)?;
        assert!(rep["held_out"].is_null());
        let dev = &rep["development"];
        assert!(dev["trees"].as_u64().unwrap() >= 250);
        assert_eq!(dev["days"].as_i64().unwrap(), 730);
        assert!(dev["carbon_residual_mol_c"].as_f64().unwrap().abs() < 1e-6);
        assert!(dev["water_residual_m3"].as_f64().unwrap().abs() < 1e-8);
        Ok(())
    }
}
