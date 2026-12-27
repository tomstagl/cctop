//! The application: owns the panels and the state, handles keys, draws a
//! frame, and runs either the interactive terminal loop or one headless
//! render for tests and `--once`.

use crate::cells::Cells;
use std::io::Write;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::{Backend, TestBackend};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line as TLine, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::{Frame, Terminal};

use crate::transcript::Line;
use crate::ui::panel::{draw_frame, Handled, Panel, PanelId};
use crate::ui::State;

/// Applies a transcript line to every collector in the state.
pub type Sink = Box<dyn FnMut(&Line, &mut State)>;
/// Clock-driven collector, run every redraw interval. It returns whether it
/// may have changed what is shown: `false` only when it returned early
/// because nothing was due or nothing arrived. When unsure, `true` (that
/// costs a render that writes nothing, never a stale screen).
pub type TickHook = Box<dyn FnMut(&mut State) -> bool>;

/// What the clock can change on screen with no new data (#72's steps, the
/// toast's expiry, the picker's ages): see [`App::frame_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameKey {
    shown_ms: i64,
    minute_ms: i64,
    minutes: bool,
    toast: Option<String>,
    picker_s: Option<i64>,
}

pub const REFRESH_DEFAULT_MS: u64 = 250;
pub const REFRESH_MIN_MS: u64 = 100;
pub const REFRESH_MAX_MS: u64 = 2_000;

/// A key binding for the help overlay and the footer.
pub struct Binding {
    pub keys: &'static str,
    pub action: &'static str,
}

pub const BINDINGS: &[Binding] = &[
    Binding {
        keys: "?",
        action: "key map (Console) · this help",
    },
    Binding {
        keys: "1-6 · a · 0",
        action: "open a body (a advisor, 0 home)",
    },
    Binding {
        keys: "Esc",
        action: "home (events) · back from a panel",
    },
    Binding {
        keys: "Enter",
        action: "the body's panel · nudge (advisor)",
    },
    Binding {
        keys: "A",
        action: "ask about the panel or nudge",
    },
    Binding {
        keys: "p",
        action: "pause updates",
    },
    Binding {
        keys: "c",
        action: "coach · e why, the lights · x snooze",
    },
    Binding {
        keys: "+ / -",
        action: "render interval 100 ms … 2 s",
    },
    Binding {
        keys: "q / Ctrl-C",
        action: "quit (never touches the session)",
    },
];

/// A short form one of the surfaces draws, for the help overlay. Every entry
/// is something a person sees without being told what it means: the Console
/// cells cut their labels to fit a narrow dock, and the panels count with a
/// letter. Add one whenever a surface introduces another.
pub struct Short {
    pub form: &'static str,
    pub means: &'static str,
}

pub const GLOSSARY: &[Short] = &[
    Short {
        form: "ctx 42%",
        means: "context window used",
    },
    Short {
        form: "5h 23%",
        means: "the five-hour rate-limit window",
    },
    Short {
        form: "↻ 2h",
        means: "when that window resets",
    },
    Short {
        form: "159c",
        means: "tool calls this session (c is calls)",
    },
    Short {
        form: "1 err",
        means: "tool results that came back an error",
    },
    Short {
        form: "R× E× W×",
        means: "reads, edits, writes of one file",
    },
    Short {
        form: "+12 −3",
        means: "lines added and removed",
    },
    Short {
        form: "↕tokens",
        means: "the column a list is sorted by (s rotates)",
    },
    Short {
        form: "≈",
        means: "estimated, not read from the transcript",
    },
    Short {
        form: "—",
        means: "no source for it on this machine",
    },
    Short {
        form: "⚠ re-read",
        means: "a file read again with no edit between",
    },
];

pub struct App {
    pub panels: Vec<Box<dyn Panel>>,
    pub state: State,
    pub refresh_ms: u64,
    pub help: bool,
    pub quit: bool,
    pub(crate) buffered: Vec<Line>,
    /// Applies a transcript line to every collector, and counts it.
    sink: Sink,
    /// Run before every frame: liveness, git, process stats.
    pub tick_hooks: Vec<TickHook>,
    /// What the OTLP receiver has, for every session attached in turn.
    pub otel: Option<crate::otel::Shared>,
    /// Transcript followers for the attached session.
    pub sources: Vec<Box<dyn LineSource>>,
    /// Session chosen in the picker, to be attached by the loop.
    pub pending_switch: Option<crate::registry::Session>,
    alerts: crate::alerts::Engine,
    advisor: crate::advisor::Engine,
    /// Send critical alerts to the desktop (`--notify`).
    pub desktop_notify: bool,
    /// Persisted preferences; written back when panels or theme change.
    pub config: crate::config::Config,
    /// Terminal capabilities the theme is reduced to.
    pub caps: crate::theme::Caps,
    /// Current theme name (bundled or user).
    pub theme_name: String,
    /// Where user themes live (hot-reloaded).
    pub user_theme_dir: Option<std::path::PathBuf>,
    last_theme_check: Option<Instant>,
    /// Write config changes to disk (off in tests and headless runs).
    pub persist_config: bool,
    /// Human turn of the last NOW-class toast (at most one per turn).
    last_now_toast_turn: Option<usize>,
    /// The exposure arm is assigned once the model is known (the stratum
    /// needs it); `on` / `off` need no assignment.
    exposure_assigned: bool,
}

impl App {
    pub fn new(panels: Vec<Box<dyn Panel>>, sink: Sink) -> App {
        App {
            panels,
            // Not `default`: it leaves out the helpers and the team, which
            // `cctop query` counts.
            state: State::new(crate::metrics::Pricing::default()),
            refresh_ms: REFRESH_DEFAULT_MS,
            help: false,
            quit: false,
            buffered: Vec::new(),
            sink,
            tick_hooks: Vec::new(),
            otel: None,
            sources: Vec::new(),
            pending_switch: None,
            alerts: crate::alerts::Engine::default(),
            advisor: crate::advisor::Engine::default(),
            desktop_notify: false,
            config: crate::config::Config::default(),
            caps: crate::theme::Caps::full(),
            theme_name: "default-dark".into(),
            user_theme_dir: None,
            last_theme_check: None,
            persist_config: false,
            last_now_toast_turn: None,
            exposure_assigned: false,
        }
    }

    /// Apply a theme by name for the current capabilities; unknown names fall
    /// back to the bundled default.
    pub fn set_theme(&mut self, name: &str) {
        let t = crate::theme::Theme::find(name, self.user_theme_dir.as_deref())
            .unwrap_or_default()
            .for_caps(self.caps);
        self.theme_name = if t.name.is_empty() {
            "default-dark".into()
        } else {
            t.name.clone()
        };
        self.state.theme = t;
    }

    /// Apply the config: view, theme, refresh, notify (`layout` and
    /// `hidden_panels` of older files are read and ignored).
    pub fn apply_config(&mut self, config: crate::config::Config) {
        self.state.view = crate::ui::state::View::parse(&config.view).unwrap_or_default();
        self.refresh_ms = config.refresh_ms.clamp(REFRESH_MIN_MS, REFRESH_MAX_MS);
        self.desktop_notify = self.desktop_notify || config.notify;
        let theme = config.theme.clone();
        self.config = config;
        self.set_theme(&theme);
    }

    /// Persist the current panel/theme choices.
    pub fn save_config(&mut self) {
        self.config.theme = self.theme_name.clone();
        self.config.refresh_ms = self.refresh_ms;
        self.config.view = self.state.view.label().into();
        if self.persist_config {
            self.config.save();
        }
    }

    /// Re-read a user theme file if it changed (checked at most every 2 s);
    /// true when the theme was replaced.
    pub fn hot_reload_theme(&mut self) -> bool {
        let due = self
            .last_theme_check
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if !due {
            return false;
        }
        self.last_theme_check = Some(Instant::now());
        let Some(dir) = &self.user_theme_dir else {
            return false;
        };
        if let Some(t) = crate::theme::Theme::user_themes(dir)
            .into_iter()
            .find(|t| t.name == self.theme_name)
        {
            let t = t.for_caps(self.caps);
            if t != self.state.theme {
                self.state.theme = t;
                return true;
            }
        }
        false
    }

    /// Run the tick hooks (clock-driven collectors), then the alert rules,
    /// on the state's own clock (headless callers and tests set it).
    pub fn tick(&mut self) {
        let _ = self.run_hooks();
        let _ = self.evaluate_alerts();
    }

    /// One collect of the interactive loop: the theme, every tick hook
    /// (none skipped), then the alert rules, with the clock set before and
    /// after (a hook may have moved what the clock step reads). True when
    /// any of them may have changed what is shown.
    pub fn collect(&mut self) -> bool {
        self.state.set_clock(now_ms());
        let mut changed = self.hot_reload_theme();
        changed |= self.run_hooks();
        self.state.set_clock(now_ms());
        changed |= self.evaluate_alerts();
        changed
    }

    /// What the clock can change on screen with no new data: #72's steps
    /// of the shown clock and the minute clock, the unit of ages, the
    /// toast's expiry and the picker's ages. The loop draws when it moves.
    pub fn frame_key(&self) -> FrameKey {
        let s = &self.state;
        FrameKey {
            shown_ms: s.clock_ms(),
            minute_ms: s.minute_ms(),
            minutes: s.ages().minutes,
            toast: s.toast_text().map(String::from),
            // The picker prints ages from the wall clock, by the second.
            picker_s: s.picker.is_some().then(|| s.now_ms.div_euclid(1000)),
        }
    }

    /// Every tick hook, none skipped; true when any reported a change.
    fn run_hooks(&mut self) -> bool {
        let mut changed = false;
        for h in self.tick_hooks.iter_mut() {
            changed |= h(&mut self.state);
        }
        changed
    }

    /// The switch the loop owes, with the toast that explains it: the
    /// picker's choice first, else the new session id the registry shows
    /// for this session's pid (`/clear` rewrote the entry under the running
    /// process, and the old transcript never grows again), or the new process
    /// of this session, which had ended and was resumed.
    pub fn take_switch(&mut self) -> Option<(crate::registry::Session, String)> {
        if let Some(chosen) = self.pending_switch.take() {
            let toast = format!("attached to {}", chosen.name);
            return Some((chosen, toast));
        }
        let next = self.state.rotated_to.take()?;
        if next.session_id == self.state.session.session_id {
            return Some((next, "session resumed: live again".into()));
        }
        let short: String = next.session_id.chars().take(8).collect();
        Some((
            next,
            format!("session id changed (/clear): attached to {short}"),
        ))
    }

    /// Re-attach to `session`, keeping the UI preferences, and show `toast`.
    pub fn switch_to(&mut self, session: &crate::registry::Session, toast: String) {
        let info = crate::ui::state::SessionInfo::from_registry(session);
        let mut transcript = crate::transcript_path(session);
        // Resumed from another folder it may go on in the file it had.
        if session.session_id == self.state.session.session_id && !transcript.exists() {
            transcript = self.state.transcript.take().unwrap_or(transcript);
        }
        crate::attach::attach(self, &transcript, info, true);
        self.state.set_toast(toast);
    }

    /// Fire any alert whose threshold was just crossed, and refresh the
    /// advice; true when anything shown may have changed (an alert, a
    /// toast, an event, the advice).
    pub fn evaluate_alerts(&mut self) -> bool {
        let advice_before = self.state.advice.clone();
        let view_before = self.state.advice_view.clone();
        let assigned_before = self.exposure_assigned;
        let mut changed = false;
        let fired = self.alerts.evaluate(&self.state);
        if !fired.is_empty() {
            changed = true;
            // Desktop notifications are the coach's three cases: none on
            // the control arm.
            crate::alerts::deliver(
                &fired,
                &mut self.state,
                self.desktop_notify && self.advisor.exposed,
            );
        }
        let now = self.state.clock_ms();
        let turn = self.state.agg.human_turns();
        for (rule, session) in std::mem::take(&mut self.state.advice_snoozed) {
            let toast = if session {
                self.advisor.snooze_session(rule, now)
            } else {
                self.advisor.snooze(rule, turn, now)
            };
            self.state.set_toast(toast);
            changed = true;
        }
        if std::mem::take(&mut self.state.advice_acting) {
            self.advisor.acting();
            changed = true;
        }
        for toast in self.advisor.poll_requests(turn, now) {
            self.state.set_toast(toast);
            changed = true;
        }
        self.advisor.surface = match self.state.view {
            crate::ui::state::View::Coach => "tui-coach",
            crate::ui::state::View::Dashboard => "tui-dashboard",
        }
        .into();
        self.assign_exposure();
        self.advisor.evaluate(&self.state);
        for ev in self.advisor.drain_events() {
            changed = true;
            // A NOW-class promotion is the one toast the coach raises,
            // once per human turn — never on the control arm.
            if ev.text.starts_with("NOW ")
                && ev.text.contains(" fired · ")
                && self.last_now_toast_turn != Some(turn)
                && self.advisor.exposed
            {
                self.last_now_toast_turn = Some(turn);
                if let Some(o) = &self.advisor.occupant {
                    self.state.set_toast(format!(
                        "▸ {}",
                        crate::ui::fmt::clip(&o.advice.headline, 70)
                    ));
                }
            }
            self.state.events.push(crate::events::Event {
                at: ev.at_ms,
                kind: crate::events::Kind::Coach,
                text: ev.text,
            });
        }
        self.advisor.save();
        self.set_tips(self.advisor.current.clone());
        self.state.advice_view = crate::ui::state::AdviceView {
            session_mode: Some(self.advisor.session_mode),
            has_occupant: self.advisor.occupant.is_some(),
            is_off: !self.advisor.exposed,
            acting: self.advisor.occupant.as_ref().is_some_and(|o| o.acting),
            next_condition: self.advisor.next_up().map(|(_, c)| c),
            snoozed: self.advisor.snoozed(),
            suppressed: self.advisor.suppressed.clone(),
            recent: self.advisor.recent.clone(),
        };
        changed
            || self.exposure_assigned != assigned_before
            || self.state.advice != advice_before
            || self.state.advice_view != view_before
    }

    /// Attach the advisor to the session's persisted state under `home`
    /// (`~/.cctop`), as the writer when this is the live TUI; the rules the
    /// record demoted (`coach-stats`) are held back from the slot.
    pub fn attach_advisor(&mut self, home: &std::path::Path, writer: bool) {
        self.advisor.release();
        let mut engine = crate::advisor::Engine::default();
        let id = self.state.session.session_id.clone();
        if !id.is_empty() {
            engine.attach(home, &id, writer);
            engine.demote(&crate::coach_stats::demotions(
                home,
                self.state.now_ms - 8 * 7 * 86_400_000,
            ));
        }
        self.advisor = engine;
        self.exposure_assigned = false;
    }

    /// `--coach on|off|auto`: the writer picks this session's arm once the
    /// model is known (`auto` alternates within the project / model family
    /// / version stratum), logs it, and a control-arm session shows no
    /// nudge while the engine keeps recording.
    fn assign_exposure(&mut self) {
        if self.exposure_assigned || !self.advisor.writer {
            return;
        }
        let mode = self.config.coach.as_str();
        let Some(model) = self.state.model().map(str::to_string) else {
            if mode == "auto" {
                return; // the stratum needs the model
            }
            self.advisor.exposed = mode != "off";
            self.exposure_assigned = true;
            return;
        };
        let Some(home) = self
            .advisor
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf)
        else {
            return; // no persisted state: nothing to alternate against
        };
        let on = crate::coach_stats::assign(
            &home,
            mode,
            &self.state.session.cwd.to_string_lossy(),
            &model,
            &self.state.session.version,
        );
        self.advisor.exposed = on;
        self.exposure_assigned = true;
        if mode != "on" {
            self.state.events.push(crate::events::Event {
                at: self.state.clock_ms(),
                kind: crate::events::Kind::Coach,
                text: format!(
                    "coach {} this session ({mode}: the {} arm)",
                    if on { "on" } else { "off" },
                    if on { "exposed" } else { "control" }
                ),
            });
        }
    }

    /// The live engine (the coach object the views draw).
    pub fn advisor(&self) -> &crate::advisor::Engine {
        &self.advisor
    }

    /// The SessionEnd tally: `(fired, acted, snoozed)`.
    pub fn advisor_tally(&self) -> (usize, usize, usize) {
        self.advisor.tally()
    }

    /// The ranked tips; the list's mark stays on its tip, wherever that goes.
    fn set_tips(&mut self, tips: Vec<crate::advisor::Advice>) {
        let s = &mut self.state;
        let marked = s.advice.get(s.advice_index).map(|a| a.rule);
        let is_list = s.advisor_ui.list || s.overlay == Some(9);
        let at = tips.iter().position(|a| is_list && Some(a.rule) == marked);
        let at = at.unwrap_or(0);
        if at != s.advice_index {
            s.advice_index = at;
            s.advisor_ui.jump.set(true);
        }
        s.advice = tips;
        self.close_empty_list();
    }

    /// Without a tip there is none to list: the next one opens on the page.
    fn close_empty_list(&mut self) {
        if !self.state.advice.is_empty() {
            return;
        }
        self.state.advisor_ui.list = false;
        if self.state.overlay == Some(9) {
            self.state.overlay = None;
        }
    }

    /// Release the advisor's writer lock (on exit).
    pub fn release_advisor(&mut self) {
        self.note_coach_cost();
        self.advisor.save();
        self.advisor.release();
    }

    /// What the coach cost so far: this process's CPU, the git shell-outs,
    /// Claude Code's own hook latency for the previous session here.
    pub fn note_coach_cost(&mut self) {
        let c = &mut self.advisor.cost;
        c.cpu_s = crate::coach_stats::process_cpu_s();
        c.git_shellouts = crate::git::SHELLOUTS.load(std::sync::atomic::Ordering::Relaxed);
        c.hook_ms = self.state.previous_session.as_ref().and_then(|p| p.hook_ms);
        self.advisor.mark_dirty();
    }

    /// Apply what the sources have now; true when anything came. A source
    /// whose file was rewound (rewritten in place, or shorter) sends it
    /// again from its start: the session is then attached afresh, and its
    /// new tailer reads the file from the start into a fresh state.
    pub fn pull_lines(&mut self) -> bool {
        let mut batch = Vec::new();
        let mut rewound = false;
        for s in self.sources.iter_mut() {
            batch.extend(s.drain());
            rewound |= s.rewound();
        }
        if rewound {
            if let Some(transcript) = self.state.transcript.clone() {
                let info = self.state.session.clone();
                crate::attach::attach(self, &transcript, info, true);
                return true;
            }
        }
        let any = !batch.is_empty();
        for line in batch {
            self.feed(line);
        }
        self.state.note_end();
        any
    }

    /// Feed one transcript line; buffered while paused. The sink counts it
    /// (`State::apply`).
    pub fn feed(&mut self, line: Line) {
        if self.state.paused {
            self.buffered.push(line);
            self.state.paused_pending = self.buffered.len();
        } else {
            (self.sink)(&line, &mut self.state);
        }
    }

    fn toggle_pause(&mut self) {
        self.state.paused = !self.state.paused;
        if !self.state.paused {
            for line in std::mem::take(&mut self.buffered) {
                (self.sink)(&line, &mut self.state);
            }
            self.state.paused_pending = 0;
            self.state.note_end();
        }
    }

    fn route_to(&mut self, id: PanelId, key: KeyEvent) -> Handled {
        let mut state = std::mem::take(&mut self.state);
        let handled = self
            .panels
            .iter_mut()
            .find(|p| p.id() == id)
            .map(|p| p.handle_key(key, &mut state))
            .unwrap_or(Handled::No);
        self.state = state;
        handled
    }

    /// Global keys first; anything else goes to the focused panel. A panel
    /// that captures input (overlay, text field) sees every key first.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.help {
            self.help = false;
            return;
        }
        let ctrl_c =
            key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl_c {
            self.quit = true;
            return;
        }
        if self.state.picker.is_some() {
            if let Some(chosen) = crate::ui::picker::handle_key(key, &mut self.state) {
                self.pending_switch = Some(chosen);
            }
            return;
        }
        if let Some((_, text)) = self.state.ask.clone() {
            match key.code {
                KeyCode::Esc => self.state.ask = None,
                KeyCode::Enter => {
                    let msg = match crate::ask::copy_to_clipboard(&text) {
                        Ok(tool) => format!("copied with {tool} — paste it into Claude Code"),
                        Err(e) => format!("could not copy: {e}"),
                    };
                    self.state.set_toast(msg);
                    self.state.ask = None;
                }
                KeyCode::Char('S') if !self.state.ask_send_ok => {
                    self.state.set_toast(
                        "a settings snippet is not sent to the session — Enter copies it",
                    );
                }
                KeyCode::Char('S') => {
                    let msg = match &self.state.messaging_socket {
                        Some(sock) => {
                            let token = self.state.session.pid.and_then(|pid| {
                                crate::registry::default_dir()
                                    .and_then(|d| crate::ask::peer_token(&d, pid))
                            });
                            match crate::ask::send_over_socket(sock, token.as_deref(), &text) {
                                Ok(_) => {
                                    self.advisor.note_send(text.chars().count());
                                    "sent to the session as a peer message".to_string()
                                }
                                Err(e) => format!("send failed: {e} — copied instead?"),
                            }
                        }
                        None => "no messaging socket — use Enter to copy".to_string(),
                    };
                    self.state.set_toast(msg);
                    self.state.ask = None;
                }
                _ => {}
            }
            return;
        }
        if let Some(id) = self.state.overlay {
            // The panel gets first refusal (e.g. Esc clears its search);
            // an unhandled Esc closes the overlay.
            if self.route_to(id, key) == Handled::No && key.code == KeyCode::Esc {
                self.state.overlay = None;
            }
            return;
        }
        if self.state.view == crate::ui::state::View::Coach && self.coach_key(key) {
            return;
        }
        // The panel under the coach view is not on the screen: no key is its own.
        let is_coach = self.state.view == crate::ui::state::View::Coach;
        if let Some(id) = self.state.open.filter(|_| !is_coach) {
            // The open panel's own keys (sort, filter, Enter) come first;
            // Esc closes it; anything else is global.
            if self.route_to(id, key) == Handled::Yes {
                return;
            }
            if key.code == KeyCode::Esc {
                self.state.open = None;
                return;
            }
        }
        // Nor do the digits choose what is not on the screen.
        if is_coach && matches!(key.code, KeyCode::Char('0'..='9')) {
            return;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('c') if ctrl_c || key.code == KeyCode::Char('q') => {
                self.quit = true
            }
            KeyCode::Char('?')
                if self.state.open.is_none()
                    && self.state.view == crate::ui::state::View::Dashboard =>
            {
                // Console: the rule line's key map, expanded and collapsed.
                self.state.console_keys = !self.state.console_keys;
            }
            KeyCode::Char('?') => self.help = true,
            KeyCode::Enter
                if self.state.open.is_none()
                    && self.state.console_body() != crate::dashboard::ADVISOR_BODY =>
            {
                // Console: the open body's panel, full-screen.
                let id = crate::dashboard::BODY_PANELS[self.state.console_body()];
                if self.panels.iter().any(|p| p.id() == id) {
                    self.open_panel(id);
                }
            }
            KeyCode::Enter => {
                // The advisor body: act on the nudge, the coach view's Enter.
                self.state.view = crate::ui::state::View::Coach;
                self.state.coach_ui = Default::default();
                if !self.coach_key(key) {
                    self.state.view = crate::ui::state::View::Dashboard;
                }
                if self.state.ask.is_none() {
                    self.state.view = crate::ui::state::View::Dashboard;
                }
            }
            KeyCode::Char('p') => {
                self.toggle_pause();
                let msg = if self.state.paused {
                    "paused"
                } else {
                    "resumed"
                };
                self.state.set_toast(msg);
            }
            KeyCode::Char('j' | 'k')
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Down
            | KeyCode::Up
                if self.state.open.is_none()
                    && self.state.view == crate::ui::state::View::Dashboard
                    && self.state.console_body() == 0 =>
            {
                // Console, the overview: scroll the body (j/k a row, PgUp/PgDn ten).
                // From the offset the last frame drew: a resize can leave the
                // stored one past the new end, where a key would look dead.
                let s = &mut self.state;
                let max = s.console_offset_max.get();
                let at = s.console_offset.min(max);
                s.console_offset = match key.code {
                    KeyCode::Char('k') | KeyCode::Up => at.saturating_sub(1),
                    KeyCode::PageUp => at.saturating_sub(10),
                    KeyCode::PageDown => at + 10,
                    _ => at + 1,
                }
                .min(max);
            }
            KeyCode::Char('a') if self.state.open.is_none() && !is_coach => {
                // Console: the advisor body.
                reset_scroll(&mut self.state);
                self.state.console_body = Some(crate::dashboard::ADVISOR_BODY);
            }
            KeyCode::Char('0') | KeyCode::Esc if self.state.open.is_none() => {
                // Console: home — the events body.
                reset_scroll(&mut self.state);
                self.state.console_body = None;
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                // The open panel, else the nudge.
                let panel = self.state.open.filter(|_| !is_coach).unwrap_or(9);
                match crate::ask::compose(&self.state, panel) {
                    Some(text) => {
                        self.state.ask_send_ok = true;
                        self.state.ask = Some((panel, text));
                    }
                    None => self.state.set_toast("nothing to ask about on this panel"),
                }
            }
            KeyCode::Char('L') => {
                let sessions = crate::registry::default_dir()
                    .map(|d| crate::registry::list(&d))
                    .unwrap_or_default();
                self.state.picker = Some(crate::ui::picker::PickerUi::load(sessions));
            }
            KeyCode::Char('t') => {
                let names = crate::theme::Theme::names(self.user_theme_dir.as_deref());
                let i = names
                    .iter()
                    .position(|n| *n == self.theme_name)
                    .unwrap_or(0);
                let next = names[(i + 1) % names.len()].clone();
                self.set_theme(&next);
                self.state.set_toast(format!("theme: {next}"));
                self.save_config();
            }
            KeyCode::Char('c') => {
                self.state.view = crate::ui::state::View::Coach;
                self.state.coach_ui = Default::default();
                self.save_config();
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.refresh_ms = (self.refresh_ms + 100).min(REFRESH_MAX_MS);
                self.state
                    .set_toast(format!("refresh {} ms", self.refresh_ms));
            }
            KeyCode::Char('-') => {
                self.refresh_ms = self.refresh_ms.saturating_sub(100).max(REFRESH_MIN_MS);
                self.state
                    .set_toast(format!("refresh {} ms", self.refresh_ms));
            }
            KeyCode::Char(c @ '1'..='6') if self.state.open.is_none() => {
                // Console: the cell's body swaps in; the header never moves.
                // A second `1` swaps the Overview page and its charts in detail.
                let body = (c as u8 - b'1') as usize;
                let again = body == 0 && self.state.console_body() == 0;
                let detail = again && !self.state.console_detail;
                reset_scroll(&mut self.state);
                self.state.console_detail = detail;
                self.state.console_body = Some(body);
            }
            KeyCode::Char(c @ '1'..='9') if self.state.open.is_some() => {
                // Inside a panel the digits still switch panels, so every
                // one of the nine stays reachable.
                let id = c as u8 - b'0';
                if self.panels.iter().any(|p| p.id() == id) {
                    self.open_panel(id);
                }
            }
            _ => {}
        }
    }

    /// A panel full-screen; the Tools, the Agents, the Files, the Events and
    /// the Advisor panel start on their page.
    fn open_panel(&mut self, id: PanelId) {
        self.state.open = Some(id);
        self.state.overlay = None;
        self.state.files_ui = Default::default();
        self.state.tools_ui.table = false;
        self.state.agents_ui.list = false;
        self.state.agents_ui.top = 0;
        self.state.events_ui.log = false;
        self.state.events_ui.top = 0;
        self.state.advisor_ui = Default::default();
        self.state.advice_index = 0;
    }

    /// The coach view's keys (§6.5); global keys fall through. What only the
    /// card shows opens it from the page (#88); `Esc` goes back a step.
    fn coach_key(&mut self, key: KeyEvent) -> bool {
        use crate::ui::state::View;
        let ui = &mut self.state.coach_ui;
        if !ui.card && matches!(key.code, KeyCode::Char('e' | '1'..='4' | 'n' | 'N' | '$')) {
            ui.card = true;
            if key.code == KeyCode::Char('e') {
                return true;
            }
        }
        match key.code {
            KeyCode::Esc => {
                if ui.why || ui.lifecycle {
                    (ui.why, ui.lifecycle) = (false, false);
                } else if ui.card {
                    *ui = Default::default();
                } else {
                    self.state.view = View::Dashboard;
                    self.advisor.note_view_left(self.state.clock_ms());
                    self.save_config();
                }
            }
            KeyCode::Char('c') => {
                self.state.view = View::Dashboard;
                self.advisor.note_view_left(self.state.clock_ms());
                self.save_config();
            }
            KeyCode::Char('e') => {
                ui.why = !ui.why;
                ui.lifecycle = false;
            }
            KeyCode::Char('l') => {
                ui.lifecycle = !ui.lifecycle;
                ui.why = false;
            }
            KeyCode::Char('$') => ui.limit_units = !ui.limit_units,
            KeyCode::Char('n') => {
                let n = self.state.advice.len();
                ui.peek = if n == 0 { 0 } else { (ui.peek + 1) % n };
                ui.light = None;
            }
            KeyCode::Char('N') => {
                let n = self.state.advice.len();
                ui.peek = if n == 0 { 0 } else { (ui.peek + n - 1) % n };
                ui.light = None;
            }
            KeyCode::Char(c @ '1'..='4') => {
                let i = (c as u8 - b'0') as usize;
                ui.light = if ui.light == Some(i) { None } else { Some(i) };
                ui.peek = 0;
            }
            KeyCode::Char(c @ ('x' | 'X')) => {
                let i = ui.peek.min(self.state.advice.len().saturating_sub(1));
                if let Some(a) = self.state.advice.get(i) {
                    let rule = a.rule;
                    self.state.advice_snoozed.push((rule, c == 'X'));
                    self.state.advice.remove(i);
                    self.state.coach_ui.peek = 0;
                } else {
                    self.state.set_toast("nothing to snooze");
                }
            }
            KeyCode::Enter => {
                let i = ui.peek.min(self.state.advice.len().saturating_sub(1));
                let Some(a) = self.state.advice.get(i).cloned() else {
                    self.state.set_toast("nothing to act on");
                    return true;
                };
                // The fix prompt when the rule has one (mod-pane US-001).
                let (text, sendable) = a.act();
                if i == 0 && self.state.advice_view.has_occupant {
                    self.state.advice_acting = true;
                }
                self.state.ask_send_ok = sendable;
                self.state.ask = Some((9, text));
            }
            _ => return false,
        }
        true
    }

    /// Draw one frame.
    /// The dashboard object as this frame would draw it.
    pub fn dashboard(&self) -> crate::dashboard::Dashboard {
        crate::dashboard::snapshot(&self.state, &self.advisor)
    }

    pub fn draw(&self, frame: &mut Frame) {
        let area = frame.area();
        if self.state.view == crate::ui::state::View::Coach {
            let body = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
            let coach =
                crate::coach::snapshot_at(&self.state, &self.advisor, Some(area.width.max(1)));
            crate::ui::coach_view::render(frame, body, &coach, &self.state);
            self.draw_footer(
                frame,
                Rect::new(
                    area.x,
                    area.y + area.height.saturating_sub(1),
                    area.width,
                    1,
                ),
            );
            if let Some((panel, text)) = &self.state.ask {
                self.draw_ask(frame, area, *panel, text);
            }
            if self.state.picker.is_some() {
                crate::ui::picker::render(frame, area, &self.state);
            }
            if self.help {
                self.draw_help(frame, area);
            }
            return;
        }
        // Console has no footer: its rule line carries the keys and the
        // body takes the last row. A toast or PAUSED borrows that row while
        // it lasts; a panel keeps its footer.
        let console = self.state.open.is_none();
        let footer_rows = if console && self.state.toast_text().is_none() && !self.state.paused {
            0
        } else {
            1
        };
        let body = Rect::new(
            area.x,
            area.y,
            area.width,
            area.height.saturating_sub(footer_rows),
        );
        let footer = Rect::new(
            area.x,
            area.y + area.height.saturating_sub(1),
            area.width,
            footer_rows,
        );
        match self
            .state
            .open
            .and_then(|id| self.panels.iter().find(|p| p.id() == id))
        {
            // A panel full-screen: its content under the frame the grid
            // used to draw, and its own view (a ledger, a call's detail)
            // over that when it opened one.
            Some(panel) => {
                if let Some(inner) = draw_frame(frame, body, panel.as_ref(), &self.state) {
                    panel.render(frame, inner, &self.state);
                }
            }
            None => {
                let mut d = crate::dashboard::snapshot(&self.state, &self.advisor);
                // Body 1 is the overview, built here where the width is known.
                if self.state.console_body() == 0 {
                    d.detail = self.state.console_detail;
                    d.overview = Some(if d.detail {
                        crate::ui::overview_view::build(&self.state, body.width)
                    } else {
                        crate::ui::overview_page::build_page(&self.state, body.width)
                    });
                    d.scroll = self.state.console_offset;
                }
                crate::ui::dashboard::render(
                    frame,
                    body,
                    &d,
                    &self.state.theme,
                    self.state.console_body(),
                    self.state.console_keys,
                    &self.state.console_offset_max,
                );
            }
        }
        // A view a panel opened (the Tokens digit's Enter opens the Context
        // ledger) draws over whatever is beneath it.
        if let Some(panel) = self
            .state
            .overlay
            .and_then(|id| self.panels.iter().find(|p| p.id() == id))
            .filter(|p| p.has_overlay())
        {
            frame.render_widget(Clear, body);
            panel.render_overlay(frame, body, &self.state);
        }
        self.draw_footer(frame, footer);
        if let Some((panel, text)) = &self.state.ask {
            self.draw_ask(frame, area, *panel, text);
        }
        if self.state.picker.is_some() {
            crate::ui::picker::render(frame, area, &self.state);
        }
        if self.help {
            self.draw_help(frame, area);
        }
    }

    fn draw_ask(&self, frame: &mut Frame, area: Rect, panel: PanelId, text: &str) {
        use ratatui::widgets::Wrap;
        let w = area.width.min(72);
        let cols = w.saturating_sub(2).max(1) as usize;
        let rows = |n: usize| n.div_ceil(cols) as u16;
        let h = (rows(text.cells()) + rows(110) + 4).min(area.height);
        let rect = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        );
        frame.render_widget(Clear, rect);
        let has_socket = self.state.messaging_socket.is_some() && self.state.ask_send_ok;
        let title = format!(
            " {}  —  Enter copy · {}Esc cancel ",
            if self.state.view == crate::ui::state::View::Coach {
                "act on the nudge".to_string()
            } else {
                format!("ask about panel {panel}")
            },
            if has_socket { "S send · " } else { "" }
        );
        let block = Block::default().borders(Borders::ALL).title(title);
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        let mut lines = vec![TLine::from(text.to_string()), TLine::from("")];
        lines.push(TLine::from(Span::styled(
            if has_socket {
                "Enter copies the draft to the clipboard. S sends it over the session socket (arrives as a peer message)."
            } else {
                "Enter copies the draft to the clipboard; paste it into Claude Code. (no messaging socket)"
            },
            self.state.theme.dim(),
        )));
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    }

    fn draw_footer(&self, frame: &mut Frame, area: Rect) {
        if area.height == 0 {
            return;
        }
        let dim = self.state.theme.dim();
        let line = if let Some(t) = self.state.toast_text() {
            TLine::from(Span::styled(format!(" {t}"), self.state.theme.warn()))
        } else {
            let mut spans = vec![Span::raw(" ")];
            if self.state.paused {
                spans.push(Span::styled(
                    format!("PAUSED +{} ", self.state.paused_pending),
                    Style::default()
                        .fg(self.state.theme.bg)
                        .bg(self.state.theme.warn),
                ));
            }
            spans.push(Span::styled(
                if self.state.view == crate::ui::state::View::Coach {
                    self.state
                        .theme
                        .coach_text(match self.state.coach_ui.card {
                            true => crate::ui::coach_view::FOOTER,
                            false => crate::ui::coach_view::PAGE_FOOTER,
                        })
                        .trim_start()
                        .to_string()
                } else {
                    let is_behind = match self.state.open {
                        Some(5) => self.state.tools_ui.table,
                        Some(6) => self.state.agents_ui.list,
                        Some(8) => self.state.events_ui.log,
                        Some(9) => self.state.advisor_ui.list,
                        _ => self.state.files_ui.every,
                    };
                    let first = match (self.state.open, is_behind) {
                        (Some(5), false) if !self.state.tools.calls.is_empty() => {
                            "e every tool  Esc back"
                        }
                        (Some(5), true) => "Esc tools  s sort  f filter",
                        (Some(6), _) if self.state.overlay == Some(6) => "Esc back",
                        (Some(6), false) if self.state.agents_ui.top_max.get() > 0 => {
                            "Enter every helper  e servers  j/k scroll  Esc back"
                        }
                        (Some(6), false) => "Enter every helper  e servers  Esc back",
                        (Some(6), true) => "Esc agents  Enter every helper",
                        (Some(7), false) if !self.state.files.files.is_empty() => {
                            "e every file  Esc back"
                        }
                        (Some(7), true) => "Esc files  j/k scroll  s sort",
                        (Some(8), _) if self.state.overlay == Some(8) => "Esc back",
                        (Some(8), _) if self.state.events.is_empty() => "Esc back",
                        (Some(8), false) if self.state.events_ui.top_max.get() > 0 => {
                            "e every event  Enter full screen  j/k scroll  Esc back"
                        }
                        (Some(8), false) => "e every event  Enter full screen  Esc back",
                        (Some(8), true) => "Esc events  / search",
                        (Some(9), _) if self.state.overlay == Some(9) => "Esc back",
                        (Some(9), _)
                            if self.state.advice.is_empty() || self.state.advice_view.is_off =>
                        {
                            "Esc back"
                        }
                        (Some(9), false) if self.state.advisor_ui.top_max.get() > 0 => {
                            "e every tip  x snooze  j/k scroll  Esc back"
                        }
                        (Some(9), false) => "e every tip  x snooze  Esc back",
                        (Some(9), true) => "n next  x snooze  Esc advisor",
                        _ => "Esc back",
                    };
                    format!("{first}  a ask  c coach  t theme  L sessions  q")
                },
                dim,
            ));
            TLine::from(spans)
        };
        frame.render_widget(Paragraph::new(line), area);
    }

    fn draw_help(&self, frame: &mut Frame, area: Rect) {
        let w = area.width.min(64);
        let h = (BINDINGS.len() as u16 + GLOSSARY.len() as u16 + 6).min(area.height);
        let rect = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        );
        frame.render_widget(Clear, rect);
        let mut lines = vec![TLine::from("")];
        for b in BINDINGS {
            lines.push(TLine::from(vec![
                Span::styled(
                    format!("  {:<16}", b.keys),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(b.action),
            ]));
        }
        lines.push(TLine::from(""));
        lines.push(TLine::from(Span::styled(
            "  what the short forms mean",
            self.state.theme.dim(),
        )));
        for g in GLOSSARY {
            lines.push(TLine::from(vec![
                Span::styled(
                    format!("  {:<16}", g.form),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(g.means),
            ]));
        }
        // The hint rides in the title: the overlay is taller than a short
        // terminal, and a clipped last line would take it with it.
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" cctop keys & short forms — any key closes ");
        frame.render_widget(Paragraph::new(lines).block(block), rect);
    }
}

// --------------------------------------------------------------- headless

/// Render one frame at `width`×`height` and return it as plain text
/// (one line per row, trailing spaces trimmed).
pub fn render_to_string(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut term = Terminal::new(backend).expect("test terminal");
    term.draw(|f| app.draw(f)).expect("draw");
    buffer_to_string(term.backend().buffer())
}

/// Render one frame as text with ANSI true-colour escapes (for recordings).
pub fn render_to_ansi(app: &App, width: u16, height: u16) -> String {
    use ratatui::style::{Color, Modifier};
    let backend = TestBackend::new(width, height);
    let mut term = Terminal::new(backend).expect("test terminal");
    term.draw(|f| app.draw(f)).expect("draw");
    let buf = term.backend().buffer();
    let code = |c: Color, fg: bool| -> String {
        let base = if fg { 38 } else { 48 };
        match c {
            Color::Rgb(r, g, b) => format!("\x1b[{base};2;{r};{g};{b}m"),
            Color::Indexed(i) => format!("\x1b[{base};5;{i}m"),
            Color::Reset => format!("\x1b[{}m", if fg { 39 } else { 49 }),
            _ => String::new(),
        }
    };
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut last: Option<(Color, Color, Modifier)> = None;
        for x in 0..buf.area.width {
            let cell = &buf[(x, y)];
            let cur = (cell.fg, cell.bg, cell.modifier);
            if last != Some(cur) {
                out.push_str("\x1b[0m");
                out.push_str(&code(cell.fg, true));
                out.push_str(&code(cell.bg, false));
                if cell.modifier.contains(Modifier::BOLD) {
                    out.push_str("\x1b[1m");
                }
                if cell.modifier.contains(Modifier::REVERSED) {
                    out.push_str("\x1b[7m");
                }
                last = Some(cur);
            }
            out.push_str(cell.symbol());
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

pub fn buffer_to_string(buf: &ratatui::buffer::Buffer) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut row = String::new();
        for x in 0..buf.area.width {
            row.push_str(buf[(x, y)].symbol());
        }
        out.push_str(row.trim_end());
        out.push('\n');
    }
    out
}

/// Parse `--keys "Tab,Enter,n,?"` into key events.
pub fn parse_keys(spec: &str) -> Vec<KeyEvent> {
    spec.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let code = match s {
                "Enter" => KeyCode::Enter,
                "Tab" => KeyCode::Tab,
                "BackTab" | "Shift-Tab" => KeyCode::BackTab,
                "Esc" => KeyCode::Esc,
                "Up" => KeyCode::Up,
                "Down" => KeyCode::Down,
                "Left" => KeyCode::Left,
                "Right" => KeyCode::Right,
                "Space" => KeyCode::Char(' '),
                s if s.chars().count() == 1 => KeyCode::Char(s.chars().next().unwrap()),
                other => KeyCode::Char(other.chars().next().unwrap_or(' ')),
            };
            KeyEvent::new(code, KeyModifiers::NONE)
        })
        .collect()
}

/// Parse `WxH`.
pub fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

// ------------------------------------------------------------ interactive

/// Restores the terminal even on panic.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> std::io::Result<TerminalGuard> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::EnterAlternateScreen,
            crossterm::event::EnableMouseCapture
        )?;
        Ok(TerminalGuard)
    }
}

/// What leaving the terminal sends.
fn leave_codes<W: Write>(w: &mut W) -> std::io::Result<()> {
    // A panic between a clear and its frame's flush leaves a synchronized
    // update open; closing one that is not open does nothing.
    crossterm::queue!(
        w,
        crossterm::terminal::EndSynchronizedUpdate,
        crossterm::event::DisableMouseCapture,
        crossterm::terminal::LeaveAlternateScreen,
        // The terminal may outlive a hangup, whose `Terminal` is not dropped.
        crossterm::cursor::Show
    )?;
    w.flush()
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = leave_codes(&mut std::io::stdout());
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = std::io::stdout().flush();
    }
}

/// Where transcript lines come from while the loop runs.
pub trait LineSource {
    /// Drain everything available right now.
    fn drain(&mut self) -> Vec<Line>;
    /// Whether the file was rewound since the last call: what was applied
    /// from it no longer holds.
    fn rewound(&mut self) -> bool {
        false
    }
}

impl LineSource for crate::tail::Tailer {
    fn drain(&mut self) -> Vec<Line> {
        let mut v = Vec::new();
        while let Some(l) = self.try_recv() {
            v.push(l);
        }
        v
    }

    fn rewound(&mut self) -> bool {
        self.take_rewound()
    }
}

/// Where the loop's input comes from: the terminal, or a script in tests.
pub trait Input {
    /// The next event, waiting at most `wait`; None when none came.
    fn next(&mut self, wait: Duration) -> std::io::Result<Option<Event>>;
}

/// The terminal's keys and resizes. crossterm (0.28 and 0.29) reads the end
/// of a closed terminal's input again and again and never returns, whatever
/// the time limit (#113): so the wait is done here, and crossterm is asked
/// only for what is there, never of a terminal that is gone.
pub struct CrosstermInput {
    #[cfg(unix)]
    tty: Option<Tty>,
    /// crossterm may hold more events of the bytes it read last.
    is_more: bool,
    /// The terminal said there is input, at the last wait.
    is_unread: bool,
}

/// The descriptor crossterm reads: the standard input when it is a terminal,
/// else `/dev/tty`.
#[cfg(unix)]
enum Tty {
    Stdin,
    Own(std::fs::File),
}

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ready {
    Nothing,
    Input,
    Gone,
    /// This descriptor cannot be waited on (`/dev/tty` on macOS).
    Unknown,
}

#[cfg(unix)]
impl Tty {
    fn open() -> Option<Tty> {
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() {
            return Some(Tty::Stdin);
        }
        std::fs::File::open("/dev/tty").ok().map(Tty::Own)
    }

    fn wait(&self, wait: Duration) -> Ready {
        use std::os::fd::AsRawFd;
        let mut p = libc::pollfd {
            fd: match self {
                Tty::Stdin => libc::STDIN_FILENO,
                Tty::Own(f) => f.as_raw_fd(),
            },
            events: libc::POLLIN,
            revents: 0,
        };
        // Rounded up: a wait under a millisecond is not none.
        let ms = i32::try_from(wait.as_micros().div_ceil(1000)).unwrap_or(i32::MAX);
        // SAFETY: one pollfd of a descriptor that stays open.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        if n <= 0 {
            // A signal ends the wait too: a resize is one.
            return Ready::Nothing;
        }
        if p.revents & libc::POLLNVAL != 0 {
            Ready::Unknown
        } else if p.revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            Ready::Gone
        } else {
            Ready::Input
        }
    }
}

/// The hangup signal came.
#[cfg(unix)]
static HANGUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Note a hangup or a plain `kill` instead of dying of it, so the loop ends as
/// `q` ends it and the terminal is its old self. One ignored at the start
/// (`nohup`) stays so. A second `kill` ends it at once: the loop may be stuck.
#[cfg(unix)]
fn note_hangup() {
    extern "C" fn on_hangup(signal: libc::c_int) {
        HANGUP.store(true, std::sync::atomic::Ordering::Relaxed);
        if signal == libc::SIGTERM {
            // SAFETY: may be called in a handler.
            unsafe { libc::signal(signal, libc::SIG_DFL) };
        }
    }
    let handler = on_hangup as extern "C" fn(libc::c_int);
    // SAFETY: the handler only stores to an atomic and calls `signal`.
    unsafe {
        for signal in [libc::SIGHUP, libc::SIGTERM] {
            if libc::signal(signal, handler as libc::sighandler_t) == libc::SIG_IGN {
                libc::signal(signal, libc::SIG_IGN);
            }
        }
    }
}

fn terminal_gone() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the terminal is gone")
}

/// How long input that crossterm does not see yet is waited for.
const UNREAD_WAIT: Duration = Duration::from_millis(50);

impl CrosstermInput {
    pub fn new() -> CrosstermInput {
        CrosstermInput {
            #[cfg(unix)]
            tty: Tty::open(),
            is_more: false,
            is_unread: false,
        }
    }

    /// Waits for input at most `wait`, and gives what is left to wait in
    /// crossterm. An error once the terminal is gone.
    #[cfg(unix)]
    fn wait(&mut self, wait: Duration) -> std::io::Result<Duration> {
        self.is_unread = false;
        let is_hung_up = || HANGUP.load(std::sync::atomic::Ordering::Relaxed);
        let Some(tty) = &self.tty else {
            return if is_hung_up() {
                Err(terminal_gone())
            } else {
                Ok(wait)
            };
        };
        // What crossterm still holds comes without a wait.
        let wait = if self.is_more { Duration::ZERO } else { wait };
        let ready = tty.wait(wait);
        if ready == Ready::Gone || is_hung_up() {
            return Err(terminal_gone());
        }
        if ready == Ready::Unknown {
            self.tty = None;
            return Ok(wait);
        }
        self.is_unread = ready == Ready::Input;
        Ok(Duration::ZERO)
    }

    #[cfg(not(unix))]
    fn wait(&mut self, wait: Duration) -> std::io::Result<Duration> {
        Ok(wait)
    }

    /// Whether the terminal is gone, now.
    fn is_gone(&mut self) -> bool {
        self.is_more = true;
        self.wait(Duration::ZERO).is_err()
    }
}

impl Default for CrosstermInput {
    fn default() -> Self {
        CrosstermInput::new()
    }
}

impl Input for CrosstermInput {
    fn next(&mut self, wait: Duration) -> std::io::Result<Option<Event>> {
        let left = self.wait(wait)?;
        self.is_more = event::poll(left)?;
        if !self.is_more && self.is_unread {
            // The kernel holds input that crossterm hears of only with the next
            // byte (edge-triggered, 1,024 bytes a read): asked again at once,
            // it would keep this loop spinning. Not long: a terminal that goes
            // away now is noticed by the next wait.
            self.is_more = event::poll(wait.min(UNREAD_WAIT))?;
        }
        if self.is_more {
            return Ok(Some(event::read()?));
        }
        Ok(None)
    }
}

/// Run the interactive loop until the user quits or the terminal is gone.
pub fn run_tui(mut app: App) -> std::io::Result<()> {
    #[cfg(unix)]
    note_hangup();
    let _guard = TerminalGuard::enter()?;
    let backend = crate::ui::quiet::QuietBackend::new(std::io::stdout());
    let mut term = Terminal::new(backend)?;
    term.clear()?;
    let mut input = CrosstermInput::new();
    let ended = run_loop(&mut app, &mut term, &mut input);
    app.release_advisor();
    // A frame may have met the closed terminal before the wait for input did.
    if ended.is_err() && input.is_gone() {
        // Dropped, it reports the cursor it cannot show on the standard
        // error, which is that terminal too: a panic.
        std::mem::forget(term);
        return Ok(());
    }
    ended
}

/// The loop (#75): transcript lines at every wake, the collectors every
/// redraw interval whether or not anything is drawn, and a draw only when
/// something shown may have changed (data, the clock's frame key, a key or
/// a resize), at most once per interval except for keys. An unchanged
/// frame writes nothing (`QuietBackend`).
pub fn run_loop<W: Write, I: Input>(
    app: &mut App,
    term: &mut Terminal<crate::ui::quiet::QuietBackend<W>>,
    input: &mut I,
) -> std::io::Result<()> {
    let start = Instant::now();
    let mut pacer = crate::pacer::Pacer::new(Duration::from_millis(app.refresh_ms));
    let mut shown: Option<FrameKey> = None;
    while !app.quit {
        let now = start.elapsed();
        pacer.set_refresh(Duration::from_millis(app.refresh_ms));
        // Data first.
        let mut changed = app.pull_lines();
        if let Some((session, toast)) = app.take_switch() {
            app.switch_to(&session, toast);
            changed = true;
        }
        // A fresh attach owes its collectors before its first frame.
        let collect = std::mem::take(&mut app.state.collect_owed) || pacer.collect_due(now);
        if collect {
            changed |= app.collect();
            pacer.collected(now);
        }
        if changed || shown.as_ref() != Some(&app.frame_key()) {
            pacer.change();
        }
        if pacer.draw_due(now) {
            if !collect {
                // Once per frame, not on every pass that brought lines: a
                // key's frame reads the clock of the key, and the alerts
                // and rules run on what is drawn.
                app.state.set_clock(now_ms());
                app.evaluate_alerts();
            }
            let updates = term.backend().updates();
            term.draw(|f| app.draw(f))?;
            shown = Some(app.frame_key());
            if term.backend().updates() != updates {
                pacer.drew(now);
            } else {
                // A collector that only may have changed something: the
                // screen did not change, so the next change is not held
                // back by this frame.
                pacer.drew_nothing();
            }
        }
        // Then input, waiting at most until the next thing is due.
        match input.next(pacer.wait(start.elapsed()))? {
            Some(Event::Key(k)) if k.kind != event::KeyEventKind::Release => {
                app.handle_key(k);
                pacer.force();
            }
            Some(Event::Resize(_, _)) => pacer.force(),
            _ => {}
        }
    }
    Ok(())
}

/// A body change starts at the top of the new body, body 1 with the page.
fn reset_scroll(state: &mut State) {
    state.console_offset = 0;
    state.console_detail = false;
}

pub fn now_ms() -> i64 {
    // A fixed clock makes headless renders reproducible (demo, snapshots).
    if let Some(v) = std::env::var_os("CCTOP_FAKE_NOW") {
        if let Some(ms) = v.to_str().and_then(|s| s.parse::<i64>().ok()) {
            return ms;
        }
    }
    real_now_ms()
}

/// The wall clock, whatever `CCTOP_FAKE_NOW` says: for how old a cache is.
pub fn real_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Draw a frame with a `TestBackend`-independent terminal (used by callers
/// that already own a terminal).
pub fn draw_once<B: Backend>(term: &mut Terminal<B>, app: &App) -> std::io::Result<()> {
    term.draw(|f| app.draw(f))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines and, once, a rewind.
    struct Rewinding(Vec<Line>, bool);
    impl LineSource for Rewinding {
        fn drain(&mut self) -> Vec<Line> {
            std::mem::take(&mut self.0)
        }
        fn rewound(&mut self) -> bool {
            std::mem::take(&mut self.1)
        }
    }

    #[test]
    fn a_rewound_transcript_is_read_again_into_a_fresh_state() {
        // Fix review, 3: the tailer sends a rewritten file again from its
        // start; applied onto the old state every line counted twice.
        let dir = std::env::temp_dir().join(format!("cctop-app-rewound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let line = |n: usize| format!("{{\"type\":\"custom-title\",\"customTitle\":\"{n}\"}}");
        std::fs::write(&path, format!("{}\n", line(1))).unwrap();
        let mut app = App::new(Vec::new(), Box::new(|l, st: &mut State| st.apply(l)));
        crate::attach::attach_headless(
            &mut app,
            &path,
            crate::ui::state::SessionInfo::from_fixture(&path),
        );
        let again = (0..3)
            .map(|n| Line::parse(&line(n)).unwrap())
            .collect::<Vec<_>>();
        let base = app.state.lines_seen;
        app.sources = vec![Box::new(Rewinding(again.clone(), false))];
        assert!(app.pull_lines());
        assert!(app.state.lines_seen > base);
        app.sources = vec![Box::new(Rewinding(again, true))];
        app.state.view = crate::ui::state::View::Coach;
        assert!(app.pull_lines());
        assert_eq!(
            app.state.lines_seen, 0,
            "a fresh state, not the lines twice"
        );
        assert_eq!(
            app.state.view,
            crate::ui::state::View::Coach,
            "preferences kept"
        );
        assert_eq!(app.state.transcript.as_deref(), Some(path.as_path()));
        assert_eq!(app.sources.len(), 1, "a new tailer reads it from the start");
        app.sources.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Stub {
        id: PanelId,
        keys: std::cell::Cell<usize>,
    }
    impl Panel for Stub {
        fn id(&self) -> PanelId {
            self.id
        }
        fn title(&self) -> String {
            format!("Stub{}", self.id)
        }
        fn summary(&self, s: &State) -> Option<String> {
            Some(format!("{} lines", s.lines_seen))
        }
        fn render(&self, frame: &mut Frame, inner: Rect, _s: &State) {
            frame.render_widget(Paragraph::new(format!("content {}", self.id)), inner);
        }
        fn handle_key(&mut self, k: KeyEvent, _s: &mut State) -> Handled {
            if k.code == KeyCode::Esc {
                return Handled::No;
            }
            self.keys.set(self.keys.get() + 1);
            Handled::Yes
        }
    }

    /// `--coach auto`: the writer assigns the arm once the model is known,
    /// alternating within the stratum, logs it, and the control arm draws
    /// no nudge while the fires are recorded.
    #[test]
    fn a_key_after_a_resize_moves_from_what_is_drawn() {
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.state.view = crate::ui::state::View::Dashboard;
        app.state.console_body = Some(0);
        app.state.console_offset = 60;
        app.state.console_offset_max.set(30); // the terminal grew
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        assert_eq!(app.state.console_offset, 29, "the first k moves one row");
    }

    /// `c` over an open panel: its keys must not work unseen, where `i` opened
    /// an overlay nobody drew and `q` no longer quit.
    #[test]
    fn a_panel_under_the_coach_view_gets_no_key() {
        let press = |app: &mut App, code| app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        for (panel, keys) in [('1', "im"), ('6', "f"), ('9', "/")] {
            let mut app = App::new(
                crate::ui::panels::all(),
                Box::new(|l, s: &mut State| s.apply(l)),
            );
            app.state = crate::advisor::tests_support::state_with_turns(3);
            app.state.view = crate::ui::state::View::Dashboard;
            press(&mut app, KeyCode::Char(panel));
            press(&mut app, KeyCode::Enter);
            let open = app.state.open;
            press(&mut app, KeyCode::Char('c'));
            keys.chars().for_each(|k| press(&mut app, KeyCode::Char(k)));
            press(&mut app, KeyCode::Char('7'));
            press(&mut app, KeyCode::Char('a'));
            assert!(app.state.ask.as_ref().is_none_or(|(of, _)| *of == 9));
            app.state.ask = None;
            assert_eq!(app.state.open, open);
            press(&mut app, KeyCode::Char('q'));
            assert!(app.quit, "panel {panel}: q after {keys}");
        }
    }

    #[test]
    fn coach_auto_alternates_the_arm_and_logs_it() {
        let home = std::env::temp_dir().join(format!("cctop-app-arm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut arms = Vec::new();
        for i in 0..3 {
            let mut app = App::new(
                crate::ui::panels::all(),
                Box::new(|l, s: &mut State| s.apply(l)),
            );
            app.config.coach = "auto".into();
            app.state = crate::advisor::tests_support::state_with_turns(3);
            app.state.session.session_id = format!("arm-{i}");
            app.state.session.cwd = std::path::PathBuf::from("/p");
            app.state.session.version = "2.1.270".into();
            app.attach_advisor(&home, true);
            app.evaluate_alerts();
            arms.push(app.advisor().exposed);
            let logged = app
                .state
                .events
                .iter()
                .any(|e| e.kind == crate::events::Kind::Coach && e.text.starts_with("coach "));
            assert!(logged, "the assignment is an Events row");
            app.release_advisor();
        }
        assert_eq!(
            arms,
            [true, false, true],
            "alternating within /p · opus · 2.1.270"
        );
        let a: crate::coach_stats::Assignments =
            serde_json::from_str(&std::fs::read_to_string(home.join("exposure.json")).unwrap())
                .unwrap();
        assert_eq!(a.strata["/p|opus|2.1.270"], 3);
        // `off` needs no model and logs; `on` (the default) logs nothing.
        let mut off = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        off.config.coach = "off".into();
        off.state.session.session_id = "arm-off".into();
        off.attach_advisor(&home, true);
        off.evaluate_alerts();
        assert!(!off.advisor().exposed);
        off.release_advisor();
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn take_switch_prefers_the_picker_and_names_a_rotation() {
        let registry = crate::registry::list(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sessions"),
        );
        let chosen = registry
            .iter()
            .find(|s| s.name == "cctop-46")
            .unwrap()
            .clone();
        let mut rotated = registry
            .iter()
            .find(|s| s.name == "finsight-3")
            .unwrap()
            .clone();
        rotated.session_id = "9d337130-79ad-4df0-8bd5-1365210208b1".into();

        let mut a = app();
        assert!(a.take_switch().is_none());

        // Both pending: the picker's choice first, the rotation on the next pass.
        a.pending_switch = Some(chosen.clone());
        a.state.rotated_to = Some(rotated.clone());
        let (first, toast) = a.take_switch().unwrap();
        assert_eq!(first.session_id, chosen.session_id);
        assert_eq!(toast, "attached to cctop-46");
        let (second, toast) = a.take_switch().unwrap();
        assert_eq!(second.session_id, rotated.session_id);
        assert_eq!(toast, "session id changed (/clear): attached to 9d337130");
        assert!(a.take_switch().is_none(), "both consumed");

        // The same id again: it ended and was resumed under another process.
        a.state.session.session_id = rotated.session_id.clone();
        a.state.rotated_to = Some(rotated);
        let (_, toast) = a.take_switch().unwrap();
        assert_eq!(toast, "session resumed: live again");
    }

    fn app() -> App {
        let panels: Vec<Box<dyn Panel>> = [1u8, 2, 8]
            .into_iter()
            .map(|id| {
                Box::new(Stub {
                    id,
                    keys: std::cell::Cell::new(0),
                }) as Box<dyn Panel>
            })
            .collect();
        App::new(panels, Box::new(|_l, _s| {}))
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn headless_render_shows_the_dashboard_and_footer() {
        let out = render_to_string(&app(), 60, 24);
        assert!(out.contains("1: ctx"), "{out}");
        assert!(out.contains("─── events "), "{out}");
        assert!(out.contains("0: home  ·  ? keys ───"), "{out}");
        // Console has no footer: the last row is the body's.
        assert!(!out.contains("?help"), "{out}");
        assert_eq!(out.lines().count(), 24);
        let mut a = app();
        a.handle_key(key('?'));
        assert!(a.state.console_keys && !a.help);
        let out = render_to_string(&a, 100, 24);
        assert!(
            out.contains("0: home  ·  Enter panel  ·  1-6 a 0 body  ·  Esc home"),
            "{out}"
        );
        a.handle_key(key('?'));
        assert!(!a.state.console_keys);
        // A toast borrows the last row while it lasts.
        a.state.set_toast("theme: nord");
        let out = render_to_string(&a, 60, 24);
        assert!(out.lines().last().unwrap().contains("theme: nord"), "{out}");
    }

    /// Console: a digit swaps the body in place, Enter opens that body's
    /// panel full-screen, and inside a panel the digits still switch
    /// panels; `0` and Esc are the way home.
    #[test]
    fn digits_open_a_panel_full_screen_and_help_lists_bindings() {
        let mut a = app();
        a.handle_key(key('3'));
        assert_eq!(a.state.open, None);
        assert_eq!(a.state.console_body(), 2);
        let out = render_to_string(&a, 60, 24);
        assert!(out.contains("─── cache "), "{out}");
        // The cache body's panel is 2 (Tokens & Cost).
        a.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.state.open, Some(2));
        let out = render_to_string(&a, 40, 16);
        assert!(out.contains("Stub2") && out.contains("content 2"), "{out}");
        assert!(out.contains("0 lines"), "the summary in the frame: {out}");
        assert!(out.contains("Esc back"), "{out}");
        // The stub panel swallows every key but Esc (a real panel passes
        // digits through, which switch panels).
        a.handle_key(key('5'));
        assert_eq!(a.state.open, Some(2));
        a.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.state.open, None);
        assert_eq!(a.state.console_body(), 2, "Esc from a panel keeps the body");
        a.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.state.console_body(), crate::dashboard::EVENTS_BODY);
        a.handle_key(key('a'));
        assert_eq!(a.state.console_body(), crate::dashboard::ADVISOR_BODY);
        a.handle_key(key('0'));
        assert_eq!(a.state.console_body(), crate::dashboard::EVENTS_BODY);
        // A body whose panel the app does not have: Enter does nothing.
        a.handle_key(key('5'));
        a.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.state.open, None);
        // `?` elsewhere (the coach view here; a panel too) is the help
        // overlay; on Console it is the rule line's key map.
        a.handle_key(key('c'));
        assert_eq!(a.state.view, crate::ui::state::View::Coach);
        a.handle_key(key('?'));
        // Tall enough for both lists: the overlay is the keys and the
        // glossary, and it clips to the terminal.
        let out = render_to_string(&a, 80, 32);
        assert!(out.contains("cctop keys"));
        for b in BINDINGS {
            assert!(out.contains(b.action), "missing {}", b.action);
        }
        // Every short form a surface draws is named, `159c` among them.
        assert!(out.contains("what the short forms mean"), "{out}");
        for g in GLOSSARY {
            assert!(out.contains(g.form), "missing short form {}", g.form);
            assert!(out.contains(g.means), "missing gloss {}", g.means);
        }
        assert!(
            out.contains("c is calls"),
            "the one that prompted this: {out}"
        );
        insta::assert_snapshot!("help_keys_and_short_forms_80x32", out);
        a.handle_key(key('x'));
        assert!(!a.help);
    }

    #[test]
    fn keys_route_to_the_open_panel() {
        let mut a = app();
        a.handle_key(key('1'));
        a.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.state.open, Some(1));
        a.handle_key(key('j'));
        a.handle_key(key('j'));
        // The stub swallows every key but Esc.
        assert!(a.state.open.is_some());
        a.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.state.open, None);
    }

    /// #79: body 1 is the page; everything today's overview showed is one more
    /// press away.
    #[test]
    fn one_opens_the_page_and_again_the_detail() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-r.jsonl");
        let mut a = App::new(crate::ui::panels::all(), Box::new(|l, s| s.apply(l)));
        a.caps = crate::theme::Caps::full();
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        crate::attach::attach_headless(&mut a, &path, info);
        let shows = |a: &App, page: bool| {
            let out = render_to_string(a, 122, 90);
            assert_eq!(out.contains("1: Context "), page, "{out}");
            assert_eq!(out.contains("1: detail"), page, "{out}");
            for s in [
                "Context window",
                "Cost per turn",
                "How to avoid each rebuild",
                "1: page",
            ] {
                assert_eq!(out.contains(s), !page, "{s}: {out}");
            }
        };
        a.handle_key(key('1'));
        shows(&a, true);
        a.state.console_offset = 3;
        a.handle_key(key('1'));
        shows(&a, false);
        assert_eq!(a.state.console_offset, 0);
        a.handle_key(key('1'));
        shows(&a, true);
        for other in ['3', 'a', '0'] {
            a.handle_key(key('1'));
            assert!(a.state.console_detail);
            a.handle_key(key(other));
            a.handle_key(key('1'));
            shows(&a, true);
        }
    }

    #[test]
    fn pause_buffers_and_resume_applies() {
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let c2 = count.clone();
        let mut a = App::new(
            Vec::new(),
            Box::new(move |l, s: &mut State| {
                c2.set(c2.get() + 1);
                s.apply(l);
            }),
        );
        let line = || Line::parse(r#"{"type":"queue-operation","operation":"enqueue"}"#).unwrap();
        a.feed(line());
        assert_eq!(count.get(), 1);
        a.handle_key(key('p'));
        assert!(a.state.paused);
        a.feed(line());
        a.feed(line());
        assert_eq!(count.get(), 1);
        assert_eq!(a.state.paused_pending, 2);
        assert!(
            render_to_string(&a, 40, 5).contains("PAUSED +2") || a.state.toast_text().is_some()
        );
        a.handle_key(key('p'));
        assert_eq!(count.get(), 3);
        assert_eq!(a.state.lines_seen, 3);
    }

    /// #104: `State::apply` counts a line, the feed does not count it again,
    /// so `cctop run` has the count the query and the pane have.
    #[test]
    fn a_fed_line_counts_once_as_in_a_load() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let lines = crate::transcript::parse_file(&path).unwrap();
        let n = lines.len();
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let loaded = crate::load::state_from(&path, info).lines_seen;
        assert_eq!(loaded, n);
        let mut a = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
        for (i, line) in lines.into_iter().enumerate() {
            a.feed(line);
            assert_eq!(a.state.lines_seen, i + 1);
        }
        assert_eq!(a.state.lines_seen, loaded);
    }

    #[test]
    fn refresh_bounds_toast_and_quit() {
        let mut a = app();
        for _ in 0..30 {
            a.handle_key(key('+'));
        }
        assert_eq!(a.refresh_ms, REFRESH_MAX_MS);
        for _ in 0..30 {
            a.handle_key(key('-'));
        }
        assert_eq!(a.refresh_ms, REFRESH_MIN_MS);
        a.state.now_ms = 0;
        a.state.set_toast("hello");
        assert!(render_to_string(&a, 40, 6).contains("hello"));
        a.state.now_ms = 5_000;
        assert!(!render_to_string(&a, 40, 6).contains("hello"));
        a.handle_key(key('q'));
        assert!(a.quit);
        let mut b = app();
        b.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(b.quit);
    }

    /// A hook that counts its runs and reports what `says` holds.
    fn counting(
        runs: &std::rc::Rc<std::cell::Cell<usize>>,
        says: &std::rc::Rc<std::cell::Cell<bool>>,
    ) -> TickHook {
        let (runs, says) = (runs.clone(), says.clone());
        Box::new(move |_s: &mut State| {
            runs.set(runs.get() + 1);
            says.get()
        })
    }

    #[test]
    fn collect_reports_what_its_hooks_report() {
        use std::{cell::Cell, rc::Rc};
        let mut a = app();
        let runs = Rc::new(Cell::new(0));
        let never = Rc::new(Cell::new(false));
        let says = Rc::new(Cell::new(false));
        a.tick_hooks.push(counting(&runs, &never));
        a.tick_hooks.push(counting(&Rc::new(Cell::new(0)), &says));
        let _ = a.collect(); // the first may report the advice it set up
        assert!(!a.collect());
        assert_eq!(runs.get(), 2);
        says.set(true);
        assert!(a.collect());
        assert_eq!(runs.get(), 3);
    }

    #[test]
    fn collect_runs_every_hook_even_after_one_reports_a_change() {
        use std::{cell::Cell, rc::Rc};
        let mut a = app();
        let (first, second) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        a.tick_hooks
            .push(counting(&first, &Rc::new(Cell::new(true))));
        a.tick_hooks
            .push(counting(&second, &Rc::new(Cell::new(false))));
        assert!(a.collect());
        assert_eq!((first.get(), second.get()), (1, 1));
    }

    #[test]
    fn evaluate_alerts_is_quiet_when_nothing_moves() {
        let mut a = attached("fixtures/session-a.jsonl", false);
        assert!(a.state.lines_seen > 0);
        let _ = a.evaluate_alerts();
        assert!(!a.evaluate_alerts());
    }

    /// `fixture` attached headless, its session made live when `alive`.
    fn attached(fixture: &str, alive: bool) -> App {
        attached_at(fixture, usize::MAX, alive)
    }

    /// The first `lines` lines of `fixture`, attached headless.
    fn attached_at(fixture: &str, lines: usize, alive: bool) -> App {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture);
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        crate::attach::attach_headless_prefix(
            &mut a,
            &path,
            crate::ui::state::SessionInfo::from_fixture(&path),
            lines,
        );
        a.state.session.alive = alive;
        a
    }

    /// Fixture B at line 738, between turns (as in `tests/clock_steps.rs`),
    /// two hours after that line: no turn runs and the cache is cold, so
    /// the shown clock steps by the minute.
    fn idle_b() -> (App, i64) {
        let a = attached_at("fixtures/session-b.jsonl", 738, true);
        let t0 = a.state.last_line_at_ms.unwrap() + 2 * 3_600_000;
        (a, t0)
    }

    #[test]
    fn an_idle_minute_has_one_frame_key() {
        let (mut a, t0) = idle_b();
        a.state.set_clock(t0 + 5_000);
        let (key, frame) = (a.frame_key(), render_to_string(&a, 100, 40));
        a.state.set_clock(t0 + 55_000);
        assert_eq!(a.frame_key(), key);
        assert_eq!(render_to_string(&a, 100, 40), frame);
    }

    #[test]
    fn the_next_minute_moves_the_key() {
        let (mut a, t0) = idle_b();
        a.state.set_clock(t0 + 5_000);
        let key = a.frame_key();
        a.state.set_clock(t0 + 65_000);
        assert_ne!(a.frame_key().shown_ms, key.shown_ms);
    }

    /// The tick hooks run before the clock is settled, so the frame after a
    /// tick that changes the step is drawn on the new one.
    #[test]
    fn a_tick_that_changes_the_step_shows_it_in_the_next_frame() {
        let mut a = attached_at("fixtures/session-b.jsonl", 738, true);
        a.state.clock_override = false;
        a.state.last_line_at_ms = Some(now_ms() - 2 * 3_600_000 - 30_500);
        a.state.session.status = crate::ui::state::SessionStatus::Idle;
        a.collect();
        assert!(a.state.ages().minutes, "idle and cold: by the minute");
        a.tick_hooks.push(Box::new(|s: &mut State| {
            s.session.status = crate::ui::state::SessionStatus::Busy;
            true
        }));
        a.collect();
        assert!(!a.state.ages().minutes, "busy: by the second");
        assert!(a.state.exact_clock_ms() - a.state.clock_ms() < 1_000);
    }

    #[test]
    fn a_toast_moves_the_key_when_it_expires() {
        let (mut a, t0) = idle_b();
        a.state.set_clock(t0);
        a.state.set_toast("x");
        a.state.set_clock(t0 + 1_000);
        assert_eq!(a.frame_key().toast.as_deref(), Some("x"));
        a.state.set_clock(t0 + 3_001);
        assert_eq!(a.frame_key().toast, None);
    }

    #[test]
    fn an_open_picker_moves_the_key_each_second() {
        let (mut a, t0) = idle_b();
        let t0 = t0 - t0.rem_euclid(1000); // on a whole second
        a.state.picker = Some(Default::default());
        a.state.set_clock(t0);
        let key = a.frame_key();
        a.state.set_clock(t0 + 400);
        assert_eq!(a.frame_key(), key);
        a.state.set_clock(t0 + 1_000);
        assert_ne!(a.frame_key(), key);
    }

    #[test]
    fn an_ended_session_has_one_key() {
        let mut a = attached("fixtures/session-a.jsonl", false);
        let now = a.state.last_line_at_ms.unwrap() + 3_600_000;
        a.state.set_clock(now);
        let key = a.frame_key();
        a.state.set_clock(now + 600_000);
        assert_eq!(a.frame_key(), key);
    }

    /// A writer that keeps the bytes and, at each flush that sent any,
    /// when that frame went out.
    #[derive(Default)]
    struct Frames {
        bytes: Vec<u8>,
        unflushed: usize,
        at: Vec<Instant>,
    }
    impl Write for Frames {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.bytes.extend_from_slice(buf);
            self.unflushed += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if self.unflushed > 0 {
                self.at.push(Instant::now());
                self.unflushed = 0;
            }
            Ok(())
        }
    }

    fn loop_term() -> Terminal<crate::ui::quiet::QuietBackend<Frames>> {
        Terminal::with_options(
            crate::ui::quiet::QuietBackend::new(Frames::default()),
            ratatui::TerminalOptions {
                viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 80, 24)),
            },
        )
        .unwrap()
    }

    /// Input from a script: each event at its offset, then `q` once the
    /// script's time is up. It sleeps the loop's wait in real time.
    struct Script {
        start: Instant,
        until: Duration,
        events: std::collections::VecDeque<(Duration, Event)>,
        delivered: Vec<Instant>,
    }
    impl Script {
        fn new(until: Duration, events: Vec<(Duration, Event)>) -> Script {
            Script {
                start: Instant::now(),
                until,
                events: events.into(),
                delivered: Vec::new(),
            }
        }
    }
    impl Input for Script {
        fn next(&mut self, wait: Duration) -> std::io::Result<Option<Event>> {
            let now = self.start.elapsed();
            let due = self.events.front().map_or(self.until, |(t, _)| *t);
            std::thread::sleep(wait.min(due.saturating_sub(now)));
            let now = self.start.elapsed();
            if self.events.front().is_some_and(|(t, _)| *t <= now) {
                self.delivered.push(Instant::now());
                return Ok(self.events.pop_front().map(|(_, e)| e));
            }
            if self.events.is_empty() && now >= self.until {
                return Ok(Some(Event::Key(key('q'))));
            }
            Ok(None)
        }
    }

    #[test]
    fn collectors_run_while_nothing_is_drawn() {
        use std::{cell::Cell, rc::Rc};
        let mut a = app();
        let runs = Rc::new(Cell::new(0));
        a.tick_hooks
            .push(counting(&runs, &Rc::new(Cell::new(false))));
        a.refresh_ms = 250;
        let mut term = loop_term();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_secs(3), vec![]),
        )
        .unwrap();
        assert!((10..=13).contains(&runs.get()), "{} collects", runs.get());
        let frames = &term.backend().writer().at;
        assert_eq!(frames.len(), 1, "only the first frame was sent");
    }

    /// One line on the source's `n`-th drain.
    struct LateAt(usize, usize);
    impl LineSource for LateAt {
        fn drain(&mut self) -> Vec<Line> {
            self.0 += 1;
            if self.0 != self.1 {
                return Vec::new();
            }
            vec![Line::parse(r#"{"type":"custom-title","customTitle":"t"}"#).unwrap()]
        }
    }

    #[test]
    fn a_line_is_drawn_on_the_next_pass() {
        let mut a = App::new(
            app().panels,
            Box::new(|_l, s: &mut State| s.set_toast("line")),
        );
        a.sources.push(Box::new(LateAt(0, 20)));
        let mut term = loop_term();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_secs(2), vec![]),
        )
        .unwrap();
        let w = term.backend().writer();
        assert_eq!(w.at.len(), 2, "the first frame, then the line's");
        let bytes = String::from_utf8_lossy(&w.bytes);
        assert!(bytes.contains("line"), "{bytes}");
    }

    /// A collector that reports a change every time draws frames that
    /// write nothing; they do not hold a real change back.
    #[test]
    fn a_frame_that_wrote_nothing_does_not_delay_a_line() {
        use std::{cell::Cell, rc::Rc};
        let fed: Rc<Cell<Option<Instant>>> = Rc::default();
        let at = fed.clone();
        let mut a = App::new(
            app().panels,
            Box::new(move |_l, s: &mut State| {
                at.set(Some(Instant::now()));
                s.set_toast("line");
            }),
        );
        a.tick_hooks
            .push(counting(&Rc::new(Cell::new(0)), &Rc::new(Cell::new(true))));
        // Passes come every 50 ms and collects every 250 ms: the 17th
        // drain is about 50 ms after a collect's empty frame.
        a.sources.push(Box::new(LateAt(0, 17)));
        let mut term = loop_term();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_secs(2), vec![]),
        )
        .unwrap();
        let frames = &term.backend().writer().at;
        assert_eq!(frames.len(), 2, "the first frame, then the line's");
        let lag = frames[1].duration_since(fed.get().unwrap());
        assert!(lag < Duration::from_millis(100), "{lag:?}");
    }

    #[test]
    fn a_key_draws_at_once() {
        let mut a = app();
        let mut term = loop_term();
        let keys = vec![
            (Duration::from_millis(1000), Event::Key(key('?'))),
            (Duration::from_millis(1500), Event::Key(key('?'))),
        ];
        let mut script = Script::new(Duration::from_secs(2), keys);
        run_loop(&mut a, &mut term, &mut script).unwrap();
        let frames = &term.backend().writer().at;
        assert_eq!(frames.len(), 3, "the first frame, then one per key");
        for (key_at, frame_at) in script.delivered.iter().zip(&frames[1..]) {
            let lag = frame_at.duration_since(*key_at);
            // Waiting for the interval would be 250 ms; 100 ms leaves room
            // for a loaded CI runner.
            assert!(lag < Duration::from_millis(100), "{lag:?}");
        }
    }

    /// Fresh review of #75, 1: a panic between a clear and its frame's
    /// flush leaves the terminal inside a synchronized update; leaving
    /// closes it first, so the shell is never frozen.
    #[test]
    fn leaving_the_terminal_closes_a_synchronized_update() {
        let mut out = Vec::new();
        leave_codes(&mut out).unwrap();
        let at = |needle: &[u8]| out.windows(needle.len()).position(|w| w == needle);
        let end = at(b"\x1b[?2026l").expect("the update is closed");
        assert!(end < at(b"\x1b[?1049l").expect("the screen is left"));
    }

    /// Fresh review of #75, 2: a fresh attach (a switch, a rewind) owes a
    /// collect before its first frame, not one interval later.
    #[test]
    fn a_fresh_attach_collects_before_its_frame() {
        use std::{cell::Cell, rc::Rc};
        let mut a = App::new(
            app().panels,
            Box::new(|_l, s: &mut State| s.collect_owed = true),
        );
        a.refresh_ms = 2000;
        let runs = Rc::new(Cell::new(0));
        a.tick_hooks
            .push(counting(&runs, &Rc::new(Cell::new(false))));
        a.sources.push(Box::new(LateAt(0, 10)));
        let mut term = loop_term();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_millis(1500), vec![]),
        )
        .unwrap();
        assert_eq!(runs.get(), 2, "the first collect, then the owed one");
    }

    #[test]
    fn attaching_owes_a_collect() {
        let mut a = app();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-a.jsonl");
        crate::attach::attach_headless(
            &mut a,
            &path,
            crate::ui::state::SessionInfo::from_fixture(&path),
        );
        assert!(a.state.collect_owed);
    }

    /// Fresh review of #75, 3: lines streaming inside the interval do not
    /// read the clock and run the alerts and rules on every 50 ms pass;
    /// that happens once per frame.
    #[test]
    fn streaming_lines_read_the_clock_once_per_frame() {
        struct Every;
        impl LineSource for Every {
            fn drain(&mut self) -> Vec<Line> {
                vec![Line::parse(r#"{"type":"custom-title","customTitle":"t"}"#).unwrap()]
            }
        }
        let mut a = app();
        a.refresh_ms = 2000;
        a.sources.push(Box::new(Every));
        let mut term = loop_term();
        let started = now_ms();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_millis(1500), vec![]),
        )
        .unwrap();
        let read = a.state.now_ms - started;
        assert!(
            read < 500,
            "the clock was read {read} ms in, between frames"
        );
    }

    /// Review of #75, 1: a key's frame reads the clock of the key, not of
    /// the last collect (up to the 2 s interval old).
    #[test]
    fn a_key_frame_reads_the_clock_of_the_key() {
        let mut a = app();
        a.refresh_ms = 2000;
        let mut term = loop_term();
        let started = now_ms();
        let keys = vec![(Duration::from_millis(1000), Event::Key(key('?')))];
        let mut script = Script::new(Duration::from_millis(1500), keys);
        run_loop(&mut a, &mut term, &mut script).unwrap();
        assert_eq!(term.backend().writer().at.len(), 2);
        let read = a.state.now_ms - started;
        assert!(read >= 900, "the key's frame read the clock {read} ms in");
    }

    #[test]
    fn an_idle_ended_session_writes_nothing() {
        use std::{cell::Cell, rc::Rc};
        let mut a = attached("fixtures/session-a.jsonl", false);
        // A collector that says it may have changed something on every
        // collect: the dashboard is drawn again each time, and those frames
        // write nothing (fresh review of #75, 6).
        let runs = Rc::new(Cell::new(0));
        a.tick_hooks
            .push(counting(&runs, &Rc::new(Cell::new(true))));
        let mut term = loop_term();
        run_loop(
            &mut a,
            &mut term,
            &mut Script::new(Duration::from_secs(2), vec![]),
        )
        .unwrap();
        let w = term.backend().writer();
        assert!(w.bytes.len() > 1_000);
        assert!(runs.get() >= 5, "{} collects drew again", runs.get());
        assert_eq!(w.at.len(), 1, "only the first frame was sent");
    }

    #[test]
    fn key_and_size_parsing() {
        let k = parse_keys("Tab, Enter,n,?");
        assert_eq!(k.len(), 4);
        assert_eq!(k[0].code, KeyCode::Tab);
        assert_eq!(k[1].code, KeyCode::Enter);
        assert_eq!(k[2].code, KeyCode::Char('n'));
        assert_eq!(k[3].code, KeyCode::Char('?'));
        assert_eq!(parse_size("60x51"), Some((60, 51)));
        assert_eq!(parse_size("bad"), None);
    }

    #[test]
    fn without_a_file_the_footer_offers_no_list_of_them() {
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        a.state = State::new(crate::metrics::Pricing::bundled());
        a.state.open = Some(7);
        let out = render_to_string(&a, 80, 40);
        assert!(out.contains("Claude has not opened a file yet."), "{out}");
        assert!(!out.contains("e every file"), "{out}");
    }

    /// The Tools panel opens on its page; `e` shows every tool, `Esc` comes
    /// back a step at a time (#89).
    #[test]
    fn e_opens_the_table_and_esc_comes_back() {
        use crate::tools_page::tests_support::{drawing, empty};
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        a.state = drawing();
        a.state.open = Some(7);
        let press = |a: &mut App, code| a.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        a.handle_key(key('5'));
        let page = render_to_string(&a, 80, 40);
        assert!(page.contains("What to do next time"), "{page}");
        assert!(
            page.contains("e every tool") && !page.contains("p95"),
            "{page}"
        );
        // The table's keys do nothing on the page.
        for k in ['s', 'f'] {
            a.handle_key(key(k));
        }
        assert_eq!(render_to_string(&a, 80, 40), page);
        // The panel's question is the page's prompt.
        a.handle_key(key('a'));
        let (_, asked) = a.state.ask.take().unwrap();
        assert!(
            asked.contains("for src/state.rs, read the lines"),
            "{asked}"
        );
        a.handle_key(key('e'));
        let table = render_to_string(&a, 80, 40);
        assert!(
            table.contains("p95") && table.contains("Esc tools"),
            "{table}"
        );
        a.handle_key(key('f'));
        for c in "bash".chars() {
            a.handle_key(key(c));
        }
        press(&mut a, KeyCode::Enter);
        press(&mut a, KeyCode::Enter);
        assert_eq!(a.state.overlay, Some(5));
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.overlay, None);
        assert!(a.state.tools_ui.filter.is_some());
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.tools_ui.filter, None);
        assert_eq!(render_to_string(&a, 80, 40), table);
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        // Another panel and back: the page again.
        for k in ['e', '7', '5'] {
            a.handle_key(key(k));
        }
        assert_eq!(render_to_string(&a, 80, 40), page);
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.open, None);

        a.state = empty();
        a.state.open = Some(5);
        a.handle_key(key('e'));
        let out = render_to_string(&a, 80, 40);
        assert!(out.contains("No tool calls yet."), "{out}");
        assert!(!out.contains("e every tool"), "{out}");
    }

    /// Panel 6 opens on its page; `e` has the servers' processes, `Enter` the
    /// ledger, `Esc` comes back a step at a time (#90).
    #[test]
    fn panel_6_has_a_page_a_list_and_a_ledger() {
        use crate::agents_page::tests_support::{drawing, failed};
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        a.state = drawing();
        a.state.open = Some(7);
        let press = |a: &mut App, code| a.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        a.handle_key(key('6'));
        let page = render_to_string(&a, 80, 40);
        assert!(page.contains("Run the test suite failed ───"), "{page}");
        assert!(page.contains("Enter every helper  e servers"), "{page}");
        assert!(!page.contains("j/k scroll"), "{page}");
        a.handle_key(key('e'));
        let list = render_to_string(&a, 80, 40);
        assert!(list.contains("pid 9001") && list.contains("↻2"), "{list}");
        assert!(list.contains("Esc agents"), "{list}");
        press(&mut a, KeyCode::Enter);
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), list);
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        press(&mut a, KeyCode::Enter);
        let ledger = render_to_string(&a, 80, 40);
        assert!(
            ledger.contains("waste") && ledger.contains("ret"),
            "{ledger}"
        );
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.open, None);

        // A page longer than the panel scrolls, and starts at its top again.
        a.state = failed();
        a.state.open = Some(7);
        a.handle_key(key('6'));
        let top = render_to_string(&a, 80, 20);
        assert!(top.contains("j/k scroll"), "{top}");
        assert!(!top.contains("Check table 9"), "{top}");
        for _ in 0..40 {
            a.handle_key(key('j'));
        }
        let end = render_to_string(&a, 80, 20);
        assert!(end.contains("Check table 9"), "{end}");
        a.handle_key(key('k'));
        assert_ne!(render_to_string(&a, 80, 20), end);
        for k in ['e', '7', '6'] {
            a.handle_key(key(k));
        }
        assert_eq!(render_to_string(&a, 80, 20), top);
    }

    /// Panel 8 opens on its page; `e` has the log with all its keys, `Enter`
    /// the log full screen, `Esc` comes back a step at a time (#92).
    #[test]
    fn panel_8_has_a_page_and_a_log() {
        use crate::events_page::tests_support::{drawing, fifty_open, one, start};
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        a.state = drawing();
        a.state.open = Some(7);
        let press = |a: &mut App, code| a.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        a.handle_key(key('8'));
        let page = render_to_string(&a, 80, 40);
        assert!(page.contains("git push denied ───"), "{page}");
        assert!(page.contains("e every event  Enter full screen"), "{page}");
        assert!(!page.contains("j/k scroll"), "{page}");
        // The log's keys do nothing on the page.
        for k in ['/', 'n', 'g', 'G', 'j', 'k'] {
            a.handle_key(key(k));
            assert_eq!(render_to_string(&a, 80, 40), page, "{k}");
        }
        a.handle_key(key('a'));
        let (_, asked) = a.state.ask.take().unwrap();
        assert_eq!(asked, "Run `git push` again; I will allow it this time.");

        a.handle_key(key('e'));
        let log = render_to_string(&a, 80, 40);
        assert!(log.contains("tool   Bash"), "{log}");
        assert!(log.contains("Esc events  / search"), "{log}");
        a.handle_key(key('/'));
        for c in "bash".chars() {
            a.handle_key(key(c));
        }
        press(&mut a, KeyCode::Enter);
        let found = a.state.events_ui.scroll;
        a.handle_key(key('n'));
        assert_ne!(a.state.events_ui.scroll, found, "n: the next match");
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.events_ui.search, None);
        assert_eq!(render_to_string(&a, 80, 40), log);
        press(&mut a, KeyCode::Enter);
        assert_eq!(a.state.overlay, Some(8));
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), log);
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        press(&mut a, KeyCode::Enter);
        assert!(render_to_string(&a, 80, 40).contains("/ search"));
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        // A search left behind takes no key from the page.
        a.handle_key(key('e'));
        a.handle_key(key('/'));
        a.handle_key(key('x'));
        press(&mut a, KeyCode::Enter);
        a.state.events_ui.log = false;
        a.handle_key(key('7'));
        assert_eq!(a.state.open, Some(7));
        a.handle_key(key('8'));
        a.state.events_ui.search = None;
        assert_eq!(render_to_string(&a, 80, 40), page);
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.open, None);

        // A page longer than the panel scrolls, and starts at its top again.
        a.state = fifty_open();
        a.state.open = Some(7);
        a.handle_key(key('8'));
        let top = render_to_string(&a, 80, 20);
        assert!(
            top.contains("j/k scroll") && !top.contains("Next:"),
            "{top}"
        );
        for _ in 0..40 {
            a.handle_key(key('j'));
        }
        let end = render_to_string(&a, 80, 20);
        assert!(end.contains("Next: ask Claude"), "{end}");
        for k in ['e', '7', '8'] {
            a.handle_key(key(k));
        }
        assert_eq!(render_to_string(&a, 80, 20), top);

        // What is open has a prompt of its own; without it the log is asked
        // about, as before.
        a.state = one();
        a.state.open = Some(8);
        a.handle_key(key('a'));
        let (_, asked) = a.state.ask.take().unwrap();
        assert!(!asked.starts_with("cctop recent"), "{asked}");
        a.state = crate::events_page::tests_support::none();
        a.state.open = Some(8);
        a.handle_key(key('a'));
        let (_, asked) = a.state.ask.take().unwrap();
        assert!(asked.starts_with("cctop recent events"), "{asked}");

        a.state = start();
        a.state.open = Some(8);
        let empty = render_to_string(&a, 80, 40);
        assert!(empty.contains("turn 1 has not started yet"), "{empty}");
        assert!(!empty.contains("e every event"), "{empty}");
        a.handle_key(key('e'));
        assert_eq!(render_to_string(&a, 80, 40), empty);
    }

    /// Panel 9 opens on its page; `e` has every tip with the keys for one of
    /// them, `Enter` the same full screen, `Esc` comes back a step at a time
    /// (#93).
    #[test]
    fn panel_9_has_a_page_and_a_list() {
        use crate::advisor_page::tests_support::tip_of;
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        let start = |a: &mut App| {
            a.state = crate::coach_page::tests_support::fresh();
            let compact = crate::advisor_page::tests_support::named("a06_two");
            a.state.advice = vec![
                tip_of("A23", &a.state),
                tip_of("A06", &compact),
                tip_of("A03", &crate::advisor_page::tests_support::named("a03")),
            ];
            a.state.advice_view.has_occupant = true;
            a.state.open = Some(7);
            a.handle_key(key('9'));
        };
        let press = |a: &mut App, code| a.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        start(&mut a);
        let page = render_to_string(&a, 80, 40);
        assert!(page.contains("less per turn"), "{page}");
        assert!(page.contains("e every tip  x snooze  Esc back"), "{page}");
        for k in ['n', 'N', 'j', 'k'] {
            a.handle_key(key(k));
            assert_eq!(render_to_string(&a, 80, 40), page, "{k}");
        }
        a.handle_key(key('a'));
        assert_eq!(a.state.ask.take().unwrap().1, crate::advisor::HANDOFF);

        a.handle_key(key('e'));
        let list = render_to_string(&a, 80, 40);
        assert!(list.contains("▸ Start fresh after this task"), "{list}");
        assert!(list.contains("◆ Compact with a focus"), "{list}");
        assert!(list.contains("n next  x snooze  Esc advisor"), "{list}");
        // The list goes to the tip the keys are for, and scrolls.
        a.handle_key(key('n'));
        let second = render_to_string(&a, 80, 20);
        assert!(second.contains("▸ Compact with a focus"), "{second}");
        a.handle_key(key('k'));
        assert_ne!(render_to_string(&a, 80, 20), second);
        a.handle_key(key('x'));
        assert_eq!(a.state.advice_snoozed, [("A06", false)]);
        assert_eq!((a.state.advice.len(), a.state.advice_index), (2, 0));
        press(&mut a, KeyCode::Esc);
        let back = render_to_string(&a, 80, 40);
        assert!(back.contains("Later: keep tool output small"), "{back}");
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.open, None);

        // The page's tip goes and the next one takes its place.
        start(&mut a);
        a.handle_key(key('x'));
        assert_eq!(a.state.advice_snoozed, [("A23", false)]);
        let next = render_to_string(&a, 80, 40);
        assert!(next.contains("◆ Compact with a focus"), "{next}");

        // The mark stays on its tip when another one goes before it, and goes
        // to the first when its own is gone.
        start(&mut a);
        a.handle_key(key('e'));
        a.handle_key(key('n'));
        a.state.advisor_ui.jump.set(false);
        let mut tips = a.state.advice.clone();
        tips.insert(
            0,
            tip_of("A32", &crate::advisor_page::tests_support::named("a32")),
        );
        a.set_tips(tips.clone());
        assert_eq!(a.state.advice[a.state.advice_index].rule, "A06");
        assert!(a.state.advisor_ui.jump.get(), "the list follows it");
        tips.retain(|t| t.rule != "A06");
        a.set_tips(tips);
        assert_eq!(a.state.advice_index, 0);

        // Without a tip there is no list, and the next tip opens on the page.
        for code in [KeyCode::Char('e'), KeyCode::Enter] {
            start(&mut a);
            press(&mut a, code);
            a.state.advice.clear();
            a.close_empty_list();
            assert_eq!((a.state.advisor_ui.list, a.state.overlay), (false, None));
        }

        start(&mut a);
        press(&mut a, KeyCode::Enter);
        assert_eq!(a.state.overlay, Some(9));
        assert!(a.state.advice_acting);
        let full = render_to_string(&a, 80, 40);
        assert!(
            full.contains("Every tip") && full.contains("▸ Start fresh"),
            "{full}"
        );
        press(&mut a, KeyCode::Esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        // The page comes back from another tip of the full screen as it was, in
        // a short window too, and its keys are for the tip it shows.
        let short = render_to_string(&a, 80, 16);
        press(&mut a, KeyCode::Enter);
        a.handle_key(key('n'));
        let second = render_to_string(&a, 80, 16);
        assert!(second.contains("▸ Compact with a focus"), "{second}");
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.state.advisor_ui.top.get(), 0);
        assert_eq!(render_to_string(&a, 80, 16), short);
        a.handle_key(key('a'));
        assert_eq!(a.state.ask.take().unwrap().1, crate::advisor::HANDOFF);
        a.handle_key(key('x'));
        assert_eq!(a.state.advice_snoozed, [("A23", false)]);
        // Over the list, the marked tip stays the marked one.
        start(&mut a);
        a.handle_key(key('e'));
        press(&mut a, KeyCode::Enter);
        a.handle_key(key('n'));
        press(&mut a, KeyCode::Esc);
        let list = render_to_string(&a, 80, 40);
        assert!(list.contains("▸ Compact with a focus"), "{list}");

        start(&mut a);
        for _ in 0..3 {
            press(&mut a, KeyCode::Enter);
            a.handle_key(key('X'));
        }
        assert_eq!((a.state.overlay, a.state.advice.len()), (None, 0));

        // Nothing to save, and a session that shows no tip.
        start(&mut a);
        for is_off in [true, false] {
            a.state.advice_view.is_off = is_off;
            if !is_off {
                a.state.advice.clear();
            }
            a.state.advice_snoozed.clear();
            a.state.advice_acting = false;
            let words = match is_off {
                true => "The coach is off for this session",
                false => "Nothing to save right now",
            };
            let page = render_to_string(&a, 80, 40);
            assert!(
                page.contains(words) && !page.contains("e every tip"),
                "{page}"
            );
            for k in ['e', 'x', 'X', 'n'] {
                a.handle_key(key(k));
            }
            press(&mut a, KeyCode::Enter);
            assert_eq!(render_to_string(&a, 80, 40), page);
            assert!(a.state.advice_snoozed.is_empty() && !a.state.advice_acting);
            a.handle_key(key('a'));
            assert_eq!(a.state.ask, None);
            a.state.toast = None;
        }
    }

    /// The page from the engine (`cctop query`) and from what `cctop run`
    /// keeps of it is one page.
    #[test]
    fn the_two_ways_to_the_page_agree() {
        use crate::advisor_page::{page, tests_support::sessions, Tips};
        let mut with_tips = 0;
        for (name, s) in sessions() {
            let mut a = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
            a.state = s;
            a.evaluate_alerts();
            let of_state = page(&a.state, &Tips::of_state(&a.state));
            let of_engine = page(&a.state, &Tips::of_engine(&a.advisor));
            assert_eq!(of_state, of_engine, "{name}");
            with_tips += usize::from(of_state.tip.is_some());
        }
        assert!(with_tips >= 20, "{with_tips}");
    }

    /// The Files panel opens on its page; `e` lists every file, `Esc` comes
    /// back a step at a time (#91).
    #[test]
    fn e_opens_every_file_and_esc_comes_back() {
        use crate::files_page::tests_support::{drawing, session, touch};
        let mut a = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        a.state = drawing();
        a.state.open = Some(5);
        let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        a.handle_key(key('7'));
        let page = render_to_string(&a, 80, 40);
        assert!(page.contains("Read most often"), "{page}");
        assert!(
            page.contains("e every file") && !page.contains("R×"),
            "{page}"
        );
        // The panel's question is the page's prompt.
        a.handle_key(key('a'));
        let (_, asked) = a.state.ask.take().unwrap();
        assert!(
            asked.starts_with("You already have src/state.rs"),
            "{asked}"
        );
        a.handle_key(key('e'));
        let every = render_to_string(&a, 80, 40);
        assert!(
            every.contains("R×6") && every.contains("Esc files"),
            "{every}"
        );
        a.handle_key(esc);
        assert_eq!(render_to_string(&a, 80, 40), page);
        // Another panel and back: the page again.
        for k in ['e', '5', '7'] {
            a.handle_key(key(k));
        }
        assert_eq!(render_to_string(&a, 80, 40), page);
        a.handle_key(esc);
        assert_eq!(a.state.open, None);

        a.state = session(1, |s, t| {
            for i in 0..200 {
                touch(s, t, "Read", &format!("src/file{i:03}.rs"), 1);
            }
        });
        a.state.files_sort = crate::ui::state::FileSort::Name;
        a.state.open = Some(7);
        a.handle_key(key('e'));
        assert!(!render_to_string(&a, 80, 20).contains("file199"));
        for _ in 0..250 {
            a.handle_key(key('j'));
        }
        let end = render_to_string(&a, 80, 20);
        assert!(end.contains("file199.rs"), "{end}");
        // From the end back at once, and a taller screen shows its rows.
        a.handle_key(key('k'));
        assert!(!render_to_string(&a, 80, 20).contains("file199"));
        assert!(render_to_string(&a, 80, 220).contains("file000"));
    }
}
