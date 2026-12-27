//! Full-height turn ledger overlay, opened from the Context or Tokens panel.

use crate::cells::Cells;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::ledger::{self, Sort};
use crate::ui::fmt;
use crate::ui::panel::Handled;
use crate::ui::State;

/// The panel id that owns the ledger overlay (Context).
pub const OWNER: u8 = 1;

#[derive(Debug, Clone, Default)]
pub struct LedgerUi {
    pub sort: Sort,
    pub ascending: bool,
    pub selected: usize,
    /// Showing the selected turn's tool calls.
    pub detail: bool,
}

pub fn open(state: &mut State) {
    state.overlay = Some(OWNER);
    state.ledger_ui.detail = false;
}

/// Keys while the ledger is open. `Handled::No` on Esc closes it (App).
pub fn handle_key(key: KeyEvent, state: &mut State) -> Handled {
    let n = state.agg.turns.len();
    let ui = &mut state.ledger_ui;
    match key.code {
        KeyCode::Esc if ui.detail => ui.detail = false,
        KeyCode::Enter if !ui.detail && n > 0 => ui.detail = true,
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

fn clock(ms: Option<i64>) -> String {
    match ms {
        Some(at) => {
            let s = at.div_euclid(1000).rem_euclid(86_400);
            format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
        }
        None => "—".into(),
    }
}

pub fn render(frame: &mut Frame, area: Rect, state: &State) {
    let ui = &state.ledger_ui;
    let rows = ledger::sorted(state, ui.sort, ui.ascending);
    if ui.detail {
        return render_detail(frame, area, state, rows.get(ui.selected).map(|r| r.turn));
    }
    let dim = state.theme.dim();
    let title = format!(
        " Turn ledger — {} turns · ↕{}{}  (s/S sort, j/k, Enter calls, Esc back) ",
        rows.len(),
        ui.sort.label(),
        if ui.ascending { "↑" } else { "↓" }
    );
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // A DROP column (thinking blocks Claude Code dropped) only once a turn has one.
    let show_drop = rows.iter().any(|r| r.thinking_dropped > 0);
    let drop_col = |text: String| {
        if show_drop {
            format!("{text:>4} ")
        } else {
            String::new()
        }
    };
    let mut lines = vec![Line::from(Span::styled(
        format!(
            " {:>3} {:<8} {:>6} {:>4} {:>7} {:>7} {:>6} {:>6} {:>6} {:>7} {}{:<6} {:<8} {}",
            "#",
            "START",
            "DUR",
            "API",
            "READ",
            "WRITE",
            "FRESH",
            "OUT",
            "THINK",
            "COST",
            drop_col("DROP".into()),
            "EFFORT",
            "MODEL",
            "TOOLS"
        ),
        dim,
    ))];
    let body = inner.height.saturating_sub(1) as usize;
    let first = ui.selected.saturating_sub(body.saturating_sub(1));
    for (i, r) in rows.iter().enumerate().skip(first).take(body) {
        let model = r.model.trim_start_matches("claude-").to_string();
        let mut line = Line::from(format!(
            " {:>2}{} {:<8} {:>6} {:>4} {:>7} {:>7} {:>6} {:>6} {:>6} {:>7} {}{:<6} {:<8} {}",
            r.turn,
            if r.compaction { "C" } else { " " },
            clock(r.started_at_ms),
            r.duration_ms
                .map(fmt::duration_ms)
                .unwrap_or_else(|| "—".into()),
            r.api_calls,
            fmt::tokens(r.usage.cache_read),
            fmt::tokens(r.usage.cache_write()),
            fmt::tokens(r.usage.input),
            fmt::tokens(r.usage.output),
            fmt::tokens(r.usage.thinking),
            r.cost_usd.map(fmt::usd).unwrap_or_else(|| "—".into()),
            drop_col(if r.thinking_dropped > 0 {
                r.thinking_dropped.to_string()
            } else {
                String::new()
            }),
            fmt::clip(&r.effort, 6),
            fmt::clip(&model, 8),
            r.tools
        ));
        if i == ui.selected {
            line = line.style(Style::default().add_modifier(Modifier::REVERSED));
        }
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_detail(frame: &mut Frame, area: Rect, state: &State, turn: Option<usize>) {
    let Some(turn) = turn else { return };
    let calls = ledger::calls_of(state, turn);
    let block = Block::default().borders(Borders::ALL).title(format!(
        " Turn {turn} — {} tool calls  (Esc back) ",
        calls.len()
    ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let dim = state.theme.dim();
    let mut lines = Vec::new();
    // The turn's own row of facts, above its calls.
    if let Some(r) = ledger::rows(state).into_iter().find(|r| r.turn == turn) {
        let mut facts = vec![
            (if r.human { "human" } else { "machine" }).to_string(),
            format!("prompt {} chars", r.prompt_chars),
            format!("{} calls · {} errors", r.tool_calls, r.tool_errors),
            format!("harness {}", fmt::tokens(r.harness_tokens)),
        ];
        if !r.phase_mix.is_empty() {
            facts.push(r.phase_mix.clone());
        }
        if let Some(m) = &r.miss_cause {
            facts.push(format!("cache miss: {m}"));
        }
        if let (Some(c), Some(at)) = (r.cost_usd, r.cost_at_100k_usd) {
            facts.push(format!("{} ({} at 100k)", fmt::usd(c), fmt::usd(at)));
        }
        if r.thinking_dropped > 0 {
            facts.push(format!("thinking dropped {} blocks", r.thinking_dropped));
        }
        if r.steers > 0 {
            facts.push(format!("steers {}", r.steers));
        }
        if r.interrupted {
            facts.push("interrupted".into());
        }
        if r.api_errors > 0 {
            facts.push(format!("api errors {}", r.api_errors));
        }
        lines.push(Line::from(Span::styled(
            format!(
                " {}",
                fmt::clip(&facts.join(" · "), inner.width.saturating_sub(2) as usize)
            ),
            dim,
        )));
    }
    lines.push(Line::from(Span::styled(
        format!(
            " {:<16} {:<34} {:>8} {:>10}  ERR",
            "TOOL", "INPUT", "DUR", "TOKENS→CTX"
        ),
        dim,
    )));
    for c in calls.iter().take(inner.height.saturating_sub(2) as usize) {
        let dur = c
            .duration_ms
            .map(|d| {
                format!(
                    "{}{}",
                    fmt::short_ms(d),
                    if c.approx_duration { "≈" } else { "" }
                )
            })
            .unwrap_or_else(|| "▶".into());
        let mut line = Line::from(format!(
            " {} {} {:>8} {:>10}  {}",
            c.name.clip_cells(16).pad_cells(16),
            c.input_summary.clip_cells(34).pad_cells(34),
            dur,
            fmt::tokens(c.result_tokens_est),
            if c.is_error { "✗" } else { "" }
        ));
        if c.is_error {
            line = line.style(state.theme.crit());
        }
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use crate::app::{render_to_string, App};
    use crate::metrics::Pricing;
    use crate::transcript::parse_file;
    use crate::ui::state::{SessionInfo, State};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    fn fixture_app() -> App {
        fixture_app_of("session-a")
    }

    fn fixture_app_of(name: &str) -> App {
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
        app
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn the_ledger_shows_a_drop_column_only_when_a_turn_has_a_drop() {
        let mut app = fixture_app_of("session-t");
        app.state.open = Some(1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let out = render_to_string(&app, 140, 60);
        let head = out.lines().find(|l| l.contains("START")).expect("header");
        assert!(head.contains("DROP"), "{head}");
        let row = out
            .lines()
            .find(|l| l.contains("thinking dropped 10") || is_drop_row(l, head))
            .expect("a row carrying the drop count");
        assert!(row.contains(" 10 "), "{row}");
        // A transcript without a drop has no column.
        let mut app = fixture_app();
        app.state.open = Some(1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!render_to_string(&app, 140, 60).contains("DROP"));
    }

    /// A ledger row whose DROP cell (aligned under the header's) is `10`.
    fn is_drop_row(line: &str, head: &str) -> bool {
        let col = head.find("DROP").unwrap();
        line.get(col..col + 4).is_some_and(|c| c.trim() == "10")
    }

    #[test]
    fn enter_on_context_or_tokens_opens_ledger_with_fixture_rows() {
        for panel in [1u8, 2] {
            let mut app = fixture_app();
            app.state.open = Some(panel);
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert_eq!(app.state.overlay, Some(1), "panel {panel}");
            let out = render_to_string(&app, 120, 30);
            assert!(out.contains("Turn ledger — 14 turns"), "{out}");
            assert!(out.contains("START"), "{out}");
            // Turn 3: 95.8 s, 8 API calls, medium effort, sonnet.
            let t3 = out
                .lines()
                .find(|l| l.contains("  3  "))
                .expect("turn 3 row");
            assert!(t3.contains("1:35"), "{t3}");
            assert!(t3.contains("   8 "), "{t3}");
            assert!(t3.contains("medium"), "{t3}");
            assert!(t3.contains("sonnet-5"), "{t3}");
            assert!(t3.contains("×"), "{t3}");
        }
    }

    #[test]
    fn sort_select_detail_and_close() {
        let mut app = fixture_app();
        app.state.open = Some(1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        // Sort by cost desc: the most expensive turn first.
        for _ in 0..7 {
            app.handle_key(key('s'));
        }
        assert_eq!(app.state.ledger_ui.sort, crate::ledger::Sort::Cost);
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("↕COST↓"), "{out}");
        // Select the top row and open its calls.
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.state.ledger_ui.detail);
        let out = render_to_string(&app, 120, 30);
        assert!(out.contains("tool calls"), "{out}");
        assert!(out.contains("TOKENS→CTX"), "{out}");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.state.ledger_ui.detail);
        assert_eq!(
            app.state.overlay,
            Some(1),
            "first Esc leaves the detail only"
        );
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, None);
    }
}
