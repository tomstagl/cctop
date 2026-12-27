//! Rate-limit projection. Limit units are plan-specific and account-wide, so
//! the forecast fits the reported percentage over time rather than tokens.

/// Window of samples the fit uses.
pub const FIT_WINDOW_MS: i64 = 30 * 60 * 1000;
pub const MIN_SAMPLES: usize = 3;
/// The first and the last sample are at least this far apart.
pub const MIN_SPAN_MS: i64 = 3 * 60_000;
/// Used percent only rises until the limit resets. A fall of more points than
/// this is a reset; a smaller one can be answers of parallel requests in the
/// wrong order.
pub const RESET_FALL_PCT: f64 = 2.0;
/// A line that needs longer than this to 100 % is flat: the window it
/// projects is five hours long.
const FLAT_AHEAD_MS: f64 = 7.0 * 86_400_000.0;

/// The samples since the last reset: a line through both sides of one says
/// nothing about the limit in use, and can still rise.
fn since_reset(series: &[(i64, f64)]) -> &[(i64, f64)] {
    let reset = series
        .windows(2)
        .rposition(|w| w[0].1 - w[1].1 > RESET_FALL_PCT);
    &series[reset.map_or(0, |i| i + 1)..]
}

/// Whether the samples [`fit`] reads span [`MIN_SPAN_MS`].
fn is_long_enough(series: &[(i64, f64)], now_ms: i64) -> bool {
    let mut read = since_reset(series)
        .iter()
        .filter(|(t, _)| *t >= now_ms - FIT_WINDOW_MS && *t <= now_ms);
    let first = read.next();
    first.is_some_and(|f| read.next_back().is_some_and(|l| l.0 - f.0 >= MIN_SPAN_MS))
}

/// Least-squares slope (percent per ms) over samples within the window
/// ending at `now_ms` and since the last reset, and the fitted value at
/// `now_ms`.
pub fn fit(series: &[(i64, f64)], now_ms: i64) -> Option<(f64, f64)> {
    let pts: Vec<(f64, f64)> = since_reset(series)
        .iter()
        .filter(|(t, _)| *t >= now_ms - FIT_WINDOW_MS && *t <= now_ms)
        .map(|(t, p)| ((*t - now_ms) as f64, *p))
        .collect();
    if pts.len() < MIN_SAMPLES {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let slope = sxy / sxx;
    let at_now = my + slope * (0.0 - mx);
    Some((slope, at_now))
}

/// Epoch ms when the fitted line reaches 100 %, if it is rising and the
/// limit is not reached yet. After a rise that slowed down the line can be
/// past 100 % already: then its slope counts from the newest sample.
pub fn exhaustion(series: &[(i64, f64)], now_ms: i64) -> Option<i64> {
    let (slope, at_now) = fit(series, now_ms)?;
    let &(_, newest) = series.iter().rfind(|(t, _)| *t <= now_ms)?;
    if slope <= 0.0 || newest >= 100.0 || !is_long_enough(series, now_ms) {
        return None;
    }
    let from = if at_now < 100.0 { at_now } else { newest };
    let ahead = (100.0 - from) / slope;
    (ahead < FLAT_AHEAD_MS).then(|| now_ms + ahead as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_series_projects_exactly() {
        // 1 % per minute, starting at 50 % → 100 % in 50 minutes.
        let now = 10_000_000;
        let series: Vec<(i64, f64)> = (0..10)
            .map(|i| (now - (9 - i) * 60_000, 41.0 + i as f64))
            .collect();
        let ex = exhaustion(&series, now).unwrap();
        assert!((ex - (now + 50 * 60_000)).abs() < 1_000, "{ex}");
    }

    #[test]
    fn needs_three_samples_and_a_positive_slope() {
        let now = 1_000_000;
        assert_eq!(exhaustion(&[(now - 1000, 10.0), (now, 11.0)], now), None);
        let flat = [(now - 2000, 10.0), (now - 1000, 10.0), (now, 10.0)];
        assert_eq!(fit(&flat, now).map(|f| f.0), Some(0.0));
        assert_eq!(exhaustion(&flat, now), None);
        let falling = [(now - 2000, 30.0), (now - 1000, 20.0), (now, 10.0)];
        assert_eq!(exhaustion(&falling, now), None);
        // Samples older than the window are ignored.
        let old = [
            (now - 3 * FIT_WINDOW_MS, 0.0),
            (now - 2 * FIT_WINDOW_MS, 50.0),
            (now - 1000, 60.0),
            (now, 61.0),
        ];
        assert_eq!(fit(&old, now), None);
    }

    /// One jump, such as an idle session catching up with the account, is no
    /// pace, however many samples it brings (#109).
    #[test]
    fn samples_close_together_are_no_pace() {
        let now = 10_000_000;
        let jump = [(now - 6_000, 20.0), (now - 3_000, 45.0), (now, 46.0)];
        assert_eq!(exhaustion(&jump, now), None);
        let tick = [(now - 62_000, 30.0), (now - 3_000, 30.0), (now, 31.0)];
        assert_eq!(exhaustion(&tick, now), None);
        let span = |ms: i64| [(now - ms, 30.0), (now - 60_000, 31.0), (now, 32.0)];
        assert_eq!(exhaustion(&span(MIN_SPAN_MS - 1), now), None);
        assert!(exhaustion(&span(MIN_SPAN_MS), now).is_some());
    }

    /// At 100 % there is nothing left to slow down for (#109).
    #[test]
    fn a_reached_limit_has_no_projection() {
        let now = 10_000_000;
        let to = |pct: f64| [(now - 240_000, 90.0), (now - 120_000, 95.0), (now, pct)];
        assert!(exhaustion(&to(99.0), now).is_some());
        assert_eq!(exhaustion(&to(100.0), now), None);
        assert_eq!(exhaustion(&to(101.0), now), None);
    }

    /// The mean of equal values can miss them by the last digit, which leaves
    /// a slope a hair above 0 and a moment past what an i64 holds.
    #[test]
    fn a_flat_limit_with_decimals_has_no_projection() {
        let now = 1_790_000_000_000;
        for tenths in 1..1000 {
            let pct = f64::from(tenths) / 10.0;
            for n in 3..12 {
                // Unevenly apart: even gaps cancel the rounding.
                let flat: Vec<(i64, f64)> = (0..n)
                    .map(|i| (now - (n - 1 - i) * (60_000 + 1_237 * i), pct))
                    .collect();
                assert_eq!(exhaustion(&flat, now), None, "{n} samples of {pct}");
            }
        }
    }

    /// A rise that slowed down: the line is already past 100 %, the limit is
    /// not. The pace then counts from the percentage in use.
    #[test]
    fn a_line_past_the_limit_counts_from_the_newest_sample() {
        let now = 10_000_000;
        let series = [(now - 240_000, 70.0), (now - 120_000, 97.0), (now, 98.0)];
        let (slope, at_now) = fit(&series, now).unwrap();
        assert!(at_now > 100.0, "{at_now}");
        let want = now + (2.0 / slope) as i64;
        assert_eq!(exhaustion(&series, now), Some(want));
        assert!(want > now);
    }

    /// A limit that rose fast and was reset: the line through both windows
    /// would still rise, far above the percentage in use (#109).
    #[test]
    fn samples_before_a_reset_do_not_count() {
        let t = 100_000_000;
        let minute = 60_000;
        for rise in [1.0, 2.0, 3.0] {
            let mut series: Vec<(i64, f64)> = (0..30)
                .map(|i| (t - (30 - i) * minute, 95.0 - (29 - i) as f64 * rise))
                .collect();
            assert!(exhaustion(&series, t - minute).is_some());
            for (i, pct) in [1.0, 3.0].into_iter().enumerate() {
                let now = t + i as i64 * minute;
                series.push((now, pct));
                assert_eq!(exhaustion(&series, now), None, "{pct} % after {rise}/min");
            }
            // Three minutes of the new window make a pace of its own.
            series.push((t + 2 * minute, 5.0));
            assert_eq!(exhaustion(&series, t + 2 * minute), None);
            series.push((t + 3 * minute, 7.0));
            let ex = exhaustion(&series, t + 3 * minute).unwrap();
            let want = t + 3 * minute + 93 * minute / 2;
            assert!((ex - want).abs() <= 1, "{ex}, not {want}");
        }
    }

    /// Answers of parallel requests can arrive in the wrong order.
    #[test]
    fn a_small_dip_is_not_a_reset() {
        let now = 10_000_000;
        let series = [
            (now - 180_000, 50.0),
            (now - 120_000, 52.0),
            (now - 60_000, 51.0),
            (now, 54.0),
        ];
        assert!(exhaustion(&series, now).is_some());
    }
}
