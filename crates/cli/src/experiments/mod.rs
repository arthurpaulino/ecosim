//! Field experiments and explicit scenario exports. Their fitted coefficients are local to each protocol.
pub(crate) mod biomass;
pub(crate) mod bird_flights;
pub(crate) mod chamber_water;
pub(crate) mod crown;
pub(crate) mod diffuse;
mod drydown;
pub(crate) use drydown::burnley;
pub(crate) mod fair_hill;
pub(crate) mod fia_disturbances;
pub(crate) mod fia_ingrowth;
pub(crate) mod fia_stand_disturbances;
pub(crate) mod fia_stands;
pub(crate) mod fia_succession;
pub(crate) mod fia_trees;
pub(crate) mod flux_sites;
pub(crate) mod flux_towers;
pub(crate) mod gothenburg;
mod grass;
pub(crate) mod harvest_partition;
mod light;
pub(crate) mod litter;
pub(crate) mod orchard_cover;
pub(crate) mod orchard_light;
pub(crate) mod pearson;
pub(crate) mod pollination;
pub(crate) mod psii;
pub(crate) mod reliability;
pub(crate) mod roof;
pub(crate) mod seu_nico_light;
pub(crate) mod shorea_growth;
pub(crate) mod shorea_spatial;
pub(crate) mod survival;
mod water;
mod woody;
use super::leaf_evaluation::Errors;
use ecosim::botany::LeafResponse;
use serde_json::{Value, json};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) fn chamber_water_report() -> Result<Value> {
    chamber_water::report(&light::chamber_transfer()?)
}

pub(crate) fn soil_training() -> Result<()> {
    println!(
        "{}",
        crate::report_json(&drydown::transfer::forward::summer::train()?)?
    );
    Ok(())
}
pub(crate) fn season_transfer() -> Result<()> {
    println!(
        "{}",
        crate::report_json(&drydown::transfer::forward::summer::july::seasonal::report()?)?
    );
    Ok(())
}
pub(crate) fn july(id: Option<&str>) -> Result<()> {
    let output = drydown::transfer::forward::summer::july::report(id)?;
    if id.is_some() {
        // --scenario emits a strict engine input, without report metadata.
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("{}", crate::report_json(&output)?);
    }
    Ok(())
}
fn frozen_leaf() -> Result<LeafResponse> {
    let scenario: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    Ok(serde_json::from_value(scenario["leaf_response"].clone())?)
}
pub(super) fn print() -> Result<()> {
    println!(
        "{}",
        crate::report_json(&json!({
            "protocol":"field-check","status":"experimental",
            "default_parameters_sha256":ecosim::checksum(ecosim::living::DEMO),
            "source_sha256":{"leaf":ecosim::checksum(include_bytes!("light.rs")),
                "co2":ecosim::checksum(include_bytes!("grass.rs")),"soil":ecosim::checksum(include_bytes!("water.rs")),
                "leaf_engine":ecosim::checksum(include_bytes!("../../../engine/src/plant/botany.rs")),
                "garden_engine":ecosim::checksum(include_bytes!("../../../engine/src/environment/garden.rs"))},
            "light":light::chamber_transfer()?,"grass":grass::evaluate()?,"soil":water::evaluate()?,"drydown":drydown::evaluate()?,"drydown_spatial_transfer":drydown::transfer::report()?
        }))?
    );
    Ok(())
}
pub(super) fn harvard(path: &str) -> Result<()> {
    println!(
        "{}",
        crate::report_json(&light::evaluate(&super::read_limited(path, 1024 * 1024)?)?)?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_observations_and_splits() -> Result<()> {
        let g = grass::evaluate()?;
        assert_eq!(
            g["projection_sha256"],
            "43577d37505fca9b9a6cc40b3dbd48338932b46e1c7ab64c5a9a6755bd554d14"
        );
        assert_eq!(g["co2_metrics"]["n"], 14);
        // The digest above pins the file's bytes. These two readings pin how rows are
        // joined to groups: each must be the reserved Control plant of its population at
        // the stated CO₂ level. A swapped treatment or population changes them.
        assert_eq!(g["excluded_chilled_plants"], 6);
        for (group, population, pair, co2_ul_l, observed) in [
            (0, "Quebec", 0, 95., 16.2),
            (1, "Mississippi", 6, 1000., 27.8),
        ] {
            let group = &g["groups"][group];
            assert_eq!(group["population"], population);
            assert_eq!(group["holdout_plant"], 3);
            assert_eq!(group["training_plants"], serde_json::json!([1, 2]));
            assert_eq!(group["pairs"].as_array().unwrap().len(), 7);
            assert_eq!(group["pairs"][pair]["co2_ul_l"], co2_ul_l);
            assert_eq!(group["pairs"][pair]["observed"], observed);
        }
        let engine = grass::engine_report()?;
        assert_eq!(engine["engine_metrics"], g["frozen_light_only_metrics"]);
        assert_ne!(engine["engine_metrics"], g["co2_metrics"]);
        for (row, group) in engine["comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .zip(g["groups"].as_array().unwrap())
        {
            let mut expected = Errors::default();
            let mut control = Errors::default();
            for pair in group["pairs"].as_array().unwrap() {
                let observed = pair["observed"].as_f64().unwrap();
                expected.add(
                    g["frozen_light_only_prediction"].as_f64().unwrap(),
                    observed,
                );
                control.add(group["training_mean"].as_f64().unwrap(), observed);
            }
            assert_eq!(row["model"], expected.metrics()?);
            assert_eq!(row["baselines"]["training_mean"], control.metrics()?);
        }
        let w = water::evaluate()?;
        assert_eq!(
            w["projection_sha256"],
            "f157b6cd60da336c5241a9f4660d610d45768cb51c1e9eb695708807496fa4d2"
        );
        let days = w["pairs"].as_array().unwrap();
        assert_eq!(days.len(), 31);
        assert_eq!(days[0]["persistence"], w["initial_vwc"]);
        for d in days.windows(2) {
            assert_eq!(d[1]["persistence"], d[0]["observed"]);
        }
        let l = light::chamber_transfer()?;
        assert_eq!(
            l["test_projection_sha256"],
            "e6a22033ba7c4c754c5f9a205dedb842ef6e9204038e898fb5615a1f51487165"
        );
        assert_eq!(l["acquisition_holdout"]["fitted_metrics"]["n"], 10);
        assert_eq!(l["acquisition_holdout"]["training_points"], 32);
        Ok(())
    }
}
