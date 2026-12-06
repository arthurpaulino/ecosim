//! Read-only garden queries at UTC seconds. Synthetic forcing is piecewise constant.
use crate::{
    Error, Grid, Metres, Result, Tick,
    solar::{Site, Sun},
};
use serde::{Deserialize, Serialize};

mod coverage;
mod sky_view;
pub(crate) use sky_view::ShootLight;
pub use sky_view::SkyView;
mod history;
pub use history::{AvailableMean, FluxIntegral, WeatherBin};
mod wind;
pub use wind::{WindRose, WindSector};
pub mod geometry;
pub use coverage::ChannelCoverage;
pub const HELD_HORIZONTAL_MODEL: &str = "held-horizontal-ppfd";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PpfdTiming {
    #[default]
    GeometricDaylight,
    HeldHorizontal,
}

impl PpfdTiming {
    pub fn label(self) -> &'static str {
        match self {
            Self::GeometricDaylight => "geometric_daylight",
            Self::HeldHorizontal => "held_horizontal",
        }
    }
}

pub const MODEL: &str = "synthetic-garden-environment";

/// Policy governing weather forcing beyond the closing timestamp of the declared forcing table.
///
/// - `Finite` (default): stops strictly at `end_exclusive()`, preserving observed-record integrity
///   for field validation and empirical benchmarks.
/// - `RepeatAnnualCycle`: wraps the declared reference cycle deterministically for any future
///   timestamp `t >= start`, while computing true solar astronomy for the target UTC timestamp.
///   Intervals past `observed_end()` are explicitly flagged via `Garden::is_cycled_at(t)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForcingExtension {
    #[default]
    Finite,
    RepeatAnnualCycle,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wall {
    west_m: Metres,
    east_m: Metres,
    north_m: Metres,
    pub height_m: Metres,
}
impl Wall {
    pub fn endpoints(&self) -> [[Metres; 2]; 2] {
        [[self.west_m, self.north_m], [self.east_m, self.north_m]]
    }
    fn shades(&self, [east, north, height]: [f64; 3], dir: [f64; 3]) -> bool {
        if north == self.north_m.0 {
            return height <= self.height_m.0 && (self.west_m.0..=self.east_m.0).contains(&east);
        }
        if dir[1] == 0. {
            return false;
        }
        let distance = (self.north_m.0 - north) / dir[1];
        distance > 0.
            && height + distance * dir[2] <= self.height_m.0
            && (self.west_m.0..=self.east_m.0).contains(&(east + distance * dir[0]))
    }
    fn blocks_segment(&self, [east, north, height]: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        if dir[1] == 0. {
            if north != self.north_m.0 {
                return false;
            }
            let b = geometry::Building {
                min_enu_m: [self.west_m.0, self.north_m.0, 0.],
                max_enu_m: [self.east_m.0, self.north_m.0, self.height_m.0],
            };
            return b.blocks_segment([east, north, height], dir, max_t);
        }
        let distance = (self.north_m.0 - north) / dir[1];
        if distance <= 1e-9 || distance >= max_t - 1e-9 {
            return false;
        }
        let z = height + distance * dir[2];
        (0. ..=self.height_m.0).contains(&z)
            && (self.west_m.0..=self.east_m.0).contains(&(east + distance * dir[0]))
    }
}

fn solid_obstruction(
    wall: Option<&Wall>,
    geometry: Option<&geometry::Geometry>,
    index: Option<&geometry::BuildingIndex>,
    origin: [f64; 3],
    dir: [f64; 3],
) -> bool {
    wall.is_some_and(|w| w.shades(origin, dir))
        || geometry.is_some_and(|g| g.shades(origin, dir, index))
}

fn solid_segment_obstruction(
    wall: Option<&Wall>,
    geometry: Option<&geometry::Geometry>,
    index: Option<&geometry::BuildingIndex>,
    origin: [f64; 3],
    dir: [f64; 3],
    max_t: f64,
) -> bool {
    wall.is_some_and(|w| w.blocks_segment(origin, dir, max_t))
        || geometry.is_some_and(|g| g.blocks_segment(origin, dir, max_t, index))
}

// An omitted channel selects the other sensor geometry. An explicit null is missing data.
fn supplied_ppfd<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<f64>, D::Error> {
    f64::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Forcing {
    #[serde(default)]
    ppfd_timing: PpfdTiming,
    station_hour: Option<StationHour>,
    air: Option<crate::weather::AirObservation>,
    global_shortwave_w_m2: Option<f64>,
    #[serde(default)]
    uptake: Vec<crate::uptake::Demand>,
    start: Tick,
    end: Tick,
    #[serde(default, deserialize_with = "supplied_ppfd")]
    direct_normal_ppfd: Option<f64>,
    #[serde(default, deserialize_with = "supplied_ppfd")]
    total_horizontal_ppfd: Option<f64>,
    #[serde(default, deserialize_with = "supplied_ppfd")]
    diffuse_horizontal_ppfd: Option<f64>,
    rain_m: Metres,
    wind_east_m_s: f64,
    wind_north_m_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    geometry: Option<geometry::Geometry>,
    forcing_source: Option<crate::weather::ForcingSource>,
    #[serde(default)]
    forcing_extension: ForcingExtension,
    schema: u32,
    model: String,
    site: Site,
    grid: Grid,
    wall: Option<Wall>,
    capacity_m: Vec<Metres>,
    initial_water_m: Vec<Metres>,
    forcing: Vec<Forcing>,
}

pub struct Garden {
    building_index: Option<geometry::BuildingIndex>,
    geometry: Option<geometry::Geometry>,
    config: std::sync::Arc<Config>,
}
/// Inputs for one declared forcing interval. Rain is a depth over the full interval.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct WeatherInterval {
    pub ppfd_timing: PpfdTiming,
    pub start: Tick,
    pub end: Tick,
    pub rain_m: Metres,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub station_hour: Option<StationHour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct_normal_ppfd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_horizontal_ppfd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diffuse_horizontal_ppfd: Option<f64>,
    pub wind_east_m_s: f64,
    pub wind_north_m_s: f64,
    pub air: Option<crate::weather::AirObservation>,
    pub global_shortwave_w_m2: Option<f64>,
}

/// Native hour-ending observation retained when a station hour is divided into forcing intervals.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StationHour {
    pub end: Tick,
    pub rain_m: Metres,
}

impl Forcing {
    fn check_shadow_channels(&self) -> Result<()> {
        if let Some(total) = self.total_horizontal_ppfd {
            if self.ppfd_timing == PpfdTiming::HeldHorizontal
                && total > self.diffuse_horizontal_ppfd.unwrap_or(0.)
            {
                return Err(Error::Invalid(
                    "held horizontal total with solid shade needs all-diffuse light or separate direct-normal and diffuse channels",
                ));
            }
            if total > 0. && self.diffuse_horizontal_ppfd.is_none() {
                return Err(Error::Invalid(
                    "positive total PPFD requires diffuse PPFD when solids can cast shade",
                ));
            }
        }
        Ok(())
    }
    fn interval(&self) -> WeatherInterval {
        WeatherInterval {
            ppfd_timing: self.ppfd_timing,
            start: self.start,
            end: self.end,
            rain_m: self.rain_m,
            station_hour: self.station_hour,
            direct_normal_ppfd: self.direct_normal_ppfd,
            total_horizontal_ppfd: self.total_horizontal_ppfd,
            diffuse_horizontal_ppfd: self.diffuse_horizontal_ppfd,
            wind_east_m_s: self.wind_east_m_s,
            wind_north_m_s: self.wind_north_m_s,
            air: self.air,
            global_shortwave_w_m2: self.global_shortwave_w_m2,
        }
    }
}

impl WeatherInterval {
    pub fn vapour_pressure(&self) -> Result<Option<crate::weather::VapourPressure>> {
        self.air
            .and_then(crate::weather::AirObservation::paired)
            .map(crate::weather::Air::pressures)
            .transpose()
    }
}

/// Instantaneous weather and ground illumination on the landscape grid.
#[derive(Debug)]
pub struct LightWeatherFrame {
    pub interval: WeatherInterval,
    pub vapour_pressure: Option<crate::weather::VapourPressure>,
    pub sun: Sun,
    pub rain_rate_m_s: f64,
    pub horizontal_ppfd: Vec<f64>,
    pub shadowed: Vec<bool>,
}
#[derive(Debug)]
pub struct GardenFrame {
    pub air: Option<crate::weather::AirObservation>,
    pub vapour_pressure: Option<crate::weather::VapourPressure>,
    pub global_shortwave_w_m2: Option<f64>,
    pub sun: Sun,
    pub wind_toward_m_s: [f64; 2],
    /// Southwest-first horizontal photon flux in micromoles per square metre per second.
    pub horizontal_ppfd: Vec<f64>,
    pub shadowed: Vec<bool>,
    pub water_depth_m: Vec<Metres>,
    pub rain_m3: f64,
    pub rain_rate_m_s: f64,
    pub drainage_m3: f64,
    pub uptake: Vec<crate::uptake::Allocation>,
    pub uptake_m3: f64,
    /// Final soil storage minus initial storage minus rain plus drainage and uptake.
    pub water_residual_m3: f64,
}

pub(crate) struct Conditions<'a> {
    weather: &'a Forcing,
    cycle_shift_s: i64,
    wall: Option<&'a Wall>,
    geometry: Option<&'a geometry::Geometry>,
    building_index: Option<&'a geometry::BuildingIndex>,
    sun: Sun,
}
impl Conditions<'_> {
    pub(crate) fn weather_interval(&self) -> WeatherInterval {
        let mut interval = self.weather.interval();
        if self.cycle_shift_s != 0 {
            interval.start = Tick(interval.start.0 + self.cycle_shift_s);
            interval.end = Tick(interval.end.0 + self.cycle_shift_s);
            interval.station_hour = None;
        }
        interval
    }
    pub(crate) fn sun_direction(&self) -> Sun {
        self.sun
    }
    pub(crate) fn diffuse_horizontal_ppfd(&self) -> Option<f64> {
        if self.open_ppfd() == 0. {
            Some(0.)
        } else {
            self.weather.diffuse_horizontal_ppfd
        }
    }
    pub(crate) fn direct_horizontal_ppfd(&self) -> Option<f64> {
        if self.sun.up <= 0. || self.open_ppfd() == 0. {
            return Some(0.);
        }
        let f = self.weather;
        if let Some(beam) = f.direct_normal_ppfd {
            return Some(beam * self.sun.up);
        }
        let beam = f.total_horizontal_ppfd? - f.diffuse_horizontal_ppfd?;
        // A held interval mean need not describe the beam at the sun's sampled position.
        (f.ppfd_timing == PpfdTiming::GeometricDaylight || beam == 0.).then_some(beam)
    }
    pub(crate) fn sun_above_horizon(&self) -> bool {
        self.sun.up > 0.
    }
    pub(crate) fn covers(&self, start: Tick, end: Tick) -> bool {
        self.weather.start <= start && end <= self.weather.end
    }
    pub fn rain_rate(&self) -> f64 {
        self.weather.rain_m.0 / (self.weather.end.0 - self.weather.start.0) as f64
    }
    pub fn open_ppfd(&self) -> f64 {
        let f = self.weather;
        if self.sun.up <= 0. && f.ppfd_timing == PpfdTiming::GeometricDaylight {
            0.
        } else if let Some(total) = f.total_horizontal_ppfd {
            total
        } else {
            f.diffuse_horizontal_ppfd.expect("validated diffuse PPFD")
                + f.direct_normal_ppfd.expect("validated direct PPFD") * self.sun.up.max(0.)
        }
    }
    pub fn light(&self, east: f64, north: f64, height: f64) -> (bool, f64) {
        self.light_at_elevation(east, north, self.ground_elevation(east, north) + height)
    }
    pub(crate) fn ground_elevation(&self, east: f64, north: f64) -> f64 {
        self.geometry.map_or(0., |g| g.elevation(east, north))
    }
    pub(crate) fn has_solid_geometry(&self) -> bool {
        self.wall.is_some()
            || self
                .geometry
                .is_some_and(geometry::Geometry::can_cast_shadow)
    }
    pub(crate) fn is_solid_shadow(&self, east: f64, north: f64, up: f64) -> bool {
        let sun = self.sun;
        sun.up > 0.
            && solid_obstruction(
                self.wall,
                self.geometry,
                self.building_index,
                [east, north, up],
                [sun.east, sun.north, sun.up],
            )
    }
    pub(crate) fn light_at_elevation(&self, east: f64, north: f64, up: f64) -> (bool, f64) {
        let f = self.weather;
        let shadow = self.is_solid_shadow(east, north, up);
        (
            shadow,
            if shadow {
                // With possible solid shadows, an absent diffuse channel requires zero total.
                f.diffuse_horizontal_ppfd.unwrap_or(0.)
            } else {
                self.open_ppfd()
            },
        )
    }
    fn ground_frame(
        &self,
        grid: &Grid,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<LightWeatherFrame> {
        let cells = grid.cells()?;
        let mut light = Vec::with_capacity(cells);
        let mut shadowed = Vec::with_capacity(cells);
        for index in 0..cells as u32 {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let east = (f64::from(index % grid.columns) + 0.5) * grid.width_m.0;
            let north = (f64::from(index / grid.columns) + 0.5) * grid.width_m.0;
            let (shade, ppfd) = self.light(east, north, 0.);
            if !ppfd.is_finite() {
                return Err(Error::Invalid("PPFD overflow"));
            }
            light.push(ppfd);
            shadowed.push(shade);
        }
        let interval = self.weather.interval();
        Ok(LightWeatherFrame {
            interval,
            vapour_pressure: interval.vapour_pressure()?,
            sun: self.sun,
            rain_rate_m_s: self.rain_rate(),
            horizontal_ppfd: light,
            shadowed,
        })
    }
}
/// Includes a leap year of explicit hourly forcing and its plot configuration.
/// Large enough for ten years of hourly weather, the Courtyard flagship horizon.
pub const MAX_SCENARIO_BYTES: usize = 32 * 1024 * 1024;

impl Garden {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_SCENARIO_BYTES {
            return Err(Error::Invalid("garden scenario exceeds 32 MiB"));
        }
        Self::from_config(serde_json::from_slice(bytes)?)
    }

    pub(crate) fn from_config(mut c: Config) -> Result<Self> {
        if c.schema != 1 || c.model != MODEL {
            return Err(Error::Unsupported);
        }
        let n = c.grid.cells()?;
        if let Some(g) = &mut c.geometry {
            g.validate(&c.grid)?;
        }
        if let Some(source) = &c.forcing_source {
            source.validate()?;
        }
        if c.initial_water_m.len() != n || c.capacity_m.len() != n || c.forcing.is_empty() {
            return Err(Error::Invalid("garden field size or missing weather"));
        }
        if let Some(wall) = &c.wall
            && (![wall.west_m, wall.east_m, wall.north_m, wall.height_m]
                .iter()
                .all(|v| v.0.is_finite())
                || wall.west_m >= wall.east_m
                || wall.height_m.0 <= 0.)
        {
            return Err(Error::Invalid("wall geometry"));
        }
        for (depth, capacity) in c.initial_water_m.iter().zip(&c.capacity_m) {
            if !capacity.0.is_finite() || capacity.0 <= 0. || !(0.0..=capacity.0).contains(&depth.0)
            {
                return Err(Error::Invalid("soil storage depth"));
            }
        }
        let can_cast_shadow = c.wall.is_some()
            || c.geometry
                .as_ref()
                .is_some_and(geometry::Geometry::can_cast_shadow);
        let mut expected = c.forcing[0].start;
        for f in &mut c.forcing {
            let mut plants = std::collections::BTreeSet::new();
            for d in &f.uptake {
                if d.cell.0 as usize >= n
                    || !plants.insert(d.plant)
                    || !d.requested_m3.is_finite()
                    || d.requested_m3 <= 0.
                {
                    return Err(Error::Invalid(
                        "invalid or duplicate plant demand at boundary",
                    ));
                }
            }
            f.uptake.sort_by_key(|d| (d.cell.0, d.plant));
            if f.start != expected || f.start >= f.end {
                return Err(Error::Invalid("weather gap, overlap or reversed interval"));
            }
            c.site.sun(f.start)?;
            c.site.sun(f.end)?;
            if let Some(hour) = f.station_hour {
                let source = c
                    .forcing_source
                    .as_ref()
                    .filter(|source| source.station_import.is_some())
                    .ok_or(Error::Invalid(
                        "station hour requires station import provenance",
                    ))?;
                if hour.end.0 != f.start.0.div_euclid(3600) * 3600 + 3600
                    || f.end > hour.end
                    || !hour.rain_m.0.is_finite()
                    || hour.rain_m.0 < 0.
                {
                    return Err(Error::Invalid(
                        "invalid station-hour support or observed rain",
                    ));
                }
                if source.measured_variables.iter().any(|k| k == "rain_m") {
                    let expected = hour.rain_m.0 * ((f.end.0 - f.start.0) as f64 / 3600.);
                    if (expected - f.rain_m.0).abs() > 4. * f64::EPSILON * expected {
                        return Err(Error::Invalid(
                            "allocated interval rain disagrees with station hour",
                        ));
                    }
                }
            }
            let diffuse = f.diffuse_horizontal_ppfd;
            match (f.direct_normal_ppfd, f.total_horizontal_ppfd) {
                (Some(beam), None) if diffuse.is_some() && beam.is_finite() && beam >= 0. => {}
                (None, Some(total)) if total.is_finite() && total >= diffuse.unwrap_or(0.) => {
                    if can_cast_shadow {
                        f.check_shadow_channels()?;
                    }
                }
                _ => {
                    return Err(Error::Invalid(
                        "supply either nonnegative direct normal PPFD or total horizontal PPFD at least as large as diffuse PPFD",
                    ));
                }
            }
            if [diffuse.unwrap_or(0.), f.rain_m.0]
                .iter()
                .any(|x| !x.is_finite() || *x < 0.)
                || !f.wind_east_m_s.is_finite()
                || !f.wind_north_m_s.is_finite()
            {
                return Err(Error::Invalid("weather value"));
            }
            if let Some(air) = f.air {
                air.validate()?;
            }
            if f.global_shortwave_w_m2
                .is_some_and(|v| !v.is_finite() || v < 0.)
            {
                return Err(Error::Invalid("global shortwave irradiance"));
            }
            expected = f.end;
        }
        if c.forcing_extension == ForcingExtension::RepeatAnnualCycle
            && c.forcing.iter().any(|f| !f.uptake.is_empty())
        {
            return Err(Error::Invalid(
                "repeating annual cycle does not support prescribed per-interval uptake",
            ));
        }
        let building_index = c
            .geometry
            .as_ref()
            .and_then(|g| geometry::BuildingIndex::new(&g.buildings));
        Ok(Self {
            geometry: c.geometry.take(),
            config: std::sync::Arc::new(c),
            building_index,
        })
    }
    pub(crate) fn has_sloped_terrain(&self) -> bool {
        self.geometry
            .as_ref()
            .is_some_and(geometry::Geometry::has_sloped_terrain)
    }
    pub(crate) fn solid_blocks_segment(&self, origin: [f64; 3], dir: [f64; 3], max_t: f64) -> bool {
        solid_segment_obstruction(
            self.wall(),
            self.geometry(),
            self.building_index.as_ref(),
            origin,
            dir,
            max_t,
        )
    }
    pub(crate) fn check_directional_forcing(&self) -> Result<()> {
        for f in &self.config.forcing {
            f.check_shadow_channels()?;
        }
        Ok(())
    }

    /// Use projected surface fields for standalone environment queries on the landscape.
    /// Coupled water dynamics continue to use the native soil stores.
    pub(crate) fn set_surface_grid(
        &mut self,
        grid: Grid,
        water: &[f64],
        capacity: &[f64],
    ) -> Result<()> {
        let area = grid.width_m.0.powi(2);
        if !area.is_finite()
            || area <= 0.
            || water
                .iter()
                .zip(capacity)
                .any(|(v, c)| !(c / area).is_finite() || c / area <= 0. || !(0. ..=*c).contains(v))
        {
            return Err(Error::Invalid("projected surface field"));
        }
        let config = std::sync::Arc::get_mut(&mut self.config)
            .ok_or(Error::Invalid("shared site already in use"))?;
        config.initial_water_m = water.iter().map(|v| Metres(v / area)).collect();
        config.capacity_m = capacity.iter().map(|c| Metres(c / area)).collect();
        config.grid = grid;
        Ok(())
    }
    pub(crate) fn initial_soil(&self) -> (&[Metres], &[Metres]) {
        (&self.config.initial_water_m, &self.config.capacity_m)
    }
    pub(crate) fn compatible_steps(&self, step: i64, substep_weather: bool) -> bool {
        (self.end_exclusive().0 - self.start().0) % step == 0
            && self.config.forcing.iter().all(|f| {
                f.uptake.is_empty() && (substep_weather || (f.end.0 - self.start().0) % step == 0)
            })
    }

    pub(crate) fn extra_light_samples(&self, step: i64, sample: i64) -> u64 {
        let origin = self.start().0;
        let mut count = 0;
        for record in &self.config.forcing {
            let mut at = record.start.0;
            while at < record.end.0 {
                let remaining = step - (at - origin) % step;
                let span = remaining.min(record.end.0 - at);
                count += (1 + (span - 1) / sample) as u64;
                at += span;
            }
        }
        count - ((self.end_exclusive().0 - origin) / step) as u64
    }

    pub fn forcing_extension(&self) -> ForcingExtension {
        self.config.forcing_extension
    }

    pub fn is_unbounded(&self) -> bool {
        self.config.forcing_extension == ForcingExtension::RepeatAnnualCycle
    }

    /// End of the explicitly supplied forcing table (before any cyclic continuation).
    pub fn observed_end(&self) -> Tick {
        self.end_exclusive()
    }

    /// Returns true when `at` falls past the supplied forcing table and uses cyclic climatology.
    pub fn is_cycled_at(&self, at: Tick) -> bool {
        self.is_unbounded() && at >= self.end_exclusive()
    }

    /// Whether `at` is a valid closed boundary (`start <= at <= end_exclusive`, or any `at >= start`
    /// when `is_unbounded()`).
    pub fn covers(&self, at: Tick) -> bool {
        at >= self.start() && (self.is_unbounded() || at <= self.end_exclusive())
    }

    /// Whether `[at, at + dt)` begins within covered forcing (`start <= at < end_exclusive`, or any
    /// `at >= start` when `is_unbounded()`).
    pub fn covers_open(&self, at: Tick) -> bool {
        at >= self.start() && (self.is_unbounded() || at < self.end_exclusive())
    }

    fn cycle_duration(&self) -> i64 {
        self.end_exclusive().0 - self.start().0
    }

    fn map_to_cycle(&self, at: Tick) -> Result<(Tick, i64)> {
        if at < self.start() {
            return Err(Error::Invalid("time outside weather coverage"));
        }
        if !self.is_unbounded() {
            if at > self.end_exclusive() {
                return Err(Error::Invalid("time outside weather coverage"));
            }
            return Ok((at, 0));
        }
        let elapsed = at.0 - self.start().0;
        let cycle = self.cycle_duration();
        let cycles = elapsed.div_euclid(cycle);
        let offset = elapsed.rem_euclid(cycle);
        let shift = cycles
            .checked_mul(cycle)
            .ok_or(Error::Invalid("UTC timestamp overflow"))?;
        Ok((Tick(self.start().0 + offset), shift))
    }

    // A sample belongs to exactly one source interval, even when it starts
    // midway through a biological step or the weather changes off schedule.
    pub(crate) fn sample_duration(&self, at: Tick, limit: i64) -> Result<i64> {
        let (mapped, _) = self.map_to_cycle(at)?;
        let i = self.forcing_index_in_cycle(mapped)?;
        Ok(limit.min(self.config.forcing[i].end.0 - mapped.0))
    }

    pub(crate) fn interval_rain(&self, start: Tick, end: Tick) -> Result<f64> {
        if end < start || !self.covers(start) || !self.covers(end) {
            return Err(Error::Invalid(
                "interval rainfall outside coverage or overflow",
            ));
        }
        if end == start {
            return Ok(0.);
        }
        let mut depth = 0.;
        if !self.is_unbounded() {
            let mut at = start;
            let first = self.forcing_index_in_cycle(start)?;
            for f in &self.config.forcing[first..] {
                let until = Tick(f.end.0.min(end.0));
                depth += f.rain_m.0 * ((until.0 - at.0) as f64 / (f.end.0 - f.start.0) as f64);
                at = until;
                if at == end {
                    break;
                }
            }
            if at != end || !depth.is_finite() {
                return Err(Error::Invalid(
                    "interval rainfall outside coverage or overflow",
                ));
            }
            return Ok(depth);
        }
        let cycle = self.cycle_duration();
        let total_span = end.0 - start.0;
        let full_cycles = total_span / cycle;
        if full_cycles > 0 {
            let cycle_rain: f64 = self.config.forcing.iter().map(|f| f.rain_m.0).sum();
            depth += cycle_rain * full_cycles as f64;
        }
        let mut remaining = total_span % cycle;
        let (mut cursor, _) = self.map_to_cycle(start)?;
        let mut idx = self.forcing_index_in_cycle(cursor)?;
        while remaining > 0 {
            let f = &self.config.forcing[idx];
            let avail = f.end.0 - cursor.0;
            let take = remaining.min(avail);
            depth += f.rain_m.0 * (take as f64 / (f.end.0 - f.start.0) as f64);
            remaining -= take;
            if remaining > 0 {
                idx += 1;
                if idx == self.config.forcing.len() {
                    idx = 0;
                    cursor = self.start();
                } else {
                    cursor = self.config.forcing[idx].start;
                }
            }
        }
        if !depth.is_finite() {
            return Err(Error::Invalid(
                "interval rainfall outside coverage or overflow",
            ));
        }
        Ok(depth)
    }
    pub(crate) fn conditions(&self, at: Tick) -> Result<Conditions<'_>> {
        if !self.covers_open(at) {
            return Err(Error::Invalid("outside forcing"));
        }
        Ok(self.boundary_conditions(at)?.1)
    }

    fn forcing_index_in_cycle(&self, mapped: Tick) -> Result<usize> {
        let forcing = &self.config.forcing;
        let i = if mapped == self.end_exclusive() {
            forcing.len() - 1
        } else {
            forcing.partition_point(|f| f.end <= mapped)
        };
        forcing
            .get(i)
            .filter(|f| mapped >= f.start)
            .map(|_| i)
            .ok_or(Error::Invalid("time outside weather coverage"))
    }

    fn forcing_index(&self, at: Tick) -> Result<usize> {
        let (mapped, _) = self.map_to_cycle(at)?;
        self.forcing_index_in_cycle(mapped)
    }

    /// Read an interval at any covered second. The endpoint uses the closing interval.
    pub fn weather_at_boundary(&self, at: Tick) -> Result<WeatherInterval> {
        let (mapped, shift) = self.map_to_cycle(at)?;
        let mut interval = self.config.forcing[self.forcing_index_in_cycle(mapped)?].interval();
        if shift != 0 {
            interval.start = Tick(interval.start.0 + shift);
            interval.end = Tick(interval.end.0 + shift);
            interval.station_hour = None;
        }
        Ok(interval)
    }

    fn boundary_conditions(&self, at: Tick) -> Result<(usize, Conditions<'_>)> {
        let (mapped, shift) = self.map_to_cycle(at)?;
        let i = self.forcing_index_in_cycle(mapped)?;
        let weather = &self.config.forcing[i];
        Ok((
            i,
            Conditions {
                weather,
                cycle_shift_s: shift,
                wall: self.wall(),
                geometry: self.geometry(),
                building_index: self.building_index.as_ref(),
                sun: self.config.site.sun(at)?,
            },
        ))
    }
    pub(crate) fn uses_held_horizontal(&self) -> bool {
        self.config
            .forcing
            .iter()
            .any(|f| f.ppfd_timing == PpfdTiming::HeldHorizontal)
    }

    pub fn forcing_source(&self) -> Option<&crate::weather::ForcingSource> {
        self.config.forcing_source.as_ref()
    }
    pub(crate) fn has_air_throughout(&self) -> bool {
        self.config.forcing.iter().all(|f| {
            f.air
                .and_then(crate::weather::AirObservation::paired)
                .is_some()
        })
    }
    pub(crate) fn has_air(&self) -> bool {
        self.config.forcing.iter().any(|f| {
            f.air
                .and_then(crate::weather::AirObservation::paired)
                .is_some()
        })
    }
    pub fn site(&self) -> Site {
        self.config.site
    }
    pub fn model(&self) -> &str {
        &self.config.model
    }
    pub fn grid(&self) -> &Grid {
        &self.config.grid
    }
    pub fn geometry(&self) -> Option<&geometry::Geometry> {
        self.geometry.as_ref()
    }
    pub(crate) fn with_construction(
        &self,
        at: Tick,
        additions: &[&geometry::Prism],
    ) -> Result<Self> {
        let first = if self.is_unbounded() {
            0
        } else {
            self.forcing_index(at)?
        };
        for f in &self.config.forcing[first..] {
            f.check_shadow_channels()?;
        }
        let mut geometry = self.geometry.clone().unwrap_or_else(|| geometry::Geometry {
            model: geometry::MODEL.into(),
            provenance: "Dated construction plan".into(),
            terrain: None,
            buildings: Vec::new(),
        });
        for &building in additions {
            let mut prism = building.clone();
            prism.prepare()?;
            geometry
                .buildings
                .push(geometry::BuildingVolume::Prism(prism));
        }
        Ok(Self {
            building_index: geometry::BuildingIndex::new(&geometry.buildings),
            geometry: Some(geometry),
            config: self.config.clone(),
        })
    }
    pub fn wall(&self) -> Option<&Wall> {
        self.config.wall.as_ref()
    }
    /// Convenience accessors for clients that always draw one wall segment.
    /// An open site has zero height and a zero-length segment at the local origin.
    pub fn wall_height(&self) -> Metres {
        self.wall().map_or(Metres(0.), |w| w.height_m)
    }
    pub fn wall_endpoints(&self) -> [[Metres; 2]; 2] {
        self.wall().map_or([[Metres(0.); 2]; 2], Wall::endpoints)
    }
    pub fn end_exclusive(&self) -> Tick {
        self.config
            .forcing
            .last()
            .expect("validated nonempty forcing")
            .end
    }
    pub fn start(&self) -> Tick {
        self.config.forcing[0].start
    }
    pub fn frame(&self, at: Tick) -> Result<GardenFrame> {
        if !self.covers_open(at) {
            return Err(Error::Invalid("time outside weather coverage"));
        }
        self.boundary_frame(at)
    }
    /// Sample current weather and light without integrating the standalone soil model.
    /// The closing boundary uses the last forcing interval and the sun at the requested UTC.
    pub fn light_weather_at_boundary(&self, at: Tick) -> Result<LightWeatherFrame> {
        self.light_weather_at_boundary_interruptible(at, || false)
    }

    /// A cancelled request discards incomplete ground illumination.
    pub fn light_weather_at_boundary_interruptible(
        &self,
        at: Tick,
        cancelled: impl FnMut() -> bool,
    ) -> Result<LightWeatherFrame> {
        self.boundary_conditions(at)?
            .1
            .ground_frame(self.grid(), cancelled)
    }

    /// At the final boundary observe the last interval's forcing and the exact UTC sun.
    pub fn boundary_frame(&self, at: Tick) -> Result<GardenFrame> {
        let c = &self.config;
        let (i, conditions) = self.boundary_conditions(at)?;
        let mut water = c.initial_water_m.clone();
        let mut drainage = 0.;
        let mut rain = 0.;
        let area = c.grid.width_m.0.powi(2);
        if !area.is_finite() || area == 0. {
            return Err(Error::Invalid("cell area outside numeric range"));
        }
        let mut uptake = Vec::new();
        // Apply accumulated rain lazily to cells touched by a demand. Untouched
        // cells need one fill at query time, regardless of the weather history.
        let mut rain_at_last_fill = vec![0.; water.len()];
        let mut fill = |cell: usize, total_rain: f64, water: &mut [Metres]| {
            let added = total_rain - rain_at_last_fill[cell];
            let retained = added.min(c.capacity_m[cell].0 - water[cell].0);
            drainage += added - retained;
            water[cell].0 += retained;
            rain_at_last_fill[cell] = total_rain;
        };
        for f in &c.forcing[..=i] {
            for group in f.uptake.chunk_by(|a, b| a.cell == b.cell) {
                let cell = group[0].cell.0 as usize;
                fill(cell, rain, &mut water);
                let available = water[cell].0 * area;
                let withdrawn = crate::uptake::allocate(group, available, |r, received_m3| {
                    uptake.push(crate::uptake::Allocation {
                        plant: r.plant,
                        cell: r.cell,
                        at: f.start,
                        requested_m3: r.requested_m3,
                        received_m3,
                    });
                })?;
                water[cell].0 = (available - withdrawn) / area;
            }
            let elapsed = at.0.min(f.end.0) - f.start.0;
            let depth = f.rain_m.0 * (elapsed as f64 / (f.end.0 - f.start.0) as f64);
            rain += depth;
        }
        for cell in 0..water.len() {
            fill(cell, rain, &mut water);
        }
        let uptake_m3 = uptake.iter().map(|r| r.received_m3).sum::<f64>();
        let rain_m3 = rain * (water.len() as f64) * area;
        let drainage_m3 = drainage * area;
        let delta = water
            .iter()
            .zip(&c.initial_water_m)
            .map(|(end, start)| end.0 - start.0)
            .sum::<f64>()
            * area;
        let water_residual_m3 = delta - rain_m3 + drainage_m3 + uptake_m3;
        if !water_residual_m3.is_finite() || area == 0. {
            return Err(Error::Invalid("water budget outside numeric range"));
        }
        let fields = conditions.ground_frame(&c.grid, || false)?;
        Ok(GardenFrame {
            air: fields.interval.air,
            vapour_pressure: fields.vapour_pressure,
            global_shortwave_w_m2: fields.interval.global_shortwave_w_m2,
            sun: fields.sun,
            wind_toward_m_s: [
                fields.interval.wind_east_m_s,
                fields.interval.wind_north_m_s,
            ],
            horizontal_ppfd: fields.horizontal_ppfd,
            shadowed: fields.shadowed,
            water_depth_m: water,
            rain_m3,
            rain_rate_m_s: fields.rain_rate_m_s,
            drainage_m3,
            uptake,
            uptake_m3,
            water_residual_m3,
        })
    }
}
