//! Matched development-site replays of wet surfaces. One run per variant per tower.
pub(crate) mod pue;
use super::*;
use std::collections::BTreeMap;

const ARMS: [(&str, f64, bool); 5] = [
    ("reference", 0., false),
    ("canopy", 0.2, false),
    ("ground", 0., true),
    ("both", 0.2, true),
    ("small_store", 0.05, true),
];

fn setting(storage: f64, ground: bool) -> Value {
    json!({"model":"wet-weather","canopy_mm_per_lai":storage,"wet_surface":ground,
    "provenance":"Experimental storage per unit LAI, shared across development sites"})
}

type Scores = BTreeMap<String, Errors>;
fn metrics(rows: &Scores) -> Result<Value> {
    let mut out = json!({});
    for (key, errors) in rows {
        out[key] = errors.metrics()?;
    }
    Ok(out)
}

fn add(scores: &mut Scores, group: &str, predicted: f64, observed: f64) {
    for key in ["all", group] {
        scores
            .entry(key.into())
            .or_default()
            .add(predicted, observed);
    }
}

fn phase(yesterday: f64, today: f64) -> &'static str {
    match (yesterday >= 1., today >= 1.) {
        (false, true) => "onset",
        (true, true) => "continuing",
        (true, false) => "after",
        (false, false) => "dry",
    }
}

const LIGHT_W_M2: f64 = 50.;

fn exposure(yesterday: f64, today: f64, bright_rain: f64) -> &'static str {
    if today < 1. {
        phase(yesterday, today)
    } else if bright_rain >= today * 0.5 {
        "bright_rain"
    } else {
        "dim_rain"
    }
}

#[derive(Default)]
struct Partition {
    days: usize,
    sums: [f64; 4],
    observed: f64,
    errors: Errors,
    paired: Errors,
    corrected: Errors,
    pairs: usize,
}

impl Partition {
    fn record(&mut self, flux: [f64; 4], et: f64, obs: f64, corrected: Option<f64>) {
        self.days += 1;
        for (total, x) in self.sums.iter_mut().zip(flux) {
            *total += x;
        }
        self.observed += obs;
        self.errors.add(et, obs);
        if let Some(c) = corrected {
            self.pairs += 1;
            self.paired.add(et, obs);
            self.corrected.add(et, c);
        }
    }

    fn summary(&self) -> Result<Value> {
        let n = self.days as f64;
        let [transpiration, soil, canopy, surface] = self.sums.map(|v| v / n);
        let mut s = json!({"et":self.errors.metrics()?,"observed":self.observed/n,
            "model_means":{"transpiration":transpiration,"soil":soil,"canopy":canopy,"surface":surface}});
        if self.pairs > 0 {
            s["paired"] =
                json!({"raw":self.paired.metrics()?,"corrected":self.corrected.metrics()?});
        }
        Ok(s)
    }
}

fn summaries(parts: BTreeMap<String, Partition>) -> Result<Value> {
    let mut values = json!({});
    for (key, p) in parts {
        values[key] = p.summary()?;
    }
    Ok(values)
}

pub(super) fn cumulative(run: &Run) -> [f64; 5] {
    let b = &run.state().budget;
    let surface = b
        .wet_weather
        .as_ref()
        .map_or(0., |w| w.wet_surface_evaporation_m3);
    [
        b.transpiration_m3,
        b.soil_evaporation_m3.unwrap_or(0.) - surface,
        b.canopy_evaporation_m3(),
        surface,
        b.drainage_m3,
    ]
    .map(|x| x * 1000. / CELL_M.powi(2))
}

fn inventory_mm(run: &Run) -> f64 {
    (run.state().total_soil_water_m3() + run.state().budget.retained_rain_m3()) * 1000.
        / CELL_M.powi(2)
}

pub(crate) fn report(transfer: bool) -> Result<Value> {
    let role = if transfer {
        Role::HeldOut
    } else {
        Role::Development
    };
    let mut pooled: [Scores; ARMS.len()] = Default::default();
    let mut partitions: [BTreeMap<String, Partition>; ARMS.len()] = Default::default();
    let mut results = Vec::new();
    for site in sites()?.into_iter().filter(|s| s.role == role) {
        let (hourly, daily) = files(&site.code).ok_or("missing tower")?;
        let weather = hours(hourly)?;
        let scored: Vec<_> = tower(daily)?
            .into_iter()
            .filter(|d| d.year == site.year)
            .collect();
        let start = year_start(site.year) - site.utc_offset_s;
        let spin = ((start - weather[0].start) / 86400) as usize;
        if spin == 0
            || weather.len() != (spin + scored.len()) * 24
            || weather[spin * 24].start != start
        {
            return Err("wet weather day alignment".into());
        }
        let lai = scored.iter().map(|d| d.lai).sum::<f64>() / scored.len() as f64;
        let rain: Vec<f64> = weather
            .chunks(24)
            .map(|day| day.iter().map(|h| h.rain_mm).sum())
            .collect();
        let density = if lai < 1. { "low" } else { "high" };
        let groups: Vec<_> = weather
            .chunks(24)
            .skip(spin)
            .enumerate()
            .map(|(i, hours)| {
                let bright = hours
                    .iter()
                    .filter(|h| h.shortwave_w_m2 >= LIGHT_W_M2)
                    .map(|h| h.rain_mm)
                    .sum();
                format!(
                    "{density}_{}",
                    exposure(rain[spin + i - 1], rain[spin + i], bright)
                )
            })
            .collect();
        let mut scene = scenario(&site, &weather, lai);
        let mut arms = json!({});
        for (a, (name, capacity, ground)) in ARMS.into_iter().enumerate() {
            if a != 0 {
                scene["wet_weather"] = setting(capacity, ground);
            }
            let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
            run.seek(Tick(start))?;
            let opening = inventory_mm(&run);
            let initial = cumulative(&run);
            let mut last = initial;
            let mut parts = BTreeMap::<String, Partition>::new();
            let mut local = Scores::new();
            let mut max_residual = 0_f64;
            for (i, day) in scored.iter().enumerate() {
                run.seek(Tick(start + (i as i64 + 1) * 86400))?;
                let current = cumulative(&run);
                let flux: [f64; 4] = std::array::from_fn(|j| current[j] - last[j]);
                let et = flux.iter().sum::<f64>();
                if let Some(obs) = day.measured_mm {
                    for map in [&mut parts, &mut partitions[a]] {
                        map.entry(groups[i].clone()).or_default().record(
                            flux,
                            et,
                            obs,
                            day.corrected_mm,
                        );
                    }
                    let group = phase(rain[spin + i - 1], rain[spin + i]);
                    add(&mut local, group, et, obs);
                    add(&mut pooled[a], group, et, obs);
                }
                let b = &run.state().budget;
                max_residual = max_residual.max(b.water_residual_m3.abs());
                if max_residual > 1e-6 || b.carbon_residual_mol_c.abs() > 1e-6 {
                    return Err("tower mass balance failed".into());
                }
                last = current;
            }
            let [transpiration, soil, canopy, surface, drainage] =
                std::array::from_fn(|i| last[i] - initial[i]);
            let rain_mm = rain[spin..].iter().sum::<f64>();
            let storage_change = inventory_mm(&run) - opening;
            let residual =
                storage_change + transpiration + soil + canopy + surface + drainage - rain_mm;
            if !residual.is_finite() || residual.abs() > 1e-6 {
                return Err("scored year does not close".into());
            }
            arms[name] = json!({"partition":summaries(parts)?,"scores":metrics(&local)?,"max_abs_water_residual_m3":max_residual,
                "closing_state_sha256":run.state().hash()?,
                "annual_mm":{"rain":rain_mm,"storage_change":storage_change,"drainage":drainage,
                "transpiration":transpiration,"soil_evaporation":soil,"canopy_evaporation":canopy,
                "wet_surface_evaporation":surface,"residual":residual}});
        }
        results.push(json!({"site":site.code,"year":site.year,"lai":lai,"excluded_days":scored.iter().filter(|d|d.measured_mm.is_none()).count(),"arms":arms}));
    }
    let mut partition = json!({});
    for ((name, _, _), parts) in ARMS.iter().zip(partitions) {
        partition[*name] = summaries(parts)?;
    }
    let mut scores = json!({});
    for ((name, _, _), errors) in ARMS.iter().zip(pooled) {
        scores[*name] = metrics(&errors)?;
    }
    Ok(
        json!({"protocol":"wet-weather-check","source":"PLUMBER2 v1.0, Ukkola et al. 2022, doi:10.25914/5fdb0902607e1 (CC-BY-4.0)",
        "status":"daily measured ET","set": if transfer{"six previously scored sites"}else{"development"},"units":"mm/day",
        "partition":partition,"stated":{"bright_min_w_m2":LIGHT_W_M2,"bright_rain_min_fraction":0.5,"high_mean_lai_min":1.0,"canopy_mm_per_lai":ARMS[1].1,"small_store_mm_per_lai":ARMS[4].1,"wet_day_min_mm":1.0},
        "scores":scores,"sites":results}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dry_weather_matches_reference_and_ground_film_uses_only_rain() -> Result<()> {
        let site = sites()?.remove(0);
        let (raw, _) = files(&site.code).unwrap();
        let mut h = hours(raw)?;
        h.truncate(2);
        for r in &mut h {
            r.rain_mm = 0.;
            r.humidity = 0.4;
            r.shortwave_w_m2 = 500.;
        }
        let end = Tick(h[0].start + 7200);
        let simulate = |scene: &Value| -> Result<Run> {
            let mut run = Run::from_json(&serde_json::to_vec(scene)?)?;
            run.seek(end)?;
            Ok(run)
        };
        let mut scene = scenario(&site, &h, 1.);
        let reference = simulate(&scene)?;
        scene["wet_weather"] = setting(0.2, true);
        let dry = simulate(&scene)?;
        assert_eq!(cumulative(&reference), cumulative(&dry));
        assert_eq!(reference.state().soil_m3, dry.state().soil_m3);
        h[1].rain_mm = 0.001;
        scene = scenario(&site, &h, 1.);
        scene["wet_weather"] = setting(0., true);
        let ground = simulate(&scene)?;
        let b = &ground.state().budget;
        let wet = b.wet_weather.as_ref().unwrap();
        assert!(wet.wet_surface_evaporation_m3 > 0.);
        assert!(wet.wet_surface_evaporation_m3 <= b.rain_m3 * (-1_f64).exp() + 1e-12);
        assert_eq!(b.retained_rain_m3(), 0.);
        assert_eq!(b.canopy_evaporation_m3(), 0.);
        assert!(b.water_residual_m3.abs() < 1e-9);
        Ok(())
    }
    #[test]
    fn rainfall_weighting_and_paired_coverage() -> Result<()> {
        assert_eq!(exposure(0., 1., 0.5), "bright_rain");
        assert_eq!(exposure(2., 2., 0.99), "dim_rain");
        assert_eq!(exposure(1., 0.9, 0.9), "after");
        let mut p = Partition::default();
        p.record([1., 0., 0., 0.], 1., 2., None);
        assert!(p.summary()?.get("paired").is_none());
        p.record([1., 0., 0., 0.], 1., 1., Some(2.));
        let s = p.summary()?;
        assert_eq!(s["et"]["n"], 2);
        assert_eq!(s["paired"]["raw"]["rmse"], 0.);
        assert_eq!(s["paired"]["corrected"]["rmse"], 1.);
        Ok(())
    }

    #[test]
    fn rain_phases_cover_both_sides_of_threshold() {
        assert_eq!(phase(0., 1.), "onset");
        assert_eq!(phase(1., 1.), "continuing");
        assert_eq!(phase(1., 0.99), "after");
        assert_eq!(phase(0., 0.), "dry");
    }

    #[test]
    fn storage_drips_evaporates_and_replays() -> Result<()> {
        let site = sites()?.remove(0);
        let (raw, _) = files(&site.code).unwrap();
        let mut h = hours(raw)?;
        h.truncate(24);
        for (i, r) in h.iter_mut().enumerate() {
            r.rain_mm = if i == 0 { 5. } else { 0. };
            r.shortwave_w_m2 = if i == 0 { 0. } else { 650. };
            r.air_c = 24.;
            r.humidity = if i == 0 { 1. } else { 0.4 };
        }
        let mut scene = scenario(&site, &h, 2.);
        scene["wet_weather"] = setting(0.2, true);
        let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
        let start = run.state().at;
        let end = Tick(start.0 + 86400);
        let first = run.seek(Tick(start.0 + 3600))?;
        assert!((first.budget.retained_rain_m3() - 0.04).abs() < 1e-10);
        let closing = run.seek(end)?;
        assert!(closing.budget.retained_rain_m3() < 1e-9);
        assert!((closing.budget.canopy_evaporation_m3() - 0.04).abs() < 1e-9);
        let hash = closing.hash()?;
        let report = run.interval_balance(start, end)?;
        assert!(
            report["balances"]["water_m3"]["residual"]
                .as_f64()
                .unwrap()
                .abs()
                < 1e-9
        );
        run.seek(start)?;
        assert_eq!(run.seek(end)?.hash()?, hash);
        scene["wet_weather"] = setting(-0.1, false);
        assert!(Run::from_json(&serde_json::to_vec(&scene)?).is_err());
        Ok(())
    }
}
