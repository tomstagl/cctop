//! cctop — a btop-style live dashboard for Claude Code internals.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Live dashboard for a running Claude Code session.
#[derive(Parser, Debug)]
#[command(name = "cctop", version, about, propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Attach to a session and show the dashboard (default).
    Run(RunArgs),
    /// Print session metrics as JSON.
    Query(QueryArgs),
    /// Print the metrics registry as Markdown.
    Metrics(MetricsArgs),
    /// The coach's words as a Markdown table for review (docs/coach-copy.md).
    Coach {
        /// Print the table (the only output; the flag is for explicitness).
        #[arg(long)]
        copy_md: bool,
    },
    /// The overview's verdict thresholds and sentences as Markdown
    /// (docs/verdicts.md).
    Verdicts {
        /// Print the tables (the only output; the flag is for explicitness).
        #[arg(long)]
        md: bool,
    },
    /// Install the status-line shim and hooks into ~/.claude/settings.json.
    Install(InstallArgs),
    /// Remove what `install` added.
    Uninstall(InstallArgs),
    /// Hook entry point: record one Claude Code hook event.
    Hook,
    /// Recompute the 7-day baseline cache; started detached by a one-shot
    /// reader that found it stale.
    #[command(hide = true)]
    BaselineRefresh,
    /// Delete old hook spools and clean those of ended sessions; started
    /// detached once a day by `hook` and `run`.
    #[command(hide = true)]
    SpoolSweep,
    /// Status-line entry point: tee the status JSON, then run the original command.
    StatuslineShim {
        /// The original status-line command and its arguments (after `--`).
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        original: Vec<String>,
    },
    /// Open cctop in a right-hand pane of the current multiplexer.
    Split(SplitArgs),
    /// The pane inside Claude Code (function hooks): status and what to fix.
    Pane(PaneArgs),
    /// Serve the query interface as MCP tools over stdio.
    Mcp,
    /// Answer the query verbs for one session over stdin and stdout, sending
    /// only what changed (the pane's engine).
    Serve(ServeArgs),
    /// Print the current Advisor recommendations.
    Advise(AdviseArgs),
    /// Replay transcripts through the coach and count fires per rule.
    CoachReplay {
        /// Transcript files (`.jsonl`); a directory is scanned for them.
        paths: Vec<PathBuf>,
        /// Print JSON instead of the table.
        #[arg(long)]
        json: bool,
    },
    /// The coach measured on its own record: per rule, exposed fires,
    /// acted, snoozed, reflex dismissals, the control arm, the verdict.
    CoachStats {
        /// Only sessions with a fire after this long ago (`4w`, `10d`, `2h`).
        #[arg(long, default_value = "4w")]
        since: String,
        /// Transcripts (or a directory of them) to replay for the
        /// acted-anyway baseline column.
        #[arg(long, value_name = "PATH")]
        replay: Vec<PathBuf>,
        /// Print JSON instead of the table.
        #[arg(long)]
        json: bool,
    },
    /// Write an end-of-session report.
    Report(ReportArgs),
    /// Export ledger and events.
    Export(ExportArgs),
}

#[derive(Args, Debug, Default, Clone)]
struct InstallArgs {
    /// Apply without asking.
    #[arg(long, short = 'y')]
    yes: bool,
    /// Print the telemetry env block for settings.json (never written).
    #[arg(long)]
    otel: bool,
}

#[derive(Args, Debug, Clone)]
struct QueryArgs {
    #[command(subcommand)]
    what: QueryWhat,
    #[command(flatten)]
    attach: Attach,
    /// Feed only the first N transcript lines (a point in time; fixtures).
    #[arg(long, global = true)]
    lines: Option<usize>,
    /// The surface asking (`pane` for the function-hooks pane): stamped on
    /// the coach's fire records when no dashboard runs.
    #[arg(long, global = true, value_parser = ["query", "pane"])]
    surface: Option<String>,
    /// The asker's width: the pane's body columns make the overview and the
    /// coach keep the turns that fit it and carry
    /// each chart on the screen (the Overview page, or a `--body`) drawn as cells at
    /// the size the pane draws it there (`drawn`, `bar_drawn`); `coach --line` fits its line to it (L0 at
    /// ≥ 80, L1 at ≥ 40, L2 below; 80 when not given).
    #[arg(long, global = true, value_parser = clap::value_parser!(u16).range(1..=1024))]
    columns: Option<u16>,
    /// What is open: a detail of the Overview, or the coach. With `--columns`
    /// its charts are drawn instead of the Overview page's.
    #[arg(long, global = true, value_parser = cctop::pane_draw::BODIES)]
    body: Option<String>,
    /// The background the asker's charts sit on: the overview's cells are
    /// drawn in the palette for it.
    #[arg(long, global = true, default_value = "dark", value_parser = ["dark", "light"])]
    palette: String,
}

#[derive(Subcommand, Debug, Clone)]
enum QueryWhat {
    /// Session, context, tokens, cost, limits at a glance.
    Summary,
    /// One row per turn.
    Ledger {
        /// Only the last N turns.
        #[arg(long)]
        last: Option<usize>,
    },
    /// Per-tool statistics and the largest results.
    Tools,
    /// The Tools page: what each turn's tools added, the largest results, what
    /// is still broken.
    ToolsPage,
    /// Files touched.
    Files,
    /// The Files page: read most often, changed most.
    FilesPage,
    /// The Agents page: what each turn's helpers cost, the team, workflow runs,
    /// what runs in the background, servers that need you.
    AgentsPage,
    /// Subagents, MCP servers, background tasks.
    Agents,
    /// The Advisor page: what the best tip saves, its next step, and every tip
    /// with its evidence.
    AdvisorPage,
    /// Ranked Advisor recommendations with explanations.
    Advice,
    /// The Console object: header, six cells, the act line, eight bodies.
    Dashboard,
    /// The overview: per chart a title, figure, verdict, chart spec,
    /// readouts and legend.
    Overview {
        /// Per-turn charts keep this many of the latest turns.
        #[arg(long, default_value_t = cctop::overview::DEFAULT_MAX_TURNS as u64,
              value_parser = clap::value_parser!(u64).range(1..))]
        max_turns: u64,
    },
    /// Several verbs over one load, in one object: `answers` and `errors`.
    Round {
        /// The verbs, comma separated (those that need no argument).
        #[arg(long, value_delimiter = ',', required = true)]
        verbs: Vec<String>,
        /// The overview's per-turn charts keep this many of the latest turns.
        #[arg(long, default_value_t = cctop::overview::DEFAULT_MAX_TURNS as u64,
              value_parser = clap::value_parser!(u64).range(1..))]
        max_turns: u64,
    },
    /// The coach object: state line, four lights, the nudge, next, snoozed, and the page (what each turn cost, one tip, cache and tests).
    Coach {
        /// Print the one-line status form instead of JSON.
        #[arg(long)]
        line: bool,
        /// Snooze this rule for five turns first (queued while the
        /// dashboard runs).
        #[arg(long, value_name = "RULE")]
        snooze: Option<String>,
        /// Snooze this rule for the session first.
        #[arg(long, value_name = "RULE")]
        snooze_session: Option<String>,
    },
    /// What rides on every request.
    Prefix,
    /// What is in the window right now and what put it there.
    Sources,
    /// The sessions this one was derived from and continued in, with the
    /// chain's cost.
    Lineage,
    /// The Events page: when trouble began, what made it good, what is still open.
    EventsPage,
    /// Event log.
    Events {
        /// Only events newer than this (e.g. 10m, 2h).
        #[arg(long)]
        since: Option<String>,
    },
    /// Definition of a metric id (see docs/metrics.md).
    Explain { metric_id: String },
    /// The settings the pane reads from config.toml (`[pane] charts` and `motion`).
    Config,
    /// Medians over your last 7 days of sessions.
    Baseline,
}

#[derive(Args, Debug, Default, Clone)]
struct RunArgs {
    #[command(flatten)]
    attach: Attach,
    #[command(flatten)]
    headless: Headless,
    /// Desktop notifications for three moments: Claude waiting on you (30 s),
    /// the cache countdown while you are asked, a turn that died.
    #[arg(long)]
    notify: bool,
    /// Open this view: dashboard or coach (overrides config).
    #[arg(long, value_parser = ["dashboard", "coach"])]
    view: Option<String>,
    /// Show the coach's nudges: on, off, or auto — alternating by session
    /// within a project / model family / version, the assignment logged in
    /// ~/.cctop/<session>.advisor.json (overrides config).
    #[arg(long, value_parser = ["on", "off", "auto"])]
    coach: Option<String>,
    /// Theme name (bundled or ~/.config/cctop/themes/*.toml).
    #[arg(long)]
    theme: Option<String>,
    /// Render interval cap in milliseconds (100–2000).
    #[arg(long)]
    refresh_ms: Option<u64>,
    /// Host an OTLP/HTTP receiver (loopback only) for Claude Code telemetry;
    /// `otlp = "ADDR"` in config.toml hosts it on every run.
    #[arg(long, value_name = "ADDR", num_args = 0..=1, default_missing_value = cctop::otel::DEFAULT_ADDR)]
    otlp: Option<String>,
    /// With --otlp, write each OTLP/JSON request body to DIR as
    /// `<unix-ms>-<seq>-<path-tail>.json` (for learning what Claude Code
    /// sends): keys, span names, numbers and enum-like values stay; every
    /// other string (prompts, emails, account ids, log bodies) is replaced by
    /// its length. The directory is created private (0700).
    #[arg(long, value_name = "DIR", requires = "otlp")]
    dump_otel: Option<PathBuf>,
}

#[derive(Args, Debug, Default, Clone)]
struct SplitArgs {
    #[command(flatten)]
    attach: Attach,
    /// Width of the new pane as a percentage.
    #[arg(long, default_value = "45", value_parser = clap::value_parser!(u8).range(10..=90))]
    size: u8,
}

#[derive(Args, Debug, Clone)]
struct ServeArgs {
    /// Session id / name / pid, or a path to a fixture `.jsonl`.
    #[arg(long, required = true)]
    session: String,
    /// The surface asking (`pane` for the function-hooks pane).
    #[arg(long, value_parser = ["query", "pane"])]
    surface: Option<String>,
}

#[derive(Args, Debug, Clone)]
struct PaneArgs {
    #[command(subcommand)]
    what: PaneWhat,
}

#[derive(Subcommand, Debug, Clone)]
enum PaneWhat {
    /// Why the pane is or is not docked in this session, one line per prerequisite.
    Status {
        /// The Claude Code session id (default: the one this shell runs in).
        #[arg(long)]
        session: Option<String>,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Debug, Default, Clone)]
struct ReportArgs {
    #[command(flatten)]
    attach: Attach,
    /// Write here instead of ~/.cctop/reports/<date>-<name>.md (`-` for stdout).
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args, Debug, Default, Clone)]
struct ExportArgs {
    #[command(flatten)]
    attach: Attach,
    /// JSON with ledger and events (default).
    #[arg(long)]
    json: bool,
    /// CSV of the ledger (or of the events with --events).
    #[arg(long)]
    csv: bool,
    /// With --csv: export the events instead of the ledger.
    #[arg(long)]
    events: bool,
    /// Write to this file instead of stdout.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args, Debug, Default, Clone)]
struct AdviseArgs {
    #[command(flatten)]
    attach: Attach,
    /// Print JSON instead of a table.
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug, Default, Clone)]
struct MetricsArgs {
    /// Print the full Markdown reference (docs/metrics.md).
    #[arg(long)]
    md: bool,
    /// Rewrite the marked block in this README in place.
    #[arg(long, value_name = "FILE")]
    readme: Option<PathBuf>,
}

/// How to pick the Claude Code session to attach to.
#[derive(Args, Debug, Default, Clone)]
struct Attach {
    /// Session id (or ≥ 8-char prefix), name, pid, or a fixture .jsonl path;
    /// an id no longer running is read from its transcript, ended.
    #[arg(long, global = true)]
    session: Option<String>,
    /// Attach to the newest session running in this directory.
    #[arg(long, global = true)]
    cwd: Option<PathBuf>,
    /// Keep polling until a session appears.
    #[arg(long, global = true)]
    wait: bool,
}

/// Headless rendering options (`run --once`).
#[derive(Args, Debug, Default, Clone)]
struct Headless {
    /// Render one frame and exit (headless; for tests and scripts).
    #[arg(long)]
    once: bool,
    /// With --once: write the frame as plain text to this file (default stdout).
    #[arg(long, value_name = "FILE")]
    render_to: Option<PathBuf>,
    /// With --once: terminal size as WxH (default 60x51).
    #[arg(long, value_name = "WxH")]
    size: Option<String>,
    /// With --once: keys to press before rendering, comma separated (e.g. "Tab,Enter").
    #[arg(long)]
    keys: Option<String>,
    /// With --once: feed only the first N transcript lines (for recordings).
    #[arg(long)]
    lines: Option<usize>,
    /// With --once: emit ANSI colour escapes instead of plain text.
    #[arg(long)]
    ansi: bool,
}

/// Print to stdout without panicking when the reader went away (`| head`).
fn emit(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

fn main() {
    // A closed pipe (`cctop query … | head`) must not be a crash.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Run(RunArgs::default())) {
        Command::Run(args) => run(args),
        Command::Query(q) => query(q),
        Command::Coach { copy_md } => {
            let _ = copy_md;
            let dir = cctop::copy_docs::fixtures_dir();
            if !dir.is_dir() {
                eprintln!(
                    "cctop: coach --copy-md fires the rules on the repository's fixture sessions, and {} is not there; run it from a checkout of the cctop repository built from source",
                    dir.display()
                );
                std::process::exit(1);
            }
            print!("{}", cctop::copy_docs::coach_copy_md());
        }
        Command::Verdicts { md } => {
            let _ = md;
            print!("{}", cctop::copy_docs::verdicts_md());
        }
        Command::Metrics(args) => {
            use cctop::metrics::registry;
            if let Some(path) = args.readme {
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                    eprintln!("cctop: cannot read {}: {e}", path.display());
                    std::process::exit(1);
                });
                match registry::splice_readme(&text) {
                    Some(new) => {
                        if new != text {
                            std::fs::write(&path, new).expect("write readme");
                        }
                        println!("cctop: updated metrics block in {}", path.display());
                    }
                    None => {
                        eprintln!(
                            "cctop: {} has no <!-- metrics:start --> block",
                            path.display()
                        );
                        std::process::exit(1);
                    }
                }
            }
            // `--md` is the default output; the flag exists for explicitness.
            let _ = args.md;
            print!("{}", registry::markdown());
        }
        Command::Install(a) if a.otel => {
            print!("{}", cctop::otel::env_block(cctop::otel::DEFAULT_ADDR));
        }
        Command::Install(a) => {
            let path = cctop::install::settings_path();
            if let Err(e) =
                cctop::install::apply(&path, a.yes, cctop::install::install_transform, "install")
            {
                eprintln!("cctop: {e}");
                std::process::exit(1);
            }
        }
        Command::Uninstall(a) => {
            let path = cctop::install::settings_path();
            if let Err(e) = cctop::install::apply(
                &path,
                a.yes,
                cctop::install::uninstall_transform,
                "uninstall",
            ) {
                eprintln!("cctop: {e}");
                std::process::exit(1);
            }
        }
        Command::Hook => std::process::exit(cctop::hooks::run_hook()),
        Command::BaselineRefresh => {
            if let Some(projects) = cctop::baseline::default_projects_dir() {
                cctop::baseline::refresh(
                    &cctop::status::cctop_dir(),
                    &projects,
                    cctop::app::now_ms(),
                );
            }
        }
        Command::SpoolSweep => cctop::spool_sweep::run(),
        Command::StatuslineShim { original } => {
            let original: Vec<String> = original.into_iter().skip_while(|a| a == "--").collect();
            std::process::exit(cctop::status::run_shim(&original));
        }
        Command::Serve(a) => serve(a),
        Command::Mcp => {
            if let Err(e) = cctop::mcp::run_stdio() {
                eprintln!("cctop mcp: {e}");
                std::process::exit(1);
            }
        }
        Command::Split(sp) => {
            // Resolve first so the pane attaches to exactly this session.
            let (_, info) = match cctop::load::resolve(&target(&sp.attach)) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("cctop: {e}");
                    std::process::exit(cctop::discover::DiscoverError::EXIT_CODE);
                }
            };
            let key = if info.session_id.is_empty() {
                sp.attach.session.clone().unwrap_or_default()
            } else {
                info.session_id
            };
            std::process::exit(cctop::split::run(&key, sp.size));
        }
        Command::Pane(p) => match p.what {
            PaneWhat::Status { session, json } => {
                std::process::exit(cctop::pane::run_status(session.as_deref(), json))
            }
        },
        Command::Advise(a) => advise(a),
        Command::CoachReplay { paths, json } => {
            let r = cctop::replay::replay(&transcript_files(paths));
            if json {
                emit(&format!("{}\n", serde_json::to_string_pretty(&r).unwrap()));
            } else {
                emit(&cctop::replay::table(&r));
            }
        }
        Command::CoachStats {
            since,
            replay,
            json,
        } => {
            let since_ms = match cctop::query::parse_since(&since) {
                Some(ms) => cctop::app::now_ms() - ms,
                None => {
                    eprintln!("cctop: --since takes 4w, 10d, 2h or 30m");
                    std::process::exit(2);
                }
            };
            let sessions = cctop::coach_stats::load(&cctop::status::cctop_dir(), since_ms);
            let replayed =
                (!replay.is_empty()).then(|| cctop::replay::replay(&transcript_files(replay)));
            if json {
                let v = serde_json::json!({
                    "since_ms": since_ms,
                    "sessions": sessions.len(),
                    "rules": cctop::coach_stats::stats(&sessions),
                    "cost": cctop::coach_stats::cost(&sessions),
                    "replay": replayed,
                });
                emit(&format!("{}\n", serde_json::to_string_pretty(&v).unwrap()));
            } else {
                emit(&cctop::coach_stats::table(&sessions, replayed.as_ref()));
            }
        }
        Command::Report(r) => {
            let state = load_state(&r.attach);
            let md = cctop::report::markdown(&state, state.baseline.as_ref());
            match r.out {
                Some(p) if p.as_os_str() == "-" => print!("{md}"),
                out => {
                    let path = out.unwrap_or_else(|| {
                        cctop::report::report_path(&cctop::status::cctop_dir(), &state)
                    });
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    if let Err(e) = std::fs::write(&path, md) {
                        eprintln!("cctop: cannot write {}: {e}", path.display());
                        std::process::exit(1);
                    }
                    println!("cctop: report written to {}", path.display());
                }
            }
        }
        Command::Export(x) => {
            let state = load_state(&x.attach);
            let text = if x.csv {
                cctop::report::export_csv(&state, x.events)
            } else {
                serde_json::to_string_pretty(&cctop::report::export_json(&state)).unwrap()
            };
            match x.out {
                Some(p) => {
                    if let Err(e) = std::fs::write(&p, text) {
                        eprintln!("cctop: cannot write {}: {e}", p.display());
                        std::process::exit(1);
                    }
                    println!("cctop: exported to {}", p.display());
                }
                None => print!("{text}"),
            }
        }
    }
}

/// Transcripts named directly, or found one level under a directory
/// (`~/.claude/projects/<slug>/*.jsonl`); subagent files live deeper and
/// are never replayed.
fn transcript_files(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    fn scan(dir: &std::path::Path, depth: u8, files: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let f = e.path();
            if f.is_dir() && depth > 0 {
                scan(&f, depth - 1, files);
            } else if f.extension().is_some_and(|x| x == "jsonl") {
                files.push(f);
            }
        }
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for p in paths {
        if p.is_dir() {
            scan(&p, 1, &mut files);
        } else {
            files.push(p);
        }
    }
    files.sort();
    files
}

fn run(args: RunArgs) {
    use cctop::app::{self, App};
    use cctop::ui::state::{SessionInfo, State};
    let RunArgs {
        attach,
        headless,
        notify,
        view,
        coach,
        theme,
        refresh_ms,
        otlp,
        dump_otel,
    } = args;
    let (transcript, session_info): (PathBuf, SessionInfo) =
        match cctop::load::resolve(&target(&attach)) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("cctop: {e}");
                std::process::exit(cctop::discover::DiscoverError::EXIT_CODE);
            }
        };
    let mut app = App::new(
        cctop::ui::panels::all(),
        Box::new(|line, state: &mut State| state.apply(line)),
    );
    app.desktop_notify = notify;
    app.state.set_clock(app::now_ms());
    // Preferences and terminal capabilities.
    let mut config = cctop::config::Config::load();
    if let Some(v) = view {
        config.view = v;
    }
    if let Some(c) = coach {
        config.coach = c;
    }
    if let Some(t) = theme {
        config.theme = t;
    }
    if let Some(r) = refresh_ms {
        config.refresh_ms = r;
    }
    if notify {
        config.notify = true;
    }
    app.caps = if headless.once {
        cctop::theme::Caps::full()
    } else {
        cctop::theme::Caps::detect(&|k| std::env::var(k).ok())
    };
    app.user_theme_dir = cctop::theme::config_dir().map(|d| d.join("themes"));
    // Read before apply_config takes the config; the flag is never written
    // back to config.toml.
    let receiver = cctop::otel::receiver(otlp, config.otlp.as_deref());
    app.apply_config(config);
    if let Some(projects) = cctop::baseline::default_projects_dir() {
        app.state.baseline = Some(cctop::baseline::load_or_compute(
            &cctop::status::cctop_dir(),
            &projects,
            app.state.now_ms,
        ));
    }

    if headless.once {
        match headless.lines {
            Some(n) => {
                cctop::attach::attach_headless_prefix(&mut app, &transcript, session_info, n)
            }
            None => cctop::attach::attach_headless(&mut app, &transcript, session_info),
        }
        if let Some(keys) = headless.keys.as_deref() {
            for k in app::parse_keys(keys) {
                app.handle_key(k);
            }
        }
        let (w, h) = headless
            .size
            .as_deref()
            .and_then(app::parse_size)
            .unwrap_or((60, 51));
        let text = if headless.ansi {
            app::render_to_ansi(&app, w, h)
        } else {
            app::render_to_string(&app, w, h)
        };
        match headless.render_to {
            Some(path) => std::fs::write(&path, text).unwrap_or_else(|e| {
                eprintln!("cctop: cannot write {}: {e}", path.display());
                std::process::exit(1);
            }),
            None => emit(&text),
        }
        return;
    }

    app.persist_config = true;
    cctop::spool_sweep::start_daily(&cctop::status::cctop_dir());
    // `~/.cctop/run/<session>.pid` for the TUI's lifetime, so `cctop split`
    // can refuse to open a second dashboard for the same session; the
    // guard removes it on return.
    let _pid_file = std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .and_then(|home| cctop::split::PidFile::write(&home, &session_info.session_id));
    cctop::attach::attach(&mut app, &transcript, session_info, true);
    if let Some(cctop::otel::Receiver { addr, required }) = receiver {
        match cctop::otel::serve(&addr, dump_otel) {
            Ok((store, bound)) => {
                app.state.set_toast(format!("OTLP receiver on {bound}"));
                app.tick_hooks.push(Box::new(move |state: &mut State| {
                    let st = store.lock().unwrap();
                    if let Some(d) = st.sessions.get(&state.session.session_id) {
                        if state.otel.as_ref() != Some(d) {
                            let d = d.clone();
                            drop(st);
                            state.apply_otel(&d);
                            return true;
                        }
                    }
                    false
                }));
            }
            Err(e) if required => {
                eprintln!("cctop: --otlp: {e}");
                std::process::exit(1);
            }
            Err(e) => app.state.set_toast(format!(
                "OTLP receiver off: {addr}: {e} (otlp in config.toml)"
            )),
        }
    }
    if let Err(e) = app::run_tui(app) {
        eprintln!("cctop: {e}");
        std::process::exit(1);
    }
}

fn target(attach: &Attach) -> cctop::load::Target {
    cctop::load::Target {
        session: attach.session.clone(),
        cwd: attach.cwd.clone(),
        wait: attach.wait,
        lines: None,
    }
}

fn load_state(attach: &Attach) -> cctop::ui::State {
    load_state_lines(attach, None)
}

fn load_state_lines(attach: &Attach, lines: Option<usize>) -> cctop::ui::State {
    let mut t = target(attach);
    t.lines = lines;
    match cctop::load::state(&t) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cctop: {e}");
            std::process::exit(cctop::discover::DiscoverError::EXIT_CODE);
        }
    }
}

fn serve(a: ServeArgs) {
    if let Some(s) = &a.surface {
        cctop::advisor::set_reader_surface(s);
    }
    let target = cctop::load::Target {
        session: Some(a.session),
        ..Default::default()
    };
    // A broken stdout is an exit like the others (a write error, one line
    // on stderr), not death by SIGPIPE, which main restores for `query`.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    let stdin = std::io::BufReader::new(std::io::stdin());
    let exit = cctop::serve::run(target, stdin, std::io::stdout().lock());
    eprintln!("cctop serve: {}", exit.reason());
}

fn query(q: QueryArgs) {
    use cctop::query as qy;
    if let Some(s) = &q.surface {
        cctop::advisor::set_reader_surface(s);
    }
    let out = match &q.what {
        QueryWhat::Explain { metric_id } => qy::explain(metric_id),
        QueryWhat::Config => qy::config(&cctop::config::Config::load()),
        QueryWhat::Lineage => qy::lineage(&load_state_lines(&q.attach, q.lines)),
        QueryWhat::Coach { line: true, .. } => {
            let state = load_state_lines(&q.attach, q.lines);
            let columns = q.columns.map_or(80, usize::from);
            emit(&format!("{}\n", qy::coach_line(&state, columns)));
            return;
        }
        what => {
            let mut state = load_state_lines(&q.attach, q.lines);
            qy::take_advice(&mut state);
            let palette = match q.palette.as_str() {
                "light" => cctop::overview::Palette::Light,
                _ => cctop::overview::Palette::Dark,
            };
            let screen = cctop::pane_draw::Screen::of(q.body.as_deref()).unwrap_or_default();
            let mut draw = q
                .columns
                .map(|c| cctop::pane_draw::PaneDraw::new(c, None, 0, palette, screen));
            match what {
                QueryWhat::Round { verbs, max_turns } => {
                    let round = qy::answer_round_drawn(
                        &mut state,
                        verbs,
                        *max_turns as usize,
                        palette,
                        draw.as_mut(),
                    );
                    // Not indented: the pane takes at most 4 MiB from a process.
                    emit(&format!("{round}\n"));
                    return;
                }
                QueryWhat::Summary => qy::summary(&state),
                QueryWhat::Ledger { last } => qy::ledger_json(&state, *last),
                QueryWhat::Tools => qy::tools(&state),
                QueryWhat::ToolsPage => qy::tools_page(&state),
                QueryWhat::Files => qy::files(&state),
                QueryWhat::FilesPage => qy::files_page(&state),
                QueryWhat::AgentsPage => qy::agents_page(&state),
                QueryWhat::Agents => qy::agents(&state),
                QueryWhat::AdvisorPage => qy::advisor_page(&state),
                QueryWhat::Advice => qy::advice(&state),
                QueryWhat::Dashboard => qy::dashboard(&state),
                QueryWhat::Overview { max_turns } => {
                    state.refresh_lineage();
                    qy::overview_drawn(&state, *max_turns as usize, palette, draw.as_mut())
                }
                QueryWhat::Coach {
                    snooze,
                    snooze_session,
                    ..
                } => qy::coach_drawn(
                    &state,
                    snooze
                        .as_deref()
                        .map(|r| (r, false))
                        .or_else(|| snooze_session.as_deref().map(|r| (r, true))),
                    draw.as_mut(),
                ),
                QueryWhat::Prefix => qy::prefix(&state),
                QueryWhat::Sources => qy::sources(&state),
                QueryWhat::Baseline => qy::baseline(state.baseline.as_ref()),
                QueryWhat::EventsPage => qy::events_page(&state),
                QueryWhat::Events { since } => {
                    let since_ms = match since.as_deref() {
                        Some(s) => match qy::parse_since(s) {
                            Some(ms) => Some(ms),
                            None => {
                                eprintln!("cctop: --since expects e.g. 10m, 2h, 90s");
                                std::process::exit(1);
                            }
                        },
                        None => None,
                    };
                    qy::events(&state, since_ms)
                }
                QueryWhat::Explain { .. } | QueryWhat::Config | QueryWhat::Lineage => {
                    unreachable!()
                }
            }
        }
    };
    emit(&format!(
        "{}\n",
        serde_json::to_string_pretty(&out).unwrap()
    ));
}

fn advise(a: AdviseArgs) {
    let state = load_state(&a.attach);
    let engine = cctop::advisor::Engine::for_state(&state);
    if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&cctop::query::advice_of(&engine)).unwrap()
        );
        return;
    }
    if engine.current.is_empty() {
        println!("cctop advise: no recommendation — the session looks efficient");
        if !engine.suppressed.is_empty() {
            for (rule, why) in &engine.suppressed {
                println!("   held back: {rule} ({why})");
            }
        }
        return;
    }
    for (i, x) in engine.current.iter().enumerate() {
        let slot = if i == 0 && engine.occupant.is_some() {
            " ← slot"
        } else {
            ""
        };
        println!(
            "{}. [{} {}] {}{slot}",
            i + 1,
            x.urgency.label(),
            x.rule,
            x.headline
        );
        println!("   evidence: {}", x.evidence);
        println!("   action:   {}", x.action);
        if !x.action_text.is_empty() {
            println!("   {}: {}", x.action_kind.label(), x.action_text);
        }
        if !x.worth.short().is_empty() {
            println!("   saving:   {}", x.worth.short());
        }
        println!("   retires:  on {}", x.retires_on);
    }
    for (rule, why) in &engine.suppressed {
        println!("   held back: {rule} ({why})");
    }
}
