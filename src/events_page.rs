//! The Events page (#92): when trouble began, what made it good and what is
//! still open. Words are finished here, geometry is the surfaces'
//! (`src/ui/events_page.rs`, `plugin/hooks/views/events-page.tsx`). Which
//! failure is open is `crate::failures`' word (metric `open_failures`).
//! Command shapes, tool and file names, counts and times only: no prompt, no
//! output, no argument of a command.

use std::cmp::Reverse;
use std::collections::HashMap;

use serde::Serialize;

use crate::coach_page::TipButton;
use crate::events::CAPACITY;
use crate::failures::{self, Cause, Now};
use crate::open_failure::{self, file_names, named, Named};
use crate::tools::Call;
use crate::transcript::TestMarker;
use crate::ui::fmt::clock_from;
use crate::ui::timeline::NOTES;
use crate::ui::State;

/// The cells of the headline's one row in a pane of 62 columns.
const HEADLINE: usize = 60;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EventsPage {
    /// All there is to say before the first tool call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<&'static str>,
    pub headline: String,
    /// Over the chart; without one there is no chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<Caption>,
    /// The tool calls of each turn, turn 1 first.
    pub turns: Vec<Calls>,
    /// What a line leads to, at most [`NOTES`], by turn.
    pub notes: Vec<Happened>,
    /// How many have no line: one sentence, however many they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// What to do about the newest that is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
    /// The button that opens the log, long and short.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<[String; 2]>,
}

/// Long and short.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Caption {
    pub one: [&'static str; 2],
    /// Where `{n}` turns share a bar.
    pub shared: [&'static str; 2],
    /// What the other colours are, each only where a turn has it.
    pub keys: Vec<Key>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Key {
    /// `solved` or `open`: a part of a bar.
    pub paint: &'static str,
    pub words: [&'static str; 2],
}

/// All calls of a turn, and those of them that failed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Calls {
    pub calls: usize,
    #[serde(skip_serializing_if = "is_none")]
    pub solved: usize,
    #[serde(skip_serializing_if = "is_none")]
    pub open: usize,
}

fn is_none(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Happened {
    pub turn: usize,
    pub state: Stand,
    /// `git push denied`, longest first.
    pub names: Vec<String>,
    /// When, and why or by what; long and short.
    pub said: [String; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    Open,
    /// A failure that was made good.
    Solved,
    /// What made it good.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Next {
    pub text: String,
    /// Puts the prompt in the box; never sends it.
    pub button: TipButton,
}

/// The failures that one call made good.
struct Fix<'a> {
    by: &'a Call,
    by_ms: Option<i64>,
    /// The one that failed last first.
    causes: Vec<&'a Cause<'a>>,
}

struct Words<'a> {
    state: &'a State,
    files: HashMap<&'a str, Vec<String>>,
    /// The newest line's time.
    newest: i64,
}

pub fn page(state: &State) -> EventsPage {
    let calls = &state.tools.calls;
    let log = log(state.events.len());
    if calls.is_empty() {
        return EventsPage {
            empty: Some(match state.agg.turns.is_empty() {
                true => "turn 1 has not started yet",
                false => "no tool calls yet",
            }),
            log,
            ..EventsPage::default()
        };
    }
    let all = failures::all(state);
    let causes = failures::grouped(&all);
    let last = calls.iter().map(|c| c.turn).max().unwrap_or(0);
    let mut turns = vec![Calls::default(); last.max(state.agg.turns.len()).max(1)];
    for c in calls {
        turns[c.turn.max(1) - 1].calls += 1;
    }
    for f in &all {
        let t = &mut turns[f.call.turn.max(1) - 1];
        match f.now {
            Now::Open => t.open += 1,
            Now::Solved { .. } => t.solved += 1,
            Now::Over => {}
        }
    }
    let w = Words {
        state,
        files: file_names(state),
        newest: state.last_line_at_ms.unwrap_or(0),
    };
    let mut open: Vec<&Cause> = causes.iter().filter(|c| c.open.is_some()).collect();
    open.sort_by_key(|c| Reverse(c.open_at));
    let solved = causes.len() - open.len();
    // With the call it is about, for the order.
    let mut notes: Vec<(usize, Happened)> = Vec::new();
    notes.extend(open.iter().take(NOTES).map(|c| (c.open_at, w.open(c))));
    let fix = latest(&causes).filter(|_| notes.len() < NOTES);
    let told = fix.as_ref().map_or(0, |f| f.causes.len());
    if let Some(f) = &fix {
        if f.causes.iter().all(|c| newest(c).turn == f.by.turn) {
            notes.push((f.causes[0].by_at, w.at_once(f)));
        } else {
            let has_room = notes.len() + 1 < NOTES;
            if has_room {
                notes.push((0, w.solved(f)));
            }
            notes.push((f.causes[0].by_at, w.fixed(f, has_room)));
        }
    }
    notes.sort_by_key(|(at, n)| (n.turn, *at));
    let notes = notes.into_iter().map(|(_, n)| n).collect();
    EventsPage {
        empty: None,
        headline: headline(&all, &w, &open),
        caption: Some(caption(&turns)),
        more: more(open.len().saturating_sub(NOTES), solved - told),
        next: { open.first() }
            .and_then(|o| Some((o.open?, &o.left)))
            .map(|(c, left)| Next {
                text: open_failure::next(state, &w.files, c, left),
                button: TipButton {
                    label: "Put the prompt in the box".into(),
                    short: "Put in the box",
                    ..open_failure::fix(state, &w.files, c, left)
                },
            }),
        turns,
        notes,
        log,
    }
}

fn log(events: usize) -> Option<[String; 2]> {
    Some(match events {
        0 => return None,
        1 => ["1 event".into(), "1 event".into()],
        // Older ones are gone.
        CAPACITY => [
            format!("The newest {CAPACITY} events"),
            format!("Newest {CAPACITY}"),
        ],
        n => [format!("All {n} events"), format!("{n} events")],
    })
}

fn caption(turns: &[Calls]) -> Caption {
    let has = |of: fn(&Calls) -> usize| turns.iter().any(|t| of(t) > 0);
    let solved = has(|t| t.solved).then_some(Key {
        paint: "solved",
        words: ["failed, solved", "solved"],
    });
    let open = has(|t| t.open).then_some(Key {
        paint: "open",
        words: ["failed, open", "open"],
    });
    Caption {
        one: ["Tool calls in each turn.", "Calls in each turn."],
        shared: ["Tool calls, {n} turns to a bar.", "Calls, {n} turns a bar."],
        keys: solved.into_iter().chain(open).collect(),
    }
}

fn headline(all: &[failures::Failed], w: &Words, open: &[&Cause]) -> String {
    if all.is_empty() {
        return "No tool call has failed".into();
    }
    let trouble = all.iter().filter(|f| f.now != Now::Over);
    let first = trouble.map(|f| f.call.turn).min().filter(|t| *t > 1);
    let of = |still: &str| match first {
        Some(first) => format!("Fine until turn {first}; {still}"),
        None => crate::advisor::rules::outcome::sentence(still),
    };
    match open {
        [] => of("nothing is still open"),
        [one] => {
            let what = w.of(one).what;
            let what = inside(&what);
            let long = of(&format!("one thing is still open: {what}"));
            // Its own line has the whole name.
            [long, of(&format!("still open: {what}"))]
                .into_iter()
                .find(|s| s.chars().count() <= HEADLINE)
                .unwrap_or_else(|| of("one thing is still open"))
        }
        many => of(&format!("{} things are still open", many.len())),
    }
}

/// A name in the middle of a sentence: `a helper`.
fn inside(what: &str) -> String {
    match what.strip_prefix("A ") {
        Some(rest) => format!("a {rest}"),
        None => what.to_string(),
    }
}

/// Counted, never left out without a word.
fn more(open: usize, solved: usize) -> Option<String> {
    Some(match (open, solved) {
        (0, 0) => return None,
        (0, 1) => "and 1 more, solved".into(),
        (0, n) => format!("and {n} more, all solved"),
        (n, 0) => format!("and {n} more still open"),
        (n, s) => format!("and {n} more still open, {s} solved"),
    })
}

/// What was made good last, with everything the same call made good.
fn latest<'a>(causes: &'a [Cause<'a>]) -> Option<Fix<'a>> {
    let solved = || causes.iter().filter(|c| c.open.is_none());
    let by_at = solved().map(|c| c.by_at).max()?;
    let causes: Vec<&Cause> = solved().filter(|c| c.by_at == by_at).collect();
    Some(Fix {
        by: causes[0].by?,
        by_ms: causes[0].by_ms,
        causes,
    })
}

/// The call that failed last.
fn newest<'a>(c: &Cause<'a>) -> &'a Call {
    c.calls[c.calls.len() - 1]
}

impl Words<'_> {
    /// What is open of it, or was made good last.
    fn of(&self, cause: &Cause) -> Named {
        let c = cause.open.unwrap_or(newest(cause));
        named(self.state, &self.files, c, &cause.left)
    }

    fn clock(&self, ms: Option<i64>) -> String {
        ms.map(|ms| clock_from(ms, self.newest)).unwrap_or_default()
    }

    /// `14:04 and 14:05`: the second with its day only where that is another.
    fn both(&self, first: Option<i64>, second: Option<i64>) -> String {
        let (a, b) = (self.clock(first), self.clock(second));
        match first.zip(second) {
            Some(_) if a == b => a,
            Some((first, second)) => format!("{a} and {}", clock_from(second, first)),
            None => format!("{a}{b}"),
        }
    }

    /// `14:04`, `14:04 and 14:05`, `28 times, last 14:04`.
    fn times(&self, times: &[Option<i64>]) -> String {
        let last = self.clock(times.last().copied().flatten());
        match times {
            [_] => last,
            [first, second] if self.clock(*first) != last => self.both(*first, *second),
            _ => format!("{} times, last {last}", times.len()),
        }
    }

    fn open(&self, cause: &Cause) -> Happened {
        let c = cause.open.unwrap_or(newest(cause));
        let i = cause.calls.iter().position(|o| o.id == c.id);
        let at = self.clock(i.and_then(|i| cause.times[i]));
        let n = self.of(cause);
        let why = open_failure::why(c);
        let when = match cause.open_times {
            1 => at,
            n => format!("{n} times, last {at}"),
        };
        Happened {
            turn: c.turn,
            state: Stand::Open,
            names: vec![format!("{} {}", n.what, n.how)],
            said: [format!("{when}, {why}"), when],
        }
    }

    /// `cargo test and a helper failed`, longest first.
    fn failed(&self, f: &Fix) -> Vec<String> {
        let all: Vec<Named> = f.causes.iter().map(|c| self.of(c)).collect();
        let first = &all[0];
        let is_alike = all.iter().all(|n| n.how == first.how);
        match &all[..] {
            [_] => vec![format!("{} {}", first.what, first.how)],
            [_, other] if is_alike => {
                let both = format!("{} and {} {}", first.what, inside(&other.what), first.how);
                vec![both, format!("2 things {}", first.how)]
            }
            [_, rest @ ..] if is_alike => {
                let some = format!("{} and {} more {}", first.what, rest.len(), first.how);
                vec![some, format!("{} things {}", all.len(), first.how)]
            }
            [_, rest @ ..] => vec![
                format!("{} {} and {} more", first.what, first.how, rest.len()),
                format!("{} things failed", all.len()),
            ],
            [] => Vec::new(),
        }
    }

    /// What the call that worked is called, and the word for it.
    fn worked(&self, f: &Fix) -> (String, &'static str) {
        let is_helper = |c: &Call| c.name == "Agent";
        // A helper is made good by something else than itself.
        let own = f.causes.iter().copied();
        let own = own.filter(|c| is_helper(newest(c)) == is_helper(f.by));
        let own: Vec<&Cause> = own.collect();
        let what = match own[..] {
            [] => named(self.state, &self.files, f.by, &[]).what,
            [one] => self.of(one).what,
            [one, two] => {
                let two = self.of(two).what;
                format!("{} and {}", self.of(one).what, inside(&two))
            }
            [one, ..] => format!("{} and {} more", self.of(one).what, own.len() - 1),
        };
        let has_passed = f.by.is_confirmed_test() && f.by.test_marker == TestMarker::Passed;
        let is_test = own.iter().all(|c| self.of(c).is_test);
        let is_denied = !own.is_empty() && own.iter().all(|c| newest(c).denial.is_some());
        let how = match () {
            _ if is_denied => "went through",
            _ if has_passed && is_test => "passed",
            _ if is_helper(f.by) => "finished",
            _ => "worked",
        };
        (what, how)
    }

    /// The commit that followed in the same turn.
    fn commit(&self, f: &Fix) -> Option<i64> {
        let mut commits = self.state.tools.commits.iter();
        let is_after = |at: i64| f.by_ms.is_some_and(|by| at > by);
        let found = commits.find(|(at, _, turn)| *turn == f.by.turn && is_after(*at));
        found.map(|(at, ..)| *at)
    }

    /// What failed in an earlier turn than it was made good.
    fn solved(&self, f: &Fix) -> Happened {
        let mut times: Vec<Option<i64>> = f.causes.iter().flat_map(|c| c.times.clone()).collect();
        times.sort_unstable();
        let when = self.times(&times);
        // The last turn before it was made good, where there is one.
        let turns = f.causes.iter().map(|c| newest(c).turn);
        let turn = turns.filter(|t| *t < f.by.turn).max();
        Happened {
            turn: turn.unwrap_or(f.by.turn),
            state: Stand::Solved,
            names: self.failed(f),
            said: [
                format!("{when}, solved in turn {}", f.by.turn),
                format!("{when}, solved"),
            ],
        }
    }

    /// `is_told`: the failure has a line of its own.
    fn fixed(&self, f: &Fix, is_told: bool) -> Happened {
        let (what, how) = self.worked(f);
        let at = self.clock(f.by_ms);
        let commit = self.commit(f);
        let then = commit.map_or("", |_| ", then a commit");
        let when = match commit {
            Some(_) => self.both(f.by_ms, commit),
            None => at,
        };
        let failed: usize = f.causes.iter().map(|c| c.calls.len()).sum();
        let first = newest(f.causes[0]);
        let after = match failed {
            _ if is_told => String::new(),
            1 => {
                let n = self.of(f.causes[0]);
                let it = if n.what == what {
                    "it"
                } else {
                    &inside(&n.what)
                };
                let was = if n.how == "denied" {
                    "was denied"
                } else {
                    n.how
                };
                format!(", after {it} {was} in turn {}", first.turn)
            }
            n => format!(", after {n} failures"),
        };
        Happened {
            turn: f.by.turn,
            state: Stand::Fixed,
            names: vec![format!("{what} {how}{then}")],
            said: [format!("{when}{after}"), when],
        }
    }

    /// What failed and was made good in one turn is one thing to say.
    fn at_once(&self, f: &Fix) -> Happened {
        let (what, how) = self.worked(f);
        let is_own = f.causes.len() == 1 && self.of(f.causes[0]).what == what;
        let failed = self.failed(f);
        let names = failed.iter().map(|n| match is_own {
            true => format!("{n}, then {how}"),
            false => format!("{n}, then {} {how}", inside(&what)),
        });
        let mut times: Vec<Option<i64>> = f.causes.iter().flat_map(|c| c.times.clone()).collect();
        times.sort_unstable();
        let at = self.clock(f.by_ms);
        let said = match times.len() {
            1 => [self.both(times[0], f.by_ms), at],
            n => {
                let last = self.clock(times[n - 1]);
                [
                    format!("{n} times, last {last}, solved {at}"),
                    format!("{n} times, solved {at}"),
                ]
            }
        };
        Happened {
            turn: f.by.turn,
            state: Stand::Fixed,
            names: names.collect(),
            said,
        }
    }
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::fixtures::{prompt, response};
    use crate::advisor::rules::witness::{automode_blocked, bash, call};
    use crate::files_page::tests_support::{at, session, touch};
    use crate::metrics::cost::parse_ts_ms;
    use crate::metrics::Pricing;
    pub use crate::tools_page::tests_support::{blocked, fails, tests_ran};
    use crate::transcript::Line;
    use crate::ui::State;

    /// The calls of each turn of the drawing, and the minute after 13:00 at
    /// which it began.
    const TURNS: [(usize, usize); 14] = [
        (4, 2),
        (6, 5),
        (9, 9),
        (7, 14),
        (11, 20),
        (8, 26),
        (10, 31),
        (9, 38),
        (12, 45),
        (6, 53),
        (13, 58),
        (11, 71),
        (12, 77),
        (10, 80),
    ];

    /// `sec` seconds after minute `min` past 13:00.
    fn clock(min: usize, sec: usize) -> String {
        let s = min * 60 + sec;
        let (h, m, s) = (13 + s / 3600, s / 60 % 60, s % 60);
        format!("2026-01-01T{h:02}:{m:02}:{s:02}.000Z")
    }

    pub const FAILED: &str = "test result: FAILED. 1 passed; 2 failed";
    pub const PASSED: &str = "3 passed, 0 failed";

    /// An `Agent` call that only started its helper `id`.
    pub fn starts_helper(s: &mut State, id: &str, ts: &str) {
        let extra = format!(
            r#","toolUseResult":{{"isAsync":true,"status":"async_launched","agentId":"{id}"}}"#
        );
        let input = r#"{"description":"zebra","prompt":"zebra"}"#;
        call(s, &format!("agent-{id}"), ts, "Agent", input, "x", &extra);
    }

    /// The helper's task notification, while a turn runs.
    pub fn helper_ends(s: &mut State, id: &str, ts: &str, status: &str) {
        let text = format!("<task-notification><task-id>{id}</task-id><status>{status}</status><summary>zebra</summary><result>zebra</result></task-notification>");
        let line = serde_json::json!({"type": "queue-operation", "operation": "enqueue", "timestamp": ts, "content": text});
        s.apply(&Line::parse(&line.to_string()).unwrap());
    }

    pub fn commits(s: &mut State, ts: &str) {
        let done = r#","toolUseResult":{"stdout":"1 file changed","stderr":"","interrupted":false,"gitOperation":{"commit":{"sha":"abc1234","kind":"committed","branch":"main"}}}"#;
        let input = r#"{"command":"git commit -m zebra"}"#;
        let id = format!("c{}", s.tools.calls.len());
        call(s, &id, ts, "Bash", input, "1 file changed", done);
    }

    /// The drawing's session: 128 calls in 14 turns, the tests and a helper
    /// failed in turn 11, the tests passed before a commit in turn 12, and
    /// auto mode blocked a push in turn 13.
    pub fn drawing() -> State {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = true;
        s.session.cwd = "/p".into();
        for (i, (calls, min)) in TURNS.into_iter().enumerate() {
            let t = i + 1;
            s.apply(&prompt(&clock(min, 0)));
            let news = match t {
                11 | 12 => 2,
                13 => 1,
                _ => 0,
            };
            for n in 0..calls - news {
                let input = format!(r#"{{"file_path":"/p/src/part{}.rs"}}"#, n % 7);
                let id = format!("c{}", s.tools.calls.len());
                call(&mut s, &id, &clock(min, 5 + n), "Read", &input, "fn", "");
            }
            match t {
                11 => {
                    starts_helper(&mut s, "a1", &clock(63, 0));
                    let error = r#","is_error":true"#;
                    bash(&mut s, "t1", &clock(64, 10), "cargo test", FAILED, error);
                    helper_ends(&mut s, "a1", &clock(65, 20), "failed");
                }
                12 => {
                    bash(&mut s, "t2", &clock(75, 10), "cargo test", PASSED, "");
                    commits(&mut s, &clock(76, 5));
                }
                13 => automode_blocked(&mut s, "p1", &clock(79, 30), "git push"),
                _ => {}
            }
            let end = clock(min + 1, 55).max(clock(TURNS.get(t).map_or(81, |n| n.1), 0));
            s.apply(&response(&format!("m{t}"), &end, 5, 500, 50_000));
        }
        s.now_ms = parse_ts_ms(&clock(83, 0)).unwrap();
        s.clock_override = true;
        s
    }

    /// Some reads in every turn, so that a bar is more than its news.
    fn reads(s: &mut State, t: usize) {
        for i in 0..2 + t % 4 {
            touch(s, t, "Read", &format!("src/part{i}.rs"), 200);
        }
    }

    /// Nothing failed.
    pub fn none() -> State {
        session(5, reads)
    }

    /// One failure that nobody tried again.
    pub fn one() -> State {
        session(5, |s, t| {
            reads(s, t);
            if t == 2 {
                fails(s, t, "npm test", "Exit code 1");
            }
        })
    }

    /// A failure solved in the turn it happened in.
    pub fn same_turn() -> State {
        session(5, |s, t| {
            reads(s, t);
            if t == 3 {
                fails(s, t, "cargo test", FAILED);
                bash(s, "ok", &at(t, 50), "cargo test", PASSED, "");
            }
        })
    }

    /// Three open ones: a blocked push, a failed build and a failed edit.
    pub fn three() -> State {
        session(9, |s, t| {
            reads(s, t);
            match t {
                2 => {
                    let input = r#"{"file_path":"/p/src/state.rs"}"#;
                    let error = r#","is_error":true"#;
                    let said = "String to replace not found";
                    call(s, "e", &at(t, 40), "Edit", input, said, error);
                }
                5 => fails(s, t, "npm run build", "Exit code 2"),
                8 => blocked(s, t, "git push"),
                _ => {}
            }
        })
    }

    /// Fifty failures of five causes; two causes are open.
    pub fn fifty() -> State {
        session(40, |s, t| {
            reads(s, t);
            let edit = |s: &mut State, extra: &str| {
                let input = r#"{"file_path":"/p/src/state.rs"}"#;
                let id = format!("c{}", s.tools.calls.len());
                let said = "String to replace not found";
                call(s, &id, &at(t, 30), "Edit", input, said, extra);
            };
            match t {
                2..=5 => fails(s, t, "npm run lint", "Exit code 1"),
                6 => bash(s, "lint", &at(t, 40), "npm run lint", "fine", ""),
                7..=17 => edit(s, r#","is_error":true"#),
                18 => edit(s, ""),
                _ => {}
            }
            match t {
                8..=35 => fails(s, t, "cargo test", FAILED),
                36 => tests_ran(s, t, 10),
                37..=39 => fails(s, t, "npm install", "Exit code 1"),
                _ => {}
            }
            if t > 36 {
                blocked(s, t, "git push");
            }
        })
    }

    /// `part-ab`: another one for each `n` below 676.
    pub fn word(n: usize) -> String {
        let letter = |n: usize| (b'a' + (n % 26) as u8) as char;
        format!("part-{}{}", letter(n / 26), letter(n))
    }

    /// Fifty commands that failed, each another one, and none tried again.
    pub fn fifty_open() -> State {
        session(25, |s, t| {
            for n in [2 * t - 1, 2 * t] {
                fails(s, t, &format!("make {}", word(n)), "Exit code 2");
            }
        })
    }

    /// 120 turns: a failure in turn 3 made good in turn 4, one in turn 60 and
    /// a push that was blocked in turn 118.
    pub fn long() -> State {
        session(120, |s, t| {
            reads(s, t);
            match t {
                3 => fails(s, t, "cargo test", FAILED),
                4 => tests_ran(s, t, 10),
                60 => fails(s, t, "npm run build", "Exit code 2"),
                118 => blocked(s, t, "git push"),
                _ => {}
            }
        })
    }

    /// No turn.
    pub fn start() -> State {
        session(0, |_, _| {})
    }

    /// A turn without a call.
    pub fn waiting() -> State {
        session(1, |_, _| {})
    }

    /// Every made-up session, by its name.
    pub fn made_up() -> Vec<(&'static str, State)> {
        vec![
            ("drawing", drawing()),
            ("none", none()),
            ("one", one()),
            ("same_turn", same_turn()),
            ("three", three()),
            ("fifty", fifty()),
            ("fifty_open", fifty_open()),
            ("long", long()),
            ("start", start()),
            ("waiting", waiting()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::witness::{bash, call};
    use crate::files_page::tests_support::{at, session, touch};

    /// Every note as `name: said`, by its state.
    fn told(all: &[Happened]) -> Vec<(usize, Stand, String)> {
        let of = |n: &Happened| (n.turn, n.state, format!("{}: {}", n.names[0], n.said[0]));
        all.iter().map(of).collect()
    }

    fn note(turn: usize, state: Stand, text: &str) -> (usize, Stand, String) {
        (turn, state, text.to_string())
    }

    #[test]
    fn the_page_is_the_drawings() {
        let s = drawing();
        let p = page(&s);
        assert_eq!(
            p.headline,
            "Fine until turn 11; one thing is still open: git push"
        );
        let caption = p.caption.as_ref().unwrap();
        assert_eq!(caption.one[0], "Tool calls in each turn.");
        let keys: Vec<_> = caption.keys.iter().map(|k| (k.paint, k.words[0])).collect();
        assert_eq!(
            keys,
            [("solved", "failed, solved"), ("open", "failed, open")]
        );
        let calls: Vec<usize> = p.turns.iter().map(|t| t.calls).collect();
        assert_eq!(calls, [4, 6, 9, 7, 11, 8, 10, 9, 12, 6, 13, 11, 12, 10]);
        let of = |calls, solved, open| Calls {
            calls,
            solved,
            open,
        };
        assert_eq!(p.turns[10], of(13, 2, 0));
        assert_eq!(p.turns[11], of(11, 0, 0));
        assert_eq!(p.turns[12], of(12, 0, 1));
        assert_eq!(
            told(&p.notes),
            [
                note(
                    11,
                    Stand::Solved,
                    "cargo test and a helper failed: 14:04 and 14:05, solved in turn 12"
                ),
                note(
                    12,
                    Stand::Fixed,
                    "cargo test passed, then a commit: 14:15 and 14:16"
                ),
                note(
                    13,
                    Stand::Open,
                    "git push denied: 14:19, needs your approval"
                ),
            ]
        );
        assert!(p.more.is_none() && p.empty.is_none());
        let next = p.next.unwrap();
        assert_eq!(
            next.text,
            "ask Claude to push again, and allow it this time."
        );
        assert_eq!(next.button.label, "Put the prompt in the box");
        assert_eq!(
            next.button.text,
            "Run `git push` again; I will allow it this time."
        );
        let n = s.events.len();
        assert_eq!(p.log.unwrap()[0], format!("All {n} events"));
    }

    #[test]
    fn no_failure() {
        let p = page(&none());
        assert_eq!(p.headline, "No tool call has failed");
        assert!(p.caption.unwrap().keys.is_empty());
        assert!(p.notes.is_empty());
        assert!(p.more.is_none() && p.next.is_none());
        assert_eq!(p.turns.len(), 5);
        assert!(p.log.is_some());
    }

    #[test]
    fn one_failure() {
        let p = page(&one());
        assert_eq!(
            p.headline,
            "Fine until turn 2; one thing is still open: npm test"
        );
        assert_eq!(
            told(&p.notes),
            [note(2, Stand::Open, "npm test failed: 10:02, still open")]
        );
        assert!(p.next.is_some());
        let later = session(4, |s, t| match t {
            2 => fails(s, t, "npm test", "Exit code 1"),
            4 => bash(s, "ok", &at(t, 9), "npm test", "Tests: 4 passed", ""),
            _ => {}
        });
        let p = page(&later);
        assert_eq!(p.headline, "Fine until turn 2; nothing is still open");
        assert!(p.next.is_none());
        assert_eq!(
            told(&p.notes),
            [
                note(2, Stand::Solved, "npm test failed: 10:02, solved in turn 4"),
                note(4, Stand::Fixed, "npm test passed: 10:04"),
            ]
        );
        let p = page(&same_turn());
        assert_eq!(p.headline, "Fine until turn 3; nothing is still open");
        assert_eq!(
            told(&p.notes),
            [note(
                3,
                Stand::Fixed,
                "cargo test failed, then passed: 10:03"
            )]
        );
        assert_eq!(p.more, None);
    }

    /// An exit status of 0 is no test that passed.
    #[test]
    fn passed_is_said_of_a_confirmed_run_only() {
        for (out, how) in [
            ("test result: ok. 0 passed; 0 failed", "worked"),
            ("fine", "worked"),
            (PASSED, "passed"),
        ] {
            let s = session(3, |s, t| match t {
                1 => fails(s, t, "cargo test", "Exit code 101"),
                2 => bash(s, "ok", &at(t, 9), "cargo test", out, ""),
                _ => {}
            });
            assert_eq!(page(&s).notes[1].names, [format!("cargo test {how}")]);
        }
    }

    #[test]
    fn what_made_it_good_has_its_own_word() {
        let of = |more: &dyn Fn(&mut State)| {
            let s = session(3, |s, t| match t {
                1 => blocked(s, t, "git push"),
                2 => more(s),
                _ => {}
            });
            page(&s).notes.pop().unwrap()
        };
        let push = of(&|s| bash(s, "ok", &at(2, 9), "git push", "ok", ""));
        assert_eq!(push.names, ["git push went through"]);
        let helper = session(3, |s, t| match t {
            1 => {
                starts_helper(s, "a1", &at(t, 1));
                helper_ends(s, "a1", &at(t, 30), "failed");
            }
            2 => {
                starts_helper(s, "a2", &at(t, 1));
                helper_ends(s, "a2", &at(t, 50), "completed");
            }
            _ => {}
        });
        let p = page(&helper);
        assert_eq!(
            told(&p.notes),
            [
                note(1, Stand::Solved, "A helper failed: 10:01, solved in turn 2"),
                note(2, Stand::Fixed, "A helper finished: 10:02"),
            ]
        );
        assert_eq!(p.headline, "Nothing is still open");
    }

    #[test]
    fn three_failures() {
        let p = page(&three());
        assert_eq!(p.headline, "Fine until turn 2; 3 things are still open");
        assert_eq!(
            told(&p.notes),
            [
                note(
                    2,
                    Stand::Open,
                    "Edit of …/state.rs failed: 10:02, the text to replace has changed"
                ),
                note(5, Stand::Open, "npm run build failed: 10:05, still open"),
                note(
                    8,
                    Stand::Open,
                    "git push denied: 10:08, needs your approval"
                ),
            ]
        );
        assert!(p.more.is_none());
        let two = session(9, |s, t| match t {
            2 => fails(s, t, "npm run lint", "Exit code 1"),
            3 => bash(s, "ok", &at(t, 9), "npm run lint", "fine", ""),
            5 => fails(s, t, "npm run build", "Exit code 2"),
            8 => blocked(s, t, "git push"),
            _ => {}
        });
        let p = page(&two);
        assert_eq!(p.headline, "Fine until turn 2; 2 things are still open");
        assert_eq!(
            told(&p.notes)[0],
            note(
                3,
                Stand::Fixed,
                "npm run lint worked: 10:03, after it failed in turn 2"
            )
        );
        assert_eq!(p.more, None);
    }

    #[test]
    fn fifty_failures_are_not_fifty_lines() {
        let s = fifty();
        let failed = failures::all(&s);
        assert_eq!(failed.len(), 50);
        let p = page(&s);
        assert_eq!(p.headline, "Fine until turn 2; 2 things are still open");
        assert_eq!(
            told(&p.notes),
            [
                note(
                    36,
                    Stand::Fixed,
                    "cargo test passed: 10:36, after 28 failures"
                ),
                note(
                    39,
                    Stand::Open,
                    "npm install failed: 3 times, last 10:39, still open"
                ),
                note(
                    40,
                    Stand::Open,
                    "git push denied: 4 times, last 10:40, needs your approval"
                ),
            ]
        );
        assert_eq!(p.more.as_deref(), Some("and 2 more, all solved"));
        let p = page(&fifty_open());
        assert_eq!(p.headline, "50 things are still open");
        assert_eq!(p.notes.len(), 3);
        assert_eq!(p.more.as_deref(), Some("and 47 more still open"));
    }

    /// A denial is no failure of the command, and the time is the open one's.
    #[test]
    fn an_open_one_counts_its_own_kind_up_to_itself() {
        let of = |cmd: &str, denied: usize, failed: usize| {
            let s = session(4, |s, t| match t {
                _ if t == denied => blocked(s, t, cmd),
                _ if t == failed => fails(s, t, cmd, "Exit code 1"),
                4 => bash(s, "p", &at(t, 9), &format!("{cmd} | tail -3"), "x", ""),
                _ => {}
            });
            told(&page(&s).notes)
        };
        assert_eq!(
            of("git push", 3, 2),
            [note(2, Stand::Open, "git push failed: 10:02, still open")]
        );
        assert_eq!(
            of("cargo build", 2, 3),
            [note(
                3,
                Stand::Open,
                "cargo build failed: 10:03, still open"
            )]
        );
    }

    /// The first of them failed long before the turn that made both good.
    #[test]
    fn one_fix_for_two_turns_names_the_earlier_one() {
        let s = session(9, |s, t| match t {
            1 => fails(s, t, "cargo build", "Exit code 1"),
            9 => {
                fails(s, t, "cargo clippy", "Exit code 1");
                let both = "cargo clippy && cargo build";
                bash(s, "ok", &at(t, 55), both, "fine", "");
            }
            _ => {}
        });
        let notes = page(&s).notes;
        let turns: Vec<_> = notes.iter().map(|n| (n.turn, n.state)).collect();
        assert_eq!(turns, [(1, Stand::Solved), (9, Stand::Fixed)]);
        assert_eq!(notes[0].names[0], "cargo clippy and cargo build failed");
    }

    #[test]
    fn a_full_log_is_not_all_there_was() {
        let [long, short] = log(CAPACITY).unwrap();
        assert_eq!(long, format!("The newest {CAPACITY} events"));
        assert_eq!(short, format!("Newest {CAPACITY}"));
    }

    #[test]
    fn every_cause_is_named_or_counted() {
        for open in 0..=9 {
            for solved in 0..=4 {
                let s = session(2 + open + solved, |s, t| {
                    touch(s, t, "Read", "a.rs", 10);
                    if t <= solved {
                        fails(s, t, &format!("make {}", word(t)), "Exit code 2");
                    } else if t <= solved + open {
                        fails(s, t, &format!("make {}", word(100 + t)), "Exit code 2");
                    }
                    if t > 1 && t <= solved + 1 {
                        let cmd = format!("make {}", word(t - 1));
                        bash(s, &format!("f{t}"), &at(t, 55), &cmd, "fine", "");
                    }
                });
                let p = page(&s);
                let name = format!("{open} open, {solved} solved");
                assert!(p.notes.len() <= NOTES, "{name}");
                let more = p.more.clone().unwrap_or_default();
                let n = |word: &str| -> usize {
                    let words: Vec<&str> = more.split([' ', ',']).collect();
                    let at = words.iter().rposition(|w| *w == word);
                    let is_number = |i: usize| words[i].parse().ok();
                    at.and_then(|at| (0..at).rev().find_map(is_number))
                        .unwrap_or(0)
                };
                let shown = p.notes.iter();
                let shown_open = shown.filter(|n| n.state == Stand::Open).count();
                assert_eq!(shown_open + n("open"), open, "{name}: {more}");
                let fixed = p.notes.iter().filter(|n| n.state == Stand::Fixed).count();
                assert_eq!(fixed + n("solved"), solved, "{name}: {more}");
                assert!(fixed == 1 || solved == 0 || open >= NOTES, "{name}");
            }
        }
    }

    #[test]
    fn more_than_a_hundred_turns() {
        let p = page(&long());
        assert_eq!(p.turns.len(), 120);
        let with = |of: fn(&Calls) -> usize| -> Vec<usize> {
            let all = p.turns.iter().enumerate();
            all.filter(|(_, t)| of(t) > 0).map(|(i, _)| i + 1).collect()
        };
        assert_eq!(with(|t| t.solved), [3]);
        assert_eq!(with(|t| t.open), [60, 118]);
        assert_eq!(
            told(&p.notes)[2],
            note(
                118,
                Stand::Open,
                "git push denied: 11:58, needs your approval"
            )
        );
    }

    #[test]
    fn a_failure_in_the_first_turn() {
        let s = session(3, |s, t| {
            if t == 1 {
                fails(s, t, "$X", "Exit code 2");
            }
        });
        assert_eq!(page(&s).headline, "One thing is still open: a command");
    }

    #[test]
    fn a_long_name_makes_the_headline_shorter() {
        let of = |cmd: &str| {
            let s = session(120, |s, t| {
                if t == 118 {
                    fails(s, t, cmd, "Exit code 2");
                }
            });
            page(&s).headline
        };
        assert_eq!(
            of("npm run typecheck"),
            "Fine until turn 118; still open: npm run typecheck"
        );
        let edit = session(120, |s, t| {
            if t == 118 {
                let input = r#"{"file_path":"/p/src/a_file_with_a_long_name.rs"}"#;
                let error = r#","is_error":true"#;
                call(s, "e", &at(t, 9), "Edit", input, "no", error);
            }
        });
        let p = page(&edit);
        assert_eq!(p.headline, "Fine until turn 118; one thing is still open");
        assert_eq!(
            p.notes[0].names[0],
            "Edit of …/a_fil…h_a_long_name.rs failed"
        );
    }

    #[test]
    fn what_needed_no_solving_is_no_trouble() {
        let s = session(4, |s, t| match t {
            2 => fails(s, t, "ls nowhere", "Exit code 1"),
            3 => {
                let refused = r#","is_error":true,"toolDenialKind":"user-rejected""#;
                call(
                    s,
                    "no",
                    &at(t, 9),
                    "Bash",
                    r#"{"command":"git push"}"#,
                    "no",
                    refused,
                );
            }
            _ => {}
        });
        let p = page(&s);
        assert_eq!(p.headline, "Nothing is still open");
        assert!(p.caption.unwrap().keys.is_empty() && p.notes.is_empty());
        assert!(p.turns.iter().all(|t| t.solved + t.open == 0));
        assert!(p.more.is_none() && p.next.is_none());
    }

    /// Two pages, one word for what is open.
    #[test]
    fn the_open_thing_is_the_tools_pages() {
        let mut all = crate::tools_page::tests_support::sessions();
        all.extend(made_up().into_iter().map(|(n, s)| (n.to_string(), s)));
        for (name, s) in all {
            let (p, tools) = (page(&s), crate::tools_page::page(&s).broken);
            let next = p.next.as_ref().map(|n| &n.button.text);
            assert_eq!(next, tools.as_ref().map(|b| &b.button.text), "{name}");
            let open = failures::open(&s).len();
            match open {
                0 => assert!(
                    !p.headline.to_lowercase().contains("one thing is"),
                    "{name}"
                ),
                1 => assert!(p.headline.contains("still open"), "{name}"),
                n => assert!(p.headline.contains(&format!("{n} things")), "{name}"),
            }
            let of = |w: &str| p.turns.iter().any(|t| t.open > 0) == (w == "open");
            assert!(of(if open > 0 { "open" } else { "" }), "{name}");
        }
    }

    #[test]
    fn a_day_is_named_only_when_it_is_another() {
        let mut s = session(2, |_, _| {});
        fails(&mut s, 2, "make site", "Exit code 2");
        let error = r#","is_error":true"#;
        let late = "2026-01-02T12:09:00.000Z";
        bash(&mut s, "z", late, "npm install", "Exit code 1", error);
        let said: Vec<String> = page(&s).notes.iter().map(|n| n.said[1].clone()).collect();
        assert_eq!(said, ["1 Jan 10:02", "12:09"]);
    }

    #[test]
    fn two_times_of_one_day_name_it_once() {
        let error = r#","is_error":true"#;
        let of = |second: &str| {
            let mut s = session(2, |_, _| {});
            fails(&mut s, 2, "make site", "Exit code 2");
            bash(&mut s, "a", second, "make site", "Exit code 2", error);
            let late = "2026-01-03T12:09:00.000Z";
            bash(&mut s, "b", late, "make site", "fine", "");
            page(&s).notes[0].said[0].clone()
        };
        let same = of("2026-01-01T11:30:00.000Z");
        assert_eq!(same, "2 times, last 1 Jan 11:30, solved 12:09");
        let fix = |ts: &str| {
            let mut s = session(3, |_, _| {});
            fails(&mut s, 1, "make site", "Exit code 2");
            fails(&mut s, 1, "make site", "Exit code 2");
            s.tools.calls[1].finished_at = crate::metrics::cost::parse_ts_ms(ts);
            for c in &mut s.tools.calls {
                c.turn = 1;
            }
            let late = "2026-01-03T12:09:00.000Z";
            bash(&mut s, "b", late, "make site", "fine", "");
            page(&s).notes[0].said[1].clone()
        };
        assert_eq!(
            fix("2026-01-01T11:30:00.000Z"),
            "1 Jan 10:01 and 11:30, solved"
        );
        assert_eq!(
            fix("2026-01-03T11:30:00.000Z"),
            "1 Jan 10:01 and 3 Jan 11:30, solved"
        );
    }

    #[test]
    fn empty_state() {
        let p = page(&start());
        let only = EventsPage {
            empty: Some("turn 1 has not started yet"),
            ..EventsPage::default()
        };
        assert_eq!(p, only);
        let p = page(&waiting());
        assert_eq!(p.empty, Some("no tool calls yet"));
        assert!(p.turns.is_empty() && p.caption.is_none() && p.headline.is_empty());
    }

    #[test]
    fn no_prompt_no_output_no_argument() {
        const SECRET: &str = "zebra";
        let mut s = drawing();
        for (i, (tool, input)) in [
            ("Bash", r#"{"command":"python3 zebra.py --key=zebra"}"#),
            ("Bash", r#"{"command":"git push origin zebra"}"#),
            (
                "Edit",
                r#"{"file_path":"/p/b.rs","old_string":"zebra","new_string":"zebra"}"#,
            ),
            ("Agent", r#"{"prompt":"zebra","description":"zebra"}"#),
            ("Grep", r#"{"pattern":"zebra"}"#),
        ]
        .into_iter()
        .enumerate()
        {
            let ts = format!("2026-01-01T15:00:{i:02}.000Z");
            let error = r#","is_error":true"#;
            call(
                &mut s,
                &format!("z{i}"),
                &ts,
                tool,
                input,
                "zebra ran",
                error,
            );
            let all = serde_json::to_string(&page(&s)).unwrap();
            assert!(!all.contains(SECRET), "{tool}: {all}");
        }
    }
}
