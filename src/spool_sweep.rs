//! The daily sweep over `~/.cctop/events`. An older cctop stored tool inputs
//! and results there; spools of ended sessions are rewritten without them.
//! Old spools are deleted.
//!
//! A spool of a running session stays as it is, whatever its age: its hooks
//! append to it. It is cleaned by the first sweep after the session's end.
//!
//! The samples of the 5-hour limit (`status/*.5h.json`) go after the same
//! time as old spools. A session that still runs has written its own since.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::hooks::{age_ms, parse_line, spool_dir, PRUNE_AFTER_MS};

/// A spool without a `SessionEnd` counts as ended after this long without an
/// event. It protects a running session that no registry cctop knows names.
const QUIET_MS: i64 = 10 * 60 * 1000;

/// How often a sweep starts.
pub const EVERY: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Default, PartialEq)]
pub struct Swept {
    pub pruned: usize,
    pub cleaned: usize,
}

/// `cctop spool-sweep`: one sweep, by the real clock. A fixed clock could
/// take every spool for an old one.
pub fn run() {
    if fixed_clock() {
        return;
    }
    let home = crate::status::cctop_dir();
    sweep(&home, crate::app::now_ms(), &crate::registry::live_ids());
}

/// Starts `cctop spool-sweep` detached when it is due. Never waits for it.
pub fn start_daily(home: &Path) {
    if fixed_clock() || crate::load::own_exe().is_none() {
        return;
    }
    if if_due(home, SystemTime::now()) {
        crate::load::spawn_detached("spool-sweep");
    }
}

fn fixed_clock() -> bool {
    std::env::var_os("CCTOP_FAKE_NOW").is_some()
}

/// True at most once per [`EVERY`]: `<home>/spool-sweep` carries the time of
/// the last start. Costs one `stat` when not due. False when the stamp cannot
/// be written, or every hook would start a sweep.
pub fn if_due(home: &Path, now: SystemTime) -> bool {
    let stamp = home.join("spool-sweep");
    let last = std::fs::metadata(&stamp).and_then(|m| m.modified());
    if last.is_ok_and(|last| now < last + EVERY && last < now + EVERY) {
        return false;
    }
    let written = std::fs::File::create(&stamp).and_then(|f| f.set_modified(now));
    written.is_ok()
}

/// Delete what is older than [`PRUNE_AFTER_MS`], clean the spools of ended
/// sessions, leave those in `live` alone. Also prunes the pane's context
/// spools, the samples of the 5-hour limit and the servers last seen.
pub fn sweep(home: &Path, now_ms: i64, live: &HashSet<String>) -> Swept {
    let mut swept = Swept {
        pruned: crate::context_spool::prune(home, now_ms)
            + prune_limit_samples(home, now_ms)
            + prune_servers(home, now_ms),
        cleaned: 0,
    };
    let entries = std::fs::read_dir(spool_dir(home)).into_iter().flatten();
    for entry in entries.flatten() {
        let path = entry.path();
        let stem = path.file_stem().and_then(|s| s.to_str());
        if stem.is_some_and(|id| live.contains(id)) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let age = age_ms(&meta, now_ms);
        if age > PRUNE_AFTER_MS {
            swept.pruned += usize::from(prune_spool(&path, now_ms));
            continue;
        }
        if path.extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        let Ok(spool) = std::fs::read(&path) else {
            continue;
        };
        if age < QUIET_MS && !ends_with_session_end(&spool) {
            continue;
        }
        if let (Some(new), Ok(modified)) = (cleaned(&spool), meta.modified()) {
            let done = replace_spool(&path, spool.len() as u64, modified, &new);
            swept.cleaned += usize::from(done);
        }
    }
    swept
}

/// Deletes a spool that is still old once no hook writes to it: a session
/// resumed after all these days may have just begun to.
fn prune_spool(path: &Path, now_ms: i64) -> bool {
    let is_old = || -> std::io::Result<bool> {
        let f = std::fs::File::open(path)?;
        crate::hooks::lock(&f, libc::LOCK_EX);
        if age_ms(&f.metadata()?, now_ms) <= PRUNE_AFTER_MS {
            return Ok(false);
        }
        std::fs::remove_file(path)?;
        Ok(true)
    };
    is_old().unwrap_or(false)
}

/// Deletes the `status/*.5h.json` older than [`PRUNE_AFTER_MS`], and the
/// `*.5h.tmp<pid>` of a shim stopped before its rename; how many.
fn prune_limit_samples(home: &Path, now_ms: i64) -> usize {
    let entries = std::fs::read_dir(home.join("status")).into_iter().flatten();
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".5h."))
        .filter(|e| {
            e.metadata()
                .is_ok_and(|m| age_ms(&m, now_ms) > PRUNE_AFTER_MS)
        })
        .filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

/// Deletes the `servers/*` of sessions no one looked at for
/// [`PRUNE_AFTER_MS`]; how many.
fn prune_servers(home: &Path, now_ms: i64) -> usize {
    let entries = std::fs::read_dir(crate::servers::dir(home));
    let old = entries.into_iter().flatten().flatten().filter(|e| {
        e.metadata()
            .is_ok_and(|m| age_ms(&m, now_ms) > PRUNE_AFTER_MS)
    });
    old.filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

fn ends_with_session_end(spool: &[u8]) -> bool {
    let last = spool.rsplit(|&b| b == b'\n').find_map(parse_line);
    last.is_some_and(|ev| ev.event == "SessionEnd")
}

/// The spool with every event through `HookEvent::cleaned`, line for line;
/// `None` when nothing changes. An unreadable line becomes a blank one, so
/// that an open reader can skip the lines it has read. The unfinished rest
/// goes: no event will complete it.
fn cleaned(spool: &[u8]) -> Option<Vec<u8>> {
    let mut lines: Vec<&[u8]> = spool.split(|&b| b == b'\n').collect();
    let rest = lines.pop().unwrap_or_default();
    let mut changed = !rest.is_empty();
    let mut out = Vec::with_capacity(spool.len());
    for line in lines {
        match parse_line(line).map(|ev| (ev.cleaned(), ev)) {
            // Compared as events: the same number can print differently.
            Some((clean, ev)) if clean == ev => out.extend_from_slice(line),
            Some((clean, _)) => {
                serde_json::to_writer(&mut out, &clean).ok()?;
                changed = true;
            }
            None => changed |= !line.is_empty(),
        }
        out.push(b'\n');
    }
    changed.then_some(out)
}

/// Put `new` in the place of the spool, with its old age and permissions.
/// False, and nothing changed, when an event arrived since `read_len` bytes
/// were read. Hooks wait meanwhile, then append to the new file.
fn replace_spool(path: &Path, read_len: u64, modified: SystemTime, new: &[u8]) -> bool {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let replace = || -> std::io::Result<bool> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(new)?;
        f.set_modified(modified)?;
        let old = std::fs::File::open(path)?;
        crate::hooks::lock(&old, libc::LOCK_EX);
        let meta = old.metadata()?;
        f.set_permissions(meta.permissions())?;
        if meta.len() != read_len {
            return Ok(false);
        }
        std::fs::rename(&tmp, path)?;
        Ok(true)
    };
    let done = replace().unwrap_or(false);
    if !done {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{record, spool_path, HookEvent, Watcher};
    use serde_json::json;
    use std::path::PathBuf;

    const MINUTE: Duration = Duration::from_secs(60);
    const DAY: Duration = Duration::from_secs(24 * 3600);

    fn tmp(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("cctop-sweep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(spool_dir(&home)).unwrap();
        home
    }

    /// Two events as v0.11.0 wrote them: a tool batch in full, then `event`.
    fn dirty(event: &str) -> String {
        let batch = json!({"hook_event_name": "PostToolBatch", "session_id": "s1", "cwd": "/x", "tool_calls": [
            {"tool_name": "Bash", "tool_use_id": "a", "tool_input": {"command": "SECRET"}, "tool_response": "SECRET"},
        ]});
        let last = json!({"hook_event_name": event, "session_id": "s1", "cwd": "/x"});
        [("PostToolBatch", batch), (event, last)]
            .map(|(event, payload)| {
                json!({"at": 1, "event": event, "session_id": "s1", "payload": payload}).to_string()
                    + "\n"
            })
            .concat()
    }

    /// Hooks that append while the sweep rewrites, many times over: no line
    /// is lost, and an open reader gives out each once.
    #[test]
    fn an_append_during_the_rewrite_is_kept() {
        let home = tmp("append");
        let path = spool_path(&home, "s1");
        let old: String = (0..40).map(|_| dirty("Stop")).collect();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut w = Watcher::new(&home, "s1");
        let seen = std::thread::scope(|s| {
            let hooks: Vec<_> = (0..4)
                .map(|n| {
                    let (home, stop) = (&home, &stop);
                    s.spawn(move || {
                        let mut i = 0;
                        while !stop.load(std::sync::atomic::Ordering::Relaxed) || i < 50 {
                            let v =
                                json!({"hook_event_name": "Stop", "session_id": "s1", "cwd": "/x"});
                            record(
                                home,
                                1_000 + n * 1_000_000 + i,
                                &serde_json::to_vec(&v).unwrap(),
                            )
                            .unwrap();
                            i += 1;
                            std::thread::sleep(Duration::from_micros(500));
                        }
                        i
                    })
                })
                .collect();
            // On a busy machine a hook gets in between nearly every time.
            let (mut swaps, begun) = (0, std::time::Instant::now());
            for i in 0.. {
                if i >= 300 && (swaps > 0 || begun.elapsed() > Duration::from_secs(20)) {
                    break;
                }
                let Ok(spool) = std::fs::read(&path) else {
                    continue;
                };
                // A rewrite that changes nothing, so every line can be counted.
                let time = modified(&path);
                swaps += usize::from(replace_spool(&path, spool.len() as u64, time, &spool));
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let written: i64 = hooks.into_iter().map(|h| h.join().unwrap()).sum();
            assert!(swaps > 0, "the sweep got its turn");
            written
        });
        assert_eq!(w.poll().len() as i64, seen);
        // And the sweep itself still cleans.
        std::fs::write(&path, old).unwrap();
        age(&path, 11 * MINUTE);
        assert_eq!(sweep(&home, now(), &live(&[])), ONE_CLEANED);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Set the file's modification time back by `by`.
    fn age(path: &Path, by: Duration) {
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - by).unwrap();
    }

    fn modified(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    fn inode(path: &Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).unwrap().ino()
    }

    fn now() -> i64 {
        let d = SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        d.unwrap().as_millis() as i64
    }

    fn live(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    const NOTHING: Swept = Swept {
        pruned: 0,
        cleaned: 0,
    };
    const ONE_CLEANED: Swept = Swept {
        pruned: 0,
        cleaned: 1,
    };

    /// #109: the samples of the 5-hour limit go; the status files stay.
    #[test]
    fn old_limit_samples_are_pruned() {
        let home = tmp("pace");
        let status = home.join("status");
        std::fs::create_dir_all(&status).unwrap();
        let file = |name: &str, days: u32| {
            let path = status.join(name);
            std::fs::write(&path, "[]").unwrap();
            age(&path, DAY * days);
            path
        };
        let old = file("s1.5h.json", 8);
        let recent = file("s2.5h.json", 6);
        let payload = file("s1.json", 8);
        // What a shim left that was stopped before its rename.
        let torn = file("s1.5h.tmp4711", 8);
        let swept = sweep(&home, now(), &live(&[]));
        assert_eq!((swept.pruned, swept.cleaned), (2, 0));
        assert!(!old.exists() && !torn.exists());
        assert!(recent.exists() && payload.exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_servers_of_old_sessions_are_pruned() {
        let home = tmp("servers");
        let dir = crate::servers::dir(&home);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, days) in [("s1.json", 8), ("s2.json", 6)] {
            std::fs::write(dir.join(name), "{}").unwrap();
            age(&dir.join(name), DAY * days);
        }
        assert_eq!(sweep(&home, now(), &live(&[])).pruned, 1);
        assert!(!dir.join("s1.json").exists() && dir.join("s2.json").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_sweep_is_due_once_a_day() {
        let home = tmp("due");
        let now = SystemTime::now();
        assert!(if_due(&home, now), "never swept");
        assert!(!if_due(&home, now + EVERY / 2));
        assert!(if_due(&home, now + EVERY));
        assert!(!if_due(&home, now + EVERY));
        // A stamp from a clock that was far ahead does not block it for good.
        assert!(if_due(&home, now - EVERY * 2));
        assert!(!if_due(&home.join("missing"), now), "no stamp, no sweep");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_ended_session_is_cleaned_at_once() {
        let home = tmp("ended");
        let path = spool_path(&home, "s1");
        std::fs::write(&path, dirty("SessionEnd")).unwrap();
        let old = Watcher::new(&home, "s1").poll();
        assert_eq!(old.len(), 2);
        assert_eq!(sweep(&home, now(), &live(&["other"])), ONE_CLEANED);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
        let expected: Vec<HookEvent> = old.iter().map(HookEvent::cleaned).collect();
        assert_eq!(Watcher::new(&home, "s1").poll(), expected);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_running_session_is_left_alone_until_it_ends() {
        let home = tmp("running");
        let path = spool_path(&home, "s1");
        for event in ["Stop", "SessionEnd"] {
            std::fs::write(&path, dirty(event)).unwrap();
            for by in [Duration::ZERO, 11 * MINUTE, 8 * DAY] {
                age(&path, by);
                assert_eq!(sweep(&home, now(), &live(&["s1"])), NOTHING);
                assert_eq!(std::fs::read_to_string(&path).unwrap(), dirty(event));
            }
        }
        age(&path, Duration::ZERO);
        assert_eq!(sweep(&home, now(), &live(&[])), ONE_CLEANED);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_session_without_an_end_waits_until_it_is_quiet() {
        let home = tmp("quiet");
        let path = spool_path(&home, "s1");
        std::fs::write(&path, dirty("Stop")).unwrap();
        assert_eq!(sweep(&home, now(), &live(&[])), NOTHING);
        // A clock that was ahead says nothing about how long it is quiet.
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(SystemTime::now() + DAY).unwrap();
        assert_eq!(sweep(&home, now(), &live(&[])), NOTHING);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), dirty("Stop"));
        age(&path, 11 * MINUTE);
        assert_eq!(sweep(&home, now(), &live(&[])), ONE_CLEANED);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn old_spools_are_pruned() {
        let home = tmp("old");
        std::fs::create_dir_all(home.join("context")).unwrap();
        let file = |name: &str, days: u32| {
            let path = home.join(name);
            std::fs::write(&path, "").unwrap();
            age(&path, days * DAY);
            path
        };
        let old = ["events/s1.jsonl", "events/s1.tmp7", "context/s1.json"].map(|n| file(n, 8));
        let young = ["events/s2.jsonl", "events/s2.tmp7", "context/s2.json"].map(|n| file(n, 6));
        let pruned = Swept {
            pruned: 3,
            cleaned: 0,
        };
        assert_eq!(sweep(&home, now(), &live(&[])), pruned);
        assert!(old.iter().all(|p| !p.exists()));
        assert!(young.iter().all(|p| p.exists()));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_clean_spool_is_not_rewritten() {
        let home = tmp("clean");
        for event in ["PreToolUse", "SessionEnd"] {
            let payload = json!({"session_id": "s1", "hook_event_name": event, "tool_name": "Bash",
                "effort": {"level": "high"}, "tool_input": {"command": "ls"}});
            record(&home, 1, payload.to_string().as_bytes()).unwrap();
        }
        std::fs::write(spool_path(&home, "s2"), dirty("SessionEnd")).unwrap();
        let before = inode(&spool_path(&home, "s1"));
        assert_eq!(sweep(&home, now(), &live(&[])), ONE_CLEANED, "only s2");
        assert_eq!(inode(&spool_path(&home, "s1")), before);
        assert_eq!(sweep(&home, now(), &live(&[])), NOTHING);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn cleaning_keeps_the_age_and_the_number_of_lines() {
        let home = tmp("lines");
        let path = spool_path(&home, "s1");
        let text = "\nSECRET, unreadable\n".to_string() + &dirty("Stop") + "{\"at\":2,\"SECRET";
        std::fs::write(&path, text).unwrap();
        age(&path, 6 * DAY);
        let before = modified(&path);
        assert_eq!(sweep(&home, now(), &live(&[])), ONE_CLEANED);
        assert_eq!(modified(&path), before);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("SECRET"));
        assert!(text.starts_with("\n\n{") && text.ends_with("}\n"), "{text}");
        assert_eq!(text.lines().count(), 4);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_spool_that_grows_during_the_sweep_is_left_alone() {
        let home = tmp("grows");
        let path = spool_path(&home, "s1");
        let text = dirty("SessionEnd");
        std::fs::write(&path, &text).unwrap();
        let read = text.len() as u64 - 1;
        assert!(!replace_spool(&path, read, SystemTime::now(), b"new\n"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let files = std::fs::read_dir(spool_dir(&home)).unwrap().count();
        assert_eq!(files, 1, "no temporary file left");
        assert!(replace_spool(&path, read + 1, SystemTime::now(), b"new\n"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        let _ = std::fs::remove_dir_all(&home);
    }
}
