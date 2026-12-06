//! Puéchabon field component checks (Limousin et al. 2009, FR-Pue).
pub(crate) mod drought;
use super::*;
use chrono::NaiveDate;

const WEATHER: &str =
    include_str!("../../../../../../data/observations/plumber2/FR-Pue-2003-2007-hourly.csv");
// Limousin et al. (2009), Table 1. Gross rain and control sap-flow transpiration.
const YEARS: [(i32, f64, f64); 4] = [
    (2004, 989., 430.),
    (2005, 835., 364.),
    (2006, 940., 308.),
    (2007, 681., 417.),
];
// Limousin et al. (2008), Table 1 and site description. LAI, throughfall %, stemflow %.
const PLOTS: [(&str, f64, f64, f64); 2] =
    [("control", 3.1, 56.6, 12.5), ("thinned", 1.6, 70.8, 9.)];

fn windows() -> [(NaiveDate, NaiveDate); 2] {
    let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    [
        (date(2004, 12, 12), date(2005, 10, 30)),
        (date(2006, 2, 25), date(2007, 5, 15)),
    ]
}

fn replay(site: &Site, weather: &[Hour], lai: f64, capacity: f64) -> Result<Value> {
    let mut scene = scenario(site, weather, lai);
    if capacity > 0. {
        scene["wet_weather"] = setting(capacity, true);
    }
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    drop(scene);
    let mut years = vec![];
    let mut rain = 0.;
    let mut interception = 0.;
    let mut storage = 0.;
    let mut days = 0;
    let mut max_residual = 0_f64;
    let mut previous = 0.;
    let mut held = 0.;
    let periods = windows();
    let mut last_t = 0.;
    for day in weather.chunks(24) {
        let end = day[0].start + 86400;
        run.seek(Tick(end))?;
        let budget = &run.state().budget;
        let stored = budget.retained_rain_m3() * 1000. / CELL_M.powi(2);
        let [trans, _, canopy, _, _] = cumulative(&run);
        let date = chrono::DateTime::from_timestamp(day[0].start + site.utc_offset_s, 0)
            .ok_or("date outside calendar")?
            .date_naive();
        if periods
            .iter()
            .any(|&(start, stop)| date >= start && date <= stop)
        {
            rain += day.iter().map(|h| h.rain_mm).sum::<f64>();
            interception += canopy - previous;
            storage += stored - held;
            days += 1;
        }
        max_residual = max_residual.max(budget.water_residual_m3.abs());
        if max_residual > 1e-6 || budget.carbon_residual_mol_c.abs() > 1e-6 {
            return Err("Pue mass balance failed".into());
        }
        held = stored;
        previous = canopy;
        if YEARS
            .iter()
            .any(|(year, _, _)| end + site.utc_offset_s == year_start(*year + 1))
        {
            years.push(trans - last_t);
            last_t = trans;
        } else if end + site.utc_offset_s == year_start(2004) {
            last_t = trans;
        }
    }
    if years.len() != 4 || rain <= 0. {
        return Err("incomplete Pue replay".into());
    }
    let net = rain - interception - storage;
    Ok(
        json!({"days":days,"rain_mm":rain,"canopy_evap_mm":interception,"storage_change_mm":storage,
        "net_rain_mm":net,"net_pct":100.*net/rain,"annual_transpiration_mm":years,
        "max_water_residual_m3":max_residual,"closing_state_sha256":run.state().hash()?}),
    )
}

pub(crate) fn report() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("FR-Pue missing")?;
    let mut weather = hours(WEATHER)?;
    let start = year_start(2003);
    if weather[0].start + site.utc_offset_s != start
        || weather.last().unwrap().start + 3600 + site.utc_offset_s != year_start(2008)
    {
        return Err("wrong Pue weather dates".into());
    }
    let mut arms = json!({});
    let mut scores = json!({});
    let mut plots = json!({});
    for (plot, lai, tf, sf) in PLOTS {
        plots[plot] = json!({"lai":lai,"throughfall_pct":tf,"stemflow_pct":sf,"net_pct":tf+sf});
    }
    for (name, capacity) in [("reference", 0.), ("small_store", 0.05), ("both", 0.2)] {
        let mut net = Errors::default();
        for (plot, lai, tf, sf) in PLOTS {
            let trial = replay(&site, &weather, lai, capacity)?;
            net.add(trial["net_pct"].as_f64().ok_or("net rain")?, tf + sf);
            arms[name][plot] = trial;
        }
        scores[name]["net_pp"] = net.metrics()?;
    }
    // Scale hourly rain only after completing all the unadjusted comparisons.
    let mut annual = vec![];
    let mut mean = Errors::default();
    for (year, gross, obs) in YEARS {
        let index = |y| ((year_start(y) - start) / 3600) as usize;
        let slice = &mut weather[index(year)..index(year + 1)];
        let rain = slice.iter().map(|h| h.rain_mm).sum::<f64>();
        if rain <= 0. {
            return Err("missing Pue precipitation".into());
        }
        for h in slice {
            h.rain_mm *= gross / rain;
        }
        let other = YEARS
            .iter()
            .filter(|r| r.0 != year)
            .map(|r| r.2)
            .sum::<f64>()
            / 3.;
        mean.add(other, obs);
        annual.push(json!({"year":year,"tower_mm":rain,"observed_plot_mm":gross,"observed_sap_mm":obs,"other_years_mm":other}));
    }
    scores["other_years"]["sap_mm"] = mean.metrics()?;
    arms["scaled"]["control"] = replay(&site, &weather, PLOTS[0].1, 0.05)?;
    for (name, arm) in arms.as_object().unwrap() {
        let mut sap = Errors::default();
        for (i, (_, _, obs)) in YEARS.iter().enumerate() {
            sap.add(
                arm["control"]["annual_transpiration_mm"][i]
                    .as_f64()
                    .ok_or("annual transpiration")?,
                *obs,
            );
        }
        scores[name]["sap_mm"] = sap.metrics()?;
    }
    Ok(
        json!({"protocol":"pue-water","weather_sha256":ecosim::checksum(WEATHER.as_bytes()),
        "source":"PLUMBER2 v1.0 CC BY 4.0, Limousin et al. (2008, 2009) Table 1 in each paper",
        "stated":{"canopy_mm_per_lai":{"small_store":0.05,"both":0.2,"scaled":0.05},"plot_period_rain_mm":1605.,
        "windows":windows().map(|(a,b)|[a.to_string(),b.to_string()])},
        "plots":plots,"annual":annual,"arms":arms,"scores":scores}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tower_rain_matches_archived_local_calendar() -> Result<()> {
        let raw = files("FR-Pue").unwrap().1;
        let mut days = csv::Reader::from_reader(raw.as_bytes())
            .into_records()
            .filter_map(|r| r.ok())
            .filter(|r| &r[0] >= "2003-01-01" && &r[0] < "2008-01-01");
        let weather = hours(WEATHER)?;
        assert_eq!(weather.len(), 43824);
        let mut included = 0;
        for day in weather.chunks(24) {
            let row = days.next().unwrap();
            let date = row[0].parse::<NaiveDate>()?;
            assert_eq!(
                date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                day[0].start + 3600
            );
            let rain = day.iter().map(|h| h.rain_mm).sum::<f64>();
            assert!((rain - row[5].parse::<f64>()?).abs() < 0.018);
            if windows()
                .iter()
                .any(|&(start, end)| date >= start && date <= end)
            {
                included += 1;
            }
        }
        assert!(days.next().is_none());
        assert_eq!(included, 768);
        Ok(())
    }
}
