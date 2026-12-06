//! Understory light evaluation at Forest of Seu Nico (Viçosa, MG; `seu-nico-light`): compares
//! 1D subplot canopy columns (nothing fitted) against hemispherical-photo openness and effective
//! LAI. Subplots 001-050 are development and 051-100 held out (unread).
//!
//! Dataset provenance, field caveats, and split log: `data/sites/vicosa-seu-nico/PROVENANCE.md`.
pub(crate) mod geometry;
use super::{Errors, Result, Value, crown::optical_column, json};
use ecosim::{
    Metres, Tick, checksum,
    living::{AllometricRule, Form, LAYERED_EXTINCTION, Run},
};
use serde::Deserialize;
use std::collections::BTreeMap;

const TREES: &[u8] = include_bytes!("../../../../data/sites/vicosa-seu-nico/trees.csv");
const SUBPLOTS: &[u8] = include_bytes!("../../../../data/sites/vicosa-seu-nico/subplots.csv");
pub(crate) const PROTOCOL: &str = "seu-nico-light";
const SOURCE: &str = "https://doi.org/10.3897/BDJ.3.e5425";
const SUBPLOT_M2: f64 = 100.;
const SENSOR_HEIGHT_M: f64 = 1.;
const LAST_DEVELOPMENT_SUBPLOT: u32 = 50;
const RESIDUAL_LIMIT: f64 = 1e-6;

#[derive(Deserialize)]
struct TreeRow {
    subplot: String,
    family: String,
    dbh_2010_m: Option<f64>,
    basal_area_2010_m2: Option<f64>,
    height_2010_m: Option<f64>,
}

#[derive(Deserialize)]
struct SubplotRow {
    subplot: String,
    canopy_openness_pct: f64,
    lai_effective_0_60: f64,
}

#[derive(Clone)]
struct Subplot {
    number: u32,
    openness_pct: f64,
    effective_lai: f64,
    /// Leaf area the engine's default rule gives the subplot's trees, m².
    leaf_area_m2: f64,
    basal_area_m2_ha: f64,
    trees: usize,
}

impl Subplot {
    fn leaf_area_index(&self) -> f64 {
        self.leaf_area_m2 / SUBPLOT_M2
    }
    fn development(&self) -> bool {
        self.number <= LAST_DEVELOPMENT_SUBPLOT
    }
}

fn form(family: &str) -> Form {
    if family == "Arecaceae" {
        Form::Palm
    } else {
        Form::Tree
    }
}

fn load(trees: &[u8], subplots: &[u8]) -> Result<Vec<Subplot>> {
    let mut out = BTreeMap::new();
    for row in csv::Reader::from_reader(subplots).deserialize() {
        let row: SubplotRow = row?;
        let number: u32 = row.subplot.parse()?;
        out.insert(
            number,
            Subplot {
                number,
                openness_pct: row.canopy_openness_pct,
                effective_lai: row.lai_effective_0_60,
                leaf_area_m2: 0.,
                basal_area_m2_ha: 0.,
                trees: 0,
            },
        );
    }
    for row in csv::Reader::from_reader(trees).deserialize() {
        let row: TreeRow = row?;
        if row.dbh_2010_m.is_none() {
            continue;
        }
        let (Some(height), Some(basal_area)) = (row.height_2010_m, row.basal_area_2010_m2) else {
            return Err("a tree of the 2010 census lacks height or basal area".into());
        };
        let subplot = out
            .get_mut(&row.subplot.parse()?)
            .ok_or("a tree stands in an unlisted subplot")?;
        subplot.leaf_area_m2 +=
            AllometricRule::default_for_form(form(&row.family)).target_leaf_area_m2(height);
        subplot.basal_area_m2_ha += basal_area * 10_000. / SUBPLOT_M2;
        subplot.trees += 1;
    }
    if out.len() != 100 {
        return Err("expected one hundred subplots".into());
    }
    Ok(out.into_values().collect())
}

/// What the engine's canopy column says at the sensor.
struct Column {
    leaf_area_index: f64,
    transmission: f64,
    state: String,
    carbon_residual: f64,
    water_residual: f64,
}

fn column(leaf_area_index: f64) -> Result<Column> {
    let mut scene = optical_column(
        leaf_area_index,
        LAYERED_EXTINCTION,
        "Leaf area of the subplot's trees from the engine's default allometric rule at their recorded heights, over 100 m². Extinction of layered-canopy.",
        SENSOR_HEIGHT_M + 1.,
    )?;
    let forcing = &mut scene["environment"]["forcing"][0];
    forcing["direct_normal_ppfd"] = json!(0.);
    forcing["diffuse_horizontal_ppfd"] = json!(1.);
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    let profile = run.crown_profile(Metres(0.5), Metres(0.5), &[Metres(SENSOR_HEIGHT_M)])?;
    let reading = &profile.readings[0];
    let (above, transmission) = (
        reading.leaf_area_index_above,
        reading.ppfd / profile.open_ppfd,
    );
    let state = run.seek(at)?;
    Ok(Column {
        leaf_area_index: above,
        transmission,
        state: state.hash()?,
        carbon_residual: state.budget.carbon_residual_mol_c,
        water_residual: state.budget.water_residual_m3,
    })
}

/// Least-squares line `(intercept, slope)`; flat at the mean when `x` does not vary.
fn line(points: &[(f64, f64)]) -> (f64, f64) {
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let slope = if sxx > 0. { sxy / sxx } else { 0. };
    (my - slope * mx, slope)
}

fn correlation(pairs: &[(f64, f64)]) -> Option<f64> {
    let n = pairs.len() as f64;
    let (mx, my) = (
        pairs.iter().map(|p| p.0).sum::<f64>() / n,
        pairs.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let sxx: f64 = pairs.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let syy: f64 = pairs.iter().map(|p| (p.1 - my).powi(2)).sum();
    let sxy: f64 = pairs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    (sxx > 0. && syy > 0.).then(|| sxy / (sxx * syy).sqrt())
}

/// Everything taken from the development subplots.
struct Development {
    mean_openness: f64,
    mean_effective_lai: f64,
    openness_on_basal_area: (f64, f64),
    openness_on_stems: (f64, f64),
    lai_on_basal_area: (f64, f64),
    lai_on_stems: (f64, f64),
    /// Multiplier on leaf area at which mean transmission equals mean measured openness.
    leaf_area_rating: f64,
}

impl Development {
    fn new(subplots: &[&Subplot]) -> Result<Self> {
        if subplots.is_empty() || subplots.iter().any(|s| !s.development()) {
            return Err("development fit needs development subplots only".into());
        }
        let n = subplots.len() as f64;
        let mean_openness = subplots.iter().map(|s| s.openness_pct).sum::<f64>() / n;
        let pairs = |x: fn(&Subplot) -> f64, y: fn(&Subplot) -> f64| -> Vec<(f64, f64)> {
            subplots.iter().map(|s| (x(s), y(s))).collect()
        };
        let simulated = |scale: f64| {
            subplots
                .iter()
                .map(|s| 100. * (-LAYERED_EXTINCTION * scale * s.leaf_area_index()).exp())
                .sum::<f64>()
                / n
        };
        // Mean transmission falls as the multiplier rises; bisect in log space.
        let (mut low, mut high) = (1e-3_f64, 1e3_f64);
        if simulated(low) < mean_openness || simulated(high) > mean_openness {
            return Err("no leaf-area rating reproduces the development mean".into());
        }
        for _ in 0..200 {
            let mid = (low * high).sqrt();
            if simulated(mid) > mean_openness {
                low = mid;
            } else {
                high = mid;
            }
        }
        Ok(Self {
            mean_openness,
            mean_effective_lai: subplots.iter().map(|s| s.effective_lai).sum::<f64>() / n,
            openness_on_basal_area: line(&pairs(|s| s.basal_area_m2_ha, |s| s.openness_pct)),
            openness_on_stems: line(&pairs(|s| s.trees as f64, |s| s.openness_pct)),
            lai_on_basal_area: line(&pairs(|s| s.basal_area_m2_ha, |s| s.effective_lai)),
            lai_on_stems: line(&pairs(|s| s.trees as f64, |s| s.effective_lai)),
            leaf_area_rating: (low * high).sqrt(),
        })
    }
}

fn best(rivals: &Value) -> Result<(String, f64)> {
    rivals
        .as_object()
        .ok_or("rivals")?
        .iter()
        .filter_map(|(name, m)| Some((name.clone(), m["rmse"].as_f64()?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or_else(|| "no rival".into())
}

fn score(role: &str, subplots: &[&Subplot], development: &Development) -> Result<Value> {
    let at = |l: (f64, f64), x: f64| l.0 + l.1 * x;
    // Engine, development mean, basal-area line, stem-count line.
    let mut openness: [Errors; 4] = Default::default();
    let mut lai: [Errors; 4] = Default::default();
    let mut rated = Errors::default();
    let (mut openness_pairs, mut lai_pairs) = (Vec::new(), Vec::new());
    let (mut carbon, mut water) = (0.0_f64, 0.0_f64);
    let mut reproducible = true;
    let mut positive = true;
    let mut sums = [0.0_f64; 5];
    for s in subplots {
        positive &= s.leaf_area_index() > 0.;
        let engine = column(s.leaf_area_index())?;
        reproducible &= column(s.leaf_area_index())?.state == engine.state;
        let with_rating = column(development.leaf_area_rating * s.leaf_area_index())?;
        for c in [&engine, &with_rating] {
            carbon = carbon.max(c.carbon_residual.abs());
            water = water.max(c.water_residual.abs());
        }
        let stems = s.trees as f64;
        let simulated = 100. * engine.transmission;
        openness[0].add(simulated, s.openness_pct);
        openness[1].add(development.mean_openness, s.openness_pct);
        openness[2].add(
            at(development.openness_on_basal_area, s.basal_area_m2_ha),
            s.openness_pct,
        );
        openness[3].add(at(development.openness_on_stems, stems), s.openness_pct);
        lai[0].add(engine.leaf_area_index, s.effective_lai);
        lai[1].add(development.mean_effective_lai, s.effective_lai);
        lai[2].add(
            at(development.lai_on_basal_area, s.basal_area_m2_ha),
            s.effective_lai,
        );
        lai[3].add(at(development.lai_on_stems, stems), s.effective_lai);
        rated.add(100. * with_rating.transmission, s.openness_pct);
        openness_pairs.push((simulated, s.openness_pct));
        lai_pairs.push((engine.leaf_area_index, s.effective_lai));
        for (sum, value) in sums.iter_mut().zip([
            simulated,
            s.openness_pct,
            engine.leaf_area_index,
            s.effective_lai,
            100. * with_rating.transmission,
        ]) {
            *sum += value;
        }
    }
    let n = subplots.len() as f64;
    let means = sums.map(|v| v / n);
    // Diagnostic added after the development run: all the subplots' leaves as one stand.
    let pooled = column(subplots.iter().map(|s| s.leaf_area_index()).sum::<f64>() / n)?;
    carbon = carbon.max(pooled.carbon_residual.abs());
    water = water.max(pooled.water_residual.abs());
    let floor = carbon <= RESIDUAL_LIMIT && water <= RESIDUAL_LIMIT && reproducible && positive;
    let rivals = |e: &[Errors; 4]| -> Result<Value> {
        Ok(json!({
            "development_mean": e[1].metrics()?,
            "basal_area_line": e[2].metrics()?,
            "stem_count_line": e[3].metrics()?,
        }))
    };
    let summary =
        |engine: &Value, rivals: &Value, simulated: f64, measured: f64| -> Result<Value> {
            let (name, rival) = best(rivals)?;
            let rmse = engine["rmse"].as_f64().ok_or("engine error")?;
            Ok(json!({
                "best_rival": name,
                "engine_over_best_rival": rmse / rival,
                "mean_ratio": simulated / measured,
                "floor_met": floor,
            }))
        };
    let support = |fitted: &str| {
        format!(
            "{} {role} subplots of 10 × 10 m in one hectare of old-growth forest at Viçosa, one photograph each; {fitted}",
            subplots.len()
        )
    };
    let (openness_engine, openness_rivals) = (openness[0].metrics()?, rivals(&openness)?);
    let (lai_engine, lai_rivals) = (lai[0].metrics()?, rivals(&lai)?);
    let openness_summary = summary(&openness_engine, &openness_rivals, means[0], means[1])?;
    let lai_summary = summary(&lai_engine, &lai_rivals, means[2], means[3])?;
    Ok(json!({
        "subplots": subplots.len(),
        "floor": {
            "largest_carbon_residual_mol_c": carbon,
            "largest_water_residual_m3": water,
            "two_runs_identical": reproducible,
            "every_subplot_has_leaf_area": positive,
            "met": floor,
        },
        "means": {
            "engine_openness_pct": means[0],
            "measured_openness_pct": means[1],
            "engine_leaf_area_index": means[2],
            "measured_effective_leaf_area_index": means[3],
            "rated_engine_openness_pct": means[4],
        },
        "correlation": {
            "openness": correlation(&openness_pairs),
            "leaf_area_index": correlation(&lai_pairs),
        },
        "pooled_as_one_stand": {
            "note": "diagnostic added after the development run: one column holding the mean leaf area index of these subplots, against their mean measurements",
            "engine_leaf_area_index": pooled.leaf_area_index,
            "engine_openness_pct": 100. * pooled.transmission,
            "measured_openness_pct": means[1],
            "measured_effective_leaf_area_index": means[3],
        },
        "openness_summary": openness_summary,
        "leaf_area_index_summary": lai_summary,
        "openness": {
            "target": format!("seu-nico-light ({role}) canopy openness, nothing fitted"),
            "units": "% of sky",
            "support": support("engine default leaf-area rule and extinction, own subplot only"),
            "model": openness_engine,
            "baselines": openness_rivals.clone(),
        },
        "effective_leaf_area_index": {
            "target": format!("seu-nico-light ({role}) leaf area index above 1 m, nothing fitted"),
            "units": "m²/m²",
            "support": support("engine default leaf-area rule against the photograph's effective value"),
            "model": lai_engine,
            "baselines": lai_rivals,
        },
        "openness_rated": {
            "target": format!("seu-nico-light ({role}) canopy openness, one leaf-area rating fitted at the site"),
            "units": "% of sky",
            "support": support("one multiplier on leaf area fitted to the development subplots"),
            "model": rated.metrics()?,
            "baselines": openness_rivals,
        },
    }))
}

fn evaluate(trees: &[u8], subplots: &[u8], held_out: bool) -> Result<Value> {
    let all = load(trees, subplots)?;
    let (dev, held): (Vec<&Subplot>, Vec<&Subplot>) = all.iter().partition(|s| s.development());
    let development = Development::new(&dev)?;
    let line = |l: (f64, f64)| json!({"intercept": l.0, "slope": l.1});
    let tree = AllometricRule::default_for_form(Form::Tree);
    let palm = AllometricRule::default_for_form(Form::Palm);
    let mut report = json!({
        "protocol": PROTOCOL,
        "status": "frozen before any light value was compared; the engine fits nothing",
        "source": SOURCE,
        "data_sha256": {"trees": checksum(trees), "subplots": checksum(subplots)},
        "scorer_sha256": checksum(include_bytes!("seu_nico_light.rs")),
        "split": "subplots 001 to 050 development, 051 to 100 held out",
        "engine": {
            "leaf_area_rule": "allometric-growth default for the form at the recorded height",
            "tree": {"max_leaf_area_m2": tree.max_leaf_area_m2, "max_height_m": tree.max_height_m, "exponent": tree.leaf_area_exponent},
            "palm": {"max_leaf_area_m2": palm.max_leaf_area_m2, "max_height_m": palm.max_height_m, "exponent": palm.leaf_area_exponent},
            "extinction": LAYERED_EXTINCTION,
            "sensor_height_m": SENSOR_HEIGHT_M,
        },
        "fitted_on_development": {
            "mean_openness_pct": development.mean_openness,
            "mean_effective_leaf_area_index": development.mean_effective_lai,
            "openness_on_basal_area_m2_ha": line(development.openness_on_basal_area),
            "openness_on_stem_count": line(development.openness_on_stems),
            "leaf_area_index_on_basal_area_m2_ha": line(development.lai_on_basal_area),
            "leaf_area_index_on_stem_count": line(development.lai_on_stems),
            "leaf_area_rating": development.leaf_area_rating,
        },
        "development": score("development", &dev, &development)?,
    });
    if held_out {
        report["held_out"] = score("held-out", &held, &development)?;
    }
    Ok(report)
}

pub(crate) fn report(held_out: bool) -> Result<Value> {
    evaluate(TREES, SUBPLOTS, held_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_runs_through_the_engine_and_follows_its_extinction() -> Result<()> {
        let c = column(4.)?;
        assert!((c.leaf_area_index - 4.).abs() < 1e-12);
        assert!((c.transmission - (-LAYERED_EXTINCTION * 4.0_f64).exp()).abs() < 1e-12);
        assert!(c.carbon_residual.abs() <= RESIDUAL_LIMIT);
        assert_eq!(c.state, column(4.)?.state);
        Ok(())
    }

    #[test]
    fn held_out_measurements_reach_neither_the_rivals_nor_the_rating() -> Result<()> {
        let mut rows: Vec<Vec<String>> = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(SUBPLOTS)
            .records()
            .map(|r| r.map(|r| r.iter().map(str::to_owned).collect()))
            .collect::<std::result::Result<_, _>>()?;
        let openness = rows[0]
            .iter()
            .position(|h| h == "canopy_openness_pct")
            .unwrap();
        let lai = rows[0]
            .iter()
            .position(|h| h == "lai_effective_0_60")
            .unwrap();
        for row in rows.iter_mut().skip(1) {
            if row[0].parse::<u32>()? > LAST_DEVELOPMENT_SUBPLOT {
                row[openness] = "50".into();
                row[lai] = "0.5".into();
            }
        }
        let mut writer = csv::Writer::from_writer(Vec::new());
        for row in &rows {
            writer.write_record(row)?;
        }
        let changed = evaluate(TREES, &writer.into_inner()?, false)?;
        let original = evaluate(TREES, SUBPLOTS, false)?;
        assert_eq!(
            changed["fitted_on_development"],
            original["fitted_on_development"]
        );
        assert_eq!(changed["development"], original["development"]);
        assert!(original.get("held_out").is_none());
        Ok(())
    }

    #[test]
    fn palms_take_the_palm_rule_and_the_split_is_by_subplot_number() -> Result<()> {
        assert_eq!(form("Arecaceae"), Form::Palm);
        assert_eq!(form("Lauraceae"), Form::Tree);
        let all = load(TREES, SUBPLOTS)?;
        assert_eq!(all.iter().filter(|s| s.development()).count(), 50);
        assert_eq!(all.iter().map(|s| s.trees).sum::<usize>(), 2529);
        Ok(())
    }
}
