//! Pure-Rust programmatic scenario builder for `nature mcp` (`project_create`).
//!
//! Builds deterministic, engine-validated site and cohort-landscape scenarios from biome presets,
//! soil parameters, topography, and imported GIS/CAD/EPW files.
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use ecosim::formats::{
    ImportedBoundary, ImportedElevationGrid, ImportedWeather, MonthlyClimateRow,
    import_boundary_path, import_elevation_path, import_weather_path, rasterize_boundary,
};
use ecosim::geodesy::Wgs84Point;
use serde_json::{Value, json};
use std::path::Path;

pub struct ProjectCreateSpec {
    pub name: String,
    pub scale: String, // "site" | "landscape"
    pub biome: String, // "mata_atlantica" | "amazonia" | "cerrado" | "temperate" | "mediterranean"
    pub columns: usize,
    pub rows: usize,
    pub cell_m: f64,
    pub start_year: i32,
    pub unbounded: bool,
    pub soil_texture: String,
    pub soil_depth_m: f64,
    pub initial_wetness: f64,
    pub fertility: String,  // "poor" | "low" | "medium" | "rich"
    pub topography: String, // "flat" | "slope" | "valley" | "ridge"
    pub relief_m: f64,
    pub boundary_path: Option<String>,
    pub elevation_path: Option<String>,
    pub weather_path: Option<String>,
    pub latitude_deg: Option<f64>,
    pub longitude_deg: Option<f64>,
}

pub struct BuiltScenario {
    pub bytes: Vec<u8>,
    pub summary: Value,
}

struct BiomeSpec {
    lat: f64,
    lon: f64,
    months: [(f64, f64, f64, f64, f64); 12],
}

fn biome_spec(id: &str) -> BiomeSpec {
    match id.to_ascii_lowercase().as_str() {
        "amazonia" | "amazon" | "floresta_amazonica" => BiomeSpec {
            lat: -3.119,
            lon: -60.022,
            months: [
                (26.5, 0.86, 0.270, 620.0, 180.0),
                (26.4, 0.87, 0.290, 600.0, 185.0),
                (26.5, 0.88, 0.310, 590.0, 190.0),
                (26.6, 0.87, 0.290, 610.0, 185.0),
                (26.8, 0.86, 0.230, 650.0, 175.0),
                (27.0, 0.82, 0.120, 720.0, 155.0),
                (27.3, 0.79, 0.080, 760.0, 145.0),
                (28.0, 0.76, 0.065, 810.0, 140.0),
                (28.4, 0.76, 0.085, 800.0, 145.0),
                (28.2, 0.78, 0.135, 760.0, 155.0),
                (27.6, 0.81, 0.185, 700.0, 165.0),
                (26.9, 0.84, 0.235, 650.0, 175.0),
            ],
        },
        "cerrado" => BiomeSpec {
            lat: -15.793,
            lon: -47.883,
            months: [
                (22.0, 0.78, 0.240, 720.0, 165.0),
                (22.2, 0.77, 0.210, 730.0, 160.0),
                (22.0, 0.77, 0.195, 720.0, 160.0),
                (21.4, 0.71, 0.125, 760.0, 140.0),
                (19.9, 0.65, 0.035, 790.0, 120.0),
                (18.8, 0.58, 0.008, 800.0, 105.0),
                (18.8, 0.52, 0.006, 820.0, 100.0),
                (20.6, 0.44, 0.012, 870.0, 105.0),
                (22.5, 0.46, 0.045, 860.0, 125.0),
                (22.8, 0.62, 0.155, 790.0, 150.0),
                (22.0, 0.74, 0.225, 740.0, 165.0),
                (21.8, 0.78, 0.250, 720.0, 170.0),
            ],
        },
        "mediterranean" | "med" => BiomeSpec {
            lat: 43.741,
            lon: 3.596,
            months: [
                (6.5, 0.74, 0.075, 420.0, 95.0),
                (7.8, 0.70, 0.055, 510.0, 110.0),
                (10.8, 0.66, 0.055, 650.0, 125.0),
                (13.5, 0.64, 0.068, 760.0, 140.0),
                (17.4, 0.62, 0.060, 860.0, 150.0),
                (21.6, 0.56, 0.035, 940.0, 145.0),
                (24.5, 0.50, 0.018, 980.0, 135.0),
                (24.0, 0.53, 0.032, 910.0, 135.0),
                (19.9, 0.64, 0.095, 760.0, 135.0),
                (15.4, 0.73, 0.115, 580.0, 115.0),
                (10.4, 0.76, 0.095, 450.0, 100.0),
                (7.2, 0.76, 0.075, 390.0, 90.0),
            ],
        },
        "temperate" | "urban_temperate" => BiomeSpec {
            lat: 51.45,
            lon: -0.10,
            months: [
                (5.2, 0.82, 0.060, 260.0, 80.0),
                (5.6, 0.79, 0.048, 360.0, 95.0),
                (8.0, 0.75, 0.046, 510.0, 115.0),
                (10.7, 0.71, 0.050, 640.0, 135.0),
                (14.1, 0.70, 0.054, 740.0, 150.0),
                (17.2, 0.69, 0.052, 790.0, 155.0),
                (19.3, 0.68, 0.048, 770.0, 150.0),
                (18.9, 0.70, 0.056, 700.0, 140.0),
                (16.1, 0.75, 0.054, 560.0, 120.0),
                (12.3, 0.80, 0.070, 400.0, 100.0),
                (8.3, 0.83, 0.066, 280.0, 85.0),
                (5.8, 0.84, 0.062, 230.0, 75.0),
            ],
        },
        _ => BiomeSpec {
            lat: -23.5505,
            lon: -46.6333,
            months: [
                (23.2, 0.80, 0.235, 760.0, 170.0),
                (23.5, 0.80, 0.205, 740.0, 165.0),
                (22.6, 0.80, 0.165, 700.0, 155.0),
                (20.6, 0.79, 0.085, 650.0, 140.0),
                (17.9, 0.79, 0.072, 580.0, 125.0),
                (16.6, 0.78, 0.058, 550.0, 120.0),
                (16.3, 0.75, 0.048, 580.0, 120.0),
                (17.6, 0.72, 0.042, 650.0, 125.0),
                (18.7, 0.76, 0.085, 670.0, 145.0),
                (20.2, 0.78, 0.130, 710.0, 155.0),
                (21.4, 0.78, 0.155, 750.0, 165.0),
                (22.4, 0.80, 0.210, 770.0, 170.0),
            ],
        },
    }
}

fn soil_params(texture: &str) -> (&'static str, f64, f64) {
    match texture.to_ascii_lowercase().as_str() {
        "sand" => ("sand", 0.12, 0.05),
        "sandy_loam" => ("sandy_loam", 0.21, 0.09),
        "clay_loam" => ("clay_loam", 0.34, 0.20),
        "clay" => ("clay", 0.40, 0.25),
        "silt_loam" => ("silt_loam", 0.32, 0.14),
        _ => ("loam", 0.28, 0.13),
    }
}

fn fertility_params(level: &str) -> (f64, f64, f64) {
    // (active_c_mol_m2, org_n_mg_m2, landscape_fertility)
    match level.to_ascii_lowercase().as_str() {
        "poor" => (90.0, 1_800.0, 0.45),
        "low" => (170.0, 3_600.0, 0.70),
        "rich" | "high" => (460.0, 11_000.0, 0.96),
        _ => (290.0, 6_500.0, 0.82),
    }
}

pub fn build_scenario(spec: &ProjectCreateSpec) -> Result<BuiltScenario, String> {
    let biome = biome_spec(&spec.biome);
    let mut origin = Wgs84Point {
        latitude_deg: spec.latitude_deg.unwrap_or(biome.lat),
        longitude_deg: spec.longitude_deg.unwrap_or(biome.lon),
    };
    origin.validate().map_err(|e| e.to_string())?;

    let mut cols = spec.columns.clamp(2, 120);
    let mut rows = spec.rows.clamp(2, 120);
    let mut cell_m = spec.cell_m.clamp(0.5, 1000.0);
    let mut active_rows_ns: Option<Vec<String>> = None;
    let mut boundary_meta: Option<ImportedBoundary> = None;

    if let Some(b_path) = &spec.boundary_path {
        let b = import_boundary_path(Path::new(b_path), origin).map_err(|e| e.to_string())?;
        let mask = rasterize_boundary(&b, cell_m).map_err(|e| e.to_string())?;
        cols = mask.columns;
        rows = mask.rows;
        cell_m = mask.width_m;
        origin = Wgs84Point {
            latitude_deg: mask.origin_lat,
            longitude_deg: mask.origin_lon,
        };
        active_rows_ns = Some(mask.active_rows_north_to_south);
        boundary_meta = Some(b);
    }

    let mut imported_weather: Option<ImportedWeather> = None;
    if let Some(w_path) = &spec.weather_path {
        let w = import_weather_path(Path::new(w_path)).map_err(|e| e.to_string())?;
        if let Some(site) = w.site
            && spec.boundary_path.is_none()
            && spec.latitude_deg.is_none()
        {
            origin = Wgs84Point {
                latitude_deg: site.latitude_deg,
                longitude_deg: site.longitude_deg,
            };
        }
        imported_weather = Some(w);
    }

    let is_landscape = spec.scale.eq_ignore_ascii_case("landscape");
    let effective_relief = if !spec.topography.eq_ignore_ascii_case("flat") && spec.relief_m <= 0.0
    {
        if is_landscape { 120.0 } else { 6.0 }
    } else {
        spec.relief_m
    };

    let mut imported_dem: Option<ImportedElevationGrid> = None;
    let vertex_up_m: Vec<f64> = if let Some(e_path) = &spec.elevation_path {
        let dem = import_elevation_path(Path::new(e_path), cols, rows, cell_m, origin)
            .map_err(|e| e.to_string())?;
        let verts = dem.vertex_up_m.clone();
        imported_dem = Some(dem);
        verts
    } else {
        synthesize_terrain(cols, rows, &spec.topography, effective_relief)
    };

    let months: Vec<MonthlyClimateRow> = if let Some(w) = &imported_weather {
        w.months.clone()
    } else {
        biome
            .months
            .iter()
            .enumerate()
            .map(|(i, &(t, rh, r, dp, df))| MonthlyClimateRow {
                month: (i + 1) as u8,
                temp_c: t,
                relative_humidity: rh,
                rain_m: r,
                direct_ppfd_umol_m2_s: dp,
                diffuse_ppfd_umol_m2_s: df,
                wind_speed_m_s: 2.0,
            })
            .collect()
    };

    let (tex_name, fc, wp) = soil_params(&spec.soil_texture);
    let depth_m = spec.soil_depth_m.clamp(0.3, 4.0);
    let wetness = spec.initial_wetness.clamp(0.15, 0.95);
    let (org_c, org_n, ls_fert) = fertility_params(&spec.fertility);
    let n_cells = cols * rows;

    let scenario_val = if is_landscape {
        build_landscape_scenario(
            spec,
            origin,
            cols,
            rows,
            cell_m,
            &months,
            &vertex_up_m,
            tex_name,
            fc,
            depth_m,
            wetness,
            ls_fert,
        )
    } else {
        build_site_scenario(
            spec,
            origin,
            cols,
            rows,
            cell_m,
            n_cells,
            tex_name,
            fc,
            wp,
            depth_m,
            wetness,
            org_c,
            org_n,
            &months,
            imported_weather.as_ref(),
            &vertex_up_m,
            active_rows_ns,
        )
    };

    let bytes = serde_json::to_vec_pretty(&scenario_val).map_err(|e| e.to_string())?;
    let run = ecosim::living::Run::from_json(&bytes)
        .map_err(|e| format!("generated scenario failed engine validation: {e}"))?;

    Ok(BuiltScenario {
        bytes,
        summary: json!({
            "name": spec.name,
            "scale": if is_landscape { "landscape" } else { "site" },
            "biome": spec.biome,
            "grid": {
                "columns": cols,
                "rows": rows,
                "width_m": cell_m,
                "area_m2": cols as f64 * rows as f64 * cell_m * cell_m,
            },
            "origin": {
                "latitude_deg": origin.latitude_deg,
                "longitude_deg": origin.longitude_deg,
            },
            "start_utc": run.garden().start().0,
            "end_exclusive_utc": run.garden().end_exclusive().0,
            "step_seconds": run.step_seconds(),
            "unbounded": run.garden().is_unbounded(),
            "soil_texture": tex_name,
            "soil_depth_m": depth_m,
            "imported_boundary": boundary_meta.map(|b| b.summary),
            "imported_elevation": imported_dem.map(|d| d.summary),
            "imported_weather": imported_weather.map(|w| w.summary),
            "manifest_sha256": run.manifest_hash().unwrap_or_default(),
        }),
    })
}

#[allow(clippy::too_many_arguments)]
fn build_site_scenario(
    spec: &ProjectCreateSpec,
    origin: Wgs84Point,
    cols: usize,
    rows: usize,
    cell_m: f64,
    n_cells: usize,
    tex_name: &str,
    fc: f64,
    wp: f64,
    depth_m: f64,
    wetness: f64,
    org_c_m2: f64,
    org_n_m2: f64,
    months: &[MonthlyClimateRow],
    imported_weather: Option<&ImportedWeather>,
    vertex_up_m: &[f64],
    active_rows_ns: Option<Vec<String>>,
) -> Value {
    let forcing: Vec<Value> = if let Some(w) = imported_weather
        && !w.forcing_intervals.is_empty()
    {
        w.forcing_intervals.clone()
    } else {
        synthesize_annual_forcing(spec.start_year, months)
    };

    // Match scenario step_seconds to imported forcing interval duration when uniform and valid.
    let step_seconds: i64 = {
        let mut inferred = 3600i64;
        if let Some(first) = forcing.first()
            && let (Some(s0), Some(e0)) = (
                first.get("start").and_then(Value::as_i64),
                first.get("end").and_then(Value::as_i64),
            )
            && e0 > s0
        {
            let dt = e0 - s0;
            let compatible = forcing.iter().all(|iv| {
                iv.get("start")
                    .and_then(Value::as_i64)
                    .zip(iv.get("end").and_then(Value::as_i64))
                    .is_some_and(|(s, e)| e > s && (e - s) % dt == 0)
            });
            if compatible {
                inferred = dt;
            }
        }
        inferred
    };
    let has_full_air = forcing
        .iter()
        .all(|iv| iv.get("air").is_some_and(|a| !a.is_null()));

    let use_layered = depth_m > 0.40;
    let surf_thickness = if use_layered { 0.30 } else { depth_m };
    let surf_cap = (fc * surf_thickness).clamp(0.03, surf_thickness * 0.85);
    let surf_wat = (surf_cap * wetness).clamp(0.005, surf_cap);

    let geom = json!({
        "model": ecosim::garden::geometry::MODEL,
        "provenance": format!("{} site terrain geometry", spec.name),
        "buildings": [],
        "terrain": {
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "vertex_up_m": vertex_up_m,
        }
    });

    let env = json!({
        "schema": 1,
        "model": ecosim::garden::MODEL,
        "site": { "latitude_deg": origin.latitude_deg, "longitude_deg": origin.longitude_deg },
        "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
        "geometry": geom,
        "forcing_extension": if spec.unbounded { "repeat_annual_cycle" } else { "finite" },
        "capacity_m": vec![round4(surf_cap); n_cells],
        "initial_water_m": vec![round4(surf_wat); n_cells],
        "forcing": forcing,
    });

    let mut root = json!({
        "model": ecosim::living::MODEL,
        "step_seconds": step_seconds,
        "environment": env,
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.045,
            "gross_capacity_umol_co2_m2_s": 14.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.75,
        },
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "plants": [],
        "events": [],
        "soil_quality": {
            "model": ecosim::living::SOIL_QUALITY_MODEL,
            "texture": tex_name,
            "provenance": format!("{} soil quality (Rawls et al. 2003; Saxton & Rawls 2006)", spec.name),
        },
        "clonal_sward": {
            "model": ecosim::living::CLONAL_SWARD_MODEL,
            "provenance": "Clonal herbaceous groundcover and organic surface mulch.",
            "max_biomass_mol_c_m2": 18.0,
            "max_height_m": 0.45,
            "spread_rate_per_day": 0.24,
            "growth_rate_per_day": 0.16,
            "initial_biomass_mol_c_m2": vec![2.5; n_cells],
        },
    });
    if has_full_air {
        let elev_m = imported_weather.and_then(|w| w.elevation_m).unwrap_or(0.0);
        root["water_energy_physiology"] = json!({
            "model": ecosim::living::PHYSIOLOGY_MODEL,
            "elevation_m": elev_m,
            "wilting_capacity_fraction": (wp / fc.max(0.05)).clamp(0.15, 0.70),
            "provenance": format!("{} ({})", spec.name, spec.biome),
        });
    }

    if use_layered {
        let sub_thickness = (depth_m - 0.30).max(0.20);
        let sub_cap = (fc * 0.92 * sub_thickness).clamp(0.03, sub_thickness * 0.85);
        let sub_wat = (sub_cap * wetness).clamp(0.005, sub_cap);
        root["soil_profile"] = json!({
            "texture": tex_name,
            "source": format!("{} ({tex_name}, {depth_m:.2} m depth)", spec.name),
            "surface_thickness_m": 0.30,
            "lower": [{
                "thickness_m": round2(sub_thickness),
                "capacity_m": vec![round4(sub_cap); n_cells],
                "initial_water_m": vec![round4(sub_wat); n_cells],
            }],
        });
        let cell_area = cell_m * cell_m;
        let act_c = round2(org_c_m2 * cell_area);
        let org_n = ((org_n_m2 * cell_area).round() as u64).min(4_000_000_000) as u32;
        let ts_cells: Vec<Value> = (0..n_cells)
            .map(|i| json!({"cell": i, "active_mol_c": act_c, "organic_mg_n": org_n}))
            .collect();
        root["topsoil_turnover"] = json!({
            "model": "active-topsoil-turnover",
            "provenance": format!("{} active topsoil organic C & N ({})", spec.name, spec.fertility),
            "surface_depth_m": 0.30,
            "per_day_at_reference": 0.0012,
            "reference_temperature_k": 293.15,
            "q10": 2.0,
            "detritus": {
                "nonwoody_per_day_at_reference": 0.006,
                "wood_per_day_at_reference": 0.0005,
                "retained_c_fraction": 0.45,
            },
            "cells": ts_cells,
        });
    }

    let min_z = vertex_up_m.iter().copied().fold(f64::INFINITY, f64::min);
    let max_z = vertex_up_m
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    if max_z - min_z > 0.05 {
        root["topographic_runoff"] = json!({
            "model": ecosim::living::TOPOGRAPHIC_RUNOFF_MODEL,
            "provenance": format!("{} multi-direction downslope overland runoff.", spec.name),
            "surface_runoff_fraction": 0.78,
            "lateral_drainage_per_day": 0.08,
            "field_capacity_fraction": 0.80,
        });
    }

    if let Some(mask_rows) = active_rows_ns {
        let int_rows: Vec<Vec<u32>> = mask_rows
            .iter()
            .map(|line| {
                line.bytes()
                    .map(|b| if b == b'1' { 1 } else { 0 })
                    .collect()
            })
            .collect();
        root["forest_domain"] = json!({
            "model": ecosim::living::FOREST_DOMAIN_MODEL,
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "rows_north_to_south": int_rows,
            "regions": [
                { "code": 0, "name": "Exterior Buffer", "active": false },
                { "code": 1, "name": "Project Parcel", "active": true },
            ],
            "source": format!("{} imported boundary parcel", spec.name),
        });
    }

    root
}

#[allow(clippy::too_many_arguments)]
fn build_landscape_scenario(
    spec: &ProjectCreateSpec,
    origin: Wgs84Point,
    cols: usize,
    rows: usize,
    cell_m: f64,
    months: &[MonthlyClimateRow],
    vertex_up_m: &[f64],
    tex_name: &str,
    fc: f64,
    depth_m: f64,
    wetness: f64,
    fertility: f64,
) -> Value {
    let start_ts = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(spec.start_year, 1, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()),
        NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
    )
    .and_utc()
    .timestamp();
    let step_s: i64 = 365 * 86400;
    let base_cap = (fc * depth_m).clamp(0.12, 0.60);
    let n_cells = cols * rows;
    let area_ha = (cell_m * cell_m / 10_000.0).max(0.01);

    let ls_species_entry = |taxon: &str, a_max: f64, lma: f64, turn: f64, age: u32, shade: f64| {
        json!({
            "taxon": taxon,
            "provenance": "EcoSim landscape cohort parameterization",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.045,
                "gross_capacity_umol_co2_m2_s": a_max,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.70,
            },
            "leaf_m2_per_mol_leaf_c": lma,
            "light_extinction_k": 0.52,
            "water_m3_per_mol_gross_c": 0.0024,
            "growth_fraction": 0.65,
            "leaf_allocation": 0.28,
            "root_allocation": 0.22,
            "wood_maintenance_per_year": 0.042,
            "root_maintenance_per_year": 0.25,
            "construction_yield": 0.75,
            "leaf_turnover_per_year": turn,
            "max_age_years": age,
            "annual_background_mortality": 0.011,
            "maturity_age_years": 15,
            "shade_tolerance": shade,
            "dispersal_radius_cells": 2,
            "seed_mol_c": 2.0,
            "max_recruits_per_cell": 16,
        })
    };

    let species = match spec.biome.to_ascii_lowercase().as_str() {
        "amazonia" | "amazon" => vec![
            ls_species_entry("Bertholletia excelsa", 13.5, 0.26, 0.65, 400, 0.50),
            ls_species_entry("Dipteryx odorata", 12.8, 0.24, 0.70, 320, 0.55),
            ls_species_entry("Cedrela odorata", 15.2, 0.30, 0.88, 180, 0.42),
            ls_species_entry("Cecropia pachystachya", 20.5, 0.40, 0.96, 55, 0.12),
        ],
        "temperate" | "temperate_urban" => vec![
            ls_species_entry("Quercus alba", 12.5, 0.27, 0.95, 280, 0.52),
            ls_species_entry("Acer saccharum", 11.2, 0.31, 0.95, 240, 0.72),
            ls_species_entry("Pinus strobus", 11.8, 0.19, 0.30, 260, 0.45),
            ls_species_entry("Betula pendula", 16.0, 0.34, 0.96, 95, 0.18),
        ],
        "mediterranean" => vec![
            ls_species_entry("Quercus ilex", 11.0, 0.21, 0.34, 280, 0.58),
            ls_species_entry("Pinus pinea", 11.6, 0.18, 0.30, 220, 0.35),
            ls_species_entry("Olea europaea", 12.4, 0.22, 0.36, 300, 0.32),
            ls_species_entry("Cistus ladanifer", 14.5, 0.29, 0.60, 45, 0.15),
        ],
        "cerrado" => vec![
            ls_species_entry("Caryocar brasiliense", 12.2, 0.24, 0.78, 180, 0.35),
            ls_species_entry("Handroanthus ochraceus", 13.8, 0.27, 0.90, 160, 0.38),
            ls_species_entry("Copaifera langsdorffii", 12.8, 0.25, 0.72, 220, 0.50),
            ls_species_entry("Trema micrantha", 19.5, 0.38, 0.95, 65, 0.15),
        ],
        _ => vec![
            ls_species_entry("Araucaria angustifolia", 11.5, 0.18, 0.32, 300, 0.55),
            ls_species_entry("Handroanthus chrysotrichus", 14.0, 0.28, 0.88, 180, 0.45),
            ls_species_entry("Cedrela fissilis", 15.0, 0.30, 0.90, 170, 0.48),
            ls_species_entry("Trema micrantha", 19.5, 0.38, 0.95, 65, 0.15),
        ],
    };

    let soil_classes = vec![json!({
        "name": format!("Forest {tex_name}"),
        "provenance": "EcoSim MCP landscape soil class",
        "texture": tex_name,
        "capacity_m": round2(base_cap),
        "initial_water_m": round2(base_cap * wetness),
        "fertility": round2(fertility.clamp(0.25, 1.0)),
    })];

    let mut cohorts = Vec::with_capacity(n_cells * 2);
    for cell in 0..n_cells {
        let wood1 = (950_000.0 * area_ha).round();
        let wood2 = (280_000.0 * area_ha).round();
        cohorts.push(json!({
            "cell": cell, "species": 0, "age_years": 60,
            "stems": (140.0 * area_ha).round().max(10.0) as u32,
            "leaf_mol_c": (wood1 * 0.032).round(),
            "wood_mol_c": wood1,
            "root_mol_c": (wood1 * 0.20).round(),
            "reserve_mol_c": (wood1 * 0.075).round(),
        }));
        cohorts.push(json!({
            "cell": cell, "species": 1, "age_years": 25,
            "stems": (180.0 * area_ha).round().max(10.0) as u32,
            "leaf_mol_c": (wood2 * 0.055).round(),
            "wood_mol_c": wood2,
            "root_mol_c": (wood2 * 0.22).round(),
            "reserve_mol_c": (wood2 * 0.08).round(),
        }));
    }

    // 10-year repeating annual forcing sequence (aligned to step_seconds = 365 * 86400 s).
    let n_m = months.len().max(1) as f64;
    let mean_temp: f64 = months.iter().map(|m| m.temp_c).sum::<f64>() / n_m;
    let mean_rh: f64 = months.iter().map(|m| m.relative_humidity).sum::<f64>() / n_m;
    let annual_rain: f64 = months.iter().map(|m| m.rain_m).sum::<f64>();
    let mean_dir: f64 = months.iter().map(|m| m.direct_ppfd_umol_m2_s).sum::<f64>() / n_m;
    let mean_diff: f64 = months.iter().map(|m| m.diffuse_ppfd_umol_m2_s).sum::<f64>() / n_m;
    let rain_factors = [1.04, 1.14, 0.96, 0.78, 0.88, 1.08, 1.18, 0.94, 0.82, 1.02];
    let temp_offsets = [0.0, -0.3, 0.2, 0.9, 0.5, -0.2, -0.4, 0.3, 0.7, 0.1];
    let mut forcing = Vec::with_capacity(rain_factors.len());
    let mut t_cur = start_ts;
    for y in 0..rain_factors.len() {
        let end = t_cur + step_s;
        forcing.push(json!({
            "start": t_cur,
            "end": end,
            "direct_normal_ppfd": round2(mean_dir),
            "diffuse_horizontal_ppfd": round2(mean_diff),
            "rain_m": round4((annual_rain * rain_factors[y]).max(0.05)),
            "wind_east_m_s": 2.4 + if y % 4 == 3 { 0.9 } else { 0.0 },
            "wind_north_m_s": -0.8,
            "air": {
                "dry_bulb_k": round2(mean_temp + temp_offsets[y] + 273.15),
                "relative_humidity": round4((mean_rh - 0.05 * temp_offsets[y]).clamp(0.15, 0.98)),
            }
        }));
        t_cur = end;
    }

    let mut ls_block = json!({
        "model": ecosim::living::COHORT_PRODUCTION_MODEL,
        "provenance": format!("{} multi-cohort forest landscape.", spec.name),
        "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
        "step_seconds": step_s,
        "seed": 42,
        "litter_decay_per_year": 0.42,
        "dead_wood_decay_per_year": 0.09,
        "soil_classes": soil_classes,
        "species": species,
        "layout": {
            "kind": "explicit",
            "cell_soil_class": vec![0u8; n_cells],
            "cohorts": cohorts,
        },
        "binomial_mortality": true,
    });

    if vertex_up_m.len() == (cols + 1) * (rows + 1) {
        let min_z = vertex_up_m.iter().copied().fold(f64::INFINITY, f64::min);
        let max_z = vertex_up_m
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        if max_z - min_z > 0.05 {
            ls_block["terrain"] = json!({
                "vertex_up_m": vertex_up_m,
                "lapse_rate_c_per_km": 6.5,
                "surface_runoff_fraction": 0.72,
            });
        }
    }

    json!({
        "model": ecosim::living::MODEL,
        "step_seconds": step_s,
        "environment": {
            "schema": 1,
            "model": ecosim::garden::MODEL,
            "site": { "latitude_deg": origin.latitude_deg, "longitude_deg": origin.longitude_deg },
            "grid": { "columns": 1, "rows": 1, "width_m": cell_m },
            "forcing_extension": if spec.unbounded { "repeat_annual_cycle" } else { "finite" },
            "capacity_m": [round2(base_cap)],
            "initial_water_m": [round2(base_cap * wetness)],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.045,
            "gross_capacity_umol_co2_m2_s": 13.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.70,
        },
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "cohort_landscape": ls_block,
        "plants": [],
        "events": [],
    })
}

fn synthesize_annual_forcing(start_year: i32, months: &[MonthlyClimateRow]) -> Vec<Value> {
    let days_per_month = [31u32, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut intervals = Vec::with_capacity(8760);
    let mut cur_ts = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(start_year, 1, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()),
        NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
    )
    .and_utc()
    .timestamp();

    for (m_idx, &days) in days_per_month.iter().enumerate() {
        let row = &months[m_idx.min(months.len() - 1)];
        let daily_rain = row.rain_m / f64::from(days);
        for d in 0..days {
            let shower_rain = if d % 3 == 0 { daily_rain * 3.0 } else { 0.0 };
            for h in 0..24u32 {
                let start = cur_ts;
                let end = cur_ts + 3600;
                cur_ts = end;
                let solar_frac = if (6..18).contains(&h) {
                    let phase = (f64::from(h) - 5.5) / 12.0 * std::f64::consts::PI;
                    phase.sin().max(0.0)
                } else {
                    0.0
                };
                let t_diurnal =
                    row.temp_c + 4.0 * ((f64::from(h) - 8.0) / 24.0 * std::f64::consts::TAU).sin();
                let rh = (row.relative_humidity - 0.08 * solar_frac).clamp(0.10, 0.99);
                let direct = (row.direct_ppfd_umol_m2_s * solar_frac * 1.3).max(0.0);
                let diffuse = (row.diffuse_ppfd_umol_m2_s * solar_frac * 1.2).max(0.0);
                let rain_m = if h == 15 { shower_rain } else { 0.0 };
                intervals.push(json!({
                    "start": start,
                    "end": end,
                    "direct_normal_ppfd": (direct * 10.0).round() / 10.0,
                    "diffuse_horizontal_ppfd": (diffuse * 10.0).round() / 10.0,
                    "rain_m": (rain_m * 1e6).round() / 1e6,
                    "wind_east_m_s": 1.6,
                    "wind_north_m_s": 0.6,
                    "air": {
                        "dry_bulb_k": round2(t_diurnal + 273.15),
                        "relative_humidity": round4(rh),
                    }
                }));
            }
        }
    }
    intervals
}

fn synthesize_terrain(cols: usize, rows: usize, topo: &str, relief_m: f64) -> Vec<f64> {
    let vx = cols + 1;
    let vy = rows + 1;
    if topo.eq_ignore_ascii_case("flat") || relief_m.abs() < 1e-4 {
        return vec![0.0; vx * vy];
    }
    let mut raw = vec![0.0; vx * vy];
    let (mut min_z, mut max_z) = (f64::INFINITY, f64::NEG_INFINITY);
    for r in 0..vy {
        let v = r as f64 / rows.max(1) as f64;
        for c in 0..vx {
            let u = c as f64 / cols.max(1) as f64;
            let z = match topo.to_ascii_lowercase().as_str() {
                "slope" => u * 0.7 + v * 0.3,
                "valley" => (u - 0.5).abs() * 1.4 + 0.25 * (1.0 - v),
                "ridge" | "ridge_hillside" => {
                    0.55 * (u * std::f64::consts::PI * 1.6 + 0.4).sin()
                        * (v * std::f64::consts::PI * 1.3 - 0.2).cos()
                        + 0.35 * (1.0 - u)
                        + 0.22 * v
                }
                _ => 0.0,
            };
            raw[r * vx + c] = z;
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
    }
    let span = (max_z - min_z).max(1e-6);
    raw.into_iter()
        .map(|z| round2((z - min_z) / span * relief_m))
        .collect()
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
