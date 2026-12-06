//! Duration of available weather inputs across the validated forcing horizon.
use super::{Forcing, Garden};
use crate::Tick;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Default, Debug, Serialize)]
pub struct ChannelCoverage {
    pub available_seconds: i64,
    pub missing_seconds: i64,
    pub missing_spans: usize,
    /// Earliest longest contiguous gap, in half-open UTC seconds.
    pub longest_gap_utc: Option<[Tick; 2]>,
}

fn summarize(intervals: &[Forcing], present: impl Fn(&Forcing) -> bool) -> ChannelCoverage {
    let mut coverage = ChannelCoverage::default();
    let mut gap_start = None;
    for f in intervals {
        let seconds = f.end.0 - f.start.0;
        if present(f) {
            coverage.available_seconds += seconds;
            gap_start = None;
        } else {
            coverage.missing_seconds += seconds;
            let start = *gap_start.get_or_insert_with(|| {
                coverage.missing_spans += 1;
                f.start
            });
            if coverage
                .longest_gap_utc
                .is_none_or(|[a, b]| f.end.0 - start.0 > b.0 - a.0)
            {
                coverage.longest_gap_utc = Some([start, f.end]);
            }
        }
    }
    coverage
}

impl Garden {
    pub fn weather_coverage(&self) -> BTreeMap<&'static str, ChannelCoverage> {
        let rows = &self.config.forcing;
        BTreeMap::from([
            (
                "air.dry_bulb_k",
                summarize(rows, |f| f.air.and_then(|a| a.dry_bulb_k).is_some()),
            ),
            (
                "air.relative_humidity",
                summarize(rows, |f| f.air.and_then(|a| a.relative_humidity).is_some()),
            ),
            (
                "air_vpd_pa",
                summarize(rows, |f| f.air.and_then(|a| a.paired()).is_some()),
            ),
            (
                "global_shortwave_w_m2",
                summarize(rows, |f| f.global_shortwave_w_m2.is_some()),
            ),
        ])
    }
}
