use crate::{CellId, Error, Metres, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
    pub width_m: Metres,
}
impl Grid {
    pub fn same_extent(&self, other: &Grid) -> bool {
        self.width_m.0 * f64::from(self.columns) == other.width_m.0 * f64::from(other.columns)
            && self.width_m.0 * f64::from(self.rows) == other.width_m.0 * f64::from(other.rows)
    }
    pub fn cells(&self) -> Result<usize> {
        let n = u64::from(self.columns) * u64::from(self.rows);
        if !(1..=65536).contains(&n)
            || !self.width_m.0.is_finite()
            || self.width_m.0 <= 0.
            || !(self.width_m.0 * f64::from(self.rows.max(self.columns))).is_finite()
        {
            return Err(Error::Invalid("grid bounds"));
        }
        Ok(n as usize)
    }
    pub fn locate(&self, east: Metres, north: Metres) -> Option<CellId> {
        self.cells().ok()?;
        let axis = |position: f64, count: u32| {
            let width = self.width_m.0;
            if !(0.0..f64::from(count) * width).contains(&position) {
                return None;
            }
            // Division can round across an edge. Use the same edge coordinates
            // as the physical mesh and keep the interval half-open.
            let i = (position / width) as u32;
            Some(if position < f64::from(i) * width {
                i - 1
            } else if position >= f64::from(i + 1) * width {
                i + 1
            } else {
                i
            })
        };
        let x = axis(east.0, self.columns)?;
        let y = axis(north.0, self.rows)?;
        Some(CellId(y * self.columns + x))
    }
}

/// Area overlap between cells on two uniform grids with the same ENU footprint.
/// Fractions refer to the source and target areas respectively.
#[derive(Debug)]
pub struct CellOverlap {
    pub target: CellId,
    /// Exact numerator of source_fraction; denominator is the target grid cell count.
    pub source_parts: u32,
    pub source_fraction: f64,
    pub target_fraction: f64,
}

impl Grid {
    /// Visit just the target cells intersecting one source cell. Integer lattice
    /// intersections avoid gaps or slivers at coincident internal boundaries.
    pub fn overlaps(&self, source: CellId, target: &Grid) -> Result<Vec<CellOverlap>> {
        let mut result = Vec::new();
        self.visit_overlaps(source, target, |overlap| result.push(overlap))?;
        Ok(result)
    }

    pub(crate) fn visit_overlaps(
        &self,
        source: CellId,
        target: &Grid,
        mut visit: impl FnMut(CellOverlap),
    ) -> Result<()> {
        self.visit_square_overlaps(source, 1, target, |id, parts| {
            // A single-cell intersection has at most target.cells() parts.
            visit(CellOverlap {
                target: id,
                source_parts: parts as u32,
                source_fraction: parts as f64
                    / (f64::from(target.columns) * f64::from(target.rows)),
                target_fraction: parts as f64 / (f64::from(self.columns) * f64::from(self.rows)),
            });
        })
    }

    /// Each common-lattice area unit covers 1 / source.cells() of a target cell.
    pub(crate) fn visit_square_overlaps(
        &self,
        southwest: CellId,
        edge: u32,
        target: &Grid,
        mut visit: impl FnMut(CellId, u64),
    ) -> Result<()> {
        let n = self.cells()?;
        target.cells()?;
        let col = southwest.0 % self.columns;
        let row = southwest.0 / self.columns;
        if southwest.0 as usize >= n
            || !self.same_extent(target)
            || edge == 0
            || edge > self.columns - col
            || edge > self.rows - row
        {
            return Err(Error::Invalid(
                "overlap requires a valid square and identical grid extents",
            ));
        }
        fn spans(
            index: u32,
            edge: u32,
            sources: u32,
            targets: u32,
        ) -> impl Iterator<Item = (u32, u64)> {
            let stride = u64::from(sources);
            let start = u64::from(index) * u64::from(targets);
            let end = u64::from(index + edge) * u64::from(targets);
            (start / stride..end.div_ceil(stride))
                .map(move |i| (i as u32, end.min((i + 1) * stride) - start.max(i * stride)))
        }
        for (y, height) in spans(row, edge, self.rows, target.rows) {
            for (x, width) in spans(col, edge, self.columns, target.columns) {
                visit(CellId(y * target.columns + x), height * width);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tick, random_word};

    #[test]
    fn grid_edges_and_keyed_draws() {
        let grid = Grid {
            columns: 2,
            rows: 2,
            width_m: Metres(2.),
        };
        assert_eq!(grid.locate(Metres(2.), Metres(2.)), Some(CellId(3)));
        for x in [4., -0.01, f64::NAN, f64::INFINITY] {
            assert_eq!(grid.locate(Metres(x), Metres(0.)), None)
        }
        let draw = |i| random_word(37, "grid-test", CellId(0), Tick(3), i);
        let a = draw(0);
        assert_ne!(a, draw(1));
        assert_eq!(a, draw(0));
    }

    #[test]
    fn decimal_cell_edges_are_half_open_on_both_axes() {
        for width in [0.1_f64, 0.3, 0.7] {
            let grid = Grid {
                columns: 32,
                rows: 32,
                width_m: Metres(width),
            };
            for i in 1..=32 {
                let edge = f64::from(i) * width;
                for (p, axis) in [
                    (edge.next_down(), Some(i - 1)),
                    (edge, (i < 32).then_some(i)),
                    (edge.next_up(), (i < 32).then_some(i)),
                ] {
                    assert_eq!(grid.locate(Metres(p), Metres(0.)), axis.map(CellId));
                    assert_eq!(
                        grid.locate(Metres(0.), Metres(p)),
                        axis.map(|row| CellId(row * grid.columns))
                    );
                }
            }
        }
    }

    #[test]
    fn overlaps_conserve_area_on_non_nested_rectangular_grids() {
        let src = Grid {
            columns: 5,
            rows: 10,
            width_m: Metres(2.),
        };
        let dst = Grid {
            columns: 2,
            rows: 4,
            width_m: Metres(5.),
        };
        let mut coverage = [0.; 8];
        for i in 0..50 {
            let parts = src.overlaps(CellId(i), &dst).unwrap();
            assert!((parts.iter().map(|p| p.source_fraction).sum::<f64>() - 1.).abs() < 1e-14);
            for p in parts {
                coverage[p.target.0 as usize] += p.target_fraction;
                assert!((4. * p.source_fraction - 25. * p.target_fraction).abs() < 1e-14);
            }
        }
        assert!(coverage.iter().all(|x| (x - 1.).abs() < 1e-14));
        let centre = src.overlaps(CellId(12), &dst).unwrap();
        assert_eq!(
            centre.iter().map(|p| p.target.0).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert!(centre.iter().all(|p| p.source_fraction == 0.25));
        assert!(src.overlaps(CellId(50), &dst).is_err());
        assert!(src.overlaps(CellId(0), &Grid { rows: 5, ..dst }).is_err());
    }
}
