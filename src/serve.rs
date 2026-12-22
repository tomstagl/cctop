//! `cctop serve`: one resident engine for the pane (issue #76). It loads the
//! session once, reads on as the files grow, and writes one JSON line on
//! stdout only when an answer changed, plus a slow beat. What it answers is
//! what `cctop query <verb>` prints at the same moment: both go through
//! [`crate::query::answer_round`]. The protocol is in `docs/serve.md`.

use std::time::Duration;

use serde_json::Value;

/// How often the loop looks at the transcript and its parent.
pub const WATCH_MS: u64 = 250;
/// The cadence while the pane says a turn runs.
pub const BUSY_MS: u64 = 2_000;
/// The cadence otherwise.
pub const IDLE_MS: u64 = 10_000;
/// Two computations are at least this far apart.
pub const MIN_GAP_MS: u64 = 1_000;
/// ... and at least this many times the last one's length (#73's rule).
pub const SLOW_FACTOR: u32 = 4;
/// The gap and the cadence never grow past this.
pub const MAX_GAP_MS: u64 = 60_000;
/// A beat (a round without answers) after this long without a line.
pub const BEAT_MS: u64 = 10_000;
/// No input line for this long ends the engine: its pane is gone.
pub const LEASE_MS: u64 = 60_000;

/// What the pane wants: the verbs, the overview's turns, and whether a turn
/// runs and the pane is shown.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Want {
    pub verbs: Vec<String>,
    #[serde(rename = "maxTurns")]
    pub max_turns: Option<usize>,
    pub busy: bool,
    pub shown: bool,
}

/// One line from the pane, or the end of its input.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Want(Want),
    /// Answer now (also while hidden): these verbs, or every wanted one.
    /// `fresh` forgets what was sent for them, so they come in full.
    Poll {
        verbs: Option<Vec<String>>,
        fresh: bool,
    },
    /// The pane is still there.
    Lease,
    /// stdin ended or failed.
    Closed,
}

#[derive(serde::Deserialize)]
struct PollBody {
    verbs: Option<Vec<String>>,
    #[serde(default)]
    fresh: bool,
}

/// One stdin line; unknown keys beside a known one are ignored (a newer pane).
pub fn parse_control(line: &str) -> Result<Control, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or("not an object")?;
    if let Some(w) = o.get("want") {
        return serde_json::from_value(w.clone())
            .map(Control::Want)
            .map_err(|e| format!("want: {e}"));
    }
    if let Some(p) = o.get("poll") {
        let p: PollBody = serde_json::from_value(p.clone()).map_err(|e| format!("poll: {e}"))?;
        return Ok(Control::Poll {
            verbs: p.verbs,
            fresh: p.fresh,
        });
    }
    if o.contains_key("lease") {
        return Ok(Control::Lease);
    }
    Err("no want, poll or lease".into())
}

/// `value` as one line of ASCII JSON (every char above 0x7F as \uXXXX,
/// surrogate pairs above the BMP), then `\n` and a flush. A piece of the line
/// can then never split a character.
pub fn write_line<W: std::io::Write>(out: &mut W, value: &Value) -> std::io::Result<()> {
    let text = value.to_string();
    let mut line = String::with_capacity(text.len() + 1);
    for c in text.chars() {
        if c.is_ascii() {
            line.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                line.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    line.push('\n');
    out.write_all(line.as_bytes())?;
    out.flush()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// When to compute, on a clock the caller passes (time since the start).
#[derive(Debug, Clone)]
pub struct Schedule {
    busy: bool,
    shown: bool,
    last_start: Option<Duration>,
    last_took: Duration,
    last_sent: Option<Duration>,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule::new()
    }
}

impl Schedule {
    /// Idle, shown, nothing computed or sent.
    pub fn new() -> Schedule {
        Schedule {
            busy: false,
            shown: true,
            last_start: None,
            last_took: Duration::ZERO,
            last_sent: None,
        }
    }

    pub fn set(&mut self, busy: bool, shown: bool) {
        self.busy = busy;
        self.shown = shown;
    }

    /// The least time between two computations: `MIN_GAP_MS`, or
    /// `SLOW_FACTOR` times the last one's length, at most `MAX_GAP_MS`.
    pub fn gap(&self) -> Duration {
        (self.last_took * SLOW_FACTOR)
            .max(ms(MIN_GAP_MS))
            .min(ms(MAX_GAP_MS))
    }

    fn cadence(&self) -> Duration {
        ms(if self.busy { BUSY_MS } else { IDLE_MS })
            .max(self.gap())
            .min(ms(MAX_GAP_MS))
    }

    /// Due now: shown, and nothing computed yet, the cadence ran out, or the
    /// transcript `grew` and the gap passed. Hidden it never is.
    pub fn due(&self, now: Duration, grew: bool) -> bool {
        if !self.shown {
            return false;
        }
        let Some(start) = self.last_start else {
            return true;
        };
        let since = now.saturating_sub(start);
        since >= self.cadence() || (grew && since >= self.gap())
    }

    pub fn computed(&mut self, started: Duration, took: Duration) {
        self.last_start = Some(started);
        self.last_took = took;
    }

    pub fn sent(&mut self, at: Duration) {
        self.last_sent = Some(at);
    }

    /// Shown, and `BEAT_MS` passed since the last line.
    pub fn beat_due(&self, now: Duration) -> bool {
        self.shown
            && self
                .last_sent
                .is_some_and(|at| now.saturating_sub(at) >= ms(BEAT_MS))
    }

    /// How long the loop may wait: until the next computation or beat, and
    /// never past `WATCH_MS` (the transcript and parent checks).
    pub fn wait(&self, now: Duration) -> Duration {
        let mut wait = ms(WATCH_MS);
        if self.shown {
            let next = match self.last_start {
                Some(start) => (start + self.cadence()).saturating_sub(now),
                None => Duration::ZERO,
            };
            wait = wait.min(next);
            if let Some(at) = self.last_sent {
                wait = wait.min((at + ms(BEAT_MS)).saturating_sub(now));
            }
        }
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    #[test]
    fn control_lines_parse() {
        assert_eq!(
            parse_control(
                r#"{"want":{"verbs":["summary"],"maxTurns":40,"busy":true,"shown":false}}"#
            ),
            Ok(Control::Want(Want {
                verbs: vec!["summary".into()],
                max_turns: Some(40),
                busy: true,
                shown: false,
            }))
        );
        assert_eq!(
            parse_control(r#"{"poll":{"verbs":null,"fresh":false}}"#),
            Ok(Control::Poll {
                verbs: None,
                fresh: false
            })
        );
        assert_eq!(
            parse_control(r#"{"poll":{"verbs":["coach"],"fresh":true}}"#),
            Ok(Control::Poll {
                verbs: Some(vec!["coach".into()]),
                fresh: true
            })
        );
        assert_eq!(parse_control(r#"{"lease":true}"#), Ok(Control::Lease));
        assert!(matches!(
            parse_control(
                r#"{"want":{"verbs":[],"maxTurns":null,"busy":false,"shown":true},"later":1}"#
            ),
            Ok(Control::Want(Want {
                max_turns: None,
                ..
            }))
        ));
        for bad in [r#""x""#, "{}", r#"{"want":1}"#, "nope"] {
            assert!(parse_control(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lines_are_ascii_and_read_back_the_same() {
        let v = json!({"a": "é · 😀 \u{7f}", "m": {"k": ["ü", 1, null]}});
        let mut out = Vec::new();
        write_line(&mut out, &v).unwrap();
        assert!(
            out.iter().all(|b| *b < 0x80),
            "{}",
            String::from_utf8_lossy(&out)
        );
        assert_eq!(out.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(out.last(), Some(&b'\n'));
        let back: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn idle_and_busy_cadences() {
        let mut sc = Schedule::new();
        assert!(sc.due(Duration::ZERO, false), "the first is due at once");
        sc.computed(Duration::ZERO, ms(50));
        assert!(!sc.due(s(9.9), false));
        assert!(sc.due(s(10.0), false));
        sc.set(true, true);
        assert!(!sc.due(s(1.9), false));
        assert!(sc.due(s(2.0), false));
    }

    #[test]
    fn a_grown_transcript_waits_for_the_gap() {
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, ms(50));
        assert!(!sc.due(s(0.5), true));
        assert!(sc.due(s(1.0), true));
    }

    #[test]
    fn a_slow_computation_stretches_the_gap_to_at_most_a_minute() {
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, s(3.0));
        assert_eq!(sc.gap(), s(12.0));
        sc.computed(Duration::ZERO, s(20.0));
        assert_eq!(sc.gap(), s(60.0));
        sc.set(true, true);
        assert!(!sc.due(s(2.0), false));
        assert!(!sc.due(s(59.9), true));
        assert!(sc.due(s(60.0), false));
    }

    #[test]
    fn hidden_never_computes_on_its_own() {
        let mut sc = Schedule::new();
        sc.set(false, false);
        assert!(!sc.due(Duration::ZERO, true), "not even the first");
        sc.computed(Duration::ZERO, ms(50));
        sc.sent(Duration::ZERO);
        for t in (0..=600).map(|t| s(t as f64)) {
            assert!(!sc.due(t, true), "{t:?}");
            assert!(!sc.beat_due(t), "{t:?}");
        }
    }

    #[test]
    fn a_beat_after_ten_quiet_seconds() {
        let mut sc = Schedule::new();
        assert!(!sc.beat_due(s(100.0)), "no beat before the first line");
        sc.sent(Duration::ZERO);
        assert!(!sc.beat_due(s(9.9)));
        assert!(sc.beat_due(s(10.0)));
    }

    #[test]
    fn the_loop_never_sleeps_past_the_watch() {
        let watch = ms(WATCH_MS);
        let mut cases = Vec::new();
        for (busy, shown) in [(false, true), (true, true), (false, false), (true, false)] {
            for took in [ms(50), s(3.0), s(20.0)] {
                let mut sc = Schedule::new();
                sc.set(busy, shown);
                cases.push(sc.clone());
                sc.computed(Duration::ZERO, took);
                sc.sent(Duration::ZERO);
                cases.push(sc);
            }
        }
        for sc in &cases {
            for t in [0.0, 0.1, 0.5, 1.0, 1.99, 2.0, 9.9, 10.0, 59.0, 600.0] {
                assert!(sc.wait(s(t)) <= watch, "{sc:?} at {t}");
            }
        }
        // It wakes in time for what is due.
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, ms(50));
        sc.sent(Duration::ZERO);
        assert_eq!(sc.wait(s(9.9)), ms(100));
    }
}
