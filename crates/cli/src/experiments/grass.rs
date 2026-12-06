use super::*;
const DATA: &str = include_str!("../../../../data/observations/potvin-table1.csv");
const LEVELS: [f64; 7] = [95., 175., 250., 350., 500., 675., 1000.];

const SOURCE: &str = "https://biology.mcgill.ca/faculty/potvin/articles/PotvinLech_90.pdf";
const CHAMBER_PPFD: f64 = 1000.;

struct GrassObservations {
    training: Vec<(f64, f64)>,
    holdout: Vec<(f64, f64)>,
}

impl GrassObservations {
    fn training_mean(&self) -> f64 {
        self.training.iter().map(|p| p.1).sum::<f64>() / self.training.len() as f64
    }
}

fn observations(population: &str) -> Result<GrassObservations> {
    let mut reader = csv::Reader::from_reader(DATA.as_bytes());
    let header = reader.headers()?;
    if header.iter().ne([
        "population",
        "plant",
        "treatment",
        "95",
        "175",
        "250",
        "350",
        "500",
        "675",
        "1000",
    ]) {
        return Err("unexpected Potvin table columns".into());
    }
    let mut training = Vec::new();
    let mut holdout = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for row in reader.records() {
        let row = row?;
        if &row[0] != population || &row[2] != "Control" {
            continue;
        }
        let id = row[1].parse::<u8>()?;
        if !seen.insert(id) {
            return Err("duplicate grass control plant".into());
        }
        let group = match id {
            1 | 2 => &mut training,
            3 => &mut holdout,
            _ => return Err("unknown grass control plant".into()),
        };
        for (level, rate) in LEVELS.iter().zip(row.iter().skip(3)) {
            let rate: f64 = rate.parse()?;
            if !rate.is_finite() {
                return Err("invalid grass chamber measurement".into());
            }
            group.push((*level, rate));
        }
    }
    if seen.len() != 3 {
        return Err("incomplete grass experiment".into());
    }
    Ok(GrassObservations { training, holdout })
}

/// Score the component used by the living engine with its demo parameters.
pub(super) fn engine_report() -> Result<Value> {
    let predicted = frozen_leaf()?.evaluate(CHAMBER_PPFD)?.net_umol_co2_m2_s;
    let mut comparisons = Vec::new();
    let mut pairs = Vec::new();
    let mut overall = Errors::default();
    for population in ["Quebec", "Mississippi"] {
        let data = observations(population)?;
        let mean = data.training_mean();
        let mut model = Errors::default();
        let mut baseline = Errors::default();
        for (co2, observed) in data.holdout {
            overall.add(predicted, observed);
            model.add(predicted, observed);
            baseline.add(mean, observed);
            pairs.push(
                json!({"population":population,"plant":3,"co2_ul_l":co2,"observed":observed,
                "predicted":predicted,"training_mean":mean}),
            );
        }
        comparisons.push(json!({"target":format!("{population} grass, light-only engine"),"units":"µmol CO₂ m⁻² s⁻¹",
            "support":"one reserved control plant per population, seven CO₂ levels at fixed chamber PPFD",
            "model":model.metrics()?,"baselines":{"training_mean":baseline.metrics()?}}));
    }
    Ok(
        json!({"protocol":"potvin-light-only-transfer","source_url":SOURCE,
        "projection_sha256":ecosim::checksum(DATA.as_bytes()),"engine_component":ecosim::botany::MODEL,
        "engine_source_sha256":ecosim::checksum(include_bytes!("../../../engine/src/plant/botany.rs")),
        "parameter_source_sha256":ecosim::checksum(ecosim::living::DEMO),"scoring_sha256":ecosim::checksum(include_bytes!("grass.rs")),
        "chamber_ppfd_umol_m2_s":CHAMBER_PPFD,"baseline_training_plants":[1,2],"holdout_plant":3,
        "scope":"Synthetic leaf parameters. The light-only component receives the same chamber PPFD at every CO₂ level.",
        "units":"µmol CO₂ m⁻² s⁻¹","engine_metrics":overall.metrics()?,"pairs":pairs,"comparisons":comparisons,
        "historical_co2_comparator":"nature field-check, grass.co2_metrics"}),
    )
}

// Potvin et al. (1990), eq. 1, in the equivalent form a+b*exp(-k*C).
// For each k the least-squares solution in a,b is linear.
fn fit(training: &[(f64, f64)]) -> (f64, f64, f64) {
    let n = training.len() as f64;
    let mean_y = training.iter().map(|p| p.1).sum::<f64>() / n;
    let mut best = (f64::INFINITY, (0., 0., 0.));
    for i in 0..=512 {
        let k =
            (0.1_f64.ln() + f64::from(i) / 512. * (100.0_f64).ln()).exp() / (LEVELS[6] - LEVELS[0]);
        let mean_x = training.iter().map(|(c, _)| (-k * c).exp()).sum::<f64>() / n;
        let mut var = 0.;
        let mut cov = 0.;
        for &(c, y) in training {
            let x = (-k * c).exp() - mean_x;
            var += x * x;
            cov += x * (y - mean_y);
        }
        let b = cov / var;
        let a = mean_y - b * mean_x;
        let loss = training
            .iter()
            .map(|(c, y)| (a + b * (-k * c).exp() - y).powi(2))
            .sum();
        if a > 0. && b < 0. && loss < best.0 {
            best = (loss, (a, b, k));
        }
    }
    best.1
}
pub(super) fn evaluate() -> Result<Value> {
    let mut groups = Vec::new();
    let mut global = Errors::default();
    let mut constant = Errors::default();
    let mut frozen = Errors::default();
    let potential = frozen_leaf()?.evaluate(CHAMBER_PPFD)?.net_umol_co2_m2_s;
    for population in ["Quebec", "Mississippi"] {
        let data = observations(population)?;
        let mean = data.training_mean();
        let GrassObservations { training, holdout } = data;
        let (a, b, k) = fit(&training);
        if k <= 0. {
            return Err("CO2 fit failed".into());
        }
        let mut errors = Errors::default();
        let mut pairs = Vec::new();
        for (c, observed) in holdout {
            let predicted = a + b * (-k * c).exp();
            global.add(predicted, observed);
            errors.add(predicted, observed);
            constant.add(mean, observed);
            frozen.add(potential, observed);
            pairs.push(json!({"co2_ul_l":c,"observed":observed,"predicted":predicted}));
        }
        groups.push(json!({"population":population,"training_plants":[1,2],"holdout_plant":3,
            "asymptote":a,"exponential_coefficient":b,"k":k,"training_mean":mean,"metrics":errors.metrics()?,"pairs":pairs}));
    }
    Ok(
        json!({"source":"Potvin, Lechowicz & Tardif (1990), Table 1, control plants","source_url":SOURCE,
        "scope":"co2_metrics and the group predictions evaluate a population-specific exponential fitted by the CLI. frozen_light_only_metrics evaluates the living engine component with its demo parameters.",
        "projection_sha256":ecosim::checksum(DATA.as_bytes()),"units":"µmol CO2 m⁻² s⁻¹",
        "co2_metrics":global.metrics()?,"training_mean_metrics":constant.metrics()?,"frozen_light_only_metrics":frozen.metrics()?,
        "frozen_light_only_prediction":potential,"excluded_chilled_plants":6,"groups":groups}),
    )
}
