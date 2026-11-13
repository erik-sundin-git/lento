// SPDX-License-Identifier: GPL-3.0-or-later
//! Debounce policy for the automatic save (SPEC-SESS-021 AC1). Pure: the caller passes the
//! time, so tests need no sleeps and the GUI can feed its own frame clock.

/// Wait this long after the last change before saving.
pub const QUIET_S: f64 = 1.0; // keep <= 2.0
/// Never wait longer than this after the first unsaved change, so a long drag still saves.
/// Both stay under the 2 s of SPEC-SESS-021 AC1 for the last change of a burst.
pub const MAX_WAIT_S: f64 = 5.0;

/// Tracks unsaved changes. Times are seconds on any monotonic clock.
#[derive(Debug, Clone, Default)]
pub struct Autosave {
    first: Option<f64>,
    last: f64,
}

impl Autosave {
    pub fn new() -> Self {
        Self::default()
    }

    /// Something worth saving changed at `now`.
    pub fn changed(&mut self, now: f64) {
        // A clock that steps back is treated as standing still.
        let now = if self.first.is_some() {
            now.max(self.last)
        } else {
            now
        };
        let first = self.first.get_or_insert(now);
        *first = first.min(now);
        self.last = now;
    }

    /// A save failed at `now`: try again after `MAX_WAIT_S`, not on every tick.
    pub fn failed(&mut self, now: f64) {
        self.first = Some(now);
        self.last = now + MAX_WAIT_S - QUIET_S;
    }

    /// Unsaved changes exist.
    pub fn dirty(&self) -> bool {
        self.first.is_some()
    }

    /// Time to save: dirty, and quiet for `QUIET_S` or waiting for `MAX_WAIT_S`.
    pub fn due(&self, now: f64) -> bool {
        self.first
            .is_some_and(|f| now - self.last >= QUIET_S || now - f >= MAX_WAIT_S)
    }

    /// Call after a save attempt that succeeded, or a failed one the caller will not retry
    /// until the next change.
    pub fn saved(&mut self) {
        self.first = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_sess_021_ac1_saves_after_a_quiet_period_no_later_than_2s() {
        let mut a = Autosave::new();
        assert!(!a.due(100.0));
        a.changed(10.0);
        assert!(!a.due(10.5));
        a.changed(10.5); // a new change restarts the quiet period
        assert!(!a.due(11.4));
        assert!(a.due(11.5));
        a.saved();
        assert!(!a.dirty() && !a.due(99.0));
    }

    #[test]
    fn a_backwards_clock_does_not_save_early_or_panic() {
        let mut a = Autosave::new();
        a.changed(100.0);
        a.changed(50.0);
        assert!(!a.due(50.5));
        assert!(a.due(101.0));
    }

    #[test]
    fn a_failed_save_retries_after_the_max_wait() {
        let mut a = Autosave::new();
        a.changed(10.0);
        a.failed(11.0);
        assert!(!a.due(12.0) && !a.due(15.9));
        assert!(a.due(16.0));
    }

    #[test]
    fn a_long_burst_still_saves_at_the_max_wait() {
        let mut a = Autosave::new();
        let mut t = 0.0;
        while t < 4.9 {
            a.changed(t);
            assert!(!a.due(t));
            t += 0.2;
        }
        a.changed(5.0);
        assert!(a.due(5.0));
    }
}
