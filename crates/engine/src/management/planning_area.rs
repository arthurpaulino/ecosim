//! Spatial summaries of a committed run in plot-local planning rectangles.
use super::*;

#[derive(Debug, Serialize)]
pub struct PlanningArea {
    pub bounds: PlotRect,
    pub area_m2: f64,
    pub stand: HeightBand,
    pub rain_since_opening: AreaRain,
    pub ground_light: Option<AreaGroundLight>,
    /// Vertical projection at the committed date. Absent without a crown model.
    pub tree_cover: Option<TreeCover>,
}

#[derive(Debug, Default, Serialize)]
pub struct TreeCover {
    /// Horizontal area of the requested planning rectangle, including any roofs.
    pub planning_area_m2: f64,
    /// Union of modeled foliated crowns of individually represented trees and palms.
    pub individual_crown_m2: f64,
    /// Additional ground within cohort foliage support, outside the individual crowns.
    /// Within this area the individual crowns of grouped stems are unresolved.
    pub additional_cohort_support_m2: f64,
}

/// One committed boundary, shared with census readers while the simulation advances.
pub struct StandSnapshot {
    world: Arc<World>,
    state: Arc<State>,
}

impl StandSnapshot {
    /// Observe one explicit woody specimen in this immutable frame.
    pub fn woody_structure(&self, id: PlantId) -> Result<WoodyStructure<'_>> {
        self.world.woody_structure(&self.state, id)
    }
    pub fn height_bands(
        &self,
        edges: &[Metres],
        bounds: Option<PlotRect>,
    ) -> Result<Vec<HeightBand>> {
        match bounds {
            Some(b) => self
                .state
                .height_bands_within(edges, self.world.garden.grid(), b),
            None => self.state.height_bands(edges),
        }
    }

    fn tree_projections(&self) -> Result<Option<Vec<(PlotRect, bool)>>> {
        self.world
            .scenario
            .crown_light
            .as_ref()
            .map(|model| model.tree_projections(&self.state.plants))
            .transpose()
    }

    pub fn tree_cover(&self, bounds: Option<PlotRect>) -> Result<Option<TreeCover>> {
        let grid = self.world.garden.grid();
        let bounds = bounds.unwrap_or(PlotRect {
            west_m: 0.,
            south_m: 0.,
            east_m: f64::from(grid.columns) * grid.width_m.0,
            north_m: f64::from(grid.rows) * grid.width_m.0,
        });
        if !bounds.within_plot(grid) {
            return Err(Error::Invalid(
                "tree cover bounds must enclose a positive area within the plot",
            ));
        }
        Ok(self
            .tree_projections()?
            .map(|crowns| TreeCover::within(&crowns, bounds)))
    }
}

impl TreeCover {
    fn within(projections: &[(PlotRect, bool)], bounds: PlotRect) -> Self {
        let rectangles: Vec<_> = projections
            .iter()
            .filter_map(|&(rect, cohort)| bounds.intersection(rect).map(|part| (part, cohort)))
            .collect();
        let mut area = Self {
            planning_area_m2: bounds.area(),
            ..Self::default()
        };
        if rectangles.is_empty() {
            return area;
        }

        // Sweep from west to east. Track covered north-south lengths between
        // successive edges without rasterizing or expanding grouped stems.
        let mut edges: Vec<_> = rectangles
            .iter()
            .flat_map(|(r, _)| [r.south_m, r.north_m])
            .collect();
        edges.sort_unstable_by(f64::total_cmp);
        edges.dedup();
        let mut events = Vec::with_capacity(2 * rectangles.len());
        for (r, cohort) in rectangles {
            let south = edges.partition_point(|&y| y < r.south_m);
            let north = edges.partition_point(|&y| y < r.north_m);
            let interval = CrownInterval {
                south,
                north,
                cohort,
            };
            events.push((r.west_m, interval, true));
            events.push((r.east_m, interval, false));
        }
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut spans = vec![Span::default(); 4 * edges.len()];
        let mut previous = events[0].0;
        for (x, interval, entering) in events {
            area.individual_crown_m2 += (x - previous) * spans[1].individual_m;
            area.additional_cohort_support_m2 += (x - previous) * spans[1].cohort_only_m;
            Span::update(
                &mut spans,
                &edges,
                1,
                0..edges.len() - 1,
                interval,
                entering,
            );
            previous = x;
        }
        area
    }
}

#[derive(Clone, Copy)]
struct CrownInterval {
    south: usize,
    north: usize,
    cohort: bool,
}

#[derive(Default, Clone)]
struct Span {
    full_individuals: usize,
    full_cohorts: usize,
    individual_m: f64,
    cohort_only_m: f64,
}

impl Span {
    fn update(
        nodes: &mut [Self],
        edges: &[f64],
        i: usize,
        span: std::ops::Range<usize>,
        interval: CrownInterval,
        entering: bool,
    ) {
        if interval.south <= span.start && span.end <= interval.north {
            let count = if interval.cohort {
                &mut nodes[i].full_cohorts
            } else {
                &mut nodes[i].full_individuals
            };
            if entering {
                *count += 1;
            } else {
                *count -= 1;
            }
        } else {
            let mid = span.start.midpoint(span.end);
            if interval.south < mid {
                Self::update(nodes, edges, i * 2, span.start..mid, interval, entering);
            }
            if interval.north > mid {
                Self::update(nodes, edges, i * 2 + 1, mid..span.end, interval, entering);
            }
        }
        let length = edges[span.end] - edges[span.start];
        let (individual_m, cohort_only_m) = if span.end - span.start == 1 {
            (0., 0.)
        } else {
            let left = &nodes[i * 2];
            let right = &nodes[i * 2 + 1];
            (
                left.individual_m + right.individual_m,
                left.cohort_only_m + right.cohort_only_m,
            )
        };
        let node = &mut nodes[i];
        if node.full_individuals > 0 {
            node.individual_m = length;
            node.cohort_only_m = 0.;
        } else {
            node.individual_m = individual_m;
            node.cohort_only_m = if node.full_cohorts > 0 {
                (length - individual_m).max(0.)
            } else {
                cohort_only_m
            };
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AreaRain {
    pub gross_m3: f64,
    pub captured_on_roofs_m3: f64,
    pub exported_from_these_roofs_m3: f64,
    pub runon_delivered_here_m3: f64,
    /// Water reaching the local surface before soil admission, uptake or drainage.
    pub arriving_at_surface_m3: f64,
}

#[derive(Debug, Serialize)]
pub struct AreaGroundLight {
    pub midpoint: Tick,
    /// Coarsest optical pixel intersecting the planning area.
    pub optical_cell_width_m: Metres,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finest_optical_cell_width_m: Option<Metres>,
    pub solid_shadow_m2: f64,
    pub mean_before_canopy_ppfd: f64,
    pub mean_received_ppfd: f64,
}

impl Run {
    pub fn stand_snapshot(&self) -> StandSnapshot {
        StandSnapshot {
            world: Arc::clone(&self.world),
            state: self.snapshot(),
        }
    }

    /// Reuse the same committed crown geometry for all requested planning areas.
    pub fn planning_areas(&self, bounds: &[PlotRect]) -> Result<Vec<PlanningArea>> {
        let projections = self.stand_snapshot().tree_projections()?;
        bounds
            .iter()
            .map(|&b| self.summarize_area(b, projections.as_deref()))
            .collect()
    }

    /// Adjacent rectangles partition the rooted inventory and both endpoints of roof routing.
    /// Each optical cell contributes its midpoint ground reading by the area intersected.
    pub fn planning_area(&self, bounds: PlotRect) -> Result<PlanningArea> {
        let projections = self.stand_snapshot().tree_projections()?;
        self.summarize_area(bounds, projections.as_deref())
    }

    fn summarize_area(
        &self,
        bounds: PlotRect,
        projections: Option<&[(PlotRect, bool)]>,
    ) -> Result<PlanningArea> {
        let state = self.state();
        let grid = self.garden().grid();
        let mut bands = state.height_bands_within(&[], grid, bounds)?;
        let area_m2 = bounds.area();
        let plot_area = self.world.area * self.world.cell_count as f64;
        let gross_m3 = area_m2 * (state.budget.rain_m3 / plot_area);
        let mut captured = 0.;
        let mut received = 0.;
        let mut exported = 0.;
        let mut end_rain = state.budget.rain_m3;
        // Split accumulated rainfall at each placed roof. Simultaneous placements
        // share one phase and contribute zero additional duration.
        for (start_rain, field) in state
            .construction
            .iter()
            .rev()
            .map(|c| (c.prior_rain_m3, self.roof_at(c.at)))
            .chain(std::iter::once((0., self.world.roof_rain.as_ref())))
        {
            let depth = (end_rain - start_rain) / plot_area;
            if let Some(field) = field {
                let [source, delivered, outside] = field.areas_in(bounds);
                captured += source * depth;
                received += delivered * depth;
                exported += outside * depth;
            }
            end_rain = start_rain;
        }
        let rain_since_opening = AreaRain {
            gross_m3,
            captured_on_roofs_m3: captured,
            exported_from_these_roofs_m3: exported,
            runon_delivered_here_m3: received,
            arriving_at_surface_m3: (gross_m3 - captured).max(0.) + received,
        };
        let ground_light = if let Some(field) = &state.crown_light {
            let sky = self.garden_at(field.midpoint).conditions(field.midpoint)?;
            let mut light = AreaGroundLight {
                midpoint: field.midpoint,
                optical_cell_width_m: Metres(0.),
                finest_optical_cell_width_m: None,
                solid_shadow_m2: 0.,
                mean_before_canopy_ppfd: 0.,
                mean_received_ppfd: 0.,
            };
            let mut finest = f64::INFINITY;
            field.visit_ground_within(bounds, |overlap, (x, y), received, width| {
                let (shadow, before) = sky.light(x, y, 0.);
                if shadow {
                    light.solid_shadow_m2 += overlap;
                }
                light.optical_cell_width_m.0 = light.optical_cell_width_m.0.max(width);
                finest = finest.min(width);
                let weight = overlap / area_m2;
                light.mean_before_canopy_ppfd += weight * before;
                light.mean_received_ppfd += weight * received;
            });
            if finest < light.optical_cell_width_m.0 {
                light.finest_optical_cell_width_m = Some(Metres(finest));
            }
            Some(light)
        } else {
            None
        };
        Ok(PlanningArea {
            bounds,
            area_m2,
            stand: bands.pop().expect("one unbounded height band"),
            rain_since_opening,
            ground_light,
            tree_cover: projections.map(|p| TreeCover::within(p, bounds)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coincident_edges_and_nested_cohorts_count_each_piece_of_land_once() {
        let rect = |w, s, e, n| PlotRect {
            west_m: w,
            south_m: s,
            east_m: e,
            north_m: n,
        };
        let district = rect(1., 1., 8., 8.);
        let mut crowns = vec![
            (rect(0., 0., 5., 5.), false),
            (rect(2., 1., 4., 6.), false),
            (rect(2., 1., 4., 6.), false),
            (rect(4., 2., 9., 4.), false),
            (rect(0., 4., 8., 7.), true),
            (rect(2., 2., 7., 8.), true),
            (rect(3., 4., 6., 6.), true),
        ];
        // All edges lie on metre boundaries, so each square metre belongs
        // wholly to individual cover, cohort-only support, or neither.
        let mut individual = 0;
        let mut cohort_only = 0;
        for x in 1..8 {
            for y in 1..8 {
                let covers = |grouped| {
                    crowns.iter().any(|(r, cohort)| {
                        *cohort == grouped && r.contains(f64::from(x) + 0.5, f64::from(y) + 0.5)
                    })
                };
                if covers(false) {
                    individual += 1;
                } else if covers(true) {
                    cohort_only += 1;
                }
            }
        }
        for _ in 0..2 {
            let report = TreeCover::within(&crowns, district);
            assert_eq!(report.individual_crown_m2, f64::from(individual));
            assert_eq!(report.additional_cohort_support_m2, f64::from(cohort_only));
            crowns.reverse();
        }
    }
}
