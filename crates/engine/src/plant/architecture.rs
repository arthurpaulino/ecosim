//! Bounded library of stem-relative woody skeletons for individual trees (`woody-specimen-architecture`).
//!
//! Connected parent-indexed endpoint graphs follow Munich TreeML Table 3 conventions
//! (`doi:10.1038/s41597-023-02873-x`).
//!
//! **Limits:** Endpoint geometry only; does not attribute cylinder volume, diameter, or separate
//! carbon/water stocks to branch segments.
use super::*;

pub const MODEL: &str = "woody-specimen-architecture";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Library {
    model: String,
    seed: u64,
    profiles: BTreeMap<u32, Profile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    taxon: String,
    source: String,
    support: String,
    shoot_response: Option<shoot::Response>,
    radial_response: Option<radial_stem::Response>,
    exemplars: Vec<Exemplar>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exemplar {
    label: String,
    nodes: Vec<Node>,
}

/// The first node is the stem base. Subsequent nodes attach to an earlier node.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub parent: Option<usize>,
    pub east_north_up_m: [f64; 3],
}

impl Library {
    pub(super) fn validate(&self, scenario: &Scenario) -> Result<()> {
        if self.model != MODEL || self.profiles.is_empty() || self.profiles.len() > 1024 {
            return Err(Error::Invalid("woody architecture model or profile count"));
        }
        let mut total = 0;
        for profile in self.profiles.values() {
            if let Some(response) = &profile.shoot_response {
                response.validate(scenario)?;
            }
            if [&profile.taxon, &profile.source, &profile.support]
                .iter()
                .any(|s| s.trim().is_empty())
                || profile.exemplars.is_empty()
                || profile.exemplars.len() > 1024
            {
                return Err(Error::Invalid(
                    "woody profile taxon, source, support or exemplars",
                ));
            }
            if let Some(r) = &profile.radial_response {
                r.validate()?;
                if profile.exemplars.iter().any(|e| e.nodes.len() != 2) {
                    return Err(Error::Invalid(
                        "radial stem needs a straight two-node opening axis",
                    ));
                }
            }
            for exemplar in &profile.exemplars {
                total += exemplar.nodes.len();
                if total > 262144 || exemplar.label.trim().is_empty() || exemplar.nodes.len() < 2 {
                    return Err(Error::Invalid("woody exemplar label or geometry size"));
                }
                for (i, node) in exemplar.nodes.iter().enumerate() {
                    let coords = node.east_north_up_m;
                    if !coords.iter().all(|c| c.is_finite())
                        || coords[2] < 0.
                        || (i == 0 && (node.parent.is_some() || coords != [0.; 3]))
                        || (i > 0
                            && !node.parent.is_some_and(|j| {
                                j < i && coords != exemplar.nodes[j].east_north_up_m
                            }))
                    {
                        return Err(Error::Invalid(
                            "woody node coordinates or parent connection",
                        ));
                    }
                }
                if exemplar.height() == 0. {
                    return Err(Error::Invalid("woody exemplar needs positive height"));
                }
            }
        }
        Ok(())
    }
}

impl Library {
    fn specimen(&self, profile_id: u32, id: PlantId) -> (&Profile, &Exemplar, u64) {
        let profile = &self.profiles[&profile_id];
        let seed = crate::random_word(self.seed, MODEL, CellId(0), Tick(0), u64::from(id.0));
        let shape = &profile.exemplars[(seed % profile.exemplars.len() as u64) as usize];
        (profile, shape, seed)
    }

    pub(super) fn leader(&self, p: &Planting) -> Option<shoot::Leader> {
        let (profile, shape, _) = self.specimen(p.woody_profile?, p.id);
        profile.shoot_response.as_ref()?;
        let reference_height = shape.height();
        let index = shape
            .nodes
            .iter()
            .position(|n| n.east_north_up_m[2] == reference_height)?;
        Some(shoot::Leader::new(
            index,
            shape.nodes[index]
                .east_north_up_m
                .map(|v| (v / reference_height) * p.height_m),
        ))
    }

    pub(super) fn radial_response(&self, id: Option<u32>) -> Option<&radial_stem::Response> {
        self.profiles.get(&id?)?.radial_response.as_ref()
    }
    pub(super) fn has_radial(&self) -> bool {
        self.profiles.values().any(|p| p.radial_response.is_some())
    }
    pub(super) fn radial_axis(&self, p: &Planting) -> Result<Option<RadialAxis>> {
        let Some(response) = self.radial_response(p.woody_profile) else {
            return Ok(None);
        };
        let (_, exemplar, _) = self.specimen(p.woody_profile.expect("known profile"), p.id);
        let tip = exemplar.nodes[1].east_north_up_m;
        RadialAxis::new(tip.map(|v| v / tip[2] * p.height_m), response).map(Some)
    }

    pub(super) fn response(&self, id: Option<u32>) -> Option<&shoot::Response> {
        self.profiles.get(&id?)?.shoot_response.as_ref()
    }
    pub(super) fn has_response(&self) -> bool {
        self.profiles.values().any(|p| p.shoot_response.is_some())
    }
}
impl Exemplar {
    fn scaled_nodes(&self, height: f64) -> Result<Vec<Node>> {
        let reference = self.height();
        self.nodes
            .iter()
            .map(|node| {
                let coords = node.east_north_up_m.map(|v| v / reference * height);
                if !coords.iter().all(|c| c.is_finite()) {
                    return Err(Error::Invalid("woody structure coordinate overflow"));
                }
                Ok(Node {
                    parent: node.parent,
                    east_north_up_m: coords,
                })
            })
            .collect()
    }

    fn height(&self) -> f64 {
        self.nodes
            .iter()
            .map(|n| n.east_north_up_m[2])
            .fold(0., f64::max)
    }
}

impl Scenario {
    pub(super) fn check_woody_profile(
        &self,
        id: Option<u32>,
        form: Form,
        grouped: bool,
    ) -> Result<()> {
        if let Some(id) = id
            && (form != Form::Tree
                || grouped
                || !self
                    .woody_architecture
                    .as_ref()
                    .is_some_and(|lib| lib.profiles.contains_key(&id)))
        {
            return Err(Error::Invalid(
                "woody profile requires an individual tree and known profile",
            ));
        }
        if self.crown_light.is_some()
            && self
                .woody_architecture
                .as_ref()
                .is_some_and(|lib| lib.response(id).is_some() || lib.radial_response(id).is_some())
        {
            return Err(Error::Invalid(
                "responsive woody stems need point or horizontal-canopy optics",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct WoodyStructure<'a> {
    pub model: &'static str,
    pub at: Tick,
    pub specimen: PlantId,
    pub profile: u32,
    pub taxon: &'a str,
    pub source: &'a str,
    pub support: &'a str,
    pub exemplar: &'a str,
    pub specimen_seed: u64,
    pub stem_east_north_m: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader: Option<&'a shoot::Leader>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shoot_response: Option<&'a shoot::Response>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radial_axis: Option<&'a RadialAxis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radial_response: Option<&'a radial_stem::Response>,
    pub nodes: Vec<Node>,
}

impl Run {
    /// Reconstruct a specimen's woody graph at the current committed boundary.
    /// Coordinates are metres relative to the stem base in site ENU axes.
    pub fn woody_structure(&self, id: PlantId) -> Result<WoodyStructure<'_>> {
        self.world.woody_structure(self.state(), id)
    }
}

impl World {
    pub(super) fn woody_structure<'a>(
        &'a self,
        state: &'a State,
        id: PlantId,
    ) -> Result<WoodyStructure<'a>> {
        let plants = &state.plants;
        let i = plants
            .binary_search_by_key(&id, |p| p.id)
            .map_err(|_| Error::Invalid("tree absent at observation"))?;
        let plant = &plants[i];
        let profile_id = plant
            .woody_profile
            .ok_or(Error::Invalid("tree has no woody profile"))?;
        let lib = self
            .scenario
            .woody_architecture
            .as_ref()
            .ok_or(Error::Invalid("missing woody library"))?;
        let (profile, exemplar, seed) = lib.specimen(profile_id, id);
        let leader = plant.leader.as_deref();
        let radial = plant.radial_axis.as_deref();
        let mut nodes = if let Some(axis) = radial {
            axis.nodes(if leader.is_some() {
                0.
            } else {
                plant.axial_extension()
            })
        } else {
            let height = leader.map_or(plant.height_m, |l| l.initial_tip_enu_m[2]);
            exemplar.scaled_nodes(height)?
        };
        if let Some(l) = leader {
            let mut parent = if radial.is_some() {
                nodes.len() - 1
            } else {
                l.apex_node
            };
            for &material in l.turns_enu_m.iter().chain(std::iter::once(&l.tip_enu_m)) {
                let tip = l.attached_point(material, radial);
                if nodes[parent].east_north_up_m != tip {
                    nodes.push(Node {
                        parent: Some(parent),
                        east_north_up_m: tip,
                    });
                    parent = nodes.len() - 1;
                }
            }
        }
        Ok(WoodyStructure {
            radial_axis: plant.radial_axis.as_deref(),
            radial_response: profile.radial_response.as_ref(),
            shoot_response: profile.shoot_response.as_ref(),
            leader,
            model: MODEL,
            at: state.at,
            specimen: id,
            profile: profile_id,
            taxon: &profile.taxon,
            source: &profile.source,
            support: &profile.support,
            exemplar: &exemplar.label,
            specimen_seed: seed,
            stem_east_north_m: [plant.east_m, plant.north_m],
            nodes,
        })
    }
}
