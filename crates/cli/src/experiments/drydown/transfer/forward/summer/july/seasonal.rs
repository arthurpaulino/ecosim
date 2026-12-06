//! Transfer the frozen summer calibration across months with explicitly dated rain gaps.
use super::*;
const AUTUMN: &[u8] =
    include_bytes!("../../../../../../../../../data/observations/uscrn-regional-aug-oct-2026.csv");
#[derive(Default)]
struct Scores {
    model: Errors,
    initial: Errors,
    wet: Errors,
}
impl Scores {
    fn add(&mut self, day: &Value, observation: f64) -> Result<()> {
        let number = |key: &str| day[key].as_f64().ok_or("missing daily prediction");
        self.model.add(number("living")?, observation);
        self.initial.add(number("fixed_initial")?, observation);
        self.wet.add(number("full_rain_only")?, observation);
        Ok(())
    }
    fn metrics(&self) -> Result<Value> {
        Ok(
            json!({"model":self.model.metrics()?,"fixed_initial":self.initial.metrics()?,"full_rain_only":self.wet.metrics()?}),
        )
    }
}

/// Each range includes the observed initialization row and one or more known-rain days.
/// A gap breaks the trajectory even when the gap day's own moisture observation is usable.
fn segments(days: &[Observation]) -> Vec<std::ops::Range<usize>> {
    let mut spans = vec![];
    let mut i = 1;
    while i < days.len() {
        if days[i - 1].vwc_5cm < 0. || days[i].rain_mm < 0. {
            i += 1;
            continue;
        }
        let start = i - 1;
        while i < days.len() && days[i].rain_mm >= 0. {
            i += 1;
        }
        spans.push(start..i);
    }
    spans
}
#[derive(Default)]
struct Summary {
    high: u32,
    low: u32,
    equal: u32,
    beats_both: u32,
}
impl Summary {
    fn observe(&mut self, s: &Value) -> Result<()> {
        let bias = s["model"]["bias"].as_f64().ok_or("missing site bias")?;
        self.high += u32::from(bias > 0.);
        self.low += u32::from(bias < 0.);
        self.equal += u32::from(bias == 0.);
        let rmse = |key: &str| s[key]["rmse"].as_f64().ok_or("missing site RMSE");
        self.beats_both += u32::from(
            rmse("model")? < rmse("fixed_initial")? && rmse("model")? < rmse("full_rain_only")?,
        );
        Ok(())
    }
    fn json(&self) -> Value {
        json!({"scored":self.high+self.low+self.equal,"mean_high":self.high,"mean_low":self.low,"mean_exact":self.equal,"beats_both":self.beats_both})
    }
}
pub(in crate::experiments) fn report() -> Result<Value> {
    with_fits(&frozen()?)
}
pub(in crate::experiments) fn with_fits(fits: &Training) -> Result<Value> {
    let calendar = std::iter::once(20260731)
        .chain(20260801..=20260831)
        .chain(20260901..=20260930)
        .chain(20261001..=20261031)
        .collect::<Vec<_>>();
    let source = load(AUTUMN, &calendar)?;
    let hash = ecosim::checksum(AUTUMN);
    let mut stations = vec![];
    let mut full_sites = Summary::default();
    let mut segmented_sites = Summary::default();
    let mut full_months = Summary::default();
    let mut segmented_months = Summary::default();
    for &(id, name) in ADDITIONAL_SITES.iter().chain(&SITES) {
        let fit = fits.station(id)?;
        let series = &source[id];
        let Some(f) = fit.living(fits.asheville) else {
            stations.push(json!({"station":name,"wban":id,"status":"unavailable training fit"}));
            continue;
        };
        let mut whole = Scores::default();
        let mut all = Scores::default();
        let mut by_lead: [Scores; 3] = Default::default();
        let mut months = vec![];
        for (start, end) in [(0, 32), (31, 62), (61, 93)] {
            let days = &series[start..end];
            let mut runs = vec![];
            let mut month_scores = Scores::default();
            let spans = segments(days);
            let full = spans.len() == 1 && spans[0] == (0..days.len());
            let mut issued = std::collections::BTreeSet::new();
            for span in spans {
                let segment = &days[span];
                if segment[1..].iter().all(|r| r.vwc_5cm < 0.) {
                    continue;
                }
                let input = scenario(segment, f, name, &hash)?;
                let run = evaluate(&input, segment, f)?;
                for (i, d) in run["days"]
                    .as_array()
                    .ok_or("missing segment")?
                    .iter()
                    .enumerate()
                {
                    issued.insert(segment[i + 1].date_local);
                    if let Some(o) = d["observed"].as_f64() {
                        month_scores.add(d, o)?;
                        all.add(d, o)?;
                        if full {
                            whole.add(d, o)?;
                        }
                        by_lead[if i < 7 {
                            0
                        } else if i < 14 {
                            1
                        } else {
                            2
                        }]
                        .add(d, o)?;
                    }
                }
                runs.push(json!({"initialization":segment[0].date_local,"initial_vwc":segment[0].vwc_5cm,"run":run}));
            }
            let metrics = month_scores.metrics().ok();
            if let Some(m) = &metrics {
                segmented_months.observe(m)?;
                if full {
                    full_months.observe(m)?;
                }
            }
            months.push(json!({"month":days[1].date_local/100,"full_month":full,"scores":metrics,"segments":runs,
                "unforecast_dates":days[1..].iter().filter(|r|!issued.contains(&r.date_local)).map(|r|r.date_local).collect::<Vec<_>>(),
                "missing_rain_dates":days[1..].iter().filter(|r|r.rain_mm<0.).map(|r|r.date_local).collect::<Vec<_>>(),
                "missing_moisture_dates_including_origin":days.iter().filter(|r|r.vwc_5cm<0.).map(|r|r.date_local).collect::<Vec<_>>()}));
        }
        let full = whole.metrics().ok();
        let segments = all.metrics().ok();
        if let Some(m) = &full {
            full_sites.observe(m)?;
        }
        if let Some(m) = &segments {
            segmented_sites.observe(m)?;
        }
        stations.push(json!({"station":name,"wban":id,"source":format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2026/CRND0103-2026-{}.txt",name),
            "full_months":full,"all_segments":segments,"leads_1_7_8_14_15_plus":by_lead.map(|s|s.metrics().ok()),"months":months}));
    }
    Ok(
        json!({"protocol":"uscrn-living-aug-oct","units":"m³/m³","input_sha256":hash,
        "full_month_sites":full_sites.json(),"all_segment_sites":segmented_sites.json(),"full_site_months":full_months.json(),"segmented_site_months":segmented_months.json(),"stations":stations,
        "scorer_sha256":ecosim::checksum(include_bytes!("seasonal.rs")),"living_driver_sha256":ecosim::checksum(include_bytes!("../july.rs")),
        "calibration_table_sha256":ecosim::checksum(FROZEN),"training_sha256":ecosim::checksum(include_bytes!("../../summer.rs"))}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_rain_requires_fresh_initialization_and_missing_targets_do_not_interrupt() {
        let d = |rain_mm, vwc_5cm| Observation {
            wban: "test".into(),
            date_local: 0,
            longitude_deg: 0.,
            latitude_deg: 0.,
            rain_mm,
            vwc_5cm,
        };
        let s = [
            d(0., 0.1),
            d(0., -99.),
            d(0., 0.2),
            d(-9999., -99.),
            d(1., -99.),
            d(0., 0.1),
            d(2., 0.2),
            d(-9999., 0.3),
            d(0., 0.4),
        ];
        assert_eq!(segments(&s), [0..3, 5..7, 7..9]);
    }
}
