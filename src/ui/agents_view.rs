//! The agents view: a sortable ledger of the subagents with dollars and
//! waste, opened from Panel 6 with Enter (agent PRD §4.3). Rows come from
//! `crate::agent_ledger`, so this view, `cctop query agents` and the pane
//! draw the same figures; workflow runs fold into one group row each, and
//! Enter on one opens its detail (workflows spec §4.5).

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::agent_ledger::{
    self, AgentRow, Sort, TeamTotals, TeammateRow, WasteReason, WorkflowGroup,
};
use crate::agents::State as AgentState;
use crate::metrics::cost::Source;
use crate::team::Liveness;
use crate::ui::fmt;
use crate::ui::panel::Handled;
use crate::ui::State;
use crate::workflow_runs::{detail_lines, group_text, DETAIL_NARROW, DETAIL_WIDE};

/// The panel id that owns the view (Agents & MCP).
pub const OWNER: u8 = 6;

/// Content width the columns are cut to, so the pane can mirror the rows.
pub const WIDTH: usize = 60;

#[derive(Debug, Clone, Default)]
pub struct AgentsUi {
    /// `e`: the panel's list, with the servers' processes; else the page (#90).
    pub list: bool,
    /// The page's first row on the screen, and how far it goes (what the last
    /// frame found).
    pub top: usize,
    pub top_max: std::cell::Cell<usize>,
    pub sort: Sort,
    pub ascending: bool,
    pub selected: usize,
    /// The workflow run whose detail is shown (Enter on its group row).
    pub detail: Option<String>,
    /// The detail's first row on screen (j/k).
    pub scroll: usize,
    /// The `o` outcome ("copied …:144" / "no pointer for this run"),
    /// cleared on the next key.
    pub status: Option<String>,
    /// The team group row alone, its members folded away (Enter on it).
    pub team_collapsed: bool,
}

pub fn open(state: &mut State) {
    state.overlay = Some(OWNER);
    state.agents_view_opens += 1;
}

/// One line of the list: an agent, or a workflow run's group row.
// Built per frame from the rows and dropped with them; the size skew
// between the variants is not worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Entry {
    Agent(AgentRow),
    Group(WorkflowGroup),
    /// The team's group row (team PRD §4.3), under the subagents.
    TeamGroup(TeamTotals),
    /// The team's column header, under its group row.
    TeamColumns,
    Teammate(TeammateRow),
}

/// The visible list: agents outside any workflow in sort order, then one
/// group row per run (its agents are listed in its detail), then the team
/// as a second group with its members sorted by the same key.
pub fn entries(state: &State, ui: &AgentsUi) -> Vec<Entry> {
    let rows = agent_ledger::rows(state, ui.sort, ui.ascending);
    let team = agent_ledger::teammate_rows(state, ui.sort, ui.ascending);
    entries_of(state, ui, &rows, &team)
}

/// `entries` over rows already built (the render prices the agents once).
fn entries_of(state: &State, ui: &AgentsUi, rows: &[AgentRow], team: &[TeammateRow]) -> Vec<Entry> {
    let groups = agent_ledger::workflow_groups(state, rows);
    let mut out: Vec<Entry> = rows
        .iter()
        .filter(|r| r.workflow.is_none())
        .cloned()
        .map(Entry::Agent)
        .collect();
    out.extend(groups.into_iter().map(Entry::Group));
    if let Some(totals) = agent_ledger::team_totals(state, team) {
        out.push(Entry::TeamGroup(totals));
        if !ui.team_collapsed {
            out.push(Entry::TeamColumns);
            out.extend(team.iter().cloned().map(Entry::Teammate));
        }
    }
    out
}

/// Keys while the view is open. `Handled::No` on Esc closes it (App); in
/// a run's detail Esc returns to the list instead.
pub fn handle_key(key: KeyEvent, state: &mut State) -> Handled {
    state.agents_ui.status = None;
    if let Some(g) = detail_group(state) {
        return detail_key(key, state, &g);
    }
    state.agents_ui.detail = None;
    let list = entries(state, &state.agents_ui);
    let n = list.len();
    let ui = &mut state.agents_ui;
    match key.code {
        KeyCode::Enter => match list.get(ui.selected) {
            Some(Entry::Group(g)) => {
                ui.detail = Some(g.run.clone());
                ui.scroll = 0;
            }
            Some(Entry::TeamGroup(_)) => ui.team_collapsed = !ui.team_collapsed,
            _ => return Handled::No,
        },
        KeyCode::Char('s') => {
            ui.sort = ui.sort.next();
            ui.ascending = false;
            ui.selected = 0;
        }
        KeyCode::Char('S') => ui.ascending = !ui.ascending,
        KeyCode::Char('j') | KeyCode::Down => {
            ui.selected = (ui.selected + 1).min(n.saturating_sub(1))
        }
        KeyCode::Char('k') | KeyCode::Up => ui.selected = ui.selected.saturating_sub(1),
        KeyCode::Char('g') => ui.selected = 0,
        KeyCode::Char('G') => ui.selected = n.saturating_sub(1),
        _ => return Handled::No,
    }
    Handled::Yes
}

/// The group of the run whose detail is open, while it is still listed.
fn detail_group(state: &State) -> Option<WorkflowGroup> {
    let run = state.agents_ui.detail.as_deref()?;
    let rows = agent_ledger::rows(state, state.agents_ui.sort, state.agents_ui.ascending);
    agent_ledger::workflow_groups(state, &rows)
        .into_iter()
        .find(|g| g.run == run)
}

/// What `o` copies: `<scriptPath>:<line>` of the first fix's pointer.
fn pointer_text(g: &WorkflowGroup) -> Option<String> {
    let f = g.verdict.fixes.first()?;
    Some(format!("{}:{}", f.script_path.as_deref()?, f.pointer?.line))
}

#[cfg(not(test))]
fn copy(text: &str) -> Result<&'static str, String> {
    crate::ask::copy_to_clipboard(text)
}

#[cfg(test)]
thread_local! {
    /// What `o` would have put on the clipboard: tests never touch it.
    static COPIED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn copy(text: &str) -> Result<&'static str, String> {
    COPIED.with(|c| *c.borrow_mut() = Some(text.to_string()));
    Ok("test")
}

/// Keys in a run's detail: Esc back to the list, `o` copies the pointer,
/// j/k/g scroll.
fn detail_key(key: KeyEvent, state: &mut State, g: &WorkflowGroup) -> Handled {
    let ui = &mut state.agents_ui;
    match key.code {
        KeyCode::Esc => ui.detail = None,
        KeyCode::Char('o') => {
            ui.status = Some(match pointer_text(g) {
                Some(p) => match copy(&p) {
                    Ok(_) => format!("copied {p}"),
                    Err(e) => format!("could not copy: {e}"),
                },
                None => "no pointer for this run".to_string(),
            });
        }
        KeyCode::Char('j') | KeyCode::Down => {
            // The narrow layout has the most rows: the render clamps to
            // what the frame shows.
            let last = detail_lines(g, DETAIL_NARROW).len() + g.agents;
            ui.scroll = (ui.scroll + 1).min(last);
        }
        KeyCode::Char('k') | KeyCode::Up => ui.scroll = ui.scroll.saturating_sub(1),
        KeyCode::Char('g') => ui.scroll = 0,
        _ => return Handled::No,
    }
    Handled::Yes
}

/// Dollars without the sign, five cells: `0.19`, `12.4`, ` 118`.
fn cents(usd: f64) -> String {
    if usd >= 100.0 {
        format!("{usd:>5.0}")
    } else if usd >= 10.0 {
        format!("{usd:>5.1}")
    } else {
        format!("{usd:>5.2}")
    }
}

/// `1m 02`, `44s`, `12m 40`: elapsed in six cells.
fn elapsed(ms: Option<i64>) -> String {
    match ms {
        None => "—".into(),
        Some(ms) => {
            let s = ms.max(0) / 1000;
            if s < 60 {
                format!("{s}s")
            } else if s < 3600 {
                format!("{}m {:02}", s / 60, s % 60)
            } else {
                format!("{}h {:02}", s / 3600, (s % 3600) / 60)
            }
        }
    }
}

/// The text of one agent's row, cut to `WIDTH`.
pub fn agent_line(r: &AgentRow) -> String {
    let glyph = match r.state {
        AgentState::Running => "◐",
        AgentState::Done => "✓",
        AgentState::Failed => "✗",
    };
    let cost = if r.cost.source == Source::Unpriced {
        "    —".to_string()
    } else {
        cents(r.cost.usd)
    };
    let ret = match r.returned_tokens {
        None if r.state == AgentState::Running => "  ...".to_string(),
        None => "    —".to_string(),
        Some(t) => format!("{:>5}", fmt::tokens(t)),
    };
    let waste = match r.waste {
        Some(w) => {
            let reason = match (w.reason, w.idle_ms) {
                (WasteReason::Idle, Some(ms)) => {
                    format!("idle {}", crate::coach::short_duration(ms))
                }
                (reason, _) => reason.label().to_string(),
            };
            let amount = if r.cost.source == Source::Unpriced {
                "    —".to_string()
            } else {
                cents(w.usd)
            };
            format!("{amount} {reason}")
        }
        None => " 0.00".to_string(),
    };
    let inherited = r
        .inherited_context
        .map(|n| format!("  ↰{}", fmt::tokens(n)))
        .unwrap_or_default();
    fmt::clip(
        &format!(
            " {glyph} {:<8} {:<6} {:>6} {:>5} {cost} {ret}  {waste}{inherited}",
            fmt::clip(&r.agent_type, 8),
            fmt::clip(&fmt::model_family(&r.model), 6),
            elapsed(r.elapsed_ms),
            fmt::tokens(r.tokens),
        ),
        WIDTH,
    )
}

/// A group row's spans: the row dim, its `✗n` in `Crit` when agents
/// failed (the glyph's own `✗` stays dim).
fn group_spans(text: String, failed: usize, theme: &crate::theme::Theme) -> Vec<Span<'static>> {
    let mark = format!(" ✗{failed}");
    match text.find(&mark).filter(|_| failed > 0) {
        Some(at) => {
            let end = at + mark.len();
            vec![
                Span::styled(text[..=at].to_string(), theme.dim()),
                Span::styled(text[at + 1..end].to_string(), theme.crit()),
                Span::styled(text[end..].to_string(), theme.dim()),
            ]
        }
        None => vec![Span::styled(text, theme.dim())],
    }
}

/// `s` in `width` cells; a long `copied …` keeps its tail, so the line
/// number stays on screen.
fn status_fit(s: &str, width: usize) -> String {
    let n = s.chars().count();
    match s.strip_prefix("copied ") {
        Some(path) if n > width => {
            let keep = width.saturating_sub("copied …".chars().count());
            let tail: String = path
                .chars()
                .skip(path.chars().count() - keep.min(path.chars().count()))
                .collect();
            format!("copied …{tail}")
        }
        _ => fmt::clip(s, width),
    }
}

/// The text of one teammate's row, cut to `WIDTH` (team PRD §4.3): glyph,
/// name, model family, elapsed, context, tokens, cost with its mark, turns
/// as human/machine, and the status word. A member with no transcript has
/// no figures to align, only the word.
pub fn teammate_line(r: &TeammateRow) -> String {
    let glyph = r.state.glyph();
    let name = fmt::clip(&r.name, 8);
    let model = fmt::clip(&fmt::model_family(&r.model), 6);
    if r.state == Liveness::Missing {
        return fmt::clip(
            &format!(" {glyph} {name:<8} {model:<6}  no transcript"),
            WIDTH,
        );
    }
    let cost = match r.cost {
        Some(c) if c.approx => format!("≈{}", cents(c.usd).trim()),
        Some(c) => cents(c.usd).trim().to_string(),
        None => "—".to_string(),
    };
    let (human, machine) = r.turns;
    let status = r.status_word().unwrap_or_default();
    let line = format!(
        " {glyph} {name:<8} {model:<6} {:>6} {:>5} {:>6} {cost:>6} {:>4} {status}",
        elapsed(r.elapsed_ms),
        fmt::tokens(r.context),
        fmt::tokens(r.tokens),
        format!("{human}/{machine}"),
    );
    fmt::clip(line.trim_end(), WIDTH)
}

/// The team's column header, aligned with `teammate_line`.
pub fn team_columns_line() -> String {
    format!(
        "   {:<8} {:<6} {:>6} {:>5} {:>6} {:>6} {:>4}",
        "name", "model", "time", "ctx", "tok", "$", "turns"
    )
}

/// The team's group row: `team 5 · 3 active · ≈$31.15 · wasted ≈$4.10 ·
/// 4 of 5 read` — the read count only when a transcript is missing.
pub fn team_group_line(t: &TeamTotals, collapsed: bool) -> String {
    let mut s = format!(
        " {} {} · {} active",
        if collapsed { "▸" } else { "team" },
        t.members,
        t.active
    );
    match t.cost {
        Some(c) => s.push_str(&format!(
            " · {}{}",
            if c.approx { "≈" } else { "" },
            fmt::usd(c.usd)
        )),
        None => s.push_str(" · —"),
    }
    if t.waste_usd > 0.0 {
        s.push_str(&format!(" · wasted ≈{}", fmt::usd(t.waste_usd)));
    }
    if t.read < t.members {
        s.push_str(&format!(" · {} of {} read", t.read, t.members));
    }
    fmt::clip(&s, WIDTH)
}

/// The limits the pane read of `$.agent.limits()`, as the header and the
/// pane's summary say them: `3 / 10 running · depth ≤ 2`, plus
/// `· no background` where agents cannot run in the background.
pub fn limits_text(running: usize, l: &crate::pane::AgentLimits) -> String {
    let mut s = format!("{running} / {} running · depth ≤ {}", l.concurrent, l.depth);
    if !l.is_background_enabled {
        s.push_str(" · no background");
    }
    s
}

/// The header line: count, running, spend and waste. With the pane's
/// `limits`, "running" reads against the concurrency bound and names the
/// depth bound; without them it is unchanged.
pub fn header_line(t: &agent_ledger::Totals, limits: Option<&crate::pane::AgentLimits>) -> String {
    let spend = if t.cost.source == Source::Unpriced {
        "—".to_string()
    } else {
        format!("≈{}", fmt::usd(t.cost.usd))
    };
    let plain = format!("{} running", t.running);
    let running = match limits {
        Some(l) => limits_text(t.running, l),
        None => plain.clone(),
    };
    // The limits make room for themselves: spend and waste keep the width
    // they had.
    let width = WIDTH + running.chars().count() - plain.chars().count();
    let mut s = format!(" Agents ─ {} · {running} · {spend}", t.agents);
    if t.waste_usd > 0.0 {
        let share = if t.cost.usd > 0.0 {
            t.waste_usd / t.cost.usd * 100.0
        } else {
            0.0
        };
        s.push_str(&format!(
            " · wasted ≈{} ({share:.0} %)",
            fmt::usd(t.waste_usd)
        ));
    }
    fmt::clip(&s, width)
}

/// The two footer lines: waste by reason; cold starts and the return ratio.
pub fn footer_lines(t: &agent_ledger::Totals) -> [String; 2] {
    let by: Vec<String> = WasteReason::ALL
        .iter()
        .zip(t.waste_by_reason.iter())
        .map(|(r, usd)| format!("{} {}", r.label(), cents(*usd).trim()))
        .collect();
    let returned = match t.returned_ratio {
        Some(r) => format!("{:.1} % of output returned", r * 100.0),
        None => "no output yet".to_string(),
    };
    [
        fmt::clip(&format!(" waste: {}", by.join(" · ")), WIDTH),
        fmt::clip(
            &format!(
                " cold starts {} (≈{} writes) · {returned}",
                t.cold_starts,
                fmt::usd(t.cold_start_usd)
            ),
            WIDTH,
        ),
    ]
}

fn limits_of(state: &State) -> Option<&crate::pane::AgentLimits> {
    state.pane_facts.as_ref()?.agent_limits.as_ref()
}

pub fn render(frame: &mut Frame, area: Rect, state: &State) {
    let ui = &state.agents_ui;
    let rows = agent_ledger::rows(state, ui.sort, ui.ascending);
    let totals = agent_ledger::totals(&rows);
    if let Some(g) = ui.detail.as_deref().and_then(|run| {
        agent_ledger::workflow_groups(state, &rows)
            .into_iter()
            .find(|g| g.run == run)
    }) {
        return render_detail(frame, area, state, &g, &rows, &totals);
    }
    let team = agent_ledger::teammate_rows(state, ui.sort, ui.ascending);
    let list = entries_of(state, ui, &rows, &team);
    let dim = state.theme.dim();
    let block = Block::default().borders(Borders::ALL).title(format!(
        "{}  ↕{}{}  (s/S sort, j/k, Enter expand, Esc back) ",
        header_line(&totals, limits_of(state)),
        ui.sort.label(),
        if ui.ascending { "↑" } else { "↓" }
    ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![Line::from(Span::styled(columns_line(), dim))];
    let footer = footer_lines(&totals);
    if rows.is_empty() {
        lines.push(Line::from(Span::styled(" no subagents yet", dim)));
    }
    let body = inner
        .height
        .saturating_sub(lines.len() as u16 + footer.len() as u16 + 1) as usize;
    let first = ui.selected.saturating_sub(body.saturating_sub(1));
    // Narrower than the columns (the pane at 56): cut with a mark rather
    // than mid-word at the frame.
    let cut = |s: String| fmt::clip(&s, inner.width as usize);
    for (i, e) in list.iter().enumerate().skip(first).take(body.max(1)) {
        let mut line = match e {
            Entry::Agent(row) => {
                Line::from(Span::styled(cut(agent_line(row)), agent_style(state, row)))
            }
            Entry::Group(g) => Line::from(group_spans(
                cut(group_text(g)),
                g.verdict.failed,
                &state.theme,
            )),
            Entry::TeamGroup(t) => Line::from(Span::styled(
                cut(team_group_line(t, ui.team_collapsed)),
                if t.missing.is_empty() {
                    dim
                } else {
                    state.theme.warn()
                },
            )),
            Entry::TeamColumns => Line::from(Span::styled(cut(team_columns_line()), dim)),
            Entry::Teammate(r) => {
                let style = match r.state {
                    Liveness::Active | Liveness::Recent => state.theme.accent(),
                    Liveness::Missing => state.theme.warn(),
                    Liveness::Ended | Liveness::Gone => Style::default(),
                };
                Line::from(Span::styled(cut(teammate_line(r)), style))
            }
        };
        if i == ui.selected {
            line = line.style(Style::default().add_modifier(Modifier::REVERSED));
        }
        lines.push(line);
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(inner.width.min(WIDTH as u16) as usize),
        dim,
    )));
    for f in footer {
        lines.push(Line::from(Span::styled(cut(f), dim)));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// An agent row's colour: failed `Crit`, running `Accent`.
fn agent_style(state: &State, row: &AgentRow) -> Style {
    match row.state {
        AgentState::Failed => state.theme.crit(),
        AgentState::Running => state.theme.accent(),
        AgentState::Done => Style::default(),
    }
}

/// A run's detail: the shared rows of `detail_lines` verbatim at the
/// layout the frame fits (the rule and fix rows `Warn`, the pointer rows
/// `Dim`), then the run's agents, one `agent_line` each; the `o` status on
/// the last row.
fn render_detail(
    frame: &mut Frame,
    area: Rect,
    state: &State,
    g: &WorkflowGroup,
    rows: &[AgentRow],
    totals: &agent_ledger::Totals,
) {
    let ui = &state.agents_ui;
    let dim = state.theme.dim();
    let block = Block::default().borders(Borders::ALL).title(format!(
        "{}  (j/k, o copy pointer, Esc back) ",
        header_line(totals, limits_of(state))
    ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = if inner.width as usize >= DETAIL_WIDE {
        DETAIL_WIDE
    } else {
        DETAIL_NARROW
    };
    let cut = |s: String| fmt::clip(&s, inner.width as usize);
    let mut lines = Vec::new();
    let mut fixes = false;
    // The column heads follow the header: one row wide, two narrow.
    let heads = if width == DETAIL_WIDE { 1 } else { 2 };
    for (i, row) in detail_lines(g, width).into_iter().enumerate() {
        let style = if row == " ───" {
            fixes = true;
            state.theme.warn()
        } else if fixes && (row.starts_with("   →") || row.starts_with("     ")) {
            dim
        } else if fixes {
            state.theme.warn()
        } else if i == heads {
            dim
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(cut(row), style)));
    }
    lines.push(Line::from(Span::styled(cut(columns_line()), dim)));
    for r in rows
        .iter()
        .filter(|r| r.workflow.as_deref() == Some(g.run.as_str()))
    {
        lines.push(Line::from(Span::styled(
            cut(agent_line(r)),
            agent_style(state, r),
        )));
    }
    let body = inner.height.saturating_sub(u16::from(ui.status.is_some()));
    let scroll = ui.scroll.min(lines.len().saturating_sub(1));
    let text = Rect {
        height: body,
        ..inner
    };
    frame.render_widget(
        Paragraph::new(lines).scroll((scroll.min(u16::MAX as usize) as u16, 0)),
        text,
    );
    if let Some(status) = &ui.status {
        let at = Rect {
            y: inner.y + body,
            height: 1,
            ..inner
        };
        frame.render_widget(
            Paragraph::new(Span::styled(
                status_fit(status, inner.width as usize),
                state.theme.accent(),
            )),
            at,
        );
    }
}

/// The agents' column heads, over the list and the detail's members.
fn columns_line() -> String {
    format!(
        "   {:<8} {:<6} {:>6} {:>5} {:>5} {:>5}  {}",
        "type", "model", "time", "tok", "≈$", "ret", "waste"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Agent, Meta};
    use crate::app::{render_to_string, App};
    use crate::metrics::cost::parse_ts_ms;
    use crate::metrics::Pricing;
    use crate::transcript::{parse_file, Line as TLine};
    use crate::ui::state::SessionInfo;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    fn fixture_app(name: &str) -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.jsonl"));
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state = State::new(Pricing::bundled());
        app.state.session = SessionInfo::from_fixture(&path);
        for l in parse_file(&path).unwrap() {
            app.feed(l);
        }
        app.state.session.ended_at_ms = app.state.last_line_at_ms;
        app.state
            .merge_agents(&crate::agents::load(&path.with_extension("")));
        app
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn enter_on_panel_6_opens_the_view_on_fixture_c() {
        let mut app = fixture_app("session-c");
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        insta::assert_snapshot!("agents_c_120x30", render_to_string(&app, 120, 30));
        insta::assert_snapshot!("agents_c_56x20", render_to_string(&app, 56, 20));
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("Agents ─ 2 · 0 running · ≈$"), "{out}");
        assert!(out.contains("killed"), "{out}");
        assert!(out.contains("↰62k"), "{out}");
        // Sorted by waste: the killed agent first.
        let killed = out.lines().find(|l| l.contains("✗ Explore")).unwrap();
        let fork = out.lines().find(|l| l.contains("✓ fork")).unwrap();
        assert!(
            killed.contains("sonnet") && killed.contains("  41 "),
            "{killed}"
        );
        assert!(
            fork.contains("  517  "),
            "ret of a 2 069-char result: {fork}"
        );
        assert!(fork.contains(" 0.00  ↰62k"), "{fork}");
        // Every row fits the pane's width: nothing past column `WIDTH`.
        for l in out
            .lines()
            .filter(|l| l.contains("Explore") || l.contains("fork"))
        {
            let past: String = l
                .chars()
                .skip(1 + WIDTH)
                .take_while(|c| *c != '│')
                .collect();
            assert!(past.trim().is_empty(), "{l}");
        }
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, None);
    }

    fn with_limits(app: &mut App, concurrent: u32, depth: u32, background: bool) {
        app.state.pane_facts = Some(crate::pane::PaneFacts {
            agent_limits: Some(crate::pane::AgentLimits {
                concurrent,
                depth,
                is_background_enabled: background,
            }),
            ..Default::default()
        });
    }

    #[test]
    fn header_names_the_limits_the_pane_read_and_is_unchanged_without() {
        let mut app = fixture_app("session-c");
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        // No marker: the header is what it was.
        let plain = render_to_string(&app, 120, 30);
        assert!(plain.contains("Agents ─ 2 · 0 running · ≈$"), "{plain}");
        assert!(!plain.contains("depth ≤"), "{plain}");
        with_limits(&mut app, 10, 2, true);
        let out = render_to_string(&app, 120, 30);
        assert!(
            out.contains("Agents ─ 2 · 0 / 10 running · depth ≤ 2 · ≈$"),
            "{out}"
        );
        assert!(!out.contains("no background"), "{out}");
        insta::assert_snapshot!("agents_c_limits_120x30", out);
        with_limits(&mut app, 10, 2, false);
        let out = render_to_string(&app, 120, 30);
        assert!(
            out.contains("0 / 10 running · depth ≤ 2 · no background · ≈$"),
            "{out}"
        );
        insta::assert_snapshot!("agents_c_limits_nobg_120x30", out);
    }

    #[test]
    fn limits_text_reads_running_over_concurrent() {
        // The pane's title (plugin/hooks/views/agents.tsx) drops ` · depth ≤ N`
        // by this wording; tests/pane/views.test.ts pins the same literals.
        let l = crate::pane::AgentLimits {
            concurrent: 10,
            depth: 2,
            is_background_enabled: true,
        };
        assert_eq!(limits_text(3, &l), "3 / 10 running · depth ≤ 2");
        let l = crate::pane::AgentLimits {
            is_background_enabled: false,
            ..l
        };
        assert_eq!(
            limits_text(3, &l),
            "3 / 10 running · depth ≤ 2 · no background"
        );
    }

    /// An agent with `n` opus calls at `start` (cold first call when
    /// `cold`), ending with text or with a tool call pending.
    fn agent(
        id: &str,
        ty: &str,
        model: &str,
        start: &str,
        n: usize,
        cold: bool,
        pending: bool,
    ) -> Agent {
        let mut a = Agent::new(
            id,
            Meta {
                agent_type: ty.into(),
                ..Default::default()
            },
        );
        let t0 = parse_ts_ms(start).unwrap();
        for i in 0..n {
            let (write, read) = if i == 0 && cold {
                (40_000, 0)
            } else {
                (200, 40_000)
            };
            let (block, stop) = if pending && i + 1 == n {
                (
                    r#"{"type":"tool_use","id":"t","name":"Bash","input":{}}"#,
                    "tool_use",
                )
            } else {
                (r#"{"type":"text","text":"done"}"#, "end_turn")
            };
            let at = t0 + i as i64 * 7_000;
            let s = at / 1000;
            let ts = format!(
                "2026-01-01T{:02}:{:02}:{:02}.000Z",
                (s / 3600) % 24,
                (s % 3600) / 60,
                s % 60
            );
            a.push(
                &TLine::parse(&format!(
                    r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}-m{i}","model":"{model}","content":[{block}],"stop_reason":"{stop}","usage":{{"cache_creation_input_tokens":{write},"cache_read_input_tokens":{read},"output_tokens":800}}}}}}"#
                ))
                .unwrap(),
            );
        }
        a
    }

    fn notify(state: &mut State, id: &str, status: &str, result: Option<&str>) {
        let result = result
            .map(|r| format!("<result>{r}</result>"))
            .unwrap_or_default();
        let text = format!(
            "<task-notification><task-id>{id}</task-id><status>{status}</status><summary>s</summary>{result}</task-notification>"
        );
        state.apply(
            &TLine::parse(&format!(
                r#"{{"type":"user","timestamp":"2026-01-01T01:00:00Z","promptSource":"system","origin":{{"kind":"task-notification"}},"message":{{"role":"user","content":{}}}}}"#,
                serde_json::to_string(&text).unwrap()
            ))
            .unwrap(),
        );
    }

    /// 25 agents: two failed, one killed, one idle, one empty result, three
    /// cold starts, one workflow run of eight (two of them failed in the
    /// journal), the rest done with a result.
    fn synthetic_app() -> App {
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state = State::new(Pricing::bundled());
        let s = &mut app.state;
        let types = ["Explore", "general", "Plan", "claude"];
        let models = [
            "claude-haiku-4-5-20251001",
            "claude-opus-5",
            "claude-sonnet-5",
        ];
        for i in 0..25usize {
            let id = format!("{:017x}", 0xa000_0000_0000_0000u64 + i as u64);
            let start = format!("2026-01-01T00:{:02}:00Z", i);
            let cold = i % 8 == 1; // 1, 9, 17: three cold starts
            let mut a = agent(
                &id,
                types[i % 4],
                models[i % 3],
                &start,
                2 + i % 4,
                cold,
                i == 4, // the idle one keeps a call pending
            );
            if i == 4 {
                // Its tool answered, the next API call never came: idle.
                a.push(
                    &TLine::parse(
                        r#"{"type":"user","timestamp":"2026-01-01T00:04:30Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"ok"}]}}"#,
                    )
                    .unwrap(),
                );
            }
            if i >= 17 {
                a.workflow = Some("wf_abc-123".into());
            }
            s.agents.insert(id.clone(), a);
        }
        let id = |i: u64| format!("{:017x}", 0xa000_0000_0000_0000u64 + i);
        s.workflow_journals.push(crate::agents::WorkflowJournal {
            run: "wf_abc-123".into(),
            launched: 9,
            started: 8,
            results: 6,
            failed: 2,
            failed_ids: vec![id(17), id(18)],
            ..Default::default()
        });
        // Notifications: two failed (2, 3), one killed (5), one empty (6),
        // the rest completed with a result; 4 stays silent (idle), the
        // workflow's agents report through the journal.
        for i in 0..17u64 {
            match i {
                2 | 3 => notify(s, &id(i), "failed", None),
                4 => {}
                5 => notify(s, &id(i), "killed", Some("partial")),
                6 => notify(s, &id(i), "completed", Some("")),
                _ => notify(s, &id(i), "completed", Some(&"r".repeat(1200))),
            }
        }
        s.clock_override = true;
        s.now_ms = parse_ts_ms("2026-01-01T01:00:00Z").unwrap();
        app
    }

    #[test]
    fn synthetic_25_agents_scroll_sort_and_group() {
        let mut app = synthetic_app();
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        insta::assert_snapshot!("agents_synthetic_120x30", render_to_string(&app, 120, 30));
        insta::assert_snapshot!("agents_synthetic_56x20", render_to_string(&app, 56, 20));
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("Agents ─ 25 · 1 running"), "{out}");
        assert!(
            out.contains("‖ wf_abc-123"),
            "the run folds into one row: {out}"
        );
        assert!(out.contains(" ✗2  ≈$0.70  9 launched · 6 done"), "{out}");
        assert!(!out.contains("2 failed"), "✗n says it once: {out}");
        assert!(out.contains("idle 5"), "{out}");
        assert!(out.contains("no ret"), "{out}");
        assert!(out.contains("cold starts 3"), "{out}");
        assert!(out.contains("waste: failed"), "{out}");
        // The list overflows 20 rows: G reaches the group row at the end.
        app.handle_key(key('G'));
        let list = entries(&app.state, &app.state.agents_ui);
        assert_eq!(
            list.len(),
            18,
            "17 agents outside the run and one group row"
        );
        assert!(matches!(list.last(), Some(Entry::Group(_))));
        let out = render_to_string(&app, 56, 20);
        assert!(out.contains("‖ wf_abc-123"), "{out}");
        // Enter opens the run's detail: its eight agents are listed there,
        // the list itself stays one row per run.
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.agents_ui.detail.as_deref(), Some("wf_abc-123"));
        assert_eq!(entries(&app.state, &app.state.agents_ui).len(), 18);
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains(" wf_abc-123  stalled"), "{out}");
        let members = out
            .lines()
            .filter(|l| l.contains("sonnet") || l.contains("opus") || l.contains("haiku"))
            .count();
        assert_eq!(members, 8, "{out}");
        // Esc returns to the list, the view stays open.
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        assert!(app.state.agents_ui.detail.is_none());
        // Sort: spend → waste → time → started, S flips.
        app.handle_key(key('s'));
        assert_eq!(app.state.agents_ui.sort, Sort::Waste);
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("↕waste↓"), "{out}");
        let first = out.lines().nth(2).unwrap();
        assert!(
            first.contains("idle 55m"),
            "the largest waste first: {first}"
        );
        app.handle_key(key('S'));
        assert!(app.state.agents_ui.ascending);
        app.handle_key(key('s'));
        app.handle_key(key('s'));
        assert_eq!(app.state.agents_ui.sort, Sort::Started);
        app.handle_key(key('j'));
        app.handle_key(key('k'));
        app.handle_key(key('g'));
        assert_eq!(app.state.agents_ui.selected, 0);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, None);
    }

    /// Fixture D with its team beside the file (the config path).
    fn fixture_app_d() -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl");
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state = State::new(Pricing::bundled());
        app.state.session = SessionInfo::from_fixture(&path);
        for l in parse_file(&path).unwrap() {
            app.feed(l);
        }
        app.state.session.ended_at_ms = app.state.last_line_at_ms;
        app.state.team = crate::load::load_team(&path, &app.state);
        app
    }

    #[test]
    fn the_team_group_with_a_hook_idle_member() {
        // A minute and a half after the priced copy's last line: inside
        // `IDLE_MS`, so only the `TeammateIdle` hook (half a minute after
        // that line) can say it is idle, and for exactly one minute.
        let mut app = fixture_app_d();
        let last = app.state.team.as_ref().unwrap().members["diff-pane-research-2"]
            .last_line_at
            .unwrap();
        app.state.clock_override = true;
        app.state.now_ms = last + 90_000;
        let before = render_to_string(&app, 120, 30);
        assert!(!before.contains("idle 1:00"), "{before}");
        app.state.apply_hook(&crate::hooks::HookEvent {
            at: last + 30_000,
            event: "TeammateIdle".into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload: serde_json::json!({"teammate_name": "diff-pane-research-2", "team_name": "session-afd065d3"}),
        });
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("idle 1:00"), "{out}");
        // Idle for a minute is a word, not yet waste.
        assert!(!out.contains("wasted"), "{out}");
        insta::assert_snapshot!("agents_d_hook_idle_120x30", out);
    }

    #[test]
    fn the_team_group_on_fixture_d() {
        let mut app = fixture_app_d();
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        insta::assert_snapshot!("agents_d_120x30", render_to_string(&app, 120, 30));
        insta::assert_snapshot!("agents_d_56x20", render_to_string(&app, 56, 20));
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("Agents ─ 0 · 0 running · —"), "{out}");
        assert!(out.contains("no subagents yet"), "{out}");
        // The group row: three members, one active (the config's
        // `isActive`), the sum marked once, one transcript missing.
        assert!(
            out.contains(" team 3 · 1 active · ≈$0.48 · 2 of 3 read"),
            "{out}"
        );
        assert!(
            out.contains("   name     model    time   ctx    tok      $ turns"),
            "{out}"
        );
        // Sorted by spend: the exact one (ended, Claude Code's number) first.
        let ended = out.lines().find(|l| l.contains("○ diff-pa")).unwrap();
        assert!(ended.contains("haiku"), "{ended}");
        assert!(
            ended.contains("  0.31 ") && ended.contains(" 0/1 ended"),
            "{ended}"
        );
        assert!(!ended.contains("≈"), "its cost-state is exact: {ended}");
        let priced = out.lines().find(|l| l.contains("● diff-pa")).unwrap();
        assert!(priced.contains(" ≈0.17 "), "priced while it runs: {priced}");
        let missing = out.lines().find(|l| l.contains("— diff-pa")).unwrap();
        assert!(missing.contains("no transcript"), "{missing}");
        // Every row fits the pane's width.
        for l in out.lines().filter(|l| l.contains("diff-pa")) {
            let past: String = l
                .chars()
                .skip(1 + WIDTH)
                .take_while(|c| *c != '│')
                .collect();
            assert!(past.trim().is_empty(), "{l}");
        }
        // Enter on the group row folds the members away, and back.
        let list = entries(&app.state, &app.state.agents_ui);
        assert_eq!(list.len(), 5, "group, columns, three members");
        assert!(matches!(list[0], Entry::TeamGroup(_)));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.state.agents_ui.team_collapsed);
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains(" ▸ 3 · 1 active"), "{out}");
        assert!(!out.contains("no transcript"), "{out}");
        assert_eq!(entries(&app.state, &app.state.agents_ui).len(), 1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.state.agents_ui.team_collapsed);
        // Sort by started: the real teammate joined first.
        app.handle_key(key('s'));
        app.handle_key(key('s'));
        app.handle_key(key('s'));
        assert_eq!(app.state.agents_ui.sort, Sort::Started);
        let list = entries(&app.state, &app.state.agents_ui);
        let names: Vec<&str> = list
            .iter()
            .filter_map(|e| match e {
                Entry::Teammate(r) => Some(r.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            [
                "diff-pane-research-2",
                "diff-pane-research",
                "diff-pane-research-3"
            ]
        );
    }

    #[test]
    fn a_gone_teammate_after_the_directory_went() {
        // The transcripts alone, read long after: no ledger, no config, no
        // recent line — the still-running copy is `gone`.
        let mut app = fixture_app_d();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl");
        let lead = crate::load::team_lead(&path, &app.state);
        let layout = crate::team::Layout {
            config: None,
            scan_dirs: vec![path.with_extension("").join("teammates")],
            watch: None,
        };
        app.state.clock_override = true;
        app.state.now_ms = app.state.last_line_at_ms.unwrap() + 3_600_000;
        app.state.team = crate::team::load(
            &lead,
            &layout,
            &app.state.tools.agent_spawns,
            None,
            &Pricing::bundled(),
            app.state.now_ms,
        );
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let out = render_to_string(&app, 120, 30);
        assert!(
            out.contains(" team 3 · 0 active · ≈$0.48 · 2 of 3 read"),
            "{out}"
        );
        let gone = out.lines().find(|l| l.contains(" gone")).unwrap();
        assert!(
            gone.contains("○ diff-pa") && gone.contains("≈0.17"),
            "{gone}"
        );
        assert!(out.contains("no transcript"), "{out}");
    }

    #[test]
    fn panel_6_itself_is_unchanged_but_the_fork_arrow() {
        let app = fixture_app("session-c");
        let mut app = app;
        app.state.open = Some(6);
        app.handle_key(key('e'));
        let out = render_to_string(&app, 80, 30);
        assert!(out.contains("✓ fork"), "{out}");
        assert!(out.contains("↰62k"), "{out}");
        assert!(
            !out.contains("wasted"),
            "the inline list has no dollars: {out}"
        );
    }

    #[test]
    fn enter_opens_the_detail_and_esc_returns_to_the_list() {
        let mut s = crate::workflow_runs::test_support::state_with_run();
        s.agents_ui.selected = entries(&s, &s.agents_ui)
            .iter()
            .position(|e| matches!(e, Entry::Group(_)))
            .unwrap();
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        assert_eq!(handle_key(k(KeyCode::Enter), &mut s), Handled::Yes);
        assert!(s.agents_ui.detail.is_some());
        assert_eq!(handle_key(k(KeyCode::Esc), &mut s), Handled::Yes);
        assert!(s.agents_ui.detail.is_none());
    }

    fn workflow_app() -> App {
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state = crate::workflow_runs::test_support::state_with_run();
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        app.state.agents_ui.selected = entries(&app.state, &app.state.agents_ui)
            .iter()
            .position(|e| matches!(e, Entry::Group(_)))
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app
    }

    /// Fixture W (a real workflow run, fixtures/README.md) with its
    /// journal, agents and run record, the agents view open.
    fn fixture_app_w() -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-w.jsonl");
        let mut app = fixture_app("session-w");
        let dir = path.with_extension("");
        app.state.workflow_journals = crate::agents::workflow_journals(&dir.join("subagents"));
        app.state.workflow_records =
            crate::workflow_runs::read_records(&dir, &app.state.workflow_journals, &[]);
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(OWNER));
        app
    }

    #[test]
    fn the_run_on_fixture_w() {
        let mut app = fixture_app_w();
        insta::assert_snapshot!("agents_w_120x30", render_to_string(&app, 120, 30));
        app.state.agents_ui.selected = entries(&app.state, &app.state.agents_ui)
            .iter()
            .position(|e| matches!(e, Entry::Group(_)))
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.state.agents_ui.detail.is_some());
        insta::assert_snapshot!("agents_w_detail_120x30", render_to_string(&app, 120, 30));
        insta::assert_snapshot!("agents_w_detail_56x20", render_to_string(&app, 56, 20));
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("→ sweep-4.js:144 parallel()"), "{out}");
    }

    #[test]
    fn the_run_detail_draws_the_shared_rows_then_its_members() {
        let app = workflow_app();
        insta::assert_snapshot!(
            "agents_workflow_detail_120x30",
            render_to_string(&app, 120, 30)
        );
        insta::assert_snapshot!(
            "agents_workflow_detail_56x20",
            render_to_string(&app, 56, 20)
        );
        let rows = agent_ledger::rows(&app.state, Sort::Spend, false);
        let g = agent_ledger::workflow_groups(&app.state, &rows).remove(0);
        for (w, width) in [(120, DETAIL_WIDE), (56, DETAIL_NARROW)] {
            let out = render_to_string(&app, w, 30);
            for row in detail_lines(&g, width) {
                assert!(
                    out.lines().any(|l| l.starts_with(&format!("│{row}"))),
                    "{row:?} verbatim at {w}: {out}"
                );
            }
        }
    }

    #[test]
    fn o_copies_the_pointer_and_the_next_key_clears_the_line() {
        let mut app = workflow_app();
        app.handle_key(key('o'));
        assert_eq!(
            COPIED.with(|c| c.borrow().clone()).as_deref(),
            Some("/p/.claude/workflows/sweep.js:6")
        );
        assert_eq!(
            app.state.agents_ui.status.as_deref(),
            Some("copied /p/.claude/workflows/sweep.js:6")
        );
        let out = render_to_string(&app, 120, 30);
        assert!(
            out.contains("copied /p/.claude/workflows/sweep.js:6"),
            "{out}"
        );
        app.handle_key(key('j'));
        assert!(app.state.agents_ui.status.is_none());
        assert_eq!(app.state.overlay, Some(OWNER));
        // Without a run record there is no pointer to copy.
        app.state.workflow_records.clear();
        COPIED.with(|c| *c.borrow_mut() = None);
        app.handle_key(key('o'));
        assert_eq!(
            app.state.agents_ui.status.as_deref(),
            Some("no pointer for this run")
        );
        assert_eq!(COPIED.with(|c| c.borrow().clone()), None);
    }

    #[test]
    fn a_long_copied_path_keeps_its_line_number() {
        let s = format!("copied /{}/sweep.js:144", "d".repeat(80));
        let fit = status_fit(&s, 40);
        assert_eq!(fit.chars().count(), 40, "{fit}");
        assert!(
            fit.starts_with("copied …") && fit.ends_with("sweep.js:144"),
            "{fit}"
        );
        assert_eq!(
            status_fit("no pointer for this run", 40),
            "no pointer for this run"
        );
    }

    #[test]
    fn only_the_failed_count_of_a_group_row_is_crit() {
        let theme = crate::theme::Theme::default();
        let spans = group_spans(
            " ✗ wf_t        sweep        ✗2  ≈$0.40  5 launched".into(),
            2,
            &theme,
        );
        let crit: Vec<&str> = spans
            .iter()
            .filter(|s| s.style == theme.crit())
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(crit, ["✗2"]);
        let spans = group_spans(" ✓ wf_t  1 launched".into(), 0, &theme);
        assert!(spans.iter().all(|s| s.style == theme.dim()));
    }
}
