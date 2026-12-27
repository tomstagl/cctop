//! `cctop serve`: one resident engine for the pane (issue #76). It loads the
//! session once, reads on as the files grow, and writes one JSON line on
//! stdout only when an answer changed, plus a slow beat. What it answers is
//! what `cctop query <verb>` prints at the same moment: both go through
//! [`crate::query::answer_round`]. The protocol is in `docs/serve.md`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Map, Value};

pub use crate::load::Target;
use crate::overview::Palette;
use crate::pane_draw::{CellPx, PaneDraw, Screen, MAX_FRAMES};

/// How often the loop looks at the transcript and its parent.
pub const WATCH_MS: u64 = 250;
/// The cadence while the pane says a turn runs.
pub const BUSY_MS: u64 = 2_000;
/// The cadence otherwise.
pub const IDLE_MS: u64 = 10_000;
/// Two computations are at least this far apart.
pub const MIN_GAP_MS: u64 = 1_000;
/// ... and at least this many times the last one's length (#73's rule).
pub const SLOW_FACTOR: u32 = 4;
/// The gap and the cadence never grow past this.
pub const MAX_GAP_MS: u64 = 60_000;
/// A beat (a round without answers) after this long without a line.
pub const BEAT_MS: u64 = 10_000;
/// The largest cell side a want may give, in pixels: what charts.wasm takes.
pub const CELL_PX_MAX: u32 = 64;

/// No input line for this long ends the engine: its pane is gone.
pub const LEASE_MS: u64 = 60_000;

/// What the pane wants: the verbs, the overview's turns, and whether a turn
/// runs and the pane is shown; from a pane that takes the charts drawn
/// (#77), its body width, the cell's pixels for pictures (none: cells) and
/// how many in-between frames a changed chart brings (#80); the palette its
/// charts are drawn in; and which of the page's details is open (#79).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Want {
    pub verbs: Vec<String>,
    #[serde(rename = "maxTurns")]
    pub max_turns: Option<usize>,
    pub busy: bool,
    pub shown: bool,
    #[serde(default)]
    pub columns: Option<u16>,
    #[serde(default)]
    pub cell: Option<CellPx>,
    #[serde(default)]
    pub frames: u8,
    /// The background the pane sits on (#78).
    #[serde(default)]
    pub palette: Palette,
    /// What is open: `context`, `cache`, `cost` or `tools` of the Overview,
    /// `coach`, or absent the Overview page.
    #[serde(default)]
    pub body: Option<String>,
}

impl Want {
    /// The charts' drawing asked for.
    pub fn draw(&self) -> Option<Draw> {
        self.columns.map(|columns| Draw {
            columns,
            cell: self.cell,
            frames: self.frames.min(MAX_FRAMES),
            screen: Screen::of(self.body.as_deref()).unwrap_or_default(),
        })
    }
}

/// How the charts are drawn: the pane's body width, the cell's pixels for
/// pictures (none: cells), the in-between frames, and what is open.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Draw {
    pub columns: u16,
    pub cell: Option<CellPx>,
    pub frames: u8,
    pub screen: Screen,
}

/// One line from the pane, or the end of its input.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Want(Want),
    /// Answer now (also while hidden): these verbs, or every wanted one.
    /// `fresh` forgets what was sent for them, so they come in full.
    Poll {
        verbs: Option<Vec<String>>,
        fresh: bool,
    },
    /// The pane is still there.
    Lease,
    /// stdin ended or failed.
    Closed,
}

#[derive(serde::Deserialize)]
struct PollBody {
    verbs: Option<Vec<String>>,
    #[serde(default)]
    fresh: bool,
}

/// One stdin line; unknown keys beside a known one are ignored (a newer pane).
pub fn parse_control(line: &str) -> Result<Control, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or("not an object")?;
    if let Some(w) = o.get("want") {
        let want: Want = serde_json::from_value(w.clone()).map_err(|e| format!("want: {e}"))?;
        // The cell the wasm takes (1..=64 pixels a side): any other is no cell to draw at.
        if want
            .cell
            .is_some_and(|c| !(1..=CELL_PX_MAX).contains(&c.w) || !(1..=CELL_PX_MAX).contains(&c.h))
        {
            return Err("want: cell out of 1..=64".into());
        }
        // The width `query --columns` takes.
        if want.columns.is_some_and(|c| !(1..=1024).contains(&c)) {
            return Err("want: columns out of 1..=1024".into());
        }
        if Screen::of(want.body.as_deref()).is_none() {
            return Err("want: no such body".into());
        }
        return Ok(Control::Want(want));
    }
    if let Some(p) = o.get("poll") {
        let p: PollBody = serde_json::from_value(p.clone()).map_err(|e| format!("poll: {e}"))?;
        return Ok(Control::Poll {
            verbs: p.verbs,
            fresh: p.fresh,
        });
    }
    if o.contains_key("lease") {
        return Ok(Control::Lease);
    }
    Err("no want, poll or lease".into())
}

/// `value` as one line of ASCII JSON (every char above 0x7F as \uXXXX,
/// surrogate pairs above the BMP), then `\n` and a flush. A piece of the line
/// can then never split a character.
pub fn write_line<W: std::io::Write>(out: &mut W, value: &Value) -> std::io::Result<()> {
    let text = value.to_string();
    let mut line = String::with_capacity(text.len() + 1);
    for c in text.chars() {
        if c.is_ascii() {
            line.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                line.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    line.push('\n');
    out.write_all(line.as_bytes())?;
    out.flush()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// When to compute, on a clock the caller passes (time since the start).
#[derive(Debug, Clone)]
pub struct Schedule {
    busy: bool,
    shown: bool,
    last_start: Option<Duration>,
    last_took: Duration,
    last_sent: Option<Duration>,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule::new()
    }
}

impl Schedule {
    /// Idle, shown, nothing computed or sent.
    pub fn new() -> Schedule {
        Schedule {
            busy: false,
            shown: true,
            last_start: None,
            last_took: Duration::ZERO,
            last_sent: None,
        }
    }

    pub fn set(&mut self, busy: bool, shown: bool) {
        self.busy = busy;
        self.shown = shown;
    }

    /// The least time between two computations: `MIN_GAP_MS`, or
    /// `SLOW_FACTOR` times the last one's length, at most `MAX_GAP_MS`.
    pub fn gap(&self) -> Duration {
        (self.last_took * SLOW_FACTOR)
            .max(ms(MIN_GAP_MS))
            .min(ms(MAX_GAP_MS))
    }

    fn cadence(&self) -> Duration {
        ms(if self.busy { BUSY_MS } else { IDLE_MS })
            .max(self.gap())
            .min(ms(MAX_GAP_MS))
    }

    /// Due now: shown, and nothing computed yet, the cadence ran out, or the
    /// transcript `grew` and the gap passed. Hidden it never is.
    pub fn due(&self, now: Duration, grew: bool) -> bool {
        if !self.shown {
            return false;
        }
        let Some(start) = self.last_start else {
            return true;
        };
        let since = now.saturating_sub(start);
        since >= self.cadence() || (grew && since >= self.gap())
    }

    pub fn computed(&mut self, started: Duration, took: Duration) {
        // The first is the full load: the rounds after it read on, and
        // only they say what one costs (#73's rule).
        self.last_took = if self.last_start.is_some() {
            took
        } else {
            Duration::ZERO
        };
        self.last_start = Some(started);
    }

    pub fn sent(&mut self, at: Duration) {
        self.last_sent = Some(at);
    }

    /// Shown, and `BEAT_MS` passed since the last line.
    pub fn beat_due(&self, now: Duration) -> bool {
        self.shown
            && self
                .last_sent
                .is_some_and(|at| now.saturating_sub(at) >= ms(BEAT_MS))
    }

    /// How long the loop may wait: until the next computation or beat, and
    /// never past `WATCH_MS` (the transcript and parent checks).
    pub fn wait(&self, now: Duration) -> Duration {
        let mut wait = ms(WATCH_MS);
        if self.shown {
            let next = match self.last_start {
                Some(start) => (start + self.cadence()).saturating_sub(now),
                None => Duration::ZERO,
            };
            wait = wait.min(next);
            if let Some(at) = self.last_sent {
                wait = wait.min((at + ms(BEAT_MS)).saturating_sub(now));
            }
        }
        wait
    }
}

/// What one computation has to say: the answers that changed since they were
/// last sent, every verb's error, and which verbs answered.
#[derive(Debug, Clone, Default)]
pub struct Round {
    pub answers: Map<String, Value>,
    pub errors: Map<String, Value>,
    pub answered: Vec<String>,
    /// The open screen's charts drawn at the pane's boxes, only those whose
    /// drawing changed since they were last sent; `null` for a box gone (#77).
    pub pictures: Map<String, Value>,
    /// What the pictures were drawn for, `{columns, cell, palette, body}`: only when asked.
    pub drawn_for: Option<Value>,
    /// An error appeared or went away since the last round of these verbs.
    errors_moved: bool,
}

impl Round {
    /// Whether the pane has anything to learn from it.
    pub fn is_news(&self) -> bool {
        !self.answers.is_empty() || !self.pictures.is_empty() || self.errors_moved
    }

    pub fn to_message(&self, seq: u64, ms: u64) -> Value {
        let mut m = json!({
            "kind": "round",
            "seq": seq,
            "ms": ms,
            "answers": self.answers,
            "errors": self.errors,
            "answered": self.answered,
        });
        if let Some(drawn_for) = &self.drawn_for {
            m["pictures"] = Value::Object(self.pictures.clone());
            m["drawnFor"] = drawn_for.clone();
        }
        m
    }
}

/// One kept session and what was last sent for each verb.
pub struct Answers {
    kept: crate::load::Kept,
    target: Target,
    /// Each verb's answer as last sent, compact.
    sent: HashMap<String, String>,
    /// Each verb's error as last seen.
    errors: HashMap<String, Value>,
    /// The charts' drawing, for the width, cell, frames and palette it was
    /// made for.
    draw: Option<((Draw, Palette), PaneDraw)>,
    /// Each picture as last sent, compact and without its frames.
    pictures_sent: HashMap<String, String>,
}

impl Answers {
    pub fn new(target: Target) -> Answers {
        Answers {
            kept: Default::default(),
            target,
            sent: HashMap::new(),
            errors: HashMap::new(),
            draw: None,
            pictures_sent: HashMap::new(),
        }
    }

    /// The drawing for `want`: kept while its width, cell, screen and palette
    /// hold; a new one forgets what was sent, so every picture comes again.
    /// Another number of frames is none: nothing drawn so far depends on it.
    fn set_drawing(&mut self, want: Option<(Draw, Palette)>) {
        if self.draw.as_ref().map(|(d, _)| *d) == want {
            return;
        }
        if let (Some(((d, palette), draw)), Some((w, p))) = (&mut self.draw, want) {
            if (
                Draw {
                    frames: w.frames,
                    ..*d
                },
                *palette,
            ) == (w, p)
            {
                draw.set_frames(w.frames);
                *d = w;
                return;
            }
        }
        self.draw = want.map(|w| {
            let (d, palette) = w;
            let draw = PaneDraw::new(d.columns, d.cell, d.frames, palette, d.screen);
            (w, draw)
        });
        self.pictures_sent.clear();
    }

    /// The verb whose answer carries the drawings: the open screen's.
    fn drawn_verb(&self) -> &'static str {
        let screen = self.draw.as_ref().map(|((d, _), _)| d.screen);
        screen.unwrap_or_default().verb()
    }

    /// Takes the drawings out of the open screen's answer and keeps for
    /// `round.pictures` only those that changed since they were last sent,
    /// with `null` for a box no longer drawn. The in-between frames (#80) are
    /// no part of that comparison, and go out only over a drawing the pane
    /// already has: it moves from that one.
    fn pictures(&mut self, answer: &mut Value, round: &mut Round) {
        let mut now: HashMap<String, Value> = HashMap::new();
        let mut charts: Vec<&mut Value> = Vec::new();
        if let Some(o) = answer.as_object_mut() {
            for (field, v) in o.iter_mut() {
                let v = match field.as_str() {
                    "charts" => Some(v),
                    "page" => v.get_mut("charts"),
                    _ => None,
                };
                charts.extend(v.and_then(Value::as_array_mut).into_iter().flatten());
            }
        }
        for c in charts {
            let Some(c) = c.as_object_mut() else { continue };
            for field in ["drawn", "bar_drawn"] {
                if let Some(d) = c.remove(field) {
                    if let Some(key) = d["key"].as_str() {
                        now.insert(key.to_string(), d);
                    }
                }
            }
        }
        self.pictures_sent.retain(|key, _| {
            let kept = now.contains_key(key);
            if !kept {
                round.pictures.insert(key.clone(), Value::Null);
            }
            kept
        });
        for (key, mut d) in now {
            let frames = d.as_object_mut().and_then(|d| d.remove("frames"));
            let text = d.to_string();
            if self.pictures_sent.get(&key) != Some(&text) {
                let had = self.pictures_sent.insert(key.clone(), text).is_some();
                if let Some(frames) = frames.filter(|_| had) {
                    d["frames"] = frames;
                }
                round.pictures.insert(key, d);
            }
        }
    }

    /// The state now and every verb in `verbs`, as `cctop query round` answers
    /// them; only answers whose compact text differs from the last one sent
    /// for that verb go in `answers`. `Err` when the session cannot be
    /// loaded; a panic in the load is caught and is an `Err` too.
    ///
    /// With `draw` (#77) the open screen's charts are drawn at the pane's boxes
    /// and sent in `pictures` apart from the answer, each only when its
    /// drawing changed. `palette` is what they, and the overview's own cells,
    /// are drawn in.
    pub fn round(
        &mut self,
        verbs: &[String],
        max_turns: usize,
        draw: Option<Draw>,
        palette: Palette,
    ) -> Result<Round, String> {
        // The verb the wanted screen's charts are in. A round of others (a
        // snooze's poll beside the Overview) leaves the drawing as it is; the
        // screen no longer wanted is `keep_only`'s to forget.
        let verb = draw.map(|d| d.screen).unwrap_or_default().verb();
        let wants_drawing = verbs.iter().any(|v| v == verb);
        // What is behind a page asks for its verb and no drawing.
        let is_left = draw.is_none() && verbs.iter().any(|v| v == self.drawn_verb());
        if wants_drawing || is_left {
            self.set_drawing(draw.map(|d| (d, palette)));
        }
        let (kept, target) = (&mut self.kept, &self.target);
        let drawing = self.draw.as_mut().map(|(_, d)| d);
        let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut state = kept.state(target).map_err(|e| e.to_string())?;
            crate::query::take_advice(&mut state);
            Ok::<_, String>(crate::query::answer_round_drawn(
                &mut state, verbs, max_turns, palette, drawing,
            ))
        }));
        let value = match loaded {
            Ok(v) => v?,
            Err(_) => {
                // What was read may be half applied: start over next time.
                self.kept = Default::default();
                return Err("the session's load panicked".into());
            }
        };
        let mut round = Round::default();
        let mut value = value;
        if let Some((d, _)) = self.draw.as_ref().filter(|_| wants_drawing) {
            let (d, palette) = *d;
            round.drawn_for = Some(json!({
                "columns": d.columns,
                "cell": d.cell,
                "palette": palette,
                "body": d.screen.body(),
            }));
            if let Some(answer) = value["answers"].get_mut(verb) {
                let mut answer = std::mem::take(answer);
                self.pictures(&mut answer, &mut round);
                value["answers"][verb] = answer;
            }
        }
        let answers = value["answers"].as_object().cloned().unwrap_or_default();
        let errors = value["errors"].as_object().cloned().unwrap_or_default();
        for verb in verbs {
            if let Some(answer) = answers.get(verb) {
                round.answered.push(verb.clone());
                let text = answer.to_string();
                if self.sent.get(verb) != Some(&text) {
                    self.sent.insert(verb.clone(), text);
                    round.answers.insert(verb.clone(), answer.clone());
                }
            }
            let error = errors.get(verb);
            if error.is_some() {
                // Sent in full once it answers again.
                self.sent.remove(verb);
            }
            if error != self.errors.get(verb) {
                round.errors_moved = true;
                match error {
                    Some(e) => self.errors.insert(verb.clone(), e.clone()),
                    None => self.errors.remove(verb),
                };
            }
        }
        round.errors = errors;
        Ok(round)
    }

    /// Forget what was sent for `verbs` (all when `None`): they come in full
    /// next time.
    pub fn forget(&mut self, verbs: Option<&[String]>) {
        match verbs {
            None => self.sent.clear(),
            Some(verbs) => {
                for v in verbs {
                    self.sent.remove(v);
                }
            }
        }
        let drawn = self.drawn_verb();
        if verbs.is_none_or(|v| v.iter().any(|v| v == drawn)) {
            self.pictures_sent.clear();
        }
    }

    /// Verbs no longer wanted are forgotten, so wanting them again sends them.
    pub fn keep_only(&mut self, verbs: &[String]) {
        self.sent.retain(|v, _| verbs.contains(v));
        let drawn = self.drawn_verb();
        if !verbs.iter().any(|v| v == drawn) {
            self.pictures_sent.clear();
        }
    }

    pub fn transcript(&self) -> Option<&Path> {
        self.kept.transcript()
    }
}

/// Why the engine ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    StdinClosed,
    StdoutBroken,
    Orphaned,
    LeaseExpired,
}

impl Exit {
    pub fn reason(self) -> &'static str {
        match self {
            Exit::StdinClosed => "stdin closed",
            Exit::StdoutBroken => "stdout broken",
            Exit::Orphaned => "its parent is gone",
            Exit::LeaseExpired => "lease expired",
        }
    }
}

/// The lease: `LEASE_MS`, or `CCTOP_SERVE_LEASE_MS` in a debug build (tests).
fn lease() -> Duration {
    let knob = cfg!(debug_assertions)
        .then(|| std::env::var("CCTOP_SERVE_LEASE_MS").ok())
        .flatten()
        .and_then(|v| v.parse().ok());
    ms(knob.unwrap_or(LEASE_MS))
}

fn parent_pid() -> i32 {
    // SAFETY: getppid has no preconditions and cannot fail.
    unsafe { libc::getppid() }
}

/// A file's length and change time, to tell that it grew.
/// What the engine counts as read after a round: the stamp before it when
/// there is one, so lines appended during the round still count as growth.
fn seen_after(
    before: Option<(u64, std::time::SystemTime)>,
    after: Option<(u64, std::time::SystemTime)>,
) -> Option<(u64, std::time::SystemTime)> {
    before.or(after)
}

fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The loop's state between two wakes.
struct Engine<W: std::io::Write> {
    out: W,
    started: std::time::Instant,
    answers: Answers,
    schedule: Schedule,
    want: Option<Want>,
    seq: u64,
    /// The transcript's stamp at the last computation.
    seen: Option<(u64, std::time::SystemTime)>,
    /// The error last sent in a `failed`, until a round answers.
    failure: Option<String>,
}

impl<W: std::io::Write> Engine<W> {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn write(&mut self, value: &Value) -> Result<(), Exit> {
        write_line(&mut self.out, value).map_err(|_| Exit::StdoutBroken)?;
        let now = self.now();
        self.schedule.sent(now);
        Ok(())
    }

    fn max_turns(&self) -> usize {
        self.want
            .as_ref()
            .and_then(|w| w.max_turns)
            .unwrap_or(crate::overview::DEFAULT_MAX_TURNS)
    }

    /// Computes `verbs` and writes the round when it is news, `always`, or
    /// a beat is due.
    fn compute(&mut self, verbs: &[String], always: bool) -> Result<(), Exit> {
        let start = self.now();
        let seen = self.answers.transcript().and_then(stamp);
        let draw = self.want.as_ref().and_then(Want::draw);
        let palette = self.want.as_ref().map(|w| w.palette).unwrap_or_default();
        let result = self.answers.round(verbs, self.max_turns(), draw, palette);
        let took = self.now().saturating_sub(start);
        self.schedule.computed(start, took);
        self.seen = seen_after(seen, self.answers.transcript().and_then(stamp));
        self.seq += 1;
        let took_ms = took.as_millis() as u64;
        match result {
            Ok(round) => {
                self.failure = None;
                if always || round.is_news() || self.schedule.beat_due(self.now()) {
                    self.write(&round.to_message(self.seq, took_ms))?;
                }
            }
            Err(error) => {
                if always
                    || self.failure.as_deref() != Some(error.as_str())
                    || self.schedule.beat_due(self.now())
                {
                    self.write(
                        &json!({"kind": "failed", "seq": self.seq, "ms": took_ms, "error": error}),
                    )?;
                }
                self.failure = Some(error);
            }
        }
        Ok(())
    }

    /// A round without answers, or nothing yet.
    /// A round without answers, or, while the engine fails, the failure
    /// again: an empty round would tell the pane all is well.
    fn beat(&self) -> Value {
        match &self.failure {
            Some(error) => json!({"kind": "failed", "seq": self.seq, "ms": 0, "error": error}),
            None => Round::default().to_message(self.seq, 0),
        }
    }

    fn wanted(&self) -> Vec<String> {
        self.want
            .as_ref()
            .map(|w| w.verbs.clone())
            .unwrap_or_default()
    }

    fn control(&mut self, control: Control) -> Result<(), Exit> {
        match control {
            Control::Want(want) => {
                if self.want.as_ref() == Some(&want) {
                    return Ok(());
                }
                let before = self.want.replace(want.clone());
                self.answers.keep_only(&want.verbs);
                self.schedule.set(want.busy, want.shown);
                // New verbs, turns, or shown again: answer at once.
                let moved = before.as_ref().is_none_or(|b| {
                    b.verbs != want.verbs
                        || b.max_turns != want.max_turns
                        || b.draw() != want.draw()
                        || b.palette != want.palette
                        || !b.shown
                });
                // Always answered: the pane waits for it (its charts at a
                // new width), also when the answer did not change.
                if want.shown && moved {
                    self.compute(&want.verbs, true)?;
                }
            }
            Control::Poll { verbs, fresh } => {
                let verbs = verbs.unwrap_or_else(|| self.wanted());
                if fresh {
                    self.answers.forget(Some(&verbs));
                }
                self.compute(&verbs, true)?;
            }
            Control::Lease | Control::Closed => {}
        }
        Ok(())
    }

    fn wake(&mut self) -> Result<(), Exit> {
        if self.want.is_none() {
            return Ok(());
        }
        let now = self.now();
        let grew = self
            .answers
            .transcript()
            .is_some_and(|t| stamp(t) != self.seen);
        if self.schedule.due(now, grew) {
            let verbs = self.wanted();
            return self.compute(&verbs, false);
        }
        if self.schedule.beat_due(now) {
            let beat = self.beat();
            self.write(&beat)?;
        }
        Ok(())
    }
}

/// A parent that changed: nobody holds the pane any more. Not pid 1 as
/// such: Claude Code itself may be pid 1 (a container's entrypoint); an
/// engine orphaned before it started ends with its lease.
fn orphaned(at_start: i32, now: i32) -> bool {
    now != at_start
}

/// Writes hello at once, then answers until one of [`Exit`]'s reasons. stdin
/// is read on a thread of its own; this thread waits for its lines at most
/// until the next computation, beat or watch.
pub fn run<W: std::io::Write>(
    target: Target,
    input: impl std::io::BufRead + Send + 'static,
    out: W,
) -> Exit {
    let parent = parent_pid();
    let lease = lease();
    let mut engine = Engine {
        out,
        started: std::time::Instant::now(),
        answers: Answers::new(target),
        schedule: Schedule::new(),
        want: None,
        seq: 0,
        seen: None,
        failure: None,
    };
    let hello = json!({
        "kind": "hello",
        "schema": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "verbs": crate::query::VERBS,
        // A want with `columns` gets the overview's charts drawn (#77).
        "draws": ["cells", "png"],
        // What `palette` in the want may be (#78): without this the pane's wasm draws.
        "palettes": ["dark", "light"],
    });
    if write_line(&mut engine.out, &hello).is_err() {
        return Exit::StdoutBroken;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let control = parse_control(&line).unwrap_or_else(|_| {
                // Never its text: it may hold what other mods should not see.
                eprintln!("cctop serve: ignored a line of {} bytes", line.len());
                Control::Lease
            });
            if tx.send(control).is_err() {
                return;
            }
        }
        let _ = tx.send(Control::Closed);
    });
    let mut last_input = engine.now();
    loop {
        let now = engine.now();
        let wait = if engine.want.is_some() {
            engine.schedule.wait(now)
        } else {
            ms(WATCH_MS)
        };
        let step = match rx.recv_timeout(wait) {
            Ok(Control::Closed) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Exit::StdinClosed
            }
            Ok(control) => {
                let step = engine.control(control);
                // From the end of what it computed: leases sent meanwhile
                // wait in the channel.
                last_input = engine.now();
                step
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(()),
        };
        if let Err(exit) = step {
            return exit;
        }
        if orphaned(parent, parent_pid()) {
            return Exit::Orphaned;
        }
        if engine.now().saturating_sub(last_input) >= lease {
            return Exit::LeaseExpired;
        }
        if let Err(exit) = engine.wake() {
            return exit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    fn fixture(name: &str) -> Answers {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        Answers::new(Target {
            session: Some(path.to_string_lossy().into_owned()),
            ..Target::default()
        })
    }

    fn engine(answers: Answers) -> Engine<Vec<u8>> {
        Engine {
            out: Vec::new(),
            started: std::time::Instant::now(),
            answers,
            schedule: Schedule::new(),
            want: None,
            seq: 0,
            seen: None,
            failure: None,
        }
    }

    fn sent(e: &Engine<Vec<u8>>) -> Vec<Value> {
        String::from_utf8_lossy(&e.out)
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// Fresh review of #76, 1: while the engine fails, its beat says so;
    /// an empty round would tell the pane all is well and it never went
    /// stale.
    #[test]
    fn a_failing_engines_beat_is_a_failure() {
        let mut e = engine(fixture("fixtures/session-b.jsonl"));
        e.failure = Some("no session matches".into());
        assert_eq!(e.beat()["kind"], "failed");
        assert_eq!(e.beat()["error"], "no session matches");
        e.failure = None;
        assert_eq!(e.beat()["kind"], "round");
    }

    /// Fresh review of #76, 2: a want whose turns or verbs moved is always
    /// answered, also when the answer is the same (fewer turns than both
    /// caps): the pane waits for it to draw its charts at the new width.
    #[test]
    fn a_moved_want_is_answered_even_unchanged() {
        let mut e = engine(fixture("fixtures/session-a.jsonl"));
        let want = |turns| {
            Control::Want(Want {
                verbs: vec!["overview".into()],
                max_turns: Some(turns),
                busy: false,
                shown: true,
                columns: None,
                cell: None,
                frames: 0,
                palette: Palette::Dark,
                body: None,
            })
        };
        e.control(want(400)).unwrap();
        e.control(want(500)).unwrap();
        let lines = sent(&e);
        assert_eq!(lines.len(), 2, "lines sent");
        assert_eq!(lines[1]["kind"], "round");
    }

    /// Fresh review of #76, 3: Claude Code as pid 1 holds its engine.
    #[test]
    fn a_parent_that_is_pid_1_from_the_start_is_no_orphaning() {
        assert!(!orphaned(1, 1));
        assert!(!orphaned(4242, 4242));
        assert!(orphaned(4242, 1), "reparented to init");
    }

    fn all() -> Vec<String> {
        crate::query::VERBS.iter().map(|v| v.to_string()).collect()
    }

    fn keys(r: &Round) -> Vec<&str> {
        r.answers.keys().map(String::as_str).collect()
    }

    #[test]
    fn the_first_round_sends_every_verb_and_the_next_none() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let r = a.round(&all(), 50, None, Palette::Dark).unwrap();
        assert_eq!(r.answers.len(), crate::query::VERBS.len(), "{:?}", r.errors);
        assert_eq!(r.answered.len(), crate::query::VERBS.len());
        assert!(r.is_news());
        let r = a.round(&all(), 50, None, Palette::Dark).unwrap();
        assert!(r.answers.is_empty(), "{:?}", keys(&r));
        assert_eq!(r.answered.len(), crate::query::VERBS.len());
        assert!(!r.is_news());
        let m = r.to_message(7, 12);
        assert_eq!(m["kind"], "round");
        assert_eq!(m["seq"], 7);
        assert_eq!(m["ms"], 12);
        assert_eq!(
            m["answered"].as_array().unwrap().len(),
            crate::query::VERBS.len()
        );
    }

    #[test]
    fn a_new_max_turns_sends_the_overview_alone() {
        let mut a = fixture("fixtures/session-b.jsonl");
        a.round(&all(), 50, None, Palette::Dark).unwrap();
        // Fixture B has more than three turns.
        let r = a.round(&all(), 3, None, Palette::Dark).unwrap();
        assert_eq!(keys(&r), ["overview"]);
    }

    #[test]
    fn forget_and_keep_only_resend() {
        let mut a = fixture("fixtures/session-b.jsonl");
        a.round(&all(), 50, None, Palette::Dark).unwrap();
        a.forget(Some(&["coach".to_string()]));
        assert_eq!(
            keys(&a.round(&all(), 50, None, Palette::Dark).unwrap()),
            ["coach"]
        );
        a.keep_only(&["summary".to_string()]);
        let r = a
            .round(&["summary".into(), "coach".into()], 50, None, Palette::Dark)
            .unwrap();
        assert_eq!(keys(&r), ["coach"]);
        a.forget(None);
        assert_eq!(
            a.round(&all(), 50, None, Palette::Dark)
                .unwrap()
                .answers
                .len(),
            crate::query::VERBS.len()
        );
    }

    #[test]
    fn an_unknown_verb_is_an_error_not_a_panic() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let r = a.round(&["nope".into()], 50, None, Palette::Dark).unwrap();
        assert!(r.errors["nope"].as_str().unwrap().contains("no such verb"));
        assert!(r.answered.is_empty());
        assert!(r.is_news());
        let r = a.round(&["nope".into()], 50, None, Palette::Dark).unwrap();
        assert!(r.errors.contains_key("nope"));
        assert!(!r.is_news(), "the same error again is no news");
    }

    #[test]
    fn answers_name_their_transcript() {
        let mut a = fixture("fixtures/session-b.jsonl");
        assert_eq!(a.transcript(), None);
        a.round(&["summary".into()], 50, None, Palette::Dark)
            .unwrap();
        assert!(a
            .transcript()
            .unwrap()
            .ends_with("fixtures/session-b.jsonl"));
    }

    #[test]
    fn control_lines_parse() {
        assert_eq!(
            parse_control(
                r#"{"want":{"verbs":["summary"],"maxTurns":40,"busy":true,"shown":false}}"#
            ),
            Ok(Control::Want(Want {
                verbs: vec!["summary".into()],
                max_turns: Some(40),
                busy: true,
                shown: false,
                columns: None,
                cell: None,
                frames: 0,
                palette: Palette::Dark,
                body: None,
            }))
        );
        assert_eq!(
            parse_control(r#"{"poll":{"verbs":null,"fresh":false}}"#),
            Ok(Control::Poll {
                verbs: None,
                fresh: false
            })
        );
        assert_eq!(
            parse_control(r#"{"poll":{"verbs":["coach"],"fresh":true}}"#),
            Ok(Control::Poll {
                verbs: Some(vec!["coach".into()]),
                fresh: true
            })
        );
        assert_eq!(parse_control(r#"{"lease":true}"#), Ok(Control::Lease));
        assert!(matches!(
            parse_control(
                r#"{"want":{"verbs":[],"maxTurns":null,"busy":false,"shown":true},"later":1}"#
            ),
            Ok(Control::Want(Want {
                max_turns: None,
                ..
            }))
        ));
        for bad in [r#""x""#, "{}", r#"{"want":1}"#, "nope"] {
            assert!(parse_control(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lines_are_ascii_and_read_back_the_same() {
        let v = json!({"a": "é · 😀 \u{7f}", "m": {"k": ["ü", 1, null]}});
        let mut out = Vec::new();
        write_line(&mut out, &v).unwrap();
        assert!(
            out.iter().all(|b| *b < 0x80),
            "{}",
            String::from_utf8_lossy(&out)
        );
        assert_eq!(out.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(out.last(), Some(&b'\n'));
        let back: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn idle_and_busy_cadences() {
        let mut sc = Schedule::new();
        assert!(sc.due(Duration::ZERO, false), "the first is due at once");
        sc.computed(Duration::ZERO, ms(50));
        assert!(!sc.due(s(9.9), false));
        assert!(sc.due(s(10.0), false));
        sc.set(true, true);
        assert!(!sc.due(s(1.9), false));
        assert!(sc.due(s(2.0), false));
    }

    #[test]
    fn a_grown_transcript_waits_for_the_gap() {
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, ms(50));
        assert!(!sc.due(s(0.5), true));
        assert!(sc.due(s(1.0), true));
    }

    /// Fresh review of #76: the first computation is the full load; its
    /// length says nothing of the incremental ones after it, so the next
    /// change after an open waits the least gap, not 4 x the load.
    #[test]
    fn the_cold_first_load_does_not_stretch_the_gap() {
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, s(1.1));
        assert_eq!(sc.gap(), ms(MIN_GAP_MS));
        assert!(sc.due(s(1.0), true));
        sc.computed(s(1.0), s(0.5));
        assert_eq!(sc.gap(), s(2.0), "the next ones do");
    }

    /// Fresh review of #76: lines appended while a round runs (after its
    /// read, before the stamp after it) count as growth.
    #[test]
    fn growth_during_a_computation_is_still_growth() {
        let before = Some((10, std::time::SystemTime::UNIX_EPOCH));
        let after = Some((20, std::time::SystemTime::UNIX_EPOCH));
        assert_eq!(seen_after(before, after), before);
        assert_eq!(
            seen_after(None, after),
            after,
            "the first load has only the after"
        );
    }

    #[test]
    fn a_slow_computation_stretches_the_gap_to_at_most_a_minute() {
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, ms(50));
        sc.computed(Duration::ZERO, s(3.0));
        assert_eq!(sc.gap(), s(12.0));
        sc.computed(Duration::ZERO, s(20.0));
        assert_eq!(sc.gap(), s(60.0));
        sc.set(true, true);
        assert!(!sc.due(s(2.0), false));
        assert!(!sc.due(s(59.9), true));
        assert!(sc.due(s(60.0), false));
    }

    #[test]
    fn hidden_never_computes_on_its_own() {
        let mut sc = Schedule::new();
        sc.set(false, false);
        assert!(!sc.due(Duration::ZERO, true), "not even the first");
        sc.computed(Duration::ZERO, ms(50));
        sc.sent(Duration::ZERO);
        for t in (0..=600).map(|t| s(t as f64)) {
            assert!(!sc.due(t, true), "{t:?}");
            assert!(!sc.beat_due(t), "{t:?}");
        }
    }

    #[test]
    fn a_beat_after_ten_quiet_seconds() {
        let mut sc = Schedule::new();
        assert!(!sc.beat_due(s(100.0)), "no beat before the first line");
        sc.sent(Duration::ZERO);
        assert!(!sc.beat_due(s(9.9)));
        assert!(sc.beat_due(s(10.0)));
    }

    #[test]
    fn the_loop_never_sleeps_past_the_watch() {
        let watch = ms(WATCH_MS);
        let mut cases = Vec::new();
        for (busy, shown) in [(false, true), (true, true), (false, false), (true, false)] {
            for took in [ms(50), s(3.0), s(20.0)] {
                let mut sc = Schedule::new();
                sc.set(busy, shown);
                cases.push(sc.clone());
                sc.computed(Duration::ZERO, took);
                sc.sent(Duration::ZERO);
                cases.push(sc);
            }
        }
        for sc in &cases {
            for t in [0.0, 0.1, 0.5, 1.0, 1.99, 2.0, 9.9, 10.0, 59.0, 600.0] {
                assert!(sc.wait(s(t)) <= watch, "{sc:?} at {t}");
            }
        }
        // It wakes in time for what is due.
        let mut sc = Schedule::new();
        sc.computed(Duration::ZERO, ms(50));
        sc.sent(Duration::ZERO);
        assert_eq!(sc.wait(s(9.9)), ms(100));
    }

    // -- #77: the engine draws the charts ----------------------------------

    const CELL: CellPx = CellPx { w: 16, h: 32 };

    /// The page drawn as cells for a body `columns` wide.
    fn cells(columns: u16) -> Option<Draw> {
        Some(Draw {
            columns,
            ..Default::default()
        })
    }

    fn overview_only() -> Vec<String> {
        vec!["overview".into(), "summary".into()]
    }

    fn has_drawn(v: &Value) -> bool {
        v.to_string().contains("\"drawn\"") || v.to_string().contains("\"bar_drawn\"")
    }

    #[test]
    fn a_want_with_a_cell_the_wasm_would_refuse_is_ignored() {
        for cell in [
            r#"{"w":0,"h":32}"#,
            r#"{"w":16,"h":0}"#,
            r#"{"w":65,"h":32}"#,
            r#"{"w":16,"h":65}"#,
        ] {
            let line = format!(
                r#"{{"want":{{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"columns":122,"cell":{cell}}}}}"#
            );
            assert!(parse_control(&line).is_err(), "{cell} taken");
        }
        let zero = r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"columns":0}}"#;
        assert!(parse_control(zero).is_err(), "0 columns taken");
        let line = r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"columns":122,"cell":{"w":64,"h":1}}}"#;
        assert!(matches!(parse_control(line), Ok(Control::Want(_))));
    }

    #[test]
    fn parse_control_reads_columns_cell_and_frames_and_an_old_want_without_them() {
        let Ok(Control::Want(w)) = parse_control(
            r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"columns":122,"cell":{"w":16,"h":32},"frames":4}}"#,
        ) else {
            panic!("no want")
        };
        assert_eq!((w.columns, w.cell, w.frames), (Some(122), Some(CELL), 4));
        let draw = |cell, frames| Draw {
            columns: 122,
            cell,
            frames,
            screen: Screen::Page,
        };
        assert_eq!(w.draw(), Some(draw(Some(CELL), 4)));
        let Ok(Control::Want(w)) = parse_control(
            r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"columns":122,"cell":null,"frames":20}}"#,
        ) else {
            panic!("no want")
        };
        assert_eq!(w.draw(), Some(draw(None, MAX_FRAMES)), "frames capped");
        let Ok(Control::Want(old)) = parse_control(
            r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true}}"#,
        ) else {
            panic!("no want")
        };
        assert_eq!(
            (old.columns, old.cell, old.frames, old.draw()),
            (None, None, 0, None)
        );
    }

    #[test]
    fn a_drawn_round_moves_drawings_into_pictures_and_keeps_them_out_of_the_answer() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert!(
            !has_drawn(&r.answers["overview"]),
            "drawn left in the answer"
        );
        let mut keys: Vec<&str> = r.pictures.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(
            keys,
            ["page-cache", "page-context", "page-cost", "page-tools"]
        );
        for (k, v) in &r.pictures {
            assert_eq!(v["key"], k.as_str());
            assert!(v["cells"].is_string() && v.get("png").is_none(), "{k}");
        }
        assert_eq!(
            r.drawn_for,
            Some(json!({"columns": 122, "cell": null, "palette": "dark", "body": null}))
        );
        let m = r.to_message(1, 2);
        assert_eq!(
            m["drawnFor"],
            json!({"columns": 122, "cell": null, "palette": "dark", "body": null})
        );
        assert_eq!(m["pictures"].as_object().unwrap().len(), r.pictures.len());
        assert!(r.is_news());
    }

    /// #88: the coach's charts for its page; the Overview's come again after.
    #[test]
    fn a_coach_want_draws_the_coach() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let on = |columns, body| {
            let screen = Screen::of(body).unwrap();
            cells(columns).map(|d| Draw { screen, ..d })
        };
        let all: Vec<String> = ["overview", "coach"].map(String::from).into();
        let keys = |r: &Round| r.pictures.keys().cloned().collect::<Vec<_>>();
        let r = a.round(&all, 20, on(80, None), Palette::Dark).unwrap();
        assert_eq!(keys(&r).len(), 4);
        assert!(!has_drawn(&r.answers["coach"]));
        let coach = &all[1..];
        a.keep_only(coach);
        let want = on(80, Some("coach"));
        let r = a.round(coach, 20, want, Palette::Dark).unwrap();
        assert_eq!(keys(&r), ["coach-cost"]);
        assert_eq!(r.drawn_for.as_ref().unwrap()["body"], "coach");
        // Nothing moved: nothing is sent; asked anew, in full.
        let r = a.round(coach, 20, want, Palette::Dark).unwrap();
        assert!(!r.is_news(), "{:?}", keys(&r));
        a.forget(Some(coach));
        let r = a.round(coach, 20, want, Palette::Dark).unwrap();
        assert_eq!(keys(&r), ["coach-cost"]);
        assert!(!has_drawn(&r.answers["coach"]), "drawn left in the answer");
        // Back to the Overview: its four pictures again.
        let r = a.round(&all, 20, on(80, None), Palette::Dark).unwrap();
        assert_eq!(
            keys(&r),
            ["page-cache", "page-context", "page-cost", "page-tools"]
        );
        // Behind `Why?` the coach's answer goes on without its page's charts.
        a.round(coach, 20, want, Palette::Dark).unwrap();
        a.forget(Some(coach));
        let r = a.round(coach, 20, None, Palette::Dark).unwrap();
        assert!(r.pictures.is_empty() && r.drawn_for.is_none());
        assert!(
            !has_drawn(&r.answers["coach"]),
            "still drawn behind the page"
        );
        // Another view asks for neither: no pictures and nothing drawn.
        let r = a
            .round(&["tools".into()], 20, on(80, None), Palette::Dark)
            .unwrap();
        assert!(r.pictures.is_empty() && r.drawn_for.is_none());
    }

    #[test]
    fn only_changed_pictures_are_sent_and_a_gone_box_is_null() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let first = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert!(r.pictures.is_empty(), "{:?}", r.pictures.keys());
        assert!(!r.answers.contains_key("overview"));
        assert!(!r.is_news());
        assert!(r.to_message(2, 0)["pictures"]
            .as_object()
            .unwrap()
            .is_empty());
        // A box gone since: `null`, and forgotten.
        a.pictures_sent.insert("chart-gone".into(), "{}".into());
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert_eq!(r.pictures.len(), 1, "{:?}", r.pictures.keys());
        assert_eq!(r.pictures["chart-gone"], Value::Null);
        // One drawing that changed is sent alone.
        let context = first.pictures["page-context"].to_string();
        a.pictures_sent.insert("page-context".into(), "{}".into());
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert_eq!(r.pictures.keys().collect::<Vec<_>>(), ["page-context"]);
        assert_eq!(r.pictures["page-context"].to_string(), context);
    }

    #[test]
    fn a_new_width_or_cell_sends_every_picture_again() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let n = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap()
            .pictures
            .len();
        let r = a
            .round(&overview_only(), 20, cells(123), Palette::Dark)
            .unwrap();
        assert_eq!(r.pictures.len(), n);
        assert_eq!(
            r.drawn_for,
            Some(json!({"columns": 123, "cell": null, "palette": "dark", "body": null}))
        );
        let r = a
            .round(
                &overview_only(),
                20,
                Some(Draw {
                    cell: Some(CELL),
                    ..cells(123).unwrap()
                }),
                Palette::Dark,
            )
            .unwrap();
        assert_eq!(r.pictures.len(), n);
        assert!(r.pictures.values().any(|v| v["png"].is_string()));
    }

    #[test]
    fn a_new_palette_sends_every_picture_again() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let draw = cells(122);
        let dark = a.round(&overview_only(), 20, draw, Palette::Dark).unwrap();
        let light = a.round(&overview_only(), 20, draw, Palette::Light).unwrap();
        assert_eq!(light.pictures.len(), dark.pictures.len());
        assert_eq!(light.drawn_for.as_ref().unwrap()["palette"], "light");
        for (key, d) in &light.pictures {
            assert_eq!(d["palette"], "light", "{key}");
            assert_ne!(d["cells"], dark.pictures[key]["cells"], "{key}");
        }
        let again = a.round(&overview_only(), 20, draw, Palette::Light).unwrap();
        assert!(!again.is_news());
    }

    #[test]
    fn a_new_palette_is_answered_at_once() {
        let mut e = engine(fixture("fixtures/session-a.jsonl"));
        for (columns, palette) in [
            (Some(122), "dark"),
            (Some(122), "light"),
            // Without a width too: the overview's own cells follow it.
            (None, "light"),
            (None, "dark"),
        ] {
            let line = json!({"want": {"verbs": ["overview"], "maxTurns": 20, "busy": false,
                "shown": true, "columns": columns, "palette": palette}});
            e.control(parse_control(&line.to_string()).unwrap())
                .unwrap();
        }
        let lines = sent(&e);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[1]["drawnFor"]["palette"], "light");
        assert!(lines[3]["answers"]["overview"].is_object());
    }

    #[test]
    fn parse_control_reads_the_palette() {
        let want = |palette: &str| {
            let line = format!(
                r#"{{"want":{{"verbs":[],"maxTurns":20,"busy":false,"shown":true{palette}}}}}"#
            );
            match parse_control(&line) {
                Ok(Control::Want(w)) => Some(w.palette),
                _ => None,
            }
        };
        assert_eq!(want(r#","palette":"light""#), Some(Palette::Light));
        assert_eq!(want(r#","palette":"dark""#), Some(Palette::Dark));
        assert_eq!(want(""), Some(Palette::Dark), "a pane that says nothing");
        assert_eq!(want(r#","palette":"blue""#), None);
    }

    #[test]
    fn fresh_overview_sends_every_picture_in_full() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let n = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap()
            .pictures
            .len();
        a.forget(Some(&["overview".to_string()]));
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert_eq!(r.pictures.len(), n);
        assert!(r.answers.contains_key("overview"));
        // Not wanted, then wanted again: in full too.
        a.keep_only(&["summary".to_string()]);
        a.round(&["summary".to_string()], 20, None, Palette::Dark)
            .unwrap();
        let r = a
            .round(&overview_only(), 20, cells(122), Palette::Dark)
            .unwrap();
        assert_eq!(r.pictures.len(), n);
    }

    #[test]
    fn a_poll_of_other_verbs_keeps_what_was_drawn() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let draw = cells(122);
        let mut both = overview_only();
        both.push("coach".to_string());
        assert!(!a
            .round(&both, 20, draw, Palette::Dark)
            .unwrap()
            .pictures
            .is_empty());
        // A snooze's poll asks the coach alone; the overview is still wanted.
        a.forget(Some(&["coach".to_string()]));
        a.round(&["coach".to_string()], 20, draw, Palette::Dark)
            .unwrap();
        let r = a.round(&both, 20, draw, Palette::Dark).unwrap();
        assert!(r.pictures.is_empty(), "redrawn: {:?}", r.pictures.keys());
    }

    #[test]
    fn without_a_draw_a_round_has_no_pictures() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let r = a.round(&overview_only(), 20, None, Palette::Dark).unwrap();
        assert!(r.pictures.is_empty() && r.drawn_for.is_none());
        let m = r.to_message(1, 0);
        assert!(m.get("pictures").is_none() && m.get("drawnFor").is_none());
    }

    #[test]
    fn a_moved_width_is_answered_at_once() {
        let mut e = engine(fixture("fixtures/session-a.jsonl"));
        let want = |columns| {
            Control::Want(Want {
                verbs: vec!["overview".into()],
                max_turns: Some(20),
                busy: false,
                shown: true,
                columns: Some(columns),
                cell: None,
                frames: 0,
                palette: Palette::Dark,
                body: None,
            })
        };
        e.control(want(122)).unwrap();
        e.control(want(123)).unwrap();
        let lines = sent(&e);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["drawnFor"]["columns"], 123);
    }

    /// #79: a chart's number opens what is behind it, drawn at once and alone.
    #[test]
    fn a_new_body_is_answered_at_once_with_its_charts() {
        let mut e = engine(fixture("fixtures/session-b.jsonl"));
        let mut open = |body: Value| {
            let line = json!({"want": {"verbs": ["overview"], "maxTurns": 20, "busy": false,
                "shown": true, "columns": 122, "body": body}});
            e.control(parse_control(&line.to_string()).unwrap())
                .unwrap();
            let last = sent(&e).pop().unwrap();
            let pictures = last["pictures"].as_object().unwrap();
            let keys: Vec<String> = pictures.keys().cloned().collect();
            (last["drawnFor"]["body"].clone(), keys)
        };
        let page = open(Value::Null);
        assert_eq!(page.1.len(), 4);
        let (body, keys) = open(json!("cost"));
        assert_eq!(body, "cost");
        assert_eq!(keys, ["chart-cost_per_turn", "chart-spend"]);
        assert_eq!(open(Value::Null), page, "back: the page's four again");
        let line = r#"{"want":{"verbs":["overview"],"maxTurns":20,"busy":false,"shown":true,"body":"limits"}}"#;
        assert!(parse_control(line).is_err());
    }

    /// The page of fixture B, and the same with its context doubled.
    fn page_and_moved() -> (crate::overview::Overview, crate::overview::Overview) {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let state =
            crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path));
        let opts = crate::overview::Options {
            max_turns: 20,
            page_slots: None,
            chain_usd: None,
            fallback_cells: false,
            palette: Palette::Dark,
        };
        let base = crate::overview::build_with(&state, &opts);
        let mut moved = base.clone();
        let context = &mut moved.page.charts[0].spec;
        for s in &mut context.series {
            for p in &mut s.points {
                p.y *= 2.0;
            }
        }
        context.y.to *= 2.0;
        (base, moved)
    }

    /// What a round of `o` drawn by `draw` sends.
    fn sent_of(
        a: &mut Answers,
        draw: &mut PaneDraw,
        o: &crate::overview::Overview,
    ) -> Map<String, Value> {
        let mut o = o.clone();
        draw.draw(&mut o);
        let mut round = Round::default();
        a.pictures(&mut serde_json::to_value(&o).unwrap(), &mut round);
        round.pictures
    }

    #[test]
    fn frames_are_not_sent_again() {
        let (base, moved) = page_and_moved();
        let mut draw = PaneDraw::new(122, None, 5, Palette::Dark, Screen::Page);
        let mut a = fixture("fixtures/session-b.jsonl");
        sent_of(&mut a, &mut draw, &base);
        let second = sent_of(&mut a, &mut draw, &moved);
        assert_eq!(
            second["page-context"]["frames"].as_array().unwrap().len(),
            4
        );
        let same = sent_of(&mut a, &mut draw, &moved);
        assert!(same.is_empty(), "sent again: {:?}", same.keys());
        a.forget(None);
        let again = sent_of(&mut a, &mut draw, &moved);
        assert_eq!(again.len(), 4);
        assert!(again.values().all(|p| p.get("frames").is_none()));
        assert_eq!(
            again["page-context"]["cells"],
            second["page-context"]["cells"]
        );
        // A pane that lost what it had has nothing to move from.
        a.forget(None);
        let back = sent_of(&mut a, &mut draw, &base);
        assert!(back.values().all(|p| p.get("frames").is_none()));
    }

    #[test]
    fn a_want_that_only_changes_frames_sends_no_picture() {
        let mut a = fixture("fixtures/session-b.jsonl");
        let mut round = |frames| {
            let draw = Draw {
                frames,
                ..cells(122).unwrap()
            };
            a.round(&overview_only(), 20, Some(draw), Palette::Dark)
                .unwrap()
        };
        assert_eq!(round(0).pictures.len(), 4);
        for frames in [5, 0] {
            let r = round(frames);
            assert!(r.pictures.is_empty(), "{:?}", r.pictures.keys());
            assert!(r.drawn_for.is_some());
        }
        round(5);
        assert_eq!(a.draw.as_ref().unwrap().1.frames(), 5);
    }

    /// #80's frames go out with the drawing they lead to, and only with it.
    #[test]
    fn frames_ride_with_the_final_cells() {
        let (base, moved) = page_and_moved();
        let want = Want {
            verbs: vec!["overview".into()],
            max_turns: Some(20),
            busy: false,
            shown: true,
            columns: Some(122),
            cell: None,
            frames: 4,
            palette: Palette::Dark,
            body: None,
        };
        let d = want.draw().unwrap();
        let mut draw = PaneDraw::new(d.columns, d.cell, d.frames, Palette::Dark, d.screen);
        let mut a = fixture("fixtures/session-b.jsonl");
        let mut first = Round::default();
        let mut o = base.clone();
        draw.draw(&mut o);
        a.pictures(&mut serde_json::to_value(&o).unwrap(), &mut first);
        assert!(first.pictures.values().all(|p| p.get("frames").is_none()));
        let mut second = Round::default();
        let mut o = moved;
        draw.draw(&mut o);
        let mut answer = serde_json::to_value(&o).unwrap();
        a.pictures(&mut answer, &mut second);
        assert!(!answer.to_string().contains("\"drawn\""));
        assert_eq!(second.pictures.keys().collect::<Vec<_>>(), ["page-context"]);
        let context = &second.pictures["page-context"];
        assert_eq!(context["frames"].as_array().unwrap().len(), 3);
        assert!(context["cells"].is_string(), "the final cells beside them");
    }
}
