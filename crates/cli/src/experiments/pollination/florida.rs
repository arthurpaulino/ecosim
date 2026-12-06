//! Paired hand self/cross exposures in Hardin's three South Florida plantings.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::Write;

const FIELD: &[u8] = include_bytes!("../../../../../data/observations/passion-fruit-florida.json");

#[derive(Deserialize)]
struct Study {
    study: String,
    source: String,
    endpoint: String,
    external_cross_source: String,
    projection: String,
    pairs: Vec<Pair>,
}

#[derive(Deserialize, Serialize)]
struct Pair {
    site: String,
    aftercare: String,
    selfed: FruitCount,
    crossed: FruitCount,
}

impl Pair {
    fn id(&self) -> String {
        format!("{}-{}", self.site, self.aftercare)
    }
}

fn scenario(study: &Study, pair: &Pair) -> Result<Vec<u8>> {
    let mut scene: Value = serde_json::from_slice(SCENARIO)?;
    // The second local stem in the generic assay is unnecessary for imported pollen.
    scene["plants"]
        .as_array_mut()
        .ok_or("missing local recipients")?
        .truncate(1);
    let start = scene["environment"]["forcing"][0]["start"]
        .as_i64()
        .ok_or("missing start")?;
    let step = scene["step_seconds"]
        .as_i64()
        .ok_or("missing integration step")?;
    scene["environment"]["forcing"][0]["end"] = json!(start + step);
    let plan = &mut scene["pollination"];
    plan["provenance"] = json!(format!(
        "Hardin (1987), site {}, {} after hand treatment. Two disjoint flower batches on one representative recipient. Generic geometry, synthetic timing and weather. The elapsed time to field inspection is outside the simulated exposure interval. {}",
        pair.site, pair.aftercare, study.source
    ));
    let cohorts = &mut plan["cohorts"];
    cohorts[0]["flowers"] = json!(pair.selfed.flowers);
    cohorts[1]["flowers"] = json!(pair.crossed.flowers);
    cohorts[1]["exposure"]["pollen"]["donor"] =
        json!({"external_cross_source":study.external_cross_source});
    let mut bytes = serde_json::to_vec_pretty(&scene)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn export(id: &str) -> Result<()> {
    let study: Study = serde_json::from_slice(FIELD)?;
    let pair = study.pairs.iter().find(|p| p.id() == id).ok_or(
        "unknown Florida site-treatment pair (use F, B or W followed by -bagged or -open)",
    )?;
    Ok(std::io::stdout()
        .lock()
        .write_all(&scenario(&study, pair)?)?)
}

#[derive(Default)]
struct Scores {
    model: Errors,
    blind: Errors,
    always_cross: Errors,
}
impl Scores {
    fn add(&mut self, observed: f64, model: f64, blind: f64, always_cross: f64) {
        self.model.add(model, observed);
        self.blind.add(blind, observed);
        self.always_cross.add(always_cross, observed);
    }
    fn comparison(&self, outcome: &str, aftercare: &str) -> Result<Value> {
        Ok(
            json!({"target":format!("Florida {outcome}, {aftercare}"),"units":"fraction of flowers",
            "support":format!("Three sites in one field study, {aftercare} after hand treatment. Equal site weights."),
            "model":self.model.metrics()?, "baselines":{"treatment_blind":self.blind.metrics()?,"always_cross":self.always_cross.metrics()?}}),
        )
    }
}

fn predicted_fraction(
    outcome: &ecosim::living::FlowerOutcome,
    cohort: u32,
    flowers: u32,
) -> Result<f64> {
    if outcome.status != ExposureStatus::PollenTransferred
        || outcome.cohort != cohort
        || outcome.flowers != flowers
    {
        return Err("unmatched Florida flower exposure".into());
    }
    Ok(outcome.expected_fruits.ok_or("missing hand estimate")? / f64::from(flowers))
}

pub(super) fn report(blind: f64, always_cross: f64) -> Result<Value> {
    let study: Study = serde_json::from_slice(FIELD)?;
    let mut rows = Vec::new();
    let mut comparisons = Vec::new();
    for aftercare in ["bagged", "open"] {
        let mut self_scores = Scores::default();
        let mut cross_scores = Scores::default();
        let mut contrast_scores = Scores::default();
        for pair in study.pairs.iter().filter(|p| p.aftercare == aftercare) {
            let mut run = Run::from_json(&scenario(&study, pair)?)?;
            let end = run.garden().end_exclusive();
            let state = run.seek(end)?;
            let [selfed, crossed] = &state.flower_outcomes[..] else {
                return Err("expected paired manual self and cross exposures".into());
            };
            let predicted_self = predicted_fraction(selfed, 1, pair.selfed.flowers)?;
            let predicted_cross = predicted_fraction(crossed, 2, pair.crossed.flowers)?;
            let predicted_contrast = predicted_cross - predicted_self;
            let observed_self = pair.selfed.fraction()?;
            let observed_cross = pair.crossed.fraction()?;
            let contrast = observed_cross - observed_self;
            self_scores.add(observed_self, predicted_self, blind, always_cross);
            cross_scores.add(observed_cross, predicted_cross, blind, always_cross);
            contrast_scores.add(contrast, predicted_contrast, 0., 0.);
            rows.push(json!({"id":pair.id(),"field":pair,
                "self":{"predicted":predicted_self,"observed":observed_self,"signed_error":predicted_self-observed_self},
                "cross":{"predicted":predicted_cross,"observed":observed_cross,"signed_error":predicted_cross-observed_cross},
                "cross_minus_self":{"predicted":predicted_contrast,"observed":contrast,"signed_error":predicted_contrast-contrast},
                "at":end,"state_sha256":state.hash()?,"manifest_sha256":run.manifest_hash()?,"scenario_sha256":run.input_hash()}));
        }
        comparisons.push(self_scores.comparison("self set", aftercare)?);
        comparisons.push(cross_scores.comparison("cross set", aftercare)?);
        comparisons.push(contrast_scores.comparison("cross minus self", aftercare)?);
    }
    if rows.len() != study.pairs.len() {
        return Err("unrecognized post-treatment exposure in Florida observations".into());
    }
    Ok(
        json!({"protocol":"hardin-hand-pollination","status":"experimental","study":study.study,
        "source":study.source,"endpoint":study.endpoint,"projection":study.projection,
        "cross_pollen_source":study.external_cross_source,"field_sha256":ecosim::checksum(FIELD),
        "scoring_sha256":ecosim::checksum(include_bytes!("florida.rs")),
        "baselines":{"treatment_blind":blind,"always_cross":always_cross},"rows":rows,"comparisons":comparisons}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fruit_counts_are_withheld_from_the_exposure_scenario() -> Result<()> {
        let mut study: Study = serde_json::from_slice(FIELD)?;
        let before = scenario(&study, &study.pairs[0])?;
        let pair = &mut study.pairs[0];
        pair.selfed.fruits = pair.selfed.flowers - pair.selfed.fruits;
        pair.crossed.fruits = pair.crossed.flowers - pair.crossed.fruits;
        assert_eq!(before, scenario(&study, &study.pairs[0])?);
        Ok(())
    }
}
