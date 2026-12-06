use ecosim::{
    Metres, Result, Tick,
    living::{
        COHORT_PRODUCTION_MODEL, CohortLandscapeConfig, LandscapeGrid, LandscapeLayout,
        LandscapeSoilClass, LandscapeSpecies, ProceduralCohortSpec, ProceduralCommunity,
        ProcessClock, REGENERATION_BANK_MODEL, Run, SECONDS_PER_YEAR,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

fn sample_species() -> Vec<LandscapeSpecies> {
    let native = Run::from_json(include_bytes!("../../../data/native-seedlings.json")).unwrap();
    let p0 = &native.leaf_profiles()[0]; // Trema micranthum (pioneer)
    let p1 = &native.leaf_profiles()[1]; // Cariniana estrellensis (late-successional)
    vec![
        LandscapeSpecies {
            taxon: p0.taxon.clone(),
            provenance: p0.source.clone(),
            leaf_response: p0.response().unwrap(),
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
            max_age_years: 40,
            annual_background_mortality: 0.03,
            maturity_age_years: 5,
            shade_tolerance: 0.25,
            dispersal_radius_cells: 2,
            seed_mol_c: 0.05,
            max_recruits_per_cell: 50,
        },
        LandscapeSpecies {
            taxon: p1.taxon.clone(),
            provenance: p1.source.clone(),
            leaf_response: p1.response().unwrap(),
            leaf_m2_per_mol_leaf_c: 2.0,
            light_extinction_k: 0.5,
            water_m3_per_mol_gross_c: 0.012,
            growth_fraction: 0.65,
            leaf_allocation: 0.25,
            root_allocation: 0.30,
            wood_maintenance_per_year: 0.04,
            root_maintenance_per_year: 0.08,
            construction_yield: 0.75,
            leaf_turnover_per_year: 0.30,
            max_age_years: 160,
            annual_background_mortality: 0.01,
            maturity_age_years: 20,
            shade_tolerance: 0.85,
            dispersal_radius_cells: 2,
            seed_mol_c: 0.12,
            max_recruits_per_cell: 30,
        },
    ]
}

fn landscape_config(cols: u32, rows: u32, step_seconds: i64, seed: u64) -> CohortLandscapeConfig {
    CohortLandscapeConfig {
        inventory_plots: vec![],
        gap_fraction: None,
        model: COHORT_PRODUCTION_MODEL.into(),
        provenance: "Synthetic test landscape from Londrina leaf curves and repo soils.".into(),
        grid: LandscapeGrid {
            columns: cols,
            rows,
            width_m: Metres(100.0),
        },
        step_seconds,
        seed,
        litter_decay_per_year: 0.0027 * 365.0,
        dead_wood_decay_per_year: 0.05,
        soil_classes: vec![
            LandscapeSoilClass {
                name: "Shallow forest".into(),
                provenance: "data/mapped-forest.json".into(),
                capacity_m: 0.03,
                initial_water_m: 0.015,
                fertility: None,
                texture: None,
            },
            LandscapeSoilClass {
                name: "Silty root zone".into(),
                provenance: "data/soil-extraction-example.json".into(),
                capacity_m: 0.256,
                initial_water_m: 0.201,
                fertility: None,
                texture: None,
            },
        ],
        species: sample_species(),
        layout: LandscapeLayout::Procedural {
            soil_weights: vec![0.4, 0.6],
            communities: vec![ProceduralCommunity {
                weight: 1.0,
                cohorts: vec![
                    ProceduralCohortSpec {
                        species: 0,
                        age_years: 10,
                        stems: 200,
                        leaf_mol_c: 6_000.0,
                        wood_mol_c: 50_000.0,
                        root_mol_c: 15_000.0,
                        reserve_mol_c: 5_000.0,
                    },
                    ProceduralCohortSpec {
                        species: 1,
                        age_years: 30,
                        stems: 100,
                        leaf_mol_c: 8_000.0,
                        wood_mol_c: 140_000.0,
                        root_mol_c: 35_000.0,
                        reserve_mol_c: 10_000.0,
                    },
                ],
            }],
        },
        binomial_mortality: false,
        regeneration: None,
        terrain: None,
    }
}

fn pure_landscape_scenario(
    cols: u32,
    rows: u32,
    years: u32,
    step_years: u32,
    seed: u64,
) -> Vec<u8> {
    let step_seconds = i64::from(step_years) * SECONDS_PER_YEAR;
    let start = 1_704_067_200_i64;
    let n_steps = years / step_years;
    let forcing: Vec<Value> = (0..n_steps)
        .map(|i| {
            let t0 = start + i64::from(i) * step_seconds;
            json!({
                "start": t0,
                "end": t0 + step_seconds,
                "direct_normal_ppfd": 700.0,
                "diffuse_horizontal_ppfd": 120.0,
                "rain_m": 1.45 * f64::from(step_years),
                "wind_east_m_s": 1.0,
                "wind_north_m_s": -0.5
            })
        })
        .collect();
    serde_json::to_vec(&json!({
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
        "cohort_landscape": landscape_config(cols, rows, step_seconds, seed)
    }))
    .unwrap()
}

#[test]
fn yearly_cohort_landscape_conserves_carbon_water_stems_and_replays() -> Result<()> {
    let bytes = pure_landscape_scenario(20, 20, 50, 1, 7);
    let mut run = Run::from_json(&bytes)?;

    // Registered on the unified process bus alongside core hydrology and canopy-growth processes.
    let descs = run.process_descriptors();
    let cohort_desc = descs
        .iter()
        .find(|d| d.id == COHORT_PRODUCTION_MODEL)
        .expect("cohort landscape process registered");
    assert_eq!(
        cohort_desc.clock,
        ProcessClock::Interval {
            seconds: SECONDS_PER_YEAR
        }
    );
    assert!(run.component_hashes().contains_key(COHORT_PRODUCTION_MODEL));

    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    run.seek(end)?;

    let closing = run.state();
    let landscape = closing.cohort_landscape.as_ref().unwrap();
    assert_eq!(landscape.ticks_executed, 50);
    assert_eq!(landscape.grid.columns, 20);
    assert_eq!(landscape.grid.rows, 20);
    assert!(closing.seed_budget.produced > 0);
    assert!(closing.seed_budget.established > 0);
    assert_eq!(closing.seed_budget.residual(&closing.seed_lots), 0);

    // Conservation residuals within tight relative limits.
    let b = &closing.budget;
    let c_scale = 1.0 + closing.stored_carbon_mol().abs() + b.assimilation_mol_c.abs();
    let w_scale = 1.0 + closing.total_soil_water_m3().abs() + b.rain_m3.abs();
    assert!(b.carbon_residual_mol_c.abs() / c_scale < 1e-10);
    assert!(b.water_residual_m3.abs() / w_scale < 1e-10);

    // PlotBalances closes across the full 50-year interval.
    let balances = run.interval_balance(start, end)?;
    let bal = &balances["balances"];
    assert!(bal["carbon_mol_c"]["residual"].as_f64().unwrap().abs() / c_scale < 1e-10);
    assert!(bal["water_m3"]["residual"].as_f64().unwrap().abs() / w_scale < 1e-10);
    assert_eq!(bal["living_stems"]["residual"].as_f64().unwrap(), 0.0);
    assert_eq!(bal["seed_count"]["residual"].as_f64().unwrap(), 0.0);

    let closing_hash = closing.hash()?;
    let cell_hash = landscape.cell_state_sha256.clone();

    // Determinism across a fresh run.
    let mut second = Run::from_json(&bytes)?;
    second.seek(end)?;
    assert_eq!(second.state().hash()?, closing_hash);
    assert_eq!(
        second
            .state()
            .cohort_landscape
            .as_ref()
            .unwrap()
            .cell_state_sha256,
        cell_hash
    );

    // Backward seek and re-advance reproduce the exact state digest.
    let mid = Tick(start.0 + 25 * SECONDS_PER_YEAR);
    run.seek(mid)?;
    assert_eq!(
        run.state()
            .cohort_landscape
            .as_ref()
            .unwrap()
            .ticks_executed,
        25
    );
    assert_eq!(run.seek(end)?.hash()?, closing_hash);

    // Archive save + strict replay reproduces exact state hash.
    let tmp = tempfile::tempdir()?;
    let archive_path = tmp.path().join("landscape.json");
    run.save(&archive_path)?;
    let replayed = Run::load(&archive_path)?;
    assert_eq!(replayed.state().hash()?, closing_hash);
    Ok(())
}

#[test]
fn multi_year_clock_and_validation_guards() -> Result<()> {
    let bytes = pure_landscape_scenario(10, 10, 50, 5, 11);
    let mut run = Run::from_json(&bytes)?;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    assert_eq!(
        run.state()
            .cohort_landscape
            .as_ref()
            .unwrap()
            .ticks_executed,
        10
    );

    // Misaligned process clock is rejected.
    let mut bad: Value = serde_json::from_slice(&bytes)?;
    bad["cohort_landscape"]["step_seconds"] = json!(SECONDS_PER_YEAR + 1);
    assert!(Run::from_json(&serde_json::to_vec(&bad)?).is_err());

    // Zero grid cells or oversized grid is rejected.
    let mut bad_grid: Value = serde_json::from_slice(&bytes)?;
    bad_grid["cohort_landscape"]["grid"]["columns"] = json!(5000);
    bad_grid["cohort_landscape"]["grid"]["rows"] = json!(5000);
    assert!(Run::from_json(&serde_json::to_vec(&bad_grid)?).is_err());
    Ok(())
}

#[test]
fn hybrid_courtyard_and_landscape_shares_arc_state_on_subdaily_steps() -> Result<()> {
    // Daily courtyard site with an explicit individual tree + yearly cohort landscape in the SAME Run.
    let start = 1_704_067_200_i64;
    let two_years = 2 * SECONDS_PER_YEAR;
    let scenario = json!({
        "model": "living-garden",
        "step_seconds": 86400,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -23.3, "longitude_deg": -51.2 },
            "grid": { "columns": 2, "rows": 2, "width_m": 10.0 },
            "capacity_m": [0.1, 0.1, 0.1, 0.1],
            "initial_water_m": [0.05, 0.05, 0.05, 0.05],
            "forcing": [{
                "start": start,
                "end": start + two_years,
                "direct_normal_ppfd": 700.0,
                "diffuse_horizontal_ppfd": 120.0,
                "rain_m": 2.9,
                "wind_east_m_s": 1.0,
                "wind_north_m_s": -0.5
            }]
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
        "plants": [{
            "id": 1,
            "form": "tree",
            "east_m": 5.0,
            "north_m": 5.0,
            "height_m": 2.0,
            "structural_mol_c": 4.0,
            "reserve_mol_c": 0.5
        }],
        "events": [],
        "cohort_landscape": landscape_config(10, 10, SECONDS_PER_YEAR, 3)
    });
    let mut run = Run::from_json(&serde_json::to_vec(&scenario)?)?;
    let origin_arc = Arc::clone(run.state().cohort_landscape.as_ref().unwrap());
    let opening_courtyard_c = run.state().plants[0].structural_mol_c;

    // Advance 364 days: courtyard plant grows daily, landscape clock has NOT fired and shares the exact same Arc!
    run.seek(Tick(start + 364 * 86400))?;
    let day364_arc = run.state().cohort_landscape.as_ref().unwrap();
    assert_eq!(day364_arc.ticks_executed, 0);
    assert!(
        Arc::ptr_eq(&origin_arc, day364_arc),
        "sub-daily steps must share cohort landscape state via Arc without cloning"
    );
    assert!(run.state().plants[0].structural_mol_c > opening_courtyard_c);

    // Advance to day 365 (year 1 boundary): landscape clock fires once.
    run.seek(Tick(start + SECONDS_PER_YEAR))?;
    let year1_arc = Arc::clone(run.state().cohort_landscape.as_ref().unwrap());
    assert_eq!(year1_arc.ticks_executed, 1);
    assert!(!Arc::ptr_eq(&origin_arc, &year1_arc));

    // Advance to day 729: still sharing year 1 Arc.
    run.seek(Tick(start + two_years - 86400))?;
    assert!(Arc::ptr_eq(
        &year1_arc,
        run.state().cohort_landscape.as_ref().unwrap()
    ));

    // Advance to year 2 end: landscape clock fires second time, unified conservation closes.
    run.seek(Tick(start + two_years))?;
    let closing = run.state();
    assert_eq!(closing.cohort_landscape.as_ref().unwrap().ticks_executed, 2);
    let b = &closing.budget;
    let c_scale = 1.0 + closing.stored_carbon_mol().abs() + b.assimilation_mol_c.abs();
    let w_scale = 1.0 + closing.total_soil_water_m3().abs() + b.rain_m3.abs();
    assert!(b.carbon_residual_mol_c.abs() / c_scale < 1e-10);
    assert!(b.water_residual_m3.abs() / w_scale < 1e-10);
    Ok(())
}

/// One 1 ha cell with one cohort, under a chosen clock version.
fn single_cell_scenario(
    model: &str,
    fertility: Option<f64>,
    wood_mol_c: f64,
    air_k: Option<f64>,
) -> Vec<u8> {
    let mut scenario: Value =
        serde_json::from_slice(&pure_landscape_scenario(1, 1, 5, 1, 3)).unwrap();
    scenario["cohort_landscape"]["model"] = json!(model);
    scenario["cohort_landscape"]["grid"] = json!({ "columns": 1, "rows": 1, "width_m": 100.0 });
    // Little water per unit of carbon, so that light and temperature set fixation, not rain.
    for species in scenario["cohort_landscape"]["species"]
        .as_array_mut()
        .unwrap()
    {
        species["water_m3_per_mol_gross_c"] = json!(0.001);
    }
    scenario["cohort_landscape"]["soil_classes"] = json!([{
        "name": "Silty root zone",
        "provenance": "data/soil-extraction-example.json",
        "capacity_m": 0.256,
        "initial_water_m": 0.201,
    }]);
    if let Some(fertility) = fertility {
        scenario["cohort_landscape"]["soil_classes"][0]["fertility"] = json!(fertility);
    }
    scenario["cohort_landscape"]["layout"] = json!({
        "kind": "explicit",
        "cell_soil_class": [0],
        "cohorts": [{
            "cell": 0,
            "species": 0,
            "age_years": 10,
            "stems": 400,
            "leaf_mol_c": 15_000.0,
            "wood_mol_c": wood_mol_c,
            "root_mol_c": 0.22 * wood_mol_c,
            "reserve_mol_c": 0.08 * wood_mol_c,
        }],
    });
    if let Some(kelvin) = air_k {
        for interval in scenario["environment"]["forcing"].as_array_mut().unwrap() {
            interval["air"] = json!({ "dry_bulb_k": kelvin, "relative_humidity": 0.7 });
        }
    }
    serde_json::to_vec(&scenario).unwrap()
}

fn closing_wood(bytes: &[u8]) -> Result<(f64, f64)> {
    let mut run = Run::from_json(bytes)?;
    let end = run.garden().end_exclusive();
    let state = run.seek(end)?;
    let wood = state.cohort_landscape.as_ref().unwrap().species_summaries[0].wood_mol_c;
    Ok((wood, state.budget.assimilation_mol_c))
}

#[test]
fn version_three_conserves_replays_and_names_itself() -> Result<()> {
    let bytes = pure_landscape_scenario(10, 10, 30, 1, 5);
    let mut run = Run::from_json(&bytes)?;
    assert!(run.component_hashes().contains_key(COHORT_PRODUCTION_MODEL));
    let end = run.garden().end_exclusive();
    let closing = run.seek(end)?.clone();
    let b = &closing.budget;
    let carbon = b.assimilation_mol_c.abs().max(1.0);
    let water = b.rain_m3.abs().max(1.0);
    assert!(b.carbon_residual_mol_c.abs() / carbon < 1e-10);
    assert!(b.water_residual_m3.abs() / water < 1e-10);
    assert_eq!(closing.seed_budget.residual(&closing.seed_lots), 0);
    assert!(closing.cohort_landscape.as_ref().unwrap().total_stems > 0);

    let mut again = Run::from_json(&bytes)?;
    assert_eq!(again.seek(end)?.hash()?, closing.hash()?);
    Ok(())
}

#[test]
fn cohort_production_grows_wood_without_a_stand_ceiling() -> Result<()> {
    let wood = 1_400.0 * 10_000.0;
    let (closing, _) = closing_wood(&single_cell_scenario(
        COHORT_PRODUCTION_MODEL,
        None,
        wood,
        None,
    ))?;
    assert!(
        closing > wood,
        "cohort-landscape-clock has no stand wood ceiling: {closing} vs {wood}"
    );
    Ok(())
}

#[test]
fn fertility_scales_production_and_rejects_unknown_or_invalid_inputs() -> Result<()> {
    let wood = 400.0 * 10_000.0;
    let run = |fertility| {
        closing_wood(&single_cell_scenario(
            COHORT_PRODUCTION_MODEL,
            fertility,
            wood,
            None,
        ))
    };
    let (full, fixed_full) = run(None)?;
    let (stated, fixed_stated) = run(Some(1.0))?;
    let (poor, fixed_poor) = run(Some(0.4))?;
    assert_eq!(full, stated);
    assert_eq!(fixed_full, fixed_stated);
    assert!(fixed_poor < 0.6 * fixed_full);
    assert!(poor < full);

    for bad in [0.0, -0.5, 2.5] {
        let bytes = single_cell_scenario(COHORT_PRODUCTION_MODEL, Some(bad), wood, None);
        assert!(
            Run::from_json(&bytes).is_err(),
            "fertility {bad} is rejected"
        );
    }
    let old = single_cell_scenario("unknown-cohort-clock", None, wood, None);
    assert!(
        Run::from_json(&old).is_err(),
        "unknown cohort clock must be rejected"
    );
    Ok(())
}

#[test]
fn cohort_clock_fixes_nothing_in_a_cold_year() -> Result<()> {
    let wood = 400.0 * 10_000.0;
    let run = |kelvin| {
        closing_wood(&single_cell_scenario(
            COHORT_PRODUCTION_MODEL,
            None,
            wood,
            Some(kelvin),
        ))
    };
    let (_, cold) = run(277.15)?;
    let (_, cool) = run(281.15)?;
    let (_, warm) = run(293.15)?;
    assert_eq!(cold, 0.0, "4 C is below the cold limit");
    assert!(
        cool > 0.0 && cool < warm,
        "8 C is half way to the unlimited rate"
    );
    Ok(())
}

/// One cell with a seedling bank: 2,000 seedlings of the stand's species.
fn seedling_bank_scenario(wood_mol_c: f64, air_k: Option<f64>) -> Value {
    let mut scenario: Value = serde_json::from_slice(&single_cell_scenario(
        COHORT_PRODUCTION_MODEL,
        Some(0.8),
        wood_mol_c,
        air_k,
    ))
    .unwrap();
    let species = scenario["cohort_landscape"]["species"]
        .as_array()
        .unwrap()
        .len();
    let rates = json!({
        "seedlings_per_ha_year": 300.0,
        "annual_seedling_mortality": 0.05,
        "annual_graduation": 0.05,
        "recruit_mol_c": 60.0,
    });
    scenario["cohort_landscape"]["regeneration"] = json!({
        "model": REGENERATION_BANK_MODEL,
        "provenance": "Synthetic test rates.",
        "species": vec![rates; species],
        "light_exponent": 1.0,
        "initial_seedlings": [{ "cell": 0, "species": 0, "stems": 2000 }],
    });
    scenario
}

#[test]
fn seedling_bank_conserves_replays_and_counts_its_graduates() -> Result<()> {
    let bytes = serde_json::to_vec(&seedling_bank_scenario(400_000.0, None))?;
    let mut run = Run::from_json(&bytes)?;
    assert!(run.component_hashes().contains_key(REGENERATION_BANK_MODEL));
    let opening = run.state().cohort_landscape.clone().unwrap();
    assert_eq!(opening.cell_seedlings(0)[0], 2000);
    assert_eq!(opening.total_seedlings, 2000);
    let end = run.garden().end_exclusive();
    let closing = run.seek(end)?.clone();
    let b = &closing.budget;
    assert!(b.carbon_residual_mol_c.abs() / b.assimilation_mol_c.abs().max(1.0) < 1e-10);
    assert!(b.water_residual_m3.abs() / b.rain_m3.abs().max(1.0) < 1e-10);
    assert_eq!(closing.seed_budget.residual(&closing.seed_lots), 0);

    let landscape = closing.cohort_landscape.as_ref().unwrap();
    let graduated: u64 = landscape
        .cell_graduated(0)
        .iter()
        .map(|&n| u64::from(n))
        .sum();
    assert!(graduated > 0, "no seedling reached the tally size");
    // The process interface checks the stem ledger each tick; here, only that no stem
    // appears from nowhere.
    assert!(landscape.total_stems <= 400 + graduated);
    assert!(landscape.total_seedlings < 2000 + 5 * 300);

    let mut again = Run::from_json(&bytes)?;
    assert_eq!(again.seek(end)?.hash()?, closing.hash()?);
    Ok(())
}

#[test]
fn seedlings_graduate_faster_under_an_open_canopy_and_not_in_a_cold_year() -> Result<()> {
    let graduates = |scenario: Value| -> Result<u64> {
        let mut run = Run::from_json(&serde_json::to_vec(&scenario)?)?;
        let end = run.garden().end_exclusive();
        let state = run.seek(end)?;
        let landscape = state.cohort_landscape.as_ref().unwrap();
        Ok(landscape
            .cell_graduated(0)
            .iter()
            .map(|&n| u64::from(n))
            .sum())
    };
    // Make the species light-demanding so the forest floor decides.
    let demanding = |mut scenario: Value| {
        for species in scenario["cohort_landscape"]["species"]
            .as_array_mut()
            .unwrap()
        {
            species["shade_tolerance"] = json!(0.1);
        }
        scenario
    };
    let mut open = demanding(seedling_bank_scenario(40_000.0, None));
    open["cohort_landscape"]["layout"]["cohorts"][0]["leaf_mol_c"] = json!(1_500.0);
    let closed = demanding(seedling_bank_scenario(400_000.0, None));
    let (in_open, in_closed) = (graduates(open)?, graduates(closed)?);
    assert!(
        in_open > 2 * in_closed,
        "open {in_open} against closed {in_closed}"
    );
    // At 2 °C all year nothing is warm enough to grow or to establish.
    assert_eq!(
        graduates(seedling_bank_scenario(400_000.0, Some(275.15)))?,
        0
    );
    Ok(())
}

#[test]
fn seedling_bank_validates_clock_and_rates() {
    let rejected = |scenario: &Value| {
        matches!(
            Run::from_json(&serde_json::to_vec(scenario).unwrap()),
            Err(ecosim::Error::Invalid("cohort landscape regeneration"))
        )
    };
    let good = seedling_bank_scenario(400_000.0, None);
    assert!(Run::from_json(&serde_json::to_vec(&good).unwrap()).is_ok());

    let mut old_clock = good.clone();
    old_clock["cohort_landscape"]["model"] = json!("unknown-cohort-clock");
    old_clock["cohort_landscape"]["soil_classes"][0]
        .as_object_mut()
        .unwrap()
        .remove("fertility");
    assert!(Run::from_json(&serde_json::to_vec(&old_clock).unwrap()).is_err());

    for (field, bad) in [
        ("annual_seedling_mortality", 1.5),
        ("annual_graduation", -0.1),
        ("recruit_mol_c", 0.0),
        ("seedlings_per_ha_year", -1.0),
    ] {
        let mut scenario = good.clone();
        scenario["cohort_landscape"]["regeneration"]["species"][0][field] = json!(bad);
        assert!(rejected(&scenario), "{field} = {bad} was accepted");
    }
    let mut short = good.clone();
    short["cohort_landscape"]["regeneration"]["species"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(rejected(&short));
    let mut outside = good.clone();
    outside["cohort_landscape"]["regeneration"]["initial_seedlings"][0]["cell"] = json!(7);
    assert!(rejected(&outside));
    let mut wrong_name = good;
    wrong_name["cohort_landscape"]["regeneration"]["model"] = json!("unknown-regeneration-bank");
    assert!(rejected(&wrong_name));
}

#[test]
fn landscape_terrain_routes_watershed_runoff_applies_lapse_cooling_and_conserves_water()
-> Result<()> {
    // 6 × 2 grid (12 cells, 7 × 3 = 21 vertices): steep 1,200 m east-to-west ridge-to-valley slope
    // under cool montane air (10 °C at mean elevation -> ~14 °C in valley, ~6 °C on high ridge).
    let cols = 6usize;
    let rows = 2usize;
    let raw = pure_landscape_scenario(cols as u32, rows as u32, 3, 1, 1);
    let mut scenario: Value = serde_json::from_slice(&raw).unwrap();
    // Use moderate rainfall & tight soil capacity so ridges spill saturation excess into valley cells.
    scenario["cohort_landscape"]["soil_classes"] = json!([{
        "name": "Montane Loam",
        "provenance": "landscape terrain physics test",
        "capacity_m": 0.08,
        "initial_water_m": 0.04,
        "fertility": 1.0,
    }]);
    let mut cohorts = Vec::new();
    for cell in 0..(cols * rows) {
        cohorts.push(json!({
            "cell": cell,
            "species": 1,
            "age_years": 30,
            "stems": 200,
            "leaf_mol_c": 40_000.0,
            "wood_mol_c": 1_200_000.0,
            "root_mol_c": 260_000.0,
            "reserve_mol_c": 80_000.0,
        }));
    }
    scenario["cohort_landscape"]["layout"] = json!({
        "kind": "explicit",
        "cell_soil_class": vec![0; cols * rows],
        "cohorts": cohorts,
    });
    // Annual forcing intervals: 1.45 m/yr rain spills above 0.08 m capacity on ridges;
    // 283.15 K (10 C) at mean elevation puts valley at ~13.3 C (warm) and ridge at ~6.7 C (cold-limited).
    for interval in scenario["environment"]["forcing"].as_array_mut().unwrap() {
        interval["rain_m"] = json!(1.45);
        interval["air"] = json!({ "dry_bulb_k": 283.15, "relative_humidity": 0.72 });
    }
    let mut verts = Vec::with_capacity((cols + 1) * (rows + 1));
    for _r in 0..=rows {
        for c in 0..=cols {
            // West (col 0) = 0 m valley floor; East (col 6) = 1,200 m high ridge.
            verts.push(c as f64 * 200.0);
        }
    }
    scenario["cohort_landscape"]["terrain"] = json!({
        "vertex_up_m": verts,
        "lapse_rate_c_per_km": 6.5,
        "surface_runoff_fraction": 0.80,
    });

    let bytes = serde_json::to_vec(&scenario).unwrap();
    let mut run = Run::from_json(&bytes)?;
    assert!(run.has_topographic_runoff());
    let end = run.garden().end_exclusive();
    let closing = run.seek(end)?.clone();

    // Exact carbon & water conservation under routed watershed runoff.
    let b = &closing.budget;
    let carbon = b.assimilation_mol_c.abs().max(1.0);
    let water = b.rain_m3.abs().max(1.0);
    assert!(
        b.carbon_residual_mol_c.abs() / carbon < 1e-10,
        "carbon residual too large: {}",
        b.carbon_residual_mol_c
    );
    assert!(
        b.water_residual_m3.abs() / water < 1e-10,
        "water residual too large: {}",
        b.water_residual_m3
    );

    let ls = closing.cohort_landscape.as_ref().unwrap();
    let valley_cell = 0usize; // ~100 m elevation, warmer + receives downslope run-on
    let ridge_cell = cols - 1; // ~1,100 m elevation, ~6.5 C cooler + sheds runoff downslope
    let valley_wood: f64 = ls
        .cell_cohorts(valley_cell)
        .iter()
        .map(|c| c.wood_mol_c)
        .sum();
    let ridge_wood: f64 = ls
        .cell_cohorts(ridge_cell)
        .iter()
        .map(|c| c.wood_mol_c)
        .sum();
    assert!(
        valley_wood > ridge_wood + 1_000.0,
        "warm/moist valley ({valley_wood:.0}) should outgrow cold high ridge ({ridge_wood:.0})"
    );

    // Isolate pure watershed runoff routing at uniform warm temperature (293.15 K, zero lapse):
    // with runoff enabled, ridges shed saturation excess into valley cells, reducing total basin
    // drainage loss and increasing valley water/growth vs identical slope with runoff = 0.
    let mut warm_routed = scenario.clone();
    for interval in warm_routed["environment"]["forcing"]
        .as_array_mut()
        .unwrap()
    {
        interval["rain_m"] = json!(1.45);
        interval["air"] = json!({ "dry_bulb_k": 293.15, "relative_humidity": 0.72 });
    }
    warm_routed["cohort_landscape"]["terrain"]["lapse_rate_c_per_km"] = json!(0.0);
    warm_routed["cohort_landscape"]["soil_classes"] = json!([
        {
            "name": "Shallow Ridge Soil",
            "provenance": "landscape runoff test",
            "capacity_m": 0.04,
            "initial_water_m": 0.02,
            "fertility": 1.0,
        },
        {
            "name": "Deep Valley Alluvium",
            "provenance": "landscape runoff test",
            "capacity_m": 0.25,
            "initial_water_m": 0.04,
            "fertility": 1.0,
        }
    ]);
    let mut soil_map = vec![0u16; cols * rows];
    for r in 0..rows {
        soil_map[r * cols] = 1; // West valley floor has deep alluvial storage
    }
    warm_routed["cohort_landscape"]["layout"]["cell_soil_class"] = json!(soil_map);
    let mut warm_flat_runoff = warm_routed.clone();
    warm_flat_runoff["cohort_landscape"]["terrain"]["surface_runoff_fraction"] = json!(0.0);

    let mut r_routed = Run::from_json(&serde_json::to_vec(&warm_routed).unwrap())?;
    let end_r = r_routed.garden().end_exclusive();
    let s_routed = r_routed.seek(end_r)?.clone();
    let mut r_none = Run::from_json(&serde_json::to_vec(&warm_flat_runoff).unwrap())?;
    let s_none = r_none.seek(end_r)?.clone();
    assert!(
        s_routed.budget.water_residual_m3.abs() / s_routed.budget.rain_m3.max(1.0) < 1e-10,
        "routed water residual too large: {}",
        s_routed.budget.water_residual_m3
    );
    let routed_valley_wood: f64 = s_routed
        .cohort_landscape
        .as_ref()
        .unwrap()
        .cell_cohorts(valley_cell)
        .iter()
        .map(|c| c.wood_mol_c)
        .sum();
    let none_valley_wood: f64 = s_none
        .cohort_landscape
        .as_ref()
        .unwrap()
        .cell_cohorts(valley_cell)
        .iter()
        .map(|c| c.wood_mol_c)
        .sum();
    assert!(
        s_routed.budget.drainage_m3 < s_none.budget.drainage_m3
            && routed_valley_wood > none_valley_wood,
        "downslope run-on should retain more watershed water (drainage {:.1} < {:.1}) and boost valley wood ({:.0} > {:.0})",
        s_routed.budget.drainage_m3,
        s_none.budget.drainage_m3,
        routed_valley_wood,
        none_valley_wood
    );

    // Determinism across independent replay.
    let mut again = Run::from_json(&bytes)?;
    assert_eq!(again.seek(end)?.hash()?, closing.hash()?);

    // Invalid terrain vertex count or lapse rate must be rejected.
    let mut bad = scenario.clone();
    bad["cohort_landscape"]["terrain"]["vertex_up_m"] = json!([0.0, 1.0]);
    assert!(Run::from_json(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad_lapse = scenario;
    bad_lapse["cohort_landscape"]["terrain"]["lapse_rate_c_per_km"] = json!(25.0);
    assert!(Run::from_json(&serde_json::to_vec(&bad_lapse).unwrap()).is_err());
    Ok(())
}
