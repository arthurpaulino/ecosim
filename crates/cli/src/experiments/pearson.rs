//! Retrospective forecast of a closed old-pine cohort over two equal census intervals.
use super::*;
use ecosim::{checksum, cohort::Projection, living::Run};
use serde::Deserialize;
use std::collections::BTreeMap;

const EARLY: &[u8] = include_bytes!("../../../../data/sites/pearson/early.csv");
const FOLLOWUP: &[u8] = include_bytes!("../../../../data/sites/pearson/followup.csv");
const TRUMBULL: &[u8] =
    include_bytes!("../../../../data/sites/mount-trumbull/old-pine-survival.csv");
const SCAFFOLD: &[u8] = include_bytes!("../../../../data/stand-classes.json");
// January 1 only encodes census years. Individual dates were not published in Table 1.
const START: i64 = 1_072_915_200;
const END: i64 = 1_451_606_400;

#[derive(Deserialize)]
struct Arm {
    arm: String,
    live_1992: u32,
    deaths_through_2004: u32,
}

impl Arm {
    fn live_2004(&self) -> u32 {
        self.live_1992 - self.deaths_through_2004
    }
    fn probability(&self) -> f64 {
        f64::from(self.live_2004()) / f64::from(self.live_1992)
    }
    fn scenario(&self) -> Result<Vec<u8>> {
        let mut site: Value = serde_json::from_slice(SCAFFOLD)?;
        let mut p = site["plants"][0].clone();
        let scale = f64::from(self.live_2004())
            / p["cohort"]["stems"]
                .as_f64()
                .ok_or("missing scaffold count")?;
        for pool in ["structural_mol_c", "reserve_mol_c"] {
            p[pool] = json!(scale * p[pool].as_f64().ok_or("missing scaffold pool")?);
        }
        p["cohort"]["established_at"] = Value::Null;
        p["cohort"]["stems"] = json!(self.live_2004());
        p["cohort"]["taxon"] = json!("Pinus ponderosa");
        p["cohort"]["provenance"] = json!(format!(
            "G. A. Pearson Natural Area, {} arm, 2004 count reconstructed from Table 1, doi:10.1002/eap.2717. Old trees pooled across plots. Geometry, carbon, weather and location are a synthetic replay scaffold.",
            self.arm
        ));
        site["plants"] = json!([p]);
        site["step_seconds"] = json!(10800);
        site["environment"]["forcing"][0]["start"] = json!(START);
        site["environment"]["forcing"][0]["end"] = json!(END);
        site["demography"]["censuses"] = json!([{"id":1,"start":START,"at":END,"members":[1],"survival":self.probability(),"provenance":"Repeat observed 1992–2004 survival once over 2004–2016, conditional on previous treatment. No fire or drought injury mechanism."}]);
        let mut bytes = serde_json::to_vec_pretty(&site)?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

fn arms() -> Result<Vec<Arm>> {
    let mut rows = Vec::new();
    for row in csv::Reader::from_reader(EARLY).deserialize::<Arm>() {
        let arm = row?;
        if arm.deaths_through_2004 >= arm.live_1992 || rows.iter().any(|a: &Arm| a.arm == arm.arm) {
            return Err("invalid or duplicate Pearson opening cohort".into());
        }
        rows.push(arm);
    }
    Ok(rows)
}

pub(crate) fn scenario(name: &str) -> Result<Vec<u8>> {
    arms()?
        .into_iter()
        .find(|arm| arm.arm == name)
        .ok_or("expected control, thin or full")?
        .scenario()
}

#[derive(Deserialize)]
struct Outcome {
    arm: String,
    additional_deaths_through_2016: u32,
}

fn pooled_counts(arms: &[Arm]) -> (u32, u32) {
    (
        arms.iter().map(|r| r.live_1992).sum(),
        arms.iter().map(Arm::live_2004).sum(),
    )
}

pub(crate) fn report() -> Result<Value> {
    let arms = arms()?;
    let mut outcomes = BTreeMap::new();
    for row in csv::Reader::from_reader(FOLLOWUP).deserialize::<Outcome>() {
        let row = row?;
        if outcomes
            .insert(row.arm, row.additional_deaths_through_2016)
            .is_some()
        {
            return Err("duplicate Pearson follow-up cohort".into());
        }
    }
    let (before, after) = pooled_counts(&arms);
    let common = f64::from(after) / f64::from(before);
    let (mut model, mut pooled, mut persistence) =
        (Errors::default(), Errors::default(), Errors::default());
    let mut rows = Vec::new();
    for arm in arms {
        let opening = arm.live_2004();
        let expected = Projection::new(opening, arm.probability(), 1)?.expected_survivors;
        let baseline = Projection::new(opening, common, 1)?.expected_survivors;
        let bytes = arm.scenario()?;
        let mut run = Run::from_json(&bytes)?;
        let state = run.seek(ecosim::Tick(END))?;
        let realized: u32 = state.plants.iter().map(|p| p.stems()).sum();
        if !(expected.floor() as u32..=expected.ceil() as u32).contains(&realized) {
            return Err("living census disagrees with grouped survival projection".into());
        }
        let deaths = outcomes
            .remove(&arm.arm)
            .ok_or("missing Pearson follow-up")?;
        let observed = opening
            .checked_sub(deaths)
            .ok_or("more follow-up deaths than opening stems")?;
        model.add(expected, f64::from(observed));
        pooled.add(baseline, f64::from(observed));
        persistence.add(f64::from(opening), f64::from(observed));
        rows.push(json!({"arm":arm.arm,"live_1992":arm.live_1992,"live_2004":opening,"survival_input":arm.probability(),
          "expected_live_2016":expected,"pooled_rate_live_2016":baseline,"no_loss_live_2016":opening,"observed_live_2016":observed,
          "keyed_live_2016":realized,"state_sha256":state.hash()?,"scenario_sha256":checksum(&bytes),"manifest_sha256":run.manifest_hash()?}));
    }
    if !outcomes.is_empty() {
        return Err("follow-up without opening cohort".into());
    }
    Ok(
        json!({"protocol":"pearson-old-pine-survival","status":"retrospective within-site temporal evaluation","arms":rows,
      "comparison":{"target":"Pearson old pines alive in 2016","units":"trees","support":"three treatment totals at one site; twelve years after the 2004 census","model":model.metrics()?,
      "baselines":{"pooled_early_survival":pooled.metrics()?,"no_further_loss":persistence.metrics()?}},
      "opening_sha256":checksum(EARLY),"evaluation_sha256":checksum(FOLLOWUP),"experiment_code_sha256":checksum(include_bytes!("pearson.rs"))}),
    )
}

#[derive(Deserialize)]
struct AreaSurvival {
    area: String,
    survival_pct: f64,
}

/// External retrospective check on proportions. The target reports densities and rounded survival,
/// so the source probability can be evaluated without reconstructing individual target trees.
pub(crate) fn transfer() -> Result<Value> {
    let (opening, living) = pooled_counts(&arms()?);
    let interval_survival = f64::from(living) / f64::from(opening);
    let annual = interval_survival.powf(1.0 / 12.0);
    let forecast = 100.0 * Projection::new(opening, annual, 21)?.interval_survival;
    let mut model = Errors::default();
    let mut no_loss = Errors::default();
    let mut rows = Vec::new();
    for row in csv::Reader::from_reader(TRUMBULL).deserialize::<AreaSurvival>() {
        let area = row?;
        if !(0.0..=100.0).contains(&area.survival_pct) {
            return Err("invalid Mount Trumbull survival percentage".into());
        }
        model.add(forecast, area.survival_pct);
        no_loss.add(100.0, area.survival_pct);
        rows.push(
            json!({"area":area.area,"observed_pct":area.survival_pct,"predicted_pct":forecast,
                         "error_pp":forecast-area.survival_pct}),
        );
    }
    Ok(json!({
        "protocol":"pearson-trumbull-old-pine-transfer",
        "interpretation":"Retrospective cross-site projection under constant mortality. The source and target census windows overlap. Fire effects and an area-specific treatment response are unresolved.",
        "source":{"opening":opening,"survived":living,"years":12,"annual_survival":annual,"sha256":checksum(EARLY)},
        "target":{"years":21,"outcomes_sha256":checksum(TRUMBULL),"doi":"10.1111/rec.14181","table":2,"species":"Pinus ponderosa"},
        "rows":rows,"comparison":{"target":"Mt. Trumbull old pine survival","units":"pp",
        "support":"two area percentages for old ponderosa pine in one independent landscape",
        "model":model.metrics()?,"baselines":{"no_further_loss":no_loss.metrics()?}},
        "experiment_code_sha256":checksum(include_bytes!("pearson.rs")),
        "projection_code_sha256":checksum(include_bytes!("../../../engine/src/community/cohort.rs"))
    }))
}
