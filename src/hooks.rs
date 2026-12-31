//! Hook events. `cctop install` registers `cctop hook` for the events below;
//! the hook appends one JSON line per event to `~/.cctop/events/<session>.jsonl`
//! and cctop tails that spool for exact timings, permission waits and
//! compactions.
//!
//! The spool holds only what `facts` lists for each event. A field that
//! cctop starts to read must be added there first. [`crate::spool_sweep`]
//! deletes spools 7 days after the last event.

use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::ui::fmt::clip;

pub const EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "UserPromptExpansion",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PermissionRequest",
    "PermissionDenied",
    "Notification",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
    "PreModelSwitch",
    "PostModelSwitch",
    "InstructionsLoaded",
    "TaskCreated",
    "TaskCompleted",
    "Stop",
    "StopFailure",
    "SessionEnd",
    // Added in 0.10: each is safe for a hook that prints nothing and exits 0.
    "Elicitation",
    "ElicitationResult",
    "ConfigChange",
    "CwdChanged",
    "DirectoryAdded",
    "TeammateIdle",
    "PreSkillShellCommand",
];

/// Events cctop never subscribes to: a registered hook changes Claude Code's
/// behaviour or has no value for a silent observer. `without_hooks` still
/// strips cctop's entry from them, in case an older or hand-edited install
/// put one there.
pub const NEVER: &[&str] = &[
    // The hook replaces worktree creation (stdout is the path): silence breaks it.
    "WorktreeCreate",
    // Same family: the hook performs the removal.
    "WorktreeRemove",
    // Carries the assistant's text and can replace what is displayed: prose, in the display path.
    "MessageDisplay",
    // Fires only for init/maintenance; exit-0 stdout goes to Claude as context.
    "Setup",
    // Needs a matcher naming files to watch, which cctop has no reason to choose.
    "FileChanged",
];

pub const HOOK_COMMAND: &str = "cctop hook";
/// Spool files untouched for longer than this are deleted by the daily
/// [`crate::spool_sweep`].
pub const PRUNE_AFTER_MS: i64 = 7 * 24 * 3600 * 1000;

pub fn spool_dir(home: &Path) -> PathBuf {
    home.join("events")
}

pub fn spool_path(home: &Path, session_id: &str) -> PathBuf {
    spool_dir(home).join(format!("{session_id}.jsonl"))
}

/// One spooled event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HookEvent {
    /// Epoch ms when the hook ran.
    pub at: i64,
    pub event: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// What `facts` keeps of the hook's stdin.
    #[serde(default)]
    pub payload: Value,
}

impl HookEvent {
    /// Build from the JSON Claude Code pipes to a hook.
    pub fn from_stdin(at: i64, v: Value) -> Option<HookEvent> {
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        let event = text("hook_event_name")?;
        let payload = Value::Object(facts(&event, text("tool_name").as_deref(), v.as_object()?));
        Some(HookEvent {
            at,
            session_id: text("session_id").unwrap_or_default(),
            tool_use_id: text("tool_use_id"),
            tool_name: text("tool_name"),
            event,
            payload,
        })
    }

    /// The same event with its payload reduced to what is kept today: an
    /// older cctop stored more.
    pub fn cleaned(&self) -> HookEvent {
        let none = Map::new();
        let payload = self.payload.as_object().unwrap_or(&none);
        HookEvent {
            payload: Value::Object(facts(&self.event, self.tool_name.as_deref(), payload)),
            ..self.clone()
        }
    }
}

/// Kept of every event, beside `effort.level`.
const COMMON: &[&str] = &["permission_mode", "prompt_id", "agent_id", "agent_type"];

/// The fields of `event` copied as they are, when they are scalars.
fn kept(event: &str) -> &'static [&'static str] {
    match event {
        "SessionStart" => &[
            "source",
            "model",
            "seconds_since_last_response",
            "context_tokens",
            "prompt_cache_likely_expired",
            "estimated_cache_write_usd",
        ],
        "UserPromptSubmit" => &["source"],
        "UserPromptExpansion" => &["expansion_type", "command_name", "command_source"],
        "PostToolUse" => &["duration_ms"],
        "PostToolUseFailure" => &["duration_ms", "is_interrupt"],
        "Notification" => &["notification_type"],
        "Stop" | "SubagentStop" => &["stop_hook_active"],
        "SessionEnd" => &["reason"],
        "PreCompact" | "PostCompact" => &["trigger"],
        "PreModelSwitch" | "PostModelSwitch" => &[
            "from_model",
            "to_model",
            "requested_model",
            "source",
            "context_tokens",
            "prompt_cache_warm",
            "cache_ttl",
            "estimated_cache_write_usd",
            "pricing",
        ],
        "InstructionsLoaded" => &["memory_type", "load_reason", "file_path"],
        "TaskCreated" | "TaskCompleted" => &["task_id", "teammate_name", "team_name"],
        "Elicitation" => &["mcp_server_name", "mode", "elicitation_id"],
        "ElicitationResult" => &["mcp_server_name", "mode", "elicitation_id", "action"],
        "ConfigChange" => &["source", "file_path"],
        "CwdChanged" => &["old_cwd", "new_cwd"],
        "DirectoryAdded" => &["directory", "source"],
        "TeammateIdle" => &["teammate_name", "team_name"],
        "PreSkillShellCommand" => &["command_name", "command_source", "invoked_by"],
        _ => &[],
    }
}

/// The free text the row of `event` shows, and how much of it.
fn clipped(event: &str) -> &'static [(&'static str, usize)] {
    match event {
        "PostToolUseFailure" | "StopFailure" => &[("error", 60)],
        "Notification" => &[("message", 80)],
        _ => &[],
    }
}

/// What cctop keeps of a hook's payload. Built from what is known, never by
/// removing: an event or a field added later is dropped until it is listed
/// here. `facts(facts(x)) == facts(x)`, because the sweep runs it over stored
/// payloads: every derived value also accepts its own result.
fn facts(event: &str, tool_name: Option<&str>, raw: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    copy_scalars(raw, COMMON, &mut out);
    copy_scalars(raw, kept(event), &mut out);
    if let Some(level) = raw.get("effort").and_then(|e| scalar(e.get("level")?)) {
        out.insert("effort".into(), json!({ "level": level }));
    }
    for (key, max) in clipped(event) {
        if let Some(text) = raw.get(*key).and_then(Value::as_str) {
            out.insert((*key).into(), clip(text, *max).into());
        }
    }
    let command = || raw.get("tool_input")?.get("command")?.as_str();
    match event {
        // Prompts and answers are measured, never kept.
        "UserPromptSubmit" | "UserPromptExpansion" => measure("prompt", raw, &mut out),
        "Stop" => {
            measure("last_assistant_message", raw, &mut out);
            if let Some(tasks) = raw.get("background_tasks").and_then(Value::as_array) {
                let tasks = tasks.iter().map(background_task).collect();
                out.insert("background_tasks".into(), Value::Array(tasks));
            }
            if let Some(crons) = raw.get("session_crons").and_then(Value::as_array) {
                let crons = crons.iter().map(|c| scalars(c, &["id", "recurring"]));
                out.insert("session_crons".into(), crons.map(Value::Object).collect());
            }
        }
        "SubagentStop" | "StopFailure" => measure("last_assistant_message", raw, &mut out),
        "PostToolBatch" => {
            let calls = raw.get("tool_calls").and_then(Value::as_array);
            count(calls.map(Vec::len), "tool_calls", raw, &mut out);
        }
        "PostToolUse" if tool_name == Some("Agent") => {
            if let Some(resp) = raw.get("tool_response") {
                out.insert("tool_response".into(), agent_response_facts(resp));
            }
        }
        "PermissionRequest" => {
            // Only the shape of a Bash command names the prompt.
            let cmd = command().or_else(|| raw.get("command")?.as_str());
            if let Some(cmd) = cmd.filter(|_| tool_name == Some("Bash")) {
                let shape = crate::ui::state::command_shape(cmd);
                out.insert("command".into(), shape.into());
            }
            let suggested = raw.get("permission_suggestions").and_then(Value::as_array);
            if let Some(suggested) = suggested {
                let rules = suggested.iter().filter_map(added_rules).collect();
                out.insert("permission_suggestions".into(), Value::Array(rules));
            }
        }
        "Notification" => {
            if raw.get("plugin_notification").is_some_and(|v| !v.is_null()) {
                out.insert("plugin_notification".into(), true.into());
            }
        }
        // MCP prompts and answers: measured, never kept.
        "Elicitation" => {
            let message = raw.get("message").and_then(Value::as_str);
            let chars = message.map(|m| m.chars().count());
            count(chars, "message_chars", raw, &mut out);
            let fields = raw.get("requested_schema").map(|s| {
                let fields = s.get("properties").and_then(Value::as_object);
                fields.map_or(0, Map::len)
            });
            count(fields, "schema_fields", raw, &mut out);
            // A URL-mode prompt's link can carry a token: only its presence stays.
            let has_url = raw.get("url").map(|u| !u.is_null());
            if let Some(b) = has_url.or_else(|| raw.get("has_url")?.as_bool()) {
                out.insert("has_url".into(), b.into());
            }
        }
        "ElicitationResult" => {
            let fields = raw.get("content").and_then(Value::as_object);
            count(fields.map(Map::len), "content_fields", raw, &mut out);
            out.entry("content_fields").or_insert(0.into());
        }
        _ => {}
    }
    out
}

/// A string, number or bool; never anything nested.
fn scalar(v: &Value) -> Option<Value> {
    (v.is_string() || v.is_number() || v.is_boolean()).then(|| v.clone())
}

fn copy_scalars(from: &Map<String, Value>, keys: &[&str], out: &mut Map<String, Value>) {
    for key in keys {
        if let Some(v) = from.get(*key).and_then(scalar) {
            out.insert((*key).into(), v);
        }
    }
}

/// The scalars of `v` under `keys`; empty when `v` is no object.
fn scalars(v: &Value, keys: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(from) = v.as_object() {
        copy_scalars(from, keys, &mut out);
    }
    out
}

/// `n` under `key`, else the number a stored payload has there.
fn count(n: Option<usize>, key: &str, raw: &Map<String, Value>, out: &mut Map<String, Value>) {
    let stored = || raw.get(key).filter(|v| v.is_number()).cloned();
    if let Some(n) = n.map(Value::from).or_else(stored) {
        out.insert(key.into(), n);
    }
}

/// The length of the text under `key` and whether it ends with a question.
fn measure(key: &str, raw: &Map<String, Value>, out: &mut Map<String, Value>) {
    let text = raw.get(key).and_then(Value::as_str);
    let chars = text.map(|t| t.chars().count());
    count(chars, &format!("{key}_chars"), raw, out);
    let asks = format!("{key}_ends_with_question");
    let ends = text.map(|t| t.trim_end().ends_with('?'));
    if let Some(b) = ends.or_else(|| raw.get(&asks)?.as_bool()) {
        out.insert(asks, b.into());
    }
}

/// A background task without its texts: its description and command are
/// the model's and can hold a command line.
fn background_task(task: &Value) -> Value {
    Value::Object(scalars(task, &["id", "type", "status"]))
}

/// The rules an `addRules` suggestion would add that have no content: a rule's
/// content is a command line, so it is not kept, and a rule without it would
/// allow the tool for everything, so it goes as a whole and the coach builds
/// one from the command's shape. `None` for every other suggestion.
fn added_rules(suggestion: &Value) -> Option<Value> {
    let rules = suggestion.get("rules")?.as_array()?;
    if suggestion.get("type")?.as_str()? != "addRules" {
        return None;
    }
    let rule = |r: &Value| {
        let mut out = Map::new();
        if let Some(v) = r.get("toolName").filter(|v| v.is_string()) {
            out.insert("toolName".into(), v.clone());
        }
        Value::Object(out)
    };
    let bare = |r: &&Value| r.get("ruleContent").is_none();
    let rules: Vec<Value> = rules.iter().filter(bare).map(rule).collect();
    Some(json!({ "type": "addRules", "rules": rules }))
}

/// What a finished `Agent` reports, without its text: the model it ran on,
/// its usage and how many tools it called.
fn agent_response_facts(resp: &Value) -> Value {
    let mut out = scalars(
        resp,
        &["resolvedModel", "totalToolUseCount", "status", "agentId"],
    );
    for key in ["usage", "toolStats"] {
        if let Some(n) = resp.get(key).and_then(numbers) {
            out.insert(key.into(), n);
        }
    }
    Value::Object(out)
}

/// `v` with nothing but its numbers, at any depth.
fn numbers(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => Some(v.clone()),
        Value::Array(a) => Some(a.iter().filter_map(numbers).collect()),
        Value::Object(o) => Some(Value::Object(
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), numbers(v)?)))
                .collect(),
        )),
        _ => None,
    }
}

/// Append `payload` (the hook's stdin) to the spool, and return the event
/// when it is there. Never errors.
pub fn record(home: &Path, at: i64, payload: &[u8]) -> Option<HookEvent> {
    let v: Value = serde_json::from_slice(payload).ok()?;
    let ev = HookEvent::from_stdin(at, v)?;
    if !crate::status::is_safe_session_id(&ev.session_id) {
        return None;
    }
    let path = spool_path(home, &ev.session_id);
    std::fs::create_dir_all(path.parent()?).ok()?;
    // One write: hooks run in parallel, and only a single append stays whole.
    let mut line = serde_json::to_string(&ev).ok()?;
    line.push('\n');
    let mut f = open_spool(&path)?;
    f.write_all(line.as_bytes()).ok()?;
    Some(ev)
}

/// The spool, open for one append and locked against the sweep's rewrite until
/// it is closed. Appends do not lock each other out. A spool that was replaced
/// while this waited is opened again: a line written to the old one is lost.
fn open_spool(path: &Path) -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    for _ in 0..10 {
        let f = options.open(path).ok()?;
        lock(&f, libc::LOCK_SH);
        if file_id(f.metadata()) == file_id(std::fs::metadata(path)) {
            return Some(f);
        }
    }
    options.open(path).ok()
}

/// Waits for an advisory lock on `f`, held until it is closed. A file system
/// without locks is used without them.
pub(crate) fn lock(f: &std::fs::File, how: libc::c_int) {
    use std::os::unix::io::AsRawFd;
    // SAFETY: the descriptor belongs to `f`, which is open for the whole call.
    unsafe { libc::flock(f.as_raw_fd(), how) };
}

/// Device and inode.
pub(crate) fn file_id(meta: std::io::Result<std::fs::Metadata>) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    meta.ok().map(|m| (m.dev(), m.ino()))
}

/// `cctop hook`: the hook entry point. Always exits 0. On `SessionEnd` it
/// also kicks off `cctop report` for the session, and once a day the sweep
/// over the spools, both detached, so the hook itself stays instant.
pub fn run_hook() -> i32 {
    let mut payload = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut payload);
    let home = crate::status::cctop_dir();
    let recorded = record(&home, crate::app::now_ms(), &payload);
    if let Some(ev) = recorded.filter(|ev| ev.event == "SessionEnd") {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .args(["report", "--session", &ev.session_id])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
    crate::spool_sweep::start_daily(&home);
    0
}

/// Delete the files in `dir` untouched for longer than [`PRUNE_AFTER_MS`].
pub fn prune_dir(dir: &Path, now_ms: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for e in entries.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if age_ms(&meta, now_ms) > PRUNE_AFTER_MS && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// How long ago a file was written; 0 when that is unknown.
pub(crate) fn age_ms(meta: &std::fs::Metadata, now_ms: i64) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| now_ms - d.as_millis() as i64)
        .unwrap_or(0)
}

/// Tails a session's spool by byte offset. Hooks only append to it; the
/// daily sweep puts a cleaned copy in its place, line for line.
#[derive(Debug)]
pub struct Watcher {
    path: PathBuf,
    /// Device and inode of the file the offset belongs to.
    file: Option<(u64, u64)>,
    offset: u64,
    /// Complete lines read of that file, blank and unreadable ones too.
    lines: usize,
    /// Lines of a rewritten file that were read before the rewrite.
    skip: usize,
    /// The first event of that file, which tells a rewrite of it from a new
    /// spool in its place.
    first: Option<Mark>,
    /// The last line, when its newline is not there yet. Bytes, because a
    /// read can end inside a character.
    partial: Vec<u8>,
}

/// What the sweep's rewrite leaves of an event as it is: when, what, and of
/// which call.
type Mark = (i64, String, Option<String>);

/// How much of a spool is read at a time.
const CHUNK: usize = 64 * 1024;

/// The first event of `f`, whatever stands before it.
fn first_event(f: &mut (impl Read + Seek)) -> Option<Mark> {
    use std::io::BufRead;
    f.seek(std::io::SeekFrom::Start(0)).ok()?;
    let mut lines = std::io::BufReader::new(f);
    let mut line = Vec::new();
    while lines.read_until(b'\n', &mut line).ok()? > 0 && line.ends_with(b"\n") {
        if let Some(ev) = parse_line(&line) {
            return Some((ev.at, ev.event, ev.tool_use_id));
        }
        line.clear();
    }
    None
}

impl Watcher {
    pub fn new(home: &Path, session_id: &str) -> Watcher {
        Watcher {
            path: spool_path(home, session_id),
            file: None,
            offset: 0,
            lines: 0,
            skip: 0,
            first: None,
            partial: Vec::new(),
        }
    }

    /// Back to the start of the file, past the first `skip` lines.
    fn rewind(&mut self, skip: usize) {
        self.offset = 0;
        self.lines = 0;
        self.skip = skip;
        self.partial.clear();
    }

    /// New events since the last poll.
    pub fn poll(&mut self) -> Vec<HookEvent> {
        let mut f = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::NotFound {
                    self.file = None;
                    self.rewind(0);
                }
                return Vec::new();
            }
        };
        let Ok(meta) = f.metadata() else {
            return Vec::new();
        };
        let len = meta.len();
        let file = file_id(Ok(meta));
        let is_other = self.file.is_some() && self.file != file;
        self.file = file;
        // A new file can have the inode of the deleted one.
        if is_other || len != self.offset {
            let first = first_event(&mut f);
            if self.first.is_some() && first != self.first {
                self.rewind(0);
            } else if is_other {
                // Lines of the last file still to skip count as read.
                self.rewind(self.lines + self.skip);
            }
            self.first = first;
        }
        self.read_new(&mut f, len)
    }

    /// Everything after `offset`. `len` is the file's length before the
    /// read; hooks may append more until the read ends.
    fn read_new(&mut self, f: &mut (impl Read + Seek), len: u64) -> Vec<HookEvent> {
        if len < self.offset {
            self.rewind(0);
        }
        if len == self.offset {
            return Vec::new();
        }
        if f.seek(std::io::SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut chunk = vec![0; CHUNK];
        loop {
            let n = match f.read(&mut chunk) {
                Ok(0) => return out,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                // The next poll goes on from here.
                Err(_) => return out,
            };
            self.offset += n as u64;
            self.partial.extend_from_slice(&chunk[..n]);
            take_lines(&mut self.partial, |line| {
                self.lines += 1;
                if self.skip > 0 {
                    self.skip -= 1;
                } else {
                    out.extend(parse_line(line));
                }
            });
        }
    }
}

/// The event on one line of a spool, unless it is blank or unreadable.
pub(crate) fn parse_line(line: &[u8]) -> Option<HookEvent> {
    serde_json::from_str(String::from_utf8_lossy(line).trim()).ok()
}

/// Calls `each` for every complete line, without its newline, and leaves
/// the unfinished rest in `buf`. The consumed part is removed once, at the
/// end: removing it line by line moves the whole rest for every line.
fn take_lines(buf: &mut Vec<u8>, mut each: impl FnMut(&[u8])) {
    let mut start = 0;
    while let Some(nl) = buf[start..].iter().position(|&b| b == b'\n') {
        each(&buf[start..start + nl]);
        start += nl + 1;
    }
    buf.drain(..start);
}

/// Merge the `cctop hook` command into a settings `hooks` object.
pub fn with_hooks(settings: &Value) -> Value {
    let mut out = settings.clone();
    let hooks = out
        .as_object_mut()
        .map(|m| m.entry("hooks").or_insert_with(|| serde_json::json!({})))
        .expect("settings is an object");
    for ev in EVENTS.iter().filter(|e| !NEVER.contains(e)) {
        let arr = hooks
            .as_object_mut()
            .map(|m| m.entry(*ev).or_insert_with(|| serde_json::json!([])))
            .expect("hooks is an object");
        let already = arr.as_array().is_some_and(|groups| {
            groups.iter().any(|g| {
                g.get("hooks").and_then(Value::as_array).is_some_and(|hs| {
                    hs.iter()
                        .any(|h| h.get("command").and_then(Value::as_str) == Some(HOOK_COMMAND))
                })
            })
        });
        if !already {
            if let Some(a) = arr.as_array_mut() {
                a.push(
                    serde_json::json!({"hooks": [{"type": "command", "command": HOOK_COMMAND}]}),
                );
            }
        }
    }
    out
}

/// Remove only cctop's hook entries, leaving user hooks intact.
pub fn without_hooks(settings: &Value) -> Value {
    let mut out = settings.clone();
    let Some(hooks) = out.get_mut("hooks").and_then(Value::as_object_mut) else {
        return out;
    };
    let mut empty = Vec::new();
    for (ev, arr) in hooks.iter_mut() {
        if let Some(groups) = arr.as_array_mut() {
            for g in groups.iter_mut() {
                if let Some(hs) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    hs.retain(|h| h.get("command").and_then(Value::as_str) != Some(HOOK_COMMAND));
                }
            }
            groups.retain(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .is_none_or(|hs| !hs.is_empty())
            });
            if groups.is_empty() {
                empty.push(ev.clone());
            }
        }
    }
    for ev in empty {
        hooks.remove(&ev);
    }
    if hooks.is_empty() {
        out.as_object_mut().map(|m| m.remove("hooks"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdin(event: &str, id: Option<&str>) -> Vec<u8> {
        let mut v = serde_json::json!({"session_id":"s1","hook_event_name":event,"tool_name":"Bash","tool_input":{"command":"ls"},"tool_response":{"big":"x"},"cwd":"/x"});
        if let Some(i) = id {
            v["tool_use_id"] = serde_json::json!(i);
        }
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn a_session_id_with_a_path_in_it_writes_nothing() {
        let home = std::env::temp_dir().join(format!("cctop-hooks-trav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for id in ["../../escape", "a/b", "..", "x.y", ""] {
            let payload = serde_json::to_vec(
                &serde_json::json!({"session_id": id, "hook_event_name": "Stop"}),
            )
            .unwrap();
            assert!(record(&home, 1, &payload).is_none(), "{id:?}");
        }
        assert!(!home.exists(), "nothing created for a refused id");
        let ok = serde_json::to_vec(&serde_json::json!({"session_id": "0b3f8a2e-11c4-4d5e-9f00-aa11bb22cc33", "hook_event_name": "Stop"})).unwrap();
        assert!(record(&home, 1, &ok).is_some());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn record_and_watch_roundtrip_under_five_ms() {
        let home = std::env::temp_dir().join(format!("cctop-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let start = std::time::Instant::now();
        for i in 0..10 {
            record(&home, 1000 + i, &stdin("PreToolUse", Some("t1"))).unwrap();
        }
        assert!(start.elapsed() / 10 < std::time::Duration::from_millis(5));
        assert!(record(&home, 1, b"not json").is_none());
        assert!(
            record(&home, 1, b"{\"hook_event_name\":\"Stop\"}").is_none(),
            "no session id"
        );
        let mut w = Watcher::new(&home, "s1");
        let evs = w.poll();
        assert_eq!(evs.len(), 10);
        assert_eq!(evs[0].event, "PreToolUse");
        assert_eq!(evs[0].tool_use_id.as_deref(), Some("t1"));
        assert_eq!(evs[0].tool_name.as_deref(), Some("Bash"));
        assert!(
            evs[0].payload.get("tool_response").is_none(),
            "bulky fields dropped"
        );
        assert!(w.poll().is_empty());
        record(&home, 2000, &stdin("PostToolUse", Some("t1")));
        assert_eq!(w.poll().len(), 1);
    }

    fn ev_line(i: i64, note: &str) -> String {
        let ev = HookEvent {
            at: i,
            event: "PreToolUse".into(),
            session_id: "s1".into(),
            tool_use_id: Some(format!("t{i}")),
            tool_name: Some("Bash".into()),
            payload: serde_json::json!({ "note": note }),
        };
        serde_json::to_string(&ev).unwrap() + "\n"
    }

    /// A watcher on a spool of its own that does not exist yet.
    fn spool(name: &str) -> (PathBuf, PathBuf, Watcher) {
        let home = std::env::temp_dir().join(format!("cctop-spool-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(spool_dir(&home)).unwrap();
        let w = Watcher::new(&home, "s1");
        let path = spool_path(&home, "s1");
        (home, path, w)
    }

    fn ats(evs: &[HookEvent]) -> Vec<i64> {
        evs.iter().map(|e| e.at).collect()
    }

    #[test]
    fn hooks_running_at_once_never_mix_their_lines() {
        let (home, _, mut w) = spool("parallel");
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for i in 0..250 {
                        record(&home, i, &stdin("PreToolUse", Some("t"))).unwrap();
                    }
                });
            }
        });
        assert_eq!(w.poll().len(), 2000);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_bad_line_costs_only_itself() {
        let (home, path, mut w) = spool("bad");
        let mut bytes = ev_line(1, "a").into_bytes();
        bytes.extend_from_slice(b"\n  \nnot json\n\xff\xfe\n");
        bytes.extend_from_slice(ev_line(2, "b").as_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(ats(&w.poll()), [1, 2]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_line_split_inside_a_character_arrives_whole() {
        let (home, path, mut w) = spool("split");
        let line = ev_line(1, "grün").into_bytes();
        let cut = line.iter().position(|&b| b == 0xC3).unwrap() + 1;
        std::fs::write(&path, &line[..cut]).unwrap();
        assert!(w.poll().is_empty());
        std::fs::write(&path, &line).unwrap();
        let evs = w.poll();
        assert_eq!(ats(&evs), [1]);
        assert_eq!(evs[0].payload["note"], "grün");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_append_during_the_read_is_not_read_twice() {
        let (home, path, mut w) = spool("race");
        let first = ev_line(1, "a");
        std::fs::write(&path, first.clone() + &ev_line(2, "b")).unwrap();
        // The length was taken before the second line landed.
        let mut f = std::fs::File::open(&path).unwrap();
        assert_eq!(ats(&w.read_new(&mut f, first.len() as u64)), [1, 2]);
        assert!(w.poll().is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_truncated_spool_starts_over_without_the_pending_half_line() {
        let (home, path, mut w) = spool("cut");
        let pending = ev_line(2, "b");
        std::fs::write(&path, ev_line(1, "a") + &pending[..20]).unwrap();
        assert_eq!(ats(&w.poll()), [1]);
        std::fs::write(&path, ev_line(3, "c")).unwrap();
        assert_eq!(ats(&w.poll()), [3]);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// As the sweep does it: a new file renamed over the old one.
    fn replace(path: &Path, text: &str) {
        let tmp = path.with_extension("tmp0");
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, path).unwrap();
    }

    #[test]
    fn a_rewritten_spool_is_not_read_twice() {
        let (home, path, mut w) = spool("rewritten");
        let half = ev_line(3, "c");
        let dirty = ev_line(1, &"a".repeat(500)) + "broken\n" + &ev_line(2, "b") + &half[..9];
        std::fs::write(&path, dirty).unwrap();
        assert_eq!(ats(&w.poll()), [1, 2]);
        // Shorter, the broken line now blank, the half line gone.
        let clean = ev_line(1, "a") + "\n" + &ev_line(2, "b");
        replace(&path, &clean);
        assert!(w.poll().is_empty());
        // And longer than before the rewrite at the next poll.
        replace(&path, &(clean + &ev_line(4, &"d".repeat(900))));
        assert_eq!(ats(&w.poll()), [4]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_spool_deleted_and_started_again_is_read_from_the_start() {
        let (home, path, mut w) = spool("again");
        std::fs::write(&path, ev_line(1, "a") + &ev_line(2, "b")).unwrap();
        assert_eq!(w.poll().len(), 2);
        std::fs::remove_file(&path).unwrap();
        assert!(w.poll().is_empty());
        std::fs::write(&path, ev_line(3, "c")).unwrap();
        assert_eq!(ats(&w.poll()), [3]);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The same between two polls, where nothing saw it gone.
    #[test]
    fn a_spool_recreated_between_two_polls_gives_all_its_lines() {
        let (home, path, mut w) = spool("recreated");
        let new = ev_line(3, "c") + &ev_line(4, "d") + &ev_line(5, "e");
        for is_same_inode in [false, true] {
            std::fs::write(&path, ev_line(1, "a") + &ev_line(2, "b")).unwrap();
            assert_eq!(ats(&w.poll()), [1, 2], "{is_same_inode}");
            match is_same_inode {
                // Some file systems give the inode out again at once.
                true => std::fs::write(&path, &new).unwrap(),
                false => replace(&path, &new),
            }
            assert_eq!(ats(&w.poll()), [3, 4, 5], "{is_same_inode}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_first_poll_reads_in_small_pieces() {
        /// Gives out what is asked for, and remembers the most of it.
        struct Asked(std::io::Cursor<Vec<u8>>, usize);
        impl Read for Asked {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.1 = self.1.max(buf.len());
                self.0.read(buf)
            }
        }
        impl Seek for Asked {
            fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
                self.0.seek(to)
            }
        }
        let (home, _, mut w) = spool("pieces");
        let text: String = (0..20_000).map(|i| ev_line(i, "x")).collect();
        let len = text.len();
        let mut f = Asked(std::io::Cursor::new(text.into_bytes()), 0);
        assert_eq!(w.read_new(&mut f, len as u64).len(), 20_000);
        assert!(f.1 <= CHUNK && len > 20 * CHUNK, "{} of {len}", f.1);
        assert!(
            w.partial.capacity() <= 4 * CHUNK,
            "{}",
            w.partial.capacity()
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_large_spool_reads_like_line_by_line() {
        let (home, path, mut w) = spool("large");
        let text: String = (0..8000).map(|i| ev_line(i, "x")).collect();
        std::fs::write(&path, &text).unwrap();
        let expected: Vec<HookEvent> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(w.poll(), expected);
        assert!(w.poll().is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The same 8,000 lines, once in one buffer and once in 80 small ones.
    /// When the work is linear both take as long; removing every line from
    /// the front made the one buffer about 30 times slower. Both sides run
    /// about equally long, so a busy machine slows both.
    #[test]
    fn splitting_lines_scales_with_the_size() {
        let line = [vec![b'x'; 1023], vec![b'\n']].concat();
        let time = |lines: usize, buffers: usize| {
            let mut bufs = vec![line.repeat(lines); buffers];
            let mut n = 0;
            let start = std::time::Instant::now();
            for buf in &mut bufs {
                take_lines(buf, |_| n += 1);
            }
            let took = start.elapsed();
            assert_eq!(n, lines * buffers);
            took
        };
        let (mut small, mut large) = (std::time::Duration::MAX, std::time::Duration::MAX);
        for _ in 0..3 {
            small = small.min(time(100, 80));
            large = large.min(time(8000, 1));
        }
        assert!(
            large < small * 6,
            "{small:?} in small buffers, {large:?} in one"
        );
    }

    #[test]
    fn new_events_are_spooled_as_facts() {
        let line = |ev: &HookEvent| serde_json::to_string(ev).unwrap();
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s","hook_event_name":"Elicitation","mcp_server_name":"srv","message":"SECRET-MSG please","mode":"form","elicitation_id":"e1",
            "requested_schema":{"type":"object","properties":{"a":{"description":"SECRET-SCHEMA"},"b":{}}},
            "url":"https://x.example/auth?t=SECRET-TOKEN"
        })).unwrap();
        assert!(!line(&ev).contains("SECRET"));
        assert_eq!(ev.payload["has_url"], true);
        assert!(ev.payload.get("url").is_none());
        assert_eq!(ev.payload["message_chars"], 17);
        assert_eq!(ev.payload["schema_fields"], 2);
        assert_eq!(ev.payload["mcp_server_name"], "srv");
        assert_eq!(ev.payload["elicitation_id"], "e1");
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s","hook_event_name":"ElicitationResult","mcp_server_name":"srv","action":"accept","mode":"form","elicitation_id":"e1",
            "content":{"x":"SECRET-ANSWER","y":1,"z":2}
        })).unwrap();
        assert!(!line(&ev).contains("SECRET"));
        assert_eq!(ev.payload["content_fields"], 3);
        assert_eq!(ev.payload["action"], "accept");
        assert_eq!(ev.payload["mode"], "form");
        assert_eq!(ev.payload["elicitation_id"], "e1");
        let ev = HookEvent::from_stdin(
            1,
            serde_json::json!({
                "session_id":"s","hook_event_name":"ElicitationResult","action":"cancel"
            }),
        )
        .unwrap();
        assert_eq!(ev.payload["content_fields"], 0);
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s","hook_event_name":"PreSkillShellCommand","command_name":"review","command_source":"project","invoked_by":"user",
            "tool_input":{"command":"c".repeat(500),"description":"SECRET-DESC"}
        })).unwrap();
        assert!(!line(&ev).contains("SECRET"));
        assert!(ev.payload.get("tool_input").is_none());
        assert_eq!(ev.payload["command_name"], "review");
        for (name, extra) in [
            (
                "ConfigChange",
                serde_json::json!({"source":"project_settings","file_path":"/p/.claude/settings.json"}),
            ),
            (
                "CwdChanged",
                serde_json::json!({"old_cwd":"/a","new_cwd":"/b"}),
            ),
            ("DirectoryAdded", serde_json::json!({"directory":"/d"})),
            (
                "TeammateIdle",
                serde_json::json!({"teammate_name":"t","team_name":"x"}),
            ),
        ] {
            let mut v = extra.clone();
            v["session_id"] = "s".into();
            v["hook_event_name"] = name.into();
            let ev = HookEvent::from_stdin(1, v).unwrap();
            for (k, val) in extra.as_object().unwrap() {
                assert_eq!(&ev.payload[k], val, "{name}.{k} kept");
            }
        }
    }

    #[test]
    fn only_elicitation_loses_its_message() {
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s","hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"
        })).unwrap();
        assert_eq!(
            ev.payload["message"],
            "Claude needs your permission to use Bash"
        );
        assert!(ev.payload.get("message_chars").is_none());
        assert!(ev.payload.get("schema_fields").is_none());
        let ev = HookEvent::from_stdin(
            1,
            serde_json::json!({
                "session_id":"s","hook_event_name":"Elicitation","mcp_server_name":"srv"
            }),
        )
        .unwrap();
        assert!(ev.payload.get("message_chars").is_none());
        assert!(ev.payload.get("schema_fields").is_none());
    }

    #[test]
    fn spool_keeps_facts_and_never_text() {
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"what is the plan?","prompt_id":"p1"
        })).unwrap();
        assert!(ev.payload.get("prompt").is_none());
        assert_eq!(ev.payload["prompt_chars"], 17);
        assert_eq!(ev.payload["prompt_ends_with_question"], true);
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s1","hook_event_name":"Stop","last_assistant_message":"Done.","background_tasks":[{"id":"b1","type":"shell","status":"running","command":"x".repeat(900),"description":"builds"}],"session_crons":[]
        })).unwrap();
        assert!(ev.payload.get("last_assistant_message").is_none());
        assert_eq!(ev.payload["last_assistant_message_chars"], 5);
        assert_eq!(
            ev.payload["last_assistant_message_ends_with_question"],
            false
        );
        let task = &ev.payload["background_tasks"][0];
        assert_eq!(
            task,
            &serde_json::json!({"id": "b1", "type": "shell", "status": "running"})
        );
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s1","hook_event_name":"PostToolUse","tool_name":"Agent","tool_use_id":"t","tool_input":{"prompt":"go","subagent_type":"Explore"},"tool_response":{"content":"long text","resolvedModel":"claude-haiku-4-5-20251001","totalToolUseCount":9,"usage":{"input_tokens":1},"toolStats":{"Read":4}}
        })).unwrap();
        assert!(ev.payload.get("tool_input").is_none());
        assert_eq!(
            ev.payload["tool_response"]["resolvedModel"],
            "claude-haiku-4-5-20251001"
        );
        assert_eq!(ev.payload["tool_response"]["totalToolUseCount"], 9);
        assert!(ev.payload["tool_response"].get("content").is_none());
        let ev = HookEvent::from_stdin(1, serde_json::json!({
            "session_id":"s1","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"gh api repos/x"},"permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"gh api:*"}]}]
        })).unwrap();
        assert_eq!(ev.payload["command"], "gh api");
        assert_eq!(
            ev.payload["permission_suggestions"],
            serde_json::json!([{"type": "addRules", "rules": []}])
        );
        assert_eq!(EVENTS.len(), 29);
    }

    /// Text in every field the contract has text in, and in some it does not have.
    fn noisy(event: &str) -> Value {
        let s = "SECRET text";
        let mut v = serde_json::json!({
            "session_id": "s1", "hook_event_name": event, "tool_name": "Bash", "tool_use_id": "t1",
            "transcript_path": s, "session_title": s, "title": s,
            "tool_input": {"content": s, "deep": [{"x": s}]},
            "tool_response": {"content": s, "stdout": s, "usage": {"input_tokens": 1, "note": s}, "toolStats": {"Read": 4, "x": s}},
            "tool_calls": [
                {"tool_name": "Bash", "tool_use_id": "a", "tool_input": {"command": s}, "tool_response": s},
                {"tool_name": "Read", "tool_use_id": "b", "tool_input": {"file_path": s}, "tool_response": [{"text": s}]},
            ],
            "prompt": s, "last_assistant_message": s, "command_args": s, "error_details": s,
            "task_subject": s, "task_description": s, "custom_instructions": s, "compact_summary": s,
            "requested_schema": {"properties": {"a": {"description": s}}}, "content": {"a": s}, "url": s,
            "attachments": [{"name": s}], "session_crons": [{"id": "c1", "prompt": s}],
            "plugin_notification": {"plugin": s},
            "something_new": {"nested": [{"text": s}]}, "another": s,
        });
        let wrong_shape = serde_json::json!({
            "prompt_id": {"x": s}, "agent_type": [s], "effort": {"level": {"x": s}}, "source": {"x": s}, "duration_ms": [s],
            "error": {"x": s}, "reason": [s], "permission_suggestions": [{"type": "addRules", "rules": [{"toolName": {"x": s}}], "note": s}, {"type": "setMode", "mode": s}],
            "prompt_chars": s, "message_chars": s, "has_url": s, "background_tasks": [s, {"id": {"x": s}, "type": "shell", "note": s}],
        });
        let wrong_shape = wrong_shape.as_object().unwrap().clone();
        v.as_object_mut().unwrap().extend(wrong_shape);
        v
    }

    #[test]
    fn a_tool_batch_leaves_only_its_number_of_calls() {
        let (home, path, mut w) = spool("batch");
        record(
            &home,
            1,
            &serde_json::to_vec(&noisy("PostToolBatch")).unwrap(),
        )
        .unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
        assert_eq!(w.poll()[0].payload, serde_json::json!({"tool_calls": 2}));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_unknown_event_keeps_its_name_and_none_of_its_text() {
        let (home, path, mut w) = spool("unknown");
        let mut v = noisy("SomethingNew");
        v["permission_mode"] = "plan".into();
        record(&home, 1, &serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
        let ev = &w.poll()[0];
        assert_eq!(ev.event, "SomethingNew");
        assert_eq!(ev.payload, serde_json::json!({"permission_mode": "plan"}));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn no_event_spools_text_and_cleaning_twice_changes_nothing() {
        for event in EVENTS.iter().chain(&["SomethingNew"]) {
            for tool in ["Bash", "Agent"] {
                let mut v = noisy(event);
                v["tool_name"] = tool.into();
                let ev = HookEvent::from_stdin(1, v).unwrap();
                assert!(
                    !serde_json::to_string(&ev).unwrap().contains("SECRET"),
                    "{event}: {ev:?}"
                );
                assert_eq!(ev.cleaned(), ev, "{event}");
                // A stored payload with text where a derived value belongs.
                let mut v = noisy(event);
                for key in [
                    "prompt",
                    "last_assistant_message",
                    "requested_schema",
                    "content",
                    "url",
                ] {
                    v.as_object_mut().unwrap().remove(key);
                }
                v["tool_calls"] = "SECRET text".into();
                let ev = HookEvent::from_stdin(1, v).unwrap();
                assert!(
                    !serde_json::to_string(&ev).unwrap().contains("SECRET"),
                    "{event}: {ev:?}"
                );
            }
        }
    }

    #[test]
    fn a_shown_text_is_kept_as_long_as_its_row() {
        for (event, key, max) in [
            ("PostToolUseFailure", "error", 60),
            ("StopFailure", "error", 60),
            ("Notification", "message", 80),
        ] {
            let long = "é".repeat(500);
            let mut v = serde_json::json!({"session_id": "s", "hook_event_name": event});
            v[key] = long.clone().into();
            let ev = HookEvent::from_stdin(1, v).unwrap();
            assert_eq!(
                ev.payload[key],
                crate::ui::fmt::clip(&long, max).as_str(),
                "{event}"
            );
        }
    }

    #[test]
    fn a_command_is_kept_only_where_it_is_read() {
        let has = |event: &str| {
            let v = serde_json::json!({
                "session_id": "s", "hook_event_name": event, "tool_name": "Bash",
                "tool_input": {"command": "ls"}
            });
            let ev = HookEvent::from_stdin(1, v).unwrap();
            ev.payload.get("command").is_some()
        };
        assert!(has("PermissionRequest"));
        for event in [
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "PermissionDenied",
            "SomethingNew",
        ] {
            assert!(!has(event), "{event}");
        }
    }

    fn payload(v: Value) -> Value {
        let ev = HookEvent::from_stdin(1, v).unwrap();
        assert_eq!(ev.cleaned(), ev);
        ev.payload
    }

    #[test]
    fn a_permission_prompt_keeps_the_shape_of_its_command() {
        for (tool, command, kept) in [
            ("Bash", "gh api repos/x -f body=SECRET", Some("gh api")),
            ("Bash", "curl --token=SECRET https://x", Some("curl")),
            // An assignment before the name is never the name (#68 review).
            ("Bash", "GITHUB_TOKEN=ghp_SECRET gh pr list", Some("gh pr")),
            ("Bash", "A=1 TOKEN=SECRET make check", Some("make check")),
            ("Bash", r#"TOKEN="SECRET x" gh pr view"#, Some("gh pr")),
            ("Bash", r#"TOKEN="SECRET x gh"#, Some("")),
            ("Bash", "TOKEN=SECRET", Some("")),
            // A substitution is one word: no part of it is a name (#89).
            ("Bash", "TOKEN=$(echo SECRET) gh pr list", Some("gh pr")),
            ("Bash", "TOKEN=$(pass show SECRET) make", Some("make")),
            ("Bash", "TOKEN=$(pass show SECRET", Some("")),
            ("Bash", "cd $(a && SECRET b) && make", Some("make")),
            ("Bash", "PGPASSWORD=`cat SECRET` psql -h x", Some("psql")),
            ("Bash", "X=${SECRET} make", Some("make")),
            ("Bash", "echo SECRET | sudo -S ls", Some("echo")),
            ("Bash", "echo secret", Some("echo")),
            ("Bash", "/Users/SECRET/bin/tool run", Some("tool")),
            ("Bash", "", Some("")),
            ("PowerShell", "Get-Item SECRET", None),
        ] {
            let p = payload(serde_json::json!({
                "session_id": "s", "hook_event_name": "PermissionRequest",
                "tool_name": tool, "tool_input": {"command": command}
            }));
            let stored = p.get("command").and_then(Value::as_str);
            assert_eq!(stored, kept, "{command}");
            assert_eq!(
                crate::ui::state::permission_key(tool, stored),
                crate::ui::state::permission_key(tool, Some(command)),
            );
        }
    }

    #[test]
    fn no_denial_reason_task_text_or_skill_command_is_kept() {
        // These carry commands and classifier text.
        let p = payload(serde_json::json!({
            "session_id": "s", "hook_event_name": "PermissionDenied", "tool_name": "Bash",
            "reason": "SECRET classifier text"
        }));
        assert!(p.get("reason").is_none());
        let p = payload(serde_json::json!({
            "session_id": "s", "hook_event_name": "PreSkillShellCommand",
            "command_name": "review", "tool_input": {"command": "curl -H SECRET"}
        }));
        assert!(p.get("tool_input").is_none());
        assert_eq!(p["command_name"], "review");
        let p = payload(serde_json::json!({
            "session_id": "s", "hook_event_name": "Stop",
            "background_tasks": [
                {"id": "a", "type": "shell", "status": "running", "command": "SECRET"},
                {"id": "b", "command": "SECRET", "description": "SECRET build"}
            ]
        }));
        assert_eq!(
            p["background_tasks"],
            serde_json::json!([{"id": "a", "type": "shell", "status": "running"}, {"id": "b"}])
        );
    }

    #[test]
    fn a_suggested_rule_with_content_is_never_kept() {
        let rule = |content: &str| {
            let p = payload(serde_json::json!({
                "session_id": "s", "hook_event_name": "PermissionRequest", "tool_name": "Bash",
                "permission_suggestions": [{"type": "addRules", "rules": [
                    {"toolName": "Bash", "ruleContent": content}, {"toolName": "Read"}
                ]}]
            }));
            p["permission_suggestions"][0]["rules"].clone()
        };
        // Without its content it would read as a bare `Bash`, which allows
        // all: the whole rule goes, and the coach builds one from the shape.
        assert_eq!(rule("gh api:*"), serde_json::json!([{"toolName": "Read"}]));
        assert_eq!(rule(""), serde_json::json!([{"toolName": "Read"}]));
    }

    /// `ev` without what the cleaning drops on purpose:
    /// a denial's reason, a skill's command, a task's texts, a suggested rule
    /// with content. Everything else must answer the same once cleaned.
    fn dropped_on_purpose(mut ev: HookEvent) -> HookEvent {
        let p = ev.payload.as_object_mut().unwrap();
        match ev.event.as_str() {
            "PermissionDenied" => drop(p.remove("reason")),
            "PreSkillShellCommand" => drop(p.remove("tool_input")),
            "Stop" => {
                for t in p
                    .get_mut("background_tasks")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    let t = t.as_object_mut().unwrap();
                    t.remove("description");
                    t.remove("command");
                }
            }
            "PermissionRequest" => {
                for s in p
                    .get_mut("permission_suggestions")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(rules) = s.get_mut("rules").and_then(Value::as_array_mut) {
                        rules.retain(|r| r.get("ruleContent").is_none());
                    }
                }
            }
            _ => {}
        }
        ev
    }

    /// One event of every kind as v0.11.0 wrote it, from `t0` on: the payload
    /// with everything its list of known fields let through.
    fn old_events(t0: i64) -> Vec<HookEvent> {
        let long = "prose ".repeat(50);
        let events = serde_json::json!([
            ["SessionStart", null, null, {"source": "resume", "model": "claude-opus-5", "context_tokens": 223927, "seconds_since_last_response": 7200, "prompt_cache_likely_expired": true, "estimated_cache_write_usd": 2.2393, "session_title": long}],
            ["UserPromptSubmit", null, null, {"prompt_chars": 12, "prompt_ends_with_question": true, "source": "user", "prompt_id": "p1", "effort": {"level": "high"}}],
            ["PreToolUse", "Bash", "t1", {"command": "ls -la"}],
            ["PostToolUse", "Bash", "t1", {"command": "ls -la", "duration_ms": 909}],
            ["PostToolUse", "Agent", "t2", {"duration_ms": 9000, "tool_response": {"resolvedModel": "claude-haiku-4-5-20251001", "totalToolUseCount": 9, "usage": {"input_tokens": 1, "service_tier": "standard", "server_tool_use": {"web_search_requests": 0}}, "status": "completed", "agentId": "a7", "toolStats": {"readCount": 4}}}],
            ["PermissionRequest", "Bash", "t3", {"command": "gh api repos/x", "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}, {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "gh api:*"}], "behavior": "allow", "destination": "localSettings"}]}],
            ["PostToolUse", "Bash", "t3", {"command": "gh api repos/x", "duration_ms": 500}],
            ["PostToolUseFailure", "Bash", "t4", {"command": "make", "duration_ms": 65, "is_interrupt": false, "error": long}],
            ["PermissionDenied", "Bash", "t5", {"command": "rm -r x", "reason": long}],
            ["StopFailure", null, null, {"error": "rate_limit", "error_details": long, "last_assistant_message_chars": 3, "last_assistant_message_ends_with_question": false}],
            ["PostToolBatch", null, null, {"tool_calls": [{"tool_name": "Bash", "tool_use_id": "t6", "tool_input": {"command": long}, "tool_response": long}, {"tool_name": "Read", "tool_use_id": "t7", "tool_input": {"file_path": "/x"}, "tool_response": [{"text": long}]}]}],
            ["Notification", null, null, {"notification_type": "permission_prompt", "message": long, "title": "Claude Code"}],
            ["Notification", null, null, {"notification_type": "other", "message": "from a plugin", "plugin_notification": {"plugin": "x"}}],
            ["Elicitation", null, null, {"mcp_server_name": "github", "mode": "form", "elicitation_id": "e1", "message_chars": 17, "schema_fields": 2}],
            ["ElicitationResult", null, null, {"mcp_server_name": "github", "mode": "form", "elicitation_id": "e1", "action": "accept", "content_fields": 2}],
            ["ConfigChange", null, null, {"source": "project_settings", "file_path": "/p/.claude/settings.json"}],
            ["CwdChanged", null, null, {"old_cwd": "/work/proj", "new_cwd": "/elsewhere/lib"}],
            ["DirectoryAdded", null, null, {"directory": "/x/y", "source": "slash_command"}],
            ["TeammateIdle", null, null, {"teammate_name": "t", "team_name": "x"}],
            ["PreSkillShellCommand", "Bash", "t8", {"command_name": "review", "command_source": "project", "invoked_by": "user", "tool_input": {"command": "git diff --stat ".repeat(10)}}],
            ["UserPromptExpansion", null, null, {"expansion_type": "slash_command", "command_name": "review", "command_args": long, "prompt_chars": 300, "prompt_ends_with_question": false}],
            ["InstructionsLoaded", null, null, {"file_path": "/p/CLAUDE.md", "memory_type": "Project", "load_reason": "session_start", "globs": ["*.rs"]}],
            ["TaskCreated", null, null, {"task_id": "1", "task_subject": long, "task_description": long}],
            ["TaskCompleted", null, null, {"task_id": "1", "task_subject": long}],
            ["PreCompact", null, null, {"trigger": "manual", "custom_instructions": long}],
            ["PostCompact", null, null, {"trigger": "manual", "compact_summary": long}],
            ["PreModelSwitch", null, null, {"from_model": "claude-opus-5", "to_model": "claude-sonnet-5", "requested_model": null, "source": "command", "context_tokens": 150000, "prompt_cache_warm": true, "cache_ttl": "1h", "estimated_cache_write_usd": 0.8, "pricing": "catalog"}],
            ["PostModelSwitch", null, null, {"from_model": "claude-opus-5", "to_model": "claude-sonnet-5", "requested_model": null, "source": "command", "context_tokens": 150000, "prompt_cache_warm": true, "cache_ttl": "1h", "estimated_cache_write_usd": 0.8, "pricing": "catalog"}],
            ["SubagentStart", null, null, {"agent_id": "a1", "agent_type": "Explore"}],
            ["PreToolUse", "Bash", "t9", {"agent_id": "a1", "agent_type": "Explore", "command": "ls"}],
            ["PostToolUse", "Bash", "t9", {"agent_id": "a1", "agent_type": "Explore", "command": "ls", "duration_ms": 120}],
            ["PostToolUseFailure", "Bash", "t9", {"agent_id": "a1", "agent_type": "Explore", "command": "ls", "duration_ms": 30, "error": long}],
            ["SubagentStop", null, null, {"agent_id": "a1", "agent_type": "Explore", "stop_hook_active": false, "agent_transcript_path": "/p/a1.jsonl", "last_assistant_message_chars": 40, "last_assistant_message_ends_with_question": false}],
            ["Stop", null, null, {"stop_hook_active": false, "last_assistant_message_chars": 40, "last_assistant_message_ends_with_question": true, "background_tasks": [{"id": "b1", "type": "shell", "status": "running", "command": long}, {"id": "b2", "type": "shell", "status": "running", "command": "cargo build", "description": long}, {"id": "b3", "type": "shell", "status": "running", "command": "cargo run", "description": null}], "session_crons": [{"id": "c1", "schedule": "* * * * *", "recurring": true, "prompt": long}, {"id": "c2", "recurring": false, "prompt": long}]}],
            ["SessionEnd", null, null, {"reason": "prompt_input_exit"}],
        ]);
        let text = |v: &Value| v.as_str().map(str::to_string);
        let mut out = Vec::new();
        for (i, row) in events.as_array().unwrap().iter().enumerate() {
            let mut payload = row[3].clone();
            payload["hook_event_name"] = row[0].clone();
            payload["session_id"] = "s1".into();
            payload["cwd"] = "/work/proj".into();
            payload["permission_mode"] = "acceptEdits".into();
            for (key, v) in [("tool_name", &row[1]), ("tool_use_id", &row[2])] {
                if !v.is_null() {
                    payload[key] = v.clone();
                }
            }
            out.push(HookEvent {
                at: t0 + 1_000 * i as i64,
                event: text(&row[0]).unwrap(),
                session_id: "s1".into(),
                tool_use_id: text(&row[2]),
                tool_name: text(&row[1]),
                payload,
            });
        }
        out
    }

    #[test]
    fn the_old_events_cover_every_event() {
        let old = old_events(0);
        for event in EVENTS {
            assert!(old.iter().any(|e| e.event == *event), "{event}");
        }
        for ev in old {
            let clean = ev.cleaned();
            assert_eq!(clean.cleaned(), clean, "{}", ev.event);
            let line = serde_json::to_string(&clean).unwrap();
            let beyond_any_cut = "prose ".repeat(80 / 6 + 1);
            assert!(!line.contains(&beyond_any_cut), "{}: {line}", ev.event);
        }
    }

    #[test]
    fn every_fixture_answers_the_same_from_a_cleaned_spool() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            n += 1;
            let lines = crate::transcript::parse_file(&path).unwrap();
            let answer = |clean: bool| {
                let mut s = crate::ui::State::new(crate::metrics::Pricing::bundled());
                for l in &lines {
                    s.apply(l);
                }
                let t0 = s.last_line_at_ms.unwrap();
                for ev in old_events(t0) {
                    s.apply_hook(&if clean {
                        ev.cleaned()
                    } else {
                        dropped_on_purpose(ev)
                    });
                }
                s.now_ms = t0 + 60_000;
                s.refresh_tasks(Vec::new());
                [
                    crate::query::dashboard(&s),
                    crate::query::summary(&s),
                    crate::query::tools(&s),
                    crate::query::coach(&s, None),
                    crate::query::events(&s, None),
                    crate::query::advice(&s),
                    crate::query::overview(&s, 60),
                    crate::query::ledger_json(&s, None),
                    crate::query::files(&s),
                    crate::query::agents(&s),
                    crate::query::prefix(&s),
                    crate::query::sources(&s),
                    Value::String(format!("{:?} {:?}", s.session, s.tasks)),
                ]
            };
            assert_eq!(answer(true), answer(false), "{}", path.display());
        }
        assert!(n >= 10, "{n}");
    }

    #[test]
    fn events_and_never_disjoint() {
        for ev in NEVER {
            assert!(!EVENTS.contains(ev), "{ev} is in both");
        }
        assert_eq!(NEVER.len(), 5);
        let mut seen = std::collections::BTreeSet::new();
        assert!(EVENTS.iter().all(|e| seen.insert(*e)), "no duplicates");
    }

    #[test]
    fn uninstall_removes_never_events_too() {
        let user = serde_json::json!({"hooks":{"Setup":[{"hooks":[{"type":"command","command":"mine.sh"}]}]}});
        let mut s = user.clone();
        for ev in NEVER.iter().filter(|e| **e != "Setup") {
            s["hooks"][*ev] =
                serde_json::json!([{"hooks":[{"type":"command","command":HOOK_COMMAND}]}]);
        }
        s["hooks"]["Setup"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"hooks":[{"type":"command","command":HOOK_COMMAND}]}));
        let out = without_hooks(&s);
        assert_eq!(out, user, "only the user's Setup hook is left");
        // And with_hooks never writes one.
        for ev in NEVER {
            assert!(with_hooks(&serde_json::json!({}))["hooks"]
                .get(*ev)
                .is_none());
        }
    }

    #[test]
    fn hooks_merge_and_unmerge_without_touching_user_hooks() {
        let user = serde_json::json!({"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"lint.sh"}]}]}});
        let w = with_hooks(&user);
        for ev in EVENTS {
            let groups = w["hooks"][*ev].as_array().unwrap();
            assert!(
                groups
                    .iter()
                    .any(|g| g["hooks"][0]["command"] == HOOK_COMMAND),
                "{ev}"
            );
        }
        assert_eq!(
            w["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "lint.sh",
            "user hook first"
        );
        assert_eq!(w["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        assert_eq!(with_hooks(&w), w, "idempotent");
        assert_eq!(without_hooks(&w), user, "restores exactly");
        assert_eq!(
            without_hooks(&with_hooks(&serde_json::json!({}))),
            serde_json::json!({})
        );
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use crate::metrics::Pricing;
    use crate::transcript::Line;
    use crate::ui::State;

    fn ev(event: &str, at: i64, id: &str) -> HookEvent {
        HookEvent {
            at,
            event: event.into(),
            session_id: "s".into(),
            tool_use_id: (!id.is_empty()).then(|| id.to_string()),
            tool_name: Some("Bash".into()),
            payload: serde_json::json!({}),
        }
    }

    #[test]
    fn exact_durations_permission_waits_and_compaction() {
        let mut s = State::new(Pricing::bundled());
        // Transcript: a Bash call issued at T, result at T+30s (includes the wait).
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"id":"m1","model":"claude-opus-5","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":150000}}}"#).unwrap());
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:30Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#).unwrap());
        let t0 = crate::metrics::cost::parse_ts_ms("2026-01-01T00:00:00Z").unwrap();
        assert_eq!(s.tools.get("t1").unwrap().duration_ms, Some(30_000));
        assert!(s.tools.get("t1").unwrap().approx_duration);

        s.apply_hook(&ev("PermissionRequest", t0 + 1_000, "t1"));
        assert!(s.session.permission_pending);
        s.apply_hook(&ev("PreToolUse", t0 + 25_000, "t1"));
        s.apply_hook(&ev("PostToolUse", t0 + 30_000, "t1"));
        let c = s.tools.get("t1").unwrap();
        assert_eq!(c.duration_ms, Some(5_000), "exact from hooks");
        assert!(!c.approx_duration);
        assert!(!s.session.permission_pending);
        assert_eq!(s.session.permission_waits, 1);
        // wait = post − perm − median(5 s, now exact) = 29 s − 5 s = 24 s
        assert_eq!(s.session.permission_wait_ms, 24_000);
        assert!(s.session.hooks_installed);

        let mut pre = ev("PreCompact", t0 + 40_000, "");
        pre.payload = serde_json::json!({"trigger": "auto"});
        s.apply_hook(&pre);
        assert_eq!(s.learned_thresholds.get("claude-opus-5"), Some(&150_000));
        assert!(s.events.iter().any(|e| e.text == "compacting at 150k"));
        assert!(s
            .events
            .iter()
            .any(|e| e.text.starts_with("Bash allowed after ≈0:24")));
    }

    fn with(event: &str, at: i64, id: &str, payload: serde_json::Value) -> HookEvent {
        let mut e = ev(event, at, id);
        e.payload = payload;
        e
    }

    #[test]
    fn cwd_changed_moves_display() {
        let mut s = State::new(Pricing::bundled());
        s.session.cwd = "/work/proj".into();
        assert_eq!(s.work_dir(), std::path::Path::new("/work/proj"));
        s.apply_hook(&with(
            "CwdChanged",
            1_000,
            "",
            serde_json::json!({"old_cwd":"/work/proj","new_cwd":"/elsewhere/lib"}),
        ));
        // Git and file paths follow; the session's own folder does not move.
        assert_eq!(s.work_dir(), std::path::Path::new("/elsewhere/lib"));
        assert_eq!(s.session.cwd, std::path::PathBuf::from("/work/proj"));
        assert!(s.events.iter().any(|e| e.text == "cwd proj → lib"));
    }

    #[test]
    fn directory_added_no_double_count() {
        let mut s = State::new(Pricing::bundled());
        let added = |dir: &str| {
            with(
                "DirectoryAdded",
                2_000,
                "",
                serde_json::json!({"directory": dir, "source": "command"}),
            )
        };
        s.apply_hook(&added("/x/y"));
        assert_eq!(s.added_dirs_count(), 1);
        // The status line names the same folder, and another: union by path.
        let st = crate::status::Sample::parse(
            r#"{"session_id":"s","workspace":{"added_dirs":["/x/y","/z"]}}"#,
        )
        .unwrap();
        s.apply_status(&st, &[]);
        assert_eq!(s.added_dirs_count(), 2);
        // The hook again, and one the status line already has.
        s.apply_hook(&added("/x/y"));
        s.apply_hook(&added("/z/"));
        assert_eq!(s.added_dirs_count(), 2);
        assert_eq!(
            s.events
                .iter()
                .filter(|e| e.text == "dir added · y")
                .count(),
            2
        );
    }

    #[test]
    fn skill_shell_counts() {
        let mut s = State::new(Pricing::bundled());
        let run = |name: &str, cmd: &str| {
            with(
                "PreSkillShellCommand",
                3_000,
                "",
                serde_json::json!({"command_name": name, "tool_input": {"command": cmd}}),
            )
        };
        s.apply_hook(&run("review", "git diff"));
        s.apply_hook(&run("review", "git log"));
        s.apply_hook(&run("deploy", "make"));
        assert_eq!(s.skill_shell["review"], 2);
        assert_eq!(s.skill_shell["deploy"], 1);
        assert!(s
            .events
            .iter()
            .any(|e| e.text == "skill shell: review · git diff"));
        let q = crate::query::tools(&s);
        assert_eq!(q["skill_shell"][0]["skill"], "deploy");
        assert_eq!(q["skill_shell"][1]["count"], 2);
    }

    #[test]
    fn teammate_idle_hook_reaches_a_team_loaded_later() {
        let mut s = State::new(Pricing::bundled());
        s.apply_hook(&with(
            "TeammateIdle",
            4_000,
            "",
            serde_json::json!({"teammate_name": "t", "team_name": "x"}),
        ));
        assert!(s.events.iter().any(|e| e.text == "t idle"));
        let mut team = crate::team::Team {
            name: "session-x".into(),
            source: crate::team::Source::Transcripts,
            members: Default::default(),
            looked_in: vec![],
            dir_seen: false,
        };
        team.members.insert(
            "t".into(),
            crate::team::Teammate::new("t", Pricing::bundled()),
        );
        s.team = Some(team);
        s.sync_teammate_idle();
        assert!(s.team.as_ref().unwrap().members["t"].is_hook_idle());
    }

    #[test]
    fn settings_row_names_the_file_and_source_on_either_separator() {
        let mut s = State::new(Pricing::bundled());
        for (at, path) in [
            (1_000, "/p/.claude/settings.json"),
            (2_000, r"C:\p\.claude\settings.local.json"),
        ] {
            s.apply_hook(&with(
                "ConfigChange",
                at,
                "",
                serde_json::json!({"source": "project_settings", "file_path": path}),
            ));
        }
        let rows: Vec<&str> = s.events.iter().map(|e| e.text.as_str()).collect();
        assert!(rows.contains(&"settings changed · settings.json (project_settings)"));
        assert!(rows.contains(&"settings changed · settings.local.json (project_settings)"));
        assert!(rows.iter().all(|r| !r.contains(".claude")), "{rows:?}");
    }

    #[test]
    fn teammate_idle_with_an_agent_id_still_reaches_the_arm() {
        let mut s = State::new(Pricing::bundled());
        s.apply_hook(&with(
            "TeammateIdle",
            4_000,
            "",
            serde_json::json!({"teammate_name": "t", "agent_id": "t@x", "agent_type": "w"}),
        ));
        assert!(s.events.iter().any(|e| e.text == "t idle"));
        assert!(s.agents.is_empty(), "not taken for a subagent's event");
    }

    #[test]
    fn mcp_prompts_wait_fifo_per_server_and_are_counted_by_action() {
        use crate::ui::state::WaitingKind;
        let mut s = State::new(Pricing::bundled());
        let el = |event: &str, at: i64, server: &str, action: &str| {
            with(
                event,
                at,
                "",
                serde_json::json!({"mcp_server_name": server, "action": action}),
            )
        };
        assert!(s.waiting().is_none());
        s.apply_hook(&el("Elicitation", 1_000, "github", ""));
        s.apply_hook(&el("Elicitation", 5_000, "linear", ""));
        s.apply_hook(&el("Elicitation", 9_000, "github", ""));
        let w = s.waiting().unwrap();
        assert_eq!((w.kind, w.since_ms), (WaitingKind::Elicitation, 1_000));
        assert_eq!(s.open_elicitation(), Some(("github", 1_000)));
        // Review Focus 1: the result pops github's OLDEST prompt; its second
        // stays open, and the oldest open is now linear's.
        s.apply_hook(&el("ElicitationResult", 11_000, "github", "accept"));
        assert_eq!(s.open_elicitation(), Some(("linear", 5_000)));
        assert_eq!(s.elicitations["github"].len(), 1);
        // Review Focus 2: a result for the other server leaves github's open.
        s.apply_hook(&el("ElicitationResult", 12_000, "linear", "decline"));
        assert_eq!(s.open_elicitation(), Some(("github", 9_000)));
        assert!(!s.elicitations.contains_key("linear"));
        s.apply_hook(&el("ElicitationResult", 20_000, "github", "cancel"));
        assert!(s.waiting().is_none());
        let w = s.elicitation_waits;
        assert_eq!((w.count, w.accept, w.decline, w.cancel), (3, 1, 1, 1));
        // 10 s + 7 s + 11 s
        assert_eq!(w.total_wait_ms, 28_000);
        // A result with nothing open counts as nothing.
        s.apply_hook(&el("ElicitationResult", 30_000, "ghost", "accept"));
        assert_eq!(s.elicitation_waits.total_wait_ms, 28_000);
        assert_eq!(
            (s.elicitation_waits.count, s.elicitation_waits.accept),
            (3, 1)
        );
        assert!(s.waiting().is_none());
    }

    #[test]
    fn an_mcp_result_closes_the_prompt_with_its_id() {
        let mut s = State::new(Pricing::bundled());
        let el = |event: &str, at: i64, id: &str| {
            with(
                event,
                at,
                "",
                serde_json::json!({"mcp_server_name": "github", "action": "accept", "elicitation_id": id}),
            )
        };
        s.apply_hook(&el("Elicitation", 1_000, "e1"));
        s.apply_hook(&el("Elicitation", 9_000, "e2"));
        // e2 is answered first: e1 stays open, since 1 s.
        s.apply_hook(&el("ElicitationResult", 10_000, "e2"));
        assert_eq!(s.open_elicitation(), Some(("github", 1_000)));
        assert_eq!(s.elicitation_waits.total_wait_ms, 1_000);
        // An id no open prompt has falls back on the oldest.
        s.apply_hook(&el("ElicitationResult", 11_000, "e9"));
        assert!(s.open_elicitation().is_none());
        assert_eq!(s.elicitation_waits.total_wait_ms, 11_000);
    }

    #[test]
    fn stop_and_the_next_prompt_clear_every_open_mcp_prompt() {
        for closer in ["Stop", "UserPromptSubmit"] {
            let mut s = State::new(Pricing::bundled());
            s.apply_hook(&with(
                "Elicitation",
                1_000,
                "",
                serde_json::json!({"mcp_server_name": "a"}),
            ));
            s.apply_hook(&with(
                "Elicitation",
                2_000,
                "",
                serde_json::json!({"mcp_server_name": "b"}),
            ));
            assert!(s.waiting().is_some());
            s.apply_hook(&ev(closer, 3_000, ""));
            assert!(s.waiting().is_none(), "{closer}");
            assert_eq!(s.elicitation_waits.count, 0, "cleared, not completed");
        }
    }

    #[test]
    fn the_mcp_waiting_line_is_the_same_text_on_every_surface_and_fits_the_width() {
        let long = "m".repeat(40);
        for server in ["github", long.as_str()] {
            let mut s = State::new(Pricing::bundled());
            s.apply_hook(&with(
                "Elicitation",
                1_000,
                "",
                serde_json::json!({"mcp_server_name": server}),
            ));
            let act = crate::dashboard::text_of(
                &crate::dashboard::snapshot(&s, &crate::advisor::Engine::for_state(&s))
                    .act
                    .line,
            );
            let state_line =
                crate::coach::state_line(&s, crate::advisor::SessionMode::Interactive).line;
            for line in [&act, &state_line] {
                assert!(line.chars().count() <= crate::coach::WIDTH, "{line}");
                assert!(line.starts_with("◆ WAITING "), "{line}");
                assert!(line.ends_with(" asks"), "{line}");
                assert!(line.contains("MCP "), "{line}");
            }
            if server == "github" {
                assert!(act.ends_with("— MCP github asks"), "{act}");
                assert!(state_line.ends_with("· MCP github asks"), "{state_line}");
            }
        }
    }

    #[test]
    fn every_field_of_the_spool_lands_in_state() {
        use crate::metrics::usage::BoundaryKind;
        let mut s = State::new(Pricing::bundled());
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"id":"m1","model":"claude-opus-5","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":1000}}}"#).unwrap());
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:30Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#).unwrap());
        let t0 = crate::metrics::cost::parse_ts_ms("2026-01-01T00:00:00Z").unwrap();
        // duration_ms is the tool's own run time: exact, no PreToolUse needed.
        s.apply_hook(&with("PostToolUse", t0 + 30_000, "t1", serde_json::json!({"duration_ms": 909, "permission_mode": "acceptEdits", "effort": {"level": "high"}, "prompt_id": "p1"})));
        let c = s.tools.get("t1").unwrap();
        assert_eq!(c.duration_ms, Some(909));
        assert!(!c.approx_duration);
        assert_eq!(s.session.permission_mode.as_deref(), Some("acceptEdits"));
        assert_eq!(s.status_facts.effort_level.as_deref(), Some("high"));
        assert_eq!(s.session.hook_prompt_id.as_deref(), Some("p1"));
        // A failure with its error and the interrupt flag.
        s.apply_hook(&with("PostToolUseFailure", t0 + 31_000, "t1", serde_json::json!({"duration_ms": 65, "error": "Command failed with exit code 1", "is_interrupt": false})));
        assert!(s
            .events
            .iter()
            .any(|e| e.text == "Bash failed: Command failed with exit code 1"));
        s.apply_hook(&with(
            "PostToolUseFailure",
            t0 + 32_000,
            "t1",
            serde_json::json!({"is_interrupt": true}),
        ));
        assert!(s.events.iter().any(|e| e.text == "Bash interrupted"));
        // Auto mode: the permission_prompt notification is the only WAITING sign.
        s.apply_hook(&with("Notification", t0 + 40_000, "", serde_json::json!({"notification_type": "permission_prompt", "message": "Claude needs your permission to use Bash"})));
        assert!(s.session.permission_pending);
        assert_eq!(s.session.permission_waiting_since_ms, Some(t0 + 40_000));
        assert_eq!(
            s.session.notification.as_ref().map(|(k, _)| k.as_str()),
            Some("permission_prompt")
        );
        s.apply_hook(&with(
            "UserPromptSubmit",
            t0 + 41_000,
            "",
            serde_json::json!({"prompt_chars": 12}),
        ));
        assert!(s.session.notification.is_none());
        // A resume: Claude Code's own cold-write estimate, and a boundary.
        s.apply_hook(&with("SessionStart", t0 + 50_000, "", serde_json::json!({"source": "resume", "seconds_since_last_response": 7200, "context_tokens": 223927, "prompt_cache_likely_expired": true, "estimated_cache_write_usd": 2.2393})));
        let r = s.session.resume.as_ref().unwrap();
        assert_eq!(r.source, "resume");
        assert_eq!(r.context_tokens, Some(223_927));
        assert_eq!(r.prompt_cache_likely_expired, Some(true));
        assert_eq!(r.estimated_cache_write_usd, Some(2.2393));
        assert_eq!(s.agg.boundaries.last().unwrap().kind, BoundaryKind::Resume);
        assert_eq!(s.session.start_source.as_deref(), Some("resume"));
        // Stop: background tasks, crons, the question flag; the task list follows.
        s.apply_hook(&with("Stop", t0 + 60_000, "", serde_json::json!({"background_tasks": [{"id": "b1", "type": "shell", "status": "running", "command": "cargo build --release", "description": "builds the thing"}], "session_crons": [{"id": "c1"}], "last_assistant_message_chars": 40, "last_assistant_message_ends_with_question": true})));
        assert_eq!(s.session.background_tasks.len(), 1);
        assert_eq!(s.session.background_tasks[0].kind, "shell");
        assert_eq!(s.session.session_crons, 1);
        assert_eq!(s.session.last_stop_asked, Some(true));
        s.refresh_tasks(Vec::new());
        assert_eq!(s.tasks.len(), 1);
        assert_eq!(s.tasks[0].description, "builds the thing");
        assert!(s.events.iter().any(|e| e.text == "Stop · 1 background"));
        // Listed again 10 s later, it has run since the first list; one new
        // to the list has not (#103).
        let task = |id: &str| serde_json::json!({"id": id, "type": "shell", "status": "running"});
        s.apply_hook(&with(
            "Stop",
            t0 + 70_000,
            "",
            serde_json::json!({"background_tasks": [task("b1"), task("b2")]}),
        ));
        s.refresh_tasks(Vec::new());
        let starts: Vec<i64> = s.tasks.iter().map(|t| t.started_at_ms).collect();
        assert_eq!(starts, [t0 + 60_000, t0 + 70_000]);
        // The new events.
        s.apply_hook(&with(
            "StopFailure",
            t0 + 61_000,
            "",
            serde_json::json!({"error": "rate_limit"}),
        ));
        assert!(s.events.iter().any(|e| e.text == "turn died: rate_limit"));
        s.apply_hook(&with("PreModelSwitch", t0 + 62_000, "", serde_json::json!({"from_model": "claude-opus-5", "to_model": "claude-sonnet-5", "prompt_cache_warm": true, "estimated_cache_write_usd": 0.8})));
        assert!(s.events.iter().any(|e| e.text
            == "model switch claude-opus-5 → claude-sonnet-5 · cache warm · re-write ≈$0.80"));
        s.apply_hook(&with(
            "PermissionDenied",
            t0 + 63_000,
            "",
            serde_json::json!({"reason": "matches deny rule"}),
        ));
        assert!(s
            .events
            .iter()
            .any(|e| e.text == "Bash denied: matches deny rule"));
        s.apply_hook(&with(
            "SessionEnd",
            t0 + 64_000,
            "",
            serde_json::json!({"reason": "prompt_input_exit"}),
        ));
        assert_eq!(s.session.end_reason.as_deref(), Some("prompt_input_exit"));
        // A subagent's tool events go to the agent, not the session's tools.
        s.apply_hook(&with(
            "PostToolUse",
            t0 + 65_000,
            "t9",
            serde_json::json!({"agent_id": "a1", "agent_type": "Explore", "duration_ms": 120}),
        ));
        s.apply_hook(&with(
            "PostToolUseFailure",
            t0 + 66_000,
            "t9",
            serde_json::json!({"agent_id": "a1", "agent_type": "Explore", "duration_ms": 30}),
        ));
        let a = s.agents.get("a1").unwrap();
        assert_eq!(a.agent_type, "Explore");
        assert_eq!(a.hook_tool_calls, 2);
        assert_eq!(a.hook_tool_errors, 1);
        assert_eq!(a.hook_tool_ms, 150);
        assert!(s.tools.get("t9").is_none());
    }
}
