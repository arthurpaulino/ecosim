//! Forward CPU throughput and spatial scaling benchmark for `ecosim::living::Run`.
//!
//! Runs deterministic biophysical workloads across courtyard, meadow, spatial grid scaling,
//! and seasonal horizons. Scientific closing hashes are verified identical on every repetition
//! outside the timed region.
//!
//! Run with: `cargo bench --locked -p ecosim --bench living_forward`
//! Fast smoke check: `cargo bench --locked -p ecosim --bench living_forward -- --quick`
use ecosim::{
    Metres, Result, Tick,
    botany::LeafResponse,
    living::{
        COHORT_PRODUCTION_MODEL, CohortLandscapeConfig, LandscapeGrid, LandscapeLayout,
        LandscapeSoilClass, LandscapeSpecies, ProceduralCohortSpec, ProceduralCommunity, Run,
        SECONDS_PER_YEAR,
    },
};
use serde_json::{Value, json};
use std::time::Instant;

fn peak_rss_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|l| l.strip_prefix("VmHWM:"))?
                .split_ascii_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
}

struct Workload {
    name: &'static str,
    bytes: Vec<u8>,
    max_steps: Option<i64>,
    cells_override: Option<usize>,
}

fn build_grid_workload(name: &'static str, side: usize) -> Workload {
    let mut scene: Value =
        serde_json::from_slice(include_bytes!("../../../data/living.json")).expect("living.json");
    let cells = side * side;
    scene["environment"]["grid"] = json!({"columns": side, "rows": side, "width_m": 1.0});
    scene["environment"]["capacity_m"] = json!(vec![0.03; cells]);
    scene["environment"]["initial_water_m"] = json!(vec![0.002; cells]);
    if let Some(forcing) = scene["environment"]["forcing"].as_array_mut() {
        forcing.truncate(2);
    }
    scene["events"] = json!([]);
    Workload {
        name,
        bytes: serde_json::to_vec(&scene).expect("serialize grid workload"),
        max_steps: None,
        cells_override: None,
    }
}

fn build_watershed_runoff_workload() -> Workload {
    let cols = 24_usize;
    let rows = 24_usize;
    let n = cols * rows;
    let cell_m = 4.0_f64;
    let mut vertices = Vec::with_capacity((cols + 1) * (rows + 1));
    for r in 0..=rows {
        let ny = r as f64 / rows as f64;
        for c in 0..=cols {
            let nx = c as f64 / cols as f64;
            let valley = (nx - 0.5).abs() * 2.0;
            vertices.push(10.0 * valley * valley + 2.0 * ny);
        }
    }
    let start = 1_704_067_200_i64;
    let mut plants = Vec::with_capacity(48);
    for i in 0..48_usize {
        let gx = (i % 8) as f64;
        let gy = (i / 8) as f64;
        plants.push(json!({
            "id": i + 1,
            "form": "tree",
            "east_m": 6.0 + gx * 12.0,
            "north_m": 8.0 + gy * 15.0,
            "height_m": 4.0 + (i % 5) as f64 * 0.8,
            "structural_mol_c": 12.0,
            "reserve_mol_c": 1.5,
            "rooting_depth_m": 1.2
        }));
    }
    let scene = json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.7, "longitude_deg": -53.1 },
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "capacity_m": vec![0.04; n],
            "initial_water_m": vec![0.025; n],
            "forcing": [
                {
                    "start": start,
                    "end": start + 86_400,
                    "direct_normal_ppfd": 450.0,
                    "diffuse_horizontal_ppfd": 120.0,
                    "rain_m": 0.030,
                    "wind_east_m_s": 1.2,
                    "wind_north_m_s": -0.4,
                    "air": { "dry_bulb_k": 295.15, "relative_humidity": 0.78 }
                },
                {
                    "start": start + 86_400,
                    "end": start + 7 * 86_400,
                    "direct_normal_ppfd": 850.0,
                    "diffuse_horizontal_ppfd": 140.0,
                    "rain_m": 0.0,
                    "wind_east_m_s": 1.5,
                    "wind_north_m_s": 0.2,
                    "air": { "dry_bulb_k": 299.15, "relative_humidity": 0.56 }
                }
            ],
            "geometry": {
                "model": "site-beam-visibility",
                "provenance": "Synthetic 24x24 sloped watershed benchmark",
                "terrain": {
                    "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
                    "vertex_up_m": vertices
                },
                "buildings": []
            }
        },
        "soil_profile": {
            "texture": "loam",
            "source": "Synthetic layered watershed benchmark",
            "surface_thickness_m": 0.3,
            "lower": [
                {
                    "thickness_m": 1.2,
                    "capacity_m": vec![0.12; n],
                    "initial_water_m": vec![0.07; n]
                }
            ]
        },
        "topographic_runoff": {
            "model": "topographic-runoff",
            "provenance": "Synthetic watershed benchmark",
            "surface_runoff_fraction": 0.80,
            "lateral_drainage_per_day": 0.15
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0
        },
        "water_m3_per_mol_gross_c": 0.012,
        "growth_fraction": 0.65,
        "canopy_model": "two-leaf-canopy",
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.50 },
            "leaf_m2_per_mol_leaf_c": 2.0,
            "one_sided_leaf_m2_per_crown_m2": 2.0,
            "wood_maintenance_per_day": 0.00035,
            "root_maintenance_per_day": 0.002,
            "construction_yield": 0.75
        },
        "water_energy_physiology": {
            "model": "water-energy-physiology",
            "elevation_m": 550.0,
            "provenance": "Synthetic watershed benchmark"
        },
        "plants": plants,
        "events": []
    });
    Workload {
        name: "watershed_runoff_7d",
        bytes: serde_json::to_vec(&scene).expect("serialize watershed workload"),
        max_steps: Some(7 * 24),
        cells_override: None,
    }
}

fn build_forest_landscape_workload() -> Workload {
    let cols = 50_u32;
    let rows = 50_u32;
    let years = 50_i64;
    let step_seconds = SECONDS_PER_YEAR;
    let start_s = 1_704_067_200_i64;
    let mut forcing = Vec::with_capacity(years as usize);
    for y in 0..years {
        let t0 = start_s + y * step_seconds;
        forcing.push(json!({
            "start": t0,
            "end": t0 + step_seconds,
            "direct_normal_ppfd": 700.0,
            "diffuse_horizontal_ppfd": 120.0,
            "rain_m": 1.55 + 0.18 * (y as f64 * 0.7).sin(),
            "wind_east_m_s": 1.0,
            "wind_north_m_s": -0.5
        }));
    }
    let leaf = LeafResponse {
        quantum_yield_mol_co2_per_mol_photons: 0.04,
        gross_capacity_umol_co2_m2_s: 16.0,
        curvature: 0.75,
        dark_respiration_umol_co2_m2_s: 0.9,
    };
    let species = vec![
        LandscapeSpecies {
            taxon: "Araucaria angustifolia".into(),
            provenance: "Synthetic landscape benchmark".into(),
            leaf_response: leaf,
            leaf_m2_per_mol_leaf_c: 1.8,
            light_extinction_k: 0.50,
            water_m3_per_mol_gross_c: 0.012,
            growth_fraction: 0.65,
            leaf_allocation: 0.22,
            root_allocation: 0.30,
            wood_maintenance_per_year: 0.035,
            root_maintenance_per_year: 0.075,
            construction_yield: 0.75,
            leaf_turnover_per_year: 0.25,
            max_age_years: 220,
            annual_background_mortality: 0.008,
            maturity_age_years: 25,
            shade_tolerance: 0.65,
            dispersal_radius_cells: 2,
            seed_mol_c: 0.14,
            max_recruits_per_cell: 35,
        },
        LandscapeSpecies {
            taxon: "Cariniana estrellensis".into(),
            provenance: "Synthetic landscape benchmark".into(),
            leaf_response: leaf,
            leaf_m2_per_mol_leaf_c: 2.1,
            light_extinction_k: 0.52,
            water_m3_per_mol_gross_c: 0.012,
            growth_fraction: 0.65,
            leaf_allocation: 0.24,
            root_allocation: 0.30,
            wood_maintenance_per_year: 0.040,
            root_maintenance_per_year: 0.080,
            construction_yield: 0.75,
            leaf_turnover_per_year: 0.32,
            max_age_years: 180,
            annual_background_mortality: 0.009,
            maturity_age_years: 20,
            shade_tolerance: 0.80,
            dispersal_radius_cells: 2,
            seed_mol_c: 0.12,
            max_recruits_per_cell: 40,
        },
        LandscapeSpecies {
            taxon: "Trema micrantha".into(),
            provenance: "Synthetic landscape benchmark".into(),
            leaf_response: leaf,
            leaf_m2_per_mol_leaf_c: 2.4,
            light_extinction_k: 0.48,
            water_m3_per_mol_gross_c: 0.012,
            growth_fraction: 0.68,
            leaf_allocation: 0.28,
            root_allocation: 0.28,
            wood_maintenance_per_year: 0.045,
            root_maintenance_per_year: 0.085,
            construction_yield: 0.75,
            leaf_turnover_per_year: 0.45,
            max_age_years: 45,
            annual_background_mortality: 0.025,
            maturity_age_years: 5,
            shade_tolerance: 0.20,
            dispersal_radius_cells: 3,
            seed_mol_c: 0.05,
            max_recruits_per_cell: 85,
        },
    ];
    let cohort_landscape = CohortLandscapeConfig {
        inventory_plots: vec![],
        gap_fraction: Some(0.05),
        model: COHORT_PRODUCTION_MODEL.into(),
        provenance: "Synthetic 10,000 ha x 50 yr forest landscape benchmark".into(),
        grid: LandscapeGrid {
            columns: cols,
            rows,
            width_m: Metres(200.0),
        },
        step_seconds,
        seed: 7,
        litter_decay_per_year: 0.95,
        dead_wood_decay_per_year: 0.05,
        soil_classes: vec![
            LandscapeSoilClass {
                name: "Upland ridge".into(),
                provenance: "Synthetic benchmark".into(),
                capacity_m: 0.14,
                initial_water_m: 0.09,
                fertility: Some(0.75),
                texture: None,
            },
            LandscapeSoilClass {
                name: "Mid-slope loam".into(),
                provenance: "Synthetic benchmark".into(),
                capacity_m: 0.22,
                initial_water_m: 0.16,
                fertility: Some(0.88),
                texture: None,
            },
            LandscapeSoilClass {
                name: "Riparian valley".into(),
                provenance: "Synthetic benchmark".into(),
                capacity_m: 0.30,
                initial_water_m: 0.24,
                fertility: Some(0.95),
                texture: None,
            },
        ],
        species,
        layout: LandscapeLayout::Procedural {
            soil_weights: vec![0.30, 0.45, 0.25],
            communities: vec![
                ProceduralCommunity {
                    weight: 0.55,
                    cohorts: vec![
                        ProceduralCohortSpec {
                            species: 0,
                            age_years: 55,
                            stems: 140,
                            leaf_mol_c: 12_000.0,
                            wood_mol_c: 240_000.0,
                            root_mol_c: 55_000.0,
                            reserve_mol_c: 14_000.0,
                        },
                        ProceduralCohortSpec {
                            species: 1,
                            age_years: 30,
                            stems: 220,
                            leaf_mol_c: 10_000.0,
                            wood_mol_c: 130_000.0,
                            root_mol_c: 32_000.0,
                            reserve_mol_c: 9_000.0,
                        },
                    ],
                },
                ProceduralCommunity {
                    weight: 0.45,
                    cohorts: vec![
                        ProceduralCohortSpec {
                            species: 2,
                            age_years: 12,
                            stems: 340,
                            leaf_mol_c: 9_000.0,
                            wood_mol_c: 72_000.0,
                            root_mol_c: 20_000.0,
                            reserve_mol_c: 6_500.0,
                        },
                        ProceduralCohortSpec {
                            species: 1,
                            age_years: 40,
                            stems: 170,
                            leaf_mol_c: 11_000.0,
                            wood_mol_c: 170_000.0,
                            root_mol_c: 42_000.0,
                            reserve_mol_c: 11_000.0,
                        },
                    ],
                },
            ],
        },
        binomial_mortality: false,
        regeneration: None,
        terrain: None,
    };
    let scene = json!({
        "model": "living-garden",
        "step_seconds": step_seconds,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -25.7, "longitude_deg": -53.1 },
            "grid": { "columns": 1, "rows": 1, "width_m": 200.0 },
            "capacity_m": [0.22],
            "initial_water_m": [0.16],
            "forcing": forcing
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 16.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.9
        },
        "leaf_m2_per_mol_structural_c": 0.6,
        "water_m3_per_mol_gross_c": 0.012,
        "growth_fraction": 0.65,
        "plants": [],
        "events": [],
        "cohort_landscape": cohort_landscape
    });
    Workload {
        name: "forest_reserve_50yr",
        bytes: serde_json::to_vec(&scene).expect("serialize landscape workload"),
        max_steps: None,
        cells_override: Some((cols * rows) as usize),
    }
}

fn build_restoration_1000_plants_workload() -> Workload {
    let cols = 32_usize;
    let rows = 32_usize;
    let n = cols * rows;
    let cell_m = 3.0_f64;
    let start = 1_704_067_200_i64;
    let mut plants = Vec::with_capacity(1000);
    for i in 0..1000_usize {
        let c = i % cols;
        let r = i / cols;
        plants.push(json!({
            "id": i + 1,
            "form": "tree",
            "east_m": (c as f64 + 0.5) * cell_m,
            "north_m": (r as f64 + 0.5) * cell_m,
            "height_m": 2.5 + (i % 7) as f64 * 0.4,
            "structural_mol_c": 8.0 + (i % 5) as f64 * 1.5,
            "reserve_mol_c": 1.2,
            "rooting_depth_m": 0.9
        }));
    }
    let scene = json!({
        "model": "living-garden",
        "step_seconds": 3600,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -21.25, "longitude_deg": -45.0 },
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "capacity_m": vec![0.06; n],
            "initial_water_m": vec![0.04; n],
            "forcing": [
                {
                    "start": start,
                    "end": start + 7 * 86_400,
                    "direct_normal_ppfd": 680.0,
                    "diffuse_horizontal_ppfd": 150.0,
                    "rain_m": 0.024,
                    "wind_east_m_s": 1.6,
                    "wind_north_m_s": -0.4,
                    "air": { "dry_bulb_k": 297.15, "relative_humidity": 0.65 }
                }
            ]
        },
        "soil_profile": {
            "texture": "loam",
            "source": "Synthetic 1,000-plant restoration benchmark",
            "surface_thickness_m": 0.30,
            "lower": [{
                "thickness_m": 0.90,
                "capacity_m": vec![0.18; n],
                "initial_water_m": vec![0.12; n]
            }]
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.045,
            "gross_capacity_umol_co2_m2_s": 16.5,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.9
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "canopy_model": "two-leaf-canopy",
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "growth": { "leaf_fraction": 0.26, "root_fraction": 0.34 },
            "leaf_m2_per_mol_leaf_c": 0.55,
            "one_sided_leaf_m2_per_crown_m2": 2.4,
            "wood_maintenance_per_day": 0.00035,
            "root_maintenance_per_day": 0.0020,
            "construction_yield": 0.75
        },
        "allometric_growth": {
            "model": "allometric-growth",
            "forms": {
                "tree": {
                    "max_height_m": 22.0,
                    "max_leaf_area_m2": 65.0,
                    "height_exponent": 0.32,
                    "leaf_area_exponent": 1.75,
                    "root_to_leaf_ratio": 0.85,
                    "leaf_turnover_per_day": 0.0016,
                    "root_turnover_per_day": 0.0018,
                    "max_reserve_fraction": 0.25
                }
            },
            "species": []
        },
        "water_energy_physiology": {
            "model": "water-energy-physiology",
            "elevation_m": 500.0,
            "provenance": "Synthetic 1,000-plant restoration benchmark"
        },
        "plants": plants,
        "events": []
    });
    Workload {
        name: "restoration_1000_plants_7d",
        bytes: serde_json::to_vec(&scene).expect("serialize 1000-plant workload"),
        max_steps: Some(7 * 24),
        cells_override: None,
    }
}

fn build_plantation_2d_crowns_workload() -> Workload {
    let cols = 10_usize;
    let rows = 20_usize;
    let n = cols * rows;
    let cell_m = 3.0_f64;
    let start = 1_704_067_200_i64;
    let mut plants = Vec::with_capacity(100);
    for r in 0..10_usize {
        for c in 0..cols {
            let id = r * cols + c + 1;
            plants.push(json!({
                "id": id,
                "form": "tree",
                "east_m": (c as f64 + 0.5) * cell_m,
                "north_m": ((r * 2) as f64 + 0.5) * cell_m,
                "height_m": 5.5 + ((c * 3 + r * 5) % 9) as f64 * 0.45,
                "structural_mol_c": 45.0 + ((c + r) % 6) as f64 * 8.0,
                "reserve_mol_c": 5.5,
                "rooting_depth_m": 1.4
            }));
        }
    }
    let mut forcing = Vec::with_capacity(365);
    for d in 0..365_i64 {
        forcing.push(json!({
            "start": start + d * 86_400,
            "end": start + (d + 1) * 86_400,
            "direct_normal_ppfd": 620.0,
            "diffuse_horizontal_ppfd": 170.0,
            "rain_m": if d % 3 == 0 { 0.015 } else { 0.0 },
            "wind_east_m_s": 1.2,
            "wind_north_m_s": 0.3,
            "air": { "dry_bulb_k": 299.15, "relative_humidity": 0.80 }
        }));
    }
    let scene = json!({
        "model": "living-garden",
        "step_seconds": 86_400,
        "light_sample_seconds": 10_800,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -0.68, "longitude_deg": 112.20 },
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "capacity_m": vec![0.075; n],
            "initial_water_m": vec![0.055; n],
            "forcing": forcing
        },
        "soil_profile": {
            "texture": "loam",
            "source": "Synthetic 100-tree 2D crown-light benchmark",
            "surface_thickness_m": 0.30,
            "lower": [{
                "thickness_m": 1.70,
                "capacity_m": vec![0.42; n],
                "initial_water_m": vec![0.32; n]
            }]
        },
        "crown_light": {
            "model": "crown-light-grid",
            "directional": true,
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "boundary": "confine_foliage_to_plot",
            "extinction": 0.5,
            "provenance": "Synthetic 3 m x 6 m 100-tree directional crown benchmark"
        },
        "crown_plasticity": {
            "model": "crown-plasticity",
            "provenance": "Synthetic 100-tree shade-avoidance benchmark",
            "shade_avoidance_strength": 0.20
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.055,
            "gross_capacity_umol_co2_m2_s": 15.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.45
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "organ_allocation": {
            "initial": { "leaf_fraction": 0.14, "root_fraction": 0.14 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.30,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.00010,
            "root_maintenance_per_day": 0.0010,
            "construction_yield": 0.75
        },
        "allometric_growth": {
            "model": "allometric-growth",
            "forms": {
                "tree": {
                    "max_height_m": 45.0,
                    "max_leaf_area_m2": 150.0,
                    "height_exponent": 0.30,
                    "leaf_area_exponent": 1.85,
                    "root_to_leaf_ratio": 0.80,
                    "leaf_turnover_per_day": 0.0018,
                    "root_turnover_per_day": 0.0020,
                    "max_reserve_fraction": 0.25
                }
            },
            "species": []
        },
        "water_energy_physiology": {
            "model": "water-energy-physiology",
            "elevation_m": 316.0,
            "provenance": "Synthetic 100-tree 2D crown-light benchmark"
        },
        "plants": plants,
        "events": []
    });
    Workload {
        name: "plantation_2d_crowns_1yr",
        bytes: serde_json::to_vec(&scene).expect("serialize 2D crown workload"),
        max_steps: None,
        cells_override: None,
    }
}

fn bench_workload(w: &Workload, warmup: usize, reps: usize) -> Result<Value> {
    let mut load_ms = Vec::with_capacity(reps);
    let mut advance_ms = Vec::with_capacity(reps);
    let mut expected_hash = None;
    let mut steps_run = 0_u64;
    let mut plant_count = 0_usize;
    let mut cell_count = 0_usize;

    for iter in 0..(warmup + reps) {
        let t_load = Instant::now();
        let mut run = Run::from_json(&w.bytes)?;
        let load_dur = t_load.elapsed().as_secs_f64() * 1000.0;

        let start = run.garden().start();
        let step = run.step_seconds();
        let full_end = run.garden().end_exclusive();
        let target = match w.max_steps {
            Some(max) => Tick((start.0 + max * step).min(full_end.0)),
            None => full_end,
        };
        steps_run = ((target.0 - start.0) / step).max(0) as u64;
        plant_count = run.state().plants.len();
        cell_count = w.cells_override.unwrap_or(run.garden().grid().cells()?);

        let t_adv = Instant::now();
        let state = run.seek(target)?;
        let adv_dur = t_adv.elapsed().as_secs_f64() * 1000.0;

        let carbon_scale = state.budget.assimilation_mol_c.abs()
            + state.budget.respiration_mol_c.abs()
            + state.budget.imported_mol_c.abs();
        let carbon_tol = 1e-6_f64.max(1e-9 * carbon_scale);
        assert!(
            state.budget.carbon_residual_mol_c.abs() < carbon_tol,
            "{}: carbon conservation violated ({})",
            w.name,
            state.budget.carbon_residual_mol_c
        );
        let water_scale = state.budget.rain_m3.abs()
            + state.budget.irrigation_m3.abs()
            + state.budget.drainage_m3.abs()
            + state.budget.transpiration_m3.abs();
        let water_tol = 1e-6_f64.max(1e-9 * water_scale);
        assert!(
            state.budget.water_residual_m3.abs() < water_tol,
            "{}: water conservation violated ({})",
            w.name,
            state.budget.water_residual_m3
        );
        let hash = state.hash()?;
        match &expected_hash {
            None => expected_hash = Some(hash),
            Some(prev) => assert_eq!(prev, &hash, "{}: non-deterministic closing state", w.name),
        }

        if iter >= warmup {
            load_ms.push(load_dur);
            advance_ms.push(adv_dur);
        }
    }

    load_ms.sort_by(f64::total_cmp);
    advance_ms.sort_by(f64::total_cmp);
    let med = |v: &[f64]| v[v.len() / 2];
    let med_adv = med(&advance_ms);
    let steps_per_sec = if med_adv > 0.0 {
        steps_run as f64 / (med_adv / 1000.0)
    } else {
        0.0
    };
    let plant_steps_per_sec = steps_per_sec * plant_count as f64;

    Ok(json!({
        "workload": w.name,
        "cells": cell_count,
        "plants": plant_count,
        "steps": steps_run,
        "load_ms": { "min": load_ms[0], "median": med(&load_ms), "max": load_ms[load_ms.len() - 1] },
        "advance_ms": { "min": advance_ms[0], "median": med_adv, "max": advance_ms[advance_ms.len() - 1] },
        "steps_per_sec": steps_per_sec,
        "plant_steps_per_sec": plant_steps_per_sec,
        "closing_state_sha256": expected_hash,
    }))
}

fn main() -> Result<()> {
    let quick = std::env::args().any(|a| a == "--quick");
    let (warmup, reps) = if quick { (1, 1) } else { (1, 5) };

    let workloads = vec![
        Workload {
            name: "meadow_7d",
            bytes: include_bytes!("../../../data/flight-meadow.json").to_vec(),
            max_steps: Some(7 * 24),
            cells_override: None,
        },
        Workload {
            name: "courtyard_july_7d",
            bytes: include_bytes!("../../../data/courtyard-july.json").to_vec(),
            max_steps: Some(7 * 24),
            cells_override: None,
        },
        build_watershed_runoff_workload(),
        build_restoration_1000_plants_workload(),
        build_plantation_2d_crowns_workload(),
        build_forest_landscape_workload(),
        build_grid_workload("grid_32x32_96steps", 32),
        build_grid_workload("grid_128x128_96steps", 128),
        Workload {
            name: "seasonal_full",
            bytes: include_bytes!("../../../data/seasonal.json").to_vec(),
            max_steps: None,
            cells_override: None,
        },
    ];

    let mut results = Vec::with_capacity(workloads.len());
    for w in &workloads {
        results.push(bench_workload(w, warmup, reps)?);
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "protocol": "cpu-benchmark",
            "version": env!("CARGO_PKG_VERSION"),
            "warmup": warmup,
            "repetitions": reps,
            "peak_rss_kib": peak_rss_kib(),
            "workloads": results,
        }))?
    );
    Ok(())
}
