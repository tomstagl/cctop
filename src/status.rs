//! The status-line JSON Claude Code pipes to the user's status-line command.
//! `cctop statusline-shim` tees it to `~/.cctop/status/<session_id>.json`;
//! [`Watcher`] reads that file. This is the only source of rate limits.
//!
//! The file holds the newest payload alone, and the pace of the 5-hour limit
//! needs several. The shim sees every one, so it keeps their percentages
//! beside it, in `<session_id>.5h.json` ([`series_path`]): a watcher that was
//! just made knows what a long-running one knows (#109).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::metrics::limits::FIT_WINDOW_MS;

/// Two samples with the same percentage are kept at least this far apart.
pub const SAME_PCT_MS: i64 = 60_000;

/// `~/.cctop`.
pub fn cctop_dir() -> PathBuf {
    std::env::var_os("CCTOP_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cctop")))
        .unwrap_or_else(|| PathBuf::from(".cctop"))
}

/// Whether a session id is safe to use as a file name: ASCII letters, digits,
/// `-` and `_` only (Claude Code's ids are UUIDs). The writers refuse any other
/// id, so a crafted `../x` never leaves `~/.cctop`.
pub fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn status_path(session_id: &str) -> PathBuf {
    cctop_dir()
        .join("status")
        .join(format!("{session_id}.json"))
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ContextWindow {
    #[serde(default)]
    pub total_input_tokens: u64,
    #[serde(default)]
    pub total_output_tokens: u64,
    #[serde(default)]
    pub context_window_size: u64,
    pub used_percentage: Option<f64>,
    pub remaining_percentage: Option<f64>,
    /// The last call's usage, as the API reported it.
    #[serde(default)]
    pub current_usage: Option<CurrentUsage>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CurrentUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Limit {
    #[serde(default)]
    pub used_percentage: f64,
    /// Unix seconds (as Claude Code writes it).
    pub resets_at: Option<f64>,
    /// Spend limit only, and only for gateway accounts with an overage.
    #[serde(default)]
    pub used_usd: Option<f64>,
    #[serde(default)]
    pub limit_usd: Option<f64>,
    /// `monthly`, `weekly`…
    #[serde(default)]
    pub period: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RateLimits {
    #[serde(default)]
    pub five_hour: Limit,
    #[serde(default)]
    pub seven_day: Limit,
    /// The monthly spend limit, for accounts that have one.
    #[serde(default)]
    pub spend_limit: Option<Limit>,
}

/// Claude Code's own prompt-cache diagnosis (2.1.251+; causes 2.1.260+).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct PromptCache {
    #[serde(default)]
    pub warm: bool,
    #[serde(default)]
    pub caching_observed: bool,
    /// `1h` or `5m`.
    pub ttl: Option<String>,
    /// Unix seconds when the entry expires, while warm.
    pub expires_at: Option<f64>,
    #[serde(default)]
    pub requests: u64,
    #[serde(default)]
    pub misses: u64,
    #[serde(default)]
    pub expected_rebuilds: u64,
    pub hit_ratio: Option<f64>,
    #[serde(default)]
    pub cache_write_tokens: u64,
    /// Tokens re-written by the misses so far.
    #[serde(default)]
    pub miss_recache_tokens: u64,
    pub last_miss_at: Option<f64>,
    #[serde(default)]
    pub last_miss_cause: Option<MissCause>,
    /// Cause → count over the session (`model_changed`, `tools_changed`,
    /// `ttl_expired_1h`, `messages_rewritten`, `likely_server_side`…).
    #[serde(default)]
    pub miss_causes: std::collections::BTreeMap<String, u64>,
    /// What the next call would re-write if the cache went cold now.
    #[serde(default)]
    pub recache_tokens_if_cold: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct MissCause {
    #[serde(default)]
    pub causes: Vec<String>,
    /// Tools the request carried that the previous one did not.
    #[serde(default)]
    pub tools_added: Option<u64>,
    #[serde(default)]
    pub tools_removed: Option<u64>,
    /// Characters the system prompt grew (negative: shrank).
    #[serde(default)]
    pub system_char_delta: Option<i64>,
}

impl PromptCache {
    /// The named cause of the last miss (the first one Claude Code lists).
    pub fn last_cause(&self) -> Option<&str> {
        self.last_miss_cause
            .as_ref()
            .and_then(|c| c.causes.first())
            .map(String::as_str)
    }

    /// TTL as a duration in milliseconds.
    pub fn ttl_ms(&self) -> Option<i64> {
        match self.ttl.as_deref() {
            Some("1h") => Some(3_600_000),
            Some("5m") => Some(300_000),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Effort {
    pub level: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Thinking {
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ModelInfo {
    pub id: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CostInfo {
    pub total_cost_usd: Option<f64>,
    pub total_duration_ms: Option<u64>,
    pub total_api_duration_ms: Option<u64>,
    pub total_lines_added: Option<u64>,
    pub total_lines_removed: Option<u64>,
}

/// `workspace.repo`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Repo {
    pub host: Option<String>,
    pub owner: Option<String>,
    pub name: Option<String>,
}

/// Where the session runs. `cloud_dir` is parsed and never shown.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Workspace {
    pub current_dir: Option<String>,
    pub project_dir: Option<String>,
    #[serde(default)]
    pub added_dirs: Vec<String>,
    pub git_worktree: Option<String>,
    #[serde(default)]
    pub repo: Option<Repo>,
    pub cloud_dir: Option<String>,
}

/// `output_style` and `agent`: an object with a name.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Named {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RemoteInfo {
    pub session_id: Option<String>,
}

/// One status-line payload. Unknown fields are ignored.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Sample {
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: ModelInfo,
    #[serde(default)]
    pub context_window: ContextWindow,
    #[serde(default)]
    pub rate_limits: Option<RateLimits>,
    #[serde(default)]
    pub cost: Option<CostInfo>,
    #[serde(default)]
    pub prompt_cache: Option<PromptCache>,
    #[serde(default)]
    pub effort: Option<Effort>,
    #[serde(default)]
    pub thinking: Option<Thinking>,
    #[serde(default)]
    pub fast_mode: bool,
    #[serde(default)]
    pub exceeds_200k_tokens: bool,
    pub session_name: Option<String>,
    pub prompt_id: Option<String>,
    /// The Claude Code version that wrote the payload.
    pub version: Option<String>,
    /// Pull-request facts (`number`, `url`, `review_state`…), kept raw.
    #[serde(default)]
    pub pr: Option<serde_json::Value>,
    /// Worktree facts (`name`, `path`, `branch`…), kept raw.
    #[serde(default)]
    pub worktree: Option<serde_json::Value>,
    #[serde(default)]
    pub workspace: Option<Workspace>,
    #[serde(default)]
    pub output_style: Option<Named>,
    #[serde(default)]
    pub agent: Option<Named>,
    #[serde(default)]
    pub remote: Option<RemoteInfo>,
    /// Filled by the watcher: epoch ms the file was written.
    #[serde(skip)]
    pub at_ms: i64,
}

impl Sample {
    pub fn parse(text: &str) -> Option<Sample> {
        serde_json::from_str(text).ok()
    }

    pub fn effort_level(&self) -> Option<&str> {
        self.effort.as_ref().and_then(|e| e.level.as_deref())
    }

    pub fn thinking_enabled(&self) -> Option<bool> {
        self.thinking.as_ref().map(|t| t.enabled)
    }

    /// `pr.number`, when the payload carries a PR.
    pub fn pr_number(&self) -> Option<u64> {
        self.pr.as_ref()?.get("number")?.as_u64()
    }

    pub fn pr_url(&self) -> Option<&str> {
        self.pr.as_ref()?.get("url")?.as_str()
    }

    pub fn pr_kind(&self) -> Option<&str> {
        self.pr.as_ref()?.get("kind")?.as_str()
    }

    pub fn pr_review_state(&self) -> Option<&str> {
        self.pr.as_ref()?.get("review_state")?.as_str()
    }
}

/// Write `payload` atomically to the status file for its session.
pub fn store(payload: &[u8]) -> std::io::Result<Option<PathBuf>> {
    store_in(&cctop_dir(), payload)
}

/// [`store`] under an explicit cctop home.
pub fn store_in(home: &Path, payload: &[u8]) -> std::io::Result<Option<PathBuf>> {
    // The real time, never `CCTOP_FAKE_NOW`: the payload's mtime is real too.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    store_at(home, payload, now.map_or(0, |d| d.as_millis() as i64))
}

/// [`store_in`] at a given time.
pub fn store_at(home: &Path, payload: &[u8], at_ms: i64) -> std::io::Result<Option<PathBuf>> {
    let Some(s) = std::str::from_utf8(payload).ok().and_then(Sample::parse) else {
        return Ok(None);
    };
    let Some(id) = s.session_id.filter(|i| is_safe_session_id(i)) else {
        return Ok(None);
    };
    let path = home.join("status").join(format!("{id}.json"));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // The series first: whoever sees the new payload finds its sample. The
    // payload matters more, so a series that cannot be written is let go.
    if let Some(rl) = &s.rate_limits {
        let mut series = read_series(&path);
        if note_5h(&mut series, at_ms, rl.five_hour.used_percentage) {
            if let Ok(text) = serde_json::to_vec(&series) {
                let _ = replace(&series_path(&path), &text);
            }
        }
    }
    replace(&path, payload)?;
    Ok(Some(path))
}

/// Write `bytes` to a file beside `path`, then rename it over `path`.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

/// `status/<id>.5h.json` beside `status/<id>.json`. A session id has no dot
/// ([`is_safe_session_id`]), so no session's own file has this name.
pub fn series_path(status: &Path) -> PathBuf {
    status.with_extension("5h.json")
}

/// The kept `(epoch ms, five_hour used %)` samples, oldest first; empty when
/// the file is missing or not understood.
pub fn read_series(status: &Path) -> Vec<(i64, f64)> {
    std::fs::read(series_path(status))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Takes a sample in: only when its percentage is new or the last one is
/// [`SAME_PCT_MS`] away. Drops what the fit no longer reads, and what a clock
/// since set back put after the sample. True when kept. Percentages compare
/// with room for the last digit, which a trip through JSON can change.
pub fn note_5h(series: &mut Vec<(i64, f64)>, at_ms: i64, pct: f64) -> bool {
    if series
        .last()
        .is_some_and(|(t, p)| (p - pct).abs() < 1e-6 && (at_ms - t).abs() < SAME_PCT_MS)
    {
        return false;
    }
    series.retain(|(t, _)| *t >= at_ms - FIT_WINDOW_MS && *t <= at_ms);
    series.push((at_ms, pct));
    true
}

/// `cctop statusline-shim [-- original command...]`: tee stdin to the status
/// file, then run the original command on the same input. Never fails the
/// status line: storage errors are swallowed.
pub fn run_shim(original: &[String]) -> i32 {
    let mut payload = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut payload);
    let _ = store(&payload);
    let Some((cmd, args)) = original.split_first() else {
        return 0;
    };
    let child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cctop statusline-shim: cannot run {cmd}: {e}");
            return 0;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&payload);
    }
    child.wait().map(|s| s.code().unwrap_or(0)).unwrap_or(0)
}

/// Polls the status file for a session and keeps a used-percentage series.
#[derive(Debug)]
pub struct Watcher {
    path: PathBuf,
    last_mtime: Option<std::time::SystemTime>,
    pub latest: Option<Sample>,
    /// `(epoch ms, five_hour used %)`, oldest first: the samples the shim
    /// kept over the window of the fit ([`note_5h`]).
    pub series_5h: Vec<(i64, f64)>,
}

impl Watcher {
    pub fn new(session_id: &str) -> Watcher {
        Watcher::at(status_path(session_id))
    }

    pub fn at(path: PathBuf) -> Watcher {
        let mut w = Watcher {
            path,
            last_mtime: None,
            latest: None,
            series_5h: Vec::new(),
        };
        w.poll();
        w
    }

    /// Re-read the file if it changed; returns true on a new sample.
    pub fn poll(&mut self) -> bool {
        let Ok(meta) = std::fs::metadata(&self.path) else {
            return false;
        };
        let mtime = meta.modified().ok();
        if mtime.is_some() && mtime == self.last_mtime {
            return false;
        }
        self.last_mtime = mtime;
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return false;
        };
        let Some(mut s) = Sample::parse(&text) else {
            return false;
        };
        s.at_ms = mtime
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if let Some(rl) = &s.rate_limits {
            self.take_5h(s.at_ms, rl.five_hour.used_percentage);
        }
        self.latest = Some(s);
        true
    }

    /// The samples the shim kept, unless this watcher knows newer ones (an
    /// older shim keeps none), then the payload's own when the shim did not.
    fn take_5h(&mut self, at_ms: i64, pct: f64) {
        let kept = read_series(&self.path);
        if let Some(&(newest, _)) = kept.last() {
            if self.series_5h.last().is_none_or(|(t, _)| newest >= *t) {
                self.series_5h = kept;
                if newest > at_ms {
                    return; // its payload is about to be written
                }
            }
        }
        note_5h(&mut self.series_5h, at_ms, pct);
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAYLOAD: &str = r#"{"session_id":"abc-123","model":{"id":"claude-opus-5","display_name":"Opus 5"},"workspace":{"current_dir":"/x"},"context_window":{"total_input_tokens":134000,"context_window_size":200000},"rate_limits":{"five_hour":{"used_percentage":62,"resets_at":1789158000},"seven_day":{"used_percentage":23,"resets_at":1789500000}},"cost":{"total_cost_usd":4.37}}"#;

    const FULL: &str = r#"{"session_id":"50658b8f","prompt_id":"9434b2e9","effort":{"level":"max"},"session_name":"coach","model":{"id":"claude-opus-5","display_name":"Opus 5"},"version":"2.1.270","cost":{"total_cost_usd":7.99,"total_duration_ms":565680,"total_api_duration_ms":363788,"total_lines_added":196,"total_lines_removed":0},"context_window":{"total_input_tokens":291664,"total_output_tokens":633,"context_window_size":1000000,"current_usage":{"input_tokens":2,"output_tokens":633,"cache_creation_input_tokens":4595,"cache_read_input_tokens":287067},"used_percentage":29,"remaining_percentage":71},"exceeds_200k_tokens":true,"prompt_cache":{"warm":true,"caching_observed":true,"ttl":"1h","expires_at":1789405956,"requests":49,"misses":2,"expected_rebuilds":0,"hit_ratio":0.9735,"cache_write_tokens":257729,"miss_recache_tokens":95700,"last_miss_at":1789223965,"last_miss_cause":{"causes":["model_changed","betas_changed"],"tools_added":2,"tools_removed":0,"system_char_delta":1200},"miss_causes":{"model_changed":1,"ttl_expired_1h":1},"recache_tokens_if_cold":291664},"fast_mode":false,"thinking":{"enabled":true},"rate_limits":{"five_hour":{"used_percentage":11,"resets_at":1789411800},"seven_day":{"used_percentage":13,"resets_at":1789812000},"spend_limit":{"used_percentage":40,"resets_at":1790000000,"used_usd":412.0,"limit_usd":500.0,"period":"monthly"}},"pr":{"number":142,"review_state":"approved","url":"https://github.com/acme/shop/pull/142","kind":"github"},"worktree":{"name":"feat"},"workspace":{"current_dir":"/w","project_dir":"/p","added_dirs":["/x/y"],"git_worktree":"feat","repo":{"host":"github.com","owner":"acme","name":"shop"},"cloud_dir":"/c"},"output_style":{"name":"Concise"},"agent":{"name":"reviewer"},"remote":{"session_id":"r-1"}}"#;

    #[test]
    fn full_payload_of_2_1_270() {
        let s = Sample::parse(FULL).unwrap();
        let pc = s.prompt_cache.as_ref().unwrap();
        assert!(pc.warm);
        assert_eq!(pc.ttl.as_deref(), Some("1h"));
        assert_eq!(pc.ttl_ms(), Some(3_600_000));
        assert_eq!(pc.expires_at, Some(1_789_405_956.0));
        assert_eq!(pc.misses, 2);
        assert_eq!(pc.recache_tokens_if_cold, 291_664);
        assert_eq!(pc.last_cause(), Some("model_changed"));
        assert_eq!(pc.miss_causes["ttl_expired_1h"], 1);
        assert_eq!(pc.miss_recache_tokens, 95_700);
        assert_eq!(s.effort_level(), Some("max"));
        assert_eq!(s.thinking_enabled(), Some(true));
        assert!(!s.fast_mode);
        assert!(s.exceeds_200k_tokens);
        assert_eq!(s.context_window.total_output_tokens, 633);
        assert_eq!(s.context_window.remaining_percentage, Some(71.0));
        assert_eq!(
            s.context_window
                .current_usage
                .as_ref()
                .unwrap()
                .cache_read_input_tokens,
            287_067
        );
        assert_eq!(
            s.rate_limits
                .as_ref()
                .unwrap()
                .spend_limit
                .as_ref()
                .unwrap()
                .used_percentage,
            40.0
        );
        assert_eq!(s.session_name.as_deref(), Some("coach"));
        assert_eq!(s.prompt_id.as_deref(), Some("9434b2e9"));
        assert_eq!(s.version.as_deref(), Some("2.1.270"));
        assert_eq!(s.pr_number(), Some(142));
        assert_eq!(s.pr_review_state(), Some("approved"));
        let mc = pc.last_miss_cause.as_ref().unwrap();
        assert_eq!(mc.tools_added, Some(2));
        assert_eq!(mc.tools_removed, Some(0));
        assert_eq!(mc.system_char_delta, Some(1200));
        let sl = s
            .rate_limits
            .as_ref()
            .unwrap()
            .spend_limit
            .as_ref()
            .unwrap();
        assert_eq!(sl.resets_at, Some(1_790_000_000.0));
        assert_eq!(sl.used_usd, Some(412.0));
        assert_eq!(sl.limit_usd, Some(500.0));
        assert_eq!(sl.period.as_deref(), Some("monthly"));
        let ws = s.workspace.as_ref().unwrap();
        assert_eq!(ws.current_dir.as_deref(), Some("/w"));
        assert_eq!(ws.project_dir.as_deref(), Some("/p"));
        assert_eq!(ws.added_dirs, vec!["/x/y".to_string()]);
        assert_eq!(ws.git_worktree.as_deref(), Some("feat"));
        assert_eq!(ws.cloud_dir.as_deref(), Some("/c"));
        let repo = ws.repo.as_ref().unwrap();
        assert_eq!(repo.host.as_deref(), Some("github.com"));
        assert_eq!(repo.owner.as_deref(), Some("acme"));
        assert_eq!(repo.name.as_deref(), Some("shop"));
        assert_eq!(
            s.output_style.as_ref().unwrap().name.as_deref(),
            Some("Concise")
        );
        assert_eq!(s.agent.as_ref().unwrap().name.as_deref(), Some("reviewer"));
        assert_eq!(
            s.remote.as_ref().unwrap().session_id.as_deref(),
            Some("r-1")
        );
        assert_eq!(s.pr_url(), Some("https://github.com/acme/shop/pull/142"));
        assert_eq!(s.pr_kind(), Some("github"));
        // The old, smaller payload still parses; nothing new is required.
        let old = Sample::parse(PAYLOAD).unwrap();
        assert!(old.agent.is_none() && old.output_style.is_none() && old.remote.is_none());
        assert_eq!(old.pr_url(), None);
        assert_eq!(old.pr_kind(), None);
        assert!(old.prompt_cache.is_none());
        assert_eq!(old.effort_level(), None);
        assert_eq!(old.pr_number(), None);
    }

    #[test]
    fn parse_sample() {
        let s = Sample::parse(PAYLOAD).unwrap();
        assert_eq!(s.session_id.as_deref(), Some("abc-123"));
        assert_eq!(s.context_window.total_input_tokens, 134_000);
        assert_eq!(s.context_window.context_window_size, 200_000);
        let rl = s.rate_limits.unwrap();
        assert_eq!(rl.five_hour.used_percentage, 62.0);
        assert_eq!(rl.five_hour.resets_at, Some(1_789_158_000.0));
        assert_eq!(s.cost.unwrap().total_cost_usd, Some(4.37));
        assert_eq!(s.model.display_name.as_deref(), Some("Opus 5"));
        assert!(Sample::parse("nope").is_none());
    }

    #[test]
    fn store_and_watch_roundtrip() {
        let home = std::env::temp_dir().join(format!("cctop-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let path = store_in(&home, PAYLOAD.as_bytes()).unwrap().unwrap();
        assert!(path.ends_with("status/abc-123.json"));
        let mut w = Watcher::at(path.clone());
        assert_eq!(
            w.latest.as_ref().unwrap().context_window.total_input_tokens,
            134_000
        );
        assert_eq!(w.series_5h.len(), 1);
        assert!(!w.poll(), "unchanged file is not a new sample");
        // A later write with a different mtime is picked up.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let newer = PAYLOAD.replace("\"used_percentage\":62", "\"used_percentage\":64");
        std::fs::write(&path, newer).unwrap();
        let t = std::fs::metadata(&path).unwrap().modified().unwrap()
            + std::time::Duration::from_secs(1);
        let _ = std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(t));
        assert!(w.poll());
        assert_eq!(w.series_5h.len(), 2);
        assert_eq!(w.series_5h[1].1, 64.0);
        assert!(store_in(&home, b"{\"no_session\":1}").unwrap().is_none());
        assert!(
            store_in(&home, br#"{"session_id":"../../../tmp/x"}"#)
                .unwrap()
                .is_none(),
            "a path in the id writes nothing"
        );
    }

    /// `PAYLOAD` with another percentage of the 5-hour limit.
    fn payload(pct: f64) -> String {
        PAYLOAD.replace(
            "\"used_percentage\":62",
            &format!("\"used_percentage\":{pct}"),
        )
    }

    /// A fresh cctop home, removed on drop.
    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Home {
            let dir =
                std::env::temp_dir().join(format!("cctop-pace-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Home(dir)
        }

        fn status(&self) -> PathBuf {
            self.0.join("status/abc-123.json")
        }

        fn store(&self, at_ms: i64, pct: f64) {
            let stored = store_at(&self.0, payload(pct).as_bytes(), at_ms);
            assert_eq!(stored.unwrap(), Some(self.status()));
        }

        fn kept(&self) -> Vec<(i64, f64)> {
            read_series(&self.status())
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn written_at(path: &Path, at_ms: i64) {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(at_ms as u64);
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(t).unwrap();
    }

    const T: i64 = 1_790_000_000_000;
    const MINUTE: i64 = 60_000;

    #[test]
    fn the_shim_keeps_the_last_half_hour() {
        let home = Home::new("window");
        home.store(T, 40.0);
        home.store(T + MINUTE, 41.0);
        home.store(T + 31 * MINUTE, 42.0);
        assert_eq!(
            home.kept(),
            [(T + MINUTE, 41.0), (T + 31 * MINUTE, 42.0)],
            "what the fit no longer reads goes"
        );
        let stored = std::fs::read_to_string(home.status()).unwrap();
        assert_eq!(stored, payload(42.0), "the payload stays as it came");
    }

    #[test]
    fn a_repeated_percentage_is_kept_once_a_minute() {
        let home = Home::new("repeated");
        for after in [0, 1_000, 59_999, 60_000] {
            home.store(T + after, 62.0);
        }
        home.store(T + 60_001, 63.0);
        assert_eq!(
            home.kept(),
            [(T, 62.0), (T + 60_000, 62.0), (T + 60_001, 63.0)]
        );
    }

    #[test]
    fn a_clock_set_back_starts_from_its_own_time() {
        let home = Home::new("back");
        home.store(T, 62.0);
        home.store(T - 60 * MINUTE, 62.0);
        assert_eq!(home.kept(), [(T - 60 * MINUTE, 62.0)]);
    }

    #[test]
    fn a_payload_without_limits_leaves_the_series() {
        let home = Home::new("without");
        let bare = br#"{"session_id":"abc-123"}"#;
        store_at(&home.0, bare, T).unwrap();
        assert!(!series_path(&home.status()).exists());
        home.store(T, 40.0);
        store_at(&home.0, bare, T + MINUTE).unwrap();
        assert_eq!(std::fs::read(home.status()).unwrap(), bare);
        assert_eq!(home.kept(), [(T, 40.0)]);
    }

    #[test]
    fn a_broken_series_file_starts_over() {
        let home = Home::new("broken");
        home.store(T, 40.0);
        std::fs::write(series_path(&home.status()), "not json").unwrap();
        assert_eq!(home.kept(), []);
        home.store(T + MINUTE, 41.0);
        assert_eq!(home.kept(), [(T + MINUTE, 41.0)]);
    }

    #[test]
    fn a_series_that_cannot_be_written_does_not_stop_the_payload() {
        let home = Home::new("blocked");
        std::fs::create_dir_all(series_path(&home.status())).unwrap();
        home.store(T, 40.0);
        let stored = std::fs::read_to_string(home.status()).unwrap();
        assert_eq!(stored, payload(40.0));
        let files = std::fs::read_dir(home.0.join("status")).unwrap().count();
        assert_eq!(files, 2, "no temporary file is left behind");
    }

    /// #109: the series is the same whether a watcher saw every status line
    /// or only the last one, though it times its own sample by the file.
    #[test]
    fn a_watcher_made_late_knows_what_an_early_one_knows() {
        let home = Home::new("late");
        let mut early = Watcher::at(home.status());
        for (i, pct) in [40.0, 45.0, 50.0, 55.0, 60.0].into_iter().enumerate() {
            let at = T - (4 - i as i64) * MINUTE;
            home.store(at, pct);
            written_at(&home.status(), at + 7);
            assert!(early.poll());
        }
        let late = Watcher::at(home.status());
        assert_eq!(early.series_5h, late.series_5h);
        assert_eq!(late.series_5h.len(), 5);
        let ex = crate::metrics::limits::exhaustion(&late.series_5h, T).unwrap();
        assert!((ex - (T + 8 * MINUTE)).abs() <= 1, "{}", ex - T);
    }

    /// The series is written before its payload: a reader between the two
    /// takes the kept samples as they are.
    #[test]
    fn a_payload_older_than_the_kept_samples_adds_none() {
        let home = Home::new("between");
        home.store(T, 40.0);
        home.store(T + MINUTE, 41.0);
        std::fs::write(home.status(), payload(40.0)).unwrap();
        written_at(&home.status(), T + 7);
        let w = Watcher::at(home.status());
        assert_eq!(w.series_5h, [(T, 40.0), (T + MINUTE, 41.0)]);
    }

    /// Payloads an older shim wrote, or one whose series could not be kept.
    #[test]
    fn without_a_series_file_a_watcher_collects_its_own() {
        let home = Home::new("own");
        std::fs::create_dir_all(home.0.join("status")).unwrap();
        let mut w = Watcher::at(home.status());
        for i in 0..3 {
            std::fs::write(home.status(), payload(40.0 + i as f64)).unwrap();
            written_at(&home.status(), T + i * 1_000);
            assert!(w.poll());
        }
        let own = [(T, 40.0), (T + 1_000, 41.0), (T + 2_000, 42.0)];
        assert_eq!(w.series_5h, own);
    }

    #[test]
    fn shim_adds_under_three_milliseconds() {
        let home = std::env::temp_dir().join(format!("cctop-shim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        store_in(&home, PAYLOAD.as_bytes()).unwrap(); // warm: creates the dir
                                                      // The best of five batches: the shim's own cost, not a shared CI
                                                      // runner's scheduling hiccup (one batch measured 6.9 ms there).
        let per = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                for _ in 0..20 {
                    store_in(&home, PAYLOAD.as_bytes()).unwrap();
                }
                start.elapsed() / 20
            })
            .min()
            .unwrap();
        assert!(
            per < std::time::Duration::from_millis(3),
            "{per:?} per store"
        );
    }
}
