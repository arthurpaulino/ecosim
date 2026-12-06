//! Evaluate dry-mass disappearance on destructive litterbag samples.
use super::*;
use ecosim::living::LeafDecay;
use serde::Deserialize;
const FIELD: &[u8] = include_bytes!("../../../../data/observations/litter-remaining.json");
const SCENARIO: &[u8] = include_bytes!("../../../../data/leaf-litter.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    study: String,
    stand: String,
    days: u32,
    remaining: f64,
    source: String,
    support: String,
}

pub(crate) fn report() -> Result<Value> {
    let config: Value = serde_json::from_slice(SCENARIO)?;
    let fit: LeafDecay = serde_json::from_value(config["leaf_decay"].clone())?;
    let per_day = config["leaf_decay"]["per_day"]
        .as_f64()
        .ok_or("missing decay rate")?;
    let mut study_errors = std::collections::BTreeMap::<String, Errors>::new();
    let mut model = Errors::default();
    let mut persistence = Errors::default();
    let mut linear = Errors::default();
    let mut rows = vec![];
    for endpoint in serde_json::from_slice::<Vec<Endpoint>>(FIELD)? {
        if endpoint.days == 0 || !(0. ..=1.).contains(&endpoint.remaining) {
            return Err("invalid litterbag endpoint".into());
        }
        let observed = endpoint.remaining;
        let predicted = fit.remaining_fraction(i64::from(endpoint.days) * 86400)?;
        let straight = (1. - per_day * f64::from(endpoint.days)).max(0.);
        model.add(predicted, observed);
        study_errors
            .entry(endpoint.study.clone())
            .or_default()
            .add(predicted, observed);
        persistence.add(1., observed);
        linear.add(straight, observed);
        rows.push(json!({"study":endpoint.study,"stand":endpoint.stand,"days":endpoint.days,"support":endpoint.support,"source":endpoint.source,
            "observed_remaining":observed,"predicted_remaining":predicted,"linear_remaining":straight,"signed_error":predicted-observed}));
    }
    let mut studies = vec![];
    for (study, errors) in study_errors {
        studies.push(json!({"study":study,"equal_stand_metrics":errors.metrics()?}));
    }
    Ok(
        json!({"protocol":"litterbag-transfer","status":"experimental","unit":"fraction of initial dry mass remaining","calibration":config["leaf_decay"],
        "field_sha256":ecosim::checksum(FIELD),"template_sha256":ecosim::checksum(SCENARIO),"scoring_sha256":ecosim::checksum(include_bytes!("litter.rs")),
        "process_sha256":ecosim::checksum(include_bytes!("../../../engine/src/soil/litter.rs")),
        "rows":rows,"studies":studies,"unscored":[{"site":"Itu","reason":"Treatment-specific final observed dry mass requires a numerical endpoint. Table 5 gives fitted rates and half-lives."}],
        "comparison":{"target":"tropical forest litterbag dry mass","units":"fraction remaining","support":"three stand endpoints, two independent studies, mixed substrate and duration",
            "model":model.metrics()?,"baselines":{"persistence":persistence.metrics()?,"linear_loss":linear.metrics()?}}}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_field_stands_use_the_declared_exposure_duration() {
        let r = super::report().unwrap();
        let rows = r["rows"].as_array().unwrap();
        assert!(!rows.is_empty());
        let daily_rate = r["calibration"]["per_day"].as_f64().unwrap();
        for row in rows {
            let days = row["days"].as_f64().unwrap();
            let expected = (-daily_rate * days).exp();
            assert!((row["predicted_remaining"].as_f64().unwrap() - expected).abs() < 1e-12);
        }
    }
}
