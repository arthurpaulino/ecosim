use crate::{Error, Result};
use std::num::NonZeroU64;

/// Host allowance for the estimated work of replaying a living scenario.
/// An archive cannot grant itself a higher allowance.
#[derive(Clone, Copy, Debug)]
pub struct ReplayBudget(pub NonZeroU64);

impl Default for ReplayBudget {
    fn default() -> Self {
        Self(NonZeroU64::new(25_000_000).unwrap())
    }
}

impl ReplayBudget {
    pub fn from_environment() -> Result<Self> {
        match std::env::var("ECOSIM_MAX_REPLAY_WORK") {
            Err(std::env::VarError::NotPresent) => Ok(Self::default()),
            value => value
                .ok()
                .and_then(|s| s.parse().ok())
                .map(Self)
                .ok_or(Error::Invalid(
                    "ECOSIM_MAX_REPLAY_WORK must be a positive integer",
                )),
        }
    }

    pub(super) fn check(self, steps: u64, estimated: u64) -> Result<()> {
        let limit = self.0.get();
        if estimated > limit {
            return Err(Error::ReplayWorkLimit {
                steps,
                estimated,
                limit,
            });
        }
        Ok(())
    }
}
