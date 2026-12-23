//! Files: the page of what was read too often and what changed (#91), and
//! behind `e` every file: blast radius and wasted re-reads.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::files::FileStats;
use crate::ui::fmt;
use crate::ui::panel::{Handled, Panel, PanelId};
use crate::ui::state::{FileSort, State};

pub struct FilesPanel;

impl FilesPanel {
    /// What each file's reads and edits occupy in the window now, by path
    /// (the residency model's per-file rows).
    fn tokens_by_path(state: &State) -> std::collections::HashMap<String, u64> {
        state
            .residency()
            .files
            .into_iter()
            .map(|f| (f.path, f.tokens + f.written))
            .collect()
    }

    fn rows<'a>(
        state: &'a State,
        tokens: &std::collections::HashMap<String, u64>,
    ) -> Vec<&'a FileStats> {
        let mut v: Vec<&FileStats> = state.files.files.values().collect();
        match state.files_sort {
            FileSort::LastTouch => v.sort_by_key(|f| std::cmp::Reverse(f.last_touch_ms)),
            FileSort::Touches => v.sort_by_key(|f| std::cmp::Reverse(f.touches())),
            FileSort::Lines => v.sort_by_key(|f| {
                std::cmp::Reverse(f.lines_added.unwrap_or(0) + f.lines_removed.unwrap_or(0))
            }),
            FileSort::Name => v.sort_by(|a, b| a.path.cmp(&b.path)),
            FileSort::Tokens => {
                v.sort_by_key(|f| std::cmp::Reverse(tokens.get(&f.path).copied().unwrap_or(0)))
            }
        }
        v
    }
}

/// `path` relative to `cwd` (or with `~`), cut from the left to `width`.
pub(crate) fn short_path(path: &str, cwd: &std::path::Path, width: usize) -> String {
    let rel = std::path::Path::new(path)
        .strip_prefix(cwd)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| fmt::shorten_home(std::path::Path::new(path)));
    if rel.chars().count() <= width {
        rel
    } else {
        let tail: String = rel
            .chars()
            .rev()
            .take(width - 1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("…{tail}")
    }
}

impl Panel for FilesPanel {
    fn id(&self) -> PanelId {
        7
    }
    fn title(&self) -> String {
        "Files".into()
    }
    fn summary(&self, state: &State) -> Option<String> {
        let n = state.files.files.len();
        let (a, d) = state.files.total_lines();
        let git = state.files.files.values().any(|f| f.lines_added.is_some());
        let sort = match state.files_sort {
            _ if !state.files_ui.every => "",
            FileSort::LastTouch => "",
            FileSort::Touches => " · ↕touches",
            FileSort::Lines => " · ↕lines",
            FileSort::Name => " · ↕name",
            FileSort::Tokens => " · ↕tokens",
        };
        Some(if git {
            format!("{n} touched · +{a} −{d}{sort}")
        } else {
            format!("{n} touched{sort}")
        })
    }

    fn handle_key(&mut self, key: KeyEvent, state: &mut State) -> Handled {
        let ui = &mut state.files_ui;
        if !ui.every {
            if key.code == KeyCode::Char('e') && !state.files.files.is_empty() {
                ui.every = true;
                return Handled::Yes;
            }
            return Handled::No;
        }
        // From the row the last frame drew: a resize may have moved the end.
        let (max, at) = (ui.top_max.get(), ui.top.min(ui.top_max.get()));
        match key.code {
            KeyCode::Esc | KeyCode::Char('e') => *ui = Default::default(),
            KeyCode::Char('j') | KeyCode::Down => ui.top = (at + 1).min(max),
            KeyCode::Char('k') | KeyCode::Up => ui.top = at.saturating_sub(1),
            KeyCode::PageDown => ui.top = (at + 10).min(max),
            KeyCode::PageUp => ui.top = at.saturating_sub(10),
            KeyCode::Char('s') => {
                state.files_sort = state.files_sort.next();
                ui.top = 0;
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }

    fn render(&self, frame: &mut Frame, inner: Rect, state: &State) {
        if !state.files_ui.every {
            let page = crate::files_page::page(state);
            let rows = crate::ui::files_page::page_rows_in(
                &state.theme,
                &page,
                inner.width,
                inner.height as usize,
            );
            frame.render_widget(Paragraph::new(rows), inner);
            return;
        }
        let dim = state.theme.dim();
        let tokens = Self::tokens_by_path(state);
        let rows = Self::rows(state, &tokens);
        if rows.is_empty() {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(" no files touched yet", dim))),
                inner,
            );
            return;
        }
        let name_w = (inner.width as usize).saturating_sub(45).clamp(8, 40);
        // The commit line: what is not committed, and how long ago the last
        // commit was.
        let mut status: Vec<Span> = Vec::new();
        if let Some((a, d, n)) = state.uncommitted {
            if n > 0 {
                status.push(Span::raw(format!(
                    " uncommitted +{a} −{d} across {n} file{}",
                    if n == 1 { "" } else { "s" }
                )));
            } else {
                status.push(Span::styled(" clean", state.theme.ok()));
            }
        }
        if let Some((at, sha, edits)) = state.last_commit() {
            status.push(Span::styled(
                format!(
                    " · last commit {} {} ago / {edits} edit{} ago",
                    fmt::clip(&sha, 7),
                    state.ages().long(state.clock_ms() - at),
                    if edits == 1 { "" } else { "s" }
                ),
                dim,
            ));
        }
        let (checkpoints, bash_writes) = state.rewind_points();
        if checkpoints > 0 || bash_writes > 0 {
            status.push(Span::styled(
                format!(
                    " · rewind {checkpoints} checkpoint{}{}",
                    if checkpoints == 1 { "" } else { "s" },
                    if bash_writes > 0 {
                        format!(
                            " ({bash_writes} bash write{} not covered)",
                            if bash_writes == 1 { "" } else { "s" }
                        )
                    } else {
                        String::new()
                    }
                ),
                dim,
            ));
        }
        let status_line = (!status.is_empty()).then(|| Line::from(status));
        let take = (inner.height as usize).saturating_sub(status_line.is_some() as usize);
        let max = rows.len().saturating_sub(take);
        state.files_ui.top_max.set(max);
        let mut lines: Vec<Line> = rows
            .iter()
            .skip(state.files_ui.top.min(max))
            .take(take)
            .map(|f| {
                let mut spans = vec![Span::raw(format!(
                    " {:<w$} ",
                    short_path(&f.path, &state.session.cwd, name_w),
                    w = name_w
                ))];
                // What the file occupies in the window now (reads + edits
                // written), from the residency model; `—` when nothing of it
                // is resident (read before the last boundary, or never read).
                match tokens.get(&f.path).copied().filter(|t| *t > 0) {
                    Some(t) => spans.push(Span::raw(format!("≈{:<6} ", fmt::tokens(t)))),
                    None => spans.push(Span::styled("—       ", dim)),
                }
                let mut counts = String::new();
                if f.reads > 0 {
                    counts.push_str(&format!("R×{} ", f.reads));
                }
                if f.edits > 0 {
                    counts.push_str(&format!("E×{} ", f.edits));
                }
                if f.writes > 0 {
                    counts.push_str(&format!("W×{} ", f.writes));
                }
                spans.push(Span::raw(format!("{counts:<12}")));
                match (f.lines_added, f.lines_removed) {
                    (Some(a), Some(d)) => {
                        spans.push(Span::styled(format!("+{a:<4}"), state.theme.ok()));
                        spans.push(Span::styled(format!("−{d:<4}"), state.theme.crit()));
                    }
                    _ => spans.push(Span::styled("—         ", dim)),
                }
                if f.reread_warning() {
                    spans.push(Span::styled(" re-read ⚠", state.theme.warn()));
                }
                if f.edits_this_turn > 0 {
                    spans.push(Span::styled(
                        format!(" ×{} this turn", f.edits_this_turn),
                        dim,
                    ));
                }
                if f.stale {
                    spans.push(Span::styled(" stale", state.theme.warn()));
                } else if f.ide_edits > 0 {
                    spans.push(Span::styled(" IDE edit", dim));
                }
                if let Some(v) = f.checkpoint_version.filter(|v| *v >= 8) {
                    spans.push(Span::styled(format!(" v{v}"), state.theme.warn()));
                }
                if f.edit_reread_edit > 0 {
                    spans.push(Span::styled(
                        format!(" churn ×{}", f.edit_reread_edit),
                        state.theme.warn(),
                    ));
                }
                Line::from(spans)
            })
            .collect();
        if let Some(s) = status_line {
            lines.push(s);
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{render_to_string, App};
    use crate::metrics::Pricing;
    use crate::transcript::{parse_file, Line};
    use crate::ui::state::{FileSort, SessionInfo, State};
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
        app
    }

    /// The panel with its table of every file.
    fn every_file(app: &mut App) {
        app.state.open = Some(7);
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    }

    #[test]
    fn files_panel_on_fixture() {
        let mut app = fixture_app();
        every_file(&mut app);
        let out = render_to_string(&app, 60, 70);
        assert!(out.contains("7 Files ─ 4 touched"), "{out}");
        assert!(out.contains("src/ad450c.rs"), "{out}");
        assert!(out.contains("W×1"), "{out}");
        assert!(out.contains("R×1"), "{out}");
        assert!(out.contains("—"), "no git: dash");
    }

    #[test]
    fn a_row_with_line_counts_fits_64_columns() {
        let mut app = fixture_app();
        every_file(&mut app);
        let f = app.state.files.files.values_mut().next().unwrap();
        (f.reads, f.edits, f.writes) = (6, 1, 0);
        (f.lines_added, f.lines_removed) = (Some(119), Some(4));
        f.edits_this_turn = 1;
        let out = render_to_string(&app, 64, 70);
        assert!(out.contains("+119 −4    ×1 this turn"), "{out}");
    }

    #[test]
    fn commit_line_and_markers_on_fixture_b() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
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
        app.state.uncommitted = Some((412, 87, 9));
        every_file(&mut app);
        let out = render_to_string(&app, 140, 80);
        assert!(out.contains("uncommitted +412 −87 across 9 files"), "{out}");
        assert!(out.contains("· last commit 1d70205 "), "{out}");
        assert!(out.contains("edits ago"), "{out}");
        assert!(out.contains("IDE edit") || out.contains("stale"), "{out}");
    }

    #[test]
    fn reread_warning_git_lines_and_sort() {
        let mut app = fixture_app();
        every_file(&mut app);
        for i in 0..3 {
            app.feed(Line::parse(&format!(r#"{{"type":"assistant","timestamp":"2026-08-27T10:2{i}:00Z","message":{{"id":"rr{i}","model":"m","content":[{{"type":"tool_use","id":"rr{i}","name":"Read","input":{{"file_path":"/home/user/project/src/render.rs"}}}}],"usage":{{}}}}}}"#)).unwrap());
            // A read counts once its result shows the whole file came back.
            app.feed(Line::parse(&format!(r#"{{"type":"user","timestamp":"2026-08-27T10:2{i}:01Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"rr{i}","content":"…"}}]}},"toolUseResult":{{"type":"text","file":{{"filePath":"/home/user/project/src/render.rs","content":"…","numLines":40,"startLine":1,"totalLines":40}}}}}}"#)).unwrap());
        }
        app.state.files.apply_numstat(
            Path::new("/home/user/project"),
            &crate::files::parse_numstat("210\t31\tsrc/render.rs\n"),
        );
        let out = render_to_string(&app, 64, 70);
        assert!(out.contains("7 Files ─ 5 touched · +210 −31"), "{out}");
        assert!(out.contains("src/render.rs"), "{out}");
        assert!(out.contains("R×3"), "{out}");
        assert!(out.contains("+210 −31"), "{out}");
        assert!(out.contains("re-read ⚠"), "{out}");
        app.state.open = Some(7);
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        assert_eq!(app.state.files_sort, FileSort::Touches);
        assert!(render_to_string(&app, 64, 70).contains("↕touches"));
        for _ in 0..3 {
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        }
        assert_eq!(app.state.files_sort, FileSort::Tokens);
        let out = render_to_string(&app, 64, 70);
        assert!(out.contains("↕tokens"), "{out}");
        // The fixture's own reads are in the window: a figure on some row.
        // (The three synthetic reads above carry no usage, so no API call
        // follows them — they are trailing, not resident, and show a dash.)
        assert!(
            out.lines().any(|l| l.contains(".rs") && l.contains('≈')),
            "{out}"
        );
        let row = out.lines().find(|l| l.contains("src/render.rs")).unwrap();
        assert!(row.contains('—'), "{row}");
    }
}
