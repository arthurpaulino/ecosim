//! Reproducible multi-scale counterfactual case studies for Paper 1 (`papers/01-foundations/`).
//!
//! Runs three practitioner-oriented counterfactual experiments directly through `ecosim::living::Run`:
//! - Case A: Degraded sandy-soil restoration (0.0144 ha, 3 m × 3 m spacing, 3 yr, synthetic seasonal
//!   Cerrado–Atlantic Forest climate, 1,026 mm yr⁻¹) — 2×2 factorial comparing Degraded Sand vs.
//!   Nitrogen-Free Organic Amendment + Surface Mulch across Day-1 N vs. Split-Season N, with coupled
//!   nitrogen limitation and a 10× parametric sweep of `k_om`.
//! - Case B: Shaded urban courtyard microclimate (30 m × 30 m = 0.09 ha, 7-day austral-winter dry spell
//!   and Day-7 frontal shower from `data/courtyard-july.json`, Londrina 23.31° S) — Bare Soil vs.
//!   Surface Mulch vs. Mulch + Targeted Irrigation under 3D building shadows.
//! - Case C: Atlantic Forest reserve stewardship (10,000 ha, 20 × 20 cells of 25 ha, 30-yr wildfire
//!   regime across 20 paired stochastic fire seeds) — Passive Reserve vs. Central Low-Fuel Buffer
//!   Corridor + Selective Fuel Thinning vs. Periodic *Araucaria angustifolia* Enrichment Planting,
//!   separating on-site NECB from Harvested Wood Product (HWP) retention brackets.
//!
//! Outputs structured JSON to stdout. Every branch verifies strict carbon and water conservation.
//!
//! Run with: `cargo run --release --locked -p ecosim --example paper_case_studies`

use ecosim::{
    CellId, Metres, Result, Tick,
    botany::LeafResponse,
    living::{
        Action, BIOMECHANICAL_GROWTH_MODEL, CLONAL_SWARD_MODEL, COHORT_PRODUCTION_MODEL,
        CohortLandscapeConfig, Event, LANDSCAPE_FIRE_MODEL, LandscapeFireConfig, LandscapeGrid,
        LandscapeIntervention, LandscapeLayout, LandscapeSoilClass, LandscapeSpecies,
        NITROGEN_LIMITATION_MODEL, NitrogenFlow, PHYSIOLOGY_MODEL, ProceduralCohortSpec,
        ProceduralCommunity, Run, SECONDS_PER_YEAR, SOIL_QUALITY_MODEL, TWO_LEAF_CANOPY_MODEL,
    },
};
use serde_json::{Value, json};

const SECONDS_PER_DAY: i64 = 86_400;
const WILTING_CAPACITY_FRACTION: f64 = 0.45;
const SURFACE_DEPTH_M_CASE_A: f64 = 0.30;
const LOWER_CAP_M_CASE_A: f64 = 0.045;
const BASE_SURFACE_CAP_M_CASE_A: f64 = 0.030;
const K_OM_DEFAULT: f64 = 2.0e-5;
const MAX_OM_BONUS_FRAC: f64 = 0.06;

fn effective_total_capacity_mm_case_a(active_c_mol_m2: f64, k_om: f64, max_frac: f64) -> f64 {
    let bonus_m = (active_c_mol_m2 * k_om).min(max_frac * SURFACE_DEPTH_M_CASE_A);
    let surface_cap_m = (BASE_SURFACE_CAP_M_CASE_A + bonus_m).min(0.85 * SURFACE_DEPTH_M_CASE_A);
    (surface_cap_m + LOWER_CAP_M_CASE_A) * 1000.0
}

fn run_case_a_suite(k_om: f64, max_frac: f64) -> Result<Value> {
    let cols = 4_usize;
    let rows = 4_usize;
    let n = cols * rows;
    let cell_m = 3.0_f64; // 3 m × 3 m restoration planting spacing (1,111 stems ha⁻¹)
    let area_m2 = (cols * rows) as f64 * cell_m * cell_m; // 144 m² = 0.0144 ha
    let area_ha = area_m2 / 10_000.0;
    let start_s = 1_704_067_200_i64; // 2024-01-01 UTC
    let total_days = 3 * 365_i64;

    // Synthetic seasonal Cerrado–Atlantic Forest transition climate (1,026 mm/yr, interior MG):
    // convective summer storms followed by a pronounced 5-month austral-winter dry season.
    let mut forcing = Vec::with_capacity(total_days as usize);
    let mut annual_rain_mm = 0.0_f64;
    for d in 0..total_days {
        let day_of_yr = d % 365;
        let phase = 2.0 * std::f64::consts::PI * (day_of_yr as f64) / 365.0;
        let summer = phase.cos(); // Jan = +1 (wet summer), Jul = -1 (dry winter)
        let t_c = 22.0 + 4.5 * summer;
        let rh = (0.62 + 0.16 * summer).clamp(0.36, 0.86);
        let rain_m = if (115..=275).contains(&day_of_yr) {
            if day_of_yr % 35 == 10 { 0.008 } else { 0.0 }
        } else if day_of_yr % 7 == 2 {
            0.034
        } else {
            0.0
        };
        if d < 365 {
            annual_rain_mm += rain_m * 1000.0;
        }
        let direct_ppfd = 580.0 + 160.0 * summer;
        let diffuse_ppfd = 155.0 + 30.0 * summer;
        forcing.push(json!({
            "start": start_s + d * SECONDS_PER_DAY,
            "end": start_s + (d + 1) * SECONDS_PER_DAY,
            "direct_normal_ppfd": direct_ppfd,
            "diffuse_horizontal_ppfd": diffuse_ppfd,
            "rain_m": rain_m,
            "wind_east_m_s": 1.6,
            "wind_north_m_s": -0.5,
            "air": {
                "dry_bulb_k": 273.15 + t_c,
                "relative_humidity": rh
            }
        }));
    }

    // 16 planted tree saplings (1 per 3 m × 3 m cell = 1,111 stems ha⁻¹)
    let mut plants = Vec::with_capacity(n);
    for r in 0..rows {
        for c in 0..cols {
            let id = r * cols + c + 1;
            plants.push(json!({
                "id": id,
                "form": "tree",
                "east_m": (c as f64 + 0.5) * cell_m,
                "north_m": (r as f64 + 0.5) * cell_m,
                "height_m": 0.65,
                "structural_mol_c": 0.45,
                "reserve_mol_c": 0.10,
                "rooting_depth_m": 0.70
            }));
        }
    }

    let initial_cells: Vec<Value> = (0..n)
        .map(|cell| {
            json!({
                "cell": cell,
                "active_mol_c": 4.0 * cell_m * cell_m, // degraded sand: 4 mol C m⁻² (0.48 Mg C ha⁻¹)
                "organic_mg_n": (1_500.0 * cell_m * cell_m) as u64
            })
        })
        .collect();

    let scenario = json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_DAY,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -21.25, "longitude_deg": -45.00 },
            "grid": { "columns": cols, "rows": rows, "width_m": cell_m },
            "capacity_m": vec![BASE_SURFACE_CAP_M_CASE_A; n],
            "initial_water_m": vec![0.022; n],
            "forcing": forcing
        },
        "soil_profile": {
            "texture": "sand",
            "source": "Degraded sandy restoration parcel (Saxton & Rawls 2006 sand hydraulics)",
            "surface_thickness_m": SURFACE_DEPTH_M_CASE_A,
            "lower": [{
                "thickness_m": 0.45,
                "capacity_m": vec![LOWER_CAP_M_CASE_A; n],
                "initial_water_m": vec![0.028; n]
            }]
        },
        "soil_quality": {
            "model": SOIL_QUALITY_MODEL,
            "provenance": "Pedotransfer organic-matter water retention & nitrate leaching (Rawls 2003; Saxton & Rawls 2006; Di & Cameron 2002)",
            "texture": "sand",
            "organic_water_m_per_mol_c_m2": k_om,
            "max_organic_water_fraction_of_thickness": max_frac
        },
        "nitrogen_limitation": {
            "model": NITROGEN_LIMITATION_MODEL,
            "provenance": "Coupled stoichiometric root N uptake and N-limited photosynthesis for restoration counterfactual",
            "fixers": []
        },
        "clonal_sward": {
            "model": CLONAL_SWARD_MODEL,
            "provenance": "Surface mulch evaporation shield for restoration counterfactual",
            "initial_biomass_mol_c_m2": vec![0.0; n],
            "initial_mulch_mol_c_m2": vec![0.0; n]
        },
        "topsoil_turnover": {
            "model": "active-topsoil-turnover",
            "provenance": "Active topsoil carbon/nitrogen turnover coupled to soil-quality",
            "surface_depth_m": SURFACE_DEPTH_M_CASE_A,
            "per_day_at_reference": 0.00025,
            "reference_temperature_k": 293.15,
            "q10": 2.0,
            "detritus": {
                "nonwoody_per_day_at_reference": 0.0025,
                "wood_per_day_at_reference": 0.0003,
                "retained_c_fraction": 0.40
            },
            "cells": initial_cells
        },
        "leaf_response": {
            "quantum_yield_mol_co2_per_mol_photons": 0.045,
            "gross_capacity_umol_co2_m2_s": 16.5,
            "curvature": 0.75,
            "dark_respiration_umol_co2_m2_s": 0.9
        },
        "water_m3_per_mol_gross_c": 0.0025,
        "growth_fraction": 0.65,
        "canopy_model": TWO_LEAF_CANOPY_MODEL,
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
            "model": BIOMECHANICAL_GROWTH_MODEL,
            "forms": {
                "tree": {
                    "max_height_m": 18.0,
                    "max_leaf_area_m2": 65.0,
                    "height_exponent": 0.34,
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
            "model": PHYSIOLOGY_MODEL,
            "provenance": "Coupled water-energy physiology at 500 m interior Minas Gerais elevation",
            "elevation_m": 500.0
        },
        "plants": plants,
        "events": []
    });

    let bytes = serde_json::to_vec(&scenario)?;
    let root = Run::from_json(&bytes)?;

    let schedule_n_pulse = |run: &mut Run, day_offset: i64, mg_n_per_cell: u32| -> Result<()> {
        for r in 0..rows {
            for c in 0..cols {
                let seq = run.next_sequence()?;
                run.schedule(Event {
                    at: Tick(start_s + day_offset * SECONDS_PER_DAY),
                    sequence: seq,
                    action: Action::Nitrogen {
                        flow: NitrogenFlow::Apply {
                            east_m: (c as f64 + 0.5) * cell_m,
                            north_m: (r as f64 + 0.5) * cell_m,
                            mg_n: mg_n_per_cell,
                        },
                    },
                })?;
            }
        }
        Ok(())
    };

    let all_cells: Vec<u32> = (0..n as u32).collect();
    let schedule_amend_mulch = |run: &mut Run| -> Result<()> {
        let seq1 = run.next_sequence()?;
        run.schedule(Event {
            at: Tick(start_s + SECONDS_PER_DAY),
            sequence: seq1,
            action: Action::AmendSoil {
                cells: all_cells.clone(),
                organic_mol_c_per_m2: 180.0, // 21.6 Mg C ha⁻¹ (~45 Mg ha⁻¹ dry compost)
                organic_mg_n_per_m2: 0,
            },
        })?;
        let seq2 = run.next_sequence()?;
        run.schedule(Event {
            at: Tick(start_s + SECONDS_PER_DAY),
            sequence: seq2,
            action: Action::ApplyMulch {
                cells: all_cells.clone(),
                mol_c_per_m2: 120.0, // 14.4 Mg C ha⁻¹ (~3.0 kg dry mulch m⁻²)
            },
        })?;
        Ok(())
    };

    // Branch 1: Degraded sand + single Day-1 100 kg N ha⁻¹ pulse (90,000 mg N / 9 m² cell)
    let mut baseline = root.fork(Tick(start_s))?;
    schedule_n_pulse(&mut baseline, 1, 90_000)?;

    // Branch 2: Degraded sand + split-season N (4 × 25 kg N ha⁻¹ on days 1, 90, 270, 420)
    // Completes the 2×2 factorial to isolate split-N main effect from organic amendment + mulch.
    let mut baseline_split = root.fork(Tick(start_s))?;
    for day in [1_i64, 90, 270, 420] {
        schedule_n_pulse(&mut baseline_split, day, 22_500)?;
    }

    // Branch 3: Nitrogen-free organic amendment + mulch + single Day-1 100 kg N ha⁻¹ pulse
    let mut amended_day1 = root.fork(Tick(start_s))?;
    schedule_amend_mulch(&mut amended_day1)?;
    schedule_n_pulse(&mut amended_day1, 1, 90_000)?;

    // Branch 4: Nitrogen-free organic amendment + mulch + split-season N (4 × 25 kg N ha⁻¹ on days 1, 90, 270, 420)
    let mut amended_split = root.fork(Tick(start_s))?;
    schedule_amend_mulch(&mut amended_split)?;
    for day in [1_i64, 90, 270, 420] {
        schedule_n_pulse(&mut amended_split, day, 22_500)?;
    }

    let sample_series = |run: &mut Run| -> Result<Value> {
        let mut points = Vec::new();
        let mut sum_soil_mm = 0.0_f64;
        let mut sum_paw_mm = 0.0_f64;
        let mut min_dry_soil_mm = f64::INFINITY;
        let mut min_dry_paw_mm = f64::INFINITY;

        for m in (0..=36).step_by(3) {
            let day = ((m as f64) * (total_days as f64 / 36.0)).round() as i64;
            let st = run.seek(Tick(start_s + day * SECONDS_PER_DAY))?;
            let mean_h: f64 =
                st.plants.iter().map(|p| p.height_m).sum::<f64>() / st.plants.len() as f64;
            let stand_lai: f64 = st.plants.iter().map(|p| p.leaf_area_m2).sum::<f64>() / area_m2;
            let understory_par_pct = (-0.5 * stand_lai).exp() * 100.0;
            let live_c_mol: f64 = st
                .plants
                .iter()
                .map(|p| p.structural_mol_c + p.reserve_mol_c)
                .sum();
            let live_c_mg_ha = (live_c_mol * 12.011 / 1.0e6) / area_ha;
            let soil_mm = st.total_soil_water_m3() / area_m2 * 1000.0;
            let mean_active_c_m2 = st.nitrogen.as_ref().map_or(0.0, |nv| {
                nv.surface
                    .values()
                    .filter_map(|p| p.active_topsoil.as_ref())
                    .map(|t| t.active_mol_c)
                    .sum::<f64>()
                    / area_m2
            });
            let eff_cap_mm = effective_total_capacity_mm_case_a(mean_active_c_m2, k_om, max_frac);
            let wilting_mm = WILTING_CAPACITY_FRACTION * eff_cap_mm;
            let paw_mm = (soil_mm - wilting_mm).max(0.0);
            let leached_kg_ha = st
                .nitrogen
                .as_ref()
                .map_or(0.0, |nv| nv.leached_mg_n as f64)
                / 1.0e6
                / area_ha;
            let transp_mm = st.budget.transpiration_m3 / area_m2 * 1000.0;
            let evap_mm = st.budget.soil_evaporation_m3.unwrap_or(0.0) / area_m2 * 1000.0;
            let gpp_g_c_m2 = st.budget.assimilation_mol_c * 12.011 / area_m2;
            let stand_wue = if transp_mm > 1e-6 {
                gpp_g_c_m2 / transp_mm // g C m⁻² / (kg H₂O m⁻²) = g C kg⁻¹ H₂O
            } else {
                0.0
            };

            if m > 0 {
                sum_soil_mm += soil_mm;
                sum_paw_mm += paw_mm;
                if m % 12 == 6 || m % 12 == 9 {
                    min_dry_soil_mm = min_dry_soil_mm.min(soil_mm);
                    min_dry_paw_mm = min_dry_paw_mm.min(paw_mm);
                }
            }
            points.push(json!({
                "month": m,
                "mean_height_m": mean_h,
                "stand_lai": stand_lai,
                "understory_par_pct": understory_par_pct,
                "live_c_mg_ha": live_c_mg_ha,
                "soil_water_mm": soil_mm,
                "paw_mm": paw_mm,
                "effective_capacity_mm": eff_cap_mm,
                "leached_n_kg_ha": leached_kg_ha,
                "transpiration_mm": transp_mm,
                "soil_evap_mm": evap_mm,
                "stand_wue_g_c_kg_h2o": stand_wue
            }));
        }
        let closing = run.state();
        let c_scale = 1.0
            + closing.stored_carbon_mol().abs()
            + closing.budget.assimilation_mol_c.abs()
            + closing.budget.respiration_mol_c.abs()
            + closing.budget.imported_mol_c.abs();
        let w_scale = 1.0
            + closing.total_soil_water_m3().abs()
            + closing.budget.rain_m3.abs()
            + closing.budget.transpiration_m3.abs()
            + closing.budget.soil_evaporation_m3.unwrap_or(0.0).abs()
            + closing.budget.drainage_m3.abs();
        let rel_c_res = closing.budget.carbon_residual_mol_c.abs() / c_scale;
        let rel_w_res = closing.budget.water_residual_m3.abs() / w_scale;
        assert!(
            rel_c_res < 1e-11,
            "case A relative C residual: {rel_c_res:.3e}"
        );
        assert!(
            rel_w_res < 1e-11,
            "case A relative W residual: {rel_w_res:.3e}"
        );
        Ok(json!({
            "series": points,
            "time_mean_soil_water_mm": sum_soil_mm / 12.0,
            "time_mean_paw_mm": sum_paw_mm / 12.0,
            "min_dry_season_soil_water_mm": min_dry_soil_mm,
            "min_dry_season_paw_mm": min_dry_paw_mm,
            "closing_hash": closing.hash()?,
            "carbon_residual_mol_c": closing.budget.carbon_residual_mol_c,
            "relative_carbon_residual": rel_c_res,
            "water_residual_m3": closing.budget.water_residual_m3,
            "relative_water_residual": rel_w_res
        }))
    };

    Ok(json!({
        "k_om": k_om,
        "max_organic_water_fraction": max_frac,
        "area_ha": area_ha,
        "horizon_years": 3.0,
        "annual_rain_mm": annual_rain_mm,
        "baseline_degraded_sand": sample_series(&mut baseline)?,
        "baseline_degraded_sand_split_n": sample_series(&mut baseline_split)?,
        "intervention_amended_mulched_day1_n": sample_series(&mut amended_day1)?,
        "intervention_amended_mulched_split_n": sample_series(&mut amended_split)?
    }))
}

fn run_case_a_restoration() -> Result<Value> {
    // Primary run uses EcoSim's Minasny & McBratney (2018) / Rawls et al. (2003) literature
    // default (k_om = 2.0e-5 m/(mol C m⁻²), f_max = 0.06).
    let default_run = run_case_a_suite(K_OM_DEFAULT, MAX_OM_BONUS_FRAC)?;
    // Parametric sensitivity bracket spanning a conservative lower bound (1.0e-5, f_max = 0.03)
    // to a high-organic coarse-sand upper bound (1.0e-4, f_max = 0.12).
    let meta_low = run_case_a_suite(1.0e-5, 0.03)?;
    let high_sand = run_case_a_suite(1.0e-4, 0.12)?;
    Ok(json!({
        "name": "Degraded sandy-soil restoration (synthetic seasonal Cerrado–Atlantic Forest climate)",
        "k_om_default": K_OM_DEFAULT,
        "max_organic_water_fraction_default": MAX_OM_BONUS_FRAC,
        "area_ha": default_run["area_ha"],
        "horizon_years": default_run["horizon_years"],
        "annual_rain_mm": default_run["annual_rain_mm"],
        "baseline_degraded_sand": default_run["baseline_degraded_sand"],
        "baseline_degraded_sand_split_n": default_run["baseline_degraded_sand_split_n"],
        "intervention_amended_mulched_day1_n": default_run["intervention_amended_mulched_day1_n"],
        "intervention_amended_mulched_split_n": default_run["intervention_amended_mulched_split_n"],
        "sensitivity_k_om": {
            "meta_analytic_low": meta_low,
            "high_organic_sand": high_sand
        }
    }))
}

fn run_case_b_courtyard() -> Result<Value> {
    // Bundled 30 m × 30 m (0.09 ha) Londrina urban courtyard (`23.31° S`) with 3D building shadows
    // over a 7-day austral-winter dry spell terminated by a Day-7 frontal shower.
    let scene: Value = serde_json::from_slice(include_bytes!("../../../data/courtyard-july.json"))?;
    let cols = scene["environment"]["grid"]["columns"].as_u64().unwrap() as usize;
    let rows = scene["environment"]["grid"]["rows"].as_u64().unwrap() as usize;
    let width_m = scene["environment"]["grid"]["width_m"].as_f64().unwrap();
    let n = cols * rows;
    let area_m2 = n as f64 * width_m * width_m;

    let forcing_arr = scene["environment"]["forcing"].as_array().unwrap();
    let f0_start = forcing_arr[0]["start"].as_i64().unwrap();
    let mut min_t = f64::INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    let mut sum_t = 0.0_f64;
    let mut min_rh = f64::INFINITY;
    let mut max_rh = f64::NEG_INFINITY;
    let mut total_rain_mm = 0.0_f64;
    let mut step_count = 0_usize;
    for step in forcing_arr
        .iter()
        .filter(|s| s["start"].as_i64().unwrap_or(i64::MAX) < f0_start + 7 * SECONDS_PER_DAY)
    {
        if let Some(tk) = step["air"]["dry_bulb_k"].as_f64() {
            let tc = tk - 273.15;
            min_t = min_t.min(tc);
            max_t = max_t.max(tc);
            sum_t += tc;
            step_count += 1;
        }
        if let Some(rh) = step["air"]["relative_humidity"].as_f64() {
            min_rh = min_rh.min(rh * 100.0);
            max_rh = max_rh.max(rh * 100.0);
        }
        total_rain_mm += step["rain_m"].as_f64().unwrap_or(0.0) * 1000.0;
    }

    let run_courtyard_for_mulch_full =
        |mulch_full: f64| -> Result<(Value, Value, Value, f64, usize)> {
            let mut s = scene.clone();
            s["clonal_sward"] = json!({
                "model": CLONAL_SWARD_MODEL,
                "provenance": "Courtyard surface mulch counterfactual",
                "mulch_full_mol_c_m2": mulch_full,
                "initial_biomass_mol_c_m2": vec![0.0; n],
                "initial_mulch_mol_c_m2": vec![0.0; n]
            });
            let bytes = serde_json::to_vec(&s)?;
            let mut baseline = Run::from_json(&bytes)?;
            let start = baseline.garden().start();
            let end = baseline.garden().end_exclusive();
            let total_days = ((end.0 - start.0) / SECONDS_PER_DAY).min(7);

            let mut mulched = baseline.fork(start)?;
            let all_cells: Vec<u32> = (0..n as u32).collect();
            let s1 = mulched.next_sequence()?;
            mulched.schedule(Event {
                at: Tick(start.0 + 3600),
                sequence: s1,
                action: Action::ApplyMulch {
                    cells: all_cells.clone(),
                    mol_c_per_m2: 110.0,
                },
            })?;

            let mut mulched_irrigated = mulched.fork(start)?;
            let plant_cells: Vec<u32> = {
                let g = mulched_irrigated.garden().grid();
                let mut set = std::collections::BTreeSet::new();
                for p in &mulched_irrigated.state().plants {
                    if let Some(cid) = g.locate(Metres(p.east_m), Metres(p.north_m)) {
                        set.insert(cid.0);
                    }
                }
                set.into_iter().collect()
            };
            for day in [1_i64, 3, 5] {
                for &cid in &plant_cells {
                    let seq = mulched_irrigated.next_sequence()?;
                    mulched_irrigated.schedule(Event {
                        at: Tick(start.0 + day * SECONDS_PER_DAY + 10 * 3600),
                        sequence: seq,
                        action: Action::Irrigate {
                            cell: CellId(cid),
                            volume_m3: 0.04,
                        },
                    })?;
                }
            }

            let sample_courtyard = |run: &mut Run| -> Result<Value> {
                let mut points = Vec::new();
                for d in 0..=total_days {
                    let st = run.seek(Tick(start.0 + d * SECONDS_PER_DAY))?;
                    let evap_m3 = st.budget.soil_evaporation_m3.unwrap_or(0.0);
                    let transp_m3 = st.budget.transpiration_m3;
                    let total_et_m3 = evap_m3 + transp_m3;
                    let t_over_et_pct = if total_et_m3 > 1e-12 {
                        (transp_m3 / total_et_m3) * 100.0
                    } else {
                        0.0
                    };
                    let gpp_mol_c = st.budget.assimilation_mol_c;
                    let gpp_g_c_m2_day = if d > 0 {
                        (gpp_mol_c * 12.011) / (area_m2 * d as f64)
                    } else {
                        0.0
                    };
                    points.push(json!({
                        "day": d,
                        "soil_evap_m3": evap_m3,
                        "transpiration_m3": transp_m3,
                        "total_et_m3": total_et_m3,
                        "t_over_et_pct": t_over_et_pct,
                        "irrigation_m3": st.budget.irrigation_m3,
                        "soil_water_mm": st.total_soil_water_m3() / area_m2 * 1000.0,
                        "gpp_mol_c": gpp_mol_c,
                        "gpp_g_c_m2_day": gpp_g_c_m2_day
                    }));
                }
                let closing = run.state();
                let c_scale = 1.0
                    + closing.stored_carbon_mol().abs()
                    + closing.budget.assimilation_mol_c.abs()
                    + closing.budget.respiration_mol_c.abs()
                    + closing.budget.imported_mol_c.abs();
                let w_scale = 1.0
                    + closing.total_soil_water_m3().abs()
                    + closing.budget.rain_m3.abs()
                    + closing.budget.irrigation_m3.abs()
                    + closing.budget.transpiration_m3.abs()
                    + closing.budget.soil_evaporation_m3.unwrap_or(0.0).abs()
                    + closing.budget.drainage_m3.abs();
                let rel_c_res = closing.budget.carbon_residual_mol_c.abs() / c_scale;
                let rel_w_res = closing.budget.water_residual_m3.abs() / w_scale;
                assert!(
                    rel_c_res < 1e-12,
                    "case B relative C residual: {rel_c_res:.3e}"
                );
                assert!(
                    rel_w_res < 1e-12,
                    "case B relative W residual: {rel_w_res:.3e}"
                );
                Ok(json!({
                    "series": points,
                    "closing_hash": closing.hash()?,
                    "carbon_residual_mol_c": closing.budget.carbon_residual_mol_c,
                    "relative_carbon_residual": rel_c_res,
                    "water_residual_m3": closing.budget.water_residual_m3,
                    "relative_water_residual": rel_w_res
                }))
            };

            let opening_stand_lai: f64 = baseline
                .state()
                .plants
                .iter()
                .map(|p| p.leaf_area_m2)
                .sum::<f64>()
                / area_m2;
            let planted_cell_count = {
                let g = baseline.garden().grid();
                let mut set = std::collections::BTreeSet::new();
                for p in &baseline.state().plants {
                    if let Some(cid) = g.locate(Metres(p.east_m), Metres(p.north_m)) {
                        set.insert(cid.0);
                    }
                }
                set.len()
            };

            Ok((
                sample_courtyard(&mut baseline)?,
                sample_courtyard(&mut mulched)?,
                sample_courtyard(&mut mulched_irrigated)?,
                opening_stand_lai,
                planted_cell_count,
            ))
        };

    let (base_def, mulch_def, irr_def, opening_stand_lai, planted_cell_count) =
        run_courtyard_for_mulch_full(120.0)?;
    // Parametric mulch-shield sensitivity bracket at 110 mol C m⁻²:
    // - conservative_low (mulch_full=204 -> ~35% shield, light residue cover)
    // - fao56_50pct (mulch_full=143 -> 50% FAO-56 crop-residue guideline)
    // - full_cover_65pct (mulch_full=110 -> full 65% EcoSim cover cap)
    let (_, mulch_low, irr_low, _, _) = run_courtyard_for_mulch_full(204.0)?;
    let (_, mulch_fao, irr_fao, _, _) = run_courtyard_for_mulch_full(143.0)?;
    let (_, mulch_high, irr_high, _, _) = run_courtyard_for_mulch_full(110.0)?;

    Ok(json!({
        "name": "Urban Courtyard (30 m × 30 m Londrina, 3D building shadows, austral-winter dry spell & Day-7 shower)",
        "area_ha": area_m2 / 10_000.0,
        "horizon_days": 7,
        "total_cells": n,
        "planted_cells": planted_cell_count,
        "opening_stand_lai": opening_stand_lai,
        "weather_summary": {
            "mean_temp_c": sum_t / step_count.max(1) as f64,
            "min_temp_c": min_t,
            "max_temp_c": max_t,
            "min_rh_pct": min_rh,
            "max_rh_pct": max_rh,
            "total_rain_mm": total_rain_mm
        },
        "baseline_bare_soil": base_def,
        "intervention_mulched": mulch_def,
        "intervention_mulched_irrigated": irr_def,
        "sensitivity_mulch_shield": {
            "conservative_35pct": {
                "mulch_full_mol_c_m2": 204.0,
                "intervention_mulched": mulch_low,
                "intervention_mulched_irrigated": irr_low
            },
            "fao56_50pct": {
                "mulch_full_mol_c_m2": 143.0,
                "intervention_mulched": mulch_fao,
                "intervention_mulched_irrigated": irr_fao
            },
            "full_cover_65pct": {
                "mulch_full_mol_c_m2": 110.0,
                "intervention_mulched": mulch_high,
                "intervention_mulched_irrigated": irr_high
            }
        }
    }))
}

#[derive(Clone, Debug)]
struct ReserveOutcome {
    opening_live_c_mg_ha: f64,
    closing_live_c_mg_ha: f64,
    closing_necromass_c_mg_ha: f64,
    closing_stems_per_ha: f64,
    closing_total_stems: u64,
    burned_ha: f64,
    burned_outside_corridor_ha: f64,
    combusted_c_mg_ha: f64,
    exported_wood_c_mg_ha: f64,
    corridor_clear_export_c_mg_ha: f64,
    onsite_necb_mg_c_ha: f64,
    system_c_hwp50_mg_c_ha: f64,
    necb_mg_c_ha: f64,
    araucaria_live_c_pct: f64,
    araucaria_stems_per_ha: f64,
    cariniana_live_c_pct: f64,
    trema_live_c_pct: f64,
    rel_c_res: f64,
    rel_w_res: f64,
    closing_hash: String,
    series: Vec<Value>,
}

fn build_reserve_scenario(
    fire_seed: u64,
    cols: u32,
    rows: u32,
    width_m: f64,
    years: i64,
    start_s: i64,
) -> Value {
    let mut forcing = Vec::with_capacity(years as usize);
    for y in 0..years {
        let dry_cycle: f64 = if y % 7 == 4 { -0.45 } else { 0.0 };
        forcing.push(json!({
            "start": start_s + y * SECONDS_PER_YEAR,
            "end": start_s + (y + 1) * SECONDS_PER_YEAR,
            "direct_normal_ppfd": 710.0,
            "diffuse_horizontal_ppfd": 125.0,
            "rain_m": (1.45_f64 + dry_cycle).max(0.75),
            "wind_east_m_s": 1.1,
            "wind_north_m_s": -0.4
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
            provenance: "Atlantic Forest Reserve case study".into(),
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
            provenance: "Atlantic Forest Reserve case study".into(),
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
            provenance: "Atlantic Forest Reserve case study".into(),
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

    // Properly scaled to 25 ha per cell (500 m × 500 m):
    // Opening reserve average ≈ 104 Mg C ha⁻¹ live C (~660 stems ha⁻¹), matching mature Mixed
    // Ombrophilous Forest mosaic (Araucaria–Cariniana old-growth + secondary Trema–Cariniana).
    let cohort_landscape = CohortLandscapeConfig {
        inventory_plots: vec![],
        gap_fraction: Some(0.05),
        model: COHORT_PRODUCTION_MODEL.into(),
        provenance: "10,000 ha Atlantic Forest Reserve stewardship counterfactual (25 ha/cell)"
            .into(),
        grid: LandscapeGrid {
            columns: cols,
            rows,
            width_m: Metres(width_m),
        },
        step_seconds: SECONDS_PER_YEAR,
        seed: 42,
        litter_decay_per_year: 0.55,
        dead_wood_decay_per_year: 0.04,
        soil_classes: vec![
            LandscapeSoilClass {
                name: "Upland ridge".into(),
                provenance: "Reserve soil class".into(),
                capacity_m: 0.16,
                initial_water_m: 0.11,
                fertility: Some(0.75),
                texture: None,
            },
            LandscapeSoilClass {
                name: "Mid-slope loam".into(),
                provenance: "Reserve soil class".into(),
                capacity_m: 0.24,
                initial_water_m: 0.18,
                fertility: Some(0.88),
                texture: None,
            },
            LandscapeSoilClass {
                name: "Riparian valley".into(),
                provenance: "Reserve soil class".into(),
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
                            age_years: 65,
                            stems: 9_500, // 380 stems ha⁻¹ across 25 ha cell
                            leaf_mol_c: 6_000_000.0,
                            wood_mol_c: 140_000_000.0, // 67.3 Mg C ha⁻¹
                            root_mol_c: 32_000_000.0,
                            reserve_mol_c: 7_000_000.0,
                        },
                        ProceduralCohortSpec {
                            species: 1,
                            age_years: 35,
                            stems: 7_000, // 280 stems ha⁻¹
                            leaf_mol_c: 3_500_000.0,
                            wood_mol_c: 60_000_000.0, // 28.8 Mg C ha⁻¹
                            root_mol_c: 15_000_000.0,
                            reserve_mol_c: 3_500_000.0,
                        },
                    ],
                },
                ProceduralCommunity {
                    weight: 0.45,
                    cohorts: vec![
                        ProceduralCohortSpec {
                            species: 2,
                            age_years: 14,
                            stems: 10_000, // 400 stems ha⁻¹
                            leaf_mol_c: 3_000_000.0,
                            wood_mol_c: 28_000_000.0, // 13.5 Mg C ha⁻¹
                            root_mol_c: 7_500_000.0,
                            reserve_mol_c: 2_000_000.0,
                        },
                        ProceduralCohortSpec {
                            species: 1,
                            age_years: 45,
                            stems: 6_500, // 260 stems ha⁻¹
                            leaf_mol_c: 4_000_000.0,
                            wood_mol_c: 85_000_000.0, // 40.8 Mg C ha⁻¹
                            root_mol_c: 20_000_000.0,
                            reserve_mol_c: 4_500_000.0,
                        },
                    ],
                },
            ],
        },
        regeneration: None,
        binomial_mortality: true,
        terrain: None,
    };

    let fire_cfg = LandscapeFireConfig {
        model: LANDSCAPE_FIRE_MODEL.into(),
        provenance: "Reserve wildfire regime counterfactual".into(),
        step_seconds: SECONDS_PER_YEAR,
        seed: fire_seed,
        annual_ignition_rate_per_ha: 0.000045,
        mean_fire_cells: 55.0,
        max_fire_cells: 200,
        base_spread_probability: 0.44,
        litter_combustion_fraction: 0.85,
        dead_wood_combustion_fraction: 0.55,
        foliage_combustion_fraction: 0.70,
        species_fire_tolerance: vec![0.45, 0.30, 0.15],
        prescribed_burns: vec![],
    };

    json!({
        "model": "living-garden",
        "step_seconds": SECONDS_PER_YEAR,
        "environment": {
            "schema": 1,
            "model": "synthetic-garden-environment",
            "site": { "latitude_deg": -24.5, "longitude_deg": -48.9 },
            "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
            "capacity_m": [0.25],
            "initial_water_m": [0.18],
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
        "cohort_landscape": cohort_landscape,
        "landscape_fire": fire_cfg,
        "plants": [],
        "events": []
    })
}

fn mean_and_ci95(vals: &[f64]) -> Value {
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = if vals.len() > 1 {
        vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)
    } else {
        0.0
    };
    let sd = var.sqrt();
    // t_0.975,df=19 = 2.093
    let t_crit = if vals.len() == 20 { 2.093 } else { 1.96 };
    let ci95 = t_crit * sd / n.sqrt();
    json!({
        "mean": mean,
        "sd": sd,
        "ci95_halfwidth": ci95,
        "min": vals.iter().copied().fold(f64::INFINITY, f64::min),
        "max": vals.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    })
}

fn run_case_c_forest_reserve() -> Result<Value> {
    let cols = 20_u32;
    let rows = 20_u32;
    let width_m = 500.0_f64;
    let cell_ha = (width_m * width_m) / 10_000.0; // 25 ha/cell
    let area_ha = (cols * rows) as f64 * cell_ha; // 10,000 ha
    let years = 30_i64;
    let start_s = 1_704_067_200_i64;
    let seeds: Vec<u64> = (2026..2046).collect(); // 20 paired stochastic fire seeds

    let mut buffer_corridor_cells = Vec::new();
    let mut checkerboard_cells = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            if c == 10 {
                buffer_corridor_cells.push(idx); // 500 m × 10 km central buffer corridor (5% of area)
            } else if (r + c) % 2 == 0 {
                checkerboard_cells.push(idx); // 190 alternating 25-ha management blocks (47.5% of area)
            }
        }
    }
    let corridor_ha = buffer_corridor_cells.len() as f64 * cell_ha; // 500 ha

    let eval_branch = |run: &mut Run,
                       record_series: bool,
                       has_corridor: bool|
     -> Result<ReserveOutcome> {
        let opening_ls = run
            .state()
            .cohort_landscape
            .as_ref()
            .expect("opening landscape");
        let opening_live_c_mg_ha = (opening_ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / area_ha;

        let mut series = Vec::new();
        let mut corridor_clear_export_c_mg_ha = 0.0_f64;
        if record_series {
            for y in (0..=years).step_by(2) {
                let st = run.seek(Tick(start_s + y * SECONDS_PER_YEAR))?;
                if has_corridor && y == 2 {
                    corridor_clear_export_c_mg_ha =
                        (st.budget.harvest_mol_c * 12.011 / 1.0e6) / area_ha;
                }
                let ls = st.cohort_landscape.as_ref().expect("landscape state");
                let live_mg_c_ha = (ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / area_ha;
                let necromass_mg_c_ha =
                    ((ls.total_litter_mol_c + ls.total_dead_wood_mol_c) * 12.011 / 1.0e6) / area_ha;
                let fire_rcpt = st.process_states.get(LANDSCAPE_FIRE_MODEL);
                let burned_ha = fire_rcpt
                    .and_then(|v| v["cumulative_burned_cells"].as_u64())
                    .unwrap_or(0) as f64
                    * cell_ha;
                let combusted_c_mg_ha = fire_rcpt
                    .and_then(|v| v["cumulative_combusted_mol_c"].as_f64())
                    .unwrap_or(0.0)
                    * 12.011
                    / 1.0e6
                    / area_ha;
                let araucaria_c_mol = ls.species_summaries.first().map_or(0.0, |s| {
                    s.leaf_mol_c + s.wood_mol_c + s.root_mol_c + s.reserve_mol_c
                });
                let araucaria_pct = if ls.total_live_carbon_mol_c > 0.0 {
                    araucaria_c_mol / ls.total_live_carbon_mol_c * 100.0
                } else {
                    0.0
                };
                series.push(json!({
                    "year": y,
                    "live_c_mg_ha": live_mg_c_ha,
                    "necromass_c_mg_ha": necromass_mg_c_ha,
                    "stems_per_ha": ls.total_stems as f64 / area_ha,
                    "total_stems": ls.total_stems,
                    "cumulative_burned_ha": burned_ha,
                    "cumulative_combusted_c_mg_ha": combusted_c_mg_ha,
                    "araucaria_live_c_pct": araucaria_pct
                }));
            }
        } else {
            run.seek(Tick(start_s + years * SECONDS_PER_YEAR))?;
        }

        let closing = run.state();
        let ls = closing
            .cohort_landscape
            .as_ref()
            .expect("closing landscape");
        let closing_live_c_mg_ha = (ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / area_ha;
        let closing_necromass_c_mg_ha =
            ((ls.total_litter_mol_c + ls.total_dead_wood_mol_c) * 12.011 / 1.0e6) / area_ha;
        let exported_wood_c_mg_ha = (closing.budget.harvest_mol_c * 12.011 / 1.0e6) / area_ha;
        let fire_rcpt = closing.process_states.get(LANDSCAPE_FIRE_MODEL);
        let burned_ha = fire_rcpt
            .and_then(|v| v["cumulative_burned_cells"].as_u64())
            .unwrap_or(0) as f64
            * cell_ha;
        let burned_outside_corridor_ha = if has_corridor {
            burned_ha
        } else {
            // Passive & enrichment have no cleared corridor; report total burned for direct comparison
            burned_ha
        };
        let combusted_c_mg_ha = fire_rcpt
            .and_then(|v| v["cumulative_combusted_mol_c"].as_f64())
            .unwrap_or(0.0)
            * 12.011
            / 1.0e6
            / area_ha;
        let onsite_necb_mg_c_ha =
            (closing_live_c_mg_ha + closing_necromass_c_mg_ha) - opening_live_c_mg_ha;
        let system_c_hwp50_mg_c_ha = onsite_necb_mg_c_ha + 0.50 * exported_wood_c_mg_ha;
        let necb_mg_c_ha = onsite_necb_mg_c_ha + exported_wood_c_mg_ha;

        let guild_pct = |idx: usize| -> f64 {
            let c_mol = ls.species_summaries.get(idx).map_or(0.0, |s| {
                s.leaf_mol_c + s.wood_mol_c + s.root_mol_c + s.reserve_mol_c
            });
            if ls.total_live_carbon_mol_c > 0.0 {
                c_mol / ls.total_live_carbon_mol_c * 100.0
            } else {
                0.0
            }
        };
        let araucaria_stems_per_ha = ls
            .species_summaries
            .first()
            .map_or(0.0, |s| s.stems as f64 / area_ha);

        let c_scale = 1.0
            + closing.stored_carbon_mol().abs()
            + closing.budget.assimilation_mol_c.abs()
            + closing.budget.respiration_mol_c.abs()
            + closing.budget.imported_mol_c.abs()
            + closing.budget.harvest_mol_c.abs();
        let w_scale = 1.0
            + closing.total_soil_water_m3().abs()
            + closing.budget.rain_m3.abs()
            + closing.budget.transpiration_m3.abs()
            + closing.budget.drainage_m3.abs();
        let rel_c_res = closing.budget.carbon_residual_mol_c.abs() / c_scale;
        let rel_w_res = closing.budget.water_residual_m3.abs() / w_scale;
        assert!(
            rel_c_res < 1e-10,
            "case C relative C residual: {rel_c_res:.3e}"
        );
        assert!(
            rel_w_res < 1e-10,
            "case C relative W residual: {rel_w_res:.3e}"
        );

        Ok(ReserveOutcome {
            opening_live_c_mg_ha,
            closing_live_c_mg_ha,
            closing_necromass_c_mg_ha,
            closing_stems_per_ha: ls.total_stems as f64 / area_ha,
            closing_total_stems: ls.total_stems,
            burned_ha,
            burned_outside_corridor_ha,
            combusted_c_mg_ha,
            exported_wood_c_mg_ha,
            corridor_clear_export_c_mg_ha,
            onsite_necb_mg_c_ha,
            system_c_hwp50_mg_c_ha,
            necb_mg_c_ha,
            araucaria_live_c_pct: guild_pct(0),
            araucaria_stems_per_ha,
            cariniana_live_c_pct: guild_pct(1),
            trema_live_c_pct: guild_pct(2),
            rel_c_res,
            rel_w_res,
            closing_hash: closing.hash()?,
            series,
        })
    };

    let mut pass_all = Vec::with_capacity(seeds.len());
    let mut thin_all = Vec::with_capacity(seeds.len());
    let mut enr_all = Vec::with_capacity(seeds.len());

    for &seed in &seeds {
        let scenario = build_reserve_scenario(seed, cols, rows, width_m, years, start_s);
        let bytes = serde_json::to_vec(&scenario)?;
        let mut passive = Run::from_json(&bytes)?;
        let mut fuel_thinned = passive.fork(Tick(start_s))?;
        let mut enriched = passive.fork(Tick(start_s))?;

        // Branch 1: 500 m central low-fuel buffer corridor (5% of area) + 2 selective thinning passes
        // across alternating 25-ha management blocks (20% stem removal, 90% wood exported off-site).
        let s1 = fuel_thinned.next_sequence()?;
        fuel_thinned.schedule(Event {
            at: Tick(start_s + 2 * SECONDS_PER_YEAR),
            sequence: s1,
            action: Action::LandscapeManage {
                cells: buffer_corridor_cells.clone(),
                intervention: LandscapeIntervention::CutFirebreak,
            },
        })?;
        for yr in [3_i64, 15] {
            let s = fuel_thinned.next_sequence()?;
            fuel_thinned.schedule(Event {
                at: Tick(start_s + yr * SECONDS_PER_YEAR),
                sequence: s,
                action: Action::LandscapeManage {
                    cells: checkerboard_cells.clone(),
                    intervention: LandscapeIntervention::SelectiveThin {
                        removal_fraction: 0.20,
                        wood_export_fraction: 0.90,
                    },
                },
            })?;
        }

        // Branch 2: Scheduled enrichment planting of Araucaria angustifolia (160 seedlings ha⁻¹ =
        // 4,000 stems per 25-ha cell) in alternating blocks at years 6, 16, and 24.
        for yr in [6_i64, 16, 24] {
            let s = enriched.next_sequence()?;
            enriched.schedule(Event {
                at: Tick(start_s + yr * SECONDS_PER_YEAR),
                sequence: s,
                action: Action::LandscapeManage {
                    cells: checkerboard_cells.clone(),
                    intervention: LandscapeIntervention::EnrichPlant {
                        species: 0,
                        stems_per_cell: 4_000,
                        age_years: 3,
                    },
                },
            })?;
        }

        let record = true;
        pass_all.push(eval_branch(&mut passive, record, false)?);
        thin_all.push(eval_branch(&mut fuel_thinned, record, true)?);
        enr_all.push(eval_branch(&mut enriched, record, false)?);
    }

    let summarize_branch = |outcomes: &[ReserveOutcome]| -> Value {
        let rep = &outcomes[0];
        let max_rel_c = outcomes.iter().map(|o| o.rel_c_res).fold(0.0_f64, f64::max);
        let max_rel_w = outcomes.iter().map(|o| o.rel_w_res).fold(0.0_f64, f64::max);
        let n_steps = rep.series.len();
        let ensemble_series: Vec<Value> = (0..n_steps)
            .map(|idx| {
                let yr = rep.series[idx]["year"].as_i64().unwrap_or(0);
                let col = |field: &str| -> Value {
                    let vals: Vec<f64> = outcomes
                        .iter()
                        .map(|o| o.series[idx][field].as_f64().unwrap_or(0.0))
                        .collect();
                    mean_and_ci95(&vals)
                };
                json!({
                    "year": yr,
                    "necromass_c_mg_ha": col("necromass_c_mg_ha"),
                    "live_c_mg_ha": col("live_c_mg_ha"),
                    "cumulative_combusted_c_mg_ha": col("cumulative_combusted_c_mg_ha"),
                    "araucaria_live_c_pct": col("araucaria_live_c_pct")
                })
            })
            .collect();
        json!({
            "representative_seed": seeds[0],
            "opening_live_c_mg_ha": rep.opening_live_c_mg_ha,
            "series": rep.series,
            "ensemble_series": ensemble_series,
            "closing_hash_rep": rep.closing_hash,
            "relative_carbon_residual": rep.rel_c_res,
            "max_ensemble_relative_carbon_residual": max_rel_c,
            "max_ensemble_relative_water_residual": max_rel_w,
            "ensemble": {
                "n_seeds": outcomes.len(),
                "closing_live_c_mg_ha": mean_and_ci95(&outcomes.iter().map(|o| o.closing_live_c_mg_ha).collect::<Vec<_>>()),
                "closing_necromass_c_mg_ha": mean_and_ci95(&outcomes.iter().map(|o| o.closing_necromass_c_mg_ha).collect::<Vec<_>>()),
                "closing_stems_per_ha": mean_and_ci95(&outcomes.iter().map(|o| o.closing_stems_per_ha).collect::<Vec<_>>()),
                "closing_total_stems_mean": outcomes.iter().map(|o| o.closing_total_stems as f64).sum::<f64>() / outcomes.len() as f64,
                "burned_ha": mean_and_ci95(&outcomes.iter().map(|o| o.burned_ha).collect::<Vec<_>>()),
                "burned_outside_corridor_ha": mean_and_ci95(&outcomes.iter().map(|o| o.burned_outside_corridor_ha).collect::<Vec<_>>()),
                "combusted_c_mg_ha": mean_and_ci95(&outcomes.iter().map(|o| o.combusted_c_mg_ha).collect::<Vec<_>>()),
                "exported_wood_c_mg_ha": mean_and_ci95(&outcomes.iter().map(|o| o.exported_wood_c_mg_ha).collect::<Vec<_>>()),
                "corridor_clear_export_c_mg_ha": mean_and_ci95(&outcomes.iter().map(|o| o.corridor_clear_export_c_mg_ha).collect::<Vec<_>>()),
                "onsite_necb_mg_c_ha": mean_and_ci95(&outcomes.iter().map(|o| o.onsite_necb_mg_c_ha).collect::<Vec<_>>()),
                "system_c_hwp50_mg_c_ha": mean_and_ci95(&outcomes.iter().map(|o| o.system_c_hwp50_mg_c_ha).collect::<Vec<_>>()),
                "necb_mg_c_ha": mean_and_ci95(&outcomes.iter().map(|o| o.necb_mg_c_ha).collect::<Vec<_>>()),
                "araucaria_live_c_pct": mean_and_ci95(&outcomes.iter().map(|o| o.araucaria_live_c_pct).collect::<Vec<_>>()),
                "araucaria_stems_per_ha": mean_and_ci95(&outcomes.iter().map(|o| o.araucaria_stems_per_ha).collect::<Vec<_>>()),
                "cariniana_live_c_pct": mean_and_ci95(&outcomes.iter().map(|o| o.cariniana_live_c_pct).collect::<Vec<_>>()),
                "trema_live_c_pct": mean_and_ci95(&outcomes.iter().map(|o| o.trema_live_c_pct).collect::<Vec<_>>())
            }
        })
    };

    // Paired treatment deltas across identical fire seeds
    let paired_delta =
        |a: &[ReserveOutcome], b: &[ReserveOutcome], f: fn(&ReserveOutcome) -> f64| -> Value {
            let diffs: Vec<f64> = a.iter().zip(b.iter()).map(|(x, y)| f(x) - f(y)).collect();
            mean_and_ci95(&diffs)
        };

    // Mean break-even 30-year HWP retention fraction (%) where System C Balance equals Passive
    let mean_onsite_delta: f64 = thin_all
        .iter()
        .zip(pass_all.iter())
        .map(|(t, p)| t.onsite_necb_mg_c_ha - p.onsite_necb_mg_c_ha)
        .sum::<f64>()
        / seeds.len() as f64;
    let mean_export: f64 = thin_all
        .iter()
        .map(|t| t.exported_wood_c_mg_ha)
        .sum::<f64>()
        / seeds.len() as f64;
    let hwp_breakeven_retention_pct = (-mean_onsite_delta / mean_export) * 100.0;

    Ok(json!({
        "name": "Atlantic Forest Reserve Stewardship (10,000 ha, 30-yr wildfire regime, n = 20 paired fire seeds)",
        "area_ha": area_ha,
        "corridor_ha": corridor_ha,
        "horizon_years": years,
        "n_seeds": seeds.len(),
        "hwp_breakeven_retention_pct": hwp_breakeven_retention_pct,
        "baseline_passive": summarize_branch(&pass_all),
        "intervention_buffer_thinning": summarize_branch(&thin_all),
        "intervention_araucaria_enrichment": summarize_branch(&enr_all),
        "paired_deltas": {
            "thinning_minus_passive_necromass_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.closing_necromass_c_mg_ha),
            "thinning_minus_passive_live_c_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.closing_live_c_mg_ha),
            "thinning_minus_passive_burned_ha": paired_delta(&thin_all, &pass_all, |o| o.burned_ha),
            "thinning_minus_passive_combusted_c_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.combusted_c_mg_ha),
            "thinning_minus_passive_onsite_necb_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.onsite_necb_mg_c_ha),
            "thinning_minus_passive_system_c_hwp50_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.system_c_hwp50_mg_c_ha),
            "thinning_minus_passive_necb_mg_ha": paired_delta(&thin_all, &pass_all, |o| o.necb_mg_c_ha),
            "enrichment_minus_passive_araucaria_pct": paired_delta(&enr_all, &pass_all, |o| o.araucaria_live_c_pct),
            "enrichment_minus_passive_araucaria_stems_ha": paired_delta(&enr_all, &pass_all, |o| o.araucaria_stems_per_ha)
        }
    }))
}

fn main() -> Result<()> {
    let a = run_case_a_restoration().unwrap_or_else(|e| panic!("Case A failed: {e:?}"));
    let b = run_case_b_courtyard().unwrap_or_else(|e| panic!("Case B failed: {e:?}"));
    let c = run_case_c_forest_reserve().unwrap_or_else(|e| panic!("Case C failed: {e:?}"));
    let report = json!({
        "protocol": "ecosim-paper-01-case-studies",
        "case_a_restoration": a,
        "case_b_courtyard": b,
        "case_c_forest_reserve": c
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
