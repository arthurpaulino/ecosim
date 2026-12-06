//! Coverage of the weather record for the Dois Vizinhos growth experiment.
mod astronomy;
use crate::site_growth::{RAIN, RAIN_SOURCE, monthly_rain};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use ecosim::{Tick, checksum, solar};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::File, io::Read};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const EVIDENCE: &[u8] = include_bytes!("../../../data/sites/dois-vizinhos/weather-evidence.json");
const LIMIT: u64 = 12 * 1024 * 1024;
// Automatic-station messages summarize the preceding hour (INMET weather glossary).
const FIELDS: [&str; 5] = [
    "min_air_c",
    "rain_mm",
    "global_radiation_kj_m2",
    "relative_humidity_pct",
    "dry_bulb_air_c",
];
#[derive(Clone, Copy, Default)]
enum Sample {
    Value(f64),
    Invalid,
    #[default]
    Missing,
}
type Hourly = BTreeMap<NaiveDateTime, [Sample; FIELDS.len()]>;

fn normalized(s: &str) -> String {
    s.trim()
        .trim_start_matches('\u{feff}')
        .to_uppercase()
        .replace(['Á', 'À', 'Ã', 'Â'], "A")
        .replace(['É', 'Ê'], "E")
        .replace('Í', "I")
        .replace(['Ó', 'Ô', 'Õ'], "O")
        .replace('Ú', "U")
        .replace('Ç', "C")
        .replace(['°', 'º'], "")
}

fn number(s: &str) -> Result<f64> {
    let x: f64 = s.trim().replace(',', ".").parse()?;
    if !x.is_finite() {
        return Err("nonfinite station number".into());
    }
    Ok(x)
}

fn sample(s: &str, field: usize) -> Sample {
    if matches!(s.trim(), "" | "////" | "/////" | "NA" | "NULL") {
        return Sample::Missing;
    }
    match number(s) {
        Ok(-9999.) => Sample::Missing,
        Ok(x)
            if match field {
                0 | 4 => x >= -273.15,
                1 | 2 => x >= 0.,
                _ => (0. ..=100.).contains(&x),
            } =>
        {
            Sample::Value(x)
        }
        _ => Sample::Invalid,
    }
}

fn stamp(date: &str, time: &str) -> Result<NaiveDateTime> {
    let day = NaiveDate::parse_from_str(&date.trim().replace('/', "-"), "%Y-%m-%d")?;
    let t = time.trim().trim_end_matches("UTC").trim();
    let format = if t.contains(':') { "%H:%M" } else { "%H%M" };
    let t = NaiveTime::parse_from_str(t, format)?;
    if t.minute() != 0 {
        return Err("expected whole UTC hour".into());
    }
    Ok(day.and_time(t))
}

fn read_year(bytes: &[u8], year: i32, hours: &mut Hourly, evidence: &Value) -> Result<Value> {
    let decoded;
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => {
            decoded = bytes.iter().copied().map(char::from).collect::<String>();
            &decoded
        }
    };
    let mut meta = BTreeMap::new();
    let mut body = text;
    let header = loop {
        let (line, rest) = body.split_once('\n').ok_or("missing station table")?;
        body = rest;
        let (key, v) = line.split_once(';').ok_or("invalid station metadata")?;
        let key = normalized(key.trim_end_matches(':'));
        if key.starts_with("DATA") && !key.contains("FUNDACAO") {
            break line;
        }
        if meta.insert(key, v.trim().trim_end_matches(';')).is_some() {
            return Err("duplicate station metadata".into());
        }
    };
    if meta.get("CODIGO (WMO)").copied() != Some("A843") {
        return Err("expected station A843".into());
    }
    let coordinate = |k| {
        number(
            meta.get(k)
                .ok_or("missing station coordinates or elevation")?,
        )
    };
    let lat = coordinate("LATITUDE")?;
    let lon = coordinate("LONGITUDE")?;
    let alt = coordinate("ALTITUDE")?;
    if lat.abs() > 90. || lon.abs() > 180. {
        return Err("invalid station coordinates".into());
    }
    let columns: Vec<_> = header.trim_end().split(';').map(normalized).collect();
    let index = |prefix: &str, unit: &str| -> Result<usize> {
        let hits: Vec<_> = columns
            .iter()
            .enumerate()
            .filter(|(_, s)| s.starts_with(prefix) && s.contains(unit))
            .map(|(i, _)| i)
            .collect();
        if let [i] = hits.as_slice() {
            Ok(*i)
        } else {
            Err(format!("missing or ambiguous station field {prefix} ({unit})").into())
        }
    };
    let date = index("DATA", "")?;
    let time = index("HORA", "UTC")?;
    let cols = [
        index("TEMPERATURA MINIMA NA HORA ANT", "(C)")?,
        index("PRECIPITACAO TOTAL", "MM")?,
        index("RADIACAO GLOBAL", "KJ/M")?,
        index("UMIDADE RELATIVA DO AR, HORARIA", "%")?,
        index("TEMPERATURA DO AR - BULBO SECO, HORARIA", "(C)")?,
    ];
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .has_headers(false)
        .from_reader(body.as_bytes());
    let mut count = 0;
    for row in reader.records() {
        let row = row?;
        let field = |i| row.get(i).ok_or("short station record");
        let at = stamp(field(date)?, field(time)?)?;
        if at.year() != year {
            return Err(format!("record outside station file year {year}").into());
        }
        let mut values = [Sample::Missing; FIELDS.len()];
        for (i, col) in cols.iter().enumerate() {
            values[i] = sample(field(*col)?, i);
        }
        if hours.insert(at, values).is_some() {
            return Err(format!("duplicate station hour {at}").into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("empty station year".into());
    }
    let geo = &evidence["field_coordinates_deg"];
    let field_lat = geo[0].as_f64().ok_or("missing field latitude")?;
    let field_lon = geo[1].as_f64().ok_or("missing field longitude")?;
    let a = ((lat - field_lat).to_radians() / 2.).sin().powi(2)
        + lat.to_radians().cos()
            * field_lat.to_radians().cos()
            * ((lon - field_lon).to_radians() / 2.).sin().powi(2);
    let elevations = &evidence["field_elevation_range_m"];
    Ok(
        json!({"year":year,"member_sha256":checksum(bytes),"archive_url":evidence["hourly_archives"][(year-2013) as usize],
        "rows_in_file":count,"latitude_deg":lat,"longitude_deg":lon,"station_elevation_m":alt,
        "approx_horizontal_distance_to_field_m":2.*6371000.*a.clamp(0.,1.).sqrt().asin(),
        "station_minus_field_elevation_m":[alt-elevations[1].as_f64().ok_or("missing elevation")?,alt-elevations[0].as_f64().ok_or("missing elevation")?]}),
    )
}

#[derive(Default)]
struct Stats {
    valid: usize,
    absent: usize,
    missing: usize,
    invalid: usize,
    min: Option<f64>,
    sum: f64,
}
impl Stats {
    fn observe(&mut self, x: Option<Sample>) {
        match x {
            None => self.absent += 1,
            Some(Sample::Missing) => self.missing += 1,
            Some(Sample::Invalid) => self.invalid += 1,
            Some(Sample::Value(v)) => {
                self.valid += 1;
                self.sum += v;
                self.min = Some(self.min.map_or(v, |m| m.min(v)));
            }
        }
    }
    fn counts(&self) -> Value {
        json!({"valid":self.valid,"absent_hours":self.absent,"missing_values":self.missing,"invalid_values":self.invalid})
    }
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(0, 0, 0).unwrap()
}

fn month(
    hours: &Hourly,
    start: NaiveDateTime,
    end: NaiveDateTime,
    municipal: f64,
) -> Result<Value> {
    let n = (end - start).num_hours();
    let mut stats: [Stats; FIELDS.len()] = Default::default();
    let mut vpd = Stats::default();
    for h in 1..=n {
        let row = hours.get(&(start + Duration::hours(h)));
        for (i, s) in stats.iter_mut().enumerate() {
            s.observe(row.map(|r| r[i]));
        }
        vpd.observe(row.map(|r| {
            match (r[4], r[3]) {
                (Sample::Value(c), Sample::Value(rh)) => ecosim::weather::Air {
                    dry_bulb_k: c + 273.15,
                    relative_humidity: rh / 100.,
                }
                .pressures()
                .map_or(Sample::Invalid, |p| Sample::Value(p.deficit_pa)),
                (Sample::Invalid, _) | (_, Sample::Invalid) => Sample::Invalid,
                _ => Sample::Missing,
            }
        }));
    }
    let mut counts = json!({});
    for (key, s) in FIELDS.iter().zip(&stats) {
        counts[key] = s.counts();
    }
    if stats.iter().any(|s| !s.sum.is_finite()) {
        return Err("monthly aggregation overflow".into());
    }
    let total = (stats[1].valid == n as usize).then_some(stats[1].sum);
    Ok(
        json!({"counts":counts,"lowest_available_hourly_min_c":stats[0].min,
        "paired_air_vpd_pa":{"model":ecosim::weather::AIR_MODEL,"counts":vpd.counts(),
            "mean_available":(vpd.valid>0).then(||vpd.sum/vpd.valid as f64),
            "mean_complete":(vpd.valid==n as usize).then(||vpd.sum/n as f64)},
        "dry_bulb_mean_of_available_c":(stats[4].valid>0).then(||stats[4].sum/stats[4].valid as f64),
        "minimum_c_complete":stats[0].min.filter(|_|stats[0].valid==n as usize),
        "rain_sum_of_available_mm":(stats[1].valid>0).then_some(stats[1].sum),"rain_total_complete_mm":total,
        "station_minus_municipal_mm":total.map(|v|v-municipal)}),
    )
}

fn nights(hours: &Hourly, start: NaiveDateTime, end: NaiveDateTime) -> Vec<Value> {
    let mut result = vec![];
    let mut evening = start + Duration::hours(21);
    while evening + Duration::hours(12) <= end {
        let mut s = Stats::default();
        for h in 1..=12 {
            s.observe(hours.get(&(evening + Duration::hours(h))).map(|r| r[0]));
        }
        result.push(json!({"start_utc":evening.to_string(),"valid_hours":s.valid,
            "minimum_c_complete":s.min.filter(|_|s.valid==12),"lowest_available_hourly_min_c":s.min}));
        evening += Duration::days(1);
    }
    result
}

// Sample geometric day length at 12:00 local standard time (UTC−03) each day.
fn daylight_stats(site: solar::Site, start: NaiveDate, end: NaiveDate) -> Result<([f64; 2], f64)> {
    let mut sum = 0.;
    let mut range = [f64::INFINITY, f64::NEG_INFINITY];
    for d in 0..(end - start).num_days() {
        let noon = (start + Duration::days(d)).and_hms_opt(15, 0, 0).unwrap();
        let daylight = site
            .sun(Tick(noon.and_utc().timestamp()))?
            .geometric_daylight_hours;
        sum += daylight;
        range[0] = range[0].min(daylight);
        range[1] = range[1].max(daylight);
    }
    Ok((range, sum))
}

fn check_seasonal_daylight(site: solar::Site, published: &Value) -> Result<Vec<Value>> {
    let mut checks = vec![];
    for row in published["second_half_month_hours"]
        .as_array()
        .ok_or("missing published daylight values")?
    {
        let month = u32::try_from(row["month"].as_u64().ok_or("missing daylight month")?)?;
        let reported = row["hours"]
            .as_f64()
            .filter(|x| (0. ..=24.).contains(x))
            .ok_or("invalid published day length")?;
        let mut days = 0;
        let mut sum = 0.;
        let mut alternatives = [0.; 3];
        for year in [2013, 2014] {
            let start = NaiveDate::from_ymd_opt(year, month, 16).ok_or("invalid daylight month")?;
            let end = start.with_day(1).unwrap() + chrono::Months::new(1);
            sum += daylight_stats(site, start, end)?.1;
            for day in start.iter_days().take_while(|d| *d < end) {
                for (total, hours) in alternatives
                    .iter_mut()
                    .zip(astronomy::compare_day(site, day)?)
                {
                    *total += hours;
                }
            }
            days += (end - start).num_days();
        }
        let predicted = sum / days as f64;
        let [standard, usno_geometric, usno_standard] = alternatives.map(|x| x / days as f64);
        checks.push(json!({"month":month,"modeled_days":days,"reported_mean_h":reported,"modeled_mean_h":predicted,
            "modeled_minus_reported_min":(predicted-reported)*60.,
            "standard_sunrise_sunset_mean_h":standard,"standard_minus_reported_min":(standard-reported)*60.,
            "usno_geometric_mean_h":usno_geometric,"usno_standard_mean_h":usno_standard,
            "geometric_minus_usno_min":(predicted-usno_geometric)*60.,"standard_minus_usno_min":(standard-usno_standard)*60.}));
    }
    Ok(checks)
}

fn report(files: &[Vec<u8>]) -> Result<Value> {
    let evidence: Value = serde_json::from_slice(EVIDENCE)?;
    let start = NaiveDate::from_ymd_opt(2013, 6, 1).unwrap();
    let end = NaiveDate::from_ymd_opt(2014, 6, 1).unwrap();
    let mut hours = Hourly::new();
    let mut members = vec![];
    if !files.is_empty() && files.len() != 2 {
        return Err("both annual station files required".into());
    }
    for (year, bytes) in (2013..=2014).zip(files) {
        members.push(read_year(bytes, year, &mut hours, &evidence)?);
    }
    let coords = &evidence["field_coordinates_deg"];
    let site = solar::Site {
        latitude_deg: coords[0].as_f64().ok_or("missing field latitude")?,
        longitude_deg: coords[1].as_f64().ok_or("missing field longitude")?,
    };
    let mut rows = vec![];
    for (date, next, rain) in monthly_rain(RAIN, start, end)? {
        let name = date.format("%Y-%m").to_string();
        let published = &evidence["published_station_months"][&name];
        rows.push(json!({"month":name,"modeled_daylight_range_hours":daylight_stats(site,date,next)?.0,"expected_hours":(next-date).num_hours(),"municipal_rain_mm":rain,
            "published_station":published,"published_station_minus_municipal_mm":published["rain_total_mm"].as_f64().map(|v|v-rain),
            "hourly_audit":if files.is_empty() {None} else {Some(month(&hours,midnight(date),midnight(next),rain)?)} }));
    }
    Ok(
        json!({"protocol":"dois-vizinhos-weather-coverage","evidence":evidence,"municipal_source":RAIN_SOURCE,
        "sha256":{"municipal_projection":checksum(RAIN),"evidence_projection":checksum(EVIDENCE),"audit_code":checksum(include_bytes!("site_weather.rs")),"astronomy_check":checksum(include_bytes!("site_weather/astronomy.rs")), "solar_code":checksum(include_bytes!("../../engine/src/environment/solar.rs")),"air_code":checksum(include_bytes!("../../engine/src/environment/weather.rs")), "monthly_reader_code":checksum(include_bytes!("site_growth.rs"))},
        "daylight_model":{"id":solar::MODEL,"status":"experimental","implementation_sha256":checksum(include_bytes!("../../engine/src/environment/solar.rs")),
        "monthly_convention":"geometric solar centre, level horizon",
        "seasonal_conventions":"geometric centre at 0 degrees and standard sunrise/sunset at -0.833 degrees, declination sampled at 12:00 UTC-03",
        "source":"https://gml.noaa.gov/grad/solcalc/solareqns.PDF",
        "independent_calculation":{"method":"USNO approximate solar coordinates, local rise and set solved to one second with evolving declination, solar centre at 0 or -50 arcminutes",
        "coordinates":"https://aa.usno.navy.mil/faq/sun_approx","horizon":"https://aa.usno.navy.mil/faq/RST_defs"}},
        "audited_fields":FIELDS,"station_members":members,"hourly_status":if files.is_empty() {"members not supplied"} else {"audited supplied station members"},
        "clock":"UTC calendar months; automatic station observations summarize the preceding hour. Global radiation is treated as hour-ending accumulated energy.",
        "rain_comparison":"Nominal calendar months. Municipal gauge reporting cutoff and independence are unknown.",
        "night_window":"18:00 to 06:00 fixed UTC-03 standard time; only entire windows within the audit period; daylight-saving time is not applied",
        "seasonal_daylight_check":check_seasonal_daylight(site,&evidence["published_daylight"])?,"months":rows,"nights":(!files.is_empty()).then(|| nights(&hours,midnight(start),midnight(end)))}),
    )
}

pub(super) fn print(paths: &[&String]) -> Result<()> {
    let mut files = vec![];
    for path in paths {
        let mut bytes = vec![];
        File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err("station member exceeds 12 MiB".into());
        }
        files.push(bytes);
    }
    println!("{}", crate::report_json(&report(&files)?)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(rows: &str) -> Vec<u8> {
        format!("ESTACAO:;DOIS VIZINHOS\nCODIGO (WMO):;A843\nLATITUDE:;-25,69\nLONGITUDE:;-53,09\nALTITUDE:;520\nDATA (YYYY-MM-DD);HORA (UTC);PRECIPITAÇÃO TOTAL, HORÁRIO (mm);TEMPERATURA MÍNIMA NA HORA ANT. (AUT) (°C);RADIACAO GLOBAL (Kj/m²);UMIDADE RELATIVA DO AR, HORARIA (%);TEMPERATURA DO AR - BULBO SECO, HORARIA (°C);\n{rows}").into_bytes()
    }

    #[test]
    fn published_only_preserves_disagreement_without_inventing_coverage() -> Result<()> {
        let r = report(&[])?;
        assert_eq!(r, report(&[])?);
        let rows = r["months"].as_array().unwrap();
        assert_eq!(rows.len(), 12);
        let checks = r["seasonal_daylight_check"].as_array().unwrap();
        assert_eq!(checks.len(), 2);
        for (row, days, reported) in [(&checks[0], 30, 10.80), (&checks[1], 32, 13.56)] {
            assert_eq!(row["modeled_days"], days);
            for field in ["geometric_minus_usno_min", "standard_minus_usno_min"] {
                assert!(row[field].as_f64().unwrap().abs() < 1.);
            }
            assert!(
                row["standard_sunrise_sunset_mean_h"].as_f64().unwrap()
                    > row["modeled_mean_h"].as_f64().unwrap()
            );
            assert_eq!(row["reported_mean_h"], reported);
            let predicted = row["modeled_mean_h"].as_f64().unwrap();
            assert!(
                (row["modeled_minus_reported_min"].as_f64().unwrap()
                    - (predicted - reported) * 60.)
                    .abs()
                    < 1e-12
            );
        }
        assert!(
            rows[0]["modeled_daylight_range_hours"][1].as_f64().unwrap()
                < rows[6]["modeled_daylight_range_hours"][0].as_f64().unwrap()
        );
        assert_eq!(
            rows.iter()
                .map(|r| r["expected_hours"].as_i64().unwrap())
                .sum::<i64>(),
            8760
        );
        assert!(
            (rows[0]["published_station_minus_municipal_mm"]
                .as_f64()
                .unwrap()
                + 10.6)
                .abs()
                < 1e-10
        );
        assert_eq!(
            rows[1]["published_station"]["minimum_air_temperature_c"],
            -1.8
        );
        assert!(rows.iter().all(|r| r["hourly_audit"].is_null()));
        Ok(())
    }

    #[test]
    fn preceding_hour_extrema_totals_and_dry_bulb_means_cross_year_end() -> Result<()> {
        let files = [
            station("2013/12/31;2300 UTC;1,5;4,3;0;101;5,0;\n"),
            station(
                "2014-01-01;00:00;2,5;-1,8;0;95;3,0;\n2014-01-01;01:00;-9999;-9999;-2;////;6;\n",
            ),
        ];
        let r = report(&files)?;
        let dec = &r["months"][6]["hourly_audit"];
        let jan = &r["months"][7]["hourly_audit"];
        assert_eq!(dec["rain_sum_of_available_mm"], 4.);
        assert_eq!(dec["counts"]["relative_humidity_pct"]["invalid_values"], 1);
        assert_eq!(dec["counts"]["relative_humidity_pct"]["valid"], 1);
        assert_eq!(jan["counts"]["relative_humidity_pct"]["missing_values"], 1);
        assert_eq!(jan["dry_bulb_mean_of_available_c"], 6.);
        assert_eq!(dec["dry_bulb_mean_of_available_c"], 4.);
        assert_eq!(jan["counts"]["rain_mm"]["missing_values"], 1);
        assert_eq!(jan["counts"]["global_radiation_kj_m2"]["invalid_values"], 1);
        assert_eq!(dec["lowest_available_hourly_min_c"], -1.8);
        assert!(
            dec["rain_total_complete_mm"].is_null() && dec["station_minus_municipal_mm"].is_null()
        );
        let night = r["nights"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["start_utc"] == "2013-12-31 21:00:00")
            .unwrap();
        assert_eq!(night["valid_hours"], 2);
        assert!(night["minimum_c_complete"].is_null());
        Ok(())
    }

    #[test]
    fn complete_month_and_night_preserve_extrema_and_totals() -> Result<()> {
        let first = midnight(NaiveDate::from_ymd_opt(2013, 6, 1).unwrap());
        let mut hours = Hourly::new();
        for h in 0..=720 {
            let x = if h == 24 { -2. } else { 8. };
            hours.insert(
                first + Duration::hours(h),
                [
                    Sample::Value(x),
                    Sample::Value(0.5),
                    Sample::Value(0.),
                    Sample::Value(80.),
                    Sample::Value(9.),
                ],
            );
        }
        let end = first + Duration::days(30);
        let m = month(&hours, first, end, 359.)?;
        assert_eq!(m["rain_total_complete_mm"], 360.);
        assert_eq!(m["minimum_c_complete"], -2.);
        assert_eq!(m["paired_air_vpd_pa"]["counts"]["valid"], 720);
        let expected = ecosim::weather::Air {
            dry_bulb_k: 282.15,
            relative_humidity: 0.8,
        }
        .pressures()?
        .deficit_pa;
        assert!(
            (m["paired_air_vpd_pa"]["mean_complete"].as_f64().unwrap() - expected).abs() < 1e-10
        );
        assert_eq!(m["station_minus_municipal_mm"], 1.);
        assert_eq!(nights(&hours, first, end)[0]["minimum_c_complete"], -2.);
        Ok(())
    }

    #[test]
    fn rejects_wrong_station_year_duplicate_headers_and_hours() {
        let row = "2013-06-01;00:00;0;1;0;90;2;\n";
        let good = String::from_utf8(station(row)).unwrap();
        let e: Value = serde_json::from_slice(EVIDENCE).unwrap();
        for bad in [
            good.replace("A843", "A000"),
            good.replace("2013-06", "2012-06"),
            good.replace("HORA (UTC)", "HORA LOCAL"),
            good.replace("RADIACAO GLOBAL", "UNKNOWN"),
            good.replace("HORA (UTC)", "HORA (UTC);HORA (UTC)"),
            format!("{good}{row}"),
        ] {
            assert!(read_year(bad.as_bytes(), 2013, &mut Hourly::new(), &e).is_err());
        }
    }
}
