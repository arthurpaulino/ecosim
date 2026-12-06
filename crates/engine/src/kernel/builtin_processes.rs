//! Built-in ecological processes registered on the unified multi-clock `Process` bus.
//!
//! Each subsystem declares its execution phase (`ProcessPhase`), cadence (`ProcessClock`),
//! read dependencies (`StateField`), writable domains (`declares_state`), and conservation
//! invariants (`ConservedQuantity`), executing through the exact same capability-checked,
//! conservation-verified bus as external extension crates.
use super::*;
use process::{ConservedQuantity, Process, ProcessClock, ProcessContext, ProcessPhase, StateField};

pub const CORE_HYDROLOGY_PROCESS: &str = "core-hydrology";
pub const CORE_CANOPY_GROWTH_PROCESS: &str = "core-canopy-growth";
pub const ALLOMETRIC_TURNOVER_PROCESS: &str = "allometric-turnover";

/// Phase 1: rainfall admission, canopy interception, roof rain routing, layered/mesh soil
/// infiltration, surface recession targets, and bare-soil evaporation.
pub(super) struct CoreHydrologyProcess;

impl Process for CoreHydrologyProcess {
    fn id(&self) -> &'static str {
        CORE_HYDROLOGY_PROCESS
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Hydrology
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Site,
            StateField::Weather,
            StateField::Plants,
            StateField::SoilWater,
            StateField::SurfacePools,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::SoilWater,
            StateField::SurfacePools,
            StateField::Budget,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Water, ConservedQuantity::Nitrogen]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Weather)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SoilWater)?;
        let w = ctx.world();
        let s = &w.scenario;
        let opening_at = ctx.step_start();
        let (rain_depth, air_state) = {
            let conditions = ctx.conditions();
            let rain_depth = if conditions.covers(opening_at, next.at) {
                conditions.rain_rate() * s.step_seconds as f64
            } else {
                w.garden.interval_rain(opening_at, next.at)?
            };
            let air_state = s
                .water_energy_physiology
                .as_ref()
                .map(|phys| phys.step_air(conditions))
                .transpose()?;
            (rain_depth, air_state)
        };
        let rain_cell = rain_depth * w.area;
        next.budget.rain_m3 += rain_cell * w.cell_count as f64;
        let mut column_lai = Vec::new();
        if air_state.is_some() {
            column_lai.resize(w.cell_count, 0.);
            for p in &next.plants {
                column_lai[p.cell.0 as usize] += p.leaf_area_m2 / w.area;
            }
            if let Some(gc) = &next.groundcover {
                for (cell, lai) in column_lai.iter_mut().enumerate() {
                    *lai += gc.cell_lai(cell);
                }
            }
        }
        let mut wet_time = Vec::new();
        let track_perc = s.soil_quality.is_some();
        let mut percolation = if track_perc {
            vec![0.0_f64; w.cell_count]
        } else {
            Vec::new()
        };
        let roof = ctx.run().roof_at(opening_at);
        if let (Some(model), Some(phys), Some(air)) =
            (&s.wet_weather, &s.water_energy_physiology, &air_state)
        {
            if roof.is_some() {
                return Err(Error::Invalid("wet weather cannot route roof runoff"));
            }
            let (wt, perc) = model.route(w, next, rain_cell, phys, air, &column_lai)?;
            wet_time = wt;
            if track_perc {
                percolation = perc;
            }
        } else if let Some(route) = roof {
            route.apply(
                w,
                next,
                rain_depth,
                track_perc.then_some(percolation.as_mut_slice()),
            )?;
        } else if let Some(mesh) = &w.mesh {
            mesh.rain(next, rain_depth);
        } else if let Some(routed) = w.topographic_runoff.as_ref().filter(|r| r.has_slope) {
            let rain_cell = w.surface.as_ref().map_or(rain_cell, |model| {
                model.admit(rain_cell, w.cell_count, &mut next.budget)
            });
            let perc = routed.apply_overland(w, next, rain_cell);
            if track_perc {
                percolation = perc;
            }
            routed.apply_lateral_drainage(w, next, s.step_seconds);
        } else {
            let rain_cell = w.surface.as_ref().map_or(rain_cell, |model| {
                model.admit(rain_cell, w.cell_count, &mut next.budget)
            });
            if w.bottoms_m.is_empty() {
                // Single-bucket plots have one contiguous surface and no interlayer fluxes.
                for cell in 0..w.cell_count {
                    let cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
                    let drained = fill(&mut next.soil_m3[cell], cap, rain_cell);
                    next.budget.drainage_m3 += drained;
                    if drained > 0.0
                        && let Some(slot) = percolation.get_mut(cell)
                    {
                        *slot += drained;
                    }
                }
            } else {
                for cell in 0..w.cell_count {
                    let perc = w.wet_column(next, cell, rain_cell);
                    if let Some(slot) = percolation.get_mut(cell) {
                        *slot += perc;
                    }
                }
            }
        }
        if track_perc {
            soil_quality::apply_coarse_drainage(w, next, s.step_seconds, &mut percolation);
            for (cell, &perc) in percolation.iter().enumerate() {
                if perc > 1e-15 {
                    soil_quality::leach_mineral_n(w, next, cell, perc);
                }
            }
        }
        let targets = w
            .surface
            .as_ref()
            .map(|model| model.targets(&next.soil_m3, w.area, s.step_seconds))
            .transpose()?;
        if let (Some(phys), Some(air)) = (&s.water_energy_physiology, &air_state) {
            // The surface layer of a layered profile is the evaporating store. A single
            // bucket has no surface layer, and a fitted recession already contains this loss.
            if w.mesh.is_none() && w.surface.is_none() && !w.bottoms_m.is_empty() {
                let mut evaporated = 0.;
                for (cell, &lai) in column_lai.iter().enumerate() {
                    let eff_cap = soil_quality::effective_surface_capacity_m3(w, next, cell);
                    let loss = phys.soil_evaporation_m3(
                        air,
                        lai,
                        next.soil_m3[cell],
                        eff_cap,
                        w.area,
                        s.step_seconds,
                    )?;
                    let mulch_mul = next
                        .groundcover
                        .as_ref()
                        .map_or(1.0, |gc| gc.evaporation_multiplier(cell));
                    let loss =
                        loss * mulch_mul * (1. - wet_time.get(cell).map_or(0., |t| t.ground));
                    next.soil_m3[cell] -= loss;
                    evaporated += loss;
                }
                *next.budget.soil_evaporation_m3.get_or_insert(0.) += evaporated;
            }
        }
        let scratch = ctx.scratch_mut();
        scratch.step_air = air_state;
        scratch.column_lai = column_lai;
        scratch.wet_time = wet_time;
        scratch.surface_targets = targets;
        Ok(())
    }
}

/// Phase 2: canopy radiative transfer, hourly water-energy gas exchange, proportional root
/// water uptake, surface drydown settling, reserve/respiration accounting, organ/allometric
/// growth, and woody axis/shoot extension.
pub(super) struct CanopyGrowthProcess;

impl Process for CanopyGrowthProcess {
    fn id(&self) -> &'static str {
        CORE_CANOPY_GROWTH_PROCESS
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::CanopyAndGrowth
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Site,
            StateField::Weather,
            StateField::Plants,
            StateField::SoilWater,
            StateField::SurfacePools,
            StateField::OrganAllocation,
            StateField::ProcessState,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SoilWater,
            StateField::SurfacePools,
            StateField::CanopyLight,
            StateField::Budget,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Water]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Weather)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SoilWater)?;
        let (exposure, open_ppfd_step) = ctx.interval_leaf_light(next)?;
        let (w, scratch, observers) = ctx.world_and_parts();
        let s = &w.scenario;
        let step_air = scratch.step_air;
        let physiology = s.water_energy_physiology.as_ref().zip(step_air.as_ref());
        let eff_caps_storage = s
            .soil_quality
            .is_some()
            .then(|| soil_quality::effective_capacities(w, next));
        let cap_slice: &[f64] = eff_caps_storage.as_deref().unwrap_or(&w.capacity);

        let mut proposals = Vec::with_capacity(next.plants.len());
        let mut soil_betas = Vec::with_capacity(next.plants.len());
        let mut shaded_negatives = Vec::with_capacity(next.plants.len());
        let mut demands = Vec::new();
        for (index, p) in next.plants.iter().enumerate() {
            let ppfd = (p.leaf_area_m2 > 0.).then_some(exposure[index].ppfd);
            let gross_rate = exposure[index].gross;
            let (mut potential, mut respiration, mut demand, beta) =
                if let Some((phys, air)) = physiology {
                    let beta = phys.plant_soil_beta(p, &next.soil_m3, cap_slice);
                    let (pot, resp, dem) = phys.plant_step_fluxes(
                        air,
                        p,
                        exposure[index].ppfd,
                        gross_rate,
                        exposure[index].two_leaf,
                        beta,
                        scratch.column_lai[p.cell.0 as usize],
                        s.step_seconds,
                    )?;
                    (pot, resp, dem, beta)
                } else {
                    let scale = p.leaf_area_m2 * s.step_seconds as f64 * 1e-6;
                    let potential = gross_rate * scale;
                    let demand = potential * s.water_m3_per_mol_gross_c;
                    let respiration = p.effective_leaf_response.dark_respiration() * scale;
                    (potential, respiration, demand, 1.0)
                };
            soil_betas.push(beta);
            let shaded_neg = if let (Some(allom), Some(alloc), Some((sun_share, _, sh_ppfd))) = (
                &s.allometric_growth,
                &s.organ_allocation,
                exposure[index].two_leaf,
            ) && sun_share < 0.99
                && open_ppfd_step > 100.0
            {
                let (f_t, f_r, co2_f) = match physiology {
                    Some((phys, air)) => (
                        air.photosynthesis_factor(),
                        air.respiration_factor(),
                        phys.co2_vpd_factor(air.vpd_kpa()),
                    ),
                    None => (1.0, 1.0, 1.0),
                };
                let n_f = p.bio_state.as_ref().map_or(1.0, |b| b.nitrogen_factor);
                let g_sh = if f_t >= 1e-9 && sh_ppfd > 0.0 {
                    f_t * p
                        .effective_leaf_response
                        .evaluate(sh_ppfd / f_t)?
                        .gross_umol_co2_m2_s
                        * co2_f
                        * n_f
                        * beta
                } else {
                    0.0
                };
                let rule = allom.rule_for(p.form, p.leaf_profile);
                let sla_c = p
                    .profile_leaf_m2_per_mol_c
                    .unwrap_or_else(|| alloc.leaf_m2_per_mol_leaf_c());
                let r_dark = p.effective_leaf_response.dark_respiration() * f_r;
                let turn_cost = (rule.leaf_turnover_per_day / (alloc.construction_yield() * sla_c))
                    * 1.0e6
                    / 86_400.0;
                g_sh < 2.0 * r_dark + turn_cost
            } else {
                false
            };
            shaded_negatives.push(shaded_neg);
            if let Some(wet) = scratch.wet_time.get(p.cell.0 as usize) {
                potential *= 1. - wet.canopy;
                demand *= 1. - wet.canopy;
            }
            if let Some(allom) = &s.allometric_growth {
                let sink = allom.sink_factor(p);
                potential *= sink;
                demand *= sink;
            }
            if let (Some(model), Some(parts)) = (&s.organ_allocation, &p.organs) {
                respiration += match physiology {
                    Some((phys, air)) => model.woody_root_demand_scaled(
                        parts,
                        p.leaf_area_m2,
                        p.height_m,
                        phys.sapwood_mol_c_per_m2_leaf_m_height,
                        air.respiration_factor(),
                        s.step_seconds,
                    ),
                    None => model.woody_root_demand(parts, s.step_seconds),
                };
            }
            if !demand.is_finite() || !respiration.is_finite() {
                return Err(Error::Invalid("plant flux overflow"));
            }
            if demand > 0. {
                if let (Some(mesh), Some(zone)) = (&w.mesh, p.root_zone) {
                    mesh.request(zone, index, demand, &mut demands);
                } else if let Some(phys) = &s.water_energy_physiology {
                    phys.request_compensatory_water(
                        p,
                        index,
                        demand,
                        &next.soil_m3,
                        cap_slice,
                        &mut demands,
                    );
                } else {
                    soil::request_water(p, index, demand, &mut demands);
                }
            }
            proposals.push((potential, respiration, ppfd, demand));
        }
        // Each plant emits its stores in order. A stable sort by store keeps
        // requesting plants in permanent ID order for allocation and tracing.
        demands.sort_by_key(|d| d.cell.0);
        let mut delivered = vec![0.; next.plants.len()];
        observers.begin_water(&next.plants);
        for group in demands.chunk_by(|a, b| a.cell == b.cell) {
            let store = group[0].cell.0 as usize;
            let water_val = next.physical_water_m3.as_ref().unwrap_or(&next.soil_m3)[store];
            let available = match (&w.extraction, &s.water_energy_physiology) {
                (Some(model), _) => model.available(store, water_val),
                // Roots stop extracting at wilting point unless a measured limit is declared.
                (None, Some(phys)) if w.mesh.is_none() => {
                    phys.extractable_m3(water_val, cap_slice[store])
                }
                _ => water_val,
            };
            let layer = w
                .mesh
                .as_ref()
                .map_or(store / w.cell_count, |m| m.layer(store));
            let used = observers.allocate_group(
                store,
                layer,
                group,
                &next.plants,
                available,
                &mut delivered,
            )?;
            next.physical_water_m3.as_mut().unwrap_or(&mut next.soil_m3)[store] -= used;
            if let Some(flux) = next.layer_fluxes.get_mut(layer) {
                flux.uptake_m3 += used;
            }
            next.budget.transpiration_m3 += used;
        }
        if let Some(targets) = scratch.surface_targets.take() {
            surface::Surface::settle(next, targets);
        }
        let day_end = (next.at.0 - w.origin.at.0) % 86400 == 0;
        let dt_days = s.step_seconds as f64 / 86_400.0;
        let mut unpaid_this_step = Vec::with_capacity(next.plants.len());
        let mut gross_by_plant = Vec::with_capacity(next.plants.len());
        let mut grew_wood = Vec::with_capacity(next.plants.len());
        let mut repro_deposits: Vec<(u32, f64)> = Vec::new();
        for (index, ((p, (potential, respiration, ppfd, demand)), received)) in next
            .plants
            .iter_mut()
            .zip(proposals)
            .zip(delivered)
            .enumerate()
        {
            p.sampled_ppfd = ppfd;
            p.last_water_fraction = (demand > 0.).then(|| (received / demand).min(1.));
            let gross = potential * p.last_water_fraction.unwrap_or(0.);
            gross_by_plant.push(gross);
            if let Some(bio) = &mut p.bio_state {
                bio.update_memory(
                    soil_betas[index],
                    open_ppfd_step,
                    exposure[index].ppfd,
                    dt_days,
                );
            }
            observers.record_foliage(p, s.step_seconds, potential, gross);
            p.received_m3 += received;
            p.unmet_m3 += (demand - received).max(0.);
            p.reserve_mol_c += gross;
            let paid = respiration.min(p.reserve_mol_c);
            p.reserve_mol_c -= paid;
            let unpaid = respiration - paid;
            p.unmet_respiration_mol_c += unpaid;
            unpaid_this_step.push(unpaid);
            let growth = if let Some(net) = &mut p.daily_net_before_construction_mol_c {
                *net += gross - respiration;
                if !net.is_finite() {
                    return Err(Error::Invalid("daily allocation balance overflow"));
                }
                if day_end {
                    let available = std::mem::take(net).max(0.);
                    (available * s.growth_fraction).min(p.reserve_mol_c)
                } else {
                    0.
                }
            } else {
                (gross - paid).max(0.) * s.growth_fraction
            };
            let previous_wood = p
                .organs
                .as_ref()
                .map_or(p.structural_mol_c, |o| o.wood_mol_c);
            if let (Some(allom), Some(model)) = (&s.allometric_growth, &s.organ_allocation) {
                if let Some(parts) = &mut p.organs {
                    parts.paid_maintenance_mol_c += paid;
                }
                let dormant = seasonal_canopy::is_plant_dormant_in(&next.process_states, p.id);
                let (spend, construction_resp, repro_built) = allom.grow(
                    p,
                    model,
                    dormant,
                    soil_betas[index],
                    shaded_negatives[index],
                )?;
                p.reserve_mol_c -= spend;
                next.budget.respiration_mol_c += construction_resp;
                if repro_built > 0.0 {
                    repro_deposits.push((w.litter_key(p)?, repro_built));
                }
            } else {
                p.reserve_mol_c -= growth;
                if let (Some(model), Some(parts)) = (&s.organ_allocation, &mut p.organs) {
                    parts.paid_maintenance_mol_c += paid;
                    next.budget.respiration_mol_c += model.grow(parts, growth);
                    p.structural_mol_c = parts.total();
                } else {
                    p.structural_mol_c += growth;
                }
            }
            let new_wood = p
                .organs
                .as_ref()
                .map_or(p.structural_mol_c, |o| o.wood_mol_c);
            grew_wood.push(new_wood > previous_wood);
            if let Some(axis) = &mut p.radial_axis
                && new_wood > previous_wood
            {
                let duration = if p.daily_net_before_construction_mol_c.is_some() {
                    (next.at.0 - p.planted_at.0).min(86400)
                } else {
                    s.step_seconds
                };
                let response = s
                    .woody_architecture
                    .as_ref()
                    .and_then(|lib| lib.radial_response(p.woody_profile))
                    .expect("validated radial axis");
                axis.advance(response, duration)?;
            }
            if let Some(response) = s
                .woody_architecture
                .as_ref()
                .and_then(|l| l.response(p.woody_profile))
            {
                let height = s.scaled_height(p);
                p.leader.as_mut().expect("instantiated leader").extend(
                    response,
                    height,
                    potential,
                    respiration,
                )?;
            }
            next.budget.assimilation_mol_c += gross;
            next.budget.respiration_mol_c += paid;
        }
        if !repro_deposits.is_empty() {
            let n = next.nitrogen.get_or_insert_with(Nitrogen::default);
            for (key, amt) in repro_deposits {
                n.surface.entry(key).or_default().residue_mol_c += amt;
            }
        }
        scratch.soil_betas = soil_betas;
        scratch.shaded_negatives = shaded_negatives;
        scratch.unpaid_this_step = unpaid_this_step;
        scratch.gross_by_plant = gross_by_plant;
        scratch.grew_wood = grew_wood;
        Ok(())
    }
}

/// Phase 3a: allometric leaf, fine-root, and living-sapwood turnover into surface litter/residue.
pub(super) struct AllometricTurnoverProcess;

impl Process for AllometricTurnoverProcess {
    fn id(&self) -> &'static str {
        ALLOMETRIC_TURNOVER_PROCESS
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::PhysiologyFeedback
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::SurfacePools]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::SurfacePools]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Nitrogen]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SurfacePools)?;
        let w = ctx.world();
        let s = &w.scenario;
        if let Some(allom) = &s.allometric_growth {
            let sapwood_factor = s
                .water_energy_physiology
                .as_ref()
                .map_or(6.6, |phys| phys.sapwood_mol_c_per_m2_leaf_m_height);
            let scratch = ctx.scratch();
            allom.apply_turnover(
                w,
                next,
                s.step_seconds,
                s.leaf_decay.is_some(),
                Some(&scratch.soil_betas),
                Some(&scratch.shaded_negatives),
                sapwood_factor,
            )?;
        }
        Ok(())
    }
}

/// Phase 3b: stoichiometric root nitrogen uptake, symbiotic fixation, and foliar-N feedback.
pub(super) struct NitrogenLimitationProcess;

impl Process for NitrogenLimitationProcess {
    fn id(&self) -> &'static str {
        NITROGEN_LIMITATION_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::PhysiologyFeedback
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::SurfacePools]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::SurfacePools]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Nitrogen]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SurfacePools)?;
        let w = ctx.world();
        if let Some(nlim) = &w.scenario.nitrogen_limitation {
            nlim.advance(
                w,
                next,
                w.scenario.step_seconds,
                &ctx.scratch().gross_by_plant,
            )?;
        }
        Ok(())
    }
}

/// Phase 3c: post-pruning crown regrowth, wall clearance, and neighbour crown-shyness.
pub(super) struct CrownPlasticityProcess;

impl Process for CrownPlasticityProcess {
    fn id(&self) -> &'static str {
        CROWN_PLASTICITY_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::PhysiologyFeedback
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Site, StateField::Plants]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Plants]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
            ConservedQuantity::Seeds,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Site)?;
        ctx.require_read(StateField::Plants)?;
        let w = ctx.world();
        if let Some(cp) = &w.scenario.crown_plasticity {
            cp.advance(w, next, w.scenario.step_seconds, &ctx.scratch().grew_wood)?;
        }
        Ok(())
    }
}

/// Phase 3d: carbon-starvation, hydraulic-failure, and frost dieback/mortality.
pub(super) struct PhysiologicalMortalityProcess;

impl Process for PhysiologicalMortalityProcess {
    fn id(&self) -> &'static str {
        PHYSIOLOGICAL_MORTALITY_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::PhysiologyFeedback
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Weather,
            StateField::Plants,
            StateField::SurfacePools,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SurfacePools,
            StateField::Demography,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Weather)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SurfacePools)?;
        let w = ctx.world();
        if let Some(mort) = &w.scenario.physiological_mortality {
            let air_temp_c = ctx
                .scratch()
                .step_air
                .as_ref()
                .map(|air| air.temp_c())
                .or_else(|| {
                    ctx.conditions()
                        .weather_interval()
                        .air
                        .and_then(|a| a.dry_bulb_k)
                        .map(|k| k - 273.15)
                });
            let scratch = ctx.scratch();
            mort.advance(
                w,
                next,
                w.scenario.step_seconds,
                air_temp_c,
                &scratch.soil_betas,
                &scratch.unpaid_this_step,
            )?;
        }
        Ok(())
    }
}

/// Phase 6a: flowering exposure and pollination assessment.
pub(super) struct PollinationProcess;

impl Process for PollinationProcess {
    fn id(&self) -> &'static str {
        POLLINATION_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Demography
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Plants, StateField::Demography]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Demography]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
            ConservedQuantity::Seeds,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::Demography)?;
        let w = ctx.world();
        if let Some(model) = &w.scenario.pollination {
            model.assess(ctx.step_start(), next, w.scenario.habitat_movement.as_ref())?;
        }
        Ok(())
    }
}

/// Phase 6b: fauna movement among physical habitat patches and animal seed carriage.
pub(super) struct HabitatMovementProcess;

impl Process for HabitatMovementProcess {
    fn id(&self) -> &'static str {
        FAUNA_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Demography
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[StateField::Site, StateField::Plants, StateField::Demography]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::Demography, StateField::SurfacePools]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
            ConservedQuantity::Seeds,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Site)?;
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::Demography)?;
        let (w, _, observers) = ctx.world_and_parts();
        if let Some(model) = &w.scenario.habitat_movement {
            model.advance(w, next, observers.movements_mut())?;
        }
        Ok(())
    }
}

/// Phase 6c: survival censuses, maternal seed crops, seed bank transfers, and recruitment.
pub(super) struct DemographyProcess;

impl Process for DemographyProcess {
    fn id(&self) -> &'static str {
        DEMOGRAPHY_MODEL
    }

    fn phase(&self) -> ProcessPhase {
        ProcessPhase::Demography
    }

    fn is_builtin(&self) -> bool {
        true
    }

    fn clock(&self) -> ProcessClock {
        ProcessClock::EveryStep
    }

    fn reads(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SurfacePools,
            StateField::Demography,
        ]
    }

    fn declares_state(&self) -> &'static [StateField] {
        &[
            StateField::Plants,
            StateField::SurfacePools,
            StateField::Budget,
            StateField::Demography,
        ]
    }

    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[
            ConservedQuantity::Carbon,
            ConservedQuantity::Water,
            ConservedQuantity::Nitrogen,
            ConservedQuantity::Stems,
            ConservedQuantity::Seeds,
        ]
    }

    fn step(&self, ctx: &mut ProcessContext<'_>, next: &mut State) -> Result<()> {
        ctx.require_read(StateField::Plants)?;
        ctx.require_read(StateField::SurfacePools)?;
        ctx.require_read(StateField::Demography)?;
        let w = ctx.world();
        if let Some(d) = &w.scenario.demography {
            d.advance(w, next)?;
        }
        Ok(())
    }
}
