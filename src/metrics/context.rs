//! Context-window arithmetic: how full, how fast it fills, when autocompact
//! will hit, and what compactions already happened.

use crate::harness_facts::{autocompact, first_seen};

use super::usage::{Aggregate, DropMark};

/// Default context window per model family when the status line is absent:
/// the model's own, as `context_window_size` on the status line (1 000 000
/// for Haiku 5.5 in Claude Code 2.1.353). The `effectiveWindow` of Claude
/// Code's debug log is something else: the auto-compact window less the
/// output reserve. From 2.1.334 `auto` can be 400 000 on a model with 1M,
/// which the log shows as 380 000.
pub fn default_window(model: Option<&str>) -> u64 {
    use crate::harness_facts::{version_in, MILLION_SINCE, SMALL_WINDOW};
    let is_small = model.is_some_and(|m| {
        // Claude 3 names the version before the family.
        m.contains("claude-3-")
            || MILLION_SINCE
                .iter()
                .any(|(family, since)| version_in(m, family).is_some_and(|v| v < *since))
    });
    if is_small {
        SMALL_WINDOW
    } else {
        1_000_000
    }
}

/// The last resort of [`inferred_compactions`] on transcripts before
/// 2.1.263 (no `compact_boundary`): an unmarked drop of at least this share
/// between two API calls of the same model, with no `/model` between them,
/// is a compaction. Also the discontinuity filter of the velocity EMA.
///
/// Re-derived 2026-09-20 against this machine's corpus — 168 transcripts,
/// 2.1.247 – 2.1.278; the §3.2 I sweep of
/// `tasks/prd-cctop-context-residency.md` (PR #10) redone per API call,
/// with the lines between each pair of calls classified — and left at
/// 0.30. The compactions its markers confirm dropped 73 % (fixture B) and
/// 91 % (twice, 1M windows). The unmarked drops that are not compactions
/// were nine of ≤ 10 %, two on model switches (21 %, 36 %) and, on the same
/// model, one of 27.3 % — the PRD's #104, "content left the window
/// unmarked": a session handed over to another machine
/// (`remote_session_change`), with no summary after it. Once the switches
/// are excluded, any value in (0.28, 0.73) fits that corpus; and the ratio
/// cannot go much higher, because on a 200 k window a compaction leaves the
/// prefix (47–62 k on a plugin-heavy setup), the summary (~30 k, the
/// corpus's `postTokens`) and the files it re-injects behind, against a
/// 167 k threshold — a real drop of 20–35 %, which is what the summary mark
/// exists to catch. The drops a ratio alone cannot separate from a
/// compaction are excluded by their own evidence instead: the model
/// changed (fixture B's switch re-measured the window 30 % smaller), or a
/// `/model` ran (fixture D's kept the model id and re-measured it 47 %
/// smaller). The corpus holds no compaction before 2.1.263 to test the
/// fallback on; the marks are the mechanism, this ratio the net.
pub const COMPACTION_DROP_RATIO: f64 = 0.30;
const EMA_ALPHA: f64 = 1.0 / 5.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Compaction {
    /// Turn number in which the drop was observed.
    pub turn: usize,
    pub before: u64,
    pub after: u64,
    /// `auto` / `manual` from `compact_boundary`; empty for the heuristic.
    pub trigger: String,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextView {
    /// Context the model last saw.
    pub size: u64,
    pub window: u64,
    /// Window came from the status line (exact) rather than the model default.
    pub window_exact: bool,
    /// Fixed prefix: first API call's cache_read + cache_creation.
    pub prefix: u64,
    /// Per-turn context sizes for turns that made an API call, oldest first.
    pub history: Vec<u64>,
    /// EMA of Δsize per turn (compaction turns excluded); `None` until two
    /// turns have made a call — one delta — so the first turn says `—`,
    /// not `+0/turn` (PRD dashboard-v2 FR-11).
    pub velocity: Option<f64>,
    pub compactions: Vec<Compaction>,
    /// The compactions were inferred from the drops between API calls
    /// ([`inferred_compactions`]; transcripts before 2.1.263), not read
    /// from `compact_boundary` lines.
    pub compactions_heuristic: bool,
    /// Autocompact threshold in tokens: effective window − 13 000, or the
    /// size observed just before a compaction when one was seen.
    pub threshold: u64,
    pub threshold_learned: bool,
    /// Where [`ContextView::threshold`] came from: `Learned` when observed,
    /// else what the session's auto-compact window gave (`ui::State::context`).
    pub threshold_source: ThresholdSource,
}

impl ContextView {
    pub fn ratio(&self) -> f64 {
        if self.window == 0 {
            0.0
        } else {
            self.size as f64 / self.window as f64
        }
    }

    pub fn free(&self) -> u64 {
        self.window.saturating_sub(self.size)
    }

    pub fn messages(&self) -> u64 {
        self.size.saturating_sub(self.prefix)
    }

    /// The threshold is cctop's estimate of Claude Code's default.
    pub fn threshold_estimate(&self) -> bool {
        self.threshold_source.is_estimate()
    }

    /// `≈` in front of an estimated threshold, nothing otherwise.
    pub fn threshold_mark(&self) -> &'static str {
        if self.threshold_estimate() {
            "≈"
        } else {
            ""
        }
    }

    /// The threshold is where Claude Code compacts, not cctop's reading of
    /// a window: learned from an auto-compaction, or Claude Code's own
    /// figure. The turns until it are an estimate otherwise.
    pub fn threshold_known(&self) -> bool {
        matches!(
            self.threshold_source,
            ThresholdSource::Learned | ThresholdSource::Reported
        )
    }

    /// Turns until autocompact at the current velocity; `None` when not filling.
    pub fn turns_until_compaction(&self) -> Option<f64> {
        let velocity = self.velocity.filter(|v| *v > 0.0)?;
        Some((self.threshold as f64 - self.size as f64).max(0.0) / velocity)
    }
}

/// Compute the view from the aggregate. `window_override` and `size_override`
/// come from the status line when the shim is installed; `learned_threshold`
/// is the size observed just before an auto-compaction for this model (the
/// PreCompact hook), if known.
pub fn view(
    agg: &Aggregate,
    window_override: Option<u64>,
    size_override: Option<u64>,
    learned_threshold: Option<u64>,
) -> ContextView {
    let window = window_override.unwrap_or_else(|| default_window(agg.model.as_deref()));
    let history: Vec<u64> = agg
        .turns
        .iter()
        .filter(|t| t.api_calls > 0)
        .map(|t| t.context_size)
        .collect();
    let turn_numbers: Vec<usize> = agg
        .turns
        .iter()
        .filter(|t| t.api_calls > 0)
        .map(|t| t.number)
        .collect();
    // Exact records when the transcript can carry them; inferred from the
    // drops between API calls only on older transcripts (and never from
    // API-error lines, which have no usage and are not calls).
    let exact = first_seen::COMPACT_BOUNDARY.at_most(agg.version.as_deref());
    let compactions: Vec<Compaction> = if exact {
        agg.compactions
            .iter()
            .map(|c| Compaction {
                turn: c.turn,
                before: c.pre_tokens,
                after: c.post_tokens,
                trigger: c.trigger.clone(),
                duration_ms: Some(c.duration_ms),
            })
            .collect()
    } else {
        inferred_compactions(agg)
    };
    let mut velocity: Option<f64> = None;
    for i in 1..history.len() {
        let (prev, cur) = (history[i - 1], history[i]);
        // A step that shrank past the ratio is a discontinuity of some kind
        // (a compaction, a model switch, a handover), and a step whose turn
        // holds a compaction is one however small it looks per turn: neither
        // is velocity.
        let discontinuity = prev > 0 && (cur as f64) < prev as f64 * (1.0 - COMPACTION_DROP_RATIO);
        let compacted = compactions.iter().any(|c| c.turn == turn_numbers[i]);
        if discontinuity || compacted {
            continue;
        }
        let delta = cur as f64 - prev as f64;
        velocity = Some(match velocity {
            Some(v) => EMA_ALPHA * delta + (1.0 - EMA_ALPHA) * v,
            None => delta,
        });
    }
    // Only Claude Code's own compactions say where it compacts: a /compact
    // can come at any size, and an inferred drop has no trigger.
    let observed = learned_threshold.or_else(|| {
        compactions
            .iter()
            .filter(|c| c.trigger == "auto")
            .map(|c| c.before)
            .next_back()
    });
    let threshold = observed.unwrap_or_else(|| autocompact::threshold(window));
    let prefix = agg
        .turns
        .iter()
        .find(|t| t.api_calls > 0)
        .map(|t| t.first_call_prefix)
        .unwrap_or(0);
    ContextView {
        size: size_override.unwrap_or_else(|| history.last().copied().unwrap_or(0)),
        window,
        window_exact: window_override.is_some(),
        prefix,
        history,
        velocity,
        compactions,
        compactions_heuristic: !exact,
        threshold,
        threshold_learned: observed.is_some(),
        threshold_source: if observed.is_some() {
            ThresholdSource::Learned
        } else {
            ThresholdSource::ModelWindow
        },
    }
}

/// The session ran past `threshold` without compacting: a call of `model`
/// saw at least the threshold and a later call of the same model followed
/// it, with no compaction between them. Claude Code compacts before the
/// request that would cross the threshold, so the later call proves it did
/// not hold; one call at or past it with nothing after means compaction is
/// due now, and that is not "ran past".
pub fn ran_past(agg: &Aggregate, model: Option<&str>, threshold: u64) -> bool {
    let Some(model) = model else {
        return false;
    };
    let last = agg.compactions.last();
    let compacted_ms = last
        .and_then(|c| c.at.as_deref())
        .and_then(super::cost::parse_ts_ms);
    let after_compaction = |c: &super::usage::CallRecord| match (last, compacted_ms, c.at_ms) {
        (None, _, _) => true,
        (Some(_), Some(t), Some(at)) => at > t,
        (Some(comp), _, _) => c.turn > comp.turn,
    };
    let mut seen = false;
    for c in agg
        .calls
        .iter()
        .filter(|c| c.model == model && after_compaction(c))
    {
        if seen {
            return true;
        }
        seen = c.context() >= threshold;
    }
    false
}

/// Compactions read from the drops between consecutive API calls, for
/// transcripts too old to carry `compact_boundary` (before 2.1.263).
///
/// A drop is a compaction when the summary Claude Code writes after one,
/// or a `/compact`, sits between the two calls — at any size — and
/// otherwise when the same model made both calls, no `/model` sits between
/// them, and the drop is at least [`COMPACTION_DROP_RATIO`] (whose comment
/// has the evidence). `before` and `after` are the two calls' contexts, so
/// a compaction that fired inside a turn is measured at the call it fired
/// after, not at the previous turn's last call. Slash commands are `user`
/// lines on the transcripts this runs on.
pub fn inferred_compactions(agg: &Aggregate) -> Vec<Compaction> {
    let calls = &agg.calls;
    let mut out = Vec::new();
    for i in 1..calls.len() {
        let (before, after) = (calls[i - 1].context(), calls[i].context());
        if before == 0 || after >= before {
            continue;
        }
        let mut marked = false;
        let mut remeasured = calls[i - 1].model != calls[i].model;
        for (_, mark) in agg.drop_marks.iter().filter(|(n, _)| *n == i) {
            match mark {
                DropMark::CompactSummary | DropMark::CompactCommand => marked = true,
                DropMark::ModelCommand => remeasured = true,
            }
        }
        let past_ratio = (after as f64) < before as f64 * (1.0 - COMPACTION_DROP_RATIO);
        if marked || (!remeasured && past_ratio) {
            out.push(Compaction {
                turn: calls[i].turn,
                before,
                after,
                trigger: String::new(),
                duration_ms: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_facts::compaction;
    use crate::transcript::{parse_file, Line};
    use std::path::Path;

    pub(super) fn agg(name: &str) -> Aggregate {
        let lines = parse_file(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.jsonl")),
        )
        .unwrap();
        Aggregate::from_lines(&lines)
    }

    fn call_rec(turn: usize, at_ms: i64, model: &str, ctx: u64) -> super::super::usage::CallRecord {
        super::super::usage::CallRecord {
            turn,
            at_ms: Some(at_ms),
            model: model.into(),
            usage: super::super::usage::Usage {
                cache_read: ctx,
                ..Default::default()
            },
            machine: false,
        }
    }
    /// One call per turn, a second apart, of `(model, context)`.
    fn calls_of(c: &[(&str, u64)]) -> Aggregate {
        let mut a = Aggregate::default();
        for (i, (m, ctx)) in c.iter().enumerate() {
            a.calls.push(call_rec(
                i + 1,
                1_767_225_600_000 + i as i64 * 1000,
                m,
                *ctx,
            ));
        }
        a
    }
    fn calls(c: &[u64]) -> Aggregate {
        calls_of(&c.iter().map(|x| ("m", *x)).collect::<Vec<_>>())
    }
    /// `before`, then a compaction in the next turn, then `after`.
    fn calls_with_compaction(before: &[u64], after: &[u64]) -> Aggregate {
        let mut a = calls(before);
        let turn = before.len() + 1;
        a.compactions.push(super::super::usage::CompactionRecord {
            at: Some("2026-01-01T00:10:00Z".into()),
            turn,
            trigger: "auto".into(),
            pre_tokens: before.last().copied().unwrap_or(0),
            post_tokens: 40_000,
            duration_ms: 1,
        });
        let compacted_at = crate::metrics::cost::parse_ts_ms("2026-01-01T00:10:00Z").unwrap();
        for (i, ctx) in after.iter().enumerate() {
            a.calls.push(call_rec(
                turn + i,
                compacted_at + 1000 * (i as i64 + 1),
                "m",
                *ctx,
            ));
        }
        a
    }

    #[test]
    fn ran_past_needs_a_later_call_without_a_compaction() {
        let t = 367_000;
        assert!(!ran_past(&calls(&[300_000, 360_000]), Some("m"), t));
        assert!(
            !ran_past(&calls(&[300_000, 370_000]), Some("m"), t),
            "at it, nothing after: due now"
        );
        assert!(ran_past(&calls(&[300_000, 370_000, 380_000]), Some("m"), t));
        assert!(
            ran_past(&calls(&[370_000, 120_000]), Some("m"), t),
            "a later call of any size proves it"
        );
        // a compaction between them: not past
        assert!(!ran_past(
            &calls_with_compaction(&[370_000], &[50_000, 60_000]),
            Some("m"),
            t
        ));
        // after the compaction it counts again
        assert!(ran_past(
            &calls_with_compaction(&[370_000], &[370_000, 60_000]),
            Some("m"),
            t
        ));
        // another model's calls do not count
        assert!(!ran_past(
            &calls_of(&[("other", 370_000), ("other", 380_000)]),
            Some("m"),
            t
        ));
    }

    #[test]
    fn fixture_view() {
        let v = view(&agg("session-a"), None, None, None);
        assert_eq!(v.prefix, 60_582);
        assert_eq!(v.size, 396_365);
        assert_eq!(v.window, 1_000_000);
        assert!(!v.window_exact);
        assert_eq!(v.history.len(), 10);
        assert_eq!(v.history[0], 78_509);
        assert!(v.compactions.is_empty());
        assert!(v.compactions_heuristic, "2.1.247 predates compact_boundary");
        assert!(v.velocity.unwrap() > 0.0);
        assert_eq!(v.threshold, 967_000, "effective window − 13 000");
        assert!(!v.threshold_learned);
        let n = v.turns_until_compaction().unwrap();
        assert!(n > 0.0 && n < 50.0, "{n}");
        assert!((v.ratio() - 0.396).abs() < 0.001);
        assert_eq!(v.messages(), 396_365 - 60_582);
    }

    #[test]
    fn overrides_and_learned_threshold() {
        let v = view(
            &agg("session-a"),
            Some(200_000),
            Some(134_000),
            Some(185_000),
        );
        assert_eq!(v.window, 200_000);
        assert!(v.window_exact);
        assert_eq!(v.size, 134_000);
        assert_eq!(v.threshold, 185_000);
        assert!(v.threshold_learned);
        let v = view(&agg("session-a"), Some(200_000), None, None);
        assert_eq!(
            v.threshold, 167_000,
            "200 k − the 20 k output reserve − 13 k"
        );
        for m in [
            "claude-haiku-4-5-20251001",
            "claude-3-5-haiku-20241022",
            "claude-opus-4-20250514",
            "claude-sonnet-4-20250514",
            "claude-opus-4-1-20250805",
            "claude-opus-4-5-20251101",
            "claude-sonnet-4-5",
            "us.anthropic.claude-sonnet-4-20250514-v1:0",
            "claude-code-proxy/claude-sonnet-4-5",
        ] {
            assert_eq!(default_window(Some(m)), 200_000, "{m}");
        }
        for m in [
            "claude-haiku-5-5",
            "claude-opus-5",
            "claude-opus-5-6",
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-opus-4-6:beta",
            "anthropic/claude-sonnet-4.6:nitro",
            "claude-sonnet-5-6",
            "claude-fable-5-2",
            "claude-fable-5-3-20270101",
            "my-proxy",
        ] {
            assert_eq!(default_window(Some(m)), 1_000_000, "{m}");
        }
        assert_eq!(default_window(None), 1_000_000);
    }

    #[test]
    fn exact_compaction_on_fixture_b_and_no_fake_one_from_error_lines() {
        let a = agg("session-b");
        let v = view(&a, None, None, None);
        assert!(!v.compactions_heuristic);
        assert_eq!(v.compactions.len(), 1);
        let c = &v.compactions[0];
        assert_eq!((c.before, c.after), (567_672, 230_014));
        assert_eq!(c.trigger, "auto");
        assert_eq!(c.duration_ms, Some(80_690));
        assert_eq!(v.threshold, 567_672, "learned from the observed compaction");
        // The two API-error lines carry zero usage; they are not calls, so
        // no drop is invented from them.
        assert!(v.history.iter().all(|&h| h > 0));
    }

    #[test]
    fn compaction_detected_but_not_learned_on_old_transcripts() {
        let mut a = Aggregate::default();
        let mk = |id: &str, ctx: u64| -> Vec<Line> {
            vec![
                Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","version":"2.1.247","message":{"role":"user","content":"go"}}"#).unwrap(),
                Line::parse(&format!(
                    r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{{"id":"{id}","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":{ctx},"output_tokens":1}}}}}}"#
                ))
                .unwrap(),
            ]
        };
        for (i, ctx) in [100_000u64, 150_000, 200_000, 60_000, 90_000]
            .iter()
            .enumerate()
        {
            for l in mk(&format!("m{i}"), *ctx) {
                a.push(&l);
            }
        }
        let v = view(&a, None, None, None);
        assert!(v.compactions_heuristic);
        assert_eq!(v.compactions.len(), 1);
        assert_eq!(
            v.compactions[0],
            Compaction {
                turn: 4,
                before: 200_000,
                after: 60_000,
                trigger: String::new(),
                duration_ms: None,
            }
        );
        // An inferred drop has no trigger: it may be a /compact, so it does
        // not say where Claude Code compacts on its own (#95).
        assert_eq!(v.threshold, 967_000, "the model's window, not the drop");
        assert!(!v.threshold_learned);
        // Velocity ignores the compaction step: deltas 50k, 50k, 30k.
        assert!(
            v.velocity.unwrap() > 30_000.0 && v.velocity.unwrap() < 50_000.0,
            "{:?}",
            v.velocity
        );
        assert_eq!(v.size, 90_000);
        // The same drop on a 2.1.263+ transcript without a compact_boundary
        // is not a compaction (an error line or a /clear, not a compaction).
        let mut b = Aggregate::default();
        for (i, ctx) in [200_000u64, 60_000].iter().enumerate() {
            for l in mk(&format!("n{i}"), *ctx) {
                let l = match l {
                    Line::User(mut u) => {
                        u.version = Some("2.1.270".into());
                        Line::User(u)
                    }
                    other => other,
                };
                b.push(&l);
            }
        }
        let v = view(&b, None, None, None);
        assert!(!v.compactions_heuristic);
        assert!(v.compactions.is_empty());
    }

    /// A `user` line and an API response on a 2.1.247 transcript (before
    /// `compact_boundary`), for the fallback's cases.
    fn old_user(text: &str) -> Line {
        Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:00:00Z","version":"2.1.247","message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(text).unwrap()
        ))
        .unwrap()
    }
    fn old_call(id: &str, model: &str, ctx: u64) -> Line {
        Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{{"id":"{id}","model":"{model}","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":{ctx},"output_tokens":1}}}}}}"#
        ))
        .unwrap()
    }
    fn old_summary() -> Line {
        old_user(&format!(
            "{} The conversation is summarized below:",
            compaction::SUMMARY_PREAMBLE
        ))
    }

    #[test]
    fn small_drop_with_a_summary_counts_and_a_model_switch_does_not() {
        let mut a = Aggregate::default();
        let lines = [
            old_user("go"),
            old_call("c1", "claude-opus-5", 100_000),
            old_user("more"),
            old_call("c2", "claude-opus-5", 150_000),
            // Autocompact fired inside turn 2: the summary, then a call 27 %
            // smaller — under the ratio, a compaction all the same.
            old_summary(),
            old_call("c3", "claude-opus-5", 109_500),
            // /model: another model measured the same conversation 13 %
            // smaller. Not a compaction.
            old_user("<command-name>/model</command-name>"),
            old_user("on"),
            old_call("c4", "claude-sonnet-5", 95_000),
            old_user("grow"),
            old_call("c5", "claude-sonnet-5", 130_000),
            // An unmarked 40 % drop on the same model: inferred.
            old_user("x"),
            old_call("c6", "claude-sonnet-5", 78_000),
            // An unmarked 27 % drop: a handover or a re-measure, not one.
            old_user("y"),
            old_call("c7", "claude-sonnet-5", 57_000),
            // /compact by hand: the drop after it is one, at 12 %.
            old_user("<command-name>/compact</command-name>"),
            old_user("z"),
            old_call("c8", "claude-sonnet-5", 50_000),
        ];
        for l in &lines {
            a.push(l);
        }
        let v = view(&a, None, None, None);
        assert!(v.compactions_heuristic);
        let steps: Vec<(usize, u64, u64)> = v
            .compactions
            .iter()
            .map(|c| (c.turn, c.before, c.after))
            .collect();
        assert_eq!(
            steps,
            vec![
                (2, 150_000, 109_500),
                (5, 130_000, 78_000),
                (7, 57_000, 50_000)
            ]
        );
        assert!(v
            .compactions
            .iter()
            .all(|c| c.trigger.is_empty() && c.duration_ms.is_none()));
        assert_eq!(v.threshold, 967_000, "inferred drops teach no threshold");
        assert!(!v.threshold_learned);
    }

    #[test]
    fn velocity_skips_the_turn_a_marked_compaction_landed_in() {
        // Per turn, turn 2 is a 9.5 % shrink; the EMA must not read it.
        let mut a = Aggregate::default();
        for l in [
            old_user("go"),
            old_call("c1", "claude-opus-5", 100_000),
            old_user("more"),
            old_call("c2", "claude-opus-5", 150_000),
            old_summary(),
            old_call("c3", "claude-opus-5", 109_500),
            old_user("next"),
            old_call("c4", "claude-opus-5", 120_000),
        ] {
            a.push(&l);
        }
        let v = view(&a, None, None, None);
        assert_eq!(v.compactions.len(), 1);
        assert_eq!(v.velocity, Some(10_500.0), "the one clean step, turn 2 → 3");
    }

    #[test]
    fn the_fallback_read_on_the_fixtures() {
        let pairs = |cs: &[Compaction]| cs.iter().map(|c| (c.before, c.after)).collect::<Vec<_>>();
        // B (2.1.270, exact): the fallback agrees with the record — the 73 %
        // drop after the summary is the compaction; the opus → sonnet switch
        // one call later, which re-measured the window 30 % smaller, is not.
        assert_eq!(
            pairs(&inferred_compactions(&agg("session-b"))),
            vec![(720_842, 193_094)]
        );
        // D (2.1.269): a /model that kept the model id re-measured
        // 266 718 → 140 778 (−47 %). Not a compaction.
        assert!(inferred_compactions(&agg("session-d")).is_empty());
        // A (2.1.247) only grows.
        assert!(inferred_compactions(&agg("session-a")).is_empty());
        // C (2.1.258, so the fallback is what the view shows): the seam where
        // the composer spliced another session's segment — 171 488 → 60 070
        // inside one turn, same model, nothing between — reads as an
        // inferred compaction; a transcript of that version cannot say
        // otherwise, and neither could the person.
        let c = view(&agg("session-c"), None, None, None);
        assert!(c.compactions_heuristic);
        assert_eq!(pairs(&c.compactions), vec![(171_488, 60_070)]);
        // ... and not a threshold: the seam is no auto-compaction (#95).
        assert_eq!(c.threshold, 967_000);
        assert!(!c.threshold_learned);
    }

    #[test]
    fn no_velocity_when_shrinking_or_single_turn() {
        // One turn, one call: no delta yet — `None`, never a computed zero.
        let mut a = Aggregate::default();
        a.push(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{"id":"x","model":"m","content":[],"usage":{"input_tokens":10}}}"#).unwrap());
        let v = view(&a, None, None, None);
        assert_eq!(v.velocity, None);
        assert_eq!(v.turns_until_compaction(), None);
        // Two turns, the second smaller: a sample, and it says shrinking.
        a.push(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:02Z","promptSource":"typed","message":{"role":"user","content":"more"}}"#).unwrap());
        a.push(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"y","model":"m","content":[],"usage":{"input_tokens":8}}}"#).unwrap());
        let v = view(&a, None, None, None);
        assert_eq!(v.velocity, Some(-2.0));
        assert_eq!(v.turns_until_compaction(), None);
    }
}

// ------------------------------------------------------------ autocompact

/// A window size as Claude Code reads it from `--autocompact`,
/// `/autocompact` and the settings files: a number of tokens, or `auto`
/// (the default for the model).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Tokens(u64),
    Auto,
}

/// A number with an optional `k` / `M` suffix (`1.5M` too); `None` for
/// anything else.
fn suffixed(raw: &str) -> Option<(f64, bool)> {
    let lower = raw.to_ascii_lowercase();
    let (num, mult) = if let Some(n) = lower.strip_suffix('k') {
        (n, 1_000.0)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1_000_000.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let n: f64 = num.trim().parse().ok()?;
    (n.is_finite() && n > 0.0).then_some((n * mult, mult > 1.0))
}

/// The flag and the command: a plain count, a `k` / `M` suffix, or a bare
/// 100–1000 meaning thousands; `auto`. Below the 100K minimum it is
/// ignored (the documented minimum; what Claude Code does with it is not
/// documented).
pub fn parse_size(raw: &str) -> Option<Size> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("auto") {
        return Some(Size::Auto);
    }
    let (n, suffix) = suffixed(raw)?;
    let n = if !suffix && (100.0..=1000.0).contains(&n) {
        n * 1_000.0
    } else {
        n
    };
    let n = n.round() as u64;
    (n >= autocompact::MIN_WINDOW).then_some(Size::Tokens(n))
}

/// `CLAUDE_CODE_AUTO_COMPACT_WINDOW`: a number of tokens (`200` is 200
/// tokens), with `k` / `M` from 2.1.304. Below 100K Claude Code "treats it
/// as the 100k minimum"; anything else (`auto` too) it ignores, and the
/// next source applies.
pub fn parse_env_window(raw: &str, version: Option<&str>) -> Option<u64> {
    let raw = raw.trim();
    let (n, suffix) = suffixed(raw)?;
    if suffix && !autocompact::ENV_SUFFIX_SINCE.at_most(version) {
        return None;
    }
    if !suffix && raw.contains(['.', 'e', 'E']) {
        return None;
    }
    Some((n.round() as u64).max(autocompact::MIN_WINDOW))
}

/// A settings file's value: a number of at least 100K, or `"auto"`.
fn settings_size(v: &serde_json::Value) -> Option<Size> {
    match v {
        serde_json::Value::String(s) if s.trim().eq_ignore_ascii_case("auto") => Some(Size::Auto),
        _ => v
            .as_u64()
            .filter(|n| *n >= autocompact::MIN_WINDOW)
            .map(Size::Tokens),
    }
}

/// A model id as `modelSettings` compares it: lowercase, without a
/// provider's prefix, a date, `[1m]` or another word after the version
/// (measured on Claude Code 2.1.358). An id without `claude-` stays whole.
fn canonical_model(id: &str) -> String {
    let id = id.trim().to_ascii_lowercase();
    let Some(i) = id.find("claude-") else {
        return id;
    };
    let is_number = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let mut kept: Vec<&str> = vec!["claude"];
    let (mut family, mut version) = (false, false);
    for part in id[i + "claude-".len()..].split(['-', '.', '[', ':', '@']) {
        let number = is_number(part);
        if (number && part.len() >= 4) || (!number && family && version) {
            break;
        }
        family |= !number;
        version |= number;
        kept.push(part);
    }
    kept.join("-")
}

/// The model an alias key (`opus`, `opus[1m]`) stands for on Claude Code `version`.
fn alias_model(key: &str, version: Option<&str>) -> Option<&'static str> {
    let key = key.trim().to_ascii_lowercase();
    let key = key.strip_suffix("[1m]").unwrap_or(&key);
    let mut rows = autocompact::ALIASES.iter().filter(|(a, ..)| *a == key);
    rows.find(|(_, since, _)| since.at_most(version))
        .map(|(.., model)| *model)
}

/// Where a configured auto-compact window came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSource {
    Env,
    Flag,
    ModelSettings,
    Settings,
}

impl WindowSource {
    pub fn label(self) -> &'static str {
        match self {
            WindowSource::Env => "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
            WindowSource::Flag => "--autocompact",
            WindowSource::ModelSettings => "modelSettings",
            WindowSource::Settings => "autoCompactWindow",
        }
    }
}

/// Where the auto-compact threshold came from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThresholdSource {
    /// An auto-compaction in this transcript, or the PreCompact hook with
    /// `trigger: auto`.
    Learned,
    /// Claude Code's own `autoCompactThreshold`, from the pane's spool.
    Reported,
    /// A window the person set.
    Configured(WindowSource),
    /// `auto` at 400K: an estimate (the account, a raised window or a
    /// resumed session can change it).
    Auto,
    /// `auto`, but the session ran past it without compacting: 1M, an
    /// estimate too.
    AutoRaised,
    /// The model's own window.
    #[default]
    ModelWindow,
}

impl ThresholdSource {
    /// The figure is cctop's guess at Claude Code's default: printed `≈`.
    pub fn is_estimate(self) -> bool {
        matches!(self, ThresholdSource::Auto | ThresholdSource::AutoRaised)
    }

    /// For the TUI panel; empty for the model's own window.
    pub fn label(self) -> &'static str {
        match self {
            ThresholdSource::Learned => "learned",
            ThresholdSource::Reported => "per Claude Code",
            ThresholdSource::Configured(s) => s.label(),
            ThresholdSource::Auto => "auto, estimate",
            ThresholdSource::AutoRaised => "ran past 400k, estimate",
            ThresholdSource::ModelWindow => "",
        }
    }
}

/// The auto-compact window in force and where it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoWindow {
    pub window: u64,
    pub source: ThresholdSource,
}

impl AutoWindow {
    /// `window − 20 000 − 13 000`, before a pct override.
    pub fn threshold(&self) -> u64 {
        autocompact::threshold(self.window)
    }
}

/// One settings file's windows: `modelSettings.<model>.autoCompactWindow`
/// by model key, and the top-level `autoCompactWindow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsWindows {
    pub by_model: Vec<(String, Size)>,
    pub all: Option<Size>,
}

/// The autocompact settings in force, from the settings files, the `claude`
/// process environment (`ps eww` / procfs) and its `--autocompact` flag.
/// The raw sources are kept; [`AutocompactConfig::window_for`] resolves them
/// for a model in Claude Code's order.
#[derive(Debug, Clone, PartialEq)]
pub struct AutocompactConfig {
    /// `DISABLE_AUTO_COMPACT`, `DISABLE_COMPACT` or `autoCompactEnabled: false`.
    pub disabled: bool,
    /// The raw `CLAUDE_CODE_AUTO_COMPACT_WINDOW` in force: the settings
    /// files' `env` blocks over the process environment.
    pub env_window: Option<String>,
    /// The raw value after `--autocompact`.
    pub flag_window: Option<String>,
    /// The settings files' windows, highest precedence first.
    pub settings: Vec<SettingsWindows>,
    /// `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`: fire at this share of the window
    /// (never above window − 13 000). From 2.1.337, when the window itself
    /// came from a Claude Code experiment, the share is taken of the model's
    /// own effective window instead (`compactAtMost`); cctop cannot see that
    /// source and reads the share of the window in force.
    pub pct_override: Option<f64>,
    /// Where the overrides came from, as the panel prints it: `env`,
    /// `flag`, `settings`, or `default`.
    pub source: &'static str,
}

impl Default for AutocompactConfig {
    fn default() -> Self {
        AutocompactConfig {
            disabled: false,
            env_window: None,
            flag_window: None,
            settings: Vec::new(),
            pct_override: None,
            source: "default",
        }
    }
}

impl AutocompactConfig {
    /// `settings` highest precedence first (`settings.local.json`, the
    /// project's `settings.json`, the user's). The process environment
    /// `env` applies first, then the files' `env` blocks lowest first, so a
    /// file's variable wins as in Claude Code; `flag` is the value after
    /// `--autocompact`.
    pub fn from_sources(
        settings: &[&serde_json::Value],
        env: &std::collections::BTreeMap<String, String>,
        flag: Option<&str>,
    ) -> AutocompactConfig {
        let mut c = AutocompactConfig::default();
        let mut from_settings = false;
        // The file of highest precedence that sets it decides.
        let enabled = settings
            .iter()
            .find_map(|s| s.get("autoCompactEnabled")?.as_bool());
        if enabled == Some(false) {
            c.disabled = true;
            from_settings = true;
        }
        for s in settings {
            let by_model: Vec<(String, Size)> = s
                .get("modelSettings")
                .and_then(|v| v.as_object())
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| {
                    let size = settings_size(v.get("autoCompactWindow")?)?;
                    Some((k.to_ascii_lowercase(), size))
                })
                .collect();
            let all = s.get("autoCompactWindow").and_then(settings_size);
            from_settings |= all.is_some() || !by_model.is_empty();
            c.settings.push(SettingsWindows { by_model, all });
        }
        // Claude Code copies the files' `env` blocks into its environment
        // at start, lowest first, over what it was started with.
        let mut merged = env.clone();
        for s in settings.iter().rev() {
            if let Some(e) = s.get("env").and_then(|v| v.as_object()) {
                for (k, v) in e {
                    // A number or a boolean counts as its text (measured on
                    // 2.1.358: `80` and `true` reach a child as such).
                    let text = match v {
                        serde_json::Value::String(s) => s.clone(),
                        // `3e5` as JavaScript writes it: `300000`.
                        serde_json::Value::Number(n) => match n.as_f64() {
                            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
                            _ => n.to_string(),
                        },
                        serde_json::Value::Bool(b) => b.to_string(),
                        _ => continue,
                    };
                    merged.insert(k.clone(), text);
                }
            }
        }
        let get = |k: &str| merged.get(k).cloned();
        let from_env = c.apply_env(&get);
        c.flag_window = flag.map(str::to_string);
        c.source = if from_env {
            "env"
        } else if c.flag_window.is_some() {
            "flag"
        } else if from_settings {
            "settings"
        } else {
            "default"
        };
        c
    }

    /// `true` when `get` set anything.
    fn apply_env(&mut self, get: &dyn Fn(&str) -> Option<String>) -> bool {
        let mut set = false;
        let truthy = |v: Option<String>| v.is_some_and(|v| !matches!(v.trim(), "" | "0" | "false"));
        if truthy(get("DISABLE_AUTO_COMPACT")) || truthy(get("DISABLE_COMPACT")) {
            self.disabled = true;
            set = true;
        }
        if let Some(w) = get("CLAUDE_CODE_AUTO_COMPACT_WINDOW") {
            self.env_window = Some(w);
            set = true;
        }
        if let Some(p) = get("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE").and_then(|v| v.trim().parse().ok())
        {
            self.pct_override = Some(p);
            set = true;
        }
        set
    }

    /// The auto-compact window for `model` on Claude Code `version`, in the
    /// order Claude Code's model page gives: the variable, `--autocompact`,
    /// then the settings files from the highest (in one file
    /// `modelSettings.<model>.autoCompactWindow` before the top-level
    /// `autoCompactWindow`), then the default. `auto` anywhere ends the
    /// search with the default; every window is capped at the model's.
    /// With autocompact off the window is the model's.
    pub fn window_for(
        &self,
        model: Option<&str>,
        model_window: u64,
        version: Option<&str>,
    ) -> AutoWindow {
        let model_own = AutoWindow {
            window: model_window,
            source: ThresholdSource::ModelWindow,
        };
        if self.disabled {
            return model_own;
        }
        let set = |w: u64, s: WindowSource| AutoWindow {
            window: w.min(model_window),
            source: ThresholdSource::Configured(s),
        };
        let default = || {
            let w = autocompact::auto_window(model, model_window, version);
            if w < model_window {
                AutoWindow {
                    window: w,
                    source: ThresholdSource::Auto,
                }
            } else {
                model_own
            }
        };
        let resolve = |size: Size, s: WindowSource| match size {
            Size::Tokens(w) => set(w, s),
            Size::Auto => default(),
        };
        if let Some(w) = self
            .env_window
            .as_deref()
            .and_then(|raw| parse_env_window(raw, version))
        {
            return set(w, WindowSource::Env);
        }
        if let Some(size) = self.flag_window.as_deref().and_then(parse_size) {
            return resolve(size, WindowSource::Flag);
        }
        let id = model.map(canonical_model);
        let model_settings = autocompact::MODEL_SETTINGS_SINCE.at_most(version);
        for file in &self.settings {
            let entry = id.as_deref().filter(|_| model_settings).and_then(|id| {
                // The canonical id itself wins; else the first key for it.
                let named = |k: &str| canonical_model(alias_model(k, version).unwrap_or(k)) == id;
                let mut keys = file.by_model.iter();
                keys.clone()
                    .find(|(k, _)| k == id)
                    .or_else(|| keys.find(|(k, _)| named(k)))
            });
            if let Some((_, size)) = entry {
                return resolve(*size, WindowSource::ModelSettings);
            }
            if let Some(size) = file.all {
                return resolve(size, WindowSource::Settings);
            }
        }
        default()
    }
}

/// Where Claude Code's footer turns to "Context low": `threshold − 20 000`.
pub fn autocompact_warn(threshold: u64) -> u64 {
    threshold.saturating_sub(autocompact::WARN_TOKENS)
}

/// The three bands of the context gauge and where they start, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bands {
    /// The window Claude Code reasons with: the auto-compact window less
    /// the 20 000 output reserve (980 000 on a 1M window, 380 000 on 400K,
    /// 180 000 on 200 k).
    pub effective_window: u64,
    /// Where autocompact fires: `effective − 13 000`, lowered by a pct override.
    pub threshold: u64,
    /// `threshold − 20 000`: the footer turns to "Context low".
    pub warn_at: u64,
    /// `window − 3 000`: requests are refused.
    pub block_at: u64,
    /// 80 % of the auto-compact window: a background summary starts.
    pub precompute_at: u64,
    /// Autocompact is off: the threshold will not fire.
    pub disabled: bool,
}

/// The bands for a model `window` and the auto-compact window `auto` in
/// force. Precompute arms at 80 % of the auto-compact window, not of the
/// model's: 80 % of 1M would never arm before a compaction at 367k, and
/// fixture T's at 375k was precomputed. (Not re-verifiable from the bundle
/// since 2.1.339, whose builds hold bytecode only.)
pub fn bands(window: u64, auto: AutoWindow, cfg: &AutocompactConfig) -> Bands {
    let effective = autocompact::effective_window(auto.window);
    let base = effective.saturating_sub(autocompact::BUFFER_TOKENS);
    let threshold = match cfg.pct_override {
        Some(p) if p > 0.0 => ((effective as f64 * p / 100.0).floor() as u64).min(base),
        _ => base,
    };
    Bands {
        effective_window: effective,
        threshold,
        warn_at: autocompact_warn(threshold),
        block_at: window.saturating_sub(autocompact::BLOCK_TOKENS),
        precompute_at: (auto.window as f64 * autocompact::PRECOMPUTE_RATIO) as u64,
        disabled: cfg.disabled,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Ok,
    /// Inside the 20 000-token band before the threshold.
    Warn,
    /// Past the threshold (autocompact imminent, or off and heading for the
    /// hard block).
    Blocked,
}

impl Bands {
    pub fn band(&self, size: u64) -> Band {
        if size >= self.threshold || size >= self.block_at {
            Band::Blocked
        } else if size >= self.warn_at {
            Band::Warn
        } else {
            Band::Ok
        }
    }

    /// The footer as Claude Code prints it: `N% until auto-compact`, or
    /// `Context low (N% remaining) · Run /compact to compact & continue` in
    /// the warn band; `N% context used` when the threshold will not fire.
    pub fn footer(&self, size: u64) -> String {
        let pct_used = (size * 100)
            .checked_div(self.effective_window)
            .map_or(0, |p| p.min(100));
        if self.disabled {
            return format!("{pct_used}% context used");
        }
        let remaining = self.threshold.saturating_sub(size);
        let pct_left = (remaining * 100)
            .checked_div(self.threshold)
            .map_or(0, |p| p.min(100));
        match self.band(size) {
            Band::Ok => format!("{pct_left}% until auto-compact"),
            Band::Warn => {
                format!("Context low ({pct_left}% remaining) · Run /compact to compact & continue")
            }
            Band::Blocked => {
                "Context low (0% remaining) · Run /compact to compact & continue".to_string()
            }
        }
    }

    pub fn precompute_armed(&self, size: u64) -> bool {
        !self.disabled && size >= self.precompute_at
    }
}

// -------------------------------------------------------------- anatomy

/// What the context is made of since the last boundary, in tokens: the
/// slices of the stacked bar. Derived from [`Residency`], which does the
/// per-call arithmetic; kept as a plain struct because the bar, the pane's
/// `Body.slices` and `docs/metrics.md` name these seven slices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Anatomy {
    /// The fixed prefix (system prompt, tools, skills, CLAUDE.md).
    pub prefix: u64,
    /// What the model wrote into tool inputs (chars / 4, capped per call at
    /// that call's real output less its thinking).
    pub tool_inputs: u64,
    /// Tool results still in context, reconciled step by step.
    pub tool_results: u64,
    /// Thinking retained from earlier calls (exact).
    pub thinking: u64,
    /// Harness reminders and injected files (attachments).
    pub harness: u64,
    /// The model's prose: `output − thinking − inputs` per call (exact).
    pub prose: u64,
    /// Prompts and everything the estimate cannot place.
    pub unattributed: u64,
    /// One of the slices rests on an estimate (chars / 4, attachment
    /// fallbacks, images).
    pub approx: bool,
}

impl Anatomy {
    /// Slices in bar order with their labels.
    pub fn slices(&self) -> [(&'static str, u64); 7] {
        [
            ("prefix", self.prefix),
            ("inputs", self.tool_inputs),
            ("results", self.tool_results),
            ("thinking", self.thinking),
            ("harness", self.harness),
            ("prose", self.prose),
            ("other", self.unattributed),
        ]
    }
}

impl From<&Residency> for Anatomy {
    fn from(r: &Residency) -> Anatomy {
        Anatomy {
            prefix: r.prefix,
            tool_inputs: r.tool_inputs,
            tool_results: r.results(),
            thinking: r.thinking,
            harness: r.source(Source::Harness),
            prose: r.prose,
            unattributed: r.other + r.source(Source::Prompts),
            approx: r.approx,
        }
    }
}

/// Why the current window starts where it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    /// `/clear` (or `continued-in`).
    Clear,
    /// `system/compact_boundary`.
    Compact,
    Microcompact,
    Resume,
    Fork,
    /// A ≥ 30 % drop with no marker (transcripts before 2.1.263).
    Heuristic,
    /// A smaller drop with no marker: content left the window (the corpus
    /// has a 27 % one — PRD context-residency §3.2 I).
    Shrink,
    /// The model changed and the same conversation re-measured smaller.
    ModelSwitch,
}

impl RefKind {
    pub fn label(self) -> &'static str {
        match self {
            RefKind::Clear => "/clear",
            RefKind::Compact => "compaction",
            RefKind::Microcompact => "microcompact",
            RefKind::Resume => "resume",
            RefKind::Fork => "fork",
            RefKind::Heuristic => "compaction (inferred)",
            RefKind::Shrink => "window shrank",
            RefKind::ModelSwitch => "model switch",
        }
    }

    fn from_boundary(k: &super::usage::BoundaryKind) -> RefKind {
        use super::usage::BoundaryKind as B;
        match k {
            B::Clear => RefKind::Clear,
            B::Compact => RefKind::Compact,
            B::Microcompact => RefKind::Microcompact,
            B::Resume => RefKind::Resume,
            B::Fork => RefKind::Fork,
        }
    }
}

/// Where the window's accounting starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    SessionStart,
    /// The index of the window's first call among the calls that carried a
    /// context (API-error lines excluded), and the Δcontext that opened it.
    Boundary {
        kind: RefKind,
        call: usize,
        delta: i64,
    },
}

/// A kind of injected content, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Whole-file reads: `Read`, and a Bash `cat` / `sed -n` / `head` /
    /// `tail` of exactly one path.
    Files,
    /// Bash output not tied to one file (builds, tests, greps, multi-file cats).
    BashOutput,
    McpResults,
    AgentReturns,
    Web,
    /// Grep, Glob, ToolSearch, an Edit's "file updated", everything else.
    OtherResults,
    /// What the person typed (and pasted images).
    Prompts,
    /// Reminders, listings and injected files (attachments).
    Harness,
}

impl Source {
    pub const ALL: [Source; 8] = [
        Source::Files,
        Source::BashOutput,
        Source::McpResults,
        Source::AgentReturns,
        Source::Web,
        Source::OtherResults,
        Source::Prompts,
        Source::Harness,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Files => "files",
            Source::BashOutput => "bash output",
            Source::McpResults => "mcp results",
            Source::AgentReturns => "agent returns",
            Source::Web => "web",
            Source::OtherResults => "other results",
            Source::Prompts => "prompts",
            Source::Harness => "harness",
        }
    }

    fn idx(self) -> usize {
        Source::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// One file's share of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    /// Read results in the window (the `files` source), reconciled.
    pub tokens: u64,
    /// Edit / Write input bytes the model wrote for this file (in `inputs`).
    pub written: u64,
    pub reads: usize,
}

/// Whether the prefix comes from the first call or from a `/context` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Estimated,
    /// Calibrated against the `/context` the person ran in this turn.
    Calibrated {
        turn: usize,
    },
}

/// What is in the window right now and what put it there — the per-call
/// model behind [`Anatomy`] (PRD context-residency §4).
///
/// Every estimate is reconciled per step against the exact growth that step
/// could have cost (`Δcontext − previous output_tokens`, FR-16), so the parts
/// never exceed the whole; `overflow_raw` says by how much they would have.
#[derive(Debug, Clone, PartialEq)]
pub struct Residency {
    pub size: u64,
    /// The first call's cached part, lowered to the context right after any
    /// boundary that lands below it (FR-20).
    pub prefix: u64,
    pub prefix_tightened: bool,
    pub since: Reference,
    /// API calls in the window, the in-flight last one included.
    pub calls_since: usize,
    /// Exact, from `thinking_tokens`; the in-flight call excluded.
    pub thinking: u64,
    /// The transcript's version writes `thinking_tokens` at all.
    pub thinking_known: bool,
    /// Tool-use bytes the model wrote (chars / 4), capped per call.
    pub tool_inputs: u64,
    /// `output − thinking − inputs` per call: exact.
    pub prose: u64,
    sources: [u64; 8],
    pub files: Vec<FileRow>,
    /// `size` less everything above: the compaction summary, reminders no
    /// attachment recorded, cache accounting.
    pub other: u64,
    /// What per-step reconciliation removed from the estimates.
    pub reconciled: u64,
    /// What the overflow would have been with no reconciliation at all.
    pub overflow_raw: u64,
    /// A model switch that did not shrink the window: kept, noted.
    pub model_switch_kept: Option<(String, String, i64)>,
    pub approx: bool,
    pub mode: Mode,
}

impl Residency {
    pub fn source(&self, s: Source) -> u64 {
        self.sources[s.idx()]
    }
    /// The six result kinds together.
    pub fn results(&self) -> u64 {
        Source::ALL[..6].iter().map(|s| self.source(*s)).sum()
    }
    /// Everything injected between calls: results, prompts, harness.
    pub fn injected(&self) -> u64 {
        self.sources.iter().sum()
    }
    pub fn messages(&self) -> u64 {
        self.size.saturating_sub(self.prefix)
    }
    /// Rows in display order: the eight sources, then thinking, inputs,
    /// prose, other. `(label, tokens, exact)`.
    pub fn rows(&self) -> Vec<(&'static str, u64, bool)> {
        let mut v: Vec<(&'static str, u64, bool)> = Source::ALL
            .iter()
            .map(|s| (s.label(), self.source(*s), false))
            .collect();
        v.push(("thinking", self.thinking, true));
        v.push(("tool inputs", self.tool_inputs, false));
        v.push(("prose", self.prose, true));
        v.push(("other", self.other, false));
        v
    }
}

fn source_of(c: &crate::tools::Call) -> Source {
    match c.name.as_str() {
        "Read" | "NotebookRead" => Source::Files,
        "Bash" if c.path.is_some() => Source::Files,
        "Bash" => Source::BashOutput,
        n if n.starts_with("mcp:") => Source::McpResults,
        "Agent" | "Task" => Source::AgentReturns,
        "WebFetch" | "WebSearch" => Source::Web,
        _ => Source::OtherResults,
    }
}

fn writes_file(c: &crate::tools::Call) -> bool {
    matches!(
        c.name.as_str(),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit"
    )
}

/// Attribute `size` tokens of context. `prefix_first` is the first call's
/// cached part ([`ContextView::prefix`]); `cwd` resolves the relative paths
/// a Bash reader names; `capture` is the `/context` table the person ran,
/// with the turn it ran in — its non-`Messages` categories are Claude Code's
/// own prefix and replace the first-call estimate (+33 % on the one ground
/// truth, PRD §3.2 G), unless a model switch since re-measured everything.
pub fn residency(
    agg: &Aggregate,
    tools: &crate::tools::Stats,
    prefix_first: u64,
    size: u64,
    cwd: Option<&std::path::Path>,
    capture: Option<(&crate::transcript::ContextCapture, usize)>,
) -> Residency {
    // API-error lines (`<synthetic>`, zero usage) are responses with no
    // context; a drop to 0 is not a boundary. `Reference::Boundary.call`
    // indexes this filtered list.
    let calls: Vec<&super::usage::CallRecord> =
        agg.calls.iter().filter(|c| c.context() > 0).collect();
    let mut r = Residency {
        size,
        prefix: prefix_first,
        prefix_tightened: false,
        since: Reference::SessionStart,
        calls_since: 0,
        thinking: 0,
        thinking_known: first_seen::THINKING_TOKENS.at_most(agg.version.as_deref()),
        tool_inputs: 0,
        prose: 0,
        sources: [0; 8],
        files: Vec::new(),
        other: size.saturating_sub(prefix_first),
        reconciled: 0,
        overflow_raw: 0,
        model_switch_kept: None,
        approx: false,
        mode: Mode::Estimated,
    };
    if calls.is_empty() {
        return r;
    }
    let n = calls.len();
    // Calls are chronological, so every "which call carried this" lookup is
    // a binary search: a call without a timestamp inherits its predecessor's
    // (the linear scans this replaced made a 6 000-call session's coach
    // replay thirty times slower).
    let times: Vec<i64> = {
        let mut last = i64::MIN;
        calls
            .iter()
            .map(|c| {
                if let Some(a) = c.at_ms {
                    last = last.max(a);
                }
                last
            })
            .collect()
    };
    // The first call at or after `ms`.
    let first_at_or_after = |ms: i64| -> Option<usize> {
        let k = times.partition_point(|&t| t < ms);
        (k < n).then_some(k)
    };
    // The last call at or before `ms` — never one before the first timestamp.
    let last_at_or_before = |ms: i64| -> Option<usize> {
        let k = times.partition_point(|&t| t <= ms).checked_sub(1)?;
        (times[k] != i64::MIN).then_some(k)
    };
    let mut first_call_of_turn: std::collections::HashMap<usize, usize> = Default::default();
    for (k, c) in calls.iter().enumerate() {
        first_call_of_turn.entry(c.turn).or_insert(k);
    }

    // An explicit boundary applies from the first call after its line.
    let explicit: Vec<(usize, RefKind)> = agg
        .boundaries
        .iter()
        .filter_map(|b| {
            let k = match b.at.as_deref().and_then(super::cost::parse_ts_ms) {
                Some(ms) => first_at_or_after(ms),
                None => (0..n).find(|&k| calls[k].turn >= b.turn),
            }?;
            Some((k, RefKind::from_boundary(&b.kind)))
        })
        .collect();

    // The reference: the last boundary of any kind (FR-17, FR-18). Within a
    // session the context never shrinks except by removal or re-measurement,
    // so any negative step is one.
    let mut start = 0usize;
    let mut prefix = prefix_first;
    if let Some((_, kind)) = explicit.iter().find(|(k, _)| *k == 0) {
        r.since = Reference::Boundary {
            kind: *kind,
            call: 0,
            delta: 0,
        };
    }
    let mut last_model: Option<&str> = None;
    for k in 0..n {
        let ctx = calls[k].context();
        let mdl = calls[k].model.as_str();
        let model_changed = last_model.is_some_and(|m| m != mdl);
        if k > 0 {
            let prev = calls[k - 1].context();
            let delta = ctx as i64 - prev as i64;
            let explicit_here = explicit.iter().find(|(i, _)| *i == k).map(|(_, kd)| *kd);
            let kind = if ctx < prev {
                Some(explicit_here.unwrap_or(if model_changed {
                    RefKind::ModelSwitch
                } else if (ctx as f64) < prev as f64 * (1.0 - COMPACTION_DROP_RATIO) {
                    RefKind::Heuristic
                } else {
                    RefKind::Shrink
                }))
            } else {
                explicit_here
            };
            if let Some(kind) = kind {
                start = k;
                r.since = Reference::Boundary {
                    kind,
                    call: k,
                    delta,
                };
                r.model_switch_kept = None;
                if ctx < prefix {
                    prefix = ctx;
                    r.prefix_tightened = true;
                }
            } else if model_changed {
                r.model_switch_kept =
                    Some((last_model.unwrap_or("").to_string(), mdl.to_string(), delta));
            }
        }
        if !mdl.is_empty() && mdl != "<synthetic>" {
            last_model = Some(mdl);
        }
    }
    // Calibration: the /context table's own prefix, when the person ran one
    // and no model switch since has re-measured the window (FR-14, decision 4).
    if let Some((cap, turn)) = capture {
        let switched_since = matches!(
            r.since,
            Reference::Boundary { kind: RefKind::ModelSwitch, call, .. } if calls[call].turn > turn
        );
        let cal: u64 = cap
            .categories
            .iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("Messages"))
            .map(|(_, t)| *t)
            .sum();
        if cal > 0 && !switched_since {
            // The running minimum still applies: a boundary below the table's
            // figure is the tighter bound.
            let floor = if r.prefix_tightened { prefix } else { u64::MAX };
            prefix = cal.min(floor);
            r.mode = Mode::Calibrated { turn };
        }
    }
    r.prefix = prefix;
    let m = n - start;
    r.calls_since = m;

    // Every estimate lands on a step: the growth from one call to the next.
    const NS: usize = 8;
    let mut inj: Vec<[u64; NS]> = vec![[0; NS]; m];
    let mut inputs_at: Vec<u64> = vec![0; m];
    // (step, path, tokens, is a read)
    let mut file_steps: Vec<(usize, String, u64, bool)> = Vec::new();
    let resolve = |p: &str| -> String {
        if std::path::Path::new(p).is_absolute() {
            p.to_string()
        } else {
            cwd.map(|c| c.join(p).to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string())
        }
    };
    // A result finished at `f` is in the context of the first call after it.
    let result_step = |f: i64| -> Option<usize> {
        let k = first_at_or_after(f)?;
        (k >= start).then(|| k - start)
    };
    // A tool_use started at `s` was written by the last call at or before it.
    let issue_step = |s: i64| -> Option<usize> {
        let k = last_at_or_before(s)?;
        (k >= start).then(|| k - start)
    };
    for c in &tools.calls {
        if let Some(step) = c.started_at.and_then(issue_step) {
            let tok = (c.input_chars / 4) as u64;
            inputs_at[step] += tok;
            if let (Some(p), true) = (&c.path, writes_file(c)) {
                file_steps.push((step, resolve(p), tok, false));
            }
        }
        // No result yet, or one that landed after the last call: not resident
        // (FR-12). A cleared result has `result_tokens_est == 0` already.
        if let Some(step) = c.finished_at.and_then(result_step) {
            let source = source_of(c);
            inj[step][source.idx()] += c.result_tokens_est;
            if let (Some(p), Source::Files) = (&c.path, source) {
                file_steps.push((step, resolve(p), c.result_tokens_est, true));
            }
        }
    }
    // A turn's prompt lands at the turn's first call. A turn that began before
    // the window lost its prompt to the boundary.
    let first_step_of_turn = |turn: usize| -> Option<usize> {
        let k = *first_call_of_turn.get(&turn)?;
        (k >= start).then(|| k - start)
    };
    for t in &agg.turns {
        if let Some(step) = first_step_of_turn(t.number) {
            inj[step][Source::Prompts.idx()] +=
                (t.prompt_chars / 4) as u64 + t.prompt_images as u64 * 1_500;
        }
    }
    // An attachment is in the context of the first call after it, like a tool
    // result — an attachment with no timestamp falls to its turn's first call.
    // Attachments before the window's start left with the boundary.
    for e in &agg.harness_events {
        let step = match e.at_ms {
            Some(ms) => result_step(ms),
            None => first_step_of_turn(e.turn),
        };
        if let Some(step) = step {
            inj[step][Source::Harness.idx()] += e.tokens;
            r.approx |= e.approx;
        }
    }
    // Reconcile each step against the exact room it had (FR-16). The first
    // step of the window measures from the prefix: the uncached first prompt
    // (FR-19), or everything the boundary left behind.
    let mut raw_injected = 0u64;
    let mut scale_at: Vec<f64> = vec![1.0; m];
    for s in 0..m {
        let k = start + s;
        let ctx = calls[k].context() as i64;
        let (d, out_prev) = if s == 0 {
            (ctx - prefix as i64, 0u64)
        } else {
            (
                ctx - calls[k - 1].context() as i64,
                calls[k - 1].usage.output,
            )
        };
        let budget = (d - out_prev as i64).max(0) as u64;
        let est: u64 = inj[s].iter().sum();
        raw_injected += est;
        if est > budget && est > 0 {
            let f = budget as f64 / est as f64;
            scale_at[s] = f;
            for v in inj[s].iter_mut() {
                *v = (*v as f64 * f) as u64;
            }
            r.reconciled += est - inj[s].iter().sum::<u64>();
        }
    }
    // The model's own output, exactly; the in-flight last call excluded — its
    // output is not in any context yet.
    for k in start..n.saturating_sub(1) {
        let u = &calls[k].usage;
        let think = u.thinking.min(u.output);
        let inputs = inputs_at[k - start].min(u.output - think);
        r.thinking += think;
        r.tool_inputs += inputs;
        r.prose += u.output - think - inputs;
    }
    for row in &inj {
        for (i, v) in row.iter().enumerate() {
            r.sources[i] += v;
        }
    }
    r.approx |= r.injected() > 0 || r.tool_inputs > 0;
    let mut files: std::collections::BTreeMap<String, FileRow> = Default::default();
    for (step, path, tok, is_read) in file_steps {
        let e = files.entry(path.clone()).or_insert_with(|| FileRow {
            path,
            tokens: 0,
            written: 0,
            reads: 0,
        });
        if is_read {
            e.tokens += (tok as f64 * scale_at[step]) as u64;
            e.reads += 1;
        } else {
            e.written += tok;
        }
    }
    let mut files: Vec<FileRow> = files.into_values().collect();
    files.sort_by(|a, b| {
        (b.tokens + b.written)
            .cmp(&(a.tokens + a.written))
            .then_with(|| a.path.cmp(&b.path))
    });
    r.files = files;
    let exact = prefix + r.thinking + r.tool_inputs + r.prose;
    r.overflow_raw = (exact + raw_injected).saturating_sub(size);
    let placed = exact + r.injected();
    if placed > size {
        // Cannot happen after per-step reconciliation unless `size` is an
        // override below the last call's context; scale the estimates, never
        // the exact parts.
        let room = size.saturating_sub(exact);
        let inj_total = r.injected();
        if inj_total > 0 {
            let f = room as f64 / inj_total as f64;
            for v in r.sources.iter_mut() {
                *v = (*v as f64 * f) as u64;
            }
        }
        r.other = 0;
    } else {
        r.other = size - placed;
    }
    r
}

#[cfg(test)]
mod band_tests {
    use super::tests::agg;
    use super::*;
    use std::collections::BTreeMap;

    fn env(k: &str, v: &str) -> BTreeMap<String, String> {
        BTreeMap::from([(k.to_string(), v.to_string())])
    }
    const OPUS: Option<&str> = Some("claude-opus-5-5");
    const NEW: Option<&str> = Some("2.1.353");
    fn thr(cfg: &AutocompactConfig) -> u64 {
        bands(1_000_000, cfg.window_for(OPUS, 1_000_000, NEW), cfg).threshold
    }

    #[test]
    fn bands_follow_claude_codes_arithmetic() {
        let cfg = AutocompactConfig::from_sources(&[], &BTreeMap::new(), None);
        assert_eq!(cfg.source, "default");
        let b = bands(1_000_000, cfg.window_for(None, 1_000_000, None), &cfg);
        assert_eq!(b.effective_window, 980_000);
        assert_eq!(b.threshold, 967_000);
        assert_eq!(b.warn_at, 947_000);
        assert_eq!(b.block_at, 997_000);
        assert_eq!(b.precompute_at, 800_000);
        assert_eq!(b.band(412_000), Band::Ok);
        assert_eq!(b.band(950_000), Band::Warn);
        assert_eq!(b.band(970_000), Band::Blocked);
        assert_eq!(b.footer(412_000), "57% until auto-compact");
        assert_eq!(
            b.footer(950_000),
            "Context low (1% remaining) · Run /compact to compact & continue"
        );
        assert!(!b.precompute_armed(412_000));
        assert!(b.precompute_armed(800_000));
        let b = bands(200_000, cfg.window_for(None, 200_000, None), &cfg);
        assert_eq!(b.effective_window, 180_000);
        assert_eq!(b.threshold, 167_000);
        assert_eq!(b.footer(134_000), "19% until auto-compact");
    }

    #[test]
    fn overrides_from_settings_and_env() {
        let settings = serde_json::json!({"autoCompactWindow": 400000, "env": {"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "50"}});
        let cfg = AutocompactConfig::from_sources(&[&settings], &BTreeMap::new(), None);
        assert_eq!(cfg.pct_override, Some(50.0));
        assert_eq!(cfg.source, "env");
        let aw = cfg.window_for(None, 1_000_000, None);
        assert_eq!(aw.window, 400_000);
        // A configured window loses the 20 000 output reserve like the
        // model's own (until #95 it was taken as the effective window).
        let b = bands(1_000_000, aw, &cfg);
        assert_eq!(b.effective_window, 380_000);
        assert_eq!(b.threshold, 190_000, "min(380k × 50 %, 380k − 13k)");
        let cfg = AutocompactConfig::from_sources(
            &[&serde_json::json!({})],
            &env("DISABLE_AUTO_COMPACT", "1"),
            None,
        );
        assert!(cfg.disabled);
        let b = bands(1_000_000, cfg.window_for(None, 1_000_000, None), &cfg);
        assert_eq!(b.footer(412_000), "42% context used");
        assert!(!b.precompute_armed(900_000));
        let cfg = AutocompactConfig::from_sources(
            &[&serde_json::json!({"autoCompactEnabled": false})],
            &BTreeMap::new(),
            None,
        );
        assert!(cfg.disabled);
        // The file of highest precedence that sets the key decides, as
        // Claude Code merges settings: a local `true` beats a user `false`.
        let on = serde_json::json!({"autoCompactEnabled": true});
        let off = serde_json::json!({"autoCompactEnabled": false});
        let none = serde_json::json!({});
        for (files, disabled) in [
            (vec![&on, &off], false),
            (vec![&none, &on, &off], false),
            (vec![&off, &on], true),
            (vec![&none, &off], true),
        ] {
            let cfg = AutocompactConfig::from_sources(&files, &BTreeMap::new(), None);
            assert_eq!(cfg.disabled, disabled, "{files:?}");
        }
    }

    #[test]
    fn sizes_parse_as_claude_code_reads_them() {
        assert_eq!(parse_size("400000"), Some(Size::Tokens(400_000)));
        assert_eq!(parse_size("500k"), Some(Size::Tokens(500_000)));
        assert_eq!(parse_size("500K"), Some(Size::Tokens(500_000)));
        assert_eq!(parse_size("1M"), Some(Size::Tokens(1_000_000)));
        assert_eq!(parse_size("1m"), Some(Size::Tokens(1_000_000)));
        assert_eq!(
            parse_size("200"),
            Some(Size::Tokens(200_000)),
            "bare 100–1000 = thousands"
        );
        assert_eq!(parse_size(" auto "), Some(Size::Auto));
        assert_eq!(parse_size("50000"), None, "below the 100K minimum");
        assert_eq!(parse_size("lots"), None);
        assert_eq!(parse_env_window("400000", NEW), Some(400_000));
        assert_eq!(
            parse_env_window("200", NEW),
            Some(100_000),
            "200 tokens: the 100k minimum"
        );
        assert_eq!(parse_env_window("500k", NEW), Some(500_000));
        assert_eq!(
            parse_env_window("500k", Some("2.1.303")),
            None,
            "no suffix before 2.1.304"
        );
        assert_eq!(parse_env_window("auto", NEW), None);
    }

    #[test]
    fn a_configured_window_loses_the_reserve_from_every_source() {
        let user =
            |v: serde_json::Value| AutocompactConfig::from_sources(&[&v], &BTreeMap::new(), None);
        for (w, want) in [("400000", 367_000), ("1000000", 967_000)] {
            let n: u64 = w.parse().unwrap();
            let cases = [
                (
                    "process env",
                    AutocompactConfig::from_sources(
                        &[],
                        &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", w),
                        None,
                    ),
                ),
                (
                    "settings env",
                    user(serde_json::json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": w}})),
                ),
                (
                    "flag",
                    AutocompactConfig::from_sources(&[], &BTreeMap::new(), Some(w)),
                ),
                (
                    "modelSettings",
                    user(
                        serde_json::json!({"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": n}}}),
                    ),
                ),
                (
                    "autoCompactWindow",
                    user(serde_json::json!({"autoCompactWindow": n})),
                ),
            ];
            for (name, cfg) in cases {
                assert_eq!(thr(&cfg), want, "{name} {w}");
                assert!(
                    !cfg.window_for(OPUS, 1_000_000, NEW).source.is_estimate(),
                    "{name}"
                );
            }
        }
        let b = bands(
            1_000_000,
            AutocompactConfig::default().window_for(OPUS, 1_000_000, NEW),
            &AutocompactConfig::default(),
        );
        assert_eq!(
            (b.effective_window, b.threshold, b.warn_at, b.precompute_at),
            (380_000, 367_000, 347_000, 320_000)
        );
        // Capped at the model's window, the reserve off the cap.
        let two_m = AutocompactConfig::from_sources(
            &[],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "2000000"),
            None,
        );
        assert_eq!(thr(&two_m), 967_000);
        let haiku = Some("claude-haiku-4-5-20251001");
        let cfg = AutocompactConfig::from_sources(
            &[],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"),
            None,
        );
        assert_eq!(
            bands(200_000, cfg.window_for(haiku, 200_000, NEW), &cfg).threshold,
            167_000
        );
    }

    #[test]
    fn sources_follow_the_documented_order() {
        let user = serde_json::json!({"autoCompactWindow": 300000,
            "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 500000}}});
        let src = |cfg: &AutocompactConfig| cfg.window_for(OPUS, 1_000_000, NEW);
        let configured = |s| ThresholdSource::Configured(s);
        // modelSettings over autoCompactWindow in one file
        let c = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), None);
        assert_eq!(
            src(&c),
            AutoWindow {
                window: 500_000,
                source: configured(WindowSource::ModelSettings)
            }
        );
        // the entry matches dated and [1m] ids, not another version
        assert_eq!(
            c.window_for(Some("claude-opus-5-5-20261201"), 1_000_000, NEW)
                .window,
            500_000
        );
        assert_eq!(
            c.window_for(Some("claude-opus-5-5[1m]"), 1_000_000, NEW)
                .window,
            500_000
        );
        assert_eq!(
            c.window_for(Some("us.anthropic.claude-opus-5-5"), 1_000_000, NEW)
                .window,
            500_000
        );
        assert_eq!(
            c.window_for(Some("claude-opus-5"), 1_000_000, NEW).window,
            300_000
        );
        // before 2.1.288 modelSettings is not read
        assert_eq!(
            c.window_for(OPUS, 1_000_000, Some("2.1.287")).window,
            300_000
        );
        // the flag over the settings, the variable over the flag
        let c = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), Some("600k"));
        assert_eq!(src(&c).source, configured(WindowSource::Flag));
        let c = AutocompactConfig::from_sources(
            &[&user],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"),
            Some("600k"),
        );
        assert_eq!(
            src(&c),
            AutoWindow {
                window: 400_000,
                source: configured(WindowSource::Env)
            }
        );
        // an unusable variable is ignored: the flag applies
        let c = AutocompactConfig::from_sources(
            &[&user],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "lots"),
            Some("600k"),
        );
        assert_eq!(src(&c).window, 600_000);
        // the highest file that sets either decides: a project's top-level
        // beats the user's modelSettings
        let project = serde_json::json!({"autoCompactWindow": 250000});
        let c = AutocompactConfig::from_sources(&[&project, &user], &BTreeMap::new(), None);
        assert_eq!(
            src(&c),
            AutoWindow {
                window: 250_000,
                source: configured(WindowSource::Settings)
            }
        );
        // "auto" in modelSettings is the default, not an absence
        let auto = serde_json::json!({"autoCompactWindow": 300000,
            "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": "auto"}}});
        let c = AutocompactConfig::from_sources(&[&auto], &BTreeMap::new(), None);
        assert_eq!(
            src(&c),
            AutoWindow {
                window: 400_000,
                source: ThresholdSource::Auto
            }
        );
        assert_eq!(
            c.window_for(OPUS, 1_000_000, Some("2.1.333")).source,
            ThresholdSource::ModelWindow
        );
        // "auto" on the flag ends the search the same way
        let c = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), Some("auto"));
        assert_eq!(src(&c).source, ThresholdSource::Auto);
        // nothing set
        assert_eq!(
            src(&AutocompactConfig::default()).source,
            ThresholdSource::Auto
        );
        // autocompact off: the model's window
        let off = AutocompactConfig::from_sources(&[], &env("DISABLE_AUTO_COMPACT", "1"), None);
        assert_eq!(src(&off).source, ThresholdSource::ModelWindow);
        assert_eq!(src(&off).window, 1_000_000);
    }

    #[test]
    fn the_settings_files_env_beats_the_process_env() {
        // Claude Code copies the settings' `env` blocks into its environment
        // at start, over what it was started with (2.1.353: process 400000,
        // settings 600000, `/autocompact` names 600k).
        let process = BTreeMap::from([
            (
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW".to_string(),
                "400000".to_string(),
            ),
            (
                "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE".to_string(),
                "80".to_string(),
            ),
        ]);
        let user = serde_json::json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "600000",
            "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "50"}});
        let c = AutocompactConfig::from_sources(&[&user], &process, None);
        assert_eq!(c.env_window.as_deref(), Some("600000"));
        assert_eq!(c.pct_override, Some(50.0));
        assert_eq!(c.window_for(OPUS, 1_000_000, NEW).window, 600_000);
        // a variable no file sets stays the process's
        let c = AutocompactConfig::from_sources(&[&serde_json::json!({"env": {}})], &process, None);
        assert_eq!(c.env_window.as_deref(), Some("400000"));
        // among the files the highest wins: settings.local.json over the user's
        let local = serde_json::json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "500000"}});
        let c = AutocompactConfig::from_sources(&[&local, &user], &process, None);
        assert_eq!(c.window_for(OPUS, 1_000_000, NEW).window, 500_000);
        assert_eq!(c.pct_override, Some(50.0), "the user's, over the process's");
    }

    fn synth(lines: Vec<serde_json::Value>) -> (Aggregate, crate::tools::Stats) {
        let parsed: Vec<crate::transcript::Line> = lines
            .into_iter()
            .map(crate::transcript::Line::from_value)
            .collect();
        (
            Aggregate::from_lines(&parsed),
            crate::tools::Stats::from_lines(&parsed),
        )
    }
    fn ts(sec: u32) -> String {
        format!("2026-01-01T00:{:02}:{:02}Z", sec / 60, sec % 60)
    }
    fn user(sec: u32, text: &str) -> serde_json::Value {
        serde_json::json!({"type":"user","timestamp":ts(sec),"message":{"role":"user","content":text}})
    }
    /// One API response; `ctx` is `(cache_read, uncached input)`, summed.
    fn call(
        sec: u32,
        id: &str,
        model: &str,
        ctx: (u64, u64),
        out: u64,
        think: u64,
        content: serde_json::Value,
    ) -> serde_json::Value {
        let (cache_read, input) = ctx;
        serde_json::json!({"type":"assistant","timestamp":ts(sec),"requestId":id,
            "message":{"id":id,"model":model,"content":content,
                "usage":{"input_tokens":input,"cache_read_input_tokens":cache_read,"cache_creation_input_tokens":0,
                         "output_tokens":out,"output_tokens_details":{"thinking_tokens":think}}}})
    }
    fn text() -> serde_json::Value {
        serde_json::json!([{"type":"text","text":"ok"}])
    }
    fn read(id: &str, path: &str) -> serde_json::Value {
        serde_json::json!([{"type":"tool_use","id":id,"name":"Read","input":{"file_path":path}}])
    }
    fn result(sec: u32, id: &str, chars: usize) -> serde_json::Value {
        serde_json::json!({"type":"user","timestamp":ts(sec),"message":{"role":"user",
            "content":[{"type":"tool_result","tool_use_id":id,"content":"x".repeat(chars)}]}})
    }
    fn placed(r: &Residency) -> u64 {
        r.prefix + r.thinking + r.tool_inputs + r.prose + r.injected() + r.other
    }

    #[test]
    fn residency_places_every_token_once_on_every_fixture() {
        for name in [
            "session-a",
            "session-b",
            "session-c",
            "session-d",
            "session-e",
        ] {
            let a = agg(name);
            let tools = crate::tools::Stats::from_lines(
                &crate::transcript::parse_file(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join(format!("fixtures/{name}.jsonl")),
                )
                .unwrap(),
            );
            let v = view(&a, None, None, None);
            let r = residency(&a, &tools, v.prefix, v.size, None, None);
            assert_eq!(placed(&r), v.size, "{name}: {r:?}");
            let an = Anatomy::from(&r);
            let sum: u64 = an.slices().iter().map(|(_, v)| v).sum();
            assert_eq!(sum, v.size, "{name}: the bar's slices are the same tokens");
            assert!(r.prefix <= v.prefix, "{name}: FR-20 only lowers the prefix");
            // Whatever would have overflowed was reconciled away (FR-16) —
            // guaranteed by construction while `other ≥ 0` — and it is small:
            // the fixtures' strings are capped (PRD §3.2 C), so results
            // undershoot; only a prompt or attachment estimate can overshoot
            // a step (fixture E: 664 tokens on 59 k, 1.1 %).
            assert!(
                r.reconciled >= r.overflow_raw,
                "{name}: reconciled {} < overflow_raw {}",
                r.reconciled,
                r.overflow_raw
            );
            assert!(
                r.overflow_raw * 50 < v.size,
                "{name}: overflow_raw {} is over 2 % of {}",
                r.overflow_raw,
                v.size
            );
        }
    }

    #[test]
    fn fixture_b_starts_at_its_compaction() {
        let a = agg("session-b");
        let tools = crate::tools::Stats::from_lines(
            &crate::transcript::parse_file(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl"),
            )
            .unwrap(),
        );
        let v = view(&a, None, None, None);
        let r = residency(&a, &tools, v.prefix, v.size, None, None);
        assert!(
            matches!(r.since, Reference::Boundary { .. }),
            "{:?}",
            r.since
        );
        assert!(r.calls_since < a.calls.len());
        assert!(r.thinking_known);
    }

    #[test]
    fn a_context_table_calibrates_the_prefix() {
        // Fixture D holds the corpus's one native /context capture: System
        // prompt 10.2 k + System tools 31.2 k + Skills 4.8 k = 46 200, against a
        // first-call estimate a third larger (PRD §3.2 G).
        let lines = crate::transcript::parse_file(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl"),
        )
        .unwrap();
        let a = Aggregate::from_lines(&lines);
        let tools = crate::tools::Stats::from_lines(&lines);
        let mut pfx = crate::prefix::Prefix::default();
        for l in &lines {
            pfx.push(l);
        }
        let cap = pfx
            .context_capture
            .as_ref()
            .expect("fixture D has the table");
        let turn = a
            .slash_commands
            .iter()
            .rev()
            .find(|(_, c)| c == "/context")
            .map(|(t, _)| *t)
            .unwrap_or(0);
        let v = view(&a, None, None, None);
        let r = residency(&a, &tools, v.prefix, v.size, None, Some((cap, turn)));
        assert_eq!(r.mode, Mode::Calibrated { turn });
        assert_eq!(r.prefix, 46_200, "{r:?}");
        assert!(v.prefix > 46_200, "the first call overstated: {}", v.prefix);
        assert_eq!(placed(&r), v.size);
        // Without the table the first call's figure stands.
        let e = residency(&a, &tools, v.prefix, v.size, None, None);
        assert_eq!(e.mode, Mode::Estimated);
        assert!(e.prefix >= 46_200);
    }

    #[test]
    fn the_first_prompt_is_reconciled_against_the_uncached_first_input() {
        // FR-19: 4 000 chars typed (≈ 1 000 tokens estimated) but the first
        // call's uncached input was 200 — the prompt row can claim 200.
        let (a, t) = synth(vec![
            user(0, &"p".repeat(4_000)),
            call(1, "r1", "m", (10_000, 200), 100, 0, text()),
            call(2, "r2", "m", (10_300, 0), 50, 0, text()),
        ]);
        let r = residency(&a, &t, 10_000, 10_300, None, None);
        assert_eq!(r.source(Source::Prompts), 200, "{r:?}");
        assert_eq!(r.reconciled, 800);
        assert_eq!(placed(&r), 10_300);
    }

    #[test]
    fn a_drop_under_the_heuristic_is_still_a_boundary_and_tightens_the_prefix() {
        // Corpus #104: 83 199 → 60 451 was 27.3 %, under the 30 % rule, and
        // 22 748 tokens left the window with nothing declared (FR-18); a
        // drop below the first call's cached part lowers the prefix (FR-20).
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m", (60_000, 2_000), 100, 0, text()),
            call(2, "r2", "m", (80_000, 0), 100, 0, text()),
            call(3, "r3", "m", (58_400, 0), 100, 0, text()),
            call(4, "r4", "m", (59_600, 0), 100, 0, text()),
        ]);
        let r = residency(&a, &t, 60_000, 59_600, None, None);
        assert_eq!(
            r.since,
            Reference::Boundary {
                kind: RefKind::Shrink,
                call: 2,
                delta: -21_600
            }
        );
        assert_eq!(r.prefix, 58_400);
        assert!(r.prefix_tightened);
        assert_eq!(r.calls_since, 2);
        assert_eq!(placed(&r), 59_600);
        // A ≥ 30 % drop keeps its old name.
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m", (60_000, 0), 100, 0, text()),
            call(2, "r2", "m", (80_000, 0), 100, 0, text()),
            call(3, "r3", "m", (40_000, 0), 100, 0, text()),
        ]);
        let r = residency(&a, &t, 60_000, 40_000, None, None);
        assert!(matches!(
            r.since,
            Reference::Boundary {
                kind: RefKind::Heuristic,
                ..
            }
        ));
    }

    #[test]
    fn a_shrinking_model_switch_resets_and_a_growing_one_is_only_noted() {
        // Decision 7. Observed: −28 700 on 219 708 at the opus → sonnet switch.
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m1", (10_000, 0), 100, 0, text()),
            call(2, "r2", "m1", (12_000, 0), 100, 0, text()),
            call(3, "r3", "m2", (11_000, 0), 100, 0, text()),
        ]);
        let r = residency(&a, &t, 10_000, 11_000, None, None);
        assert!(matches!(
            r.since,
            Reference::Boundary {
                kind: RefKind::ModelSwitch,
                call: 2,
                delta: -1_000
            }
        ));
        assert!(r.model_switch_kept.is_none());
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m1", (10_000, 0), 100, 0, text()),
            call(2, "r2", "m1", (12_000, 0), 100, 0, text()),
            call(3, "r3", "m2", (13_000, 0), 100, 0, text()),
        ]);
        let r = residency(&a, &t, 10_000, 13_000, None, None);
        assert_eq!(r.since, Reference::SessionStart);
        assert_eq!(
            r.model_switch_kept,
            Some(("m1".to_string(), "m2".to_string(), 1_000))
        );
    }

    #[test]
    fn an_estimate_over_its_step_is_reconciled_on_that_step() {
        // Corpus #60: a result whose chars / 4 claims more than the exact
        // room its step had (+42 % on one call). The excess comes off there.
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m", (10_000, 0), 100, 0, read("t1", "/p/a.rs")),
            result(2, "t1", 40_000), // ≈ 10 000 tokens claimed
            call(3, "r2", "m", (14_100, 0), 50, 0, text()), // room: 4 100 − 100 = 4 000
        ]);
        let r = residency(&a, &t, 10_000, 14_100, None, None);
        assert_eq!(r.source(Source::Files), 4_000, "{r:?}");
        assert_eq!(r.reconciled, 6_000);
        assert_eq!(r.overflow_raw, 6_000, "what it would have been");
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].path, "/p/a.rs");
        assert_eq!(r.files[0].tokens, 4_000);
        assert_eq!(r.files[0].reads, 1);
        assert_eq!(placed(&r), 14_100);
        assert_eq!(r.other, 0);
    }

    #[test]
    fn the_in_flight_call_and_a_trailing_result_are_not_resident() {
        // FR-12. The last call's output is in no context yet; a result that
        // landed after it neither.
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m", (10_000, 0), 100, 20, text()),
            call(2, "r2", "m", (10_100, 0), 800, 500, read("t1", "/p/a.rs")),
            result(3, "t1", 8_000),
        ]);
        let r = residency(&a, &t, 10_000, 10_100, None, None);
        assert_eq!(r.thinking, 20);
        assert_eq!(r.source(Source::Files), 0);
        assert!(r.files.is_empty());
        assert_eq!(placed(&r), 10_100);
    }

    #[test]
    fn prose_is_the_exact_remainder_of_output() {
        let cmd = "x".repeat(800); // 200 tokens of tool input
        let bash = serde_json::json!([{"type":"tool_use","id":"t1","name":"Bash","input":{"command":cmd}}]);
        let (a, t) = synth(vec![
            user(0, "go"),
            call(1, "r1", "m", (10_000, 0), 1_000, 300, bash),
            call(2, "r2", "m", (11_000, 0), 10, 0, text()),
        ]);
        let r = residency(&a, &t, 10_000, 11_000, None, None);
        assert_eq!(r.thinking, 300);
        assert_eq!(r.tool_inputs, 200);
        assert_eq!(r.prose, 500);
    }

    #[test]
    fn anatomy_slices_are_the_residency_in_bar_order() {
        let (a, t) = synth(vec![
            user(0, &"p".repeat(400)),
            call(1, "r1", "m", (10_000, 100), 100, 30, read("t1", "/p/a.rs")),
            result(2, "t1", 2_000),
            call(3, "r2", "m", (10_700, 0), 40, 0, text()),
        ]);
        let r = residency(&a, &t, 10_000, 10_700, None, None);
        let an = Anatomy::from(&r);
        assert_eq!(an.prefix, 10_000);
        assert_eq!(an.thinking, 30);
        assert_eq!(an.tool_results, r.source(Source::Files));
        assert_eq!(an.unattributed, r.other + r.source(Source::Prompts));
        assert_eq!(
            an.slices().map(|(l, _)| l),
            ["prefix", "inputs", "results", "thinking", "harness", "prose", "other"]
        );
    }

    /// The keys and models of `claude -p /context`, logged out, on 2.1.358
    /// (300K set under the key: whether the model's window became 300K).
    #[test]
    fn model_settings_keys_match_as_in_claude_code() {
        let window = |settings: serde_json::Value, model: &str, version: &str| {
            let s = serde_json::json!({ "modelSettings": settings });
            AutocompactConfig::from_sources(&[&s], &Default::default(), None)
                .window_for(Some(model), 1_000_000, Some(version))
                .window
        };
        let set = |n: u64| serde_json::json!({ "autoCompactWindow": n });
        let v = "2.1.358";
        for (key, model, is_match) in [
            ("claude-opus-5-5", "claude-opus-5-5", true),
            ("claude-opus-5-5[1m]", "claude-opus-5-5", true),
            ("claude-opus-5-5", "claude-opus-5-5[1m]", true),
            ("claude-opus-5-5-20260101", "claude-opus-5-5", true),
            ("claude-opus-5-5-20260101", "claude-opus-5-5-20260202", true),
            ("CLAUDE-OPUS-5-5", "claude-opus-5-5", true),
            ("us.anthropic.claude-opus-5-5-v1:0", "claude-opus-5-5", true),
            ("anthropic/claude-opus-5-5", "claude-opus-5-5", true),
            ("claude-opus-5-5-fast", "claude-opus-5-5", true),
            (" claude-opus-5-5 ", "claude-opus-5-5", true),
            ("claude-opus", "claude-opus-5-5", false),
            ("claude-opus-5", "claude-opus-5-5", false),
            ("claude-opus-5-5", "claude-opus-5", false),
            ("claude-opus-5", "claude-opus-5", true),
            ("opus", "claude-opus-5-5", false),
            ("opus", "claude-opus-5-6", true),
            ("Opus", "claude-opus-5-6", true),
            ("opus[1m]", "claude-opus-5-6", true),
            ("sonnet[1m]", "claude-sonnet-5-6", true),
            ("haiku", "claude-haiku-5-5", true),
            ("fable", "claude-fable-5-2", true),
            ("best", "claude-opus-5-6", true),
            ("best", "claude-fable-5-2", false),
            ("opusplan", "claude-sonnet-5-6", true),
            ("opusplan", "claude-opus-5-6", false),
            ("default", "claude-opus-5-6", false),
        ] {
            let got = window(serde_json::json!({ key: set(300_000) }), model, v);
            assert_eq!(got == 300_000, is_match, "{key} for {model}: {got}");
        }
        // The id itself before any other name for it.
        for other in ["opus", "claude-opus-5-6[1m]"] {
            let both = serde_json::json!({other: set(300_000), "claude-opus-5-6": set(500_000)});
            assert_eq!(window(both, "claude-opus-5-6", v), 500_000, "{other}");
        }
        // The alias meant the model before until 2.1.354.
        let opus = || serde_json::json!({ "opus": set(300_000) });
        assert_eq!(window(opus(), "claude-opus-5-5", "2.1.353"), 300_000);
        assert_eq!(window(opus(), "claude-opus-5-6", "2.1.354"), 300_000);
    }

    #[test]
    fn a_settings_env_number_or_boolean_counts_as_its_text() {
        let config = |env: serde_json::Value| {
            let s = serde_json::json!({ "env": env });
            AutocompactConfig::from_sources(&[&s], &Default::default(), None)
        };
        let c = config(serde_json::json!({"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": 80}));
        assert_eq!(c.pct_override, Some(80.0));
        let c = config(serde_json::json!({"CLAUDE_CODE_AUTO_COMPACT_WINDOW": 300000}));
        assert_eq!(c.env_window.as_deref(), Some("300000"));
        assert!(config(serde_json::json!({"DISABLE_AUTO_COMPACT": true})).disabled);
        assert!(!config(serde_json::json!({"DISABLE_AUTO_COMPACT": false})).disabled);
        assert!(!config(serde_json::json!({"DISABLE_AUTO_COMPACT": null})).disabled);
    }
}
