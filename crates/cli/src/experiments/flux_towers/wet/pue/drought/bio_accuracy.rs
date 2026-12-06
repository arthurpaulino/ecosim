//! Multi-biome biological accuracy evaluation (`bio-accuracy`) of `water-energy-physiology`,
//! `two-leaf-canopy`, `allometric-growth`, `seasonal-canopy`, `wet-weather`, and `crown-plasticity`
//! across:
//! - Axis A: Puéchabon (`FR-Pue`, 2004–2007) joint GPP + transpiration + wood + respiration ledger
//! - Axis B: All 22 PLUMBER2 flux towers aligned to the official 3-way split (8 development,
//!   6 intermediate, 8 strictly unseen final towers), comparing supplied MODIS LAI, coupled
//!   dynamic LAI (MODIS-bounded and unanchored biome-prior), wet-canopy interception, and the
//!   out-of-sample PLUMBER `1lin` downward-shortwave empirical baseline (Best et al. 2015;
//!   Abramowitz et al. 2024)
//! - Axis C: Dois Vizinhos *Trema micrantha* restoration planting (Paraná, Brazil, months 1–42)
//! - Axis D: Unseen *Shorea macrophylla* South block (`N = 368`, ages 4→7, 2010–2012)
use super::coupling::{
    load_pue_carbon, score_pue_daily, score_tower_run, simulate_prescribed_daily,
};
use super::*;
use crate::planting::{Planting, boundary};
use chrono::{Days, Months, NaiveDate};
use ecosim::living::{
    AllometricRule, BIOMECHANICAL_GROWTH_MODEL, DEFAULT_WILTING_CAPACITY_FRACTION, Form,
    PHYSIOLOGY_MODEL, SEASONAL_CANOPY_MODEL, TWO_LEAF_CANOPY_MODEL, WET_WEATHER_MODEL,
};

pub(crate) const PROTOCOL: &str = "bio-accuracy";

const DV_PLAN: &[u8] =
    include_bytes!("../../../../../../../../data/restoration-planting/plan.json");
const DV_WEATHER: &[u8] =
    include_bytes!("../../../../../../../../data/restoration-planting/weather.json");
const DV_WATER: &[u8] = include_bytes!("../../../../../../../../data/observations/dois-water.csv");
const AMAZON_CARBON: &str =
    include_str!("../../../../../../../../data/observations/plumber2/temperature-carbon.csv");

fn load_site_gpp(code: &str) -> Vec<(f64, f64)> {
    AMAZON_CARBON
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split(',');
            let site = cols.next()?;
            if site != code {
                return None;
            }
            let _date = cols.next()?;
            let nt: f64 = cols.next()?.parse().ok()?;
            let dt: f64 = cols.next()?.parse().ok()?;
            Some((nt, dt))
        })
        .collect()
}

fn score_amazon_site(run: &Value, obs_gpp: &[(f64, f64)]) -> Result<Value> {
    let sim_daily: Vec<f64> = run["daily_gpp_g_c_m2"]
        .as_array()
        .ok_or("missing daily_gpp_g_c_m2")?
        .iter()
        .filter_map(|v| v.as_f64())
        .collect();
    let n = sim_daily.len().min(obs_gpp.len());
    let mut e_nt = Errors::default();
    let mut e_dt = Errors::default();
    let (mut obs_nt_sum, mut obs_dt_sum) = (0.0, 0.0);
    for i in 0..n {
        let (nt, dt) = obs_gpp[i];
        e_nt.add(sim_daily[i], nt);
        e_dt.add(sim_daily[i], dt);
        obs_nt_sum += nt;
        obs_dt_sum += dt;
    }
    let sim_gpp = run["annual_gpp_g_c_m2"].as_f64().unwrap_or(0.0);
    let sim_ra = run["annual_plant_resp_g_c_m2"].as_f64().unwrap_or(0.0);
    let cue = if sim_gpp > 0.0 {
        1.0 - sim_ra / sim_gpp
    } else {
        0.0
    };
    Ok(json!({
        "et_rmse_mm_day": run["et_rmse_mm_day"],
        "et_bias_mm_day": run["et_bias_mm_day"],
        "dry_season_et_bias_mm_day": run["dry_season_et_bias_mm_day"],
        "annual_gpp_g_c_m2": sim_gpp,
        "tower_gpp_nt_g_c_m2": obs_nt_sum,
        "tower_gpp_dt_g_c_m2": obs_dt_sum,
        "daily_gpp_nt_rmse_g_c_m2_day": e_nt.metrics()?["rmse"],
        "daily_gpp_dt_rmse_g_c_m2_day": e_dt.metrics()?["rmse"],
        "annual_plant_resp_g_c_m2": sim_ra,
        "cue": cue,
    }))
}

fn axis_a_pue_ablation() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("FR-Pue missing")?;
    let obs = load_pue_carbon()?;
    let daily_csv = files(&site.code).ok_or("FR-Pue daily LAI missing")?.1;
    let offset = site.utc_offset_s;

    let wood = (recovery::carbon::wood_g_m2(5933.0, 24.9)
        + recovery::carbon::wood_g_m2(6433.0, 29.8))
        / 2.0;

    let annual_transpiration_json = |c: &[Annual], d: &[Annual]| {
        json!({
            "years": YEARS.iter().map(|y| y.0).collect::<Vec<_>>(),
            "obs_control": YEARS.iter().map(|y| y.2).collect::<Vec<_>>(),
            "obs_dry": INPUTS.iter().map(|x| x.2).collect::<Vec<_>>(),
            "obs_reduction": YEARS.iter().zip(INPUTS).map(|(y, x)| y.2 - x.2).collect::<Vec<_>>(),
            "sim_control": c.iter().map(|a| a.transpiration_mm).collect::<Vec<_>>(),
            "sim_dry": d.iter().map(|a| a.transpiration_mm).collect::<Vec<_>>(),
            "sim_reduction": c.iter().zip(d).map(|(a, b)| a.transpiration_mm - b.transpiration_mm).collect::<Vec<_>>(),
        })
    };

    let eval_coupled = |two_leaf: bool, binary_shed: bool| -> Result<Value> {
        let mut cc = recovery::base(&site, false)?;
        let mut cd = recovery::base(&site, true)?;
        for s in [&mut cc, &mut cd] {
            recovery::treatment(s, &site, true, binary_shed.then_some(0.5));
            recovery::carbon_cost(s, recovery::OAK_AREA, true);
            recovery::carbon::set_stock(s, wood, true);
            if two_leaf {
                s["canopy_model"] = json!(TWO_LEAF_CANOPY_MODEL);
            }
            s["water_energy_physiology"]["model"] = json!(PHYSIOLOGY_MODEL);
            s["allometric_growth"]["model"] = json!(BIOMECHANICAL_GROWTH_MODEL);
        }
        let (ca, ch, clai) = recovery::replay(&cc, offset, false)?;
        let (da, dh, dlai) = recovery::replay(&cd, offset, true)?;
        let (red, scores) = paired_scores(&ca, &da)?;
        let cdaily: Vec<[f64; 2]> = ch
            .iter()
            .filter(|y| y.year >= 2004)
            .flat_map(|y| y.carbon.daily.iter().copied())
            .collect();
        let gpp = score_pue_daily(&cdaily, &obs)?;
        let c_sum = recovery::carbon::summary(&ch);
        let d_sum = recovery::carbon::summary(&dh);
        Ok(json!({
            "mean_lai": { "control": clai, "dry": dlai, "reduction": clai - dlai },
            "gpp": gpp,
            "transpiration_scores_mm": scores,
            "annual_transpiration_mm": annual_transpiration_json(&ca, &da),
            "mean_drought_reduction_mm": red.iter().sum::<f64>() / 4.0,
            "wood_increment_g_c_m2_yr": {
                "control": c_sum["mean_wood_increment"],
                "dry": d_sum["mean_wood_increment"],
            },
        }))
    };

    // Prescribed measured oak LAI under two-leaf canopy.
    let monthly = leaves::Schedule::measured(daily_csv, offset)?;
    let mut oak_c = monthly.transform(true, true, offset);
    oak_c.lai.fill(1.89);
    let mut oak_d = oak_c.clone();
    oak_d.lai[12..].fill(1.55);
    let default_g0 = WaterEnergyPhysiology::default().medlyn_g0_mol_m2_s;
    let mut sc_phys = scenario(&site, &forcing_hours(false)?, PLOTS[0].1);
    let mut sd_phys = scenario(&site, &forcing_hours(true)?, PLOTS[0].1);
    for s in [&mut sc_phys, &mut sd_phys] {
        configure(s, true, LOW_G1);
        s["model"] = json!("living-garden");
        s.as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        s["organ_allocation"] = tower_allocation();
        s["canopy_model"] = json!(TWO_LEAF_CANOPY_MODEL);
        s["water_energy_physiology"]["model"] = json!(PHYSIOLOGY_MODEL);
    }
    let default_cap = sc_phys["leaf_response"]["gross_capacity_umol_co2_m2_s"]
        .as_f64()
        .ok_or("missing default leaf capacity")?;
    leaves::install(&mut sc_phys, &site, &oak_c, default_g0, default_cap);
    leaves::install(&mut sd_phys, &site, &oak_d, default_g0, default_cap);
    let c_sup = simulate_prescribed_daily(&sc_phys, offset, false, &oak_c)?;
    let d_sup = simulate_prescribed_daily(&sd_phys, offset, true, &oak_d)?;
    let (red_sup, scores_sup) = paired_scores(&c_sup.annual, &d_sup.annual)?;
    let gpp_sup = score_pue_daily(&c_sup.daily, &obs)?;

    Ok(json!({
        "coupled_layered": eval_coupled(false, false)?,
        "coupled_two_leaf": eval_coupled(true, false)?,
        "coupled_two_leaf_shedding": eval_coupled(true, true)?,
        "supplied_oak_lai": {
            "mean_lai": { "control": c_sup.mean_lai, "dry": d_sup.mean_lai, "reduction": c_sup.mean_lai - d_sup.mean_lai },
            "gpp": gpp_sup,
            "transpiration_scores_mm": scores_sup,
            "annual_transpiration_mm": annual_transpiration_json(&c_sup.annual, &d_sup.annual),
            "mean_drought_reduction_mm": red_sup.iter().sum::<f64>() / 4.0,
        },
    }))
}

/// Biome-generic opening LAI and ceiling priors by IGBP land-cover class for the blind
/// unanchored dynamic-LAI check (no site MODIS LAI used anywhere in initialization or caps).
fn biome_generic_lai_prior(igbp: &str) -> (f64, f64) {
    match igbp {
        "EBF" | "ENF" | "DBF" | "MF" => (3.0, 6.0),
        "SAV" | "WSA" => (1.2, 3.5),
        _ => (0.8, 3.0),
    }
}

/// Daily mean forcing + measured tower ET used by the PLUMBER empirical benchmark ladder
/// (`1lin`, `2lin`, `3km27`; Best et al. 2015; Abramowitz et al. 2024).
#[derive(Clone, Copy)]
struct DailyMetEt {
    sw: f64,
    air_c: f64,
    rh: f64,
    et_mm: f64,
}

/// Small exact Gaussian elimination with partial pivoting for OLS normal equations.
fn solve_linear<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for col in 0..N {
        let mut pivot = col;
        let mut max_abs = a[col][col].abs();
        for (row, vals) in a.iter().enumerate().skip(col + 1) {
            let v = vals[col].abs();
            if v > max_abs {
                max_abs = v;
                pivot = row;
            }
        }
        if max_abs < 1e-12 {
            return [0.0; N];
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let diag = a[col][col];
        let pivot_row = a[col];
        for row in (col + 1)..N {
            let f = a[row][col] / diag;
            a[row][col] = 0.0;
            for (cell, &p) in a[row].iter_mut().zip(&pivot_row).skip(col + 1) {
                *cell -= f * p;
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; N];
    for i in (0..N).rev() {
        let mut sum = b[i];
        for k in (i + 1)..N {
            sum -= a[i][k] * x[k];
        }
        x[i] = sum / a[i][i];
    }
    x
}

/// Ridge-stabilized OLS `y = beta · x` over `N`-element feature vectors (ridge applied to slopes only).
fn fit_ols<const N: usize>(rows: &[([f64; N], f64)], ridge: f64) -> [f64; N] {
    if rows.len() < N {
        return [0.0; N];
    }
    let mut xtx = [[0.0; N]; N];
    let mut xty = [0.0; N];
    for &(x, y) in rows {
        for i in 0..N {
            xty[i] += x[i] * y;
            for j in 0..N {
                xtx[i][j] += x[i] * x[j];
            }
        }
    }
    for (i, row) in xtx.iter_mut().enumerate().skip(1) {
        row[i] += ridge;
    }
    solve_linear(xtx, xty)
}

fn dot<const N: usize>(w: [f64; N], x: [f64; N]) -> f64 {
    w.iter().zip(x.iter()).map(|(a, b)| a * b).sum()
}

/// Fitted PLUMBER empirical benchmark ladder (`1lin`, `2lin`, `3km27`; Best et al. 2015;
/// Abramowitz et al. 2024) trained strictly on a provided set of training sites.
struct PlumberEmpiricalLadder {
    beta_1lin: [f64; 2],
    beta_2lin: [f64; 3],
    mean3: [f64; 3],
    std3: [f64; 3],
    centers: [[f64; 3]; 27],
    cluster_beta: [[f64; 4]; 27],
}

impl PlumberEmpiricalLadder {
    fn fit(train: &[DailyMetEt]) -> Self {
        let f1: Vec<([f64; 2], f64)> = train.iter().map(|d| ([1.0, d.sw], d.et_mm)).collect();
        let f2: Vec<([f64; 3], f64)> = train
            .iter()
            .map(|d| ([1.0, d.sw, d.air_c], d.et_mm))
            .collect();
        let f3: Vec<([f64; 4], f64)> = train
            .iter()
            .map(|d| ([1.0, d.sw, d.air_c, d.rh], d.et_mm))
            .collect();
        let beta_1lin = fit_ols(&f1, 0.0);
        let beta_2lin = fit_ols(&f2, 1e-8);
        let beta_3lin_global = fit_ols(&f3, 1e-6);

        let n = train.len().max(1) as f64;
        let mut mean3 = [0.0; 3];
        for d in train {
            mean3[0] += d.sw;
            mean3[1] += d.air_c;
            mean3[2] += d.rh;
        }
        for m in &mut mean3 {
            *m /= n;
        }
        let mut std3 = [0.0; 3];
        for d in train {
            std3[0] += (d.sw - mean3[0]).powi(2);
            std3[1] += (d.air_c - mean3[1]).powi(2);
            std3[2] += (d.rh - mean3[2]).powi(2);
        }
        for s in &mut std3 {
            *s = (*s / n).sqrt().max(1e-6);
        }
        let z_pts: Vec<[f64; 3]> = train
            .iter()
            .map(|d| {
                [
                    (d.sw - mean3[0]) / std3[0],
                    (d.air_c - mean3[1]) / std3[1],
                    (d.rh - mean3[2]) / std3[2],
                ]
            })
            .collect();

        // Deterministic farthest-point k-means initialization (k = 27) + Lloyd refinement.
        let mut centers = [[0.0; 3]; 27];
        if !z_pts.is_empty() {
            let mut first = 0usize;
            let mut best_d0 = f64::INFINITY;
            for (i, z) in z_pts.iter().enumerate() {
                let d0 = z[0] * z[0] + z[1] * z[1] + z[2] * z[2];
                if d0 < best_d0 {
                    best_d0 = d0;
                    first = i;
                }
            }
            centers[0] = z_pts[first];
            let mut min_dist2: Vec<f64> = z_pts.iter().map(|z| dist2_3(*z, centers[0])).collect();
            for center in centers.iter_mut().skip(1) {
                let mut far_idx = 0usize;
                let mut far_d = -1.0_f64;
                for (i, &d) in min_dist2.iter().enumerate() {
                    if d > far_d {
                        far_d = d;
                        far_idx = i;
                    }
                }
                *center = z_pts[far_idx];
                for (i, z) in z_pts.iter().enumerate() {
                    let d = dist2_3(*z, *center);
                    if d < min_dist2[i] {
                        min_dist2[i] = d;
                    }
                }
            }

            let mut assign = vec![0usize; z_pts.len()];
            for _ in 0..60 {
                let mut changed = false;
                let mut sums = [[0.0; 3]; 27];
                let mut counts = [0usize; 27];
                for (i, &z) in z_pts.iter().enumerate() {
                    let c = nearest_center(z, &centers);
                    if c != assign[i] {
                        assign[i] = c;
                        changed = true;
                    }
                    counts[c] += 1;
                    for j in 0..3 {
                        sums[c][j] += z[j];
                    }
                }
                for c in 0..27 {
                    if counts[c] > 0 {
                        for j in 0..3 {
                            centers[c][j] = sums[c][j] / counts[c] as f64;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }

            let mut cluster_rows: [Vec<([f64; 4], f64)>; 27] = std::array::from_fn(|_| Vec::new());
            for (i, &c) in assign.iter().enumerate() {
                cluster_rows[c].push(f3[i]);
            }
            let mut cluster_beta = [beta_3lin_global; 27];
            for c in 0..27 {
                if cluster_rows[c].len() >= 6 {
                    cluster_beta[c] = fit_ols(&cluster_rows[c], 1e-4);
                }
            }
            return Self {
                beta_1lin,
                beta_2lin,
                mean3,
                std3,
                centers,
                cluster_beta,
            };
        }

        Self {
            beta_1lin,
            beta_2lin,
            mean3,
            std3,
            centers,
            cluster_beta: [beta_3lin_global; 27],
        }
    }

    fn predict_1lin(&self, d: DailyMetEt) -> f64 {
        dot(self.beta_1lin, [1.0, d.sw]).max(0.0)
    }

    fn predict_2lin(&self, d: DailyMetEt) -> f64 {
        dot(self.beta_2lin, [1.0, d.sw, d.air_c]).max(0.0)
    }

    fn predict_3km27(&self, d: DailyMetEt) -> f64 {
        let z = [
            (d.sw - self.mean3[0]) / self.std3[0],
            (d.air_c - self.mean3[1]) / self.std3[1],
            (d.rh - self.mean3[2]) / self.std3[2],
        ];
        let c = nearest_center(z, &self.centers);
        dot(self.cluster_beta[c], [1.0, d.sw, d.air_c, d.rh]).max(0.0)
    }
}

fn dist2_3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn nearest_center(z: [f64; 3], centers: &[[f64; 3]; 27]) -> usize {
    let mut best = 0usize;
    let mut best_d = f64::INFINITY;
    for (c, &center) in centers.iter().enumerate() {
        let d = dist2_3(z, center);
        if d < best_d {
            best_d = d;
            best = c;
        }
    }
    best
}

fn axis_b_all_plumber2() -> Result<Value> {
    let all_sites = sites()?;

    // Precompute daily mean (SWdown, Tair, RH) paired with tower-measured ET (mm d⁻¹)
    // for every site so we can score the full unseen PLUMBER empirical ladder
    // (`1lin`, `2lin`, `3km27`; Best et al. 2015; Abramowitz et al. 2024) with zero leakage.
    type SiteMetEtSeries = (String, Role, Vec<DailyMetEt>);
    let mut daily_met_et: Vec<SiteMetEtSeries> = Vec::new();
    for site in &all_sites {
        let Some((h_csv, d_csv)) = files(&site.code) else {
            continue;
        };
        let weather = hours(h_csv)?;
        let daily_obs = tower(d_csv)?;
        let score_start = year_start(site.year) - site.utc_offset_s;
        let scored_obs: Vec<&TowerDay> = daily_obs.iter().filter(|d| d.year == site.year).collect();
        let mut days = Vec::new();
        for (idx, obs) in scored_obs.iter().enumerate() {
            let Some(et_mm) = obs.measured_mm else {
                continue;
            };
            let day_t0 = score_start + idx as i64 * 86_400;
            let (mut sw_sum, mut t_sum, mut rh_sum, mut n) = (0.0, 0.0, 0.0, 0usize);
            for h in weather
                .iter()
                .filter(|h| h.start >= day_t0 && h.start < day_t0 + 86_400)
            {
                sw_sum += h.shortwave_w_m2;
                t_sum += h.air_c;
                rh_sum += h.humidity;
                n += 1;
            }
            if n > 0 {
                let nf = n as f64;
                days.push(DailyMetEt {
                    sw: sw_sum / nf,
                    air_c: t_sum / nf,
                    rh: rh_sum / nf,
                    et_mm,
                });
            }
        }
        daily_met_et.push((site.code.clone(), site.role, days));
    }

    // Fit empirical ladder strictly on the 8 official Development towers (zero leakage).
    let dev_train: Vec<DailyMetEt> = daily_met_et
        .iter()
        .filter(|(_, role, _)| *role == Role::Development)
        .flat_map(|(_, _, days)| days.iter().copied())
        .collect();
    let dev_ladder = PlumberEmpiricalLadder::fit(&dev_train);

    let mut rows = Vec::new();
    let mut ed2_sites = serde_json::Map::new();
    for site in &all_sites {
        let Some((h_csv, d_csv)) = files(&site.code) else {
            continue;
        };
        let weather = hours(h_csv)?;
        let daily_obs = tower(d_csv)?;
        let scored_lai: Vec<f64> = daily_obs
            .iter()
            .filter(|d| d.year == site.year)
            .map(|d| d.lai)
            .collect();
        if scored_lai.is_empty() {
            continue;
        }
        let mean_lai = scored_lai.iter().sum::<f64>() / scored_lai.len() as f64;
        let max_lai = daily_obs
            .iter()
            .map(|d| d.lai)
            .fold(mean_lai, f64::max)
            .max(0.2);

        let mut starts = Vec::new();
        let mut monthly_lai = Vec::new();
        for year in (site.year - 1)..=site.year {
            for month in 1..=12 {
                let d0 = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
                let vals: Vec<f64> = daily_obs
                    .iter()
                    .filter(|d| d.year == year && d.month == month)
                    .map(|d| d.lai)
                    .collect();
                if vals.is_empty() {
                    continue;
                }
                starts.push(
                    d0.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() - site.utc_offset_s,
                );
                monthly_lai.push((vals.iter().sum::<f64>() / vals.len() as f64).max(LEAFLESS_LAI));
            }
        }
        let mut s_sup = scenario(site, &weather, monthly_lai[0]);
        s_sup["model"] = json!("living-garden");
        s_sup
            .as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        s_sup["organ_allocation"] = tower_allocation();
        s_sup["canopy_model"] = json!(TWO_LEAF_CANOPY_MODEL);
        s_sup["water_energy_physiology"]["model"] = json!(PHYSIOLOGY_MODEL);
        let mut events = Vec::new();
        let p_sup = monthly_plant(
            1,
            &monthly_lai,
            site.canopy_height_m,
            [SURFACE_ROOT_PARTS, LOWER_ROOT_PARTS, 0],
            &starts,
            &mut events,
        );
        s_sup["plants"] = json!([p_sup]);
        s_sup["events"] = json!(events);
        let r_sup = score_tower_run(&s_sup, site, &weather, &daily_obs)?;

        let build_coupled = |opening_lai: f64, cap_lai: f64, wet_weather: bool| -> Value {
            let leaf_share = 0.14;
            let structural = opening_lai * CELL_M * CELL_M / LEAF_M2_PER_MOL_C / leaf_share;
            let mut s_cpl = scenario(site, &weather, opening_lai);
            s_cpl["model"] = json!("living-garden");
            s_cpl
                .as_object_mut()
                .unwrap()
                .remove("leaf_m2_per_mol_structural_c");
            let mut alloc = tower_allocation();
            alloc["initial"] =
                json!({"leaf_fraction": leaf_share, "root_fraction": leaf_share * 0.8});
            alloc["construction_yield"] = json!(0.75);
            alloc["wood_maintenance_per_day"] = json!(0.00035);
            alloc["root_maintenance_per_day"] = json!(0.002);
            s_cpl["organ_allocation"] = alloc;
            s_cpl["plants"][0]["structural_mol_c"] = json!(structural);
            s_cpl["plants"][0]["reserve_mol_c"] = json!(0.125 * structural);
            let mut rule = AllometricRule::default_for_form(Form::Tree);
            rule.max_height_m = site.canopy_height_m.max(0.5);
            rule.max_leaf_area_m2 = cap_lai * CELL_M * CELL_M;
            s_cpl["canopy_model"] = json!(TWO_LEAF_CANOPY_MODEL);
            s_cpl["water_energy_physiology"]["model"] = json!(PHYSIOLOGY_MODEL);
            s_cpl["allometric_growth"] =
                json!({"model": BIOMECHANICAL_GROWTH_MODEL, "forms": {"tree": rule}});
            if wet_weather {
                s_cpl["wet_weather"] = json!({
                    "model": WET_WEATHER_MODEL,
                    "canopy_mm_per_lai": 0.20,
                    "wet_surface": true,
                    "provenance": "Gash (1979) uniform 0.20 mm/LAI canopy interception test"
                });
            }
            if !site.water_limited && site.igbp == "EBF" {
                s_cpl["seasonal_canopy"] = json!({
                    "model": SEASONAL_CANOPY_MODEL,
                    "provenance": "Wu et al. (2016) tropical evergreen sunlit dry-season leaf flush",
                    "rules": [{
                        "plant_id": 1,
                        "trigger": {
                            "kind": "radiation_flush",
                            "shed_below_ppfd": 950.0,
                            "flush_above_ppfd": 1100.0,
                            "smoothing_days": 21.0,
                        },
                        "shed_leaf_fraction": 0.12,
                        "flush_reserve_fraction": 0.4,
                    }]
                });
            }
            s_cpl
        };

        let s_cpl = build_coupled(monthly_lai[0], max_lai, false);
        let r_cpl = score_tower_run(&s_cpl, site, &weather, &daily_obs)?;

        let (prior_open, prior_cap) = biome_generic_lai_prior(&site.igbp);
        let s_unanch = build_coupled(prior_open, prior_cap, false);
        let r_unanch = score_tower_run(&s_unanch, site, &weather, &daily_obs)?;

        let s_wet = build_coupled(monthly_lai[0], max_lai, true);
        let r_wet = score_tower_run(&s_wet, site, &weather, &daily_obs)?;

        let s_unanch_wet = build_coupled(prior_open, prior_cap, true);
        let r_unanch_wet = score_tower_run(&s_unanch_wet, site, &weather, &daily_obs)?;

        if matches!(site.code.as_str(), "GF-Guy" | "BR-Sa3") {
            let obs_gpp = load_site_gpp(&site.code);
            // Published ED-2.2 multi-year evaluation benchmarks from Longo et al. (2019, GMD 12,
            // 4347–4374, Table 1 & Sec. 3.1 / Fig. 5). Note: Paracou (`GF-Guy`) is the same tower,
            // whereas our bundled Tapajós tower (`BR-Sa3`, km 83 selectively logged) is a nearby
            // sister tower (~16 km) to Longo et al.'s Tapajós TNF (`BR-Sa1`, km 67 primary forest).
            let (
                ed2_et_bias,
                ed2_dry_et_bias,
                obs_ra,
                obs_ra_se,
                ed2_ra,
                ed2_ra_se,
                dry_lbl,
                ed2_site_note,
            ) = if site.code == "GF-Guy" {
                (
                    -0.23,
                    -0.12,
                    2800.0,
                    500.0,
                    2370.0,
                    100.0,
                    "Sep-Oct",
                    "Same tower (Paracou, GF-Guy)",
                )
            } else {
                (
                    0.28,
                    0.12,
                    1500.0,
                    400.0,
                    2360.0,
                    90.0,
                    "Aug-Nov",
                    "Nearby sister tower: EcoSim runs BR-Sa3 (km 83, logged); ED-2.2 & Malhi Ra are BR-Sa1 (km 67, primary)",
                )
            };
            ed2_sites.insert(
                site.code.clone(),
                json!({
                    "scored_year": site.year,
                    "site_alignment": ed2_site_note,
                    "split": match site.role {
                        Role::Development => "in_sample",
                        Role::HeldOut => "intermediate",
                        Role::Final => "unseen_final",
                    },
                    "dry_season_months": dry_lbl,
                    "ecosim_coupled_dry": score_amazon_site(&r_cpl, &obs_gpp)?,
                    "ecosim_coupled_wet": score_amazon_site(&r_wet, &obs_gpp)?,
                    "published_longo2019_ed2": {
                        "annual_et_bias_mm_day": ed2_et_bias,
                        "dry_season_et_bias_mm_day": ed2_dry_et_bias,
                        "bottom_up_ra_g_c_m2_yr": obs_ra,
                        "bottom_up_ra_se_g_c_m2_yr": obs_ra_se,
                        "ed2_ra_g_c_m2_yr": ed2_ra,
                        "ed2_ra_se_g_c_m2_yr": ed2_ra_se,
                    },
                }),
            );
        }

        // Score PLUMBER empirical ladder (`1lin`, `2lin`, `3km27`; dev-trained and leave-one-site-out).
        let site_days = &daily_met_et
            .iter()
            .find(|(c, _, _)| c == &site.code)
            .ok_or("missing daily met/et pairs")?
            .2;
        let loso_train: Vec<DailyMetEt> = daily_met_et
            .iter()
            .filter(|(c, _, _)| c != &site.code)
            .flat_map(|(_, _, days)| days.iter().copied())
            .collect();
        let loso_ladder = PlumberEmpiricalLadder::fit(&loso_train);
        let mut e_dev_1lin = Errors::default();
        let mut e_loso_1lin = Errors::default();
        let mut e_dev_2lin = Errors::default();
        let mut e_loso_2lin = Errors::default();
        let mut e_dev_3km27 = Errors::default();
        let mut e_loso_3km27 = Errors::default();
        for &d in site_days {
            e_dev_1lin.add(dev_ladder.predict_1lin(d), d.et_mm);
            e_loso_1lin.add(loso_ladder.predict_1lin(d), d.et_mm);
            e_dev_2lin.add(dev_ladder.predict_2lin(d), d.et_mm);
            e_loso_2lin.add(loso_ladder.predict_2lin(d), d.et_mm);
            e_dev_3km27.add(dev_ladder.predict_3km27(d), d.et_mm);
            e_loso_3km27.add(loso_ladder.predict_3km27(d), d.et_mm);
        }
        let rmse_of = |e: Errors, label: &'static str| -> Result<f64> {
            e.metrics()?["rmse"].as_f64().ok_or_else(|| label.into())
        };
        let lin1_dev_rmse = rmse_of(e_dev_1lin, "1lin dev rmse")?;
        let lin1_loso_rmse = rmse_of(e_loso_1lin, "1lin loso rmse")?;
        let lin2_dev_rmse = rmse_of(e_dev_2lin, "2lin dev rmse")?;
        let lin2_loso_rmse = rmse_of(e_loso_2lin, "2lin loso rmse")?;
        let km27_dev_rmse = rmse_of(e_dev_3km27, "3km27 dev rmse")?;
        let km27_loso_rmse = rmse_of(e_loso_3km27, "3km27 loso rmse")?;

        let split = match site.role {
            Role::Development => "development_8",
            Role::HeldOut => "intermediate_6",
            Role::Final => "unseen_final_8",
        };
        rows.push(json!({
            "site": site.code,
            "igbp": site.igbp,
            "water_limited": site.water_limited,
            "split": split,
            "modis_lai": r_cpl["mean_modis_lai"],
            "supplied_et_rmse": r_sup["et_rmse_mm_day"],
            "coupled_et_rmse": r_cpl["et_rmse_mm_day"],
            "coupled_et_bias": r_cpl["et_bias_mm_day"],
            "coupled_unanchored_et_rmse": r_unanch["et_rmse_mm_day"],
            "coupled_unanchored_wet_et_rmse": r_unanch_wet["et_rmse_mm_day"],
            "coupled_wet_et_rmse": r_wet["et_rmse_mm_day"],
            "coupled_wet_et_bias": r_wet["et_bias_mm_day"],
            "days_scored": r_wet["days_scored"],
            "plumber_1lin_dev_et_rmse": lin1_dev_rmse,
            "plumber_1lin_loso_et_rmse": lin1_loso_rmse,
            "plumber_2lin_dev_et_rmse": lin2_dev_rmse,
            "plumber_2lin_loso_et_rmse": lin2_loso_rmse,
            "plumber_3km27_dev_et_rmse": km27_dev_rmse,
            "plumber_3km27_loso_et_rmse": km27_loso_rmse,
            "coupled_lai": r_cpl["mean_sim_lai"],
            "coupled_unanchored_lai": r_unanch["mean_sim_lai"],
            "season_match": r_cpl["season_direction_matches"],
            "unanchored_season_match": r_unanch["season_direction_matches"],
        }));
    }

    let summarize = |filter: Option<&str>| -> Value {
        let sub: Vec<&Value> = rows
            .iter()
            .filter(|r| filter.is_none_or(|f| r["split"] == json!(f)))
            .collect();
        let n = sub.len() as f64;
        let avg = |k: &str| sub.iter().map(|r| r[k].as_f64().unwrap()).sum::<f64>() / n;
        let lai_mae = |k: &str| {
            sub.iter()
                .map(|r| (r[k].as_f64().unwrap() - r["modis_lai"].as_f64().unwrap()).abs())
                .sum::<f64>()
                / n
        };
        let matches = sub
            .iter()
            .filter(|r| r["season_match"] == json!(true))
            .count();
        let unanch_matches = sub
            .iter()
            .filter(|r| r["unanchored_season_match"] == json!(true))
            .count();
        json!({
            "sites": sub.len(),
            "mean_et_rmse_mm_day": {
                "supplied_lai": avg("supplied_et_rmse"),
                "coupled": avg("coupled_et_rmse"),
                "coupled_unanchored": avg("coupled_unanchored_et_rmse"),
                "coupled_unanchored_wet": avg("coupled_unanchored_wet_et_rmse"),
                "coupled_wet": avg("coupled_wet_et_rmse"),
                "plumber_1lin_dev": avg("plumber_1lin_dev_et_rmse"),
                "plumber_1lin_loso": avg("plumber_1lin_loso_et_rmse"),
                "plumber_2lin_dev": avg("plumber_2lin_dev_et_rmse"),
                "plumber_2lin_loso": avg("plumber_2lin_loso_et_rmse"),
                "plumber_3km27_dev": avg("plumber_3km27_dev_et_rmse"),
                "plumber_3km27_loso": avg("plumber_3km27_loso_et_rmse"),
            },
            "coupled_lai_mae_vs_modis": lai_mae("coupled_lai"),
            "coupled_unanchored_lai_mae_vs_modis": lai_mae("coupled_unanchored_lai"),
            "season_direction_matches": matches,
            "unanchored_season_direction_matches": unanch_matches,
        })
    };

    Ok(json!({
        "plumber_1lin_dev_fit": {
            "intercept_mm_day": dev_ladder.beta_1lin[0],
            "slope_mm_day_per_w_m2": dev_ladder.beta_1lin[1],
            "training_days": dev_train.len(),
        },
        "plumber_2lin_dev_fit": {
            "intercept_mm_day": dev_ladder.beta_2lin[0],
            "slope_sw_mm_day_per_w_m2": dev_ladder.beta_2lin[1],
            "slope_air_c_mm_day_per_c": dev_ladder.beta_2lin[2],
            "training_days": dev_train.len(),
        },
        "summary_development_8": summarize(Some("development_8")),
        "summary_intermediate_6": summarize(Some("intermediate_6")),
        "summary_unseen_final_8": summarize(Some("unseen_final_8")),
        "summary_all_22": summarize(None),
        "ed2_amazon_comparison": ed2_sites,
        "sites": rows,
    }))
}

fn axis_c_dois_vizinhos() -> Result<Value> {
    let mut plan: Value = serde_json::from_slice(DV_PLAN)?;
    plan["years"] = json!(4);
    plan["references"] = json!([]);
    plan["blocks"] = json!([plan["blocks"][0]]);
    plan["designs"] = json!({"mixed": {"species": ["trema-micranthum"], "note": "Single Trema at 6 m2", "spacing_m": [18, 18]}});
    plan["stated"]["survival"][0]["probability"] = json!(1.0);
    plan["stated"]["survival"][0]["source"] = json!("Conditional on survival");
    let mut p = Planting::load(&serde_json::to_vec(&plan)?, DV_WEATHER)?;
    let width = 6.0_f64.sqrt();
    p.scenario["environment"]["grid"]["width_m"] = json!(width);
    for axis in ["east_m", "north_m"] {
        p.scenario["plants"][0][axis] = json!(width / 2.0);
    }

    let mut reg_tr = Vec::new();
    let mut reg_et = Vec::new();
    {
        let mut rdr = csv::Reader::from_reader(DV_WATER);
        let mut recs = rdr.records();
        for i in 0..42 {
            let start = p.first_day + Months::new(i);
            let count = (p.first_day + Months::new(i + 1) - start).num_days();
            let (mut tr, mut et) = (0.0, 0.0);
            for day in 0..count {
                let row = recs.next().ok_or("missing dois-water row")??;
                let d = NaiveDate::parse_from_str(&row[0], "%Y-%m-%d")?;
                if d != start + Days::new(day as u64) {
                    return Err("misaligned dois-water date".into());
                }
                tr += row[3].parse::<f64>()? / 2.45 / count as f64;
                et += row[4].parse::<f64>()? / count as f64;
            }
            reg_tr.push(tr);
            reg_et.push(et);
        }
    }

    const MM: f64 = 1000.0 / 6.0;
    let run_arm = |wood_scale: Option<f64>| -> Result<Value> {
        let mut scene = p.scenario.clone();
        if let Some(cw) = wood_scale {
            scene["allometric_growth"]["species"][0]["stem_wood_scale_mol_c"] = json!(cw);
        }
        let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
        let mut at = run.state().at.0;
        let wilt = DEFAULT_WILTING_CAPACITY_FRACTION;
        let depth = run.state().plants[0].rooting_depth_m.unwrap_or(2.0);
        let awc = crate::site_knowledge::texture_awc_m3_m3("clay")? * depth * 1000.0;
        let cap = awc / (1.0 - wilt);
        let mut tr_err = Errors::default();
        let mut et_err = Errors::default();
        let mut min_avail = 1.0_f64;
        let (mut m25_42_tr, mut m25_42_et) = (0.0, 0.0);
        let mut heights = Vec::new();
        for m in 1..=42 {
            let end = boundary(p.first_day, p.utc_offset_h, m)?;
            let days = ((end - at) / 86_400) as usize;
            let b0 = run.state().budget.clone();
            for _ in 0..days {
                at += 86_400;
                let s = run.seek(Tick(at))?;
                let water_mm = s.soil_m3.iter().sum::<f64>() * MM;
                min_avail = min_avail.min(((water_mm - wilt * cap) / awc).clamp(0.0, 1.0));
            }
            if m % 6 == 0 {
                heights.push(json!({"month": m, "height_m": run.state().plants[0].height_m}));
            }
            let b1 = &run.state().budget;
            let tr_d = (b1.transpiration_m3 - b0.transpiration_m3) * MM / days as f64;
            let ev_d = (b1.soil_evaporation_m3.unwrap_or(0.0)
                - b0.soil_evaporation_m3.unwrap_or(0.0))
                * MM
                / days as f64;
            let et_d = tr_d + ev_d;
            if m >= 25 {
                let idx = (m - 1) as usize;
                tr_err.add(tr_d, reg_tr[idx]);
                et_err.add(et_d, reg_et[idx]);
                m25_42_tr += tr_d / 18.0;
                m25_42_et += et_d / 18.0;
            }
        }
        let s = run.state();
        let p0 = &s.plants[0];
        let lai = p0.leaf_area_m2 / 6.0;
        Ok(json!({
            "closing_height_m": p0.height_m,
            "closing_leaf_area_m2": p0.leaf_area_m2,
            "closing_stand_lai": lai,
            "closing_understory_light_pct": (-0.5 * lai).exp() * 100.0,
            "heights_6m_steps": heights,
            "mean_m25_42_transpiration_mm_day": m25_42_tr,
            "mean_m25_42_et_mm_day": m25_42_et,
            "transpiration_rmse_vs_merra2_mm_day": tr_err.metrics()?["rmse"],
            "et_rmse_vs_merra2_mm_day": et_err.metrics()?["rmse"],
            "min_available_soil_water_frac": min_avail,
            "carbon_residual_mol_c": s.budget.carbon_residual_mol_c,
            "water_residual_m3": s.budget.water_residual_m3,
        }))
    };

    Ok(json!({
        "observed_month_42_height_m": 5.95,
        "arms": {
            "default": run_arm(None)?,
            "pioneer_wood": run_arm(Some(2.2 * (0.35 / 0.50)))?,
        },
    }))
}

pub(crate) fn report() -> Result<Value> {
    let a = axis_a_pue_ablation()?;
    let b = axis_b_all_plumber2()?;
    let c = axis_c_dois_vizinhos()?;
    let d = crate::experiments::shorea_spatial::eval_south_block()?;
    Ok(json!({
        "protocol": PROTOCOL,
        "axis_a_puechabon": a,
        "axis_b_plumber2_22": b,
        "axis_c_dois_vizinhos": c,
        "axis_d_shorea_south_368": d,
    }))
}
