//! The words for a failure that is still open, on every page that names one:
//! what it was, why it is open and the prompt that asks Claude for the next
//! step. Tool names, command shapes and file names only: no result and no
//! argument of a command is in them.

use std::collections::HashMap;

use crate::advisor::rules::outcome::{
    error_words, sentence, test_name, DENIED_PROMPT, RUN_TESTS_PROMPT,
};
use crate::coach_page::{Press, TipButton};
use crate::failures::{self, Shape};
use crate::files_page;
use crate::tools::Call;
use crate::transcript::DenialKind;
use crate::ui::files_page::name as shortened;
use crate::ui::State;

/// The most characters of a file's name in a prompt.
pub(crate) const PROMPT_NAME: usize = 60;
/// The most characters of a file's name in a line.
const LINE_NAME: usize = 24;

pub struct Named {
    /// `git push`, `Edit of state.rs`, `A python3 script`, `A command`.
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

fn shape_of(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> Shape {
    let mut shape = failures::shape_of(c);
    if c.name.starts_with("mcp:") && file_names_of(state, files, c).is_none() {
        shape.name = names(state, files, c).swap_remove(0);
    }
    shape
}

pub fn named(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> Named {
    // The shortest for the line; the prompt has room to say which file it is.
    let file = file_names_of(state, files, c);
    let file = file.map(|n| shortened(&n[n.len() - 1..], LINE_NAME));
    let shape = shape_of(state, files, c);
    let name = &shape.name;
    let what = match (&file, name.as_str()) {
        (Some(file), _) => format!("{name} of {file}"),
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
pub fn fix(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> TipButton {
    let on = file_names_of(state, files, c).map(|n| shortened(&n, PROMPT_NAME));
    let (named, file) = (shape_of(state, files, c), on.as_deref());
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
        None => {}
    }
    if let Some(test) = test_name(c).filter(|_| named.is_test) {
        return ask(RUN_TESTS_PROMPT.replace("{test}", &test));
    }
    let words = error_words(c);
    if shape.is_empty() || matches!(words.id, "command_failed" | "other") {
        return ask(format!("{again} and fix what it reports."));
    }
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
