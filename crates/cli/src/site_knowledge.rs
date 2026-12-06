//! Site-knowledge project authoring and local tree growth-pace calibration (roadmap item A6).
//!
//! - `nature apply-site-knowledge SCENARIO SITE_JSON` applies soil depth/texture/AWC layers,
//!   per-plant/profile/form rooting depths (`rooting_depth_m`), and plant-specific seasonal
//!   canopy loss rules (`seasonal-canopy`) to a project scenario and validates through `Run`.
//!   A layer is stated as plant-available water. Where the scenario declares the water and
//!   energy physiology, which keeps a share of every store below wilting point, the store is
//!   enlarged so that what roots can extract equals the stated figure.
//! - `nature fit-growth-pace SCENARIO [--out PATH]` fits one multiplier on light-saturated
//!   photosynthesis through `Run` so that the mean simulated diameter growth of the tagged
//!   trees over the first whole years of the scenario equals their mean measured growth
//!   between the two visits before it. The fit is in-sample and the weather of the two
//!   periods differs; it has not been scored against trees it did not see. It is refused
//!   below ten trees, below one year measured or simulated, when the measured mean is not
//!   positive, and when the fit stops at a bound or misses the measured mean by more than 10%.
use ecosim::{
    Tick, checksum,
    living::{
        GROWTH_CALIBRATION_STATUS, GrowthCalibration, MAX_CALIBRATION_MEAN_GAP,
        MIN_CALIBRATION_TREES, MIN_CALIBRATION_YEARS, Run, SeasonalCanopyConfig,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SECONDS_PER_YEAR_F64: f64 = 365.25 * 86_400.0;
/// Exponent of wood carbon on stem diameter. Chosen: the inventory's own carbon against
/// diameter gave 2.51 to 2.56 on the development trees of `data/sites/fia-trees`. No
/// published source was checked for it.
const WOOD_DIAMETER_EXPONENT: f64 = 2.5;
/// Search range of the capacity multiplier. A fit that ends at either end is refused.
const PACE_BOUNDS: (f64, f64) = (0.02, 6.0);
const WHOLE_YEAR_S: i64 = 365 * 86_400;
/// Range a fitted light-saturated capacity must stay in, µmol CO₂ m⁻² s⁻¹. Chosen, not
/// sourced: the leaf responses shipped with the project run from 4 to 18, and the three
/// sites of the tree-growth test fitted 8.5 to 10.4. A fit outside it is absorbing some
/// other error.
const PLAUSIBLE_CAPACITY: (f64, f64) = (2.0, 30.0);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteKnowledgeSpec {
    protocol: String,
    #[serde(default)]
    soil: Option<SiteSoilSpec>,
    #[serde(default)]
    rooting_depths: Vec<RootingDepthSpec>,
    #[serde(default)]
    default_rooting_depths: bool,
    #[serde(default)]
    seasonal_canopy: Option<SeasonalCanopyConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteSoilSpec {
    layers: Vec<SiteSoilLayerSpec>,
    #[serde(default = "default_initial_wetness")]
    initial_wetness: f64,
    #[serde(default)]
    texture: Option<String>,
    #[serde(default)]
    source: Option<String>,
}

fn default_initial_wetness() -> f64 {
    0.70
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteSoilLayerSpec {
    thickness_m: f64,
    #[serde(default)]
    awc_m3_m3: Option<f64>,
    #[serde(default)]
    texture: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RootingDepthSpec {
    #[serde(default)]
    plant_id: Option<u32>,
    #[serde(default)]
    leaf_profile: Option<u32>,
    #[serde(default)]
    form: Option<String>,
    depth_m: f64,
}

/// Plant-available water (field capacity minus wilting point, m³ water / m³ soil) by soil
/// texture class: the midpoint of the range in FAO Irrigation and Drainage Paper 56,
/// Table 19 (Allen et al. 1998). The table has no clay loam or sandy clay class; state
/// `awc_m3_m3` for those.
pub(crate) fn texture_awc_m3_m3(texture: &str) -> Result<f64> {
    match texture
        .trim()
        .to_ascii_lowercase()
        .replace(' ', "_")
        .as_str()
    {
        "sand" => Ok(0.08),             // 0.05 to 0.11
        "loamy_sand" => Ok(0.09),       // 0.06 to 0.12
        "sandy_loam" => Ok(0.13),       // 0.11 to 0.15
        "loam" => Ok(0.155),            // 0.13 to 0.18
        "silt_loam" => Ok(0.16),        // 0.13 to 0.19
        "silt" => Ok(0.18),             // 0.16 to 0.20
        "silty_clay_loam" => Ok(0.155), // 0.13 to 0.18
        "silty_clay" => Ok(0.16),       // 0.13 to 0.19
        "clay" => Ok(0.16),             // 0.12 to 0.20
        other => Err(format!(
            "no plant-available water preset for soil texture '{other}'; the presets are sand, \
             loamy_sand, sandy_loam, loam, silt_loam, silt, silty_clay_loam, silty_clay and clay \
             (FAO-56 Table 19). State awc_m3_m3 for any other soil."
        )
        .into()),
    }
}

/// Rooting depths used when a project asks for defaults. Chosen, not sourced: trees deep,
/// palms intermediate, herbs and grasses shallow. State measured depths where they exist.
fn default_rooting_depth_for_form(form: &str) -> f64 {
    match form {
        "tree" => 2.5,
        "palm" => 1.5,
        _ => 0.5,
    }
}

pub(crate) fn apply_site_knowledge_bytes(base: &[u8], spec_bytes: &[u8]) -> Result<Vec<u8>> {
    let base_run = Run::from_json(base)?;
    let spec: SiteKnowledgeSpec = serde_json::from_slice(spec_bytes)?;
    if spec.protocol != "site-knowledge" {
        return Err("expected protocol \"site-knowledge\"".into());
    }

    let mut doc: Value = serde_json::from_slice(base)?;
    let cells = base_run.garden().grid().cells()?;
    // Share of a store the water and energy physiology keeps below wilting point. Roots
    // cannot take it, so a layer stated as plant-available water needs a larger store.
    let wilting_share = match doc.get("water_energy_physiology") {
        Some(physiology) if !physiology.is_null() => physiology
            .get("wilting_capacity_fraction")
            .and_then(Value::as_f64)
            .unwrap_or(ecosim::living::DEFAULT_WILTING_CAPACITY_FRACTION),
        _ => 0.0,
    };

    // 1. Soil depth, texture, and available water capacity layers.
    let mut layered_soil = doc.get("soil_profile").is_some_and(|v| !v.is_null());
    if let Some(soil) = &spec.soil {
        if soil.layers.is_empty() || soil.layers.len() > 32 {
            return Err("site soil must specify 1 to 32 layers".into());
        }
        if !soil.initial_wetness.is_finite() || !(0.0..=1.0).contains(&soil.initial_wetness) {
            return Err("soil initial_wetness must be in [0, 1]".into());
        }
        let mut resolved = Vec::with_capacity(soil.layers.len());
        for layer in &soil.layers {
            if !layer.thickness_m.is_finite() || layer.thickness_m <= 0.0 {
                return Err("soil layer thickness_m must be positive".into());
            }
            let awc = match (
                layer.awc_m3_m3,
                layer.texture.as_deref(),
                soil.texture.as_deref(),
            ) {
                (Some(v), _, _) => v,
                (None, Some(t), _) | (None, None, Some(t)) => texture_awc_m3_m3(t)?,
                (None, None, None) => {
                    return Err("each soil layer needs awc_m3_m3 or a texture class".into());
                }
            };
            if !awc.is_finite() || awc <= 0.0 || awc > 0.65 {
                return Err("soil layer awc_m3_m3 must be in (0, 0.65]".into());
            }
            if awc / (1.0 - wilting_share) > 0.65 {
                return Err(format!(
                    "a layer with {awc} m³/m³ of plant-available water implies a field capacity \\
                     of {:.2} m³/m³ under this scenario's wilting share of {wilting_share}; no \\
                     soil holds that",
                    awc / (1.0 - wilting_share)
                )
                .into());
            }
            let available_m = layer.thickness_m * awc;
            let cap_m = available_m / (1.0 - wilting_share);
            // `initial_wetness` is the share of the plant-available water present at the start.
            let init_m = cap_m - available_m * (1.0 - soil.initial_wetness);
            resolved.push((layer.thickness_m, cap_m, init_m));
        }

        let env = doc
            .get_mut("environment")
            .and_then(Value::as_object_mut)
            .ok_or("scenario missing environment object")?;
        let (surf_thick, surf_cap, surf_init) = resolved[0];
        env.insert("capacity_m".to_owned(), json!(vec![surf_cap; cells]));
        env.insert("initial_water_m".to_owned(), json!(vec![surf_init; cells]));

        if resolved.len() > 1 {
            let lower: Vec<Value> = resolved[1..]
                .iter()
                .map(|&(thick, cap, init)| {
                    json!({
                        "thickness_m": thick,
                        "capacity_m": vec![cap; cells],
                        "initial_water_m": vec![init; cells],
                    })
                })
                .collect();
            let mut profile = serde_json::Map::new();
            profile.insert("surface_thickness_m".to_owned(), json!(surf_thick));
            profile.insert("lower".to_owned(), Value::Array(lower));
            if let Some(tex) = &soil.texture {
                profile.insert("texture".to_owned(), json!(tex));
            }
            if let Some(src) = &soil.source {
                profile.insert("source".to_owned(), json!(src));
            }
            if let Some(limit) = doc
                .get("soil_profile")
                .and_then(|p| p.get("root_extraction_limit"))
                .cloned()
                && !limit.is_null()
            {
                profile.insert("root_extraction_limit".to_owned(), limit);
            }
            doc.as_object_mut()
                .ok_or("scenario root must be an object")?
                .insert("soil_profile".to_owned(), Value::Object(profile));
            layered_soil = true;
        } else {
            // A one-layer soil has no profile. Plants that state root shares by layer, or
            // a rooting depth, need one.
            let layered_plants = doc
                .get("plants")
                .and_then(Value::as_array)
                .map_or(0, |plants| {
                    plants
                        .iter()
                        .filter(|p| {
                            p.get("roots").is_some_and(|v| !v.is_null())
                                || p.get("rooting_depth_m").is_some_and(|v| !v.is_null())
                        })
                        .count()
                });
            if layered_soil && layered_plants > 0 {
                return Err(format!(
                    "this project has a layered soil and {layered_plants} plants that state \
                     their roots by layer or depth; a one-layer soil would drop the layers. \
                     State two or more layers"
                )
                .into());
            }
            if soil.texture.is_some() || soil.source.is_some() {
                eprintln!(
                    "note: a one-layer soil has no profile record, so its texture and source \
                     are not stored; state two or more layers to keep them"
                );
            }
            doc.as_object_mut()
                .ok_or("scenario root must be an object")?
                .remove("soil_profile");
            layered_soil = false;
        }
    }
    // Bottom of the authored or existing soil, where it is layered.
    let soil_depth_m = doc
        .get("soil_profile")
        .filter(|p| !p.is_null())
        .and_then(|p| {
            let surface = p.get("surface_thickness_m")?.as_f64()?;
            let lower: f64 = p
                .get("lower")?
                .as_array()?
                .iter()
                .filter_map(|l| l.get("thickness_m")?.as_f64())
                .sum();
            Some(surface + lower)
        });
    if !layered_soil && (!spec.rooting_depths.is_empty() || spec.default_rooting_depths) {
        eprintln!(
            "note: rooting depths have no effect on a one-layer soil; every plant draws on \
             the whole store"
        );
    }

    // 2. Plant rooting depths (`plant_id > leaf_profile > form`).
    for rule in &spec.rooting_depths {
        let selectors = u8::from(rule.plant_id.is_some())
            + u8::from(rule.leaf_profile.is_some())
            + u8::from(rule.form.is_some());
        if selectors != 1
            || !rule.depth_m.is_finite()
            || rule.depth_m <= 0.0
            || rule.depth_m > 100.0
        {
            return Err("invalid rooting_depth rule".into());
        }
        if let Some(bottom) = soil_depth_m
            && rule.depth_m > bottom + 1e-9
        {
            return Err(format!(
                "a rooting depth of {} m is deeper than the {bottom} m of soil this project \
                 describes; state a deeper soil or a shallower rooting depth",
                rule.depth_m
            )
            .into());
        }
    }
    if let Some(plants) = doc.get_mut("plants").and_then(Value::as_array_mut) {
        for plant in plants {
            let obj = plant
                .as_object_mut()
                .ok_or("plant entry must be an object")?;
            let pid = obj.get("id").and_then(Value::as_u64).map(|v| v as u32);
            let prof = obj
                .get("leaf_profile")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let form = obj.get("form").and_then(Value::as_str).unwrap_or("");
            let matched = spec
                .rooting_depths
                .iter()
                .find(|r| r.plant_id.is_some() && r.plant_id == pid)
                .or_else(|| {
                    spec.rooting_depths
                        .iter()
                        .find(|r| r.leaf_profile.is_some() && r.leaf_profile == prof)
                })
                .or_else(|| {
                    spec.rooting_depths
                        .iter()
                        .find(|r| r.form.as_deref() == Some(form))
                });
            if let Some(rule) = matched {
                obj.remove("roots");
                obj.insert("rooting_depth_m".to_owned(), json!(rule.depth_m));
            } else if layered_soil
                && spec.default_rooting_depths
                && obj.get("roots").is_none()
                && obj.get("root_zone").is_none()
                && obj.get("rooting_depth_m").is_none()
            {
                // A default reaches no deeper than the soil does.
                let depth =
                    default_rooting_depth_for_form(form).min(soil_depth_m.unwrap_or(f64::INFINITY));
                obj.insert("rooting_depth_m".to_owned(), json!(depth));
            }
        }
    }

    // 3. Plant-specific seasonal canopy loss (`seasonal-canopy`).
    if let Some(seasonal) = &spec.seasonal_canopy {
        doc.as_object_mut()
            .ok_or("scenario root must be an object")?
            .insert(
                "seasonal_canopy".to_owned(),
                serde_json::to_value(seasonal)?,
            );
    }

    let out = serde_json::to_vec_pretty(&doc)?;
    Run::from_json(&out)?;
    Ok(out)
}

pub(crate) fn apply_site_knowledge(base: &[u8], spec_bytes: &[u8]) -> Result<()> {
    let bytes = apply_site_knowledge_bytes(base, spec_bytes)?;
    std::io::stdout().lock().write_all(&bytes)?;
    Ok(())
}

struct MeasuredStem {
    plant_id: u32,
    tag: String,
    opening_dbh_cm: f64,
    obs_cm_per_year: f64,
}

fn scale_scenario_capacity(base_doc: &Value, pace_multiplier: f64) -> Result<(Value, f64)> {
    let mut doc = base_doc.clone();
    let base_cap = doc["leaf_response"]["gross_capacity_umol_co2_m2_s"]
        .as_f64()
        .ok_or("scenario missing leaf_response.gross_capacity_umol_co2_m2_s")?;
    let fitted_cap = base_cap * pace_multiplier;
    doc["leaf_response"]["gross_capacity_umol_co2_m2_s"] = json!(fitted_cap);

    if let Some(profiles) = doc.get_mut("leaf_profiles").and_then(Value::as_array_mut) {
        for p in profiles {
            if let Some(v) = p
                .get("gross_capacity_umol_co2_m2_s")
                .and_then(Value::as_f64)
            {
                p["gross_capacity_umol_co2_m2_s"] = json!(v * pace_multiplier);
            }
        }
    }
    if let Some(profiles) = doc
        .get_mut("direct_leaf_profiles")
        .and_then(Value::as_array_mut)
    {
        for p in profiles {
            if let Some(v) = p
                .get("leaf_response")
                .and_then(|lr| lr.get("gross_capacity_umol_co2_m2_s"))
                .and_then(Value::as_f64)
            {
                p["leaf_response"]["gross_capacity_umol_co2_m2_s"] = json!(v * pace_multiplier);
            }
        }
    }
    Ok((doc, fitted_cap))
}

fn evaluate_pace(
    base_doc: &Value,
    stems: &[MeasuredStem],
    eval_end: Tick,
    sim_years: f64,
    pace_multiplier: f64,
) -> Result<(f64, Vec<f64>, f64, f64)> {
    let (doc, _) = scale_scenario_capacity(base_doc, pace_multiplier)?;
    let bytes = serde_json::to_vec(&doc)?;
    let mut run = Run::from_json(&bytes)?;
    let open_wood: std::collections::BTreeMap<u32, f64> = run
        .state()
        .plants
        .iter()
        .map(|p| {
            let wood = p
                .organs
                .as_ref()
                .map_or(p.structural_mol_c, |o| o.wood_mol_c);
            (p.id.0, wood)
        })
        .collect();

    let state = run.seek(eval_end)?;
    let c_scale = 1.0 + state.stored_carbon_mol().abs() + state.budget.assimilation_mol_c.abs();
    let w_scale = 1.0 + state.total_soil_water_m3().abs() + state.budget.rain_m3.abs();
    let c_res = state.budget.carbon_residual_mol_c.abs() / c_scale;
    let w_res = state.budget.water_residual_m3.abs() / w_scale;

    let close_wood: std::collections::BTreeMap<u32, f64> = state
        .plants
        .iter()
        .map(|p| {
            let wood = p
                .organs
                .as_ref()
                .map_or(p.structural_mol_c, |o| o.wood_mol_c);
            (p.id.0, wood)
        })
        .collect();

    let mut sim_rates = Vec::with_capacity(stems.len());
    for stem in stems {
        let w0 = open_wood
            .get(&stem.plant_id)
            .copied()
            .ok_or_else(|| format!("opening plant {} missing", stem.plant_id))?;
        let w1 = close_wood
            .get(&stem.plant_id)
            .copied()
            .ok_or_else(|| format!("closing plant {} missing", stem.plant_id))?;
        let d1 = stem.opening_dbh_cm
            * (w1.max(1e-12) / w0.max(1e-12)).powf(1.0 / WOOD_DIAMETER_EXPONENT);
        sim_rates.push((d1 - stem.opening_dbh_cm) / sim_years);
    }
    let mean_sim = sim_rates.iter().sum::<f64>() / sim_rates.len() as f64;
    Ok((mean_sim, sim_rates, c_res, w_res))
}

pub(crate) fn fit_growth_pace_report(
    base: &[u8],
    out_path: Option<&str>,
) -> Result<(Value, Vec<u8>)> {
    let base_run = Run::from_json(base)?;
    let mut stems = Vec::new();
    let mut short_intervals = 0usize;
    let mut shortest_years = f64::INFINITY;
    for inv in base_run.initial_inventories() {
        for stem in &inv.stems {
            let Some(prior) = &stem.previous_dbh else {
                continue;
            };
            let Some(opening_dbh_cm) = stem.dbh_cm else {
                continue;
            };
            let dt_s = prior.opening_at_utc_s.0.abs_diff(prior.at_utc_s.0) as f64;
            let years = dt_s / SECONDS_PER_YEAR_F64;
            // 365 days count as a year, so two visits on the same calendar date pass.
            if dt_s < MIN_CALIBRATION_YEARS * WHOLE_YEAR_S as f64 {
                short_intervals += 1;
                continue;
            }
            shortest_years = shortest_years.min(dt_s / WHOLE_YEAR_S as f64);
            stems.push(MeasuredStem {
                plant_id: stem.plant_id.0,
                tag: stem.tag.clone(),
                opening_dbh_cm,
                obs_cm_per_year: (opening_dbh_cm - prior.dbh_cm) / years,
            });
        }
    }
    if stems.len() < MIN_CALIBRATION_TREES as usize {
        return Err(format!(
            "fit-growth-pace needs at least {MIN_CALIBRATION_TREES} tagged trees whose two diameter \
             visits are at least {MIN_CALIBRATION_YEARS} year apart; this project has {} ({} more \
             have a shorter interval). The growth forecast stays uncalibrated.",
            stems.len(),
            short_intervals
        )
        .into());
    }

    let start = base_run.garden().start();
    let end = base_run.garden().end_exclusive();
    // Whole years only, so that the window does not hold more of one season than another.
    let whole_years = ((end.0 - start.0) / WHOLE_YEAR_S).min(5);
    if (whole_years as f64) < MIN_CALIBRATION_YEARS {
        return Err(format!(
            "fit-growth-pace needs weather for at least {MIN_CALIBRATION_YEARS} whole year after \
             the scenario origin; this scenario covers {:.2} years. The growth forecast stays \
             uncalibrated.",
            (end.0 - start.0) as f64 / WHOLE_YEAR_S as f64
        )
        .into());
    }
    let eval_end = Tick(start.0 + whole_years * WHOLE_YEAR_S);
    if (eval_end.0 - start.0) % base_run.step_seconds() != 0 {
        return Err("a 365-day year is not a whole number of scenario steps".into());
    }
    let sim_years = (whole_years * WHOLE_YEAR_S) as f64 / SECONDS_PER_YEAR_F64;

    let mean_obs = stems.iter().map(|s| s.obs_cm_per_year).sum::<f64>() / stems.len() as f64;
    if mean_obs <= 0.0 {
        return Err(format!(
            "the measured mean diameter change of the {} trees is {mean_obs:.3} cm a year; a \
             photosynthetic capacity cannot be fitted to stems that did not grow on average",
            stems.len()
        )
        .into());
    }
    let base_doc: Value = serde_json::from_slice(base)?;
    let base_hash = checksum(base);

    // Deterministic bounded bisection over photosynthetic capacity multiplier through `Run`.
    let (mut lo, mut hi) = PACE_BOUNDS;
    let (mean_lo, _, _, _) = evaluate_pace(&base_doc, &stems, eval_end, sim_years, lo)?;
    let (mean_hi, _, _, _) = evaluate_pace(&base_doc, &stems, eval_end, sim_years, hi)?;

    let chosen_mult = if mean_obs <= mean_lo || mean_obs >= mean_hi {
        return Err(format!(
            "no capacity multiplier between {} and {} reproduces the measured mean of \
             {mean_obs:.3} cm a year (the engine gives {mean_lo:.3} to {mean_hi:.3}); the growth \
             forecast stays uncalibrated",
            PACE_BOUNDS.0, PACE_BOUNDS.1
        )
        .into());
    } else {
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            let (mean_mid, _, _, _) = evaluate_pace(&base_doc, &stems, eval_end, sim_years, mid)?;
            if mean_mid < mean_obs {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };

    let (mean_sim, sim_rates, c_res, w_res) =
        evaluate_pace(&base_doc, &stems, eval_end, sim_years, chosen_mult)?;
    if c_res >= 1e-9 || w_res >= 1e-9 {
        return Err("calibrated run failed mass or water conservation floor".into());
    }
    let mean_gap = (mean_sim - mean_obs).abs() / mean_obs;
    if mean_gap > MAX_CALIBRATION_MEAN_GAP {
        return Err(format!(
            "the fit did not converge: simulated mean {mean_sim:.3} against measured \
             {mean_obs:.3} cm a year, a gap of {:.0}% where {:.0}% is the limit",
            mean_gap * 100.0,
            MAX_CALIBRATION_MEAN_GAP * 100.0
        )
        .into());
    }

    let mse = stems
        .iter()
        .zip(&sim_rates)
        .map(|(s, &sim)| (sim - s.obs_cm_per_year).powi(2))
        .sum::<f64>()
        / stems.len() as f64;
    let rmse = mse.sqrt();

    let (mut calibrated_doc, fitted_cap) = scale_scenario_capacity(&base_doc, chosen_mult)?;
    if !(PLAUSIBLE_CAPACITY.0..=PLAUSIBLE_CAPACITY.1).contains(&fitted_cap) {
        return Err(format!(
            "matching the measured mean of {mean_obs:.3} cm a year needs a light-saturated \
             capacity of {fitted_cap:.1} µmol m⁻² s⁻¹, outside the plausible range of {} to {}; \
             the growth forecast stays uncalibrated",
            PLAUSIBLE_CAPACITY.0, PLAUSIBLE_CAPACITY.1
        )
        .into());
    }
    let calibration = GrowthCalibration {
        protocol: "site-growth-calibration".to_owned(),
        status: GROWTH_CALIBRATION_STATUS.to_owned(),
        fitted_trees: stems.len() as u32,
        shortest_measured_interval_years: shortest_years,
        simulated_years: (whole_years * WHOLE_YEAR_S) as f64 / WHOLE_YEAR_S as f64,
        pace_multiplier: chosen_mult,
        fitted_gross_capacity_umol_co2_m2_s: fitted_cap,
        mean_observed_cm_per_year: mean_obs,
        mean_simulated_cm_per_year: mean_sim,
        rmse_cm_per_year: rmse,
        base_scenario_sha256: base_hash.clone(),
        source_note: Some(
            "One site-level photosynthetic capacity fitted through Run so that mean simulated \
             diameter growth after the scenario origin equals the mean measured between the two \
             visits before it. In-sample; not scored against trees it did not see."
                .to_owned(),
        ),
    };
    calibrated_doc
        .as_object_mut()
        .ok_or("scenario root must be an object")?
        .insert(
            "growth_calibration".to_owned(),
            serde_json::to_value(&calibration)?,
        );
    let calibrated_bytes = serde_json::to_vec_pretty(&calibrated_doc)?;
    let calibrated_run = Run::from_json(&calibrated_bytes)?;

    if let Some(path) = out_path {
        std::fs::write(path, &calibrated_bytes)?;
    }

    let per_stem: Vec<Value> = stems
        .iter()
        .zip(&sim_rates)
        .map(|(s, &sim)| {
            json!({
                "plant_id": s.plant_id,
                "tag": s.tag,
                "opening_dbh_cm": s.opening_dbh_cm,
                "observed_cm_per_year": s.obs_cm_per_year,
                "simulated_cm_per_year": sim,
            })
        })
        .collect();

    let report = json!({
        "format": "site-growth-calibration",
        "base_scenario_sha256": base_hash,
        "calibrated_scenario_sha256": calibrated_run.input_hash(),
        "evaluation_window_years": sim_years,
        "closing_relative_carbon_residual": c_res,
        "closing_relative_water_residual": w_res,
        "stems_left_out_for_a_short_interval": short_intervals,
        "relative_gap_of_means": mean_gap,
        "accuracy": "In-sample fit of the mean. rmse_cm_per_year is measured on the fitted trees and is not a forecast error. This calibration has not been scored against held-out trees.",
        "guards": {
            "minimum_trees": MIN_CALIBRATION_TREES,
            "minimum_measured_interval_years": MIN_CALIBRATION_YEARS,
            "minimum_simulated_years": MIN_CALIBRATION_YEARS,
            "maximum_relative_gap_of_means": MAX_CALIBRATION_MEAN_GAP,
            "multiplier_bounds": [PACE_BOUNDS.0, PACE_BOUNDS.1],
            "plausible_capacity_umol_co2_m2_s": [PLAUSIBLE_CAPACITY.0, PLAUSIBLE_CAPACITY.1],
        },
        "calibration": calibration,
        "stems": per_stem,
    });
    Ok((report, calibrated_bytes))
}

pub(crate) fn fit_growth_pace(base: &[u8], out_path: Option<&str>) -> Result<()> {
    let (report, _) = fit_growth_pace_report(base, out_path)?;
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecosim::living::{
        BIOMECHANICAL_GROWTH_MODEL, LAYERED_CANOPY_MODEL, MODEL, PHYSIOLOGY_MODEL,
        SEASONAL_CANOPY_MODEL,
    };

    #[test]
    fn apply_site_knowledge_authors_layered_soil_rooting_depths_and_seasonal_canopy() -> Result<()>
    {
        let base = include_bytes!("../../../data/layered.json");
        // Enable organ allocation to exercise all three site-knowledge layers together.
        let mut doc: Value = serde_json::from_slice(base)?;
        doc["model"] = json!(MODEL);
        doc.as_object_mut()
            .unwrap()
            .remove("leaf_m2_per_mol_structural_c");
        doc["organ_allocation"] = json!({
            "initial": { "leaf_fraction": 0.15, "root_fraction": 0.20 },
            "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
            "leaf_m2_per_mol_leaf_c": 0.30,
            "one_sided_leaf_m2_per_crown_m2": 3.0,
            "wood_maintenance_per_day": 0.0001,
            "root_maintenance_per_day": 0.0005,
            "construction_yield": 0.75
        });
        let base_organs = serde_json::to_vec(&doc)?;

        let spec = json!({
            "protocol": "site-knowledge",
            "soil": {
                "texture": "loam",
                "source": "Auger survey A6",
                "initial_wetness": 0.75,
                "layers": [
                    { "thickness_m": 0.30, "texture": "sandy_loam" },
                    { "thickness_m": 1.70, "texture": "loam" }
                ]
            },
            "rooting_depths": [
                { "plant_id": 1, "depth_m": 2.0 }
            ],
            "default_rooting_depths": true,
            "seasonal_canopy": {
                "model": SEASONAL_CANOPY_MODEL,
                "provenance": "Site deciduous rule",
                "rules": [{
                    "plant_id": 1,
                    "trigger": {
                        "kind": "drought_deciduous",
                        "shed_below_wetness": 0.25,
                        "flush_above_wetness": 0.55
                    },
                    "shed_leaf_fraction": 0.90,
                    "flush_reserve_fraction": 0.40
                }]
            }
        });
        let derived = apply_site_knowledge_bytes(&base_organs, &serde_json::to_vec(&spec)?)?;
        let run = Run::from_json(&derived)?;
        let soil = run.site_soil_summary();
        assert_eq!(soil.total_depth_m, Some(2.0));
        assert_eq!(soil.texture.as_deref(), Some("loam"));
        assert_eq!(soil.source.as_deref(), Some("Auger survey A6"));
        // FAO-56 Table 19 midpoints: 0.30 m of sandy loam (0.13) over 1.70 m of loam (0.155).
        // 0.30 * 130 + 1.70 * 155 = 39 + 263.5 = 302.5 mm, all of it extractable because this
        // scenario has no wilting point.
        assert!((soil.mean_capacity_mm - 302.5).abs() < 1e-6);
        assert!((soil.mean_plant_available_mm - 302.5).abs() < 1e-6);

        // With the water and energy physiology, which keeps 45% of a store below wilting
        // point, the store is enlarged so that roots can still take the stated 302.5 mm.
        let mut with_physiology: Value = serde_json::from_slice(&base_organs)?;
        with_physiology["water_energy_physiology"] = json!({
            "model": PHYSIOLOGY_MODEL,
            "provenance": "Capacity convention test",
            "elevation_m": 100.0
        });
        for interval in with_physiology["environment"]["forcing"]
            .as_array_mut()
            .expect("forcing")
        {
            interval["air"] = json!({ "dry_bulb_k": 293.15, "relative_humidity": 0.6 });
            interval["wind_east_m_s"] = json!(2.0);
            interval["wind_north_m_s"] = json!(0.0);
        }
        let derived = apply_site_knowledge_bytes(
            &serde_json::to_vec(&with_physiology)?,
            &serde_json::to_vec(&spec)?,
        )?;
        let run = Run::from_json(&derived)?;
        let soil = run.site_soil_summary();
        assert!((soil.mean_plant_available_mm - 302.5).abs() < 1e-6);
        assert!((soil.mean_capacity_mm - 302.5 / 0.55).abs() < 1e-6);
        // Three quarters of the available water is present at the start.
        let grid = run.garden().grid();
        let area_m2 = grid.cells()? as f64 * grid.width_m.0 * grid.width_m.0;
        let water_mm = run.state().total_soil_water_m3() / area_m2 * 1000.0;
        assert!((water_mm - (302.5 / 0.55 - 0.25 * 302.5)).abs() < 1e-6);
        assert!(texture_awc_m3_m3("clay_loam").is_err());
        assert_eq!(run.plant_rooting_depth_m(&run.state().plants[0]), Some(2.0));
        assert!(run.seasonal_canopy().is_some());
        Ok(())
    }

    #[test]
    fn apply_site_knowledge_explains_what_it_refuses() {
        let base = include_bytes!("../../../data/layered.json");
        let message = |spec: Value| {
            apply_site_knowledge_bytes(base, &serde_json::to_vec(&spec).unwrap())
                .expect_err("the spec must be refused")
                .to_string()
        };
        // The fixture has two soil layers and plants with root shares in both.
        let one_layer = message(json!({
            "protocol": "site-knowledge",
            "soil": { "layers": [{ "thickness_m": 1.0, "texture": "loam" }] }
        }));
        assert!(
            one_layer.contains("State two or more layers"),
            "{one_layer}"
        );
        let too_deep = message(json!({
            "protocol": "site-knowledge",
            "soil": { "texture": "loam", "layers": [{ "thickness_m": 0.3 }, { "thickness_m": 0.7 }] },
            "rooting_depths": [{ "plant_id": 1, "depth_m": 5.0 }]
        }));
        assert!(
            too_deep.contains("deeper than the 1 m of soil"),
            "{too_deep}"
        );
        let unknown = message(json!({
            "protocol": "site-knowledge",
            "soil": { "texture": "clay_loam", "layers": [{ "thickness_m": 0.3 }, { "thickness_m": 0.7 }] }
        }));
        assert!(unknown.contains("State awc_m3_m3"), "{unknown}");
    }

    /// `trees` 20 cm trees sharing one 10 m cell, with `days` of daily weather and a previous
    /// diameter visit one year before the origin.
    fn tagged_stand(trees: u32, days: i64, previous_dbh_cm: impl Fn(u32) -> f64) -> Vec<u8> {
        let start_s: i64 = 1_717_200_000;
        let prior_s: i64 = start_s - 365 * 86_400;
        let forcing: Vec<Value> = (0..days)
            .map(|d| {
                // A plain seasonal cycle, so that a part-year window would be biased.
                let season = (2.0 * std::f64::consts::PI * d as f64 / 365.0).cos();
                json!({
                    "start": start_s + d * 86_400,
                    "end": start_s + (d + 1) * 86_400,
                    "direct_normal_ppfd": 700.0 + 200.0 * season,
                    "diffuse_horizontal_ppfd": 250.0,
                    "air": { "dry_bulb_k": 289.15 + 6.0 * season, "relative_humidity": 0.65 },
                    "rain_m": 0.005,
                    "wind_east_m_s": 2.0,
                    "wind_north_m_s": 0.0
                })
            })
            .collect();
        let plants: Vec<Value> = (0..trees)
            .map(|i| {
                json!({
                    "id": i + 1, "form": "tree",
                    "east_m": 1.0 + 0.6 * f64::from(i), "north_m": 5.0,
                    "height_m": 14.0 + 0.3 * f64::from(i),
                    "structural_mol_c": 8000.0, "reserve_mol_c": 800.0
                })
            })
            .collect();
        let stems: Vec<Value> = (0..trees)
            .map(|i| {
                json!({
                    "plant_id": i + 1,
                    "stock_id": i + 1,
                    "tag": format!("T{}", i + 1),
                    "taxon": "Acer saccharum",
                    "dbh_cm": 20.0,
                    "dbh_height_m": 1.3,
                    "previous_dbh": {
                        "at_utc_s": prior_s,
                        "opening_at_utc_s": start_s,
                        "dbh_cm": previous_dbh_cm(i),
                        "dbh_height_m": 1.3,
                        "source": "Synthetic prior visit",
                        "projection_sha256": "1111111111111111111111111111111111111111111111111111111111111111"
                    }
                })
            })
            .collect();
        serde_json::to_vec(&json!({
            "model": MODEL,
            "step_seconds": 86_400,
            "canopy_model": LAYERED_CANOPY_MODEL,
            "environment": {
                "schema": 1,
                "model": "synthetic-garden-environment",
                "site": { "latitude_deg": 40.0, "longitude_deg": 0.0 },
                "grid": { "columns": 1, "rows": 1, "width_m": 10.0 },
                "capacity_m": [0.30],
                "initial_water_m": [0.24],
                "forcing": forcing
            },
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.04,
                "gross_capacity_umol_co2_m2_s": 12.0,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 1.0
            },
            "water_m3_per_mol_gross_c": 0.0024,
            "growth_fraction": 0.65,
            "organ_allocation": {
                // Maintenance and leaf rates of the Courtyard and the tree-growth test.
                "initial": { "leaf_fraction": 0.025, "root_fraction": 0.025 },
                "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
                "leaf_m2_per_mol_leaf_c": 0.30,
                "one_sided_leaf_m2_per_crown_m2": 3.0,
                "wood_maintenance_per_day": 0.00035,
                "root_maintenance_per_day": 0.002,
                "construction_yield": 0.75
            },
            "allometric_growth": {
                "model": BIOMECHANICAL_GROWTH_MODEL,
                "forms": {},
                "species": []
            },
            "plants": plants,
            "initial_inventories": [{
                "source": "Synthetic opening census",
                "observation_period": "June 2024",
                "projection_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                "base_scenario_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                "stems": stems
            }],
            "events": []
        }))
        .expect("scenario")
    }

    #[test]
    fn fit_growth_pace_matches_the_mean_of_twelve_trees_over_a_whole_year() -> Result<()> {
        // Twelve trees that grew 0.6 to 1.15 cm in the year before the opening visit.
        let scenario = tagged_stand(12, 400, |i| 19.4 - 0.05 * f64::from(i));
        let (report, calibrated_bytes) = fit_growth_pace_report(&scenario, None)?;
        let cal_run = Run::from_json(&calibrated_bytes)?;
        let cal = cal_run
            .growth_calibration()
            .expect("calibrated scenario carries growth_calibration metadata");
        assert_eq!(cal.status, GROWTH_CALIBRATION_STATUS);
        assert_eq!(cal.fitted_trees, 12);
        assert_eq!(cal.simulated_years, 1.0);
        assert!((cal.shortest_measured_interval_years - 1.0).abs() < 1e-12);
        assert!(
            (cal.mean_simulated_cm_per_year - cal.mean_observed_cm_per_year).abs()
                < 0.01 * cal.mean_observed_cm_per_year,
            "fitted rate {} should match observed {}",
            cal.mean_simulated_cm_per_year,
            cal.mean_observed_cm_per_year
        );
        assert!(cal.pace_multiplier > PACE_BOUNDS.0 && cal.pace_multiplier < PACE_BOUNDS.1);
        assert!(report["closing_relative_carbon_residual"].as_f64().unwrap() < 1e-9);
        assert!(report["closing_relative_water_residual"].as_f64().unwrap() < 1e-9);
        assert!(
            report["accuracy"]
                .as_str()
                .unwrap()
                .contains("not been scored")
        );
        Ok(())
    }

    #[test]
    fn fit_growth_pace_refuses_what_it_cannot_support() {
        let message = |scenario: Vec<u8>| {
            fit_growth_pace_report(&scenario, None)
                .expect_err("the fit must be refused")
                .to_string()
        };
        // One tree is not a calibration.
        assert!(message(tagged_stand(1, 400, |_| 18.5)).contains("at least 10 tagged trees"));
        assert!(message(tagged_stand(9, 400, |_| 19.5)).contains("this project has 9"));
        // Ninety days of weather cannot be annualised.
        assert!(message(tagged_stand(12, 90, |_| 19.5)).contains("whole year"));
        // Stems that shrank on average cannot be matched by any capacity.
        assert!(message(tagged_stand(12, 400, |_| 20.5)).contains("did not grow"));
        // Growth no capacity in the search range can reach.
        let unreachable = message(tagged_stand(12, 400, |_| 0.01));
        assert!(
            unreachable.contains("no capacity multiplier"),
            "{unreachable}"
        );
        // Growth so slow that only an implausibly weak leaf (< 2 umol/m2/s) matches it.
        let mut slow: Value = serde_json::from_slice(&tagged_stand(12, 400, |_| 19.995)).unwrap();
        slow["leaf_response"]["dark_respiration_umol_co2_m2_s"] = json!(0.05);
        slow["organ_allocation"]["wood_maintenance_per_day"] = json!(0.0);
        slow["organ_allocation"]["root_maintenance_per_day"] = json!(0.0);
        let mut rule = ecosim::living::AllometricRule::default_for_form(ecosim::living::Form::Tree);
        rule.wood_turnover_per_day = 0.0;
        slow["allometric_growth"]["forms"] = json!({ "tree": rule });
        let implausible = message(serde_json::to_vec(&slow).unwrap());
        assert!(
            implausible.contains("outside the plausible range"),
            "{implausible}"
        );
    }

    #[test]
    fn a_hand_written_calibration_below_the_guards_is_rejected_by_the_engine() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(&tagged_stand(12, 400, |_| 19.5))?;
        doc["growth_calibration"] = json!({
            "protocol": "site-growth-calibration",
            "status": GROWTH_CALIBRATION_STATUS,
            "fitted_trees": 12,
            "shortest_measured_interval_years": 1.0,
            "simulated_years": 1.0,
            "pace_multiplier": 0.5,
            "fitted_gross_capacity_umol_co2_m2_s": 6.0,
            "mean_observed_cm_per_year": 0.5,
            "mean_simulated_cm_per_year": 0.5,
            "rmse_cm_per_year": 0.1,
            "base_scenario_sha256": "0000000000000000000000000000000000000000000000000000000000000000"
        });
        assert!(Run::from_json(&serde_json::to_vec(&doc)?).is_ok());
        for (field, value) in [
            ("fitted_trees", json!(1)),
            ("simulated_years", json!(0.0001)),
            ("shortest_measured_interval_years", json!(0.5)),
            ("mean_simulated_cm_per_year", json!(0.0)),
            ("status", json!("calibrated")),
        ] {
            let mut bad = doc.clone();
            bad["growth_calibration"][field] = value;
            assert!(
                Run::from_json(&serde_json::to_vec(&bad)?).is_err(),
                "{field} below its guard was accepted"
            );
        }
        Ok(())
    }
}
