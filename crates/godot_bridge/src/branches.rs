use crate::{completed_boundary, describe_event};
use ecosim::Tick;
use ecosim::living::Run;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(crate) const BASELINE_ID: &str = "baseline";

pub(crate) struct BranchEntry {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub fork_at: Tick,
    pub color_idx: usize,
    pub paused: bool,
    pub run: Run,
}

pub(crate) struct BranchStore {
    pub branches: Vec<BranchEntry>,
    pub active_id: String,
    pub last_managed_id: Option<String>,
    next_id: u32,
    next_color: usize,
    total_area_m2: f64,
}

impl BranchStore {
    pub(crate) fn new(baseline: Run, total_area_m2: f64) -> Self {
        let origin = baseline.garden().start();
        Self {
            branches: vec![BranchEntry {
                id: BASELINE_ID.to_owned(),
                name: "Baseline".to_owned(),
                parent_id: None,
                fork_at: origin,
                color_idx: 0,
                paused: false,
                run: baseline,
            }],
            active_id: BASELINE_ID.to_owned(),
            last_managed_id: None,
            next_id: 1,
            next_color: 1,
            total_area_m2: total_area_m2.max(1e-6),
        }
    }

    pub(crate) fn baseline(&self) -> &BranchEntry {
        &self.branches[0]
    }

    pub(crate) fn baseline_mut(&mut self) -> &mut BranchEntry {
        &mut self.branches[0]
    }

    pub(crate) fn find_idx(&self, key: &str) -> Option<usize> {
        if key.is_empty() {
            return None;
        }
        if let Some(pos) = self.branches.iter().position(|b| b.id == key) {
            return Some(pos);
        }
        self.branches
            .iter()
            .position(|b| b.run.manifest_hash().ok().as_deref() == Some(key))
    }

    pub(crate) fn resolve_idx(&self, branch_id: Option<&str>, managed: bool) -> Option<usize> {
        if let Some(key) = branch_id
            && !key.is_empty()
        {
            return self.find_idx(key);
        }
        if !managed {
            return Some(0);
        }
        if self.active_id != BASELINE_ID
            && let Some(idx) = self.find_idx(&self.active_id)
        {
            return Some(idx);
        }
        self.last_managed_id
            .as_deref()
            .and_then(|id| self.find_idx(id))
    }

    pub(crate) fn active_idx(&self) -> usize {
        self.find_idx(&self.active_id).unwrap_or(0)
    }

    pub(crate) fn has_children(&self, branch_id: &str) -> bool {
        self.branches
            .iter()
            .any(|b| b.parent_id.as_deref() == Some(branch_id))
    }

    /// Auto-fork when intervening on Baseline, when intervening earlier than a branch's
    /// simulated tip, or when a branch already has child branches forked off it.
    pub(crate) fn should_auto_fork(&self, source_idx: usize, fork_at: Tick) -> bool {
        source_idx == 0
            || fork_at < self.branches[source_idx].run.tip()
            || self.has_children(&self.branches[source_idx].id)
    }

    pub(crate) fn alloc_child_id(&mut self) -> (String, usize) {
        let id = format!("b-{}", self.next_id);
        self.next_id += 1;
        let color = self.next_color;
        self.next_color += 1;
        (id, color)
    }

    pub(crate) fn insert_child(
        &mut self,
        parent_id: String,
        fork_at: Tick,
        name: String,
        run: Run,
        activate: bool,
    ) -> String {
        let (id, color_idx) = self.alloc_child_id();
        let clean_name = if name.trim().is_empty() {
            format!("Branch {}", self.next_id - 1)
        } else {
            name.trim().to_owned()
        };
        self.branches.push(BranchEntry {
            id: id.clone(),
            name: clean_name,
            parent_id: Some(parent_id),
            fork_at,
            color_idx,
            paused: false,
            run,
        });
        if activate {
            self.active_id = id.clone();
            self.last_managed_id = Some(id.clone());
        }
        id
    }

    pub(crate) fn activate_idx(&mut self, idx: usize) {
        let id = self.branches[idx].id.clone();
        self.active_id = id.clone();
        if idx != 0 {
            self.last_managed_id = Some(id);
        }
    }

    pub(crate) fn set_paused(&mut self, branch_id: &str, paused: bool) -> bool {
        if branch_id == "__all__" {
            for b in &mut self.branches {
                b.paused = paused;
            }
            return true;
        }
        if let Some(idx) = self.find_idx(branch_id) {
            self.branches[idx].paused = paused;
            return true;
        }
        false
    }

    pub(crate) fn rename(&mut self, branch_id: &str, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(idx) = self.find_idx(branch_id)
            && idx != 0
        {
            self.branches[idx].name = trimmed.chars().take(64).collect();
            return true;
        }
        false
    }

    /// Delete a non-baseline branch (either reparenting direct children or removing its subtree).
    /// Returns `true` if the active branch was removed and switched to a surviving parent.
    pub(crate) fn delete(&mut self, branch_id: &str, delete_subtree: bool) -> ecosim::Result<bool> {
        let Some(idx) = self.find_idx(branch_id) else {
            return Err(ecosim::Error::Invalid("unknown branch"));
        };
        if idx == 0 {
            return Err(ecosim::Error::Invalid("cannot delete baseline branch"));
        }
        let target_id = self.branches[idx].id.clone();
        let fallback_parent = self.branches[idx]
            .parent_id
            .clone()
            .unwrap_or_else(|| BASELINE_ID.to_owned());

        let mut removed_ids = HashSet::new();
        removed_ids.insert(target_id.clone());
        if delete_subtree {
            let mut grew = true;
            while grew {
                grew = false;
                for b in &self.branches {
                    if !removed_ids.contains(&b.id)
                        && b.parent_id
                            .as_deref()
                            .is_some_and(|p| removed_ids.contains(p))
                    {
                        removed_ids.insert(b.id.clone());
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

        let active_was_removed = removed_ids.contains(&self.active_id);
        self.branches.retain(|b| !removed_ids.contains(&b.id));
        if active_was_removed {
            let next_active = if self.find_idx(&fallback_parent).is_some() {
                fallback_parent
            } else {
                BASELINE_ID.to_owned()
            };
            self.active_id = next_active;
        }
        if self
            .last_managed_id
            .as_deref()
            .is_some_and(|id| removed_ids.contains(id) || self.find_idx(id).is_none())
        {
            self.last_managed_id = self.branches.get(1).map(|b| b.id.clone());
        }
        Ok(active_was_removed)
    }

    /// Advance all unpaused branches in parallel up to `target_at`, emitting live progress
    /// snapshots after each synchronized chunk so the UI updates smoothly.
    pub(crate) fn advance_parallel(
        &mut self,
        target_at: Tick,
        step_chunk_seconds: i64,
        cancelled: &(impl Fn() -> bool + Sync),
        mut on_progress: impl FnMut(String),
    ) -> ecosim::Result<()> {
        let mut min_start = target_at.0;
        let mut any_work = false;
        for b in &self.branches {
            if b.paused {
                continue;
            }
            let boundary = completed_boundary(&b.run, target_at)?;
            if b.run.state().at < boundary || b.run.tip() < boundary {
                min_start = min_start.min(b.run.state().at.0);
                any_work = true;
            }
        }
        if !any_work {
            return Ok(());
        }

        let max_workers = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1).clamp(1, 8))
            .unwrap_or(2);

        let chunk_span = if step_chunk_seconds > 0 {
            step_chunk_seconds
        } else {
            (target_at.0 - min_start).max(1)
        };

        let mut cursor = min_start;
        while cursor < target_at.0 {
            if cancelled() {
                return Err(ecosim::Error::Cancelled);
            }
            let next_tick = Tick((cursor + chunk_span).min(target_at.0));
            let mut active_refs: Vec<&mut BranchEntry> =
                self.branches.iter_mut().filter(|b| !b.paused).collect();

            let mut first_err: Option<ecosim::Error> = None;
            for batch in active_refs.chunks_mut(max_workers) {
                let results: Vec<ecosim::Result<()>> = std::thread::scope(|s| {
                    let mut handles = Vec::with_capacity(batch.len());
                    for entry in batch.iter_mut() {
                        let target_for_branch = completed_boundary(&entry.run, next_tick);
                        handles.push(s.spawn(move || -> ecosim::Result<()> {
                            let boundary = target_for_branch?;
                            if entry.run.state().at < boundary || entry.run.tip() < boundary {
                                entry.run.seek_interruptible(boundary, cancelled)?;
                            }
                            Ok(())
                        }));
                    }
                    handles
                        .into_iter()
                        .map(|h| {
                            h.join()
                                .unwrap_or(Err(ecosim::Error::Invalid("branch worker panicked")))
                        })
                        .collect()
                });
                for res in results {
                    if let Err(e) = res
                        && first_err.is_none()
                    {
                        first_err = Some(e);
                    }
                }
                if first_err.is_some() {
                    break;
                }
            }
            if let Some(err) = first_err {
                return Err(err);
            }
            cursor = next_tick.0;
            if cursor < target_at.0 {
                on_progress(self.snapshot_json(next_tick));
            }
        }
        Ok(())
    }

    /// Evaluate every branch whose simulated tip covers `at` in parallel so the comparison
    /// strip reflects exact apples-to-apples KPIs at the shared playhead.
    pub(crate) fn align_simulated_branches_at(
        &mut self,
        at: Tick,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> ecosim::Result<()> {
        let max_workers = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1).clamp(1, 8))
            .unwrap_or(2);
        let mut refs: Vec<&mut BranchEntry> = self
            .branches
            .iter_mut()
            .filter(|b| {
                completed_boundary(&b.run, at)
                    .is_ok_and(|boundary| boundary <= b.run.tip() && b.run.state().at != boundary)
            })
            .collect();
        for batch in refs.chunks_mut(max_workers) {
            let results: Vec<ecosim::Result<()>> = std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(batch.len());
                for entry in batch.iter_mut() {
                    let boundary_res = completed_boundary(&entry.run, at);
                    handles.push(s.spawn(move || -> ecosim::Result<()> {
                        let boundary = boundary_res?;
                        if boundary <= entry.run.tip() {
                            entry.run.seek_interruptible(boundary, cancelled)?;
                        }
                        Ok(())
                    }));
                }
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or(Err(ecosim::Error::Invalid("branch worker panicked")))
                    })
                    .collect()
            });
            for res in results {
                res?;
            }
        }
        Ok(())
    }

    pub(crate) fn snapshot_json(&self, playhead: Tick) -> String {
        let total_area_m2 = self.total_area_m2;
        let items: Vec<Value> = self
            .branches
            .iter()
            .enumerate()
            .map(|(idx, b)| {
                let state = b.run.state();
                let manifest = b.run.manifest_hash().unwrap_or_default();
                let events: Vec<Value> = b
                    .run
                    .schedule_snapshot()
                    .iter()
                    .map(|ev| {
                        let (kind, summary) = describe_event(ev);
                        json!({
                            "at": ev.at.0,
                            "sequence": ev.sequence,
                            "kind": kind,
                            "summary": summary,
                        })
                    })
                    .collect();

                let stored_carbon_mol = state.stored_carbon_mol();
                let soil_water_m3: f64 = state.total_soil_water_m3();
                let soil_water_mm = (soil_water_m3 / total_area_m2) * 1000.0;
                let max_height_m = state
                    .plants
                    .iter()
                    .map(|p| p.height_m)
                    .fold(0.0_f64, f64::max);
                let leaf_area_m2: f64 = state.plants.iter().map(|p| p.leaf_area_m2).sum();
                let groundcover_pct = state.groundcover.as_ref().map_or(0.0, |gc| {
                    let n = gc.biomass_mol_c.len().max(1);
                    let sum: f64 = (0..n).map(|i| gc.cell_cover(i)).sum();
                    (sum / n as f64) * 100.0
                });
                let mut kpi = json!({
                    "at": state.at.0,
                    "stored_carbon_mol": stored_carbon_mol,
                    "carbon_kg_co2e": stored_carbon_mol * 0.04401,
                    "soil_water_m3": soil_water_m3,
                    "soil_water_mm": soil_water_mm,
                    "plant_count": state.plants.len(),
                    "max_height_m": max_height_m,
                    "leaf_area_m2": leaf_area_m2,
                    "groundcover_pct": groundcover_pct,
                });
                if let Some(ls) = &state.cohort_landscape {
                    let ls_area_ha = (ls.soil_water_m3().len() as f64 * ls.grid.cell_area_m2()
                        / 10_000.0)
                        .max(1e-6);
                    let biomass_mg_c_ha =
                        (ls.total_live_carbon_mol_c * 12.011 / 1.0e6) / ls_area_ha;
                    let fuel_mg_ha = ((ls.total_litter_mol_c + ls.total_dead_wood_mol_c) * 12.011
                        / 1.0e6)
                        / ls_area_ha;
                    let ls_sw_mm = (ls.total_soil_water_m3 / (ls_area_ha * 10_000.0)) * 1000.0;
                    kpi["landscape_biomass_mg_c_ha"] = json!(biomass_mg_c_ha);
                    kpi["landscape_stems"] = json!(ls.total_stems);
                    kpi["landscape_fuel_mg_ha"] = json!(fuel_mg_ha);
                    kpi["soil_water_mm"] = json!(ls_sw_mm);
                }

                json!({
                    "id": b.id,
                    "manifest": manifest,
                    "name": b.name,
                    "parent_id": b.parent_id.as_deref().unwrap_or(""),
                    "fork_at": b.fork_at.0,
                    "tip": b.run.tip().0,
                    "current_at": state.at.0,
                    "color_idx": b.color_idx,
                    "paused": b.paused,
                    "is_baseline": idx == 0,
                    "events": events,
                    "kpi": kpi,
                })
            })
            .collect();
        json!({
            "active_id": self.active_id,
            "playhead": playhead.0,
            "branches": items,
        })
        .to_string()
    }
}

/// Concise auto-name for a branch forked by an editor intervention.
pub(crate) fn label_for_plan(plan: &ecosim::living::PlanChange, fallback_num: u32) -> String {
    match plan {
        ecosim::living::PlanChange::Add(events) if !events.is_empty() => {
            let (kind, summary) = describe_event(&events[0]);
            if events.len() == 1 {
                if summary.len() <= 28 {
                    summary
                } else {
                    kind.to_owned()
                }
            } else {
                format!("{} (×{})", kind, events.len())
            }
        }
        ecosim::living::PlanChange::Revise(_) => format!("Revise plan #{fallback_num}"),
        _ => format!("Branch {fallback_num}"),
    }
}
