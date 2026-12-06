//! Stateful multi-branch EcoSim workspace backing `nature mcp`.
use super::scenario_builder::{ProjectCreateSpec, build_scenario};
use super::studio_client::StudioClient;
use ecosim::claim::{ClaimClass, labelled};
use ecosim::living::{
    Action, DEMO, Event, Form, LandscapeIntervention, PlanChange, Planting, PlantingRecord, Run,
    ScheduleRevision, SightlineTarget, StemFate,
};
use ecosim::{CellId, Metres, Tick};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub const BASELINE_ID: &str = "baseline";

pub struct BranchSlot {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub fork_at: Tick,
    pub paused: bool,
    pub run: Run,
}

pub struct McpWorkspace {
    pub project_name: String,
    pub source_bytes: Option<Vec<u8>>,
    pub branches: Vec<BranchSlot>,
    pub active_id: String,
    next_branch_num: u32,
    pub studio: Option<StudioClient>,
    pub protocol_version: String,
}

impl McpWorkspace {
    pub fn new(studio: Option<StudioClient>) -> Result<Self, String> {
        let run = Run::from_json(DEMO).map_err(|e| e.to_string())?;
        Ok(Self::from_run(
            "Demo Meadow".into(),
            Some(DEMO.to_vec()),
            run,
            studio,
        ))
    }

    fn from_run(
        project_name: String,
        source_bytes: Option<Vec<u8>>,
        run: Run,
        studio: Option<StudioClient>,
    ) -> Self {
        let start = run.garden().start();
        Self {
            project_name,
            source_bytes,
            branches: vec![BranchSlot {
                id: BASELINE_ID.to_string(),
                name: "Baseline".to_string(),
                parent_id: None,
                fork_at: start,
                paused: false,
                run,
            }],
            active_id: BASELINE_ID.to_string(),
            next_branch_num: 1,
            studio,
            protocol_version: super::DEFAULT_VERSION.to_string(),
        }
    }

    pub fn load_run(&mut self, name: String, source_bytes: Option<Vec<u8>>, run: Run) {
        let start = run.garden().start();
        self.project_name = name;
        self.source_bytes = source_bytes;
        self.branches = vec![BranchSlot {
            id: BASELINE_ID.to_string(),
            name: "Baseline".to_string(),
            parent_id: None,
            fork_at: start,
            paused: false,
            run,
        }];
        self.active_id = BASELINE_ID.to_string();
        self.next_branch_num = 1;
    }

    pub fn open_preset(&mut self, preset: &str) -> Result<Value, String> {
        let (name, bytes): (&str, &'static [u8]) = match preset.to_ascii_lowercase().as_str() {
            "demo" => ("Demo Plot", DEMO),
            "meadow" | "flight-meadow" => (
                "Restoration Meadow",
                include_bytes!("../../../../data/flight-meadow.json"),
            ),
            "courtyard" | "courtyard-july" => (
                "Urban Courtyard",
                include_bytes!("../../../../data/courtyard-july.json"),
            ),
            "layered" => (
                "Layered Soil Plot",
                include_bytes!("../../../../data/layered.json"),
            ),
            "mapped_forest" | "mapped-forest" => (
                "Mapped Forest",
                include_bytes!("../../../../data/mapped-forest.json"),
            ),
            "stand_classes" | "stand-classes" => (
                "Stand Size Classes",
                include_bytes!("../../../../data/stand-classes.json"),
            ),
            "tilted_poplars" | "tilted-poplars" => (
                "Tilted Poplars",
                include_bytes!("../../../../data/tilted-poplars.json"),
            ),
            _ => {
                return Err(format!(
                    "unknown preset `{preset}` (available: meadow, courtyard, layered, mapped_forest, stand_classes, tilted_poplars, demo)"
                ));
            }
        };
        let run = Run::from_json(bytes).map_err(|e| e.to_string())?;
        self.load_run(name.to_string(), Some(bytes.to_vec()), run);
        let warn = self.sync_project_to_studio_if_mirror();
        let mut out = self.inspect_site();
        if let Some(w) = warn {
            out["studio_sync_warning"] = Value::String(w);
        }
        Ok(out)
    }

    pub fn open_path(&mut self, path: &Path) -> Result<Value, String> {
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("archive"))
        {
            let run = Run::load(path).map_err(|e| e.to_string())?;
            self.load_run(label, None, run);
        } else {
            let bytes = std::fs::read(path).map_err(|e| format!("failed to read file: {e}"))?;
            let run = Run::from_json(&bytes).map_err(|e| e.to_string())?;
            self.load_run(label, Some(bytes), run);
        }
        let warn = self.sync_project_to_studio_if_mirror();
        let mut out = self.inspect_site();
        if let Some(w) = warn {
            out["studio_sync_warning"] = Value::String(w);
        }
        Ok(out)
    }

    pub fn create_project(&mut self, spec: &ProjectCreateSpec) -> Result<Value, String> {
        let mut built = build_scenario(spec)?;
        let run = Run::from_json(&built.bytes).map_err(|e| e.to_string())?;
        self.load_run(spec.name.clone(), Some(built.bytes), run);
        if let Some(w) = self.sync_project_to_studio_if_mirror() {
            built.summary["studio_sync_warning"] = Value::String(w);
        }
        Ok(built.summary)
    }

    pub fn save_project(&self, path: &Path, branch_id: Option<&str>) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if ext == "json" {
            let bytes = self
                .source_bytes
                .as_ref()
                .ok_or("active project was opened from an archive; save as `.archive` instead")?;
            std::fs::write(path, bytes).map_err(|e| e.to_string())?;
            Ok(json!({
                "saved": path.display().to_string(),
                "format": "scenario_json",
                "bytes": bytes.len(),
            }))
        } else {
            self.branches[idx]
                .run
                .save(path)
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "saved": path.display().to_string(),
                "format": "archive",
                "branch_id": self.branches[idx].id,
                "manifest_sha256": self.branches[idx].run.manifest_hash().unwrap_or_default(),
            }))
        }
    }

    fn sync_project_to_studio_if_mirror(&mut self) -> Option<String> {
        let start_at = self.active().run.state().at.0;
        let studio = self.studio.as_mut()?;
        if !studio.mirror_mode {
            return None;
        }
        let Some(bytes) = &self.source_bytes else {
            return Some(
                "opened `.archive` directly; mirror mode only pushes scenario JSON to Studio"
                    .to_string(),
            );
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Some("scenario JSON was not valid UTF-8 for Studio mirror".to_string());
        };
        studio
            .call(
                "studio_load_scenario",
                json!({
                    "name": self.project_name,
                    "scenario_json": text,
                    "start_at_utc": start_at,
                }),
            )
            .err()
    }

    pub fn find_idx(&self, key: &str) -> Option<usize> {
        self.branches
            .iter()
            .position(|b| b.id == key || b.name == key)
    }

    pub fn resolve_idx(&self, branch_id: Option<&str>) -> Result<usize, String> {
        match branch_id {
            Some(k) if !k.trim().is_empty() => self
                .find_idx(k.trim())
                .ok_or_else(|| format!("unknown branch `{k}`")),
            _ => self
                .find_idx(&self.active_id)
                .ok_or_else(|| "active branch missing".to_string()),
        }
    }

    pub fn active(&self) -> &BranchSlot {
        let idx = self.find_idx(&self.active_id).unwrap_or(0);
        &self.branches[idx]
    }

    fn completed_boundary(run: &Run, at: Tick) -> Result<Tick, String> {
        let start = run.garden().start();
        if !run.garden().covers(at) {
            return Err(format!(
                "timestamp {} is outside covered range [{}..{}]",
                at.0,
                start.0,
                run.garden().end_exclusive().0
            ));
        }
        Ok(Tick(at.0 - (at.0 - start.0) % run.step_seconds()))
    }

    fn has_children(&self, branch_id: &str) -> bool {
        self.branches
            .iter()
            .any(|b| b.parent_id.as_deref() == Some(branch_id))
    }

    /// Resolve a target tick from explicit `at_utc`, or relative delta, or current branch state time.
    pub fn resolve_target_tick(
        &self,
        branch_idx: usize,
        at_utc: Option<i64>,
        delta_hours: Option<f64>,
        delta_days: Option<f64>,
        delta_years: Option<f64>,
    ) -> Tick {
        let cur = self.branches[branch_idx].run.state().at.0;
        if let Some(t) = at_utc {
            return Tick(t);
        }
        let mut delta_s: f64 = 0.0;
        if let Some(h) = delta_hours {
            delta_s += h * 3600.0;
        }
        if let Some(d) = delta_days {
            delta_s += d * 86400.0;
        }
        if let Some(y) = delta_years {
            delta_s += y * 365.0 * 86400.0;
        }
        Tick(cur + delta_s.round() as i64)
    }

    pub fn sim_seek(
        &mut self,
        branch_id: Option<&str>,
        at_utc: Option<i64>,
        delta_hours: Option<f64>,
        delta_days: Option<f64>,
        delta_years: Option<f64>,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let raw_target =
            self.resolve_target_tick(idx, at_utc, delta_hours, delta_days, delta_years);
        let boundary = Self::completed_boundary(&self.branches[idx].run, raw_target)?;
        self.branches[idx]
            .run
            .seek(boundary)
            .map_err(|e| e.to_string())?;
        self.active_id = self.branches[idx].id.clone();
        let studio_warn = if let Some(studio) = &mut self.studio
            && studio.mirror_mode
        {
            studio
                .call("studio_seek", json!({ "at_utc": boundary.0 }))
                .err()
        } else {
            None
        };
        let mut out = self.inspect_site();
        if let Some(w) = studio_warn {
            out["studio_sync_warning"] = Value::String(w);
        }
        Ok(out)
    }

    pub fn branch_fork(
        &mut self,
        source_id: Option<&str>,
        at_utc: Option<i64>,
        name: Option<&str>,
        activate: bool,
    ) -> Result<Value, String> {
        let src_idx = self.resolve_idx(source_id)?;
        let target_at = at_utc
            .map(Tick)
            .unwrap_or_else(|| self.branches[src_idx].run.state().at);
        let fork_at = Self::completed_boundary(&self.branches[src_idx].run, target_at)?;
        let child_run = self.branches[src_idx]
            .run
            .fork(fork_at)
            .map_err(|e| e.to_string())?;
        let id = format!("b-{}", self.next_branch_num);
        self.next_branch_num += 1;
        let clean_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("Branch {}", self.next_branch_num - 1));
        let parent_id = self.branches[src_idx].id.clone();
        let manifest = child_run.manifest_hash().unwrap_or_default();
        self.branches.push(BranchSlot {
            id: id.clone(),
            name: clean_name.clone(),
            parent_id: Some(parent_id.clone()),
            fork_at,
            paused: false,
            run: child_run,
        });
        if activate {
            self.active_id = id.clone();
        }
        Ok(json!({
            "branch_id": id,
            "name": clean_name,
            "parent_id": parent_id,
            "fork_at_utc": fork_at.0,
            "manifest_sha256": manifest,
            "active_id": self.active_id,
        }))
    }

    pub fn branch_switch(&mut self, branch_id: &str, at_utc: Option<i64>) -> Result<Value, String> {
        let idx = self.resolve_idx(Some(branch_id))?;
        self.active_id = self.branches[idx].id.clone();
        if let Some(t) = at_utc {
            let boundary = Self::completed_boundary(&self.branches[idx].run, Tick(t))?;
            self.branches[idx]
                .run
                .seek(boundary)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.inspect_site())
    }

    pub fn branch_pause(&mut self, branch_id: &str, paused: bool) -> Result<Value, String> {
        if branch_id == "__all__" {
            for b in &mut self.branches {
                b.paused = paused;
            }
        } else {
            let idx = self.resolve_idx(Some(branch_id))?;
            self.branches[idx].paused = paused;
        }
        Ok(self.branch_list_json())
    }

    pub fn branch_rename(&mut self, branch_id: &str, new_name: &str) -> Result<Value, String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("new branch name must not be empty".into());
        }
        let idx = self.resolve_idx(Some(branch_id))?;
        if idx == 0 {
            return Err("cannot rename the baseline branch".into());
        }
        self.branches[idx].name = trimmed.chars().take(64).collect();
        Ok(self.branch_list_json())
    }

    pub fn branch_delete(
        &mut self,
        branch_id: &str,
        delete_subtree: bool,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(Some(branch_id))?;
        if idx == 0 {
            return Err("cannot delete the baseline branch".into());
        }
        let target_id = self.branches[idx].id.clone();
        let fallback_parent = self.branches[idx]
            .parent_id
            .clone()
            .unwrap_or_else(|| BASELINE_ID.to_string());
        let mut removed = HashSet::new();
        removed.insert(target_id.clone());
        if delete_subtree {
            let mut grew = true;
            while grew {
                grew = false;
                for b in &self.branches {
                    if !removed.contains(&b.id)
                        && b.parent_id.as_deref().is_some_and(|p| removed.contains(p))
                    {
                        removed.insert(b.id.clone());
                        grew = true;
                    }
                }
            }
        } else {
            for b in &mut self.branches {
                if b.parent_id.as_deref() == Some(target_id.as_str()) {
                    b.parent_id = Some(fallback_parent.clone());
                }
            }
        }
        self.branches.retain(|b| !removed.contains(&b.id));
        if removed.contains(&self.active_id) {
            self.active_id = if self.find_idx(&fallback_parent).is_some() {
                fallback_parent
            } else {
                BASELINE_ID.to_string()
            };
        }
        Ok(self.branch_list_json())
    }

    pub fn branch_run_parallel(
        &mut self,
        at_utc: Option<i64>,
        delta_hours: Option<f64>,
        delta_days: Option<f64>,
        delta_years: Option<f64>,
    ) -> Result<Value, String> {
        let active_idx = self.resolve_idx(None)?;
        let target =
            self.resolve_target_tick(active_idx, at_utc, delta_hours, delta_days, delta_years);

        let max_workers = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 8))
            .unwrap_or(2);
        let mut active_refs: Vec<&mut BranchSlot> =
            self.branches.iter_mut().filter(|b| !b.paused).collect();

        for batch in active_refs.chunks_mut(max_workers) {
            let results: Vec<Result<(), String>> = std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(batch.len());
                for entry in batch.iter_mut() {
                    let boundary_res = Self::completed_boundary(&entry.run, target);
                    handles.push(s.spawn(move || -> Result<(), String> {
                        let boundary = boundary_res?;
                        entry.run.seek(boundary).map_err(|e| e.to_string())?;
                        Ok(())
                    }));
                }
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err("parallel branch worker panicked".into()))
                    })
                    .collect()
            });
            for res in results {
                res?;
            }
        }
        Ok(self.branch_list_json())
    }

    pub fn branch_compare(
        &mut self,
        reference_id: Option<&str>,
        managed_id: Option<&str>,
        at_utc: Option<i64>,
    ) -> Result<Value, String> {
        let ref_idx = self.resolve_idx(reference_id.or(Some(BASELINE_ID)))?;
        let mgd_idx = match managed_id {
            Some(id) => self.resolve_idx(Some(id))?,
            None => {
                let act = self.resolve_idx(None)?;
                if act == ref_idx && self.branches.len() > 1 {
                    1
                } else {
                    act
                }
            }
        };
        if ref_idx == mgd_idx {
            return Err(
                "specify two distinct branches to compare (or fork a managed branch first)".into(),
            );
        }
        let target = at_utc
            .map(Tick)
            .unwrap_or_else(|| self.branches[mgd_idx].run.state().at);
        let boundary = Self::completed_boundary(&self.branches[ref_idx].run, target)?;
        let mut ref_copy = self.branches[ref_idx].run.clone();
        let mut mgd_copy = self.branches[mgd_idx].run.clone();
        ref_copy.seek(boundary).map_err(|e| e.to_string())?;
        mgd_copy.seek(boundary).map_err(|e| e.to_string())?;
        let report = ecosim::comparison::BranchComparison::new(&ref_copy, &mgd_copy)
            .map_err(|e| e.to_string())?
            .report()
            .map_err(|e| e.to_string())?;
        labelled(&report, ClaimClass::Computed).map_err(|e| e.to_string())
    }

    /// Apply one or more actions to a branch, auto-forking when targeting Baseline,
    /// when intervening earlier than a branch's simulated tip, or when a branch has children.
    pub fn apply_actions(
        &mut self,
        branch_id: Option<&str>,
        branch_name: Option<&str>,
        at_utc: Option<i64>,
        build_events: impl FnOnce(&Run, Tick, u32) -> Result<Vec<Event>, String>,
    ) -> Result<Value, String> {
        let src_idx = self.resolve_idx(branch_id)?;
        let desired_at = at_utc
            .map(Tick)
            .unwrap_or_else(|| self.branches[src_idx].run.state().at);
        let fork_at = Self::completed_boundary(&self.branches[src_idx].run, desired_at)?;
        let auto_fork = src_idx == 0
            || fork_at < self.branches[src_idx].run.tip()
            || self.has_children(&self.branches[src_idx].id);

        let mut working = self.branches[src_idx]
            .run
            .fork(fork_at)
            .map_err(|e| e.to_string())?;
        let next_seq = working.next_sequence().map_err(|e| e.to_string())?;
        let event_at = Tick(fork_at.0 + working.step_seconds());
        let events = build_events(&working, event_at, next_seq)?;
        if events.is_empty() {
            return Err("intervention generated zero valid events".into());
        }
        let n_events = events.len();
        working
            .schedule_many(events.clone())
            .map_err(|e| e.to_string())?;
        // Advance to the first scheduled event instant so immediate effects are visible
        // without unexpectedly fast-forwarding through multi-day recurring schedules.
        let observe_at = Tick(events.iter().map(|e| e.at.0).min().unwrap_or(event_at.0));
        if working.garden().covers(observe_at) {
            let b = Self::completed_boundary(&working, observe_at)?;
            working.seek(b).map_err(|e| e.to_string())?;
        }
        let target_branch_id = if auto_fork {
            let id = format!("b-{}", self.next_branch_num);
            self.next_branch_num += 1;
            let parent_id = self.branches[src_idx].id.clone();
            let clean_name = branch_name
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("Intervention {}", self.next_branch_num - 1));
            self.branches.push(BranchSlot {
                id: id.clone(),
                name: clean_name,
                parent_id: Some(parent_id),
                fork_at,
                paused: false,
                run: working,
            });
            self.active_id = id.clone();
            id
        } else {
            self.branches[src_idx].run = working;
            let id = self.branches[src_idx].id.clone();
            self.active_id = id.clone();
            id
        };

        // Mirror events to live Studio when mirror_mode is enabled.
        let studio_warn = if let Some(studio) = &mut self.studio
            && studio.mirror_mode
        {
            match serde_json::to_string(&events) {
                Ok(events_json) => studio
                    .call(
                        "studio_apply_plan",
                        json!({
                            "at_utc": fork_at.0,
                            "events_json": events_json,
                        }),
                    )
                    .err(),
                Err(e) => Some(format!("failed to serialize events for Studio mirror: {e}")),
            }
        } else {
            None
        };

        let idx = self.find_idx(&target_branch_id).unwrap_or(0);
        let st = self.branches[idx].run.state();
        let mut out = json!({
            "branch_id": target_branch_id,
            "branch_name": self.branches[idx].name,
            "auto_forked": auto_fork,
            "events_scheduled": n_events,
            "at_utc": st.at.0,
            "plant_count": st.plants.len(),
            "stored_carbon_mol": st.stored_carbon_mol(),
            "water_residual_m3": st.budget.water_residual_m3,
            "carbon_residual_mol_c": st.budget.carbon_residual_mol_c,
        });
        if let Some(w) = studio_warn {
            out["studio_sync_warning"] = Value::String(w);
        }
        Ok(out)
    }

    pub fn cancel_event(
        &mut self,
        branch_id: Option<&str>,
        at_utc: i64,
        sequence: u32,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        if idx == 0 {
            return Err("cannot revise events on baseline; specify a forked branch".into());
        }
        let target_tick = Tick(at_utc);
        let revision = ScheduleRevision::Cancel {
            sequence,
            scheduled_at: target_tick,
        };
        let cur_at = self.branches[idx].run.state().at;
        self.branches[idx]
            .run
            .apply_plan_interruptible(PlanChange::Revise(vec![revision]), || false)
            .map_err(|e| e.to_string())?;
        self.branches[idx]
            .run
            .seek(cur_at)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "cancelled": { "at_utc": at_utc, "sequence": sequence },
            "remaining_events": self.branches[idx].run.schedule_snapshot().len(),
        }))
    }

    /// Build Transplant events for `plant_add` (single, rows, grid, or nuclei).
    #[allow(clippy::too_many_arguments)]
    pub fn plant_add(
        &mut self,
        species_id: &str,
        positions: Vec<[f64; 2]>,
        height_m: Option<f64>,
        root_zone: Option<u32>,
        tag: Option<&str>,
        branch_id: Option<&str>,
        branch_name: Option<&str>,
        at_utc: Option<i64>,
    ) -> Result<Value, String> {
        let lib = ecosim::species_library::SpeciesLibrary::bundled().map_err(|e| e.to_string())?;
        let record = lib
            .get(species_id)
            .ok_or_else(|| {
                format!("unknown species_id `{species_id}`; call `species_search` first")
            })?
            .clone();
        let rule = record.allometric_rule();
        let target_h = height_m
            .unwrap_or(match record.form {
                Form::Tree => 2.0,
                Form::Palm => 1.8,
                Form::Shrub => 0.9,
                Form::Grass => 0.25,
                _ => 0.5,
            })
            .clamp(0.05, rule.max_height_m.max(1.0));
        let wood_c = rule.stem_wood_scale_mol_c
            * target_h.powf(1.0 / rule.biomechanical_height_exponent.max(0.25));
        let structural_mol_c = (wood_c * 1.35).clamp(0.02, 50_000.0);
        let reserve_mol_c = (structural_mol_c * 0.15).clamp(0.005, 5_000.0);
        let tag_str = tag.unwrap_or(&record.taxon).to_string();

        self.apply_actions(branch_id, branch_name, at_utc, |run, event_at, first_seq| {
            let grid = run.garden().grid();
            let max_e = f64::from(grid.columns) * grid.width_m.0;
            let max_n = f64::from(grid.rows) * grid.width_m.0;
            let matched_profile = run
                .leaf_profiles()
                .iter()
                .find(|p| p.form == record.form && p.taxon.eq_ignore_ascii_case(&record.taxon))
                .map(|p| p.id)
                .or_else(|| {
                    run.direct_leaf_profiles()
                        .iter()
                        .find(|p| {
                            p.form == record.form && p.taxon.eq_ignore_ascii_case(&record.taxon)
                        })
                        .map(|p| p.id)
                });
            let (resolved_zone, resolved_depth) = if run.physical_soil_axes().is_some() {
                let z = root_zone
                    .or_else(|| run.state().plants.iter().find_map(|p| p.root_zone))
                    .unwrap_or(0);
                (Some(z), None)
            } else if run.layer_bottoms_m().len() > 1 {
                let max_d = run.layer_bottoms_m().last().copied().unwrap_or(1.0).max(0.1);
                let def: f64 = match record.form {
                    Form::Tree => 1.2,
                    Form::Shrub => 0.75,
                    Form::Palm => 0.9,
                    Form::Grass => 0.30,
                    _ => 0.45,
                };
                (None, Some(def.min(max_d)))
            } else {
                (None, None)
            };
            let next_id_start = run.next_plant_id().map_err(|e| e.to_string())?.0;
            let mut events = Vec::new();
            for (i, [e, n]) in positions.iter().enumerate() {
                if *e < 0.0 || *e >= max_e || *n < 0.0 || *n >= max_n {
                    return Err(format!(
                        "position ({e:.2}, {n:.2}) is outside plot bounds [0..{max_e:.1}, 0..{max_n:.1}]"
                    ));
                }
                let pid = ecosim::uptake::PlantId(next_id_start + i as u32);
                events.push(Event {
                    at: event_at,
                    sequence: first_seq + i as u32,
                    action: Action::Transplant {
                        specimen: Box::new(Planting {
                            crown_survey: None,
                            woody_profile: None,
                            cohort: None,
                            leaf_profile: matched_profile,
                            root_zone: resolved_zone,
                            roots: None,
                            rooting_depth_m: resolved_depth,
                            id: pid,
                            form: record.form,
                            east_m: *e,
                            north_m: *n,
                            height_m: target_h,
                            structural_mol_c,
                            reserve_mol_c,
                        }),
                        record: Some(PlantingRecord {
                            source: format!("EcoSim MCP · species_library/{}", record.id),
                            tag: format!("{tag_str}-{}", pid.0),
                            taxon: Some(record.taxon.clone()),
                            measured_height_m: Some(target_h),
                        }),
                    },
                });
            }
            Ok(events)
        })
    }

    pub fn cells_in_radius(run: &Run, east_m: f64, north_m: f64, radius_m: f64) -> Vec<u32> {
        let grid = run.garden().grid();
        let w = grid.width_m.0;
        let r2 = radius_m.max(0.0).powi(2);
        let mut out = Vec::new();
        for row in 0..grid.rows {
            let cy = (f64::from(row) + 0.5) * w;
            for col in 0..grid.columns {
                let cx = (f64::from(col) + 0.5) * w;
                if (cx - east_m).powi(2) + (cy - north_m).powi(2) <= r2 {
                    out.push(row * grid.columns + col);
                }
            }
        }
        if out.is_empty()
            && let Some(cell) = grid.locate(Metres(east_m), Metres(north_m))
        {
            out.push(cell.0);
        }
        out
    }

    pub fn inspect_site(&self) -> Value {
        let entry = self.active();
        let run = &entry.run;
        let state = run.state();
        let garden = run.garden();
        let grid = garden.grid();
        let area_m2 =
            f64::from(grid.columns) * f64::from(grid.rows) * grid.width_m.0 * grid.width_m.0;
        let soil_water_m3 = state.total_soil_water_m3();
        let max_height_m = state
            .plants
            .iter()
            .map(|p| p.height_m)
            .fold(0.0_f64, f64::max);
        let total_leaf_m2: f64 = state.plants.iter().map(|p| p.leaf_area_m2).sum();
        let stressed_plants = state.plants.iter().filter(|p| p.unmet_m3 > 1e-6).count();
        let groundcover_pct = state.groundcover.as_ref().map(|gc| {
            let n = gc.biomass_mol_c.len().max(1);
            let sum: f64 = (0..n).map(|i| gc.cell_cover(i)).sum();
            (sum / n as f64) * 100.0
        });
        let landscape = state.cohort_landscape.as_ref().map(|ls| {
            let ls_area_ha =
                (ls.soil_water_m3().len() as f64 * ls.grid.cell_area_m2() / 10_000.0).max(1e-6);
            json!({
                "columns": ls.grid.columns,
                "rows": ls.grid.rows,
                "cell_m": ls.grid.width_m.0,
                "area_ha": ls_area_ha,
                "total_stems": ls.total_stems,
                "biomass_mg_c_ha": (ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / ls_area_ha,
                "fuel_mg_c_ha": ((ls.total_litter_mol_c + ls.total_dead_wood_mol_c) * 12.011 / 1.0e6) / ls_area_ha,
                "soil_water_mm": (ls.total_soil_water_m3 / (ls_area_ha * 10_000.0)) * 1000.0,
            })
        });
        let active_models: Vec<&str> = run.component_hashes().keys().copied().collect();

        json!({
            "project_name": self.project_name,
            "active_branch_id": entry.id,
            "active_branch_name": entry.name,
            "branch_count": self.branches.len(),
            "at_utc": state.at.0,
            "start_utc": garden.start().0,
            "end_exclusive_utc": garden.end_exclusive().0,
            "tip_utc": run.tip().0,
            "step_seconds": run.step_seconds(),
            "unbounded": garden.is_unbounded(),
            "cycled_climatology": garden.is_cycled_at(state.at),
            "site": {
                "latitude_deg": garden.site().latitude_deg,
                "longitude_deg": garden.site().longitude_deg,
            },
            "grid": {
                "columns": grid.columns,
                "rows": grid.rows,
                "width_m": grid.width_m.0,
                "extent_east_m": f64::from(grid.columns) * grid.width_m.0,
                "extent_north_m": f64::from(grid.rows) * grid.width_m.0,
                "area_m2": area_m2,
            },
            "plants_summary": {
                "count": state.plants.len(),
                "stressed_count": stressed_plants,
                "max_height_m": max_height_m,
                "total_leaf_area_m2": total_leaf_m2,
                "stored_carbon_mol_c": state.stored_carbon_mol(),
                "stored_carbon_kg_co2e": state.stored_carbon_mol() * 0.04401,
            },
            "soil_summary": {
                "total_water_m3": soil_water_m3,
                "mean_water_mm": (soil_water_m3 / area_m2.max(1e-6)) * 1000.0,
                "texture": run.soil_texture(),
                "layers": run.layer_bottoms_m().len().max(1),
            },
            "groundcover_pct": groundcover_pct,
            "cohort_landscape": landscape,
            "conservation": {
                "water_residual_m3": state.budget.water_residual_m3,
                "carbon_residual_mol_c": state.budget.carbon_residual_mol_c,
            },
            "scheduled_events_count": run.schedule_snapshot().len(),
            "active_models": active_models,
            "manifest_sha256": run.manifest_hash().unwrap_or_default(),
            "studio_connected": self.studio.is_some(),
        })
    }

    pub fn inspect_plants(
        &self,
        branch_id: Option<&str>,
        taxon_filter: Option<&str>,
        form_filter: Option<&str>,
        stressed_only: bool,
        plant_id: Option<u32>,
        limit: usize,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let run = &self.branches[idx].run;
        let state = run.state();
        let taxon_q = taxon_filter.map(str::to_ascii_lowercase);
        let form_q = form_filter.map(str::to_ascii_lowercase);

        let mut rows = Vec::new();
        for p in &state.plants {
            if let Some(pid) = plant_id
                && p.id.0 != pid
            {
                continue;
            }
            if stressed_only && p.unmet_m3 <= 1e-6 {
                continue;
            }
            let form_s = format!("{:?}", p.form).to_ascii_lowercase();
            if let Some(fq) = &form_q
                && !form_s.contains(fq)
            {
                continue;
            }
            let taxon = plant_taxon(run, p);
            if let Some(tq) = &taxon_q
                && !taxon.to_ascii_lowercase().contains(tq)
            {
                continue;
            }
            rows.push(json!({
                "id": p.id.0,
                "form": format!("{:?}", p.form),
                "taxon": taxon,
                "tag": p.planting_record.as_ref().map(|r| r.tag.as_str()),
                "east_m": p.east_m,
                "north_m": p.north_m,
                "height_m": p.height_m,
                "leaf_area_m2": p.leaf_area_m2,
                "structural_mol_c": p.structural_mol_c,
                "reserve_mol_c": p.reserve_mol_c,
                "water_received_m3": p.received_m3,
                "unmet_water_m3": p.unmet_m3,
                "rooting_depth_m": run.plant_rooting_depth_m(p),
            }));
            if rows.len() >= limit {
                break;
            }
        }
        Ok(json!({
            "branch_id": self.branches[idx].id,
            "at_utc": state.at.0,
            "total_plants": state.plants.len(),
            "returned": rows.len(),
            "plants": rows,
        }))
    }

    pub fn inspect_soil(
        &self,
        branch_id: Option<&str>,
        east_m: Option<f64>,
        north_m: Option<f64>,
        top_m: Option<f64>,
        bottom_m: Option<f64>,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let run = &self.branches[idx].run;
        let summary = run.site_soil_summary();
        let (top_c, top_n) = run.surface_active_topsoil_m2();
        let eff_cap = run.effective_surface_capacity_m();
        let mean_c = if top_c.is_empty() {
            None
        } else {
            Some(top_c.iter().sum::<f64>() / top_c.len() as f64)
        };
        let mean_n = if top_n.is_empty() {
            None
        } else {
            Some(top_n.iter().sum::<f64>() / top_n.len() as f64)
        };
        let mean_eff_cap = if eff_cap.is_empty() {
            None
        } else {
            Some(eff_cap.iter().sum::<f64>() / eff_cap.len() as f64)
        };
        let sample = if let (Some(e), Some(n)) = (east_m, north_m) {
            let t = top_m.unwrap_or(0.0);
            let b = bottom_m.unwrap_or(0.30);
            run.soil_water_snapshot()
                .soil_sample(Metres(e), Metres(n), Metres(t), Metres(b))
                .ok()
                .and_then(|s| serde_json::to_value(&s).ok())
        } else {
            None
        };
        Ok(json!({
            "branch_id": self.branches[idx].id,
            "at_utc": run.state().at.0,
            "texture": summary.texture,
            "source": summary.source,
            "layers": summary.layer_mean_capacity_mm.len(),
            "layer_mean_capacity_mm": summary.layer_mean_capacity_mm,
            "mean_capacity_mm": summary.mean_capacity_mm,
            "mean_plant_available_mm": summary.mean_plant_available_mm,
            "total_depth_m": summary.total_depth_m,
            "mean_active_topsoil_mol_c_m2": mean_c,
            "mean_active_topsoil_mg_n_m2": mean_n,
            "mean_effective_surface_capacity_m": mean_eff_cap,
            "point_sample": sample,
        }))
    }

    pub fn get_budgets(
        &mut self,
        branch_id: Option<&str>,
        start_utc: Option<i64>,
        end_utc: Option<i64>,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let run = &self.branches[idx].run;
        let state = run.state();
        let b = &state.budget;
        let interval = if let (Some(s), Some(e)) = (start_utc, end_utc) {
            let mut copy = run.clone();
            let sb = Self::completed_boundary(&copy, Tick(s))?;
            let eb = Self::completed_boundary(&copy, Tick(e))?;
            copy.seek(eb).map_err(|err| err.to_string())?;
            Some(
                copy.interval_balance(sb, eb)
                    .map_err(|err| err.to_string())?,
            )
        } else {
            None
        };
        let raw = json!({
            "branch_id": self.branches[idx].id,
            "at_utc": state.at.0,
            "water_m3": {
                "rain_m3": b.rain_m3,
                "irrigation_m3": b.irrigation_m3,
                "transpiration_m3": b.transpiration_m3,
                "soil_evaporation_m3": b.soil_evaporation_m3,
                "drainage_m3": b.drainage_m3,
                "soil_storage_m3": state.total_soil_water_m3(),
                "water_residual_m3": b.water_residual_m3,
            },
            "carbon_mol_c": {
                "assimilation_mol_c": b.assimilation_mol_c,
                "respiration_mol_c": b.respiration_mol_c,
                "stored_carbon_mol_c": state.stored_carbon_mol(),
                "carbon_residual_mol_c": b.carbon_residual_mol_c,
            },
            "interval_balance": interval,
        });
        labelled(&raw, ClaimClass::Computed).map_err(|e| e.to_string())
    }

    pub fn analyze_sightline(
        &self,
        branch_id: Option<&str>,
        observer: [f64; 3],
        target_center: [f64; 3],
        target_width_m: f64,
        target_height_m: f64,
        extinction_k: f64,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let dx = target_center[0] - observer[0];
        let dy = target_center[1] - observer[1];
        let horiz = dx.hypot(dy).max(1e-6);
        let right_axis = [dy / horiz, -dx / horiz, 0.0];
        let target = SightlineTarget {
            eye_enu_m: observer,
            target_center_enu_m: target_center,
            target_right_axis: right_axis,
            target_up_axis: [0.0, 0.0, 1.0],
            width_m: target_width_m.max(0.1),
            height_m: target_height_m.max(0.1),
            samples_u: 5,
            samples_v: 5,
            include_plants: true,
            omit_plants: Vec::new(),
            extinction: extinction_k.max(0.05),
        };
        let report = self.branches[idx]
            .run
            .target_visibility(&target, || false)
            .map_err(|e| e.to_string())?;
        labelled(&report, ClaimClass::Computed).map_err(|e| e.to_string())
    }

    pub fn probe_microclimate(
        &self,
        branch_id: Option<&str>,
        east_m: f64,
        north_m: f64,
        height_m: f64,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let run = &self.branches[idx].run;
        let pt = [Metres(east_m), Metres(north_m), Metres(height_m.max(0.0))];
        let sky = run
            .site_sky_view(pt, 36, 9, || false)
            .map_err(|e| e.to_string())?;
        let profile = if run.has_crown_light_grid() && run.garden().covers_open(run.state().at) {
            run.crown_profile(
                Metres(east_m),
                Metres(north_m),
                &[Metres(0.0), Metres(1.5), Metres(3.0), Metres(6.0)],
            )
            .ok()
        } else {
            None
        };
        Ok(json!({
            "branch_id": self.branches[idx].id,
            "at_utc": run.state().at.0,
            "point_enu_m": [east_m, north_m, height_m],
            "sky_view": sky,
            "crown_profile": profile,
        }))
    }

    pub fn climate_summary(&self) -> Result<Value, String> {
        let garden = self.branches[0].run.garden();
        let start = garden.start();
        let end = garden.end_exclusive();
        let span = (end.0 - start.0).max(1) as usize;
        let bins = span.min(12);
        let rose = garden.wind_rose(start, end).map_err(|e| e.to_string())?;
        let timeline = garden
            .weather_timeline(start, end, bins)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "site": {
                "latitude_deg": garden.site().latitude_deg,
                "longitude_deg": garden.site().longitude_deg,
            },
            "start_utc": start.0,
            "end_exclusive_utc": end.0,
            "wind_rose": rose,
            "weather_timeline": timeline,
        }))
    }

    pub fn export_csv(
        &self,
        branch_id: Option<&str>,
        out_path: Option<&str>,
    ) -> Result<Value, String> {
        let idx = self.resolve_idx(branch_id)?;
        let mut buf = Vec::new();
        self.branches[idx]
            .run
            .export_history(&mut buf, || false)
            .map_err(|e| e.to_string())?;
        let csv_text = String::from_utf8(buf).map_err(|e| e.to_string())?;
        let line_count = csv_text.lines().count();
        if let Some(p) = out_path {
            std::fs::write(p, &csv_text).map_err(|e| e.to_string())?;
            Ok(json!({
                "branch_id": self.branches[idx].id,
                "written_to": p,
                "lines": line_count,
            }))
        } else {
            Ok(json!({
                "branch_id": self.branches[idx].id,
                "lines": line_count,
                "csv": csv_text,
            }))
        }
    }

    pub fn export_report(&self, out_path: Option<&str>) -> Result<Value, String> {
        let active = self.active();
        let state = active.run.state();
        let grid = active.run.garden().grid();
        let area_m2 =
            f64::from(grid.columns) * f64::from(grid.rows) * grid.width_m.0 * grid.width_m.0;

        let mut species_counts: BTreeMap<String, (usize, f64)> = BTreeMap::new();
        for p in &state.plants {
            let tx = plant_taxon(&active.run, p);
            let label = if tx.is_empty() {
                format!("{:?}", p.form)
            } else {
                tx.to_string()
            };
            let e = species_counts.entry(label).or_insert((0, 0.0));
            e.0 += 1;
            e.1 += p.height_m;
        }

        let mut md = String::new();
        md.push_str(&format!(
            "# EcoSim Ecological Report — {}\n\n",
            self.project_name
        ));
        if let Some(ls) = &state.cohort_landscape {
            let ls_area_m2 = (ls.soil_water_m3().len() as f64 * ls.grid.cell_area_m2()).max(1e-6);
            let ls_area_ha = ls_area_m2 / 10_000.0;
            let live_mg_c_ha = (ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / ls_area_ha;
            let fuel_mg_c_ha =
                ((ls.total_litter_mol_c + ls.total_dead_wood_mol_c) * 12.011 / 1.0e6) / ls_area_ha;
            md.push_str(&format!(
                "- **Active Branch:** `{}` ({})\n\
                 - **Scale:** Cohort Landscape\n\
                 - **Timestamp (UTC):** `{}`\n\
                 - **Landscape Grid:** {} × {} cells ({:.1} m/cell, {:.1} ha)\n\
                 - **Total Live Stems:** {}\n\
                 - **Live Forest Biomass:** {:.2} Mg C/ha ({:.2} t CO₂e/ha)\n\
                 - **Litter & Dead Wood Fuel:** {:.2} Mg C/ha\n\
                 - **Landscape Soil Water:** {:.1} mm\n\
                 - **Conservation Residuals:** water `{:.2e} m³`, carbon `{:.2e} mol C`\n\n",
                active.id,
                active.name,
                state.at.0,
                ls.grid.columns,
                ls.grid.rows,
                ls.grid.width_m.0,
                ls_area_ha,
                ls.total_stems,
                live_mg_c_ha,
                live_mg_c_ha * (44.01 / 12.011),
                fuel_mg_c_ha,
                (ls.total_soil_water_m3 / ls_area_m2) * 1000.0,
                state.budget.water_residual_m3,
                state.budget.carbon_residual_mol_c,
            ));
            if let Some(cfg) = active.run.cohort_landscape_config() {
                let mut sp_totals: BTreeMap<usize, (u64, f64)> = BTreeMap::new();
                for cell in 0..ls.soil_water_m3().len() {
                    for c in ls.cell_cohorts(cell) {
                        let e = sp_totals.entry(usize::from(c.species)).or_insert((0, 0.0));
                        e.0 += u64::from(c.stems);
                        e.1 += c.total_carbon_mol_c();
                    }
                }
                md.push_str("## Forest Cohort Inventory\n\n");
                md.push_str("| Species | Total Stems | Live Carbon (Mg C/ha) |\n|---|---:|---:|\n");
                for (sp_idx, (stems, mol_c)) in sp_totals {
                    let taxon = cfg
                        .species
                        .get(sp_idx)
                        .map(|s| s.taxon.as_str())
                        .unwrap_or("Unknown");
                    md.push_str(&format!(
                        "| {taxon} | {stems} | {:.2} |\n",
                        (mol_c * 12.011 / 1.0e6) / ls_area_ha
                    ));
                }
                md.push('\n');
            }
        } else {
            md.push_str(&format!(
                "- **Active Branch:** `{}` ({})\n\
                 - **Timestamp (UTC):** `{}`\n\
                 - **Grid:** {} × {} cells ({:.1} m/cell, {:.2} ha / {:.0} m²)\n\
                 - **Stored Plant Carbon:** {:.3} mol C ({:.2} kg CO₂e)\n\
                 - **Soil Water Storage:** {:.3} m³ ({:.1} mm)\n\
                 - **Conservation Residuals:** water `{:.2e} m³`, carbon `{:.2e} mol C`\n\n",
                active.id,
                active.name,
                state.at.0,
                grid.columns,
                grid.rows,
                grid.width_m.0,
                area_m2 / 10_000.0,
                area_m2,
                state.stored_carbon_mol(),
                state.stored_carbon_mol() * 0.04401,
                state.total_soil_water_m3(),
                (state.total_soil_water_m3() / area_m2.max(1e-6)) * 1000.0,
                state.budget.water_residual_m3,
                state.budget.carbon_residual_mol_c,
            ));

            md.push_str("## Planting Inventory & Bill of Materials\n\n");
            if species_counts.is_empty() {
                md.push_str("_No individual plants present on this branch._\n\n");
            } else {
                md.push_str("| Taxon / Form | Count | Mean Height (m) |\n|---|---:|---:|\n");
                for (name, (cnt, sum_h)) in &species_counts {
                    md.push_str(&format!(
                        "| {name} | {cnt} | {:.2} |\n",
                        sum_h / *cnt as f64
                    ));
                }
                md.push('\n');
            }
        }

        if self.branches.len() > 1 {
            md.push_str("## Parallel Scenario Branches\n\n");
            md.push_str("| Branch | Name | Tip (UTC) | Plants | Carbon (mol C) | Soil Water (m³) |\n|---|---|---:|---:|---:|---:|\n");
            for b in &self.branches {
                let s = b.run.state();
                md.push_str(&format!(
                    "| `{}` | {} | {} | {} | {:.2} | {:.3} |\n",
                    b.id,
                    b.name,
                    b.run.tip().0,
                    s.plants.len(),
                    s.stored_carbon_mol(),
                    s.total_soil_water_m3()
                ));
            }
            md.push('\n');
        }

        if let Some(p) = out_path {
            std::fs::write(p, &md).map_err(|e| e.to_string())?;
            Ok(json!({ "written_to": p, "bytes": md.len(), "markdown": md }))
        } else {
            Ok(json!({ "markdown": md }))
        }
    }

    pub fn branch_list_json(&self) -> Value {
        let items: Vec<Value> = self
            .branches
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let st = b.run.state();
                json!({
                    "id": b.id,
                    "name": b.name,
                    "is_baseline": i == 0,
                    "parent_id": b.parent_id,
                    "fork_at_utc": b.fork_at.0,
                    "current_at_utc": st.at.0,
                    "tip_utc": b.run.tip().0,
                    "paused": b.paused,
                    "scheduled_events": b.run.schedule_snapshot().len(),
                    "manifest_sha256": b.run.manifest_hash().unwrap_or_default(),
                    "kpi": {
                        "plant_count": st.plants.len(),
                        "stored_carbon_mol_c": st.stored_carbon_mol(),
                        "soil_water_m3": st.total_soil_water_m3(),
                        "max_height_m": st.plants.iter().map(|p| p.height_m).fold(0.0_f64, f64::max),
                        "water_residual_m3": st.budget.water_residual_m3,
                        "carbon_residual_mol_c": st.budget.carbon_residual_mol_c,
                    }
                })
            })
            .collect();
        json!({
            "project_name": self.project_name,
            "active_id": self.active_id,
            "branches": items,
        })
    }

    pub fn studio_status_json(&mut self) -> Value {
        let Some(client) = &mut self.studio else {
            return json!({
                "connected": false,
                "message": "Not attached to EcoSim Desktop Studio. Call `studio_connect` after enabling Settings -> Controls & Agent -> Enable local Agent Bridge (MCP)."
            });
        };
        match client.call("studio_status", json!({})) {
            Ok(live) => json!({
                "connected": true,
                "mirror_mode": client.mirror_mode,
                "session_file": client.session_path.display().to_string(),
                "transport": client.info.transport,
                "pid": client.info.pid,
                "live": live,
            }),
            Err(e) => json!({
                "connected": false,
                "error": e,
            }),
        }
    }

    pub fn parse_form(raw: &str) -> Result<Form, String> {
        match raw.to_ascii_lowercase().as_str() {
            "tree" => Ok(Form::Tree),
            "shrub" => Ok(Form::Shrub),
            "palm" => Ok(Form::Palm),
            "grass" => Ok(Form::Grass),
            "bean" => Ok(Form::Bean),
            "sunflower" => Ok(Form::Sunflower),
            "sensitive" => Ok(Form::Sensitive),
            _ => Err(format!(
                "unknown plant form `{raw}` (expected tree, shrub, palm, grass, bean, sunflower, or sensitive)"
            )),
        }
    }

    pub fn parse_landscape_intervention(args: &Value) -> Result<LandscapeIntervention, String> {
        let kind = args.get("kind").and_then(Value::as_str).ok_or(
            "missing `kind` (selective_thin | enrich_plant | cut_firebreak | prescribed_burn)",
        )?;
        match kind.to_ascii_lowercase().as_str() {
            "selective_thin" | "thin" => Ok(LandscapeIntervention::SelectiveThin {
                removal_fraction: args
                    .get("removal_fraction")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.35),
                wood_export_fraction: args
                    .get("wood_export_fraction")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.75),
            }),
            "enrich_plant" | "enrich" => Ok(LandscapeIntervention::EnrichPlant {
                species: args
                    .get("species_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u16,
                stems_per_cell: args
                    .get("stems_per_cell")
                    .and_then(Value::as_u64)
                    .unwrap_or(120) as u32,
                age_years: args.get("age_years").and_then(Value::as_u64).unwrap_or(10) as u16,
            }),
            "cut_firebreak" | "firebreak" => Ok(LandscapeIntervention::CutFirebreak),
            "prescribed_burn" | "burn" => Ok(LandscapeIntervention::PrescribedBurn {
                severity: args
                    .get("severity")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 3) as u8,
            }),
            _ => Err(format!("unknown landscape intervention kind `{kind}`")),
        }
    }

    pub fn parse_stem_fate(raw: Option<&str>) -> Result<StemFate, String> {
        match raw
            .unwrap_or("remove_off_site")
            .to_ascii_lowercase()
            .as_str()
        {
            "remove_off_site" | "remove" | "export" => Ok(StemFate::ExportWholePlants),
            "leave_on_site" | "leave" => Ok(StemFate::LeaveOnSite),
            other => Err(format!(
                "unknown stem fate `{other}` (expected remove_off_site or leave_on_site)"
            )),
        }
    }

    pub fn resolve_cells_arg(run: &Run, args: &Value) -> Result<Vec<u32>, String> {
        if let Some(arr) = args.get("cells").and_then(Value::as_array) {
            let mut out = Vec::with_capacity(arr.len());
            for v in arr {
                let c = v
                    .as_u64()
                    .ok_or("cells entries must be non-negative integers")?;
                out.push(c as u32);
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
        if let (Some(e), Some(n)) = (
            args.get("east_m").and_then(Value::as_f64),
            args.get("north_m").and_then(Value::as_f64),
        ) {
            let r = args.get("radius_m").and_then(Value::as_f64).unwrap_or(2.5);
            return Ok(Self::cells_in_radius(run, e, n, r));
        }
        if args
            .get("all_cells")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let g = run.garden().grid();
            return Ok((0..g.columns * g.rows).collect());
        }
        Err(
            "specify `cells`, (`east_m`, `north_m`, optional `radius_m`), or `all_cells: true`"
                .into(),
        )
    }

    pub fn resolve_cell_single(run: &Run, args: &Value) -> Result<CellId, String> {
        if let Some(c) = args.get("cell").and_then(Value::as_u64) {
            return Ok(CellId(c as u32));
        }
        if let (Some(e), Some(n)) = (
            args.get("east_m").and_then(Value::as_f64),
            args.get("north_m").and_then(Value::as_f64),
        ) {
            return run
                .garden()
                .grid()
                .locate(Metres(e), Metres(n))
                .ok_or_else(|| format!("point ({e}, {n}) is outside the plot grid"));
        }
        Err("specify `cell` or (`east_m`, `north_m`)".into())
    }
}

fn plant_taxon<'a>(run: &'a Run, p: &'a ecosim::living::Plant) -> &'a str {
    if let Some(tx) = p.planting_record.as_ref().and_then(|r| r.taxon.as_deref()) {
        return tx;
    }
    if let Some(pid) = p.leaf_profile {
        if let Some(lp) = run.leaf_profiles().iter().find(|lp| lp.id == pid) {
            return lp.taxon.as_str();
        }
        if let Some(dp) = run.direct_leaf_profiles().iter().find(|dp| dp.id == pid) {
            return dp.taxon.as_str();
        }
    }
    ""
}
