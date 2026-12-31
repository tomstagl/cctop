//! The Agents page (#90): what the helpers of each turn cost, who works or
//! failed, the team, the workflow runs, what runs in the background and which
//! servers need you. Words and figures are finished here, geometry is the
//! surfaces' (`src/ui/agents_page.rs`, `plugin/hooks/views/agents-page.tsx`).
//! Names the older views show already, states, times and costs only: no
//! prompt, no result, no argument of a command.

use crate::cells::Cells;
use std::cmp::Reverse;
use std::collections::BTreeSet;

use serde::Serialize;

use crate::agent_ledger::{self, AgentRow, Sort, TeammateRow, WorkflowGroup};
use crate::agents::{Agent, State as AgentState};
use crate::background;
use crate::coach_page::{Press, TipButton};
use crate::metrics::cost::{parse_ts_ms, Cost, Source};
use crate::team::{self, Liveness};
use crate::transcript::{TaskStatus, TestMarker};
use crate::ui::fmt;
use crate::ui::timeline::NOTES;
use crate::ui::State;
use crate::workflow_runs::RunState;

/// The most teammates, runs and background tasks with a row of their own.
const TEAM: usize = 5;
const RUNS: usize = 3;
const TASKS: usize = 3;
/// The most characters of a name; the surfaces break it over rows.
const NAME: usize = 80;
const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AgentsPage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headline: Option<String>,
    /// Over the chart; without one there is no chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<Caption>,
    /// What each turn cost, turn 1 first; empty when no turn has a price.
    pub turns: Vec<Spent>,
    /// Under the chart, where there is nobody to name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<&'static str>,
    /// Every helper that is named: who failed, was stopped or still works, and
    /// up to [`NOTES`] in all those who finished.
    pub helpers: Vec<Helper>,
    /// The others who finished.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<TeamPart>,
    pub runs: Vec<RunLine>,
    /// Those without a row, and how they stand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_more: Option<String>,
    pub background: Vec<Task>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_more: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub servers: Option<Servers>,
    /// The line that opens the list of them all, long and short.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<[String; 2]>,
}

/// Long and short.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Caption {
    pub all: [&'static str; 2],
    /// Where the first bar is the average of turns 1 to `{n}`.
    pub folded: [&'static str; 2],
    /// What the other colours are, each only where a turn has it.
    pub keys: Vec<Key>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Key {
    /// `strong` or `failed`: a part of a bar.
    pub paint: &'static str,
    pub words: [&'static str; 2],
}

/// USD of a turn with its helpers, and of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Spent {
    pub usd: f64,
    /// The helpers that did not fail.
    pub helpers: f64,
    pub failed: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Helper {
    /// The turn that started it, where the transcript says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<usize>,
    pub state: Work,
    /// A line leads from its turn to it.
    pub has_line: bool,
    /// With its state's words; without them where the mark and what is said
    /// tell the state too.
    pub names: Vec<String>,
    /// `3m 22s, ≈$0.36`, and `≈$0.36`.
    pub said: [String; 2],
}

/// In the order the page names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Failed,
    /// You or Claude stopped it.
    Stopped,
    Running,
    /// The session, or its process, ended under it.
    Unfinished,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TeamPart {
    pub words: String,
    /// That the session's cost has the team's in it, long and short.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<[&'static str; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    pub rows: Vec<Mate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<Counted>,
}

/// Those without a row, and what they cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Counted {
    pub words: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mate {
    pub name: String,
    pub model: String,
    pub state: MateState,
    pub word: String,
    /// `212k`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MateState {
    Working,
    /// Waits, or went silent.
    Idle,
    Finished,
    Failed,
    /// No transcript of it was found.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunLine {
    /// The run's id: a press opens its detail.
    pub run: String,
    pub words: String,
    /// The part of `words` that says how many of its agents failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    pub name: String,
    /// `11 hours 41 minutes`, and `11h 41m`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<[String; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Servers {
    pub lines: Vec<ServerLine>,
    pub button: TipButton,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ServerLine {
    /// `login`, `failed` or `stopped`.
    pub state: &'static str,
    pub text: String,
}

/// `≈$0.36`; nothing for what has no price and for what cost nothing.
fn money(c: Cost) -> Option<String> {
    let approx = if c.approx { "≈" } else { "" };
    match c.usd {
        _ if c.source == Source::Unpriced => None,
        v if v <= 0.0 => None,
        v if v < 0.005 => Some("<$0.01".into()),
        v => Some(format!("{approx}{}", crate::verdict::money(v))),
    }
}

/// `a`, `a and b`, `a, b and c`.
fn joined(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Without line breaks, and no longer than anyone reads: cut after a word.
fn named(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().collect();
    let all = words.join(" ");
    if all.cells() <= NAME {
        return all;
    }
    let most = all.split_cells(NAME).0;
    match most.rsplit_once(' ') {
        Some((head, _)) => format!("{head}…"),
        None => fmt::clip(&all, NAME),
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// One helper with what the page needs of it.
struct Found<'a> {
    row: &'a AgentRow,
    turn: Option<usize>,
    work: Work,
    since: Option<i64>,
    last_line_at: Option<i64>,
}

/// Whether an agent that has not ended can still go on: under a process that
/// runs, and has run since the agent's last line.
fn is_running(state: &State, a: &Agent) -> bool {
    can_go_on(state, a.last_line_at)
}

fn can_go_on(state: &State, last_line_at: Option<i64>) -> bool {
    let is_of_it = |started| last_line_at.is_none_or(|at| at >= started);
    state.session.alive && state.session.started_at_ms.is_none_or(is_of_it)
}

fn work(r: &AgentRow, alive: bool) -> Work {
    match (&r.status, r.state) {
        (Some(TaskStatus::Killed), _) => Work::Stopped,
        (_, AgentState::Failed) => Work::Failed,
        (_, AgentState::Done) => Work::Done,
        (_, AgentState::Running) if alive => Work::Running,
        (_, AgentState::Running) => Work::Unfinished,
    }
}

pub fn page(state: &State) -> AgentsPage {
    let rows = agent_ledger::rows(state, Sort::Started, false);
    // A run's agents are the run's.
    let mut found: Vec<Found> = rows
        .iter()
        .filter(|r| r.workflow.is_none())
        .map(|row| {
            let a = &state.agents[&row.id];
            Found {
                row,
                turn: state.turn_of_agent(a).filter(|t| *t > 0),
                work: work(row, is_running(state, a)),
                since: a.round_started_at(),
                last_line_at: a.last_line_at,
            }
        })
        .collect();
    // Stable: the newest first in each.
    found.sort_by_key(|f| f.work);
    let turns = spent(state, &found);
    let has_bars = turns.iter().any(|t| t.usd > 0.0);
    let sure = found.iter().filter(|f| f.work != Work::Done).count();
    let (shown, counted) = found.split_at(sure.max(NOTES).min(found.len()));
    let mut lines = 0;
    let helpers = shown
        .iter()
        .map(|f| {
            let has_line = has_bars && f.turn.is_some() && lines < NOTES;
            lines += usize::from(has_line);
            helper_of(state, f, has_line)
        })
        .collect();
    let groups = agent_ledger::workflow_groups(state, &rows);
    let (runs, runs_more) = run_lines(state, &groups);
    let mates = agent_ledger::teammate_rows(state, Sort::Spend, false);
    let mut tasks = background::running(state);
    let more_tasks = tasks.len().saturating_sub(TASKS);
    tasks.truncate(TASKS);
    AgentsPage {
        headline: headline(state, &found),
        caption: (!turns.is_empty()).then(|| caption(&turns, has_bars)),
        none: match (found.is_empty(), turns.is_empty()) {
            (_, true) => Some("No turns yet."),
            (true, _) => Some("no helpers in these turns"),
            _ => None,
        },
        turns: if has_bars { turns } else { Vec::new() },
        helpers,
        more: (!counted.is_empty()).then(|| {
            let cost = summed(counted.iter().map(|f| Some(f.row.cost)));
            let cost = cost.map_or(String::new(), |c| format!(", {c}"));
            format!("and {} more finished{cost}", counted.len())
        }),
        team: team_part(state, &mates),
        runs,
        runs_more,
        background: tasks
            .into_iter()
            .map(|t| Task {
                name: t.name,
                time: t.started_at_ms.map(|at| {
                    let ms = state.clock_ms() - at;
                    [state.ages().spoken(ms), state.ages().lasted(ms)]
                }),
            })
            .collect(),
        background_more: (more_tasks > 0).then(|| format!("and {more_tasks} more")),
        servers: servers_part(state),
        list: list(state, found.len(), groups.len()),
    }
}

/// Turn by turn what `verdict::turn_costs` says, and the helpers' part of it.
fn spent(state: &State, found: &[Found]) -> Vec<Spent> {
    let mut out = vec![Spent::default(); state.agg.turns.len()];
    for (turn, usd) in crate::verdict::turn_costs(state) {
        if let Some(t) = out.get_mut(turn - 1) {
            t.usd = usd;
        }
    }
    for f in found {
        // A turn without a price has no bar, and no part of one.
        let turn = f.turn.and_then(|t| out.get_mut(t - 1));
        if let Some(t) = turn.filter(|t| t.usd > 0.0) {
            match f.work {
                Work::Failed => t.failed += f.row.cost.usd,
                _ => t.helpers += f.row.cost.usd,
            }
        }
    }
    let round = |v: f64| (v * 1e6).round() / 1e6;
    for t in &mut out {
        *t = Spent {
            usd: round(t.usd),
            helpers: round(t.helpers),
            failed: round(t.failed),
        };
    }
    out
}

fn caption(turns: &[Spent], has_bars: bool) -> Caption {
    if !has_bars {
        let none = ["No turn has a price yet."; 2];
        return Caption {
            all: none,
            folded: none,
            keys: Vec::new(),
        };
    }
    let has = |of: fn(&Spent) -> f64| turns.iter().any(|t| of(t) > 0.0);
    let strong = has(|t| t.helpers).then_some(Key {
        paint: "strong",
        words: ["a helper", "helper"],
    });
    let failed = has(|t| t.failed).then_some(Key {
        paint: "failed",
        words: ["a helper that failed", "failed"],
    });
    Caption {
        all: ["What each turn cost.", "Cost of each turn."],
        folded: [
            "What each turn cost, turns 1 to {n} averaged.",
            "Cost a turn, ‹{n} averaged.",
        ],
        keys: strong.into_iter().chain(failed).collect(),
    }
}

/// The sum of those that have a price.
fn summed(costs: impl Iterator<Item = Option<Cost>>) -> Option<String> {
    let priced = costs.flatten().filter(|c| c.source != Source::Unpriced);
    money(priced.reduce(|a, b| a.plus(b))?)
}

fn helper_of(state: &State, f: &Found, has_line: bool) -> Helper {
    let r = f.row;
    let called = [&r.description, &r.agent_type];
    let called = called.into_iter().map(|s| named(s)).find(|s| !s.is_empty());
    let called = called.unwrap_or_else(|| "A helper".into());
    let names = match f.work {
        Work::Failed => vec![format!("{called} failed"), called],
        Work::Stopped => vec![format!("{called} stopped")],
        Work::Running => vec![format!("{called}, still running"), called],
        Work::Unfinished => vec![format!("{called}, never finished")],
        Work::Done => vec![called],
    };
    let time = match f.work {
        Work::Running => r.elapsed_ms.map(|ms| state.ages().lasted(ms)),
        // What Claude Code measured, else from its first line to its last.
        _ => {
            let said = r.status.as_ref().and(r.elapsed_ms);
            let span = f.since.zip(f.last_line_at).map(|(s, l)| l - s);
            said.or(span).map(fmt::lasted_ms)
        }
    };
    let cost = money(r.cost);
    let said = [time.as_deref(), cost.as_deref()].into_iter().flatten();
    let said = said.collect::<Vec<_>>().join(", ");
    let so_far = match f.work {
        Work::Running if !said.is_empty() => " so far",
        _ => "",
    };
    Helper {
        turn: f.turn,
        state: f.work,
        has_line,
        names,
        said: [format!("{said}{so_far}"), cost.or(time).unwrap_or_default()],
    }
}

fn headline(state: &State, found: &[Found]) -> Option<String> {
    let of = |w: Work| found.iter().filter(|f| f.work == w).collect::<Vec<_>>();
    let failed = of(Work::Failed);
    if let Some(newest) = failed.first() {
        let tests = tests_passed_since(state, &failed);
        // It may have failed long after the turn that started it.
        let word = if failed_in_its_turn(state, newest) {
            "in"
        } else {
            "from"
        };
        let head = match (failed.len(), newest.turn, tests) {
            (1, None, _) => "One helper failed".to_string(),
            (1, Some(t), _) if word == "in" => format!("One helper failed in turn {t}"),
            (1, Some(t), _) => format!("One helper of turn {t} failed"),
            (n, None, _) => format!("{n} helpers failed"),
            (n, Some(t), None) => format!("{n} helpers failed, the last {word} turn {t}"),
            (n, Some(t), Some(_)) => format!("{n} helpers failed, last {word} turn {t}"),
        };
        return Some(match (failed.len(), tests) {
            (_, None) => head,
            (1, Some(t)) => format!("{head}; the tests passed in turn {t}"),
            (_, Some(t)) => format!("{head}; tests passed in turn {t}"),
        });
    }
    let (stopped, running, unfinished) = (
        of(Work::Stopped),
        of(Work::Running).len(),
        of(Work::Unfinished).len(),
    );
    Some(match (stopped.len(), running, unfinished, found.len()) {
        (_, _, _, 0) => return None,
        (1, ..) => match stopped[0].turn {
            Some(t) => format!("One helper of turn {t} was stopped"),
            None => "One helper was stopped".into(),
        },
        (n @ 2.., ..) => format!("{n} helpers were stopped"),
        (0, 1, ..) => "One helper is still working".into(),
        (0, n @ 2.., ..) => format!("{n} helpers are still working"),
        (0, 0, 1, 1) => "One helper never finished".into(),
        (0, 0, n @ 1.., all) => format!("{n} of {all} helpers never finished"),
        (0, 0, 0, 1) => "One helper finished".into(),
        (0, 0, 0, 2) => "Both helpers finished".into(),
        (0, 0, 0, n) => format!("All {n} helpers finished"),
    })
}

/// Its last line is older than the turn after the one that started it.
fn failed_in_its_turn(state: &State, f: &Found) -> bool {
    // Turns count from 1: the next one's index is this one's number.
    let next = f.turn.and_then(|t| state.agg.turns.get(t));
    let next = next.and_then(|t| parse_ts_ms(t.started_at.as_deref()?));
    next.is_none_or(|next| f.last_line_at.is_none_or(|at| at < next))
}

/// The turn of the last test run, when it passed and began after the last
/// helper had failed. It says no more than that: whether the tests cover what
/// the helper was to do is not known.
fn tests_passed_since(state: &State, failed: &[&Found]) -> Option<usize> {
    let at = failed.iter().map(|f| f.last_line_at);
    let at = at.collect::<Option<Vec<i64>>>()?.into_iter().max()?;
    let calls = state.tools.calls.iter().rev();
    let mut runs = calls.filter(|c| c.is_confirmed_test() && c.finished_at.is_some());
    let last = runs.next()?;
    let has_passed = last.test_marker == TestMarker::Passed && !last.is_error;
    (has_passed && last.started_at? > at).then_some(last.turn)
}

/// `alive`: the session's process runs. In one that ended nobody works or
/// waits, whatever the last line says.
fn mate_of(r: &TeammateRow, alive: bool) -> Mate {
    let (state, word) = match (r.waste, r.state) {
        (_, Liveness::Missing) => (MateState::Missing, "no transcript".into()),
        (Some(w), _) if w.reason == team::WasteReason::Errored => {
            (MateState::Failed, "failed".into())
        }
        (_, Liveness::Active | Liveness::Recent) if !alive => (MateState::Idle, "gone".into()),
        (Some(w), _) => (
            MateState::Idle,
            format!("idle {}", idle(r, w.idle_ms.unwrap_or(0))),
        ),
        (None, Liveness::Active | Liveness::Recent) => (MateState::Working, "working".into()),
        // Silent, and nothing says that it ended.
        (None, Liveness::Gone) => (MateState::Idle, "gone".into()),
        (None, Liveness::Ended) => (MateState::Finished, "finished".into()),
    };
    let is_known = state != MateState::Missing;
    Mate {
        name: named(&r.name),
        model: fmt::model_name(&r.model),
        state,
        word,
        context: (is_known && r.context > 0).then(|| fmt::tokens(r.context)),
        cost: r.cost.and_then(money),
    }
}

/// `12m`, `2h10`, `15h`, `3d`: five cells at most, the column's.
fn idle(r: &TeammateRow, ms: i64) -> String {
    match ms {
        _ if ms >= DAY_MS => format!("{}d", ms / DAY_MS),
        _ if ms >= 10 * 3_600_000 => format!("{}h", ms / 3_600_000),
        _ => r.ages.short(ms),
    }
}

/// `, 2 working`; nothing for none.
fn how_many(mates: &[Mate], state: MateState, word: &str) -> String {
    match mates.iter().filter(|m| m.state == state).count() {
        0 => String::new(),
        n => format!(", {n} {word}"),
    }
}

fn team_part(state: &State, rows: &[TeammateRow]) -> Option<TeamPart> {
    state.team.as_ref()?;
    let mut mates: Vec<Mate> = {
        let alive = state.session.alive;
        rows.iter().map(|r| mate_of(r, alive)).collect()
    };
    if mates.is_empty() {
        return None;
    }
    let working = how_many(&mates, MateState::Working, "working");
    let words = format!("{}{working}", plural(mates.len(), "teammate"));
    let rest = mates.split_off(mates.len().min(TEAM));
    let more = (!rest.is_empty()).then(|| Counted {
        words: format!(
            "and {} more{}{}",
            rest.len(),
            how_many(&rest, MateState::Working, "working"),
            how_many(&rest, MateState::Failed, "failed"),
        ),
        cost: summed(rows[TEAM..].iter().map(|r| r.cost)),
    });
    let cost = state.team_cost().and_then(money);
    Some(TeamPart {
        words,
        // As `State::cost_combined` counts it, on the Overview and in every
        // answer; the Tokens panel's `a` moves that panel's own figure only.
        total: cost
            .as_ref()
            .map(|_| ["in the session total", "in the total"]),
        cost,
        rows: mates,
        more,
    })
}

/// How a run stands, in the order the page names them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Going {
    /// `Live`, or `Stalled`: it goes on as far as anyone knows.
    On,
    /// The session, or its process, ended under it.
    Unfinished,
    Failed,
    Over,
}

fn going(state: &State, g: &WorkflowGroup) -> Going {
    let v = &g.verdict;
    match v.state {
        RunState::Live | RunState::Stalled if can_go_on(state, v.last_activity_ms) => Going::On,
        RunState::Live | RunState::Stalled => Going::Unfinished,
        RunState::Failed => Going::Failed,
        _ if v.failed > 0 => Going::Failed,
        _ => Going::Over,
    }
}

/// The runs that are not simply over, the newest first of each kind; and the
/// ones without a row, counted.
fn run_lines(state: &State, groups: &[WorkflowGroup]) -> (Vec<RunLine>, Option<String>) {
    let all = groups.iter().map(|g| (going(state, g), g));
    let mut shown: Vec<(Going, &WorkflowGroup)> = all.filter(|(w, _)| *w != Going::Over).collect();
    shown.sort_by_key(|(w, g)| (*w, Reverse(g.verdict.last_activity_ms)));
    let rest = shown.split_off(shown.len().min(RUNS));
    let is_quiet = |g: &WorkflowGroup| g.verdict.state == RunState::Stalled;
    let count = |word: &str, is: &dyn Fn(Going, &WorkflowGroup) -> bool| match rest
        .iter()
        .filter(|(w, g)| is(*w, g))
        .count()
    {
        0 => String::new(),
        n => format!(", {n} {word}"),
    };
    let more = (!rest.is_empty()).then(|| {
        format!(
            "and {} more{}{}{}{}",
            rest.len(),
            count("running", &|w, g| w == Going::On && !is_quiet(g)),
            count("quiet", &|w, g| w == Going::On && is_quiet(g)),
            count("unfinished", &|w, _| w == Going::Unfinished),
            count("failed", &|w, _| w == Going::Failed),
        )
    });
    let lines = shown.into_iter().map(|(_, g)| run_line(state, g));
    (lines.collect(), more)
}

fn run_line(state: &State, g: &WorkflowGroup) -> RunLine {
    let v = &g.verdict;
    let name = match g.name.as_deref().map(named).filter(|n| !n.is_empty()) {
        Some(name) => name,
        None => fmt::clip(&g.run, 11),
    };
    // Which step it is in is known, how many there will be is not.
    let step = match v.phases.last() {
        Some(p) if !p.title.is_empty() => {
            let n = v.phases.iter().filter(|p| !p.title.is_empty()).count();
            format!(", step {n}: {}", named(&p.title))
        }
        _ => String::new(),
    };
    let failed = match (v.state, v.failed) {
        (RunState::Failed, 0) => Some("failed".to_string()),
        (RunState::Failed, n) => Some(format!("failed, {} failed too", plural(n, "agent"))),
        (_, 0) => None,
        (_, n) => Some(format!("{n} failed")),
    };
    let count = failed.as_ref().map_or(String::new(), |f| format!(", {f}"));
    let words = match v.state {
        _ if going(state, g) == Going::Unfinished => format!("{name}, never finished{count}"),
        RunState::Live => format!("{name}{step}{count}"),
        RunState::Stalled => {
            let quiet = state.clock_ms() - v.last_activity_ms.unwrap_or(state.clock_ms());
            format!(
                "{name}{step}{count}, no news for {}",
                state.ages().lasted(quiet)
            )
        }
        RunState::Completed => format!("{name}, finished{count}"),
        RunState::Killed => format!("{name}, stopped{count}"),
        RunState::Failed => format!("{name}, {}", failed.as_deref().unwrap_or("failed")),
    };
    RunLine {
        run: g.run.clone(),
        words,
        failed,
        cost: money(g.cost),
    }
}

fn servers_part(state: &State) -> Option<Servers> {
    let here = |n: &String| state.procs.mcp.iter().any(|m| m.name == *n);
    let login = &state.mcp_needs_auth;
    let failed = &state.mcp_failed;
    let failed: Vec<&String> = failed.iter().filter(|n| !login.contains(n)).collect();
    let known = |n: &String| login.contains(n) || failed.contains(&n);
    let stopped = state
        .procs
        .mcp_stopped
        .iter()
        .filter(|n| !here(n) && !known(n));
    let stopped: Vec<&String> = stopped.collect();
    let line = |state, names: Vec<&String>, verb: [&str; 2]| {
        let verb = verb[usize::from(names.len() > 1)];
        let names: Vec<String> = names.into_iter().map(|n| named(n)).collect();
        (!names.is_empty()).then(|| ServerLine {
            state,
            text: format!("{} {verb}", joined(&names)),
        })
    };
    let lines: Vec<ServerLine> = [
        line(
            "login",
            login.iter().collect(),
            ["needs a login", "need a login"],
        ),
        line("failed", failed, ["failed to start"; 2]),
        line("stopped", stopped, ["stopped"; 2]),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!lines.is_empty()).then(|| Servers {
        lines,
        button: TipButton {
            label: "Put /mcp in the box".into(),
            short: "/mcp",
            kind: Press::Fill,
            text: "/mcp".into(),
        },
    })
}

fn list(state: &State, helpers: usize, runs: usize) -> Option<[String; 2]> {
    let mut servers: BTreeSet<&str> = state.procs.mcp.iter().map(|m| m.name.as_str()).collect();
    for names in [
        &state.mcp_needs_auth,
        &state.mcp_failed,
        &state.procs.mcp_stopped,
    ] {
        servers.extend(names.iter().map(String::as_str));
    }
    let counts = [
        (helpers, "helper"),
        (
            state.team.as_ref().map_or(0, |t| t.members.len()),
            "teammate",
        ),
        (runs, "workflow run"),
        (servers.len(), "server"),
        // What the hook listed; the list says its id and state.
        (state.tasks.len(), "background task"),
    ];
    let there: Vec<(usize, &str)> = counts.into_iter().filter(|c| c.0 > 0).collect();
    let words: Vec<String> = there.iter().map(|(n, one)| plural(*n, one)).collect();
    let long = match there[..] {
        [] => return None,
        [(2, one)] => format!("Both {one}s"),
        [(1, _), ..] => joined(&words),
        _ => format!("All {}", joined(&words)),
    };
    Some([long, "Every helper, teammate and server".into()])
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::fixtures::prompt;
    use crate::advisor::rules::witness::bash;
    use crate::agents::{Agent, Meta};
    use crate::background::tests_support::starts;
    use crate::metrics::cost::parse_ts_ms;
    use crate::metrics::{Pricing, Usage};
    use crate::procs::McpServer;
    use crate::team::{Source, Team, Teammate};
    use crate::transcript::{Line, TaskNotification, TaskStatus};
    use crate::ui::State;
    use crate::workflow_runs::test_support::{agent as of_run, journal};

    const OPUS: &str = "claude-opus-5-5";
    /// What the turns of the drawing cost, their helpers with them.
    const COSTS: [f64; 14] = [
        0.46, 0.52, 0.61, 0.58, 0.84, 0.71, 0.93, 1.02, 1.10, 0.88, 1.36, 1.52, 1.96, 2.33,
    ];

    /// Second `sec` of turn `n`; a turn takes five minutes.
    pub fn at(n: usize, sec: usize) -> String {
        let s = n * 300 + sec;
        let (h, m) = (10 + s / 3600, s / 60 % 60);
        format!(
            "2026-01-{:02}T{:02}:{m:02}:{:02}.000Z",
            1 + h / 24,
            h % 24,
            s % 60
        )
    }

    fn ms(n: usize, sec: usize) -> i64 {
        parse_ts_ms(&at(n, sec)).unwrap()
    }

    /// A response that costs `usd` with `context` tokens in its prompt; it
    /// ends the turn, or calls a tool that has not answered.
    fn worth(id: &str, ts: &str, model: &str, context: u64, usd: f64, ends: bool) -> Line {
        let prices = Pricing::bundled();
        let cost = |output| {
            let u = Usage {
                cache_read: context,
                output,
                ..Default::default()
            };
            prices.estimate_all([&u], model).unwrap()
        };
        let none = cost(0);
        let output = ((usd - none) / (cost(1_000_000) - none) * 1e6).round() as u64;
        let (block, stop) = match ends {
            true => (r#"{"type":"text","text":"ok"}"#, "end_turn"),
            false => (
                r#"{"type":"tool_use","id":"t","name":"Bash","input":{}}"#,
                "tool_use",
            ),
        };
        Line::parse(&format!(r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}","model":"{model}","content":[{block}],"stop_reason":"{stop}","usage":{{"cache_read_input_tokens":{context},"output_tokens":{output}}}}}}}"#)).unwrap()
    }

    /// `turns` turns that cost what the drawing's do; `more` adds to one. The
    /// clock stands two minutes into the last.
    pub fn session(turns: usize, more: impl Fn(&mut State, usize)) -> State {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = true;
        s.session.cwd = "/p".into();
        for t in 1..=turns {
            s.apply(&prompt(&at(t, 0)));
            more(&mut s, t);
            let so_far = crate::verdict::agent_costs(&s).get(&t).copied();
            let own = s
                .cost
                .pricing()
                .estimate_all(s.agg.usages_of(t), "claude-opus-5");
            let left = COSTS[(t - 1) % 14] - so_far.unwrap_or(0.0) - own.unwrap_or(0.0);
            s.apply(&worth(
                &format!("m{t}"),
                &at(t, 130),
                "claude-opus-5",
                1_000,
                left,
                true,
            ));
        }
        s.now_ms = ms(turns.max(1), 134);
        s.clock_override = true;
        s
    }

    /// How a helper stands: `failed`, `stopped`, `running`, `done`.
    pub fn helper(s: &mut State, turn: usize, name: &str, how: &str, secs: usize, usd: f64) {
        let id = format!("{:017x}", 0xa0 + s.agents.len());
        let meta = Meta {
            agent_type: "Explore".into(),
            description: name.into(),
            ..Default::default()
        };
        let mut a = Agent::new(&id, meta);
        let first = Line::parse(&format!(
            r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":"zebra"}}}}"#,
            at(turn, 10)
        ))
        .unwrap();
        a.push(&first);
        let end = if how == "running" {
            10 + secs / 2
        } else {
            10 + secs
        };
        a.push(&worth(
            "x",
            &at(turn, end),
            OPUS,
            10_000,
            usd,
            how == "done",
        ));
        a.launched_turn = (turn > 0).then_some(turn);
        a.notified = match how {
            "failed" => Some(TaskStatus::Failed),
            "stopped" => Some(TaskStatus::Killed),
            _ => None,
        }
        .map(|status| TaskNotification {
            task_id: id.clone(),
            tool_use_id: None,
            status,
            result_chars: None,
            summary_chars: 0,
            subagent_tokens: None,
            tool_uses: None,
            duration_ms: Some(secs as u64 * 1000),
            workflow: None,
        });
        s.agents.insert(id, a);
    }

    pub fn tests_ran(s: &mut State, turn: usize, out: &str, extra: &str) {
        let id = format!("c{}", s.tools.calls.len());
        bash(s, &id, &at(turn, 45), "cargo test", out, extra);
    }

    pub const PASSED: &str = "3 passed, 0 failed";
    pub const FAILED: &str = "test result: FAILED. 1 passed; 2 failed";

    /// A teammate: `how` is `working`, `finished`, `idle`, `failed` or
    /// `missing`.
    pub fn mate(s: &mut State, name: &str, model: &str, context: u64, usd: f64, how: &str) {
        let now = s.now_ms;
        let ts = |ago: i64| {
            let at = now - ago;
            let day = crate::ui::fmt::date_ymd(at);
            format!(
                "{day}T{}:{:02}.000Z",
                crate::ui::fmt::clock_hhmm(at),
                at / 1000 % 60
            )
        };
        let mut m = Teammate::new(name, Pricing::bundled());
        m.model = model.into();
        if how != "missing" {
            m.path = Some("/t.jsonl".into());
            let last = ts(match how {
                "idle" => 12 * 60_000,
                "silent" => 6 * 60_000,
                _ => 90_000,
            });
            m.push(&prompt(&ts(20 * 60_000)));
            m.push(&worth("x", &last, model, context, usd, true));
            if how == "failed" {
                m.push(&crate::workflow_runs::test_support::err(
                    &ts(80_000),
                    500,
                    "api_error",
                ));
            }
        }
        m.is_active = (how != "silent").then_some(how != "finished");
        let team = s.team.get_or_insert_with(|| Team {
            name: "session-0".into(),
            source: Source::Config,
            members: Default::default(),
            looked_in: Vec::new(),
            dir_seen: true,
        });
        team.members.insert(name.into(), m);
    }

    /// The build workflow in its second phase, for `usd`.
    pub fn workflow(s: &mut State, usd: f64) {
        let t = s.agg.turns.len();
        let mut line = |id: &str, ends| {
            let l = worth(id, &at(t, 120), OPUS, 10_000, usd / 2.0, ends);
            s.agents.insert(id.into(), of_run(id, "wf_build", &[l]));
        };
        line("w1", true);
        line("w2", false);
        let phases: [(&str, &[(&str, &str)]); 2] =
            [("Build", &[("w1", "ok")]), ("Verify", &[("w2", "open")])];
        s.workflow_journals
            .push(journal("wf_build", &phases, &at(t, 120)));
        s.tools
            .workflow_launches
            .push(crate::tools::WorkflowLaunch {
                tool_use_id: "wf".into(),
                task_id: None,
                run_id: Some("wf_build".into()),
                name: Some("build ticket".into()),
                at_ms: parse_ts_ms(&at(t, 20)),
            });
    }

    pub fn server(name: &str) -> McpServer {
        McpServer {
            name: name.into(),
            pid: 9001,
            rss_bytes: 41 << 20,
            cpu_pct: 0.0,
            elapsed_s: 900,
            restarts: 2,
            started_ms: None,
        }
    }

    /// The drawing's session: helpers in the turns 5, 11 and 14 of 14, the
    /// tests passed in turn 12, a team of three, a workflow in its second
    /// step, a command since 41 minutes and a server that needs a login.
    pub fn drawing() -> State {
        let mut s = session(14, |s, t| match t {
            5 => helper(s, t, "Explore the parser", "done", 70, 0.18),
            6 => starts(s, "b1", &at(t, 74), "npm run dev"),
            11 => helper(s, t, "Run the test suite", "failed", 202, 0.36),
            12 => tests_ran(s, t, PASSED, ""),
            14 => helper(s, t, "Review the diff", "running", 124, 0.41),
            _ => {}
        });
        mate(
            &mut s,
            "parser",
            "claude-sonnet-5-5",
            212_000,
            1.85,
            "working",
        );
        mate(&mut s, "tests", "claude-haiku-5-5", 88_000, 0.22, "working");
        mate(
            &mut s,
            "review",
            "claude-opus-5-5",
            64_000,
            0.93,
            "finished",
        );
        workflow(&mut s, 1.20);
        s.mcp_needs_auth = vec!["playwright".into()];
        s.procs.mcp = vec![server("github"), server("linear")];
        s
    }

    /// Nobody but Claude.
    pub fn none() -> State {
        session(5, |_, _| {})
    }

    pub fn one(how: &str) -> State {
        session(5, |s, t| {
            if t == 3 {
                helper(s, t, "Explore the parser", how, 70, 0.18);
            }
        })
    }

    /// Seventeen that finished, two that failed and one that runs.
    pub fn twenty() -> State {
        session(14, |s, t| {
            let done = match t {
                1..=3 | 9 => 2,
                14 => 0,
                _ => 1,
            };
            for i in 0..done {
                let name = format!("Look at part {t}.{i}");
                helper(s, t, &name, "done", 40, 0.05);
            }
            match t {
                4 | 8 => helper(s, t, &format!("Run suite {t}"), "failed", 202, 0.10),
                14 => helper(s, t, "Review the diff", "running", 124, 0.41),
                _ => {}
            }
        })
    }

    /// Seven failed and two that still run.
    pub fn failed() -> State {
        session(10, |s, t| match t {
            1..=7 => helper(
                s,
                t,
                &format!("Try way {t} of the migration"),
                "failed",
                65,
                0.12,
            ),
            9 | 10 => helper(s, t, &format!("Check table {t}"), "running", 90, 0.10),
            _ => {}
        })
    }

    pub fn team() -> State {
        team_of([
            "working", "working", "idle", "failed", "finished", "finished", "working", "missing",
        ])
    }

    /// Its three without a row still work or failed.
    pub fn crowd() -> State {
        team_of([
            "working", "working", "finished", "finished", "finished", "working", "failed",
            "working",
        ])
    }

    /// Costs of eight cells and more.
    pub fn costly() -> State {
        let mut s = none();
        for (i, usd) in [1_234.56, 123.45, 9.5].into_iter().enumerate() {
            let name = format!("member-{}", i + 1);
            mate(&mut s, &name, "claude-sonnet-5-5", 50_000, usd, "working");
        }
        s
    }

    fn team_of(all: [&str; 8]) -> State {
        let mut s = none();
        for (i, how) in all.iter().enumerate() {
            let usd = 1.6 - 0.2 * i as f64;
            mate(
                &mut s,
                &format!("member-{}", i + 1),
                "claude-sonnet-5-5",
                50_000,
                usd,
                how,
            );
        }
        s
    }

    /// Fixture W's live cut, a real run, at its moment.
    pub fn live_run() -> State {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-w-live.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let mut s = crate::load::state_from(&path, info);
        s.clock_override = true;
        s.session.alive = true;
        s.now_ms = include_str!("../fixtures/session-w-live.now")
            .trim()
            .parse()
            .unwrap();
        s
    }

    pub fn in_background() -> State {
        session(9, |s, t| {
            if t <= 5 {
                let cmd = [
                    "npm run dev",
                    "cargo watch",
                    "make serve",
                    "tail -f x",
                    "npm run docs",
                ];
                starts(s, &format!("b{t}"), &at(t, 14), cmd[t - 1]);
            }
        })
    }

    /// Since 11 hours and 41 minutes, and a name nearly as wide as the column.
    pub fn for_hours() -> State {
        let mut s = session(9, |s, t| {
            if (1..=3).contains(&t) {
                let cmd = [
                    "npm run dev",
                    "docker compose up",
                    "python3 scripts/preview.py",
                ];
                starts(s, &format!("b{t}"), &at(t, 14), cmd[t - 1]);
            }
        });
        s.now_ms = ms(1, 14) + (11 * 60 + 41) * 60_000;
        s
    }

    pub fn servers() -> State {
        let mut s = none();
        let names = |all: &[&str]| all.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        s.mcp_needs_auth = names(&["github", "gitlab", "jira", "confluence"]);
        s.mcp_failed = names(&["linear", "figma"]);
        s.procs.mcp_stopped = names(&["playwright"]);
        s.procs.mcp = vec![server("sentry")];
        s
    }

    /// 120 turns with helpers at both ends and in the middle.
    pub fn long() -> State {
        session(120, |s, t| match t {
            3 => helper(s, t, "Read every rule of the validator", "failed", 65, 0.12),
            60 => helper(s, t, "Explore the parser", "done", 65, 0.12),
            118 => helper(s, t, "Review the diff", "running", 700, 0.12),
            _ => {}
        })
    }

    /// Names of helpers and teammates longer than their columns.
    pub fn names() -> State {
        let mut s = session(14, |s, t| {
            match t {
            2 => helper(
                s,
                0,
                "Check whether a setup step needs the user personally",
                "done",
                70,
                0.13,
            ),
            9 => helper(s, t, "Look through all the places that mention the settings and list each one that still reads the old configuration file", "failed", 202, 0.36),
            10 => helper(s, t, "Compare the release notes of the last two versions with the code", "stopped", 40, 0.21),
            13 => helper(s, t, "Review every change of the validator since the last release", "running", 124, 0.41),
            _ => {}
        }
        });
        for (name, usd, how) in [
            ("release-manager", 1.60, "working"),
            ("documentation-writer", 0.90, "finished"),
            ("qa", 0.0, "missing"),
        ] {
            mate(&mut s, name, "claude-sonnet-5-5", 50_000, usd, how);
        }
        s
    }

    /// Before the first turn, one server needs a login.
    pub fn start() -> State {
        let mut s = session(0, |_, _| {});
        s.mcp_needs_auth = vec!["playwright".into()];
        s
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::witness;
    use crate::transcript::Line;

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    fn names(p: &AgentsPage) -> Vec<&str> {
        p.helpers.iter().map(|h| h.names[0].as_str()).collect()
    }

    fn head(s: &State) -> String {
        page(s).headline.unwrap_or_default()
    }

    fn json(p: &AgentsPage) -> String {
        serde_json::to_string(p).unwrap()
    }

    #[test]
    fn the_page_is_the_drawings() {
        let p = page(&drawing());
        assert_eq!(
            p.headline.as_deref(),
            Some("One helper failed in turn 11; the tests passed in turn 12")
        );
        let c = p.caption.as_ref().unwrap();
        assert_eq!(c.all[0], "What each turn cost.");
        let keys: Vec<_> = c.keys.iter().map(|k| (k.paint, k.words[0])).collect();
        assert_eq!(
            keys,
            [("strong", "a helper"), ("failed", "a helper that failed")]
        );
        let usd: Vec<f64> = p
            .turns
            .iter()
            .map(|t| (t.usd * 100.0).round() / 100.0)
            .collect();
        assert_eq!(
            usd,
            [0.46, 0.52, 0.61, 0.58, 0.84, 0.71, 0.93, 1.02, 1.10, 0.88, 1.36, 1.52, 1.96, 2.33]
        );
        let round = |v: f64| (v * 100.0).round() / 100.0;
        for (i, t) in p.turns.iter().enumerate() {
            let want = match i + 1 {
                5 => (0.18, 0.0),
                11 => (0.0, 0.36),
                14 => (0.41, 0.0),
                _ => (0.0, 0.0),
            };
            assert_eq!((round(t.helpers), round(t.failed)), want, "turn {}", i + 1);
        }
        assert_eq!(p.none, None);
        let helpers: Vec<_> = p
            .helpers
            .iter()
            .map(|h| {
                (
                    h.turn,
                    h.state,
                    h.has_line,
                    h.names[0].as_str(),
                    h.said[0].as_str(),
                )
            })
            .collect();
        assert_eq!(
            helpers,
            [
                (
                    Some(11),
                    Work::Failed,
                    true,
                    "Run the test suite failed",
                    "3m 22s, ≈$0.36"
                ),
                (
                    Some(14),
                    Work::Running,
                    true,
                    "Review the diff, still running",
                    "2m 04s, ≈$0.41 so far"
                ),
                (
                    Some(5),
                    Work::Done,
                    true,
                    "Explore the parser",
                    "1m 10s, ≈$0.18"
                ),
            ]
        );
        assert_eq!(p.helpers[0].said[1], "≈$0.36");
        assert_eq!(p.more, None);
        let t = p.team.as_ref().unwrap();
        assert_eq!(t.words, "3 teammates, 2 working");
        assert_eq!(t.total, Some(["in the session total", "in the total"]));
        assert_eq!(t.cost.as_deref(), Some("≈$3.00"));
        let rows: Vec<_> = t
            .rows
            .iter()
            .map(|m| {
                let (context, cost) = (m.context.as_deref(), m.cost.as_deref());
                (
                    m.name.as_str(),
                    m.model.as_str(),
                    m.word.as_str(),
                    context,
                    cost,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "parser",
                    "Sonnet 5.5",
                    "working",
                    Some("212k"),
                    Some("≈$1.85")
                ),
                (
                    "review",
                    "Opus 5.5",
                    "finished",
                    Some("64k"),
                    Some("≈$0.93")
                ),
                ("tests", "Haiku 5.5", "working", Some("88k"), Some("≈$0.22")),
            ]
        );
        assert_eq!(p.runs.len(), 1);
        assert_eq!(p.runs[0].words, "build ticket, step 2: Verify");
        assert_eq!(p.runs[0].cost.as_deref(), Some("≈$1.20"));
        assert_eq!(p.background[0].name, "npm run dev");
        assert_eq!(p.background[0].time.as_ref().unwrap()[0], "41 minutes");
        let servers = p.servers.as_ref().unwrap();
        assert_eq!(servers.lines[0].text, "playwright needs a login");
        assert_eq!(servers.button.label, "Put /mcp in the box");
        assert_eq!(
            p.list.as_ref().unwrap()[0],
            "All 3 helpers, 3 teammates, 1 workflow run and 3 servers"
        );
    }

    #[test]
    fn no_helpers() {
        let p = page(&none());
        assert_eq!((p.headline.as_ref(), p.list.as_ref()), (None, None));
        assert!(p.caption.as_ref().unwrap().keys.is_empty());
        assert_eq!(p.none, Some("no helpers in these turns"));
        assert_eq!(p.turns.len(), 5);
        assert!(p.turns.iter().all(|t| t.usd > 0.4 && t.helpers == 0.0));
        let start = page(&start());
        assert_eq!((start.caption, start.none), (None, Some("No turns yet.")));
        assert!(start.servers.is_some());
        assert_eq!(start.list.unwrap()[0], "1 server");
    }

    #[test]
    fn one_helper() {
        for (how, alive, headline, name, said) in [
            (
                "failed",
                true,
                "One helper failed in turn 3",
                "Explore the parser failed",
                "1m 10s, ≈$0.18",
            ),
            (
                "stopped",
                true,
                "One helper of turn 3 was stopped",
                "Explore the parser stopped",
                "1m 10s, ≈$0.18",
            ),
            (
                "running",
                true,
                "One helper is still working",
                "Explore the parser, still running",
                "12m 04s, ≈$0.18 so far",
            ),
            (
                "running",
                false,
                "One helper never finished",
                "Explore the parser, never finished",
                "35s, ≈$0.18",
            ),
            (
                "done",
                true,
                "One helper finished",
                "Explore the parser",
                "1m 10s, ≈$0.18",
            ),
        ] {
            let mut s = one(how);
            s.session.alive = alive;
            let p = page(&s);
            assert_eq!(p.headline.as_deref(), Some(headline));
            assert_eq!(names(&p), [name]);
            assert_eq!(p.helpers[0].said[0], said, "{how}");
            assert_eq!(p.helpers[0].said[1], "≈$0.18");
            assert!(p.helpers[0].has_line);
            assert_eq!(p.list.unwrap()[0], "1 helper");
        }
    }

    /// A session that was resumed: what ran under the process before it does
    /// not run any more, unless it has written a line since.
    #[test]
    fn a_helper_of_an_earlier_process_does_not_run() {
        let mut s = one("running");
        s.session.started_at_ms = parse_ts_ms(&at(4, 0));
        assert_eq!(head(&s), "One helper never finished");
        s.session.started_at_ms = parse_ts_ms(&at(3, 0));
        assert_eq!(head(&s), "One helper is still working");
    }

    /// Claude waited for a helper whose call ended with an error in turn 2,
    /// `then` beside the result; ten turns follow.
    fn ended_call(extra: &str, then: Option<&str>, is_told: bool) -> State {
        let mut s = session(12, |s, t| {
            if t != 2 {
                return;
            }
            helper(s, 0, "Review the diff", "running", 80, 0.20);
            let a = s.agents.values_mut().next().unwrap();
            a.tool_use_id = Some("call".into());
            // From turn 2's 10th second on.
            let line = |sec, text: &str| {
                Line::parse(&format!(
                    r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{text}]}}}}"#,
                    at(2, sec)
                ))
                .unwrap()
            };
            let mut mine = Agent::new(&a.id, Default::default());
            mine.description = a.description.clone();
            mine.tool_use_id = a.tool_use_id.clone();
            mine.push(&line(10, r#"{"type":"text","text":"go"}"#));
            mine.push(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"x","model":"claude-opus-5-5","content":[{{"type":"tool_use","id":"t","name":"Bash","input":{{}}}}],"stop_reason":"tool_use","usage":{{"output_tokens":10000}}}}}}"#, at(2, 50))).unwrap());
            if is_told {
                mine.push(&line(
                    61,
                    r#"{"type":"tool_result","tool_use_id":"t","content":"x","is_error":true}"#,
                ));
            }
            *a = mine;
            s.apply(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"c","model":"claude-opus-5","content":[{{"type":"tool_use","id":"call","name":"Agent","input":{{"description":"d","prompt":"p"}}}}],"usage":{{"output_tokens":10}}}}}}"#, at(2, 10))).unwrap());
            s.apply(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"call","content":"x","is_error":true}}]}}{extra}}}"#, at(2, 61))).unwrap());
            if let Some(text) = then {
                s.apply(&line(61, &format!(r#"{{"type":"text","text":"{text}"}}"#)));
            }
        });
        s.session.started_at_ms = parse_ts_ms(&at(0, 0));
        s
    }

    /// Esc while Claude waits for a helper: it does not run on, whatever its
    /// own transcript ends with, and it did not fail.
    #[test]
    fn a_helper_you_interrupt_was_stopped() {
        let esc = "[Request interrupted by user for tool use]";
        for is_told in [false, true] {
            for (extra, then) in [
                ("", Some(esc)),
                (r#","toolDenialKind":"user-rejected""#, None),
            ] {
                let mut s = ended_call(extra, then, is_told);
                let p = page(&s);
                assert_eq!(names(&p), ["Review the diff stopped"], "{extra} {is_told}");
                assert_eq!(
                    p.headline.as_deref(),
                    Some("One helper of turn 2 was stopped")
                );
                assert_eq!(p.helpers[0].said[0], "51s, ≈$0.20");
                let row = &agent_ledger::rows(&s, Sort::Started, false)[0];
                assert_eq!(row.state, AgentState::Failed);
                assert_eq!(row.waste.unwrap().reason, agent_ledger::WasteReason::Killed);
                let running = agent_ledger::count_in(&s, AgentState::Running);
                assert_eq!(running, 0);
                s.now_ms += 600_000;
                assert_eq!(page(&s).helpers, p.helpers);
            }
        }
    }

    /// Claude can write to a helper that has finished: it works again, and its
    /// transcript says so before the next notification does.
    #[test]
    fn a_resumed_helper_works_again() {
        for how in ["completed", "failed", "killed"] {
            let mut s = one("done");
            let id = s.agents.keys().next().unwrap().clone();
            let told = |s: &mut State, turn, sec, how: &str, result: &str| {
                let text = format!("<task-notification><task-id>{id}</task-id><status>{how}</status><summary>Agent x</summary><result>{result}</result></task-notification>");
                let text = serde_json::to_string(&text).unwrap();
                let ts = at(turn, sec);
                s.apply(&Line::parse(&format!(r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"{ts}","content":{text}}}"#)).unwrap());
            };
            told(&mut s, 13, 200, how, "one");
            let before = page(&s).helpers[0].state;
            assert_ne!(before, Work::Running, "{how}");
            let a = s.agents.get_mut(&id).unwrap();
            // An interrupt is nothing to do, whichever file is written first.
            let ts = at(13, 201);
            a.push(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{ts}","message":{{"role":"user","content":[{{"type":"text","text":"[Request interrupted by user]"}}]}}}}"#)).unwrap());
            assert_eq!(page(&s).helpers[0].state, before, "{how}");
            let a = s.agents.get_mut(&id).unwrap();
            // Soon after, and nothing since.
            let ts = at(13, 220);
            a.push(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{ts}","message":{{"role":"user","content":"zebra"}}}}"#)).unwrap());
            // It works before it has said anything, and only this round counts.
            s.now_ms = parse_ts_ms(&at(14, 40)).unwrap();
            let p = page(&s);
            assert_eq!(p.helpers[0].state, Work::Running, "{how}");
            assert!(
                p.helpers[0].said[0].starts_with("2m 00s"),
                "{:?}",
                p.helpers
            );
            let a = s.agents.get_mut(&id).unwrap();
            a.push(&Line::parse(&format!(r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"again","model":"claude-opus-5-5","content":[{{"type":"tool_use","id":"t9","name":"Bash","input":{{}}}}],"stop_reason":"tool_use","usage":{{"output_tokens":5}}}}}}"#)).unwrap());
            // The same word delivered a second time is not a new one.
            told(&mut s, 14, 90, how, "one");
            let p = page(&s);
            assert_eq!(p.helpers[0].state, Work::Running, "{how}");
            assert_eq!(head(&s), "One helper is still working");
            told(&mut s, 14, 100, "completed", "three");
            assert_eq!(page(&s).helpers[0].state, Work::Done, "{how}");
        }
    }

    /// The call ended with an error and nobody stopped it.
    #[test]
    fn a_helper_whose_call_failed_does_not_run() {
        let s = ended_call("", None, false);
        assert_eq!(names(&page(&s)), ["Review the diff failed"]);
        assert_eq!(head(&s), "One helper failed in turn 2");
        // One that has written on since then runs.
        let mut s = ended_call("", None, false);
        let a = s.agents.values_mut().next().unwrap();
        a.last_line_at = parse_ts_ms(&at(4, 0));
        assert_eq!(head(&s), "One helper is still working");
    }

    /// The time of one that is over does not move with the clock.
    #[test]
    fn a_failed_helper_keeps_its_time() {
        let mut s = one("failed");
        let a = s.agents.values_mut().next().unwrap();
        a.notified = None;
        a.push(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t","content":"x","is_error":true}}]}}}}"#, at(3, 85))).unwrap());
        let first = page(&s);
        assert_eq!(first.helpers[0].state, Work::Failed);
        assert_eq!(first.helpers[0].said[0], "1m 15s, ≈$0.18");
        s.now_ms += 600_000;
        assert_eq!(page(&s).helpers, first.helpers);
    }

    /// At a blank, with `…`; a word that is no name's end stays whole.
    #[test]
    fn a_name_too_long_for_anyone_ends_with_a_word() {
        let p = page(&super::tests_support::names());
        let failed = &p.helpers[0].names[1];
        assert_eq!(
            failed,
            "Look through all the places that mention the settings and list each one that…"
        );
        assert_eq!(named(&"a".repeat(90)).cells(), NAME);
        let exact = format!("{} b", "a".repeat(NAME - 2));
        assert_eq!(named(&exact), exact);
        assert_eq!(
            named(&format!("{exact}c")),
            format!("{}…", "a".repeat(NAME - 2))
        );
    }

    #[test]
    fn twenty_helpers() {
        let p = page(&twenty());
        assert_eq!(
            names(&p),
            [
                "Run suite 8 failed",
                "Run suite 4 failed",
                "Review the diff, still running"
            ]
        );
        assert!(p.helpers.iter().all(|h| h.has_line));
        assert_eq!(p.more.as_deref(), Some("and 17 more finished, ≈$0.85"));
        assert_eq!(
            p.headline.as_deref(),
            Some("2 helpers failed, the last in turn 8")
        );
        assert_eq!(p.list.unwrap()[0], "All 20 helpers");
        let p = page(&failed());
        assert_eq!((p.helpers.len(), p.more), (9, None));
    }

    #[test]
    fn failed_and_running_helpers_are_never_counted_away() {
        for mix in 0..256usize {
            let n = [mix % 4, mix / 4 % 4, mix / 16 % 4, mix / 64].map(|n| [0, 1, 3, 7][n]);
            let s = session(3, |s, t| {
                if t == 2 {
                    for (how, n) in ["failed", "stopped", "running", "done"].iter().zip(n) {
                        for i in 0..n {
                            helper(s, t, &format!("{how} {i} it"), how, 40 + i, 0.001);
                        }
                    }
                }
            });
            let p = page(&s);
            for (how, n) in ["failed", "stopped", "running"].iter().zip(n) {
                for i in 0..n {
                    let name = format!("{how} {i} it");
                    assert!(
                        p.helpers.iter().any(|h| h.names[0].starts_with(&name)),
                        "{n:?}"
                    );
                }
            }
            assert_eq!(
                p.helpers.iter().filter(|h| h.has_line).count(),
                n.iter().sum::<usize>().min(3)
            );
            let counted: usize = p
                .more
                .map_or(0, |m| m.split(' ').nth(1).unwrap().parse().unwrap());
            assert_eq!(p.helpers.len() + counted, n.iter().sum::<usize>(), "{n:?}");
            assert!(counted <= n[3]);
        }
    }

    #[test]
    fn a_helper_without_a_turn_is_listed() {
        let p = page(&fixture("a"));
        assert_eq!(p.helpers.len(), 1);
        assert_eq!((p.helpers[0].turn, p.helpers[0].has_line), (None, false));
        assert_eq!(
            p.helpers[0].names[0],
            "Check whether a setup step needs the user personally"
        );
        assert_eq!(p.none, None);
        let s = session(3, |s, t| {
            if t == 2 {
                helper(s, 0, "Look deeper", "running", 40, 0.2);
            }
        });
        let p = page(&s);
        assert_eq!(names(&p), ["Look deeper, still running"]);
        assert!(!p.helpers[0].has_line && p.caption.unwrap().keys.is_empty());
    }

    #[test]
    fn a_team_of_eight() {
        let s = team();
        let p = page(&s);
        let t = p.team.unwrap();
        let shown: Vec<&str> = t.rows.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            shown,
            ["member-1", "member-2", "member-3", "member-4", "member-5"]
        );
        assert_eq!(t.words, "8 teammates, 3 working");
        let words: Vec<&str> = t.rows.iter().map(|m| m.word.as_str()).collect();
        assert_eq!(
            words,
            ["working", "working", "idle 12m", "failed", "finished"]
        );
        // 0.60 + 0.40, and one whose transcript is missing.
        let more = t.more.unwrap();
        assert_eq!(more.words, "and 3 more, 1 working");
        assert_eq!(more.cost.as_deref(), Some("≈$1.00"));
        let sum = s.team_cost().unwrap();
        assert_eq!(t.cost, money(sum));
        let mut missing = none();
        mate(&mut missing, "ghost", "haiku", 0, 0.0, "missing");
        let t = page(&missing).team.unwrap();
        assert_eq!((t.cost.as_ref(), t.total), (None, None));
        let m = &t.rows[0];
        assert_eq!(
            (m.word.as_str(), m.model.as_str()),
            ("no transcript", "Haiku")
        );
        assert_eq!((m.context.as_ref(), m.cost.as_ref()), (None, None));
    }

    /// One of them failed: it is not lost in the count of a large team.
    #[test]
    fn a_counted_teammate_that_failed_is_said() {
        let mut s = team();
        mate(&mut s, "last", "claude-sonnet-5-5", 50_000, 0.03, "failed");
        let more = page(&s).team.unwrap().more.unwrap();
        assert_eq!(more.words, "and 4 more, 1 working, 1 failed");
    }

    /// Silence is no end: the list and `query agents` call it gone.
    #[test]
    fn a_teammate_that_went_silent_has_not_finished() {
        let mut s = none();
        mate(&mut s, "a", "claude-sonnet-5-5", 50_000, 0.3, "silent");
        let m = &page(&s).team.unwrap().rows[0];
        assert_eq!((m.word.as_str(), m.state), ("gone", MateState::Idle));
    }

    /// Its clock stands at the last line: nobody works there any more.
    #[test]
    fn nobody_works_in_an_ended_session() {
        let mut s = crowd();
        workflow(&mut s, 1.2);
        s.session.alive = false;
        let p = page(&s);
        let t = p.team.unwrap();
        assert_eq!(t.words, "8 teammates");
        assert_eq!(
            (t.rows[0].word.as_str(), t.rows[0].state),
            ("gone", MateState::Idle)
        );
        assert_eq!(t.more.unwrap().words, "and 3 more, 1 failed");
        assert_eq!(p.runs[0].words, "build ticket, never finished");
        // Nor in a run of an earlier process.
        s.session.alive = true;
        assert_eq!(page(&s).runs[0].words, "build ticket, step 2: Verify");
        s.session.started_at_ms = Some(s.now_ms);
        assert_eq!(page(&s).runs[0].words, "build ticket, never finished");
    }

    /// The Overview's figure always counts the team; what the Tokens panel
    /// shows with `a` changes neither it nor the sentence.
    #[test]
    fn the_team_says_whether_it_is_in_the_total() {
        let mut s = drawing();
        let of = |s: &State| page(s).team.unwrap().total.unwrap()[0];
        let team = s.team_cost().unwrap().usd;
        for include in [true, false] {
            s.tokens_include_agents = include;
            assert_eq!(of(&s), "in the session total");
            let with = s.cost_combined().unwrap().usd;
            let mut without = s.clone();
            without.team = None;
            let without = without.cost_combined().unwrap().usd;
            assert!((with - without - team).abs() < 1e-9);
            let overview = crate::overview_page::page(&s, 14);
            let figure = &overview
                .charts
                .iter()
                .find(|c| c.id == "cost")
                .unwrap()
                .figure;
            assert!(figure.contains(&format!("{with:.2}")), "{figure}");
        }
    }

    #[test]
    fn a_live_workflow() {
        let p = page(&live_run());
        assert_eq!(p.runs.len(), 1);
        assert_eq!(p.runs[0].words, "sweep-2, step 4: Verify, 56 failed");
        assert_eq!(p.runs[0].failed.as_deref(), Some("56 failed"));
        assert_eq!(p.runs[0].cost.as_deref(), Some("≈$24.89"));
        assert!(p.helpers.is_empty() && p.more.is_none());
        assert_eq!(p.none, Some("no helpers in these turns"));
        assert_eq!(p.list.unwrap()[0], "1 workflow run");
        assert_eq!(
            page(&fixture("w")).runs[0].words,
            "sweep-4, finished, 206 failed"
        );
        // Silent for a while, then for long.
        let mut s = live_run();
        s.workflow_journals[0].mtime_ms = None;
        s.now_ms += 12 * 60_000;
        let quiet = &page(&s).runs[0].words;
        assert!(
            quiet.starts_with("sweep-2, step 4: Verify, 56 failed, no news for 1"),
            "{quiet}"
        );
        // One that ended well has no line, but the list counts it.
        let mut s = drawing();
        s.workflow_records = vec![crate::workflow_runs::test_support::record(
            "wf_build",
            "completed",
        )];
        s.workflow_records[0].start_ms = Some(s.now_ms - 100_000);
        s.workflow_records[0].duration_ms = Some(99_000);
        let p = page(&s);
        assert!(p.runs.is_empty());
        assert!(p.list.unwrap()[0].contains("1 workflow run"));
    }

    /// Its notification does not say how many agents it had.
    #[test]
    fn a_stopped_run_does_not_go_on() {
        let mut s = drawing();
        assert_eq!(page(&s).runs.len(), 1);
        let text = "<task-notification><task-id>t1</task-id><tool-use-id>wf</tool-use-id><status>killed</status><summary>s</summary></task-notification>";
        let ts = at(14, 130);
        s.apply(&Line::parse(&format!(r#"{{"type":"queue-operation","operation":"enqueue","timestamp":"{ts}","content":"{text}"}}"#)).unwrap());
        assert!(page(&s).runs.is_empty(), "{:?}", page(&s).runs);
        assert_eq!(page(&s).helpers, page(&drawing()).helpers);
    }

    /// Those that still run come first, and the rest is counted.
    #[test]
    fn no_run_is_dropped_in_silence() {
        use crate::workflow_runs::test_support::journal;
        let state = |live: &[usize]| {
            let mut s = session(9, |_, _| {});
            for i in 0..5 {
                let run = format!("wf_{i}");
                let id = format!("a{i}");
                let how = if live.contains(&i) { "open" } else { "failed" };
                // The later its number, the longer it is quiet.
                let ts = at(9, 120 - 5 * i);
                s.workflow_journals
                    .push(journal(&run, &[("Build", &[(&id, how)])], &ts));
                if !live.contains(&i) {
                    let mut r = crate::workflow_runs::test_support::record(&run, "failed");
                    r.start_ms = parse_ts_ms(&at(9, 0));
                    r.duration_ms = Some(120_000 - 5_000 * i as u64);
                    s.workflow_records.push(r);
                }
            }
            s
        };
        let of = |live: &[usize]| page(&state(live));
        let p = of(&[4]);
        let runs: Vec<&str> = p.runs.iter().map(|r| r.run.as_str()).collect();
        assert_eq!(runs, ["wf_4", "wf_0", "wf_1"]);
        assert_eq!(p.runs_more.as_deref(), Some("and 2 more, 2 failed"));
        let p = of(&[0, 1, 2, 3, 4]);
        assert_eq!(p.runs_more.as_deref(), Some("and 2 more, 2 running"));
        // Quiet ones do not run, and never leave the page.
        for (minutes, words) in [(12, "2 quiet"), (45, "2 quiet")] {
            let mut s = state(&[0, 1, 2, 3, 4]);
            s.now_ms += minutes * 60_000;
            let p = page(&s);
            assert!(p.runs[0].words.contains(", no news for "), "{:?}", p.runs);
            let more = format!("and 2 more, {words}");
            assert_eq!(p.runs_more.as_deref(), Some(more.as_str()));
        }
        assert!(!json(&page(&live_run())).contains("runs_more"));
    }

    #[test]
    fn a_background_task() {
        let p = page(&in_background());
        let shown: Vec<_> = p
            .background
            .iter()
            .map(|t| (t.name.as_str(), t.time.as_ref().map(|t| t[0].as_str())))
            .collect();
        assert_eq!(
            shown,
            [
                ("npm run dev", Some("42 minutes")),
                ("cargo watch", Some("37 minutes")),
                ("make serve", Some("32 minutes")),
            ]
        );
        assert_eq!(p.background_more.as_deref(), Some("and 2 more"));
        let mut s = in_background();
        s.now_ms += 3_600_000;
        assert_eq!(
            page(&s).background[0].time.as_ref().unwrap(),
            &["1 hour 42 minutes", "1h 42m"]
        );
    }

    #[test]
    fn servers_that_need_you() {
        let p = page(&servers());
        let s = p.servers.unwrap();
        let lines: Vec<_> = s.lines.iter().map(|l| (l.state, l.text.as_str())).collect();
        assert_eq!(
            lines,
            [
                ("login", "github, gitlab, jira and confluence need a login"),
                ("failed", "linear and figma failed to start"),
                ("stopped", "playwright stopped"),
            ]
        );
        assert_eq!((s.button.text.as_str(), s.button.short), ("/mcp", "/mcp"));
        assert_eq!(p.list.unwrap()[0], "All 8 servers");
        // The list behind it is drawn from the answer: it names them too.
        let all = crate::query::agents(&servers());
        assert_eq!(all["mcp_stopped"], serde_json::json!(["playwright"]));
        assert!(crate::query::agents(&none()).get("mcp_stopped").is_none());
        let mut healthy = none();
        healthy.procs.mcp = vec![server("github"), server("linear")];
        let p = page(&healthy);
        assert_eq!(p.servers, None);
        assert_eq!(p.list.unwrap()[0], "Both servers");
    }

    #[test]
    fn the_turns_are_the_overviews() {
        let fixtures = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"];
        let all = fixtures.iter().map(|n| (n.to_string(), fixture(n)));
        let all = all.chain(witness::all().into_iter().map(|(n, s)| (n.to_string(), s)));
        let mine = [
            ("drawing", drawing()),
            ("twenty", twenty()),
            ("long", long()),
        ];
        for (name, s) in all.chain(mine.map(|(n, s)| (n.to_string(), s))) {
            let p = page(&s);
            let mut want = vec![0.0; p.turns.len()];
            for (turn, usd) in crate::verdict::turn_costs(&s) {
                if let Some(t) = want.get_mut(turn - 1) {
                    *t = usd;
                }
            }
            for (i, t) in p.turns.iter().enumerate() {
                assert!((t.usd - want[i]).abs() < 1e-6, "{name}, turn {}", i + 1);
                assert!(
                    t.helpers + t.failed <= t.usd + 1e-5,
                    "{name}, turn {}",
                    i + 1
                );
            }
        }
    }

    #[test]
    fn a_headline_names_tests_only_after_the_failure() {
        let with = |turn: usize, out: &str| {
            session(6, |s, t| {
                if t == 3 {
                    helper(s, t, "Run the test suite", "failed", 60, 0.2);
                }
                if t == turn {
                    tests_ran(s, t, out, "");
                }
            })
        };
        assert_eq!(
            head(&with(5, PASSED)),
            "One helper failed in turn 3; the tests passed in turn 5"
        );
        for (turn, out) in [(2, PASSED), (5, FAILED), (5, "done")] {
            assert_eq!(
                head(&with(turn, out)),
                "One helper failed in turn 3",
                "{turn} {out}"
            );
        }
        // A run that began before the failure says nothing about it.
        assert_eq!(head(&with(3, PASSED)), "One helper failed in turn 3");
        // Passed once, then failed.
        let mut s = with(4, PASSED);
        tests_ran(&mut s, 6, FAILED, "");
        assert_eq!(head(&s), "One helper failed in turn 3");
    }

    /// The turn is the one that started it, not the one it failed in.
    #[test]
    fn a_helper_that_failed_later_is_of_its_turn() {
        let later = |n: usize| {
            session(6, |s, t| {
                if t <= n {
                    helper(s, t, "Run the test suite", "failed", 400, 0.2);
                }
                if t == 6 {
                    tests_ran(s, t, PASSED, "");
                }
            })
        };
        assert_eq!(
            head(&later(1)),
            "One helper of turn 1 failed; the tests passed in turn 6"
        );
        assert_eq!(
            head(&later(2)),
            "2 helpers failed, last from turn 2; tests passed in turn 6"
        );
    }

    #[test]
    fn no_prompt_no_result_no_argument() {
        const SECRET: &str = "zebra";
        let mut s = drawing();
        let call = |s: &mut State, tool: &str, input: &str| {
            let id = format!("z{}", s.tools.calls.len());
            witness::call(s, &id, &at(14, 100), tool, input, SECRET, "");
        };
        call(
            &mut s,
            "Agent",
            r#"{"prompt":"zebra","description":"zebra"}"#,
        );
        call(
            &mut s,
            "Bash",
            r#"{"command":"KEY=zebra python3 -c 'zebra' --zebra"}"#,
        );
        crate::background::tests_support::starts(
            &mut s,
            "bz",
            &at(14, 101),
            "KEY=zebra npm run dev -- zebra",
        );
        let id = s.agents.keys().next().unwrap().clone();
        witness::notify(&mut s, &id, "completed", SECRET);
        s.session.background_tasks = vec![crate::ui::state::BackgroundTask {
            id: "zebra".into(),
            kind: "monitor".into(),
            status: "running".into(),
            description: SECRET.into(),
            since_ms: 0,
        }];
        let all = json(&page(&s));
        assert!(!all.contains(SECRET), "{all}");
        assert!(all.contains("a monitor"), "{all}");
    }

    #[test]
    fn an_unpriced_model() {
        let mut s = one("failed");
        for a in s.agents.values_mut() {
            a.model = "mystery".into();
        }
        let p = page(&s);
        assert_eq!(p.helpers[0].said, ["1m 10s", "1m 10s"]);
        for t in &mut s.agg.turns {
            t.models = vec!["mystery".into()];
        }
        let p = page(&s);
        assert_eq!(
            p.caption.as_ref().unwrap().all[0],
            "No turn has a price yet."
        );
        assert!(p.turns.is_empty() && !p.helpers[0].has_line);
        let all = json(&p);
        assert!(!all.contains('$') && !all.contains('—'), "{all}");
        assert_eq!(money(Cost::priced(0.004)).as_deref(), Some("<$0.01"));
        assert_eq!(money(Cost::priced(0.0)), None);
    }
}
