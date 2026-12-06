//! Empirical rain-free surface soil-moisture recession (`surface-drydown`).
//!
//! Sources: McColl et al. (2017) §2.3 exponential drydown toward a lower asymptote; FAO-56 Eq. 85.
//! Limits: fitted bulk recession lumps evaporation and drainage; partitioning against explicit
//! plant uptake is a single-layer accounting closure that requires independent flux checks.
use crate::{Error, Metres, Result};

pub const MODEL: &str = "surface-drydown";

/// Lower storage is an equivalent depth of water. The time constant is in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Drydown {
    lower: Metres,
    tau_seconds: f64,
}

impl Drydown {
    pub fn new(lower: Metres, tau_seconds: f64) -> Result<Self> {
        if !lower.0.is_finite() || lower.0 < 0. || !tau_seconds.is_finite() || tau_seconds <= 0. {
            return Err(Error::Invalid("drydown parameters"));
        }
        Ok(Self { lower, tau_seconds })
    }

    /// Water depth removed during a rain-free interval. Below the lower bound
    /// the store stays unchanged; the process cannot add water.
    pub fn loss(self, water: Metres, seconds: f64) -> Result<Metres> {
        if !water.0.is_finite() || water.0 < 0. || !seconds.is_finite() || seconds < 0. {
            return Err(Error::Invalid("drydown state or duration"));
        }
        Ok(Metres(
            (water.0 - self.lower.0).max(0.) * -(-seconds / self.tau_seconds).exp_m1(),
        ))
    }
}

/// One surface layer with an optional unresolved drydown loss and free overflow.
/// All depths are equivalent metres of water per unit horizontal area.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceColumn {
    initial: Metres,
    capacity: Metres,
    recession: Option<Drydown>,
    water: Metres,
    rain: f64,
    rain_fraction: f64,
    bypass: f64,
    overflow: f64,
    loss: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize, PartialEq)]
pub struct WaterBalance {
    pub initial_m: Metres,
    pub rain_m: Metres,
    pub final_m: Metres,
    pub overflow_m: Metres,
    pub unresolved_export_m: Metres,
    pub recession_loss_m: Metres,
    pub residual_m: Metres,
}

impl SurfaceColumn {
    pub fn new(initial: Metres, capacity: Metres, recession: Option<Drydown>) -> Result<Self> {
        Self::with_rain_fraction(initial, capacity, recession, 1.)
    }
    /// Book rain outside the represented surface store as unresolved export.
    pub fn with_rain_fraction(
        initial: Metres,
        capacity: Metres,
        recession: Option<Drydown>,
        rain_fraction: f64,
    ) -> Result<Self> {
        if !(0. ..=1.).contains(&rain_fraction)
            || !capacity.0.is_finite()
            || !(0. ..=capacity.0).contains(&initial.0)
            || recession.is_some_and(|model| model.lower > capacity)
        {
            return Err(Error::Invalid("surface layer storage or capacity"));
        }
        Ok(Self {
            initial,
            capacity,
            recession,
            water: initial,
            rain: 0.,
            rain_fraction,
            bypass: 0.,
            overflow: 0.,
            loss: 0.,
        })
    }

    /// Admit the interval rainfall, route excess to overflow, then apply
    /// recession to retained water. Commit all three fluxes at one boundary.
    pub fn advance(&mut self, rain: Metres, seconds: f64) -> Result<Metres> {
        self.advance_scaled(rain, seconds, 1.)
    }

    /// Multiply only the recession rate by a supplied nonnegative factor.
    pub fn advance_scaled(&mut self, rain: Metres, seconds: f64, scale: f64) -> Result<Metres> {
        if !rain.0.is_finite()
            || rain.0 < 0.
            || !seconds.is_finite()
            || seconds <= 0.
            || !scale.is_finite()
            || scale < 0.
        {
            return Err(Error::Invalid("surface layer rainfall or duration"));
        }
        let admitted = rain.0 * self.rain_fraction;
        let bypass = self.bypass + (rain.0 - admitted);
        let retained = admitted.min(self.capacity.0 - self.water.0);
        let filled = Metres((self.water.0 + retained).min(self.capacity.0));
        let loss = match self.recession {
            Some(model) => model.loss(filled, seconds * scale)?.0,
            None => 0.,
        };
        let next_rain = self.rain + rain.0;
        let overflow = self.overflow + (admitted - retained);
        let total_loss = self.loss + loss;
        if ![next_rain, bypass, overflow, total_loss]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(Error::Invalid("surface layer budget overflow"));
        }
        self.water = Metres(filled.0 - loss);
        self.rain = next_rain;
        self.bypass = bypass;
        self.overflow = overflow;
        self.loss = total_loss;
        Ok(self.water)
    }

    pub fn balance(&self) -> WaterBalance {
        WaterBalance {
            initial_m: self.initial,
            rain_m: Metres(self.rain),
            final_m: self.water,
            overflow_m: Metres(self.overflow),
            unresolved_export_m: Metres(self.bypass),
            recession_loss_m: Metres(self.loss),
            residual_m: Metres(
                (self.water.0 - self.initial.0)
                    + (self.overflow - self.rain)
                    + self.loss
                    + self.bypass,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rainfall_spills_then_dries_and_failures_are_atomic() -> Result<()> {
        let model = Drydown::new(Metres(0.01), 3600.)?;
        let mut column = SurfaceColumn::new(Metres(0.02), Metres(0.04), Some(model))?;
        let end = column.advance(Metres(0.03), 3600.)?;
        assert!((end.0 - (0.01 + 0.03 / f64::exp(1.))).abs() < 1e-15);
        let b = column.balance();
        assert!((b.overflow_m.0 - 0.01).abs() < 1e-15);
        assert!(b.residual_m.0.abs() < 1e-15);
        for (rain, t) in [(f64::NAN, 1.), (-1., 1.), (0., 0.), (0., f64::INFINITY)] {
            assert!(column.advance(Metres(rain), t).is_err());
            assert_eq!(column.balance(), b);
        }
        assert!(SurfaceColumn::new(Metres(0.), Metres(0.005), Some(model)).is_err());
        let mut sealed = SurfaceColumn::new(Metres(0.), Metres(0.), None)?;
        sealed.advance(Metres(f64::MAX), 1.)?;
        let before = sealed.balance();
        assert!(sealed.advance(Metres(f64::MAX), 1.).is_err());
        assert_eq!(sealed.balance(), before);
        Ok(())
    }
    #[test]
    fn partition_books_water_separately_from_overflow() -> Result<()> {
        let mut column = SurfaceColumn::with_rain_fraction(Metres(0.), Metres(0.01), None, 0.25)?;
        column.advance(Metres(0.08), 60.)?;
        let b = column.balance();
        assert_eq!(b.final_m, Metres(0.01));
        assert_eq!(b.overflow_m, Metres(0.01));
        assert_eq!(b.unresolved_export_m, Metres(0.06));
        assert!(b.residual_m.0.abs() < 1e-15);
        assert!(SurfaceColumn::with_rain_fraction(Metres(0.), Metres(1.), None, f64::NAN).is_err());
        Ok(())
    }
    #[test]
    fn changing_recession_rate_only_affects_its_loss_and_preserves_atomicity() -> Result<()> {
        let model = Drydown::new(Metres(0.01), 3600.)?;
        let mut column =
            SurfaceColumn::with_rain_fraction(Metres(0.02), Metres(0.04), Some(model), 0.5)?;
        assert_eq!(
            column.advance_scaled(Metres(0.02), 3600., 0.)?,
            Metres(0.03)
        );
        let old = column.balance();
        for s in [f64::NAN, -1., f64::MAX] {
            assert!(column.advance_scaled(Metres(0.01), 3600., s).is_err());
            assert_eq!(column.balance(), old);
        }
        let mut control = column;
        assert_eq!(
            column.advance_scaled(Metres(0.), 1800., 2.)?,
            control.advance(Metres(0.), 3600.)?
        );
        assert!(column.balance().residual_m.0.abs() < 1e-15);
        Ok(())
    }
    #[test]
    fn exponential_recession_and_split_intervals() -> Result<()> {
        let m = Drydown::new(Metres(0.01), 3600.)?;
        let loss = m.loss(Metres(0.04), 3600.)?.0;
        assert!((0.04 - loss - (0.01 + 0.03 / f64::exp(1.))).abs() < 1e-16);
        let first = m.loss(Metres(0.04), 1234.)?.0;
        assert!((first + m.loss(Metres(0.04 - first), 2366.)?.0 - loss).abs() < 1e-16);
        assert_eq!(m.loss(Metres(0.005), 3600.)?.0, 0.);
        assert_eq!(m.loss(Metres(0.04), 0.)?.0, 0.);
        assert!(m.loss(Metres(0.04), -1.).is_err());
        assert!(Drydown::new(Metres(0.), f64::INFINITY).is_err());
        Ok(())
    }
}
