//! The MCP servers of a running session, as `cctop run`, `cctop query` and
//! the pane's engine count them: which have a process, and which had one and
//! have none now. One answer cannot know the second, so the last look is kept
//! in `~/.cctop/servers/<session>.json` (names, pids, memory; no command
//! line), and with it a look at the process table, which costs a tenth of a
//! second, is taken at most every [`EVERY_MS`] outside the TUI.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::procs::{McpConfig, McpServer, ProcessTable, Sampler, Snapshot};
use crate::ui::state::SessionInfo;

/// The age from which a kept look is taken again.
const EVERY_MS: i64 = 30_000;

/// What a look at the process table said.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Seen {
    /// The session's process: under another one all of it is void.
    pid: u32,
    started_at_ms: Option<i64>,
    at_ms: i64,
    mcp: Vec<McpServer>,
    stopped: Vec<String>,
}

pub struct Servers {
    path: PathBuf,
    configs: BTreeMap<String, McpConfig>,
    last: Seen,
}

pub fn dir(home: &Path) -> PathBuf {
    home.join("servers")
}

impl Servers {
    /// None for a session without a process, a plain id or a configured server.
    pub fn of(home: &Path, session: &SessionInfo) -> Option<Servers> {
        let is_safe = crate::status::is_safe_session_id(&session.session_id);
        let pid = session.pid.filter(|_| is_safe)?;
        let configs = crate::procs::mcp_configs(&session.cwd);
        if configs.is_empty() {
            return None;
        }
        let mut servers = Servers {
            path: dir(home).join(format!("{}.json", session.session_id)),
            configs,
            last: Seen {
                pid,
                started_at_ms: session.started_at_ms,
                ..Default::default()
            },
        };
        servers.read();
        Some(servers)
    }

    /// The kept look, when it is of this process.
    fn read(&mut self) {
        let text = std::fs::read(&self.path).unwrap_or_default();
        let kept = serde_json::from_slice::<Seen>(&text).ok();
        let is_ours = |s: &Seen| {
            s.pid == self.last.pid
                && s.started_at_ms == self.last.started_at_ms
                && s.at_ms >= self.last.at_ms
        };
        if let Some(kept) = kept.filter(is_ours) {
            self.last = kept;
        }
    }

    fn write(&self) {
        let Some(dir) = self.path.parent() else {
            return;
        };
        if let (Ok(()), Ok(text)) = (std::fs::create_dir_all(dir), serde_json::to_vec(&self.last)) {
            let _ = crate::status::replace(&self.path, &text);
        }
    }

    /// The TUI's own look, every second: says in `snap` which servers have
    /// stopped, and keeps what is new for the others.
    pub fn note(&mut self, snap: &mut Snapshot, now_ms: i64) {
        // Without the session's process the table says nothing of its servers.
        if snap.main.is_none() {
            return;
        }
        let before = std::mem::take(&mut self.last);
        for m in &mut snap.mcp {
            let was = before.mcp.iter().find(|b| b.name == m.name);
            m.restarts = m.restarts.max(match was {
                Some(b) if b.pid == m.pid => b.restarts,
                Some(b) => b.restarts + 1,
                None => 0,
            });
        }
        let had = before.mcp.iter().map(|m| &m.name).chain(&before.stopped);
        let gone = had.filter(|n| snap.mcp_missing.contains(n));
        snap.mcp_stopped = gone.cloned().collect();
        snap.mcp_stopped.sort();
        snap.mcp_stopped.dedup();
        let processes = |all: &[McpServer]| -> Vec<(String, u32, u32)> {
            let of = |m: &McpServer| (m.name.clone(), m.pid, m.restarts);
            all.iter().map(of).collect()
        };
        let is_news = before.at_ms == 0
            || processes(&before.mcp) != processes(&snap.mcp)
            || before.stopped != snap.mcp_stopped;
        self.last = Seen {
            at_ms: now_ms,
            mcp: snap.mcp.clone(),
            stopped: snap.mcp_stopped.clone(),
            ..before
        };
        if is_news {
            self.write();
        }
    }

    /// The servers for one answer: as they were last seen, by whomever, or
    /// after a look of its own.
    pub fn look(&mut self, table: &dyn ProcessTable, now_ms: i64) -> Snapshot {
        self.read();
        if !(0..EVERY_MS).contains(&(now_ms - self.last.at_ms)) {
            let mut snap = Sampler::default().snapshot(table, self.last.pid, &self.configs);
            let before = self.last.mcp.clone();
            for m in &mut snap.mcp {
                m.started_ms = Some(now_ms - m.elapsed_s as i64 * 1000);
                // A server's memory is never quite still: an answer that
                // moves with it would be a new one at every look.
                let was = before.iter().find(|b| b.pid == m.pid);
                if let Some(b) = was.filter(|b| m.rss_bytes.abs_diff(b.rss_bytes) < b.rss_bytes / 8)
                {
                    m.rss_bytes = b.rss_bytes;
                }
            }
            self.note(&mut snap, now_ms);
            if snap.main.is_none() {
                return Snapshot::default();
            }
            self.write();
        }
        Snapshot {
            mcp: self.last.mcp.clone(),
            mcp_stopped: self.last.stopped.clone(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procs::Proc;
    use std::cell::RefCell;

    /// A table that counts who looks.
    #[derive(Default)]
    struct Table(RefCell<Vec<Proc>>, RefCell<usize>);
    impl ProcessTable for Table {
        fn all(&self) -> Vec<Proc> {
            *self.1.borrow_mut() += 1;
            self.0.borrow().clone()
        }
    }

    fn proc(pid: u32, ppid: u32, cmd: &str, rss_mb: u64) -> Proc {
        Proc {
            pid,
            ppid,
            cpu_pct: 0.0,
            rss_bytes: rss_mb << 20,
            elapsed_s: 60,
            cmdline: cmd.into(),
        }
    }

    struct Home(PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn home(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("cctop-ut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Home(dir)
    }

    /// Of session `s`, whose process 100 started at `started`.
    fn servers(home: &Home, started: i64) -> Servers {
        let config = |name: &str| {
            let c = McpConfig {
                command: format!("/bin/{name}-mcp"),
                args: Vec::new(),
            };
            (name.to_string(), c)
        };
        let mut s = Servers {
            path: dir(&home.0).join("s.json"),
            configs: ["github", "linear", "never"].map(config).into(),
            last: Seen {
                pid: 100,
                started_at_ms: Some(started),
                ..Default::default()
            },
        };
        s.read();
        s
    }

    fn table() -> Table {
        let t = Table::default();
        *t.0.borrow_mut() = vec![
            proc(100, 1, "claude", 500),
            proc(101, 100, "github-mcp", 40),
            proc(102, 100, "linear-mcp", 40),
        ];
        t
    }

    fn names(s: &Snapshot) -> Vec<&str> {
        s.mcp.iter().map(|m| m.name.as_str()).collect()
    }

    const T: i64 = 1_000_000;

    #[test]
    fn a_session_id_with_a_path_in_it_keeps_no_look() {
        let home = home("servers-id");
        std::fs::create_dir_all(&home.0).unwrap();
        let config = r#"{"mcpServers":{"github":{"command":"/bin/github-mcp"}}}"#;
        std::fs::write(home.0.join(".mcp.json"), config).unwrap();
        let of = |id: &str| {
            let session = SessionInfo {
                session_id: id.into(),
                pid: Some(100),
                cwd: home.0.clone(),
                ..Default::default()
            };
            Servers::of(&home.0, &session).is_some()
        };
        assert!(of("plain-1"));
        assert!(!of("../escape") && !of(""));
    }

    #[test]
    fn a_stopped_server_stays_stopped_until_it_runs_again() {
        let (home, t) = (home("servers-stopped"), table());
        let look = |at| servers(&home, 1).look(&t, at);
        assert_eq!(names(&look(T)), ["github", "linear"]);
        assert!(look(T).mcp_stopped.is_empty(), "never seen is not stopped");
        t.0.borrow_mut().remove(1);
        for n in 1..=3 {
            let s = look(T + n * EVERY_MS);
            assert_eq!(
                (names(&s), &s.mcp_stopped[..]),
                (vec!["linear"], &["github".to_string()][..])
            );
        }
        t.0.borrow_mut().push(proc(109, 100, "github-mcp", 40));
        let s = look(T + 4 * EVERY_MS);
        assert_eq!((names(&s).len(), s.mcp_stopped.len()), (2, 0));
        // Another process of the same session begins anew.
        t.0.borrow_mut().pop();
        assert!(servers(&home, 2)
            .look(&t, T + 5 * EVERY_MS)
            .mcp_stopped
            .is_empty());
    }

    #[test]
    fn a_look_is_kept_for_a_while_and_memory_stands_still() {
        let (home, t) = (home("servers-kept"), table());
        let look = |at| servers(&home, 1).look(&t, at);
        let first = look(T);
        t.0.borrow_mut()[1].rss_bytes += 1 << 20;
        assert_eq!(look(T + EVERY_MS - 1), first);
        assert_eq!(*t.1.borrow(), 1);
        assert_eq!(look(T + EVERY_MS).mcp[0].rss_bytes, first.mcp[0].rss_bytes);
        assert_eq!(*t.1.borrow(), 2);
        t.0.borrow_mut()[1].rss_bytes = 90 << 20;
        let grown = look(T + 2 * EVERY_MS);
        assert_eq!(grown.mcp[0].rss_bytes, 90 << 20);
        // A new process under the name is a restart.
        t.0.borrow_mut()[1].pid = 111;
        assert_eq!(look(T + 3 * EVERY_MS).mcp[0].restarts, 1);
        assert_eq!(look(T + 4 * EVERY_MS).mcp[0].restarts, 1);
    }

    /// The TUI sees a server stop within a second; an answer after it knows.
    #[test]
    fn what_the_tui_saw_the_query_says() {
        let (home, t) = (home("servers-tui"), table());
        let (mut tui, mut sampler) = (servers(&home, 1), Sampler::default());
        let mut tick = |at| {
            let mut snap = sampler.snapshot(&t, 100, &tui.configs);
            tui.note(&mut snap, at);
            snap
        };
        assert!(tick(T).mcp_stopped.is_empty());
        t.0.borrow_mut().remove(2);
        for n in 1..5 {
            assert_eq!(tick(T + n * 1_000).mcp_stopped, ["linear"]);
        }
        let looks = *t.1.borrow();
        assert_eq!(
            servers(&home, 1).look(&t, T + 2_000).mcp_stopped,
            ["linear"]
        );
        assert_eq!(*t.1.borrow(), looks);
        // The session's process is gone, or `ps` failed: nothing is said.
        t.0.borrow_mut().clear();
        assert!(tick(T + 6_000).mcp_stopped.is_empty());
        let after = servers(&home, 1).look(&t, T + 90_000);
        assert_eq!(after, Snapshot::default());
    }
}
