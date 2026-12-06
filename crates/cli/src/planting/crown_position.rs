//! Crown-position shade numerical diagnostic. No fitting.
use super::*;
use ecosim::{Metres, living::CrownSensor, uptake::PlantId};
use std::time::{Duration, Instant};

const LAYOUT: &[u8] = include_bytes!("../../../../data/restoration-planting/layout.json");
const WEATHER: &[u8] = include_bytes!("../../../../data/restoration-planting/weather.json");
const START: i64 = 1322708400;
const END: i64 = 1354330800;
const HOUR: i64 = 3600;
const LIMIT: Duration = Duration::from_secs(120);

fn scenario(base: &Value, fixed: bool, width: f64, east: f64) -> Value {
    let mut s = base.clone();
    s["plants"][0]["east_m"] = json!(east);
    s["crown_light"]["grid"] =
        json!({"width_m":width,"columns":(20./width) as u32,"rows":(10./width) as u32});
    if fixed {
        let points = [0, 63158400].map(|age| {
            json!({"age_seconds":age,"height_m":0.4,
            "leaf_area_m2":0.0728,"crown_area_m2":0.0728/3.})
        });
        s["establishment"]["sizes"]["2"] = json!({"source":"Fixed opening receiver geometry, crown position protocol","points":points});
    }
    s
}

fn trial(scene: &Value, start: Instant, sensors: bool) -> Result<Value> {
    let mut run = Run::from_json(&serde_json::to_vec(scene)?)?;
    let grid = run.garden().grid().clone();
    if run.step_seconds() != HOUR
        || run.light_sample_seconds() != HOUR
        || run.garden().end_exclusive() != Tick(END)
    {
        return Err("unexpected exposure clock".into());
    }
    run.seek(Tick(START))?;
    let mut open = 0.;
    let mut ground = [0.; 2];
    let mut above = [0.; 2];
    let mut extra = [[0.; 2]; 3];
    let mut reference_max = 0_f64;
    let mut blocks = [0.; 2];
    let mut samples = 0;
    let scale = HOUR as f64 * 1e-6;
    for at in (START..END).step_by(HOUR as usize) {
        if start.elapsed() >= LIMIT {
            return Err("120 s budget exhausted".into());
        }
        // Profiles use the current foliage for the following hour. The committed
        // ground field after seek describes that same hour.
        for (i, x) in [10.5, 18.5].into_iter().enumerate() {
            let p = run.crown_profile(Metres(x), Metres(5.), &[Metres(0.), Metres(6.)])?;
            if i == 0 {
                open += p.open_ppfd * scale;
            }
            ground[i] += p.readings[0].ppfd * scale;
            above[i] += p.readings[1].ppfd * scale;
            if sensors {
                let omit = Some(PlantId(i as u32 + 2));
                for (j, sensor) in [
                    CrownSensor { point: false, omit },
                    CrownSensor {
                        point: true,
                        omit: None,
                    },
                    CrownSensor { point: true, omit },
                ]
                .into_iter()
                .enumerate()
                {
                    let reading = run.crown_profile_with(
                        Metres(x),
                        Metres(5.),
                        &[Metres(0.), Metres(6.)],
                        sensor,
                    )?;
                    extra[j][i] += reading.readings[0].ppfd * scale;
                    let error = (reading.readings[1].ppfd - p.open_ppfd).abs();
                    if !error.is_finite() || error > 1e-8 * p.open_ppfd {
                        return Err("above-crown sensor mismatch".into());
                    }
                    if p.open_ppfd > 0. {
                        reference_max = reference_max.max(error / p.open_ppfd);
                    }
                }
            }
        }
        let state = run.seek(Tick(at + HOUR))?;
        let means = state
            .crown_light
            .as_ref()
            .ok_or("missing ground light")?
            .mean_ground_on(&grid)?;
        for i in 0..2 {
            blocks[i] += means[i] * scale;
        }
        samples += 1;
    }
    let b = &run.state().budget;
    let carbon = b.carbon_residual_mol_c;
    let water = b.water_residual_m3;
    let reference_error = above.map(|v| (v / open - 1.).abs());
    let passed = samples == 8784
        && open > 0.
        && open.is_finite()
        && reference_error.iter().all(|e| *e <= 1e-8)
        && carbon.abs() < 1e-6
        && water.abs() < 1e-6;
    let mut result = json!({"scenario_sha256":run.input_hash(),"hours":samples,"open_mol_m2":open,
        "ground_mol_m2":ground,"ground_share":ground.map(|v|v/open),"reference_relative_error":reference_error,
        "block_share":blocks.map(|v|v/open),"carbon_residual_mol_c":carbon,"water_residual_m3":water,"passed":passed});
    if sensors {
        for (key, values) in ["pixel_without_self", "point", "point_without_self"]
            .into_iter()
            .zip(extra)
        {
            result[key] = json!(values.map(|v| v / open));
        }
        result["sensor_reference_max_relative_error"] = json!(reference_max);
    }
    Ok(result)
}

pub(crate) fn report(sensors: bool) -> Result<Value> {
    let start = Instant::now();
    let base = Planting::load(LAYOUT, WEATHER)?.scenario;
    let mut rows = vec![];
    'experiment: for fixed in [true, false] {
        for width in [1., 0.5, 0.25] {
            for east in [9.5, 5.5] {
                let clock = Instant::now();
                let mut row = match trial(&scenario(&base, fixed, width, east), start, sensors) {
                    Ok(v) => v,
                    Err(e) => json!({"passed":false,"error":e.to_string()}),
                };
                row["fixed"] = json!(fixed);
                row["width_m"] = json!(width);
                row["nurse_east_m"] = json!(east);
                row["seconds"] = json!(clock.elapsed().as_secs_f64());
                let passed = row["passed"] == true;
                rows.push(row);
                if !passed {
                    break 'experiment;
                }
            }
        }
    }
    let mut report = json!({"protocol":"crown-position","rows":rows});
    if sensors {
        report["protocol"] = json!("crown-sensor");
        if rows.len() == 12 && rows.iter().all(|r| r["passed"] == true) {
            report["point_transects"] =
                Value::Array(crate::experiments::gothenburg::point_transects()?);
        }
    }
    report["seconds"] = json!(start.elapsed().as_secs_f64());
    Ok(report)
}
