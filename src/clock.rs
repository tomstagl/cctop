//! The clock the surfaces show (#72): one rule for every age, countdown and
//! chart, so an answer changes only when data changes or a step is due.
//!
//! The shown clock moves a minute at a time while idle, a second at a time
//! while the main session is busy, and a sixtieth of the TTL (5 s) while a
//! 5-minute prompt cache is warm. Its steps count from the latest change
//! (`State::clock_from_ms`: the newest line, the start of a wait, a status
//! change, a cache expiry already passed), so an age reads whole steps of
//! its own and the clock never falls back before a change. Charts and rates
//! read the same clock in whole minutes (`State::minute_ms`); the cache bar
//! rounds its countdown up to a sixtieth of the TTL ([`countdown_ms`]). [`FIELDS`] names every answer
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
    Field { verb: "summary", path: "clock.from_ms", step: Step::Clock },
    // summary: rates over the last 15 minutes, read at the minute.
    Field { verb: "summary", path: "burn_rate.value", step: Step::Minute },
    Field { verb: "summary", path: "input_rate.value", step: Step::Minute },
    // summary: the 5-hour projection goes once the shown clock is at its
    // moment or at the reset, or its newest sample is half an hour old. Until
    // then it moves only with a sample.
    Field { verb: "summary", path: "limits.exhaustion_ms.**", step: Step::Clock },
    Field { verb: "summary", path: "limits.exhaustion_in_active_hours", step: Step::Clock },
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
    // coach: the page's tip carries the ages of its nudge, the tests' line
    // that of the last run.
    Field { verb: "coach", path: "page.tip.**", step: Step::Clock },
    Field { verb: "coach", path: "page.tests.text", step: Step::Clock },
    Field { verb: "coach", path: "page.tests.short.**", step: Step::Clock },
    Field { verb: "coach", path: "page.tests.quiet", step: Step::Clock },
    // The worst level of the lights, which step with the clock.
    Field { verb: "coach", path: "page.waiting", step: Step::Clock },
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
    // advisor-page: the words, the facts and the time of those rules.
    Field { verb: "advisor-page", path: "tip.why.**", step: Step::Clock },
    Field { verb: "advisor-page", path: "tips.*.why.**", step: Step::Clock },
    Field { verb: "advisor-page", path: "tips.*.evidence.*", step: Step::Clock },
    Field { verb: "advisor-page", path: "tips.*.saving", step: Step::Clock },
    // agents: a running agent's or teammate's time, a live run's detail.
    Field { verb: "agents", path: "agents.*.elapsed.value", step: Step::Clock },
    Field { verb: "agents", path: "teammates.*.elapsed.value", step: Step::Clock },
    Field { verb: "agents", path: "workflows.*.detail.*", step: Step::Clock },
    Field { verb: "agents", path: "workflows.*.detail_narrow.*", step: Step::Clock },
    // agents-page: whether a helper, a teammate or a run still works, and for
    // how long; how long a command has run in the background.
    Field { verb: "agents-page", path: "headline", step: Step::Clock },
    Field { verb: "agents-page", path: "helpers.*.names.*", step: Step::Clock },
    Field { verb: "agents-page", path: "helpers.*.state", step: Step::Clock },
    Field { verb: "agents-page", path: "helpers.*.said.*", step: Step::Clock },
    Field { verb: "agents-page", path: "team.words", step: Step::Clock },
    Field { verb: "agents-page", path: "team.rows.*.state", step: Step::Clock },
    Field { verb: "agents-page", path: "team.rows.*.word", step: Step::Clock },
    Field { verb: "agents-page", path: "team.more.words", step: Step::Clock },
    Field { verb: "agents-page", path: "runs.*.words", step: Step::Clock },
    Field { verb: "agents-page", path: "runs_more", step: Step::Clock },
    Field { verb: "agents-page", path: "background.*.time.*", step: Step::Clock },
    // overview: the notes that say how long ago and how long left.
    Field { verb: "overview", path: "charts.context.note", step: Step::Clock },
    Field { verb: "overview", path: "charts.cache.note", step: Step::Clock },
    // overview: the spend chart ends on the minute.
    Field { verb: "overview", path: "charts.spend.**", step: Step::Minute },
    // overview: a rate is over the last 15 minutes, as in the spend chart.
    Field { verb: "overview", path: "page.charts.cost.brief.**", step: Step::Minute },
    // overview: the limits line warns while the projection stands.
    Field { verb: "overview", path: "page.limits", step: Step::Clock },
    Field { verb: "overview", path: "page.limits_short", step: Step::Clock },
    Field { verb: "overview", path: "page.limits_level", step: Step::Clock },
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

/// How an age or countdown read at the shown clock prints (#72): in
/// seconds only while the clock moves in steps under a minute (busy, a warm
/// 5-minute cache) or is read exact; in whole minutes while it moves by the
/// minute, so no text shows seconds that stand still for a minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ages {
    pub minutes: bool,
}

impl Ages {
    pub const SECONDS: Ages = Ages { minutes: false };
    pub const MINUTES: Ages = Ages { minutes: true };

    /// `coach::short_duration`'s form: `4:12`, `41m`, `2h10`.
    pub fn short(self, ms: i64) -> String {
        self.in_minutes(ms)
            .unwrap_or_else(|| crate::coach::short_duration(ms))
    }

    /// `coach::ago`'s form: `8s`, `41m`, `2h10`.
    pub fn ago(self, ms: i64) -> String {
        self.in_minutes(ms).unwrap_or_else(|| crate::coach::ago(ms))
    }

    /// `fmt::duration_ms`'s form: `0:48`, `41m` by the minute, `2h 10m`.
    pub fn long(self, ms: i64) -> String {
        self.in_minutes(ms)
            .unwrap_or_else(|| crate::ui::fmt::duration_ms(ms))
    }

    /// `fmt::lasted_ms`'s form: `1m 10s`, `2m` by the minute, `1h 12m`.
    pub fn lasted(self, ms: i64) -> String {
        self.in_minutes(ms)
            .unwrap_or_else(|| crate::ui::fmt::lasted_ms(ms))
    }

    /// The rules' spoken form (`45 seconds`, `4 minutes`); by the minute,
    /// `less than a minute`, then whole minutes floored as [`Ages::short`]
    /// floors them, so one countdown reads one time on a card.
    pub fn spoken(self, ms: i64) -> String {
        let s = ms.max(0) / 1000;
        match s {
            _ if !self.minutes || s >= 3600 => crate::advisor::rules::spoken(ms),
            0..=59 => "less than a minute".to_string(),
            60..=119 => "1 minute".to_string(),
            _ => format!("{} minutes", s / 60),
        }
    }

    /// Under an hour by the minute: `<1m`, `4m`. Every form agrees there;
    /// from an hour on they already print whole minutes.
    fn in_minutes(self, ms: i64) -> Option<String> {
        let s = ms.max(0) / 1000;
        (self.minutes && s < 3600).then(|| {
            if s < 60 {
                "<1m".to_string()
            } else {
                format!("{}m", s / 60)
            }
        })
    }
}

/// `ms` floored to a multiple of `step` on the epoch grid.
pub fn floor(ms: i64, step: i64) -> i64 {
    ms - ms.rem_euclid(step)
}

/// `exact` floored to whole steps counted from `from` (the epoch without
/// one): the shown clock of `State::set_clock`.
pub fn stepped(exact: i64, from: Option<i64>, step: i64) -> i64 {
    match from {
        Some(from) => from + floor(exact - from, step),
        None => floor(exact, step),
    }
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
        // The latest change is the cache's expiry, five minutes after the
        // answer: whole minutes count from it.
        let expired = s.cache_expires_at_ms().unwrap();
        let shown = expired + floor(T - expired, MINUTE_MS);
        s.set_clock(T);
        assert_eq!(s.clock_ms(), shown);
        s.set_clock(T + 10_000);
        assert_eq!(s.clock_ms(), shown);
        s.set_clock(shown + MINUTE_MS);
        assert_eq!(s.clock_ms(), shown + MINUTE_MS);
    }

    /// An idle age counts whole minutes of its own: one minute after the
    /// newest line it reads a minute, not the seconds to the wall clock's
    /// last whole minute (#72 review).
    #[test]
    fn idle_counts_whole_minutes_from_the_newest_line() {
        let (mut s, _) = cached(true);
        let last = s.last_line_at_ms.unwrap();
        for (plus, shown) in [
            (5_000, 0),
            (50_000, 0),
            (65_000, 60_000),
            (905_000, 900_000),
        ] {
            s.set_clock(last + plus);
            assert_eq!(step_ms(&s), Some(MINUTE_MS));
            assert_eq!(s.clock_ms() - last, shown, "+{plus} ms");
            assert_eq!(s.minute_ms() - last, shown, "+{plus} ms");
        }
    }

    /// A cache that just expired reads cold: the coarser step after the
    /// expiry never floors the clock to before it (#72 review).
    #[test]
    fn the_shown_clock_never_falls_before_a_passed_cache_expiry() {
        let (mut s, _) = cached(false);
        let expiry = s.cache_expires_at_ms().unwrap();
        s.set_clock(expiry - 3_000);
        assert_eq!(step_ms(&s), Some(5_000));
        assert_eq!(s.cache_warm(), Some((true, true)));
        for plus in [0, 2_000, 10_000, 59_999] {
            s.set_clock(expiry + plus);
            assert_eq!(step_ms(&s), Some(MINUTE_MS), "+{plus} ms");
            assert_eq!(s.clock_ms(), expiry, "+{plus} ms");
            assert_eq!(s.cache_warm(), Some((false, true)), "+{plus} ms");
        }
        s.set_clock(expiry + 60_000);
        assert_eq!(s.clock_ms(), expiry + 60_000);
    }

    /// The same on fixture R, whose 5-minute cache runs out after its last
    /// line: the summary's countdown is 0 from the expiry on.
    #[test]
    fn fixture_r_reads_cold_from_its_expiry() {
        let end = tests_support::line_ms("fixtures/session-r.jsonl", usize::MAX);
        let expiry = tests_support::settled_at("fixtures/session-r.jsonl", usize::MAX, end)
            .cache_expires_at_ms()
            .unwrap();
        assert!(expiry > end);
        for plus in [2_000, 10_000] {
            let s =
                tests_support::settled_at("fixtures/session-r.jsonl", usize::MAX, expiry + plus);
            assert!(s.clock_ms() >= expiry, "+{plus} ms");
            assert_eq!(s.cache_clock().unwrap().remaining_ms, 0, "+{plus} ms");
        }
    }

    /// A wait that starts with no new line (a permission hook) counts its
    /// minutes from its start, and the clock does not fall back before it.
    #[test]
    fn a_wait_counts_whole_minutes_from_its_start() {
        let mut s = running();
        let since = T - 7_000;
        s.session.permission_pending = true;
        s.session.permission_waiting_since_ms = Some(since);
        for (plus, shown) in [(0, 0), (30_000, 0), (61_000, 60_000), (125_000, 120_000)] {
            s.set_clock(since + plus);
            assert_eq!(s.clock_ms() - since, shown, "+{plus} ms");
        }
    }

    /// The registry turning idle with no new line: the minutes count from
    /// that change, not from a line read long before.
    #[test]
    fn a_status_change_starts_the_minutes() {
        let mut s = idle();
        s.session.alive = true;
        s.clock_override = false;
        s.session.status = crate::ui::state::SessionStatus::Idle;
        let changed = T - 1_234;
        s.session.status_since_ms = Some(changed);
        s.set_clock(T);
        assert_eq!(s.clock_ms(), changed);
        s.set_clock(changed + 61_000);
        assert_eq!(s.clock_ms(), changed + 60_000);
        // A change not yet reached (a clock read before it) starts nothing.
        s.session.status_since_ms = Some(T + 5_000);
        s.set_clock(T);
        assert!(s.clock_ms() <= T);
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
        let last = s.last_line_at_ms.unwrap();
        s.set_clock(t0 + 32_000);
        assert_eq!(step_ms(&s), Some(5_000));
        assert_eq!(s.clock_ms(), last + floor(t0 + 32_000 - last, 5_000));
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
        s.set_clock(last + MINUTE_MS + 2_000);
        assert_eq!(s.clock_ms(), last + MINUTE_MS);
        assert_eq!(s.minute_ms(), last + MINUTE_MS);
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
    fn ages_print_seconds_or_whole_minutes() {
        let (s, m) = (Ages::SECONDS, Ages::MINUTES);
        for (ms, short, ago, long) in [
            (0, "<1m", "<1m", "<1m"),
            (8_000, "<1m", "<1m", "<1m"),
            (59_999, "<1m", "<1m", "<1m"),
            (60_000, "1m", "1m", "1m"),
            (252_000, "4m", "4m", "4m"),
            (2_460_000, "41m", "41m", "41m"),
            (7_800_000, "2h10", "2h10", "2h 10m"),
        ] {
            assert_eq!(m.short(ms), short, "{ms}");
            assert_eq!(m.ago(ms), ago, "{ms}");
            assert_eq!(m.long(ms), long, "{ms}");
        }
        assert_eq!(s.short(252_000), "4:12");
        assert_eq!(s.ago(8_000), "8s");
        assert_eq!(s.long(48_000), "0:48");
        assert_eq!(s.long(7_800_000), "2h 10m");
        assert_eq!(m.short(-5_000), "<1m");
        assert_eq!(s.spoken(45_000), "45 seconds");
        assert_eq!(m.spoken(45_000), "less than a minute");
        assert_eq!(m.spoken(75_000), "1 minute");
        assert_eq!(m.spoken(240_000), "4 minutes");
        // One countdown, one time: by the minute the spoken form floors as
        // the short one does, so a card never says `cold in 4m` above
        // `stays warm for 5 minutes` (4:58 left).
        for ms in [298_000, 119_999, 3_599_000] {
            let whole = m.short(ms).trim_end_matches('m').to_string();
            assert!(
                m.spoken(ms).starts_with(&format!("{whole} minute")),
                "{ms}: {}",
                m.spoken(ms)
            );
        }
        assert_eq!(
            s.spoken(298_000),
            "5 minutes",
            "read exact, it still rounds"
        );
    }

    /// Seconds while the clock moves in seconds or 5 s, or is read exact;
    /// whole minutes while it moves by the minute (#72 review).
    #[test]
    fn a_state_prints_ages_in_the_unit_of_its_step() {
        let mut s = idle();
        s.now_ms = T;
        assert_eq!(s.ages(), Ages::SECONDS, "read exact");
        s.set_clock(T);
        assert_eq!(s.ages(), Ages::MINUTES);
        let mut s = running();
        s.set_clock(T);
        assert_eq!(s.ages(), Ages::SECONDS);
        let (mut s, t0) = cached(false);
        s.set_clock(t0 + 30_000);
        assert_eq!(s.ages(), Ages::SECONDS);
        let (mut s, t0) = cached(true);
        s.set_clock(t0 + 30_000);
        assert_eq!(s.ages(), Ages::MINUTES);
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
        use crate::query::VERBS;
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

    #[test]
    fn the_shown_clock_never_steps_back_when_a_line_is_read_late() {
        // The TUI ticks 900 ms after a line was written but before it read
        // it, then reads it: the grid restarts at that line, but the clock
        // it showed stays (branch review, finding 4: `1:11 → 1:10` on
        // fixture R line 153).
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-r.jsonl");
        let lines = crate::transcript::parse_file(&path).unwrap();
        let mut s = State::new(Pricing::bundled());
        s.clock_override = true;
        let (mut last, mut wall, mut checked) = (i64::MIN, i64::MIN, 0);
        for (n, l) in lines.iter().enumerate().take(420) {
            let mut next = s.clone();
            next.apply(l);
            let Some(at) = next.last_line_at_ms.filter(|_| n >= 150) else {
                s = next;
                continue;
            };
            // The wall clock never goes back, whatever the lines say.
            wall = wall.max(at + 900);
            s.set_clock(wall);
            let before = s.clock_ms();
            s.apply(l);
            s.set_clock(wall);
            let after = s.clock_ms();
            assert!(
                before >= last && after >= before,
                "line {}: {last} → {before} → {after}",
                n + 1
            );
            assert!(after <= wall);
            last = after;
            checked += 1;
        }
        assert!(checked > 250, "{checked}");
    }
}
