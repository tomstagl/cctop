//! One verdict per overview chart: Good, Watch or Act, one sentence and one
//! Do or Don't. Every threshold is in [`THRESHOLDS`], with where its number
//! comes from; every sentence is fixed, with holes for numbers and
//! structural names (a file's basename, a tool name) only.
//!
//! Each chart's verdict is a pure function of a small facts struct
//! (`*_from`), read from the state by `*Facts::of`, so every level is
//! testable without a transcript.

use serde::Serialize;

use crate::harness_facts::autocompact;
use crate::ui::fmt;
use crate::ui::State;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Good,
    Watch,
    Act,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Good => "Good",
            Level::Watch => "Watch",
            Level::Act => "Act",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    pub level: Level,
    /// One or two sentences, uncut.
    pub text: String,
    /// `Do: …` or `Don't: …`; absent when there is nothing to do yet.
    pub todo: Option<String>,
    /// The verdict's id in `src/metrics/registry.rs`.
    pub metric_id: &'static str,
}

/// A chart's verdict in one short sentence, for the Overview page (#79): the
/// level is the long verdict's, the words name the same measure.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brief {
    pub level: Level,
    /// The row under the chart's title: with the `todo` at most
    /// [`BRIEF_CELLS`] cells.
    pub text: String,
    /// The same beside the chart, in rows of at least [`SIDE_CELLS`] cells.
    pub side: String,
    /// `Do: …`, only at Watch and Act.
    pub todo: Option<String>,
    pub metric_id: &'static str,
}

impl Brief {
    /// The words under the chart's title in rows of `w` cells: one where the
    /// sentence fits, in its shorter form if need be.
    pub fn rows(&self, w: usize) -> Vec<(String, usize)> {
        for s in [&self.text, &self.side] {
            let n = s.chars().count();
            let row = match &self.todo {
                Some(todo) => format!("{s} {todo}"),
                None => s.clone(),
            };
            if row.chars().count() <= w {
                return vec![(row, n)];
            }
        }
        self.side_rows(w)
    }

    /// The words beside the chart in rows of `w` cells, each with the cell
    /// its bold part (the `todo`) starts at. The `todo` starts a row of its
    /// own unless that makes one row more.
    pub fn side_rows(&self, w: usize) -> Vec<(String, usize)> {
        let plain = |s: &str| -> Vec<(String, usize)> {
            words(s, w)
                .into_iter()
                .map(|r| {
                    let n = r.chars().count();
                    (r, n)
                })
                .collect()
        };
        let Some(todo) = &self.todo else {
            return plain(&self.side);
        };
        let mut apart = plain(&self.side);
        apart.extend(words(todo, w).into_iter().map(|r| (r, 0)));
        // One text: the bold part starts where the sentence's words end.
        let mut left = self.side.split_whitespace().count();
        let joined: Vec<(String, usize)> = words(&format!("{} {todo}", self.side), w)
            .into_iter()
            .map(|r| {
                let here: Vec<&str> = r.split(' ').collect();
                let n = left.min(here.len());
                left -= n;
                let mut at = here[..n]
                    .iter()
                    .map(|x| x.chars().count() + 1)
                    .sum::<usize>();
                if n == here.len() {
                    at -= 1;
                }
                (r, at)
            })
            .collect();
        if joined.len() < apart.len() {
            joined
        } else {
            apart
        }
    }
}

/// `s` in rows of at most `w` cells, broken at blanks; a longer word is cut.
pub(crate) fn words(s: &str, w: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in s.split_whitespace() {
        let word = fmt::clip(word, w);
        match out.last_mut() {
            Some(row) if row.chars().count() + 1 + word.chars().count() <= w => {
                row.push(' ');
                row.push_str(&word);
            }
            _ => out.push(word),
        }
    }
    out
}

/// The cells beside `Watch  ` in a row of 60.
pub const BRIEF_CELLS: usize = 53;
/// The cells beside `Watch  ` in the narrowest column of words.
pub const SIDE_CELLS: usize = 25;

/// Which way a measure gets worse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    /// Worse as it grows (watch ≤ act).
    Above,
    /// Worse as it shrinks (watch ≥ act).
    Below,
}

/// One threshold of one chart's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Threshold {
    /// The chart id (`context`, `spend`, `cost_per_turn`, `cache`, `tool_calls`).
    pub chart: &'static str,
    pub id: &'static str,
    /// What is compared, in words.
    pub measure: &'static str,
    pub unit: &'static str,
    pub dir: Dir,
    pub watch: Option<f64>,
    pub act: Option<f64>,
    /// Where the number comes from.
    pub source: &'static str,
}

impl Threshold {
    /// The level `v` reaches on this threshold.
    pub fn level(&self, v: f64) -> Level {
        let past = |t: Option<f64>| {
            t.is_some_and(|t| match self.dir {
                Dir::Above => v >= t,
                Dir::Below => v <= t,
            })
        };
        if past(self.act) {
            Level::Act
        } else if past(self.watch) {
            Level::Watch
        } else {
            Level::Good
        }
    }
}

pub const CTX_TURNS_LEFT: Threshold = Threshold {
    chart: "context",
    id: "ctx_turns_left",
    measure: "turns until Claude Code compacts on its own, at the session's own growth per turn",
    unit: "turns",
    dir: Dir::Below,
    watch: Some(15.0),
    act: Some(5.0),
    source: "drafted; registry turns_until_compaction; coach PRD §5.1 A06 (re-trigger within threshold − 20k)",
};

pub const CTX_HEADROOM: Threshold = Threshold {
    chart: "context",
    id: "ctx_headroom",
    measure: "tokens left before the autocompact threshold",
    unit: "tokens",
    dir: Dir::Below,
    watch: None,
    act: Some(autocompact::WARN_TOKENS as f64),
    source: "harness_facts autocompact::WARN_TOKENS: Claude Code's own \"Context low\" band (registry context_band)",
};

pub const CTX_SIZE: Threshold = Threshold {
    chart: "context",
    id: "ctx_size",
    measure: "tokens in the window, re-read by every call",
    unit: "tokens",
    dir: Dir::Above,
    watch: Some(300_000.0),
    act: None,
    source: "coach PRD §3.1: calls above 300k are 26.5 % of calls and 53.6 % of spend; A23 escalates above 300k (tasks/research-coach/reader-context-cost-anatomy.txt)",
};

pub const CTX_MCP: Threshold = Threshold {
    chart: "context",
    id: "ctx_mcp",
    measure: "MCP tool schemas in every request, per Claude Code's /context",
    unit: "tokens",
    dir: Dir::Above,
    watch: Some(25_000.0),
    act: None,
    source: "drafted at half of A17's 50k prefix (advisor::rules::token::PREFIX_TOKENS); coach PRD §5.1 A07",
};

pub const SPEND_RATE: Threshold = Threshold {
    chart: "spend",
    id: "spend_rate",
    measure: "spend over the last 15 minutes, per minute (registry burn_rate)",
    unit: "USD/min",
    dir: Dir::Above,
    watch: Some(0.30),
    act: Some(1.00),
    source: "drafted; coach PRD §3.1: a turn at > 600k costs $7.32 against $0.41 below 100k",
};

pub const SPEND_BUDGET: Threshold = Threshold {
    chart: "spend",
    id: "spend_budget",
    measure: "share of the --max-budget-usd budget used",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.75),
    act: Some(0.90),
    source: "drafted; registry budget_usd",
};

pub const SPEND_HALT: Threshold = Threshold {
    chart: "spend",
    id: "spend_halt",
    measure: "minutes until the budget halts the session at the current rate",
    unit: "min",
    dir: Dir::Below,
    watch: Some(60.0),
    act: Some(15.0),
    source: "drafted; registry budget_halt_eta",
};

pub const COST_TURN_RATIO: Threshold = Threshold {
    chart: "cost_per_turn",
    id: "cost_turn_ratio",
    measure: "the last two turns' mean cost over the median of the turns before them",
    unit: "×",
    dir: Dir::Above,
    watch: Some(2.0),
    act: Some(4.0),
    source: "drafted; coach PRD §3.1: the context-size gradient (18× between < 100k and > 600k)",
};

pub const COST_TURN_FLOOR: Threshold = Threshold {
    chart: "cost_per_turn",
    id: "cost_turn_floor",
    measure: "the last two turns' mean cost, which must also pass this for the ratio to count",
    unit: "USD",
    dir: Dir::Above,
    watch: Some(0.50),
    act: Some(2.00),
    source: "coach PRD §3.1: a turn below 100k costs $0.41; > 600k $7.32",
};

pub const CACHE_HIT: Threshold = Threshold {
    chart: "cache",
    id: "cache_hit",
    measure: "share of input read from the cache (registry cache_hit_ratio)",
    unit: "ratio",
    dir: Dir::Below,
    watch: Some(0.80),
    act: Some(0.50),
    source: "the cost body's hit tones (src/dashboard.rs body_cost), so the surfaces agree; coach PRD §3.1: cold calls are 1.8 % of calls and 14.6 % of spend",
};

pub const TOOLS_FAILED: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_failed",
    measure: "share of the last three turns' calls that failed (denials excluded), from 6 calls",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.15),
    act: Some(0.30),
    source: "drafted; coach PRD §3.2: 40 failing pairs, 29 blind retries (A38)",
};

pub const TOOLS_HOOKS: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_hooks",
    measure: "hook time per turn, from OpenTelemetry trace spans",
    unit: "ms",
    dir: Dir::Above,
    watch: Some(500.0),
    act: Some(2_000.0),
    source: "mod-pane spec §7 (PRD 7: hook overhead over 500 ms a turn); the act step drafted",
};

pub const TOOLS_REREAD: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_reread",
    measure: "whole-file reads of one file with no edit between",
    unit: "reads",
    dir: Dir::Above,
    watch: Some(3.0),
    act: None,
    source: "registry file_rereads (⚠ at ≥ 3); coach PRD §5.1 A04",
};

pub const TOOLS_READS_PER_EDIT: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_reads_per_edit",
    measure: "reads per edit over the session, from 15 reads",
    unit: "×",
    dir: Dir::Above,
    watch: Some(3.0),
    act: None,
    source:
        "drafted; coach PRD §3.1: exploration is 32.5 % of calls and 51 % of context growth (A25)",
};

// -- gates and wording cuts: rows whose `watch` is the number a verdict
// or a chart compares against, not a level of their own.

pub const CTX_GROWTH_DELTAS: Threshold = Threshold {
    chart: "context",
    id: "ctx_growth_deltas",
    measure: "growth steps (turn to turn) since the last compaction before the turns-left forecast counts",
    unit: "steps",
    dir: Dir::Above,
    watch: Some(2.0),
    act: None,
    source: "mod-pane task 2 review: a velocity from before a compaction is not evidence about the window after it",
};

pub const CTX_COMPACT_DO: Threshold = Threshold {
    chart: "context",
    id: "ctx_compact_do",
    measure: "turns until autocompact within which a Good verdict offers /compact at the end of the task (2× the watch band)",
    unit: "turns",
    dir: Dir::Below,
    watch: Some(30.0),
    act: None,
    source: "2 × ctx_turns_left's watch",
};

pub const CTX_MESSAGES: Threshold = Threshold {
    chart: "context",
    id: "ctx_messages",
    measure: "share of the used window that is the conversation, for \"nearly all of it is your conversation\"",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.8),
    act: None,
    source: "drafted (POC 6 wording)",
};

pub const SPEND_LIMIT: Threshold = Threshold {
    chart: "spend",
    id: "spend_limit",
    measure: "share of the account's spend limit used (status line, PRD 2)",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.80),
    act: Some(1.0),
    source:
        "mod-pane task 2 review; the coach's limits light is ◐ at ≥ 80 % and ● once it is reached (registry coach_limits)",
};

pub const SPEND_PRICED_GAP: Threshold = Threshold {
    chart: "spend",
    id: "spend_priced_gap",
    measure: "gap between the priced turns (the line) and Claude Code's own count (the figure) before a readout names both",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.02),
    act: None,
    source: "mod-pane task 2 review",
};

pub const SPEND_JUMP_FROM: Threshold = Threshold {
    chart: "spend",
    id: "spend_jump_from",
    measure: "priced turns before any turn can be a jump (the first turn, which writes the cache, never is)",
    unit: "turns",
    dir: Dir::Above,
    watch: Some(3.0),
    act: None,
    source: "drafted: a median needs a few turns",
};

pub const TOOLS_FAILED_FROM: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_failed_from",
    measure: "calls in the last three turns before tools_failed counts",
    unit: "calls",
    dir: Dir::Above,
    watch: Some(6.0),
    act: None,
    source: "drafted: two failures of three calls is not a pattern (A38 needs three in a row)",
};

pub const TOOLS_READS_FROM: Threshold = Threshold {
    chart: "tool_calls",
    id: "tools_reads_from",
    measure: "whole-file reads before tools_reads_per_edit counts",
    unit: "reads",
    dir: Dir::Above,
    watch: Some(15.0),
    act: None,
    source: "drafted; coach PRD §5.2 A25 (a run of ≥ 8 read-only calls)",
};

pub const CACHE_COUNTDOWN_1H: Threshold = Threshold {
    chart: "cache",
    id: "cache_countdown_1h",
    measure: "time left on a 1 h cache entry when the countdown turns warn",
    unit: "ms",
    dir: Dir::Below,
    watch: Some(300_000.0),
    act: None,
    source: "registry coach_cache (the last 5 min of a 1 h entry); coach PRD §5.2 A19",
};

pub const CACHE_COUNTDOWN_5M: Threshold = Threshold {
    chart: "cache",
    id: "cache_countdown_5m",
    measure: "time left on a 5 min cache entry when the countdown turns warn",
    unit: "ms",
    dir: Dir::Below,
    watch: Some(120_000.0),
    act: None,
    source: "registry coach_cache (the last 2 min of a 5 m entry); coach PRD §5.2 A19",
};

pub const COST_CAUSE_SHARE: Threshold = Threshold {
    chart: "cost_per_turn",
    id: "cost_cause_share",
    measure: "share of the last two turns' cost that agents or rebuilds must account for to be named the cause, else the context",
    unit: "ratio",
    dir: Dir::Above,
    watch: Some(0.5),
    act: None,
    source: "drafted: at least half of the cost is what the sentence names; the larger of agents and rebuilds wins",
};

/// Every threshold, one row each: the table `docs/verdicts.md` is made of.
pub const THRESHOLDS: &[Threshold] = &[
    CTX_TURNS_LEFT,
    CTX_HEADROOM,
    CTX_SIZE,
    CTX_MCP,
    CTX_GROWTH_DELTAS,
    CTX_COMPACT_DO,
    CTX_MESSAGES,
    SPEND_RATE,
    SPEND_BUDGET,
    SPEND_HALT,
    SPEND_LIMIT,
    SPEND_PRICED_GAP,
    SPEND_JUMP_FROM,
    COST_TURN_RATIO,
    COST_TURN_FLOOR,
    COST_CAUSE_SHARE,
    CACHE_HIT,
    CACHE_COUNTDOWN_1H,
    CACHE_COUNTDOWN_5M,
    TOOLS_FAILED,
    TOOLS_FAILED_FROM,
    TOOLS_HOOKS,
    TOOLS_REREAD,
    TOOLS_READS_PER_EDIT,
    TOOLS_READS_FROM,
];

/// A gate row's number (its `watch`).
pub fn gate(t: &Threshold) -> f64 {
    t.watch.or(t.act).unwrap_or(0.0)
}

/// `$18.75`: every dollar figure of the overview, two decimals.
pub fn money(v: f64) -> String {
    format!("${v:.2}")
}

/// What is left of `usd` after `less`, counted from the two as they are
/// printed: beside them it may not be a cent off.
pub fn money_left(usd: f64, less: f64) -> String {
    let cents = |v: f64| (v * 100.0).round();
    money((cents(usd) - cents(less)).max(0.0) / 100.0)
}

fn verdict(level: Level, text: String, todo: Option<&str>, metric_id: &'static str) -> Verdict {
    Verdict {
        level,
        text,
        todo: todo.map(str::to_string),
        metric_id,
    }
}

fn worst(levels: &[Level]) -> Level {
    levels.iter().copied().max().unwrap_or(Level::Good)
}

/// `29 more turns`, `1 more turn`.
fn turns_word(n: f64) -> String {
    let n = n.ceil().max(1.0) as u64;
    format!("{n} more turn{}", if n == 1 { "" } else { "s" })
}

/// `1M`, `200k`: a window as people name it.
pub fn window_words(n: u64) -> String {
    if n >= 1_000_000 && n % 1_000_000 == 0 {
        format!("{}M", n / 1_000_000)
    } else {
        fmt::tokens(n)
    }
}

/// 100 only for all of it.
fn whole_percent(r: f64) -> u64 {
    let n = (r * 100.0).round();
    (if r < 1.0 { n.min(99.0) } else { n }) as u64
}

fn pct(r: f64) -> String {
    format!("{} %", whole_percent(r))
}

// -- context --------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextFacts {
    /// Turns that made an API call.
    pub turns: usize,
    pub size: u64,
    pub window: u64,
    /// The autocompact threshold.
    pub threshold: u64,
    /// Turns until autocompact, only once the window has grown at least
    /// [`CTX_GROWTH_DELTAS`] steps since the last compaction.
    pub turns_left: Option<f64>,
    /// The coach's context light for the same state: the verdict never
    /// says more than the light (Quiet → Good).
    pub light: Level,
    /// MCP tools in the window, per Claude Code's own `/context` (PRD 3).
    pub mcp_tokens: Option<u64>,
    /// Messages ÷ the used window, per the same capture.
    pub messages_share: Option<f64>,
    /// `≈` when the threshold is cctop's estimate of Claude Code's default.
    pub threshold_mark: &'static str,
    /// Autocompact is on and fires well before the window is full (a 400K
    /// auto-compact window on a 1M model, a learned or configured
    /// threshold): the room is counted to the threshold, not the window.
    pub compacts_early: bool,
    /// Autocompact is switched off: the window fills up instead.
    pub compact_off: bool,
}

impl ContextFacts {
    pub fn of(state: &State) -> ContextFacts {
        let v = state.context();
        let cap = state.current_context_capture().map(|c| c.0);
        let used = |cats: &[(String, u64)]| cats.iter().map(|(_, t)| *t).sum::<u64>();
        let by = |name: &str| {
            cap.and_then(|c| {
                c.categories
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))
                    .map(|(_, t)| *t)
            })
        };
        ContextFacts {
            turns: v.history.len(),
            size: v.size,
            window: v.window,
            threshold: v.threshold,
            turns_left: trusted_turns_left(state),
            light: match crate::coach::context_light(state).level {
                crate::coach::Level::Quiet => Level::Good,
                crate::coach::Level::Watch => Level::Watch,
                crate::coach::Level::Act => Level::Act,
            },
            mcp_tokens: cap.map(|_| by("MCP tools").unwrap_or(0)),
            messages_share: cap.and_then(|c| {
                let u = used(&c.categories);
                (u > 0).then(|| by("Messages").unwrap_or(0) as f64 / u as f64)
            }),
            threshold_mark: v.threshold_mark(),
            compacts_early: v.threshold < autocompact::threshold(v.window)
                && !state.bands().disabled,
            compact_off: state.bands().disabled,
        }
    }
}

/// What each measure of the context says; the level is the worst of them, at
/// most the coach's light.
struct ContextLevels {
    by_turns: Level,
    by_room: Level,
    by_size: Level,
    by_mcp: Level,
    measured: Level,
    level: Level,
}

impl ContextFacts {
    fn levels(&self) -> ContextLevels {
        let headroom = self.threshold.saturating_sub(self.size) as f64;
        let by_turns = self
            .turns_left
            .map_or(Level::Good, |n| CTX_TURNS_LEFT.level(n));
        let by_room = CTX_HEADROOM.level(headroom);
        let by_size = CTX_SIZE.level(self.size as f64);
        let by_mcp = self
            .mcp_tokens
            .map_or(Level::Good, |t| CTX_MCP.level(t as f64));
        let measured = worst(&[by_turns, by_room, by_size, by_mcp]);
        ContextLevels {
            by_turns,
            by_room,
            by_size,
            by_mcp,
            measured,
            level: measured.min(self.light),
        }
    }
}

/// Turns until autocompact at the session's growth, once the window has
/// grown [`CTX_GROWTH_DELTAS`] steps since the last compaction (before
/// that, the growth rate describes a window that is gone).
pub fn trusted_turns_left(state: &State) -> Option<f64> {
    let v = state.context();
    let since = v.compactions.last().map_or(0, |c| c.turn);
    let turns = state
        .agg
        .turns
        .iter()
        .filter(|t| t.api_calls > 0 && t.number >= since)
        .count();
    if (turns.saturating_sub(1) as f64) < gate(&CTX_GROWTH_DELTAS) {
        return None;
    }
    v.turns_until_compaction()
}

pub fn context(state: &State) -> Verdict {
    context_from(&ContextFacts::of(state))
}

pub fn context_from(f: &ContextFacts) -> Verdict {
    const ID: &str = "verdict_context";
    if f.turns == 0 || f.size == 0 {
        return verdict(
            Level::Good,
            "Nothing in the window yet: the first turn sets its size.".into(),
            None,
            ID,
        );
    }
    let ContextLevels {
        by_turns,
        by_room,
        by_size,
        by_mcp,
        measured,
        level,
    } = f.levels();
    let size = fmt::tokens(f.size);
    let window = window_words(f.window);
    let end = if f.compact_off {
        "the window is full"
    } else {
        "Claude Code compacts on its own"
    };
    match level {
        Level::Act => {
            let text = if f.size >= f.threshold && f.compact_off {
                format!("{size} of {window}: almost full.")
            } else if f.size >= f.threshold {
                format!("{size} of {window}: past the point where Claude Code compacts on its own.")
            } else {
                match f.turns_left {
                    Some(n) => format!(
                        "{size} of {window}: {end} in about {}.",
                        turns_word(n).replace(" more", "")
                    ),
                    None => format!(
                        "{size} of {window}: inside the last {} before {end}.",
                        fmt::tokens(autocompact::WARN_TOKENS)
                    ),
                }
            };
            verdict(
                level,
                text,
                Some("Do: /compact now with a focus, or write a hand-off note and /clear."),
                ID,
            )
        }
        Level::Watch => {
            if by_room >= Level::Watch {
                verdict(
                    level,
                    format!(
                        "{size} of {window}: inside the last {} before {end}.",
                        fmt::tokens(autocompact::WARN_TOKENS)
                    ),
                    Some("Do: /compact at the next break, not mid-task."),
                    ID,
                )
            } else if by_turns >= Level::Watch {
                let n = f.turns_left.unwrap_or(0.0);
                verdict(
                    level,
                    format!("About {} before {end}.", turns_word(n)),
                    Some("Do: /compact at the next break, not mid-task."),
                    ID,
                )
            } else if by_size >= Level::Watch {
                verdict(
                    level,
                    format!("{size} in the window: every call re-reads all of it."),
                    Some("Do: when this task is done, write a hand-off note and /clear."),
                    ID,
                )
            } else {
                let mcp = f.mcp_tokens.unwrap_or(0);
                verdict(
                    level,
                    format!(
                        "MCP tools take {} ({}) of every request.",
                        fmt::tokens(mcp),
                        pct(mcp as f64 / f.window.max(1) as f64)
                    ),
                    Some("Do: turn off the MCP servers this task does not use (/mcp)."),
                    ID,
                )
            }
        }
        Level::Good => {
            // The coach's light can cap a worse measure at Good: then the
            // figures are said plainly, never as "plenty of room".
            let lead = if measured > Level::Good {
                format!("{size} of {window}")
            } else {
                "Plenty of room".to_string()
            };
            let mut text = match f.turns_left {
                Some(n) => format!("{lead}: about {} before {end}.", turns_word(n)),
                None if f.compacts_early => format!(
                    "{lead}: {}{} before {end}.",
                    f.threshold_mark,
                    fmt::tokens(f.threshold.saturating_sub(f.size))
                ),
                None => format!(
                    "{lead}: {} free.",
                    fmt::tokens(f.window.saturating_sub(f.size))
                ),
            };
            if let Some(mcp) = f.mcp_tokens.filter(|t| *t > 0) {
                text.push_str(&format!(
                    " MCP tools take {} ({}){}.",
                    fmt::tokens(mcp),
                    pct(mcp as f64 / f.window.max(1) as f64),
                    if by_mcp == Level::Good {
                        ", which is fine"
                    } else {
                        " of every request"
                    }
                ));
            }
            if f.messages_share.is_some_and(|s| s >= gate(&CTX_MESSAGES)) {
                text.push_str(" Nearly all of it is your conversation.");
            }
            // The Do only while autocompact is near enough to plan for.
            let near = f
                .turns_left
                .is_some_and(|n| CTX_COMPACT_DO.level(n) != Level::Good);
            verdict(
                level,
                text,
                near.then_some("Do: /compact when you finish this task, not mid-way."),
                ID,
            )
        }
    }
}

// -- spend ----------------------------------------------------------------

/// What a jump in spend was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JumpKind {
    /// A subagent launched in the turn.
    Agent,
    /// The cache was rebuilt in the turn.
    Rebuild,
    /// Neither: many calls, or a large context re-sent.
    Turn,
}

impl JumpKind {
    pub fn words(self) -> &'static str {
        match self {
            JumpKind::Agent => "a helper agent",
            JumpKind::Rebuild => "a cache rebuild",
            JumpKind::Turn => "a costly turn",
        }
    }
}

/// A turn that cost at least twice the typical turn (and $0.50).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jump {
    pub turn: usize,
    pub usd: f64,
    pub kind: JumpKind,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpendFacts {
    /// The session's spend so far (`cost_combined`), `None` without a price.
    pub total: Option<f64>,
    /// Over the last 15 minutes.
    pub per_min: Option<f64>,
    pub jumps: Vec<Jump>,
    /// `(used, total)` of a `--max-budget-usd` budget (PRD 4).
    pub budget: Option<(f64, f64)>,
    /// The account's spend limit (status line, PRD 2): the share used and
    /// the limits panel's text (`spend $412 / $500 · monthly`).
    pub spend_limit: Option<(f64, String)>,
}

impl SpendFacts {
    pub fn of(state: &State) -> SpendFacts {
        let rates =
            crate::metrics::cost::rates(&state.agg, state.cost.pricing(), state.minute_ms());
        SpendFacts {
            total: state.cost_combined().map(|c| c.usd),
            per_min: rates.usd_per_hour.map(|h| h / 60.0),
            jumps: spend_jumps(state),
            budget: state.budget_usd.map(|(used, total, _)| (used, total)),
            spend_limit: spend_limit(&state.status_facts),
        }
    }

    /// Minutes until the budget halts the session at the current rate.
    pub fn halt_min(&self) -> Option<f64> {
        let (used, total) = self.budget?;
        let rate = self.per_min.filter(|r| *r > 0.0)?;
        Some((total - used).max(0.0) / rate)
    }
}

/// The share of the spend limit used and its text, when the status line
/// carries one (in dollars with a limit, else as a percentage).
pub fn spend_limit(f: &crate::ui::state::StatusFacts) -> Option<(f64, String)> {
    let ratio = match f.spend_limit_usd {
        Some((used, Some(limit))) if limit > 0.0 => used / limit,
        _ => f.spend_limit_pct? / 100.0,
    };
    Some((ratio, crate::dashboard::spend_limit_text(f)?))
}

pub fn spend(state: &State) -> Verdict {
    spend_from(&SpendFacts::of(state))
}

/// `Two jumps: a helper agent in turn 3 ($1.85) and a cache rebuild in turn 11 ($2.31).`
fn jumps_sentence(jumps: &[Jump]) -> String {
    let shown: Vec<String> = jumps
        .iter()
        .rev()
        .take(2)
        .rev()
        .map(|j| format!("{} in turn {} ({})", j.kind.words(), j.turn, money(j.usd)))
        .collect();
    match (jumps.len(), shown.as_slice()) {
        (0, _) => String::new(),
        (1, [one]) => format!(" One jump: {one}."),
        (2, [a, b]) => format!(" Two jumps: {a} and {b}."),
        (n, [a, b]) => format!(" {n} jumps, the last two {a} and {b}."),
        _ => String::new(),
    }
}

pub fn spend_from(f: &SpendFacts) -> Verdict {
    const ID: &str = "verdict_spend";
    let Some(total) = f.total else {
        return verdict(
            Level::Good,
            "No price for this model, so spend is not known.".into(),
            None,
            ID,
        );
    };
    if total <= 0.0 {
        return verdict(Level::Good, "Nothing spent yet.".into(), None, ID);
    }
    let by_rate = f.per_min.map_or(Level::Good, |r| SPEND_RATE.level(r));
    let by_budget = f
        .budget
        .filter(|(_, t)| *t > 0.0)
        .map_or(Level::Good, |(u, t)| SPEND_BUDGET.level(u / t));
    let by_halt = f.halt_min().map_or(Level::Good, |m| SPEND_HALT.level(m));
    let by_limit = f
        .spend_limit
        .as_ref()
        .map_or(Level::Good, |(r, _)| SPEND_LIMIT.level(*r));
    let level = worst(&[by_rate, by_budget, by_halt, by_limit]);
    let rate = match f.per_min {
        Some(r) => format!("{} a minute.", money(r)),
        None => format!("{} so far, nothing in the last 15 minutes.", money(total)),
    };
    let jumps = jumps_sentence(&f.jumps);
    if by_budget.max(by_halt) == level && level != Level::Good {
        let (used, budget) = f.budget.unwrap_or_default();
        let halt = f
            .halt_min()
            .map(|m| format!(" At this rate it halts in about {:.0} minutes.", m.ceil()))
            .unwrap_or_default();
        return verdict(
            level,
            format!(
                "{} of the {} budget used.{halt}",
                money(used),
                money(budget)
            ),
            Some(if level == Level::Act {
                "Do: finish the current step now, or start again with a larger --max-budget-usd."
            } else {
                "Do: keep the remaining steps small; the budget stops the session when it runs out."
            }),
            ID,
        );
    }
    if by_limit == level && level != Level::Good {
        let (r, text) = f.spend_limit.clone().unwrap_or_default();
        return verdict(
            level,
            format!("{text}: {} of the spend limit used.", pct(r)),
            Some("Do: keep to the work that matters; at the limit every session on the account stops."),
            ID,
        );
    }
    // The Do names what the latest jump was; without one, the context.
    let todo = match (level, f.jumps.last().map(|j| j.kind)) {
        (Level::Good, _) => "Do: /clear between unrelated tasks to keep it that way.",
        (_, Some(JumpKind::Agent)) => "Do: give helper agents narrower tasks, or a cheaper model.",
        (_, Some(JumpKind::Rebuild)) => "Do: keep the cache warm; the cache chart says how.",
        (Level::Act, _) => {
            "Do: stop and /compact, or hand off and /clear; every turn re-reads the whole context."
        }
        (_, _) => "Do: /clear between unrelated tasks; a smaller context makes every turn cheaper.",
    };
    verdict(level, format!("{rate}{jumps}"), Some(todo), ID)
}

// -- cost per turn --------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CostTurnFacts {
    /// `(turn, USD)` of the turns that made an API call, priced, in order
    /// (the turn's own calls and the agents it launched).
    pub costs: Vec<(usize, f64)>,
    /// The context every turn now re-sends.
    pub context: u64,
    /// Requests passed 200k tokens (the status line's flag, PRD 2).
    pub over_200k: bool,
    /// USD of the agents each turn launched.
    pub agents: std::collections::BTreeMap<usize, f64>,
    /// USD of each turn's located cache rebuilds, at the cache-write price.
    pub rebuilds: std::collections::BTreeMap<usize, f64>,
    /// Turns whose rebuild only the API's own reason tells of: no price.
    pub rebuilt: std::collections::BTreeSet<usize>,
    /// The turns that made an API call, priced or not.
    pub turns: usize,
}

/// What made the latest turns dear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cause {
    /// Every call re-sends a large context.
    Context,
    Agents(f64),
    Rebuilds(f64),
    /// The dearer turn rebuilt the cache, for a price nobody located.
    Rebuilt(usize),
}

impl CostTurnFacts {
    pub fn of(state: &State) -> CostTurnFacts {
        CostTurnFacts {
            costs: turn_costs(state),
            context: state.context().size,
            over_200k: state.status_facts.exceeds_200k_tokens,
            agents: agent_costs(state),
            rebuilds: rebuild_costs(state),
            rebuilt: crate::overview::rebuilt_unlocated(state),
            turns: state.agg.turns.iter().filter(|t| t.api_calls > 0).count(),
        }
    }

    /// The cause of the `turns`' cost: agents or rebuilds when either is at
    /// least [`COST_CAUSE_SHARE`] of it (the larger wins), a rebuild without
    /// a price in the dearest of them, else the context.
    pub fn cause(&self, turns: &[(usize, f64)]) -> Cause {
        let total: f64 = turns.iter().map(|(_, c)| *c).sum();
        let sum = |m: &std::collections::BTreeMap<usize, f64>| -> f64 {
            turns.iter().filter_map(|(t, _)| m.get(t)).sum()
        };
        let (a, r) = (sum(&self.agents), sum(&self.rebuilds));
        let share = gate(&COST_CAUSE_SHARE);
        if a >= r && a > 0.0 && a >= total * share {
            Cause::Agents(a)
        } else if r > 0.0 && r >= total * share {
            Cause::Rebuilds(r)
        } else {
            let dearest = turns.iter().max_by(|a, b| a.1.total_cmp(&b.1));
            match dearest.filter(|(t, _)| self.rebuilt.contains(t)) {
                Some((t, _)) => Cause::Rebuilt(*t),
                None => Cause::Context,
            }
        }
    }

    /// The last two turns' mean over the median of the turns before them.
    fn ratio(&self) -> Option<f64> {
        let (before, recent) = self.costs.split_at(self.costs.len().saturating_sub(2));
        let mean = recent.iter().map(|c| c.1).sum::<f64>() / recent.len().max(1) as f64;
        median(before.iter().map(|c| c.1).collect())
            .filter(|t| *t > 0.0)
            .map(|t| mean / t)
    }

    /// The median turn: what the figure calls typical.
    pub fn typical(&self) -> Option<f64> {
        median(self.costs.iter().map(|(_, c)| *c).collect())
    }
}

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub fn cost_per_turn(state: &State) -> Verdict {
    cost_per_turn_from(&CostTurnFacts::of(state))
}

pub fn cost_per_turn_from(f: &CostTurnFacts) -> Verdict {
    const ID: &str = "verdict_cost_per_turn";
    let todo_good =
        "Do: keep unrelated tasks apart with /clear; turns get dearer as the context grows.";
    match f.costs.as_slice() {
        [] => return verdict(Level::Good, "No priced turn yet.".into(), None, ID),
        [(_, c)] => {
            return verdict(
                Level::Good,
                format!("One turn so far, at {}.", money(*c)),
                Some(todo_good),
                ID,
            )
        }
        _ => {}
    }
    let n = f.costs.len();
    let recent: Vec<f64> = f.costs[n.saturating_sub(2)..]
        .iter()
        .map(|(_, c)| *c)
        .collect();
    let ratio = f.ratio();
    let mean = recent.iter().sum::<f64>() / recent.len() as f64;
    let level = ratio.map_or(Level::Good, |r| {
        COST_TURN_RATIO.level(r).min(COST_TURN_FLOOR.level(mean))
    });
    let typical = f.typical().unwrap_or(0.0);
    let cause = f.cause(&f.costs[n.saturating_sub(2)..]);
    let why = match cause {
        Cause::Context => format!("every turn now re-sends {}", fmt::tokens(f.context)),
        Cause::Agents(a) => format!("helper agents account for {}", money(a)),
        Cause::Rebuilds(r) => format!("cache rebuilds account for {}", money(r)),
        Cause::Rebuilt(t) => format!("the cache was rebuilt in turn {t}"),
    };
    let todo = |act: bool| match cause {
        Cause::Agents(_) => "Do: give helper agents narrower tasks, or a cheaper model.",
        Cause::Rebuilds(_) | Cause::Rebuilt(_) => {
            "Do: keep the cache warm; the cache chart says how."
        }
        Cause::Context if act => "Do: /compact now, or write a hand-off note and /clear.",
        Cause::Context => "Do: /compact at the next break.",
    };
    let last_two = format!(
        "The last two turns cost {} and {}",
        money(recent[0]),
        money(recent[recent.len() - 1])
    );
    let long = if f.over_200k {
        " Requests are past 200k tokens."
    } else {
        ""
    };
    match level {
        Level::Act => verdict(
            level,
            format!(
                "{last_two}, {:.0}× the turns before: {why}.{long}",
                ratio.unwrap_or(0.0),
            ),
            Some(todo(true)),
            ID,
        ),
        Level::Watch => verdict(
            level,
            format!("{last_two}: {why}.{long}"),
            Some(todo(false)),
            ID,
        ),
        Level::Good => verdict(
            level,
            format!("Turns cost about {} each.{long}", money(typical)),
            Some(todo_good),
            ID,
        ),
    }
}

// -- cache ----------------------------------------------------------------

/// A located cache miss (PRD 1), as the verdict and `prevent[]` need it.
#[derive(Debug, Clone, PartialEq)]
pub struct Miss {
    pub turn: usize,
    /// `LocatedCause::kind()`.
    pub kind: &'static str,
    /// The changed parameter of a `params_changed` miss (`effort`, `model`).
    pub field: Option<&'static str>,
    /// A `tools_changed` miss names an MCP tool (`mcp__…`), not a built-in
    /// or deferred tool Claude Code loaded itself.
    pub mcp: bool,
    pub tokens: u64,
}

impl Miss {
    pub fn of(m: &crate::requests::LocatedMiss) -> Option<Miss> {
        let (field, mcp) = cause_parts(&m.cause);
        Some(Miss {
            turn: m.turn?,
            kind: m.cause.kind(),
            field,
            mcp,
            tokens: m.tokens,
        })
    }

    /// The habit that avoids this rebuild, for the causes the person can
    /// prevent; `None` for the rest.
    pub fn habit(&self) -> Option<&'static str> {
        habit(self.kind, self.field, self.mcp)
    }
}

/// A cause's changed parameter, and whether a tools change names an MCP tool.
fn cause_parts(c: &crate::requests::LocatedCause) -> (Option<&'static str>, bool) {
    use crate::requests::LocatedCause;
    match c {
        LocatedCause::ParamsChanged { field, .. } => (Some(*field), false),
        LocatedCause::ToolsChanged { added, removed, .. } => (
            None,
            added.iter().chain(removed).any(|n| n.starts_with("mcp__")),
        ),
        _ => (None, false),
    }
}

/// The habit for a located cause.
pub fn habit_of(c: &crate::requests::LocatedCause) -> Option<&'static str> {
    let (field, mcp) = cause_parts(c);
    habit(c.kind(), field, mcp)
}

/// Located cause → the habit that avoids it. Fixed sentences. A tools
/// change counts only when an MCP tool came or went: a built-in tool
/// Claude Code loads on demand (deferred tools) is not the person's doing.
pub fn habit(kind: &str, field: Option<&str>, mcp: bool) -> Option<&'static str> {
    Some(match (kind, field) {
        ("tools_changed", _) if mcp => "Connect the MCP servers you need before your first prompt.",
        ("prefix_rewritten", _) => {
            "Steer forward with a new message instead of editing or rewinding an old one."
        }
        ("params_changed", Some("effort")) => {
            "Pick the effort level at the start, or change it right after /clear."
        }
        ("params_changed", Some("model")) => {
            "Pick the model at the start, or switch right after /clear."
        }
        ("expired", _) => "Reply before the cache expires, or /clear before a long break.",
        _ => return None,
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CacheFacts {
    /// Turns that made an API call: the first writes the cache, so a hit
    /// ratio says something from the second on.
    pub turns: usize,
    pub hit: Option<f64>,
    pub misses: Vec<Miss>,
    /// What the avoidable rebuilds cost at the cache-write price.
    pub avoidable_usd: Option<f64>,
    /// `5 minutes` or `1 hour`.
    pub ttl_words: &'static str,
    /// The first turn a per-turn chart shows, when it cuts the session.
    pub shown_from: Option<usize>,
}

impl CacheFacts {
    pub fn of(state: &State) -> CacheFacts {
        let misses: Vec<Miss> = state
            .requests
            .misses()
            .iter()
            .filter_map(Miss::of)
            .collect();
        // Each avoidable rebuild at the price of the model that wrote it;
        // `None` when one of them is unpriced.
        let avoidable_usd: Option<f64> = state
            .requests
            .misses()
            .iter()
            .filter(|l| Miss::of(l).is_some_and(|m| m.habit().is_some()))
            .map(|l| crate::advisor::rules::miss_usd(state, l))
            .sum();
        CacheFacts {
            turns: state.agg.turns.iter().filter(|t| t.api_calls > 0).count(),
            hit: state
                .cache
                .hit_ratio
                .or_else(|| state.agg.total.cache_hit_ratio()),
            avoidable_usd,
            misses,
            ttl_words: match state.cache_ttl_ms() {
                3_600_000 => "1 hour",
                _ => "5 minutes",
            },
            shown_from: None,
        }
    }
}

pub fn cache(state: &State) -> Verdict {
    cache_with(state, None)
}

/// The cache verdict for a chart that shows the turns from `shown_from` on.
pub fn cache_with(state: &State, shown_from: Option<usize>) -> Verdict {
    let mut f = CacheFacts::of(state);
    f.shown_from = shown_from;
    cache_from(&f)
}

pub fn cache_from(f: &CacheFacts) -> Verdict {
    const ID: &str = "verdict_cache";
    let Some(hit) = f.hit.filter(|_| f.turns > 1) else {
        return verdict(
            Level::Good,
            "The first turn writes the cache; nothing to reuse yet.".into(),
            None,
            ID,
        );
    };
    let level = CACHE_HIT.level(hit);
    let avoidable: Vec<&Miss> = f.misses.iter().filter(|m| m.habit().is_some()).collect();
    let tokens: u64 = avoidable.iter().map(|m| m.tokens).sum();
    let price = f
        .avoidable_usd
        .map(|u| format!(", about {}", money(u)))
        .unwrap_or_default();
    let good = level == Level::Good;
    let shown = avoidable
        .iter()
        .filter(|m| f.shown_from.is_none_or(|from| m.turn >= from))
        .count();
    let how = match shown {
        0 => String::new(),
        n if n == avoidable.len() => " How, below.".to_string(),
        n => format!(" How for the {n} in the turns shown, below."),
    };
    let but = if good { "But " } else { "" };
    let all = if good { "all" } else { "All" };
    let the = if good { "the" } else { "The" };
    let rebuilds = match (avoidable.len(), f.misses.len()) {
        (0, 0) => String::new(),
        (0, 1) => " One rebuild, with no habit that avoids it.".into(),
        (0, n) => format!(" {n} rebuilds, none with a habit that avoids it."),
        (1, 1) => format!(
            " {but}{the} one rebuild ({} tokens{price}) was avoidable.{how}",
            fmt::tokens(tokens)
        ),
        (k, n) if k == n => format!(
            " {but}{all} {n} rebuilds ({} tokens{price}) were avoidable.{how}",
            fmt::tokens(tokens)
        ),
        (k, n) => format!(
            " {but}{k} of {n} rebuilds ({} tokens{price}) were avoidable.{how}",
            fmt::tokens(tokens)
        ),
    };
    // The habit of the costliest avoidable cause, else keeping it warm.
    let top = avoidable
        .iter()
        .max_by_key(|m| m.tokens)
        .and_then(|m| m.habit());
    let warm = format!("Do: reply within {} so the cache stays warm.", f.ttl_words);
    let todo = top
        .map(|h| format!("Do: {}", lower_first(h)))
        .unwrap_or(warm);
    let text = if good {
        format!("Reused {}.{rebuilds}", pct(hit))
    } else {
        format!("Only {} reused.{rebuilds}", pct(hit))
    };
    Verdict {
        level,
        text,
        todo: Some(todo),
        metric_id: ID,
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

// -- tool calls -----------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolFacts {
    pub calls: usize,
    pub failed: usize,
    /// Whole-file reads (Read, and Bash readers) and edits (Edit, Write).
    pub reads: usize,
    pub edits: usize,
    /// The most re-read file: basename, whole reads with no edit between,
    /// the tokens its reads put in the window.
    pub reread: Option<(String, usize, u64)>,
    /// Calls and failures (denials excluded) of the last three turns.
    pub recent_calls: usize,
    pub recent_failed: usize,
    /// Mean hook time per turn with hooks (PRD 7; trace spans only).
    pub hook_ms_per_turn: Option<u64>,
}

impl ToolFacts {
    pub fn of(state: &State) -> ToolFacts {
        let calls = &state.tools.calls;
        let failed = |c: &crate::tools::Call| c.is_error && c.denial.is_none();
        let last_turns: Vec<usize> = {
            let mut t: Vec<usize> = calls.iter().map(|c| c.turn).collect();
            t.sort_unstable();
            t.dedup();
            t.into_iter().rev().take(3).collect()
        };
        let recent: Vec<&crate::tools::Call> = calls
            .iter()
            .filter(|c| last_turns.contains(&c.turn))
            .collect();
        let reread = state
            .files
            .files
            .values()
            .filter(|f| f.reads_since_edit > 0)
            .max_by_key(|f| (f.reads_since_edit, std::cmp::Reverse(f.path.clone())))
            .map(|f| {
                // The tokens of the reads the count is of: the file's last
                // `reads_since_edit` reads, still in the window.
                let tokens: u64 = calls
                    .iter()
                    .rev()
                    .filter(|c| c.path.as_deref() == Some(f.path.as_str()))
                    .filter(|c| c.class == crate::phase::ToolClass::Explore)
                    .take(f.reads_since_edit)
                    .filter(|c| !c.cleared)
                    .map(|c| c.result_tokens_est)
                    .sum();
                (basename(&f.path), f.reads_since_edit, tokens)
            });
        let hooks = state.hook_ms_by_turn();
        let hook_total: u64 = hooks
            .iter()
            .flat_map(|(_, by, _)| by.values())
            .fold(0, |a: u64, b| a.saturating_add(*b));
        ToolFacts {
            calls: calls.len(),
            failed: calls.iter().filter(|c| failed(c)).count(),
            reads: state
                .files
                .files
                .values()
                .map(|f| f.reads.saturating_sub(f.cheap_reads))
                .sum(),
            edits: state.files.files.values().map(|f| f.edits + f.writes).sum(),
            reread,
            recent_calls: recent.len(),
            recent_failed: recent.iter().filter(|c| failed(c)).count(),
            hook_ms_per_turn: (!hooks.is_empty()).then(|| hook_total / hooks.len() as u64),
        }
    }
}

/// What each measure of the tool calls says; the level is the worst of them.
struct ToolLevels {
    by_failed: Level,
    by_hooks: Level,
    by_reread: Level,
    level: Level,
}

impl ToolFacts {
    fn levels(&self) -> ToolLevels {
        let by_failed = if self.recent_calls as f64 >= gate(&TOOLS_FAILED_FROM) {
            TOOLS_FAILED.level(self.recent_failed as f64 / self.recent_calls as f64)
        } else {
            Level::Good
        };
        let by_hooks = self
            .hook_ms_per_turn
            .map_or(Level::Good, |ms| TOOLS_HOOKS.level(ms as f64));
        let by_reread = self
            .reread
            .as_ref()
            .map_or(Level::Good, |(_, n, _)| TOOLS_REREAD.level(*n as f64));
        let by_ratio = if self.reads as f64 >= gate(&TOOLS_READS_FROM) {
            TOOLS_READS_PER_EDIT.level(self.reads as f64 / self.edits.max(1) as f64)
        } else {
            Level::Good
        };
        ToolLevels {
            by_failed,
            by_hooks,
            by_reread,
            level: worst(&[by_failed, by_hooks, by_reread, by_ratio]),
        }
    }
}

/// A path's last component: the structural name the words may carry,
/// cut at 40 cells.
pub fn basename(path: &str) -> String {
    let b = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    fmt::clip(&b, 40)
}

pub fn tool_calls(state: &State) -> Verdict {
    tool_calls_from(&ToolFacts::of(state))
}

pub fn tool_calls_from(f: &ToolFacts) -> Verdict {
    const ID: &str = "verdict_tool_calls";
    if f.calls == 0 {
        return verdict(Level::Good, "No tool calls yet.".into(), None, ID);
    }
    let ToolLevels {
        by_failed,
        by_hooks,
        by_reread,
        level,
    } = f.levels();
    if level == Level::Good {
        return verdict(
            level,
            format!(
                "{} {}, {} failed.",
                f.calls,
                if f.calls == 1 { "call" } else { "calls" },
                f.failed
            ),
            Some("Do: ask Claude to search (grep) before it reads whole files."),
            ID,
        );
    }
    if by_failed == level {
        return verdict(
            level,
            format!(
                "{} of the last {} calls failed.",
                f.recent_failed, f.recent_calls
            ),
            Some("Don't: let it retry blind; give Claude the missing fact, or run the command yourself."),
            ID,
        );
    }
    if by_hooks == level {
        return verdict(
            level,
            format!(
                "Hooks add {} to every turn.",
                fmt::added_s(f.hook_ms_per_turn.unwrap_or(0))
            ),
            Some("Do: make slow hooks async, or narrow their matcher."),
            ID,
        );
    }
    let mut text = format!(
        "{} {} for {} {}",
        f.reads,
        if f.reads == 1 { "read" } else { "reads" },
        f.edits,
        if f.edits == 1 { "edit" } else { "edits" }
    );
    if let Some((name, n, tokens)) = f.reread.as_ref().filter(|_| by_reread == level) {
        text.push_str(&format!(
            "; {name} was read whole {n} times ({}).",
            fmt::tokens(*tokens)
        ));
    } else {
        text.push('.');
    }
    verdict(
        level,
        text,
        Some("Do: ask Claude to search (grep) before it reads whole files."),
        ID,
    )
}

// -- the page's short sentences -------------------------------------------

/// `text` and `side` for a chart at `level`; a `Do` only past Good.
fn brief(level: Level, text: String, side: String, todo: &str, metric_id: &'static str) -> Brief {
    Brief {
        level,
        text,
        side,
        todo: (level > Level::Good && !todo.is_empty()).then(|| format!("Do: {todo}.")),
        metric_id,
    }
}

/// The same words under the chart and beside it.
fn brief_same(level: Level, text: impl Into<String>, todo: &str, id: &'static str) -> Brief {
    let text = text.into();
    brief(level, text.clone(), text, todo, id)
}

/// `97%`, as the page prints a share.
pub fn percent(r: f64) -> String {
    format!("{}%", whole_percent(r))
}

/// `about 12 turns`.
pub fn about_turns(n: f64) -> String {
    format!("about {}", turns_word(n).replace(" more", ""))
}

pub fn context_brief(f: &ContextFacts) -> Brief {
    const ID: &str = "verdict_context";
    if f.turns == 0 || f.size == 0 {
        return brief_same(Level::Good, "Nothing in it yet.", "", ID);
    }
    let l = f.levels();
    match l.level {
        Level::Act => {
            let text = match f.turns_left.filter(|_| f.size < f.threshold) {
                _ if f.compact_off => "Almost full.",
                Some(_) => "Auto-compact is near.",
                None => "Auto-compact comes next.",
            };
            brief_same(l.level, text, "/compact now", ID)
        }
        Level::Watch if l.by_room >= Level::Watch => {
            brief_same(l.level, "Almost full.", "/compact soon", ID)
        }
        Level::Watch if l.by_turns >= Level::Watch => {
            brief_same(l.level, "It fills up fast.", "/compact soon", ID)
        }
        Level::Watch if l.by_size >= Level::Watch => brief(
            l.level,
            "Every call re-reads all of it.".into(),
            "Every call re-reads it.".into(),
            "start fresh soon",
            ID,
        ),
        Level::Watch => brief_same(
            l.level,
            format!(
                "MCP tools take {} a call.",
                fmt::tokens(f.mcp_tokens.unwrap_or(0))
            ),
            "trim them in /mcp",
            ID,
        ),
        // The light caps a worse measure: the figures, not "plenty".
        Level::Good if l.measured > Level::Good => brief_same(
            l.level,
            format!(
                "{} of {} used.",
                fmt::tokens(f.size),
                window_words(f.window)
            ),
            "",
            ID,
        ),
        Level::Good => brief_same(l.level, "Plenty of room.", "", ID),
    }
}

/// Cost is one chart on the page: the worse of the spend's and the turns'
/// verdicts speaks, the turns' of two as bad.
pub fn cost_brief(s: &SpendFacts, c: &CostTurnFacts) -> Brief {
    let (spend, turns) = (spend_from(s), cost_per_turn_from(c));
    if spend.level > turns.level {
        return spend_brief(s, &spend);
    }
    let id = turns.metric_id;
    if turns.level == Level::Good {
        let text = match (c.costs.len(), c.typical()) {
            // Nothing sent, or nothing it cost.
            (0, _) if c.context == 0 || s.total.is_some_and(|t| t <= 0.0) => {
                "Nothing spent yet.".to_string()
            }
            (0, _) => "No price for this model.".to_string(),
            (1, _) if c.turns > 1 => "One priced turn so far.".to_string(),
            (1, _) => "One turn so far.".to_string(),
            (_, t) => format!("A typical turn is {}.", money(t.unwrap_or(0.0))),
        };
        return brief_same(Level::Good, text, "", id);
    }
    match c.cause(&c.costs[c.costs.len().saturating_sub(2)..]) {
        Cause::Agents(a) => brief(
            turns.level,
            format!("Helper agents took {}.", money(a)),
            format!("Helpers took {}.", money(a)),
            "narrow their tasks",
            id,
        ),
        Cause::Rebuilds(r) => brief(
            turns.level,
            format!("Cache rebuilds took {}.", money(r)),
            format!("Rebuilds took {}.", money(r)),
            "keep the cache warm",
            id,
        ),
        Cause::Rebuilt(t) => brief_same(
            turns.level,
            format!("Cache rebuilt in turn {t}."),
            "keep the cache warm",
            id,
        ),
        Cause::Context => brief_same(
            turns.level,
            format!("Lately {:.0} times typical.", c.ratio().unwrap_or(0.0)),
            smaller_context(turns.level),
            id,
        ),
    }
}

/// What makes every next turn cheaper.
fn smaller_context(level: Level) -> &'static str {
    match level {
        Level::Act => "/compact now",
        _ => "/clear between tasks",
    }
}

/// The spend's own sentence past Good: the budget, the account's limit, else
/// the rate, in the order of [`spend_from`].
fn spend_brief(s: &SpendFacts, v: &Verdict) -> Brief {
    let of_budget = s
        .budget
        .filter(|(_, t)| *t > 0.0)
        .map_or(Level::Good, |(u, t)| SPEND_BUDGET.level(u / t));
    let halt = s.halt_min().map_or(Level::Good, |m| SPEND_HALT.level(m));
    if let Some((used, budget)) = s.budget.filter(|_| of_budget.max(halt) == v.level) {
        let (used, budget) = (money(used), money(budget));
        return brief(
            v.level,
            format!("{used} of the {budget} budget used."),
            format!("{used} of {budget} used."),
            match v.level {
                Level::Act => "finish up",
                _ => "small steps",
            },
            v.metric_id,
        );
    }
    if let Some((r, _)) = s
        .spend_limit
        .as_ref()
        .filter(|(r, _)| SPEND_LIMIT.level(*r) == v.level)
    {
        return brief(
            v.level,
            format!("{} of the spend limit used.", percent(*r)),
            format!("{} of the limit used.", percent(*r)),
            "only what matters",
            v.metric_id,
        );
    }
    brief_same(
        v.level,
        format!("{} a minute.", money(s.per_min.unwrap_or(0.0))),
        smaller_context(v.level),
        v.metric_id,
    )
}

/// `rebuilds` of the cache in the session, the last one in turn `last`, for
/// `usd` together.
pub fn cache_brief(
    f: &CacheFacts,
    rebuilds: usize,
    last: Option<usize>,
    usd: Option<f64>,
) -> Brief {
    let long = cache_from(f);
    let (level, id) = (long.level, long.metric_id);
    let Some(hit) = f.hit.filter(|_| f.turns > 1) else {
        return brief_same(level, "The first turn fills it.", "", id);
    };
    if level > Level::Good {
        let top = f
            .misses
            .iter()
            .filter(|m| m.habit().is_some())
            .max_by_key(|m| m.tokens);
        let todo = match top.map(|m| (m.kind, m.field)) {
            Some(("tools_changed", _)) => "connect MCP servers first".to_string(),
            Some(("prefix_rewritten", _)) => "add a message, don't edit".to_string(),
            Some(("params_changed", Some(field))) => format!("pick the {field} first"),
            Some(("expired", _)) => "reply before it expires".to_string(),
            _ => format!("reply within {}", f.ttl_words),
        };
        let text = format!("Only {} reused.", percent(hit));
        return brief(level, text, "Too low.".into(), &todo, id);
    }
    let reused = format!("{} reused.", percent(hit));
    let rebuilt = match (rebuilds, last) {
        (0, _) | (_, None) => return brief_same(level, reused, "", id),
        (1, Some(t)) => format!("Rebuilt once, in turn {t}"),
        (n, Some(t)) => format!("Rebuilt {n} times, last in turn {t}"),
    };
    let price = usd
        .filter(|u| rebuilds == 1 && *u >= 0.005)
        .map_or(String::new(), |u| format!(", for {}", money(u)));
    brief(
        level,
        format!("{reused} {rebuilt}{price}."),
        format!("{rebuilt}."),
        "",
        id,
    )
}

pub fn tools_brief(f: &ToolFacts) -> Brief {
    const ID: &str = "verdict_tool_calls";
    if f.calls == 0 {
        return brief_same(Level::Good, "No tool calls yet.", "", ID);
    }
    let l = f.levels();
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if l.level == Level::Good {
        let text = format!("{}, {} failed.", plural(f.calls, "call"), f.failed);
        return brief_same(l.level, text, "", ID);
    }
    if l.by_failed == l.level {
        let text = format!("{} of the last {} failed.", f.recent_failed, f.recent_calls);
        return brief_same(l.level, text, "tell it why", ID);
    }
    if l.by_hooks == l.level {
        let text = format!(
            "Hooks add {} a turn.",
            fmt::added_s(f.hook_ms_per_turn.unwrap_or(0))
        );
        return brief_same(l.level, text, "run them async", ID);
    }
    let text = match f.reread.as_ref().filter(|_| l.by_reread == l.level) {
        Some((name, n, _)) => format!("{} read {n} times.", fmt::clip(name, 12)),
        None => format!(
            "{} for {}.",
            plural(f.reads, "read"),
            plural(f.edits, "edit")
        ),
    };
    brief_same(l.level, text, "grep first", ID)
}

// -- shared ---------------------------------------------------------------

/// USD of the agents each turn launched, priced.
pub fn agent_costs(state: &State) -> std::collections::BTreeMap<usize, f64> {
    let mut agents: std::collections::BTreeMap<usize, f64> = Default::default();
    for a in state.agents.values() {
        let (Some(turn), Some(usd)) = (
            state.turn_of_agent(a),
            state.cost.pricing().estimate_all(a.usages(), &a.model),
        ) else {
            continue;
        };
        *agents.entry(turn).or_default() += usd;
    }
    agents
}

/// USD of each turn's located cache rebuilds, each at the cache-write
/// price of the model that wrote it. Unpriced rebuilds are left out.
pub fn rebuild_costs(state: &State) -> std::collections::BTreeMap<usize, f64> {
    let mut out: std::collections::BTreeMap<usize, f64> = Default::default();
    for m in state.requests.misses() {
        let (Some(t), Some(usd)) = (m.turn, crate::advisor::rules::miss_usd(state, m)) else {
            continue;
        };
        *out.entry(t).or_default() += usd;
    }
    out
}

/// `(turn, USD)` for every turn that made an API call: its own calls priced
/// as the ledger prices them (at its first model) plus the agents it
/// launched. Unpriced turns are left out.
pub fn turn_costs(state: &State) -> Vec<(usize, f64)> {
    let agents = agent_costs(state);
    state
        .agg
        .turns
        .iter()
        .filter(|t| t.api_calls > 0)
        .filter_map(|t| {
            let calls = state.agg.usages_of(t.number);
            let own = state
                .cost
                .pricing()
                .estimate_all(calls, t.models.first()?)?;
            Some((
                t.number,
                own + agents.get(&t.number).copied().unwrap_or(0.0),
            ))
        })
        .collect()
}

/// The turns among `costs` that cost at least [`COST_TURN_RATIO`]'s watch
/// times the median and [`COST_TURN_FLOOR`]'s watch, unexplained for now
/// ([`JumpKind::Turn`]); [`spend_jumps`] names them.
fn jumps(costs: &[(usize, f64)]) -> Vec<Jump> {
    if (costs.len() as f64) < gate(&SPEND_JUMP_FROM) {
        return Vec::new();
    }
    let Some(typ) = median(costs.iter().map(|(_, c)| *c).collect()) else {
        return Vec::new();
    };
    let ratio = gate(&COST_TURN_RATIO);
    let floor = gate(&COST_TURN_FLOOR);
    // The first priced turn writes the cache: dear by nature, never a jump.
    costs[1..]
        .iter()
        .filter(|(_, c)| *c >= typ * ratio && *c >= floor)
        .map(|(turn, usd)| Jump {
            turn: *turn,
            usd: *usd,
            kind: JumpKind::Turn,
        })
        .collect()
}

/// The jumps of the session, each named by what cost the most in its
/// turn: the agents it launched (priced) or its located cache rebuilds (at
/// the cache-write price), else a costly turn.
pub fn spend_jumps(state: &State) -> Vec<Jump> {
    let mut v = jumps(&turn_costs(state));
    let agents = agent_costs(state);
    let rebuilds = rebuild_costs(state);
    for j in &mut v {
        let a = agents.get(&j.turn).copied().unwrap_or(0.0);
        let r = rebuilds.get(&j.turn).copied();
        j.kind = if a > 0.0 && a >= r.unwrap_or(0.0) {
            JumpKind::Agent
        } else if r.is_some() {
            JumpKind::Rebuild
        } else {
            JumpKind::Turn
        };
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_are_ordered_and_sourced() {
        let mut ids = std::collections::HashSet::new();
        for t in THRESHOLDS {
            assert!(ids.insert(t.id), "duplicate {}", t.id);
            assert!(!t.source.is_empty() && !t.measure.is_empty(), "{}", t.id);
            assert!(t.watch.is_some() || t.act.is_some(), "{}", t.id);
            if let (Some(w), Some(a)) = (t.watch, t.act) {
                match t.dir {
                    Dir::Above => assert!(w <= a, "{}", t.id),
                    Dir::Below => assert!(w >= a, "{}", t.id),
                }
            }
            assert!(
                ["context", "spend", "cost_per_turn", "cache", "tool_calls"].contains(&t.chart),
                "{}",
                t.id
            );
        }
    }

    /// The registry's verdict entries name every threshold of their chart.
    #[test]
    fn the_registry_names_every_threshold() {
        for t in THRESHOLDS {
            let m = crate::metrics::registry::get(&format!("verdict_{}", t.chart))
                .unwrap_or_else(|| panic!("verdict_{} not registered", t.chart));
            assert!(m.formula.contains(t.id), "{} lacks {}", m.id, t.id);
        }
    }

    // -- context: one test per level

    fn ctx() -> ContextFacts {
        ContextFacts {
            turns: 14,
            size: 412_000,
            window: 1_000_000,
            threshold: 967_000,
            turns_left: Some(29.2),
            light: Level::Act,
            mcp_tokens: Some(10_000),
            messages_share: Some(0.9),
            threshold_mark: "",
            compacts_early: false,
            compact_off: false,
        }
    }

    #[test]
    fn context_good() {
        let mut f = ctx();
        f.size = 212_000;
        let v = context_from(&f);
        assert_eq!(v.level, Level::Good);
        assert_eq!(
            v.text,
            "Plenty of room: about 30 more turns before Claude Code compacts on its own. MCP tools take 10k (1 %), which is fine. Nearly all of it is your conversation."
        );
        assert_eq!(
            v.todo.as_deref(),
            Some("Do: /compact when you finish this task, not mid-way.")
        );
    }

    #[test]
    fn room_is_counted_to_an_early_threshold() {
        let mut f = ctx();
        f.size = 148_000;
        f.threshold = 367_000;
        f.turns_left = None;
        f.light = Level::Good;
        f.mcp_tokens = None;
        f.messages_share = None;
        f.threshold_mark = "≈";
        f.compacts_early = true;
        assert_eq!(
            context_from(&f).text,
            "Plenty of room: ≈219k before Claude Code compacts on its own."
        );
        f.compacts_early = false;
        f.threshold_mark = "";
        f.threshold = 967_000;
        assert_eq!(context_from(&f).text, "Plenty of room: 852k free.");
    }

    /// Far from autocompact, Good offers no Do; the coach's light caps the
    /// level (fixture B after its compaction: a quiet light, so no Act).
    #[test]
    fn context_good_far_from_autocompact_and_capped_by_the_light() {
        let mut f = ctx();
        f.size = 120_000;
        f.turns_left = Some(300.0);
        let v = context_from(&f);
        assert_eq!(v.level, Level::Good);
        assert_eq!(v.todo, None);
        let mut f = ctx();
        f.size = 142_000;
        f.turns_left = Some(3.0);
        f.light = Level::Good;
        let v = context_from(&f);
        assert_eq!(v.level, Level::Good);
        assert!(!v.text.contains("Plenty of room"), "{}", v.text);
        assert!(v.text.contains("about 3 more turns"), "{}", v.text);
        f.light = Level::Watch;
        let v = context_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert!(v.text.starts_with("About 3 more turns"), "{}", v.text);
    }

    #[test]
    fn a_reread_counts_the_tokens_of_the_reads_since_the_last_edit() {
        use crate::advisor::rules::fixtures::{prompt, tool};
        let mut s = State::new(crate::metrics::Pricing::bundled());
        s.apply(&prompt("2026-01-01T10:00:00.000Z"));
        let mut n = 0;
        let mut call = |s: &mut State, name: &str| {
            n += 1;
            for l in tool(
                &format!("t{n}"),
                "2026-01-01T10:00:05.000Z",
                name,
                "/w/a.rs",
                4000,
            ) {
                s.apply(&l);
            }
        };
        for _ in 0..10 {
            call(&mut s, "Read");
        }
        call(&mut s, "Edit");
        for _ in 0..3 {
            call(&mut s, "Read");
        }
        let one = s.tools.calls[0].result_tokens_est;
        assert!(one > 0);
        let (name, reads, tokens) = ToolFacts::of(&s).reread.unwrap();
        assert_eq!((name.as_str(), reads), ("a.rs", 3));
        assert_eq!(tokens, 3 * one, "the 3 reads since the edit, not all 13");
    }

    #[test]
    fn context_watch() {
        // 412k is past the 300k re-read mark.
        let v = context_from(&ctx());
        assert_eq!(v.level, Level::Watch);
        assert_eq!(v.text, "412k in the window: every call re-reads all of it.");
        // Few turns left wins the sentence.
        let mut f = ctx();
        f.turns_left = Some(9.0);
        let v = context_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert!(v.text.starts_with("About 9 more turns"), "{}", v.text);
        // A heavy MCP share alone.
        let mut f = ctx();
        f.size = 100_000;
        f.mcp_tokens = Some(40_000);
        let v = context_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert!(v.text.starts_with("MCP tools take 40k"), "{}", v.text);
        assert!(v.todo.unwrap().contains("/mcp"));
    }

    #[test]
    fn context_act() {
        let mut f = ctx();
        f.turns_left = Some(3.0);
        let v = context_from(&f);
        assert_eq!(v.level, Level::Act);
        assert_eq!(
            v.text,
            "412k of 1M: Claude Code compacts on its own in about 3 turns."
        );
        // Inside Claude Code's own warn band, with no velocity.
        let mut f = ctx();
        f.size = 950_000;
        f.turns_left = None;
        let v = context_from(&f);
        assert_eq!(v.level, Level::Act);
        assert!(v.text.contains("inside the last 20k"), "{}", v.text);
    }

    // -- spend

    fn spend_f() -> SpendFacts {
        SpendFacts {
            total: Some(14.82),
            per_min: Some(0.12),
            jumps: vec![],
            budget: None,
            spend_limit: None,
        }
    }

    #[test]
    fn spend_good() {
        let v = spend_from(&spend_f());
        assert_eq!(v.level, Level::Good);
        assert_eq!(v.text, "$0.12 a minute.");
    }

    #[test]
    fn spend_watch() {
        let mut f = spend_f();
        f.per_min = Some(0.36);
        f.jumps = vec![
            Jump {
                turn: 3,
                usd: 1.85,
                kind: JumpKind::Agent,
            },
            Jump {
                turn: 11,
                usd: 2.31,
                kind: JumpKind::Rebuild,
            },
        ];
        let v = spend_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert_eq!(
            v.text,
            "$0.36 a minute. Two jumps: a helper agent in turn 3 ($1.85) and a cache rebuild in turn 11 ($2.31)."
        );
        // A budget three quarters used.
        let mut f = spend_f();
        f.budget = Some((8.0, 10.0));
        let v = spend_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert!(
            v.text.starts_with("$8.00 of the $10.00 budget used."),
            "{}",
            v.text
        );
        // The account's spend limit 80 % used (PRD 2).
        let mut f = spend_f();
        f.spend_limit = Some((0.824, "spend $412 / $500 · monthly".into()));
        let v = spend_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert_eq!(
            v.text,
            "spend $412 / $500 · monthly: 82 % of the spend limit used."
        );
        // The Do names the latest jump's cause.
        let mut f = spend_f();
        f.per_min = Some(0.5);
        f.jumps = vec![Jump {
            turn: 4,
            usd: 3.0,
            kind: JumpKind::Agent,
        }];
        assert!(spend_from(&f).todo.unwrap().contains("helper agents"));
    }

    #[test]
    fn spend_act() {
        let mut f = spend_f();
        f.per_min = Some(1.5);
        assert_eq!(spend_from(&f).level, Level::Act);
        // The budget halts within 15 minutes.
        let mut f = spend_f();
        f.per_min = Some(0.25);
        f.budget = Some((5.0, 8.0));
        let v = spend_from(&f);
        assert_eq!(v.level, Level::Act);
        assert!(v.text.contains("halts in about 12 minutes"), "{}", v.text);
    }

    // -- cost per turn

    fn costs(v: &[f64]) -> CostTurnFacts {
        CostTurnFacts {
            costs: v.iter().enumerate().map(|(i, c)| (i + 1, *c)).collect(),
            context: 412_000,
            over_200k: false,
            agents: Default::default(),
            rebuilds: Default::default(),
            rebuilt: Default::default(),
            turns: v.len(),
        }
    }

    #[test]
    fn cost_per_turn_good() {
        let v = cost_per_turn_from(&costs(&[0.5, 0.6, 0.55, 0.6, 0.65]));
        assert_eq!(v.level, Level::Good);
        assert_eq!(v.text, "Turns cost about $0.60 each.");
    }

    #[test]
    fn cost_per_turn_watch() {
        let v = cost_per_turn_from(&costs(&[0.5, 0.6, 0.55, 0.6, 1.74, 2.21]));
        assert_eq!(v.level, Level::Watch);
        assert_eq!(
            v.text,
            "The last two turns cost $1.74 and $2.21: every turn now re-sends 412k."
        );
        assert_eq!(v.todo.as_deref(), Some("Do: /compact at the next break."));
        // Twice a cheap turn is not dear: the floor holds it at Good.
        let v = cost_per_turn_from(&costs(&[0.05, 0.05, 0.05, 0.2, 0.2]));
        assert_eq!(v.level, Level::Good);
    }

    #[test]
    fn cost_per_turn_act() {
        let mut f = costs(&[0.5, 0.6, 0.55, 0.6, 3.1, 3.4]);
        f.over_200k = true;
        let v = cost_per_turn_from(&f);
        assert_eq!(v.level, Level::Act);
        assert!(
            v.text
                .contains("6× the turns before: every turn now re-sends 412k"),
            "{}",
            v.text
        );
        assert!(
            v.text.ends_with("Requests are past 200k tokens."),
            "{}",
            v.text
        );
        // Agents that make up most of the last two turns are named instead.
        let mut f = costs(&[0.5, 0.6, 0.55, 0.6, 3.1, 3.4]);
        f.agents.insert(6, 2.5);
        f.agents.insert(5, 1.0);
        let v = cost_per_turn_from(&f);
        assert!(
            v.text.ends_with("helper agents account for $3.50."),
            "{}",
            v.text
        );
        assert!(v.todo.unwrap().contains("helper agents"));
    }

    // -- cache

    fn cache_f(hit: f64, misses: Vec<Miss>) -> CacheFacts {
        CacheFacts {
            turns: 14,
            hit: Some(hit),
            misses,
            avoidable_usd: Some(2.3),
            ttl_words: "1 hour",
            shown_from: None,
        }
    }

    fn miss(turn: usize, kind: &'static str, field: Option<&'static str>, tokens: u64) -> Miss {
        Miss {
            turn,
            kind,
            field,
            mcp: kind == "tools_changed",
            tokens,
        }
    }

    #[test]
    fn cache_good() {
        let v = cache_f(
            0.94,
            vec![
                miss(4, "prefix_rewritten", None, 64_000),
                miss(9, "params_changed", Some("effort"), 188_000),
                miss(11, "tools_changed", None, 112_000),
            ],
        );
        let v = cache_from(&v);
        assert_eq!(v.level, Level::Good);
        assert_eq!(
            v.text,
            "Reused 94 %. But all 3 rebuilds (364k tokens, about $2.30) were avoidable. How, below."
        );
        assert_eq!(
            v.todo.as_deref(),
            Some("Do: pick the effort level at the start, or change it right after /clear.")
        );
        // No misses: keep it warm.
        let v = cache_from(&cache_f(0.97, vec![]));
        assert_eq!(v.text, "Reused 97 %.");
        assert_eq!(
            v.todo.as_deref(),
            Some("Do: reply within 1 hour so the cache stays warm.")
        );
    }

    /// A built-in tool Claude Code loaded on demand is not avoidable; a
    /// cut chart says how many of the avoidable rebuilds it shows.
    #[test]
    fn deferred_tools_are_not_avoidable_and_a_cut_chart_says_so() {
        let mut deferred = miss(1, "tools_changed", None, 70_000);
        deferred.mcp = false;
        let v = cache_from(&cache_f(0.95, vec![deferred]));
        assert_eq!(
            v.text,
            "Reused 95 %. One rebuild, with no habit that avoids it."
        );
        let mut f = cache_f(
            0.95,
            vec![
                miss(4, "expired", None, 100_000),
                miss(60, "prefix_rewritten", None, 50_000),
            ],
        );
        f.shown_from = Some(30);
        let v = cache_from(&f);
        assert!(
            v.text
                .ends_with("were avoidable. How for the 1 in the turns shown, below."),
            "{}",
            v.text
        );
        f.shown_from = Some(70);
        assert!(cache_from(&f).text.ends_with("were avoidable."));
    }

    #[test]
    fn cache_watch() {
        let v = cache_from(&cache_f(0.7, vec![miss(6, "thinking_drop", None, 50_000)]));
        assert_eq!(v.level, Level::Watch);
        assert_eq!(
            v.text,
            "Only 70 % reused. One rebuild, with no habit that avoids it."
        );
    }

    #[test]
    fn cache_act() {
        let v = cache_from(&cache_f(0.4, vec![miss(6, "expired", None, 150_000)]));
        assert_eq!(v.level, Level::Act);
        assert!(
            v.text.starts_with("Only 40 % reused. The one rebuild"),
            "{}",
            v.text
        );
        assert_eq!(
            v.todo.as_deref(),
            Some("Do: reply before the cache expires, or /clear before a long break.")
        );
    }

    #[test]
    fn every_avoidable_cause_has_a_habit() {
        for (kind, field, mcp) in [
            ("tools_changed", None, true),
            ("prefix_rewritten", None, false),
            ("params_changed", Some("effort"), false),
            ("params_changed", Some("model"), false),
            ("expired", None, false),
        ] {
            assert!(habit(kind, field, mcp).is_some(), "{kind} {field:?}");
        }
        for kind in [
            "system_changed",
            "thinking_drop",
            "unlocated",
            "tools_changed",
        ] {
            assert!(habit(kind, None, false).is_none(), "{kind}");
        }
        assert!(habit("params_changed", Some("betas"), false).is_none());
        // From the located cause: MCP names count, built-in names do not.
        let tools = |n: &str| crate::requests::LocatedCause::ToolsChanged {
            added: vec![n.to_string()],
            removed: vec![],
            resized: vec![],
        };
        assert!(habit_of(&tools("mcp__linear__search")).is_some());
        assert!(habit_of(&tools("EnterWorktree")).is_none());
    }

    // -- tool calls

    fn tools_f() -> ToolFacts {
        ToolFacts {
            calls: 40,
            failed: 1,
            reads: 10,
            edits: 6,
            reread: Some(("state.rs".into(), 1, 9_000)),
            recent_calls: 12,
            recent_failed: 1,
            hook_ms_per_turn: None,
        }
    }

    #[test]
    fn tool_calls_good() {
        let v = tool_calls_from(&tools_f());
        assert_eq!(v.level, Level::Good);
        assert_eq!(v.text, "40 calls, 1 failed.");
    }

    #[test]
    fn tool_calls_watch() {
        let mut f = tools_f();
        f.reads = 46;
        f.edits = 18;
        f.reread = Some(("state.rs".into(), 3, 41_000));
        let v = tool_calls_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert_eq!(
            v.text,
            "46 reads for 18 edits; state.rs was read whole 3 times (41k)."
        );
        // Hook overhead over 500 ms a turn (PRD 7).
        let mut f = tools_f();
        f.hook_ms_per_turn = Some(800);
        let v = tool_calls_from(&f);
        assert_eq!(v.level, Level::Watch);
        assert_eq!(v.text, "Hooks add 0.8 s to every turn.");
    }

    #[test]
    fn tool_calls_act() {
        let mut f = tools_f();
        f.recent_failed = 5;
        let v = tool_calls_from(&f);
        assert_eq!(v.level, Level::Act);
        assert_eq!(v.text, "5 of the last 12 calls failed.");
        assert!(v.todo.unwrap().starts_with("Don't:"));
    }

    /// Review focus 1: nothing alarming before anything happened.
    #[test]
    fn empty_facts_are_good_and_quiet() {
        for v in [
            context_from(&ContextFacts::default()),
            spend_from(&SpendFacts {
                total: Some(0.0),
                ..Default::default()
            }),
            spend_from(&SpendFacts::default()),
            cost_per_turn_from(&CostTurnFacts::default()),
            cache_from(&CacheFacts::default()),
            tool_calls_from(&ToolFacts::default()),
        ] {
            assert_eq!(v.level, Level::Good, "{v:?}");
            assert!(v.todo.is_none(), "{v:?}");
            assert!(!v.text.contains("NaN") && !v.text.contains("inf"), "{v:?}");
        }
    }

    // -- the page's short sentences (#79) ----------------------------------

    use crate::copy_docs::{examples, Facts};

    /// Every shape `docs/verdicts.md` lists, and the largest numbers a real
    /// session brings; every spend with every cost per turn.
    fn briefs() -> Vec<(String, Level, Brief)> {
        let mut rows: Vec<(String, Facts)> = examples()
            .into_iter()
            .map(|r| (r.scenario.to_string(), r.facts))
            .collect();
        let big = |s: &str, f| (s.to_string(), f);
        for (used, budget) in [(125.0, 150.0), (149.99, 150.0)] {
            rows.push(big(
                "a large budget",
                Facts::Spend(SpendFacts {
                    total: Some(used),
                    budget: Some((used, budget)),
                    ..Default::default()
                }),
            ));
        }
        rows.push(big(
            "the limit reached",
            Facts::Spend(SpendFacts {
                total: Some(500.0),
                spend_limit: Some((1.0, "spend $500 / $500".into())),
                ..Default::default()
            }),
        ));
        rows.push(big(
            "very dear turns",
            Facts::CostTurn(CostTurnFacts {
                costs: vec![(1, 0.5), (2, 0.5), (3, 0.5), (4, 62.0), (5, 63.0)],
                ..Default::default()
            }),
        ));
        for (hit, turn) in [(1.0, 234), (0.95, 1234)] {
            let miss = Miss {
                turn,
                kind: "expired",
                field: None,
                mcp: false,
                tokens: 180_000,
            };
            rows.push(big(
                "a dear rebuild",
                Facts::Cache(CacheFacts {
                    turns: 300,
                    hit: Some(hit),
                    misses: vec![miss.clone()],
                    avoidable_usd: Some(12.25),
                    ttl_words: "1 hour",
                    shown_from: None,
                }),
            ));
            rows.push(big(
                "many rebuilds",
                Facts::Cache(CacheFacts {
                    turns: 300,
                    hit: Some(hit),
                    misses: vec![miss; 12],
                    avoidable_usd: Some(125.0),
                    ttl_words: "1 hour",
                    shown_from: None,
                }),
            ));
        }
        for (kind, field, mcp) in [
            ("tools_changed", None, true),
            ("prefix_rewritten", None, false),
            ("params_changed", Some("model"), false),
            ("params_changed", Some("effort"), false),
            ("expired", None, false),
            ("system_changed", None, false),
        ] {
            rows.push(big(
                kind,
                Facts::Cache(CacheFacts {
                    turns: 12,
                    hit: Some(0.4),
                    misses: vec![Miss {
                        turn: 6,
                        kind,
                        field,
                        mcp,
                        tokens: 9,
                    }],
                    avoidable_usd: None,
                    ttl_words: "5 minutes",
                    shown_from: None,
                }),
            ));
        }
        let calls = ToolFacts {
            calls: 12_345,
            failed: 1_234,
            ..Default::default()
        };
        for f in [
            calls.clone(),
            ToolFacts {
                recent_calls: 140,
                recent_failed: 45,
                ..calls.clone()
            },
            ToolFacts {
                hook_ms_per_turn: Some(12_500),
                ..calls.clone()
            },
            ToolFacts {
                reread: Some(("a_very_long_file_name.test.ts".into(), 14, 0)),
                ..calls.clone()
            },
            ToolFacts {
                reads: 1_240,
                edits: 104,
                ..calls
            },
        ] {
            rows.push(big("many calls", Facts::Tools(f)));
        }
        let mut out: Vec<(String, Level, Brief)> = rows
            .iter()
            .map(|(s, f)| (s.clone(), f.verdict().level, f.brief()))
            .collect();
        for (a, s) in &rows {
            for (b, c) in &rows {
                if let (Facts::Spend(s), Facts::CostTurn(c)) = (s, c) {
                    let level = spend_from(s).level.max(cost_per_turn_from(c).level);
                    out.push((format!("{a} / {b}"), level, cost_brief(s, c)));
                }
            }
        }
        out
    }

    fn cells(s: &str) -> usize {
        s.chars().count()
    }

    /// Auto-compact switched off: neither form may announce it.
    #[test]
    fn nothing_compacts_on_its_own_while_auto_compact_is_off() {
        let base = || ContextFacts {
            compact_off: true,
            light: Level::Act,
            ..ctx()
        };
        let near = |size: u64, turns_left| ContextFacts {
            size,
            turns_left,
            ..base()
        };
        let threshold = ctx().threshold;
        for f in [
            near(threshold + 1, None),
            near(threshold - 5_000, None),
            near(threshold - 5_000, Some(2.0)),
            near(threshold / 2, Some(8.0)),
            near(threshold / 4, Some(60.0)),
            ContextFacts {
                compacts_early: false,
                ..near(1_000, None)
            },
        ] {
            let (long, short) = (context_from(&f), context_brief(&f));
            for text in [&long.text, &short.text, &short.side] {
                let said = text.to_lowercase();
                assert!(
                    !said.contains("auto-compact") && !said.contains("compacts on its own"),
                    "{text}"
                );
            }
        }
    }

    /// The figure beside the chart says how many turns are left; the sentence
    /// says something else.
    #[test]
    fn the_context_sentence_leaves_the_turns_to_the_figure() {
        for n in [1.0, 3.0, 8.0, 12.0] {
            let b = context_brief(&ContextFacts {
                turns_left: Some(n),
                light: Level::Act,
                ..ctx()
            });
            assert!(b.level > Level::Good, "{n}");
            assert!(!b.text.contains("turn"), "{n}: {}", b.text);
        }
    }

    #[test]
    fn a_spend_limit_that_is_used_up_is_act_everywhere() {
        let f = |used: f64| SpendFacts {
            total: Some(500.0),
            spend_limit: Some((used, "spend $500 / $500".into())),
            ..Default::default()
        };
        for (used, level) in [(0.79, Level::Good), (0.8, Level::Watch), (1.0, Level::Act)] {
            assert_eq!(spend_from(&f(used)).level, level, "{used}");
            let b = cost_brief(&f(used), &CostTurnFacts::default());
            assert_eq!(b.level, level, "{used}");
        }
    }

    #[test]
    fn one_priced_turn_of_several_is_not_one_turn() {
        let f = |turns| CostTurnFacts {
            costs: vec![(turns, 0.5)],
            turns,
            ..Default::default()
        };
        let said = |n| cost_brief(&SpendFacts::default(), &f(n)).text;
        assert_eq!(said(1), "One turn so far.");
        assert_eq!(said(5), "One priced turn so far.");
    }

    /// 99.7 % is not all of it, on the page and behind `3` alike.
    #[test]
    fn a_share_is_rounded_one_way() {
        for (r, n) in [(0.0, "0"), (0.975, "98"), (0.997, "99"), (1.0, "100")] {
            assert_eq!(percent(r), format!("{n}%"));
            assert_eq!(pct(r), format!("{n} %"));
        }
    }

    #[test]
    fn a_good_brief_has_no_do() {
        for (what, _, b) in briefs() {
            match b.level {
                Level::Good => assert_eq!(b.todo, None, "{what}"),
                _ => assert!(
                    b.todo.as_deref().is_some_and(|t| t.starts_with("Do: ")),
                    "{what}: {b:?}"
                ),
            }
        }
    }

    #[test]
    fn briefs_keep_the_verdicts_level() {
        for (what, level, b) in briefs() {
            assert_eq!(b.level, level, "{what}: {b:?}");
        }
    }

    /// The rows of [`BRIEF_CELLS`] and [`SIDE_CELLS`] hold every sentence, so
    /// the page's height never depends on the numbers: one row under a
    /// chart; beside it three for context and cost, two each for the cache
    /// and the tools.
    #[test]
    fn briefs_fit_their_rows() {
        for (what, _, b) in briefs() {
            let todo = b.todo.as_deref().unwrap_or("");
            let row = cells(&b.text) + if todo.is_empty() { 0 } else { 1 + cells(todo) };
            assert!(row <= BRIEF_CELLS, "{what}: {row} cells: {b:?}");
            let rows = b.side_rows(SIDE_CELLS);
            let most = match b.metric_id {
                "verdict_cache" | "verdict_tool_calls" => 2,
                _ => 3,
            };
            assert!(rows.len() <= most, "{what}: {rows:?}");
            for (r, _) in &rows {
                assert!(cells(r) <= SIDE_CELLS, "{what}: {rows:?}");
            }
        }
    }

    #[test]
    fn beside_a_chart_the_do_has_a_row_of_its_own_where_that_costs_none() {
        let b = |side: &str, todo: &str| Brief {
            level: Level::Watch,
            text: String::new(),
            side: side.into(),
            todo: Some(todo.into()),
            metric_id: "",
        };
        let rows = |b: Brief| -> Vec<(String, usize)> { b.side_rows(24) };
        assert_eq!(
            rows(b("Almost full.", "Do: /compact soon.")),
            [
                ("Almost full.".into(), 12),
                ("Do: /compact soon.".into(), 0)
            ]
        );
        // Two rows for the Do alone: it goes on after the sentence instead.
        assert_eq!(
            rows(b("Too low.", "Do: connect MCP servers first.")),
            [
                ("Too low. Do: connect MCP".into(), 9),
                ("servers first.".into(), 0)
            ]
        );
    }
}
