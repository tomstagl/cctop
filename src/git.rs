//! Branch and dirtiness of the session's working directory.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `git` processes this cctop spawned (status, numstat, diff): part of the
/// coach's own cost (`coach-stats`).
pub static SHELLOUTS: AtomicUsize = AtomicUsize::new(0);

/// Count one shell-out.
pub fn note_shellout() {
    SHELLOUTS.fetch_add(1, Ordering::Relaxed);
}

/// What git answers in `cwd`, or None unless it exits 0. It runs no hook, no
/// file watcher and takes no lock, so it writes nothing; paths are taken as
/// they are spelled. Its messages are in the person's language: only `-z`
/// output, ids and the exit code are to be read.
pub(crate) fn ask(cwd: &Path, args: &[&str]) -> Option<Vec<u8>> {
    note_shellout();
    Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "core.fsmonitor=false"])
        // `git diff` writes what it learned of a touched file, whatever
        // GIT_OPTIONAL_LOCKS says.
        .args(["-c", "diff.autoRefreshIndex=false"])
        .arg("--literal-pathspecs")
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout)
}

/// `2026-01-01T10:30:00Z` for an epoch in milliseconds, as git reads a time.
pub(crate) fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil from days (Howard Hinnant), the way back of `parse_ts_ms`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    let (h, m, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitInfo {
    pub branch: Option<String>,
    pub dirty: bool,
}

/// `None` when `cwd` is not inside a git work tree (or git is missing).
pub fn info(cwd: &Path) -> Option<GitInfo> {
    let git = |args: &[&str]| {
        note_shellout();
        Command::new("git")
            .arg("-C")
            .arg(cwd)
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    git(&["rev-parse", "--is-inside-work-tree"]).filter(|s| s == "true")?;
    let branch = git(&["symbolic-ref", "--short", "HEAD"])
        .or_else(|| git(&["rev-parse", "--short", "HEAD"]))
        .filter(|b| !b.is_empty());
    let dirty = git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    Some(GitInfo { branch, dirty })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_is_the_way_back_of_parse_ts_ms() {
        for t in [
            "1970-01-01T00:00:00Z",
            "2024-02-29T23:59:59Z",
            "2026-12-31T10:30:07Z",
        ] {
            let ms = crate::metrics::cost::parse_ts_ms(t).unwrap();
            assert_eq!(iso(ms + 999), t);
        }
    }

    #[test]
    fn this_repo_has_a_branch_and_nowhere_has_none() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let i = info(here).expect("cctop is a git repo");
        assert!(i.branch.is_some());
        assert_eq!(info(Path::new("/")), None);
    }
}
