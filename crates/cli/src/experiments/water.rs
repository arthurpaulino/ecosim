use super::*;
use ecosim::{Tick, garden::Garden};
pub(super) const DATA: &str =
    include_str!("../../../../data/observations/asheville-spring-2023.csv");
pub(super) const THICKNESS_M: f64 = 0.10;
pub(super) fn records(
    data: &str,
    dates: impl IntoIterator<Item = usize>,
) -> Result<Vec<(usize, f64, f64)>> {
    let mut dates = dates.into_iter();
    let mut records = Vec::new();
    for row in csv::Reader::from_reader(data.as_bytes()).records() {
        let row = row?;
        let rain: f64 = row[1].parse()?;
        let vwc: f64 = row[2].parse()?;
        let date = dates.next().ok_or("excess station rows")?;
        if row[0].parse::<usize>()? != date
            || !(0.0..=1.).contains(&vwc)
            || !rain.is_finite()
            || rain < 0.
        {
            return Err("missing, invalid or nonconsecutive NOAA observation".into());
        }
        records.push((date, rain, vwc));
    }
    if dates.next().is_some() {
        return Err("incomplete NOAA time window".into());
    }
    Ok(records)
}
pub(super) fn spring() -> Result<Vec<(usize, f64, f64)>> {
    records(DATA, (20230401..=20230430).chain(20230501..=20230531))
}
pub(super) fn evaluate() -> Result<Value> {
    let records = spring()?;
    let capacity = records[..30].iter().map(|r| r.2).fold(0., f64::max);
    let initial = records[29].2;
    // Midnight May 1, local standard time (UTC−5). Radiation and wind are
    // unused by the rain-only storage calculation; no values are inferred for them.
    let start = 1682917200;
    let forcing:Vec<_>=records[30..].iter().enumerate().map(|(i,r)|{
        let t=start+i as i64*86400;
        json!({"start":t,"end":t+86400,"rain_m":r.1/1000.,"direct_normal_ppfd":0.,"diffuse_horizontal_ppfd":0.,"wind_east_m_s":0.,"wind_north_m_s":0.})
    }).collect();
    let input = json!({"schema":1,"model":ecosim::garden::MODEL,"site":{"latitude_deg":35.49,"longitude_deg":-82.61},
        "grid":{"rows":1,"columns":1,"width_m":1.},"wall":{"west_m":0.,"east_m":1.,"height_m":1.,"north_m":2.},
        "initial_water_m":[initial*THICKNESS_M],"capacity_m":[capacity*THICKNESS_M],"forcing":forcing});
    let garden = Garden::from_json(&serde_json::to_vec(&input)?)?;
    let mut model = Errors::default();
    let mut persistence = Errors::default();
    let mut fixed = Errors::default();
    let mut previous = initial;
    let mut pairs = Vec::new();
    for (day, &(date, rain, observed)) in records[30..].iter().enumerate() {
        let day_start = start + day as i64 * 86400;
        let mut sum = 0.;
        for hour in 0..24 {
            sum += garden
                .frame(Tick(day_start + hour * 3600 + 1800))?
                .water_depth_m[0]
                .0
                / THICKNESS_M;
        }
        let predicted = sum / 24.;
        model.add(predicted, observed);
        persistence.add(previous, observed);
        fixed.add(initial, observed);
        pairs.push(json!({"date_local":date,"rain_mm":rain,"observed":observed,"predicted":predicted,"persistence":previous}));
        previous = observed;
    }
    Ok(
        json!({"source":"NOAA USCRN station 53877","projection_sha256":ecosim::checksum(DATA.as_bytes()),
        "units":"m³/m³","training_month":"2023-04","test_month":"2023-05","bucket_capacity_vwc_proxy":capacity,
        "initial_vwc":initial,"assumed_layer_m":THICKNESS_M,"rain_bucket_metrics":model.metrics()?,
        "previous_day_metrics":persistence.metrics()?,"fixed_origin_metrics":fixed.metrics()?,"pairs":pairs}),
    )
}
