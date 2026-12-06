//! Conditional orchard-floor PAR interception at published treatment-mean LAI.
use super::{Errors, Result, Value, crown::optical_column, json};
use ecosim::{Tick, checksum, living::Run};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SOURCE: &str = "https://doi.org/10.3390/agronomy10050689";
const DATA: &[u8] = include_bytes!("../../../../data/observations/wa38-orchard-light.csv");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Treatment {
    factor: String,
    level: String,
    lai_2016: f64,
    intercepted_percent_2016: f64,
    lai_2017: f64,
    intercepted_percent_2017: f64,
}

#[derive(Serialize)]
struct Prediction {
    intercepted_percent: f64,
    scenario_sha256: String,
    manifest_sha256: String,
    state_sha256: String,
}

fn predict(lai: f64) -> Result<Prediction> {
    let mut scene = optical_column(
        lai,
        1.,
        "WA38 orchard. One homogeneous column with reported seasonal mean LAI and the ideal horizontal-leaf extinction. Unit incident horizontal flux is a normalization.",
        1.,
    )?;
    let forcing = &mut scene["environment"]["forcing"][0];
    forcing["direct_normal_ppfd"] = json!(0.);
    forcing["diffuse_horizontal_ppfd"] = json!(1.);
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let end = Tick(run.state().at.0 + run.step_seconds());
    let state = run.seek(end)?;
    let ground = state
        .crown_light
        .as_ref()
        .ok_or("missing orchard light column")?;
    let [transmitted] = ground.ground_ppfd.as_slice() else {
        return Err("expected one normalized field column".into());
    };
    Ok(Prediction {
        intercepted_percent: 100. * (1. - transmitted),
        state_sha256: state.hash()?,
        scenario_sha256: run.input_hash().to_owned(),
        manifest_sha256: run.manifest_hash()?,
    })
}

pub(crate) fn report() -> Result<Value> {
    let mut rows = Vec::new();
    let mut scores = BTreeMap::<String, (Errors, Errors)>::new();
    for row in csv::Reader::from_reader(DATA).deserialize::<Treatment>() {
        let row = row?;
        let earlier = predict(row.lai_2016)?;
        let later = predict(row.lai_2017)?;
        let (model, persistence) = scores.entry(row.factor.clone()).or_default();
        model.add(later.intercepted_percent, row.intercepted_percent_2017);
        persistence.add(row.intercepted_percent_2016, row.intercepted_percent_2017);
        rows.push(
            json!({"observations":row,"prediction_2016":earlier,"prediction_2017":later,
            "signed_error_pp_2016":earlier.intercepted_percent-row.intercepted_percent_2016,
            "signed_error_pp_2017":later.intercepted_percent-row.intercepted_percent_2017,
            "persistence_error_pp_2017":row.intercepted_percent_2016-row.intercepted_percent_2017}),
        );
    }
    let mut comparisons = Vec::new();
    for (factor, (model, persistence)) in scores {
        comparisons.push(json!({"target":format!("WA38 light interception, {factor}"),"units":"percentage points",
            "support":"2017 seasonal marginal means, two levels per factor, same orchard and plots across factors and years",
            "model":model.metrics()?,"baselines":{"same_level_2016":persistence.metrics()?}}));
    }
    Ok(
        json!({"protocol":"wa38-orchard-interception","source":SOURCE,"tables":[1,2],
        "interpretation":"Experimental conditional interception using seasonal mean image-derived LAI. Reference seasonal means come from full-sun line-sensor readings near trunks. Receiver offset changed between years. Factor comparisons overlap.",
        "data_sha256":checksum(DATA),"scorer_sha256":checksum(include_bytes!("orchard_light.rs")),
        "rows":rows,"comparisons":comparisons}),
    )
}
