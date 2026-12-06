//! Stage 5 multi-process physiology–growth coupling diagnostic (`physiology-coupling`).
use super::*;
use crate::planting::{Planting, boundary};
use chrono::{Datelike, Days, Months, NaiveDate};
use ecosim::living::{
    AllometricRule, DEFAULT_WILTING_CAPACITY_FRACTION, Form, SEASONAL_CANOPY_MODEL,
};

pub(crate) const PROTOCOL: &str = "physiology-coupling";

const PUE_CARBON_CSV: &str =
    include_str!("../../../../../../../../data/observations/plumber2/FR-Pue-2003-2007-carbon.csv");
const DV_PLAN: &[u8] =
    include_bytes!("../../../../../../../../data/restoration-planting/plan.json");
const DV_WEATHER: &[u8] =
    include_bytes!("../../../../../../../../data/restoration-planting/weather.json");
const DV_WATER: &[u8] = include_bytes!("../../../../../../../../data/observations/dois-water.csv");

pub(super) const PANEL_SITES: [&str; 8] = [
    "BR-Sa3", "GF-Guy", "FR-Pue", "IT-Noe", "AU-How", "US-Ton", "AU-ASM", "US-SRM",
];

pub(super) struct CarbonDay {
    pub(super) year: i32,
    pub(super) month: u32,
    pub(super) gpp_nt: f64,
    pub(super) gpp_dt: f64,
    pub(super) reco: f64,
}

pub(super) fn load_pue_carbon() -> Result<Vec<CarbonDay>> {
    let mut out = Vec::new();
    for row in csv::Reader::from_reader(PUE_CARBON_CSV.as_bytes()).records() {
        let r = row?;
        let d = NaiveDate::parse_from_str(&r[0], "%Y-%m-%d")?;
        if d.year() < 2004 || d.year() > 2007 {
            continue;
        }
        out.push(CarbonDay {
            year: d.year(),
            month: d.month(),
            gpp_nt: r[1].parse()?,
            gpp_dt: r[2].parse()?,
            reco: r[3].parse()?,
        });
    }
    if out.len() != 1461 {
        return Err("expected 1,461 Puéchabon carbon days for 2004–2007".into());
    }
    Ok(out)
}

pub(super) fn score_pue_daily(days: &[[f64; 2]], obs: &[CarbonDay]) -> Result<Value> {
    if days.len() != obs.len() {
        return Err("mismatched Puéchabon daily series length".into());
    }
    let mut month_nt = Errors::default();
    let mut month_dt = Errors::default();
    let (mut spring_nt, mut spring_dt, mut spring_n) = (0.0, 0.0, 0usize);
    let (mut summer_nt, mut summer_dt, mut summer_n) = (0.0, 0.0, 0usize);
    let (mut sum_gpp, mut sum_resp, mut sum_nt, mut sum_dt, mut sum_reco) =
        (0.0, 0.0, 0.0, 0.0, 0.0);

    let mut i = 0;
    while i < obs.len() {
        let (y, m) = (obs[i].year, obs[i].month);
        let (mut mg, mut mnt, mut mdt, mut mn) = (0.0, 0.0, 0.0, 0usize);
        while i < obs.len() && obs[i].year == y && obs[i].month == m {
            let [g, r] = days[i];
            let o = &obs[i];
            mg += g;
            mnt += o.gpp_nt;
            mdt += o.gpp_dt;
            mn += 1;
            sum_gpp += g;
            sum_resp += r;
            sum_nt += o.gpp_nt;
            sum_dt += o.gpp_dt;
            sum_reco += o.reco;
            if (4..=6).contains(&m) {
                spring_nt += g - o.gpp_nt;
                spring_dt += g - o.gpp_dt;
                spring_n += 1;
            }
            if m == 7 || m == 8 {
                summer_nt += g - o.gpp_nt;
                summer_dt += g - o.gpp_dt;
                summer_n += 1;
            }
            i += 1;
        }
        let d = mn as f64;
        month_nt.add(mg / d, mnt / d);
        month_dt.add(mg / d, mdt / d);
    }
    Ok(json!({
        "annual_gpp_g_c_m2": sum_gpp / 4.0,
        "annual_plant_resp_g_c_m2": sum_resp / 4.0,
        "tower_nt_g_c_m2": sum_nt / 4.0,
        "tower_dt_g_c_m2": sum_dt / 4.0,
        "tower_reco_g_c_m2": sum_reco / 4.0,
        "monthly_gpp_nt_rmse": month_nt.metrics()?["rmse"],
        "monthly_gpp_dt_rmse": month_dt.metrics()?["rmse"],
        "spring_apr_jun_nt_bias_g_c_m2_day": spring_nt / spring_n as f64,
        "spring_apr_jun_dt_bias_g_c_m2_day": spring_dt / spring_n as f64,
        "summer_jul_aug_nt_bias_g_c_m2_day": summer_nt / summer_n as f64,
        "summer_jul_aug_dt_bias_g_c_m2_day": summer_dt / summer_n as f64,
    }))
}

pub(super) struct PrescribedRun {
    pub(super) annual: Vec<Annual>,
    pub(super) daily: Vec<[f64; 2]>,
    pub(super) mean_lai: f64,
    pub(super) max_carbon_residual: f64,
    pub(super) max_water_residual: f64,
}

pub(super) fn simulate_prescribed_daily(
    scene: &Value,
    offset: i64,
    dry: bool,
    sched: &leaves::Schedule,
) -> Result<PrescribedRun> {
    const UNIT: f64 = 12.0 / (CELL_M * CELL_M);
    let mut daily = Vec::with_capacity(1461);
    let mut lai_sum = 0.0;
    let mut lai_days = 0usize;
    let mut max_c_res = 0.0_f64;
    let mut max_w_res = 0.0_f64;
    let annual = observe_years(scene, offset, dry, true, |run, year| {
        if year == 2003 {
            sched.check(run, year)?;
            return Ok(());
        }
        let days = ((year_start(year + 1) - year_start(year)) / 86_400) as usize;
        let mut prev_a = run.state().budget.assimilation_mol_c;
        let mut prev_r = run.state().budget.respiration_mol_c;
        for d in 1..=days {
            let s = run.seek(Tick(year_start(year) - offset + d as i64 * 86_400))?;
            let a = s.budget.assimilation_mol_c;
            let r = s.budget.respiration_mol_c;
            daily.push([(a - prev_a) * UNIT, (r - prev_r) * UNIT]);
            prev_a = a;
            prev_r = r;
            lai_sum += s.plants[0].leaf_area_m2 / (CELL_M * CELL_M);
            lai_days += 1;
            max_c_res = max_c_res.max(s.budget.carbon_residual_mol_c.abs());
            max_w_res = max_w_res.max(s.budget.water_residual_m3.abs());
        }
        Ok(())
    })?;
    Ok(PrescribedRun {
        annual,
        daily,
        mean_lai: lai_sum / lai_days as f64,
        max_carbon_residual: max_c_res,
        max_water_residual: max_w_res,
    })
}

fn axis_a_pue() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("FR-Pue missing")?;
    let obs = load_pue_carbon()?;
    let daily_csv = files(&site.code).ok_or("FR-Pue daily LAI missing")?.1;
    let offset = site.utc_offset_s;
    let monthly = leaves::Schedule::measured(daily_csv, offset)?;
    let mut oak_c = monthly.transform(true, true, offset);
    oak_c.lai.fill(1.89);
    let mut oak_d = oak_c.clone();
    oak_d.lai[12..].fill(1.55);

    let default_g0 = WaterEnergyPhysiology::default().medlyn_g0_mol_m2_s;
    let mut base_scenes = Vec::new();
    for dry in [false, true] {
        let mut s = scenario(&site, &forcing_hours(dry)?, PLOTS[0].1);
        configure(&mut s, true, LOW_G1);
        s["model"] = json!("living-garden");
        s.as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        s["organ_allocation"] = tower_allocation();
        base_scenes.push(s);
    }
    let default_cap = base_scenes[0]["leaf_response"]["gross_capacity_umol_co2_m2_s"]
        .as_f64()
        .ok_or("missing default leaf capacity")?;

    let mut arms = serde_json::Map::new();
    for (name, sc, sd) in [
        ("supplied_modis_lai", &monthly, &monthly),
        ("supplied_oak_lai", &oak_c, &oak_d),
    ] {
        leaves::install(&mut base_scenes[0], &site, sc, default_g0, default_cap);
        leaves::install(&mut base_scenes[1], &site, sd, default_g0, default_cap);
        let c_run = simulate_prescribed_daily(&base_scenes[0], offset, false, sc)?;
        let d_run = simulate_prescribed_daily(&base_scenes[1], offset, true, sd)?;
        let (red, scores) = paired_scores(&c_run.annual, &d_run.annual)?;
        let gpp = score_pue_daily(&c_run.daily, &obs)?;
        arms.insert(
            name.into(),
            json!({
                "mode": "prescribed_lai",
                "mean_lai": { "control": c_run.mean_lai, "dry": d_run.mean_lai, "reduction": c_run.mean_lai - d_run.mean_lai },
                "gpp": gpp,
                "transpiration_scores_mm": scores,
                "mean_drought_reduction_mm": red.iter().sum::<f64>() / 4.0,
                "wood_increment_g_c_m2_yr": Value::Null,
                "max_carbon_residual_mol_c": c_run.max_carbon_residual.max(d_run.max_carbon_residual),
                "max_water_residual_m3": c_run.max_water_residual.max(d_run.max_water_residual),
            }),
        );
    }

    let wood = (recovery::carbon::wood_g_m2(5933.0, 24.9)
        + recovery::carbon::wood_g_m2(6433.0, 29.8))
        / 2.0;
    let mut cc_scene = recovery::base(&site, false)?;
    let mut cd_scene = recovery::base(&site, true)?;
    for s in [&mut cc_scene, &mut cd_scene] {
        recovery::treatment(s, &site, true, Some(0.5));
        recovery::carbon_cost(s, recovery::OAK_AREA, true);
        recovery::carbon::set_stock(s, wood, true);
    }
    for (name, cap) in [("coupled_autonomous", 18.0), ("coupled_low_capacity", 12.0)] {
        for s in [&mut cc_scene, &mut cd_scene] {
            s["leaf_response"]["gross_capacity_umol_co2_m2_s"] = json!(cap);
        }
        let (ca, cc, clai) = recovery::replay(&cc_scene, offset, false)?;
        let (da, dc, dlai) = recovery::replay(&cd_scene, offset, true)?;
        let (red, scores) = paired_scores(&ca, &da)?;
        let cdaily: Vec<[f64; 2]> = cc
            .iter()
            .filter(|y| y.year >= 2004)
            .flat_map(|y| y.carbon.daily.iter().copied())
            .collect();
        let gpp = score_pue_daily(&cdaily, &obs)?;
        let c_sum = recovery::carbon::summary(&cc);
        let d_sum = recovery::carbon::summary(&dc);
        arms.insert(
            name.into(),
            json!({
                "mode": "coupled_autonomous",
                "gross_capacity_umol_co2_m2_s": cap,
                "mean_lai": { "control": clai, "dry": dlai, "reduction": clai - dlai },
                "gpp": gpp,
                "transpiration_scores_mm": scores,
                "mean_drought_reduction_mm": red.iter().sum::<f64>() / 4.0,
                "wood_increment_g_c_m2_yr": {
                    "control": c_sum["mean_wood_increment"],
                    "dry": d_sum["mean_wood_increment"],
                },
            }),
        );
    }

    Ok(json!({
        "observed_targets": {
            "gpp_nt_g_c_m2_yr": 1272.0,
            "gpp_dt_g_c_m2_yr": 1304.0,
            "reco_nt_g_c_m2_yr": 1023.0,
            "previous_year_monthly_gpp_rmse": [1.49, 1.47],
            "oak_lai_control_dry": [1.89, 1.55],
            "mean_sap_reduction_mm_yr": 88.5,
            "wood_increment_range_g_c_m2_yr": [14.0, 170.0],
        },
        "arms": arms,
    }))
}

pub(super) fn score_tower_run(
    scene: &Value,
    site: &Site,
    weather: &[Hour],
    daily_obs: &[TowerDay],
) -> Result<Value> {
    let mut run = Run::from_json(&serde_json::to_vec(scene)?)?;
    let score_start = year_start(site.year) - site.utc_offset_s;
    let score_end = year_start(site.year + 1) - site.utc_offset_s;
    let mut errs = Errors::default();
    let mut modis_lai_sum = 0.0;
    let mut sim_lai_sum = 0.0;
    let mut wet_modis = Vec::new();
    let mut dry_modis = Vec::new();
    let mut wet_sim = Vec::new();
    let mut dry_sim = Vec::new();
    let mut days_scored = 0usize;
    let mut max_c_res = 0.0_f64;
    let mut max_w_res = 0.0_f64;

    // Group scored days into wet half vs dry half of the year by measured rainfall.
    let mut day_rain: Vec<f64> = Vec::new();
    let scored_obs: Vec<&TowerDay> = daily_obs.iter().filter(|d| d.year == site.year).collect();
    for (idx, _) in scored_obs.iter().enumerate() {
        let day_t0 = score_start + idx as i64 * 86_400;
        let rain: f64 = weather
            .iter()
            .filter(|h| h.start >= day_t0 && h.start < day_t0 + 86_400)
            .map(|h| h.rain_mm)
            .sum();
        day_rain.push(rain);
    }
    // 90-day trailing rainfall classifies wet vs dry seasonal contrast without peeking at fluxes.
    run.seek(Tick(score_start))?;
    let mut prev_tr = run.state().budget.transpiration_m3;
    let mut prev_ev = run.state().budget.soil_evaporation_m3.unwrap_or(0.0);
    let mut prev_ce = run.state().budget.canopy_evaporation_m3();
    let start_a = run.state().budget.assimilation_mol_c;
    let start_r = run.state().budget.respiration_mol_c;
    let mut prev_a = start_a;
    let mut daily_sim_lai = Vec::with_capacity(scored_obs.len());
    let mut daily_gpp_g = Vec::with_capacity(scored_obs.len());
    let mut dry_et_bias_sum = 0.0_f64;
    let mut dry_et_n = 0usize;
    let dry_months: Option<(u32, u32)> = match site.code.as_str() {
        "GF-Guy" => Some((9, 10)),
        "BR-Sa3" => Some((8, 11)),
        _ => None,
    };
    const C_UNIT: f64 = 12.0 / (CELL_M * CELL_M);
    for (idx, obs) in scored_obs.iter().enumerate() {
        let t = score_start + (idx as i64 + 1) * 86_400;
        if t > score_end {
            break;
        }
        let s = run.seek(Tick(t))?;
        let tr = s.budget.transpiration_m3;
        let ev = s.budget.soil_evaporation_m3.unwrap_or(0.0);
        let ce = s.budget.canopy_evaporation_m3();
        let et_mm = ((tr - prev_tr) + (ev - prev_ev) + (ce - prev_ce)) * 1000.0 / (CELL_M * CELL_M);
        prev_tr = tr;
        prev_ev = ev;
        prev_ce = ce;
        let a = s.budget.assimilation_mol_c;
        daily_gpp_g.push((a - prev_a) * C_UNIT);
        prev_a = a;
        let sim_lai = s.plants[0].leaf_area_m2 / (CELL_M * CELL_M);
        daily_sim_lai.push(sim_lai);
        sim_lai_sum += sim_lai;
        modis_lai_sum += obs.lai;
        max_c_res = max_c_res.max(s.budget.carbon_residual_mol_c.abs());
        max_w_res = max_w_res.max(s.budget.water_residual_m3.abs());
        if let Some(m) = obs.measured_mm {
            errs.add(et_mm, m);
            days_scored += 1;
            if let Some((m0, m1)) = dry_months
                && obs.month >= m0
                && obs.month <= m1
            {
                dry_et_bias_sum += et_mm - m;
                dry_et_n += 1;
            }
        }
    }
    let annual_gpp_g_c_m2 = (run.state().budget.assimilation_mol_c - start_a) * C_UNIT;
    let annual_plant_resp_g_c_m2 = (run.state().budget.respiration_mol_c - start_r) * C_UNIT;
    let n = daily_sim_lai.len();
    let mut trailing = Vec::with_capacity(n);
    for i in 0..n {
        let start = i.saturating_sub(60);
        let sum: f64 = day_rain[start..=i].iter().sum();
        trailing.push(sum);
    }
    let mut sorted = trailing.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let med = sorted[n / 2];
    for i in 0..n {
        if trailing[i] >= med {
            wet_modis.push(scored_obs[i].lai);
            wet_sim.push(daily_sim_lai[i]);
        } else {
            dry_modis.push(scored_obs[i].lai);
            dry_sim.push(daily_sim_lai[i]);
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let m = errs.metrics()?;
    let modis_season_diff = mean(&wet_modis) - mean(&dry_modis);
    let sim_season_diff = mean(&wet_sim) - mean(&dry_sim);
    Ok(json!({
        "days_scored": days_scored,
        "et_rmse_mm_day": m["rmse"],
        "et_bias_mm_day": m["bias"],
        "dry_season_et_bias_mm_day": if dry_et_n > 0 { json!(dry_et_bias_sum / dry_et_n as f64) } else { Value::Null },
        "annual_gpp_g_c_m2": annual_gpp_g_c_m2,
        "annual_plant_resp_g_c_m2": annual_plant_resp_g_c_m2,
        "daily_gpp_g_c_m2": daily_gpp_g,
        "mean_modis_lai": modis_lai_sum / n as f64,
        "mean_sim_lai": sim_lai_sum / n as f64,
        "modis_wet_minus_dry_lai": modis_season_diff,
        "sim_wet_minus_dry_lai": sim_season_diff,
        "season_direction_matches": (modis_season_diff >= 0.0) == (sim_season_diff >= 0.0),
        "max_carbon_residual_mol_c": max_c_res,
        "max_water_residual_m3": max_w_res,
    }))
}

fn axis_b_plumber2_panel() -> Result<Value> {
    let all_sites = sites()?;
    let mut per_site = Vec::new();
    let (mut sum_sup, mut sum_fix, mut sum_cpl) = (0.0, 0.0, 0.0);
    let mut dir_matches = 0usize;

    for code in PANEL_SITES {
        let site = all_sites
            .iter()
            .find(|s| s.code == code)
            .ok_or_else(|| format!("missing site {code}"))?;
        let (h_csv, d_csv) = files(code).ok_or_else(|| format!("missing files for {code}"))?;
        let weather = hours(h_csv)?;
        let daily_obs = tower(d_csv)?;
        let scored_lai: Vec<f64> = daily_obs
            .iter()
            .filter(|d| d.year == site.year)
            .map(|d| d.lai)
            .collect();
        let mean_lai = scored_lai.iter().sum::<f64>() / scored_lai.len() as f64;
        let max_lai = daily_obs
            .iter()
            .map(|d| d.lai)
            .fold(mean_lai, f64::max)
            .max(0.2);

        // 1. Supplied daily/monthly MODIS LAI (via monthly schedule on living-garden).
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

        // 2. Fixed site-mean LAI (zero growth, zero seasonality).
        let s_fix = scenario(site, &weather, mean_lai);
        let r_fix = score_tower_run(&s_fix, site, &weather, &daily_obs)?;

        // 3. Coupled autonomous physiology + growth + drought shedding.
        let opening_lai = monthly_lai[0];
        let leaf_share = 0.14;
        let structural = opening_lai * CELL_M * CELL_M / LEAF_M2_PER_MOL_C / leaf_share;
        let mut s_cpl = scenario(site, &weather, opening_lai);
        s_cpl["model"] = json!("living-garden");
        s_cpl
            .as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        let mut alloc = tower_allocation();
        alloc["initial"] = json!({"leaf_fraction": leaf_share, "root_fraction": leaf_share * 0.8});
        alloc["construction_yield"] = json!(0.75);
        alloc["wood_maintenance_per_day"] = json!(0.00035);
        alloc["root_maintenance_per_day"] = json!(0.002);
        s_cpl["organ_allocation"] = alloc;
        s_cpl["plants"][0]["structural_mol_c"] = json!(structural);
        s_cpl["plants"][0]["reserve_mol_c"] = json!(0.125 * structural);
        let mut rule = AllometricRule::default_for_form(Form::Tree);
        rule.max_height_m = site.canopy_height_m.max(0.5);
        rule.max_leaf_area_m2 = max_lai * CELL_M * CELL_M;
        s_cpl["allometric_growth"] =
            json!({"model": ecosim::living::BIOMECHANICAL_GROWTH_MODEL, "forms": {"tree": rule}});
        let wilt = DEFAULT_WILTING_CAPACITY_FRACTION;
        let wet = |a: f64| wilt + (1.0 - wilt) * a;
        s_cpl["seasonal_canopy"] = json!({
            "model": SEASONAL_CANOPY_MODEL,
            "provenance": "Protocol physiology-coupling drought-deciduous rule (10% shed / 50% flush available water).",
            "rules": [{
                "plant_id": 1,
                "trigger": {
                    "kind": "drought_deciduous",
                    "shed_below_wetness": wet(0.1),
                    "flush_above_wetness": wet(0.5),
                },
                "shed_leaf_fraction": 0.25,
                "flush_reserve_fraction": 0.4,
            }]
        });
        let r_cpl = score_tower_run(&s_cpl, site, &weather, &daily_obs)?;

        sum_sup += r_sup["et_rmse_mm_day"].as_f64().unwrap();
        sum_fix += r_fix["et_rmse_mm_day"].as_f64().unwrap();
        sum_cpl += r_cpl["et_rmse_mm_day"].as_f64().unwrap();
        if r_cpl["season_direction_matches"] == json!(true) {
            dir_matches += 1;
        }
        per_site.push(json!({
            "site": code,
            "igbp": site.igbp,
            "water_limited": site.water_limited,
            "year": site.year,
            "supplied_daily_lai": r_sup,
            "fixed_mean_lai": r_fix,
            "coupled_growth_lai": r_cpl,
        }));
    }

    let n = PANEL_SITES.len() as f64;
    let (mean_sup, mean_fix, mean_cpl) = (sum_sup / n, sum_fix / n, sum_cpl / n);
    Ok(json!({
        "sites_count": PANEL_SITES.len(),
        "mean_et_rmse_mm_day": {
            "supplied_daily_lai": mean_sup,
            "fixed_mean_lai": mean_fix,
            "coupled_growth_lai": mean_cpl,
        },
        "coupled_season_direction_matches": dir_matches,
        "sites": per_site,
    }))
}

fn axis_c_dois_vizinhos() -> Result<Value> {
    let load_base = |with_stated_sizes: bool| -> Result<Planting> {
        let mut plan: Value = serde_json::from_slice(DV_PLAN)?;
        plan["years"] = json!(4);
        plan["references"] = json!([]);
        plan["blocks"] = json!([plan["blocks"][0]]);
        plan["designs"] = json!({"mixed": {"species": ["trema-micranthum"], "note": "Single Trema at 6 m2", "spacing_m": [18, 18]}});
        plan["stated"]["survival"][0]["probability"] = json!(1.0);
        plan["stated"]["survival"][0]["source"] = json!("Conditional on survival");
        if with_stated_sizes {
            // Field observations from data/sites/dois-vizinhos/height.csv & structure.csv.
            // Crown areas before month 24 scale proportionally with height^2 from month 24 (12.08 m2 at 3.91 m).
            // Month-42 leaf_area_m2 is capped to Trema's 65.0 m2 library ceiling (22.56 * 3 = 67.68 > 65.0).
            plan["stated"]["sizes"] = json!({
                "trema-micranthum": {
                    "source": "Dois Vizinhos Trema field means (height.csv & structure.csv; month-42 leaf capped at 65 m2 ceiling)",
                    "points": [
                        { "months_after_planting": 6,  "height_m": 1.53, "crown_area_m2": 1.85, "leaf_area_m2": 5.55 },
                        { "months_after_planting": 12, "height_m": 0.82, "crown_area_m2": 0.53, "leaf_area_m2": 1.59 },
                        { "months_after_planting": 18, "height_m": 3.08, "crown_area_m2": 7.50, "leaf_area_m2": 22.50 },
                        { "months_after_planting": 24, "height_m": 3.91, "crown_area_m2": 12.08, "leaf_area_m2": 36.24 },
                        { "months_after_planting": 30, "height_m": 4.65, "crown_area_m2": 17.61, "leaf_area_m2": 52.83 },
                        { "months_after_planting": 36, "height_m": 4.21, "crown_area_m2": 10.05, "leaf_area_m2": 30.15 },
                        { "months_after_planting": 42, "height_m": 5.95, "crown_area_m2": 22.56, "leaf_area_m2": 65.0 }
                    ]
                }
            });
        }
        let mut p = Planting::load(&serde_json::to_vec(&plan)?, DV_WEATHER)?;
        let width = 6.0_f64.sqrt();
        p.scenario["environment"]["grid"]["width_m"] = json!(width);
        for axis in ["east_m", "north_m"] {
            p.scenario["plants"][0][axis] = json!(width / 2.0);
        }
        Ok(p)
    };

    // Load regional MERRA-2 monthly targets for months 25..=42.
    let p0 = load_base(false)?;
    let mut reg_tr = Vec::new();
    let mut reg_et = Vec::new();
    {
        let mut rdr = csv::Reader::from_reader(DV_WATER);
        let mut recs = rdr.records();
        for i in 0..42 {
            let start = p0.first_day + Months::new(i);
            let count = (p0.first_day + Months::new(i + 1) - start).num_days();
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
    let run_dv = |p: &Planting, exponent: Option<f64>| -> Result<Value> {
        let mut scene = p.scenario.clone();
        if let Some(exp) = exponent {
            scene["allometric_growth"]["species"][0]["height_exponent"] = json!(exp);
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
        let mut max_w_res = 0.0_f64;
        let mut max_c_res = 0.0_f64;
        let (mut m25_42_tr, mut m25_42_et) = (0.0, 0.0);
        for m in 1..=42 {
            let end = boundary(p.first_day, p.utc_offset_h, m)?;
            let days = ((end - at) / 86_400) as usize;
            let b0 = run.state().budget.clone();
            for _ in 0..days {
                at += 86_400;
                let s = run.seek(Tick(at))?;
                let water_mm = s.soil_m3.iter().sum::<f64>() * MM;
                min_avail = min_avail.min(((water_mm - wilt * cap) / awc).clamp(0.0, 1.0));
                max_w_res = max_w_res.max(s.budget.water_residual_m3.abs() * MM);
                max_c_res = max_c_res.max(s.budget.carbon_residual_mol_c.abs());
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
        // Horizontal-canopy Beer-Lambert transmission at k = 0.5 (same extinction as restoration layout).
        let ground_light_pct = (-0.5 * lai).exp() * 100.0;
        Ok(json!({
            "closing_height_m": p0.height_m,
            "closing_leaf_area_m2": p0.leaf_area_m2,
            "closing_stand_lai": lai,
            "closing_understory_light_pct": ground_light_pct,
            "cumulative_assimilation_mol_c": s.budget.assimilation_mol_c,
            "mean_m25_42_transpiration_mm_day": m25_42_tr,
            "mean_m25_42_et_mm_day": m25_42_et,
            "transpiration_rmse_vs_merra2_mm_day": tr_err.metrics()?["rmse"],
            "et_rmse_vs_merra2_mm_day": et_err.metrics()?["rmse"],
            "min_available_soil_water_frac": min_avail,
            "max_water_residual_mm": max_w_res,
            "max_carbon_residual_mol_c": max_c_res,
            "closing_state_sha256": s.hash()?,
        }))
    };

    let p_stated = load_base(true)?;
    Ok(json!({
        "observed_month_42_height_m": 5.95,
        "observed_month_42_crown_m2": 22.56,
        "arms": {
            "coupled_default_exp_030": run_dv(&p0, Some(0.30))?,
            "coupled_candidate_exp_045": run_dv(&p0, Some(0.45))?,
            "supplied_observed_size": run_dv(&p_stated, None)?,
        },
    }))
}

pub(crate) fn report() -> Result<Value> {
    let a = axis_a_pue()?;
    let b = axis_b_plumber2_panel()?;
    let c = axis_c_dois_vizinhos()?;

    Ok(json!({
        "protocol": PROTOCOL,
        "epistemic_scope": "Diagnostic across previously seen sites (FR-Pue, 8 PLUMBER2 towers, Dois Vizinhos); checks multi-process coupling and compensating errors.",
        "axis_a_puechabon_joint": a,
        "axis_b_plumber2_panel": b,
        "axis_c_dois_vizinhos": c,
    }))
}
