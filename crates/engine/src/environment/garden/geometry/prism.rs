//! Vertical prisms in local east/north/up metres. Footprints are convex and counterclockwise.
use super::*;

type Point = [f64; 2];

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn offset(a: Point, origin: Point) -> Point {
    [a[0] - origin[0], a[1] - origin[1]]
}

fn edges(vertices: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    vertices
        .iter()
        .copied()
        .zip(vertices.iter().copied().cycle().skip(1))
}

pub(crate) fn signed_area(vertices: &[Point]) -> f64 {
    let Some(&origin) = vertices.first() else {
        return 0.;
    };
    vertices[1..]
        .windows(2)
        .map(|p| cross(offset(p[0], origin), offset(p[1], origin)) * 0.5)
        .sum()
}

/// Sutherland–Hodgman clipping, retaining the inside of each directed edge.
pub(crate) fn clipped(subject: &[Point], boundary: &[Point]) -> Vec<Point> {
    let mut input = subject.to_vec();
    let mut output = Vec::with_capacity(subject.len() + boundary.len());
    for (a, b) in edges(boundary) {
        let Some(mut last) = input.last().copied() else {
            break;
        };
        let edge = offset(b, a);
        let side = |p| cross(edge, offset(p, a));
        let mut previous = side(last);
        for &point in &input {
            let current = side(point);
            if (previous < 0. && current > 0.) || (previous > 0. && current < 0.) {
                let fraction = previous / (previous - current);
                let mut cut = [
                    last[0] + fraction * (point[0] - last[0]),
                    last[1] + fraction * (point[1] - last[1]),
                ];
                for axis in 0..2 {
                    if a[axis] == b[axis] {
                        cut[axis] = a[axis];
                    }
                }
                output.push(cut);
            }
            if current >= 0. {
                output.push(point);
            }
            last = point;
            previous = current;
        }
        std::mem::swap(&mut input, &mut output);
        output.clear();
    }
    input
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prism {
    pub footprint_en_m: Vec<[f64; 2]>,
    pub base_up_m: f64,
    pub top_up_m: f64,
}

impl Prism {
    pub(crate) fn prepare(&mut self) -> Result<()> {
        let vertices = &mut self.footprint_en_m;
        if vertices.len() > 1 && vertices.first() == vertices.last() {
            vertices.pop();
        }
        if !(3..=64).contains(&vertices.len())
            || !vertices.iter().flatten().all(|v| v.is_finite())
            || !(self.top_up_m - self.base_up_m).is_finite()
            || self.top_up_m <= self.base_up_m
        {
            return Err(Error::Invalid(
                "building prism requires 3–64 finite corners and positive height",
            ));
        }
        let area = signed_area(vertices);
        if !area.is_finite() || area == 0. {
            return Err(Error::Invalid("building footprint area"));
        }
        if area < 0. {
            vertices.reverse();
        }
        // Checking every other corner also rejects self-intersecting star polygons.
        for (i, (a, b)) in edges(vertices).enumerate() {
            let edge = offset(b, a);
            for (j, &p) in vertices.iter().enumerate() {
                if j != i && j != (i + 1) % vertices.len() {
                    let side = cross(edge, offset(p, a));
                    if !side.is_finite() || side <= 0. {
                        return Err(Error::Invalid(
                            "building footprint requires an ordered, strictly convex outline",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn shades(&self, origin: [f64; 3], dir: [f64; 3]) -> bool {
        // Conditions calls this for sun.up > 0. Clip the ray against the roof/base
        // and every inward half-plane of the horizontal footprint.
        let mut enter = ((self.base_up_m - origin[2]) / dir[2]).max(0.);
        let mut exit = (self.top_up_m - origin[2]) / dir[2];
        if exit <= 0. || exit < enter {
            return false;
        }
        for (a, b) in edges(&self.footprint_en_m) {
            let edge = offset(b, a);
            let side = cross(edge, offset([origin[0], origin[1]], a));
            let slope = cross(edge, [dir[0], dir[1]]);
            if slope > 0. {
                enter = enter.max(-side / slope);
            } else if slope < 0. {
                exit = exit.min(-side / slope);
            } else if side < 0. {
                return false;
            }
            if exit < enter {
                return false;
            }
        }
        exit > 0.
    }

    pub(super) fn blocks_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        let mut enter = 0_f64;
        let mut exit = max_t - 1e-9;
        if exit <= 1e-9 {
            return false;
        }
        if dir[2] == 0. {
            if !(self.base_up_m..=self.top_up_m).contains(&origin[2]) {
                return false;
            }
        } else {
            let a = (self.base_up_m - origin[2]) / dir[2];
            let b = (self.top_up_m - origin[2]) / dir[2];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if exit < enter {
                return false;
            }
        }
        for (a, b) in edges(&self.footprint_en_m) {
            let edge = offset(b, a);
            let side = cross(edge, offset([origin[0], origin[1]], a));
            let slope = cross(edge, [dir[0], dir[1]]);
            if slope > 0. {
                enter = enter.max(-side / slope);
            } else if slope < 0. {
                exit = exit.min(-side / slope);
            } else if side < 0. {
                return false;
            }
            if exit < enter {
                return false;
            }
        }
        exit > 1e-9
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oblique_face_and_elevated_roof_clip_the_forward_ray() {
        let prism = Prism {
            footprint_en_m: vec![[0., 0.], [4., 0.], [0., 4.]],
            base_up_m: 1.,
            top_up_m: 3.,
        };
        assert!(prism.shades([3., 3., 0.], [-1., 0., 1.]));
        assert!(!prism.shades([3., 3., 0.], [1., 0., 1.]));
        assert!(!prism.shades([3., 3., 0.], [0., 0., 1.]));
        assert!(!prism.shades([1., 1., 3.], [0., 0., 1.]));
        assert!(!prism.shades([1., 1., 0.], [1., 0., 0.1]));
        // Touches the diagonal at the roof before leaving the height slab.
        assert!(prism.shades([5., 2., 0.], [-1., 0., 1.]));
    }
}
