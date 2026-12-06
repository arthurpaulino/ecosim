//! Finite eye-to-target sightline visibility through site buildings, walls, terrain,
//! and opaque plant crown envelopes.
use super::*;

pub const SIGHTLINE_FORMAT: &str = "target-visibility";

const MAX_AXIS_SAMPLES: u32 = 512;
const MAX_TOTAL_RAYS: u32 = 262_144;

fn default_samples() -> u32 {
    100
}

fn default_true() -> bool {
    true
}

fn default_extinction() -> f64 {
    0.5
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SightlineTarget {
    pub eye_enu_m: [f64; 3],
    pub target_center_enu_m: [f64; 3],
    pub target_right_axis: [f64; 3],
    pub target_up_axis: [f64; 3],
    pub width_m: f64,
    pub height_m: f64,
    #[serde(default = "default_samples")]
    pub samples_u: u32,
    #[serde(default = "default_samples")]
    pub samples_v: u32,
    #[serde(default = "default_true")]
    pub include_plants: bool,
    #[serde(default)]
    pub omit_plants: Vec<PlantId>,
    #[serde(default = "default_extinction")]
    pub extinction: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlantOcclusion {
    pub plant_id: PlantId,
    pub form: Form,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    pub geometry_basis: &'static str,
    pub blocked_rays: u32,
    pub blocked_fraction: f64,
    pub exclusive_rays: u32,
    pub exclusive_fraction: f64,
    pub leaf_area_density_m2_m3: f64,
    pub mean_chord_m: f64,
    pub mean_crown_transmittance: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct TargetVisibility {
    pub format: &'static str,
    pub at_utc_s: Tick,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub state_sha256: String,
    pub report_code_sha256: String,
    pub input: SightlineTarget,
    pub total_rays: u32,
    pub visible_rays: u32,
    pub solid_blocked_rays: u32,
    pub plant_blocked_rays: u32,
    pub visible_fraction: f64,
    pub solid_blocked_fraction: f64,
    pub plant_blocked_fraction: f64,
    pub porous_visible_fraction: f64,
    pub porous_plant_attenuation_fraction: f64,
    pub plant_contributions: Vec<PlantOcclusion>,
    pub provenance_note: &'static str,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f64; 3]) -> Option<[f64; 3]> {
    if !v.iter().all(|x| x.is_finite()) {
        return None;
    }
    let len = dot(v, v).sqrt();
    if !positive(len) {
        return None;
    }
    Some([v[0] / len, v[1] / len, v[2] / len])
}

struct Ellipsoid {
    center: [f64; 3],
    semi: [f64; 3],
}

impl Ellipsoid {
    fn volume_m3(&self) -> f64 {
        (4.0 / 3.0) * std::f64::consts::PI * self.semi[0] * self.semi[1] * self.semi[2]
    }

    /// Returns `(hit, chord_length_m)` for a unit-direction segment `[0, max_t)`.
    fn intersect_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> (bool, f64) {
        let limit = max_t - 1e-9;
        if limit <= 1e-9 {
            return (false, 0.0);
        }
        let o = [
            (origin[0] - self.center[0]) / self.semi[0],
            (origin[1] - self.center[1]) / self.semi[1],
            (origin[2] - self.center[2]) / self.semi[2],
        ];
        let d = [
            dir[0] / self.semi[0],
            dir[1] / self.semi[1],
            dir[2] / self.semi[2],
        ];
        let a = dot(d, d);
        let b = dot(o, d);
        let c = dot(o, o) - 1.0;
        let disc = b * b - a * c;
        if disc < 0.0 {
            return (false, 0.0);
        }
        let s = disc.sqrt();
        let t0 = (-b - s) / a;
        let t1 = (-b + s) / a;
        let hit = t1 > 1e-9 && t0 < limit;
        if !hit {
            return (false, 0.0);
        }
        let chord = (t1.min(limit) - t0.max(0.0)).max(0.0);
        (true, chord)
    }
}

/// Vertical tapered trunk frustum matching `frontend/godot/surveyed_specimen.gd`.
struct Frustum {
    east: f64,
    north: f64,
    z_base: f64,
    z_top: f64,
    r_bottom: f64,
    r_top: f64,
}

impl Frustum {
    fn blocks_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        let mut enter = 0_f64;
        let mut exit = max_t - 1e-9;
        if exit <= 1e-9 {
            return false;
        }
        if dir[2] == 0.0 {
            if !(self.z_base..=self.z_top).contains(&origin[2]) {
                return false;
            }
        } else {
            let a = (self.z_base - origin[2]) / dir[2];
            let b = (self.z_top - origin[2]) / dir[2];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if exit < enter || exit <= 1e-9 {
                return false;
            }
        }
        let h = self.z_top - self.z_base;
        if !positive(h) {
            return false;
        }
        let ox = origin[0] - self.east;
        let oy = origin[1] - self.north;
        let slope_r = (self.r_top - self.r_bottom) / h;
        let r0 = self.r_bottom + slope_r * (origin[2] - self.z_base);
        let dr = slope_r * dir[2];
        let a = dir[0] * dir[0] + dir[1] * dir[1] - dr * dr;
        let b = ox * dir[0] + oy * dir[1] - r0 * dr;
        let c = ox * ox + oy * oy - r0 * r0;
        let eval = |t: f64| a * t * t + 2.0 * b * t + c;
        if eval(enter) <= 0.0 || eval(exit) <= 0.0 {
            return true;
        }
        if a > 0.0 {
            let t_min = -b / a;
            if t_min > enter && t_min < exit && eval(t_min) <= 0.0 {
                return true;
            }
        }
        false
    }
}

struct PlantOccluder {
    plant_id: PlantId,
    form: Form,
    taxon: Option<String>,
    geometry_basis: &'static str,
    crown: Option<Ellipsoid>,
    trunk: Option<Frustum>,
    leaf_area_density_m2_m3: f64,
    blocked_rays: u32,
    exclusive_rays: u32,
    crown_hits: u32,
    chord_sum_m: f64,
    transmittance_sum: f64,
}

impl PlantOccluder {
    fn from_plant(plant: &Plant) -> Option<Self> {
        let ground = plant.ground_up_m.unwrap_or(0.0);
        if let Some(survey) = &plant.crown_survey {
            let bottom = survey.clearance_m.min(plant.height_m);
            let center_z = ground + 0.5 * (bottom + plant.height_m);
            let crown_semi = [
                0.5 * (survey.east_m + survey.west_m),
                0.5 * (survey.north_m + survey.south_m),
                0.5 * (plant.height_m - bottom),
            ];
            let has_foliage = plant.leaf_area_m2 > 0.0 && plant.height_m > survey.clearance_m;
            let crown =
                (has_foliage && crown_semi.iter().all(|&r| positive(r))).then_some(Ellipsoid {
                    center: [
                        plant.east_m + 0.5 * (survey.east_m - survey.west_m),
                        plant.north_m + 0.5 * (survey.north_m - survey.south_m),
                        center_z,
                    ],
                    semi: crown_semi,
                });
            let lad = crown
                .as_ref()
                .map_or(0.0, |c| plant.leaf_area_m2 / c.volume_m3());
            let trunk_h = (0.5 * (bottom + plant.height_m)).max(0.001);
            let r_bottom = (0.012 * plant.height_m).max(0.005);
            let trunk = Some(Frustum {
                east: plant.east_m,
                north: plant.north_m,
                z_base: ground,
                z_top: ground + trunk_h,
                r_bottom,
                r_top: 0.8 * r_bottom,
            });
            return Some(Self {
                plant_id: plant.id,
                form: plant.form,
                taxon: Some(survey.taxon.clone()),
                geometry_basis: "crown_survey_ellipsoid",
                crown,
                trunk,
                leaf_area_density_m2_m3: lad,
                blocked_rays: 0,
                exclusive_rays: 0,
                crown_hits: 0,
                chord_sum_m: 0.0,
                transmittance_sum: 0.0,
            });
        }
        let crown_area = plant
            .organs
            .as_ref()
            .map_or(0.0, |o| o.foliated_crown_projection_m2);
        let bottom = (1.0 - canopy::CROWN_DEPTH_FRACTION) * plant.height_m;
        let crown = if plant.leaf_area_m2 > 0.0 && positive(crown_area) && positive(plant.height_m)
        {
            let r_h = (crown_area / std::f64::consts::PI).sqrt();
            let r_z = 0.5 * (plant.height_m - bottom);
            (positive(r_h) && positive(r_z)).then_some(Ellipsoid {
                center: [
                    plant.east_m,
                    plant.north_m,
                    ground + 0.5 * (bottom + plant.height_m),
                ],
                semi: [r_h, r_h, r_z],
            })
        } else {
            None
        };
        let lad = crown
            .as_ref()
            .map_or(0.0, |c| plant.leaf_area_m2 / c.volume_m3());
        let trunk = if matches!(plant.form, Form::Tree | Form::Palm) && positive(plant.height_m) {
            let trunk_h = (0.5 * (bottom + plant.height_m)).max(0.001);
            let r_bottom = (0.012 * plant.height_m).max(0.005);
            Some(Frustum {
                east: plant.east_m,
                north: plant.north_m,
                z_base: ground,
                z_top: ground + trunk_h,
                r_bottom,
                r_top: 0.8 * r_bottom,
            })
        } else {
            None
        };
        (crown.is_some() || trunk.is_some()).then_some(Self {
            plant_id: plant.id,
            form: plant.form,
            taxon: None,
            geometry_basis: "allometric_crown_envelope",
            crown,
            trunk,
            leaf_area_density_m2_m3: lad,
            blocked_rays: 0,
            exclusive_rays: 0,
            crown_hits: 0,
            chord_sum_m: 0.0,
            transmittance_sum: 0.0,
        })
    }

    fn evaluate_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> (bool, bool, f64) {
        let trunk_hit = self
            .trunk
            .as_ref()
            .is_some_and(|t| t.blocks_segment(origin, dir, max_t));
        let (crown_hit, chord) = self
            .crown
            .as_ref()
            .map_or((false, 0.0), |c| c.intersect_segment(origin, dir, max_t));
        (crown_hit || trunk_hit, trunk_hit, chord)
    }
}

impl Run {
    /// Evaluate finite eye-to-target sightline visibility at the current committed state.
    pub fn target_visibility(
        &self,
        query: &SightlineTarget,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<TargetVisibility> {
        if !query.eye_enu_m.iter().all(|v| v.is_finite())
            || !query.target_center_enu_m.iter().all(|v| v.is_finite())
            || !positive(query.width_m)
            || !positive(query.height_m)
            || !(1..=MAX_AXIS_SAMPLES).contains(&query.samples_u)
            || !(1..=MAX_AXIS_SAMPLES).contains(&query.samples_v)
            || !query.extinction.is_finite()
            || query.extinction <= 0.0
            || query.extinction > 2.0
        {
            return Err(Error::Invalid("sightline target dimensions or sampling"));
        }
        let total_rays = query
            .samples_u
            .checked_mul(query.samples_v)
            .filter(|n| (1..=MAX_TOTAL_RAYS).contains(n))
            .ok_or(Error::Invalid("sightline ray budget exceeded"))?;
        let right = normalize(query.target_right_axis)
            .ok_or(Error::Invalid("sightline right axis must be non-zero"))?;
        let up = normalize(query.target_up_axis)
            .ok_or(Error::Invalid("sightline up axis must be non-zero"))?;
        if dot(right, up).abs() > 1e-6 {
            return Err(Error::Invalid(
                "sightline target right and up axes must be orthogonal",
            ));
        }

        let state = self.state();
        let garden = self.garden();
        let omit: std::collections::BTreeSet<PlantId> = query.omit_plants.iter().copied().collect();
        let mut occluders: Vec<PlantOccluder> = if query.include_plants {
            state
                .plants
                .iter()
                .filter(|p| !omit.contains(&p.id))
                .filter_map(PlantOccluder::from_plant)
                .collect()
        } else {
            Vec::new()
        };

        let mut visible_rays = 0u32;
        let mut solid_blocked_rays = 0u32;
        let mut plant_blocked_rays = 0u32;
        let mut porous_visible_sum = 0.0_f64;
        let mut ray_index = 0u32;
        for v in 0..query.samples_v {
            let v_off = ((f64::from(v) + 0.5) / f64::from(query.samples_v) - 0.5) * query.height_m;
            for u in 0..query.samples_u {
                if ray_index.is_multiple_of(256) && cancelled() {
                    return Err(Error::Cancelled);
                }
                ray_index += 1;
                let u_off =
                    ((f64::from(u) + 0.5) / f64::from(query.samples_u) - 0.5) * query.width_m;
                let pt = [
                    query.target_center_enu_m[0] + right[0] * u_off + up[0] * v_off,
                    query.target_center_enu_m[1] + right[1] * u_off + up[1] * v_off,
                    query.target_center_enu_m[2] + right[2] * u_off + up[2] * v_off,
                ];
                let diff = [
                    pt[0] - query.eye_enu_m[0],
                    pt[1] - query.eye_enu_m[1],
                    pt[2] - query.eye_enu_m[2],
                ];
                let dist = dot(diff, diff).sqrt();
                if !positive(dist) || dist <= 1e-6 {
                    return Err(Error::Invalid("eye coincides with target surface"));
                }
                let dir = [diff[0] / dist, diff[1] / dist, diff[2] / dist];
                if garden.solid_blocks_segment(query.eye_enu_m, dir, dist) {
                    solid_blocked_rays += 1;
                    continue;
                }
                let mut hit_count = 0usize;
                let mut last_hit = 0usize;
                let mut trunk_blocked = false;
                let mut optical_depth = 0.0_f64;
                for (idx, occ) in occluders.iter_mut().enumerate() {
                    let (hit, trunk_hit, chord) = occ.evaluate_segment(query.eye_enu_m, dir, dist);
                    if hit {
                        occ.blocked_rays += 1;
                        hit_count += 1;
                        last_hit = idx;
                    }
                    if trunk_hit {
                        trunk_blocked = true;
                    }
                    if chord > 0.0 {
                        let tau = query.extinction * occ.leaf_area_density_m2_m3 * chord;
                        optical_depth += tau;
                        occ.crown_hits += 1;
                        occ.chord_sum_m += chord;
                        occ.transmittance_sum += (-tau).exp();
                    }
                }
                if hit_count == 0 {
                    visible_rays += 1;
                    porous_visible_sum += 1.0;
                } else {
                    plant_blocked_rays += 1;
                    if hit_count == 1 {
                        occluders[last_hit].exclusive_rays += 1;
                    }
                    if !trunk_blocked {
                        porous_visible_sum += (-optical_depth).exp();
                    }
                }
            }
        }

        let denom = f64::from(total_rays);
        let solid_blocked_fraction = f64::from(solid_blocked_rays) / denom;
        let porous_visible_fraction = porous_visible_sum / denom;
        let porous_plant_attenuation_fraction =
            ((1.0 - solid_blocked_fraction) - porous_visible_fraction).max(0.0);
        let plant_contributions = occluders
            .into_iter()
            .filter(|o| o.blocked_rays > 0)
            .map(|o| PlantOcclusion {
                plant_id: o.plant_id,
                form: o.form,
                taxon: o.taxon,
                geometry_basis: o.geometry_basis,
                blocked_rays: o.blocked_rays,
                blocked_fraction: f64::from(o.blocked_rays) / denom,
                exclusive_rays: o.exclusive_rays,
                exclusive_fraction: f64::from(o.exclusive_rays) / denom,
                leaf_area_density_m2_m3: o.leaf_area_density_m2_m3,
                mean_chord_m: if o.crown_hits > 0 {
                    o.chord_sum_m / f64::from(o.crown_hits)
                } else {
                    0.0
                },
                mean_crown_transmittance: if o.crown_hits > 0 {
                    o.transmittance_sum / f64::from(o.crown_hits)
                } else {
                    0.0
                },
            })
            .collect();

        Ok(TargetVisibility {
            format: SIGHTLINE_FORMAT,
            at_utc_s: state.at,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            state_sha256: state.hash()?,
            report_code_sha256: checksum(include_bytes!("sightline.rs")),
            input: query.clone(),
            total_rays,
            visible_rays,
            solid_blocked_rays,
            plant_blocked_rays,
            visible_fraction: f64::from(visible_rays) / denom,
            solid_blocked_fraction,
            plant_blocked_fraction: f64::from(plant_blocked_rays) / denom,
            porous_visible_fraction,
            porous_plant_attenuation_fraction,
            plant_contributions,
            provenance_note: "Opaque visible_fraction matches SurveyedSpecimen envelopes as a screening upper bound; porous_visible_fraction adds homogeneous Beer-Lambert volumetric attenuation (exp(-k*LAD*chord)) through ellipsoidal crowns with opaque trunks and does not model branch clumping.",
        })
    }
}
