//! Standing empirical validation scoreboard and forecast-layer baseline selector.
use ecosim::baselines::{ForecasterSelection, InputBaseline, ObservationBaseline};
use ecosim::claim::ClaimClass;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ScoreboardRow {
    pub outcome: String,
    /// Epistemic claim class of the outcome: computed, calibrated, or stated.
    pub class: ClaimClass,
    pub support: String,
    pub units: String,
    pub n: Option<u64>,
    pub engine_rmse: Option<f64>,
    pub engine_bias: Option<f64>,
    pub best_baseline: Option<String>,
    pub best_baseline_rmse: Option<f64>,
    pub delta_pct: Option<f64>,
    pub winner: &'static str,
}

/// The class of a scored outcome, from its name and units.
///
/// - **Stated.** Survival and death, pollination, regeneration, decay by soil biota, and
///   whatever a disturbance leaves behind: the outcome turns on a rate the engine does not
///   predict, whatever its unit.
/// - **Computed.** Water fluxes and stores, light, and the gas exchange of a leaf.
/// - **Calibrated.** Size, growth and biomass.
///
/// An outcome that matches no rule has no class, and the scoreboard refuses it: a new row
/// has to be placed before it is shown.
pub(crate) fn class_of(outcome: &str, units: &str) -> Option<ClaimClass> {
    const STATED: &[&str] = &[
        "survival",
        "alive",
        "pollination",
        " set, ",
        "cross minus self",
        "litterbag",
        "stems reaching",
        "seedlings at",
        "stem density",
        "post-disturbance",
    ];
    const COMPUTED: &[&str] = &[
        "evapotranspiration",
        "PAR",
        "subcanopy",
        "light interception",
        "canopy openness",
        "leaf light response",
        "light-only engine",
        "quantum yield",
        "light compensation",
        "dark net exchange",
        "transpiration",
        "roof outlet",
    ];
    const CALIBRATED: &[&str] = &[
        "height",
        "collar",
        "crown_m2",
        "dry mass",
        "stem carbon",
        "AGB",
        "aboveground carbon",
        "diameter increment",
        "leaf area index",
    ];
    let has = |words: &[&str]| words.iter().any(|w| outcome.contains(w));
    if has(STATED) {
        Some(ClaimClass::Stated)
    } else if has(COMPUTED)
        || units == "m³/m³"
        || (outcome.contains("leaf area index") && outcome.contains("nothing fitted"))
    {
        Some(ClaimClass::Computed)
    } else if has(CALIBRATED) {
        Some(ClaimClass::Calibrated)
    } else {
        None
    }
}

pub(crate) fn build_rows(
    comparisons: &[Value],
) -> Result<Vec<ScoreboardRow>, Box<dyn std::error::Error>> {
    let mut rows = Vec::with_capacity(comparisons.len());
    for row in comparisons {
        let outcome = row["target"]
            .as_str()
            .ok_or("missing comparison target")?
            .to_owned();
        let support = row["support"]
            .as_str()
            .ok_or("missing comparison support")?
            .to_owned();
        let units = row["units"].as_str().unwrap_or("").to_owned();
        let class = class_of(&outcome, &units).ok_or_else(|| {
            format!("scoreboard outcome '{outcome}' has no class: add it to scoreboard::class_of")
        })?;
        let model = &row["model"];
        if model.is_null() {
            rows.push(ScoreboardRow {
                outcome,
                class,
                support,
                units,
                n: None,
                engine_rmse: None,
                engine_bias: None,
                best_baseline: None,
                best_baseline_rmse: None,
                delta_pct: None,
                winner: "unscored",
            });
            continue;
        }
        let n = model["n"].as_u64();
        let engine_rmse = model["rmse"].as_f64().ok_or("missing model rmse")?;
        let engine_bias = model["bias"].as_f64();

        let mut best: Option<(String, f64)> = None;
        if let Some(baselines) = row["baselines"].as_object() {
            for (name, metrics) in baselines {
                if let Some(rmse) = metrics["rmse"].as_f64() {
                    let better = match &best {
                        None => true,
                        Some((best_name, best_rmse)) => {
                            rmse < *best_rmse || (rmse == *best_rmse && name < best_name)
                        }
                    };
                    if better {
                        best = Some((name.clone(), rmse));
                    }
                }
            }
        }
        let (best_baseline, best_baseline_rmse, delta_pct, winner) = match best {
            None => (None, None, None, "no_baseline"),
            Some((name, base_rmse)) => {
                let tol = 1e-12 * (1.0 + base_rmse.abs());
                let winner = if engine_rmse + tol < base_rmse {
                    "engine"
                } else if base_rmse + tol < engine_rmse {
                    "baseline"
                } else {
                    "tie"
                };
                let delta_pct = if base_rmse > 0.0 {
                    Some((engine_rmse - base_rmse) / base_rmse * 100.0)
                } else {
                    None
                };
                (Some(name), Some(base_rmse), delta_pct, winner)
            }
        };
        rows.push(ScoreboardRow {
            outcome,
            class,
            support,
            units,
            n,
            engine_rmse: Some(engine_rmse),
            engine_bias,
            best_baseline,
            best_baseline_rmse,
            delta_pct,
            winner,
        });
    }
    Ok(rows)
}

pub(crate) fn collect_rows() -> Result<Vec<ScoreboardRow>, Box<dyn std::error::Error>> {
    let mut comparisons = crate::experiments::reliability::collect_comparisons()?;
    let flux = crate::experiments::flux_sites::report(true)?;
    if let Some(sites) = flux["sites"].as_array() {
        comparisons.extend(sites.iter().map(|s| s["comparison"].clone()));
    }
    let towers = crate::experiments::flux_towers::report(true)?;
    if let Some(sites) = towers["sites"].as_array() {
        comparisons.extend(sites.iter().map(|s| s["comparison"].clone()));
    }
    // The final evapotranspiration test: only its scored sites are new outcomes.
    let finals = crate::experiments::flux_towers::final_report(true)?;
    if let Some(sites) = finals["sites"].as_array() {
        comparisons.extend(
            sites
                .iter()
                .filter(|s| s["role"] == "held_out")
                .map(|s| s["comparison"].clone()),
        );
    }
    let shorea = crate::experiments::shorea_growth::report(true)?;
    if let Some(held) = shorea["held_out"].as_object() {
        comparisons.push(held["comparison"].clone());
    }
    let fia = crate::experiments::fia_succession::report(true)?;
    if let Some(held) = fia["held_out"].as_object()
        && let Some(comps) = held.get("comparisons").and_then(Value::as_object)
    {
        for key in ["agb_change", "stem_change", "guild_composition"] {
            if let Some(comp) = comps.get(key) {
                comparisons.push(comp.clone());
            }
        }
    }
    let fia_dist = crate::experiments::fia_disturbances::report(true)?;
    for regime in ["fire", "wind", "harvest"] {
        if let Some(held) = fia_dist[regime]["held_out"].as_object()
            && let Some(comps) = held.get("comparisons").and_then(Value::as_object)
        {
            for key in ["agb_change", "stem_change"] {
                if let Some(comp) = comps.get(key) {
                    comparisons.push(comp.clone());
                }
            }
        }
    }
    // Diameter growth of remeasured trees: one row per site, on its held-out plots.
    let trees = crate::experiments::fia_trees::report(true)?;
    if let Some(sites) = trees["sites"].as_array() {
        comparisons.extend(
            sites
                .iter()
                .filter_map(|s| Some(s.get("held_out")?["comparison"].clone())),
        );
    }
    // Biomass change of undisturbed plots in three regions under the revised cohort clock.
    let stands = crate::experiments::fia_stands::report(true)?;
    if let Some(sites) = stands["sites"].as_array() {
        comparisons.extend(
            sites
                .iter()
                .filter_map(|s| Some(s.get("held_out")?["comparison"].clone())),
        );
    }
    // Fire, wind and harvest on the revised cohort clock across unseen VT/WV/SC plots.
    let stand_dist = crate::experiments::fia_stand_disturbances::report(true)?;
    for regime in ["fire", "wind", "harvest"] {
        if let Some(held) = stand_dist[regime]["held_out"].as_object()
            && let Some(comps) = held.get("comparisons").and_then(Value::as_object)
        {
            for key in ["agb_change", "stem_change"] {
                if let Some(comp) = comps.get(key) {
                    comparisons.push(comp.clone());
                }
            }
        }
    }
    // Sapling ingrowth and closing seedlings in three transfer regions.
    let ingrowth = crate::experiments::fia_ingrowth::report(true)?;
    if let Some(sites) = ingrowth["sites"].as_array() {
        for site in sites.iter().filter(|s| s["region_role"] == "transfer") {
            let held = &site["held_out"];
            comparisons.push(held["comparison"].clone());
            comparisons.push(held["unrated"].clone());
            comparisons.push(held["closing_seedlings"].clone());
        }
    }
    // Light under the canopy at Viçosa (`seu-nico-light`). The engine fits nothing there,
    // so the development subplots already test it; the held-out half stays unscored.
    let light = crate::experiments::seu_nico_light::report(false)?;
    for key in ["openness", "effective_leaf_area_index"] {
        comparisons.push(light["development"][key].clone());
    }
    build_rows(&comparisons)
}

pub(crate) fn print(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mode = match args {
        [] => "table",
        [flag] if flag == "--json" => "json",
        [flag] if flag == "--markdown" => "markdown",
        _ => return Err("usage: nature scoreboard [--json | --markdown]".into()),
    };
    let rows = collect_rows()?;
    let engine_wins = rows.iter().filter(|r| r.winner == "engine").count();
    let baseline_wins = rows.iter().filter(|r| r.winner == "baseline").count();
    let ties = rows.iter().filter(|r| r.winner == "tie").count();
    let no_baseline = rows.iter().filter(|r| r.winner == "no_baseline").count();
    let unscored = rows.iter().filter(|r| r.winner == "unscored").count();
    let total_compared = engine_wins + baseline_wins + ties;
    // Rows, engine lower-RMSE counts, baseline lower-RMSE counts, and ties by epistemic class.
    let by_class: Vec<(ClaimClass, [usize; 4])> = ClaimClass::ALL
        .into_iter()
        .map(|class| {
            let of = |keep: &dyn Fn(&ScoreboardRow) -> bool| {
                rows.iter().filter(|r| r.class == class && keep(r)).count()
            };
            (
                class,
                [
                    of(&|_| true),
                    of(&|r| r.winner == "engine"),
                    of(&|r| r.winner == "baseline"),
                    of(&|r| r.winner == "tie"),
                ],
            )
        })
        .collect();

    match mode {
        "json" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "protocol": "empirical-scoreboard",
                    "summary": {
                        "total_rows": rows.len(),
                        "total_compared": total_compared,
                        "engine_wins": engine_wins,
                        "baseline_wins": baseline_wins,
                        "ties": ties,
                        "no_baseline": no_baseline,
                        "unscored": unscored,
                        "by_class": by_class.iter().map(|(class, [n, engine, baseline, tie])| (
                            class.label().to_owned(),
                            json!({
                                "rows": n,
                                "engine_wins": engine,
                                "baseline_wins": baseline,
                                "ties": tie,
                                "may_say": class.may_say(),
                            }),
                        )).collect::<serde_json::Map<String, Value>>(),
                    },
                    "rows": rows,
                    "report_sha256": ecosim::checksum(include_bytes!("scoreboard.rs")),
                }))?
            );
        }
        "markdown" => {
            println!("# EcoSim empirical scoreboard\n");
            println!(
                "Summary: **{} engine lower-RMSE**, **{} baseline lower-RMSE**, **{} ties** ({} compared outcomes; {} without baseline; {} unscored).\n",
                engine_wins, baseline_wins, ties, total_compared, no_baseline, unscored
            );
            println!("| Class | Rows | Engine lower RMSE | Baseline lower RMSE | Ties |");
            println!("| --- | ---: | ---: | ---: | ---: |");
            for (class, [n, engine, baseline, tie]) in &by_class {
                println!(
                    "| {} | {n} | {engine} | {baseline} | {tie} |",
                    class.label()
                );
            }
            println!(
                "\nA stated row compares what follows from a given rate with what was measured. Lower RMSE there verifies consistency rather than forecasting the rate.\n"
            );
            println!(
                "| Outcome | Class | N | Engine RMSE | Best baseline | Baseline RMSE | Lower RMSE | Units |"
            );
            println!("| --- | --- | ---: | ---: | --- | ---: | --- | --- |");
            for r in &rows {
                let n = r.n.map_or_else(|| "—".into(), |v| v.to_string());
                let er = r
                    .engine_rmse
                    .map_or_else(|| "—".into(), |v| format!("{v:.4}"));
                let bn = r.best_baseline.as_deref().unwrap_or("—");
                let br = r
                    .best_baseline_rmse
                    .map_or_else(|| "—".into(), |v| format!("{v:.4}"));
                println!(
                    "| {} | {} | {} | {} | {} | {} | {} | {} |",
                    r.outcome,
                    r.class.label(),
                    n,
                    er,
                    bn,
                    br,
                    r.winner,
                    r.units
                );
            }
        }
        _ => {
            println!(
                "EcoSim empirical scoreboard: {} engine lower-RMSE, {} baseline lower-RMSE, {} ties ({} compared, {} unscored).\n",
                engine_wins, baseline_wins, ties, total_compared, unscored
            );
            for (class, [n, engine, baseline, tie]) in &by_class {
                println!(
                    "{:<10} {n} rows: {engine} engine lower-RMSE, {baseline} baseline lower-RMSE, {tie} ties.",
                    class.label()
                );
            }
            println!(
                "\n{:<40} {:<10} {:>4} {:>10} {:<16} {:>10} {:<9} Units",
                "Outcome", "Class", "N", "Engine", "Best baseline", "Base RMSE", "Lower"
            );
            for r in &rows {
                let n = r.n.map_or_else(|| "—".into(), |v| v.to_string());
                let er = r
                    .engine_rmse
                    .map_or_else(|| "—".into(), |v| format!("{v:.4}"));
                let bn = r.best_baseline.as_deref().unwrap_or("—");
                let br = r
                    .best_baseline_rmse
                    .map_or_else(|| "—".into(), |v| format!("{v:.4}"));
                println!(
                    "{:<40} {:<10} {:>4} {:>10} {:<16} {:>10} {:<9} {}",
                    r.outcome,
                    r.class.label(),
                    n,
                    er,
                    bn,
                    br,
                    r.winner,
                    r.units
                );
            }
        }
    }
    Ok(())
}

/// Evaluate any selectable baseline forecaster from JSON in the forecast layer.
pub(crate) fn forecast_baseline(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let req: Value = serde_json::from_slice(bytes)?;
    if req.get("baseline_forecaster").is_some() && req.get("plants").is_some() {
        // A living scenario that declares a baseline: forecast from the scenario's own inputs.
        let run = ecosim::living::Run::from_json(bytes)?;
        let forecast = run
            .baseline_forecast()?
            .ok_or("scenario declares no baseline_forecaster")?;
        println!("{}", crate::report_json(&forecast)?);
        return Ok(());
    }
    let selection: ForecasterSelection = serde_json::from_value(req["forecaster"].clone())?;
    let predictions: Vec<f64> = match &selection {
        ForecasterSelection::Mechanistic => {
            return Err("mechanistic selection should be run via living/scenario commands".into());
        }
        ForecasterSelection::InputBaseline { baseline } => {
            baseline.validate()?;
            match baseline {
                InputBaseline::PriestleyTaylor { .. } => {
                    let rows = req["forcing"].as_array().ok_or(
                        "priestley_taylor requires forcing array of {rn_minus_g_mj_m2_day, temp_c}",
                    )?;
                    let mut out = Vec::with_capacity(rows.len());
                    for row in rows {
                        let rn = row["rn_minus_g_mj_m2_day"]
                            .as_f64()
                            .ok_or("missing rn_minus_g_mj_m2_day")?;
                        let tc = row["temp_c"].as_f64().ok_or("missing temp_c")?;
                        out.push(baseline.predict_et_mm_day(rn, tc)?);
                    }
                    out
                }
                InputBaseline::IrrigationDoseRule { .. } => {
                    let doses = req["doses_mm"]
                        .as_array()
                        .ok_or("irrigation_dose_rule requires doses_mm array")?;
                    let mut out = Vec::with_capacity(doses.len());
                    for d in doses {
                        out.push(
                            baseline.predict_irrigation_contrast(
                                d.as_f64().ok_or("non-numeric dose")?,
                            )?,
                        );
                    }
                    out
                }
                InputBaseline::RainOnlyBucket { .. } => {
                    let rain: Vec<f64> = serde_json::from_value(req["rain_m"].clone())?;
                    baseline.predict_rain_only_depths(&rain)?
                }
            }
        }
        ForecasterSelection::ObservationBaseline { baseline } => match baseline {
            ObservationBaseline::PooledRate { .. } => {
                let elapsed: Vec<u64> = serde_json::from_value(req["elapsed_seconds"].clone())?;
                let mut out = Vec::with_capacity(elapsed.len());
                for s in elapsed {
                    out.push(baseline.forecast_survival_at(s)?);
                }
                out
            }
            _ => {
                let observed: Vec<f64> = serde_json::from_value(req["observed"].clone())?;
                baseline.forecast_one_step(&observed)?
            }
        },
    };
    println!(
        "{}",
        crate::report_json(&json!({
            "format": "baseline-forecast",
            "forecaster": selection,
            "predictions": predictions,
        }))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_is_placed_in_one_class_and_an_unknown_one_is_refused() {
        for (outcome, units, class) in [
            (
                "BR-Sa3 daily evapotranspiration, tower weather",
                "mm/day",
                ClaimClass::Computed,
            ),
            ("NC_Durham_11_W", "m³/m³", ClaimClass::Computed),
            (
                "seu-nico-light (development) canopy openness, nothing fitted",
                "% of sky",
                ClaimClass::Computed,
            ),
            (
                "Low-light leaf transpiration",
                "mmol H₂O m⁻² leaf s⁻¹",
                ClaimClass::Computed,
            ),
            (
                "Trema year-three height, Poço das Antas",
                "m",
                ClaimClass::Calibrated,
            ),
            (
                "fia-stands SC (held_out) live aboveground carbon change",
                "Mg C/ha",
                ClaimClass::Calibrated,
            ),
            (
                "seu-nico-light (development) leaf area index above 1 m, nothing fitted",
                "m²/m²",
                ClaimClass::Computed,
            ),
            (
                "Tarumã year-one planting survival",
                "pp",
                ClaimClass::Stated,
            ),
            (
                "Florida cross set, open",
                "fraction of flowers",
                ClaimClass::Stated,
            ),
            // What a disturbance leaves is stated, although its unit is a biomass.
            (
                "fia-stands fire (held_out) post-disturbance AGB change",
                "Mg C/ha",
                ClaimClass::Stated,
            ),
            (
                "fia-ingrowth ME (held_out) stems reaching 2.54 cm",
                "stems/ha",
                ClaimClass::Stated,
            ),
            (
                "tropical forest litterbag dry mass",
                "fraction remaining",
                ClaimClass::Stated,
            ),
        ] {
            assert_eq!(class_of(outcome, units), Some(class), "{outcome}");
        }
        assert_eq!(class_of("flowering date", "day of year"), None);
        let unknown =
            json!([{ "target": "flowering date", "support": "x", "units": "day of year" }]);
        let error = build_rows(unknown.as_array().unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("has no class"), "{error}");
    }
}
