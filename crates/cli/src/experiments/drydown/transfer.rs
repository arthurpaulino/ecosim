//! Frozen spatial transfer to two USCRN stations. Preserve missing forcing.
pub(in crate::experiments) mod forward;
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const DATA: &[u8] = include_bytes!("../../../../../data/observations/uscrn-transfer-june-2023.csv");
const SITES: [(&str, &str); 2] = [
    ("03758", "NC_Durham_11_W"),
    ("63850", "GA_Watkinsville_5_SSE"),
];

const REGIONAL_DATA: &[u8] =
    include_bytes!("../../../../../data/observations/uscrn-regional-june-2023.csv");
const ADDITIONAL_SITES: [(&str, &str); 6] = [
    ("63856", "GA_Brunswick_23_S"),
    ("63829", "GA_Newton_11_SW"),
    ("63828", "GA_Newton_8_W"),
    ("53878", "NC_Asheville_13_S"),
    ("63826", "SC_Blackville_3_W"),
    ("03728", "SC_McClellanville_7_NE"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    wban: String,
    date_local: u32,
    rain_mm: f64,
    vwc_5cm: f64,
}

#[derive(Serialize, Clone, Copy, Default)]
struct Day {
    rain_mm: Option<f64>,
    vwc_5cm: Option<f64>,
}

type Station = BTreeMap<u32, Day>;

fn dates(year: u32) -> impl Iterator<Item = u32> {
    let base = year * 10000;
    std::iter::once(base + 531).chain(base + 601..=base + 630)
}

fn june_2023(date: u32) -> bool {
    dates(2023).any(|d| d == date)
}

fn stations(
    bytes: &[u8],
    roster: &[(&str, &str)],
    allowed: impl Fn(u32) -> bool,
) -> Result<BTreeMap<String, Station>> {
    let mut stations: BTreeMap<String, Station> = BTreeMap::new();
    for raw in csv::Reader::from_reader(bytes).deserialize::<Raw>() {
        let r = raw?;
        if !roster.iter().any(|(code, _)| *code == r.wban) || !allowed(r.date_local) {
            return Err("unexpected transfer station or date".into());
        }
        let rain = (r.rain_mm != -9999.).then_some(r.rain_mm);
        let vwc = (r.vwc_5cm != -99.).then_some(r.vwc_5cm);
        if rain.is_some_and(|v| !v.is_finite() || v < 0.)
            || vwc.is_some_and(|v| !(0. ..=1.).contains(&v))
        {
            return Err("USCRN daily observation outside range".into());
        }
        let day = Day {
            rain_mm: rain,
            vwc_5cm: vwc,
        };
        if stations
            .entry(r.wban)
            .or_default()
            .insert(r.date_local, day)
            .is_some()
        {
            return Err("duplicate transfer station date".into());
        }
    }
    Ok(stations)
}

fn score_station(site: &Station, cal: &Calibration, year: u32) -> Result<Value> {
    score_scaled(site, cal, year, None)
}
fn score_scaled(
    site: &Station,
    cal: &Calibration,
    year: u32,
    scales: Option<&BTreeMap<u32, f64>>,
) -> Result<Value> {
    let reading = |date: u32| site.get(&date).copied().unwrap_or_default();
    let initial = reading(year * 10000 + 531).vwc_5cm;
    let missing_rain: Vec<_> = dates(year)
        .skip(1)
        .filter(|d| reading(*d).rain_mm.is_none())
        .collect();
    let missing_vwc: Vec<_> = dates(year)
        .skip(1)
        .filter(|d| reading(*d).vwc_5cm.is_none())
        .collect();
    let mut coverage = json!({
        "initial_vwc":initial, "missing_rain_dates":missing_rain, "missing_target_dates":missing_vwc,
        "absent_rows":dates(year).filter(|d| !site.contains_key(d)).collect::<Vec<_>>(),
        "scores":null, "days":dates(year).skip(1).map(|d| json!({"date_local":d, "observation":reading(d)})).collect::<Vec<_>>()
    });
    let Some(initial) = initial.filter(|_| missing_rain.is_empty() && missing_vwc.len() < 30)
    else {
        coverage["status"] = json!("unscored due to incomplete initialization, forcing or targets");
        return Ok(coverage);
    };
    if let Some(rates) = scales {
        let missing: Vec<_> = dates(year)
            .skip(1)
            .filter(|d| !rates.contains_key(d))
            .collect();
        if !missing.is_empty() {
            coverage["status"] = json!("unscored due to incomplete daily atmospheric demand");
            coverage["missing_demand_dates"] = json!(missing);
            return Ok(coverage);
        }
    }
    let (mut dry, mut wet) = cal.columns(initial)?;
    let mut scores: [Errors; 3] = Default::default();
    let mut previous_errors = Errors::default();
    let mut dry_previous_pairs = Errors::default();
    let mut prev = Some(initial);
    let mut prev_count = 0;
    for (row, date) in coverage["days"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(dates(year).skip(1))
    {
        let day = reading(date);
        let rain = day.rain_mm.unwrap() / 1000.;
        let scale = scales.map_or(1., |m| m[&date]);
        let predicted = station_day_scaled(&mut dry, rain, scale)?;
        if scales.is_some() {
            row["recession_scale"] = json!(scale);
        }
        let rain_only = station_day(&mut wet, rain)?;
        if let Some(obs) = day.vwc_5cm {
            for (score, value) in scores.iter_mut().zip([predicted, rain_only, initial]) {
                score.add(value, obs);
            }
            if let Some(p) = prev {
                previous_errors.add(p, obs);
                dry_previous_pairs.add(predicted, obs);
                prev_count += 1;
            }
        }
        row["drydown"] = json!(predicted);
        row["rain_only"] = json!(rain_only);
        row["previous_day"] = json!(prev);
        prev = day.vwc_5cm;
    }
    let [dry_metrics, wet_metrics, fixed_metrics] = scores;
    coverage["scores"] = json!({
        "drydown":dry_metrics.metrics()?, "rain_only":wet_metrics.metrics()?, "fixed_initial":fixed_metrics.metrics()?,
        "previous_day": (prev_count > 0).then(|| previous_errors.metrics()).transpose()?,
        "drydown_on_previous_day_pairs": (prev_count > 0).then(|| dry_previous_pairs.metrics()).transpose()?
    });
    coverage["status"] = json!("scored");
    coverage["effective_capacity_vwc"] = json!(cal.capacity.max(initial));
    coverage["drydown_budget"] = json!(dry.balance());
    coverage["rain_only_budget"] = json!(wet.balance());
    Ok(coverage)
}

// Both runs here receive the same observed hourly-derived daily amount.
fn rainfall_timing(nc: &Station, cal: &Calibration) -> Result<Value> {
    let series = crate::uscrn_hourly::hours(crate::uscrn_hourly::DATA)?;
    let initial = nc
        .get(&20230531)
        .and_then(|d| d.vwc_5cm)
        .ok_or("missing initial moisture")?;
    let (mut resolved, _) = cal.columns(initial)?;
    let (mut uniform, _) = cal.columns(initial)?;
    let (mut daily_product, _) = cal.columns(initial)?;
    let mut scores: [Errors; 3] = Default::default();
    let mut days = vec![];
    for (date, hours) in dates(2023).skip(1).zip(series.as_chunks::<24>().0) {
        let day = nc.get(&date).ok_or("missing daily station row")?;
        let daily_mm = day.rain_mm.ok_or("missing daily rain")?;
        let hourly_mm: f64 = hours.iter().map(|h| h.rain_mm).sum();
        let mut sum = 0.;
        for hour in hours {
            sum += station_hour(&mut resolved, hour.rain_mm / 1000.)?;
        }
        let predictions = [
            sum / 24.,
            station_day(&mut uniform, hourly_mm / 1000.)?,
            station_day(&mut daily_product, daily_mm / 1000.)?,
        ];
        if let Some(obs) = day.vwc_5cm {
            for (s, p) in scores.iter_mut().zip(predictions) {
                s.add(p, obs);
            }
        }
        days.push(json!({"date_local":date,"daily_product_rain_mm":daily_mm,"hourly_rain_sum_mm":hourly_mm,
            "observed_vwc":day.vwc_5cm,"with_hourly_timing":predictions[0],"with_uniform_hourly_sum":predictions[1],
            "with_uniform_daily_product":predictions[2]}));
    }
    let [hourly, same_total, daily] = scores;
    Ok(
        json!({"protocol":"durham-rain-timing","status":"development diagnostic, site outcomes previously examined",
        "source":crate::uscrn_hourly::SOURCE, "projection_sha256":ecosim::checksum(crate::uscrn_hourly::DATA),
        "reader_sha256":ecosim::checksum(include_bytes!("../../uscrn_hourly.rs")),
        "hourly_timing":hourly.metrics()?,"uniform_hourly_sum":same_total.metrics()?,"uniform_daily_product":daily.metrics()?,
        "hourly_budget":resolved.balance(),"uniform_hourly_sum_budget":uniform.balance(),"daily_product_budget":daily_product.balance(),
        "days":days}),
    )
}

pub(in crate::experiments) fn report() -> Result<Value> {
    let mut stations = stations(DATA, &SITES, june_2023)?;
    let cal = calibration()?;
    let mut timing = Value::Null;
    let mut results = vec![];
    for (wban, name) in SITES {
        let observations = stations.remove(wban).unwrap_or_default();
        let mut station = score_station(&observations, &cal, 2023)?;
        if wban == "03758" && !station["scores"].is_null() {
            timing = rainfall_timing(&observations, &cal)?;
        }
        station["wban"] = json!(wban);
        station["station"] = json!(name);
        station["source"] = json!(format!(
            "https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2023/CRND0103-2023-{name}.txt"
        ));
        results.push(station);
    }
    Ok(json!({
        "protocol":"uscrn-spatial-drydown", "status":"experimental external-site component evaluation",
        "training":"Asheville 8 SSW, April-May 2023", "test":"June 2023, conditional on station rain and May 31 observed moisture",
        "units":"m³/m³", "capacity_vwc":cal.capacity, "lower_vwc":cal.lower, "tau_days":cal.tau_days(),
        "dry_pairs":cal.pairs,"model":ecosim::drydown::MODEL, "layer_m":THICKNESS_M,
        "dictionary":"https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/README.txt",
        "data_columns":"WBANNO, LST_DATE, P_DAILY_CALC (mm), SOIL_MOISTURE_5_DAILY (m³/m³)",
        "sha256":{"training":ecosim::checksum(water::DATA.as_bytes()), "projection":ecosim::checksum(DATA),
            "model":ecosim::checksum(include_bytes!("../../../../engine/src/soil/drydown.rs")),
            "calibration_and_column":ecosim::checksum(include_bytes!("../drydown.rs")),
            "experiment":ecosim::checksum(include_bytes!("transfer.rs"))},
        "stations":results, "durham_rainfall_timing":timing
    }))
}

pub(in crate::experiments) fn regional(training: &forward::summer::Training) -> Result<Value> {
    let mut observations = stations(REGIONAL_DATA, &ADDITIONAL_SITES, june_2023)?;
    observations.extend(stations(DATA, &SITES, june_2023)?);
    let cal = training.asheville;
    let mut rows = vec![];
    // Each station contributes at most one sign, independent of its number of dates.
    let mut fresh_signs = [0_u32; 3];
    let mut all_signs = [0_u32; 3];
    for &(wban, name) in ADDITIONAL_SITES.iter().chain(&SITES) {
        let result = score_station(&observations.remove(wban).unwrap_or_default(), &cal, 2023)?;
        let fresh = ADDITIONAL_SITES.iter().any(|(code, _)| *code == wban);
        if let Some(bias) = result["scores"]["drydown"]["bias"].as_f64() {
            let index = if bias > 0. {
                0
            } else if bias < 0. {
                1
            } else {
                2
            };
            all_signs[index] += 1;
            if fresh {
                fresh_signs[index] += 1;
            }
        }
        rows.push(json!({"station":name,"wban":wban,"source":format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2023/CRND0103-2023-{name}.txt"),
            "exposure":if fresh {"reserved before examining values for the regional check"}else{"previous transfer experiment"},
            "near_training_station":wban=="53878", "evaluation":result}));
    }
    let counts = |[over, under, zero]: [u32; 3]| json!({"positive_bias":over,"negative_bias":under,"zero_bias":zero,"scored":over+under+zero});
    Ok(
        json!({"protocol":"uscrn-regional-bias","target":"daily volumetric water content at 5 cm (m³/m³)",
        "roster":"All Georgia, North Carolina and South Carolina stations listed for 2023 except the Asheville 8 SSW training station",
        "roster_source":"https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2023/",
        "training":"Asheville April-May only, no updates within the test month",
        "timing":"June 2023, daily rain distributed uniformly; local standard days", "training_pairs":cal.pairs,
        "skill_context":"Rain-only and fixed initial moisture run open loop. Previous-day persistence receives observations daily. Nearby stations and successive days may share errors.",
        "sha256":{"regional_projection":ecosim::checksum(REGIONAL_DATA),"earlier_projection":ecosim::checksum(DATA),
            "training_projection":ecosim::checksum(water::DATA.as_bytes()),"protocol_code":ecosim::checksum(include_bytes!("transfer.rs")),
            "column_driver":ecosim::checksum(include_bytes!("../drydown.rs")),"model_code":ecosim::checksum(include_bytes!("../../../../engine/src/soil/drydown.rs"))},
        "all_station_signs":counts(all_signs),"new_station_signs":counts(fresh_signs),"stations":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_sites_are_accounted_for_including_missing_weather() -> Result<()> {
        let r = report()?;
        assert_eq!(
            ecosim::checksum(DATA),
            "2100a8f32d0fb1197558a698a4a4ff9e2110b265abd85b0fa60a0ebda7499bb8"
        );
        let nc = &r["stations"][0];
        assert_eq!(nc["scores"]["drydown"]["n"], 30);
        assert!(nc["drydown_budget"]["residual_m"].as_f64().unwrap().abs() < 1e-12);
        let ga = &r["stations"][1];
        assert!(ga["scores"].is_null());
        assert_eq!(ga["missing_rain_dates"].as_array().unwrap().len(), 11);
        Ok(())
    }

    #[test]
    fn missing_target_does_not_update_open_loop_trajectory() -> Result<()> {
        let cal = calibration()?;
        let mut nc = stations(DATA, &SITES, june_2023)?.remove("03758").unwrap();
        let before = score_station(&nc, &cal, 2023)?;
        nc.get_mut(&20230610).unwrap().vwc_5cm = None;
        let after = score_station(&nc, &cal, 2023)?;
        assert_eq!(after["scores"]["previous_day"]["n"], 28);
        assert_eq!(after["scores"]["drydown"]["n"], 29);
        for i in 0..30 {
            assert_eq!(before["days"][i]["drydown"], after["days"][i]["drydown"]);
        }
        Ok(())
    }
}
