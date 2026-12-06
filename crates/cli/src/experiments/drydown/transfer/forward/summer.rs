//! Prospective evaluation of season-matched and demand-scaled soil loss.
use super::*;
use chrono::NaiveDate;
use ecosim::weather::reference_et;

const SOIL_26: &[u8] =
    include_bytes!("../../../../../../../data/observations/uscrn-regional-june-2026.csv");
const TEMPERATURE: [&[u8]; 3] = [
    include_bytes!("../../../../../../../data/observations/uscrn-temperature-june-2024.csv"),
    include_bytes!("../../../../../../../data/observations/uscrn-temperature-june-2025.csv"),
    include_bytes!("../../../../../../../data/observations/uscrn-temperature-june-2026.csv"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThermalDay {
    wban: String,
    date_local: u32,
    latitude_deg: f64,
    tmax_c: f64,
    tmin_c: f64,
}

type Demand = BTreeMap<u32, f64>;
fn demand(bytes: &[u8], year: u32, roster: &[(&str, &str)]) -> Result<BTreeMap<String, Demand>> {
    let mut output: BTreeMap<String, Demand> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for record in csv::Reader::from_reader(bytes).deserialize::<ThermalDay>() {
        let r = record?;
        if !roster.iter().any(|(id, _)| *id == r.wban)
            || !dates(year).any(|d| d == r.date_local)
            || !seen.insert((r.wban.clone(), r.date_local))
        {
            return Err("unexpected or duplicate daily temperature record".into());
        }
        if r.tmin_c == -9999. || r.tmax_c == -9999. {
            continue;
        }
        let date = NaiveDate::parse_from_str(&r.date_local.to_string(), "%Y%m%d")?;
        let et = reference_et::daily_mm(r.latitude_deg, date, r.tmin_c, r.tmax_c)?;
        output.entry(r.wban).or_default().insert(r.date_local, et);
    }
    Ok(output)
}

#[derive(Serialize)]
struct Pair {
    date_local: u32,
    before: f64,
    after: f64,
    mean_reference_et_mm_day: f64,
}

fn pairs(site: &Station, et: &Demand, year: u32, lower: f64) -> Vec<Pair> {
    let calendar: Vec<_> = dates(year).collect();
    calendar
        .windows(2)
        .filter_map(|w| {
            let [a, b] = [site.get(&w[0])?, site.get(&w[1])?];
            let before = a.vwc_5cm?;
            let mean = 0.5 * (et.get(&w[0])? + et.get(&w[1])?);
            if a.rain_mm != Some(0.) || b.rain_mm != Some(0.) || before <= lower || mean <= 0. {
                return None;
            }
            Some(Pair {
                date_local: w[1],
                before,
                after: b.vwc_5cm?,
                mean_reference_et_mm_day: mean,
            })
        })
        .collect()
}

/// Return the retained daily fraction at mean calibration demand for each arm.
fn summer_fit(pairs: &[Pair], lower: f64) -> Option<SummerFit> {
    if pairs.len() < 2 {
        return None;
    }
    let mean = pairs
        .iter()
        .map(|p| p.mean_reference_et_mm_day)
        .sum::<f64>()
        / pairs.len() as f64;
    let mut best = [(f64::INFINITY, 0.); 2];
    for i in 1..1000 {
        let retained = f64::from(i) / 1000.;
        let mut sse = [0.; 2];
        for p in pairs {
            for (s, f) in sse
                .iter_mut()
                .zip([retained, retained.powf(p.mean_reference_et_mm_day / mean)])
            {
                *s += (lower + (p.before - lower) * f - p.after).powi(2);
            }
        }
        for (score, b) in sse.into_iter().zip(&mut best) {
            if score < b.0 {
                *b = (score, retained);
            }
        }
    }
    Some(SummerFit {
        reference_demand_mm_day: mean,
        constant_retained_per_day: best[0].1,
        demand_scaled_retained_per_day: best[1].1,
    })
}

pub(in crate::experiments) mod july;
pub(in crate::experiments) const FROZEN: &[u8] =
    include_bytes!("../../../../../../../data/experiments/uscrn-soil-training.json");

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::experiments) struct Training {
    protocol: String,
    training_sha256: BTreeMap<String, String>,
    pub(in crate::experiments::drydown::transfer) asheville: Calibration,
    stations: BTreeMap<String, StationFit>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StationFit {
    pub(super) spring: SpringFit,
    effective_rain_fraction: Option<f64>,
    summer: Option<SummerFit>,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SummerFit {
    reference_demand_mm_day: f64,
    constant_retained_per_day: f64,
    demand_scaled_retained_per_day: f64,
}
impl StationFit {
    pub(super) fn wetting(&self, global: Calibration) -> Option<Calibration> {
        Some(Calibration {
            rain_fraction: self.effective_rain_fraction?,
            ..self.spring.local(global)?
        })
    }
    fn living(&self, global: Calibration) -> Option<Calibration> {
        Some(Calibration {
            fraction: self.summer?.constant_retained_per_day,
            ..self.wetting(global)?
        })
    }
}
impl Training {
    pub(super) fn station(&self, id: &str) -> Result<&StationFit> {
        self.stations
            .get(id)
            .ok_or_else(|| format!("missing frozen training for WBAN {id}").into())
    }
}
fn training_sources() -> BTreeMap<String, String> {
    [
        ("asheville_spring_2023", water::DATA.as_bytes()),
        ("regional_spring_2023", TRAIN),
        ("june_2024_water", TEST),
        ("june_2025_water", wetting::TEST_2025),
        ("june_2024_temperature", TEMPERATURE[0]),
        ("june_2025_temperature", TEMPERATURE[1]),
    ]
    .map(|(name, bytes)| (name.into(), ecosim::checksum(bytes)))
    .into()
}
pub(in crate::experiments) fn frozen() -> Result<Training> {
    let table: Training = serde_json::from_slice(FROZEN)?;
    if table.protocol != "uscrn-soil-training"
        || table.training_sha256 != training_sources()
        || table.stations.len() != ADDITIONAL_SITES.len() + SITES.len()
    {
        return Err("frozen soil calibration does not match its training inputs or roster".into());
    }
    for (id, _) in ADDITIONAL_SITES.iter().chain(&SITES) {
        table.station(id)?;
    }
    Ok(table)
}
// Retain actual training pairs in the June report without copying measurements into the parameter file.
fn summer_pairs(fits: &Training) -> Result<BTreeMap<String, Vec<Pair>>> {
    let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
    let mut output = BTreeMap::new();
    for ((year, temperatures), observations) in (2024..=2025)
        .zip(TEMPERATURE)
        .zip([TEST, wetting::TEST_2025])
    {
        let climate = demand(temperatures, year, &roster)?;
        let soil = stations(observations, &roster, |d| dates(year).any(|v| v == d))?;
        for &(id, _) in &roster {
            let rows = output.entry(id.to_owned()).or_insert_with(Vec::new);
            if let (Some(site), Some(et), Some(f)) = (
                soil.get(id),
                climate.get(id),
                fits.station(id)?.wetting(fits.asheville),
            ) {
                rows.extend(pairs(site, et, year, f.lower));
            }
        }
    }
    Ok(output)
}
pub(in crate::experiments) fn train() -> Result<Training> {
    let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
    let mut history = stations(TRAIN, &roster, |d| spring().any(|v| v == d))?;
    let asheville = calibration()?;
    let mut table = Training {
        protocol: "uscrn-soil-training".into(),
        training_sha256: training_sources(),
        asheville,
        stations: BTreeMap::new(),
    };
    for (id, _) in roster {
        let days = history.remove(id).unwrap_or_default();
        let spring = train_spring(&days)?;
        let wetting = spring
            .local(asheville)
            .map(|fit| wetting::fit_rain(&days, fit))
            .transpose()?
            .flatten();
        table.stations.insert(
            id.to_owned(),
            StationFit {
                spring,
                effective_rain_fraction: wetting.map(|fit| fit.rain_fraction),
                summer: None,
            },
        );
    }
    let pairs = summer_pairs(&table)?;
    for (id, station) in &mut table.stations {
        station.summer = station
            .wetting(asheville)
            .and_then(|f| summer_fit(&pairs[id], f.lower));
    }
    Ok(table)
}
pub(in crate::experiments) fn with_fits(fits: &Training) -> Result<Value> {
    let roster: Vec<_> = ADDITIONAL_SITES.iter().chain(&SITES).copied().collect();
    let pairs = summer_pairs(fits)?;
    let climates = demand(TEMPERATURE[2], 2026, &roster)?;
    let soils = stations(SOIL_26, &roster, |d| dates(2026).any(|v| v == d))?;
    let empty_demand = Demand::new();
    let empty_soil = Station::new();
    let mut rows = vec![];
    let mut signs = [[0_u32; 4]; 3];
    let mut compared = 0;
    let mut improved = 0;
    for (id, name) in roster {
        let fit = fits.station(id)?;
        let (spring, summer) = (fit.wetting(fits.asheville), fit.summer);
        let training = &fit.spring;
        let calibration_pairs = &pairs[id];
        let et = climates.get(id).unwrap_or(&empty_demand);
        let soil = soils.get(id).unwrap_or(&empty_soil);
        let mut arms = json!({});
        for (i, key) in ["spring", "summer_constant", "summer_demand"]
            .into_iter()
            .enumerate()
        {
            let fit = match (spring, summer) {
                (Some(f), _) if i == 0 => Some((f, None)),
                (Some(f), Some(rates)) => {
                    let scales = (i == 2).then(|| {
                        et.iter()
                            .map(|(&d, &v)| (d, v / rates.reference_demand_mm_day))
                            .collect::<Demand>()
                    });
                    Some((
                        Calibration {
                            fraction: if i == 1 {
                                rates.constant_retained_per_day
                            } else {
                                rates.demand_scaled_retained_per_day
                            },
                            ..f
                        },
                        scales,
                    ))
                }
                _ => None,
            };
            let Some((f, scales)) = fit else {
                arms[key] = json!({"status":"insufficient calibration pairs","scores":null});
                continue;
            };
            let mut score = score_scaled(soil, &f, 2026, scales.as_ref())?;
            score["retained_at_reference_demand"] = json!(f.fraction);
            if let Some(bias) = score["scores"]["drydown"]["bias"].as_f64() {
                signs[i][if bias > 0. {
                    0
                } else if bias < 0. {
                    1
                } else {
                    2
                }] += 1;
                let s = &score["scores"];
                let rmse = |k: &str| s[k]["rmse"].as_f64().ok_or("missing RMSE");
                let v = rmse("drydown")?;
                signs[i][3] += u32::from(v < rmse("fixed_initial")? && v < rmse("rain_only")?);
            }
            arms[key] = score;
        }
        if let (Some(a), Some(b)) = (
            arms["summer_constant"]["scores"]["drydown"]["rmse"].as_f64(),
            arms["summer_demand"]["scores"]["drydown"]["rmse"].as_f64(),
        ) {
            compared += 1;
            improved += usize::from(b < a);
        }
        let sources = [2023,2024,2025,2026].map(|y|format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/{y}/CRND0103-{y}-{name}.txt"));
        rows.push(json!({"station":name,"wban":id,"spring_fit":training,"rain_fraction":spring.map(|f|f.rain_fraction),
            "summer_training_pairs":calibration_pairs,"reference_demand_mm_day":summer.map(|f|f.reference_demand_mm_day),"test_demand_mm_day":et,"arms":arms,
            "sources":sources}));
    }
    let summary:BTreeMap<_,_>=["spring","summer_constant","summer_demand"].into_iter().zip(signs.map(|[high,low,exact,wins]|json!({"scored":high+low+exact,"mean_high":high,"mean_low":low,"mean_exact":exact,"beats_both_fixed_origin":wins}))).collect();
    Ok(
        json!({"protocol":"uscrn-summer-demand-forward","status":"experimental temporal holdout, previously examined stations",
        "training":"April–May 2023 for storage and wetting. Adjacent rain-free pairs in June 2024 and June 2025 for summer rates.",
        "evaluation":"May 31, 2026 initialization and June 2026 open-loop replay conditional on measured rain and temperature. No target updates.",
        "summary":summary,"demand_vs_summer_constant":{"paired_stations":compared,"lower_rmse":improved},
        "sha256":{"spring":ecosim::checksum(TRAIN),"soil_years_2024_to_2026":([TEST,wetting::TEST_2025,SOIL_26].map(ecosim::checksum)),
        "temperature_years_2024_to_2026":TEMPERATURE.map(ecosim::checksum),"model":ecosim::checksum(include_bytes!("../../../../../../engine/src/soil/drydown.rs")),
        "et":ecosim::checksum(include_bytes!("../../../../../../engine/src/environment/weather/reference_et.rs")),"experiment":ecosim::checksum(include_bytes!("summer.rs")),
        "wetting_fit":ecosim::checksum(include_bytes!("wetting.rs")),"spring_fit":ecosim::checksum(include_bytes!("../forward.rs")),
        "station_scoring":ecosim::checksum(include_bytes!("../../transfer.rs")),"integration":ecosim::checksum(include_bytes!("../../../drydown.rs"))},"stations":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_coefficients_reproduce_from_training_inputs() -> Result<()> {
        assert_eq!(
            serde_json::to_value(frozen()?)?,
            serde_json::to_value(train()?)?
        );
        Ok(())
    }
    #[test]
    fn forward_rollout_never_assimilates_june_targets_and_preserves_water() -> Result<()> {
        let fit = calibration()?;
        let mut site: Station = dates(2026)
            .map(|d| {
                (
                    d,
                    Day {
                        rain_mm: Some(2.),
                        vwc_5cm: Some(0.2),
                    },
                )
            })
            .collect();
        let mut demand: Demand = dates(2026).skip(1).map(|d| (d, 1.5)).collect();
        let base = score_scaled(&site, &fit, 2026, Some(&demand))?;
        for row in site.range_mut(20260601..).map(|(_, r)| r) {
            row.vwc_5cm = Some(0.4);
        }
        let altered = score_scaled(&site, &fit, 2026, Some(&demand))?;
        assert_eq!(base["drydown_budget"], altered["drydown_budget"]);
        assert!(base["drydown_budget"]["residual_m"].as_f64().unwrap().abs() < 1e-12);
        for i in 0..30 {
            assert_eq!(base["days"][i]["drydown"], altered["days"][i]["drydown"]);
        }
        assert_ne!(base["scores"]["drydown"], altered["scores"]["drydown"]);
        demand.remove(&20260624);
        let missing = score_scaled(&site, &fit, 2026, Some(&demand))?;
        assert!(missing["scores"].is_null());
        assert_eq!(missing["missing_demand_dates"], json!([20260624]));
        Ok(())
    }
    #[test]
    fn equal_demand_reduces_to_constant_rate_and_missing_pairs_are_excluded() {
        let d = |v, r| Day {
            rain_mm: r,
            vwc_5cm: v,
        };
        let s = Station::from([
            (20250531, d(Some(0.3), Some(0.))),
            (20250601, d(Some(0.2), Some(0.))),
            (20250602, d(Some(0.15), Some(0.))),
            (20250603, d(None, Some(0.))),
            (20250604, d(Some(0.4), Some(0.))),
        ]);
        let et = dates(2025).map(|k| (k, 4.)).collect::<Demand>();
        let p = pairs(&s, &et, 2025, 0.1);
        assert_eq!(p.len(), 2);
        let rates = summer_fit(&p, 0.1).unwrap();
        assert_eq!(rates.reference_demand_mm_day, 4.);
        assert_eq!(rates.constant_retained_per_day, 0.5);
        assert_eq!(rates.demand_scaled_retained_per_day, 0.5);
        assert!(summer_fit(&p[..1], 0.1).is_none());
        assert!(pairs(&s, &Demand::new(), 2025, 0.).is_empty());
    }
}
