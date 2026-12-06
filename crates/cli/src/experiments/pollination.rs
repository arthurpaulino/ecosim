//! Cross-study hand-pollination assay with the production timeline and its input validation.
use super::*;
pub(crate) mod florida;
use ecosim::living::{ExposureStatus, FruitCount, Run};

const SCENARIO: &[u8] = include_bytes!("../../../../data/flower-exposure.json");
const FIELD: &[u8] = include_bytes!("../../../../data/observations/passion-fruit-hand.json");

pub(crate) fn report() -> Result<Value> {
    let template: Value = serde_json::from_slice(SCENARIO)?;
    let observations: Value = serde_json::from_slice(FIELD)?;
    let fit = &template["pollination"]["hand_calibration"];
    let s: FruitCount = serde_json::from_value(fit["self_pollination"].clone())?;
    let x: FruitCount = serde_json::from_value(fit["cross_pollination"].clone())?;
    let pooled =
        (f64::from(s.fruits) + f64::from(x.fruits)) / (f64::from(s.flowers) + f64::from(x.flowers));
    let mut model = Errors::default();
    let mut blind = Errors::default();
    let mut cross_only = Errors::default();
    let mut rows = vec![];
    for row in observations["rows"]
        .as_array()
        .ok_or("missing flower field counts")?
    {
        let mut scenario = template.clone();
        let donor = match row["treatment"].as_str() {
            Some("manual_self") => 1,
            Some("manual_cross") => 2,
            _ => return Err("unknown field treatment".into()),
        };
        let mut cohort = template["pollination"]["cohorts"][0].clone();
        cohort["flowers"] = row["flowers"].clone();
        cohort["exposure"]["pollen"]["donor"] = donor.into();
        scenario["pollination"]["cohorts"] = json!([cohort]);
        let mut run = Run::from_json(&serde_json::to_vec(&scenario)?)?;
        let at = ecosim::Tick(run.state().at.0 + run.step_seconds());
        let outcomes = &run.seek(at)?.flower_outcomes;
        let [outcome] = &outcomes[..] else {
            return Err("one distinct flower cohort required".into());
        };
        if outcome.status != ExposureStatus::PollenTransferred {
            return Err("field treatment outside simulated overlap".into());
        }
        let predicted =
            outcome.expected_fruits.ok_or("missing hand calibration")? / f64::from(outcome.flowers);
        let observed = FruitCount {
            fruits: serde_json::from_value(row["fruits"].clone())?,
            flowers: outcome.flowers,
        }
        .fraction()?;
        model.add(predicted, observed);
        blind.add(pooled, observed);
        cross_only.add(x.fraction()?, observed);
        rows.push(json!({"field":row,"observed_fraction":observed,"predicted_fraction":predicted,"blind_fraction":pooled,
            "signed_error":predicted-observed,"scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?}));
    }
    Ok(
        json!({"protocol":"hand-pollination-transfer","status":"experimental","study":observations["study"],"paper":observations["paper"],
        "counts_source":observations["counts_source"],"endpoint":observations["endpoint"],"calibration":fit,
        "field_sha256":ecosim::checksum(FIELD),"template_sha256":ecosim::checksum(SCENARIO),"scoring_sha256":ecosim::checksum(include_bytes!("pollination.rs")),
        "south_florida":florida::report(pooled, x.fraction()?)?,"rows":rows,"comparison":{"target":"manual yellow passion fruit pollination","units":"fraction of flowers","support":"one independent study, two areas, manual cross only",
        "model":model.metrics()?,"baselines":{"treatment_blind":blind.metrics()?,"always_cross":cross_only.metrics()?}}}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn manual_cross_treatments_use_the_cross_only_control() {
        let result = super::report().unwrap();
        let model = &result["comparison"]["model"];
        assert_eq!(model["n"], 2);
        assert_eq!(result["comparison"]["baselines"]["always_cross"], *model);
    }
}
