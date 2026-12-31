//! Session registry: `~/.claude/sessions/<pid>.json`, one file per running
//! Claude Code process. Read-only.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Whether the session's main loop is currently busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Busy,
    Idle,
    /// Any value cctop does not know; kept verbatim in [`Session::status_raw`].
    Other,
}

/// One registry entry. Unknown fields are ignored so newer Claude Code
/// versions never break parsing.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub pid: u32,
    pub session_id: String,
    pub cwd: PathBuf,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "status", default)]
    pub status_raw: String,
    /// Unix epoch milliseconds.
    #[serde(default)]
    pub started_at: u64,
    /// Unix epoch milliseconds.
    #[serde(default)]
    pub updated_at: u64,
    /// Unix epoch milliseconds when `status` last changed: how long the
    /// session has been idle or busy.
    #[serde(default)]
    pub status_updated_at: u64,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub messaging_socket_path: Option<PathBuf>,
    /// Registry file this entry was read from.
    #[serde(skip)]
    pub path: PathBuf,
}

impl Session {
    pub fn status(&self) -> Status {
        match self.status_raw.as_str() {
            "busy" => Status::Busy,
            "idle" => Status::Idle,
            _ => Status::Other,
        }
    }

    /// True when a process with this pid exists (`kill(pid, 0)` semantics).
    /// `EPERM` counts as alive: the process is there, we just may not signal it.
    pub fn is_alive(&self) -> bool {
        pid_alive(self.pid)
    }
}

/// True when a process with `pid` exists (see [`Session::is_alive`]).
pub fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    // SAFETY: kill with signal 0 performs no action; it only checks existence
    // and permissions, and has no memory-safety preconditions.
    let rc = unsafe { libc::kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Default registry directory: `~/.claude/sessions`.
pub fn default_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".claude").join("sessions"))
}

/// Read every `*.json` file in `dir`. Malformed files are skipped with a
/// warning on stderr; a missing directory yields an empty list.
pub fn list(dir: &Path) -> Vec<Session> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut sessions: Vec<Session> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| match read_one(&p) {
            Ok(s) => Some(s),
            Err(err) => {
                eprintln!("cctop: skipping {}: {err}", p.display());
                None
            }
        })
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    sessions
}

/// The ids of the sessions a running process holds, over several registries.
/// A missing folder holds none.
pub fn live_ids_in(dirs: &[PathBuf]) -> HashSet<String> {
    dirs.iter()
        .flat_map(|d| list(d))
        .filter(Session::is_alive)
        .map(|s| s.session_id)
        .collect()
}

/// [`live_ids_in`] the default registry and the one under `CLAUDE_CONFIG_DIR`,
/// which a hook inherits from its session.
pub fn live_ids() -> HashSet<String> {
    let configured =
        std::env::var_os("CLAUDE_CONFIG_DIR").map(|d| PathBuf::from(d).join("sessions"));
    live_ids_in(
        &default_dir()
            .into_iter()
            .chain(configured)
            .collect::<Vec<_>>(),
    )
}

fn read_one(path: &Path) -> anyhow::Result<Session> {
    let text = std::fs::read_to_string(path)?;
    let mut s: Session = serde_json::from_str(&text)?;
    // The id names files under `~/.cctop`, so one that is not a plain name is refused here.
    anyhow::ensure!(
        crate::status::is_safe_session_id(&s.session_id),
        "the session id is not a plain name"
    );
    s.path = path.to_path_buf();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sessions")
    }

    #[test]
    fn lists_valid_files_and_skips_malformed() {
        let sessions = list(&fixtures());
        let mut names: Vec<_> = sessions.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["cctop-46", "old-1", "shop-3"]);
    }

    #[test]
    fn a_session_id_with_a_path_in_it_is_skipped() {
        let dir = std::env::temp_dir().join(format!("cctop-registry-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, id) in ["../../escape", "a/b", "..", "", "plain-1"]
            .iter()
            .enumerate()
        {
            let v = serde_json::json!({"pid": 1, "sessionId": id, "cwd": "/x"});
            std::fs::write(dir.join(format!("{i}.json")), v.to_string()).unwrap();
        }
        let ids: Vec<_> = list(&dir).into_iter().map(|s| s.session_id).collect();
        assert_eq!(ids, ["plain-1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newest_first() {
        let sessions = list(&fixtures());
        assert_eq!(sessions[0].name, "cctop-46");
        assert_eq!(sessions.last().unwrap().name, "old-1");
    }

    #[test]
    fn parses_fields_and_status() {
        let sessions = list(&fixtures());
        let busy = sessions.iter().find(|s| s.name == "cctop-46").unwrap();
        assert_eq!(busy.pid, 86143);
        assert_eq!(busy.session_id, "101881e8-ea16-afea-db72-aaf463ae0aec");
        assert_eq!(busy.cwd, PathBuf::from("/home/user/code/cctop"));
        assert_eq!(busy.status(), Status::Busy);
        assert_eq!(busy.version, "2.1.269");
        assert_eq!(busy.kind, "interactive");
        assert_eq!(
            busy.messaging_socket_path.as_deref(),
            Some(Path::new("/tmp/cc-socks/86143.sock"))
        );
        assert_eq!(busy.started_at, 1789151862854);
        let idle = sessions.iter().find(|s| s.name == "shop-3").unwrap();
        assert_eq!(idle.status(), Status::Idle);
        let old = sessions.iter().find(|s| s.name == "old-1").unwrap();
        assert!(old.messaging_socket_path.is_none());
    }

    #[test]
    fn dead_pid_is_not_alive() {
        let sessions = list(&fixtures());
        let old = sessions.iter().find(|s| s.name == "old-1").unwrap();
        assert!(!old.is_alive(), "pid 4194000 must not exist");
    }

    #[test]
    fn own_pid_is_alive() {
        assert!(pid_alive(std::process::id()));
    }

    #[test]
    fn missing_dir_is_empty() {
        assert!(list(Path::new("/nonexistent/cctop-sessions")).is_empty());
    }

    #[test]
    fn live_ids_reads_every_folder_and_skips_the_dead() {
        let dir = std::env::temp_dir().join(format!("cctop-live-ids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let own = serde_json::json!({"pid": std::process::id(), "sessionId": "mine", "cwd": "/x"});
        std::fs::write(dir.join("1.json"), own.to_string()).unwrap();
        let dead = list(&fixtures()).into_iter().find(|s| s.name == "old-1");
        let ids = live_ids_in(&[fixtures(), dir.clone(), dir.join("missing")]);
        assert!(ids.contains("mine"));
        assert!(!ids.contains(&dead.unwrap().session_id));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
