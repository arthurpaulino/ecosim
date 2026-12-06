//! Retrospective tests of transferring reported planting survival across sites and ages.
use super::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const SOURCE: &[u8] = include_bytes!("../../../../data/sites/dois-vizinhos/shared-survival.csv");
const TARGET: &[u8] = include_bytes!("../../../../data/sites/paraguacu-paulista/survival.csv");
const TARUMA: &[u8] = include_bytes!("../../../../data/sites/taruma/survival.csv");

#[derive(Deserialize)]
struct YearOne {
    species: String,
    year1_pct: f64,
}

#[derive(Default)]
struct TransferScores {
    model: Errors,
    no_losses: Errors,
    source_mean: Errors,
}

impl TransferScores {
    fn observe(&mut self, predicted: f64, source_mean: f64, observed: f64) {
        self.model.add(predicted, observed);
        self.no_losses.add(100., observed);
        self.source_mean.add(source_mean, observed);
    }

    fn comparison(&self, target: &str, support: &str) -> Result<Value> {
        Ok(json!({"target":target,"units":"pp","support":support,
            "model":self.model.metrics()?,"baselines":{"no_losses":self.no_losses.metrics()?,
            "source_mean":self.source_mean.metrics()?}}))
    }
}
#[derive(Deserialize)]
struct Target {
    species: String,
    spacing: String,
    year1_pct: f64,
    year2_pct: f64,
    year3_pct: f64,
}

pub(crate) fn report() -> Result<Value> {
    let mut rates = BTreeMap::new();
    for row in csv::Reader::from_reader(SOURCE).deserialize::<YearOne>() {
        let row = row?;
        if !(0. ..=100.).contains(&row.year1_pct)
            || rates.insert(row.species, row.year1_pct).is_some()
        {
            return Err("invalid source survival row".into());
        }
    }
    if rates.len() != 5 {
        return Err("source overlap roster mismatch".into());
    }
    let source_mean = rates.values().sum::<f64>() / rates.len() as f64;
    let mut rows = BTreeSet::new();
    let mut shared = TransferScores::default();
    let mut species = BTreeMap::<String, Errors>::new();
    let mut forecast = [Errors::default(), Errors::default()];
    let mut persistence = [Errors::default(), Errors::default()];
    let mut pairs = Vec::new();
    let mut ages = Vec::new();
    let mut dispersion = BTreeMap::new();
    for (name, p) in &rates {
        dispersion.insert(name, ecosim::cohort::Projection::new(35, *p / 100., 1)?);
    }
    for row in csv::Reader::from_reader(TARGET).deserialize::<Target>() {
        let row = row?;
        if !rows.insert((row.species.clone(), row.spacing.clone()))
            || !["2x1", "2x2", "2x3"].contains(&row.spacing.as_str())
            || ![row.year1_pct, row.year2_pct, row.year3_pct]
                .iter()
                .all(|p| (0. ..=100.).contains(p))
        {
            return Err("invalid or duplicate target survival row".into());
        }
        if let Some(&p) = rates.get(&row.species) {
            shared.observe(p, source_mean, row.year1_pct);
            species
                .entry(row.species.clone())
                .or_default()
                .add(p, row.year1_pct);
            pairs.push(json!({"species":row.species,"spacing_m":row.spacing,"predicted_pct":p,"observed_pct":row.year1_pct,"signed_error_pp":p-row.year1_pct}));
        }
        for (i, observed) in [row.year2_pct, row.year3_pct].into_iter().enumerate() {
            let year = i + 2;
            let predicted = 100.
                * ecosim::cohort::Projection::new(1, row.year1_pct / 100., year as u32)?
                    .interval_survival;
            forecast[i].add(predicted, observed);
            persistence[i].add(row.year1_pct, observed);
            ages.push(json!({"species":row.species,"spacing_m":row.spacing,"year":year,"initial_pct":row.year1_pct,"observed_pct":observed,"predicted_pct":predicted,"signed_error_pp":predicted-observed}));
        }
    }
    if rows.len() != 18 || pairs.len() != 15 || species.len() != 5 {
        return Err("target roster mismatch".into());
    }
    let by_species = species
        .into_iter()
        .map(|(s, e)| Ok((s, e.metrics()?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut comparisons = vec![shared.comparison(
        "year-one planting survival transfer",
        "five shared taxa, three spacing means each, one target site",
    )?];
    for i in 0..2 {
        comparisons.push(json!({"target":format!("local repeat survival to year {}",i+2),"units":"pp","support":"six taxa, three spacing means each, same planting","model":forecast[i].metrics()?,"baselines":{"persist_year_one":persistence[i].metrics()?}}));
    }
    let mut taruma = TransferScores::default();
    let mut taruma_pairs = BTreeMap::new();
    for row in csv::Reader::from_reader(TARUMA).deserialize::<YearOne>() {
        let row = row?;
        let p = *rates
            .get(&row.species)
            .ok_or("unknown Tarumã transfer species")?;
        if !(0. ..=100.).contains(&row.year1_pct) || taruma_pairs.contains_key(&row.species) {
            return Err("invalid or duplicate Tarumã survival row".into());
        }
        taruma.observe(p, source_mean, row.year1_pct);
        taruma_pairs.insert(
            row.species,
            json!({"observed_pct":row.year1_pct,
            "predicted_pct":p,"signed_error_pp":p-row.year1_pct}),
        );
    }
    let unrepresented: Vec<_> = rates
        .keys()
        .filter(|s| !taruma_pairs.contains_key(*s))
        .collect();
    comparisons.push(taruma.comparison(
        "Tarumã year-one planting survival",
        "two species-level twelve-month percentages from one riparian planting",
    )?);
    Ok(
        json!({"protocol":"restoration-survival-transfer","status":"experimental, retrospective","comparisons":comparisons,"source_mean_pct":source_mean,"by_species_year_one":by_species,"transfer_pairs":pairs,"local_age_pairs":ages,
        "taruma":{"source":"https://www.infraestruturameioambiente.sp.gov.br/institutoflorestal/wp-content/uploads/sites/234/2004/01/IF-c19.pdf#page=15","source_table":"Table 3, column s (%), twelve months","data_sha256":ecosim::checksum(TARUMA),"pairs":taruma_pairs,"source_species_absent_from_table":unrepresented},
        "conditional_count_moments":{"initial_plants":35,"by_species":dispersion,"interpretation":"Analytical mean and variance conditional on independent survival at the source fraction. Block correlation, measurement and cross-site transfer uncertainty are unresolved."},
        "source":"https://doi.org/10.1590/0103-8478cr20220066","target":"https://www.infraestruturameioambiente.sp.gov.br/institutoflorestal/wp-content/uploads/sites/234/2004/01/IF-c23.pdf#page=6",
        "limitations":"Two source-site replantings. Published occupancy has an uncertain relationship to original-cohort survival. Rounded target percentages and repeated ages within a single planting.",
        "source_data_sha256":ecosim::checksum(SOURCE),"target_data_sha256":ecosim::checksum(TARGET),"cohort_sha256":ecosim::checksum(include_bytes!("../../../engine/src/community/cohort.rs")),"engine_sha256":ecosim::checksum(include_bytes!("../../../engine/src/community/demography.rs")),"scorer_sha256":ecosim::checksum(include_bytes!("survival.rs"))}),
    )
}

/// Forecast year three from the second census, using only earlier local observations.
pub(crate) fn recent_interval() -> Result<Value> {
    use ecosim::{Tick, cohort::ObservedSurvival};
    let rows = csv::Reader::from_reader(TARGET)
        .deserialize::<Target>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    // All spacing/species groups had the same original planted denominator.
    let pooled = rows.iter().map(|r| r.year2_pct).sum::<f64>()
        / rows.iter().map(|r| r.year1_pct).sum::<f64>();
    // The source reports completed years. Nominal equal years encode age intervals only.
    let year = 365 * 86400;
    let origin = Tick(2 * year);
    let mut scores = BTreeMap::<&str, Errors>::new();
    let mut pairs = Vec::new();
    for row in rows {
        let recent = ObservedSurvival {
            observed_from: Tick(year),
            observed_to: origin,
            opening_fraction_alive: row.year1_pct / 100.,
            closing_fraction_alive: row.year2_pct / 100.,
        }
        .reference_at(origin)?
        .over_seconds(year as u64)?;
        let mut predictions = BTreeMap::new();
        for (name, rate) in [
            ("recent", recent),
            ("establishment", row.year1_pct / 100.),
            ("pooled", pooled),
            ("persistence", 1.),
        ] {
            let pct = row.year2_pct * rate;
            scores.entry(name).or_default().add(pct, row.year3_pct);
            predictions.insert(
                name,
                json!({"forecast_pct":pct,"error_pp":pct-row.year3_pct}),
            );
        }
        pairs.push(
            json!({"species":row.species,"spacing_m":row.spacing,"origin_pct":row.year2_pct,
            "observed_pct":row.year3_pct,"predictions":predictions}),
        );
    }
    let scores = scores
        .into_iter()
        .map(|(k, v)| Ok((k, v.metrics()?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(
        json!({"protocol":"recent-interval-survival-brazil","origin_age_years":2,"target_age_years":3,
        "status":"Retrospective. Six species and three spacings share one site. Equal weights per group.",
        "source":"https://www.infraestruturameioambiente.sp.gov.br/institutoflorestal/wp-content/uploads/sites/234/2004/01/IF-c23.pdf#page=6",
        "data_sha256":ecosim::checksum(TARGET),"scores_pp":scores,"pairs":pairs}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_observation_support_and_signed_errors() -> Result<()> {
        let r = report()?;
        assert_eq!(r["comparisons"][0]["model"]["n"], 15);
        assert_eq!(r["comparisons"][1]["model"]["n"], 18);
        assert_eq!(r["comparisons"][2]["model"]["n"], 18);
        assert_eq!(r["comparisons"][3]["model"]["n"], 2);
        // Each site receives the same source forecast for the same species.
        for row in r["transfer_pairs"].as_array().unwrap() {
            let species = row["species"].as_str().unwrap();
            if let Some(other) = r["taruma"]["pairs"].get(species) {
                assert_eq!(other["predicted_pct"], row["predicted_pct"]);
            }
        }
        assert_eq!(
            r["taruma"]["pairs"]["Croton floribundus"]["observed_pct"],
            94.
        );
        assert_eq!(
            r["taruma"]["pairs"]["Peltophorum dubium"]["observed_pct"],
            67.
        );
        assert_eq!(
            r["taruma"]["source_species_absent_from_table"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            r["conditional_count_moments"]["by_species"]
                .as_object()
                .unwrap()
                .len(),
            5
        );
        Ok(())
    }
}
