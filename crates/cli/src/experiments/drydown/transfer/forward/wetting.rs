//! Frozen June 2025 prospective comparison of the effective rain fraction.
use super::*;
pub(super) const TEST_2025: &[u8] =
    include_bytes!("../../../../../../../data/observations/uscrn-regional-june-2025.csv");

fn spring_error(site: &Station, fit: Calibration) -> Result<Option<f64>> {
    let mut column = None;
    let (mut squares, mut n) = (0., 0);
    let (mut seen_rain, mut scored_after_rain) = (false, false);
    for date in spring() {
        let day = site.get(&date).copied().unwrap_or_default();
        let Some(mm) = day.rain_mm else {
            column = None;
            seen_rain = false;
            continue;
        };
        if let Some(current) = column.as_mut() {
            let predicted = station_day(current, mm / 1000.)?;
            seen_rain |= mm > 0.;
            if let Some(value) = day.vwc_5cm {
                squares += (predicted - value).powi(2);
                n += 1;
                scored_after_rain |= seen_rain;
            }
        } else if let Some(start) = day.vwc_5cm {
            column = Some(fit.columns(start)?.0);
        }
    }
    Ok((n >= 2 && scored_after_rain).then_some(squares))
}

pub(super) fn fit_rain(site: &Station, local: Calibration) -> Result<Option<Calibration>> {
    let mut best = None;
    let mut best_sse = f64::INFINITY;
    for percent in (0..=100).rev() {
        let fit = Calibration {
            rain_fraction: f64::from(percent) / 100.,
            ..local
        };
        let Some(sse) = spring_error(site, fit)? else {
            return Ok(None);
        };
        if sse < best_sse {
            best = Some(fit);
            best_sse = sse;
        }
    }
    Ok(best)
}

pub(in crate::experiments) fn report(calibrated: &summer::Training) -> Result<Value> {
    let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
    let testing = stations(TEST_2025, &roster, |d| dates(2025).any(|v| v == d))?;
    let profiles = profile::Profiles::read(profile::DATA, &roster)?;
    let mut rows = vec![];
    let (mut high, mut low, mut exact, mut wins) = (0, 0, 0, 0);
    for (wban, name) in roster {
        let empty = Station::new();
        let station = calibrated.station(wban)?;
        let evaluation = testing.get(wban).unwrap_or(&empty);
        let local = station.spring.local(calibrated.asheville);
        let candidate = station.wetting(calibrated.asheville);
        let evaluate = |params: Option<Calibration>| -> Result<Value> {
            match params {
                Some(fit) => score_station(evaluation, &fit, 2025),
                None => Ok(json!({"status":"insufficient training support","scores":null})),
            }
        };
        let effective = evaluate(candidate)?;
        let scores = &effective["scores"];
        if let Some(bias) = scores["drydown"]["bias"].as_f64() {
            let rmse = scores["drydown"]["rmse"]
                .as_f64()
                .ok_or("missing wetting RMSE")?;
            let fixed = scores["fixed_initial"]["rmse"]
                .as_f64()
                .ok_or("missing initial baseline")?;
            let rain = scores["rain_only"]["rmse"]
                .as_f64()
                .ok_or("missing rain baseline")?;
            high += usize::from(bias > 0.);
            low += usize::from(bias < 0.);
            exact += usize::from(bias == 0.);
            wins += usize::from(rmse < fixed && rmse < rain);
        }
        rows.push(json!({"station":name,"wban":wban,"evaluation_projection_acquired":testing.contains_key(wban),
            "source":format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2025/CRND0103-2025-{name}.txt"),
            "training_source":format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2023/CRND0103-2023-{name}.txt"),
            "training":station.spring,"rain_fraction":candidate.map(|f|f.rain_fraction),"full_rain":evaluate(local)?,"effective_rain":effective,
            "dry_pair_diagnostic":candidate.map(|fit| profiles.diagnose(wban,evaluation,fit)).transpose()?}));
    }
    Ok(
        json!({"protocol":"uscrn-effective-rain-forward","status":"experimental temporal holdout at previously studied stations",
        "training":"April-May 2023 local capacity, rain-free recession and scalar rain fraction","test":"May 31, 2025 initialization, June 2025 known rain, no soil updates",
        "units":"m³/m³","budget_units":"m","summary":{"scored":high+low+exact,"mean_high":high,"mean_low":low,"mean_exact":exact,"beats_both_fixed_origin":wins},"sha256":{"training":ecosim::checksum(TRAIN),"evaluation":ecosim::checksum(TEST_2025),
        "paired_profile_observations":ecosim::checksum(profile::DATA),"paired_diagnostic":ecosim::checksum(include_bytes!("profile.rs")),
        "protocol":ecosim::checksum(include_bytes!("wetting.rs")),"local_calibration":ecosim::checksum(include_bytes!("../forward.rs")),
        "driver":ecosim::checksum(include_bytes!("../../transfer.rs")),"integration":ecosim::checksum(include_bytes!("../../../drydown.rs")),
        "engine":ecosim::checksum(include_bytes!("../../../../../../engine/src/soil/drydown.rs"))},"stations":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dry_or_unscored_segments_cannot_identify_wetting() -> Result<()> {
        let obs = |rain_mm, vwc_5cm| Day { rain_mm, vwc_5cm };
        let mut rows = Station::from([
            (20230401, obs(Some(1.), Some(0.2))),
            (20230402, obs(Some(0.), Some(0.1))),
            (20230403, obs(Some(1.), None)),
            (20230404, obs(None, None)),
            (20230405, obs(Some(0.), Some(0.3))),
            (20230406, obs(Some(0.), Some(0.2))),
        ]);
        assert!(fit_rain(&rows, calibration()?)?.is_none());
        rows.insert(20230407, obs(Some(2.), Some(0.3)));
        assert!(fit_rain(&rows, calibration()?)?.is_some());
        Ok(())
    }
}
