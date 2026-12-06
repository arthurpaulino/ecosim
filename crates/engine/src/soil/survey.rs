//! Explicit assignment of volumetric probe readings to native cell/layer means at origin.
use super::*;
use crate::Grid;
pub(super) type Assignments = BTreeMap<(u32, u32, u32), (usize, usize)>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoilSurvey {
    pub source: String,
    pub observation_period: String,
    pub support_note: String,
    pub projection_sha256: String,
    pub base_scenario_sha256: String,
    pub readings: Vec<SoilReading>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoilReading {
    pub column: u32,
    pub row: u32,
    pub layer: u32,
    pub sensor_depth_m: f64,
    pub theta_m3_m3: f64,
}

pub(super) fn initialize(
    surveys: &[SoilSurvey],
    grid: &Grid,
    bottoms: &[f64],
    water: &mut [f64],
    capacity: &[f64],
) -> Result<Assignments> {
    let cells = grid.cells()?;
    let area = grid.width_m.0.powi(2);
    let mut used = Assignments::new();
    for (group, survey) in surveys.iter().enumerate() {
        let hash = |v: &str| v.len() == 64 && v.bytes().all(|v| v.is_ascii_hexdigit());
        if survey.readings.is_empty()
            || survey.source.trim().is_empty()
            || survey.support_note.trim().is_empty()
            || survey.observation_period.trim().is_empty()
            || !hash(&survey.projection_sha256)
            || !hash(&survey.base_scenario_sha256)
        {
            return Err(Error::Invalid("incomplete opening soil survey"));
        }
        for (row, r) in survey.readings.iter().enumerate() {
            let layer = r.layer as usize;
            let bottom = *bottoms.get(layer).ok_or(Error::Invalid(
                "soil survey needs a modeled layer with known thickness",
            ))?;
            let top = if layer == 0 { 0. } else { bottoms[layer - 1] };
            if r.column >= grid.columns
                || r.row >= grid.rows
                || !(top..=bottom).contains(&r.sensor_depth_m)
                || !(0.0..=1.0).contains(&r.theta_m3_m3)
            {
                return Err(Error::Invalid(
                    "soil reading outside assigned cell, layer or moisture range",
                ));
            }
            let i = layer * cells + (r.row * grid.columns + r.column) as usize;
            if used
                .insert((r.column, r.row, r.layer), (group, row))
                .is_some()
            {
                return Err(Error::Invalid("duplicate opening soil assignment"));
            }
            let volume = r.theta_m3_m3 * (bottom - top) * area;
            if !volume.is_finite()
                || (r.theta_m3_m3 > 0. && volume == 0.)
                || volume - capacity[i] > capacity[i] * 8. * f64::EPSILON
            {
                return Err(Error::Invalid(
                    "surveyed water exceeds modeled layer capacity",
                ));
            }
            water[i] = volume.min(capacity[i]);
        }
    }
    Ok(used)
}
