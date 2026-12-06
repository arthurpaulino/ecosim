//! Hold the complete 2024 test window apart from local 2023 calibration.
use super::*;
mod profile;
pub(in crate::experiments) mod summer;
pub(in crate::experiments) mod wetting;
const TRAIN: &[u8] =
    include_bytes!("../../../../../../data/observations/uscrn-regional-spring-2023.csv");
const TEST: &[u8] =
    include_bytes!("../../../../../../data/observations/uscrn-regional-june-2024.csv");

fn spring() -> impl Iterator<Item = u32> {
    (20230401..=20230430).chain(20230501..=20230531)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpringFit {
    available_vwc_days: usize,
    adjacent_dry_pairs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    capacity_vwc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_recession: Option<Recession>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recession {
    lower_vwc: f64,
    retained_per_day: f64,
    tau_days: f64,
}

impl SpringFit {
    fn capacity_only(&self, global: Calibration) -> Option<Calibration> {
        Some(Calibration {
            capacity: self.capacity_vwc?,
            ..global
        })
    }
    fn local(&self, global: Calibration) -> Option<Calibration> {
        let recession = self.local_recession.as_ref()?;
        Some(Calibration {
            lower: recession.lower_vwc,
            fraction: recession.retained_per_day,
            pairs: self.adjacent_dry_pairs,
            ..self.capacity_only(global)?
        })
    }
}
fn train_spring(rows: &Station) -> Result<SpringFit> {
    let sequence: Vec<_> = spring()
        .map(|d| rows.get(&d).copied().unwrap_or_default())
        .collect();
    let moisture: Vec<_> = sequence.iter().filter_map(|d| d.vwc_5cm).collect();
    let pairs: Vec<_> = sequence
        .windows(2)
        .filter_map(|w| {
            if w[0].rain_mm == Some(0.) && w[1].rain_mm == Some(0.) {
                Some((w[0].vwc_5cm?, w[1].vwc_5cm?))
            } else {
                None
            }
        })
        .collect();
    let local_recession = if pairs.len() >= 2 {
        let minimum = moisture.iter().copied().fold(1., f64::min);
        let (retained_per_day, lower_vwc) = fit(&pairs, minimum)?;
        Some(Recession {
            retained_per_day,
            lower_vwc,
            tau_days: -1. / retained_per_day.ln(),
        })
    } else {
        None
    };
    Ok(SpringFit {
        available_vwc_days: moisture.len(),
        adjacent_dry_pairs: pairs.len(),
        capacity_vwc: moisture.iter().copied().reduce(f64::max),
        local_recession,
    })
}

pub(in crate::experiments) fn report(calibrated: &summer::Training) -> Result<Value> {
    let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
    let mut test = stations(TEST, &roster, |d| dates(2024).any(|v| v == d))?;
    let global = calibrated.asheville;
    let mut rows = vec![];
    let mut counts = [[0; 3]; 3];
    for (wban, name) in roster {
        let info = &calibrated.station(wban)?.spring;
        let evaluation = test.remove(wban);
        let acquired = evaluation.is_some();
        let evaluation = evaluation.unwrap_or_default();
        let mut arms = json!({});
        for (i, (arm, params)) in [
            ("transferred", Some(global)),
            ("local_capacity", info.capacity_only(global)),
            ("local_capacity_and_recession", info.local(global)),
        ]
        .into_iter()
        .enumerate()
        {
            let mut result = if let Some(fit) = params {
                score_station(&evaluation, &fit, 2024)?
            } else {
                json!({"status":"insufficient local calibration observations","scores":null})
            };
            if !acquired {
                result["status"] = json!(
                    "listed station file yielded no records during acquisition; station coverage unverified"
                );
            }
            if let Some(bias) = result["scores"]["drydown"]["bias"].as_f64() {
                counts[i][if bias > 0. {
                    0
                } else if bias < 0. {
                    1
                } else {
                    2
                }] += 1;
            }
            arms[arm] = result;
        }
        let source = |y| {
            format!(
                "https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/{y}/CRND0103-{y}-{name}.txt"
            )
        };
        rows.push(json!({"wban":wban,"station":name,"training":info,"arms":arms,
            "source_training":source(2023),"source_evaluation":source(2024),"evaluation_projection_acquired":acquired}));
    }
    let mut signs = json!({});
    for (arm, [over, under, exact]) in [
        "transferred",
        "local_capacity",
        "local_capacity_and_recession",
    ]
    .into_iter()
    .zip(counts)
    {
        signs[arm] = json!({"station_mean_high":over,"station_mean_low":under,"station_mean_exact":exact,"scored":over+under+exact});
    }
    Ok(json!({"protocol":"uscrn-forward-local-calibration",
        "design":"Fit once to April-May 2023. Initialize from May 31, 2024. Condition on June 2024 rain, with no moisture updates. Same fixed eight-station roster.",
        "unit":"m³/m³","model":ecosim::drydown::MODEL,"status":"experimental independent time period at previously studied sites",
        "sha256":{"training":ecosim::checksum(TRAIN),"evaluation":ecosim::checksum(TEST),"global_training":ecosim::checksum(water::DATA.as_bytes()),
            "protocol":ecosim::checksum(include_bytes!("forward.rs")),"scoring_driver":ecosim::checksum(include_bytes!("../transfer.rs")),
            "calibration_driver":ecosim::checksum(include_bytes!("../../drydown.rs")),"engine":ecosim::checksum(include_bytes!("../../../../../engine/src/soil/drydown.rs"))},
        "transferred_calibration":{"capacity_vwc":global.capacity,"lower_vwc":global.lower,"tau_days":global.tau_days()},
        "signs_by_arm":signs,"stations":rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_dates_and_rain_break_training_pairs() -> Result<()> {
        let record = |v| Day {
            vwc_5cm: Some(v),
            rain_mm: Some(0.),
        };
        let mut rows = Station::from([
            (20230401, record(0.3)),
            (20230403, record(0.2)),
            (20230404, record(0.18)),
        ]);
        let info = train_spring(&rows)?;
        assert_eq!(info.capacity_vwc.unwrap(), 0.3);
        assert!(info.local_recession.is_none());
        assert_eq!(info.adjacent_dry_pairs, 1);
        rows.insert(
            20230402,
            Day {
                vwc_5cm: Some(0.24),
                rain_mm: None,
            },
        );
        assert!(train_spring(&rows)?.local_recession.is_none());
        Ok(())
    }
    #[test]
    fn years_are_disjoint_and_every_station_remains_in_report() -> Result<()> {
        let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
        assert!(stations(TEST, &roster, |d| spring().any(|x| x == d)).is_err());
        let r = report(&summer::frozen()?)?;
        assert_eq!(r["stations"].as_array().unwrap().len(), 8);
        for station in r["stations"].as_array().unwrap() {
            for arm in station["arms"].as_object().unwrap().values() {
                if let Some(scores) = arm["scores"].as_object() {
                    let m = &scores["drydown"];
                    assert_eq!(
                        m["n"].as_u64().unwrap(),
                        m["under"].as_u64().unwrap()
                            + m["over"].as_u64().unwrap()
                            + m["exact"].as_u64().unwrap()
                    );
                    assert!(arm["drydown_budget"]["residual_m"].as_f64().unwrap().abs() < 1e-12);
                }
            }
        }
        Ok(())
    }
}
