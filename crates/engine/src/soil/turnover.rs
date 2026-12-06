//! Active topsoil organic C/N mineralization and detrital incorporation (`active-topsoil-turnover`).
//!
//! Sources: Sierra et al. (2015) temperature/moisture decomposition sensitivities; Gregory et al. (2016)
//! Highfield topsoil stock benchmarks.
//! Limits: first-order `Q10` + linear surface-bucket wetness response driven by air temperature;
//! rate constants and active fraction are explicit scenario inputs.
use super::*;
use process::{ConservedQuantity, Process, ProcessClock, ProcessContext, StateField};

pub const COUPLED_TOPSOIL_MODEL: &str = "active-topsoil-turnover";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DetritusRates {
    nonwoody_per_day_at_reference: f64,
    wood_per_day_at_reference: f64,
    retained_c_fraction: f64,
}

#[derive(Clone, Default, Debug, Serialize)]
pub struct DetritusTransfers {
    pub incorporated_mol_c: f64,
    pub respired_mol_c: f64,
    pub transferred_organic_mg_n: u64,
    /// Fraction still counted in residue until a whole mg can be transferred.
    pub pending_organic_mg_n: f64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TopsoilTurnover {
    model: String,
    detritus: DetritusRates,
    provenance: String,
    surface_depth_m: f64,
    per_day_at_reference: f64,
    reference_temperature_k: f64,
    q10: f64,
    pub(super) cells: Vec<OpeningStock>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpeningStock {
    cell: CellId,
    active_mol_c: f64,
    organic_mg_n: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActiveTopsoil {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detritus: Option<DetritusTransfers>,
    pub active_mol_c: f64,
    pub organic_mg_n: u64,
    /// Accrued release still retained in the organic stock until a whole mg can move.
    pub pending_mineral_mg_n: f64,
    pub respired_mol_c: f64,
}

impl TopsoilTurnover {
    pub(super) fn initialize(&self, s: &Scenario, g: &Garden) -> Result<Nitrogen> {
        if self.model != COUPLED_TOPSOIL_MODEL
            || self.provenance.trim().is_empty()
            || !self.per_day_at_reference.is_finite()
            || self.per_day_at_reference < 0.
            || !positive(self.reference_temperature_k)
            || !self.q10.is_finite()
            || self.q10 < 1.
            || self.cells.is_empty()
        {
            return Err(Error::Invalid(
                "invalid active topsoil model, rate, provenance or inventory",
            ));
        }
        if s.soil_profile.as_ref().map(|p| p.surface_thickness_m) != Some(self.surface_depth_m)
            || s.physical_soil.is_some()
            || s.nitrogen_tiles.is_some()
        {
            return Err(Error::Invalid(
                "active topsoil requires matching surface layer depth and co-located water and N cells",
            ));
        }
        if s.leaf_decay.is_some() {
            return Err(Error::Invalid(
                "coupled topsoil and litterbag disappearance would consume the same leaves",
            ));
        }
        if [
            self.detritus.nonwoody_per_day_at_reference,
            self.detritus.wood_per_day_at_reference,
        ]
        .iter()
        .any(|k| !k.is_finite() || *k < 0.)
            || !positive(self.detritus.retained_c_fraction)
            || self.detritus.retained_c_fraction > 1.
        {
            return Err(Error::Invalid(
                "invalid detritus rates or retained carbon fraction",
            ));
        }
        let mut at = g.start();
        while at < g.end_exclusive() {
            let record = g.weather_at_boundary(at)?;
            self.temperature_factor(record)?;
            at = record.end;
        }
        let cells = g.grid().cells()?;
        let mut n = Nitrogen::default();
        for opening in &self.cells {
            if opening.cell.0 as usize >= cells
                || !(positive(opening.active_mol_c)
                    || (opening.active_mol_c == 0. && opening.organic_mg_n == 0))
                || n.surface.contains_key(&opening.cell.0)
            {
                return Err(Error::Invalid("invalid or duplicate active topsoil cell"));
            }
            n.opening_organic_mg_n += u64::from(opening.organic_mg_n);
            n.surface.entry(opening.cell.0).or_default().active_topsoil = Some(ActiveTopsoil {
                detritus: Some(DetritusTransfers::default()),
                active_mol_c: opening.active_mol_c,
                organic_mg_n: u64::from(opening.organic_mg_n),
                pending_mineral_mg_n: 0.,
                respired_mol_c: 0.,
            });
        }
        Ok(n)
    }

    fn temperature_factor(&self, record: crate::garden::WeatherInterval) -> Result<f64> {
        let t = record.air.and_then(|a| a.dry_bulb_k).ok_or(Error::Invalid(
            "active topsoil requires air temperature for every interval",
        ))?;
        let factor = self.q10.powf((t - self.reference_temperature_k) / 10.);
        if !factor.is_finite() {
            return Err(Error::Invalid(
                "soil temperature response outside numeric range",
            ));
        }
        Ok(factor)
    }
}

impl Process for TopsoilTurnover {
    fn id(&self) -> &'static str {
        COUPLED_TOPSOIL_MODEL
    }
    fn phase(&self) -> process::ProcessPhase {
        process::ProcessPhase::BiogeochemistryAndLandscape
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
            StateField::SoilWater,
            StateField::SurfacePools,
            StateField::Site,
        ]
    }
    fn declares_state(&self) -> &'static [StateField] {
        &[StateField::SurfacePools, StateField::Budget]
    }
    fn conserves(&self) -> &'static [ConservedQuantity] {
        &[ConservedQuantity::Carbon, ConservedQuantity::Nitrogen]
    }
    fn component_hashes(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([(
            COUPLED_TOPSOIL_MODEL,
            checksum(include_bytes!("turnover.rs")),
        )])
    }
    fn step(&self, ctx: &mut ProcessContext<'_>, state: &mut State) -> Result<()> {
        let mut at = ctx.step_start();
        let mut exposure = 0.;
        while at < ctx.step_end() {
            let record = ctx.garden()?.weather_at_boundary(at)?;
            let end = Tick(record.end.0.min(ctx.step_end().0));
            exposure += self.temperature_factor(record)? * ((end.0 - at.0) as f64 / 86400.);
            at = end;
        }
        let soil_exposure = exposure * self.per_day_at_reference;
        if !soil_exposure.is_finite() {
            return Err(Error::Invalid("soil exposure outside numeric range"));
        }
        let n = state
            .nitrogen
            .as_mut()
            .ok_or(Error::Invalid("missing active topsoil inventory"))?;
        let mut ordered_cells: Vec<u32> = Vec::with_capacity(n.surface.len().max(self.cells.len()));
        for opening in &self.cells {
            ordered_cells.push(opening.cell.0);
        }
        if n.surface.len() > self.cells.len() {
            for (&cell_id, pool) in &n.surface {
                if pool.active_topsoil.is_some()
                    && !self.cells.iter().any(|o| o.cell.0 == cell_id)
                    && (cell_id as usize) < ctx.world().cell_count
                {
                    ordered_cells.push(cell_id);
                }
            }
        }
        for cell_id in ordered_cells {
            let cell = cell_id as usize;
            let pool = n
                .surface
                .get_mut(&cell_id)
                .ok_or(Error::Invalid("missing active topsoil cell"))?;
            let soil = pool
                .active_topsoil
                .as_mut()
                .ok_or(Error::Invalid("missing active topsoil stock"))?;
            let eff_cap = soil_quality::effective_surface_capacity_from_active(
                ctx.world(),
                cell,
                soil.active_mol_c,
            );
            let wet = (state.soil_m3[cell] / eff_cap).clamp(0., 1.);
            let fraction = -(-soil_exposure * wet).exp_m1();
            let lost = soil.active_mol_c * fraction;
            soil.active_mol_c -= lost;
            soil.respired_mol_c += lost;
            state.budget.respiration_mol_c += lost;
            let organic = soil.organic_mg_n as f64;
            let available =
                soil.pending_mineral_mg_n + (organic - soil.pending_mineral_mg_n) * fraction;
            let released = available.floor() as u64;
            soil.pending_mineral_mg_n = available - released as f64;
            soil.organic_mg_n -= released;
            pool.mineral_mg_n += released;
            n.mineralized_mg_n += released;
            if let Some(previous) = ctx.opening_surface(cell_id)? {
                state.budget.respiration_mol_c +=
                    self.detritus.transfer(previous, pool, exposure * wet)?;
            }
        }
        Ok(())
    }
}

impl SurfacePools {
    pub(super) fn couples_detritus(&self) -> bool {
        self.active_topsoil
            .as_ref()
            .is_some_and(|s| s.detritus.is_some())
    }
}

impl DetritusRates {
    /// Only substrate already present at the opening can have aged during this interval.
    fn transfer(
        &self,
        opening: &SurfacePools,
        pool: &mut SurfacePools,
        exposure_days: f64,
    ) -> Result<f64> {
        let fraction = |rate: f64| -(-(rate * exposure_days)).exp_m1();
        let fast = fraction(self.nonwoody_per_day_at_reference);
        let slow = fraction(self.wood_per_day_at_reference);
        let leaf = opening
            .leaf_litter
            .as_ref()
            .map_or(0., |p| p.remaining_mol_c);
        let (wood, roots) = opening
            .dead_tissues
            .as_ref()
            .map_or((0., 0.), |p| (p.wood_mol_c, p.roots_mol_c));
        let total = opening.residue_mol_c + leaf + roots + wood;
        if total == 0. {
            return Ok(0.);
        }
        let lost = opening.residue_mol_c * fast + leaf * fast + roots * fast + wood * slow;
        pool.residue_mol_c -= opening.residue_mol_c * fast;
        if let Some(p) = &mut pool.leaf_litter {
            p.remaining_mol_c -= leaf * fast;
        }
        if let Some(p) = &mut pool.dead_tissues {
            p.roots_mol_c -= roots * fast;
            p.wood_mol_c -= wood * slow;
        }
        let soil = pool
            .active_topsoil
            .as_mut()
            .ok_or(Error::Invalid("missing active topsoil"))?;
        let t = soil
            .detritus
            .as_mut()
            .ok_or(Error::Invalid("missing detritus ledger"))?;
        let retained = lost * self.retained_c_fraction;
        let respired = lost - retained;
        t.incorporated_mol_c += retained;
        t.respired_mol_c += respired;
        soil.active_mol_c += retained;
        // Tracked N is pooled across residues. Hold it in the retained organic material.
        let organic = opening.residue_mg_n as f64;
        let available = (t.pending_organic_mg_n
            + (organic - t.pending_organic_mg_n) * (lost / total).clamp(0., 1.))
        .min(organic);
        let moved = available.floor() as u64;
        t.pending_organic_mg_n = available - moved as f64;
        pool.residue_mg_n -= moved;
        soil.organic_mg_n += moved;
        t.transferred_organic_mg_n += moved;
        Ok(respired)
    }
}
