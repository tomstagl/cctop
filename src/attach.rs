//! Attach the app to a session: reset the per-session state, rebuild every
//! collector (tailer, agents, hooks, status, process tree, git, prefix scan)
//! and register the clock-driven hooks. Used at start-up and by the session
//! picker, so switching tears the previous collectors down by dropping them.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::app::{App, LineSource};
use crate::ui::state::{SessionInfo, State};

/// Build a fresh state for `info`, keeping UI preferences from `prev`.
fn fresh_state(prev: &State, info: SessionInfo) -> State {
    let mut s = State::new(crate::metrics::Pricing::load());
    s.session = info;
    s.set_clock(crate::app::now_ms());
    s.view = prev.view;
    s.tokens_include_agents = prev.tokens_include_agents;
    s.baseline = prev.baseline.clone();
    s.theme = prev.theme.clone();
    s.other_live_sessions = prev.other_live_sessions;
    if let Some(pid) = s.session.pid {
        if let Some(dir) = crate::registry::default_dir() {
            s.messaging_socket = crate::registry::list(&dir)
                .iter()
                .find(|x| x.pid == pid)
                .and_then(SessionInfo::socket_of);
        }
    }
    s
}

/// Attach `app` to the session behind `transcript`. `live` wires the
/// followers and process sampling; headless callers pass `false` and feed
/// the transcript themselves.
pub fn attach(app: &mut App, transcript: &Path, info: SessionInfo, live: bool) {
    // Dropping the old sources/hooks stops their tailers and watchers.
    app.sources.clear();
    app.tick_hooks.clear();
    // Lines held back while paused are of the session before.
    app.buffered.clear();
    app.state = fresh_state(&app.state, info);
    app.state.collect_owed = true;
    app.state.transcript = Some(transcript.to_path_buf());
    let session_dir = transcript.with_extension("");

    // Liveness + git every 5 s.
    let mut last_git = Instant::now() - Duration::from_secs(10);
    let mut lines = crate::load::GitLines::default();
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        let before = (state.session.alive, state.session.ended_at_ms);
        state.session.refresh_alive(state.now_ms);
        state.note_end();
        let mut changed = before != (state.session.alive, state.session.ended_at_ms);
        // Every 5 s, and at once for a file edited for the first time.
        let is_due =
            last_git.elapsed() >= Duration::from_secs(5) || state.files.has_uncounted_edit();
        if is_due {
            // Until a line names the folder there is nothing to wait for.
            if !state.session.cwd.as_os_str().is_empty() {
                last_git = Instant::now();
            }
            if state.work_dir().is_dir() {
                changed = true;
                if let Some(g) = crate::git::info(state.work_dir()) {
                    state.session.git_branch = g.branch;
                    state.session.git_dirty = g.dirty;
                }
            }
            // The repo the session started in: `CwdChanged` moves the branch
            // display and Bash paths, not the diff base or the folder the
            // file paths are relative to. Read without the folder too: the
            // page says why there are no counts.
            let was = state.files.counts;
            lines.read(state);
            changed |= state.files.counts != was;
            if state.files.counts.is_answer() {
                let head = crate::files::numstat(&state.session.cwd, "HEAD");
                state.uncommitted = head.map(|head| {
                    (
                        head.iter().map(|(_, a, _)| a).sum(),
                        head.iter().map(|(_, _, d)| d).sum(),
                        head.len(),
                    )
                });
            }
        }
        changed
    }));

    // CLAUDE.md files and memory index for the prefix inspector, every 30 s.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut last_scan = Instant::now() - Duration::from_secs(60);
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        if last_scan.elapsed() >= Duration::from_secs(30) {
            last_scan = Instant::now();
            let cwd = state.session.cwd.clone();
            state.prefix.scan(&cwd, home.as_deref());
            return true;
        }
        false
    }));

    if !live {
        return;
    }
    follow_otel(app);

    // The lineage chain's ancestors (PRD 4): read on a thread of their own
    // whenever the parent changes (at attach, for a derived session) and
    // again each `LINEAGE_RECHECK_MS` (a parent may still be spending; an
    // unchanged file is a cache hit), never on the draw path.
    // `State::chain_usd` adds this session's live cost on every frame.
    let mut reading: Option<(String, std::sync::mpsc::Receiver<Option<f64>>)> = None;
    let mut failed: Option<String> = None;
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        use std::sync::mpsc::TryRecvError;
        let mut changed = false;
        if let Some((parent, rx)) = &reading {
            match rx.try_recv() {
                Ok(usd) => {
                    state.ancestors_usd = Some((parent.clone(), usd, crate::app::real_now_ms()))
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => failed = Some(parent.clone()),
            }
            reading = None;
            changed = true;
        }
        let Some(ask) = state.lineage_due() else {
            return changed;
        };
        let Some(parent) = ask.parent.clone().filter(|p| failed.as_ref() != Some(p)) else {
            return changed;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("cctop-lineage".into())
            .spawn(move || {
                let root = crate::baseline::default_projects_dir().unwrap_or_default();
                let mut cache = crate::lineage::Cache::open(crate::lineage::default_cache_file());
                let _ = tx.send(crate::lineage::ancestors_usd(&ask, &root, &mut cache));
            });
        match spawned {
            Ok(_) => reading = Some((parent, rx)),
            Err(_) => {
                failed = Some(parent);
                changed = true;
            }
        }
        changed
    }));

    // Process tree once a second.
    if let Some(pid) = app.state.session.pid {
        let configs = crate::procs::mcp_configs(&app.state.session.cwd);
        let mut sampler = crate::procs::Sampler::default();
        let mut servers =
            crate::servers::Servers::of(&crate::status::cctop_dir(), &app.state.session);
        let mut last = Instant::now() - Duration::from_secs(5);
        app.tick_hooks.push(Box::new(move |state: &mut State| {
            if last.elapsed() < Duration::from_secs(1) {
                return false;
            }
            last = Instant::now();
            let mut snap = sampler.snapshot(&crate::procs::Ps, pid, &configs);
            // A server's age is drawn from its start, at the shown clock.
            for m in snap.mcp.iter_mut() {
                m.started_ms = Some(state.now_ms - m.elapsed_s as i64 * 1000);
            }
            if let Some(servers) = &mut servers {
                servers.note(&mut snap, state.now_ms);
            }
            if let Some(m) = &snap.main {
                state.session.cpu_pct = Some(m.cpu_pct);
                state.session.rss_bytes = Some(m.rss_bytes);
            }
            state.mcp_exited = sampler.exited.clone();
            state.procs = snap;
            true
        }));
    }
    // The registry every 2 s: other live sessions (they share the rate
    // limit), and this pid's own entry, which `/clear` rewrites with a new
    // session id while the process runs on (issue #2). The old transcript
    // never grows again, so the loop re-attaches to the new id.
    let my_pid = app.state.session.pid;
    let mut last_reg = Instant::now() - Duration::from_secs(10);
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        if last_reg.elapsed() >= Duration::from_secs(2) {
            last_reg = Instant::now();
            if let Some(dir) = crate::registry::default_dir() {
                let sessions = crate::registry::list(&dir);
                let others: Vec<&crate::registry::Session> = sessions
                    .iter()
                    .filter(|s| Some(s.pid) != my_pid && s.is_alive())
                    .collect();
                state.other_live_sessions = others
                    .iter()
                    .filter(|s| s.status() == crate::registry::Status::Busy)
                    .count();
                state.other_sessions = others
                    .iter()
                    .map(|s| {
                        (
                            s.name.clone(),
                            s.status() == crate::registry::Status::Busy,
                            s.status_updated_at as i64,
                        )
                    })
                    .collect();
                refresh_own_status(state, &sessions, my_pid);
                if state.rotated_to.is_none() {
                    state.rotated_to = next_entry(&sessions, my_pid, &state.session);
                }
            }
            return true;
        }
        false
    }));
    // Hook spool.
    let cctop_home = crate::status::cctop_dir();
    let mut hooks = crate::hooks::Watcher::new(&cctop_home, &app.state.session.session_id);
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        let events = hooks.poll();
        for ev in &events {
            state.apply_hook(ev);
        }
        !events.is_empty()
    }));
    // The pane marker's `facts` (data rules, screen reader): the pane
    // rewrites them when they change, so they are read again every few seconds.
    app.state.load_pane_facts();
    let mut facts_at = Instant::now();
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        if facts_at.elapsed() >= Duration::from_secs(3) {
            facts_at = Instant::now();
            state.load_pane_facts();
            return true;
        }
        false
    }));
    if let Some(v) = crate::claude_home::read() {
        app.state.apply_claude_home(&v);
    }
    if app.state.session.pid.is_some() {
        app.state.load_autocompact();
        app.state.load_hooks_missing();
        // `/autocompact <size>` saves to the settings and applies at once;
        // `cctop query` and the pane read them on every load, the TUI here.
        let mut read_at = Instant::now();
        app.tick_hooks.push(Box::new(move |state: &mut State| {
            if read_at.elapsed() >= Duration::from_secs(5) {
                read_at = Instant::now();
                state.refresh_autocompact();
                return true;
            }
            false
        }));
    }
    // `~/.claude/usage-data`: Claude Code's own analysis, at attach and
    // whenever `/insights` writes a new file.
    if let Some(dir) = crate::insights::default_dir() {
        app.state.refresh_insights(&dir);
        let mut last = Instant::now();
        app.tick_hooks.push(Box::new(move |state: &mut State| {
            if last.elapsed() >= Duration::from_secs(30) {
                last = Instant::now();
                state.refresh_insights(&dir);
                return true;
            }
            false
        }));
    }
    // The advisor's snoozes and fire records, shared with `query` and the
    // pane; the TUI is the single writer.
    app.attach_advisor(&cctop_home, true);
    // `~/.claude/history.jsonl`: the person's slash commands and paste
    // sizes, read from the last offset every tick.
    if let Some(path) = crate::history::default_path() {
        let mut tailer = crate::history::Tailer::new(&path);
        let mut last = Instant::now() - Duration::from_secs(10);
        app.tick_hooks.push(Box::new(move |state: &mut State| {
            if last.elapsed() < Duration::from_secs(2) {
                return false;
            }
            last = Instant::now();
            let rows = tailer.poll();
            if !rows.is_empty() {
                let (id, cwd) = (state.session.session_id.clone(), state.session.cwd.clone());
                state.history.absorb(&rows, &id, &cwd);
            }
            !rows.is_empty()
        }));
    }
    // Status-line samples.
    let mut status = crate::status::Watcher::new(&app.state.session.session_id);
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        if status.poll() {
            if let Some(s) = status.latest.as_ref() {
                state.apply_status(s, &status.series_5h);
                return true;
            }
        }
        false
    }));
    // The pane's context-breakdown spool.
    app.tick_hooks
        .push(spool_hook(&cctop_home, &app.state.session.session_id));
    // Background tasks every 2 s.
    if let Some(dir) = crate::tasks::dir_for(&app.state.session.session_id) {
        let mut last = Instant::now() - Duration::from_secs(5);
        app.tick_hooks.push(Box::new(move |state: &mut State| {
            if last.elapsed() >= Duration::from_secs(2) {
                last = Instant::now();
                let dir_tasks = crate::tasks::load(&dir);
                state.refresh_tasks(dir_tasks);
                return true;
            }
            false
        }));
    }
    // Subagents (workflow agents included), their journals, the team.
    let mut agents = crate::agents::AgentWatcher::watch(&session_dir);
    let subagents_dir = session_dir.join("subagents");
    let mut last_journal = Instant::now() - Duration::from_secs(10);
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        let mut changed = false;
        if agents.poll() || state.agents.len() < agents.agents.len() {
            state.merge_agents(&agents.agents);
            changed = true;
        }
        if last_journal.elapsed() >= Duration::from_secs(5) {
            changed = true;
            last_journal = Instant::now();
            state.workflow_journals = crate::agents::workflow_journals(&subagents_dir);
            state.workflow_records = crate::workflow_runs::read_records(
                &session_dir,
                &state.workflow_journals,
                &state.workflow_records,
            );
        }
        changed
    }));
    if let Some(teams) = crate::agents::teams_dir() {
        app.state.teammates = crate::agents::teammates(&teams, &app.state.session.session_id);
    }
    // The team's own transcripts (team PRD): the config every 2 s, the
    // head scan on directory events once a team is known, one tailer per
    // member.
    let lead = crate::load::team_lead(transcript, &app.state);
    let name = crate::team::team_name(&lead.session_id);
    let layout = crate::team::Layout::for_transcript(
        transcript,
        name.as_deref(),
        crate::agents::teams_dir().as_deref(),
    );
    let mut team = crate::team::TeamWatcher::watch(
        lead,
        layout,
        crate::baseline::default_projects_dir(),
        app.state.cost.pricing().clone(),
    );
    let idle_spool_dir = crate::hooks::spool_dir(&crate::status::cctop_dir());
    let mut idle_seen = std::collections::HashMap::new();
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        let now = state.clock_ms();
        let mut changed = team.poll(&mut state.team, &state.tools.agent_spawns, now);
        // `TeammateIdle` is spooled under the teammate's own session id.
        if let Some(t) = state.team.as_mut() {
            // A spool that grew is read again: it may move an idle mark.
            let seen_before = idle_seen.clone();
            t.note_idle_from_spools(&idle_spool_dir, &mut idle_seen);
            changed |= idle_seen != seen_before;
        }
        // The hook spool's idle marks reach the state through the hook
        // collector, which reports them in the same collect.
        state.sync_teammate_idle();
        changed
    }));
    // The transcript itself.
    if let Ok(t) = crate::tail::Tailer::open(transcript) {
        app.sources.push(Box::new(t) as Box<dyn LineSource>);
    }
}

/// The tick hook that feeds the pane's breakdown spool for one session id.
fn spool_hook(home: &Path, session_id: &str) -> crate::app::TickHook {
    let mut spool =
        crate::context_spool::Watcher::at(crate::context_spool::path_in(home, session_id));
    Box::new(move |state: &mut State| {
        if let Some(s) = spool.poll() {
            state.apply_context_spool(s);
            return true;
        }
        false
    })
}

/// The live registry entry that carries `pid` under a session id other than
/// `session_id`: `/clear` starts a new transcript and rewrites
/// `sessions/<pid>.json` in place, and nothing else announces it. None for
/// a fixture (no pid), an unchanged id, a gone entry or a dead process.
/// This pid's own entry, read again: its status and since when, and its
/// name. The clock step and the ages read the status (#72), so a TUI that
/// attached during a turn must see the turn end, as the query path does
/// every round. A missing entry (the process ended) is no longer busy; our
/// pid under another id is a rotation, which re-attaches, so it is left be.
/// A dead process's leftover file counts as missing.
pub fn refresh_own_status(
    state: &mut State,
    sessions: &[crate::registry::Session],
    pid: Option<u32>,
) {
    let Some(pid) = pid else { return };
    match sessions.iter().find(|s| s.pid == pid && s.is_alive()) {
        Some(s) if s.session_id == state.session.session_id => {
            let info = SessionInfo::from_registry(s);
            state.session.status = info.status;
            state.session.status_since_ms = info.status_since_ms;
            state.session.name = info.name;
        }
        Some(_) => {}
        None => state.session.status = crate::ui::state::SessionStatus::Unknown,
    }
}

/// The entry to attach to instead of `session`: this process's own under a
/// new id, else the session's own under a new process.
fn next_entry(
    sessions: &[crate::registry::Session],
    pid: Option<u32>,
    session: &SessionInfo,
) -> Option<crate::registry::Session> {
    rotated_entry(sessions, pid, &session.session_id).or_else(|| resumed_entry(sessions, session))
}

/// The exact figures the OTLP receiver has for the session on screen, where
/// there is a receiver.
pub fn follow_otel(app: &mut App) {
    let Some(store) = app.otel.clone() else {
        return;
    };
    app.tick_hooks.push(Box::new(move |state: &mut State| {
        let new = {
            let store = store.lock().unwrap();
            let had = state.otel.as_ref();
            let of = store.sessions.get(&state.session.session_id);
            of.filter(|d| had != Some(d)).cloned()
        };
        if let Some(d) = &new {
            state.apply_otel(d);
        }
        new.is_some()
    }));
}

pub fn rotated_entry(
    sessions: &[crate::registry::Session],
    pid: Option<u32>,
    session_id: &str,
) -> Option<crate::registry::Session> {
    let pid = pid?;
    sessions
        .iter()
        .find(|s| s.pid == pid && !s.session_id.is_empty() && s.session_id != session_id)
        .filter(|s| s.is_alive())
        .cloned()
}

/// The live registry entry of an ended session that runs again: a resume
/// keeps the session id under a new process (#110).
pub fn resumed_entry(
    sessions: &[crate::registry::Session],
    session: &SessionInfo,
) -> Option<crate::registry::Session> {
    if session.alive || session.session_id.is_empty() {
        return None;
    }
    sessions
        .iter()
        .find(|s| s.session_id == session.session_id && s.is_alive())
        .cloned()
}

/// Load a fixture fully into `app` (headless): attach without followers,
/// then feed every line.
pub fn attach_headless(app: &mut App, transcript: &Path, info: SessionInfo) {
    attach_headless_prefix(app, transcript, info, usize::MAX);
}

/// Like [`attach_headless`] but only the first `n` lines — a point in time.
pub fn attach_headless_prefix(app: &mut App, transcript: &Path, info: SessionInfo, n: usize) {
    attach(app, transcript, info, false);
    for line in crate::transcript::parse_file(transcript)
        .unwrap_or_default()
        .into_iter()
        .take(n)
    {
        app.feed(line);
    }
    app.state
        .merge_agents(&crate::agents::load(&transcript.with_extension("")));
    // The journals and run records the live attach reads on its tick
    // (registered only when `live`), as `load::state_from` reads them.
    app.state.workflow_journals =
        crate::agents::workflow_journals(&transcript.with_extension("").join("subagents"));
    app.state.workflow_records = crate::workflow_runs::read_records(
        &transcript.with_extension(""),
        &app.state.workflow_journals,
        &[],
    );
    app.state.note_end();
    app.state.team = crate::load::load_team(transcript, &app.state);
    if let Some(t) = app.state.team.as_mut() {
        t.note_idle_from_spools(
            &crate::hooks::spool_dir(&crate::status::cctop_dir()),
            &mut std::collections::HashMap::new(),
        );
    }
    app.state.sync_teammate_idle();
    if n == usize::MAX {
        let home = crate::status::cctop_dir();
        let mut servers = crate::servers::Servers::of(&home, &app.state.session);
        crate::load::servers_and_tasks(&mut app.state, servers.as_mut());
    }
    app.tick();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Session;

    // The registry fixtures: `86143.json` is cctop-46; the pid is replaced by
    // this test process's own, so `is_alive` holds.
    fn registry() -> Vec<Session> {
        crate::registry::list(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sessions"))
    }

    fn mine(session_id: &str) -> Session {
        let mut s = registry()
            .into_iter()
            .find(|s| s.name == "cctop-46")
            .unwrap();
        s.pid = std::process::id();
        s.session_id = session_id.into();
        s
    }

    const OLD: &str = "b34fc081-f0e9-48ae-9c1a-552587db6403";
    const NEW: &str = "9d337130-79ad-4df0-8bd5-1365210208b1";

    /// What `cctop query` counts, `cctop run` counts too until `a` is pressed.
    #[test]
    fn helpers_and_team_are_counted_from_the_start() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-d.jsonl");
        let info = SessionInfo::from_fixture(&path);
        let mut app = App::new(
            Vec::new(),
            Box::new(|l: &crate::transcript::Line, s: &mut State| s.apply(l)),
        );
        attach(&mut app, &path, info.clone(), false);
        let query = State::new(crate::metrics::Pricing::bundled());
        assert_eq!(app.state.tokens_include_agents, query.tokens_include_agents);
        app.state.tokens_include_agents = false;
        attach(&mut app, &path, info, false);
        assert!(!app.state.tokens_include_agents, "a choice stays");
    }

    /// After a session-id change `attach` builds the watcher for the new id:
    /// the hook reads that id's spool, not the old one's.
    #[test]
    fn the_spool_hook_follows_the_session_id() {
        let home = std::env::temp_dir().join(format!("cctop-attach-spool-{}", std::process::id()));
        std::fs::create_dir_all(home.join("context")).unwrap();
        let body = |tokens: u64| {
            format!(r#"{{"v":1,"at":5,"tokens":{tokens},"window":100,"model":null}}"#)
        };
        std::fs::write(crate::context_spool::path_in(&home, OLD), body(11)).unwrap();
        std::fs::write(crate::context_spool::path_in(&home, NEW), body(22)).unwrap();
        for (id, want) in [(OLD, 11), (NEW, 22)] {
            let mut state = State::new(crate::metrics::cost::Pricing::default());
            let _ = spool_hook(&home, id)(&mut state);
            assert_eq!(
                state.context_spool.unwrap().capture.used_tokens,
                want,
                "{id}"
            );
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The page of `cctop run` is the query's where the session's folder is
    /// gone, and where the transcript names none.
    #[test]
    fn a_session_without_its_folder_says_so_as_the_query_does() {
        let dir = std::env::temp_dir().join(format!("cctop-attach-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gone = dir.join("gone");
        for cwd in [format!(r#""cwd":"{}","#, gone.display()), String::new()] {
            let edit = format!(
                r#"{{"type":"assistant",{cwd}"timestamp":"2026-01-01T10:01:00.000Z","message":{{"id":"m","model":"claude-opus-5","content":[{{"type":"tool_use","id":"t","name":"Edit","input":{{"file_path":"{}/a.rs","old_string":"a","new_string":"b"}}}}],"usage":{{"output_tokens":1}}}}}}"#,
                gone.display()
            );
            let path = dir.join("session.jsonl");
            std::fs::write(&path, edit + "\n").unwrap();
            let info = || SessionInfo::from_fixture(&path);
            let mut app = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
            attach_headless(&mut app, &path, info());
            let ours = crate::files_page::page(&app.state);
            let query = crate::files_page::page(&crate::load::state_from(&path, info()));
            assert_eq!(ours, query, "{cwd}");
            let why = ours.changed.unwrap().why;
            assert_eq!(why, Some("No line counts: the session's folder is gone."));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rotated_entry_is_this_pid_under_another_live_id() {
        let pid = Some(std::process::id());
        let mut sessions = registry();
        sessions.push(mine(NEW));
        // /clear: the entry for our pid now names the new id.
        let next = rotated_entry(&sessions, pid, OLD).unwrap();
        assert_eq!(next.session_id, NEW);
        assert_eq!(next.name, "cctop-46");
        // Unchanged id, unknown pid (a fixture), another pid's entry: nothing.
        assert!(rotated_entry(&sessions, pid, NEW).is_none());
        assert!(rotated_entry(&sessions, None, OLD).is_none());
        assert!(rotated_entry(&sessions, Some(86143), OLD).is_none());
        // A dead process's entry is not followed, whatever id it carries.
        let mut dead = mine(NEW);
        dead.pid = 4_194_000;
        assert!(rotated_entry(&[dead], Some(4_194_000), OLD).is_none());
        // An entry with no id (a broken file) is not a rotation either.
        assert!(rotated_entry(&[mine("")], pid, OLD).is_none());
    }

    /// A session that ended and was resumed runs in a new process under the
    /// same id (#110): its entry is followed, once the old process is gone.
    #[test]
    fn resumed_entry_is_this_id_under_another_live_pid() {
        let sessions = [registry(), vec![mine(OLD)]].concat();
        let mut ended = State::new(crate::metrics::cost::Pricing::default());
        ended.session = SessionInfo::from_registry(&mine(OLD));
        assert!(resumed_entry(&sessions, &ended.session).is_none(), "alive");
        ended.session.alive = false;
        // As the loop asks: the process it ran in is gone.
        let next = next_entry(&sessions, Some(4_194_001), &ended.session).unwrap();
        assert_eq!(next.pid, std::process::id());
        // A dead process, another session, an entry without an id.
        let mut dead = mine(OLD);
        dead.pid = 4_194_001;
        assert!(resumed_entry(&[dead], &ended.session).is_none());
        ended.session.session_id = NEW.into();
        assert!(resumed_entry(&sessions, &ended.session).is_none());
        ended.session.session_id = String::new();
        assert!(resumed_entry(&[mine("")], &ended.session).is_none());
    }

    /// What was fed to the app before stays with the session it was of.
    #[test]
    fn a_new_attach_keeps_the_receiver_and_drops_what_was_held_back() {
        let mut app = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
        let store = crate::otel::Shared::default();
        let data = crate::otel::SessionData::default();
        store.lock().unwrap().sessions.insert(OLD.into(), data);
        app.otel = Some(store);
        for _ in 0..2 {
            app.state.paused = true;
            app.feed(crate::transcript::Line::parse("{}").unwrap());
            let info = SessionInfo {
                session_id: OLD.into(),
                ..Default::default()
            };
            attach(&mut app, Path::new("/nonexistent/x.jsonl"), info, true);
            assert!(app.buffered.is_empty());
            app.tick();
            assert!(app.state.otel.is_some(), "after an attach");
        }
    }

    /// `cctop run` attached during a turn must not stay busy once Claude
    /// Code's own entry says idle: the clock step and the ages follow it,
    /// as on the query path that reads the registry every round (#72).
    #[test]
    fn the_own_entry_refreshes_the_status_the_clock_reads() {
        use crate::ui::state::{SessionInfo, SessionStatus};
        let pid = Some(std::process::id());
        let with = |raw: &str, since: u64| {
            let mut s = mine(OLD);
            s.status_raw = raw.into();
            s.status_updated_at = since;
            s
        };
        let busy_state = || {
            let mut state = State::new(crate::metrics::cost::Pricing::default());
            state.session = SessionInfo::from_registry(&with("busy", 1_000));
            assert!(crate::clock::busy(&state));
            state
        };

        let mut state = busy_state();
        refresh_own_status(&mut state, &[with("idle", 2_000)], pid);
        assert_eq!(state.session.status, SessionStatus::Idle);
        assert_eq!(state.session.status_since_ms, Some(2_000));
        assert!(!crate::clock::busy(&state));

        // The entry is gone (the process ended): no longer busy either.
        let mut state = busy_state();
        refresh_own_status(&mut state, &[], pid);
        assert_eq!(state.session.status, SessionStatus::Unknown);

        // Our pid under a new id (a rotation, which re-attaches): untouched.
        let mut rotated = with("idle", 2_000);
        rotated.session_id = NEW.into();
        let mut state = busy_state();
        refresh_own_status(&mut state, &[rotated], pid);
        assert_eq!(state.session.status, SessionStatus::Busy);
        assert_eq!(state.session.status_since_ms, Some(1_000));
        // A fixture (no pid) is never touched.
        let mut state = busy_state();
        refresh_own_status(&mut state, &[], None);
        assert_eq!(state.session.status, SessionStatus::Busy);
    }

    /// A transcript read a part at a time, as a large one is by the tailer.
    struct Parts(std::collections::VecDeque<Vec<crate::transcript::Line>>);
    impl LineSource for Parts {
        fn drain(&mut self) -> Vec<crate::transcript::Line> {
            self.0.pop_front().unwrap_or_default()
        }
    }

    fn in_parts(name: &str, parts: usize) -> (PathBuf, App) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(name);
        let mut app = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
        attach(&mut app, &path, SessionInfo::from_fixture(&path), false);
        let lines = crate::transcript::parse_file(&path).unwrap();
        let size = lines.len().div_ceil(parts);
        let parts = lines.chunks(size).map(<[_]>::to_vec).collect();
        app.sources.push(Box::new(Parts(parts)));
        (path, app)
    }

    #[test]
    fn an_ended_session_read_in_parts_ends_at_its_last_line() {
        let (path, mut app) = in_parts("session-b.jsonl", 4);
        app.collect();
        let mut ends = Vec::new();
        while app.pull_lines() {
            let s = &app.state;
            assert_eq!(s.session.ended_at_ms, s.last_line_at_ms);
            assert_eq!(s.clock_ms(), s.last_line_at_ms.unwrap());
            ends.push(s.session.ended_at_ms);
            app.collect();
        }
        assert_eq!(ends.len(), 4);
        assert!(ends.windows(2).all(|w| w[0] < w[1]), "{ends:?}");
        let query = crate::load::state_from(&path, SessionInfo::from_fixture(&path));
        assert_eq!(app.state.session.ended_at_ms, query.session.ended_at_ms);
    }

    #[test]
    fn an_ended_session_reads_as_the_query_does() {
        for name in ["session-b.jsonl", "session-r.jsonl", "session-t.jsonl"] {
            let (path, mut app) = in_parts(name, 3);
            app.collect();
            while app.pull_lines() {
                app.collect();
            }
            let query = crate::load::state_from(&path, SessionInfo::from_fixture(&path));
            let cache = |s: &State| {
                let c = s.cache_clock().unwrap();
                (c.remaining_ms, c.approx, s.cache_expires_at_ms())
            };
            assert!(cache(&query).0 > 0, "{name}: a cache time to compare");
            assert_eq!(cache(&app.state), cache(&query), "{name}");
            let spend = |s: &State| {
                let v = crate::query::overview(s, 60);
                (
                    v["charts"][1]["figure"].clone(),
                    v["charts"][1]["spec"]["forecast"].clone(),
                )
            };
            assert!(spend(&query).1.is_object(), "{name}: a forecast to compare");
            assert_eq!(spend(&app.state), spend(&query), "{name}");
        }
    }

    #[test]
    fn a_session_that_ends_while_watched_ends_at_its_last_line() {
        let (_, mut app) = in_parts("session-b.jsonl", 2);
        app.state.session.alive = true;
        app.state.session.pid = Some(4_194_000);
        assert!(app.pull_lines());
        assert_eq!(app.state.session.ended_at_ms, None, "still running");
        app.collect();
        assert!(!app.state.session.alive);
        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
        // What it wrote last is read after its process was seen gone.
        let before = app.state.session.ended_at_ms;
        assert!(app.pull_lines());
        assert!(app.state.session.ended_at_ms > before);
        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
    }

    #[test]
    fn lines_read_while_paused_move_the_end_when_shown() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let (_, mut app) = in_parts("session-b.jsonl", 2);
        app.pull_lines();
        let half = app.state.session.ended_at_ms;
        let p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
        app.handle_key(p);
        assert!(app.pull_lines());
        assert_eq!(app.state.session.ended_at_ms, half);
        app.handle_key(p);
        assert!(app.state.session.ended_at_ms > half);
        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
    }
}
