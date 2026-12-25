//! The Coach page (#88): what every turn cost as a hill that warms, the tip in
//! a band, three sentences why, its prompt, then one line each for the cache
//! and the tests. Words are finished here, geometry is the surfaces'
//! (`src/ui/coach_page.rs`, `plugin/hooks/views/coach-page.tsx`). The turns
//! and their costs are the Overview page's (`src/overview_page.rs`), what a
//! turn costs after `/clear` is `State::fresh_turn`.

use serde::Serialize;

use crate::advisor::{ActionKind, Advice, Engine, Run, Urgency};
use crate::metrics::cost::FreshTurn;
use crate::metrics::Turn;
use crate::overview::{axis, point, ChartSpec, Kind, Role, Series};
use crate::overview_page::Turns;
use crate::requests::LocatedCause;
use crate::transcript::TestMarker;
use crate::ui::State;
use crate::verdict::{self, money};
use crate::worth::Worth;

/// The width the page is built for when nobody says one.
const COLUMNS: u16 = 62;
/// From how many times the first turn's cost the page says so in large.
const LARGE_FROM: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoachPage {
    /// The chart's turns, left to right.
    pub slots: Vec<Slot>,
    /// `cost`, then `after` with a tip to start fresh; none without a price.
    pub charts: Vec<PageChart>,
    /// What stands in the charts' place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_chart: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headline: Option<Headline>,
    /// Under the chart's first and last turn; with one turn both are it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends: Option<(End, End)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<After>,
    pub tip: Tip,
    pub cache: Lane,
    pub tests: Lane,
    /// How urgent what stands behind the page is: the worst of the lights,
    /// and Watch for a tip that is queued. None when nothing waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<crate::coach::Level>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    pub x: f64,
    /// How many turns it stands for when it is the average, else 0.
    pub fold: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageChart {
    pub id: &'static str,
    /// What it shows, for a surface that cannot draw it.
    pub title: String,
    pub spec: ChartSpec,
    /// `spec` at the box the pane draws it in ([`crate::pane_draw`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawn: Option<crate::pane_draw::Drawn>,
}

/// `$0.46` over `turn 1`; `$0.62 each` over `turns 1 to 47`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct End {
    pub value: String,
    pub name: String,
}

/// How many times the cost of the chart's first column the last turn cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Headline {
    /// `5x`, five rows high, two cells a pixel.
    pub art: [String; 5],
    /// The two rows beside it: `the cost`, `of turn 1`.
    pub label: [String; 2],
    /// Both in one line, where bars stand in the way.
    pub line: String,
}

/// What a turn like the last one costs after `/clear`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct After {
    /// `≈$0.53`.
    pub value: String,
    pub name: &'static str,
    /// Above its block: `about`, `$1.80 less`, `per turn`.
    pub words: [String; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tip {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<Urgency>,
    pub title: &'static str,
    /// `now`, `later`: the band's colour in a word; empty at the one in
    /// between and without a tip.
    pub side: &'static str,
    pub why: Vec<Run>,
    /// A step before the prompt, and one after it; may be empty.
    pub before: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub then: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<TipButton>,
}

/// The one thing a press of the tip does.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TipButton {
    pub label: String,
    /// The same where the row is short.
    pub short: &'static str,
    pub kind: Press,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    /// Puts `text` in the prompt box; never sends it.
    Fill,
    CopyRule,
    CopySetting,
    /// Opens the agents view.
    Agents,
}

/// One line of the session: its name, marks under their turns, words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lane {
    pub name: &'static str,
    /// Oldest first; the words are about the last.
    pub marks: Vec<LaneMark>,
    pub text: String,
    /// The words where the row is short, each shorter than the one before.
    pub short: Vec<String>,
    /// How many characters at the start of all of them are said quietly.
    pub quiet: usize,
    /// The prompt a press of the line puts in the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LaneMark {
    /// Its slot's `x`.
    pub x: f64,
    pub glyph: char,
    pub role: Role,
    /// Left of the mark, for one the line's words are not about.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub word: &'static str,
}

pub(crate) fn page(state: &State, engine: &Engine, columns: Option<u16>) -> CoachPage {
    let advice = engine
        .occupant
        .as_ref()
        .filter(|_| engine.exposed)
        .and_then(|_| engine.current.first());
    let fresh = advice
        .filter(|a| a.fresh)
        .and_then(|_| state.fresh_turn())
        .filter(FreshTurn::worth_showing);
    let columns = columns.unwrap_or(COLUMNS);
    let max = crate::ui::coach_page::layout(columns, fresh.is_some()).slots;
    let turns = &state.agg.turns;
    // A new prompt has cost nothing yet: the hill ends at the last turn that did.
    let made = turns.iter().rposition(|t| t.api_calls > 0);
    let all: Vec<&Turn> = turns[..made.map_or(0, |i| i + 1)].iter().collect();
    let t = Turns::of(state, &all, max);
    let mut page = CoachPage {
        slots: slots(&t),
        charts: Vec::new(),
        no_chart: None,
        headline: None,
        ends: None,
        after: None,
        tip: tip(advice, engine.exposed),
        cache: cache_lane(state, &t),
        tests: tests_lane(state, &t),
        waiting: None,
    };
    let points: Vec<_> = t
        .cost_points()
        .into_iter()
        .map(|p| point(p.x, p.y))
        .collect();
    let top = points.iter().map(|p| p.y).fold(0.0, f64::max);
    if top <= 0.0 {
        page.no_chart = Some(match all.is_empty() {
            true => "No turn yet.",
            false => "No price for this model.",
        });
        return page;
    }
    let at = |x: f64| points.iter().find(|p| p.x == x).map(|p| p.y);
    let (Some(first), Some(last)) = (page.slots.first(), page.slots.last()) else {
        return page;
    };
    let end = |s: &Slot| {
        let usd = at(s.x).map_or("no price".to_string(), money);
        End {
            // The older turns' average, not what they cost together.
            value: match s.fold {
                0 | 1 => usd,
                _ => format!("{usd} each"),
            },
            name: name_of(s),
        }
    };
    page.ends = Some((end(first), end(last)));
    if let (Some(a), Some(b)) = (at(first.x), at(last.x)) {
        page.headline = headline(first, a, b);
    }
    let mut spec = t.spec(Kind::Hill, top, "USD");
    // The Overview's rule: a cheap session is not red for its dearest turn.
    spec.calm = crate::overview_page::cost_brief(state).level == verdict::Level::Good;
    spec.series.push(Series {
        name: "cost".into(),
        role: Role::Warm,
        points,
    });
    page.charts.push(PageChart {
        id: "cost",
        title: "Cost of each turn".into(),
        spec: spec.finish(),
        drawn: None,
    });
    if let Some(f) = fresh {
        let mut spec = ChartSpec::new(Kind::Hill, axis(1.0, 1.0, "turn"), axis(0.0, top, "USD"));
        spec.series.push(Series {
            name: "after /clear".into(),
            role: Role::Accent,
            points: vec![point(1.0, f.fresh)],
        });
        page.charts.push(PageChart {
            id: "after",
            title: "After /clear".into(),
            spec: spec.finish(),
            drawn: None,
        });
        page.after = Some(After {
            value: format!("≈{}", money(f.fresh)),
            name: "after /clear",
            words: [
                "about".into(),
                format!("{} less", Worth::fresh(state).figure().unwrap_or_default()),
                "per turn".into(),
            ],
        });
    }
    page
}

fn slots(t: &Turns) -> Vec<Slot> {
    let fold = t.fold.map(|x| Slot {
        x,
        fold: t.old.len(),
    });
    let shown = t.shown.iter().map(|t| Slot {
        x: t.number as f64,
        fold: 0,
    });
    fold.into_iter().chain(shown).collect()
}

/// `turn 14`, `turns 1 to 47`.
fn name_of(s: &Slot) -> String {
    match s.fold {
        0 | 1 => format!("turn {}", s.x),
        n => format!("turns {} to {}", s.x - n as f64 + 1.0, s.x),
    }
}

/// Three pixels by five for each digit, and the `x` after them.
const DIGITS: [[&str; 5]; 10] = [
    ["###", "# #", "# #", "# #", "###"],
    [" # ", "## ", " # ", " # ", "###"],
    ["###", "  #", "###", "#  ", "###"],
    ["###", "  #", "###", "  #", "###"],
    ["# #", "# #", "###", "  #", "  #"],
    ["###", "#  ", "###", "  #", "###"],
    ["###", "#  ", "###", "# #", "###"],
    ["###", "  #", "  #", "  #", "  #"],
    ["###", "# #", "###", "# #", "###"],
    ["###", "# #", "###", "  #", "###"],
];
const TIMES: [&str; 5] = ["   ", "   ", "# #", " # ", "# #"];

fn headline(first: &Slot, a: f64, b: f64) -> Option<Headline> {
    if a <= 0.0 || b / a < LARGE_FROM {
        return None;
    }
    let n = (b / a).round() as u64;
    let digits = n.to_string();
    let art = std::array::from_fn(|row| {
        let glyphs = digits.bytes().map(|d| DIGITS[(d - b'0') as usize][row]);
        let pixels: Vec<&str> = glyphs.chain([TIMES[row]]).collect();
        pixels.join(" ").replace('#', "██").replace(' ', "  ")
    });
    let (what, of) = match first.fold {
        0 | 1 => ("the cost", format!("of {}", name_of(first))),
        _ => ("the average", format!("of {}", name_of(first))),
    };
    Some(Headline {
        art,
        line: format!("{n}× {what} {of}"),
        label: [what.to_string(), of],
    })
}

pub(crate) fn tip(advice: Option<&Advice>, exposed: bool) -> Tip {
    let Some(a) = advice else {
        return Tip {
            rule: None,
            class: None,
            title: match exposed {
                true => "Nothing to do right now",
                false => "The coach is off for this session",
            },
            side: "",
            why: Vec::new(),
            before: "",
            prompt: None,
            then: "",
            button: None,
        };
    };
    let button = button(a);
    let prompt = button
        .as_ref()
        .filter(|b| b.kind == Press::Fill)
        .map(|b| b.text.trim().to_string());
    Tip {
        rule: Some(a.rule),
        class: Some(a.urgency),
        title: a.tip,
        side: match a.urgency {
            Urgency::Now => "now",
            Urgency::Next => "",
            Urgency::Later => "later",
        },
        why: a.why.clone(),
        before: a.before,
        prompt,
        then: a.then,
        button,
    }
}

/// The first of the nudge's actions a press can do; a key is the person's to
/// press, and the rest is behind `Why?`.
fn button(a: &Advice) -> Option<TipButton> {
    a.actions.iter().find_map(|x| {
        let (label, short, kind) = match x.kind {
            ActionKind::Prompt => (
                "Put the prompt in the box".to_string(),
                "Put in the box",
                Press::Fill,
            ),
            ActionKind::Slash => (x.label.clone(), "Put in the box", Press::Fill),
            ActionKind::AllowRule => (x.label.clone(), "Copy the rule", Press::CopyRule),
            ActionKind::Setting => (x.label.clone(), "Copy the setting", Press::CopySetting),
            ActionKind::Key if x.payload == "6 Enter" => {
                ("Open the agents view".into(), "Open agents", Press::Agents)
            }
            ActionKind::Key | ActionKind::Advice => return None,
        };
        Some(TipButton {
            label,
            short,
            kind,
            text: x.payload.clone(),
        })
    })
}

/// The slot `turn` stands in: its own, or the older turns' one.
fn slot_of(t: &Turns, turn: usize) -> Option<f64> {
    let own = t.shown.iter().any(|s| s.number == turn);
    let old = t.old.iter().any(|s| s.number == turn);
    own.then_some(turn as f64).or(t.fold.filter(|_| old))
}

/// Why the cache was rebuilt, in few words; empty where cctop cannot say.
fn cause(c: &LocatedCause) -> &'static str {
    match c {
        LocatedCause::ParamsChanged { field, .. } => match *field {
            "model" => " after a model switch",
            "effort" => " after an effort change",
            _ => " after a settings change",
        },
        LocatedCause::ToolsChanged { .. } => " after a tool change",
        LocatedCause::PrefixRewritten { .. } => " after an edited message",
        LocatedCause::SystemChanged { .. } => " after a system prompt change",
        LocatedCause::Expired { .. } => " after a pause",
        LocatedCause::ThinkingDrop { .. } | LocatedCause::Unlocated => "",
    }
}

/// The API's own reason in the same words, for a rebuild the request chain
/// did not locate.
fn api_cause(kind: &str) -> &'static str {
    match kind {
        "model_changed" => " after a model switch",
        "tools_changed" => " after a tool change",
        "messages_changed" => " after an edited message",
        "system_changed" => " after a system prompt change",
        k if k.starts_with("ttl_expired") => " after a pause",
        _ => "",
    }
}

fn cache_lane(state: &State, t: &Turns) -> Lane {
    let lane = |marks, text: String, short| Lane {
        name: "Cache",
        marks,
        text,
        short,
        quiet: 0,
        press: None,
    };
    let turns = state.agg.turns.iter().rev();
    let Some(turn) = turns.map(|t| t.number).find(|n| t.rebuilt(*n)) else {
        let facts = verdict::CacheFacts::of(state);
        let text = match facts.hit {
            _ if facts.turns < 2 => "nothing to reuse yet".to_string(),
            Some(hit) => format!("never rebuilt, {} reused", verdict::percent(hit)),
            None => "never rebuilt".to_string(),
        };
        return lane(Vec::new(), text, Vec::new());
    };
    // What the request chain found; the API's own reason only where it found
    // nothing.
    let misses = state.requests.misses().iter().rev();
    let mut found = misses.filter(|m| m.turn == Some(turn)).peekable();
    let why = if found.peek().is_some() {
        let words = |m: &crate::requests::LocatedMiss| match (&m.cause, &m.api_reason) {
            (LocatedCause::Unlocated, Some(kind)) => api_cause(kind),
            (known, _) => cause(known),
        };
        found.map(words).find(|c| !c.is_empty())
    } else {
        let told = state.agg.miss_causes_by_turn.iter().rev();
        told.filter(|(n, _)| *n == turn)
            .map(|(_, kind)| api_cause(kind))
            .find(|c| !c.is_empty())
    };
    let why = why.unwrap_or_default();
    let usd = verdict::rebuild_costs(state).get(&turn).copied();
    let usd = usd.map_or(String::new(), |usd| format!(", {}", money(usd)));
    let mark = slot_of(t, turn).map(|x| LaneMark {
        x,
        glyph: '◆',
        role: Role::Fg,
        word: "",
    });
    lane(
        mark.into_iter().collect(),
        format!("rebuilt{why}, turn {turn}{usd}"),
        vec![
            format!("rebuilt{why}{usd}"),
            format!("rebuilt{why}"),
            "rebuilt".to_string(),
        ],
    )
}

fn tests_lane(state: &State, t: &Turns) -> Lane {
    let checks = || {
        let calls = state.tools.calls.iter().rev();
        calls.filter(|c| c.is_confirmed_test() && c.finished_at.is_some())
    };
    let passed = |c: &crate::tools::Call| c.test_marker == TestMarker::Passed;
    let edits = state.edits_since_check();
    let edited = match edits {
        0 => String::new(),
        1 => ", 1 edit".to_string(),
        n => format!(", {n} edits"),
    };
    let press = (edits > 0).then(|| {
        use crate::advisor::rules::outcome::{known_test, THE_TESTS};
        match known_test(state).filter(|t| t != THE_TESTS) {
            Some(test) => format!("Run `{test}` and fix what fails."),
            None => "Run this project's tests and fix what fails.".to_string(),
        }
    });
    // Without room for the edits the age stays; the press says there are some.
    let lane = |marks, short: String, since: &str, quiet| Lane {
        name: "Tests",
        marks,
        text: format!("{short}{}", if edits > 0 { since } else { "" }),
        short: match short.strip_suffix(&edited).filter(|_| edits > 0) {
            Some(least) => vec![short.clone(), least.to_string()],
            None => vec![short],
        },
        quiet,
        press,
    };
    let Some(last) = checks().next() else {
        return lane(Vec::new(), format!("no test run yet{edited}"), "", 0);
    };
    let ok = passed(last);
    let ago = state.clock_ms() - last.finished_at.unwrap_or_default();
    let ago = format!("{} ago", state.ages().ago(ago));
    let x = slot_of(t, last.turn);
    // A failed run before the one that passed is worth its mark.
    let failed = checks().find(|c| !passed(c)).filter(|_| ok);
    let failed = failed
        .and_then(|c| slot_of(t, c.turn))
        .filter(|f| Some(*f) != x);
    let mark = |x, glyph, role, word| LaneMark {
        x,
        glyph,
        role,
        word,
    };
    let mut marks = Vec::new();
    marks.extend(failed.map(|x| mark(x, '✗', Role::Dim, "failed")));
    marks.extend(x.map(|x| match ok {
        true => mark(x, '✓', Role::Ok, ""),
        false => mark(x, '✗', Role::Crit, ""),
    }));
    // The age is quiet where the edits after it are the news.
    let quiet = match ok && edits > 0 {
        true => ago.chars().count() + 1,
        false => 0,
    };
    let failed = if ok { "" } else { "failed " };
    lane(marks, format!("{failed}{ago}{edited}"), " since", quiet)
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::fixtures::{prompt, response};
    use crate::advisor::rules::witness::{bash, edit};
    use crate::advisor::Engine;
    use crate::metrics::Pricing;
    use crate::transcript::Line;
    use crate::ui::State;

    /// The time of second `sec` in turn `n`, a turn every two minutes.
    pub fn at(n: usize, sec: usize) -> String {
        let m = (n - 1) * 2 + sec / 60;
        format!(
            "2026-01-01T{:02}:{:02}:{:02}.000Z",
            10 + m / 60,
            m % 60,
            sec % 60
        )
    }

    /// `n` finished turns of ten calls each, from 50k to `last` tokens of
    /// context, read ten seconds after the last; `more` adds to a turn.
    pub fn session(n: usize, last: u64, more: impl Fn(&mut State, usize)) -> State {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = true;
        for t in 1..=n {
            let ctx = match n {
                1 => last,
                // Slow at first: every turn adds more than the one before.
                _ => {
                    let (i, all) = (t as u64 - 1, n as u64 - 1);
                    50_000 + (last - 50_000) * i * i / (all * all)
                }
            };
            s.apply(&prompt(&at(t, 0)));
            more(&mut s, t);
            for k in 0..10 {
                let id = format!("r{t}-{k}");
                s.apply(&response(&id, &at(t, 40 + k), 5, 500, ctx - 505));
            }
            s.apply(&Line::parse(&format!(r#"{{"type":"system","subtype":"turn_duration","timestamp":"{}","durationMs":50000}}"#, at(t, 50))).unwrap());
        }
        s.now_ms = crate::metrics::cost::parse_ts_ms(&at(n.max(1), 60)).unwrap();
        s.clock_override = true;
        s
    }

    /// The drawing's session: 14 turns, a rebuild in turn 6, a failed run in
    /// turn 11, a passed one in turn 12 and three edits since; the tip is to
    /// start fresh.
    pub fn fresh() -> State {
        let mut s = session(14, 412_000, |s, t| {
            let ts = at(t, 10);
            match t {
                11 => bash(s, "f", &ts, "cargo test", "1 passed, 2 failed", ""),
                12 => bash(s, "p", &ts, "cargo test", "3 passed, 0 failed", ""),
                13 => (0..3).for_each(|i| edit(s, &format!("e{i}"), &ts, "/p/src/a.rs")),
                _ => {}
            }
        });
        s.agg.miss_causes_by_turn.push((6, "model changed".into()));
        s
    }

    /// Sixty turns: more than any width shows.
    pub fn long() -> State {
        session(60, 412_000, |_, _| {})
    }

    /// Nothing to say: a few small turns.
    pub fn quiet() -> State {
        session(5, 90_000, |_, _| {})
    }

    pub fn page_of(s: &State, columns: u16) -> super::CoachPage {
        super::page(s, &Engine::for_state(s), Some(columns))
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::witness;

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    /// Every fixture, every witness and the made-up sessions.
    fn sessions() -> Vec<(String, State)> {
        let names = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"];
        let mut all: Vec<(String, State)> =
            names.iter().map(|n| (n.to_string(), fixture(n))).collect();
        for (name, mut s) in witness::all() {
            s.clock_override = s.now_ms != 0;
            all.push((name.to_string(), s));
        }
        all.push(("fresh".into(), fresh()));
        all.push(("long".into(), long()));
        all.push(("quiet".into(), quiet()));
        all
    }

    fn points(p: &CoachPage, id: &str) -> Vec<(f64, f64)> {
        let c = p.charts.iter().find(|c| c.id == id);
        let of = c.map(|c| &c.spec.series[0].points);
        of.into_iter().flatten().map(|p| (p.x, p.y)).collect()
    }

    fn said(t: &Tip) -> String {
        t.why.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn the_tip_is_the_drawings() {
        let p = page_of(&fresh(), 62);
        assert_eq!(
            (p.tip.rule, p.tip.title),
            (Some("A23"), "Start fresh after this task")
        );
        assert_eq!((p.tip.class, p.tip.side), (Some(Urgency::Next), ""));
        assert!(said(&p.tip)
            .starts_with("Claude re-reads 412k tokens on every call. Your last turn cost $"));
        assert_eq!(p.tip.prompt.as_deref(), Some(crate::advisor::HANDOFF));
        assert_eq!(p.tip.then, "Then /clear, then start with the note.");
        let b = p.tip.button.as_ref().unwrap();
        assert_eq!(
            (b.label.as_str(), b.kind),
            ("Put the prompt in the box", Press::Fill)
        );
        // The words, the block and the chart say the same dollars.
        let f = fresh().fresh_turn().unwrap();
        assert!(said(&p.tip).contains(&format!("about {} per turn", money(f.saving()))));
        let after = p.after.as_ref().unwrap();
        assert_eq!(after.value, format!("≈{}", money(f.fresh)));
        assert_eq!(after.words[1], format!("{} less", money(f.saving())));
        assert_eq!(p.ends.as_ref().unwrap().1.value, money(f.last));
    }

    #[test]
    fn the_hill_is_the_overviews_cost() {
        for (name, s) in sessions() {
            for columns in [20, 62, 80, 100, 190] {
                let p = page_of(&s, columns);
                let at = format!("{name} at {columns}");
                let l = crate::ui::coach_page::layout(columns, p.after.is_some());
                assert!(p.slots.len() <= l.slots, "{at}");
                if p.charts.is_empty() {
                    assert!(p.no_chart.is_some() && p.ends.is_none(), "{at}");
                    continue;
                }
                // The same turns: an Overview without the turns that made no
                // call yet has them in as many slots.
                let mut o = s.clone();
                let made = o.agg.turns.iter().rposition(|t| t.api_calls > 0).unwrap();
                o.agg.turns.truncate(made + 1);
                let o = crate::overview_page::page(&o, l.slots);
                let cost = o.charts.iter().find(|c| c.id == "cost").unwrap();
                let of: Vec<(f64, f64)> = cost.spec.series[0]
                    .points
                    .iter()
                    .map(|p| (p.x, p.y))
                    .collect();
                assert_eq!(points(&p, "cost"), of, "{at}");
                let c = &p.charts[0];
                assert_eq!(
                    (&c.spec.x, &c.spec.fold),
                    (&cost.spec.x, &cost.spec.fold),
                    "{at}"
                );
                assert_eq!(c.spec.calm, cost.spec.calm, "{at}: one verdict");
                assert!(c.spec.is_finite() && c.spec.markers.is_empty(), "{at}");
                if let Some(a) = p.charts.get(1) {
                    let f = s.fresh_turn().unwrap();
                    assert_eq!(points(&p, "after"), [(1.0, f.fresh)], "{at}");
                    assert_eq!(a.spec.y, c.spec.y, "{at}: one scale");
                }
            }
        }
    }

    #[test]
    fn the_after_block_is_only_for_start_fresh() {
        let mut blocks = 0;
        for (name, s) in sessions() {
            let p = page_of(&s, 62);
            let start = matches!(p.tip.rule, Some("A23" | "A30" | "A42"));
            if p.after.is_some() {
                assert!(start, "{name}: {:?}", p.tip.rule);
                assert_eq!(p.charts.len(), 2, "{name}");
                blocks += 1;
            } else {
                assert!(p.charts.len() <= 1, "{name}");
            }
            // The chart stays, whatever the tip.
            let priced = !verdict::turn_costs(&s).iter().all(|c| c.1 <= 0.0);
            assert_eq!(!p.charts.is_empty(), priced, "{name}");
        }
        assert!(blocks >= 2, "{blocks}");
    }

    #[test]
    fn the_big_number_names_what_stands_at_the_left() {
        let p = page_of(&fresh(), 62);
        let costs = verdict::turn_costs(&fresh());
        let n = (costs[13].1 / costs[0].1).round();
        let h = p.headline.unwrap();
        assert_eq!(h.line, format!("{n}× the cost of turn 1"));
        assert_eq!(h.label, ["the cost", "of turn 1"]);
        assert!(h
            .art
            .iter()
            .all(|r| r.chars().count() == h.art[0].chars().count()));
        assert_eq!(p.ends.unwrap().0.name, "turn 1");
        let p = page_of(&long(), 62);
        let fold = p.slots[0].fold;
        assert_eq!((p.slots.len(), fold), (14, 47));
        assert!(p
            .headline
            .unwrap()
            .line
            .ends_with("× the average of turns 1 to 47"));
        let ends = p.ends.unwrap();
        assert_eq!(
            (ends.0.name.as_str(), ends.1.name.as_str()),
            ("turns 1 to 47", "turn 60")
        );
        // Under twice as much, and with a dearer first turn: no number.
        let slot = Slot { x: 1.0, fold: 0 };
        assert!(headline(&slot, 1.0, 1.9).is_none());
        assert!(headline(&slot, 2.0, 1.0).is_none());
        assert!(headline(&slot, 0.0, 1.0).is_none());
        assert_eq!(
            headline(&slot, 1.0, 12.4).unwrap().line,
            "12× the cost of turn 1"
        );
    }

    #[test]
    fn a_test_press_only_with_untested_edits() {
        let run = |s: &mut State, id: &str, ts: &str| {
            witness::bash(
                s,
                id,
                ts,
                "cargo test secret_name -- --nocapture",
                "3 passed, 0 failed",
                "",
            );
        };
        let mut s = witness::fresh();
        let tests = |s: &State| page_of(s, 62).tests;
        assert_eq!(
            (tests(&s).press, tests(&s).text.as_str()),
            (None, "no test run yet")
        );
        witness::edit(&mut s, "e1", "2026-01-01T10:00:10Z", "/p/a.rs");
        let l = tests(&s);
        assert_eq!(
            l.press.as_deref(),
            Some("Run this project's tests and fix what fails.")
        );
        assert_eq!(l.text, "no test run yet, 1 edit");
        assert!(l.marks.is_empty());
        run(&mut s, "t1", "2026-01-01T10:00:20Z");
        s.now_ms = witness::t("2026-01-01T10:16:20Z");
        s.clock_override = true;
        let l = tests(&s);
        assert_eq!(
            (l.press.clone(), l.text.as_str()),
            (None, "16m ago"),
            "{l:?}"
        );
        assert_eq!((l.marks.len(), l.marks[0].glyph), (1, '✓'));
        for (i, ts) in ["10:17:00", "10:17:10", "10:17:20"].iter().enumerate() {
            witness::edit(
                &mut s,
                &format!("f{i}"),
                &format!("2026-01-01T{ts}Z"),
                "/p/a.rs",
            );
        }
        s.now_ms = witness::t("2026-01-01T10:17:30Z");
        let p = page_of(&s, 62);
        assert_eq!(p.tests.text, "17m ago, 3 edits since");
        assert_eq!(p.tests.quiet, "17m ago,".len());
        assert_eq!(
            p.tests.press.as_deref(),
            Some("Run `cargo test` and fix what fails.")
        );
        // The command is its shape, never its arguments.
        let all = serde_json::to_string(&p).unwrap();
        assert!(!all.contains("secret_name") && !all.contains("nocapture"));
        run(&mut s, "t2", "2026-01-01T10:18:00Z");
        s.now_ms = witness::t("2026-01-01T10:18:30Z");
        assert_eq!(tests(&s).press, None);
        assert!(tests(&s).text.ends_with(" ago"), "{}", tests(&s).text);
    }

    /// The tip and the row count the same edits: a document is none.
    #[test]
    fn a_document_is_no_untested_edit() {
        let mut s = witness::fresh();
        let run = |s: &mut State| {
            let at = "2026-01-01T10:00:10Z";
            witness::bash(s, "t1", at, "cargo test", "3 passed, 0 failed", "");
        };
        run(&mut s);
        witness::edit(&mut s, "e1", "2026-01-01T10:00:30Z", "/p/README.md");
        let l = page_of(&s, 62).tests;
        assert_eq!(l.press, None, "{l:?}");
        assert!(l.text.ends_with(" ago"), "{}", l.text);
        witness::edit(&mut s, "e2", "2026-01-01T10:00:40Z", "/p/a.rs");
        let l = page_of(&s, 62).tests;
        assert!(l.text.ends_with(" ago, 1 edit since"), "{}", l.text);
        assert!(l.press.is_some());
    }

    /// The page, the light behind it, the dashboard: one count of edits.
    #[test]
    fn every_surface_counts_the_same_untested_edits() {
        for (name, s) in sessions() {
            let light = crate::coach::rework_light(&s);
            let text = page_of(&s, 190).tests.text;
            let n = s.edits_since_check();
            assert!(
                light.text.contains(&format!("edits {n} ")),
                "{name}: {}",
                light.text
            );
            assert_eq!(text.contains("edit"), n > 0, "{name}: {text}");
            if n > 0 {
                assert!(text.contains(&format!(", {n} edit")), "{name}: {text}");
            }
        }
        // An unchecked source edit in a commit still is a red light.
        let light = crate::coach::rework_light(&witness::a33());
        assert_eq!(light.level, crate::coach::Level::Act, "{}", light.text);
        assert!(light.text.contains("unchecked"), "{}", light.text);
        // A document is no light.
        let mut s = witness::fresh();
        witness::edit(&mut s, "e1", "2026-01-01T10:00:10Z", "/p/README.md");
        s.now_ms = witness::t("2026-01-01T11:00:00Z");
        s.clock_override = true;
        assert_eq!(
            crate::coach::rework_light(&s).level,
            crate::coach::Level::Quiet
        );
        witness::edit(&mut s, "e2", "2026-01-01T10:00:20Z", "/p/a.rs");
        assert_eq!(
            crate::coach::rework_light(&s).level,
            crate::coach::Level::Watch
        );
    }

    /// Without a tip the page says when something waits behind it.
    #[test]
    fn what_waits_behind_the_page_is_marked() {
        use crate::coach::Level;
        let of = |s: &State| {
            let c = crate::coach::snapshot(s, &Engine::for_state(s));
            (c.page.tip.rule, c.page.waiting)
        };
        let mut s = quiet();
        assert_eq!(of(&s), (None, None));
        let mut limit = |pct| {
            s.limits = Some(crate::ui::state::Limits {
                five_hour_pct: pct,
                ..Default::default()
            });
            of(&s)
        };
        assert_eq!(limit(40.0), (None, None));
        assert_eq!(limit(93.0), (None, Some(Level::Watch)));
        for (name, s) in sessions() {
            let c = crate::coach::snapshot(&s, &Engine::for_state(&s));
            let worst = c.lights.iter().map(|l| l.level).max().unwrap();
            let waits = worst > Level::Quiet || c.next.is_some();
            assert_eq!(c.page.waiting.is_some(), waits, "{name}");
        }
    }

    /// Claude Code dropped its own thinking: nobody edited a message.
    #[test]
    fn a_rebuild_of_claude_codes_own_is_no_edited_message() {
        let mut s = fixture("r");
        let m = s.requests.misses_mut().last_mut().unwrap();
        let turn = m.turn.unwrap();
        m.api_reason = Some("messages_changed".into());
        m.cause = LocatedCause::ThinkingDrop {
            kinds: Default::default(),
        };
        let told = (turn, "messages_changed".to_string());
        s.agg.miss_causes_by_turn.push(told);
        let said = |s: &State| page_of(s, 62).cache.text;
        assert!(said(&s).starts_with(&format!("rebuilt, turn {turn}")));
        // Where the chain found nothing the API's reason stands.
        s.requests.misses_mut().last_mut().unwrap().cause = LocatedCause::Unlocated;
        assert!(said(&s).starts_with("rebuilt after an edited message, turn "));
    }

    #[test]
    fn the_older_turns_dollars_are_said_to_be_each() {
        let ends = page_of(&long(), 62).ends.unwrap();
        assert!(ends.0.value.ends_with(" each"), "{ends:?}");
        assert!(!ends.1.value.contains("each"), "{ends:?}");
        let ends = page_of(&fresh(), 62).ends.unwrap();
        assert!(!ends.0.value.contains("each"), "{ends:?}");
    }

    /// Without the request chain the API's own reason names the cause.
    #[test]
    fn the_apis_reason_names_the_cause() {
        for (kind, said) in [
            ("model_changed", "rebuilt after a model switch"),
            ("tools_changed", "rebuilt after a tool change"),
            ("messages_changed", "rebuilt after an edited message"),
            ("something_new", "rebuilt"),
        ] {
            let mut s = quiet();
            s.agg.miss_causes_by_turn.push((3, kind.into()));
            let l = page_of(&s, 62).cache;
            assert!(
                l.text.starts_with(&format!("{said}, turn 3")),
                "{kind}: {}",
                l.text
            );
        }
    }

    #[test]
    fn a_test_press_never_names_a_bare_runner() {
        for cmd in ["uv run pytest", "docker compose run web pytest"] {
            let mut s = witness::fresh();
            let at = "2026-01-01T10:00:10Z";
            witness::bash(&mut s, "t1", at, cmd, "3 passed, 0 failed", "");
            witness::edit(&mut s, "e1", "2026-01-01T10:00:30Z", "/p/a.rs");
            assert_eq!(
                page_of(&s, 62).tests.press.as_deref(),
                Some("Run this project's tests and fix what fails."),
                "{cmd}"
            );
        }
    }

    #[test]
    fn a_failed_run_before_a_passed_one_keeps_its_mark() {
        let l = page_of(&fresh(), 62).tests;
        let marks: Vec<(f64, char, &str)> =
            l.marks.iter().map(|m| (m.x, m.glyph, m.word)).collect();
        assert_eq!(marks, [(11.0, '✗', "failed"), (12.0, '✓', "")]);
        assert!(l.text.ends_with(" ago, 3 edits since"), "{}", l.text);
        // The last run failed: the words say so, and its mark is loud.
        let mut s = fresh();
        witness::bash(
            &mut s,
            "x",
            &at(14, 55),
            "cargo test",
            "1 passed, 2 failed",
            "",
        );
        let l = page_of(&s, 62).tests;
        assert!(l.text.starts_with("failed "), "{}", l.text);
        let last = l.marks.last().unwrap();
        assert_eq!((l.marks.len(), last.glyph, last.role), (1, '✗', Role::Crit));
        // A run among the older turns: its mark stands on their average.
        let s = session(60, 412_000, |s, t| {
            if t == 3 {
                witness::bash(s, "p", &at(t, 10), "cargo test", "3 passed, 0 failed", "");
            }
        });
        let p = page_of(&s, 62);
        assert_eq!((p.slots[0].x, p.slots[0].fold), (47.0, 47));
        assert_eq!(p.tests.marks[0].x, 47.0);
    }

    #[test]
    fn the_last_rebuild_says_why_where_and_how_much() {
        let s = fixture("r");
        let l = page_of(&s, 62).cache;
        let last = s.requests.misses().last().unwrap();
        let turn = last.turn.unwrap();
        let usd = verdict::rebuild_costs(&s)[&turn];
        assert!(l.text.starts_with("rebuilt after "), "{}", l.text);
        assert!(
            l.text.ends_with(&format!(", turn {turn}, {}", money(usd))),
            "{}",
            l.text
        );
        assert_eq!(l.short[0], l.text.replace(&format!(", turn {turn}"), ""));
        assert_eq!(l.marks.iter().map(|m| m.glyph).collect::<String>(), "◆");
    }

    #[test]
    fn an_unlocated_rebuild_names_no_cause() {
        let l = page_of(&fresh(), 62).cache;
        assert_eq!(
            (l.text.as_str(), l.short[0].as_str()),
            ("rebuilt, turn 6", "rebuilt")
        );
        assert_eq!(l.marks[0].x, 6.0);
        let l = page_of(&quiet(), 62).cache;
        assert!(
            l.text.starts_with("never rebuilt, ") && l.text.ends_with("% reused"),
            "{}",
            l.text
        );
        assert!(l.marks.is_empty());
        let one = session(1, 50_000, |_, _| {});
        assert_eq!(page_of(&one, 62).cache.text, "nothing to reuse yet");
    }

    #[test]
    fn a_cheap_first_turn_is_not_red() {
        let calm = |s: &State| page_of(s, 62).charts[0].spec.calm;
        assert!(calm(&session(1, 50_000, |_, _| {})) && calm(&quiet()));
        assert!(!calm(&fresh()));
    }

    #[test]
    fn nothing_to_do_keeps_chart_and_lanes() {
        let p = page_of(&quiet(), 62);
        assert_eq!(p.tip.title, "Nothing to do right now", "{:?}", p.tip);
        assert_eq!((p.tip.rule, p.tip.class, p.tip.side), (None, None, ""));
        assert!(p.tip.why.is_empty() && p.tip.prompt.is_none() && p.tip.button.is_none());
        assert_eq!((p.charts.len(), p.charts[0].id), (1, "cost"));
        assert_eq!((p.cache.name, p.tests.name), ("Cache", "Tests"));
        assert!(!p.cache.text.is_empty() && !p.tests.text.is_empty());
        // The arm that shows no nudge says so, and nothing of the nudge.
        let s = fresh();
        let mut e = Engine::for_state(&s);
        e.exposed = false;
        let p = page(&s, &e, None);
        assert_eq!(p.tip.title, "The coach is off for this session");
        assert!(p.after.is_none() && p.charts.len() == 1);
        let all = serde_json::to_string(&p).unwrap();
        for word in ["HANDOFF", "fresh", "/clear", "A23"] {
            assert!(!all.contains(word), "{word} in {all}");
        }
    }

    #[test]
    fn an_empty_session_does_not_panic() {
        let s = State::new(crate::metrics::Pricing::bundled());
        for columns in [1, 40, 62, 100, 300] {
            let p = page_of(&s, columns);
            assert!(p.slots.is_empty() && p.charts.is_empty());
            assert_eq!(p.no_chart, Some("No turn yet."));
            assert_eq!(p.cache.text, "nothing to reuse yet");
        }
    }

    #[test]
    fn without_a_price_there_is_no_chart_and_no_dollar() {
        let mut s = fresh();
        for t in &mut s.agg.turns {
            t.models = vec!["no-such-model".into()];
        }
        let p = page_of(&s, 62);
        assert_eq!(p.no_chart, Some("No price for this model."));
        assert!(p.charts.is_empty() && p.after.is_none() && p.headline.is_none());
        assert!(!serde_json::to_string(&p).unwrap().contains('$'));
    }

    /// Every action a press can do has its button; a key and a tip to read
    /// have none.
    #[test]
    fn the_button_is_the_tips_one_action() {
        let mut kinds = std::collections::BTreeMap::new();
        let rules = crate::advisor::rules::all();
        for (_, s) in sessions() {
            for a in rules.iter().filter_map(|r| r.evaluate(&s)) {
                let t = tip(Some(&a), true);
                let fills = t.button.as_ref().is_some_and(|b| b.kind == Press::Fill);
                assert_eq!(t.prompt.is_some(), fills, "{}", a.rule);
                kinds.insert(a.rule, t.button.map(|b| (b.label, b.kind)));
            }
        }
        let of = |rule: &str| kinds.get(rule).cloned().flatten();
        assert_eq!(of("A45"), Some(("Copy the rule".into(), Press::CopyRule)));
        assert_eq!(
            of("A48"),
            Some(("Open the agents view".into(), Press::Agents))
        );
        assert_eq!(
            of("A38"),
            Some(("Put the prompt in the box".into(), Press::Fill))
        );
        assert_eq!(kinds.get("A41").cloned().flatten(), None);
    }
}
