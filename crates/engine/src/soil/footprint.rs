//! Plot-local finite volumes for prescribed, stationary rooting zones.
use super::*;
use crate::Grid;

pub const FOOTPRINT_MODEL: &str = "physical-root-zones";

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub west_m: f64,
    pub east_m: f64,
    pub south_m: f64,
    pub north_m: f64,
}

impl Rect {
    pub(super) fn contains(&self, x: f64, y: f64) -> bool {
        self.west_m <= x && x < self.east_m && self.south_m <= y && y < self.north_m
    }
    pub(super) fn area(&self) -> f64 {
        (self.east_m - self.west_m) * (self.north_m - self.south_m)
    }
    pub(super) fn within_plot(&self, grid: &Grid) -> bool {
        self.west_m >= 0.
            && self.south_m >= 0.
            && self.west_m < self.east_m
            && self.south_m < self.north_m
            && self.east_m <= f64::from(grid.columns) * grid.width_m.0
            && self.north_m <= f64::from(grid.rows) * grid.width_m.0
            && positive(self.area())
    }
    pub(super) fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self {
            west_m: self.west_m.max(other.west_m),
            east_m: self.east_m.min(other.east_m),
            south_m: self.south_m.max(other.south_m),
            north_m: self.north_m.min(other.north_m),
        };
        (rect.west_m < rect.east_m && rect.south_m < rect.north_m && positive(rect.area()))
            .then_some(rect)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    area: Rect,
    depth_m: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    model: String,
    #[serde(default)]
    subdivision: Subdivision,
    pub(super) landscape_grid: Option<Grid>,
    zones: BTreeMap<u32, Zone>,
    pub(super) irrigation_areas: BTreeMap<u32, Rect>,
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Subdivision {
    #[default]
    PlotWide,
    CellLocal,
}

impl Layout {
    pub(super) fn zones_at(&self, east: f64, north: f64) -> impl Iterator<Item = (u32, f64)> + '_ {
        self.zones
            .iter()
            .filter(move |(_, zone)| zone.area.contains(east, north))
            .map(|(&id, zone)| (id, zone.depth_m))
    }

    pub(super) fn contains_point(&self, id: u32, x: f64, y: f64) -> bool {
        self.zones.get(&id).is_some_and(|z| z.area.contains(x, y))
    }
}

struct Column {
    cell: usize,
    property_cell: usize,
    area: f64,
}

/// Horizontal base tiles and optional tile-local cuts. Base tiles and their
/// subcolumns are each ordered west to east, then south to north.
#[derive(Serialize)]
pub struct SoilMeshAxes {
    #[serde(flatten)]
    base: Plane,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    refined_tiles: BTreeMap<usize, Plane>,
    pub(super) depth_edges_m: Vec<f64>,
    // Prefix sums for variable column counts. Omitted for a regular mesh.
    #[serde(skip)]
    offsets: Vec<usize>,
}

#[derive(Serialize)]
struct Plane {
    east_edges_m: Vec<f64>,
    north_edges_m: Vec<f64>,
}

impl Plane {
    fn len(&self) -> usize {
        (self.east_edges_m.len() - 1) * (self.north_edges_m.len() - 1)
    }

    fn bounds(&self, column: usize) -> Rect {
        let nx = self.east_edges_m.len() - 1;
        let (x, y) = (column % nx, column / nx);
        Rect {
            west_m: self.east_edges_m[x],
            east_m: self.east_edges_m[x + 1],
            south_m: self.north_edges_m[y],
            north_m: self.north_edges_m[y + 1],
        }
    }

    fn locate(&self, east: f64, north: f64) -> Option<usize> {
        fn index(edges: &[f64], at: f64) -> Option<usize> {
            let hi = edges.partition_point(|&v| v <= at);
            (hi > 0 && hi < edges.len()).then(|| hi - 1)
        }
        Some(
            index(&self.north_edges_m, north)? * (self.east_edges_m.len() - 1)
                + index(&self.east_edges_m, east)?,
        )
    }

    fn overlapping(&self, bounds: Rect) -> impl Iterator<Item = usize> {
        fn span(edges: &[f64], lo: f64, hi: f64) -> std::ops::Range<usize> {
            edges.partition_point(|&v| v <= lo).saturating_sub(1)
                ..edges.partition_point(|&v| v < hi).min(edges.len() - 1)
        }
        let nx = self.east_edges_m.len() - 1;
        let xs = span(&self.east_edges_m, bounds.west_m, bounds.east_m);
        span(&self.north_edges_m, bounds.south_m, bounds.north_m)
            .flat_map(move |y| xs.clone().map(move |x| y * nx + x))
    }
}

/// Soil water summed over one prescribed root volume at an observation boundary.
#[derive(Debug, Serialize)]
pub struct RootZoneWater {
    pub zone_id: u32,
    pub west_m: f64,
    pub east_m: f64,
    pub south_m: f64,
    pub north_m: f64,
    pub depth_m: f64,
    pub stores: usize,
    pub soil_volume_m3: f64,
    pub stored_water_m3: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extractable_water_m3: Option<f64>,
    pub theta_m3_m3: f64,
}

pub(super) struct Mesh {
    pub(super) axes: SoilMeshAxes,
    columns: Vec<Column>,
    layers: Vec<usize>,
    capacity: Vec<f64>,
    roots: BTreeMap<u32, Vec<(usize, f64)>>,
    irrigation: BTreeMap<u32, Vec<(usize, f64)>>,
    in_cell: Vec<Vec<usize>>,
}

fn sorted_edges(edges: &mut Vec<f64>) {
    edges.sort_by(f64::total_cmp);
    edges.dedup();
}

impl SoilMeshAxes {
    fn build(
        layout: &Layout,
        grid: &Grid,
        bottoms: &[f64],
        roofs: Option<&roof::Routes>,
    ) -> Result<Self> {
        let width = grid.width_m.0;
        let bottom = *bottoms
            .last()
            .ok_or(Error::Invalid("root zones need soil thickness"))?;
        if layout.model != FOOTPRINT_MODEL
            || layout.zones.len() + layout.irrigation_areas.len() > 2048
        {
            return Err(Error::Invalid("root zone model or layout size"));
        }
        let mut xs: Vec<_> = (0..=grid.columns).map(|i| f64::from(i) * width).collect();
        let mut ys: Vec<_> = (0..=grid.rows).map(|i| f64::from(i) * width).collect();
        if let Some(landscape) = &layout.landscape_grid {
            landscape.cells()?;
            if !landscape.same_extent(grid) {
                return Err(Error::Invalid("soil and landscape extents differ"));
            }
            xs.extend((0..=landscape.columns).map(|i| f64::from(i) * landscape.width_m.0));
            ys.extend((0..=landscape.rows).map(|i| f64::from(i) * landscape.width_m.0));
        }
        for r in layout
            .zones
            .values()
            .map(|z| &z.area)
            .chain(layout.irrigation_areas.values())
        {
            if !r.within_plot(grid) {
                return Err(Error::Invalid("physical footprint outside plot or empty"));
            }
            if layout.subdivision == Subdivision::PlotWide {
                xs.extend([r.west_m, r.east_m]);
                ys.extend([r.south_m, r.north_m]);
            }
        }
        let mut zs = vec![0.];
        if let Some(routes) = roofs {
            routes.add_mesh_edges(&mut xs, &mut ys);
        }
        zs.extend_from_slice(bottoms);
        for z in layout.zones.values() {
            if !positive(z.depth_m) || z.depth_m > bottom || !positive(z.area.area() * z.depth_m) {
                return Err(Error::Invalid("physical root depth or volume"));
            }
            zs.push(z.depth_m);
        }
        sorted_edges(&mut xs);
        sorted_edges(&mut ys);
        sorted_edges(&mut zs);
        let base = Plane {
            east_edges_m: xs,
            north_edges_m: ys,
        };
        let max_columns = 262144 / (zs.len() - 1);
        if base.len() > max_columns {
            return Err(Error::Invalid("physical soil mesh work limit"));
        }
        let mut refined_tiles = BTreeMap::new();
        if layout.subdivision == Subdivision::CellLocal {
            let mut visits = 0;
            for rect in layout
                .zones
                .values()
                .map(|z| &z.area)
                .chain(layout.irrigation_areas.values())
            {
                for tile in base.overlapping(*rect) {
                    visits += 1;
                    if visits > 1_048_576 {
                        return Err(Error::Invalid("physical soil target limit"));
                    }
                    let bounds = base.bounds(tile);
                    let cuts_x = [rect.west_m, rect.east_m]
                        .into_iter()
                        .filter(|&x| bounds.west_m < x && x < bounds.east_m);
                    let cuts_y = [rect.south_m, rect.north_m]
                        .into_iter()
                        .filter(|&y| bounds.south_m < y && y < bounds.north_m);
                    if cuts_x.clone().next().is_some() || cuts_y.clone().next().is_some() {
                        let cuts = refined_tiles.entry(tile).or_insert_with(|| Plane {
                            east_edges_m: vec![bounds.west_m, bounds.east_m],
                            north_edges_m: vec![bounds.south_m, bounds.north_m],
                        });
                        cuts.east_edges_m.extend(cuts_x);
                        cuts.north_edges_m.extend(cuts_y);
                    }
                }
            }
        }
        let mut offsets = Vec::new();
        if !refined_tiles.is_empty() {
            offsets.push(0);
            let mut count = 0;
            for tile in 0..base.len() {
                count += refined_tiles.get_mut(&tile).map_or(1, |plane| {
                    sorted_edges(&mut plane.east_edges_m);
                    sorted_edges(&mut plane.north_edges_m);
                    plane.len()
                });
                if count > max_columns {
                    return Err(Error::Invalid("physical soil mesh work limit"));
                }
                offsets.push(count);
            }
        }
        Ok(Self {
            base,
            depth_edges_m: zs,
            refined_tiles,
            offsets,
        })
    }

    pub(super) fn plot_area(&self) -> f64 {
        self.base.east_edges_m.last().unwrap() * self.base.north_edges_m.last().unwrap()
    }

    pub(super) fn order(&self) -> &'static str {
        if self.offsets.is_empty() {
            "depth slab, north row, east column"
        } else {
            "depth slab, base tile (north row, east column), subcolumn (north row, east column)"
        }
    }

    pub(super) fn column_count(&self) -> usize {
        self.offsets
            .last()
            .copied()
            .unwrap_or_else(|| self.base.len())
    }

    pub(super) fn bounds(&self, column: usize) -> Rect {
        if self.offsets.is_empty() {
            return self.base.bounds(column);
        }
        let tile = self.offsets.partition_point(|&offset| offset <= column) - 1;
        self.refined_tiles.get(&tile).map_or_else(
            || self.base.bounds(tile),
            |plane| plane.bounds(column - self.offsets[tile]),
        )
    }

    pub(super) fn locate(&self, east: f64, north: f64) -> Option<usize> {
        let tile = self.base.locate(east, north)?;
        if self.offsets.is_empty() {
            return Some(tile);
        }
        let local = match self.refined_tiles.get(&tile) {
            Some(plane) => plane.locate(east, north)?,
            None => 0,
        };
        Some(self.offsets[tile] + local)
    }

    pub(super) fn overlapping(&self, area: Rect) -> impl Iterator<Item = usize> {
        self.base.overlapping(area).flat_map(move |tile| {
            let start = self.offsets.get(tile).copied().unwrap_or(tile);
            let plane = self.refined_tiles.get(&tile);
            let single = plane.is_none().then_some(start);
            single.into_iter().chain(
                plane
                    .into_iter()
                    .flat_map(move |p| p.overlapping(area).map(move |local| start + local)),
            )
        })
    }
}
impl Mesh {
    pub(super) fn property_cell(&self, column: usize) -> usize {
        self.columns[column].property_cell
    }

    pub(super) fn build(
        layout: &Layout,
        grid: &Grid,
        bottoms: &[f64],
        capacity: &[f64],
        water: &[f64],
        roofs: Option<&roof::Routes>,
    ) -> Result<(Self, Vec<f64>)> {
        let n = grid.cells()?;
        let landscape = layout.landscape_grid.as_ref().unwrap_or(grid);
        let landscape_cells = landscape.cells()?;
        let width = grid.width_m.0;
        let axes = SoilMeshAxes::build(layout, grid, bottoms, roofs)?;
        let mut mesh = Self {
            axes,
            columns: vec![],
            layers: vec![],
            capacity: vec![],
            roots: BTreeMap::new(),
            irrigation: BTreeMap::new(),
            in_cell: vec![vec![]; landscape_cells],
        };
        let grid_x: Vec<_> = (0..grid.columns).map(|i| f64::from(i) * width).collect();
        let grid_y: Vec<_> = (0..grid.rows).map(|i| f64::from(i) * width).collect();
        let landscape_x: Vec<_> = (0..landscape.columns)
            .map(|i| f64::from(i) * landscape.width_m.0)
            .collect();
        let landscape_y: Vec<_> = (0..landscape.rows)
            .map(|i| f64::from(i) * landscape.width_m.0)
            .collect();
        for col in 0..mesh.axes.column_count() {
            let bounds = mesh.axes.bounds(col);
            // The original grid edges are present verbatim. Compare edges rather
            // than dividing coordinates, which can round an exact edge down.
            let i = grid_x.partition_point(|&edge| edge <= bounds.west_m) - 1;
            let j = grid_y.partition_point(|&edge| edge <= bounds.south_m) - 1;
            let soil_cell = j * grid.columns as usize + i;
            let landscape_row = landscape_y.partition_point(|&edge| edge <= bounds.south_m) - 1;
            let landscape_col = landscape_x.partition_point(|&edge| edge <= bounds.west_m) - 1;
            let cell = landscape_row * landscape.columns as usize + landscape_col;
            let area = bounds.area();
            if !positive(area) {
                return Err(Error::Invalid("physical column area"));
            }
            mesh.columns.push(Column {
                cell,
                area,
                property_cell: soil_cell,
            });
            mesh.in_cell[cell].push(col);
        }
        let mut initial =
            Vec::with_capacity(mesh.columns.len() * (mesh.axes.depth_edges_m.len() - 1));
        for z in mesh.axes.depth_edges_m.windows(2) {
            let layer = bottoms.partition_point(|&b| b <= z[0]);
            mesh.layers.push(layer);
            let top = if layer == 0 { 0. } else { bottoms[layer - 1] };
            let dz = z[1] - z[0];
            for col in &mesh.columns {
                let parent = layer * n + col.property_cell;
                let fraction = (col.area / width.powi(2)) * (dz / (bottoms[layer] - top));
                let cap = capacity[parent] * fraction;
                if !positive(cap) {
                    return Err(Error::Invalid("physical soil capacity"));
                }
                mesh.capacity.push(cap);
                initial.push(water[parent] * fraction);
            }
        }
        let mut remaining = 1_048_576;
        for (&id, &area) in &layout.irrigation_areas {
            let targets = mesh.footprint_targets(area, None, &mut remaining)?;
            mesh.irrigation.insert(id, targets);
        }
        for (&id, zone) in &layout.zones {
            let targets = mesh.footprint_targets(zone.area, Some(zone.depth_m), &mut remaining)?;
            mesh.roots.insert(id, targets);
        }
        Ok((mesh, initial))
    }

    /// The footprint boundaries were inserted verbatim into the axes at construction.
    /// Enumerate only its targets, in the same order as the soil water stores.
    fn footprint_targets(
        &self,
        area: Rect,
        root_depth: Option<f64>,
        remaining: &mut usize,
    ) -> Result<Vec<(usize, f64)>> {
        let depths = &self.axes.depth_edges_m;
        let slabs = root_depth.map_or(1, |depth| depths.partition_point(|&v| v < depth));
        let columns: Vec<_> = self.axes.overlapping(area).collect();
        let count = columns.len() * slabs;
        *remaining = remaining
            .checked_sub(count)
            .ok_or(Error::Invalid("physical soil target limit"))?;
        let mut targets = Vec::with_capacity(count);
        let area_m2 = area.area();
        for slab in 0..slabs {
            let depth_fraction =
                root_depth.map_or(1., |depth| (depths[slab + 1] - depths[slab]) / depth);
            for &column in &columns {
                let store = slab * self.columns.len() + column;
                let weight = (self.columns[column].area / area_m2) * depth_fraction;
                if root_depth.is_some() && !positive(weight) {
                    return Err(Error::Invalid("physical root volume fraction"));
                }
                targets.push((store, weight));
            }
        }
        Ok(targets)
    }

    pub(super) fn bulk_volume(&self, store: usize) -> f64 {
        let slab = store / self.columns.len();
        let area = self.columns[store % self.columns.len()].area;
        area * (self.axes.depth_edges_m[slab + 1] - self.axes.depth_edges_m[slab])
    }
    pub(super) fn capacities(&self) -> &[f64] {
        &self.capacity
    }
    pub(super) fn stores(&self) -> usize {
        self.capacity.len()
    }
    pub(super) fn zone_water(
        &self,
        id: u32,
        layout: &Layout,
        water: &[f64],
        extraction: Option<&extraction::Extraction>,
    ) -> Result<RootZoneWater> {
        let zone = &layout.zones[&id];
        let targets = &self.roots[&id];
        // Every indexed store is wholly inside the zone. Uptake weights
        // distribute a request and must not multiply the water volume here.
        let stored_water_m3: f64 = targets.iter().map(|&(store, _)| water[store]).sum();
        let soil_volume_m3 = zone.area.area() * zone.depth_m;
        let theta_m3_m3 = stored_water_m3 / soil_volume_m3;
        if !theta_m3_m3.is_finite() {
            return Err(Error::Invalid(
                "root zone water fraction outside numeric range",
            ));
        }
        Ok(RootZoneWater {
            zone_id: id,
            west_m: zone.area.west_m,
            east_m: zone.area.east_m,
            south_m: zone.area.south_m,
            north_m: zone.area.north_m,
            depth_m: zone.depth_m,
            stores: targets.len(),
            soil_volume_m3,
            stored_water_m3,
            extractable_water_m3: extraction.map(|m| {
                targets
                    .iter()
                    .map(|&(store, _)| m.available(store, water[store]))
                    .sum()
            }),
            theta_m3_m3,
        })
    }

    pub(super) fn targets(&self, zone: u32) -> usize {
        self.roots[&zone].len()
    }
    pub(super) fn root_stores(&self, zone: u32) -> &[(usize, f64)] {
        &self.roots[&zone]
    }
    pub(super) fn irrigation_targets(&self, area: u32) -> Option<&[(usize, f64)]> {
        self.irrigation.get(&area).map(Vec::as_slice)
    }
    pub(super) fn slab_count(&self) -> usize {
        self.layers.len()
    }
    pub(super) fn column_stride(&self) -> usize {
        self.columns.len()
    }
    pub(super) fn irrigation_work(&self, area: u32) -> Option<usize> {
        self.irrigation
            .get(&area)
            .map(|cols| cols.len() * self.layers.len())
    }
    pub(super) fn cell_work(&self, cell: usize) -> usize {
        self.in_cell[cell].len() * self.layers.len()
    }
    pub(super) fn layer(&self, store: usize) -> usize {
        self.layers[store / self.columns.len()]
    }
    pub(super) fn request(
        &self,
        zone: u32,
        plant: usize,
        volume: f64,
        out: &mut Vec<Demand<usize>>,
    ) {
        for &(i, weight) in &self.roots[&zone] {
            out.push(Demand {
                cell: CellId(i as u32),
                plant,
                requested_m3: volume * weight,
            });
        }
    }
    pub(super) fn project(&self, state: &mut State, cells: usize) {
        self.project_volumes(
            state.physical_water_m3.as_ref().unwrap(),
            &mut state.soil_m3,
            cells,
        );
    }
    pub(super) fn project_volumes(&self, stores: &[f64], totals: &mut [f64], cells: usize) {
        totals.fill(0.);
        for (&layer, slab) in self
            .layers
            .iter()
            .zip(stores.chunks_exact(self.columns.len()))
        {
            let layer_totals = &mut totals[layer * cells..(layer + 1) * cells];
            for (column, &volume) in self.columns.iter().zip(slab) {
                layer_totals[column.cell] += volume;
            }
        }
    }
    pub(super) fn rain(&self, state: &mut State, depth: f64) {
        if depth > 0. {
            for (i, col) in self.columns.iter().enumerate() {
                self.wet(state, i, depth * col.area);
            }
        }
    }
    pub(super) fn irrigate_cell(
        &self,
        state: &mut State,
        cell: usize,
        volume: f64,
        cell_area: f64,
    ) {
        for &i in &self.in_cell[cell] {
            self.wet(state, i, volume * (self.columns[i].area / cell_area));
        }
    }
    pub(super) fn irrigate_area(&self, state: &mut State, area: u32, volume: f64) {
        for &(i, fraction) in &self.irrigation[&area] {
            self.wet(state, i, volume * fraction);
        }
    }
    pub(super) fn wet(&self, s: &mut State, column: usize, mut addition: f64) {
        let water = s.physical_water_m3.as_mut().unwrap();
        let stride = self.columns.len();
        let mut first = column;
        for slabs in self.layers.chunk_by(|a, b| a == b) {
            let layer = slabs[0];
            if slabs.len() == 1 {
                addition = fill(&mut water[first], self.capacity[first], addition);
            } else {
                // The input layer remains one infiltration bucket. Adding an unused
                // root-depth boundary must not create a new hydraulic interface.
                let stores = (first..first + stride * slabs.len()).step_by(stride);
                let free: f64 = stores
                    .clone()
                    .map(|i| (self.capacity[i] - water[i]).max(0.))
                    .sum();
                if free > 0. {
                    let retained = addition.min(free);
                    let fraction = retained / free;
                    for i in stores {
                        let space = (self.capacity[i] - water[i]).max(0.);
                        water[i] = (water[i] + space * fraction).min(self.capacity[i]);
                    }
                    addition -= retained;
                }
            }
            s.layer_fluxes[layer].downward_m3 += addition;
            if addition == 0. {
                break;
            }
            first += stride * slabs.len();
        }
        s.budget.drainage_m3 += addition;
    }
}
