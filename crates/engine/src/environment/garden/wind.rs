//! Time spent in meteorological wind-from sectors under the declared plot forcing.
use super::{Garden, Tick};
use crate::{Error, Result};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct WindSector {
    pub from: &'static str,
    pub seconds_by_speed: [i64; 3],
    /// Coincident modeled rain depth, including partial forcing intervals.
    pub rain_m: f64,
}

#[derive(Debug, Serialize)]
pub struct WindRose {
    pub start: Tick,
    pub end: Tick,
    /// Non-calm bands have lower-inclusive boundaries at these speeds.
    pub speed_edges_m_s: [f64; 2],
    pub calm_seconds: i64,
    pub calm_rain_m: f64,
    /// Clockwise, with north centered on zero and 45 degrees per sector.
    pub sectors: [WindSector; 8],
}

impl Garden {
    /// Integrate the original piecewise-constant forcing over a half-open range.
    pub fn wind_rose(&self, start: Tick, end: Tick) -> Result<WindRose> {
        let rows = self.forcing_window(start, end)?;
        let mut rose = WindRose {
            start,
            end,
            speed_edges_m_s: [2., 5.],
            calm_seconds: 0,
            calm_rain_m: 0.,
            sectors: ["N", "NE", "E", "SE", "S", "SW", "W", "NW"].map(|from| WindSector {
                from,
                seconds_by_speed: [0; 3],
                rain_m: 0.,
            }),
        };
        for f in rows {
            let seconds = f.end.0.min(end.0) - f.start.0.max(start.0);
            let depth = f.depth_over(seconds);
            let (east, north) = (f.wind_east_m_s, f.wind_north_m_s);
            let rain = if east == 0. && north == 0. {
                rose.calm_seconds += seconds;
                &mut rose.calm_rain_m
            } else {
                // Negate the transport vector to obtain its meteorological origin.
                let degrees = (-east).atan2(-north).to_degrees();
                let index = ((degrees / 45. + 0.5).floor() as i32).rem_euclid(8) as usize;
                let sector = &mut rose.sectors[index];
                let speed = east.hypot(north);
                let band = rose.speed_edges_m_s.partition_point(|edge| *edge <= speed);
                sector.seconds_by_speed[band] += seconds;
                &mut sector.rain_m
            };
            *rain += depth;
            if !rain.is_finite() {
                return Err(Error::Invalid("wind rose rain depth overflow"));
            }
        }
        Ok(rose)
    }
}
