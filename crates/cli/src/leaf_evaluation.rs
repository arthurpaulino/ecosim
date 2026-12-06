//! Frozen observational benchmark. Benchmarks use the same component as living runs.
use ecosim::{botany::LeafResponse, checksum};
use serde_json::{Value, json};

const DATA: &str = include_str!("../../../data/observations/sunflower-gas-exchange.csv");
const PROJECTION_HASH: &str = "c856db0c8a14900b875ccbba7896c7fbcddf460c3de0b40d9b36cc77588a96d3";
const SOURCE: &str =
    "https://raw.githubusercontent.com/cdmuir/photosynthesis/master/inst/extdata/A_Ci_Q_data_1.csv";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub(crate) struct Errors {
    n: usize,
    over: usize,
    under: usize,
    signed: f64,
    absolute: f64,
    squared: f64,
}

impl Errors {
    pub(crate) fn add(&mut self, predicted: f64, measured: f64) {
        let error = predicted - measured;
        self.n += 1;
        self.over += usize::from(error > 0.);
        self.under += usize::from(error < 0.);
        self.signed += error;
        self.absolute += error.abs();
        self.squared += error * error;
    }
    pub(crate) fn metrics(&self) -> Result<Value> {
        if self.n == 0 || !self.squared.is_finite() {
            return Err("missing observations or nonfinite error".into());
        }
        let n = self.n as f64;
        Ok(
            json!({"n":self.n,"over":self.over,"under":self.under,"exact":self.n-self.over-self.under,
                "bias":self.signed/n,"mae":self.absolute/n,"rmse":(self.squared/n).sqrt()}),
        )
    }
}

pub fn report(parameter_source: &[u8]) -> Result<Value> {
    if checksum(DATA.as_bytes()) != PROJECTION_HASH {
        return Err("observation projection checksum mismatch".into());
    }
    let doc: Value = serde_json::from_slice(parameter_source)?;
    let leaf: LeafResponse = serde_json::from_value(doc["leaf_response"].clone())?;
    let mut baseline_sum = 0.;
    let mut baseline_ids = Vec::new();
    let mut evaluation = Vec::new();
    let mut excluded = 0;
    for (index, row) in DATA.lines().skip(1).enumerate() {
        let fields: Vec<_> = row.split(',').collect();
        if fields.len() != 6 {
            return Err("unexpected columns in observation".into());
        }
        let obs: usize = fields[0].parse()?;
        let mut values = [0.; 5];
        for (out, field) in values.iter_mut().zip(&fields[1..]) {
            *out = field.parse::<f64>()?;
        }
        if obs != index + 1 || !values.iter().all(|v| v.is_finite()) {
            return Err("invalid observation identity or measurement".into());
        }
        let [ppfd, measured, co2, temperature, vpd] = values;
        if (395.0..=425.0).contains(&co2) {
            baseline_sum += measured;
            baseline_ids.push(obs);
        } else if (595.0..=605.0).contains(&co2) {
            evaluation.push((obs, ppfd, measured, co2, temperature, vpd));
        } else {
            excluded += 1;
        }
    }
    if baseline_ids.is_empty() {
        return Err("baseline treatment is empty".into());
    }
    let baseline = baseline_sum / baseline_ids.len() as f64;
    let mut model_errors = Errors::default();
    let mut baseline_errors = Errors::default();
    let mut pairs = Vec::new();
    for (obs, ppfd, measured, co2, temperature, vpd) in evaluation {
        let predicted = leaf.evaluate(ppfd)?.net_umol_co2_m2_s;
        model_errors.add(predicted, measured);
        baseline_errors.add(baseline, measured);
        pairs.push(json!({"obs":obs, "incident_ppfd_umol_m2_s":ppfd, "measured":measured, "predicted":predicted,
            "residual":predicted-measured, "sample_co2_umol_mol":co2,"leaf_temperature_c":temperature,"leaf_vpd_kpa":vpd}));
    }
    Ok(json!({
        "protocol":"sunflower-chamber-light-response","model":ecosim::botany::MODEL,
        "status":"experimental component evaluation","observable":"net leaf CO2 assimilation",
        "flux_units":"µmol CO2 m⁻² leaf s⁻¹","observed_individuals":1,
        "observation_source":SOURCE,"observation_projection_sha256":PROJECTION_HASH,
        "model_source_sha256":checksum(include_bytes!("../../engine/src/plant/botany.rs")),
        "evaluation_source_sha256":checksum(include_bytes!("leaf_evaluation.rs")),
        "parameter_source_sha256":checksum(parameter_source),"parameters":leaf,
        "evaluation_co2_range_umol_mol":[595,605],"baseline_co2_range_umol_mol":[395,425],
        "baseline_training_obs":baseline_ids,"constant_baseline":baseline,"excluded_other_co2":excluded,
        "missing_selected_fields":0,"model_metrics":model_errors.metrics()?,
        "baseline_metrics":baseline_errors.metrics()?,"pairs":pairs
    }))
}

pub fn print(parameter_source: &[u8]) -> Result<()> {
    println!("{}", crate::report_json(&report(parameter_source)?)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_bias_absolute_and_quadratic_scores() -> Result<()> {
        let mut e = Errors::default();
        assert!(e.metrics().is_err());
        e.add(1., 3.);
        e.add(4., 3.);
        e.add(2., 2.);
        let m = e.metrics()?;
        for key in ["over", "under", "exact"] {
            assert_eq!(m[key], 1);
        }
        assert_eq!(m["bias"], -1. / 3.);
        assert_eq!(m["mae"], 1.);
        assert_eq!(m["rmse"], (5_f64 / 3.).sqrt());
        Ok(())
    }
    #[test]
    fn benchmark_treatments_are_disjoint_and_all_rows_accounted_for() -> Result<()> {
        let r = report(ecosim::living::DEMO)?;
        let training = r["baseline_training_obs"].as_array().unwrap();
        let pairs = r["pairs"].as_array().unwrap();
        assert_eq!(training.len(), 32);
        assert_eq!(pairs.len(), 8);
        assert!(pairs.iter().all(|p| !training.contains(&p["obs"])));
        assert_eq!(r["excluded_other_co2"], 56);
        // Compare against the named source columns to catch exchanged light and
        // assimilation channels, across the entire selected treatment.
        let mut reader = csv::Reader::from_reader(DATA.as_bytes());
        for row in reader.deserialize::<std::collections::BTreeMap<String, String>>() {
            let row = row?;
            if (595. ..=605.).contains(&row["CO2_s"].parse::<f64>()?) {
                let id = row["obs"].parse::<u64>()?;
                let pair = pairs.iter().find(|p| p["obs"] == id).unwrap();
                assert_eq!(pair["measured"], row["A"].parse::<f64>()?);
                assert_eq!(pair["incident_ppfd_umol_m2_s"], row["Qin"].parse::<f64>()?);
            }
        }
        Ok(())
    }
}
