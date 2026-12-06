//! `nature landscape-replicates`: reproducible multi-seed runs, summary statistics and
//! georeferenced rasters. Expected values come from separate `Run`s made in this file.
use ecosim::living::{COHORT_PRODUCTION_MODEL, LANDSCAPE_FIRE_MODEL, Run, SECONDS_PER_YEAR};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

const MG_C_PER_MOL: f64 = 12.011e-6;

fn nature(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nature"))
        .args(args)
        .output()
        .unwrap()
}

fn report(args: &[&str]) -> Value {
    let out = nature(args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A fresh directory for one test under Cargo's test scratch space.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("landscape-replicates-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The synthetic benchmark landscape: procedural layout, seven species, 12 x 12 cells, 20 years.
fn synthetic(dir: &Path) -> String {
    let out = nature(&[
        "landscape-clock",
        "--scenario",
        "--columns",
        "12",
        "--rows",
        "12",
        "--years",
        "20",
    ]);
    assert!(out.status.success());
    let path = dir.join("scenario.json");
    std::fs::write(&path, out.stdout).unwrap();
    path.to_str().unwrap().to_owned()
}

/// Two species on an explicit layout, after `crates/engine/tests/landscape_disturbances.rs`.
/// Only the listed cells are stocked.
fn explicit(cols: u32, rows: u32, years: u32, stocked: &[u32], extra: Value) -> Vec<u8> {
    let start = 1_704_067_200_i64;
    let forcing: Vec<Value> = (0..years)
        .map(|y| {
            let t0 = start + i64::from(y) * SECONDS_PER_YEAR;
            json!({
                "start": t0, "end": t0 + SECONDS_PER_YEAR,
                "direct_normal_ppfd": 650.0, "diffuse_horizontal_ppfd": 120.0,
                "rain_m": 1.15, "wind_east_m_s": 3.5, "wind_north_m_s": 0.5,
            })
        })
        .collect();
    let mut cohorts = Vec::new();
    for &cell in stocked {
        cohorts.push(json!({
            "cell": cell, "species": 0, "age_years": 70, "stems": 240,
            "leaf_mol_c": 85_000.0, "wood_mol_c": 3_200_000.0,
            "root_mol_c": 650_000.0, "reserve_mol_c": 250_000.0,
        }));
        cohorts.push(json!({
            "cell": cell, "species": 1, "age_years": 20, "stems": 320,
            "leaf_mol_c": 60_000.0, "wood_mol_c": 900_000.0,
            "root_mol_c": 180_000.0, "reserve_mol_c": 70_000.0,
        }));
    }
    let species = |taxon: &str, leaf_m2: f64, turnover: f64, shade: f64| {
        json!({
            "taxon": taxon, "provenance": "test",
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.05,
                "gross_capacity_umol_co2_m2_s": 10.0,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 0.6,
            },
            "leaf_m2_per_mol_leaf_c": leaf_m2, "light_extinction_k": 0.5,
            "water_m3_per_mol_gross_c": 0.0024, "growth_fraction": 0.65,
            "leaf_allocation": 0.28, "root_allocation": 0.22,
            "wood_maintenance_per_year": 0.045, "root_maintenance_per_year": 0.28,
            "construction_yield": 0.75, "leaf_turnover_per_year": turnover,
            "max_age_years": 200, "annual_background_mortality": 0.01,
            "maturity_age_years": 15, "shade_tolerance": shade,
            "dispersal_radius_cells": 1, "seed_mol_c": 2.0, "max_recruits_per_cell": 15,
        })
    };
    let mut root = json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_YEAR,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": 40.0, "longitude_deg": -74.5 },
            "grid": { "columns": 1, "rows": 1, "width_m": 100.0 },
            "capacity_m": [0.22],
            "initial_water_m": [0.15],
            "forcing": forcing,
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.05,
            "gross_capacity_umol_co2_m2_s": 11.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.65,
        },
        "leaf_m2_per_mol_structural_c": 0.30,
        "water_m3_per_mol_gross_c": 0.0024,
        "growth_fraction": 0.65,
        "cohort_landscape": {
            "model": COHORT_PRODUCTION_MODEL,
            "provenance": "Synthetic replicate test",
            "grid": { "columns": cols, "rows": rows, "width_m": 100.0 },
            "step_seconds": SECONDS_PER_YEAR,
            "seed": 42,
            "litter_decay_per_year": 0.40,
            "dead_wood_decay_per_year": 0.08,
            "soil_classes": [{
                "name": "loam", "provenance": "test",
                "capacity_m": 0.22, "initial_water_m": 0.14,
            }],
            "species": [
                species("Pinus rigida", 0.16, 0.40, 0.25),
                species("Acer rubrum", 0.34, 0.95, 0.75),
            ],
            "layout": {
                "kind": "explicit",
                "cell_soil_class": vec![0u16; (cols * rows) as usize],
                "cohorts": cohorts,
            },
        },
        "plants": [],
        "events": [],
    });
    for (key, value) in extra.as_object().unwrap() {
        root[key] = value.clone();
    }
    serde_json::to_vec(&root).unwrap()
}

struct AsciiGrid {
    cols: usize,
    rows: usize,
    west: f64,
    south: f64,
    cell: f64,
    nodata: f64,
    /// File order: northern row first.
    values: Vec<f64>,
}

fn read_ascii(path: &Path) -> AsciiGrid {
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let mut header = |key: &str| -> f64 {
        let line = lines.next().unwrap();
        let (name, value) = line.split_once(' ').unwrap();
        assert_eq!(name, key);
        value.parse().unwrap()
    };
    let grid = AsciiGrid {
        cols: header("ncols") as usize,
        rows: header("nrows") as usize,
        west: header("xllcorner"),
        south: header("yllcorner"),
        cell: header("cellsize"),
        nodata: header("NODATA_value"),
        values: Vec::new(),
    };
    let rows: Vec<Vec<f64>> = lines
        .map(|l| l.split(' ').map(|v| v.parse().unwrap()).collect())
        .collect();
    assert_eq!(rows.len(), grid.rows);
    assert!(rows.iter().all(|r| r.len() == grid.cols));
    AsciiGrid {
        values: rows.concat(),
        ..grid
    }
}

/// The scenario with every listed block's seed set, run to the end outside the command.
fn independent_run(scenario: &[u8], blocks: &[&str], seed: u64) -> Run {
    let mut value: Value = serde_json::from_slice(scenario).unwrap();
    for block in blocks {
        value[block]["seed"] = json!(seed);
    }
    let mut run = Run::from_json(&serde_json::to_vec(&value).unwrap()).unwrap();
    let end = run.garden().end_exclusive();
    run.seek(end).unwrap();
    run
}

fn assert_ordered(stats: &Value, what: &str) {
    let get = |key: &str| stats[key].as_f64().unwrap();
    let (min, p05, p50, p95, max) = (get("min"), get("p05"), get("p50"), get("p95"), get("max"));
    assert!(
        min <= p05 && p05 <= p50 && p50 <= p95 && p95 <= max,
        "{what}: {stats}"
    );
    assert!(min <= get("mean") && get("mean") <= max, "{what}: {stats}");
    assert!(get("sd") >= 0.0, "{what}: {stats}");
}

#[test]
fn replicates_reproduce_differ_by_seed_and_summarise_in_order() {
    let dir = scratch("summary");
    let scenario = synthetic(&dir);
    let args = [
        "landscape-replicates",
        &scenario,
        "--seeds",
        "4",
        "--first-seed",
        "7",
    ];
    let (first, second) = (nature(&args), nature(&args));
    assert!(first.status.success() && second.status.success());
    // Identical bytes apart from the timing block, which is the last member of the output.
    let deterministic = |out: &Output| {
        let text = String::from_utf8(out.stdout.clone()).unwrap();
        let cut = text.find("\n  \"timing\": {").expect("timing block");
        assert!(text[..cut].contains("\"results_sha256\""));
        text[..cut].to_owned()
    };
    assert_eq!(deterministic(&first), deterministic(&second));

    let report: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(report["format"], "landscape-replicates");
    assert_eq!(report["replicates"], 4);
    assert_eq!(
        report["seed_fields_replaced"],
        json!(["cohort_landscape.seed"])
    );
    assert!(
        report["evidence"]
            .as_str()
            .unwrap()
            .contains("Nothing here was compared")
    );
    assert!(
        report["statistics"]["percentiles"]
            .as_str()
            .unwrap()
            .contains("type 7")
    );
    assert!(
        !report["interval_covers"][0]["draws"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        report["timing"]["replicate_wall_seconds"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    // Every seed gives its own closing state, and each equals a plain `Run` with that seed.
    let runs = report["replicate_runs"].as_array().unwrap();
    let bytes = std::fs::read(&scenario).unwrap();
    let mut hashes = std::collections::BTreeSet::new();
    for (i, replicate) in runs.iter().enumerate() {
        assert_eq!(replicate["seed"], 7 + i as u64);
        let hash = replicate["closing_state_sha256"].as_str().unwrap();
        assert!(
            hashes.insert(hash.to_owned()),
            "seeds share a closing state"
        );
        assert!(replicate["relative_carbon_residual"].as_f64().unwrap() < 1e-11);
        assert!(replicate["relative_water_residual"].as_f64().unwrap() < 1e-11);
        if i < 2 {
            let run = independent_run(&bytes, &["cohort_landscape"], 7 + i as u64);
            assert_eq!(hash, run.state().hash().unwrap());
        }
    }

    let summary = report["summary"].as_array().unwrap();
    let years: Vec<u64> = summary
        .iter()
        .map(|y| y["year"].as_u64().unwrap())
        .collect();
    assert_eq!(years, [0, 10, 20]);
    for year in summary {
        for key in [
            "live_carbon_mg_c_ha",
            "live_aboveground_carbon_mg_c_ha",
            "stems_per_ha",
            "dead_wood_mg_c_ha",
            "litter_mg_c_ha",
        ] {
            assert_eq!(year[key]["n"], 4);
            assert_ordered(&year[key], key);
        }
        let shares = year["species_share_of_live_carbon"].as_array().unwrap();
        assert_eq!(shares.len(), 7);
        let mut total = 0.0;
        for species in shares {
            assert_ordered(&species["share"], "share");
            total += species["share"]["mean"].as_f64().unwrap();
        }
        assert!((total - 1.0).abs() < 1e-12);
        assert!(year.get("disturbance").is_none());
    }
    // The closing row of the summary is the mean of the replicates' closing values.
    let mean: f64 = runs
        .iter()
        .map(|r| r["closing"]["live_carbon_mg_c_ha"].as_f64().unwrap())
        .sum::<f64>()
        / 4.0;
    let closing = summary[2]["live_carbon_mg_c_ha"]["mean"].as_f64().unwrap();
    assert!((closing - mean).abs() < 1e-9 * mean);
    // A procedural layout is drawn per seed, so replicates already differ at year 0.
    assert!(summary[0]["live_carbon_mg_c_ha"]["sd"].as_f64().unwrap() > 0.0);
}

#[test]
fn rasters_round_trip_against_the_engine_state() {
    let dir = scratch("rasters");
    let scenario = synthetic(&dir);
    let out_a = dir.join("a");
    let out_b = dir.join("b");
    let run_with = |out: &Path| {
        report(&[
            "landscape-replicates",
            &scenario,
            "--seeds",
            "3",
            "--out",
            out.to_str().unwrap(),
            "--epsg",
            "32722",
            "--west",
            "480000",
            "--south",
            "7420000",
            "--species-rasters",
        ])
    };
    let (report_a, report_b) = (run_with(&out_a), run_with(&out_b));
    assert_eq!(report_a["results_sha256"], report_b["results_sha256"]);
    assert_eq!(report_a["rasters"]["years"], json!([20]));

    // Both directories hold the same bytes, and the manifest's hashes are those of the files.
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(out_a.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(
        std::fs::read(out_a.join("manifest.json")).unwrap(),
        std::fs::read(out_b.join("manifest.json")).unwrap()
    );
    let files = manifest["files"].as_array().unwrap();
    // Three shared layers and seven species, for the first seed and for the mean.
    assert_eq!(files.len(), 20);
    assert_eq!(
        std::fs::read_dir(&out_a).unwrap().count(),
        2 * files.len() + 1
    );
    for file in files {
        let name = file["file"].as_str().unwrap();
        let bytes = std::fs::read(out_a.join(name)).unwrap();
        assert_eq!(bytes, std::fs::read(out_b.join(name)).unwrap());
        assert_eq!(file["sha256"], format!("{:x}", Sha256::digest(&bytes)));
        assert_eq!(file["year"], 20);
        let prj = std::fs::read_to_string(out_a.join(file["prj"].as_str().unwrap())).unwrap();
        assert!(prj.starts_with("PROJCS[\"WGS 84 / UTM zone 22S\""));
    }
    assert_eq!(
        manifest["origin"],
        json!({"epsg": 32722, "west_m": 480000.0, "south_m": 7420000.0})
    );

    // The first seed's rasters against a separate run of that seed.
    let run = independent_run(&std::fs::read(&scenario).unwrap(), &["cohort_landscape"], 1);
    let landscape = run.state().cohort_landscape.as_ref().unwrap();
    let carbon = read_ascii(&out_a.join("live_aboveground_carbon_y0020_seed1.asc"));
    assert_eq!((carbon.cols, carbon.rows), (12, 12));
    assert_eq!(
        (carbon.west, carbon.south, carbon.cell),
        (480_000.0, 7_420_000.0, 100.0)
    );
    assert_eq!(carbon.nodata, -9999.0);
    let species = read_ascii(&out_a.join("dominant_species_y0020_seed1.asc"));
    let age = read_ascii(&out_a.join("oldest_cohort_age_y0020_seed1.asc"));
    let mut state_above_mol = 0.0;
    for file_row in 0..12 {
        for col in 0..12 {
            // Engine rows count from the south; the file starts in the north.
            let cohorts = landscape.cell_cohorts((11 - file_row) * 12 + col);
            let above: f64 = cohorts.iter().map(|c| c.wood_mol_c + c.leaf_mol_c).sum();
            state_above_mol += above;
            let at = file_row * 12 + col;
            assert!((carbon.values[at] - above * MG_C_PER_MOL).abs() < 1e-9);
            let Some(oldest) = cohorts.iter().map(|c| c.age_years).max() else {
                assert_eq!((age.values[at], species.values[at]), (-9999.0, -9999.0));
                continue;
            };
            assert_eq!(age.values[at], f64::from(oldest));
            let mut by_species = [0.0; 7];
            for c in cohorts {
                by_species[usize::from(c.species)] += c.total_carbon_mol_c();
            }
            let leader = (0..7)
                .max_by(|&a, &b| by_species[a].total_cmp(&by_species[b]))
                .unwrap();
            assert_eq!(species.values[at], leader as f64);
        }
    }
    // Raster total, state total and the report's landscape value agree (144 one-hectare cells).
    let raster_mean = carbon.values.iter().sum::<f64>() / 144.0;
    let summaries = &landscape.species_summaries;
    let state_mean = summaries
        .iter()
        .map(|s| s.wood_mol_c + s.leaf_mol_c)
        .sum::<f64>()
        * MG_C_PER_MOL
        / 144.0;
    assert!((raster_mean - state_mean).abs() < 1e-9 * state_mean);
    assert!((state_above_mol * MG_C_PER_MOL / 144.0 - state_mean).abs() < 1e-9 * state_mean);
    let reported = report_a["replicate_runs"][0]["closing"]["live_aboveground_carbon_mg_c_ha"]
        .as_f64()
        .unwrap();
    assert!((raster_mean - reported).abs() < 1e-9 * reported);

    // The mean raster averages to the summary's across-replicate mean, and the per-species
    // rasters of one seed add up to that seed's live carbon.
    let mean = read_ascii(&out_a.join("live_aboveground_carbon_y0020_mean.asc"));
    let summary_mean = report_a["summary"][2]["live_aboveground_carbon_mg_c_ha"]["mean"]
        .as_f64()
        .unwrap();
    assert!((mean.values.iter().sum::<f64>() / 144.0 - summary_mean).abs() < 1e-9 * summary_mean);
    let species_total: f64 = (0..7)
        .map(|i| {
            let path = out_a.join(format!("species{i:02}_live_carbon_y0020_seed1.asc"));
            read_ascii(&path).values.iter().sum::<f64>()
        })
        .sum();
    let live = report_a["replicate_runs"][0]["closing"]["live_carbon_mg_c_ha"]
        .as_f64()
        .unwrap();
    assert!((species_total / 144.0 - live).abs() < 1e-9 * live);
}

#[test]
fn rasters_need_a_georeference_and_an_empty_directory() {
    let dir = scratch("refusals");
    let scenario = synthetic(&dir);
    let out = dir.join("out");
    let refused = nature(&[
        "landscape-replicates",
        &scenario,
        "--seeds",
        "2",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("south-west corner"));
    assert!(!out.exists());

    // NAD83 / UTM 16N is not built in: the coordinate system text has to be supplied.
    let georeferenced = |extra: &[&str]| {
        let mut args = vec![
            "landscape-replicates",
            &scenario,
            "--seeds",
            "2",
            "--out",
            out.to_str().unwrap(),
            "--epsg",
            "26916",
            "--west",
            "500000",
            "--south",
            "4000000",
        ];
        args.extend_from_slice(extra);
        nature(&args)
    };
    let no_wkt = georeferenced(&[]);
    assert!(!no_wkt.status.success());
    assert!(String::from_utf8_lossy(&no_wkt.stderr).contains("--prj"));
    assert!(!out.exists());

    let wkt = dir.join("nad83-utm16n.prj");
    std::fs::write(&wkt, "PROJCS[\"NAD83 / UTM zone 16N\",GEOGCS[\"NAD83\"]]\n").unwrap();
    let written = georeferenced(&["--prj", wkt.to_str().unwrap()]);
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    let prj = std::fs::read_to_string(out.join("oldest_cohort_age_y0020_mean.prj")).unwrap();
    assert_eq!(prj, "PROJCS[\"NAD83 / UTM zone 16N\",GEOGCS[\"NAD83\"]]");

    // A second run must not mix its files with the first run's.
    let again = georeferenced(&["--prj", wkt.to_str().unwrap()]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("not empty"));
}

#[test]
fn explicit_layout_keeps_its_south_west_cell_at_the_bottom_left() {
    let dir = scratch("orientation");
    // Three columns, two rows; only engine cell 0 (south-west) is stocked. One year.
    let path = dir.join("scenario.json");
    std::fs::write(&path, explicit(3, 2, 1, &[0], json!({}))).unwrap();
    let out = dir.join("out");
    let report = report(&[
        "landscape-replicates",
        path.to_str().unwrap(),
        "--seeds",
        "2",
        "--every",
        "1",
        "--out",
        out.to_str().unwrap(),
        "--epsg",
        "32618",
        "--west",
        "500000",
        "--south",
        "4400000",
    ]);
    assert_eq!(
        report["opening_layout"],
        "explicit: identical in every replicate"
    );
    let runs = report["replicate_runs"].as_array().unwrap();
    assert_eq!(
        runs[0]["opening_state_sha256"],
        runs[1]["opening_state_sha256"]
    );

    let carbon = read_ascii(&out.join("live_aboveground_carbon_y0001_seed1.asc"));
    assert_eq!((carbon.cols, carbon.rows), (3, 2));
    // File row 1 is the southern row; its first value is the south-west cell.
    let south_west = carbon.values[3];
    assert!(south_west > 30.0, "{south_west}");
    for (at, value) in carbon.values.iter().enumerate() {
        assert!(at == 3 || *value < 1.0, "cell {at} holds {value}");
    }
    // The stocked cell's oldest cohort was 70 and is now 71. An unstocked cell is NoData or,
    // where seed arrived, holds a recruit younger than two years.
    let age = read_ascii(&out.join("oldest_cohort_age_y0001_seed1.asc"));
    assert_eq!(age.values[3], 71.0);
    for (at, value) in age.values.iter().enumerate() {
        assert!(at == 3 || *value == -9999.0 || *value <= 1.0);
    }
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(out.join("manifest.json")).unwrap()).unwrap();
    assert!(
        manifest["row_order"]
            .as_str()
            .unwrap()
            .contains("northern row")
    );
    assert_eq!(manifest["not_exported"].as_array().unwrap().len(), 3);
}

#[test]
fn fire_scenario_reports_burned_area_and_replaces_the_fire_seed() {
    let dir = scratch("fire");
    let fire = json!({
        "landscape_fire": {
            "model": LANDSCAPE_FIRE_MODEL,
            "provenance": "test",
            "step_seconds": SECONDS_PER_YEAR,
            "seed": 101,
            "annual_ignition_rate_per_ha": 0.04,
            "mean_fire_cells": 4.0,
            "max_fire_cells": 8,
            "base_spread_probability": 0.65,
            "litter_combustion_fraction": 0.80,
            "dead_wood_combustion_fraction": 0.35,
            "foliage_combustion_fraction": 0.70,
            "species_fire_tolerance": [0.88, 0.15],
            "prescribed_burns": [{ "year": 2, "cells": [0, 1, 2, 3], "severity": 4 }],
        }
    });
    let stocked: Vec<u32> = (0..16).collect();
    let bytes = explicit(4, 4, 10, &stocked, fire);
    let path = dir.join("scenario.json");
    std::fs::write(&path, &bytes).unwrap();
    let report = report(&[
        "landscape-replicates",
        path.to_str().unwrap(),
        "--seeds",
        "6",
        "--every",
        "5",
    ]);
    assert_eq!(
        report["seed_fields_replaced"],
        json!(["cohort_landscape.seed", "landscape_fire.seed"])
    );
    assert_eq!(
        report["interval_covers"][1]["process"],
        LANDSCAPE_FIRE_MODEL
    );
    assert!(
        report["processes"]
            .as_array()
            .unwrap()
            .contains(&json!(LANDSCAPE_FIRE_MODEL))
    );

    let summary = report["summary"].as_array().unwrap();
    assert_eq!(summary.len(), 3);
    let burned = |slot: usize| &summary[slot]["disturbance"][0];
    assert_eq!(burned(0)["process"], LANDSCAPE_FIRE_MODEL);
    assert_eq!(burned(0)["cumulative_cells"]["max"], 0.0);
    // The prescribed burn of year 2 covers four cells in every replicate.
    assert!(burned(1)["cumulative_cells"]["min"].as_f64().unwrap() >= 4.0);
    assert!(
        burned(2)["cumulative_cells"]["mean"].as_f64().unwrap()
            >= burned(1)["cumulative_cells"]["mean"].as_f64().unwrap()
    );
    // One-hectare cells: area in hectares equals the cell count.
    assert_eq!(
        burned(2)["cumulative_area_ha"],
        burned(2)["cumulative_cells"]
    );
    assert_ordered(&burned(2)["cumulative_cells"], "burned cells");
    assert_ordered(&burned(2)["cumulative_events"], "fire events");
    // Wildfires are drawn per seed, so the replicates do not all burn the same area.
    assert!(burned(2)["cumulative_cells"]["sd"].as_f64().unwrap() > 0.0);

    // The same seed in both blocks, run separately, gives the reported state and burned area.
    let runs = report["replicate_runs"].as_array().unwrap();
    let run = independent_run(&bytes, &["cohort_landscape", "landscape_fire"], 3);
    assert_eq!(runs[2]["seed"], 3);
    assert_eq!(runs[2]["closing_state_sha256"], run.state().hash().unwrap());
    let receipt = &run.state().process_states[LANDSCAPE_FIRE_MODEL];
    let cells: Vec<f64> = runs
        .iter()
        .map(|r| independent_burned(&bytes, r["seed"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        cells[2],
        receipt["cumulative_burned_cells"].as_f64().unwrap()
    );
    let max = cells.iter().copied().fold(0.0, f64::max);
    assert_eq!(burned(2)["cumulative_cells"]["max"], max);
}

fn independent_burned(scenario: &[u8], seed: u64) -> f64 {
    let run = independent_run(scenario, &["cohort_landscape", "landscape_fire"], seed);
    run.state().process_states[LANDSCAPE_FIRE_MODEL]["cumulative_burned_cells"]
        .as_f64()
        .unwrap()
}

#[test]
fn gaps_keep_the_synthetic_taxa_without_replanting() {
    let args = [
        "landscape-clock",
        "--columns",
        "12",
        "--rows",
        "12",
        "--years",
        "200",
    ];
    let r = report(&args);
    let species = r["closing_totals"]["species"].as_array().unwrap();
    assert_eq!(species.len(), 7);
    assert!(
        species
            .iter()
            .all(|s| s["stems"].as_u64().unwrap() > 0 && s["wood_mol_c"].as_f64().unwrap() > 0.)
    );
    let audit = &r["conservation"];
    assert_eq!(audit["seed_budget_residual"], 0);
    for key in ["relative_carbon_residual", "relative_water_residual"] {
        assert!(audit[key].as_f64().unwrap() < 1e-12);
    }
    assert_eq!(
        r["closing_state_sha256"],
        report(&args)["closing_state_sha256"]
    );
    assert_eq!(r["number_classes"]["/gap_fraction"], "stated");
    assert_eq!(
        r["number_classes"]["/closing_totals/live_carbon_mol_c"],
        "calibrated"
    );
}

#[test]
fn inventory_geometry_follows_the_public_plot_coordinates() {
    let dir = scratch("plots");
    let scenario = report(&[
        "regional-landscape",
        "--region",
        "VT",
        "--years",
        "2",
        "--with-disturbances",
    ]);
    let locations = scenario["cohort_landscape"]["inventory_plots"]
        .as_array()
        .unwrap();
    assert_eq!(locations.len(), 293);
    let file = dir.join("vt.json");
    std::fs::write(&file, serde_json::to_vec(&scenario).unwrap()).unwrap();
    let output = report(&[
        "landscape-replicates",
        file.to_str().unwrap(),
        "--seeds",
        "2",
    ]);
    let features = output["inventory_geojson"]["features"].as_array().unwrap();
    assert_eq!(features.len(), locations.len());
    for (p, f) in locations.iter().zip(features) {
        assert_eq!(p["plot_id"], f["properties"]["plot_id"]);
        assert_eq!(
            f["geometry"]["coordinates"],
            json!([p["longitude_deg"], p["latitude_deg"]])
        );
        assert!(f["properties"]["mean_aboveground_mg_c_ha"].is_number());
    }
    let mut bad = scenario;
    bad["landscape_fire"]["max_fire_cells"] = json!(2);
    assert!(Run::from_json(&serde_json::to_vec(&bad).unwrap()).is_err());
}
