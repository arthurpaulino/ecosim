//! July 2026 forecast through the public living timeline, with all calibration frozen.
use super::*;
pub(in crate::experiments) mod seasonal;
use ecosim::{Tick, living::Run};
const DATA: &[u8] =
    include_bytes!("../../../../../../../../data/observations/uscrn-regional-july-2026.csv");
#[derive(Deserialize)]
struct Observation {
    wban: String,
    date_local: u32,
    longitude_deg: f64,
    latitude_deg: f64,
    rain_mm: f64,
    vwc_5cm: f64,
}
fn load(bytes: &[u8], calendar: &[u32]) -> Result<BTreeMap<String, Vec<Observation>>> {
    let mut out: BTreeMap<String, Vec<Observation>> = BTreeMap::new();
    for row in csv::Reader::from_reader(bytes).deserialize::<Observation>() {
        let r = row?;
        if !ADDITIONAL_SITES
            .iter()
            .chain(&SITES)
            .any(|(id, _)| *id == r.wban)
            || !(r.vwc_5cm == -99. || (0. ..=1.).contains(&r.vwc_5cm))
            || !(r.rain_mm == -9999. || r.rain_mm.is_finite() && r.rain_mm >= 0.)
        {
            return Err("invalid station projection".into());
        }
        out.entry(r.wban.clone()).or_default().push(r);
    }
    for s in out.values_mut() {
        s.sort_by_key(|r| r.date_local);
        if !s.iter().map(|r| r.date_local).eq(calendar.iter().copied())
            || s.iter().any(|r| {
                r.latitude_deg != s[0].latitude_deg || r.longitude_deg != s[0].longitude_deg
            })
        {
            return Err("incomplete calendar or changing location".into());
        }
    }
    if out.len() != 8 {
        return Err("incomplete station roster".into());
    }
    Ok(out)
}
fn scenario(
    site: &[Observation],
    f: Calibration,
    station: &str,
    projection: &str,
) -> Result<Value> {
    // Eastern local standard midnight, independent of civil daylight saving time.
    let first = NaiveDate::parse_from_str(&site[1].date_local.to_string(), "%Y%m%d")?
        .and_hms_opt(5, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let forcing=site[1..].iter().enumerate().map(|(i,d)|{
        let start=first+i as i64*86400;
        json!({"start":start,"end":start+86400,"rain_m":d.rain_mm/1000.,"direct_normal_ppfd":0,"diffuse_horizontal_ppfd":0,"wind_east_m_s":0,"wind_north_m_s":0})
    }).collect::<Vec<_>>();
    let mut s: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    let initial = site[0].vwc_5cm;
    s["step_seconds"] = json!(1800);
    s["plants"] = json!([]);
    s["events"] = json!([]);
    s["surface_recession"] = json!({"model":ecosim::living::SURFACE_MODEL,"lower_water_m":f.lower*THICKNESS_M,
        "tau_seconds":f.tau_days()*86400.,"rain_fraction":f.rain_fraction,"provenance":format!("USCRN {station} daily01. Spring 2023 storage and rain partition, June 2024–25 constant recession, forecast from {}. Initial moisture is the prior daily 5 cm mean applied uniformly to a 0.10 m layer. Training table SHA-256 {}. Projection SHA-256 {projection}",site[1].date_local, ecosim::checksum(FROZEN))});
    let weather_source = ecosim::weather::ForcingSource {
        provider: "NOAA NCEI USCRN daily01".into(),
        station: format!("{station}, WBAN {}", site[0].wban),
        source_url: format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2026/CRND0103-2026-{station}.txt"),
        projection_sha256: projection.into(),
        station_import: None,
        interval_support: "Total precipitation over the local standard day. The scenario spreads this total uniformly across the day. Wind and PPFD are prescribed as zero on this bare plot.".into(),
        measured_variables: vec!["rain_m".into()],
        assumed_variables: ["wind_east_m_s","wind_north_m_s","direct_normal_ppfd","diffuse_horizontal_ppfd"].map(String::from).to_vec(),
    };
    s["environment"] = json!({"schema":1,"model":ecosim::garden::MODEL,"site":{"longitude_deg":site[0].longitude_deg,"latitude_deg":site[0].latitude_deg},
        "forcing_source":weather_source,"grid":{"columns":1,"rows":1,"width_m":1},"wall":null,"capacity_m":[f.capacity.max(initial)*THICKNESS_M],"initial_water_m":[initial*THICKNESS_M],"forcing":forcing});
    Ok(s)
}
fn evaluate(input: &Value, site: &[Observation], f: Calibration) -> Result<Value> {
    let mut bytes = serde_json::to_vec_pretty(input)?;
    bytes.push(b'\n');
    let mut run = Run::from_json(&bytes)?;
    let initial = site[0].vwc_5cm;
    let (mut standalone, mut partition_only) = f.columns(initial)?;
    let mut full = SurfaceColumn::new(
        Metres(initial * THICKNESS_M),
        Metres(f.capacity.max(initial) * THICKNESS_M),
        None,
    )?;
    let mut rows = vec![];
    let mut errors: [Errors; 4] = Default::default();
    let mut max_difference = 0f64;
    let mut at = run.state().at.0;
    for day in &site[1..] {
        let mut sum = 0.;
        for _ in 0..24 {
            at += 1800;
            sum += run.seek(Tick(at))?.soil_m3[0] / THICKNESS_M;
            at += 1800;
            run.seek(Tick(at))?;
        }
        let pred = sum / 24.;
        let rain = day.rain_mm / 1000.;
        let reference = station_day(&mut standalone, rain)?;
        let wet = station_day(&mut full, rain)?;
        let admitted_only = station_day(&mut partition_only, rain)?;
        max_difference = max_difference.max((pred - reference).abs());
        let observed = (day.vwc_5cm >= 0.).then_some(day.vwc_5cm);
        if let Some(o) = observed {
            for (e, v) in errors.iter_mut().zip([pred, initial, wet, admitted_only]) {
                e.add(v, o);
            }
        }
        rows.push(json!({"date_local":day.date_local,"rain_mm":day.rain_mm,"observed":observed,"living":pred,"standalone":reference,"fixed_initial":initial,"full_rain_only":wet,"admitted_rain_only":admitted_only}));
    }
    if max_difference > 1e-12 {
        return Err("living water trajectory differs from standalone on bare plot".into());
    }
    let [model, fixed, full, admitted] = errors;
    Ok(
        json!({"scores":{"model":model.metrics()?,"fixed_initial":fixed.metrics()?,"full_rain_only":full.metrics()?,"admitted_rain_only":admitted.metrics()?},"days":rows,
        "max_standalone_difference":max_difference,"scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?,"state_sha256":run.state().hash()?,"budget":run.state().budget}),
    )
}
pub(in crate::experiments) fn report(export: Option<&str>) -> Result<Value> {
    with_fits(export, &frozen()?)
}
pub(in crate::experiments) fn with_fits(export: Option<&str>, fits: &Training) -> Result<Value> {
    let data = load(
        DATA,
        &std::iter::once(20260630)
            .chain(20260701..=20260731)
            .collect::<Vec<_>>(),
    )?;
    let mut rows = vec![];
    let mut signs = [0u32; 3];
    let mut wins = 0;
    for &(id, name) in ADDITIONAL_SITES.iter().chain(&SITES) {
        let fit = fits.station(id)?;
        if export.is_some_and(|wanted| wanted != id) {
            continue;
        }
        let site = &data[id];
        let missing: Vec<_> = site[1..]
            .iter()
            .filter(|d| d.rain_mm < 0.)
            .map(|d| d.date_local)
            .collect();
        let targets: Vec<_> = site[1..]
            .iter()
            .filter(|d| d.vwc_5cm < 0.)
            .map(|d| d.date_local)
            .collect();
        let mut row = json!({"station":name,"wban":id,"missing_rain_dates":missing,"missing_target_dates":targets,"initial_vwc":(site[0].vwc_5cm>=0.).then_some(site[0].vwc_5cm),
            "source":format!("https://www.ncei.noaa.gov/pub/data/uscrn/products/daily01/2026/CRND0103-2026-{}.txt",name),"result":null});
        if let Some(f) = fit.living(fits.asheville)
            && site[0].vwc_5cm >= 0.
            && missing.is_empty()
            && targets.len() < 31
        {
            let input = scenario(site, f, name, &ecosim::checksum(DATA))?;
            if export == Some(id) {
                return Ok(input);
            }
            let result = evaluate(&input, site, f)?;
            let scores = &result["scores"];
            let bias = scores["model"]["bias"].as_f64().ok_or("missing bias")?;
            let rmse = |k: &str| scores[k]["rmse"].as_f64().ok_or("missing RMSE");
            signs[if bias > 0. {
                0
            } else if bias < 0. {
                1
            } else {
                2
            }] += 1;
            wins += u32::from(
                rmse("model")? < rmse("fixed_initial")? && rmse("model")? < rmse("full_rain_only")?,
            );
            row["result"] = result;
        }
        rows.push(row);
    }
    if export.is_some() {
        return Err("unknown or unscored station for July simulation".into());
    }
    Ok(
        json!({"protocol":"uscrn-living-july","evaluation":"June 30 initialization, July 1–31 target, no target updates. Same stations as prior June test. Bare one-cell observation model.",
        "units":"m³/m³","site_mean_high_low_equal":signs,"beats_both_fixed_origin":wins,"stations":rows,"projection_sha256":ecosim::checksum(DATA),
        "calibration_table_sha256":ecosim::checksum(FROZEN),"calibration_sha256":ecosim::checksum(include_bytes!("../summer.rs")),"evaluation_sha256":ecosim::checksum(include_bytes!("july.rs"))}),
    )
}
