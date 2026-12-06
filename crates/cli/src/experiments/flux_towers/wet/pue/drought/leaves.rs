//! Paired sensitivity tests with the same soil and net water inputs as pue-drought.
use super::*;
use chrono::{Datelike, Months};

const MINIMUM_PROXY: f64 = 0.00384;
const LOWER_CAPACITY: f64 = 12.;

#[derive(Clone, Serialize)]
pub(super) struct Schedule {
    pub(super) starts: Vec<i64>,
    pub(super) lai: Vec<f64>,
}
impl Schedule {
    pub(super) fn measured(raw: &str, offset: i64) -> Result<Self> {
        let daily = tower(raw)?;
        let mut starts = vec![];
        let mut lai = vec![];
        for year in 2003..=2007 {
            for month in 1..=12 {
                let date = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
                let days = (date + Months::new(1) - date).num_days();
                let mut sum = 0.;
                let mut count = 0;
                for d in daily.iter().filter(|d| d.year == year && d.month == month) {
                    if !d.lai.is_finite()
                        || d.lai < LEAFLESS_LAI
                        || d.day_of_year != i64::from(date.ordinal0()) + count
                    {
                        return Err("invalid daily leaf area or date".into());
                    }
                    sum += d.lai;
                    count += 1;
                }
                if count != days {
                    return Err("incomplete leaf month".into());
                }
                starts.push(date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() - offset);
                lai.push(sum / days as f64);
            }
        }
        Ok(Self { starts, lai })
    }
    // Day-weighted annual means keep leap years and short months aligned.
    pub(super) fn transform(&self, annual: bool, normalize: bool, offset: i64) -> Self {
        let mut out = self.clone();
        for year in 0..5 {
            let range = year * 12..year * 12 + 12;
            let stop = year_start(2004 + year as i32) - offset;
            let mean = range
                .clone()
                .map(|m| {
                    let end = self.starts.get(m + 1).copied().unwrap_or(stop);
                    self.lai[m] * (end - self.starts[m]) as f64
                })
                .sum::<f64>()
                / (stop - self.starts[range.start]) as f64;
            for m in range {
                let level = if normalize { PLOTS[0].1 } else { mean };
                out.lai[m] = if annual {
                    level
                } else {
                    self.lai[m] * level / mean
                };
            }
        }
        out
    }
    pub(super) fn check(&self, run: &mut Run, year: i32) -> Result<()> {
        let first = (year - 2003) as usize * 12;
        for i in first..first + 12 {
            let state = run.seek(Tick(self.starts[i] + 3600))?;
            if (state.plants[0].leaf_area_m2 / CELL_M.powi(2) - self.lai[i]).abs() > 1e-8 {
                return Err(format!("canopy missed leaf target at month {i}").into());
            }
        }
        Ok(())
    }
}

pub(super) fn install(scene: &mut Value, site: &Site, s: &Schedule, g0: f64, capacity: f64) {
    let mut events = vec![];
    let plant = monthly_plant(
        1,
        &s.lai,
        site.canopy_height_m,
        [SURFACE_ROOT_PARTS, LOWER_ROOT_PARTS, 0],
        &s.starts,
        &mut events,
    );
    scene["plants"] = json!([plant]);
    scene["events"] = json!(events);
    scene["water_energy_physiology"]["medlyn_g0_mol_m2_s"] = json!(g0);
    scene["leaf_response"]["gross_capacity_umol_co2_m2_s"] = json!(capacity);
}

pub(crate) fn report() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("missing site")?;
    let daily = files(&site.code).ok_or("daily LAI missing")?.1;
    let offset = site.utc_offset_s;
    let monthly = Schedule::measured(daily, offset)?;
    let fixed = monthly.transform(true, true, offset);
    let normalized = monthly.transform(false, true, offset);
    let annual = monthly.transform(true, false, offset);
    let mut scenes = vec![];
    for dry in [false, true] {
        let mut scene = scenario(&site, &forcing_hours(dry)?, PLOTS[0].1);
        configure(&mut scene, true, LOW_G1);
        scene["model"] = json!("living-garden");
        scene
            .as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        scene["organ_allocation"] = tower_allocation();
        scenes.push(scene);
    }
    let default_g0 = WaterEnergyPhysiology::default().medlyn_g0_mol_m2_s;
    let capacity = scenes[0]["leaf_response"]["gross_capacity_umol_co2_m2_s"]
        .as_f64()
        .ok_or("missing leaf capacity")?;
    // Mean oak LAI from litterfall and leaf life span, Limousin et al. (2009), p. 2171.
    let mut oak = fixed.clone();
    oak.lai.fill(1.89);
    let mut excluded = oak.clone();
    excluded.lai[12..].fill(1.55);
    let mut arms = json!({});
    for (name, s, g0, cap) in [
        ("fixed", &fixed, default_g0, capacity),
        ("seasonal", &normalized, default_g0, capacity),
        ("satellite_annual", &annual, default_g0, capacity),
        ("satellite_monthly", &monthly, default_g0, capacity),
        ("minimum", &fixed, MINIMUM_PROXY, capacity),
        ("capacity", &fixed, default_g0, LOWER_CAPACITY),
        ("joint", &normalized, MINIMUM_PROXY, LOWER_CAPACITY),
        ("oak_shared", &oak, default_g0, capacity),
    ] {
        for scene in &mut scenes {
            install(scene, &site, s, g0, cap);
        }
        let c = simulate(&scenes[0], offset, false, Some(s))?;
        let d = simulate(&scenes[1], offset, true, Some(s))?;
        let (reduction, scores) = paired_scores(&c, &d)?;
        arms[name] = json!({"stated":{"g0_mol_m2_s":g0,"gross_capacity_umol_m2_s":cap},
            "monthly_lai":s.lai,"control":c,"dry":d,"reduction_mm":reduction,"scores":scores});
        if name == "oak_shared" {
            // Only the excluded plot changes. Reuse the control simulation.
            install(&mut scenes[1], &site, &excluded, g0, cap);
            let dry = simulate(&scenes[1], offset, true, Some(&excluded))?;
            let (reduction, scores) = paired_scores(&c, &dry)?;
            arms["oak_paired"] = json!({"stated":arms[name]["stated"],
                "monthly_lai":s.lai,"dry_monthly_lai":excluded.lai,
                "control":c,"dry":dry,"reduction_mm":reduction,"scores":scores});
        }
    }
    Ok(
        json!({"protocol":"pue-leaves","weather_sha256":ecosim::checksum(WEATHER.as_bytes()),
        "daily_sha256":ecosim::checksum(daily.as_bytes()),"source":"PLUMBER2 v1.0 CC BY 4.0, Limousin et al. (2009) Table 1 and p. 2171, doi:10.1111/pce.14326 Table 4",
        "stated":{"available_mm":SITE_AVAILABLE_MM,"g1":LOW_G1,"first_month":"2003-01"},
        "arms":arms}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_or_repeated_leaf_dates_are_rejected() {
        let daily = files("FR-Pue").unwrap().1;
        for altered in [
            daily.replace("2004-02-29", "2004-02-28"),
            daily.replace("2004-02-29", "2008-02-29"),
        ] {
            assert!(Schedule::measured(&altered, 3600).is_err());
        }
    }
}
