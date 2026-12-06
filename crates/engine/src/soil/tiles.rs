//! Static mixed-resolution planar nutrient stores on an aligned fine lattice (`static-nutrient-tiles`).
//!
//! Coarse/fine boundary flux conservation follows Berger & Colella (1989,
//! `doi:10.1016/0021-9991(89)90035-1`, §3). Unlisted cells stay fine; exterior boundaries are closed.
use crate::{CellId, Error, Grid, Metres, Result};
use serde::{Deserialize, Serialize};

pub const MODEL: &str = "static-nutrient-tiles";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub west_column: u32,
    pub south_row: u32,
    pub edge_cells: u32,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub model: String,
    pub grid: Grid,
    pub coarse_tiles: Vec<Tile>,
    pub provenance: String,
}

/// Owner IDs are the row-major fine-cell IDs of tile southwest corners.
pub(crate) struct TileMap {
    grid: Grid,
    owner: Vec<u32>,
}
impl TileMap {
    pub(crate) fn build(spec: &Layout, landscape: &Grid) -> Result<Self> {
        let g = &spec.grid;
        let n = g.cells()?;
        if spec.model != MODEL || spec.provenance.trim().is_empty() || !g.same_extent(landscape) {
            return Err(Error::Invalid("tile model, provenance or extent"));
        }
        let mut owner = vec![u32::MAX; n];
        for t in &spec.coarse_tiles {
            let w = t.edge_cells;
            if w < 2
                || !w.is_power_of_two()
                || !t.west_column.is_multiple_of(w)
                || !t.south_row.is_multiple_of(w)
                || t.west_column.checked_add(w).is_none_or(|x| x > g.columns)
                || t.south_row.checked_add(w).is_none_or(|y| y > g.rows)
            {
                return Err(Error::Invalid("unaligned or out-of-bounds tile"));
            }
            let id = t.south_row * g.columns + t.west_column;
            for y in t.south_row..t.south_row + w {
                for x in t.west_column..t.west_column + w {
                    let cell = &mut owner[(y * g.columns + x) as usize];
                    if *cell != u32::MAX {
                        return Err(Error::Invalid("overlapping tiles"));
                    }
                    *cell = id;
                }
            }
        }
        for (i, id) in owner.iter_mut().enumerate() {
            if *id == u32::MAX {
                *id = i as u32;
            }
        }
        Ok(Self {
            grid: g.clone(),
            owner,
        })
    }
    pub(crate) fn locate(&self, east: f64, north: f64) -> Option<u32> {
        let id = self.grid.locate(Metres(east), Metres(north))?;
        Some(self.owner[id.0 as usize])
    }
    pub(crate) fn face(&self, from: [f64; 2], to: [f64; 2]) -> Option<(u32, u32)> {
        let cell = |[x, y]: [f64; 2]| self.grid.locate(Metres(x), Metres(y));
        let CellId(a) = cell(from)?;
        let CellId(b) = cell(to)?;
        let cols = self.grid.columns;
        let dx = (a % cols).abs_diff(b % cols);
        let dy = (a / cols).abs_diff(b / cols);
        (dx + dy == 1).then(|| (self.owner[a as usize], self.owner[b as usize]))
    }
}
