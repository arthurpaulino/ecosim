//! Compare finite crowns and repeating layers under the same diffuse sky.
use super::{Errors, Result, Value, crown, gothenburg, json, orchard_cover};
use ecosim::{
    checksum,
    living::{DiffuseTransmission, LAYERED_EXTINCTION},
};
use std::collections::BTreeMap;

pub(super) fn summary(rows: Vec<Value>, scores: BTreeMap<&str, Errors>) -> Result<Value> {
    let mut metrics = json!({});
    for (key, score) in scores {
        metrics[key] = score.metrics()?;
    }
    Ok(json!({"rows":rows,"scores":metrics}))
}

fn layer(lai: f64, cover: f64) -> ecosim::Result<DiffuseTransmission> {
    DiffuseTransmission::repeating_layer(cover, LAYERED_EXTINCTION * lai / cover)
}

fn orchard() -> Result<Value> {
    let mut scores = BTreeMap::<&str, Errors>::new();
    let mut rows = vec![];
    for row in csv::Reader::from_reader(orchard_cover::DATA).deserialize::<orchard_cover::Group>() {
        let r = row?;
        let sky = layer(r.lai, r.cover)?;
        let mut predicted = json!({});
        for (key, transmission) in [
            ("horizontal", sky.horizontal),
            ("spherical", sky.spherical),
            ("full", (-LAYERED_EXTINCTION * r.lai).exp()),
            ("opaque", 1. - r.cover),
        ] {
            let value = 100. * (1. - transmission);
            scores
                .entry(key)
                .or_default()
                .add(value, 100. * r.interception);
            predicted[key] = json!(value);
        }
        rows.push(
            json!({"group":r.group,"observed_pct":100.*r.interception,"predicted_pct":predicted}),
        );
    }
    summary(rows, scores)
}

fn forest() -> Result<Value> {
    let plots = csv::Reader::from_reader(crown::DATA)
        .deserialize::<crown::Plot>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut scores = BTreeMap::<&str, Errors>::new();
    let mut rows = vec![];
    for r in &plots {
        let train = plots
            .iter()
            .filter(|s| s.site != r.site)
            .collect::<Vec<_>>();
        let k = crown::fit(&train)?;
        let sky = layer(r.litterfall_lai, 1.)?;
        let mut predicted = json!({});
        for (key, t) in [
            ("horizontal", sky.horizontal),
            ("spherical", sky.spherical),
            ("unit", (-r.litterfall_lai).exp()),
            ("calibrated", (-k * r.litterfall_lai).exp()),
        ] {
            scores
                .entry(key)
                .or_default()
                .add(100. * t, 100. * r.par_transmitted);
            predicted[key] = json!(100. * t);
        }
        rows.push(json!({"site":r.site,"treatment":r.treatment,"observed_pct":100.*r.par_transmitted,"predicted_pct":predicted}));
    }
    summary(rows, scores)
}

pub(crate) fn report() -> Result<Value> {
    Ok(json!({"protocol":"diffuse-sky","units":"pp",
        "status":"Conditional tree transmission. Orchard interception and forest transmission assume all light is diffuse.",
        "input_hashes":{"trees":checksum(gothenburg::DATA),"orchard":checksum(orchard_cover::DATA),"forest":checksum(crown::DATA)},
        "stated":{"layer_extinction":LAYERED_EXTINCTION,"rays":64,"north_m":2.},
        "trees":gothenburg::diffuse()?,"orchard":orchard()?,"forest":forest()?}))
}
