//! Compact spatial envelopes from the exact same paired draws as the numeric report.
use super::*;
use serde::Serialize;
#[derive(Default, Serialize)]
struct Range {
    min_m: Vec<f64>,
    max_m: Vec<f64>,
}
impl Range {
    fn add(&mut self, values: Vec<f64>) {
        if self.min_m.is_empty() {
            self.min_m = values.clone();
            self.max_m = values;
        } else {
            for ((lo, hi), v) in self.min_m.iter_mut().zip(&mut self.max_m).zip(values) {
                *lo = lo.min(v);
                *hi = hi.max(v);
            }
        }
    }
}
#[derive(Default, Serialize)]
struct Sample {
    baseline: Range,
    managed: Range,
}
#[derive(Default)]
pub(super) struct Fields {
    rows: std::collections::BTreeMap<i64, Sample>,
}
impl Fields {
    pub(super) fn record(&mut self, area: f64, cells: usize, a: &State, b: &State) {
        let depths = |s: &State| {
            let mut water = vec![0.; cells];
            for layer in s.soil_m3.chunks_exact(cells) {
                for (sum, volume) in water.iter_mut().zip(layer) {
                    *sum += volume / area;
                }
            }
            water
        };
        let sample = self.rows.entry(a.at.0).or_default();
        sample.baseline.add(depths(a));
        sample.managed.add(depths(b));
    }
}
pub(crate) fn export(path: &Path) -> Result<()> {
    let bytes = crate::read_limited(path, 1024 * 1024)?;
    let plan: Manifest = serde_json::from_slice(&bytes)?;
    let source = read_scenario(path.with_file_name(&plan.scenario))?;
    let mut original = Run::from_json(&source)?;
    let grid = original.garden().grid().clone();
    if grid.cells()?.saturating_mul(plan.observe_utc_s.len()) > 262144 {
        return Err("spatial envelope exceeds 262144 cell observations".into());
    }
    let mut fields = Fields::default();
    let report = evaluate_with_fields(&plan, &source, Some(&mut fields))?;
    original.seek(plan.fork_utc_s)?;
    let mut branch = original.fork(plan.fork_utc_s)?;
    if !plan.additional_events.is_empty() {
        branch.schedule_many(plan.additional_events.clone())?;
    }
    let draws: Vec<_> = report["draws"].as_array().ok_or("missing paired rain draws")?
        .iter().map(|d| json!({"id":d["id"],"rainfall_multiplier":d["rainfall_multiplier"],"rainfall_evidence":d["rainfall_evidence"]})).collect();
    let payload = json!({"format":"rain-sensitivity-fields","quantity":"profile_water_depth_m","grid":grid,"source_sha256":original.input_hash(),
        "experiment_sha256":checksum(&bytes),"runner_sha256":checksum(include_bytes!("fields.rs")),"paired_report_sha256":checksum(&serde_json::to_vec(&report)?),
        "baseline_manifest":original.manifest_hash()?,"managed_manifest":branch.manifest_hash()?,"draws":draws,"samples":fields.rows});
    println!(
        "{}",
        serde_json::to_string(&ecosim::claim::labelled(
            &payload,
            ecosim::claim::ClaimClass::Computed
        )?)?
    );
    Ok(())
}
