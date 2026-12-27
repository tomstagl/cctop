//! Events: the page of when trouble began and what is still open (#92), and
//! behind `e` the newest-last log, with a full-height searchable view.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::events::{Event, Kind};
use crate::ui::fmt;
use crate::ui::panel::{Handled, Panel, PanelId};
use crate::ui::state::State;

pub struct Events;

fn kind_style(t: &crate::theme::Theme, k: Kind) -> Style {
    match k {
        Kind::Tool => t.ok(),
        Kind::Hook | Kind::Agent => t.accent(),
        Kind::Perm | Kind::Note | Kind::Compact | Kind::Away | Kind::Cost => t.warn(),
        Kind::Api => t.crit(),
        Kind::Coach => t.accent(),
    }
}

fn clock(at: i64) -> String {
    let s = at.div_euclid(1000).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

fn line_for(
    t: &crate::theme::Theme,
    e: &Event,
    width: usize,
    highlight: Option<&str>,
) -> Line<'static> {
    let dim = t.dim();
    let text = fmt::clip(&e.text, width.saturating_sub(17));
    let mut spans = vec![
        Span::styled(format!(" {} ", clock(e.at)), dim),
        Span::styled(format!("{:<7}", e.kind.label()), kind_style(t, e.kind)),
    ];
    match highlight.and_then(|h| found(&text, h)) {
        Some(at) => {
            spans.push(Span::raw(text[..at.start].to_string()));
            spans.push(Span::styled(
                text[at.clone()].to_string(),
                Style::default().add_modifier(Modifier::REVERSED),
            ));
            spans.push(Span::raw(text[at.end..].to_string()));
        }
        None => spans.push(Span::raw(text)),
    }
    Line::from(spans)
}

/// Where `text` holds `what`, whatever the case. Letter by letter: a letter in
/// lower case can be longer than itself (`İ`), so a place in the lower case
/// text is none in `text`.
fn found(text: &str, what: &str) -> Option<std::ops::Range<usize>> {
    let what: String = what.chars().flat_map(char::to_lowercase).collect();
    if what.is_empty() {
        return None;
    }
    text.char_indices().find_map(|(from, _)| {
        let mut lower = String::new();
        for (i, c) in text[from..].char_indices() {
            lower.extend(c.to_lowercase());
            if lower.len() >= what.len() {
                return lower
                    .starts_with(&what)
                    .then_some(from..from + i + c.len_utf8());
            }
        }
        None
    })
}

/// The log is on the screen, in the panel or full screen.
fn is_log(state: &State) -> bool {
    state.events_ui.log || state.overlay == Some(Events.id())
}

impl Panel for Events {
    fn id(&self) -> PanelId {
        8
    }
    fn title(&self) -> String {
        "Events".into()
    }
    fn summary(&self, state: &State) -> Option<String> {
        let ui = &state.events_ui;
        match ui.search.as_ref().filter(|_| is_log(state)) {
            Some(q) => Some(format!("/{q}{}", if ui.editing { "▏" } else { "" })),
            None => Some(format!("{}", state.events.len())),
        }
    }
    fn captures_input(&self, state: &State) -> bool {
        is_log(state) && (state.events_ui.editing || state.events_ui.search.is_some())
    }

    fn handle_key(&mut self, key: KeyEvent, state: &mut State) -> Handled {
        let total = state.events.len();
        let in_overlay = state.overlay == Some(self.id());
        let is_log = is_log(state);
        let ui = &mut state.events_ui;
        if !is_log {
            match key.code {
                KeyCode::Enter if total > 0 => {
                    state.overlay = Some(self.id());
                    ui.scroll = None;
                }
                KeyCode::Char('e') if total > 0 => ui.log = true,
                KeyCode::Char('j') | KeyCode::Down if ui.top_max.get() > 0 => {
                    ui.top = (ui.top + 1).min(ui.top_max.get())
                }
                KeyCode::Char('k') | KeyCode::Up if ui.top_max.get() > 0 => {
                    ui.top = ui.top.min(ui.top_max.get()).saturating_sub(1)
                }
                _ => return Handled::No,
            }
            return Handled::Yes;
        }
        if ui.editing {
            match key.code {
                KeyCode::Esc => {
                    ui.editing = false;
                    ui.search = None;
                }
                KeyCode::Enter => {
                    ui.editing = false;
                    ui.jump_to_match(&state.events, true);
                }
                KeyCode::Backspace => {
                    if let Some(q) = ui.search.as_mut() {
                        q.pop();
                    }
                }
                KeyCode::Char(c) => ui.search.get_or_insert_with(String::new).push(c),
                _ => {}
            }
            return Handled::Yes;
        }
        match key.code {
            KeyCode::Enter if !in_overlay => {
                state.overlay = Some(self.id());
                state.events_ui.scroll = None;
            }
            KeyCode::Char('/') => {
                ui.editing = true;
                ui.search.get_or_insert_with(String::new);
            }
            KeyCode::Char('n') if ui.search.is_some() => ui.jump_to_match(&state.events, true),
            KeyCode::Char('N') if ui.search.is_some() => ui.jump_to_match(&state.events, false),
            KeyCode::Esc if ui.search.is_some() => ui.search = None,
            KeyCode::Esc | KeyCode::Char('e') if !in_overlay => ui.log = false,
            KeyCode::Char('j') | KeyCode::Down => {
                let cur = ui.scroll.unwrap_or(total.saturating_sub(1));
                ui.scroll = Some((cur + 1).min(total.saturating_sub(1)));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                let cur = ui.scroll.unwrap_or(total.saturating_sub(1));
                ui.scroll = Some(cur.saturating_sub(1));
            }
            KeyCode::Char('G') => ui.scroll = None,
            KeyCode::Char('g') => ui.scroll = Some(0),
            _ => return Handled::No,
        }
        Handled::Yes
    }

    fn render(&self, frame: &mut Frame, inner: Rect, state: &State) {
        let (ui, n) = (&state.events_ui, inner.height as usize);
        if !ui.log {
            let page = crate::events_page::page(state);
            let (rows, max) =
                crate::ui::events_page::page_rows_at(&state.theme, &page, inner.width, n, ui.top);
            ui.top_max.set(max);
            frame.render_widget(Paragraph::new(rows), inner);
            return;
        }
        let lines: Vec<Line> = state
            .events
            .tail(n)
            .into_iter()
            .map(|e| line_for(&state.theme, e, inner.width as usize, None))
            .collect();
        frame.render_widget(Paragraph::new(lines), inner);
    }

    fn has_overlay(&self) -> bool {
        true
    }

    fn render_overlay(&self, frame: &mut Frame, area: Rect, state: &State) {
        let ui = &state.events_ui;
        let total = state.events.len();
        let title = match &ui.search {
            Some(q) => format!(
                " Events {total} — /{q}{}  (n next, N prev, Esc) ",
                if ui.editing { "▏" } else { "" }
            ),
            None => format!(" Events {total}  (j/k scroll, / search, Esc back) "),
        };
        let block = Block::default().borders(Borders::ALL).title(title);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = inner.height as usize;
        // `scroll` is the index of the bottom-most visible event; None = follow.
        let bottom = ui.scroll.unwrap_or(total.saturating_sub(1));
        let start = (bottom + 1).saturating_sub(rows);
        let lines: Vec<Line> = state
            .events
            .iter()
            .skip(start)
            .take(rows)
            .map(|e| line_for(&state.theme, e, inner.width as usize, ui.search.as_deref()))
            .collect();
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{render_to_string, App};
    use crate::metrics::Pricing;
    use crate::transcript::parse_file;
    use crate::ui::state::{SessionInfo, State};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    #[test]
    fn a_search_finds_letters_whose_lower_case_is_longer() {
        let at = |text: &str, what: &str| super::found(text, what).map(|r| text[r].to_string());
        assert_eq!(at("run İab", "ab").as_deref(), Some("ab"));
        assert_eq!(at("run İ", "i\u{307}").as_deref(), Some("İ"));
        assert_eq!(at("Cargo TEST", "test").as_deref(), Some("TEST"));
        assert_eq!(at("ΟΔΟΣ", "ΟΔΟΣ").as_deref(), Some("ΟΔΟΣ"));
        assert_eq!(at("größe", "ÖSS"), None);
        assert_eq!(at("abc", ""), None);
        assert_eq!(at("", "a"), None);
    }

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
        app
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn events_panel_on_fixture() {
        let mut app = fixture_app();
        app.state.open = Some(8);
        app.handle_key(key('e'));
        let out = render_to_string(&app, 60, 51);
        assert!(out.contains("8 Events ─ "), "{out}");
        // Newest at the bottom: the fixture's last line is the cost-state.
        let last = out.lines().rev().find(|l| l.contains("│ 10:")).unwrap();
        assert!(last.contains("api    cost-state $9.90"), "{out}");
        assert!(out.contains("tool   mcp:claude-in-chrome ✓"), "{out}");
        // Older kinds exist in the log even if scrolled out of the panel.
        assert!(app
            .state
            .events
            .iter()
            .any(|e| e.text.starts_with("Stop hooks 1 ran")));
        assert!(app
            .state
            .events
            .iter()
            .any(|e| e.text.starts_with("turn done in")));
    }

    #[test]
    fn overlay_scroll_and_search() {
        let mut app = fixture_app();
        app.state.open = Some(8);
        app.handle_key(key('e'));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(8));
        let out = render_to_string(&app, 80, 24);
        assert!(
            out.contains("Events ") && out.contains("j/k scroll"),
            "{out}"
        );
        // Search for the failing Bash calls.
        app.handle_key(key('/'));
        for c in "✗ error".chars() {
            app.handle_key(key(c));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let out = render_to_string(&app, 80, 24);
        assert!(out.contains("/✗ error"), "{out}");
        assert!(out.contains("Bash ✗ error"), "{out}");
        let first = app.state.events_ui.scroll;
        app.handle_key(key('n'));
        assert_ne!(
            app.state.events_ui.scroll, first,
            "n moves to the next match"
        );
        app.handle_key(key('g'));
        assert_eq!(app.state.events_ui.scroll, Some(0));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.events_ui.search, None);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, None);
    }
}
