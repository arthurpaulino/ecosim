//! Synthetic layered buckets. Each store holds a volume in m³, layer-major.
use super::*;
use crate::Grid;

// Total resolved accesses already charged against the living replay work budget.
pub(super) const MAX_ROOT_ACCESSES: usize = 262_144;

pub(super) fn count_accesses(total: &mut usize, additional: usize) -> Result<()> {
    *total += additional;
    if *total > MAX_ROOT_ACCESSES {
        return Err(Error::Invalid("living root access work limit"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    pub(super) root_extraction_limit: Option<RootExtractionLimit>,
    #[serde(default)]
    pub(super) texture: Option<String>,
    #[serde(default)]
    pub(super) source: Option<String>,
    pub surface_thickness_m: f64,
    pub lower: Vec<Layer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    thickness_m: f64,
    capacity_m: Vec<f64>,
    initial_water_m: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RootShare {
    pub east_cells: i32,
    pub north_cells: i32,
    pub layer: u32,
    pub parts: u32,
}
#[derive(Clone, Debug, Serialize)]
pub struct RootAccess {
    pub store: u32,
    pub parts: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LayerFlux {
    pub downward_m3: f64,
    pub uptake_m3: f64,
}

impl Profile {
    pub(super) fn append(
        &self,
        water: &mut Vec<f64>,
        capacity: &mut Vec<f64>,
        area: f64,
        physical: bool,
    ) -> Result<Vec<f64>> {
        let n = water.len();
        if (!physical && self.lower.is_empty())
            || self.lower.len() >= 32
            || n * (1 + self.lower.len()) > 262144
            || !positive(self.surface_thickness_m)
            || capacity
                .iter()
                .any(|c| *c > self.surface_thickness_m * area)
        {
            return Err(Error::Invalid(
                "layered soil size, thickness or surface capacity",
            ));
        }
        let mut depths = vec![self.surface_thickness_m];
        for layer in &self.lower {
            if !positive(layer.thickness_m)
                || layer.capacity_m.len() != n
                || layer.initial_water_m.len() != n
            {
                return Err(Error::Invalid("lower soil layer dimensions"));
            }
            let bottom = depths.last().unwrap() + layer.thickness_m;
            if !bottom.is_finite() || bottom <= *depths.last().unwrap() {
                return Err(Error::Invalid("layer bottom depth"));
            }
            depths.push(bottom);
            for (&initial, &cap) in layer.initial_water_m.iter().zip(&layer.capacity_m) {
                if !positive(cap)
                    || cap > layer.thickness_m
                    || !(0.0..=cap).contains(&initial)
                    || !positive(cap * area)
                {
                    return Err(Error::Invalid("lower soil storage or capacity"));
                }
                water.push(initial * area);
                capacity.push(cap * area);
            }
        }
        Ok(depths)
    }
}

pub(super) fn resolve_roots(
    shares: &Option<Vec<RootShare>>,
    position: [Metres; 2],
    grid: &Grid,
    target: &Grid,
    layers: usize,
) -> Result<Vec<RootAccess>> {
    let Some(shares) = shares else {
        return if layers == 1 {
            Ok(vec![])
        } else {
            Err(Error::Invalid("layered plants require root shares"))
        };
    };
    if layers == 1 || shares.is_empty() || shares.len() > 64 {
        return Err(Error::Invalid("root support size or model version"));
    }
    let mut roots = Vec::with_capacity(shares.len());
    let stem = grid
        .locate(position[0], position[1])
        .ok_or(Error::Invalid("stem outside root share grid"))?;
    let n = grid.cells()? as u32;
    for s in shares {
        let x = (stem.0 % grid.columns).checked_add_signed(s.east_cells);
        let y = (stem.0 / grid.columns).checked_add_signed(s.north_cells);
        let (Some(x), Some(y)) = (x, y) else {
            return Err(Error::Invalid("root outside grid"));
        };
        if x >= grid.columns || y >= grid.rows || s.layer as usize >= layers || s.parts == 0 {
            return Err(Error::Invalid("invalid root target or weight"));
        }
        roots.push(RootAccess {
            store: s.layer * n + y * grid.columns + x,
            parts: s.parts,
        });
    }
    roots.sort_by_key(|r| r.store);
    if roots.windows(2).any(|r| r[0].store == r[1].store) {
        return Err(Error::Invalid("duplicate root target"));
    }
    if grid.columns == target.columns && grid.rows == target.rows {
        return Ok(roots);
    }
    // Each specified weight is uniform over its original cell within one layer.
    // All intersections have the same denominator. Reduce only after combining them.
    let stride = target.cells()? as u32;
    let mut weights = BTreeMap::<u32, u64>::new();
    for r in roots {
        let layer_offset = (r.store / n) * stride;
        grid.visit_square_overlaps(CellId(r.store % n), 1, target, |cell, parts| {
            *weights.entry(layer_offset + cell.0).or_default() += u64::from(r.parts) * parts;
        })?;
    }
    let divisor = weights.values().copied().fold(0, |mut a, mut b| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    });
    weights
        .into_iter()
        .map(|(store, weight)| {
            Ok(RootAccess {
                store,
                parts: u32::try_from(weight / divisor)
                    .map_err(|_| Error::Invalid("remapped root weight exceeds u32"))?,
            })
        })
        .collect()
}

/// Resolve a plant's declared `rooting_depth_m` into per-layer root-access weights across
/// all soil layers intersecting `[0, rooting_depth_m]` at the plant's stem cell.
///
/// Weights are proportional to the thickness of each layer inside the rooting depth: roots
/// are spread evenly with depth. That is a simplification, not a measured profile; root
/// density usually falls with depth (Jackson et al. 1996). A depth below the bottom of the
/// soil is refused, so the depth a project states is the depth the roots reach. A
/// single-layer soil has no depth to resolve and the declaration has no effect there.
pub(super) fn resolve_rooting_depth(
    depth_m: f64,
    position: [Metres; 2],
    grid: &Grid,
    layer_bottoms_m: &[f64],
) -> Result<Vec<RootAccess>> {
    if !positive(depth_m) || depth_m > 100.0 {
        return Err(Error::Invalid("rooting_depth_m must be in (0, 100]"));
    }
    if layer_bottoms_m.len() <= 1 {
        return Ok(vec![]);
    }
    if depth_m > layer_bottoms_m[layer_bottoms_m.len() - 1] + 1e-9 {
        return Err(Error::Invalid(
            "rooting_depth_m is deeper than the soil profile",
        ));
    }
    let stem = grid
        .locate(position[0], position[1])
        .ok_or(Error::Invalid("stem outside soil grid"))?;
    let n = grid.cells()? as u32;
    let mut overlaps = Vec::with_capacity(layer_bottoms_m.len());
    let mut total = 0.0;
    let mut top = 0.0;
    for (layer, &bot) in layer_bottoms_m.iter().enumerate() {
        let overlap = (depth_m.min(bot) - top).max(0.0);
        if overlap > 0.0 {
            overlaps.push((layer as u32, overlap));
            total += overlap;
        }
        top = bot;
    }
    if overlaps.is_empty() || !positive(total) {
        return Err(Error::Invalid("rooting_depth_m overlaps no soil layer"));
    }
    let mut roots = Vec::with_capacity(overlaps.len());
    for (layer, overlap) in overlaps {
        let parts = ((overlap / total) * 1000.0).round().max(1.0) as u32;
        roots.push(RootAccess {
            store: layer * n + stem.0,
            parts,
        });
    }
    Ok(roots)
}

impl World {
    /// Wet soil column `cell` from the surface downward, returning downward percolation volume
    /// (`m³`) leaving layer 0.
    pub(super) fn wet_column(&self, s: &mut State, cell: usize, mut addition: f64) -> f64 {
        let mut surface_percolation = 0.0;
        let surface_cap = soil_quality::effective_surface_capacity_m3(self, s, cell);
        for (layer, store) in (cell..self.capacity.len())
            .step_by(self.cell_count)
            .enumerate()
        {
            let cap = if layer == 0 {
                surface_cap
            } else {
                self.capacity[store]
            };
            addition = fill(&mut s.soil_m3[store], cap, addition);
            if layer == 0 {
                surface_percolation = addition.max(0.0);
            }
            if let Some(flux) = s.layer_fluxes.get_mut(layer) {
                flux.downward_m3 += addition;
            }
            if addition == 0. {
                break;
            }
        }
        s.budget.drainage_m3 += addition;
        surface_percolation
    }

    pub(super) fn percolate_below_surface(&self, s: &mut State, cell: usize, mut addition: f64) {
        if let Some(flux) = s.layer_fluxes.get_mut(0) {
            flux.downward_m3 += addition;
        }
        for (layer, store) in (cell..self.capacity.len())
            .step_by(self.cell_count)
            .enumerate()
            .skip(1)
        {
            addition = fill(&mut s.soil_m3[store], self.capacity[store], addition);
            if let Some(flux) = s.layer_fluxes.get_mut(layer) {
                flux.downward_m3 += addition;
            }
            if addition == 0. {
                break;
            }
        }
        s.budget.drainage_m3 += addition;
    }
}

pub(super) fn request_water(p: &Plant, index: usize, volume: f64, out: &mut Vec<Demand<usize>>) {
    if p.root_access.is_empty() {
        out.push(Demand {
            plant: index,
            cell: p.cell,
            requested_m3: volume,
        });
        return;
    }
    let mut remaining = volume;
    let mut parts = p
        .root_access
        .iter()
        .map(|r| u64::from(r.parts))
        .sum::<u64>();
    for r in &p.root_access {
        let share = remaining * (f64::from(r.parts) / parts as f64);
        out.push(Demand {
            plant: index,
            cell: CellId(r.store),
            requested_m3: share,
        });
        remaining -= share;
        parts -= u64::from(r.parts);
    }
}

/// Immutable water volumes on the run's reporting grid at a committed boundary.
/// A window contains southwest-first cell means, including conservative projections
/// from physical soil stores when the scenario uses a separate landscape grid.
pub struct SoilWaterSnapshot {
    state: Arc<State>,
    world: Arc<World>,
}

impl Run {
    pub fn soil_water_snapshot(&self) -> SoilWaterSnapshot {
        SoilWaterSnapshot {
            state: self.snapshot(),
            world: Arc::clone(&self.world),
        }
    }
}

impl SoilWaterSnapshot {
    pub fn grid(&self) -> &Grid {
        self.world.garden.grid()
    }

    fn layer_m3(&self, layer: u32) -> Result<&[f64]> {
        self.state
            .soil_m3
            .chunks_exact(self.grid().cells()?)
            .nth(layer as usize)
            .ok_or(Error::Invalid("soil layer outside reporting grid"))
    }

    pub fn maximum_depth_m(&self, layer: u32) -> Result<f64> {
        let maximum = self.layer_m3(layer)?.iter().copied().fold(0., f64::max);
        Ok(maximum / self.grid().width_m.0.powi(2))
    }

    pub fn depths_m(
        &self,
        layer: u32,
        first: [u32; 2],
        size: [u32; 2],
    ) -> Result<impl Iterator<Item = f64> + '_> {
        let volumes = self.layer_m3(layer)?;
        let [x, y] = first;
        let [width, height] = size;
        if width == 0
            || height == 0
            || x > self.grid().columns
            || y > self.grid().rows
            || width > self.grid().columns - x
            || height > self.grid().rows - y
        {
            return Err(Error::Invalid("soil window outside reporting grid"));
        }
        let area = self.grid().width_m.0.powi(2);
        let stride = self.grid().columns as usize;
        Ok((y..y + height).flat_map(move |row| {
            let start = row as usize * stride + x as usize;
            volumes[start..start + width as usize]
                .iter()
                .map(move |v| v / area)
        }))
    }
}

/// Water in an explicitly bounded depth interval of one modeled soil column.
/// Horizontal bounds are local east/north metres, depth increases downward.
#[derive(Debug, Serialize)]
pub struct SoilSample {
    pub property_column: u32,
    pub property_row: u32,
    pub west_m: f64,
    pub east_m: f64,
    pub south_m: f64,
    pub north_m: f64,
    pub top_m: f64,
    pub bottom_m: f64,
    pub water_depth_m: f64,
    pub theta_m3_m3: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extractable_water_depth_m: Option<f64>,
    pub portions: Vec<SoilPortion>,
}

#[derive(Debug, Serialize)]
pub struct SoilPortion {
    pub layer: usize,
    pub top_m: f64,
    pub bottom_m: f64,
    pub theta_m3_m3: f64,
    pub water_depth_m: f64,
}

impl SoilWaterSnapshot {
    pub fn extraction_limit(&self) -> Option<&RootExtractionLimit> {
        self.world.extraction.as_ref().map(|m| &m.profile)
    }

    /// IDs and prescribed depths of all zones containing the proposed planting position.
    pub fn planting_zones_at(
        &self,
        east: Metres,
        north: Metres,
    ) -> impl Iterator<Item = (u32, f64)> + '_ {
        self.world
            .scenario
            .physical_soil
            .iter()
            .flat_map(move |layout| layout.zones_at(east.0, north.0))
    }

    pub fn root_zone_water(&self, id: PlantId) -> Result<RootZoneWater> {
        let plants = &self.state.plants;
        let index = plants
            .binary_search_by_key(&id, |p| p.id)
            .map_err(|_| Error::Invalid("plant absent at soil observation"))?;
        let (Some(zone), Some(mesh), Some(layout), Some(water)) = (
            plants[index].root_zone,
            &self.world.mesh,
            &self.world.scenario.physical_soil,
            &self.state.physical_water_m3,
        ) else {
            return Err(Error::Invalid(
                "plant has no prescribed physical root volume",
            ));
        };
        mesh.zone_water(zone, layout, water, self.world.extraction.as_ref())
    }

    pub fn sample_layer(&self, east: Metres, north: Metres, layer: u32) -> Result<SoilSample> {
        let index = layer as usize;
        let bottoms = &self.world.bottoms_m;
        let bottom = *bottoms
            .get(index)
            .ok_or(Error::Invalid("soil sample layer outside profile"))?;
        let top = if index == 0 { 0. } else { bottoms[index - 1] };
        self.soil_sample(east, north, Metres(top), Metres(bottom))
    }

    /// Use the finest stored water volumes. Within each volume, moisture is uniform.
    pub fn soil_sample(
        &self,
        east: Metres,
        north: Metres,
        top: Metres,
        bottom: Metres,
    ) -> Result<SoilSample> {
        let w = &self.world;
        let state = &self.state;
        let (Some(&deepest), true) = (
            w.bottoms_m.last(),
            top.0.is_finite() && bottom.0.is_finite(),
        ) else {
            return Err(Error::Invalid(
                "soil sampling requires finite depths and explicit layer thickness",
            ));
        };
        if top.0 < 0. || bottom.0 <= top.0 || bottom.0 > deepest {
            return Err(Error::Invalid("soil sample depth interval outside profile"));
        }
        let (bounds, column, stride, depths, water) = if let Some(mesh) = &w.mesh {
            let axes = &mesh.axes;
            let column = axes
                .locate(east.0, north.0)
                .ok_or(Error::Invalid("soil sample outside plot"))?;
            let bounds = axes.bounds(column);
            (
                [bounds.west_m, bounds.east_m, bounds.south_m, bounds.north_m],
                column,
                axes.column_count(),
                &axes.depth_edges_m[1..],
                state
                    .physical_water_m3
                    .as_deref()
                    .ok_or(Error::Invalid("missing physical soil stores"))?,
            )
        } else {
            let g = self.grid();
            let cell = g
                .locate(east, north)
                .ok_or(Error::Invalid("soil sample outside plot"))?
                .0;
            let x = cell % g.columns;
            let y = cell / g.columns;
            let width = g.width_m.0;
            (
                [
                    f64::from(x) * width,
                    f64::from(x + 1) * width,
                    f64::from(y) * width,
                    f64::from(y + 1) * width,
                ],
                cell as usize,
                g.cells()?,
                w.bottoms_m.as_slice(),
                state.soil_m3.as_slice(),
            )
        };
        let area = if w.mesh.is_some() {
            (bounds[1] - bounds[0]) * (bounds[3] - bounds[2])
        } else {
            w.area
        };
        let mut start = 0.;
        let mut water_depth_m = 0.;
        let mut extractable_water_depth_m = w.extraction.as_ref().map(|_| 0.);
        let mut portions = Vec::new();
        for (i, &end) in depths.iter().enumerate() {
            let lo = top.0.max(start);
            let hi = bottom.0.min(end);
            if hi > lo {
                let store = i * stride + column;
                if let (Some(model), Some(total)) = (&w.extraction, &mut extractable_water_depth_m)
                {
                    *total +=
                        model.available(store, water[store]) / area * ((hi - lo) / (end - start));
                }
                let theta = water[store] / area / (end - start);
                let depth = theta * (hi - lo);
                water_depth_m += depth;
                portions.push(SoilPortion {
                    layer: w.bottoms_m.partition_point(|&b| b <= start),
                    top_m: lo,
                    bottom_m: hi,
                    theta_m3_m3: theta,
                    water_depth_m: depth,
                });
            }
            start = end;
            if end >= bottom.0 {
                break;
            }
        }
        let g = &w.soil_property_grid;
        let property_cell = w
            .mesh
            .as_ref()
            .map_or(column, |mesh| mesh.property_cell(column)) as u32;
        Ok(SoilSample {
            property_column: property_cell % g.columns,
            property_row: property_cell / g.columns,
            west_m: bounds[0],
            east_m: bounds[1],
            south_m: bounds[2],
            north_m: bounds[3],
            top_m: top.0,
            bottom_m: bottom.0,
            water_depth_m,
            extractable_water_depth_m,
            theta_m3_m3: water_depth_m / (bottom.0 - top.0),
            portions,
        })
    }
}

impl SoilWaterSnapshot {
    /// Opening assignment on the soil-property grid, before any root-zone subdivision.
    pub fn opening_reading(
        &self,
        sample: &SoilSample,
        layer: usize,
    ) -> Option<(&SoilSurvey, &SoilReading)> {
        let key = (
            sample.property_column,
            sample.property_row,
            u32::try_from(layer).ok()?,
        );
        let &(group, index) = self.world.soil_assignments.get(&key)?;
        let survey = &self.world.scenario.initial_soil_surveys[group];
        Some((survey, &survey.readings[index]))
    }
}
