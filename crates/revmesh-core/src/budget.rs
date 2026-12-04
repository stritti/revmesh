//! Bounded work and cancellation for recognition (roadmap 10.2, RM-004): a [`Budget`] caps how
//! many candidate shapes recognition tries, and its cancellation callback is asked at every
//! candidate, so a long import aborts safely — the mesh is kept — before the host's hard
//! fuel/deadline limit hits. Memory and sample bounds already exist as the `MAX_*` constants
//! (`import`, `simplify`, `noise`, `check`); this module bounds the candidates.

/// The most candidate shapes (axes, prism frames, combined/stack attempts) recognition tries
/// before it gives up and keeps the mesh.
pub const MAX_CANDIDATES: u64 = 16;

/// A work budget with a cancellation callback.
pub struct Budget {
    work: u64,
    max_work: u64,
    is_cancelled: fn() -> bool,
}

impl Budget {
    /// A budget that never runs out and is never cancelled (tests, the corpus classifier).
    #[must_use]
    pub fn unlimited() -> Self {
        Self { work: 0, max_work: u64::MAX, is_cancelled: || false }
    }

    /// A budget of `max_work` candidate units, cancelled when `is_cancelled` returns true.
    #[must_use]
    pub fn new(max_work: u64, is_cancelled: fn() -> bool) -> Self {
        Self { work: 0, max_work, is_cancelled }
    }

    /// Whether the run was cancelled.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        (self.is_cancelled)()
    }

    /// Spends `n` units of work. `false` — stop with a safe fallback — when the budget is spent or
    /// the run was cancelled.
    pub fn spend(&mut self, n: u64) -> bool {
        if self.cancelled() || self.work.saturating_add(n) > self.max_work {
            return false;
        }
        self.work += n;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_caps_the_work() {
        let mut b = Budget::new(3, || false);
        assert!(b.spend(2));
        assert!(b.spend(1));
        assert!(!b.spend(1), "the cap is reached");
        assert!(!b.cancelled());
    }

    #[test]
    fn a_cancelled_run_stops_at_once() {
        let mut b = Budget::new(MAX_CANDIDATES, || true);
        assert!(b.cancelled());
        assert!(!b.spend(1));
    }

    #[test]
    fn an_unlimited_budget_never_stops() {
        let mut b = Budget::unlimited();
        for _ in 0..1000 {
            assert!(b.spend(1));
        }
    }
}
