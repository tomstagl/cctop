//! Full-height sources inspector, opened with `m` on the Context panel: what
//! is in the window right now and what put it there (PRD context-residency
//! §4.4). The sibling of `prefix_view` — that one is the fixed half of the
//! window, this one is the rest.

use crate::cells::Cells;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::metrics::context::{Mode, Reference, Residency, Source};
use crate::ui::fmt;
use crate::ui::panel::Handled;
use crate::ui::State;

/// Enter / → open the per-file list under the `files` row; ← closes it. Esc
/// closes the inspector (the app handles it when nothing here does).
pub fn handle_key(key: KeyEvent, state: &mut State) -> Handled {
    match key.code {
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('f') => {
            state.sources_files = !state.sources_files;
            Handled::Yes
        }
        KeyCode::Left if state.sources_files => {
            state.sources_files = false;
            Handled::Yes
        }
        _ => Handled::No,
    }
}

/// `since session start` / `since model switch (−28.7k)`. Shared with
/// `dashboard.rs` so the pane and the inspector name the reference in the
/// same characters ("one state, many surfaces").
pub(crate) fn since_text(r: &Residency) -> String {
    match &r.since {
        Reference::SessionStart => "session start".to_string(),
        Reference::Boundary { kind, delta, .. } => {
            let sign = if *delta < 0 { "−" } else { "+" };
            format!(
                "{} ({sign}{})",
                kind.label(),
                fmt::tokens(delta.unsigned_abs())
            )
        }
    }
}

/// How the prefix was arrived at, in one clause. Shared with `dashboard.rs`
/// so both surfaces say it the same way.
pub(crate) fn mode_text(r: &Residency) -> String {
    match r.mode {
        Mode::Estimated => {
            "prefix ≈ the first call's cached part — run /context once to calibrate it".to_string()
        }
        Mode::Calibrated { turn } => format!("prefix from the /context you ran in turn {turn}"),
    }
}

fn share(tokens: u64, size: u64) -> String {
    if size == 0 {
        return "   —".into();
    }
    format!("{:>3}%", tokens * 100 / size)
}

pub fn render(frame: &mut Frame, area: Rect, state: &State) {
    let v = state.context();
    let r = state.residency();
    let dim = state.theme.dim();
    let est = if v.window_exact { "" } else { " est" };
    // A calibrated prefix says how old its `/context` table is.
    let calibrated = match (&r.mode, state.context_capture()) {
        (Mode::Calibrated { .. }, Some((_, _, _, at))) if at > 0 => format!(
            ", calibrated {} ago",
            state.ages().ago(state.clock_ms() - at)
        ),
        // A table without a timestamp is still a calibration.
        (Mode::Calibrated { .. }, _) => ", calibrated".to_string(),
        _ => String::new(),
    };
    let title = if state.sources_files {
        format!(
            " Sources › files — {} in the window, since {}  (← back · Esc close) ",
            fmt::tokens(r.source(Source::Files)),
            since_text(&r)
        )
    } else {
        format!(
            " Sources — {} of {}{}, since {}{}  (Esc back) ",
            fmt::tokens(r.size),
            fmt::tokens(v.window),
            est,
            since_text(&r),
            calibrated
        )
    };
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let note_w = (inner.width as usize).saturating_sub(38);
    let mut lines: Vec<Line> = Vec::new();

    if state.sources_files {
        render_files(&mut lines, &r, state, inner.width as usize);
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    }

    lines.push(Line::from(Span::styled(
        format!(
            " {:<16} {:>8} {:>5}  {}",
            "SOURCE", "TOKENS", "SHARE", "NOTE"
        ),
        dim,
    )));
    // The prefix row: the other inspector's subject, one line here.
    let mut prefix_note = String::from("system + tools + skills + CLAUDE.md · i for the breakdown");
    if r.prefix_tightened {
        prefix_note.push_str(" · lowered at the boundary");
    }
    let prefix_mark = match r.mode {
        Mode::Estimated => "≈",
        Mode::Calibrated { .. } => "",
    };
    lines.push(
        Line::from(format!(
            " {:<16} {:>8} {:>5}  {}",
            "prefix",
            format!("{prefix_mark}{}", fmt::tokens(r.prefix)),
            share(r.prefix, r.size),
            fmt::clip(&prefix_note, note_w)
        ))
        .style(state.theme.accent().add_modifier(Modifier::BOLD)),
    );
    lines.push(Line::from(Span::styled(
        format!(
            " ── messages: {} over {} call{} ──",
            fmt::tokens(r.messages()),
            r.calls_since,
            if r.calls_since == 1 { "" } else { "s" }
        ),
        dim,
    )));
    let files_n = r.files.len();
    let summary = matches!(r.since, Reference::Boundary { .. });
    for (label, tokens, exact) in r.rows() {
        if tokens == 0 && label != "other" {
            continue;
        }
        let note: String = match label {
            "files" => format!(
                "{files_n} file{} · Enter for the list",
                if files_n == 1 { "" } else { "s" }
            ),
            "bash output" => "builds, tests, greps, multi-file cats".into(),
            "mcp results" => "MCP tool results".into(),
            "agent returns" => "what subagents reported back".into(),
            "web" => "WebFetch / WebSearch".into(),
            "other results" => "Grep, Glob, ToolSearch, edit confirmations".into(),
            "prompts" => "what you typed and pasted".into(),
            "harness" => "reminders, listings, injected files".into(),
            "thinking" if !r.thinking_known => "not written by this transcript's version".into(),
            "thinking" => "exact, from usage".into(),
            "tool inputs" => "what the model wrote into tool calls".into(),
            "prose" => "exact: output − thinking − inputs".into(),
            "other" if summary => "the compaction summary, reminders no attachment recorded".into(),
            "other" => "reminders no attachment recorded, cache accounting".into(),
            _ => String::new(),
        };
        let mark = if exact { "" } else { "≈" };
        let mut line = Line::from(format!(
            " {:<16} {:>8} {:>5}  {}",
            label,
            format!("{mark}{}", fmt::tokens(tokens)),
            share(tokens, r.size),
            fmt::clip(&note, note_w)
        ));
        if label == "files" {
            line = line.style(state.theme.accent());
        }
        lines.push(line);
    }
    if let Some((from, to, delta)) = &r.model_switch_kept {
        let sign = if *delta < 0 { "−" } else { "+" };
        lines.push(Line::from(Span::styled(
            format!(
                " model switched {} → {} ({sign}{}) — the rows before it are in the old model's tokens",
                fmt::model_short(from),
                fmt::model_short(to),
                fmt::tokens(delta.unsigned_abs())
            ),
            state.theme.warn(),
        )));
    }
    if r.reconciled > 0 {
        lines.push(Line::from(Span::styled(
            fmt::clip(
                &format!(
                    " ≈{} of estimated bytes did not fit the exact growth of their steps and were scaled down",
                    fmt::tokens(r.reconciled)
                ),
                inner.width as usize,
            ),
            dim,
        )));
    }
    let w = inner.width as usize;
    lines.push(Line::from(Span::styled(
        fmt::clip(&format!(" {}", mode_text(&r)), w),
        dim,
    )));
    lines.push(Line::from(Span::styled(
        fmt::clip(
            " results, inputs and prompts ≈ chars / 4, reconciled per step against Δcontext − previous output; thinking and prose exact",
            w,
        ),
        dim,
    )));
    lines.extend(workspace_lines(state, w));
    lines.extend(otel_line(state));
    if !state.hooks_missing.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                " {}",
                crate::install::hooks_missing_text(state.hooks_missing.len())
            ),
            state.theme.warn(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// `otel: metrics · logs · traces`, each lit once that signal has delivered
/// data. Absent without a receiver.
fn otel_line<'a>(state: &State) -> Option<Line<'a>> {
    let (m, l, t) = state.otel_signals()?;
    let lit = |on: bool| {
        if on {
            state.theme.accent()
        } else {
            state.theme.dim()
        }
    };
    let dot = Span::styled(" · ", state.theme.dim());
    Some(Line::from(vec![
        Span::styled(" otel: ", state.theme.dim()),
        Span::styled("metrics", lit(m)),
        dot.clone(),
        Span::styled("logs", lit(l)),
        dot,
        Span::styled("traces", lit(t)),
    ]))
}

/// The workspace the status line reports: the repo, the worktree and the
/// added directories' paths (the header carries only their count).
fn workspace_lines<'a>(state: &State, width: usize) -> Vec<Line<'a>> {
    let Some(w) = &state.status_facts.workspace else {
        return Vec::new();
    };
    let dim = state.theme.dim();
    let mut rows: Vec<String> = Vec::new();
    if let Some(crate::status::Repo {
        host,
        owner: Some(o),
        name: Some(n),
    }) = &w.repo
    {
        let host = host.as_deref().map(|h| format!("{h}/")).unwrap_or_default();
        rows.push(format!(" repo       {host}{o}/{n}"));
    }
    if let Some(t) = w.git_worktree.as_deref().filter(|t| !t.is_empty()) {
        rows.push(format!(" worktree   {t}"));
    }
    if let Some(p) = w.project_dir.as_deref().filter(|p| !p.is_empty()) {
        rows.push(format!(" project    {p}"));
    }
    for (i, d) in w.added_dirs.iter().enumerate() {
        let label = if i == 0 { " added dirs" } else { "           " };
        rows.push(format!("{label} {d}"));
    }
    if rows.is_empty() {
        return Vec::new();
    }
    let mut out = vec![Line::from(Span::styled(" ── workspace ──", dim))];
    out.extend(rows.into_iter().map(|r| Line::from(fmt::clip(&r, width))));
    out
}

fn render_files(lines: &mut Vec<Line>, r: &Residency, state: &State, width: usize) {
    let dim = state.theme.dim();
    if r.files.is_empty() {
        lines.push(Line::from(Span::styled(
            " no file has been read or written since the window began",
            dim,
        )));
        return;
    }
    let path_w = width.saturating_sub(30).clamp(12, 60);
    lines.push(Line::from(Span::styled(
        format!(
            " {:<w$} {:>8} {:>8} {:>5}",
            "FILE",
            "READ",
            "WRITTEN",
            "READS",
            w = path_w
        ),
        dim,
    )));
    for f in &r.files {
        lines.push(Line::from(format!(
            " {} {:>8} {:>8} {:>5}",
            crate::ui::panels::files::short_path(&f.path, &state.session.cwd, path_w)
                .pad_cells(path_w),
            if f.tokens > 0 {
                format!("≈{}", fmt::tokens(f.tokens))
            } else {
                "—".into()
            },
            if f.written > 0 {
                format!("≈{}", fmt::tokens(f.written))
            } else {
                "—".into()
            },
            f.reads,
        )));
    }
    lines.push(Line::from(Span::styled(
        fmt::clip(
            " READ: what its reads occupy in the window (the files row); WRITTEN: what the model wrote into edits of it (in tool inputs)",
            width,
        ),
        dim,
    )));
}

#[cfg(test)]
mod tests {
    use crate::app::{render_to_string, App};
    use crate::metrics::Pricing;
    use crate::transcript::parse_file;
    use crate::ui::state::{ContextView, SessionInfo, State};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    fn app_on(fixture: &str) -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{fixture}.jsonl"));
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state = State::new(Pricing::bundled());
        app.state.session = SessionInfo::from_fixture(&path);
        for l in parse_file(&path).unwrap() {
            app.feed(l);
        }
        app.state.open = Some(1);
        app
    }

    #[test]
    fn m_on_context_opens_the_sources_inspector_and_counts_the_open() {
        let mut app = app_on("session-a");
        assert_eq!(app.state.inspector_opens, 0);
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        assert_eq!(app.state.overlay, Some(1));
        assert_eq!(app.state.context_view, ContextView::Sources);
        assert_eq!(app.state.inspector_opens, 1);
        let out = render_to_string(&app, 110, 30);
        assert!(out.contains("Sources — "), "{out}");
        assert!(out.contains("since session start"), "{out}");
        assert!(out.contains(" prefix "), "{out}");
        assert!(out.contains("thinking"), "{out}");
        assert!(out.contains("exact: output − thinking − inputs"), "{out}");
        insta::assert_snapshot!("sources_a_110x30", out);
        // Enter opens the per-file list; ← closes it.
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.state.sources_files);
        let files = render_to_string(&app, 110, 30);
        assert!(files.contains("Sources › files"), "{files}");
        assert!(files.contains("READ"), "{files}");
        insta::assert_snapshot!("sources_a_files_110x30", files);
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert!(!app.state.sources_files);
        // i still opens the prefix inspector, and counts too.
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.state.overlay, None);
        app.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
        assert_eq!(app.state.context_view, ContextView::Prefix);
        assert_eq!(app.state.inspector_opens, 2);
    }

    #[test]
    fn sources_view_lights_the_otel_signals_that_arrived() {
        use crate::otel::SessionData;
        let mut app = app_on("session-a");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        assert!(!render_to_string(&app, 110, 30).contains("otel:"));
        let mut d = SessionData {
            cost_usd: 0.4,
            api_errors: 1,
            ..Default::default()
        };
        app.state.apply_otel(&d);
        assert_eq!(app.state.otel_signals(), Some((true, true, false)));
        insta::assert_snapshot!(
            "sources_otel_metrics_logs_110x30",
            render_to_string(&app, 110, 30)
        );
        d.spans = crate::ui::state::tests_support::trace_spans(&["user"]).into();
        app.state.apply_otel(&d);
        assert_eq!(app.state.otel_signals(), Some((true, true, true)));
        // The text is the same as above; the difference is the style.
        let styles = |st: &State| -> Vec<(String, ratatui::style::Style)> {
            super::otel_line(st)
                .unwrap()
                .spans
                .iter()
                .filter(|sp| ["metrics", "logs", "traces"].contains(&sp.content.as_ref()))
                .map(|sp| (sp.content.to_string(), sp.style))
                .collect()
        };
        let (lit, dim) = (app.state.theme.accent(), app.state.theme.dim());
        assert_eq!(
            styles(&app.state),
            [
                ("metrics".into(), lit),
                ("logs".into(), lit),
                ("traces".into(), lit)
            ]
        );
        d.spans.clear();
        app.state.apply_otel(&d);
        assert_eq!(
            styles(&app.state),
            [
                ("metrics".into(), lit),
                ("logs".into(), lit),
                ("traces".into(), dim)
            ]
        );
    }

    #[test]
    fn sources_view_says_when_hook_events_are_missing() {
        let mut app = app_on("session-a");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        assert!(!render_to_string(&app, 110, 40).contains("run cctop install"));
        app.state.hooks_missing = crate::hooks::EVENTS[22..].to_vec();
        let out = render_to_string(&app, 110, 40);
        assert!(
            out.contains("hooks: 7 new events, run cctop install"),
            "{out}"
        );
    }

    #[test]
    fn sources_view_lists_added_dirs() {
        let mut app = app_on("session-a");
        app.state.status_facts.workspace = Some(crate::status::Workspace {
            added_dirs: vec!["/x/lib".into(), "/y/docs".into()],
            git_worktree: Some("feat".into()),
            project_dir: Some("/p/shop".into()),
            repo: Some(crate::status::Repo {
                host: Some("github.com".into()),
                owner: Some("acme".into()),
                name: Some("shop".into()),
            }),
            ..Default::default()
        });
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        let out = render_to_string(&app, 110, 40);
        assert!(out.contains("github.com/acme/shop"), "{out}");
        assert!(out.contains("/x/lib") && out.contains("/y/docs"), "{out}");
        assert!(out.contains("worktree   feat"), "{out}");
        assert!(out.contains("project    /p/shop"), "{out}");
        // Absent without the fact.
        let app = app_on("session-a");
        let mut app = app;
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        assert!(!render_to_string(&app, 110, 40).contains("── workspace"));
    }

    #[test]
    fn fixture_b_names_its_boundary_and_the_summary() {
        let mut app = app_on("session-b");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        let out = render_to_string(&app, 162, 30);
        // B's window opens at a model switch one call after its compaction
        // (PRD §3.2 I); the remainder is the compaction summary.
        assert!(out.contains("since model switch (−"), "{out}");
        assert!(out.contains("the compaction summary"), "{out}");
        insta::assert_snapshot!("sources_b_162x30", out);
    }

    /// A calibrated prefix says how old its `/context` table is; a table
    /// with no timestamp is still called calibrated.
    #[test]
    fn a_calibrated_title_says_how_long_ago() {
        let mut app = app_on("session-d");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        let out = render_to_string(&app, 140, 30);
        let title = out.lines().find(|l| l.contains("Sources — ")).unwrap();
        assert!(
            title.contains(", calibrated ") && title.contains(" ago"),
            "{title}"
        );
        app.state.prefix.context_capture_at_ms = None;
        let out = render_to_string(&app, 140, 30);
        let title = out.lines().find(|l| l.contains("Sources — ")).unwrap();
        assert!(
            title.contains(", calibrated") && !title.contains(" ago"),
            "{title}"
        );
    }
}
