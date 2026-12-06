//! Attribute realized water allocations to the soil footprint and the stem position.
use super::*;

#[derive(Debug, Serialize)]
pub struct AreaWaterUse {
    pub bounds: PlotRect,
    pub soil_storage: Vec<AreaLayerWater>,
    pub rooted_foliage: FoliageExposure,
    /// Union of horizontal soil columns that plants rooted here requested water from.
    /// Includes portions outside the rectangle, counted once across all layers and dates.
    pub requested_soil_footprint_m2: f64,
    pub rooted_requested_m3: f64,
    pub rooted_received_m3: f64,
    pub rooted_unmet_m3: f64,
    pub soil_withdrawal_m3: f64,
    pub received_from_outside_soil_m3: f64,
    pub supplied_to_outside_plants_m3: f64,
}

/// Water beneath the reporting rectangle, including soil outside any root zone.
#[derive(Debug, Default, Serialize)]
pub struct AreaLayerWater {
    pub bottom_m: Option<f64>,
    pub opening_m3: f64,
    pub closing_m3: f64,
}

/// Integrals over the leaves of plants whose stems are inside the rectangle.
/// Uses the leaf area entering each step and the light used for growth.
#[derive(Debug, Default, Serialize)]
pub struct FoliageExposure {
    pub leaf_area_time_m2_s: f64,
    pub sampled_photons_mol: f64,
    pub potential_assimilation_mol_c: f64,
    pub assimilation_mol_c: f64,
}

impl FoliageExposure {
    fn add(&mut self, flux: &Self) {
        self.leaf_area_time_m2_s += flux.leaf_area_time_m2_s;
        self.sampled_photons_mol += flux.sampled_photons_mol;
        self.potential_assimilation_mol_c += flux.potential_assimilation_mol_c;
        self.assimilation_mol_c += flux.assimilation_mol_c;
    }
    fn finite(&self) -> bool {
        self.leaf_area_time_m2_s.is_finite()
            && self.sampled_photons_mol.is_finite()
            && self.potential_assimilation_mol_c.is_finite()
            && self.assimilation_mol_c.is_finite()
    }
}

#[derive(Debug, Serialize)]
pub struct PlanningWaterReport {
    pub format: &'static str,
    pub start_utc_s: Tick,
    pub end_utc_s: Tick,
    pub plot_transpiration_m3: f64,
    pub areas: Vec<AreaWaterUse>,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub opening_state_sha256: String,
    pub closing_state_sha256: String,
    pub report_code_sha256: String,
}

// Retain only column/position pairs that actually requested water. All horizons
// contribute to the column. A removed tree's earlier allocations remain here.
pub(super) struct AreaTrace {
    stride: usize,
    columns: BTreeMap<usize, BTreeMap<(u64, u64), RootAllocation>>,
    foliage: BTreeMap<(u64, u64), FoliageExposure>,
}

#[derive(Default)]
struct RootAllocation {
    requested_m3: f64,
    received_m3: f64,
    unmet_m3: f64,
}

impl AreaTrace {
    pub(super) fn record_foliage(
        &mut self,
        plant: &Plant,
        seconds: i64,
        potential: f64,
        gross: f64,
    ) {
        let Some(ppfd) = plant.sampled_ppfd else {
            return;
        };
        let leaf_area_time = plant.leaf_area_m2 * seconds as f64;
        self.foliage
            .entry((plant.east_m.to_bits(), plant.north_m.to_bits()))
            .or_default()
            .add(&FoliageExposure {
                leaf_area_time_m2_s: leaf_area_time,
                sampled_photons_mol: ppfd * 1e-6 * leaf_area_time,
                potential_assimilation_mol_c: potential,
                assimilation_mol_c: gross,
            });
    }
    pub(super) fn record(&mut self, store: usize, plant: &Plant, requested: f64, received: f64) {
        if requested > 0. {
            let stems = self.columns.entry(store % self.stride).or_default();
            let use_here = stems
                .entry((plant.east_m.to_bits(), plant.north_m.to_bits()))
                .or_default();
            use_here.requested_m3 += requested;
            use_here.received_m3 += received;
            use_here.unmet_m3 += requested - received;
        }
    }

    fn report(
        &self,
        run: &Run,
        opening: &State,
        bounds: PlotRect,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<AreaWaterUse> {
        let mut area = AreaWaterUse {
            bounds,
            soil_storage: self.soil_storage(run, opening, bounds, cancelled)?,
            rooted_foliage: FoliageExposure::default(),
            requested_soil_footprint_m2: 0.,
            rooted_requested_m3: 0.,
            rooted_received_m3: 0.,
            rooted_unmet_m3: 0.,
            soil_withdrawal_m3: 0.,
            received_from_outside_soil_m3: 0.,
            supplied_to_outside_plants_m3: 0.,
        };
        for (&(east, north), flux) in &self.foliage {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            if bounds.contains(f64::from_bits(east), f64::from_bits(north)) {
                area.rooted_foliage.add(flux);
            }
        }
        for (&column, stems) in &self.columns {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let cell = run.water_column_bounds(column);
            let mut requested_here = false;
            let fraction = bounds
                .intersection(cell)
                .map_or(0., |part| part.area() / cell.area());
            for (&(east, north), flow) in stems {
                let local = fraction * flow.received_m3;
                area.soil_withdrawal_m3 += local;
                if bounds.contains(f64::from_bits(east), f64::from_bits(north)) {
                    requested_here = true;
                    area.rooted_requested_m3 += flow.requested_m3;
                    area.rooted_received_m3 += flow.received_m3;
                    area.rooted_unmet_m3 += flow.unmet_m3;
                    area.received_from_outside_soil_m3 += flow.received_m3 - local;
                } else {
                    area.supplied_to_outside_plants_m3 += local;
                }
            }
            if requested_here {
                area.requested_soil_footprint_m2 += cell.area();
            }
        }
        if !area.rooted_requested_m3.is_finite()
            || !area.rooted_received_m3.is_finite()
            || !area.soil_withdrawal_m3.is_finite()
            || !area.rooted_foliage.finite()
        {
            return Err(Error::Invalid("planning area water overflow"));
        }
        Ok(area)
    }

    fn soil_storage(
        &self,
        run: &Run,
        opening: &State,
        bounds: PlotRect,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Vec<AreaLayerWater>> {
        let world = &run.world;
        let mesh = world.mesh.as_ref();
        let closing = run.state();
        let before = opening
            .physical_water_m3
            .as_deref()
            .unwrap_or(&opening.soil_m3);
        let after = closing
            .physical_water_m3
            .as_deref()
            .unwrap_or(&closing.soil_m3);
        let mut layers: Vec<_> = (0..world.bottoms_m.len().max(1))
            .map(|i| AreaLayerWater {
                bottom_m: world.bottoms_m.get(i).copied(),
                ..Default::default()
            })
            .collect();
        let mut accumulate = |column| -> Result<()> {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let cell = run.water_column_bounds(column);
            let Some(part) = cell.intersection(bounds) else {
                return Ok(());
            };
            let share = part.area() / cell.area();
            for store in (column..before.len()).step_by(self.stride) {
                let layer = mesh.map_or_else(|| store / self.stride, |m| m.layer(store));
                layers[layer].opening_m3 += before[store] * share;
                layers[layer].closing_m3 += after[store] * share;
            }
            Ok(())
        };
        if let Some(mesh) = mesh {
            for column in mesh.axes.overlapping(bounds) {
                accumulate(column)?;
            }
        } else {
            let grid = run.garden().grid();
            // Allow for division rounding a coordinate across an edge. Intersect below.
            let span = |count: u32, lo: f64, hi: f64| {
                ((lo / grid.width_m.0) as usize).saturating_sub(1)
                    ..((hi / grid.width_m.0) as usize + 2).min(count as usize)
            };
            for y in span(grid.rows, bounds.south_m, bounds.north_m) {
                for x in span(grid.columns, bounds.west_m, bounds.east_m) {
                    accumulate(y * grid.columns as usize + x)?;
                }
            }
        }
        Ok(layers)
    }
}

impl Run {
    fn water_column_bounds(&self, column: usize) -> PlotRect {
        if let Some(mesh) = &self.world.mesh {
            mesh.axes.bounds(column)
        } else {
            let grid = self.garden().grid();
            let (x, y) = (
                column % grid.columns as usize,
                column / grid.columns as usize,
            );
            let w = grid.width_m.0;
            PlotRect {
                west_m: x as f64 * w,
                east_m: (x + 1) as f64 * w,
                south_m: y as f64 * w,
                north_m: (y + 1) as f64 * w,
            }
        }
    }

    /// Replay all areas together. Stems belong to the rectangle containing their
    /// representative position. A boundary cutting a soil column divides its
    /// withdrawal by horizontal area, consistent with the homogeneous water store.
    pub fn planning_water_use(
        &self,
        start: Tick,
        end: Tick,
        bounds: &[PlotRect],
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<PlanningWaterReport> {
        if bounds.is_empty() || bounds.iter().any(|r| !r.within_plot(self.garden().grid())) {
            return Err(Error::Invalid(
                "supply planning rectangles of positive area within the plot",
            ));
        }
        if start < self.garden().start()
            || start >= end
            || end > self.state().at
            || (end.0 - self.garden().start().0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "planning water requires ordered committed boundaries through the cursor",
            ));
        }
        let mut run = self.clone();
        let opening = run.seek_interruptible(start, &mut cancelled)?;
        let opening_state_sha256 = opening.hash()?;
        let opening_transpiration = opening.budget.transpiration_m3;
        let opening_state = run.snapshot();
        let stride = self
            .world
            .mesh
            .as_ref()
            .map_or(self.world.cell_count, |m| m.axes.column_count());
        let mut trace = AreaTrace {
            stride,
            columns: BTreeMap::new(),
            foliage: BTreeMap::new(),
        };
        while run.state().at < end {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            run.current = Arc::new(run.advance(
                None,
                None,
                Some(water_use::WaterObservation::Areas(&mut trace)),
                &mut cancelled,
            )?);
        }
        let mut areas = Vec::with_capacity(bounds.len());
        for &rect in bounds {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            areas.push(trace.report(&run, &opening_state, rect, &mut cancelled)?);
        }
        Ok(PlanningWaterReport {
            format: "planning-water-use",
            start_utc_s: start,
            end_utc_s: end,
            plot_transpiration_m3: run.state().budget.transpiration_m3 - opening_transpiration,
            areas,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            opening_state_sha256,
            closing_state_sha256: run.state().hash()?,
            report_code_sha256: checksum(include_bytes!("area_water.rs")),
        })
    }
}
