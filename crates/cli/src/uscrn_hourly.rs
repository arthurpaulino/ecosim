//! Hour-ending USCRN station forcing, separate from plant trait assumptions.
use chrono::{NaiveDate, NaiveDateTime};
mod import;
use ecosim::{
    checksum,
    weather::{AirObservation, ForcingSource},
};
pub(super) use import::import;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) const SOURCE: &str = "https://www.ncei.noaa.gov/pub/data/uscrn/products/hourly02/2023/CRNH0203-2023-NC_Durham_11_W.txt";
pub(crate) const DATA: &[u8] =
    include_bytes!("../../../data/observations/durham-june-2023-hourly.csv");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    wban: String,
    utc_date: String,
    utc_hour_end: String,
    longitude_deg: f64,
    latitude_deg: f64,
    dry_bulb_c: f64,
    rain_mm: f64,
    solar_w_m2: f64,
    solar_flag: u8,
    rh_pct: f64,
    rh_flag: u8,
}

#[derive(Clone)]
pub(crate) struct Hour {
    pub end_utc_s: i64,
    pub rain_mm: f64,
    pub air: Option<AirObservation>,
    pub solar_w_m2: Option<f64>,
}

fn projected_hours(
    bytes: &[u8],
    wban: &str,
    start: i64,
    end: i64,
) -> Result<(ecosim::solar::Site, Vec<Hour>)> {
    let mut location: Option<ecosim::solar::Site> = None;
    let mut expected = start + 3600;
    let mut hours = Vec::new();
    for record in csv::Reader::from_reader(bytes).deserialize::<Row>() {
        let row = record?;
        let time = NaiveDateTime::parse_from_str(
            &format!("{} {}", row.utc_date, row.utc_hour_end),
            "%Y%m%d %H%M",
        )?;
        let site = ecosim::solar::Site {
            latitude_deg: row.latitude_deg,
            longitude_deg: row.longitude_deg,
        };
        if row.wban != wban || time.and_utc().timestamp() != expected || expected > end {
            return Err(format!(
                "expected WBAN {wban} hour ending at UTC second {expected}, got {} {} {}",
                row.wban, row.utc_date, row.utc_hour_end
            )
            .into());
        }
        if !(-90.0..=90.0).contains(&site.latitude_deg)
            || !(-180.0..=180.0).contains(&site.longitude_deg)
            || location.is_some_and(|s| {
                s.latitude_deg != site.latitude_deg || s.longitude_deg != site.longitude_deg
            })
        {
            return Err("invalid or changing station location in selected window".into());
        }
        location = Some(site);
        expected += 3600;
        if !row.rain_mm.is_finite() || row.rain_mm < 0. {
            return Err(format!(
                "WBAN {wban} {} {}: missing or invalid hourly rain",
                row.utc_date, row.utc_hour_end
            )
            .into());
        }
        let dry_bulb_k = (row.dry_bulb_c != -9999.).then_some(row.dry_bulb_c + 273.15);
        let relative_humidity =
            (row.rh_flag == 0 && row.rh_pct != -9999.).then_some(row.rh_pct / 100.);
        let air = (dry_bulb_k.is_some() || relative_humidity.is_some()).then_some(AirObservation {
            dry_bulb_k,
            relative_humidity,
        });
        if let Some(observation) = air {
            observation.validate()?;
        }
        let solar_w_m2 =
            (row.solar_flag == 0 && row.solar_w_m2 != -99999.).then_some(row.solar_w_m2);
        if solar_w_m2.is_some_and(|x| !x.is_finite() || x < 0.) {
            return Err("invalid unflagged global solar irradiance".into());
        }
        hours.push(Hour {
            end_utc_s: time.and_utc().timestamp(),
            rain_mm: row.rain_mm,
            air,
            solar_w_m2,
        });
    }
    if expected != end + 3600 {
        return Err(format!(
            "incomplete hourly rain for WBAN {wban}, next expected end {expected}"
        )
        .into());
    }
    Ok((location.ok_or("no selected station hours")?, hours))
}

pub(crate) fn hours(bytes: &[u8]) -> Result<Vec<Hour>> {
    let start = NaiveDate::from_ymd_opt(2023, 6, 1)
        .unwrap()
        .and_hms_opt(5, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let (site, hours) = projected_hours(bytes, "03758", start, start + 720 * 3600)?;
    if site.latitude_deg != 35.97 || site.longitude_deg != -79.09 {
        return Err("unexpected Durham station coordinates".into());
    }
    Ok(hours)
}

const WIND_AND_LIGHT: [&str; 4] = [
    "direct_normal_ppfd",
    "diffuse_horizontal_ppfd",
    "wind_east_m_s",
    "wind_north_m_s",
];

fn station_source(station: String, url: &str, projection: &[u8]) -> ForcingSource {
    ForcingSource {
        provider:"NOAA NCEI USCRN hourly02".into(),station,station_import:None,
        source_url:url.into(),projection_sha256:checksum(projection),
        interval_support:"Preceding UTC hour. Rain is a total; temperature, relative humidity and broadband irradiance are means.".into(),
        measured_variables:["rain_m","air.dry_bulb_k","air.relative_humidity","global_shortwave_w_m2"].map(String::from).to_vec(),
        assumed_variables:WIND_AND_LIGHT.map(String::from).to_vec(),
    }
}

fn source() -> ForcingSource {
    station_source("Durham 11 W, WBAN 03758".into(), SOURCE, DATA)
}

fn hour_interval(template: &Value, hour: &Hour) -> Value {
    let mut f = template.clone();
    let fields = f.as_object_mut().expect("validated forcing interval");
    fields.remove("air");
    fields.remove("global_shortwave_w_m2");
    fields.remove("station_hour");
    f["start"] = json!(hour.end_utc_s - 3600);
    f["end"] = json!(hour.end_utc_s);
    f["rain_m"] = json!(hour.rain_mm / 1000.);
    if let Some(air) = hour.air {
        f["air"] = json!(air);
    }
    if let Some(w) = hour.solar_w_m2 {
        f["global_shortwave_w_m2"] = json!(w);
    }
    f
}

fn scenario(hours: &[Hour]) -> Result<Vec<u8>> {
    let mut doc: Value = serde_json::from_slice(crate::seasonal::DEMO)?;
    doc.as_object_mut().unwrap().remove("photoperiod");
    let env = &mut doc["environment"];
    env["site"] = json!({"latitude_deg":35.97,"longitude_deg":-79.09});
    env["forcing_source"] = serde_json::to_value(source())?;
    let template = &env["forcing"][0];
    env["forcing"] = Value::Array(
        hours
            .iter()
            .map(|hour| hour_interval(template, hour))
            .collect(),
    );
    let mut bytes = serde_json::to_vec(&doc)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn print(export: bool) -> Result<()> {
    let records = hours(DATA)?;
    let bytes = scenario(&records)?;
    let mut run = ecosim::living::Run::from_json(&bytes)?;
    if export {
        std::io::stdout().lock().write_all(&bytes)?;
        return Ok(());
    }
    let end = run.garden().end_exclusive();
    let manifest = run.manifest_hash()?;
    let state = run.seek(end)?;
    let mut deficit = Vec::new();
    let mut solar_j_m2 = 0.;
    let mut solar_hours = 0;
    for hour in &records {
        if let Some(air) = hour.air.and_then(AirObservation::paired) {
            deficit.push(air.pressures()?.deficit_pa);
        }
        if let Some(w) = hour.solar_w_m2 {
            solar_hours += 1;
            solar_j_m2 += w * 3600.;
        }
    }
    println!(
        "{}",
        crate::report_json(&json!({
            "protocol":"durham-hourly-garden","status":"mixed-forcing engine demonstration with synthetic plants and soil",
            "forcing_source":source(),"source_dictionary":"https://www.ncei.noaa.gov/pub/data/uscrn/products/hourly02/README.txt",
            "hours":records.len(),"paired_air_hours":deficit.len(),"mean_available_air_vpd_pa":(!deficit.is_empty()).then(||deficit.iter().sum::<f64>()/deficit.len() as f64),
            "solar_hours":solar_hours,"available_broadband_solar_j_m2":solar_j_m2,
            "rain_mm":records.iter().map(|h|h.rain_mm).sum::<f64>(),
            "scenario_sha256":checksum(&bytes),"manifest_sha256":manifest,"state_sha256":state.hash()?,"budget":state.budget,
            "template_sha256":checksum(crate::seasonal::DEMO),"importer_sha256":checksum(include_bytes!("uscrn_hourly.rs"))
        }))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hour_end_units_coverage_and_projection_survive_scenario_export() -> Result<()> {
        let records = hours(DATA)?;
        let input = scenario(&records)?;
        let r = ecosim::living::Run::from_json(&input)?;
        let g = r.garden();
        assert_eq!(
            g.forcing_source().unwrap().projection_sha256,
            checksum(DATA)
        );
        for i in [0, 37, 719] {
            let t = ecosim::Tick(records[i].end_utc_s - 3600);
            let frame = g.frame(t)?;
            assert_eq!(
                frame.air.unwrap().dry_bulb_k,
                records[i].air.unwrap().dry_bulb_k
            );
            assert!((frame.rain_rate_m_s * 3600000. - records[i].rain_mm).abs() < 1e-12);
            assert_eq!(frame.global_shortwave_w_m2, records[i].solar_w_m2);
        }
        assert_eq!(
            g.boundary_frame(g.end_exclusive())?.global_shortwave_w_m2,
            records[719].solar_w_m2
        );
        assert!(
            r.component_hashes()
                .contains_key(ecosim::weather::AIR_MODEL)
        );
        Ok(())
    }
    #[test]
    fn missing_or_mistimed_rain_never_becomes_a_dry_hour() -> Result<()> {
        let input = std::str::from_utf8(DATA)?;
        let mut lines = input.lines();
        let header = lines.next().unwrap();
        let first = lines.next().unwrap();
        for (column, invalid) in [(0, "00000"), (2, "0500"), (6, "-9999.0")] {
            let mut fields: Vec<_> = first.split(',').collect();
            fields[column] = invalid;
            let doc = format!(
                "{header}\n{}\n{}",
                fields.join(","),
                lines.clone().collect::<Vec<_>>().join("\n")
            );
            assert!(hours(doc.as_bytes()).is_err());
        }
        let mut fields: Vec<_> = first.split(',').collect();
        fields[8] = "3";
        fields[10] = "3";
        let doc = format!(
            "{header}\n{}\n{}",
            fields.join(","),
            lines.collect::<Vec<_>>().join("\n")
        );
        let parsed = hours(doc.as_bytes())?;
        assert!(parsed[0].solar_w_m2.is_none());
        let air = parsed[0].air.unwrap();
        assert!(air.dry_bulb_k.is_some() && air.relative_humidity.is_none());
        Ok(())
    }
}
