//! A planting plan, the engine scenario built from it, and a report in which every number
//! says whether it is computed, calibrated or stated.
//!
//! `nature planting-report PLAN [--markdown | --scenario]`
//!
//! The plan is what a planner knows: where the site is, what its soil is, which species go
//! in which block at what spacing, and the survival the planner expects. The engine does not
//! predict survival, so a plan that states none is refused. Nothing is fitted here.
pub(crate) mod crown_position;
pub(crate) mod juvenile;
use chrono::{Datelike, Months, NaiveDate};
use ecosim::{
    Tick,
    claim::{Calibration, ClaimClass},
    living::{
        AllometricRule, BIOMECHANICAL_GROWTH_MODEL, CROWN_PLASTICITY_MODEL,
        DEFAULT_WILTING_CAPACITY_FRACTION, Form, LAYERED_EXTINCTION, PHYSIOLOGICAL_MORTALITY_MODEL,
        PHYSIOLOGY_MODEL, ReplayBudget, Run, TWO_LEAF_CANOPY_MODEL,
    },
    species_library::{SpeciesLibrary, SpeciesRecord},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(crate) const PLAN_PROTOCOL: &str = "planting-plan";
pub(crate) const WEATHER_PROTOCOL: &str = "planting-weather";
pub(crate) const REPORT_PROTOCOL: &str = "planting-report";

/// Thickness of the surface soil layer, as in the Courtyard.
const SURFACE_M: f64 = 0.1;
/// Water held by a layer below the bottom of a block's soil: a thousandth of a millimetre.
const ROCK_STORE_M: f64 = 1e-6;
/// A plant counts as short of water in an hour when it receives less than this share of
/// the water it asks for.
const SHORT_OF_WATER_BELOW: f64 = 0.5;
/// A run whose mean height is further than this share from a measured reference height
/// gets a warning on its computed numbers.
const SIZE_TOLERANCE: f64 = 0.25;
/// Work allowance of one report: about 500 trees for ten years of hourly steps.
const REPORT_WORK: u64 = 1_000_000_000;
/// Leaf curves measured on Londrina nursery seedlings (Calzavara et al. 2019).
const SEEDLING_CURVES: &str = include_str!("../../../data/native-seedlings.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    #[serde(default)]
    additional_trees: Vec<SpeciesRecord>,
    #[serde(default)]
    leaf_groups: BTreeMap<String, LeafGroup>,
    protocol: String,
    name: String,
    site: Site,
    /// Path of the weather file, relative to the plan.
    #[allow(dead_code)]
    weather: String,
    years: u32,
    block_width_m: f64,
    stock: Stock,
    soils: BTreeMap<String, Soil>,
    designs: BTreeMap<String, Design>,
    blocks: Vec<Block>,
    /// Rates the engine does not predict. A plan without them is refused.
    #[serde(default)]
    stated: Option<Stated>,
    /// Measurements printed beside the run. They are not scored.
    #[serde(default)]
    references: Vec<Reference>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    region: Option<String>,
    name: String,
    latitude_deg: f64,
    longitude_deg: f64,
    elevation_m: f64,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    height_m: f64,
    structural_mol_c: f64,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Soil {
    texture: String,
    depth_m: f64,
    /// Share of the plant-available water present on planting day.
    #[serde(default = "default_wetness")]
    initial_wetness: f64,
    source: String,
}

fn default_wetness() -> f64 {
    0.7
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Design {
    positions_m: Option<Vec<[f64; 2]>>,
    /// Distance between planting lines and between trees in a line.
    spacing_m: [f64; 2],
    /// Species-library ids, repeated in this order over the planting positions.
    species: Vec<String>,
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    name: String,
    design: String,
    soil: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stated {
    #[serde(default)]
    sizes: BTreeMap<String, Sizes>,
    roots: Option<Roots>,
    light_pixels_per_block: Option<u32>,
    seed: u64,
    survival: Vec<SurvivalRate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurvivalRate {
    /// Whole years after planting.
    from_year: u32,
    to_year: u32,
    /// Probability that a tree alive at `from_year` is alive at `to_year`.
    probability: f64,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    species: String,
    source: String,
    note: String,
    mean_height_m: Vec<ReferenceHeight>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferenceHeight {
    months_after_planting: u32,
    value: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weather {
    protocol: String,
    source: String,
    latitude_deg: f64,
    longitude_deg: f64,
    utc_offset_h: i64,
    first_local_day: String,
    #[allow(dead_code)]
    days_holding_the_previous_value: u32,
    forcing: Vec<Value>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Sizes {
    source: String,
    points: Vec<SizePoint>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct SizePoint {
    months_after_planting: u32,
    height_m: f64,
    leaf_area_m2: Option<f64>,
    crown_area_m2: Option<f64>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Roots {
    hole_depth_m: f64,
    metres_per_year: f64,
    source: String,
}

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
enum LeafGroup {
    #[default]
    Tree,
    Pioneer,
    ShadeTolerant,
}
impl LeafGroup {
    fn includes(self, id: u32) -> bool {
        match self {
            Self::Tree => true,
            Self::Pioneer => matches!(id, 1 | 3 | 6),
            Self::ShadeTolerant => matches!(id, 2 | 4 | 5),
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Tree => "assumed tree group mean of seven Londrina seedling responses",
            Self::Pioneer => "assumed pioneer mean of Londrina profiles 1, 3 and 6",
            Self::ShadeTolerant => "assumed shade-tolerant mean of Londrina profiles 2, 4 and 5",
        }
    }
}

// Equal weight per measured tree species. Keep the assumed profile separate
// from every donor, so the recipient keeps its own taxon and size limits.
fn group_response(curves: &Value, group: LeafGroup) -> Result<Value> {
    let mut profiles: Vec<ecosim::living::LeafProfile> =
        serde_json::from_value(curves["leaf_profiles"].clone())?;
    profiles.retain(|p| group.includes(p.id));
    if profiles.is_empty() {
        return invalid("empty leaf group");
    }
    let mut response = json!({});
    for p in &profiles {
        let row = serde_json::to_value(p.response()?)?;
        for (k, v) in row.as_object().unwrap() {
            response[k] = json!(
                response[k].as_f64().unwrap_or_default()
                    + v.as_f64().unwrap() / profiles.len() as f64
            );
        }
    }
    Ok(response)
}

/// One planted tree of the scenario.
struct Tree {
    id: u32,
    block: usize,
    species: usize,
}

/// A plan resolved against the species library and its weather file.
pub(crate) struct Planting {
    plan: Plan,
    weather_source: String,
    pub(crate) utc_offset_h: i64,
    pub(crate) first_day: NaiveDate,
    /// Library records in the order the plan first names them.
    species: Vec<SpeciesRecord>,
    /// Leaf-curve id of each species in the seedling file.
    leaf_profiles: Vec<u32>,
    rules: Vec<AllometricRule>,
    trees: Vec<Tree>,
    /// Bottom of each soil layer, the same in every block.
    layer_bottoms_m: Vec<f64>,
    /// Water store of each block, summed over its layers, at field capacity (m³).
    block_capacity_m3: Vec<f64>,
    pub(crate) scenario: Value,
}

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into().into())
}

impl Planting {
    /// Load a planting plan with the full biology stack (`two-leaf-canopy`,
    /// `water-energy-physiology`, `allometric-growth` with species-library wood-density
    /// templates, `physiological-mortality`, and `crown-plasticity`).
    pub(crate) fn load(plan_bytes: &[u8], weather_bytes: &[u8]) -> Result<Self> {
        let plan: Plan = serde_json::from_slice(plan_bytes)?;
        if plan.protocol != PLAN_PROTOCOL {
            return invalid(format!("expected protocol \"{PLAN_PROTOCOL}\""));
        }
        let Some(stated) = &plan.stated else {
            return invalid(
                "the plan states no survival rate. The engine does not predict which plants die: \
                 give one under stated.survival, with its source (a probability of 1 says that \
                 none die)",
            );
        };
        if stated.survival.is_empty() {
            return invalid("stated.survival needs at least one interval");
        }
        let mut covered_to = 0;
        for rate in &stated.survival {
            if rate.from_year < covered_to
                || rate.to_year <= rate.from_year
                || rate.to_year > plan.years
                || !(0.0..=1.0).contains(&rate.probability)
                || rate.source.trim().is_empty()
            {
                return invalid(
                    "each stated survival needs from_year < to_year within the plan, in order \
                     and without overlap, a probability from 0 to 1 and a source",
                );
            }
            covered_to = rate.to_year;
        }
        let weather: Weather = serde_json::from_slice(weather_bytes)?;
        if weather.protocol != WEATHER_PROTOCOL {
            return invalid(format!("expected weather protocol \"{WEATHER_PROTOCOL}\""));
        }
        if (weather.latitude_deg - plan.site.latitude_deg).abs() > 0.05
            || (weather.longitude_deg - plan.site.longitude_deg).abs() > 0.05
        {
            return invalid("the weather file is for another place than the plan's site");
        }
        let first_day = NaiveDate::parse_from_str(&weather.first_local_day, "%Y-%m-%d")?;
        if first_day.day() != 1 {
            return invalid("the weather must start on the first day of a month");
        }
        if !(1..=11).contains(&plan.years) || plan.blocks.is_empty() || plan.blocks.len() > 64 {
            return invalid("a plan needs 1 to 11 years and 1 to 64 blocks");
        }
        if !(plan.block_width_m.is_finite() && plan.block_width_m >= 10.) {
            return invalid(
                "block_width_m must be at least 10 m: light is shared within a block, and a \
                 block narrower than its canopy is tall is not a unit of light",
            );
        }
        if !(plan.stock.height_m > 0. && plan.stock.structural_mol_c > 0.) {
            return invalid("planting stock needs a positive height and carbon");
        }

        let mut library = SpeciesLibrary::bundled()?;
        library.entries.extend_from_slice(&plan.additional_trees);
        library.validate()?;
        let curves: Value = serde_json::from_str(SEEDLING_CURVES)?;
        let mut assumed = Vec::new();
        let mut species: Vec<SpeciesRecord> = Vec::new();
        let mut leaf_profiles = Vec::new();
        let mut rules = Vec::new();
        for design in plan.designs.values() {
            let [lines, within] = design.spacing_m;
            if !(lines >= 0.5 && within >= 0.5) || design.species.is_empty() {
                return invalid("a design needs spacings of at least 0.5 m and a species list");
            }
            for id in &design.species {
                if species.iter().any(|s| &s.id == id) {
                    continue;
                }
                let Some(record) = library.get(id) else {
                    return invalid(format!("species '{id}' is not in the species library"));
                };
                if record.form != Form::Tree {
                    return invalid(format!("species '{id}' is not a tree"));
                }
                let profile = curves["leaf_profiles"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|p| p["taxon"] == record.taxon.as_str())
                    .and_then(|p| p["id"].as_u64())
                    .unwrap_or_else(|| 1000 + species.len() as u64);
                if profile >= 1000 {
                    let group = plan.leaf_groups.get(id).copied().unwrap_or_default();
                    assumed.push(json!({"id":profile,"form":"tree","taxon":record.taxon,"basis":"assumed",
                    "source":"data/native-seedlings.json","study_support":group.description(),"response":group_response(&curves,group)?}));
                }
                let default = AllometricRule::default_for_form(Form::Tree);
                let height = record
                    .parameters
                    .get("max_height_m")
                    .map_or(default.max_height_m, |p| p.value);
                let mut rule = record.allometric_rule();
                rule.max_height_m = height;
                // Without a ceiling of its own a species takes the leaf area the default
                // tree rule gives at the species' greatest height.
                rule.max_leaf_area_m2 = match record.parameters.get("max_leaf_area_m2") {
                    Some(parameter) => parameter.value,
                    None => default.target_leaf_area_m2(height.min(default.max_height_m)),
                };
                species.push(record.clone());
                leaf_profiles.push(profile as u32);
                rules.push(rule);
            }
        }

        if plan.leaf_groups.keys().any(|id| {
            !species
                .iter()
                .zip(&leaf_profiles)
                .any(|(s, p)| s.id == *id && *p >= 1000)
        }) {
            return invalid("leaf_groups can only name a planned tree without a measured response");
        }
        // Soil layers are shared by all blocks: one boundary at each stated depth. A block
        // whose soil ends higher holds no water below its depth and roots stop there.
        let wilting = DEFAULT_WILTING_CAPACITY_FRACTION;
        let mut bottoms = vec![SURFACE_M];
        for soil in plan.soils.values() {
            if !(soil.depth_m.is_finite() && soil.depth_m > SURFACE_M + 0.05 && soil.depth_m <= 10.)
                || !(0.0..=1.0).contains(&soil.initial_wetness)
            {
                return invalid("a soil needs a depth from 0.15 to 10 m and a wetness from 0 to 1");
            }
            crate::site_knowledge::texture_awc_m3_m3(&soil.texture)?;
            bottoms.push(soil.depth_m);
        }
        bottoms.sort_by(f64::total_cmp);
        bottoms.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let block_count = plan.blocks.len();
        let area = plan.block_width_m * plan.block_width_m;
        let mut capacity = vec![vec![0.; block_count]; bottoms.len()];
        let mut initial = vec![vec![0.; block_count]; bottoms.len()];
        let mut block_capacity_m3 = vec![0.; block_count];
        for (b, block) in plan.blocks.iter().enumerate() {
            let Some(soil) = plan.soils.get(&block.soil) else {
                return invalid(format!("block '{}' names an unknown soil", block.name));
            };
            let awc = crate::site_knowledge::texture_awc_m3_m3(&soil.texture)?;
            let mut top = 0.;
            for (layer, &bottom) in bottoms.iter().enumerate() {
                let thickness = (bottom.min(soil.depth_m) - top).max(0.);
                let available = thickness * awc;
                // The physiology keeps a share of each store below wilting point, so a
                // layer stated as plant-available water needs a larger store.
                let store = available / (1. - wilting);
                if thickness > 0. {
                    capacity[layer][b] = store;
                    initial[layer][b] = store - available * (1. - soil.initial_wetness);
                    block_capacity_m3[b] += store * area;
                } else {
                    // Below the block's soil. The engine needs a store in every layer, so
                    // rock gets a negligible one that no root reaches; water passes through.
                    capacity[layer][b] = ROCK_STORE_M;
                    initial[layer][b] = ROCK_STORE_M;
                }
                top = bottom;
            }
        }

        let mut trees = Vec::new();
        let mut plants = Vec::new();
        for (b, block) in plan.blocks.iter().enumerate() {
            let Some(design) = plan.designs.get(&block.design) else {
                return invalid(format!("block '{}' names an unknown design", block.name));
            };
            let [between_lines, within_line] = design.spacing_m;
            let lines = if design.positions_m.is_some() {
                1
            } else {
                (plan.block_width_m / between_lines).floor() as usize
            };
            let per_line = design.positions_m.as_ref().map_or(
                (plan.block_width_m / within_line).floor() as usize,
                Vec::len,
            );
            if lines > 1024
                || per_line > 1024
                || lines * per_line == 0
                || trees.len() + lines * per_line > 1024
            {
                return invalid("a plan holds 1 to 1,024 trees");
            }
            let depth = plan.soils[&block.soil].depth_m;
            for line in 0..lines {
                for place in 0..per_line {
                    // Each line starts one species further on, so neighbours across lines differ.
                    let id = &design.species[(line + place) % design.species.len()];
                    let s = species.iter().position(|r| &r.id == id).unwrap();
                    let tree = Tree {
                        id: trees.len() as u32 + 1,
                        block: b,
                        species: s,
                    };
                    let [x, y] = design.positions_m.as_ref().map_or(
                        [
                            (line as f64 + 0.5) * between_lines,
                            (place as f64 + 0.5) * within_line,
                        ],
                        |v| v[place],
                    );
                    if ![x, y].iter().all(|v| (0.0..plan.block_width_m).contains(v)) {
                        return invalid("position outside block");
                    }
                    plants.push(json!({
                        "id": tree.id,
                        "form": "tree",
                        "east_m": b as f64 * plan.block_width_m + x,
                        "north_m": y,
                        "height_m": plan.stock.height_m,
                        "structural_mol_c": plan.stock.structural_mol_c,
                        "reserve_mol_c": 0.12 * plan.stock.structural_mol_c,
                        "rooting_depth_m": depth,
                        "leaf_profile": leaf_profiles[s],
                    }));
                    trees.push(tree);
                }
            }
        }

        let start = first_day
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
            - weather.utc_offset_h * 3600;
        let end = boundary(first_day, weather.utc_offset_h, plan.years * 12)?;
        let days = ((end - start) / 86_400) as usize;
        if weather.forcing.len() < days
            || weather.forcing.first().and_then(|f| f["start"].as_i64()) != Some(start)
        {
            return invalid(format!(
                "the weather file must cover {} years from its first day",
                plan.years
            ));
        }
        let censuses: Vec<Value> = stated
            .survival
            .iter()
            .enumerate()
            .map(|(i, rate)| {
                Ok(json!({
                    "id": i + 1,
                    "start": boundary(first_day, weather.utc_offset_h, rate.from_year * 12)?,
                    "at": boundary(first_day, weather.utc_offset_h, rate.to_year * 12)?,
                    "members": trees.iter().map(|t| t.id).collect::<Vec<_>>(),
                    "survival": rate.probability,
                    "provenance": format!("Stated by the plan: {}", rate.source),
                }))
            })
            .collect::<Result<_>>()?;
        let species_rules: Vec<Value> = species
            .iter()
            .zip(&rules)
            .zip(&leaf_profiles)
            .map(|((record, rule), profile)| {
                let mut entry = serde_json::to_value(rule)?;
                entry["leaf_profile"] = json!(profile);
                entry["taxon"] = json!(record.taxon);
                entry["source"] = json!(format!(
                    "Default tree rule with the height and leaf-area ceilings of species-library entry '{}'",
                    record.id
                ));
                Ok(entry)
            })
            .collect::<Result<_>>()?;
        let mut scenario = json!({
            "direct_leaf_profiles":assumed,
            "model": "living-garden",
            "step_seconds": 3600,
            "environment": {
                "schema": 1,
                "model": "synthetic-garden-environment",
                "site": { "latitude_deg": plan.site.latitude_deg, "longitude_deg": plan.site.longitude_deg },
                "grid": { "columns": block_count, "rows": 1, "width_m": plan.block_width_m },
                "capacity_m": capacity[0],
                "initial_water_m": initial[0],
                "forcing": weather.forcing[..days],
            },
            "leaf_response": curves["leaf_response"],
            "water_m3_per_mol_gross_c": curves["water_m3_per_mol_gross_c"],
            "growth_fraction": curves["growth_fraction"],
            // Shares and costs of the Courtyard (scripts/data/make-courtyard.mjs).
            "organ_allocation": {
                "initial": { "leaf_fraction": 0.14, "root_fraction": 0.16 },
                "growth": { "leaf_fraction": 0.25, "root_fraction": 0.25 },
                "leaf_m2_per_mol_leaf_c": 0.40,
                "one_sided_leaf_m2_per_crown_m2": 3.0,
                "wood_maintenance_per_day": 0.00035,
                "root_maintenance_per_day": 0.0020,
                "construction_yield": 0.75,
            },
            "allometric_growth": {
                "model": BIOMECHANICAL_GROWTH_MODEL,
                "species": species_rules,
            },
            "canopy_model": TWO_LEAF_CANOPY_MODEL,
            "soil_profile": {
                "surface_thickness_m": SURFACE_M,
                "lower": (1..bottoms.len()).map(|layer| json!({
                    "thickness_m": bottoms[layer] - bottoms[layer - 1],
                    "capacity_m": capacity[layer],
                    "initial_water_m": initial[layer],
                })).collect::<Vec<_>>(),
            },
            "leaf_profiles": curves["leaf_profiles"],
            "water_energy_physiology": {
                "model": PHYSIOLOGY_MODEL,
                "provenance": format!(
                    "Defaults of `water-energy-physiology` (crates/engine/src/plant/physiology.rs) at the stated elevation of {}.",
                    plan.site.name
                ),
                "elevation_m": plan.site.elevation_m,
            },
            "demography": {
                "model": "plant-demography",
                "seed": stated.seed,
                "censuses": censuses,
                "crops": [],
            },
            "plants": plants,
            "events": [],
        });
        scenario["physiological_mortality"] = json!({
            "model": PHYSIOLOGICAL_MORTALITY_MODEL,
            "provenance": format!(
                "Restoration preset for {} (carbon-starvation and hydraulic-failure guard).",
                plan.site.name
            ),
            "starvation_kill_days": 30.0,
            "hydraulic_kill_days": 45.0,
            "dieback_fraction": 0.35,
        });
        scenario["crown_plasticity"] = json!({
            "model": CROWN_PLASTICITY_MODEL,
            "provenance": format!(
                "Restoration preset for {} (pruned regrowth, neighbour shyness, shade slenderness).",
                plan.site.name
            ),
        });
        if let Some(row) = ecosim::claim::region(plan.site.region.as_deref().unwrap_or(""))? {
            scenario["tree_capacity_region"] = json!(row.region);
        }
        if let Some(n) = stated.light_pixels_per_block {
            if !(1..=64).contains(&n) {
                return invalid("light_pixels_per_block must be 1 to 64 per axis");
            }
            scenario.as_object_mut().unwrap().remove("canopy_model");
            scenario["crown_light"] = json!({"model":"crown-light-grid","directional":true,"grid":{"columns":n as usize*block_count,"rows":n,"width_m":plan.block_width_m / f64::from(n)},"boundary":"confine_foliage_to_plot","extinction":LAYERED_EXTINCTION,"provenance":"Plan positions, adjacent blocks west to east, square crowns, assumed extinction"});
        }
        if !stated.sizes.is_empty() || stated.roots.is_some() {
            let mut sizes = json!({});
            for (id, schedule) in &stated.sizes {
                let i = species
                    .iter()
                    .position(|s| s.id == *id)
                    .ok_or("unknown species in stated sizes")?;
                if schedule.points.is_empty() {
                    return invalid("empty size schedule");
                }
                let mut points = Vec::new();
                if schedule.points[0].months_after_planting != 0 {
                    let leaf = plan.stock.structural_mol_c * 0.14 * 0.40;
                    points.push(json!({"age_seconds":0,"height_m":plan.stock.height_m,"leaf_area_m2":leaf,"crown_area_m2":leaf/3.}));
                }
                for p in &schedule.points {
                    if p.months_after_planting > plan.years * 12 {
                        return invalid("size beyond plan");
                    }
                    let age =
                        boundary(first_day, weather.utc_offset_h, p.months_after_planting)? - start;
                    let leaf = p
                        .leaf_area_m2
                        .or_else(|| p.crown_area_m2.map(|v| v * 3.))
                        .unwrap_or_else(|| rules[i].target_leaf_area_m2(p.height_m));
                    points.push(json!({"age_seconds":age,"height_m":p.height_m,"leaf_area_m2":leaf,"crown_area_m2":p.crown_area_m2.unwrap_or(leaf/3.)}));
                }
                sizes[leaf_profiles[i].to_string()] =
                    json!({"source":schedule.source,"points":points});
            }
            scenario["establishment"] = json!({"sizes":sizes,"roots":stated.roots});
        }
        Ok(Self {
            weather_source: weather.source,
            utc_offset_h: weather.utc_offset_h,
            first_day,
            species,
            leaf_profiles,
            rules,
            trees,
            layer_bottoms_m: bottoms,
            block_capacity_m3,
            scenario,
            plan,
        })
    }

    fn scenario_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.scenario)?)
    }
}

/// UTC second of local midnight on the first day of the month `months` after `first`.
pub(crate) fn boundary(first: NaiveDate, utc_offset_h: i64, months: u32) -> Result<i64> {
    let day = first
        .checked_add_months(Months::new(months))
        .ok_or("date out of range")?;
    Ok(day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() - utc_offset_h * 3600)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What one tree did since the start of the year being accumulated.
#[derive(Clone, Default)]
struct Track {
    present: bool,
    /// Cumulative water at the last boundary seen and at the start of the year.
    received_m3: f64,
    unmet_m3: f64,
    year_received_m3: f64,
    year_unmet_m3: f64,
    month_demand_m3: [f64; 12],
    month_received_m3: [f64; 12],
    /// Light on the leaves, summed over the year (µmol photons per m² of leaf).
    leaf_light_umol_m2: f64,
    hours_asking: f64,
    hours_short: f64,
    height_m: f64,
    leaf_area_m2: f64,
    crown_area_m2: f64,
    rooting_depth_m: f64,
    wood_mol_c: f64,
    reserve_share: f64,
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0., 0u32), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

// Equal-tailed binomial interval. Start at the mode to avoid underflow for
// large blocks and rates close to zero or one.
fn survival(n: u32, p: f64, alive: usize) -> Value {
    let m = ((f64::from(n) + 1.) * p).floor().min(f64::from(n)) as usize;
    let n = n as usize;
    let mut mass = vec![0.; n + 1];
    mass[m] = 1.;
    for k in (1..=m).rev() {
        mass[k - 1] = mass[k] * k as f64 / (n - k + 1) as f64 * ((1. - p) / p);
    }
    for k in m..n {
        mass[k + 1] = mass[k] * (n - k) as f64 / (k + 1) as f64 * (p / (1. - p));
    }
    let quantile = |q: f64| {
        let mut left = q * mass.iter().sum::<f64>();
        mass.iter()
            .position(|v| {
                left -= v;
                left <= 0.
            })
            .unwrap_or(n)
    };
    json!({"planted":n,"alive":alive,"expected_alive":n as f64*p,"alive_p05_p95":[quantile(0.05),quantile(0.95)]})
}

fn evaluate(planting: &Planting) -> Result<Value> {
    let plan = &planting.plan;
    let bytes = planting.scenario_bytes()?;
    let budget = match std::env::var_os("ECOSIM_MAX_REPLAY_WORK") {
        Some(_) => ReplayBudget::from_environment()?,
        None => ReplayBudget(REPORT_WORK.try_into()?),
    };
    let mut run = Run::from_json_with_budget(&bytes, budget, || false)?;
    let step = run.step_seconds();
    let start = run.garden().start().0;
    let end = run.garden().end_exclusive().0;
    let blocks = plan.blocks.len();
    let stated = plan.stated.as_ref().unwrap();
    let grid = run.garden().grid().clone();
    let mut ground = vec![0.; blocks];
    let area = plan.block_width_m * plan.block_width_m;
    let layers = planting.layer_bottoms_m.len();
    let wilting = DEFAULT_WILTING_CAPACITY_FRACTION;
    let months: Vec<i64> = (0..=plan.years * 12)
        .map(|m| boundary(planting.first_day, planting.utc_offset_h, m))
        .collect::<Result<_>>()?;
    if months[months.len() - 1] != end || (end - start) % step != 0 {
        return invalid("the scenario does not end on a month boundary");
    }
    let index_of: BTreeMap<u32, usize> = planting
        .trees
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id, i))
        .collect();
    let block_water =
        |soil: &[f64], b: usize| -> f64 { (0..layers).map(|layer| soil[layer * blocks + b]).sum() };
    let available_share = |water_m3: f64, b: usize| -> f64 {
        let capacity = planting.block_capacity_m3[b];
        ((water_m3 - wilting * capacity) / ((1. - wilting) * capacity)).clamp(0., 1.)
    };

    let opening = run.state().clone();
    let mut tracks = vec![Track::default(); planting.trees.len()];
    for plant in &opening.plants {
        let track = &mut tracks[index_of[&plant.id.0]];
        track.present = true;
        track.height_m = plant.height_m;
        track.leaf_area_m2 = plant.leaf_area_m2;
    }
    let planted: Vec<Vec<u32>> = (0..blocks)
        .map(|b| {
            (0..planting.species.len())
                .map(|s| {
                    planting
                        .trees
                        .iter()
                        .filter(|t| t.block == b && t.species == s)
                        .count() as u32
                })
                .collect()
        })
        .collect();

    let mut month = 0usize;
    let mut year_rain_m3 = opening.budget.rain_m3;
    let mut year_incident_mol = opening
        .photons
        .as_ref()
        .map_or(0., |p| p.incident_mol - p.lateral_intercepted_mol);
    let use_two_leaf_ref = planting.scenario["canopy_model"] == TWO_LEAF_CANOPY_MODEL;
    let mut year_unshaded_leaf_umol_m2 = 0.0_f64;
    let mut year_water_m3: Vec<f64> = (0..blocks)
        .map(|b| block_water(&opening.soil_m3, b))
        .collect();
    let mut lowest_water: Vec<(f64, usize)> = (0..blocks).map(|_| (f64::INFINITY, 0)).collect();
    let mut largest_water_residual = 0.0_f64;
    let mut largest_carbon_residual = 0.0_f64;
    let mut lowest_reserve_share = f64::INFINITY;
    let mut above_ceiling = 0u64;
    // Mean height of the living trees of each species, over all blocks, at each month boundary.
    let mut monthly_height: Vec<Vec<Option<f64>>> = Vec::new();
    let mut block_years: Vec<Vec<Value>> = vec![Vec::new(); blocks];

    for at in ((start + step)..=end).step_by(step as usize) {
        if use_two_leaf_ref {
            year_unshaded_leaf_umol_m2 += run.unshaded_leaf_ppfd(Tick(at))? * step as f64;
        }
        let state = run.seek(Tick(at))?;
        if let Some(light) = &state.crown_light {
            for (sum, v) in ground.iter_mut().zip(light.mean_ground_on(&grid)?) {
                *sum += v * step as f64;
            }
        }
        let calendar_month = (planting.first_day.month0() as usize + month) % 12;
        for track in &mut tracks {
            track.present = false;
        }
        for plant in &state.plants {
            let i = index_of[&plant.id.0];
            let tree = &planting.trees[i];
            let track = &mut tracks[i];
            track.present = true;
            let received = plant.received_m3 - track.received_m3;
            let unmet = plant.unmet_m3 - track.unmet_m3;
            track.received_m3 = plant.received_m3;
            track.unmet_m3 = plant.unmet_m3;
            track.year_received_m3 += received;
            track.year_unmet_m3 += unmet;
            track.month_demand_m3[calendar_month] += received + unmet;
            track.month_received_m3[calendar_month] += received;
            track.leaf_light_umol_m2 += plant.sampled_ppfd.unwrap_or(0.) * step as f64;
            if let Some(fraction) = plant.last_water_fraction {
                track.hours_asking += step as f64 / 3600.;
                if fraction < SHORT_OF_WATER_BELOW {
                    track.hours_short += step as f64 / 3600.;
                }
            }
            track.height_m = plant.height_m;
            track.leaf_area_m2 = plant.leaf_area_m2;
            let organs = plant
                .organs
                .as_ref()
                .ok_or("planting requires organ allocation")?;
            track.crown_area_m2 = organs.foliated_crown_projection_m2;
            track.rooting_depth_m = plant.rooting_depth_m.ok_or("missing root depth")?;
            track.wood_mol_c = organs.wood_mol_c;
            track.reserve_share = plant.reserve_mol_c / plant.structural_mol_c;
            lowest_reserve_share = lowest_reserve_share.min(track.reserve_share);
            let rule = &planting.rules[tree.species];
            if plant.height_m > rule.max_height_m || plant.leaf_area_m2 > rule.max_leaf_area_m2 {
                above_ceiling += 1;
            }
        }
        for (b, lowest) in lowest_water.iter_mut().enumerate() {
            let share = available_share(block_water(&state.soil_m3, b), b);
            if share < lowest.0 {
                *lowest = (share, calendar_month);
            }
        }
        largest_water_residual = largest_water_residual.max(state.budget.water_residual_m3.abs());
        largest_carbon_residual =
            largest_carbon_residual.max(state.budget.carbon_residual_mol_c.abs());
        if at < months[month + 1] {
            continue;
        }
        month += 1;
        monthly_height.push(
            (0..planting.species.len())
                .map(|s| {
                    mean(
                        planting
                            .trees
                            .iter()
                            .zip(&tracks)
                            .filter(|(tree, track)| tree.species == s && track.present)
                            .map(|(_, track)| track.height_m),
                    )
                })
                .collect(),
        );
        if !month.is_multiple_of(12) {
            continue;
        }

        // A year has ended: one record for each block, then a fresh year.
        let year = month / 12;
        let probability = stated
            .survival
            .iter()
            .filter(|r| r.to_year as usize <= year)
            .map(|r| r.probability)
            .product::<f64>();
        let rain_m3 = state.budget.rain_m3 - year_rain_m3;
        year_rain_m3 = state.budget.rain_m3;
        let incident_mol = state
            .photons
            .as_ref()
            .map_or(0., |p| p.incident_mol - p.lateral_intercepted_mol);
        // Light on open level ground over the year, in µmol photons per m².
        let open_umol_m2 = (incident_mol - year_incident_mol) * 1e6 / (area * blocks as f64);
        let unshaded_leaf_umol_m2 = if use_two_leaf_ref {
            std::mem::take(&mut year_unshaded_leaf_umol_m2)
        } else {
            LAYERED_EXTINCTION * open_umol_m2
        };
        year_incident_mol = incident_mol;
        for b in 0..blocks {
            let water = block_water(&state.soil_m3, b);
            let members = |s: usize| {
                planting
                    .trees
                    .iter()
                    .zip(&tracks)
                    .filter(move |(tree, _)| tree.block == b && tree.species == s)
            };
            let transpired_m3: f64 = planting
                .trees
                .iter()
                .zip(&tracks)
                .filter(|(tree, _)| tree.block == b)
                .map(|(_, track)| track.year_received_m3)
                .sum();
            let leaf_area: f64 = planting
                .trees
                .iter()
                .zip(&tracks)
                .filter(|(tree, track)| tree.block == b && track.present)
                .map(|(_, track)| track.leaf_area_m2)
                .sum();
            let rain_mm = rain_m3 / (area * blocks as f64) * 1000.;
            let transpiration_mm = transpired_m3 / area * 1000.;
            let stored_mm = (water - year_water_m3[b]) / area * 1000.;
            year_water_m3[b] = water;
            let mut species_rows = Vec::new();
            for (s, record) in planting.species.iter().enumerate() {
                if planted[b][s] == 0 {
                    continue;
                }
                // Trees that lived through the year. One that died at its close is counted
                // in the year's water and light, and not among the living.
                let lived: Vec<&Track> = members(s)
                    .filter(|(_, t)| t.hours_asking > 0. || t.present)
                    .map(|(_, t)| t)
                    .collect();
                let alive = members(s).filter(|(_, t)| t.present).count();
                let living = || members(s).filter(|(_, t)| t.present).map(|(_, t)| t);
                let demand: f64 = lived
                    .iter()
                    .map(|t| t.year_received_m3 + t.year_unmet_m3)
                    .sum();
                let received: f64 = lived.iter().map(|t| t.year_received_m3).sum();
                let driest = (0..12)
                    .filter_map(|m| {
                        let asked: f64 = lived.iter().map(|t| t.month_demand_m3[m]).sum();
                        let got: f64 = lived.iter().map(|t| t.month_received_m3[m]).sum();
                        (asked > 0.).then(|| (got / asked, m))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let asking: f64 = lived.iter().map(|t| t.hours_asking).sum();
                let short: f64 = lived.iter().map(|t| t.hours_short).sum();
                let days = ((months[month] - months[month - 12]) / 86_400) as f64;
                species_rows.push(json!({
                    "species": record.id,
                    "taxon": record.taxon,
                    "stated": survival(planted[b][s],probability,alive),
                    "computed": if lived.is_empty() { Value::Null } else { json!({
                        "water_demand_l_per_tree_day": demand / lived.len() as f64 / days * 1000.,
                        "water_met_share": (demand > 0.).then(|| received / demand),
                        "driest_month": driest.map(|(share, m)| json!({ "month": MONTHS[m], "water_met_share": share })),
                        "daylight_hours_short_of_water_share": (asking > 0.).then(|| short / asking),
                        // A leaf with nothing above it receives the extinction coefficient
                        // times the light on level ground, so that is the unshaded reference.
                        "light_on_leaves_share_of_unshaded": (unshaded_leaf_umol_m2 > 0.).then(|| {
                            lived.iter().map(|t| t.leaf_light_umol_m2).sum::<f64>()
                                / lived.len() as f64
                                / unshaded_leaf_umol_m2
                        }),
                    }) },
                    "calibrated": {
                        "mean_height_m": mean(living().map(|t| t.height_m)),
                        "mean_leaf_area_m2": mean(living().map(|t| t.leaf_area_m2)),
                        "mean_wood_kg_c": mean(living().map(|t| t.wood_mol_c * 0.012011)),
                    },
                }));
                let row = species_rows.last_mut().unwrap();
                if stated.sizes.contains_key(&record.id) {
                    row["stated"]["mean_crown_area_m2"] =
                        json!(mean(living().map(|t| t.crown_area_m2)));
                    for key in ["mean_height_m", "mean_leaf_area_m2"] {
                        row["stated"][key] = row["calibrated"]
                            .as_object_mut()
                            .unwrap()
                            .remove(key)
                            .unwrap();
                    }
                }
                if stated.roots.is_some() {
                    row["stated"]["rooting_depth_m"] =
                        json!(living().next().map(|t| t.rooting_depth_m));
                }
                if stated.light_pixels_per_block.is_some() {
                    row["computed_positions"]=json!(members(s).map(|(tree,t)|{
                        let p=&planting.scenario["plants"][tree.id as usize-1];
                        json!({"id":tree.id,"east_m":p["east_m"],"north_m":p["north_m"],"light_share":(t.hours_asking>0. && open_umol_m2>0.).then(||t.leaf_light_umol_m2/(LAYERED_EXTINCTION*open_umol_m2))})
                    }).collect::<Vec<_>>());
                }
            }
            let index = leaf_area / area;
            let stated_index = species_rows
                .iter()
                .all(|r| r["stated"].get("mean_leaf_area_m2").is_some());
            block_years[b].push(json!({
                "year": year,
                "computed": {
                    "rain_mm": rain_mm,
                    "transpiration_mm": transpiration_mm,
                    "soil_water_change_mm": stored_mm,
                    "evaporation_and_drainage_mm": rain_mm - transpiration_mm - stored_mm,
                    "lowest_plant_available_water": { "share": lowest_water[b].0, "month": MONTHS[lowest_water[b].1] },
                    "light_at_the_ground_share_of_open": if stated.light_pixels_per_block.is_some(){(open_umol_m2>0.).then(||ground[b]/open_umol_m2)}else{Some((-LAYERED_EXTINCTION * index).exp())},
                },
                "calibrated": if stated_index{json!({})}else{json!({"leaf_area_index":index})},
                "stated":if stated_index{json!({"leaf_area_index":index})}else{json!({})},
                "species": species_rows,
            }));
            ground[b] = 0.;
            lowest_water[b] = (f64::INFINITY, 0);
        }
        for track in &mut tracks {
            let present = track.present;
            *track = Track {
                present,
                received_m3: track.received_m3,
                unmet_m3: track.unmet_m3,
                height_m: track.height_m,
                leaf_area_m2: track.leaf_area_m2,
                wood_mol_c: track.wood_mol_c,
                reserve_share: track.reserve_share,
                ..Track::default()
            };
        }
    }

    let closing = run.state().clone();
    let unpaid: f64 = closing
        .plants
        .iter()
        .map(|p| p.unmet_respiration_mol_c)
        .sum();
    let again = Run::from_json_with_budget(&bytes, budget, || false)?
        .seek(Tick(end))?
        .hash()?;
    let reproducible = again == closing.hash()?;
    let calibration=match ecosim::claim::region(plan.site.region.as_deref().unwrap_or(""))?{
    Some(r)=>Calibration::Shipped{region:r.region,evidence:r.trees.source},
    None=>Calibration::Uncalibrated {
        reason: "No regional value ships for this site. Ranges span the US inventory capacities. Transfer to seedlings is untested.".into()},
    };
    let references: Vec<Value> = plan
        .references
        .iter()
        .map(|reference| {
            let s = planting
                .species
                .iter()
                .position(|r| r.id == reference.species)
                .ok_or_else(|| format!("reference species '{}' is not planted", reference.species))?;
            let rows: Vec<Value> = reference
                .mean_height_m
                .iter()
                .filter(|row| row.months_after_planting >= 1)
                .filter_map(|row| {
                    let run = monthly_height.get(row.months_after_planting as usize - 1)?[s]?;
                    Some(json!({ "months_after_planting": row.months_after_planting, "measured_m": row.value, "run_m": run }))
                })
                .collect();
            Ok(json!({
                "species": reference.species,
                "quantity": "mean height of the living trees, all blocks",
                "source": reference.source,
                "note": reference.note,
                "rows": rows,
            }))
        })
        .collect::<Result<_>>()?;
    // Water demand and shade follow tree size. Where the plan gives measured heights and
    // the run is far from the latest of them, the computed numbers inherit that error.
    let size_warnings: Vec<String> = references
        .iter()
        .filter_map(|reference| {
            let last = reference["rows"].as_array()?.last()?;
            let (measured, run) = (last["measured_m"].as_f64()?, last["run_m"].as_f64()?);
            (!(1. - SIZE_TOLERANCE..=1. + SIZE_TOLERANCE).contains(&(run / measured))).then(|| {
                format!(
                    "At {} months the run's {} are {run:.1} m tall against {measured:.1} m measured. Water demand and shade in later years are {} accordingly.",
                    last["months_after_planting"],
                    reference["species"].as_str().unwrap_or("trees"),
                    if run < measured { "understated" } else { "overstated" },
                )
            })
        })
        .collect();
    Ok(json!({
        "protocol": REPORT_PROTOCOL,
        "plan": {
            "name": plan.name,
            "sha256": Value::Null,
            "site": {
                "name": plan.site.name,
                "region":plan.site.region,
                "latitude_deg": plan.site.latitude_deg,
                "longitude_deg": plan.site.longitude_deg,
                "elevation_m": plan.site.elevation_m,
                "source": plan.site.source,
            },
            "planted": planting.first_day.to_string(),
            "years": plan.years,
            "trees": planting.trees.len(),
            "weather": planting.weather_source,
            "stock": { "height_m": plan.stock.height_m, "structural_mol_c": plan.stock.structural_mol_c, "source": plan.stock.source },
        },
        "classes": {
            "computed": {
                "may_say": ClaimClass::Computed.may_say(),
                "conditions": [
                    "the weather record named under plan.weather",
                    "the soil the plan states for each block",
                    "stated sizes where supplied, otherwise growth subject to the calibration status",
                ],
                "size_warnings": size_warnings,
                "field_evidence": "Light under a tall canopy was checked at Viçosa: close for the stand, wrong for a single 10 m cell. Light inside a young planting and water use of these species have no field check.",
            },
            "calibrated": {
                "may_say": ClaimClass::Calibrated.may_say(),
                "calibration": calibration,
                "inventory_fits":ecosim::claim::regions()?,
            },
            "stated": {
                "may_say": ClaimClass::Stated.may_say(),
                "seed": stated.seed,
                "sizes":stated.sizes,"roots":stated.roots,"light_pixels_per_block":stated.light_pixels_per_block,
                "survival": stated.survival.iter().map(|rate| json!({
                    "from_year": rate.from_year,
                    "to_year": rate.to_year,
                    "probability": rate.probability,
                    "source": rate.source,
                })).collect::<Vec<_>>(),
                "note": "Deaths are one draw under the seed, so two blocks of the same design differ by chance. The engine kills no tree by any rule of its own, so outside the stated intervals nothing dies.",
            },
        },
        "species": planting.species.iter().zip(&planting.rules).zip(&planting.leaf_profiles).map(|((record, rule), profile)| json!({
            "id": record.id,
            "taxon": record.taxon,
            "common_name": record.common_name,
            "leaf_curve": if *profile>=1000 {plan.leaf_groups.get(&record.id).copied().unwrap_or_default().description().to_string()}else{format!("measured on nursery seedlings at Londrina (leaf profile {profile})")},
            "max_height_m": { "value": rule.max_height_m, "evidence": record.parameters.get("max_height_m").map_or_else(||json!("assumed default tree ceiling"),|p|json!(p.evidence_tier)) },
            "max_leaf_area_m2": {
                "value": rule.max_leaf_area_m2,
                "evidence": record.parameters.get("max_leaf_area_m2").map_or_else(
                    || json!("default tree rule at the species' greatest height"),
                    |p| json!(p.evidence_tier),
                ),
            },
        })).collect::<Vec<_>>(),
        "soil_layer_bottoms_m": planting.layer_bottoms_m,
        "blocks": plan.blocks.iter().enumerate().map(|(b, block)| {
            let soil = &plan.soils[&block.soil];
            let design = &plan.designs[&block.design];
            json!({
                "name": block.name,
                "area_m2": area,
                "design": { "name": block.design, "spacing_m": design.spacing_m,"positions_m":design.positions_m, "note": design.note },
                "soil": {
                    "name": block.soil,
                    "texture": soil.texture,
                    "depth_m": soil.depth_m,
                    "plant_available_water_mm": planting.block_capacity_m3[b] * (1. - wilting) / area * 1000.,
                    "source": soil.source,
                },
                "trees": planting.trees.iter().filter(|t| t.block == b).count(),
                "years": block_years[b],
            })
        }).collect::<Vec<_>>(),
        "references": references,
        "floor": {
            "largest_water_residual_m3": largest_water_residual,
            "largest_carbon_residual_mol_c": largest_carbon_residual,
            "balances_close": largest_water_residual <= 1e-6 && largest_carbon_residual <= 1e-6,
            "tree_hours_above_a_size_ceiling": above_ceiling,
            "lowest_reserve_share": lowest_reserve_share,
            "unpaid_respiration_mol_c": unpaid,
            "two_runs_identical": reproducible,
            "closing_state_sha256": closing.hash()?,
        },
    }))
}

fn read(plan_path: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let plan = std::fs::read(plan_path)?;
    let named: Value = serde_json::from_slice(&plan)?;
    let weather = named["weather"]
        .as_str()
        .ok_or("the plan names no weather file")?;
    let path = std::path::Path::new(plan_path)
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join(weather);
    Ok((plan, std::fs::read(path)?))
}

fn extend_ranges(target: &mut Value, sample: &Value) {
    for (key, value) in sample.as_object().unwrap() {
        if let Some(x) = value.as_f64() {
            let range = &mut target["uncalibrated_range"][key];
            *range = json!([
                range[0].as_f64().unwrap_or(x).min(x),
                range[1].as_f64().unwrap_or(x).max(x)
            ]);
        }
    }
}

pub(crate) fn report(plan_bytes: &[u8], weather_bytes: &[u8]) -> Result<Value> {
    let mut planting = Planting::load(plan_bytes, weather_bytes)?;
    let mut report = evaluate(&planting)?;
    if planting.scenario.get("tree_capacity_region").is_none() {
        for fit in ecosim::claim::regions()? {
            planting.scenario["tree_capacity_region"] = json!(fit.region);
            let run = evaluate(&planting)?;
            report["classes"]["calibrated"]["sensitivity_floors"][&fit.region] =
                run["floor"].clone();
            for (i, b) in report["blocks"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                for (j, y) in b["years"].as_array_mut().unwrap().iter_mut().enumerate() {
                    let other = &run["blocks"][i]["years"][j];
                    extend_ranges(&mut y["calibrated"], &other["calibrated"]);
                    for (k, row) in y["species"].as_array_mut().unwrap().iter_mut().enumerate() {
                        extend_ranges(&mut row["calibrated"], &other["species"][k]["calibrated"]);
                    }
                }
            }
        }
    }
    report["plan"]["sha256"] = json!(ecosim::checksum(plan_bytes));
    Ok(report)
}

pub(crate) fn print(args: &[String]) -> Result<()> {
    let (path, mode) = match args {
        [path] => (path, "json"),
        [path, flag] if flag == "--markdown" => (path, "markdown"),
        [path, flag] if flag == "--scenario" => (path, "scenario"),
        _ => return invalid("usage: nature planting-report PLAN [--markdown | --scenario]"),
    };
    let (plan, weather) = read(path)?;
    match mode {
        "scenario" => {
            let p = Planting::load(&plan, &weather)?;
            Run::from_json_with_budget(
                &p.scenario_bytes()?,
                ReplayBudget(REPORT_WORK.try_into()?),
                || false,
            )?;
            println!("{}", p.scenario);
        }
        "markdown" => print!("{}", markdown(&report(&plan, &weather)?)),
        _ => println!(
            "{}",
            serde_json::to_string_pretty(&report(&plan, &weather)?)?
        ),
    }
    Ok(())
}

fn range_cell(v: &Value, key: &str, digits: usize) -> String {
    let base = num(&v[key], digits);
    let bounds = &v["uncalibrated_range"][key];
    if bounds.is_array() {
        format!(
            "{} [{}–{}]",
            base,
            num(&bounds[0], digits),
            num(&bounds[1], digits)
        )
    } else {
        base
    }
}

fn pct(value: &Value) -> String {
    value
        .as_f64()
        .map_or_else(|| "—".into(), |v| format!("{:.0}%", v * 100.))
}

fn num(value: &Value, digits: usize) -> String {
    value
        .as_f64()
        .map_or_else(|| "—".into(), |v| format!("{v:.digits$}"))
}

/// The report for a reader: one section per class, the years 1, 2, 5 and the last.
pub(crate) fn markdown(report: &Value) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let plan = &report["plan"];
    let years = plan["years"].as_u64().unwrap_or(0);
    let shown: Vec<u64> = [1, 2, 5, years]
        .into_iter()
        .filter(|y| *y >= 1 && *y <= years)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let blocks = report["blocks"].as_array().map_or(&[][..], Vec::as_slice);
    fn year_of(block: &Value, year: u64) -> &Value {
        &block["years"][year as usize - 1]
    }
    let _ = writeln!(
        out,
        "# {}\n",
        plan["name"].as_str().unwrap_or("Planting report")
    );
    let _ = writeln!(
        out,
        "{} trees planted on {} at {} ({:.4}°, {:.4}°, {} m), followed for {} years. Protocol `{}`.\n",
        plan["trees"],
        plan["planted"].as_str().unwrap_or(""),
        plan["site"]["name"].as_str().unwrap_or(""),
        plan["site"]["latitude_deg"].as_f64().unwrap_or(0.),
        plan["site"]["longitude_deg"].as_f64().unwrap_or(0.),
        plan["site"]["elevation_m"],
        years,
        report["protocol"].as_str().unwrap_or(""),
    );
    let _ = writeln!(
        out,
        "- **Weather.** {}",
        plan["weather"].as_str().unwrap_or("")
    );
    let _ = writeln!(
        out,
        "- **Planting stock.** {} m tall, {} mol C. {}\n",
        plan["stock"]["height_m"],
        plan["stock"]["structural_mol_c"],
        plan["stock"]["source"].as_str().unwrap_or("")
    );
    let _ = writeln!(
        out,
        "| Block | Design | Trees | Soil | Plant-available water |"
    );
    let _ = writeln!(out, "| --- | --- | ---: | --- | ---: |");
    for block in blocks {
        let _ = writeln!(
            out,
            "| {} | {} at {} × {} m | {} | {}, {} m deep | {} mm |",
            block["name"].as_str().unwrap_or(""),
            block["design"]["name"].as_str().unwrap_or(""),
            block["design"]["spacing_m"][0],
            block["design"]["spacing_m"][1],
            block["trees"],
            block["soil"]["texture"].as_str().unwrap_or(""),
            block["soil"]["depth_m"],
            num(&block["soil"]["plant_available_water_mm"], 0),
        );
    }

    let computed = &report["classes"]["computed"];
    let _ = writeln!(out, "\n## Computed: water and light\n");
    let _ = writeln!(
        out,
        "{} It holds under:\n",
        computed["may_say"].as_str().unwrap_or("")
    );
    for condition in computed["conditions"].as_array().into_iter().flatten() {
        let _ = writeln!(out, "- {}", condition.as_str().unwrap_or(""));
    }
    for warning in computed["size_warnings"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "\n**Size warning.** {}",
            warning.as_str().unwrap_or("")
        );
    }
    let _ = writeln!(
        out,
        "\n{}\n",
        computed["field_evidence"].as_str().unwrap_or("")
    );
    let _ = writeln!(out, "### Water of each block\n");
    let _ = writeln!(
        out,
        "| Block | Year | Rain (mm) | Transpiration (mm) | Evaporation and drainage (mm) | Lowest plant-available water | Light at the ground |"
    );
    let _ = writeln!(out, "| --- | ---: | ---: | ---: | ---: | --- | ---: |");
    for block in blocks {
        for &year in &shown {
            let c = &year_of(block, year)["computed"];
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} in {} | {} |",
                block["name"].as_str().unwrap_or(""),
                year,
                num(&c["rain_mm"], 0),
                num(&c["transpiration_mm"], 0),
                num(&c["evaporation_and_drainage_mm"], 0),
                pct(&c["lowest_plant_available_water"]["share"]),
                c["lowest_plant_available_water"]["month"]
                    .as_str()
                    .unwrap_or(""),
                pct(&c["light_at_the_ground_share_of_open"]),
            );
        }
    }
    for block in blocks {
        let _ = writeln!(
            out,
            "\n### Species in {}\n",
            block["name"].as_str().unwrap_or("")
        );
        let heads: Vec<String> = shown.iter().map(|y| format!("year {y}")).collect();
        let _ = writeln!(
            out,
            "| Species | Light on the leaves, share of an unshaded tree's ({h}) | Water demand met ({h}) | Demand met in the driest month ({h}) | Demand, litres per tree per day ({h}) |",
            h = heads.join(" / ")
        );
        let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
        let rows = year_of(block, 1)["species"].as_array().map_or(0, Vec::len);
        for row in 0..rows {
            let cell = |f: &dyn Fn(&Value) -> String| -> String {
                shown
                    .iter()
                    .map(|&y| f(&year_of(block, y)["species"][row]["computed"]))
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            let _ = writeln!(
                out,
                "| *{}* | {} | {} | {} | {} |",
                year_of(block, 1)["species"][row]["taxon"]
                    .as_str()
                    .unwrap_or("")
                    .split(' ')
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" "),
                cell(&|c| pct(&c["light_on_leaves_share_of_unshaded"])),
                cell(&|c| pct(&c["water_met_share"])),
                cell(&|c| format!(
                    "{} ({})",
                    pct(&c["driest_month"]["water_met_share"]),
                    c["driest_month"]["month"].as_str().map_or("—", |m| &m[..3])
                )),
                cell(&|c| num(&c["water_demand_l_per_tree_day"], 1)),
            );
        }
    }

    let assumptions = &report["classes"]["stated"];
    if let Some(roots) = assumptions["roots"].as_object() {
        let _ = writeln!(
            out,
            "\nStated root depth starts at {} m and increases by {} m per year up to the soil depth. {}",
            roots["hole_depth_m"],
            roots["metres_per_year"],
            roots["source"].as_str().unwrap_or("")
        );
    }
    if let Some(n) = assumptions["light_pixels_per_block"].as_u64() {
        let _ = writeln!(
            out,
            "\n### Computed light by position\n\nAdjacent blocks run west to east with {n} × {n} light samples per block. Coordinates are stated in metres.\n\n| Block | Tree | East | North | Light relative to open leaves in year {years} |\n|---|---|---|---|---|"
        );
        for block in blocks {
            for species in block["years"][years as usize - 1]["species"]
                .as_array()
                .into_iter()
                .flatten()
            {
                for p in species["computed_positions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} | {} |",
                        block["name"].as_str().unwrap_or(""),
                        p["id"],
                        p["east_m"],
                        p["north_m"],
                        pct(&p["light_share"])
                    );
                }
            }
        }
    }
    let calibrated = &report["classes"]["calibrated"];
    let _ = writeln!(out, "\n## Size and growth\n");
    if let Some(sizes) = assumptions["sizes"].as_object() {
        for (id, s) in sizes {
            let _ = writeln!(
                out,
                "- Stated geometry for {id} — {}",
                s["source"].as_str().unwrap_or("")
            );
        }
    }
    for s in report["species"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "- {} — {}",
            s["id"].as_str().unwrap(),
            s["leaf_curve"].as_str().unwrap()
        );
    }
    let _ = writeln!(
        out,
        "\nStated sizes follow the supplied schedule. Other sizes are in the calibrated class.\n"
    );
    let _ = writeln!(out, "{}\n", calibrated["may_say"].as_str().unwrap_or(""));
    if let Some(region) = calibrated["calibration"]["region"].as_str() {
        let _ = writeln!(
            out,
            "Regional capacity from {region}. Inventory evidence applies to mature trees. Seedling transfer is untested."
        );
    } else {
        let _ = writeln!(
            out,
            "**Uncalibrated here.** {} Brackets show the range across the regional runs. The separate reference value can lie outside this range.",
            calibrated["calibration"]["reason"].as_str().unwrap_or("")
        );
    }
    let heads: Vec<String> = shown.iter().map(|y| format!("year {y}")).collect();
    let _ = writeln!(
        out,
        "| Block | Species | Mean height, m ({h}) | Mean leaf area per tree, m² ({h}) | Leaf area index of the block ({h}) |",
        h = heads.join(" / ")
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for block in blocks {
        let rows = year_of(block, 1)["species"].as_array().map_or(0, Vec::len);
        for row in 0..rows {
            let cell = |key: &str, digits: usize| -> String {
                shown
                    .iter()
                    .map(|&y| {
                        let species = &block["years"][y as usize - 1]["species"][row];
                        if species["stated"].get(key).is_some() {
                            num(&species["stated"][key], digits)
                        } else {
                            range_cell(&species["calibrated"], key, digits)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            let index = shown
                .iter()
                .map(|&y| {
                    let year = &block["years"][y as usize - 1];
                    if year["stated"]["leaf_area_index"].is_number() {
                        format!("stated {}", num(&year["stated"]["leaf_area_index"], 1))
                    } else {
                        range_cell(&year["calibrated"], "leaf_area_index", 1)
                    }
                })
                .collect::<Vec<_>>()
                .join(" / ");
            let _ = writeln!(
                out,
                "| {} | *{}* | {} | {} | {} |",
                block["name"].as_str().unwrap_or(""),
                year_of(block, 1)["species"][row]["taxon"]
                    .as_str()
                    .unwrap_or("")
                    .split(' ')
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" "),
                format_args!(
                    "{} {}",
                    if year_of(block, 1)["species"][row]["stated"]
                        .get("mean_height_m")
                        .is_some()
                    {
                        "stated"
                    } else {
                        "calibrated"
                    },
                    cell("mean_height_m", 1)
                ),
                cell("mean_leaf_area_m2", 1),
                if row == 0 { index } else { String::new() },
            );
        }
    }
    for reference in report["references"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "\n**Measured at the site, for comparison: {} of `{}`.** {} {}\n",
            reference["quantity"].as_str().unwrap_or(""),
            reference["species"].as_str().unwrap_or(""),
            reference["source"].as_str().unwrap_or(""),
            reference["note"].as_str().unwrap_or(""),
        );
        let _ = writeln!(
            out,
            "| Months after planting | Measured (m) | This run (m) |"
        );
        let _ = writeln!(out, "| ---: | ---: | ---: |");
        for row in reference["rows"].as_array().into_iter().flatten() {
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                row["months_after_planting"],
                num(&row["measured_m"], 2),
                num(&row["run_m"], 2)
            );
        }
    }

    let stated = &report["classes"]["stated"];
    let _ = writeln!(out, "\n## Stated: survival\n");
    let _ = writeln!(out, "{}\n", stated["may_say"].as_str().unwrap_or(""));
    for rate in stated["survival"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "- **Years {} to {}: {} of the living trees survive.** {}",
            rate["from_year"],
            rate["to_year"],
            pct(&rate["probability"]),
            rate["source"].as_str().unwrap_or("")
        );
    }
    let _ = writeln!(
        out,
        "- {} Seed {}.\n",
        stated["note"].as_str().unwrap_or(""),
        stated["seed"]
    );
    let _ = writeln!(
        out,
        "| Block | Species | Planted | Alive draw, expected [5th–95th percentiles] ({}) |",
        heads.join(" / ")
    );
    let _ = writeln!(out, "| --- | --- | ---: | --- |");
    for block in blocks {
        let rows = year_of(block, 1)["species"].as_array().map_or(0, Vec::len);
        for row in 0..rows {
            let first = &year_of(block, 1)["species"][row];
            let _ = writeln!(
                out,
                "| {} | *{}* | {} | {} |",
                block["name"].as_str().unwrap_or(""),
                first["taxon"]
                    .as_str()
                    .unwrap_or("")
                    .split(' ')
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" "),
                first["stated"]["planted"],
                shown
                    .iter()
                    .map(|&y| {
                        let v = &block["years"][y as usize - 1]["species"][row]["stated"];
                        format!(
                            "{}, {} [{}–{}]",
                            v["alive"],
                            num(&v["expected_alive"], 1),
                            v["alive_p05_p95"][0],
                            v["alive_p05_p95"][1]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        }
    }

    let floor = &report["floor"];
    let _ = writeln!(out, "\n## Floor\n");
    let _ = writeln!(
        out,
        "- **Balances.** Largest water residual {:.1e} m³, largest carbon residual {:.1e} mol C.",
        floor["largest_water_residual_m3"]
            .as_f64()
            .unwrap_or(f64::NAN),
        floor["largest_carbon_residual_mol_c"]
            .as_f64()
            .unwrap_or(f64::NAN)
    );
    let _ = writeln!(
        out,
        "- **Size ceilings.** {} tree-hours above a ceiling. They hold by construction.",
        floor["tree_hours_above_a_size_ceiling"]
    );
    let _ = writeln!(
        out,
        "- **Reserves.** Lowest reserve {} of structure; unpaid respiration {} mol C.",
        pct(&floor["lowest_reserve_share"]),
        num(&floor["unpaid_respiration_mol_c"], 3)
    );
    let _ = writeln!(
        out,
        "- **Reproducible.** Two runs identical: {}. Closing state `{}`.",
        floor["two_runs_identical"],
        floor["closing_state_sha256"].as_str().unwrap_or("")
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &[u8] = include_bytes!("../../../data/restoration-planting/plan.json");
    const WEATHER: &[u8] = include_bytes!("../../../data/restoration-planting/weather.json");

    /// The flagship plan cut down to chosen blocks, years and stated survival.
    fn plan(years: u32, blocks: Value, designs: Option<Value>, survival: Value) -> Vec<u8> {
        let mut plan: Value = serde_json::from_slice(PLAN).unwrap();
        plan["years"] = json!(years);
        plan["blocks"] = blocks;
        if let Some(designs) = designs {
            plan["designs"] = designs;
        }
        plan["stated"]["survival"] = survival;
        plan["references"] = json!([]);
        serde_json::to_vec(&plan).unwrap()
    }

    #[test]
    fn the_flagship_plan_becomes_a_scenario_the_engine_accepts() -> Result<()> {
        let planting = Planting::load(PLAN, WEATHER)?;
        let per_block: Vec<usize> = (0..6)
            .map(|b| planting.trees.iter().filter(|t| t.block == b).count())
            .collect();
        assert_eq!(per_block, [54, 54, 36, 36, 54, 54]);
        assert_eq!(planting.species.len(), 7);
        assert_eq!(planting.layer_bottoms_m, [0.1, 0.6, 2.0]);
        // Plant-available water: 0.16 m³/m³ of clay over 2.0 m and over 0.6 m.
        let available_mm = |b: usize| {
            planting.block_capacity_m3[b] * (1. - DEFAULT_WILTING_CAPACITY_FRACTION) / 324. * 1000.
        };
        assert!((available_mm(0) - 320.).abs() < 1e-9 && (available_mm(1) - 96.).abs() < 1e-9);
        let run = Run::from_json_with_budget(
            &planting.scenario_bytes()?,
            ReplayBudget(REPORT_WORK.try_into()?),
            || false,
        )?;
        assert_eq!(run.state().plants.len(), 288);
        // Ten years from 1 December 2010, local time three hours behind UTC.
        assert_eq!(run.garden().start().0, 1_291_172_400);
        assert_eq!(
            run.garden().end_exclusive().0 - run.garden().start().0,
            3653 * 86_400
        );
        // A tree on the shallow soil roots to 0.6 m and no further.
        let shallow = run
            .state()
            .plants
            .iter()
            .find(|p| p.east_m > 18. && p.east_m < 36.);
        assert_eq!(run.plant_rooting_depth_m(shallow.unwrap()), Some(0.6));
        Ok(())
    }

    #[test]
    fn a_plan_that_states_no_survival_is_refused() {
        let mut plan: Value = serde_json::from_slice(PLAN).unwrap();
        plan.as_object_mut().unwrap().remove("stated");
        let error = Planting::load(&serde_json::to_vec(&plan).unwrap(), WEATHER)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("states no survival rate"), "{error}");
        // An interval beyond the plan, or a rate without a source, is refused as well.
        for survival in [
            json!([{ "from_year": 0, "to_year": 11, "probability": 0.9, "source": "x" }]),
            json!([{ "from_year": 0, "to_year": 1, "probability": 0.9, "source": " " }]),
            json!([
                { "from_year": 0, "to_year": 2, "probability": 0.9, "source": "x" },
                { "from_year": 1, "to_year": 3, "probability": 0.9, "source": "x" }
            ]),
        ] {
            let mut plan: Value = serde_json::from_slice(PLAN).unwrap();
            plan["stated"]["survival"] = survival;
            assert!(Planting::load(&serde_json::to_vec(&plan).unwrap(), WEATHER).is_err());
        }
    }

    #[test]
    fn a_tree_alone_has_the_light_of_an_unshaded_tree_and_every_number_has_its_class() -> Result<()>
    {
        let alone = json!({ "alone": {
            "spacing_m": [18, 18], "species": ["trema-micranthum"], "note": "One tree in the block."
        }});
        let report = report(
            &plan(
                1,
                json!([{ "name": "One tree", "design": "alone", "soil": "deep clay" }]),
                Some(alone),
                json!([{ "from_year": 0, "to_year": 1, "probability": 1.0, "source": "None die, to isolate light." }]),
            ),
            WEATHER,
        )?;
        let year = &report["blocks"][0]["years"][0];
        let tree = &year["species"][0];
        assert_eq!(
            tree["stated"],
            json!({ "planted": 1, "alive": 1,"expected_alive":1.0,"alive_p05_p95":[1,1] })
        );
        let range = tree["calibrated"]["uncalibrated_range"]["mean_height_m"]
            .as_array()
            .unwrap();
        assert!(range[0].as_f64().unwrap() < range[1].as_f64().unwrap());
        for floor in report["classes"]["calibrated"]["sensitivity_floors"]
            .as_object()
            .unwrap()
            .values()
        {
            assert_eq!(floor["balances_close"], true);
            assert_eq!(floor["two_runs_identical"], true);
        }
        let light = tree["computed"]["light_on_leaves_share_of_unshaded"]
            .as_f64()
            .unwrap();
        // Its own few leaves shade one another by less than half a percent.
        assert!((0.995..=1.0).contains(&light), "{light}");
        let water = &year["computed"];
        let rain = water["rain_mm"].as_f64().unwrap();
        // The 365 daily totals of the weather file from 1 December 2010 sum to 2,022.36 mm.
        assert!((rain - 2022.36).abs() < 1e-6, "{rain}");
        let closes = rain
            - water["transpiration_mm"].as_f64().unwrap()
            - water["soil_water_change_mm"].as_f64().unwrap()
            - water["evaporation_and_drainage_mm"].as_f64().unwrap();
        assert!(closes.abs() < 1e-9);
        assert!(tree["calibrated"]["mean_height_m"].as_f64().unwrap() > 0.4);
        assert_eq!(
            report["classes"]["calibrated"]["calibration"]["status"],
            "uncalibrated"
        );
        for class in ClaimClass::ALL {
            assert_eq!(report["classes"][class.label()]["may_say"], class.may_say());
        }
        let floor = &report["floor"];
        assert_eq!(floor["balances_close"], true);
        assert_eq!(floor["two_runs_identical"], true);
        assert_eq!(floor["tree_hours_above_a_size_ceiling"], 0);
        assert_eq!(floor["unpaid_respiration_mol_c"], 0.0);
        assert!(markdown(&report).contains("## Stated: survival"));
        Ok(())
    }

    #[test]
    fn trees_die_only_in_the_interval_the_plan_states_and_shade_follows_height() -> Result<()> {
        let report = report(
            &plan(
                2,
                json!([{ "name": "Mixed", "design": "mixed", "soil": "shallow clay" }]),
                None,
                json!([{ "from_year": 0, "to_year": 1, "probability": 0.5, "source": "Half die, to see the draw." }]),
            ),
            WEATHER,
        )?;
        let years = report["blocks"][0]["years"].as_array().unwrap();
        let alive = |year: usize| -> u64 {
            years[year]["species"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["stated"]["alive"].as_u64().unwrap())
                .sum()
        };
        // 54 planted; the draw under seed 2010 leaves about half, and none die afterwards.
        assert!((20..=34).contains(&alive(0)), "{}", alive(0));
        assert_eq!(alive(0), alive(1));
        // In the second year the tallest species has more light on its leaves than the shortest.
        let species = years[1]["species"].as_array().unwrap();
        let by_height = |pick: fn(f64, f64) -> bool| {
            species
                .iter()
                .filter(|s| s["stated"]["alive"].as_u64().unwrap() > 0)
                .reduce(|a, b| {
                    let height = |s: &Value| s["calibrated"]["mean_height_m"].as_f64().unwrap();
                    if pick(height(a), height(b)) { a } else { b }
                })
                .unwrap()
        };
        let light = |s: &Value| {
            s["computed"]["light_on_leaves_share_of_unshaded"]
                .as_f64()
                .unwrap()
        };
        let (tallest, shortest) = (by_height(|a, b| a >= b), by_height(|a, b| a <= b));
        assert!(light(tallest) > light(shortest));
        assert!(light(tallest) <= 1.0);
        Ok(())
    }

    const LAYOUT: &[u8] = include_bytes!("../../../data/restoration-planting/layout.json");

    #[test]
    fn sourced_sizes_and_deepening_roots_drive_cross_block_shade() -> Result<()> {
        let planting = Planting::load(LAYOUT, WEATHER)?;
        let mut run = Run::from_json(&planting.scenario_bytes()?)?;
        assert_eq!(run.state().plants[0].rooting_depth_m, Some(0.1));
        assert_eq!(run.state().plants[0].root_access.len(), 1);
        let at = boundary(planting.first_day, planting.utc_offset_h, 6)?;
        let p = &run.seek(Tick(at))?.plants[0];
        assert_eq!(p.height_m, 3.);
        assert_eq!(p.leaf_area_m2, 9.);
        assert!((0.24..0.26).contains(&p.rooting_depth_m.unwrap()));
        assert_eq!(p.root_access.len(), 2);
        let end = run.garden().end_exclusive();
        assert_eq!(run.seek(end)?.plants[0].rooting_depth_m, Some(0.6));
        let r = evaluate(&planting)?;
        let nurse = &r["blocks"][0]["years"][1]["species"][0];
        assert_eq!(nurse["stated"]["mean_height_m"], 5.);
        assert_eq!(nurse["stated"]["mean_crown_area_m2"], 16.);
        assert_eq!(nurse["stated"]["rooting_depth_m"], 0.6);
        assert!(r["blocks"][0]["years"][1]["stated"]["leaf_area_index"].is_number());
        assert!(nurse["calibrated"].get("mean_height_m").is_none());
        let east = &r["blocks"][1]["years"][1]["species"][0]["computed_positions"];
        assert!(
            east[0]["light_share"].as_f64().unwrap() < east[1]["light_share"].as_f64().unwrap()
        );
        assert_eq!(r["floor"]["balances_close"], true);
        assert_eq!(r["floor"]["two_runs_identical"], true);
        Ok(())
    }

    #[test]
    fn assumed_tree_profiles_and_capacity_lookup_are_explicit() -> Result<()> {
        let mut v: Value = serde_json::from_slice(LAYOUT)?;
        v["designs"]["receivers"]["species"] = json!(["ginkgo-biloba", "platanus-x-acerifolia"]);
        v["leaf_groups"] =
            json!({"ginkgo-biloba":"pioneer","platanus-x-acerifolia":"shade_tolerant"});
        v["site"]["region"] = json!("US-VT");
        let p = Planting::load(&serde_json::to_vec(&v)?, WEATHER)?;
        assert_eq!(p.scenario["tree_capacity_region"], "US-VT");
        let a = p.scenario["direct_leaf_profiles"].as_array().unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[0]["basis"], "assumed");
        assert_ne!(a[0]["id"], a[1]["id"]);
        assert_ne!(a[0]["response"], a[1]["response"]);
        Run::from_json(&p.scenario_bytes()?)?;
        v["stated"]["sizes"]["trema-micranthum"]["source"] = json!("");
        let p = Planting::load(&serde_json::to_vec(&v)?, WEATHER)?;
        assert!(Run::from_json(&p.scenario_bytes()?).is_err());
        Ok(())
    }

    #[test]
    fn exact_survival_bounds_include_degenerate_and_large_blocks() {
        assert_eq!(survival(10, 0.5, 4)["alive_p05_p95"], json!([2, 8]));
        assert_eq!(survival(2000, 0., 0)["alive_p05_p95"], json!([0, 0]));
        assert_eq!(
            survival(2000, 0.5, 999)["alive_p05_p95"],
            json!([963, 1037])
        );
    }

    #[test]
    fn afternoon_shadow_reaches_beyond_the_nurse_crown() -> Result<()> {
        use ecosim::Metres;
        let mut v: Value = serde_json::from_slice(LAYOUT)?;
        v["stated"]["sizes"]["trema-micranthum"]["points"] = json!([{
            "months_after_planting":0,"height_m":5,"crown_area_m2":16,"leaf_area_m2":20
        }]);
        let p = Planting::load(&serde_json::to_vec(&v)?, WEATHER)?;
        let mut run = Run::from_json(&p.scenario_bytes()?)?;
        let start = run.garden().start().0;
        let mut shaded = false;
        for hour in 12..18 {
            run.seek(Tick(start + hour * 3600))?;
            let sensor = run.crown_profile(Metres(13.5), Metres(5.5), &[Metres(0.)])?;
            assert_eq!(sensor.readings[0].leaf_area_index_above, 0.);
            shaded |= sensor.readings[0].ppfd < sensor.open_ppfd * 0.95;
            let state = run.seek(Tick(start + (hour + 1) * 3600))?;
            let ground = state.crown_light.as_ref().unwrap().ground_ppfd[sensor.cell.0 as usize];
            assert!((sensor.readings[0].ppfd - ground).abs() < 1e-8);
            let b = state.photons.as_ref().unwrap();
            assert!((b.incident_mol - b.assigned_to_leaves_mol - b.unassigned_mol).abs() < 1e-8);
        }
        assert!(shaded);
        Ok(())
    }
}
