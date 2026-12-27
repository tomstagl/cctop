//! The Advisor page (#93): what the best tip saves as one large number, the
//! last turn beside one with the tip, the next step, and every tip with its
//! evidence behind a press. Words and figures are finished here, geometry is
//! the surfaces' (`src/ui/advisor_page.rs`,
//! `plugin/hooks/views/advisor-page.tsx`). What a tip saves is `crate::worth`'s
//! word, its button and its class word the Coach page's. A tip without dollars
//! or tokens has no number: what makes you wait is said in its sentences.

use serde::Serialize;

use crate::advisor::{rules, Advice, Engine, Run, SessionMode, Urgency};
use crate::coach_page::{button, side, Press, TipButton};
use crate::ui::fmt;
use crate::ui::State;
use crate::verdict::{self, money, money_left};
use crate::worth::{is_shown, Per, Worth};

/// What the engine says, from the engine itself or as `cctop run` keeps it.
pub struct Tips<'a> {
    /// Ranked, the slot's first.
    pub all: &'a [Advice],
    /// Whether the first one holds the slot: the Coach page shows it too.
    pub has_slot: bool,
    /// The arm of the session that shows no tip.
    pub is_off: bool,
    /// Each with the turn it is quiet until; none for the whole session.
    pub snoozed: Vec<(&'static str, Option<usize>)>,
    pub mode: Option<SessionMode>,
}

impl<'a> Tips<'a> {
    pub fn of_engine(e: &'a Engine) -> Tips<'a> {
        Tips {
            all: &e.current,
            has_slot: e.occupant.is_some(),
            is_off: !e.exposed,
            snoozed: e.snoozed(),
            mode: Some(e.session_mode),
        }
    }

    pub fn of_state(s: &'a State) -> Tips<'a> {
        Tips {
            all: &s.advice,
            has_slot: s.advice_view.has_occupant,
            is_off: s.advice_view.is_off,
            snoozed: s.advice_view.snoozed.clone(),
            mode: s.advice_view.session_mode,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AdvisorPage {
    /// All there is to say before the first call, and with the coach off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<&'static str>,
    /// Above the last turn's bar when there is no tip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<Number>,
    /// The last turn, then one like it with the tip where that is cheaper.
    pub bars: Vec<Bar>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<Tip>,
    /// The row that opens every tip, longest first; empty without a tip.
    pub rest: Vec<String>,
    /// How many tips are snoozed, where none is left to show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snoozed: Option<String>,
    /// Every tip with its evidence, ranked.
    pub tips: Vec<Listed>,
    /// Under them: which ones are snoozed until when, and what kind of session
    /// holds tips back.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Number {
    /// `$1.80` in five rows of large digits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<[String; 5]>,
    /// Beside it: `less per turn`, `if you start fresh`.
    pub label: [String; 2],
    /// All of it in one line.
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bar {
    pub name: &'static str,
    /// `$2.33`, `3.90M tokens`.
    pub value: String,
    /// Of the last turn's.
    pub share: f64,
    /// In its empty part: `≈$1.80 saved`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tip {
    /// What a snooze names.
    pub rule: &'static str,
    pub class: Urgency,
    pub title: &'static str,
    /// `now`, `later` or nothing, as on the Coach's band.
    pub side: &'static str,
    /// Its sentences; on the page only where it has no number.
    pub why: Vec<Run>,
    pub next: Vec<Run>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<TipButton>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub tip: Tip,
    /// What it saves ([`Worth::short`]).
    pub saving: String,
    /// One fact each, the rule's own line first.
    pub evidence: Vec<String>,
    /// What the button puts in the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The rule, since when it is here, and when it goes away.
    pub foot: String,
    /// The first one's: how the rule reasons.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'static str>,
}

const LAST: &str = "Your last turn";

pub fn page(state: &State, tips: &Tips) -> AdvisorPage {
    let has_call = state.agg.turns.iter().any(|t| t.api_calls > 0);
    let empty = match tips.all.first() {
        _ if tips.is_off => Some("The coach is off for this session"),
        None if !has_call => Some(match (state.agg.turns.len(), state.session.alive) {
            (0, true) => "turn 1 has not started yet",
            (0, false) => "This session has no turn",
            (_, true) => "turn 1 has no answer yet",
            (1, false) => "turn 1 got no answer",
            (_, false) => "No turn got an answer",
        }),
        _ => None,
    };
    if empty.is_some() {
        return AdvisorPage {
            empty,
            ..AdvisorPage::default()
        };
    }
    let snoozed = match tips.snoozed.len() {
        0 => None,
        1 => Some("1 tip is snoozed.".to_string()),
        n => Some(format!("{n} tips are snoozed.")),
    };
    let last = LastTurn::of(state);
    let Some(best) = tips.all.first() else {
        return AdvisorPage {
            quiet: Some("Nothing to save right now"),
            bars: last.priced().into_iter().map(|l| l.bar()).collect(),
            snoozed,
            ..AdvisorPage::default()
        };
    };
    let number = number(best);
    let mut top = tip(best, tips.has_slot);
    if number.is_some() {
        top.why.clear();
    }
    let listed = tips.all.iter().enumerate();
    AdvisorPage {
        empty: None,
        quiet: None,
        bars: match number {
            Some(_) => bars(&last, best),
            None => Vec::new(),
        },
        number,
        tip: Some(top),
        rest: rest(&tips.all[1..]),
        snoozed: None,
        tips: listed
            .map(|(i, a)| Listed {
                about: (i == 0).then(|| rules::explain(a.doc_key)),
                ..row(a, i > 0 || tips.has_slot)
            })
            .collect(),
        notes: notes(tips),
    }
}

/// `has_slot`: it is the Coach's, or stands behind that one with its own word.
fn tip(a: &Advice, has_slot: bool) -> Tip {
    Tip {
        rule: a.rule,
        class: a.urgency,
        title: a.tip,
        side: match has_slot {
            true => side(a.urgency),
            false => "later",
        },
        why: a.why.clone(),
        next: lowered(a.next.clone()),
        button: button(a),
    }
}

/// A sentence after `Next: `.
fn lowered(mut runs: Vec<Run>) -> Vec<Run> {
    if let Some(first) = runs.first_mut() {
        first.text = inside(&first.text);
    }
    runs
}

/// A sentence's words in the middle of another one.
fn inside(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn said(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn row(a: &Advice, has_slot: bool) -> Listed {
    let mut tip = tip(a, has_slot);
    // A habit that its sentences end with is not said twice.
    if said(&a.why).ends_with(&said(&a.next)) {
        tip.next.clear();
    }
    let facts = [&a.headline, &a.evidence];
    let evidence = facts.into_iter().chain(&a.evidence_rows);
    Listed {
        saving: a.worth.short(),
        evidence: evidence.filter(|e| !e.is_empty()).cloned().collect(),
        prompt: { tip.button.as_ref() }
            .filter(|b| b.kind == Press::Fill)
            .map(|b| b.text.trim().to_string()),
        // A snooze and `cctop query advice` name the rule.
        foot: match a.since_turn {
            0 => format!("{} · {}", a.rule, a.foot),
            n => format!("{} · since turn {n} · {}", a.rule, a.foot),
        },
        about: None,
        tip,
    }
}

/// `about $1.80 less per turn if you start fresh`; none for a time, a hard
/// stop and a tip whose saving nobody can measure.
fn number(a: &Advice) -> Option<Number> {
    let figure = a.worth.figure()?;
    let is_usd = matches!(a.worth, Worth::Usd { .. });
    let what = match (is_usd, a.worth.per()?) {
        (true, Per::Turn) => "less per turn",
        (true, Per::Once) => "less, once",
        (true, Per::Hour) => "less per hour",
        (false, Per::Turn) => "fewer tokens per turn",
        (false, Per::Once) => "fewer tokens, once",
        (false, Per::Hour) => "fewer tokens per hour",
    };
    let comma = if what.ends_with(", once") { "," } else { "" };
    Some(Number {
        art: crate::big::art(&figure),
        label: [what.to_string(), a.when.to_string()],
        line: format!("about {figure} {what}{comma} {}", a.when),
    })
}

/// The newest turn that made a call.
struct LastTurn {
    usd: Option<f64>,
    tokens: u64,
}

/// What it took, in one unit.
#[derive(Clone, Copy)]
struct Took {
    amount: f64,
    is_usd: bool,
}

impl LastTurn {
    fn of(state: &State) -> LastTurn {
        let made = { state.agg.turns.iter().rev() }.find(|t| t.api_calls > 0);
        let costs = verdict::turn_costs(state);
        LastTurn {
            usd: made.and_then(|t| Some(costs.iter().rev().find(|c| c.0 == t.number)?.1)),
            tokens: state.fresh_tokens().map_or(0, |(last, _)| last),
        }
    }

    /// In dollars as the Coach's last column, without a price in tokens.
    fn priced(&self) -> Option<Took> {
        let usd = self.usd.filter(|usd| is_shown(*usd));
        usd.map(|amount| Took {
            amount,
            is_usd: true,
        })
        .or(self.read())
    }

    fn read(&self) -> Option<Took> {
        (self.tokens > 0).then_some(Took {
            amount: self.tokens as f64,
            is_usd: false,
        })
    }
}

impl Took {
    fn figure(&self) -> String {
        match self.is_usd {
            true => money(self.amount),
            false => fmt::tokens(self.amount as u64),
        }
    }

    fn value(&self) -> String {
        match self.is_usd {
            true => self.figure(),
            false => format!("{} tokens", self.figure()),
        }
    }

    fn bar(&self) -> Bar {
        Bar {
            name: LAST,
            value: self.value(),
            share: 1.0,
            inside: None,
        }
    }
}

/// The last turn, and one like it with the tip where each turn gets cheaper.
fn bars(last: &LastTurn, a: &Advice) -> Vec<Bar> {
    let (took, less) = match a.worth {
        Worth::Usd { usd, per } => (last.priced(), (per == Per::Turn).then_some((usd, true))),
        Worth::Tokens { tokens, per } => {
            let less = (per == Per::Turn).then_some((tokens as f64, false));
            (last.read(), less)
        }
        _ => return Vec::new(),
    };
    let Some(took) = took else {
        return Vec::new();
    };
    let less = less.filter(|(less, is_usd)| *is_usd == took.is_usd && *less < took.amount);
    let with = less.map(|(less, _)| {
        let of = |amount| Took { amount, ..took };
        let after = of(took.amount - less);
        Bar {
            name: match a.fresh {
                true => "A turn after /clear",
                false => "A turn like it, with the tip",
            },
            value: match took.is_usd {
                true => format!("≈{}", money_left(took.amount, less)),
                false => format!("≈{}", after.value()),
            },
            share: after.amount / took.amount,
            inside: Some(format!("≈{} saved", of(less).figure())),
        }
    });
    [took.bar()].into_iter().chain(with).collect()
}

/// The other tips in one line, at most two of them by name, longest first.
fn rest(others: &[Advice]) -> Vec<String> {
    let name = |i: usize| inside(others[i].tip);
    let first = |n: usize| format!("Later: {}, and {n} more", name(0));
    match others.len() {
        // The best one's evidence is behind the row too.
        0 => vec!["What this is based on".into()],
        1 => vec![format!("Later: {}", name(0)), "1 more tip".into()],
        2 => vec![
            format!("Later: {}, and {}", name(0), name(1)),
            first(1),
            "2 more tips".into(),
        ],
        n => vec![
            format!("Later: {}, {}, and {} more", name(0), name(1), n - 2),
            first(n - 1),
            format!("{n} more tips"),
        ],
    }
}

fn notes(tips: &Tips) -> Vec<String> {
    let all = rules::all();
    let name = |id: &str| all.iter().find(|r| r.id() == id).map_or("", |r| r.name());
    let snoozed = tips.snoozed.iter().map(|(id, until)| match until {
        Some(turn) => format!("Snoozed until turn {turn}: {}", inside(name(id))),
        None => format!("Snoozed for this session: {}", inside(name(id))),
    });
    let mode = tips.mode.filter(|m| *m != SessionMode::Interactive);
    let mode = mode.map(|m| format!("Session mode: {}", m.label()));
    snoozed.chain(mode).collect()
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use crate::advisor::rules::witness;
    use crate::coach_page::tests_support::{fresh as grown, quiet, session};
    use crate::metrics::Pricing;

    /// The tip of `rule` on `s`, as the engine lists it from turn 3 on.
    pub fn tip_of(rule: &str, s: &State) -> Advice {
        let all = rules::all();
        let rule = all.iter().find(|r| r.id() == rule).unwrap();
        let mut a = rule.evaluate(s).unwrap();
        a.since_turn = 3;
        a
    }

    pub fn page_with(s: &State, all: &[Advice], snoozed: &[&'static str]) -> AdvisorPage {
        let until = |id: &&'static str| (*id, Some(12));
        page(
            s,
            &Tips {
                all,
                has_slot: true,
                is_off: false,
                snoozed: snoozed.iter().map(until).collect(),
                mode: Some(SessionMode::Interactive),
            },
        )
    }

    pub fn page_of(s: &State) -> AdvisorPage {
        page(s, &Tips::of_engine(&Engine::for_state(s)))
    }

    /// A witness, else the fixture of this name.
    pub fn named(name: &str) -> State {
        let made = witness::at_their_clocks().into_iter();
        let found = made.into_iter().find(|(n, _)| *n == name);
        found.map_or_else(|| witness::fixture_ended(name), |(_, s)| s)
    }

    /// Each kind of saving, and the states without one.
    pub fn made_up() -> &'static [(&'static str, AdvisorPage)] {
        static ALL: std::sync::OnceLock<Vec<(&'static str, AdvisorPage)>> =
            std::sync::OnceLock::new();
        ALL.get_or_init(all)
    }

    fn all() -> Vec<(&'static str, AdvisorPage)> {
        let fresh = || grown();
        // A23 needs a price: a task that is done does not.
        let unpriced = || {
            let mut s = named("a42_grown");
            witness::unpriced(&mut s);
            s
        };
        let compact = || tip_of("A06", &named("a06_two"));
        let first = |rule: &str, s: State| {
            let tip = tip_of(rule, &s);
            page_with(&s, &[tip], &[])
        };
        let many = || {
            let s = fresh();
            let others = ["a32", "a09", "a10"].map(|n| tip_of(&n.to_uppercase(), &named(n)));
            let all: Vec<Advice> = [tip_of("A23", &s)].into_iter().chain(others).collect();
            page_with(&s, &all, &["A03", "A17"])
        };
        // What a session on the dearest model can save.
        let large = || {
            let s = fresh();
            let mut a = tip_of("A23", &s);
            let per = Per::Turn;
            a.worth = Worth::Usd { usd: 128.5, per };
            page_with(&s, &[a], &[])
        };
        let off = |s: &State| {
            let mut engine = Engine::for_state(s);
            engine.exposed = false;
            page(s, &Tips::of_engine(&engine))
        };
        let start = || {
            let mut s = State::new(Pricing::bundled());
            s.session.alive = true;
            s
        };
        let of = |s: State, rule| page_with(&s, &[tip_of(rule, &s), compact()], &[]);
        vec![
            ("fresh", of(fresh(), "A23")),
            ("tokens", of(unpriced(), "A42")),
            ("many", many()),
            ("large", large()),
            ("once", first("A02", named("r"))),
            ("hour", first("A27", witness::loops("/loop 5m"))),
            ("turn", first("A07", named("a07_grown"))),
            ("seconds", first("A10", named("b"))),
            ("stop", first("A32", named("d"))),
            ("none", first("A41", named("a19"))),
            ("nothing", page_with(&quiet(), &[], &[])),
            ("snoozed", page_with(&quiet(), &[], &["A23"])),
            ("start", page_of(&start())),
            ("off", off(&grown())),
        ]
    }

    /// Every session the pages of the coach and the advisor are compared on.
    pub fn sessions() -> Vec<(String, State)> {
        let mut all = witness::every_state();
        for n in [2, 14, 60] {
            all.push((format!("{n} turns"), session(n, 412_000, |_, _| {})));
        }
        all.push(("grown".into(), grown()));
        all.push(("quiet".into(), quiet()));
        let plain = all.clone();
        for (name, mut s) in plain {
            witness::unpriced(&mut s);
            all.push((format!("{name} without a price"), s));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::witness;
    use crate::advisor::HANDOFF;

    fn made(name: &str) -> AdvisorPage {
        let found = made_up().iter().find(|(n, _)| *n == name);
        found.unwrap().1.clone()
    }

    fn bars(p: &AdvisorPage) -> Vec<(&str, &str, Option<&str>)> {
        { p.bars.iter() }
            .map(|b| (b.name, b.value.as_str(), b.inside.as_deref()))
            .collect()
    }

    #[test]
    fn dollars() {
        let p = made("fresh");
        let n = p.number.as_ref().unwrap();
        assert_eq!(n.art, crate::big::art("$1.81"));
        assert_eq!(n.label, ["less per turn", "if you start fresh"]);
        assert_eq!(n.line, "about $1.81 less per turn if you start fresh");
        assert_eq!(
            bars(&p),
            [
                ("Your last turn", "$2.09", None),
                ("A turn after /clear", "≈$0.28", Some("≈$1.81 saved")),
            ]
        );
        assert_eq!(p.bars[0].share, 1.0);
        let t = p.tip.as_ref().unwrap();
        assert_eq!((t.title, t.side), ("Start fresh after this task", ""));
        assert!(t.why.is_empty(), "{:?}", t.why);
        assert_eq!(said(&t.next), "ask for a hand-off note, then type /clear.");
        let bold: Vec<&str> = { t.next.iter() }
            .filter(|r| r.bold)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(bold, ["/clear"]);
        let b = t.button.as_ref().unwrap();
        assert_eq!((b.kind, b.text.as_str()), (Press::Fill, HANDOFF));
        assert_eq!(p.rest[0], "Later: compact with a focus at the next stop");
        assert_eq!(p.tips[0].saving, "≈$1.81/turn");
    }

    #[test]
    fn tokens() {
        let p = made("tokens");
        let said = serde_json::to_string(&(&p.number, &p.bars)).unwrap();
        assert!(!said.contains('$'), "{said}");
        let n = p.number.as_ref().unwrap();
        assert_eq!(n.label, ["fewer tokens per turn", "if you start fresh"]);
        assert_eq!(p.bars.len(), 2);
        assert!(p.bars.iter().all(|b| b.value.ends_with(" tokens")));
        let (last, fresh) = { named("a42_grown").fresh_tokens().unwrap() };
        let after = format!("≈{} tokens", fmt::tokens(fresh));
        assert_eq!(p.bars[1].value, after);
        assert!((p.bars[1].share - fresh as f64 / last as f64).abs() < 1e-9);
        let less = fmt::tokens(last - fresh);
        assert_eq!(p.bars[1].inside, Some(format!("≈{less} saved")));
        assert_eq!(n.line.split(' ').nth(1), Some(&*less));
    }

    #[test]
    fn once_and_per_hour() {
        for (name, label, line) in [
            ("once", "less, once", " less, once, if you reply in time"),
            ("hour", "less per hour", " less per hour after a /clear"),
        ] {
            let p = made(name);
            let n = p.number.unwrap();
            assert_eq!(n.label[0], label);
            assert!(n.line.ends_with(line), "{}", n.line);
            assert_eq!(p.bars.len(), 1, "{name}");
        }
        let p = made("turn");
        assert_eq!(p.bars[1].name, "A turn like it, with the tip");
    }

    #[test]
    fn seconds() {
        let p = made("seconds");
        assert!(p.number.is_none() && p.bars.is_empty());
        assert!(said(&p.tip.unwrap().why).contains("9 minutes"));
        assert_eq!(p.tips[0].saving, "~9:09 once");
    }

    #[test]
    fn a_hard_stop_and_no_saving() {
        for (name, saving) in [("stop", "avoids a hard stop"), ("none", "")] {
            let p = made(name);
            assert!(p.number.is_none() && p.bars.is_empty(), "{name}");
            assert!(!p.tip.unwrap().why.is_empty(), "{name}");
            assert_eq!(p.tips[0].saving, saving);
        }
    }

    #[test]
    fn nothing_to_save() {
        let p = made("nothing");
        assert_eq!(p.quiet, Some("Nothing to save right now"));
        assert!(p.tip.is_none() && p.rest.is_empty() && p.tips.is_empty());
        let s = crate::coach_page::tests_support::quiet();
        let coach = crate::coach_page::tests_support::page_of(&s, 62);
        let last = coach.ends.unwrap().1.value;
        assert_eq!(bars(&p), [("Your last turn", last.as_str(), None)]);
        assert_eq!((p.snoozed, p.notes.len()), (None, 0));
        let p = made("snoozed");
        assert_eq!(p.snoozed.as_deref(), Some("1 tip is snoozed."));
        let mut s = s;
        witness::unpriced(&mut s);
        assert!(page_of(&s).bars[0].value.ends_with(" tokens"));
    }

    #[test]
    fn the_empty_states() {
        let only = |empty| AdvisorPage {
            empty: Some(empty),
            ..AdvisorPage::default()
        };
        assert_eq!(made("start"), only("turn 1 has not started yet"));
        assert_eq!(made("off"), only("The coach is off for this session"));
        // Nothing more is to come.
        let ended = State::new(crate::metrics::Pricing::bundled());
        assert_eq!(page_of(&ended), only("This session has no turn"));
        let mut asked = ended;
        asked.session.alive = true;
        asked.apply(&rules::fixtures::prompt("2026-01-01T00:00:00Z"));
        assert_eq!(page_of(&asked), only("turn 1 has no answer yet"));
        asked.session.alive = false;
        assert_eq!(page_of(&asked), only("turn 1 got no answer"));
        asked.apply(&rules::fixtures::prompt("2026-01-01T00:01:00Z"));
        assert_eq!(page_of(&asked), only("No turn got an answer"));
    }

    #[test]
    fn coach_and_advisor_never_differ() {
        let (mut dollars, mut in_tokens) = (0, 0);
        for (name, s) in sessions() {
            let engine = Engine::for_state(&s);
            let p = page(&s, &Tips::of_engine(&engine));
            let advice = crate::query::advice_of(&engine);
            for columns in [62, 105] {
                let coach = crate::coach::snapshot_at(&s, &engine, Some(columns));
                let at = format!("{name} at {columns}");
                let c = &coach.page;
                let Some(rule) = c.tip.rule else { continue };
                let t = p.tip.as_ref().unwrap();
                assert_eq!((t.rule, t.title, t.side), (rule, c.tip.title, c.tip.side));
                assert_eq!(t.button, c.tip.button, "{at}");
                let saving = &p.tips[0].saving;
                assert_eq!(&coach.nudge.unwrap().saving, saving, "{at}");
                assert_eq!(&advice["items"][0]["saving"], saving, "{at}");
                let figure = { p.number.as_ref() }
                    .map(|n| n.line.split(' ').nth(1).unwrap().to_string())
                    .unwrap_or_default();
                let is_usd = figure.starts_with('$');
                dollars += usize::from(is_usd);
                in_tokens += usize::from(!is_usd && !figure.is_empty());
                if let Some(after) = &c.after {
                    assert_eq!(after.words[1], format!("{figure} less"), "{at}");
                    assert_eq!(p.bars[1].value, after.value, "{at}");
                }
                // What the Coach's sentence names is the number.
                if let Some((_, gain)) = said(&c.tip.why).split_once("save about ") {
                    assert!(gain.starts_with(&figure) && is_usd, "{at}: {gain}");
                }
                if let (true, Some(b), Some(ends)) = (is_usd, p.bars.first(), &c.ends) {
                    assert_eq!(b.value, ends.1.value, "{at}");
                }
            }
        }
        assert!(dollars >= 6 && in_tokens >= 2, "{dollars} {in_tokens}");
    }

    #[test]
    fn the_bars_add_up() {
        let all = sessions().into_iter().map(|(name, s)| (name, page_of(&s)));
        let made = made_up().iter().map(|(n, p)| (n.to_string(), p.clone()));
        let mut both = 0;
        for (name, p) in all.chain(made) {
            assert!(p.bars.len() <= 2, "{name}");
            for b in &p.bars {
                assert!(b.share > 0.0 && b.share <= 1.0, "{name}: {b:?}");
            }
            let [last, after] = &p.bars[..] else { continue };
            let usd = |s: &str| s.trim_start_matches(['≈', '$']).parse::<f64>().ok();
            let (Some(last), Some(after)) = (usd(&last.value), usd(&after.value)) else {
                continue;
            };
            let line = p.number.unwrap().line;
            let less = usd(line.split(' ').nth(1).unwrap()).unwrap();
            // As printed: nobody should find a cent missing.
            assert!((last - after - less).abs() < 1e-6, "{name}: {line}");
            both += 1;
        }
        assert!(both >= 3, "{both}");
        // More than the last turn cost: the number stands, the bar does not.
        assert_eq!(made_up()[3].0, "large");
        assert_eq!(made_up()[3].1.bars.len(), 1);
    }

    /// A turn that rounds to no cents is told in tokens.
    #[test]
    fn no_bar_says_zero_dollars() {
        for (name, rule) in [("a25", "A25"), ("a04_reads", "A04"), ("a04_churn", "A04")] {
            let s = named(name);
            let p = page_with(&s, &[tip_of(rule, &s)], &[]);
            for b in &p.bars {
                assert!(!b.value.contains("$0.00"), "{name}: {b:?}");
            }
        }
    }

    #[test]
    fn every_tip_is_listed_with_its_evidence() {
        for (name, s) in sessions() {
            let engine = Engine::for_state(&s);
            let p = page(&s, &Tips::of_engine(&engine));
            let listed: Vec<&str> = p.tips.iter().map(|t| t.tip.rule).collect();
            let ranked: Vec<&str> = engine.current.iter().map(|a| a.rule).collect();
            assert_eq!(listed, ranked, "{name}");
            for t in &p.tips {
                assert!(!t.tip.why.is_empty() && !t.evidence.is_empty(), "{name}");
                assert!(!t.tip.title.is_empty(), "{name}");
                // The name a snooze and `cctop query advice` give it.
                let id = format!("{} · ", t.tip.rule);
                assert!(t.foot.starts_with(&id) && t.foot.len() > id.len(), "{name}");
                // The pane has no such keys.
                let keys = t.foot.contains("(i or m") && !t.foot.contains("cctop run");
                assert!(!keys, "{name}: {}", t.foot);
            }
            assert_eq!(p.rest.is_empty(), listed.is_empty(), "{name}");
            assert!(p.tips.iter().skip(1).all(|t| t.about.is_none()), "{name}");
        }
        let p = made("many");
        assert_eq!(
            p.rest,
            [
                "Later: run the tests now, allow this command for good, and 1 more",
                "Later: run the tests now, and 2 more",
                "3 more tips"
            ]
        );
        assert_eq!(
            p.notes,
            [
                "Snoozed until turn 12: large tool results",
                "Snoozed until turn 12: heavy always-on context"
            ]
        );
        assert!(made("fresh").tips[0].about.is_some());
        assert_eq!(made("once").rest, ["What this is based on"]);
    }

    #[test]
    fn a_tip_that_waits_for_the_slot_says_later() {
        let s = crate::coach_page::tests_support::fresh();
        let all = [tip_of("A23", &s)];
        let tips = |has_slot| Tips {
            all: &all,
            has_slot,
            is_off: false,
            snoozed: Vec::new(),
            mode: None,
        };
        let side = |has_slot| page(&s, &tips(has_slot)).tip.unwrap().side;
        assert_eq!((side(true), side(false)), ("", "later"));
    }

    /// The page's `Snooze` is the coach's: the next tip takes the place.
    #[test]
    fn a_snoozed_tip_leaves_the_page() {
        let s = crate::coach_page::tests_support::fresh();
        let mut engine = Engine::for_state(&s);
        let rules = |p: &AdvisorPage| p.tips.iter().map(|t| t.tip.rule).collect::<Vec<_>>();
        let before = page(&s, &Tips::of_engine(&engine));
        assert_eq!(rules(&before), ["A23", "A06"]);
        engine.snooze("A23", s.agg.human_turns(), s.now_ms);
        engine.evaluate(&s);
        let after = page(&s, &Tips::of_engine(&engine));
        assert_eq!(rules(&after), ["A06"]);
        let tip = after.tip.unwrap();
        assert_eq!(tip.title, "Compact with a focus at the next stop");
        assert!(after.notes[0].starts_with("Snoozed until turn 19: "));
        engine.snooze("A06", s.agg.human_turns(), s.now_ms);
        engine.evaluate(&s);
        let last = page(&s, &Tips::of_engine(&engine));
        assert_eq!(last.quiet, Some("Nothing to save right now"));
        assert_eq!(last.snoozed.as_deref(), Some("2 tips are snoozed."));
        assert_eq!(last.bars.len(), 1);
    }

    /// Command shapes, file names, counts and fixed words only.
    #[test]
    fn no_prompt_no_output_no_argument() {
        let mut s = crate::coach_page::tests_support::session(8, 412_000, |s, t| {
            let at = crate::coach_page::tests_support::at(t, 10);
            let line = serde_json::json!({"type": "user", "timestamp": at, "promptSource": "typed", "message": {"role": "user", "content": "zebra prompt"}});
            s.apply(&crate::transcript::Line::parse(&line.to_string()).unwrap());
            let id = format!("b{t}");
            witness::bash(s, &id, &at, "cargo test zebra", "zebra 1 failed", "");
        });
        witness::permission_ask(&mut s, "gh api zebra", None);
        for (name, s) in [("made up", s), ("loop", witness::loops("/loop zebra"))] {
            let text = serde_json::to_string(&page_of(&s)).unwrap();
            assert!(text.contains("tips") && !text.contains("zebra"), "{name}");
        }
    }
}
