//! The clock the surfaces show (#72): one rule for every age, countdown and
//! chart, so an answer changes only when data changes or a step is due.
//!
//! The shown clock moves a minute at a time while idle, a second at a time
//! while the main session is busy, and a sixtieth of the TTL (5 s) while a
//! 5-minute prompt cache is warm. Charts and rates read the clock floored to
//! the minute (`State::minute_ms`); the cache bar rounds its countdown up to
//! a sixtieth of the TTL ([`countdown_ms`]). [`FIELDS`] names every answer
//! field that moves with the clock; `tests/clock_steps.rs` fails on any
//! other field that does.

use crate::ui::State;

pub const SECOND_MS: i64 = 1_000;
pub const MINUTE_MS: i64 = 60_000;
/// A countdown moves in sixtieths of its TTL: 5 s for the 5-minute cache, a
/// minute for the hour.
pub const COUNTDOWN_STEPS: i64 = 60;

/// How a field in [`FIELDS`] moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// With the shown clock: at every step of [`step_ms`].
    Clock,
    /// Only at whole minutes (`State::minute_ms`).
    Minute,
    /// At the cache countdown's sixtieths of its TTL ([`countdown_ms`]).
    Countdown,
}

/// One field of a `cctop query` answer that moves with the clock: its verb,
/// its path (dots between keys; an array element that is an object with a
/// string `id` is named by that id, any other by its index; `*` matches one
/// segment, `**` as the last segment zero or more) and how it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub verb: &'static str,
    pub path: &'static str,
    pub step: Step,
}

/// Every answer field that moves with the clock. `tests/clock_steps.rs`
/// fails on a difference anywhere else between two answers 10 s apart. A
/// path enters only when its value is computed from the clock.
#[rustfmt::skip]
pub const FIELDS: &[Field] = &[
    // summary: the ages and countdowns, and the clock they were read at.
    Field { verb: "summary", path: "current_turn_elapsed.value", step: Step::Clock },
    Field { verb: "summary", path: "cache.expires_in.value", step: Step::Clock },
    Field { verb: "summary", path: "cache.warm.value", step: Step::Clock },
    Field { verb: "summary", path: "clock.now_ms", step: Step::Clock },
    Field { verb: "summary", path: "clock.step_ms", step: Step::Clock },
    // summary: rates over the last 15 minutes, read at the minute.
    Field { verb: "summary", path: "burn_rate.value", step: Step::Minute },
    Field { verb: "summary", path: "input_rate.value", step: Step::Minute },
    // ledger: the open turn's duration counts to the clock.
    Field { verb: "ledger", path: "*.duration.value", step: Step::Clock },
    // dashboard: the header's times, the cells, act line and bodies that
    // print ages, countdowns and rates.
    Field { verb: "dashboard", path: "header.line", step: Step::Clock },
    Field { verb: "dashboard", path: "header.elapsed", step: Step::Clock },
    Field { verb: "dashboard", path: "header.phase.elapsed", step: Step::Clock },
    Field { verb: "dashboard", path: "header.phase.tokens.*", step: Step::Clock },
    Field { verb: "dashboard", path: "cells.*.**", step: Step::Clock },
    Field { verb: "dashboard", path: "act.**", step: Step::Clock },
    Field { verb: "dashboard", path: "lines.*", step: Step::Clock },
    Field { verb: "dashboard", path: "composition_note", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.cache.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.cost.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.work.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.tools.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.advisor.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.events.rows.**", step: Step::Clock },
    Field { verb: "dashboard", path: "bodies.limits.rows.**", step: Step::Clock },
    // coach: the state line's age, the lights' countdowns and ages, and a
    // nudge or next step whose words carry an age (an ended fixture's engine
    // fires anew at every call, at the clock).
    Field { verb: "coach", path: "state.line", step: Step::Clock },
    Field { verb: "coach", path: "state.tokens.*", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.number", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.figure", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.text", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.alt", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.lines.*", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.level", step: Step::Clock },
    Field { verb: "coach", path: "lights.*.glyph", step: Step::Clock },
    Field { verb: "coach", path: "lines.*", step: Step::Clock },
    Field { verb: "coach", path: "nudge.fired_at_ms", step: Step::Clock },
    Field { verb: "coach", path: "nudge.headline", step: Step::Clock },
    Field { verb: "coach", path: "nudge.line1", step: Step::Clock },
    Field { verb: "coach", path: "nudge.line2", step: Step::Clock },
    Field { verb: "coach", path: "nudge.saving", step: Step::Clock },
    Field { verb: "coach", path: "nudge.body", step: Step::Clock },
    Field { verb: "coach", path: "nudge.evidence.**", step: Step::Clock },
    Field { verb: "coach", path: "nudge.action", step: Step::Clock },
    Field { verb: "coach", path: "next.headline", step: Step::Clock },
    Field { verb: "coach", path: "next.body", step: Step::Clock },
    Field { verb: "coach", path: "next.row", step: Step::Clock },
    Field { verb: "coach", path: "next_row", step: Step::Clock },
    // advice: the same rules' words, and when they fired.
    Field { verb: "advice", path: "primary.fired_at_ms", step: Step::Clock },
    Field { verb: "advice", path: "primary.headline", step: Step::Clock },
    Field { verb: "advice", path: "primary.saving", step: Step::Clock },
    Field { verb: "advice", path: "primary.body", step: Step::Clock },
    Field { verb: "advice", path: "primary.evidence.**", step: Step::Clock },
    Field { verb: "advice", path: "primary.action", step: Step::Clock },
    Field { verb: "advice", path: "items.*.headline", step: Step::Clock },
    Field { verb: "advice", path: "items.*.saving", step: Step::Clock },
    Field { verb: "advice", path: "items.*.body", step: Step::Clock },
    Field { verb: "advice", path: "items.*.evidence.**", step: Step::Clock },
    Field { verb: "advice", path: "items.*.action", step: Step::Clock },
    Field { verb: "advice", path: "next.headline", step: Step::Clock },
    Field { verb: "advice", path: "next.body", step: Step::Clock },
    // agents: a running agent's or teammate's time, a live run's detail.
    Field { verb: "agents", path: "agents.*.elapsed.value", step: Step::Clock },
    Field { verb: "agents", path: "teammates.*.elapsed.value", step: Step::Clock },
    Field { verb: "agents", path: "workflows.*.detail.*", step: Step::Clock },
    Field { verb: "agents", path: "workflows.*.detail_narrow.*", step: Step::Clock },
    // overview: the notes that say how long ago and how long left.
    Field { verb: "overview", path: "charts.context.note", step: Step::Clock },
    Field { verb: "overview", path: "charts.cache.note", step: Step::Clock },
    // overview: the spend chart ends on the minute.
    Field { verb: "overview", path: "charts.spend.**", step: Step::Minute },
    // overview: the cache bar moves in sixtieths of its TTL.
    Field { verb: "overview", path: "charts.cache.bar.**", step: Step::Countdown },
    Field { verb: "overview", path: "charts.cache.bar_fallback_cells.**", step: Step::Countdown },
];

/// No one is waited for, and a turn of the main session runs or the
/// registry says it is busy.
pub fn busy(state: &State) -> bool {
    state.waiting().is_none()
        && (crate::coach::turn_running(state)
            || state.session.status == crate::ui::state::SessionStatus::Busy)
}

/// The step the shown clock moves in; `None` while it stands still (an
/// ended session read without `CCTOP_FAKE_NOW`). Reads the cache at the
/// exact clock, never the shown one, so the rule does not depend on itself.
pub fn step_ms(state: &State) -> Option<i64> {
    if !state.clock_moves() {
        return None;
    }
    if busy(state) {
        return Some(SECOND_MS);
    }
    let warm = state
        .cache_clock_at(state.exact_clock_ms())
        .is_some_and(|c| c.remaining_ms > 0);
    if warm {
        return Some(countdown_step_ms(state.cache_ttl_ms()).min(MINUTE_MS));
    }
    Some(MINUTE_MS)
}

/// `ms` floored to a multiple of `step` on the epoch grid.
pub fn floor(ms: i64, step: i64) -> i64 {
    ms - ms.rem_euclid(step)
}

/// The step a countdown of `ttl_ms` moves in.
pub fn countdown_step_ms(ttl_ms: i64) -> i64 {
    (ttl_ms / COUNTDOWN_STEPS).max(SECOND_MS)
}

/// `remaining_ms` rounded up to the countdown step; 0 stays 0.
pub fn countdown_ms(remaining_ms: i64, ttl_ms: i64) -> i64 {
    if remaining_ms <= 0 {
        return 0;
    }
    let step = countdown_step_ms(ttl_ms);
    (remaining_ms + step - 1) / step * step
}

/// Whether `path` is named by `pattern` (see [`Field`]).
pub fn matches(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = pattern.split('.').collect();
    let segs: Vec<&str> = if path.is_empty() {
        Vec::new()
    } else {
        path.split('.').collect()
    };
    let mut i = 0;
    for (n, p) in pat.iter().enumerate() {
        if *p == "**" && n + 1 == pat.len() {
            return true;
        }
        match segs.get(i) {
            Some(s) if *p == "*" || p == s => i += 1,
            _ => return false,
        }
    }
    i == segs.len()
}

/// The entry of [`FIELDS`] that names `path` of `verb`, if any.
pub fn field(verb: &str, path: &str) -> Option<&'static Field> {
    FIELDS
        .iter()
        .find(|f| f.verb == verb && matches(f.path, path))
}

/// Fixtures read at a clock, settled as the binary settles them under
/// `CCTOP_FAKE_NOW`.
#[cfg(test)]
pub mod tests_support {
    use crate::ui::State;

    fn read(name: &str, lines: usize) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        crate::load::state_from_prefix(
            &path,
            crate::ui::state::SessionInfo::from_fixture(&path),
            lines,
        )
    }

    /// A fixture's first `lines` lines read at the clock `t`.
    pub fn settled_at(name: &str, lines: usize, t: i64) -> State {
        let mut s = read(name, lines);
        s.clock_override = true;
        s.set_clock(t);
        s
    }

    /// The epoch ms of a fixture's line `lines` (its last one with `usize::MAX`).
    pub fn line_ms(name: &str, lines: usize) -> i64 {
        read(name, lines).last_line_at_ms.unwrap()
    }

    /// The fixture as a dead session (its clock frozen at its last line).
    pub fn dead(name: &str) -> State {
        read(name, usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;

    const T: i64 = 1_790_000_045_678;

    fn line(json: &str) -> Line {
        Line::parse(json).unwrap()
    }

    fn prompt(ts: &str) -> Line {
        line(&format!(
            r#"{{"type":"user","timestamp":"{ts}","message":{{"role":"user","content":"go"}}}}"#
        ))
    }

    fn answer(ts: &str, one_hour: bool) -> Line {
        let (m5, h1) = if one_hour { (0, 2000) } else { (2000, 0) };
        line(&format!(
            r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"a","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"stop_reason":"end_turn","usage":{{"input_tokens":2,"output_tokens":5,"cache_creation_input_tokens":2000,"cache_creation":{{"ephemeral_5m_input_tokens":{m5},"ephemeral_1h_input_tokens":{h1}}}}}}}}}"#
        ))
    }

    fn turn_end(ts: &str) -> Line {
        line(&format!(
            r#"{{"type":"system","subtype":"turn_duration","durationMs":3000,"timestamp":"{ts}"}}"#
        ))
    }

    fn state(lines: &[Line]) -> State {
        let mut s = State::new(Pricing::bundled());
        for l in lines {
            s.apply(l);
        }
        s.clock_override = true;
        s
    }

    /// A closed turn on 2026-01-01: its cache expired long before `T`.
    fn idle() -> State {
        state(&[
            prompt("2026-01-01T00:00:00Z"),
            answer("2026-01-01T00:00:03Z", false),
            turn_end("2026-01-01T00:00:03Z"),
        ])
    }

    fn running() -> State {
        state(&[prompt("2026-01-01T00:00:00Z")])
    }

    #[test]
    fn an_ended_session_keeps_its_clock() {
        let mut s = idle();
        s.clock_override = false;
        s.session.alive = false;
        s.session.ended_at_ms = Some(1_000_123);
        s.set_clock(5_000_000);
        assert_eq!(step_ms(&s), None);
        assert_eq!(s.clock_ms(), 1_000_123);
        assert_eq!(s.minute_ms(), 1_000_123);
    }

    #[test]
    fn idle_moves_in_whole_minutes() {
        let mut s = idle();
        s.now_ms = T;
        assert_eq!(step_ms(&s), Some(MINUTE_MS));
        s.set_clock(T);
        assert_eq!(s.clock_ms(), 1_790_000_040_000);
        s.set_clock(T + 10_000);
        assert_eq!(s.clock_ms(), 1_790_000_040_000);
        s.set_clock(T + 60_000);
        assert_eq!(s.clock_ms(), 1_790_000_100_000);
    }

    #[test]
    fn a_running_turn_moves_in_seconds() {
        let mut s = running();
        s.now_ms = T;
        assert!(crate::coach::turn_running(&s));
        assert_eq!(step_ms(&s), Some(SECOND_MS));
        s.set_clock(T);
        assert_eq!(s.clock_ms(), T - T % 1_000);
    }

    #[test]
    fn waiting_for_a_person_is_not_busy() {
        let mut s = running();
        s.session.permission_pending = true;
        s.now_ms = T;
        assert!(!busy(&s));
        assert_eq!(step_ms(&s), Some(MINUTE_MS));
    }

    fn cached(one_hour: bool) -> (State, i64) {
        let s = state(&[
            prompt("2026-01-01T00:00:00Z"),
            answer("2026-01-01T00:00:03Z", one_hour),
            turn_end("2026-01-01T00:00:03Z"),
        ]);
        let t0 = s.last_api_call_ms().unwrap();
        (s, t0)
    }

    #[test]
    fn a_warm_five_minute_cache_moves_in_five_seconds() {
        let (mut s, t0) = cached(false);
        assert_eq!(s.cache_ttl_ms(), 300_000);
        s.set_clock(t0 + 30_000);
        assert_eq!(step_ms(&s), Some(5_000));
        assert_eq!(s.clock_ms(), floor(t0 + 30_000, 5_000));
        s.set_clock(t0 + 301_000);
        assert_eq!(step_ms(&s), Some(MINUTE_MS));
    }

    #[test]
    fn a_warm_hour_cache_moves_in_minutes() {
        let (mut s, t0) = cached(true);
        assert_eq!(s.cache_ttl_ms(), 3_600_000);
        s.set_clock(t0 + 30_000);
        assert_eq!(step_ms(&s), Some(MINUTE_MS));
    }

    #[test]
    fn countdowns_round_up_to_a_sixtieth_of_the_ttl() {
        assert_eq!(countdown_ms(0, 300_000), 0);
        assert_eq!(countdown_ms(1, 300_000), 5_000);
        assert_eq!(countdown_ms(5_000, 300_000), 5_000);
        assert_eq!(countdown_ms(5_001, 300_000), 10_000);
        assert_eq!(countdown_ms(300_000, 300_000), 300_000);
        assert_eq!(countdown_ms(3_540_001, 3_600_000), 3_600_000);
        assert_eq!(countdown_ms(61_000, 3_600_000), 120_000);
    }

    /// A clock settled before the lines were read (a new attach) must not
    /// outlive them: an ended session then reads its end, not the wall clock.
    #[test]
    fn a_clock_settled_before_the_lines_lapses_when_they_arrive() {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = false;
        s.set_clock(T);
        for l in [
            prompt("2026-01-01T00:00:00Z"),
            answer("2026-01-01T00:00:03Z", false),
        ] {
            s.apply(&l);
        }
        s.session.ended_at_ms = s.last_line_at_ms;
        assert_eq!(s.clock_ms(), s.last_line_at_ms.unwrap());
        let mut s = State::new(Pricing::bundled());
        s.clock_override = true;
        s.set_clock(T);
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        assert_eq!(s.clock_ms(), T, "the exact clock until settled again");
        s.set_clock(T);
        assert_eq!(s.clock_ms(), T - T % 1_000);
    }

    #[test]
    fn a_direct_write_reads_the_exact_clock() {
        let mut s = idle();
        s.set_clock(T);
        s.now_ms = T + 7;
        assert_eq!(s.clock_ms(), T + 7);
        assert_eq!(s.minute_ms(), T + 7);
    }

    #[test]
    fn minute_clock_floors_a_settled_moving_clock() {
        let mut s = running();
        s.set_clock(T);
        assert_eq!(s.minute_ms(), T - T.rem_euclid(MINUTE_MS));
        assert_eq!(s.clock_ms(), T - T % 1_000);
    }

    /// A floored clock never falls behind a line already read: a turn that
    /// ended at :45 on an hour cache must not count down more than the TTL,
    /// and rates must not drop the turn whose activity lies after the minute.
    #[test]
    fn the_shown_clock_never_falls_behind_the_newest_line() {
        let (mut s, t0) = cached(true);
        let last = s.last_line_at_ms.unwrap();
        assert!(last.rem_euclid(MINUTE_MS) != 0);
        s.set_clock(last + 2_000);
        assert_eq!(step_ms(&s), Some(MINUTE_MS));
        assert_eq!(s.clock_ms(), last);
        assert_eq!(s.minute_ms(), last);
        assert!(s.cache_clock().unwrap().remaining_ms <= s.cache_ttl_ms());
        let next = floor(last, MINUTE_MS) + MINUTE_MS;
        s.set_clock(next + 2_000);
        assert_eq!(s.clock_ms(), next);
        assert_eq!(s.minute_ms(), next);
        // Never ahead of the exact clock either (a point in time read
        // before its newest line).
        s.set_clock(t0 - 10_000);
        assert!(s.clock_ms() <= t0 - 10_000);
        assert!(s.minute_ms() <= t0 - 10_000);
    }

    #[test]
    fn the_cache_expiry_is_the_moment_the_countdown_reaches() {
        let (mut s, t0) = cached(false);
        assert_eq!(s.cache_expires_at_ms(), Some(t0 + 300_000));
        s.set_clock(t0 + 30_000);
        let left = s.cache_clock().unwrap().remaining_ms;
        assert_eq!(s.cache_expires_at_ms().unwrap() - s.clock_ms(), left);
        assert_eq!(State::new(Pricing::bundled()).cache_expires_at_ms(), None);
    }

    #[test]
    fn patterns_match_ids_indices_and_tails() {
        assert!(matches("bodies.*.rows.**", "bodies.cache.rows.3.1.text"));
        assert!(matches("a.**", "a"));
        assert!(!matches("a.*", "a.b.c"));
        assert!(matches("items.*.headline", "items.0.headline"));
        assert!(!matches("charts.spend.**", "charts.cache.note"));
        assert!(!matches("a.b", "a"));
    }

    #[test]
    fn fields_are_well_formed() {
        const VERBS: [&str; 14] = [
            "summary",
            "ledger",
            "dashboard",
            "overview",
            "coach",
            "tools",
            "files",
            "agents",
            "advice",
            "events",
            "prefix",
            "sources",
            "lineage",
            "baseline",
        ];
        for (i, f) in FIELDS.iter().enumerate() {
            assert!(VERBS.contains(&f.verb), "{f:?}");
            let segs: Vec<&str> = f.path.split('.').collect();
            assert!(segs.iter().all(|s| !s.is_empty()), "{f:?}");
            assert!(
                segs.iter()
                    .enumerate()
                    .all(|(n, s)| *s != "**" || n + 1 == segs.len()),
                "{f:?}"
            );
            assert!(!FIELDS[..i].contains(f), "twice: {f:?}");
        }
    }
}
