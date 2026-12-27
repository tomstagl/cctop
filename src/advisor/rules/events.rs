//! Rules keyed on Claude Code's own event lines: compaction boundaries,
//! permission prompts, long foreground calls, the rate-limit fit, hook
//! timings (A06, A09, A10, A13, A16).

use super::{count, percent, recent_turns, spoken};
use crate::advisor::{ActionKind, Advice, Rule, Saving, Urgency, Words, PLAIN};
use crate::harness_facts::autocompact;
use crate::ui::fmt;
use crate::ui::State;
use crate::worth::{Per, Worth};

pub fn all() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(PostCompaction),
        Box::new(PermissionWaits),
        Box::new(LongForeground),
        Box::new(RateLimitPacing),
        Box::new(HookOverhead),
    ]
}

/// A measured time that stands still; none of it is nothing to save.
fn time(ms: i64, per: Per) -> Worth {
    match ms {
        ..=0 => Worth::Nothing,
        ms => Worth::Time {
            ms,
            per,
            minutes: false,
        },
    }
}

/// A06 — a compaction happened (exact `compact_boundary`; inferred from the
/// drops between API calls before 2.1.263) and either the compacted context
/// is still within 20 k of the threshold, or it was the second one.
pub struct PostCompaction;
impl Rule for PostCompaction {
    fn id(&self) -> &'static str {
        "A06"
    }
    fn name(&self) -> &'static str {
        "Compaction keeps coming back"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "retrigger",
                tip: "Compact with a focus at the next stop",
                next: "Type */compact* and name what must stay.",
                why: [
                    "The last compaction left {after} tokens, close to the limit of {threshold}.",
                    "The chat is shortened again *within a few turns*, and detail is lost each time.",
                    "Naming a focus keeps what matters.",
                ],
                body: "After the last compaction {after} tokens were left, close to the {threshold} threshold, so it will compact again within a few turns{approx}. Each compaction spends output on a summary and loses detail Claude then re-reads. At the next clean stop, /compact with a focus keeps what matters; a hand-off note and /clear is cheaper still.",
                fix_prompt: None,
                foot: "goes away after a /compact or /clear",
                ..PLAIN
            },
            Words {
                variant: "",
                tip: "Compact with a focus at the next stop",
                next: "Type */compact* and name what must stay.",
                why: [
                    "This chat was shortened *{n} times*, last from {before} to {after} tokens.",
                    "Detail is lost each time, and Claude reads files again.",
                    "Naming a focus keeps what matters.",
                ],
                body: "This session compacted {n} times, the last from {before} to {after} tokens{approx}. Each compaction spends output on a summary and loses detail Claude then re-reads. At the next clean stop, /compact with a focus keeps what matters; two compactions usually cost more than a hand-off note and a fresh session.",
                fix_prompt: None,
                foot: "goes away after a /compact or /clear",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "post-compaction"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let v = state.context();
        let last = v.compactions.last()?;
        let retrigger = last.after + autocompact::WARN_TOKENS >= v.threshold;
        if v.compactions.len() < 2 && !retrigger {
            return None;
        }
        let approx = if v.compactions_heuristic { " ≈" } else { "" };
        let mut a = Advice::new("A06", "post-compaction", Urgency::Next);
        a.headline = if retrigger {
            format!(
                "Compaction will re-trigger: {} left after it, threshold {}{}{approx}",
                fmt::tokens(last.after),
                v.threshold_mark(),
                fmt::tokens(v.threshold)
            )
        } else {
            format!(
                "{} compactions this session ({} → {} last){approx}",
                v.compactions.len(),
                fmt::tokens(last.before),
                fmt::tokens(last.after)
            )
        };
        a.evidence = format!(
            "each one spends output on a summary and loses detail the model re-reads; ctx now {}",
            fmt::tokens(v.size)
        );
        a.action = "at the next clean stop: /compact <focus> while the cache is warm, or a hand-off note + /clear".into();
        a.action_text = "/compact ".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::Avoids;
        a.worth = Worth::Avoids;
        a.retires_on = "a /compact or /clear";
        a.mark = boundaries_and_compacts(state);
        if retrigger {
            a.variant = "retrigger";
        }
        a.hole("n", v.compactions.len().to_string());
        a.hole("before", fmt::tokens(last.before));
        a.hole("after", fmt::tokens(last.after));
        a.hole(
            "threshold",
            format!("{}{}", v.threshold_mark(), fmt::tokens(v.threshold)),
        );
        a.hole(
            "approx",
            if v.compactions_heuristic {
                " (inferred from the context drops)"
            } else {
                ""
            },
        );
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        boundaries_and_compacts(state) > fired.mark
    }
}

/// Clears, forks and manual `/compact`s so far.
fn boundaries_and_compacts(state: &State) -> u64 {
    let clears = state
        .agg
        .boundaries
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                crate::metrics::usage::BoundaryKind::Clear
                    | crate::metrics::usage::BoundaryKind::Fork
            )
        })
        .count();
    let compacts = state
        .agg
        .slash_commands
        .iter()
        .filter(|(_, c)| c.starts_with("/compact"))
        .count();
    (clears + compacts) as u64
}

/// A09 — one command shape approved ≥ 3 times, or > 2 min spent on
/// permission prompts; the rule text is Claude Code's own suggestion.
pub struct PermissionWaits;
impl Rule for PermissionWaits {
    fn id(&self) -> &'static str {
        "A09"
    }
    fn name(&self) -> &'static str {
        "Approving the same command"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Allow this command for good",
                next: "Add the rule to your settings.",
                why: [
                    "You approved {shape} {count}.",
                    "Claude waited *{wait}* in all.",
                    "With the rule {rule} it stops asking.",
                ],
                body: "Claude stopped and waited for you {count} on {shape}, {wait} in all. Allow it once in your settings and it stops asking. The rule: {rule}",
                fix_prompt: None,
                foot: "goes away when the rule appears in permissions.allow",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "permission-wait"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let s = &state.session;
        // With traces, a wait the classifier, a hook or a rule decided is
        // not one the person made: those are taken off. Every other ask
        // stays counted (no span joined yet, no measured wait, a denial with
        // no Post event), so never fewer than without traces.
        let traced = s.permission_records.iter().any(|r| r.source.is_some());
        let mut own = s.permission_asks.clone();
        let mut wait_ms = s.permission_wait_ms;
        let mut waits = s.permission_waits;
        for r in s.permission_records.iter().filter(|r| {
            r.source
                .as_deref()
                .is_some_and(|src| !crate::ui::state::is_person_source(src))
        }) {
            if let Some(a) = own.get_mut(&r.key) {
                a.count = a.count.saturating_sub(1);
            }
            wait_ms = (wait_ms - r.wait_ms).max(0);
            waits = waits.saturating_sub(1);
        }
        let (key, ask) = own
            .iter()
            .filter(|(k, _)| k.as_str() != "Bash" && k.as_str() != "tool")
            .max_by_key(|(_, a)| a.count)?;
        if ask.count < 3 && wait_ms <= 120_000 {
            return None;
        }
        if traced && ask.count == 0 {
            return None;
        }
        // The command's shape, never its arguments or an env assignment.
        let shape = match key.strip_prefix("Bash(") {
            Some(inner) => crate::tools::command_shape(inner.trim_end_matches(')')),
            None => super::ident(key),
        };
        // Claude Code's own suggestion, else the key's own words when its
        // shape kept them all; a key whose shape lost words gets no rule,
        // and neither does another tool: its bare name allows all of it
        // (every domain, every file), and the spool keeps no suggestion.
        let rule = match ask.rule.clone().filter(|r| r.contains('(')) {
            Some(r) => r,
            None => super::fallback_bash_rule(key)?,
        };
        if state.allow_rules.iter().any(|r| r == &rule) {
            return None;
        }
        let per_turn = wait_ms.max(0) as u64 / state.agg.human_turns().max(1) as u64;
        let per_turn_s = wait_ms as u64 / 1000 / state.agg.human_turns().max(1) as u64;
        let mut a = Advice::new("A09", "permission-wait", Urgency::Next);
        a.headline = format!(
            "You've approved {} {} times ({} waiting)",
            shape,
            ask.count,
            fmt::duration_ms(wait_ms)
        );
        a.evidence = format!(
            "{} permission prompts this session; the model idles while it waits",
            waits
        );
        // With traces (PRD 7): who decided every wait, so the card shows how
        // many were the person's own.
        if let Some((all, groups)) = state.permission_split() {
            let mut split: Vec<String> = groups.iter().map(|(g, n)| format!("{g} {n}")).collect();
            // Waits no span has joined (yet): not known, and counted as the
            // person's own above.
            let known: usize = groups.iter().map(|(_, n)| n).sum();
            if all > known {
                split.push(format!("not known {}", all - known));
            }
            a.evidence_rows.push(format!(
                "who decided the {}: {}",
                count(all, "permission wait", "permission waits"),
                split.join(" · ")
            ));
        }
        a.action = format!(
            "allow {rule} (permissions.allow in settings), or approve it once with 'always'"
        );
        a.hole("count", count(ask.count, "time", "times"));
        a.hole("shape", shape.clone());
        a.hole("wait", spoken(wait_ms));
        a.hole("rule", rule.clone());
        a.action_text = rule;
        a.action_kind = ActionKind::AllowRule;
        a.saving = Saving::Seconds(per_turn_s.max(1));
        a.worth = time(per_turn as i64, Per::Turn);
        a.retires_on = "the rule appearing in permissions.allow";
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.allow_rules.iter().any(|r| r == &fired.action_text)
    }
}

/// A10 — a foreground Bash call longer than 60 s in the last five turns
/// (calls Claude Code backgrounded itself do not count).
pub struct LongForeground;
impl Rule for LongForeground {
    fn id(&self) -> &'static str {
        "A10"
    }
    fn name(&self) -> &'static str {
        "A long command blocked the turn"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Run long commands in the background",
                next: "Ask for long commands in the background.",
                why: [
                    "{what} ran for *{duration}* in the foreground.",
                    "Claude waited and did nothing else.",
                    "In the background it keeps working and hears when the command ends.",
                ],
                body: "{what} ran in the foreground for {duration} and Claude waited for it. Builds and test suites that take more than a minute can run in the background: Claude keeps working and hears when they finish.",
                fix_prompt: Some("Run builds and test suites longer than a minute in the background and keep working meanwhile."),
                foot: "goes away when Claude backgrounds a command, or after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "long-foreground"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let now = state.clock_ms();
        let first_turn = recent_turns(state, 5).last().map(|t| t.number).unwrap_or(0);
        let (call, ms) = state
            .tools
            .calls
            .iter()
            .filter(|c| c.name == "Bash" && !c.background && c.turn >= first_turn)
            .map(|c| {
                (
                    c,
                    c.duration_ms
                        .map(|d| d as i64)
                        .or_else(|| c.started_at.map(|s| now - s))
                        .unwrap_or(0),
                )
            })
            .filter(|(_, d)| *d > 60_000)
            .max_by_key(|(_, d)| *d)?;
        // The command's shape, never its arguments; a bare `cd` says nothing.
        let shape = crate::tools::call_shape(call);
        let named = !shape.is_empty() && shape != "cd";
        let mut a = Advice::new("A10", "long-foreground", Urgency::Later);
        a.headline = format!(
            "{} blocked the turn for {}",
            if named {
                format!("`{shape}`")
            } else {
                "A shell command".to_string()
            },
            state.ages().long(ms)
        );
        a.evidence = "a foreground Bash call longer than a minute; Claude waited for it".into();
        a.action =
            "queue: 'run builds and test suites longer than a minute in the background'".into();
        a.action_text =
            "Run builds and test suites longer than a minute in the background and keep working meanwhile."
                .into();
        a.action_kind = ActionKind::Prompt;
        a.saving = Saving::Seconds((ms / 1000) as u64);
        a.worth = Worth::Time {
            ms,
            per: Per::Once,
            minutes: state.ages().minutes,
        };
        a.window_turns = 5;
        a.mark = background_calls(state);
        a.hole(
            "what",
            if !named {
                "A shell command".to_string()
            } else {
                format!("The command `{shape}`")
            },
        );
        a.hole("duration", state.ages().spoken(ms));
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        background_calls(state) > fired.mark
    }
}

fn background_calls(state: &State) -> u64 {
    state
        .tools
        .calls
        .iter()
        .filter(|c| c.name == "Bash" && c.background)
        .count() as u64
}

/// A13 — the 5 h limit is projected to run out before it resets. A limit
/// already hit is A47's (turn died), not a pacing matter.
pub struct RateLimitPacing;
impl Rule for RateLimitPacing {
    fn id(&self) -> &'static str {
        "A13"
    }
    fn name(&self) -> &'static str {
        "Usage limit runs out early"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Slow down before the 5-hour limit",
                next: "Type */model sonnet* for the easy parts.",
                why: [
                    "{used} of the 5-hour limit is used.",
                    "At this pace you reach it in *{left}*, {early} before it resets.",
                    "Sonnet roughly doubles the time left.",
                ],
                body: "{used} of the 5-hour limit is used. At this pace it runs out {early} before it resets, and the session stalls until then. Sonnet roughly doubles the time left and /effort medium shortens answers on top; switching the model rebuilds the cache once.",
                fix_prompt: None,
                foot: "goes away when you move to a cheaper model or effort",
                ..PLAIN
            },
            Words {
                variant: "cheap",
                tip: "Slow down before the 5-hour limit",
                next: "Type */effort medium*.",
                why: [
                    "{used} of the 5-hour limit is used.",
                    "At this pace you reach it in *{left}*, {early} before it resets.",
                    "/effort medium makes it last longer.",
                ],
                body: "{used} of the 5-hour limit is used. At this pace it runs out {early} before it resets, and the session stalls until then. /effort medium shortens answers; moving exploration to subagents, or pausing heavy work until the reset, also helps.",
                fix_prompt: None,
                foot: "goes away when you move to a cheaper model or effort",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "rate-limit"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let mut a = Advice::new("A13", "rate-limit", Urgency::Next);
        let model = state.model().unwrap_or("");
        let lever = if model.contains("sonnet") || model.contains("haiku") {
            ("/effort medium", "/effort medium trims output")
        } else {
            (
                "/model sonnet",
                "/model sonnet ≈ 2× the runway, /effort medium trims output",
            )
        };
        if state.rate_limit_hit().is_some() {
            return None; // A47 owns the hit itself
        }
        let l = state.limits.as_ref()?;
        let (ex, reset) = (l.exhaustion_ms?, l.five_hour_resets_at_ms?);
        if ex >= reset {
            return None;
        }
        a.headline = format!(
            "At this burn you hit the 5 h limit {} before it resets",
            fmt::duration_ms(reset - ex)
        );
        a.evidence = format!(
            "{:.0} % used, exhausted in {}{}",
            l.five_hour_pct,
            state.ages().long(ex - state.clock_ms()),
            if l.exhaustion_in_active_hours == Some(false) {
                " · past your usual hours"
            } else {
                ""
            }
        );
        a.action = format!(
            "{}; or move exploration to subagents and pause the heavy work until the reset",
            lever.1
        );
        a.action_text = lever.0.into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::Avoids;
        a.worth = Worth::Avoids;
        a.retires_on = "a cheaper model or effort";
        if lever.0 == "/model sonnet" {
            a.actions.push(crate::advisor::Action::new(
                ActionKind::Slash,
                "Put /effort medium in the box",
                "/effort medium",
            ));
        } else {
            a.variant = "cheap";
        }
        a.hole("used", percent(l.five_hour_pct));
        a.hole("early", spoken(reset - ex));
        a.hole("left", state.ages().spoken(ex - state.clock_ms()));
        a.mark = (crate::harness_facts::usage_weight::tier(model) * 10.0) as u64;
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        let tier =
            (crate::harness_facts::usage_weight::tier(state.model().unwrap_or("")) * 10.0) as u64;
        tier < fired.mark
    }
}

/// A16 — hook time > 10 % of turn time over the last five finished turns,
/// naming the slowest hook (`cctop hook` itself excluded).
pub struct HookOverhead;
impl Rule for HookOverhead {
    fn id(&self) -> &'static str {
        "A16"
    }
    fn name(&self) -> &'static str {
        "Hooks slow every turn"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Make the slowest hook asynchronous",
                next: "Make that hook asynchronous in your settings.",
                why: [
                    "Hooks add *{per_turn}* to every turn, {share} of its time.",
                    "The slowest is {hook}, {total} in all.",
                    "Asynchronous, it no longer holds up the turn.",
                ],
                body: "Hooks add {per_turn} to every turn, {share} of turn time over the last {turns}; the slowest is {hook}, {total} in all. Hooks run inside the turn: make that one asynchronous (\"async\": true) or narrow its matcher to the tools and paths it needs.",
                fix_prompt: None,
                foot: "goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "hook-overhead"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let turns: Vec<_> = state
            .agg
            .turns
            .iter()
            .filter(|t| t.duration_ms.is_some() && t.hook_runs > 0)
            .rev()
            .take(5)
            .collect();
        if turns.is_empty() {
            return None;
        }
        let hook: u64 = turns.iter().map(|t| t.hook_ms).sum();
        let total: u64 = turns.iter().filter_map(|t| t.duration_ms).sum();
        if total == 0 || (hook as f64) / (total as f64) <= 0.10 {
            return None;
        }
        // The slowest hook, cctop's own spool hook excluded, named by its
        // command's shape (argv0, one subcommand), never its arguments.
        let slowest = state
            .agg
            .hook_ms_by_command
            .iter()
            .filter(|(cmd, _)| !cmd.contains("cctop hook"))
            .max_by_key(|(_, ms)| **ms)
            .map(|(cmd, ms)| (crate::tools::command_shape(cmd), *ms))?;
        let per_turn = hook / turns.len() as u64;
        let mut a = Advice::new("A16", "hook-overhead", Urgency::Later);
        a.headline = format!(
            "Hooks add {} per turn ({:.0} % of turn time)",
            fmt::short_ms(per_turn),
            hook as f64 / total as f64 * 100.0
        );
        a.evidence = format!(
            "slowest: `{}` {} in total · {} hook runs over {} turns",
            slowest.0,
            fmt::short_ms(slowest.1),
            turns.iter().map(|t| t.hook_runs).sum::<usize>(),
            turns.len()
        );
        a.action = format!(
            "make `{}` async (\"async\": true) or narrow its matcher to the tools and paths it needs",
            slowest.0
        );
        a.action_text = "\"async\": true".into();
        a.action_kind = ActionKind::Setting;
        a.saving = Saving::Seconds((per_turn / 1000).max(1));
        a.worth = time(per_turn as i64, Per::Turn);
        a.window_turns = turns.len();
        a.hole("per_turn", fmt::short_ms(per_turn));
        a.hole("share", percent(hook as f64 / total as f64 * 100.0));
        a.hole("turns", count(turns.len(), "turn", "turns"));
        a.hole("hook", slowest.0.clone());
        a.hole("total", fmt::short_ms(slowest.1));
        Some(a)
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{prompt, response, tool};
    use super::super::witness;
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;
    use crate::ui::state::tests_support::fixture_state;

    #[test]
    fn a06_post_compaction_exact_boundary_and_retrigger() {
        // 2.1.270: only compact_boundary lines count, never a drop.
        assert!(
            PostCompaction.evaluate(&witness::a06_drop()).is_none(),
            "a drop is not a compaction on 2.1.270"
        );
        let mut s = witness::a06_retrigger();
        let a = PostCompaction.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline, "Compaction will re-trigger: 955k left after it, threshold 960k",
            "threshold learned from the observed compaction"
        );
        assert_eq!(a.action_text, "/compact ");
        assert_eq!(a.saving, Saving::Avoids);
        assert!(!PostCompaction.acted(&s, &a));
        // A /clear (continued-in) counts as acted.
        s.apply(&Line::parse(r#"{"type":"continued-in","timestamp":"2026-01-01T00:00:05Z","continuedInSessionId":"next"}"#).unwrap());
        assert!(PostCompaction.acted(&s, &a));
        // Two compactions that left plenty of room still fire (second time).
        let two = witness::a06_two();
        let a = PostCompaction.evaluate(&two).expect("fires");
        assert_eq!(a.headline, "2 compactions this session (960k → 230k last)");
        // Fixture B: one exact compaction (567k → 230k on 1M): quiet.
        let mut b = State::new(Pricing::bundled());
        for l in crate::transcript::parse_file(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl"),
        )
        .unwrap()
        {
            b.apply(&l);
        }
        assert!(PostCompaction.evaluate(&b).is_none());
        assert!(PostCompaction.evaluate(&fixture_state()).is_none());
    }

    #[test]
    fn a06_marks_an_estimated_threshold_as_the_other_surfaces_do() {
        // 2.1.353, Opus 5.5: a /compact at 420k leaves 360k, close to the
        // default ≈367k (a manual compaction teaches nothing), so it will
        // re-trigger. The threshold is cctop's estimate: ≈, as the
        // dashboard, coach and overview print it (#95).
        let line = |l: String| Line::parse(&l).unwrap();
        let call = |at: &str, id: &str, read: u64| {
            line(format!(
                r#"{{"type":"assistant","version":"2.1.353","timestamp":"2026-01-01T00:00:{at}Z","message":{{"id":"{id}","model":"claude-opus-5-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":5,"cache_read_input_tokens":{read},"output_tokens":10}}}}}}"#
            ))
        };
        let mut s = State::new(Pricing::bundled());
        s.apply(&call("01", "m1", 300_000));
        s.apply(&line(r#"{"type":"system","subtype":"compact_boundary","version":"2.1.353","timestamp":"2026-01-01T00:00:02Z","compactMetadata":{"trigger":"manual","preTokens":420000,"postTokens":360000,"durationMs":9000}}"#.into()));
        s.apply(&call("03", "m2", 360_000));
        assert!(s.context().threshold_estimate());
        let a = PostCompaction.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline,
            "Compaction will re-trigger: 360k left after it, threshold ≈367k"
        );
        assert!(a.holes.contains(&("threshold", "≈367k".to_string())));
    }

    #[test]
    fn a09_permission_waits_use_claude_codes_rule_and_never_bare_bash() {
        assert!(
            PermissionWaits.evaluate(&witness::a09_two()).is_none(),
            "two asks"
        );
        let mut s = witness::a09();
        let a = PermissionWaits.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "You've approved gh api 3 times (0:45 waiting)");
        // No traces (PRD 7 absent): no "who decided" row on the card.
        assert!(a.evidence_rows.iter().all(|r| !r.contains("who decided")));
        assert_eq!(
            a.action_text, "Bash(gh api:*)",
            "the suggestion the state carries, else the shape's own"
        );
        assert_eq!(a.action_kind, ActionKind::AllowRule);
        // The full words: the rule to copy, named in the body.
        assert_eq!(a.name, "Approving the same command");
        assert_eq!(
            a.body,
            "Claude stopped and waited for you 3 times on gh api, 45 seconds in all. Allow it once in your settings and it stops asking. The rule: Bash(gh api:*)"
        );
        let kinds: Vec<&str> = a.actions.iter().map(|x| x.kind.id()).collect();
        assert_eq!(kinds, ["allow_rule"]);
        assert_eq!(a.actions[0].payload, "Bash(gh api:*)");
        assert_eq!(a.fix_prompt, None);
        assert!(!PermissionWaits.acted(&s, &a));
        s.allow_rules.push("Bash(gh api:*)".into());
        assert!(PermissionWaits.acted(&s, &a));
        assert!(PermissionWaits.evaluate(&s).is_none(), "already allowed");
        // Without a suggestion the rule is built from the prefix; a bare
        // command never yields `Bash`.
        let mut t = State::new(Pricing::bundled());
        for _ in 0..3 {
            witness::permission_ask(&mut t, "cargo test --lib", None);
        }
        assert_eq!(
            PermissionWaits.evaluate(&t).unwrap().action_text,
            "Bash(cargo test:*)"
        );
        let mut bare = State::new(Pricing::bundled());
        for _ in 0..3 {
            bare.apply_hook(
                &crate::hooks::HookEvent::from_stdin(
                    0,
                    serde_json::json!({"hook_event_name":"PermissionRequest","tool_name":"Bash"}),
                )
                .unwrap(),
            );
        }
        bare.session.permission_wait_ms = 200_000;
        assert!(PermissionWaits.evaluate(&bare).is_none(), "never bare Bash");
        // The spool keeps no suggested rule content (#68): a WebFetch or
        // Read prompt has no rule narrower than the whole tool, so none.
        for tool in ["WebFetch", "Read"] {
            let mut other = State::new(Pricing::bundled());
            for _ in 0..3 {
                other.apply_hook(
                    &crate::hooks::HookEvent::from_stdin(
                        0,
                        serde_json::json!({"session_id":"s","hook_event_name":"PermissionRequest","tool_name":tool,
                            "permission_suggestions":[{"type":"addRules","rules":[{"toolName":tool,"ruleContent":"domain:x"}]}]}),
                    )
                    .unwrap(),
                );
            }
            other.session.permission_wait_ms = 200_000;
            assert!(
                PermissionWaits.evaluate(&other).is_none(),
                "never bare {tool}"
            );
        }
    }

    #[test]
    fn a10_long_foreground_skips_backgrounded_calls() {
        let mut s = witness::a10();
        let a = LongForeground.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "`cargo build` blocked the turn for 1:58");
        assert_eq!(a.saving, Saving::Seconds(118));
        assert_eq!(a.action_kind, ActionKind::Prompt);
        // Acted: a later background call.
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:02:00Z","message":{"id":"b2","model":"m","content":[{"type":"tool_use","id":"b2","name":"Bash","input":{"command":"cargo test","run_in_background":true}}],"usage":{"output_tokens":1}}}"#).unwrap());
        assert!(LongForeground.acted(&s, &a));
        // A call Claude Code backgrounded itself (timedOutAfterMs) never fires.
        let mut bg = State::new(Pricing::bundled());
        bg.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"id":"b1","model":"m","content":[{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"npm run build"}}],"usage":{"output_tokens":1}}}"#).unwrap());
        bg.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:03:00Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"b1","content":"moved to background"}]},"toolUseResult":{"stdout":"","stderr":"","interrupted":false,"timedOutAfterMs":120000,"backgroundTaskId":"b7"}}"#).unwrap());
        assert!(LongForeground.evaluate(&bg).is_none());
        let mut ok = State::new(Pricing::bundled());
        for l in tool("q", "2026-01-01T00:00:00Z", "Bash", "ls", 10) {
            ok.apply(&l);
        }
        assert!(LongForeground.evaluate(&ok).is_none());
    }

    #[test]
    fn a13_rate_limit_pacing_leaves_the_429_to_a47() {
        let mut s = witness::a13();
        let a = RateLimitPacing.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline,
            "At this burn you hit the 5 h limit 8:20 before it resets"
        );
        assert_eq!(a.action_text, "/model sonnet");
        // Two slash commands to fill: the model, then the effort.
        let acts: Vec<(&str, &str)> = a
            .actions
            .iter()
            .map(|x| (x.kind.id(), x.payload.as_str()))
            .collect();
        assert_eq!(
            acts,
            [("slash", "/model sonnet"), ("slash", "/effort medium")]
        );
        assert!(
            a.body.starts_with("80 % of the 5-hour limit is used."),
            "{}",
            a.body
        );
        assert!(
            a.action.starts_with("/model sonnet ≈ 2× the runway"),
            "{}",
            a.action
        );
        assert_eq!(a.urgency, Urgency::Next);
        // Acted: a cheaper model family took over.
        assert!(!RateLimitPacing.acted(&s, &a));
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"n","model":"claude-sonnet-5","content":[],"usage":{"input_tokens":10}}}"#).unwrap());
        assert!(RateLimitPacing.acted(&s, &a));
        s.limits.as_mut().unwrap().exhaustion_ms = Some(2_500_000);
        assert!(
            RateLimitPacing.evaluate(&s).is_none(),
            "fits before the reset"
        );
        // A 429 that landed is A47's: the pacing rule stays quiet.
        s.limits.as_mut().unwrap().exhaustion_ms = Some(1_500_000);
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:04Z","message":{"id":"e","model":"<synthetic>","content":[{"type":"text","text":"x"}],"usage":{"input_tokens":0}},"isApiErrorMessage":true,"error":"rate_limit","apiErrorStatus":429,"quotaLimits":{"rateLimitType":"five_hour","resetsAt":1789244400}}"#).unwrap());
        assert!(RateLimitPacing.evaluate(&s).is_none());
        assert!(crate::advisor::rules::outcome::TurnDied
            .evaluate(&s)
            .is_some());
    }

    #[test]
    fn a16_hook_overhead_names_the_slow_hook_and_ignores_cctop() {
        let s = witness::a16();
        let a = HookOverhead.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "Hooks add 1.4s per turn (18 % of turn time)");
        assert!(
            a.evidence.starts_with("slowest: `lint` 4.2s in total"),
            "{}",
            a.evidence
        );
        assert!(a.action.starts_with("make `lint` async"), "{}", a.action);
        assert!(
            HookOverhead.evaluate(&fixture_state()).is_none(),
            "fixture hooks are ~50 ms"
        );
        // Only cctop's own hook: nothing to name, nothing to fire.
        let mut own = State::new(Pricing::bundled());
        own.apply(&prompt("2026-01-01T00:00:00Z"));
        own.apply(&response("h", "2026-01-01T00:00:01Z", 10, 0, 100));
        own.apply(&Line::parse(r#"{"type":"system","subtype":"stop_hook_summary","timestamp":"2026-01-01T00:00:02Z","hookInfos":[{"command":"cctop hook","durationMs":1400}],"hookErrors":[]}"#).unwrap());
        own.apply(&Line::parse(r#"{"type":"system","subtype":"turn_duration","timestamp":"2026-01-01T00:00:02Z","durationMs":8000}"#).unwrap());
        assert!(HookOverhead.evaluate(&own).is_none());
        // A hook command is named by its shape: no assignment, no argument.
        let mut args = State::new(Pricing::bundled());
        args.apply(&prompt("2026-01-01T00:00:00Z"));
        args.apply(&response("h", "2026-01-01T00:00:01Z", 10, 0, 100));
        args.apply(&Line::parse(r#"{"type":"system","subtype":"stop_hook_summary","timestamp":"2026-01-01T00:00:02Z","hookInfos":[{"command":"TOKEN=s3cr3t /opt/hooks/lint.sh --key hunter2","durationMs":1400}],"hookErrors":[]}"#).unwrap());
        args.apply(&Line::parse(r#"{"type":"system","subtype":"turn_duration","timestamp":"2026-01-01T00:00:02Z","durationMs":8000}"#).unwrap());
        let a = HookOverhead.evaluate(&args).expect("fires");
        let text = format!("{} {} {:?}", a.evidence, a.action, a.holes);
        assert!(text.contains("`lint.sh`"), "{text}");
        for secret in ["s3cr3t", "hunter2", "--key", "/opt/hooks"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    #[test]
    fn classifier_waits_do_not_nudge() {
        use crate::ui::state::tests_support::{state_with_waits, trace_spans};
        let mut s = state_with_waits(3);
        assert!(
            PermissionWaits.evaluate(&s).is_some(),
            "without traces: as today"
        );
        let mut data = crate::otel::SessionData {
            spans: trace_spans(&["classifier", "classifier", "classifier"]).into(),
            ..Default::default()
        };
        s.apply_otel(&data);
        assert!(PermissionWaits.evaluate(&s).is_none());
        // The person's own approvals still count, as 2.1.332 names them.
        data.spans = trace_spans(&["user_temporary", "user_permanent", "user_reject"]).into();
        s.apply_otel(&data);
        let a = PermissionWaits.evaluate(&s).expect("fires");
        assert!(a.headline.contains("3 times"), "{}", a.headline);
    }

    #[test]
    fn traces_never_count_fewer_asks_than_without() {
        use crate::ui::state::tests_support::{state_with_waits, trace_spans};
        // 2 measured waits, then 2 more prompts denied with no PostToolUse.
        let mut s = state_with_waits(2);
        for i in 2..4 {
            let p = serde_json::json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
                "tool_use_id": format!("t{i}"), "tool_input": {"command": "gh api x"}});
            s.apply_hook(&crate::hooks::HookEvent::from_stdin(9_000 + i, p).unwrap());
        }
        assert!(
            PermissionWaits.evaluate(&s).is_some(),
            "4 asks without traces"
        );
        // One wait joins to a span: the person's. All 4 stay counted.
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user_temporary"]).into(),
            ..Default::default()
        });
        let a = PermissionWaits.evaluate(&s).expect("still fires");
        assert!(a.headline.contains("4 times"), "{}", a.headline);
        // A classifier decision is taken off: 3 left, still over the bar.
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user_temporary", "classifier"]).into(),
            ..Default::default()
        });
        let a = PermissionWaits.evaluate(&s).expect("3 of the person's");
        assert!(a.headline.contains("3 times"), "{}", a.headline);
    }
}
