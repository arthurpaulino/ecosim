mod branches;
mod mcp_bridge;
mod terrain_stream;
use branches::{BASELINE_ID, BranchStore, label_for_plan};
use ecosim::botany::{LeafCurve, curve::Exponential};
use ecosim::living::PlanChange;
use ecosim::{
    Tick,
    garden::LightWeatherFrame,
    living::{Action, DEMO, Run, State, SurfaceNitrogenField},
};
use godot::prelude::*;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

struct EcosimExtension;
// SAFETY: gdext registers these classes and only the main thread touches Godot objects.
#[gdextension]
unsafe impl ExtensionLibrary for EcosimExtension {}

fn planting_record_dict(record: &ecosim::living::PlantingRecord) -> VarDictionary {
    let mut fields = vdict! {"source"=>record.source.as_str(),"tag"=>record.tag.as_str()};
    if let Some(taxon) = &record.taxon {
        fields.set("taxon", taxon.as_str());
    }
    if let Some(height) = record.measured_height_m {
        fields.set("measured_height_m", height);
    }
    fields
}

enum Command {
    Read {
        at: Tick,
        branch: bool,
        branch_id: Option<String>,
        generation: u64,
    },
    ForkBranch {
        source_id: String,
        at: Tick,
        name: String,
        directory: Option<std::path::PathBuf>,
        generation: u64,
    },
    SwitchBranch {
        branch_id: String,
        at: Tick,
        generation: u64,
    },
    SetBranchPaused {
        branch_id: String,
        paused: bool,
        at: Tick,
    },
    RenameBranch {
        branch_id: String,
        name: String,
        at: Tick,
    },
    DeleteBranch {
        branch_id: String,
        delete_subtree: bool,
        at: Tick,
        generation: u64,
    },
    AdvanceParallel {
        target_at: Tick,
        step_chunk_seconds: i64,
        generation: u64,
    },
    AlignBranchKpis {
        at: Tick,
        generation: u64,
    },
    EditorPlan {
        at: Tick,
        branch: bool,
        json: String,
        directory: std::path::PathBuf,
        generation: u64,
    },
    PlantSpecies {
        at: Tick,
        branch: bool,
        species_id: String,
        east_m: f64,
        north_m: f64,
        height_m: f64,
        root_zone: Option<u32>,
        directory: std::path::PathBuf,
        generation: u64,
    },
    Save {
        at: Tick,
        branch: bool,
        path: String,
    },
    ExportArchive {
        at: Tick,
        branch: bool,
        path: String,
    },
    Load {
        path: String,
        reference_path: Option<String>,
        cursor: Option<Tick>,
        generation: u64,
    },
    TargetVisibility {
        at: Tick,
        branch: bool,
        target: Box<ecosim::living::SightlineTarget>,
        generation: u64,
    },
    BranchComparison {
        at: Tick,
        generation: u64,
    },
    SiteProbe {
        at: Tick,
        branch: bool,
        east_m: f64,
        north_m: f64,
        height_m: f64,
        generation: u64,
    },
    ClimateSummary {
        generation: u64,
    },
    IntervalBalance {
        start: Tick,
        end: Tick,
        branch: bool,
        generation: u64,
    },
    PlantWaterUse {
        plant_id: u32,
        start: Tick,
        end: Tick,
        branch: bool,
        generation: u64,
    },
}
struct Frame {
    branch_id: String,
    branch_name: String,
    branch_color_idx: usize,
    branches_json: String,
    manifest: String,
    reference_manifest: String,
    next_sequence: Option<u32>,
    below_crowns: Vec<f64>,
    surface_nitrogen: Option<SurfaceNitrogenField>,
    active_topsoil_c_m2: Vec<f64>,
    active_topsoil_n_m2: Vec<f64>,
    effective_capacity_m: Vec<f64>,
    at: Tick,
    tip: Tick,
    cycled_climatology: bool,
    branch: bool,
    environment: LightWeatherFrame,
    sunrise_cycle_fraction: Option<f64>,
    state: Arc<State>,
    events: Arc<[ecosim::living::Event]>,
    soil: ecosim::living::SoilWaterSnapshot,
    stand: ecosim::living::StandSnapshot,
    seasonal: Option<ecosim::living::SeasonalAppearanceReport>,
    hash: String,
}

pub(crate) fn describe_event(e: &ecosim::living::Event) -> (&'static str, String) {
    use ecosim::living::Form;
    match &e.action {
        Action::PlaceBuilding { .. } => ("Build", "Place building".into()),
        Action::Irrigate { cell, volume_m3 } => (
            "Water",
            format!("Water {:.1} L at cell #{}", volume_m3 * 1000.0, cell.0),
        ),
        Action::IrrigateArea { area, volume_m3 } => (
            "Water",
            format!("Water {:.1} L in zone #{}", volume_m3 * 1000.0, area),
        ),
        Action::IrrigateFootprint {
            cell, volume_m3, ..
        } => (
            "Water",
            format!("Water {:.1} L at cell #{}", volume_m3 * 1000.0, cell.0),
        ),
        Action::Nitrogen { .. } => ("Fertilize", "Apply mineral nitrogen".into()),
        Action::Prune { plant, fraction } => (
            "Prune",
            format!("Prune {:.0}% of #{}", fraction * 100.0, plant.0),
        ),
        Action::PruneCrown {
            plant, clearance_m, ..
        } => (
            "Crown Shape",
            match clearance_m {
                Some(c) => format!("Shape crown #{} (clearance {:.1} m)", plant.0, c),
                None => format!("Shape crown #{}", plant.0),
            },
        ),
        Action::Transplant { specimen, record } => (
            "Plant",
            match record.as_ref().and_then(|r| r.taxon.as_deref()) {
                Some(t) => format!("Plant {} (#{})", t, specimen.id.0),
                None => format!("Plant {:?} (#{})", specimen.form, specimen.id.0),
            },
        ),
        Action::Sow {
            count, taxon, form, ..
        } => {
            let label = taxon.as_deref().unwrap_or(match form {
                Form::Tree => "tree",
                Form::Shrub => "shrub",
                Form::Palm => "palm",
                Form::Sunflower => "sunflower",
                Form::Sensitive => "sensitive",
                Form::Bean => "bean",
                Form::Grass => "grass",
            });
            ("Sow", format!("Sow {} {} seeds", count, label))
        }
        Action::ThinStems { plant, stems, .. } => (
            "Thin / Remove",
            format!(
                "Remove {} stem{} from #{}",
                stems,
                if *stems == 1 { "" } else { "s" },
                plant.0
            ),
        ),
        Action::Remove { plant } => ("Remove", format!("Remove plant #{}", plant.0)),
        Action::Incorporate { plant } => (
            "Incorporate",
            format!("Incorporate #{} as residue", plant.0),
        ),
        Action::ShedLeaves { plant, fraction } => (
            "Shed Leaves",
            format!("Shed {:.0}% leaves of #{}", fraction * 100.0, plant.0),
        ),
        Action::FlushLeaves {
            plant,
            max_reserve_mol_c,
        } => (
            "Flush Leaves",
            format!("Flush leaves #{} ({:.1} mol C)", plant.0, max_reserve_mol_c),
        ),
        Action::Disperse { .. } => ("Disperse", "Seed dispersal pulse".into()),
        Action::Establish { seedling, .. } => (
            "Establish",
            format!("Establish seedling #{}", seedling.id.0),
        ),
        Action::CollectSeeds { lot, count } => (
            "Collect Seeds",
            format!("Collect {} seeds from lot #{}", count, lot),
        ),
        Action::MowGround {
            cells,
            target_height_m,
            remove_clippings,
        } => (
            "Mow / Weed",
            format!(
                "Mow {} cell{} to {:.0} cm ({})",
                cells.len(),
                if cells.len() == 1 { "" } else { "s" },
                target_height_m * 100.0,
                if *remove_clippings {
                    "remove clippings"
                } else {
                    "mulch-mow"
                }
            ),
        ),
        Action::ApplyMulch {
            cells,
            mol_c_per_m2,
        } => (
            "Apply Mulch",
            format!(
                "Mulch {} cell{} ({:.0} mol C/m²)",
                cells.len(),
                if cells.len() == 1 { "" } else { "s" },
                mol_c_per_m2
            ),
        ),
        Action::AmendSoil {
            cells,
            organic_mol_c_per_m2,
            ..
        } => (
            "Amend Soil",
            format!(
                "Amend {} cell{} (+{:.0} mol C/m²)",
                cells.len(),
                if cells.len() == 1 { "" } else { "s" },
                organic_mol_c_per_m2
            ),
        ),
        Action::LandscapeManage {
            cells,
            intervention,
        } => {
            use ecosim::living::LandscapeIntervention;
            match intervention {
                LandscapeIntervention::SelectiveThin {
                    removal_fraction, ..
                } => (
                    "Selective Thin",
                    format!(
                        "Thin {:.0}% stems across {} cell{}",
                        removal_fraction * 100.0,
                        cells.len(),
                        if cells.len() == 1 { "" } else { "s" }
                    ),
                ),
                LandscapeIntervention::EnrichPlant {
                    species,
                    stems_per_cell,
                    age_years,
                } => (
                    "Enrich Plant",
                    format!(
                        "Plant sp #{} ({} st/cell, {} yr) on {} cell{}",
                        species,
                        stems_per_cell,
                        age_years,
                        cells.len(),
                        if cells.len() == 1 { "" } else { "s" }
                    ),
                ),
                LandscapeIntervention::CutFirebreak => (
                    "Cut Firebreak",
                    format!(
                        "Clear firebreak across {} cell{}",
                        cells.len(),
                        if cells.len() == 1 { "" } else { "s" }
                    ),
                ),
                LandscapeIntervention::PrescribedBurn { severity } => (
                    "Prescribed Burn",
                    format!(
                        "Prescribed burn (severity {}) across {} cell{}",
                        severity,
                        cells.len(),
                        if cells.len() == 1 { "" } else { "s" }
                    ),
                ),
            }
        }
    }
}

#[derive(GodotClass)]
#[class(base=RefCounted, no_init)]
struct StandSnapshot {
    sample: ecosim::living::StandSnapshot,
}

#[godot_api]
impl StandSnapshot {
    #[func]
    fn woody_geometry(&self, id: i64) -> VarDictionary {
        let Ok(id) = u32::try_from(id) else {
            return VarDictionary::new();
        };
        let Ok(graph) = self.sample.woody_structure(ecosim::uptake::PlantId(id)) else {
            return VarDictionary::new();
        };
        let points: PackedVector3Array = graph
            .nodes
            .iter()
            .map(|n| {
                let [e, n, u] = n.east_north_up_m;
                Vector3::new(e as f32, u as f32, -n as f32)
            })
            .collect();
        let parents: PackedInt32Array = graph
            .nodes
            .iter()
            .map(|n| n.parent.map_or(-1, |i| i as i32))
            .collect();
        vdict! { "points"=>&points, "parents"=>&parents, "exemplar"=>graph.exemplar, "taxon"=>graph.taxon }
    }
}

/// Holds the committed state used to draw this particular frame. A layer is
/// converted to a Godot array only when the viewer requests its field.
#[derive(GodotClass)]
#[class(base=RefCounted, no_init)]
struct SoilWaterSnapshot {
    sample: ecosim::living::SoilWaterSnapshot,
}
#[godot_api]
impl SoilWaterSnapshot {
    #[func]
    fn planting_zones_at(&self, east: f64, north: f64) -> Array<VarDictionary> {
        self.sample
            .planting_zones_at(ecosim::Metres(east), ecosim::Metres(north))
            .map(|(id, depth)| vdict! {"id"=>i64::from(id),"depth_m"=>depth})
            .collect()
    }

    #[func]
    fn water_window_m(
        &self,
        layer: u32,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> PackedFloat64Array {
        self.sample
            .depths_m(layer, [x, y], [width, height])
            .map(Iterator::collect)
            .unwrap_or_default()
    }
}

/// Display phase for a day with sunrise (0) and sunset (0.5).
/// Rotate the snapshot's ENU sun direction back onto the equatorial plane
/// to recover the local hour angle. This also works across UTC midnight.
fn sunrise_cycle_fraction(sun: ecosim::solar::Sun, latitude_deg: f64) -> Option<f64> {
    let day_hours = sun.geometric_daylight_hours;
    if day_hours <= 0. || day_hours >= 24. {
        return None;
    }
    let (sin_lat, cos_lat) = latitude_deg.to_radians().sin_cos();
    let hour_angle = (-sun.east).atan2(sun.up * cos_lat - sun.north * sin_lat);
    let hours_since_noon = hour_angle * (24. / std::f64::consts::TAU);
    let elapsed = (hours_since_noon + day_hours / 2.).rem_euclid(24.);
    Some(if elapsed < day_hours {
        0.5 * elapsed / day_hours
    } else {
        0.5 + 0.5 * (elapsed - day_hours) / (24. - day_hours)
    })
}

fn prism_dict(p: &ecosim::garden::geometry::Prism) -> VarDictionary {
    let points: PackedVector2Array = p
        .footprint_en_m
        .iter()
        .map(|&[east, north]| Vector2::new(east as f32, north as f32))
        .collect();
    vdict! {"footprint"=>&points,"base_up_m"=>p.base_up_m,"top_up_m"=>p.top_up_m}
}

/// Living pools advance on the integration grid. The editor can observe sunlight
/// and the forcing interval at any covered UTC second, including the closing instant.
pub(crate) fn completed_boundary(run: &Run, at: Tick) -> ecosim::Result<Tick> {
    let start = run.garden().start();
    if !run.garden().covers(at) {
        return Err(ecosim::Error::Invalid("observation outside scenario"));
    }
    Ok(Tick(at.0 - (at.0 - start.0) % run.step_seconds()))
}

fn sample_store(
    store: &mut BranchStore,
    target_idx: usize,
    at: Tick,
    cancelled: impl Fn() -> bool,
) -> ecosim::Result<Frame> {
    store.activate_idx(target_idx);
    let reference_manifest = store.baseline().run.manifest_hash()?;
    let (
        branch_id,
        branch_name,
        branch_color_idx,
        managed,
        manifest,
        next_sequence,
        below_crowns,
        surface_nitrogen,
        active_topsoil_c_m2,
        active_topsoil_n_m2,
        effective_capacity_m,
        tip,
        cycled_climatology,
        environment,
        sunrise_cycle_fraction,
        state,
        events,
        soil,
        stand,
        seasonal,
        hash,
    ) = {
        let entry = &mut store.branches[target_idx];
        let run = &mut entry.run;
        let state_at = completed_boundary(run, at)?;
        run.seek_interruptible(state_at, &cancelled)?;
        let environment = run
            .garden()
            .light_weather_at_boundary_interruptible(at, &cancelled)?;
        let state = run.snapshot();
        let sunrise_cycle_fraction =
            sunrise_cycle_fraction(environment.sun, run.garden().site().latitude_deg);
        let soil = run.soil_water_snapshot();
        let stand = run.stand_snapshot();
        let seasonal = run.seasonal_appearance().ok().filter(|rep| {
            rep.plants
                .iter()
                .any(|p| p.calendar_status == "documented_calendar")
        });
        let below_crowns = state
            .crown_light
            .as_ref()
            .map(|s| s.mean_ground_on(run.garden().grid()))
            .transpose()?
            .unwrap_or_default();
        let surface_nitrogen = run.surface_nitrogen_on(run.garden().grid())?;
        let (active_topsoil_c_m2, active_topsoil_n_m2) = run.surface_active_topsoil_m2();
        let effective_capacity_m = run.effective_surface_capacity_m();
        let manifest = run.manifest_hash()?;
        let next_sequence = run.next_sequence().ok();
        let events = run.schedule_snapshot();
        let hash = state.hash()?;
        let tip = run.tip();
        let cycled_climatology = run.garden().is_cycled_at(state.at);
        if cancelled() {
            return Err(ecosim::Error::Cancelled);
        }
        (
            entry.id.clone(),
            entry.name.clone(),
            entry.color_idx,
            target_idx != 0,
            manifest,
            next_sequence,
            below_crowns,
            surface_nitrogen,
            active_topsoil_c_m2,
            active_topsoil_n_m2,
            effective_capacity_m,
            tip,
            cycled_climatology,
            environment,
            sunrise_cycle_fraction,
            state,
            events,
            soil,
            stand,
            seasonal,
            hash,
        )
    };
    let branches_json = store.snapshot_json(at);
    Ok(Frame {
        branch_id,
        branch_name,
        branch_color_idx,
        branches_json,
        reference_manifest,
        next_sequence,
        manifest,
        below_crowns,
        surface_nitrogen,
        active_topsoil_c_m2,
        active_topsoil_n_m2,
        effective_capacity_m,
        at,
        tip,
        cycled_climatology,
        branch: managed,
        environment,
        sunrise_cycle_fraction,
        soil,
        stand,
        seasonal,
        state,
        events,
        hash,
    })
}

/// Fields drop in declaration order. Close both channels before joining.
struct JoinWorker(Option<std::thread::JoinHandle<()>>);
impl Drop for JoinWorker {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = h.join();
        }
    }
}

enum Observation {
    TargetVisibility(String),
    Analysis { kind: &'static str, json: String },
    Branches(String),
    Frame(Box<Frame>),
}
type Reply = ecosim::Result<Observation>;
#[derive(GodotClass)]
#[class(base=RefCounted)]
struct GardenBridge {
    base: Base<RefCounted>,
    session: Session,
}
struct LandscapeMeta {
    species_taxa: Vec<String>,
    soil_names: Vec<String>,
    soil_capacities_m: Vec<f64>,
    cell_elevations_m: Vec<f64>,
}
struct Session {
    generation: Arc<AtomicU64>,
    requests: SyncSender<Command>,
    frames: Receiver<Reply>,
    layout: VarDictionary,
    area: f64,
    landscape_meta: Option<LandscapeMeta>,
    last_landscape: RefCell<Option<Arc<ecosim::living::CohortLandscapeState>>>,
    _worker: JoinWorker,
}
#[godot_api]
impl IRefCounted for GardenBridge {
    fn init(base: Base<RefCounted>) -> Self {
        let run = Run::from_json(DEMO).unwrap_or_else(|_| {
            Run::from_json_with_budget(DEMO, Default::default(), || false)
                .expect("release-tested bundled fixture")
        });
        Self {
            base,
            session: Session::new(run),
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}
impl Session {
    fn new(run: Run) -> Self {
        let garden = run.garden_at(run.garden().start());
        let grid = garden.grid();
        let area = grid.width_m.0.powi(2);
        let bottoms: PackedFloat64Array = run.layer_bottoms_m().iter().copied().collect();
        let wall: PackedVector2Array = garden
            .wall()
            .into_iter()
            .flat_map(|w| w.endpoints())
            .map(|p| Vector2::new(p[0].0 as f32, p[1].0 as f32))
            .collect();
        let mut buildings = Array::<VarDictionary>::new();
        let mut terrain = VarDictionary::new();
        if let Some(geo) = garden.geometry() {
            for b in &geo.buildings {
                let enu = |p: [f64; 3]| Vector3::new(p[0] as f32, p[2] as f32, -p[1] as f32);
                use ecosim::garden::geometry::BuildingVolume;
                let shape = match b {
                    BuildingVolume::Box(b) => vdict! {"a"=>enu(b.min_enu_m),"b"=>enu(b.max_enu_m)},
                    BuildingVolume::Prism(p) => prism_dict(p),
                };
                buildings.push(&shape);
            }
            if let Some(t) = &geo.terrain {
                let elevations: PackedFloat64Array = t.vertex_up_m.iter().copied().collect();
                let start_up = t
                    .elevation(
                        f64::from(grid.columns) * grid.width_m.0 * 0.5,
                        f64::from(grid.rows) * grid.width_m.0 * 0.05,
                    )
                    .unwrap_or(0.);
                terrain = vdict! {"flight_start_up_m"=>start_up,"columns"=>i64::from(t.grid.columns),"rows"=>i64::from(t.grid.rows),
                "width_m"=>t.grid.width_m.0,"up_m"=>&elevations};
            }
        }
        let mut profiles = VarDictionary::new();
        let parameters = |curve: LeafCurve| -> PackedFloat64Array {
            match curve {
                LeafCurve::Exponential(Exponential::Saturating {
                    quantum_yield_mol_co2_per_mol_photons,
                    gross_capacity_umol_co2_m2_s,
                    dark_respiration_umol_co2_m2_s,
                }) => [
                    quantum_yield_mol_co2_per_mol_photons,
                    gross_capacity_umol_co2_m2_s,
                    dark_respiration_umol_co2_m2_s,
                ]
                .into_iter()
                .collect(),
                LeafCurve::Hyperbola(curve) => [
                    curve.quantum_yield_mol_co2_per_mol_photons,
                    curve.gross_capacity_umol_co2_m2_s,
                    curve.curvature,
                    curve.dark_respiration_umol_co2_m2_s,
                ]
                .into_iter()
                .collect(),
            }
        };
        for profile in run.leaf_profiles() {
            let params = parameters(
                profile
                    .response()
                    .expect("validated scenario profile")
                    .into(),
            );
            let estimates: PackedFloat64Array = [
                &profile.quantum_yield_mol_mol,
                &profile.net_at_saturation_umol_m2_s,
                &profile.saturation_ppfd_umol_m2_s,
                &profile.dark_respiration_umol_m2_s,
            ]
            .into_iter()
            .flat_map(|v| [v.mean, v.se])
            .collect();
            profiles.set(i64::from(profile.id), &vdict!{"taxon"=>&GString::from(profile.taxon.as_str()),
                "published_name"=>profile.published_name.as_str(),"taxon_uri"=>profile.taxon_uri.as_str(),
                "source_values"=>&parameters(profile.source_response().expect("validated source response").into()),
                "parent_manifest"=>profile.hypothesis.as_ref().map_or("",|h|h.parent_manifest_sha256.as_str()),
                "effective"=>&params,"estimates"=>&estimates,"n"=>i64::from(profile.sample_size),
                "rationale"=>&GString::from(profile.hypothesis.as_ref().map_or("",|h|h.trial.rationale.as_str())),
                "source"=>&GString::from(profile.source.as_str()),"support"=>&GString::from(profile.study_support.as_str())});
        }
        for profile in run.direct_leaf_profiles() {
            let params = parameters(
                profile
                    .effective_response()
                    .expect("validated direct profile"),
            );
            profiles.set(i64::from(profile.id), &vdict!{"taxon"=>&GString::from(profile.taxon.as_str()),
                "source_values"=>&parameters(profile.response),
                "parent_manifest"=>profile.hypothesis.as_ref().map_or("",|h|h.parent_manifest_sha256.as_str()),
                "source_data_sha256"=>profile.source_data_sha256.as_deref().unwrap_or(""),
                "effective"=>&params,"basis"=>&GString::from(format!("{:?}",profile.basis).as_str()),
                "rationale"=>&GString::from(profile.hypothesis.as_ref().map_or("",|h|h.trial.rationale.as_str())),
                "source"=>&GString::from(profile.source.as_str()),"support"=>&GString::from(profile.study_support.as_str())});
        }
        let mut templates = Array::<VarDictionary>::new();
        for p in run
            .planting_stock_catalog()
            .expect("validated planting templates")
        {
            let optional_id =
                |id: Option<u32>| id.map_or_else(Variant::nil, |v| i64::from(v).to_variant());
            let mut item = vdict! {
                "id"=>i64::from(p.id.0),"origin"=>p.origin,"root_zone"=>&optional_id(p.root_zone),
                "form"=>&GString::from(format!("{:?}", p.form).as_str()),"leaf_profile"=>&optional_id(p.leaf_profile),
                "height_m"=>p.height_m,"structural_mol_c_per_stem"=>p.structural_mol_c_per_stem,
                "reserve_mol_c_per_stem"=>p.reserve_mol_c_per_stem
            };
            let opening = run.planting_templates();
            if let Ok(index) = opening.binary_search_by_key(&p.id, |stem| stem.id) {
                item.set("east_m", opening[index].east_m);
                item.set("north_m", opening[index].north_m);
            }
            for (key, value) in [
                ("label", p.label),
                ("source_taxon", p.source_taxon),
                ("field_tag", p.field_tag),
                ("provenance", p.provenance),
            ] {
                if let Some(value) = value {
                    item.set(key, value);
                }
            }
            if let Some(n) = p.source_class_stems {
                item.set("source_class_stems", i64::from(n));
            }
            templates.push(&item);
        }
        let mut weather_coverage = VarDictionary::new();
        for (channel, coverage) in garden.weather_coverage() {
            let gap: PackedInt64Array = coverage
                .longest_gap_utc
                .into_iter()
                .flatten()
                .map(|t| t.0)
                .collect();
            weather_coverage.set(channel, &vdict!{"available_seconds"=>coverage.available_seconds,
                "missing_seconds"=>coverage.missing_seconds, "missing_spans"=>coverage.missing_spans as i64,
                "longest_gap_utc"=>&gap});
        }
        let forcing_source = garden.forcing_source().map(|src| {
            let names = |vars: &[String]| -> PackedStringArray {
                vars.iter().map(|v| GString::from(v.as_str())).collect()
            };
            let import = src.station_import.as_ref().map(|input| vdict! {
                "latitude_deg"=>input.station_site.latitude_deg, "longitude_deg"=>input.station_site.longitude_deg,
                "station_file_sha256"=>&GString::from(input.station_file_sha256.as_str()),
                "base_scenario_sha256"=>&GString::from(input.base_scenario_sha256.as_str())
            }).unwrap_or_default();
            vdict! {
                "station_import"=>&import, "provider"=>&GString::from(src.provider.as_str()), "station"=>&GString::from(src.station.as_str()),
                "source_url"=>&GString::from(src.source_url.as_str()), "projection_sha256"=>&GString::from(src.projection_sha256.as_str()),
                "interval_support"=>&GString::from(src.interval_support.as_str()),
                "measured_variables"=>&names(&src.measured_variables), "assumed_variables"=>&names(&src.assumed_variables)
            }
        }).unwrap_or_default();
        let mut census = VarDictionary::new();
        let mut opening_areas = Array::<VarDictionary>::new();
        let biomass = run.inventory_biomass();
        for inventory in run.initial_inventories() {
            let mut summary = vdict! {"source"=>&GString::from(inventory.source.as_str()), "period"=>&GString::from(inventory.observation_period.as_str())};
            if let Some(wgs84) = &inventory.wgs84 {
                summary.set(
                    "wgs84",
                    &vdict! {"latitude_deg"=>wgs84.origin.latitude_deg,
                    "longitude_deg"=>wgs84.origin.longitude_deg,
                    "sheet_sha256"=>&GString::from(wgs84.sheet_sha256.as_str())},
                );
            }
            match inventory.basal_area() {
                Ok(area) => {
                    summary.set("tagged_stems", area.tagged_stems as i64);
                    summary.set("stems_with_dbh", area.stems_with_dbh as i64);
                    summary.set(
                        "measured_dbh_subtotal_m2",
                        &area
                            .measured_dbh_subtotal_m2
                            .map_or_else(Variant::nil, |v| v.to_variant()),
                    );
                }
                Err(e) => summary.set("error", &GString::from(e.to_string().as_str())),
            };
            opening_areas.push(&summary);
            for stem in &inventory.stems {
                let mut record = vdict! {
                    "tag"=>&GString::from(stem.tag.as_str()), "taxon"=>&GString::from(stem.taxon.as_str()),
                    "source"=>&GString::from(inventory.source.as_str()), "period"=>&GString::from(inventory.observation_period.as_str()),
                    "stock_id"=>i64::from(stem.stock_id.0), "mapped"=>stem.east_m.is_some(),
                    "height_m"=>&stem.height_m.map_or_else(Variant::nil,|h|h.to_variant()),
                    "dbh_cm"=>&stem.dbh_cm.map_or_else(Variant::nil,|d|d.to_variant())
                };
                if let Some(class) = stem.included_in_class {
                    record.set("included_in_class", i64::from(class.0));
                }
                if let Some(zone) = stem.assigned_root_zone {
                    record.set("assigned_root_zone", i64::from(zone));
                }
                if let Some(height) = stem.dbh_height_m {
                    record.set("dbh_height_m", height);
                }
                if let Some(prior) = &stem.previous_dbh {
                    record.set(
                        "previous_dbh",
                        &vdict! {
                            "cm" => prior.dbh_cm, "at" => prior.at_utc_s.0,
                            "opening_at" => prior.opening_at_utc_s.0,
                            "source" => &GString::from(prior.source.as_str())
                        },
                    );
                }
                if let Some(d) = &stem.stem_diameter {
                    record.set("stem_diameter_cm", d.cm);
                    record.set(
                        "diameter_point",
                        &GString::from(d.measurement_point.as_str()),
                    );
                }
                if let Some(carbon) = &stem.carbon {
                    let p = &carbon.pools;
                    let source = &carbon.provenance;
                    record.set("opening_pools", &vdict! {
                        "leaf"=>p.leaf_mol_c,"wood"=>p.wood_mol_c,"root"=>p.root_mol_c,"reserve"=>p.reserve_mol_c,
                        "tissue_basis"=>source.tissue_basis.label(),"reserve_basis"=>source.reserve_basis.label(),
                        "source"=>&GString::from(source.source.as_str()),"partition_note"=>&GString::from(source.partition_note.as_str()),
                        "projection_sha256"=>&GString::from(carbon.projection_sha256.as_str())
                    });
                }
                if let (Some(config), Some(estimate)) =
                    (run.inventory_allometry(), biomass.get(&stem.plant_id))
                {
                    use ecosim::allometry::BiomassEstimate::*;
                    let label = match estimate {
                        Estimated { aboveground_dry_kg } => {
                            record.set("aboveground_dry_kg", *aboveground_dry_kg);
                            "estimated"
                        }
                        UnsupportedForm => "unsupported growth form",
                        MissingMeasuredDimensions => "missing census height or diameter",
                        MissingWoodDensity => "missing wood density",
                        DiameterOutsideCalibration => "outside calibrated diameter range",
                        InvalidQuantity => "input outside numeric range",
                    };
                    record.set("biomass_status", label);
                    let mut note = format!("{} · {}", config.model, config.application_note);
                    if let Some(density) = config.wood_density.get(&stem.taxon) {
                        note.push_str(&format!(
                            "\nBasic wood density {} kg/m³ · {}\n{}",
                            density.basic_kg_m3, density.source, density.support
                        ));
                    }
                    record.set("biomass_support", &GString::from(note.as_str()));
                }
                census.set(i64::from(stem.plant_id.0), &record);
            }
        }
        let station = garden
            .forcing_source()
            .map(|s| format!("{} · {}", s.provider, s.station));
        let irrigation_areas: PackedInt64Array = run.irrigation_area_ids().map(i64::from).collect();
        let animal_taxa: Array<VarDictionary> = run
            .animal_taxa()
            .map(|(id, taxon)| vdict! {"id"=>i64::from(id),"taxon"=>taxon})
            .collect();
        let mut layout = vdict! {"physical_soil"=>run.physical_soil_axes().is_some(),"animal_taxa"=>&animal_taxa,"irrigation_areas"=>&irrigation_areas,"latitude_deg"=>garden.site().latitude_deg,"longitude_deg"=>garden.site().longitude_deg,"forcing_source"=>&forcing_source,"weather_coverage"=>&weather_coverage,"layer_bottoms_m"=>&bottoms,"source_sha256"=>&GString::from(run.input_hash()),"surface_source"=>&run.surface_water_source().map_or_else(Variant::nil,|s|GString::from(s).to_variant()),"terrain"=>&terrain,"buildings"=>&buildings,"leaf_profiles"=>&profiles,"station"=>&station.map_or_else(Variant::nil, |s| GString::from(s.as_str()).to_variant()),"model"=>run.model(),"columns"=>grid.columns as i64,"rows"=>grid.rows as i64,"cell_m"=>grid.width_m.0,"wall"=>&wall,"wall_height"=>garden.wall().map_or(0.0, |w| w.height_m.0),"start"=>garden.start().0,"end_exclusive"=>garden.end_exclusive().0,"step"=>run.step_seconds(),"light_sample_seconds"=>run.light_sample_seconds(),"templates"=>&templates,"initial_inventory"=>&census,"opening_areas"=>&opening_areas};
        layout.set("unbounded", garden.is_unbounded());
        layout.set("observed_end", garden.observed_end().0);
        layout.set("has_crown_grid", run.has_crown_light_grid());
        layout.set("has_organ_allocation", run.has_organ_allocation());
        layout.set("has_layered_soil", run.layer_bottoms_m().len() > 1);
        layout.set("has_topographic_runoff", run.has_topographic_runoff());
        let surface_capacity_m: PackedFloat64Array = run.surface_capacity_m().into_iter().collect();
        let initial_surface_water_m: PackedFloat64Array =
            run.initial_surface_water_m().into_iter().collect();
        layout.set("surface_capacity_m", &surface_capacity_m);
        layout.set("initial_surface_water_m", &initial_surface_water_m);
        layout.set(
            "soil_texture",
            &GString::from(run.soil_texture().unwrap_or("")),
        );
        let active_mask: PackedByteArray = run
            .active_cell_mask()
            .map(|m| m.into_iter().map(u8::from).collect())
            .unwrap_or_default();
        layout.set("active_cell_mask", &active_mask);
        let landscape_meta = run.cohort_landscape_config().map(|cfg| {
            let mut sp_arr = Array::<VarDictionary>::new();
            let mut species_taxa = Vec::with_capacity(cfg.species.len());
            for (idx, sp) in cfg.species.iter().enumerate() {
                species_taxa.push(sp.taxon.clone());
                sp_arr.push(&vdict! {
                    "index" => idx as i64,
                    "taxon" => &GString::from(sp.taxon.as_str()),
                    "max_age_years" => i64::from(sp.max_age_years),
                    "shade_tolerance" => sp.shade_tolerance,
                    "leaf_m2_per_mol_leaf_c" => sp.leaf_m2_per_mol_leaf_c,
                });
            }
            let mut soil_arr = Array::<VarDictionary>::new();
            let mut soil_names = Vec::with_capacity(cfg.soil_classes.len());
            let mut soil_capacities_m = Vec::with_capacity(cfg.soil_classes.len());
            for (idx, sc) in cfg.soil_classes.iter().enumerate() {
                soil_names.push(sc.name.clone());
                soil_capacities_m.push(sc.capacity_m);
                let mut row = vdict! {
                    "index" => idx as i64,
                    "name" => &GString::from(sc.name.as_str()),
                    "capacity_m" => sc.capacity_m,
                    "initial_water_m" => sc.initial_water_m,
                };
                if let Some(f) = sc.fertility {
                    row.set("fertility", f);
                }
                if let Some(tex) = &sc.texture {
                    row.set("texture", &GString::from(tex.as_str()));
                }
                soil_arr.push(&row);
            }
            layout.set("has_cohort_landscape", true);
            layout.set("landscape_columns", i64::from(cfg.grid.columns));
            layout.set("landscape_rows", i64::from(cfg.grid.rows));
            layout.set("landscape_cell_m", cfg.grid.width_m.0);
            layout.set("landscape_species", &sp_arr);
            layout.set("landscape_soil_classes", &soil_arr);
            layout.set("has_fire", run.has_landscape_fire());
            layout.set("has_wind", run.has_landscape_wind());
            layout.set("has_harvest", run.has_landscape_harvest());
            let cell_elevations_m = if let Some(t) = &cfg.terrain {
                let elevations: PackedFloat64Array = t.vertex_up_m.iter().copied().collect();
                let start_up = t
                    .elevation(
                        &cfg.grid,
                        f64::from(cfg.grid.columns) * cfg.grid.width_m.0 * 0.5,
                        f64::from(cfg.grid.rows) * cfg.grid.width_m.0 * 0.05,
                    )
                    .unwrap_or(0.0);
                let ls_terrain = vdict! {
                    "flight_start_up_m" => start_up,
                    "columns" => i64::from(cfg.grid.columns),
                    "rows" => i64::from(cfg.grid.rows),
                    "width_m" => cfg.grid.width_m.0,
                    "up_m" => &elevations,
                };
                layout.set("terrain", &ls_terrain);
                layout.set("landscape_lapse_rate_c_per_km", t.lapse_rate_c_per_km);
                layout.set("landscape_runoff_fraction", t.surface_runoff_fraction);
                t.cell_elevations(&cfg.grid)
            } else {
                Vec::new()
            };
            LandscapeMeta {
                species_taxa,
                soil_names,
                soil_capacities_m,
                cell_elevations_m,
            }
        });
        if landscape_meta.is_none() {
            layout.set("has_cohort_landscape", false);
        }
        let active_models: PackedStringArray = run
            .component_hashes()
            .keys()
            .map(|k| GString::from(*k))
            .collect();
        layout.set("active_models", &active_models);
        if let Some(origin) = run.forest_projected_origin() {
            layout.set("projected_origin", &vdict! {"epsg"=>i64::from(origin.epsg),"west_m"=>origin.west_m,"south_m"=>origin.south_m});
        }
        if let Some([active, inactive]) = run.forest_areas_m2() {
            layout.set("active_forest_m2", active);
            layout.set("inactive_forest_m2", inactive);
        }
        let soil_summary = run.site_soil_summary();
        let mut site_soil = vdict! {
            "layers" => soil_summary.layer_mean_capacity_mm.len() as i64,
            "mean_capacity_mm" => soil_summary.mean_capacity_mm,
            "mean_plant_available_mm" => soil_summary.mean_plant_available_mm,
            "total_depth_m" => &soil_summary.total_depth_m.map_or_else(Variant::nil, |d| d.to_variant()),
        };
        if let Some(tex) = &soil_summary.texture {
            site_soil.set("texture", &GString::from(tex.as_str()));
        }
        if let Some(src) = &soil_summary.source {
            site_soil.set("source", &GString::from(src.as_str()));
        }
        layout.set("site_soil", &site_soil);
        if let Some(cal) = run.growth_calibration() {
            layout.set(
                "growth_calibration",
                &vdict! {
                    "status" => &GString::from(cal.status.as_str()),
                    "fitted_trees" => i64::from(cal.fitted_trees),
                    "shortest_measured_interval_years" => cal.shortest_measured_interval_years,
                    "simulated_years" => cal.simulated_years,
                    "pace_multiplier" => cal.pace_multiplier,
                    "fitted_gross_capacity_umol_co2_m2_s" => cal.fitted_gross_capacity_umol_co2_m2_s,
                    "mean_observed_cm_per_year" => cal.mean_observed_cm_per_year,
                    "mean_simulated_cm_per_year" => cal.mean_simulated_cm_per_year,
                    "rmse_cm_per_year" => cal.rmse_cm_per_year,
                },
            );
        }
        let total_area_m2 = area * f64::from(grid.columns) * f64::from(grid.rows);
        let (requests, inbox) = sync_channel(16);
        let (outbox, frames) = sync_channel(32);
        let generation = Arc::new(AtomicU64::new(0));
        let active_generation = generation.clone();
        let handle = std::thread::spawn(move || {
            let mut store = BranchStore::new(run, total_area_m2);
            for r in inbox {
                let answer = match r {
                    Command::TargetVisibility {
                        at,
                        branch,
                        target,
                        generation,
                    } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, branch)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let mut copy = store.branches[idx].run.clone();
                            let boundary = completed_boundary(&copy, at)?;
                            let cancelled =
                                || active_generation.load(Ordering::Relaxed) != generation;
                            copy.seek_interruptible(boundary, cancelled)?;
                            let report = copy.target_visibility(&target, cancelled)?;
                            Ok(Observation::TargetVisibility(serde_json::to_string(
                                &report,
                            )?))
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::BranchComparison { at, generation } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, true)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let boundary = completed_boundary(&store.baseline().run, at)?;
                            let mut base_copy = store.baseline().run.clone();
                            let mut managed_copy = store.branches[idx].run.clone();
                            base_copy.seek_interruptible(boundary, cancelled)?;
                            managed_copy.seek_interruptible(boundary, cancelled)?;
                            let report = ecosim::comparison::BranchComparison::new(
                                &base_copy,
                                &managed_copy,
                            )?
                            .report()?;
                            Ok(Observation::Analysis {
                                kind: "branch_comparison",
                                json: serde_json::to_string(&report)?,
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::SiteProbe {
                        at,
                        branch,
                        east_m,
                        north_m,
                        height_m,
                        generation,
                    } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, branch)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let mut copy = store.branches[idx].run.clone();
                            let boundary = completed_boundary(&copy, at)?;
                            copy.seek_interruptible(boundary, cancelled)?;
                            let point = [
                                ecosim::Metres(east_m),
                                ecosim::Metres(north_m),
                                ecosim::Metres(height_m.max(0.0)),
                            ];
                            let sky = copy.site_sky_view(point, 36, 9, cancelled)?;
                            let profile = if copy.has_crown_light_grid()
                                && copy.garden().covers_open(copy.state().at)
                            {
                                copy.crown_profile(
                                    ecosim::Metres(east_m),
                                    ecosim::Metres(north_m),
                                    &[
                                        ecosim::Metres(0.0),
                                        ecosim::Metres(1.5),
                                        ecosim::Metres(3.0),
                                        ecosim::Metres(6.0),
                                    ],
                                )
                                .ok()
                            } else {
                                None
                            };
                            let payload = serde_json::json!({
                                "sky_view": sky,
                                "crown_profile": profile,
                            });
                            Ok(Observation::Analysis {
                                kind: "site_probe",
                                json: serde_json::to_string(&payload)?,
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::ClimateSummary { generation } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let result = (|| {
                            let garden = store.baseline().run.garden();
                            let start = garden.start();
                            let end = garden.end_exclusive();
                            let span = (end.0 - start.0).max(1) as usize;
                            let bins = span.min(12);
                            let rose = garden.wind_rose(start, end)?;
                            let timeline = garden.weather_timeline(start, end, bins)?;
                            let payload = serde_json::json!({
                                "wind_rose": rose,
                                "weather_timeline": timeline,
                            });
                            Ok(Observation::Analysis {
                                kind: "climate_summary",
                                json: serde_json::to_string(&payload)?,
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::IntervalBalance {
                        start,
                        end,
                        branch,
                        generation,
                    } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, branch)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let mut copy = store.branches[idx].run.clone();
                            let end_b = completed_boundary(&copy, end)?;
                            let start_b = completed_boundary(&copy, start)?;
                            copy.seek_interruptible(end_b, cancelled)?;
                            let report =
                                copy.interval_balance_interruptible(start_b, end_b, cancelled)?;
                            Ok(Observation::Analysis {
                                kind: "interval_balance",
                                json: serde_json::to_string(&report)?,
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::PlantWaterUse {
                        plant_id,
                        start,
                        end,
                        branch,
                        generation,
                    } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, branch)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let mut copy = store.branches[idx].run.clone();
                            let end_b = completed_boundary(&copy, end)?;
                            let start_b = completed_boundary(&copy, start)?;
                            copy.seek_interruptible(end_b, cancelled)?;
                            let report = copy.plant_water_use(
                                ecosim::uptake::PlantId(plant_id),
                                start_b,
                                end_b,
                                cancelled,
                            )?;
                            Ok(Observation::Analysis {
                                kind: "plant_water_use",
                                json: serde_json::to_string(&report)?,
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::ExportArchive { at, branch, path } => {
                        let result = (|| {
                            let idx = store
                                .resolve_idx(None, branch)
                                .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                            let mut copy = store.branches[idx].run.clone();
                            let boundary = completed_boundary(&copy, at)?;
                            copy.seek(boundary)?;
                            copy.save(std::path::Path::new(&path))?;
                            Ok(Observation::Analysis {
                                kind: "export_archive",
                                json: serde_json::json!({"path": path}).to_string(),
                            })
                        })();
                        if outbox.send(result).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::SetBranchPaused {
                        branch_id,
                        paused,
                        at,
                    } => {
                        store.set_paused(&branch_id, paused);
                        let snap = store.snapshot_json(at);
                        if outbox.send(Ok(Observation::Branches(snap))).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::RenameBranch {
                        branch_id,
                        name,
                        at,
                    } => {
                        store.rename(&branch_id, &name);
                        let snap = store.snapshot_json(at);
                        if outbox.send(Ok(Observation::Branches(snap))).is_err() {
                            break;
                        }
                        continue;
                    }
                    Command::AlignBranchKpis { at, generation } => {
                        if active_generation.load(Ordering::Relaxed) != generation {
                            continue;
                        }
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let res = store.align_simulated_branches_at(at, &cancelled);
                        match res {
                            Ok(()) => {
                                let snap = store.snapshot_json(at);
                                if outbox.send(Ok(Observation::Branches(snap))).is_err() {
                                    break;
                                }
                            }
                            Err(ecosim::Error::Cancelled) => {}
                            Err(e) => {
                                if outbox.send(Err(e)).is_err() {
                                    break;
                                }
                            }
                        }
                        continue;
                    }
                    Command::ForkBranch {
                        source_id,
                        at,
                        name,
                        directory,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let src_idx = store
                            .resolve_idx(Some(&source_id), true)
                            .unwrap_or_else(|| store.active_idx());
                        let fork_at = completed_boundary(&store.branches[src_idx].run, at)?;
                        let child = store.branches[src_idx]
                            .run
                            .fork_interruptible(fork_at, cancelled)?;
                        let parent_id = store.branches[src_idx].id.clone();
                        let child_manifest = child.manifest_hash()?;
                        if let Some(dir) = &directory
                            && !dir.as_os_str().is_empty()
                        {
                            std::fs::create_dir_all(dir)?;
                            child.save(&dir.join(format!("{child_manifest}.archive")))?;
                        }
                        let new_id = store.insert_child(parent_id, fork_at, name, child, true);
                        let new_idx = store.find_idx(&new_id).unwrap_or(0);
                        sample_store(&mut store, new_idx, at, cancelled)
                    })(),
                    Command::SwitchBranch {
                        branch_id,
                        at,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let idx = store
                            .find_idx(&branch_id)
                            .ok_or(ecosim::Error::Invalid("unknown branch"))?;
                        let _ = store.align_simulated_branches_at(at, &cancelled);
                        sample_store(&mut store, idx, at, cancelled)
                    })(),
                    Command::DeleteBranch {
                        branch_id,
                        delete_subtree,
                        at,
                        generation,
                    } => {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        match store.delete(&branch_id, delete_subtree) {
                            Ok(_) => {
                                let idx = store.active_idx();
                                sample_store(&mut store, idx, at, cancelled)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Command::AdvanceParallel {
                        target_at,
                        step_chunk_seconds,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        store.advance_parallel(
                            target_at,
                            step_chunk_seconds,
                            &cancelled,
                            |snap| {
                                let _ = outbox.try_send(Ok(Observation::Branches(snap)));
                            },
                        )?;
                        let active_idx = store.active_idx();
                        let sample_at = if store.branches[active_idx].paused {
                            store.branches[active_idx].run.state().at
                        } else {
                            target_at
                        };
                        sample_store(&mut store, active_idx, sample_at, cancelled)
                    })(),
                    Command::PlantSpecies {
                        at,
                        branch,
                        species_id,
                        east_m,
                        north_m,
                        height_m,
                        root_zone,
                        directory,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let src_idx = store
                            .resolve_idx(None, branch)
                            .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                        let fork_at = completed_boundary(&store.branches[src_idx].run, at)?;
                        let auto_fork = store.should_auto_fork(src_idx, fork_at);
                        let mut child = store.branches[src_idx]
                            .run
                            .fork_interruptible(fork_at, cancelled)?;
                        let lib = ecosim::species_library::SpeciesLibrary::bundled()?;
                        let record = lib
                            .get(&species_id)
                            .ok_or(ecosim::Error::Invalid("unknown species library entry"))?;
                        let rule = record.allometric_rule();
                        let h = height_m.clamp(0.05, rule.max_height_m.max(1.0));
                        let wood_c = rule.stem_wood_scale_mol_c
                            * h.powf(1.0 / rule.biomechanical_height_exponent.max(0.25));
                        let structural_mol_c = (wood_c * 1.35).clamp(0.02, 50_000.0);
                        let reserve_mol_c = (structural_mol_c * 0.15).clamp(0.005, 5_000.0);
                        let matched_profile = child
                            .leaf_profiles()
                            .iter()
                            .find(|p| {
                                p.form == record.form && p.taxon.eq_ignore_ascii_case(&record.taxon)
                            })
                            .map(|p| p.id)
                            .or_else(|| {
                                child
                                    .direct_leaf_profiles()
                                    .iter()
                                    .find(|p| {
                                        p.form == record.form
                                            && p.taxon.eq_ignore_ascii_case(&record.taxon)
                                    })
                                    .map(|p| p.id)
                            });
                        let (resolved_zone, resolved_depth) =
                            if child.physical_soil_axes().is_some() {
                                (
                                    Some(root_zone.ok_or(ecosim::Error::Invalid(
                                        "root zone required on physical soil",
                                    ))?),
                                    None,
                                )
                            } else if child.layer_bottoms_m().len() > 1 {
                                let max_depth = child
                                    .layer_bottoms_m()
                                    .last()
                                    .copied()
                                    .unwrap_or(1.0)
                                    .max(0.1);
                                let default_depth: f64 = match record.form {
                                    ecosim::living::Form::Tree => 1.2,
                                    ecosim::living::Form::Shrub => 0.75,
                                    ecosim::living::Form::Palm => 0.9,
                                    ecosim::living::Form::Grass => 0.30,
                                    _ => 0.45,
                                };
                                (None, Some(default_depth.min(max_depth)))
                            } else {
                                (None, None)
                            };
                        let next_id = child.next_plant_id()?;
                        let seq = child.next_sequence()?;
                        let event = ecosim::living::Event {
                            at: Tick(fork_at.0 + child.step_seconds()),
                            sequence: seq,
                            action: Action::Transplant {
                                specimen: Box::new(ecosim::living::Planting {
                                    crown_survey: None,
                                    woody_profile: None,
                                    cohort: None,
                                    leaf_profile: matched_profile,
                                    root_zone: resolved_zone,
                                    roots: None,
                                    rooting_depth_m: resolved_depth,
                                    id: next_id,
                                    form: record.form,
                                    east_m,
                                    north_m,
                                    height_m: h,
                                    structural_mol_c,
                                    reserve_mol_c,
                                }),
                                record: Some(ecosim::living::PlantingRecord {
                                    source: "species-library".into(),
                                    tag: format!("{}-{}", record.id, next_id.0),
                                    taxon: Some(record.taxon.clone()),
                                    measured_height_m: Some(h),
                                }),
                            },
                        };
                        child.apply_plan_interruptible(PlanChange::Add(vec![event]), cancelled)?;
                        let save_boundary = completed_boundary(&child, at)?;
                        child.seek_interruptible(save_boundary, cancelled)?;
                        let child_manifest = child.manifest_hash()?;
                        if cancelled() {
                            return Err(ecosim::Error::Cancelled);
                        }
                        if !directory.as_os_str().is_empty() {
                            std::fs::create_dir_all(&directory)?;
                            if src_idx != 0 {
                                let prev = &store.branches[src_idx].run;
                                prev.save(
                                    &directory.join(format!("{}.archive", prev.manifest_hash()?)),
                                )?;
                            }
                            child.save(&directory.join(format!("{child_manifest}.archive")))?;
                        }
                        let target_idx = if auto_fork {
                            let parent_id = store.branches[src_idx].id.clone();
                            let short_name = format!(
                                "Plant {}",
                                record
                                    .common_name
                                    .split(',')
                                    .next()
                                    .unwrap_or(&record.taxon)
                            );
                            let new_id =
                                store.insert_child(parent_id, fork_at, short_name, child, true);
                            store.find_idx(&new_id).unwrap_or(0)
                        } else {
                            store.branches[src_idx].run = child;
                            src_idx
                        };
                        sample_store(&mut store, target_idx, at, cancelled)
                    })(),
                    Command::Read {
                        at,
                        branch,
                        branch_id,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let idx = store
                            .resolve_idx(branch_id.as_deref(), branch)
                            .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                        sample_store(&mut store, idx, at, cancelled)
                    })(),
                    Command::EditorPlan {
                        at,
                        branch,
                        json,
                        directory,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        let src_idx = store
                            .resolve_idx(None, branch)
                            .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                        let mut observation = at;
                        let fork_at = completed_boundary(&store.branches[src_idx].run, at)?;
                        let auto_fork = store.should_auto_fork(src_idx, fork_at);
                        let mut child = store.branches[src_idx]
                            .run
                            .fork_interruptible(fork_at, cancelled)?;
                        let plan = child.plan_change_from_json(json.as_bytes())?;
                        let label = label_for_plan(&plan, store.branches.len() as u32);
                        // Immediate visual interventions advance observation to the event boundary.
                        if let PlanChange::Add(events) = &plan
                            && let [event] = events.as_slice()
                            && matches!(
                                event.action,
                                Action::PlaceBuilding { .. }
                                    | Action::MowGround { .. }
                                    | Action::ApplyMulch { .. }
                                    | Action::AmendSoil { .. }
                                    | Action::LandscapeManage { .. }
                            )
                        {
                            observation = event.at;
                        }
                        child.apply_plan_interruptible(plan, cancelled)?;
                        let save_boundary = completed_boundary(&child, observation)?;
                        child.seek_interruptible(save_boundary, cancelled)?;
                        let child_manifest = child.manifest_hash()?;
                        if cancelled() {
                            return Err(ecosim::Error::Cancelled);
                        }
                        // Publish recoverable histories before committing the branch.
                        if !directory.as_os_str().is_empty() {
                            std::fs::create_dir_all(&directory)?;
                            if src_idx != 0 {
                                let prev = &store.branches[src_idx].run;
                                prev.save(
                                    &directory.join(format!("{}.archive", prev.manifest_hash()?)),
                                )?;
                            }
                            child.save(&directory.join(format!("{child_manifest}.archive")))?;
                        }
                        let target_idx = if auto_fork {
                            let parent_id = store.branches[src_idx].id.clone();
                            let new_id = store.insert_child(parent_id, fork_at, label, child, true);
                            store.find_idx(&new_id).unwrap_or(0)
                        } else {
                            store.branches[src_idx].run = child;
                            src_idx
                        };
                        sample_store(&mut store, target_idx, observation, cancelled)
                    })(),
                    Command::Save { at, branch, path } => (|| {
                        let idx = store
                            .resolve_idx(None, branch)
                            .ok_or(ecosim::Error::Invalid("no managed branch"))?;
                        let selected = &mut store.branches[idx].run;
                        let boundary = completed_boundary(selected, at)?;
                        selected.seek(boundary)?;
                        selected.pin_checkpoint();
                        selected.save(std::path::Path::new(&path))?;
                        sample_store(&mut store, idx, boundary, || false)
                    })(),
                    Command::Load {
                        path,
                        reference_path,
                        cursor,
                        generation,
                    } => (|| {
                        let cancelled = || active_generation.load(Ordering::Relaxed) != generation;
                        if reference_path.is_none()
                            && let Some(stem) = std::path::Path::new(&path)
                                .file_stem()
                                .and_then(|s| s.to_str())
                            && let Some(existing_idx) = store.find_idx(stem)
                        {
                            let at = cursor
                                .unwrap_or_else(|| store.branches[existing_idx].run.state().at);
                            return sample_store(&mut store, existing_idx, at, cancelled);
                        }
                        let reference = reference_path
                            .map(|file| {
                                store
                                    .baseline()
                                    .run
                                    .load_related(std::path::Path::new(&file), cancelled)
                            })
                            .transpose()?;
                        let loaded = reference
                            .as_ref()
                            .unwrap_or(&store.baseline().run)
                            .load_related(std::path::Path::new(&path), cancelled)?;
                        let at = cursor.unwrap_or_else(|| {
                            reference.as_ref().map_or(loaded.state().at, |r| {
                                Tick(r.state().at.0.min(loaded.state().at.0))
                            })
                        });
                        if cancelled() {
                            return Err(ecosim::Error::Cancelled);
                        }
                        if let Some(reference) = reference {
                            store.baseline_mut().run = reference;
                        }
                        let loaded_manifest = loaded.manifest_hash()?;
                        let target_idx = if let Some(idx) = store.find_idx(&loaded_manifest) {
                            store.branches[idx].run = loaded;
                            idx
                        } else {
                            let (fork_at, parent_id) = match loaded.parent() {
                                Some((t, parent_hash)) => {
                                    let pid = store
                                        .find_idx(parent_hash)
                                        .map(|i| store.branches[i].id.clone())
                                        .unwrap_or_else(|| BASELINE_ID.to_owned());
                                    (t, pid)
                                }
                                None => (loaded.garden().start(), BASELINE_ID.to_owned()),
                            };
                            let fallback_name = format!(
                                "Branch {}",
                                &loaded_manifest[..7.min(loaded_manifest.len())]
                            );
                            let id =
                                store.insert_child(parent_id, fork_at, fallback_name, loaded, true);
                            store.find_idx(&id).unwrap_or(0)
                        };
                        sample_store(&mut store, target_idx, at, cancelled)
                    })(),
                };
                if outbox
                    .send(answer.map(|f| Observation::Frame(Box::new(f))))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            generation,
            requests,
            frames,
            layout,
            area,
            landscape_meta,
            last_landscape: RefCell::new(None),
            _worker: JoinWorker(Some(handle)),
        }
    }
}
const STUDIO_MIN_REPLAY_BUDGET: u64 = 250_000_000;

fn studio_replay_budget() -> ecosim::living::ReplayBudget {
    let min_budget =
        std::num::NonZeroU64::new(STUDIO_MIN_REPLAY_BUDGET).expect("non-zero studio replay budget");
    match ecosim::living::ReplayBudget::from_environment() {
        Ok(env_budget) if env_budget.0 > min_budget => env_budget,
        _ => ecosim::living::ReplayBudget(min_budget),
    }
}

impl GardenBridge {
    fn configure_run(&mut self, result: ecosim::Result<Run>) -> GString {
        match result {
            Ok(run) => {
                self.session = Session::new(run);
                GString::new()
            }
            Err(e) => GString::from(e.to_string().as_str()),
        }
    }
    fn open_archives(&mut self, path: String, reference_path: Option<String>) -> GString {
        match Run::archive_baseline_with_budget(std::path::Path::new(&path), studio_replay_budget())
        {
            Ok(run) => {
                self.session = Session::new(run);
                if self
                    .session
                    .requests
                    .try_send(Command::Load {
                        path,
                        reference_path,
                        cursor: None,
                        generation: self.session.generation.load(Ordering::Relaxed),
                    })
                    .is_err()
                {
                    return GString::from("archive worker unavailable");
                }
                GString::new()
            }
            Err(e) => GString::from(e.to_string().as_str()),
        }
    }
}

const PRESET_MEADOW: &[u8] = include_bytes!("../../../data/flight-meadow.json");

fn embedded_preset(id: &str) -> Option<&'static [u8]> {
    match id {
        "meadow" => Some(PRESET_MEADOW),
        _ => None,
    }
}

fn point_in_polygon(px: f64, py: f64, poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        let intersects = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn rasterize_en_polygon(
    raw_en: &[[f64; 2]],
    cell_m: f64,
    origin_lat: f64,
    origin_lon: f64,
) -> VarDictionary {
    if raw_en.len() < 3 {
        return vdict! { "error" => "Polygon requires at least 3 vertices." };
    }
    if !cell_m.is_finite() || !(0.5..=2000.0).contains(&cell_m) {
        return vdict! { "error" => "Cell width must be between 0.5 m and 2000 m." };
    }
    let mut min_e = f64::INFINITY;
    let mut max_e = f64::NEG_INFINITY;
    let mut min_n = f64::INFINITY;
    let mut max_n = f64::NEG_INFINITY;
    for &[e, n] in raw_en {
        if !e.is_finite() || !n.is_finite() {
            return vdict! { "error" => "Polygon contains non-finite coordinates." };
        }
        min_e = min_e.min(e);
        max_e = max_e.max(e);
        min_n = min_n.min(n);
        max_n = max_n.max(n);
    }
    let span_e = max_e - min_e;
    let span_n = max_n - min_n;
    if span_e < 1e-3 || span_n < 1e-3 {
        return vdict! { "error" => "Polygon area is degenerate (zero width or height)." };
    }
    let cols = ((span_e / cell_m).ceil() as u32 + 2).max(4);
    let rows = ((span_n / cell_m).ceil() as u32 + 2).max(4);
    let total_cells = u64::from(cols) * u64::from(rows);
    if total_cells > 65_536 {
        return vdict! {
            "error" => &GString::from(format!(
                "Polygon spans {cols}×{rows} ({total_cells} cells) at {cell_m:.1} m/cell; increase cell size or switch to Landscape Cohort scale."
            ).as_str())
        };
    }
    let grid_w = f64::from(cols) * cell_m;
    let grid_h = f64::from(rows) * cell_m;
    let shift_e = 0.5 * (min_e + max_e) - 0.5 * grid_w;
    let shift_n = 0.5 * (min_n + max_n) - 0.5 * grid_h;
    let shifted: Vec<[f64; 2]> = raw_en
        .iter()
        .map(|&[e, n]| [e - shift_e, n - shift_n])
        .collect();
    let local_en: PackedVector2Array = shifted
        .iter()
        .map(|&[e, n]| Vector2::new(e as f32, n as f32))
        .collect();
    let mut active_rows = Array::<PackedInt32Array>::new();
    let mut active_count: u64 = 0;
    for row_ns in 0..rows {
        let r = rows - 1 - row_ns;
        let cy = (f64::from(r) + 0.5) * cell_m;
        let mut row_vals = PackedInt32Array::new();
        for c in 0..cols {
            let cx = (f64::from(c) + 0.5) * cell_m;
            let inside = point_in_polygon(cx, cy, &shifted);
            if inside {
                active_count += 1;
            }
            row_vals.push(i32::from(inside));
        }
        active_rows.push(&row_vals);
    }
    if active_count == 0 {
        return vdict! {
            "error" => "No grid cell centers fall inside the polygon; decrease cell size (m)."
        };
    }
    let cell_area = cell_m * cell_m;
    vdict! {
        "origin_lat" => origin_lat,
        "origin_lon" => origin_lon,
        "columns" => i64::from(cols),
        "rows" => i64::from(rows),
        "width_m" => cell_m,
        "bbox_east_m" => span_e,
        "bbox_north_m" => span_n,
        "local_en" => &local_en,
        "active_rows_north_to_south" => &active_rows,
        "active_cell_count" => active_count as i64,
        "total_cells" => total_cells as i64,
        "active_area_m2" => active_count as f64 * cell_area,
    }
}

#[godot_api]
impl GardenBridge {
    #[func]
    fn project_wgs84_polygon(
        &self,
        lat_lon_points: PackedVector2Array,
        cell_m: f64,
    ) -> VarDictionary {
        let pts = lat_lon_points.as_slice();
        if pts.len() < 3 {
            return vdict! { "error" => "Polygon requires at least 3 WGS 84 (lat, lon) points." };
        }
        let mut sum_lat = 0.0;
        let mut sum_lon = 0.0;
        let mut wgs = Vec::with_capacity(pts.len());
        for p in pts {
            let wp = ecosim::geodesy::Wgs84Point {
                latitude_deg: f64::from(p.x),
                longitude_deg: f64::from(p.y),
            };
            if let Err(e) = wp.validate() {
                return vdict! { "error" => &GString::from(e.to_string().as_str()) };
            }
            sum_lat += wp.latitude_deg;
            sum_lon += wp.longitude_deg;
            wgs.push(wp);
        }
        let origin = ecosim::geodesy::Wgs84Point {
            latitude_deg: sum_lat / wgs.len() as f64,
            longitude_deg: sum_lon / wgs.len() as f64,
        };
        let mut raw_en = Vec::with_capacity(wgs.len());
        for wp in wgs {
            match wp.east_north_from(origin) {
                Ok([e, n]) => raw_en.push([e.0, n.0]),
                Err(e) => return vdict! { "error" => &GString::from(e.to_string().as_str()) },
            }
        }
        rasterize_en_polygon(&raw_en, cell_m, origin.latitude_deg, origin.longitude_deg)
    }
    #[func]
    fn rasterize_enu_polygon(
        &self,
        en_points: PackedVector2Array,
        cell_m: f64,
        origin_lat: f64,
        origin_lon: f64,
    ) -> VarDictionary {
        let raw_en: Vec<[f64; 2]> = en_points
            .as_slice()
            .iter()
            .map(|p| [f64::from(p.x), f64::from(p.y)])
            .collect();
        rasterize_en_polygon(&raw_en, cell_m, origin_lat, origin_lon)
    }
    #[func]
    fn import_boundary_file(
        &self,
        path: GString,
        cell_m: f64,
        default_lat: f64,
        default_lon: f64,
    ) -> VarDictionary {
        let p = path.to_string();
        let origin = ecosim::geodesy::Wgs84Point {
            latitude_deg: default_lat,
            longitude_deg: default_lon,
        };
        let boundary = match ecosim::formats::import_boundary_path(std::path::Path::new(&p), origin)
        {
            Ok(b) => b,
            Err(e) => return vdict! { "error" => &GString::from(e.to_string().as_str()) },
        };
        let mask = match ecosim::formats::rasterize_boundary(&boundary, cell_m) {
            Ok(m) => m,
            Err(e) => return vdict! { "error" => &GString::from(e.to_string().as_str()) },
        };
        let mut local_en = PackedVector2Array::new();
        for &[e, n] in &mask.local_en {
            local_en.push(Vector2::new(e as f32, n as f32));
        }
        let mut active_rows = Array::<PackedInt32Array>::new();
        for row in &mask.active_rows_north_to_south {
            let mut row_vals = PackedInt32Array::new();
            for b in row.bytes() {
                row_vals.push(i32::from(b == b'1'));
            }
            active_rows.push(&row_vals);
        }
        let coords_text = if let Some(ring) = &boundary.wgs84_ring {
            ring.iter()
                .map(|pt| format!("{:.6}, {:.6}", pt.latitude_deg, pt.longitude_deg))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            boundary
                .enu_ring
                .iter()
                .map(|&[e, n]| format!("{e:.2}, {n:.2}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        vdict! {
            "origin_lat" => mask.origin_lat,
            "origin_lon" => mask.origin_lon,
            "columns" => mask.columns as i64,
            "rows" => mask.rows as i64,
            "width_m" => mask.width_m,
            "bbox_east_m" => mask.bbox_east_m,
            "bbox_north_m" => mask.bbox_north_m,
            "local_en" => &local_en,
            "active_rows_north_to_south" => &active_rows,
            "active_cell_count" => mask.active_cell_count as i64,
            "total_cells" => mask.total_cells as i64,
            "active_area_m2" => mask.active_area_m2,
            "format" => &GString::from(boundary.format.as_str()),
            "crs" => &GString::from(boundary.crs.label().as_str()),
            "is_wgs84" => boundary.wgs84_ring.is_some(),
            "coords_text" => &GString::from(coords_text.as_str()),
            "summary" => &GString::from(boundary.summary.as_str()),
            "error" => "",
        }
    }
    #[func]
    fn import_elevation_file(
        &self,
        path: GString,
        target_cols: i64,
        target_rows: i64,
        width_m: f64,
        origin_lat: f64,
        origin_lon: f64,
    ) -> VarDictionary {
        let p = path.to_string();
        let cols = usize::try_from(target_cols).unwrap_or(0);
        let rows = usize::try_from(target_rows).unwrap_or(0);
        let origin = ecosim::geodesy::Wgs84Point {
            latitude_deg: origin_lat,
            longitude_deg: origin_lon,
        };
        let grid = match ecosim::formats::import_elevation_path(
            std::path::Path::new(&p),
            cols,
            rows,
            width_m,
            origin,
        ) {
            Ok(g) => g,
            Err(e) => return vdict! { "error" => &GString::from(e.to_string().as_str()) },
        };
        let mut verts = Array::<Variant>::new();
        for v in &grid.vertex_up_m {
            verts.push(&v.to_variant());
        }
        vdict! {
            "vertex_up_m" => &verts,
            "min_elevation_m" => grid.min_elevation_m,
            "max_elevation_m" => grid.max_elevation_m,
            "format" => &GString::from(grid.format.as_str()),
            "crs" => &GString::from(grid.crs.label().as_str()),
            "summary" => &GString::from(grid.summary.as_str()),
            "error" => "",
        }
    }
    #[func]
    fn import_weather_file(&self, path: GString) -> VarDictionary {
        let p = path.to_string();
        let weather = match ecosim::formats::import_weather_path(std::path::Path::new(&p)) {
            Ok(w) => w,
            Err(e) => return vdict! { "error" => &GString::from(e.to_string().as_str()) },
        };
        let mut months = Array::<Variant>::new();
        for m in &weather.months {
            let mut row = Array::<Variant>::new();
            row.push(&m.temp_c.to_variant());
            row.push(&m.relative_humidity.to_variant());
            row.push(&m.rain_m.to_variant());
            row.push(&m.direct_ppfd_umol_m2_s.to_variant());
            row.push(&m.diffuse_ppfd_umol_m2_s.to_variant());
            months.push(&row.to_variant());
        }
        let forcing_json = if weather.forcing_intervals.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&weather.forcing_intervals).unwrap_or_default()
        };
        let (has_site, lat, lon) = match weather.site {
            Some(s) => (true, s.latitude_deg, s.longitude_deg),
            None => (false, 0.0, 0.0),
        };
        let (has_elevation, elevation_m) = match weather.elevation_m {
            Some(z) => (true, z),
            None => (false, 0.0),
        };
        vdict! {
            "format" => &GString::from(weather.format.as_str()),
            "station_name" => &GString::from(weather.station_name.as_str()),
            "has_site" => has_site,
            "lat" => lat,
            "lon" => lon,
            "has_elevation" => has_elevation,
            "elevation_m" => elevation_m,
            "months" => &months,
            "forcing_json" => &GString::from(forcing_json.as_str()),
            "summary" => &GString::from(weather.summary.as_str()),
            "error" => "",
        }
    }
    #[func]
    fn landscape_cell_details(&self, cell: i64) -> VarDictionary {
        let guard = self.session.last_landscape.borrow();
        let (Some(ls), Some(meta)) = (guard.as_ref(), self.session.landscape_meta.as_ref()) else {
            return VarDictionary::new();
        };
        let Ok(idx) = usize::try_from(cell) else {
            return VarDictionary::new();
        };
        let total = ls.soil_water_m3().len();
        if idx >= total {
            return VarDictionary::new();
        }
        let cols = ls.grid.columns as usize;
        let area = ls.grid.cell_area_m2().max(1e-12);
        let sc = usize::from(ls.cell_soil_class()[idx]);
        let soil_name = meta
            .soil_names
            .get(sc)
            .map(String::as_str)
            .unwrap_or("Unknown");
        let soil_cap_m = meta.soil_capacities_m.get(sc).copied().unwrap_or(0.2);
        let mut cohorts = Array::<VarDictionary>::new();
        let mut total_live = 0.0;
        let mut total_stems: u64 = 0;
        for c in ls.cell_cohorts(idx) {
            let sp = usize::from(c.species);
            let taxon = meta
                .species_taxa
                .get(sp)
                .map(String::as_str)
                .unwrap_or("Unknown");
            let tot = c.total_carbon_mol_c();
            total_live += tot;
            total_stems += u64::from(c.stems);
            cohorts.push(&vdict! {
                "species" => i64::from(c.species),
                "taxon" => &GString::from(taxon),
                "age_years" => i64::from(c.age_years),
                "stems" => i64::from(c.stems),
                "leaf_mol_c" => c.leaf_mol_c,
                "wood_mol_c" => c.wood_mol_c,
                "root_mol_c" => c.root_mol_c,
                "reserve_mol_c" => c.reserve_mol_c,
                "total_mol_c" => tot,
            });
        }
        let seedlings: PackedInt64Array = ls
            .cell_seedlings(idx)
            .iter()
            .map(|&s| i64::from(s))
            .collect();
        vdict! {
            "cell" => cell,
            "col" => (idx % cols.max(1)) as i64,
            "row" => (idx / cols.max(1)) as i64,
            "soil_class" => sc as i64,
            "soil_name" => &GString::from(soil_name),
            "soil_capacity_m" => soil_cap_m,
            "soil_water_m" => ls.soil_water_m3()[idx] / area,
            "elevation_m" => meta.cell_elevations_m.get(idx).copied().unwrap_or(0.0),
            "litter_mol_c" => ls.litter_mol_c()[idx],
            "dead_wood_mol_c" => ls.dead_wood_mol_c()[idx],
            "total_live_mol_c" => total_live,
            "total_stems" => total_stems as i64,
            "cohorts" => &cohorts,
            "seedlings" => &seedlings,
        }
    }
    #[func]
    fn configure_archive(&mut self, path: GString) -> GString {
        self.open_archives(path.to_string(), None)
    }
    #[func]
    fn configure_archive_pair(&mut self, reference: GString, managed: GString) -> GString {
        self.open_archives(managed.to_string(), Some(reference.to_string()))
    }
    #[func]
    fn configure_preset(&mut self, id: GString) -> GString {
        let key = id.to_string();
        match embedded_preset(&key) {
            Some(bytes) => self.configure_run(Run::from_json_with_budget(
                bytes,
                studio_replay_budget(),
                || false,
            )),
            None => GString::from(format!("Unknown preset {key}").as_str()),
        }
    }
    #[func]
    fn preset_json(&self, id: GString) -> PackedByteArray {
        let key = id.to_string();
        match embedded_preset(&key) {
            Some(bytes) => PackedByteArray::from(bytes),
            None => PackedByteArray::new(),
        }
    }
    #[func]
    fn configure(&mut self, bytes: PackedByteArray) -> GString {
        self.configure_run(Run::from_json_with_budget(
            bytes.as_slice(),
            studio_replay_budget(),
            || false,
        ))
    }
    #[func]
    fn apply_editor_plan(
        &self,
        cursor: i64,
        managed: bool,
        json: GString,
        directory: GString,
    ) -> bool {
        self.session
            .requests
            .try_send(Command::EditorPlan {
                at: Tick(cursor),
                branch: managed,
                json: json.to_string(),
                directory: directory.to_string().into(),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn recall_branch_at(&self, path: GString, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::Load {
                path: path.to_string(),
                reference_path: None,
                cursor: Some(Tick(at)),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn save_archive(&self, path: GString, at: i64, branch: bool) -> bool {
        self.session
            .requests
            .try_send(Command::Save {
                at: Tick(at),
                branch,
                path: path.to_string(),
            })
            .is_ok()
    }
    #[func]
    fn export_archive(&self, path: GString, at: i64, branch: bool) -> bool {
        self.session
            .requests
            .try_send(Command::ExportArchive {
                at: Tick(at),
                branch,
                path: path.to_string(),
            })
            .is_ok()
    }
    #[func]
    #[allow(clippy::too_many_arguments)]
    fn plant_species_from_library(
        &self,
        cursor: i64,
        managed: bool,
        species_id: GString,
        east_m: f64,
        north_m: f64,
        height_m: f64,
        root_zone: i64,
        directory: GString,
    ) -> bool {
        self.session
            .requests
            .try_send(Command::PlantSpecies {
                at: Tick(cursor),
                branch: managed,
                species_id: species_id.to_string(),
                east_m,
                north_m,
                height_m,
                root_zone: u32::try_from(root_zone).ok(),
                directory: directory.to_string().into(),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn request_branch_comparison(&self, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::BranchComparison {
                at: Tick(at),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn request_site_probe(
        &self,
        at: i64,
        branch: bool,
        east_m: f64,
        north_m: f64,
        height_m: f64,
    ) -> bool {
        self.session
            .requests
            .try_send(Command::SiteProbe {
                at: Tick(at),
                branch,
                east_m,
                north_m,
                height_m,
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn request_climate_summary(&self) -> bool {
        self.session
            .requests
            .try_send(Command::ClimateSummary {
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn request_interval_balance(&self, start: i64, end: i64, branch: bool) -> bool {
        self.session
            .requests
            .try_send(Command::IntervalBalance {
                start: Tick(start),
                end: Tick(end),
                branch,
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn request_plant_water_use(&self, plant_id: i64, start: i64, end: i64, branch: bool) -> bool {
        let Ok(id) = u32::try_from(plant_id) else {
            return false;
        };
        self.session
            .requests
            .try_send(Command::PlantWaterUse {
                plant_id: id,
                start: Tick(start),
                end: Tick(end),
                branch,
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn species_library_json(&self) -> GString {
        GString::from(ecosim::species_library::BUNDLED_JSON)
    }
    #[func]
    #[allow(clippy::too_many_arguments)]
    fn target_visibility(
        &self,
        at: i64,
        branch: bool,
        eye_enu: Vector3,
        center_enu: Vector3,
        width_m: f64,
        height_m: f64,
        samples: u32,
        extinction: f64,
    ) -> bool {
        let eye = [
            f64::from(eye_enu.x),
            f64::from(eye_enu.y),
            f64::from(eye_enu.z),
        ];
        let center = [
            f64::from(center_enu.x),
            f64::from(center_enu.y),
            f64::from(center_enu.z),
        ];
        let dx = center[0] - eye[0];
        let dy = center[1] - eye[1];
        let horiz = (dx * dx + dy * dy).sqrt();
        let right = if horiz > 1e-6 {
            [dy / horiz, -dx / horiz, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let target = ecosim::living::SightlineTarget {
            eye_enu_m: eye,
            target_center_enu_m: center,
            target_right_axis: right,
            target_up_axis: [0.0, 0.0, 1.0],
            width_m: width_m.clamp(0.1, 50.0),
            height_m: height_m.clamp(0.1, 50.0),
            samples_u: samples.clamp(8, 128),
            samples_v: samples.clamp(8, 128),
            include_plants: true,
            omit_plants: Vec::new(),
            extinction: extinction.clamp(0.05, 2.0),
        };
        self.session
            .requests
            .try_send(Command::TargetVisibility {
                at: Tick(at),
                branch,
                target: Box::new(target),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn layout(&self) -> VarDictionary {
        self.session.layout.clone()
    }
    #[func]
    fn cancel_seek(&self) {
        self.session.generation.fetch_add(1, Ordering::Relaxed);
    }
    #[func]
    fn request_frame(&self, at: i64, managed: bool) -> bool {
        self.session
            .requests
            .try_send(Command::Read {
                at: Tick(at),
                branch: managed,
                branch_id: None,
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn fork_branch(&self, source_id: GString, at: i64, name: GString, directory: GString) -> bool {
        let dir_str = directory.to_string();
        self.session
            .requests
            .try_send(Command::ForkBranch {
                source_id: source_id.to_string(),
                at: Tick(at),
                name: name.to_string(),
                directory: (!dir_str.is_empty()).then(|| dir_str.into()),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn switch_branch(&self, branch_id: GString, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::SwitchBranch {
                branch_id: branch_id.to_string(),
                at: Tick(at),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn set_branch_paused(&self, branch_id: GString, paused: bool, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::SetBranchPaused {
                branch_id: branch_id.to_string(),
                paused,
                at: Tick(at),
            })
            .is_ok()
    }
    #[func]
    fn rename_branch(&self, branch_id: GString, name: GString, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::RenameBranch {
                branch_id: branch_id.to_string(),
                name: name.to_string(),
                at: Tick(at),
            })
            .is_ok()
    }
    #[func]
    fn delete_branch(&self, branch_id: GString, delete_subtree: bool, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::DeleteBranch {
                branch_id: branch_id.to_string(),
                delete_subtree,
                at: Tick(at),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn advance_parallel(&self, target_at: i64, step_chunk_seconds: i64) -> bool {
        self.session
            .requests
            .try_send(Command::AdvanceParallel {
                target_at: Tick(target_at),
                step_chunk_seconds,
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn align_branch_kpis(&self, at: i64) -> bool {
        self.session
            .requests
            .try_send(Command::AlignBranchKpis {
                at: Tick(at),
                generation: self.session.generation.load(Ordering::Relaxed),
            })
            .is_ok()
    }
    #[func]
    fn poll_frame(&self) -> VarDictionary {
        let f = match self.session.frames.try_recv() {
            Ok(Ok(Observation::TargetVisibility(report))) => {
                return vdict! {"target_visibility"=>&GString::from(report.as_str())};
            }
            Ok(Ok(Observation::Analysis { kind, json })) => {
                return vdict! {"analysis_kind"=>kind,"analysis_json"=>&GString::from(json.as_str())};
            }
            Ok(Ok(Observation::Branches(json))) => {
                return vdict! {"branches_snapshot"=>&GString::from(json.as_str())};
            }
            Ok(Ok(Observation::Frame(f))) => *f,
            Ok(Err(ecosim::Error::Cancelled)) => return vdict! {"cancelled"=>true},
            Ok(Err(e)) => return vdict! {"error"=>&GString::from(e.to_string().as_str())},
            Err(TryRecvError::Empty) => return VarDictionary::new(),
            Err(TryRecvError::Disconnected) => return vdict! {"error"=>"garden worker stopped"},
        };
        let e = f.environment;
        let interval = e.interval;
        let state = f.state;
        let stand = Gd::from_object(StandSnapshot { sample: f.stand });
        let below_crowns: PackedFloat64Array = f.below_crowns.into_iter().collect();
        let (mineral, residue): (PackedFloat64Array, PackedFloat64Array) = f
            .surface_nitrogen
            .map(|field| {
                (
                    field.mineral_mg_n_m2.into_iter().collect(),
                    field.residue_mg_n_m2.into_iter().collect(),
                )
            })
            .unwrap_or_default();
        let active_topsoil_c_m2: PackedFloat64Array = f.active_topsoil_c_m2.into_iter().collect();
        let active_topsoil_n_m2: PackedFloat64Array = f.active_topsoil_n_m2.into_iter().collect();
        let effective_capacity_m: PackedFloat64Array = f.effective_capacity_m.into_iter().collect();
        let leached_mg_n = state.nitrogen.as_ref().map_or(0, |n| n.leached_mg_n) as i64;
        let seeds_carried = state
            .seed_carriages
            .iter()
            .map(|c| i64::from(c.transferred))
            .sum::<i64>();
        let carried_outside = state
            .seed_carriages
            .iter()
            .map(|c| i64::from(c.exported))
            .sum::<i64>();
        let animals: Array<VarDictionary> = state.fauna.iter().map(|(&id,p)|vdict!{
            "id"=>i64::from(id),"present"=>p.in_patch.values().sum::<u64>() as i64,"immigrated"=>p.immigrated as i64,"emigrated"=>p.emigrated as i64
        }).collect();
        let flowers: i64 = state
            .flower_outcomes
            .iter()
            .map(|r| i64::from(r.flowers))
            .sum();
        let mut estimated_flowers = 0_i64;
        let mut expected_fruits = 0.;
        for cohort in &state.flower_outcomes {
            if let Some(estimate) = cohort.expected_fruits {
                estimated_flowers += i64::from(cohort.flowers);
                expected_fruits += estimate;
            }
        }
        let leaf_pools = state
            .nitrogen
            .iter()
            .flat_map(|n| n.surface.values())
            .filter_map(|p| p.leaf_litter);
        let leaves = leaf_pools.fold(None, |sum: Option<(f64, f64)>, p| {
            let (remaining, unresolved) = sum.unwrap_or_default();
            Some((
                remaining + p.remaining_mol_c,
                unresolved + p.unresolved_mol_c,
            ))
        });
        let mut seed_cells = vec![0_i64; e.horizontal_ppfd.len()];
        for lot in state.seed_lots.values() {
            seed_cells[lot.cell.0 as usize] += i64::from(lot.count);
        }
        let seed_cells: PackedInt64Array = seed_cells.into_iter().collect();
        let b = &state.budget;
        let ppfd: PackedFloat64Array = e.horizontal_ppfd.into_iter().collect();
        let soil = (!state.layer_fluxes.is_empty())
            .then(|| Gd::from_object(SoilWaterSnapshot { sample: f.soil }));
        let mut depths = vec![0.; ppfd.len()];
        for layer in state.soil_m3.chunks(ppfd.len()) {
            for (depth, volume) in depths.iter_mut().zip(layer) {
                *depth += volume / self.session.area;
            }
        }
        let water: PackedFloat64Array = depths.into_iter().collect();
        let removals: Array<VarDictionary> = state.stem_removals.iter().map(|r| {
            let mut row = vdict! {"plant"=>i64::from(r.plant.0),"opening"=>i64::from(r.opening),"removed"=>i64::from(r.removed),"fate"=>r.fate.label(),"mol_c"=>r.moved_mol_c,"mg_n"=>r.moved_mg_n as i64};
            if let Some(h) = &r.recovery {
                row.set("recovery", &vdict!{"wood"=>h.exported_wood_mol_c,"leaf"=>h.exported_leaf_mol_c,"exported_n"=>h.exported_mg_n as i64,"retained_wood"=>h.retained_wood_mol_c,"retained_leaf"=>h.retained_leaf_mol_c,"roots"=>h.retained_roots_mol_c,"reserve"=>h.retained_reserve_mol_c,"retained_n"=>h.retained_mg_n as i64});
            }
            row
        }).collect();
        let buildings: Array<VarDictionary> = state
            .construction
            .iter()
            .map(|c| prism_dict(&c.prism))
            .collect();
        let plants:Array<VarDictionary>=state.plants.iter().map(|p|{
            let mut row = vdict!{"id"=>p.id.0 as i64,"form"=>&GString::from(format!("{:?}",p.form).as_str()),"leaf_profile"=>&p.leaf_profile.map_or_else(Variant::nil,|id|i64::from(id).to_variant()),"cell"=>p.cell.0 as i64,
              "east_m"=>p.east_m,"north_m"=>p.north_m,"position"=>Vector3::new(p.east_m as f32,p.ground_up_m.unwrap_or(0.) as f32,-p.north_m as f32),"stems"=>i64::from(p.stems()),"class_taxon"=>&p.cohort.as_ref().map_or_else(Variant::nil,|c|GString::from(c.taxon.as_str()).to_variant()),"height_m"=>p.height_m,"area_m2"=>p.leaf_area_m2,"seed_lot"=>&p.seed_lot.map_or_else(Variant::nil,|lot|i64::from(lot).to_variant()),
              "tracked_mg_n"=>p.tracked_mg_n as i64,"structural"=>p.structural_mol_c,"reserve"=>p.reserve_mol_c,"uptake"=>p.received_m3,"unmet"=>p.unmet_m3,"leaf_ppfd"=>&p.sampled_ppfd.map_or_else(Variant::nil,|n|n.to_variant()),"water_fraction"=>&p.last_water_fraction.map_or_else(Variant::nil,|n|n.to_variant())};
            if let Some(profile) = p.woody_profile {row.set("woody_profile", i64::from(profile));}
            if let Some(depth_m) = p.rooting_depth_m {
                row.set("rooting_depth_m", depth_m);
            }
            if ecosim::living::is_plant_dormant(&state, p.id) {
                row.set("canopy_dormant", true);
            }
            if let Some(survey) = &p.crown_survey {
                row.set("crown_survey", &vdict!{
                    "taxon" => &GString::from(survey.taxon.as_str()), "source" => &GString::from(survey.source.as_str()),
                    "east_m" => survey.east_m, "west_m" => survey.west_m, "north_m" => survey.north_m,
                    "south_m" => survey.south_m, "clearance_m" => survey.clearance_m
                });
            }
            if let Some(sp) = f.seasonal.as_ref().and_then(|s| s.plants.iter().find(|x| x.plant_id == p.id))
                && sp.calendar_status == "documented_calendar"
            {
                let mut sdict = vdict!{
                    "status" => &GString::from(sp.calendar_status),
                    "claim_class" => &GString::from(sp.calendar_claim_class),
                    "appearance_claim_class" => &GString::from(sp.appearance_claim_class),
                    "badge" => &GString::from(sp.viewer_badge.as_str()),
                    "flowering_pct" => sp.flowering_pct.unwrap_or(0.0),
                    "fruiting_pct" => sp.fruiting_pct.unwrap_or(0.0)
                };
                if let Some(src) = &sp.source {
                    sdict.set("source", &GString::from(src.as_str()));
                }
                if let Some(app) = &sp.illustrative_appearance {
                    sdict.set("foliage_color", Color::from_rgb(app.foliage_rgb[0] as f32, app.foliage_rgb[1] as f32, app.foliage_rgb[2] as f32));
                    if let Some(fc) = app.flower_rgb {
                        sdict.set("flower_color", Color::from_rgb(fc[0] as f32, fc[1] as f32, fc[2] as f32));
                    }
                    if let Some(rc) = app.fruit_rgb {
                        sdict.set("fruit_color", Color::from_rgb(rc[0] as f32, rc[1] as f32, rc[2] as f32));
                    }
                }
                row.set("seasonal", &sdict);
            }
            row.set("partitioned", p.organs.is_some());
            if let Some(org) = &p.organs {
                row.set("organs", &vdict! {
                    "leaf_mol_c" => org.leaf_mol_c,
                    "wood_mol_c" => org.wood_mol_c,
                    "root_mol_c" => org.root_mol_c,
                    "crown_area_m2" => org.foliated_crown_projection_m2,
                });
            }
            if let Some(bio) = &p.bio_state {
                row.set("bio_state", &vdict! {
                    "water_stress_ema" => bio.water_stress_ema,
                    "light_share_ema" => bio.light_share_ema,
                    "stress_days" => bio.stress_days,
                    "frost_events" => i64::from(bio.frost_events),
                    "nitrogen_factor" => bio.nitrogen_factor,
                    "reproductive_export_mol_c" => bio.reproductive_export_mol_c,
                    "dieback_triggered" => bio.dieback_triggered,
                });
            }
            if let Some(record) = &p.planting_record {
                row.set("planting_record", &planting_record_dict(record));
            }
            if let Some(taxon) = &p.seed_taxon { row.set("seed_taxon", &GString::from(taxon.as_str())); }
            if let Some(parent) = p.seed_parent {
                use ecosim::living::SeedParent;
                let (field,id) = match parent {
                    SeedParent::Individual(id) => ("maternal_plant", id),
                    SeedParent::SizeClass(id) => ("maternal_class", id),
                };
                row.set(field,i64::from(id.0));
            }
            if let Some(at) = p.cohort.as_ref().and_then(|c| c.established_at) {
                row.set("class_established_at", at.0);
            }
            if let Some(area) = p.cohort.as_ref().and_then(|c| c.foliage_patch_area_m2()) {
                row.set("foliage_patch_m2", area);
            }
            if let Some(wai) = p.cohort.as_ref().and_then(|c| c.woody_area_index) {
                row.set("woody_area_index", wai);
            }
            row
        }).collect();
        let events: Array<VarDictionary> = f
            .events
            .iter()
            .map(|ev| {
                let (kind, summary) = describe_event(ev);
                vdict! {
                    "sequence" => i64::from(ev.sequence),
                    "at" => ev.at.0,
                    "kind" => kind,
                    "summary" => &GString::from(summary.as_str()),
                    "future" => ev.at > state.at,
                }
            })
            .collect();
        let number = |v: Option<f64>| v.map_or_else(Variant::nil, |n| n.to_variant());
        let station_hour = interval.station_hour.map_or_else(Variant::nil, |hour| {
            vdict! {"end"=>hour.end.0,"rain_m"=>hour.rain_m.0}.to_variant()
        });
        let mut out = vdict! {"branch_id"=>&GString::from(f.branch_id.as_str()),"branch_name"=>&GString::from(f.branch_name.as_str()),"branch_color_idx"=>f.branch_color_idx as i64,"branches_json"=>&GString::from(f.branches_json.as_str()),"events"=>&events,"placed_buildings"=>&buildings,"stem_removals"=>&removals,"reference_manifest"=>&GString::from(f.reference_manifest.as_str()),"manifest"=>&GString::from(f.manifest.as_str()),"below_crowns"=>&below_crowns,"finest_optical_cell_m"=>&number(state.crown_light.as_ref().map(|s| s.finest_cell_width().0)),"optical_cell_m"=>&number(state.crown_light.as_ref().map(|s| s.coarsest_cell_width().0)),"light_midpoint"=>&state.crown_light.as_ref().map_or_else(Variant::nil,|s|s.midpoint.0.to_variant()),"carriage_occasions"=>state.seed_carriages.len() as i64,"seeds_carried"=>seeds_carried,"carried_outside"=>carried_outside,"animal_populations"=>&animals,"exposed_flowers"=>flowers,"estimated_flowers"=>estimated_flowers,"expected_fruits"=>expected_fruits,"remaining_leaf_litter"=>&number(leaves.map(|l|l.0)),"unresolved_leaf_c"=>&number(leaves.map(|l|l.1)),
        "stand"=>&stand,"weather_start"=>interval.start.0, "weather_end"=>interval.end.0, "interval_rain_m"=>interval.rain_m.0,
        "station_hour"=>&station_hour,
        "ppfd_timing"=>&GString::from(interval.ppfd_timing.label()),"direct_normal_ppfd"=>&number(interval.direct_normal_ppfd), "total_horizontal_ppfd"=>&number(interval.total_horizontal_ppfd), "diffuse_horizontal_ppfd"=>&number(interval.diffuse_horizontal_ppfd),
        "wind_east_m_s"=>interval.wind_east_m_s,"wind_north_m_s"=>interval.wind_north_m_s,
        "air_k"=>&number(interval.air.and_then(|a|a.dry_bulb_k)),"relative_humidity"=>&number(interval.air.and_then(|a|a.relative_humidity)),
        "vpd_pa"=>&number(e.vapour_pressure.map(|v|v.deficit_pa)),"global_shortwave_w_m2"=>&number(interval.global_shortwave_w_m2),
        "next_sequence"=>&f.next_sequence.map_or_else(Variant::nil,|n|i64::from(n).to_variant()),"at"=>f.at.0,"state_at"=>state.at.0,"tip"=>f.tip.0,"cycled_climatology"=>f.cycled_climatology,"managed"=>f.branch,"produced_seeds"=>state.seed_budget.produced as i64,"failed_seeds"=>state.seed_budget.failed as i64,"recruited"=>state.plants.iter().filter(|p|p.naturally_recruited).map(|p|i64::from(p.stems())).sum::<i64>(),"exported_seeds"=>state.seed_budget.exported as i64,"seed_export_mol_c"=>state.seed_budget.exported_mol_c,"seeds_to_inactive"=>state.seed_budget.to_inactive_land.as_ref().map_or(0,|e|e.count) as i64,"seeds_by_cell"=>&seed_cells,"seed_count"=>state.seed_lots.values().map(|lot|i64::from(lot.count)).sum::<i64>(),"hash"=>&GString::from(f.hash.as_str()),"plants"=>&plants,
        "mineral_n"=>&mineral,"residue_n"=>&residue,"ppfd"=>&ppfd,"water_m"=>&water,"soil_layers"=>&soil.to_variant(),"rain_m3"=>b.rain_m3,"irrigation_m3"=>b.irrigation_m3,
        "roof_runon"=>&number(b.roof_water.as_ref().map(|r|r.runon_m3)),"roof_export"=>&number(b.roof_water.as_ref().map(|r|r.exported_m3)),
        "surface_export"=>&b.surface_water.as_ref().map_or_else(Variant::nil, |s|s.unresolved_drydown_m3.to_variant()),"unadmitted_rain"=>b.surface_water.as_ref().map_or(0.,|s|s.unadmitted_rain_m3),"credited_uptake"=>b.surface_water.as_ref().map_or(0.,|s|s.drydown_covered_by_uptake_m3),"drainage_m3"=>b.drainage_m3,"uptake_m3"=>b.transpiration_m3,"assimilation"=>b.assimilation_mol_c,
        "respiration"=>b.respiration_mol_c,"harvest"=>b.harvest_mol_c,"imported"=>b.imported_mol_c,"sun_direction"=>Vector3::new(e.sun.east as f32,e.sun.up as f32,-e.sun.north as f32),"sunrise_cycle_fraction"=>&number(f.sunrise_cycle_fraction),
        "wind"=>Vector2::new(interval.wind_east_m_s as f32,interval.wind_north_m_s as f32),"rain_rate_m_s"=>e.rain_rate_m_s};
        out.set("active_topsoil_c_m2", &active_topsoil_c_m2);
        out.set("active_topsoil_n_m2", &active_topsoil_n_m2);
        out.set("effective_capacity_m", &effective_capacity_m);
        out.set("leached_mg_n", leached_mg_n);
        if let Some(gc) = &state.groundcover {
            let n = gc.biomass_mol_c.len();
            let cover: PackedFloat32Array = (0..n).map(|i| gc.cell_cover(i) as f32).collect();
            let height: PackedFloat32Array = (0..n).map(|i| gc.cell_height_m(i) as f32).collect();
            let mulch: PackedFloat32Array = (0..n).map(|i| gc.cell_mulch_cover(i) as f32).collect();
            out.set("groundcover_cover", &cover);
            out.set("groundcover_height_m", &height);
            out.set("groundcover_mulch", &mulch);
            out.set("groundcover_biomass_mol_c", gc.total_biomass_mol_c());
            out.set("groundcover_mulch_mol_c", gc.total_mulch_mol_c());
        }
        if let Some(ls) = &state.cohort_landscape {
            *self.session.last_landscape.borrow_mut() = Some(Arc::clone(ls));
            let n = ls.soil_water_m3().len();
            let area = ls.grid.cell_area_m2().max(1e-12);
            let mut biomass = Vec::with_capacity(n);
            let mut stems = Vec::with_capacity(n);
            let mut dom_species = Vec::with_capacity(n);
            let mut sec_species = Vec::with_capacity(n);
            let mut dom_share = Vec::with_capacity(n);
            let mut soil_water_m = Vec::with_capacity(n);
            let mut fuel = Vec::with_capacity(n);
            let mut max_age = Vec::with_capacity(n);
            let mut soil_cls = Vec::with_capacity(n);
            let sw = ls.soil_water_m3();
            let lit = ls.litter_mol_c();
            let dw = ls.dead_wood_mol_c();
            let cls = ls.cell_soil_class();
            let mut sp_totals: Vec<(i32, f64)> = Vec::with_capacity(8);
            for cell in 0..n {
                let mut cell_c = 0.0;
                let mut cell_stems: i64 = 0;
                let mut oldest: i32 = 0;
                sp_totals.clear();
                for c in ls.cell_cohorts(cell) {
                    let cc = c.total_carbon_mol_c();
                    cell_c += cc;
                    cell_stems += i64::from(c.stems);
                    let sp_id = i32::from(c.species);
                    if let Some(entry) = sp_totals.iter_mut().find(|(s, _)| *s == sp_id) {
                        entry.1 += cc;
                    } else {
                        sp_totals.push((sp_id, cc));
                    }
                    oldest = oldest.max(i32::from(c.age_years));
                }
                let mut best_sp: i32 = -1;
                let mut best_c = 0.0;
                let mut second_sp: i32 = -1;
                let mut second_c = 0.0;
                for &(sp_id, sc) in &sp_totals {
                    if sc > best_c {
                        second_sp = best_sp;
                        second_c = best_c;
                        best_sp = sp_id;
                        best_c = sc;
                    } else if sc > second_c {
                        second_sp = sp_id;
                        second_c = sc;
                    }
                }
                biomass.push(cell_c);
                stems.push(cell_stems);
                dom_species.push(best_sp);
                sec_species.push(second_sp);
                dom_share.push(if cell_c > 0.0 {
                    (best_c / cell_c) as f32
                } else {
                    1.0
                });
                soil_water_m.push(sw[cell] / area);
                fuel.push(lit[cell] + dw[cell]);
                max_age.push(oldest);
                soil_cls.push(i32::from(cls[cell]));
            }
            let mut sp_summaries = Array::<VarDictionary>::new();
            for s in &ls.species_summaries {
                sp_summaries.push(&vdict! {
                    "species_index" => i64::from(s.species_index),
                    "taxon" => &GString::from(s.taxon.as_str()),
                    "cohorts" => s.cohorts as i64,
                    "stems" => s.stems as i64,
                    "live_mol_c" => s.leaf_mol_c + s.wood_mol_c + s.root_mol_c + s.reserve_mol_c,
                    "wood_mol_c" => s.wood_mol_c,
                });
            }
            let process_json = serde_json::to_string(&state.process_states).unwrap_or_default();
            let totals = vdict! {
                "ticks_executed" => ls.ticks_executed as i64,
                "total_stems" => ls.total_stems as i64,
                "total_seedlings" => ls.total_seedlings as i64,
                "total_live_c" => ls.total_live_carbon_mol_c,
                "total_litter_c" => ls.total_litter_mol_c,
                "total_dead_wood_c" => ls.total_dead_wood_mol_c,
                "total_soil_water_m3" => ls.total_soil_water_m3,
                "species_summaries" => &sp_summaries,
                "process_states_json" => &GString::from(process_json.as_str()),
            };
            let biomass_arr: PackedFloat64Array = biomass.into_iter().collect();
            let stems_arr: PackedInt64Array = stems.into_iter().collect();
            let dom_arr: PackedInt32Array = dom_species.into_iter().collect();
            let sec_arr: PackedInt32Array = sec_species.into_iter().collect();
            let dom_share_arr: PackedFloat32Array = dom_share.into_iter().collect();
            let sw_arr: PackedFloat64Array = soil_water_m.into_iter().collect();
            let fuel_arr: PackedFloat64Array = fuel.into_iter().collect();
            let age_arr: PackedInt32Array = max_age.into_iter().collect();
            let cls_arr: PackedInt32Array = soil_cls.into_iter().collect();
            out.set("landscape_biomass_mol_c", &biomass_arr);
            out.set("landscape_stems", &stems_arr);
            out.set("landscape_dominant_species", &dom_arr);
            out.set("landscape_secondary_species", &sec_arr);
            out.set("landscape_dominant_share", &dom_share_arr);
            out.set("landscape_soil_water_m", &sw_arr);
            out.set("landscape_fuel_mol_c", &fuel_arr);
            out.set("landscape_max_age_yr", &age_arr);
            out.set("landscape_soil_class", &cls_arr);
            out.set("landscape_totals", &totals);
        } else {
            *self.session.last_landscape.borrow_mut() = None;
        }
        out
    }
}
