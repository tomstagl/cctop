//! Advisor: the page of what the best tip saves (#93), and behind `e` every tip
//! with its evidence, the coach's slot occupant first. `x` snoozes a rule for
//! five human turns (the third time for the session), `X` for the session: the
//! page's tip, or the one marked in the list. `Enter` opens the list full
//! screen and marks the occupant as being acted on.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::advisor_page::{page, Tips};
use crate::ui::advisor_page::{list_rows, list_rows_at, page_rows_at};
use crate::ui::panel::{Handled, Panel, PanelId};
use crate::ui::state::State;

pub struct AdvisorPanel;

/// The tips there are to show: none with the coach off.
fn count(state: &State) -> usize {
    match state.advice_view.is_off {
        true => 0,
        false => state.advice.len(),
    }
}

/// Every tip is on the screen, in the panel or full screen.
fn is_list(state: &State) -> bool {
    let is_open = state.advisor_ui.list || state.overlay == Some(AdvisorPanel.id());
    is_open && count(state) > 0
}

impl Panel for AdvisorPanel {
    fn id(&self) -> PanelId {
        9
    }
    fn title(&self) -> String {
        "Advisor".into()
    }
    fn summary(&self, state: &State) -> Option<String> {
        let n = count(state);
        let snoozed = state.advice_view.snoozed.len();
        let tail = if snoozed > 0 {
            format!(" · {snoozed} snoozed")
        } else {
            String::new()
        };
        Some(if n == 0 {
            format!("nothing to fix{tail}")
        } else {
            format!("{} of {n}{tail}", state.advice_index.min(n - 1) + 1)
        })
    }

    fn handle_key(&mut self, key: KeyEvent, state: &mut State) -> Handled {
        let n = count(state);
        let in_overlay = state.overlay == Some(self.id());
        let is_list = is_list(state);
        let ui = &mut state.advisor_ui;
        match key.code {
            KeyCode::Char('n') if is_list => {
                state.advice_index = (state.advice_index + 1) % n;
                ui.jump.set(true);
            }
            KeyCode::Char('N') if is_list => {
                state.advice_index = (state.advice_index + n - 1) % n;
                ui.jump.set(true);
            }
            KeyCode::Esc | KeyCode::Char('e') if is_list && !in_overlay => {
                *ui = Default::default();
                state.advice_index = 0;
            }
            KeyCode::Esc if in_overlay => {
                state.overlay = None;
                if !ui.list {
                    // Back to the page, which is about the first tip.
                    *ui = Default::default();
                    state.advice_index = 0;
                }
            }
            KeyCode::Char('e') if n > 0 && !in_overlay => {
                *ui = Default::default();
                ui.list = true;
            }
            KeyCode::Char('j') | KeyCode::Down if ui.top_max.get() > 0 => {
                ui.top.set((ui.top.get() + 1).min(ui.top_max.get()))
            }
            KeyCode::Char('k') | KeyCode::Up if ui.top_max.get() > 0 => {
                let top = ui.top.get().min(ui.top_max.get());
                ui.top.set(top.saturating_sub(1))
            }
            KeyCode::Char(c @ ('x' | 'X')) if n > 0 => {
                let i = state.advice_index.min(n - 1);
                let rule = state.advice[i].rule;
                state.advice_snoozed.push((rule, c == 'X'));
                state.advice.remove(i);
                state.advice_index = 0;
                ui.top.set(0);
                if n == 1 {
                    // Nothing is left to list.
                    ui.list = false;
                    state.overlay = None;
                }
                state.set_toast(if c == 'X' {
                    format!("{rule} snoozed for the session")
                } else {
                    format!("{rule} snoozed for 5 turns")
                });
            }
            // Not the nudge that a page without a tip does not show.
            KeyCode::Enter if n == 0 => {}
            KeyCode::Enter if state.overlay.is_none() => {
                if state.advice_index == 0 && state.advice_view.has_occupant {
                    state.advice_acting = true;
                }
                ui.top.set(0);
                ui.jump.set(true);
                state.overlay = Some(self.id());
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }

    fn render(&self, frame: &mut Frame, inner: Rect, state: &State) {
        if is_list(state) {
            return render_list(frame, inner, state);
        }
        let ui = &state.advisor_ui;
        let page = page(state, &Tips::of_state(state));
        let height = inner.height as usize;
        let (rows, max) = page_rows_at(&state.theme, &page, inner.width, height, ui.top.get());
        ui.top_max.set(max);
        frame.render_widget(Paragraph::new(rows), inner);
    }

    fn has_overlay(&self) -> bool {
        true
    }

    fn render_overlay(&self, frame: &mut Frame, area: Rect, state: &State) {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Every tip  (n next, x snooze, j/k scroll, Esc back) ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        render_list(frame, inner, state);
    }
}

fn render_list(frame: &mut Frame, inner: Rect, state: &State) {
    let ui = &state.advisor_ui;
    let page = page(state, &Tips::of_state(state));
    let (t, at) = (&state.theme, state.advice_index);
    if ui.jump.take() {
        let starts = list_rows(t, &page, inner.width, None).1;
        ui.top.set(starts.get(at).copied().unwrap_or(0));
    }
    let height = inner.height as usize;
    let (rows, max) = list_rows_at(t, &page, inner.width, height, ui.top.get(), at);
    ui.top_max.set(max);
    frame.render_widget(Paragraph::new(rows), inner);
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
        app.tick();
        app
    }

    #[test]
    fn advisor_panel_on_fixture_cycles_dismisses_and_explains() {
        let mut app = fixture_app();
        app.state.open = Some(9);
        let out = render_to_string(&app, 60, 60);
        // The fixture has a 214-call chrome session: A03 (runaway result) or A05 may fire.
        assert!(out.contains("9 Advisor ─ "), "{out}");
        assert!(out.contains("◆ Run the tests now"), "{out}");
        assert!(out.contains("e every tip"), "{out}");
        let n = app.state.advice.len();
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        let out = render_to_string(&app, 60, 60);
        assert!(out.contains("▸ "), "{out}");
        assert!(out.contains("n next"), "{out}");
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(app.state.advice_index, 1 % n);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(9));
        let out = render_to_string(&app, 80, 24);
        let tip = &app.state.advice[1];
        assert!(out.contains(&format!("▸ {}", tip.tip)), "{out}");
        assert!(out.contains("· ctx 396k → ≈$"), "{out}");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        let rule = app.state.advice[app.state.advice_index].rule;
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(app.state.advice.len(), n - 1);
        assert_eq!(app.state.advice_snoozed, vec![(rule, false)]);
        app.tick();
        assert!(
            app.state.advice.iter().all(|a| a.rule != rule),
            "snoozed rule stays out after re-evaluation"
        );
        assert_eq!(app.state.advice_view.snoozed.len(), 1);
        assert!(
            app.state.advice_view.snoozed[0].1.is_some(),
            "five turns, not the session"
        );
        assert!(
            app.state
                .events
                .iter()
                .any(|e| e.kind == crate::events::Kind::Coach && e.text.contains("snoozed")),
            "the snooze is an Events row"
        );
        assert!(render_to_string(&app, 60, 60).contains("1 snoozed"));
    }
}
