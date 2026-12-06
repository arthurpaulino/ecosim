//! Direct-beam visibility and projected sky-view factor in local ENU metres (`site-beam-visibility`).
//!
//! Uses regular-grid DDA traversal over triangulated terrain (Amanatides & Woo 1987), static BVH
//! acceleration over building boxes and convex prisms (Pharr, Jakob & Humphreys, PBRT), and
//! cosine-weighted hemisphere integration for radiative sky-view factor (Steyn 1980,
//! `doi:10.1080/07055900.1980.9649091`).
//!
//! **Limits:** Open sky beyond the stored footprint except for declared buildings; omits reflections.
use super::*;
mod index;
pub(super) use index::BuildingIndex;
pub(crate) mod prism;
pub use prism::Prism;

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum BuildingVolume {
    Box(Building),
    Prism(Prism),
}
impl BuildingVolume {
    fn shades(&self, origin: [f64; 3], dir: [f64; 3]) -> bool {
        match self {
            Self::Box(b) => b.shades(origin, dir),
            Self::Prism(p) => p.shades(origin, dir),
        }
    }
    fn blocks_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        match self {
            Self::Box(b) => b.blocks_segment(origin, dir, max_t),
            Self::Prism(p) => p.blocks_segment(origin, dir, max_t),
        }
    }
    pub(crate) fn aabb(&self) -> ([f64; 3], [f64; 3]) {
        match self {
            Self::Box(b) => (b.min_enu_m, b.max_enu_m),
            Self::Prism(p) => {
                let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
                let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
                for &[x, y] in &p.footprint_en_m {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
                ([x0, y0, p.base_up_m], [x1, y1, p.top_up_m])
            }
        }
    }
}

pub const MODEL: &str = "site-beam-visibility";

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Building {
    pub min_enu_m: [f64; 3],
    pub max_enu_m: [f64; 3],
}
impl Building {
    fn shades(&self, origin: [f64; 3], dir: [f64; 3]) -> bool {
        let (mut enter, mut exit) = (0_f64, f64::INFINITY);
        for axis in 0..3 {
            let (min, max) = (self.min_enu_m[axis], self.max_enu_m[axis]);
            if dir[axis] == 0. {
                if !(min..=max).contains(&origin[axis]) {
                    return false;
                }
                continue;
            }
            let a = (min - origin[axis]) / dir[axis];
            let b = (max - origin[axis]) / dir[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if exit < enter {
                return false;
            }
        }
        exit > 0.
    }
    pub(crate) fn blocks_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        let (mut enter, mut exit) = (0_f64, max_t - 1e-9);
        if exit <= 1e-9 {
            return false;
        }
        for axis in 0..3 {
            let (min, max) = (self.min_enu_m[axis], self.max_enu_m[axis]);
            if dir[axis] == 0. {
                if !(min..=max).contains(&origin[axis]) {
                    return false;
                }
                continue;
            }
            let a = (min - origin[axis]) / dir[axis];
            let b = (max - origin[axis]) / dir[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if exit < enter {
                return false;
            }
        }
        exit > 1e-9
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terrain {
    pub grid: Grid,
    /// Southwest-first vertices of (columns+1) by (rows+1), split SW to NE.
    pub vertex_up_m: Vec<f64>,
    #[serde(skip)]
    max_up: f64,
    #[serde(skip)]
    flat: bool,
}
impl Terrain {
    fn validate(&mut self, plot: &Grid) -> Result<()> {
        self.grid.cells()?;
        if !self.grid.same_extent(plot)
            || self.vertex_up_m.len()
                != (self.grid.columns as usize + 1) * (self.grid.rows as usize + 1)
            || !self.vertex_up_m.iter().all(|v| v.is_finite())
        {
            return Err(Error::Invalid("terrain extent, elevations or vertex count"));
        }
        self.max_up = self
            .vertex_up_m
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        self.flat = self.vertex_up_m.iter().all(|h| *h == self.max_up);
        Ok(())
    }
    fn tile_height(&self, col: i32, row: i32, x: f64, y: f64) -> f64 {
        let stride = self.grid.columns as usize + 1;
        let i = row as usize * stride + col as usize;
        let h = &self.vertex_up_m;
        let (x, y) = (x.clamp(0., 1.), y.clamp(0., 1.));
        if x >= y {
            (1. - x) * h[i] + (x - y) * h[i + 1] + y * h[i + stride + 1]
        } else {
            (1. - y) * h[i] + (y - x) * h[i + stride] + x * h[i + stride + 1]
        }
    }
    /// All callers query the closed plot footprint, including its outer mesh vertices.
    pub fn elevation(&self, east: f64, north: f64) -> Option<f64> {
        let width = self.grid.width_m.0;
        if !(0. ..=width * f64::from(self.grid.columns)).contains(&east)
            || !(0. ..=width * f64::from(self.grid.rows)).contains(&north)
        {
            return None;
        }
        let (x, y) = (east / width, north / width);
        let col = (x as i32).min(self.grid.columns as i32 - 1);
        let row = (y as i32).min(self.grid.rows as i32 - 1);
        Some(self.tile_height(col, row, x - f64::from(col), y - f64::from(row)))
    }
    fn shades(&self, origin: [f64; 3], [dx, dy, dz]: [f64; 3]) -> bool {
        if self.flat || origin[2] >= self.max_up || (dx == 0. && dy == 0.) {
            return false;
        }
        let w = self.grid.width_m.0;
        let (x, y) = (origin[0] / w, origin[1] / w);
        let (mut col, mut row) = (x.floor() as i32, y.floor() as i32);
        let crossing = |p: f64, index: i32, d: f64| {
            if d > 0. {
                (f64::from(index + 1) - p) / d
            } else if d < 0. {
                (f64::from(index) - p) / d
            } else {
                f64::INFINITY
            }
        };
        let mut start = 0.;
        while col >= 0 && row >= 0 && col < self.grid.columns as i32 && row < self.grid.rows as i32
        {
            // Ray parameter in cell widths. The terrain minus ray elevation is
            // linear on each triangle and can peak only at an endpoint or diagonal.
            let u = x - f64::from(col);
            let v = y - f64::from(row);
            let next_x = crossing(x, col, dx);
            let next_y = crossing(y, row, dy);
            let end = next_x.min(next_y);
            let blocked = |t: f64| {
                self.tile_height(col, row, u + dx * t, v + dy * t) > origin[2] + (dz * t) * w
            };
            if blocked(end) {
                return true;
            }
            if dx != dy {
                let diagonal = (v - u) / (dx - dy);
                if diagonal > start && diagonal < end && blocked(diagonal) {
                    return true;
                }
            }
            if origin[2] + (dz * end) * w >= self.max_up {
                return false;
            }
            if next_x <= end {
                col += if dx > 0. { 1 } else { -1 };
            }
            if next_y <= end {
                row += if dy > 0. { 1 } else { -1 };
            }
            start = end;
        }
        false
    }
    fn blocks_segment(&self, origin: [f64; 3], [dx, dy, dz]: [f64; 3], max_t: f64) -> bool {
        let limit = max_t - 1e-9;
        if limit <= 1e-9 {
            return false;
        }
        let end_z = origin[2] + dz * limit;
        if origin[2] >= self.max_up && end_z >= self.max_up {
            return false;
        }
        if dx == 0. && dy == 0. {
            return self
                .elevation(origin[0], origin[1])
                .is_some_and(|h| h > origin[2].min(end_z));
        }
        let w = self.grid.width_m.0;
        let max_cells = limit / w;
        let (x, y) = (origin[0] / w, origin[1] / w);
        let (mut col, mut row) = (x.floor() as i32, y.floor() as i32);
        let crossing = |p: f64, index: i32, d: f64| {
            if d > 0. {
                (f64::from(index + 1) - p) / d
            } else if d < 0. {
                (f64::from(index) - p) / d
            } else {
                f64::INFINITY
            }
        };
        let mut start = 0.;
        while start < max_cells {
            let next_x = crossing(x, col, dx);
            let next_y = crossing(y, row, dy);
            let step_end = next_x.min(next_y);
            let end = step_end.min(max_cells);
            if col >= 0 && row >= 0 && col < self.grid.columns as i32 && row < self.grid.rows as i32
            {
                let u = x - f64::from(col);
                let v = y - f64::from(row);
                let blocked = |t: f64| {
                    self.tile_height(col, row, u + dx * t, v + dy * t) > origin[2] + (dz * t) * w
                };
                if (start > 0. && blocked(start)) || blocked(end) {
                    return true;
                }
                if dx != dy {
                    let diagonal = (v - u) / (dx - dy);
                    if diagonal > start && diagonal < end && blocked(diagonal) {
                        return true;
                    }
                }
            }
            if end >= max_cells {
                break;
            }
            if next_x <= step_end {
                col += if dx > 0. { 1 } else { -1 };
            }
            if next_y <= step_end {
                row += if dy > 0. { 1 } else { -1 };
            }
            start = step_end;
        }
        false
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub model: String,
    pub provenance: String,
    pub buildings: Vec<BuildingVolume>,
    pub terrain: Option<std::sync::Arc<Terrain>>,
}
impl Geometry {
    pub(super) fn can_cast_shadow(&self) -> bool {
        !self.buildings.is_empty() || self.terrain.as_ref().is_some_and(|t| !t.flat)
    }
    pub(super) fn has_sloped_terrain(&self) -> bool {
        self.terrain.as_ref().is_some_and(|t| !t.flat)
    }
    pub(super) fn validate(&mut self, grid: &Grid) -> Result<()> {
        if self.model != MODEL
            || self.provenance.trim().is_empty()
            || (self.buildings.is_empty() && self.terrain.is_none())
        {
            return Err(Error::Invalid("site geometry bounds or provenance"));
        }
        for volume in &mut self.buildings {
            match volume {
                BuildingVolume::Prism(p) => p.prepare()?,
                BuildingVolume::Box(b) => {
                    if (0..3).any(|i| {
                        let span = b.max_enu_m[i] - b.min_enu_m[i];
                        !span.is_finite() || span <= 0.
                    }) {
                        return Err(Error::Invalid("building bounds"));
                    }
                }
            }
        }
        if let Some(t) = &mut self.terrain {
            std::sync::Arc::make_mut(t).validate(grid)?;
        }
        Ok(())
    }
    pub fn elevation(&self, east: f64, north: f64) -> f64 {
        self.terrain
            .as_ref()
            .and_then(|t| t.elevation(east, north))
            .unwrap_or(0.)
    }
    pub(super) fn shades(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        index: Option<&BuildingIndex>,
    ) -> bool {
        let blocked = match index {
            Some(index) => index.shades(&self.buildings, origin, dir),
            None => self.buildings.iter().any(|b| b.shades(origin, dir)),
        };
        blocked || self.terrain.as_ref().is_some_and(|t| t.shades(origin, dir))
    }
    pub(super) fn blocks_segment(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        max_t: f64,
        index: Option<&BuildingIndex>,
    ) -> bool {
        let blocked = match index {
            Some(index) => index.blocks_segment(&self.buildings, origin, dir, max_t),
            None => self
                .buildings
                .iter()
                .any(|b| b.blocks_segment(origin, dir, max_t)),
        };
        blocked
            || self
                .terrain
                .as_ref()
                .is_some_and(|t| t.blocks_segment(origin, dir, max_t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn building_slab_handles_roof_parallel_tangent_and_away_rays() {
        let b = Building {
            min_enu_m: [1., 2., 0.],
            max_enu_m: [3., 4., 5.],
        };
        assert!(b.shades([0., 3., 1.], [1., 0., 0.5]));
        assert!(!b.shades([0., 1., 1.], [1., 0., 0.5]));
        assert!(!b.shades([2., 3., 5.], [0., 0., 1.]));
        assert!(b.shades([2., 3., 4.], [0., 0., 1.]));
        assert!(!b.shades([0., 3., 0.], [-1., 0., 1.]));
        assert!(b.shades([0., 4., 4.], [1., 0., 1.]));
    }
    #[test]
    fn indexed_visibility_matches_exhaustive_rays_across_mixed_buildings() {
        let mut buildings = Vec::new();
        // Staggered boxes and elevated prisms exercise gaps,
        // touching roofs, overlapping projections and sensors outside the district.
        for row in 0..4 {
            for col in 0..5 {
                let (x, y) = (f64::from(col) * 4. - 8., f64::from(row) * 4. - 8.);
                buildings.push(if (col + row) % 2 == 0 {
                    BuildingVolume::Box(Building {
                        min_enu_m: [x, y, 0.],
                        max_enu_m: [x + 4., y + 2., 4.],
                    })
                } else {
                    BuildingVolume::Prism(Prism {
                        footprint_en_m: vec![[x, y], [x + 4., y], [x, y + 4.]],
                        base_up_m: 1.,
                        top_up_m: 5.,
                    })
                });
            }
        }
        let index = BuildingIndex::new(&buildings).unwrap();
        for x in -12..=14 {
            for y in -12..=12 {
                for z in [0., 1., 4., 5., 6.] {
                    let origin = [f64::from(x), f64::from(y), z];
                    for dx in [-1., 0., 1.] {
                        for dy in [-1., 0., 1.] {
                            for up in [0.0001, 0.5, 1.] {
                                let dir = [dx, dy, up];
                                assert_eq!(
                                    index.shades(&buildings, origin, dir),
                                    buildings.iter().any(|b| b.shades(origin, dir)),
                                    "origin {origin:?}, direction {dir:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn ridge_on_diagonal_and_neighboring_tile_shade() -> Result<()> {
        let grid = Grid {
            columns: 2,
            rows: 1,
            width_m: Metres(1.),
        };
        let mut t = Terrain {
            grid: grid.clone(),
            vertex_up_m: vec![2., 0., 3., 0., 2., 3.],
            max_up: 0.,
            flat: false,
        };
        t.validate(&grid)?;
        assert_eq!(t.elevation(0.25, 0.75), Some(1.));
        assert_eq!(t.elevation(2., 1.), Some(3.));
        assert_eq!(t.elevation(-0.01, 0.), None);
        // The ray crosses the tall SW-NE diagonal before exiting the tile south.
        assert!(t.shades([0.1, 0.9, 0.5], [1., -1., 0.1]));
        assert!(!t.shades([0.1, 0.9, 3.], [1., -1., 0.1]));
        assert!(t.shades([1., 0., 0.], [1., 0., 1.]));
        assert!(!t.shades([1., 0., 0.], [1., 0., 4.]));
        assert!(!t.shades([1., 0., 0.], [0., 0., 1.]));
        assert!(t.shades([1., 0., 0.], [-1., 0., 1.]));
        Ok(())
    }
}
