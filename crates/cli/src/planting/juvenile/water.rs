//! Reuse the frozen juvenile trial at two rooting depths and contrasting rainfall.
use super::*;
use chrono::Days;

const WATER: &[u8] = include_bytes!("../../../../../data/observations/dois-water.csv");
const RAIN: &[u8] = include_bytes!("../../../../../data/sites/dois-vizinhos/rain.csv");
const MM: f64 = 1000. / 6.;
const LATENT_MJ_KG: f64 = 2.45;

#[derive(Deserialize)]
struct Daily {
    date: String,
    root_wetness: f64,
    surface_wetness: f64,
    transpiration_mj_m2: f64,
    land_evaporation_mm: f64,
}

#[derive(Serialize, Default)]
struct Regional {
    root_wetness: f64,
    surface_wetness: f64,
    transpiration_mm_day: f64,
    et_mm_day: f64,
}

#[derive(Serialize)]
struct Month {
    month: u32,
    days: usize,
    height_m: f64,
    leaf_m2: f64,
    rain_mm: f64,
    drainage_mm: f64,
    transpiration_mm_day: f64,
    et_mm_day: f64,
    soil_change_mm: f64,
    surface_mm: f64,
    root_mm: f64,
    min_profile_available_fraction: f64,
    assimilation_mol_c: f64,
}

#[derive(Serialize)]
struct TrialWater {
    months: Vec<Month>,
    max_water_residual_mm: f64,
    max_carbon_residual_mol_c: f64,
    closing_state_sha256: String,
}

fn regional(first: NaiveDate) -> Result<Vec<Regional>> {
    let mut days = csv::Reader::from_reader(WATER).into_deserialize::<Daily>();
    let mut output = vec![];
    for i in 0..42 {
        let start = first + Months::new(i);
        let count = (first + Months::new(i + 1) - start).num_days();
        let mut r = Regional::default();
        for day in 0..count {
            let d = days.next().ok_or("missing POWER water day")??;
            if d.date.parse::<NaiveDate>()? != start + Days::new(day as u64)
                || !(0. ..=1.).contains(&d.root_wetness)
                || !(0. ..=1.).contains(&d.surface_wetness)
                || d.transpiration_mj_m2 < 0.
                || d.land_evaporation_mm < 0.
            {
                return invalid("invalid daily water data");
            }
            r.root_wetness += d.root_wetness / count as f64;
            r.surface_wetness += d.surface_wetness / count as f64;
            r.transpiration_mm_day += d.transpiration_mj_m2 / LATENT_MJ_KG / count as f64;
            r.et_mm_day += d.land_evaporation_mm / count as f64;
        }
        output.push(r);
    }
    if days.next().is_some() {
        return invalid("extra POWER water day");
    }
    Ok(output)
}

#[derive(PartialEq, Clone, Copy)]
enum Rain {
    Power,
    Campus,
    RestoreFebruary,
}

// Preserve daily storm timing within each month. The February reading is suspect.
fn adjust(scene: &mut Value, first: NaiveDate, mode: Rain) -> Result<()> {
    if mode == Rain::Power {
        return Ok(());
    }
    let forcing = scene["environment"]["forcing"]
        .as_array_mut()
        .ok_or("missing weather")?;
    let mut count = 0;
    for row in csv::Reader::from_reader(RAIN).deserialize::<(String, f64)>() {
        let (date, mm) = row?;
        let date = date.parse::<NaiveDate>()?;
        if date != first + Months::new(30 + count) || mm < 0. {
            return invalid("unexpected campus month");
        }
        count += 1;
        if mode == Rain::RestoreFebruary && date.month() == 2 {
            continue;
        }
        let days = &mut forcing[(date - first).num_days() as usize
            ..(date + Months::new(1) - first).num_days() as usize];
        let total = days
            .iter()
            .map(|d| d["rain_m"].as_f64().unwrap_or(0.))
            .sum::<f64>();
        if total <= 0. {
            return invalid("no storms to rescale");
        }
        for day in days {
            day["rain_m"] =
                json!(day["rain_m"].as_f64().ok_or("missing rainfall")? * mm / (1000. * total));
        }
    }
    if count != 12 {
        return invalid("missing campus months");
    }
    Ok(())
}

fn simulate_water(p: &Planting, exponent: f64, mode: Rain) -> Result<TrialWater> {
    let mut scene = p.scenario.clone();
    scene["allometric_growth"]["species"][0]["height_exponent"] = json!(exponent);
    adjust(&mut scene, p.first_day, mode)?;
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let start = run.state().at.0;
    let mut at = start;
    let wilt = DEFAULT_WILTING_CAPACITY_FRACTION;
    let depth = run.state().plants[0]
        .rooting_depth_m
        .ok_or("missing root depth")?;
    let awc = crate::site_knowledge::texture_awc_m3_m3("clay")? * depth * 1000.;
    let capacity = awc / (1. - wilt);
    let mut months = vec![];
    let (mut max_w, mut max_c) = (0_f64, 0_f64);
    for month in 1..=42 {
        let end = boundary(p.first_day, p.utc_offset_h, month)?;
        let days = ((end - at) / 86400) as usize;
        let b = &run.state().budget;
        let (rain, drain, t, e, a) = (
            b.rain_m3,
            b.drainage_m3,
            b.transpiration_m3,
            b.soil_evaporation_m3.unwrap_or(0.),
            b.assimilation_mol_c,
        );
        let opening = run.state().soil_m3.iter().sum::<f64>();
        let mut surface = 0.;
        let mut root = 0.;
        let mut minimum = 1_f64;
        for _ in 0..days {
            at += 86400;
            let s = run.seek(Tick(at))?;
            // 0–0.1, 0.1–0.6, 0.6–2 m. Approximate the top metre by
            // uniform water content within the deepest store. Rock is excluded.
            let [top, middle, deep] = s.soil_m3.as_slice() else {
                return invalid("unexpected soil layers");
            };
            surface += top * MM;
            root += (top + middle + if depth > 0.6 { deep * 0.4 / 1.4 } else { 0. }) * MM;
            let water = (top + middle + if depth > 0.6 { *deep } else { 0. }) * MM;
            minimum = minimum.min(((water - wilt * capacity) / awc).clamp(0., 1.));
            max_w = max_w.max(s.budget.water_residual_m3.abs() * MM);
            max_c = max_c.max(s.budget.carbon_residual_mol_c.abs());
        }
        let s = run.state();
        let b = &s.budget;
        let rain_mm = (b.rain_m3 - rain) * MM;
        let drainage_mm = (b.drainage_m3 - drain) * MM;
        let tr = b.transpiration_m3 - t;
        let et = (tr + b.soil_evaporation_m3.ok_or("missing soil evaporation")? - e) * MM;
        let soil_change_mm = (s.soil_m3.iter().sum::<f64>() - opening) * MM;
        if at != end
            || (rain_mm - drainage_mm - et - soil_change_mm).abs() > 1e-6
            || max_w > 1e-6
            || max_c > 1e-6
        {
            return invalid("growth-water balance or calendar failure");
        }
        months.push(Month {
            month,
            days,
            height_m: s.plants[0].height_m,
            leaf_m2: s.plants[0].leaf_area_m2,
            rain_mm,
            drainage_mm,
            transpiration_mm_day: tr * MM / days as f64,
            et_mm_day: et / days as f64,
            soil_change_mm,
            surface_mm: surface / days as f64,
            root_mm: root / days as f64,
            min_profile_available_fraction: minimum,
            assimilation_mol_c: b.assimilation_mol_c - a,
        });
    }
    Ok(TrialWater {
        months,
        max_water_residual_mm: max_w,
        max_carbon_residual_mol_c: max_c,
        closing_state_sha256: run.state().hash()?,
    })
}

fn correlation(pairs: &[(f64, f64)]) -> Option<f64> {
    let x = pairs.iter().map(|p| p.0).sum::<f64>() / pairs.len() as f64;
    let y = pairs.iter().map(|p| p.1).sum::<f64>() / pairs.len() as f64;
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for &(a, b) in pairs {
        xx += (a - x).powi(2);
        yy += (b - y).powi(2);
        xy += (a - x) * (b - y);
    }
    (xx * yy > 0.).then(|| xy / (xx * yy).sqrt())
}

fn score(arms: &BTreeMap<String, TrialWater>, region: &[Regional]) -> Result<Value> {
    let mut scores = json!({});
    for (key, trial) in [
        ("reference", Some(&arms["deep_power_reference"])),
        ("candidate", Some(&arms["deep_power_candidate"])),
        ("previous_year", None),
    ] {
        let mut trans = Errors::default();
        let mut et = Errors::default();
        let mut soil = vec![];
        let mut surface = vec![];
        for i in 24..42 {
            let r = &region[i];
            let prev = &region[i - 12];
            let (t, e, root, top) = if let Some(trial) = trial {
                let m = &trial.months[i];
                (m.transpiration_mm_day, m.et_mm_day, m.root_mm, m.surface_mm)
            } else {
                (
                    prev.transpiration_mm_day,
                    prev.et_mm_day,
                    prev.root_wetness,
                    prev.surface_wetness,
                )
            };
            trans.add(t, r.transpiration_mm_day);
            et.add(e, r.et_mm_day);
            soil.push((root, r.root_wetness));
            surface.push((top, r.surface_wetness));
        }
        scores[key] = json!({"transpiration":trans.metrics()?,"et":et.metrics()?,"root_r":correlation(&soil),"surface_r":correlation(&surface)});
    }
    Ok(scores)
}

pub(crate) fn report() -> Result<Value> {
    let mut arms = BTreeMap::new();
    let plots = [planting(0)?, planting(1)?];
    let region = regional(plots[0].first_day)?;
    for (block, soil) in ["deep", "shallow"].iter().enumerate() {
        let p = &plots[block];
        for (rain, mode) in [
            ("power", Rain::Power),
            ("campus", Rain::Campus),
            ("restore_february", Rain::RestoreFebruary),
        ] {
            for (name, exponent) in [("reference", 0.30), ("candidate", 0.45)] {
                if mode == Rain::RestoreFebruary && name == "reference" {
                    continue;
                }
                arms.insert(
                    format!("{soil}_{rain}_{name}"),
                    simulate_water(p, exponent, mode)?,
                );
            }
        }
    }
    Ok(
        json!({"protocol":"growth-water","status":"Regional reanalysis comparison, shared weather. Campus rainfall sensitivity only.",
        "stated":{"fit_month":24,"area_m2":6,"reference":0.30,"candidate":0.45,"latent_mj_kg":LATENT_MJ_KG},
        "input_hashes":{"plan":checksum(PLAN),"weather":checksum(WEATHER),"rain":checksum(RAIN),"power":checksum(WATER)},
        "scores":score(&arms,&region)?,"regional":region,"arms":arms}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monthly_rain_preserves_storm_days() -> Result<()> {
        let p = planting(0)?;
        let mut scene = p.scenario.clone();
        adjust(&mut scene, p.first_day, Rain::Campus)?;
        for row in csv::Reader::from_reader(RAIN).deserialize::<(String, f64)>() {
            let (date, mm) = row?;
            let date = date.parse::<NaiveDate>()?;
            let mut rain = 0.;
            for day in
                (date - p.first_day).num_days()..(date + Months::new(1) - p.first_day).num_days()
            {
                let get = |s: &Value| {
                    s["environment"]["forcing"][day as usize]["rain_m"]
                        .as_f64()
                        .unwrap()
                };
                assert_eq!(get(&scene) > 0., get(&p.scenario) > 0.);
                rain += get(&scene) * 1000.;
            }
            assert!((rain - mm).abs() < 1e-8);
        }
        Ok(())
    }

    #[test]
    fn correlation_requires_variation() {
        assert_eq!(correlation(&[(1., 2.), (1., 3.)]), None);
        assert_eq!(correlation(&[(1., 2.), (2., 1.)]), Some(-1.));
    }
}
