//! Conditional radiation comparison and separate synthetic shadow transects.
use super::{Errors, Result, Value, crown::optical_column, json};
use ecosim::{
    Metres, Tick, checksum,
    living::{CrownSensor, Run},
    solar::Site,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f64::consts::PI};

pub(super) const DATA: &[u8] = include_bytes!("../../../../data/observations/gothenburg-shade.csv");
const SENSOR: f64 = 1.1;
const NOON: Tick = Tick(1718967600);
const SITE: Site = Site {
    latitude_deg: 57.7,
    longitude_deg: 11. + 58. / 60.,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Visit {
    tree: String,
    phase: String,
    height_m: f64,
    clear_m: f64,
    diameter_m: f64,
    n: usize,
    beam_pct: f64,
    total_pct: f64,
    open_beam_pct: f64,
}

impl Visit {
    fn plane(&self) -> f64 {
        (self.height_m + self.clear_m) * 0.5
    }
    // Extra transmitted percentage points if diffuse light bypasses the crown.
    fn gain(&self) -> f64 {
        (1. - self.open_beam_pct / 100.) * (100. - self.beam_pct)
    }
}

// Projected solid angle of the square foliage plane on a horizontal receiver.
// Integrate cos(theta) dOmega / pi at the midpoint of each patch.
fn blocked(width: f64, dz: f64, north: f64, divisions: u32) -> f64 {
    let step = width / f64::from(divisions);
    let coord = |i: u32| (f64::from(i) + 0.5) * step - width / 2.;
    let z2 = dz * dz;
    let mut sum = 0.;
    for i in 0..divisions {
        for j in 0..divisions {
            let r2 = z2 + coord(i).powi(2) + (coord(j) - north).powi(2);
            sum += z2 / (r2 * r2);
        }
    }
    sum * step * step / PI
}

// Fit one diffuse bypass fraction. Exclude every visit to the test tree.
fn training(rows: &[Visit], test: &Visit) -> Result<(f64, f64)> {
    let (mut xx, mut xy, mut mean, mut n) = (0., 0., 0., 0);
    for row in rows.iter().filter(|r| r.tree != test.tree) {
        xx += row.gain().powi(2);
        xy += row.gain() * (row.total_pct - row.beam_pct);
        if row.phase == test.phase {
            mean += row.total_pct;
            n += 1;
        }
    }
    if n == 0 || xx <= 0. {
        return Err("insufficient tree controls".into());
    }
    Ok(((xy / xx).clamp(0., 1.), mean / f64::from(n)))
}

fn field(rows: &[Visit]) -> Result<Value> {
    let mut scores = BTreeMap::<(&str, &str), Errors>::new();
    let mut visits = vec![];
    for row in rows {
        let (fitted, mean) = training(rows, row)?;
        let mut forecasts = json!({});
        let mut add = |key: &'static str, value: f64| {
            forecasts[key] = json!(value);
            for phase in ["all", &row.phase] {
                scores
                    .entry((phase, key))
                    .or_default()
                    .add(value, row.total_pct);
            }
        };
        add("phase_mean", mean);
        for (key, bypass) in [
            ("vertical", 0.),
            ("open", 1.),
            ("half", 0.5),
            ("calibrated", fitted),
        ] {
            add(key, row.beam_pct + row.gain() * bypass);
        }
        for (key, north) in [("center", 0.), ("north", 2.), ("edge", row.diameter_m / 2.)] {
            let covered = blocked(row.diameter_m, row.plane() - SENSOR, north, 64);
            add(key, row.beam_pct + row.gain() * (1. - covered));
        }
        visits.push(json!({"observed":row,"calibrated_bypass":fitted,"predicted_pct":forecasts}));
    }
    let mut metrics = json!({});
    for ((phase, key), errors) in scores {
        metrics[phase][key] = errors.metrics()?;
    }
    Ok(json!({"visits":visits,"scores":metrics}))
}

fn scene(row: &Visit, cells: u32, origin: &str) -> Result<Value> {
    let width = row.diameter_m;
    let plane = row.plane();
    let t = row.beam_pct / 100.;
    let mut s = optical_column(-t.ln() * width * width, 1., origin, plane)?;
    s["environment"]["site"] = json!(SITE);
    s["environment"]["grid"]["width_m"] = json!(32.);
    s["crown_light"]["grid"] = json!({"columns":cells,"rows":cells,"width_m":32./f64::from(cells)});
    s["crown_light"]["directional"] = json!(true);
    s["organ_allocation"]["one_sided_leaf_m2_per_crown_m2"] = json!(-t.ln());
    s["plants"][0]["east_m"] = json!(16.);
    s["plants"][0]["north_m"] = json!(12.);
    Ok(s)
}

pub(super) fn diffuse() -> Result<Value> {
    let mut scores = BTreeMap::<&str, Errors>::new();
    let mut visits = vec![];
    for record in csv::Reader::from_reader(DATA).deserialize::<Visit>() {
        let row = record?;
        let run = Run::from_json(&serde_json::to_vec(&scene(
            &row,
            32,
            "Conditional diffuse sky test",
        )?)?)?;
        let sky = run.diffuse_sky(Metres(16.), Metres(14.), Metres(SENSOR))?;
        let mix = |transmission: f64| {
            let b = row.open_beam_pct / 100.;
            b * row.beam_pct + (1. - b) * 100. * transmission
        };
        let reference = blocked(row.diameter_m, row.plane() - SENSOR, 2., 64);
        let mut predicted = json!({});
        for (key, y) in [
            ("vertical", row.beam_pct),
            ("half", row.beam_pct + 0.5 * row.gain()),
            ("integral", row.beam_pct + (1. - reference) * row.gain()),
            ("horizontal", mix(sky.horizontal)),
            ("spherical", mix(sky.spherical)),
        ] {
            scores.entry(key).or_default().add(y, row.total_pct);
            predicted[key] = json!(y);
        }
        visits.push(json!({"tree":row.tree,"phase":row.phase,"observed_pct":row.total_pct,"diffuse":sky,"predicted_pct":predicted}));
    }
    super::diffuse::summary(visits, scores)
}

// Deliberately synthetic time and offsets. Only the dimensions and beam opacity
// come from the study. Compare an exact point ray to the engine's optical pixels.
fn transect(row: &Visit, cells: u32, sensor: CrownSensor) -> Result<Value> {
    let sun = SITE.sun(NOON)?;
    let width = row.diameter_m;
    let plane = row.plane();
    let mut s = scene(row, cells, "Synthetic direct beam transect")?;
    let step = s["step_seconds"].as_i64().ok_or("missing step")?;
    let f = &mut s["environment"]["forcing"][0];
    f["start"] = json!(NOON.0 - step / 2);
    f["end"] = json!(NOON.0 - step / 2 + 3600);
    f["direct_normal_ppfd"] = json!(1.);
    f["diffuse_horizontal_ppfd"] = json!(0.);
    let run = Run::from_json(&serde_json::to_vec(&s)?)?;
    let b = row.open_beam_pct / 100.;
    s["environment"]["forcing"][0]["direct_normal_ppfd"] = json!(b / sun.up);
    s["environment"]["forcing"][0]["diffuse_horizontal_ppfd"] = json!(1. - b);
    let mixed_run = Run::from_json(&serde_json::to_vec(&s)?)?;
    let mut mixed = Errors::default();
    let shift = (plane - SENSOR) / sun.up;
    let mut vertical = Errors::default();
    let mut directional = Errors::default();
    let mut hits = 0;
    for i in -32..64 {
        let north = (f64::from(i) + 0.5) / 4.;
        let inside = |x: f64, y: f64| x.abs() < width / 2. && y.abs() < width / 2.;
        let ray = inside(shift * sun.east, north + shift * sun.north);
        hits += usize::from(ray);
        let expected = if ray { row.beam_pct } else { 100. };
        let p =
            run.crown_profile_with(Metres(16.), Metres(12. + north), &[Metres(SENSOR)], sensor)?;
        if (p.open_ppfd - sun.up).abs() > 1e-8 {
            return Err("unexpected direct beam".into());
        }
        directional.add(100. * p.readings[0].canopy_transmission, expected);
        let above = if inside(0., north) {
            row.beam_pct
        } else {
            100.
        };
        vertical.add(above, expected);
        let m = mixed_run.crown_profile_with(
            Metres(16.),
            Metres(12. + north),
            &[Metres(SENSOR)],
            sensor,
        )?;
        mixed.add(
            100. * m.readings[0].canopy_transmission,
            b * expected + (1. - b) * above,
        );
    }
    Ok(
        json!({"tree":row.tree,"pixel_m":32./f64::from(cells),"hits":hits,
        "mixed":mixed.metrics()?,"directional":directional.metrics()?,"vertical":vertical.metrics()?}),
    )
}

fn transects(rows: &[Visit], sensor: CrownSensor) -> Result<Vec<Value>> {
    let mut transects = vec![];
    for row in rows.iter().filter(|r| r.phase == "foliated") {
        for cells in [32, 128] {
            transects.push(transect(row, cells, sensor)?);
        }
    }
    Ok(transects)
}

pub(crate) fn point_transects() -> Result<Vec<Value>> {
    let rows = csv::Reader::from_reader(DATA)
        .deserialize::<Visit>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    transects(
        &rows,
        CrownSensor {
            point: true,
            omit: None,
        },
    )
}

pub(crate) fn report() -> Result<Value> {
    let rows = csv::Reader::from_reader(DATA)
        .deserialize::<Visit>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let transects = transects(&rows, CrownSensor::default())?;
    Ok(
        json!({"protocol":"tree-shade","source":"https://doi.org/10.1007/s00704-013-1000-3",
        "data_sha256":checksum(DATA),"units":"pp","field":field(&rows)?,
        "stated":{"sensor_m":SENSOR,"north_m":2.,"site":SITE,"synthetic_utc":NOON.0,
        "first_offset_m":-7.875,"last_offset_m":15.875,"step_m":0.25},"synthetic":transects}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_integral_converges_and_decreases_off_axis() {
        let center = blocked(10., 6., 0., 64);
        assert!(center > blocked(10., 6., 5., 64));
        assert!((center - blocked(10., 6., 0., 128)).abs() < 0.0001);
    }

    #[test]
    fn held_tree_totals_never_enter_its_fit() -> Result<()> {
        let mut rows = csv::Reader::from_reader(DATA)
            .deserialize::<Visit>()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let before = training(&rows, &rows[0])?;
        for r in rows.iter_mut().filter(|r| r.tree == "chestnut") {
            r.total_pct = 99.;
        }
        assert_eq!(before, training(&rows, &rows[0])?);
        Ok(())
    }
}
