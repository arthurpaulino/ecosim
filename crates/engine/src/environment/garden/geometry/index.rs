//! Static bounding volume hierarchy over the original list of buildings.
//! Leaves retain source indices because roof outlets and the viewer use that order.
use super::{Building, BuildingVolume};

const LEAF_SIZE: usize = 4;

struct Entry {
    source: usize,
    bounds: Building,
}

pub(in crate::environment::garden) struct BuildingIndex {
    bounds: Building,
    contents: Contents,
}

enum Contents {
    Group(Box<[BuildingIndex; 2]>),
    Buildings(Box<[usize]>),
}

impl BuildingVolume {
    fn bounds(&self) -> Building {
        match self {
            Self::Box(b) => Building {
                min_enu_m: b.min_enu_m,
                max_enu_m: b.max_enu_m,
            },
            Self::Prism(p) => {
                let [x, y] = p.footprint_en_m[0];
                let mut b = Building {
                    min_enu_m: [x, y, p.base_up_m],
                    max_enu_m: [x, y, p.top_up_m],
                };
                for &[x, y] in &p.footprint_en_m[1..] {
                    b.min_enu_m[0] = b.min_enu_m[0].min(x);
                    b.min_enu_m[1] = b.min_enu_m[1].min(y);
                    b.max_enu_m[0] = b.max_enu_m[0].max(x);
                    b.max_enu_m[1] = b.max_enu_m[1].max(y);
                }
                b
            }
        }
    }
}

impl BuildingIndex {
    pub(in crate::environment::garden) fn new(buildings: &[BuildingVolume]) -> Option<Self> {
        if buildings.len() <= 2 * LEAF_SIZE {
            return None;
        }
        let mut entries: Vec<_> = buildings
            .iter()
            .enumerate()
            .map(|(source, b)| Entry {
                source,
                bounds: b.bounds(),
            })
            .collect();
        Some(Self::partition(&mut entries))
    }

    fn partition(entries: &mut [Entry]) -> Self {
        let mut bounds = Building {
            min_enu_m: entries[0].bounds.min_enu_m,
            max_enu_m: entries[0].bounds.max_enu_m,
        };
        for entry in &entries[1..] {
            for axis in 0..3 {
                bounds.min_enu_m[axis] = bounds.min_enu_m[axis].min(entry.bounds.min_enu_m[axis]);
                bounds.max_enu_m[axis] = bounds.max_enu_m[axis].max(entry.bounds.max_enu_m[axis]);
            }
        }
        let contents = if entries.len() <= LEAF_SIZE {
            Contents::Buildings(entries.iter().map(|e| e.source).collect())
        } else {
            let width = |axis: usize| bounds.max_enu_m[axis] - bounds.min_enu_m[axis];
            let axis = usize::from(width(1) > width(0));
            let center = |e: &Entry| e.bounds.min_enu_m[axis].midpoint(e.bounds.max_enu_m[axis]);
            let mid = entries.len() / 2;
            entries.select_nth_unstable_by(mid, |a, b| {
                center(a)
                    .total_cmp(&center(b))
                    .then(a.source.cmp(&b.source))
            });
            let (left, right) = entries.split_at_mut(mid);
            Contents::Group(Box::new([Self::partition(left), Self::partition(right)]))
        };
        // Enclose boundary hits, including tangencies. The exact volume test in
        // the leaf still decides whether a point on the actual roof sees sunlight.
        bounds.min_enu_m = bounds.min_enu_m.map(f64::next_down);
        bounds.max_enu_m = bounds.max_enu_m.map(f64::next_up);
        Self { bounds, contents }
    }

    pub(super) fn shades(
        &self,
        buildings: &[BuildingVolume],
        origin: [f64; 3],
        dir: [f64; 3],
    ) -> bool {
        if !self.bounds.shades(origin, dir) {
            return false;
        }
        match &self.contents {
            Contents::Buildings(ids) => ids.iter().any(|&id| buildings[id].shades(origin, dir)),
            Contents::Group(children) => children.iter().any(|c| c.shades(buildings, origin, dir)),
        }
    }

    pub(super) fn blocks_segment(
        &self,
        buildings: &[BuildingVolume],
        origin: [f64; 3],
        dir: [f64; 3],
        max_t: f64,
    ) -> bool {
        if !self.bounds.blocks_segment(origin, dir, max_t) {
            return false;
        }
        match &self.contents {
            Contents::Buildings(ids) => ids
                .iter()
                .any(|&id| buildings[id].blocks_segment(origin, dir, max_t)),
            Contents::Group(children) => children
                .iter()
                .any(|c| c.blocks_segment(buildings, origin, dir, max_t)),
        }
    }
}
