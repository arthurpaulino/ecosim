//! Unified empirical evaluation report (`nature validate`).
//!
//! Runs EcoSim's standing empirical scoreboard and multi-biome biophysical benchmark suite,
//! reporting measured metrics and enforcing physical mass-conservation invariants.
use ecosim::claim::ClaimClass;
use serde_json::{Value, json};
use std::error::Error;

struct BenchmarkAxis {
    axis: &'static str,
    split: &'static str,
    metrics: String,
}

fn summarize_bio_accuracy(d: &Value) -> Result<Vec<BenchmarkAxis>, Box<dyn Error>> {
    let mut axes = Vec::new();

    // Axis 1: Puéchabon Mediterranean evergreen oak (FR-Pue), supplied oak LAI.
    let pue_sup = &d["axis_a_puechabon"]["supplied_oak_lai"];
    let gpp_nt = pue_sup["gpp"]["monthly_gpp_nt_rmse"]
        .as_f64()
        .ok_or("missing FR-Pue NT GPP RMSE")?;
    let gpp_dt = pue_sup["gpp"]["monthly_gpp_dt_rmse"]
        .as_f64()
        .ok_or("missing FR-Pue DT GPP RMSE")?;
    let dry_t = pue_sup["transpiration_scores_mm"]["dry"]["rmse"]
        .as_f64()
        .ok_or("missing FR-Pue dry transpiration RMSE")?;
    let ctrl_t_sup = pue_sup["transpiration_scores_mm"]["control"]["rmse"]
        .as_f64()
        .ok_or("missing FR-Pue control transpiration RMSE")?;
    axes.push(BenchmarkAxis {
        axis: "FR-Pue supplied oak LAI GPP & transpiration",
        split: "Development",
        metrics: format!(
            "GPP NT RMSE={gpp_nt:.3}, DT RMSE={gpp_dt:.3} g C m⁻² d⁻¹; dry T RMSE={dry_t:.2}, ctrl T RMSE={ctrl_t_sup:.2} mm yr⁻¹"
        ),
    });

    // Axis 2: Puéchabon (FR-Pue), coupled two-leaf canopy.
    let pue_cpl = &d["axis_a_puechabon"]["coupled_two_leaf"];
    let gpp_ann = pue_cpl["gpp"]["annual_gpp_g_c_m2"]
        .as_f64()
        .ok_or("missing FR-Pue coupled GPP")?;
    let resp = pue_cpl["gpp"]["annual_plant_resp_g_c_m2"]
        .as_f64()
        .ok_or("missing FR-Pue plant resp")?;
    let reco = pue_cpl["gpp"]["tower_reco_g_c_m2"]
        .as_f64()
        .ok_or("missing FR-Pue tower Reco")?;
    let cue = 1.0 - resp / gpp_ann.max(1e-9);
    let ctrl_t = pue_cpl["transpiration_scores_mm"]["control"]["rmse"]
        .as_f64()
        .ok_or("missing FR-Pue coupled ctrl T RMSE")?;
    let cpl_dry_t = pue_cpl["transpiration_scores_mm"]["dry"]["rmse"]
        .as_f64()
        .ok_or("missing FR-Pue coupled dry T RMSE")?;
    axes.push(BenchmarkAxis {
        axis: "FR-Pue coupled two-leaf respiration & transpiration",
        split: "Development",
        metrics: format!(
            "Ra={resp:.1} vs. Reco={reco:.1} g C m⁻² yr⁻¹ (CUE={cue:.2}); ctrl T RMSE={ctrl_t:.2}, dry T RMSE={cpl_dry_t:.2} mm yr⁻¹"
        ),
    });

    // Axis 3: 22 snow-free PLUMBER2 flux towers (8 development / 6 intermediate / 8 unseen final).
    let unseen = &d["axis_b_plumber2_22"]["summary_unseen_final_8"];
    let all22 = &d["axis_b_plumber2_22"]["summary_all_22"];
    let u_sup = unseen["mean_et_rmse_mm_day"]["supplied_lai"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen supplied ET RMSE")?;
    let u_cpl = unseen["mean_et_rmse_mm_day"]["coupled"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen coupled ET RMSE")?;
    let u_wet = unseen["mean_et_rmse_mm_day"]["coupled_wet"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen coupled_wet ET RMSE")?;
    let u_unanch_wet = unseen["mean_et_rmse_mm_day"]["coupled_unanchored_wet"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen unanchored_wet ET RMSE")?;
    let u_1lin = unseen["mean_et_rmse_mm_day"]["plumber_1lin_dev"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen 1lin ET RMSE")?;
    let u_lai_mae = unseen["coupled_lai_mae_vs_modis"]
        .as_f64()
        .ok_or("missing PLUMBER2 unseen LAI MAE")?;
    let all_lai_mae = all22["coupled_lai_mae_vs_modis"]
        .as_f64()
        .ok_or("missing PLUMBER2 all-22 LAI MAE")?;
    let br_sa3 = d["axis_b_plumber2_22"]["sites"]
        .as_array()
        .and_then(|s| s.iter().find(|r| r["site"] == "BR-Sa3"))
        .and_then(|r| r["season_match"].as_bool())
        .unwrap_or(false);
    axes.push(BenchmarkAxis {
        axis: "PLUMBER2 22 snow-free towers + BR-Sa3 flush",
        split: "8 Dev / 6 Interm / 8 Unseen",
        metrics: format!(
            "unseen-8 ET RMSE={u_sup:.3} (supplied) / {u_cpl:.3} (coupled) / {u_wet:.3} (coupled+wet) / {u_unanch_wet:.3} (unanchored+wet) vs. {u_1lin:.3} (1lin) mm d⁻¹; LAI MAE={u_lai_mae:.3} unseen ({all_lai_mae:.3} all-22) m² m⁻²; BR-Sa3 flush={br_sa3}"
        ),
    });

    // Axis 4: Dois Vizinhos (PR, Brazil) Trema micrantha restoration planting.
    let dv_def = &d["axis_c_dois_vizinhos"]["arms"]["default"];
    let dv_pio = &d["axis_c_dois_vizinhos"]["arms"]["pioneer_wood"];
    let dv_h = dv_def["closing_height_m"]
        .as_f64()
        .ok_or("missing Dois Vizinhos height")?;
    let dv_pio_h = dv_pio["closing_height_m"]
        .as_f64()
        .ok_or("missing Dois Vizinhos pioneer height")?;
    let dv_w = dv_def["transpiration_rmse_vs_merra2_mm_day"]
        .as_f64()
        .ok_or("missing Dois Vizinhos MERRA-2 T RMSE")?;
    let dv_c_res = dv_def["carbon_residual_mol_c"]
        .as_f64()
        .ok_or("missing Dois Vizinhos C residual")?
        .abs();
    let dv_w_res = dv_def["water_residual_m3"]
        .as_f64()
        .ok_or("missing Dois Vizinhos W residual")?
        .abs();
    if dv_c_res >= 1e-9 || dv_w_res >= 1e-9 {
        return Err(format!(
            "Dois Vizinhos mass conservation violated: |C_res|={dv_c_res:.2e}, |W_res|={dv_w_res:.2e}"
        )
        .into());
    }
    axes.push(BenchmarkAxis {
        axis: "Dois Vizinhos Trema micrantha restoration (42 mo)",
        split: "Development",
        metrics: format!(
            "default h={dv_h:.2} m, pioneer h={dv_pio_h:.2} m (obs 5.95 m); MERRA-2 T RMSE={dv_w:.3} mm d⁻¹; |C_res|={dv_c_res:.2e}, |W_res|={dv_w_res:.2e}"
        ),
    });

    // Axis 5: Central Kalimantan Shorea macrophylla South block (N = 368, ages 4->7).
    let sh1d = &d["axis_d_shorea_south_368"]["isolated_3x6_default"];
    let sh2d = &d["axis_d_shorea_south_368"]["spatial_2d_light_default"];
    let sh1_rmse = sh1d["metrics"]["rmse_m"]
        .as_f64()
        .ok_or("missing Shorea 1D RMSE")?;
    let sh_rmse = sh2d["metrics"]["rmse_m"]
        .as_f64()
        .ok_or("missing Shorea 2D RMSE")?;
    let sh_r = sh2d["metrics"]["correlation"]
        .as_f64()
        .ok_or("missing Shorea correlation")?;
    let sh_contrast = sh2d["metrics"]["predicted_contrast_exposed_minus_shaded_m"]
        .as_f64()
        .ok_or("missing Shorea contrast")?;
    let sh_obs_contrast = sh2d["metrics"]["observed_contrast_exposed_minus_shaded_m"]
        .as_f64()
        .ok_or("missing Shorea observed contrast")?;
    let sh_c_res = sh2d["carbon_residual_mol_c"]
        .as_f64()
        .ok_or("missing Shorea C residual")?
        .abs();
    let sh_w_res = sh2d["water_residual_m3"]
        .as_f64()
        .ok_or("missing Shorea W residual")?
        .abs();
    if sh_c_res >= 1e-6 || sh_w_res >= 1e-6 {
        return Err(format!(
            "Shorea mass conservation violated: |C_res|={sh_c_res:.2e}, |W_res|={sh_w_res:.2e}"
        )
        .into());
    }
    axes.push(BenchmarkAxis {
        axis: "Central Kalimantan Shorea macrophylla (N=368, 3-yr)",
        split: "Spatial test",
        metrics: format!(
            "2D RMSE={sh_rmse:.3} m (1D={sh1_rmse:.3} m), r={sh_r:.3}, contrast={sh_contrast:.3} vs. {sh_obs_contrast:.3} m; |C_res|={sh_c_res:.2e}, |W_res|={sh_w_res:.2e}"
        ),
    });

    Ok(axes)
}

pub(crate) fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let mut suite = "all";
    let mut format = "markdown";
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--suite" => {
                suite = args.get(i + 1).map(String::as_str).ok_or(
                    "usage: nature validate [--suite all|scoreboard|bio-accuracy] [--json | --markdown]",
                )?;
                if !matches!(suite, "all" | "scoreboard" | "bio-accuracy") {
                    return Err(
                        "unknown --suite (expected all, scoreboard, or bio-accuracy)".into(),
                    );
                }
                i += 2;
            }
            "--json" => {
                format = "json";
                i += 1;
            }
            "--markdown" => {
                format = "markdown";
                i += 1;
            }
            _ => {
                return Err(
                    "usage: nature validate [--suite all|scoreboard|bio-accuracy] [--json | --markdown]"
                        .into(),
                );
            }
        }
    }

    let run_scoreboard = matches!(suite, "all" | "scoreboard");
    let run_bio = matches!(suite, "all" | "bio-accuracy");

    let sb_rows = if run_scoreboard {
        Some(crate::scoreboard::collect_rows()?)
    } else {
        None
    };

    let bio_axes = if run_bio {
        let report = crate::experiments::flux_towers::wet::pue::drought::bio_accuracy::report()?;
        Some(summarize_bio_accuracy(&report)?)
    } else {
        None
    };

    if format == "json" {
        let sb_summary = sb_rows.as_ref().map(|rows| {
            let engine_wins = rows.iter().filter(|r| r.winner == "engine").count();
            let baseline_wins = rows.iter().filter(|r| r.winner == "baseline").count();
            let ties = rows.iter().filter(|r| r.winner == "tie").count();
            let by_class: serde_json::Map<String, Value> = ClaimClass::ALL
                .into_iter()
                .map(|c| {
                    let total = rows.iter().filter(|r| r.class == c).count();
                    let wins = rows
                        .iter()
                        .filter(|r| r.class == c && r.winner == "engine")
                        .count();
                    let losses = rows
                        .iter()
                        .filter(|r| r.class == c && r.winner == "baseline")
                        .count();
                    (
                        c.label().to_owned(),
                        json!({"rows": total, "engine_wins": wins, "baseline_wins": losses}),
                    )
                })
                .collect();
            json!({
                "total_rows": rows.len(),
                "engine_wins": engine_wins,
                "baseline_wins": baseline_wins,
                "ties": ties,
                "by_class": by_class,
            })
        });
        let bio_json = bio_axes.as_ref().map(|axes| {
            axes.iter()
                .map(|a| json!({"axis": a.axis, "split": a.split, "metrics": a.metrics}))
                .collect::<Vec<_>>()
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "protocol": "empirical-evaluation",
                "suite": suite,
                "scoreboard": sb_summary,
                "bio_accuracy_benchmarks": bio_json,
            }))?
        );
    } else {
        println!("# EcoSim Empirical Evaluation Report\n");
        if let Some(rows) = &sb_rows {
            let engine_wins = rows.iter().filter(|r| r.winner == "engine").count();
            let baseline_wins = rows.iter().filter(|r| r.winner == "baseline").count();
            let ties = rows.iter().filter(|r| r.winner == "tie").count();
            println!("## 1. Standing Empirical Scoreboard\n");
            println!(
                "- **Total outcomes:** {} ({} engine lower-RMSE, {} baseline lower-RMSE, {} ties)\n",
                rows.len(),
                engine_wins,
                baseline_wins,
                ties,
            );
            println!("| Epistemic Class | Outcomes | Engine Lower RMSE | Baseline Lower RMSE |");
            println!("| --- | ---: | ---: | ---: |");
            for c in ClaimClass::ALL {
                let total = rows.iter().filter(|r| r.class == c).count();
                let wins = rows
                    .iter()
                    .filter(|r| r.class == c && r.winner == "engine")
                    .count();
                let losses = rows
                    .iter()
                    .filter(|r| r.class == c && r.winner == "baseline")
                    .count();
                println!("| {} | {total} | {wins} | {losses} |", c.label());
            }
            println!();
        }
        if let Some(axes) = &bio_axes {
            println!("## 2. Multi-Biome Biophysical Benchmarks\n");
            println!("| Benchmark Axis | Split | Measured Metrics |");
            println!("| --- | --- | --- |");
            for a in axes {
                println!("| {} | {} | {} |", a.axis, a.split, a.metrics);
            }
            println!();
        }
    }

    Ok(())
}
