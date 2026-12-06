//! Measure a reconstructed woody graph through stem-centred vertical strips.
use super::{Error, Result, WoodyStructure};
use serde::Serialize;

#[derive(Serialize)]
pub struct WoodySpread {
    pub protocol: &'static str,
    pub protocol_sha256: String,
    pub crown_base_m: f64,
    pub maximum_opposed_diameter_m: f64,
    /// Bounds on the farthest horizontal separation anywhere above the crown base.
    pub horizontal_span_bounds_m: [f64; 2],
    /// Ordered counterclockwise from site east, every five degrees towards north.
    pub radii_ccw_from_east_m: Vec<f64>,
}

impl WoodyStructure<'_> {
    /// Continuous centreline analogue of the TreeML-SM leaf-off survey measurement.
    pub fn spread_above(&self, crown_base_m: f64) -> Result<WoodySpread> {
        if !crown_base_m.is_finite() || crown_base_m < 0. {
            return Err(Error::Invalid("negative or nonfinite crown base height"));
        }
        if !self
            .nodes
            .iter()
            .any(|n| n.east_north_up_m[2] > crown_base_m)
        {
            return Err(Error::Invalid("no woody structure above the crown base"));
        }
        let mut radii = vec![0.0_f64; 72];
        let mut lower_span = 0.0_f64;
        // As in the survey, use the sign of x for each half-strip, except
        // along the y axis where the sign of y distinguishes the two sides.
        for angle in -17_i32..=18 {
            let (s, c) = match angle {
                0 => (0., 1.),
                18 => (1., 0.),
                _ => (f64::from(angle * 5).to_radians()).sin_cos(),
            };
            let half_plane = usize::from(angle == 18);
            let mut min_projection = f64::INFINITY;
            let mut max_projection = f64::NEG_INFINITY;
            for node in &self.nodes {
                let Some(parent) = node.parent else { continue };
                let a = self
                    .nodes
                    .get(parent)
                    .ok_or(Error::Invalid("missing woody parent"))?
                    .east_north_up_m;
                let b = node.east_north_up_m;
                let mut strip = Interval::default();
                if !strip.above(a[2] - crown_base_m, b[2] - crown_base_m)? {
                    continue;
                }
                let xy = |t: f64, axis: usize| (1. - t) * a[axis] + t * b[axis];
                for t in [strip.start, strip.end] {
                    let projection = c * xy(t, 0) + s * xy(t, 1);
                    if !projection.is_finite() {
                        return Err(Error::Invalid("woody projection overflow"));
                    }
                    min_projection = min_projection.min(projection);
                    max_projection = max_projection.max(projection);
                }
                let cross_a = c * a[1] - s * a[0];
                let cross_b = c * b[1] - s * b[0];
                // Thresholds come from the acquisition protocol, in metres.
                if !strip.above(0.05 - cross_a, 0.05 - cross_b)?
                    || !strip.above(0.05 + cross_a, 0.05 + cross_b)?
                {
                    continue;
                }
                for (side, sign) in [(0, 1.), (36, -1.)] {
                    let mut portion = strip;
                    if !portion.above(sign * a[half_plane], sign * b[half_plane])? {
                        continue;
                    }
                    let index = (angle + side).rem_euclid(72) as usize;
                    // Distance from the origin is convex along a straight segment.
                    for t in [portion.start, portion.end] {
                        let radius = xy(t, 0).hypot(xy(t, 1));
                        if !radius.is_finite() {
                            return Err(Error::Invalid("woody radius overflow"));
                        }
                        radii[index] = radii[index].max(radius);
                    }
                }
            }
            lower_span = lower_span.max(max_projection - min_projection);
        }
        for radius in &mut radii {
            *radius = (*radius * 100.).round_ties_even() / 100.;
        }
        let diameter = (0..36).map(|i| radii[i] + radii[i + 36]).fold(0., f64::max);
        // The direction of the most widely separated pair is within half
        // the angular spacing of a measured projection axis.
        let upper_span = lower_span / 2.5_f64.to_radians().cos();
        if !diameter.is_finite() || !upper_span.is_finite() {
            return Err(Error::Invalid("woody diameter overflow"));
        }
        Ok(WoodySpread {
            protocol: "woody-strip-spread",
            protocol_sha256: crate::checksum(include_bytes!("woody_spread.rs")),
            crown_base_m,
            radii_ccw_from_east_m: radii,
            maximum_opposed_diameter_m: diameter,
            horizontal_span_bounds_m: [lower_span, upper_span],
        })
    }
}

#[derive(Clone, Copy)]
struct Interval {
    start: f64,
    end: f64,
}
impl Default for Interval {
    fn default() -> Self {
        Self { start: 0., end: 1. }
    }
}
impl Interval {
    /// Retain the part of a segment where a linearly interpolated value is positive.
    fn above(&mut self, a: f64, b: f64) -> Result<bool> {
        if !a.is_finite() || !b.is_finite() {
            return Err(Error::Invalid("woody measurement geometry overflow"));
        }
        if a <= 0. && b <= 0. {
            return Ok(false);
        }
        if a <= 0. || b <= 0. {
            let scale = a.abs().max(b.abs());
            let crossing = (a / scale) / (a / scale - b / scale);
            if a <= 0. {
                self.start = self.start.max(crossing);
            } else {
                self.end = self.end.min(crossing);
            }
        }
        Ok(self.start < self.end)
    }
}
