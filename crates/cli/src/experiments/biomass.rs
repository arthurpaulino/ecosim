//! Independent 2018 harvest. Literature density is available without harvesting the tree.
use super::*;
use ecosim::allometry::{BiomassEstimate, MODEL, aboveground_mass};
use serde::Deserialize;

const HARVEST: &[u8] = include_bytes!("../../../../data/observations/caxiuana-harvest.csv");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tree {
    tag: String,
    diameter_m: f64,
    height_m: f64,
    literature_basic_kg_m3: f64,
    harvest_dry_kg: f64,
}

fn compare(harvest: &[u8]) -> Result<Value> {
    let mut errors = Errors::default();
    let mut linear = Errors::default();
    let mut rows = Vec::new();
    for record in csv::Reader::from_reader(harvest).deserialize::<Tree>() {
        let tree = record?;
        let d = 100. * tree.diameter_m;
        let BiomassEstimate::Estimated { aboveground_dry_kg } =
            aboveground_mass(d, tree.height_m, tree.literature_basic_kg_m3)
        else {
            return Err("harvest inputs outside the tree biomass model domain".into());
        };
        if !tree.harvest_dry_kg.is_finite() || tree.harvest_dry_kg <= 0. {
            return Err("expected positive harvest dry mass".into());
        }
        // Chave et al. (2014), equation 5, fixed exponent of one on the same predictors.
        let control = 0.0559 * (tree.literature_basic_kg_m3 / 1000.) * d.powi(2) * tree.height_m;
        errors.add(aboveground_dry_kg, tree.harvest_dry_kg);
        linear.add(control, tree.harvest_dry_kg);
        rows.push(json!({"tag":tree.tag,"dbh_cm":d,"height_m":tree.height_m,"literature_basic_kg_m3":tree.literature_basic_kg_m3,
            "observed_dry_kg":tree.harvest_dry_kg,"estimated_dry_kg":aboveground_dry_kg,
            "signed_error_kg":aboveground_dry_kg-tree.harvest_dry_kg,"linear_control_kg":control}));
    }
    Ok(json!({"protocol":"caxiuana-harvest","model":MODEL,
        "model_source":"https://doi.org/10.1111/gcb.12629","observation_source":"https://doi.org/10.1098/rsos.201458",
        "observation_sha256":ecosim::checksum(harvest),"implementation_sha256":ecosim::checksum(include_bytes!("../../../engine/src/plant/allometry.rs")),
        "scoring_sha256":ecosim::checksum(include_bytes!("biomass.rs")),"rows":rows,
        "comparison":{"target":"Caxiuanã tree aboveground dry mass","units":"kg/tree",
        "support":"Four large trees harvested at one Pará forest in 2018. Measured dimensions and published literature wood densities.",
        "model":errors.metrics()?,"baselines":{"published_linear_eq5":linear.metrics()?}},
        "scope":"Independent of the 2014 fit. Retrospective comparison. Heights measured after felling. Harvest masses include the study's moisture and saw-loss corrections. No growth or carbon-allocation outcome."}))
}

pub(crate) fn report() -> Result<Value> {
    compare(HARVEST)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_harvest_mass_only_changes_the_score() -> Result<()> {
        let original = report()?;
        let altered = String::from_utf8(HARVEST.to_vec())?.replace("3960.1", "1940.2");
        let revised = compare(altered.as_bytes())?;
        assert_eq!(original["comparison"]["model"]["n"], 4);
        let a = &original["rows"][0];
        let b = &revised["rows"][0];
        for key in ["estimated_dry_kg", "linear_control_kg"] {
            assert_eq!(a[key], b[key]);
        }
        assert_ne!(a["signed_error_kg"], b["signed_error_kg"]);
        Ok(())
    }
}
