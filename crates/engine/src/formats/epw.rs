//! Weather & climate importers: EnergyPlus Weather (`.epw`), monthly CSV, and EcoSim Forcing JSON.
use super::{ImportedWeather, MonthlyClimateRow};
use crate::solar::Site;
use crate::{Error, Result, Tick, checksum};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{Value, json};

/// Standard broadband shortwave (W/m²) to Photosynthetically Active Radiation PPFD (µmol m⁻² s⁻¹)
/// conversion factor (`0.45 * 4.57 ≈ 2.05`, Britton & Dodd 1976 / Papaioannou et al. 1993).
const SHORTWAVE_W_M2_TO_PPFD_UMOL_M2_S: f64 = 2.05;

/// Parse an EnergyPlus Weather (`.epw`) file into both 12-month climate summaries
/// and hourly EcoSim `environment.forcing` JSON intervals.
pub fn import_epw(bytes: &[u8], label: &str) -> Result<ImportedWeather> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("EPW weather file is not valid UTF-8"))?
        .trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    let loc_line = lines.next().ok_or(Error::Invalid("EPW file is empty"))?;
    let loc_cols: Vec<&str> = loc_line.split(',').map(str::trim).collect();
    if loc_cols.len() < 10 || !loc_cols[0].eq_ignore_ascii_case("LOCATION") {
        return Err(Error::Invalid("EPW missing LOCATION header on line 1"));
    }

    let city = loc_cols[1];
    let state = loc_cols[2];
    let country = loc_cols[3];
    let station_name = [city, state, country]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let lat: f64 = loc_cols[6]
        .parse()
        .map_err(|_| Error::Invalid("EPW invalid latitude in LOCATION header"))?;
    let lon: f64 = loc_cols[7]
        .parse()
        .map_err(|_| Error::Invalid("EPW invalid longitude in LOCATION header"))?;
    let tz_hours: f64 = loc_cols[8].parse().unwrap_or(0.0);
    let elev_m: Option<f64> = loc_cols[9].parse().ok();

    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(Error::Invalid(
            "EPW LOCATION latitude or longitude out of range",
        ));
    }

    // Skip remaining 7 standard EPW header lines (DESIGN CONDITIONS .. DATA PERIODS).
    let mut data_lines = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.split(',').next().unwrap_or("").trim();
        if first.chars().all(|c| c.is_ascii_digit()) && !first.is_empty() {
            data_lines.push(trimmed);
        }
    }
    if data_lines.len() < 24 {
        return Err(Error::Invalid(
            "EPW contains fewer than 24 hourly weather rows",
        ));
    }

    // Monthly accumulators
    struct MonthAcc {
        count: usize,
        temp_sum: f64,
        rh_sum: f64,
        rain_m: f64,
        wind_sum: f64,
        day_count: usize,
        dir_ppfd_sum: f64,
        dif_ppfd_sum: f64,
    }
    let mut acc: [MonthAcc; 12] = std::array::from_fn(|_| MonthAcc {
        count: 0,
        temp_sum: 0.0,
        rh_sum: 0.0,
        rain_m: 0.0,
        wind_sum: 0.0,
        day_count: 0,
        dir_ppfd_sum: 0.0,
        dif_ppfd_sum: 0.0,
    });

    // Normalize timestamps onto representative non-leap year 2025 while preserving exact calendar
    // dates & NOAA solar geometry. Small gaps (<= 48 h) are filled to keep EcoSim forcing contiguous;
    // large multi-month jumps keep the longest contiguous forcing span while summarizing all months.
    let base_year = 2025i32;
    let site = Site {
        latitude_deg: lat,
        longitude_deg: lon,
    };
    let tz_offset_secs = (tz_hours * 3600.0).round() as i64;
    let mut best_span: Vec<Value> = Vec::new();
    let mut current_span: Vec<Value> = Vec::with_capacity(data_lines.len());
    let mut prev_end: Option<i64> = None;
    let mut prev_air_k: f64 = 293.15;
    let mut prev_rh: f64 = 0.70;
    let mut prev_we: f64 = 0.0;
    let mut prev_wn: f64 = 0.0;

    for row in &data_lines {
        let cols: Vec<&str> = row.split(',').map(str::trim).collect();
        if cols.len() < 22 {
            continue;
        }
        let month: u32 = cols[1].parse().unwrap_or(1).clamp(1, 12);
        let day: u32 = cols[2].parse().unwrap_or(1).clamp(1, 31);
        let hour_1_24: u32 = cols[3].parse().unwrap_or(1).clamp(1, 24);
        if month == 2 && day == 29 {
            continue; // skip leap day to guarantee a standard 365-day annual cycle
        }
        let Some(date) = NaiveDate::from_ymd_opt(base_year, month, day) else {
            continue;
        };
        let hour_start = hour_1_24 - 1;
        let dt_local = NaiveDateTime::new(date, NaiveTime::from_hms_opt(hour_start, 0, 0).unwrap());
        let start_utc = dt_local.and_utc().timestamp() - tz_offset_secs;
        let end_utc = start_utc + 3600;

        // Col 6: Dry-bulb temperature (°C, missing 99.9)
        let temp_c = parse_epw_field(cols[6], 99.0, -70.0, 65.0).unwrap_or(20.0);
        // Col 8: Relative humidity (%, missing 999)
        let rh_pct = parse_epw_field(cols[8], 999.0, 1.0, 100.0).unwrap_or(70.0);
        let rh = (rh_pct / 100.0).clamp(0.05, 0.99);

        // Col 13: GHI, Col 14: DNI, Col 15: DHI (Wh/m² over 1 h == W/m², missing 9999)
        let ghi = parse_epw_field(cols[13], 9990.0, 0.0, 1400.0).unwrap_or(0.0);
        let dni_raw = parse_epw_field(cols[14], 9990.0, 0.0, 1400.0);
        let dhi_raw = parse_epw_field(cols[15], 9990.0, 0.0, 1000.0);

        let (dni_w, dhi_w) = match (dni_raw, dhi_raw) {
            (Some(dn), Some(dh)) => (dn, dh),
            (_, dhi_opt) => {
                // Convert horizontal beam (GHI - DHI) to Direct Normal via solar elevation sin(alpha).
                let dif = dhi_opt.unwrap_or(if ghi > 0.0 { ghi * 0.25 } else { 0.0 });
                let horiz_beam = (ghi - dif).max(0.0);
                let sin_elev = site
                    .sun(Tick(start_utc + 1800))
                    .map(|s| s.up)
                    .unwrap_or(0.0);
                let dni = if sin_elev > 0.05 {
                    (horiz_beam / sin_elev.max(0.15)).min(1150.0)
                } else {
                    0.0
                };
                (dni, dif)
            }
        };
        let direct_ppfd = (dni_w * SHORTWAVE_W_M2_TO_PPFD_UMOL_M2_S).clamp(0.0, 2600.0);
        let diffuse_ppfd = (dhi_w * SHORTWAVE_W_M2_TO_PPFD_UMOL_M2_S).clamp(0.0, 1200.0);

        // Col 20: Wind Direction (deg from North), Col 21: Wind Speed (m/s)
        let wind_dir_deg = parse_epw_field(cols[20], 999.0, 0.0, 360.0).unwrap_or(90.0);
        let wind_speed = parse_epw_field(cols[21], 999.0, 0.0, 60.0).unwrap_or(2.0);
        let dir_rad = wind_dir_deg.to_radians();
        let wind_east = -wind_speed * dir_rad.sin();
        let wind_north = -wind_speed * dir_rad.cos();

        // Col 33: Liquid Precipitation Depth (mm, missing 999)
        let rain_mm = cols
            .get(33)
            .and_then(|s| parse_epw_field(s, 990.0, 0.0, 500.0))
            .unwrap_or(0.0);
        let rain_m = rain_mm / 1000.0;

        let m = &mut acc[(month - 1) as usize];
        m.count += 1;
        m.temp_sum += temp_c;
        m.rh_sum += rh;
        m.rain_m += rain_m;
        m.wind_sum += wind_speed;
        if ghi > 20.0 || direct_ppfd > 10.0 || diffuse_ppfd > 10.0 {
            m.day_count += 1;
            m.dir_ppfd_sum += direct_ppfd;
            m.dif_ppfd_sum += diffuse_ppfd;
        }

        if let Some(pe) = prev_end {
            let gap = start_utc - pe;
            if gap < 0 {
                // Out-of-order / repeated timestamp: start a fresh contiguous span.
                if current_span.len() > best_span.len() {
                    best_span = std::mem::take(&mut current_span);
                } else {
                    current_span.clear();
                }
            } else if gap > 0 && gap <= 48 * 3600 && gap % 3600 == 0 {
                // Fill short missing-hour gap smoothly while keeping calendar & solar timing exact.
                let mut fill_t = pe;
                while fill_t < start_utc {
                    current_span.push(json!({
                        "start": fill_t,
                        "end": fill_t + 3600,
                        "direct_normal_ppfd": 0.0,
                        "diffuse_horizontal_ppfd": 0.0,
                        "global_shortwave_w_m2": 0.0,
                        "rain_m": 0.0,
                        "wind_east_m_s": round3(prev_we),
                        "wind_north_m_s": round3(prev_wn),
                        "air": {
                            "dry_bulb_k": round2(prev_air_k),
                            "relative_humidity": round4(prev_rh),
                        }
                    }));
                    fill_t += 3600;
                }
            } else if gap > 48 * 3600 {
                // Multi-day/month jump: keep the longest contiguous span for forcing.
                if current_span.len() > best_span.len() {
                    best_span = std::mem::take(&mut current_span);
                } else {
                    current_span.clear();
                }
            }
        }
        prev_end = Some(end_utc);
        prev_air_k = temp_c + 273.15;
        prev_rh = rh;
        prev_we = wind_east;
        prev_wn = wind_north;

        current_span.push(json!({
            "start": start_utc,
            "end": end_utc,
            "direct_normal_ppfd": round2(direct_ppfd),
            "diffuse_horizontal_ppfd": round2(diffuse_ppfd),
            "global_shortwave_w_m2": round2(ghi),
            "rain_m": round6(rain_m),
            "wind_east_m_s": round3(wind_east),
            "wind_north_m_s": round3(wind_north),
            "air": {
                "dry_bulb_k": round2(temp_c + 273.15),
                "relative_humidity": round4(rh),
            }
        }));
    }
    let intervals = if current_span.len() >= best_span.len() {
        current_span
    } else {
        best_span
    };

    if intervals.is_empty() {
        return Err(Error::Invalid("EPW yielded zero valid hourly records"));
    }

    let mut months = Vec::with_capacity(12);
    for (idx, m) in acc.iter().enumerate() {
        let cnt = m.count.max(1) as f64;
        let day_cnt = m.day_count.max(1) as f64;
        months.push(MonthlyClimateRow {
            month: (idx + 1) as u8,
            temp_c: round2(if m.count > 0 { m.temp_sum / cnt } else { 20.0 }),
            relative_humidity: round4(if m.count > 0 {
                (m.rh_sum / cnt).clamp(0.05, 0.99)
            } else {
                0.70
            }),
            rain_m: round5(m.rain_m),
            direct_ppfd_umol_m2_s: round2(if m.day_count > 0 {
                m.dir_ppfd_sum / day_cnt
            } else {
                550.0
            }),
            diffuse_ppfd_umol_m2_s: round2(if m.day_count > 0 {
                m.dif_ppfd_sum / day_cnt
            } else {
                140.0
            }),
            wind_speed_m_s: round2(if m.count > 0 { m.wind_sum / cnt } else { 2.0 }),
        });
    }

    let annual_rain_mm: f64 = months.iter().map(|m| m.rain_m * 1000.0).sum();
    let mean_temp: f64 = months.iter().map(|m| m.temp_c).sum::<f64>() / 12.0;
    let display_station = if station_name.is_empty() {
        label.to_string()
    } else {
        station_name.clone()
    };

    Ok(ImportedWeather {
        format: "epw".to_string(),
        station_name: display_station.clone(),
        site: Some(Site {
            latitude_deg: lat,
            longitude_deg: lon,
        }),
        elevation_m: elev_m,
        timezone_offset_h: tz_hours,
        months,
        forcing_intervals: intervals.clone(),
        summary: format!(
            "Imported {} hourly EPW records · {} ({:.2}°, {:.2}°, mean {:.1}°C, {:.0} mm/yr)",
            intervals.len(),
            display_station,
            lat,
            lon,
            mean_temp,
            annual_rain_mm
        ),
        source_sha256: checksum(bytes),
    })
}

/// Parse monthly CSV (`month,temp_c,rh_pct,rain_mm[,direct_ppfd,diffuse_ppfd]`) or JSON weather.
pub fn import_csv_or_json_weather(bytes: &[u8], label: &str) -> Result<ImportedWeather> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("weather file is not valid UTF-8"))?
        .trim_start_matches('\u{feff}')
        .trim();
    if text.is_empty() {
        return Err(Error::Invalid("weather file is empty"));
    }
    let digest = checksum(bytes);

    if text.starts_with('{') || text.starts_with('[') {
        let val: Value = serde_json::from_str(text)?;
        if let Some(arr) = val.get("forcing").and_then(Value::as_array)
            && !arr.is_empty()
        {
            let months = summarize_forcing_intervals(arr);
            return Ok(ImportedWeather {
                format: "json_forcing".to_string(),
                station_name: label.to_string(),
                site: None,
                elevation_m: None,
                timezone_offset_h: 0.0,
                months,
                forcing_intervals: arr.clone(),
                summary: format!("Imported {} weather intervals from {label}", arr.len()),
                source_sha256: digest,
            });
        }
        if let Some(arr) = val.as_array()
            && arr.len() == 12
        {
            let mut months = Vec::with_capacity(12);
            for (idx, item) in arr.iter().enumerate() {
                let obj = item
                    .as_object()
                    .ok_or(Error::Invalid("JSON monthly row must be an object"))?;
                let temp_c = obj.get("temp_c").and_then(Value::as_f64).unwrap_or(20.0);
                let mut rh = obj
                    .get("rh")
                    .or_else(|| obj.get("relative_humidity"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.75);
                if rh > 1.0 {
                    rh /= 100.0;
                }
                let rain_m = obj
                    .get("rain_m")
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| {
                        obj.get("rain_mm").and_then(Value::as_f64).unwrap_or(100.0) / 1000.0
                    });
                let direct = obj
                    .get("direct_ppfd")
                    .and_then(Value::as_f64)
                    .unwrap_or(680.0);
                let diffuse = obj
                    .get("diffuse_ppfd")
                    .and_then(Value::as_f64)
                    .unwrap_or(135.0);
                months.push(MonthlyClimateRow {
                    month: (idx + 1) as u8,
                    temp_c,
                    relative_humidity: rh.clamp(0.05, 0.99),
                    rain_m: rain_m.max(0.0),
                    direct_ppfd_umol_m2_s: direct.max(0.0),
                    diffuse_ppfd_umol_m2_s: diffuse.max(0.0),
                    wind_speed_m_s: obj
                        .get("wind_speed_m_s")
                        .and_then(Value::as_f64)
                        .unwrap_or(2.0),
                });
            }
            return Ok(ImportedWeather {
                format: "json_monthly".to_string(),
                station_name: label.to_string(),
                site: None,
                elevation_m: None,
                timezone_offset_h: 0.0,
                months,
                forcing_intervals: Vec::new(),
                summary: format!("Imported 12-month climate JSON from {label}"),
                source_sha256: digest,
            });
        }
        return Err(Error::Invalid(
            "JSON weather file must contain a 12-month array or {\"forcing\": [...]}",
        ));
    }

    // Monthly CSV
    let mut months = Vec::new();
    for line in text.lines() {
        let c = line.trim();
        if c.is_empty() || c.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = c.split(',').map(str::trim).collect();
        if cols.len() < 4 {
            continue;
        }
        let Ok(temp_c) = cols[1].parse::<f64>() else {
            continue; // skip header
        };
        let Ok(mut rh) = cols[2].parse::<f64>() else {
            continue;
        };
        if rh > 1.0 {
            rh /= 100.0;
        }
        let Ok(rain_mm) = cols[3].parse::<f64>() else {
            continue;
        };
        let direct = cols
            .get(4)
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(680.0);
        let diffuse = cols
            .get(5)
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(135.0);
        months.push(MonthlyClimateRow {
            month: (months.len() + 1) as u8,
            temp_c,
            relative_humidity: rh.clamp(0.05, 0.99),
            rain_m: (rain_mm / 1000.0).max(0.0),
            direct_ppfd_umol_m2_s: direct.max(0.0),
            diffuse_ppfd_umol_m2_s: diffuse.max(0.0),
            wind_speed_m_s: 2.0,
        });
    }
    if months.len() != 12 {
        return Err(Error::Invalid(
            "CSV weather file requires 12 monthly rows (month,temp_c,rh_pct,rain_mm[,direct_ppfd,diffuse_ppfd])",
        ));
    }
    Ok(ImportedWeather {
        format: "csv_monthly".to_string(),
        station_name: label.to_string(),
        site: None,
        elevation_m: None,
        timezone_offset_h: 0.0,
        months,
        forcing_intervals: Vec::new(),
        summary: format!("Imported 12-month climate CSV from {label}"),
        source_sha256: digest,
    })
}

fn summarize_forcing_intervals(intervals: &[Value]) -> Vec<MonthlyClimateRow> {
    let mut temp_sum = [0.0; 12];
    let mut rh_sum = [0.0; 12];
    let mut rain_sum = [0.0; 12];
    let mut dir_sum = [0.0; 12];
    let mut dif_sum = [0.0; 12];
    let mut wind_sum = [0.0; 12];
    let mut day_cnt = [0usize; 12];
    let mut cnt = [0usize; 12];
    for (idx, it) in intervals.iter().enumerate() {
        let month_idx = it
            .get("start")
            .and_then(Value::as_i64)
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .map(|dt| (dt.format("%m").to_string().parse::<usize>().unwrap_or(1) - 1).min(11))
            .unwrap_or((idx * 12 / intervals.len().max(1)).min(11));
        cnt[month_idx] += 1;
        if let Some(air) = it.get("air") {
            if let Some(k) = air.get("dry_bulb_k").and_then(Value::as_f64) {
                temp_sum[month_idx] += k - 273.15;
            }
            if let Some(rh) = air.get("relative_humidity").and_then(Value::as_f64) {
                rh_sum[month_idx] += rh;
            }
        }
        rain_sum[month_idx] += it.get("rain_m").and_then(Value::as_f64).unwrap_or(0.0);
        let dir = it
            .get("direct_normal_ppfd")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let dif = it
            .get("diffuse_horizontal_ppfd")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if dir > 10.0 || dif > 10.0 {
            day_cnt[month_idx] += 1;
            dir_sum[month_idx] += dir;
            dif_sum[month_idx] += dif;
        }
        let we = it
            .get("wind_east_m_s")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let wn = it
            .get("wind_north_m_s")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        wind_sum[month_idx] += we.hypot(wn);
    }
    (0..12)
        .map(|i| {
            let n = cnt[i].max(1) as f64;
            let dn = day_cnt[i].max(1) as f64;
            MonthlyClimateRow {
                month: (i + 1) as u8,
                temp_c: if cnt[i] > 0 {
                    round2(temp_sum[i] / n)
                } else {
                    20.0
                },
                relative_humidity: if cnt[i] > 0 {
                    round4((rh_sum[i] / n).clamp(0.05, 0.99))
                } else {
                    0.72
                },
                rain_m: round5(rain_sum[i]),
                direct_ppfd_umol_m2_s: if day_cnt[i] > 0 {
                    round2(dir_sum[i] / dn)
                } else {
                    650.0
                },
                diffuse_ppfd_umol_m2_s: if day_cnt[i] > 0 {
                    round2(dif_sum[i] / dn)
                } else {
                    140.0
                },
                wind_speed_m_s: if cnt[i] > 0 {
                    round2(wind_sum[i] / n)
                } else {
                    2.0
                },
            }
        })
        .collect()
}

fn parse_epw_field(raw: &str, missing_threshold: f64, lo: f64, hi: f64) -> Option<f64> {
    let v: f64 = raw.trim().parse().ok()?;
    if !v.is_finite() || v >= missing_threshold || v < lo || v > hi {
        return None;
    }
    Some(v)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
fn round5(v: f64) -> f64 {
    (v * 100_000.0).round() / 100_000.0
}
fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}
