//! Stage 3 spatial neighbour-competition evaluation on mapped 2D *Shorea macrophylla* blocks
//! (`shorea-spatial-competition`).
//!
//! Compares isolated single-tree columns (`horizontal-canopy`) against mapped 2D directional
//! crown shading (`crown-light-grid`) and overlapping root water on the untouched age 4->7
//! canopy-closure interval (2010–2012, 1,096 days).
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{BIOMECHANICAL_GROWTH_MODEL, PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run},
};
use serde_json::{Value, json};

pub(crate) const PROTOCOL: &str = "shorea-spatial-competition";

const PHENO_RAW: &str = include_str!("../../../../data/sites/shorea-macrophylla/pheno_raw.csv");
const WEATHER_CSV: &str =
    include_str!("../../../../data/sites/shorea-macrophylla/nasa-power-daily.csv");

const LAT_DEG: f64 = -0.678;
const LON_DEG: f64 = 112.205;
const ELEVATION_M: f64 = 315.75;
const CELL_M: f64 = 3.0;
const ISOLATED_3X6_WIDTH_M: f64 = 4.242_640_687_119_285; // sqrt(18 m^2)
const SURFACE_M: f64 = 0.15;
const LOWER_M: f64 = 1.85;
const FIELD_CAPACITY: f64 = 0.32;
const INITIAL_WATER_FRAC: f64 = 0.28;
const NORTH_BLOCK_Y_MIN: f64 = 9_924_930.0;

// Identical published Dipterocarpaceae traits from `shorea_growth.rs` (zero tuning).
const WOOD_DENSITY_G_CM3: f64 = 0.40;
const CARBON_FRACTION: f64 = 0.47;
const MOLAR_MASS_C_KG: f64 = 0.012011;
const LEAF_M2_PER_MOL_C: f64 = 0.307;
const INITIAL_LEAF_FRACTION: f64 = 0.04;
const INITIAL_ROOT_FRACTION: f64 = 0.06;
const MAX_HEIGHT_M: f64 = 45.0;
const MAX_LEAF_AREA_M2: f64 = 180.0;
const SCORE_START_YEAR: i32 = 2010;
const SCORE_END_YEAR: i32 = 2012;

#[derive(Clone)]
struct Tree {
    code: u32,
    x: f64,
    y: f64,
    col: usize,
    row: usize,
    d4_cm: Option<f64>,
    h4_m: f64,
    h7_m: Option<f64>,
    n_alive_ew: usize,
    has_taller_ew: bool,
    taller_excess_m: f64,
}

struct Block {
    name: &'static str,
    cols: usize,
    rows: usize,
    trees: Vec<Tree>,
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

struct RawRow {
    code: u32,
    x: f64,
    y: f64,
    d4_cm: Option<f64>,
    h4_m: Option<f64>,
    h7_m: Option<f64>,
}

fn load_blocks() -> Result<(Block, Block)> {
    let mut reader = csv::Reader::from_reader(PHENO_RAW.as_bytes());
    let mut north_raw = Vec::new();
    let mut south_raw = Vec::new();
    for row in reader.records() {
        let r = row?;
        let code: u32 = r[0].trim().parse()?;
        let x: f64 = r[2].trim().parse()?;
        let y: f64 = r[3].trim().parse()?;
        let d4_cm = parse_opt(&r[7]);
        let h4_m = parse_opt(&r[15]);
        let h7_m = parse_opt(&r[16]);
        let rec = RawRow {
            code,
            x,
            y,
            d4_cm,
            h4_m,
            h7_m,
        };
        if y >= NORTH_BLOCK_Y_MIN {
            north_raw.push(rec);
        } else {
            south_raw.push(rec);
        }
    }
    Ok((
        build_block("north_development", &north_raw),
        build_block("south_held_out", &south_raw),
    ))
}

fn build_block(name: &'static str, raw: &[RawRow]) -> Block {
    let x_min = raw.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
    let y_min = raw.iter().map(|r| r.y).fold(f64::INFINITY, f64::min);
    let mut max_col = 0usize;
    let mut max_row = 0usize;
    let mut trees = Vec::new();
    for r in raw {
        let col = ((r.x - x_min) / CELL_M).round() as usize + 1;
        let row = ((r.y - y_min) / CELL_M).round() as usize + 1;
        max_col = max_col.max(col);
        max_row = max_row.max(row);
        if let Some(h4) = r.h4_m {
            trees.push(Tree {
                code: r.code,
                x: r.x,
                y: r.y,
                col,
                row,
                d4_cm: r.d4_cm,
                h4_m: h4,
                h7_m: r.h7_m,
                n_alive_ew: 0,
                has_taller_ew: false,
                taller_excess_m: 0.0,
            });
        }
    }
    // Opening age-4 neighbour covariates strictly from (X, Y, H4).
    let snapshot: Vec<(f64, f64, f64)> = trees.iter().map(|t| (t.x, t.y, t.h4_m)).collect();
    for (i, t) in trees.iter_mut().enumerate() {
        for (j, &(nx, ny, nh4)) in snapshot.iter().enumerate() {
            if i == j {
                continue;
            }
            let dx = (nx - t.x).abs();
            let dy = (ny - t.y).abs();
            let is_ew = (dx - 3.0).abs() < 0.5 && dy < 0.5;
            let is_ns = dx < 0.5 && (dy - 6.0).abs() < 0.5;
            if is_ew {
                t.n_alive_ew += 1;
                if nh4 > t.h4_m {
                    t.has_taller_ew = true;
                }
            }
            if (is_ew || is_ns) && nh4 > t.h4_m {
                t.taller_excess_m += nh4 - t.h4_m;
            }
        }
    }
    // 1-cell border on east/west/south and 2-cell room on north so every tree has (col, row + 1).
    Block {
        name,
        cols: max_col + 2,
        rows: max_row + 2,
        trees,
    }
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
        let at = date
            .and_hms_opt(0, 0, 0)
            .expect("midnight")
            .and_utc()
            .timestamp()
            - 8 * 3600;
        first_at.get_or_insert(at);
        last_end = at + 86_400;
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

fn initial_structural_mol_c(h_m: f64, d_cm: Option<f64>) -> f64 {
    let dbh_cm = d_cm.unwrap_or(1.25 * h_m);
    let agb_kg = 0.0673 * (WOOD_DENSITY_G_CM3 * dbh_cm * dbh_cm * h_m).powf(0.976);
    let wood_mol_c = (agb_kg * CARBON_FRACTION) / MOLAR_MASS_C_KG;
    wood_mol_c / (1.0 - INITIAL_LEAF_FRACTION - INITIAL_ROOT_FRACTION)
}

#[derive(Clone, Copy)]
enum Arm {
    Isolated3x3,
    Isolated3x6,
    Spatial2dLight,
    Spatial2dLightWater,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Isolated3x3 => "isolated_3x3",
            Self::Isolated3x6 => "isolated_3x6",
            Self::Spatial2dLight => "spatial_2d_light",
            Self::Spatial2dLightWater => "spatial_2d_light_water",
        }
    }
}

fn build_scenario(block: &Block, arm: Arm, forcing: &[Value]) -> Value {
    let (cols, rows, width_m, directional) = match arm {
        Arm::Isolated3x3 => (block.trees.len(), 1, CELL_M, false),
        Arm::Isolated3x6 => (block.trees.len(), 1, ISOLATED_3X6_WIDTH_M, false),
        Arm::Spatial2dLight | Arm::Spatial2dLightWater => (block.cols, block.rows, CELL_M, true),
    };
    let cells = cols * rows;
    let surface_cap = vec![SURFACE_M * FIELD_CAPACITY; cells];
    let surface_init = vec![SURFACE_M * INITIAL_WATER_FRAC; cells];
    let lower_cap = vec![LOWER_M * FIELD_CAPACITY; cells];
    let lower_init = vec![LOWER_M * INITIAL_WATER_FRAC; cells];

    let isolated_roots = json!([
        { "east_cells": 0, "north_cells": 0, "layer": 0, "parts": 3 },
        { "east_cells": 0, "north_cells": 0, "layer": 1, "parts": 7 }
    ]);
    let private_18m2_roots = json!([
        { "east_cells": 0, "north_cells": 0, "layer": 0, "parts": 3 },
        { "east_cells": 0, "north_cells": 1, "layer": 0, "parts": 3 },
        { "east_cells": 0, "north_cells": 0, "layer": 1, "parts": 7 },
        { "east_cells": 0, "north_cells": 1, "layer": 1, "parts": 7 }
    ]);
    let mut shared_roots_vec = Vec::new();
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let w: u32 = match (dx.abs(), dy.abs()) {
                (0, 0) => 4,
                (1, 0) | (0, 1) => 2,
                _ => 1,
            };
            shared_roots_vec
                .push(json!({ "east_cells": dx, "north_cells": dy, "layer": 0, "parts": 3 * w }));
            shared_roots_vec
                .push(json!({ "east_cells": dx, "north_cells": dy, "layer": 1, "parts": 7 * w }));
        }
    }
    let shared_roots = Value::Array(shared_roots_vec);

    let plants: Vec<Value> = block
        .trees
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let structural = initial_structural_mol_c(t.h4_m, t.d4_cm);
            let (east_m, north_m, roots) = match arm {
                Arm::Isolated3x3 | Arm::Isolated3x6 => {
                    ((i as f64 + 0.5) * width_m, 0.5 * width_m, &isolated_roots)
                }
                Arm::Spatial2dLight => (
                    (t.col as f64 + 0.5) * CELL_M,
                    (t.row as f64 + 0.5) * CELL_M,
                    &private_18m2_roots,
                ),
                Arm::Spatial2dLightWater => (
                    (t.col as f64 + 0.5) * CELL_M,
                    (t.row as f64 + 0.5) * CELL_M,
                    &shared_roots,
                ),
            };
            json!({
                "id": t.code,
                "form": "tree",
                "east_m": east_m,
                "north_m": north_m,
                "height_m": t.h4_m,
                "structural_mol_c": structural,
                "reserve_mol_c": 0.12 * structural,
                "roots": roots,
            })
        })
        .collect();

    let mut scenario = json!({
        "model": "living-garden",
        "step_seconds": 86_400,
        "light_sample_seconds": 10_800,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": LAT_DEG, "longitude_deg": LON_DEG },
            "grid": { "columns": cols, "rows": rows, "width_m": width_m },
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

    if directional {
        scenario["crown_light"] = json!({
            "model": "crown-light-grid",
            "directional": true,
            "grid": { "columns": cols, "rows": rows, "width_m": CELL_M },
            "boundary": "confine_foliage_to_plot",
            "extinction": 0.5,
            "provenance": "Surveyed UTM 3 m x 6 m plantation positions from Tani et al. 2023 (CC0), square crowns, k = 0.5",
        });
    } else {
        scenario["canopy_model"] = json!("horizontal-canopy");
    }
    scenario
}

fn pearson(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len() as f64;
    if n < 2.0 {
        return 0.0;
    }
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let (mut cov, mut vx, mut vy) = (0.0, 0.0, 0.0);
    for (x, y) in xs.iter().zip(ys) {
        cov += (x - mx) * (y - my);
        vx += (x - mx).powi(2);
        vy += (y - my).powi(2);
    }
    if vx > 0.0 && vy > 0.0 {
        cov / (vx * vy).sqrt()
    } else {
        0.0
    }
}

fn solve_ols(x: &[Vec<f64>], y: &[f64]) -> Vec<f64> {
    let p = x[0].len();
    let mut a = vec![vec![0.0; p + 1]; p];
    for (row, &yi) in x.iter().zip(y) {
        for r in 0..p {
            for c in 0..p {
                a[r][c] += row[r] * row[c];
            }
            a[r][p] += row[r] * yi;
        }
    }
    for col in 0..p {
        let mut pivot = col;
        for r in (col + 1)..p {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for v in &mut a[col][col..=p] {
            *v /= div;
        }
        let pivot_row = a[col].clone();
        for (r, row) in a.iter_mut().enumerate() {
            if r == col {
                continue;
            }
            let f = row[col];
            for (dst, &src) in row[col..=p].iter_mut().zip(&pivot_row[col..=p]) {
                *dst -= f * src;
            }
        }
    }
    (0..p).map(|r| a[r][p]).collect()
}

struct Rivals {
    mean_dh: f64,
    height_beta: Vec<f64>,
    neighbour_beta: Vec<f64>,
}

impl Rivals {
    fn fit(dev: &Block) -> Self {
        let scored: Vec<&Tree> = dev.trees.iter().filter(|t| t.h7_m.is_some()).collect();
        let y: Vec<f64> = scored.iter().map(|t| t.h7_m.unwrap() - t.h4_m).collect();
        let mean_dh = y.iter().sum::<f64>() / y.len() as f64;
        let x_h: Vec<Vec<f64>> = scored.iter().map(|t| vec![1.0, t.h4_m]).collect();
        let x_n: Vec<Vec<f64>> = scored
            .iter()
            .map(|t| vec![1.0, t.h4_m, t.n_alive_ew as f64, t.taller_excess_m])
            .collect();
        Self {
            mean_dh,
            height_beta: solve_ols(&x_h, &y),
            neighbour_beta: solve_ols(&x_n, &y),
        }
    }
    fn predict_height(&self, t: &Tree) -> f64 {
        self.height_beta[0] + self.height_beta[1] * t.h4_m
    }
    fn predict_neighbour(&self, t: &Tree) -> f64 {
        self.neighbour_beta[0]
            + self.neighbour_beta[1] * t.h4_m
            + self.neighbour_beta[2] * t.n_alive_ew as f64
            + self.neighbour_beta[3] * t.taller_excess_m
    }
}

fn score_predictions(trees: &[Tree], preds: &[f64]) -> Result<Value> {
    let mut err = Errors::default();
    let (mut obs_v, mut pred_v) = (Vec::new(), Vec::new());
    let (mut obs_exp, mut obs_shd) = (Vec::new(), Vec::new());
    let (mut pred_exp, mut pred_shd) = (Vec::new(), Vec::new());
    for (t, &p) in trees.iter().zip(preds) {
        let Some(h7) = t.h7_m else { continue };
        let o = h7 - t.h4_m;
        err.add(p, o);
        obs_v.push(o);
        pred_v.push(p);
        if t.has_taller_ew {
            obs_shd.push(o);
            pred_shd.push(p);
        } else {
            obs_exp.push(o);
            pred_exp.push(p);
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let sample_var = |v: &[f64]| {
        if v.len() < 2 {
            return 0.0;
        }
        let mu = mean(v);
        v.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / (v.len() - 1) as f64
    };
    let se_diff = |a: &[f64], b: &[f64]| {
        (sample_var(a) / a.len().max(1) as f64 + sample_var(b) / b.len().max(1) as f64).sqrt()
    };
    let m = err.metrics()?;
    let obs_contrast = mean(&obs_exp) - mean(&obs_shd);
    let pred_contrast = mean(&pred_exp) - mean(&pred_shd);
    Ok(json!({
        "scored_trees": obs_v.len(),
        "exposed_trees": obs_exp.len(),
        "shaded_ew_trees": obs_shd.len(),
        "rmse_m": m["rmse"],
        "mae_m": m["mae"],
        "bias_m": m["bias"],
        "correlation": pearson(&pred_v, &obs_v),
        "mean_observed_dh_m": mean(&obs_v),
        "mean_predicted_dh_m": mean(&pred_v),
        "observed_contrast_exposed_minus_shaded_m": obs_contrast,
        "se_observed_contrast_m": se_diff(&obs_exp, &obs_shd),
        "predicted_contrast_exposed_minus_shaded_m": pred_contrast,
        "se_predicted_contrast_m": se_diff(&pred_exp, &pred_shd),
        "contrast_error_m": pred_contrast - obs_contrast,
    }))
}

fn run_arm(block: &Block, arm: Arm, end_s: i64, forcing: &[Value]) -> Result<Value> {
    let scenario = build_scenario(block, arm, forcing);
    let bytes = serde_json::to_vec(&scenario)?;
    let mut run = Run::from_json(&bytes)?;
    let state = run.seek(Tick(end_s))?;
    let hash = state.hash()?;

    let preds: Vec<f64> = block
        .trees
        .iter()
        .zip(&state.plants)
        .map(|(t, p)| {
            debug_assert_eq!(p.id.0, t.code);
            p.height_m - t.h4_m
        })
        .collect();
    let mut exp_leaf = Vec::new();
    let mut shd_leaf = Vec::new();
    for (t, p) in block.trees.iter().zip(&state.plants) {
        if t.h7_m.is_none() {
            continue;
        }
        if t.has_taller_ew {
            shd_leaf.push(p.leaf_area_m2);
        } else {
            exp_leaf.push(p.leaf_area_m2);
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let metrics = score_predictions(&block.trees, &preds)?;
    Ok(json!({
        "arm": arm.name(),
        "opening_trees": block.trees.len(),
        "state_sha256": hash,
        "carbon_residual_mol_c": state.budget.carbon_residual_mol_c,
        "water_residual_m3": state.budget.water_residual_m3,
        "mean_closing_leaf_area_exposed_m2": mean(&exp_leaf),
        "mean_closing_leaf_area_shaded_m2": mean(&shd_leaf),
        "metrics": metrics,
    }))
}

fn eval_block(
    block: &Block,
    rivals: &Rivals,
    end_s: i64,
    forcing: &[Value],
    check_replay: bool,
) -> Result<Value> {
    let mut arms = serde_json::Map::new();
    for arm in [
        Arm::Isolated3x3,
        Arm::Isolated3x6,
        Arm::Spatial2dLight,
        Arm::Spatial2dLightWater,
    ] {
        arms.insert(arm.name().into(), run_arm(block, arm, end_s, forcing)?);
    }
    let replay_matches = if check_replay {
        let second = run_arm(block, Arm::Spatial2dLight, end_s, forcing)?;
        Some(second["state_sha256"] == arms["spatial_2d_light"]["state_sha256"])
    } else {
        None
    };

    let zero_preds = vec![0.0; block.trees.len()];
    let mean_preds = vec![rivals.mean_dh; block.trees.len()];
    let height_preds: Vec<f64> = block
        .trees
        .iter()
        .map(|t| rivals.predict_height(t))
        .collect();
    let nbr_preds: Vec<f64> = block
        .trees
        .iter()
        .map(|t| rivals.predict_neighbour(t))
        .collect();

    Ok(json!({
        "block": block.name,
        "grid_cells": [block.cols, block.rows],
        "opening_trees": block.trees.len(),
        "replay_matches_spatial_2d_light": replay_matches,
        "arms": arms,
        "rivals": {
            "zero_growth": score_predictions(&block.trees, &zero_preds)?,
            "development_mean": score_predictions(&block.trees, &mean_preds)?,
            "initial_height_line": score_predictions(&block.trees, &height_preds)?,
            "neighbour_line": score_predictions(&block.trees, &nbr_preds)?,
        },
    }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let (north, south) = load_blocks()?;
    let (start_s, end_s, forcing) = load_forcing(SCORE_START_YEAR, SCORE_END_YEAR)?;
    let rivals = Rivals::fit(&north);
    let dev = eval_block(&north, &rivals, end_s, &forcing, !held_out)?;
    let test = if held_out {
        Some(eval_block(&south, &rivals, end_s, &forcing, true)?)
    } else {
        None
    };

    let decision = if let Some(t) = &test {
        let iso_rmse = t["arms"]["isolated_3x6"]["metrics"]["rmse_m"]
            .as_f64()
            .unwrap();
        let best_rival_rmse = [
            "zero_growth",
            "development_mean",
            "initial_height_line",
            "neighbour_line",
        ]
        .iter()
        .map(|k| t["rivals"][k]["rmse_m"].as_f64().unwrap())
        .fold(f64::INFINITY, f64::min);
        let check_arm = |k: &str| {
            let a = &t["arms"][k];
            let rmse = a["metrics"]["rmse_m"].as_f64().unwrap();
            let obs_c = a["metrics"]["observed_contrast_exposed_minus_shaded_m"]
                .as_f64()
                .unwrap();
            let pred_c = a["metrics"]["predicted_contrast_exposed_minus_shaded_m"]
                .as_f64()
                .unwrap();
            let c_err = a["metrics"]["contrast_error_m"].as_f64().unwrap().abs();
            let c_res = a["carbon_residual_mol_c"].as_f64().unwrap().abs();
            let w_res = a["water_residual_m3"].as_f64().unwrap().abs();
            rmse <= iso_rmse - 0.05
                && rmse <= 0.95 * best_rival_rmse
                && obs_c.signum() == pred_c.signum()
                && c_err <= 0.50
                && c_res < 1e-6
                && w_res < 1e-6
                && t["replay_matches_spatial_2d_light"] == json!(true)
        };
        let supported = check_arm("spatial_2d_light") || check_arm("spatial_2d_light_water");
        json!({
            "outcome": if supported { "Supported" } else { "Rejected" },
            "isolated_3x6_rmse_m": iso_rmse,
            "best_rival_rmse_m": best_rival_rmse,
            "spatial_2d_light_beats_isolated": t["arms"]["spatial_2d_light"]["metrics"]["rmse_m"].as_f64().unwrap() < iso_rmse,
            "spatial_2d_light_water_beats_isolated": t["arms"]["spatial_2d_light_water"]["metrics"]["rmse_m"].as_f64().unwrap() < iso_rmse,
        })
    } else {
        json!({ "outcome": "Development screen only (held-out block not scored)" })
    };

    Ok(json!({
        "protocol": PROTOCOL,
        "interval": "age 4 -> 7 (2010-01-01 to 2012-12-31)",
        "days": (end_s - start_s) / 86_400,
        "source": "Tani et al. 2023, Dryad 10.5061/dryad.kkwh70s8d / Zenodo 10048943 (CC0)",
        "weather_source": "NASA POWER daily (MERRA-2, CERES SYN1deg), -0.678 S 112.205 E",
        "fitted_rivals_on_north_development": {
            "development_mean_dh_m": rivals.mean_dh,
            "initial_height_beta": rivals.height_beta,
            "neighbour_line_beta": rivals.neighbour_beta,
        },
        "development": dev,
        "held_out": test,
        "decision": decision,
    }))
}

pub(crate) fn eval_south_block() -> Result<Value> {
    let (_north, south) = load_blocks()?;
    let (_start_s, end_s, forcing) = load_forcing(SCORE_START_YEAR, SCORE_END_YEAR)?;
    let run_variant = |arm: Arm, wood_scale: Option<f64>, plastic: bool| -> Result<Value> {
        let mut s = build_scenario(&south, arm, &forcing);
        if let Some(cw) = wood_scale {
            s["allometric_growth"]["forms"]["tree"]["stem_wood_scale_mol_c"] = json!(cw);
        }
        if !matches!(arm, Arm::Spatial2dLight | Arm::Spatial2dLightWater) {
            s["canopy_model"] = json!(ecosim::living::TWO_LEAF_CANOPY_MODEL);
        }
        if plastic {
            s["crown_plasticity"] = json!({
                "model": ecosim::living::CROWN_PLASTICITY_MODEL,
                "provenance": "Poorter et al. (2003) / Valladares & Niinemets (2008) default photomorphic shade-avoidance slenderness (0.20)",
                "shade_avoidance_strength": 0.20
            });
        }
        let mut run = Run::from_json(&serde_json::to_vec(&s)?)?;
        let state = run.seek(Tick(end_s))?;
        let preds: Vec<f64> = state
            .plants
            .iter()
            .zip(&south.trees)
            .map(|(p, t)| p.height_m - t.h4_m)
            .collect();
        let mut out = json!({
            "metrics": score_predictions(&south.trees, &preds)?,
            "carbon_residual_mol_c": state.budget.carbon_residual_mol_c,
            "water_residual_m3": state.budget.water_residual_m3,
        });
        if plastic {
            let trees: Vec<[f64; 3]> = south
                .trees
                .iter()
                .zip(&preds)
                .filter_map(|(t, &p)| {
                    let obs_dh = t.h7_m? - t.h4_m;
                    Some([
                        (obs_dh * 1000.0).round() / 1000.0,
                        (p * 1000.0).round() / 1000.0,
                        if t.has_taller_ew { 1.0 } else { 0.0 },
                    ])
                })
                .collect();
            out["trees"] = json!(trees);
        }
        Ok(out)
    };
    let density_cw = Some(2.2 * (WOOD_DENSITY_G_CM3 / 0.50));
    Ok(json!({
        "isolated_3x6_default": run_variant(Arm::Isolated3x6, None, false)?,
        "isolated_3x6_density_scaled": run_variant(Arm::Isolated3x6, density_cw, false)?,
        "spatial_2d_light_default": run_variant(Arm::Spatial2dLight, None, false)?,
        "spatial_2d_light_plastic": run_variant(Arm::Spatial2dLight, None, true)?,
        "spatial_2d_light_density_scaled": run_variant(Arm::Spatial2dLight, density_cw, false)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_two_spatial_blocks_with_expected_spacing() -> Result<()> {
        let (north, south) = load_blocks()?;
        assert_eq!(north.trees.len(), 415);
        assert_eq!(south.trees.len(), 409);
        assert_eq!(north.trees.iter().filter(|t| t.h7_m.is_some()).count(), 342);
        assert_eq!(south.trees.iter().filter(|t| t.h7_m.is_some()).count(), 368);
        assert!(north.trees.iter().any(|t| t.has_taller_ew));
        assert!(north.trees.iter().any(|t| !t.has_taller_ew));
        Ok(())
    }
}
