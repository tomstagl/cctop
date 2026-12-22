//! When the interactive loop collects, draws and wakes (#75).
//!
//! Collecting (the tick hooks: processes, git, hooks, …) runs every
//! redraw interval, as it always did. Drawing is separate: it happens only
//! when something shown may have changed, at once after a quiet spell and
//! otherwise at the end of the interval since the last draw, so the
//! interval (`+` / `-`) stays the most often the screen can change. A key
//! or a resize draws at once. Times are a monotonic `Duration` since the
//! loop started, so the tests need no real clock.

use std::time::Duration;

/// The longest the loop sleeps before it looks for transcript lines again.
pub const LINE_CHECK: Duration = Duration::from_millis(50);

const MIN_WAIT: Duration = Duration::from_millis(1);

#[derive(Debug, Clone)]
pub struct Pacer {
    refresh: Duration,
    last_collect: Option<Duration>,
    last_draw: Option<Duration>,
    pending: bool,
    forced: bool,
}

impl Pacer {
    pub fn new(refresh: Duration) -> Pacer {
        Pacer {
            refresh,
            last_collect: None,
            last_draw: None,
            pending: false,
            forced: false,
        }
    }

    pub fn set_refresh(&mut self, refresh: Duration) {
        self.refresh = refresh;
    }

    /// Never collected, or a full interval since the last collect.
    pub fn collect_due(&self, now: Duration) -> bool {
        self.last_collect
            .is_none_or(|t| now.saturating_sub(t) >= self.refresh)
    }

    pub fn collected(&mut self, now: Duration) {
        self.last_collect = Some(now);
    }

    /// Something shown may have changed: draw when the interval allows.
    pub fn change(&mut self) {
        self.pending = true;
    }

    /// A key or a resize: draw at once.
    pub fn force(&mut self) {
        self.forced = true;
    }

    /// A key or a resize is owed a frame.
    pub fn is_forced(&self) -> bool {
        self.forced
    }

    pub fn draw_due(&self, now: Duration) -> bool {
        self.forced || self.pending && self.next_draw().is_none_or(|t| now >= t)
    }

    pub fn drew(&mut self, now: Duration) {
        self.last_draw = Some(now);
        self.pending = false;
        self.forced = false;
    }

    /// The draw changed no cell: nothing is owed any more, and the screen
    /// did not change, so the interval still runs from the last draw that
    /// did.
    pub fn drew_nothing(&mut self) {
        self.pending = false;
        self.forced = false;
    }

    /// How long the loop may wait for input: until the next collect, the
    /// next draw a pending change owes, and never longer than `LINE_CHECK`.
    pub fn wait(&self, now: Duration) -> Duration {
        let mut wait = LINE_CHECK;
        let next_collect = self.last_collect.map_or(now, |t| t + self.refresh);
        wait = wait.min(next_collect.saturating_sub(now));
        if self.forced {
            wait = Duration::ZERO;
        } else if self.pending {
            let next_draw = self.next_draw().unwrap_or(now);
            wait = wait.min(next_draw.saturating_sub(now));
        }
        wait.max(MIN_WAIT)
    }

    fn next_draw(&self) -> Option<Duration> {
        self.last_draw.map(|t| t + self.refresh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn bounded(p: &Pacer, now: Duration) {
        let w = p.wait(now);
        assert!(w >= ms(1) && w <= LINE_CHECK, "{w:?} at {now:?}: {p:?}");
    }

    #[test]
    fn collects_every_interval() {
        let mut p = Pacer::new(ms(250));
        assert!(p.collect_due(ms(0)));
        p.collected(ms(0));
        assert!(!p.collect_due(ms(249)));
        assert!(p.collect_due(ms(250)));
        bounded(&p, ms(0));
        bounded(&p, ms(249));
        bounded(&p, ms(400));
    }

    #[test]
    fn nothing_pending_never_draws() {
        let mut p = Pacer::new(ms(250));
        p.drew(ms(0));
        for t in [0, 250, 10_000, 3_600_000] {
            assert!(!p.draw_due(ms(t)), "{t}");
            bounded(&p, ms(t));
        }
    }

    #[test]
    fn a_change_after_a_quiet_spell_draws_at_once() {
        let mut p = Pacer::new(ms(250));
        p.drew(ms(0));
        p.change();
        assert!(p.draw_due(ms(1000)));
        bounded(&p, ms(1000));
    }

    #[test]
    fn a_change_inside_the_interval_waits_for_its_end() {
        let mut p = Pacer::new(ms(250));
        p.collected(ms(0));
        p.drew(ms(0));
        p.change();
        assert!(!p.draw_due(ms(100)));
        assert!(p.draw_due(ms(250)));
        assert!(p.wait(ms(100)) <= ms(50));
        assert_eq!(p.wait(ms(240)), ms(10));
        bounded(&p, ms(100));
    }

    #[test]
    fn a_key_draws_at_once() {
        let mut p = Pacer::new(ms(250));
        p.drew(ms(0));
        p.force();
        assert!(p.draw_due(ms(1)));
        bounded(&p, ms(1));
        p.drew(ms(1));
        assert!(!p.draw_due(ms(2)));
    }

    #[test]
    fn refresh_sets_the_cap() {
        let mut p = Pacer::new(ms(250));
        p.set_refresh(ms(2000));
        p.drew(ms(0));
        p.change();
        assert!(!p.draw_due(ms(1999)));
        assert!(p.draw_due(ms(2000)));
        bounded(&p, ms(1999));
        p.set_refresh(ms(100));
        p.drew(ms(2000));
        p.change();
        assert!(!p.draw_due(ms(2099)));
        assert!(p.draw_due(ms(2100)));
        bounded(&p, ms(2050));
    }

    /// A draw that changed no cell (a collector that only may have
    /// changed something) is not a change on screen: the next real one is
    /// not held back by it.
    #[test]
    fn a_frame_that_wrote_nothing_does_not_hold_the_next_back() {
        let mut p = Pacer::new(ms(250));
        p.drew(ms(0));
        p.change();
        assert!(p.draw_due(ms(1000)));
        p.drew_nothing();
        assert!(!p.draw_due(ms(1001)));
        p.change();
        assert!(p.draw_due(ms(1010)));
        bounded(&p, ms(1010));
    }

    #[test]
    fn the_first_frame_is_due() {
        let mut p = Pacer::new(ms(250));
        assert!(!p.draw_due(ms(0)));
        p.change();
        assert!(p.draw_due(ms(0)));
        bounded(&p, ms(0));
    }
}
