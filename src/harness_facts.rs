//! Facts about Claude Code that cctop must agree with, each tagged with the
//! version it was read from. Two kinds: the binary's constants (autocompact
//! arithmetic, `/usage` weights, `/context` thresholds) and the version at
//! which a transcript field first appeared, so a parser can fall back on
//! older transcripts instead of misreading them.
//!
//! `scripts/check-plugin-types.sh` warns when the installed `claude` is newer
//! than [`READ_FROM`] and fails past `FACTS_MAX_LAG` releases, or keeps
//! warning when that build has no JavaScript to re-read: the numbers
//! below are then unverified, not wrong. `scripts/check-harness-facts.py`
//! re-reads the binary's constants from the installed bundle (each by a
//! stable anchor, never a minified name) and the team facts from the newest
//! team directory, and prints what differs; the bump is then mechanical.

use std::cmp::Ordering;

/// The Claude Code version these facts were recovered from.
pub const READ_FROM: &str = "2.1.337";

/// A `major.minor.patch` Claude Code version, comparable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Parse `2.1.269` (or `2.1.269 (Claude Code)`); `None` for anything else.
    pub fn parse(s: &str) -> Option<Version> {
        let head = s.trim().split(|c: char| c.is_whitespace()).next()?;
        let mut it = head.split('.').map(|x| x.parse::<u32>().ok());
        Some(Version(it.next()??, it.next()??, it.next()??))
    }

    /// `true` when `s` parses and is at least `self`. An unparsable or absent
    /// version is treated as *older* than everything: a parser that gates on
    /// a field must fall back, not assume.
    pub fn at_most(self, s: Option<&str>) -> bool {
        matches!(s.and_then(Version::parse), Some(v) if v.cmp(&self) != Ordering::Less)
    }
}

/// Transcript fields by the version that first wrote them (the research
/// trail's T38 map, 2.1.220 → 2.1.269, re-checked on this machine's corpus).
/// Before the listed version the field is absent and the older heuristic
/// applies.
pub mod first_seen {
    use super::Version;
    /// `promptId`, `promptSource`, `origin`, `effort`, `toolUseResult`.
    pub const PROMPT_ID: Version = Version(2, 1, 220);
    /// `system/turn_duration`, `away_summary`, `local_command`, `task_reminder`.
    pub const TURN_DURATION: Version = Version(2, 1, 226);
    /// `toolDenialKind`, `attributionMcpServer`, `pendingBackgroundAgentCount`.
    pub const DENIAL_KIND: Version = Version(2, 1, 227);
    /// `interruptedMessageId`, `total_tokens_reminder`, `userFeedback`.
    pub const INTERRUPTED_MESSAGE_ID: Version = Version(2, 1, 231);
    /// `isApiErrorMessage`, `error`, `plan_mode`, `system/informational`.
    pub const API_ERROR_MESSAGE: Version = Version(2, 1, 232);
    /// `hook_success` attachments.
    pub const HOOK_SUCCESS: Version = Version(2, 1, 260);
    /// `system/compact_boundary`, `isCompactSummary`, `apiErrorStatus`, `goal_status`.
    pub const COMPACT_BOUNDARY: Version = Version(2, 1, 263);
    /// Line-level `rendered[]` on attachments, `prompt_snapshot`, `instructions`.
    pub const RENDERED: Version = Version(2, 1, 266);
    /// `perTurnEffort`, `quotaLimits`, `batching_reminder_sent`, `silent_turn_reminder`.
    pub const PER_TURN_EFFORT: Version = Version(2, 1, 269);
    /// `continued-in` (what `/clear` leaves in the old transcript), `sessionKind`.
    pub const CONTINUED_IN: Version = Version(2, 1, 270);
    /// `api-request`, `api-request-shape` and `api-request-blob` lines. The
    /// oldest transcript on this machine that carries them is 2.1.302; the
    /// version that introduced them is not known, so this is an upper bound.
    pub const API_REQUEST: Version = Version(2, 1, 302);
    /// `usage.output_tokens_details.thinking_tokens` on every assistant
    /// line. The oldest transcript on this machine that carries it is
    /// 2.1.247 (fixture A, 30 922 thinking tokens over the session); the
    /// version that introduced it is not known, so this is an upper bound.
    pub const THINKING_TOKENS: Version = Version(2, 1, 247);
    /// `agentName` / `teamName` on every `user`, `assistant`, `system` and
    /// `attachment` line of a teammate's transcript. The oldest teammate
    /// transcript on this machine (2.1.232) has them from line 4; the
    /// version that introduced them is not known, so this is an upper
    /// bound (team PRD §10.3).
    pub const TEAM_NAME: Version = Version(2, 1, 232);
    /// `thinking_drop` attachments. The oldest of the 15 on this machine
    /// is 2.1.308; the version that introduced them is not known, so this
    /// is an upper bound (session-signals PRD §1).
    pub const THINKING_DROP: Version = Version(2, 1, 308);
    /// `budget_usd` attachments (a print / SDK run with `--max-budget-usd`);
    /// all 317 on this machine are 2.1.332, an upper bound as above.
    pub const BUDGET_USD: Version = Version(2, 1, 332);
    // `derived-from` lines carry no version: seen by 2.1.332, on the second
    // line of a session started by `/clear` or a subprocess.
}

/// The summary Claude Code writes as a `user` line after a compaction:
/// flagged `isCompactSummary` since 2.1.263 (`first_seen::COMPACT_BOUNDARY`),
/// before that recognisable only by its text. Only the first sentence is
/// matched, so a reworded continuation keeps matching: the 2.1.275 – 2.1.278
/// bundles on this machine carry it, and every `isCompactSummary` line of
/// this machine's corpus (2.1.263 – 2.1.278) opens with it. A session moved
/// between machines opens with a different sentence: a handover rebuilt the
/// context, nothing was compacted, and a drop across it is not a compaction.
pub mod compaction {
    pub const SUMMARY_PREAMBLE: &str =
        "This session is being continued from a previous conversation that ran out of context.";
    pub const HANDOVER_PREAMBLE: &str = "This session is being continued from another machine.";
}

/// How Claude Code records an agent team (read on this machine's 19 team
/// directories and 23 teammate transcripts, 2.1.232 – 2.1.272; the keys are
/// in `docs/teams.md`).
pub mod teams {
    /// `~/.claude/teams/<team>/` goes when the team ends; the teammates'
    /// transcripts stay. Membership after the fact comes from the
    /// transcripts' `teamName`, never from the directory.
    pub const DIR_REMOVED_AT_END: bool = true;
    /// A `config.json` member (`agentId`, `agentType`, `backendType`, `cwd`,
    /// `joinedAt`, `name`, `tmuxPaneId`, and on spawned teammates `color`,
    /// `isActive`, `model`, `planModeRequired`, `prompt`) carries no session
    /// id: the transcript is found by `teamName == <team dir>` and
    /// `agentName == member.name`.
    pub const MEMBER_HAS_SESSION_ID: bool = false;
    /// Claude Code's own liveness flag on a `tmux` member (absent on the
    /// lead, whose `backendType` is `in-process`).
    pub const LIVENESS_KEY: &str = "isActive";
    /// The team directory's name: `session-` and the first eight characters
    /// of the lead's session id; `teamName` on a teammate's lines equals it.
    pub const NAME_PREFIX: &str = "session-";
    pub const LEAD_ID_CHARS: usize = 8;
    /// The first line carrying the team keys is line 4 of every teammate
    /// transcript seen (after `agent-setting`, `mode`, `permission-mode`);
    /// a head scan reads at most this many lines.
    pub const HEAD_SCAN_LINES: usize = 10;
    /// A teammate writes `cost-state` like the lead: at its end or a bridge
    /// (20 of 23 transcripts, all ended), never while it runs.
    pub const COST_STATE_AT_END: bool = true;
}

/// What Claude Code's `cost-state` line holds (read on the 2.1.247 – 2.1.272
/// transcripts of one machine: 79 sessions with a cost-state, 8 with subagent
/// usage; `scripts/ledger-vs-agents.py` prints the table).
pub mod cost_state {
    /// `modelUsage` was ≥ main + subagents on every session and matched
    /// main + agents where the agents dominate (a 336-agent run: cache
    /// reads 0.2 % apart, cache writes 0.7 %). Adding priced agents on top
    /// of the ledger double counts; only calls after its moment are added.
    pub const INCLUDES_SUBAGENTS: bool = true;
    /// The ledger also holds calls no transcript shows (haiku side calls:
    /// 1.5 M input tokens on one session; `inputTokens` is 20–100× the
    /// transcript's), so `ledger − priced(main)` is not the agents' share
    /// and neither part is ever derived by subtraction.
    pub const INCLUDES_UNTRANSCRIBED_CALLS: bool = true;
    /// 115 cost-states in 79 sessions: 68 the file's last line (after
    /// `last-prompt`), 26 after `bridge-session`, 1–5 per session, none
    /// with a timestamp. The nearest timestamped line is a `system` line
    /// 1–5 lines above; a live session has no ledger until it ends.
    pub const WRITTEN_AT: &str = "session end (after last-prompt) or bridge-session; no timestamp";
    /// `totalCostUSD` is the *writing process's* running total, not the
    /// transcript's: `startTime` names the process, and two processes can
    /// append to one file (a `--resume` beside the live session, a bridge),
    /// each writing its own ledger. 130 cost-states in 91 sessions on
    /// 2026-09-16: every one carries `startTime`; 2 sessions hold two
    /// processes' ledgers, the later line the smaller total (a $29 session
    /// ending on a $7 ledger; a $0 ledger from a process that did nothing is
    /// the same shape). The session's figure is the sum of the latest ledger
    /// per `startTime`, never the last line alone.
    pub const PER_PROCESS: bool = true;
}

/// The `<task-notification>` a finished agent, background shell command or
/// workflow run sends back (the same corpus, Claude Code 2.1.231 – 2.1.272,
/// re-read on 2026-09-16 over 505 transcripts).
pub mod task_notification {
    /// `<status>` values seen.
    pub const STATUSES: [&str; 3] = ["completed", "failed", "killed"];
    /// `<usage>` (`subagent_tokens`, `tool_uses`, `duration_ms`) is optional
    /// on agent notifications of every version seen (2.1.231 – 2.1.270; 18
    /// with, 31 without, both in 2.1.269). Nothing may depend on it.
    pub const USAGE_OPTIONAL: bool = true;
    /// Claude Code delivers one notification three ways, all with the same
    /// text: a `user` line (`promptSource: system`, `origin.kind:
    /// task-notification`) when the model is idle; when it is busy, a
    /// `queue-operation` `enqueue` line whose `content` is the text, then
    /// either a `queued_command` attachment (`prompt`) or, after a
    /// `dequeue`, the user line. On this machine every `killed` agent
    /// notification came as an attachment and none as a user line, so a
    /// reader must take all three and key by `<task-id>`.
    pub const DELIVERIES: [&str; 3] = ["user", "queue-operation", "attachment"];
    /// The `<task-id>` is the agent id (17 hex characters, the transcript
    /// file's name) for an `Agent`; a background shell command's is 9
    /// base-36 characters and its `<tool-use-id>` names a `Bash` call (it
    /// is present, contrary to v1.1's reading); a workflow run's carries
    /// `<agent_count>`, `<agents_done>`, `<agents_error>`,
    /// `<agents_skipped>`, `<agents_empty_result>` and `<failures>`.
    pub const AGENT_ID_HEX_LEN: usize = 17;
}

/// A `Workflow` run as Claude Code writes it (spec §3.2, measured on this
/// machine 2026-09). Read:
///
/// - the journal `<session>/subagents/workflows/<run>/journal.jsonl`: the
///   `type` of each line (`launched`, `started`, `result`, `failed`), and
///   `agentId`, `label` (its prefix before `:` only) and `phase` of a start,
///   `agentId` of a result or failure — never a `result` line's value; its
///   lines carry no timestamps, so only the file's mtime dates it;
/// - the run record `<session>/workflows/<run>.json`: `runId`,
///   `workflowName`, `status` (`completed` / `killed`), `startTime`,
///   `durationMs`, `scriptPath`, and `script` for the pointer scan only —
///   never `detail`, `args`, `result`, `logs`, `summary` or `error`. It
///   describes the run's last invocation only;
/// - a failed agent's last line: `isApiErrorMessage`, `apiErrorStatus`,
///   `error` (a machine token).
pub mod workflow_run {
    /// The `error` token of an input over the model's window. Claude Code
    /// writes it on the main session (the coach's A47 `turn-died` rule maps
    /// it); it has not yet been seen from a workflow agent, so
    /// `ContextOverflow` ships behind a synthetic test only.
    pub const PROMPT_TOO_LONG_TOKENS: &[&str] = &["prompt_too_long"];
    /// The `error` tokens seen on a workflow agent's last line so far
    /// (429s); every other cause is unobserved.
    pub const OBSERVED_ERROR_TOKENS: &[&str] = &["rate_limit"];
}

/// Autocompact arithmetic (recovered from the 2.1.269 binary and the debug
/// log's `autocompact: tokens=… effectiveWindow=…` line; re-read from the
/// 2.1.273 bundle by `scripts/check-harness-facts.py`). Every figure here is
/// of an *auto-compact window*, which is the model's own window only when
/// nothing else applies: since 2.1.334 the default (`auto`) is 400K on the
/// current native-1M models, and the person can set it (see
/// `metrics::context::AutocompactConfig::window_for`).
pub mod autocompact {
    use super::Version;

    /// The `auto` window on the models of [`AUTO_400K_FAMILIES`]: "On `auto`
    /// at 400K, compaction runs at about 367K" (Claude Code's model page,
    /// "Default auto-compact thresholds", read 2026-12-21; the debug log
    /// shows `effectiveWindow=380000` for it on Haiku 5.5).
    pub const AUTO_WINDOW: u64 = 400_000;
    /// Before this release the `auto` window was the model's (1M).
    pub const AUTO_400K_SINCE: Version = Version(2, 1, 334);
    /// `/autocompact <size>` saves to `modelSettings.<model>.autoCompactWindow`
    /// from this release; before it, to the top-level `autoCompactWindow`.
    pub const MODEL_SETTINGS_SINCE: Version = Version(2, 1, 288);
    /// The model a `modelSettings` alias key stands for, from the release
    /// given: the newest row that is not after the running one. Measured with
    /// `claude -p /context`, logged out, on 2.1.353, 354, 357 and 358; the
    /// oldest rows stand for the releases before too, which were not
    /// measured. `ANTHROPIC_DEFAULT_*_MODEL` can point an alias elsewhere,
    /// which is not read. `default` names no model there.
    pub const ALIASES: &[(&str, Version, &str)] = &[
        ("opus", Version(2, 1, 354), "claude-opus-5-6"),
        ("opus", Version(0, 0, 0), "claude-opus-5-5"),
        ("best", Version(2, 1, 354), "claude-opus-5-6"),
        ("best", Version(0, 0, 0), "claude-opus-5-5"),
        ("sonnet", Version(2, 1, 354), "claude-sonnet-5-6"),
        ("sonnet", Version(0, 0, 0), "claude-sonnet-5-5"),
        ("opusplan", Version(2, 1, 354), "claude-sonnet-5-6"),
        ("opusplan", Version(0, 0, 0), "claude-sonnet-5-5"),
        ("haiku", Version(0, 0, 0), "claude-haiku-5-5"),
        ("fable", Version(0, 0, 0), "claude-fable-5-2"),
    ];
    /// `CLAUDE_CODE_AUTO_COMPACT_WINDOW` reads `k` / `M` suffixes from this
    /// release; before it, a plain number of tokens only.
    pub const ENV_SUFFIX_SINCE: Version = Version(2, 1, 304);
    /// The smallest window Claude Code accepts.
    pub const MIN_WINDOW: u64 = 100_000;
    /// Family and first `(major, minor)` whose models run 1M natively and get
    /// `auto` at 400K: Fable models, Sonnet 5 and later, Haiku 5.5, Opus 4.7
    /// and later (the model page's list, read 2026-12-21). Mythos is not on
    /// it and keeps its own window. The documented exceptions (more than
    /// about 180K of system prompt and tools, a session resumed past 400K,
    /// scheduled tasks and self-hosted sessions) are caught after the fact
    /// by `ui::State::auto_window`.
    pub const AUTO_400K_FAMILIES: &[(&str, (u32, u32))] = &[
        ("fable", (0, 0)),
        ("sonnet", (5, 0)),
        ("haiku", (5, 5)),
        ("opus", (4, 7)),
    ];

    /// `true` when `model` is one of [`AUTO_400K_FAMILIES`] at or after its
    /// first version. Dated, `[1m]` and provider-prefixed ids match; a model
    /// id without a version number does not.
    pub fn auto_is_400k(model: &str) -> bool {
        AUTO_400K_FAMILIES
            .iter()
            .any(|(family, min)| super::version_in(model, family).is_some_and(|v| v >= *min))
    }

    /// `auto` for this model on this Claude Code: `min(400K, model window)`
    /// on the models of [`AUTO_400K_FAMILIES`] from [`AUTO_400K_SINCE`], the
    /// model's window otherwise (an unknown version reads as older).
    pub fn auto_window(model: Option<&str>, model_window: u64, version: Option<&str>) -> u64 {
        if model.is_some_and(auto_is_400k) && AUTO_400K_SINCE.at_most(version) {
            AUTO_WINDOW.min(model_window)
        } else {
            model_window
        }
    }

    /// The threshold is the effective window minus this.
    pub const BUFFER_TOKENS: u64 = 13_000;
    /// The warn band starts this far below the threshold.
    pub const WARN_TOKENS: u64 = 20_000;
    /// Requests are blocked this far below the window itself.
    pub const BLOCK_TOKENS: u64 = 3_000;
    /// Precomputed compaction arms at this share of the window (the
    /// default `precomputeBufferFraction` is 1 − this; a per-window table
    /// can override it).
    pub const PRECOMPUTE_RATIO: f64 = 0.80;
    /// The effective window is the nominal one less
    /// `min(model max output tokens, this)`. Every model in the 2.1.273
    /// catalog but Claude 3.x defaults to 32 000 or 64 000 output tokens,
    /// so this is what comes off every window: 980 000 on 1M, 180 000 on
    /// 200 k. (Until 2.1.273 was re-read this was taken as a 1M-only
    /// special case; the 200 k figures were 20 000 high.)
    pub const OUTPUT_RESERVE_TOKENS: u64 = 20_000;

    /// Effective window Claude Code reasons with, by nominal window.
    pub fn effective_window(nominal: u64) -> u64 {
        nominal.saturating_sub(OUTPUT_RESERVE_TOKENS)
    }

    /// `effective window − 13 000`: 967 000 on native-1M models, 167 000 on
    /// 200 k windows.
    pub fn threshold(nominal: u64) -> u64 {
        effective_window(nominal).saturating_sub(BUFFER_TOKENS)
    }
}

/// `/usage` limit weight: `(cached + uncached×10 + cacheCreate×12.5 +
/// output×50) × tier`.
pub mod usage_weight {
    pub const UNCACHED: f64 = 10.0;
    pub const CACHE_CREATE: f64 = 12.5;
    pub const OUTPUT: f64 = 50.0;
    /// Tier multiplier by the family named in the model id, first match.
    pub const TIERS: &[(&str, f64)] = &[("fable", 10.0), ("opus", 5.0), ("haiku", 1.0)];
    /// Sonnet, and any model naming none of the families (Claude Code's
    /// own fall-through; until 2.1.273 was re-read cctop took it as 1).
    pub const TIER_DEFAULT: f64 = 3.0;

    /// Tier multiplier by model family.
    pub fn tier(model: &str) -> f64 {
        let model = model.to_ascii_lowercase();
        TIERS
            .iter()
            .find(|(family, _)| model.contains(family))
            .map_or(TIER_DEFAULT, |(_, tier)| *tier)
    }
}

/// `/context`'s per-tool suggestion thresholds.
pub mod context_suggestions {
    /// A tool's results must be at least this share of the window …
    pub const TOOL_WINDOW_SHARE: f64 = 0.15;
    /// … and at least this many tokens (Read: 5 % of the window).
    pub const TOOL_MIN_TOKENS: u64 = 10_000;
    pub const READ_WINDOW_SHARE: f64 = 0.05;
    pub const MEMORY_WINDOW_SHARE: f64 = 0.05;
    pub const MEMORY_MIN_TOKENS: u64 = 5_000;
    /// The context-level suggestion appears at this fill.
    pub const CONTEXT_SHARE: f64 = 0.80;
}

/// The `(major, minor)` of a model id of `family` (`opus`, `sonnet`, …); None
/// for another family or an id without a version. Dated, `[1m]` and
/// provider-prefixed ids match, also with a word after it (`4-6:beta`), and a
/// date is no minor version.
pub fn version_in(model: &str, family: &str) -> Option<(u32, u32)> {
    let model = model.to_ascii_lowercase();
    let model = model.split(['[', '@']).next()?;
    let rest = &model[model.rfind("claude-")? + "claude-".len()..];
    let tail = rest.strip_prefix(family)?.strip_prefix('-')?;
    let mut parts = tail.split(['-', '.']).map_while(|g| {
        let digits = g.bytes().take_while(u8::is_ascii_digit).count();
        g[..digits].parse::<u32>().ok().filter(|_| digits <= 3)
    });
    Some((parts.next()?, parts.next().unwrap_or(0)))
}

/// The first version of each family with a 1M window ("Claude 4.6 and later
/// models", the price list's "Long context pricing", read 2026-12-30; Haiku
/// from 5.5). The ones before it have [`SMALL_WINDOW`].
pub const MILLION_SINCE: &[(&str, (u32, u32))] =
    &[("opus", (4, 6)), ("sonnet", (4, 6)), ("haiku", (5, 5))];
pub const SMALL_WINDOW: u64 = 200_000;

/// `effort_cost_index` per model in Claude Code's catalog (2.1.332, every row
/// verified by `scripts/check-harness-facts.py`): what a level costs relative to `high`, as
/// `[low, medium, high, xhigh, max]`. Models without an entry there (Haiku
/// 4.5, Sonnet ≤ 4.6, Opus ≤ 4.7, Mythos 5) have none here either, nor do
/// the ones newer than it (Opus 5.6, Sonnet 5.6, Fable 5.2): builds from
/// 2.1.339 cannot be read. An id counts for its own version only.
pub const EFFORT_COST_INDEX: &[(&str, [f64; 5])] = &[
    ("claude-haiku-5-5", [0.38, 0.52, 1.0, 2.03, 4.34]),
    ("claude-opus-5-5", [0.48, 0.66, 1.0, 1.66, 3.44]),
    ("claude-sonnet-5-5", [0.49, 0.54, 1.0, 1.87, 5.5]),
    ("claude-sonnet-5", [0.47, 0.74, 1.0, 2.41, 5.59]),
    ("claude-opus-4-8", [0.72, 0.9, 1.0, 1.65, 1.88]),
    ("claude-opus-5", [0.67, 0.76, 1.0, 1.6, 1.7]),
    ("claude-fable-5", [0.6, 0.77, 1.0, 1.74, 1.91]),
    ("claude-fable-5-1", [0.75, 0.86, 1.0, 1.38, 1.74]),
    ("claude-mythos-5-1", [0.75, 0.86, 1.0, 1.38, 1.74]),
];

/// `effort_cost_index` for a model and level; None when the catalog has no
/// entry for this version of the model or the level is not one of the five.
pub fn effort_cost_index(model: &str, level: &str) -> Option<f64> {
    let i = match level {
        "low" => 0,
        "medium" => 1,
        "high" => 2,
        "xhigh" => 3,
        "max" => 4,
        _ => return None,
    };
    EFFORT_COST_INDEX
        .iter()
        .filter(|(id, _)| {
            let at = model.find(id);
            at.is_some_and(|at| crate::metrics::cost::covers(id, &model[at..]))
        })
        .max_by_key(|(id, _)| id.len())
        .map(|(_, table)| table[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(Version::parse("2.1.269"), Some(Version(2, 1, 269)));
        assert_eq!(
            Version::parse("2.1.270 (Claude Code)"),
            Some(Version(2, 1, 270))
        );
        assert_eq!(Version::parse("garbage"), None);
        assert!(Version(2, 1, 263) < Version(2, 1, 270));
        assert!(first_seen::COMPACT_BOUNDARY.at_most(Some("2.1.263")));
        assert!(first_seen::COMPACT_BOUNDARY.at_most(Some("2.1.270")));
        assert!(!first_seen::COMPACT_BOUNDARY.at_most(Some("2.1.258")));
        assert!(
            !first_seen::COMPACT_BOUNDARY.at_most(None),
            "absent = older"
        );
        assert!(Version::parse(READ_FROM).is_some());
    }

    #[test]
    fn autocompact_threshold_matches_the_docs() {
        assert_eq!(autocompact::effective_window(1_000_000), 980_000);
        assert_eq!(autocompact::effective_window(200_000), 180_000);
        assert_eq!(autocompact::threshold(1_000_000), 967_000);
        assert_eq!(autocompact::threshold(200_000), 167_000);
        assert_eq!(usage_weight::tier("claude-opus-5"), 5.0);
        assert_eq!(usage_weight::tier("claude-haiku-4-5-20251001"), 1.0);
        assert_eq!(usage_weight::tier("claude-sonnet-5"), 3.0);
        assert_eq!(usage_weight::tier(""), 3.0, "Claude Code's fall-through");
        assert_eq!(effort_cost_index("claude-fable-5-1", "max"), Some(1.74));
        assert_eq!(
            effort_cost_index("claude-fable-5", "max"),
            Some(1.91),
            "Fable 5 is not Fable 5.1"
        );
        assert_eq!(effort_cost_index("claude-sonnet-5", "low"), Some(0.47));
        assert_eq!(effort_cost_index("claude-opus-5", "high"), Some(1.0));
        assert_eq!(effort_cost_index("claude-opus-5", "medium"), Some(0.76));
        assert_eq!(effort_cost_index("claude-opus-4-8", "max"), Some(1.88));
        assert_eq!(effort_cost_index("claude-haiku-4-5-20251001", "high"), None);
        assert_eq!(effort_cost_index("claude-opus-5", "turbo"), None);
        // A version without an entry does not read as the one before it.
        assert_eq!(effort_cost_index("claude-opus-5-6", "max"), None);
        assert_eq!(effort_cost_index("claude-fable-5-2", "max"), None);
        assert_eq!(
            effort_cost_index("us.anthropic.claude-opus-5-5-v1:0", "max"),
            Some(3.44)
        );
        assert_eq!(effort_cost_index("claude-opus-5-5", "max"), Some(3.44));
        assert_eq!(effort_cost_index("claude-sonnet-5-5", "xhigh"), Some(1.87));
        assert_eq!(effort_cost_index("claude-haiku-5-5", "low"), Some(0.38));
    }

    #[test]
    fn auto_is_400k_on_current_1m_models_from_2_1_334() {
        use autocompact::*;
        for m in [
            "claude-opus-5-5",
            "claude-opus-4-7",
            "claude-opus-4-8-20260101",
            "claude-sonnet-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "claude-fable-5",
            "us.anthropic.claude-opus-5-5",
            "claude-opus-5-5[1m]",
        ] {
            assert!(auto_is_400k(m), "{m}");
        }
        for m in [
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-haiku-4-5-20251001",
            "claude-3-5-sonnet-20241022",
            "claude-mythos-5-1",
            "my-gateway-opus",
            "claude-opus",
            "",
        ] {
            assert!(!auto_is_400k(m), "{m}");
        }
        let opus = Some("claude-opus-5-5");
        let haiku = Some("claude-haiku-4-5-20251001");
        assert_eq!(auto_window(opus, 1_000_000, Some("2.1.334")), 400_000);
        assert_eq!(auto_window(opus, 1_000_000, Some("2.1.353")), 400_000);
        assert_eq!(auto_window(opus, 1_000_000, Some("2.1.333")), 1_000_000);
        assert_eq!(
            auto_window(opus, 1_000_000, None),
            1_000_000,
            "unknown version = older"
        );
        assert_eq!(auto_window(haiku, 200_000, Some("2.1.353")), 200_000);
        assert_eq!(auto_window(None, 1_000_000, Some("2.1.353")), 1_000_000);
        assert_eq!(
            threshold(auto_window(opus, 1_000_000, Some("2.1.353"))),
            367_000
        );
        assert_eq!(
            threshold(auto_window(opus, 1_000_000, Some("2.1.333"))),
            967_000
        );
        assert_eq!(
            threshold(auto_window(haiku, 200_000, Some("2.1.353"))),
            167_000
        );
    }

    #[test]
    fn the_reverification_script_reads_these_tables() {
        // scripts/check-harness-facts.py parses the consts and tables by
        // their spelling; a rename here must rename its probes too.
        let script = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-harness-facts.py"),
        )
        .unwrap();
        for name in [
            "READ_FROM",
            "OUTPUT_RESERVE_TOKENS",
            "EFFORT_COST_INDEX",
            "TIERS",
            "TIER_DEFAULT",
            "TOOL_WINDOW_SHARE",
            "SUMMARY_PREAMBLE",
            "LIVENESS_KEY",
            "NAME_PREFIX",
        ] {
            assert!(script.contains(name), "the script probes {name}");
        }
    }

    #[test]
    fn team_facts() {
        assert!(first_seen::TEAM_NAME.at_most(Some("2.1.232")));
        assert!(first_seen::TEAM_NAME <= first_seen::COMPACT_BOUNDARY);
        // The two booleans are read by the collector's discovery order
        // (config → spawns → head scan), so they are consts, not tests.
        assert_eq!(teams::LIVENESS_KEY, "isActive");
        assert_eq!(
            format!(
                "{}{}",
                teams::NAME_PREFIX,
                &"83f0e9b9-08a9-41a4-84a0-3fb55e77b8a2"[..teams::LEAD_ID_CHARS]
            ),
            "session-83f0e9b9"
        );
        assert_eq!(teams::HEAD_SCAN_LINES, 10);
        // The drift warning of `make check-types` covers this module: a
        // newer `claude` than READ_FROM names it among what to re-verify.
        let script = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-plugin-types.sh"),
        )
        .unwrap();
        assert!(script.contains("READ_FROM"), "the script reads READ_FROM");
        assert!(
            script.contains("teams module"),
            "the warning names the teams module"
        );
    }

    #[test]
    fn ledger_and_notification_facts() {
        assert!(cost_state::WRITTEN_AT.contains("no timestamp"));
        assert!(task_notification::STATUSES.contains(&"killed"));
        assert_eq!(task_notification::DELIVERIES.len(), 3);
        assert_eq!(
            task_notification::AGENT_ID_HEX_LEN,
            "a9a92645226d3a561".len()
        );
    }
}
