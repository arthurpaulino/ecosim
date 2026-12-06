//! Paired management experiments with prescribed rain or plant demographic draws.
mod demographic;
pub(crate) mod fields;
use super::read_scenario;
use ecosim::{
    Tick, checksum,
    living::{Event, Run, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path, time::Instant};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    scenario: String,
    scenario_sha256: String,
    fork_utc_s: Tick,
    observe_utc_s: Vec<Tick>,
    draws: Vec<Draw>,
    additional_events: Vec<Event>,
    water_tolerance_m3: f64,
    carbon_tolerance_mol_c: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draw {
    id: String,
    rainfall_multiplier: f64,
}

fn observations(s: &State, plan: &Manifest) -> Result<Value> {
    if s.budget.water_residual_m3.abs() > plan.water_tolerance_m3
        || s.budget.carbon_residual_mol_c.abs() > plan.carbon_tolerance_mol_c
    {
        return Err(format!("budget tolerance exceeded at {}", s.at.0).into());
    }
    Ok(
        json!({"state_sha256":s.hash()?,"stored_mol_c":s.stored_carbon_mol(),
              "soil_water_m3":s.soil_m3.iter().sum::<f64>(),"budget":s.budget}),
    )
}

fn scenario_draw(scenario: &[u8], original: &Run, multiplier: f64) -> Result<Run> {
    if multiplier == 1. {
        return Ok(Run::from_json(scenario)?);
    }
    let mut d: Value = serde_json::from_slice(scenario)?;
    for interval in d["environment"]["forcing"]
        .as_array_mut()
        .ok_or("missing weather")?
    {
        let rain = multiplier * interval["rain_m"].as_f64().ok_or("missing rain depth")?;
        if !rain.is_finite() {
            return Err("rainfall scaling overflow".into());
        }
        interval["rain_m"] = json!(rain);
    }
    if let Some(parent) = original.garden().forcing_source() {
        let mut source = parent.clone();
        source.measured_variables.retain(|key| key != "rain_m");
        if !source.assumed_variables.iter().any(|key| key == "rain_m") {
            source.assumed_variables.push("rain_m".into());
        }
        source.interval_support.push_str(&format!(
            " This sensitivity draw uses prescribed rain equal to {multiplier} times each parent interval depth. Parent scenario SHA-256 {}.",
            original.input_hash()
        ));
        d["environment"]["forcing_source"] = serde_json::to_value(source)?;
    }
    Ok(Run::from_json(&serde_json::to_vec(&d)?)?)
}

fn evaluate(plan: &Manifest, source: &[u8]) -> Result<Value> {
    evaluate_with_fields(plan, source, None)
}
fn evaluate_with_fields(
    plan: &Manifest,
    source: &[u8],
    mut fields: Option<&mut fields::Fields>,
) -> Result<Value> {
    if plan.format != "paired-rain-management" || checksum(source) != plan.scenario_sha256 {
        return Err("unsupported experiment format or scenario checksum mismatch".into());
    }
    let original = Run::from_json(source)?;
    let grid = original.garden().grid();
    let cells = grid.cells()?;
    let area = grid.width_m.0.powi(2);
    let start = original.garden().start().0;
    let end = original.garden().end_exclusive().0;
    let aligned =
        |t: Tick| (start..=end).contains(&t.0) && (t.0 - start) % original.step_seconds() == 0;
    if !(1..=32).contains(&plan.draws.len())
        || !(1..=128).contains(&plan.observe_utc_s.len())
        || !aligned(plan.fork_utc_s)
        || plan
            .observe_utc_s
            .iter()
            .any(|t| !aligned(*t) || *t < plan.fork_utc_s)
        || plan.observe_utc_s.windows(2).any(|t| t[0] >= t[1])
        || [plan.water_tolerance_m3, plan.carbon_tolerance_mol_c]
            .iter()
            .any(|x| !x.is_finite() || *x < 0.)
    {
        return Err(
            "invalid experiment bounds, observation boundaries or budget tolerances".into(),
        );
    }
    let last = *plan.observe_utc_s.last().unwrap();
    if plan.additional_events.iter().any(|e| e.at > last) {
        return Err("intervention follows final observation".into());
    }
    let mut ids = BTreeSet::new();
    let mut draws = Vec::new();
    let mut final_effects = Vec::new();
    for draw in &plan.draws {
        if draw.id.trim().is_empty()
            || !ids.insert(&draw.id)
            || !draw.rainfall_multiplier.is_finite()
            || draw.rainfall_multiplier < 0.
        {
            return Err("draw needs a unique ID and finite nonnegative rainfall multiplier".into());
        }
        let mut base = scenario_draw(source, &original, draw.rainfall_multiplier)?;
        base.seek(plan.fork_utc_s)?;
        let mut managed = base.fork(plan.fork_utc_s)?;
        if !plan.additional_events.is_empty() {
            managed.schedule_many(plan.additional_events.clone())?;
        }
        let mut samples = Vec::new();
        for &at in &plan.observe_utc_s {
            let a = base.seek(at)?;
            let b = managed.seek(at)?;
            if let Some(f) = fields.as_deref_mut() {
                f.record(area, cells, a, b);
            }
            let dc = b.stored_carbon_mol() - a.stored_carbon_mol();
            if at == last {
                final_effects.push(dc);
            }
            samples.push(json!({"at_utc_s":at,"baseline":observations(a,plan)?,"managed":observations(b,plan)?,
                "managed_minus_baseline":{"stored_mol_c":dc,"transpiration_m3":b.budget.transpiration_m3-a.budget.transpiration_m3,
                "drainage_m3":b.budget.drainage_m3-a.budget.drainage_m3}}));
        }
        let rain_evidence = if draw.rainfall_multiplier != 1. {
            "prescribed_sensitivity"
        } else {
            match original.garden().forcing_source() {
                Some(s) if s.measured_variables.iter().any(|v| v == "rain_m") => {
                    "declared_measured"
                }
                Some(s) if s.assumed_variables.iter().any(|v| v == "rain_m") => "declared_assumed",
                _ => "unspecified",
            }
        };
        draws.push(json!({"id":draw.id,"rainfall_multiplier":draw.rainfall_multiplier,"rainfall_evidence":rain_evidence,"scenario_sha256":base.input_hash(),
            "baseline_manifest_sha256":base.manifest_hash()?,"managed_manifest_sha256":managed.manifest_hash()?,"observations":samples}));
    }
    let n = final_effects.len();
    Ok(
        json!({"format":plan.format,"status":"experimental prescribed sensitivity scenarios","base_scenario_sha256":plan.scenario_sha256,
        "runner_sha256":checksum(include_bytes!("ensemble.rs")),"model":original.model(),"component_sha256":original.component_hashes(),
        "base_forcing_source":original.garden().forcing_source(),
        "step_seconds":original.step_seconds(),"fork_utc_s":plan.fork_utc_s,"additional_events":plan.additional_events,
        "observed_boundary_budget_tolerances":{"water_m3":plan.water_tolerance_m3,"carbon_mol_c":plan.carbon_tolerance_mol_c},
        "closing_paired_carbon_effect_mol_c":{"draws":n,"min":final_effects.iter().copied().reduce(f64::min),
        "equal_weight_mean":final_effects.iter().map(|x| x/n as f64).sum::<f64>(),"max":final_effects.iter().copied().reduce(f64::max)},
        "draws":draws}),
    )
}

pub(super) fn study(path: &Path) -> Result<()> {
    let bytes = crate::read_limited(path, 1024 * 1024)?;
    #[derive(Deserialize)]
    struct Protocol {
        format: String,
    }
    let protocol: Protocol = serde_json::from_slice(&bytes)?;
    let clock = Instant::now();
    let result = match protocol.format.as_str() {
        "paired-demographic-management" => demographic::study(path, &bytes)?,
        "paired-rain-management" => {
            let plan: Manifest = serde_json::from_slice(&bytes)?;
            let source = read_scenario(path.with_file_name(&plan.scenario))?;
            evaluate(&plan, &source)?
        }
        _ => return Err("unsupported ensemble protocol".into()),
    };
    let elapsed = clock.elapsed().as_secs_f64();
    println!(
        "{}",
        crate::report_json(
            &json!({"manifest_sha256":checksum(&bytes),"result_sha256":checksum(&serde_json::to_vec(&result)?),
        "result":result,"elapsed_seconds":elapsed,"process_peak_rss_kib":crate::process_peak_rss_kib()})
        )?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &[u8] = include_bytes!("../../../data/physical-roots.json");
    const PLAN: &[u8] = include_bytes!("../../../data/experiments/watering.json");

    #[test]
    fn changing_rain_preserves_the_source_but_changes_its_evidence() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(SOURCE)?;
        doc["environment"]["forcing_source"] = json!({
            "provider":"provenance test fixture", "station":"synthetic station",
            "source_url":"urn:ecosim:test:rain", "projection_sha256":checksum(SOURCE),
            "interval_support":"Synthetic interval totals for this test.",
            "measured_variables":["rain_m"], "assumed_variables":["wind_east_m_s"]
        });
        let bytes = serde_json::to_vec(&doc)?;
        let original = Run::from_json(&bytes)?;
        let unchanged = scenario_draw(&bytes, &original, 1.)?;
        assert_eq!(unchanged.input_hash(), original.input_hash());
        let run = scenario_draw(&bytes, &original, 2.)?;
        let parent = original.garden().forcing_source().unwrap();
        let source = run.garden().forcing_source().unwrap();
        assert_eq!(source.projection_sha256, parent.projection_sha256);
        assert_eq!(parent.measured_variables, ["rain_m"]);
        assert!(source.measured_variables.is_empty());
        assert_eq!(source.assumed_variables, ["wind_east_m_s", "rain_m"]);
        assert!(source.interval_support.contains(original.input_hash()));
        let mut plan: Manifest = serde_json::from_slice(PLAN)?;
        plan.scenario_sha256 = original.input_hash().to_owned();
        let result = evaluate(&plan, &bytes)?;
        assert_eq!(
            result["base_forcing_source"]["measured_variables"],
            json!(["rain_m"])
        );
        for row in result["draws"].as_array().unwrap() {
            let expected = if row["rainfall_multiplier"] == 1. {
                "declared_measured"
            } else {
                "prescribed_sensitivity"
            };
            assert_eq!(row["rainfall_evidence"], expected);
        }
        doc["environment"]["forcing_source"]["assumed_variables"] = json!([]);
        doc["environment"]["forcing_source"]["measured_variables"] = json!([]);
        assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_err());
        Ok(())
    }

    #[test]
    fn draws_share_history_and_estimate_the_paired_effect() {
        let plan: Manifest = serde_json::from_slice(PLAN).unwrap();
        let a = evaluate(&plan, SOURCE).unwrap();
        assert_eq!(a, evaluate(&plan, SOURCE).unwrap());
        let mut effects = vec![];
        for draw in a["draws"].as_array().unwrap() {
            let rows = draw["observations"].as_array().unwrap();
            assert_eq!(rows[0]["baseline"], rows[0]["managed"]);
            let last = rows.last().unwrap();
            let b = &last["baseline"];
            let m = &last["managed"];
            assert_eq!(m["budget"]["rain_m3"], b["budget"]["rain_m3"]);
            assert!(
                (m["budget"]["irrigation_m3"].as_f64().unwrap()
                    - b["budget"]["irrigation_m3"].as_f64().unwrap()
                    - 0.025)
                    .abs()
                    < 1e-12
            );
            let dc = m["stored_mol_c"].as_f64().unwrap() - b["stored_mol_c"].as_f64().unwrap();
            assert_eq!(last["managed_minus_baseline"]["stored_mol_c"], dc);
            effects.push(dc);
        }
        assert!(effects.iter().all(|x| *x > 0.));
        assert!(
            (a["closing_paired_carbon_effect_mol_c"]["equal_weight_mean"]
                .as_f64()
                .unwrap()
                - effects.iter().sum::<f64>() / 3.)
                .abs()
                < 1e-12
        );
        let mut control = plan;
        control.additional_events.clear();
        let c = evaluate(&control, SOURCE).unwrap();
        for d in c["draws"].as_array().unwrap() {
            for s in d["observations"].as_array().unwrap() {
                assert_eq!(s["baseline"], s["managed"]);
            }
        }
    }
    #[test]
    fn experiments_reject_drift_invalid_draws_observations_and_unmet_tolerances() {
        for (path, value) in [
            ("/scenario_sha256", json!("changed")),
            ("/draws/1/id", json!("half-rain")),
            ("/draws/1/rainfall_multiplier", json!(-1)),
            ("/observe_utc_s/1", json!(0)),
            ("/carbon_tolerance_mol_c", json!(0)),
            ("/additional_events/0/at", json!(9999999999i64)),
        ] {
            let mut d: Value = serde_json::from_slice(PLAN).unwrap();
            *d.pointer_mut(path).unwrap() = value;
            assert!(
                evaluate(&serde_json::from_value(d).unwrap(), SOURCE).is_err(),
                "{path}"
            );
        }
    }
}
