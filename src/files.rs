//! Files the session touched, from file-tool inputs and results, plus git
//! line counts.
//!
//! Re-reads are counted the way the cost is paid: a `Read` that re-injects
//! the file counts, a ranged `Read` (offset/limit) or a `file_unchanged`
//! result (~30 tokens) does not, and a Bash `cat` / `sed -n` / `head` /
//! `tail` of a path counts like a `Read`. The counter resets when the file
//! changed under the model (an IDE edit, a stale-read recovery) and at every
//! context boundary, because the next read is then a fresh read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::git::ask;
use crate::metrics::cost::parse_ts_ms;
use crate::transcript::{AssistantBlock, AttachmentKind, Line, ReadKind, ToolUseDetail};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileStats {
    pub path: String,
    pub reads: usize,
    pub edits: usize,
    pub writes: usize,
    pub last_touch_ms: i64,
    /// Whole-file reads since the last edit/write (or boundary).
    pub reads_since_edit: usize,
    /// Reads that cost nothing to speak of: ranged, or `file_unchanged`.
    pub cheap_reads: usize,
    /// Bash reads (`cat`, `sed -n`, `head`, `tail`) of this path.
    pub bash_reads: usize,
    /// `edit → re-read → edit` sequences: the model re-read the file it had
    /// just changed before changing it again.
    pub edit_reread_edit: usize,
    /// The person edited it in the IDE, or a stale-read recovery happened,
    /// since the model last touched it.
    pub stale: bool,
    /// Something other than Claude's file tools changed it: the IDE, a
    /// command, or a stale-read recovery said so. Never taken back.
    pub changed_outside: bool,
    /// Times the person edited it in the IDE (`edited_text_file`).
    pub ide_edits: usize,
    /// When the IDE last edited it (epoch ms), 0 = never.
    pub ide_edited_at_ms: i64,
    /// Checkpoint version from `file-history-delta` (rewind points).
    pub checkpoint_version: Option<u64>,
    /// Edits in the current turn.
    pub edits_this_turn: usize,
    /// The session made the file: a Write or Edit found none before it.
    pub created: bool,
    /// Lines against the commit the session started on ([`count_lines`]).
    pub lines_added: Option<u64>,
    pub lines_removed: Option<u64>,
    /// Git says it is as it was when the session started.
    pub is_same: bool,
    /// Git was asked about it since it was first seen.
    asked: bool,
    /// How far its first change was: 1 called for, 2 made; and when git was
    /// last asked.
    stage: u8,
    asked_stage: u8,
    /// After the last edit: 0 = nothing read since, 1 = read once…
    last_was_edit: bool,
    reread_after_edit: bool,
}

impl FileStats {
    pub fn touches(&self) -> usize {
        self.reads + self.edits + self.writes
    }
    /// ≥ 3 whole-file reads with no edit in between.
    pub fn reread_warning(&self) -> bool {
        self.reads_since_edit >= 3
    }

    /// Claude changed it with one of its file tools.
    pub fn edited(&self) -> bool {
        self.edits + self.writes > 0
    }
    /// Lines added and removed, where git has them.
    pub fn lines(&self) -> Option<(u64, u64)> {
        self.lines_added.zip(self.lines_removed)
    }
    fn set_lines(&mut self, said: Said) {
        (self.lines_added, self.lines_removed) = said.lines.unzip();
        self.is_same = said.is_same;
        self.asked = true;
        self.asked_stage = self.stage;
    }

    /// Whether "it did not change" is worth a question: for a file Claude
    /// changed, or one read often.
    fn needs_same(&self) -> bool {
        self.edited() || self.changed_outside || self.reads >= crate::files_page::READ_OFTEN
    }

    fn note_read(&mut self, cheap: bool) {
        self.reads += 1;
        if cheap {
            self.cheap_reads += 1;
            return;
        }
        self.reads_since_edit += 1;
        if self.last_was_edit {
            self.reread_after_edit = true;
        }
    }

    fn note_edit(&mut self, write: bool) {
        self.stage = self.stage.max(1);
        if write {
            self.writes += 1;
        } else {
            self.edits += 1;
        }
        if self.reread_after_edit {
            self.edit_reread_edit += 1;
        }
        self.reads_since_edit = 0;
        self.stale = false;
        self.last_was_edit = true;
        self.reread_after_edit = false;
        self.edits_this_turn += 1;
    }

    fn reset(&mut self, stale: bool) {
        self.reads_since_edit = 0;
        self.last_was_edit = false;
        self.reread_after_edit = false;
        self.stale = stale;
        self.changed_outside |= stale;
    }
}

/// A `Read` issued and not yet answered.
#[derive(Clone)]
struct PendingRead {
    path: String,
    /// `offset` / `limit` in the input: a slice, not the file.
    ranged: bool,
}

/// Whether git was asked for the files' line counts, and why there are none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineCounts {
    /// Not asked: a point in time, or not yet.
    #[default]
    NotAsked,
    /// Git did not answer.
    Unread,
    Known,
    /// The session's folder is in no git repository.
    NoRepo,
    /// The session's folder is gone.
    NoFolder,
    /// Git answered, but every changed file is in another repository, or in
    /// none.
    Elsewhere,
}

impl LineCounts {
    /// Git answered for the session's repository.
    pub fn is_answer(self) -> bool {
        matches!(self, LineCounts::Known | LineCounts::Elsewhere)
    }
}

/// Git's word on one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Said {
    lines: Option<(u64, u64)>,
    is_same: bool,
}

/// One reading of git, by path; with each file its stage then.
#[derive(Debug, Clone, Default)]
pub struct Counted {
    counts: LineCounts,
    said: HashMap<String, (Said, u8)>,
}

#[derive(Debug, Clone, Default)]
pub struct Files {
    pub files: BTreeMap<String, FileStats>,
    pub counts: LineCounts,
    seen_tool_uses: HashSet<String>,
    pending_reads: HashMap<String, PendingRead>,
    /// Bash calls whose command reads paths, awaiting their result.
    pending_bash: HashMap<String, Vec<String>>,
    /// Edit/Write calls awaiting their result (for `staleRecovered`).
    pending_edits: HashMap<String, String>,
    /// The session's working directory, to resolve relative Bash paths.
    cwd: Option<PathBuf>,
}

impl std::fmt::Debug for PendingRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PendingRead({}, ranged={})", self.path, self.ranged)
    }
}

impl Files {
    pub fn set_cwd(&mut self, cwd: &Path) {
        if self.cwd.is_none() && !cwd.as_os_str().is_empty() {
            self.cwd = Some(cwd.to_path_buf());
        }
    }

    /// The session moved to another folder (`CwdChanged`): relative Bash
    /// paths resolve there from now on.
    pub fn move_cwd(&mut self, cwd: &Path) {
        if !cwd.as_os_str().is_empty() {
            self.cwd = Some(cwd.to_path_buf());
        }
    }

    fn entry(&mut self, path: &str) -> &mut FileStats {
        let path = &plain(path);
        self.files
            .entry(path.to_string())
            .or_insert_with(|| FileStats {
                path: path.to_string(),
                ..Default::default()
            })
    }

    /// The key a Bash path maps to: an existing entry it ends with, else the
    /// path resolved against the working directory.
    pub(crate) fn key_of(&self, raw: &str) -> String {
        // The file that is there goes before one whose path only ends so.
        if let Some(c) = self.cwd.as_ref().filter(|_| !raw.starts_with('/')) {
            let here = plain(&c.join(raw).to_string_lossy());
            if self.files.contains_key(&here) || Path::new(&here).is_file() {
                return here;
            }
        }
        let end = format!("/{}", raw.trim_start_matches("./"));
        let is_it = |k: &&String| k.as_str() == raw || k.ends_with(&end);
        if let Some(k) = self.files.keys().find(is_it) {
            return k.clone();
        }
        if raw.starts_with('/') {
            return plain(raw);
        }
        match &self.cwd {
            Some(c) => plain(&c.join(raw).to_string_lossy()),
            None => plain(raw),
        }
    }

    /// A context boundary (`/clear`, compaction, resume): every re-read
    /// counter starts over.
    pub fn boundary(&mut self) {
        for f in self.files.values_mut() {
            f.reset(false);
        }
    }

    /// A new turn: per-turn edit counts start over.
    pub fn new_turn(&mut self) {
        for f in self.files.values_mut() {
            f.edits_this_turn = 0;
        }
    }

    pub fn push(&mut self, line: &Line) {
        match line {
            Line::Assistant(a) => self.push_assistant(a),
            Line::User(u) => self.push_user(u),
            Line::Attachment(att) => {
                if let AttachmentKind::EditedTextFile { filename, .. } = att.kind() {
                    let key = self.key_of(&filename);
                    let at = att.timestamp.as_deref().and_then(parse_ts_ms).unwrap_or(0);
                    if let Some(f) = self.files.get_mut(&key) {
                        f.reset(true);
                        f.ide_edits += 1;
                        f.ide_edited_at_ms = f.ide_edited_at_ms.max(at);
                    }
                }
            }
            Line::FileHistoryDelta(d) => {
                if let (Some(p), Some(b)) = (&d.tracking_path, &d.backup) {
                    let key = self.key_of(p);
                    if let Some(f) = self.files.get_mut(&key) {
                        f.checkpoint_version = Some(b.version);
                    }
                }
            }
            Line::System(s) => {
                use crate::transcript::SystemKind;
                if matches!(
                    s.kind(),
                    SystemKind::CompactBoundary | SystemKind::MicrocompactBoundary
                ) {
                    self.boundary();
                }
            }
            Line::ContinuedIn(_) => self.boundary(),
            _ => {}
        }
    }

    fn push_assistant(&mut self, a: &crate::transcript::AssistantLine) {
        let at = a.timestamp.as_deref().and_then(parse_ts_ms).unwrap_or(0);
        for b in &a.message.content {
            let AssistantBlock::ToolUse { id, name, input } = b else {
                continue;
            };
            if !self.seen_tool_uses.insert(id.clone()) {
                continue;
            }
            let path = input
                .get("file_path")
                .or_else(|| input.get("notebook_path"))
                .and_then(|v| v.as_str());
            match (name.as_str(), path) {
                ("Read", Some(p)) => {
                    let ranged = input.get("offset").is_some() || input.get("limit").is_some();
                    let f = self.entry(p);
                    f.last_touch_ms = f.last_touch_ms.max(at);
                    self.pending_reads.insert(
                        id.clone(),
                        PendingRead {
                            path: p.to_string(),
                            ranged,
                        },
                    );
                }
                ("Edit" | "MultiEdit" | "NotebookEdit", Some(p)) => {
                    let f = self.entry(p);
                    f.note_edit(false);
                    f.last_touch_ms = f.last_touch_ms.max(at);
                    self.pending_edits.insert(id.clone(), p.to_string());
                }
                ("Write", Some(p)) => {
                    let f = self.entry(p);
                    f.note_edit(true);
                    f.last_touch_ms = f.last_touch_ms.max(at);
                    self.pending_edits.insert(id.clone(), p.to_string());
                }
                ("Bash", _) => {
                    let cmd = input.get("command").and_then(|v| v.as_str()).unwrap_or("");
                    if crate::phase::read_only_bash(cmd) {
                        let paths = bash_read_paths(cmd);
                        if !paths.is_empty() {
                            self.pending_bash.insert(id.clone(), paths);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn push_user(&mut self, u: &crate::transcript::UserLine) {
        let detail = u.tool_use_detail();
        for r in u.message.content.tool_results() {
            if let Some(p) = self.pending_reads.remove(&r.tool_use_id) {
                let cheap = p.ranged
                    || matches!(
                        &detail,
                        Some(ToolUseDetail::Read(rd)) if rd.kind == ReadKind::FileUnchanged || rd.is_ranged()
                    );
                if !r.is_error {
                    self.entry(&p.path).note_read(cheap);
                }
            }
            if let Some(paths) = self.pending_bash.remove(&r.tool_use_id) {
                if !r.is_error {
                    for raw in paths {
                        let key = self.key_of(&raw);
                        let f = self.entry(&key);
                        f.bash_reads += 1;
                        f.note_read(false);
                    }
                }
            }
            if let Some(path) = self.pending_edits.remove(&r.tool_use_id) {
                self.entry(&path).stage = 2;
                if let Some(ToolUseDetail::Edit(e) | ToolUseDetail::Write(e)) = &detail {
                    if e.stale_recovered {
                        self.entry(&path).reset(true);
                    }
                    if e.new_file {
                        self.entry(&path).created = true;
                    }
                }
            }
            if let Some(ToolUseDetail::Bash(b)) = &detail {
                for raw in &b.bash_edit_files {
                    let key = self.key_of(raw);
                    if let Some(f) = self.files.get_mut(&key) {
                        f.changed_outside = true;
                    }
                }
                for raw in &b.stale_read_paths {
                    let key = self.key_of(raw);
                    self.entry(&key).reset(true);
                }
            }
        }
    }

    /// Apply `git diff --numstat` figures (paths relative to `cwd`).
    pub fn apply_numstat(&mut self, cwd: &Path, numstat: &[(String, u64, u64)]) {
        let by_path: HashMap<&str, (u64, u64)> = numstat
            .iter()
            .map(|(p, a, d)| (p.as_str(), (*a, *d)))
            .collect();
        for f in self.files.values_mut() {
            let rel = Path::new(&f.path)
                .strip_prefix(cwd)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| f.path.clone());
            let lines = by_path.get(rel.as_str()).copied();
            f.set_lines(Said {
                lines,
                is_same: lines.is_none_or(|l| l == (0, 0)),
            });
        }
        self.counts = LineCounts::Known;
    }

    /// A file was edited that git was not asked about yet.
    pub fn has_uncounted_edit(&self) -> bool {
        self.files.values().any(|f| f.stage > f.asked_stage)
    }

    /// What git was asked and said, for the next state of the same session.
    pub fn counted(&self) -> Counted {
        let asked = self.files.values().filter(|f| f.asked);
        Counted {
            counts: self.counts,
            said: asked
                .map(|f| {
                    let (lines, is_same) = (f.lines(), f.is_same);
                    (f.path.clone(), (Said { lines, is_same }, f.asked_stage))
                })
                .collect(),
        }
    }

    /// An earlier reading, for the files that were in it.
    pub fn apply_counted(&mut self, read: &Counted) {
        self.counts = read.counts;
        for (path, (said, stage)) in &read.said {
            if let Some(f) = self.files.get_mut(path) {
                f.set_lines(*said);
                f.asked_stage = *stage;
            }
        }
    }

    pub fn total_lines(&self) -> (u64, u64) {
        self.files.values().fold((0, 0), |(a, d), f| {
            (
                a + f.lines_added.unwrap_or(0),
                d + f.lines_removed.unwrap_or(0),
            )
        })
    }
}

/// `path` without `.`, `..` and doubled slashes: one spelling a file.
pub(crate) fn plain(path: &str) -> String {
    let mut out = PathBuf::new();
    for part in Path::new(path).components() {
        match (part, out.components().next_back()) {
            (Component::CurDir, _) | (Component::ParentDir, Some(Component::RootDir)) => {}
            (Component::ParentDir, Some(Component::Normal(_))) => {
                out.pop();
            }
            (part, _) => out.push(part),
        }
    }
    out.to_string_lossy().into_owned()
}

/// Paths a read-only Bash command reads: the file arguments of `cat`,
/// `sed -n`, `head`, `tail` segments.
pub(crate) fn bash_read_paths(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for seg in cmd.split(['|', ';', '\n']) {
        let seg = seg.trim().trim_start_matches("&&").trim();
        let mut words = seg.split_whitespace();
        let Some(head) = words.next() else { continue };
        let is_reader =
            matches!(head, "cat" | "head" | "tail") || (head == "sed" && seg.contains(" -n"));
        if !is_reader {
            continue;
        }
        for w in words {
            let w = w.trim_matches(['\'', '"']);
            if w.starts_with('-') || w.is_empty() {
                continue;
            }
            if (w.contains('/') || w.contains('.')) && !out.contains(&w.to_string()) {
                out.push(w.to_string());
            }
        }
    }
    out
}

/// Where a session's changes count from: the repository its folder is in,
/// and the commit that was checked out when it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    root: PathBuf,
    commit: String,
    /// The repository had no commit yet; `commit` is the empty tree.
    is_unborn: bool,
}

impl Base {
    /// `since_ms`: the transcript's first line.
    pub fn of(cwd: &Path, since_ms: Option<i64>) -> Result<Base, LineCounts> {
        if !cwd.is_dir() {
            return Err(LineCounts::NoFolder);
        }
        // Any other command that answers: git is there, the repository is not.
        let Some(prefix) = ask(cwd, &["rev-parse", "--show-prefix"]) else {
            // There is one and git does not open it: another owner's, broken.
            let is_refused = cwd.ancestors().any(|d| d.join(".git").exists());
            return Err(match ask(cwd, &["version"]) {
                Some(_) if !is_refused => LineCounts::NoRepo,
                _ => LineCounts::Unread,
            });
        };
        let prefix = PathBuf::from(line_of(&prefix));
        // The folder's own spelling is kept (a link in it stays one), because
        // the session's paths are spelled the same way.
        let root = match cwd.ends_with(&prefix) {
            true => cwd.ancestors().nth(prefix.components().count()),
            false => None,
        };
        let root = match root {
            Some(r) => r.to_path_buf(),
            None => ask(cwd, &["rev-parse", "--show-toplevel"])
                .map(|r| PathBuf::from(line_of(&r)))
                .ok_or(LineCounts::Unread)?,
        };
        let commit_of = |args: &[&str]| {
            let id = line_of(&ask(&root, args)?);
            (!id.is_empty()).then_some(id)
        };
        let head = || commit_of(&["rev-parse", "--verify", "-q", "HEAD"]);
        // The reflog knows what was checked out then; without an entry that
        // old, the newest commit from before.
        let found = match since_ms.map(|ms| (ms.div_euclid(1000), crate::git::iso(ms))) {
            None => head(),
            Some((secs, t)) if reflog_reaches(&root, secs) => {
                commit_of(&["rev-parse", "--verify", "-q", &format!("HEAD@{{{t}}}")])
            }
            Some((_, t)) => {
                let before = format!("--before={t}");
                commit_of(&["rev-list", "-1", "--first-parent", &before, "HEAD"])
            }
        };
        let is_unborn = found.is_none();
        let commit = found
            .or_else(|| commit_of(&["hash-object", "-t", "tree", "--stdin"]))
            .ok_or(LineCounts::Unread)?;
        Ok(Base {
            root,
            commit,
            is_unborn,
        })
    }

    /// `path` from the root, for a file under it: one path outside, and git
    /// answers for none.
    fn inside(&self, path: &str) -> Option<String> {
        let path = plain(path);
        let rel = Path::new(&path).strip_prefix(&self.root).ok()?.to_str()?;
        (!rel.is_empty() && !rel.contains('\0')).then(|| rel.to_string())
    }

    /// Those of `paths` that differ from the base, with the lines added and
    /// removed; none where git counts no lines (binary, `-diff`).
    fn changed(&self, paths: &[&str]) -> Option<HashMap<String, Option<(u64, u64)>>> {
        let mut args = vec!["diff", "--numstat", "--no-renames", "--no-relative"];
        args.extend(["--no-ext-diff", "--no-textconv", "-z", &self.commit, "--"]);
        args.extend(paths);
        let out = ask(&self.root, &args)?;
        let one = |l: &str| {
            let mut it = l.splitn(3, '\t');
            let (added, removed) = (it.next()?.parse().ok(), it.next()?.parse().ok());
            Some((it.next()?.to_string(), added.zip(removed)))
        };
        let out = String::from_utf8_lossy(&out);
        Some(out.split('\0').filter_map(one).collect())
    }

    /// Those of `paths` that git lists, by its letter: `H` tracked and looked
    /// at, `?` not tracked, others tracked and not looked at (a sparse
    /// checkout, `--assume-unchanged`).
    fn listed(&self, paths: &[&str]) -> Option<HashMap<String, char>> {
        let mut args = vec!["ls-files", "-z", "-v", "--cached", "--others"];
        args.extend(["--full-name", "--"]);
        args.extend(paths);
        let out = ask(&self.root, &args)?;
        let one = |l: &str| {
            let (letter, path) = l.split_once(' ')?;
            Some((path.to_string(), letter.chars().next()?))
        };
        let out = String::from_utf8_lossy(&out);
        Some(out.split('\0').filter_map(one).collect())
    }

    /// Those of `paths` that the base has.
    fn had(&self, paths: &[&str]) -> Option<HashSet<String>> {
        let mut args = vec!["ls-tree", "-z", "--name-only", "--full-tree"];
        args.extend([self.commit.as_str(), "--"]);
        args.extend(paths);
        let out = ask(&self.root, &args)?;
        let out = String::from_utf8_lossy(&out);
        Some(out.split('\0').map(str::to_string).collect())
    }

    /// Whether a part of `rel` is a link: git follows none.
    fn is_linked(&self, rel: &str) -> bool {
        let parts = Path::new(rel).ancestors();
        parts
            .filter(|p| !p.as_os_str().is_empty())
            .any(|p| self.root.join(p).is_symlink())
    }

    /// Whether `rel` is in a repository of its own below the root.
    fn is_nested(&self, rel: &str) -> bool {
        let folders = Path::new(rel).ancestors().skip(1);
        folders
            .filter(|d| !d.as_os_str().is_empty())
            .any(|d| self.root.join(d).join(".git").exists())
    }
}

/// Whether HEAD's reflog has an entry from `secs` or before. For an earlier
/// time `HEAD@{time}` is its oldest entry, and only a message says so.
fn reflog_reaches(root: &Path, secs: i64) -> bool {
    let args = ["log", "-g", "--no-show-signature", "--date=unix"];
    let Some(out) = ask(root, &[&args[..], &["--format=%gd", "HEAD", "--"]].concat()) else {
        return false;
    };
    // `HEAD@{1767261600}`
    let at = |l: &str| l.split_once("@{")?.1.strip_suffix('}')?.parse().ok();
    let out = String::from_utf8_lossy(&out);
    out.lines().filter_map(at).any(|t: i64| t <= secs)
}

fn line_of(out: &[u8]) -> String {
    let text = String::from_utf8_lossy(out);
    text.strip_suffix('\n').unwrap_or(&text).to_string()
}

/// Paths in one git command.
const PATHS_PER_CALL: usize = 200;
/// A new file larger than this is not read for its lines.
const COUNTED_BYTES: u64 = 2 << 20;

/// Asks git for the lines of the session's files, and only of them. Without
/// a base, or without an answer, there are none and `files.counts` says why.
pub fn count_lines(files: &mut Files, base: &Result<Base, LineCounts>) {
    let counted = match base {
        Ok(base) => lines_by_path(files, base).ok_or(LineCounts::Unread),
        Err(why) => Err(*why),
    };
    let is_elsewhere = |base: &Base| {
        let mut edited = files.files.values().filter(|f| f.edited()).peekable();
        edited.peek().is_some()
            && edited.all(|f| base.inside(&f.path).is_none_or(|rel| base.is_nested(&rel)))
    };
    files.counts = match (&counted, base) {
        (Err(why), _) => *why,
        (Ok(_), Ok(base)) if is_elsewhere(base) => LineCounts::Elsewhere,
        (Ok(_), _) => LineCounts::Known,
    };
    let counted = counted.unwrap_or_default();
    for f in files.files.values_mut() {
        f.set_lines(counted.get(&f.path).copied().unwrap_or_default());
    }
}

/// Git's word by the file's own path. A file is in it only when git speaks
/// of it: its silence is no zero.
fn lines_by_path(files: &Files, base: &Base) -> Option<HashMap<String, Said>> {
    let same = |lines| Said {
        lines,
        is_same: true,
    };
    let inside: Vec<(String, &FileStats)> = files
        .files
        .values()
        // Without a commit from before, git cannot say what was in a file
        // that was there already.
        .filter(|f| f.created || !base.is_unborn)
        .filter_map(|f| Some((base.inside(&f.path)?, f)))
        .filter(|(rel, _)| !base.is_linked(rel))
        .collect();
    let mut out = HashMap::new();
    for part in inside.chunks(PATHS_PER_CALL) {
        let paths: Vec<&str> = part.iter().map(|(rel, _)| rel.as_str()).collect();
        let changed = base.changed(&paths)?;
        let (known, rest): (Vec<_>, Vec<_>) =
            part.iter().partition(|(rel, _)| changed.contains_key(rel));
        // Only added lines: a file the session committed may have been there
        // before, untracked.
        let is_all_new = |rel: &str, f: &FileStats| {
            !f.created && matches!(changed.get(rel), Some(Some((1.., 0))))
        };
        let maybe: Vec<&str> = known
            .iter()
            .filter(|(rel, f)| is_all_new(rel, f))
            .map(|(rel, _)| rel.as_str())
            .collect();
        let had = match maybe.is_empty() {
            true => HashSet::new(),
            false => base.had(&maybe)?,
        };
        for (rel, f) in known {
            let Some(lines) = changed[rel] else { continue };
            if is_all_new(rel, f) && !had.contains(rel) {
                continue;
            }
            // Touched and still the same: no change of a file only read.
            let said = match lines {
                (0, 0) => same(f.edited().then_some(lines)),
                _ => Said {
                    lines: Some(lines),
                    is_same: false,
                },
            };
            out.insert(f.path.clone(), said);
        }
        let rest: Vec<_> = rest.into_iter().filter(|(_, f)| f.needs_same()).collect();
        if rest.is_empty() {
            continue;
        }
        let paths: Vec<&str> = rest.iter().map(|(rel, _)| rel.as_str()).collect();
        let listed = base.listed(&paths)?;
        for (rel, f) in rest {
            let said = match listed.get(rel) {
                // As it was when the session started.
                Some('H') => same(f.edited().then_some((0, 0))),
                Some('?') if f.created => Said {
                    lines: lines_in(Path::new(&f.path)).map(|n| (n, 0)),
                    is_same: false,
                },
                // Made and removed again.
                None if f.created && !Path::new(&f.path).exists() => same(Some((0, 0))),
                // What was there before the session, git cannot say.
                _ => continue,
            };
            out.insert(f.path.clone(), said);
        }
    }
    Some(out)
}

/// The lines of a text file; its text is dropped here.
fn lines_in(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > COUNTED_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let breaks = bytes.iter().filter(|b| **b == b'\n').count() as u64;
    let open = bytes.last().is_some_and(|b| *b != b'\n');
    Some(breaks + open as u64)
}

/// `(path, added, removed)` for the working tree vs `base`; None when git
/// does not say (no commit yet).
pub fn numstat(cwd: &Path, base: &str) -> Option<Vec<(String, u64, u64)>> {
    crate::git::note_shellout();
    let out = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["diff", "--numstat", base])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(parse_numstat(&String::from_utf8_lossy(&out.stdout)))
}

pub fn parse_numstat(text: &str) -> Vec<(String, u64, u64)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let a = it.next()?.parse().unwrap_or(0); // "-" for binary
            let d = it.next()?.parse().unwrap_or(0);
            Some((it.next()?.to_string(), a, d))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::parse_file;

    #[test]
    fn fixture_files() {
        let mut f = Files::default();
        for l in parse_file(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl"))
            .unwrap()
        {
            f.push(&l);
        }
        assert_eq!(f.files.len(), 4);
        assert_eq!(f.files.values().map(|x| x.reads).sum::<usize>(), 3);
        assert_eq!(f.files.values().map(|x| x.writes).sum::<usize>(), 1);
        assert!(f.files.values().all(|x| !x.reread_warning()));
    }

    #[test]
    fn fixture_b_counts_bash_reads_and_resets_on_ide_edits() {
        let mut f = Files::default();
        f.set_cwd(Path::new("/home/user/project"));
        for l in parse_file(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl"))
            .unwrap()
        {
            f.push(&l);
        }
        assert!(f.files.len() > 10, "{}", f.files.len());
        let edits: usize = f.files.values().map(|x| x.edits + x.writes).sum();
        assert_eq!(edits, 30);
        assert!(
            f.files.values().any(|x| x.bash_reads > 0),
            "sed -n / cat reads count"
        );
        assert!(
            f.files.values().any(|x| x.checkpoint_version.is_some()),
            "file-history-delta"
        );
        // The IDE edits (edited_text_file) reset their files' counters; the
        // model edited all three again afterwards, so none is stale now.
        assert_eq!(f.files.values().map(|x| x.ide_edits).sum::<usize>(), 3);
        assert!(f.files.values().all(|x| !x.stale));
    }

    fn call(id: &str, tool: &str, input: &str, t: u32) -> Line {
        Line::parse(&format!(
            r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:{t:02}Z","message":{{"id":"{id}","model":"m","content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{input}}}],"usage":{{}}}}}}"#
        ))
        .unwrap()
    }

    fn result(id: &str, tur: &str, t: u32) -> Line {
        Line::parse(&format!(
            r#"{{"type":"user","timestamp":"2026-01-01T00:00:{t:02}Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"x"}}]}},"toolUseResult":{tur}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn numstat_stays_relative_to_the_original_folder_after_a_cwd_change() {
        let mut f = Files::default();
        f.set_cwd(Path::new("/repo"));
        f.push(&call(
            "w1",
            "Write",
            r#"{"file_path":"/repo/src/a.rs","content":"x"}"#,
            1,
        ));
        f.push(&result("w1", r#"{"type":"create"}"#, 2));
        f.move_cwd(Path::new("/repo/src"));
        let ns = parse_numstat("3\t1\tsrc/a.rs\n");
        // The numstat of the original repo root resolves the file.
        f.apply_numstat(Path::new("/repo"), &ns);
        assert_eq!(f.files["/repo/src/a.rs"].lines_added, Some(3));
        assert_eq!(f.files["/repo/src/a.rs"].lines_removed, Some(1));
        // Relative to the moved folder it would not: why attach keeps the original.
        f.apply_numstat(Path::new("/repo/src"), &ns);
        assert_eq!(f.files["/repo/src/a.rs"].lines_added, None);
    }

    #[test]
    fn reread_rules() {
        let mut f = Files::default();
        f.set_cwd(Path::new("/repo"));
        let whole = r#"{"type":"text","file":{"filePath":"/repo/src/a.rs","content":"…","numLines":10,"startLine":1,"totalLines":10}}"#;
        for i in 0..3 {
            f.push(&call(
                &format!("r{i}"),
                "Read",
                r#"{"file_path":"/repo/src/a.rs"}"#,
                i,
            ));
            f.push(&result(&format!("r{i}"), whole, i));
        }
        assert!(f.files["/repo/src/a.rs"].reread_warning());
        assert_eq!(f.files["/repo/src/a.rs"].reads, 3);
        // A ranged read and a file_unchanged result are cheap: no re-read.
        f.push(&call(
            "r3",
            "Read",
            r#"{"file_path":"/repo/src/a.rs","offset":10,"limit":20}"#,
            3,
        ));
        f.push(&result("r3", r#"{"type":"text","file":{"filePath":"/repo/src/a.rs","content":"…","numLines":20,"startLine":10,"totalLines":100}}"#, 3));
        f.push(&call("r4", "Read", r#"{"file_path":"/repo/src/a.rs"}"#, 4));
        f.push(&result(
            "r4",
            r#"{"type":"file_unchanged","file":{"filePath":"/repo/src/a.rs"}}"#,
            4,
        ));
        let a = &f.files["/repo/src/a.rs"];
        assert_eq!(a.reads, 5);
        assert_eq!(a.cheap_reads, 2);
        assert_eq!(a.reads_since_edit, 3);
        // An edit resets; edit → re-read → edit is counted as churn.
        f.push(&call(
            "e1",
            "Edit",
            r#"{"file_path":"/repo/src/a.rs","old_string":"a","new_string":"b"}"#,
            5,
        ));
        f.push(&result("e1", r#"{"filePath":"/repo/src/a.rs","oldString":"a","newString":"b","originalFile":"a","structuredPatch":[],"userModified":false}"#, 5));
        assert!(!f.files["/repo/src/a.rs"].reread_warning());
        f.push(&call("r5", "Read", r#"{"file_path":"/repo/src/a.rs"}"#, 6));
        f.push(&result("r5", whole, 6));
        f.push(&call(
            "e2",
            "Edit",
            r#"{"file_path":"/repo/src/a.rs","old_string":"b","new_string":"c"}"#,
            7,
        ));
        f.push(&result("e2", r#"{"filePath":"/repo/src/a.rs","oldString":"b","newString":"c","originalFile":"b","structuredPatch":[],"userModified":false,"staleRecovered":true}"#, 7));
        let a = &f.files["/repo/src/a.rs"];
        assert_eq!(a.edit_reread_edit, 1);
        assert!(a.stale, "staleRecovered: the file changed under the model");
        assert_eq!(a.touches(), 8);
        // Bash reads of a relative path resolve to the same file and count.
        f.push(&call(
            "b1",
            "Bash",
            r#"{"command":"sed -n '1,40p' src/a.rs && cat src/b.rs | head -5"}"#,
            8,
        ));
        f.push(&result(
            "b1",
            r#"{"stdout":"…","stderr":"","interrupted":false}"#,
            8,
        ));
        assert_eq!(f.files["/repo/src/a.rs"].bash_reads, 1);
        assert_eq!(f.files["/repo/src/a.rs"].reads_since_edit, 1);
        assert_eq!(f.files["/repo/src/b.rs"].bash_reads, 1);
        // A writing Bash command counts nothing; a stale hint resets.
        f.push(&call(
            "b2",
            "Bash",
            r#"{"command":"cat src/a.rs > /tmp/x"}"#,
            9,
        ));
        f.push(&result("b2", r#"{"stdout":"","stderr":"","interrupted":false,"staleReadFileStateHint":"[This command modified 1 file you've previously read: src/a.rs]"}"#, 9));
        assert_eq!(f.files["/repo/src/a.rs"].bash_reads, 1);
        assert!(f.files["/repo/src/a.rs"].stale);
        assert_eq!(f.files["/repo/src/a.rs"].reads_since_edit, 0);
        // An IDE edit and a boundary reset too.
        f.push(&call("r6", "Read", r#"{"file_path":"/repo/src/b.rs"}"#, 10));
        f.push(&result("r6", r#"{"type":"text","file":{"filePath":"/repo/src/b.rs","content":"…","numLines":5,"startLine":1,"totalLines":5}}"#, 10));
        assert_eq!(f.files["/repo/src/b.rs"].reads_since_edit, 2);
        f.push(&Line::parse(r#"{"type":"attachment","timestamp":"t","attachment":{"type":"edited_text_file","filename":"/repo/src/b.rs","snippet":"…"}}"#).unwrap());
        assert_eq!(f.files["/repo/src/b.rs"].reads_since_edit, 0);
        assert!(f.files["/repo/src/b.rs"].stale);
        f.push(&call("r7", "Read", r#"{"file_path":"/repo/src/b.rs"}"#, 11));
        f.push(&result("r7", r#"{"type":"text","file":{"filePath":"/repo/src/b.rs","content":"…","numLines":5,"startLine":1,"totalLines":5}}"#, 11));
        f.push(
            &Line::parse(r#"{"type":"continued-in","timestamp":"t","continuedInSessionId":"x"}"#)
                .unwrap(),
        );
        assert_eq!(f.files["/repo/src/b.rs"].reads_since_edit, 0);
        f.push(&Line::parse(r#"{"type":"file-history-delta","messageId":"m","trackingPath":"/repo/src/b.rs","backup":{"version":3},"timestamp":"t"}"#).unwrap());
        assert_eq!(f.files["/repo/src/b.rs"].checkpoint_version, Some(3));
        assert_eq!(
            bash_read_paths("cat a.rs b.rs | grep x; head -20 'src/c.rs'; ls src"),
            ["a.rs", "b.rs", "src/c.rs"]
        );
    }

    #[test]
    fn numstat() {
        let mut f = Files::default();
        f.push(&call("e1", "Edit", r#"{"file_path":"/repo/src/a.rs"}"#, 1));
        f.apply_numstat(
            Path::new("/repo"),
            &parse_numstat("210\t31\tsrc/a.rs\n-\t-\tbin.png\n"),
        );
        assert_eq!(f.files["/repo/src/a.rs"].lines_added, Some(210));
        assert_eq!(f.total_lines(), (210, 31));
    }

    /// One number a line.
    fn numbers(of: std::ops::Range<usize>) -> String {
        of.fold(String::new(), |all, n| all + &n.to_string() + "\n")
    }

    /// A repository of its own in a temporary folder, with fixed commit
    /// times; removed on drop.
    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Repo {
        fn folder(tag: &str) -> Repo {
            let dir = std::env::temp_dir().join(format!("cctop-git-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Repo(dir)
        }
        fn new(tag: &str) -> Repo {
            let r = Repo::folder(tag);
            r.git("00", &["init", "-q", "-b", "main"]);
            r
        }
        /// git at 10:`min` on the day of the tests.
        fn git(&self, min: &str, args: &[&str]) {
            let when = format!("2026-01-01T10:{min}:00Z");
            let out = Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                ])
                .args(args)
                .env("GIT_AUTHOR_DATE", &when)
                .env("GIT_COMMITTER_DATE", &when)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        }
        fn commit(&self, min: &str) {
            self.git(min, &["add", "-A"]);
            self.git(min, &["commit", "-q", "-m", "c"]);
        }
        fn write(&self, name: &str, lines: usize) {
            let p = self.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, numbers(0..lines)).unwrap();
        }
        /// The same content, an hour older.
        fn touch(&self, name: &str) {
            let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
            let file = std::fs::File::options()
                .append(true)
                .open(self.0.join(name));
            file.unwrap().set_modified(then).unwrap();
        }
        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
        /// What cctop counts for `edited` files of a session that started at
        /// 10:30 in `cwd`.
        fn counted(&self, cwd: &str, files: &mut Files) {
            let base = Base::of(&self.0.join(cwd), parse_ts_ms("2026-01-01T10:30:00Z"));
            count_lines(files, &base);
        }
        fn count(&self, files: &Files, name: &str) -> Option<(u64, u64)> {
            let f = &files.files[&plain(&self.path(name))];
            f.lines_added.zip(f.lines_removed)
        }
        fn edits(&self, names: &[&str]) -> Files {
            let mut f = Files::default();
            for n in names {
                f.entry(&self.path(n)).edits = 1;
            }
            f
        }
    }

    #[test]
    fn counts_from_the_commit_the_session_started_on() {
        let r = Repo::new("base");
        r.write("a.rs", 10);
        r.commit("10");
        // In the session: two lines more and the first gone, committed; then one more.
        std::fs::write(r.0.join("a.rs"), numbers(1..12)).unwrap();
        r.commit("40");
        std::fs::write(r.0.join("a.rs"), numbers(1..13)).unwrap();
        let mut f = r.edits(&["a.rs"]);
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((3, 1)));
        assert_eq!(f.counts, LineCounts::Known);
    }

    #[test]
    fn a_session_in_a_subfolder_has_counts() {
        let r = Repo::new("sub");
        r.write("sub/a.rs", 2);
        r.write("top.rs", 2);
        r.commit("10");
        r.write("sub/a.rs", 5);
        r.write("top.rs", 3);
        let mut f = r.edits(&["sub/a.rs", "top.rs"]);
        r.counted("sub", &mut f);
        assert_eq!(r.count(&f, "sub/a.rs"), Some((3, 0)));
        assert_eq!(r.count(&f, "top.rs"), Some((1, 0)));
    }

    #[test]
    fn a_new_file_git_does_not_track_counts_its_lines() {
        let r = Repo::new("new");
        r.write("a.rs", 1);
        r.commit("10");
        r.write("made.rs", 119);
        // The last line ends without a line break: a line all the same.
        let made = std::fs::read_to_string(r.0.join("made.rs")).unwrap() + "end";
        std::fs::write(r.0.join("made.rs"), made).unwrap();
        r.write("there.rs", 5);
        std::fs::write(r.0.join("b.bin"), b"a\0b\n").unwrap();
        r.git("11", &["init", "-q", "inner"]);
        r.write("inner/x.rs", 4);
        let mut f = r.edits(&["made.rs", "there.rs", "b.bin", "inner/x.rs"]);
        for n in ["made.rs", "b.bin"] {
            f.entry(&r.path(n)).created = true;
        }
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "made.rs"), Some((120, 0)));
        assert_eq!(
            r.count(&f, "there.rs"),
            None,
            "git cannot say what was there"
        );
        assert_eq!(r.count(&f, "b.bin"), None);
        assert_eq!(r.count(&f, "inner/x.rs"), None, "another repository's file");
    }

    #[test]
    fn a_result_says_the_file_is_new() {
        let mut f = Files::default();
        for (id, original) in [("w1", "null"), ("w2", r#""old""#)] {
            let path = format!("/repo/{id}.rs");
            let input = format!(r#"{{"file_path":"{path}","content":"x"}}"#);
            f.push(&call(id, "Write", &input, 1));
            f.push(&result(id, &format!(r#"{{"type":"create","filePath":"{path}","content":"x","structuredPatch":[],"originalFile":{original}}}"#), 2));
        }
        assert!(f.files["/repo/w1.rs"].created);
        assert!(!f.files["/repo/w2.rs"].created);
    }

    #[test]
    fn a_file_put_back_is_zero_not_missing() {
        let r = Repo::new("back");
        r.write("a.rs", 4);
        r.commit("10");
        let mut f = r.edits(&["a.rs"]);
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((0, 0)));
    }

    #[test]
    fn a_read_file_has_no_count() {
        let r = Repo::new("read");
        r.write("a.rs", 4);
        r.commit("10");
        let mut f = Files::default();
        f.entry(&r.path("a.rs")).reads = 1;
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), None);
        r.touch("a.rs");
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), None);
        assert_eq!(f.counts, LineCounts::Known);
    }

    #[test]
    fn a_file_outside_the_repository_has_none_and_the_others_keep_theirs() {
        let r = Repo::new("outside");
        r.write("a.rs", 4);
        r.commit("10");
        r.write("a.rs", 6);
        let mut f = r.edits(&["a.rs"]);
        f.entry("/nowhere/b.rs").edits = 1;
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((2, 0)));
        assert_eq!(f.files["/nowhere/b.rs"].lines_added, None);
    }

    #[test]
    fn spaces_umlauts_and_brackets_in_a_path_match() {
        let r = Repo::new("names");
        let names = ["a b.rs", "gr\u{fc}n.rs", "[id].tsx", "x*.rs", ":(top)y.rs"];
        for n in names {
            r.write(n, 1);
        }
        r.commit("10");
        for n in names {
            r.write(n, 3);
        }
        let mut f = r.edits(&names);
        r.counted("", &mut f);
        for n in names {
            assert_eq!(r.count(&f, n), Some((2, 0)), "{n}");
        }
    }

    #[test]
    fn no_repository_no_folder_no_commit() {
        let bare = Repo::folder("bare");
        bare.write("a.rs", 3);
        let mut f = bare.edits(&["a.rs"]);
        bare.counted("", &mut f);
        assert_eq!(
            (bare.count(&f, "a.rs"), f.counts),
            (None, LineCounts::NoRepo)
        );
        bare.counted("gone", &mut f);
        assert_eq!(f.counts, LineCounts::NoFolder);

        let r = Repo::new("unborn");
        r.write("a.rs", 3);
        let mut f = r.edits(&["a.rs"]);
        f.entry(&r.path("a.rs")).created = true;
        r.counted("", &mut f);
        assert_eq!(
            (r.count(&f, "a.rs"), f.counts),
            (Some((3, 0)), LineCounts::Known)
        );
    }

    /// `HEAD@{time}` answers with the oldest entry for a time before the
    /// reflog begins: the first commit made in the session.
    #[test]
    fn a_session_older_than_the_repository_counts_from_nothing() {
        let r = Repo::new("young");
        r.write("made.rs", 3);
        r.write("there.rs", 500);
        r.write("read.rs", 7);
        r.write("gone.rs", 7);
        r.commit("40");
        r.write("made.rs", 5);
        r.commit("50");
        std::fs::remove_file(r.0.join("gone.rs")).unwrap();
        let mut f = r.edits(&["made.rs", "there.rs", "gone.rs"]);
        f.entry(&r.path("made.rs")).created = true;
        f.entry(&r.path("read.rs")).reads = 1;
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "made.rs"), Some((5, 0)));
        for n in ["there.rs", "gone.rs", "read.rs"] {
            assert_eq!(r.count(&f, n), None, "{n}: git cannot say what was there");
        }
        assert_eq!(f.counts, LineCounts::Known);
    }

    /// A reflog that begins in the session, with commits from before it: a
    /// clone, or a reflog that has expired.
    #[test]
    fn a_reflog_younger_than_the_session_leaves_the_commits_dates() {
        let r = Repo::new("cloned");
        r.write("a.rs", 4);
        r.commit("10");
        r.write("a.rs", 6);
        r.commit("40");
        std::fs::remove_file(r.0.join(".git/logs/HEAD")).unwrap();
        r.write("a.rs", 7);
        r.commit("50");
        let mut f = r.edits(&["a.rs"]);
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((3, 0)));
    }

    /// Zero is git's word that the file is as it was, never its silence.
    #[test]
    fn a_change_git_does_not_show_has_no_count() {
        let r = Repo::new("silent");
        r.write("AGENTS.md", 3);
        r.write("real/f.rs", 3);
        r.write("x.lock", 3);
        r.write("skip.rs", 3);
        std::fs::write(r.0.join(".gitattributes"), "*.lock -diff\n").unwrap();
        std::os::unix::fs::symlink("AGENTS.md", r.0.join("CLAUDE.md")).unwrap();
        std::os::unix::fs::symlink("real", r.0.join("link")).unwrap();
        r.commit("10");
        r.git("11", &["update-index", "--skip-worktree", "skip.rs"]);
        let names = ["CLAUDE.md", "link/f.rs", "x.lock", "skip.rs"];
        for n in names {
            std::fs::write(r.0.join(n), numbers(0..6)).unwrap();
        }
        // Its call waits for a permission: there is no file yet.
        let mut f = r.edits(&[&names[..], &["asked.rs"]].concat());
        r.counted("", &mut f);
        for n in names.iter().chain(&["asked.rs"]) {
            assert_eq!(r.count(&f, n), None, "{n}");
        }
        // Made and removed in the session: as it was.
        f.entry(&r.path("asked.rs")).created = true;
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "asked.rs"), Some((0, 0)));
    }

    #[test]
    fn a_file_from_before_that_the_session_committed_has_no_count() {
        let r = Repo::new("late");
        r.write("a.rs", 1);
        r.commit("10");
        for n in ["there.rs", "made.rs"] {
            r.write(n, 50);
        }
        r.commit("40");
        let mut f = r.edits(&["there.rs", "made.rs"]);
        f.entry(&r.path("made.rs")).created = true;
        r.counted("", &mut f);
        assert_eq!(
            r.count(&f, "there.rs"),
            None,
            "git cannot say what was there"
        );
        assert_eq!(r.count(&f, "made.rs"), Some((50, 0)));
    }

    #[test]
    fn files_of_another_repository_say_so() {
        let r = Repo::new("elsewhere");
        r.write("a.rs", 1);
        r.commit("10");
        r.git("11", &["init", "-q", "inner"]);
        r.write("inner/x.rs", 4);
        let mut f = r.edits(&["inner/x.rs"]);
        f.entry("/nowhere/b.rs").edits = 1;
        f.entry(&r.path("a.rs")).reads = 1;
        r.counted("", &mut f);
        assert_eq!(f.counts, LineCounts::Elsewhere);
        f.entry(&r.path("a.rs")).edits = 1;
        r.counted("", &mut f);
        assert_eq!(f.counts, LineCounts::Known);
    }

    /// One path outside made git refuse the question for all of them.
    #[test]
    fn a_path_with_dots_costs_no_other_file_its_count() {
        let r = Repo::new("dots");
        r.write("a.rs", 1);
        r.write("sub/b.rs", 1);
        r.commit("10");
        r.write("a.rs", 3);
        r.write("sub/b.rs", 4);
        let mut f = r.edits(&["a.rs", "x/../sub/./b.rs", "../out.rs", "..", "nul\0.rs"]);
        r.counted("", &mut f);
        assert_eq!(f.counts, LineCounts::Known);
        assert_eq!(r.count(&f, "a.rs"), Some((2, 0)));
        assert_eq!(r.count(&f, "x/../sub/./b.rs"), Some((3, 0)));
        assert_eq!(r.count(&f, "../out.rs"), None);
    }

    #[test]
    fn git_says_which_read_file_is_as_it_was() {
        let r = Repo::new("same");
        r.write("a.rs", 1);
        r.write("b.rs", 1);
        r.commit("10");
        r.write("b.rs", 2);
        r.write("new.log", 9);
        let mut f = Files::default();
        for n in ["a.rs", "b.rs", "new.log"] {
            f.entry(&r.path(n)).reads = 3;
        }
        r.counted("", &mut f);
        let is_same = |n: &str| f.files[&r.path(n)].is_same;
        assert!(is_same("a.rs"));
        assert!(!is_same("b.rs") && !is_same("new.log"));
        assert_eq!(r.count(&f, "b.rs"), Some((1, 0)));
    }

    #[test]
    fn the_first_edit_of_a_file_read_before_is_asked_for_at_once() {
        let r = Repo::new("asked");
        r.write("a.rs", 1);
        r.commit("10");
        let mut f = Files::default();
        f.entry(&r.path("a.rs")).reads = 1;
        r.counted("", &mut f);
        assert!(!f.has_uncounted_edit());
        let read = f.counted();
        f.entry(&r.path("a.rs")).note_edit(false);
        assert!(f.has_uncounted_edit());
        // Also for a state put together anew from that reading.
        f.apply_counted(&read);
        assert!(f.has_uncounted_edit());
        r.counted("", &mut f);
        assert!(!f.has_uncounted_edit());
    }

    /// Asked at the call, before the edit is made; so again at its result.
    #[test]
    fn an_edit_is_asked_for_again_when_it_is_made() {
        let mut f = Files::default();
        let input = r#"{"file_path":"/nowhere/a.rs","old_string":"a","new_string":"b"}"#;
        f.push(&call("e1", "Edit", input, 1));
        let gone = Err(LineCounts::NoFolder);
        assert!(f.has_uncounted_edit());
        count_lines(&mut f, &gone);
        assert!(!f.has_uncounted_edit());
        let read = f.counted();
        f.push(&result("e1", r#"{"filePath":"/nowhere/a.rs","oldString":"a","newString":"b","originalFile":"a","structuredPatch":[]}"#, 2));
        f.apply_counted(&read);
        assert!(f.has_uncounted_edit());
        count_lines(&mut f, &gone);
        assert!(!f.has_uncounted_edit());
        // From then on the clock is enough.
        f.push(&call("e2", "Edit", input, 3));
        assert!(!f.has_uncounted_edit());
    }

    #[test]
    fn a_file_read_once_that_something_else_changed_has_its_lines() {
        let r = Repo::new("other");
        r.write("a.rs", 1);
        r.commit("10");
        r.write("a.rs", 6);
        let mut f = Files::default();
        f.entry(&r.path("a.rs")).reads = 1;
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((5, 0)));
    }

    #[test]
    fn a_file_has_one_entry_however_it_is_spelled() {
        let mut f = Files::default();
        f.set_cwd(Path::new("/repo/sub"));
        f.entry("/repo/a.rs").edits = 1;
        for raw in ["../a.rs", "./../a.rs", "/repo//sub/../a.rs"] {
            assert_eq!(f.key_of(raw), "/repo/a.rs", "{raw}");
        }
        f.push(&call(
            "r",
            "Read",
            r#"{"file_path":"/repo/sub/../a.rs"}"#,
            1,
        ));
        assert_eq!(f.files.len(), 1);
        assert_eq!(plain("../x.rs"), "../x.rs");
        assert_eq!(plain("a/./b/../../../x.rs"), "../x.rs");
        assert_eq!(plain("/../x.rs"), "/x.rs");
    }

    #[test]
    fn a_repository_git_refuses_is_not_called_none() {
        let r = Repo::folder("refused");
        r.write("a.rs", 1);
        std::fs::write(r.0.join(".git"), "gitdir: nowhere\n").unwrap();
        let mut f = r.edits(&["a.rs"]);
        r.counted("", &mut f);
        assert_eq!(f.counts, LineCounts::Unread);
    }

    #[test]
    fn a_bare_name_is_the_file_in_the_folder_it_was_read_in() {
        let r = Repo::folder("bare-name");
        r.write("README.md", 1);
        r.write("docs/README.md", 1);
        let mut f = Files::default();
        f.set_cwd(&r.0);
        f.entry(&r.path("docs/README.md"));
        f.entry(&r.path("src/deep.rs"));
        assert_eq!(f.key_of("README.md"), r.path("README.md"));
        // Not there: a command in another folder, as before.
        assert_eq!(f.key_of("deep.rs"), r.path("src/deep.rs"));
    }

    #[test]
    fn a_read_that_failed_is_no_read() {
        let mut f = Files::default();
        f.push(&call("r1", "Read", r#"{"file_path":"/repo/no.rs"}"#, 1));
        f.push(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T00:00:02Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"r1","is_error":true,"content":"x"}]},"toolUseResult":"Error: x"}"#).unwrap());
        assert_eq!(f.files["/repo/no.rs"].reads, 0);
    }

    #[test]
    fn asking_git_writes_nothing() {
        let r = Repo::new("quiet");
        r.write("a.rs", 4);
        r.commit("10");
        let mark = r.0.join("ran");
        let script = r.0.join("diff.sh");
        std::fs::write(&script, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.git(
            "11",
            &["config", "diff.external", &script.to_string_lossy()],
        );
        r.git(
            "11",
            &["config", "core.fsmonitor", &script.to_string_lossy()],
        );
        // Same content, another time: git would like to note that in its index.
        r.touch("a.rs");
        let index = r.0.join(".git/index");
        let stamp = || {
            let at = std::fs::metadata(&index).unwrap().modified().unwrap();
            (std::fs::read(&index).unwrap(), at)
        };
        let before = stamp();
        let _ = std::fs::remove_file(&mark);
        let mut f = r.edits(&["a.rs"]);
        r.counted("", &mut f);
        assert_eq!(r.count(&f, "a.rs"), Some((0, 0)));
        assert!(stamp() == before, "the index was written");
        assert!(!mark.exists(), "a command from the configuration ran");
    }
}
