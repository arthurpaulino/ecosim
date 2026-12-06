//! Summaries of the inputs actually supplied over half-open UTC windows.
use super::{Forcing, Garden};
use crate::{Error, Result, Tick};
use serde::Serialize;

/// Integral of a supplied flux during its available seconds. Zero coverage
/// distinguishes missing input from a measured zero.
#[derive(Default, Debug, Serialize)]
pub struct FluxIntegral {
    pub available_seconds: i64,
    pub integral: f64,
}
impl FluxIntegral {
    fn add(&mut self, rate: Option<f64>, seconds: i64, unit_scale: f64) {
        if let Some(value) = rate {
            self.available_seconds += seconds;
            self.integral += value * (seconds as f64 * unit_scale);
        }
    }
}

#[derive(Default, Debug, Serialize)]
pub struct AvailableMean {
    pub available_seconds: i64,
    pub mean: Option<f64>,
}
impl AvailableMean {
    fn add(&mut self, value: Option<f64>, seconds: i64) {
        if let Some(value) = value {
            self.available_seconds += seconds;
            let weight = seconds as f64 / self.available_seconds as f64;
            self.mean = Some(self.mean.map_or(value, |old| old + (value - old) * weight));
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WeatherBin {
    pub start: Tick,
    pub end: Tick,
    pub rain_m: f64,
    pub mean_wind_speed_m_s: f64,
    pub dry_bulb_k: AvailableMean,
    pub relative_humidity: AvailableMean,
    pub air_vpd_pa: AvailableMean,
    pub shortwave_j_m2: FluxIntegral,
    /// Available total-horizontal seconds applied at all solar elevations.
    pub held_total_horizontal_seconds: i64,
    pub total_horizontal_photons_mol_m2: FluxIntegral,
}

impl Garden {
    pub(super) fn forcing_window(&self, start: Tick, end: Tick) -> Result<&[Forcing]> {
        if start >= end || start < self.start() || end > self.end_exclusive() {
            return Err(Error::Invalid(
                "weather summary needs a covered, increasing UTC window",
            ));
        }
        let first = self.forcing_index(start)?;
        let last = self.forcing_index(Tick(end.0 - 1))?;
        Ok(&self.config.forcing[first..=last])
    }

    /// Split a covered window into contiguous whole-second bins whose durations
    /// differ by at most one second. Every available sample carries its actual duration.
    pub fn weather_timeline(&self, start: Tick, end: Tick, bins: usize) -> Result<Vec<WeatherBin>> {
        let rows = self.forcing_window(start, end)?;
        let duration = end.0 - start.0;
        if !(1..=512).contains(&bins) || bins as i64 > duration {
            return Err(Error::Invalid(
                "weather timeline needs 1 to 512 nonempty bins",
            ));
        }
        let mut history = Vec::with_capacity(bins);
        let mut cursor = start;
        let mut index = 0;
        for i in 1..=bins as i64 {
            let count = bins as i64;
            let stop = Tick(start.0 + duration / count * i + (duration % count) * i / count);
            let mut bin = WeatherBin {
                start: cursor,
                end: stop,
                rain_m: 0.,
                mean_wind_speed_m_s: 0.,
                dry_bulb_k: Default::default(),
                relative_humidity: Default::default(),
                air_vpd_pa: Default::default(),
                shortwave_j_m2: Default::default(),
                held_total_horizontal_seconds: 0,
                total_horizontal_photons_mol_m2: Default::default(),
            };
            while cursor < stop {
                let f = &rows[index];
                let until = Tick(f.end.0.min(stop.0));
                let seconds = until.0 - cursor.0;
                bin.rain_m += f.depth_over(seconds);
                bin.mean_wind_speed_m_s += f.wind_east_m_s.hypot(f.wind_north_m_s)
                    * (seconds as f64 / (stop.0 - bin.start.0) as f64);
                if let Some(air) = f.air {
                    bin.dry_bulb_k.add(air.dry_bulb_k, seconds);
                    bin.relative_humidity.add(air.relative_humidity, seconds);
                    let pressure = f.interval().vapour_pressure()?;
                    bin.air_vpd_pa.add(pressure.map(|p| p.deficit_pa), seconds);
                }
                bin.shortwave_j_m2.add(f.global_shortwave_w_m2, seconds, 1.);
                if f.total_horizontal_ppfd.is_some()
                    && f.ppfd_timing == super::PpfdTiming::HeldHorizontal
                {
                    bin.held_total_horizontal_seconds += seconds;
                }
                bin.total_horizontal_photons_mol_m2
                    .add(f.total_horizontal_ppfd, seconds, 1e-6);
                cursor = until;
                if cursor == f.end {
                    index += 1;
                }
            }
            if ![
                bin.rain_m,
                bin.mean_wind_speed_m_s,
                bin.shortwave_j_m2.integral,
                bin.total_horizontal_photons_mol_m2.integral,
            ]
            .into_iter()
            .all(f64::is_finite)
            {
                return Err(Error::Invalid("weather timeline value overflow"));
            }
            history.push(bin);
        }
        Ok(history)
    }
}

impl Forcing {
    pub(super) fn depth_over(&self, seconds: i64) -> f64 {
        self.rain_m.0 * (seconds as f64 / (self.end.0 - self.start.0) as f64)
    }
}
