//! The origin remains in World. Reserve eight reusable states across the forcing
//! horizon and share one exact fork boundary with a branch's parent.
use super::*;
use water::StoredWater;
#[path = "checkpoints/water.rs"]
mod water;
use std::sync::{Mutex, Weak};

const SLOTS: i64 = 8;
const RECENT_RING_SLOTS: usize = 24;

pub(super) fn spacing(start: Tick, end: Tick, step: i64) -> i64 {
    let duration = end.0 - start.0;
    const DAY: i64 = 86400;
    if duration < DAY {
        return (1 + (duration / step - 1) / SLOTS) * step;
    }
    let days = 1 + (duration - 1) / DAY;
    if days <= SLOTS {
        let samples_per_day = SLOTS / days;
        return 1 + (DAY - 1) / samples_per_day;
    }
    (1 + (days - 1) / SLOTS) * DAY
}

impl Run {
    /// Pin the current boundary state in the run's non-evicting checkpoint store so
    /// returning to a saved user checkpoint on this branch is O(1) even on unbounded runs.
    pub fn pin_checkpoint(&mut self) {
        let at = self.current.at;
        if at == self.world.origin.at || self.pinned_checkpoints.contains_key(&at.0) {
            return;
        }
        let (_, checkpoint) = Checkpoint::capture((*self.current).clone());
        if let Some(cached) = checkpoint {
            self.pinned_checkpoints.insert(at.0, cached);
        }
    }

    fn scheduled_checkpoint(&self, at: Tick) -> bool {
        let elapsed = at.0 - self.garden().start().0;
        at == self.garden().end_exclusive()
            || elapsed / self.checkpoint_spacing_s
                != (elapsed - self.step_seconds()) / self.checkpoint_spacing_s
    }

    fn reserve_checkpoint(&mut self, at: Tick, new_day: bool) -> bool {
        if self.garden().is_unbounded() {
            // Bounded recent-step ring for fast local step-back (Shift+F) in constant memory.
            // Older jumps restore instantaneously from origin, branch forks, or pinned checkpoints.
            if self.checkpoints.contains_key(&at.0) {
                return false;
            }
            while self.checkpoints.len() >= RECENT_RING_SLOTS {
                if let Some(&oldest) = self.checkpoints.keys().next() {
                    self.checkpoints.remove(&oldest);
                } else {
                    break;
                }
            }
            return true;
        }
        if at <= self.tip || (!new_day && !self.scheduled_checkpoint(at)) {
            return false;
        }
        if self.checkpoints.len() == SLOTS as usize {
            // Only temporary daily checkpoints may yield to a later scheduled state.
            let old = self
                .checkpoints
                .keys()
                .copied()
                .find(|&t| !self.scheduled_checkpoint(Tick(t)));
            let Some(old) = old else { return false };
            self.checkpoints.remove(&old);
        }
        true
    }

    /// Capture a single ephemeral checkpoint at the current timeline tip when stepping
    /// backward in time, enabling instant O(1) return to the present moment.
    pub(super) fn capture_tip_checkpoint(&mut self) {
        let at = self.current.at;
        if at <= self.world.origin.at {
            return;
        }
        if self.tip_checkpoint.as_ref().is_some_and(|(t, _)| *t == at) {
            return;
        }
        let (_, checkpoint) = Checkpoint::capture((*self.current).clone());
        if let Some(cached) = checkpoint {
            self.tip_checkpoint = Some((at, cached));
        }
    }

    pub(super) fn commit(&mut self, next: State, new_day: bool) {
        let at = next.at;
        self.current = if self.reserve_checkpoint(at, new_day) {
            let (state, checkpoint) = Checkpoint::capture(next);
            if let Some(cached) = checkpoint {
                self.checkpoints.insert(at.0, cached);
            }
            state
        } else {
            Arc::new(next)
        };
        if at > self.tip && self.parent.as_ref().is_some_and(|(fork, _)| *fork == at) {
            self.fork_state = Some(self.snapshot());
        }
        if at > self.tip {
            self.tip = at;
            self.tip_checkpoint = None;
        }
    }

    pub(super) fn state_at_or_before(&self, at: Tick) -> Arc<State> {
        let mut resident = Arc::clone(&self.world.origin);
        for candidate in std::iter::once(&self.current).chain(&self.fork_state) {
            if candidate.at <= at && candidate.at > resident.at {
                resident = Arc::clone(candidate);
            }
        }
        if let Some((tip_at, checkpoint)) = &self.tip_checkpoint
            && *tip_at <= at
            && *tip_at > resident.at
            && let Some(restored) = checkpoint.restore()
        {
            resident = restored;
        }
        if resident.at < at {
            use std::ops::Bound::{Excluded, Included};
            for store in [&self.pinned_checkpoints, &self.checkpoints] {
                for (&t, checkpoint) in store.range((Excluded(resident.at.0), Included(at.0))).rev()
                {
                    if t <= resident.at.0 {
                        break;
                    }
                    if let Some(restored) = checkpoint.restore() {
                        resident = restored;
                        break;
                    }
                }
            }
        }
        resident
    }
}

// Eight smaller checkpoints retain at most 2 MiB of water vectors in aggregate.
// The origin, active observations and exact fork stay resident.
const WATER_BYTES_PER_SLOT: usize = 256 * 1024;

#[derive(Clone)]
pub(super) enum Checkpoint {
    Resident(Arc<State>),
    Paged(Arc<Mutex<PagedState>>),
}

pub(super) struct PagedState {
    // Private, unpublished state with both water fields removed.
    remainder: State,
    live: Weak<State>,
    water: StoredWater,
}

impl Checkpoint {
    fn capture(mut state: State) -> (Arc<State>, Option<Self>) {
        let volumes = state.soil_m3.len() + state.physical_water_m3.as_ref().map_or(0, Vec::len);
        if volumes * size_of::<f64>() < WATER_BYTES_PER_SLOT {
            let state = Arc::new(state);
            return (Arc::clone(&state), Some(Self::Resident(state)));
        }
        let reporting = std::mem::take(&mut state.soil_m3);
        let physical = state.physical_water_m3.take();
        let stored = StoredWater::write(&reporting, physical.as_deref())
            .ok()
            .map(|water| (state.clone(), water));
        state.soil_m3 = reporting;
        state.physical_water_m3 = physical;
        let state = Arc::new(state);
        let cached = stored.map(|(remainder, water)| {
            Self::Paged(Arc::new(Mutex::new(PagedState {
                remainder,
                live: Arc::downgrade(&state),
                water,
            })))
        });
        (state, cached)
    }

    fn restore(&self) -> Option<Arc<State>> {
        match self {
            Self::Resident(state) => Some(Arc::clone(state)),
            // Incomplete or damaged temporary data becomes a cache miss.
            Self::Paged(cache) => cache.lock().ok()?.restore(),
        }
    }
}

impl PagedState {
    fn restore(&mut self) -> Option<Arc<State>> {
        if let Some(state) = self.live.upgrade() {
            return Some(state);
        }
        let (reporting, physical) = self.water.read().ok()?;
        let mut state = self.remainder.clone();
        state.soil_m3 = reporting;
        state.physical_water_m3 = physical;
        let state = Arc::new(state);
        self.live = Arc::downgrade(&state);
        Some(state)
    }
}

#[cfg(test)]
#[path = "checkpoints/tests.rs"]
mod tests;
