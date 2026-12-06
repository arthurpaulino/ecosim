//! The three classes every output belongs to (roadmap, "Where conclusions hold").
//!
//! A number the engine works out from weather and the site is *computed*. A number that
//! needs a value fitted to local measurements is *calibrated*. A number that follows from
//! a rate the user gives is *stated*: the engine does not predict the rate.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimClass {
    /// Water demand and supply, light and shade, carbon and water budgets, size limits.
    Computed,
    /// Growth of trees and stands, and biomass.
    Calibrated,
    /// Survival and death, pests, disease, herbivory, pollination, dispersal, soil biota,
    /// and which species arrive.
    Stated,
}

impl ClaimClass {
    pub const ALL: [Self; 3] = [Self::Computed, Self::Calibrated, Self::Stated];

    pub fn label(self) -> &'static str {
        match self {
            Self::Computed => "computed",
            Self::Calibrated => "calibrated",
            Self::Stated => "stated",
        }
    }

    /// What a product may say about a number of this class.
    pub fn may_say(self) -> &'static str {
        match self {
            Self::Computed => {
                "A result, conditional on the weather and the site description, with its field score."
            }
            Self::Calibrated => {
                "A result that is right on average for a region whose fitted value is shipped, for comparing options. Without that value it is uncalibrated and is not a forecast."
            }
            Self::Stated => {
                "What follows from a rate or a scenario the user gives. Never a forecast of the rate itself."
            }
        }
    }
}

/// Whether a calibrated number has the regional value it needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Calibration {
    /// A value fitted to remeasurements in this region ships with the project.
    Shipped { region: String, evidence: String },
    /// No value exists for the place. The number shows what the unfitted rules do.
    Uncalibrated { reason: String },
}

/// Evidence from the original inventory experiments. These are separate fits
/// for tree diameter change and for stand carbon change.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub development_plots: u32,
    pub held_out_plots: u32,
    pub first_year: u16,
    pub last_year: u16,
    pub held_out_rmse: f64,
    pub unit: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub region: String,
    pub capacity_umol_m2_s: f64,
    pub fertility: f64,
    pub trees: Evidence,
    pub stands: Evidence,
}

pub fn regions() -> crate::Result<Vec<Region>> {
    let rows: Vec<Region> =
        serde_json::from_str(include_str!("../../../../data/regional-calibration.json"))?;
    let mut seen = std::collections::BTreeSet::new();
    if rows.is_empty()
        || rows.iter().any(|row| {
            row.region.is_empty()
                || !seen.insert(&row.region)
                || row.fertility <= 0.
                || row.capacity_umol_m2_s <= 0.
                || [&row.trees, &row.stands].iter().any(|e| {
                    e.source.is_empty()
                        || e.unit.is_empty()
                        || e.first_year >= e.last_year
                        || e.held_out_rmse < 0.
                        || e.development_plots == 0
                        || e.held_out_plots == 0
                })
        })
    {
        return Err(crate::Error::Invalid("regional calibration table"));
    }
    Ok(rows)
}

pub fn region(code: &str) -> crate::Result<Option<Region>> {
    Ok(regions()?.into_iter().find(|r| r.region == code))
}

/// Experiment reports mix observations, outcomes and accounting diagnostics. Keep
/// the numeric payload intact and index the numeric leaves by JSON pointer.
/// A star replaces an array index. The closest recognised quantity determines
/// the class of a nested statistic (for example live_carbon/p95).
fn field_class(key: &str, parent: ClaimClass) -> ClaimClass {
    use ClaimClass::*;
    let k = key.to_ascii_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|t| k.contains(t));
    if has(&[
        "residual",
        "balance",
        "budget_error",
        "elapsed",
        "wall_seconds",
        "rss_kib",
        "_ms",
        "timing",
    ]) {
        Computed
    } else if matches!(
        k.as_str(),
        "id" | "at"
            | "from"
            | "to"
            | "start"
            | "end"
            | "year"
            | "years"
            | "month"
            | "day"
            | "seed"
            | "cell"
            | "rows_north_to_south"
            | "n"
            | "grid"
            | "source"
            | "input"
            | "parameters"
            | "events"
            | "site"
            | "region"
            | "stated"
            | "trees"
            | "plots"
            | "coordinates"
            | "east_m"
            | "north_m"
            | "width_m"
            | "columns"
            | "start_utc"
            | "end_utc"
            | "samples"
            | "species_index"
            | "stems_ha"
            | "year_0"
            | "year_1"
            | "year_2"
            | "sample_size"
            | "coverage_utc"
            | "stated_rate"
            | "first_year"
            | "last_year"
            | "planted_at"
            | "planted"
            | "rooting_depth_m"
            | "interval"
            | "plants_count"
            | "step_seconds"
            | "cells"
            | "steps"
            | "replicates"
    ) || k.ends_with("_id")
        || k.ends_with("_index") && !k.contains("leaf_area")
        || has(&[
            "observed",
            "measured",
            "modis_lai",
            "tower_dt_",
            "tower_nt_",
            "tower_reco_",
            "utc_s",
            "_seed",
            "seed_",
            "seedling_count",
            "surviv",
            "mortality",
            "recruit",
            "alive",
            "deaths",
            "died",
            "ingrowth",
            "pollinat",
            "fruit",
            "flower",
            "habitat",
            "fauna",
            "animal",
            "species_share",
            "stems",
            "disturb",
            "harvest",
            "burned",
            "fire_",
            "windthrow",
            "taxon",
            "richness",
            "presence",
            "dispers",
            "gap_fraction",
            "cohorts",
            "prescribed",
            "latitude",
            "longitude",
            "elevation_m",
            "spacing",
            "provenance",
        ])
    {
        Stated
    } else if has(&[
        "water",
        "ppfd",
        "rain",
        "drain",
        "irrigat",
        "evap",
        "transpir",
        "humidity",
        "temperature",
        "solar",
        "soil_m",
        "soil_vol",
        "photon",
        "light",
        "shade",
        "assimilation",
        "respiration",
        "uptake",
        "flux",
        "radiation",
        "nitrogen",
        "max_height",
        "max_leaf_area",
        "computed",
        "openness",
        "transmission",
        "demand",
        "exposure",
        "_par_",
    ]) {
        Computed
    } else if has(&[
        "biomass",
        "agb",
        "height",
        "diameter",
        "dbh",
        "crown",
        "leaf_area",
        "basal_area",
        "growth",
        "increment",
        "wood_mol",
        "root_mol",
        "leaf_mol",
        "reserve_mol",
        "structural_mol",
        "live_carbon",
        "aboveground",
        "belowground",
        "stored_carbon",
        "tree_carbon",
        "mass_kg",
        "calibrated",
        "fertility",
        "pace_multiplier",
        "lai_",
    ]) {
        Calibrated
    } else {
        parent
    }
}

pub fn number_classes(value: &serde_json::Value, default: ClaimClass) -> serde_json::Value {
    use serde_json::Value;
    fn visit(
        v: &Value,
        path: &mut String,
        class: ClaimClass,
        stated_input: bool,
        out: &mut serde_json::Map<String, Value>,
    ) {
        let len = path.len();
        match v {
            Value::Number(_) => {
                if !out.contains_key(path.as_str()) {
                    out.insert(path.clone(), Value::from(class.label()));
                }
            }
            Value::Array(rows) => {
                path.push_str("/*");
                for row in rows {
                    visit(row, path, class, stated_input, out);
                }
            }
            Value::Object(fields) => {
                for (key, child) in fields {
                    path.push('/');
                    path.push_str(&key.replace('~', "~0").replace('/', "~1"));
                    let input = stated_input
                        || matches!(
                            path.as_str(),
                            "/receiver/height_above_ground_m"
                                | "/profile/readings/*/height_m"
                                | "/exposure/readings/*/height_m"
                                | "/rows/*/nurse_east_m"
                        )
                        || matches!(
                            key.as_str(),
                            "input"
                                | "inputs"
                                | "observations"
                                | "forcing"
                                | "stated"
                                | "events"
                                | "parameters"
                                | "grid"
                        );
                    let next = if input {
                        ClaimClass::Stated
                    } else {
                        field_class(key, class)
                    };
                    visit(child, path, next, input, out);
                    path.truncate(len);
                }
            }
            _ => {}
        }
        path.truncate(len);
    }
    let mut out = serde_json::Map::new();
    visit(value, &mut String::new(), default, false, &mut out);
    Value::Object(out)
}

pub fn labelled(
    report: impl Serialize,
    default: ClaimClass,
) -> serde_json::Result<serde_json::Value> {
    let mut value = serde_json::to_value(report)?;
    fn label(v: &mut serde_json::Value, default: ClaimClass) {
        if v.is_object() {
            v["number_classes"] = number_classes(v, default);
        }
    }
    if let Some(rows) = value.as_array_mut() {
        for row in rows {
            label(row, default);
        }
    } else {
        label(&mut value, default);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensor_coordinates_do_not_relabel_tree_heights() {
        let v = serde_json::json!({"receiver":{"height_above_ground_m":1.6},"profile":{"readings":[{"height_m":0.4}]},"exposure":{"readings":[{"height_m":0.0}]},"plants":[{"height_m":2.5}]});
        let index = number_classes(&v, ClaimClass::Computed);
        for path in [
            "/receiver/height_above_ground_m",
            "/profile/readings/*/height_m",
            "/exposure/readings/*/height_m",
        ] {
            assert_eq!(index[path], "stated");
        }
        assert_eq!(index["/plants/*/height_m"], "calibrated");
    }
    #[test]
    fn fields_inherit_outcomes_and_arrays_have_one_path() {
        let v = serde_json::json!({"years":[{"survival":0.5,"live_carbon_mg_c_ha":{"p95":2.}},{"water_m3":1.}],"a/b":4});
        let index = number_classes(&v, ClaimClass::Computed);
        assert_eq!(index["/years/*/live_carbon_mg_c_ha/p95"], "calibrated");
        assert_eq!(index["/years/*/survival"], "stated");
        assert_eq!(index["/years/*/water_m3"], "computed");
        assert_eq!(index["/a~1b"], "computed");
    }
}
