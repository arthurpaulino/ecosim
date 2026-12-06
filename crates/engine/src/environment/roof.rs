//! Instantaneous routing from declared impermeable roof projections.
use super::{footprint::Rect, *};
use crate::{
    Grid,
    garden::geometry::{
        BuildingVolume, Geometry,
        prism::{clipped, signed_area},
    },
};

pub const MODEL: &str = "roof-rain-routing";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Parameters {
    model: String,
    provenance: String,
    roofs: Vec<Roof>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Roof {
    building_index: usize,
    outlet: Outlet,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Outlet {
    Outside {},
    Soil { area: Rect },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct RoofBudget {
    pub runon_m3: f64,
    pub exported_m3: f64,
}

/// On-plot impermeable projection. Rectangular source files retain their direct area arithmetic.
struct Catchment {
    bounds: Rect,
    polygon: Option<Vec<[f64; 2]>>,
    area_m2: f64,
}

impl Rect {
    fn corners(self) -> [[f64; 2]; 4] {
        [
            [self.west_m, self.south_m],
            [self.east_m, self.south_m],
            [self.east_m, self.north_m],
            [self.west_m, self.north_m],
        ]
    }
}

impl Catchment {
    fn new(building: &BuildingVolume, plot: Rect) -> Result<Self> {
        let missing = Error::Invalid("roof has no representable on-plot catchment");
        match building {
            BuildingVolume::Box(b) => {
                let bounds = Rect {
                    west_m: b.min_enu_m[0],
                    south_m: b.min_enu_m[1],
                    east_m: b.max_enu_m[0],
                    north_m: b.max_enu_m[1],
                }
                .intersection(plot)
                .ok_or(missing)?;
                Ok(Self {
                    bounds,
                    polygon: None,
                    area_m2: bounds.area(),
                })
            }
            BuildingVolume::Prism(p) => {
                let polygon = clipped(&p.footprint_en_m, &plot.corners());
                let area_m2 = signed_area(&polygon);
                if !positive(area_m2) {
                    return Err(missing);
                }
                let [x, y] = polygon[0];
                let mut bounds = Rect {
                    west_m: x,
                    east_m: x,
                    south_m: y,
                    north_m: y,
                };
                for &[x, y] in &polygon[1..] {
                    bounds.west_m = bounds.west_m.min(x);
                    bounds.east_m = bounds.east_m.max(x);
                    bounds.south_m = bounds.south_m.min(y);
                    bounds.north_m = bounds.north_m.max(y);
                }
                Ok(Self {
                    bounds,
                    polygon: Some(polygon),
                    area_m2,
                })
            }
        }
    }

    fn covered_area(&self, rect: Rect) -> f64 {
        let Some(overlap) = self.bounds.intersection(rect) else {
            return 0.;
        };
        if overlap == self.bounds {
            return self.area_m2;
        }
        match &self.polygon {
            None => overlap.area(),
            Some(polygon) => signed_area(&clipped(polygon, &rect.corners())).max(0.),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        if self.bounds.intersection(other.bounds).is_none() {
            return false;
        }
        match (&self.polygon, &other.polygon) {
            (Some(a), Some(b)) => signed_area(&clipped(a, b)) > 0.,
            (None, _) => other.covered_area(self.bounds) > 0.,
            (_, None) => self.covered_area(other.bounds) > 0.,
        }
    }
}
pub(super) struct Routes(Vec<(Catchment, Option<Rect>)>);

impl Parameters {
    pub(super) fn routes(&self, grid: &Grid, geometry: Option<&Geometry>) -> Result<Routes> {
        if self.model != MODEL
            || self.provenance.trim().is_empty()
            || !(1..=128).contains(&self.roofs.len())
        {
            return Err(Error::Invalid("roof routing model, provenance or size"));
        }
        let buildings = &geometry
            .ok_or(Error::Invalid(
                "roof routing requires surveyed or synthetic buildings",
            ))?
            .buildings;
        let plot = Rect {
            west_m: 0.,
            south_m: 0.,
            east_m: f64::from(grid.columns) * grid.width_m.0,
            north_m: f64::from(grid.rows) * grid.width_m.0,
        };
        let mut roofs: Vec<_> = self.roofs.iter().collect();
        roofs.sort_by_key(|r| r.building_index);
        let mut routes = Vec::new();
        for roof in roofs {
            let b = buildings
                .get(roof.building_index)
                .ok_or(Error::Invalid("unknown roof building index"))?;
            let catchment = Catchment::new(b, plot)?;
            let outlet = match roof.outlet {
                Outlet::Outside {} => None,
                Outlet::Soil { area } if area.intersection(plot) == Some(area) => Some(area),
                _ => return Err(Error::Invalid("roof outlet area must be inside plot")),
            };
            routes.push((catchment, outlet));
        }
        for (i, (roof, _)) in routes.iter().enumerate() {
            if routes[..i].iter().any(|(other, _)| roof.overlaps(other))
                || routes
                    .iter()
                    .filter_map(|(_, outlet)| *outlet)
                    .any(|outlet| roof.covered_area(outlet) > 0.)
            {
                return Err(Error::Invalid(
                    "overlapping roof catchments or outlet on routed roof",
                ));
            }
        }
        Ok(Routes(routes))
    }
}

impl Routes {
    pub(super) fn soil_field(
        self,
        grid: &Grid,
        mesh: Option<&footprint::Mesh>,
    ) -> Result<RainField> {
        if let Some(mesh) = mesh {
            let axes = &mesh.axes;
            let columns = (0..axes.column_count()).map(|i| axes.bounds(i));
            return self.field(columns, axes.plot_area());
        }
        let edges = |n| {
            (0..=n)
                .map(|i| f64::from(i) * grid.width_m.0)
                .collect::<Vec<_>>()
        };
        let xs = edges(grid.columns);
        let ys = edges(grid.rows);
        let columns = ys.windows(2).flat_map(|y| {
            xs.windows(2).map(move |x| Rect {
                west_m: x[0],
                east_m: x[1],
                south_m: y[0],
                north_m: y[1],
            })
        });
        self.field(columns, xs[xs.len() - 1] * ys[ys.len() - 1])
    }

    pub(super) fn add_mesh_edges(&self, xs: &mut Vec<f64>, ys: &mut Vec<f64>) {
        for (roof, outlet) in &self.0 {
            if let Some(polygon) = &roof.polygon {
                // A rectilinear soil mesh can resolve an axis-aligned boundary exactly.
                // Oblique edges contribute their true fractional area within each store.
                for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                    if a[0] == b[0] {
                        xs.push(a[0]);
                    }
                    if a[1] == b[1] {
                        ys.push(a[1]);
                    }
                }
            } else {
                xs.extend([roof.bounds.west_m, roof.bounds.east_m]);
                ys.extend([roof.bounds.south_m, roof.bounds.north_m]);
            }
            if let Some(r) = outlet {
                xs.extend([r.west_m, r.east_m]);
                ys.extend([r.south_m, r.north_m]);
            }
        }
    }
    /// Source projection inside the rectangle, receiving area equivalent and exported source.
    fn areas_in(&self, bounds: Rect) -> [f64; 3] {
        let mut captured = 0.;
        let mut received = 0.;
        let mut exported = 0.;
        for (roof, outlet) in &self.0 {
            let source = roof.covered_area(bounds);
            captured += source;
            if let Some(area) = outlet {
                if let Some(overlap) = bounds.intersection(*area) {
                    received += (overlap.area() / area.area()) * roof.area_m2;
                }
            } else {
                exported += source;
            }
        }
        [captured, received, exported]
    }

    fn field(self, columns: impl Iterator<Item = Rect>, plot_area: f64) -> Result<RainField> {
        let mut receiving_m2 = Vec::with_capacity(columns.size_hint().0);
        let mut runon_m2 = 0.;
        let mut exported_m2 = 0.;
        for (roof, outlet) in &self.0 {
            if outlet.is_some() {
                runon_m2 += roof.area_m2;
            } else {
                exported_m2 += roof.area_m2;
            }
        }
        for column in columns {
            let [sheltered, runon, _] = self.areas_in(column);
            // Declared roofs are disjoint. At full coverage, summing their intersections
            // can exceed the column area by roundoff.
            let receiving = (column.area() - sheltered).max(0.) + runon;
            if !receiving.is_finite() {
                return Err(Error::Invalid("roof routing area overflow"));
            }
            receiving_m2.push(receiving);
        }
        // Compare against the gross plot area before accepting this transfer map.
        // Compensate the column reduction so the tolerance need only scale with
        // the number of roof intersections summed within an individual column.
        let mut accounted = exported_m2;
        let mut correction = 0.;
        for &area in &receiving_m2 {
            let increment = area - correction;
            let next = accounted + increment;
            correction = (next - accounted) - increment;
            accounted = next;
        }
        let relative_tolerance = (16. + 4. * self.0.len() as f64) * f64::EPSILON;
        if !positive(plot_area)
            || !accounted.is_finite()
            || !runon_m2.is_finite()
            || (accounted - plot_area).abs() > relative_tolerance * plot_area
        {
            return Err(Error::Invalid("roof routing does not conserve plot area"));
        }
        Ok(RainField {
            routes: self,
            receiving_m2,
            runon_m2,
            exported_m2,
        })
    }
}

pub(super) struct RainField {
    routes: Routes,
    receiving_m2: Vec<f64>,
    runon_m2: f64,
    exported_m2: f64,
}

impl RainField {
    pub(super) fn areas_in(&self, bounds: Rect) -> [f64; 3] {
        self.routes.areas_in(bounds)
    }
    pub(super) fn apply(
        &self,
        world: &World,
        state: &mut State,
        depth: f64,
        mut percolation: Option<&mut [f64]>,
    ) -> Result<()> {
        if depth == 0. && world.surface.is_none() {
            return Ok(());
        }
        let balance = state
            .budget
            .roof_water
            .as_mut()
            .expect("initialized roof ledger");
        balance.exported_m3 += depth * self.exported_m2;
        balance.runon_m3 += depth * self.runon_m2;
        if !balance.exported_m3.is_finite() || !balance.runon_m3.is_finite() {
            return Err(Error::Invalid("roof flux overflow"));
        }
        for (i, &area) in self.receiving_m2.iter().enumerate() {
            let volume = depth * area;
            if !volume.is_finite() {
                return Err(Error::Invalid("roof rainfall overflow"));
            }
            if let Some(mesh) = &world.mesh {
                if volume > 0. {
                    mesh.wet(state, i, volume);
                }
            } else {
                let admitted = world
                    .surface
                    .as_ref()
                    .map_or(volume, |s| s.admit(volume, 1, &mut state.budget));
                let perc = world.wet_column(state, i, admitted);
                if let Some(out) = percolation.as_deref_mut()
                    && let Some(slot) = out.get_mut(i)
                {
                    *slot += perc;
                }
            }
        }
        Ok(())
    }
}

impl Run {
    pub(super) fn roof_at(&self, at: Tick) -> Option<&RainField> {
        self.sites
            .range(..=at.0)
            .next_back()
            .map(|(_, phase)| &phase.roof)
            .or(self.world.roof_rain.as_ref())
    }

    pub(super) fn prepare_construction(
        &self,
        events: &[Event],
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Arc<BTreeMap<i64, SitePhase>>> {
        let w = &self.world;
        let mut phases = BTreeMap::new();
        let mut garden = w.garden.clone();
        let mut active = w
            .scenario
            .roof_routing
            .clone()
            .unwrap_or_else(|| Parameters {
                model: MODEL.into(),
                provenance: "Dated construction plan".into(),
                roofs: vec![],
            });
        let columns = w
            .mesh
            .as_ref()
            .map_or(w.cell_count, |m| m.axes.column_count());
        let mut work = 0u64;
        // Plans arrive sorted. Buildings on one boundary share the same visibility
        // index and fractional roof field on the original soil stores.
        for boundary in events.chunk_by(|a, b| a.at == b.at) {
            let buildings: Vec<_> = boundary
                .iter()
                .filter_map(|e| match &e.action {
                    Action::PlaceBuilding { prism } => Some(prism),
                    _ => None,
                })
                .collect();
            if buildings.is_empty() {
                continue;
            }
            let at = boundary[0].at;
            if cancelled() {
                return Err(Error::Cancelled);
            }
            if at <= w.origin.at
                || !garden.covers(at)
                || (at.0 - w.origin.at.0) % self.step_seconds() != 0
            {
                return Err(Error::Invalid(
                    "construction requires a covered management boundary",
                ));
            }
            if active.roofs.len() + buildings.len() > 128 {
                return Err(Error::Invalid("roof routing exceeds 128 roofs"));
            }
            let first = garden.geometry().map_or(0, |g| g.buildings.len());
            for building_index in first..first + buildings.len() {
                active.roofs.push(Roof {
                    building_index,
                    outlet: Outlet::Outside {},
                });
            }
            work = work.saturating_add(columns as u64 * active.roofs.len() as u64 + first as u64);
            w.replay_budget.check(phases.len() as u64 + 1, work)?;
            garden = Arc::new(garden.with_construction(at, &buildings)?);
            let roof = active
                .routes(garden.grid(), garden.geometry())?
                .soil_field(garden.grid(), w.mesh.as_ref())?;
            phases.insert(
                at.0,
                SitePhase {
                    garden: garden.clone(),
                    roof,
                },
            );
        }
        Ok(Arc::new(phases))
    }
}
