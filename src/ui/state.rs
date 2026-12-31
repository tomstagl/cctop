//! Everything the panels read. Collectors fill it through [`State::apply`];
//! panels only read it, except for UI-local fields (focus, hidden, sort keys)
//! which key handlers mutate.

use std::path::{Path, PathBuf};

use crate::metrics::cost::Cost;
use crate::metrics::{Aggregate, CostTracker, Pricing};
use crate::tools;
use crate::transcript::Line;
use crate::ui::panel::PanelId;

/// How long a toast stays in the footer.
pub const TOAST_MS: i64 = 3_000;
/// How long a read of the ancestors' cost stands before the TUI checks
/// their transcripts again.
pub const LINEAGE_RECHECK_MS: i64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionStatus {
    Busy,
    Idle,
    #[default]
    Unknown,
}

/// Identity and liveness of the attached session, from the registry (live)
/// or the transcript (fixture).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionInfo {
    pub name: String,
    pub session_id: String,
    pub pid: Option<u32>,
    pub cwd: PathBuf,
    pub version: String,
    pub status: SessionStatus,
    /// When the registry's `status` last changed (epoch ms): the shown clock
    /// counts its steps from it (src/clock.rs).
    pub status_since_ms: Option<i64>,
    pub started_at_ms: Option<i64>,
    /// False once the pid is gone; values freeze and the header shows ENDED.
    pub alive: bool,
    /// The time of the last line read, once the session is not alive
    /// (`State::note_end`); when it was seen ended, for a transcript without
    /// a timed line. Epoch ms.
    pub ended_at_ms: Option<i64>,
    /// Rate-limit tier from `~/.claude.json` (`oauthAccount.userRateLimitTier`).
    pub tier: Option<String>,
    pub git_branch: Option<String>,
    pub git_dirty: bool,
    pub cpu_pct: Option<f32>,
    pub rss_bytes: Option<u64>,
    pub permission_mode: Option<String>,
    /// A PermissionRequest hook fired and no tool has completed since.
    pub permission_pending: bool,
    /// When the pending permission request was raised (epoch ms).
    pub permission_waiting_since_ms: Option<i64>,
    /// Hook events are arriving (cctop install ran), so waits are measured.
    pub hooks_installed: bool,
    pub permission_waits: usize,
    pub permission_wait_ms: i64,
    /// Permission prompts per tool name.
    pub permission_by_tool: std::collections::BTreeMap<String, usize>,
    /// Permission prompts per rule-shaped key (`Bash(gh api)`, `Edit`),
    /// with the rule Claude Code itself suggested, verbatim.
    pub permission_asks: std::collections::BTreeMap<String, PermissionAsk>,
    /// One record per measured permission wait; `decision` / `source` are
    /// joined from OpenTelemetry trace spans when they arrive.
    pub permission_records: Vec<PermissionRecord>,
    /// The last `Notification` hook: `(notification_type, epoch ms)` —
    /// `permission_prompt`, `idle_prompt`, `agent_needs_input`…; cleared by
    /// the next prompt or tool result.
    pub notification: Option<(String, i64)>,
    /// How the session started or resumed (`SessionStart.source`: startup,
    /// resume, clear, compact, fork).
    pub start_source: Option<String>,
    /// Claude Code's own cold-resume figures (`SessionStart` on a resume).
    pub resume: Option<ResumeInfo>,
    /// `Stop.background_tasks`: what is still running at turn end.
    pub background_tasks: Vec<BackgroundTask>,
    /// When the newest `Stop` hook gave that list (epoch ms).
    pub tasks_listed_at: Option<i64>,
    /// `Stop.session_crons` count.
    pub session_crons: usize,
    /// The last `Stop`'s assistant message ended with a question mark.
    pub last_stop_asked: Option<bool>,
    /// Hook `prompt_id` of the last event, to join with the transcript.
    pub hook_prompt_id: Option<String>,
    /// `SessionEnd.reason`, once it fired.
    pub end_reason: Option<String>,
}

/// A `PreModelSwitch` hook event.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSwitch {
    pub at_ms: i64,
    pub from: String,
    pub to: String,
    /// `command`, `picker`, `auto`…
    pub source: Option<String>,
    pub cache_warm: Option<bool>,
    pub context_tokens: Option<u64>,
    pub estimated_cache_write_usd: Option<f64>,
}

/// One permission-prompt shape and what Claude Code offered to allow.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionAsk {
    pub count: usize,
    /// `permission_suggestions[].rules[].ruleContent` as `Tool(content)`.
    pub rule: Option<String>,
}

/// One measured permission wait and, when traces exist, who decided it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionRecord {
    pub tool_use_id: String,
    /// The rule-shaped key (`Bash(gh api)`, `Edit`).
    pub key: String,
    pub wait_ms: i64,
    /// `accept` / `reject`, from the `blocked_on_user` span.
    pub decision: Option<String>,
    /// `user`, `config`, `classifier`, `hook`… verbatim from the span.
    pub source: Option<String>,
}

/// Whether a permission `source` is the person's own decision. Claude Code
/// 2.1.332 says `user_temporary` (allow once), `user_permanent` (always
/// allow, the click and later cache hits), `user_reject` or `user_abort`;
/// a bare `user` is kept for older builds.
pub fn is_person_source(source: &str) -> bool {
    source == "user" || source.starts_with("user_")
}

/// The display group of a permission `source`: `you`, `rule`, `classifier`,
/// `hook`; anything else (including an unknown value) is `other`.
pub fn decider_group(source: &str) -> &'static str {
    match source {
        s if is_person_source(s) => "you",
        "config" => "rule",
        "classifier" => "classifier",
        "hook" => "hook",
        _ => "other",
    }
}

/// A turn's hooks become an events row above this many milliseconds.
pub const HOOK_ROW_MS: u64 = 500;

/// Order the groups are shown in.
pub const DECIDER_GROUPS: [&str; 5] = ["you", "rule", "classifier", "hook", "other"];

/// The shape a permission prompt is keyed and stored by: the coach's
/// [`crate::tools::command_shape`] (argv0's name, a known tool's
/// subcommand, never an argument, an assignment or a piece of a
/// substitution). The spool stores it, so it never carries a value. The
/// shape of a shape is the shape itself.
pub fn command_shape(cmd: &str) -> String {
    crate::tools::command_shape(cmd)
}

/// The rule-shaped key of a permission prompt: `Bash(<command shape>)` for
/// Bash, else the tool name.
pub fn permission_key(tool: &str, command: Option<&str>) -> String {
    if tool != "Bash" {
        return tool.to_string();
    }
    let Some(cmd) = command else {
        return "Bash".to_string();
    };
    let shape = command_shape(cmd);
    if shape.is_empty() {
        "Bash".to_string()
    } else {
        format!("Bash({shape})")
    }
}

/// `SessionStart` on a resume or fork: what Claude Code expects the first
/// call to cost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResumeInfo {
    pub source: String,
    pub seconds_since_last_response: Option<u64>,
    pub context_tokens: Option<u64>,
    pub prompt_cache_likely_expired: Option<bool>,
    pub estimated_cache_write_usd: Option<f64>,
    pub at_ms: i64,
}

/// The clock the surfaces show, as `State::set_clock` settled it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownClock {
    /// The `now_ms` and `lines_seen` it was settled for.
    pub at: i64,
    pub seen: usize,
    /// The step it moves in and the moment its steps count from.
    pub step: i64,
    pub from: Option<i64>,
    /// The clock shown.
    pub shown: i64,
}

/// A background task Claude Code listed at turn end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackgroundTask {
    pub id: String,
    /// `shell`, `agent`, `workflow`…
    pub kind: String,
    pub status: String,
    pub description: String,
    /// When a `Stop` hook first listed it (epoch ms): the hook gives no start.
    pub since_ms: i64,
}

/// Rate-limit figures from the status line (shim), plus cctop's projection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Limits {
    pub five_hour_pct: f64,
    pub seven_day_pct: f64,
    pub five_hour_resets_at_ms: Option<i64>,
    pub seven_day_resets_at_ms: Option<i64>,
    /// Projected moment the 5 h limit hits 100 % at the current slope.
    pub exhaustion_ms: Option<i64>,
    /// Whether that moment falls in an hour you usually work (from the
    /// baseline's active hours); `None` without a baseline or projection.
    pub exhaustion_in_active_hours: Option<bool>,
}

impl SessionInfo {
    /// A live session from the registry.
    pub fn from_registry(s: &crate::registry::Session) -> SessionInfo {
        use crate::registry::Status;
        SessionInfo {
            name: s.name.clone(),
            session_id: s.session_id.clone(),
            pid: Some(s.pid),
            cwd: s.cwd.clone(),
            version: s.version.clone(),
            status: match s.status() {
                Status::Busy => SessionStatus::Busy,
                Status::Idle => SessionStatus::Idle,
                Status::Other => SessionStatus::Unknown,
            },
            status_since_ms: (s.status_updated_at > 0).then_some(s.status_updated_at as i64),
            started_at_ms: (s.started_at > 0).then_some(s.started_at as i64),
            alive: s.is_alive(),
            ..Default::default()
        }
    }

    /// Messaging socket path if the registry has one and it exists.
    pub fn socket_of(s: &crate::registry::Session) -> Option<std::path::PathBuf> {
        s.messaging_socket_path.clone().filter(|p| p.exists())
    }

    /// A transcript file with no live process behind it — ended, its clock
    /// frozen at the last line. `CCTOP_FIXTURE_LIVE=1` treats it as a live
    /// session on the real clock instead, for a transcript being appended to
    /// by `scripts/replay-session.py` (a recording, a demo).
    pub fn from_fixture(path: &std::path::Path) -> SessionInfo {
        SessionInfo {
            name: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            alive: std::env::var_os("CCTOP_FIXTURE_LIVE").is_some_and(|v| v == "1"),
            ..Default::default()
        }
    }

    /// A real transcript whose session the registry no longer lists (the id
    /// was rotated by `/clear`, or the process exited): ended, but keeping
    /// its id so the status and hook spools written under it still join,
    /// and named by the id's first eight characters. `cwd` and `version`
    /// come from the lines as they are applied.
    pub fn from_transcript(path: &std::path::Path) -> SessionInfo {
        let session_id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        SessionInfo {
            name: session_id.chars().take(8).collect(),
            session_id,
            alive: false,
            ..Default::default()
        }
    }

    /// Re-check liveness; on the first miss, stop the clock at `now_ms`
    /// until `State::note_end` puts it at the last line.
    pub fn refresh_alive(&mut self, now_ms: i64) {
        let Some(pid) = self.pid else {
            return;
        };
        let alive = crate::registry::pid_alive(pid);
        if self.alive && !alive {
            self.ended_at_ms = Some(now_ms);
        }
        self.alive = alive;
    }
}

/// Claude Code's own prompt-cache diagnosis, from the status line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CacheState {
    /// A `prompt_cache` block has been seen (the shim is installed and the
    /// Claude Code version writes it).
    pub from_shim: bool,
    pub warm: bool,
    pub ttl_ms: Option<i64>,
    /// Epoch ms when the entry expires, while warm.
    pub expires_at_ms: Option<i64>,
    pub recache_tokens_if_cold: u64,
    pub misses: u64,
    pub expected_rebuilds: u64,
    pub last_miss_cause: Option<String>,
    /// Every cause the shim listed for the last miss, in its order.
    pub last_miss_causes: Vec<String>,
    pub miss_causes: std::collections::BTreeMap<String, u64>,
    pub hit_ratio: Option<f64>,
    /// Tools the last miss added / removed, and the system prompt's change in
    /// characters, as Claude Code diagnosed them.
    pub last_miss_tools_added: Option<u64>,
    pub last_miss_tools_removed: Option<u64>,
    pub last_miss_system_delta: Option<i64>,
    /// When Claude Code recorded that miss (epoch ms), if it said.
    pub last_miss_at_ms: Option<i64>,
    pub requests: u64,
    pub cache_write_tokens: u64,
    pub miss_recache_tokens: u64,
    /// When the status file that carried this was written (epoch ms).
    pub sample_at_ms: i64,
}

/// Facts the status line carries beyond the numbers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusFacts {
    pub effort_level: Option<String>,
    pub thinking_enabled: Option<bool>,
    pub fast_mode: bool,
    pub exceeds_200k_tokens: bool,
    pub session_name: Option<String>,
    pub prompt_id: Option<String>,
    pub version: Option<String>,
    pub pr_number: Option<u64>,
    pub pr_review_state: Option<String>,
    pub spend_limit_pct: Option<f64>,
    /// `(used, limit)` in USD; follows the latest sample. Gateway accounts
    /// with an overage only.
    pub spend_limit_usd: Option<(f64, Option<f64>)>,
    pub spend_limit_period: Option<String>,
    pub spend_limit_resets_at_ms: Option<i64>,
    pub workspace: Option<crate::status::Workspace>,
    pub output_style: Option<String>,
    pub agent_name: Option<String>,
    pub remote_session_id: Option<String>,
    pub pr_url: Option<String>,
    pub pr_kind: Option<String>,
}

/// What the model waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitingKind {
    /// A permission dialog is open.
    Permission,
    /// An `AskUserQuestion` / `ExitPlanMode` call has no answer yet.
    Question,
    /// Claude Code notified (`idle_prompt`, `agent_needs_input`).
    Notification,
    /// The turn ended with a question mark and nothing came back.
    Asked,
    /// An MCP server's elicitation prompt is open (`State::elicitations`).
    Elicitation,
}

/// Elicitation prompts that were answered: how many, how long the person
/// took, and how each ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ElicitationWaits {
    pub count: usize,
    pub total_wait_ms: i64,
    pub accept: usize,
    pub decline: usize,
    pub cancel: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    pub kind: WaitingKind,
    pub since_ms: i64,
}

/// A cache countdown, clock-driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheClock {
    /// Milliseconds until the entry expires (0 when it already has).
    pub remaining_ms: i64,
    /// From the last API call + observed TTL rather than the shim.
    pub approx: bool,
}

/// The session's money as Panel 2, dashboard row 2, `cctop report` and
/// `cctop query` print it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostBreakdown {
    /// Combined (main + agents after the ledger) with `a` on; `current()`
    /// with it off.
    pub headline: Cost,
    /// Always the combined figure (`×N$` compares it with the combined
    /// 7-day baseline whatever `a` says).
    pub combined: Cost,
    /// Claude Code's `cost-state.totalCostUSD`, when one exists.
    pub ledger: Option<f64>,
    /// Priced after the ledger's moment: main responses, and the agents'
    /// calls when they are included; every priced part without a ledger.
    pub since: Option<Cost>,
    /// Every agent call priced — the whole session's agent spend, part of
    /// which the ledger already holds.
    pub agents: Option<Cost>,
    /// `agents ÷ combined`.
    pub agents_share: f64,
    /// Any agent has usage: the breakdown line is drawn.
    pub any_agents: bool,
    /// Tokens of agents on models the price table does not know: in no
    /// dollar figure above, named on the breakdown line instead.
    pub unpriced_agent_tokens: u64,
    /// The team's part (team PRD §4.1): Σ the teammates' own figures,
    /// `≈` while any works or is missing; `None` without a team.
    pub team: Option<Cost>,
    /// `team ÷ combined`.
    pub team_share: f64,
    /// Teammates with a transcript, of the members known.
    pub team_read: (usize, usize),
}

/// What the main transcript says about one subagent: its launch and its
/// task notification. Keyed by the agent id, which is also the
/// notification's `<task-id>`.
#[derive(Debug, Clone, Default)]
pub struct AgentLink {
    pub tool_use_id: Option<String>,
    pub launched_turn: Option<usize>,
    pub agent_type: Option<String>,
    pub resolved_model: Option<String>,
    /// An `Agent` result with this id was seen, so a placeholder row is
    /// justified while (or if ever) the transcript is missing.
    pub spawned: bool,
    pub notified: Option<crate::transcript::TaskNotification>,
    /// When it came first: the same one can be delivered again.
    pub notified_at: Option<i64>,
    /// Length of a synchronous result's content.
    pub sync_result_chars: Option<usize>,
}

/// Where [`State::context_capture`] read its table from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Transcript,
    Spool,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// A fresh attach (a switch, a rewind): the loop owes a collect before
    /// its next frame, not one interval later.
    pub collect_owed: bool,
    // -- collectors
    pub session: SessionInfo,
    /// Claude Code's prompt-cache diagnosis (shim).
    pub cache: CacheState,
    /// Main-thread requests paired with their responses; one located cause per cache miss.
    pub requests: crate::requests::RequestChain,
    pub status_facts: StatusFacts,
    /// The previous session in this directory, from `~/.claude.json`.
    pub previous_session: Option<crate::claude_home::PreviousSession>,
    /// Claude Code's own session analysis (`usage-data`), counts and
    /// verdicts only; live sessions of this machine, never a fixture.
    pub insights: Option<crate::insights::Insights>,
    /// The newest `usage-data` mtime applied, for the re-read on change.
    pub insights_mtime: Option<i64>,
    pub agg: Aggregate,
    pub cost: CostTracker,
    pub tools: tools::Stats,
    /// Subagents of this session, by id.
    pub agents: std::collections::BTreeMap<String, crate::agents::Agent>,
    /// The main transcript's side of each agent, by agent id: the launch
    /// (`Agent` result) and the task notification that ended it. Applied
    /// to `agents` whenever they are (re)loaded, so a placeholder or a
    /// notification is never lost to the watcher's next poll.
    pub agent_links: std::collections::BTreeMap<String, AgentLink>,
    /// A `Workflow` run's task notification, by run id (`wf_…`) when the
    /// launch was seen, else by its task id.
    pub workflow_notifications:
        std::collections::BTreeMap<String, crate::transcript::TaskNotification>,
    /// The line time of a run's latest notification, keyed as
    /// `workflow_notifications`: the run's terminal marker.
    pub workflow_notified_at: std::collections::BTreeMap<String, i64>,
    /// What a notification gave a final status: the task's id, and that of
    /// the call that started it.
    pub ended_tasks: std::collections::HashSet<String>,
    /// Workflow runs under `subagents/workflows/`, with their failures.
    pub workflow_journals: Vec<crate::agents::WorkflowJournal>,
    /// Workflow run records under `workflows/`: identifiers, times and each
    /// phase's pointer into the script.
    pub workflow_records: Vec<crate::workflow_runs::WorkflowRecord>,
    /// Members of this session's team, when it leads one.
    pub teammates: Vec<crate::agents::Teammate>,
    /// The team's own transcripts, read as sessions (team PRD): each
    /// member's aggregate, ledger and liveness. `None` for a session that
    /// leads no team.
    pub team: Option<crate::team::Team>,
    /// MCP servers Claude Code reported as needing auth, pending or failed
    /// (`deferred_tools_delta`).
    pub mcp_needs_auth: Vec<String>,
    pub mcp_failed: Vec<String>,
    /// The latest `--max-budget-usd` budget `(used, total, remaining)`, repeated
    /// by Claude Code every turn; `None` for a session without one.
    pub budget_usd: Option<(f64, f64, f64)>,
    /// Rate limits, when the status-line shim is installed.
    pub limits: Option<Limits>,
    /// `(epoch ms, 5 h used %)` samples for the exhaustion projection
    /// (`State::settle_pace`).
    pub limits_series_5h: Vec<(i64, f64)>,
    /// Other busy sessions in the registry (they share the rate limit).
    pub other_live_sessions: usize,
    /// Every other live session: `(name, busy, epoch ms its status last
    /// changed)`, for "idle since" on the Limits panel.
    pub other_sessions: Vec<(String, bool, i64)>,
    /// The registry entry of this session's pid once it carries another
    /// session id (`/clear` rewrites it under the running process); the
    /// loop re-attaches to it.
    pub rotated_to: Option<crate::registry::Session>,
    /// PreToolUse / PermissionRequest timestamps awaiting their PostToolUse.
    hook_pre: std::collections::HashMap<String, i64>,
    hook_perm: std::collections::HashMap<String, (i64, String)>,
    /// Open MCP elicitation prompts, per server, oldest first: the hook's
    /// `elicitation_id` (when it gave one) and when it was raised (epoch ms).
    /// An `ElicitationResult` closes the prompt with its id, else the
    /// server's oldest; `Stop` and `UserPromptSubmit` clear them all.
    pub elicitations:
        std::collections::BTreeMap<String, std::collections::VecDeque<(Option<String>, i64)>>,
    /// The completed prompts' accounting.
    pub elicitation_waits: ElicitationWaits,
    /// `ConfigChange` hooks: `(epoch ms, source)`, in arrival order. The
    /// first cache miss after each is marked (`mark_config_changes`).
    pub config_changes: Vec<(i64, String)>,
    /// The folder the session moved to (`CwdChanged`): git and file paths
    /// follow it; `session.cwd` (the project's identity) does not.
    pub cwd_now: Option<PathBuf>,
    /// Folders `DirectoryAdded` reported, merged into the status line's
    /// `workspace.added_dirs` (no folder twice).
    hook_dirs: Vec<String>,
    /// `PreSkillShellCommand` count per skill (`command_name`).
    pub skill_shell: std::collections::BTreeMap<String, u32>,
    /// `TeammateIdle` times by member name, for members not yet in the team.
    teammate_idle: std::collections::BTreeMap<String, i64>,
    /// MCP servers whose process disappeared since the last evaluation.
    pub mcp_exited: Vec<String>,
    /// Latest process-tree sample (live sessions only).
    pub procs: crate::procs::Snapshot,
    /// Background tasks from `~/.claude/tasks/session-<id8>/`.
    pub tasks: Vec<crate::tasks::Task>,
    pub files: crate::files::Files,
    pub files_sort: FileSort,
    pub files_ui: FilesUi,
    /// `git diff --numstat HEAD`: `(added, removed, files)` not committed.
    pub uncommitted: Option<(u64, u64, usize)>,
    /// Exact context figures from the status line (shim), when present.
    pub context_window_exact: Option<u64>,
    pub context_size_exact: Option<u64>,
    /// Autocompact threshold learned from an observed compaction, by model.
    pub learned_thresholds: std::collections::BTreeMap<String, u64>,
    /// Autocompact overrides from settings and the claude process environment.
    pub autocompact: crate::metrics::context::AutocompactConfig,
    /// The allowlisted variables of the claude process (`—` when absent).
    pub claude_env: std::collections::BTreeMap<String, String>,
    /// The claude process's `--autocompact` value, read with `claude_env`.
    pub autocompact_flag: Option<String>,
    /// `permissions.allow` from settings, as written.
    pub allow_rules: Vec<String>,
    /// What `~/.claude/history.jsonl` says about this session and project
    /// (slash commands and paste sizes only).
    pub history: crate::history::History,
    /// Model switches the hook spool reported (`PreModelSwitch`):
    /// `(epoch ms, from, to, source, cache warm, context tokens)`.
    pub model_switches: Vec<ModelSwitch>,
    /// Claude Code's own tips shown in the last ten startups (`tipsHistory`
    /// ids): the coach does not repeat what its host just said.
    pub tips_recent: std::collections::BTreeSet<String>,
    // -- ui
    /// Wall clock for the frame being rendered (epoch ms).
    pub now_ms: i64,
    /// `now_ms` is the clock even for a dead session (`CCTOP_FAKE_NOW`):
    /// renders of a fixture at a chosen moment.
    pub clock_override: bool,
    /// The clock `set_clock` settled (src/clock.rs). Read only while the
    /// `now_ms` and `lines_seen` it was settled for are unchanged, so a
    /// direct write to `now_ms`, or lines read since, read the exact clock
    /// until it is settled again.
    pub shown_clock: Option<ShownClock>,
    /// Footer replacement: message and the epoch ms it expires.
    pub toast: Option<(String, i64)>,
    /// Updates are buffered, not applied.
    pub paused: bool,
    /// Lines buffered while paused.
    pub paused_pending: usize,
    /// Transcript lines applied so far.
    pub lines_seen: usize,
    /// Newest transcript timestamp seen (epoch ms).
    pub last_line_at_ms: Option<i64>,
    /// Tokens panel: include subagent usage (toggled with `a`).
    pub tokens_include_agents: bool,
    /// The panel open full-screen (its digit), closed with Esc.
    pub open: Option<PanelId>,
    /// Console's open body, an index into `Dashboard::bodies` (`1`–`6`, `a`,
    /// `0`); `None` is events, the way home (`console_body()`).
    pub console_body: Option<usize>,
    /// Body 1 shows the charts behind the Overview page (`1` again); any other
    /// body key goes back to the page.
    pub console_detail: bool,
    /// Console's rule line expanded into the open body's key map (`?`).
    pub console_keys: bool,
    /// Rows the open body is scrolled down (body 1, the overview, is taller
    /// than the screen); reset when the body changes.
    pub console_offset: usize,
    /// The furthest `console_offset` the last frame allowed, written by the
    /// render so the keys can stop there.
    pub console_offset_max: std::cell::Cell<usize>,
    /// The session's transcript, for the lineage chain's cost.
    pub transcript: Option<std::path::PathBuf>,
    /// The ancestors' cost (PRD 4): the parent id it was read for, the
    /// cost (`None` when an ancestor is missing or unpriced) and the epoch ms
    /// it was read at. `chain_usd` adds this session's live cost to it.
    pub ancestors_usd: Option<(String, Option<f64>, i64)>,
    /// A view the open panel owns on top of itself (`Enter`: a ledger, a
    /// call's detail, an explanation), closed with Esc.
    pub overlay: Option<PanelId>,
    pub tools_ui: ToolsUi,
    pub events: crate::events::Log,
    pub events_ui: EventsUi,
    pub ledger_ui: crate::ui::ledger_view::LedgerUi,
    pub agents_ui: crate::ui::agents_view::AgentsUi,
    /// Times the agents view was opened this session (A48's `acted`).
    pub agents_view_opens: u64,
    /// Times the prefix or the sources inspector was opened (`i`, `m`): what
    /// A17 counts as acted on.
    pub inspector_opens: u64,
    /// The sources inspector shows its per-file list.
    pub sources_files: bool,
    /// Events `cctop install` would add to an old install (`hooks::EVENTS`
    /// without a `cctop hook` entry in settings). Empty when nothing is
    /// installed, when the install is current, and for a fixture.
    pub hooks_missing: Vec<&'static str>,
    /// The pane marker's `facts` (data rules, platform, screen reader, agent
    /// limits); `None` while no pane has written one for this session.
    pub pane_facts: Option<crate::pane::PaneFacts>,
    pub prefix: crate::prefix::Prefix,
    /// The pane's latest breakdown spool, raw: anchored and checked against
    /// compactions when read, since the transcript may lag it.
    pub context_spool: Option<crate::context_spool::SpoolCapture>,
    /// Which full-screen view the Context panel shows when it owns the overlay.
    pub context_view: ContextView,
    /// OpenTelemetry data for this session, when the receiver is running.
    pub otel: Option<crate::otel::SessionData>,
    /// The `hooks +…` events row already shown per turn number (time, text),
    /// so a later span replaces it instead of adding a second.
    pub hook_rows: std::collections::HashMap<usize, (i64, String)>,
    /// Colours and glyphs for this terminal.
    pub theme: crate::theme::Theme,
    /// Session picker overlay (`L`).
    pub picker: Option<crate::ui::picker::PickerUi>,
    /// Drafted question from `a` (panel id, text) awaiting Enter/S/Esc.
    pub ask: Option<(PanelId, String)>,
    /// The draft may go over the messaging socket (`S`): a question or a
    /// prompt-class action, never a settings snippet.
    pub ask_send_ok: bool,
    /// Dashboard or coach.
    pub view: View,
    pub coach_ui: CoachUi,
    /// The session's messaging socket, from the registry.
    pub messaging_socket: Option<std::path::PathBuf>,
    /// Your last-7-days medians, when computed.
    pub baseline: Option<crate::baseline::Baseline>,
    /// Advice from the Advisor engine: the slot occupant first, then the
    /// ranked queue.
    pub advice: Vec<crate::advisor::Advice>,
    pub advice_index: usize,
    /// Snoozes the panel asked for: `(rule, for the session)`; the app
    /// hands them to the engine.
    pub advice_snoozed: Vec<(&'static str, bool)>,
    /// The person pressed Enter on the occupant: the engine marks it acting.
    pub advice_acting: bool,
    /// What the engine says beside the list.
    pub advice_view: AdviceView,
    pub advisor_ui: AdvisorUi,
}

/// The Advisor panel's own state (#93).
#[derive(Debug, Clone, Default)]
pub struct AdvisorUi {
    /// `e`: every tip with its evidence, behind the page.
    pub list: bool,
    /// The first row on the screen, and how far it goes (what the last frame
    /// found).
    pub top: std::cell::Cell<usize>,
    pub top_max: std::cell::Cell<usize>,
    /// The next frame starts at the selected tip.
    pub jump: std::cell::Cell<bool>,
}

/// The engine's state beside the advice list, for the panel and the query.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdviceView {
    pub session_mode: Option<crate::advisor::SessionMode>,
    /// `advice[0]` is the slot occupant (not merely the top of the queue).
    pub has_occupant: bool,
    /// The arm of the session that shows no tip (`--coach off`).
    pub is_off: bool,
    pub acting: bool,
    /// What promotes the queued nudge (`next prompt`, `when the slot frees`).
    pub next_condition: Option<&'static str>,
    pub snoozed: Vec<(&'static str, Option<usize>)>,
    pub suppressed: Vec<(&'static str, String)>,
    pub recent: Vec<crate::advisor::Lifecycle>,
}

/// Which full-screen composition the TUI shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Dashboard,
    Coach,
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            View::Dashboard => "dashboard",
            View::Coach => "coach",
        }
    }
    pub fn parse(s: &str) -> Option<View> {
        match s {
            "dashboard" => Some(View::Dashboard),
            "coach" => Some(View::Coach),
            _ => None,
        }
    }
}

/// The coach view's own state (peek, detail, overlays, units).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoachUi {
    /// `n` / `N`: which ranked nudge the slot shows (0 = the occupant).
    pub peek: usize,
    /// `1`–`4`: a light's three-line detail in the slot area.
    pub light: Option<usize>,
    /// `e`: the explain overlay.
    pub why: bool,
    /// `l`: the lifecycle log overlay.
    pub lifecycle: bool,
    /// `$`: rate-limit units instead of dollars on the context light.
    pub limit_units: bool,
    /// The card with the lights, behind the page (#88).
    pub card: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContextView {
    #[default]
    Ledger,
    Prefix,
    /// What is in the window and what put it there (`m`).
    Sources,
}

#[derive(Debug, Clone, Default)]
pub struct EventsUi {
    /// Index of the bottom-most visible event in the overlay; `None` follows the tail.
    pub scroll: Option<usize>,
    pub search: Option<String>,
    pub editing: bool,
    /// `e`: every event, behind the page (#92).
    pub log: bool,
    /// The page's first row on the screen, and how far it goes (what the last
    /// frame found).
    pub top: usize,
    pub top_max: std::cell::Cell<usize>,
}

impl EventsUi {
    /// Move `scroll` to the next (or previous) event matching the search.
    pub fn jump_to_match(&mut self, log: &crate::events::Log, forward: bool) {
        let Some(q) = self.search.as_deref().map(str::to_lowercase) else {
            return;
        };
        if q.is_empty() {
            return;
        }
        let n = log.len();
        let cur = self.scroll.unwrap_or(n.saturating_sub(1));
        let matches = |i: usize| {
            log.iter()
                .nth(i)
                .is_some_and(|e| e.text.to_lowercase().contains(&q))
        };
        let found = if forward {
            (cur + 1..n)
                .chain(0..=cur.min(n.saturating_sub(1)))
                .find(|&i| matches(i))
        } else {
            (0..cur).rev().chain((cur..n).rev()).find(|&i| matches(i))
        };
        if let Some(i) = found {
            self.scroll = Some(i);
        }
    }
}

/// The Files panel: its page (#91), or every file behind it.
#[derive(Debug, Clone, Default)]
pub struct FilesUi {
    /// `e`: the table of every file.
    pub every: bool,
    /// The table's first row on the screen, and how far it goes (what the
    /// last frame found).
    pub top: usize,
    pub top_max: std::cell::Cell<usize>,
}

/// Sort order of the Files panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileSort {
    #[default]
    LastTouch,
    Touches,
    Lines,
    Name,
    /// What the file's reads occupy in the window now.
    Tokens,
}

impl FileSort {
    pub fn next(self) -> FileSort {
        match self {
            FileSort::LastTouch => FileSort::Touches,
            FileSort::Touches => FileSort::Lines,
            FileSort::Lines => FileSort::Name,
            FileSort::Name => FileSort::Tokens,
            FileSort::Tokens => FileSort::LastTouch,
        }
    }
}

/// Sort column of the Tools table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolSort {
    #[default]
    Calls,
    Errors,
    P50,
    P95,
    Last,
    Tokens,
    Name,
}

impl ToolSort {
    pub fn next(self) -> ToolSort {
        use ToolSort::*;
        match self {
            Calls => Errors,
            Errors => P50,
            P50 => P95,
            P95 => Last,
            Last => Tokens,
            Tokens => Name,
            Name => Calls,
        }
    }
    pub fn label(self) -> &'static str {
        use ToolSort::*;
        match self {
            Calls => "N",
            Errors => "ERR",
            P50 => "p50",
            P95 => "p95",
            Last => "LAST",
            Tokens => "TOKENS→CTX",
            Name => "TOOL",
        }
    }
}

/// The Tools panel: its page (#89), or the table of every tool behind it.
#[derive(Debug, Clone, Default)]
pub struct ToolsUi {
    /// `e`: the table.
    pub table: bool,
    pub sort: ToolSort,
    pub ascending: bool,
    /// Substring filter on the tool name; `Some` while active.
    pub filter: Option<String>,
    /// The filter box is taking keystrokes.
    pub editing: bool,
    /// Selected row in the (sorted, filtered) table.
    pub selected: usize,
}

fn merge_dirs(facts: &mut StatusFacts, dirs: &[String]) {
    if dirs.is_empty() {
        return;
    }
    let w = facts.workspace.get_or_insert_with(Default::default);
    for d in dirs {
        if !w.added_dirs.iter().any(|x| x.trim_end_matches('/') == d) {
            w.added_dirs.push(d.clone());
        }
    }
}

/// The last path segment, whichever separator the host uses (`\` on
/// Windows); `None` for an empty path.
fn last_segment(path: &str) -> Option<&str> {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
}

impl State {
    pub fn new(pricing: Pricing) -> State {
        State {
            cost: CostTracker::new(pricing),
            tokens_include_agents: true,
            ..Default::default()
        }
    }

    /// Fold one hook event into timings, permission waits and events.
    pub fn apply_hook(&mut self, ev: &crate::hooks::HookEvent) {
        use crate::events::Kind;
        self.session.hooks_installed = true;
        let at = ev.at;
        let id = ev.tool_use_id.clone().unwrap_or_default();
        let p = &ev.payload;
        let pstr = |k: &str| p.get(k).and_then(|v| v.as_str()).map(str::to_string);
        if let Some(mode) = pstr("permission_mode") {
            self.session.permission_mode = Some(mode);
        }
        if let Some(level) = p
            .get("effort")
            .and_then(|e| e.get("level"))
            .and_then(|v| v.as_str())
        {
            self.status_facts.effort_level = Some(level.to_string());
        }
        if let Some(pid) = pstr("prompt_id") {
            self.session.hook_prompt_id = Some(pid);
        }
        // A subagent's event is the agent's, not the session's.
        if let Some(agent_id) = pstr("agent_id").filter(|a| !a.is_empty()) {
            if !matches!(
                ev.event.as_str(),
                "SubagentStart" | "SubagentStop" | "TeammateIdle"
            ) {
                let agent = self.agents.entry(agent_id.clone()).or_insert_with(|| {
                    crate::agents::Agent::new(
                        &agent_id,
                        crate::agents::Meta {
                            agent_type: pstr("agent_type").unwrap_or_default(),
                            ..Default::default()
                        },
                    )
                });
                agent.note_hook(&ev.event, p.get("duration_ms").and_then(|v| v.as_u64()), at);
                self.link_agent(&agent_id);
                return;
            }
        }
        match ev.event.as_str() {
            "PreToolUse" => {
                if !id.is_empty() {
                    self.hook_pre.insert(id, at);
                }
            }
            "PermissionRequest" => {
                *self
                    .session
                    .permission_by_tool
                    .entry(ev.tool_name.clone().unwrap_or_else(|| "tool".into()))
                    .or_default() += 1;
                let key = permission_key(
                    ev.tool_name.as_deref().unwrap_or("tool"),
                    p.get("command").and_then(|v| v.as_str()),
                );
                let suggested = p
                    .get("permission_suggestions")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter(|s| s.get("type").and_then(|t| t.as_str()) == Some("addRules"))
                    .filter_map(|s| s.get("rules").and_then(|r| r.as_array()))
                    .flatten()
                    .find_map(|r| {
                        let tool = r.get("toolName").and_then(|t| t.as_str())?;
                        let content = r.get("ruleContent").and_then(|c| c.as_str());
                        Some(match content {
                            Some(c) if !c.is_empty() => format!("{tool}({c})"),
                            _ => tool.to_string(),
                        })
                    });
                let ask = self.session.permission_asks.entry(key.clone()).or_default();
                ask.count += 1;
                if suggested.is_some() {
                    ask.rule = suggested;
                }
                self.session.permission_pending = true;
                self.session.permission_waiting_since_ms = Some(at);
                if !id.is_empty() {
                    self.hook_perm.insert(id.clone(), (at, key.clone()));
                }
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Perm,
                    text: format!(
                        "{} asks permission",
                        ev.tool_name.as_deref().unwrap_or("tool")
                    ),
                });
            }
            "PostToolUse" | "PostToolUseFailure" => {
                self.session.permission_pending = false;
                self.session.permission_waiting_since_ms = None;
                self.session.notification = None;
                let name = self.tools.get(&id).map(|c| c.name.clone());
                // Exact timing first, so the permission wait below subtracts
                // the tool's real median rather than the transcript's guess.
                // `duration_ms` (2.1.26x) is the tool's own run time, without
                // the permission wait or the hooks; the PreToolUse gap is
                // the fallback.
                let start = self.hook_pre.remove(&id);
                if let Some(d) = p.get("duration_ms").and_then(|v| v.as_i64()) {
                    self.tools.set_exact_duration(&id, at - d, at);
                } else if let Some(start) = start {
                    self.tools.set_exact_duration(&id, start, at);
                }
                if let Some((perm_at, key)) = self.hook_perm.remove(&id) {
                    // ≈ wait: the tool's own median duration is subtracted.
                    let median = name
                        .as_deref()
                        .and_then(|n| self.tools.by_name().get(n).and_then(|t| t.p50_ms))
                        .unwrap_or(0) as i64;
                    let wait = (at - perm_at - median).max(0);
                    self.session.permission_waits += 1;
                    self.session.permission_wait_ms += wait;
                    self.session.permission_records.push(PermissionRecord {
                        tool_use_id: id.clone(),
                        key,
                        wait_ms: wait,
                        decision: None,
                        source: None,
                    });
                    // A record landing after the last batch joins now.
                    if let Some(o) = self.otel.take() {
                        self.join_permission_spans(&o);
                        self.otel = Some(o);
                    }
                    self.events.push(crate::events::Event {
                        at,
                        kind: Kind::Perm,
                        text: format!(
                            "{} allowed after ≈{}",
                            name.clone().unwrap_or_else(|| "tool".into()),
                            crate::ui::fmt::duration_ms(wait)
                        ),
                    });
                }
                if ev.event == "PostToolUseFailure" {
                    let interrupted = p
                        .get("is_interrupt")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let error = pstr("error").map(|e| crate::ui::fmt::clip(&e, 60));
                    let text = match (interrupted, error) {
                        (true, _) => {
                            format!("{} interrupted", name.unwrap_or_else(|| "tool".into()))
                        }
                        (false, Some(e)) => {
                            format!("{} failed: {e}", name.unwrap_or_else(|| "tool".into()))
                        }
                        (false, None) => {
                            format!("{} failed", name.unwrap_or_else(|| "tool".into()))
                        }
                    };
                    self.events.push(crate::events::Event {
                        at,
                        kind: Kind::Api,
                        text,
                    });
                }
            }
            "PermissionDenied" => self.events.push(crate::events::Event {
                at,
                kind: Kind::Perm,
                text: format!(
                    "{} denied{}",
                    ev.tool_name.as_deref().unwrap_or("tool"),
                    pstr("reason")
                        .map(|r| format!(": {}", crate::ui::fmt::clip(&r, 60)))
                        .unwrap_or_default()
                ),
            }),
            "PreCompact" => {
                let size = self.context().size;
                // A /compact can come at any size: only Claude Code's own
                // compaction says where its threshold is.
                if pstr("trigger").as_deref() == Some("auto") {
                    // The latest one: the window can change mid-session (a
                    // resumed session back on 400K, `/autocompact`).
                    if let Some(m) = self.model().map(str::to_string) {
                        self.learned_thresholds.insert(m, size);
                    }
                }
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Compact,
                    text: format!("compacting at {}", crate::ui::fmt::tokens(size)),
                });
            }
            "SubagentStart" | "SubagentStop" => self.events.push(crate::events::Event {
                at,
                kind: Kind::Agent,
                text: ev.event.trim_start_matches("Subagent").to_lowercase(),
            }),
            // A Notification raised by a plugin's `$.ui.notify` (cctop's own
            // opt-in pane notifications included) carries `plugin_notification`;
            // it says nothing of Claude Code waiting on the person.
            "Notification" if p.get("plugin_notification").is_some_and(|v| !v.is_null()) => {}
            "Notification" => {
                let kind = pstr("notification_type").unwrap_or_else(|| "notification".into());
                let msg = ev
                    .payload
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or(kind.as_str())
                    .to_string();
                if kind == "permission_prompt" && !self.session.permission_pending {
                    // Auto mode never raises PermissionRequest; the notification
                    // is the only sign the model is waiting on a dialog.
                    self.session.permission_pending = true;
                    self.session.permission_waiting_since_ms = Some(at);
                }
                self.session.notification = Some((kind, at));
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Note,
                    text: crate::ui::fmt::clip(&msg, 80),
                });
            }
            "Elicitation" => {
                let server = pstr("mcp_server_name").unwrap_or_else(|| "unknown".into());
                self.elicitations
                    .entry(server.clone())
                    .or_default()
                    .push_back((pstr("elicitation_id"), at));
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: format!("MCP {server} asks"),
                });
            }
            "ElicitationResult" => {
                let server = pstr("mcp_server_name").unwrap_or_else(|| "unknown".into());
                let action = pstr("action").unwrap_or_default();
                // The prompt with the result's id; without one (or with an id
                // no open prompt has), the server's oldest.
                let id = pstr("elicitation_id");
                let opened = self.elicitations.get_mut(&server).and_then(|q| {
                    let i = id
                        .as_ref()
                        .and_then(|id| q.iter().position(|(e, _)| e.as_ref() == Some(id)))
                        .unwrap_or(0);
                    q.remove(i).map(|(_, at)| at)
                });
                if self.elicitations.get(&server).is_some_and(|q| q.is_empty()) {
                    self.elicitations.remove(&server);
                }
                // A result with nothing open (an unseen or already-cleared
                // prompt) is not a completed wait.
                if let Some(opened) = opened {
                    let w = &mut self.elicitation_waits;
                    w.count += 1;
                    w.total_wait_ms += (at - opened).max(0);
                    match action.as_str() {
                        "accept" => w.accept += 1,
                        "decline" => w.decline += 1,
                        "cancel" => w.cancel += 1,
                        _ => {}
                    }
                }
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: format!(
                        "MCP {server} {}",
                        if action.is_empty() {
                            "answered"
                        } else {
                            action.as_str()
                        }
                    ),
                });
            }
            "UserPromptSubmit" => {
                self.elicitations.clear();
                self.session.notification = None;
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: ev.event.clone(),
                })
            }
            "SessionStart" => {
                let source = pstr("source").unwrap_or_else(|| "startup".into());
                self.session.start_source = Some(source.clone());
                let n = |k: &str| p.get(k).and_then(|v| v.as_u64());
                if p.get("context_tokens").is_some()
                    || p.get("seconds_since_last_response").is_some()
                {
                    self.session.resume = Some(ResumeInfo {
                        source: source.clone(),
                        seconds_since_last_response: n("seconds_since_last_response"),
                        context_tokens: n("context_tokens"),
                        prompt_cache_likely_expired: p
                            .get("prompt_cache_likely_expired")
                            .and_then(|v| v.as_bool()),
                        estimated_cache_write_usd: p
                            .get("estimated_cache_write_usd")
                            .and_then(|v| v.as_f64()),
                        at_ms: at,
                    });
                }
                use crate::metrics::usage::BoundaryKind;
                match source.as_str() {
                    "resume" => self.agg.push_boundary(BoundaryKind::Resume, at),
                    "fork" => self.agg.push_boundary(BoundaryKind::Fork, at),
                    "compact" => self.agg.push_boundary(BoundaryKind::Compact, at),
                    _ => {}
                }
                if source != "startup" {
                    self.files.boundary();
                }
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: format!("SessionStart {source}"),
                });
            }
            "Stop" => {
                self.elicitations.clear();
                // One that says nothing of tasks leaves the last list as it is.
                let listed = p.get("background_tasks").and_then(|v| v.as_array());
                if let Some(a) = listed {
                    self.session.tasks_listed_at = Some(at);
                    let before = std::mem::take(&mut self.session.background_tasks);
                    let since = |id: &str| {
                        let known = before.iter().find(|b| !id.is_empty() && b.id == id);
                        known.map_or(at, |b| b.since_ms)
                    };
                    self.session.background_tasks = a
                        .iter()
                        .map(|t| BackgroundTask {
                            since_ms: since(t.get("id").and_then(|v| v.as_str()).unwrap_or("")),
                            id: t
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            kind: t
                                .get("type")
                                .and_then(|v| v.as_str())
                                .unwrap_or("task")
                                .to_string(),
                            status: t
                                .get("status")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            description: crate::ui::fmt::clip(
                                t.get("description")
                                    .or_else(|| t.get("command"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(""),
                                60,
                            ),
                        })
                        .collect();
                }
                self.session.session_crons = p
                    .get("session_crons")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                self.session.last_stop_asked = p
                    .get("last_assistant_message_ends_with_question")
                    .and_then(|v| v.as_bool());
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: if self.session.background_tasks.is_empty() {
                        "Stop".into()
                    } else {
                        format!("Stop · {} background", self.session.background_tasks.len())
                    },
                })
            }
            "StopFailure" => self.events.push(crate::events::Event {
                at,
                kind: Kind::Api,
                text: format!(
                    "turn died: {}",
                    pstr("error")
                        .map(|e| crate::ui::fmt::clip(&e, 60))
                        .unwrap_or_else(|| "error".into())
                ),
            }),
            "SessionEnd" => {
                self.session.end_reason = pstr("reason");
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: format!(
                        "SessionEnd{}",
                        self.session
                            .end_reason
                            .as_deref()
                            .map(|r| format!(" ({r})"))
                            .unwrap_or_default()
                    ),
                })
            }
            "PostCompact" => self.events.push(crate::events::Event {
                at,
                kind: Kind::Compact,
                text: "compaction done (hook)".into(),
            }),
            "PreModelSwitch" | "PostModelSwitch" => {
                let from = pstr("from_model").unwrap_or_default();
                let to = pstr("to_model").unwrap_or_default();
                let warm = p.get("prompt_cache_warm").and_then(|v| v.as_bool());
                let usd = p.get("estimated_cache_write_usd").and_then(|v| v.as_f64());
                if ev.event == "PreModelSwitch" {
                    self.model_switches.push(ModelSwitch {
                        at_ms: at,
                        from: from.clone(),
                        to: to.clone(),
                        source: pstr("source"),
                        cache_warm: warm,
                        context_tokens: p.get("context_tokens").and_then(|v| v.as_u64()),
                        estimated_cache_write_usd: usd,
                    });
                }
                let mut text = format!(
                    "{} {from} → {to}",
                    if ev.event == "PreModelSwitch" {
                        "model switch"
                    } else {
                        "model switched"
                    }
                );
                if warm == Some(true) {
                    text.push_str(" · cache warm");
                }
                if let Some(u) = usd {
                    text.push_str(&format!(" · re-write ≈{}", crate::ui::fmt::usd(u)));
                }
                self.events.push(crate::events::Event {
                    at,
                    // A warm-cache switch re-writes the context: a priced moment.
                    kind: if warm == Some(true) {
                        Kind::Cost
                    } else {
                        Kind::Api
                    },
                    text,
                });
            }
            "TaskCreated"
            | "TaskCompleted"
            | "InstructionsLoaded"
            | "UserPromptExpansion"
            | "PostToolBatch" => self.events.push(crate::events::Event {
                at,
                kind: Kind::Hook,
                text: match ev.event.as_str() {
                    "InstructionsLoaded" => format!(
                        "instructions loaded{}",
                        pstr("memory_type")
                            .map(|m| format!(" ({m})"))
                            .unwrap_or_default()
                    ),
                    "UserPromptExpansion" => format!(
                        "skill expanded{}",
                        pstr("command_name")
                            .map(|c| format!(" {c}"))
                            .unwrap_or_default()
                    ),
                    other => other.to_string(),
                },
            }),
            "ConfigChange" => {
                let source = pstr("source").unwrap_or_else(|| "settings".into());
                let file = pstr("file_path")
                    .as_deref()
                    .and_then(last_segment)
                    .map(str::to_string)
                    .unwrap_or_else(|| "settings".into());
                let text = format!("settings changed · {file} ({source})");
                self.config_changes.push((at, source));
                self.mark_config_changes();
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text,
                });
            }
            "CwdChanged" => {
                if let Some(new) = pstr("new_cwd").filter(|c| !c.is_empty()) {
                    let new = PathBuf::from(&new);
                    self.files.move_cwd(&new);
                    self.cwd_now = Some(new);
                }
                let name = |k: &str| {
                    pstr(k)
                        .as_deref()
                        .and_then(last_segment)
                        .map(str::to_string)
                };
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: match (name("old_cwd"), name("new_cwd")) {
                        (Some(a), Some(b)) => format!("cwd {a} → {b}"),
                        (None, Some(b)) => format!("cwd → {b}"),
                        _ => "cwd changed".into(),
                    },
                });
            }
            "DirectoryAdded" => {
                let dir = pstr("directory").unwrap_or_default();
                let dir = dir.trim_end_matches('/').to_string();
                if !dir.is_empty() && !self.hook_dirs.contains(&dir) {
                    self.hook_dirs.push(dir.clone());
                    self.merge_hook_dirs();
                }
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: format!("dir added · {}", last_segment(&dir).unwrap_or(&dir)),
                });
            }
            "TeammateIdle" => {
                if let Some(name) = pstr("teammate_name") {
                    if let Some(t) = self.team.as_mut() {
                        t.note_idle(&name, at);
                    }
                    self.teammate_idle.insert(name.clone(), at);
                    self.events.push(crate::events::Event {
                        at,
                        kind: Kind::Agent,
                        text: format!("{name} idle"),
                    });
                }
            }
            "PreSkillShellCommand" => {
                let skill = pstr("command_name").unwrap_or_else(|| "skill".into());
                *self.skill_shell.entry(skill.clone()).or_default() += 1;
                let cmd = p
                    .get("tool_input")
                    .and_then(|i| i.get("command"))
                    .and_then(|c| c.as_str())
                    .unwrap_or("");
                self.events.push(crate::events::Event {
                    at,
                    kind: Kind::Hook,
                    text: if cmd.is_empty() {
                        format!("skill shell: {skill}")
                    } else {
                        format!("skill shell: {skill} · {}", crate::ui::fmt::clip(cmd, 60))
                    },
                });
            }
            _ => {}
        }
    }

    /// Re-apply the `TeammateIdle` hooks to a team that was (re)loaded or
    /// grew a member after they arrived.
    pub fn sync_teammate_idle(&mut self) {
        if let Some(t) = self.team.as_mut() {
            for (name, at) in &self.teammate_idle {
                t.note_idle(name, *at);
            }
        }
    }

    /// The folder git and file paths are read in: where the session moved
    /// to, else where it started.
    pub fn work_dir(&self) -> &Path {
        self.cwd_now.as_deref().unwrap_or(&self.session.cwd)
    }

    /// Folders added to the session: the status line's `added_dirs` and the
    /// `DirectoryAdded` hooks, each folder once.
    pub fn added_dirs_count(&self) -> usize {
        // The hook's folders are merged into the workspace on arrival.
        self.status_facts
            .workspace
            .as_ref()
            .map_or(0, |w| w.added_dirs.len())
    }

    /// Fold the hook's folders into `workspace.added_dirs`, which every
    /// surface already reads. A folder both sources name stays one.
    fn merge_hook_dirs(&mut self) {
        merge_dirs(&mut self.status_facts, &self.hook_dirs);
    }

    /// Mark the first cache miss after each `ConfigChange` and before the
    /// next: both the located and the named record of that request. Derived
    /// from the two collectors' data each time, so the order they arrive in
    /// does not matter.
    pub fn mark_config_changes(&mut self) {
        if self.config_changes.is_empty() {
            return;
        }
        let parse = crate::metrics::cost::parse_ts_ms;
        let mut windows: Vec<(i64, i64, String)> = Vec::new();
        let mut sorted = self.config_changes.clone();
        sorted.sort_by_key(|c| c.0);
        for (i, (at, src)) in sorted.iter().enumerate() {
            let end = sorted.get(i + 1).map_or(i64::MAX, |n| n.0);
            windows.push((*at, end, src.clone()));
        }
        // The first request (hit or miss) after each change; it is marked
        // only if it missed, and not for an expired TTL.
        let first_request = |start: i64, end: i64| -> Option<&String> {
            self.requests
                .responses()
                .iter()
                .filter_map(|(id, at)| Some((at.as_deref().and_then(parse)?, id)))
                .filter(|(t, _)| *t > start && *t < end)
                .min_by_key(|(t, _)| *t)
                .map(|(_, id)| id)
        };
        let marks: Vec<(String, String)> = windows
            .iter()
            .filter_map(|(start, end, src)| {
                let id = first_request(*start, *end)?;
                let located = self.requests.miss_for(id);
                let named = self.agg.cache_misses.iter().any(|m| m.message_id == *id);
                if located.is_none() && !named {
                    return None;
                }
                if located.is_some_and(|m| {
                    matches!(m.cause, crate::requests::LocatedCause::Expired { .. })
                }) {
                    return None;
                }
                Some((id.clone(), src.clone()))
            })
            .collect();
        for m in self.requests.misses_mut() {
            m.after_config_change = marks
                .iter()
                .find(|(id, _)| *id == m.message_id)
                .map(|(_, s)| s.clone());
        }
        for m in &mut self.agg.cache_misses {
            m.after_config_change = marks
                .iter()
                .find(|(id, _)| *id == m.message_id)
                .map(|(_, s)| s.clone());
        }
    }

    /// Take the receiver's data for this session: exact tool durations by
    /// tool_use_id, per-tool duration samples, TTFT.
    pub fn apply_otel(&mut self, data: &crate::otel::SessionData) {
        for t in &data.tool_results {
            if let (Some(id), Some(d)) = (&t.tool_use_id, t.duration_ms) {
                if let Some(c) = self.tools.get(id) {
                    let start = c.started_at.unwrap_or(t.at_ms - d as i64);
                    self.tools.set_exact_duration(id, start, start + d as i64);
                }
            }
        }
        self.tools.otel_durations = data.durations_by_tool();
        self.join_permission_spans(data);
        self.otel = Some(data.clone());
        self.sync_hook_rows();
    }

    /// Hook time per turn and event, from `claude_code.hook` spans. A span
    /// belongs to the turn whose start (the user line's timestamp) is the
    /// latest one not after the span's start; spans before the first turn
    /// are not assigned. A `UserPromptSubmit` span runs around its prompt's
    /// line, often starting just before it, so it goes to the turn whose
    /// start is nearest, never to the one before. Returns `(turn number, by_event ms, last span end ms)`.
    pub fn hook_ms_by_turn(&self) -> Vec<(usize, std::collections::BTreeMap<String, u64>, i64)> {
        let Some(o) = &self.otel else {
            return Vec::new();
        };
        let starts: Vec<(usize, i64)> = self
            .agg
            .turns
            .iter()
            .filter_map(|t| {
                let at = crate::metrics::cost::parse_ts_ms(t.started_at.as_deref()?)?;
                Some((t.number, at))
            })
            .collect();
        let mut out: Vec<(usize, std::collections::BTreeMap<String, u64>, i64)> = Vec::new();
        for sp in &o.spans {
            let crate::otel::Span::Hook {
                ids,
                hook_event,
                duration_ms,
                ..
            } = sp
            else {
                continue;
            };
            let start_ms = (ids.start_ns / 1_000_000) as i64;
            let turn = if hook_event.as_deref() == Some("UserPromptSubmit") {
                starts.iter().min_by_key(|(_, at)| (*at - start_ms).abs())
            } else {
                starts.iter().rev().find(|(_, at)| *at <= start_ms)
            };
            let Some((number, _)) = turn else {
                continue;
            };
            let ms = duration_ms.unwrap_or(ids.end_ns.saturating_sub(ids.start_ns) / 1_000_000);
            let end_ms = (ids.end_ns / 1_000_000) as i64;
            let ev = hook_event.clone().unwrap_or_else(|| "other".into());
            match out.iter_mut().find(|(n, _, _)| n == number) {
                Some((_, m, e)) => {
                    {
                        let e = m.entry(ev).or_default();
                        *e = e.saturating_add(ms);
                    }
                    *e = (*e).max(end_ms);
                }
                None => out.push((*number, [(ev, ms)].into(), end_ms)),
            }
        }
        out
    }

    /// Which OTel signals have delivered data: `(metrics, logs, traces)`;
    /// `None` when no receiver data was ever applied.
    pub fn otel_signals(&self) -> Option<(bool, bool, bool)> {
        let o = self.otel.as_ref()?;
        Some((
            !o.tokens.is_empty()
                || o.cost_usd > 0.0
                || o.active_time_s > 0.0
                || o.lines_added > 0.0
                || o.lines_removed > 0.0,
            !o.api_requests.is_empty() || o.api_errors > 0 || !o.tool_results.is_empty(),
            !o.spans.is_empty() || o.unknown_spans > 0,
        ))
    }

    /// Session hook overhead for `cctop query dashboard`: `None` without
    /// trace spans, else the total and the time per `hook_event`.
    pub fn hook_overhead(&self) -> Option<(u64, std::collections::BTreeMap<String, u64>)> {
        let o = self.otel.as_ref().filter(|o| !o.spans.is_empty())?;
        let mut by: std::collections::BTreeMap<String, u64> = Default::default();
        let mut any = false;
        for sp in &o.spans {
            if let crate::otel::Span::Hook {
                ids,
                hook_event,
                duration_ms,
                ..
            } = sp
            {
                any = true;
                let ms = duration_ms.unwrap_or(ids.end_ns.saturating_sub(ids.start_ns) / 1_000_000);
                let e = by
                    .entry(hook_event.clone().unwrap_or_else(|| "other".into()))
                    .or_default();
                *e = e.saturating_add(ms);
            }
        }
        any.then(|| (by.values().fold(0, |a: u64, b| a.saturating_add(*b)), by))
    }

    /// One `hooks +1.2 s · PreToolUse 0.9 s · Stop 0.3 s` row per turn whose
    /// hooks exceed 500 ms, events by descending time; replaced when more
    /// hook time arrives for the same turn.
    fn sync_hook_rows(&mut self) {
        for (number, by, end_ms) in self.hook_ms_by_turn() {
            let total: u64 = by.values().fold(0, |a: u64, b| a.saturating_add(*b));
            if total <= HOOK_ROW_MS {
                continue;
            }
            let mut ev: Vec<(&String, &u64)> = by.iter().collect();
            ev.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let mut text = format!("hooks +{}", crate::ui::fmt::added_s(total));
            for (name, ms) in ev {
                text.push_str(&format!(" · {name} {}", crate::ui::fmt::added_s(*ms)));
            }
            if let Some((at, old)) = self.hook_rows.get(&number) {
                if *at == end_ms && *old == text {
                    continue;
                }
                self.events.remove(*at, crate::events::Kind::Hook, old);
            }
            self.events.push(crate::events::Event {
                at: end_ms,
                kind: crate::events::Kind::Hook,
                text: text.clone(),
            });
            self.hook_rows.insert(number, (end_ms, text));
        }
    }

    /// Permission spans hang under their tool span, which carries the
    /// `tool_use_id`; join through `parent_span_id` over the whole ring, so a
    /// child that arrived before its parent still joins on a later call.
    fn join_permission_spans(&mut self, data: &crate::otel::SessionData) {
        use crate::otel::Span;
        let mut tool_of: std::collections::HashMap<&str, &str> = Default::default();
        for sp in &data.spans {
            if let Span::Tool {
                ids,
                tool_use_id: Some(t),
                ..
            } = sp
            {
                tool_of.insert(ids.span_id.as_str(), t.as_str());
            }
        }
        let mut decided: std::collections::HashMap<&str, (&Option<String>, &Option<String>)> =
            Default::default();
        for sp in &data.spans {
            if let Span::Permission {
                ids,
                decision,
                source,
                ..
            } = sp
            {
                if let Some(t) = ids.parent_span_id.as_deref().and_then(|p| tool_of.get(p)) {
                    decided.insert(t, (decision, source));
                }
            }
        }
        for r in &mut self.session.permission_records {
            if let Some((d, s)) = decided.get(r.tool_use_id.as_str()) {
                r.decision = (*d).clone();
                r.source = (*s).clone();
            }
        }
    }

    /// Retries in a turn, from `llm_request` spans joined to the turn's
    /// responses by `requestId` (= `gen_ai.response.id`): the extra attempts
    /// and the time they added (its last attempt event − the request's start:
    /// Claude Code stamps `gen_ai.request.attempt` when an attempt begins, so the
    /// final attempt's own duration is not time the retries cost).
    /// `None` without traces or when nothing was retried.
    pub fn turn_retries(&self, turn: &crate::metrics::usage::Turn) -> Option<(u32, u64)> {
        let o = self.otel.as_ref()?;
        let (mut n, mut ns) = (0u32, 0u64);
        for sp in &o.spans {
            if let crate::otel::Span::LlmRequest {
                ids,
                response_id: Some(r),
                attempts,
                attempt_times_ns,
                ..
            } = sp
            {
                if *attempts > 1 && turn.request_ids.iter().any(|q| q == r) {
                    n += attempts - 1;
                    if let Some(last) = attempt_times_ns.last() {
                        ns = ns.saturating_add(last.saturating_sub(ids.start_ns));
                    }
                }
            }
        }
        (n > 0).then_some((n, ns / 1_000_000))
    }

    /// Who decided the permission waits: `(waits, [(group, count)])`, zero
    /// groups omitted. `None` without trace spans (every surface then reads
    /// as before). With hooks, waits are the measured records that a span
    /// joined to; without them, the spans that were a real wait (a person
    /// decided, or the span lasted).
    pub fn permission_split(&self) -> Option<(usize, Vec<(&'static str, usize)>)> {
        let sources: Vec<&str> = if self.session.hooks_installed {
            self.session
                .permission_records
                .iter()
                .filter_map(|r| r.source.as_deref())
                .collect()
        } else {
            self.otel
                .iter()
                .flat_map(|o| o.spans.iter())
                .filter_map(|sp| match sp {
                    crate::otel::Span::Permission {
                        source,
                        duration_ms,
                        ids,
                        ..
                    } => {
                        let src = source.as_deref().unwrap_or("");
                        let dur = duration_ms
                            .map(|d| d.saturating_mul(1_000_000))
                            .unwrap_or(ids.end_ns.saturating_sub(ids.start_ns));
                        (is_person_source(src) || dur > 0).then_some(src)
                    }
                    _ => None,
                })
                .collect()
        };
        if sources.is_empty() {
            return None;
        }
        let groups = DECIDER_GROUPS
            .iter()
            .map(|g| {
                (
                    *g,
                    sources.iter().filter(|s| decider_group(s) == *g).count(),
                )
            })
            .filter(|(_, n)| *n > 0)
            .collect();
        let waits = if self.session.hooks_installed {
            self.session.permission_waits
        } else {
            sources.len()
        };
        Some((waits, groups))
    }

    /// Take a status-line sample: exact context, rate limits, the cache
    /// diagnosis and the facts the payload carries.
    pub fn apply_status(&mut self, s: &crate::status::Sample, series_5h: &[(i64, f64)]) {
        if s.context_window.context_window_size > 0 {
            self.context_window_exact = Some(s.context_window.context_window_size);
            self.context_size_exact = Some(s.context_window.total_input_tokens);
        }
        if let Some(pc) = &s.prompt_cache {
            self.cache = CacheState {
                from_shim: true,
                warm: pc.warm,
                ttl_ms: pc.ttl_ms(),
                expires_at_ms: pc.expires_at.map(|e| (e * 1000.0) as i64),
                recache_tokens_if_cold: pc.recache_tokens_if_cold,
                misses: pc.misses,
                expected_rebuilds: pc.expected_rebuilds,
                last_miss_cause: pc.last_cause().map(str::to_string),
                last_miss_causes: pc
                    .last_miss_cause
                    .as_ref()
                    .map(|c| c.causes.clone())
                    .unwrap_or_default(),
                miss_causes: pc.miss_causes.clone(),
                hit_ratio: pc.hit_ratio,
                last_miss_tools_added: pc.last_miss_cause.as_ref().and_then(|c| c.tools_added),
                last_miss_tools_removed: pc.last_miss_cause.as_ref().and_then(|c| c.tools_removed),
                last_miss_system_delta: pc
                    .last_miss_cause
                    .as_ref()
                    .and_then(|c| c.system_char_delta),
                last_miss_at_ms: pc.last_miss_at.map(|t| (t * 1000.0) as i64),
                requests: pc.requests,
                cache_write_tokens: pc.cache_write_tokens,
                miss_recache_tokens: pc.miss_recache_tokens,
                sample_at_ms: s.at_ms,
            };
        }
        let facts = &mut self.status_facts;
        if let Some(e) = s.effort_level() {
            facts.effort_level = Some(e.to_string());
        }
        if let Some(t) = s.thinking_enabled() {
            facts.thinking_enabled = Some(t);
        }
        facts.fast_mode = s.fast_mode;
        facts.exceeds_200k_tokens = s.exceeds_200k_tokens;
        if s.session_name.is_some() {
            facts.session_name = s.session_name.clone();
        }
        if s.prompt_id.is_some() {
            facts.prompt_id = s.prompt_id.clone();
        }
        if s.version.is_some() {
            facts.version = s.version.clone();
        }
        if let Some(n) = s.pr_number() {
            facts.pr_number = Some(n);
        }
        if let Some(r) = s.pr_review_state() {
            facts.pr_review_state = Some(r.to_string());
        }
        let spend = s
            .rate_limits
            .as_ref()
            .and_then(|rl| rl.spend_limit.as_ref());
        facts.spend_limit_pct = spend.map(|l| l.used_percentage);
        facts.spend_limit_usd = spend.and_then(|l| l.used_usd.map(|u| (u, l.limit_usd)));
        facts.spend_limit_period = spend.and_then(|l| l.period.clone());
        facts.spend_limit_resets_at_ms =
            spend.and_then(|l| l.resets_at).map(|x| (x * 1000.0) as i64);
        if let Some(w) = &s.workspace {
            facts.workspace = Some(w.clone());
            merge_dirs(facts, &self.hook_dirs);
        }
        if let Some(n) = s.output_style.as_ref().and_then(|n| n.name.clone()) {
            facts.output_style = Some(n);
        }
        if let Some(n) = s.agent.as_ref().and_then(|n| n.name.clone()) {
            facts.agent_name = Some(n);
        }
        if let Some(id) = s.remote.as_ref().and_then(|r| r.session_id.clone()) {
            facts.remote_session_id = Some(id);
        }
        if let Some(u) = s.pr_url() {
            facts.pr_url = Some(u.to_string());
        }
        if let Some(k) = s.pr_kind() {
            facts.pr_kind = Some(k.to_string());
        }
        if let Some(rl) = &s.rate_limits {
            let to_ms = |secs: Option<f64>| secs.map(|x| (x * 1000.0) as i64);
            self.limits = Some(Limits {
                five_hour_pct: rl.five_hour.used_percentage,
                seven_day_pct: rl.seven_day.used_percentage,
                five_hour_resets_at_ms: to_ms(rl.five_hour.resets_at),
                seven_day_resets_at_ms: to_ms(rl.seven_day.resets_at),
                exhaustion_ms: None,
                exhaustion_in_active_hours: None,
            });
            self.limits_series_5h = series_5h.to_vec();
            self.settle_pace();
        }
    }

    /// When the 5-hour limit runs out at the pace of the samples: the line is
    /// fitted at the newest one, not at the clock, so the moment moves only
    /// with a new sample and every surface names the same (#109). None for a
    /// session that ended, once that sample is as old as the fit's window, and
    /// once the shown clock is at the moment itself or at the reset: nobody
    /// kept the pace, or the limit it was about is over.
    /// Limits without samples keep what they have.
    fn settle_pace(&mut self) {
        use crate::metrics::limits::{exhaustion, FIT_WINDOW_MS};
        let Some(&(newest, _)) = self.limits_series_5h.last() else {
            return;
        };
        let fresh = self.clock_moves() && self.minute_ms() - newest < FIT_WINDOW_MS;
        let now = self.clock_ms();
        let reset = self.limits.as_ref().and_then(|l| l.five_hour_resets_at_ms);
        let ex = (fresh && reset.is_none_or(|r| now < r))
            .then(|| exhaustion(&self.limits_series_5h, newest))
            .flatten()
            .filter(|ex| now < *ex);
        // The projection extends the last half hour's slope; whether you
        // usually work at that hour says whether it will happen.
        let active = ex.and_then(|ex| {
            let hours = &self.baseline.as_ref()?.active_hours;
            let peak = *hours.iter().max()?;
            (peak > 0).then(|| hours[crate::ui::fmt::local_hour(ex) % 24] * 4 >= peak)
        });
        if let Some(l) = self.limits.as_mut() {
            l.exhaustion_ms = ex;
            l.exhaustion_in_active_hours = active;
        }
    }

    /// The task list for the Agents panel: what the last `Stop` hook listed
    /// (exact, when hooks are installed), else what the task directory
    /// holds (older Claude Code versions).
    pub fn refresh_tasks(&mut self, dir_tasks: Vec<crate::tasks::Task>) {
        let listed_at = self.session.tasks_listed_at;
        // A list of an earlier process: what it says ran ended with it.
        let is_old = listed_at < self.session.started_at_ms.filter(|_| listed_at.is_some());
        if self.session.background_tasks.is_empty() || is_old {
            self.tasks = dir_tasks;
            return;
        }
        self.tasks = self
            .session
            .background_tasks
            .iter()
            .map(|t| crate::tasks::Task {
                id: t.id.clone(),
                kind: t.kind.clone(),
                description: t.description.clone(),
                started_at_ms: t.since_ms,
                status: Some(t.status.clone()),
            })
            .chain(dir_tasks)
            .collect();
    }

    /// The rate-limit hit the transcript recorded, if the last API error was
    /// a 429: `(kind, resets_at epoch ms, low-priority retry seconds)`.
    pub fn rate_limit_hit(&self) -> Option<(String, Option<i64>, Option<u64>)> {
        let e = self.agg.api_errors.last()?;
        if e.error.as_deref() != Some("rate_limit") && e.status != Some(429) {
            return None;
        }
        // Only the newest error counts, and only while nothing succeeded since.
        let err_at =
            e.at.as_deref()
                .and_then(crate::metrics::cost::parse_ts_ms)?;
        if self.last_api_call_ms().is_some_and(|c| c > err_at) {
            return None;
        }
        Some((
            e.rate_limit_type
                .clone()
                .unwrap_or_else(|| "rate limit".into()),
            e.resets_at.map(|s| (s * 1000.0) as i64),
            e.low_priority_retry_after_s,
        ))
    }

    /// Take what `~/.claude.json` says about the account and this directory.
    /// Read (or re-read, when a file changed) Claude Code's `usage-data`:
    /// live sessions of this machine only, never a fixture.
    pub fn refresh_insights(&mut self, dir: &std::path::Path) {
        if self.session.pid.is_none() {
            return;
        }
        let newest = crate::insights::newest_mtime(dir);
        if newest.is_some() && newest == self.insights_mtime {
            return;
        }
        self.insights_mtime = newest;
        self.insights = crate::insights::load(dir);
    }

    /// The dim line for a session's first turn: the project's `/insights`
    /// medians and the previous session's cost here, `None` afterwards.
    pub fn start_line(&self) -> Option<String> {
        if self.agg.human_turns() > 1 {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(i) = &self.insights {
            if let Some(l) = i.start_line(&self.session.cwd, self.clock_ms()) {
                parts.push(l);
            }
        }
        if let Some(p) = &self.previous_session {
            let mut last: Vec<String> = Vec::new();
            if let Some(c) = p.cost_usd {
                last.push(format!("${c:.2}"));
            }
            if let Some(d) = p.duration_ms {
                last.push(crate::ui::fmt::duration_ms(d as i64));
            }
            if let (Some(a), Some(r)) = (p.lines_added, p.lines_removed) {
                last.push(format!("+{a}/−{r}"));
            }
            if !last.is_empty() {
                parts.push(format!("last session {}", last.join(" ")));
            }
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    pub fn apply_claude_home(&mut self, v: &serde_json::Value) {
        if let Some(t) = crate::claude_home::rate_limit_tier(v) {
            self.session.tier = Some(t);
        }
        self.previous_session = crate::claude_home::previous_session(v, &self.session.cwd);
        self.tips_recent = crate::claude_home::tips_recent(v, 10);
    }

    /// The observed cache TTL in milliseconds: the shim's, else the last
    /// call's `ephemeral_*` split, else 5 minutes.
    pub fn cache_ttl_ms(&self) -> i64 {
        self.cache.ttl_ms.unwrap_or(match self.agg.observed_ttl {
            Some(crate::transcript::CacheTtl::OneHour) => 3_600_000,
            _ => 300_000,
        })
    }

    /// Epoch ms of the last API response, if any.
    pub fn last_api_call_ms(&self) -> Option<i64> {
        self.agg
            .last_api_at
            .as_deref()
            .and_then(crate::metrics::cost::parse_ts_ms)
    }

    /// The cache countdown at `clock_ms()`: from `prompt_cache.expires_at`
    /// when the status file is at least as new as the last assistant line;
    /// otherwise from the last API call plus the observed TTL, marked `≈`.
    /// `None` before the first call.
    pub fn cache_clock(&self) -> Option<CacheClock> {
        self.cache_clock_at(self.clock_ms())
    }

    /// [`State::cache_clock`] at a given clock.
    pub fn cache_clock_at(&self, now: i64) -> Option<CacheClock> {
        let (end, approx) = self.cache_end()?;
        Some(CacheClock {
            remaining_ms: end.map_or(0, |end| (end - now).max(0)),
            approx,
        })
    }

    /// The epoch ms [`State::cache_clock_at`] counts down to: `None` before
    /// the first call or when a fresh status line reports the cache cold.
    pub fn cache_expires_at_ms(&self) -> Option<i64> {
        self.cache_end()?.0
    }

    /// The one reading both of the above share, so `expires_at_ms - now`
    /// is always the countdown: `None` before the first call; else the
    /// moment the cache goes cold (`None` when a status line at least as
    /// new as the last call says it already is) and whether it is `≈`
    /// (the last call plus the observed TTL, not the status line's).
    fn cache_end(&self) -> Option<(Option<i64>, bool)> {
        let last_call = self.last_api_call_ms();
        let fresh =
            self.cache.from_shim && last_call.is_none_or(|c| self.cache.sample_at_ms + 2_000 >= c);
        if fresh {
            if !self.cache.warm {
                return Some((None, false));
            }
            if let Some(exp) = self.cache.expires_at_ms {
                return Some((Some(exp), false));
            }
        }
        Some((Some(last_call? + self.cache_ttl_ms()), true))
    }

    /// Whether the prompt cache is warm right now, with the `≈` flag.
    pub fn cache_warm(&self) -> Option<(bool, bool)> {
        self.cache_clock().map(|c| (c.remaining_ms > 0, c.approx))
    }

    /// The cost of this session and the ones it came from (PRD 4): the
    /// ancestors' cost read for the current parent, plus this session's
    /// live cost. `None` for a session not derived from another, until
    /// the ancestors were read ([`State::lineage_due`]), or when one of them
    /// is missing or none could be priced.
    pub fn chain_usd(&self) -> Option<f64> {
        let (parent, _) = self.agg.derived_from.as_ref()?;
        let (_, ancestors, _) = self
            .ancestors_usd
            .as_ref()
            .filter(|(p, _, _)| p == parent)?;
        Some(crate::lineage::chain_usd((*ancestors)?, self))
    }

    /// What to read the ancestors' cost from, when the session is derived
    /// and they were not read for its current parent yet, or were read more
    /// than [`LINEAGE_RECHECK_MS`] ago (a parent can still be spending; the
    /// cache makes an unchanged file free).
    pub fn lineage_due(&self) -> Option<crate::lineage::Ask> {
        self.lineage_due_at(crate::app::real_now_ms())
    }

    /// [`State::lineage_due`] at a given clock.
    pub fn lineage_due_at(&self, now_ms: i64) -> Option<crate::lineage::Ask> {
        let (parent, _) = self.agg.derived_from.as_ref()?;
        if self
            .ancestors_usd
            .as_ref()
            .is_some_and(|(p, _, at)| p == parent && now_ms - at < LINEAGE_RECHECK_MS)
        {
            return None;
        }
        Some(crate::lineage::Ask::of(self))
    }

    /// Read the ancestors' cost now, when due (through
    /// `~/.cctop/lineage-cache.json`). For one-shot callers (`cctop query`,
    /// MCP); the TUI reads it on a thread of its own.
    pub fn refresh_lineage(&mut self) {
        if self.lineage_due().is_none() {
            return;
        }
        let root = crate::baseline::default_projects_dir().unwrap_or_default();
        let mut cache = crate::lineage::Cache::open(crate::lineage::default_cache_file());
        self.refresh_lineage_with(&root, &mut cache);
    }

    /// [`State::refresh_lineage`] with the projects directory and cache given.
    pub fn refresh_lineage_with(
        &mut self,
        projects_root: &std::path::Path,
        cache: &mut crate::lineage::Cache,
    ) {
        let Some(ask) = self.lineage_due() else {
            return;
        };
        let usd = crate::lineage::ancestors_usd(&ask, projects_root, cache);
        self.ancestors_usd = ask.parent.map(|p| (p, usd, crate::app::real_now_ms()));
    }

    /// Console's open body: the index a key set, else events (home).
    pub fn console_body(&self) -> usize {
        self.console_body.unwrap_or(crate::dashboard::EVENTS_BODY)
    }

    /// Set the wall clock and settle the clock the surfaces show on the
    /// step grid of `crate::clock::step_ms`, counted from the latest change
    /// ([`State::clock_from_ms`]). Production sets the clock only through
    /// this. Settles the pace of the 5-hour limit too: it grows old with the
    /// clock, and the baseline it reads may have come after the status line.
    pub fn set_clock(&mut self, now_ms: i64) {
        // What was shown before, while the wall clock and the lines read
        // only moved forward: a line read late restarts the grid before
        // the clock already shown, which must not go back (a turn timer
        // `1:11 → 1:10`).
        let before = self
            .shown_clock
            .filter(|c| c.at <= now_ms && c.seen <= self.lines_seen)
            .map(|c| c.shown);
        self.now_ms = now_ms;
        self.shown_clock = None;
        let exact = self.exact_clock_ms();
        // A clock that stands still is never settled: it is the session's
        // end, which the lines still to come can move.
        self.shown_clock = crate::clock::step_ms(self).map(|step| {
            let from = self.clock_from_ms();
            let shown = crate::clock::stepped(exact, from, step);
            ShownClock {
                at: now_ms,
                seen: self.lines_seen,
                step,
                from,
                shown: before.map_or(shown, |b| shown.max(b.min(exact))),
            }
        });
        self.settle_pace();
    }

    /// The moment the shown clock counts its steps from: the latest of the
    /// newest line, the start of a wait, the registry's last status change
    /// and a cache expiry, among those not after the exact clock (the
    /// newest line no later than it). So an age counts whole steps of its
    /// own from the change that started it, and the clock never falls back
    /// before a change already passed: an expired cache reads cold, a
    /// running clock that turns coarse does not jump back.
    pub fn clock_from_ms(&self) -> Option<i64> {
        let exact = self.exact_clock_ms();
        let passed = |t: Option<i64>| t.filter(|t| *t <= exact);
        [
            self.last_line_at_ms.map(|t| t.min(exact)),
            passed(self.waiting_parts().and_then(|(_, since)| since)),
            passed(self.session.status_since_ms),
            passed(self.cache_expires_at_ms()),
        ]
        .into_iter()
        .flatten()
        .max()
    }

    /// An ended session's clock stands at its last line, however many were
    /// read so far: called again after every read that may bring more.
    /// Without a line that has a time, the end stays where it was.
    pub fn note_end(&mut self) {
        if !self.session.alive && self.last_line_at_ms.is_some() {
            self.session.ended_at_ms = self.last_line_at_ms;
        }
    }

    /// Whether the clock moves: a live session, or a fixture read at a
    /// chosen moment (`clock_override`).
    pub fn clock_moves(&self) -> bool {
        self.session.alive || self.clock_override
    }

    /// The exact "now": `now_ms`, frozen at the end for dead sessions.
    pub fn exact_clock_ms(&self) -> i64 {
        if self.clock_moves() {
            self.now_ms
        } else {
            self.session.ended_at_ms.unwrap_or(self.now_ms)
        }
    }

    /// The shown clock, when `set_clock` settled it for the current `now_ms`
    /// and no line was read since.
    fn settled(&self) -> Option<ShownClock> {
        self.shown_clock
            .filter(|c| c.at == self.now_ms && c.seen == self.lines_seen)
    }

    /// "Now" for elapsed-time arithmetic: the shown clock `set_clock`
    /// settled (src/clock.rs), else the exact clock.
    pub fn clock_ms(&self) -> i64 {
        self.settled()
            .map_or_else(|| self.exact_clock_ms(), |c| c.shown)
    }

    /// How ages and countdowns read at [`State::clock_ms`] print: whole
    /// minutes while the settled clock moves by the minute, else seconds.
    pub fn ages(&self) -> crate::clock::Ages {
        crate::clock::Ages {
            minutes: self
                .settled()
                .is_some_and(|c| c.step >= crate::clock::MINUTE_MS),
        }
    }

    /// A turn's elapsed time as text: its duration once it ended, else its
    /// age at [`State::clock_ms`] in the unit of [`State::ages`].
    pub fn turn_elapsed_text(&self, t: &crate::metrics::usage::Turn) -> Option<String> {
        let ms = t.elapsed_ms(self.clock_ms())?;
        Some(if t.duration_ms.is_some() || t.ended_at.is_some() {
            crate::ui::fmt::duration_ms(ms)
        } else {
            self.ages().long(ms)
        })
    }

    /// "Now" for charts and rates: once settled and moving, the clock in
    /// whole minutes from the same moment as the shown clock, so they move
    /// only at a minute or with new data.
    pub fn minute_ms(&self) -> i64 {
        let exact = self.exact_clock_ms();
        match self.settled() {
            Some(c) => crate::clock::stepped(exact, c.from, crate::clock::MINUTE_MS),
            None => exact,
        }
    }

    /// Total usage of all subagents.
    pub fn agents_usage(&self) -> crate::metrics::Usage {
        let mut u = crate::metrics::Usage::default();
        for a in self.agents.values() {
            u.add(&a.usage);
        }
        u
    }

    /// Feed one main-transcript line to every collector.
    pub fn apply(&mut self, line: &Line) {
        let turns_before = self.agg.turns.len();
        // The config-change marks read only the closed responses and the two
        // miss lists, all append-only: a line that adds to none of them
        // leaves the marks as they are, so the rescan is skipped.
        let marked_from = (
            self.requests.responses().len(),
            self.requests.misses_len(),
            self.agg.cache_misses.len(),
        );
        self.agg.push(line);
        let ttl = self.cache_ttl_ms().max(0) as u64;
        let turn = self.agg.current_turn().map(|t| t.number);
        self.requests.apply(line, turn, ttl);
        if marked_from
            != (
                self.requests.responses().len(),
                self.requests.misses_len(),
                self.agg.cache_misses.len(),
            )
        {
            self.mark_config_changes();
        }
        if self.agg.turns.len() > turns_before {
            self.files.new_turn();
        }
        if let Line::Assistant(a) = line {
            for b in &a.message.content {
                if let crate::transcript::AssistantBlock::ToolUse { name, input, .. } = b {
                    if name == "Bash" {
                        let cmd = input.get("command").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(form) = crate::phase::destructive_git(cmd) {
                            if let Some(at) = a
                                .timestamp
                                .as_deref()
                                .and_then(crate::metrics::cost::parse_ts_ms)
                            {
                                let dirty = self.session.git_dirty;
                                self.events.push(crate::events::Event {
                                    at,
                                    kind: crate::events::Kind::Note,
                                    text: format!(
                                        "destructive git: {form}{}",
                                        if dirty { " on a dirty tree" } else { "" }
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }
        if let Line::Attachment(att) = line {
            if let crate::transcript::AttachmentKind::DeferredToolsDelta {
                needs_auth_mcp_servers,
                failed_mcp_servers,
                ..
            } = att.kind()
            {
                self.mcp_needs_auth = needs_auth_mcp_servers;
                self.mcp_failed = failed_mcp_servers;
            }
            if let crate::transcript::AttachmentKind::BudgetUsd {
                used,
                total,
                remaining,
            } = att.kind()
            {
                self.budget_usd = Some((used, total, remaining));
            }
        }
        self.cost.push(line);
        let spawns_before = self.tools.agent_spawns.len();
        self.tools.push(line);
        if self.tools.agent_spawns.len() > spawns_before {
            let sync_chars = match line {
                Line::User(u) => match u.tool_use_detail() {
                    Some(crate::transcript::ToolUseDetail::Agent(ag)) if ag.usage.is_some() => {
                        Some(ag.result_chars)
                    }
                    _ => None,
                },
                _ => None,
            };
            // One spawn per `tool_result` block on the line.
            let new: Vec<tools::AgentSpawn> = self.tools.agent_spawns[spawns_before..].to_vec();
            for spawn in &new {
                self.note_agent_spawn(spawn, sync_chars);
            }
        }
        if let Some(n) = line.task_notification() {
            let at = line.timestamp().and_then(crate::metrics::cost::parse_ts_ms);
            self.note_task_notification(n, at);
        }
        self.events.apply(line);
        self.files.push(line);
        self.prefix.push(line);
        let ts = match line {
            Line::PermissionMode(p) => {
                self.session.permission_mode = Some(p.permission_mode.clone());
                None
            }
            Line::User(u) => {
                self.note_origin(u.version.as_deref(), u.cwd.as_deref());
                u.timestamp.as_deref()
            }
            Line::Assistant(a) => {
                self.note_origin(a.version.as_deref(), a.cwd.as_deref());
                a.timestamp.as_deref()
            }
            Line::System(sys) => sys.timestamp.as_deref(),
            _ => None,
        };
        if let Some(ms) = ts.and_then(crate::metrics::cost::parse_ts_ms) {
            self.last_line_at_ms = Some(self.last_line_at_ms.map_or(ms, |m| m.max(ms)));
        }
        self.lines_seen += 1;
    }

    fn note_origin(&mut self, version: Option<&str>, cwd: Option<&str>) {
        if let Some(v) = version {
            if self.session.version.is_empty() {
                self.session.version = v.to_string();
            }
        }
        if let Some(c) = cwd {
            if self.session.cwd.as_os_str().is_empty() {
                self.session.cwd = PathBuf::from(c);
            }
            self.files.set_cwd(Path::new(c));
        }
    }

    /// Model currently in use.
    pub fn model(&self) -> Option<&str> {
        self.agg.model.as_deref()
    }

    /// The model's own window: the status line's, else the model default.
    pub fn model_window(&self) -> u64 {
        self.context_window_exact
            .unwrap_or_else(|| crate::metrics::context::default_window(self.model()))
    }

    /// The Claude Code the session runs on: the status line's version, else
    /// the newest line's.
    pub fn claude_version(&self) -> Option<&str> {
        self.status_facts
            .version
            .as_deref()
            .or(self.agg.latest_version.as_deref())
    }

    /// The auto-compact window in force for the session's model and Claude
    /// Code. When that is the `auto` default (400K) and the session already
    /// ran past it without compacting, the default did not hold: Claude
    /// Code's model page names a session resumed past 400K ("1M until the
    /// conversation compacts"), one with more than about 180K of system
    /// prompt, tools and instructions ("raised for that conversation"), and
    /// scheduled tasks and self-hosted sessions (1M). The window is then the
    /// model's, still an estimate.
    pub fn auto_window(&self) -> crate::metrics::context::AutoWindow {
        use crate::metrics::context::{bands, ran_past, AutoWindow, ThresholdSource};
        let model_window = self.model_window();
        let aw = self
            .autocompact
            .window_for(self.model(), model_window, self.claude_version());
        if aw.source == ThresholdSource::Auto
            && ran_past(
                &self.agg,
                self.model(),
                bands(model_window, aw, &self.autocompact).threshold,
            )
        {
            return AutoWindow {
                window: model_window,
                source: ThresholdSource::AutoRaised,
            };
        }
        aw
    }

    /// The three bands of the context gauge, at the threshold
    /// [`State::context`] shows: a learned one or the one Claude Code
    /// reports moves the threshold and the warn band with it, so the coach
    /// light, the gauge, the footer and the alerts agree with the threshold
    /// line. The precompute point stays the configured window's.
    pub fn bands(&self) -> crate::metrics::context::Bands {
        self.context_and_bands().1
    }

    /// First turn after the last context boundary (1 when none).
    pub fn since_boundary_turn(&self) -> usize {
        self.agg
            .boundaries
            .last()
            .map(|b| b.turn.max(1))
            .unwrap_or(1)
    }

    /// The newer of the `/context` table in the transcript and the pane's
    /// spool, with the turn it is anchored to, where it came from and its
    /// time (epoch ms). A spool wins a tie: it is the fresher read.
    pub fn context_capture(
        &self,
    ) -> Option<(
        &crate::transcript::ContextCapture,
        usize,
        CaptureSource,
        i64,
    )> {
        let transcript = self.prefix.context_capture.as_ref().map(|c| {
            let turn = self
                .agg
                .slash_commands
                .iter()
                .rev()
                .find(|(_, cmd)| cmd == "/context")
                .map(|(t, _)| *t)
                .unwrap_or(0);
            let at = self.prefix.context_capture_at_ms.unwrap_or(0);
            (c, turn, CaptureSource::Transcript, at)
        });
        let spool = self.anchored_spool();
        match (transcript, spool) {
            (Some(t), Some(s)) => Some(if s.3 >= t.3 { s } else { t }),
            (t, s) => t.or(s),
        }
    }

    /// The time of the last Compact or Microcompact boundary, epoch ms. A
    /// `/clear` is not one: it starts a new session (its slash line opens
    /// the new file, `continued-in` closes the old), which has no capture.
    pub fn last_compaction_ms(&self) -> Option<i64> {
        self.agg
            .boundaries
            .iter()
            .rev()
            .find(|b| {
                matches!(
                    b.kind,
                    crate::metrics::usage::BoundaryKind::Compact
                        | crate::metrics::usage::BoundaryKind::Microcompact
                )
            })
            .and_then(|b| b.at.as_deref())
            .and_then(crate::metrics::cost::parse_ts_ms)
    }

    /// Like [`State::context_capture`], for what describes the window as it
    /// is: a capture taken before the last compaction describes a window
    /// that is gone, whichever surface it came from. (Residency keeps
    /// calibrating from the transcript capture regardless.)
    pub fn current_context_capture(
        &self,
    ) -> Option<(
        &crate::transcript::ContextCapture,
        usize,
        CaptureSource,
        i64,
    )> {
        let c = self.context_capture()?;
        // An unknown time (0) is not evidence of staleness.
        match self.last_compaction_ms() {
            Some(b) if c.3 > 0 && c.3 < b => None,
            _ => Some(c),
        }
    }

    /// Keep the pane's latest spool; it is anchored when read.
    pub fn apply_context_spool(&mut self, s: crate::context_spool::SpoolCapture) {
        self.context_spool = Some(s);
    }

    /// The spool anchored to the turn of the last API call at or before its
    /// time; none while no such call is known, or when it predates the last
    /// compaction (it describes a window that is gone).
    fn anchored_spool(
        &self,
    ) -> Option<(
        &crate::transcript::ContextCapture,
        usize,
        CaptureSource,
        i64,
    )> {
        let s = self.context_spool.as_ref()?;
        let compacted_at = self.last_compaction_ms();
        if compacted_at.is_some_and(|c| s.at_ms < c) {
            return None;
        }
        let turn = self
            .agg
            .calls
            .iter()
            .rev()
            .find(|c| c.at_ms.is_some_and(|t| t <= s.at_ms))
            .map(|c| c.turn)?;
        Some((&s.capture, turn, CaptureSource::Spool, s.at_ms))
    }

    /// Claude Code's own auto-compact threshold, from the pane's spool: only
    /// while the spool is anchored (written after the last compaction and
    /// after a call) and that call ran the session's current model.
    pub fn reported_threshold(&self) -> Option<u64> {
        let (capture, _, _, at) = self.anchored_spool()?;
        let call = self
            .agg
            .calls
            .iter()
            .rev()
            .find(|c| c.at_ms.is_some_and(|t| t <= at))?;
        (Some(call.model.as_str()) == self.model())
            .then_some(capture.autocompact_threshold)
            .flatten()
            .filter(|t| *t > 0)
    }

    /// What is in the window right now and what put it there: the per-call
    /// model behind the bar (PRD context-residency §4).
    pub fn residency(&self) -> crate::metrics::context::Residency {
        let v = self.context();
        let cwd = (!self.session.cwd.as_os_str().is_empty()).then_some(self.session.cwd.as_path());
        let capture = self.context_capture().map(|(c, turn, _, _)| (c, turn));
        crate::metrics::context::residency(&self.agg, &self.tools, v.prefix, v.size, cwd, capture)
    }

    /// What the context is made of since the last boundary: the seven
    /// slices of the bar, derived from [`Self::residency`].
    pub fn anatomy(&self) -> crate::metrics::context::Anatomy {
        crate::metrics::context::Anatomy::from(&self.residency())
    }

    /// Harness tokens per human turn since the last boundary.
    pub fn harness_per_turn(&self) -> Option<(u64, bool)> {
        let since = self.since_boundary_turn();
        let turns: Vec<&crate::metrics::Turn> = self
            .agg
            .turns
            .iter()
            .filter(|t| t.number >= since && t.human)
            .collect();
        if turns.is_empty() {
            return None;
        }
        let total: u64 = turns.iter().map(|t| t.harness_tokens).sum();
        let approx = turns.iter().any(|t| t.harness_approx);
        Some((total / turns.len() as u64, approx))
    }

    /// Take the watcher's agents, keeping what the hook spool attributed to
    /// agents whose transcript is not on disk (yet), and re-applying what
    /// the main transcript knows about each (`agent_links`).
    pub fn merge_agents(
        &mut self,
        fresh: &std::collections::BTreeMap<String, crate::agents::Agent>,
    ) {
        for (id, a) in fresh {
            let mut a = a.clone();
            if let Some(h) = self.agents.get(id) {
                a.hook_tool_calls = h.hook_tool_calls;
                a.hook_tool_ms = h.hook_tool_ms;
                a.hook_tool_errors = h.hook_tool_errors;
                a.hook_pre_calls = h.hook_pre_calls;
                a.carry_hook_state(h);
            }
            self.agents.insert(id.clone(), a);
        }
        let ids: Vec<String> = self.agent_links.keys().cloned().collect();
        for id in &ids {
            self.link_agent(id);
        }
    }

    /// An `Agent` result landed: remember the launch by agent id.
    fn note_agent_spawn(&mut self, spawn: &tools::AgentSpawn, sync_result_chars: Option<usize>) {
        let Some(id) = spawn.agent_id.clone() else {
            return;
        };
        // A teammate's `agent_id` is `<name>@<team>`; the team PRD reads it.
        if id.contains('@') {
            return;
        }
        let link = self.agent_links.entry(id.clone()).or_default();
        link.tool_use_id = Some(spawn.tool_use_id.clone());
        link.launched_turn = Some(spawn.turn);
        link.agent_type = spawn.agent_type.clone().or(link.agent_type.take());
        link.resolved_model = spawn.resolved_model.clone().or(link.resolved_model.take());
        link.spawned = true;
        if sync_result_chars.is_some() {
            link.sync_result_chars = sync_result_chars;
        }
        self.link_agent(&id);
    }

    /// A `<task-notification>` landed, by whichever of Claude Code's three
    /// deliveries: an agent's goes to its link (and its `Agent`), a
    /// workflow run's to `workflow_notifications`, a background shell
    /// command's only ends its task — it never creates an agent. `at` is the
    /// line's time.
    fn note_task_notification(&mut self, n: crate::transcript::TaskNotification, at: Option<i64>) {
        if !matches!(n.status, crate::transcript::TaskStatus::Other(_)) {
            self.ended_tasks.insert(n.task_id.clone());
            self.ended_tasks.extend(n.tool_use_id.clone());
        }
        // A stopped run's does not say what makes it a workflow's.
        let mut launches = self.tools.workflow_launches.iter();
        let launch = launches.find(|l| {
            n.tool_use_id.as_deref() == Some(l.tool_use_id.as_str())
                || l.task_id.as_deref() == Some(n.task_id.as_str())
        });
        if n.workflow.is_some() || launch.is_some() {
            let run = launch.and_then(|l| l.run_id.clone());
            let run = run.unwrap_or_else(|| n.task_id.clone());
            if let Some(at) = at {
                let t = self.workflow_notified_at.entry(run.clone()).or_insert(at);
                *t = (*t).max(at);
            }
            self.workflow_notifications.insert(run, n);
            return;
        }
        let known =
            self.agent_links.contains_key(&n.task_id) || self.agents.contains_key(&n.task_id);
        let launcher = n
            .tool_use_id
            .as_deref()
            .and_then(|id| self.tools.get(id))
            .map(|c| c.name.clone());
        let is_agent =
            known || launcher.as_deref() == Some("Agent") || (launcher.is_none() && n.is_agent());
        if !is_agent {
            return;
        }
        let id = n.task_id.clone();
        let link = self.agent_links.entry(id.clone()).or_default();
        if link.tool_use_id.is_none() {
            link.tool_use_id = n.tool_use_id.clone();
        }
        if launcher.as_deref() == Some("Agent") {
            link.spawned = true;
        }
        if link.notified.as_ref() != Some(&n) {
            link.notified_at = at;
        }
        link.notified = Some(n);
        self.link_agent(&id);
    }

    /// The turn that started a helper: from the call's result, else from the
    /// call itself, which is there while Claude waits for it.
    pub fn turn_of_agent(&self, a: &crate::agents::Agent) -> Option<usize> {
        a.launched_turn.or_else(|| {
            let call = self.tools.get(a.tool_use_id.as_deref()?)?;
            (call.name == "Agent").then_some(call.turn)
        })
    }

    /// How and when (epoch ms) a helper ended whose `Agent` call has an error
    /// for a result: `Killed` when you refused or interrupted the call, else
    /// `Failed`. Its own transcript may stop in the middle of a tool call and
    /// no notification comes. None for one that finished, or that wrote on
    /// after its call had ended.
    pub fn call_end_of(
        &self,
        a: &crate::agents::Agent,
    ) -> Option<(crate::transcript::TaskStatus, i64)> {
        use crate::transcript::{DenialKind, TaskStatus};
        let call = self.tools.get(a.tool_use_id.as_deref()?)?;
        let end = call.finished_at?;
        // Both transcripts are written at the end, in no fixed order.
        let has_gone_on = a
            .last_line_at
            .is_some_and(|at| at > end + crate::agents::FAILED_AFTER_MS);
        let is_done = a.state(self.clock_ms()) == crate::agents::State::Done;
        if call.name != "Agent" || !call.is_error || has_gone_on || is_done {
            return None;
        }
        // The interrupt ends the turn: nothing was called after it.
        let turn = self.agg.turns.get(call.turn.wrapping_sub(1));
        let mut later = self.tools.calls.iter().rev();
        let is_interrupted = turn.is_some_and(|t| t.interrupted_after_calls.is_some())
            && !later.any(|c| c.turn == call.turn && c.started_at.is_some_and(|at| at > end));
        let is_yours = is_interrupted || call.denial == Some(DenialKind::UserRejected);
        let status = match is_yours {
            true => TaskStatus::Killed,
            false => TaskStatus::Failed,
        };
        Some((status, end))
    }

    /// Apply one link to its agent, creating a placeholder for a launched
    /// agent whose transcript is not there (yet).
    fn link_agent(&mut self, id: &str) {
        let Some(link) = self.agent_links.get(id).cloned() else {
            return;
        };
        let agent = match self.agents.get_mut(id) {
            Some(a) => a,
            None if link.spawned => self.agents.entry(id.to_string()).or_insert_with(|| {
                crate::agents::Agent::new(
                    id,
                    crate::agents::Meta {
                        agent_type: link.agent_type.clone().unwrap_or_default(),
                        model: link.resolved_model.clone().unwrap_or_default(),
                        tool_use_id: link.tool_use_id.clone(),
                        ..Default::default()
                    },
                )
            }),
            None => return,
        };
        if agent.tool_use_id.is_none() {
            agent.tool_use_id = link.tool_use_id.clone();
        }
        agent.launched_turn = link.launched_turn.or(agent.launched_turn);
        if link.notified.is_some() {
            agent.notified = link.notified.clone();
            agent.notified_at = link.notified_at;
        }
        if link.sync_result_chars.is_some() {
            agent.sync_result_chars = link.sync_result_chars;
        }
        if agent.agent_type.is_empty() {
            agent.agent_type = link.agent_type.clone().unwrap_or_default();
        }
        if agent.model.is_empty() {
            agent.model = link.resolved_model.clone().unwrap_or_default();
        }
    }

    /// The last commit Claude Code summarised: `(epoch ms, sha)`, and the
    /// edits since it.
    pub fn last_commit(&self) -> Option<(i64, String, usize)> {
        let (at, sha, _) = self.tools.commits.last()?;
        let edits = self
            .tools
            .calls
            .iter()
            .filter(|c| {
                c.class == crate::phase::ToolClass::Implement
                    && c.started_at.is_some_and(|s| s > *at)
            })
            .count();
        Some((*at, sha.clone(), edits))
    }

    /// Rewind points (file checkpoints) in the current turn, and the Bash
    /// writes of the turn that no checkpoint covers.
    pub fn rewind_points(&self) -> (usize, usize) {
        let t = self.agg.current_turn();
        let checkpoints = t.map(|t| t.checkpoints).unwrap_or(0);
        let since = t.map(|t| t.number).unwrap_or(0);
        let bash_writes = self
            .tools
            .calls
            .iter()
            .filter(|c| {
                c.turn >= since
                    && c.name == "Bash"
                    && c.bash_class == Some(crate::phase::BashClass::Implement)
            })
            .count();
        (checkpoints, bash_writes)
    }

    /// The re-read tax of a tool result: how many API calls have re-read it
    /// since it landed, and what that cost at the cache-read price.
    pub fn reread_tax(&self, call: &crate::tools::Call) -> Option<(usize, f64)> {
        let at = call.finished_at?;
        let price = self.cost.pricing().price(self.model()?)?;
        let (mut short, mut long) = (0, 0);
        for c in &self.agg.calls {
            if c.at_ms.is_some_and(|t| t > at) {
                if price.is_long(c.context()) {
                    long += 1;
                } else {
                    short += 1;
                }
            }
        }
        let usd = |rereads: usize, p: &crate::metrics::Price| {
            call.result_tokens_est as f64 * rereads as f64 * p.cache_read() / 1e6
        };
        Some((
            short + long,
            usd(short, price.at(0)) + usd(long, price.at(u64::MAX)),
        ))
    }

    /// Deepest spawn depth among the agents (Claude Code caps it at 3).
    pub fn agent_depth(&self) -> u32 {
        self.agents
            .values()
            .map(|a| a.spawn_depth)
            .max()
            .unwrap_or(0)
    }

    /// The last confirmed test run: `(command summary, passed, epoch ms)`.
    pub fn last_check(&self) -> Option<(String, bool, i64)> {
        self.tools
            .calls
            .iter()
            .rev()
            .find(|c| c.is_confirmed_test() && c.finished_at.is_some())
            .map(|c| {
                (
                    crate::ui::fmt::clip(&c.input_summary, 24),
                    c.test_marker == crate::transcript::TestMarker::Passed,
                    c.finished_at.unwrap_or(0),
                )
            })
    }

    /// Source edits (Edit / Write / MultiEdit / NotebookEdit) in the current
    /// turn.
    pub fn edits_this_turn(&self) -> usize {
        self.files.files.values().map(|f| f.edits_this_turn).sum()
    }

    /// Source edits (Edit / Write / MultiEdit / NotebookEdit / implement-class
    /// Bash) after `since_ms`; a document is none.
    pub fn source_edits_since(&self, since_ms: i64) -> Vec<&crate::tools::Call> {
        let is_source = |p: &String| !crate::phase::is_doc_path(p);
        self.tools
            .calls
            .iter()
            .filter(|c| c.class == crate::phase::ToolClass::Implement)
            .filter(|c| c.started_at.is_some_and(|s| s > since_ms))
            .filter(|c| c.paths.is_empty() || c.paths.iter().any(is_source))
            .collect()
    }

    /// Source edits since the last confirmed test run (or since the start):
    /// one count for the tips, the Coach page, the rework light, the
    /// dashboard and the turn panel.
    pub fn edits_since_check(&self) -> usize {
        let since = self.last_check().map(|(_, _, at)| at).unwrap_or(i64::MIN);
        self.source_edits_since(since).len()
    }

    /// The server with the oldest open elicitation prompt, and when it was
    /// raised.
    pub fn open_elicitation(&self) -> Option<(&str, i64)> {
        self.elicitations
            .iter()
            .filter_map(|(server, q)| q.front().map(|(_, at)| (server.as_str(), *at)))
            .min_by_key(|(_, at)| *at)
    }

    /// What the model is waiting on, if anything. A wait with no recorded
    /// start begins at the exact clock: the shown one may stand up to a
    /// minute back, and the wait would be that old at once.
    pub fn waiting(&self) -> Option<Waiting> {
        self.waiting_parts().map(|(kind, since)| Waiting {
            kind,
            since_ms: since.unwrap_or(self.exact_clock_ms()),
        })
    }

    /// [`State::waiting`]'s kind, and its start when one was recorded.
    fn waiting_parts(&self) -> Option<(WaitingKind, Option<i64>)> {
        if self.session.permission_pending {
            return Some((
                WaitingKind::Permission,
                self.session.permission_waiting_since_ms,
            ));
        }
        if let Some((_, since_ms)) = self.open_elicitation() {
            return Some((WaitingKind::Elicitation, Some(since_ms)));
        }
        if let Some(c) = self.tools.running() {
            if matches!(c.name.as_str(), "AskUserQuestion" | "ExitPlanMode") {
                return Some((WaitingKind::Question, c.started_at));
            }
        }
        if let Some((kind, at)) = &self.session.notification {
            if matches!(kind.as_str(), "agent_needs_input" | "idle_prompt") {
                return Some((WaitingKind::Notification, Some(*at)));
            }
        }
        let t = self.agg.current_turn()?;
        if t.ended_with_question && t.duration_ms.is_some() {
            let at = t
                .last_at
                .as_deref()
                .and_then(crate::metrics::cost::parse_ts_ms)?;
            return Some((WaitingKind::Asked, Some(at)));
        }
        None
    }

    /// Interrupts this session and the output tokens the cut turns had
    /// produced.
    pub fn interrupts_summary(&self) -> (usize, u64) {
        let cut: u64 = self
            .agg
            .turns
            .iter()
            .filter(|t| t.interrupted_after_calls.is_some())
            .map(|t| t.usage.output)
            .sum();
        (self.agg.interrupts.len(), cut)
    }

    /// The cost gradient at the current context, priced cold when the cache
    /// is (or the shim says the next call re-writes).
    pub fn gradient(&self) -> Option<crate::metrics::cost::Gradient> {
        let cold = self.cache_warm().is_some_and(|(warm, _)| !warm);
        self.gradient_priced(cold)
    }

    /// The gradient at the warm (or the cold) price, whatever the cache
    /// state is now.
    pub fn gradient_priced(&self, cold: bool) -> Option<crate::metrics::cost::Gradient> {
        let model = self.model()?;
        let ttl = match self.cache_ttl_ms() {
            3_600_000 => crate::transcript::CacheTtl::OneHour,
            _ => crate::transcript::CacheTtl::FiveMinutes,
        };
        crate::metrics::cost::gradient(
            self.cost.pricing(),
            model,
            self.context().size,
            crate::metrics::cost::median_output(&self.agg),
            crate::metrics::cost::p50_calls_per_turn(&self.agg),
            cold,
            ttl,
        )
    }

    /// The context a session has right after `/clear`: what every request
    /// starts with, at least 20k.
    pub fn fresh_context(&self) -> u64 {
        self.context().prefix.max(20_000)
    }

    /// The newest turn that made a call, and what one like it would cost
    /// after `/clear` (`cost_after_clear`); `None` without a price.
    pub fn fresh_turn(&self) -> Option<crate::metrics::cost::FreshTurn> {
        let t = self.agg.turns.iter().rev().find(|t| t.api_calls > 0)?;
        let costs = crate::verdict::turn_costs(self);
        let last = costs.iter().rev().find(|c| c.0 == t.number)?.1;
        let calls: Vec<_> = self.agg.usages_of(t.number).copied().collect();
        crate::metrics::cost::fresh_turn(
            self.cost.pricing(),
            t.models.first()?,
            t.number,
            &calls,
            last,
            self.fresh_context(),
        )
    }

    /// Input tokens of the newest turn that made a call, and of one like it
    /// after `/clear`: [`State::fresh_turn`] where the model has no price.
    pub fn fresh_tokens(&self) -> Option<(u64, u64)> {
        let t = self.agg.turns.iter().rev().find(|t| t.api_calls > 0)?;
        let calls: Vec<_> = self.agg.usages_of(t.number).copied().collect();
        crate::metrics::cost::fresh_tokens(&calls, self.fresh_context())
    }

    /// Where the tokens went: the top `n` owners (skills, plugins, agents,
    /// MCP servers, idle turns) by share of all input tokens, including the
    /// subagents' own usage under `agents`.
    pub fn attribution_top(&self, n: usize) -> Vec<(String, f64)> {
        let agents = self.agents_usage().total_input();
        let team = self.team_usage().total_input();
        let main = self.agg.total.total_input();
        let total = (main + agents + team) as f64;
        if total == 0.0 {
            return Vec::new();
        }
        let mut v: Vec<(String, f64)> = self
            .agg
            .attribution
            .iter()
            .map(|(k, u)| (k.clone(), u.total_input() as f64 / total))
            .collect();
        if agents > 0 {
            v.push(("agents".to_string(), agents as f64 / total));
        }
        if team > 0 {
            v.push(("team".to_string(), team as f64 / total));
        }
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(n);
        v
    }

    /// The team's money (team PRD §4.1), when this session leads one.
    pub fn team_cost(&self) -> Option<Cost> {
        self.team.as_ref().and_then(|t| t.cost(self.clock_ms()))
    }

    /// The session's whole spend: the ledger, the main responses after it,
    /// the agents' calls after it, and the team's own figures.
    pub fn cost_combined(&self) -> Option<Cost> {
        self.cost.combined(self.agents.values(), self.team_cost())
    }

    /// Subagent spend: `(usd, share of the session)` when priceable — the
    /// whole session's agent calls priced, over the combined figure (the
    /// ledger holds the agents' earlier calls, so the share is not derived
    /// by adding them to it again).
    pub fn agents_cost(&self) -> Option<(f64, f64)> {
        self.agents_share_of(self.cost_combined())
    }

    /// Team spend: `(usd, share of the session, read, members)` when this
    /// session leads a team with a priceable member.
    pub fn team_cost_share(&self) -> Option<(f64, f64, usize, usize)> {
        let team = self.team.as_ref()?;
        let c = self.team_cost()?;
        let total = self.cost_combined().map(|x| x.usd).unwrap_or(c.usd);
        let share = if total > 0.0 { c.usd / total } else { 0.0 };
        Some((c.usd, share, team.read(), team.members.len()))
    }

    /// `(agents' priced spend, share of `combined`)`; `None` when no agent
    /// is priceable.
    fn agents_share_of(&self, combined: Option<Cost>) -> Option<(f64, f64)> {
        let pricing = self.cost.pricing();
        let mut usd = 0.0;
        let mut any = false;
        for a in self.agents.values() {
            if let Some(c) = pricing.estimate_all(a.usages(), &a.model) {
                usd += c;
                any = true;
            }
        }
        if !any {
            return None;
        }
        let total = combined.map(|c| c.usd).unwrap_or(usd);
        Some((usd, if total > 0.0 { usd / total } else { 0.0 }))
    }

    /// The session's money in the parts the surfaces print (agent PRD
    /// §4.2): the headline (combined, or main-only with `a` off), the
    /// ledger, what was priced after it, and the agents' whole spend.
    pub fn cost_breakdown(&self) -> Option<CostBreakdown> {
        let include = self.tokens_include_agents;
        // The agents' calls are walked once for the part after the ledger
        // and once for the whole; `combined` is derived, not recomputed.
        let agents_after = self.cost.agents_after(self.agents.values());
        let current = self.cost.current();
        let team = self.team_cost();
        let combined = [current, agents_after, team]
            .into_iter()
            .flatten()
            .reduce(Cost::plus);
        let headline = if include { combined } else { current }?;
        let since = match (self.cost.since(), agents_after.filter(|_| include)) {
            (Some(m), Some(a)) => Some(m.plus(a)),
            (Some(m), None) => Some(m),
            (None, a) => a,
        };
        let agents = self.agents_share_of(combined);
        let pricing = self.cost.pricing();
        let unpriced_agent_tokens = self
            .agents
            .values()
            .filter(|a| pricing.price(&a.model).is_none())
            .map(|a| a.usage.total())
            .sum();
        let total = combined.map(|c| c.usd).unwrap_or(0.0);
        Some(CostBreakdown {
            headline,
            combined: combined.unwrap_or(headline),
            ledger: self.cost.ledger.usd(),
            since,
            agents: agents.map(|(usd, _)| Cost::priced(usd)),
            agents_share: agents.map(|(_, s)| s).unwrap_or(0.0),
            any_agents: self.agents_usage().total() > 0,
            unpriced_agent_tokens,
            team,
            team_share: team
                .filter(|_| total > 0.0)
                .map(|t| t.usd / total)
                .unwrap_or(0.0),
            team_read: self
                .team
                .as_ref()
                .map(|t| (t.read(), t.members.len()))
                .unwrap_or((0, 0)),
        })
    }

    /// The teammates' usage, summed over their transcripts.
    pub fn team_usage(&self) -> crate::metrics::Usage {
        let mut u = crate::metrics::Usage::default();
        if let Some(t) = &self.team {
            for m in t.members.values() {
                u.add(&m.agg.total);
            }
        }
        u
    }

    /// `/usage`'s behaviour flags for this session.
    pub fn behaviour_flags(&self) -> crate::metrics::cost::BehaviourFlags {
        let agent_weight: f64 = self
            .agents
            .values()
            .map(|a| crate::metrics::cost::limit_weight(&a.usage, &a.model))
            .sum();
        let active_ms = self
            .session
            .started_at_ms
            .map(|s| self.clock_ms() - s)
            .unwrap_or(0);
        crate::metrics::cost::BehaviourFlags::compute(
            &self.agg,
            agent_weight,
            self.other_live_sessions + 1,
            active_ms,
        )
    }

    /// Read which of cctop's hook events the settings lack (an old install).
    pub fn load_hooks_missing(&mut self) {
        self.hooks_missing = crate::install::hooks_missing_of_install(
            &crate::install::read_settings(&crate::install::settings_path()),
        );
    }

    /// Read the pane marker's `facts` for this session (a fixture has none).
    pub fn load_pane_facts(&mut self) {
        // A marker read that fails (the pane is rewriting it) keeps what was
        // known: the badges do not blink out and back.
        match crate::pane::read_facts(&self.session.session_id) {
            crate::pane::ReadFacts::Facts(f) => self.pane_facts = Some(f),
            crate::pane::ReadFacts::Absent => self.pane_facts = None,
            crate::pane::ReadFacts::Unreadable => {}
        }
    }

    /// Read the autocompact overrides for a live session: the project's
    /// `.claude/settings.local.json` and `.claude/settings.json`, the user's
    /// settings.json, the claude process environment and its
    /// `--autocompact`; price the enabled plugins with the catalog cache.
    pub fn load_autocompact(&mut self) {
        let settings = crate::install::read_settings(&crate::install::settings_path());
        let catalog = std::env::var_os("HOME").and_then(|h| {
            crate::claude_home::read_at(
                &std::path::PathBuf::from(h).join(".claude/plugins/plugin-catalog-cache.json"),
            )
        });
        let claude_json = crate::claude_home::read();
        let model = self.model().unwrap_or("claude-opus-5").to_string();
        self.prefix
            .scan_plugins(&settings, catalog.as_ref(), claude_json.as_ref(), &model);
        if let Some(pid) = self.session.pid {
            (self.claude_env, self.autocompact_flag) =
                crate::procenv::env_and_flag(pid, "--autocompact");
        }
        self.autocompact_from(&settings);
        self.allow_rules = settings
            .get("permissions")
            .and_then(|p| p.get("allow"))
            .and_then(|a| a.as_array())
            .into_iter()
            .flatten()
            .filter_map(|r| r.as_str().map(str::to_string))
            .collect();
    }

    /// The auto-compact window from the settings files again, with the
    /// claude process's variables and flag as last read: `/autocompact
    /// <size>` saves to the settings and applies to the running session,
    /// so the TUI calls this every few seconds; the process is not asked
    /// again (its environment and arguments do not change).
    pub fn refresh_autocompact(&mut self) {
        let settings = crate::install::read_settings(&crate::install::settings_path());
        self.autocompact_from(&settings);
    }

    fn autocompact_from(&mut self, settings: &serde_json::Value) {
        // The project's files over the user's (managed settings are not
        // read); a missing file reads as `{}`, which sets nothing.
        let project = |name: &str| {
            if self.session.cwd.as_os_str().is_empty() {
                serde_json::json!({})
            } else {
                crate::install::read_settings(&self.session.cwd.join(".claude").join(name))
            }
        };
        let (local, shared) = (project("settings.local.json"), project("settings.json"));
        self.autocompact = crate::metrics::context::AutocompactConfig::from_sources(
            &[&local, &shared, settings],
            &self.claude_env,
            self.autocompact_flag.as_deref(),
        );
    }

    /// Context-window view for the current model.
    pub fn context(&self) -> crate::metrics::ContextView {
        self.context_and_bands().0
    }

    /// The view and the bands from one threshold: learned from a
    /// compaction while auto-compact is on, else the one Claude Code
    /// reports, else the bands' own for the auto-compact window in force.
    fn context_and_bands(&self) -> (crate::metrics::ContextView, crate::metrics::context::Bands) {
        use crate::metrics::context::{autocompact_warn, bands, view, ThresholdSource};
        let learned = self
            .model()
            .and_then(|m| self.learned_thresholds.get(m).copied());
        let mut v = view(
            &self.agg,
            self.context_window_exact,
            self.context_size_exact,
            learned,
        );
        // What auto-compaction once did holds only while it is on.
        if self.autocompact.disabled {
            v.threshold_learned = false;
        }
        let aw = self.auto_window();
        let mut b = bands(self.model_window(), aw, &self.autocompact);
        if !v.threshold_learned {
            if let Some(t) = self.reported_threshold() {
                v.threshold = t;
                v.threshold_source = ThresholdSource::Reported;
            } else {
                v.threshold = b.threshold;
                v.threshold_source = aw.source;
            }
        }
        b.threshold = v.threshold;
        b.warn_at = autocompact_warn(v.threshold);
        (v, b)
    }

    /// Show `msg` in the footer for [`TOAST_MS`].
    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), self.now_ms + TOAST_MS));
    }

    /// The toast text if it has not expired.
    pub fn toast_text(&self) -> Option<&str> {
        match &self.toast {
            Some((m, until)) if *until > self.now_ms => Some(m.as_str()),
            _ => None,
        }
    }
}

#[cfg(test)]
pub mod tests_support {
    use super::State;
    use crate::metrics::Pricing;
    use crate::transcript::parse_file;
    use std::path::Path;

    /// The session-a fixture folded into a fresh state.
    pub fn fixture_state() -> State {
        let mut s = State::new(Pricing::bundled());
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
        for l in parse_file(path).unwrap() {
            s.apply(&l);
        }
        s
    }

    /// A state with hooks on and `n` measured Bash(gh api) waits, tool_use_ids `t0..`.
    pub fn state_with_waits(n: usize) -> State {
        let mut s = State::new(Pricing::bundled());
        for i in 0..n {
            for (ev, at) in [("PermissionRequest", 1_000), ("PostToolUse", 6_000)] {
                let p = serde_json::json!({"hook_event_name": ev, "tool_name": "Bash",
                    "tool_use_id": format!("t{i}"), "tool_input": {"command": "gh api x"}});
                s.apply_hook(&crate::hooks::HookEvent::from_stdin(at + i as i64, p).unwrap());
            }
        }
        s
    }

    /// An `llm_request` span for `response_id` with `attempts` attempt events
    /// at 1 s, 2 s, … after a start of 0, ending at `end_s`.
    pub fn llm_span(response_id: &str, attempts: u32, end_s: u64) -> crate::otel::Span {
        crate::otel::Span::LlmRequest {
            ids: crate::otel::SpanIds {
                trace_id: "tr".into(),
                span_id: format!("llm-{response_id}"),
                parent_span_id: None,
                start_ns: 0,
                end_ns: end_s * 1_000_000_000,
            },
            model: None,
            query_source: None,
            response_id: Some(response_id.into()),
            attempts,
            attempt_times_ns: (1..=attempts as u64).map(|i| i * 1_000_000_000).collect(),
            ttft_ms: None,
            first_content_ms: None,
            status_code: None,
            success: Some(true),
            duration_ms: None,
        }
    }

    /// Tool span `tool-i` (carrying `t{i}`) with a permission span under it.
    pub fn trace_spans(sources: &[&str]) -> Vec<crate::otel::Span> {
        use crate::otel::{Span, SpanIds};
        let mut v = Vec::new();
        for (i, src) in sources.iter().enumerate() {
            let ids = |id: String, parent: Option<String>| SpanIds {
                trace_id: "tr".into(),
                span_id: id,
                parent_span_id: parent,
                start_ns: 0,
                end_ns: 3_000_000_000,
            };
            v.push(Span::Tool {
                ids: ids(format!("tool-{i}"), None),
                tool_name: Some("Bash".into()),
                mcp_server: None,
                tool_use_id: Some(format!("t{i}")),
            });
            v.push(Span::Permission {
                ids: ids(format!("perm-{i}"), Some(format!("tool-{i}"))),
                decision: Some("accept".into()),
                source: Some((*src).into()),
                duration_ms: Some(3000),
            });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;

    fn response(at: &str, cache_write_1h: u64) -> Line {
        Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"{at}","message":{{"id":"m-{at}","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":2,"cache_read_input_tokens":100000,"cache_creation_input_tokens":{cache_write_1h},"cache_creation":{{"ephemeral_1h_input_tokens":{cache_write_1h},"ephemeral_5m_input_tokens":0}}}}}}}}"#
        ))
        .unwrap()
    }

    /// Fixture `name` as if every response came from Haiku 5.5, and Claude
    /// Code had written no ledger.
    fn on_haiku(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let text = std::fs::read_to_string(path.join(format!("{name}.jsonl"))).unwrap();
        let mut s = State::new(Pricing::bundled());
        for l in text.lines().filter(|l| !l.contains("\"cost-state\"")) {
            let l = l.replace("claude-opus-5", "claude-haiku-5-5");
            let l = l.replace("claude-sonnet-5", "claude-haiku-5-5");
            s.apply(&crate::transcript::Line::parse(&l).unwrap());
        }
        s
    }

    #[test]
    fn every_figure_of_a_haiku_session_prices_each_request_by_its_own_prompt() {
        let s = on_haiku("session-b");
        let row = s.cost.pricing().price("claude-haiku-5-5").unwrap();
        let long = s.agg.calls.iter().filter(|c| c.context() > 100_000).count();
        assert!(long > 0 && long < s.agg.calls.len(), "both sides: {long}");
        let want: f64 = s
            .agg
            .calls
            .iter()
            .map(|c| row.at(c.context()).cost(&c.usage))
            .sum();
        assert!((s.cost.current().unwrap().usd - want).abs() < 1e-9);
        let turns: f64 = crate::verdict::turn_costs(&s).iter().map(|t| t.1).sum();
        assert!((turns - want).abs() < 1e-9, "{turns} {want}");
        let rows: f64 = crate::ledger::rows(&s)
            .iter()
            .filter_map(|r| r.cost_usd)
            .sum();
        assert!((rows - want).abs() < 1e-9, "{rows} {want}");
    }

    /// A result read again by a prompt of 100 000 tokens and one of 100 001.
    #[test]
    fn the_reread_tax_prices_each_later_call_by_its_own_prompt() {
        let mut s = State::new(Pricing::bundled());
        let call = |id: &str, sec: u32, content: &str, read: u64| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-12-20T10:00:0{sec}Z","message":{{"id":"{id}","model":"claude-haiku-5-5","content":[{content}],"usage":{{"cache_read_input_tokens":{read},"output_tokens":1}}}}}}"#
            )
        };
        let tool = r#"{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/x"}}"#;
        let result = format!(
            r#"{{"type":"user","timestamp":"2026-12-20T10:00:02Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1","content":"{}"}}]}}}}"#,
            "x".repeat(40_000)
        );
        for line in [
            call("m1", 1, tool, 50_000),
            result,
            call("m2", 3, "", 100_000),
            call("m3", 4, "", 100_001),
        ] {
            s.apply(&crate::transcript::Line::parse(&line).unwrap());
        }
        let read = &s.tools.calls[0];
        assert!(read.result_tokens_est > 0);
        let (n, usd) = s.reread_tax(read).unwrap();
        assert_eq!(n, 2);
        let want = read.result_tokens_est as f64 * (0.01 + 0.05) / 1e6;
        assert!((usd - want).abs() < 1e-12, "{usd} {want}");
    }

    #[test]
    fn cache_clock_prefers_a_fresh_shim_sample_and_falls_back_marked_approx() {
        let mut s = State::new(Pricing::bundled());
        let t0 = crate::metrics::cost::parse_ts_ms("2026-01-01T10:00:00Z").unwrap();
        assert_eq!(s.cache_clock(), None, "before the first call");
        s.apply(&response("2026-01-01T10:00:00Z", 5000));
        s.now_ms = t0 + 10 * 60_000;
        // No shim: last call + observed TTL (1 h), marked ≈.
        assert_eq!(
            s.cache_clock(),
            Some(CacheClock {
                remaining_ms: 50 * 60_000,
                approx: true
            })
        );
        assert_eq!(s.cache_warm(), Some((true, true)));
        // A shim sample newer than the last call: its expires_at, exact,
        // and the countdown runs on the clock between rewrites.
        let mut sample = crate::status::Sample::parse(&format!(
            r#"{{"session_id":"s","prompt_cache":{{"warm":true,"ttl":"1h","expires_at":{},"misses":2,"expected_rebuilds":1,"recache_tokens_if_cold":291664,"last_miss_cause":{{"causes":["model_changed"]}},"miss_causes":{{"model_changed":1,"ttl_expired_1h":1}}}},"effort":{{"level":"max"}},"thinking":{{"enabled":true}},"fast_mode":true,"pr":{{"number":7}}}}"#,
            (t0 + 3_600_000) / 1000
        ))
        .unwrap();
        sample.at_ms = t0 + 1_000;
        s.apply_status(&sample, &[]);
        assert!(s.cache.from_shim);
        assert_eq!(s.cache.last_miss_cause.as_deref(), Some("model_changed"));
        assert_eq!(s.cache.misses, 2);
        assert_eq!(s.status_facts.effort_level.as_deref(), Some("max"));
        assert_eq!(s.status_facts.thinking_enabled, Some(true));
        assert!(s.status_facts.fast_mode);
        assert_eq!(s.status_facts.pr_number, Some(7));
        assert_eq!(
            s.cache_clock(),
            Some(CacheClock {
                remaining_ms: 50 * 60_000,
                approx: false
            })
        );
        s.now_ms = t0 + 20 * 60_000;
        assert_eq!(s.cache_clock().unwrap().remaining_ms, 40 * 60_000);
        // A later API call the sample predates: the shim's figure is stale,
        // fall back to the observed TTL, marked ≈.
        s.apply(&response("2026-01-01T10:30:00Z", 0));
        s.now_ms = t0 + 31 * 60_000;
        assert_eq!(
            s.cache_clock(),
            Some(CacheClock {
                remaining_ms: 59 * 60_000,
                approx: true
            })
        );
        // A cold shim sample newer than the last call: cold, exact.
        let mut cold = crate::status::Sample::parse(r#"{"session_id":"s","prompt_cache":{"warm":false,"ttl":"1h","expires_at":null,"recache_tokens_if_cold":300000}}"#).unwrap();
        cold.at_ms = t0 + 31 * 60_000;
        s.apply_status(&cold, &[]);
        assert_eq!(
            s.cache_clock(),
            Some(CacheClock {
                remaining_ms: 0,
                approx: false
            })
        );
        assert_eq!(s.cache_warm(), Some((false, false)));
        assert_eq!(s.cache.recache_tokens_if_cold, 300_000);
    }

    #[test]
    fn status_fields_survive_a_sparse_sample() {
        let mut s = State::new(Pricing::bundled());
        let full = crate::status::Sample::parse(r#"{"session_id":"s","workspace":{"added_dirs":["/a"],"git_worktree":"feat"},"output_style":{"name":"Concise"},"agent":{"name":"reviewer"},"remote":{"session_id":"r-1"},"pr":{"number":1,"url":"u","kind":"github"},"prompt_cache":{"warm":true,"requests":9,"miss_recache_tokens":5,"last_miss_cause":{"causes":["tools_changed"],"tools_added":1,"tools_removed":2,"system_char_delta":-3}}}"#).unwrap();
        s.apply_status(&full, &[]);
        assert_eq!(s.cache.requests, 9);
        assert_eq!(s.cache.miss_recache_tokens, 5);
        assert_eq!(s.cache.last_miss_tools_added, Some(1));
        assert_eq!(s.cache.last_miss_tools_removed, Some(2));
        assert_eq!(s.cache.last_miss_system_delta, Some(-3));
        let sparse = crate::status::Sample::parse(r#"{"session_id":"s"}"#).unwrap();
        s.apply_status(&sparse, &[]);
        let f = &s.status_facts;
        assert_eq!(
            f.workspace.as_ref().unwrap().added_dirs,
            vec!["/a".to_string()]
        );
        assert_eq!(
            f.workspace.as_ref().unwrap().git_worktree.as_deref(),
            Some("feat")
        );
        assert_eq!(f.output_style.as_deref(), Some("Concise"));
        assert_eq!(f.agent_name.as_deref(), Some("reviewer"));
        assert_eq!(f.remote_session_id.as_deref(), Some("r-1"));
        assert_eq!(f.pr_url.as_deref(), Some("u"));
        assert_eq!(f.pr_kind.as_deref(), Some("github"));
    }

    #[test]
    fn spend_limit_follows_latest() {
        let mut s = State::new(Pricing::bundled());
        let a = crate::status::Sample::parse(r#"{"session_id":"s","rate_limits":{"five_hour":{"used_percentage":1},"seven_day":{"used_percentage":1},"spend_limit":{"used_percentage":82,"resets_at":1790000000,"used_usd":412.0,"limit_usd":500.0,"period":"monthly"}}}"#).unwrap();
        s.apply_status(&a, &[]);
        let f = &s.status_facts;
        assert_eq!(f.spend_limit_usd, Some((412.0, Some(500.0))));
        assert_eq!(f.spend_limit_period.as_deref(), Some("monthly"));
        assert_eq!(f.spend_limit_resets_at_ms, Some(1_790_000_000_000));
        let b = crate::status::Sample::parse(r#"{"session_id":"s","rate_limits":{"five_hour":{"used_percentage":1},"seven_day":{"used_percentage":1}}}"#).unwrap();
        s.apply_status(&b, &[]);
        let f = &s.status_facts;
        assert_eq!(f.spend_limit_usd, None);
        assert_eq!(f.spend_limit_pct, None);
        assert_eq!(f.spend_limit_period, None);
        assert_eq!(f.spend_limit_resets_at_ms, None);
    }

    /// The main-transcript side of an agent: its `Agent` launch (the call
    /// and the `async_launched` result) and the notification that ends it.
    fn launch(agent_id: &str, tool_use_id: &str, at: &str) -> [Line; 2] {
        [
            Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"{at}","message":{{"id":"m-{tool_use_id}","model":"claude-opus-5","content":[{{"type":"tool_use","id":"{tool_use_id}","name":"Agent","input":{{"subagent_type":"Explore","description":"d","prompt":"p"}}}}],"usage":{{"output_tokens":10}}}}}}"#
            ))
            .unwrap(),
            Line::parse(&format!(
                r#"{{"type":"user","timestamp":"{at}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{tool_use_id}","content":"launched"}}]}},"toolUseResult":{{"status":"async_launched","isAsync":true,"agentId":"{agent_id}","resolvedModel":"claude-haiku-4-5-20251001","outputFile":"/tmp/o","description":"d","prompt":"p"}}}}"#
            ))
            .unwrap(),
        ]
    }

    fn notification_text(task_id: &str, tool_use_id: Option<&str>, status: &str) -> String {
        let tu = tool_use_id
            .map(|t| format!("<tool-use-id>{t}</tool-use-id>"))
            .unwrap_or_default();
        format!(
            "<task-notification><task-id>{task_id}</task-id>{tu}<output-file>/tmp/o</output-file><status>{status}</status><summary>s</summary><result>four</result></task-notification>"
        )
    }

    #[test]
    fn task_notifications_reach_agents_by_every_delivery_and_shell_tasks_never_do() {
        let mut s = State::new(Pricing::bundled());
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","promptSource":"typed","origin":{"kind":"human"},"message":{"role":"user","content":"go"}}"#).unwrap());
        for l in launch("0000000000000000a", "toolu_a", "2026-01-01T00:00:01Z") {
            s.apply(&l);
        }
        // The launch alone makes a placeholder with the call's type, the
        // resolved model, the tool_use id and the launching turn.
        let a = &s.agents["0000000000000000a"];
        assert_eq!(a.agent_type, "Explore");
        assert_eq!(a.model, "claude-haiku-4-5-20251001");
        assert_eq!(a.tool_use_id.as_deref(), Some("toolu_a"));
        assert_eq!(a.launched_turn, Some(1));
        assert_eq!(a.notified, None);
        assert!(s.agent_links["0000000000000000a"].spawned);

        // 1. As a user line.
        let text = notification_text("0000000000000000a", Some("toolu_a"), "completed");
        s.apply(&Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:01:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        let n = s.agents["0000000000000000a"].notified.clone().unwrap();
        assert_eq!(n.status, crate::transcript::TaskStatus::Completed);
        assert_eq!(n.result_chars, Some(4));

        // 2. As a queue operation (the model was busy) and 3. the queued
        // command it becomes — the same notification, keyed by task id.
        for l in launch("0000000000000000b", "toolu_b", "2026-01-01T00:02:00Z") {
            s.apply(&l);
        }
        let text = notification_text("0000000000000000b", Some("toolu_b"), "killed");
        s.apply(&Line::parse(&format!(
            r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"2026-01-01T00:03:00Z","content":{}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        assert_eq!(
            s.agents["0000000000000000b"]
                .notified
                .as_ref()
                .unwrap()
                .status,
            crate::transcript::TaskStatus::Killed
        );
        s.apply(&Line::parse(&format!(
            r#"{{"type":"attachment","timestamp":"2026-01-01T00:03:01Z","attachment":{{"type":"queued_command","prompt":{},"commandMode":"prompt","origin":{{"kind":"task-notification"}}}}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        assert_eq!(
            s.agent_links.len(),
            2,
            "a repeat overwrites, never duplicates"
        );

        // A background shell command's notification: the launching call was
        // a Bash, so no agent, no link.
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:04:00Z","message":{"id":"m-sh","model":"claude-opus-5","content":[{"type":"tool_use","id":"toolu_sh","name":"Bash","input":{"command":"make check","run_in_background":true}}],"usage":{"output_tokens":10}}}"#).unwrap());
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:04:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_sh","content":"bg"}]}}"#).unwrap());
        let text = notification_text("baqaldmpb", Some("toolu_sh"), "failed");
        s.apply(&Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:05:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        assert_eq!(s.agents.len(), 2);
        assert!(!s.agent_links.contains_key("baqaldmpb"));
        // One with no tool_use id and no launch in the transcript: not an
        // agent by its id shape either.
        let text = notification_text("xyz123abc", None, "completed");
        s.apply(&Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:06:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        assert_eq!(s.agent_links.len(), 2);
        // An agent-shaped id with no launch seen (a cut transcript): the
        // link waits, no placeholder.
        let text = notification_text("0000000000000000c", None, "completed");
        s.apply(&Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:07:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(&text).unwrap()
        )).unwrap());
        assert!(s.agent_links.contains_key("0000000000000000c"));
        assert!(!s.agents.contains_key("0000000000000000c"));

        // The watcher's agents replace the placeholders; the links follow.
        let mut fresh = std::collections::BTreeMap::new();
        for id in [
            "0000000000000000a",
            "0000000000000000b",
            "0000000000000000c",
        ] {
            fresh.insert(
                id.to_string(),
                crate::agents::Agent::new(
                    id,
                    crate::agents::Meta {
                        agent_type: "Explore".into(),
                        ..Default::default()
                    },
                ),
            );
        }
        s.merge_agents(&fresh);
        assert_eq!(
            s.agents["0000000000000000a"]
                .notified
                .as_ref()
                .unwrap()
                .status,
            crate::transcript::TaskStatus::Completed
        );
        assert_eq!(
            s.agents["0000000000000000b"]
                .notified
                .as_ref()
                .unwrap()
                .status,
            crate::transcript::TaskStatus::Killed
        );
        assert_eq!(
            s.agents["0000000000000000b"].launched_turn,
            Some(2),
            "launched after the first notification's machine turn"
        );
        assert_eq!(
            s.agents["0000000000000000c"]
                .notified
                .as_ref()
                .unwrap()
                .status,
            crate::transcript::TaskStatus::Completed,
            "the waiting link attaches when the agent appears"
        );
    }

    /// Its turn comes with the call's result; until then the agent's meta file
    /// names the call.
    #[test]
    fn a_helper_claude_waits_for_has_its_turn() {
        use crate::files_page::tests_support::{at, session};
        let mut s = session(3, |s, t| {
            if t == 3 {
                s.apply(&launch("0000000000000000a", "toolu_a", &at(t, 9))[0]);
            }
        });
        let mut a = crate::advisor::rules::witness::costly_agent("0000000000000000a");
        assert_eq!(s.turn_of_agent(&a), None);
        a.tool_use_id = Some("toolu_a".into());
        assert_eq!(s.turn_of_agent(&a), Some(3));
        let before = crate::verdict::turn_costs(&s);
        s.agents.insert(a.id.clone(), a.clone());
        let check = |s: &State| {
            let costs = crate::verdict::turn_costs(s);
            assert_eq!(costs[..2], before[..2]);
            assert!(costs[2].1 > before[2].1 + 1.0, "{costs:?}");
            let page = serde_json::to_string(&crate::overview_page::page(s, 14)).unwrap();
            assert!(page.contains("1 helper"), "{page}");
        };
        check(&s);
        s.apply(&launch("0000000000000000a", "toolu_a", &at(3, 55))[1]);
        assert_eq!(s.agents[&a.id].launched_turn, Some(3));
        check(&s);
        // Started by a workflow, not by an `Agent` call.
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:03:56Z","message":{"id":"m-wf","model":"claude-opus-5","content":[{"type":"tool_use","id":"toolu_wf","name":"Workflow","input":{}}],"usage":{"output_tokens":10}}}"#).unwrap());
        a.tool_use_id = Some("toolu_wf".into());
        assert_eq!(s.turn_of_agent(&a), None);
    }

    #[test]
    fn workflow_notifications_are_keyed_by_run() {
        let mut s = State::new(Pricing::bundled());
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"id":"m-wf","model":"claude-opus-5","content":[{"type":"tool_use","id":"toolu_wf","name":"Workflow","input":{"script":"x"}}],"usage":{"output_tokens":10}}}"#).unwrap());
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_wf","content":"launched"}]},"toolUseResult":{"status":"async_launched","taskId":"wquxwsh3","taskType":"workflow","workflowName":"review","runId":"wf_89cf8717-8a9","summary":"s","transcriptDir":"/d","scriptPath":"/s"}}"#).unwrap());
        assert_eq!(
            s.tools.workflow_launches,
            vec![crate::tools::WorkflowLaunch {
                tool_use_id: "toolu_wf".to_string(),
                task_id: Some("wquxwsh3".to_string()),
                run_id: Some("wf_89cf8717-8a9".to_string()),
                name: Some("review".to_string()),
                at_ms: crate::metrics::cost::parse_ts_ms("2026-01-01T00:00:01Z"),
            }]
        );
        let text = "<task-notification><task-id>wquxwsh3</task-id><tool-use-id>toolu_wf</tool-use-id><status>completed</status><summary>s</summary><result>r</result><usage><agent_count>9</agent_count><agents_done>7</agents_done><agents_error>2</agents_error><agents_skipped>0</agents_skipped><agents_empty_result>1</agents_empty_result><subagent_tokens>5</subagent_tokens><tool_uses>3</tool_uses><duration_ms>9</duration_ms></usage></task-notification>";
        s.apply(&Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:09:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(text).unwrap()
        )).unwrap());
        let n = &s.workflow_notifications["wf_89cf8717-8a9"];
        assert_eq!(n.workflow.unwrap().empty_result, 1);
        assert_eq!(
            s.workflow_notified_at.get("wf_89cf8717-8a9").copied(),
            crate::metrics::cost::parse_ts_ms("2026-01-01T00:09:00Z"),
            "keyed like the notification, at the line's time"
        );
        assert!(s.agents.is_empty(), "a workflow run is not an agent");
    }

    fn spool_at(at_ms: i64, tokens: u64) -> crate::context_spool::SpoolCapture {
        crate::context_spool::SpoolCapture {
            at_ms,
            capture: crate::transcript::ContextCapture {
                used_tokens: tokens,
                window_tokens: 1_000_000,
                ..Default::default()
            },
        }
    }

    use crate::load::test_support::state_at;
    use crate::metrics::context::{AutocompactConfig, ThresholdSource, WindowSource};
    use std::collections::BTreeMap;

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.jsonl"))
    }
    fn env(k: &str, v: &str) -> BTreeMap<String, String> {
        BTreeMap::from([(k.to_string(), v.to_string())])
    }

    fn spool_with(at_ms: i64, threshold: u64) -> crate::context_spool::SpoolCapture {
        let mut sp = spool_at(at_ms, 148_000);
        sp.capture.autocompact_threshold = Some(threshold);
        sp
    }

    #[test]
    fn claude_codes_own_threshold_wins_over_every_source_but_a_learned_one() {
        let (_a, mut s) = state_at("session-r", "2.1.353");
        let last = s.agg.calls.last().unwrap().at_ms.unwrap();
        let sp = spool_with(last + 1, 467_000);
        s.apply_context_spool(sp.clone());
        s.autocompact = AutocompactConfig::from_sources(
            &[],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "1M"),
            None,
        );
        let v = s.context();
        assert_eq!(
            (v.threshold, v.threshold_source),
            (467_000, ThresholdSource::Reported)
        );
        assert!(!v.threshold_estimate());
        assert_eq!(s.reported_threshold(), Some(467_000));
        // Claude Code's own figure: the turns until it are not "est" any
        // more (the registry's est column), in the query and the TUI alike.
        assert!(v.threshold_known());
        let q = crate::query::answer(&s, "summary", 30).unwrap();
        assert_eq!(
            q["context"]["turns_until_compaction"]["approx"],
            serde_json::json!(false),
            "{}",
            q["context"]
        );
        // before the first call: not anchored, ignored
        let mut early = sp.clone();
        early.at_ms = 0;
        s.apply_context_spool(early);
        assert_eq!(s.context().threshold, 967_000);
        // a learned threshold still wins
        let (_b, mut s) = state_at("session-b", "2.1.353");
        let last = s.agg.calls.last().unwrap().at_ms.unwrap();
        s.apply_context_spool(spool_with(last + 1, 467_000));
        assert_eq!(
            (s.context().threshold, s.context().threshold_source),
            (567_672, ThresholdSource::Learned)
        );
    }

    #[test]
    fn the_latest_auto_compaction_teaches_the_threshold() {
        // A session resumed above 400K compacts at ≈967k, then Claude Code
        // is back on 400K (or the person lowered the window): the second
        // auto-compaction, at 367k, is where it compacts now (#95).
        let line = |l: String| Line::parse(&l).unwrap();
        let call = |at: &str, id: &str, read: u64| {
            line(format!(
                r#"{{"type":"assistant","version":"2.1.353","timestamp":"2026-01-01T00:00:{at}Z","message":{{"id":"{id}","model":"claude-opus-5-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":5,"cache_read_input_tokens":{read},"output_tokens":10}}}}}}"#
            ))
        };
        let boundary = |at: &str, pre: u64| {
            line(format!(
                r#"{{"type":"system","subtype":"compact_boundary","version":"2.1.353","timestamp":"2026-01-01T00:00:{at}Z","compactMetadata":{{"trigger":"auto","preTokens":{pre},"postTokens":20000,"durationMs":9000}}}}"#
            ))
        };
        let mut s = State::new(Pricing::default());
        s.apply(&call("01", "m1", 967_000));
        s.apply(&boundary("02", 967_000));
        s.apply(&call("03", "m2", 367_000));
        s.apply(&boundary("04", 367_000));
        s.apply(&call("05", "m3", 30_000));
        let v = s.context();
        assert_eq!(
            (v.threshold, v.threshold_source),
            (367_000, ThresholdSource::Learned)
        );
        // The PreCompact hook the same way.
        let mut s = State::new(Pricing::default());
        for (at, size) in [(1_000, 967_000), (3_000, 367_000)] {
            s.apply(&call(
                &format!("{:02}", at / 1_000),
                &format!("h{at}"),
                size,
            ));
            s.apply_hook(&crate::hooks::HookEvent {
                at: at + 500,
                event: "PreCompact".into(),
                session_id: "s".into(),
                tool_use_id: None,
                tool_name: None,
                payload: serde_json::json!({ "trigger": "auto" }),
            });
        }
        assert_eq!(s.learned_thresholds.get("claude-opus-5-5"), Some(&367_005));
    }

    #[test]
    fn only_an_auto_compaction_teaches_the_threshold() {
        // 2.1.353, Opus 5.5: a /compact at 150k says nothing about where
        // Claude Code compacts on its own; the default (≈367k) stays.
        let line = |l: String| Line::parse(&l).unwrap();
        let call = |at: &str, id: &str, read: u64| {
            line(format!(
                r#"{{"type":"assistant","version":"2.1.353","timestamp":"2026-01-01T00:00:{at}Z","message":{{"id":"{id}","model":"claude-opus-5-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":5,"cache_read_input_tokens":{read},"output_tokens":10}}}}}}"#
            ))
        };
        let boundary = |trigger: &str| {
            line(format!(
                r#"{{"type":"system","subtype":"compact_boundary","version":"2.1.353","timestamp":"2026-01-01T00:00:02Z","compactMetadata":{{"trigger":"{trigger}","preTokens":150000,"postTokens":20000,"durationMs":9000}}}}"#
            ))
        };
        for (trigger, want) in [
            ("manual", (367_000, ThresholdSource::Auto)),
            ("auto", (150_000, ThresholdSource::Learned)),
        ] {
            let mut s = State::new(Pricing::default());
            s.apply(&call("01", "m1", 150_000));
            s.apply(&boundary(trigger));
            s.apply(&call("03", "m2", 40_000));
            let v = s.context();
            assert_eq!(v.compactions.len(), 1, "{trigger}: still a compaction");
            assert_eq!((v.threshold, v.threshold_source), want, "{trigger}");
            assert_eq!(s.bands().threshold, want.0, "{trigger}");
            // Auto-compact off now: what it once did is no threshold.
            let mut off = s.clone();
            off.autocompact.disabled = true;
            let mut fresh = State::new(Pricing::default());
            fresh.autocompact.disabled = true;
            fresh.apply(&call("01", "m1", 150_000));
            let (v, f) = (off.context(), fresh.context());
            assert_ne!(v.threshold_source, ThresholdSource::Learned, "{trigger}");
            assert_eq!(
                (v.threshold, v.threshold_source),
                (f.threshold, f.threshold_source)
            );
            assert_eq!(off.bands().threshold, fresh.bands().threshold, "{trigger}");
        }
        // The PreCompact hook: only `trigger: auto` is learned.
        for (trigger, learned) in [("manual", None), ("auto", Some(&150_005))] {
            let mut s = State::new(Pricing::default());
            s.apply(&call("01", "m1", 150_000));
            s.apply_hook(&crate::hooks::HookEvent {
                at: 2_000,
                event: "PreCompact".into(),
                session_id: "s".into(),
                tool_use_id: None,
                tool_name: None,
                payload: serde_json::json!({ "trigger": trigger }),
            });
            assert_eq!(
                s.learned_thresholds.get("claude-opus-5-5"),
                learned,
                "{trigger}"
            );
        }
        // Fixture C (2.1.258): a drop cctop infers is no proof Claude Code
        // compacted on its own, so its 171k is not the threshold.
        let c = fixture("session-c");
        let s = crate::load::state_from(&c, SessionInfo::from_fixture(&c));
        let v = s.context();
        assert!(v.compactions_heuristic && !v.compactions.is_empty());
        assert_ne!(v.threshold_source, ThresholdSource::Learned);
        assert_eq!(v.threshold, 967_000);
    }

    #[test]
    fn the_bands_follow_the_threshold_the_context_view_shows() {
        // Fixture R: Sonnet 5.5, 148k, cctop's own default 367k on 2.1.353.
        let (_a, mut s) = state_at("session-r", "2.1.353");
        assert_eq!(
            crate::coach::context_light(&s).level,
            crate::coach::Level::Quiet
        );
        let last = s.agg.calls.last().unwrap().at_ms.unwrap();
        // Claude Code reports 160k: 148k is inside its warn band.
        s.apply_context_spool(spool_with(last + 1, 160_000));
        assert_eq!(s.context().threshold, 160_000);
        let b = s.bands();
        assert_eq!((b.threshold, b.warn_at), (160_000, 140_000));
        assert_eq!(b.band(148_000), crate::metrics::context::Band::Warn);
        assert_eq!(
            crate::coach::context_light(&s).level,
            crate::coach::Level::Act
        );
        // ... and 967k: the bands do not keep the 367k default.
        s.apply_context_spool(spool_with(last + 1, 967_000));
        let b = s.bands();
        assert_eq!((b.threshold, b.warn_at), (967_000, 947_000));
        assert_eq!(b.footer(148_000), "84% until auto-compact");
        // A learned threshold: fixture B auto-compacted at 567,672.
        let (_b, s) = state_at("session-b", "2.1.353");
        assert_eq!(s.context().threshold, 567_672);
        let b = s.bands();
        assert_eq!((b.threshold, b.warn_at), (567_672, 547_672));
    }

    #[test]
    fn a_spool_written_under_another_model_is_not_claude_codes_figure_now() {
        let mut s = with_calls(&[(1, 1000), (2, 3000)]);
        s.agg.calls[0].model = "a".into();
        s.agg.calls[1].model = "b".into();
        s.agg.model = Some("b".into());
        s.apply_context_spool(spool_with(2000, 467_000));
        assert_eq!(s.reported_threshold(), None);
        assert_ne!(s.context().threshold_source, ThresholdSource::Reported);
        s.apply_context_spool(spool_with(4000, 467_000));
        assert_eq!(s.reported_threshold(), Some(467_000));
        assert_eq!(s.context().threshold, 467_000);
    }

    #[test]
    fn the_default_threshold_follows_model_and_claude_code() {
        // Fixture R: Sonnet 5.5, 1M, 148k, no compaction.
        let (_a, s) = state_at("session-r", "2.1.353");
        let v = s.context();
        assert_eq!(
            (v.threshold, v.threshold_source),
            (367_000, ThresholdSource::Auto)
        );
        assert!(v.threshold_estimate());
        assert_eq!(v.threshold_mark(), "≈");
        assert_eq!(s.bands().warn_at, 347_000);
        let (_a, s) = state_at("session-r", "2.1.333");
        let v = s.context();
        assert_eq!(
            (v.threshold, v.threshold_source),
            (967_000, ThresholdSource::ModelWindow)
        );
        assert!(!v.threshold_estimate());
        assert_eq!(v.threshold_mark(), "");
        // A 200k model: default_window gives Haiku 4.5 200k, so 180k − 13k.
        let mut s = State::new(Pricing::default());
        s.agg.model = Some("claude-haiku-4-5-20251001".into());
        s.agg.latest_version = Some("2.1.353".into());
        assert_eq!(s.context().threshold, 167_000);
    }

    #[test]
    fn a_configured_window_applies_to_the_session() {
        let (_a, mut s) = state_at("session-r", "2.1.353");
        s.autocompact = AutocompactConfig::from_sources(
            &[],
            &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "1M"),
            None,
        );
        assert_eq!(s.context().threshold, 967_000);
        assert!(!s.context().threshold_estimate());
        let user = serde_json::json!({"modelSettings": {"claude-sonnet-5-5": {"autoCompactWindow": 400000}}});
        s.autocompact = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), None);
        assert_eq!(
            s.context().threshold_source,
            ThresholdSource::Configured(WindowSource::ModelSettings)
        );
        assert_eq!(s.context().threshold, 367_000);
    }

    #[test]
    fn a_window_saved_mid_session_is_read_again_without_the_process() {
        // `/autocompact <size>` saves to the settings and applies at once:
        // re-reading the files (not the claude process) picks it up (#95).
        let (at, mut s) = state_at("session-r", "2.1.353");
        s.session.cwd = at.dir.clone();
        let file = at.dir.join(".claude").join("settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let set = |n: u64| {
            std::fs::write(&file, format!(r#"{{"autoCompactWindow":{n}}}"#)).unwrap();
        };
        s.autocompact_flag = Some("600k".into());
        set(400_000);
        s.refresh_autocompact();
        assert_eq!(s.context().threshold, 567_000, "the flag beats the files");
        s.autocompact_flag = None;
        s.refresh_autocompact();
        assert_eq!(s.context().threshold, 367_000);
        set(1_000_000);
        s.refresh_autocompact();
        assert_eq!(
            (s.context().threshold, s.context().threshold_source),
            (967_000, ThresholdSource::Configured(WindowSource::Settings))
        );
    }

    #[test]
    fn a_session_past_the_auto_point_expects_1m() {
        // Fixture W: Fable 5.1, 758k, never compacted: it ran far past 367k.
        let (_a, s) = state_at("session-w", "2.1.353");
        let v = s.context();
        assert_eq!(
            (v.threshold, v.threshold_source),
            (967_000, ThresholdSource::AutoRaised)
        );
        assert!(v.threshold_estimate());
        assert_eq!(s.bands().threshold, 967_000);
        // fixture A (Sonnet 5, 396k, no compaction) too
        let (_a, s) = state_at("session-a", "2.1.353");
        assert_eq!(s.context().threshold, 967_000);
    }

    #[test]
    fn a_learned_threshold_wins_over_every_default() {
        // Fixture B auto-compacted at 567,672; T at 375,502.
        for (name, learned) in [("session-b", 567_672), ("session-t", 375_502)] {
            let (_a, mut s) = state_at(name, "2.1.353");
            for cfg in [
                AutocompactConfig::default(),
                AutocompactConfig::from_sources(
                    &[],
                    &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"),
                    None,
                ),
                AutocompactConfig::from_sources(&[], &BTreeMap::new(), Some("1M")),
            ] {
                s.autocompact = cfg;
                let v = s.context();
                assert_eq!(
                    (v.threshold, v.threshold_source),
                    (learned, ThresholdSource::Learned),
                    "{name}"
                );
                assert!(!v.threshold_estimate());
            }
        }
    }

    #[test]
    fn the_newest_claude_code_decides_the_default() {
        // A session started on 2.1.320 and resumed on 2.1.353: the first is
        // kept as `version`, the newest as `latest_version`, and the default
        // follows the newest.
        let mut s = State::new(Pricing::default());
        for (v, at) in [("2.1.320", "00:00:01"), ("2.1.353", "00:00:02")] {
            s.apply(&Line::parse(&format!(
                r#"{{"type":"user","version":"{v}","timestamp":"2026-01-01T{at}Z","message":{{"role":"user","content":"x"}}}}"#
            )).unwrap());
        }
        s.agg.model = Some("claude-opus-5-5".into());
        assert_eq!(s.agg.version.as_deref(), Some("2.1.320"));
        assert_eq!(s.agg.latest_version.as_deref(), Some("2.1.353"));
        assert_eq!(s.claude_version(), Some("2.1.353"));
        assert_eq!(s.context().threshold, 367_000);
        // Fixture B opens and ends on 2.1.270 (the older lines sit between).
        let s = crate::load::state_from(
            &fixture("session-b"),
            SessionInfo::from_fixture(&fixture("session-b")),
        );
        assert_eq!(s.agg.latest_version.as_deref(), Some("2.1.270"));
        // the status line's version wins
        let mut s = State::new(Pricing::default());
        s.agg.latest_version = Some("2.1.330".into());
        s.status_facts.version = Some("2.1.353".into());
        assert_eq!(s.claude_version(), Some("2.1.353"));
    }

    fn with_calls(times: &[(usize, i64)]) -> State {
        let mut s = State::new(Pricing::default());
        for (turn, at) in times {
            s.agg.calls.push(crate::metrics::usage::CallRecord {
                turn: *turn,
                at_ms: Some(*at),
                model: "m".into(),
                usage: Default::default(),
                machine: false,
            });
        }
        s
    }

    #[test]
    fn anchors_to_previous_call() {
        let mut s = with_calls(&[(1, 1000), (2, 2000), (3, 3000)]);
        s.apply_context_spool(spool_at(2500, 50_000));
        let (c, turn, src, at) = s.context_capture().unwrap();
        assert_eq!(
            (c.used_tokens, turn, src, at),
            (50_000, 2, CaptureSource::Spool, 2500)
        );
    }

    #[test]
    fn before_first_call() {
        let mut s = with_calls(&[(1, 1000)]);
        s.apply_context_spool(spool_at(500, 1));
        assert!(s.context_capture().is_none());
        State::new(Pricing::default()).apply_context_spool(spool_at(500, 1));
    }

    #[test]
    fn newer_wins_both_orders() {
        let mut s = with_calls(&[(1, 1000), (2, 5000)]);
        s.prefix.context_capture = Some(crate::transcript::ContextCapture {
            used_tokens: 7,
            ..Default::default()
        });
        s.prefix.context_capture_at_ms = Some(3000);
        s.apply_context_spool(spool_at(4000, 9));
        assert_eq!(s.context_capture().unwrap().2, CaptureSource::Spool);
        s.prefix.context_capture_at_ms = Some(4500);
        let (c, _, src, at) = s.context_capture().unwrap();
        assert_eq!(
            (c.used_tokens, src, at),
            (7, CaptureSource::Transcript, 4500)
        );
    }

    #[test]
    fn stale_after_compaction_ignored() {
        let mut s = with_calls(&[(1, 1_000), (2, 1_785_000_000_000)]);
        s.agg.boundaries.push(crate::metrics::usage::Boundary {
            at: Some("2026-08-01T00:00:00.000Z".into()),
            turn: 2,
            kind: crate::metrics::usage::BoundaryKind::Compact,
        });
        let boundary = crate::metrics::cost::parse_ts_ms("2026-08-01T00:00:00.000Z").unwrap();
        s.apply_context_spool(spool_at(boundary - 1, 1));
        assert!(s.context_capture().is_none());
        // Written just after the compaction: counts.
        s.agg.calls.push(crate::metrics::usage::CallRecord {
            turn: 2,
            at_ms: Some(boundary + 500),
            model: "m".into(),
            usage: Default::default(),
            machine: false,
        });
        s.apply_context_spool(spool_at(boundary + 1000, 2));
        assert_eq!(s.context_capture().unwrap().0.used_tokens, 2);
    }

    #[test]
    fn apply_then_boundary_hides_the_spool() {
        let mut s = with_calls(&[(1, 1_000)]);
        s.apply_context_spool(spool_at(2_000, 5));
        assert!(s.context_capture().is_some());
        s.agg.boundaries.push(crate::metrics::usage::Boundary {
            at: Some("2026-08-01T00:00:00.000Z".into()),
            turn: 2,
            kind: crate::metrics::usage::BoundaryKind::Compact,
        });
        assert!(s.context_capture().is_none());
    }

    #[test]
    fn spool_before_its_call_anchors_once_the_call_arrives() {
        let mut s = State::new(Pricing::default());
        s.apply_context_spool(spool_at(2_000, 5));
        assert!(s.context_capture().is_none());
        s.agg.calls.push(crate::metrics::usage::CallRecord {
            turn: 4,
            at_ms: Some(1_500),
            model: "m".into(),
            usage: Default::default(),
            machine: false,
        });
        assert_eq!(s.context_capture().unwrap().1, 4);
    }

    #[test]
    fn lagging_tailer_reanchors() {
        let mut s = with_calls(&[(1, 1_000)]);
        s.apply_context_spool(spool_at(3_000, 5));
        assert_eq!(s.context_capture().unwrap().1, 1);
        s.agg.calls.push(crate::metrics::usage::CallRecord {
            turn: 2,
            at_ms: Some(2_900),
            model: "m".into(),
            usage: Default::default(),
            machine: false,
        });
        assert_eq!(s.context_capture().unwrap().1, 2);
    }

    #[test]
    fn a_plugin_notification_is_not_claude_codes_attention_request() {
        let mut s = State::new(Pricing::bundled());
        let ev = |payload: serde_json::Value| crate::hooks::HookEvent {
            at: 5_000,
            event: "Notification".into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload,
        };
        // What `$.ui.notify` raises: the person's Notification hooks see it,
        // marked by `plugin_notification`, and it changes nothing here.
        s.apply_hook(&ev(serde_json::json!({
            "notification_type": "permission_prompt",
            "message": "▸ Rate limit",
            "plugin_notification": {"plugin": "cctop"}
        })));
        assert!(!s.session.permission_pending);
        assert!(s.session.notification.is_none());
        assert!(s.events.is_empty());
        // Claude Code's own still counts.
        s.apply_hook(&ev(
            serde_json::json!({"notification_type": "permission_prompt", "message": "needs you"}),
        ));
        assert!(s.session.permission_pending);
        assert!(s.session.notification.is_some());
    }

    #[test]
    fn permission_spans_join_through_the_parent_tool_span() {
        use super::tests_support::{state_with_waits, trace_spans};
        let mut s = state_with_waits(3);
        assert!(s.permission_split().is_none(), "no traces: nothing new");
        let data = crate::otel::SessionData {
            spans: trace_spans(&["user_permanent", "config", "weird"]).into(),
            ..Default::default()
        };
        s.apply_otel(&data);
        let r = &s.session.permission_records;
        assert_eq!(r[0].source.as_deref(), Some("user_permanent"));
        assert_eq!(r[0].decision.as_deref(), Some("accept"));
        assert_eq!(r[1].source.as_deref(), Some("config"));
        assert_eq!(
            s.permission_split(),
            Some((3, vec![("you", 1), ("rule", 1), ("other", 1)]))
        );
    }

    #[test]
    fn every_user_source_of_2_1_332_is_the_person() {
        for s in [
            "user",
            "user_temporary",
            "user_permanent",
            "user_reject",
            "user_abort",
        ] {
            assert_eq!(decider_group(s), "you", "{s}");
        }
        assert_eq!(decider_group("username"), "other");
        assert_eq!(decider_group("config"), "rule");
    }

    #[test]
    fn a_permission_span_before_its_parent_joins_on_the_next_batch() {
        use super::tests_support::{state_with_waits, trace_spans};
        let mut s = state_with_waits(1);
        let both = trace_spans(&["classifier"]);
        // Batch 1: the child only.
        let mut data = crate::otel::SessionData {
            spans: both[1..].iter().cloned().collect(),
            ..Default::default()
        };
        s.apply_otel(&data);
        assert!(s.session.permission_records[0].source.is_none());
        assert!(s.permission_split().is_none());
        // Batch 2: the parent arrives.
        data.spans.push_front(both[0].clone());
        s.apply_otel(&data);
        assert_eq!(
            s.session.permission_records[0].source.as_deref(),
            Some("classifier")
        );
        assert_eq!(s.permission_split(), Some((1, vec![("classifier", 1)])));
    }

    #[test]
    fn without_hooks_only_real_waits_count() {
        use super::tests_support::trace_spans;
        use crate::otel::Span;
        let mut s = State::new(Pricing::bundled());
        let mut spans = trace_spans(&["user_temporary", "config", "config"]);
        // The auto-allowed call (config, zero duration) is not a wait.
        for sp in &mut spans {
            if let Span::Permission {
                ids, duration_ms, ..
            } = sp
            {
                if ids.span_id == "perm-1" {
                    ids.end_ns = ids.start_ns;
                    *duration_ms = Some(0);
                }
            }
        }
        s.apply_otel(&crate::otel::SessionData {
            spans: spans.into(),
            ..Default::default()
        });
        // user (a person) + the config span that lasted; the instant one is out.
        assert_eq!(
            s.permission_split(),
            Some((2, vec![("you", 1), ("rule", 1)]))
        );
    }

    fn two_responses() -> State {
        let mut s = State::new(Pricing::bundled());
        s.apply(
            &Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:00:00Z","message":{"role":"user","content":"go"}}"#)
                .unwrap(),
        );
        for (id, req) in [("m1", "req_1"), ("m2", "req_2")] {
            s.apply(&Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"2026-01-01T10:00:05Z","requestId":"{req}","message":{{"id":"{id}","model":"claude-opus-5","content":[{{"type":"text","text":"ok"}}],"usage":{{"input_tokens":1}}}}}}"#
            ))
            .unwrap());
        }
        s
    }

    #[test]
    fn retries_join_by_request_id_and_sum_the_time_they_added() {
        use super::tests_support::llm_span;
        let mut s = two_responses();
        let turn = s.agg.current_turn().unwrap().clone();
        assert_eq!(turn.request_ids, ["req_1", "req_2"]);
        assert_eq!(s.turn_retries(&turn), None, "no traces: nothing");
        let spans = vec![
            llm_span("req_1", 3, 16), // 2 retries; last attempt starts at 3 s → +3 s
            llm_span("req_2", 2, 12), // 1 retry; last attempt starts at 2 s → +2 s
            llm_span("req_9", 4, 99), // another turn's request: ignored
        ];
        s.apply_otel(&crate::otel::SessionData {
            spans: spans.into(),
            ..Default::default()
        });
        assert_eq!(s.turn_retries(&turn), Some((3, 5_000)));
    }

    #[test]
    fn a_request_with_zero_attempt_events_is_one_attempt_and_no_retry() {
        use crate::otel::{ingest_traces, Store};
        use serde_json::json;
        let mut s = two_responses();
        let turn = s.agg.current_turn().unwrap().clone();
        // Built through ingest: a span with no attempt events at all.
        let spans: Vec<_> = ["req_1", "req_2"]
            .iter()
            .enumerate()
            .map(|(i, r)| {
                json!({
                    "traceId": "tr", "spanId": format!("s{i}"), "name": "claude_code.llm_request",
                    "startTimeUnixNano": "0", "endTimeUnixNano": "5000000000",
                    "attributes": [{"key": "gen_ai.response.id", "value": {"stringValue": r}}],
                    "events": []
                })
            })
            .collect();
        let body = json!({"resourceSpans": [{
            "resource": {"attributes": [{"key": "session.id", "value": {"stringValue": "a"}}]},
            "scopeSpans": [{"spans": spans}]
        }]});
        let mut st = Store::default();
        ingest_traces(&mut st, &body);
        let d = st.sessions["a"].clone();
        assert!(matches!(
            &d.spans[0],
            crate::otel::Span::LlmRequest { attempts: 1, .. }
        ));
        s.apply_otel(&d);
        assert_eq!(s.turn_retries(&turn), None);
    }

    #[test]
    fn a_permission_record_after_the_last_batch_joins_without_waiting() {
        use super::tests_support::trace_spans;
        let mut s = State::new(Pricing::bundled());
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user"]).into(),
            ..Default::default()
        });
        for (ev, at) in [("PermissionRequest", 1_000), ("PostToolUse", 6_000)] {
            let p = serde_json::json!({"hook_event_name": ev, "tool_name": "Bash",
                "tool_use_id": "t0", "tool_input": {"command": "gh api x"}});
            s.apply_hook(&crate::hooks::HookEvent::from_stdin(at, p).unwrap());
        }
        assert_eq!(
            s.session.permission_records[0].source.as_deref(),
            Some("user")
        );
    }

    #[test]
    fn huge_wire_durations_saturate_instead_of_overflowing() {
        let mut s = hooked_state();
        apply_hooks(
            &mut s,
            vec![
                hook_span("Stop", 5, u64::MAX),
                hook_span("Stop", 6, u64::MAX),
                hook_span("Notification", 7, 10),
            ],
        );
        let (total, by) = s.hook_overhead().unwrap();
        assert_eq!((total, by["Stop"]), (u64::MAX, u64::MAX));
        assert_eq!(s.hook_ms_by_turn()[0].1["Stop"], u64::MAX);
        // A permission span with a huge duration_ms.
        let mut p = super::tests_support::trace_spans(&["user"]);
        if let crate::otel::Span::Permission { duration_ms, .. } = &mut p[1] {
            *duration_ms = Some(u64::MAX);
        }
        s.apply_otel(&crate::otel::SessionData {
            spans: p.into_iter().collect(),
            ..Default::default()
        });
        assert!(s.permission_split().is_some());
    }

    /// Two turns starting at 10:00:00 and 10:10:00 (2026-08-27 UTC), and a
    /// `claude_code.hook` span of `ms` for `event` starting `at_s` seconds
    /// after 10:00:00.
    fn hooked_state() -> State {
        let mut s = State::new(crate::metrics::Pricing::bundled());
        for (t, id) in [("10:00:00", "p1"), ("10:10:00", "p2")] {
            s.apply(&crate::transcript::Line::parse(&format!(
                r#"{{"type":"user","timestamp":"2026-08-27T{t}Z","promptId":"{id}","message":{{"role":"user","content":"go"}}}}"#
            )).unwrap());
        }
        s
    }

    fn hook_span(event: &str, at_s: u64, ms: u64) -> crate::otel::Span {
        // 2026-08-27T10:00:00Z in epoch seconds.
        let base = crate::metrics::cost::parse_ts_ms("2026-08-27T10:00:00Z").unwrap() as u64;
        let start_ns = (base + at_s * 1000) * 1_000_000;
        crate::otel::Span::Hook {
            ids: crate::otel::SpanIds {
                trace_id: "tr".into(),
                span_id: format!("h-{event}-{at_s}"),
                parent_span_id: None,
                start_ns,
                end_ns: start_ns.saturating_add(ms.saturating_mul(1_000_000)),
            },
            hook_event: Some(event.into()),
            hook_name: None,
            num_hooks: Some(1),
            duration_ms: Some(ms),
            num_blocking: None,
        }
    }

    fn apply_hooks(s: &mut State, spans: Vec<crate::otel::Span>) {
        s.apply_otel(&crate::otel::SessionData {
            spans: spans.into(),
            ..Default::default()
        });
    }

    fn hook_rows(s: &State) -> Vec<String> {
        s.events
            .iter()
            .filter(|e| e.kind == crate::events::Kind::Hook)
            .map(|e| e.text.clone())
            .collect()
    }

    #[test]
    fn hook_row_appears_at_501_ms_and_not_at_500() {
        let mut s = hooked_state();
        apply_hooks(&mut s, vec![hook_span("Stop", 5, 500)]);
        assert!(hook_rows(&s).is_empty());
        let mut s = hooked_state();
        apply_hooks(&mut s, vec![hook_span("Stop", 5, 501)]);
        assert_eq!(hook_rows(&s), ["hooks +0.5 s · Stop 0.5 s"]);
    }

    #[test]
    fn hook_row_orders_events_by_descending_time_and_sums_per_turn() {
        let mut s = hooked_state();
        apply_hooks(
            &mut s,
            vec![
                hook_span("Stop", 20, 300),
                hook_span("PreToolUse", 5, 500),
                hook_span("PreToolUse", 9, 400),
                // second turn: under the threshold, no row
                hook_span("Stop", 610, 400),
            ],
        );
        assert_eq!(
            hook_rows(&s),
            ["hooks +1.2 s · PreToolUse 0.9 s · Stop 0.3 s"]
        );
        let by = s.hook_ms_by_turn();
        assert_eq!(by.len(), 2);
        assert_eq!(by[0].0, 1);
        assert_eq!(by[0].1["PreToolUse"], 900);
        assert_eq!(by[1].1["Stop"], 400);
    }

    #[test]
    fn a_prompt_hook_starting_before_its_line_counts_in_its_own_turn() {
        let mut s = hooked_state();
        // Turn 2's line is at 600 s; its UserPromptSubmit hook started 1 s
        // before. A Stop hook at the same moment stays in turn 1.
        apply_hooks(
            &mut s,
            vec![
                hook_span("UserPromptSubmit", 599, 700),
                hook_span("Stop", 599, 100),
            ],
        );
        let by = s.hook_ms_by_turn();
        let turn = |n: usize| {
            by.iter()
                .find(|(t, _, _)| *t == n)
                .map(|(_, m, _)| m.clone())
        };
        assert_eq!(turn(2).unwrap()["UserPromptSubmit"], 700);
        assert!(!turn(1).unwrap().contains_key("UserPromptSubmit"));
        assert_eq!(turn(1).unwrap()["Stop"], 100);
    }

    #[test]
    fn hook_row_is_replaced_not_duplicated_when_more_time_arrives() {
        let mut s = hooked_state();
        apply_hooks(&mut s, vec![hook_span("Stop", 5, 600)]);
        apply_hooks(
            &mut s,
            vec![hook_span("Stop", 5, 600), hook_span("Stop", 8, 600)],
        );
        assert_eq!(hook_rows(&s), ["hooks +1.2 s · Stop 1.2 s"]);
    }

    #[test]
    fn hook_overhead_is_none_without_traces_and_sums_by_event_with_them() {
        let mut s = hooked_state();
        assert!(s.hook_overhead().is_none());
        apply_hooks(
            &mut s,
            vec![
                hook_span("Stop", 5, 300),
                hook_span("Stop", 15, 200),
                hook_span("Notification", 700, 50),
            ],
        );
        let (total, by) = s.hook_overhead().unwrap();
        assert_eq!(total, 550);
        assert_eq!(by["Stop"], 500);
        assert_eq!(by["Notification"], 50);
        assert!(hook_rows(&s).is_empty());
    }

    #[test]
    fn hook_overhead_is_none_when_spans_arrived_but_none_is_a_hook() {
        use super::tests_support::trace_spans;
        let mut s = hooked_state();
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user"]).into(),
            ..Default::default()
        });
        assert!(s.hook_overhead().is_none());
    }

    #[test]
    fn unjoined_user_keyed_waits_still_count_as_the_persons_own() {
        use super::tests_support::{state_with_waits, trace_spans};
        use crate::advisor::rules::events::PermissionWaits;
        use crate::advisor::Rule;
        let mut s = state_with_waits(3);
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user"]).into(),
            ..Default::default()
        });
        assert_eq!(
            s.session
                .permission_records
                .iter()
                .filter(|r| r.source.is_some())
                .count(),
            1
        );
        let a = PermissionWaits
            .evaluate(&s)
            .expect("3 waits, only 1 joined");
        // The card's split by who decided (PRD 7), in fixed words.
        assert_eq!(
            a.evidence_rows,
            ["who decided the 3 permission waits: you 1 · not known 2"]
        );
    }

    #[test]
    fn the_permission_card_splits_the_waits_by_who_decided() {
        use super::tests_support::{state_with_waits, trace_spans};
        use crate::advisor::rules::events::PermissionWaits;
        use crate::advisor::Rule;
        let mut s = state_with_waits(5);
        s.apply_otel(&crate::otel::SessionData {
            spans: trace_spans(&["user", "user", "user", "config", "classifier"]).into(),
            ..Default::default()
        });
        let a = PermissionWaits.evaluate(&s).expect("3 of the person's own");
        assert_eq!(
            a.evidence_rows,
            ["who decided the 5 permission waits: you 3 · rule 1 · classifier 1"]
        );
        // Without traces, no split row.
        let plain = PermissionWaits
            .evaluate(&state_with_waits(3))
            .expect("3 waits");
        assert!(plain.evidence_rows.is_empty());
    }

    const NEWEST: i64 = 1_790_000_000_000;
    const MINUTE: i64 = 60_000;

    /// 51 % to 60 % of the 5-hour limit, a minute apart, the last at
    /// `newest`: it runs out 40 minutes after it.
    fn rising(newest: i64) -> Vec<(i64, f64)> {
        (0..10)
            .map(|i| (newest - (9 - i) * MINUTE, 51.0 + i as f64))
            .collect()
    }

    /// The status line of `rising`'s last sample, its reset 4 hours away.
    fn status_line(newest: i64) -> crate::status::Sample {
        let text = serde_json::json!({"rate_limits": {
            "five_hour": {"used_percentage": 60, "resets_at": newest / 1000 + 4 * 3600},
            "seven_day": {"used_percentage": 20, "resets_at": newest / 1000 + 4 * 86_400}}});
        let mut s = crate::status::Sample::parse(&text.to_string()).unwrap();
        s.at_ms = newest;
        s
    }

    /// A moving clock 1 s after the newest sample, and that sample applied.
    fn paced() -> State {
        let mut s = State::new(Pricing::bundled());
        s.clock_override = true;
        s.set_clock(NEWEST + 1_000);
        s.apply_status(&status_line(NEWEST), &rising(NEWEST));
        s
    }

    fn pace(s: &State) -> (Option<i64>, Option<bool>) {
        let l = s.limits.as_ref().unwrap();
        (l.exhaustion_ms, l.exhaustion_in_active_hours)
    }

    fn slow_down(s: &State) -> bool {
        use crate::advisor::Rule;
        crate::advisor::rules::events::RateLimitPacing
            .evaluate(s)
            .is_some()
    }

    /// #109, #72: whoever looks, and whenever, reads the same moment.
    #[test]
    fn the_pace_moves_only_with_a_sample() {
        let mut s = paced();
        let ex = pace(&s).0.unwrap();
        assert!((ex - (NEWEST + 40 * MINUTE)).abs() <= 1, "{}", ex - NEWEST);
        for after in [10_000, 61_000, 10 * MINUTE, 29 * MINUTE] {
            s.set_clock(NEWEST + after);
            assert_eq!(pace(&s).0, Some(ex), "+{after} ms");
            // The same for a surface that loads only now.
            s.apply_status(&status_line(NEWEST), &rising(NEWEST));
            assert_eq!(pace(&s).0, Some(ex), "loaded at +{after} ms");
        }
        assert!(slow_down(&s));
    }

    #[test]
    fn an_old_pace_goes_at_a_minute() {
        let mut s = paced();
        assert!(slow_down(&s));
        s.set_clock(NEWEST + 31 * MINUTE);
        assert_eq!(pace(&s), (None, None));
        assert_eq!(s.limits.as_ref().unwrap().five_hour_pct, 60.0);
        assert!(!slow_down(&s));
        let newest = NEWEST + 31 * MINUTE;
        s.apply_status(&status_line(newest), &rising(newest));
        assert!(pace(&s).0.is_some(), "a new sample brings it back");
    }

    /// The first status line after a reset, behind half an hour of a fast rise.
    #[test]
    fn a_reset_ends_the_pace() {
        let mut s = paced();
        assert!(slow_down(&s));
        let at = NEWEST + MINUTE;
        let mut series: Vec<(i64, f64)> = (0..30)
            .map(|i| (at - (30 - i) * MINUTE, 37.0 + 2.0 * i as f64))
            .collect();
        series.push((at, 1.0));
        let mut line = status_line(at);
        line.rate_limits.as_mut().unwrap().five_hour.used_percentage = 1.0;
        s.set_clock(at + 1_000);
        s.apply_status(&line, &series);
        assert_eq!(pace(&s), (None, None));
        assert!(!slow_down(&s));
    }

    /// No sample came, so nobody kept the pace: the moment passes and the
    /// limit is not reached. It never reads "in 0 seconds" (#109).
    #[test]
    fn a_passed_moment_ends_the_pace() {
        let fast: Vec<(i64, f64)> = (0..10)
            .map(|i| (NEWEST - (9 - i) * MINUTE, 33.0 + 3.0 * i as f64))
            .collect();
        let mut s = State::new(Pricing::bundled());
        s.clock_override = true;
        s.set_clock(NEWEST + 1_000);
        s.apply_status(&status_line(NEWEST), &fast);
        let ex = pace(&s).0.unwrap();
        assert!(ex < NEWEST + 14 * MINUTE, "{}", ex - NEWEST);
        s.set_clock(ex - 1);
        assert!(slow_down(&s));
        // At the first step of the shown clock after it.
        s.set_clock(ex + MINUTE);
        assert_eq!(pace(&s), (None, None));
        assert!(!slow_down(&s));
    }

    /// The reset the tip counts to has passed, and no status line came since.
    #[test]
    fn a_passed_reset_ends_the_pace() {
        let mut line = status_line(NEWEST);
        let reset = NEWEST + 5 * MINUTE;
        line.rate_limits.as_mut().unwrap().five_hour.resets_at = Some(reset as f64 / 1000.0);
        let mut s = paced();
        s.apply_status(&line, &rising(NEWEST));
        s.set_clock(reset - 1);
        assert!(pace(&s).0.is_some());
        s.set_clock(reset + MINUTE);
        assert_eq!(pace(&s), (None, None));
        // The same for a surface that loads only now.
        s.apply_status(&line, &rising(NEWEST));
        assert_eq!(pace(&s), (None, None));
    }

    /// The samples outlive their session on disk.
    #[test]
    fn an_ended_session_has_no_pace() {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = false;
        s.session.ended_at_ms = Some(NEWEST + 1_000);
        s.apply_status(&status_line(NEWEST), &rising(NEWEST));
        assert_eq!(pace(&s), (None, None));
        s.set_clock(NEWEST + 2_000);
        assert_eq!(pace(&s), (None, None));
    }

    /// `load::Session::complete` reads the baseline after the status line.
    #[test]
    fn the_usual_hours_count_whenever_the_baseline_was_read() {
        let mut s = paced();
        let (ex, active) = pace(&s);
        assert_eq!(active, None);
        let mut active_hours = vec![0; 24];
        active_hours[(crate::ui::fmt::local_hour(ex.unwrap()) + 12) % 24] = 9;
        s.baseline = Some(crate::baseline::Baseline {
            active_hours,
            ..Default::default()
        });
        s.set_clock(NEWEST + 2_000);
        assert_eq!(pace(&s), (ex, Some(false)));
    }

    #[test]
    fn a_projection_set_by_hand_stays() {
        let mut s = State::new(Pricing::bundled());
        s.clock_override = true;
        s.limits = Some(Limits {
            exhaustion_ms: Some(5),
            ..Default::default()
        });
        s.set_clock(NEWEST);
        assert_eq!(pace(&s).0, Some(5));
    }
}
