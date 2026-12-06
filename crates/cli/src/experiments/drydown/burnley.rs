//! Frozen same-site irrigation contrast. Source hours are labeled by their ending time.
use super::{Calibration, Errors, Result, THICKNESS_M, fit, station_hour};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use ecosim::{Tick, living::Run};
use serde::Serialize;
use serde_json::{Value, json};

const TRAIN: &[u8] = include_bytes!("../../../../../data/sites/burnley/2021.csv");
const TEST: &[u8] = include_bytes!("../../../../../data/sites/burnley/2022.csv");
const AREA: f64 = 36.;
const METHODS: [&str; 4] = ["engine", "zero", "opening", "dose_rule"];

struct Hour {
    end: NaiveDateTime,
    rain_mm: f64,
    dose_mm: Option<f64>,
    control: Option<f64>,
    treated: Option<f64>,
}

impl Hour {
    fn tick(&self) -> i64 {
        // Summer civil clock in Melbourne. Only elapsed times enter the water calculation.
        self.end.and_utc().timestamp() - 11 * 3600
    }
}

fn hours(bytes: &[u8]) -> Result<Vec<Hour>> {
    fn quantity(s: &str, upper: f64) -> Result<Option<f64>> {
        if s == "NA" || s.is_empty() {
            return Ok(None);
        }
        let v: f64 = s.parse()?;
        if !v.is_finite() || !(0. ..=upper).contains(&v) {
            return Err("Burnley value outside physical bounds".into());
        }
        Ok(Some(v))
    }
    let mut rows = Vec::new();
    for record in csv::Reader::from_reader(bytes).records() {
        let r = record?;
        let end = NaiveDateTime::parse_from_str(&r[0], "%Y-%m-%d %H:%M:%S")?;
        if rows
            .last()
            .is_some_and(|h: &Hour| h.end + TimeDelta::hours(1) != end)
        {
            return Err("discontinuous Burnley record".into());
        }
        rows.push(Hour {
            end,
            rain_mm: quantity(&r[1], f64::MAX)?.ok_or("missing reference rain")?,
            dose_mm: quantity(&r[2], f64::MAX)?,
            control: quantity(&r[3], 100.)?.map(|pct| pct / 100.),
            treated: quantity(&r[4], 100.)?.map(|pct| pct / 100.),
        });
    }
    if rows.len() <= 24 || rows[0].end.time().num_seconds_from_midnight() != 0 {
        return Err("expected an opening reading at local midnight".into());
    }
    Ok(rows)
}

fn daily_mean(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values.sum::<Option<f64>>().map(|v| v / 24.)
}

struct Training {
    calibration: Calibration,
    dose_slope: f64,
    dose_days: usize,
}

fn train(rows: &[Hour]) -> Result<Training> {
    let (days, _) = rows[1..].as_chunks::<24>();
    let mut dry_pairs = Vec::new();
    let (mut minimum, mut capacity) = (1f64, 0f64);
    let (mut total_contrast, mut total_dose, mut dose_days) = (0., 0., 0);
    let mut previous_dry = None;
    for d in days {
        let control = daily_mean(d.iter().map(|h| h.control));
        let rain = d.iter().map(|h| h.rain_mm).sum::<f64>();
        if let Some(c) = control {
            minimum = minimum.min(c);
            capacity = capacity.max(c);
            if let (Some(t), Some(mm)) = (
                daily_mean(d.iter().map(|h| h.treated)),
                d.iter().map(|h| h.dose_mm).sum::<Option<f64>>(),
            ) {
                total_contrast += t - c;
                total_dose += mm;
                dose_days += 1;
            }
        }
        let dry = control.filter(|_| rain == 0.);
        if let (Some(before), Some(after)) = (previous_dry, dry) {
            dry_pairs.push((before, after));
        }
        previous_dry = dry;
    }
    let (fraction, lower) = fit(&dry_pairs, minimum)?;
    let mut calibration = Calibration {
        fraction,
        lower,
        capacity,
        rain_fraction: 1.,
        pairs: dry_pairs.len(),
        training_end: rows
            .last()
            .and_then(|h| h.control)
            .ok_or("missing closing training control")?,
    };
    let opening = rows[0].control.ok_or("missing opening training control")?;
    let mut best_error = f64::INFINITY;
    for percent in (0..=100).rev() {
        let candidate = Calibration {
            rain_fraction: f64::from(percent) / 100.,
            ..calibration
        };
        let (mut column, _) = candidate.columns(opening)?;
        let mut error = 0.;
        for d in days {
            let mut predicted = 0.;
            for h in d {
                predicted += station_hour(&mut column, h.rain_mm / 1000.)? / 24.;
            }
            if let Some(observed) = daily_mean(d.iter().map(|h| h.control)) {
                error += (predicted - observed).powi(2);
            }
        }
        if error < best_error {
            best_error = error;
            calibration = candidate;
        }
    }
    if total_dose <= 0. {
        return Err("no complete metered development days".into());
    }
    Ok(Training {
        calibration,
        dose_slope: total_contrast / total_dose,
        dose_days,
    })
}

fn scenario(rows: &[Hour], cal: Calibration, opening: [f64; 2]) -> Result<Value> {
    let mut forcing = Vec::new();
    let mut events = Vec::new();
    for h in &rows[1..] {
        let end = h.tick();
        let start = end - 3600;
        forcing.push(json!({"start":start, "end":end,"rain_m":h.rain_mm/1000.,
            "wind_east_m_s":0,"wind_north_m_s":0,"direct_normal_ppfd":0,"diffuse_horizontal_ppfd":0}));
        let mm = h.dose_mm.ok_or("missing irrigation during forecast")?;
        if mm > 0. {
            events.push(json!({"at":start,"sequence":events.len()+1,
                "action":{"kind":"irrigate","cell":1,"volume_m3": mm*AREA/1000.}}));
        }
    }
    let capacity = cal.capacity.max(opening[0]).max(opening[1]);
    let mut input: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    input["environment"] = json!({"schema":1,"model":ecosim::garden::MODEL,
        "site":{"latitude_deg":-37.8,"longitude_deg":145.0},"grid":{"columns":2,"rows":1,"width_m":6.},
        "capacity_m":[capacity*THICKNESS_M,capacity*THICKNESS_M],
        "initial_water_m": opening.map(|theta| theta*THICKNESS_M),"forcing":forcing,
        "forcing_source":{"provider":"Cheung et al. 2024, Zenodo v1","station":"Burnley reference station",
            "source_url":"https://zenodo.org/records/10972539","projection_sha256":ecosim::checksum(TEST),
            "interval_support":"Reference rainfall per ending hour. Metered irrigation is a separate dated event on the treated plot.",
            "measured_variables":["rain_m"],"assumed_variables":["wind_east_m_s","wind_north_m_s","direct_normal_ppfd","diffuse_horizontal_ppfd"]}});
    input["step_seconds"] = json!(1800);
    input["plants"] = json!([]);
    input["events"] = events.into();
    input["surface_recession"] = json!({"model":ecosim::living::SURFACE_MODEL,
        "tau_seconds":cal.tau_days()*86400.,"rain_fraction":cal.rain_fraction,"lower_water_m":cal.lower*THICKNESS_M,
        "provenance":format!("Burnley 2021 control only, projected observation file SHA-256 {}",ecosim::checksum(TRAIN))});
    Ok(input)
}

#[derive(Serialize)]
struct Day {
    #[serde(serialize_with = "date_string")]
    date: NaiveDate,
    rain_mm: f64,
    irrigation_mm: f64,
    observed_control: f64,
    observed_treated: f64,
    engine_control: f64,
    engine_treated: f64,
    observed_contrast: f64,
    predictions: [f64; 4],
}

fn date_string<S: serde::Serializer>(
    date: &NaiveDate,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(date)
}

fn scores<'a>(days: impl Iterator<Item = &'a Day>) -> Result<Value> {
    let mut errors: [Errors; 4] = Default::default();
    for day in days {
        for (e, pred) in errors.iter_mut().zip(day.predictions) {
            e.add(pred, day.observed_contrast);
        }
    }
    let mut out = json!({});
    for (name, error) in METHODS.iter().zip(errors) {
        out[name] = error.metrics()?;
    }
    Ok(out)
}

pub(crate) fn report(export: bool) -> Result<()> {
    let training = train(&hours(TRAIN)?)?;
    let rows = hours(TEST)?;
    let opening = [
        rows[0].control.ok_or("missing initial control")?,
        rows[0].treated.ok_or("missing initial treated")?,
    ];
    let input = scenario(&rows, training.calibration, opening)?;
    if export {
        println!("{}", serde_json::to_string_pretty(&input)?);
        return Ok(());
    }
    let mut bytes = serde_json::to_vec_pretty(&input)?;
    bytes.push(b'\n'); // Match the scenario emitted by --scenario byte for byte.
    let mut run = Run::from_json(&bytes)?;
    let mut days = Vec::new();
    for d in rows[1..].as_chunks::<24>().0 {
        let mut means = [0., 0.];
        for h in d {
            let s = run.seek(Tick(h.tick() - 1800))?;
            for (mean, water) in means.iter_mut().zip(&s.soil_m3) {
                *mean += water / (24. * AREA * THICKNESS_M);
            }
        }
        if let (Some(control), Some(treated)) = (
            daily_mean(d.iter().map(|h| h.control)),
            daily_mean(d.iter().map(|h| h.treated)),
        ) {
            let dose: f64 = d
                .iter()
                .map(|h| h.dose_mm)
                .sum::<Option<_>>()
                .ok_or("missing held dose")?;
            days.push(Day {
                date: (d[0].end - TimeDelta::hours(1)).date(),
                rain_mm: d.iter().map(|h| h.rain_mm).sum(),
                irrigation_mm: dose,
                observed_control: control,
                observed_treated: treated,
                engine_control: means[0],
                engine_treated: means[1],
                observed_contrast: treated - control,
                predictions: [
                    means[1] - means[0],
                    0.,
                    opening[1] - opening[0],
                    dose * training.dose_slope,
                ],
            });
        }
    }
    let split = NaiveDate::from_ymd_opt(2022, 2, 9).unwrap();
    let mut sensitivity = Vec::new();
    for window in days.windows(7) {
        let (first, last) = (window[0].date, window[6].date);
        if last - first != TimeDelta::days(6) {
            continue;
        }
        let remaining = scores(days.iter().filter(|d| d.date < first || d.date > last))?;
        sensitivity.push(json!({"omitted_from":first.to_string(),"omitted_to":last.to_string(),"scores":remaining}));
    }
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    println!(
        "{}",
        crate::report_json(&json!({
            "protocol":"burnley-irrigation","status":"experimental same-site temporal test",
            "development_sha256":ecosim::checksum(TRAIN),"evaluation_sha256":ecosim::checksum(TEST),
            "training":training.calibration,"dose_coefficient_m3_m3_per_mm_day":training.dose_slope,"complete_training_dose_days":training.dose_days,
            "opening_control_treated":opening,"effective_capacity_m3_m3":input["environment"]["capacity_m"][0].as_f64().unwrap()/THICKNESS_M,
            "scored_days":days.len(),"incomplete_final_hours":(rows.len()-1)%24,
            "prediction_order":METHODS,"overall":scores(days.iter())?,"two_mm_phase":scores(days.iter().filter(|d|d.date<split))?,
            "four_mm_phase":scores(days.iter().filter(|d|d.date>=split))?,"omit_seven_days":sensitivity,"days":days,
            "budget": run.state().budget,"closing_state_sha256":run.state().hash()?,"scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?
        }))?
    );
    Ok(())
}
