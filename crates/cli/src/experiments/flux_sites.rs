//! Flux-tower evapotranspiration scored through the simulation engine (roadmap item A2).
//!
//! Each site becomes a living scenario: one soil column, a canopy that intercepts the
//! satellite-observed fraction of light, hourly reanalysis weather and rain. The engine
//! runs the scored year twice, the first pass as spin-up, and its own transpiration and
//! soil evaporation are compared with the tower's latent heat flux. No tower measurement
//! enters the run.
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    baselines::{
        ObservationBaseline, PRIESTLEY_TAYLOR_ALPHA, manabe_bucket_et_mm_day,
        priestley_taylor_mm_day,
    },
    living::{
        PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run, WaterEnergyPhysiology,
        available_energy_w_m2,
    },
    solar::Site as SolarSite,
    weather::Air,
};
use serde_json::{Value, json};

pub(crate) const PROTOCOL: &str = "flux-site-engine-et-reanalysis";

// One generic site description for every tower. Nothing below is fitted to a site.
/// Side of the single soil column (m). The result is independent of it.
const CELL_M: f64 = 10.;
/// Surface layer that soil evaporation draws on (FAO-56 evaporation layer, 0.10–0.15 m).
const SURFACE_M: f64 = 0.10;
/// Root zone below the surface layer (m).
const LOWER_M: f64 = 1.90;
/// Volumetric water held at field capacity, a loam (FAO-56 Table 19).
const FIELD_CAPACITY: f64 = 0.25;
/// Share of roots in the surface layer; the rest are in the lower layer (Jackson et al. 1996).
const SURFACE_ROOT_PARTS: u32 = 3;
const LOWER_ROOT_PARTS: u32 = 7;
/// NDVI of bare ground and of full cover for the linear light-interception estimate.
const NDVI_BARE: f64 = 0.12;
const NDVI_FULL: f64 = 0.88;
const LEAF_M2_PER_MOL_C: f64 = 0.6;
const LATENT_HEAT_J_KG: f64 = 2.45e6;
/// Manabe (1969) bucket capacity (mm).
const BUCKET_MM: f64 = 150.;
/// Half-width in days of the day-of-year window for the tower climatology.
const CLIMATOLOGY_WINDOW: i64 = 7;

macro_rules! site_files {
    ($($code:literal, $year:literal;)*) => {
        fn files(code: &str) -> Option<(&'static str, &'static str)> {
            match code {
                $($code => Some((
                    include_str!(concat!("../../../../data/observations/flux-sites/", $code, "-hourly-", $year, ".csv")),
                    include_str!(concat!("../../../../data/observations/flux-sites/", $code, "-daily.csv")),
                )),)*
                _ => None,
            }
        }
    };
}
site_files! {
    "AU-ASM", "2014"; "AU-Dry", "2014"; "US-SRM", "2014"; "US-Ton", "2014";
    "US-Whs", "2014"; "AU-How", "2014"; "ES-LJu", "2013"; "AU-DaS", "2014";
    "AU-Wom", "2014"; "GF-Guy", "2014";
}
const SITES: &str = include_str!("../../../../data/observations/flux-sites/sites.csv");

struct Site {
    code: String,
    held_out: bool,
    water_limited: bool,
    latitude: f64,
    longitude: f64,
    elevation_m: f64,
    canopy_height_m: f64,
    utc_offset_h: i64,
    year: i32,
}

struct Hour {
    start: i64,
    air_c: f64,
    humidity: f64,
    wind_m_s: f64,
    shortwave_w_m2: f64,
    rain_mm: f64,
}

fn sites() -> Result<Vec<Site>> {
    let mut out = Vec::new();
    for row in csv::Reader::from_reader(SITES.as_bytes()).records() {
        let r = row?;
        out.push(Site {
            code: r[0].to_owned(),
            held_out: match &r[1] {
                "development" => false,
                "held_out" => true,
                _ => return Err("site role".into()),
            },
            water_limited: match &r[2] {
                "water_limited" => true,
                "energy_limited" => false,
                _ => return Err("site regime".into()),
            },
            latitude: r[3].parse()?,
            longitude: r[4].parse()?,
            elevation_m: r[5].parse()?,
            canopy_height_m: r[6].parse()?,
            utc_offset_h: r[7].parse()?,
            year: r[8].parse()?,
        });
    }
    Ok(out)
}

fn hours(text: &str) -> Result<Vec<Hour>> {
    let mut out: Vec<Hour> = Vec::new();
    for row in csv::Reader::from_reader(text.as_bytes()).records() {
        let r = row?;
        let hour = Hour {
            start: r[0].parse()?,
            air_c: r[1].parse()?,
            humidity: (r[2].parse::<f64>()? / 100.).clamp(0.01, 1.),
            wind_m_s: r[3].parse()?,
            shortwave_w_m2: r[4].parse()?,
            rain_mm: r[5].parse()?,
        };
        if out.last().is_some_and(|p| hour.start != p.start + 3600) {
            return Err("hourly weather is not consecutive".into());
        }
        out.push(hour);
    }
    if out.is_empty() || !out.len().is_multiple_of(24) {
        return Err("hourly weather does not cover whole days".into());
    }
    Ok(out)
}

/// Tower rows as (year, day of year from zero, evapotranspiration in mm, NDVI).
fn tower(text: &str) -> Result<Vec<(i32, i64, f64, f64)>> {
    use chrono::{Datelike, NaiveDate};
    let mut out = Vec::new();
    for row in csv::Reader::from_reader(text.as_bytes()).records() {
        let r = row?;
        let date = NaiveDate::parse_from_str(&r[0], "%Y-%m-%d")?;
        let le: f64 = r[1].parse()?;
        out.push((
            date.year(),
            i64::from(date.ordinal0()),
            (le * 86400. / LATENT_HEAT_J_KG).max(0.),
            r[3].parse()?,
        ));
    }
    Ok(out)
}

fn scenario(site: &Site, weather: &[Hour], light_interception: f64) -> Value {
    let span = weather.len() as i64 * 3600;
    let mut forcing = Vec::with_capacity(2 * weather.len());
    for pass in [-span, 0] {
        for h in weather {
            let ppfd = h.shortwave_w_m2 * PPFD_UMOL_PER_J_SHORTWAVE;
            forcing.push(json!({
                "start": h.start + pass, "end": h.start + pass + 3600,
                "ppfd_timing": "held_horizontal",
                "total_horizontal_ppfd": ppfd, "diffuse_horizontal_ppfd": ppfd,
                "global_shortwave_w_m2": h.shortwave_w_m2,
                "air": {"dry_bulb_k": h.air_c + 273.15, "relative_humidity": h.humidity},
                "rain_m": h.rain_mm / 1000.,
                "wind_east_m_s": h.wind_m_s, "wind_north_m_s": 0.,
            }));
        }
    }
    // The engine's horizontal canopy intercepts 1 − exp(−LAI); invert it for the leaf area.
    let leaf_area = -(1. - light_interception).ln() * CELL_M * CELL_M;
    let physiology = WaterEnergyPhysiology {
        elevation_m: site.elevation_m,
        ..WaterEnergyPhysiology::default()
    };
    let demo: Value = serde_json::from_slice(ecosim::living::DEMO).expect("demo scenario");
    json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1, "model": "synthetic-garden-environment",
            "site": {"latitude_deg": site.latitude, "longitude_deg": site.longitude},
            "grid": {"columns": 1, "rows": 1, "width_m": CELL_M},
            "capacity_m": [FIELD_CAPACITY * SURFACE_M],
            "initial_water_m": [0.5 * FIELD_CAPACITY * SURFACE_M],
            "forcing": forcing,
        },
        "leaf_response": demo["leaf_response"],
        "leaf_m2_per_mol_structural_c": LEAF_M2_PER_MOL_C,
        "water_m3_per_mol_gross_c": demo["water_m3_per_mol_gross_c"],
        "growth_fraction": 0.,
        "canopy_model": "horizontal-canopy",
        "soil_profile": {"surface_thickness_m": SURFACE_M, "lower": [{
            "thickness_m": LOWER_M,
            "capacity_m": [FIELD_CAPACITY * LOWER_M],
            "initial_water_m": [0.5 * FIELD_CAPACITY * LOWER_M],
        }]},
        "plants": [{
            "id": 1, "form": "tree", "east_m": CELL_M / 2., "north_m": CELL_M / 2.,
            "height_m": site.canopy_height_m,
            "structural_mol_c": leaf_area / LEAF_M2_PER_MOL_C,
            "reserve_mol_c": 0.,
            "roots": [
                {"east_cells": 0, "north_cells": 0, "layer": 0, "parts": SURFACE_ROOT_PARTS},
                {"east_cells": 0, "north_cells": 0, "layer": 1, "parts": LOWER_ROOT_PARTS},
            ],
        }],
        "events": [],
        "water_energy_physiology": physiology,
    })
}

fn rmse(m: &Value) -> f64 {
    m["rmse"].as_f64().expect("scored metric")
}

fn score(site: &Site) -> Result<Value> {
    let (hourly, daily) = files(&site.code).ok_or("site files")?;
    let weather = hours(hourly)?;
    let tower = tower(daily)?;
    let days = weather.len() / 24;
    let observed: Vec<f64> = tower
        .iter()
        .filter(|t| t.0 == site.year)
        .map(|t| t.2)
        .collect();
    if observed.len() != days
        || weather[0].start != year_start(site.year) - site.utc_offset_h * 3600
    {
        return Err("tower days and hourly weather cover different periods".into());
    }
    let ndvi = tower
        .iter()
        .filter(|t| t.0 == site.year)
        .map(|t| t.3)
        .sum::<f64>()
        / days as f64;
    let light_interception = ((ndvi - NDVI_BARE) / (NDVI_FULL - NDVI_BARE)).clamp(0.01, 0.95);

    // Engine: spin-up pass, then the scored year, read at local-day boundaries.
    let input = serde_json::to_vec(&scenario(site, &weather, light_interception))?;
    let mut run = Run::from_json(&input)?;
    let area = CELL_M * CELL_M;
    let vapour = |run: &Run| {
        let b = &run.state().budget;
        (
            b.transpiration_m3 / area * 1000.,
            b.soil_evaporation_m3.unwrap_or(0.) / area * 1000.,
        )
    };
    let start = weather[0].start;
    run.seek(Tick(start))?;
    let opening = vapour(&run);
    let mut previous = opening;
    let mut engine = Vec::with_capacity(days);
    for day in 1..=days as i64 {
        run.seek(Tick(start + day * 86400))?;
        let now = vapour(&run);
        engine.push(now.0 + now.1 - previous.0 - previous.1);
        previous = now;
    }
    let budget = run.state().budget.clone();

    // Rivals that use the same weather and no tower data.
    let solar = SolarSite {
        latitude_deg: site.latitude,
        longitude_deg: site.longitude,
    };
    let mut demand = Vec::with_capacity(days);
    let mut rain = Vec::with_capacity(days);
    for day in weather.chunks(24) {
        let mut energy = 0.;
        for h in day {
            let air = Air {
                dry_bulb_k: h.air_c + 273.15,
                relative_humidity: h.humidity,
            };
            let sun = solar.sun(Tick(h.start + 1800))?;
            energy += available_energy_w_m2(0.23, site.elevation_m, h.shortwave_w_m2, air, sun.up)?;
        }
        let mean_c = day.iter().map(|h| h.air_c).sum::<f64>() / 24.;
        demand.push(priestley_taylor_mm_day(
            (energy / 24. * 0.0864).max(0.),
            mean_c,
            site.elevation_m,
            PRIESTLEY_TAYLOR_ALPHA,
        )?);
        rain.push(day.iter().map(|h| h.rain_mm).sum::<f64>());
    }
    let (_, spun_up) = manabe_bucket_et_mm_day(&demand, &rain, BUCKET_MM, 0.5)?;
    let (bucket, _) = manabe_bucket_et_mm_day(&demand, &rain, BUCKET_MM, spun_up)?;

    // Rivals that need the tower's own record.
    let complete_other_years: std::collections::BTreeSet<i32> = {
        let mut counts = std::collections::BTreeMap::new();
        for t in &tower {
            *counts.entry(t.0).or_insert(0) += 1;
        }
        counts
            .into_iter()
            .filter(|&(y, n)| y != site.year && n >= 365)
            .map(|(y, _)| y)
            .collect()
    };
    let climatology: Vec<f64> = (0..days as i64)
        .map(|day| {
            let (mut sum, mut n) = (0., 0u32);
            for t in tower.iter().filter(|t| complete_other_years.contains(&t.0)) {
                let gap = (t.1 - day).rem_euclid(365);
                if gap <= CLIMATOLOGY_WINDOW || gap >= 365 - CLIMATOLOGY_WINDOW {
                    sum += t.2;
                    n += 1;
                }
            }
            sum / f64::from(n)
        })
        .collect();
    let yesterday = ObservationBaseline::Persistence {
        opening: observed[0],
    }
    .forecast_one_step(&observed[1..])?;

    // Day one is left out so that "yesterday" is always a real earlier observation.
    let mut errors: [Errors; 5] = Default::default();
    let (mut total_observed, mut total_engine) = (0., 0.);
    for day in 1..days {
        let truth = observed[day];
        for (e, predicted) in errors.iter_mut().zip([
            engine[day],
            demand[day],
            bucket[day],
            climatology[day],
            yesterday[day - 1],
        ]) {
            e.add(predicted, truth);
        }
        total_observed += truth;
        total_engine += engine[day];
    }
    let [m_engine, m_pt, m_bucket, m_climatology, m_yesterday] =
        [0, 1, 2, 3, 4].map(|i| errors[i].metrics());
    let (m_engine, m_pt, m_bucket, m_climatology, m_yesterday) =
        (m_engine?, m_pt?, m_bucket?, m_climatology?, m_yesterday?);
    let reference_rival = rmse(&m_pt).min(rmse(&m_climatology));
    let annual_error_pct = (total_engine - total_observed) / total_observed * 100.;
    Ok(json!({
        "site": site.code,
        "role": if site.held_out { "held_out" } else { "development" },
        "regime": if site.water_limited { "water_limited" } else { "energy_limited" },
        "year": site.year,
        "scored_days": days - 1,
        "light_interception": light_interception,
        "climatology_years": complete_other_years.len(),
        "annual_observed_mm": total_observed,
        "annual_engine_mm": total_engine,
        "annual_error_pct": annual_error_pct,
        "engine_transpiration_mm": previous.0 - opening.0,
        "engine_soil_evaporation_mm": previous.1 - opening.1,
        "annual_rain_mm": rain.iter().sum::<f64>(),
        "rmse_reduction_vs_reference_rival_pct": (reference_rival - rmse(&m_engine)) / reference_rival * 100.,
        "water_residual_m3": budget.water_residual_m3,
        "days": {"observed_mm": observed, "engine_mm": engine, "bucket_mm": bucket,
            "climatology_mm": climatology, "rain_mm": rain, "priestley_taylor_mm": demand},
        "hourly_sha256": ecosim::checksum(hourly.as_bytes()),
        "tower_sha256": ecosim::checksum(daily.as_bytes()),
        "comparison": {
            "target": format!("{} daily evapotranspiration", site.code),
            "units": "mm/day",
            "support": format!(
                "{} flux tower, {}, engine run on NASA POWER hourly weather",
                if site.held_out { "held-out" } else { "development" },
                site.year
            ),
            "model": m_engine,
            "baselines": {
                "priestley_taylor": m_pt,
                "manabe_bucket": m_bucket,
                "tower_climatology": m_climatology,
                "tower_yesterday": m_yesterday,
            },
        },
    }))
}

fn year_start(year: i32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(year, 1, 1)
        .expect("calendar year")
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp()
}

/// Score the development sites, and the held-out sites when `held_out` is set.
pub(crate) fn report(held_out: bool) -> Result<Value> {
    let mut rows = Vec::new();
    for site in sites()?.iter().filter(|s| held_out || !s.held_out) {
        rows.push(score(site)?);
    }
    Ok(json!({
        "protocol": PROTOCOL,
        "physiology": PHYSIOLOGY_MODEL,
        "tower_source": "https://doi.org/10.5281/zenodo.13853409 (CC-BY-4.0)",
        "weather_source": "NASA POWER hourly (MERRA-2, CERES SYN1deg)",
        "site_description": {
            "surface_layer_m": SURFACE_M, "lower_layer_m": LOWER_M,
            "field_capacity_m3_m3": FIELD_CAPACITY,
            "root_parts_surface_lower": [SURFACE_ROOT_PARTS, LOWER_ROOT_PARTS],
            "ndvi_bare_full": [NDVI_BARE, NDVI_FULL],
        },
        "sites": rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_sites_run_through_the_engine_and_close_their_water_balance() -> Result<()> {
        let report = report(false)?;
        assert_eq!(report["protocol"], PROTOCOL);
        let rows = report["sites"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            assert_eq!(row["role"], "development");
            assert_eq!(row["scored_days"], 364);
            assert!(row["water_residual_m3"].as_f64().unwrap().abs() < 1e-9);
            // The engine cannot evaporate more than the rain it was given.
            let rain = row["annual_rain_mm"].as_f64().unwrap();
            assert!(row["annual_engine_mm"].as_f64().unwrap() <= rain + 1.);
            assert!(row["engine_soil_evaporation_mm"].as_f64().unwrap() > 0.);
            assert!(row["engine_transpiration_mm"].as_f64().unwrap() > 0.);
        }
        Ok(())
    }

    #[test]
    fn the_bucket_rival_never_loses_more_water_than_it_holds() -> Result<()> {
        let (et, left) = manabe_bucket_et_mm_day(&[5., 5., 5.], &[0., 10., 0.], 100., 0.02)?;
        assert_eq!(et[0], 5. * (2. / 75.));
        assert!(et[1] > et[0] && et[2] < et[1]);
        assert!((left * 100. - (2. + 10. - et.iter().sum::<f64>())).abs() < 1e-12);
        assert!(manabe_bucket_et_mm_day(&[1.], &[], 100., 0.5).is_err());
        Ok(())
    }
}
