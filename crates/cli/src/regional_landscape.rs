//! Build a runnable regional forest landscape scenario opened directly from real USFS FIA
//! inventory plots (`data/sites/fia-stands/`), fitted with the B8 regional fertility rating
//! on `cohort-landscape-clock` (`binomial_mortality: true`), ready for `nature landscape-replicates`
//! and GeoJSON point exports at the public fuzzed coordinates.
use crate::experiments::fia_succession::{
    DailyWeather, guild_index, load_weather_by_year, nj_guild_species,
};
use ecosim::living::{
    COHORT_PRODUCTION_MODEL, LANDSCAPE_FIRE_MODEL, LANDSCAPE_HARVEST_MODEL, LANDSCAPE_WIND_MODEL,
    PPFD_UMOL_PER_J_SHORTWAVE, Run, SECONDS_PER_YEAR,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const PLOTS_CSV: &str = include_str!("../../../data/sites/fia-stands/plots.csv");
const COHORTS_CSV: &str = include_str!("../../../data/sites/fia-stands/cohorts.csv");
const MOL_C_PER_MG: f64 = 1.0e6 / 12.011;
const SITE_QUALITY_EXPONENT: f64 = 0.3;

struct RegionSpec {
    code: &'static str,
    name: &'static str,
    latitude_deg: f64,
    longitude_deg: f64,
    /// Representative UTM zone and corner for georeferenced example exports.
    utm_epsg: u32,
    weather_csv: &'static str,
    /// Illustrative per-hectare wildfire ignition rate when `--with-disturbances` is requested
    /// (not fitted to observed burned area).
    illustrative_fire_rate_per_ha: f64,
}

const REGIONS: [RegionSpec; 3] = [
    RegionSpec {
        code: "VT",
        name: "Vermont northern hardwoods",
        latitude_deg: 44.14,
        longitude_deg: -72.60,
        utm_epsg: 32618,
        weather_csv: include_str!("../../../data/sites/fia-trees/nasa-power-vt.csv"),
        illustrative_fire_rate_per_ha: 0.0005,
    },
    RegionSpec {
        code: "WV",
        name: "West Virginia Appalachian hardwoods",
        latitude_deg: 38.64,
        longitude_deg: -80.17,
        utm_epsg: 32617,
        weather_csv: include_str!("../../../data/sites/fia-trees/nasa-power-wv.csv"),
        illustrative_fire_rate_per_ha: 0.0010,
    },
    RegionSpec {
        code: "SC",
        name: "South Carolina pine-hardwood",
        latitude_deg: 34.03,
        longitude_deg: -81.06,
        utm_epsg: 32617,
        weather_csv: include_str!("../../../data/sites/fia-trees/nasa-power-sc.csv"),
        illustrative_fire_rate_per_ha: 0.0025,
    },
];

pub(crate) struct RegionalOptions {
    pub(crate) region: String,
    pub(crate) years: u32,
    pub(crate) seed: u64,
    pub(crate) with_disturbances: bool,
}

#[derive(Clone, Copy)]
struct RegionalCohort {
    guild: usize,
    stems_ha: f64,
    agb_mg: f64,
    bg_mg: f64,
    fol_mg: f64,
}

struct PlotCell {
    location: Value,
    held_out: bool,
    stand_age: u16,
    agb_c_1: f64,
    cohorts: Vec<RegionalCohort>,
}

fn sine_seconds(doy: u32, latitude_deg: f64) -> (f64, f64) {
    let phi = latitude_deg.to_radians();
    let dec = 0.409 * (2.0 * std::f64::consts::PI * f64::from(doy) / 365.0 - 1.39).sin();
    let sunset = (-phi.tan() * dec.tan()).clamp(-1.0, 1.0).acos();
    let daylight = (2.0 * sunset * 86_400.0) / (2.0 * std::f64::consts::PI);
    let integral = (86_400.0 / std::f64::consts::PI)
        * (sunset * phi.sin() * dec.sin() + phi.cos() * dec.cos() * sunset.sin());
    (daylight, integral)
}

fn build_cycled_monthly_forcing(
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    start_year: i32,
    years: u32,
    latitude_deg: f64,
) -> Result<Vec<Value>> {
    let origin = chrono::NaiveDate::from_ymd_opt(start_year, 1, 1)
        .ok_or("invalid start year")?
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp();
    let avail_years: Vec<i32> = weather.keys().copied().collect();
    if avail_years.is_empty() {
        return Err("empty weather table".into());
    }

    let mut forcing = Vec::with_capacity(years as usize * 12);
    for y_off in 0..i64::from(years) {
        let cal_year = avail_years[(y_off as usize) % avail_years.len()];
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
                    let (daylight, integral) = sine_seconds(d.doy, latitude_deg);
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
        }
    }
    Ok(forcing)
}

pub(crate) fn build_scenario_bytes(opts: &RegionalOptions) -> Result<Vec<u8>> {
    if opts.years == 0 || opts.years > 300 {
        return Err("years must be in 1..=300".into());
    }
    let code = opts.region.to_ascii_uppercase();
    let spec = REGIONS
        .iter()
        .find(|r| r.code == code)
        .ok_or_else(|| format!("unknown region '{}'; expected VT, WV, or SC", opts.region))?;

    let fit = ecosim::claim::region(&format!("US-{code}"))?.ok_or("missing regional fit")?;
    let mut open_cohorts: BTreeMap<String, Vec<RegionalCohort>> = BTreeMap::new();
    for row in csv::Reader::from_reader(COHORTS_CSV.as_bytes()).records() {
        let r = row?;
        if &r[0] != spec.code || &r[2] != "1" {
            continue;
        }
        open_cohorts
            .entry(r[1].to_owned())
            .or_default()
            .push(RegionalCohort {
                guild: guild_index(&r[3])?,
                stems_ha: r[4].parse()?,
                agb_mg: r[5].parse()?,
                bg_mg: r[6].parse()?,
                fol_mg: r[7].parse()?,
            });
    }

    let mut plots = Vec::new();
    for row in csv::Reader::from_reader(PLOTS_CSV.as_bytes()).records() {
        let r = row?;
        if &r[0] != spec.code {
            continue;
        }
        let Some(cohorts) = open_cohorts.remove(&r[1]) else {
            continue;
        };
        let stand_age = r[10].parse::<f64>().unwrap_or(50.0).clamp(5.0, 250.0) as u16;
        let agb_c_1: f64 = r[14].parse()?;
        plots.push(PlotCell {
            location:json!({"plot_id":r[1].to_owned(),"latitude_deg":r[4].parse::<f64>()?,"longitude_deg":r[5].parse::<f64>()?}),
            held_out: &r[2] == "held_out",
            stand_age,
            agb_c_1,
            cohorts,
        });
    }
    if plots.is_empty() {
        return Err(format!("no plots loaded for region {}", spec.code).into());
    }

    // One slot per plot, including the final incomplete row of the old mosaic.
    // No process may treat the slot order as geographic adjacency.
    let n_cells = plots.len();
    let selected = &plots;
    let cols = n_cells;
    let rows = 1;

    // Development-split mean biomass-per-age rate used by B8 site-quality scaling.
    let dev_rates: Vec<f64> = plots
        .iter()
        .filter(|p| !p.held_out)
        .map(|p| p.agb_c_1 / f64::from(p.stand_age))
        .collect();
    let dev_mean_rate = dev_rates.iter().sum::<f64>() / dev_rates.len().max(1) as f64;

    // Bin per-cell fertility into 16 soil classes spanning the region's observed site quality.
    let raw_fert: Vec<f64> = selected
        .iter()
        .map(|p| {
            let ratio = ((p.agb_c_1 / f64::from(p.stand_age)) / dev_mean_rate).clamp(0.1, 10.0);
            (fit.fertility * ratio.powf(SITE_QUALITY_EXPONENT)).clamp(0.15, 2.5)
        })
        .collect();
    let f_min = raw_fert.iter().copied().fold(f64::INFINITY, f64::min);
    let f_max = raw_fert.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let n_bins = 16usize;
    let soil_classes: Vec<Value> = (0..n_bins)
        .map(|b| {
            let frac = (b as f64 + 0.5) / n_bins as f64;
            let fert = f_min + frac * (f_max - f_min).max(1e-6);
            json!({
                "name": format!("{}-site-class-{}", spec.code.to_ascii_lowercase(), b + 1),
                "provenance": format!(
                    "B8 regional fertility ({:.3}) scaled by plot biomass/age^0.3 across {} FIA plots (EPSG:{}).",
                    fit.fertility, n_cells, spec.utm_epsg
                ),
                "capacity_m": 0.22,
                "initial_water_m": 0.16,
                "fertility": (fert * 10_000.0).round() / 10_000.0,
            })
        })
        .collect();

    let cell_soil_class: Vec<u16> = raw_fert
        .iter()
        .map(|&f| {
            let span = (f_max - f_min).max(1e-6);
            (((f - f_min) / span) * n_bins as f64)
                .floor()
                .clamp(0.0, (n_bins - 1) as f64) as u16
        })
        .collect();

    let mut init_cohorts = Vec::new();
    for (cell_idx, plot) in selected.iter().enumerate() {
        for c in &plot.cohorts {
            let leaf_mol = (c.fol_mg * MOL_C_PER_MG).max(1.0);
            let wood_mol = (c.agb_mg - c.fol_mg).max(0.05) * MOL_C_PER_MG;
            let root_mol = (c.bg_mg * MOL_C_PER_MG).max(1.0);
            let reserve_mol = 0.08 * (wood_mol + root_mol);
            init_cohorts.push(json!({
                "cell": cell_idx as u32,
                "species": c.guild as u16,
                "age_years": plot.stand_age,
                "stems": c.stems_ha.round().max(1.0) as u32,
                "leaf_mol_c": leaf_mol,
                "wood_mol_c": wood_mol,
                "root_mol_c": root_mol,
                "reserve_mol_c": reserve_mol,
            }));
        }
    }

    // FIA coordinates are fuzzed. Assume no exchange between sampled plots.
    let mut species = nj_guild_species();
    if let Some(arr) = species.as_array_mut() {
        for sp in arr {
            sp["dispersal_radius_cells"] = json!(0);
        }
    }

    let weather = load_weather_by_year(spec.weather_csv)?;
    let forcing = build_cycled_monthly_forcing(&weather, 2025, opts.years, spec.latitude_deg)?;

    let mut scenario = json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_YEAR / 12,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": spec.latitude_deg, "longitude_deg": spec.longitude_deg },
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
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "cohort_landscape": {
            "model": COHORT_PRODUCTION_MODEL,
            "inventory_plots":plots.iter().map(|p|&p.location).collect::<Vec<_>>(),
            "provenance": format!(
                "Independent samples at public fuzzed FIA coordinates (degrees), no spatial exchange. Opened from {} real USFS FIA plots in {} ({}) with B8 fitted fertility ({:.3}) and NASA POWER monthly weather.",
                n_cells, spec.name, spec.code, fit.fertility
            ),
            "grid": { "columns": cols, "rows": rows, "width_m": 100.0 },
            "step_seconds": SECONDS_PER_YEAR,
            "seed": opts.seed,
            "litter_decay_per_year": 0.45,
            "dead_wood_decay_per_year": 0.08,
            "soil_classes": soil_classes,
            "species": species,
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

    if opts.with_disturbances {
        let map = scenario.as_object_mut().expect("scenario object");
        map.insert(
            "landscape_fire".to_owned(),
            json!({
                "model": LANDSCAPE_FIRE_MODEL,
                "provenance": format!(
                    "Illustrative per-hectare fire regime for {} (not fitted to burn-area records).",
                    spec.name
                ),
                "step_seconds": SECONDS_PER_YEAR,
                "seed": opts.seed,
                "annual_ignition_rate_per_ha": spec.illustrative_fire_rate_per_ha,
                "mean_fire_cells": 1,
                "max_fire_cells": 1,
                "base_spread_probability": 0.50,
                "litter_combustion_fraction": 0.70,
                "dead_wood_combustion_fraction": 0.25,
                "foliage_combustion_fraction": 0.60,
                "species_fire_tolerance": [0.88, 0.35, 0.62, 0.28, 0.25, 0.20],
            }),
        );
        map.insert(
            "landscape_wind".to_owned(),
            json!({
                "model": LANDSCAPE_WIND_MODEL,
                "provenance": format!(
                    "Illustrative per-hectare windthrow regime for {} (not fitted to blowdown records).",
                    spec.name
                ),
                "step_seconds": SECONDS_PER_YEAR,
                "seed": opts.seed,
                "annual_event_rate_per_ha": 0.0010,
                "mean_event_cells": 1,
                "max_event_cells": 1,
                "min_severity": 1,
                "max_severity": 3,
                "species_wind_tolerance": [0.65, 0.40, 0.75, 0.50, 0.45, 0.55],
            }),
        );
        map.insert(
            "landscape_harvest".to_owned(),
            json!({
                "model": LANDSCAPE_HARVEST_MODEL,
                "provenance": format!(
                    "Illustrative regional partial-harvest prescription for {} with independent plots and 15-yr re-entry.",
                    spec.name
                ),
                "step_seconds": SECONDS_PER_YEAR,
                "seed": opts.seed,
                "stand_map": {
                    "kind": "blocks",
                    "stand_width_cells": 1,
                    "stand_height_cells": 1,
                },
                "prescriptions": [{
                    "name": "regional-partial-cut",
                    "management_area": 0,
                    "ranking": "oldest_first",
                    "target_area_fraction_per_step": 0.04,
                    "min_stand_age_years": 40,
                    "min_reentry_years": 15,
                    "adjacency_green_up_years": 0,
                    "min_cohort_age_years": 15,
                    "species_removal_fraction": [0.35, 0.35, 0.35, 0.35, 0.35, 0.35],
                    "wood_export_fraction": 0.75,
                }],
            }),
        );
    }

    let bytes = serde_json::to_vec_pretty(&scenario)?;
    Run::from_json(&bytes)?;
    Ok(bytes)
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let mut region = "SC".to_owned();
    let mut years = 50u32;
    let mut seed = 1u64;
    let mut with_disturbances = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--region" => {
                i += 1;
                region = args
                    .get(i)
                    .ok_or("--region requires VT, WV, or SC")?
                    .clone();
            }
            "--years" => {
                i += 1;
                years = args.get(i).ok_or("--years requires an integer")?.parse()?;
            }
            "--seed" => {
                i += 1;
                seed = args.get(i).ok_or("--seed requires an integer")?.parse()?;
            }
            "--with-disturbances" => {
                with_disturbances = true;
            }
            other => {
                return Err(format!(
                    "unknown option '{other}'; usage: nature regional-landscape [--region VT|WV|SC] [--years N] [--seed S] [--with-disturbances]"
                )
                .into());
            }
        }
        i += 1;
    }
    let bytes = build_scenario_bytes(&RegionalOptions {
        region,
        years,
        seed,
        with_disturbances,
    })?;
    std::io::stdout().lock().write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_landscape_opens_from_real_fia_plots_runs_and_conserves() -> Result<()> {
        let bytes = build_scenario_bytes(&RegionalOptions {
            region: "VT".to_owned(),
            years: 5,
            seed: 1,
            with_disturbances: true,
        })?;
        let mut run = Run::from_json(&bytes)?;
        let end = run.garden().end_exclusive();
        let state = run.seek(end)?;
        let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
        let w_scale = 1.0 + state.total_soil_water_m3().abs() + state.budget.rain_m3.abs();
        assert!(state.budget.carbon_residual_mol_c.abs() / c_scale < 1e-12);
        assert!(state.budget.water_residual_m3.abs() / w_scale < 1e-12);
        let l = state.cohort_landscape.as_ref().unwrap();
        assert_eq!(l.grid.cells()?, 293);
        assert!(l.total_stems > 0);
        let harvest = &state.process_states[LANDSCAPE_HARVEST_MODEL];
        assert!(
            harvest["cumulative_harvested_cells"].as_u64().unwrap() > 0,
            "regional harvest prescription should enter at least one stand"
        );
        Ok(())
    }
}
