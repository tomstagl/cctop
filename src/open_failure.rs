//! The words for a failure that is still open, on every page that names one:
//! what it was, why it is open and the prompt that asks Claude for the next
//! step. Tool names, command shapes and file names only: no result and no
//! argument of a command is in them.

use std::collections::HashMap;

use crate::advisor::rules::outcome::{
    error_words, sentence, test_name, ErrorWords, DENIED_PROMPT, RUN_TESTS_PROMPT, THE_TESTS,
};
use crate::coach_page::{Press, TipButton};
use crate::failures::{self, Shape};
use crate::files_page;
use crate::phase::{classify_bash, BashClass};
use crate::tools::{call_shape, Call};
use crate::transcript::DenialKind;
use crate::ui::files_page::name as shortened;
use crate::ui::State;

/// The most characters of a file's name in a prompt.
pub(crate) const PROMPT_NAME: usize = 60;
/// The most characters of a file's name in a line.
const LINE_NAME: usize = 24;

pub struct Named {
    /// `git push`, `Edit of state.rs`, `A python3 script`, `A command`,
    /// `A helper`.
    pub what: String,
    /// `denied` or `failed`.
    pub how: &'static str,
    pub is_test: bool,
}

/// How every file of the session is written, on every
/// page.
pub(crate) fn file_names(state: &State) -> HashMap<&str, Vec<String>> {
    let paths: Vec<&str> = state.files.files.keys().map(String::as_str).collect();
    let names = files_page::names(&paths, &state.session.cwd);
    paths.into_iter().zip(names).collect()
}

/// The file a call was about: a `cat` of one file is its read.
pub(crate) fn file_of(c: &Call) -> Option<&str> {
    let is_file = c.name != "Bash" || c.read_only;
    c.path.as_deref().filter(|_| is_file)
}

pub(crate) fn names(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> Vec<String> {
    if let Some(path) = file_of(c) {
        let key = match c.name.as_str() {
            "Bash" => state.files.key_of(path),
            _ => crate::files::plain(path),
        };
        return files.get(key.as_str()).cloned().unwrap_or_else(|| {
            files_page::names(&[&key], &state.session.cwd)
                .pop()
                .unwrap_or_default()
        });
    }
    if let (Some(server), Some(tool)) = (c.name.strip_prefix("mcp:"), &c.mcp_tool) {
        return vec![format!("{server} {tool}"), server.to_string()];
    }
    let shape = failures::output_of(c);
    vec![match shape.as_str() {
        "" => "a command".into(),
        _ => shape,
    }]
}

/// The names of the file that a tool other than Bash was about: the tool alone
/// would not say what is broken.
fn file_names_of(
    state: &State,
    files: &HashMap<&str, Vec<String>>,
    c: &Call,
) -> Option<Vec<String>> {
    file_of(c).filter(|_| c.name != "Bash")?;
    Some(names(state, files, c)).filter(|n| !n.is_empty())
}

type Files<'a> = HashMap<&'a str, Vec<String>>;

fn shape_of(state: &State, files: &Files, c: &Call, left: &[String]) -> Shape {
    let mut shape = failures::shape_of(c, left);
    if c.name.starts_with("mcp:") && file_names_of(state, files, c).is_none() {
        shape.name = names(state, files, c).swap_remove(0);
    }
    shape
}

fn is_helper(c: &Call) -> bool {
    c.name == "Agent"
}

/// `left`: what of a line it is about ([`failures::Cause::left`]); none is all.
pub fn named(state: &State, files: &Files, c: &Call, left: &[String]) -> Named {
    // The shortest for the line; the prompt has room to say which file it is.
    let file = file_names_of(state, files, c);
    let file = file.map(|n| shortened(&n[n.len() - 1..], LINE_NAME));
    let shape = shape_of(state, files, c, left);
    let name = &shape.name;
    let what = match (&file, name.as_str()) {
        (Some(file), _) => format!("{name} of {file}"),
        _ if is_helper(c) => "A helper".into(),
        (None, "") => "A command".into(),
        // `python3` works, what it ran does not.
        (None, _) if shape.is_script => format!("A {name} script"),
        (None, _) => name.clone(),
    };
    Named {
        what,
        how: if c.denial.is_some() {
            "denied"
        } else {
            "failed"
        },
        is_test: shape.is_test,
    }
}

pub(crate) fn button(label: &str, short: &'static str, text: String) -> TipButton {
    TipButton {
        label: label.into(),
        short,
        kind: Press::Fill,
        text,
    }
}

/// What to ask Claude for about an open failure: the advisor's own words
/// where it has some.
pub fn fix(state: &State, files: &Files, c: &Call, left: &[String]) -> TipButton {
    let on = file_names_of(state, files, c).map(|n| shortened(&n, PROMPT_NAME));
    let (named, file) = (shape_of(state, files, c, left), on.as_deref());
    let shape = named.name.as_str();
    // `Run` a command, `Use` a tool; the call itself when its name is not all
    // of it: `npm run` alone does something else.
    let again = match (shape, file) {
        ("", _) => format!("Run the command from turn {} again", c.turn),
        _ if !named.is_whole => {
            format!("Run the `{shape}` command from turn {} again", c.turn)
        }
        (_, Some(file)) => format!("Use `{shape}` on `{file}` again"),
        _ if c.name == "Bash" => format!("Run `{shape}` again"),
        _ => format!("Use `{shape}` again"),
    };
    let again = match is_helper(c) {
        true => format!("Start the helper from turn {} again", c.turn),
        false => again,
    };
    let ask = |text| button("Ask for the fix", "Ask for the fix", text);
    match c.denial {
        Some(DenialKind::PermissionRule) => {
            let it = if shape.is_empty() { "this" } else { shape };
            return button(
                "Ask for another way",
                "Another way",
                DENIED_PROMPT.replace("{shape}", it),
            );
        }
        Some(_) => {
            let label = match shape {
                "git push" => "Push again",
                _ => "Try it again",
            };
            return button(
                label,
                "Try again",
                format!("{again}; I will allow it this time."),
            );
        }
        None if is_helper(c) => {
            return ask(format!(
                "The helper from turn {} failed. Do its work again.",
                c.turn
            ));
        }
        None => {}
    }
    if let Some(test) = test_of(c, &named) {
        return ask(RUN_TESTS_PROMPT.replace("{test}", &test));
    }
    let Some(words) = precise(c, left).filter(|_| !shape.is_empty()) else {
        return ask(format!("{again} and fix what it reports."));
    };
    let on = file.map_or(String::new(), |f| format!(" on `{f}`"));
    let what = match named.is_whole {
        true => format!("`{shape}`"),
        false => format!("The `{shape}` command from turn {}", c.turn),
    };
    ask(format!(
        "{what} failed{on}: {}. {}.",
        words.label,
        sentence(words.fix)
    ))
}

/// What a failed test run is called, `shape` being the part of the line that
/// is still missing.
fn test_of(c: &Call, shape: &Shape) -> Option<String> {
    let name = test_name(c).filter(|_| shape.is_test)?;
    Some(match &shape.name {
        first if *first == call_shape(c) => name,
        other if classify_bash(other) == BashClass::Test => other.clone(),
        _ => THE_TESTS.into(),
    })
}

/// The advisor's words for an error that says what is wrong; none when it may
/// have been about a part of the line that works by now.
fn precise(c: &Call, left: &[String]) -> Option<ErrorWords> {
    Some(error_words(c))
        .filter(|_| !failures::is_rest(c, left))
        .filter(|w| !matches!(w.id, "command_failed" | "other"))
}

/// Why it is open.
pub fn why(c: &Call, left: &[String]) -> &'static str {
    match c.denial {
        Some(DenialKind::PermissionRule) => "denied by your settings",
        Some(_) => "needs your approval",
        None => precise(c, left).map_or("still open", |w| w.label),
    }
}

/// What [`fix`] asks for, in one sentence for the person.
pub fn next(state: &State, files: &Files, c: &Call, left: &[String]) -> String {
    let shape = shape_of(state, files, c, left);
    let what = named(state, files, c, left).what;
    // `git push`, `Edit on state.rs`, `the python3 script`.
    let (it, again) = match shape.name.as_str() {
        _ if is_helper(c) => ("a helper".into(), "start the helper again".to_string()),
        "" => {
            let it = format!("the command from turn {}", c.turn);
            (it.clone(), format!("run {it} again"))
        }
        name if shape.is_script => {
            let it = format!("the {name} script");
            (it.clone(), format!("run {it} again"))
        }
        "git push" => (what, "push again".into()),
        _ if c.name == "Bash" => (what.clone(), format!("run {what} again")),
        _ => {
            let on = what.replacen(" of ", " on ", 1);
            (what, format!("use {on} again"))
        }
    };
    match c.denial {
        Some(DenialKind::PermissionRule) => {
            return format!("ask Claude for another way than {it}.");
        }
        Some(_) => return format!("ask Claude to {again}, and allow it this time."),
        None if is_helper(c) => return "ask Claude to do the helper's work again.".into(),
        None => {}
    }
    if let Some(test) = test_of(c, &shape) {
        return format!("ask Claude to run {test} and fix any failures.");
    }
    match precise(c, left).filter(|_| !shape.name.is_empty()) {
        Some(words) => format!("ask Claude about {it}: {}.", words.label),
        None if shape.name == "git push" => {
            "ask Claude to push again and fix what it reports.".into()
        }
        None => format!("ask Claude to {again} and fix what it reports."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::outcome::ERROR_WORDS;
    use crate::advisor::rules::witness::call;
    use crate::files_page::tests_support::{at, session};

    /// A session whose third turn has one call that ended with an error.
    fn failed(name: &str, input: &str, out: &str, denial: &str) -> State {
        session(3, |s, t| {
            let denial = match denial {
                "" => String::new(),
                d => format!(r#","toolDenialKind":"{d}""#),
            };
            let extra = format!(r#","is_error":true{denial}"#);
            if t == 3 {
                call(s, "c", &at(t, 10), name, input, out, &extra);
            }
        })
    }

    fn sh(cmd: &str, out: &str, denial: &str) -> State {
        let input = serde_json::json!({ "command": cmd }).to_string();
        failed("Bash", &input, out, denial)
    }

    /// What it is called, the sentence and the prompt.
    fn said(s: &State) -> [String; 3] {
        let (files, c) = (file_names(s), &s.tools.calls[0]);
        let n = named(s, &files, c, &[]);
        let what = format!("{} {}", n.what, n.how);
        [what, next(s, &files, c, &[]), fix(s, &files, c, &[]).text]
    }

    const BLOCKED: &str = "automode-blocked";

    /// What is left of a line has neither the error nor the test's name of
    /// what works by now.
    #[test]
    fn the_rest_of_a_line_has_its_own_words() {
        for (line, out, works, want) in [
            (
                "foolint src && git push",
                "Exit code 127 foolint: command not found",
                "foolint src",
                ["git push failed", "push again", "Run `git push` again"],
            ),
            (
                "cargo test && npm test",
                "Exit code 1",
                "cargo test",
                ["npm test failed", "run npm test", "Run npm test"],
            ),
        ] {
            let mut s = sh(line, out, "");
            let input = serde_json::json!({ "command": works }).to_string();
            let later = at(4, 10);
            call(&mut s, "ok", &later, "Bash", &input, "fine", "");
            let open = failures::open_causes(&s);
            let (c, left, files) = (open[0].open.unwrap(), &open[0].left, file_names(&s));
            let n = named(&s, &files, c, left);
            assert_eq!(format!("{} {}", n.what, n.how), want[0]);
            assert_eq!(why(c, left), "still open");
            let text = next(&s, &files, c, left);
            assert!(text.contains(want[1]) && !text.contains(works), "{text}");
            let text = fix(&s, &files, c, left).text;
            assert!(text.contains(want[2]) && !text.contains(works), "{text}");
            // Of the whole line its error says why.
            let is_told = why(c, &[]) != "still open";
            assert_eq!(is_told, out.contains("not found"));
        }
    }

    #[test]
    fn the_next_step_and_the_prompt_agree() {
        let edit = r#"{"file_path":"/p/src/state.rs"}"#;
        let rejected = "Exit code 1 ! [rejected] main (fetch first)";
        for (s, what, next, prompt) in [
            (
                sh("git push", "no", BLOCKED),
                "git push denied",
                "push again, and allow it this time.",
                "Run `git push` again; I will allow it this time.",
            ),
            (
                sh("npm install", "no", BLOCKED),
                "npm install denied",
                "run npm install again, and allow it this time.",
                "Run `npm install` again;",
            ),
            (
                sh("python3 a.py", "no", BLOCKED),
                "A python3 script denied",
                "run the python3 script again, and allow it this time.",
                "Run the `python3` command from turn 3 again;",
            ),
            (
                failed("WebFetch", "{}", "no", BLOCKED),
                "WebFetch denied",
                "use WebFetch again, and allow it this time.",
                "Use `WebFetch` again;",
            ),
            (
                failed("Agent", "{}", "no", BLOCKED),
                "A helper denied",
                "start the helper again, and allow it this time.",
                "Start the helper from turn 3 again; I will allow it this time.",
            ),
            (
                sh("git reset --hard", "no", "permission-rule"),
                "git reset denied",
                "",
                "You can't run `git reset` here",
            ),
            (
                sh("cargo test", "Exit code 101", ""),
                "cargo test failed",
                "run cargo test and fix any failures.",
                "Run cargo test and fix any failures",
            ),
            (
                sh("git push", rejected, ""),
                "git push failed",
                "",
                "`git push` failed: the remote has commits you don't.",
            ),
            (
                failed("Edit", edit, "String to replace not found", ""),
                "Edit of …/state.rs failed",
                "",
                "`Edit` failed on `src/state.rs`: the text to replace",
            ),
            (
                failed("Edit", edit, "odd", ""),
                "Edit of …/state.rs failed",
                "use Edit on …/state.rs again and fix what it reports.",
                "Use `Edit` on `src/state.rs` again and fix",
            ),
            (
                sh("make site", "Exit code 2", ""),
                "make site failed",
                "run make site again and fix what it reports.",
                "Run `make site` again and fix",
            ),
            (
                failed("Agent", "{}", "odd", ""),
                "A helper failed",
                "do the helper's work again.",
                "The helper from turn 3 failed. Do its work again.",
            ),
        ] {
            let [is, sentence, text] = said(&s);
            assert_eq!(is, what);
            if !next.is_empty() {
                assert_eq!(sentence, format!("ask Claude to {next}"));
            }
            assert!(text.starts_with(prompt), "{text}");
            assert!(sentence.starts_with("ask Claude"), "{sentence}");
            assert!(sentence.ends_with('.') && !sentence.contains('`'));
        }
        let [_, rule, _] = said(&sh("git reset --hard", "no", "permission-rule"));
        assert_eq!(rule, "ask Claude for another way than git reset.");
        let [_, push, _] = said(&sh("git push", rejected, ""));
        assert_eq!(
            push,
            "ask Claude about git push: the remote has commits you don't."
        );
    }

    #[test]
    fn a_command_without_a_name() {
        let [what, next, text] = said(&sh("$(cat zebra)", "Exit code 2 zebra", ""));
        assert_eq!(what, "A command failed");
        assert_eq!(
            next,
            "ask Claude to run the command from turn 3 again and fix what it reports."
        );
        assert!(!text.contains("zebra"));
    }

    #[test]
    fn every_precise_error_reads_as_a_sentence() {
        use crate::tools::{ErrorClass, Failure};
        let mut s = sh("git pull", "Exit code 1", "");
        let failures = [
            Failure::NoPr,
            Failure::RejectedNonFf,
            Failure::NoUpstream,
            Failure::MergeConflict,
            Failure::NotLoggedIn,
            Failure::CommandNotFound,
            Failure::NotARepo,
            Failure::PublicKeyRefused,
        ];
        let classes = [
            ErrorClass::FileNotFound,
            ErrorClass::ContentNotFound,
            ErrorClass::EditFailed,
            ErrorClass::FileChanged,
            ErrorClass::FileTooLarge,
            ErrorClass::Timeout,
            ErrorClass::ToolNotFound,
            ErrorClass::UserRejected,
            ErrorClass::Denied,
            ErrorClass::CommandFailed,
            ErrorClass::Other,
        ];
        let failures = failures.map(|f| (Some(f), ErrorClass::CommandFailed));
        let classes = classes.map(|c| (None, c));
        let mut seen = 0;
        for (failure, class) in failures.into_iter().chain(classes) {
            s.tools.calls[0].failure = failure;
            s.tools.calls[0].error_class = Some(class);
            let id = error_words(&s.tools.calls[0]).id;
            let label = ERROR_WORDS.iter().find(|w| w.id == id).unwrap().label;
            let (why, next) = (why(&s.tools.calls[0], &[]), &said(&s)[1]);
            seen += 1;
            if matches!(id, "command_failed" | "other") {
                assert_eq!(why, "still open");
                assert_eq!(
                    next,
                    "ask Claude to run git pull again and fix what it reports."
                );
            } else {
                assert_eq!(why, label);
                assert_eq!(*next, format!("ask Claude about git pull: {label}."));
            }
        }
        assert_eq!(seen, ERROR_WORDS.len());
        assert_eq!(
            why(&sh("x", "no", BLOCKED).tools.calls[0], &[]),
            "needs your approval"
        );
        let rule = sh("x", "no", "permission-rule");
        assert_eq!(why(&rule.tools.calls[0], &[]), "denied by your settings");
    }
}
