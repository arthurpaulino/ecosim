//! Fixed temperature sensitivity comparison on three previously scored sites.
use super::*;

pub(crate) fn report() -> Result<Value> {
    let mut results = json!({});
    for site in sites()?
        .into_iter()
        .filter(|s| matches!(s.code.as_str(), "GF-Guy" | "BR-Sa3" | "US-Ton"))
    {
        let (hourly, daily) = files(&site.code).ok_or("site files")?;
        let weather = hours(hourly)?;
        let days: Vec<_> = tower(daily)?
            .into_iter()
            .filter(|d| d.year == site.year)
            .collect();
        let start = year_start(site.year) - site.utc_offset_s;
        if days.len() != 365
            || weather[0].start != year_start(site.year - 1) - site.utc_offset_s
            || weather.last().ok_or("weather")?.start + 3600 != start + 365 * 86400
        {
            return Err("temperature trial calendar mismatch".into());
        }
        let lai = days.iter().map(|d| d.lai).sum::<f64>() / days.len() as f64;
        let mut scene = scenario(&site, &weather, lai);
        let mut arms = json!({});
        for (name, ha) in [("reference", 50000.), ("temperature", 65000.)] {
            scene["water_energy_physiology"]["photo_ha_j_mol"] = json!(ha);
            let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
            run.seek(Tick(start))?;
            let mut gross = run.state().budget.assimilation_mol_c;
            let mut water = wet::cumulative(&run);
            let mut gpp = vec![];
            let mut et = Errors::default();
            for (i, day) in days.iter().enumerate() {
                let state = run.seek(Tick(start + (i as i64 + 1) * 86400))?;
                let b = &state.budget;
                if b.carbon_residual_mol_c.abs() > 1e-6
                    || b.water_residual_m3.abs() > 1e-6
                    || day.day_of_year != i as i64
                {
                    return Err("temperature replay budget or date mismatch".into());
                }
                gpp.push((b.assimilation_mol_c - gross) * 12. / CELL_M.powi(2));
                gross = b.assimilation_mol_c;
                let now = wet::cumulative(&run);
                if let Some(obs) = day.measured_mm {
                    et.add((0..4).map(|j| now[j] - water[j]).sum(), obs);
                }
                water = now;
            }
            arms[name] = json!({"ha_j_mol":ha,"et":et.metrics()?,"gpp":gpp});
        }
        results[&site.code] = json!({"year":site.year,"arms":arms});
    }
    Ok(json!({"protocol":"tower-temperature","sites":results}))
}
