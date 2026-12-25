//! Token-axis rules: what the context costs and why (A01–A04, A07, A08,
//! A11, A12, A14, A17, A25) and the Phase 5 set: A19 cache countdown, A21
//! switch window (warm) / A21b (cold), A23 the cost of continuing, A27 a
//! loop armed on a large context, A30 cold resume. A20 (the named cache
//! miss) is A01's trigger; A22 folded into it.

use super::{
    about, calls_per_turn, count, human_turns_since, miss_usd, model_short, money, percent, phrase,
    recent_turns, spoken, usd, usd_label, worth_per_turn, PriceKind,
};
use crate::advisor::{ActionKind, Advice, Rule, Saving, Urgency, Words, HANDOFF, PLAIN};
use crate::harness_facts::context_suggestions as ctx_rules;
use crate::metrics::context::Mode;
use crate::phase::ToolClass;
use crate::requests::LocatedCause;
use crate::ui::fmt;
use crate::ui::State;
use crate::worth::{Per, Worth};

pub fn all() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(CacheMiss),
        Box::new(CacheExpiry),
        Box::new(RunawayResult),
        Box::new(Rereads),
        Box::new(IdleMcp),
        Box::new(ThinkingShare),
        Box::new(FreshInputSpike),
        Box::new(ChattyTurns),
        Box::new(SubagentModel),
        Box::new(AgentsWaste),
        Box::new(BigPrefix),
        Box::new(ExploreRun),
        Box::new(CacheCountdown),
        Box::new(SwitchWindow),
        Box::new(ColdSwitch),
        Box::new(ContextCost),
        Box::new(LoopArmed),
        Box::new(ColdResume),
    ]
}

/// Named cache misses become a nudge from this many re-written tokens.
pub const MISS_TOKENS: u64 = 20_000;

/// A01 — a named cache miss (`diagnostics.cache_miss_reason`, or the
/// status line's `prompt_cache.last_miss_cause`) that re-wrote ≥ 20 k
/// tokens within the last three human turns.
pub struct CacheMiss;
impl Rule for CacheMiss {
    fn id(&self) -> &'static str {
        "A01"
    }
    fn name(&self) -> &'static str {
        "The cache was rebuilt"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Avoid the next cache rebuild",
                next: "{habit}",
                when: "if the cache stays",
                why: [
                    "In turn {turn} {cause}.",
                    "*{tokens}* tokens were written again{usd}.",
                    "{habit}",
                ],
                body: "At turn {turn} {cause}, so {tokens} cached tokens were written again at the cache-write price{usd}. {habit}",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "cache-miss"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let miss = state
            .agg
            .cache_misses
            .iter()
            .rev()
            .find(|m| m.tokens >= MISS_TOKENS && human_turns_since(state, m.turn) < 3)?;
        let model = model_short(state);
        let written = state.requests.miss_for(&miss.message_id);
        // At the price of what wrote it, as the Coach's cache line has it.
        let paid = written
            .and_then(|m| miss_usd(state, m))
            .or_else(|| usd(state, miss.tokens, PriceKind::CacheWrite));
        let price = usd_label(paid);
        let located = written.filter(|m| !matches!(m.cause, LocatedCause::Unlocated));
        let old_cli =
            !crate::harness_facts::first_seen::RENDERED.at_most(state.agg.version.as_deref());
        let tools_action = if old_cli {
            "an MCP connect or a ToolSearch load rebuilt the list; CLI < 2.1.267 rebuilds it often — `claude update`".to_string()
        } else {
            "an MCP server connected or ToolSearch loaded a deferred tool — load what you need early, then hold".to_string()
        };
        let (kind_what, mut action, action_text) = match miss.kind.as_str() {
            "model_changed" => (
                format!("model → {model}"),
                "a switch re-writes all context — pick the model early, or switch right after /clear".to_string(),
                String::new(),
            ),
            "tools_changed" => ("tool list changed".to_string(), tools_action.clone(), String::new()),
            _ => (
                "an earlier message changed".to_string(),
                "a rewind or an edited turn re-writes from that point — steer forward instead of rewriting".to_string(),
                String::new(),
            ),
        };
        let mut shim = false;
        let what = match located {
            Some(l) => {
                match l.cause {
                    LocatedCause::PrefixRewritten { .. } => {
                        action = "a rewind or an edited turn re-writes from that point — steer forward instead of rewriting".to_string();
                    }
                    LocatedCause::Expired { .. } => {
                        action = "the cache expired between turns — keep turns closer than the TTL, or accept the rebuild".to_string();
                    }
                    LocatedCause::ToolsChanged { .. } => action = tools_action,
                    LocatedCause::SystemChanged { .. } => {
                        action = "the system prompt changed — a settings, CLAUDE.md or output-style edit mid-session re-writes the cache; make such changes between sessions".to_string();
                    }
                    LocatedCause::ParamsChanged { field, .. } => {
                        action = match field {
                            "model" => "a switch re-writes all context — pick the model early, or switch right after /clear",
                            "effort" => "an effort change re-writes the cache — set effort at the start of a session",
                            "betas" => "a Claude Code update or a feature toggle changed the request betas — update between sessions",
                            _ => "a request setting changed mid-session — keep settings fixed within a session",
                        }
                        .to_string();
                    }
                    _ => {}
                }
                l.cause.compact()
            }
            None => match shim_deltas(state, miss) {
                Some(t) => {
                    shim = true;
                    t
                }
                None => kind_what,
            },
        };
        // The coach draws `▸ ` + the headline in WIDTH cells: cut `what`, never the figure.
        let tail = format!(" · {} re-written{price}", fmt::tokens(miss.tokens));
        // The shim's figures are the content: shorten the lead-in before clipping them.
        let head = if shim
            && 2 + "cache miss: ".chars().count() + what.chars().count() + tail.chars().count()
                > crate::coach::WIDTH
        {
            "miss: "
        } else {
            "cache miss: "
        };
        let room = crate::coach::WIDTH
            .saturating_sub(2 + head.chars().count() + tail.chars().count())
            .max(1);
        let what = if located.is_some() || shim {
            fmt::clip(&what, room)
        } else {
            what
        };
        let mut a = Advice::new("A01", "cache-miss", Urgency::Later);
        a.headline = format!("{head}{what}{tail}");
        // `· after settings change` does not fit the headline beside the
        // never-clipped tail (52 cells): it leads the evidence line instead.
        let after = located
            .and_then(|l| l.after_config_change.as_ref())
            .or(miss.after_config_change.as_ref())
            .map(|_| "after settings change · ")
            .unwrap_or_default();
        a.evidence = format!(
            "{after}{} · turn {} · {} named misses this session{}",
            miss.kind,
            miss.turn,
            state.agg.cache_misses.len(),
            located
                .map(|l| format!(" · located: {} · {}", l.cause.kind(), l.cause.short()))
                .unwrap_or_default()
        );
        a.action = action;
        a.action_text = action_text;
        a.saving = Saving::OneOff(miss.tokens);
        a.worth = Worth::of(paid, miss.tokens, Per::Once);
        a.window_turns = 3;
        let (cause, habit) = miss_words(&miss.kind, located.map(|l| &l.cause), old_cli);
        a.hole("turn", miss.turn.to_string());
        a.hole("cause", cause);
        a.hole("habit", habit);
        a.hole("tokens", fmt::tokens(miss.tokens));
        a.hole("usd", about(paid));
        Some(a)
    }
}

/// A01's fixed words for a miss: what changed, and the habit that avoids
/// it next time. The located cause (the request ledger) wins over the
/// transcript's miss kind.
fn miss_words(
    kind: &str,
    located: Option<&LocatedCause>,
    old_cli: bool,
) -> (&'static str, &'static str) {
    let tools = if old_cli { "tools_old" } else { "tools" };
    let key = match located {
        Some(LocatedCause::PrefixRewritten { .. }) => "messages",
        Some(LocatedCause::Expired { .. }) => "expired",
        Some(LocatedCause::ToolsChanged { .. }) => tools,
        Some(LocatedCause::SystemChanged { .. }) => "system",
        Some(LocatedCause::ParamsChanged { field, .. }) => match *field {
            "model" => "model",
            "effort" => "effort",
            "betas" => "betas",
            _ => "setting",
        },
        _ => match kind {
            "model_changed" => "model",
            "tools_changed" => tools,
            _ => "messages",
        },
    };
    (phrase("A01", "cause", key), phrase("A01", "habit", key))
}

/// The status line's own deltas for its last miss (`tools_added`,
/// `tools_removed`, `system_char_delta`), used when the transcript's request
/// ledger could not locate the cause. They describe the status line's *last*
/// miss, so they apply only when that is the miss `miss` describes: within
/// two minutes by the clocks when both have one, else `miss` being the newest
/// named one; and only to the delta its cause list explains. The tools
/// delta needs `tools_changed` in the shim's causes and as `miss.kind`; the
/// system delta needs `system_prompt_changed` (or `tools_changed`) in the
/// shim's causes and `miss.kind` of `messages_changed` or `tools_changed`
/// (the transcript sees a system change as a changed prefix).
pub(crate) fn shim_deltas(
    state: &State,
    miss: &crate::metrics::usage::CacheMissRecord,
) -> Option<String> {
    let c = &state.cache;
    let has = |k: &str| c.last_miss_causes.iter().any(|x| x == k);
    let tools_ok = has("tools_changed") && miss.kind == "tools_changed";
    let system_ok = (has("system_prompt_changed") || has("tools_changed"))
        && matches!(miss.kind.as_str(), "messages_changed" | "tools_changed");
    if !tools_ok && !system_ok {
        return None;
    }
    let miss_ms = miss
        .at
        .as_deref()
        .and_then(crate::metrics::cost::parse_ts_ms);
    let same_miss = match (c.last_miss_at_ms, miss_ms) {
        (Some(shim), Some(at)) => (shim - at).abs() <= 120_000,
        _ => state
            .agg
            .cache_misses
            .last()
            .is_some_and(|m| m.message_id == miss.message_id),
    };
    if !same_miss {
        return None;
    }
    let mut parts = Vec::new();
    if tools_ok && c.last_miss_tools_added.unwrap_or(0) + c.last_miss_tools_removed.unwrap_or(0) > 0
    {
        parts.push(format!(
            "tools +{} −{}",
            c.last_miss_tools_added.unwrap_or(0),
            c.last_miss_tools_removed.unwrap_or(0)
        ));
    }
    if let Some(d) = c.last_miss_system_delta.filter(|d| system_ok && *d != 0) {
        parts.push(format!(
            "system {} chars",
            crate::requests::signed(d).replacen('-', "−", 1)
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A02 — a prompt gap longer than the cache TTL followed by a full-context
/// re-write, within the last three human turns (post-mortem; the
/// preventive countdown is A19).
pub struct CacheExpiry;
impl Rule for CacheExpiry {
    fn id(&self) -> &'static str {
        "A02"
    }
    fn name(&self) -> &'static str {
        "The cache expired"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Reply before the cache expires",
                next: "Answer before the cache expires, or start fresh.",
                when: "if you reply in time",
                why: [
                    "You were away for {gap} before turn {turn}, longer than the cache's {ttl} lifetime.",
                    "*{tokens}* tokens were written again{usd}.",
                    "A reply in time only re-reads them.",
                ],
                body: "You were away for {gap} before turn {turn}, longer than the cache's {ttl} lifetime, so {tokens} tokens were written again{usd}. Answering within that time, or batching questions into one message, keeps the cache warm; when the task is done, a hand-off note and /clear is cheaper.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "cache-expiry"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let ttl_ms = state.cache_ttl_ms();
        let turns: Vec<_> = state.agg.turns.iter().filter(|t| t.api_calls > 0).collect();
        let parse = crate::metrics::cost::parse_ts_ms;
        let mut cold: Option<(usize, i64, u64)> = None;
        for w in turns.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (Some(end), Some(start)) = (
                a.last_at.as_deref().and_then(parse),
                b.started_at.as_deref().and_then(parse),
            ) else {
                continue;
            };
            let gap = start - end;
            let write = b.usage.cache_write();
            if gap > ttl_ms && b.context_size > 0 && write as f64 >= b.context_size as f64 * 0.7 {
                cold = Some((b.number, gap, write));
            }
        }
        let (turn, gap, write) = cold?;
        if human_turns_since(state, turn) >= 3 {
            return None;
        }
        let paid = usd(state, write, PriceKind::CacheWrite);
        let ttl_label = if ttl_ms >= 3_600_000 { "1 h" } else { "5 min" };
        let mut a = Advice::new("A02", "cache-expiry", Urgency::Later);
        a.headline = format!(
            "Cache expired before turn {turn} · {} re-written{}",
            fmt::tokens(write),
            usd_label(paid)
        );
        a.evidence = format!("{} idle > {ttl_label} TTL", fmt::duration_ms(gap));
        a.action = format!(
            "batch your questions or answer within the TTL ({ttl_label} on this session); done? hand-off note + /clear"
        );
        a.saving = Saving::OneOff(write);
        a.worth = Worth::of(paid, write, Per::Once);
        a.window_turns = 3;
        a.hole("gap", spoken(gap));
        a.hole("turn", turn.to_string());
        a.hole(
            "ttl",
            if ttl_ms >= 3_600_000 {
                "1-hour"
            } else {
                "5-minute"
            },
        );
        a.hole("tokens", fmt::tokens(write));
        a.hole("usd", about(paid));
        Some(a)
    }
}

/// A03 — one tool type's kept results since the last boundary pass
/// `/context`'s own thresholds (≥ 15 % of the window and ≥ 10 k; Read
/// ≥ 5 %), or a single kept result ≥ 10 k tokens.
pub struct RunawayResult;
impl Rule for RunawayResult {
    fn id(&self) -> &'static str {
        "A03"
    }
    fn name(&self) -> &'static str {
        "Large tool results"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Keep tool output small",
                next: "Ask for short output, or let a helper read the long one.",
                when: "next time, if small",
                why: [
                    "{tool} results fill *{tokens}* tokens, {share} of the window.",
                    "Every later call re-reads them.",
                    "Narrow commands keep the rest of the session cheaper.",
                ],
                body: "{tool} results take up {tokens} tokens since the last /clear or compaction, {share} of the window. They stay in context and every later call re-reads them. Narrow the command (head, grep, Glob), or let a subagent read it and return a summary.",
                fix_prompt: Some(SMALL_OUTPUT_PROMPT),
                foot: "goes away at the next /clear or compaction",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "runaway-result"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let since = state.since_boundary_turn();
        let window = state.context().window.max(1);
        let calls: Vec<&crate::tools::Call> = state
            .tools
            .calls
            .iter()
            .filter(|c| c.turn >= since && !c.cleared && c.result_tokens_est > 0)
            .collect();
        let mut by_tool: std::collections::BTreeMap<&str, u64> = Default::default();
        for c in &calls {
            *by_tool.entry(c.name.as_str()).or_default() += c.result_tokens_est;
        }
        let over = |name: &str, total: u64| {
            let share = if name == "Read" {
                ctx_rules::READ_WINDOW_SHARE
            } else {
                ctx_rules::TOOL_WINDOW_SHARE
            };
            total >= ctx_rules::TOOL_MIN_TOKENS && total as f64 >= window as f64 * share
        };
        let tool = by_tool
            .iter()
            .filter(|(n, t)| over(n, **t))
            .max_by_key(|(_, t)| **t)
            .map(|(n, t)| (n.to_string(), *t));
        let single = calls
            .iter()
            .filter(|c| c.result_tokens_est >= ctx_rules::TOOL_MIN_TOKENS)
            .max_by_key(|c| c.result_tokens_est)
            .copied();
        let name = match (&tool, single) {
            (Some((n, _)), _) => n.clone(),
            (None, Some(c)) => c.name.clone(),
            _ => return None,
        };
        let total = by_tool.get(name.as_str()).copied().unwrap_or(0);
        // The biggest kept result of that tool, for the headline.
        let biggest = calls
            .iter()
            .filter(|c| c.name == name)
            .max_by_key(|c| c.result_tokens_est)?;
        let produced = biggest
            .persisted_output_size
            .map(|b| {
                format!(
                    " (produced {}, {} kept)",
                    fmt::bytes(b),
                    fmt::tokens(biggest.result_tokens_est)
                )
            })
            .unwrap_or_default();
        let tax = state
            .reread_tax(biggest)
            .filter(|(n, _)| *n > 0)
            .map(|(n, usd)| format!(" · re-read {n}× ≈{}", fmt::usd(usd)))
            .unwrap_or_default();
        let mut a = Advice::new("A03", "runaway-result", Urgency::Later);
        let single_line = format!(
            "`{}` pushed {} tokens into context{produced}",
            crate::tools::call_shape(biggest),
            fmt::tokens(biggest.result_tokens_est)
        );
        let type_line = format!(
            "{name} results: {} since the last boundary ({:.0} % of the window)",
            fmt::tokens(total),
            total as f64 / window as f64 * 100.0
        );
        // The trigger leads: the tool type when its sum crossed `/context`'s
        // bar, else the one big result.
        if tool.is_some() {
            a.headline = type_line;
            a.evidence = format!("biggest: {single_line}{tax}");
        } else {
            a.headline = single_line;
            a.evidence = format!("{type_line}{tax}");
        }
        a.action = "pipe through head/grep or Glob, or ask a subagent for a summary — every later call re-reads it".into();
        a.saving = Saving::Tokens(total);
        a.window_turns = state.agg.human_turns().saturating_sub(since).max(1);
        a.retires_on = "the next boundary";
        // The tool type's sum leads; with only one big result, that result.
        let shown = if tool.is_some() {
            total
        } else {
            biggest.result_tokens_est
        };
        a.worth = worth_per_turn(state, shown);
        a.hole("tool", super::ident(&name));
        a.hole("tokens", fmt::tokens(shown));
        a.hole("share", percent(shown as f64 / window as f64 * 100.0));
        Some(a)
    }
}

/// What A03 and the Tools page ask Claude for.
pub(crate) const SMALL_OUTPUT_PROMPT: &str = "Keep tool output small from here on: pipe long commands through head or grep, use Glob and ranged reads, and hand big explorations to a subagent that returns a summary.";
/// A03's advice for what no command narrows; the end of its body.
pub(crate) const SUMMARY: &str = "let a subagent read it and return a summary";

/// What A04 and the Files page ask Claude for.
pub(crate) const CHURN_PROMPT: &str =
    "After an Edit, trust the tool result — don't re-read the file before the next edit.";
pub(crate) const REREAD_PROMPT: &str = "You already have {file} in context: don't read it whole again. Read only the lines you need, with offset and limit.";

/// Why a file stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reread {
    /// Edited, read again and edited, over and over.
    Churn,
    /// Read whole again and again with no edit in between.
    Whole,
}

/// The one file read too often: A04 speaks of it, and the Files page marks
/// it. Churn goes first; of two alike the one read more, then the later path.
pub(crate) fn reread(files: &crate::files::Files) -> Option<(&crate::files::FileStats, Reread)> {
    let all = || files.files.values();
    let churn = all()
        .filter(|f| f.edit_reread_edit >= 2)
        .max_by_key(|f| (f.edit_reread_edit, f.reads));
    let whole = || {
        all()
            .filter(|f| f.reread_warning())
            .max_by_key(|f| (f.reads_since_edit, f.reads))
    };
    churn
        .map(|f| (f, Reread::Churn))
        .or_else(|| whole().map(|f| (f, Reread::Whole)))
}

/// A04 — edit → re-read → edit churn on one file, or a file read ≥ 3×
/// whole with no edit in between (Bash `cat`/`sed -n`/`head`/`tail`
/// count; ranged and unchanged reads do not).
pub struct Rereads;
impl Rule for Rereads {
    fn id(&self) -> &'static str {
        "A04"
    }
    fn name(&self) -> &'static str {
        "The same file read again"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "churn",
                tip: "Stop re-reading after each edit",
                next: "Ask Claude to trust the result of its edit.",
                when: "if one read is skipped",
                why: [
                    "{file} was edited and read again *{n} times*.",
                    "Each read adds {size}.",
                    "The edit's own result already shows the new text.",
                ],
                body: "{file} went through edit, re-read, edit {n} times. The Edit result already shows the new text, so each re-read puts {size} into the context again.",
                fix_prompt: Some(CHURN_PROMPT),
                foot: "goes away after three turns",
                ..PLAIN
            },
            Words {
                variant: "",
                tip: "Stop reading the same file again",
                next: "Ask Claude to keep the lines it needs.",
                when: "if one read is skipped",
                why: [
                    "{file} was read *{n} times* with no edit in between.",
                    "Each read adds {size}.",
                    "Reading only the lines needed costs a fraction.",
                ],
                body: "{file} was read {n} times with no edit in between, and each read puts {size} into the context again. A ranged read (offset and limit) costs a fraction; better, Claude keeps the lines it needs in its own notes.",
                fix_prompt: Some(REREAD_PROMPT),
                foot: "goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "reread"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let short = |p: &str| {
            std::path::Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string())
        };
        let per_read = |path: &str| -> Option<u64> {
            let tail = short(path);
            state
                .tools
                .calls
                .iter()
                .filter(|c| c.name == "Read" && c.paths.contains(&tail))
                .map(|c| c.result_tokens_est)
                .max()
        };
        // Not a guess where no read was seen.
        let size = |read: Option<u64>| match read {
            Some(n) => format!("about {} tokens", fmt::tokens(n)),
            None => "the whole file".into(),
        };
        let brief = |read: Option<u64>| match read {
            Some(n) => format!("~{} tokens", fmt::tokens(n)),
            None => "the whole file".into(),
        };
        // What one read put into the context; nothing where none was seen.
        let worth = |read: Option<u64>| {
            let tokens = read.unwrap_or(0);
            let paid = usd(state, tokens, PriceKind::CacheWrite);
            Worth::of(paid, tokens, Per::Once)
        };
        let mut a = Advice::new("A04", "reread", Urgency::Later);
        let (f, why) = reread(&state.files)?;
        if why == Reread::Churn {
            let read = per_read(&f.path);
            a.worth = worth(read);
            let tokens = read.unwrap_or(1_000);
            a.headline = format!(
                "{}: edit → re-read → edit ×{}",
                short(&f.path),
                f.edit_reread_edit
            );
            a.evidence = format!(
                "each re-read re-injects {} the Edit result already showed",
                brief(read)
            );
            a.action =
                "queue: 'after an Edit, trust the result — don't re-read before the next edit'"
                    .into();
            a.action_text = CHURN_PROMPT.into();
            a.action_kind = ActionKind::Prompt;
            a.saving = Saving::Tokens(tokens);
            a.variant = "churn";
            a.hole("file", super::ident(&short(&f.path)));
            a.hole("n", f.edit_reread_edit.to_string());
            a.hole("size", size(read));
            return Some(a);
        }
        let read = per_read(&f.path);
        a.worth = worth(read);
        let tokens = read.unwrap_or(1_000);
        a.headline = format!(
            "{} was read {}× with no edit in between",
            short(&f.path),
            f.reads_since_edit
        );
        a.evidence = format!(
            "each read re-injects {}{}",
            brief(read),
            if f.bash_reads > 0 {
                format!(" · {} via Bash", f.bash_reads)
            } else {
                String::new()
            }
        );
        a.action = "read once with an offset/limit, or ask Claude to keep the relevant lines in its summary".into();
        a.saving = Saving::Tokens(tokens);
        a.hole("file", super::ident(&short(&f.path)));
        a.hole("n", f.reads_since_edit.to_string());
        a.hole("size", size(read));
        Some(a)
    }
}

/// A25 — the current read-only run (Read / Grep / Glob / WebFetch and the
/// Bash allowlist) grew past 8 calls and 20 k tokens (or 6 and 25 k);
/// retires when the run ends or an Agent spawns.
pub struct ExploreRun;
impl Rule for ExploreRun {
    fn id(&self) -> &'static str {
        "A25"
    }
    fn name(&self) -> &'static str {
        "Searching in the main thread"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Let a helper agent search",
                next: "Ask Claude to let an Explore agent do the rest.",
                when: "if a helper searches",
                why: [
                    "Claude made *{n}* read-only calls in a row in this chat.",
                    "They added {tokens} tokens that every later call re-reads.",
                    "An Explore agent searches in its own context and returns a summary.",
                ],
                body: "Claude made {n} read-only calls in a row in the main thread, adding {tokens} tokens to the context. Those files ride along on every later request. An Explore subagent does the same search in its own context and hands back a short summary.",
                fix_prompt: Some("Use an Explore subagent for the rest of this search and give me a short summary."),
                foot: "goes away when the search ends or an agent starts",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "explore-delegate"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let (n, tokens) = state.tools.explore_run();
        if !((n >= 8 && tokens >= 20_000) || (n >= 6 && tokens >= 25_000)) {
            return None;
        }
        let mut a = Advice::new("A25", "explore-delegate", Urgency::Next);
        a.headline = format!("EXPLORING ×{n} · +{} ctx this run", fmt::tokens(tokens));
        a.evidence = format!(
            "{} read-only calls in a row in the main context; the files ride on every later request",
            n
        );
        a.action = "queue: 'use an Explore subagent for the rest'".into();
        a.action_text =
            "Use an Explore subagent for the rest of this search and give me a short summary."
                .into();
        a.action_kind = ActionKind::Prompt;
        a.saving = Saving::Tokens(tokens);
        a.worth = worth_per_turn(state, tokens);
        a.retires_on = "the run ending or an Agent spawn";
        a.mark = agent_calls(state);
        a.hole("n", n.to_string());
        a.hole("tokens", fmt::tokens(tokens));
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        agent_calls(state) > fired.mark
    }
}

fn agent_calls(state: &State) -> u64 {
    state
        .tools
        .calls
        .iter()
        .filter(|c| c.name == "Agent")
        .count() as u64
}

/// A07 — prefix weight nobody uses: an MCP server idle > 20 min whose
/// schemas cost > 2 k tokens (plus its ToolSearch rebuilds), or an enabled
/// plugin with > 2 k always-on tokens unused for ≥ 10 startups.
pub struct IdleMcp;
impl Rule for IdleMcp {
    fn id(&self) -> &'static str {
        "A07"
    }
    fn name(&self) -> &'static str {
        "Unused tools in every request"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Turn off an idle MCP server",
                next: "Type */mcp* and turn it off for this project.",
                when: "if you turn it off",
                why: [
                    "{server} has been idle for {idle}.",
                    "Its {count} add about *{tokens}* tokens to every request.",
                    "Without it every call is smaller.",
                ],
                body: "{server} has been idle for {idle}, yet its {count}, about {tokens} tokens, ride along in every request{loads}. Turn it off for this project with /mcp (or list it under disabledMcpjsonServers in your settings), or rely on deferred tool loading.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
            Words {
                variant: "plugin",
                tip: "Turn off an unused plugin",
                next: "Type */plugin* and turn it off for this project.",
                when: "if you turn it off",
                why: [
                    "{plugin} was not used in {startups} startups.",
                    "It adds about *{tokens}* tokens to every request.",
                    "Without it every call is smaller.",
                ],
                body: "The plugin {plugin} adds about {tokens} always-on tokens to every request and has not been used for {startups} startups. Disable it for this project with /plugin.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "idle-mcp"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let now = state.clock_ms();
        let stats = state.tools.by_name();
        let session_start = state
            .agg
            .turns
            .first()
            .and_then(|t| t.started_at.as_deref())
            .and_then(crate::metrics::cost::parse_ts_ms)
            .unwrap_or(now);
        let mcp = state
            .prefix
            .mcp_schema_tokens()
            .into_iter()
            .filter(|(_, (tokens, _))| *tokens > 2_000)
            .map(|(server, sizes)| {
                let last = stats
                    .get(&server)
                    .and_then(|t| t.last_call_at)
                    .unwrap_or(session_start);
                (server, sizes, now - last)
            })
            .filter(|(_, _, idle)| *idle > 20 * 60 * 1000)
            .max_by_key(|(_, (tokens, _), _)| *tokens);
        let plugin = state
            .prefix
            .plugins()
            .iter()
            .filter(|(_, tokens, unused)| *tokens > 2_000 && unused.is_some_and(|n| n >= 10))
            .max_by_key(|(_, tokens, _)| *tokens)
            .cloned();
        let mut a = Advice::new("A07", "idle-mcp", Urgency::Later);
        match (mcp, plugin) {
            (Some((server, (tokens, count), idle_ms)), p)
                if p.as_ref().is_none_or(|(_, t, _)| *t <= tokens) =>
            {
                let loads = state
                    .tools
                    .tool_search_loads
                    .get(server.trim_start_matches("mcp:"))
                    .copied()
                    .unwrap_or(0);
                a.headline = format!("{server} idle for {}", state.ages().long(idle_ms));
                a.evidence = format!(
                    "{count} tool schemas ≈ {} tokens in every request{}",
                    fmt::tokens(tokens),
                    if loads > 0 {
                        format!(" · {loads} ToolSearch loads re-wrote the prefix")
                    } else {
                        String::new()
                    }
                );
                a.action =
                    "/mcp — turn it off for this project, or rely on deferred tool loading".into();
                a.action_text = "/mcp".into();
                a.action_kind = ActionKind::Slash;
                a.saving = Saving::Tokens(tokens);
                a.worth = worth_per_turn(state, tokens);
                a.hole("server", super::ident(&server));
                a.hole("idle", state.ages().spoken(idle_ms));
                a.hole("count", super::count(count, "tool schema", "tool schemas"));
                a.hole("tokens", fmt::tokens(tokens));
                a.hole(
                    "loads",
                    if loads > 0 {
                        format!(
                            ", and {} rebuilt the cache",
                            super::count(loads, "ToolSearch load", "ToolSearch loads")
                        )
                    } else {
                        String::new()
                    },
                );
            }
            (_, Some((name, tokens, unused))) => {
                a.headline = format!(
                    "plugin {name}: {} always-on tokens, unused for {} startups",
                    fmt::tokens(tokens),
                    unused.unwrap_or(0)
                );
                a.evidence = "its listing rides along in every request; Claude Code counts plugin use per startup".into();
                a.action = format!("/plugin — disable {name} for this project");
                a.action_text = "/plugin".into();
                a.action_kind = ActionKind::Slash;
                a.saving = Saving::Tokens(tokens);
                a.worth = worth_per_turn(state, tokens);
                a.variant = "plugin";
                a.hole("plugin", super::ident(&name));
                a.hole("tokens", fmt::tokens(tokens));
                a.hole("startups", unused.unwrap_or(0).to_string());
            }
            _ => return None,
        }
        Some(a)
    }
}

const EFFORT_RANK: &[(&str, u64)] = &[
    ("low", 1),
    ("medium", 2),
    ("high", 3),
    ("xhigh", 4),
    ("max", 5),
];

fn effort_rank(level: &str) -> u64 {
    EFFORT_RANK
        .iter()
        .find(|(l, _)| *l == level)
        .map(|(_, r)| *r)
        .unwrap_or(3)
}

fn current_effort(state: &State) -> Option<String> {
    recent_turns(state, 1)
        .first()
        .and_then(|t| t.effort.clone())
        .or_else(|| state.status_facts.effort_level.clone())
}

/// A08 — thinking > 40 % of output over five edit-heavy turns at an effort
/// above medium.
pub struct ThinkingShare;
impl Rule for ThinkingShare {
    fn id(&self) -> &'static str {
        "A08"
    }
    fn name(&self) -> &'static str {
        "Deep thinking on routine edits"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "fable",
                tip: "Use less thinking for routine edits",
                next: "Type */effort medium*.",
                when: "with less thinking",
                why: [
                    "*{share}* of the output of the last five turns was thinking, mostly on edits.",
                    "Thinking is billed as output.",
                    "/effort medium is enough here; raise it again for design.",
                ],
                body: "{share} of Claude's output over the last five turns was thinking, at effort {effort}, on turns that were mostly edits. Thinking is billed as output and routine edits rarely need it. Use /effort medium for this stretch and raise it again for design or debugging.",
                fix_prompt: None,
                foot: "goes away when the effort level drops",
                ..PLAIN
            },
            Words {
                variant: "",
                tip: "Use less thinking for routine edits",
                next: "Type */effort medium* right after the next /clear.",
                when: "with less thinking",
                why: [
                    "*{share}* of the output of the last five turns was thinking, mostly on edits.",
                    "Thinking is billed as output.",
                    "Set /effort medium at the next /clear: now it would rebuild the cache.",
                ],
                body: "{share} of Claude's output over the last five turns was thinking, at effort {effort}, on turns that were mostly edits. Thinking is billed as output and routine edits rarely need it. On this model the effort level is part of the system prompt, so a change mid-session rebuilds the cache: switch to /effort medium at the next /clear.",
                fix_prompt: None,
                foot: "goes away when the effort level drops",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "thinking"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        if state.status_facts.thinking_enabled == Some(false) {
            return None;
        }
        let recent = recent_turns(state, 5);
        if recent.len() < 5 {
            return None;
        }
        let effort = current_effort(state).unwrap_or_else(|| "high".into());
        if effort_rank(&effort) <= 2 {
            return None;
        }
        let out: u64 = recent.iter().map(|t| t.usage.output).sum();
        let think: u64 = recent.iter().map(|t| t.usage.thinking).sum();
        if out == 0 || (think as f64) / (out as f64) <= 0.4 {
            return None;
        }
        // Routine = edit-heavy: half the tool calls of these turns implement.
        let first = recent.iter().map(|t| t.number).min().unwrap_or(0);
        let calls: Vec<_> = state
            .tools
            .calls
            .iter()
            .filter(|c| c.turn >= first)
            .collect();
        let edits = calls
            .iter()
            .filter(|c| c.class == ToolClass::Implement)
            .count();
        if edits < 3 || edits * 2 < calls.len() {
            return None;
        }
        let model = state.model().unwrap_or("");
        let idx = crate::harness_facts::effort_cost_index(model, &effort);
        let idx_medium = crate::harness_facts::effort_cost_index(model, "medium");
        let known = match (idx, idx_medium) {
            (Some(i), Some(m)) if i > 0.0 => Some((i - m).max(0.0) / i),
            _ => None,
        };
        let share = known.unwrap_or(0.3);
        let per_turn = (out as f64 / 5.0 * share) as u64;
        let mut a = Advice::new("A08", "thinking", Urgency::Later);
        a.headline = format!(
            "{:.0} % of output is thinking on edit-heavy turns (effort {effort})",
            think as f64 / out as f64 * 100.0
        );
        a.evidence = format!(
            "{} thinking tokens over the last 5 turns · {edits} edits in {} calls",
            fmt::tokens(think),
            calls.len()
        );
        a.action = if model.contains("fable") {
            "/effort medium for routine edits; raise it again for design and debugging".into()
        } else {
            "/effort medium at the next /clear (on this model the level lives in the system prompt: a mid-session switch re-writes the cache)".into()
        };
        a.action_text = "/effort medium".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::Tokens(per_turn.max(1));
        // Without the model's own index the share is a guess: it ranks only.
        if known.is_some() {
            let paid = usd(state, per_turn, PriceKind::Output);
            a.worth = Worth::of(paid, per_turn, Per::Turn);
        }
        a.window_turns = 5;
        a.mark = effort_rank(&effort);
        if model.contains("fable") {
            a.variant = "fable";
        }
        a.hole("share", percent(think as f64 / out as f64 * 100.0));
        a.hole("effort", effort.clone());
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        current_effort(state).is_some_and(|e| effort_rank(&e) < fired.mark)
    }
}

/// A11 — a paste of ≥ 20 k characters or ≥ 200 lines in history.jsonl
/// matched to one of the last three human turns (a queued steer's paste
/// lands inside the turn that absorbed it), or a turn whose first API call
/// carried > 5 k uncached `input_tokens` (sessions without a prompt cache).
/// The paste's size comes from history.jsonl — inline characters, or the
/// composer's `+N lines` placeholder for a hashed paste — never its text.
/// On a cached session the paste is not `input_tokens` at all: Claude Code
/// writes the new prompt into the cache, so it lands in the first call's
/// `cache_creation_input_tokens` with the previous turn's tail, which is
/// why the size is read from the history and not from the usage.
pub struct FreshInputSpike;

/// A paste is billed at ~one token per four characters; when only its
/// line count is known, ~25 tokens a line (code and logs sit at 10–50).
const PASTE_CHARS_PER_TOKEN: usize = 4;
const PASTE_TOKENS_PER_LINE: usize = 25;
/// A paste this large is a fresh-input spike on its own (≈ 5 k tokens).
const PASTE_SPIKE_CHARS: usize = 5_000 * PASTE_CHARS_PER_TOKEN;
const PASTE_SPIKE_LINES: usize = 5_000 / PASTE_TOKENS_PER_LINE;

/// The paste that came with turn `i`: submitted from two seconds before the
/// turn's first line up to the same margin before the next turn's (a queued
/// steer absorbed mid-turn sits inside that span).
fn paste_for(state: &State, i: usize) -> Option<&crate::history::Paste> {
    let turns = &state.agg.turns;
    let start = |t: &crate::metrics::Turn| {
        t.started_at
            .as_deref()
            .and_then(crate::metrics::cost::parse_ts_ms)
    };
    let from = start(turns.get(i)?)? - 2_000;
    let to = turns
        .get(i + 1)
        .and_then(start)
        .map(|t| t - 2_000)
        .unwrap_or(i64::MAX);
    state.history.paste_between(from, to)
}

/// A paste's tokens: exact-ish from its characters, `≈` from its lines.
fn paste_tokens(p: &crate::history::Paste) -> (u64, bool) {
    if p.chars > 0 {
        ((p.chars / PASTE_CHARS_PER_TOKEN) as u64, false)
    } else {
        ((p.lines * PASTE_TOKENS_PER_LINE) as u64, true)
    }
}

impl Rule for FreshInputSpike {
    fn id(&self) -> &'static str {
        "A11"
    }
    fn name(&self) -> &'static str {
        "A large paste"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "paste",
                tip: "Give Claude the path, not the paste",
                next: "Give the path next time, and let Claude read what it needs.",
                when: "with a path instead",
                why: [
                    "Turn {turn} carried a paste of {lines}.",
                    "That is about *{tokens}* tokens{usd}, and every call re-reads them.",
                    "With a path Claude reads only the part it needs.",
                ],
                body: "Turn {turn} carried a paste of about {tokens} tokens ({lines}){usd}. It was written to the cache on that turn's first call and every later call re-reads it. For a file, give Claude the path and let it read the part it needs; for a log, paste the last 100 lines.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
            Words {
                variant: "",
                tip: "Send less new text at once",
                next: "Give the path next time, and let Claude read what it needs.",
                when: "with a path instead",
                why: [
                    "Turn {turn} sent about *{tokens}* tokens of new input{usd}.",
                    "They stay in context, and every call re-reads them.",
                    "With a path Claude reads only the part it needs.",
                ],
                body: "Turn {turn} sent about {tokens} tokens of uncached input on its first call{usd}, and they stay in context for the rest of the session. For a file, give Claude the path and let it read the part it needs; for a log, paste the last 100 lines.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "fresh-input"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let (t, fresh, approx, paste) = state
            .agg
            .turns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.human && human_turns_since(state, t.number) < 3)
            .filter_map(|(i, t)| {
                let paste = paste_for(state, i);
                let (pasted, approx) = paste.map_or((0, false), paste_tokens);
                let spike = t.first_call_input > 5_000
                    || paste.is_some_and(|p| {
                        p.chars >= PASTE_SPIKE_CHARS
                            || (p.chars == 0 && p.lines >= PASTE_SPIKE_LINES)
                    });
                let fresh = t.first_call_input.max(pasted);
                spike.then_some((t, fresh, approx && pasted > t.first_call_input, paste))
            })
            .max_by_key(|(_, fresh, _, _)| *fresh)?;
        let paid = usd(state, fresh, PriceKind::Input);
        let mut a = Advice::new("A11", "fresh-input", Urgency::Later);
        a.worth = Worth::of(paid, fresh, Per::Once);
        a.headline = match paste {
            Some(p) => format!(
                "Turn {} pasted {}{} tokens ({} lines){}",
                t.number,
                if approx { "≈" } else { "~" },
                fmt::tokens(fresh),
                p.lines,
                usd_label(paid)
            ),
            None => format!(
                "Turn {} sent ~{} tokens of uncached input{}",
                t.number,
                fmt::tokens(fresh),
                usd_label(paid)
            ),
        };
        a.evidence = match paste {
            Some(p) if p.chars > 0 => format!(
                "a {}-line paste ({} chars) was written to the cache on the turn's first call and is re-read by every later one",
                p.lines,
                fmt::tokens(p.chars as u64)
            ),
            Some(_) => "the paste (sized from its +N lines placeholder) was written to the cache on the turn's first call and is re-read by every later one".into(),
            None => format!(
                "the prompt itself (a paste, {} images) was billed fresh on the turn's first call and stays in context",
                t.prompt_images
            ),
        };
        a.action = "for files, give the path and let Claude read the relevant range; for logs, paste the last 100 lines".into();
        a.saving = Saving::OneOff(fresh.saturating_sub(1_000));
        a.window_turns = 3;
        if let Some(p) = paste {
            a.variant = "paste";
            a.hole("lines", count(p.lines, "line", "lines"));
        }
        a.hole("turn", t.number.to_string());
        a.hole("tokens", fmt::tokens(fresh));
        a.hole("usd", about(paid));
        Some(a)
    }
}

/// A12 — median prompt < 32 chars and > 20 human turns in the last hour.
pub struct ChattyTurns;
impl Rule for ChattyTurns {
    fn id(&self) -> &'static str {
        "A12"
    }
    fn name(&self) -> &'static str {
        "Many tiny prompts"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Put several requests in one message",
                next: "Collect what you want to say, then send it once.",
                when: "if you save one turn",
                why: [
                    "You sent *{n}* prompts in the last hour, half of them {median} characters or less.",
                    "Every turn re-reads {ctx} tokens{usd}.",
                    "One longer message pays that once.",
                ],
                body: "You sent {n} prompts in the last hour, with a median of {median} characters. Every turn re-reads the whole {ctx}-token context{usd}, so many small prompts multiply that cost. One message with several instructions pays it once, and usually gets a more coherent answer.",
                fix_prompt: None,
                foot: "a tip, nothing to type · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "chatty"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let now = state.clock_ms();
        let parse = crate::metrics::cost::parse_ts_ms;
        let recent: Vec<_> = state
            .agg
            .turns
            .iter()
            .filter(|t| {
                t.human
                    && t.started_at
                        .as_deref()
                        .and_then(parse)
                        .is_some_and(|s| now - s <= 3_600_000)
            })
            .collect();
        if recent.len() <= 20 {
            return None;
        }
        let mut lens: Vec<usize> = recent.iter().map(|t| t.prompt_chars).collect();
        lens.sort_unstable();
        let median = lens[lens.len() / 2];
        if median >= 32 {
            return None;
        }
        let ctx = state.context().size;
        let paid = usd(state, ctx, PriceKind::CacheRead);
        let mut a = Advice::new("A12", "chatty", Urgency::Later);
        a.worth = Worth::of(paid, ctx, Per::Once);
        a.headline = format!(
            "{} prompts in the last hour, median {median} chars",
            recent.len()
        );
        a.evidence = format!(
            "each turn re-sends the full context ({}{})",
            fmt::tokens(ctx),
            usd_label(paid)
        );
        a.action =
            "batch related instructions into one prompt; queue follow-ups while a turn runs".into();
        a.saving = Saving::Tokens(ctx / 10);
        a.window_turns = recent.len();
        a.hole("n", recent.len().to_string());
        a.hole("median", median.to_string());
        a.hole("ctx", fmt::tokens(ctx));
        a.hole("usd", about(paid));
        Some(a)
    }
}

/// A14 — an Opus subagent that only searched: ≥ 5 search-shaped calls and
/// no edit.
pub struct SubagentModel;
impl Rule for SubagentModel {
    fn id(&self) -> &'static str {
        "A14"
    }
    fn name(&self) -> &'static str {
        "A search agent ran on Opus"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Use Sonnet for search agents",
                next: "Ask for search helpers on Sonnet.",
                when: "if it runs on Sonnet",
                why: [
                    "The {agent} agent made {searches} searches and no edits on Opus.",
                    "That cost about *{opus}*; on Sonnet it is about {sonnet}.",
                    "The main thread can stay on Opus.",
                ],
                body: "The {agent} agent made {searches} searches and no edits on Opus, about {opus}. The same work on Sonnet would have cost about {sonnet}. Search and summary agents rarely need the most capable model; keep Opus for the main thread.",
                fix_prompt: Some("Run search and summary subagents on sonnet (model: \"sonnet\"), keep opus for the main thread."),
                foot: "a tip · goes away after three turns",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "subagent-model"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let ag = state
            .agents
            .values()
            .filter(|a| a.model.contains("opus") && a.edits() == 0 && a.search_calls() >= 5)
            .max_by_key(|a| a.usage.total())?;
        let pricing = state.cost.pricing();
        let paid = pricing.estimate_all(ag.usages(), &ag.model);
        let cheaper = pricing.estimate_all(ag.usages(), "claude-sonnet-5");
        let (opus, sonnet) = (paid.unwrap_or(0.0), cheaper.unwrap_or(0.0));
        // At $5/MTok input-equivalent.
        let saved_tokens = ((opus - sonnet).max(0.0) / 5.0 * 1e6) as u64;
        let mut a = Advice::new("A14", "subagent-model", Urgency::Later);
        a.headline = format!(
            "{} agent {} ran on Opus: {} searches, 0 edits",
            ag.agent_type,
            fmt::clip(&ag.id, 8),
            ag.search_calls()
        );
        a.evidence = format!(
            "{} tokens ≈{}; the same search on Sonnet ≈{}",
            fmt::tokens(ag.usage.total()),
            fmt::usd(opus),
            fmt::usd(sonnet)
        );
        a.action = "give search and summary subagents model: sonnet (or haiku) in the Agent call or the agent's frontmatter".into();
        a.action_text = "Run search and summary subagents on sonnet (model: \"sonnet\"), keep opus for the main thread.".into();
        a.action_kind = ActionKind::Prompt;
        a.saving = Saving::Tokens(saved_tokens.max(1));
        let less = paid.zip(cheaper).map(|(paid, less)| paid - less);
        a.worth = Worth::of(less, 0, Per::Once);
        a.hole("agent", super::ident(&ag.agent_type));
        a.hole("searches", ag.search_calls().to_string());
        a.hole("opus", money(opus));
        a.hole("sonnet", money(sonnet));
        Some(a)
    }
}

/// A48 — money that went to agents whose work did not come back: the
/// agents ledger's waste is ≥ $1 and ≥ 25 % of the agents' spend, over at
/// least two classified agents (agent PRD US-006). Structural evidence
/// only: the task notifications' statuses and result lengths, the
/// workflow journal, the agents' states and the hook spool.
pub struct AgentsWaste;

/// The waste share the rule fires above, and the one it counts as acted
/// below.
const WASTE_FIRE_RATIO: f64 = 0.25;
const WASTE_ACTED_RATIO: f64 = 0.10;
const WASTE_FIRE_USD: f64 = 1.0;

fn waste_figures(
    state: &State,
) -> (
    crate::agent_ledger::Totals,
    Vec<crate::agent_ledger::AgentRow>,
) {
    let rows = crate::agent_ledger::rows(state, crate::agent_ledger::Sort::Waste, false);
    let totals = crate::agent_ledger::totals(&rows);
    (totals, rows)
}

fn waste_ratio(t: &crate::agent_ledger::Totals) -> f64 {
    if t.cost.usd > 0.0 {
        t.waste_usd / t.cost.usd
    } else {
        0.0
    }
}

impl Rule for AgentsWaste {
    fn id(&self) -> &'static str {
        "A48"
    }
    fn name(&self) -> &'static str {
        "Agents that didn't pay off"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Look at why agents failed",
                next: "Open the agents view and see which ones failed.",
                when: "if they had paid off",
                why: [
                    "Agents cost about {total} this session.",
                    "About *{waste}* of it, {share}, brought nothing back.",
                    "A narrower task, or a prompt that asks for a result, usually fixes it.",
                ],
                body: "Agents cost about {total} this session and about {waste} of it ({share}) went to agents whose work did not come back; most of it, about {top_usd}, to {top}. Before launching more of the same kind, open the agents view (6, then Enter) to see why: a prompt that asks for a result, or a narrower task, usually fixes it.",
                fix_prompt: None,
                foot: "goes away when you open the agents view or the waste drops under 10 %",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "agents-waste"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let (t, rows) = waste_figures(state);
        if t.classified < 2
            || t.waste_usd < WASTE_FIRE_USD
            || t.waste_usd < WASTE_FIRE_RATIO * t.cost.usd
        {
            return None;
        }
        // The reason that cost the most, and how many agents share it.
        let (top, top_usd) = crate::agent_ledger::WasteReason::ALL
            .iter()
            .zip(t.waste_by_reason.iter())
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(r, usd)| (*r, *usd))?;
        let top_n = rows
            .iter()
            .filter(|r| r.waste.is_some_and(|w| w.reason == top))
            .count();
        let mut a = Advice::new("A48", "agents-waste", Urgency::Later);
        a.headline = format!(
            "agents wasted ≈{} of ≈{}: {} {} ≈{}",
            fmt::usd(t.waste_usd),
            fmt::usd(t.cost.usd),
            top_n,
            top.label(),
            fmt::usd(top_usd)
        );
        a.evidence = format!(
            "{} of {} agents classified · {:.0} % of agent spend",
            t.classified,
            t.agents,
            waste_ratio(&t) * 100.0
        );
        a.action = "open the agents view (6, Enter) and see which launches did not pay off before launching more".into();
        a.action_text = "6 Enter".into();
        a.action_kind = ActionKind::Key;
        // The tokens the wasted agents spent: what not launching them
        // would have kept.
        let wasted_tokens: u64 = rows
            .iter()
            .filter(|r| r.waste.is_some())
            .map(|r| r.tokens)
            .sum();
        a.saving = Saving::OneOff(wasted_tokens.max(1));
        a.worth = Worth::of(Some(t.waste_usd), wasted_tokens, Per::Once);
        a.retires_on = "the view opened or the waste share under 10 %";
        a.mark = state.agents_view_opens;
        let why = match top {
            crate::agent_ledger::WasteReason::Failed => "failed",
            crate::agent_ledger::WasteReason::Killed => "killed",
            crate::agent_ledger::WasteReason::NoReturn => "no_return",
            crate::agent_ledger::WasteReason::Idle => "idle",
        };
        let why = (
            phrase("A48", "why_one", why),
            phrase("A48", "why_many", why),
        );
        a.hole("total", money(t.cost.usd));
        a.hole("waste", money(t.waste_usd));
        a.hole("share", percent(waste_ratio(&t) * 100.0));
        a.hole("top_usd", money(top_usd));
        a.hole("top", count(top_n, why.0, why.1));
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.agents_view_opens > fired.mark
            || waste_ratio(&waste_figures(state).0) < WASTE_ACTED_RATIO
    }
    fn cooldown_turns(&self) -> usize {
        10
    }
}

/// A17 — the fixed prefix costs ≥ $0.25 per turn at the cache-read price,
/// or, once a `/context` has measured it, is ≥ 50 k tokens. The prefix is
/// paid on every request, so its cost is absolute, not a share of the window
/// (context-residency PRD, decision 9: a share-of-window rule is inert on a
/// 1 m window, a share-of-size rule fires on half of all sessions). The
/// figure is the residency model's — the `/context` table's when one ran,
/// lowered at a boundary that landed below the first call's. The token arm
/// waits for that calibration (PRD §10.6): the raw first call overstates the
/// prefix by a third and runs 47–62 k on a plugin-heavy setup, so an
/// `Estimated` figure over 50 k gets the sources inspector's own invitation
/// to run `/context`, not a nudge. The price arm reads either figure. Acted
/// on when the person opens either inspector (`i`, `m`).
pub struct BigPrefix;

/// The prefix size A17 fires at when the price arm does not — compared
/// only against a calibrated prefix (`Mode::Calibrated`, a `/context` ran).
pub const PREFIX_TOKENS: u64 = 50_000;

impl Rule for BigPrefix {
    fn id(&self) -> &'static str {
        "A17"
    }
    fn name(&self) -> &'static str {
        "Heavy always-on context"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Trim what every request carries",
                next: "Type */context* and see what takes the most room.",
                when: "if you cut a fifth",
                why: [
                    "Every request starts with the same *{prefix}* tokens.",
                    "{each}",
                    "A shorter CLAUDE.md and fewer tools make every call smaller.",
                ],
                body: "Every request starts with the same {prefix} tokens: system prompt, CLAUDE.md, tool schemas, skills and plugins. Even as a cache read that costs about {per_turn} a turn at {calls} per turn.{biggest} /context shows what fills it, and i on the Context panel of cctop run breaks the prefix down. Then trim CLAUDE.md, move rarely used rules into skills, and turn off the MCP servers (/mcp) and plugins (/plugin) this project doesn't use.",
                fix_prompt: None,
                foot: "goes away when you open the breakdown (i or m on Context in cctop run)",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "prefix-tip"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Later
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let r = state.residency();
        let prefix = r.prefix;
        if prefix == 0 {
            return None;
        }
        let cpt = calls_per_turn(state);
        let per_turn_tokens = (prefix as f64 * cpt) as u64;
        let per_turn_usd = usd(state, per_turn_tokens, PriceKind::CacheRead);
        let calibrated = matches!(r.mode, Mode::Calibrated { .. });
        if per_turn_usd.is_none_or(|u| u < 0.25) && !(calibrated && prefix >= PREFIX_TOKENS) {
            return None;
        }
        let rows = state.prefix.rows(prefix, state.requests.latest_shape());
        let biggest = rows
            .iter()
            .find(|r| r.kind != crate::prefix::Kind::Other && r.name != crate::prefix::DEFERRED_ROW)
            .map(|r| format!("largest: {} ({})", r.name, fmt::tokens(r.tokens_est)))
            .unwrap_or_else(|| "press i on Context for the breakdown".into());
        let captured = state
            .prefix
            .context_capture
            .as_ref()
            .map(|c| format!(" · /context: {} used", fmt::tokens(c.used_tokens)))
            .unwrap_or_default();
        let mut a = Advice::new("A17", "prefix-tip", Urgency::Later);
        a.headline = format!(
            "Fixed prefix {} tokens ≈{}/turn at {cpt:.0} calls",
            fmt::tokens(prefix),
            per_turn_usd.map(fmt::usd).unwrap_or_else(|| "?".into())
        );
        a.evidence = format!("{biggest}{captured}");
        a.action =
            "/context or i on Context shows the prefix; trim CLAUDE.md, move rarely-used rules to skills, turn off unused MCP servers and plugins"
                .into();
        a.action_text = "/context".into();
        a.action_kind = ActionKind::Slash;
        // Assumes a fifth of the prefix is trimmable.
        a.saving = Saving::Tokens(per_turn_tokens / 5);
        let fifth = per_turn_usd.map(|usd| usd / 5.0);
        a.worth = Worth::of(fifth, per_turn_tokens / 5, Per::Turn);
        a.retires_on = "an inspector opened (i or m on Context)";
        a.mark = state.inspector_opens;
        a.hole("prefix", fmt::tokens(prefix));
        a.hole(
            "per_turn",
            per_turn_usd.map(money).unwrap_or_else(|| "?".into()),
        );
        a.hole(
            "each",
            match per_turn_usd {
                Some(usd) => format!("That costs about {} per turn.", money(usd)),
                None => "Every call re-reads them.".to_string(),
            },
        );
        a.hole("calls", count(cpt.round() as usize, "call", "calls"));
        a.hole(
            "biggest",
            rows.iter()
                .find(|r| {
                    r.kind != crate::prefix::Kind::Other && r.name != crate::prefix::DEFERRED_ROW
                })
                .map(|r| {
                    format!(
                        " The largest part is {} ({} tokens).",
                        super::ident(&r.name),
                        fmt::tokens(r.tokens_est)
                    )
                })
                .unwrap_or_default(),
        );
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.inspector_opens > fired.mark
    }
    /// Once per session (PRD §4.5): the prefix moves within a session, but
    /// the lever — which servers and files are always on — does not.
    fn cooldown_turns(&self) -> usize {
        usize::MAX / 2
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{prompt, response, tool};
    use super::super::witness::{self, *};
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;
    use crate::ui::state::tests_support::fixture_state;

    #[test]
    fn a01_named_cache_miss_within_three_turns() {
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"c","model":"claude-opus-5","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":427000},"diagnostics":{"cache_miss_reason":{"type":"model_changed","cache_missed_input_tokens":427000}}}}"#).unwrap());
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(
            a.headline
                .starts_with("cache miss: model → opus-5 · 427k re-written ≈$"),
            "{}",
            a.headline
        );
        assert_eq!(a.saving, Saving::OneOff(427_000));
        assert_eq!(a.urgency, Urgency::Later);
        // A tip: the full words say what changed and the habit; got it.
        assert_eq!(a.name, "The cache was rebuilt");
        assert!(
            a.body.starts_with("At turn 1 the model changed, so 427k cached tokens were written again at the cache-write price, about $"),
            "{}",
            a.body
        );
        assert!(a
            .body
            .ends_with("switch right after /clear while the context is small."));
        assert_eq!(
            a.actions.iter().map(|x| x.kind.id()).collect::<Vec<_>>(),
            ["read"]
        );
        // Three human turns later it is history.
        for i in 1..=3 {
            s.apply(&prompt(&format!("2026-01-01T00:0{i}:00Z")));
            s.apply(&response(
                &format!("m{i}"),
                &format!("2026-01-01T00:0{i}:01Z"),
                10,
                0,
                100_000,
            ));
        }
        assert!(CacheMiss.evaluate(&s).is_none());
        // A small miss (< 20 k) is an Events row only; the old byte heuristic is gone.
        let mut small = State::new(Pricing::bundled());
        small.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"c","model":"claude-opus-5","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":5000},"diagnostics":{"cache_miss_reason":{"type":"tools_changed"}}}}"#).unwrap());
        assert!(CacheMiss.evaluate(&small).is_none());
        for i in 0..5 {
            small.apply(&prompt("2026-01-01T00:00:00Z"));
            small.apply(&response(
                &format!("w{i}"),
                "2026-01-01T00:00:01Z",
                100,
                50_000,
                10_000,
            ));
        }
        assert!(
            CacheMiss.evaluate(&small).is_none(),
            "cache writes alone never fire A01 now"
        );
        assert!(CacheMiss.evaluate(&fixture_state()).is_none());
    }

    /// A state whose second request missed with a named `kind`, 30 k re-written,
    /// the tool list going from `old` to `new` between the two requests.
    fn miss_state(kind: &str, old: &[&str], new: &[&str], gap_ts: &str) -> State {
        let tools = |names: &[&str]| {
            names
                .iter()
                .map(|n| format!(r#"{{"name":"{n}","description":"d","input_schema":{{}}}}"#))
                .collect::<Vec<_>>()
                .join(",")
        };
        let req = |shape: &str, ts: &str| {
            format!(
                r#"{{"type":"api-request","querySource":"repl_main_thread","shapeHash":"{shape}","params":{{"model":"claude-opus-5","betas":["b"],"max_tokens":64000,"output_config":{{"effort":"high"}}}},"keep":4,"tail":["h"],"cacheControl":[],"timestamp":"{ts}"}}"#
            )
        };
        let shape = |h: &str, names: &[&str]| {
            format!(
                r#"{{"type":"api-request-shape","shapeHash":"{h}","shape":{{"system":[{{"type":"text","text":"xx"}}],"tools":[{}]}},"timestamp":"2026-01-01T00:00:00Z"}}"#,
                tools(names)
            )
        };
        let reply = |id: &str, read: u64, create: u64, ts: &str, reason: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","requestId":"r-{id}","message":{{"id":"{id}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1,"cache_read_input_tokens":{read},"cache_creation_input_tokens":{create}}}{reason}}}}}"#
            )
        };
        let named = format!(
            r#","diagnostics":{{"cache_miss_reason":{{"type":"{kind}","cache_missed_input_tokens":30000}}}}"#
        );
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        for l in [
            shape("s1", old),
            shape("s2", new),
            req("s1", "2026-01-01T00:00:01Z"),
            reply("a", 0, 40_000, "2026-01-01T00:00:02Z", ""),
            req("s2", gap_ts),
            reply("b", 5_000, 30_000, gap_ts, &named),
        ] {
            s.apply(&Line::parse(&l).unwrap());
        }
        s
    }

    #[test]
    fn a01_names_the_located_tool() {
        let s = miss_state(
            "tools_changed",
            &["Bash"],
            &["Bash", "mcp__x__find"],
            "2026-01-01T00:00:10Z",
        );
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("+mcp__x__find"), "{}", a.headline);
        assert!(
            a.evidence.contains("tools changed: +mcp__x__find −0"),
            "{}",
            a.evidence
        );
        assert!(
            a.evidence.contains("located: tools_changed"),
            "{}",
            a.evidence
        );
    }

    fn config_change(at: &str, source: &str) -> crate::hooks::HookEvent {
        crate::hooks::HookEvent {
            at: crate::metrics::cost::parse_ts_ms(at).unwrap(),
            event: "ConfigChange".into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload: serde_json::json!({"source": source, "file_path": "/p/.claude/settings.json"}),
        }
    }

    #[test]
    fn config_change_marks_next_miss() {
        let mut s = miss_state(
            "tools_changed",
            &["Bash"],
            &["Bash", "mcp__x__find"],
            "2026-01-01T00:00:10Z",
        );
        // Not marked before any ConfigChange.
        let plain = CacheMiss.evaluate(&s).expect("fires");
        assert!(!plain.evidence.contains("after settings change"));
        s.apply_hook(&config_change("2026-01-01T00:00:05Z", "project_settings"));
        let miss = s.requests.miss_for("b").expect("located");
        assert_eq!(
            miss.after_config_change.as_deref(),
            Some("project_settings")
        );
        assert_eq!(
            s.agg.cache_misses[0].after_config_change.as_deref(),
            Some("project_settings")
        );
        assert!(s
            .events
            .iter()
            .any(|e| e.text == "settings changed · settings.json (project_settings)"));
        let a = CacheMiss.evaluate(&s).expect("fires");
        // The tail is never cut, and the headline stays inside the coach width.
        assert!(
            a.headline.ends_with(" · 30k re-written ≈$0.19"),
            "{}",
            a.headline
        );
        assert!(2 + a.headline.chars().count() <= crate::coach::WIDTH);
        assert!(
            a.evidence
                .starts_with("after settings change · tools_changed"),
            "{}",
            a.evidence
        );
    }

    #[test]
    fn config_change_marks_only_the_first_miss_and_not_one_before() {
        let mut s = miss_state(
            "tools_changed",
            &["Bash"],
            &["Bash", "mcp__x__find"],
            "2026-01-01T00:00:10Z",
        );
        // After the miss: it was not caused by this change.
        s.apply_hook(&config_change("2026-01-01T00:00:20Z", "user_settings"));
        assert_eq!(s.requests.miss_for("b").unwrap().after_config_change, None);
        // A second change between: the miss belongs to the later one.
        s.apply_hook(&config_change("2026-01-01T00:00:03Z", "skills"));
        s.apply_hook(&config_change("2026-01-01T00:00:08Z", "project_settings"));
        assert_eq!(
            s.requests
                .miss_for("b")
                .unwrap()
                .after_config_change
                .as_deref(),
            Some("project_settings")
        );
    }

    /// Three main-thread responses on one shape: `a` creates the cache, then
    /// each `(id, read, create, ts, named)` follows.
    fn chain_state(steps: &[(&str, u64, u64, &str, bool)]) -> State {
        let req = |ts: &str| {
            format!(
                r#"{{"type":"api-request","querySource":"repl_main_thread","shapeHash":"s1","params":{{"model":"claude-opus-5","betas":["b"],"max_tokens":64000,"output_config":{{"effort":"high"}}}},"keep":4,"tail":["h"],"cacheControl":[],"timestamp":"{ts}"}}"#
            )
        };
        let reply = |id: &str, read: u64, create: u64, ts: &str, named: bool| {
            let extra = if named {
                r#","diagnostics":{"cache_miss_reason":{"type":"tools_changed","cache_missed_input_tokens":30000}}"#
            } else {
                ""
            };
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","requestId":"r-{id}","message":{{"id":"{id}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1,"cache_read_input_tokens":{read},"cache_creation_input_tokens":{create}}}{extra}}}}}"#
            )
        };
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(
            &Line::parse(r#"{"type":"api-request-shape","shapeHash":"s1","shape":{"system":[{"type":"text","text":"xx"}],"tools":[]},"timestamp":"2026-01-01T00:00:00Z"}"#)
                .unwrap(),
        );
        s.apply(&Line::parse(&req("2026-01-01T00:00:01Z")).unwrap());
        s.apply(&Line::parse(&reply("a", 0, 40_000, "2026-01-01T00:00:02Z", false)).unwrap());
        for (id, read, create, ts, named) in steps {
            s.apply(&Line::parse(&req(ts)).unwrap());
            s.apply(&Line::parse(&reply(id, *read, *create, ts, *named)).unwrap());
        }
        s
    }

    #[test]
    fn config_change_marks_only_the_first_request_when_it_missed() {
        // change -> hit -> miss: the miss is not the first request after.
        let mut s = chain_state(&[
            ("h", 40_000, 100, "2026-01-01T00:00:07Z", false),
            ("b", 5_000, 30_000, "2026-01-01T00:00:12Z", true),
        ]);
        s.apply_hook(&config_change("2026-01-01T00:00:05Z", "project_settings"));
        assert_eq!(s.agg.cache_misses.len(), 1);
        assert_eq!(s.agg.cache_misses[0].after_config_change, None);
        assert_eq!(s.requests.miss_for("b").unwrap().after_config_change, None);
        // change -> miss (named): marked.
        let mut s = chain_state(&[("b", 5_000, 30_000, "2026-01-01T00:00:12Z", true)]);
        s.apply_hook(&config_change("2026-01-01T00:00:05Z", "project_settings"));
        assert_eq!(
            s.agg.cache_misses[0].after_config_change.as_deref(),
            Some("project_settings")
        );
    }

    #[test]
    fn config_change_does_not_claim_an_expired_cache() {
        // Twenty minutes idle on an unchanged prefix: the TTL, not the change.
        let mut s = chain_state(&[("b", 0, 40_000, "2026-01-01T00:20:00Z", false)]);
        s.apply_hook(&config_change("2026-01-01T00:00:05Z", "project_settings"));
        let m = s.requests.miss_for("b").expect("a miss");
        assert!(
            matches!(m.cause, crate::requests::LocatedCause::Expired { .. }),
            "{:?}",
            m.cause
        );
        assert_eq!(m.after_config_change, None);
        assert!(s
            .agg
            .cache_misses
            .iter()
            .all(|m| m.after_config_change.is_none()));
    }

    #[test]
    fn a01_falls_back_when_unlocated() {
        // A transcript before 2.1.302: no request lines, so nothing is located.
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"c","model":"claude-opus-5","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":30000},"diagnostics":{"cache_miss_reason":{"type":"tools_changed","cache_missed_input_tokens":30000}}}}"#).unwrap());
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tool list changed"), "{}", a.headline);
        assert!(!a.evidence.contains("located:"), "{}", a.evidence);
    }

    fn unlocated_miss(kind: &str) -> State {
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{{"id":"c","model":"claude-opus-5","content":[],"usage":{{"input_tokens":2,"cache_creation_input_tokens":30000}},"diagnostics":{{"cache_miss_reason":{{"type":"{kind}","cache_missed_input_tokens":30000}}}}}}}}"#)).unwrap());
        s
    }

    /// The status line's last miss, with the cause it names (no clock).
    fn shim_miss(s: &mut State, cause: &str) {
        s.cache.from_shim = true;
        s.cache.last_miss_cause = Some(cause.to_string());
        s.cache.last_miss_causes = vec![cause.to_string()];
    }

    #[test]
    fn a01_shim_cause_list_gates_each_delta() {
        // Two causes: the shim's first is not the one that matters.
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "system_prompt_changed");
        s.cache.last_miss_causes = vec!["system_prompt_changed".into(), "tools_changed".into()];
        s.cache.last_miss_tools_added = Some(1);
        s.cache.last_miss_tools_removed = Some(0);
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tools +1 −0"), "{}", a.headline);
        // system_prompt_changed alone: the system delta on a messages_changed
        // miss, never tool counts.
        let mut s = unlocated_miss("messages_changed");
        shim_miss(&mut s, "system_prompt_changed");
        s.cache.last_miss_tools_added = Some(3);
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("system −800 chars"), "{}", a.headline);
        assert!(!a.headline.contains("tools +3"), "{}", a.headline);
        // The same cause on a tools_changed miss: no tools delta (the shim
        // did not name tools_changed), the system one still applies.
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "system_prompt_changed");
        s.cache.last_miss_tools_added = Some(3);
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(!a.headline.contains("tools +3"), "{}", a.headline);
        assert!(a.headline.contains("system −800 chars"), "{}", a.headline);
        // A model change takes neither.
        let mut s = unlocated_miss("model_changed");
        shim_miss(&mut s, "system_prompt_changed");
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(!a.headline.contains("system −800"), "{}", a.headline);
    }

    #[test]
    fn a01_ignores_shim_deltas_that_do_not_match() {
        // Kind mismatch: a rewritten-messages miss never gets tool counts.
        let mut s = unlocated_miss("messages_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_tools_added = Some(2);
        s.cache.last_miss_tools_removed = Some(0);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(!a.headline.contains("tools +2"), "{}", a.headline);
        assert!(
            a.headline.contains("an earlier message changed"),
            "{}",
            a.headline
        );
        // The shim's cause names a different miss.
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "messages_rewritten");
        s.cache.last_miss_tools_added = Some(2);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tool list changed"), "{}", a.headline);
        // Time mismatch: the shim's miss is an hour later than the transcript's.
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_tools_added = Some(2);
        let at = crate::metrics::cost::parse_ts_ms("2026-01-01T00:00:03Z").unwrap();
        s.cache.last_miss_at_ms = Some(at + 3_600_000);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tool list changed"), "{}", a.headline);
        // Within two minutes it matches.
        s.cache.last_miss_at_ms = Some(at + 60_000);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tools +2 −0"), "{}", a.headline);
    }

    #[test]
    fn a01_not_the_newest_miss_without_clocks() {
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_tools_added = Some(2);
        // A newer named miss exists (too small to fire A01 itself).
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:05Z","message":{"id":"d","model":"claude-opus-5","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":3000},"diagnostics":{"cache_miss_reason":{"type":"messages_changed","cache_missed_input_tokens":3000}}}}"#).unwrap());
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tool list changed"), "{}", a.headline);
    }

    #[test]
    fn a01_model_change_ignores_shim_deltas() {
        let mut s = unlocated_miss("model_changed");
        shim_miss(&mut s, "model_changed");
        s.cache.last_miss_tools_added = Some(2);
        s.cache.last_miss_system_delta = Some(1200);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("model →"), "{}", a.headline);
    }

    #[test]
    fn a01_tools_and_system_clip_with_the_short_lead_in() {
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_tools_added = Some(2);
        s.cache.last_miss_tools_removed = Some(0);
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(
            a.headline.starts_with("miss: tools +2 −0"),
            "{}",
            a.headline
        );
        assert!(
            a.headline.chars().count() + 2 <= crate::coach::WIDTH,
            "{}",
            a.headline
        );
        assert!(a.headline.contains('…'), "{}", a.headline);
        assert!(
            a.headline.ends_with(" · 30k re-written ≈$0.19"),
            "{}",
            a.headline
        );
    }

    #[test]
    fn a01_uses_shim_deltas_when_unlocated() {
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_tools_added = Some(2);
        s.cache.last_miss_tools_removed = Some(0);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("tools +2 −0"), "{}", a.headline);
        assert!(
            a.headline.ends_with(" · 30k re-written ≈$0.19"),
            "{}",
            a.headline
        );
        assert!(a.headline.chars().count() + 2 <= crate::coach::WIDTH);
    }

    #[test]
    fn a01_system_delta() {
        let mut s = unlocated_miss("tools_changed");
        shim_miss(&mut s, "tools_changed");
        s.cache.last_miss_system_delta = Some(-800);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("system −800 chars"), "{}", a.headline);
        s.cache.last_miss_system_delta = Some(1200);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("system +1.2k chars"), "{}", a.headline);
    }

    #[test]
    fn a01_located_beats_shim() {
        let mut s = miss_state(
            "tools_changed",
            &["Bash"],
            &["Bash", "mcp__x__find"],
            "2026-01-01T00:00:10Z",
        );
        s.cache.last_miss_tools_added = Some(5);
        s.cache.last_miss_tools_removed = Some(0);
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.headline.contains("+mcp__x__find"), "{}", a.headline);
        assert!(!a.headline.contains("tools +5"), "{}", a.headline);
    }

    #[test]
    fn a01_cuts_long_names() {
        let s = miss_state(
            "tools_changed",
            &["Bash"],
            &[
                "Bash",
                "mcp__some_long_server__some_long_tool",
                "mcp__other__a",
                "mcp__other__b",
            ],
            "2026-01-01T00:00:10Z",
        );
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(
            a.headline.chars().count() + 2 <= crate::coach::WIDTH,
            "{}",
            a.headline
        );
        assert!(a.headline.contains('…'), "{}", a.headline);
        assert!(
            a.headline.ends_with(" · 30k re-written ≈$0.19"),
            "tail must be uncut: {}",
            a.headline
        );
    }

    #[test]
    fn a01_action_follows_the_located_cause() {
        // The API says tools_changed, the chain found the system prompt moved.
        let sys = miss_state_system();
        let a = CacheMiss.evaluate(&sys).expect("fires");
        assert!(a.headline.contains("system block"), "{}", a.headline);
        assert!(
            a.action.starts_with("the system prompt changed"),
            "{}",
            a.action
        );
    }

    #[test]
    fn a01_action_for_a_params_change_follows_the_field() {
        // The effort differs between the two requests; same shape.
        let req = |effort: &str, ts: &str| {
            format!(
                r#"{{"type":"api-request","querySource":"repl_main_thread","shapeHash":"s1","params":{{"model":"claude-opus-5","betas":["b"],"max_tokens":64000,"output_config":{{"effort":"{effort}"}}}},"keep":4,"tail":["h"],"cacheControl":[],"timestamp":"{ts}"}}"#
            )
        };
        let reply = |id: &str, read: u64, create: u64, ts: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","requestId":"r-{id}","message":{{"id":"{id}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1,"cache_read_input_tokens":{read},"cache_creation_input_tokens":{create}}},"diagnostics":{{"cache_miss_reason":{{"type":"model_changed","cache_missed_input_tokens":30000}}}}}}}}"#
            )
        };
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        for l in [
            req("high", "2026-01-01T00:00:01Z"),
            reply("a", 0, 40_000, "2026-01-01T00:00:02Z"),
            req("max", "2026-01-01T00:00:10Z"),
            reply("b", 5_000, 30_000, "2026-01-01T00:00:10Z"),
        ] {
            s.apply(&Line::parse(&l).unwrap());
        }
        let a = CacheMiss.evaluate(&s).expect("fires");
        assert!(a.evidence.contains("effort high→max"), "{}", a.evidence);
        assert!(a.action.starts_with("an effort change"), "{}", a.action);
    }

    /// Like `miss_state`, but the second request's first system block grew.
    fn miss_state_system() -> State {
        let shape = |h: &str, n: usize| {
            format!(
                r#"{{"type":"api-request-shape","shapeHash":"{h}","shape":{{"system":[{{"type":"text","text":"{}"}}],"tools":[]}},"timestamp":"2026-01-01T00:00:00Z"}}"#,
                "x".repeat(n)
            )
        };
        let req = |h: &str, ts: &str| {
            format!(
                r#"{{"type":"api-request","querySource":"repl_main_thread","shapeHash":"{h}","params":{{"model":"claude-opus-5","betas":["b"],"max_tokens":64000,"output_config":{{"effort":"high"}}}},"keep":4,"tail":["h"],"cacheControl":[],"timestamp":"{ts}"}}"#
            )
        };
        let reply = |id: &str, read: u64, create: u64, ts: &str, extra: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","requestId":"r-{id}","message":{{"id":"{id}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1,"cache_read_input_tokens":{read},"cache_creation_input_tokens":{create}}}{extra}}}}}"#
            )
        };
        let named = r#","diagnostics":{"cache_miss_reason":{"type":"tools_changed","cache_missed_input_tokens":30000}}"#;
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        for l in [
            shape("s1", 10),
            shape("s2", 1300),
            req("s1", "2026-01-01T00:00:01Z"),
            reply("a", 0, 40_000, "2026-01-01T00:00:02Z", ""),
            req("s2", "2026-01-01T00:00:10Z"),
            reply("b", 5_000, 30_000, "2026-01-01T00:00:10Z", named),
        ] {
            s.apply(&Line::parse(&l).unwrap());
        }
        s
    }

    /// What `/context` printed, as Claude Code records it: a `local_command`
    /// stdout with one `Name: Nk tokens` line per category.
    fn context_table(ts: &str, categories: &[(&str, &str)]) -> Line {
        use std::fmt::Write;
        let rows = categories
            .iter()
            .fold(String::new(), |mut rows, (name, tokens)| {
                let _ = write!(rows, "\\n  {name}: {tokens} tokens (1.0%)");
                rows
            });
        Line::parse(&format!(
            r#"{{"type":"system","subtype":"local_command","timestamp":"{ts}","content":"<local-command-stdout> Context Usage\n  claude-opus-5\n  88.7k/1m tokens (9%){rows}\n</local-command-stdout>"}}"#
        ))
        .unwrap()
    }

    /// Two turns on a raw first-call prefix of 60 k.
    fn sixty_k() -> State {
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(&response("m1", "2026-01-01T00:00:05Z", 10, 60_000, 0));
        s.apply(&prompt("2026-01-01T00:01:00Z"));
        s.apply(&response("m2", "2026-01-01T00:01:05Z", 10, 0, 60_010));
        s
    }

    #[test]
    fn a17_fires_from_a_calibrated_50k_prefix_and_retires_when_an_inspector_opens() {
        // Decision 9 (context-residency PRD): the prefix is paid on every
        // request, so the rule fires on an absolute size, below the price
        // arm — but only on the figure a /context measured (§10.6): the raw
        // first call overstates it by a third.
        let mut s = sixty_k();
        s.apply(&context_table(
            "2026-01-01T00:01:10Z",
            &[
                ("System prompt", "10k"),
                ("System tools", "45k"),
                ("Messages", "5k"),
            ],
        ));
        assert!(matches!(s.residency().mode, Mode::Calibrated { .. }));
        let a = BigPrefix
            .evaluate(&s)
            .expect("a calibrated 55k prefix fires");
        assert!(
            a.headline.starts_with("Fixed prefix 55k tokens"),
            "{}",
            a.headline
        );
        assert!(a.evidence.ends_with("/context: 88k used"), "{}", a.evidence);
        assert_eq!(a.retires_on, "an inspector opened (i or m on Context)");
        assert!(!BigPrefix.acted(&s, &a));
        s.inspector_opens += 1;
        assert!(BigPrefix.acted(&s, &a), "opening i or m is the act");
        // The same raw 60k, calibrated to fixture D's 46.2k: under the
        // threshold, quiet.
        let mut d = sixty_k();
        d.apply(&context_table(
            "2026-01-01T00:01:10Z",
            &[
                ("System prompt", "10.2k"),
                ("System tools", "31.2k"),
                ("Skills", "4.8k"),
                ("Messages", "42.9k"),
            ],
        ));
        assert_eq!(d.residency().prefix, 46_200);
        assert!(BigPrefix.evaluate(&d).is_none());
        // No /context: the raw 60k is an estimate, and the token arm waits.
        // The sources inspector's footer invites the /context instead.
        let e = sixty_k();
        assert_eq!(e.residency().mode, Mode::Estimated);
        assert_eq!(e.residency().prefix, 60_000);
        assert!(BigPrefix.evaluate(&e).is_none());
    }

    #[test]
    fn a02_cache_expiry_is_a_three_turn_post_mortem() {
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        s.apply(&response("m1", "2026-01-01T00:00:05Z", 10, 100_000, 0));
        // 12 minutes later (TTL 5 min): full re-write.
        s.apply(&prompt("2026-01-01T00:12:00Z"));
        s.apply(&response("m2", "2026-01-01T00:12:05Z", 10, 100_000, 0));
        let a = CacheExpiry.evaluate(&s).expect("fires");
        assert_eq!(a.evidence, "11:55 idle > 5 min TTL");
        assert!(
            a.headline
                .starts_with("Cache expired before turn 2 · 100k re-written"),
            "{}",
            a.headline
        );
        assert_eq!(a.saving, Saving::OneOff(100_000));
        for i in 0..3 {
            s.apply(&prompt(&format!("2026-01-01T00:1{i}:30Z")));
            s.apply(&response(
                &format!("w{i}"),
                &format!("2026-01-01T00:1{i}:31Z"),
                10,
                500,
                100_000,
            ));
        }
        assert!(CacheExpiry.evaluate(&s).is_none(), "retired after 3 turns");
        // Warm follow-up within TTL: no advice.
        let mut ok = State::new(Pricing::bundled());
        ok.apply(&prompt("2026-01-01T00:00:00Z"));
        ok.apply(&response("m1", "2026-01-01T00:00:05Z", 10, 100_000, 0));
        ok.apply(&prompt("2026-01-01T00:02:00Z"));
        ok.apply(&response("m2", "2026-01-01T00:02:05Z", 10, 500, 100_000));
        assert!(CacheExpiry.evaluate(&ok).is_none());
    }

    #[test]
    fn a03_runaway_result_uses_context_thresholds_since_the_boundary() {
        // Two 5k results of one tool: 10k, below 15 % of a 1M window → quiet.
        let mut s = State::new(Pricing::bundled());
        for i in 0..2 {
            for l in tool(
                &format!("t{i}"),
                "2026-01-01T00:00:00Z",
                "Bash",
                "ls -R",
                20_000,
            ) {
                s.apply(&l);
            }
        }
        assert!(RunawayResult.evaluate(&s).is_none(), "10k of 1M");
        // One 12k result fires on its own.
        for l in tool(
            "big",
            "2026-01-01T00:00:10Z",
            "Bash",
            "find / -name x",
            48_000,
        ) {
            s.apply(&l);
        }
        let a = RunawayResult.evaluate(&s).expect("fires");
        assert!(
            a.headline
                .starts_with("`find` pushed 12k tokens into context"),
            "{}",
            a.headline
        );
        assert!(
            a.evidence
                .starts_with("Bash results: 22k since the last boundary (2 % of the window)"),
            "{}",
            a.evidence
        );
        assert_eq!(a.saving, Saving::Tokens(22_000));
        // On a 200k window the tool-type threshold (15 % = 30k) fires.
        let mut h = State::new(Pricing::bundled());
        h.apply(&prompt("2026-01-01T00:00:00Z"));
        for i in 0..4 {
            for l in tool(
                &format!("g{i}"),
                "2026-01-01T00:00:02Z",
                "Grep",
                "todo",
                32_000,
            ) {
                h.apply(&l);
            }
        }
        // The session's model decides the window: haiku, 200k.
        h.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{"id":"p1","model":"claude-haiku-4-5","content":[],"usage":{"cache_read_input_tokens":1000,"input_tokens":10}}}"#).unwrap());
        let a = RunawayResult.evaluate(&h).expect("fires");
        assert_eq!(
            a.headline,
            "Grep results: 32k since the last boundary (16 % of the window)"
        );
        assert!(
            a.evidence.starts_with("biggest: `Grep` pushed 8.0k tokens"),
            "{}",
            a.evidence
        );
        // A cleared result no longer counts.
        let mut c = State::new(Pricing::bundled());
        c.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"id":"x","model":"claude-opus-5","content":[{"type":"tool_use","id":"x","name":"Bash","input":{"command":"cat big"}}],"usage":{"output_tokens":1}}}"#).unwrap());
        c.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"x","content":"[Old tool result content cleared]"}]}}"#).unwrap());
        assert!(RunawayResult.evaluate(&c).is_none());
    }

    #[test]
    fn a04_rereads_and_edit_reread_edit_churn() {
        let mut s = a04_reads();
        let a = Rereads.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "render.rs was read 3× with no edit in between");
        assert_eq!(a.saving, Saving::Tokens(2_000));
        for l in tool("e1", "2026-01-01T00:00:00Z", "Edit", "/p/src/render.rs", 10) {
            s.apply(&l);
        }
        assert!(Rereads.evaluate(&s).is_none(), "an edit resets the run");
        // edit → re-read → edit, twice: the churn headline.
        let s = a04_churn();
        let a = Rereads.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "render.rs: edit → re-read → edit ×2");
        assert_eq!(a.action_kind, ActionKind::Prompt);
        assert!(a.action_text.starts_with("After an Edit"));
    }

    #[test]
    fn of_two_files_alike_the_one_read_more_stands_out() {
        for (churn, since) in [(4, 0), (0, 3)] {
            let mut files = crate::files::Files::default();
            for (path, reads) in [("/p/a.rs", 60), ("/p/b.rs", 21)] {
                let mut f = crate::files::FileStats::default();
                f.path = path.into();
                (f.reads, f.edit_reread_edit, f.reads_since_edit) = (reads, churn, since);
                files.files.insert(f.path.clone(), f);
            }
            assert_eq!(reread(&files).unwrap().0.path, "/p/a.rs");
        }
    }

    #[test]
    fn a25_explore_run_is_bash_aware_and_retires_on_an_agent_spawn() {
        let mut s = a25();
        let a = ExploreRun.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "EXPLORING ×8 · +24k ctx this run");
        assert_eq!(a.urgency, Urgency::Next);
        assert_eq!(a.action_kind, ActionKind::Prompt);
        assert!(!ExploreRun.acted(&s, &a));
        // 8 calls but only 8k of context: quiet. 6 calls with 30k: fires.
        let mut small = State::new(Pricing::bundled());
        for i in 0..8 {
            for l in tool(
                &format!("g{i}"),
                "2026-01-01T00:00:00Z",
                "Read",
                "/p/f.rs",
                4_000,
            ) {
                small.apply(&l);
            }
        }
        assert!(ExploreRun.evaluate(&small).is_none());
        let mut six = State::new(Pricing::bundled());
        for i in 0..6 {
            for l in tool(
                &format!("g{i}"),
                "2026-01-01T00:00:00Z",
                "Read",
                "/p/f.rs",
                20_000,
            ) {
                six.apply(&l);
            }
        }
        assert!(ExploreRun.evaluate(&six).is_some());
        // An Agent spawn counts as acted; an Edit ends the run.
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:05Z","message":{"id":"ag","model":"claude-opus-5","content":[{"type":"tool_use","id":"ag","name":"Agent","input":{"prompt":"x","subagent_type":"Explore"}}],"usage":{"output_tokens":1}}}"#).unwrap());
        assert!(ExploreRun.acted(&s, &a));
        assert!(
            ExploreRun.evaluate(&s).is_none(),
            "the Agent call ended the run"
        );
        for l in tool("e", "2026-01-01T00:00:06Z", "Edit", "/p/f.rs", 10) {
            six.apply(&l);
        }
        assert!(ExploreRun.evaluate(&six).is_none());
    }

    #[test]
    fn a07_idle_mcp_and_unused_plugin() {
        let mut s = a07_mcp();
        let a = IdleMcp.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "mcp:playwright idle for 25:00");
        assert!(
            a.evidence.starts_with("2 tool schemas ≈ 3.0k tokens"),
            "{}",
            a.evidence
        );
        assert_eq!(a.saving, Saving::Tokens(3_000));
        // A recent call keeps it quiet.
        for l in tool(
            "m1",
            "2026-01-01T00:20:00Z",
            "mcp__playwright__click",
            "x",
            10,
        ) {
            s.apply(&l);
        }
        assert!(IdleMcp.evaluate(&s).is_none());
        // An enabled plugin unused for 38 startups with 4k always-on tokens.
        let p = a07_plugin();
        let a = IdleMcp.evaluate(&p).expect("fires");
        assert_eq!(
            a.headline,
            "plugin frontend-design: 4.1k always-on tokens, unused for 38 startups"
        );
        assert_eq!(a.action_text, "/plugin");
    }

    #[test]
    fn a08_thinking_share_on_edit_heavy_turns_prices_the_effort_step() {
        let think = |id: &str, out: u64, thinking: u64| {
            witness::think(id, "claude-sonnet-5", out, thinking)
        };
        let mut s = a08_sonnet();
        let a = ThinkingShare.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline,
            "60 % of output is thinking on edit-heavy turns (effort high)"
        );
        assert!(a.evidence.ends_with("5 edits in 5 calls"), "{}", a.evidence);
        assert_eq!(a.action_text, "/effort medium");
        assert!(
            a.action.contains("/clear"),
            "non-Fable: switch at a boundary"
        );
        // Sonnet: high 1.0 → medium 0.74, 26 % of 1k output per turn.
        assert_eq!(a.saving, Saving::Tokens(260));
        // Acted once the effort dropped.
        s.status_facts.effort_level = Some("medium".into());
        s.agg.turns.last_mut().unwrap().effort = Some("medium".into());
        assert!(ThinkingShare.acted(&s, &a));
        assert!(ThinkingShare.evaluate(&s).is_none(), "already medium");
        // Not routine: reads, no edits.
        let mut reads = State::new(Pricing::bundled());
        for i in 0..5 {
            reads.apply(&prompt("2026-01-01T00:00:00Z"));
            for l in tool(
                &format!("r{i}"),
                "2026-01-01T00:00:00Z",
                "Read",
                "/p/a.rs",
                10,
            ) {
                reads.apply(&l);
            }
            reads.apply(&think(&format!("t{i}"), 1_000, 600));
        }
        assert!(ThinkingShare.evaluate(&reads).is_none());
    }

    #[test]
    fn a11_fresh_input_uses_the_first_call_only() {
        let s = a11_input();
        let a = FreshInputSpike.evaluate(&s).expect("fires");
        assert!(
            a.headline
                .starts_with("Turn 1 sent ~6.0k tokens of uncached input"),
            "{}",
            a.headline
        );
        assert_eq!(a.saving, Saving::OneOff(5_000));
        // Many small calls that sum past 5k are not a paste.
        let mut sum = State::new(Pricing::bundled());
        sum.apply(&prompt("2026-01-01T00:00:00Z"));
        for i in 0..4 {
            sum.apply(&response(
                &format!("s{i}"),
                "2026-01-01T00:00:01Z",
                2_000,
                0,
                50_000,
            ));
        }
        assert!(FreshInputSpike.evaluate(&sum).is_none());
        assert!(FreshInputSpike.evaluate(&fixture_state()).is_none());
    }

    #[test]
    fn a11_names_the_paste_history_jsonl_recorded_for_the_turn() {
        use crate::history::Paste;
        let t = |ts: &str| crate::metrics::cost::parse_ts_ms(ts).unwrap();
        // The paste row lands at the prompt's own timestamp (here 300 ms
        // before the transcript line): it is the turn's. On a cached session
        // the first call shows it as a cache write, not as input_tokens, so
        // the size comes from the history and the headline names the paste.
        let s = a11_paste();
        let a = FreshInputSpike.evaluate(&s).expect("fires");
        assert!(
            a.headline
                .starts_with("Turn 1 pasted ~9.5k tokens (412 lines)"),
            "{}",
            a.headline
        );
        assert_eq!(
            a.evidence,
            "a 412-line paste (38k chars) was written to the cache on the turn's first call and is re-read by every later one"
        );
        assert_eq!(a.saving, Saving::OneOff(8_500));
        // A hashed paste (its text in paste-cache, pruned later) is sized by
        // the composer's placeholder alone: ≈ 25 tokens a line from 200 lines.
        let mut hashed = State::new(Pricing::bundled());
        hashed.apply(&prompt("2026-01-01T00:00:00Z"));
        hashed.apply(&response("h1", "2026-01-01T00:00:01Z", 2, 6_000, 50_000));
        hashed.history.pastes.push(Paste {
            at_ms: t("2026-01-01T00:00:00Z") - 100,
            chars: 0,
            lines: 199,
        });
        assert!(
            FreshInputSpike.evaluate(&hashed).is_none(),
            "under 200 lines"
        );
        hashed.history.pastes[0].lines = 412;
        let a = FreshInputSpike
            .evaluate(&hashed)
            .expect("fires on the placeholder");
        assert!(
            a.headline
                .starts_with("Turn 1 pasted ≈10k tokens (412 lines)"),
            "{}",
            a.headline
        );
        assert!(
            a.evidence.contains("+N lines placeholder"),
            "{}",
            a.evidence
        );
        // A paste queued mid-turn is the turn's from 20k chars, priced at
        // chars / 4; below that, with a small first call, nothing fires.
        let mut queued = State::new(Pricing::bundled());
        queued.apply(&prompt("2026-01-01T00:00:00Z"));
        queued.apply(&response("q1", "2026-01-01T00:00:01Z", 400, 0, 50_000));
        queued.apply(&response("q2", "2026-01-01T00:00:40Z", 7_000, 0, 50_000));
        queued.history.pastes.push(Paste {
            at_ms: t("2026-01-01T00:00:20Z"),
            chars: 19_999,
            lines: 150,
        });
        assert!(
            FreshInputSpike.evaluate(&queued).is_none(),
            "under 20k chars"
        );
        queued.history.pastes[0].chars = 24_000;
        let a = FreshInputSpike
            .evaluate(&queued)
            .expect("the steer's paste fires");
        assert!(
            a.headline
                .starts_with("Turn 1 pasted ~6.0k tokens (150 lines)"),
            "{}",
            a.headline
        );
        assert_eq!(a.saving, Saving::OneOff(5_000));
        // Another turn's paste never counts for this one: the window closes
        // two seconds before the next turn's first line.
        let mut other = State::new(Pricing::bundled());
        other.apply(&prompt("2026-01-01T00:00:00Z"));
        other.apply(&response("o1", "2026-01-01T00:00:01Z", 400, 0, 50_000));
        other.apply(&prompt("2026-01-01T00:05:00Z"));
        other.apply(&response("o2", "2026-01-01T00:05:01Z", 400, 0, 50_000));
        other.history.pastes.push(Paste {
            at_ms: t("2026-01-01T00:05:00Z") - 500,
            chars: 30_000,
            lines: 300,
        });
        let a = FreshInputSpike.evaluate(&other).expect("turn 2's paste");
        assert!(
            a.headline
                .starts_with("Turn 2 pasted ~7.5k tokens (300 lines)"),
            "{}",
            a.headline
        );
    }

    #[test]
    fn a12_chatty_turns_counts_human_prompts_only() {
        let s = a12();
        let a = ChattyTurns.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "25 prompts in the last hour, median 5 chars");
        // Task notifications are machine turns and never count.
        let mut m = State::new(Pricing::bundled());
        for i in 0..25 {
            m.apply(&Line::parse(&format!(r#"{{"type":"user","timestamp":"2026-01-01T00:{i:02}:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":"<task-notification>x</task-notification>"}}}}"#)).unwrap());
            m.apply(&response(
                &format!("c{i}"),
                &format!("2026-01-01T00:{i:02}:01Z"),
                10,
                0,
                100_000,
            ));
        }
        m.session.alive = true;
        m.now_ms = s.now_ms;
        assert!(ChattyTurns.evaluate(&m).is_none());
        assert!(
            ChattyTurns.evaluate(&fixture_state()).is_none(),
            "15 turns only"
        );
    }

    #[test]
    fn a48_agents_waste_fires_on_two_classified_agents_over_a_dollar_and_a_quarter() {
        let mut s = a48_returned();
        let mk = costly_agent;
        assert!(AgentsWaste.evaluate(&s).is_none(), "nothing wasted");
        // One failed agent: ≈$1.25 of ≈$5 is 25 %, but one classified.
        notify(&mut s, "0000000000000000a", "failed", "");
        assert!(AgentsWaste.evaluate(&s).is_none(), "one classified agent");
        // A second, killed: ≈$2.50 of ≈$5.
        notify(&mut s, "0000000000000000b", "killed", "");
        let adv = AgentsWaste.evaluate(&s).expect("fires");
        assert_eq!(adv.rule, "A48");
        assert_eq!(adv.urgency, Urgency::Later);
        assert!(
            adv.headline.starts_with("agents wasted ≈$2."),
            "{}",
            adv.headline
        );
        assert!(
            adv.headline.contains("1 failed ≈$1.") || adv.headline.contains("1 killed ≈$1."),
            "{}",
            adv.headline
        );
        assert_eq!(
            adv.evidence,
            "2 of 4 agents classified · 50 % of agent spend"
        );
        assert_eq!(adv.action_kind, ActionKind::Key);
        assert_eq!(adv.action_text, "6 Enter");
        assert!(matches!(adv.saving, Saving::OneOff(t) if t > 0));
        assert_eq!(AgentsWaste.cooldown_turns(), 10);
        assert!(!AgentsWaste.acted(&s, &adv));
        // Opening the agents view acts on it.
        crate::ui::agents_view::open(&mut s);
        assert!(AgentsWaste.acted(&s, &adv));
        // So does the waste share falling under 10 %: eight more agents
        // that returned.
        let mut t = State::new(Pricing::bundled());
        for id in ["0000000000000000a", "0000000000000000b"] {
            t.agents.insert(id.into(), mk(id));
        }
        notify(&mut t, "0000000000000000a", "failed", "");
        notify(&mut t, "0000000000000000b", "failed", "");
        let fired = AgentsWaste.evaluate(&t).expect("fires at 100 %");
        for i in 0..20u64 {
            let id = format!("{:017x}", 0xb000_0000_0000_0000u64 + i);
            t.agents.insert(id.clone(), mk(&id));
            notify(&mut t, &id, "completed", "rrrr");
        }
        assert!(AgentsWaste.acted(&t, &fired), "2 of 22 wasted: under 10 %");
        assert!(AgentsWaste.evaluate(&t).is_none());
        // Below a dollar of waste it stays quiet whatever the share.
        let mut cheap = State::new(Pricing::bundled());
        for id in ["0000000000000000a", "0000000000000000b"] {
            let mut a = mk(id);
            crate::advisor::rules::witness::spent(&mut a, 40_000, 500);
            cheap.agents.insert(id.into(), a);
        }
        notify(&mut cheap, "0000000000000000a", "failed", "");
        notify(&mut cheap, "0000000000000000b", "failed", "");
        assert!(AgentsWaste.evaluate(&cheap).is_none());
    }

    #[test]
    fn a48_is_silent_on_the_fixtures() {
        // A: a fork with no notification, nothing classified. B: no agents.
        // C: one killed agent, ≈$0.18 — under the dollar and one classified.
        for name in ["session-a", "session-b", "session-c"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("fixtures/{name}.jsonl"));
            let info = crate::ui::state::SessionInfo::from_fixture(&path);
            let s = crate::load::state_from(&path, info);
            assert!(AgentsWaste.evaluate(&s).is_none(), "{name}");
        }
    }

    #[test]
    fn a14_subagent_model_reads_tool_stats_not_descriptions() {
        let mut s = a14();
        let mk = search_agent;
        let adv = SubagentModel.evaluate(&s).expect("fires");
        assert_eq!(
            adv.headline,
            "Explore agent x ran on Opus: 7 searches, 0 edits"
        );
        assert!(matches!(adv.saving, Saving::Tokens(t) if t > 0));
        assert_eq!(adv.action_kind, ActionKind::Prompt);
        // An agent that edited is not a search agent, whatever its type.
        s.agents.insert(
            "x".into(),
            mk("x", "Explore", &[("Grep", 4), ("Read", 3), ("Edit", 1)]),
        );
        assert!(SubagentModel.evaluate(&s).is_none());
        // Four searches are too few.
        s.agents
            .insert("x".into(), mk("x", "general-purpose", &[("Bash", 4)]));
        assert!(SubagentModel.evaluate(&s).is_none());
        let mut sonnet = mk("y", "general-purpose", &[("Bash", 9)]);
        sonnet.model = "claude-sonnet-5".into();
        s.agents.insert("y".into(), sonnet);
        assert!(SubagentModel.evaluate(&s).is_none());
    }

    #[test]
    fn a17_big_prefix_is_priced_per_turn() {
        let mut s = State::new(Pricing::bundled());
        s.apply(&prompt("2026-01-01T00:00:00Z"));
        // 120k of prefix on the first call, confirmed by a /context: over the
        // token arm at Haiku's cache-read price of a cent per turn.
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{"id":"p1","model":"claude-haiku-4-5","content":[],"usage":{"cache_read_input_tokens":120000,"input_tokens":10}}}"#).unwrap());
        assert!(
            BigPrefix.evaluate(&s).is_none(),
            "estimated, the token arm waits for a /context"
        );
        s.apply(&context_table(
            "2026-01-01T00:00:02Z",
            &[
                ("System prompt", "20k"),
                ("System tools", "90k"),
                ("Memory files", "10k"),
                ("Messages", "1k"),
            ],
        ));
        let a = BigPrefix.evaluate(&s).expect("fires");
        assert!(
            a.headline.starts_with("Fixed prefix 120k tokens ≈$"),
            "{}",
            a.headline
        );
        assert!(a.headline.ends_with("/turn at 1 calls"), "{}", a.headline);
        // The action matches the advice: /context shows what fills it.
        assert_eq!(a.action_kind, ActionKind::Slash);
        assert_eq!(a.action_text, "/context");
        assert!(a.body.contains("at 1 call per turn."), "{}", a.body);
        assert_eq!(a.saving, Saving::Tokens(24_000));
        // A raw 60k on Opus at one call per turn is every session's on a
        // plugin-heavy setup and $0.03/turn: quiet. Decision 9 of the
        // context-residency PRD put the token arm at 50k because the cost is
        // absolute, and its §10.6 kept it there but gated on a /context — the
        // raw figure runs 47–62k on this machine and overstates by a third.
        let mut small = State::new(Pricing::bundled());
        small.apply(&prompt("2026-01-01T00:00:00Z"));
        small.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{"id":"p1","model":"claude-opus-5","content":[],"usage":{"cache_read_input_tokens":60000,"input_tokens":10}}}"#).unwrap());
        assert!(BigPrefix.evaluate(&small).is_none());
        // 60k at 15 calls per turn on Opus: ≈$0.45/turn, fires — the price
        // arm reads the estimate; only the token arm waits for a /context.
        let mut busy = State::new(Pricing::bundled());
        busy.apply(&prompt("2026-01-01T00:00:00Z"));
        for i in 0..15 {
            busy.apply(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:0{}Z","message":{{"id":"c{i}","model":"claude-opus-5","content":[],"usage":{{"cache_read_input_tokens":60000,"input_tokens":10}}}}}}"#, i % 10)).unwrap());
        }
        assert!(BigPrefix.evaluate(&busy).is_some());
    }
}

// ---------------------------------------------------------------- Phase 5

/// A19 — the cache entry expires within the countdown band while the
/// person is asked (or idle) and a reply now would keep ≥ 50 k warm.
pub struct CacheCountdown;
impl Rule for CacheCountdown {
    fn id(&self) -> &'static str {
        "A19"
    }
    fn name(&self) -> &'static str {
        "The cache is about to expire"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Reply before the cache expires",
                next: "Reply now, even with one word.",
                when: "if you reply in time",
                why: [
                    "The cache of your {tokens}-token context expires in *{left}*.",
                    "After that your next message writes it all again.",
                    "A reply before then only re-reads it.",
                ],
                body: "The cache holding your {tokens}-token context expires in {left}. A reply before then is a cache read{warm}; after that, the next message writes it all again{cold}. If the task is done, a hand-off note and /clear is cheaper than keeping it warm.",
                fix_prompt: None,
                foot: "goes away with the next API call",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "cache-countdown"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Now
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let clock = state.cache_clock()?;
        if clock.remaining_ms <= 0 {
            return None;
        }
        // The shim's figure is ignored when its file predates the last
        // assistant line (`cache_clock` already falls back and marks ≈).
        let rewrite = if state.cache.from_shim && state.cache.recache_tokens_if_cold > 0 {
            state.cache.recache_tokens_if_cold
        } else {
            state.context().size
        };
        if rewrite < 50_000 {
            return None;
        }
        let one_hour = state.cache_ttl_ms() >= 3_600_000;
        let band = if one_hour { 300_000 } else { 120_000 };
        if clock.remaining_ms > band {
            return None;
        }
        // Only while the turn is not running: the person is asked, or idle.
        let turn_running = state
            .agg
            .current_turn()
            .is_some_and(|t| t.duration_ms.is_none() && t.interrupted_after_calls.is_none())
            && state
                .tools
                .running()
                .is_some_and(|c| !matches!(c.name.as_str(), "AskUserQuestion" | "ExitPlanMode"));
        if turn_running {
            return None;
        }
        let idle_ms = state
            .last_line_at_ms
            .map(|t| state.clock_ms() - t)
            .unwrap_or(0);
        if one_hour && idle_ms < 60_000 && state.waiting().is_none() {
            return None;
        }
        let left = state.ages().short(clock.remaining_ms);
        let warm = usd(state, rewrite, PriceKind::CacheRead);
        let cold = usd(state, rewrite, PriceKind::CacheWrite);
        let mut a = Advice::new("A19", "cache-countdown", Urgency::Now);
        a.headline = if one_hour {
            format!(
                "cache cold in {left} · reply now {}, later {}",
                warm.map(|v| format!("≈{}", crate::coach::usd_short(v)))
                    .unwrap_or_else(|| "cheap".into()),
                cold.map(|v| format!("≈{}", crate::coach::usd_short(v)))
                    .unwrap_or_else(|| "a full re-write".into())
            )
        } else {
            format!(
                "cache cold in {left} (5m TTL) · reply or lose {}",
                fmt::tokens(rewrite)
            )
        };
        a.evidence = format!(
            "re-cache {} tok{}",
            fmt::tokens(rewrite),
            if clock.approx { " · clock ≈" } else { "" }
        );
        a.action = "reply now to keep the cache · done? /clear + hand-off note".into();
        a.action_kind = ActionKind::Advice;
        a.saving = Saving::OneOff(rewrite);
        a.worth = Worth::of(cold, rewrite, Per::Once);
        a.retires_on = "the next API call";
        a.mark = state.agg.api_calls() as u64;
        a.hole("tokens", fmt::tokens(rewrite));
        a.hole("left", state.ages().spoken(clock.remaining_ms));
        a.hole("warm", about(warm));
        a.hole("cold", about(cold));
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.agg.api_calls() as u64 > fired.mark
    }
    fn ttl(&self) -> crate::advisor::Ttl {
        crate::advisor::Ttl::NextPrompt
    }
}

/// A21 — a model switch while the cache is warm and the context large
/// (from `PreModelSwitch` when hooks run, else a `/model` or `/fast` row of
/// history.jsonl); when the cache is cold and this project switches a lot,
/// the cheap moment is named instead.
pub struct SwitchWindow;
impl Rule for SwitchWindow {
    fn id(&self) -> &'static str {
        "A21"
    }
    fn name(&self) -> &'static str {
        "A model switch on a warm cache"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Switch back to the old model",
                next: "Type */model* and pick the old one.",
                when: "if you switch back",
                why: [
                    "{what} while the cache was warm.",
                    "The next request writes all *{tokens}* tokens again{usd}.",
                    "Switching back in time saves that.",
                ],
                body: "{what} while the cache was warm. The new model can't read the old one's cache, so the next request writes all {tokens} tokens again{usd}. Switch back with /model before the cache expires{left}, or switch right after a /clear when the context is small.",
                fix_prompt: None,
                foot: "goes away after a switch back or a /clear",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "warm-switch"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Now
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let now = state.clock_ms();
        let warm = state.cache_warm().is_some_and(|(w, _)| w);
        let ctx = if state.cache.from_shim && state.cache.recache_tokens_if_cold > 0 {
            state.cache.recache_tokens_if_cold
        } else {
            state.context().size
        };
        // The hook's own record wins: it says whether the cache was warm.
        let hook = state
            .model_switches
            .iter()
            .rev()
            .find(|s| now - s.at_ms <= 120_000)
            .filter(|s| s.source.as_deref() != Some("auto"))
            .filter(|s| s.cache_warm == Some(true) && s.context_tokens.unwrap_or(ctx) > 100_000);
        let history = state
            .history
            .switches_since(now - 120_000)
            .last()
            .filter(|_| warm && ctx > 100_000)
            .map(|r| {
                (
                    r.at_ms,
                    format!(
                        "{} {}",
                        r.command.as_deref().unwrap_or("/model"),
                        r.arg.as_deref().unwrap_or("")
                    ),
                )
            });
        let mut a = Advice::new("A21", "warm-switch", Urgency::Now);
        let (at, what) = match (hook, history) {
            (Some(s), _) => (
                s.at_ms,
                format!(
                    "{} → {}",
                    fmt::model_short(&s.from),
                    fmt::model_short(&s.to)
                ),
            ),
            (None, Some((at, cmd))) => (at, cmd.trim().to_string()),
            (None, None) => return None,
        };
        let tokens = hook.and_then(|s| s.context_tokens).unwrap_or(ctx);
        let price = hook
            .and_then(|s| s.estimated_cache_write_usd)
            .or_else(|| usd(state, tokens, PriceKind::CacheWrite));
        let left = state
            .cache_clock()
            .filter(|c| c.remaining_ms > 0)
            .map(|c| state.ages().short(c.remaining_ms));
        a.headline = format!(
            "Switch re-reads {} uncached{}",
            fmt::tokens(tokens),
            price
                .map(|p| format!(" (≈{})", crate::coach::usd_short(p)))
                .unwrap_or_default()
        );
        a.evidence = format!(
            "{what} at {} · cache warm{}",
            fmt::clock_hhmm(at),
            left.as_ref()
                .map(|l| format!(" for {l}"))
                .unwrap_or_default()
        );
        a.action = match left {
            Some(l) => format!("cache dies in {l}: /model back, or switch after /clear"),
            None => "/model back, or switch after /clear".into(),
        };
        a.action_text = "/model".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::OneOff(tokens);
        a.worth = Worth::of(price, tokens, Per::Once);
        a.retires_on = "a /model back or a /clear";
        a.mark = at as u64;
        a.hole(
            "what",
            match hook {
                Some(s) => format!(
                    "You switched from {} to {}",
                    fmt::model_short(&s.from),
                    fmt::model_short(&s.to)
                ),
                None => "You switched the model".to_string(),
            },
        );
        a.hole("tokens", fmt::tokens(tokens));
        a.hole("usd", about(price));
        a.hole(
            "left",
            state
                .cache_clock()
                .filter(|c| c.remaining_ms > 0)
                .map(|c| format!(" (in {})", state.ages().spoken(c.remaining_ms)))
                .unwrap_or_default(),
        );
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        // A later switch (back) or a boundary.
        state
            .history
            .switches_since(fired.mark as i64)
            .iter()
            .any(|r| r.at_ms > fired.mark as i64)
            || state
                .model_switches
                .iter()
                .any(|s| s.at_ms > fired.mark as i64)
            || state
                .agg
                .boundaries
                .last()
                .and_then(|b| b.at.as_deref())
                .and_then(crate::metrics::cost::parse_ts_ms)
                .is_some_and(|t| t > fired.mark as i64)
    }
    fn ttl(&self) -> crate::advisor::Ttl {
        crate::advisor::Ttl::NextPrompt
    }
}

/// A21's cold half — the cache is cold and this project switches models
/// often: now is the free moment.
pub struct ColdSwitch;
impl Rule for ColdSwitch {
    fn id(&self) -> &'static str {
        "A21b"
    }
    fn name(&self) -> &'static str {
        "A free moment to switch models"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Switch models now if you want to",
                next: "Type */model* now, and keep it until the next /clear.",
                when: "than switching later",
                why: [
                    "The cache is cold.",
                    "The next request writes all *{ctx}* tokens again whatever you do.",
                    "A /model or /effort change adds nothing to that.",
                ],
                body: "The cache is cold, so the next request writes the whole {ctx}-token context again whatever you do: a /model or /effort change costs nothing extra right now. This project switches often ({n} times); pick the model for the next stretch and hold it until the next /clear.",
                fix_prompt: None,
                foot: "goes away with the next API call",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "cold-switch"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let cold = state.cache_warm().is_some_and(|(w, _)| !w);
        if !cold || state.history.project_switches < 3 || state.context().size < 100_000 {
            return None;
        }
        let mut a = Advice::new("A21b", "cold-switch", Urgency::Next);
        a.headline = "Cache is cold: /model or /effort costs nothing now".into();
        a.evidence = format!(
            "{} switches in this project · the next call re-writes {} anyway",
            state.history.project_switches,
            fmt::tokens(state.context().size)
        );
        a.action = "pick one and hold it until the next /clear".into();
        a.action_text = "/model".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::OneOff(state.context().size);
        let ctx = state.context().size;
        let paid = usd(state, ctx, PriceKind::CacheWrite);
        a.worth = Worth::of(paid, ctx, Per::Once);
        a.retires_on = "the next API call";
        a.mark = state.agg.api_calls() as u64;
        a.hole("ctx", fmt::tokens(state.context().size));
        a.hole("n", state.history.project_switches.to_string());
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.agg.api_calls() as u64 > fired.mark
    }
}

/// A23 — the cost of continuing: what every call re-reads at this
/// context. In the `next` row from 200 k; the slot only at a clean turn
/// end above 300 k on a 1M window (or the warn band elsewhere).
pub struct ContextCost;
impl Rule for ContextCost {
    fn id(&self) -> &'static str {
        "A23"
    }
    fn name(&self) -> &'static str {
        "The context is getting expensive"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Start fresh after this task",
                next: "Ask for a hand-off note, then type */clear*.",
                when: "if you start fresh",
                why: [
                    "Claude re-reads *{ctx} tokens* on every call.",
                    "{price}",
                    "{gain}",
                ],
                then: "Then /clear, then start with the note.",
                body: "At {ctx} tokens every call re-reads the whole context: about {per_call} a call and {per_turn} a turn at this session's {calls} per turn, against {at_100k} a turn at 100k. The next 30 calls cost about {next30}. {when}: /compact with a focus, or a hand-off note and /clear, brings it back down.",
                fix_prompt: Some(HANDOFF),
                foot: "goes away after a /compact or /clear",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "context-reset"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let v = state.context();
        if v.size < 200_000 {
            return None;
        }
        let g = state.gradient_priced(false)?;
        let big = v.window >= 900_000 && v.size >= 300_000 || state.bands().warn_at <= v.size;
        let clean = {
            let t = state.agg.current_turn()?;
            t.duration_ms.is_some()
                && t.last_stop_reason.as_deref() == Some("end_turn")
                && state.session.background_tasks.is_empty()
                && t.pending_background_agents.unwrap_or(0) == 0
        };
        let at_100k = g.per_turn_at_100k;
        let mut a = Advice::new("A23", "context-reset", Urgency::Next);
        a.headline = format!(
            "ctx {} → ≈{}/call, ≈{}/usual turn",
            fmt::tokens(v.size),
            crate::coach::usd_short(g.per_call),
            crate::coach::usd_short(g.per_turn)
        );
        a.evidence = format!(
            "{:.0} call{} a turn, ≈{} at 100k · next 30 calls ≈{}",
            g.calls_per_turn,
            if g.calls_per_turn.round() == 1.0 {
                ""
            } else {
                "s"
            },
            crate::coach::usd_short(at_100k),
            crate::coach::usd_short(g.next_30_calls)
        );
        a.action = if clean {
            "clean stop: /compact <focus>, or hand-off + /clear".into()
        } else {
            "at the next clean stop: /compact <focus>, or hand-off + /clear".into()
        };
        a.action_text = "/compact ".into();
        a.action_kind = ActionKind::Slash;
        a.saving =
            Saving::Tokens((v.size.saturating_sub(100_000) as f64 * g.calls_per_turn) as u64);
        a.worth = Worth::fresh(state);
        a.next_row_only = !(big && clean);
        a.retires_on = "a /compact or /clear";
        a.mark = boundaries_and_compacts(state);
        a.hole("ctx", fmt::tokens(v.size));
        a.hole("per_call", money(g.per_call));
        a.hole("per_turn", money(g.per_turn));
        a.hole(
            "calls",
            count(g.calls_per_turn.round() as usize, "call", "calls"),
        );
        a.hole("at_100k", money(at_100k));
        a.hole("next30", money(g.next_30_calls));
        a.hole(
            "when",
            phrase("A23", "when", if clean { "clean" } else { "not_clean" }),
        );
        let (price, gain) = fresh_sentences(state);
        a.hole("price", price);
        a.hole("gain", gain);
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        boundaries_and_compacts(state) > fired.mark
    }
}

/// The size a session starts at after `/clear`, where cctop knows it: a
/// resumed session's first call already carried the old chat.
fn known_fresh(state: &State) -> Option<String> {
    let fresh = state.fresh_context();
    (fresh * 2 <= state.context().size).then(|| fmt::tokens(fresh))
}

/// What a fresh start is worth, in two sentences with bold parts: what the
/// last turn cost beside the first one, and what one like it would save (the
/// session's one estimate, `State::fresh_turn`); without a price the first is
/// empty and the second names tokens.
pub(crate) fn fresh_sentences(state: &State) -> (String, String) {
    use crate::verdict::money;
    let tokens = || match known_fresh(state) {
        Some(fresh) => format!("A fresh start begins at *about {fresh} tokens*."),
        None => "A fresh start re-reads *far less*.".to_string(),
    };
    let Some(f) = state.fresh_turn() else {
        return (String::new(), tokens());
    };
    let first = crate::verdict::turn_costs(state).first().copied();
    let price = match first {
        Some((turn, usd)) if turn != f.turn && usd <= f.last => format!(
            "Your last turn cost *{}*, the first one {}.",
            money(f.last),
            money(usd)
        ),
        _ => format!("Your last turn cost *{}*.", money(f.last)),
    };
    let worth = Worth::fresh(state);
    let gain = match worth.figure() {
        Some(usd) if matches!(worth, Worth::Usd { .. }) => {
            format!("A fresh start would save *about {usd} per turn*.")
        }
        _ => tokens(),
    };
    (price, gain)
}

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
                    | crate::metrics::usage::BoundaryKind::Compact
            )
        })
        .count();
    let compacts = state
        .agg
        .slash_commands
        .iter()
        .filter(|(_, c)| c.starts_with("/compact"))
        .count()
        + state
            .history
            .commands
            .iter()
            .filter(|r| r.command.as_deref() == Some("/compact"))
            .count();
    (clears + compacts) as u64
}

/// The minutes between two wake-ups of `/loop 90s`, `5m`, `1h`, `1d`, at
/// least one.
fn loop_minutes(arg: &str) -> Option<f64> {
    let (n, unit) = arg.split_at_checked(arg.len().checked_sub(1)?)?;
    let minutes = match unit {
        "s" => 1.0 / 60.0,
        "m" => 1.0,
        "h" => 60.0,
        "d" => 24.0 * 60.0,
        _ => return None,
    };
    let n: u32 = n.parse().ok().filter(|n| *n > 0)?;
    Some((f64::from(n) * minutes).max(1.0))
}

/// A27 — a `/loop` or `/goal` is armed on a large context: every wake-up
/// re-reads it.
pub struct LoopArmed;
impl Rule for LoopArmed {
    fn id(&self) -> &'static str {
        "A27"
    }
    fn name(&self) -> &'static str {
        "A loop on a large context"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Make the loop cheaper",
                next: "Type */clear* before the loop goes on.",
                when: "after a /clear",
                why: [
                    "The loop wakes this session every {interval}.",
                    "Each time it {reads}, about *{per_hour} tokens* an hour.",
                    "A /clear first, or a longer interval, cuts that.",
                ],
                body: "A /loop or /goal wakes this session on a timer, and every wake-up re-reads the whole {ctx}-token context even when nothing changed: about {per_hour} tokens an hour at one wake-up every {interval}{cold}. /clear before arming the loop, widen the interval, or narrow it to the check it needs.",
                fix_prompt: None,
                foot: "goes away after a /clear",
                ..PLAIN
            },
            Words {
                variant: "unknown",
                tip: "Make the loop cheaper",
                next: "Type */clear* before the loop goes on.",
                when: "after a /clear",
                why: [
                    "A loop or a goal wakes this session on its own.",
                    "Each time it re-reads *{ctx} tokens*, even when nothing changed.",
                    "A /clear first, or fewer wake-ups, cuts that.",
                ],
                body: "A /loop or /goal wakes this session on its own, and every wake-up re-reads the whole {ctx}-token context even when nothing changed. /clear before arming the loop, let it wake less often, or narrow it to the check it needs.",
                fix_prompt: None,
                foot: "goes away after a /clear",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "loop-armed"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let ctx = state.context().size;
        if ctx <= 150_000 {
            return None;
        }
        let armed = state.session.session_crons > 0
            || state.history.last("/loop").is_some()
            || state.history.last("/goal").is_some();
        if !armed {
            return None;
        }
        let loop_row = state.history.last("/loop");
        // Another first word is part of the prompt, and none is no interval.
        let known = loop_row
            .and_then(|r| r.arg.clone())
            .and_then(|a| loop_minutes(&a).map(|m| (a, m)));
        let mut a = Advice::new("A27", "loop-armed", Urgency::Next);
        a.hole("ctx", fmt::tokens(ctx));
        if let Some((interval, minutes)) = known {
            let hourly = |tokens: u64| (60.0 / minutes * tokens as f64) as u64;
            let per_hour = fmt::tokens(hourly(ctx));
            // By then the cache is gone, and all of it is written again.
            let is_cold = minutes * 60_000.0 > state.cache_ttl_ms() as f64;
            let kind = match is_cold {
                true => PriceKind::CacheWrite,
                false => PriceKind::CacheRead,
            };
            let less = hourly(ctx.saturating_sub(state.fresh_context()));
            a.worth = Worth::of(usd(state, less, kind), less, Per::Hour);
            let tokens = fmt::tokens(ctx);
            a.headline = format!("/loop {interval} on {tokens} ctx ≈ {per_hour} tok/h idle");
            a.hole(
                "reads",
                match is_cold {
                    true => format!("writes {tokens} tokens again"),
                    false => format!("re-reads {tokens} tokens"),
                },
            );
            a.hole(
                "cold",
                match is_cold {
                    true => ", at the price of writing them, because the cache has expired by then"
                        .into(),
                    false => String::new(),
                },
            );
            a.hole("per_hour", per_hour);
            a.hole("interval", spoken((minutes * 60_000.0) as i64));
        } else {
            a.variant = "unknown";
            a.headline = format!(
                "/loop or /goal on {} ctx, interval not known",
                fmt::tokens(ctx)
            );
        }
        a.evidence = format!(
            "{} · each wake-up re-reads the whole context",
            if state.session.session_crons > 0 {
                format!("{} session cron(s)", state.session.session_crons)
            } else {
                "a /loop or /goal in this session".into()
            }
        );
        a.action = "/clear first, widen the interval, or narrow it".into();
        a.action_text = "/clear".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::Tokens(ctx);
        a.retires_on = "a /clear";
        a.mark = state
            .agg
            .boundaries
            .iter()
            .filter(|b| b.kind == crate::metrics::usage::BoundaryKind::Clear)
            .count() as u64;
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state
            .agg
            .boundaries
            .iter()
            .filter(|b| b.kind == crate::metrics::usage::BoundaryKind::Clear)
            .count() as u64
            > fired.mark
    }
    fn cooldown_turns(&self) -> usize {
        usize::MAX / 2 // once per session
    }
}

/// A30 — a cold resume: the session idled past the cache TTL on a large
/// context, or Claude Code's own resume said the cache likely expired.
pub struct ColdResume;
impl Rule for ColdResume {
    fn id(&self) -> &'static str {
        "A30"
    }
    fn name(&self) -> &'static str {
        "Coming back to a cold cache"
    }
    fn words(&self) -> &'static [Words] {
        &[
            Words {
                variant: "",
                tip: "Start fresh if the task is done",
                next: "Type */clear* if the task is done.",
                when: "if you start fresh",
                why: [
                    "No call for {idle}, so the cache is gone.",
                    "Your next message writes all *{tokens}* tokens again{usd}.",
                    "{after}",
                ],
                body: "No call for {idle}, longer than the cache's {ttl} lifetime: the cache is gone and your next message writes all {tokens} tokens again{usd}. If the task is done, a hand-off note and /clear start the next one at a fraction of the size; if not, /compact halves what comes back.",
                fix_prompt: None,
                foot: "goes away with the next API call or a /clear",
                ..PLAIN
            },
            Words {
                variant: "resume",
                tip: "Start fresh if the task is done",
                next: "Type */clear* if the task is done.",
                when: "if you start fresh",
                why: [
                    "Claude Code says the cache has likely expired.",
                    "Your next message writes all *{tokens}* tokens again{usd}.",
                    "{after}",
                ],
                body: "Claude Code's resume says the cache has likely expired, so your next message writes all {tokens} tokens again{usd}. If the task is done, a hand-off note and /clear start the next one at a fraction of the size; if not, /compact halves what comes back.",
                fix_prompt: None,
                foot: "goes away with the next API call or a /clear",
                ..PLAIN
            },
        ]
    }
    fn family(&self) -> &'static str {
        "cold-resume"
    }
    fn urgency(&self) -> Urgency {
        Urgency::Next
    }
    fn fire(&self, state: &State) -> Option<Advice> {
        let ctx = state.context().size;
        if ctx <= 100_000 {
            return None;
        }
        let now = state.clock_ms();
        let idle = state.last_line_at_ms.map(|t| now - t).unwrap_or(0);
        let ended = state.agg.current_turn().is_some_and(|t| {
            t.duration_ms.is_some() || t.last_stop_reason.as_deref() == Some("end_turn")
        });
        // Idle past the TTL, or the cache ran out while the session sat
        // idle: then the rule fires at the expiry the shown clock stops at
        // (src/clock.rs), not a step later because the newest line came
        // a moment after the last call.
        let ran_out_idle = state
            .cache_expires_at_ms()
            .zip(state.last_line_at_ms)
            .is_some_and(|(e, last)| last <= e && e <= now);
        let primary = ended
            && (idle > state.cache_ttl_ms() || ran_out_idle)
            && state.cache_warm().is_some_and(|(w, _)| !w);
        let secondary = state
            .session
            .resume
            .as_ref()
            .filter(|r| matches!(r.source.as_str(), "resume" | "fork"))
            .filter(|r| r.prompt_cache_likely_expired == Some(true))
            .filter(|r| state.last_api_call_ms().is_none_or(|c| c < r.at_ms));
        if !primary && secondary.is_none() {
            return None;
        }
        let rewrite = secondary.and_then(|r| r.context_tokens).unwrap_or(ctx);
        let paid = secondary
            .and_then(|r| r.estimated_cache_write_usd)
            .or_else(|| usd(state, rewrite, PriceKind::CacheWrite));
        let mut a = Advice::new("A30", "cold-resume", Urgency::Next);
        a.headline = format!(
            "Idle {} · cache cold · next msg re-writes {}",
            state.ages().long(idle),
            fmt::tokens(rewrite)
        );
        a.evidence = format!(
            "{}{}",
            if primary {
                format!(
                    "no call for longer than the {} TTL",
                    if state.cache_ttl_ms() >= 3_600_000 {
                        "1h"
                    } else {
                        "5m"
                    }
                )
            } else {
                "Claude Code's resume says the cache likely expired".into()
            },
            paid.map(|u| format!(" · ≈{}", crate::coach::usd_short(u)))
                .unwrap_or_default()
        );
        a.action = "Done? /clear + hand-off note · else /compact (½)".into();
        a.action_text = "/clear".into();
        a.action_kind = ActionKind::Slash;
        a.saving = Saving::OneOff(rewrite / 2);
        a.worth = Worth::fresh(state);
        a.retires_on = "the next API call or a /clear";
        a.mark = state.agg.api_calls() as u64;
        if !primary {
            a.variant = "resume";
        }
        a.hole("idle", state.ages().spoken(idle));
        a.hole(
            "ttl",
            if state.cache_ttl_ms() >= 3_600_000 {
                "1-hour"
            } else {
                "5-minute"
            },
        );
        a.hole("tokens", fmt::tokens(rewrite));
        a.hole("usd", about(paid));
        a.hole(
            "after",
            match known_fresh(state) {
                Some(fresh) => format!("After /clear it is about {fresh}."),
                None => "After /clear it is far less.".to_string(),
            },
        );
        Some(a)
    }
    fn acted(&self, state: &State, fired: &Advice) -> bool {
        state.agg.api_calls() as u64 > fired.mark
            || state
                .agg
                .boundaries
                .last()
                .is_some_and(|b| b.kind == crate::metrics::usage::BoundaryKind::Clear)
    }
}

#[cfg(test)]
mod phase5_tests {
    use super::super::fixtures::{prompt, response};
    use super::super::witness::*;
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;

    #[test]
    fn a19_cache_countdown_in_the_band_while_asked() {
        let mut s = asked();
        s.now_ms = t("2026-01-01T10:02:00Z"); // 3:06 left of the 5 m entry
        assert!(
            CacheCountdown.evaluate(&s).is_none(),
            "outside the 2-minute band of a 5 m TTL"
        );
        let mut s = a19(); // 1:36 left
        let a = CacheCountdown.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline,
            "cache cold in 1:36 (5m TTL) · reply or lose 150k"
        );
        assert_eq!(a.urgency, Urgency::Now);
        assert_eq!(
            a.saving,
            Saving::OneOff(150_002),
            "the whole context, inputs included"
        );
        assert!(!CacheCountdown.acted(&s, &a));
        // The reply's API call retires it.
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:04:00Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"q","content":"yes"}]}}"#).unwrap());
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:04:01Z","message":{"id":"m3","model":"claude-opus-5","content":[{"type":"text","text":"ok"}],"usage":{"input_tokens":2,"cache_read_input_tokens":150000,"output_tokens":10}}}"#).unwrap());
        assert!(CacheCountdown.acted(&s, &a));
        // A small context never fires; a running turn never fires.
        let mut small = State::new(Pricing::bundled());
        small.session.alive = true;
        small.apply(&prompt("2026-01-01T10:00:00Z"));
        small.apply(&response("m", "2026-01-01T10:00:05Z", 2, 20_000, 0));
        small.now_ms = t("2026-01-01T10:03:30Z");
        assert!(CacheCountdown.evaluate(&small).is_none());
        let mut running = asked();
        running.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:00:07Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"q","content":"yes"}]}}"#).unwrap());
        running.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:00:08Z","message":{"id":"m4","model":"claude-opus-5","content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"cargo test"}}],"usage":{"input_tokens":2,"cache_read_input_tokens":150000,"output_tokens":10}}}"#).unwrap());
        running.now_ms = t("2026-01-01T10:03:30Z");
        assert!(
            CacheCountdown.evaluate(&running).is_none(),
            "a Bash call runs"
        );
    }

    #[test]
    fn a21_warm_switch_from_the_hook_or_history_and_the_cold_hint() {
        let mut s = asked();
        s.now_ms = t("2026-01-01T10:01:00Z");
        assert!(SwitchWindow.evaluate(&s).is_none());
        // The hook: a warm switch on 150k.
        let mut s = a21();
        let a = SwitchWindow.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "Switch re-reads 150k uncached (≈$.90)");
        assert!(
            a.evidence
                .starts_with("opus-5 → sonnet-5 at 10:00 · cache warm for "),
            "{}",
            a.evidence
        );
        assert!(a.action.starts_with("cache dies in "), "{}", a.action);
        assert_eq!(a.urgency, Urgency::Now);
        assert!(!SwitchWindow.acted(&s, &a));
        // A switch back (another hook event later) counts as acted.
        s.apply_hook(&crate::hooks::HookEvent::from_stdin(t("2026-01-01T10:00:55Z"), serde_json::json!({"hook_event_name":"PreModelSwitch","from_model":"claude-sonnet-5","to_model":"claude-opus-5","source":"command","prompt_cache_warm":true,"context_tokens":150000})).unwrap());
        assert!(SwitchWindow.acted(&s, &a));
        // `source: auto` (Claude Code's own downgrade) never fires.
        let mut auto = asked();
        auto.now_ms = t("2026-01-01T10:01:00Z");
        auto.apply_hook(&crate::hooks::HookEvent::from_stdin(t("2026-01-01T10:00:50Z"), serde_json::json!({"hook_event_name":"PreModelSwitch","from_model":"claude-opus-5","to_model":"claude-sonnet-5","source":"auto","prompt_cache_warm":true,"context_tokens":150000})).unwrap());
        assert!(SwitchWindow.evaluate(&auto).is_none());
        // Without hooks: a /model row of history.jsonl for this session.
        let mut h = asked();
        h.session.session_id = "s1".into();
        h.now_ms = t("2026-01-01T10:01:00Z");
        let row = crate::history::parse_row(&format!(r#"{{"display":"/model sonnet","pastedContents":{{}},"timestamp":{},"project":"/p","sessionId":"s1"}}"#, t("2026-01-01T10:00:50Z"))).unwrap();
        h.history.absorb(&[row], "s1", std::path::Path::new("/p"));
        let a = SwitchWindow.evaluate(&h).expect("fires from history");
        assert!(
            a.evidence.starts_with("/model sonnet at 10:00"),
            "{}",
            a.evidence
        );
        // Cold and a switching project: the free-moment hint.
        let mut cold = a21b();
        let c = ColdSwitch.evaluate(&cold).expect("cold hint");
        assert_eq!(
            c.headline,
            "Cache is cold: /model or /effort costs nothing now"
        );
        assert_eq!(c.urgency, Urgency::Next);
        cold.history.project_switches = 2;
        assert!(ColdSwitch.evaluate(&cold).is_none());
        assert!(ColdSwitch.evaluate(&s).is_none(), "warm");
    }

    #[test]
    fn a23_context_cost_is_next_row_below_the_bar_and_slot_at_a_clean_stop() {
        let big = |ctx: u64, ended: bool| -> State {
            let mut s = State::new(Pricing::bundled());
            s.apply(&prompt("2026-01-01T10:00:00Z"));
            s.apply(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"2026-01-01T10:00:05Z","message":{{"id":"m1","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"stop_reason":"end_turn","usage":{{"input_tokens":2,"cache_read_input_tokens":{ctx},"output_tokens":10}}}}}}"#)).unwrap());
            if ended {
                s.apply(&Line::parse(r#"{"type":"system","subtype":"turn_duration","timestamp":"2026-01-01T10:00:06Z","durationMs":6000}"#).unwrap());
            }
            s
        };
        assert!(
            ContextCost.evaluate(&big(150_000, true)).is_none(),
            "below 200k"
        );
        let a = ContextCost.evaluate(&big(250_000, true)).expect("fires");
        assert!(a.next_row_only, "250k on 1M: the next row only");
        assert!(a.headline.starts_with("ctx 250k → ≈$"), "{}", a.headline);
        let a = ContextCost.evaluate(&big(420_000, false)).expect("fires");
        assert!(a.next_row_only, "a turn runs: no clean stop yet");
        assert!(
            a.action.starts_with("at the next clean stop"),
            "{}",
            a.action
        );
        let a = ContextCost.evaluate(&big(420_000, true)).expect("fires");
        assert!(!a.next_row_only, "420k and a clean stop: the slot");
        assert_eq!(
            a.action,
            "clean stop: /compact <focus>, or hand-off + /clear"
        );
        assert_eq!(a.action_text, "/compact ");
        // A /compact counts as acted.
        let mut s = big(420_000, true);
        assert!(!ContextCost.acted(&s, &a));
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:01:00Z","message":{"role":"user","content":"<command-name>/compact</command-name><command-message>compact</command-message><command-args>focus</command-args>"}}"#).unwrap());
        assert!(ContextCost.acted(&s, &a));
        // The engine keeps a next-row-only rule out of the slot but in the queue.
        let mut e = crate::advisor::Engine::new(vec![Box::new(ContextCost)]);
        let mut st = big(250_000, true);
        for i in 1..=3 {
            st.apply(&prompt(&format!("2026-01-01T10:0{i}:00Z")));
            st.apply(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"2026-01-01T10:0{i}:05Z","message":{{"id":"m{i}","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"stop_reason":"end_turn","usage":{{"input_tokens":2,"cache_read_input_tokens":250000,"output_tokens":10}}}}}}"#)).unwrap());
        }
        e.evaluate(&st);
        assert!(e.occupant.is_none());
        assert_eq!(e.current.len(), 1);
        assert_eq!(e.next_up().unwrap().1, "next-row only");
    }

    #[test]
    fn a27_loop_armed_on_a_large_context_once() {
        let mut s = a27();
        s.session.session_crons = 0;
        assert!(LoopArmed.evaluate(&s).is_none(), "nothing armed");
        let s = a27();
        let a = LoopArmed.evaluate(&s).expect("fires");
        assert_eq!(a.headline, "/loop or /goal on 180k ctx, interval not known");
        assert_eq!(a.action_text, "/clear");
        assert!(LoopArmed.cooldown_turns() > 1_000, "once per session");
        // From history with an interval.
        let mut h = State::new(Pricing::bundled());
        h.session.session_id = "s1".into();
        h.apply(&prompt("2026-01-01T10:00:00Z"));
        h.apply(&response("m1", "2026-01-01T10:00:05Z", 2, 0, 180_000));
        let row = crate::history::parse_row(r#"{"display":"/loop 15m check ci","pastedContents":{},"timestamp":1,"project":"/p","sessionId":"s1"}"#).unwrap();
        h.history.absorb(&[row], "s1", std::path::Path::new("/p"));
        let a = LoopArmed.evaluate(&h).expect("fires");
        assert!(
            a.headline.starts_with("/loop 15m on 180k ctx ≈ 720k"),
            "{}",
            a.headline
        );
        // A small context: quiet.
        let mut small = State::new(Pricing::bundled());
        small.session.session_crons = 2;
        small.apply(&prompt("2026-01-01T10:00:00Z"));
        small.apply(&response("m1", "2026-01-01T10:00:05Z", 2, 0, 50_000));
        assert!(LoopArmed.evaluate(&small).is_none());
    }

    /// The shown clock reads cold from the expiry on (src/clock.rs): the
    /// rule fires there too, not a minute later because the last line came
    /// a second after the last call.
    #[test]
    fn a30_fires_when_the_cache_expires() {
        let mut s = a30_idle();
        let expiry = s.cache_expires_at_ms().unwrap();
        assert!(s.last_line_at_ms.unwrap() > s.last_api_call_ms().unwrap());
        s.set_clock(expiry - 1_000);
        assert!(ColdResume.evaluate(&s).is_none(), "still warm");
        s.set_clock(expiry + 2_000);
        assert_eq!(s.clock_ms(), expiry);
        assert!(ColdResume.evaluate(&s).is_some(), "cold at the expiry");
    }

    #[test]
    fn a30_cold_resume_from_the_idle_gap_or_the_resume_hook() {
        let mut s = a30_idle();
        s.now_ms = t("2026-01-01T10:03:00Z");
        assert!(ColdResume.evaluate(&s).is_none(), "still warm");
        s.now_ms = t("2026-01-01T12:14:06Z");
        let a = ColdResume.evaluate(&s).expect("fires");
        assert_eq!(
            a.headline,
            "Idle 2h 14m · cache cold · next msg re-writes 182k"
        );
        assert!(
            a.evidence.starts_with("no call for longer than the 5m TTL"),
            "{}",
            a.evidence
        );
        assert_eq!(a.action, "Done? /clear + hand-off note · else /compact (½)");
        assert_eq!(a.family, "cold-resume");
        assert!(!ColdResume.acted(&s, &a));
        s.apply(&prompt("2026-01-01T12:15:00Z"));
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T12:15:05Z","message":{"id":"m2","model":"claude-opus-5","content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":2,"cache_creation_input_tokens":182000,"output_tokens":10}}}"#).unwrap());
        assert!(ColdResume.acted(&s, &a));
        // The resume hook's own verdict.
        let r = a30_resume();
        let a = ColdResume.evaluate(&r).expect("fires");
        assert!(
            a.evidence
                .starts_with("Claude Code's resume says the cache likely expired · ≈$1.1"),
            "{}",
            a.evidence
        );
        // Below 100k: nothing.
        let mut small = State::new(Pricing::bundled());
        small.session.alive = true;
        small.apply(&prompt("2026-01-01T10:00:00Z"));
        small.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:00:05Z","message":{"id":"m1","model":"claude-opus-5","content":[{"type":"text","text":"done"}],"stop_reason":"end_turn","usage":{"input_tokens":2,"cache_creation_input_tokens":40000,"output_tokens":10}}}"#).unwrap());
        small.now_ms = t("2026-01-01T12:14:06Z");
        assert!(ColdResume.evaluate(&small).is_none());
    }

    /// The saving is the last turn's, these figures a usual one's: said, or
    /// they contradict each other.
    #[test]
    fn a_fresh_start_says_which_turn_its_costs_are_of() {
        let s = crate::advisor_page::tests_support::named("a");
        let a = crate::advisor_page::tests_support::tip_of("A23", &s);
        assert!(a.headline.ends_with("/usual turn"), "{}", a.headline);
        assert!(
            a.evidence.contains("calls a turn, ≈$.18 at 100k"),
            "{}",
            a.evidence
        );
    }
}
