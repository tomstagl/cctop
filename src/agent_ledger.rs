//! The agents ledger: one row per subagent with what it cost, what came
//! back and what of that was wasted. The agents view, `cctop query agents`,
//! dashboard row 6 and the coach's A48 all read these rows, so they cannot
//! disagree (`tasks/prd-cctop-agent-costs.md` §4.3 – §4.4).
//!
//! Waste is judged from structural evidence only — the task notification's
//! status and result length, the workflow journal, the agent's state, the
//! hook spool's pending calls, the usage — never from a prompt, a
//! description or a result's text.

use std::path::PathBuf;

use crate::agents::{Agent, State as AgentState, IDLE_MS};
use crate::metrics::cost::{Cost, Source};
use crate::team::{self, Liveness};
use crate::transcript::TaskStatus;
use crate::ui::State;

/// Why an agent's money is counted as wasted. An agent has at most one
/// reason, tested in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WasteReason {
    /// The notification said `failed`, the workflow journal has a `failed`
    /// entry for it, or (no notification yet) the 60 s heuristic.
    Failed,
    /// The notification said `killed` (a `TaskStop`, or the session ended
    /// under it), or you interrupted the call Claude waited for.
    Killed,
    /// `completed` with an absent or empty `<result>`; or a synchronous
    /// result with no content.
    #[serde(rename = "no_ret")]
    NoReturn,
    /// No notification, still running, no line for `IDLE_MS`, and no tool
    /// the hook spool saw start and not finish.
    Idle,
}

impl WasteReason {
    /// The word beside the dollars.
    pub fn label(self) -> &'static str {
        match self {
            WasteReason::Failed => "failed",
            WasteReason::Killed => "killed",
            WasteReason::NoReturn => "no ret",
            WasteReason::Idle => "idle",
        }
    }

    pub const ALL: [WasteReason; 4] = [
        WasteReason::Failed,
        WasteReason::Killed,
        WasteReason::NoReturn,
        WasteReason::Idle,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Waste {
    /// The agent's priced cost (so far, for `Idle`); 0 on an unpriced model.
    pub usd: f64,
    pub reason: WasteReason,
    /// How long the agent has been idle, for the `idle <age>` label.
    pub idle_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    pub id: String,
    pub agent_type: String,
    pub description: String,
    pub model: String,
    /// Claude Code's word when a notification arrived (`failed` and
    /// `killed` both read as failed), else the transcript heuristic.
    pub state: AgentState,
    /// The notification's word, or how the call Claude waited for ended.
    pub status: Option<TaskStatus>,
    pub is_fork: bool,
    pub workflow: Option<String>,
    pub started_at: Option<i64>,
    pub elapsed_ms: Option<i64>,
    pub tokens: u64,
    pub output_tokens: u64,
    /// `Priced`, or `Unpriced` (usd 0) on a model the table does not know.
    pub cost: Cost,
    /// `<result>` length ÷ 4 (a synchronous result's content ÷ 4);
    /// `None` until a result exists, `Some(0)` for an empty one.
    pub returned_tokens: Option<u64>,
    pub waste: Option<Waste>,
    /// Not a fork, and its first call wrote more cache than it read.
    pub cold_start: bool,
    /// The cache-write dollars of that first call.
    pub cold_start_usd: f64,
    /// A fork's inherited context: its first own call's cache read.
    pub inherited_context: Option<u64>,
    pub launched_turn: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Spend,
    Waste,
    Elapsed,
    Started,
}

impl Sort {
    pub fn next(self) -> Sort {
        use Sort::*;
        match self {
            Spend => Waste,
            Waste => Elapsed,
            Elapsed => Started,
            Started => Spend,
        }
    }

    pub fn label(self) -> &'static str {
        use Sort::*;
        match self {
            Spend => "spend",
            Waste => "waste",
            Elapsed => "time",
            Started => "started",
        }
    }
}

/// A workflow run folded into one row: the journal's counts, the
/// notification's empty results when one arrived, and the subtotal of its
/// agents' rows.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowGroup {
    pub run: String,
    pub launched: usize,
    pub done: usize,
    pub failed: usize,
    /// `<agents_empty_result>` of the run's task notification.
    pub empty_result: Option<usize>,
    /// Agents of the run with a transcript.
    pub agents: usize,
    pub running: usize,
    pub cost: Cost,
    pub waste_usd: f64,
    /// The run's latest launch's `workflowName`, else the record's.
    pub name: Option<String>,
    /// State, window, per-phase figures, causes and fix lines.
    pub verdict: crate::workflow_runs::RunVerdict,
}

/// Every workflow run seen in the journals or in `rows`, in run order.
pub fn workflow_runs(state: &State, rows: &[AgentRow]) -> Vec<String> {
    let mut runs: Vec<String> = state
        .workflow_journals
        .iter()
        .map(|j| j.run.clone())
        .collect();
    for r in rows {
        if let Some(run) = &r.workflow {
            if !runs.contains(run) {
                runs.push(run.clone());
            }
        }
    }
    runs.sort();
    runs
}

/// The key of `run`'s task notification in `state.workflow_notifications`
/// (and `workflow_notified_at`), among `runs` (from [`workflow_runs`]): the
/// run id, else — a notification whose `Workflow` launch was not seen (a cut
/// prefix, a resumed session) is keyed by its task id — the one unkeyed
/// notification when there is exactly one run and one of those.
pub fn notification_key<'a>(state: &'a State, runs: &[String], run: &str) -> Option<&'a str> {
    if let Some((k, _)) = state.workflow_notifications.get_key_value(run) {
        return Some(k.as_str());
    }
    let mut unkeyed = state
        .workflow_notifications
        .keys()
        .filter(|k| !runs.contains(k));
    match (runs.len(), unkeyed.next(), unkeyed.next()) {
        (1, Some(k), None) if runs[0] == run => Some(k.as_str()),
        _ => None,
    }
}

/// One group per workflow run seen in `rows` or in the journals, in run
/// order.
pub fn workflow_groups(state: &State, rows: &[AgentRow]) -> Vec<WorkflowGroup> {
    let runs = workflow_runs(state, rows);
    runs.iter()
        .cloned()
        .map(|run| {
            let journal = state.workflow_journals.iter().find(|j| j.run == run);
            let members: Vec<&AgentRow> = rows
                .iter()
                .filter(|r| r.workflow.as_deref() == Some(&run))
                .collect();
            let mut cost_usd = 0.0;
            let mut any_priced = false;
            let mut waste_usd = 0.0;
            for r in &members {
                if r.cost.source != Source::Unpriced {
                    cost_usd += r.cost.usd;
                    any_priced = true;
                }
                waste_usd += r.waste.map_or(0.0, |w| w.usd);
            }
            let verdict = crate::workflow_runs::verdict(state, rows, &run);
            WorkflowGroup {
                empty_result: notification_key(state, &runs, &run)
                    .and_then(|k| state.workflow_notifications.get(k))
                    .and_then(|n| n.workflow)
                    .map(|w| w.empty_result),
                name: verdict.name.clone(),
                verdict,
                launched: journal.map_or(members.len(), |j| j.launched),
                done: journal.map_or(0, |j| j.results),
                failed: journal.map_or(0, |j| j.failed),
                agents: members.len(),
                running: members
                    .iter()
                    .filter(|r| r.state == AgentState::Running)
                    .count(),
                cost: if any_priced {
                    Cost::priced(cost_usd)
                } else {
                    Cost {
                        usd: 0.0,
                        approx: true,
                        source: Source::Unpriced,
                    }
                },
                waste_usd,
                run,
            }
        })
        .collect()
}

/// The footer's figures over every row.
#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    pub agents: usize,
    pub running: usize,
    /// Σ priced cost; `Unpriced` when no agent could be priced.
    pub cost: Cost,
    pub waste_usd: f64,
    /// In `WasteReason::ALL` order.
    pub waste_by_reason: [f64; 4],
    /// Agents with a waste reason.
    pub classified: usize,
    pub cold_starts: usize,
    pub cold_start_usd: f64,
    /// Σ returned tokens ÷ Σ agent output tokens; `None` without output.
    pub returned_ratio: Option<f64>,
}

/// What a run's journal says of its agents, gathered once per pass: an id
/// with a `result` entry returned, one with a `failed` entry failed.
#[derive(Debug, Default)]
pub struct JournalWord<'a> {
    returned: std::collections::HashSet<&'a str>,
    failed: std::collections::HashSet<&'a str>,
}

impl<'a> JournalWord<'a> {
    pub fn of_state(state: &'a State) -> Self {
        let mut w = JournalWord::default();
        for j in &state.workflow_journals {
            w.failed.extend(j.failed_ids.iter().map(String::as_str));
            for p in &j.phases {
                w.returned.extend(p.result_ids.iter().map(String::as_str));
            }
        }
        w
    }

    /// `Failed` for a `failed` entry (the journal's last word on a retried
    /// key is its own line; a failed id never also returned), `Done` for a
    /// `result` entry, else nothing.
    pub fn of(&self, id: &str) -> Option<AgentState> {
        if self.failed.contains(id) {
            Some(AgentState::Failed)
        } else if self.returned.contains(id) {
            Some(AgentState::Done)
        } else {
            None
        }
    }
}

/// An agent's state as every surface reads it: what its run's journal says
/// (a `result` entry → done: the transcript may end on the
/// `StructuredOutput` call and its result, with no closing line; a `failed`
/// entry → failed), else failed when the call Claude waited for ended with an
/// error ([`State::call_end_of`]), else the transcript's own reading
/// ([`Agent::state`]). The ledger lets a task notification speak first.
pub fn effective_state(state: &State, journal: &JournalWord, a: &Agent) -> AgentState {
    journal
        .of(&a.id)
        .or_else(|| state.call_end_of(a).map(|_| AgentState::Failed))
        .unwrap_or_else(|| a.state(state.clock_ms()))
}

/// How many of `state`'s agents are in `want`, through [`effective_state`].
pub fn count_in(state: &State, want: AgentState) -> usize {
    let journal = JournalWord::of_state(state);
    state
        .agents
        .values()
        .filter(|a| effective_state(state, &journal, a) == want)
        .count()
}

/// One agent's row.
pub fn row(state: &State, a: &Agent) -> AgentRow {
    row_with(state, &JournalWord::of_state(state), a)
}

fn row_with(state: &State, journal: &JournalWord, a: &Agent) -> AgentRow {
    let now = state.clock_ms();
    let pricing = state.cost.pricing();
    let cost = match pricing.estimate_all(a.usages(), &a.model) {
        Some(usd) => Cost::priced(usd),
        None => Cost {
            usd: 0.0,
            approx: true,
            source: Source::Unpriced,
        },
    };
    // Without a notification, the end of the call Claude waited for.
    let notified = a.last_word();
    let call_end = match (notified, journal.of(&a.id)) {
        (None, None) => state.call_end_of(a),
        _ => None,
    };
    let status = match notified {
        Some(n) => Some(n.status.clone()),
        None => call_end.as_ref().map(|(status, _)| status.clone()),
    };
    // Claude Code's notification is the later word; without one, the
    // journal's (see [`effective_state`]).
    let said = status.is_none().then(|| journal.of(&a.id)).flatten();
    let journal_failed = said == Some(AgentState::Failed);
    let journal_said = said.is_some();
    let heuristic = said.unwrap_or_else(|| a.state(now));
    let agent_state = match &status {
        Some(TaskStatus::Completed) => AgentState::Done,
        Some(TaskStatus::Failed) | Some(TaskStatus::Killed) => AgentState::Failed,
        _ => heuristic,
    };
    let result_chars = a
        .notified
        .as_ref()
        .and_then(|n| n.result_chars)
        .or(a.sync_result_chars);
    let returned_tokens = result_chars.map(|c| (c / 4) as u64);
    // A finished agent's time is what the notification measured, else the
    // span of its transcript; only a running one is timed to the clock.
    let elapsed_ms = match notified {
        Some(n) => n.duration_ms.map(|d| d as i64).or_else(|| {
            a.started_at
                .zip(a.last_line_at)
                .map(|(s, l)| (l - s).max(0))
        }),
        None if journal_said => a
            .started_at
            .zip(a.last_line_at)
            .map(|(s, l)| (l - s).max(0)),
        None => a.elapsed_ms(call_end.map_or(now, |(_, end)| end)),
    };
    let idle_for = a
        .last_line_at
        .map(|t| now.saturating_sub(t))
        .filter(|age| *age > IDLE_MS);
    let reason = if matches!(status, Some(TaskStatus::Failed))
        || journal_failed
        || (status.is_none() && heuristic == AgentState::Failed)
    {
        Some(WasteReason::Failed)
    } else if matches!(status, Some(TaskStatus::Killed)) {
        Some(WasteReason::Killed)
    } else if matches!(status, Some(TaskStatus::Completed)) && result_chars.unwrap_or(0) == 0
        || a.sync_result_chars == Some(0)
    {
        Some(WasteReason::NoReturn)
    } else if status.is_none()
        && heuristic == AgentState::Running
        && idle_for.is_some()
        && a.hook_pending() == 0
        && a.transcript_pending() == 0
    {
        // Silent for IDLE_MS with nothing in flight on either side: no
        // tool the spool saw start, none the transcript shows unanswered
        // (a long build without hooks is not idle either).
        Some(WasteReason::Idle)
    } else {
        None
    };
    let waste = reason.map(|reason| Waste {
        usd: cost.usd,
        reason,
        idle_ms: (reason == WasteReason::Idle).then_some(idle_for).flatten(),
    });
    let first = a.first_own_call();
    let cold_start =
        !a.is_fork && first.is_some_and(|c| c.usage.cache_write() > c.usage.cache_read);
    let cold_start_usd = if cold_start {
        first
            .and_then(|c| {
                let p = pricing.price(&c.model)?;
                Some((p.at(c.usage.total_input()), c))
            })
            .map(|(p, c)| {
                (c.usage.cache_write_5m as f64 * p.cache_write_5m()
                    + c.usage.cache_write_1h as f64 * p.cache_write_1h())
                    / 1e6
            })
            .unwrap_or(0.0)
    } else {
        0.0
    };
    AgentRow {
        id: a.id.clone(),
        agent_type: a.agent_type.clone(),
        description: a.description.clone(),
        model: a.model.clone(),
        state: agent_state,
        status,
        is_fork: a.is_fork,
        workflow: a.workflow.clone(),
        started_at: a.started_at,
        elapsed_ms,
        tokens: a.usage.total(),
        output_tokens: a.usage.output,
        cost,
        returned_tokens,
        waste,
        cold_start,
        cold_start_usd,
        inherited_context: first.filter(|_| a.is_fork).map(|c| c.usage.cache_read),
        launched_turn: a.launched_turn,
    }
}

/// Every agent's row, in `sort` order (descending unless `ascending`).
pub fn rows(state: &State, sort: Sort, ascending: bool) -> Vec<AgentRow> {
    let journal = JournalWord::of_state(state);
    let mut out: Vec<AgentRow> = state
        .agents
        .values()
        .map(|a| row_with(state, &journal, a))
        .collect();
    let key = |r: &AgentRow| -> (f64, f64, i64) {
        match sort {
            Sort::Spend => (r.cost.usd, r.waste.map_or(0.0, |w| w.usd), 0),
            Sort::Waste => (r.waste.map_or(0.0, |w| w.usd), r.cost.usd, 0),
            Sort::Elapsed => (r.elapsed_ms.unwrap_or(0) as f64, r.cost.usd, 0),
            Sort::Started => (r.started_at.unwrap_or(0) as f64, r.cost.usd, 0),
        }
    };
    out.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        let ord =
            kb.0.partial_cmp(&ka.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(kb.1.partial_cmp(&ka.1).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| a.id.cmp(&b.id));
        if ascending {
            ord.reverse()
        } else {
            ord
        }
    });
    out
}

/// The footer over `rows`.
pub fn totals(rows: &[AgentRow]) -> Totals {
    let mut cost_usd = 0.0;
    let mut any_priced = false;
    let mut waste_by_reason = [0.0; 4];
    let mut classified = 0;
    let mut cold_starts = 0;
    let mut cold_start_usd = 0.0;
    let mut returned = 0u64;
    let mut output = 0u64;
    let mut running = 0;
    for r in rows {
        if r.cost.source != Source::Unpriced {
            cost_usd += r.cost.usd;
            any_priced = true;
        }
        if let Some(w) = r.waste {
            let i = WasteReason::ALL
                .iter()
                .position(|x| *x == w.reason)
                .expect("every reason is listed");
            waste_by_reason[i] += w.usd;
            classified += 1;
        }
        if r.cold_start {
            cold_starts += 1;
            cold_start_usd += r.cold_start_usd;
        }
        returned += r.returned_tokens.unwrap_or(0);
        output += r.output_tokens;
        if r.state == AgentState::Running {
            running += 1;
        }
    }
    Totals {
        agents: rows.len(),
        running,
        cost: if any_priced {
            Cost::priced(cost_usd)
        } else {
            Cost {
                usd: 0.0,
                approx: true,
                source: Source::Unpriced,
            }
        },
        waste_usd: waste_by_reason.iter().sum(),
        waste_by_reason,
        classified,
        cold_starts,
        cold_start_usd,
        returned_ratio: (output > 0).then_some(returned as f64 / output as f64),
    }
}

/// One teammate's row (team PRD §4.3): the subagent columns plus what only
/// a session has — its context and its turns.
#[derive(Debug, Clone, PartialEq)]
pub struct TeammateRow {
    pub name: String,
    pub agent_type: String,
    pub model: String,
    pub session_id: Option<String>,
    pub path: Option<PathBuf>,
    pub state: Liveness,
    pub started_at: Option<i64>,
    pub elapsed_ms: Option<i64>,
    /// Its own Panel-1 figure: the input of its last API call.
    pub context: u64,
    pub tokens: u64,
    pub output_tokens: u64,
    /// Its own ledger and priced tail; `None` without a transcript or a
    /// priceable call.
    pub cost: Option<Cost>,
    /// `(human, machine)`.
    pub turns: (usize, usize),
    pub waste: Option<team::Waste>,
    /// How its idle age prints (the clock it was read at, src/clock.rs).
    pub ages: crate::clock::Ages,
}

impl TeammateRow {
    /// The status word beside the row: `idle <age>`, `ended`, `gone`,
    /// `no transcript`, or nothing while it works.
    pub fn status_word(&self) -> Option<String> {
        match self.waste {
            Some(team::Waste {
                reason: team::WasteReason::Idle,
                idle_ms: Some(ms),
                ..
            }) => Some(format!("idle {}", self.ages.short(ms))),
            Some(team::Waste {
                reason: team::WasteReason::Errored,
                ..
            }) => Some("errored".into()),
            _ => self.state.word().map(str::to_string),
        }
    }
}

/// The team's group row: counts, the sum with the worst mark once, waste.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamTotals {
    pub name: String,
    pub source: team::Source,
    pub members: usize,
    pub read: usize,
    pub active: usize,
    /// `None` when nothing could be priced.
    pub cost: Option<Cost>,
    pub waste_usd: f64,
    /// In `team::WasteReason::ALL` order.
    pub waste_by_reason: [f64; 2],
    pub missing: Vec<String>,
    pub looked_in: Vec<PathBuf>,
}

/// One teammate's row.
pub fn teammate_row(state: &State, team: &team::Team, m: &team::Teammate) -> TeammateRow {
    let now = state.clock_ms();
    let alive = m.liveness(now, team.source);
    TeammateRow {
        name: m.name.clone(),
        agent_type: m.agent_type.clone(),
        model: m.model.clone(),
        session_id: m.session_id.clone(),
        path: m.path.clone(),
        state: alive,
        started_at: m.first_line_at,
        elapsed_ms: m.elapsed_ms(now, alive),
        context: m.agg.context_size(),
        tokens: m.agg.total.total(),
        output_tokens: m.agg.total.output,
        cost: m.cost(),
        turns: m.turns(),
        waste: m.waste(now, alive),
        ages: state.ages(),
    }
}

/// Every teammate's row in `sort` order (the subagents' keys, within the
/// group); empty without a team.
pub fn teammate_rows(state: &State, sort: Sort, ascending: bool) -> Vec<TeammateRow> {
    let Some(team) = &state.team else {
        return Vec::new();
    };
    let mut out: Vec<TeammateRow> = team
        .members
        .values()
        .map(|m| teammate_row(state, team, m))
        .collect();
    let key = |r: &TeammateRow| -> (f64, f64) {
        let cost = r.cost.map_or(0.0, |c| c.usd);
        let waste = r.waste.map_or(0.0, |w| w.usd);
        match sort {
            Sort::Spend => (cost, waste),
            Sort::Waste => (waste, cost),
            Sort::Elapsed => (r.elapsed_ms.unwrap_or(0) as f64, cost),
            Sort::Started => (r.started_at.unwrap_or(0) as f64, cost),
        }
    };
    out.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        let ord =
            kb.0.partial_cmp(&ka.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(kb.1.partial_cmp(&ka.1).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| a.name.cmp(&b.name));
        if ascending {
            ord.reverse()
        } else {
            ord
        }
    });
    out
}

/// The group row over the team; `None` without one.
pub fn team_totals(state: &State, rows: &[TeammateRow]) -> Option<TeamTotals> {
    let team = state.team.as_ref()?;
    let now = state.clock_ms();
    let mut waste_by_reason = [0.0; 2];
    for r in rows {
        if let Some(w) = r.waste {
            let i = team::WasteReason::ALL
                .iter()
                .position(|x| *x == w.reason)
                .expect("every reason is listed");
            waste_by_reason[i] += w.usd;
        }
    }
    Some(TeamTotals {
        name: team.name.clone(),
        source: team.source,
        members: team.members.len(),
        read: team.read(),
        active: rows.iter().filter(|r| r.state.is_alive()).count(),
        cost: team.cost(now),
        waste_usd: waste_by_reason.iter().sum(),
        waste_by_reason,
        missing: team.missing(now, state.session.alive),
        looked_in: team.looked_in.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Meta;
    use crate::metrics::cost::parse_ts_ms;
    use crate::transcript::Line;

    const T0: &str = "2026-01-01T00:00:00Z";

    /// An agent with `n` priced calls (opus, 1 000 output tokens each; the
    /// first call warm or cold) that ended with text, or with a pending
    /// tool call when `pending`.
    fn agent(id: &str, n: usize, cold: bool, pending: bool) -> Agent {
        let mut a = Agent::new(
            id,
            Meta {
                agent_type: "Explore".into(),
                ..Default::default()
            },
        );
        for i in 0..n {
            let (write, read) = if i == 0 && cold {
                (50_000, 100)
            } else {
                (100, 50_000)
            };
            let (block, stop) = if pending && i + 1 == n {
                (
                    r#"{"type":"tool_use","id":"t","name":"Bash","input":{}}"#,
                    "tool_use",
                )
            } else {
                (r#"{"type":"text","text":"done"}"#, "end_turn")
            };
            let l = Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:{i:02}Z","message":{{"id":"m{i}","model":"claude-opus-5","content":[{block}],"stop_reason":"{stop}","usage":{{"cache_creation_input_tokens":{write},"cache_read_input_tokens":{read},"output_tokens":1000}}}}}}"#
            ))
            .unwrap();
            a.push(&l);
        }
        a
    }

    fn state_with(agents: Vec<Agent>, now: &str) -> State {
        let mut s = State::new(crate::metrics::Pricing::bundled());
        s.now_ms = parse_ts_ms(now).unwrap();
        s.clock_override = true;
        for a in agents {
            s.agents.insert(a.id.clone(), a);
        }
        s
    }

    fn notify(text: &str) -> Line {
        Line::parse(&format!(
            r#"{{"type":"user","timestamp":"{T0}","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string(text).unwrap()
        ))
        .unwrap()
    }

    fn notification(id: &str, status: &str, result: Option<&str>) -> String {
        let result = result
            .map(|r| format!("<result>{r}</result>"))
            .unwrap_or_default();
        format!(
            "<task-notification><task-id>{id}</task-id><status>{status}</status><summary>s</summary>{result}</task-notification>"
        )
    }

    /// Fixture D as `cctop query` loads it, at the lead's clock.
    fn state_d() -> State {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl");
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    #[test]
    fn teammate_rows_on_fixture_d_and_none_without_a_team() {
        let s = state_d();
        let rows = teammate_rows(&s, Sort::Spend, false);
        assert_eq!(rows.len(), 3);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "diff-pane-research",
                "diff-pane-research-2",
                "diff-pane-research-3"
            ],
            "by spend: the exact ledger, the priced copy, the missing one"
        );
        let real = &rows[0];
        assert_eq!(real.state, Liveness::Ended);
        assert_eq!(real.status_word().as_deref(), Some("ended"));
        assert!(!real.cost.unwrap().approx);
        assert_eq!(real.turns, (0, 1));
        assert_eq!(real.context, 62_275);
        assert_eq!(real.tokens, 327_638);
        assert_eq!(real.elapsed_ms, Some(948_371), "its span, it ended");
        let priced = &rows[1];
        assert_eq!(priced.state, Liveness::Active, "isActive in the team file");
        assert!(priced.cost.unwrap().approx);
        assert_eq!(priced.status_word(), None);
        assert!(
            priced.waste.is_none(),
            "its last line is newer than the clock"
        );
        let missing = &rows[2];
        assert_eq!(missing.state, Liveness::Missing);
        assert_eq!(missing.cost, None);
        assert_eq!(missing.status_word().as_deref(), Some("no transcript"));
        let t = team_totals(&s, &rows).unwrap();
        assert_eq!((t.members, t.read, t.active), (3, 2, 1));
        assert_eq!(t.missing, ["diff-pane-research-3"]);
        assert!(t.cost.unwrap().approx);
        assert_eq!(t.waste_usd, 0.0);
        // The other sorts keep every row and only reorder.
        for sort in [Sort::Waste, Sort::Elapsed, Sort::Started] {
            assert_eq!(teammate_rows(&s, sort, false).len(), 3);
            assert_eq!(teammate_rows(&s, sort, true).len(), 3);
        }
        assert_eq!(
            teammate_rows(&s, Sort::Started, false)[0].name,
            "diff-pane-research-2",
            "the newest start first"
        );
        // No team: no rows, no totals.
        let a = state_with(vec![agent("0000000000000000a", 3, false, false)], T0);
        assert!(teammate_rows(&a, Sort::Spend, false).is_empty());
        assert!(team_totals(&a, &[]).is_none());
    }

    #[test]
    fn a_teammate_silent_for_five_minutes_is_idle_on_fixture_d() {
        // Ten minutes after the priced copy's last line, with the team file
        // still saying `isActive: true`: alive by Claude Code's flag, no
        // API call for `IDLE_MS`, nothing in flight — its current turn's
        // cost is wasted as `idle`, and the group row says so.
        let mut s = state_d();
        let last = s.team.as_ref().unwrap().members["diff-pane-research-2"]
            .last_line_at
            .unwrap();
        s.clock_override = true;
        s.now_ms = last + 10 * 60 * 1000;
        let rows = teammate_rows(&s, Sort::Waste, false);
        let idle = &rows[0];
        assert_eq!(idle.name, "diff-pane-research-2");
        assert_eq!(idle.state, Liveness::Active);
        let w = idle.waste.unwrap();
        assert_eq!(w.reason, team::WasteReason::Idle);
        assert!(w.usd > 0.0);
        assert!(w.idle_ms.unwrap() >= 10 * 60 * 1000);
        assert_eq!(idle.status_word().as_deref(), Some("idle 10m"));
        let t = team_totals(&s, &rows).unwrap();
        assert!((t.waste_usd - w.usd).abs() < 1e-12);
        assert_eq!(t.waste_by_reason[0], w.usd, "idle is the first reason");
        assert_eq!(t.waste_by_reason[1], 0.0);
        // The ended one and the missing one waste nothing.
        assert!(rows[1..].iter().all(|r| r.waste.is_none()));
    }

    #[test]
    fn failed_notification_wastes_the_whole_cost() {
        let mut s = state_with(vec![agent("0000000000000000a", 3, false, false)], T0);
        s.apply(&notify(&notification("0000000000000000a", "failed", None)));
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.status, Some(TaskStatus::Failed));
        assert_eq!(r.state, AgentState::Failed);
        assert_eq!(r.returned_tokens, None);
        let w = r.waste.unwrap();
        assert_eq!(w.reason, WasteReason::Failed);
        assert!((w.usd - r.cost.usd).abs() < 1e-12 && w.usd > 0.0);
        assert_eq!(r.cost.source, Source::Priced);
    }

    #[test]
    fn journal_failed_entry_and_heuristic_failure() {
        let mut s = state_with(vec![agent("0000000000000000b", 2, false, false)], T0);
        s.workflow_journals.push(crate::agents::WorkflowJournal {
            run: "wf_1".into(),
            failed: 1,
            failed_ids: vec!["0000000000000000b".into()],
            ..Default::default()
        });
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.waste.unwrap().reason, WasteReason::Failed);
        assert_eq!(r.state, AgentState::Failed);

        // No notification: an error result with nothing after it for 60 s.
        let mut a = agent("0000000000000000c", 1, false, true);
        a.push(
            &Line::parse(
                r#"{"type":"user","timestamp":"2026-01-01T00:00:10Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"x","is_error":true}]}}"#,
            )
            .unwrap(),
        );
        let s = state_with(vec![a], "2026-01-01T00:02:00Z");
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.status, None);
        assert_eq!(r.waste.unwrap().reason, WasteReason::Failed);
    }

    #[test]
    fn killed_beats_an_empty_result() {
        let mut s = state_with(vec![agent("0000000000000000d", 2, false, false)], T0);
        s.apply(&notify(&notification(
            "0000000000000000d",
            "killed",
            Some(""),
        )));
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.returned_tokens, Some(0));
        assert_eq!(r.waste.unwrap().reason, WasteReason::Killed);
        assert_eq!(r.state, AgentState::Failed);
    }

    #[test]
    fn completed_without_a_result_is_no_return() {
        let mut s = state_with(
            vec![
                agent("0000000000000000e", 2, false, false),
                agent("0000000000000000f", 2, false, false),
                agent("00000000000000010", 2, false, false),
            ],
            T0,
        );
        s.apply(&notify(&notification(
            "0000000000000000e",
            "completed",
            None,
        )));
        s.apply(&notify(&notification(
            "0000000000000000f",
            "completed",
            Some(""),
        )));
        s.apply(&notify(&notification(
            "00000000000000010",
            "completed",
            Some(&"x".repeat(2068)),
        )));
        let by_id = |id: &str| {
            rows(&s, Sort::Spend, false)
                .into_iter()
                .find(|r| r.id == id)
                .unwrap()
        };
        assert_eq!(
            by_id("0000000000000000e").waste.unwrap().reason,
            WasteReason::NoReturn
        );
        assert_eq!(
            by_id("0000000000000000f").waste.unwrap().reason,
            WasteReason::NoReturn
        );
        let ok = by_id("00000000000000010");
        assert_eq!(ok.returned_tokens, Some(517));
        assert_eq!(ok.waste, None);
        assert_eq!(ok.state, AgentState::Done);
    }

    #[test]
    fn idle_needs_silence_and_nothing_in_flight() {
        // A tool call the transcript shows unanswered: a long build is not
        // idle, hooks or no hooks.
        let building = agent("00000000000000011", 2, false, true);
        let s = state_with(vec![building], "2026-01-01T00:10:00Z");
        assert_eq!(rows(&s, Sort::Spend, false)[0].waste, None);

        // The tool answered, the next API call never came: running with
        // nothing in flight, silent since T0 + 10 s.
        let mut a = agent("00000000000000012", 2, false, true);
        let answered = Line::parse(
            r#"{"type":"user","timestamp":"2026-01-01T00:00:10Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"ok"}]}}"#,
        )
        .unwrap();
        a.push(&answered);
        assert_eq!(a.state(i64::MAX), AgentState::Running);
        assert_eq!(a.transcript_pending(), 0);
        let idle = state_with(vec![a.clone()], "2026-01-01T00:10:00Z");
        let w = rows(&idle, Sort::Spend, false)[0].waste.unwrap();
        assert_eq!(w.reason, WasteReason::Idle);
        assert!(w.idle_ms.unwrap() >= IDLE_MS);
        let fresh = state_with(vec![a.clone()], "2026-01-01T00:04:00Z");
        assert_eq!(
            rows(&fresh, Sort::Spend, false)[0].waste,
            None,
            "under IDLE_MS"
        );
        // A tool the spool saw start after the last line and not finish.
        a.note_hook(
            "PreToolUse",
            None,
            parse_ts_ms("2026-01-01T00:00:11Z").unwrap(),
        );
        let busy = state_with(vec![a.clone()], "2026-01-01T00:10:00Z");
        assert_eq!(
            rows(&busy, Sort::Spend, false)[0].waste,
            None,
            "{:?}",
            a.hook_pending()
        );
        a.note_hook(
            "PostToolUse",
            Some(5),
            parse_ts_ms("2026-01-01T00:00:12Z").unwrap(),
        );
        let idle = state_with(vec![a], "2026-01-01T00:10:00Z");
        assert_eq!(
            rows(&idle, Sort::Spend, false)[0].waste.unwrap().reason,
            WasteReason::Idle
        );
    }

    #[test]
    fn a_short_result_is_a_return_and_a_finished_agent_stops_its_clock() {
        let mut s = state_with(
            vec![
                agent("00000000000000016", 2, false, false),
                agent("00000000000000017", 2, false, true),
            ],
            "2026-01-01T00:00:00Z",
        );
        s.apply(&notify(&notification(
            "00000000000000016",
            "completed",
            Some("ok."),
        )));
        s.apply(&notify(&notification(
            "00000000000000017",
            "killed",
            Some(""),
        )));
        // The clock is far ahead: a notified agent's time does not follow it.
        s.now_ms = parse_ts_ms("2026-01-10T00:00:00Z").unwrap();
        let rs = rows(&s, Sort::Spend, false);
        let short = rs.iter().find(|r| r.id == "00000000000000016").unwrap();
        assert_eq!(short.returned_tokens, Some(0), "3 chars ÷ 4");
        assert_eq!(short.waste, None, "three characters came back");
        let killed = rs.iter().find(|r| r.id == "00000000000000017").unwrap();
        assert_eq!(
            killed.elapsed_ms,
            Some(1_000),
            "its transcript's span, not the clock"
        );
        // With `<duration_ms>` in the notification, that figure wins.
        let with_duration = Line::parse(&format!(
            r#"{{"type":"user","timestamp":"{T0}","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
            serde_json::to_string("<task-notification><task-id>00000000000000017</task-id><status>killed</status><summary>s</summary><usage><subagent_tokens>1</subagent_tokens><tool_uses>1</tool_uses><duration_ms>81000</duration_ms></usage></task-notification>").unwrap()
        ))
        .unwrap();
        s.apply(&with_duration);
        let rs = rows(&s, Sort::Spend, false);
        let killed = rs.iter().find(|r| r.id == "00000000000000017").unwrap();
        assert_eq!(killed.elapsed_ms, Some(81_000));
    }

    #[test]
    fn the_notification_outranks_the_journal() {
        let mut s = state_with(vec![agent("00000000000000018", 2, false, false)], T0);
        s.workflow_journals.push(crate::agents::WorkflowJournal {
            run: "wf_1".into(),
            failed: 1,
            failed_ids: vec!["00000000000000018".into()],
            ..Default::default()
        });
        assert_eq!(
            rows(&s, Sort::Spend, false)[0].waste.unwrap().reason,
            WasteReason::Failed
        );
        s.apply(&notify(&notification(
            "00000000000000018",
            "completed",
            Some("four"),
        )));
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.state, AgentState::Done);
        assert_eq!(r.waste, None, "Claude Code's later word wins");
    }

    #[test]
    fn done_without_a_notification_is_not_waste() {
        let s = state_with(vec![agent("00000000000000012", 2, false, false)], T0);
        let r = &rows(&s, Sort::Spend, false)[0];
        assert_eq!(r.state, AgentState::Done);
        assert_eq!(r.waste, None);
        assert_eq!(r.returned_tokens, None);
    }

    /// Two requests of 60 000 tokens: an agent's cost is not its sum's.
    #[test]
    fn an_agents_cost_is_the_sum_of_its_requests() {
        let mut s = State::new(crate::metrics::Pricing::bundled());
        let call = |id: &str| {
            crate::transcript::Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"2026-12-20T10:00:00Z","message":{{"id":"{id}","model":"claude-haiku-5-5","content":[],"usage":{{"cache_read_input_tokens":60000,"output_tokens":1000}}}}}}"#
            ))
            .unwrap()
        };
        let a = Agent::from_lines("x", crate::agents::Meta::default(), &[call("1"), call("2")]);
        s.agents.insert("x".into(), a);
        let want = 2.0 * (60_000.0 * 0.01 + 1_000.0 * 0.50) / 1e6;
        let got = row(&s, &s.agents["x"]).cost.usd;
        assert!((got - want).abs() < 1e-12, "{got}");
        assert!((s.agents_cost().unwrap().0 - want).abs() < 1e-12);
    }

    /// The whole first prompt sets the price of a cold start, not the part
    /// it wrote.
    #[test]
    fn a_cold_start_is_priced_at_the_length_of_its_first_prompt() {
        let s = State::new(crate::metrics::Pricing::bundled());
        let usd = |read: u64| {
            let line = Line::parse(&format!(
                r#"{{"type":"assistant","timestamp":"{T0}","message":{{"id":"m1","model":"claude-haiku-5-5","content":[],"usage":{{"cache_read_input_tokens":{read},"cache_creation_input_tokens":60000,"cache_creation":{{"ephemeral_5m_input_tokens":60000}},"output_tokens":1}}}}}}"#
            ))
            .unwrap();
            let r = row(&s, &Agent::from_lines("x", Meta::default(), &[line]));
            assert!(r.cold_start);
            r.cold_start_usd
        };
        assert!((usd(40_000) - 60_000.0 * 0.125 / 1e6).abs() < 1e-12);
        assert!((usd(40_001) - 60_000.0 * 0.625 / 1e6).abs() < 1e-12);
    }

    #[test]
    fn cold_starts_unpriced_models_and_totals() {
        let mut unpriced = agent("00000000000000013", 1, false, false);
        unpriced.model = "claude-unknown-9".into();
        let mut s = state_with(
            vec![
                agent("00000000000000014", 2, true, false),
                agent("00000000000000015", 2, false, false),
                unpriced,
            ],
            T0,
        );
        s.apply(&notify(&notification(
            "00000000000000014",
            "completed",
            Some("four"),
        )));
        s.apply(&notify(&notification("00000000000000015", "failed", None)));
        s.apply(&notify(&notification("00000000000000013", "failed", None)));
        let rs = rows(&s, Sort::Waste, false);
        let cold = rs.iter().find(|r| r.id == "00000000000000014").unwrap();
        assert!(cold.cold_start);
        let p = crate::metrics::Pricing::bundled();
        let expected = 50_000.0 * p.price("claude-opus-5").unwrap().at(0).cache_write_5m() / 1e6;
        assert!((cold.cold_start_usd - expected).abs() < 1e-12);
        assert_eq!(cold.waste, None);
        let unp = rs.iter().find(|r| r.id == "00000000000000013").unwrap();
        assert_eq!(unp.cost.source, Source::Unpriced);
        assert_eq!(unp.waste.unwrap().usd, 0.0, "a reason, no dollars");
        // Sorted by waste: the priced failure first, the unpriced one last
        // among the classified.
        assert_eq!(rs[0].id, "00000000000000015");
        let t = totals(&rs);
        assert_eq!(t.agents, 3);
        assert_eq!(t.classified, 2);
        assert_eq!(t.cold_starts, 1);
        assert!((t.waste_usd - rs[0].cost.usd).abs() < 1e-12);
        assert!((t.waste_by_reason[0] - t.waste_usd).abs() < 1e-12);
        assert_eq!(t.cost.source, Source::Priced);
        assert!((t.cost.usd - (rs[0].cost.usd + cold.cost.usd)).abs() < 1e-12);
        // 1 returned token (4 chars) over 5 000 output tokens.
        assert!((t.returned_ratio.unwrap() - 1.0 / 5000.0).abs() < 1e-12);
    }

    #[test]
    fn fixture_c_has_the_full_path() {
        // The session fixture A's fork came from, whole: the `Agent` launch,
        // the fork's transcript and the notification that returned its
        // result (delivered twice: enqueued while the model was busy, then
        // as a user line); a spliced `killed` Explore agent with its
        // transcript, delivered as a queued command after a `TaskStop`; and
        // a background Bash command's `failed` notification, which is not
        // an agent's. No `failed` agent notification existed on the machine
        // the fixture was composed on (`fixtures/README.md`).
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-c.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let s = crate::load::state_from(&path, info);
        assert_eq!(s.agents.len(), 2, "the shell task never became an agent");
        assert_eq!(s.agent_links.len(), 2);
        let rs = rows(&s, Sort::Waste, false);

        let killed = rs.iter().find(|r| r.id == "a2de915228d5f40fe").unwrap();
        assert_eq!(killed.status, Some(TaskStatus::Killed));
        assert_eq!(killed.state, AgentState::Failed);
        assert_eq!(killed.agent_type, "Explore");
        assert_eq!(
            killed.returned_tokens,
            Some(165 / 4),
            "a partial result came back"
        );
        let w = killed.waste.unwrap();
        assert_eq!(w.reason, WasteReason::Killed);
        assert!(w.usd > 0.1 && (w.usd - killed.cost.usd).abs() < 1e-12);
        assert_eq!(s.agents["a9a92645226d3a561"].launched_turn, Some(2));
        assert_eq!(
            killed.launched_turn,
            Some(7),
            "spliced after the spine's last turn"
        );
        assert!(!killed.is_fork);
        assert!(
            killed.cold_start,
            "a fresh Explore agent writes its cache first"
        );

        let fork = rs.iter().find(|r| r.id == "a9a92645226d3a561").unwrap();
        assert_eq!(fork.status, Some(TaskStatus::Completed));
        assert_eq!(fork.returned_tokens, Some(2069 / 4));
        assert_eq!(fork.waste, None);
        assert_eq!(fork.state, AgentState::Done);
        assert_eq!(
            s.agents["a9a92645226d3a561"]
                .notified
                .as_ref()
                .unwrap()
                .subagent_tokens,
            Some(75_218)
        );
        assert_eq!(rs[0].id, killed.id, "sorted by waste");

        let t = totals(&rs);
        assert_eq!(t.classified, 1);
        assert!((t.waste_usd - w.usd).abs() < 1e-12);
        assert!((t.waste_by_reason[1] - w.usd).abs() < 1e-12);
        assert_eq!(t.cold_starts, 1);
        assert!(t.returned_ratio.unwrap() > 0.0);
    }

    #[test]
    fn an_agent_the_journal_says_returned_is_finished() {
        // A workflow agent returns through `StructuredOutput`: its last
        // lines are the call and its tool result, no closing assistant
        // line. Silent for eight minutes, the transcript alone reads it as
        // running and idle; the journal's `result` entry says it returned.
        use crate::workflow_runs::test_support::{agent, journal, state};
        let t = "2026-01-01T00:02:00Z";
        let call = Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"{t}","message":{{"id":"m1","model":"claude-haiku-4-5-20251001","content":[{{"type":"tool_use","id":"tum1","name":"StructuredOutput","input":{{}}}}],"stop_reason":"tool_use","usage":{{"input_tokens":1000,"output_tokens":200}}}}}}"#
        ))
        .unwrap();
        let result = Line::parse(&format!(
            r#"{{"type":"user","timestamp":"{t}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"tum1","content":"ok"}}]}}}}"#
        ))
        .unwrap();
        let a = agent("r1", "wf_t", &[call, result]);
        assert_eq!(a.transcript_pending(), 0);
        assert_eq!(
            a.state(i64::MAX),
            AgentState::Running,
            "the heuristic alone"
        );

        let open = state(
            vec![a.clone()],
            vec![journal("wf_t", &[("Verify", &[("r1", "open")])], t)],
        );
        let r = row(&open, &open.agents["r1"]);
        assert_eq!(r.state, AgentState::Running);
        assert_eq!(r.waste.map(|w| w.reason), Some(WasteReason::Idle));

        let returned = state(
            vec![a],
            vec![journal("wf_t", &[("Verify", &[("r1", "ok")])], t)],
        );
        let r = row(&returned, &returned.agents["r1"]);
        assert_eq!(r.state, AgentState::Done);
        assert_eq!(r.waste, None, "its cost is not idle waste");
        assert_eq!(
            r.elapsed_ms,
            Some(0),
            "timed by its transcript, not the clock"
        );
        assert_eq!(totals(&[r]).running, 0);
    }

    #[test]
    fn workflows_on_fixture_w() {
        // A real run, composed by `scripts/compose-workflow-fixture.py`
        // (fixtures/README.md): six invocations, every first-call 429
        // agent, a sample of the others, two failed ids kept without a
        // transcript. Verify failed under an earlier script; the record's
        // script (the last invocation's) had already batched it.
        use crate::workflow_runs::{verdict, Cause, RunState};
        use crate::workflow_script::{Call, Pointer};
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-w.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let mut s = crate::load::state_from(&path, info);
        let run = "wf_0aa065ff-0a0";
        let rs = rows(&s, Sort::Waste, false);
        let v = verdict(&s, &rs, run);
        assert_eq!(v.state, RunState::Completed);
        assert_eq!(v.name.as_deref(), Some("sweep-4"));

        let verify = v.phases.iter().find(|p| p.title == "Verify").unwrap();
        let top = verify.causes.iter().max_by_key(|(_, n)| **n).unwrap();
        assert_eq!(*top.0, Cause::RateLimitFirst);
        assert_eq!(verify.causes.get(&Cause::RateLimitFirst), Some(&166));
        assert_eq!(verify.causes.get(&Cause::RateLimitMid), Some(&5));
        assert_eq!(
            verify.causes.get(&Cause::Unknown),
            Some(&2),
            "the two transcript-less ids, and nothing else"
        );
        assert_eq!(
            verify.pointer,
            Some(Pointer {
                line: 144,
                call: Call::Parallel
            })
        );
        assert!(verify.pointer_stale, "Verify failed under script v2");
        assert_eq!(v.fixes[0].cause, Cause::RateLimitFirst);
        assert_eq!(v.fixes[0].phase, "Verify");

        // The fixture files' mtimes are checkout times: the journal's
        // cannot move a run that has ended.
        for m in [
            Some(s.clock_ms()),
            Some(crate::app::now_ms()),
            Some(0),
            None,
        ] {
            s.workflow_journals[0].mtime_ms = m;
            assert_eq!(verdict(&s, &rs, run).state, RunState::Completed, "{m:?}");
        }
    }

    #[test]
    fn fixture_a_fork() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let s = crate::load::state_from(&path, info);
        let rs = rows(&s, Sort::Spend, false);
        assert_eq!(rs.len(), 1);
        let f = &rs[0];
        assert!(f.is_fork);
        assert_eq!(f.status, None, "its notification is in another session");
        assert_eq!(f.waste, None);
        assert!(!f.cold_start, "a fork is warm from its first own call");
        assert_eq!(f.returned_tokens, None);
        assert_eq!(f.inherited_context, Some(62_690));
        assert_eq!(f.state, AgentState::Done);
        assert!(f.cost.usd > 0.1);
        let t = totals(&rs);
        assert_eq!(t.waste_usd, 0.0);
        assert_eq!(t.returned_ratio, Some(0.0));
    }
}
