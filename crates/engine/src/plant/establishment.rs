//! Optional geometry for planting experiments. Geometry is a boundary condition
//! on exposure, never an import of carbon into the organ pools.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Establishment {
    pub sizes: BTreeMap<u32, Schedule>,
    pub roots: Option<RootGrowth>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RootGrowth {
    hole_depth_m: f64,
    metres_per_year: f64,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schedule {
    source: String,
    points: Vec<Size>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Size {
    age_seconds: i64,
    height_m: f64,
    leaf_area_m2: f64,
    crown_area_m2: f64,
}

impl Establishment {
    pub(super) fn validate(&self, s: &Scenario) -> Result<()> {
        let growth = s
            .allometric_growth
            .as_ref()
            .ok_or(Error::Invalid("establishment requires allometric limits"))?;
        if let Some(r) = &self.roots
            && (!positive(r.hole_depth_m)
                || !positive(r.metres_per_year)
                || r.source.trim().is_empty()
                || s.soil_profile.is_none()
                || s.plants.iter().any(|p| p.rooting_depth_m.is_none()))
        {
            return Err(Error::Invalid(
                "root growth needs a sourced positive rate, hole and layered rooting depths",
            ));
        }
        for (&id, series) in &self.sizes {
            let rule = growth.rule_for(Form::Tree, Some(id));
            if series.source.trim().is_empty()
                || series.points.first().is_none_or(|p| p.age_seconds != 0)
                || !s.plants.iter().any(|p| p.leaf_profile == Some(id))
                || series
                    .points
                    .windows(2)
                    .any(|p| p[0].age_seconds >= p[1].age_seconds)
                || series.points.iter().any(|p| {
                    !positive(p.height_m)
                        || p.height_m > rule.max_height_m
                        || !positive(p.leaf_area_m2)
                        || p.leaf_area_m2 > rule.max_leaf_area_m2
                        || !positive(p.crown_area_m2)
                })
            {
                return Err(Error::Invalid(
                    "stated sizes need a planted profile, source, ordered ages from zero and positive dimensions within ceilings",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn apply(
        &self,
        plant: &mut Plant,
        at: Tick,
        grid: &crate::Grid,
        bottoms: &[f64],
    ) -> Result<()> {
        let age = at.0 - plant.planted_at.0;
        if let Some(r) = &self.roots {
            let limit = plant
                .root_limit_m
                .ok_or(Error::Invalid("missing root limit"))?;
            let depth = (r.hole_depth_m + r.metres_per_year * age as f64 / 31_557_600.).min(limit);
            if plant.rooting_depth_m != Some(depth) {
                plant.root_access = soil::resolve_rooting_depth(
                    depth,
                    [Metres(plant.east_m), Metres(plant.north_m)],
                    grid,
                    bottoms,
                )?;
                plant.rooting_depth_m = Some(depth);
            }
        }
        if let Some(series) = plant.leaf_profile.and_then(|id| self.sizes.get(&id)) {
            if plant.form != Form::Tree || plant.crown_survey.is_some() || plant.cohort.is_some() {
                return Err(Error::Invalid(
                    "stated sizes require individual trees without surveyed crowns",
                ));
            }
            let i = series.points.partition_point(|p| p.age_seconds <= age);
            let a = &series.points[i - 1];
            let b = series.points.get(i).unwrap_or(a);
            let t = (age - a.age_seconds) as f64 / (b.age_seconds - a.age_seconds).max(1) as f64;
            let interpolate = |x: f64, y: f64| x + (y - x) * t;
            plant.height_m = interpolate(a.height_m, b.height_m);
            plant.leaf_area_m2 = interpolate(a.leaf_area_m2, b.leaf_area_m2);
            plant
                .organs
                .as_mut()
                .ok_or(Error::Invalid("stated sizes require organ pools"))?
                .foliated_crown_projection_m2 = interpolate(a.crown_area_m2, b.crown_area_m2);
        }
        Ok(())
    }
}
