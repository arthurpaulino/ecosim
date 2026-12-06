//! Fixed-curvature light-response calibration. Training and scoring are separate.
use super::*;
use std::collections::BTreeMap;

type Curves = BTreeMap<String, Vec<(f64, f64)>>;

fn loss(model: LeafResponse, curves: &Curves) -> Result<f64> {
    let mut total = 0.;
    for rows in curves.values() {
        let mut sse = 0.;
        for &(ppfd, obs) in rows {
            sse += (model.evaluate(ppfd)?.net_umol_co2_m2_s - obs).powi(2);
        }
        total += sse / rows.len() as f64;
    }
    Ok(total / curves.len() as f64)
}

fn fit(curves: &Curves) -> Result<LeafResponse> {
    if curves.is_empty() {
        return Err("empty light training split".into());
    }
    let mut best = frozen_leaf()?;
    let mut best_loss = loss(best, curves)?;
    // Coordinate search in log space. Factors are numerical step sizes.
    // Curvature stays fixed to avoid claiming identification of four traits.
    for step in [2_f64, 1.4, 1.15, 1.05, 1.015, 1.005] {
        for _ in 0..32 {
            let start = best_loss;
            for dimension in 0..3 {
                let origin = best;
                for factor in [step.recip(), step] {
                    let mut trial = origin;
                    match dimension {
                        0 => trial.quantum_yield_mol_co2_per_mol_photons *= factor,
                        1 => trial.gross_capacity_umol_co2_m2_s *= factor,
                        _ => trial.dark_respiration_umol_co2_m2_s *= factor,
                    }
                    let score = loss(trial, curves)?;
                    if score < best_loss {
                        best = trial;
                        best_loss = score;
                    }
                }
            }
            if start == best_loss {
                break;
            }
        }
    }
    Ok(best)
}

fn compare(train: &Curves, test: &Curves) -> Result<Value> {
    let frozen = frozen_leaf()?;
    let fitted = fit(train)?;
    let mean = train
        .values()
        .map(|r| r.iter().map(|p| p.1).sum::<f64>() / r.len() as f64)
        .sum::<f64>()
        / train.len() as f64;
    let mut baseline = Errors::default();
    let mut model = Errors::default();
    let mut original = Errors::default();
    let mut groups = Vec::new();
    for (id, rows) in test {
        let mut per_curve = Errors::default();
        for &(light, obs) in rows {
            let predicted = fitted.evaluate(light)?.net_umol_co2_m2_s;
            per_curve.add(predicted, obs);
            model.add(predicted, obs);
            original.add(frozen.evaluate(light)?.net_umol_co2_m2_s, obs);
            baseline.add(mean, obs);
        }
        groups.push(json!({"id":id,"metrics":per_curve.metrics()?}));
    }
    Ok(
        json!({"training_curves":train.keys().collect::<Vec<_>>(),"training_points":train.values().map(Vec::len).sum::<usize>(),
        "parameters":fitted,"holdout_curves":groups,"fitted_metrics":model.metrics()?,"frozen_metrics":original.metrics()?,
        "constant_metrics":baseline.metrics()?,"mean_curve_heldout_mse":loss(fitted,test)?}),
    )
}

pub(super) fn chamber_transfer() -> Result<Value> {
    const SUN: &[u8] = include_bytes!("../../../../data/observations/sunflower-gas-exchange.csv");
    const AQ: &[u8] = include_bytes!("../../../../data/observations/aqcurve-20191110.csv");
    let mut training = Curves::new();
    let mut test = Curves::new();
    for (bytes, id, curves) in [
        (SUN, "sunflower 395–425", &mut training),
        (AQ, "AQcurve 2019-11-10", &mut test),
    ] {
        for r in csv::Reader::from_reader(bytes).records() {
            let r = r?;
            if (395.0..=425.0).contains(&r[3].parse::<f64>()?) {
                curves
                    .entry(id.to_owned())
                    .or_default()
                    .push((r[1].parse()?, r[2].parse()?));
            }
        }
    }
    Ok(
        json!({"training_projection_sha256":ecosim::checksum(SUN),"test_projection_sha256":ecosim::checksum(AQ),
        "units":"µmol CO2 m⁻² s⁻¹","acquisition_holdout":compare(&training,&test)?}),
    )
}

pub(super) fn evaluate(bytes: &[u8]) -> Result<Value> {
    let mut reader = csv::Reader::from_reader(bytes);
    let header = reader.headers()?.clone();
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .ok_or("missing HF224 column")
    };
    let (year, date, species, curve, light, rate, co2) = (
        col("year")?,
        col("date")?,
        col("scientific.name")?,
        col("curve.no")?,
        col("par.in")?,
        col("anet")?,
        col("co2.s")?,
    );
    let mut groups = BTreeMap::<String, (Curves, Curves)>::new();
    let mut excluded = 0;
    let mut count = 0;
    for r in reader.records() {
        let r = r?;
        count += 1;
        if [year, date, species, curve, light, rate, co2]
            .iter()
            .any(|&i| matches!(r[i].trim(), "" | "NA"))
        {
            excluded += 1;
            continue;
        }
        let l: f64 = r[light].parse()?;
        let y: f64 = r[rate].parse()?;
        let c: f64 = r[co2].parse()?;
        if !l.is_finite() || !y.is_finite() || !c.is_finite() {
            return Err("nonfinite Harvard measurement".into());
        }
        if l < 0. || !(360.0..=400.0).contains(&c) {
            excluded += 1;
            continue;
        }
        let (train, test) = groups.entry(r[species].to_string()).or_default();
        let curves = match &r[year] {
            "2010" | "2011" => train,
            "2012" => test,
            _ => return Err("unexpected campaign year".into()),
        };
        curves
            .entry(format!("{}:{}", &r[date], &r[curve]))
            .or_default()
            .push((l, y));
    }
    let mut reports = BTreeMap::new();
    let mut unpaired = BTreeMap::new();
    for (species, (train, test)) in groups {
        if train.is_empty() || test.is_empty() {
            unpaired.insert(species, (train.len(), test.len()));
            continue;
        }
        reports.insert(species, compare(&train, &test)?);
    }
    if reports.is_empty() {
        return Err("no species spans training and reserved campaigns".into());
    }
    Ok(
        json!({"protocol":"hf224-campaign","source_sha256":ecosim::checksum(bytes),"records":count,"excluded":excluded,
        "units":"µmol CO2 m⁻² s⁻¹","unpaired_species_train_test_curve_counts":unpaired,"species":reports}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn campaign_split_ignores_holdout_during_fit() -> Result<()> {
        let input = "year,date,scientific.name,curve.no,par.in,anet,co2.s\n2010,a,oak,1,0,-1,380\n2011,b,oak,1,300,12,380\n2012,c,oak,1,200,8,381\n2012,d,oak,2,300,19,379\n2012,c,fir,1,200,3,380\n2012,c,oak,1,NA,7,380\n";
        let a = evaluate(input.as_bytes())?;
        let b = evaluate(input.replace("200,8,381", "200,80,381").as_bytes())?;
        assert_eq!(a["excluded"], 1);
        assert_eq!(
            a["unpaired_species_train_test_curve_counts"]["fir"],
            json!([0, 1])
        );
        let oak = &a["species"]["oak"];
        assert_eq!(oak["parameters"], b["species"]["oak"]["parameters"]);
        assert_ne!(oak["fitted_metrics"], b["species"]["oak"]["fitted_metrics"]);
        assert_eq!(oak["training_points"], 2);
        assert_eq!(oak["holdout_curves"].as_array().unwrap().len(), 2);
        assert!(evaluate(input.replace("2012", "2011").as_bytes()).is_err());
        Ok(())
    }
}
