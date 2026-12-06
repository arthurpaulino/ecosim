use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScheduleRevision {
    Cancel {
        sequence: u32,
        scheduled_at: Tick,
    },
    Move {
        sequence: u32,
        scheduled_at: Tick,
        to: Tick,
    },
}

pub enum PlanChange {
    Add(Vec<Event>),
    Revise(Vec<ScheduleRevision>),
}

impl Run {
    pub fn schedule(&mut self, e: Event) -> Result<()> {
        self.schedule_many(vec![e])
    }
    /// Merge a management plan atomically, including dependencies between new events.
    pub fn schedule_many(&mut self, additions: Vec<Event>) -> Result<()> {
        self.schedule_many_interruptible(additions, || false)
    }
    /// An interrupted validation preserves the previous schedule and its manifest.
    pub fn schedule_many_interruptible(
        &mut self,
        additions: Vec<Event>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<()> {
        self.apply_plan_interruptible(PlanChange::Add(additions), cancelled)
    }

    pub fn apply_plan_interruptible(
        &mut self,
        plan: PlanChange,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<()> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let cursor = self.current.at;
        if cursor != self.tip {
            return Err(Error::Invalid(
                "fork at the displayed time before editing published history",
            ));
        }
        let mut candidate = match plan {
            PlanChange::Add(mut additions) => {
                if additions.is_empty()
                    || additions.len() > 16384 - self.events.len()
                    || additions.iter().any(|e| e.at <= cursor)
                {
                    return Err(Error::Invalid(
                        "management plan must fit the event limit and follow active tip",
                    ));
                }
                additions.extend(self.events.iter().cloned());
                additions
            }
            PlanChange::Revise(revisions) => self.revised_events(revisions)?,
        };
        candidate.sort_by_key(Event::order);
        let sites = self.prepare_construction(&candidate, &mut cancelled)?;
        let previous_sites = std::mem::replace(&mut self.sites, sites);
        let previous = std::mem::replace(&mut self.events, candidate.into());
        let previous_manifest = std::mem::take(&mut self.manifest);
        if let Err(error) = self.validate_events(&mut cancelled) {
            self.sites = previous_sites;
            self.events = previous;
            self.manifest = previous_manifest;
            return Err(error);
        }
        // A revision is strictly after the active tip. Every cached state belongs to the shared prefix.
        Ok(())
    }
    fn revised_events(&self, revisions: Vec<ScheduleRevision>) -> Result<Vec<Event>> {
        if revisions.is_empty() || revisions.len() > self.events.len() {
            return Err(Error::Invalid(
                "expected revisions to existing scheduled events",
            ));
        }
        let cursor = self.current.at;
        let mut changes = BTreeMap::new();
        for revision in revisions {
            let (id, from, to) = match revision {
                ScheduleRevision::Cancel {
                    sequence,
                    scheduled_at,
                } => (sequence, scheduled_at, None),
                ScheduleRevision::Move {
                    sequence,
                    scheduled_at,
                    to,
                } => (sequence, scheduled_at, Some(to)),
            };
            if from <= cursor || to.is_some_and(|t| t <= cursor || t == from) {
                return Err(Error::Invalid(
                    "revised dates must follow the cursor and a move must change the date",
                ));
            }
            if changes.insert(id, (from, to)).is_some() {
                return Err(Error::Invalid("multiple revisions to the same event"));
            }
        }
        let mut events = Vec::with_capacity(self.events.len());
        for original in self.events.iter() {
            match changes.remove(&original.sequence) {
                Some((from, _)) if original.at != from => {
                    return Err(Error::Invalid("scheduled event date has changed"));
                }
                Some((_, None)) => {}
                Some((_, Some(at))) => events.push(Event {
                    at,
                    ..original.clone()
                }),
                None => events.push(original.clone()),
            }
        }
        if !changes.is_empty() {
            return Err(Error::Invalid("unknown event sequence in revision"));
        }
        Ok(events)
    }

    pub(super) fn validate_events(&self, cancelled: &mut dyn FnMut() -> bool) -> Result<()> {
        let start = self.world.origin.at;
        if self.events.iter().any(|e| {
            e.at <= start
                || !self.garden().covers(e.at)
                || (e.at.0 - start.0) % self.step_seconds() != 0
        }) {
            return Err(Error::Invalid("management boundary"));
        }
        if self.events.len() > 16384 {
            return Err(Error::Invalid("event limit"));
        }
        // Tags designate individuals for the entire branch, including after removal.
        let mut tags: BTreeSet<_> = self
            .initial_inventories()
            .iter()
            .flat_map(|inventory| {
                inventory
                    .stems
                    .iter()
                    .map(|s| (inventory.source.as_str(), s.tag.as_str()))
            })
            .collect();
        for event in self.events.iter() {
            if let Action::Transplant {
                specimen,
                record: Some(r),
            } = &event.action
                && (specimen.cohort.is_some()
                    || r.source.trim().is_empty()
                    || r.tag.trim().is_empty()
                    || r.taxon.as_ref().is_some_and(|t| t.trim().is_empty())
                    || r.measured_height_m
                        .is_some_and(|h| !positive(h) || h != specimen.height_m)
                    || !tags.insert((r.source.as_str(), r.tag.as_str())))
            {
                return Err(Error::Invalid(
                    "transplant needs a unique field tag, an individual stem and a consistent measured height",
                ));
            }
        }
        let mut checks = PlanChecks::new(self);
        checks.check_work(self)?;
        // Realized survival and funded seed counts can change later management targets.
        let last = self
            .events
            .last()
            .map(|e| e.at.0)
            .into_iter()
            .chain(
                self.world
                    .scenario
                    .demography
                    .as_ref()
                    .and_then(|d| d.last_dynamic_boundary())
                    .map(|t| t.0),
            )
            .max()
            .map(Tick);
        if let Some(last) = last
            && self
                .world
                .scenario
                .demography
                .as_ref()
                .map(|d| d.first_boundary())
                .into_iter()
                .chain(
                    self.world
                        .scenario
                        .habitat_movement
                        .as_ref()
                        .and_then(|h| h.first_carriage()),
                )
                .any(|at| at <= last)
        {
            let mut probe = self.clone();
            probe.current = self.world.origin.clone();
            while probe.state().at < last {
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                probe.current =
                    Arc::new(probe.advance(Some(&mut checks), None, None, cancelled)?);
            }
        } else {
            for e in self.events.iter() {
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                checks.event(self, e)?;
            }
        }
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let scenario = &self.world.scenario;
        if let Some(p) = &scenario.pollination {
            p.check_plants(&checks.seen)?;
        }
        if let Some(d) = &scenario.demography {
            d.check_declarations(&checks.seen, &checks.reserved_lots)?;
        }
        if let Some(h) = &scenario.habitat_movement {
            h.check_source_lots(&checks.reserved_lots)?;
        }
        checks.check_work(self)
    }
    /// Next unreserved ID across all producers on the active branch.
    pub fn next_seed_lot_id(&self) -> Result<u32> {
        self.world
            .scenario
            .seed_lot_ids(&self.events)?
            .last()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Invalid("seed lot ID exhausted"))
    }
    pub fn planting_templates(&self) -> &[Planting] {
        &self.world.scenario.plants
    }
    pub fn next_plant_id(&self) -> Result<PlantId> {
        self.planting_templates()
            .iter()
            .map(|p| p.id)
            .chain(self.events.iter().filter_map(|e| match &e.action {
                Action::Transplant { specimen, .. } => Some(specimen.id),
                Action::Establish { seedling, .. } => Some(seedling.id),
                _ => None,
            }))
            .chain(
                self.world
                    .scenario
                    .demography
                    .iter()
                    .flat_map(|d| d.recruits()),
            )
            .max()
            .unwrap_or(PlantId(0))
            .0
            .checked_add(1)
            .map(PlantId)
            .ok_or(Error::Invalid("plant ID exhausted"))
    }
    pub(super) fn apply_events(&self, next: &mut State) -> Result<()> {
        let w = &self.world;
        let s = &w.scenario;
        let boundary = next.at;
        next.stem_removals.clear();
        if let Some(n) = &mut next.nitrogen {
            n.boundary_transfers.clear();
        }
        let mut requests = nitrogen::Requests::default();
        let begin = self.events.partition_point(|e| e.at < next.at);
        for e in self.events[begin..].iter().take_while(|e| e.at == boundary) {
            match e.action {
                Action::PlaceBuilding { ref prism } => {
                    let mut prism = prism.clone();
                    prism.prepare()?;
                    next.construction.push(Construction {
                        at: boundary,
                        prism,
                        prior_rain_m3: next.budget.rain_m3,
                    });
                    next.budget.roof_water.get_or_insert_with(Default::default);
                }
                Action::Disperse { ref pulse } => {
                    pulse.disperse(next, w, Some(e))?;
                }
                Action::ShedLeaves { plant, fraction } => {
                    let i = plant_index(next, plant)?;
                    let key = w.litter_key(&next.plants[i])?;
                    let (_, moved) = next.plants[i].shed_leaves(
                        fraction,
                        &mut next.nitrogen,
                        key,
                        s.leaf_decay.is_some(),
                    )?;
                    next.nitrogen
                        .as_mut()
                        .expect("litter store just updated")
                        .record(e.sequence, moved);
                }
                Action::FlushLeaves {
                    plant,
                    max_reserve_mol_c,
                } => {
                    let i = plant_index(next, plant)?;
                    let allocation = s
                        .organ_allocation
                        .as_ref()
                        .ok_or(Error::Invalid("missing organ allocation"))?;
                    next.plants[i].flush_leaves(
                        max_reserve_mol_c,
                        allocation,
                        s.allometric_growth.as_ref(),
                        &mut next.budget,
                    )?;
                }
                Action::Sow {
                    lot,
                    count,
                    mol_c_per_seed,
                    ..
                } => {
                    let mut batch = SeedLot::from_sowing(w, e)?;
                    batch.stock_origin = batch.stock_origin.after(e)?;
                    next.seed_lots.insert(lot, batch);
                    next.seed_budget.sown += u64::from(count);
                    next.budget.imported_mol_c += f64::from(count) * mol_c_per_seed;
                }
                Action::CollectSeeds { lot, count } => {
                    let batch = next
                        .seed_lots
                        .get_mut(&lot)
                        .ok_or(Error::Invalid("seed lot"))?;
                    batch.count -= count;
                    next.seed_budget.collected += u64::from(count);
                    next.budget.harvest_mol_c += f64::from(count) * batch.mol_c_per_seed;
                    let seed_n = u64::from(count) * u64::from(batch.mg_n_per_seed);
                    if batch.count == 0 {
                        next.seed_lots.remove(&lot);
                    }
                    next.export_seed_n(seed_n);
                }
                Action::Establish { lot, ref seedling } => {
                    let batch = next
                        .seed_lots
                        .get_mut(&lot)
                        .ok_or(Error::Invalid("unknown seed lot"))?;
                    let mut p = batch.establish(lot, seedling, w, boundary, None)?;
                    p.stock_origin = p.stock_origin.after(e)?;
                    if batch.mg_n_per_seed > 0 {
                        next.nitrogen
                            .as_mut()
                            .expect("seed nitrogen present")
                            .in_seeds_mg_n -= u64::from(batch.mg_n_per_seed);
                    }
                    next.seed_budget.established += 1;
                    batch.count -= 1;
                    if batch.count == 0 {
                        next.seed_lots.remove(&lot);
                    }
                    let i = next.plants.partition_point(|other| other.id < p.id);
                    next.plants.insert(i, p);
                }
                Action::Transplant {
                    ref specimen,
                    ref record,
                } => {
                    let mut p = specimen.instantiate(&w.garden, s, &w.bottoms_m, next.at, None)?;
                    p.stock_origin = p.stock_origin.after(e)?;
                    p.planting_record = record.clone().map(Arc::new);
                    next.stem_flows.transplanted += u64::from(p.stems());
                    next.budget.imported_mol_c += p.structural_mol_c + p.reserve_mol_c;
                    let i = next.plants.partition_point(|other| other.id < p.id);
                    next.plants.insert(i, p);
                }
                Action::Nitrogen { ref flow } => flow.apply(e.sequence, w, next, &mut requests)?,
                Action::ThinStems { plant, stems, fate } => {
                    let i = plant_index(next, plant)?;
                    let p = &mut next.plants[i];
                    let opening = p.stems();
                    let mut stocks = p.withdraw_stems(stems)?;
                    let carbon = stocks.carbon();
                    let moved_mg_n = stocks.mg_n;
                    let mut recovery = None;
                    match fate {
                        StemFate::ExportWholePlants => {
                            next.stem_flows.removed_off_site += u64::from(stems);
                            next.budget.harvest_mol_c += carbon;
                            if let Some(n) = &mut next.nitrogen {
                                n.exported_mg_n += stocks.mg_n;
                            }
                        }
                        StemFate::LeaveOnSite | StemFate::RecoverTissues(_) => {
                            let n = next.nitrogen.get_or_insert_with(Nitrogen::default);
                            if let StemFate::RecoverTissues(shares) = fate {
                                let split = stocks.recover(shares)?;
                                next.budget.harvest_mol_c +=
                                    split.exported_wood_mol_c + split.exported_leaf_mol_c;
                                n.exported_mg_n += split.exported_mg_n;
                                let total =
                                    next.recovered_material.get_or_insert_with(Default::default);
                                total.wood_mol_c += split.exported_wood_mol_c;
                                total.leaf_mol_c += split.exported_leaf_mol_c;
                                total.mg_n += split.exported_mg_n;
                                next.stem_flows.felled_for_recovery += u64::from(stems);
                                recovery = Some(split);
                            } else {
                                next.stem_flows.removed_on_site += u64::from(stems);
                            }
                            stocks.deposit(n.surface.entry(w.litter_key(p)?).or_default());
                        }
                    }
                    if let Some(n) = &mut next.nitrogen {
                        n.record(e.sequence, moved_mg_n);
                    }
                    if opening == stems {
                        next.plants.remove(i);
                    }
                    next.stem_removals.push(StemRemoval {
                        sequence: e.sequence,
                        plant,
                        opening,
                        removed: stems,
                        fate,
                        moved_mol_c: carbon,
                        moved_mg_n,
                        recovery,
                    });
                }
                Action::Remove { plant } | Action::Incorporate { plant } => {
                    let i = next
                        .plants
                        .binary_search_by_key(&plant, |p| p.id)
                        .expect("validated removal ID");
                    let mut p = next.plants.remove(i);
                    let moved_mg_n = p.tracked_mg_n;
                    if matches!(e.action, Action::Incorporate { .. }) {
                        next.stem_flows.removed_on_site += u64::from(p.stems());
                        let pool = next
                            .nitrogen
                            .get_or_insert_with(Nitrogen::default)
                            .surface
                            .entry(w.litter_key(&p)?)
                            .or_default();
                        if pool.couples_detritus() {
                            p.withdraw_stems(p.stems())?.deposit(pool);
                        } else {
                            pool.residue_mg_n += p.tracked_mg_n;
                            pool.residue_mol_c += p.reserve_mol_c + p.structural_mol_c;
                        }
                    } else {
                        next.stem_flows.removed_off_site += u64::from(p.stems());
                        next.budget.harvest_mol_c += p.reserve_mol_c + p.structural_mol_c;
                        if let Some(n) = &mut next.nitrogen {
                            n.exported_mg_n += p.tracked_mg_n;
                        }
                    }
                    if let Some(n) = &mut next.nitrogen {
                        n.record(e.sequence, moved_mg_n);
                    }
                }
                Action::MowGround {
                    ref cells,
                    target_height_m,
                    remove_clippings,
                } => {
                    let mut mask = vec![false; w.cell_count];
                    for &c in cells {
                        if (c as usize) < w.cell_count {
                            mask[c as usize] = true;
                        }
                    }
                    let mut gc_opt = next.groundcover.as_ref().map(|g| (**g).clone());
                    let mut mulched_clippings: Vec<(usize, f64)> = Vec::new();
                    if let Some(gc) = gc_opt.as_mut() {
                        for (cell, &hit) in mask.iter().enumerate() {
                            if !hit {
                                continue;
                            }
                            let cut = gc.mow_cell(cell, target_height_m);
                            if cut > 0.0 {
                                if remove_clippings {
                                    next.budget.harvest_mol_c += cut;
                                } else {
                                    gc.mulch_mol_c[cell] += cut;
                                }
                            }
                        }
                    }
                    for p in &mut next.plants {
                        if p.form != Form::Grass {
                            continue;
                        }
                        let cidx = p.cell.0 as usize;
                        if cidx >= w.cell_count || !mask[cidx] || p.height_m <= target_height_m {
                            continue;
                        }
                        let keep = (target_height_m / p.height_m.max(1e-4)).clamp(0.12, 1.0);
                        let frac = (1.0 - keep).clamp(0.0, 0.88);
                        if frac <= 1e-6 {
                            continue;
                        }
                        let removed = if let Some(o) = &mut p.organs {
                            o.prune(frac)
                        } else {
                            p.structural_mol_c * frac
                        };
                        if let Some(n) = &mut next.nitrogen {
                            let moved_n = proportional_n(p, removed);
                            p.tracked_mg_n -= moved_n;
                            if remove_clippings {
                                n.exported_mg_n += moved_n;
                            } else {
                                let key = w.litter_key(p)?;
                                n.surface.entry(key).or_default().residue_mg_n += moved_n;
                            }
                            n.record(e.sequence, moved_n);
                        }
                        p.structural_mol_c = p
                            .organs
                            .as_ref()
                            .map_or(p.structural_mol_c - removed, OrganPools::total);
                        if remove_clippings {
                            next.budget.harvest_mol_c += removed;
                        } else if gc_opt.is_some() {
                            mulched_clippings.push((cidx, removed));
                        } else {
                            let key = w.litter_key(p)?;
                            next.nitrogen
                                .get_or_insert_with(Nitrogen::default)
                                .surface
                                .entry(key)
                                .or_default()
                                .residue_mol_c += removed;
                        }
                    }
                    if let Some(mut gc) = gc_opt {
                        for (cidx, amt) in mulched_clippings {
                            gc.mulch_mol_c[cidx] += amt;
                        }
                        next.groundcover = Some(Arc::new(gc));
                    }
                }
                Action::ApplyMulch {
                    ref cells,
                    mol_c_per_m2,
                } => {
                    let mut gc = next.groundcover.as_ref().map_or_else(
                        || GroundcoverState {
                            biomass_mol_c: vec![0.0; w.cell_count],
                            mulch_mol_c: vec![0.0; w.cell_count],
                            max_biomass_mol_c_m2: 18.0,
                            max_height_m: 0.45,
                            max_lai: 4.0,
                            mulch_full_mol_c_m2: 120.0,
                            cell_area_m2: w.area,
                        },
                        |g| (**g).clone(),
                    );
                    let mut seen = vec![false; w.cell_count];
                    let add_per_cell = mol_c_per_m2 * w.area;
                    for &c in cells {
                        let idx = c as usize;
                        if idx < w.cell_count && !seen[idx] {
                            seen[idx] = true;
                            gc.mulch_mol_c[idx] += add_per_cell;
                            next.budget.imported_mol_c += add_per_cell;
                        }
                    }
                    next.groundcover = Some(Arc::new(gc));
                }
                Action::AmendSoil {
                    ref cells,
                    organic_mol_c_per_m2,
                    organic_mg_n_per_m2,
                } => {
                    let mut seen = vec![false; w.cell_count];
                    let add_c_per_cell = organic_mol_c_per_m2 * w.area;
                    let add_n_per_cell = (f64::from(organic_mg_n_per_m2) * w.area).round() as u64;
                    let n = next.nitrogen.get_or_insert_with(Nitrogen::default);
                    let mut total_n_moved: u64 = 0;
                    for &c in cells {
                        let idx = c as usize;
                        if idx < w.cell_count && !seen[idx] {
                            seen[idx] = true;
                            let pool = n.surface.entry(c).or_default();
                            let soil = pool.active_topsoil.get_or_insert_with(|| ActiveTopsoil {
                                detritus: Some(DetritusTransfers::default()),
                                active_mol_c: 0.0,
                                organic_mg_n: 0,
                                pending_mineral_mg_n: 0.0,
                                respired_mol_c: 0.0,
                            });
                            soil.active_mol_c += add_c_per_cell;
                            soil.organic_mg_n += add_n_per_cell;
                            next.budget.imported_mol_c += add_c_per_cell;
                            n.applied_mg_n += add_n_per_cell;
                            total_n_moved += add_n_per_cell;
                        }
                    }
                    n.record(e.sequence, total_n_moved);
                }
                Action::LandscapeManage {
                    ref cells,
                    ref intervention,
                } => {
                    let cfg = s
                        .cohort_landscape
                        .as_ref()
                        .ok_or(Error::Invalid("landscape manage requires cohort_landscape"))?;
                    let prev_ls = next
                        .cohort_landscape
                        .as_ref()
                        .ok_or(Error::Invalid("missing cohort_landscape state"))?;
                    let updated = cfg.apply_management_intervention(
                        prev_ls,
                        boundary,
                        cells,
                        intervention,
                        &mut next.budget,
                        &mut next.stem_flows,
                    )?;
                    next.cohort_landscape = Some(updated);
                }
                Action::IrrigateArea { area, volume_m3 } => {
                    next.budget.irrigation_m3 += volume_m3;
                    w.mesh
                        .as_ref()
                        .unwrap()
                        .irrigate_area(next, area, volume_m3);
                }
                Action::IrrigateFootprint {
                    ref grid,
                    cell,
                    volume_m3,
                } => {
                    next.budget.irrigation_m3 += volume_m3;
                    grid.visit_overlaps(cell, w.garden.grid(), |overlap| {
                        let target = overlap.target.0 as usize;
                        let perc = w.wet_column(next, target, volume_m3 * overlap.source_fraction);
                        if perc > 1e-15 {
                            soil_quality::leach_mineral_n(w, next, target, perc);
                        }
                    })?;
                }
                Action::Irrigate { cell, volume_m3 } => {
                    let i = cell.0 as usize;
                    next.budget.irrigation_m3 += volume_m3;
                    if let Some(mesh) = &w.mesh {
                        mesh.irrigate_cell(next, i, volume_m3, w.area);
                    } else {
                        let perc = w.wet_column(next, i, volume_m3);
                        if perc > 1e-15 {
                            soil_quality::leach_mineral_n(w, next, i, perc);
                        }
                    }
                }
                Action::Prune { plant, fraction } => {
                    let i = next
                        .plants
                        .binary_search_by_key(&plant, |p| p.id)
                        .expect("validated event ID");
                    let p = &mut next.plants[i];
                    let removed = if let Some(o) = &mut p.organs {
                        if let Some(wai) =
                            p.cohort.as_mut().and_then(|c| c.woody_area_index.as_mut())
                        {
                            *wai *= 1. - fraction;
                        }
                        o.prune(fraction)
                    } else {
                        p.structural_mol_c * fraction
                    };
                    if let Some(n) = &mut next.nitrogen {
                        let exported = proportional_n(p, removed);
                        p.tracked_mg_n -= exported;
                        n.exported_mg_n += exported;
                        n.record(e.sequence, exported);
                    }
                    p.structural_mol_c = p
                        .organs
                        .as_ref()
                        .map_or(p.structural_mol_c - removed, OrganPools::total);
                    next.budget.harvest_mol_c += removed;
                }
                Action::PruneCrown {
                    plant,
                    clearance_m,
                    max_height_m,
                    north_m,
                    east_m,
                    south_m,
                    west_m,
                    leaf_remove_fraction,
                    wood_remove_fraction,
                } => {
                    let i = next
                        .plants
                        .binary_search_by_key(&plant, |p| p.id)
                        .expect("validated event ID");
                    let p = &mut next.plants[i];
                    let old_height = p.height_m;
                    let old_vol = p.crown_survey.as_ref().map(|c| {
                        let rx = 0.5 * (c.east_m + c.west_m);
                        let ry = 0.5 * (c.north_m + c.south_m);
                        let rz = 0.5 * (p.height_m - c.clearance_m).max(0.0);
                        rx * ry * rz
                    });
                    if let Some(h) = max_height_m {
                        p.height_m = p.height_m.min(h);
                    }
                    let height_cut = p.height_m + 1e-6 < old_height && positive(old_height);
                    if let Some(arc_c) = &mut p.crown_survey {
                        let c = Arc::make_mut(arc_c);
                        if let Some(cl) = clearance_m {
                            c.clearance_m = cl.min((p.height_m - 1e-3).max(0.0));
                        }
                        if let Some(v) = north_m {
                            c.north_m = c.north_m.min(v);
                        }
                        if let Some(v) = east_m {
                            c.east_m = c.east_m.min(v);
                        }
                        if let Some(v) = south_m {
                            c.south_m = c.south_m.min(v);
                        }
                        if let Some(v) = west_m {
                            c.west_m = c.west_m.min(v);
                        }
                    }
                    let new_vol = p.crown_survey.as_ref().map(|c| {
                        let rx = 0.5 * (c.east_m + c.west_m);
                        let ry = 0.5 * (c.north_m + c.south_m);
                        let rz = 0.5 * (p.height_m - c.clearance_m).max(0.0);
                        rx * ry * rz
                    });
                    let inferred_leaf_frac = match (old_vol, new_vol) {
                        (Some(o), Some(nv)) if positive(o) => (1.0 - nv / o).clamp(0.0, 1.0),
                        _ => 0.0,
                    };
                    let inferred_wood_frac = if height_cut {
                        ((1.0 - p.height_m / old_height) * 0.45).clamp(0.0, 0.85)
                    } else {
                        0.0
                    };
                    let leaf_frac = leaf_remove_fraction.unwrap_or(inferred_leaf_frac);
                    let wood_frac = wood_remove_fraction.unwrap_or(inferred_wood_frac);
                    let removed = if let Some(o) = &mut p.organs {
                        let rm_leaf = o.leaf_mol_c * leaf_frac;
                        let rm_wood = o.wood_mol_c * wood_frac;
                        o.leaf_mol_c -= rm_leaf;
                        o.wood_mol_c -= rm_wood;
                        rm_leaf + rm_wood
                    } else {
                        p.structural_mol_c * leaf_frac.max(wood_frac)
                    };
                    if let Some(n) = &mut next.nitrogen {
                        let exported = proportional_n(p, removed);
                        p.tracked_mg_n -= exported;
                        n.exported_mg_n += exported;
                        n.record(e.sequence, exported);
                    }
                    if let Some(alloc) = &s.organ_allocation {
                        alloc.dimensions(p, p.height_m)?;
                    } else {
                        p.structural_mol_c -= removed;
                        p.leaf_area_m2 =
                            p.structural_mol_c * s.leaf_m2_per_mol_structural_c.unwrap_or(0.0);
                    }
                    if height_cut {
                        p.initial_height_m = p.height_m;
                        p.initial_structural_mol_c = p.structural_mol_c;
                        if let Some(o) = &mut p.organs {
                            o.initial_wood_mol_c = o.wood_mol_c;
                        }
                    }
                    next.budget.harvest_mol_c += removed;
                }
            }
        }
        requests.settle(next);
        Ok(())
    }
}

fn proportional_n(p: &Plant, removed: f64) -> u64 {
    if removed == 0. {
        return 0;
    }
    (p.tracked_mg_n as f64 * (removed / (p.structural_mol_c + p.reserve_mol_c))).round() as u64
}
fn plant_index(s: &State, id: PlantId) -> Result<usize> {
    s.plants
        .binary_search_by_key(&id, |p| p.id)
        .map_err(|_| Error::Invalid("unknown plant"))
}

impl Plant {
    pub(super) fn shed_leaves(
        &mut self,
        fraction: f64,
        nitrogen: &mut Option<Nitrogen>,
        key: u32,
        track_leaf_litter: bool,
    ) -> Result<(f64, u64)> {
        let leaf = self
            .organs
            .as_ref()
            .ok_or(Error::Invalid("missing foliage"))?
            .leaf_mol_c;
        let shed = leaf * fraction;
        let moved = proportional_n(self, shed);
        let parts = self.organs.as_mut().unwrap();
        parts.leaf_mol_c -= shed;
        if parts.leaf_mol_c == 0.
            && let Some(psii) = &mut self.psii
        {
            psii.foliage(false);
        }
        parts.shed_to_litter_mol_c += shed;
        self.structural_mol_c = parts.total();
        self.tracked_mg_n -= moved;
        let litter = nitrogen
            .get_or_insert_with(Nitrogen::default)
            .surface
            .entry(key)
            .or_default();
        if track_leaf_litter || litter.couples_detritus() {
            litter
                .leaf_litter
                .get_or_insert_with(LeafLitter::default)
                .remaining_mol_c += shed;
        } else {
            litter.residue_mol_c += shed;
        }
        litter.residue_mg_n += moved;
        Ok((shed, moved))
    }
    pub(super) fn shed_roots(
        &mut self,
        fraction: f64,
        nitrogen: &mut Option<Nitrogen>,
        key: u32,
    ) -> Result<(f64, u64)> {
        let root = self
            .organs
            .as_ref()
            .ok_or(Error::Invalid("missing roots"))?
            .root_mol_c;
        let shed = root * fraction;
        let moved = proportional_n(self, shed);
        let parts = self.organs.as_mut().unwrap();
        parts.root_mol_c -= shed;
        self.structural_mol_c = parts.total();
        self.tracked_mg_n -= moved;
        let litter = nitrogen
            .get_or_insert_with(Nitrogen::default)
            .surface
            .entry(key)
            .or_default();
        litter
            .dead_tissues
            .get_or_insert(DeadTissues {
                wood_mol_c: 0.,
                roots_mol_c: 0.,
            })
            .roots_mol_c += shed;
        litter.residue_mg_n += moved;
        Ok((shed, moved))
    }

    /// Transfer `amount_mol_c` of living wood (clamped to current `wood_mol_c`) into surface
    /// dead wood with proportional tracked nitrogen.
    pub(super) fn shed_wood_amount(
        &mut self,
        amount_mol_c: f64,
        nitrogen: &mut Option<Nitrogen>,
        key: u32,
    ) -> Result<(f64, u64)> {
        let wood = self
            .organs
            .as_ref()
            .ok_or(Error::Invalid("missing wood"))?
            .wood_mol_c;
        let shed = amount_mol_c.clamp(0., wood);
        if shed <= 0. {
            return Ok((0., 0));
        }
        let moved = proportional_n(self, shed);
        let parts = self.organs.as_mut().unwrap();
        parts.wood_mol_c -= shed;
        self.structural_mol_c = parts.total();
        self.tracked_mg_n -= moved;
        let litter = nitrogen
            .get_or_insert_with(Nitrogen::default)
            .surface
            .entry(key)
            .or_default();
        litter
            .dead_tissues
            .get_or_insert(DeadTissues {
                wood_mol_c: 0.,
                roots_mol_c: 0.,
            })
            .wood_mol_c += shed;
        litter.residue_mg_n += moved;
        Ok((shed, moved))
    }
    /// Build leaves from the reserve, spending at most `limit`. Where the scenario declares
    /// allometric growth the new leaf stops at the plant's leaf-area target; what cannot be
    /// placed stays in the reserve.
    pub(super) fn flush_leaves(
        &mut self,
        limit: f64,
        allocation: &organs::Allocation,
        growth: Option<&AllometricGrowth>,
        b: &mut Budget,
    ) -> Result<(f64, f64, f64)> {
        let room = growth.map(|g| g.leaf_room_mol_c(self, allocation));
        let parts = self
            .organs
            .as_mut()
            .ok_or(Error::Invalid("missing foliage"))?;
        let mut spend = limit.min(self.reserve_mol_c);
        if let Some(room) = room {
            spend = spend.min(room / allocation.construction_yield());
        }
        self.reserve_mol_c -= spend;
        let (built, lost) = allocation.flush(parts, spend);
        self.structural_mol_c = parts.total();
        b.respiration_mol_c += lost;
        Ok((spend, built, lost))
    }
}
impl SeedLot {
    fn from_sowing(w: &World, event: &Event) -> Result<Self> {
        let Action::Sow {
            ref taxon,
            form,
            leaf_profile,
            east_m,
            north_m,
            count,
            mol_c_per_seed,
            ..
        } = event.action
        else {
            return Err(Error::Invalid("expected sowing event"));
        };
        if taxon.as_ref().is_some_and(|name| name.trim().is_empty()) {
            return Err(Error::Invalid("empty seed taxon"));
        }
        w.scenario.resolve_leaf(leaf_profile, form)?;
        let cell = w
            .scenario
            .forest_cell(&w.garden, east_m, north_m)
            .ok_or(Error::Invalid("seed outside active growing area"))?;
        if count == 0 || !positive(mol_c_per_seed) || !positive(f64::from(count) * mol_c_per_seed) {
            return Err(Error::Invalid("seed count or carbon"));
        }
        Ok(Self {
            stock_origin: StockOrigin::default(),
            taxon: taxon.clone(),
            maternal_plant: None,
            maternal_class: None,
            mg_n_per_seed: 0,
            parent_lot: None,
            landed_at: None,
            leaf_profile,
            form,
            east_m,
            north_m,
            count,
            mol_c_per_seed,
            cell,
            sown_at: event.at,
        })
    }
    pub(super) fn establish(
        &self,
        lot: u32,
        seedling: &Seedling,
        w: &World,
        at: Tick,
        class: Option<(u32, &str)>,
    ) -> Result<Plant> {
        let stems = class.map_or(1, |(n, _)| n);
        if stems == 0
            || stems > self.count
            || !positive(seedling.structural_mol_c)
            || seedling.structural_mol_c > self.mol_c_per_seed
        {
            return Err(Error::Invalid(
                "establishment requires one seed and sufficient seed carbon",
            ));
        }
        let cohort = match class {
            Some((n, source)) => Some(SizeClass::opening(
                self.taxon.clone().ok_or(Error::Invalid(
                    "grouped establishment needs a declared seed taxon",
                ))?,
                Some(at),
                n,
                source.into(),
            )),
            None => None,
        };
        let planting = Planting {
            crown_survey: None,
            woody_profile: seedling.woody_profile,
            cohort,
            leaf_profile: self.leaf_profile,
            id: seedling.id,
            form: self.form,
            east_m: self.east_m,
            north_m: self.north_m,
            height_m: seedling.height_m,
            structural_mol_c: seedling.structural_mol_c * f64::from(stems),
            reserve_mol_c: (self.mol_c_per_seed - seedling.structural_mol_c) * f64::from(stems),
            roots: seedling.roots.clone(),
            rooting_depth_m: None,
            root_zone: seedling.root_zone,
        };
        let mut plant = planting.instantiate(&w.garden, &w.scenario, &w.bottoms_m, at, None)?;
        plant.stock_origin = self.stock_origin;
        plant.seed_lot = Some(lot);
        plant.seed_taxon.clone_from(&self.taxon);
        plant.seed_parent = self
            .maternal_class
            .map(SeedParent::SizeClass)
            .or_else(|| self.maternal_plant.map(SeedParent::Individual));
        plant.tracked_mg_n = u64::from(self.mg_n_per_seed) * u64::from(stems);
        Ok(plant)
    }
}

impl World {
    fn root_count(&self, p: &Plant) -> usize {
        match (&self.mesh, p.root_zone) {
            (Some(m), Some(z)) => m.targets(z),
            _ => p.root_access.len().max(1),
        }
    }
}

pub(super) struct PlanChecks {
    seen: BTreeSet<PlantId>,
    active: BTreeMap<PlantId, u32>,
    lots: BTreeMap<u32, SeedLot>,
    reserved_lots: BTreeSet<u32>,
    sequences: BTreeSet<u32>,
    root_count: usize,
    shoot_work: u64,
    radial_work: u64,
    irrigation_work: u64,
    sowings: usize,
}
impl PlanChecks {
    fn new(run: &Run) -> Self {
        let w = &run.world;
        let mut reserved_ids: BTreeSet<_> = w.scenario.plants.iter().map(|p| p.id).collect();
        reserved_ids.extend(w.scenario.demography.iter().flat_map(|d| d.recruits()));
        let reserved_lots: BTreeSet<_> = w
            .scenario
            .demography
            .iter()
            .flat_map(|d| d.crop_lots())
            .chain(
                w.scenario
                    .habitat_movement
                    .iter()
                    .flat_map(|h| h.carried_lots()),
            )
            .collect();
        let mut checks = Self {
            active: w.origin.plants.iter().map(|p| (p.id, p.stems())).collect(),
            seen: reserved_ids,
            lots: BTreeMap::new(),
            sequences: BTreeSet::new(),
            sowings: reserved_lots.len(),
            reserved_lots,
            root_count: w.origin.plants.iter().map(|p| w.root_count(p)).sum(),
            irrigation_work: 0,
            shoot_work: 0,
            radial_work: 0,
        };
        for p in &w.origin.plants {
            checks.count_woody_work(run, p.woody_profile);
        }
        checks
    }
    fn count_woody_work(&mut self, run: &Run, id: Option<u32>) {
        self.shoot_work = self.shoot_work.saturating_add(run.shoot_work(id));
        if let Some(r) = run
            .world
            .scenario
            .woody_architecture
            .as_ref()
            .and_then(|lib| lib.radial_response(id))
        {
            let steps = ((run.garden().end_exclusive().0 - run.garden().start().0)
                / run.step_seconds()) as u64;
            self.radial_work = self
                .radial_work
                .saturating_add(steps.saturating_mul(u64::from(r.segments)));
        }
    }
    pub(super) fn boundary(&mut self, run: &Run, next: &State) -> Result<()> {
        for trial in &next.recruitment {
            if trial.outcome == EstablishmentOutcome::Established {
                let i = plant_index(next, trial.seedling)?;
                soil::count_accesses(&mut self.root_count, run.world.root_count(&next.plants[i]))?;
                self.count_woody_work(run, next.plants[i].woody_profile);
                self.check_work(run)?;
            }
        }
        let first = run.events.partition_point(|e| e.at < next.at);
        if run.events.get(first).is_none_or(|e| e.at != next.at) {
            return Ok(());
        }
        self.active = next.plants.iter().map(|p| (p.id, p.stems())).collect();
        self.lots.clone_from(&next.seed_lots);
        for e in run.events[first..].iter().take_while(|e| e.at == next.at) {
            self.event(run, e)?;
        }
        self.check_work(run)
    }
    fn event(&mut self, run: &Run, e: &Event) -> Result<()> {
        let w = &run.world;
        if !self.sequences.insert(e.sequence) {
            return Err(Error::Invalid("duplicate event sequence"));
        }
        let valid = match &e.action {
            Action::PlaceBuilding { .. } => true, // Site phases have been prepared and checked.
            Action::ShedLeaves { plant, fraction } => {
                w.scenario.organ_allocation.is_some()
                    && self.active.contains_key(plant)
                    && positive(*fraction)
                    && *fraction <= 1.
            }
            Action::FlushLeaves {
                plant,
                max_reserve_mol_c,
            } => {
                w.scenario.organ_allocation.is_some()
                    && self.active.contains_key(plant)
                    && positive(*max_reserve_mol_c)
            }
            Action::Disperse { pulse } => {
                self.sowings += pulse.landings.len();
                pulse.route(&mut self.lots, w, e.at, None)?;
                pulse
                    .landings
                    .iter()
                    .all(|bin| self.reserved_lots.insert(bin.lot))
            }
            Action::Sow { lot, .. } => {
                self.sowings += 1;
                let batch = SeedLot::from_sowing(w, e)?;
                self.reserved_lots.insert(*lot) && self.lots.insert(*lot, batch).is_none()
            }
            Action::CollectSeeds { lot, count } => {
                let remaining = self.lots.get_mut(lot).ok_or(Error::Invalid(
                    "collection needs an existing seed lot at this boundary",
                ))?;
                if *count == 0 || *count > remaining.count {
                    return Err(Error::Invalid(
                        "collection exceeds seed lot stock or requests zero seeds",
                    ));
                }
                remaining.count -= count;
                true
            }
            Action::IrrigateArea { area, volume_m3 } => {
                let work = w.mesh.as_ref().and_then(|m| m.irrigation_work(*area));
                self.irrigation_work += work.unwrap_or(0) as u64;
                work.is_some() && positive(*volume_m3)
            }
            Action::IrrigateFootprint {
                grid,
                cell,
                volume_m3,
            } => {
                if w.mesh.is_some() {
                    return Err(Error::Invalid(
                        "use a named irrigation area on a physical soil mesh",
                    ));
                }
                let layers = w.capacity.len() / w.cell_count;
                let mut representable = positive(*volume_m3);
                grid.visit_overlaps(*cell, w.garden.grid(), |overlap| {
                    self.irrigation_work += layers as u64;
                    representable &= *volume_m3 * overlap.source_fraction > 0.;
                })?;
                self.check_work(run)?;
                representable
            }
            Action::Irrigate { cell, volume_m3 } => {
                let cell = cell.0 as usize;
                if cell >= w.cell_count {
                    return Err(Error::Invalid("irrigation outside garden"));
                }
                self.irrigation_work += w.mesh.as_ref().map_or(0, |m| m.cell_work(cell)) as u64;
                positive(*volume_m3)
            }
            Action::Prune { plant, fraction } => {
                self.active.contains_key(plant) && positive(*fraction) && *fraction <= 1.
            }
            Action::PruneCrown {
                plant,
                clearance_m,
                max_height_m,
                north_m,
                east_m,
                south_m,
                west_m,
                leaf_remove_fraction,
                wood_remove_fraction,
            } => {
                let has_cut = clearance_m.is_some()
                    || max_height_m.is_some()
                    || north_m.is_some()
                    || east_m.is_some()
                    || south_m.is_some()
                    || west_m.is_some()
                    || leaf_remove_fraction.is_some()
                    || wood_remove_fraction.is_some();
                let reaches_ok = [north_m, east_m, south_m, west_m, max_height_m]
                    .into_iter()
                    .all(|opt| opt.is_none_or(positive));
                let clearance_ok = clearance_m.is_none_or(|c| c.is_finite() && c >= 0.0);
                let fracs_ok = [leaf_remove_fraction, wood_remove_fraction]
                    .into_iter()
                    .all(|opt| opt.is_none_or(|f| f.is_finite() && (0.0..=1.0).contains(&f)));
                self.active.contains_key(plant) && has_cut && reaches_ok && clearance_ok && fracs_ok
            }
            Action::ThinStems { plant, stems, fate } => {
                fate.validate(w.scenario.organ_allocation.is_some())?;
                let count = self
                    .active
                    .get_mut(plant)
                    .ok_or(Error::Invalid("unknown stem removal target"))?;
                if *stems == 0 || *stems > *count {
                    return Err(Error::Invalid("stem removal exceeds live count or is zero"));
                }
                *count -= *stems;
                if *count == 0 {
                    self.active.remove(plant);
                }
                true
            }
            Action::Nitrogen { flow } => flow.valid(w, &self.active),
            Action::Remove { plant } | Action::Incorporate { plant } => {
                self.active.remove(plant).is_some()
            }
            Action::MowGround {
                cells,
                target_height_m,
                ..
            } => {
                !cells.is_empty()
                    && target_height_m.is_finite()
                    && *target_height_m >= 0.0
                    && *target_height_m <= 2.0
                    && cells.iter().all(|&c| (c as usize) < w.cell_count)
            }
            Action::ApplyMulch {
                cells,
                mol_c_per_m2,
            } => {
                !cells.is_empty()
                    && positive(*mol_c_per_m2)
                    && *mol_c_per_m2 <= 600.0
                    && cells.iter().all(|&c| (c as usize) < w.cell_count)
            }
            Action::AmendSoil {
                cells,
                organic_mol_c_per_m2,
                organic_mg_n_per_m2,
            } => {
                !cells.is_empty()
                    && positive(*organic_mol_c_per_m2)
                    && *organic_mol_c_per_m2 <= 800.0
                    && *organic_mg_n_per_m2 <= 100_000
                    && w.nitrogen_tiles.is_none()
                    && cells.iter().all(|&c| (c as usize) < w.cell_count)
            }
            Action::LandscapeManage {
                cells,
                intervention,
            } => {
                let Some(cfg) = w.scenario.cohort_landscape.as_ref() else {
                    return Err(Error::Invalid("landscape manage requires cohort_landscape"));
                };
                intervention.validate(cfg)?;
                let total_cells = cfg.grid.cells()?;
                !cells.is_empty() && cells.iter().all(|&c| (c as usize) < total_cells)
            }
            Action::Establish { lot, seedling } => {
                let batch = self
                    .lots
                    .get_mut(lot)
                    .ok_or(Error::Invalid("unknown seed lot"))?;
                soil::count_accesses(
                    &mut self.root_count,
                    w.root_count(&batch.establish(*lot, seedling, w, e.at, None)?),
                )?;
                batch.count -= 1;
                self.count_woody_work(run, seedling.woody_profile);
                self.seen.insert(seedling.id) && self.active.insert(seedling.id, 1).is_none()
            }
            Action::Transplant { specimen, .. } => {
                soil::count_accesses(
                    &mut self.root_count,
                    w.root_count(&specimen.instantiate(
                        &w.garden,
                        &w.scenario,
                        &w.bottoms_m,
                        e.at,
                        None,
                    )?),
                )?;
                self.count_woody_work(run, specimen.woody_profile);
                self.seen.insert(specimen.id)
                    && self
                        .active
                        .insert(specimen.id, specimen.cohort.as_ref().map_or(1, |c| c.stems))
                        .is_none()
            }
        };
        if !valid {
            return Err(Error::Invalid(
                "invalid management target, quantity or reused plant ID",
            ));
        }
        Ok(())
    }
    fn check_work(&self, run: &Run) -> Result<()> {
        let w = &run.world;
        let start = w.origin.at;
        if self.shoot_work > 0 && !w.shoot_forcing_resolved {
            return Err(Error::Invalid(
                "directional shoot requires resolved diffuse and solar beam forcing",
            ));
        }
        if self.root_count > soil::MAX_ROOT_ACCESSES {
            return Err(Error::Invalid("living root access work limit"));
        }
        let steps = ((run.garden().end_exclusive().0 - start.0) / run.step_seconds()) as u64;
        let per_step = w.capacity.len()
            + w.mesh.as_ref().map_or(0, |m| m.stores())
            + w.scenario
                .topsoil_turnover
                .as_ref()
                .map_or(0, |t| t.cells.len())
            + self.root_count
            + self.sowings;
        let optical_cells = if let Some(crown) = &w.scenario.crown_light {
            crown.sample_count()?
        } else if let Some(grid) = run.horizontal_canopy_grid() {
            grid.cells()?
        } else {
            0
        };
        let optical_work = w.extra_light_samples * (1 + self.seen.len() + optical_cells) as u64;
        let refined_per_step = w.scenario.crown_light.as_ref().map_or(0, |c| {
            optical_cells - (c.grid.columns * c.grid.rows) as usize
        });
        let estimated =
            self.irrigation_work + steps * (per_step + refined_per_step) as u64 + optical_work;
        let sky_work = w.scenario.point_leaf_sky.as_ref().map_or(0, |sky| {
            (steps + w.extra_light_samples)
                .saturating_mul(self.seen.len() as u64)
                .saturating_mul(sky.rays() + 1)
        });
        let landscape_work = w
            .scenario
            .cohort_landscape
            .as_ref()
            .map(|l| l.work_units(start, run.garden().end_exclusive()))
            .transpose()?
            .unwrap_or(0);
        w.replay_budget.check(
            steps,
            estimated
                .saturating_add(self.shoot_work)
                .saturating_add(self.radial_work)
                .saturating_add(sky_work)
                .saturating_add(landscape_work),
        )
    }
}
