//! Undisturbed stand biomass change on USFS FIA plots in VT, WV, and SC scored through `Run`
//! (`cohort-landscape-clock`).
//!
//! Dataset provenance, terms, and split log: `data/sites/fia-stands/PROVENANCE.md`.
use super::Result;
use super::fia_succession::{
    CohortRow, DailyWeather, NEW_JERSEY, PlotRow, Region, WEATHER_CSV as NEW_JERSEY_WEATHER,
    guild_index, load_undisturbed_plots, load_weather_by_year, simulate_plots,
};
use crate::leaf_evaluation::Errors;
use ecosim::living::COHORT_PRODUCTION_MODEL;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-stand-change";

const PLOTS_CSV: &str = include_str!("../../../../data/sites/fia-stands/plots.csv");
const COHORTS_CSV: &str = include_str!("../../../../data/sites/fia-stands/cohorts.csv");
/// A plot's fertility is the region's times (its biomass per year of stand age over the
/// mean of the region's development plots) to this power.
pub(super) const SITE_QUALITY_EXPONENT: f64 = 0.3;

pub(crate) struct Site {
    pub(crate) code: &'static str,
    pub(crate) name: &'static str,
    latitude_deg: f64,
    longitude_deg: f64,
    weather: &'static str,
}

pub(crate) const SITES: [Site; 3] = [
    Site {
        code: "VT",
        name: "Vermont",
        latitude_deg: 44.14,
        longitude_deg: -72.60,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-vt.csv"),
    },
    Site {
        code: "WV",
        name: "West Virginia",
        latitude_deg: 38.64,
        longitude_deg: -80.17,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-wv.csv"),
    },
    Site {
        code: "SC",
        name: "South Carolina",
        latitude_deg: 34.03,
        longitude_deg: -81.06,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-sc.csv"),
    },
];

struct Stand {
    site: usize,
    row: PlotRow,
    /// The plot's trees were scored in the tree-growth test (`fia-tree-growth`).
    in_tree_test: bool,
    /// Biomass change per year between the first two visits, Mg C/ha.
    previous_rate: f64,
    survivor_growth: f64,
    died: f64,
    ingrowth: f64,
}

fn load() -> Result<Vec<Stand>> {
    let mut open: BTreeMap<(String, String), Vec<CohortRow>> = BTreeMap::new();
    let mut close: BTreeMap<(String, String), [f64; 6]> = BTreeMap::new();
    for row in csv::Reader::from_reader(COHORTS_CSV.as_bytes()).records() {
        let r = row?;
        let key = (r[0].to_owned(), r[1].to_owned());
        let guild = guild_index(&r[3])?;
        if &r[2] == "1" {
            open.entry(key).or_default().push(CohortRow {
                guild,
                stems_ha: r[4].parse()?,
                agb_c_mg_ha: r[5].parse()?,
                bg_c_mg_ha: r[6].parse()?,
                foliage_c_mg_ha: r[7].parse()?,
            });
        } else {
            close.entry(key).or_insert([0.0; 6])[guild] += r[5].parse::<f64>()?;
        }
    }
    let mut stands = Vec::new();
    for row in csv::Reader::from_reader(PLOTS_CSV.as_bytes()).records() {
        let r = row?;
        let site = SITES
            .iter()
            .position(|s| s.code == &r[0])
            .ok_or("unknown site in fia-stands plots")?;
        let key = (r[0].to_owned(), r[1].to_owned());
        let years: [f64; 3] = [r[7].parse()?, r[8].parse()?, r[9].parse()?];
        let agb: [f64; 3] = [r[13].parse()?, r[14].parse()?, r[15].parse()?];
        stands.push(Stand {
            site,
            in_tree_test: &r[3] == "1",
            previous_rate: (agb[1] - agb[0]) / (years[1] - years[0]),
            survivor_growth: r[23].parse()?,
            died: r[24].parse()?,
            ingrowth: r[25].parse()?,
            row: PlotRow {
                held_out: match &r[2] {
                    "development" => false,
                    "held_out" => true,
                    other => return Err(format!("unknown split {other}").into()),
                },
                invyr_1: years[1].floor() as i32,
                remper_yr: years[2] - years[1],
                stand_age_1: r[10].parse::<f64>().unwrap_or(50.0).clamp(5.0, 250.0) as u16,
                agb_c_1: agb[1],
                agb_c_2: agb[2],
                stems_1: r[19].parse()?,
                stems_2: r[20].parse()?,
                open_cohorts: open
                    .remove(&key)
                    .ok_or_else(|| format!("missing opening cohorts for {}", &r[1]))?,
                close_guild_agb: close.remove(&key).unwrap_or([0.0; 6]),
                site_quality: 1.0,
                open_seedlings: [0.0; 6],
            },
        });
    }
    // Biomass for age, relative to the mean of the site's development plots.
    for site in 0..SITES.len() {
        let mut rows: Vec<&mut PlotRow> = stands
            .iter_mut()
            .filter(|s| s.site == site)
            .map(|s| &mut s.row)
            .collect();
        set_site_quality(&mut rows);
    }
    Ok(stands)
}

/// Sets each plot's site quality from its biomass per year of stand age, relative to the
/// mean of the development plots among `rows`.
fn set_site_quality(rows: &mut [&mut PlotRow]) {
    let increment = |p: &PlotRow| p.agb_c_1 / f64::from(p.stand_age_1);
    let development: Vec<f64> = rows
        .iter()
        .filter(|p| !p.held_out)
        .map(|p| increment(p))
        .collect();
    let mean = development.iter().sum::<f64>() / development.len() as f64;
    for p in rows.iter_mut() {
        p.site_quality = (increment(p) / mean).powf(SITE_QUALITY_EXPONENT);
    }
}

struct Development {
    /// Fertility rating at which the revised clock reproduces the mean biomass change of the
    /// site's development plots.
    fertility: f64,
    mean_change: f64,
    change_per_year: f64,
    mean_stem_change: f64,
    stem_change_per_year: f64,
}

impl Development {
    fn new(
        site: &Site,
        stands: &[&Stand],
        weather: &BTreeMap<i32, Vec<DailyWeather>>,
    ) -> Result<Self> {
        let n = stands.len() as f64;
        let change: f64 = stands.iter().map(|s| s.row.agb_c_2 - s.row.agb_c_1).sum();
        let stems: f64 = stands.iter().map(|s| s.row.stems_2 - s.row.stems_1).sum();
        let years: f64 = stands.iter().map(|s| s.row.remper_yr).sum();
        let rows: Vec<&PlotRow> = stands.iter().map(|s| &s.row).collect();
        let fertility = fit_fertility(&rows, weather, site.latitude_deg, site.longitude_deg)?;
        Ok(Self {
            fertility,
            mean_change: change / n,
            change_per_year: change / years,
            mean_stem_change: stems / n,
            stem_change_per_year: stems / years,
        })
    }
}

/// The fertility rating at which the simulated mean biomass change of `rows` equals the
/// observed mean, by bisection between 0.05 and 2.
pub(super) fn fit_fertility(
    rows: &[&PlotRow],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    latitude_deg: f64,
    longitude_deg: f64,
) -> Result<f64> {
    let observed: f64 = rows.iter().map(|p| p.agb_c_2 - p.agb_c_1).sum();
    let excess = |fertility: f64| -> Result<f64> {
        let region = Region {
            latitude_deg,
            longitude_deg,
            model: COHORT_PRODUCTION_MODEL,
            fertility: Some(fertility),
        };
        let (sims, _, _) = simulate_plots(rows, weather, &region)?;
        Ok(sims
            .iter()
            .zip(rows)
            .map(|(s, p)| s.sim_agb_2 - p.agb_c_1)
            .sum::<f64>()
            - observed)
    };
    let (mut low, mut high) = (0.05_f64, 2.0_f64);
    if excess(low)? > 0.0 || excess(high)? < 0.0 {
        return Err("fertility that matches the development mean lies outside 0.05 to 2".into());
    }
    for _ in 0..20 {
        let middle = 0.5 * (low + high);
        if excess(middle)? > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    Ok((0.5 * (low + high) * 1000.0).round() / 1000.0)
}

fn correlation(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    if sxx <= 0.0 || syy <= 0.0 {
        return 0.0;
    }
    sxy / (sxx * syy).sqrt()
}

fn score(
    site: &Site,
    stands: &[&Stand],
    development: &Development,
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    role: &str,
) -> Result<Value> {
    let rows: Vec<&PlotRow> = stands.iter().map(|s| &s.row).collect();
    let region = |model, fertility| Region {
        latitude_deg: site.latitude_deg,
        longitude_deg: site.longitude_deg,
        model,
        fertility,
    };
    let (sims, carbon_residual, water_residual) = simulate_plots(
        &rows,
        weather,
        &region(COHORT_PRODUCTION_MODEL, Some(development.fertility)),
    )?;

    let mut engine = Errors::default();
    let mut engine_unused = Errors::default();
    let mut no_change = Errors::default();
    let mut mean = Errors::default();
    let mut rate = Errors::default();
    let mut rate_unused = Errors::default();
    let mut own = Errors::default();
    let mut stems = [
        Errors::default(),
        Errors::default(),
        Errors::default(),
        Errors::default(),
    ];
    let mut guilds = [Errors::default(), Errors::default()];
    let (mut observed, mut simulated, mut opening) = (Vec::new(), Vec::new(), Vec::new());
    let (mut closing_observed, mut closing_simulated) = (0.0, 0.0);
    let (mut wood, mut reserve, mut years) = (0.0, 0.0, 0.0);
    let (mut survivor, mut died, mut ingrowth) = (0.0, 0.0, 0.0);
    let mut emptied = 0usize;
    for (stand, sim) in stands.iter().zip(&sims) {
        let p = &stand.row;
        let change = p.agb_c_2 - p.agb_c_1;
        let forecast = sim.sim_agb_2 - p.agb_c_1;
        engine.add(forecast, change);
        no_change.add(0.0, change);
        mean.add(development.mean_change, change);
        rate.add(development.change_per_year * p.remper_yr, change);
        own.add(stand.previous_rate * p.remper_yr, change);
        if !stand.in_tree_test {
            engine_unused.add(forecast, change);
            rate_unused.add(development.change_per_year * p.remper_yr, change);
        }
        let stem_change = p.stems_2 - p.stems_1;
        stems[0].add(sim.sim_stems_2 - p.stems_1, stem_change);
        stems[1].add(0.0, stem_change);
        stems[2].add(development.mean_stem_change, stem_change);
        stems[3].add(development.stem_change_per_year * p.remper_yr, stem_change);
        let mut open_guild = [0.0_f64; 6];
        for c in &p.open_cohorts {
            open_guild[c.guild] += c.agb_c_mg_ha;
        }
        for (g, &open) in open_guild.iter().enumerate() {
            guilds[0].add(sim.sim_guild_agb[g], p.close_guild_agb[g]);
            guilds[1].add(open, p.close_guild_agb[g]);
        }
        observed.push(change);
        simulated.push(forecast);
        opening.push(p.agb_c_1);
        closing_observed += p.agb_c_2;
        closing_simulated += sim.sim_agb_2;
        wood += sim.sim_wood_total;
        reserve += sim.sim_reserve_total;
        years += p.remper_yr;
        survivor += stand.survivor_growth;
        died += stand.died;
        ingrowth += stand.ingrowth;
        emptied += usize::from(sim.sim_stems_2 <= 0.0);
    }
    let n = stands.len() as f64;
    let engine_metrics = engine.metrics()?;
    let rivals = json!({
        "no_change": no_change.metrics()?,
        "development_mean": mean.metrics()?,
        "development_rate": rate.metrics()?,
        "previous_interval": own.metrics()?,
    });
    let closing_bias = (closing_simulated - closing_observed) / closing_observed;
    let reserve_to_wood = reserve / wood.max(1e-9);
    let floor_met =
        carbon_residual < 1e-4 && water_residual < 1e-6 && reserve_to_wood < 1.0 && emptied == 0;
    let unused = if engine_unused.metrics().is_ok() {
        json!({ "engine": engine_unused.metrics()?, "development_rate": rate_unused.metrics()? })
    } else {
        Value::Null
    };
    Ok(json!({
        "site": site.name,
        "role": role,
        "plots": stands.len(),
        "fertility_fitted_on_development_plots": development.fertility,
        "mean_years": years / n,
        "mean_opening_agb_c_mg_ha": opening.iter().sum::<f64>() / n,
        "mean_observed_change_c_mg_ha": observed.iter().sum::<f64>() / n,
        "mean_simulated_change_c_mg_ha": simulated.iter().sum::<f64>() / n,
        "observed_components_c_mg_ha_per_year": {
            "growth_of_survivors": survivor / years,
            "died": died / years,
            "ingrowth": ingrowth / years,
        },
        "closing_bias_pct": closing_bias * 100.0,
        "correlation_with_observed_change": correlation(&simulated, &observed),
        "correlation_of_simulated_change_with_opening_biomass": correlation(&simulated, &opening),
        "correlation_of_observed_change_with_opening_biomass": correlation(&observed, &opening),
        "reserve_to_wood_ratio": reserve_to_wood,
        "emptied_plots": emptied,
        "max_carbon_residual_mol_c": carbon_residual,
        "max_water_residual_m3": water_residual,
        "floor_met": floor_met,
        "comparison": {
            "target": format!("fia-stands {} ({role}) live aboveground carbon change", site.code),
            "units": "Mg C/ha",
            "support": format!(
                "{} {role} undisturbed plots in {}, {:.1} years, {} through Run",
                stands.len(), site.name, years / n, COHORT_PRODUCTION_MODEL
            ),
            "model": engine_metrics,
            "baselines": rivals,
        },
        "plots_outside_the_tree_test": unused,
        "stem_change": {
            "units": "stems/ha",
            "model": stems[0].metrics()?,
            "baselines": {
                "no_change": stems[1].metrics()?,
                "development_mean": stems[2].metrics()?,
                "development_rate": stems[3].metrics()?,
            },
        },
        "guild_composition": {
            "units": "Mg C/ha",
            "model": guilds[0].metrics()?,
            "baselines": { "no_change": guilds[1].metrics()? },
        },
    }))
}

/// The New Jersey plots of the first succession test under the revised clock. Its
/// development plots took part in the revision. Its held-out plots were scored once before,
/// with the clock this one replaces, so their score here is a reference and makes no claim.
fn new_jersey(held_out: bool) -> Result<Value> {
    let mut plots = load_undisturbed_plots()?;
    set_site_quality(&mut plots.iter_mut().collect::<Vec<_>>());
    let weather = load_weather_by_year(NEW_JERSEY_WEATHER)?;
    let development: Vec<&PlotRow> = plots.iter().filter(|p| !p.held_out).collect();
    let fertility = fit_fertility(
        &development,
        &weather,
        NEW_JERSEY.latitude_deg,
        NEW_JERSEY.longitude_deg,
    )?;
    let change: f64 = development.iter().map(|p| p.agb_c_2 - p.agb_c_1).sum();
    let years: f64 = development.iter().map(|p| p.remper_yr).sum();
    let score = |rows: &[&PlotRow]| -> Result<Value> {
        let region = Region {
            fertility: Some(fertility),
            model: COHORT_PRODUCTION_MODEL,
            ..NEW_JERSEY
        };
        let (sims, _, _) = simulate_plots(rows, &weather, &region)?;
        let (previous, _, _) = simulate_plots(rows, &weather, &NEW_JERSEY)?;
        let mut errors = [
            Errors::default(),
            Errors::default(),
            Errors::default(),
            Errors::default(),
            Errors::default(),
        ];
        let (mut simulated, mut observed, mut opening) = (Vec::new(), Vec::new(), Vec::new());
        for ((p, sim), old) in rows.iter().zip(&sims).zip(&previous) {
            let measured = p.agb_c_2 - p.agb_c_1;
            errors[0].add(sim.sim_agb_2 - p.agb_c_1, measured);
            errors[1].add(old.sim_agb_2 - p.agb_c_1, measured);
            errors[2].add(0.0, measured);
            errors[3].add(change / development.len() as f64, measured);
            errors[4].add(change / years * p.remper_yr, measured);
            simulated.push(sim.sim_agb_2 - p.agb_c_1);
            observed.push(measured);
            opening.push(p.agb_c_1);
        }
        Ok(json!({
            "plots": rows.len(),
            "engine": errors[0].metrics()?,
            "replaced_clock": errors[1].metrics()?,
            "no_change": errors[2].metrics()?,
            "development_mean": errors[3].metrics()?,
            "development_rate": errors[4].metrics()?,
            "correlation_with_observed_change": correlation(&simulated, &observed),
            "correlation_of_simulated_change_with_opening_biomass": correlation(&simulated, &opening),
            "correlation_of_observed_change_with_opening_biomass": correlation(&observed, &opening),
        }))
    };
    let held: Vec<&PlotRow> = plots.iter().filter(|p| p.held_out).collect();
    Ok(json!({
        "note": "Reference only. The development plots took part in the revision; the held-out plots were scored once before with the replaced clock.",
        "fertility_fitted_on_development_plots": fertility,
        "development": score(&development)?,
        "held_out_rescored": if held_out { score(&held)? } else { Value::Null },
    }))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    let stands = load()?;
    let mut sites = Vec::new();
    for (index, site) in SITES.iter().enumerate() {
        let weather = load_weather_by_year(site.weather)?;
        let of = |held: bool| -> Vec<&Stand> {
            stands
                .iter()
                .filter(|s| s.site == index && s.row.held_out == held)
                .collect()
        };
        let development_stands = of(false);
        let development = Development::new(site, &development_stands, &weather)?;
        let dev = score(
            site,
            &development_stands,
            &development,
            &weather,
            "development",
        )?;
        let held = if held_out {
            score(site, &of(true), &development, &weather, "held_out")?
        } else {
            Value::Null
        };
        sites.push(json!({ "code": site.code, "development": dev, "held_out": held }));
    }
    Ok(json!({
        "protocol": PROTOCOL,
        "landscape_model": COHORT_PRODUCTION_MODEL,
        "source": "USDA Forest Service FIA DataMart (VT, WV and SC PLOT, COND and TREE)",
        "weather_source": "NASA POWER daily, one point per state",
        "sites": sites,
        "new_jersey_reference": new_jersey(held_out)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_plots_run_through_the_revised_clock_and_close_balances() -> Result<()> {
        let report = report(false)?;
        assert_eq!(report["landscape_model"], COHORT_PRODUCTION_MODEL);
        for site in report["sites"].as_array().expect("sites") {
            assert!(site["held_out"].is_null());
            assert_eq!(site["development"]["floor_met"], true);
            assert!(site["development"]["plots"].as_u64().expect("plots") > 100);
        }
        Ok(())
    }
}
