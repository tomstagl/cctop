//! Which failures are still open (metric `open_failures`): a call that failed
//! or was denied, and whether the same kind of command, or the same tool on
//! the same file, succeeded later. Structural evidence only: exit states,
//! denials, a runner's own word for its result, the shape of a prompt. In
//! doubt a failure is open.

use std::collections::{HashMap, HashSet};

use crate::phase::{classify_bash, BashClass, ToolClass};
use crate::tools::{
    argv0_name, call_shape, command_core, command_shape, is_env_assignment, is_subcommand,
    shell_words, Call, ErrorClass,
};
use crate::transcript::{DenialKind, TestMarker};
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
    keys: Vec<String>,
}

/// Every failed or denied call of the session, oldest first, in one pass over
/// the calls.
pub fn all(state: &State) -> Vec<Failed<'_>> {
    let new_task = state
        .agg
        .turns
        .iter()
        .rev()
        .find(|t| t.human && (t.prompt_shape.done_or_next || t.prompt_shape.implementation_verb))
        .map_or(0, |t| t.number);
    let pushed: HashSet<i64> = state
        .tools
        .git_events
        .iter()
        .filter(|(_, what)| what.starts_with("push "))
        .map(|(at, _)| *at)
        .collect();
    // By key, the turn of the nearest call after the one looked at that was
    // allowed to run, and of the nearest that is known to have worked.
    let mut ran: HashMap<String, usize> = HashMap::new();
    let mut worked: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for c in state.tools.calls.iter().rev() {
        if c.is_running() {
            continue;
        }
        if !failed(c) {
            for (key, is_proven) in done(c, &pushed) {
                if is_proven {
                    worked.insert(key.clone(), c.turn);
                }
                ran.insert(key, c.turn);
            }
            continue;
        }
        let keys = keys(c);
        // A denied call has only to be let through.
        let later = if c.denial.is_some() { &ran } else { &worked };
        let turns: Option<Vec<usize>> = keys.iter().map(|k| later.get(k).copied()).collect();
        let now = match turns.and_then(|t| t.into_iter().max()) {
            _ if refused(c) => Now::Over,
            Some(turn) => Now::Solved { turn },
            None if c.denial.is_some() && new_task > c.turn => Now::Over,
            None if c.denial.is_none() && looks_up(c) => Now::Over,
            None => Now::Open,
        };
        out.push(Failed { call: c, now, keys });
    }
    out.reverse();
    out
}

/// The open ones, newest first; the same action once, its newest.
pub fn open(state: &State) -> Vec<&Call> {
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    all(state)
        .into_iter()
        .rev()
        .filter(|f| f.now == Now::Open && seen.insert(f.keys.clone()))
        .map(|f| f.call)
        .collect()
}

fn failed(c: &Call) -> bool {
    c.is_error
        || c.denial.is_some()
        || (c.class == ToolClass::Test && c.test_marker == TestMarker::Failed)
}

/// The person said no.
fn refused(c: &Call) -> bool {
    c.denial == Some(DenialKind::UserRejected) || c.error_class == Some(ErrorClass::UserRejected)
}

/// One simple command of a shell line, as far as it is kept: never its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    /// What it does ([`part_key`]); empty when nothing names it.
    key: String,
    /// The same as it is shown (`tools::command_shape`).
    shape: String,
    /// The line's exit status being 0 says that this one worked.
    is_proven: bool,
    /// It and what it is piped into only read.
    is_reading: bool,
    is_test: bool,
}

/// One command between two operators.
struct Part<'a> {
    text: &'a str,
    /// From the first pipe on.
    piped: Option<&'a str>,
    /// Behind it: `&&`, `||`, `&`, `;` (also for a new line) or none.
    op: &'static str,
}

/// The commands of a shell line, split at the operators outside quotes. What
/// a comment and a heredoc hold is no command.
fn split(cmd: &str) -> Vec<Part<'_>> {
    let b = cmd.as_bytes();
    let line_end = |i: usize| cmd[i..].find('\n').map_or(b.len(), |n| i + n);
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    let (mut pipe, mut quote): (Option<usize>, Option<u8>) = (None, None);
    let mut heredoc: Option<&str> = None;
    let part = |from: usize, pipe: Option<usize>, to: usize, op| Part {
        text: cmd[from..pipe.unwrap_or(to)].trim(),
        piped: pipe.map(|p| &cmd[p + 1..to]),
        op,
    };
    while i < b.len() {
        let next = |n: usize| b.get(i + n).copied();
        let mut op = "";
        match (quote, b[i]) {
            (_, b'\n') if heredoc.is_some() => {
                // Past the line that ends it, or past everything.
                let mark = heredoc.take().unwrap_or_default();
                let to = i;
                i += 1;
                while i < b.len() {
                    let end = line_end(i);
                    let is_mark = cmd[i..end].trim() == mark;
                    i = (end + 1).min(b.len());
                    if is_mark {
                        break;
                    }
                }
                if quote.is_none() {
                    out.push(part(from, pipe.take(), to, ";"));
                    from = i;
                }
                continue;
            }
            (Some(b'\''), c) => {
                if c == b'\'' {
                    quote = None;
                }
            }
            (_, b'\\') => i += 1,
            (None | Some(b'"'), b'<') if next(1) == Some(b'<') && next(2) != Some(b'<') => {
                let rest = cmd[i + 2..].trim_start_matches('-').trim_start();
                let rest = rest.trim_start_matches(['\'', '"', '\\']);
                let len = rest
                    .find(|c: char| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(rest.len());
                heredoc = Some(&rest[..len]).filter(|m| !m.is_empty());
                // Its quotes are none of the command's.
                i = b.len() - rest.len() + len;
                i += matches!(b.get(i), Some(b'\'' | b'"')) as usize * heredoc.is_some() as usize;
                i = i.max(from + 2);
                continue;
            }
            (Some(q), c) => {
                if c == q {
                    quote = None;
                }
            }
            (None, c @ (b'"' | b'\'')) => quote = Some(c),
            (None, b'#') if cmd[from..i].trim().is_empty() => {
                i = line_end(i);
                from = i;
                continue;
            }
            (None, b'&') if next(1) == Some(b'&') => op = "&&",
            (None, b'|') if next(1) == Some(b'|') => op = "||",
            (None, b';' | b'\n') => op = ";",
            // Not a part of `2>&1` or `&>`.
            (None, b'&') if i.checked_sub(1).map(|p| b[p]) != Some(b'>') => {
                if next(1) != Some(b'>') {
                    op = "&";
                }
            }
            (None, b'|') => {
                pipe.get_or_insert(i);
            }
            _ => {}
        }
        if op.is_empty() {
            i += 1;
            continue;
        }
        out.push(part(from, pipe.take(), i, op));
        i += op.len();
        from = i;
    }
    out.push(part(from, pipe, b.len(), ""));
    out.retain(|p| !p.text.is_empty());
    out
}

/// What a Bash command does, without `cd`. Taken when the call is read, so
/// that nothing has to keep the command.
pub fn acts(cmd: &str) -> Vec<Act> {
    let parts = split(cmd);
    // The exit status is the last statement's, and of that one's `&&` chain,
    // unless an `||` caught a failure; a pipe hides all but its last command.
    let last = parts.len().saturating_sub(1);
    let start = (0..last)
        .rev()
        .find(|i| matches!(parts[*i].op, ";" | "&"))
        .map_or(0, |i| i + 1);
    let is_caught = parts[start.min(parts.len())..last.max(start)]
        .iter()
        .any(|p| p.op == "||");
    let is_piped_open = cmd.contains("pipefail");
    parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.text != "cd" && !p.text.starts_with("cd "))
        .map(|(i, p)| Act {
            key: part_key(p.text),
            shape: command_shape(p.text),
            is_proven: i >= start
                && p.op != "&"
                && !is_caught
                && (p.piped.is_none() || is_piped_open),
            is_reading: only_reads(p.text)
                && p.piped.is_none_or(|rest| rest.split('|').all(only_reads)),
            is_test: classify_bash(p.text) == BashClass::Test,
        })
        .collect()
}

/// Words before a command that are none of it.
const WRAPPERS: &[&str] = &["sudo", "time", "nohup", "exec"];

/// Runs what its first argument names.
const INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "ruby", "perl", "npx", "uvx", "tsx",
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

/// What one simple command does: its name, the subcommands that name an
/// action (`git push`, `gh pr view`, `npm run lint`), and for an interpreter
/// the script. Empty when nothing names it.
fn part_key(text: &str) -> String {
    let mut words = shell_words(text).into_iter().peekable();
    while let Some(w) = words.peek().copied() {
        if is_env_assignment(w) || WRAPPERS.contains(&w) {
            words.next();
        } else if w == "timeout" {
            words.next();
            while words
                .next_if(|w| w.starts_with(|c: char| c == '-' || c.is_ascii_digit()))
                .is_some()
            {}
        } else {
            break;
        }
    }
    // Never a piece of a value as a name.
    let unnamed = |w: &str| w.contains(['"', '\'', '$', '`', '(', ')', '{', '}']);
    let Some(first) = words.next().filter(|w| !unnamed(w) && *w != "#") else {
        return String::new();
    };
    let name = argv0_name(first);
    if INTERPRETERS.contains(&name.as_str()) {
        let mut words =
            words.skip_while(|w| w.starts_with('-') && !matches!(*w, "-c" | "-m" | "-e"));
        return match words.next().filter(|w| !unnamed(w)) {
            Some("-m") => format!("{name} -m {}", words.next().unwrap_or("")),
            Some(w) => format!("{name} {w}"),
            None => name,
        };
    }
    if first.contains('/') && classify_bash(&name) == BashClass::Explore {
        return name; // a script: what follows it is an argument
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
    out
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
        "Bash" => part_key(command_core(&c.input_summary)),
        name => clip(name, 40),
    }
}

/// What a failed call is called: the first of its commands that does more than
/// look something up, whatever `cd` stands before it. May be empty.
pub fn shape_of(c: &Call) -> String {
    shape(c, |a| !a.is_reading)
}

/// What a call with a large result is called: its test run, else its first
/// command. May be empty.
pub fn output_of(c: &Call) -> String {
    shape(c, |a| a.is_test)
}

/// The first command of a call that `is_it`, else its first.
fn shape(c: &Call, is_it: impl Fn(&Act) -> bool) -> String {
    if c.name != "Bash" {
        return call_shape(c);
    }
    let named = || c.acts.iter().filter(|a| !a.shape.is_empty());
    let found = named().find(|a| is_it(a)).or_else(|| named().next());
    found.map(|a| a.shape.clone()).unwrap_or_default()
}

/// Every action of a failed call. The look-ups between them have no key,
/// unless there is nothing else.
fn keys(c: &Call) -> Vec<String> {
    if c.name != "Bash" {
        return vec![tool_key(c)];
    }
    let has_more = c.acts.iter().any(|a| !a.is_reading);
    let acts = c.acts.iter().filter(|a| !has_more || !a.is_reading);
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
fn done(c: &Call, pushed: &HashSet<i64>) -> Vec<(String, bool)> {
    if c.name != "Bash" {
        return vec![(tool_key(c), true)];
    }
    let is_pushed = c.finished_at.is_some_and(|at| pushed.contains(&at));
    let named = c.acts.iter().filter(|a| !a.key.is_empty());
    named
        .map(|a| {
            // Its own output says so, whatever hid the exit status.
            let is_said = (c.test_marker == TestMarker::Passed && a.is_test)
                || (is_pushed && a.key == "git push");
            // In the background it had only started.
            (a.key.clone(), is_said || (a.is_proven && !c.background))
        })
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
    !c.acts.is_empty() && c.acts.iter().all(|a| a.is_reading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness::{automode_blocked, call, edit};
    use crate::metrics::Pricing;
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
            (shape_of(c), output_of(c))
        };
        let both = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(of("cd /p\ngit push origin x"), both("git push", "git push"));
        assert_eq!(of("git status; rm -rf x"), both("rm", "git status"));
        assert_eq!(
            of("echo go && cargo test -q"),
            both("cargo test", "cargo test")
        );
        assert_eq!(of("ls x"), both("ls", "ls"));
        assert_eq!(of("$X"), both("", ""));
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
        ] {
            acts(cmd);
        }
        // Whole, however long it is.
        let long = format!("cargo build {} && git push", "x".repeat(400));
        let mut s = Told::new();
        s.turn(1, "go").fails(&long).ok("cargo build");
        assert_eq!(s.now(), [Now::Open]);
    }

    #[test]
    fn ten_thousand_failures_in_one_pass() {
        let mut s = Told::new();
        s.turn(1, "go");
        for i in 0..10_000 {
            s.tool("Edit", &format!("/p/{i}.rs"), ERROR);
        }
        for i in 0..10_000 {
            s.tool("Edit", &format!("/p/{i}.rs"), "");
        }
        let from = std::time::Instant::now();
        assert!(all(&s.0).iter().all(|f| f.now == Now::Solved { turn: 1 }));
        assert!(from.elapsed().as_millis() < 1_000, "{:?}", from.elapsed());
    }
}
