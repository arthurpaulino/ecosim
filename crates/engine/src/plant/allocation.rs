//! Integer systematic allocation across a complete, ordered set of weighted destinations.
pub(super) struct WeightedCounts {
    count: u64,
    total: u64,
    phase: u128,
    cumulative: u64,
    previous: u64,
}
impl WeightedCounts {
    /// Callers validate positive weights and pass their sum as total.
    pub(super) fn new(count: u64, total: u64, word: u64) -> Self {
        Self {
            count,
            total,
            phase: (u128::from(word) * u128::from(total)) >> 64,
            cumulative: 0,
            previous: 0,
        }
    }
    pub(super) fn take(&mut self, weight: u32) -> u64 {
        self.cumulative += u64::from(weight);
        let through = ((u128::from(self.count) * u128::from(self.cumulative) + self.phase)
            / u128::from(self.total)) as u64;
        let result = through - self.previous;
        self.previous = through;
        result
    }
}
