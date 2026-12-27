//! Agents & MCP: the page of who works for you, on what and for how much
//! (#90), and behind `e` the list of the subagents, the MCP servers'
//! processes and the background tasks.

use crate::cells::Cells;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::agents::{State as AgentState, IDLE_MS};
use crate::ui::fmt;
use crate::ui::panel::{Handled, Panel, PanelId};
use crate::ui::state::State;

pub struct Agents;

impl Panel for Agents {
    fn id(&self) -> PanelId {
        6
    }
    fn title(&self) -> String {
        "Agents & MCP".into()
    }
    fn summary(&self, state: &State) -> Option<String> {
        let running = crate::agent_ledger::count_in(state, AgentState::Running);
        let mut parts = Vec::new();
        if !state.agents.is_empty() {
            let depth = state.agent_depth();
            parts.push(format!(
                "{running}/{} agents{}",
                state.agents.len(),
                if depth > 1 {
                    format!(" · depth {depth}/3")
                } else {
                    String::new()
                }
            ));
        }
        if !state.procs.mcp.is_empty() {
            parts.push(format!("{} mcp", state.procs.mcp.len()));
        }
        if !state.tasks.is_empty() {
            parts.push(format!("{} bg", state.tasks.len()));
        }
        Some(if parts.is_empty() {
            "—".into()
        } else {
            parts.join(" · ")
        })
    }

    fn handle_key(&mut self, key: KeyEvent, state: &mut State) -> Handled {
        if state.overlay == Some(self.id()) {
            return crate::ui::agents_view::handle_key(key, state);
        }
        let ui = &mut state.agents_ui;
        match key.code {
            KeyCode::Enter => crate::ui::agents_view::open(state),
            KeyCode::Char('e') => ui.list = !ui.list,
            KeyCode::Esc if ui.list => ui.list = false,
            KeyCode::Char('j') | KeyCode::Down if !ui.list && ui.top_max.get() > 0 => {
                ui.top = (ui.top + 1).min(ui.top_max.get())
            }
            KeyCode::Char('k') | KeyCode::Up if !ui.list && ui.top_max.get() > 0 => {
                ui.top = ui.top.min(ui.top_max.get()).saturating_sub(1)
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }

    fn has_overlay(&self) -> bool {
        true
    }

    fn render_overlay(&self, frame: &mut Frame, area: Rect, state: &State) {
        crate::ui::agents_view::render(frame, area, state)
    }

    fn render(&self, frame: &mut Frame, inner: Rect, state: &State) {
        let ui = &state.agents_ui;
        if !ui.list {
            let page = crate::agents_page::page(state);
            let (rows, max) = crate::ui::agents_page::page_rows_at(
                &state.theme,
                &page,
                inner.width,
                inner.height as usize,
                ui.top,
            );
            ui.top_max.set(max);
            frame.render_widget(Paragraph::new(rows), inner);
            return;
        }
        let dim = state.theme.dim();
        let accent = state.theme.accent();
        let now = state.clock_ms();
        let mut lines: Vec<Line> = Vec::new();

        // Workflow runs and their failures, the team, first.
        for j in &state.workflow_journals {
            let style = if j.failed > 0 {
                state.theme.crit()
            } else {
                dim
            };
            lines.push(Line::from(vec![
                Span::raw(format!(" wf  {} ", j.run.clip_cells(14).pad_cells(14))),
                Span::styled(
                    format!(
                        "{} launched · {} done · {} failed",
                        j.launched, j.results, j.failed
                    ),
                    style,
                ),
            ]));
        }
        if !state.teammates.is_empty() {
            let names: Vec<String> = state
                .teammates
                .iter()
                .map(|t| format!("{} ({})", t.name, fmt::clip(&t.agent_type, 12)))
                .collect();
            lines.push(Line::from(vec![
                Span::raw(format!(" team {} ", state.teammates.len())),
                Span::styled(
                    fmt::clip(&names.join(" · "), inner.width.saturating_sub(10) as usize),
                    dim,
                ),
            ]));
        }
        // Subagents, newest first (workflow agents folded into their run).
        let mut agents: Vec<_> = state
            .agents
            .values()
            .filter(|a| a.workflow.is_none() || state.workflow_journals.is_empty())
            .collect();
        agents.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        let journal = crate::agent_ledger::JournalWord::of_state(state);
        for a in agents {
            let (glyph, style) = match crate::agent_ledger::effective_state(state, &journal, a) {
                AgentState::Running => ("◐", accent),
                AgentState::Done => ("✓", state.theme.ok()),
                AgentState::Failed => ("✗", state.theme.crit()),
            };
            let end = state.call_end_of(a).map_or(now, |(_, end)| end);
            let elapsed = a.elapsed_ms(end).map(fmt::duration_ms).unwrap_or_default();
            let model = fmt::model_family(&a.model);
            // A fork's inherited context: the cache read of its first own
            // call (`fork-context-ref.contextLength` is not tokens).
            let inherited = a
                .first_own_call()
                .filter(|_| a.is_fork)
                .map(|c| format!(" ↰{}", fmt::tokens(c.usage.cache_read)))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(format!(" {glyph} "), style),
                Span::raw(format!("{} ", a.agent_type.clip_cells(8).pad_cells(8))),
                Span::styled(
                    format!("{} ", a.description.clip_cells(28).pad_cells(28)),
                    dim,
                ),
                Span::raw(format!(
                    "{:>5} {:>5} {}{inherited}",
                    elapsed,
                    fmt::tokens(a.usage.total()),
                    model
                )),
            ]));
        }
        // MCP servers.
        let stats = state.tools.by_name();
        for m in &state.procs.mcp {
            let key = format!("mcp:{}", m.name);
            let (calls, p95, last) = stats
                .get(&key)
                .map(|s| (s.calls, s.p95_ms, s.last_call_at))
                .unwrap_or((0, None, None));
            let tail = match last {
                Some(at) if now - at <= IDLE_MS => match p95 {
                    Some(p) => format!("p95 {}", fmt::short_ms(p)),
                    None => String::new(),
                },
                Some(at) => format!("idle {}", state.ages().long(now - at)),
                None => {
                    let age = m
                        .started_ms
                        .map_or(m.elapsed_s as i64 * 1000, |at| now - at);
                    format!("idle {}", state.ages().long(age))
                }
            };
            let restarts = if m.restarts > 0 {
                format!(" ↻{}", m.restarts)
            } else {
                String::new()
            };
            lines.push(Line::from(vec![
                Span::raw(format!(" mcp {} ", m.name.clip_cells(12).pad_cells(12))),
                Span::styled(
                    format!(
                        "pid {:<6} {:>7}  {:>2} calls  {tail}{restarts}",
                        m.pid,
                        fmt::bytes(m.rss_bytes),
                        calls
                    ),
                    if tail.starts_with("idle") {
                        dim
                    } else {
                        Style::default()
                    },
                ),
            ]));
        }
        for name in &state.procs.mcp_missing {
            if state.mcp_exited.contains(name) || state.procs.mcp_stopped.contains(name) {
                lines.push(Line::from(Span::styled(
                    format!(" mcp {} exited", name.clip_cells(12).pad_cells(12)),
                    state.theme.crit(),
                )));
            }
        }

        // MCP servers Claude Code flagged, and the prefix rewrites ToolSearch caused.
        if !state.mcp_needs_auth.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(" ! auth ", state.theme.warn()),
                Span::raw(fmt::clip(
                    &state.mcp_needs_auth.join(", "),
                    inner.width.saturating_sub(10) as usize,
                )),
            ]));
        }
        if !state.mcp_failed.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(" ✗ mcp  ", state.theme.crit()),
                Span::raw(fmt::clip(
                    &state.mcp_failed.join(", "),
                    inner.width.saturating_sub(10) as usize,
                )),
            ]));
        }
        if !state.tools.tool_search_loads.is_empty() {
            let parts: Vec<String> = state
                .tools
                .tool_search_loads
                .iter()
                .map(|(s, n)| format!("{s} ×{n}"))
                .collect();
            lines.push(Line::from(vec![
                Span::styled(" ToolSearch loads ", dim),
                Span::raw(fmt::clip(
                    &parts.join(" · "),
                    inner.width.saturating_sub(19) as usize,
                )),
            ]));
        }

        // Background tasks.
        for t in &state.tasks {
            let elapsed = state.ages().long(now - t.started_at_ms);
            let status = t
                .status
                .as_deref()
                .map(|s| format!(" {s}"))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::raw(format!(" bg  {} ", t.kind.clip_cells(6).pad_cells(6))),
                Span::styled(
                    format!("{} ", t.description.clip_cells(28).pad_cells(28)),
                    dim,
                ),
                Span::raw(format!(
                    "{:>5}  task {}{status}",
                    elapsed,
                    fmt::clip(&t.id, 8)
                )),
            ]));
        }

        if lines.is_empty() {
            lines.push(Line::from(Span::styled(
                " no subagents, MCP servers or background tasks",
                dim,
            )));
        }
        lines.truncate(inner.height as usize);
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{render_to_string, App};
    use crate::metrics::Pricing;
    use crate::procs::{McpServer, Snapshot};
    use crate::transcript::parse_file;
    use crate::ui::state::{SessionInfo, State};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    fn fixture_app() -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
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
        app.state.agents = crate::agents::load(&path.with_extension(""));
        app
    }

    /// The panel with its list.
    fn list(app: &mut App) {
        app.state.open = Some(6);
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert!(app.state.agents_ui.list);
    }

    #[test]
    fn agents_panel_on_fixture() {
        let mut app = fixture_app();
        list(&mut app);
        let out = render_to_string(&app, 72, 70);
        assert!(out.contains("6 Agents & MCP ─ 0/1 agents"), "{out}");
        assert!(
            out.contains("✓ fork     Check whether a setup step …"),
            "{out}"
        );
        assert!(out.contains("sonnet"), "{out}");
        // The fork's inherited context is its first own call's cache read
        // (62 690), not `fork-context-ref.contextLength` (32).
        assert!(out.contains("sonnet ↰62k"), "{out}");
    }

    /// Review of #75, 4 and its fresh review, 5: an MCP server never called
    /// shows its age at the shown clock, from when it started: while the
    /// clock moves by the minute it reads whole minutes and moves with
    /// that clock, not each second ps elapsed moves, nor at each server's
    /// own phase.
    #[test]
    fn an_uncalled_mcp_servers_age_moves_with_the_shown_clock() {
        use crate::clock::tests_support::{line_ms, settled_at};
        let b = "fixtures/session-b.jsonl";
        let row = |elapsed_s: u64| {
            let mut app = fixture_app();
            app.state = settled_at(b, 738, line_ms(b, 738) + 120_000);
            assert!(app.state.ages().minutes);
            list(&mut app);
            let started = app.state.clock_ms() - 125_000;
            app.state.procs = Snapshot {
                mcp: vec![McpServer {
                    name: "quiet-server".into(),
                    pid: 9001,
                    rss_bytes: 41 << 20,
                    cpu_pct: 0.0,
                    elapsed_s,
                    restarts: 0,
                    started_ms: Some(started),
                }],
                ..Default::default()
            };
            let out = render_to_string(&app, 72, 70);
            out.lines()
                .find(|l| l.contains("quiet-server"))
                .unwrap_or_else(|| panic!("{out}"))
                .to_string()
        };
        assert!(!row(125).contains("2:05"), "{}", row(125));
        // ps sampled later, past the next minute: the shown clock has not
        // stepped, so the row reads the same.
        assert_eq!(row(125), row(185), "it moves with the shown clock");
    }

    #[test]
    fn mcp_rows_show_calls_idle_and_exit() {
        let mut app = fixture_app();
        list(&mut app);
        let now = app.state.clock_ms();
        app.state.procs = Snapshot {
            mcp: vec![
                McpServer {
                    name: "claude-in-chrome".into(),
                    pid: 8231,
                    rss_bytes: 41 << 20,
                    cpu_pct: 0.0,
                    elapsed_s: 900,
                    restarts: 0,
                    started_ms: None,
                },
                McpServer {
                    name: "playwright".into(),
                    pid: 8244,
                    rss_bytes: 188 << 20,
                    cpu_pct: 0.0,
                    elapsed_s: 720,
                    restarts: 2,
                    started_ms: None,
                },
            ],
            mcp_missing: vec!["github".into()],
            ..Default::default()
        };
        app.state.mcp_exited = vec!["github".into()];
        app.state.tasks = vec![crate::tasks::Task {
            id: "b7f3a9".into(),
            kind: "bash".into(),
            description: "cargo build --release".into(),
            started_at_ms: now - 118_000,
            status: Some("running".into()),
        }];
        let out = render_to_string(&app, 72, 70);
        assert!(
            out.contains("mcp claude-in-c… pid 8231     41 MB  214 calls  idle 9:25"),
            "{out}"
        );
        assert!(
            out.contains("mcp playwright   pid 8244    188 MB   0 calls  idle 12:00 ↻2"),
            "{out}"
        );
        assert!(out.contains("mcp github       exited"), "{out}");
        assert!(
            out.contains("bg  bash   cargo build --release         1:58  task b7f3a9 running"),
            "{out}"
        );
        // Within 5 min of the last call the row shows p95 instead of idle.
        app.state.session.ended_at_ms = app.state.tools.by_name()["mcp:claude-in-chrome"]
            .last_call_at
            .map(|t| t + 1000);
        let out = render_to_string(&app, 72, 70);
        assert!(out.contains("214 calls  p95"), "{out}");
    }
}
