//! Every number cctop shows is declared here once: what it is, how it is
//! computed, where the data comes from, and when it is only an estimate.
//! `docs/metrics.md` and the README section are generated from this table,
//! and `cctop query` tags values with these ids.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metric {
    /// `snake_case`, stable; used in JSON output and doc anchors.
    pub id: &'static str,
    pub panel: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub formula: &'static str,
    /// Data-source ids from the PRD (`D1`, `D2`, …).
    pub sources: &'static [&'static str],
    pub caveats: &'static str,
    /// When the value is shown with an `est`/`≈` marker; empty if never.
    pub estimate_when: &'static str,
}

macro_rules! metric {
    ($id:ident, $panel:literal, $name:literal, $unit:literal, $formula:literal, [$($src:literal),*], $caveats:literal, $est:literal) => {
        Metric {
            id: stringify!($id),
            panel: $panel,
            name: $name,
            unit: $unit,
            formula: $formula,
            sources: &[$($src),*],
            caveats: $caveats,
            estimate_when: $est,
        }
    };
}

/// Panel order used for grouping in generated docs.
pub const PANELS: &[&str] = &[
    "Header",
    "Context",
    "Tokens & Cost",
    "Limits",
    "Turn",
    "Tools",
    "Agents & MCP",
    "Files",
    "Advisor",
    "Events",
    "Coach",
    "Overview",
];

pub const METRICS: &[Metric] = &[
    // -- Header
    metric!(session_status, "Header", "Status", "enum", "`status` from the session registry (busy/idle); WAITING when a permission request is pending; ENDED when the pid is gone", ["D1", "D4"], "", ""),
    metric!(turn_number, "Header", "Turn", "count", "Prompts the person wrote so far, one per `promptId` (`promptSource` typed / suggestion_accepted / queued, or `origin.kind` human); interrupts, slash commands, task notifications, teammate messages and the compaction summary are not turns", ["D2"], "A resumed session starts counting at the resume point; before Claude Code 2.1.220 every non-meta text line counts", ""),
    metric!(turn_elapsed, "Header", "Turn elapsed", "ms", "`turn_duration.durationMs` once the turn ended; without one, up to the interrupt or, once the next turn started, its last line; else now − turn start", ["D2"], "Claude Code writes `turn_duration` per attempt and re-drives the same prompt (after `/login`) with no new user line: a response after it reopens the turn, which is live again until the next one. Panel 4 reads the turn; the header's phase word is the classifier over the last calls, and the two are labelled as such", ""),
    metric!(effort, "Header", "Effort", "enum", "`perTurnEffort` of the latest assistant line when set, else its `effort`, else the status line's `effort.level`; with thinking on/off and fast mode from the status line", ["D2", "D3"], "", ""),
    metric!(plan_tier, "Header", "Plan", "enum", "`oauthAccount.userRateLimitTier` (else `organizationRateLimitTier`) from `~/.claude.json`", ["D12"], "The status line never carries a plan; keys are read, never the account's names", ""),
    metric!(process_cpu, "Header", "CPU", "%", "CPU share of the `claude` process over the last sample interval", ["D5"], "", ""),
    metric!(process_rss, "Header", "Memory", "bytes", "Resident set size of the `claude` process", ["D5"], "", ""),
    // -- Context
    metric!(context_size, "Context", "Context size", "tokens", "`cache_read + cache_write + input` of the turn's last API call — everything the model read", ["D2", "D3"], "The status line's `total_input_tokens` is preferred when the shim is installed", "est when computed from the transcript alone"),
    metric!(context_window, "Context", "Context window", "tokens", "`context_window_size` from the status line, else the model's default window", ["D3"], "", "est without the status-line shim"),
    metric!(context_prefix, "Context", "Fixed prefix", "tokens", "`cache_read + cache_write` of the session's first API call: system prompt, CLAUDE.md, tool schemas — lowered to the context right after any boundary that lands below it, and replaced by the `/context` table's own categories (all but Messages) when the person ran one and no model switch followed", ["D2"], "With a warm cache the first call is a read, so both fields are summed. The first call also carries the opening message and its attachments, so the figure overstates the fixed part (+33 % on the one ground truth); a `/context` run corrects it", "≈ until a /context has run"),
    metric!(context_sources, "Context", "Context sources", "tokens", "One row per kind of content in the window since the last boundary: prefix · files · bash output · mcp results · agent returns · web · other results · prompts · harness · thinking · tool inputs · prose · other. Results, inputs and prompts are chars / 4 placed on the API call that first carried them and reconciled per step against `Δcontext − previous output_tokens`; thinking and prose are exact", ["D2"], "The rows sum to the context size by construction, so the sum is not the test — `overflow_raw` (what the estimates would have exceeded the size by with no reconciliation) and `reconciled` (what came off) are. The inspector opens with `m` on the Context panel", "≈ on every row but thinking and prose"),
    metric!(source_tokens, "Context", "Tokens by source", "tokens", "Σ `tokens_to_ctx` of the calls whose results a step carried, by kind: `Read` and a Bash `cat` / `sed -n` / `head` / `tail` of exactly one path → files; other Bash → bash output; `mcp:*` → mcp results; `Agent` → agent returns; `WebFetch` / `WebSearch` → web; the rest → other results. Prompts: `prompt_chars / 4` + 1 500 per pasted image. Harness: the attachments' tokens", ["D2"], "Scaled down on a step whose estimates exceed its exact growth; a Bash command that reads two or more files stays in bash output", "≈"),
    metric!(file_tokens, "Context", "Per-file tokens", "tokens", "A file's `Read` results in the window (`read`: in the files row) and the bytes the model wrote into `Edit` / `Write` of it (`written`: in tool inputs), with its read count", ["D2"], "Relative Bash paths resolve against the session's cwd; a file read before the last boundary shows nothing — its content left with it", "≈"),
    metric!(context_reference, "Context", "Context reference", "enum", "Where the window's accounting starts: `session-start`, or the last boundary's kind with the index of its first call and the Δcontext that opened it", ["D2"], "A model switch that did not shrink the window keeps the rows in the old model's tokens and is reported as `model_switch_kept`", ""),
    metric!(context_velocity, "Context", "Context velocity", "tokens/turn", "Exponential moving average (α = 1/5) of Δ context size per turn", ["D2"], "Turns that compacted are excluded from the average; `—` until a second turn has made a call (no sample is not zero growth)", ""),
    metric!(turns_until_compaction, "Context", "Turns until autocompact", "turns", "(autocompact threshold − context size) / context velocity", ["D2", "D3"], "Threshold = the auto-compact window − a 20 000-token output reserve − 13 000: ≈ 367 000 on a current 1M model from Claude Code 2.1.334 (the default `auto` window, 400K), 967 000 before that and with a 1M window set, 167 000 on 200 k windows. First an auto-compaction observed for the model (a `/compact`, or a drop inferred on a transcript before 2.1.263, says nothing about it), then Claude Code's own figure from the pane's breakdown, then the window set in `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `--autocompact`, `modelSettings` or `autoCompactWindow`, then the default; a session that ran past 400K without compacting falls back to 1M", "≈ while Claude Code's default window applies; est until a compaction or Claude Code's own figure"),
    metric!(context_anatomy, "Context", "Context anatomy", "tokens", "The stacked bar: prefix · tool inputs (chars the model wrote / 4, capped per call at its output less its thinking) · tool results (`tokens_to_ctx`, each placed on the API call that first carried it) · retained thinking (exact) · harness (attachments, each placed on the call that first carried it) · prose (exact: `output − thinking − inputs` per call) · unattributed (prompts and the rest of the size), since the last boundary. Every step's estimates are reconciled against that step's exact growth, `Δcontext − previous output_tokens`, before they are summed", ["D2"], "A boundary is /clear, a compaction, a microcompact, a resume or fork, a ≥ 30 % drop with no marker, any smaller drop with no marker, or a model switch that re-measured the window smaller; the in-flight call and results after it are not resident. Encoding: the slices are drawn in order of agency and coloured by the theme's series ramp derived from its `accent` — dim for what cannot change this session (prefix, harness), mid for what the next boundary drops (thinking), bright for what the person can move (inputs, results, prose) — never by the status palette, and adjacent slices alternate the fill glyph so the order survives 16 colours, `NO_COLOR` and the pane", "≈ on every slice but thinking and prose"),
    metric!(context_composition, "Context", "Context composition", "tokens", "The window by category as Claude Code itself counted it: the used categories of the newer of the `/context` table in the transcript (`per /context`) and the pane's breakdown spool, written after a turn (`per Claude Code`), then free space and the autocompact buffer. Dropped when a compaction has happened since (a `/clear` starts a new session, which has no capture yet)", ["D2"], "The spool's `deferred` rows (tools Claude Code loads on demand) are left out: they do not count toward the window. The line is cut at 52 cells: when it does not fit, the buffer goes first, then the smallest used categories other than Messages, and a `…` says so. Present only when a capture exists", ""),
    metric!(harness_tokens, "Context", "Harness per turn", "tokens", "Attachment tokens (reminders, injected files, listings) ÷ human turns since the last boundary", ["D2"], "`rendered[].content` since Claude Code 2.1.266; per-subtype ratios before", "≈ before 2.1.266"),
    metric!(context_band, "Context", "Context band", "enum", "ok below threshold − 20 000 · warn inside that band (Claude Code's footer turns to \"Context low\") · blocked at the threshold or window − 3 000; the footer text is Claude Code's own (`N% until auto-compact`, `N% context used` when autocompact is off); precompute armed at 80 % of the auto-compact window", ["D2", "D3", "D12"], "Overrides come from the project's `.claude/settings.local.json` and `.claude/settings.json`, the user's settings.json (`modelSettings.<model>.autoCompactWindow`, `autoCompactWindow`, `autoCompactEnabled`, their `env` blocks), the claude process environment (`CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, `DISABLE_AUTO_COMPACT`) and its `--autocompact` (only that value of the command line is read). Not visible: managed settings, the window saved to a claude.ai account, Claude Code's experiments, and the raised window of a session with a large prefix", ""),
    metric!(compactions, "Context", "Compactions", "count", "`system/compact_boundary` lines (exact: trigger, pre/post tokens, duration), or a PreCompact hook", ["D2", "D4"], "API-error lines (`<synthetic>`, zero usage) never count", "Before Claude Code 2.1.263 (no `compact_boundary`) a drop between two API calls is a compaction when the compaction summary or a `/compact` sits between them, or when it is ≥ 30 % on the same model with no `/model` between (a model switch or a handover re-measures the window)"),
    // -- Tokens & Cost
    metric!(cache_read, "Tokens & Cost", "Cache read", "tokens", "Σ `cache_read_input_tokens` over distinct API responses", ["D2"], "Counted once per `message.id`; Claude Code writes one line per content block", ""),
    metric!(cache_write, "Tokens & Cost", "Cache write", "tokens", "Σ `cache_creation_input_tokens`, split into 5-minute and 1-hour TTL from `cache_creation.ephemeral_*`", ["D2"], "", ""),
    metric!(fresh_input, "Tokens & Cost", "Fresh input", "tokens", "Σ `input_tokens` (uncached)", ["D2"], "", ""),
    metric!(output, "Tokens & Cost", "Output", "tokens", "Σ `output_tokens`", ["D2"], "", ""),
    metric!(thinking, "Tokens & Cost", "Thinking", "tokens", "Σ `output_tokens_details.thinking_tokens` (a subset of output)", ["D2"], "", ""),
    metric!(cache_hit_ratio, "Tokens & Cost", "Cache hit ratio", "ratio", "cache_read / (cache_read + cache_write + fresh_input)", ["D2"], "Green ≥ 0.8, amber ≥ 0.5, red below", ""),
    metric!(cache_ttl, "Tokens & Cost", "Cache TTL", "enum", "`prompt_cache.ttl` from the status line; else 1h if the latest call reports `ephemeral_1h_input_tokens > 0`, else 5m", ["D3", "D2"], "", "≈ without the shim"),
    metric!(cache_warm, "Tokens & Cost", "Cache warm", "bool", "`prompt_cache.warm` from the status line; else whether the last API call is younger than the observed TTL", ["D3", "D2"], "", "≈ without the shim"),
    metric!(cache_expires_in, "Tokens & Cost", "Cache expires in", "ms", "`prompt_cache.expires_at` − now, clock-driven between status rewrites; else last API call + observed TTL − now", ["D3", "D2"], "The status file is rewritten only at expiry, so the countdown runs on cctop's clock; the shim's figure is ignored when the file predates the last assistant line", "≈ without the shim, or when the status file is stale"),
    metric!(cache_recache_if_cold, "Tokens & Cost", "Re-cache if cold", "tokens", "`prompt_cache.recache_tokens_if_cold`: what the next call re-writes if the cache expires first", ["D3"], "", ""),
    metric!(cache_misses, "Tokens & Cost", "Cache misses", "count", "`prompt_cache.misses` with `miss_causes` (model_changed, tools_changed, messages_rewritten, ttl_expired_1h/5m, likely_server_side…) and `expected_rebuilds`", ["D3"], "Claude Code counts a miss when the cache read is < 95 % of the input and ≥ 2 000 tokens were re-processed. From Claude Code 2.1.302 the request chain also names what changed, as a located cause: params_changed, tools_changed, system_changed, prefix_rewritten, expired or unlocated (see `cache_miss_located`)", ""),
    metric!(cache_requests, "Tokens & Cost", "Cache requests", "count", "`prompt_cache.requests` from the status line: the API requests Claude Code has counted for the session's cache diagnosis", ["D3"], "Claude Code's own count; the transcript's response count can differ (sidechains, retries)", ""),
    metric!(cache_write_shim, "Tokens & Cost", "Cache written (status line)", "tokens", "`prompt_cache.cache_write_tokens` from the status line: tokens Claude Code counts as written to the cache over the session", ["D3"], "Claude Code's own tally, shown beside the transcript's `cache_write`; the two need not agree", ""),
    metric!(cache_miss_recache, "Tokens & Cost", "Re-written by misses", "tokens", "`prompt_cache.miss_recache_tokens` from the status line: tokens the cache misses so far made Claude Code re-write", ["D3"], "", ""),
    metric!(cache_miss_tools_delta, "Tokens & Cost", "Last miss: tools added / removed", "count", "`prompt_cache.last_miss_cause.tools_added` and `tools_removed` from the status line", ["D3"], "Describes the status line's last miss only; A01 and the cache card show them just for the miss they match", ""),
    metric!(cache_miss_system_delta, "Tokens & Cost", "Last miss: system prompt change", "chars", "`prompt_cache.last_miss_cause.system_char_delta` from the status line: characters the system prompt grew (negative: shrank)", ["D3"], "Describes the status line's last miss only", ""),
    metric!(thinking_dropped, "Tokens & Cost", "Thinking dropped", "count", "Σ `thinking_drop` attachments: `newlyDropped.blockCount` (blocks) and `turnCount` (turns) Claude Code removed from a request because the history it re-sent no longer matched, per turn in the ledger and in total (`by_kind`: blocks by `clientChange.kinds`, e.g. `messagesHistoryChanged`). A located cache miss with no other cause takes the drop's kind (`thinking_drop`)", ["D2"], "Only on 2.1.308+; counts blocks no longer sent, not tokens", ""),
    metric!(cache_miss_located, "Tokens & Cost", "Located cache misses", "count", "One row per cache miss, with the located cause: the request's `api-request` line compared with the request sent just before it — idle past the TTL first (a lost cache entry explains the miss whatever else changed), then params (model, effort, betas, max tokens) › tool list (`api-request-shape`: names added, removed, resized) › system block sizes › messages re-sent (`keep` shrank). A miss is a response named by `diagnostics.cache_miss_reason` (not `unavailable`), or whose cached prefix shrank by ≥ 20 000 tokens", ["D2"], "Requests and responses are paired in order, so a response line that is missing or out of order shifts the pairing. Main thread and `sdk` only: sidechains are not chained. Needs Claude Code 2.1.302+ transcripts; older ones carry the API's reason only", ""),
    metric!(cache_miss_cost, "Tokens & Cost", "Re-write cost of a located miss", "USD", "The located miss's `cache_write` tokens × the cache-write price of the model that wrote them (the price A01 and the overview use)", ["D2", "D11"], "Absent when the model has no price row; API-equivalent prices", "always"),
    metric!(cost, "Tokens & Cost", "Cost", "USD", "Claude Code's `cost-state.totalCostUSD`, the latest per writing process (`startTime`: a `--resume` beside the live session or a bridge appends a second process's own running total to the same file) summed, plus a priced estimate of responses newer than the last ledger", ["D11", "D2", "D9"], "Subscription plans have no per-token bill; the figure is the API-equivalent list price. Each request is priced by the length of its own prompt (Haiku 5.5 costs more above 100 k tokens); a model version without a row in the price table has no price. A ledger that covers less than the transcript's own responses are worth is another process's (this one's is still to come) and does not displace the estimate — so two readers of one file never disagree by a process, and a `$0` ledger from a process that did nothing never zeroes a busy session", "≈ when any part is estimated, or while the ledgers cover less than the responses"),
    metric!(cost_combined, "Tokens & Cost", "Combined cost", "USD", "The session's whole spend: `cost-state.totalCostUSD` (every process's, as `cost`; it already holds the subagents' calls and calls no transcript shows), plus the priced main responses after it, plus the priced subagent calls whose line timestamp is after the ledger's moment (the last timestamped line before the cost-state); with no cost-state, every main and agent call priced. Panel 2's headline, dashboard row 2, `cctop report` and `cctop query`'s `cost_combined`", ["D2", "D2a", "D9", "D11"], "Never a subtraction: `main` and `agents` are not derived from the ledger. A fork's replayed parent message is not priced. `source` says ledger / priced / mixed; `cost` keeps the main-only meaning for one release", "≈ when any priced part is non-zero"),
    metric!(cost_by_model, "Tokens & Cost", "Cost by model", "USD", "`cost-state.modelUsage[*].costUSD` plus estimates per model", ["D11", "D9"], "", "≈ when any part is estimated"),
    metric!(cost_per_call, "Tokens & Cost", "Cost per call", "USD", "context × cache-read price + median output × output price, at the current context; at the cache-write price of the observed TTL when the cache is cold", ["D2", "D3", "D9"], "What the next API call costs, not what the last one did", "≈ (always priced from the table)"),
    metric!(cost_per_turn, "Tokens & Cost", "Cost per turn", "USD", "cost per call × the session's own median calls per turn (turns with ≥ 1 call), also given at 100 k of context; `next 30 calls` = cost per call × 30", ["D2", "D9"], "The median is the session's, never a constant", "≈ (always priced from the table)"),
    metric!(attribution, "Tokens & Cost", "Where the tokens went", "ratio", "Input tokens of API responses by their `attributionSkill` / `attributionPlugin` / `attributionAgent` / `attributionMcpServer` owner, machine-originated turns under `idle`, the subagents' own usage under `agents`; shares of all input tokens", ["D2", "D6"], "A response without an attribution key is the person's own work", ""),
    metric!(agents_cost, "Tokens & Cost", "Agents cost", "USD", "Priced usage of every subagent transcript (incl. `subagents/workflows/**`) and its share of the session's total", ["D2a", "D9"], "", "≈ (priced from the table)"),
    metric!(team_cost, "Tokens & Cost", "Team cost", "USD", "Σ over the teammates of the team this session leads, each from its own transcript: its `cost-state.totalCostUSD` where one exists, plus its priced calls after that line (all of them while it has none); members found from `~/.claude/teams/<team>/config.json`, the lead's `teammate_spawned` results and a scan of the transcripts naming the team (`teamName == session-<lead id8>`). Part of `cost_combined`, toggled with the agents by `a`", ["D12", "D2c", "D11", "D9"], "A teammate's ledger already holds its own subagents and hidden calls; never a subtraction. A member whose transcript is not found adds nothing and marks the sum", "≈ for a teammate's calls after its last cost-state, or all of them while it runs; ≈ and \"N of M read\" when a transcript is missing"),
    metric!(limit_weight, "Tokens & Cost", "Limit weight", "ratio", "`/usage`'s weight of a call: (cached + uncached × 10 + cache-create × 12.5 + output × 50) × tier (fable 10, opus 5, sonnet 3, haiku 1)", ["D2", "D12"], "Why the limit bar moves faster than dollars", ""),
    metric!(behaviour_flags, "Tokens & Cost", "Behaviour flags", "%", "`/usage`'s five flags as shares of the weighted usage: cache_miss (requests with > 100 k uncached tokens), long_context (> 150 k context), subagent_heavy, high_parallel (≥ 4 live sessions), cron (active ≥ 8 h); shown with Claude Code's own tip text at ≥ 10 %", ["D2", "D1", "D12"], "", ""),
    metric!(burn_rate, "Tokens & Cost", "Burn rate", "USD/h", "Cost of turns active in the trailing 15 minutes, scaled to an hour over the part of the window they cover", ["D2", "D9"], "A turn counts from its start (clamped to the window) to its last line; windows shorter than 1 minute are treated as 1 minute", "≈ (always priced from the table)"),
    metric!(input_rate, "Tokens & Cost", "Input rate", "tokens/min", "Total input tokens of turns started in the trailing 15 minutes ÷ window", ["D2"], "", ""),
    // -- Limits
    metric!(limit_5h, "Limits", "5-hour usage", "%", "`rate_limits.five_hour.used_percentage` from the status line", ["D3"], "Account-wide: other live sessions contribute", ""),
    metric!(limit_7d, "Limits", "7-day usage", "%", "`rate_limits.seven_day.used_percentage` from the status line", ["D3"], "Account-wide", ""),
    metric!(limit_reset, "Limits", "Resets in", "duration", "`resets_at` − now", ["D3"], "", ""),
    metric!(limit_hit, "Limits", "Rate limited", "enum", "The newest API-error line with `error: rate_limit` (or status 429): `quotaLimits.rateLimitType`, `resetsAt`, `lowPriorityRetryAfterSeconds` — cleared by the next successful call", ["D2"], "Exact without the shim: Claude Code writes the 429 into the transcript", ""),
    metric!(spend_limit, "Limits", "Spend limit", "%", "`rate_limits.spend_limit.used_percentage` from the status line, for accounts with a monthly limit", ["D3"], "", ""),
    metric!(spend_limit_usd, "Limits", "Spend limit (USD)", "USD", "`rate_limits.spend_limit.used_usd` and `limit_usd` from the status line, with its `period` and `resets_at`; follows the latest sample", ["D3"], "Gateway accounts with an overage only: absent on every other account, so nothing may assume it", ""),
    metric!(budget_usd, "Limits", "Budget (USD)", "USD", "The latest `budget_usd` attachment of a `--max-budget-usd` / SDK run: `used` and `total` dollars, repeated every turn (the latest wins); the ratio used ÷ total is clamped to 0–1 and drawn red from 90 %", ["D2"], "Only on 2.1.332+ and only for a run given a budget: absent on every other session. Claude Code's own figure, not an estimate", ""),
    metric!(budget_halt_eta, "Limits", "Budget halt ETA", "duration", "(total − used) ÷ the burn rate (`burn_rate`, the trailing 15 minutes), shown as `halts in ~N min` only while it is under 60 minutes", ["D2"], "None while the session is idle (no burn), the budget is spent, or the halt is an hour or more away", "≈ (the burn rate is priced from the table)"),
    metric!(exceeds_200k_tokens, "Tokens & Cost", "Long-context flag", "bool", "`exceeds_200k_tokens` from the status line: the session's context passed 200 k tokens", ["D3"], "Not a price limit: at list price only Haiku 5.5 costs more for a long prompt, above 100 k tokens; `long_context_pct` (above 150 k) is a separate, transcript-derived share", ""),
    metric!(workspace_added_dirs, "Header", "Added directories", "count", "`workspace.added_dirs.length` from the status line (`--add-dir`, `/add-dir`)", ["D3"], "The header and `cctop query` carry the count only; the paths are shown in the sources view and nowhere else", ""),
    metric!(output_style, "Header", "Output style", "enum", "`output_style.name` from the status line; `default` is not drawn in the header", ["D3"], "", ""),
    metric!(other_sessions, "Limits", "Other sessions", "list", "Live registry entries other than this one: busy/idle and how long (`statusUpdatedAt`)", ["D1"], "They share the rate limit", ""),
    metric!(limit_exhaustion, "Limits", "Projected exhaustion", "duration", "Least-squares slope of used_percentage samples over the last 30 min, or since the limit reset, up to the newest one, extrapolated from there to 100 %", ["D3"], "Needs ≥ 3 samples over at least 3 min, which `cctop statusline-shim` keeps in `~/.cctop/status/<session>.5h.json`; none for an ended session, at 100 %, once the projected moment or the reset has passed, or once the newest sample is over 30 min old; rate-limit units are plan-specific, so tokens are not used", "≈ always"),
    // -- Turn
    metric!(turn_duration, "Turn", "Turn duration", "ms", "`turn_duration.durationMs` system line written when the turn ends", ["D2"], "", ""),
    metric!(api_calls, "Turn", "API calls", "count", "Distinct `message.id`s in the turn", ["D2"], "", ""),
    metric!(api_time, "Turn", "API time", "ms", "`cost-state.totalAPIDuration` for the session; per turn, gaps between a user/tool_result line and the next assistant line", ["D11", "D2"], "", "≈ per turn"),
    metric!(retry_time, "Turn", "Retry time", "ms", "`totalAPIDuration − totalAPIDurationWithoutRetries`", ["D11"], "", ""),
    metric!(api_retries, "Turn", "API retries", "count", "Per turn, `gen_ai.request.attempt` events beyond the first on each `llm_request` span joined to the turn's responses by `gen_ai.response.id` = `requestId`; the added time is its last attempt event − the span's start (attempt events are stamped when an attempt begins, so the final attempt's own duration is not counted)", ["D10", "D2"], "Only with OpenTelemetry traces; a span with no attempt event counts as one attempt", ""),
    metric!(hook_overhead, "Turn", "Hook overhead", "ms", "Sum of `claude_code.hook` span durations (`duration_ms`, else span end − start), per `hook_event`; a span belongs to the turn whose start is the latest not after the span's start; a turn over 500 ms gets an events row", ["D10"], "Only with OpenTelemetry traces; cctop's own hooks are included; totals cover the last 2000 spans per session (the ring); spans before the first turn are not assigned", ""),
    metric!(phase, "Turn", "Phase", "enum", "The last call's phase over the last seven calls (`phase.rs`: EXPLORING / IMPLEMENTING / VERIFYING / COMMITTING / PLANNING / DELEGATING / BROWSING / OPS / WAITING) and its run length; WAITING when a permission dialog, an `AskUserQuestion` or a Notification is pending", ["D2", "D4"], "A test-class command is VERIFYING only once its output confirmed a run", ""),
    metric!(last_check, "Turn", "Last check", "enum", "The newest test-class Bash call whose output confirmed a run (`test result:`, `N passed`, `# pass`…), its verdict and age; `edits since` counts Edit/Write calls after it", ["D2"], "", ""),
    metric!(waiting, "Turn", "Waiting on you", "enum", "A pending permission dialog (hook), a running `AskUserQuestion` / `ExitPlanMode`, an `idle_prompt` / `agent_needs_input` notification, or a finished turn whose last text ended with `?`; with the wait's duration", ["D2", "D4"], "", ""),
    metric!(steers, "Turn", "Steers", "count", "Human `queued_command` attachments folded into the turn (absorbed mid-turn); task notifications are machine turns, not steers", ["D2"], "", ""),
    metric!(interrupts, "Turn", "Interrupts", "count", "`[Request interrupted by user…]` lines with `interruptedMessageId`, and the output tokens the cut turns had produced", ["D2"], "", ""),
    metric!(hook_by_command, "Turn", "Hook time by command", "ms", "`stop_hook_summary.hookInfos[].command` and `hook_success` attachments summed per command over the session; `preventedContinuation` marks a blocked stop", ["D2"], "", ""),
    metric!(goal, "Turn", "Goal", "enum", "The last `goal_status` attachment (`/goal`): met, iterations, tokens", ["D2"], "", ""),
    metric!(hook_runs, "Turn", "Hook runs", "count", "Number of `hookInfos` entries in the turn's `stop_hook_summary`", ["D2"], "Only Stop hooks are summarised by Claude Code; other hook events need `cctop install`", ""),
    metric!(hook_ms, "Turn", "Hook time", "ms", "Σ `hookInfos[].durationMs` for the turn", ["D2", "D4"], "", ""),
    metric!(permission_wait, "Turn", "Permission wait", "ms", "PermissionRequest → PostToolUse for the same tool_use_id, minus the tool's median duration", ["D4"], "PreToolUse fires before the prompt, so it cannot bound the wait", "≈ always"),
    metric!(permission_decisions, "Turn", "Who decided each wait", "count", "`claude_code.tool.blocked_on_user` spans joined to the permission wait of the same `tool_use_id` (through the parent `claude_code.tool` span), grouped by `source`: `user` shown as you, `config` as rule, `classifier`, `hook`, anything else as other; zero groups omitted", ["D4", "D10"], "Needs `--otlp` with traces; without hooks only spans that were a real wait count (a person decided, or the span lasted); a wait whose span has not arrived is not counted in any group. The permission-wait nudge counts only `you` once traces exist", "never"),
    metric!(elicitation_wait, "Turn", "MCP prompt wait", "ms", "`Elicitation` → the next `ElicitationResult` for the same MCP server (FIFO per server), summed per session with the count and the `accept` / `decline` / `cancel` split; a `Stop` or the next prompt closes an open one without counting it", ["D4"], "Hooks only (`cctop install`); a subagent's prompt counts as the session's (Claude Code builds the hook input without agent info); a result with no open prompt counts nothing; what the server asked and what was answered is never read, only its size", ""),
    metric!(queued_prompts, "Turn", "Queued prompts", "count", "`queue-operation` enqueue − dequeue/remove; popAll resets to 0", ["D2"], "", ""),
    // -- Tools
    metric!(tool_calls, "Tools", "Calls", "count", "`tool_use` blocks per tool name; MCP tools grouped as `mcp:<server>`", ["D2"], "", ""),
    metric!(tool_errors, "Tools", "Errors", "count", "`tool_result` blocks with `is_error` per tool", ["D2"], "", ""),
    metric!(tool_p50, "Tools", "p50 duration", "ms", "Median of tool_use → tool_result durations", ["D2", "D4"], "Transcript timings include any permission wait", "≈ until hook timings replace them"),
    metric!(tool_p95, "Tools", "p95 duration", "ms", "95th percentile (nearest rank) of durations", ["D2", "D4"], "", "≈ until hook timings replace them"),
    metric!(tool_last_call, "Tools", "Last call", "duration", "now − the tool's most recent `tool_use` timestamp", ["D2"], "", ""),
    metric!(tokens_to_ctx, "Tools", "Tokens → context", "tokens", "Σ len(result text) / 4 per tool, plus `w·h/750` per image (1 500 when the size is unknown); cleared results count 0", ["D2", "D10"], "Heuristic; exact with OpenTelemetry. Uses the text in the transcript, not offloaded `tool-results/` files (their size is shown beside it)", "≈ without OTel"),
    metric!(open_failures, "Tools", "Open failures", "count", "Calls that failed (`is_error`, a denial, or a test run whose output says so) and that nothing made good later. Solved: for every command the call may have failed by, the same kind of command (its name, its subcommand, or an interpreter's script; a script written in the line itself only by the same script) succeeded later, or the very same line ended without an error; the commands it may have failed by are the tests when the output says that tests failed, else those whose exit status the line returned (`b` of `a; b`, both of `a && b`, before an `exit` the one whose status it reads, else any), or all of them after a timeout; a call of the same message, or one that began before the failure, is no second try; for another tool, the same tool on the same file (Edit, Write and NotebookEdit count as one); a denied call as soon as it was let through; an `Agent` call by what its helper's notification says, not by having started it: it fails with a helper that failed, and only a test run started after that which passed makes it good. Never open: a look-up (reads, searches, `git status`), a call you refused yourself, a denied call once you started a new task (a prompt that opens with an implementation verb, says `done`, `ok`, `next`, or names the next task). The same failure counts once; the Events page lists each such cause with how often it failed and the call that made it good", ["D2"], "In doubt a failure is open: a retry whose exit status a pipe, `;`, a loop, a condition or an or-operator hides, one still running or in the background, or a command that cannot be named solves nothing, unless its own output names the result (a test run, a push). `cargo test a` and `cargo test b` are the same kind of command", ""),
    metric!(input_tokens, "Tools", "Input → context (IN→CTX)", "tokens", "Characters the model wrote as tool inputs / 4, per tool — they stay in context like results do", ["D2"], "Bash command text is the largest share", "≈ always"),
    metric!(bash_class, "Tools", "Bash by class", "count", "Bash calls by the phase classifier's class: explore / implement / test / build-lint / commit / gitread / ops / wait (`Bash·test` rows)", ["D2"], "", ""),
    metric!(error_class, "Tools", "Error class", "count", "Failed calls by Claude Code's own taxonomy (Command Failed / User Rejected / Edit Failed / File Changed / File Too Large / File Not Found / Other) plus Content Not Found, Timeout, Tool Not Found and Denied (`toolDenialKind`)", ["D2"], "Classified from the result text, in Claude Code's order", ""),
    metric!(top_ctx, "Tools", "Top context consumers", "tokens", "The n single results with the largest `tokens_to_ctx`; ⊘ marks a result cut at a cap (`truncatedByTokenCap`, a persisted spill)", ["D2"], "", "≈ without OTel"),
    metric!(reread_tax, "Tools", "Re-read tax", "USD", "API calls since the result landed × its tokens × the cache-read price: what re-reading it has cost so far", ["D2", "D9"], "", "≈ always"),
    metric!(tool_search_loads, "Tools", "ToolSearch loads", "count", "Deferred tools loaded through `ToolSearch` per MCP server (`matches` of its result); each load rewrites the cached prefix", ["D2"], "", ""),
    // -- Agents & MCP
    metric!(agent_state, "Agents & MCP", "Agent state", "enum", "running while tool_uses are pending; done when the last response ends with text and no pending tool_use; failed when the last result is an error and nothing followed for 60 s", ["D2a", "D4"], "", ""),
    metric!(agent_cost, "Agents & MCP", "Agent cost", "USD", "The agent's own calls priced from the table (a fork's replayed parent message excluded); `—` with the token count on a model the table does not know", ["D2a", "D9"], "", "≈ always"),
    metric!(agent_status, "Agents & MCP", "Agent status", "enum", "`<status>` of the agent's `<task-notification>` (completed / failed / killed), by whichever of Claude Code's three deliveries it came — a user line, a `queue-operation` enqueue or a `queued_command` attachment; without one, `killed` or `failed` when the `Agent` call Claude waited for ended with an error (`killed`: you refused or interrupted it); else absent", ["D2"], "Claude Code's word beats the 60 s heuristic of `agent_state` where both exist", "never"),
    metric!(agent_limits, "Agents & MCP", "Agent limits", "count", "`$.agent.limits()` as the pane wrote it to its marker: how many agents may run at once (`concurrent`) and how deep they may nest (`depth`), as at the last turn; absent without the pane", ["D13"], "The engine may let the model's own spawns go past the concurrency bound", "never"),
    metric!(agent_returned, "Agents & MCP", "Agent returned", "tokens", "Length of the notification's `<result>` ÷ 4 (a synchronous `Agent` result's content ÷ 4): what came back into the session; absent until a result exists, 0 for an empty one", ["D2"], "A size, never a judgement of the result; the text is not kept", "≈ always"),
    metric!(agent_waste, "Agents & MCP", "Agent waste", "USD", "The agent's priced cost under one reason, tested in order: `failed` (the notification, a workflow-journal `failed` entry, or, without a notification, an `Agent` call that ended with an error or the 60 s heuristic), `killed` (the notification, or you interrupted the call), `no ret` (completed with an absent or empty result), `idle` (no notification, running, no line for 5 min, nothing in flight — no tool the hook spool saw start and not finish, none the transcript shows unanswered); a finished agent without a notification is not waste, and a notification's `completed` outranks the journal", ["D2", "D2a", "D4", "D9"], "Structural evidence only: statuses, lengths, counts, timings", "≈ always"),
    metric!(agents_waste, "Agents & MCP", "Agents waste", "USD", "Σ `agent_waste` by reason over every subagent, and the agents classified", ["D2", "D2a", "D4", "D9"], "", "≈ always"),
    metric!(agents_cold_starts, "Agents & MCP", "Cold starts", "count", "Agents (forks excluded) whose first call wrote more cache than it read, and the cache-write dollars of those first calls", ["D2a", "D9"], "A cost of the design, not counted as waste", "≈ for the dollars"),
    metric!(agents_return_ratio, "Agents & MCP", "Return ratio", "ratio", "Σ `agent_returned` ÷ Σ agent output tokens: the share of what the agents wrote that came back", ["D2", "D2a"], "", "≈ always"),
    metric!(workflow_failed, "Agents & MCP", "Workflow failed", "count", "Agents of a workflow run with a `failed` journal entry, by phase, each with one cause from its last API-error line (`apiErrorStatus`, `error` token) and its call count", ["D2a"], "A 429 on the first call costs ≈$0: read it with the count, not the dollars", ""),
    metric!(workflow_failed_usd, "Agents & MCP", "Workflow failed $", "USD", "Σ `agent_cost` of the run's failed agents", ["D2a", "D9"], "", "≈ always"),
    metric!(workflow_waste_pct, "Agents & MCP", "Workflow waste", "%", "Σ `agent_waste` of the run's agents ÷ the run's priced cost", ["D2", "D2a", "D4", "D9"], "", "≈ always"),
    metric!(workflow_overhead, "Agents & MCP", "Workflow overhead", "ratio", "The run's priced cost ÷ the main thread's priced responses between the run's start and its end (or now)", ["D2", "D2a", "D9"], "A ratio, not a counterfactual: the main thread would not necessarily have done the work cheaper; `—` under $0.01 of main spend", "≈ always"),
    metric!(workflow_cold_start_pct, "Agents & MCP", "Workflow cold starts", "%", "Cache-write $ of the first call of the run's cold-started agents ÷ the run's priced cost", ["D2a", "D9"], "A cost of the design, not waste", "≈ always"),
    metric!(agent_tokens, "Agents & MCP", "Agent tokens", "tokens", "Deduplicated usage of the agent's own transcript: the last line of each `message.id` (subagent transcripts stream `output_tokens`), without a fork's replayed first message (the parent's launching response, billed in the parent)", ["D2a"], "", ""),
    metric!(mcp_rss, "Agents & MCP", "MCP memory", "bytes", "RSS of the MCP server process", ["D5"], "`cctop run` reads it every second; `cctop query` and the pane at most every 30 s, and keep the last figure while it moved by less than an eighth", ""),
    metric!(mcp_calls, "Agents & MCP", "MCP calls", "count", "Calls of tools named `mcp__<server>__*`", ["D2"], "", ""),
    metric!(agent_workflows, "Agents & MCP", "Workflow runs", "count", "`subagents/workflows/<run>/journal.jsonl`: agents launched, finished (`result`) and `failed` per run; the run's agents are scanned like the top-level ones", ["D2a"], "", ""),
    metric!(agent_depth, "Agents & MCP", "Spawn depth", "count", "Deepest `spawnDepth` among the agents (Claude Code caps it at 3)", ["D2a"], "", ""),
    metric!(teammates, "Agents & MCP", "Teammates", "list", "Members of `~/.claude/teams/<team>/config.json` when this session leads the team", ["D12"], "", ""),
    metric!(teammate_cost, "Agents & MCP", "Teammate cost", "USD", "The teammate's own `cost-state.totalCostUSD` plus its priced calls after that line; all of them priced while it has none; `—` with `no transcript` when its file is not found", ["D2c", "D11", "D9"], "Claude Code's own number once the teammate ended", "≈ while it runs or after its ledger's moment"),
    metric!(teammate_context, "Agents & MCP", "Teammate context", "tokens", "The teammate's current context: the input of its last API call, as Panel 1 computes the lead's", ["D2c"], "", ""),
    metric!(teammate_tokens, "Agents & MCP", "Teammate tokens", "tokens", "Deduplicated usage of the teammate's transcript (one figure per `message.id`), as the lead's Panel 2", ["D2c"], "", ""),
    metric!(teammate_turns, "Agents & MCP", "Teammate turns", "count", "Turns of the teammate's transcript, human / machine: a `<teammate-message>` starts a machine turn", ["D2c"], "", ""),
    metric!(teammate_state, "Agents & MCP", "Teammate state", "enum", "active (`isActive: true` in the team config) · recent (no config; a line in the last 5 min) · ended (its file ends with a `cost-state`, or `isActive: false`) · gone (no ledger, no config, no recent line) · missing (known from the config or a spawn, no transcript found)", ["D12", "D2c"], "No process mapping: liveness is Claude Code's flag or line recency", ""),
    metric!(teammate_waste, "Agents & MCP", "Teammate waste", "USD", "The cost of the teammate's current turn under one reason: `idle` (alive, no API call for 5 min, no tool call unanswered in its transcript) or `errored` (its last response was an API-error line and nothing followed for 60 s)", ["D2c", "D9"], "Structural evidence of its own transcript only; no inbox, no message body", "≈ always"),
    metric!(team_waste, "Agents & MCP", "Team waste", "USD", "Σ `teammate_waste` over the team", ["D2c", "D9"], "", "≈ always"),
    metric!(mcp_auth, "Agents & MCP", "MCP needs auth", "list", "`deferred_tools_delta.needsAuthMcpServers` / `failedMcpServers` from the transcript", ["D2"], "", ""),
    // -- Files
    metric!(file_touches, "Files", "Touches", "count", "Read / Edit / Write / MultiEdit / NotebookEdit calls per file path, plus Bash `cat` / `sed -n` / `head` / `tail` reads of it", ["D8"], "A read counts when its result arrives", ""),
    metric!(file_lines, "Files", "Lines ±", "lines", "Lines added and removed since the commit the folder was on when the session started (`git diff --numstat`, the session's files only); a file the session created and git does not track counts its lines", ["D7"], "Empty outside a git repository, for a file of another repository, for a file that was there before the session and is not in that commit, and where git shows no lines (a link, a binary file, `-diff`, a sparse checkout). What was not committed when the session started counts as its own", ""),
    metric!(uncommitted, "Files", "Uncommitted", "lines", "`git diff --numstat HEAD` (added, removed, files) and the last commit Claude Code summarised (`gitOperation.commit`) with the edits since it", ["D7", "D2"], "", ""),
    metric!(rewind_points, "Files", "Rewind points", "count", "`file-history-snapshot` lines in the current turn (checkpoints `/rewind` can restore) and the Bash writes of the turn no checkpoint covers; per file: the checkpoint version (`file-history-delta`, ⚠ at v8+), IDE edits (`edited_text_file`), stale markers (`staleRecovered`, `staleReadFileStateHint`), edit → re-read → edit churn", ["D2"], "", ""),
    metric!(file_rereads, "Files", "Re-reads", "count", "Whole-file reads (Read or a Bash reader) with no Edit/Write in between; ⚠ at ≥ 3", ["D8"], "Ranged reads (offset/limit) and `file_unchanged` results do not count; the counter resets when the file changed under the model (an IDE edit, a stale-read recovery) and at every context boundary", ""),
    // -- Advisor
    metric!(advice_saving, "Advisor", "Estimated saving", "USD|tokens|seconds", "What following the tip saves in each turn, once or in an hour, as every surface that names the tip says it: dollars at the price of the session's model, tokens where it has none or it is less than a cent, a time for what makes you wait, `avoids a hard stop`, or nothing. To start fresh: `cost_after_clear`'s saving per turn, nothing where the last turn would be less than 5 cents or a tenth cheaper. A cache that is written again (a rebuild, a pause, a model switch): once, what writing it costs; the re-read it replaces, under a tenth of that, is not taken off. A large result, an unused server, searching in the chat: its tokens × the session's median calls per turn, read from the cache. The first tokens of every request: a fifth of them. Less thinking: the share of the output that Claude Code's own effort index gives. A loop: its wake-ups in an hour × the context above a fresh one, only when its interval is known", ["D2", "D2a", "D3", "D4", "D9"], "Not the ranking key. It is about the next time, not about what is already spent: another paste, another run of agents or a search as long again would cost it", "≈ always"),
    // -- Coach (the four lights; the dashboard's tiles enlarge their figures)
    metric!(coach_context, "Coach", "Context light", "percent", "The context size as % of the exact window; ○ below 150k, ◐ from 150k (or ≥ 300k on a 1M window while a turn runs), ● inside the autocompact warn band (effective window − 13 000 − 20 000) or at ≥ 300k with a clean stop available", ["D1", "D3"], "Never a fixed 80 %: a deliberate 1M session sits amber", "≈ when the window is the model default"),
    metric!(coach_cache, "Coach", "Cache light", "minutes|tokens", "Minutes of cache left (`prompt_cache.expires_at`, else last call + observed TTL ≈), or the re-write size when cold; ◐ inside the countdown band (the last 5 min of a 1 h entry, 2 min of a 5 m one), ● when a reply now would save ≥ 50k", ["D1", "D3"], "", "≈ without the status-line shim"),
    metric!(coach_limits, "Coach", "Limits light", "percent", "The 5 h window used; ◐ when the exhaustion fit lands before the reset or ≥ 80 %, ● on a rate-limit or spend-limit error line; `—` without the status line", ["D3", "D1"], "", ""),
    metric!(coach_rework, "Coach", "Rework light", "state", "Open issues: consecutive failed calls of the turn (denials excluded), corrections (interrupts, rejected calls) in the last three turns, blocked calls; else the source edits since the last confirmed test run. The figure is a state word — `N open`, `N unchecked`, `ok`, or `—` before the session has called anything — never a `0` that means healthy and no data alike. ◐ after 10 min or 14 calls unverified, two fails, a PR without a review, an uncommitted tail; ● on a cascade, a denial streak, a correction streak, destructive git on a dirty tree, a commit without a check", ["D1", "D7"], "", ""),
    metric!(cost_after_clear, "Coach", "Cost after /clear", "USD", "The last turn again on a small context: what it cost (its own calls and its helpers), less the cache reads each of its calls saves when the turn starts at the prefix (at least 20k tokens) instead of the context it had, every call at the price of its own new length. Shown with a tip to start fresh, from $0.05 and a tenth of the turn", ["D2", "D9"], "A turn like the last one; the first turn after /clear also writes the cache", "≈ always"),
    // -- Overview (one verdict per chart; thresholds in src/verdict.rs THRESHOLDS)
    metric!(verdict_context, "Overview", "Context verdict", "level", "good / watch / act, the worst of: turns until autocompact (`ctx_turns_left`: watch ≤ 15, act ≤ 5 — trusted only after `ctx_growth_deltas`, 2 turn-to-turn steps since the last compaction), headroom below the autocompact threshold (`ctx_headroom`: act ≤ 20 000, Claude Code's own \"Context low\" band), the window's size (`ctx_size`: watch ≥ 300 000) and MCP tools per the `/context` capture (`ctx_mcp`: watch ≥ 25 000) — never above the coach's context light for the same state (a quiet light reads Good). A Good verdict offers \"/compact when you finish this task\" only within `ctx_compact_do` (30 turns) and says the window is nearly all conversation at `ctx_messages` (≥ 0.8). Good before the first API call; the chart's forecast follows the same trust rule", ["D2", "D3"], "The MCP share counts only while a capture of the current window exists", "when the threshold or the window is an estimate (turns_until_compaction, context_window)"),
    metric!(verdict_spend, "Overview", "Spend verdict", "level", "good / watch / act, the worst of: spend per minute over the last 15 minutes (`spend_rate`: watch ≥ $0.30, act ≥ $1.00), the share of a `--max-budget-usd` budget used (`spend_budget`: watch ≥ 0.75, act ≥ 0.90), the minutes until it halts at that rate (`spend_halt`: watch ≤ 60, act ≤ 15) and the account's spend limit used per the status line (`spend_limit`: watch ≥ 0.80). Names the last two jumps — from `spend_jump_from` (3) priced turns on, turns at ≥ 2× the median turn and ≥ $0.50, never the first (which writes the cache) — by what cost most in them: the agents launched (priced) or the located cache rebuilds (at the write price), else a costly turn; the Do follows the latest jump. The chart's line is the turns priced one by one (≈), the figure Claude Code's own count (`cost_combined`); past `spend_priced_gap` (2 %) apart, a readout names both", ["D2", "D2a", "D3", "D9", "D11"], "API-equivalent prices; a subscription is not billed per token", "always"),
    metric!(verdict_cost_per_turn, "Overview", "Cost-per-turn verdict", "level", "The last two priced turns' mean (a turn's own calls plus the agents it launched) against the median of the turns before them: watch at ≥ 2× and ≥ $0.50, act at ≥ 4× and ≥ $2.00 (`cost_turn_ratio`, `cost_turn_floor` — both must pass). The sentence names the cause: agents or located rebuilds when either is at least `cost_cause_share` (half) of the two turns' cost, else the context every turn re-sends. The figure is the median of every priced turn; an unpriced turn has no bar", ["D2", "D2a", "D9"], "Needs three priced turns; the `>200k` markers only with the status line's `exceeds_200k_tokens`", "always"),
    metric!(verdict_cache, "Overview", "Cache verdict", "level", "From the cache hit ratio (`cache_hit`: watch ≤ 0.80, act ≤ 0.50, the cost body's tones), from the second turn with an API call. Counts the located rebuilds (the request chain, Claude Code 2.1.302+) that a habit avoids — an MCP tool came or went (a built-in tool Claude Code loads on demand does not count), an earlier message changed, effort or model changed, the TTL expired — and the Do is the habit of the costliest; with none, replying within the TTL. A chart that shows only the latest turns says how many of them it shows. The countdown turns warn inside `cache_countdown_1h` (5 min) of a 1 h entry or `cache_countdown_5m` (2 min) of a 5 m one", ["D2", "D3"], "Rebuilds are located only on transcripts with request lines", "when the hit ratio comes from the transcript"),
    metric!(verdict_tool_calls, "Overview", "Tool-calls verdict", "level", "good / watch / act, the worst of: the failed share (denials excluded) of the last three turns' calls from `tools_failed_from` (6) calls (`tools_failed`: watch ≥ 0.15, act ≥ 0.30), hook time per turn from trace spans (`tools_hooks`: watch ≥ 500 ms, act ≥ 2 000 ms), the most re-read file's whole reads with no edit between (`tools_reread`: watch ≥ 3) and reads per edit from `tools_reads_from` (15) reads (`tools_reads_per_edit`: watch ≥ 3)", ["D2", "D8", "D10"], "Hook time needs OpenTelemetry trace spans", ""),
];

/// Look up a metric by id.
pub fn get(id: &str) -> Option<&'static Metric> {
    METRICS.iter().find(|m| m.id == id)
}

/// Markdown reference grouped by panel, as written to `docs/metrics.md`.
pub fn markdown() -> String {
    let mut out = String::from("# cctop metrics\n\nGenerated by `cctop metrics --md` from `src/metrics/registry.rs` — do not edit by hand.\n\nSources: D1 session registry · D2 transcript · D2a subagent transcripts · D2c teammate transcripts (`<projects>/<slug>/<sessionId>.jsonl` matched by `teamName`) · D3 status-line JSON (shim) · D4 hooks · D5 process tree · D7 git · D8 file tool inputs · D9 price table · D10 OpenTelemetry · D11 `cost-state` · D12 Claude Code's own configuration (`~/.claude.json`, settings, the process environment, `~/.claude/teams/<team>/config.json`) · D13 the pane marker (`~/.cctop/pane/<session>.json`: what the pane read of the engine).\n");
    for panel in PANELS {
        let ms: Vec<&Metric> = METRICS.iter().filter(|m| m.panel == *panel).collect();
        if ms.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {panel}\n\n| Metric | Unit | How it is computed | Sources | Caveats | Estimate |\n|---|---|---|---|---|---|\n"));
        for m in ms {
            out.push_str(&format!(
                "| **{}** <a id=\"{}\"></a> `{}` | {} | {} | {} | {} | {} |\n",
                m.name,
                m.id,
                m.id,
                m.unit,
                m.formula.replace('|', "\\|"),
                m.sources.join(" "),
                if m.caveats.is_empty() {
                    "—"
                } else {
                    m.caveats
                },
                if m.estimate_when.is_empty() {
                    "never"
                } else {
                    m.estimate_when
                },
            ));
        }
    }
    out
}

pub const README_START: &str = "<!-- metrics:start -->";
pub const README_END: &str = "<!-- metrics:end -->";

/// Replace the marked block in a README with the generated reference
/// (headings demoted one level so they nest under the README's section).
pub fn splice_readme(readme: &str) -> Option<String> {
    let start = readme.find(README_START)? + README_START.len();
    let end = readme.find(README_END)?;
    let body = markdown()
        .lines()
        .skip_while(|l| !l.starts_with("## "))
        .map(|l| {
            if l.starts_with("## ") {
                format!("#{l}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "{}\n{}\n{}",
        &readme[..start],
        body.trim_end(),
        &readme[end..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;

    #[test]
    fn ids_are_unique_snake_case_and_panels_known() {
        let mut seen = HashSet::new();
        for m in METRICS {
            assert!(seen.insert(m.id), "duplicate id {}", m.id);
            assert!(
                m.id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{} is not snake_case",
                m.id
            );
            assert!(
                PANELS.contains(&m.panel),
                "{} has unknown panel {}",
                m.id,
                m.panel
            );
            assert!(
                !m.formula.is_empty() && !m.sources.is_empty(),
                "{} incomplete",
                m.id
            );
        }
    }

    #[test]
    fn required_metrics_are_registered() {
        for id in [
            "cache_read",
            "cache_write",
            "fresh_input",
            "output",
            "thinking",
            "cache_hit_ratio",
            "cost",
            "burn_rate",
            "context_size",
            "context_velocity",
            "turns_until_compaction",
            "tool_calls",
            "tool_errors",
            "tool_p50",
            "tool_p95",
            "tokens_to_ctx",
            "hook_ms",
            "turn_duration",
        ] {
            assert!(get(id).is_some(), "{id} missing from registry");
        }
    }

    #[test]
    fn docs_metrics_md_is_up_to_date() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/metrics.md");
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            on_disk,
            markdown(),
            "docs/metrics.md is stale — run `cctop metrics --md > docs/metrics.md`"
        );
    }

    #[test]
    fn readme_block_is_up_to_date() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
        let readme = std::fs::read_to_string(&path).unwrap();
        let spliced = splice_readme(&readme).expect("README has metrics markers");
        assert_eq!(
            readme, spliced,
            "README metrics block is stale — run `cctop metrics --readme README.md`"
        );
    }

    #[test]
    fn splice_replaces_only_the_marked_block() {
        let r = "before\n<!-- metrics:start -->\nold\n<!-- metrics:end -->\nafter\n";
        let s = splice_readme(r).unwrap();
        assert!(s.starts_with("before\n<!-- metrics:start -->\n### Header"));
        assert!(s.ends_with("<!-- metrics:end -->\nafter\n"));
        assert!(!s.contains("\nold\n"));
        assert!(splice_readme("no markers").is_none());
    }

    /// #88: what a turn costs after /clear is an estimate with one entry,
    /// and the state's is the pure one's at the session's own prefix.
    #[test]
    fn the_estimate_has_a_metric() {
        let m = get("cost_after_clear").unwrap();
        assert_eq!((m.panel, m.unit), ("Coach", "USD"));
        assert_eq!(m.estimate_when, "≈ always");
        let s = crate::overview_page::tests_support::turns(14);
        let f = s.fresh_turn().unwrap();
        assert_eq!(f.turn, 14);
        assert!(f.worth_showing() && f.fresh < f.last, "{f:?}");
        assert!(s.fresh_context() >= 20_000);
        let none = crate::ui::State::new(crate::metrics::Pricing::bundled());
        assert_eq!(none.fresh_turn(), None);
    }
}
