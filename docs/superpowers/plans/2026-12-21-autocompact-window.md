# Auto-compact Where Claude Code Compacts: Implementation Plan (issue #95)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** cctop expects auto-compact where Claude Code compacts. On a current 1M model on Claude Code 2.1.334 or later that is about 367k (the `auto` window of 400K), not 967k. A window the person set is read from every source cctop can see, in Claude Code's order. The default is marked `≈`, and a session that runs past it without compacting falls back to 1M.

**Architecture:** One resolution, read by every surface. `AutocompactConfig` keeps the raw sources (environment, `--autocompact`, the settings files' `modelSettings` and `autoCompactWindow`). `AutocompactConfig::window_for(model, model_window, version)` turns them into an `AutoWindow { window, source }`. `State::auto_window()` adds the fallback for a session that ran past the default. `bands()` and `State::context()` take the threshold from it. `ContextView` carries a `threshold_source`, and the dashboard, coach, overview and TUI panel put `≈` in front of the figure when that source is an estimate. Above every default stays the threshold learned from a compaction; below it, and above everything else, the figure Claude Code itself wrote into the pane's breakdown spool.

**Tech Stack:** Rust (MSRV 1.85), serde_json, regex (already a dependency). Python 3 for the harness. No new dependency. No change under `plugin/`.

**Spec:** issue #95 (rules for every ticket: #66). Claude Code's model page, https://code.claude.com/docs/en/model-config, sections "Set the auto-compact window", "Default auto-compact thresholds", "Compaction near 400K on a 1M model", "Sessions that run past 400K by default" (read 2026-12-21). Settings reference, `modelSettings` entry.

## Global Constraints

- Branch `fluid-0.12.0`, base 4035f87. Local commits only: no push, no PR, nothing posted.
- Never start Claude Code with a login or a model call. The harness (`scripts/pane_e2e.py`) is the way to run it, at most two Claude Codes at once. Remove your own temporary folders.
- Tests never read or write the real `~/.claude`, `~/.cctop` or `~/.config/cctop`. Every test that needs a configuration builds an `AutocompactConfig` with `from_sources`; nothing calls `load_autocompact` in a test.
- Fixture transcripts are never edited. A test that needs a newer Claude Code writes a temporary copy with its `"version"` values replaced (helper in Task 4) and deletes it.
- No local paths, session ids or email in commits. Each commit builds and passes `make check`. Subjects as in the repo (`Context: …`, `Pane check: …`, `Docs: …`) with `(#95)`.
- Generated files are regenerated, never hand-edited. No version bump: that is the 0.12.0 release commit's.

## What the documentation says (and what cctop does with it)

| Fact | Source | Where it goes |
|---|---|---|
| `auto` is 400K on current native-1M models: Fable models, Sonnet 5 and later, Haiku 5.5, Opus 4.7 and later. "On `auto` at 400K, compaction runs at about 367K." | model page | `autocompact::AUTO_WINDOW`, `AUTO_400K_FAMILIES` |
| Before v2.1.334 the window is 1M. | model page, "Sessions that run past 400K" | `AUTO_400K_SINCE = 2.1.334` |
| A configured 1M compacts "at about 967K". 400K − 20,000 reserve − 13,000 buffer = 367,000; the debug log shows `effectiveWindow=380000` for it. | model page, #94 plan | the reserve comes off every window, configured or not |
| Order: `CLAUDE_CODE_AUTO_COMPACT_WINDOW` over `--autocompact` over the settings. In one settings file `modelSettings.<model>.autoCompactWindow` beats the top-level `autoCompactWindow`. Across files the highest-precedence file that sets either decides. | model page, settings reference | `AutocompactConfig::window_for` |
| `/autocompact <size>` saves to `modelSettings` under the model's canonical id (`claude-opus-5-5`); dated, `[1m]` and provider ids match the same entry. Before 2.1.288 it saved the top-level key. | settings reference | `MODEL_SETTINGS_SINCE = 2.1.288`; key matched with `cost::covers` |
| Command and flag: a plain count, `k`/`M` suffix, or a bare 100–1000 meaning thousands; at least 100K. Settings: a number ≥ 100000 or `"auto"`. | model page, settings reference | `parse_size`, `settings_size` |
| The variable: a number of tokens (`200` is 200 tokens); `k`/`M` from 2.1.304. Below 100K it "treats it as the 100k minimum"; anything else "ignores it" and the next source applies. | model page, warnings table | `parse_env_window`, `ENV_SUFFIX_SINCE = 2.1.304`, `MIN_WINDOW` |
| "Whichever way you set the window, Claude Code caps it at the model's context window." | model page | `min(window, model_window)` |
| Runs past 400K: more than ~180K of system prompt, tools and instructions ("raised for that conversation"); a session resumed past 400K ("1M until the conversation compacts"); scheduled tasks and self-hosted sessions (1M). | model page | the fallback in `State::auto_window` |
| Not visible to cctop: managed settings, the window saved to a claude.ai account (cloud sessions), Anthropic's experiments, the raised size itself. | — | said in the registry caveat; the default stays `≈` |

**Evidence already in the fixtures.** Fixture T (Sonnet 5.5, 2.1.325) auto-compacted at 375,502 (`"precomputed":true`), fixture B (2.1.270) at 567,672: windows below 1M existed before 2.1.334, by experiment or account. Both are learned thresholds and keep winning over any default. No fixture is at 2.1.334 or later, so the default changes no committed fixture's answer (see Task 5 for the one sentence that does change).

## Decisions

1. **The `≈` marks only an estimate:** the 400K `auto` default and the 1M fallback after it. A learned threshold, Claude Code's own figure, a configured window and a plain model-window default (older Claude Code, a 200k model, an unknown id) print bare. This keeps every committed fixture's figures as they are.
2. **"Ran past" needs a later call.** Claude Code compacts before the request that would cross the threshold. A call that saw at least the threshold, followed by another call of the same model with no compaction between them, proves the default did not hold. One call at or past it, with nothing after, means compaction is due now: the threshold stays and the verdict says "past the point where Claude Code compacts on its own".
3. **`"auto"` is a choice, not an absence.** In `modelSettings` or the flag it ends the search with the default; a top-level `autoCompactWindow` in the same file or below does not apply. In the variable `"auto"` is not a usable size and is ignored, as Claude Code ignores it.
4. **A value below 100K in a settings file or the flag is ignored** (the documented minimum; what Claude Code does with it is not documented). In the variable it reads as 100K, as documented.
5. **Settings files cctop reads, highest first:** `<session cwd>/.claude/settings.local.json`, `<session cwd>/.claude/settings.json`, `~/.claude/settings.json` (or `$CLAUDE_SETTINGS`). Managed settings are not read. Each file's `env` block is applied lowest first, then the claude process environment, as today.
6. **`--autocompact` comes from the claude process's arguments.** Only the value after that flag is kept; nothing else of the command line is stored (the read-only, no-prose rule: an argument can be a prompt).
7. **When autocompact is off, the window is the model's** (`ModelWindow`): the auto-compact window does not apply.
8. **Precompute arms at 80 % of the auto-compact window**, not of the model's window. 80 % of 1M (800k) never arms before a 367k compaction; T's compaction at 375k was precomputed. On every fixture the two windows are the same, so nothing there moves. Not verifiable from the bundle since 2.1.339; say so in the comment.
9. **Claude Code's own figure wins over every source but a learned one** (Task 6): the pane's breakdown spool carries `autoCompactThreshold`, "the token count at which auto-compaction runs", which already includes managed settings, the account and a raised window. It counts only when it was written after the last compaction and while the session ran the current model.
10. **"Plenty of room: N free" becomes "N before Claude Code compacts on its own"** when the threshold sits below the window's own (`autocompact::threshold(window)`) and autocompact is on. At 367k the old text says 633k free shortly before a compaction. With the threshold at the end of the window "free" is still right, so fixtures E and S keep their sentence. Fixtures B (567k learned), C (171k inferred) and T (375k learned) say today "857k / 939k / 865k free" over a threshold far below that; their overview sentence changes on purpose, and with it their pins, snapshots and pane fixtures (Task 5, step 6).
11. **No new key in `cctop query summary`.** The threshold is already in `dashboard`, `coach` and `overview` answers; a new key would move all 150 pins of `tests/query_compat.pins`. `turns_until_compaction` keeps `estimate: !threshold_learned`.

## Not in this ticket

Report these as open; do not fix them here.

- A **manual** `/compact` is learned as a threshold too (`view`: `compactions.map(before).max()`, and the PreCompact hook). Fixture C's 171k may be one. A learned value wins over everything, so a manual compaction at 150k makes cctop expect 150k. Filter by `trigger == "auto"` in its own ticket (it changes fixture C's answers).
- `CLAUDE_CODE_DISABLE_1M_CONTEXT=1` makes a native-1M model a 200K one. Not in `procenv::KEYS`, not read.
- The raised window (> ~180K prefix) is not predicted from the prefix; only the fallback after the fact covers it.
- A `/context` capture in the transcript (`Auto-compact window:`, `Autocompact buffer:`) could give the threshold as window − buffer without the pane. Its parser's comment calls the window "effective", which nobody re-checked; left out.
- `default_window` gives Opus 4.6 and Sonnet 4.6 a 1M window without `[1m]` (pre-existing).
- `ps eww` shows the environment the process started with, not what Claude Code put into `process.env` from the settings' `env` blocks; the order "process environment over settings env" is cctop's, not verified.

## Files

| File | Change |
|---|---|
| `src/harness_facts.rs` | `autocompact::{AUTO_WINDOW, AUTO_400K_SINCE, MODEL_SETTINGS_SINCE, ENV_SUFFIX_SINCE, MIN_WINDOW, AUTO_400K_FAMILIES, auto_is_400k, auto_window}` |
| `src/metrics/context.rs` | `Size`, `parse_size`, `parse_env_window`, `WindowSource`, `ThresholdSource`, `AutoWindow`, `SettingsWindows`; `AutocompactConfig` reshaped; `window_for`; `bands(window, auto, cfg)`; `ran_past`; `ContextView::{threshold_source, threshold_estimate, threshold_mark}` |
| `src/metrics/cost.rs` | `covers` becomes `pub(crate)` |
| `src/metrics/usage.rs` | `Aggregate::latest_version` |
| `src/procenv.rs` | `flag_value`, `flag_of` |
| `src/ui/state.rs` | `model_window`, `claude_version`, `auto_window`, `reported_threshold`; `bands`, `context`, `load_autocompact` |
| `src/transcript/local_command.rs`, `src/context_spool.rs` | `ContextCapture::autocompact_threshold` (the spool stops filling `autocompact_window` with a threshold) |
| `src/dashboard.rs`, `src/coach.rs`, `src/overview.rs`, `src/ui/panels/context.rs` | the `≈` |
| `src/verdict.rs`, `src/copy_docs.rs` | `ContextFacts::{threshold_mark, compacts_early}`, Decision 10 |
| `src/load.rs` | `#[cfg(test)] pub(crate) mod test_support { AtVersion }` |
| `src/metrics/registry.rs` → `docs/metrics.md`, `README.md`, `site/` | formula and caveats of `turns_until_compaction`, `context_band` |
| `docs/verdicts.md` | regenerated (new example row) |
| `scripts/pane_e2e.py` | `Pane(settings=, args=, pane=)`, `Pane.command`, subcommand `autocompact` |
| `docs/verification/pane.md` | item 61 (logged-in comparison), `Result: pending` |
| `CLAUDE.md` | release checklist step 4 names `AUTO_400K_FAMILIES` |
| snapshots, `tests/pane/fixtures/overview-b.json` (and whichever the regeneration touches), `tests/query_compat.pins` | Task 5 step 6 only: B, C, T's context sentence |

## Interfaces

```rust
// src/harness_facts.rs, inside `pub mod autocompact` (add `use super::Version;`)
pub const AUTO_WINDOW: u64 = 400_000;
pub const AUTO_400K_SINCE: Version = Version(2, 1, 334);
pub const MODEL_SETTINGS_SINCE: Version = Version(2, 1, 288);
pub const ENV_SUFFIX_SINCE: Version = Version(2, 1, 304);
pub const MIN_WINDOW: u64 = 100_000;
/// Family and first (major, minor) whose models run 1M natively and get `auto` at 400K.
pub const AUTO_400K_FAMILIES: &[(&str, (u32, u32))] =
    &[("fable", (0, 0)), ("sonnet", (5, 0)), ("haiku", (5, 5)), ("opus", (4, 7))];
pub fn auto_is_400k(model: &str) -> bool;
/// `auto` for this model on this Claude Code: min(400K, model window) when it applies, else the model's window.
pub fn auto_window(model: Option<&str>, model_window: u64, version: Option<&str>) -> u64;

// src/metrics/context.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size { Tokens(u64), Auto }
pub fn parse_size(raw: &str) -> Option<Size>;                                  // flag, /autocompact
pub fn parse_env_window(raw: &str, version: Option<&str>) -> Option<u64>;      // the variable

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSource { Env, Flag, ModelSettings, Settings }
impl WindowSource { pub fn label(self) -> &'static str }
// "CLAUDE_CODE_AUTO_COMPACT_WINDOW" · "--autocompact" · "modelSettings" · "autoCompactWindow"

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThresholdSource {
    Learned,                    // a compaction in this transcript, or the PreCompact hook
    Reported,                   // Claude Code's autoCompactThreshold, from the pane's spool
    Configured(WindowSource),
    Auto,                       // `auto` = 400K (estimate)
    AutoRaised,                 // `auto`, but the session ran past it: 1M (estimate)
    #[default]
    ModelWindow,                // the model's own window
}
impl ThresholdSource {
    pub fn is_estimate(self) -> bool;          // Auto | AutoRaised
    pub fn label(self) -> &'static str;        // for the TUI panel; "" for ModelWindow
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoWindow { pub window: u64, pub source: ThresholdSource }
impl AutoWindow { pub fn threshold(&self) -> u64 } // autocompact::threshold(self.window)

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsWindows { pub by_model: Vec<(String, Size)>, pub all: Option<Size> }

#[derive(Debug, Clone, PartialEq)]
pub struct AutocompactConfig {
    pub disabled: bool,
    pub env_window: Option<String>,        // raw CLAUDE_CODE_AUTO_COMPACT_WINDOW in force
    pub flag_window: Option<String>,       // raw value after --autocompact
    pub settings: Vec<SettingsWindows>,    // highest precedence first
    pub pct_override: Option<f64>,
    pub source: &'static str,              // "env" | "flag" | "settings" | "default", as the panel prints it
}
impl AutocompactConfig {
    pub fn from_sources(settings: &[&serde_json::Value], env: &BTreeMap<String, String>, flag: Option<&str>) -> AutocompactConfig;
    pub fn window_for(&self, model: Option<&str>, model_window: u64, version: Option<&str>) -> AutoWindow;
}
pub fn bands(window: u64, auto: AutoWindow, cfg: &AutocompactConfig) -> Bands;
pub fn ran_past(agg: &Aggregate, model: Option<&str>, threshold: u64) -> bool;

impl ContextView {
    // new field: pub threshold_source: ThresholdSource
    pub fn threshold_estimate(&self) -> bool;  // self.threshold_source.is_estimate()
    pub fn threshold_mark(&self) -> &'static str; // "≈" or ""
}

// src/procenv.rs
pub fn flag_value(args: &[String], flag: &str) -> Option<String>;   // `--x v` and `--x=v`
pub fn flag_of(pid: u32, flag: &str) -> Option<String>;            // /proc/<pid>/cmdline, else `ps -ww -o args= -p`

// src/ui/state.rs
impl State {
    pub fn model_window(&self) -> u64;                 // status line's window, else default_window(model)
    pub fn claude_version(&self) -> Option<&str>;      // status line's version, else agg.latest_version
    pub fn auto_window(&self) -> AutoWindow;
    pub fn reported_threshold(&self) -> Option<u64>;   // Task 6
}
```

---

## Task 1: The default in `harness_facts`

**Files:** `src/harness_facts.rs`

- [ ] **Step 1: Failing test** in `harness_facts::tests`:

```rust
#[test]
fn auto_is_400k_on_current_1m_models_from_2_1_334() {
    use autocompact::*;
    for m in ["claude-opus-5-5", "claude-opus-4-7", "claude-opus-4-8-20260101", "claude-sonnet-5",
              "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2", "claude-fable-5",
              "us.anthropic.claude-opus-5-5", "claude-opus-5-5[1m]"] {
        assert!(auto_is_400k(m), "{m}");
    }
    for m in ["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5-20251001",
              "claude-3-5-sonnet-20241022", "claude-mythos-5-1", "my-gateway-opus", "claude-opus", ""] {
        assert!(!auto_is_400k(m), "{m}");
    }
    assert_eq!(auto_window(Some("claude-opus-5-5"), 1_000_000, Some("2.1.334")), 400_000);
    assert_eq!(auto_window(Some("claude-opus-5-5"), 1_000_000, Some("2.1.353")), 400_000);
    assert_eq!(auto_window(Some("claude-opus-5-5"), 1_000_000, Some("2.1.333")), 1_000_000);
    assert_eq!(auto_window(Some("claude-opus-5-5"), 1_000_000, None), 1_000_000, "unknown version = older");
    assert_eq!(auto_window(Some("claude-haiku-4-5-20251001"), 200_000, Some("2.1.353")), 200_000);
    assert_eq!(auto_window(None, 1_000_000, Some("2.1.353")), 1_000_000);
    assert_eq!(threshold(auto_window(Some("claude-opus-5-5"), 1_000_000, Some("2.1.353"))), 367_000);
    assert_eq!(threshold(auto_window(Some("claude-opus-5-5"), 1_000_000, Some("2.1.333"))), 967_000);
    assert_eq!(threshold(auto_window(Some("claude-haiku-4-5-20251001"), 200_000, Some("2.1.353"))), 167_000);
}
```

- [ ] **Step 2:** `cargo test harness_facts::tests::auto_is_400k` — fails to compile.
- [ ] **Step 3: Implement.** `auto_is_400k`: lowercase, cut at the first `[` or `@`, find `claude-`; for each `(family, min)` require `claude-{family}-` right there; read up to two `-`/`.`-separated groups of 1–3 digits (a group of 4 or more digits is a date and ends the version, a non-digit group ends it); `(major, minor or 0) >= min`; no number → false. Mythos is not on the documented list, so it keeps its own window. Doc comment: the model page's list and the date read; the 180K / resume / scheduled-task exceptions live in `State::auto_window`. `auto_window`: `if model.is_some_and(auto_is_400k) && AUTO_400K_SINCE.at_most(version) { AUTO_WINDOW.min(model_window) } else { model_window }`. Update the module comment: `threshold` is of an auto-compact window, which is the model's own only when nothing else applies.
- [ ] **Step 4:** the test passes; `cargo clippy --workspace --all-targets -- -D warnings` clean.
- [ ] **Step 5: Commit** `Context: auto-compact defaults to 400K on current 1M models from Claude Code 2.1.334 (#95)`.

## Task 2: The sources, in Claude Code's order

**Files:** `src/metrics/context.rs`, `src/metrics/cost.rs`, `src/ui/state.rs` (call sites only)

- [ ] **Step 1: Failing tests** in `context.rs`'s `band_tests` (helpers: `fn env(k: &str, v: &str) -> BTreeMap<String, String>`, `const OPUS: Option<&str> = Some("claude-opus-5-5")`, `const NEW: Option<&str> = Some("2.1.353")`, and `fn thr(cfg: &AutocompactConfig) -> u64 { bands(1_000_000, cfg.window_for(OPUS, 1_000_000, NEW), cfg).threshold }`):

```rust
#[test]
fn sizes_parse_as_claude_code_reads_them() {
    assert_eq!(parse_size("400000"), Some(Size::Tokens(400_000)));
    assert_eq!(parse_size("500k"), Some(Size::Tokens(500_000)));
    assert_eq!(parse_size("500K"), Some(Size::Tokens(500_000)));
    assert_eq!(parse_size("1M"), Some(Size::Tokens(1_000_000)));
    assert_eq!(parse_size("1m"), Some(Size::Tokens(1_000_000)));
    assert_eq!(parse_size("200"), Some(Size::Tokens(200_000)), "bare 100–1000 = thousands");
    assert_eq!(parse_size(" auto "), Some(Size::Auto));
    assert_eq!(parse_size("50000"), None, "below the 100K minimum");
    assert_eq!(parse_size("lots"), None);
    assert_eq!(parse_env_window("400000", NEW), Some(400_000));
    assert_eq!(parse_env_window("200", NEW), Some(100_000), "200 tokens: the 100k minimum");
    assert_eq!(parse_env_window("500k", NEW), Some(500_000));
    assert_eq!(parse_env_window("500k", Some("2.1.303")), None, "no suffix before 2.1.304");
    assert_eq!(parse_env_window("auto", NEW), None);
}

#[test]
fn a_configured_window_loses_the_reserve_from_every_source() {
    let user = |v: serde_json::Value| AutocompactConfig::from_sources(&[&v], &BTreeMap::new(), None);
    for (w, want) in [("400000", 367_000), ("1000000", 967_000)] {
        let n: u64 = w.parse().unwrap();
        let cases = [
            ("process env", AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", w), None)),
            ("settings env", user(serde_json::json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": w}}))),
            ("flag", AutocompactConfig::from_sources(&[], &BTreeMap::new(), Some(w))),
            ("modelSettings", user(serde_json::json!({"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": n}}}))),
            ("autoCompactWindow", user(serde_json::json!({"autoCompactWindow": n}))),
        ];
        for (name, cfg) in cases {
            assert_eq!(thr(&cfg), want, "{name} {w}");
            assert!(!cfg.window_for(OPUS, 1_000_000, NEW).source.is_estimate(), "{name}");
        }
    }
    let b = bands(1_000_000, AutocompactConfig::default().window_for(OPUS, 1_000_000, NEW), &AutocompactConfig::default());
    assert_eq!((b.effective_window, b.threshold, b.warn_at, b.precompute_at), (380_000, 367_000, 347_000, 320_000));
    // Capped at the model's window, the reserve off the cap.
    let two_m = AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "2000000"), None);
    assert_eq!(thr(&two_m), 967_000);
    let haiku = Some("claude-haiku-4-5-20251001");
    let cfg = AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"), None);
    assert_eq!(bands(200_000, cfg.window_for(haiku, 200_000, NEW), &cfg).threshold, 167_000);
}

#[test]
fn sources_follow_the_documented_order() {
    let user = serde_json::json!({"autoCompactWindow": 300000,
        "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 500000}}});
    let src = |cfg: &AutocompactConfig| cfg.window_for(OPUS, 1_000_000, NEW);
    // modelSettings over autoCompactWindow in one file
    let c = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), None);
    assert_eq!(src(&c), AutoWindow { window: 500_000, source: ThresholdSource::Configured(WindowSource::ModelSettings) });
    // the entry matches dated and [1m] ids, not another version
    assert_eq!(c.window_for(Some("claude-opus-5-5-20261201"), 1_000_000, NEW).window, 500_000);
    assert_eq!(c.window_for(Some("claude-opus-5"), 1_000_000, NEW).window, 300_000);
    // before 2.1.288 modelSettings is not read
    assert_eq!(c.window_for(OPUS, 1_000_000, Some("2.1.287")).window, 300_000);
    // the flag over the settings, the variable over the flag
    let c = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), Some("600k"));
    assert_eq!(src(&c).source, ThresholdSource::Configured(WindowSource::Flag));
    let c = AutocompactConfig::from_sources(&[&user], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"), Some("600k"));
    assert_eq!(src(&c), AutoWindow { window: 400_000, source: ThresholdSource::Configured(WindowSource::Env) });
    // an unusable variable is ignored: the flag applies
    let c = AutocompactConfig::from_sources(&[&user], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "lots"), Some("600k"));
    assert_eq!(src(&c).window, 600_000);
    // the highest file that sets either decides: a project's top-level beats the user's modelSettings
    let project = serde_json::json!({"autoCompactWindow": 250000});
    let c = AutocompactConfig::from_sources(&[&project, &user], &BTreeMap::new(), None);
    assert_eq!(src(&c), AutoWindow { window: 250_000, source: ThresholdSource::Configured(WindowSource::Settings) });
    // "auto" in modelSettings is the default, not an absence
    let auto = serde_json::json!({"autoCompactWindow": 300000, "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": "auto"}}});
    let c = AutocompactConfig::from_sources(&[&auto], &BTreeMap::new(), None);
    assert_eq!(src(&c), AutoWindow { window: 400_000, source: ThresholdSource::Auto });
    assert_eq!(c.window_for(OPUS, 1_000_000, Some("2.1.333")).source, ThresholdSource::ModelWindow);
    // nothing set
    assert_eq!(src(&AutocompactConfig::default()).source, ThresholdSource::Auto);
    // autocompact off: the model's window
    let off = AutocompactConfig::from_sources(&[], &env("DISABLE_AUTO_COMPACT", "1"), None);
    assert_eq!(src(&off).source, ThresholdSource::ModelWindow);
}
```

  Change the two existing tests to the new signatures: `bands_follow_claude_codes_arithmetic` builds its bands with `cfg.window_for(None, window, None)` (unchanged figures: 980k/967k/947k/997k/800k, 180k/167k). In `overrides_from_settings_and_env` the 400K window now loses the reserve: `effective_window` 380_000 and `threshold` 190_000 (`min(380k × 50 %, 367k)`; the comment says why it moved from 400k/200k). The env-block test passes `&[&settings]`.

- [ ] **Step 2:** `cargo test metrics::context::band_tests` — fails to compile.
- [ ] **Step 3: Implement.**
  - `cost::covers` → `pub(crate)`.
  - `settings_size(v)`: a JSON number ≥ `MIN_WINDOW` → `Tokens`, `"auto"` → `Auto`, else `None`.
  - `from_sources`: for each file (highest first) push `SettingsWindows { by_model: modelSettings.*.autoCompactWindow, all: autoCompactWindow }` and keep `autoCompactEnabled: false`; apply the files' `env` blocks lowest first, then the process environment, through `apply_env`, which now stores `env_window` raw (and `disabled`, `pct_override` as today). `flag` → `flag_window`. `source`: `"env"` if the environment set anything, else `"flag"` if the flag did, else `"settings"`, else `"default"`.
  - `window_for`: `disabled` → `ModelWindow`. Then the variable (`parse_env_window`), the flag (`parse_size`; `Auto` ends with the default), each file in turn (its `by_model` entry whose key `covers` the model id taken from its `claude-` on, only when `MODEL_SETTINGS_SINCE.at_most(version)`; then its `all`); `Auto` anywhere ends with the default. Every `Tokens(w)` → `min(w, model_window)`. The default: `autocompact::auto_window(..)`, with source `Auto` when it returned less than the model's window because of the 400K rule, else `ModelWindow`.
  - `bands(window, auto, cfg)`: `effective = autocompact::effective_window(auto.window)`, the threshold and pct as before, `precompute_at` from `auto.window` (Decision 8), `block_at` from `window`.
  - `ui/state.rs`: `bands()` and `context()` call `bands(self.context().window … )` with `self.autocompact.window_for(self.model(), window, None)` for now (Task 4 replaces it); `load_autocompact` passes `&[&settings]` and `None`.
- [ ] **Step 4:** `cargo test` — all green; snapshots unchanged (`cargo insta` reports nothing new). `make check`.
- [ ] **Step 5: Commit** `Context: the auto-compact window comes from every source cctop can read, in Claude Code's order (#95)`.

## Task 3: `--autocompact` and the project's settings files

**Files:** `src/procenv.rs`, `src/ui/state.rs`

- [ ] **Step 1: Failing test** in `procenv::tests`:

```rust
#[test]
fn only_the_value_after_the_flag_is_kept() {
    let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(flag_value(&a(&["claude", "--autocompact", "500k", "fix", "the", "bug"]), "--autocompact"), Some("500k".into()));
    assert_eq!(flag_value(&a(&["claude", "--autocompact=1M"]), "--autocompact"), Some("1M".into()));
    assert_eq!(flag_value(&a(&["claude", "--resume"]), "--autocompact"), None);
    assert_eq!(flag_value(&a(&["claude", "--autocompact"]), "--autocompact"), None, "no value");
}
```

- [ ] **Step 2:** fails to compile.
- [ ] **Step 3: Implement.** `flag_value` as tested. `flag_of(pid, flag)`: on Linux split `/proc/<pid>/cmdline` at NUL; else `ps -ww -o args= -p <pid>` split at whitespace; then `flag_value`. Doc comment: only that value leaves the function (Decision 6). `State::load_autocompact`: read `<cwd>/.claude/settings.local.json` and `<cwd>/.claude/settings.json` with `install::read_settings` when `session.cwd` is not empty (a missing file reads as `{}`, which sets nothing), then the user file as today; `flag = self.session.pid.and_then(|p| procenv::flag_of(p, "--autocompact"))`; `from_sources(&[&local, &project, &user], &self.claude_env, flag.as_deref())`. No test calls `load_autocompact` (it reads the real home); the pure parts are covered by Tasks 2 and 3.
- [ ] **Step 4:** `cargo test procenv` green; `make check`.
- [ ] **Step 5: Commit** `Context: --autocompact and the project's settings files set the window too (#95)`.

## Task 4: The session: its Claude Code, its model, the fallback, and where the threshold came from

**Files:** `src/metrics/usage.rs`, `src/metrics/context.rs`, `src/ui/state.rs`, `src/load.rs`

- [ ] **Step 1: The fixture helper** (test-only, in `src/load.rs`):

```rust
#[cfg(test)]
pub(crate) mod test_support {
    /// A temporary copy of `fixtures/<name>.jsonl` (and its subagent folder) whose every
    /// `"version":"…"` is `version`; deleted on drop. The committed fixture is never touched.
    pub struct AtVersion { pub dir: std::path::PathBuf, pub path: std::path::PathBuf }
    impl AtVersion { pub fn new(name: &str, version: &str) -> AtVersion }
    impl Drop for AtVersion { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
}
```

  `dir` = `temp_dir()/cctop-ut-at-version-<name>-<pid>-<counter>` (a static `AtomicUsize` counter, tests run in parallel); replace with `regex::Regex::new(r#""version":"[^"]*""#)`; copy `fixtures/<name>/` recursively when it exists. A helper `fn state_at(name, version) -> (AtVersion, State)` uses `crate::load::state_from(&at.path, SessionInfo::from_fixture(&at.path))`.

- [ ] **Step 2: Failing tests.**

  In `context.rs` `tests` (synthetic aggregates; push `CallRecord`s and `CompactionRecord`s directly, as `state.rs`'s `with_calls` does):

```rust
#[test]
fn ran_past_needs_a_later_call_without_a_compaction() {
    let t = 367_000;
    assert!(!ran_past(&calls(&[300_000, 360_000]), Some("m"), t));
    assert!(!ran_past(&calls(&[300_000, 370_000]), Some("m"), t), "at it, nothing after: due now");
    assert!(ran_past(&calls(&[300_000, 370_000, 380_000]), Some("m"), t));
    assert!(ran_past(&calls(&[370_000, 120_000]), Some("m"), t), "a later call of any size proves it");
    // a compaction between them: not past
    assert!(!ran_past(&calls_with_compaction(&[370_000], &[50_000, 60_000]), Some("m"), t));
    // another model's calls do not count
    assert!(!ran_past(&calls_of(&[("other", 370_000), ("other", 380_000)]), Some("m"), t));
}
```

  In `ui/state.rs` tests (each with `test_support::state_at`):

```rust
#[test]
fn the_default_threshold_follows_model_and_claude_code() {
    // Fixture R: Sonnet 5.5, 1M, 148k, no compaction.
    let (_a, s) = state_at("session-r", "2.1.353");
    let v = s.context();
    assert_eq!((v.threshold, v.threshold_source), (367_000, ThresholdSource::Auto));
    assert!(v.threshold_estimate());
    assert_eq!(s.bands().warn_at, 347_000);
    let (_a, s) = state_at("session-r", "2.1.333");
    assert_eq!((s.context().threshold, s.context().threshold_source), (967_000, ThresholdSource::ModelWindow));
    assert!(!s.context().threshold_estimate());
    // A 200k model: default_window gives Haiku 4.5 200k, so 180k − 13k.
    let mut s = State::new(Pricing::default());
    s.agg.model = Some("claude-haiku-4-5-20251001".into());
    s.agg.latest_version = Some("2.1.353".into());
    assert_eq!(s.context().threshold, 167_000);
}

#[test]
fn a_configured_window_applies_to_the_session() {
    let (_a, mut s) = state_at("session-r", "2.1.353");
    s.autocompact = AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "1M"), None);
    assert_eq!(s.context().threshold, 967_000);
    assert!(!s.context().threshold_estimate());
    let user = serde_json::json!({"modelSettings": {"claude-sonnet-5-5": {"autoCompactWindow": 400000}}});
    s.autocompact = AutocompactConfig::from_sources(&[&user], &BTreeMap::new(), None);
    assert_eq!(s.context().threshold_source, ThresholdSource::Configured(WindowSource::ModelSettings));
    assert_eq!(s.context().threshold, 367_000);
}

#[test]
fn a_session_past_the_auto_point_expects_1m() {
    // Fixture W: Fable 5.1, 758k, never compacted: it ran far past 367k.
    let (_a, s) = state_at("session-w", "2.1.353");
    let v = s.context();
    assert_eq!((v.threshold, v.threshold_source), (967_000, ThresholdSource::AutoRaised));
    assert!(v.threshold_estimate());
    // fixture A (Sonnet 5, 396k, no compaction) too
    let (_a, s) = state_at("session-a", "2.1.353");
    assert_eq!(s.context().threshold, 967_000);
}

#[test]
fn a_learned_threshold_wins_over_every_default() {
    // Fixture B auto-compacted at 567,672; T at 375,502.
    for (name, learned) in [("session-b", 567_672), ("session-t", 375_502)] {
        let (_a, mut s) = state_at(name, "2.1.353");
        for cfg in [
            AutocompactConfig::default(),
            AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "400000"), None),
            AutocompactConfig::from_sources(&[], &BTreeMap::new(), Some("1M")),
        ] {
            s.autocompact = cfg;
            let v = s.context();
            assert_eq!((v.threshold, v.threshold_source), (learned, ThresholdSource::Learned), "{name}");
            assert!(!v.threshold_estimate());
        }
    }
}

#[test]
fn the_newest_claude_code_decides_the_default() {
    // Fixture B's lines run 2.1.251 → 2.1.270: the first is kept as `version`, the last as `latest_version`.
    let s = crate::load::state_from(&fixture("session-b"), SessionInfo::from_fixture(&fixture("session-b")));
    assert_eq!(s.agg.version.as_deref(), Some("2.1.251"));
    assert_eq!(s.agg.latest_version.as_deref(), Some("2.1.270"));
    // the status line's version wins
    let mut s = State::new(Pricing::default());
    s.agg.latest_version = Some("2.1.330".into());
    s.status_facts.version = Some("2.1.353".into());
    assert_eq!(s.claude_version(), Some("2.1.353"));
}
```

  (Use the exact field and helper names the module already has; `fixture()` is whatever the module uses for `fixtures/<name>.jsonl`.)

- [ ] **Step 3:** `cargo test state::tests::the_default` etc. — fail.
- [ ] **Step 4: Implement.**
  - `Aggregate::latest_version: Option<String>`, set in `push` whenever a line carries a version that differs from it (no allocation when equal).
  - `ContextView::threshold_source` (`view` sets `Learned` when observed, else `ModelWindow`), `threshold_estimate`, `threshold_mark`.
  - `ran_past`: the last compaction's time (`cost::parse_ts_ms` of `at`) or, without one, its turn; skip calls at or before it (by time when both are known, else `turn <= compaction.turn`) and calls of another model; return true at the first call that follows one with `context() >= threshold`.
  - `State::model_window` = `context_window_exact.unwrap_or_else(|| default_window(self.model()))`. `claude_version` as tested. `auto_window`: `window_for(model, model_window, claude_version)`; when its source is `Auto` and `ran_past(&self.agg, self.model(), bands(model_window, aw, &self.autocompact).threshold)`, return `AutoWindow { window: model_window, source: AutoRaised }`. Doc comment names the documented cases this covers (resumed past 400K, > ~180K prefix, scheduled tasks and self-hosted sessions).
  - `bands()` = `bands(self.model_window(), self.auto_window(), &self.autocompact)`; `context()`: when not learned, `threshold` from those bands and `threshold_source = aw.source`. Neither calls the other (no recursion: both start from `model_window`).
- [ ] **Step 5:** `cargo test` green, no snapshot moves (every fixture predates 2.1.334); `cargo test --test query_compat` green with the pins untouched. `make check`.
- [ ] **Step 6: Commit** `Context: the threshold follows the session's Claude Code and model, and falls back to 1M once it ran past 400K (#95)`.

## Task 5: One figure on every surface, `≈` when it is the default

**Files:** `src/dashboard.rs`, `src/coach.rs`, `src/overview.rs`, `src/ui/panels/context.rs`, `src/verdict.rs`, `src/copy_docs.rs`, generated files

Consumers of the threshold, checked at 367k (this is the ticket's audit; only the marked rows change):

| Consumer | At 367k | Change |
|---|---|---|
| `dashboard.rs` body `context` row 1: `autocompact 967k   N left` | right figure, no mark | **`≈` on both figures** |
| `dashboard.rs` cell 1: `N left` | as above | **`≈`** |
| `coach.rs` context light line `threshold N · N left · prefix …` | as above | **`≈`** |
| `overview.rs` context chart threshold `auto-compact` (drawn as `name y` by `overview_view.rs` and `overview-charts.tsx`) | right line, no mark | **name `auto-compact ≈`** → `auto-compact ≈ 367k` |
| `ui/panels/context.rs` footer: Claude Code's `N% until auto-compact`, `(env override)` | right (bands) | **adds `  autocompact ≈367k (auto, estimate)`** when the source is not `ModelWindow` |
| `verdict.rs` Good without a forecast: `Plenty of room: N free` | **wrong** (633k free before a 367k compaction) | **Decision 10** |
| `verdict.rs` Act `past the point where Claude Code compacts on its own`; Watch/Act `inside the last 20k` | right; the fallback stops "past" from sticking | none |
| `verdict.rs` `CTX_HEADROOM` act at 20k left, `CTX_SIZE` watch at 300k | watch 300k–347k, act from 347k: sensible | none |
| `coach.rs::context_light` Watch ≥ 150k, Act ≥ warn band or ≥ 300k at a clean stop | sensible | none |
| `advisor/rules/token.rs` (`big`: ≥ 300k on ≥ 900k or in the warn band), `alerts.rs` warn band | follow `bands()` | none |
| `advisor/rules/events.rs` A06 | fires only after a compaction (learned) | none |
| `ask.rs`, `query.rs` `turns_until_compaction` | follow `context()`; estimate flag unchanged | none |
| `Bands::precompute_armed` | 800k never arms before 367k | Decision 8 (Task 2) |

- [ ] **Step 1: Failing test** (a new `#[cfg(test)] mod autocompact_surfaces` in `src/query.rs`, which reaches every surface):

```rust
#[test]
fn the_surfaces_show_one_threshold_marked_as_an_estimate() {
    let (_a, s) = crate::load::test_support::state_at("session-r", "2.1.353");
    let row1 = |d: &Value| -> String { /* the body with id "context": rows[0], its segments' "text" joined */ };
    let dash = answer(&s, "dashboard", 30).unwrap();
    assert!(row1(&dash).contains("autocompact ≈367k   ≈219k left"), "{}", row1(&dash));
    let coach = answer(&s, "coach", 30).unwrap();
    // lights[id=context].lines[1]
    assert!(context_light_line(&coach).starts_with("threshold ≈367k · ≈219k left · "));
    let ov = answer(&s, "overview", 30).unwrap();
    let t = &chart(&ov, "context")["spec"]["thresholds"][0];
    assert_eq!((t["name"].as_str(), t["y"].as_f64()), (Some("auto-compact ≈"), Some(367_000.0)));
    // The TUI draws the same body.
    let mut app = crate::app::App::new(crate::ui::panels::all(), Box::new(|l, s: &mut State| s.apply(l)));
    crate::attach::attach_headless(&mut app, &_a.path, SessionInfo::from_fixture(&_a.path));
    app.state.console_body = Some(/* index of the "context" body */);
    let screen = crate::app::render_to_string(&app, 120, 40);
    assert!(screen.contains("autocompact ≈367k"), "{screen}");
    // The same fixture as committed (2.1.310): the model's own window, no mark.
    let s = crate::load::state_from(&fixture("session-r"), SessionInfo::from_fixture(&fixture("session-r")));
    let r = row1(&answer(&s, "dashboard", 30).unwrap());
    assert!(r.contains("autocompact 967k   ") && !r.contains('≈'), "{r}");
    let ov = answer(&s, "overview", 30).unwrap();
    assert_eq!(chart(&ov, "context")["spec"]["thresholds"][0]["name"].as_str(), Some("auto-compact"));
}
```

  In `verdict.rs` tests:

```rust
#[test]
fn room_is_counted_to_an_early_threshold() {
    let mut f = ctx();
    f.size = 148_000; f.threshold = 367_000; f.turns_left = None; f.light = Level::Good;
    f.mcp_tokens = None; f.messages_share = None; f.threshold_mark = "≈"; f.compacts_early = true;
    assert_eq!(context_from(&f).text, "Plenty of room: ≈219k before Claude Code compacts on its own.");
    f.compacts_early = false; f.threshold_mark = ""; f.threshold = 967_000;
    assert_eq!(context_from(&f).text, "Plenty of room: 852k free.");
}
```

- [ ] **Step 2:** both fail.
- [ ] **Step 3: Implement.** The surfaces as in the table, each with `v.threshold_mark()`. `ContextFacts` gains `threshold_mark: &'static str` and `compacts_early: bool` (`v.threshold < autocompact::threshold(v.window) && !state.bands().disabled`); the struct literals in `verdict.rs` and `copy_docs.rs` get `threshold_mark: ""`, `compacts_early: false`; `copy_docs::examples` gains the row `"plenty of room, compacts early (auto 400K)"` with `threshold: 367_000, threshold_mark: "≈", compacts_early: true, size 148_000`. The panel's span reads `ThresholdSource::label()`: `Learned` "learned", `Reported` "per Claude Code", `Configured(s)` `s.label()`, `Auto` "auto, estimate", `AutoRaised` "ran past 400k, estimate".
- [ ] **Step 4:** `cargo test` — the two new tests pass. Expected and accepted failures, nothing else: the context sentence of fixtures B, C and T (Decision 10) in the overview snapshots, query snapshots and `query_compat` pins.
- [ ] **Step 5:** regenerate and read every diff:
  `cctop verdicts --md > docs/verdicts.md` (one new row); `INSTA_UPDATE=always cargo test` then strip `assertion_line:` and delete `*.snap.new`; `scripts/pane-fixtures.sh`, `scripts/pane-fixtures.sh fixtures/session-b.jsonl b`, `scripts/pane-fixtures.sh fixtures/session-d.jsonl d`; `CCTOP_PINS_UPDATE=1 cargo test --test query_compat`. **Every** changed line must be B's, C's or T's `Plenty of room: …k free.` → `Plenty of room: …k before Claude Code compacts on its own.` (B: 425k, C: 111k, T: 240k; read the exact figures from the diff). Any other difference stops the task: report it. The pins' diff names only `overview` (and `dashboard` if it carries the verdict) of those three fixtures.
- [ ] **Step 6:** `make check && npm test` (pane fixtures changed). Commit in two:
  1. `Context: the threshold is marked ≈ wherever it is Claude Code's default (#95)` (surfaces, the TUI panel, test).
  2. `Overview: room is counted to the threshold when Claude Code compacts before the window is full (#95)` (verdict, copy docs, regenerated snapshots, pane fixtures, pins). Body: the pins move on purpose; an installed 0.13.0 plugin draws the new sentence verbatim and nothing else changes for it.

## Task 6: Claude Code's own figure from the pane's spool

**Files:** `src/transcript/local_command.rs`, `src/context_spool.rs`, `src/ui/state.rs`, `src/dashboard.rs` (test literals)

- [ ] **Step 1: Failing tests.** `context_spool::tests`: the spool's `autocompact_threshold` lands in `capture.autocompact_threshold` (`Some(967_000)` for the existing `SPOOL`, `Some(90)` for the float one) and `capture.autocompact_window` stays `None` (today's two asserts on `autocompact_window` move to the new field). `ui/state.rs` tests:

```rust
#[test]
fn claude_codes_own_threshold_wins_over_every_source_but_a_learned_one() {
    let (_a, mut s) = state_at("session-r", "2.1.353");
    let last = s.agg.calls.last().unwrap().at_ms.unwrap();
    let mut sp = spool_at(last + 1, 148_000);
    sp.capture.autocompact_threshold = Some(467_000);
    s.apply_context_spool(sp.clone());
    s.autocompact = AutocompactConfig::from_sources(&[], &env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "1M"), None);
    let v = s.context();
    assert_eq!((v.threshold, v.threshold_source), (467_000, ThresholdSource::Reported));
    assert!(!v.threshold_estimate());
    // before the first call: not anchored, ignored
    let mut early = sp.clone(); early.at_ms = 0;
    s.apply_context_spool(early);
    assert_eq!(s.context().threshold, 967_000);
    // a learned threshold still wins
    let (_b, mut s) = state_at("session-b", "2.1.353");
    let last = s.agg.calls.last().unwrap().at_ms.unwrap();
    s.apply_context_spool(sp_with(last + 1, 467_000));
    assert_eq!(s.context().threshold, 567_672);
}
```

  Plus: a spool anchored to a call of another model than the current one is ignored (two synthetic calls of models `a` then `b`, spool between them).
- [ ] **Step 2:** fail.
- [ ] **Step 3: Implement.** `ContextCapture::autocompact_threshold: Option<u64>` ("Claude Code's own: the token count at which auto-compaction runs"); `context_spool::parse` fills it and leaves `autocompact_window` to `/context`'s text. `State::reported_threshold`: the anchored spool (`anchored_spool`, which already drops one older than the last compaction or before any call), whose anchoring call's model is `self.model()`, its `autocompact_threshold`. `context()`: learned, else reported, else the bands. Fix the `ContextCapture { … }` literals in `dashboard.rs` tests with `..Default::default()` where needed.
- [ ] **Step 4:** `cargo test` green, no snapshot or pin moves (fixtures have no spool). `make check`.
- [ ] **Step 5: Commit** `Context: the threshold Claude Code reports in the pane's breakdown wins over cctop's estimate (#95)`.

## Task 7: Words, docs and the person's check

**Files:** `src/metrics/registry.rs`, `src/harness_facts.rs` (comments), `CLAUDE.md`, `docs/verification/pane.md`, generated docs

- [ ] **Step 1:** `turns_until_compaction` formula and caveat: threshold = the auto-compact window − 20,000 reserve − 13,000: ≈ 367,000 on a current 1M model from Claude Code 2.1.334 (`auto`, 400K), 967,000 before and with a 1M window set, 167,000 on 200k; a learned compaction first, then Claude Code's own figure from the pane, then the window set in `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `--autocompact`, `modelSettings`, `autoCompactWindow`; a session that ran past 400K without compacting falls back to 1M. `est` column: "≈ while the default `auto` window applies; est until a compaction or Claude Code's own figure". `context_band` caveat: the files and processes read (Decision 5, 6) and what cannot be seen (managed settings, a claude.ai account's saved window, experiments, a raised window).
- [ ] **Step 2:** regenerate `cctop metrics --md > docs/metrics.md && cctop metrics --readme README.md`, then `make site`. The freshness tests pass.
- [ ] **Step 3:** `CLAUDE.md` release checklist step 4: "A new model also needs a look at `default_window` (`src/metrics/context.rs`) and `autocompact::AUTO_400K_FAMILIES` (`src/harness_facts.rs`)."
- [ ] **Step 4:** `docs/verification/pane.md` item 61, after item 60:

```
61. **Auto-compact is expected where Claude Code compacts** (#95).
    Setup: a logged-in session on Claude Code 2.1.334 or later, on a current
    1M model (Opus 5.5, Sonnet 5.5, Haiku 5.5 or a Fable model), no
    `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, no `--autocompact`, no saved size
    (`/autocompact` says auto). Open `/cctop-pane`, work one turn.
    Run `/autocompact` and `/context`; note the window and the buffer. Read
    `cctop query coach --session <id>`: the context light's `threshold` line.
    Expected: the threshold is window − buffer (≈367k at 400K) and the pane,
    the TUI (`cctop run`) and the query show the same figure; with the pane's
    breakdown written, without `≈`. Then `/autocompact 1M`, one more turn:
    967k everywhere.
    Claude Code version:
    Result: pending
```

- [ ] **Step 5:** `make check`. Commit `Docs: where cctop expects auto-compact, and the logged-in check that remains (#95)`.

## Task 8: Claude Code's own order, in the harness (no login)

**Files:** `scripts/pane_e2e.py`

- [ ] **Step 1:** `Pane.__init__(…, settings=None, args=(), pane=True)`: `settings` is merged into `config/settings.json` (`{"tui": "fullscreen", **settings}`); `args` are appended to the `claude` line of `run.sh`, each `shlex.quote`d; with `pane=False`, `__enter__` stops after "the plugin" (no `/cctop-pane`, no queries). `Pane.command(text, expect, seconds=30) -> str`: types `text` with `_typed`, sends Enter, waits until the regex `expect` (case-insensitive) is on screen, returns the screen; raises `RuntimeError` with the screen when it never comes.
- [ ] **Step 2:** subcommand `autocompact`: one Claude Code at a time, each with `--model claude-opus-5-5` and `pane=False`, runs `/autocompact` and checks the size on screen:

| Case | env | settings | args | Expected on screen |
|---|---|---|---|---|
| default | — | — | — | printed, not asserted (depends on the account; logged out it said 1m on 2.1.353) |
| autoCompactWindow | — | `{"autoCompactWindow": 300000}` | — | `300k` |
| modelSettings beats it | — | + `{"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 500000}}}` | — | `500k` |
| "auto" beats it | — | `{"autoCompactWindow": 300000, "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": "auto"}}}` | — | not `300k` |
| flag beats settings | — | as row 3 | `--autocompact 600k` | `600k` |
| variable beats flag | `CLAUDE_CODE_AUTO_COMPACT_WINDOW=400000` | as row 3 | `--autocompact 600k` | `400k` |
| variable below minimum | `CLAUDE_CODE_AUTO_COMPACT_WINDOW=200` | — | — | `100k` |

  In the `400k` case also run `/context` and expect the auto-compact window 400k and a 33k buffer (367k). First run each case once by hand with `shot`-style output to read Claude Code's actual wording, then write the regexes around the sizes only. Print `ok`/`FAIL` per case, exit 1 on a failure, remove every temporary folder (also on failure).
- [ ] **Step 3:** run `caffeinate -s -i python3 scripts/pane_e2e.py autocompact` on the installed Claude Code and, with an npm build of 2.1.332 first on PATH, again. A case Claude Code answers differently from the documentation is a finding about the docs, not a reason to change the expectations: report it.
- [ ] **Step 4:** `python3 scripts/pane_e2e.py check` still passes (the defaults are unchanged). Commit `Pane check: Claude Code's own order of auto-compact sources, read without a login (#95)`.

## How each "Done when" line is proven

| Done when | Proof |
|---|---|
| 367,000 by default on a current 1M model from 2.1.334, 967,000 on an older Claude Code, 167,000 on a 200k model | `harness_facts::tests::auto_is_400k_on_current_1m_models_from_2_1_334`; `state::tests::the_default_threshold_follows_model_and_claude_code` (fixture R at 2.1.353 and 2.1.333, a Haiku 4.5 session); `the_newest_claude_code_decides_the_default` |
| A configured 400K gives 367,000 and 1M gives 967,000, from each source cctop can read, in the documented order | `band_tests::a_configured_window_loses_the_reserve_from_every_source` (process env, settings env, flag, modelSettings, autoCompactWindow), `sources_follow_the_documented_order`, `sizes_parse_as_claude_code_reads_them`, `procenv::tests::only_the_value_after_the_flag_is_kept`, `state::tests::a_configured_window_applies_to_the_session`; against the real binary, no login: `scripts/pane_e2e.py autocompact` |
| A session past 367k that has not compacted expects 967,000; a learned threshold still wins over every default | `context::tests::ran_past_needs_a_later_call_without_a_compaction`, `state::tests::a_session_past_the_auto_point_expects_1m` (fixtures W and A at 2.1.353), `state::tests::a_learned_threshold_wins_over_every_default` (B and T, three configurations), `claude_codes_own_threshold_wins_over_every_source_but_a_learned_one` |
| TUI, pane and `cctop query` show the same threshold, `≈` when it is the default | `query::autocompact_surfaces::the_surfaces_show_one_threshold_marked_as_an_estimate` (dashboard, coach and overview answers and the TUI render of fixture R at 2.1.353); the pane draws those answers verbatim (`tests/pane` row-identity on fixture B is unchanged), and the real pane in the e2e points below |
| Compared with a logged-in session | **Stays open by the ticket's own words.** `docs/verification/pane.md` item 61, `Result: pending`; ask the maintainer before anything uses the login. Task 8 compares the arithmetic and the order with the real binary logged out, which is the most that can be done without it |

## E2E points for the real pane (the workflow's `e2e` argument)

Make the copies with `sed -E 's/"version":"[0-9.]+"/"version":"2.1.353"/g' fixtures/session-r.jsonl > "$tmp/session-r.jsonl"` (for W also `cp -R fixtures/session-w "$tmp/"`), open them with `scripts/pane_e2e.py shot <dir> --session "$tmp/session-r.jsonl"`, delete `$tmp` afterwards.

1. Fixture R at 2.1.353: the Overview's context chart reads `auto-compact ≈ 367k`, the Coach view's context line `threshold ≈367k · ≈219k left`; `cctop query coach` and `cctop query dashboard` on the same copy say the same. On the base build: 967k, no `≈`.
2. Fixture W at 2.1.353: `≈967k` (it ran past 400K without compacting), and the verdict does not say "past the point where Claude Code compacts on its own".
3. Fixture B as committed: the threshold `567k`, no `≈`; the Overview's context verdict reads `Plenty of room: 425k before Claude Code compacts on its own.` (base: `857k free`).
4. `python3 scripts/pane_e2e.py autocompact` passes on the installed Claude Code (no login).

## Verification before handing back

Under `caffeinate -s -i`: a release build; side by side `cargo fmt --check`, clippy, `npm run typecheck`, `claude plugin validate --strict ./plugin`; then one after the other `cargo test --workspace`, `npm test`, `python3 scripts/pane_e2e.py check`, `make check-contract`. `git diff 4035f87..HEAD --stat` lists no file under `plugin/`.
