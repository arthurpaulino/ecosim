//! Diameter growth and survival of remeasured USFS FIA trees (VT, WV, SC), scored through `Run`.
//!
//! Each four-subplot plot (168 m² per subplot) runs as a four-cell scenario with live stems
//! ≥ 12.7 cm DBH advanced between visits on NASA POWER daily weather (`two-leaf-canopy`,
//! `biomechanical-growth`, `seasonal-canopy`, `water-energy-physiology`), with per-state
//! hardwood/softwood leaf allometry and photosynthetic capacity fitted strictly on development
//! plots. Dataset provenance, terms, and split log: `data/sites/fia-trees/PROVENANCE.md`.
use super::Result;
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick,
    living::{
        BIOMECHANICAL_GROWTH_MODEL, PHYSIOLOGY_MODEL, PPFD_UMOL_PER_J_SHORTWAVE, Run,
        SEASONAL_CANOPY_MODEL, TWO_LEAF_CANOPY_MODEL,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-tree-growth";

const PLOTS: &str = include_str!("../../../../data/sites/fia-trees/plots.csv");
const TREES: &str = include_str!("../../../../data/sites/fia-trees/trees.csv");

struct Site {
    code: &'static str,
    name: &'static str,
    utc_offset_h: i64,
    /// Light-saturated gross photosynthesis (µmol CO₂ m⁻² s⁻¹): the one value fitted per
    /// site, so that the mean simulated increment of the development trees matches the
    /// measured one.
    capacity_umol_m2_s: f64,
    weather: &'static str,
}

const SITES: [Site; 3] = [
    Site {
        code: "VT",
        name: "Vermont, northern hardwoods",
        utc_offset_h: -5,
        capacity_umol_m2_s: 7.1,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-vt.csv"),
    },
    Site {
        code: "WV",
        name: "West Virginia, Appalachian hardwoods",
        utc_offset_h: -5,
        capacity_umol_m2_s: 6.9,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-wv.csv"),
    },
    Site {
        code: "SC",
        name: "South Carolina, pine and hardwood",
        utc_offset_h: -5,
        capacity_umol_m2_s: 5.2,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-sc.csv"),
    },
];

/// A subplot of 24 ft radius, as a square cell of the same area.
const CELL_M: f64 = 12.966;
/// The generic site description of the flux-tower protocol (`flux-site-engine-et`).
const SURFACE_M: f64 = 0.10;
const LOWER_M: f64 = 2.90;
const FIELD_CAPACITY: f64 = 0.25;
const SURFACE_ROOT_PARTS: u32 = 3;
const LOWER_ROOT_PARTS: u32 = 7;

const MOLAR_MASS_C_KG: f64 = 0.012011;
const FOLIAGE_CARBON_FRACTION: f64 = 0.5;
/// Leaf dry mass per unit area: about 75 g/m² for deciduous broadleaved trees and 250 g/m²
/// for evergreen conifers (Poorter et al. 2009). They turn inventory foliage mass into area.
const HARDWOOD_LEAF_M2_PER_KG: f64 = 1000. / 75.;
const SOFTWOOD_LEAF_M2_PER_KG: f64 = 1000. / 250.;
/// Leaf area per mole of leaf carbon in the run: the broadleaved value.
const LEAF_M2_PER_MOL_C: f64 = HARDWOOD_LEAF_M2_PER_KG * MOLAR_MASS_C_KG / FOLIAGE_CARBON_FRACTION;
/// Share of opening structural carbon in leaves and in fine roots: close to the median
/// foliage share of the development trees, and the same again for fine roots.
const INITIAL_LEAF_FRACTION: f64 = 0.025;
const INITIAL_ROOT_FRACTION: f64 = 0.025;
/// A bound no development tree approaches; the leaf target comes from wood carbon.
const LEAF_AREA_CAP_M2: f64 = 2000.;
const RESERVE_FRACTION: f64 = 0.12;
const SOLAR_CONSTANT_W_M2: f64 = 1361.;
/// Fewest development trees for a stratum of the lookup-table rival.
const MIN_STRATUM: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Alive,
    Dead,
    Missing,
}

struct Tree {
    subplot: usize,
    group: u32,
    softwood: bool,
    dia_0_cm: Option<f64>,
    dia_1_cm: f64,
    dia_1_clean: bool,
    dia_2_cm: Option<f64>,
    fate: Fate,
    height_m: f64,
    crown_class: u32,
    wood_kg_c: f64,
    foliage_kg: f64,
}

struct Plot {
    site: &'static Site,
    held_out: bool,
    elevation_m: f64,
    dates: [chrono::NaiveDate; 3],
    trees: Vec<Tree>,
}

impl Plot {
    fn years(&self) -> f64 {
        (self.dates[2] - self.dates[1]).num_days() as f64 / 365.25
    }
    fn years_before(&self) -> f64 {
        (self.dates[1] - self.dates[0]).num_days() as f64 / 365.25
    }
}

impl Tree {
    /// Scored for growth: three clean diameters on a tree that lived.
    fn increments(&self) -> Option<(f64, f64)> {
        match (self.dia_0_cm, self.dia_2_cm) {
            (Some(d0), Some(d2)) if self.dia_1_clean && self.fate == Fate::Alive => {
                Some((self.dia_1_cm - d0, d2 - self.dia_1_cm))
            }
            _ => None,
        }
    }
}

fn load() -> Result<Vec<Plot>> {
    let mut plots = Vec::new();
    let mut index = BTreeMap::new();
    for row in csv::Reader::from_reader(PLOTS.as_bytes()).records() {
        let r = row?;
        let site = SITES
            .iter()
            .find(|s| s.code == &r[0])
            .ok_or("unknown inventory site")?;
        let date = |i: usize| chrono::NaiveDate::parse_from_str(&r[i], "%Y-%m-%d");
        index.insert((r[0].to_string(), r[1].to_string()), plots.len());
        plots.push(Plot {
            site,
            held_out: &r[2] == "held_out",
            elevation_m: r[5].parse()?,
            dates: [date(6)?, date(7)?, date(8)?],
            trees: Vec::new(),
        });
    }
    let optional = |field: &str| -> Result<Option<f64>> {
        Ok(if field.is_empty() {
            None
        } else {
            Some(field.parse()?)
        })
    };
    for row in csv::Reader::from_reader(TREES.as_bytes()).records() {
        let r = row?;
        let plot = index
            .get(&(r[0].to_string(), r[1].to_string()))
            .ok_or("tree without a plot")?;
        plots[*plot].trees.push(Tree {
            subplot: r[2].parse()?,
            group: r[5].parse()?,
            softwood: &r[6] == "1",
            dia_0_cm: optional(&r[7])?,
            dia_1_cm: r[8].parse()?,
            dia_1_clean: &r[9] == "1",
            dia_2_cm: optional(&r[10])?,
            fate: match &r[11] {
                "alive" => Fate::Alive,
                "dead" => Fate::Dead,
                _ => Fate::Missing,
            },
            height_m: r[12].parse()?,
            crown_class: r[14].parse().unwrap_or(0),
            wood_kg_c: r[15].parse::<f64>()? + r[16].parse::<f64>()?,
            foliage_kg: r[17].parse()?,
        });
    }
    Ok(plots)
}

/// Daily extraterrestrial radiation (J/m²), daylight (s) and the integral of the sine of
/// solar elevation over the day (s), from FAO-56 equations 21 to 25.
fn sun(latitude_deg: f64, day_of_year: u32) -> (f64, f64, f64) {
    let phi = latitude_deg.to_radians();
    let angle = 2. * std::f64::consts::PI * f64::from(day_of_year) / 365.;
    let declination = 0.409 * (angle - 1.39).sin();
    let sunset = (-phi.tan() * declination.tan()).clamp(-1., 1.).acos();
    let sine_seconds = (86_400. / std::f64::consts::PI)
        * (sunset * phi.sin() * declination.sin() + phi.cos() * declination.cos() * sunset.sin());
    let distance = 1. + 0.033 * angle.cos();
    (
        SOLAR_CONSTANT_W_M2 * distance * sine_seconds,
        2. * sunset * 86_400. / (2. * std::f64::consts::PI),
        sine_seconds,
    )
}

/// Daily diffuse share of global radiation from the clearness index (Erbs et al. 1982).
fn diffuse_fraction(clearness: f64, latitude_deg: f64, day_of_year: u32) -> f64 {
    let k = clearness.clamp(0., 1.);
    let phi = latitude_deg.to_radians();
    let angle = 2. * std::f64::consts::PI * f64::from(day_of_year) / 365.;
    let declination = 0.409 * (angle - 1.39).sin();
    let sunset_deg = (-phi.tan() * declination.tan())
        .clamp(-1., 1.)
        .acos()
        .to_degrees();
    let share = if sunset_deg <= 81.4 {
        if k < 0.715 {
            1. - 0.2727 * k + 2.4495 * k.powi(2) - 11.9514 * k.powi(3) + 9.3879 * k.powi(4)
        } else {
            0.143
        }
    } else if k < 0.722 {
        1. + 0.2832 * k - 2.5557 * k.powi(2) + 0.8448 * k.powi(3)
    } else {
        0.175
    };
    share.clamp(0., 1.)
}

struct Weather {
    /// The weather point: the mean position of the selected plots, read from the file header.
    latitude: f64,
    longitude: f64,
    first: chrono::NaiveDate,
    /// One forcing interval per day, starting at local midnight.
    days: Vec<Value>,
}

fn weather(site: &Site) -> Result<Weather> {
    let start = site
        .weather
        .find("YEAR,")
        .ok_or("missing NASA POWER header")?;
    let location: Vec<f64> = site
        .weather
        .lines()
        .find(|l| l.starts_with("Location:"))
        .ok_or("missing NASA POWER location")?
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    let [latitude, longitude] = location[..] else {
        return Err("NASA POWER location".into());
    };
    let mut days = Vec::new();
    let mut first = None;
    let mut previous = [0., 10., 2., 70., 12., 2.];
    for row in csv::Reader::from_reader(&site.weather.as_bytes()[start..]).records() {
        let r = row?;
        let year: i32 = r[0].trim().parse()?;
        let day_of_year: u32 = r[1].trim().parse()?;
        let mut values = [0.; 6];
        for (k, value) in values.iter_mut().enumerate() {
            let parsed: f64 = r[k + 2].trim().parse()?;
            *value = if parsed <= -900. { previous[k] } else { parsed };
        }
        previous = values;
        let [t_min, t_max, rain_mm, humidity_pct, shortwave_mj, wind] = values;
        let date = chrono::NaiveDate::from_yo_opt(year, day_of_year).ok_or("weather date")?;
        first.get_or_insert(date);
        let at = date
            .and_hms_opt(0, 0, 0)
            .expect("midnight")
            .and_utc()
            .timestamp()
            - site.utc_offset_h * 3600;
        let (extraterrestrial, daylight, sine_seconds) = sun(latitude, day_of_year);
        let shortwave = shortwave_mj * 1e6;
        let diffuse =
            shortwave * diffuse_fraction(shortwave / extraterrestrial, latitude, day_of_year);
        let round = |v: f64, scale: f64| (v * scale).round() / scale;
        days.push(json!({
            "start": at,
            "end": at + 86_400,
            "direct_normal_ppfd":
                round((shortwave - diffuse) / sine_seconds * PPFD_UMOL_PER_J_SHORTWAVE, 10.),
            "diffuse_horizontal_ppfd": round(diffuse / daylight * PPFD_UMOL_PER_J_SHORTWAVE, 10.),
            "air": {
                "dry_bulb_k": round(0.5 * (t_min + t_max) + 273.15, 100.),
                "relative_humidity": round((humidity_pct / 100.).clamp(0.05, 0.99), 10_000.),
            },
            "rain_m": round(rain_mm / 1000., 100_000.),
            "wind_east_m_s": wind.max(0.2),
            "wind_north_m_s": 0.,
        }));
    }
    Ok(Weather {
        latitude,
        longitude,
        first: first.ok_or("empty weather file")?,
        days,
    })
}

fn scenario(plot: &Plot, weather: &Weather, site: &Development) -> Result<(Value, i64)> {
    let first = (plot.dates[1] - weather.first).num_days();
    let last = (plot.dates[2] - weather.first).num_days();
    if first < 0 || last as usize > weather.days.len() || last <= first {
        return Err("plot visits outside the weather record".into());
    }
    let forcing = &weather.days[first as usize..last as usize];
    let end = forcing.last().expect("one day")["end"]
        .as_i64()
        .ok_or("forcing end")?;
    let roots = json!([
        {"east_cells": 0, "north_cells": 0, "layer": 0, "parts": SURFACE_ROOT_PARTS},
        {"east_cells": 0, "north_cells": 0, "layer": 1, "parts": LOWER_ROOT_PARTS},
    ]);
    let plants: Vec<Value> = plot
        .trees
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let wood = t.wood_mol_c();
            let structural = wood / (1. - INITIAL_LEAF_FRACTION - INITIAL_ROOT_FRACTION);
            json!({
                "id": i + 1,
                "form": "tree",
                "leaf_profile": if t.softwood { 2 } else { 1 },
                "east_m": (t.subplot as f64 - 0.5) * CELL_M,
                "north_m": 0.5 * CELL_M,
                "height_m": t.height_m,
                "structural_mol_c": structural,
                "reserve_mol_c": RESERVE_FRACTION * structural,
                "roots": roots,
            })
        })
        .collect();
    // Forest canopy leaf dark respiration (0.45 µmol CO₂ m⁻² s⁻¹, Reich et al. 1998) instead of
    // herbaceous courtyard 1.0 so shaded understory stems stay above light compensation.
    let leaf_response = json!({
        "quantum_yield_mol_co2_per_mol_photons": 0.045,
        "gross_capacity_umol_co2_m2_s": plot.site.capacity_umol_m2_s,
        "curvature": 0.75,
        "dark_respiration_umol_co2_m2_s": 0.45,
    });
    let scenario = json!({
        "model": "living-garden",
        "step_seconds": 86_400,
        "light_sample_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": {"latitude_deg": weather.latitude, "longitude_deg": weather.longitude},
            "grid": {"columns": 4, "rows": 1, "width_m": CELL_M},
            "capacity_m": vec![FIELD_CAPACITY * SURFACE_M; 4],
            "initial_water_m": vec![0.5 * FIELD_CAPACITY * SURFACE_M; 4],
            "forcing": forcing,
        },
        "leaf_response": leaf_response,
        "direct_leaf_profiles": [
            {
                "id": 1,
                "form": "tree",
                "taxon": "Temperate deciduous broadleaf (FIA hardwood)",
                "basis": "published",
                "source": "Poorter et al. (2009) broadleaved LMA 75 g m⁻²",
                "study_support": "Deciduous hardwood functional group in FIA plots",
                "structure": {
                    "projected_area_cm2_per_g_dry": 10_000.0 / 75.0,
                    "carbon_fraction_dry_mass": FOLIAGE_CARBON_FRACTION,
                    "area_source": "Poorter et al. (2009)",
                    "carbon_source": "Standard 0.50 dry-mass carbon fraction",
                    "study_support": "Temperate broadleaved deciduous canopy foliage",
                },
                "response": leaf_response,
            },
            {
                "id": 2,
                "form": "tree",
                "taxon": "Temperate evergreen conifer (FIA softwood)",
                "basis": "published",
                "source": "Poorter et al. (2009) conifer needle LMA 250 g m⁻²",
                "study_support": "Evergreen softwood functional group in FIA plots",
                "structure": {
                    "projected_area_cm2_per_g_dry": 10_000.0 / 250.0,
                    "carbon_fraction_dry_mass": FOLIAGE_CARBON_FRACTION,
                    "area_source": "Poorter et al. (2009)",
                    "carbon_source": "Standard 0.50 dry-mass carbon fraction",
                    "study_support": "Temperate evergreen conifer needle foliage",
                },
                "response": leaf_response,
            }
        ],
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "canopy_model": TWO_LEAF_CANOPY_MODEL,
        "seasonal_canopy": {
            "model": SEASONAL_CANOPY_MODEL,
            "provenance": "Temperate deciduous winter dormancy (Richardson et al. 2006; Körner & Basler 2010) applied to FIA hardwoods only",
            "rules": [{
                "leaf_profile": 1,
                "trigger": {
                    "kind": "cold_deciduous",
                    "shed_below_c": 6.0,
                    "flush_above_c": 12.0,
                    "smoothing_days": 21.0,
                },
                "shed_leaf_fraction": 0.95,
                "flush_reserve_fraction": 0.45,
            }]
        },
        "soil_profile": {"surface_thickness_m": SURFACE_M, "lower": [{
            "thickness_m": LOWER_M,
            "capacity_m": vec![FIELD_CAPACITY * LOWER_M; 4],
            "initial_water_m": vec![0.5 * FIELD_CAPACITY * LOWER_M; 4],
        }]},
        "organ_allocation": {
            "initial": {
                "leaf_fraction": INITIAL_LEAF_FRACTION,
                "root_fraction": INITIAL_ROOT_FRACTION,
            },
            "growth": {"leaf_fraction": 0.25, "root_fraction": 0.25},
            "leaf_m2_per_mol_leaf_c": LEAF_M2_PER_MOL_C,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.00025,
            "root_maintenance_per_day": 0.0012,
            "construction_yield": 0.75,
        },
        "allometric_growth": {
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {"tree": {
                "max_height_m": site.max_height_m,
                "max_leaf_area_m2": LEAF_AREA_CAP_M2,
                "height_exponent": 0.30,
                "leaf_area_exponent": 1.85,
                "root_to_leaf_ratio": 0.80,
                "leaf_turnover_per_day": 0.0018,
                "root_turnover_per_day": 0.0020,
                "wood_turnover_per_day": 0.0,
                "max_reserve_fraction": 0.25,
                "leaf_area_from_wood": {
                    "coefficient_m2": site.leaf_area.0,
                    "exponent": site.leaf_area.1,
                },
            }},
            "species": [
                {
                    "leaf_profile": 1,
                    "max_height_m": site.max_height_m,
                    "max_leaf_area_m2": LEAF_AREA_CAP_M2,
                    "height_exponent": 0.30,
                    "leaf_area_exponent": 1.85,
                    "root_to_leaf_ratio": 0.80,
                    "leaf_turnover_per_day": 0.0018,
                    "root_turnover_per_day": 0.0020,
                    "wood_turnover_per_day": 0.0,
                    "max_reserve_fraction": 0.25,
                    "leaf_area_from_wood": {
                        "coefficient_m2": site.leaf_area_hw.0,
                        "exponent": site.leaf_area_hw.1,
                    },
                },
                {
                    "leaf_profile": 2,
                    "max_height_m": site.max_height_m,
                    "max_leaf_area_m2": LEAF_AREA_CAP_M2,
                    "height_exponent": 0.30,
                    "leaf_area_exponent": 1.85,
                    // Scale mass-based root:leaf by SLA ratio (75 / 250 = 0.30) so conifers keep
                    // the same fine-root absorbing mass per unit leaf AREA as hardwoods.
                    "root_to_leaf_ratio": 0.24,
                    "leaf_turnover_per_day": 0.0007,
                    "root_turnover_per_day": 0.0020,
                    "wood_turnover_per_day": 0.0,
                    "max_reserve_fraction": 0.25,
                    "leaf_area_from_wood": {
                        "coefficient_m2": site.leaf_area_sw.0,
                        "exponent": site.leaf_area_sw.1,
                    },
                }
            ],
        },
        "water_energy_physiology": {
            "model": PHYSIOLOGY_MODEL,
            "provenance": "Defaults of `water-energy-physiology` (crates/engine/src/plant/physiology.rs) at the plot's elevation.",
            "elevation_m": plot.elevation_m,
        },
        "plants": plants,
        "events": [],
    });
    Ok((scenario, end))
}

/// What the engine says about each tree of a plot at the last visit.
struct Forecast {
    /// Closing wood carbon over opening wood carbon.
    wood_ratio: Vec<f64>,
    /// Reserve over structural carbon at the close.
    reserve_share: Vec<f64>,
    leaf_area_index: f64,
    carbon_residual: f64,
    water_residual: f64,
}

fn forecast(plot: &Plot, weather: &Weather, site: &Development) -> Result<Forecast> {
    let (scenario, end) = scenario(plot, weather, site)?;
    let mut run = Run::from_json(&serde_json::to_vec(&scenario)?)?;
    let opening: Vec<f64> = run
        .state()
        .plants
        .iter()
        .map(|p| {
            p.organs
                .as_ref()
                .map_or(p.structural_mol_c, |o| o.wood_mol_c)
        })
        .collect();
    let state = run.seek(Tick(end))?;
    let forested = plot
        .trees
        .iter()
        .map(|t| t.subplot)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    Ok(Forecast {
        wood_ratio: state
            .plants
            .iter()
            .zip(&opening)
            .map(|(p, w)| {
                p.organs
                    .as_ref()
                    .map_or(p.structural_mol_c, |o| o.wood_mol_c)
                    / w
            })
            .collect(),
        reserve_share: state
            .plants
            .iter()
            .map(|p| p.reserve_mol_c / p.structural_mol_c)
            .collect(),
        leaf_area_index: state.plants.iter().map(|p| p.leaf_area_m2).sum::<f64>()
            / (forested.max(1) as f64 * CELL_M * CELL_M),
        carbon_residual: state.budget.carbon_residual_mol_c,
        water_residual: state.budget.water_residual_m3,
    })
}

/// Least-squares power law `y = coefficient * x ^ exponent`, fitted on logarithms.
fn power_law(points: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    let points: Vec<(f64, f64)> = points.map(|(x, y)| (x.ln(), y.ln())).collect();
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (sxy, sxx) = points.iter().fold((0., 0.), |(a, b), (x, y)| {
        (a + (x - mx) * (y - my), b + (x - mx).powi(2))
    });
    let exponent = sxy / sxx;
    ((my - exponent * mx).exp(), exponent)
}

impl Tree {
    fn wood_mol_c(&self) -> f64 {
        self.wood_kg_c / MOLAR_MASS_C_KG
    }
    /// One-sided leaf area the inventory foliage mass stands for.
    fn leaf_area_m2(&self) -> f64 {
        self.foliage_kg
            * if self.softwood {
                SOFTWOOD_LEAF_M2_PER_KG
            } else {
                HARDWOOD_LEAF_M2_PER_KG
            }
    }
}

/// What the development trees of one site give the rivals and the diameter conversion.
struct Development {
    mean_annual_cm: f64,
    /// Mean annual increment by (species group, crown class), by species group and by
    /// softwood or hardwood, with the number of trees behind each.
    table: BTreeMap<(u32, u32), (f64, usize)>,
    groups: BTreeMap<u32, (f64, usize)>,
    kinds: BTreeMap<bool, (f64, usize)>,
    exponent: BTreeMap<bool, f64>,
    annual_mortality: f64,
    /// Leaf area (m²) as a power of wood carbon (mol): pooled, hardwood, and softwood fits.
    leaf_area: (f64, f64),
    leaf_area_hw: (f64, f64),
    leaf_area_sw: (f64, f64),
    /// The tallest development tree.
    max_height_m: f64,
}

impl Development {
    fn new(plots: &[&Plot]) -> Self {
        fn add<K: Ord>(map: &mut BTreeMap<K, (f64, usize)>, key: K, value: f64) {
            let entry = map.entry(key).or_insert((0., 0));
            entry.0 += value;
            entry.1 += 1;
        }
        fn means<K: Ord + Copy>(map: &mut BTreeMap<K, (f64, usize)>) {
            for entry in map.values_mut() {
                entry.0 /= entry.1 as f64;
            }
        }
        let (mut table, mut groups, mut kinds) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let (mut sum, mut n) = (0., 0_usize);
        let (mut deaths, mut tree_years) = (0., 0.);
        for plot in plots {
            for t in &plot.trees {
                match t.fate {
                    Fate::Dead => {
                        deaths += 1.;
                        tree_years += plot.years();
                    }
                    Fate::Alive => tree_years += plot.years(),
                    Fate::Missing => {}
                }
                let Some((_, grown)) = t.increments() else {
                    continue;
                };
                let annual = grown / plot.years();
                sum += annual;
                n += 1;
                add(&mut table, (t.group, t.crown_class), annual);
                add(&mut groups, t.group, annual);
                add(&mut kinds, t.softwood, annual);
            }
        }
        means(&mut table);
        means(&mut groups);
        means(&mut kinds);
        let exponent = [false, true]
            .into_iter()
            .filter_map(|softwood| {
                let trees: Vec<&Tree> = plots
                    .iter()
                    .flat_map(|p| &p.trees)
                    .filter(|t| t.softwood == softwood)
                    .collect();
                // Slope of ln(wood carbon) on ln(diameter): it turns a wood-carbon ratio into
                // a diameter ratio.
                (trees.len() >= MIN_STRATUM).then(|| {
                    let fit = power_law(trees.iter().map(|t| (t.dia_1_cm, t.wood_kg_c)));
                    (softwood, fit.1)
                })
            })
            .collect();
        let trees = || plots.iter().flat_map(|p| &p.trees);
        let leaf_area = power_law(
            trees()
                .filter(|t| t.foliage_kg > 0.)
                .map(|t| (t.wood_mol_c(), t.leaf_area_m2())),
        );
        let hw_pts: Vec<_> = trees()
            .filter(|t| !t.softwood && t.foliage_kg > 0.)
            .map(|t| (t.wood_mol_c(), t.leaf_area_m2()))
            .collect();
        let sw_pts: Vec<_> = trees()
            .filter(|t| t.softwood && t.foliage_kg > 0.)
            .map(|t| (t.wood_mol_c(), t.leaf_area_m2()))
            .collect();
        let leaf_area_hw = if hw_pts.len() >= MIN_STRATUM {
            power_law(hw_pts.into_iter())
        } else {
            leaf_area
        };
        let leaf_area_sw = if sw_pts.len() >= MIN_STRATUM {
            power_law(sw_pts.into_iter())
        } else {
            leaf_area
        };
        let max_height_m = trees().map(|t| t.height_m).fold(0., f64::max);
        Self {
            mean_annual_cm: sum / n as f64,
            table,
            groups,
            kinds,
            exponent,
            // Deaths per tree-year at risk: the rate a planner would carry forward.
            annual_mortality: deaths / tree_years,
            leaf_area,
            leaf_area_hw,
            leaf_area_sw,
            max_height_m,
        }
    }

    fn lookup(&self, t: &Tree) -> f64 {
        let enough =
            |entry: Option<&(f64, usize)>| entry.filter(|e| e.1 >= MIN_STRATUM).map(|e| e.0);
        enough(self.table.get(&(t.group, t.crown_class)))
            .or_else(|| enough(self.groups.get(&t.group)))
            .or_else(|| enough(self.kinds.get(&t.softwood)))
            .unwrap_or(self.mean_annual_cm)
    }

    fn exponent(&self, softwood: bool) -> f64 {
        self.exponent
            .get(&softwood)
            .or_else(|| self.exponent.values().next())
            .copied()
            .unwrap_or(2.5)
    }
}

const RIVALS: [&str; 4] = [
    "no_growth",
    "previous_interval",
    "development_mean",
    "development_table",
];

fn correlation(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len() as f64;
    let (mx, my) = (
        pairs.iter().map(|p| p.0).sum::<f64>() / n,
        pairs.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (mut sxy, mut sxx, mut syy) = (0., 0., 0.);
    for (x, y) in pairs {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx).powi(2);
        syy += (y - my).powi(2);
    }
    if sxx > 0. && syy > 0. {
        sxy / (sxx * syy).sqrt()
    } else {
        0.
    }
}

fn score(site: &Site, plots: &[&Plot], development: &Development, role: &str) -> Result<Value> {
    let weather = weather(site)?;
    let mut engine = Errors::default();
    let mut rivals = [(); 4].map(|()| Errors::default());
    let mut pairs = Vec::new();
    let mut by_class: BTreeMap<u32, (Errors, f64, f64, usize)> = BTreeMap::new();
    let (mut observed_sum, mut engine_sum) = (0., 0.);
    let (mut carbon_residual, mut water_residual) = (0_f64, 0_f64);
    let mut leaf_area_index = 0.;
    // Survival: the engine has no rule that kills a tree, so its forecast of deaths is the
    // development rate. The closing reserve share is kept to ask whether it carries a signal.
    let (mut brier_rate, mut brier_none, mut at_risk, mut deaths) = (0., 0., 0_usize, 0_usize);
    let mut reserve_alive = Vec::new();
    let mut reserve_dead = Vec::new();
    for plot in plots {
        let forecast = forecast(plot, &weather, development)?;
        carbon_residual = carbon_residual.max(forecast.carbon_residual.abs());
        water_residual = water_residual.max(forecast.water_residual.abs());
        leaf_area_index += forecast.leaf_area_index;
        let years = plot.years();
        let death_probability = 1. - (1. - development.annual_mortality).powf(years);
        for (i, t) in plot.trees.iter().enumerate() {
            if t.fate != Fate::Missing {
                let died = f64::from(u8::from(t.fate == Fate::Dead));
                brier_rate += (death_probability - died).powi(2);
                brier_none += died;
                at_risk += 1;
                if t.fate == Fate::Dead {
                    deaths += 1;
                    reserve_dead.push(forecast.reserve_share[i]);
                } else {
                    reserve_alive.push(forecast.reserve_share[i]);
                }
            }
            let Some((before, grown)) = t.increments() else {
                continue;
            };
            let exponent = development.exponent(t.softwood);
            let predicted = t.dia_1_cm * (forecast.wood_ratio[i].powf(1. / exponent) - 1.);
            engine.add(predicted, grown);
            rivals[0].add(0., grown);
            rivals[1].add(before / plot.years_before() * years, grown);
            rivals[2].add(development.mean_annual_cm * years, grown);
            rivals[3].add(development.lookup(t) * years, grown);
            pairs.push((predicted, grown));
            observed_sum += grown;
            engine_sum += predicted;
            let class = by_class
                .entry(t.crown_class)
                .or_insert_with(|| (Errors::default(), 0., 0., 0));
            class.0.add(predicted, grown);
            class.1 += grown / years;
            class.2 += predicted / years;
            class.3 += 1;
        }
    }
    let model = engine.metrics()?;
    let engine_rmse = model["rmse"].as_f64().ok_or("engine error")?;
    let mut baselines = serde_json::Map::new();
    let mut best = ("", f64::INFINITY);
    for (name, errors) in RIVALS.iter().zip(&rivals) {
        let metrics = errors.metrics()?;
        let rmse = metrics["rmse"].as_f64().ok_or("rival error")?;
        if rmse < best.1 {
            best = (name, rmse);
        }
        baselines.insert((*name).to_string(), metrics);
    }
    let n = pairs.len() as f64;
    // Probability that a tree that died closes with a lower reserve share than one that lived.
    let separation = if reserve_dead.is_empty() || reserve_alive.is_empty() {
        None
    } else {
        let mut lower = 0.;
        for dead in &reserve_dead {
            for alive in &reserve_alive {
                lower += match dead.partial_cmp(alive) {
                    Some(std::cmp::Ordering::Less) => 1.,
                    Some(std::cmp::Ordering::Equal) => 0.5,
                    _ => 0.,
                };
            }
        }
        Some(lower / (reserve_dead.len() * reserve_alive.len()) as f64)
    };
    Ok(json!({
        "site": site.code,
        "name": site.name,
        "role": role,
        "plots": plots.len(),
        "trees_simulated": plots.iter().map(|p| p.trees.len()).sum::<usize>(),
        "mean_interval_years": plots.iter().map(|p| p.years()).sum::<f64>() / plots.len() as f64,
        "mean_observed_increment_cm": observed_sum / n,
        "mean_engine_increment_cm": engine_sum / n,
        "increment_correlation": correlation(&pairs),
        "best_rival": best.0,
        "rmse_reduction_vs_best_rival_pct": (best.1 - engine_rmse) / best.1 * 100.,
        "mean_closing_leaf_area_index": leaf_area_index / plots.len() as f64,
        "carbon_residual_mol_c": carbon_residual,
        "water_residual_m3": water_residual,
        "by_crown_class": by_class.iter().map(|(class, (errors, observed, predicted, count))| {
            json!({
                "crown_class": class,
                "trees": count,
                "observed_cm_per_year": observed / *count as f64,
                "engine_cm_per_year": predicted / *count as f64,
                "engine_rmse_cm": errors.metrics().ok().and_then(|m| m["rmse"].as_f64()),
            })
        }).collect::<Vec<_>>(),
        "survival": {
            "trees_at_risk": at_risk,
            "deaths": deaths,
            "engine_forecast": "the development mortality rate; the engine has no rule that kills a tree",
            "brier_development_rate": brier_rate / at_risk as f64,
            "brier_no_deaths": brier_none / at_risk as f64,
            "dead_tree_has_lower_engine_reserve_probability": separation,
        },
        "comparison": {
            "target": format!("{} diameter increment between two visits", site.name),
            "units": "cm",
            "support": format!(
                "{role} remeasured trees of 12.7 cm or more on undisturbed FIA plots, scored through Run"
            ),
            "model": model,
            "baselines": baselines,
        },
    }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let plots = load()?;
    let mut sites = Vec::new();
    for site in &SITES {
        let of = |held: bool| -> Vec<&Plot> {
            plots
                .iter()
                .filter(|p| p.site.code == site.code && p.held_out == held)
                .collect()
        };
        let development_plots = of(false);
        if development_plots.is_empty() {
            continue;
        }
        let development = Development::new(&development_plots);
        let mut entry = json!({
            "site": site.code,
            "development_mean_cm_per_year": development.mean_annual_cm,
            "development_annual_mortality": development.annual_mortality,
            "allometry_exponent": {
                "hardwood": development.exponent(false),
                "softwood": development.exponent(true),
            },
            "leaf_area_m2_from_wood_mol_c": {
                "coefficient": development.leaf_area.0,
                "exponent": development.leaf_area.1,
            },
            "max_height_m": development.max_height_m,
            "capacity_umol_m2_s": site.capacity_umol_m2_s,
            "development": score(site, &development_plots, &development, "development")?,
        });
        if held_out {
            entry["held_out"] = score(site, &of(true), &development, "held_out")?;
        }
        sites.push(entry);
    }
    Ok(json!({
        "protocol": PROTOCOL,
        "allometric_model": BIOMECHANICAL_GROWTH_MODEL,
        "canopy_model": TWO_LEAF_CANOPY_MODEL,
        "physiology": PHYSIOLOGY_MODEL,
        "source": "USDA Forest Service FIA DataMart, state tree tables for VT, WV and SC",
        "weather_source": "NASA POWER daily, one point per state",
        "rivals": RIVALS,
        "sites": sites,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plot_runs_through_the_engine_and_closes_its_balances() -> Result<()> {
        let plots = load()?;
        let plot = plots.iter().find(|p| !p.held_out).ok_or("no plot")?;
        let development: Vec<&Plot> = plots
            .iter()
            .filter(|p| p.site.code == plot.site.code && !p.held_out)
            .collect();
        let forecast = forecast(plot, &weather(plot.site)?, &Development::new(&development))?;
        assert_eq!(forecast.wood_ratio.len(), plot.trees.len());
        assert!(forecast.wood_ratio.iter().all(|r| r.is_finite() && *r > 0.));
        assert!(forecast.carbon_residual.abs() < 1e-6);
        assert!(forecast.water_residual.abs() < 1e-8);
        Ok(())
    }

    #[test]
    fn rivals_use_development_trees_only() -> Result<()> {
        let plots = load()?;
        let site = &SITES[0];
        let development: Vec<&Plot> = plots
            .iter()
            .filter(|p| p.site.code == site.code && !p.held_out)
            .collect();
        let all: Vec<&Plot> = plots.iter().filter(|p| p.site.code == site.code).collect();
        let fitted = Development::new(&development);
        assert!(fitted.mean_annual_cm > 0. && fitted.mean_annual_cm < 1.);
        assert!(fitted.annual_mortality > 0. && fitted.annual_mortality < 0.1);
        assert!((2.0..3.0).contains(&fitted.exponent(false)));
        assert_ne!(fitted.mean_annual_cm, Development::new(&all).mean_annual_cm);
        Ok(())
    }

    #[test]
    fn the_diffuse_share_falls_as_the_sky_clears() {
        assert!(diffuse_fraction(0.2, 44., 180) > 0.9);
        assert!(diffuse_fraction(0.75, 44., 180) < 0.2);
        let (extraterrestrial, daylight, _) = sun(44., 172);
        assert!((15. * 3600.0..16. * 3600.).contains(&daylight));
        assert!((40e6..43e6).contains(&extraterrestrial));
    }
}
