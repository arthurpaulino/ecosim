//! Paired soil-input experiment. Estimated net precipitation bypasses interception.
pub(crate) mod bio_accuracy;
pub(crate) mod coupling;
pub(crate) mod leaves;
pub(crate) mod recovery;
use super::*;
use serde::Serialize;

// Limousin et al. (2009), Table 1, aligned with YEARS. Control and dry net
// precipitation (estimated) followed by dry-plot transpiration (sap flow).
const INPUTS: [(f64, f64, f64); 4] = [
    (781., 553., 322.),
    (671., 475., 270.),
    (774., 550., 243.),
    (509., 360., 330.),
];
const SITE_AVAILABLE_MM: f64 = 150.;
const LOW_G1: f64 = 2.35;
const WARM_UP_NET: f64 = 0.80;
const DRY_SHARE: f64 = 0.71;

fn forcing_hours(dry: bool) -> Result<Vec<Hour>> {
    let mut weather = hours(WEATHER)?;
    let start = year_start(2003);
    let index = |year| ((year_start(year) - start) / 3600) as usize;
    if weather.len() != index(2008) || weather[0].start != start - 3600 {
        return Err("unexpected FR-Pue local time range".into());
    }
    // Warm-up estimates only. Gutters were installed during March 2003.
    for (i, h) in weather[..index(2004)].iter_mut().enumerate() {
        h.rain_mm *= WARM_UP_NET;
        if dry && i >= (31 + 28) * 24 {
            h.rain_mm *= DRY_SHARE;
        }
    }
    for ((year, _, _), (control, excluded, _)) in YEARS.into_iter().zip(INPUTS) {
        let slice = &mut weather[index(year)..index(year + 1)];
        let sum = slice.iter().map(|h| h.rain_mm).sum::<f64>();
        if sum <= 0. {
            return Err("missing tower rain".into());
        }
        let target = if dry { excluded } else { control };
        for h in slice {
            h.rain_mm *= target / sum;
        }
    }
    Ok(weather)
}

fn configure(scene: &mut Value, site_store: bool, g1: f64) -> f64 {
    let wilt = WaterEnergyPhysiology::default().wilting_capacity_fraction;
    let surface = FIELD_CAPACITY * SURFACE_M;
    // Preserve surface evaporation capacity and root shares. Change only
    // lower-layer storage and initialize at the same fraction of capacity.
    let lower = if site_store {
        SITE_AVAILABLE_MM / 1000. / (1. - wilt) - surface
    } else {
        FIELD_CAPACITY * LOWER_M
    };
    let layer = &mut scene["soil_profile"]["lower"][0];
    layer["capacity_m"] = json!([lower]);
    layer["initial_water_m"] = json!([lower * 0.5]);
    scene["water_energy_physiology"]["medlyn_g1_kpa_sqrt"] = json!(g1);
    (surface + lower) * (1. - wilt) * 1000.
}

#[derive(Serialize)]
struct Annual {
    year: i32,
    net_mm: f64,
    transpiration_mm: f64,
    soil_evaporation_mm: f64,
    drainage_mm: f64,
    storage_change_mm: f64,
    residual_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    gross_mol_c_m2: Option<f64>,
}

fn simulate(
    scene: &Value,
    offset: i64,
    dry: bool,
    schedule: Option<&leaves::Schedule>,
) -> Result<Vec<Annual>> {
    observe_years(scene, offset, dry, schedule.is_some(), |r, y| {
        if let Some(s) = schedule {
            s.check(r, y)?;
        }
        Ok(())
    })
}

fn observe_years(
    scene: &Value,
    offset: i64,
    dry: bool,
    track_carbon: bool,
    mut observe: impl FnMut(&mut Run, i32) -> Result<()>,
) -> Result<Vec<Annual>> {
    let mut run = Run::from_json(&serde_json::to_vec(scene)?)?;
    observe(&mut run, 2003)?;
    run.seek(Tick(year_start(2004) - offset))?;
    let mut annual = vec![];
    for ((year, _, _), (control, excluded, _)) in YEARS.into_iter().zip(INPUTS) {
        let initial = cumulative(&run);
        let rain = run.state().budget.rain_m3;
        let opening = inventory_mm(&run);
        let carbon = run.state().budget.assimilation_mol_c;
        observe(&mut run, year)?;
        run.seek(Tick(year_start(year + 1) - offset))?;
        let b = &run.state().budget;
        let net_mm = (b.rain_m3 - rain) * 1000. / CELL_M.powi(2);
        let target = if dry { excluded } else { control };
        let storage_change_mm = inventory_mm(&run) - opening;
        let end = cumulative(&run);
        let [
            transpiration_mm,
            soil_evaporation_mm,
            canopy,
            film,
            drainage_mm,
        ] = std::array::from_fn(|i| end[i] - initial[i]);
        let residual_mm =
            net_mm - transpiration_mm - soil_evaporation_mm - drainage_mm - storage_change_mm;
        if !residual_mm.is_finite()
            || residual_mm.abs() > 1e-6
            || (net_mm - target).abs() > 1e-6
            || canopy != 0.
            || film != 0.
            || b.carbon_residual_mol_c.abs() > 1e-6
            || b.water_residual_m3.abs() > 1e-6
        {
            return Err("invalid drought input or balance".into());
        }
        annual.push(Annual {
            year,
            net_mm,
            transpiration_mm,
            soil_evaporation_mm,
            drainage_mm,
            storage_change_mm,
            residual_mm,
            gross_mol_c_m2: track_carbon
                .then_some((b.assimilation_mol_c - carbon) / CELL_M.powi(2)),
        });
    }
    Ok(annual)
}

fn paired_scores(c: &[Annual], d: &[Annual]) -> Result<(Vec<f64>, Value)> {
    let mut scores = Scores::new();
    let mut reductions = vec![];
    for (i, (a, b)) in c.iter().zip(d).enumerate() {
        let tc = a.transpiration_mm;
        let td = b.transpiration_mm;
        let obs = YEARS[i].2;
        let dry_obs = INPUTS[i].2;
        reductions.push(tc - td);
        for (key, x, y) in [
            ("control", tc, obs),
            ("dry", td, dry_obs),
            ("reduction", tc - td, obs - dry_obs),
        ] {
            scores.entry(key.into()).or_default().add(x, y);
        }
    }

    Ok((reductions, metrics(&scores)?))
}

pub(crate) fn report() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("FR-Pue missing")?;
    let lai = PLOTS[0].1;
    let mut control = scenario(&site, &forcing_hours(false)?, lai);
    let mut dry = scenario(&site, &forcing_hours(true)?, lai);
    let default_g1 = WaterEnergyPhysiology::default().medlyn_g1_kpa_sqrt;
    let mut arms = json!({});
    let mut observations = vec![];
    let mut unchanged = Errors::default();
    let mut proportional = Errors::default();
    for ((year, _, c), (nc, nd, d)) in YEARS.into_iter().zip(INPUTS) {
        observations.push(json!({"year":year,"control_net_mm":nc,"dry_net_mm":nd,"control_mm":c,"dry_mm":d,"reduction_mm":c-d}));
        unchanged.add(0., c - d);
        proportional.add(c * (1. - nd / nc), c - d);
    }
    for (name, site_store, g1) in [
        ("generic", false, default_g1),
        ("low_g1", false, LOW_G1),
        ("site", true, default_g1),
        ("combined", true, LOW_G1),
    ] {
        let available = configure(&mut control, site_store, g1);
        configure(&mut dry, site_store, g1);
        let c = simulate(&control, site.utc_offset_s, false, None)?;
        let d = simulate(&dry, site.utc_offset_s, true, None)?;
        let (reductions, scores) = paired_scores(&c, &d)?;
        arms[name] = json!({"stated":{"available_mm":available,"g1":g1},"control":c,"dry":d,"reduction_mm":reductions,"scores":scores});
    }
    Ok(
        json!({"protocol":"pue-drought","weather_sha256":ecosim::checksum(WEATHER.as_bytes()),
        "source":"PLUMBER2 v1.0 CC BY 4.0, Limousin et al. (2009) Table 1, CEFE site water reserve",
        "stated":{"lai":lai,"warm_up_net_fraction":WARM_UP_NET,"warm_up_dry_share":DRY_SHARE},
        "observations":observations,"arms":arms,"reduction_rivals":{"no_change":unchanged.metrics()?,"observed_control_scaled":proportional.metrics()?}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_inputs_preserve_storm_timing_and_march_start() -> Result<()> {
        let c = forcing_hours(false)?;
        let d = forcing_hours(true)?;
        for (i, (a, b)) in c.iter().zip(d).enumerate() {
            assert_eq!(a.start, b.start);
            assert_eq!(a.rain_mm > 0., b.rain_mm > 0.);
            if i < 365 * 24 {
                let share = if i < 59 * 24 { 1. } else { DRY_SHARE };
                assert_eq!(a.rain_mm * share, b.rain_mm);
            }
        }
        Ok(())
    }
    #[test]
    fn storage_choice_is_order_independent() -> Result<()> {
        let site = sites()?.into_iter().find(|s| s.code == "FR-Pue").unwrap();
        let mut scene = scenario(&site, &forcing_hours(false)?[..24], 3.1);
        let original = scene.clone();
        assert!((configure(&mut scene, true, LOW_G1) - 150.).abs() < 1e-9);
        assert_eq!(scene["environment"], original["environment"]);
        assert!(
            (configure(
                &mut scene,
                false,
                WaterEnergyPhysiology::default().medlyn_g1_kpa_sqrt
            ) - 412.5)
                .abs()
                < 1e-9
        );
        assert_eq!(scene, original);
        Ok(())
    }
}
