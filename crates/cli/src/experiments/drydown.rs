pub(crate) mod burnley;
pub(super) mod transfer;
use super::{Errors, Result, water};
use ecosim::{
    Metres,
    drydown::{Drydown, SurfaceColumn},
};
use serde_json::{Value, json};

const JUNE: &str = include_str!("../../../../data/observations/asheville-june-2023.csv");
use water::THICKNESS_M;

fn fit(dry_pairs: &[(f64, f64)], minimum: f64) -> Result<(f64, f64)> {
    if dry_pairs.len() < 2 {
        return Err("insufficient rain-free pairs".into());
    }
    let mut best = (f64::INFINITY, 0., 0.);
    for i in 1..1000 {
        let fraction = f64::from(i) / 1000.;
        let mean_delta = dry_pairs
            .iter()
            .map(|(before, after)| after - fraction * before)
            .sum::<f64>()
            / dry_pairs.len() as f64;
        let lower = (mean_delta / (1. - fraction)).clamp(0., minimum);
        let sse = dry_pairs
            .iter()
            .map(|(before, after)| (lower + fraction * (before - lower) - after).powi(2))
            .sum();
        if sse < best.0 {
            best = (sse, fraction, lower);
        }
    }
    Ok((best.1, best.2))
}

// USCRN reports daily averages over hourly measurements. This observation
// convention and within-day rainfall distribution belong to the experiment.
fn station_day(column: &mut SurfaceColumn, rain_m: f64) -> Result<f64> {
    station_day_scaled(column, rain_m, 1.)
}
fn station_day_scaled(column: &mut SurfaceColumn, rain_m: f64, scale: f64) -> Result<f64> {
    let mut hourly_sum = 0.;
    for _ in 0..24 {
        hourly_sum += station_hour_scaled(column, rain_m / 24., scale)?;
    }
    Ok(hourly_sum / 24.)
}

fn station_hour(column: &mut SurfaceColumn, rain_m: f64) -> Result<f64> {
    station_hour_scaled(column, rain_m, 1.)
}
fn station_hour_scaled(column: &mut SurfaceColumn, rain_m: f64, scale: f64) -> Result<f64> {
    let rain = Metres(rain_m / 2.);
    let midpoint = column.advance_scaled(rain, 1800., scale)?;
    column.advance_scaled(rain, 1800., scale)?;
    Ok(midpoint.0 / THICKNESS_M)
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Calibration {
    rain_fraction: f64,
    fraction: f64,
    lower: f64,
    capacity: f64,
    pairs: usize,
    training_end: f64,
}

fn calibration() -> Result<Calibration> {
    let train = water::spring()?;
    let capacity = train.iter().map(|d| d.2).fold(0., f64::max);
    let minimum = train.iter().map(|d| d.2).fold(1., f64::min);
    let pairs: Vec<_> = train
        .windows(2)
        .filter(|w| w[0].1 == 0. && w[1].1 == 0.)
        .map(|w| (w[0].2, w[1].2))
        .collect();
    let (fraction, lower) = fit(&pairs, minimum)?;
    Ok(Calibration {
        rain_fraction: 1.,
        fraction,
        lower,
        capacity,
        pairs: pairs.len(),
        training_end: train.last().ok_or("empty training set")?.2,
    })
}

impl Calibration {
    fn tau_days(&self) -> f64 {
        -1. / self.fraction.ln()
    }

    fn columns(&self, initial: f64) -> Result<(SurfaceColumn, SurfaceColumn)> {
        let model = Drydown::new(Metres(self.lower * THICKNESS_M), self.tau_days() * 86400.)?;
        let column = |loss| {
            SurfaceColumn::with_rain_fraction(
                Metres(initial * THICKNESS_M),
                Metres(self.capacity.max(initial) * THICKNESS_M),
                loss,
                self.rain_fraction,
            )
        };
        Ok((column(Some(model))?, column(None)?))
    }
}

pub(super) fn evaluate() -> Result<Value> {
    let cal = calibration()?;
    let initial = cal.training_end;
    let (mut drying, mut rain_only) = cal.columns(initial)?;
    let mut errors = Errors::default();
    let mut reference = Errors::default();
    let mut persistence = Errors::default();
    let mut previous = initial;
    let mut days = Vec::new();
    for (date, mm, observed) in water::records(JUNE, 20230601..=20230630)? {
        let predicted = station_day(&mut drying, mm / 1000.)?;
        let wet = station_day(&mut rain_only, mm / 1000.)?;
        errors.add(predicted, observed);
        reference.add(wet, observed);
        persistence.add(previous, observed);
        days.push(json!({"date_local":date,"rain_mm":mm,"observed":observed,"drydown":predicted,"rain_only":wet,"previous_day":previous}));
        previous = observed;
    }
    Ok(
        json!({"protocol":"asheville-drydown","status":"experimental","model":ecosim::drydown::MODEL,
        "training_projection_sha256":ecosim::checksum(water::DATA.as_bytes()),"test_projection_sha256":ecosim::checksum(JUNE.as_bytes()),
        "model_source_sha256":ecosim::checksum(include_bytes!("../../../engine/src/soil/drydown.rs")),
        "training":"2023-04-01/2023-05-31","holdout":"2023-06-01/2023-06-30","dry_pairs":cal.pairs,
        "capacity_vwc":cal.capacity,"lower_vwc":cal.lower,"retained_per_day":cal.fraction,"tau_days":cal.tau_days(),"layer_m":THICKNESS_M,
        "units":"m³/m³","drydown":errors.metrics()?,"rain_only":reference.metrics()?,"persistence":persistence.metrics()?,
        "drydown_budget":drying.balance(),"rain_only_budget":rain_only.balance(),"days":days}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_recession_is_recovered_without_test_observations() -> Result<()> {
        let pairs: Vec<_> = [0.19, 0.24, 0.35, 0.38]
            .into_iter()
            .map(|before| (before, 0.1 + 0.8 * (before - 0.1)))
            .collect();
        let (fraction, lower) = fit(&pairs, 0.19)?;
        assert_eq!(fraction, 0.8);
        assert!((lower - 0.1).abs() < 1e-14);
        Ok(())
    }
    #[test]
    fn june_projection_and_open_loop_budgets() -> Result<()> {
        let r = evaluate()?;
        assert_eq!(
            r["test_projection_sha256"],
            "3d0ef53dadb6867efc4ca90422830aaa421b9f8797cdffe30a0e1fc07c04edc7"
        );
        assert_eq!(r["dry_pairs"], 24);
        assert_eq!(r["drydown"]["n"], 30);
        for label in ["rain_only_budget", "drydown_budget"] {
            let b = &r[label];
            assert!((b["rain_m"].as_f64().unwrap() - 0.0602).abs() < 1e-12);
            assert!(b["residual_m"].as_f64().unwrap().abs() < 1e-12);
            assert!(b["final_m"].as_f64().unwrap() >= 0.);
        }
        assert_eq!(r["rain_only_budget"]["recession_loss_m"], 0.);
        assert!(r["drydown_budget"]["recession_loss_m"].as_f64().unwrap() > 0.);
        Ok(())
    }
}
