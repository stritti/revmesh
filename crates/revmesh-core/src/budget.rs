//! Bounded work and cancellation for recognition (roadmap 10.2, RM-004): a [`Budget`] caps how
//! many candidate shapes recognition tries, and its cancellation callback is asked at every
//! candidate, so a long import aborts safely — the mesh is kept — before the host's hard
//! fuel/deadline limit hits. Memory and sample bounds already exist as the `MAX_*` constants
//! (`import`, `simplify`, `noise`, `check`); this module bounds the candidates.

use crate::recognize::{Place, Reader};

/// The most candidate shapes (axes, prism frames, combined/stack attempts) recognition tries
/// before it gives up and keeps the mesh. A part with rounds and chamfers is recognised up to four
/// times, as it is and as its cores: about 40 candidates, so that each is still reached. What an
/// import may cost is bounded by the host (`limits` in `plugin.json`).
pub const MAX_CANDIDATES: u64 = 48;

/// A work budget with a cancellation callback.
pub struct Budget {
    work: u64,
    max_work: u64,
    is_cancelled: fn() -> bool,
    /// Whether the rounds and chamfers round holes and bosses and along other rims are taken out
    /// (`crate::ring_core`, `crate::rim_core`). Off for the rebuild fallback: a design whose ring blends the app
    /// cannot rebuild is recognised again without them ([`Budget::leave_ring_blends`]).
    ring_blends: bool,
    /// Whether the rounds and chamfers at a layer's end are read too (`crate::stack::layers`). Off in the
    /// rebuild fallback of a design that had them from there.
    layer_rims: bool,
    /// The reader the last try's design came from: only those after it read the part.
    after: Option<Place>,
    /// Whether the part is being read in its own frame.
    turned: bool,
    /// The reader that took the part.
    read_by: Option<Place>,
}

impl Budget {
    /// A budget that never runs out and is never cancelled (tests).
    #[must_use]
    pub fn unlimited() -> Self {
        Self::new(u64::MAX, || false)
    }

    /// A budget of `max_work` candidate units, cancelled when `is_cancelled` returns true.
    #[must_use]
    pub fn new(max_work: u64, is_cancelled: fn() -> bool) -> Self {
        Self { work: 0, max_work, is_cancelled, ring_blends: true, layer_rims: true, after: None, turned: false, read_by: None }
    }

    /// The plugin's budget, never cancelled: what the corpus is measured with, so that a part counts
    /// as recognised only when the plugin gets that far.
    #[must_use]
    pub fn plugin() -> Self {
        Self::new(MAX_CANDIDATES, || false)
    }

    /// A budget with this one's limit, cancellation and ring-blend setting, nothing spent yet: for
    /// a body recognised on its own ([`crate::bodies`]). Every reader may read it, also those that have
    /// already failed on the whole part.
    #[must_use]
    pub fn for_body(&self) -> Self {
        Self { work: 0, read_by: None, after: None, turned: false, ..*self }
    }

    /// Whether the run was cancelled.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        (self.is_cancelled)()
    }

    /// Leaves the ring and rim blends to the recognisers as they are, for the rest of this run: the
    /// import's rebuild fallback after a design with ring blends failed the app's check.
    pub fn leave_ring_blends(&mut self) {
        self.ring_blends = false;
    }

    /// Whether this run takes ring blends out (see [`Budget::leave_ring_blends`]).
    #[must_use]
    pub fn ring_blends(&self) -> bool {
        self.ring_blends
    }

    /// Leaves the rounds and chamfers at a layer's end unread for the rest of this run.
    pub fn leave_layer_rims(&mut self) {
        self.layer_rims = false;
    }

    /// Whether this run reads the rounds and chamfers at a layer's end.
    #[must_use]
    pub fn layer_rims(&self) -> bool {
        self.layer_rims
    }

    /// Leaves the whole part to the readers after `place`: the next try after a design the app cannot
    /// build, or that is not the part.
    pub fn read_after(&mut self, place: Place) {
        self.after = Some(place);
    }

    /// Whether `reader` may read the whole part, `askew` as in [`Place::before`].
    #[must_use]
    pub(crate) fn open(&self, reader: Reader, askew: bool) -> bool {
        self.after.is_none_or(|place| place.before(reader, self.turned, askew))
    }

    /// Whether the part may still be read in its own frame.
    #[must_use]
    pub(crate) fn open_turned(&self, askew: bool) -> bool {
        self.after.is_none_or(|place| place.turned || place.before(Reader::Prism, true, askew))
    }

    /// A fresh budget for the part laid straight in its own frame.
    #[must_use]
    pub(crate) fn turned(&self) -> Self {
        Self { work: 0, turned: true, read_by: None, ..*self }
    }

    /// Notes that `reader` took the part.
    pub(crate) fn took(&mut self, reader: Reader) {
        self.read_by = Some(Place { turned: self.turned, reader });
    }

    /// Takes over which reader took the part from `other`.
    pub(crate) fn took_as(&mut self, other: &Self) {
        self.read_by = other.read_by;
    }

    /// The reader that took the whole part; `None` when none did.
    #[must_use]
    pub fn read_by(&self) -> Option<Place> {
        self.read_by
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
