//! Which failures are still open (metric `open_failures`): a call that failed
//! or was denied, and whether the same kind of command, or the same tool on
//! the same file, succeeded later. Structural evidence only: exit states,
//! denials, a runner's own word for its result, the shape of a prompt. In
//! doubt a failure is open.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::phase::{classify_bash, BashClass, ToolClass};
use crate::tools::{
    argv0_name, call_shape, command_core, is_env_assignment, is_subcommand, name_of, shell_words,
    Call, ErrorClass,
};
use crate::transcript::{DenialKind, TaskStatus, TestMarker};
use crate::ui::fmt::clip;
use crate::ui::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Open,
    /// The turn of the call that made it good.
    Solved {
        turn: usize,
    },
    /// Never needed solving: a look-up, the person's own no, a denied call of
    /// an earlier task.
    Over,
}

pub struct Failed<'a> {
    pub call: &'a Call,
    pub now: Now,
    /// The call that made it good: the last one it needed.
    pub by: Option<&'a Call>,
    /// When it failed, epoch ms.
    pub at_ms: Option<i64>,
    /// The index of `by`, and when it had worked, epoch ms.
    made_good: Option<(usize, Option<i64>)>,
    /// Its index among the session's calls.
    at: usize,
    keys: Vec<String>,
    /// Those of `keys` that nothing made good yet, or that `by` made good;
    /// empty when that tells nothing.
    left: Vec<String>,
}

/// The same action, however often it failed.
pub struct Cause<'a> {
    /// Its failures that needed solving, oldest first; never empty.
    pub calls: Vec<&'a Call>,
    /// The newest one that is open.
    pub open: Option<&'a Call>,
    /// What made the newest failure good, when nothing is open.
    pub by: Option<&'a Call>,
    /// When that had worked, epoch ms.
    pub by_ms: Option<i64>,
    /// Of the line of `open`, or of the newest failure, what is still missing
    /// or what `by` made good: [`shape_of`] names it by that.
    pub left: Vec<String>,
    /// When it failed since something had last made it good, epoch ms, oldest
    /// first: what is open, in the way `open` did (a denied call has not
    /// failed), or what `by` made good.
    pub times: Vec<Option<i64>>,
    /// Among the session's calls.
    pub(crate) open_at: usize,
    pub(crate) by_at: usize,
}

/// Every failed or denied call of the session, oldest first, in one pass over
/// the calls.
pub fn all(state: &State) -> Vec<Failed<'_>> {
    let calls = &state.tools.calls;
    let new_task = state
        .agg
        .turns
        .iter()
        .rev()
        .find(|t| t.human && (t.prompt_shape.done_or_next || t.prompt_shape.implementation_verb))
        .map_or(0, |t| t.number);
    let helpers = Helpers::of(state);
    // By key, the calls after the one looked at that were allowed to run, and
    // those that are known to have worked: the nearest is last.
    let mut ran: HashMap<String, Vec<usize>> = HashMap::new();
    let mut worked: HashMap<String, Vec<usize>> = HashMap::new();
    // Test runs that passed, which make a failed helper good: the nearest is
    // last. Another helper that finished may have done something else.
    let mut redone: Vec<usize> = Vec::new();
    let mut let_through: Vec<(String, usize)> = Vec::new();
    let mut out = Vec::new();
    for (i, c) in calls.iter().enumerate().rev() {
        if c.is_running() {
            continue;
        }
        let word = helpers.failed_at(c).filter(|_| !failed(c));
        if !failed(c) && word.is_none() {
            let is_passed = c.is_confirmed_test() && c.test_marker == TestMarker::Passed;
            if is_passed {
                redone.push(i);
            }
            for (key, is_proven) in done(c) {
                if is_proven {
                    worked.entry(key.clone()).or_default().push(i);
                }
                ran.entry(key).or_default().push(i);
            }
            continue;
        }
        if !is_denied(c) {
            // It ran, whatever came of it.
            let line = Some(&c.line_key).filter(|k| !k.is_empty()).cloned();
            for key in done(c).into_iter().map(|(k, _)| k).chain(line) {
                let_through.push((key, i));
            }
        }
        // A helper fails long after the call that started it.
        let at_ms = word.unwrap_or(c.finished_at);
        let keys = keys(c);
        // Not by one that Claude asked for in the same message, or that began
        // beside it: that is no second try.
        let is_later = |i: &&usize| {
            let by = &calls[**i];
            by.message != c.message && at_ms.is_none_or(|at| by.started_at > Some(at))
        };
        let nearest = |of: &Vec<usize>| of.iter().rev().find(is_later).copied();
        let mut each: Vec<Option<usize>> = Vec::new();
        let solved = if c.name == "Agent" && c.denial.is_none() {
            nearest(&redone)
        } else {
            // A denied call has only to be let through.
            let later = if c.denial.is_some() { &ran } else { &worked };
            let after = |k: &String| later.get(k).and_then(nearest);
            each = keys.iter().map(after).collect();
            let all: Option<Vec<usize>> = each.iter().copied().collect();
            let by_line = is_told_by_line(c).then(|| after(&c.line_key));
            let by_keys = all.and_then(|t| t.into_iter().max());
            by_keys.into_iter().chain(by_line.flatten()).min()
        };
        let now = match solved {
            _ if refused(c) => Now::Over,
            _ if c.denial.is_none() && looks_up(c) => Now::Over,
            Some(by) => Now::Solved {
                turn: calls[by].turn,
            },
            None if c.denial.is_some() && new_task > c.turn => Now::Over,
            None => Now::Open,
        };
        let solved = solved.filter(|_| matches!(now, Now::Solved { .. }));
        let is_left = |(k, by): &(&String, &Option<usize>)| **by == solved && !k.is_empty();
        let left = keys.iter().zip(&each).filter(is_left);
        let left = left.map(|(k, _)| k.clone()).collect();
        out.push(Failed {
            call: c,
            now,
            by: solved.map(|by| &calls[by]),
            made_good: solved.map(|by| (by, helpers.ended_at(&calls[by]))),
            at_ms,
            at: i,
            keys,
            left,
        });
        for (key, i) in let_through.drain(..) {
            ran.entry(key).or_default().push(i);
        }
    }
    out.reverse();
    out
}

/// Every cause that is open or was solved, the one that failed last first.
/// What never needed solving is in none.
pub fn causes(state: &State) -> Vec<Cause<'_>> {
    grouped(&all(state))
}

/// [`causes`] of what [`all`] found.
pub fn grouped<'a>(all: &[Failed<'a>]) -> Vec<Cause<'a>> {
    let mut at: HashMap<Vec<&str>, usize> = HashMap::new();
    let mut out: Vec<Cause> = Vec::new();
    for f in all.iter().rev().filter(|f| f.now != Now::Over) {
        // Commands without a name are the same only on the same line.
        let keys = match f.keys.as_slice() {
            [key] if key.is_empty() => vec![f.call.line_key.as_str()],
            keys => keys.iter().map(String::as_str).collect(),
        };
        let i = *at.entry(keys).or_insert_with(|| {
            out.push(Cause {
                calls: Vec::new(),
                times: Vec::new(),
                open: None,
                by: f.by,
                by_ms: f.made_good.and_then(|(_, ms)| ms),
                left: f.left.clone(),
                open_at: 0,
                by_at: f.made_good.map_or(0, |(i, _)| i),
            });
            out.len() - 1
        });
        let cause = &mut out[i];
        cause.calls.push(f.call);
        if f.now == Now::Open && cause.open.is_none() {
            (cause.open, cause.open_at) = (Some(f.call), f.at);
            (cause.by, cause.by_ms) = (None, None);
            cause.left.clone_from(&f.left);
            cause.times.clear();
        }
        let is_alike = |c: &Call| c.denial.is_some() == f.call.denial.is_some();
        let is_counted = match cause.open {
            Some(open) => f.now == Now::Open && is_alike(open),
            None => f.made_good.is_some_and(|(i, _)| i == cause.by_at),
        };
        if is_counted {
            cause.times.push(f.at_ms);
        }
    }
    for c in &mut out {
        c.calls.reverse();
        c.times.reverse();
    }
    out
}

/// The open ones, newest first; the same action once, its newest.
pub fn open_causes(state: &State) -> Vec<Cause<'_>> {
    let mut open = causes(state);
    open.retain(|c| c.open.is_some());
    open.sort_by_key(|c| std::cmp::Reverse(c.open_at));
    open
}

/// The calls of [`open_causes`].
pub fn open(state: &State) -> Vec<&Call> {
    let all = open_causes(state).into_iter();
    all.filter_map(|c| c.open).collect()
}

/// How the helpers ended, by the `Agent` call that started each: that call's
/// own result often says only that it started.
struct Helpers<'a> {
    /// The word of the notification that still holds, and when it came.
    words: HashMap<&'a str, (&'a TaskStatus, Option<i64>)>,
}

impl<'a> Helpers<'a> {
    fn of(state: &'a State) -> Helpers<'a> {
        let agents = state.agents.values();
        let word = |a: &'a crate::agents::Agent| {
            let id = a.tool_use_id.as_deref()?;
            Some((id, (&a.last_word()?.status, a.notified_at)))
        };
        Helpers {
            words: agents.filter_map(word).collect(),
        }
    }

    /// When the notification says that the call's helper failed.
    fn failed_at(&self, c: &Call) -> Option<Option<i64>> {
        let (status, at) = self
            .words
            .get(c.id.as_str())
            .filter(|_| c.name == "Agent")?;
        (**status == TaskStatus::Failed).then_some(at.or(c.finished_at))
    }

    /// When a call and what it started had ended.
    fn ended_at(&self, c: &Call) -> Option<i64> {
        let word = self.words.get(c.id.as_str()).filter(|_| c.name == "Agent");
        word.and_then(|(_, at)| *at).or(c.finished_at)
    }
}

fn failed(c: &Call) -> bool {
    c.is_error
        || c.denial.is_some()
        || (c.class == ToolClass::Test && c.test_marker == TestMarker::Failed)
}

/// It never ran.
fn is_denied(c: &Call) -> bool {
    c.denial.is_some()
        || matches!(
            c.error_class,
            Some(ErrorClass::Denied | ErrorClass::UserRejected | ErrorClass::ToolNotFound)
        )
}

/// The person said no.
fn refused(c: &Call) -> bool {
    c.denial == Some(DenialKind::UserRejected) || c.error_class == Some(ErrorClass::UserRejected)
}

/// What a command is called where it is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shape {
    /// `tools::command_shape`, and the script of an `npm run`. May be empty.
    pub name: String,
    /// The name is all of the command: whoever runs it does the same again.
    pub is_whole: bool,
    /// An interpreter's name, the script is left out.
    pub is_script: bool,
    pub is_test: bool,
}

/// One simple command of a shell line, as far as it is kept: never its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    /// What it does ([`part_key`]); empty when nothing names it.
    key: String,
    /// The same as it is shown: never an argument.
    shape: Shape,
    /// The line's exit status being 0 says that this one worked.
    is_proven: bool,
    /// The line's exit status not being 0 may come from this one.
    can_fail: bool,
    /// A pipe hides its exit status, whatever the line's is.
    is_piped: bool,
    /// It only reads.
    is_reading: bool,
    /// Runs a script that the line itself holds, or is given by a pipe.
    is_inline: bool,
}

impl Act {
    /// Two inline scripts are the same only with the same text.
    fn adds(&mut self, script: &str) {
        if self.is_inline {
            self.key += &same(script);
        }
    }
}

/// Reads a shell line as far as its commands. What a quote, a substitution, a
/// comment and a heredoc hold is none: neither its words nor its operators.
struct Reader<'a> {
    cmd: &'a str,
    at: usize,
    acts: Vec<Act>,
    /// Their text begins behind the next new line.
    heredocs: Vec<Heredoc<'a>>,
    /// The functions it defines.
    functions: Vec<&'a str>,
    /// Open brackets, of commands and of substitutions.
    depth: usize,
    /// `set -e` and `set -o pipefail`, as far as it is read.
    is_strict: bool,
    is_pipefail: bool,
    /// An `exit` was read since this was last cleared, and one that runs
    /// whatever happens before it.
    is_exiting: bool,
    is_ending: bool,
    /// The variables that were given `$?`.
    statuses: Vec<(&'a str, std::ops::Range<usize>)>,
    /// The commands `$?` speaks of.
    before: std::ops::Range<usize>,
    /// The first command that is more than a `cd`.
    first: Option<&'a str>,
}

struct Heredoc<'a> {
    mark: &'a str,
    /// `<<-`: tabs may stand before the mark.
    is_indented: bool,
    /// The commands of its pipeline; none until that is read.
    acts: std::ops::Range<usize>,
}

/// Words that end a list of commands.
const CLOSERS: &[&str] = &["then", "do", "else", "elif", "fi", "done", "esac", "}"];

/// Go to another folder.
const MOVES: &[&str] = &["cd", "pushd", "popd"];

/// Nobody writes more brackets than this into each other.
const DEEP: usize = 60;

impl<'a> Reader<'a> {
    fn of(cmd: &'a str) -> Reader<'a> {
        Reader {
            cmd,
            at: 0,
            acts: Vec::new(),
            heredocs: Vec::new(),
            functions: Vec::new(),
            depth: 0,
            is_strict: false,
            is_pipefail: false,
            is_exiting: false,
            is_ending: false,
            statuses: Vec::new(),
            before: 0..0,
            first: None,
        }
    }

    fn byte(&self, n: usize) -> Option<u8> {
        self.cmd.as_bytes().get(self.at + n).copied()
    }

    fn step(&mut self, n: usize) {
        self.at = (self.at + n).min(self.cmd.len());
    }

    fn line_end(&self) -> usize {
        let b = &self.cmd.as_bytes()[self.at..];
        self.at + b.iter().position(|c| *c == b'\n').unwrap_or(b.len())
    }

    /// Past the end of the line and the heredocs that begin behind it.
    fn new_line(&mut self) {
        self.step(1);
        for doc in std::mem::take(&mut self.heredocs) {
            let from = self.at;
            while self.at < self.cmd.len() {
                let end = self.line_end();
                let line = self.cmd[self.at..end].trim_end_matches('\r');
                let line = match doc.is_indented {
                    true => line.trim_start_matches('\t'),
                    false => line,
                };
                self.at = end;
                self.step(1);
                if line == doc.mark {
                    break;
                }
            }
            let text = &self.cmd[from..self.at];
            for a in self.acts.get_mut(doc.acts).into_iter().flatten() {
                a.adds(text);
            }
        }
    }

    /// To the next word: over blanks and a comment, and over new lines where
    /// a command may still follow.
    fn gap(&mut self, over_lines: bool) {
        loop {
            match self.byte(0) {
                Some(b' ' | b'\t' | b'\r') => self.step(1),
                Some(b'\\') if self.byte(1) == Some(b'\n') => self.step(2),
                Some(b'#') => self.at = self.line_end(),
                Some(b'\n') if over_lines => self.new_line(),
                _ => return,
            }
        }
    }

    /// Past `end`, unless a backslash stands before it.
    fn quoted(&mut self, end: u8) {
        while let Some(c) = self.byte(0) {
            self.step(1 + (c == b'\\') as usize);
            if c == end {
                return;
            }
        }
    }

    /// Past one character of a word, or past all that it opens.
    fn skip(&mut self) {
        match (self.byte(0), self.byte(1)) {
            (Some(b'\\'), _) => self.step(2),
            (Some(b'\''), _) => {
                self.step(1);
                while self.byte(0).is_some_and(|c| c != b'\'') {
                    self.step(1);
                }
                self.step(1);
            }
            (Some(b'$'), Some(b'\'')) => {
                self.step(2);
                self.quoted(b'\'');
            }
            (Some(b'"'), _) => {
                self.step(1);
                while self.byte(0).is_some_and(|c| c != b'"') {
                    match (self.byte(0), self.byte(1)) {
                        (Some(b'$'), Some(b'(' | b'{')) | (Some(b'`' | b'\\'), _) => self.skip(),
                        _ => self.step(1),
                    }
                }
                self.step(1);
            }
            (Some(b'`'), _) => {
                self.step(1);
                self.quoted(b'`');
            }
            (Some(b'$' | b'<' | b'>'), Some(b'(')) => {
                self.step(1);
                self.brackets();
            }
            (Some(b'$'), Some(b'{')) => {
                self.step(2);
                self.depth += 1;
                while self.byte(0).is_some_and(|c| c != b'}') && self.is_shallow() {
                    self.skip();
                }
                self.depth -= 1;
                self.step(1);
            }
            (Some(b'('), _) => self.brackets(),
            (Some(b'<'), Some(b'<')) => {
                if self.byte(2) == Some(b'<') {
                    self.step(3);
                } else {
                    self.heredoc();
                }
            }
            _ => self.step(1),
        }
        while !self.cmd.is_char_boundary(self.at) {
            self.at += 1;
        }
    }

    /// Too deep: nothing behind it is read.
    fn is_shallow(&mut self) -> bool {
        if self.depth > DEEP && self.at < self.cmd.len() {
            self.at = self.cmd.len();
            self.unnamed(self.cmd);
        }
        self.depth <= DEEP
    }

    /// Past a `(…)` of a word.
    fn brackets(&mut self) {
        if self.byte(1) == Some(b'(') {
            // Sums: `<<` and `#` mean something else in them.
            let mut open = 0;
            while let Some(c) = self.byte(0) {
                open += (c == b'(') as i32 - (c == b')') as i32;
                self.step(1);
                if open == 0 {
                    break;
                }
            }
            return;
        }
        self.step(1);
        self.depth += 1;
        while self.is_shallow() {
            self.gap(true);
            match self.byte(0) {
                Some(b')') | None => break,
                // To the end of the word: a `#` in it is no comment.
                Some(b';' | b'&' | b'|') => self.step(1),
                _ => {
                    while !matches!(
                        self.byte(0),
                        None | Some(b' ' | b'\t' | b'\n' | b';' | b'&' | b'|' | b')')
                    ) {
                        self.skip();
                    }
                }
            }
        }
        self.depth -= 1;
        self.step(1);
    }

    fn heredoc(&mut self) {
        self.step(2);
        let is_indented = self.byte(0) == Some(b'-');
        self.step(is_indented as usize);
        while matches!(self.byte(0), Some(b' ' | b'\t')) {
            self.step(1);
        }
        let quote = self.byte(0).filter(|c| matches!(c, b'"' | b'\'' | b'\\'));
        self.step(quote.is_some() as usize);
        let from = self.at;
        while self.byte(0).is_some_and(|c| match quote {
            Some(q @ (b'"' | b'\'')) => c != q && c != b'\n',
            _ => !c.is_ascii_whitespace() && !b";&|()<>".contains(&c),
        }) {
            self.step(1);
        }
        let mark = &self.cmd[from..self.at];
        self.step(matches!(quote, Some(b'"' | b'\'')) as usize);
        if !mark.is_empty() || quote.is_some() {
            self.heredocs.push(Heredoc {
                mark,
                is_indented,
                acts: 0..0,
            });
        }
    }

    /// Commands behind each other, up to what closes them.
    fn list(&mut self, is_inner: bool) {
        // Where the last one began, that it is no `&&` or `||` chain, and
        // that the line may have ended in it.
        let mut last: Option<(usize, bool, bool)> = None;
        let start = self.acts.len();
        loop {
            self.gap(true);
            match self.byte(0) {
                None => return,
                Some(b')') if is_inner => return,
                // One that nothing opened.
                Some(b';' | b'&' | b'|' | b')') => {
                    self.step(1);
                    continue;
                }
                _ => {}
            }
            let word = self.word();
            if CLOSERS.contains(&word) {
                if is_inner {
                    return;
                }
                self.step(word.len());
                continue;
            }
            // The exit status is the last one's.
            if let Some((from, is_single, is_exiting)) = last.take() {
                if !(self.is_strict && is_single) {
                    self.hide(from);
                }
                // `a || exit 1; b`: the line may have ended there.
                if !self.is_strict && !is_exiting {
                    self.pass(from);
                }
            }
            let from = self.acts.len();
            let (was_exiting, begin) = (std::mem::take(&mut self.is_exiting), self.at);
            self.is_ending = false;
            let before = self.before.clone();
            let (is_single, first) = self.chain();
            let is_exiting = self.is_exiting;
            self.is_exiting |= was_exiting;
            self.is_ending &= is_single;
            if is_exiting {
                let of = self.statuses_in(&self.cmd[begin..self.at], first - begin, before);
                if of.is_empty() && self.is_ending {
                    // `a; b; exit 1`: nothing says why.
                    self.blame(start..from);
                }
                for acts in of {
                    self.blame(acts.clone());
                    // No pipe hides it any more.
                    for a in &mut self.acts[acts] {
                        a.is_piped = false;
                    }
                }
            }
            if self.acts.len() > from {
                self.before = from..self.acts.len();
            }
            self.gap(false);
            if self.byte(0) == Some(b'&') {
                self.step(1);
                self.hide(from);
                self.pass(from);
            } else {
                last = Some((from, is_single, is_exiting));
            }
        }
    }

    /// The commands whose exit status `text` looks at; `before`: those that
    /// `$?` is of up to `first`, where an `&&` or `||` has commands of its own.
    fn statuses_in(
        &self,
        text: &str,
        first: usize,
        before: std::ops::Range<usize>,
    ) -> Vec<std::ops::Range<usize>> {
        let is_sum = text.contains("((");
        let has = |name: &str| {
            text.match_indices(name).any(|(at, _)| {
                let before = &text[..at];
                let is_whole = !text[at + name.len()..]
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                let is_value = before.ends_with('$') || before.ends_with("${");
                is_whole && (is_value || is_sum && before.ends_with(['(', ' ', '!']))
            })
        };
        let named = self.statuses.iter().filter(|(name, _)| has(name));
        let mut out: Vec<_> = named.map(|(_, of)| of.clone()).collect();
        if is_status(&text[..first]) {
            out.push(before);
        }
        out.retain(|of| !of.is_empty());
        out
    }

    /// Any of these may be why the line ended with an error.
    fn blame(&mut self, of: std::ops::Range<usize>) {
        let is_any = self.acts[of.clone()].iter().any(does);
        for a in &mut self.acts[of] {
            a.can_fail |= !is_any || does(a);
        }
    }

    /// The exit status being 0 says nothing of the commands from this one on.
    fn hide(&mut self, from: usize) {
        for a in &mut self.acts[from..] {
            a.is_proven = false;
        }
    }

    /// Nor does another one say that any of these failed.
    fn pass(&mut self, from: usize) {
        for a in &mut self.acts[from..] {
            a.can_fail = false;
        }
    }

    /// `a && b || c`; whether it is only one command, and where the first ends.
    fn chain(&mut self) -> (bool, usize) {
        let from = self.acts.len();
        self.pipeline();
        let first = self.at;
        let (mut is_single, mut is_caught) = (true, false);
        loop {
            self.gap(false);
            match (self.byte(0), self.byte(1)) {
                (Some(b'&'), Some(b'&')) => {}
                (Some(b'|'), Some(b'|')) => is_caught = true,
                _ => break,
            }
            is_single = false;
            // `a || rc=$?`
            if self.acts.len() > from {
                self.before = from..self.acts.len();
            }
            self.step(2);
            self.gap(true);
            self.pipeline();
        }
        if is_caught {
            self.hide(from);
        }
        (is_single, first)
    }

    /// `a | b`: the exit status is the last one's. When that one only cuts the
    /// output, the ones before it are what may have failed.
    fn pipeline(&mut self) {
        let (first, start) = (self.acts.len(), self.at);
        loop {
            let from = self.acts.len();
            self.command();
            // What it is given is as much its script as its own words.
            let text = &self.cmd[start..self.at];
            for a in &mut self.acts[from..] {
                a.adds(text);
            }
            self.gap(false);
            if self.byte(0) != Some(b'|') || self.byte(1) == Some(b'|') {
                let is_last = !self.is_pipefail && self.acts[from..].iter().any(does);
                let is_any = self.acts[first..].iter().any(does);
                for (i, a) in self.acts.iter_mut().enumerate().skip(first) {
                    a.can_fail &= !(is_last && i < from) && (!is_any || does(a));
                }
                let last = self.acts.len();
                for doc in self.heredocs.iter_mut().filter(|d| d.acts.is_empty()) {
                    doc.acts = first..last;
                }
                return;
            }
            self.step(1);
            self.step((self.byte(0) == Some(b'&')) as usize);
            self.gap(true);
            if !self.is_pipefail {
                self.hide(from);
                for a in &mut self.acts[from..] {
                    a.is_piped = true;
                }
            }
        }
    }

    /// What stands at a command's start, up to a blank or an operator.
    fn word(&self) -> &'a str {
        let rest = &self.cmd[self.at..];
        let end = rest.find(|c: char| c.is_ascii_whitespace() || ";&|()<>".contains(c));
        &rest[..end.unwrap_or(rest.len())]
    }

    /// Past `word`, if it comes next.
    fn takes(&mut self, word: &str) -> bool {
        self.gap(true);
        let is_next = self.word() == word;
        if is_next {
            self.step(word.len());
        }
        is_next
    }

    /// One command, or several that a bracket or a keyword holds together:
    /// those count by themselves, the keyword is none.
    fn command(&mut self) {
        self.depth += 1;
        if self.is_shallow() {
            self.any_command();
        }
        self.depth -= 1;
    }

    fn any_command(&mut self) {
        let from = self.acts.len();
        let word = self.word();
        match word {
            "" if self.byte(0) == Some(b'(') => {
                if self.byte(1) == Some(b'(') {
                    self.brackets(); // a sum
                } else {
                    self.step(1);
                    self.list(true);
                    self.step((self.byte(0) == Some(b')')) as usize);
                    // An `exit` leaves the brackets, not the line.
                    (self.is_exiting, self.is_ending) = (false, false);
                }
            }
            "{" => {
                self.step(1);
                self.list(true);
                self.takes("}");
            }
            "time" => {
                self.step(word.len());
                self.takes("-p");
                return self.command();
            }
            "!" => {
                self.step(1);
                self.gap(false);
                self.command();
                return self.hide(from);
            }
            "if" | "while" | "until" => {
                self.step(word.len());
                self.list(true);
                let mut conditions: Vec<usize> = (from..self.acts.len()).collect();
                let is_if = word == "if";
                while self.takes("then") || self.takes("do") || self.takes("else") {
                    self.list(true);
                    let elif = self.acts.len();
                    if self.takes("elif") {
                        self.list(true);
                        conditions.extend(elif..self.acts.len());
                    }
                }
                self.takes(if is_if { "fi" } else { "done" });
                self.hide(from); // it may not have run
                self.is_ending = false;
                // A condition that does not hold is no failure, unless the
                // line ends there for it.
                if !self.is_exiting {
                    for a in conditions {
                        self.acts[a].can_fail = false;
                    }
                }
            }
            "for" | "select" => {
                self.words();
                self.gap(true);
                self.step((self.byte(0) == Some(b';')) as usize);
                if self.takes("do") {
                    self.list(true);
                    self.takes("done");
                }
                self.hide(from); // only the last round's is known
                self.is_ending = false;
            }
            "case" => self.case(),
            _ => return self.simple(word),
        }
        self.words(); // `> log`
    }

    /// Its patterns look like commands: nothing in it has a name.
    fn case(&mut self) {
        let from = self.at;
        while self.at < self.cmd.len() {
            self.gap(true);
            if self.takes("esac") {
                break;
            }
            match self.word().len() {
                0 => self.skip(),
                _ => {
                    while self
                        .byte(0)
                        .is_some_and(|c| !c.is_ascii_whitespace() && !b";&|()".contains(&c))
                    {
                        self.skip();
                    }
                }
            }
        }
        self.unnamed(&self.cmd[from..self.at]);
    }

    /// Something that has no name, only itself to be known by.
    fn unnamed(&mut self, text: &str) {
        self.acts.push(Act {
            key: same(text),
            shape: Shape::default(),
            is_proven: false,
            can_fail: true,
            is_piped: false,
            is_reading: false,
            is_inline: false,
        });
    }

    fn simple(&mut self, word: &'a str) {
        let is_function = word == "function";
        let word = match word {
            "function" => {
                self.step(word.len());
                self.gap(false);
                self.word()
            }
            _ => word,
        };
        let rest = self.cmd[self.at + word.len()..].trim_start_matches([' ', '\t']);
        let brackets = rest.strip_prefix('(').map(|r| r.trim_start_matches(' '));
        let body = brackets.and_then(|r| r.strip_prefix(')'));
        if !word.is_empty() && (body.is_some() || is_function) {
            // Nothing in it runs yet.
            let (from, was) = (
                self.acts.len(),
                (self.is_exiting, self.is_ending, self.first),
            );
            // Nor is there an exit status of it: these are places in `acts`.
            let status = (self.before.clone(), self.statuses.clone());
            self.at = self.cmd.len() - body.unwrap_or(rest).len();
            self.gap(true);
            self.command();
            (self.is_exiting, self.is_ending, self.first) = was;
            (self.before, self.statuses) = status;
            self.acts.truncate(from);
            // A text for one of them is still to come, and is nobody's now.
            for doc in self.heredocs.iter_mut().filter(|d| d.acts.end > from) {
                doc.acts = usize::MAX - 1..usize::MAX;
            }
            self.functions.push(word);
            return;
        }
        let text = self.words();
        if self.functions.contains(&word) {
            return self.unnamed(self.cmd);
        }
        self.add(text);
    }

    /// The words of one simple command, up to an operator or a comment.
    fn words(&mut self) -> &'a str {
        let from = self.at;
        if self.cmd[from..].starts_with("[[ ") {
            let end = self.cmd[from..].find(" ]]");
            self.at = end.map_or(self.cmd.len(), |n| from + n + 3);
        }
        while let Some(c) = self.byte(0) {
            let before = self.cmd.as_bytes()[from..self.at].last().copied();
            let is_redirect = matches!(before, Some(b'>' | b'<'));
            match c {
                // `2>&1`, `&>x`, `>|x`
                b'&' | b'|' if is_redirect => self.step(1),
                b'&' if self.byte(1) == Some(b'>') => self.step(2),
                b'\n' | b';' | b'|' | b'&' | b')' => break,
                b'#' if before.is_none_or(|b| b.is_ascii_whitespace()) => break,
                _ => self.skip(),
            }
        }
        self.cmd[from..self.at].trim()
    }

    /// `x=$(a)`, `x="$(a)"`: what is run for it.
    fn assigned(text: &'a str) -> Option<&'a str> {
        let (_, value) = text.split_once('=').filter(|_| is_env_assignment(text))?;
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        let inner = value.strip_prefix("$(")?.strip_suffix(')')?;
        (!inner.starts_with('(') && shell_words(text).len() == 1).then_some(inner)
    }

    fn add(&mut self, text: &'a str) {
        if let Some(inner) = Self::assigned(text) {
            let mut line = Reader::of(inner);
            line.depth = self.depth + 1;
            if line.is_shallow() {
                line.list(false);
                self.first = self.first.or(line.first);
                return self.acts.append(&mut line.acts);
            }
            return self.unnamed(text);
        }
        for w in words_of(text) {
            // `rc=$?`, also behind `local` or `export`
            if let Some((name, value)) = w.split_once('=').filter(|_| is_env_assignment(w)) {
                if is_status(value) {
                    self.statuses.retain(|(n, _)| *n != name);
                    self.statuses.push((name, self.before.clone()));
                }
            }
        }
        let whole = text;
        let text = &text.replace("\\\n", " ");
        let words = shell_words(text);
        match words.first() {
            None => return,
            Some(&("exit" | "return")) => {
                (self.is_exiting, self.is_ending) = (true, true);
                return;
            }
            Some(w) if MOVES.contains(w) => return,
            // `x=1` cannot fail.
            Some(_) if words.iter().all(|w| is_env_assignment(w)) && !text.contains(['(', '`']) => {
                return
            }
            Some(&"set") => {
                for w in &words[1..] {
                    let has = |sign| w.starts_with(sign) && !w.starts_with("--");
                    if w.contains('e') && !w.contains("pipefail") && (has('-') || has('+')) {
                        self.is_strict = has('-');
                    }
                    self.is_strict |= *w == "errexit";
                    self.is_pipefail |= *w == "pipefail";
                }
            }
            _ => {}
        }
        if words.iter().all(|w| is_env_assignment(w)) {
            return self.unnamed(text);
        }
        self.first = self.first.or(Some(whole));
        let is_reading = only_reads(text);
        let (key, is_inline) = part_key(text);
        self.acts.push(Act {
            key,
            is_inline,
            shape: shown(text, !is_reading && classify_bash(text) == BashClass::Test),
            is_proven: true,
            can_fail: true,
            is_piped: false,
            is_reading,
        });
    }
}

/// The key of something that only its own text tells from others: a hash, never
/// the text.
fn same(text: &str) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    text.trim().hash(&mut hasher);
    format!("#{:x}", hasher.finish())
}

/// The key of a whole line; none for no line.
pub fn line_key(cmd: &str) -> String {
    match cmd.trim() {
        "" => String::new(),
        cmd => same(cmd),
    }
}

/// What a Bash command does, without `cd`. Taken when the call is read, so
/// that nothing has to keep the command.
pub fn acts(cmd: &str) -> Vec<Act> {
    let mut line = Reader::of(cmd);
    line.list(false);
    line.acts
}

/// The words of `s` as a shell sees them: see [`crate::tools::shell_words`].
pub fn words_of(s: &str) -> Vec<&str> {
    let mut line = Reader::of(s);
    let mut out = Vec::new();
    while line.at < s.len() {
        let from = line.at;
        while line.byte(0).is_some_and(|c| !c.is_ascii_whitespace()) {
            line.skip();
        }
        if line.at > from {
            out.push(&s[from..line.at]);
        } else {
            line.step(1);
        }
    }
    out
}

/// The first simple command of a line that is more than a `cd`, an `exit` or
/// an assignment.
pub fn first_of(cmd: &str) -> Option<&str> {
    let mut line = Reader::of(cmd);
    line.list(false);
    line.first
}

fn is_status(value: &str) -> bool {
    value.contains("$?") || value.contains("PIPESTATUS") || value.contains("pipestatus")
}

/// Does more than read or pass on what it is given.
fn does(a: &Act) -> bool {
    !a.is_reading && a.key.split(' ').next() != Some("tee")
}

/// Words before a command that are none of it.
const WRAPPERS: &[&str] = &["sudo", "time", "nohup", "exec"];

/// Runs what its first argument names.
const INTERPRETERS: &[&str] = &[
    "python", "node", "bash", "sh", "zsh", "ruby", "perl", "npx", "uvx", "tsx",
];

/// Commands with subcommands: the first word names what they do.
fn has_second(name: &str, first: &str) -> bool {
    match name {
        // `git push origin main`: the rest is what it works on.
        "git" => matches!(first, "stash" | "worktree" | "remote" | "submodule"),
        "cargo" | "make" | "go" | "pip" => false,
        "npm" | "pnpm" | "yarn" | "bun" | "deno" | "uv" => matches!(first, "run" | "tool" | "pip"),
        _ => true,
    }
}

/// Where `>x`, `2>x` or `<x` goes; empty when that is the next word.
fn redirect(w: &str) -> Option<&str> {
    let to = w.trim_start_matches(|c: char| c == '&' || c.is_ascii_digit());
    let to = to.strip_prefix(['>', '<'])?;
    Some(to.trim_start_matches(['>', '<', '|', '&']))
}

/// The words of a command without what stands before its name.
pub(crate) fn bare(text: &str) -> Vec<&str> {
    let mut words = shell_words(text).into_iter().peekable();
    while let Some(w) = words.peek().copied() {
        if is_env_assignment(w) || WRAPPERS.contains(&w) {
            words.next();
        } else if w == "timeout" {
            words.next();
            while let Some(w) =
                words.next_if(|w| w.starts_with(|c: char| c == '-' || c.is_ascii_digit()))
            {
                if matches!(w, "-s" | "-k") {
                    words.next();
                }
            }
        } else if let Some(to) = redirect(w) {
            words.next();
            if to.is_empty() {
                words.next();
            }
        } else {
            break;
        }
    }
    words.collect()
}

/// How a simple command is called where it is shown.
fn shown(text: &str, is_test: bool) -> Shape {
    let words = bare(text);
    let mut name = name_of(&words);
    if matches!(
        name.as_str(),
        "npm run" | "pnpm run" | "yarn run" | "bun run"
    ) {
        // The name of a script, as in `make lint`.
        if let Some(script) = words.get(2).filter(|w| is_subcommand(w)) {
            name = format!("{name} {script}");
        }
    }
    // `2>&1` and `> log` change nothing of what it does.
    let mut rest = shell_words(text).into_iter();
    let mut said = Vec::new();
    while let Some(w) = rest.next() {
        let to = w.trim_start_matches(|c: char| c == '&' || c.is_ascii_digit());
        if !to.starts_with('>') {
            said.push(w);
        } else if to.trim_start_matches(['>', '|', '&']).is_empty() {
            rest.next();
        }
    }
    let first = name.split(' ').next().unwrap_or("");
    Shape {
        is_whole: !name.is_empty() && said.join(" ") == name && !is_interpreter(first),
        is_script: is_interpreter(first)
            && !matches!(first, "npx" | "uvx")
            && words.get(1) != Some(&"-m"),
        is_test,
        name,
    }
}

/// `python3.12` too.
fn is_interpreter(name: &str) -> bool {
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_ascii_digit());
    INTERPRETERS.contains(&name)
}

/// What one simple command does: its name, the subcommands that name an
/// action (`git push`, `gh pr view`, `npm run lint`), and for an interpreter
/// the script. Empty when nothing names it. And whether it runs a script that
/// has no name ([`Act::is_inline`]).
fn part_key(text: &str) -> (String, bool) {
    part_key_in(text, 3)
}

/// `left`: how many `uv run` it may still look behind.
fn part_key_in(text: &str, left: usize) -> (String, bool) {
    let mut words = bare(text).into_iter().peekable();
    // Never a piece of a value as a name.
    let unnamed = |w: &str| w.contains(['"', '\'', '$', '`', '(', ')', '{', '}', '=', '<', '>']);
    let Some(first) = words.next().filter(|w| !unnamed(w)) else {
        return (String::new(), false);
    };
    let name = argv0_name(first);
    if is_interpreter(&name) {
        // `-c`, `-lc`, `-e`: the script comes next.
        let holds = |w: &str| {
            let flags = w.strip_prefix('-').filter(|f| !f.starts_with('-'));
            matches!(w, "--eval" | "--print")
                || flags.is_some_and(|f| {
                    match name.trim_end_matches(|c: char| c == '.' || c.is_ascii_digit()) {
                        "node" | "tsx" => f.ends_with(['e', 'p']),
                        "ruby" | "perl" => f.ends_with(['e', 'E']),
                        "npx" | "uvx" => false,
                        _ => f.ends_with('c'),
                    }
                })
        };
        for w in words.by_ref() {
            if w == "-m" {
                return (format!("{name} -m {}", words.next().unwrap_or("")), false);
            }
            if w == "-" || w.starts_with(['<', '>']) {
                break;
            }
            if holds(w) {
                return (format!("{name} {w}"), true);
            }
            if !w.starts_with('-') {
                return match unnamed(w) {
                    true => (name, true),
                    false => (format!("{name} {w}"), false),
                };
            }
        }
        return (name, true);
    }
    if first.contains('/') && classify_bash(&name) == BashClass::Explore {
        return (name, false); // a script: what follows it is an argument
    }
    let is_runner = matches!(name.as_str(), "uv" | "poetry" | "pdm" | "pipenv");
    if left > 0 && is_runner && words.peek() == Some(&"run") {
        words.next();
        while words.next_if(|w| w.starts_with('-')).is_some() {}
        let (key, is_inline) = part_key_in(&words.collect::<Vec<_>>().join(" "), left - 1);
        return (format!("{name} run {key}"), is_inline);
    }
    if name == "git" {
        while words.next_if(|w| matches!(*w, "-C" | "-c")).is_some() {
            words.next();
        }
    }
    let mut out = name.clone();
    if let Some(first) = words.next_if(|w| is_subcommand(w)) {
        out = format!("{out} {first}");
        if has_second(&name, first) {
            // A script's name may hold anything: `npm run test:e2e`.
            let is_named = |w: &&str| is_subcommand(w) || (first == "run" && !w.starts_with('-'));
            if let Some(second) = words.next_if(is_named) {
                out = format!("{out} {second}");
            }
        }
    }
    (out, false)
}

/// What a tool other than Bash did, and to what.
fn tool_key(c: &Call) -> String {
    let path = c.path.as_deref().map(crate::files::plain);
    let name = match c.name.as_str() {
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => "edit",
        name => name,
    };
    let mut out = name.to_string();
    for more in [c.mcp_tool.as_deref(), path.as_deref()]
        .into_iter()
        .flatten()
    {
        out = format!("{out} {more}");
    }
    out
}

/// The one key of a call that retries and blocks are counted by (`gh pr view`
/// and `gh pr create` are different commands). Internal: every word that is
/// shown names a command by `tools::call_shape`.
pub fn key_of(c: &Call) -> String {
    match c.name.as_str() {
        "Bash" if c.line_key.is_empty() => part_key(command_core(&c.input_summary)).0,
        // Its summary has lost the ends of its lines.
        "Bash" => c.acts.first().map_or(String::new(), |a| a.key.clone()),
        name => clip(name, 40),
    }
}

/// The commands a failed call may have failed by: its tests when their output
/// says so, else those its exit status may come from. All of them when neither
/// tells, and for a denied call.
fn blamed(c: &Call) -> Vec<&Act> {
    let is_told = c.test_marker == TestMarker::Failed && c.acts.iter().any(|a| a.shape.is_test);
    // The failed tests are why the line ended with an error.
    let is_explained =
        is_told && (!c.is_error || c.acts.iter().any(|a| a.shape.is_test && a.is_proven));
    let is_blamed =
        |a: &&Act| (is_told && a.shape.is_test) || (!is_explained && (a.can_fail || c.is_stopped));
    let found: Vec<&Act> = c.acts.iter().filter(is_blamed).collect();
    if found.is_empty() || c.denial.is_some() {
        return c.acts.iter().collect();
    }
    found
}

/// What a failed call is called: the first command it may have failed by that
/// does more than look something up, of those in `left` where it has any
/// ([`Cause::left`]). May be empty.
pub fn shape_of(c: &Call, left: &[String]) -> Shape {
    if c.name != "Bash" {
        return Shape {
            name: call_shape(c),
            is_whole: true,
            ..Shape::default()
        };
    }
    let mut acts = blamed(c);
    if acts.iter().any(|a| left.contains(&a.key)) {
        acts.retain(|a| left.contains(&a.key));
    }
    let first = |is_it: fn(&Act) -> bool| {
        let mut found = acts.iter().filter(|a| is_it(a)).peekable();
        let any = found.peek().map(|a| a.shape.clone());
        found
            .map(|a| a.shape.clone())
            .find(|s| !s.name.is_empty())
            .or(any)
    };
    let does = first(|a| !a.is_reading);
    does.or_else(|| first(|_| true)).unwrap_or_default()
}

/// Whether something else of the line was made good since: how the line ended
/// may have been about that.
pub fn is_rest(c: &Call, left: &[String]) -> bool {
    let is_gone = |a: &&Act| !a.is_reading && !left.contains(&a.key);
    c.name == "Bash" && !left.is_empty() && blamed(c).iter().any(is_gone)
}

/// Commands that print nothing, or no more than their own words.
const SILENT: &[&str] = &[
    "mkdir", "echo", "export", "sleep", "source", ".", "cp", "mv", "rm", "touch", "chmod", "ln",
    "set", "unset", "true", "wait", "kill",
];

/// What a call with a large result is called: its test run, else its first
/// command that prints something. May be empty.
pub fn output_of(c: &Call) -> String {
    if c.name != "Bash" {
        return call_shape(c);
    }
    let named = || c.acts.iter().filter(|a| !a.shape.name.is_empty());
    let prints = |a: &&Act| !SILENT.contains(&a.shape.name.as_str());
    let found = named()
        .find(|a| a.shape.is_test)
        .or_else(|| named().find(prints))
        .or_else(|| named().next());
    found.map(|a| a.shape.name.clone()).unwrap_or_default()
}

/// Whether the very same line says that it was made good when it ends without
/// an error: not when a pipe hides what failed, or a word that may mean
/// something else by then.
fn is_told_by_line(c: &Call) -> bool {
    let is_exit = c.is_error && c.test_marker != TestMarker::Failed;
    let is_known = |a: &&Act| !a.is_piped && !a.key.is_empty();
    !c.line_key.is_empty() && (c.denial.is_some() || is_exit && blamed(c).iter().all(is_known))
}

/// Every action a failed call may have failed by. The look-ups between them have no key,
/// unless there is nothing else.
fn keys(c: &Call) -> Vec<String> {
    if c.name != "Bash" {
        return vec![tool_key(c)];
    }
    let acts = blamed(c);
    let has_more = acts.iter().any(|a| !a.is_reading);
    let acts = acts.iter().filter(|a| !has_more || !a.is_reading);
    let mut keys: Vec<String> = acts.map(|a| a.key.clone()).collect();
    // A command nobody can name is never known to have worked.
    if keys.is_empty() || keys.iter().any(String::is_empty) {
        keys = vec![String::new()];
    }
    keys.sort();
    keys.dedup();
    keys
}

/// The actions of a call that ended without an error, and whether each is
/// known to have worked.
fn done(c: &Call) -> Vec<(String, bool)> {
    if c.name != "Bash" {
        // Whether a helper did its work, `Helpers` knows.
        return vec![(tool_key(c), c.name != "Agent")];
    }
    let named = c.acts.iter().filter(|a| !a.key.is_empty());
    let line = (!c.line_key.is_empty()).then(|| (c.line_key.clone(), !c.background));
    named
        .map(|a| {
            // Its own output says so, whatever hid the exit status.
            let is_said = (c.test_marker == TestMarker::Passed && a.shape.is_test)
                || (c.has_pushed && a.key == "git push");
            // In the background it had only started.
            (a.key.clone(), is_said || (a.is_proven && !c.background))
        })
        .chain(line)
        .collect()
}

/// Commands that only tell something.
const READERS: &[&str] = &[
    "awk", "basename", "cat", "cmp", "column", "command", "cut", "date", "df", "diff", "dirname",
    "du", "echo", "egrep", "false", "fgrep", "file", "find", "grep", "head", "jq", "less", "ls",
    "lsof", "man", "nl", "pgrep", "printenv", "printf", "ps", "pwd", "readlink", "realpath", "rg",
    "sed", "sleep", "sort", "stat", "strings", "tail", "test", "tr", "tree", "true", "type",
    "uname", "uniq", "wait", "wc", "which", "whoami", "yq", "[", "[[", "set", "export",
];

/// A simple command that reads and writes nothing.
fn only_reads(text: &str) -> bool {
    let text = text.trim();
    if classify_bash(text) == BashClass::GitRead {
        return true;
    }
    let text = text.replace("> /dev/null", ">/dev/null");
    let words = shell_words(&text);
    let mut names = words.iter().skip_while(|w| is_env_assignment(w));
    let Some(name) = names.next() else {
        return true;
    };
    let writes = |w: &str| {
        let to = w.trim_start_matches(|c: char| c == '&' || c.is_ascii_digit());
        (to.starts_with('>') && !to.starts_with(">&") && !to.contains("/dev/null"))
            || matches!(w, "-delete" | "-exec" | "-execdir" | "-ok")
            || (*name == "sed" && w.starts_with("-i"))
    };
    READERS.contains(&argv0_name(name).as_str()) && !names.any(|w| writes(w))
}

/// Nothing depends on a look-up that failed. What cannot be told from its
/// words is none.
fn looks_up(c: &Call) -> bool {
    if c.name != "Bash" {
        return c.read_only || matches!(c.class, ToolClass::Explore | ToolClass::Wait);
    }
    // Without a command there is only a folder that is not there, an `exit` or
    // an `x=1`: nothing to do again.
    !c.line_key.is_empty() && blamed(c).iter().all(|a| a.is_reading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness::{automode_blocked, call, edit};
    use crate::metrics::Pricing;
    use crate::tools::command_shape;
    use crate::transcript::Line;

    fn at(turn: usize, n: usize) -> String {
        format!(
            "2026-01-01T{:02}:{:02}:{:02}.{:03}Z",
            10 + turn / 60,
            turn % 60,
            n / 1000 % 60,
            n % 1000
        )
    }

    /// A session told step by step.
    struct Told(State);

    impl Told {
        fn new() -> Told {
            Told(State::new(Pricing::bundled()))
        }

        /// Prompts until turn `t`, the last one saying `text`.
        fn turn(&mut self, t: usize, text: &str) -> &mut Told {
            while self.0.agg.turns.len() < t {
                let n = self.0.agg.turns.len() + 1;
                let text = if n == t { text } else { "go on" };
                let text = serde_json::to_string(text).unwrap();
                let at = at(n, 0);
                self.0.apply(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{at}","promptSource":"typed","message":{{"role":"user","content":{text}}}}}"#)).unwrap());
            }
            self
        }

        fn id(&self) -> (String, String) {
            let n = self.0.tools.calls.len();
            (format!("c{n}"), at(self.0.agg.turns.len().max(1), n))
        }

        /// A command in the running turn with its output; `exit`: its status.
        fn sh(&mut self, cmd: &str, out: &str, exit: u8) -> &mut Told {
            let (id, ts) = self.id();
            let input = serde_json::json!({ "command": cmd }).to_string();
            let error = if exit > 0 { r#","is_error":true"# } else { "" };
            let extra = format!(
                r#","toolUseResult":{{"stdout":"{out}","stderr":"","interrupted":false}}{error}"#
            );
            call(&mut self.0, &id, &ts, "Bash", &input, out, &extra);
            self
        }

        fn ok(&mut self, cmd: &str) -> &mut Told {
            self.sh(cmd, "fine", 0)
        }

        fn fails(&mut self, cmd: &str) -> &mut Told {
            self.sh(cmd, "Exit code 1", 1)
        }

        fn tool(&mut self, name: &str, path: &str, extra: &str) -> &mut Told {
            let (id, ts) = self.id();
            let input = format!(r#"{{"file_path":"{path}"}}"#);
            call(&mut self.0, &id, &ts, name, &input, "x", extra);
            self
        }

        fn blocked(&mut self, cmd: &str) -> &mut Told {
            let (id, ts) = self.id();
            automode_blocked(&mut self.0, &id, &ts, cmd);
            self
        }

        fn now(&self) -> Vec<Now> {
            all(&self.0).iter().map(|f| f.now).collect()
        }
    }

    const ERROR: &str = r#","is_error":true"#;

    #[test]
    fn a_retry_that_worked_solves_it() {
        let mut s = Told::new();
        s.turn(2, "go").fails("git push origin a");
        s.turn(3, "go").ok("git pull");
        assert_eq!(s.now(), [Now::Open]);
        s.turn(4, "go").ok("git push origin b");
        assert_eq!(s.now(), [Now::Solved { turn: 4 }]);
        s.turn(6, "go").ok("git push");
        assert_eq!(s.now(), [Now::Solved { turn: 4 }], "the first that worked");
        s.fails("git push");
        assert_eq!(s.now(), [Now::Solved { turn: 4 }, Now::Open]);
    }

    #[test]
    fn a_failure_never_tried_again_stays_open() {
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build");
        s.turn(30, "next: write the docs").ok("cargo fmt");
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn a_chain_is_solved_when_each_part_was() {
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build && git push");
        s.turn(2, "go").ok("cargo build");
        assert_eq!(s.now(), [Now::Open]);
        s.turn(3, "go").ok("cd x && git push");
        assert_eq!(s.now(), [Now::Solved { turn: 3 }]);
        // What only reads between them need not come again.
        let mut s = Told::new();
        s.turn(1, "go").fails("git status && ls -la && git push");
        s.ok("git push");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    /// Only what the exit status speaks for is known to have worked.
    #[test]
    fn a_hidden_exit_status_solves_nothing() {
        for hidden in [
            "git push 2>&1 | tail -3",
            "git push || true",
            "git push; git status",
            "git push & ls",
            "git push\necho done",
            "echo 'git push'",
            "# git push\nls",
            "cat > a.sh <<'EOF'\ngit push\nEOF",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails("git push").ok(hidden);
            assert_eq!(s.now(), [Now::Open], "{hidden}");
        }
        for shown in [
            "set -o pipefail; git push 2>&1 | tail -3",
            "ls; git push 2>&1",
            "git -C /p push > /dev/null",
            "cat > a.sh <<'EOF'\nit's; x\nEOF\ngit push",
            "git add 'a && b' && timeout 60 git push",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails("git push").ok(shown);
            assert_eq!(s.now(), [Now::Solved { turn: 1 }], "{shown}");
        }
        // Claude Code itself saw the push.
        let mut s = Told::new();
        s.turn(1, "go").fails("git push");
        let (id, ts) = s.id();
        call(
            &mut s.0,
            &id,
            &ts,
            "Bash",
            r#"{"command":"git push 2>&1 | tail -3"}"#,
            "ok",
            r#","toolUseResult":{"stdout":"","stderr":"","interrupted":false,"gitOperation":{"push":{"branch":"x"}}}"#,
        );
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    #[test]
    fn another_script_is_another_command() {
        for (failed, other, same) in [
            ("python3 a.py", "python3 b.py", "python3 -u a.py --fast"),
            ("npm run test:e2e", "npm run lint", "npm run test:e2e"),
            ("gh pr create", "gh pr view", "TOKEN=x gh pr create --fill"),
            ("./a.sh", "./b.sh", "bash -c ls && ./a.sh now"),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails(failed).ok(other);
            assert_eq!(s.now(), [Now::Open], "{failed}, {other}");
            s.ok(same);
            assert_eq!(s.now(), [Now::Solved { turn: 1 }], "{failed}, {same}");
        }
        // Nothing names it, so nothing is known to have solved it.
        let mut s = Told::new();
        s.turn(1, "go").fails("$RUN a").ok("$RUN a");
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn an_edit_is_solved_on_the_same_file_only() {
        let mut s = Told::new();
        s.turn(1, "go").tool("Edit", "/p/a.rs", ERROR);
        let (id, ts) = s.id();
        edit(&mut s.0, &id, &ts, "/p/b.rs");
        assert_eq!(s.now(), [Now::Open]);
        s.tool("Write", "/p/./a.rs", "");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    #[test]
    fn a_test_run_needs_its_own_word_for_it() {
        let failed = "test result: FAILED. 1 passed; 3 failed";
        let passed = "test result: ok. 3 passed; 0 failed";
        let mut s = Told::new();
        s.turn(1, "go").sh("cargo test 2>&1 | tail", failed, 0);
        assert_eq!(s.now(), [Now::Open]);
        s.turn(2, "go").ok("cargo test | tail");
        assert_eq!(s.now(), [Now::Open], "a pipe hides the exit code");
        s.turn(3, "go").sh("cargo test | tail", passed, 0);
        assert_eq!(s.now(), [Now::Solved { turn: 3 }]);
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo test").ok("cargo test -q");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }], "its exit code");
    }

    #[test]
    fn another_inline_script_is_another_command() {
        for (failed, other) in [
            (
                "python3 - <<'EOF'\nmigrate()\nEOF",
                "python3 - <<'EOF'\nprint(1)\nEOF",
            ),
            ("python3 <<EOF\nmigrate()\nEOF", "python3 --version"),
            ("python3 -c 'migrate()'", "python3 -c 'print(1)'"),
            ("python3 -c \"migrate()\"", "python3 -m json.tool x"),
            ("node -e 'a()'", "node -e 'b()'"),
            ("node --eval 'a()'", "node -pe 'a()'"),
            ("bash -c 'git push'", "bash -c 'ls'"),
            ("bash -lc 'git push'", "bash -lc 'ls'"),
            ("cat a | python3 -", "cat b | python3 -"),
            (
                "cat <<EOF | python3\na()\nEOF",
                "cat <<EOF | python3\nb()\nEOF",
            ),
            ("python3 <<< 'a()'", "python3 <<< 'b()'"),
            ("python3 \"$X\" a", "python3 \"$X\" b"),
            ("uv run python -c 'a()'", "uv run python -c 'b()'"),
            ("uv run a.py", "uv run b.py"),
            ("python3.12 -c 'a()'", "python3.12 -c 'b()'"),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails(failed).ok(other);
            assert_eq!(s.now(), [Now::Open], "{failed}, {other}");
            s.ok(&format!("cd /p\n{failed}"));
            assert_eq!(s.now(), [Now::Solved { turn: 1 }], "{failed}");
        }
        // `bash -e` runs the script it names.
        let mut s = Told::new();
        s.turn(1, "go").fails("bash -e a.sh").ok("bash a.sh b");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    #[test]
    fn a_keyword_is_no_command() {
        for (cmd, name) in [
            ("for f in a b; do cp $f x; done", "cp"),
            ("for f in a b\ndo\n  cp $f x\ndone > log", "cp"),
            ("for ((i=0;i<3;i++)); do make a; done", "make a"),
            ("if test -f x; then make a; fi", "make a"),
            (
                "if make a; then ls; elif make b; then make c; else make d; fi",
                "make c",
            ),
            ("while read -r f; do make a; done < list", "make a"),
            ("until make a; do sleep 1; rm x; done", "rm"),
            ("(cd a && git push)", "git push"),
            ("(cd a; make b) 2>&1 | tail -3", "make b"),
            ("{ make a; } && ! ls", "make a"),
            ("time (cd a && make b)", "make b"),
            ("mv {a,b} && ls", "mv"),
            ("case $x in a) zebra;; b|c) zebra; zebra;; esac", ""),
            ("f() { zebra; }; f", ""),
            ("function f {\n zebra\n}\nf", ""),
        ] {
            assert_eq!(named(cmd), name, "{cmd}");
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd).ok("ls");
            assert_eq!(s.now(), [Now::Open], "{cmd}");
            s.turn(2, "go").ok(cmd);
            let is_hidden = cmd.contains("| tail");
            let now = if is_hidden {
                Now::Open
            } else {
                Now::Solved { turn: 2 }
            };
            assert_eq!(s.now(), [now], "{cmd}");
        }
        // One round, and a branch that may not have run, prove nothing.
        for cmd in [
            "for f in a b; do git push $f; done",
            "if x; then git push; fi",
            "! git push",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails("git push").ok(cmd);
            assert_eq!(s.now(), [Now::Open], "{cmd}");
        }
        let mut s = Told::new();
        s.turn(1, "go").fails("git push").ok("(cd a && git push)");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    /// The tests are what failed when their output says so, the last command
    /// when the exit status does.
    #[test]
    fn a_line_is_broken_where_it_failed() {
        let failed = "test result: FAILED. 1 passed; 3 failed";
        let passed = "test result: ok. 3 passed; 0 failed";
        let line = "cargo fmt --check 2>&1 | head -3; cargo clippy 2>&1 | tail -5; cargo test 2>&1 | tail -5";
        // How it failed, its name, and what solves it.
        for (cmd, out, exit, name, retry, said) in [
            (line, failed, 0, "cargo test", line, passed),
            (
                "cargo fmt && cargo test",
                failed,
                1,
                "cargo test",
                "cargo test",
                passed,
            ),
            (
                "cargo fmt && cargo test",
                failed,
                101,
                "cargo test",
                "cargo test",
                "fine",
            ),
            (
                "make lint; make build",
                "Exit code 2",
                2,
                "make build",
                "make lint; make build",
                "fine",
            ),
            (
                "make lint | tail -3; make build",
                "Exit code 2",
                2,
                "make build",
                "make build",
                "fine",
            ),
            (
                "make a &\nmake b",
                "Exit code 2",
                2,
                "make b",
                "make b",
                "fine",
            ),
            (
                "cat x | python3 a.py",
                "Exit code 1",
                1,
                "python3",
                "python3 a.py",
                "fine",
            ),
            (
                "make a | tee log",
                "Exit code 1",
                1,
                "make a",
                "make a",
                "fine",
            ),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").sh(cmd, out, exit);
            let open: Vec<String> = open(&s.0).iter().map(|c| shape_of(c, &[]).name).collect();
            assert_eq!(open, [name], "{cmd}");
            s.turn(3, "go").sh(retry, said, 0);
            assert_eq!(s.now(), [Now::Solved { turn: 3 }], "{cmd}, {retry}");
        }
        // The push did not run, or failed as well.
        for (cmd, solved) in [
            ("cargo test && git push", true),
            ("cargo test 2>&1 | tail; git push", false),
            ("cargo test || git push", false),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").sh(cmd, failed, 1).ok("cargo test");
            assert_eq!(s.now() == [Now::Solved { turn: 1 }], solved, "{cmd}");
        }
        // Any of them may be it.
        for (cmd, out) in [
            ("make lint && make build", "Exit code 2"),
            ("make lint || make build", "Exit code 2"),
            ("set -e\nmake lint\nmake build", "Exit code 2"),
            (
                "make lint; make build",
                "Exit code 143 Command timed out after 2m",
            ),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").sh(cmd, out, 2).ok("make build");
            assert_eq!(s.now(), [Now::Open], "{cmd}");
            s.ok("make lint");
            assert_eq!(s.now(), [Now::Solved { turn: 1 }], "{cmd}");
        }
        // `grep` found nothing; what the pipe hid did not fail as far as known.
        let mut s = Told::new();
        s.turn(1, "go")
            .fails("make build 2>&1 | tail -3; grep x log");
        assert_eq!(s.now(), [Now::Over]);
    }

    #[test]
    fn a_denied_call_ends_with_the_task() {
        let mut s = Told::new();
        s.turn(3, "go").blocked("git push");
        s.turn(4, "what is left?");
        assert_eq!(s.now(), [Now::Open]);
        s.turn(5, "ok go on");
        assert_eq!(s.now(), [Now::Over]);
        s.ok("git push 2>&1 | tail -3");
        assert_eq!(s.now(), [Now::Solved { turn: 5 }], "it was let through");
        let mut s = Told::new();
        s.turn(3, "fix the build").blocked("git push");
        assert_eq!(s.now(), [Now::Open], "its own task");
    }

    /// Asking to allow what was allowed since helps nobody: what is broken
    /// then is the call that failed.
    #[test]
    fn a_denied_call_let_through_is_over_even_when_it_failed() {
        let mut s = Told::new();
        s.turn(1, "go").blocked("git push");
        s.turn(2, "go").fails("git push");
        assert_eq!(s.now(), [Now::Solved { turn: 2 }, Now::Open]);
        let mut s = Told::new();
        s.turn(1, "go").blocked("cat /x");
        s.turn(2, "go").fails("cat /x");
        assert_eq!(s.now(), [Now::Solved { turn: 2 }, Now::Over]);
        let mut s = Told::new();
        s.turn(1, "go").blocked("git push").blocked("git push");
        assert_eq!(s.now(), [Now::Open; 2], "denied again");
        // A failure is still solved only by what worked.
        let mut s = Told::new();
        s.turn(1, "go").fails("git push").fails("git push");
        assert_eq!(s.now(), [Now::Open; 2]);
    }

    /// Nothing is left to do for a folder that was not there.
    #[test]
    fn a_failed_cd_is_not_broken() {
        for cmd in [
            "cd /nope",
            "(cd /nope)",
            "pushd /nope",
            "cd /nope || exit 1",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd);
            assert_eq!(s.now(), [Now::Over], "{cmd}");
        }
    }

    /// An argument is no name, whatever stands around it.
    #[test]
    fn no_argument_of_a_substitution_is_a_name() {
        for cmd in [
            "x=$(grep hunter2 notes.txt)",
            "x=$(curl hunter2 host) make",
            "x=$(vault read hunter2 pass)",
            "x=`vault hunter2 prod`",
            "x=\"$(vault \"a b\" hunter2 c)\" make",
            "x=${y:-a hunter2 b} make",
            "cd \"$(git x && hunter2 y)\" && make",
            "cd $(a && hunter2 b); hunter=$(c; hunter2 d) make",
            "files=(one hunter2 three) && make",
            "files=(one hunter2 three); npm run build",
            "files=(one hunter2 three)\nmake",
            "m[key]=hunter2",
            "msg+=hunter2 make",
            "P+=:/x/hunter2",
            "cd /p\ncat > n.md <<'EOF'\nfirst\nthis && hunter2 b\nEOF\nmake",
            "cd x # go && hunter2 b\nmake",
            "#hunter2 note\nmake",
            ">hunter2.txt echo x",
            "2> hunter2.log make",
            "x=$'it\\'s hunter2 b' make",
            "timeout -s hunter2 5 make",
            "BODY=\"$(cat <<'EOF'\n1) say \"foo hunter2 baz\" now\nEOF\n)\"; gh pr create",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd);
            let c = &s.0.tools.calls[0];
            for name in [
                shape_of(c, &[]).name,
                output_of(c),
                call_shape(c),
                command_shape(cmd),
            ] {
                assert!(!name.contains("hunter"), "{cmd}: {name}");
            }
        }
        assert_eq!(command_shape("x=$(vault a b) make lint"), "make lint");
        assert_eq!(command_shape("grep -E 'a && b|c' f"), "grep");
        assert_eq!(command_shape("files=(a b)\nmake lint"), "make lint");
        assert_eq!(
            command_shape("cd /p\n2>log timeout -k 5 9 cargo test"),
            "cargo test"
        );
    }

    /// `exit` says that something before it failed; it is no command itself.
    #[test]
    fn an_exit_is_no_command() {
        for (cmd, name) in [
            ("npm run build || exit 1", "npm run build"),
            ("npm run build || exit 1; echo ok", "npm run build"),
            ("npm run build || { echo bad; exit 1; }", "npm run build"),
            ("npm run build; rc=$?; echo done; exit $rc", "npm run build"),
            ("if ! npm run build; then exit 1; fi", "npm run build"),
            (
                "if ! npm run build; then exit 1; fi; echo ok",
                "npm run build",
            ),
            // The status is looked at before it is passed on.
            (
                "npm run build; if [ $? -ne 0 ]; then echo bad; exit 1; fi",
                "npm run build",
            ),
            (
                "npm run build; rc=$?; if [ $rc -ne 0 ]; then echo bad; exit $rc; fi",
                "npm run build",
            ),
            ("npm run build; [ $? -eq 0 ] || exit 1", "npm run build"),
            (
                "npm run build > log 2>&1; rc=$?; tail log; [ ${rc} -eq 0 ] || exit $rc",
                "npm run build",
            ),
            (
                "npm run build; rc=$?; (( rc != 0 )) && exit $rc",
                "npm run build",
            ),
            (
                "npm run build; test $? = 0 && echo ok || { echo bad; exit 1; }",
                "npm run build",
            ),
            ("npm run build; { echo bad; exit 1; }", "npm run build"),
            (
                "npm run build | tee log; code=${PIPESTATUS[0]}; [ $code -eq 0 ] || exit $code",
                "npm run build",
            ),
            (
                "npm run build | tail; code=${pipestatus[1]}; [ $code -eq 0 ] || exit $code",
                "npm run build",
            ),
            (
                "npm run build; rc=\"$?\"; [ \"$rc\" -eq 0 ] || exit $rc",
                "npm run build",
            ),
            (
                "npm run build 2>&1 | tee log; exit ${PIPESTATUS[0]}",
                "npm run build",
            ),
            (
                "set -o pipefail; npm run build | tee log; exit $?",
                "npm run build",
            ),
            // Only what the status is of.
            (
                "mkdir -p out; npm run build; rc=$?; echo $rc; exit $rc",
                "npm run build",
            ),
            (
                "npm run build > l; local rc=$?; rm l; exit $rc",
                "npm run build",
            ),
            (
                "mkdir o; npm run build; if [ $? -ne 0 ]; then echo bad; exit 1; fi",
                "npm run build",
            ),
            // Kept behind `||`, as under `set -e`.
            (
                "rc=0\nnpm run build > l 2>&1 || rc=$?\ntail l\nif [ $rc -ne 0 ]; then\n  exit $rc\nfi",
                "npm run build",
            ),
            (
                "mkdir o; npm run build || rc=$?; [ $rc -eq 0 ] || exit $rc",
                "npm run build",
            ),
            (
                "mkdir o; OUT=$(npm run build 2>&1) || rc=$?; exit $rc",
                "npm run build",
            ),
            (
                "mkdir o; npm run build || { rc=$?; echo bad; exit $rc; }",
                "npm run build",
            ),
            (
                "mkdir o; npm run build || { echo bad; exit $?; }",
                "npm run build",
            ),
            ("mkdir o; npm run build || exit $?", "npm run build"),
            // What a variable is given is what may have failed.
            ("OUT=$(npm run build)", "npm run build"),
            ("OUT=\"$(npm run build)\" || exit 1", "npm run build"),
        ] {
            assert_eq!(named(cmd), name, "{cmd}");
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd).ok("npm run build");
            assert_eq!(s.now(), [Now::Solved { turn: 1 }], "{cmd}");
        }
        for cmd in [
            "exit 1",
            "test -f x || { echo missing; exit 1; }",
            "cat missing.txt; exit 3",
            "X=1; cd /nope",
            "DIR=/x\ncd \"$DIR\"",
            "# go\ncd /nope",
            "rc=1; exit $rc",
            "make a; test -f x || exit 1",
        ] {
            assert_eq!(named(cmd), "nothing", "{cmd}");
        }
        // One that a function would do has not happened.
        assert_eq!(named("f() { exit 1; }; make a; ls x"), "nothing");
        let mut s = Told::new();
        s.turn(1, "go").fails("npm run build");
        s.ok("set -e; npm run build; exit 0");
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
        // The same line again is as good, its pipe hides nothing.
        let line = "npm run build | tee log; exit ${PIPESTATUS[0]}";
        let mut s = Told::new();
        s.turn(1, "go").fails(line).ok(line);
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
        // It leaves the brackets alone.
        assert_eq!(named("(make a || exit 1); npm run build"), "npm run build");
        // Not read any more is not the same as nothing there.
        assert_eq!(named(&"{ ".repeat(100)), "");
    }

    /// What a function's body ran is forgotten with it, and so is its status:
    /// the `exit` after it looked at commands that were gone.
    #[test]
    fn an_exit_after_a_function_does_not_look_into_it() {
        for line in [
            "f() { cargo test; }\nexit $?",
            "check() { a; b; code=$?; }; check; exit $code",
            "make; f() { a; b; c; }; exit $?",
        ] {
            acts(line);
            first_of(line);
        }
        // Nor is a text for its commands one for those after it.
        let key = |text: &str| {
            let line = format!("f() {{ cat <<A; }}; python3 -c 'x'\n{text}\nA");
            acts(&line)[0].key.clone()
        };
        assert_eq!(key("one"), key("two"));
        // The status is still that of what ran before the function.
        let of = acts("make\nf() { a; b; }\nexit $?");
        assert!(of[0].can_fail, "{of:?}");
    }

    /// Lines nobody wrote: whatever they hold, reading them ends.
    #[test]
    fn made_up_lines_are_read_to_their_end() {
        let words = [
            "case",
            "esac",
            "in",
            "a)",
            ";;",
            "if",
            "then",
            "fi",
            "for",
            "do",
            "done",
            "f()",
            "{",
            "}",
            "(",
            ")",
            "$(",
            "${",
            "\"",
            "'",
            "`",
            "\\",
            "<<E",
            "E",
            "<<<",
            "#",
            "&&",
            "||",
            "|",
            ";",
            "\n",
            " ",
            "\u{a0}",
            "\u{3000}",
            "é",
            "漢",
            "x=1",
            "exit",
            "cd",
            "uv run",
            "!",
            "((",
            "set -e",
            "python3 -c",
            "make",
            "$?",
            "rc=$?",
            "exit $?",
            "exit $rc",
            "f",
        ];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..30_000 {
            let line: Vec<&str> = (0..1 + next(14))
                .map(|_| words[next(words.len())])
                .collect();
            acts(&line.join(if next(3) == 0 { "" } else { " " }));
        }
    }

    #[test]
    fn two_commands_without_a_name_are_two() {
        let mut s = Told::new();
        s.turn(1, "go")
            .fails("\"$A/build.sh\" x")
            .fails("$(which foo) deploy")
            .fails("$(which foo) deploy");
        assert_eq!(open(&s.0).len(), 2);
    }

    #[test]
    fn a_look_up_and_your_own_no_are_not_broken() {
        let mut s = Told::new();
        s.turn(1, "go")
            .fails("ls nowhere")
            .fails("cd /p && grep -rn 'a|b' src | sort | head")
            .fails("which rg > /dev/null 2>&1; test -f x")
            .fails("git diff --stat")
            .tool("Read", "/p/a.rs", ERROR)
            .tool("Grep", "/p", ERROR)
            .tool(
                "Bash",
                "x",
                r#","is_error":true,"toolDenialKind":"user-rejected""#,
            );
        assert_eq!(s.now(), [Now::Over; 7]);
        let mut s = Told::new();
        s.turn(1, "go").blocked("cat /etc/hosts");
        assert_eq!(s.now(), [Now::Open]);
        // These may well have been to do something.
        for cmd in [
            "python3 load.py",
            "echo x > a.txt",
            "find . -delete",
            "ls | xargs rm",
        ] {
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd);
            assert_eq!(s.now(), [Now::Open], "{cmd}");
        }
    }

    #[test]
    fn the_same_failure_is_open_once() {
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build");
        for t in 2..30 {
            s.turn(t, "go").fails("cargo test");
        }
        assert_eq!(all(&s.0).len(), 29);
        let open: Vec<usize> = open(&s.0).iter().map(|c| c.turn).collect();
        assert_eq!(open, [29, 1], "newest first");
    }

    #[test]
    fn a_running_retry_solves_nothing() {
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build");
        s.0.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:01:30Z","message":{"id":"r","model":"claude-opus-5","content":[{"type":"tool_use","id":"r","name":"Bash","input":{"command":"cargo build"}}],"usage":{"output_tokens":1}}}"#).unwrap());
        assert_eq!(s.now(), [Now::Open]);
        // Nor does one that went to the background: it has only started.
        let (id, ts) = s.id();
        call(
            &mut s.0,
            &id,
            &ts,
            "Bash",
            r#"{"command":"cargo build"}"#,
            "ok",
            r#","toolUseResult":{"stdout":"","stderr":"","interrupted":false,"backgroundTaskId":"b1"}"#,
        );
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn a_call_is_named_by_what_it_did() {
        let of = |cmd: &str| {
            let mut s = Told::new();
            s.turn(1, "go").fails(cmd);
            let c = &s.0.tools.calls[0];
            (shape_of(c, &[]).name, output_of(c))
        };
        let both = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(of("cd /p\ngit push origin x"), both("git push", "git push"));
        assert_eq!(of("git status; rm -rf x"), both("rm", "git status"));
        assert_eq!(
            of("echo go && cargo test -q"),
            both("cargo test", "cargo test")
        );
        assert_eq!(of("ls x"), both("ls", "ls"));
        // What prints nothing, or a line of its own, did not fill the context.
        for (cmd, name) in [
            ("mkdir -p out && npm run build", "npm run build"),
            ("echo ---; ls -R /", "ls"),
            ("export A=1; cargo build", "cargo build"),
            ("sleep 5; cat log", "cat"),
            ("source v/bin/activate && python3 x.py", "python3"),
            ("cp a b\nmkdir c", "cp"),
            ("echo x", "echo"),
        ] {
            assert_eq!(of(cmd).1, name, "{cmd}");
        }
        assert_eq!(of("$X"), both("", ""));
    }

    /// The words of a call that failed, as the page names it.
    fn named(cmd: &str) -> String {
        let mut s = Told::new();
        s.turn(1, "go").fails(cmd);
        let open = open(&s.0);
        open.first()
            .map_or("nothing".into(), |c| shape_of(c, &[]).name)
    }

    #[test]
    fn a_comment_and_a_substitution_name_nothing() {
        for (cmd, name) in [
            ("ls src # look; please do not tell", "nothing"),
            ("ls src # a && zebra | zebra & zebra", "nothing"),
            ("ls src;# zebra; zebra", "nothing"),
            ("ls src && # zebra; zebra\n git push", "git push"),
            (r#"echo "$(echo "x; zebra now")""#, "nothing"),
            (r#"echo "$(ls 'a)'; zebra $(zebra; zebra))" x"#, "nothing"),
            ("echo `ls; zebra` ${x:-a; zebra}", "nothing"),
            ("echo $(ls # it's ) zebra; zebra\n) y", "nothing"),
            ("echo $'it\\'s; zebra'", "nothing"),
            ("cat <<'A B'\nA\n  A B\nzebra\nA B\nls", "nothing"),
            ("cat <<A <<B\nzebra\nA\nzebra\nB\ngit push", "git push"),
            ("cat <<-A\nzebra\n\tA\ngit push", "git push"),
            ("[[ a && zebra || b ]]", "nothing"),
            ("echo a#b; git push", "git push"),
        ] {
            assert_eq!(named(cmd), name, "{cmd}");
        }
    }

    #[test]
    fn an_apostrophe_in_a_comment_and_a_here_string_hide_nothing() {
        for cmd in [
            "ls src # what's there\ngit push",
            "git status # check it's clean\ngit push origin main",
            "cat <<< \"$x\"\ngit push",
            "cat <<< word\ngit push",
            "echo $((1<<2))\ngit push",
            "git \\\n  push",
        ] {
            assert_eq!(named(cmd), "git push", "{cmd}");
        }
    }

    #[test]
    fn no_command_breaks_the_split() {
        for cmd in [
            "",
            "'",
            "\\",
            "\\é",
            "a \\",
            "<<",
            "cat <<EOF",
            "a <<'é' && é",
            "é && 'é",
            "&",
            "a |",
            "#",
            "((1<<2))",
            "\n\n;;",
            "a &&",
            "a && && b || ; c",
            "|| é",
            ") ) }",
            "\"$(",
            "${",
            "$'",
            "for",
            "for x in a",
            "if",
            "if a; then",
            "if a; done; fi",
            "case",
            "case x in a) b",
            "f()",
            "f() {",
            "function",
            "{ }",
            "do; done }",
            "!",
            &"{ ".repeat(9_000),
            &"if ".repeat(9_000),
            &"! ".repeat(9_000),
            &"f() ".repeat(9_000),
            "<<''",
            &"$(".repeat(9_000),
            &"(".repeat(9_000),
            &"${a:-".repeat(9_000),
            &"\"$(".repeat(9_000),
            "case $x in\n\u{a0} a) echo;;\nesac",
            &"uv run ".repeat(40_000),
            &"uv run sudo ".repeat(40_000),
        ] {
            acts(cmd);
        }
        // Whole, however long it is.
        let long = format!("cargo build {} && git push", "x".repeat(400));
        let mut s = Told::new();
        s.turn(1, "go").fails(&long).ok("cargo build");
        assert_eq!(s.now(), [Now::Open]);
    }

    fn by(s: &Told) -> Vec<Option<(usize, String)>> {
        let of = |c: &Call| (c.turn, c.input_summary.clone());
        all(&s.0).iter().map(|f| f.by.map(of)).collect()
    }

    #[test]
    fn the_call_that_made_it_good_is_known() {
        let mut s = Told::new();
        s.turn(2, "go").fails("cargo test");
        s.turn(3, "go").fails("cargo test");
        assert_eq!(by(&s), [None, None]);
        s.turn(5, "go").ok("git pull").ok("cargo test");
        let test = Some((5, "cargo test".to_string()));
        assert_eq!(by(&s), [test.clone(), test]);
        // The last one it needed.
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build && git push");
        s.turn(4, "go").ok("git push");
        s.turn(6, "go").ok("cargo build");
        assert_eq!(by(&s), [Some((6, "cargo build".into()))]);
    }

    #[test]
    fn a_failure_never_retried_stays_open() {
        let mut s = Told::new();
        s.turn(1, "go").fails("cargo build");
        s.turn(9, "go").fails("make site").ok("make site");
        s.turn(41, "next: write the docs").ok("cargo fmt");
        let all = causes(&s.0);
        assert_eq!(all.len(), 2);
        assert!(all[0].open.is_none() && all[0].by.is_some());
        assert_eq!(all[1].open.map(|c| c.turn), Some(1));
        assert!(all[1].by.is_none());
        assert_eq!(open(&s.0).first().map(|c| c.turn), Some(1));
    }

    #[test]
    fn a_cause_counts_its_failures() {
        let mut s = Told::new();
        for t in 1..=28 {
            s.turn(t, "go").fails("cargo test");
        }
        s.turn(29, "go").ok("cargo test");
        let is_one = |s: &Told, calls, open: Option<usize>, by: Option<usize>| {
            let all = causes(&s.0);
            assert_eq!(all.len(), 1);
            assert_eq!(all[0].calls.len(), calls);
            assert_eq!(all[0].open.map(|c| c.turn), open);
            assert_eq!(all[0].by.map(|c| c.turn), by);
        };
        is_one(&s, 28, None, Some(29));
        s.turn(30, "go").fails("cargo test");
        is_one(&s, 29, Some(30), None);
        let now = s.now();
        assert_eq!(now[..28], [Now::Solved { turn: 29 }; 28]);
        assert_eq!(now[28], Now::Open);
    }

    /// Two calls of one message, `b` ending `b_ms` after they began, `a` 20.
    fn beside(s: &mut Told, a: (&str, bool), b: (&str, bool), b_ms: usize) {
        let turn = s.0.agg.turns.len();
        let of = |id: &str, cmd: &str| {
            let input = serde_json::json!({ "command": cmd });
            serde_json::json!({"type": "tool_use", "id": id, "name": "Bash", "input": input})
        };
        let both = [of("a", a.0), of("b", b.0)];
        let line = serde_json::json!({"type": "assistant", "timestamp": at(turn, 100), "message": {"id": "m", "model": "claude-opus-5", "role": "assistant", "content": both, "usage": {"input_tokens": 1, "output_tokens": 1}}});
        s.0.apply(&Line::parse(&line.to_string()).unwrap());
        let mut ends = [("a", 20, a.1), ("b", b_ms, b.1)];
        ends.sort_by_key(|e| e.1);
        for (id, ms, is_error) in ends {
            let out = if is_error { "Exit code 1" } else { "fine" };
            let line = serde_json::json!({"type": "user", "timestamp": at(turn, 100 + ms), "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": out, "is_error": is_error}]}});
            s.0.apply(&Line::parse(&line.to_string()).unwrap());
        }
    }

    #[test]
    fn a_call_beside_the_failed_one_is_no_second_try() {
        for b_ms in [10, 30] {
            let mut s = Told::new();
            s.turn(2, "go");
            beside(
                &mut s,
                ("cargo build -p a", true),
                ("cargo build -p b", false),
                b_ms,
            );
            assert_eq!(s.now(), [Now::Open], "{b_ms}");
            s.turn(3, "go").ok("cargo build");
            assert_eq!(s.now(), [Now::Solved { turn: 3 }], "{b_ms}");
        }
    }

    /// Claude Code writes a line a block, and the later one may have a later
    /// time than the first one's result.
    #[test]
    fn a_later_line_of_one_message_is_no_second_try() {
        let mut s = Told::new();
        s.turn(1, "go");
        let mut tell = |ms: usize, line: serde_json::Value| {
            let mut line = line;
            line["timestamp"] = at(1, ms).into();
            s.0.apply(&Line::parse(&line.to_string()).unwrap());
        };
        for (id, ms, is_error) in [("a", 10, true), ("b", 30, false)] {
            let block = serde_json::json!({"type": "tool_use", "id": id, "name": "Bash", "input": {"command": format!("cargo build -p {id}")}});
            tell(
                ms,
                serde_json::json!({"type": "assistant", "message": {"id": "m", "model": "claude-opus-5", "role": "assistant", "content": [block], "usage": {"input_tokens": 1, "output_tokens": 1}}}),
            );
            let result = serde_json::json!({"type": "tool_result", "tool_use_id": id, "content": if is_error { "Exit code 1" } else { "fine" }, "is_error": is_error});
            tell(
                ms + 10,
                serde_json::json!({"type": "user", "message": {"role": "user", "content": [result]}}),
            );
        }
        assert_eq!(s.now(), [Now::Open]);
        s.turn(2, "go").ok("cargo build");
        assert_eq!(s.now(), [Now::Solved { turn: 2 }]);
    }

    /// The hooks' times replace the transcript's.
    #[test]
    fn a_push_that_went_through_is_known_whatever_its_time() {
        let mut s = Told::new();
        s.turn(1, "go").fails("git push");
        let (id, ts) = s.id();
        let pushed = r#","toolUseResult":{"stdout":"x","stderr":"","interrupted":false,"gitOperation":{"push":{"branch":"main"}}}"#;
        let input = r#"{"command":"git push 2>&1 | tail -3"}"#;
        call(&mut s.0, &id, &ts, "Bash", input, "x", pushed);
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
        let c = &s.0.tools.calls[1];
        let (from, to) = (c.started_at.unwrap() + 1, c.finished_at.unwrap() + 7);
        s.0.tools.set_exact_duration(&id, from, to);
        assert_eq!(s.now(), [Now::Solved { turn: 1 }]);
    }

    #[test]
    fn a_line_is_named_by_what_is_missing() {
        let name = |s: &Told| {
            let all = causes(&s.0);
            let c = &all[0];
            shape_of(c.open.unwrap_or(c.calls[c.calls.len() - 1]), &c.left).name
        };
        for is_denied in [true, false] {
            let mut s = Told::new();
            let line = "git add -A && git commit -m x && git push";
            s.turn(1, "go");
            match is_denied {
                true => s.blocked(line),
                false => s.fails(line),
            };
            assert_eq!(name(&s), "git add");
            s.ok("git add -A").ok("git commit -m x");
            assert_eq!(name(&s), "git push");
            assert!(causes(&s.0)[0].open.is_some());
            s.turn(2, "go").ok("git push");
            assert_eq!(name(&s), "git push", "the one that made it good");
            assert!(causes(&s.0)[0].open.is_none());
        }
        // The very same line made all of it good.
        let mut s = Told::new();
        let line = "make site && git push";
        s.turn(1, "go").fails(line).ok(line);
        assert_eq!(name(&s), "make site");
    }

    #[test]
    fn what_was_made_good_is_not_open_again() {
        let mut s = Told::new();
        for t in 1..=9 {
            s.turn(t, "go").fails("cargo test").ok("cargo test");
        }
        assert_eq!(causes(&s.0)[0].times.len(), 1, "of the last fix");
        s.turn(10, "go").fails("cargo test").fails("cargo test");
        let all = causes(&s.0);
        assert_eq!((all[0].calls.len(), all[0].times.len()), (11, 2));
    }

    #[test]
    fn over_is_no_cause() {
        let mut s = Told::new();
        s.turn(1, "go")
            .blocked("git push")
            .fails("ls nowhere")
            .tool(
                "Bash",
                "x",
                r#","is_error":true,"toolDenialKind":"user-rejected""#,
            );
        s.turn(2, "implement the parser");
        assert_eq!(s.now(), [Now::Over; 3]);
        assert!(causes(&s.0).is_empty());
        // Nor is a look-up trouble because the same one worked later.
        s.ok("ls nowhere");
        assert_eq!(s.now(), [Now::Over; 3]);
        assert!(causes(&s.0).is_empty());
    }

    #[test]
    fn a_denied_call_is_open_until_it_runs_or_a_new_task() {
        let blocked = || {
            let mut s = Told::new();
            s.turn(3, "go").blocked("git push");
            s
        };
        let s = blocked();
        assert_eq!(causes(&s.0)[0].open.map(|c| c.turn), Some(3));
        let mut s = blocked();
        s.turn(4, "go").ok("git push");
        let all = causes(&s.0);
        assert!(all[0].open.is_none());
        assert_eq!(all[0].by.map(|c| c.turn), Some(4));
        let mut s = blocked();
        s.turn(4, "implement the parser");
        assert!(causes(&s.0).is_empty());
    }

    /// Asked in the way it was before a cause had a count.
    fn open_as_before(state: &State) -> Vec<String> {
        let mut seen: std::collections::HashSet<Vec<String>> = Default::default();
        let open = all(state).into_iter().rev().filter(|f| {
            let keys = match f.keys.as_slice() {
                [key] if key.is_empty() => vec![f.call.line_key.clone()],
                keys => keys.to_vec(),
            };
            f.now == Now::Open && seen.insert(keys)
        });
        open.map(|f| f.call.id.clone()).collect()
    }

    #[test]
    fn open_is_the_open_causes() {
        let mut mixed = Told::new();
        mixed
            .turn(1, "go")
            .fails("$X a")
            .fails("git push")
            .fails("$X b");
        mixed.turn(2, "go").fails("make site").fails("$X a");
        // Let through, which is no proof: the first failure is still open.
        mixed
            .turn(3, "go")
            .blocked("git push")
            .ok("git push | tail -3");
        let mut sessions = crate::tools_page::tests_support::sessions();
        sessions.push(("mixed".into(), mixed.0));
        for (name, s) in sessions {
            let now: Vec<String> = open(&s).iter().map(|c| c.id.clone()).collect();
            assert_eq!(now, open_as_before(&s), "{name}");
            for c in causes(&s) {
                assert!(!c.calls.is_empty(), "{name}");
                assert_ne!(c.open.is_some(), c.by.is_some(), "{name}");
            }
        }
    }

    impl Told {
        /// An `Agent` call: `async`, `sync` or `error` is how it came back.
        fn helper(&mut self, id: &str, how: &str) -> &mut Told {
            let (call_id, ts) = self.id();
            let extra = match how {
                "async" => format!(
                    r#","toolUseResult":{{"isAsync":true,"status":"async_launched","agentId":"{id}"}}"#
                ),
                "sync" => format!(
                    r#","toolUseResult":{{"status":"completed","agentId":"{id}","totalToolUseCount":1}}"#
                ),
                _ => ERROR.to_string(),
            };
            call(&mut self.0, &call_id, &ts, "Agent", "{}", "x", &extra);
            self
        }

        /// Its task notification, while a turn runs.
        fn word(&mut self, id: &str, status: &str) -> &mut Told {
            let at = at(self.0.agg.turns.len(), self.0.tools.calls.len());
            let text = format!("<task-notification><task-id>{id}</task-id><status>{status}</status><summary>s</summary></task-notification>");
            let line = serde_json::json!({"type": "queue-operation", "operation": "enqueue", "timestamp": at, "content": text});
            self.0.apply(&Line::parse(&line.to_string()).unwrap());
            self
        }
    }

    const PASSED: &str = "test result: ok. 3 passed; 0 failed";

    #[test]
    fn another_helper_proves_nothing() {
        for (word, calls, open) in [
            ("", 1, true),
            ("completed", 1, true),
            ("failed", 2, true),
            ("killed", 1, true),
        ] {
            let mut s = Told::new();
            s.turn(1, "go").helper("a0", "error").helper("a1", "async");
            if !word.is_empty() {
                s.word("a1", word);
            }
            let all = causes(&s.0);
            assert_eq!((all.len(), all[0].calls.len()), (1, calls), "{word}");
            assert_eq!(all[0].open.is_some(), open, "{word}");
        }
        let mut s = Told::new();
        s.turn(1, "go").helper("a0", "error").helper("a1", "sync");
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn a_helper_that_failed_is_a_failure() {
        let mut s = Told::new();
        s.turn(2, "go").helper("a1", "async");
        assert!(causes(&s.0).is_empty(), "it works");
        // One that began beside it is no second try.
        s.helper("a2", "async").word("a2", "completed");
        s.turn(3, "go").sh("cargo test", PASSED, 0);
        s.word("a1", "failed");
        assert_eq!(s.now(), [Now::Open]);
        assert_eq!(causes(&s.0).len(), 1);
        s.turn(4, "go").ok("cargo test");
        s.sh("cargo test", "test result: FAILED. 1 passed; 1 failed", 1);
        assert_eq!(s.now()[0], Now::Open, "no run that passed");
        s.turn(5, "go").sh("cargo test", PASSED, 0);
        assert_eq!(s.now(), [Now::Solved { turn: 5 }; 2]);
        // Not by another one that finished: it may have done something else.
        let mut s = Told::new();
        s.turn(2, "go").helper("a1", "async").word("a1", "failed");
        s.turn(3, "go")
            .helper("a2", "async")
            .word("a2", "completed");
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn thousands_of_failures_in_one_pass() {
        let mut s = Told::new();
        s.turn(1, "go");
        for i in 0..1_000 {
            s.helper(&format!("a{i}"), "async")
                .word(&format!("a{i}"), "failed");
        }
        for i in 0..4_000 {
            s.tool("Edit", &format!("/p/{i}.rs"), ERROR);
        }
        for i in 0..4_000 {
            s.tool("Edit", &format!("/p/{i}.rs"), "");
        }
        s.turn(2, "go").sh("cargo test", PASSED, 0);
        let from = std::time::Instant::now();
        let all = causes(&s.0);
        assert_eq!(all.len(), 4_001);
        assert!(all.iter().all(|c| c.open.is_none()));
        assert_eq!(all.last().unwrap().calls.len(), 1_000);
        assert!(from.elapsed().as_millis() < 1_000, "{:?}", from.elapsed());
    }
}
