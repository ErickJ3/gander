//! When a `-l` status is due and the rate it shows, as pure functions of injected instants.

use crate::config::Live;
use gander_count::Count;
use std::time::Instant;

/// The status schedule and the rate window of one live run.
#[derive(Debug)]
pub(crate) struct Ticker {
    live: Live,
    deadline: Instant,
    /// Start of the current rate window, and the count read by then.
    since: Instant,
    seen: Count,
}

impl Ticker {
    /// Returns a ticker whose first status is due one interval after `start`.
    pub(crate) fn new(live: Live, start: Instant) -> Self {
        Self {
            live,
            deadline: start + live.interval(),
            since: start,
            seen: Count::default(),
        }
    }

    /// Returns when the next status is due.
    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Returns the rate to show at `now`, in lines per second since the previous tick, given
    /// the `count` read in all; `None` when [`Live::Lines`] saw no byte since then.
    ///
    /// Every tick starts the next rate window and sets the next deadline one interval after
    /// `now`, so a late tick never causes a burst of catch-up statuses.
    pub(crate) fn tick(&mut self, now: Instant, count: Count) -> Option<u64> {
        let lines = count.lines().saturating_sub(self.seen.lines());
        let nanos = now.saturating_duration_since(self.since).as_nanos();
        let rate = (u128::from(lines) * 1_000_000_000)
            .checked_div(nanos)
            .map_or(0, |r| u64::try_from(r).unwrap_or(u64::MAX));
        let arrived = count.bytes() > self.seen.bytes();
        self.since = now;
        self.seen = count;
        self.deadline = now + self.live.interval();
        match self.live {
            Live::InPlace => Some(rate),
            Live::Lines => arrived.then_some(rate),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn lines(n: usize) -> Count {
        Count::of(&b"x\n".repeat(n))
    }

    #[test]
    fn first_deadline_is_one_interval_after_start() {
        let t0 = Instant::now();
        assert_eq!(Ticker::new(Live::InPlace, t0).deadline(), t0 + secs(1));
        assert_eq!(Ticker::new(Live::Lines, t0).deadline(), t0 + secs(5));
    }

    #[test]
    fn in_place_ticks_without_new_bytes() {
        let t0 = Instant::now();
        let mut ticker = Ticker::new(Live::InPlace, t0);
        assert_eq!(ticker.tick(t0 + secs(1), lines(3)), Some(3));
        assert_eq!(ticker.tick(t0 + secs(2), lines(3)), Some(0));
    }

    #[test]
    fn idle_lines_tick_prints_nothing_but_starts_the_next_window() {
        let t0 = Instant::now();
        let mut ticker = Ticker::new(Live::Lines, t0);
        assert_eq!(ticker.tick(t0 + secs(5), Count::default()), None);
        assert_eq!(ticker.deadline(), t0 + secs(10));
        assert_eq!(ticker.tick(t0 + secs(10), lines(10)), Some(2));
    }

    #[test]
    fn rate_is_lines_per_second_rounded_down() {
        let t0 = Instant::now();
        assert_eq!(
            Ticker::new(Live::InPlace, t0).tick(t0 + secs(1), lines(2_310)),
            Some(2_310)
        );
        assert_eq!(
            Ticker::new(Live::Lines, t0).tick(t0 + secs(5), lines(1)),
            Some(0)
        );
    }

    #[test]
    fn late_tick_divides_by_the_whole_wait_and_does_not_catch_up() {
        let t0 = Instant::now();
        let mut ticker = Ticker::new(Live::InPlace, t0);
        assert_eq!(ticker.tick(t0 + secs(7), lines(14)), Some(2));
        assert_eq!(ticker.deadline(), t0 + secs(8));
    }

    #[test]
    fn zero_elapsed_gives_zero() {
        let t0 = Instant::now();
        assert_eq!(Ticker::new(Live::InPlace, t0).tick(t0, lines(5)), Some(0));
    }
}
