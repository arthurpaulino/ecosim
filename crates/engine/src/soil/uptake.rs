//! Synthetic demands, settled together at the start of a forcing interval.
use crate::{CellId, Error, Result};
use serde::Deserialize;

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, Deserialize)]
pub struct PlantId(pub u32);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demand<P = PlantId> {
    pub plant: P,
    pub cell: CellId,
    pub requested_m3: f64,
}

#[derive(Debug, PartialEq)]
pub struct Allocation {
    pub plant: PlantId,
    pub cell: CellId,
    pub at: crate::Tick,
    pub requested_m3: f64,
    pub received_m3: f64,
}

/// Call with requests from one cell and timestamp sorted by stable plant ID.
pub(crate) fn allocate<P>(
    requests: &[Demand<P>],
    available: f64,
    mut record: impl FnMut(&Demand<P>, f64),
) -> Result<f64> {
    let total = requests.iter().map(|r| r.requested_m3).sum::<f64>();
    if !total.is_finite() || !available.is_finite() {
        return Err(Error::Invalid("uptake outside numeric range"));
    }
    let fraction = if total <= available {
        1.
    } else {
        available / total
    };
    let mut remaining = available;
    let mut withdrawn = 0.;
    for r in requests {
        let grant = (r.requested_m3 * fraction).min(remaining);
        remaining -= grant;
        withdrawn += grant;
        record(r, grant);
    }
    Ok(withdrawn.min(available))
}
