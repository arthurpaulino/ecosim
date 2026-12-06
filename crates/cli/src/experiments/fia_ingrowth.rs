//! Sapling ingrowth of undisturbed USFS FIA plots across six regions (`fia-ingrowth`), testing
//! `regeneration-bank` on `cohort-landscape-clock`.
//!
//! Each plot runs as a 1 ha cell opened from middle-visit cohorts and seedling counts; VT, WV,
//! and SC shaped parameters while ME, MO, and MS test regional transfer. Dataset provenance,
//! measurement caveats, and split log: `data/sites/fia-ingrowth/PROVENANCE.md`.

use super::Result;
use super::fia_stands::{SITE_QUALITY_EXPONENT, fit_fertility};
use super::fia_succession::{
    CohortRow, DailyWeather, GUILDS, PlotRow, PlotSimulation, Region, guild_index,
    load_weather_by_year, simulate_plots_with,
};
use crate::leaf_evaluation::Errors;
use ecosim::living::{COHORT_PRODUCTION_MODEL, REGENERATION_BANK_MODEL};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const PROTOCOL: &str = "fia-ingrowth";

const PLOTS_CSV: &str = include_str!("../../../../data/sites/fia-ingrowth/plots.csv");
const GUILDS_CSV: &str = include_str!("../../../../data/sites/fia-ingrowth/guilds.csv");
/// Wood and leaf share of a graduating stem's carbon in the engine.
const ABOVEGROUND_SHARE: f64 = 0.78;
const MOL_C_PER_KG: f64 = 1000.0 / 12.011;

/// Rates of the seedling bank by guild, in the order of `GUILDS`. Fitted to the development
/// plots of Vermont, West Virginia and South Carolina together and frozen with the protocol.
#[derive(Clone, Debug, serde::Deserialize)]
struct Rates {
    /// Seedlings entering the bank per hectare and year where seed arrives, gates open.
    establishment: [f64; 6],
    /// Share of the bank dying in a year.
    mortality: [f64; 6],
    /// Share of the bank reaching 2.54 cm in a year in full light and a year-long season.
    graduation: [f64; 6],
    /// Aboveground carbon of a stem entering the tally, kg: the mean of the measured
    /// entrants of the development plots.
    recruit_kg_c: [f64; 6],
    light_exponent: f64,
}

const FROZEN: Rates = Rates {
    establishment: [239.0, 129.0, 64.9, 142.0, 110.0, 242.0],
    mortality: [0.22, 0.02, 0.06, 0.12, 0.07, 0.06],
    graduation: [0.0481, 0.0135, 0.0146, 0.0145, 0.0256, 0.0118],
    recruit_kg_c: [0.718, 0.752, 0.960, 1.013, 0.867, 0.684],
    light_exponent: 0.25,
};

fn rules(rates: &Rates, graduation_scale: f64) -> Value {
    let species: Vec<Value> = (0..6)
        .map(|g| {
            json!({
                "seedlings_per_ha_year": rates.establishment[g],
                "annual_seedling_mortality": rates.mortality[g],
                "annual_graduation": rates.graduation[g],
                "recruit_mol_c": rates.recruit_kg_c[g] * MOL_C_PER_KG / ABOVEGROUND_SHARE,
            })
        })
        .collect();
    json!({
        "model": REGENERATION_BANK_MODEL,
        "provenance": "Rates fitted to the development plots of data/sites/fia-ingrowth (VT, WV, SC).",
        "species": species,
        "light_exponent": rates.light_exponent,
        "graduation_scale": graduation_scale,
    })
}

struct Site {
    code: &'static str,
    name: &'static str,
    /// A region that did not shape the rule.
    transfer: bool,
    latitude_deg: f64,
    longitude_deg: f64,
    weather: &'static str,
}

const SITES: [Site; 6] = [
    Site {
        code: "VT",
        name: "Vermont",
        transfer: false,
        latitude_deg: 44.14,
        longitude_deg: -72.60,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-vt.csv"),
    },
    Site {
        code: "WV",
        name: "West Virginia",
        transfer: false,
        latitude_deg: 38.64,
        longitude_deg: -80.17,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-wv.csv"),
    },
    Site {
        code: "SC",
        name: "South Carolina",
        transfer: false,
        latitude_deg: 34.03,
        longitude_deg: -81.06,
        weather: include_str!("../../../../data/sites/fia-trees/nasa-power-sc.csv"),
    },
    Site {
        code: "ME",
        name: "Maine",
        transfer: true,
        latitude_deg: 45.47,
        longitude_deg: -69.19,
        weather: include_str!("../../../../data/sites/fia-ingrowth/nasa-power-me.csv"),
    },
    Site {
        code: "MO",
        name: "Missouri",
        transfer: true,
        latitude_deg: 37.77,
        longitude_deg: -91.90,
        weather: include_str!("../../../../data/sites/fia-ingrowth/nasa-power-mo.csv"),
    },
    Site {
        code: "MS",
        name: "Mississippi",
        transfer: true,
        latitude_deg: 32.57,
        longitude_deg: -89.63,
        weather: include_str!("../../../../data/sites/fia-ingrowth/nasa-power-ms.csv"),
    },
];

struct Stand {
    site: usize,
    row: PlotRow,
    /// Stems that entered between the last two visits, stems/ha by guild.
    ingrowth: [f64; 6],
    /// Seedlings at the last visit, stems/ha by guild.
    seedlings_2: [f64; 6],
    /// Stems that entered between the first two visits, per hectare and year.
    previous_rate: f64,
}

impl Stand {
    fn entered(&self) -> f64 {
        self.ingrowth.iter().sum()
    }
    fn seedlings_1(&self) -> f64 {
        self.row.open_seedlings.iter().sum()
    }
}

fn load() -> Result<Vec<Stand>> {
    struct GuildRow {
        open: Option<CohortRow>,
        guild: usize,
        seedlings_1: f64,
        ingrowth: f64,
        seedlings_2: f64,
    }
    let mut guilds: BTreeMap<(String, String), Vec<GuildRow>> = BTreeMap::new();
    for row in csv::Reader::from_reader(GUILDS_CSV.as_bytes()).records() {
        let r = row?;
        let guild = guild_index(&r[2])?;
        let stems_ha: f64 = r[3].parse()?;
        let agb_c_mg_ha: f64 = r[5].parse()?;
        guilds
            .entry((r[0].to_owned(), r[1].to_owned()))
            .or_default()
            .push(GuildRow {
                open: (stems_ha > 0.0 && agb_c_mg_ha > 0.0).then_some(CohortRow {
                    guild,
                    stems_ha,
                    agb_c_mg_ha,
                    bg_c_mg_ha: r[6].parse()?,
                    foliage_c_mg_ha: r[7].parse()?,
                }),
                guild,
                seedlings_1: r[9].parse()?,
                ingrowth: r[11].parse()?,
                seedlings_2: r[14].parse()?,
            });
    }
    let mut stands = Vec::new();
    for row in csv::Reader::from_reader(PLOTS_CSV.as_bytes()).records() {
        let r = row?;
        let site = SITES
            .iter()
            .position(|s| s.code == &r[0])
            .ok_or("unknown site in fia-ingrowth plots")?;
        let years: [f64; 3] = [r[7].parse()?, r[8].parse()?, r[9].parse()?];
        let mut stand = Stand {
            site,
            ingrowth: [0.0; 6],
            seedlings_2: [0.0; 6],
            previous_rate: r[20].parse::<f64>()? / (years[1] - years[0]),
            row: PlotRow {
                held_out: match &r[3] {
                    "development" => false,
                    "held_out" => true,
                    other => return Err(format!("unknown split {other}").into()),
                },
                invyr_1: years[1].floor() as i32,
                remper_yr: years[2] - years[1],
                stand_age_1: r[10].parse::<f64>().unwrap_or(50.0).clamp(5.0, 250.0) as u16,
                agb_c_1: r[12].parse()?,
                agb_c_2: r[13].parse()?,
                stems_1: r[14].parse()?,
                stems_2: r[15].parse()?,
                open_cohorts: Vec::new(),
                close_guild_agb: [0.0; 6],
                site_quality: 1.0,
                open_seedlings: [0.0; 6],
            },
        };
        for g in guilds
            .remove(&(r[0].to_owned(), r[2].to_owned()))
            .unwrap_or_default()
        {
            stand.ingrowth[g.guild] = g.ingrowth;
            stand.seedlings_2[g.guild] = g.seedlings_2;
            stand.row.open_seedlings[g.guild] = g.seedlings_1;
            stand.row.open_cohorts.extend(g.open);
        }
        if stand.row.open_cohorts.is_empty() {
            return Err(format!("missing opening cohorts for {}", &r[2]).into());
        }
        stands.push(stand);
    }
    // Biomass for age, relative to the mean of the site's development plots, as in
    // `fia-stand-change`.
    for site in 0..SITES.len() {
        let increment = |p: &PlotRow| p.agb_c_1 / f64::from(p.stand_age_1);
        let development: Vec<f64> = stands
            .iter()
            .filter(|s| s.site == site && !s.row.held_out)
            .map(|s| increment(&s.row))
            .collect();
        let mean = development.iter().sum::<f64>() / development.len() as f64;
        for s in stands.iter_mut().filter(|s| s.site == site) {
            s.row.site_quality = (increment(&s.row) / mean).powf(SITE_QUALITY_EXPONENT);
        }
    }
    Ok(stands)
}

/// What a region's development plots give a forecaster.
struct Development {
    fertility: f64,
    graduation_scale: f64,
    mean: f64,
    rate: f64,
    per_seedling: f64,
    guild_mean: [f64; 6],
    seedling_mean: f64,
}

/// Rates of the three development regions pooled: what can be carried to a region with no
/// remeasured plots of its own.
struct Pooled {
    rate: f64,
    per_seedling: f64,
}

fn pooled(stands: &[Stand]) -> Pooled {
    let dev: Vec<&Stand> = stands
        .iter()
        .filter(|s| !SITES[s.site].transfer && !s.row.held_out)
        .collect();
    let entered: f64 = dev.iter().map(|s| s.entered()).sum();
    Pooled {
        rate: entered / dev.iter().map(|s| s.row.remper_yr).sum::<f64>(),
        per_seedling: entered / dev.iter().map(|s| s.seedlings_1()).sum::<f64>(),
    }
}

fn simulate(
    rows: &[&Stand],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    site: &Site,
    fertility: f64,
    rates: &Rates,
    graduation_scale: f64,
) -> Result<(Vec<PlotSimulation>, f64, f64)> {
    let region = Region {
        latitude_deg: site.latitude_deg,
        longitude_deg: site.longitude_deg,
        model: COHORT_PRODUCTION_MODEL,
        fertility: Some(fertility),
    };
    let plots: Vec<&PlotRow> = rows.iter().map(|s| &s.row).collect();
    simulate_plots_with(
        &plots,
        weather,
        &region,
        Some(&rules(rates, graduation_scale)),
    )
}

fn develop(
    site: &Site,
    dev: &[&Stand],
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    rates: &Rates,
) -> Result<Development> {
    let plots: Vec<&PlotRow> = dev.iter().map(|s| &s.row).collect();
    let fertility = fit_fertility(&plots, weather, site.latitude_deg, site.longitude_deg)?;
    let n = dev.len() as f64;
    let entered: f64 = dev.iter().map(|s| s.entered()).sum();
    // One rating of graduation per region, so that the simulated mean equals the measured
    // mean of the development plots. Ingrowth is close to proportional to the rating.
    let mut scale = 1.0_f64;
    for _ in 0..6 {
        let (sims, _, _) = simulate(dev, weather, site, fertility, rates, scale)?;
        let simulated: f64 = sims
            .iter()
            .map(|s| s.sim_graduated.iter().sum::<f64>())
            .sum();
        if simulated <= 0.0 {
            break;
        }
        scale = (scale * entered / simulated).clamp(0.01, 100.0);
    }
    let mut guild_mean = [0.0; 6];
    for s in dev {
        for (mean, entered) in guild_mean.iter_mut().zip(s.ingrowth) {
            *mean += entered / n;
        }
    }
    Ok(Development {
        fertility,
        graduation_scale: (scale * 1000.0).round() / 1000.0,
        mean: entered / n,
        rate: entered / dev.iter().map(|s| s.row.remper_yr).sum::<f64>(),
        per_seedling: entered / dev.iter().map(|s| s.seedlings_1()).sum::<f64>(),
        guild_mean,
        seedling_mean: dev
            .iter()
            .map(|s| s.seedlings_2.iter().sum::<f64>())
            .sum::<f64>()
            / n,
    })
}

fn best(rivals: &Value) -> (String, f64) {
    rivals
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v["rmse"].as_f64()?)))
        .fold((String::new(), f64::INFINITY), |a, b| {
            if b.1 < a.1 { b } else { a }
        })
}

#[allow(clippy::too_many_arguments)]
fn score(
    site: &Site,
    role: &str,
    rows: &[&Stand],
    d: &Development,
    all: &Pooled,
    weather: &BTreeMap<i32, Vec<DailyWeather>>,
    rates: &Rates,
) -> Result<Value> {
    let (local, carbon_residual, water_residual) =
        simulate(rows, weather, site, d.fertility, rates, d.graduation_scale)?;
    let (carried, _, _) = simulate(rows, weather, site, d.fertility, rates, 1.0)?;
    let (again, _, _) = simulate(rows, weather, site, d.fertility, rates, d.graduation_scale)?;
    let identical = local
        .iter()
        .zip(&again)
        .all(|(a, b)| a.sim_graduated == b.sim_graduated && a.sim_seedlings == b.sim_seedlings);

    // Total ingrowth: the engine with the region's rating, and five rivals.
    let mut total: [Errors; 6] = Default::default();
    // With nothing from the region's own remeasured plots: the engine and three rivals.
    let mut unrated: [Errors; 4] = Default::default();
    let mut by_guild: [Errors; 4] = Default::default();
    let mut seedlings: [Errors; 3] = Default::default();
    let (mut observed, mut simulated, mut simulated_unrated, mut years) = (0.0, 0.0, 0.0, 0.0);
    for ((s, sim), free) in rows.iter().zip(&local).zip(&carried) {
        let obs = s.entered();
        let engine: f64 = sim.sim_graduated.iter().sum();
        let engine_unrated: f64 = free.sim_graduated.iter().sum();
        let t = s.row.remper_yr;
        observed += obs;
        simulated += engine;
        simulated_unrated += engine_unrated;
        years += t;
        total[0].add(engine, obs);
        total[1].add(0.0, obs);
        total[2].add(d.mean, obs);
        total[3].add(d.rate * t, obs);
        total[4].add(s.previous_rate * t, obs);
        total[5].add(d.per_seedling * s.seedlings_1(), obs);
        unrated[0].add(engine_unrated, obs);
        unrated[1].add(0.0, obs);
        unrated[2].add(all.rate * t, obs);
        unrated[3].add(all.per_seedling * s.seedlings_1(), obs);
        let share = d.rate * t / d.mean.max(1e-9);
        for g in 0..6 {
            by_guild[0].add(sim.sim_graduated[g], s.ingrowth[g]);
            by_guild[1].add(0.0, s.ingrowth[g]);
            by_guild[2].add(d.guild_mean[g] * share, s.ingrowth[g]);
            let per_seedling = d.guild_mean[g] / d.mean.max(1e-9) * d.per_seedling;
            by_guild[3].add(per_seedling * s.seedlings_1(), s.ingrowth[g]);
        }
        let closing: f64 = s.seedlings_2.iter().sum();
        seedlings[0].add(sim.sim_seedlings.iter().sum(), closing);
        seedlings[1].add(s.seedlings_1(), closing);
        seedlings[2].add(d.seedling_mean, closing);
    }
    let n = rows.len() as f64;
    let rivals = json!({
        "no_ingrowth": total[1].metrics()?,
        "development_mean": total[2].metrics()?,
        "development_rate": total[3].metrics()?,
        "previous_interval": total[4].metrics()?,
        "seedling_ratio": total[5].metrics()?,
    });
    let engine = total[0].metrics()?;
    let (best_name, best_rmse) = best(&rivals);
    let floor_met = carbon_residual < 1e-4 && water_residual < 1e-6 && identical;
    let bias = (simulated - observed) / observed.max(1e-9);
    let engine_rmse = engine["rmse"].as_f64().unwrap_or(f64::NAN);
    let support = |what: &str| {
        format!(
            "{} {role} undisturbed plots in {}, {:.1} years, {what}{} on {} through Run",
            rows.len(),
            site.name,
            years / n,
            REGENERATION_BANK_MODEL,
            COHORT_PRODUCTION_MODEL
        )
    };
    Ok(json!({
        "role": role,
        "plots": rows.len(),
        "mean_interval_years": years / n,
        "mean_observed_ingrowth_ha": observed / n,
        "mean_simulated_ingrowth_ha": simulated / n,
        "mean_simulated_ingrowth_unrated_ha": simulated_unrated / n,
        "mean_bias_fraction": bias,
        "max_carbon_residual_mol_c": carbon_residual,
        "max_water_residual_m3": water_residual,
        "two_runs_identical": identical,
        "floor_met": floor_met,
        "best_rival": best_name,
        "rmse_reduction_vs_best_rival_pct": (best_rmse - engine_rmse) / best_rmse * 100.0,
        "comparison": {
            "target": format!("fia-ingrowth {} ({role}) stems reaching 2.54 cm", site.code),
            "units": "stems/ha",
            "support": support("one graduation rating fitted to the region's development plots, "),
            "model": engine,
            "baselines": rivals,
        },
        "unrated": {
            "target": format!(
                "fia-ingrowth {} ({role}) stems reaching 2.54 cm, nothing fitted in the region",
                site.code
            ),
            "units": "stems/ha",
            "support": support("rates of the three development regions, "),
            "model": unrated[0].metrics()?,
            "baselines": {
                "no_ingrowth": unrated[1].metrics()?,
                "other_regions_rate": unrated[2].metrics()?,
                "other_regions_seedling_ratio": unrated[3].metrics()?,
            },
        },
        "by_guild": {
            "units": "stems/ha per guild",
            "model": by_guild[0].metrics()?,
            "baselines": {
                "no_ingrowth": by_guild[1].metrics()?,
                "development_guild_rate": by_guild[2].metrics()?,
                "development_guild_seedling_ratio": by_guild[3].metrics()?,
            },
        },
        "closing_seedlings": {
            "target": format!("fia-ingrowth {} ({role}) seedlings at the closing visit", site.code),
            "units": "stems/ha",
            "support": support(""),
            "model": seedlings[0].metrics()?,
            "baselines": {
                "no_change": seedlings[1].metrics()?,
                "development_mean": seedlings[2].metrics()?,
            },
        },
    }))
}

/// Simulated against measured means by guild over the development plots of the three
/// development regions: what the frozen rates were fitted to.
fn development_fit(
    stands: &[Stand],
    weather: &[BTreeMap<i32, Vec<DailyWeather>>],
    developments: &[Development],
    rates: &Rates,
) -> Result<Value> {
    let mut sums = [[0.0_f64; 4]; 6];
    let mut plots = 0.0;
    for (index, site) in SITES.iter().enumerate().filter(|(_, s)| !s.transfer) {
        let dev: Vec<&Stand> = stands
            .iter()
            .filter(|s| s.site == index && !s.row.held_out)
            .collect();
        let (sims, _, _) = simulate(
            &dev,
            &weather[index],
            site,
            developments[index].fertility,
            rates,
            1.0,
        )?;
        for (s, sim) in dev.iter().zip(&sims) {
            plots += 1.0;
            for (g, sum) in sums.iter_mut().enumerate() {
                sum[0] += s.ingrowth[g];
                sum[1] += sim.sim_graduated[g];
                sum[2] += s.seedlings_2[g];
                sum[3] += sim.sim_seedlings[g];
            }
        }
    }
    Ok(Value::Array(
        (0..6)
            .map(|g| {
                json!({
                    "guild": GUILDS[g],
                    "ingrowth_measured_ha": sums[g][0] / plots,
                    "ingrowth_simulated_ha": sums[g][1] / plots,
                    "closing_seedlings_measured_ha": sums[g][2] / plots,
                    "closing_seedlings_simulated_ha": sums[g][3] / plots,
                })
            })
            .collect(),
    ))
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    // Development only: rates under trial can be read from a file. A scored run uses the
    // frozen ones.
    let trial = std::env::var("ECOSIM_INGROWTH_TRIAL_RATES")
        .ok()
        .filter(|_| !held_out);
    let rates = match &trial {
        Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
        None => FROZEN,
    };
    let stands = load()?;
    let all = pooled(&stands);
    let weather: Vec<BTreeMap<i32, Vec<DailyWeather>>> = SITES
        .iter()
        .map(|s| load_weather_by_year(s.weather))
        .collect::<Result<_>>()?;
    let mut developments = Vec::new();
    let mut sites = Vec::new();
    for (index, site) in SITES.iter().enumerate() {
        // Rates under trial are judged on the development regions alone.
        if trial.is_some() && site.transfer {
            continue;
        }
        let of = |held: bool| -> Vec<&Stand> {
            stands
                .iter()
                .filter(|s| s.site == index && s.row.held_out == held)
                .collect()
        };
        let dev = of(false);
        let d = develop(site, &dev, &weather[index], &rates)?;
        let development = score(site, "development", &dev, &d, &all, &weather[index], &rates)?;
        // Held-out plots of the development regions were scored for stem change under
        // `fia-stand-change`; they are reported here for reference.
        let scored = if held_out {
            score(
                site,
                "held_out",
                &of(true),
                &d,
                &all,
                &weather[index],
                &rates,
            )?
        } else {
            Value::Null
        };
        sites.push(json!({
            "site": site.code,
            "name": site.name,
            "region_role": if site.transfer { "transfer" } else { "development" },
            "fertility": d.fertility,
            "graduation_scale": d.graduation_scale,
            "development_rate_ha_year": d.rate,
            "development_ingrowth_per_seedling": d.per_seedling,
            "development": development,
            "held_out": scored,
        }));
        developments.push(d);
    }
    Ok(json!({
        "protocol": PROTOCOL,
        "clock": COHORT_PRODUCTION_MODEL,
        "regeneration": REGENERATION_BANK_MODEL,
        "source": "USDA Forest Service FIA DataMart (VT, WV, SC, ME, MO, MS; undisturbed plots with three visits)",
        "rates": {
            "guilds": GUILDS,
            "seedlings_per_ha_year": rates.establishment,
            "annual_seedling_mortality": rates.mortality,
            "annual_graduation": rates.graduation,
            "recruit_aboveground_kg_c": rates.recruit_kg_c,
            "light_exponent": rates.light_exponent,
        },
        "other_regions_rate_ha_year": all.rate,
        "other_regions_ingrowth_per_seedling": all.per_seedling,
        "development_fit": development_fit(&stands, &weather, &developments, &rates)?,
        "sites": sites,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_loads_with_six_regions_and_both_splits() -> Result<()> {
        let stands = load()?;
        for (index, site) in SITES.iter().enumerate() {
            let dev = stands
                .iter()
                .filter(|s| s.site == index && !s.row.held_out)
                .count();
            let held = stands
                .iter()
                .filter(|s| s.site == index && s.row.held_out)
                .count();
            assert!(dev >= 100 && held >= 100, "{}: {dev} and {held}", site.code);
        }
        // One stem on the four microplots stands for about 185 stems per hectare.
        let smallest = stands
            .iter()
            .flat_map(|s| s.ingrowth)
            .filter(|&v| v > 0.0)
            .fold(f64::INFINITY, f64::min);
        assert!((smallest - 185.2).abs() < 1.0, "{smallest}");
        Ok(())
    }

    #[test]
    fn a_region_conserves_and_matches_its_development_mean() -> Result<()> {
        let stands = load()?;
        let all = pooled(&stands);
        let site = &SITES[1];
        let weather = load_weather_by_year(site.weather)?;
        let dev: Vec<&Stand> = stands
            .iter()
            .filter(|s| s.site == 1 && !s.row.held_out)
            .collect();
        let d = develop(site, &dev, &weather, &FROZEN)?;
        let result = score(site, "development", &dev, &d, &all, &weather, &FROZEN)?;
        assert_eq!(result["floor_met"], true);
        assert!(result["mean_bias_fraction"].as_f64().unwrap().abs() < 0.05);
        Ok(())
    }
}
