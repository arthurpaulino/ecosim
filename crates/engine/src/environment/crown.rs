//! 2D overlapping crown light columns, directional rays, and woody area interception (`crown-light-grid`).
//!
//! Sources: Monsi & Saeki (1953/2005); Cescatti (1997) discontinuous crown architecture;
//! Lindberg & Grimmond (2011) vegetation shadow mask vs transmissivity; CLM5 woody surface attenuation.
//! Limits: single horizontal plane per crown at stem elevation + height; zero scattering; local
//! refinements limited to 65,536 total pixels; directional mode requires level terrain.
#[path = "crown/diffuse.rs"]
pub(super) mod diffuse;
use super::footprint::Rect;
use super::*;
use crate::{Grid, garden::Conditions};

/// Measured stem-to-crown reaches in site directions. The optical grid uses their bounding box.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrownSurvey {
    pub taxon: String,
    pub source: String,
    pub north_m: f64,
    pub east_m: f64,
    pub south_m: f64,
    pub west_m: f64,
    pub clearance_m: f64,
}

impl CrownSurvey {
    pub(super) fn validate(&self, form: Form, grouped: bool, height: f64) -> Result<()> {
        if grouped
            || !matches!(form, Form::Tree | Form::Palm)
            || self.taxon.trim().is_empty()
            || self.source.trim().is_empty()
            || ![
                self.north_m,
                self.east_m,
                self.south_m,
                self.west_m,
                self.clearance_m,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
            || self.clearance_m >= height
        {
            return Err(Error::Invalid(
                "individual crown survey, taxon, source or dimensions",
            ));
        }
        self.bounds(0., 0.)?;
        Ok(())
    }

    pub fn bounds(&self, east: f64, north: f64) -> Result<Rect> {
        let rect = Rect {
            west_m: east - self.west_m,
            east_m: east + self.east_m,
            south_m: north - self.south_m,
            north_m: north + self.north_m,
        };
        if rect.east_m <= rect.west_m || rect.north_m <= rect.south_m || !positive(rect.area()) {
            return Err(Error::Invalid("unrepresentable surveyed crown footprint"));
        }
        Ok(rect)
    }
}

pub const CROWN_MODEL: &str = "crown-light-grid";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CrownGrid {
    #[serde(default)]
    pub(super) directional: bool,
    model: String,
    pub(super) grid: Grid,
    #[serde(default)]
    pub(super) refinements: Vec<OpticalRefinement>,
    boundary: Boundary,
    extinction: f64,
    provenance: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpticalRefinement {
    pub(super) cell: CellId,
    divisions: u32,
}

/// Row-major subpixels share the exact end faces of their parent cell.
#[derive(Clone, Copy)]
struct OpticalBlock {
    col: u32,
    row: u32,
    width: f64,
    divisions: u32,
}
impl OpticalBlock {
    fn new(grid: &Grid, cell: CellId, divisions: u32) -> Self {
        Self {
            col: cell.0 % grid.columns,
            row: cell.0 / grid.columns,
            width: grid.width_m.0,
            divisions,
        }
    }
    fn edge(&self, base: u32, i: u32) -> f64 {
        (f64::from(base) + f64::from(i) / f64::from(self.divisions)) * self.width
    }
    fn pixel(&self, x: u32, y: u32) -> Rect {
        Rect {
            west_m: self.edge(self.col, x),
            east_m: self.edge(self.col, x + 1),
            south_m: self.edge(self.row, y),
            north_m: self.edge(self.row, y + 1),
        }
    }
    fn center(&self, x: u32, y: u32) -> (f64, f64) {
        let axis = |base, i| {
            (f64::from(base) + (f64::from(i) + 0.5) / f64::from(self.divisions)) * self.width
        };
        (axis(self.col, x), axis(self.row, y))
    }
    fn axis_at(&self, base: u32, position: f64) -> u32 {
        let mut lo = 0;
        let mut hi = self.divisions;
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if position < self.edge(base, mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        lo
    }
    fn area(&self, rect: Rect) -> f64 {
        if self.divisions == 1 {
            self.width * self.width
        } else {
            rect.area()
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RefinedGround {
    pub divisions: u32,
    pub ground_ppfd: Vec<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Boundary {
    ConfineFoliageToPlot,
}
#[derive(Clone, Debug, Serialize)]
pub struct CrownLight {
    pub midpoint: Tick,
    pub grid: Grid,
    pub ground_ppfd: Vec<f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) refined_ground: BTreeMap<u32, RefinedGround>,
    pub clipped_projection_m2: f64,
}
/// Read-only optical choices. Default samples the growth grid with all plants.
/// An omitted plant stays in the simulation and must exist at each sample.
#[derive(Clone, Copy, Default, Debug)]
pub struct CrownSensor {
    /// Intersect directional crown planes at the exact coordinate.
    pub point: bool,
    pub omit: Option<PlantId>,
}

/// Horizontal light at sensor heights above local ground in one optical column.
#[derive(Debug, Serialize)]
pub struct CrownProfile {
    pub interval_start: Tick,
    pub midpoint: Tick,
    pub interval_end: Tick,
    pub grid: Grid,
    pub cell: CellId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refined_pixel: Option<Rect>,
    pub east_m: Metres,
    pub north_m: Metres,
    pub open_ppfd: f64,
    pub readings: Vec<LightReading>,
}

#[derive(Debug, Serialize)]
pub struct LightReading {
    pub height_m: Metres,
    pub leaf_area_index_above: f64,
    pub woody_area_index_above: f64,
    pub foliage_transmission: f64,
    pub canopy_transmission: f64,
    pub solid_shadow: bool,
    pub ppfd_before_foliage: f64,
    pub ppfd: f64,
}

#[derive(Debug, Serialize)]
pub struct CrownExposure {
    pub interval_start: Tick,
    pub interval_end: Tick,
    pub samples: i64,
    pub grid: Grid,
    pub cell: CellId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refined_pixel: Option<Rect>,
    pub east_m: Metres,
    pub north_m: Metres,
    pub open_mol_m2: f64,
    pub readings: Vec<LightExposure>,
}
#[derive(Debug, Serialize)]
pub struct LightExposure {
    pub height_m: Metres,
    pub before_foliage_mol_m2: f64,
    pub received_mol_m2: f64,
}
struct Share {
    plant: usize,
    up_m: f64,
    leaf_m2: f64,
    wood_m2: f64,
}
// Geometry shared by every sampled column in one midpoint observation.
pub(super) struct CrownFootprint {
    pub(super) plant: usize,
    pub(super) up_m: f64,
    pub(super) rect: Rect,
    pub(super) inside_m2: f64,
    pub(super) leaf_m2: f64,
    pub(super) woody_index: f64,
    pub(super) columns: std::ops::Range<u32>,
    pub(super) rows: std::ops::Range<u32>,
}
impl CrownFootprint {
    // Area indices at a single ray intersection, expressed per unit area.
    fn point_share(&self, east: f64, north: f64) -> Option<Share> {
        self.rect.contains(east, north).then(|| Share {
            plant: self.plant,
            up_m: self.up_m,
            leaf_m2: self.leaf_m2 / self.inside_m2,
            wood_m2: self.woody_index,
        })
    }
    fn share(&self, pixel: Rect) -> Option<Share> {
        let area = self.rect.intersection(pixel)?.area();
        let leaf_m2 = self.leaf_m2 * (area / self.inside_m2);
        let wood_m2 = self.woody_index * area;
        (leaf_m2 > 0. || wood_m2 > 0.).then_some(Share {
            plant: self.plant,
            up_m: self.up_m,
            leaf_m2,
            wood_m2,
        })
    }
}

// Tiles index candidate crowns. Each cell still samples its own position and light.
const TILE_SIDE: u32 = 16;
struct CrownTiles {
    columns: u32,
    candidates: Vec<Vec<usize>>,
}
impl CrownTiles {
    fn new(grid: &Grid, footprints: &[CrownFootprint]) -> Self {
        let columns = grid.columns.div_ceil(TILE_SIDE);
        let rows = grid.rows.div_ceil(TILE_SIDE);
        let mut candidates = vec![Vec::new(); (columns * rows) as usize];
        for (i, f) in footprints.iter().enumerate() {
            for y in f.rows.start / TILE_SIDE..f.rows.end.div_ceil(TILE_SIDE) {
                for x in f.columns.start / TILE_SIDE..f.columns.end.div_ceil(TILE_SIDE) {
                    candidates[(y * columns + x) as usize].push(i);
                }
            }
        }
        Self {
            columns,
            candidates,
        }
    }
    fn at(&self, col: u32, row: u32) -> &[usize] {
        &self.candidates[(row / TILE_SIDE * self.columns + col / TILE_SIDE) as usize]
    }
}

struct FoliageLayer<'a> {
    shares: &'a [Share],
    up_m: f64,
    lai: f64,
    wai: f64,
    optical_depth: f64,
}
#[derive(Clone, Copy, Default)]
pub(super) struct Exposure {
    pub ppfd: f64,
    pub gross: f64,
    /// Optional De Pury & Farquhar sunlit/shaded split `(sunlit_share, sunlit_ppfd, shaded_ppfd)`.
    pub two_leaf: Option<(f64, f64, f64)>,
}
pub(super) struct Sample {
    pub plants: Vec<Exposure>,
    pub ground: CrownLight,
}
fn ray_pixel(x: i64, y: i64, w: f64, dx: f64, dy: f64) -> Rect {
    Rect {
        west_m: x as f64 * w + dx,
        east_m: (x + 1) as f64 * w + dx,
        south_m: y as f64 * w + dy,
        north_m: (y + 1) as f64 * w + dy,
    }
}

fn sun_channels(light: &Conditions<'_>) -> Result<(f64, f64, [f64; 2])> {
    let sun = light.sun_direction();
    let open = light.open_ppfd();
    if sun.up <= 1e-9 {
        return Ok((open, 0., [0., 0.]));
    }
    let diffuse = light
        .diffuse_horizontal_ppfd()
        .ok_or(Error::Invalid("directional canopy needs diffuse light"))?;
    Ok((
        diffuse,
        (open - diffuse).max(0.),
        [sun.east / sun.up, sun.north / sun.up],
    ))
}

impl CrownGrid {
    /// Each channel gets its own horizontal projection. Direct rays are
    /// indexed by their ground intercept, including rays leaving the site.
    /// Footprints arrive in descending height order, so each bucket does too.
    fn directional_sample(
        &self,
        plants: &[Plant],
        light: &Conditions<'_>,
        midpoint: Tick,
        budget: &mut PhotonBudget,
        seconds: i64,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Sample> {
        let (footprints, clipped_projection_m2) = self.footprints(plants)?;
        let width = self.grid.width_m.0;
        let area = width * width;
        let cells = self.grid.cells()?;
        let z0 = light.ground_elevation(0., 0.);
        let has_solids = light.has_solid_geometry();
        let mut result = vec![Exposure::default(); plants.len()];
        let (diffuse, beam, shift) = sun_channels(light)?;
        let ground_shaded = if has_solids && beam > 0. {
            let mut shaded = vec![false; cells];
            for row in 0..self.grid.rows {
                let cy = (f64::from(row) + 0.5) * width;
                for col in 0..self.grid.columns {
                    let cx = (f64::from(col) + 0.5) * width;
                    shaded[(row * self.grid.columns + col) as usize] =
                        light.is_solid_shadow(cx, cy, z0);
                }
            }
            Some(shaded)
        } else {
            None
        };
        let mut ground_ppfd = match &ground_shaded {
            Some(shaded) => shaded
                .iter()
                .map(|&s| if s { diffuse } else { light.open_ppfd() })
                .collect(),
            None => vec![light.open_ppfd(); cells],
        };
        for (is_beam, incoming, slope) in [(false, diffuse, [0., 0.]), (true, beam, shift)] {
            if incoming == 0. {
                continue;
            }
            let mut columns: BTreeMap<(i64, i64), Vec<Share>> = BTreeMap::new();
            let mut overlaps = 0usize;
            for f in &footprints {
                let dz = (f.up_m - z0).max(0.);
                let dx = slope[0] * dz;
                let dy = slope[1] * dz;
                if ![dx, dy].iter().all(|d| (d / width).abs() < 1e14) {
                    return Err(Error::Invalid("unrepresentable crown projection"));
                }
                let range = |a: f64, b: f64, d: f64| {
                    ((a - d) / width).floor() as i64..((b - d) / width).ceil() as i64
                };
                for y in range(f.rect.south_m, f.rect.north_m, dy) {
                    for x in range(f.rect.west_m, f.rect.east_m, dx) {
                        if overlaps.is_multiple_of(256) && cancelled() {
                            return Err(Error::Cancelled);
                        }
                        overlaps += 1;
                        if overlaps > 1_048_576 {
                            return Err(Error::Invalid("crown light overlap work limit"));
                        }
                        let pixel = ray_pixel(x, y, width, dx, dy);
                        if let Some(s) = f.share(pixel) {
                            columns.entry((x, y)).or_default().push(s);
                        }
                    }
                }
            }
            let mut empty = cells;
            for ((x, y), column) in columns {
                let mut through = incoming;
                let mut leaf = 0.;
                let mut wood = 0.;
                for layer in self.layers(&column, area) {
                    if is_beam && has_solids {
                        let layer_dz = (layer.up_m - z0).max(0.);
                        let px = (x as f64 + 0.5) * width + slope[0] * layer_dz;
                        let py = (y as f64 + 0.5) * width + slope[1] * layer_dz;
                        if light.is_solid_shadow(px, py, layer.up_m) {
                            through = 0.;
                            break;
                        }
                    }
                    let flux =
                        through * self.extinction * canopy::mean_factor(layer.optical_depth)?;
                    for s in layer.shares {
                        leaf += flux * s.leaf_m2;
                        wood += flux * s.wood_m2;
                        if s.leaf_m2 > 0. {
                            result[s.plant].ppfd +=
                                flux * (s.leaf_m2 / plants[s.plant].leaf_area_m2);
                        }
                    }
                    through *= (-layer.optical_depth).exp();
                }
                if (0..i64::from(self.grid.columns)).contains(&x)
                    && (0..i64::from(self.grid.rows)).contains(&y)
                {
                    let idx = y as usize * self.grid.columns as usize + x as usize;
                    if !is_beam || ground_shaded.as_ref().is_none_or(|s| !s[idx]) {
                        ground_ppfd[idx] -= incoming - through;
                    }
                    empty -= 1;
                    budget.record_cell(leaf, wood, incoming * area, seconds, column.len())?;
                } else {
                    // The horizontal reference excludes rays whose ground
                    // intercept is outside. Account for their captured part.
                    budget.lateral_intercepted_mol += (leaf + wood) * seconds as f64 * 1e-6;
                    budget.record_cell(leaf, wood, leaf + wood, seconds, column.len())?;
                }
            }
            budget.record_cell(0., 0., incoming * area * empty as f64, seconds, 0)?;
        }
        for (p, e) in plants.iter().zip(&mut result) {
            e.gross = p
                .effective_leaf_response
                .evaluate(e.ppfd)?
                .gross_umol_co2_m2_s;
        }
        for v in &mut ground_ppfd {
            *v = v.max(0.);
        }
        Ok(Sample {
            plants: result,
            ground: CrownLight {
                midpoint,
                grid: self.grid.clone(),
                ground_ppfd,
                refined_ground: BTreeMap::new(),
                clipped_projection_m2,
            },
        })
    }

    pub(super) fn sample_count(&self) -> Result<usize> {
        let base = self.grid.cells()?;
        let mut count = base;
        for r in &self.refinements {
            if r.cell.0 as usize >= base || !(2..=256).contains(&r.divisions) {
                return Err(Error::Invalid("optical refinement cell or divisions"));
            }
            let block = OpticalBlock::new(&self.grid, r.cell, r.divisions);
            if !positive(block.pixel(0, 0).area()) {
                return Err(Error::Invalid("unrepresentable optical subpixel"));
            }
            count += (r.divisions * r.divisions - 1) as usize;
            if count > 65_536 {
                return Err(Error::Invalid("optical sampling grid exceeds 65536 cells"));
            }
        }
        Ok(count)
    }
    fn block(&self, cell: CellId) -> OpticalBlock {
        let divisions = self
            .refinements
            .binary_search_by_key(&cell.0, |r| r.cell.0)
            .map_or(1, |i| self.refinements[i].divisions);
        OpticalBlock::new(&self.grid, cell, divisions)
    }
    pub fn validate(&self, scenario: &Scenario, plot: &Grid) -> Result<()> {
        self.sample_count()?;
        if self
            .refinements
            .windows(2)
            .any(|pair| pair[0].cell == pair[1].cell)
        {
            return Err(Error::Invalid("duplicate optical refinement cell"));
        }
        if !positive(self.extinction)
            || self.model != CROWN_MODEL
            || !self.grid.same_extent(plot)
            || !positive(self.grid.width_m.0.powi(2))
            || scenario.organ_allocation.is_none()
            || scenario.canopy_model.is_some()
            || self.provenance.trim().is_empty()
        {
            return Err(Error::Invalid(
                "crown light grid, organ pools, exclusive canopy or provenance",
            ));
        }
        Ok(())
    }
    pub(super) fn on_plot(&self, bounds: Rect) -> Result<Rect> {
        let width = self.grid.width_m.0;
        bounds
            .intersection(Rect {
                west_m: 0.,
                south_m: 0.,
                east_m: f64::from(self.grid.columns) * width,
                north_m: f64::from(self.grid.rows) * width,
            })
            .ok_or(Error::Invalid("surveyed crown outside plot"))
    }
    pub(super) fn footprints(&self, plants: &[Plant]) -> Result<(Vec<CrownFootprint>, f64)> {
        let width = self.grid.width_m.0;
        let extent = [
            width * f64::from(self.grid.columns),
            width * f64::from(self.grid.rows),
        ];
        let mut clipped = 0.;
        let mut footprints = vec![];
        for (index, p) in plants.iter().enumerate() {
            let woody_index = p
                .cohort
                .as_ref()
                .and_then(|c| c.woody_area_index)
                .unwrap_or(0.);
            if p.leaf_area_m2 == 0. && woody_index == 0. {
                continue;
            }
            let footprint = if let Some(patch) = p
                .cohort
                .as_ref()
                .and_then(|c| c.foliage_patch.as_deref())
                .copied()
            {
                patch
            } else if let Some(survey) = &p.crown_survey {
                let full = survey.bounds(p.east_m, p.north_m)?;
                let inside = self.on_plot(full)?;
                clipped += (full.area() - inside.area()).max(0.);
                inside
            } else {
                let crown = p
                    .organs
                    .as_ref()
                    .ok_or(Error::Invalid("crown light requires organ pools"))?
                    .foliated_crown_projection_m2;
                let half = 0.5 * crown.sqrt();
                let rect = match self.boundary {
                    Boundary::ConfineFoliageToPlot => Rect {
                        west_m: (p.east_m - half).max(0.),
                        east_m: (p.east_m + half).min(extent[0]),
                        south_m: (p.north_m - half).max(0.),
                        north_m: (p.north_m + half).min(extent[1]),
                    },
                };
                clipped += (crown - rect.area()).max(0.);
                rect
            };
            let Rect {
                west_m: west,
                east_m: east,
                south_m: south,
                north_m: north,
            } = footprint;
            let inside = footprint.area();
            if !positive(inside) {
                return Err(Error::Invalid("unrepresentable crown footprint"));
            }
            let ground = p.ground_up_m.unwrap_or(0.);
            let up_m = ground + p.height_m;
            if !up_m.is_finite() || (p.height_m > 0. && up_m <= ground) {
                return Err(Error::Invalid("unrepresentable crown plane elevation"));
            }
            footprints.push(CrownFootprint {
                plant: index,
                up_m,
                rect: footprint,
                inside_m2: inside,
                leaf_m2: p.leaf_area_m2,
                woody_index,
                columns: (west / width).floor() as u32
                    ..self.grid.columns.min((east / width).ceil() as u32),
                rows: (south / width).floor() as u32
                    ..self.grid.rows.min((north / width).ceil() as u32),
            });
        }
        if !clipped.is_finite() {
            return Err(Error::Invalid("crown projection overflow"));
        }
        footprints.sort_unstable_by(|a, b| {
            b.up_m
                .total_cmp(&a.up_m)
                .then_with(|| plants[a.plant].id.cmp(&plants[b.plant].id))
        });
        Ok((footprints, clipped))
    }
    /// Foliated tree and palm projections. A class supplies one effective support
    /// for all its stems, including when no explicit foliage patch was supplied.
    pub(super) fn tree_projections(&self, plants: &[Plant]) -> Result<Vec<(Rect, bool)>> {
        let (footprints, _) = self.footprints(plants)?;
        Ok(footprints
            .into_iter()
            .filter_map(|f| {
                let p = &plants[f.plant];
                (f.leaf_m2 > 0. && matches!(p.form, Form::Tree | Form::Palm))
                    .then_some((f.rect, p.cohort.is_some()))
            })
            .collect())
    }

    /// Horizontal crown planes in the local site elevation frame for directional sight lines.
    pub(super) fn sun_planes(&self, plants: &[Plant]) -> Result<Vec<(Rect, f64)>> {
        let (footprints, _) = self.footprints(plants)?;
        Ok(footprints.into_iter().map(|f| (f.rect, f.up_m)).collect())
    }

    /// Visit every sampled optical pixel intersecting `footprint`, including refined subpixels.
    pub(super) fn visit_footprint_pixels(
        &self,
        footprint: &CrownFootprint,
        mut visit: impl FnMut((u32, u32, u32), Rect, f64, f64),
    ) {
        for row in footprint.rows.clone() {
            for col in footprint.columns.clone() {
                let cell = CellId(row * self.grid.columns + col);
                let block = self.block(cell);
                let width = self.grid.width_m.0 / f64::from(block.divisions);
                if block.divisions == 1 {
                    let pixel = block.pixel(0, 0);
                    if let Some(overlap) = footprint.rect.intersection(pixel) {
                        visit((cell.0, 0, 0), pixel, overlap.area(), width);
                    }
                } else if let Some(part) = footprint
                    .rect
                    .intersection(OpticalBlock::new(&self.grid, cell, 1).pixel(0, 0))
                {
                    for y in block.axis_at(row, part.south_m)..=block.axis_at(row, part.north_m) {
                        for x in block.axis_at(col, part.west_m)..=block.axis_at(col, part.east_m) {
                            let pixel = block.pixel(x, y);
                            if let Some(overlap) = part.intersection(pixel) {
                                visit((cell.0, x, y), pixel, overlap.area(), width);
                            }
                        }
                    }
                }
            }
        }
    }
    fn layers<'a>(&self, column: &'a [Share], area: f64) -> impl Iterator<Item = FoliageLayer<'a>> {
        let k = self.extinction;
        column.chunk_by(|a, b| a.up_m == b.up_m).map(move |layer| {
            let lai = layer.iter().map(|s| s.leaf_m2).sum::<f64>() / area;
            let wai = layer.iter().map(|s| s.wood_m2).sum::<f64>() / area;
            FoliageLayer {
                shares: layer,
                up_m: layer[0].up_m,
                lai,
                wai,
                optical_depth: k * (lai + wai),
            }
        })
    }
    fn column_flux(
        &self,
        column: &[Share],
        area: f64,
        (x, y): (f64, f64),
        light: &Conditions<'_>,
        plants: &[Plant],
        result: &mut [Exposure],
    ) -> Result<(f64, f64, f64)> {
        let mut leaf = 0.;
        let mut wood = 0.;
        let mut transmission = 1.;
        let ground_up = light.ground_elevation(x, y);
        for layer in self.layers(column, area) {
            if layer.up_m <= ground_up {
                break;
            }
            let external = light.light_at_elevation(x, y, layer.up_m).1;
            let depth = layer.optical_depth;
            let intercepted_per_leaf = self.extinction * canopy::mean_factor(depth)?;
            let ppfd = external * transmission * intercepted_per_leaf;
            for s in layer.shares {
                wood += ppfd * s.wood_m2;
                if s.leaf_m2 == 0. {
                    continue;
                }
                let p = &plants[s.plant];
                let fraction = s.leaf_m2 / p.leaf_area_m2;
                result[s.plant].ppfd += ppfd * fraction;
                result[s.plant].gross += p
                    .effective_leaf_response
                    .evaluate(ppfd)?
                    .gross_umol_co2_m2_s
                    * fraction;
                leaf += ppfd * s.leaf_m2;
            }
            transmission *= (-depth).exp();
        }
        let ground = light.light_at_elevation(x, y, ground_up).1 * transmission;
        Ok((ground, leaf, wood))
    }
    pub fn sample(
        &self,
        plants: &[Plant],
        light: &Conditions<'_>,
        midpoint: Tick,
        budget: &mut PhotonBudget,
        seconds: i64,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Sample> {
        if self.directional {
            return self.directional_sample(plants, light, midpoint, budget, seconds, cancelled);
        }
        let (footprints, clipped_projection_m2) = self.footprints(plants)?;
        let tiles = CrownTiles::new(&self.grid, &footprints);
        let cells = self.grid.cells()?;
        let mut ground_ppfd = Vec::with_capacity(cells);
        let mut refined_ground = BTreeMap::new();
        let mut result = vec![Exposure::default(); plants.len()];
        let mut column = Vec::new();
        let mut overlaps = 0;
        let mut sampled = 0u32;
        for cell in 0..cells as u32 {
            let block = self.block(CellId(cell));
            let candidates = tiles.at(block.col, block.row);
            // Filter the tile once before visiting all subpixels of a refined cell.
            let local: Vec<_>;
            let candidates = if block.divisions > 1 {
                local = candidates
                    .iter()
                    .copied()
                    .filter(|&i| {
                        footprints[i].columns.contains(&block.col)
                            && footprints[i].rows.contains(&block.row)
                    })
                    .collect();
                &local
            } else {
                candidates
            };
            let mut subpixels = Vec::new();
            let mut parent_mean = 0.;
            for sy in 0..block.divisions {
                for sx in 0..block.divisions {
                    if sampled > 0 && sampled.is_multiple_of(256) && cancelled() {
                        return Err(Error::Cancelled);
                    }
                    sampled += 1;
                    let pixel = block.pixel(sx, sy);
                    let (x, y) = block.center(sx, sy);
                    let area = block.area(pixel);
                    column.clear();
                    column.extend(
                        candidates
                            .iter()
                            .filter_map(|&i| footprints[i].share(pixel)),
                    );
                    overlaps += column.len();
                    if overlaps > 1_048_576 {
                        return Err(Error::Invalid("crown light overlap work limit"));
                    }
                    let (ground, leaf, wood) =
                        self.column_flux(&column, area, (x, y), light, plants, &mut result)?;
                    budget.record_cell(
                        leaf,
                        wood,
                        light.open_ppfd() * area,
                        seconds,
                        column.len(),
                    )?;
                    if block.divisions == 1 {
                        parent_mean = ground;
                    } else {
                        parent_mean += ground * (area / self.grid.width_m.0.powi(2));
                        subpixels.push(ground);
                    }
                }
            }
            ground_ppfd.push(parent_mean);
            if !subpixels.is_empty() {
                refined_ground.insert(
                    cell,
                    RefinedGround {
                        divisions: block.divisions,
                        ground_ppfd: subpixels,
                    },
                );
            }
        }
        Ok(Sample {
            plants: result,
            ground: CrownLight {
                midpoint,
                grid: self.grid.clone(),
                ground_ppfd,
                refined_ground,
                clipped_projection_m2,
            },
        })
    }
}
impl Run {
    /// Integrate horizontal photon exposure from the current boundary up to `end`
    /// on the same branch, sampling each step with its configured light clock.
    pub fn crown_exposure(
        &self,
        end: Tick,
        east: Metres,
        north: Metres,
        heights: &[Metres],
    ) -> Result<CrownExposure> {
        self.crown_exposure_with(end, east, north, heights, CrownSensor::default())
    }
    /// As above, with an explicit sensor footprint and optional optical exclusion.
    pub fn crown_exposure_with(
        &self,
        end: Tick,
        east: Metres,
        north: Metres,
        heights: &[Metres],
        sensor: CrownSensor,
    ) -> Result<CrownExposure> {
        let start = self.state().at;
        let step = self.step_seconds();
        if end <= start || !self.garden().covers(end) || (end.0 - start.0) % step != 0 {
            return Err(Error::Invalid(
                "light exposure requires covered, increasing integration boundaries",
            ));
        }
        let mut run = self.clone();
        let sample = self.light_sample_seconds();
        let mut at = start.0;
        let mut duration = run.garden().sample_duration(start, sample)?;
        let mut profile =
            run.crown_profile_at(east, north, heights, Tick(at + duration / 2), sensor)?;
        let mut total = CrownExposure {
            interval_start: start,
            interval_end: end,
            samples: 0,
            grid: profile.grid.clone(),
            cell: profile.cell,
            refined_pixel: profile.refined_pixel,
            east_m: east,
            north_m: north,
            open_mol_m2: 0.,
            readings: heights
                .iter()
                .map(|&height_m| LightExposure {
                    height_m,
                    before_foliage_mol_m2: 0.,
                    received_mol_m2: 0.,
                })
                .collect(),
        };
        loop {
            let to_mol = duration as f64 * 1e-6;
            total.samples += 1;
            total.open_mol_m2 += profile.open_ppfd * to_mol;
            for (sum, sample) in total.readings.iter_mut().zip(&profile.readings) {
                sum.before_foliage_mol_m2 += sample.ppfd_before_foliage * to_mol;
                sum.received_mol_m2 += sample.ppfd * to_mol;
            }
            at += duration;
            if at == end.0 {
                break;
            }
            if at == profile.interval_end.0 {
                run.seek(Tick(at))?;
            }
            duration = run
                .garden()
                .sample_duration(Tick(at), sample.min(run.state().at.0 + step - at))?;
            profile =
                run.crown_profile_at(east, north, heights, Tick(at + duration / 2), sensor)?;
        }
        if !total.open_mol_m2.is_finite()
            || total
                .readings
                .iter()
                .any(|s| !s.before_foliage_mol_m2.is_finite() || !s.received_mol_m2.is_finite())
        {
            return Err(Error::Invalid("light exposure overflow"));
        }
        Ok(total)
    }

    /// Observe the following integration midpoint using the current committed foliage.
    /// A sensor exactly at a foliage plane receives the light immediately above it.
    pub fn crown_profile(
        &self,
        east: Metres,
        north: Metres,
        heights: &[Metres],
    ) -> Result<CrownProfile> {
        self.crown_profile_with(east, north, heights, CrownSensor::default())
    }
    /// As above, with an explicit sensor footprint and optional optical exclusion.
    pub fn crown_profile_with(
        &self,
        east: Metres,
        north: Metres,
        heights: &[Metres],
        sensor: CrownSensor,
    ) -> Result<CrownProfile> {
        if !self.garden().covers_open(self.state().at) {
            return Err(Error::Invalid("no following interval for a light profile"));
        }
        let midpoint = Tick(self.state().at.0 + self.step_seconds() / 2);
        self.crown_profile_at(east, north, heights, midpoint, sensor)
    }

    fn crown_profile_at(
        &self,
        east: Metres,
        north: Metres,
        heights: &[Metres],
        midpoint: Tick,
        sensor: CrownSensor,
    ) -> Result<CrownProfile> {
        let state = self.state();
        let crown = self
            .world
            .scenario
            .crown_light
            .as_ref()
            .ok_or(Error::Invalid(
                "a light profile requires a crown light grid",
            ))?;
        let cell = crown
            .grid
            .locate(east, north)
            .ok_or(Error::Invalid("light profile outside plot"))?;
        if heights.is_empty() || heights.iter().any(|h| !h.0.is_finite() || h.0 < 0.) {
            return Err(Error::Invalid(
                "sensor heights must be finite and nonnegative",
            ));
        }
        let light = self.garden_at(midpoint).conditions(midpoint)?;
        let open_ppfd = light.open_ppfd();
        if !open_ppfd.is_finite() {
            return Err(Error::Invalid("light profile irradiance overflow"));
        }
        if sensor.point && !crown.directional {
            return Err(Error::Invalid(
                "point sensors require directional crown light",
            ));
        }
        let (mut footprints, _) = crown.footprints(&state.plants)?;
        if let Some(id) = sensor.omit {
            let index = state
                .plants
                .iter()
                .position(|p| p.id == id)
                .ok_or(Error::Invalid("omitted sensor plant is absent"))?;
            footprints.retain(|f| f.plant != index);
        }
        let block = crown.block(cell);
        let pixel = block.pixel(
            block.axis_at(block.col, east.0),
            block.axis_at(block.row, north.0),
        );
        let column: Vec<_> = footprints
            .iter()
            .filter_map(|f| {
                if sensor.point {
                    f.point_share(east.0, north.0)
                } else {
                    f.share(pixel)
                }
            })
            .collect();
        let mut lai_above = 0.;
        let mut wai_above = 0.;
        let mut foliage_through = 1.;
        let mut through = 1.;
        let mut planes = Vec::new();
        for layer in crown.layers(&column, if sensor.point { 1. } else { block.area(pixel) }) {
            if !layer.optical_depth.is_finite() {
                return Err(Error::Invalid("non-finite optical depth"));
            }
            lai_above += layer.lai;
            wai_above += layer.wai;
            if !lai_above.is_finite() || !wai_above.is_finite() {
                return Err(Error::Invalid("non-finite column leaf area index"));
            }
            let transmission = (-layer.optical_depth).exp();
            through *= transmission;
            foliage_through *= if layer.wai == 0. {
                transmission
            } else {
                (-crown.extinction * layer.lai).exp()
            };
            planes.push((layer.up_m, lai_above, wai_above, foliage_through, through));
        }
        let ground_up = light.ground_elevation(east.0, north.0);
        let readings = heights
            .iter()
            .map(|&height| {
                let up = ground_up + height.0;
                if !up.is_finite() || (height.0 > 0. && up <= ground_up) {
                    return Err(Error::Invalid("unrepresentable sensor elevation"));
                }
                let count = planes.partition_point(|p| p.0 > up);
                let (_, lai, wai, foliage, fraction) = if count == 0 {
                    (0., 0., 0., 1., 1.)
                } else {
                    planes[count - 1]
                };
                let (solid_shadow, ppfd_before_foliage) =
                    light.light_at_elevation(east.0, north.0, up);
                let (foliage, fraction) = if crown.directional && open_ppfd > 0. && !solid_shadow {
                    let (diffuse, beam, slope) = sun_channels(&light)?;
                    let width = crown.grid.width_m.0;
                    let rel_up = (up - ground_up).max(0.);
                    let x = ((east.0 - slope[0] * rel_up) / width).floor() as i64;
                    let y = ((north.0 - slope[1] * rel_up) / width).floor() as i64;
                    let mut direct_lai = 0.;
                    let mut direct_wai = 0.;
                    for f in footprints.iter().take_while(|f| f.up_m > up) {
                        if sensor.point {
                            let dz = f.up_m - up;
                            if let Some(s) =
                                f.point_share(east.0 + slope[0] * dz, north.0 + slope[1] * dz)
                            {
                                direct_lai += s.leaf_m2;
                                direct_wai += s.wood_m2;
                            }
                        } else if let Some(s) = f.share(ray_pixel(
                            x,
                            y,
                            width,
                            slope[0] * (f.up_m - ground_up).max(0.),
                            slope[1] * (f.up_m - ground_up).max(0.),
                        )) {
                            direct_lai += s.leaf_m2 / (width * width);
                            direct_wai += s.wood_m2 / (width * width);
                        }
                    }
                    let combine = |vertical: f64, index: f64| {
                        (diffuse * vertical + beam * (-crown.extinction * index).exp()) / open_ppfd
                    };
                    (
                        combine(foliage, direct_lai),
                        combine(fraction, direct_lai + direct_wai),
                    )
                } else {
                    (foliage, fraction)
                };
                Ok(LightReading {
                    height_m: height,
                    leaf_area_index_above: lai,
                    woody_area_index_above: wai,
                    foliage_transmission: foliage,
                    canopy_transmission: fraction,
                    solid_shadow,
                    ppfd_before_foliage,
                    ppfd: ppfd_before_foliage * fraction,
                })
            })
            .collect::<Result<_>>()?;
        Ok(CrownProfile {
            interval_start: state.at,
            midpoint,
            interval_end: Tick(state.at.0 + self.step_seconds()),
            grid: crown.grid.clone(),
            cell,
            refined_pixel: (block.divisions > 1).then_some(pixel),
            east_m: east,
            north_m: north,
            open_ppfd,
            readings,
        })
    }
}
impl CrownLight {
    /// Intersect the query window with the actual sampled pixels. Report their
    /// original sample centers even where the window covers only part of a pixel.
    pub(super) fn visit_ground_within(
        &self,
        bounds: Rect,
        mut visit: impl FnMut(f64, (f64, f64), f64, f64),
    ) {
        let width = self.grid.width_m.0;
        let range = |lo: f64, hi: f64, count: u32| {
            ((lo / width) as u32).saturating_sub(1)..((hi / width) as u32 + 2).min(count)
        };
        for row in range(bounds.south_m, bounds.north_m, self.grid.rows) {
            for col in range(bounds.west_m, bounds.east_m, self.grid.columns) {
                let cell = CellId(row * self.grid.columns + col);
                let base = OpticalBlock::new(&self.grid, cell, 1);
                let Some(part) = bounds.intersection(base.pixel(0, 0)) else {
                    continue;
                };
                if let Some(sub) = self.refined_ground.get(&cell.0) {
                    let block = OpticalBlock {
                        divisions: sub.divisions,
                        ..base
                    };
                    for y in block.axis_at(row, part.south_m)..=block.axis_at(row, part.north_m) {
                        for x in block.axis_at(col, part.west_m)..=block.axis_at(col, part.east_m) {
                            if let Some(overlap) = part.intersection(block.pixel(x, y)) {
                                visit(
                                    overlap.area(),
                                    block.center(x, y),
                                    sub.ground_ppfd[(y * sub.divisions + x) as usize],
                                    width / f64::from(sub.divisions),
                                );
                            }
                        }
                    }
                } else {
                    visit(
                        part.area(),
                        base.center(0, 0),
                        self.ground_ppfd[cell.0 as usize],
                        width,
                    );
                }
            }
        }
    }
    pub fn coarsest_cell_width(&self) -> Metres {
        let divisions = if self.refined_ground.len() == self.ground_ppfd.len() {
            self.refined_ground
                .values()
                .map(|r| r.divisions)
                .min()
                .unwrap_or(1)
        } else {
            1
        };
        Metres(self.grid.width_m.0 / f64::from(divisions))
    }
    pub fn finest_cell_width(&self) -> Metres {
        Metres(
            self.grid.width_m.0
                / f64::from(
                    self.refined_ground
                        .values()
                        .map(|r| r.divisions)
                        .max()
                        .unwrap_or(1),
                ),
        )
    }
    /// Area mean of midpoint below-canopy light at a different optical support.
    pub fn mean_ground_on(&self, target: &Grid) -> Result<Vec<f64>> {
        if self.grid.cells()? != self.ground_ppfd.len() || !self.grid.same_extent(target) {
            return Err(Error::Invalid("crown field size or reporting extent"));
        }
        let mut average = vec![0.; target.cells()?];
        if !self.refined_ground.is_empty() {
            if target.columns == self.grid.columns && target.rows == self.grid.rows {
                return Ok(self.ground_ppfd.clone());
            }
            for (i, value) in average.iter_mut().enumerate() {
                let rect = OpticalBlock::new(target, CellId(i as u32), 1).pixel(0, 0);
                self.visit_ground_within(rect, |overlap, _, ppfd, _| {
                    *value += ppfd * (overlap / rect.area())
                });
            }
            return Ok(average);
        }
        for (index, &value) in self.ground_ppfd.iter().enumerate() {
            self.grid
                .visit_overlaps(CellId(index as u32), target, |cell| {
                    average[cell.target.0 as usize] += value * cell.target_fraction;
                })?;
        }
        Ok(average)
    }
}
