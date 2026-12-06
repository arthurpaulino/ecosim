//! Geographic transfer of a frozen age-specific field forecast.
use super::*;
use crate::leaf_evaluation::Errors;
use serde::Deserialize;

const FIELD: &[u8] = include_bytes!("../../../../data/sites/paraguacu-paulista/trema.csv");
const PAPER: &str = "https://www.infraestruturameioambiente.sp.gov.br/institutoflorestal/wp-content/uploads/sites/234/2004/01/IF-c23.pdf#page=6";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    spacing: String,
    year1_height_cm: f64,
    year2_height_cm: f64,
    year3_height_cm: f64,
    year3_crown_diameter_cm: f64,
    year3_survival_pct: f64,
}

const RIO: &[u8] = include_bytes!("../../../../data/sites/poco-das-antas/trema.csv");
const RIO_PAPER: &str =
    "https://www.scielo.br/j/rod/a/Jz7j7YZNYSY66WR4sdDQfTp/?format=pdf&lang=pt#page=7";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RioRow {
    area: u32,
    monitored: u32,
    year1_survival_pct: f64,
    year1_height_m: f64,
    year2_height_m: f64,
    year3_height_m: f64,
    year1_ground_diameter_cm: f64,
    year2_ground_diameter_cm: f64,
    year3_ground_diameter_cm: f64,
}
struct Source {
    model: f64,
    same_age: f64,
    persistence: f64,
    trend: f64,
}
#[derive(Default)]
struct Scores {
    model_errors: Errors,
    source_age: Errors,
    source_persistence: Errors,
    source_trend: Errors,
    local_persistence: Errors,
    local_trend: Errors,
    local_model: Errors,
}
impl Scores {
    fn measure(&mut self, source: &Source, [first, last, observed]: [f64; 3]) -> Result<Value> {
        if ![first, last, observed]
            .iter()
            .all(|x| x.is_finite() && *x > 0.)
        {
            return Err("invalid field height".into());
        }
        let extrapolated = 2. * last - first;
        let mut restart = structure::trema_from_height(last)?;
        let end = restart.garden().end_exclusive();
        let s = restart.seek(end)?;
        let local_prediction = s.plants[0].height_m;
        let state_hash = s.hash()?;
        self.local_model.add(local_prediction, observed);
        self.model_errors.add(source.model, observed);
        self.source_age.add(source.same_age, observed);
        self.source_persistence.add(source.persistence, observed);
        self.source_trend.add(source.trend, observed);
        self.local_persistence.add(last, observed);
        self.local_trend.add(extrapolated, observed);

        Ok(
            json!({"age_months":36,"observed_height_m":observed,"predicted_height_m":source.model,"signed_error_m":source.model-observed,
            "year2_height_m":last,"local_height_restart_m":local_prediction,"local_restart_signed_error_m":local_prediction-observed,
            "restart_state_sha256":state_hash,"restart_manifest_sha256":restart.manifest_hash()?,"local_trend_m":extrapolated}),
        )
    }
    fn comparison(&self, site: &str, support: &str) -> Result<Value> {
        Ok(
            json!({"target":format!("Trema year-three height, {site}"),"units":"m","support":support,"model":self.model_errors.metrics()?,
            "baselines":{"source_same_age":self.source_age.metrics()?,"source_age30_persistence":self.source_persistence.metrics()?,"source_prior_trend":self.source_trend.metrics()?}}),
        )
    }
    fn local(&self, status: &str) -> Result<Value> {
        Ok(
            json!({"status":status,"local_height_restart":self.local_model.metrics()?,"persistence":self.local_persistence.metrics()?,"prior_trend":self.local_trend.metrics()?}),
        )
    }
}
fn rio(source: &Source) -> Result<Value> {
    let mut scores = Scores::default();
    let mut rows = vec![];
    for row in csv::Reader::from_reader(RIO).deserialize::<RioRow>() {
        let r = row?;
        let mut record = scores.measure(
            source,
            [r.year1_height_m, r.year2_height_m, r.year3_height_m],
        )?;
        record["area"] = json!(r.area);
        record["monitored"] = json!(r.monitored);
        record["reported_year1_survival_pct"] = json!(r.year1_survival_pct);
        record["reported_ground_diameter_cm_years_1_to_3"] = json!([
            r.year1_ground_diameter_cm,
            r.year2_ground_diameter_cm,
            r.year3_ground_diameter_cm
        ]);
        rows.push(record);
    }
    Ok(
        json!({"site":"Reserva Biológica de Poço das Antas, Rio de Janeiro","source":RIO_PAPER,"field_sha256":checksum(RIO),"table":3,
        "status":"Independent geographic transfer. Published target range was known. Forecast and restart rules frozen at the previous site.",
        "rows":rows,"comparison":scores.comparison("Poço das Antas","two area means in one study, equal weight")?,
        "local_diagnostics":scores.local("Year-two height only. Source collar, canopy geometry and one year of source forcing.")?}),
    )
}

pub(crate) fn report(development: &Value) -> Result<Value> {
    let arm = development["arms"]
        .as_array()
        .ok_or("missing source arms")?
        .iter()
        .find(|a| a["arm"] == "organs_and_trema_leaf")
        .ok_or("missing frozen source treatment")?;
    let census = arm["censuses"]
        .as_array()
        .ok_or("missing source censuses")?
        .iter()
        .find(|row| row["age_months"] == 36)
        .ok_or("missing source 36-month observation")?;
    let height = &census["traits"]["height_m"];
    let value = |key: &str| height[key].as_f64().ok_or("missing source height");
    let model = value("predicted")?;
    let same_age = value("observed")?;
    let persistence = value("persistence")?;
    let trend = value("prior_trend")?;
    let source = Source {
        model,
        same_age,
        persistence,
        trend,
    };
    let mut rows = vec![];
    let mut scores = Scores::default();
    for record in csv::Reader::from_reader(FIELD).deserialize::<Row>() {
        let r = record?;
        if ![
            r.year1_height_cm,
            r.year2_height_cm,
            r.year3_height_cm,
            r.year3_crown_diameter_cm,
        ]
        .iter()
        .all(|x| x.is_finite() && *x > 0.)
            || !(0. ..=100.).contains(&r.year3_survival_pct)
        {
            return Err("invalid Trema table measurement".into());
        }
        let mut record = scores.measure(
            &source,
            [
                r.year1_height_cm / 100.,
                r.year2_height_cm / 100.,
                r.year3_height_cm / 100.,
            ],
        )?;
        record["spacing_m"] = json!(r.spacing);
        record["reported_crown_diameter_m"] = json!(r.year3_crown_diameter_cm / 100.);
        record["reported_survival_pct"] = json!(r.year3_survival_pct);
        rows.push(record);
    }
    Ok(
        json!({"protocol":"trema-site-blind-transfer","status":"experimental","site":"Paraguaçu Paulista, São Paulo","source":PAPER,
        "model_arm":arm["arm"],"source_scenario_sha256":arm["scenario_sha256"],"source_manifest_sha256":arm["manifest_sha256"],"source_census_state_sha256":census["state_sha256"],
        "field_sha256":checksum(FIELD),"scoring_sha256":checksum(include_bytes!("transfer.rs")),
        "source_height_m":{"predicted":model,"same_age_reference":same_age,"persistence":persistence,"prior_trend":trend},
        "rows":rows,"unscored":{"crown":"Crown diameter in the field table. Comparable diameter measurement axes unverified.","survival":"Living stand growth arm has no demographic mortality."},
        "comparison":scores.comparison("Paraguaçu Paulista","one independent study, three spacing means. Source-site initial state and forcing.")?,
        "local_diagnostics":scores.local("Added after seeing year-three values. The local restart uses year-two height, the source collar and canopy footprint, and one year of source forcing.")?,
        "poco_das_antas":rio(&source)?}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_sites_receive_the_source_forecast_with_target_heights_in_metres() {
        // Distinct model and control inputs expose a switched column without
        // requiring another run of the entire source-site growth experiment.
        let forecast = 4.;
        let source = serde_json::json!({"arms":[{"arm":"organs_and_trema_leaf",
            "censuses":[{"age_months":36,"traits":{"height_m":{"predicted":forecast,
                "observed":3.,"persistence":2.,"prior_trend":5.}}}]}]});
        let r = super::report(&source).unwrap();
        for site in [&r, &r["poco_das_antas"]] {
            for row in site["rows"].as_array().unwrap() {
                assert_eq!(row["predicted_height_m"], forecast);
                assert_eq!(
                    row["signed_error_m"],
                    forecast - row["observed_height_m"].as_f64().unwrap()
                );
            }
        }
        assert_eq!(r["poco_das_antas"]["rows"][1]["observed_height_m"], 7.53);
        assert_eq!(r["rows"][2]["spacing_m"], "2x3");
        // Paraguaçu's published height for this spacing is 141.19 cm.
        assert!(
            (r["rows"][2]["observed_height_m"].as_f64().unwrap() * 100. - 141.19).abs() < 1e-10
        );
    }
}
