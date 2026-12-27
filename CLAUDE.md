# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

cctop is a read-only, btop-style dashboard for a running Claude Code session. Two deliverables live in one repo:

- **The `cctop` binary** (Rust, ratatui): `src/`. Reads what Claude Code already writes (`~/.claude/sessions`, the transcript `.jsonl`, hook spool, status-line shim, process tree) and shows it as a TUI, prints it as JSON (`cctop query`), or serves it as MCP tools (`cctop mcp`).
- **The Claude Code plugin** (`plugin/`): two skills (`/cctop`, `cctop-insights`) and a function-hooks module (`plugin/hooks/*.ts[x]`) that docks the same dashboard inside Claude Code as a pane. `plugin/` is exactly what the marketplace ships — no `package.json`, tests or build output under it, with one exception: `plugin/hooks/charts.wasm` (+ `charts.wasm.inputs`), the chart renderer built from `crates/cctop-charts` by `make wasm` and committed, because the marketplace ships the plugin without a build step; the TS toolchain lives at the repo root and tests in `tests/pane/`.

## Commands

Rust (this is what CI runs):

```
make check                       # cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo test <name>                # one test / module, e.g. cargo test advisor::rules::outcome
cargo build --release            # target/release/cctop
make check-types                 # d.ts + harness_facts version vs installed `claude` (skips if no claude)
make check-contract              # what CI's `contract` job runs: scripts/test-extract-dts.sh, the §A load check (no model call), the d.ts surface diff, the validator, the pins (needs `zstd` on PATH)
scripts/regen-dts.sh                                    # plugin/.claude/types/claude-code.d.ts, in full, from the installed claude (one model call, logged in)
python3 -I scripts/extract-dts.py "$(command -v claude)" out.d.ts   # the d.ts surface read from the binary, no credentials (what CI diffs)
make bench                       # how the cost of reading a session grows with it (tests/growth.rs, 100 MB made up; CI runs it on Linux)
make wasm                        # plugin/hooks/charts.wasm from crates/cctop-charts (isolated toolchain at ~/.cctop-toolchain if present); tests/wasm_fresh.rs fails when the sources moved
# the isolated toolchain: rustup-init with RUSTUP_HOME=~/.cctop-toolchain/rustup CARGO_HOME=~/.cctop-toolchain/cargo, --no-modify-path, then `rustup target add wasm32-unknown-unknown`; the Makefile finds it, PATH and shell config stay untouched
make check-pane                  # the docked pane end to end: real claude in a private tmux, real plugin and binary, recorded session, no login, no model call; `scripts/pane_e2e.py shot <dir>` saves every view as text and picture; `… coach` checks the Coach page and its presses; `… files` the Files page on a real repository (`scripts/files-session.py`); `… tools` the Tools page on a made-up session (`scripts/tools-session.py`); `… agents`, `… events` and `… advisor` those pages likewise; `… append` a growing session, whose charts and figures must be the answer's after each append, with the engine and polling (`append --motion on`, `quiet --motion on`: with moving charts); `… hover` the pointer over a turn; `… motion` Claude Code's CPU per burst, alone on the machine (at most 60 ms); `… pace` a 5-hour limit that rises over real status lines, and the tip to slow down it must give; `… theme` checks the charts' colours in a dark and a light theme; `… quiet` / `… hidden --seconds 60` count the idle pane's bytes, renders and queries, and the queries under /diff
make check-facts                 # src/harness_facts.rs constants re-read from the installed Claude Code bundle; then bump READ_FROM
```

Pane (TypeScript, Node ≥ 22, no bun):

```
npm run typecheck                                       # tsconfig.json (plugin/, noUncheckedIndexedAccess on, as the validator checks it), tsconfig.oldest.json (plugin/ against the oldest supported contract, tests/contract/) and tsconfig.test.json (tests/pane, flag off)
npm test                                                # tsc -p tsconfig.test.json → node --test '.test-build/tests/pane/**/*.test.js'
node --test .test-build/tests/pane/poller.test.js       # one file, after the tsc step above
CCTOP_WASM_TIMING=1 npm test                             # the per-chart wasm budgets themselves (plain npm test lets three times as much through and prints the times)
claude plugin validate --strict ./plugin
```

Generated artefacts that tests assert are fresh (regenerate, never hand-edit):

```
cctop metrics --md > docs/metrics.md && cctop metrics --readme README.md   # from src/metrics/registry.rs
scripts/pane-fixtures.sh                          # tests/pane/fixtures/<verb>.json from fixtures/session-a.jsonl
scripts/pane-fixtures.sh fixtures/session-b.jsonl b   # the -b and coach-<moment> fixtures — rerun after any change to the coach or dashboard objects
scripts/pane-fixtures.sh fixtures/session-d.jsonl d   # the -d fixtures (fixture D's coach and advice carry nudges) — rerun with -b
INSTA_UPDATE=always cargo test                    # accept insta snapshots (src/snapshots, src/ui/snapshots); then strip `assertion_line:` and delete *.snap.new
CCTOP_PINS_UPDATE=1 cargo test --test query_compat   # tests/query_compat.pins: every verb's JSON as installed plugins read it; only when a verb changes on purpose (it breaks those plugins)
CCTOP_PINS_UPDATE=1 cargo test page_snapshots         # tests/pane/fixtures/page-rows.json, the pages of the TUI's snapshots; and `--test pane_boxes` for pane-boxes.json
make site                                         # site/ from README marked blocks + docs/metrics.md + themes
```

Release checklist (issue #4 — the contract moves between Claude Code releases; every step but 4 is a command above):

1. `claude update`, then `scripts/regen-dts.sh` (the full d.ts, one model call, logged in) — regenerate the d.ts against the latest `claude`; `npm run typecheck` names every call site a changed surface touches.
2. `make check-contract` — the §A headless load check (no model call), the surface diff, the validator, the pins; then `make check-facts` and bump `READ_FROM` in `src/harness_facts.rs` (`make check-types` fails past 5 releases behind). From 2.1.339 the published builds hold bytecode only: the checker then reports the constants as `unread` and exits 1, `READ_FROM` stays at 2.1.337, and `make check-types` only warns for such a build.
3. `TESTED_WITH` in `plugin/hooks/model.ts` to the version of step 1; the plugin manifest version; the "Claude Code versions" table in `plugin/README.md` (the range the release runs on, and a new row when a contract change forced it); `KNOWN_INCOMPATIBLE` in `src/pane.rs` when a pair is known to fail.
4. Compare `pricing.toml` with the price list (https://platform.claude.com/docs/en/about-claude/pricing: "Model pricing" and "Long context pricing"), row by row, also when no model is new: prices change. Correct the table and the list in the test `every_model_has_the_price_lists_prices` (`src/metrics/cost.rs`), and put the day you read it in the table's header. A new model also needs a look at `default_window` (`src/metrics/context.rs`) and `autocompact::AUTO_400K_FAMILIES` (`src/harness_facts.rs`).
5. `make wasm` when `crates/cctop-charts` or `Cargo.lock` moved (tests/wasm_fresh.rs says so), then `make check && npm test`, the install lines and `make site`, then the release commit and the tag on `main`'s tip after the merge.

Useful for poking at behaviour without a live session: `--session` accepts a fixture path (`cctop query dashboard --session fixtures/session-b.jsonl`), `--lines N` feeds only the first N transcript lines (a point in time), and `CCTOP_FAKE_NOW=<epoch ms>` fixes the clock. For a recording, `scripts/replay-session.py fixtures/session-b.jsonl /tmp/replay.jsonl --from 700 --speed 60` appends the fixture on the real clock and `CCTOP_FIXTURE_LIVE=1 cctop run --session /tmp/replay.jsonl` shows it as a live session (fixture B compacts at line 766: ctx 33 % → 19 %). Never run `cctop run` or `claude` interactively in the foreground of a tool call; `claude -p … --max-turns 1` is fine for load checks, and its debug log is `~/.claude/debug/latest`.

## Architecture

**One state, many surfaces.** Every number comes from the same pipeline, so the TUI, `cctop query`, the MCP tools and the pane never disagree:

```
tail.rs (follow .jsonl) → transcript::Line (typed, tolerant; unknown types → Line::Unknown)
   → ui::State::apply (+ apply_hook / apply_status / apply_otel / apply_claude_home from the other collectors)
   → metrics/ (context, usage, cost, limits — derived on read)
   → advisor::Engine (36 rules, one nudge slot)
   → coach.rs / dashboard.rs (the objects every surface draws verbatim)
   → ui/ (ratatui) · query.rs (JSON) · mcp.rs · serve.rs (the pane's engine) · plugin/hooks/views (the pane, via `cctop serve`; `cctop query` when the engine is unavailable)
```

- `load.rs` builds a fully loaded `State` without a UI; `app.rs` owns the interactive loop; `attach.rs` rebuilds every collector when the session changes (the picker, or `/clear` rotating the session id).
- `metrics/registry.rs` declares every metric once (id, unit, formula, sources, caveats, estimate). `docs/metrics.md` and the README block are generated from it and `cctop query` tags values with these ids; a test fails when either is stale.
- `harness_facts.rs` holds Claude Code's constants and the version each transcript field first appeared in, tagged with `READ_FROM`; parsers fall back on older transcripts from it. Bump it when you re-verify against a newer `claude`.
- **The coach** (`advisor/`): rules in `rules/{token,events,outcome}.rs` implement the `Rule` trait (id, urgency class NOW › NEXT › LATER, `evaluate`, `acted`, TTL, cooldown). The engine in `advisor/mod.rs` keeps one nudge in the slot, persists fires/snoozes to `~/.cctop/<session>.advisor.json`, and runs an exposed/control arm. Rules fire only on structural evidence (a tool result, a denial kind, a git operation), never on prompt text. `coach.rs` and `dashboard.rs` cut text at fixed widths so the TUI and the pane show identical characters; `tests/pane` asserts the fixture-B moments row-identical on both sides.
- **The pane** (`plugin/hooks/`): `pane.tsx` registers the hooks and owns module state; `model.ts` is a pure reducer; `poller.ts` holds one `cctop serve --session <id>` open per open pane through `engine.ts` (`$.process.open`, 2.1.337+, cast at the call site in `pane.tsx`; protocol in `docs/serve.md`) and falls back to `cctop query round --verbs … --session <id>` on a timer (one process per verb with a binary that has no `round`) when the engine is unavailable; `views/` are pure renderers over the query JSON. The Overview and Coach pages have a Rust twin each, row for row (`src/ui/overview_page.rs`, `src/ui/coach_page.rs`; their snapshots and `*-rows.json` fixtures pin it: `CCTOP_PINS_UPDATE=1 cargo test page_snapshots`). The Overview's charts come drawn by `cctop` (`src/pane_draw.rs`, the Rust twin of the pane's `pageJobs`, `pictureJobs` and `imagePlan`, pinned by `tests/pane/fixtures/pane-boxes.json`). The Overview page (#79) is built once in `src/overview_page.rs` and drawn by two twins, `src/ui/overview_page.rs` and `views/overview-page.tsx`, compared row for row (`tests/pane/fixtures/page-rows.json`, written by `CCTOP_PINS_UPDATE=1 cargo test page_snapshots`). The Files page (#91, `src/files_page.rs`) has the same two twins, `src/ui/files_page.rs` and `views/files-page.tsx`, text cells only; its pages and rows are `tests/pane/fixtures/files-rows.json` (`CCTOP_PINS_UPDATE=1 cargo test files_page_snapshots`). The Tools page (#89, `src/tools_page.rs`) likewise: `src/ui/tools_page.rs`, `views/tools-page.tsx`, `tools-rows.json` (`CCTOP_PINS_UPDATE=1 cargo test tools_page_snapshots`). Its bars over turns with lines down to at most three notes are a part of their own that knows no page, `src/ui/timeline.rs` and `views/timeline.tsx`; which failures are still open is `src/failures.rs` (metric `open_failures`), and the words for one `src/open_failure.rs`. The Agents page (#90, `src/agents_page.rs`) and the Events page (#92, `src/events_page.rs`) have the same twins (`src/ui/…`, `views/agents-page.tsx`, `views/events-page.tsx`), their rows in `agents-rows.json` and `events-rows.json` (`CCTOP_PINS_UPDATE=1 cargo test agents_page_snapshots`, `… events_page_snapshots`). The Advisor page (#93, `src/advisor_page.rs`) likewise: `src/ui/advisor_page.rs`, `views/advisor-page.tsx`, `advisor-rows.json` (`… advisor_page_snapshots`), its large digits and the Coach's from `src/big.rs`. What a tip saves is `src/worth.rs` (metric `advice_saving`): each rule sets it once and every surface prints it from there, dollars where the model has a price, else tokens; `Saving` in `advisor/mod.rs` only ranks. The drawings are the engine's `pictures` per changed chart, or `query --columns` when polling, of the page or, with `body` / `--body`, of the charts behind one of its numbers; the bundled `charts.wasm` is the fallback for an older binary. The pointer over a turn lights it from props alone: a chart over turns is drawn as one `Raster` a turn, each in a Box of the turn's hover scope (`pictureEl`, `litRow`). Whether a changed chart may ease to its new cells is decided in `plugin/hooks/motion.ts` (off unless asked for, `[pane] motion`); the frames are the engine's, and an ordinary redraw always brings the final cells (#80). The native command is `/cctop-pane` (the engine reserves `/cctop` for the skill). The API contract is `plugin/.claude/types/claude-code.d.ts`, regenerated by `scripts/regen-dts.sh` (it sets `CLAUDE_CODE_TMPDIR`, the variable 2.1.332 reads, and has the model write the full file from the plugin-authoring skill, so it needs a logged-in `claude`) and stamped with the Claude Code version on line 1. CI cannot log in, so it diffs only the surface, read from the binary by `scripts/extract-dts.py` without credentials (`scripts/test-extract-dts.sh` tests the extractor); `TESTED_WITH` in `model.ts` is what the header badge shows. Function hooks are early access and change between releases — read the d.ts before writing against `$`, and regenerate it when `claude` moves.

## Rules that are easy to break

- **Read-only, and no prose.** cctop never modifies Claude Code's files or sends anything on its behalf, and never keeps what the person or the model wrote: collectors take lengths, counts and booleans from free text and drop it (`transcript/`, `history.rs`, `insights.rs` document what is deliberately not parsed). Fixture transcripts are anonymised copies of real sessions — regenerate with `scripts/anonymise-transcript.py` / `compose-fixture.py`, never hand-edit their structure.
- **The plugin validator** (`claude plugin validate --strict`) follows `$` only into top-level `function`s of the same file: keep module state in module-scope `let`s, hand helper modules a facade type (a `Pick` of the `$` nouns, built in `pane.tsx` like `pollerEngine($)`), and spell `$.env.get("NAME")` literally in `pane.tsx`. Never name a local `h` or `Fragment` in a `.tsx` file (JSX compiles to the global `h`). Failures in a `.catch` are `next.error`, not `failure`.
- **Chart colours and shapes.** A chart's colours come from `Theme::DARK` / `Theme::LIGHT` in `crates/cctop-charts/src/theme.rs` only, for cells, pictures, keys and both surfaces (`PALETTES` in `overview-charts.tsx` is a checked copy). Every one is a 12-bit colour (`#RGB` doubled: Claude Code rounds a Raster's); a new one must pass the contrast and 256-entry tests there. Cells use the characters of `GLYPHS` only, and a new mark needs a shape of its own: a chart must read without colour (`a_mark_is_told_apart_without_colour`). Charts follow a dark or a light background, never a theme's accent.
- **The plugin runs on Claude Code 2.1.332 and later.** `npm run typecheck` compiles `plugin/hooks` a second time against `tests/contract/claude-code-2.1.332.d.ts`, a copy of the generated file of that release: anything newer fails there until it is read through a type of our own that marks it optional, with a fallback. Replace the file only when the oldest supported version moves.
- **A value that moves with the clock** reads `State::clock_ms()` (stepped) or `State::minute_ms()` (charts, rates), never `now_ms`, and its field is named in `clock::FIELDS` (`src/clock.rs`); `tests/clock_steps.rs` fails otherwise. An age or countdown printed from it goes through `State::ages()` (whole minutes while the clock moves by the minute); the same test fails on a seconds figure that moves while idle. Alerts are moments, not ages: they read `State::exact_clock_ms()`. Production sets the clock with `State::set_clock`, never by writing `now_ms`.
- **Live-terminal checks are never marked passed by automation.** Anything that needs a person at a real terminal goes in `docs/verification/pane.md` as `Result: pending`.
- Rustfmt reformats whole files, so `make check` can go red from drift in a file you touched lightly; fold it in rather than leave it.
- Commit subjects are descriptive prose (`Coach: …`, `Docs: …`, `Site: …`, `release: vX.Y.Z — …`); ralph runs use `US-0NN: <story title>`. Do not commit `plugin/.claude/types/claude-code-mcp.d.ts`, `node_modules/` or `.test-build/`.

## Where the plans live

`tasks/prd-cctop.md` (v1.1), `tasks/prd-cctop-pane.md`, `tasks/prd-cctop-coach.md` are the contracts; `tasks/plan-cctop-coach.md` §1 records what shipped in which commit; `tasks/handoff-coach-round-2.md` is the current open-items list. `ralph/` is the autonomous-agent loop (`prd.json` stories, `progress.txt` with a `## Codebase Patterns` section worth reading). `docs/claude-code-panels.md`, `docs/socket.md`, `docs/hosts.md` are traced from the Claude Code binary and are the only documentation of those mechanisms.
