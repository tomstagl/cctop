//! The Overview page (#79): context, cost, cache and tools over one row of
//! turns. Every chart has the same slots, the newest turns that fit and, in a
//! longer session, one in front of them for the average of all older turns.
//! Words are finished here, geometry is the surfaces'
//! (`src/ui/overview_view.rs`, `plugin/hooks/views/overview-page.tsx`).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::metrics::Turn;
use crate::overview::{
    axis, nice_ceil, point, ChartSpec, Kind, Marker, PerTurn, Point, Role, Series, Threshold,
};
use crate::tools::Call;
use crate::ui::fmt;
use crate::ui::overview_view::axis_label;
use crate::ui::State;
use crate::verdict::{self, money, Brief, Level};

/// Tools shown by name; a fifth and all after it share `Other`.
const NAMED_TOOLS: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    /// Left to right, the same for every chart.
    pub slots: Vec<Slot>,
    /// `context`, `cost`, `cache`, `tools`.
    pub charts: Vec<PageChart>,
    /// The marks these charts draw, where they draw them.
    pub key: Vec<PageKey>,
    /// `41% of 5 hours, 28% of the week`.
    pub limits: String,
    /// `41% of 5h, 28% of week`.
    pub limits_short: String,
    /// How the limits line is drawn: quiet at Good, else in the level's colour.
    pub limits_level: Level,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    pub x: f64,
    /// The turn's number, `‹47` for the 47 turns before the first shown.
    pub label: String,
    /// How many turns it stands for when it is the average, else 0.
    pub fold: usize,
    /// What the slot says in words: a head up to and with its `:`, then the
    /// figures.
    pub readout: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageKey {
    pub role: Role,
    pub glyph: char,
    pub text: &'static str,
    /// Beside the charts.
    pub short: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageChart {
    pub id: &'static str,
    /// The key of the view behind it.
    pub key: char,
    pub title: &'static str,
    /// `412k of 1M`, `$14.82 so far, at API prices`, `97%`, `128 calls`.
    pub figure: String,
    /// The same beside the chart.
    pub figure_side: String,
    /// `about 12 turns left`, `last turn $2.33`; may be empty.
    pub aside: String,
    /// `About 12 turns until Claude shortens the chat`; may be empty.
    pub aside_side: String,
    pub brief: Brief,
    pub spec: ChartSpec,
    /// The y axis' ends (`500k` and `0`); empty where there is no axis.
    pub top: String,
    pub bottom: String,
    /// The Watch line inside the axis, and its label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
    /// The tools' rows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ToolRow>,
    /// `spec` at the box the pane draws it in ([`crate::pane_draw`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawn: Option<crate::pane_draw::Drawn>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Limit {
    pub y: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolRow {
    pub name: String,
    /// The calls of the whole session.
    pub total: usize,
}

/// Where `n` turns are cut for `max` slots: how many of the oldest share the
/// first slot, or, with room for one slot only, are left out.
fn older(n: usize, max: usize) -> usize {
    match max {
        _ if n <= max => 0,
        0 | 1 => n - 1,
        max => n - (max - 1),
    }
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = values.fold((0usize, 0.0), |(n, s), v| (n + 1, s + v));
    (n > 0).then_some(sum / n as f64)
}

/// What the four charts read, and the Coach page's one.
pub(crate) struct Turns<'a> {
    state: &'a State,
    pt: PerTurn<'a>,
    /// The turns the first slot averages, and the ones with a slot each.
    pub(crate) old: &'a [&'a Turn],
    pub(crate) shown: &'a [&'a Turn],
    /// The averaged slot's `x`.
    pub(crate) fold: Option<f64>,
    x: cctop_charts::Axis,
}

impl<'a> Turns<'a> {
    /// The newest of `all` that fit `max_slots`, and the older ones.
    pub(crate) fn of(state: &'a State, all: &'a [&'a Turn], max_slots: usize) -> Turns<'a> {
        let cut = older(all.len(), max_slots.max(1));
        let (old, shown) = all.split_at(cut);
        let first = shown.first().map_or(1.0, |t| t.number as f64);
        let last = shown.last().map_or(first, |t| t.number as f64);
        let fold = (cut > 0 && max_slots > 1).then_some(first - 1.0);
        Turns {
            state,
            pt: PerTurn::of(state, shown),
            old: if fold.is_some() { old } else { &[] },
            shown,
            fold,
            x: axis(fold.unwrap_or(first), last, "turn"),
        }
    }

    pub(crate) fn spec(&self, kind: Kind, top: f64, unit: &str) -> ChartSpec {
        let mut s = ChartSpec::new(kind, self.x.clone(), axis(0.0, top, unit));
        s.fold = self.fold;
        s
    }

    pub(crate) fn rebuilt(&self, turn: usize) -> bool {
        self.pt.rebuilt(turn)
    }

    /// The agents started in `turn`.
    fn helpers(&self, turn: usize) -> usize {
        self.state
            .agents
            .values()
            .filter(|a| self.state.turn_of_agent(a) == Some(turn))
            .count()
    }

    fn cost(&self, t: &Turn) -> Option<f64> {
        match self.pt.costs.get(&t.number) {
            Some(usd) => Some(*usd),
            None => (t.api_calls == 0).then_some(0.0),
        }
    }

    /// What each slot's turn cost, the older ones' average first. A turn
    /// without a price has no point: a $0 bar would be a claim.
    pub(crate) fn cost_points(&self) -> Vec<Point> {
        let old = self
            .fold
            .and_then(|x| Some((x, mean(self.old.iter().filter_map(|o| self.cost(o)))?)));
        let shown = self
            .shown
            .iter()
            .filter_map(|t| Some((t.number as f64, self.cost(t)?)));
        old.into_iter()
            .chain(shown)
            .map(|(x, y)| point(x, y))
            .collect()
    }
}

pub(crate) fn page(state: &State, max_slots: usize) -> Page {
    let all: Vec<&Turn> = state.agg.turns.iter().collect();
    let t = Turns::of(state, &all, max_slots);
    let calls = state.tools.calls.iter().collect::<Vec<_>>();
    let mut charts = vec![context(&t), cost(&t), cache(&t), tools(&t, &calls)];
    one_when(&mut charts);
    for c in &mut charts {
        c.spec.calm = c.brief.level == Level::Good;
    }
    let limits_level = limits_level(state);
    let (limits, limits_short) = limits(state, limits_level);
    Page {
        slots: slots(&t, &calls),
        key: key(&charts),
        charts,
        limits,
        limits_short,
        limits_level,
    }
}

/// One chart's "/compact now" makes another's "/compact soon" a "now": the
/// page asks for one thing at one time.
fn one_when(charts: &mut [PageChart]) {
    const NOW: &str = "Do: /compact now.";
    if charts.iter().any(|c| c.brief.todo.as_deref() == Some(NOW)) {
        for c in charts {
            if c.brief.todo.as_deref() == Some("Do: /compact soon.") {
                c.brief.todo = Some(NOW.into());
            }
        }
    }
}

/// The level of the coach's limits light, and Watch from where the bar of the
/// week turns behind `2: Limits`. Unknown limits are no warning; a limit that
/// was reached is one also without a status line's figures.
fn limits_level(state: &State) -> Level {
    match crate::coach::limits_light(state).level {
        crate::coach::Level::Act => Level::Act,
        crate::coach::Level::Watch => Level::Watch,
        crate::coach::Level::Quiet => match &state.limits {
            Some(l) if l.seven_day_pct >= 80.0 => Level::Watch,
            _ => Level::Good,
        },
    }
}

/// What the level is about, where the two figures do not show it.
fn limits_cause(state: &State, level: Level) -> Option<&'static str> {
    match level {
        Level::Good => None,
        Level::Act => Some(match state.rate_limit_hit() {
            Some((kind, _, _)) if kind.starts_with("five_hour") => "5-hour limit reached",
            Some((kind, _, _)) if kind.starts_with("seven_day") => "week limit reached",
            Some(_) => "rate limit reached",
            None => "spend limit reached",
        }),
        Level::Watch => state
            .limits
            .as_ref()
            .is_some_and(|l| l.five_hour_pct < 80.0 && l.seven_day_pct < 80.0)
            .then_some("5 hours run out early"),
    }
}

/// `41% of 5 hours, 28% of the week`, long and short; what a warning is
/// about goes first, and stands alone in the short form.
fn limits(state: &State, level: Level) -> (String, String) {
    let cause = limits_cause(state, level);
    let figures = state.limits.as_ref().map(|l| {
        let (a, b) = (l.five_hour_pct, l.seven_day_pct);
        (
            format!("{a:.0}% of 5 hours, {b:.0}% of the week"),
            format!("{a:.0}% of 5h, {b:.0}% of week"),
        )
    });
    match (cause, figures) {
        (Some(c), Some((long, _))) => (format!("{c}, {long}"), c.to_string()),
        (Some(c), None) => (c.to_string(), c.to_string()),
        (None, Some(f)) => f,
        (None, None) => {
            let unknown = "unknown, run cctop install".to_string();
            (unknown.clone(), unknown)
        }
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn slots(t: &Turns, calls: &[&Call]) -> Vec<Slot> {
    let mut by_turn: BTreeMap<usize, usize> = BTreeMap::new();
    for c in calls {
        *by_turn.entry(c.turn).or_default() += 1;
    }
    let calls_in = |n: usize| by_turn.get(&n).copied().unwrap_or(0);
    let mut out = Vec::new();
    if let (Some(x), Some(last)) = (t.fold, t.old.last()) {
        let n = t.old.len();
        let usd = mean(t.old.iter().filter_map(|t2| t.cost(t2)));
        let ctx = mean(contexts(t.old));
        let per = mean(t.old.iter().map(|t| calls_in(t.number) as f64)).unwrap_or(0.0);
        let first = t.old.first().map_or(1, |t| t.number);
        let which = match n {
            1 => format!("Turn {first}"),
            _ => format!("Turns {first} to {}, on average", last.number),
        };
        out.push(Slot {
            x,
            label: format!("‹{n}"),
            fold: n,
            readout: format!(
                "{which}: {}, {}, {} context",
                usd.map_or("no price".into(), money),
                plural(per.round() as usize, "call"),
                fmt::tokens(ctx.unwrap_or(0.0) as u64),
            ),
        });
    }
    let live = t.state.agg.current_turn().map(|t| t.number);
    for turn in t.shown {
        let n = turn.number;
        let now = if live == Some(n) && t.state.session.alive {
            " (now)"
        } else {
            ""
        };
        let mut readout = format!("Turn {n}{now}: ");
        if turn.api_calls == 0 {
            readout.push_str("no API call");
        } else {
            readout.push_str(&format!(
                "{}, {}, {} context",
                t.cost(turn).map_or("no price".into(), money),
                plural(calls_in(n), "call"),
                fmt::tokens(turn.context_size),
            ));
        }
        match t.helpers(n) {
            0 => {}
            h => readout.push_str(&format!(", {}", plural(h, "helper"))),
        }
        out.push(Slot {
            x: n as f64,
            label: n.to_string(),
            fold: 0,
            readout,
        });
    }
    out
}

fn contexts<'a>(turns: &'a [&Turn]) -> impl Iterator<Item = f64> + 'a {
    turns
        .iter()
        .filter(|t| t.api_calls > 0)
        .map(|t| t.context_size as f64)
}

/// The key of the marks in `charts`, each once.
fn key(charts: &[PageChart]) -> Vec<PageKey> {
    let role = |id: &str, r: Role| {
        charts.iter().filter(|c| c.id == id).any(|c| {
            c.spec
                .series
                .iter()
                .flat_map(|s| &s.points)
                .any(|p| p.role == Some(r))
        })
    };
    let marker = |kind: &str| {
        charts
            .iter()
            .any(|c| c.spec.markers.iter().any(|m| m.kind == kind))
    };
    let entry = |role, glyph, text, short| PageKey {
        role,
        glyph,
        text,
        short,
    };
    let mut out = Vec::new();
    if role("cost", Role::S1) {
        out.push(entry(Role::S1, '▐', "with a helper", "helper"));
    }
    let broken = role("cache", Role::Crit) || role("cost", Role::Crit) || marker("failed");
    // A turn inside the last 20k before auto-compact.
    let full = role("context", Role::Crit);
    let checker = match (broken, full) {
        (true, false) => Some(("rebuilt or failed", "rebuilt, failed")),
        (false, true) => Some(("almost full", "almost full")),
        (true, true) => Some(("rebuilt, failed, almost full", "rebuilt, failed, full")),
        (false, false) => None,
    };
    if let Some((text, short)) = checker {
        out.push(entry(Role::Crit, '▚', text, short));
    }
    if marker("past_watch") {
        // One row holds every mark at 62 columns.
        let text = if broken && full {
            "past 300k"
        } else {
            "context past 300k"
        };
        out.push(entry(Role::Warn, '•', text, "past 300k"));
    }
    out
}

fn context(t: &Turns) -> PageChart {
    let v = t.state.context();
    let facts = verdict::ContextFacts::of(t.state);
    let watch = verdict::gate(&verdict::CTX_SIZE);
    let compacts = !t.state.bands().disabled;
    // The threshold is the current model's: a turn of a model with another
    // window was as full as that one's.
    let window_of = |m: Option<&str>| {
        let own = crate::metrics::context::default_window(m);
        let version = t.state.claude_version();
        t.state.autocompact.window_for(m, own, version).window
    };
    let window = window_of(t.state.model());
    let old = t.fold.and_then(|x| Some((x, mean(contexts(t.old))?)));
    let turns: Vec<(f64, f64, bool)> = t
        .shown
        .iter()
        .filter(|t| t.api_calls > 0)
        .map(|t| {
            let model = t.models.last().map(String::as_str);
            let same = model.is_none() || window_of(model) == window;
            (t.number as f64, t.context_size as f64, same)
        })
        .collect();
    let sizes = turns.iter().map(|p| p.1).chain(old.map(|o| o.1));
    let highest = sizes.fold(0.0, f64::max);
    let mut top = nice_ceil(highest);
    if v.window > 0 {
        top = top.min(v.window as f64).max(highest);
    }
    let mut spec = t.spec(Kind::TurnArea, top, "tokens");
    let mut points: Vec<Point> = old.iter().map(|(x, y)| point(*x, *y)).collect();
    for (x, y, same) in &turns {
        let near = verdict::CTX_HEADROOM.level((v.threshold as f64 - y).max(0.0));
        let role = if *same && v.threshold > 0 && near == verdict::Level::Act {
            Some(Role::Crit)
        } else {
            (*y >= watch).then_some(Role::Warn)
        };
        if *y >= watch {
            spec.markers.push(Marker {
                kind: "past_watch".into(),
                x: *x,
                y: None,
                row: None,
                role: Role::Warn,
            });
        }
        points.push(Point { x: *x, y: *y, role });
    }
    spec.series.push(Series {
        name: "context".into(),
        role: Role::Warm,
        points,
    });
    let limit = (top >= watch).then(|| Limit {
        y: watch,
        label: axis_label("tokens", watch),
    });
    if let Some(l) = &limit {
        spec.thresholds.push(Threshold {
            name: "watch".into(),
            y: l.y,
            role: Role::Warn,
        });
    }
    let figure = format!(
        "{} of {}",
        fmt::tokens(v.size),
        verdict::window_words(v.window)
    );
    let left = facts.turns_left.map(verdict::about_turns);
    PageChart {
        id: "context",
        key: '1',
        title: "Context",
        figure_side: figure.clone(),
        figure,
        aside: left.as_ref().map_or(String::new(), |n| format!("{n} left")),
        aside_side: left.map_or(String::new(), |n| {
            let end = if compacts {
                "Claude shortens the chat"
            } else {
                "it is full"
            };
            format!("A{} until {end}", &n[1..])
        }),
        brief: verdict::context_brief(&facts),
        top: if top > 0.0 {
            axis_label("tokens", top)
        } else {
            String::new()
        },
        bottom: if top > 0.0 { "0".into() } else { String::new() },
        spec: spec.finish(),
        limit,
        rows: Vec::new(),
        drawn: None,
    }
}

/// The cost chart's verdict, on this page and on the Coach's.
pub(crate) fn cost_brief(state: &State) -> Brief {
    verdict::cost_brief(
        &verdict::SpendFacts::of(state),
        &verdict::CostTurnFacts::of(state),
    )
}

fn cost(t: &Turns) -> PageChart {
    let mut points = t.cost_points();
    // The average of the older turns has no mark of its own.
    for p in points.iter_mut().filter(|p| Some(p.x) != t.fold) {
        let turn = p.x as usize;
        p.role = if t.rebuilt(turn) {
            Some(Role::Crit)
        } else {
            (t.helpers(turn) > 0).then_some(Role::S1)
        };
    }
    // The newest turn that made a call: a new prompt has cost nothing yet, and
    // a turn without a price must not show an earlier one's.
    let turns = &t.state.agg.turns;
    let last = turns.iter().rev().find(|t2| t2.api_calls > 0);
    let last = last.and_then(|t2| t.cost(t2)).map(money);
    let priced = !t.pt.costs.is_empty();
    let top = points.iter().map(|p| p.y).fold(0.0, f64::max);
    let mut spec = t.spec(Kind::Bars, top, "USD");
    spec.series.push(Series {
        name: "cost".into(),
        role: Role::Warm,
        points: if priced { points } else { Vec::new() },
    });
    let (figure, figure_side) = match t.state.cost_combined() {
        Some(c) => {
            let usd = format!("{}{}", if c.approx { "≈" } else { "" }, money(c.usd));
            // The comma goes first where a long figure needs the cell.
            let comma = if usd.chars().count() > 7 { "" } else { "," };
            (
                format!("{usd} so far, at API prices"),
                format!("{usd}{comma} at API prices"),
            )
        }
        None => ("—".to_string(), "—".to_string()),
    };
    PageChart {
        id: "cost",
        key: '4',
        title: "Cost",
        figure,
        figure_side,
        aside: last.map_or(String::new(), |usd| format!("last turn {usd}")),
        aside_side: String::new(),
        brief: cost_brief(t.state),
        top: if priced { money(top) } else { String::new() },
        bottom: if priced { "$0".into() } else { String::new() },
        spec: spec.finish(),
        limit: None,
        rows: Vec::new(),
        drawn: None,
    }
}

fn cache(t: &Turns) -> PageChart {
    let facts = verdict::CacheFacts::of(t.state);
    let first = t.pt.first_call_turn;
    // The first turn fills the cache: nothing it could have reused.
    let could = |t2: &Turn| t2.api_calls > 0 && first != Some(t2.number);
    let mut points = Vec::new();
    if let Some(x) = t.fold {
        let reused = t
            .old
            .iter()
            .filter(|o| could(o))
            .map(|o| !t.rebuilt(o.number) as u8 as f64);
        points.push(point(x, mean(reused).unwrap_or(0.0)));
    }
    for turn in t.shown {
        let role = if t.rebuilt(turn.number) {
            Some(Role::Crit)
        } else {
            (!could(turn)).then_some(Role::Dim)
        };
        points.push(Point {
            x: turn.number as f64,
            y: 1.0,
            role,
        });
    }
    let mut spec = t.spec(Kind::Pills, 1.0, "turn");
    spec.series.push(Series {
        name: "turns".into(),
        role: Role::Ok,
        points,
    });
    let rebuilt: Vec<usize> = t
        .state
        .agg
        .turns
        .iter()
        .map(|t| t.number)
        .filter(|n| t.rebuilt(*n))
        .collect();
    let last = rebuilt.last().copied();
    let usd = last.and_then(|n| verdict::rebuild_costs(t.state).get(&n).copied());
    let figure = facts
        .hit
        .filter(|_| facts.turns > 1)
        .map_or("—".to_string(), verdict::percent);
    PageChart {
        id: "cache",
        key: '3',
        title: "Cache",
        figure_side: figure.clone(),
        figure,
        aside: String::new(),
        aside_side: String::new(),
        brief: verdict::cache_brief(&facts, rebuilt.len(), last, usd),
        top: String::new(),
        bottom: String::new(),
        spec: spec.finish(),
        limit: None,
        rows: Vec::new(),
        drawn: None,
    }
}

/// `mcp:github` (every tool of that server) → `github`: the row has eight
/// cells.
fn tool_name(name: &str) -> &str {
    name.strip_prefix("mcp:").unwrap_or(name)
}

fn tools(t: &Turns, calls: &[&Call]) -> PageChart {
    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    for c in calls {
        *totals.entry(c.name.as_str()).or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let named = if ranked.len() > NAMED_TOOLS {
        NAMED_TOOLS - 1
    } else {
        ranked.len()
    };
    let mut rows: Vec<ToolRow> = ranked[..named]
        .iter()
        .map(|(name, total)| ToolRow {
            name: tool_name(name).to_string(),
            total: *total,
        })
        .collect();
    if ranked.len() > named {
        rows.push(ToolRow {
            name: "Other".into(),
            total: ranked[named..].iter().map(|r| r.1).sum(),
        });
    }
    let row_of = |name: &str| {
        ranked[..named]
            .iter()
            .position(|r| r.0 == name)
            .unwrap_or(named)
    };
    // Calls and whether one failed, by row and turn.
    let mut cells: BTreeMap<(usize, usize), (usize, bool)> = BTreeMap::new();
    for c in calls {
        let e = cells.entry((row_of(&c.name), c.turn)).or_default();
        e.0 += 1;
        e.1 |= c.is_error && c.denial.is_none();
    }
    let at = |row: usize, turn: usize| cells.get(&(row, turn)).copied().unwrap_or_default();
    let mut spec = t.spec(Kind::Heat, 0.0, "calls");
    for (r, row) in rows.iter().enumerate() {
        let mut points = Vec::new();
        if let Some(x) = t.fold {
            let per = mean(t.old.iter().map(|o| at(r, o.number).0 as f64));
            points.push(point(x, per.unwrap_or(0.0)));
        }
        for turn in t.shown {
            let (n, failed) = at(r, turn.number);
            points.push(point(turn.number as f64, n as f64));
            if failed {
                spec.markers.push(Marker {
                    kind: "failed".into(),
                    x: turn.number as f64,
                    y: None,
                    row: Some(r),
                    role: Role::Crit,
                });
            }
        }
        spec.y.to = points.iter().map(|p| p.y).fold(spec.y.to, f64::max);
        spec.series.push(Series {
            name: row.name.clone(),
            role: Role::Warm,
            points,
        });
    }
    let figure = plural(calls.len(), "call");
    PageChart {
        id: "tools",
        key: '6',
        title: "Tools",
        figure_side: figure.clone(),
        figure,
        aside: String::new(),
        aside_side: String::new(),
        brief: verdict::tools_brief(&verdict::ToolFacts::of(t.state)),
        top: String::new(),
        bottom: String::new(),
        spec: spec.finish(),
        limit: None,
        rows,
        drawn: None,
    }
}

/// Made-up sessions of the page's tests, here and in the TUI's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::fixtures::{prompt, response, tool};
    use crate::metrics::Pricing;
    use crate::ui::State;

    /// One turn a context size: a prompt, `i % 3 + 1` Bash calls, an answer.
    pub fn session(contexts: &[u64]) -> State {
        let mut s = State::new(Pricing::bundled());
        for (i, size) in contexts.iter().enumerate() {
            let (h, m) = (10 + i / 60, i % 60);
            let ts = |sec: usize| format!("2026-01-01T{h:02}:{m:02}:{sec:02}.000Z");
            s.apply(&prompt(&ts(0)));
            for k in 0..i % 3 + 1 {
                for l in tool(&format!("t{i}-{k}"), &ts(10 + k), "Bash", "ls", 200) {
                    s.apply(&l);
                }
            }
            s.apply(&response(
                &format!("r{i}"),
                &ts(20),
                5,
                1_000,
                size.saturating_sub(1_005),
            ));
        }
        s
    }

    /// `n` turns that grow to 412k of context.
    pub fn turns(n: usize) -> State {
        let sizes: Vec<u64> = (1..=n as u64)
            .map(|i| 30_000 + 382_000 * i / n as u64)
            .collect();
        session(&sizes)
    }

    /// [`turns`] with every row the page can need: more tools than it names,
    /// a failed call, a rebuild and a helper agent in the last turns.
    pub fn busy(n: usize) -> State {
        let mut s = turns(n);
        for (i, name) in ["Read", "Edit", "Grep", "Write", "mcp__github__create_issue"]
            .iter()
            .enumerate()
        {
            for l in tool(
                &format!("x{i}"),
                "2026-01-01T23:00:00.000Z",
                name,
                "/w/a.rs",
                200,
            ) {
                s.apply(&l);
            }
        }
        if let Some(c) = s.tools.calls.last_mut() {
            c.is_error = true;
        }
        s.apply(&response(
            "last",
            "2026-01-01T23:01:00.000Z",
            5,
            1_000,
            410_995,
        ));
        if n > 1 {
            s.agg
                .miss_causes_by_turn
                .push((n - 1, "model changed".into()));
        }
        let mut agent = crate::agents::Agent::new("a1", Default::default());
        agent.launched_turn = Some(n);
        s.agents.insert("a1".into(), agent);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::{busy, session, turns};
    use super::*;
    use crate::metrics::Pricing;

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    fn by<'a>(p: &'a Page, id: &str) -> &'a PageChart {
        p.charts.iter().find(|c| c.id == id).unwrap()
    }

    fn at(c: &PageChart, series: usize, x: f64) -> &Point {
        let s = &c.spec.series[series];
        s.points.iter().find(|p| p.x == x).unwrap()
    }

    #[test]
    fn every_page_chart_has_the_same_turns() {
        for name in ["a", "b", "c", "d", "r", "t", "w", "w-live"] {
            let state = fixture(name);
            for max in [1, 2, 14, 31] {
                let p = page(&state, max);
                let what = format!("{name} at {max}");
                assert!(p.slots.len() <= max, "{what}");
                let ids: Vec<_> = p.charts.iter().map(|c| c.id).collect();
                assert_eq!(ids, ["context", "cost", "cache", "tools"], "{what}");
                let xs: Vec<f64> = p.slots.iter().map(|s| s.x).collect();
                for c in &p.charts {
                    let what = format!("{what}: {}", c.id);
                    assert!(c.spec.is_finite(), "{what}");
                    assert_eq!(c.spec.x, p.charts[0].spec.x, "{what}");
                    assert_eq!(c.spec.fold, p.charts[0].spec.fold, "{what}");
                    assert_eq!(xs.len() as f64, c.spec.x.to - c.spec.x.from + 1.0, "{what}");
                    for s in &c.spec.series {
                        let mut got: Vec<f64> = s.points.iter().map(|p| p.x).collect();
                        if c.id == "context" || c.id == "cost" {
                            // A turn without a call or a price has no column.
                            got.retain(|x| !xs.contains(x));
                            assert!(got.is_empty(), "{what}: {got:?}");
                        } else {
                            assert_eq!(got, xs, "{what}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_long_session_folds_the_older_turns() {
        let mut s = busy(60);
        // An old failure and an old rebuild: no mark for them.
        s.tools.calls[4].is_error = true;
        s.agg
            .miss_causes_by_turn
            .insert(0, (3, "model changed".into()));
        let p = page(&s, 14);
        let labels: Vec<&str> = p.slots.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels[..3], ["‹47", "48", "49"]);
        assert_eq!((labels.len(), labels[13]), (14, "60"));
        assert_eq!((p.slots[0].fold, p.slots[1].fold), (47, 0));
        let mean = |f: &dyn Fn(usize) -> f64| (1..=47).map(f).sum::<f64>() / 47.0;
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} is not {b}");
        let costs: BTreeMap<usize, f64> = verdict::turn_costs(&s).into_iter().collect();
        close(
            at(by(&p, "context"), 0, 47.0).y,
            mean(&|t| (30_000 + 382_000 * t as u64 / 60) as f64),
        );
        close(at(by(&p, "cost"), 0, 47.0).y, mean(&|t| costs[&t]));
        close(at(by(&p, "cache"), 0, 47.0).y, 45.0 / 46.0);
        assert_eq!(by(&p, "tools").rows[0].name, "Bash");
        close(
            at(by(&p, "tools"), 0, 47.0).y,
            mean(&|t| ((t - 1) % 3 + 1) as f64),
        );
        for c in &p.charts {
            assert_eq!(c.spec.fold, Some(47.0), "{}", c.id);
            assert!(c.spec.markers.iter().all(|m| m.x > 47.0), "{}", c.id);
            for s in &c.spec.series {
                assert_eq!(s.points[0].role, None, "{}", c.id);
            }
        }
        assert!(
            p.slots[0]
                .readout
                .starts_with("Turns 1 to 47, on average: $"),
            "{}",
            p.slots[0].readout
        );
    }

    #[test]
    fn turns_that_fit_are_not_folded() {
        let labels = |n: usize, max: usize| -> Vec<String> {
            let p = page(&turns(n), max);
            p.slots.into_iter().map(|s| s.label).collect()
        };
        let all: Vec<String> = (1..=14).map(|n| n.to_string()).collect();
        assert_eq!(labels(14, 14), all);
        let l = labels(15, 14);
        assert_eq!((l[0].as_str(), l[1].as_str(), l.len()), ("‹2", "3", 14));
        assert_eq!(labels(15, 2), ["‹14", "15"]);
        assert_eq!(labels(15, 1), ["15"]);
    }

    /// Red starts at Watch: a chart whose verdict is Good stays calm.
    #[test]
    fn a_chart_is_calm_while_its_verdict_is_good() {
        let mut seen = std::collections::BTreeSet::new();
        for name in ["a", "b", "c", "d", "r", "t", "w"] {
            for c in page(&fixture(name), 14).charts {
                assert_eq!(c.spec.calm, c.brief.level == Level::Good, "{name} {}", c.id);
                seen.insert((c.id == "cost", c.spec.calm));
            }
        }
        assert!(
            seen.contains(&(true, true)) && seen.contains(&(true, false)),
            "{seen:?}"
        );
    }

    #[test]
    fn amber_starts_at_the_watch_line() {
        let p = page(&session(&[100_000, 299_999, 300_000, 310_000]), 14);
        let c = by(&p, "context");
        let roles: Vec<_> = c.spec.series[0].points.iter().map(|p| p.role).collect();
        assert_eq!(roles, [None, None, Some(Role::Warn), Some(Role::Warn)]);
        assert_eq!(c.spec.series[0].role, Role::Warm);
        let marks: Vec<f64> = c.spec.markers.iter().map(|m| m.x).collect();
        assert_eq!(marks, [3.0, 4.0]);
        assert_eq!(c.limit.as_ref().unwrap().label, "300k");
        assert_eq!(c.spec.thresholds.len(), 1);
        assert_eq!((c.top.as_str(), c.bottom.as_str()), ("400k", "0"));
        assert_eq!(p.key.last().unwrap().text, "context past 300k");
        assert_eq!(verdict::gate(&verdict::CTX_SIZE), 300_000.0);
        // Below it no line, and no colour but the chart's own.
        let p = page(&session(&[100_000, 180_000]), 14);
        let c = by(&p, "context");
        assert!(c.limit.is_none() && c.spec.thresholds.is_empty() && c.spec.markers.is_empty());
        assert!(p.key.is_empty());
        // Inside the last 20k before auto-compact: the checker.
        let s = session(&[100_000]);
        let near = s.context().threshold - 10_000;
        let c = page(&session(&[100_000, near]), 14);
        assert_eq!(at(by(&c, "context"), 0, 2.0).role, Some(Role::Crit));
    }

    #[test]
    fn a_first_turn_and_an_empty_session_are_calm() {
        let p = page(&State::new(Pricing::bundled()), 14);
        assert!(p.slots.is_empty() && p.key.is_empty());
        assert_eq!(p.charts.len(), 4);
        let one = page(&session(&[30_000]), 14);
        assert_eq!(one.slots.len(), 1);
        assert!(one.slots[0].readout.starts_with("Turn 1: $"));
        for c in p.charts.iter().chain(&one.charts) {
            assert_eq!(
                (c.brief.level, &c.brief.todo),
                (Level::Good, &None),
                "{}",
                c.id
            );
        }
        assert_eq!(by(&p, "cost").brief.text, "Nothing spent yet.");
        // The first turn fills the cache, which is no rebuild and no reuse.
        assert_eq!(at(by(&one, "cache"), 0, 1.0).role, Some(Role::Dim));
    }

    #[test]
    fn without_a_price_the_cost_chart_says_so() {
        let mut s = State::new(Pricing::bundled());
        for l in [
            crate::advisor::rules::fixtures::prompt("2026-01-01T10:00:00.000Z"),
            crate::transcript::Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:00:10.000Z","message":{"id":"m","model":"no-such-model","content":[],"stop_reason":"end_turn","usage":{"input_tokens":50000,"output_tokens":1}}}"#).unwrap(),
        ] {
            s.apply(&l);
        }
        let p = page(&s, 14);
        let c = by(&p, "cost");
        assert_eq!(c.figure, "—");
        assert_eq!(c.brief.text, "No price for this model.");
        assert!(c.spec.series[0].points.is_empty());
        assert_eq!((c.top.as_str(), c.aside.as_str()), ("", ""));
        assert_eq!(p.slots[0].readout, "Turn 1: no price, 0 calls, 50k context");
    }

    #[test]
    fn the_last_turns_price_is_of_the_newest_turn_that_made_a_call() {
        use crate::advisor::rules::fixtures::prompt;
        let mut s = session(&[30_000, 40_000]);
        let costs: BTreeMap<usize, f64> = verdict::turn_costs(&s).into_iter().collect();
        let second = format!("last turn {}", money(costs[&2]));
        for max in [1, 2, 14] {
            assert_eq!(by(&page(&s, max), "cost").aside, second, "{max}");
        }
        // A new prompt: the turn before it is still the last one that cost.
        s.apply(&prompt("2026-01-01T11:00:00.000Z"));
        for max in [1, 2, 14] {
            let p = page(&s, max);
            assert_eq!(by(&p, "cost").aside, second, "{max}");
            assert_eq!(p.slots.last().unwrap().readout, "Turn 3: no API call");
        }
        // Its answer is of a model without a price: no other turn's instead.
        s.apply(&crate::transcript::Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T11:00:10.000Z","message":{"id":"m","model":"no-such-model","content":[],"stop_reason":"end_turn","usage":{"input_tokens":50000,"output_tokens":1}}}"#).unwrap());
        for max in [1, 2, 14] {
            let p = page(&s, max);
            assert_eq!(by(&p, "cost").aside, "", "{max}");
            assert!(p.slots.last().unwrap().readout.contains("no price"));
        }
    }

    /// Two charts that ask for a /compact ask for it equally soon.
    #[test]
    fn the_page_says_one_when_for_a_compact() {
        let todo = |level, t: &str| Brief {
            level,
            text: String::new(),
            side: String::new(),
            todo: Some(t.into()),
            metric_id: "",
        };
        let after = |a: &str, b: &str| {
            let mut p = page(&session(&[30_000]), 14);
            p.charts[0].brief = todo(Level::Watch, a);
            p.charts[1].brief = todo(Level::Act, b);
            one_when(&mut p.charts);
            p.charts[0].brief.todo.clone().unwrap()
        };
        let (soon, now) = ("Do: /compact soon.", "Do: /compact now.");
        assert_eq!(after(soon, now), now);
        assert_eq!(after(soon, "Do: /clear between tasks."), soon);
        assert_eq!(after("Do: start fresh soon.", now), "Do: start fresh soon.");
    }

    #[test]
    fn without_auto_compact_the_turns_are_counted_to_a_full_window() {
        let mut s = fixture("d");
        let side = |s: &State| by(&page(s, 14), "context").aside_side.clone();
        assert!(
            side(&s).ends_with(" until Claude shortens the chat"),
            "{}",
            side(&s)
        );
        s.autocompact.disabled = true;
        assert!(side(&s).ends_with(" until it is full"), "{}", side(&s));
    }

    #[test]
    fn limits_are_words_with_and_without_a_status_line() {
        let mut s = session(&[30_000]);
        let p = page(&s, 14);
        assert_eq!(p.limits, "unknown, run cctop install");
        assert_eq!(p.limits_short, p.limits);
        s.limits = Some(crate::ui::state::Limits {
            five_hour_pct: 41.2,
            seven_day_pct: 28.0,
            ..Default::default()
        });
        let p = page(&s, 14);
        assert_eq!(p.limits, "41% of 5 hours, 28% of the week");
        assert_eq!(p.limits_short, "41% of 5h, 28% of week");
    }

    /// The coach's limits light says when, and the week's bar behind `2`.
    #[test]
    fn the_limits_have_the_level_of_the_limits_light() {
        let mut s = session(&[30_000]);
        assert_eq!(page(&s, 14).limits_level, Level::Good, "unknown");
        let mut level = |five: f64, week: f64, exhausted: Option<i64>| {
            s.limits = Some(crate::ui::state::Limits {
                five_hour_pct: five,
                seven_day_pct: week,
                five_hour_resets_at_ms: Some(2_000),
                exhaustion_ms: exhausted,
                ..Default::default()
            });
            page(&s, 14).limits_level
        };
        assert_eq!(level(8.0, 28.0, None), Level::Good);
        assert_eq!(level(79.0, 79.0, Some(3_000)), Level::Good);
        assert_eq!(level(80.0, 28.0, None), Level::Watch);
        assert_eq!(level(96.0, 28.0, None), Level::Watch);
        assert_eq!(level(41.0, 80.0, None), Level::Watch, "the week");
        assert_eq!(level(41.0, 28.0, Some(1_000)), Level::Watch, "out first");
        s.status_facts.spend_limit_pct = Some(100.0);
        assert_eq!(page(&s, 14).limits_level, Level::Act);
    }

    /// A line in a warning colour names what it warns of, short enough to
    /// leave `5: Work` its place at 50 columns.
    #[test]
    fn the_limits_name_the_one_that_is_reached() {
        let mut s = session(&[30_000]);
        let said = |s: &State| {
            let p = page(s, 14);
            (p.limits_level, p.limits, p.limits_short)
        };
        let with = |level, long: &str, short: &str| (level, long.to_string(), short.to_string());
        s.status_facts.spend_limit_pct = Some(100.0);
        assert_eq!(
            said(&s),
            with(Level::Act, "spend limit reached", "spend limit reached"),
            "without the other limits"
        );
        s.limits = Some(crate::ui::state::Limits {
            five_hour_pct: 62.0,
            seven_day_pct: 40.0,
            five_hour_resets_at_ms: Some(2_000),
            ..Default::default()
        });
        assert_eq!(
            said(&s),
            with(
                Level::Act,
                "spend limit reached, 62% of 5 hours, 40% of the week",
                "spend limit reached"
            )
        );
        s.status_facts.spend_limit_pct = None;
        // At this pace the five hours end before their reset.
        s.limits.as_mut().unwrap().exhaustion_ms = Some(1_000);
        assert_eq!(
            said(&s),
            with(
                Level::Watch,
                "5 hours run out early, 62% of 5 hours, 40% of the week",
                "5 hours run out early"
            )
        );
        // The figure itself is the warning.
        s.limits.as_mut().unwrap().five_hour_pct = 96.0;
        assert_eq!(said(&s).1, "96% of 5 hours, 40% of the week");
        for (kind, words) in [
            ("five_hour", "5-hour limit reached"),
            ("seven_day", "week limit reached"),
            ("seven_day_opus", "week limit reached"),
            ("requests", "rate limit reached"),
        ] {
            s.agg.api_errors.push(crate::metrics::usage::ApiError {
                error: Some("rate_limit".into()),
                at: Some("2026-01-01T23:00:00.000Z".into()),
                rate_limit_type: Some(kind.into()),
                turn: 1,
                confirmed: true,
                status: Some(429),
                resets_at: None,
                low_priority_retry_after_s: None,
            });
            let (level, long, short) = said(&s);
            assert_eq!((level, short.as_str()), (Level::Act, words), "{kind}");
            assert!(long.starts_with(&format!("{words}, 96% of 5")), "{long}");
            assert!("Watch ".len() + short.len() <= 28, "{short}");
        }
    }

    #[test]
    fn the_tools_are_the_three_most_used_and_other() {
        let p = page(&fixture("b"), 14);
        let c = by(&p, "tools");
        let names: Vec<&str> = c.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Bash", "Read", "Edit", "Other"]);
        assert_eq!(c.rows.iter().map(|r| r.total).sum::<usize>(), 140);
        assert_eq!(c.figure, "140 calls");
        // Four tools need no `Other`.
        let mut s = busy(3);
        s.tools
            .calls
            .retain(|c| !matches!(c.name.as_str(), "Edit" | "Write"));
        let p = page(&s, 14);
        let names: Vec<&str> = by(&p, "tools")
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["Bash", "Grep", "Read", "github"]);
    }

    #[test]
    fn the_key_names_the_marks_that_are_drawn() {
        let p = page(&busy(14), 14);
        let texts: Vec<&str> = p.key.iter().map(|k| k.text).collect();
        assert_eq!(
            texts,
            ["with a helper", "rebuilt or failed", "context past 300k"]
        );
        let cost = by(&p, "cost");
        assert_eq!(at(cost, 0, 14.0).role, Some(Role::S1));
        assert_eq!(at(cost, 0, 13.0).role, Some(Role::Crit));
        assert!(p.slots[13].readout.ends_with(", 1 helper"));
        assert!(page(&session(&[30_000; 3]), 14).key.is_empty());
    }

    /// A turn is held against its own model's window, not the current one's.
    #[test]
    fn a_smaller_window_does_not_fill_the_older_turns() {
        let mut s = session(&[150_000, 250_000, 280_000, 60_000]);
        for (i, t) in s.agg.turns.iter_mut().enumerate() {
            let model = if i < 3 {
                "claude-opus-5"
            } else {
                "claude-haiku-4-5"
            };
            t.models = vec![model.into()];
        }
        s.agg.model = Some("claude-haiku-4-5".into());
        assert!(s.context().threshold < 200_000);
        let p = page(&s, 14);
        let roles: Vec<_> = by(&p, "context").spec.series[0]
            .points
            .iter()
            .map(|p| p.role)
            .collect();
        assert_eq!(roles, [None; 4]);
        assert!(p.key.is_empty(), "{:?}", p.key);
        // Its own turn next to its threshold is marked.
        let near = s.context().threshold - 5_000;
        s.agg.turns[3].context_size = near;
        let p = page(&s, 14);
        assert_eq!(at(by(&p, "context"), 0, 4.0).role, Some(Role::Crit));
        assert_eq!(at(by(&p, "context"), 0, 3.0).role, None);
    }

    /// The sentence says Act with auto-compact off, and so does the column.
    #[test]
    fn an_almost_full_window_is_marked_with_auto_compact_off() {
        let mut s = session(&[100_000, 985_000]);
        s.autocompact.disabled = true;
        let p = page(&s, 14);
        let c = by(&p, "context");
        assert_eq!(
            (c.brief.level, c.brief.text.as_str()),
            (Level::Act, "Almost full.")
        );
        assert_eq!(at(c, 0, 2.0).role, Some(Role::Crit));
        assert_eq!(p.key[0].text, "almost full");
    }

    /// The cost sentence and the marks of the same page agree on a rebuild
    /// that only the API's own reason tells of.
    #[test]
    fn a_dear_turn_marked_as_rebuilt_is_not_blamed_on_the_context() {
        let p = page(&fixture("d"), 14);
        let c = by(&p, "cost");
        assert_eq!(at(c, 0, 7.0).role, Some(Role::Crit));
        assert_eq!(c.brief.text, "Cache rebuilt in turn 7.");
        assert_eq!(c.brief.todo.as_deref(), Some("Do: keep the cache warm."));
    }

    /// The checker of a turn next to auto-compact is not a failure's.
    #[test]
    fn the_key_names_a_context_that_is_almost_full() {
        let near = session(&[100_000]).context().threshold - 10_000;
        let checker = |s: &State| {
            let p = page(s, 14);
            let of: Vec<_> = p.key.iter().filter(|k| k.glyph == '▚').collect();
            assert_eq!(of.len(), 1, "{:?}", p.key);
            (of[0].text, of[0].short)
        };
        let mut s = session(&[100_000, 120_000, near]);
        assert_eq!(checker(&s), ("almost full", "almost full"));
        s.agg.miss_causes_by_turn.push((2, "model changed".into()));
        assert_eq!(
            checker(&s),
            ("rebuilt, failed, almost full", "rebuilt, failed, full")
        );
        // All marks at once still take one row at 62 columns, two beside.
        let mut agent = crate::agents::Agent::new("a1", Default::default());
        agent.launched_turn = Some(3);
        s.agents.insert("a1".into(), agent);
        let cells: usize = page(&s, 14)
            .key
            .iter()
            .map(|k| 4 + k.text.chars().count())
            .sum();
        assert!(cells - 2 <= 60, "{cells}");
        for k in page(&s, 14).key {
            assert!(2 + k.short.chars().count() <= 25, "{k:?}");
        }
    }

    #[test]
    fn the_figures_have_no_colour_and_say_api_prices() {
        let p = page(&turns(14), 14);
        let c = by(&p, "cost");
        assert!(c.figure.ends_with(" so far, at API prices"), "{}", c.figure);
        assert!(
            c.figure_side.ends_with(" at API prices"),
            "{}",
            c.figure_side
        );
        assert!(c.aside.starts_with("last turn $"), "{}", c.aside);
        assert_eq!(by(&p, "context").figure, "412k of 1M");
    }
}
