//! Build a fully loaded [`State`] for a session without a UI — shared by the
//! TUI start-up, `cctop query` and `cctop advise`, so every number comes from
//! the same collectors.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::discover::{self, DiscoverError, Query};
use crate::files::{Base, Counted};
use crate::ui::state::{SessionInfo, State};

/// Which session to load.
#[derive(Debug, Clone, Default)]
pub struct Target {
    /// Session id / name / pid, or a path to a fixture `.jsonl`.
    pub session: Option<String>,
    pub cwd: Option<PathBuf>,
    pub wait: bool,
    /// Feed only the first N transcript lines: a point in time.
    pub lines: Option<usize>,
}

/// A `--session` value naming an existing `.jsonl` (or a stem with one next
/// to it) is a fixture: read it instead of the live registry.
pub fn fixture_path(session: &str) -> Option<PathBuf> {
    let p = PathBuf::from(session);
    if p.is_file() {
        return Some(p);
    }
    let with_ext = p.with_extension("jsonl");
    with_ext.is_file().then_some(with_ext)
}

/// The discover key of a `--session` value. A `.jsonl` path that is not an
/// existing file (the pane passes the transcript path of a session whose
/// first line is not written yet) names its session by the file stem, so the
/// registry still resolves it; anything else is the key as given.
fn session_key(session: &str) -> String {
    let p = Path::new(session);
    if p.extension().is_some_and(|x| x == "jsonl") && !p.is_file() {
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            return stem.to_string();
        }
    }
    session.to_string()
}

/// What a transcript path the pane passes (`$.session.info().transcriptPath`)
/// says of its session: the live registry entry whose id is the file's stem,
/// else, for a file under `~/.claude/projects`, an ended session keeping that
/// id (`SessionInfo::from_transcript`). `None` for anything else: a fixture.
fn real_transcript_info(p: &Path) -> Option<SessionInfo> {
    real_transcript_info_in(
        p,
        crate::registry::default_dir(),
        crate::baseline::default_projects_dir(),
    )
}

fn real_transcript_info_in(
    p: &Path,
    registry: Option<PathBuf>,
    projects: Option<PathBuf>,
) -> Option<SessionInfo> {
    let stem = p.file_stem()?.to_str()?;
    if let Some(dir) = registry {
        let live = crate::registry::list(&dir)
            .into_iter()
            .filter(|s| s.session_id == stem && s.is_alive())
            .max_by_key(|s| s.started_at);
        if let Some(s) = live {
            return Some(SessionInfo::from_registry(&s));
        }
    }
    let projects = projects?;
    let under = std::fs::canonicalize(p)
        .ok()
        .zip(std::fs::canonicalize(projects).ok())
        .is_some_and(|(p, root)| p.starts_with(root));
    under.then(|| SessionInfo::from_transcript(p))
}

/// Resolve the target to a transcript path and session info.
pub fn resolve(t: &Target) -> Result<(PathBuf, SessionInfo), DiscoverError> {
    if let Some(p) = t.session.as_deref().and_then(fixture_path) {
        let info = real_transcript_info(&p).unwrap_or_else(|| SessionInfo::from_fixture(&p));
        return Ok((p, info));
    }
    let q = Query::from_env(t.session.as_deref().map(session_key), t.cwd.clone());
    match discover::resolve_system(&q, t.wait) {
        Ok(s) => Ok((crate::transcript_path(&s), SessionInfo::from_registry(&s))),
        // The key names no live session, but its transcript may still be on
        // disk: `/clear` gave the process a new id (issue #2), or the
        // process exited. Read that, as an ended session, rather than answer
        // nothing.
        Err(DiscoverError::NoMatch(key)) => {
            match crate::baseline::default_projects_dir()
                .and_then(|projects| archived_transcript(&projects, &key))
            {
                Some(p) => {
                    let info = SessionInfo::from_transcript(&p);
                    Ok((p, info))
                }
                None => Err(DiscoverError::NoMatch(key)),
            }
        }
        Err(e) => Err(e),
    }
}

/// The transcript under `projects` (`~/.claude/projects`) for a session id
/// the registry no longer lists: `<slug>/<key>.jsonl` for the full id, else,
/// for a key of at least 8 characters (what `--session` accepts as a
/// prefix), the newest transcript whose stem starts with it.
pub fn archived_transcript(projects: &Path, key: &str) -> Option<PathBuf> {
    if key.is_empty() || key.contains(['/', '\\']) {
        return None;
    }
    let slugs: Vec<PathBuf> = std::fs::read_dir(projects)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    let exact = slugs
        .iter()
        .map(|dir| dir.join(format!("{key}.jsonl")))
        .find(|p| p.is_file());
    if exact.is_some() || key.len() < 8 {
        return exact;
    }
    slugs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "jsonl")
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with(key))
                && p.is_file()
        })
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

/// Load everything once: transcript, subagents, prefix files, status-line
/// sample and hook spool.
pub fn state(t: &Target) -> Result<State, DiscoverError> {
    let (transcript, info) = resolve(t)?;
    Ok(state_from_prefix(
        &transcript,
        info,
        t.lines.unwrap_or(usize::MAX),
    ))
}

pub fn state_from(transcript: &Path, info: SessionInfo) -> State {
    state_from_prefix(transcript, info, usize::MAX)
}

/// Like [`state_from`] but only the first `n` lines — a point in time.
/// `CCTOP_FAKE_NOW` (epoch ms) moves the clock of a dead session past its
/// last line, for renders of an idle moment.
pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> State {
    Session::open(transcript, info, n).into_state()
}

/// [`state_from`] without the line counts: another session's costs need no git.
pub(crate) fn state_without_git(transcript: &Path, info: SessionInfo) -> State {
    let mut session = Session::open(transcript, info, usize::MAX);
    session.git = None;
    session.servers = None;
    session.into_state()
}

/// One session, read so far: what was read is kept, so the next state costs
/// only what is new. Every state is put together in one order (the
/// transcript, the agents, the team, the spools), so it equals a fresh load
/// of the same files.
pub struct Session {
    transcript: PathBuf,
    /// The registry's word when the session was opened.
    info: SessionInfo,
    /// The lines asked for: all, or a point in time.
    n: usize,
    /// What the transcript's lines say, and nothing else.
    told: State,
    lines: crate::tail::Reader,
    agents: crate::agents::Collector,
    team: crate::team::Collector,
    hooks: crate::hooks::Watcher,
    hook_events: Vec<crate::hooks::HookEvent>,
    /// `~/.claude/history.jsonl` and what it said so far; live sessions only.
    history: Option<(crate::history::Tailer, crate::history::History)>,
    /// Read again only when their files change.
    insights: (Option<crate::insights::Insights>, Option<i64>),
    workflow_records: Vec<crate::workflow_runs::WorkflowRecord>,
    /// None: never asked.
    git: Option<GitLines>,
    /// None for a session without a process or servers, and in the past.
    servers: Option<crate::servers::Servers>,
}

/// Git is asked again this long after the last time when the transcript grew,
const GIT_GREW: Duration = Duration::from_secs(5);
/// and this long after it when nothing did: the person edits too.
const GIT_IDLE: Duration = Duration::from_secs(60);

/// The line counts of the session's files, kept between two states: asking
/// git costs a few processes.
#[derive(Default)]
pub struct GitLines {
    /// For this folder and this first line.
    base: Option<((PathBuf, Option<i64>), Base)>,
    said: Counted,
    read_at: Option<Instant>,
    lines_seen: usize,
}

impl GitLines {
    fn due(&self, now: Instant, lines_seen: usize) -> bool {
        self.read_at.is_none_or(|at| {
            let since = now.saturating_duration_since(at);
            since >= GIT_IDLE || (since >= GIT_GREW && lines_seen != self.lines_seen)
        })
    }

    /// Asks git now, from the folder the session started in.
    pub fn read(&mut self, state: &mut State) {
        let first = state.agg.first_at.as_deref();
        let of = (
            state.session.cwd.clone(),
            first.and_then(crate::metrics::cost::parse_ts_ms),
        );
        let base = match self.base.take().filter(|(was, _)| *was == of) {
            Some((_, base)) => Ok(base),
            None => Base::of(&of.0, of.1),
        };
        crate::files::count_lines(&mut state.files, &base);
        // A base git no longer answers for is looked up again.
        let holds = state.files.counts.is_answer();
        self.base = base.ok().filter(|_| holds).map(|b| (of, b));
        self.said = state.files.counted();
        self.read_at = Some(Instant::now());
        self.lines_seen = state.lines_seen;
    }

    /// The counts for `state`: asked when it is time, else as they were.
    fn apply(&mut self, state: &mut State) {
        state.files.apply_counted(&self.said);
        if self.due(Instant::now(), state.lines_seen) || state.files.has_uncounted_edit() {
            self.read(state);
        }
    }
}

impl Session {
    /// Reads the transcript's first `n` lines.
    pub fn open(transcript: &Path, info: SessionInfo, n: usize) -> Session {
        #[cfg(test)]
        tests::LOADS.with(|l| l.borrow_mut().push(transcript.to_path_buf()));
        let mut told = State::new(crate::metrics::Pricing::load());
        told.session = info.clone();
        told.transcript = Some(transcript.to_path_buf());
        let mut session = Session {
            transcript: transcript.to_path_buf(),
            n,
            told,
            lines: crate::tail::Reader::new(transcript),
            agents: Default::default(),
            team: Default::default(),
            hooks: crate::hooks::Watcher::new(&crate::status::cctop_dir(), &info.session_id),
            hook_events: Vec::new(),
            history: crate::history::default_path()
                .filter(|_| info.pid.is_some())
                .map(|p| (crate::history::Tailer::new(&p), Default::default())),
            insights: Default::default(),
            workflow_records: Vec::new(),
            git: (n == usize::MAX).then(GitLines::default),
            servers: (n == usize::MAX)
                .then(|| crate::servers::Servers::of(&crate::status::cctop_dir(), &info))
                .flatten(),
            info,
        };
        let _ = session.read_lines();
        session
    }

    fn read_lines(&mut self) -> Result<(), crate::tail::Rewound> {
        let (told, n) = (&mut self.told, self.n);
        if told.lines_seen >= n {
            return Ok(());
        }
        self.lines.read(|line| {
            told.apply(&line);
            if told.lines_seen < n {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
    }

    /// Reads on, for the session as the registry lists it now. False when
    /// what was read no longer holds and the session has to be opened again:
    /// another session, a transcript that was rewritten, other prices.
    pub fn read_on(&mut self, transcript: &Path, info: &SessionInfo) -> bool {
        let same = SessionInfo {
            name: info.name.clone(),
            status: info.status,
            status_since_ms: info.status_since_ms,
            alive: info.alive,
            ..self.info.clone()
        };
        if self.transcript != transcript
            || same != *info
            || self.lines.is_replaced()
            || self.told.cost.pricing().fingerprint()
                != crate::metrics::Pricing::load().fingerprint()
            || self.read_lines().is_err()
        {
            return false;
        }
        self.told.session.name = info.name.clone();
        self.told.session.status = info.status;
        self.told.session.status_since_ms = info.status_since_ms;
        self.told.session.alive = info.alive;
        true
    }

    /// The transcript it reads.
    pub fn transcript(&self) -> &Path {
        &self.transcript
    }

    /// The state now, with everything read so far kept.
    pub fn state(&mut self) -> State {
        let told = self.told.clone();
        self.complete(told)
    }

    pub fn into_state(mut self) -> State {
        let told = std::mem::take(&mut self.told);
        self.complete(told)
    }

    /// What stands beside the transcript: subagents, prefix files, the
    /// status-line sample, the spools and the account's files.
    fn complete(&mut self, mut state: State) -> State {
        let transcript = self.transcript.clone();
        let session_dir = transcript.with_extension("");
        // The override first: whether the clock moves decides its step
        // (src/clock.rs), and the collectors below read the shown clock.
        state.clock_override = std::env::var_os("CCTOP_FAKE_NOW").is_some();
        state.set_clock(crate::app::now_ms());
        state.merge_agents(&self.agents.read(&session_dir));
        state.workflow_journals = crate::agents::workflow_journals(&session_dir.join("subagents"));
        self.workflow_records = crate::workflow_runs::read_records(
            &session_dir,
            &state.workflow_journals,
            &self.workflow_records,
        );
        state.workflow_records = self.workflow_records.clone();
        if let Some(teams) = crate::agents::teams_dir() {
            state.teammates = crate::agents::teammates(&teams, &state.session.session_id);
        }
        state.note_end();
        state.team = read_team(&mut self.team, &transcript, &state);
        if let Some(t) = state.team.as_mut() {
            t.note_idle_from_spools(
                &crate::hooks::spool_dir(&crate::status::cctop_dir()),
                &mut std::collections::HashMap::new(),
            );
        }
        state.sync_teammate_idle();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let cwd = state.session.cwd.clone();
        state.prefix.scan(&cwd, home.as_deref());
        // Git knows the files as they are now: never for a point in time.
        if let Some(git) = &mut self.git {
            git.apply(&mut state);
        }
        let status = crate::status::Watcher::new(&state.session.session_id);
        if let Some(s) = status.latest.as_ref() {
            state.apply_status(s, &status.series_5h);
        }
        // The pane's spool describes the window now: never for a point in time
        // (`--lines`) or a fixture file (no session id).
        if self.n == usize::MAX && !state.session.session_id.is_empty() {
            if let Some(s) = crate::context_spool::read(&state.session.session_id) {
                state.apply_context_spool(s);
            }
        }
        // Account facts only for a session of this machine, never for a fixture
        // file (the pane fixtures are generated from one).
        if state.session.pid.is_some() {
            if let Some(v) = crate::claude_home::read() {
                state.apply_claude_home(&v);
            }
            state.load_autocompact();
            state.load_hooks_missing();
            if let Some(dir) = crate::insights::default_dir() {
                (state.insights, state.insights_mtime) = self.insights.clone();
                state.refresh_insights(&dir);
                self.insights = (state.insights.clone(), state.insights_mtime);
            }
        }
        state.load_pane_facts();
        self.hook_events.extend(self.hooks.poll());
        for ev in &self.hook_events {
            state.apply_hook(ev);
        }
        if self.n == usize::MAX {
            servers_and_tasks(&mut state, self.servers.as_mut());
        }
        // The person's slash commands and paste sizes for a live session.
        if let Some((rows, history)) = &mut self.history {
            let (id, cwd) = (&state.session.session_id, &state.session.cwd);
            history.absorb(&rows.poll(), id, cwd);
            state.history = history.clone();
        }
        // Your last-7-days medians are an account fact too: never beside a
        // fixture file, so its query output is the same on every machine. Read
        // from the cache as it is; a stale one is recomputed behind us, since a
        // compute inline outlasts the pane's timeout (issue #15).
        if state.session.pid.is_some() {
            state.baseline =
                crate::baseline::load_or_refresh(&crate::status::cctop_dir(), state.now_ms, || {
                    spawn_detached("baseline-refresh")
                });
        }
        // Settled again: the end of the session, the hooks and the status
        // line can change whether someone is waited for, and so the step.
        state.set_clock(state.now_ms);
        state
    }
}

/// The whole session last asked for, kept between two questions (`cctop mcp`).
#[derive(Default)]
pub struct Kept(Option<Session>);

impl Kept {
    /// What [`state`] answers for a whole session, reading only what is new
    /// when it is the session asked for last.
    pub fn state(&mut self, t: &Target) -> Result<State, DiscoverError> {
        let (transcript, info) = resolve(t)?;
        if !self
            .0
            .as_mut()
            .is_some_and(|s| s.read_on(&transcript, &info))
        {
            self.0 = None;
        }
        let session = self
            .0
            .get_or_insert_with(|| Session::open(&transcript, info, usize::MAX));
        Ok(session.state())
    }

    /// The transcript the kept session reads, once one was opened.
    pub fn transcript(&self) -> Option<&Path> {
        self.0.as_ref().map(Session::transcript)
    }
}

/// The running binary, when it is `cctop` itself: a test binary is not.
pub(crate) fn own_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.file_stem().is_some_and(|s| s == "cctop").then_some(exe)
}

/// `cctop <command>`, detached in its own process group so a caller killed at
/// its timeout does not take the work with it. Only from `cctop` itself.
pub(crate) fn spawn_detached(command: &str) -> Option<u32> {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(own_exe()?)
        .arg(command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
        .map(|mut child| {
            let pid = child.id();
            // An engine lives on: unwaited, the ended child would stay in the
            // process table, and its lock would seem to be held for ever.
            std::thread::spawn(move || child.wait());
            pid
        })
}

/// What `cctop run` samples while it shows a session: the servers that have a
/// process or had one, and the background tasks.
pub(crate) fn servers_and_tasks(state: &mut State, servers: Option<&mut crate::servers::Servers>) {
    if let Some(servers) = servers.filter(|_| state.session.alive) {
        state.procs = servers.look(&crate::procs::Ps, state.now_ms);
    }
    if !state.session.session_id.is_empty() {
        let dir = crate::tasks::dir_for(&state.session.session_id);
        state.refresh_tasks(dir.map_or(Vec::new(), |d| crate::tasks::load(&d)));
    }
}

/// The lead as the team collector sees it: its id from the registry, or
/// from its own lines for a fixture or an archived transcript.
pub fn team_lead(transcript: &Path, state: &State) -> crate::team::Lead {
    let session_id = if state.session.session_id.is_empty() {
        state.agg.session_id.clone().unwrap_or_default()
    } else {
        state.session.session_id.clone()
    };
    crate::team::Lead {
        session_id,
        transcript: transcript.to_path_buf(),
        started_at_ms: state.session.started_at_ms.or_else(|| {
            state
                .agg
                .turns
                .first()
                .and_then(|t| t.started_at.as_deref())
                .and_then(crate::metrics::cost::parse_ts_ms)
        }),
        alive: state.session.alive,
    }
}

/// The team the transcript's session leads, read once: `<stem>/teammates/`
/// and `<stem>.team.json` beside a fixture, the team directory and the
/// project directories for a live or archived session.
pub fn load_team(transcript: &Path, state: &State) -> Option<crate::team::Team> {
    read_team(&mut Default::default(), transcript, state)
}

fn read_team(
    team: &mut crate::team::Collector,
    transcript: &Path,
    state: &State,
) -> Option<crate::team::Team> {
    let lead = team_lead(transcript, state);
    let name = crate::team::team_name(&lead.session_id)?;
    let teams = crate::agents::teams_dir();
    let layout = crate::team::Layout::for_transcript(transcript, Some(&name), teams.as_deref());
    let projects = crate::baseline::default_projects_dir();
    team.read(
        &lead,
        &layout,
        &state.tools.agent_spawns,
        projects.as_deref(),
        state.cost.pricing(),
        state.clock_ms(),
    )
}

/// Fixtures at another Claude Code version, for tests whose answer depends
/// on it. The committed fixtures are never edited.
#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::ui::state::{SessionInfo, State};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// A temporary copy of `fixtures/<name>.jsonl` (and its subagent folder)
    /// whose every `"version":"…"` is `version`; deleted on drop.
    pub struct AtVersion {
        pub dir: PathBuf,
        pub path: PathBuf,
    }

    impl AtVersion {
        pub fn new(name: &str, version: &str) -> AtVersion {
            let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
            let dir = std::env::temp_dir().join(format!(
                "cctop-ut-at-version-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let re = regex::Regex::new(r#""version":"[^"]*""#).unwrap();
            let text = std::fs::read_to_string(fixtures.join(format!("{name}.jsonl"))).unwrap();
            let path = dir.join(format!("{name}.jsonl"));
            let with = format!(r#""version":"{version}""#);
            std::fs::write(&path, re.replace_all(&text, with.as_str()).as_ref()).unwrap();
            let sub = fixtures.join(name);
            if sub.is_dir() {
                copy_dir(&sub, &dir.join(name));
            }
            AtVersion { dir, path }
        }
    }

    impl Drop for AtVersion {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let target = to.join(e.file_name());
            if e.path().is_dir() {
                copy_dir(&e.path(), &target);
            } else {
                std::fs::copy(e.path(), target).unwrap();
            }
        }
    }

    /// Fixture `name` loaded as if Claude Code `version` had written it.
    /// Keep the guard alive as long as the state's files are needed.
    pub fn state_at(name: &str, version: &str) -> (AtVersion, State) {
        let at = AtVersion::new(name, version);
        let s = super::state_from(&at.path, SessionInfo::from_fixture(&at.path));
        (at, s)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::time::SystemTime;

    thread_local! {
        /// The transcripts [`state_from_prefix`] loaded on this thread
        /// (each test runs on its own).
        pub(crate) static LOADS: std::cell::RefCell<Vec<PathBuf>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    #[test]
    fn kept_names_its_transcript() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let target = Target {
            session: Some(path.to_string_lossy().into_owned()),
            ..Target::default()
        };
        let mut kept = Kept::default();
        assert_eq!(kept.transcript(), None);
        kept.state(&target).unwrap();
        assert_eq!(kept.transcript(), Some(path.as_path()));
    }

    #[test]
    fn git_is_asked_when_the_session_grew_or_a_minute_passed() {
        let t0 = Instant::now();
        let after = |s: u64| t0 + Duration::from_secs(s);
        let mut git = GitLines::default();
        assert!(git.due(t0, 7), "the first time");
        git.read_at = Some(t0);
        git.lines_seen = 7;
        assert!(!git.due(after(10), 7), "nothing new");
        assert!(!git.due(after(2), 8), "too soon");
        assert!(git.due(after(5), 8));
        assert!(git.due(after(60), 7), "the person edits too");
    }

    #[test]
    fn a_kept_session_is_opened_once_and_reads_on_until_its_file_is_replaced() {
        let dir = std::env::temp_dir().join(format!("cctop-load-kept-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let line = |n: usize| format!("{{\"type\":\"custom-title\",\"customTitle\":\"{n}\"}}\n");
        fs::write(&path, line(1)).unwrap();
        let target = Target {
            session: Some(path.to_string_lossy().into_owned()),
            ..Target::default()
        };
        let loads = || LOADS.with(|l| l.borrow().len());
        let before = loads();
        let mut kept = Kept::default();
        assert_eq!(kept.state(&target).unwrap().lines_seen, 1);
        for n in 2..5 {
            let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
            std::io::Write::write_all(&mut f, line(n).as_bytes()).unwrap();
            assert_eq!(kept.state(&target).unwrap().lines_seen, n);
        }
        assert_eq!(loads() - before, 1);
        // Shorter in place, then another file under the same name: read again.
        fs::write(&path, line(9)).unwrap();
        assert_eq!(kept.state(&target).unwrap().lines_seen, 1);
        fs::write(dir.join("next"), [line(1), line(2), line(3)].concat()).unwrap();
        fs::rename(dir.join("next"), &path).unwrap();
        assert_eq!(kept.state(&target).unwrap().lines_seen, 3);
        assert_eq!(loads() - before, 3);
        // Rewritten in place, same inode, longer than what was read: read
        // again, never on from the old offset into the new content.
        fs::write(&path, [line(5), line(6), line(7), line(8)].concat()).unwrap();
        assert_eq!(kept.state(&target).unwrap().lines_seen, 4);
        assert_eq!(loads() - before, 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_transcript_path_under_projects_keeps_its_session_id() {
        let root = projects("path");
        let p = root.join("-Users-me-code-one").join(format!("{A}.jsonl"));
        let info = real_transcript_info_in(&p, None, Some(root.clone())).unwrap();
        assert_eq!(info.session_id, A);
        assert!(!info.alive);
        // A fixture elsewhere stays a fixture.
        let fixture = std::env::temp_dir().join("cctop-load-fixture.jsonl");
        fs::write(&fixture, "{}\n").unwrap();
        assert!(real_transcript_info_in(&fixture, None, Some(root)).is_none());
        // No registry entry, no projects dir: nothing to say.
        assert!(real_transcript_info_in(&p, None, None).is_none());
    }

    #[test]
    fn a_transcript_path_naming_a_live_registry_session_reads_its_registry_entry() {
        let root = projects("live");
        let reg = root.join("sessions");
        fs::create_dir_all(&reg).unwrap();
        let pid = std::process::id();
        // A live entry for A (this test process), and a dead one for B.
        fs::write(
            reg.join(format!("{pid}.json")),
            format!(
                r#"{{"pid":{pid},"sessionId":"{A}","cwd":"/tmp/live","status":"busy","startedAt":1}}"#
            ),
        )
        .unwrap();
        fs::write(
            reg.join("4194000.json"),
            format!(r#"{{"pid":4194000,"sessionId":"{B}","cwd":"/tmp/dead","startedAt":1}}"#),
        )
        .unwrap();
        let p = root.join("-Users-me-code-one").join(format!("{A}.jsonl"));
        // The live branch wins even without a projects dir.
        let info = real_transcript_info_in(&p, Some(reg.clone()), None).unwrap();
        assert_eq!(info.session_id, A);
        assert!(info.alive);
        assert_eq!(info.pid, Some(pid));
        // A dead entry is not live: B falls through to the projects branch
        // (an ended session) or, without one, to nothing.
        let dead = root.join("-Users-me-code-two").join(format!("{B}.jsonl"));
        assert!(real_transcript_info_in(&dead, Some(reg.clone()), None).is_none());
        let ended = real_transcript_info_in(&dead, Some(reg), Some(root)).unwrap();
        assert!(!ended.alive);
    }

    #[test]
    fn a_missing_transcript_path_resolves_by_its_stem_through_the_registry() {
        struct NoEnv;
        impl discover::Env for NoEnv {
            fn tmux_panes(&self) -> Vec<(String, u32)> {
                Vec::new()
            }
            fn tty_of(&self, _: u32) -> Option<String> {
                None
            }
            fn is_alive(&self, _: &crate::registry::Session) -> bool {
                true
            }
        }
        let root = projects("missing");
        let reg = root.join("sessions");
        fs::create_dir_all(&reg).unwrap();
        fs::write(
            reg.join("4194001.json"),
            format!(r#"{{"pid":4194001,"sessionId":"{A}","cwd":"/tmp/fresh","startedAt":1}}"#),
        )
        .unwrap();
        // The transcript is not written yet: the file does not exist.
        let p = root.join("-x").join(format!("{A}.jsonl"));
        assert!(!p.exists());
        let key = session_key(p.to_str().unwrap());
        assert_eq!(key, A);
        let q = Query {
            session: Some(key),
            ..Query::default()
        };
        let s = discover::resolve(&crate::registry::list(&reg), &q, &NoEnv).unwrap();
        assert_eq!(s.session_id, A);
        // An existing file and a plain id are left alone.
        let there = root.join("-Users-me-code-one").join(format!("{A}.jsonl"));
        assert_eq!(
            session_key(there.to_str().unwrap()),
            there.to_str().unwrap()
        );
        assert_eq!(session_key(A), A);
    }

    const A: &str = "b34fc081-f0e9-48ae-9c1a-552587db6403";
    const B: &str = "b34fc081-0000-4000-8000-000000000000";

    // `~/.claude/projects` with two project slugs: A in the first, an older
    // B sharing A's first eight characters in the second, plus decoys.
    fn projects(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("cctop-load-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let one = root.join("-Users-me-code-one");
        let two = root.join("-Users-me-code-two");
        fs::create_dir_all(&one).unwrap();
        fs::create_dir_all(&two).unwrap();
        fs::write(one.join(format!("{A}.jsonl")), "{}\n").unwrap();
        fs::write(two.join(format!("{B}.jsonl")), "{}\n").unwrap();
        // The subagent directory named like a session is not a transcript.
        fs::create_dir_all(two.join(A)).unwrap();
        // A stray file at the top level is not a project.
        fs::write(root.join(format!("{A}.jsonl")), "{}\n").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::open(two.join(format!("{B}.jsonl")))
            .unwrap()
            .set_modified(old)
            .unwrap();
        root
    }

    #[test]
    fn archived_transcript_finds_the_full_id_in_any_project() {
        let root = projects("exact");
        let found = archived_transcript(&root, A).unwrap();
        assert_eq!(
            found,
            root.join("-Users-me-code-one").join(format!("{A}.jsonl"))
        );
        assert_eq!(
            archived_transcript(&root, B)
                .unwrap()
                .parent()
                .unwrap()
                .file_name()
                .unwrap(),
            "-Users-me-code-two"
        );
        assert_eq!(
            archived_transcript(&root, "c0ffee00-0000-4000-8000-000000000000"),
            None
        );
    }

    #[test]
    fn archived_transcript_takes_a_prefix_of_eight_and_prefers_the_newest() {
        let root = projects("prefix");
        // Both transcripts start with the eight characters; A is the newer.
        let found = archived_transcript(&root, "b34fc081").unwrap();
        assert!(found.ends_with(format!("{A}.jsonl")), "{}", found.display());
        assert!(archived_transcript(&root, "b34fc081-0000")
            .unwrap()
            .ends_with(format!("{B}.jsonl")));
        // Shorter than eight: no prefix search, as `--session` itself.
        assert_eq!(archived_transcript(&root, "b34fc08"), None);
        assert_eq!(archived_transcript(&root, ""), None);
        // A path is never a key.
        assert_eq!(archived_transcript(&root, "../-Users-me-code-one/x"), None);
        assert_eq!(archived_transcript(&root.join("missing"), A), None);
    }

    #[test]
    fn a_fixture_finds_its_team_beside_the_file_and_the_others_none() {
        // `--session fixtures/session-d.jsonl`: `session-d/teammates/` and
        // `session-d.team.json` are found the way A's `subagents/` is.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let d = root.join("session-d.jsonl");
        let state = state_from(&d, SessionInfo::from_fixture(&d));
        let team = state.team.as_ref().expect("fixture D leads a team");
        assert_eq!(team.name, "session-afd065d3");
        assert_eq!(team.source, crate::team::Source::Config);
        assert_eq!(team.members.len(), 3);
        assert_eq!(team.read(), 2);
        assert_eq!(team.looked_in.len(), 1);
        assert!(team.looked_in[0].ends_with("session-d/teammates"));
        assert!(
            state.teammates.is_empty(),
            "Panel 6's config list needs a registry id"
        );
        let lead = team_lead(&d, &state);
        assert_eq!(lead.session_id, "afd065d3-054a-5984-b05e-c46a3fa0a9ca");
        assert!(lead.started_at_ms.is_some());
        assert!(!lead.alive);
        for name in ["session-a", "session-b", "session-c"] {
            let p = root.join(format!("{name}.jsonl"));
            let s = state_from(&p, SessionInfo::from_fixture(&p));
            assert!(s.team.is_none(), "{name} leads no team");
        }
    }

    #[test]
    fn from_transcript_is_an_ended_session_named_by_its_id() {
        let info = SessionInfo::from_transcript(&PathBuf::from(format!("/x/-slug/{A}.jsonl")));
        assert_eq!(info.session_id, A);
        assert_eq!(info.name, "b34fc081");
        assert!(!info.alive);
        assert_eq!(info.pid, None);
        assert!(info.cwd.as_os_str().is_empty(), "the lines fill the cwd");
    }
}
