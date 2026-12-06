//! Flux-tower evapotranspiration on tower-measured weather (roadmap item A2, third test).
//!
//! The second test (`flux_sites`) ran the engine on reanalysis weather and found that the
//! rain error dominated. Here every site is forced by weather and rain measured at the
//! tower itself (PLUMBER2 v1.0). Each site is a living scenario run through `Run`: the year
//! before the scored year sets the soil water, and the engine's transpiration and soil
//! evaporation in the scored year are compared with the tower's latent heat flux. No flux
//! measurement enters a run.
pub(crate) mod temperature;
pub(crate) mod wet;
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    baselines::{
        LinearTransfer, PRIESTLEY_TAYLOR_ALPHA, manabe_bucket_et_mm_day, priestley_taylor_mm_day,
    },
    living::{
        PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run, WaterEnergyPhysiology,
        available_energy_w_m2,
    },
    solar::Site as SolarSite,
    weather::Air,
};
use serde_json::{Value, json};

pub(crate) const PROTOCOL: &str = "flux-site-engine-et-tower";
pub(crate) const FINAL_PROTOCOL: &str = "flux-site-engine-et";

// One generic site description for every tower. Nothing below is fitted to a site.
/// Side of the single soil column (m). The result is independent of it.
const CELL_M: f64 = 10.;
/// Surface layer that soil evaporation draws on (FAO-56 evaporation layer, 0.10–0.15 m).
const SURFACE_M: f64 = 0.10;
/// Root zone below the surface layer (m). Chosen on the development sites: 1.9 m left the
/// savanna sites dry by mid dry season and 3.9 m and 5.9 m overshot their annual totals.
const LOWER_M: f64 = 2.90;
/// Volumetric water held at field capacity, a loam (FAO-56 Table 19).
const FIELD_CAPACITY: f64 = 0.25;
/// Share of roots in the surface layer; the rest are in the lower layer (Jackson et al. 1996).
const SURFACE_ROOT_PARTS: u32 = 3;
const LOWER_ROOT_PARTS: u32 = 7;
const LEAF_M2_PER_MOL_C: f64 = 0.6;
const LATENT_HEAT_J_KG: f64 = 2.45e6;
/// Manabe (1969) bucket capacity (mm).
const BUCKET_MM: f64 = 150.;
/// Half-width in days of the day-of-year window for the tower climatology.
const CLIMATOLOGY_WINDOW: i64 = 7;
/// Fewest scored days with a complete flux record for a site-year to count.
const MIN_SCORED_DAYS: usize = 300;

macro_rules! site_files {
    ($($code:literal;)*) => {
        fn files(code: &str) -> Option<(&'static str, &'static str)> {
            match code {
                $($code => Some((
                    include_str!(concat!("../../../../data/observations/plumber2/", $code, "-hourly.csv")),
                    include_str!(concat!("../../../../data/observations/plumber2/", $code, "-daily.csv")),
                )),)*
                _ => None,
            }
        }
    };
}
site_files! {
    "AU-ASM"; "AU-Dry"; "US-SRM"; "US-Ton"; "US-Whs"; "AU-How"; "AU-DaS"; "GF-Guy";
    "US-Wkg"; "AU-Stp"; "AU-Cpr"; "FR-Pue"; "AU-Rob"; "BR-Sa3";
    "AU-Gin"; "AU-GWW"; "AU-TTE"; "US-SRG"; "US-Var"; "IT-Noe"; "AU-Ctr"; "AU-Cow";
}
const SITES: &str = include_str!("../../../../data/observations/plumber2/sites.csv");

/// Development sites shaped both protocols. Held-out sites were scored once under protocol 2
/// and are development sites of the final protocol. Final sites are scored once under it.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Development,
    HeldOut,
    Final,
}

struct Site {
    code: String,
    role: Role,
    water_limited: bool,
    igbp: String,
    latitude: f64,
    longitude: f64,
    elevation_m: f64,
    canopy_height_m: f64,
    wind_height_m: f64,
    utc_offset_s: i64,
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

/// One tower day: evapotranspiration from the measured latent heat flux, the same after the
/// archive's energy-balance correction, and the satellite leaf area index.
#[derive(Clone)]
struct TowerDay {
    year: i32,
    month: u32,
    day_of_year: i64,
    measured_mm: Option<f64>,
    corrected_mm: Option<f64>,
    lai: f64,
}

fn sites() -> Result<Vec<Site>> {
    let mut out = Vec::new();
    for row in csv::Reader::from_reader(SITES.as_bytes()).records() {
        let r = row?;
        out.push(Site {
            code: r[0].to_owned(),
            role: match &r[1] {
                "development" => Role::Development,
                "held_out" => Role::HeldOut,
                "final" => Role::Final,
                _ => return Err("site role".into()),
            },
            water_limited: match &r[2] {
                "water_limited" => true,
                "energy_limited" => false,
                _ => return Err("site regime".into()),
            },
            igbp: r[3].to_owned(),
            latitude: r[4].parse()?,
            longitude: r[5].parse()?,
            elevation_m: r[6].parse()?,
            canopy_height_m: r[7].parse()?,
            wind_height_m: r[8].parse()?,
            utc_offset_s: (r[9].parse::<f64>()? * 3600.).round() as i64,
            year: r[10].parse()?,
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

fn tower(text: &str) -> Result<Vec<TowerDay>> {
    use chrono::{Datelike, NaiveDate};
    let mm = |field: &str| -> Result<Option<f64>> {
        if field.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            (field.parse::<f64>()? * 86400. / LATENT_HEAT_J_KG).max(0.),
        ))
    };
    let mut out = Vec::new();
    for row in csv::Reader::from_reader(text.as_bytes()).records() {
        let r = row?;
        let date = NaiveDate::parse_from_str(&r[0], "%Y-%m-%d")?;
        out.push(TowerDay {
            year: date.year(),
            month: date.month(),
            day_of_year: i64::from(date.ordinal0()),
            measured_mm: mm(&r[1])?,
            corrected_mm: mm(&r[2])?,
            lai: r[4].parse()?,
        });
    }
    Ok(out)
}

/// Wind 2 m above the canopy from wind at the tower's instrument height, by the neutral
/// logarithmic profile with the same displacement and roughness the physiology uses.
fn wind_above_canopy(site: &Site, wind_m_s: f64) -> f64 {
    let h = site.canopy_height_m.clamp(0.05, 35.);
    let (d, z0) = (0.67 * h, 0.123 * h);
    let (target, measured) = (h + 2. - d, site.wind_height_m - d);
    if measured <= target {
        return wind_m_s;
    }
    wind_m_s * (target / z0).ln() / (measured / z0).ln()
}

fn forcing(site: &Site, weather: &[Hour]) -> Vec<Value> {
    weather
        .iter()
        .map(|h| {
            let ppfd = h.shortwave_w_m2 * PPFD_UMOL_PER_J_SHORTWAVE;
            json!({
                "start": h.start, "end": h.start + 3600,
                "ppfd_timing": "held_horizontal",
                "total_horizontal_ppfd": ppfd, "diffuse_horizontal_ppfd": ppfd,
                "global_shortwave_w_m2": h.shortwave_w_m2,
                "air": {"dry_bulb_k": h.air_c + 273.15, "relative_humidity": h.humidity},
                "rain_m": h.rain_mm / 1000.,
                "wind_east_m_s": wind_above_canopy(site, h.wind_m_s), "wind_north_m_s": 0.,
            })
        })
        .collect()
}

fn scenario(site: &Site, weather: &[Hour], leaf_area_index: f64) -> Value {
    let forcing = forcing(site, weather);
    let leaf_area = leaf_area_index.max(0.02) * CELL_M * CELL_M;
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

/// What the site description of the final protocol is built from.
#[derive(Clone, Copy, PartialEq)]
enum Description {
    /// One soil, one evergreen plant and one root profile for every site (protocol 2).
    Generic,
    /// Each site's mapped soil, its published vegetation class and its monthly leaf area.
    /// Tried in development for the final protocol and not adopted.
    PerSite,
}

// The per-site description tried in development for the final test. Nothing below is fitted
// to a site. It did not beat the generic description and is kept as a reproducible result.
/// Bottom of the layer under the evaporation layer (m). Every plant roots in it.
const UPPER_ZONE_BOTTOM_M: f64 = 1.0;
/// Depth woody plants root to (m), with roots spread evenly. Of the depths tried, 3, 4
/// and 5 m, the deepest scored best; it is close to the mean for sclerophyllous shrubland
/// and forest in Canadell et al. (1996).
const WOODY_ROOT_DEPTH_M: f64 = 5.0;
/// Share of grass roots above depth d (cm) is 1 − βᵈ (Jackson et al. 1996).
const GRASS_ROOT_BETA: f64 = 0.952;
/// Height given to grass under trees or shrubs (m).
const UNDERSTOREY_HEIGHT_M: f64 = 0.5;
/// Smallest leaf area index a plant is kept at when its canopy is off.
const LEAFLESS_LAI: f64 = 0.02;
/// Leaf share of a plant's opening structural carbon in the organ model.
const LEAF_FRACTION: f64 = 0.5;

const SOILS: &str = include_str!("../../../../data/observations/plumber2/soils.csv");

/// Water held at field capacity and at wilting point as a fraction of soil volume, for
/// 0–10 cm, 10–100 cm and 100–200 cm (SoilGrids 2.0, coarse fragments removed).
struct Soil {
    field_capacity: [f64; 3],
    wilting_point: [f64; 3],
}

fn soil(code: &str) -> Result<Soil> {
    for row in csv::Reader::from_reader(SOILS.as_bytes()).records() {
        let r = row?;
        if &r[0] == code {
            let value = |i: usize| -> Result<f64> { Ok(r[i].parse()?) };
            return Ok(Soil {
                field_capacity: [value(1)?, value(2)?, value(3)?],
                wilting_point: [value(4)?, value(5)?, value(6)?],
            });
        }
    }
    Err(format!("{code}: no mapped soil").into())
}

/// Monthly leaf area index of the woody and the herbaceous plants over the spin-up year and
/// the scored year, with the instant each month starts.
struct Canopy {
    starts: Vec<i64>,
    woody: Vec<f64>,
    grass: Vec<f64>,
}

fn canopy(site: &Site, tower: &[TowerDay]) -> Result<Canopy> {
    let mut starts = Vec::with_capacity(24);
    let mut lai = Vec::with_capacity(24);
    for year in [site.year - 1, site.year] {
        for month in 1..=12u32 {
            let days: Vec<f64> = tower
                .iter()
                .filter(|t| t.year == year && t.month == month)
                .map(|t| t.lai)
                .collect();
            if days.is_empty() {
                return Err(format!("{}: no leaf area for {year}-{month}", site.code).into());
            }
            lai.push(days.iter().sum::<f64>() / days.len() as f64);
            starts.push(
                chrono::NaiveDate::from_ymd_opt(year, month, 1)
                    .expect("calendar month")
                    .and_hms_opt(0, 0, 0)
                    .expect("midnight")
                    .and_utc()
                    .timestamp()
                    - site.utc_offset_s,
            );
        }
    }
    // Forests carry all leaf area on trees. Savannas and shrublands keep the year's lowest
    // leaf area on woody plants and the rest on grass that comes and goes (the persistent and
    // recurrent parts of Donohue et al. 2009). Grasslands carry all of it on grass.
    let persistent = lai.iter().copied().fold(f64::INFINITY, f64::min);
    let (woody, grass): (Vec<f64>, Vec<f64>) = match site.igbp.as_str() {
        "EBF" | "ENF" | "DBF" | "DNF" | "MF" => lai.iter().map(|&l| (l, 0.)).unzip(),
        "SAV" | "WSA" | "OSH" | "CSH" => lai.iter().map(|&l| (persistent, l - persistent)).unzip(),
        "GRA" | "CRO" | "WET" => lai.iter().map(|&l| (0., l)).unzip(),
        _ => return Err(format!("{}: vegetation class {}", site.code, site.igbp).into()),
    };
    Ok(Canopy {
        starts,
        woody,
        grass,
    })
}

/// Grass root shares per thousand in the evaporation layer and in the rest of the top metre.
fn grass_root_parts() -> [u32; 3] {
    let surface = 1. - GRASS_ROOT_BETA.powf(SURFACE_M * 100.);
    let parts = |share: f64| ((share * 1000.).round() as u32).max(1);
    [parts(surface), parts(1. - surface), 0]
}

fn tower_allocation() -> Value {
    json!({
        "initial": {"leaf_fraction": LEAF_FRACTION, "root_fraction": 0.2},
        "growth": {"leaf_fraction": 0.25, "root_fraction": 0.25},
        "leaf_m2_per_mol_leaf_c": LEAF_M2_PER_MOL_C,
        "one_sided_leaf_m2_per_crown_m2": 3.,
        "wood_maintenance_per_day": 0., "root_maintenance_per_day": 0.,
        "construction_yield": 1.,
    })
}

fn monthly_plant(
    id: u32,
    monthly: &[f64],
    height_m: f64,
    roots: [u32; 3],
    starts: &[i64],
    events: &mut Vec<Value>,
) -> Value {
    let area = CELL_M * CELL_M;
    let target = |m: usize| monthly[m].max(LEAFLESS_LAI) * area / LEAF_M2_PER_MOL_C;
    let largest = (0..monthly.len()).map(target).fold(0., f64::max);
    let plant = json!({
        "id": id, "form": "tree", "east_m": CELL_M / 2., "north_m": CELL_M / 2.,
        "height_m": height_m,
        "structural_mol_c": target(0) / LEAF_FRACTION,
        "reserve_mol_c": 20. * largest,
        "roots": roots.iter().enumerate().filter(|(_, parts)| **parts > 0).map(|(layer, parts)| {
            json!({"east_cells": 0, "north_cells": 0, "layer": layer, "parts": parts})
        }).collect::<Vec<_>>(),
    });
    // The canopy follows the month: leaves are shed to litter or flushed from reserves.
    assert_eq!(starts.len(), monthly.len());
    for (m, &at) in starts.iter().enumerate().skip(1) {
        let (before, now) = (target(m - 1), target(m));
        let action = if now < before {
            json!({"kind": "shed_leaves", "plant": id, "fraction": 1. - now / before})
        } else if now > before {
            json!({"kind": "flush_leaves", "plant": id, "max_reserve_mol_c": now - before})
        } else {
            continue;
        };
        events.push(json!({"at": at, "sequence": events.len() + 1, "action": action}));
    }
    plant
}

fn described_scenario(site: &Site, weather: &[Hour], soil: &Soil, canopy: &Canopy) -> Value {
    let forcing = forcing(site, weather);
    let has_woody = canopy.woody.iter().any(|&l| l > 0.);
    let has_grass = canopy.grass.iter().any(|&l| l > 0.);
    // Soil: the evaporation layer, the rest of the top metre, and the woody root zone below.
    let upper_m = UPPER_ZONE_BOTTOM_M - SURFACE_M;
    let deep_m = WOODY_ROOT_DEPTH_M - UPPER_ZONE_BOTTOM_M;
    let mut thickness = vec![SURFACE_M, upper_m];
    if has_woody {
        thickness.push(deep_m);
    }
    let held =
        |values: &[f64; 3]| -> f64 { thickness.iter().zip(values).map(|(t, v)| t * v).sum() };
    let layer = |i: usize| {
        json!({
            "thickness_m": thickness[i],
            "capacity_m": [soil.field_capacity[i] * thickness[i]],
            "initial_water_m": [0.75 * soil.field_capacity[i] * thickness[i]],
        })
    };
    let physiology = WaterEnergyPhysiology {
        elevation_m: site.elevation_m,
        wilting_capacity_fraction: held(&soil.wilting_point) / held(&soil.field_capacity),
        ..WaterEnergyPhysiology::default()
    };

    let mut plants = Vec::new();
    let mut events = Vec::new();
    let mut plant = |id: u32, monthly: &[f64], height_m: f64, roots: [u32; 3]| {
        plants.push(monthly_plant(
            id,
            monthly,
            height_m,
            roots,
            &canopy.starts,
            &mut events,
        ));
    };
    if has_woody {
        plant(
            1,
            &canopy.woody,
            site.canopy_height_m,
            // Woody roots are spread evenly over their depth.
            [SURFACE_M, upper_m, deep_m].map(|m| (m / WOODY_ROOT_DEPTH_M * 1000.).round() as u32),
        );
    }
    if has_grass {
        let height = if has_woody {
            UNDERSTOREY_HEIGHT_M.min(site.canopy_height_m / 2.)
        } else {
            site.canopy_height_m
        };
        plant(2, &canopy.grass, height, grass_root_parts());
    }
    let demo: Value = serde_json::from_slice(ecosim::living::DEMO).expect("demo scenario");
    json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1, "model": "synthetic-garden-environment",
            "site": {"latitude_deg": site.latitude, "longitude_deg": site.longitude},
            "grid": {"columns": 1, "rows": 1, "width_m": CELL_M},
            "capacity_m": [soil.field_capacity[0] * SURFACE_M],
            "initial_water_m": [0.75 * soil.field_capacity[0] * SURFACE_M],
            "forcing": forcing,
        },
        "leaf_response": demo["leaf_response"],
        "water_m3_per_mol_gross_c": demo["water_m3_per_mol_gross_c"],
        "growth_fraction": 0.,
        "organ_allocation": tower_allocation(),
        "canopy_model": "horizontal-canopy",
        "soil_profile": {
            "surface_thickness_m": SURFACE_M,
            "lower": (1..thickness.len()).map(layer).collect::<Vec<_>>(),
        },
        "plants": plants,
        "events": events,
        "water_energy_physiology": physiology,
    })
}

fn rmse(m: &Value) -> f64 {
    m["rmse"].as_f64().expect("scored metric")
}

fn year_start(year: i32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(year, 1, 1)
        .expect("calendar year")
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp()
}

/// Planning baselines: each uses only forcing weather or fluxes from other sites.
const PLANNING_RIVALS: [&str; 4] = [
    "priestley_taylor",
    "manabe_bucket",
    "development_mean",
    "development_regression",
];
/// Reference baselines that read the scored tower's own flux record.
const REFERENCE_RIVALS: [&str; 2] = ["tower_climatology", "tower_yesterday"];

/// One site's engine run and every rival that needs no other site.
struct Prepared<'a> {
    site: &'a Site,
    described: bool,
    hourly: &'static str,
    daily: &'static str,
    scored: Vec<TowerDay>,
    leaf_area_index: f64,
    engine: Vec<f64>,
    engine_soil: Vec<f64>,
    transpiration_mm: f64,
    soil_evaporation_mm: f64,
    water_residual_m3: f64,
    demand: Vec<f64>,
    bucket: Vec<f64>,
    rain: Vec<f64>,
    climatology: Vec<Option<f64>>,
    /// The last measured value before the scored year.
    opening_yesterday: Option<f64>,
    /// Daily mean shortwave (W/m²), air temperature (°C) and vapour pressure deficit (kPa).
    weather: Vec<[f64; 3]>,
}

/// Rivals fitted to evapotranspiration measured at other sites: its mean, and a straight
/// line on the three weather variables of the PLUMBER benchmarks (Best et al. 2015).
struct Transfer {
    mean: f64,
    regression: LinearTransfer,
}

fn transfer(training: &[&Prepared]) -> Result<Transfer> {
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    for site in training {
        for (t, weather) in site.scored.iter().zip(&site.weather) {
            if let Some(mm) = t.measured_mm {
                rows.push(*weather);
                observed.push(mm);
            }
        }
    }
    if observed.is_empty() {
        return Err("no development days to fit the transfer rivals".into());
    }
    Ok(Transfer {
        mean: observed.iter().sum::<f64>() / observed.len() as f64,
        regression: LinearTransfer::fit(&rows, &observed)?,
    })
}

fn prepare(site: &Site, description: Description) -> Result<Prepared<'_>> {
    let (hourly, daily) = files(&site.code).ok_or("site files")?;
    let weather = hours(hourly)?;
    let tower = tower(daily)?;
    let start = year_start(site.year - 1) - site.utc_offset_s;
    let scored_start = year_start(site.year) - site.utc_offset_s;
    let spin_days = ((scored_start - start) / 86400) as usize;
    let days = weather.len() / 24 - spin_days;
    let scored: Vec<TowerDay> = tower
        .iter()
        .filter(|t| t.year == site.year)
        .cloned()
        .collect();
    if weather[0].start != start || scored.len() != days {
        return Err("tower days and hourly weather cover different periods".into());
    }
    let leaf_area_index = scored.iter().map(|t| t.lai).sum::<f64>() / days as f64;

    // Engine: the year before as spin-up, then the scored year, read at local-day boundaries.
    let input = serde_json::to_vec(&match description {
        Description::Generic => scenario(site, &weather, leaf_area_index),
        Description::PerSite => {
            described_scenario(site, &weather, &soil(&site.code)?, &canopy(site, &tower)?)
        }
    })?;
    let mut run = Run::from_json(&input)?;
    let area = CELL_M * CELL_M;
    let vapour = |run: &Run| {
        let b = &run.state().budget;
        (
            b.transpiration_m3 / area * 1000.,
            b.soil_evaporation_m3.unwrap_or(0.) / area * 1000.,
        )
    };
    run.seek(Tick(scored_start))?;
    let opening = vapour(&run);
    let mut previous = opening;
    let mut engine = Vec::with_capacity(days);
    let mut engine_soil = Vec::with_capacity(days);
    for day in 1..=days as i64 {
        run.seek(Tick(scored_start + day * 86400))?;
        let now = vapour(&run);
        engine.push(now.0 + now.1 - previous.0 - previous.1);
        engine_soil.push(now.1 - previous.1);
        previous = now;
    }

    // Rivals that use the same weather and no flux data.
    let solar = SolarSite {
        latitude_deg: site.latitude,
        longitude_deg: site.longitude,
    };
    let mut demand = Vec::with_capacity(spin_days + days);
    let mut rain = Vec::with_capacity(spin_days + days);
    let mut means = Vec::with_capacity(spin_days + days);
    for day in weather.chunks(24) {
        let (mut energy, mut deficit) = (0., 0.);
        for h in day {
            let air = Air {
                dry_bulb_k: h.air_c + 273.15,
                relative_humidity: h.humidity,
            };
            let sun = solar.sun(Tick(h.start + 1800))?;
            energy += available_energy_w_m2(0.23, site.elevation_m, h.shortwave_w_m2, air, sun.up)?;
            deficit += 0.6108 * (17.27 * h.air_c / (h.air_c + 237.3)).exp() * (1. - h.humidity);
        }
        let mean_c = day.iter().map(|h| h.air_c).sum::<f64>() / 24.;
        demand.push(priestley_taylor_mm_day(
            (energy / 24. * 0.0864).max(0.),
            mean_c,
            site.elevation_m,
            PRIESTLEY_TAYLOR_ALPHA,
        )?);
        rain.push(day.iter().map(|h| h.rain_mm).sum::<f64>());
        means.push([
            day.iter().map(|h| h.shortwave_w_m2).sum::<f64>() / 24.,
            mean_c,
            deficit / 24.,
        ]);
    }
    let (_, spun_up) =
        manabe_bucket_et_mm_day(&demand[..spin_days], &rain[..spin_days], BUCKET_MM, 0.5)?;
    let (bucket, _) =
        manabe_bucket_et_mm_day(&demand[spin_days..], &rain[spin_days..], BUCKET_MM, spun_up)?;

    // Rivals that need the tower's own flux record.
    let other_years: Vec<&TowerDay> = tower
        .iter()
        .filter(|t| t.year != site.year && t.measured_mm.is_some())
        .collect();
    let climatology = scored
        .iter()
        .map(|day| {
            let (mut sum, mut n) = (0., 0u32);
            for t in &other_years {
                let gap = (t.day_of_year - day.day_of_year).rem_euclid(365);
                if (gap <= CLIMATOLOGY_WINDOW || gap >= 365 - CLIMATOLOGY_WINDOW)
                    && let Some(v) = t.measured_mm
                {
                    sum += v;
                    n += 1;
                }
            }
            (n > 0).then(|| sum / f64::from(n))
        })
        .collect();
    let opening_yesterday = tower
        .iter()
        .rev()
        .filter(|t| t.year == site.year - 1)
        .find_map(|t| t.measured_mm);

    Ok(Prepared {
        site,
        described: description == Description::PerSite,
        hourly,
        daily,
        scored,
        leaf_area_index,
        engine,
        engine_soil,
        transpiration_mm: previous.0 - opening.0,
        soil_evaporation_mm: previous.1 - opening.1,
        water_residual_m3: run.state().budget.water_residual_m3,
        demand: demand.split_off(spin_days),
        bucket,
        rain: rain.split_off(spin_days),
        climatology,
        opening_yesterday,
        weather: means.split_off(spin_days),
    })
}

/// `scored` marks a site scored once under its protocol. With `planning_only` the
/// comparison baselines are restricted to planning rivals while tower-record series
/// are separated under `references`.
fn summarise(
    p: &Prepared,
    transfer: &Transfer,
    scored: bool,
    planning_only: bool,
) -> Result<Value> {
    let site = p.site;
    let mut yesterday_value = p.opening_yesterday;
    let mut errors: [Errors; 7] = Default::default();
    let mut corrected_errors = Errors::default();
    let (mut total_observed, mut total_engine) = (0., 0.);
    let (mut total_corrected, mut total_engine_on_corrected, mut corrected_days) = (0., 0., 0usize);
    let mut scored_days = 0usize;
    let mut series = Vec::with_capacity(p.scored.len());
    for (day, t) in p.scored.iter().enumerate() {
        let regression = transfer.regression.predict(&p.weather[day])?.max(0.);
        if let (Some(truth), Some(climatology), Some(yesterday)) =
            (t.measured_mm, p.climatology[day], yesterday_value)
        {
            for (e, predicted) in errors.iter_mut().zip([
                p.engine[day],
                p.demand[day],
                p.bucket[day],
                transfer.mean,
                regression,
                climatology,
                yesterday,
            ]) {
                e.add(predicted, truth);
            }
            total_observed += truth;
            total_engine += p.engine[day];
            scored_days += 1;
        }
        if let Some(truth) = t.corrected_mm {
            corrected_errors.add(p.engine[day], truth);
            total_corrected += truth;
            total_engine_on_corrected += p.engine[day];
            corrected_days += 1;
        }
        if t.measured_mm.is_some() {
            yesterday_value = t.measured_mm;
        }
        series.push(json!({
            "observed_mm": t.measured_mm, "corrected_mm": t.corrected_mm,
            "engine_mm": p.engine[day], "engine_soil_evaporation_mm": p.engine_soil[day],
            "bucket_mm": p.bucket[day], "priestley_taylor_mm": p.demand[day],
            "development_regression_mm": regression, "climatology_mm": p.climatology[day],
            "rain_mm": p.rain[day], "lai": t.lai,
        }));
    }
    if scored_days < MIN_SCORED_DAYS {
        return Err(format!("{}: only {scored_days} scored days", site.code).into());
    }
    let [
        m_engine,
        m_pt,
        m_bucket,
        m_mean,
        m_regression,
        m_climatology,
        m_yesterday,
    ] = [0, 1, 2, 3, 4, 5, 6].map(|i| errors[i].metrics());
    let (m_engine, m_pt, m_bucket, m_mean, m_regression, m_climatology, m_yesterday) = (
        m_engine?,
        m_pt?,
        m_bucket?,
        m_mean?,
        m_regression?,
        m_climatology?,
        m_yesterday?,
    );
    let annual_error_pct = (total_engine - total_observed) / total_observed * 100.;
    let reference_rival = rmse(&m_pt).min(rmse(&m_climatology));
    let (planning_rival, planning_rmse) = PLANNING_RIVALS
        .into_iter()
        .zip([&m_pt, &m_bucket, &m_mean, &m_regression].map(rmse))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("four rivals");
    let best_rival_rmse = if planning_only {
        planning_rmse
    } else {
        reference_rival
    };
    let mut baselines = json!({
        "priestley_taylor": m_pt,
        "manabe_bucket": m_bucket,
        "development_mean": m_mean,
        "development_regression": m_regression,
    });
    let references = json!({
        "tower_climatology": m_climatology,
        "tower_yesterday": m_yesterday,
    });
    if !planning_only {
        for (name, metric) in references.as_object().expect("object") {
            baselines[name] = metric.clone();
        }
    }
    let corrected = if corrected_days >= MIN_SCORED_DAYS {
        json!({
            "days": corrected_days,
            "annual_observed_mm": total_corrected,
            "annual_error_pct": (total_engine_on_corrected - total_corrected) / total_corrected * 100.,
            "engine_rmse": rmse(&corrected_errors.metrics()?),
        })
    } else {
        Value::Null
    };
    Ok(json!({
        "site": site.code,
        "role": if scored { "held_out" } else { "development" },
        "regime": if site.water_limited { "water_limited" } else { "energy_limited" },
        "year": site.year,
        "scored_days": scored_days,
        "leaf_area_index": p.leaf_area_index,
        "annual_observed_mm": total_observed,
        "annual_engine_mm": total_engine,
        "annual_error_pct": annual_error_pct,
        "engine_transpiration_mm": p.transpiration_mm,
        "engine_soil_evaporation_mm": p.soil_evaporation_mm,
        "annual_rain_mm": p.rain.iter().sum::<f64>(),
        "rmse_reduction_vs_best_rival_pct": (best_rival_rmse - rmse(&m_engine)) / best_rival_rmse * 100.,
        "on_planning_rivals": {
            "best_rival": planning_rival,
            "best_rival_rmse": planning_rmse,
            "rmse_reduction_pct": (planning_rmse - rmse(&m_engine)) / planning_rmse * 100.,
        },
        "against_energy_balance_corrected_flux": corrected,
        "water_residual_m3": p.water_residual_m3,
        "days": series,
        "hourly_sha256": ecosim::checksum(p.hourly.as_bytes()),
        "tower_sha256": ecosim::checksum(p.daily.as_bytes()),
        "comparison": {
            "target": format!(
                "{} daily evapotranspiration, tower weather{}",
                site.code,
                if p.described { ", site described" } else { "" }
            ),
            "units": "mm/day",
            "support": format!(
                "{} flux tower, {}, engine run on weather and rain measured at the tower",
                if scored { "held-out" } else { "development" },
                site.year
            ),
            "model": m_engine,
            "baselines": baselines,
            "references": if planning_only { references } else { Value::Null },
        },
    }))
}

/// Run one protocol: every development site, and the scored sites when `score` is set.
/// The transfer rivals never see the site they are scored on: a scored site gets the fit to
/// every development site, a development site the fit to the others.
fn evaluate(
    description: Description,
    development: &[Role],
    scored: Role,
    score: bool,
    planning_only: bool,
) -> Result<(Vec<Value>, Transfer)> {
    let all = sites()?;
    let prepared = all
        .iter()
        .filter(|s| development.contains(&s.role) || (score && s.role == scored))
        .map(|s| prepare(s, description))
        .collect::<Result<Vec<_>>>()?;
    let fitted: Vec<&Prepared> = prepared.iter().filter(|p| p.site.role != scored).collect();
    let from_development = transfer(&fitted)?;
    let mut rows = Vec::new();
    for p in &prepared {
        if p.site.role == scored {
            rows.push(summarise(p, &from_development, true, planning_only)?);
        } else {
            let others: Vec<&Prepared> = fitted
                .iter()
                .copied()
                .filter(|d| d.site.code != p.site.code)
                .collect();
            rows.push(summarise(p, &transfer(&others)?, false, planning_only)?);
        }
    }
    Ok((rows, from_development))
}

fn rivals(fit: &Transfer, added_after_scoring: bool) -> Value {
    json!({
        "decided": "2026-12-06",
        "planning_rivals": PLANNING_RIVALS,
        "reference_only": REFERENCE_RIVALS,
        "development_regression": {
            "predictors": [
                "daily mean shortwave (W/m2)",
                "daily mean air temperature (C)",
                "daily mean vapour pressure deficit (kPa)",
            ],
            "fitted_to": "measured daily evapotranspiration at the development sites; a development site is scored by the fit to the others",
            "fit_for_scored_sites": fit.regression,
            "development_mean_mm_day": fit.mean,
        },
        "added_after_this_protocol_was_scored": added_after_scoring,
    })
}

/// Protocol 2 (third test): the development sites, and its held-out sites when `held_out`
/// is set.
pub(crate) fn report(held_out: bool) -> Result<Value> {
    let (rows, fit) = evaluate(
        Description::Generic,
        &[Role::Development],
        Role::HeldOut,
        held_out,
        false,
    )?;
    Ok(json!({
        "protocol": PROTOCOL,
        "physiology": PHYSIOLOGY_MODEL,
        "source": "PLUMBER2 v1.0, Ukkola et al. 2022, doi:10.25914/5fdb0902607e1 (CC-BY-4.0)",
        "weather_source": "measured at each tower, gap-filled by PLUMBER2",
        "site_description": {
            "surface_layer_m": SURFACE_M, "lower_layer_m": LOWER_M,
            "field_capacity_m3_m3": FIELD_CAPACITY,
            "root_parts_surface_lower": [SURFACE_ROOT_PARTS, LOWER_ROOT_PARTS],
            "canopy": "mean MODIS leaf area index of the scored year",
        },
        "rivals": rivals(&fit, true),
        "sites": rows,
    }))
}

/// Protocol 3 (fourth and last test): the description of protocol 2, unchanged, scored on
/// towers nobody has examined. Every site examined before it was frozen is a development
/// site, and each site is compared against the four planning baselines.
pub(crate) fn final_report(score: bool) -> Result<Value> {
    let (rows, fit) = evaluate(
        Description::Generic,
        &[Role::Development, Role::HeldOut],
        Role::Final,
        score,
        true,
    )?;
    Ok(json!({
        "protocol": FINAL_PROTOCOL,
        "physiology": PHYSIOLOGY_MODEL,
        "source": "PLUMBER2 v1.0, Ukkola et al. 2022, doi:10.25914/5fdb0902607e1 (CC-BY-4.0)",
        "weather_source": "measured at each tower, gap-filled by PLUMBER2",
        "site_description": "as protocol 2: one soil, one evergreen plant and one root profile for every site",
        "rivals": rivals(&fit, false),
        "sites": rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_sites_run_on_tower_weather_and_close_their_water_balance() -> Result<()> {
        let report = report(false)?;
        assert_eq!(report["protocol"], PROTOCOL);
        let rows = report["sites"].as_array().unwrap();
        assert_eq!(rows.len(), 8);
        for row in rows {
            assert_eq!(row["role"], "development");
            assert!(row["scored_days"].as_u64().unwrap() >= 300);
            assert!(row["water_residual_m3"].as_f64().unwrap().abs() < 1e-9);
            assert!(row["engine_transpiration_mm"].as_f64().unwrap() > 0.);
            // Every rival is scored on the same days.
            let n = row["comparison"]["model"]["n"].as_u64().unwrap();
            let rivals = row["comparison"]["baselines"].as_object().unwrap();
            assert_eq!(rivals.len(), PLANNING_RIVALS.len() + REFERENCE_RIVALS.len());
            for rival in rivals.values() {
                assert_eq!(rival["n"].as_u64().unwrap(), n);
            }
            // The best planning rival is one a planner could compute, never the tower's own record.
            let best = row["on_planning_rivals"]["best_rival"].as_str().unwrap();
            assert!(PLANNING_RIVALS.contains(&best), "{best}");
            let best_rmse = row["on_planning_rivals"]["best_rival_rmse"]
                .as_f64()
                .unwrap();
            for name in PLANNING_RIVALS {
                assert!(rivals[name]["rmse"].as_f64().unwrap() >= best_rmse);
            }
        }
        Ok(())
    }

    #[test]
    fn the_final_protocol_counts_only_planning_rivals() -> Result<()> {
        let report = final_report(false)?;
        assert_eq!(report["protocol"], FINAL_PROTOCOL);
        let rows = report["sites"].as_array().unwrap();
        // Every site examined before the protocol was frozen is a development site.
        assert_eq!(rows.len(), 14);
        for row in rows {
            assert_eq!(row["role"], "development");
            let rivals = row["comparison"]["baselines"].as_object().unwrap();
            assert_eq!(rivals.len(), PLANNING_RIVALS.len());
            assert!(
                PLANNING_RIVALS
                    .iter()
                    .all(|name| rivals.contains_key(*name))
            );
            let references = row["comparison"]["references"].as_object().unwrap();
            assert!(
                REFERENCE_RIVALS
                    .iter()
                    .all(|name| references.contains_key(*name))
            );
            let best = row["on_planning_rivals"]["best_rival_rmse"]
                .as_f64()
                .unwrap();
            let engine = row["comparison"]["model"]["rmse"].as_f64().unwrap();
            let reduction = row["on_planning_rivals"]["rmse_reduction_pct"]
                .as_f64()
                .unwrap();
            assert!((reduction - (best - engine) / best * 100.).abs() < 1e-9);
        }
        Ok(())
    }

    #[test]
    fn a_described_savanna_has_trees_over_seasonal_grass_and_closes_its_water_balance() -> Result<()>
    {
        let all = sites()?;
        let site = all.iter().find(|s| s.code == "AU-Dry").unwrap();
        let (_, daily) = files(&site.code).unwrap();
        let canopy = canopy(site, &tower(daily)?)?;
        assert_eq!(canopy.starts.len(), 24);
        // The woody plants hold the year's lowest leaf area; the grass comes and goes.
        assert!(canopy.woody.iter().all(|&l| l == canopy.woody[0] && l > 0.));
        let grass =
            |pick: fn(f64, f64) -> f64| canopy.grass.iter().copied().fold(canopy.grass[0], pick);
        assert!(grass(f64::min) == 0. && grass(f64::max) > 0.3);
        let prepared = prepare(site, Description::PerSite)?;
        assert!(prepared.water_residual_m3.abs() < 1e-9);
        assert!(prepared.transpiration_mm > 100.);
        Ok(())
    }

    #[test]
    fn a_transfer_rival_is_fitted_without_the_site_it_scores() -> Result<()> {
        let all = sites()?;
        let prepared = all
            .iter()
            .filter(|s| ["US-Whs", "US-SRM", "GF-Guy"].contains(&s.code.as_str()))
            .map(|s| prepare(s, Description::Generic))
            .collect::<Result<Vec<_>>>()?;
        let every: Vec<&Prepared> = prepared.iter().collect();
        let without_last = transfer(&every[..2])?;
        let with_last = transfer(&every)?;
        assert_ne!(without_last.regression, with_last.regression);
        assert!(
            without_last.mean < with_last.mean,
            "the rainforest raises the mean"
        );
        // The same sites in the same order give the same fit.
        assert_eq!(transfer(&every)?.regression, with_last.regression);
        Ok(())
    }

    #[test]
    fn tower_wind_is_brought_down_to_two_metres_above_the_canopy() {
        let mut site = sites().unwrap().remove(0);
        site.canopy_height_m = 10.;
        site.wind_height_m = 30.;
        let above = wind_above_canopy(&site, 4.);
        assert!(above < 2.5 && above > 1.5, "{above}");
        // An instrument at or below the target height is used as it is.
        site.wind_height_m = 11.;
        assert_eq!(wind_above_canopy(&site, 4.), 4.);
    }
}
