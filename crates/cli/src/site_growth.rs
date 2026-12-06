//! Open-loop field comparison of the coupled engine with two temporal baselines.
pub(super) mod structure;
pub(super) mod transfer;
use chrono::{Datelike, Months, NaiveDate};
use ecosim::{Tick, checksum};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HEIGHT: &[u8] = include_bytes!("../../../data/sites/dois-vizinhos/height.csv");
pub(super) const RAIN: &[u8] = include_bytes!("../../../data/sites/dois-vizinhos/rain.csv");
const TEMPLATE: &[u8] = include_bytes!("../../../data/layered.json");
const SIZE: &[u8] = include_bytes!("../../../data/sites/dois-vizinhos/initial-size.json");
const CARBON_SOURCE: &str =
    "https://www.scielo.org.mx/pdf/bs/v97n1/2007-4476-bs-97-01-82.pdf#page=3";
const WOOD_DENSITY_KG_M3: f64 = 420.;
const CARBON_MASS_FRACTION: f64 = 0.4435;
const KG_PER_MOL_C: f64 = 0.012011;

const HEIGHT_SOURCE: &str = "https://doi.org/10.5902/1980509833351";
pub(super) const RAIN_SOURCE: &str = "https://riut.utfpr.edu.br/jspui/bitstream/1/29326/3/crescimentocarinianalegalisvariaveisclimaticas.pdf#page=32";

fn census(months: u32) -> NaiveDate {
    // Day of month was not reported. This protocol assigns first-of-month UTC.
    NaiveDate::from_ymd_opt(2010, 12, 1).unwrap() + Months::new(months)
}
fn midnight(date: NaiveDate) -> Tick {
    Tick(date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
}
fn heights(bytes: &[u8]) -> Result<BTreeMap<u32, f64>> {
    let mut csv = csv::Reader::from_reader(bytes);
    if csv
        .headers()?
        .iter()
        .ne(["months_after_planting", "mean_total_height_m"])
    {
        return Err("unexpected field census columns".into());
    }
    let mut values = BTreeMap::new();
    for record in csv.records() {
        let row = record?;
        let month = row[0].parse()?;
        let height: f64 = row[1].parse()?;
        if !height.is_finite() || height <= 0. || values.insert(month, height).is_some() {
            return Err("invalid or duplicate census".into());
        }
    }
    if values.keys().copied().ne([6, 12, 18, 24, 30, 36, 42]) {
        return Err("incomplete or unexpected field census".into());
    }
    Ok(values)
}

pub(super) fn monthly_rain(
    rain: &[u8],
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<(NaiveDate, NaiveDate, f64)>> {
    let mut csv = csv::Reader::from_reader(rain);
    if csv.headers()?.iter().ne(["month_start", "rain_mm"]) {
        return Err("unexpected monthly rainfall columns".into());
    }
    let mut next = start;
    let mut intervals = Vec::new();
    for record in csv.records() {
        let row = record?;
        let date = NaiveDate::parse_from_str(&row[0], "%Y-%m-%d")?;
        let mm: f64 = row[1].parse()?;
        if date != next || date.day() != 1 || date >= end || !mm.is_finite() || mm < 0. {
            return Err("invalid monthly rainfall or coverage".into());
        }
        next = date
            .checked_add_months(Months::new(1))
            .ok_or("rainfall date overflow")?;
        intervals.push((date, next, mm));
    }
    if next != end || intervals.is_empty() {
        return Err("monthly rainfall does not span the experiment".into());
    }
    Ok(intervals)
}

fn monthly_forcing(
    rain: &[u8],
    background: &Value,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<Value>> {
    Ok(monthly_rain(rain, start, end)?
        .into_iter()
        .map(|(date, next, mm)| {
            let mut f = background.clone();
            f["start"] = json!(midnight(date));
            f["end"] = json!(midnight(next));
            f["rain_m"] = json!(mm / 1000.);
            f
        })
        .collect())
}

fn scenario(initial_height: f64, rain: &[u8]) -> Result<Vec<u8>> {
    let assumptions: Value = serde_json::from_slice(TEMPLATE)?;
    let base = &assumptions["environment"];
    let weather = monthly_forcing(rain, &base["forcing"][0], census(30), census(42))?;
    // One reported 3 m by 2 m planting space, represented as an equal-area square.
    let width = 6_f64.sqrt();
    let stock = &assumptions["plants"][0];
    let size: Value = serde_json::from_slice(SIZE)?;
    if size["age_months"] != 30 {
        return Err("size projection must correspond to initial census".into());
    }
    let radius_m = size["mean_root_collar_diameter_cm"]
        .as_f64()
        .ok_or("missing collar diameter")?
        / 200.;
    let crown_m2 = size["mean_crown_projection_m2"]
        .as_f64()
        .ok_or("missing crown area")?;
    if radius_m <= 0. || crown_m2 <= 0. {
        return Err("positive tree dimensions required".into());
    }
    let stem_volume_m3 = std::f64::consts::PI * radius_m.powi(2) * initial_height / 3.;
    let stem_mol_c = stem_volume_m3 * WOOD_DENSITY_KG_M3 * CARBON_MASS_FRACTION / KG_PER_MOL_C;
    let doc = json!({
        "model": ecosim::living::MODEL, "step_seconds": assumptions["step_seconds"],
        "environment": {
            "schema":1, "model":ecosim::garden::MODEL,
            "site":{"latitude_deg":-(25. + 41./60. + 37./3600.),"longitude_deg":-(53. + 6./60. + 7./3600.)},
            "grid":{"rows":1,"columns":1,"width_m":width},
            "capacity_m":[base["capacity_m"][0]],"initial_water_m":[base["initial_water_m"][0]],
            "forcing_source":{
                "provider":"Lima (2020), UTFPR, Table 4",
                "station":"UTFPR campus weather station, Dois Vizinhos, Paraná",
                "source_url":RAIN_SOURCE, "projection_sha256":checksum(rain),
                "interval_support":"Published monthly station total used as a plot proxy. Within-month rain is distributed uniformly between first-of-month UTC boundaries. Gauge coverage and plot exposure are unverified.",
                "measured_variables":["rain_m"],
                "assumed_variables":["direct_normal_ppfd","diffuse_horizontal_ppfd","wind_east_m_s","wind_north_m_s"]
            },
            "forcing":weather
        },
        "plants":[{"id":1,"form":"tree","east_m":width/2., "north_m":width/2., "height_m":initial_height,
            "structural_mol_c":stem_mol_c,"reserve_mol_c":stock["reserve_mol_c"]}],
        "leaf_response":assumptions["leaf_response"],
        // Scenario assumption of one unit of leaf area per unit of crown projection.
        "leaf_m2_per_mol_structural_c":crown_m2 / stem_mol_c,
        "canopy_model":ecosim::living::CANOPY_MODEL,
        "water_m3_per_mol_gross_c":assumptions["water_m3_per_mol_gross_c"],
        "growth_fraction":assumptions["growth_fraction"],"events":[]
    });
    let mut bytes = serde_json::to_vec_pretty(&doc)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecosim::living::Run;

    #[test]
    fn initial_size_scales_with_height_and_preserves_crown_area() -> Result<()> {
        let base: Value = serde_json::from_slice(&scenario(4.65, RAIN)?)?;
        let stock = base["plants"][0]["structural_mol_c"].as_f64().unwrap();
        let leaf_ratio = base["leaf_m2_per_mol_structural_c"].as_f64().unwrap();
        // At fixed measured collar diameter, doubling the starting height doubles
        // the volume-based stock estimate. The measured crown area stays fixed.
        let taller: Value = serde_json::from_slice(&scenario(2. * 4.65, RAIN)?)?;
        assert!(
            (taller["plants"][0]["structural_mol_c"].as_f64().unwrap() - 2. * stock).abs() < 1e-10
        );
        let observation: Value = serde_json::from_slice(SIZE)?;
        assert!(
            (stock * leaf_ratio - observation["mean_crown_projection_m2"].as_f64().unwrap()).abs()
                < 1e-12
        );
        assert_eq!(base["canopy_model"], json!(ecosim::living::CANOPY_MODEL));
        Ok(())
    }

    #[test]
    fn forcing_requires_complete_ordered_months_and_finite_nonnegative_totals() {
        let start = NaiveDate::from_ymd_opt(2012, 2, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2012, 3, 1).unwrap();
        for body in [
            "",
            "2012-03-01,0",
            "2012-02-01,NaN",
            "2012-02-01,-1",
            "2012-02-02,1",
            "2012-02-01,1\n2012-02-01,1",
        ] {
            let csv = format!("month_start,rain_mm\n{body}");
            assert!(monthly_forcing(csv.as_bytes(), &json!({}), start, end).is_err());
        }
        let leap = monthly_forcing(
            b"month_start,rain_mm\n2012-02-01,7.5",
            &json!({}),
            start,
            end,
        )
        .unwrap();
        assert_eq!(
            leap[0]["end"].as_i64().unwrap() - leap[0]["start"].as_i64().unwrap(),
            29 * 86400
        );
        assert_eq!(leap[0]["rain_m"], 0.0075);
    }

    #[test]
    fn source_projections_and_unobstructed_plot_are_reproducible() -> Result<()> {
        assert_eq!(
            checksum(HEIGHT),
            "1cc77cca9835f25b89b5850d3ee7c595bfb5aa137a7499c29e87c5ce382447ab"
        );
        assert_eq!(
            checksum(RAIN),
            "be06f9e03307244a9a05a7455b5fe11bfd8663540cd5cd4ae369dff1a9774cd8"
        );
        assert_eq!(
            checksum(SIZE),
            "742b20f8fd99ffbac2c13d6f8af76fbcfc241ea9adf6973b5ba0a3734651f1de"
        );
        let bytes = scenario(heights(HEIGHT)?[&30], RAIN)?;
        assert_eq!(bytes, scenario(heights(HEIGHT)?[&30], RAIN)?);
        let run = Run::from_json(&bytes)?;
        let source = run
            .garden()
            .forcing_source()
            .ok_or("missing monthly rainfall provenance")?;
        assert_eq!(source.projection_sha256, checksum(RAIN));
        assert_eq!(source.source_url, RAIN_SOURCE);
        assert_eq!(source.measured_variables, ["rain_m"]);
        assert!(run.garden().wall().is_none());
        let frame = run
            .garden()
            .frame(Tick(run.garden().start().0 + 16 * 3600))?;
        assert!(frame.sun.up > 0.);
        assert_eq!(frame.shadowed, [false]);
        assert!((frame.horizontal_ppfd[0] - (120. + 700. * frame.sun.up)).abs() < 1e-10);
        Ok(())
    }
}
