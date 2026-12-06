//! Import provider-format station rows over an existing plot's forcing horizon.
use super::*;
use ecosim::{living::Run, weather::StationImport};

// NOAA hourly02 format 03, one-based field numbers in the provider dictionary.
const COLUMNS: [usize; 11] = [1, 2, 3, 7, 8, 10, 13, 14, 15, 27, 28];
const HEADER: &str = "wban,utc_date,utc_hour_end,longitude_deg,latitude_deg,dry_bulb_c,rain_mm,solar_w_m2,solar_flag,rh_pct,rh_flag\n";

fn projection(raw: &[u8], wban: &str, start: i64, end: i64) -> Result<Vec<u8>> {
    if wban.len() != 5 || !wban.bytes().all(|c| c.is_ascii_digit()) {
        return Err("expected a five-digit WBAN station identifier".into());
    }
    let mut csv = HEADER.to_owned();
    for (index, line) in std::str::from_utf8(raw)?.lines().enumerate() {
        let fields: Vec<_> = line.split_ascii_whitespace().take(39).collect();
        let row = index + 1;
        if fields.len() != 38 || fields[0] != wban {
            return Err(format!("row {row}: expected 38 hourly02 fields from WBAN {wban}").into());
        }
        let (date, clock) = (fields[1], fields[2]);
        if date.len() != 8 || clock.len() != 4 || !clock.ends_with("00") {
            return Err(format!("row {row}: expected an hour-ending UTC date and HH00").into());
        }
        let at = NaiveDateTime::parse_from_str(&format!("{date} {clock}"), "%Y%m%d %H%M")?
            .and_utc()
            .timestamp();
        if at > start && at <= end {
            for (i, column) in COLUMNS.iter().enumerate() {
                if i > 0 {
                    csv.push(',');
                }
                csv.push_str(fields[column - 1]);
            }
            csv.push('\n');
        }
    }
    Ok(csv.into_bytes())
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub(crate) fn import(
    input: &[u8],
    wban: &str,
    raw: &[u8],
    url: &str,
    align_step: bool,
) -> Result<Vec<u8>> {
    let base = Run::from_json(input)?;
    let garden = base.garden();
    let (start, end) = (garden.start().0, garden.end_exclusive().0);
    let station_start = start.div_euclid(3600) * 3600;
    let station_end = (end - 1).div_euclid(3600) * 3600 + 3600;
    let selected = projection(raw, wban, station_start, station_end)?;
    let (site, hours) = projected_hours(&selected, wban, station_start, station_end)?;
    let requested = base.step_seconds();
    let mut doc: Value = serde_json::from_slice(input)?;
    let light_clock = doc["light_sample_seconds"].as_i64();
    let aligned = hours
        .iter()
        .filter(|hour| hour.end_utc_s < end)
        .fold(requested, |step, hour| gcd(step, hour.end_utc_s - start));
    let step = if light_clock.is_some() && !align_step {
        requested
    } else {
        aligned
    };
    if step != requested {
        if step < 2 || (end - start) / step > 100_000 {
            return Err(format!("aligning the {requested} s step to station hours would exceed the living solver limits ({step} s over {} s)", end-start).into());
        }
        if !align_step {
            return Err(format!("station hour crosses the {requested} s integration grid; --align-step permits a {step} s step").into());
        }
    }
    let env = &mut doc["environment"];
    let templates = env["forcing"]
        .as_array()
        .ok_or("expected validated forcing")?;
    let retained: Vec<_> = WIND_AND_LIGHT
        .into_iter()
        .chain(["total_horizontal_ppfd"])
        .filter(|key| templates.iter().any(|row| row.get(*key).is_some()))
        .collect();
    if let Some(old) = garden.forcing_source()
        && !retained
            .iter()
            .all(|key| old.assumed_variables.iter().any(|s| s == key))
    {
        return Err("the base source must identify retained wind and PPFD as assumed to combine them with this station".into());
    }
    let mut intervals = Vec::with_capacity(hours.len());
    let mut i = 0;
    let mut cursor = start;
    let mut divided_hour = false;
    for hour in hours {
        let stop = end.min(hour.end_utc_s);
        while cursor < stop {
            let template = &templates[i];
            let boundary = loop {
                let until = templates[i]["end"].as_i64().ok_or("forcing end")?;
                if until > stop {
                    break stop;
                }
                i += 1;
                if until == stop
                    || ppfd_timing(template) != ppfd_timing(&templates[i])
                    || retained
                        .iter()
                        .any(|key| template[*key].as_f64() != templates[i][*key].as_f64())
                {
                    break until;
                }
            };
            let mut row = hour_interval(template, &hour);
            if boundary - cursor < 3600 {
                let depth_m = hour.rain_mm / 1000.;
                row["station_hour"] = json!({"end":hour.end_utc_s, "rain_m":depth_m});
                row["rain_m"] = json!(depth_m * ((boundary - cursor) as f64 / 3600.));
                row["start"] = json!(cursor);
                row["end"] = json!(boundary);
                divided_hour = true;
            }
            intervals.push(row);
            cursor = boundary;
        }
    }
    let mut source = station_source(format!("WBAN {wban}"), url, &selected);
    source.assumed_variables = retained.into_iter().map(str::to_owned).collect();
    source.interval_support.push_str(" The selected station supplies weather for the plot. Rain delivery is uniform within each hour. Wind and PPFD retain the base scenario values.");
    if divided_hour {
        source.interval_support.push_str(" Partial intervals carry a duration-weighted share of the measured hourly depth and hold the station means for their original hour.");
    }
    if step != requested {
        source.interval_support.push_str(&format!(" Integration step refined from {requested} to {step} seconds to resolve station-hour boundaries."));
    }
    if light_clock.is_some() && requested != aligned && !align_step {
        source.interval_support.push_str(" Integration retains the original biological step and splits light samples at station boundaries.");
    }
    source.station_import = Some(StationImport {
        station_site: site,
        station_file_sha256: checksum(raw),
        base_scenario_sha256: base.input_hash().into(),
    });
    env["forcing_source"] = json!(source);
    env["forcing"] = Value::Array(intervals);
    doc["step_seconds"] = json!(step);
    if light_clock.is_some_and(|sample| sample > step) {
        doc["light_sample_seconds"] = json!(step);
    }
    let mut output = serde_json::to_vec(&doc)?;
    output.push(b'\n');
    Run::from_json(&output)?;
    Ok(output)
}

fn ppfd_timing(row: &Value) -> &str {
    row["ppfd_timing"].as_str().unwrap_or("geometric_daylight")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn import(input: &[u8], wban: &str, raw: &[u8], url: &str) -> Result<Vec<u8>> {
        super::import(input, wban, raw, url, false)
    }
    use ecosim::Tick;
    const PLOT: &[u8] = include_bytes!("../../../../data/layered.json");
    const RAW: &[u8] = include_bytes!("../../../../data/observations/durham-20240621-hourly02.txt");
    const URL: &str = "https://www.ncei.noaa.gov/pub/data/uscrn/products/hourly02/2024/CRNH0203-2024-NC_Durham_11_W.txt";
    const END: i64 = 1718974800;

    #[test]
    fn station_hour_preserves_a_change_in_light_timing_with_identical_readings() -> Result<()> {
        let mut base: Value = serde_json::from_slice(PLOT)?;
        let mut first = base["environment"]["forcing"][0].clone();
        let mut second = first.clone();
        first["end"] = json!(END - 1800);
        second["start"] = json!(END - 1800);
        second["ppfd_timing"] = json!("held_horizontal");
        base["environment"]["forcing"] = json!([first, second]);
        let bytes = import(&serde_json::to_vec(&base)?, "03758", RAW, URL)?;
        let run = Run::from_json(&bytes)?;
        let g = run.garden();
        assert_eq!(
            g.weather_at_boundary(Tick(END - 1801))?.ppfd_timing.label(),
            "geometric_daylight"
        );
        assert_eq!(
            g.weather_at_boundary(Tick(END - 1800))?.ppfd_timing.label(),
            "held_horizontal"
        );
        Ok(())
    }

    #[test]
    fn provider_hour_retains_site_events_and_can_be_reproduced_from_inputs() -> Result<()> {
        let bytes = import(PLOT, "03758", RAW, URL)?;
        assert_eq!(bytes, import(PLOT, "03758", RAW, URL)?);
        let mut run = Run::from_json(&bytes)?;
        let g = run.garden();
        let f = g.weather_at_boundary(Tick(END))?;
        assert_eq!((f.start.0, f.end.0), (END - 3600, END));
        assert_eq!(f.global_shortwave_w_m2, Some(343.));
        assert_eq!(f.air.unwrap().dry_bulb_k, Some(23.5 + 273.15));
        assert_eq!(f.air.unwrap().relative_humidity, Some(0.75));
        let source = g.forcing_source().unwrap();
        let expected = format!("{HEADER}03758,20240621,1300,-79.09,35.97,23.5,0.0,343,0,75,0\n");
        assert_eq!(source.projection_sha256, checksum(expected.as_bytes()));
        let provenance = source.station_import.as_ref().unwrap();
        assert_eq!(provenance.station_file_sha256, checksum(RAW));
        assert_eq!(provenance.base_scenario_sha256, checksum(PLOT));
        assert_eq!(provenance.station_site.latitude_deg, 35.97);
        assert_eq!(g.site().latitude_deg, 52.);
        let mut result: Value = serde_json::from_slice(&bytes)?;
        let mut original: Value = serde_json::from_slice(PLOT)?;
        for doc in [&mut result, &mut original] {
            let env = doc["environment"].as_object_mut().unwrap();
            env.remove("forcing");
            env.remove("forcing_source");
        }
        assert_eq!(result, original);
        assert_eq!(run.seek(Tick(END))?.budget.irrigation_m3, 0.04);
        Ok(())
    }

    #[test]
    fn weather_changes_and_missing_values_keep_their_time_support() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        let mut first = doc["environment"]["forcing"][0].clone();
        first["air"] = json!({"dry_bulb_k":280.,"relative_humidity":0.5});
        first["global_shortwave_w_m2"] = json!(123.);
        let mut second = first.clone();
        second["start"] = json!(END);
        second["end"] = json!(END + 3600);
        second["wind_north_m_s"] = json!(2.);
        doc["environment"]["forcing"] = json!([first, second]);
        let raw = std::str::from_utf8(RAW)?;
        let mut rows: Vec<_> = raw
            .lines()
            .map(|l| l.split_ascii_whitespace().collect::<Vec<_>>())
            .collect();
        // Deliberately flag the second hour and mark its rainfall missing in a separate check.
        rows[2][14] = "3";
        rows[2][27] = "3";
        let encode = |rows: &[Vec<&str>]| {
            rows.iter()
                .map(|f| f.join(" "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let input = serde_json::to_vec(&doc)?;
        let bytes = import(&input, "03758", encode(&rows).as_bytes(), URL)?;
        let run = Run::from_json(&bytes)?;
        let f = run.garden().weather_at_boundary(Tick(END))?;
        assert_eq!(f.air.unwrap().dry_bulb_k, Some(25.5 + 273.15));
        assert!(f.air.unwrap().relative_humidity.is_none() && f.global_shortwave_w_m2.is_none());
        assert_eq!(f.wind_north_m_s, 2.);
        assert_eq!(
            run.garden()
                .weather_at_boundary(Tick(END - 1))?
                .global_shortwave_w_m2,
            Some(343.)
        );
        rows[2][12] = "-9999.0";
        assert!(import(&input, "03758", encode(&rows).as_bytes(), URL).is_err());
        assert!(import(&input, "03758", encode(&rows[..2]).as_bytes(), URL).is_err());
        rows[2][12] = "0.0";
        rows[2][7] = "35.99";
        assert!(import(&input, "03758", encode(&rows).as_bytes(), URL).is_err());
        rows[2] = rows[1].clone();
        assert!(import(&input, "03758", encode(&rows).as_bytes(), URL).is_err());
        assert!(import(PLOT, "53877", RAW, URL).is_err());
        Ok(())
    }

    #[test]
    fn durham_retains_humidity_when_only_the_hourly_temperature_is_missing() -> Result<()> {
        let raw = include_bytes!("../../../../data/observations/durham-20240928-hourly02.txt");
        let start = 1727524800; // 28 September 2024, 12:00 UTC.
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        doc["events"] = json!([]);
        doc["environment"]["forcing"][0]["start"] = json!(start);
        doc["environment"]["forcing"][0]["end"] = json!(start + 10800);
        let bytes = import(&serde_json::to_vec(&doc)?, "03758", raw, URL)?;
        let run = Run::from_json(&bytes)?;
        let garden = run.garden();
        let gap = garden.weather_at_boundary(Tick(start + 3600))?;
        assert_eq!(gap.air.unwrap().relative_humidity, Some(0.91));
        assert_eq!(gap.air.unwrap().dry_bulb_k, None);
        assert_eq!(gap.global_shortwave_w_m2, Some(316.));
        assert!(gap.vapour_pressure()?.is_none());
        let coverage = garden.weather_coverage();
        assert_eq!(coverage["air.relative_humidity"].available_seconds, 10800);
        assert_eq!(coverage["air.dry_bulb_k"].available_seconds, 7200);
        assert_eq!(
            coverage["air_vpd_pa"].longest_gap_utc,
            Some([Tick(start + 3600), Tick(start + 7200)])
        );
        assert!(
            garden
                .weather_at_boundary(Tick(start + 7200))?
                .vapour_pressure()?
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn retained_inputs_keep_their_timing_and_declared_origin() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        let mut a = doc["environment"]["forcing"][0].clone();
        let mut b = a.clone();
        a["end"] = json!(END - 1800);
        b["start"] = a["end"].clone();
        doc["environment"]["forcing"] = json!([a, b]);
        let input = |doc: &Value| import(&serde_json::to_vec(doc)?, "03758", RAW, URL);
        let whole: Value = serde_json::from_slice(&input(&doc)?)?;
        assert_eq!(whole["environment"]["forcing"].as_array().unwrap().len(), 1);
        doc["environment"]["forcing"][1]["direct_normal_ppfd"] = json!(500);
        let split = Run::from_json(&input(&doc)?)?;
        let g = split.garden();
        assert_eq!(
            g.weather_at_boundary(Tick(END - 1801))?.direct_normal_ppfd,
            Some(700.)
        );
        assert_eq!(
            g.weather_at_boundary(Tick(END - 1800))?.direct_normal_ppfd,
            Some(500.)
        );
        doc["environment"]["forcing"][1]["direct_normal_ppfd"] = json!(700);
        let mut source = super::super::source();
        source.assumed_variables.retain(|s| s != "wind_north_m_s");
        source.measured_variables.push("wind_north_m_s".into());
        doc["environment"]["forcing_source"] = json!(source);
        assert!(input(&doc).is_err());
        Ok(())
    }

    #[test]
    fn alaskan_local_day_closes_the_published_daily_rain_budget() -> Result<()> {
        let raw = include_bytes!("../../../../data/observations/fairbanks-20240621-hourly02.txt");
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        // 21 June 2024 in Alaska standard time. Only site and forcing coverage change.
        let start = NaiveDate::from_ymd_opt(2024, 6, 21)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let end = start + 86400;
        doc["environment"]["site"] = json!({"latitude_deg":64.97,"longitude_deg":-147.51});
        doc["environment"]["forcing"][0]["start"] = json!(start);
        doc["environment"]["forcing"][0]["end"] = json!(end);
        let bytes = import(
            &serde_json::to_vec(&doc)?,
            "26494",
            raw,
            "https://www.ncei.noaa.gov/pub/data/uscrn/products/hourly02/2024/CRNH0203-2024-AK_Fairbanks_11_NE.txt",
        )?;
        let mut run = Run::from_json(&bytes)?;
        // The 4.1 mm observation ends at 22:00 UTC, and therefore supplies 21:00–22:00.
        let storm = run.garden().weather_at_boundary(Tick(start + 12 * 3600))?;
        assert_eq!(storm.rain_m.0, 4.1 / 1000.);
        let state = run.seek(Tick(end))?;
        // daily01 P_DAILY_CALC is 7.4 mm. The synthetic layered plot is two square metres.
        assert!((state.budget.rain_m3 - 2. * 0.0074).abs() < 1e-12);
        assert_eq!(state.budget.irrigation_m3, 0.04);
        assert!(state.budget.water_residual_m3.abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn fairbanks_split_storm_preserves_observed_depth_and_intervention_time() -> Result<()> {
        let raw = include_bytes!("../../../../data/observations/fairbanks-20240621-hourly02.txt");
        let url = "https://www.ncei.noaa.gov/pub/data/uscrn/products/hourly02/2024/CRNH0203-2024-AK_Fairbanks_11_NE.txt";
        let start = 1719002700; // 21 June 2024 at 20:45 UTC.
        let change = start + 1800;
        let end = start + 7200;
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        doc["step_seconds"] = json!(1800);
        doc["environment"]["site"] = json!({"latitude_deg":64.97,"longitude_deg":-147.51});
        doc["events"][0]["at"] = json!(change);
        let mut before = doc["environment"]["forcing"][0].clone();
        before["start"] = json!(start);
        before["end"] = json!(change);
        let mut after = before.clone();
        after["start"] = json!(change);
        after["end"] = json!(end);
        after["wind_north_m_s"] = json!(2.);
        doc["environment"]["forcing"] = json!([before, after]);
        let input = serde_json::to_vec(&doc)?;
        assert!(
            import(&input, "26494", raw, url)
                .unwrap_err()
                .to_string()
                .contains("--align-step")
        );
        let bytes = super::import(&input, "26494", raw, url, true)?;
        let mut run = Run::from_json(&bytes)?;
        assert_eq!(run.step_seconds(), 900);
        for (at, minutes, north, mm) in [(start + 900, 15, -0.5, 1.025), (change, 45, 2., 3.075)] {
            let f = run.garden().weather_at_boundary(Tick(at))?;
            assert_eq!(f.end.0 - f.start.0, minutes * 60);
            let hour = f.station_hour.unwrap();
            assert_eq!(hour.end.0, start + 4500);
            assert_eq!(hour.rain_m.0, 4.1 / 1000.);
            assert!((f.rain_m.0 * 1000. - mm).abs() < 1e-12);
            assert_eq!(f.global_shortwave_w_m2, Some(53.));
            assert_eq!(f.wind_north_m_s, north);
        }
        let state = run.seek(Tick(end))?;
        assert!((state.budget.rain_m3 - 0.0082).abs() < 1e-12);
        assert_eq!(state.budget.irrigation_m3, 0.04);
        assert!(state.budget.water_residual_m3.abs() < 1e-12);
        doc["step_seconds"] = json!(900);
        let mut explicit = Run::from_json(&import(&serde_json::to_vec(&doc)?, "26494", raw, url)?)?;
        assert_eq!(state.hash()?, explicit.seek(Tick(end))?.hash()?);
        doc["step_seconds"] = json!(1800);
        doc["light_sample_seconds"] = json!(1800);
        let optical_input = serde_json::to_vec(&doc)?;
        let mut multirate = Run::from_json(&import(&optical_input, "26494", raw, url)?)?;
        assert_eq!(multirate.step_seconds(), 1800);
        let wet = multirate.seek(Tick(change))?;
        assert!((wet.budget.rain_m3 - 2. * 0.001025).abs() < 1e-12);
        assert_eq!(wet.budget.irrigation_m3, 0.04);
        assert!((multirate.seek(Tick(end))?.budget.rain_m3 - state.budget.rain_m3).abs() < 1e-12);
        let aligned = Run::from_json(&super::import(&optical_input, "26494", raw, url, true)?)?;
        assert_eq!(
            (aligned.step_seconds(), aligned.light_sample_seconds()),
            (900, 900)
        );
        let derived: Value = serde_json::from_slice(&bytes)?;
        for (field, value) in [
            ("rain_m", json!(0.0041)),
            ("station_hour", json!({"end":start,"rain_m":0.0041})),
        ] {
            let mut invalid = derived.clone();
            invalid["environment"]["forcing"][1][field] = value;
            assert!(Run::from_json(&serde_json::to_vec(&invalid)?).is_err());
        }
        Ok(())
    }

    #[test]
    fn hourly_import_preserves_the_horizontal_sensor_basis_and_its_provenance() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(PLOT)?;
        let f = doc["environment"]["forcing"][0].as_object_mut().unwrap();
        f.remove("direct_normal_ppfd");
        f.insert("total_horizontal_ppfd".into(), json!(600.));
        let combined = import(&serde_json::to_vec(&doc)?, "03758", RAW, URL)?;
        let mut combined: Value = serde_json::from_slice(&combined)?;
        let source = &mut combined["environment"]["forcing_source"];
        assert!(
            source["assumed_variables"]
                .as_array()
                .unwrap()
                .contains(&json!("total_horizontal_ppfd"))
        );
        assert!(
            !source["assumed_variables"]
                .as_array()
                .unwrap()
                .contains(&json!("direct_normal_ppfd"))
        );
        source["assumed_variables"]
            .as_array_mut()
            .unwrap()
            .retain(|k| k != "total_horizontal_ppfd");
        source["measured_variables"]
            .as_array_mut()
            .unwrap()
            .push(json!("total_horizontal_ppfd"));
        assert!(import(&serde_json::to_vec(&combined)?, "03758", RAW, URL).is_err());
        let mut second = doc["environment"]["forcing"][0].clone();
        doc["environment"]["forcing"][0]["end"] = json!(END - 1800);
        second["start"] = json!(END - 1800);
        second["total_horizontal_ppfd"] = json!(500.);
        doc["environment"]["forcing"]
            .as_array_mut()
            .unwrap()
            .push(second);
        let split = Run::from_json(&import(&serde_json::to_vec(&doc)?, "03758", RAW, URL)?)?;
        assert_eq!(
            split
                .garden()
                .weather_at_boundary(Tick(END - 1))?
                .total_horizontal_ppfd,
            Some(500.)
        );
        Ok(())
    }

    #[test]
    fn synthetic_leap_year_import_crosses_midnight_and_the_old_byte_limit() -> Result<()> {
        use std::fmt::Write;
        let mut raw = String::new();
        let mut doc: Value = serde_json::from_slice(crate::seasonal::DEMO)?;
        let interval = &doc["environment"]["forcing"][0];
        let start = interval["start"].as_i64().unwrap();
        let end = interval["end"].as_i64().unwrap();
        for second in (start + 3600..=end).step_by(3600) {
            let hour = chrono::DateTime::from_timestamp(second, 0)
                .unwrap()
                .format("%Y%m%d %H%M");
            writeln!(
                raw,
                "00001 {hour} {hour} 2.6 0.0 0.0 15 15 15 15 0 100 0 100 0 100 0 C 15 0 15 0 15 0 75 0 0 0 0 0 0 0 0 0 0 0"
            )?;
        }
        doc["environment"]["site"] = json!({"latitude_deg":0.,"longitude_deg":0.});
        let bytes = import(
            &serde_json::to_vec(&doc)?,
            "00001",
            raw.as_bytes(),
            "synthetic:test",
        )?;
        assert!(bytes.len() > 1024 * 1024);
        let mut run = Run::from_json(&bytes)?;
        let last = run.garden().weather_at_boundary(Tick(end))?;
        assert_eq!((last.start.0, last.end.0), (end - 3600, end));
        let doc: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            doc["environment"]["forcing"].as_array().unwrap().len(),
            8784
        );
        let closing = run.seek(Tick(end))?.hash()?;
        let path =
            std::env::temp_dir().join(format!("ecosim-hourly-year-{}.json", std::process::id()));
        run.save(&path)?;
        let restored = Run::load(&path);
        std::fs::remove_file(&path)?;
        let restored = restored?;
        assert_eq!(closing, restored.state().hash()?);
        assert_eq!(run.manifest_hash()?, restored.manifest_hash()?);
        Ok(())
    }
}
