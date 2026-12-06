//! Synthetic 100,000 ha × 200 yr multi-clock cohort landscape builder and benchmark (B1).
//!
//! Uses species leaf curves from `data/native-seedlings.json` and soil profiles from
//! `data/mapped-forest.json`, `data/layered.json`, and `data/soil-extraction-example.json`.
use ecosim::{
    Metres, Tick,
    living::{
        COHORT_PRODUCTION_MODEL, CohortLandscapeConfig, LandscapeGrid, LandscapeLayout,
        LandscapeSoilClass, LandscapeSpecies, ProceduralCohortSpec, ProceduralCommunity, Run,
        SECONDS_PER_YEAR,
    },
};
use serde_json::json;
use std::{path::Path, time::Instant};

pub(crate) struct Options {
    pub gap_fraction: f64,
    pub columns: u32,
    pub rows: u32,
    pub years: u32,
    pub step_years: u32,
    pub seed: u64,
    pub emit_scenario: bool,
    pub archive_path: Option<String>,
    /// Fertility rating applied to every soil class.
    pub fertility: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gap_fraction: 0.05,
            columns: 400,
            rows: 250,
            years: 200,
            step_years: 1,
            seed: 1,
            emit_scenario: false,
            archive_path: None,
            fertility: None,
        }
    }
}

pub(crate) fn parse_args(args: &[String]) -> Result<Options, Box<dyn std::error::Error>> {
    let mut opts = Options::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--gap-fraction" => {
                opts.gap_fraction = args.get(i + 1).ok_or("missing gap fraction")?.parse()?;
                i += 2;
            }
            "--scenario" => {
                opts.emit_scenario = true;
                i += 1;
            }
            "--columns" => {
                opts.columns = args.get(i + 1).ok_or("missing --columns value")?.parse()?;
                i += 2;
            }
            "--rows" => {
                opts.rows = args.get(i + 1).ok_or("missing --rows value")?.parse()?;
                i += 2;
            }
            "--years" => {
                opts.years = args.get(i + 1).ok_or("missing --years value")?.parse()?;
                i += 2;
            }
            "--step-years" => {
                opts.step_years = args
                    .get(i + 1)
                    .ok_or("missing --step-years value")?
                    .parse()?;
                i += 2;
            }
            "--seed" => {
                opts.seed = args.get(i + 1).ok_or("missing --seed value")?.parse()?;
                i += 2;
            }
            "--fertility" => {
                opts.fertility = Some(
                    args.get(i + 1)
                        .ok_or("missing --fertility value")?
                        .parse()?,
                );
                i += 2;
            }
            "--archive" => {
                opts.archive_path = Some(args.get(i + 1).ok_or("missing --archive path")?.clone());
                i += 2;
            }
            other => return Err(format!("unknown landscape-clock option: {other}").into()),
        }
    }
    if !(0.0..1.0).contains(&opts.gap_fraction) {
        return Err("--gap-fraction must be in [0,1)".into());
    }
    if opts.years == 0 || opts.step_years == 0 || !opts.years.is_multiple_of(opts.step_years) {
        return Err("--years must be positive and divisible by --step-years".into());
    }
    Ok(opts)
}

pub(crate) fn build_scenario(opts: &Options) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let native = Run::from_json(crate::species::NATIVE)?;
    let profiles = native.leaf_profiles();
    if profiles.len() < 7 {
        return Err(
            "expected 7 published Londrina species profiles in native-seedlings.json".into(),
        );
    }

    // Successional guilds mapped onto the 7 published Londrina species in data/native-seedlings.json:
    // Pioneers (fast, short-lived, light-demanding): Trema (0), Cecropia (2), Heliocarpus (5)
    // Mid-successional: Dahlstedtia (6)
    // Shade-tolerant late-successional (long-lived): Cariniana (1), Cabralea (3), Trichilia (4)
    let trait_table: [(u16, f64, u16, f64, u16, f64, u32); 7] = [
        // (max_age, bg_mort, maturity_age, shade_tol, disp_radius, seed_mol_c, max_recruits)
        (45, 0.025, 5, 0.20, 3, 0.05, 80),   // 0: Trema micranthum
        (180, 0.008, 25, 0.80, 2, 0.15, 30), // 1: Cariniana estrellensis
        (50, 0.024, 5, 0.15, 3, 0.05, 90),   // 2: Cecropia pachystachya
        (160, 0.010, 20, 0.78, 2, 0.12, 35), // 3: Cabralea canjerana
        (140, 0.011, 15, 0.90, 1, 0.10, 40), // 4: Trichilia elegans
        (60, 0.020, 8, 0.30, 3, 0.06, 70),   // 5: Heliocarpus americanus
        (110, 0.014, 15, 0.55, 2, 0.10, 45), // 6: Dahlstedtia muehlbergiana
    ];

    let mut species = Vec::with_capacity(7);
    for (i, profile) in profiles.iter().take(7).enumerate() {
        let (max_age, bg_mort, mat_age, shade_tol, radius, seed_c, max_rec) = trait_table[i];
        let leaf_response = profile.response()?;
        species.push(LandscapeSpecies {
            taxon: profile.taxon.clone(),
            provenance: format!(
                "Leaf curve from data/native-seedlings.json ({}); synthetic landscape longevity/dispersal traits for Horizon 1 B1.",
                profile.source
            ),
            leaf_response,
            leaf_m2_per_mol_leaf_c: 2.0,
            light_extinction_k: 0.5,
            water_m3_per_mol_gross_c: 0.012,
            growth_fraction: 0.65,
            leaf_allocation: 0.25,
            root_allocation: 0.30,
            wood_maintenance_per_year: 0.04,
            root_maintenance_per_year: 0.08,
            construction_yield: 0.75,
            leaf_turnover_per_year: 0.35,
            max_age_years: max_age,
            annual_background_mortality: bg_mort,
            maturity_age_years: mat_age,
            shade_tolerance: shade_tol,
            dispersal_radius_cells: radius,
            seed_mol_c: seed_c,
            max_recruits_per_cell: max_rec,
        });
    }

    let soil_classes = vec![
        LandscapeSoilClass {
            name: "Shallow forest profile".into(),
            provenance: "Depth sum (0.01 + 0.02 m) from data/mapped-forest.json.".into(),
            capacity_m: 0.03,
            initial_water_m: 0.015,
            fertility: opts.fertility,
            texture: None,
        },
        LandscapeSoilClass {
            name: "Moderate layered loam".into(),
            provenance: "Layered profile scale from data/layered.json (0.06 m storage).".into(),
            capacity_m: 0.06,
            initial_water_m: 0.03,
            fertility: opts.fertility,
            texture: None,
        },
        LandscapeSoilClass {
            name: "Deep silty root zone".into(),
            provenance: "FAO-56 ch. 8 example 37 silty soil profile from data/soil-extraction-example.json (0.256 m storage).".into(),
            capacity_m: 0.256,
            initial_water_m: 0.201,
            fertility: opts.fertility,
            texture: None,
        },
    ];

    let communities = vec![
        ProceduralCommunity {
            weight: 0.35,
            cohorts: vec![
                ProceduralCohortSpec {
                    species: 0, // Trema pioneer
                    age_years: 10,
                    stems: 320,
                    leaf_mol_c: 8_000.0,
                    wood_mol_c: 64_000.0,
                    root_mol_c: 18_000.0,
                    reserve_mol_c: 6_000.0,
                },
                ProceduralCohortSpec {
                    species: 1, // Cariniana late-successional
                    age_years: 40,
                    stems: 140,
                    leaf_mol_c: 10_000.0,
                    wood_mol_c: 180_000.0,
                    root_mol_c: 45_000.0,
                    reserve_mol_c: 12_000.0,
                },
                ProceduralCohortSpec {
                    species: 4, // Trichilia understory
                    age_years: 15,
                    stems: 260,
                    leaf_mol_c: 5_000.0,
                    wood_mol_c: 28_000.0,
                    root_mol_c: 10_000.0,
                    reserve_mol_c: 4_000.0,
                },
            ],
        },
        ProceduralCommunity {
            weight: 0.35,
            cohorts: vec![
                ProceduralCohortSpec {
                    species: 2, // Cecropia pioneer
                    age_years: 12,
                    stems: 280,
                    leaf_mol_c: 9_000.0,
                    wood_mol_c: 58_000.0,
                    root_mol_c: 16_000.0,
                    reserve_mol_c: 7_000.0,
                },
                ProceduralCohortSpec {
                    species: 3, // Cabralea late-successional
                    age_years: 55,
                    stems: 110,
                    leaf_mol_c: 11_000.0,
                    wood_mol_c: 210_000.0,
                    root_mol_c: 50_000.0,
                    reserve_mol_c: 14_000.0,
                },
                ProceduralCohortSpec {
                    species: 6, // Dahlstedtia mid-successional
                    age_years: 25,
                    stems: 180,
                    leaf_mol_c: 7_500.0,
                    wood_mol_c: 90_000.0,
                    root_mol_c: 24_000.0,
                    reserve_mol_c: 8_000.0,
                },
            ],
        },
        ProceduralCommunity {
            weight: 0.30,
            cohorts: vec![
                ProceduralCohortSpec {
                    species: 5, // Heliocarpus
                    age_years: 18,
                    stems: 240,
                    leaf_mol_c: 8_500.0,
                    wood_mol_c: 72_000.0,
                    root_mol_c: 20_000.0,
                    reserve_mol_c: 7_500.0,
                },
                ProceduralCohortSpec {
                    species: 1, // Cariniana
                    age_years: 65,
                    stems: 95,
                    leaf_mol_c: 10_500.0,
                    wood_mol_c: 230_000.0,
                    root_mol_c: 55_000.0,
                    reserve_mol_c: 15_000.0,
                },
                ProceduralCohortSpec {
                    species: 4, // Trichilia
                    age_years: 22,
                    stems: 220,
                    leaf_mol_c: 5_500.0,
                    wood_mol_c: 34_000.0,
                    root_mol_c: 12_000.0,
                    reserve_mol_c: 4_500.0,
                },
                ProceduralCohortSpec {
                    species: 6, // Dahlstedtia
                    age_years: 30,
                    stems: 130,
                    leaf_mol_c: 7_000.0,
                    wood_mol_c: 105_000.0,
                    root_mol_c: 28_000.0,
                    reserve_mol_c: 8_500.0,
                },
            ],
        },
    ];

    let step_seconds = i64::from(opts.step_years) * SECONDS_PER_YEAR;
    let start_s = 1_704_067_200_i64; // 2024-01-01T00:00:00Z
    let n_steps = opts.years / opts.step_years;
    let mut forcing = Vec::with_capacity(n_steps as usize);
    for step in 0..n_steps {
        let t0 = start_s + i64::from(step) * step_seconds;
        let t1 = t0 + step_seconds;
        // Mild deterministic interannual rainfall oscillation around 1.45 m/yr (Londrina/subtropical).
        let annual_rain = 1.45 + 0.20 * ((f64::from(step) * 0.7).sin());
        forcing.push(json!({
            "start": t0,
            "end": t1,
            "direct_normal_ppfd": 700.0,
            "diffuse_horizontal_ppfd": 120.0,
            "rain_m": annual_rain * f64::from(opts.step_years),
            "wind_east_m_s": 1.0,
            "wind_north_m_s": -0.5
        }));
    }

    let cohort_landscape = CohortLandscapeConfig {
        inventory_plots:vec![],gap_fraction:Some(opts.gap_fraction),
        model: COHORT_PRODUCTION_MODEL.into(),
        provenance: "Horizon 1 B1 synthetic landscape built from Londrina species in data/native-seedlings.json and repository soil profiles. Gap fraction is a stated synthetic opportunity for seed establishment.".into(),
        grid: LandscapeGrid {
            columns: opts.columns,
            rows: opts.rows,
            width_m: Metres(100.0),
        },
        step_seconds,
        seed: opts.seed,
        litter_decay_per_year: 0.0027 * 365.0, // data/leaf-litter.json rate expressed per year
        dead_wood_decay_per_year: 0.05,
        soil_classes,
        species,
        layout: LandscapeLayout::Procedural {
            soil_weights: vec![0.25, 0.40, 0.35],
            communities,
        },
        binomial_mortality: false,
        regeneration: None,
        terrain: None,
    };

    let scenario = json!({
        "model": "living-garden",
        "step_seconds": step_seconds,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -23.3, "longitude_deg": -51.2 },
            "grid": { "columns": 1, "rows": 1, "width_m": 100.0 },
            "capacity_m": [0.06],
            "initial_water_m": [0.03],
            "forcing": forcing
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.04,
            "gross_capacity_umol_co2_m2_s": 18.0,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 1.0
        },
        "leaf_m2_per_mol_structural_c": 0.6,
        "water_m3_per_mol_gross_c": 0.012,
        "growth_fraction": 0.65,
        "plants": [],
        "events": [],
        "cohort_landscape": cohort_landscape
    });
    Ok(serde_json::to_vec_pretty(&scenario)?)
}

pub(crate) fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let opts = parse_args(args)?;
    let bytes = build_scenario(&opts)?;
    if opts.emit_scenario {
        println!("{}", std::str::from_utf8(&bytes)?);
        return Ok(());
    }

    let t_start = Instant::now();
    let mut run = Run::from_json(&bytes)?;
    let load_ms = t_start.elapsed().as_secs_f64() * 1000.0;

    let origin_hash = run.state().hash()?;
    let opening_stems = run.state().total_living_stems();
    let end = run.garden().end_exclusive();

    let t_adv = Instant::now();
    run.seek(end)?;
    let advance_ms = t_adv.elapsed().as_secs_f64() * 1000.0;

    let closing = run.state();
    let closing_hash = closing.hash()?;
    let landscape = closing
        .cohort_landscape
        .as_ref()
        .ok_or("missing cohort landscape state")?;

    let mut replay_verified = None;
    if let Some(path) = &opts.archive_path {
        let p = Path::new(path);
        run.save(p)?;
        let replayed = Run::load(p)?;
        let replayed_hash = replayed.state().hash()?;
        if replayed_hash != closing_hash {
            return Err("archive replay state hash mismatch".into());
        }
        replay_verified = Some(true);
    }

    let total_ms = t_start.elapsed().as_secs_f64() * 1000.0;
    let b = &closing.budget;
    let carbon_scale = 1.0 + closing.stored_carbon_mol().abs() + b.assimilation_mol_c.abs();
    let water_scale = 1.0 + closing.total_soil_water_m3().abs() + b.rain_m3.abs();

    let report = json!({
        "format": "landscape-clock-benchmark",
        "grid": landscape.grid,
        "cells": u64::from(opts.columns) * u64::from(opts.rows),
        "years": opts.years,
        "step_seconds": run.step_seconds(),
        "ticks_executed": landscape.ticks_executed,
        "seed": opts.seed,
        "gap_fraction":opts.gap_fraction,
        "processes": run.process_descriptors(),
        "scenario_sha256": run.input_hash(),
        "manifest_sha256": run.manifest_hash()?,
        "opening_state_sha256": origin_hash,
        "closing_state_sha256": closing_hash,
        "closing_cell_state_sha256": landscape.cell_state_sha256,
        "replay_verified": replay_verified,
        "conservation": {
            "carbon_residual_mol_c": b.carbon_residual_mol_c,
            "relative_carbon_residual": b.carbon_residual_mol_c.abs() / carbon_scale,
            "water_residual_m3": b.water_residual_m3,
            "relative_water_residual": b.water_residual_m3.abs() / water_scale,
            "opening_stems": opening_stems,
            "closing_stems": closing.total_living_stems(),
            "seed_budget_residual": closing.seed_budget.residual(&closing.seed_lots),
            "assimilation_mol_c": b.assimilation_mol_c,
            "respiration_mol_c": b.respiration_mol_c,
            "rain_m3": b.rain_m3,
            "transpiration_m3": b.transpiration_m3,
            "drainage_m3": b.drainage_m3,
        },
        "closing_totals": {
            "live_carbon_mol_c": landscape.total_live_carbon_mol_c,
            "litter_mol_c": landscape.total_litter_mol_c,
            "dead_wood_mol_c": landscape.total_dead_wood_mol_c,
            "soil_water_m3": landscape.total_soil_water_m3,
            "species": landscape.species_summaries,
        },
        "horizon_end_utc_s": Tick(end.0),
    });

    println!("{}", crate::report_json(&report)?);
    let rss = crate::process_peak_rss_kib()
        .map(|k| format!("{k} KiB ({:.1} MiB)", k as f64 / 1024.0))
        .unwrap_or_else(|| "unknown".into());
    eprintln!(
        "landscape-clock: {} cells x {} yr (step={} yr) | load={:.1} ms advance={:.1} ms total={:.1} ms | peak_rss={}",
        u64::from(opts.columns) * u64::from(opts.rows),
        opts.years,
        opts.step_years,
        load_ms,
        advance_ms,
        total_ms,
        rss
    );
    Ok(())
}
