# Charts Drawn in the Engine, not in the Plugin: Implementation Plan (issue #77)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The pane stops drawing charts itself when a current `cctop` is there. With `cctop query … --columns N` (poll mode) the overview answer carries every chart drawn as cells at exactly the box the pane draws it in, so cell mode makes no `charts.wasm` call. With `cctop serve` the engine draws cells, or PNGs at the pane's cell size with stronger compression, and sends only the charts whose drawing changed. `charts.wasm` stays as the fallback for an older binary or a size mismatch. The engine can also send up to eight in-between frames for the motion of #80, off until #80 asks for them.

**Architecture:**
- **Rust.** New `src/pane_draw.rs` mirrors the pane's `pictureJobs` and `imagePlan` (`plugin/hooks/views/overview-charts.tsx:313`, `plugin/hooks/charts.ts` `imagePlan`) on top of the TUI's own `layout`/`dims`/`chart_size` (`src/ui/overview_view.rs:101-230`), and draws each box with `Raster::of` (`src/overview.rs:96`) or `render_rgba` + a new `encode_png_small`. `src/overview.rs` gets `Chart.drawn` / `Chart.bar_drawn`, filled only when asked. `src/query.rs` threads an optional `&mut PaneDraw` through `overview`/`answer`/`answer_round`. `src/main.rs` adds a query-level `--columns`. `src/serve.rs` reads `columns`, `cell` and `frames` from the want, moves `drawn` out of the overview answer into a per-key `pictures` delta, and says `draws` in its hello.
- **Pane.** `charts.ts` gets `Drawn`, `PictureJob.native` and `nativePicture`, which `drawPicture` tries before the wasm. `overview-charts.tsx` reads `drawn`/`bar_drawn` and hands them to the jobs. `poller.ts` detects `--columns` in `cctop query --help` and passes it; `engine.ts` adds the new want keys and parses `pictures`, `drawnFor`, `draws`. `model.ts` keeps the engine's pictures, what they were drawn for, and the cell size. `pane.tsx` waits for the engine's pictures instead of calling the wasm, re-reads the overview at every settled width when `--columns` is known, and traces each pass's wasm and native counts.
- **Harness.** `scripts/pane_e2e.py` gets a `redraw` mode that measures the plugin's CPU per full redraw, and `check` fails when a cells layout or an engine layout calls the wasm.

**Tech Stack:** Rust (serde, serde_json, png 0.18, tiny-skia: existing), TypeScript (Node ≥ 22, `node --test`), Python 3 harness. No new dependency (`sha2` is already a dev-dependency of the root crate, `Cargo.toml:45`, and of `crates/cctop-charts`).

**Spec:** issue #77 (Phase 2 of #66, after #76). Rules for every ticket: #66.

## Global Constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `c765ba857b3759948a0249fa33f344e86eb6fc9e`. Local commits only: no push, no PR, no merge, nothing posted to GitHub.
- Never start Claude Code with a login or a model call (no `claude -p`, no `BUN_BE_BUN`). Claude Code runs only through `scripts/pane_e2e.py`, at most two panes at once (`--jobs 2`). Never touch `~/.claude` or `~/.cctop`: tests and spikes set `HOME` (and `CCTOP_HOME` where read) to a temporary folder. Remove every temporary folder you made, including the harness's `cctop-e2e-*` folders (`ls -d "$TMPDIR"/cctop-e2e-*` before and after; delete only the new ones) and the base worktree of Task 0 (`git worktree remove`). Never kill a process you did not start.
- No local paths, session ids or email in commits. Each commit builds and passes `make check`. Commit subjects in prose (`Charts: …`, `Overview: …`, `Query: …`, `Serve: …`, `Pane: …`, `Tests: …`, `Docs: …`, `Harness: …`), each ending with the session's two attribution lines. Never `git stash`: set work aside with a WIP commit.
- Run `make check`, `npm test`, the harness and every timing check one after the other, never side by side, all under `caffeinate -s -i`. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone before blaming a change.
- Rustfmt reformats whole files: fold drift in files you touch into the commit.
- No version change (0.12.0 / plugin 0.14.0 belong to the release commit). `TESTED_WITH` stays.
- The plugin runs on 2.1.332 and later (`npm run typecheck` also compiles against `tests/contract/claude-code-2.1.332.d.ts`). Nothing here needs a new `$` API.
- The validator rules (CLAUDE.md "Rules that are easy to break"): module state in module-scope `let`s in `pane.tsx`, helpers get facades, no local named `h` or `Fragment`.
- `make wasm` after any change under `crates/cctop-charts/src` (`tests/wasm_fresh.rs` fails otherwise); commit `plugin/hooks/charts.wasm` and `charts.wasm.inputs` with it.
- Generated artefacts are regenerated, never hand-edited: `scripts/pane-fixtures.sh` (all four runs listed in CLAUDE.md), the new pins with `CCTOP_PINS_UPDATE=1`. `tests/query_compat.pins` must **not** change: without `--columns` no answer changes.
- Live-terminal checks are never marked passed: item 69 goes into `docs/verification/pane.md` as `Result: pending`.

## What the base does (read for this plan)

- **Where the pane draws.** `refreshCharts` (`plugin/hooks/pane.tsx:543`) reads the cell size (`readCellPixels`, `:612`), builds `pictureJobs(o, columns)` (`overview-charts.tsx:313`) and `imagePlan(jobs, mode, cell)` (`charts.ts`), and for each job whose `pictureKey(job, mode, cell) + ':' + source` moved calls `drawPicture(chartRenderer, job, mode, cell)` (`charts.ts`), which calls the wasm once (PNG via `render_cell_px`, or cells via `render`) and falls back to the query's `fallback_cells` clipped to the box only when the wasm is missing or refuses. Changed pictures are blitted when all are mounted at their size, else one render carries them all (#74).
- **What the query carries.** `cctop query overview` fills `fallback_cells` / `bar_fallback_cells` at `default_size` (`src/overview.rs:117`: 98×8, 46×8, 46×2, 46×≤8, 98×1, 30×1) through `Raster::at_default` (`:108`, `build_with` `:200`). These are rarely the pane's box, so the pane uses the wasm. `Options` (`:163`) has `max_turns`, `chain_usd`, `fallback_cells`.
- **Sizes.** The pane's `layout`, `sectionWidth`, `maxTurnsFor`, `chartSize`, `dims` are line-for-line the TUI's (`src/ui/overview_view.rs:101-230`). Pane-only: the sparkline form below `SPARKLINE = 60` body columns (gutter 0, one row, `cells: true`), the context bar at `min(512, max(1, w))` × 1, the cache countdown at `countdownWidth(note, w) = min(30, max(1, w - width(label + "  ")))` (the TUI's `countdown`, `overview_view.rs:592`, computes the same `room`), and `widest` (`widestCols`: `chartSize(spec, w - GUTTER)` except cache and tool_calls), which only the image plan reads. Keys: `chart-<id>`, `chart-<id>-bar`; order `PICTURE_ORDER` = context, spend, context-bar, cache, tool_calls, cost_per_turn, cache-bar.
- **The image plan.** `imagePlan` charges each job in order `pngBound(widest, rows, cell)` = `raw + ceil(raw / 65535) * 5 + 1111` with `raw = rows * cell.h * (cols * cell.w + 1)` against `2 MiB - 64 KiB`, skipping cells-only jobs and boxes over 255.
- **PNG encoding.** `encode_png_limited` (`crates/cctop-charts/src/lib.rs`) is palette-limited with `Compression::Fast` and `Filter::NoFilter`. The research found the spend PNG larger than its raw RGBA at that level.
- **The wasm.** `render(kind, …, mode 1)` and `render_cell_px` both end in `encode_cells(render_cells(…))` (`wasm.rs:draw_px`), the encoder `Raster::of` uses, so native and wasm cells are identical by construction; `tests/pane/charts-wasm.test.ts:93` proves it for fixture B's charts at their default size only.
- **The engine.** `Answers::round` (`src/serve.rs:267`) runs `query::answer_round` over a kept state and diffs each verb's compact text against what it last sent. `Want` (`:35`) is `{verbs, maxTurns, busy, shown}`; serde ignores unknown keys, so a newer pane's extra keys are harmless to it. A changed want with `shown` answers at once (`control`, `:450`). `Round::to_message` (`:233`) writes `{kind, seq, ms, answers, errors, answered}`.
- **The pane's capability reads.** `readVerbs` (`poller.ts:277`) runs `cctop query --help` once and dispatches `{type: 'verbs', verbs, isRoundSupported}`; `verbArgs` (`:207`) adds `--max-turns` for the overview. `noteRender` (`pane.tsx:339`) asks the overview again after a resize only when `maxTurnsFor` changed.
- **Tracing.** `CCTOP_PANE_TRACE=1` makes `traceSend` (`pane.tsx:781`) log every PNG sent; nothing logs wasm calls.

## Decisions (Proposed; the maintainer may object)

1. **Native cells ride in the overview answer, only when asked.** `cctop query --columns N` (a query-level option, `global = true` like `--surface`) makes the overview carry, per chart, `drawn: {key, cols, rows, cells}` and `bar_drawn` likewise, at the box the pane draws at `N` body columns. Without `--columns` nothing changes (pins, MCP, TUI). `fallback_cells` stays for older plugins.
2. **The pane detects `--columns` from the help it already reads.** `cctop query --help` lists query-level options; `hasColumns(help)` looks for `--columns` there. No extra process, no version parsing (the branch is still 0.11.0). An older binary gets no `--columns` and the wasm draws as before.
3. **Rust mirrors the pane's boxes and image plan.** `pane_draw::boxes` and `pane_draw::plan` are the Rust twins of `pictureJobs` and `imagePlan`. A pin file written by Rust (`tests/pane/fixtures/pane-boxes.json`) is read by a node test that compares both sides for every fixture, width and cell size. A mismatch is never wrong on screen: the pane draws a mismatched box with the wasm, as today.
4. **The engine sends drawings apart from the answer.** With `columns` in the want, the engine draws, strips `drawn`/`bar_drawn` out of the overview answer before its text diff, and adds `pictures: {key: Drawn | null}` to the round message, with only the keys whose drawing changed (`null`: the box is gone), plus `drawnFor: {columns, cell}`. Its hello says `draws: ["cells", "png"]`. The want gains `columns` (number | null), `cell` (`{w, h}` for pictures, `null` for cells) and `frames` (0 to 8), appended after `shown`.
5. **Pictures in the engine use `encode_png_small`:** palette-limited as today, a stronger deflate level, the filter chosen by measurement in Task 4 (the level with the smallest total on fixture B at 140 and 190 columns whose slowest chart stays under 50 ms in a release build). The wasm keeps `Compression::Fast`: it runs without a JIT. `pngBound` must still hold (tested).
6. **The pane waits for the engine rather than call the wasm.** While the feed is the engine, its hello said `draws`, and `drawnFor` does not yet match the pane's columns and cell, a refresh draws nothing new (the pictures on screen stay). Once it matches, a job with a matching drawing uses it, and only a job without one goes to the wasm.
7. **In poll mode a settled width change always asks the overview again** when `--columns` is known (today only when `maxTurnsFor` moved), so the cells match the new boxes.
8. **Frames for #80 are built now and off.** With `frames: n` (1 to 8) in the want, a changed cells drawing whose spec keeps its shape (same kind, same series, same x values) carries `frames`: the `n - 1` in-between cells, interpolated linearly in `y` and in the y axis, the last frame being `cells` itself. The pane sends `frames: 0` and ignores the key until #80.
9. **`charts.wasm` is still compiled at session start.** It is the fallback, and the marker and `chartsDecision` read its state. Task 0 measures the compile; deferring it is a follow-up for #84, not part of this ticket.
10. **FR-3 of `tasks/prd-cctop-mod-pane.md` becomes:** "Charts must render from one Rust crate: cells natively and in wasm; pictures natively in the `cctop` engine, and in wasm only when no engine runs."

## Riskiest assumptions: test them first

1. **Rust can compute the pane's boxes and image plan exactly** for every fixture and width (labels' widths, the sparkline form, the countdown, `widest`). If not, "no wasm call in cell mode" fails. Task 1 builds the mirror and the cross-language pin before anything else depends on it.
2. **The plugin CPU actually drops.** Task 0 measures the base first with the same harness the after-figures use, so the comparison is like for like.

## File Structure

| File | Change |
|---|---|
| `src/pane_draw.rs` | new: `SPARKLINE`, `IMAGE_*`, `PNG_FRAMING`, `CellPx`, `PaneBox`, `boxes`, `png_bound`, `plan`, `Drawn`, `PaneDraw`, `frames`; unit tests |
| `src/lib.rs` | `pub mod pane_draw;` |
| `src/ui/overview_view.rs` | `pub fn countdown_width(note: &str, w: usize) -> usize`, used by `countdown`; `NAME_MAX`, `GUTTER`, `COUNTDOWN` made `pub(crate)` where `pane_draw` reads them |
| `src/overview.rs` | `Chart.drawn: Option<Drawn>`, `Chart.bar_drawn: Option<Drawn>` (skipped when `None`) |
| `src/query.rs` | `overview_drawn`, `answer_drawn`, `answer_round_drawn`; old signatures delegate with `None` |
| `src/main.rs` | `QueryArgs.columns: Option<u16>` (global); `Overview` and `Round` pass a `PaneDraw` |
| `src/serve.rs` | `Want.columns/cell/frames`; `Answers` keeps a `PaneDraw` and `pictures_sent`; `Round.pictures/drawn_for`; hello `draws` |
| `crates/cctop-charts/src/lib.rs` | `pub fn encode_png_small(rgba: &[u8], w: u32, h: u32) -> Vec<u8>` |
| `crates/cctop-charts/tests/render.rs` | `encode_png_small` tests; `poc_cells_are_pinned` |
| `crates/cctop-charts/tests/fixtures/poc-cells.json` | new pin: sha256 of the native cells of every POC fixture |
| `tests/pane_boxes.rs` | new: writes/compares `tests/pane/fixtures/pane-boxes.json` |
| `tests/query_overview.rs`, `tests/serve.rs` | binary tests for `--columns` and the engine's pictures |
| `plugin/hooks/charts.ts` | `Drawn`, `PictureJob.native`, `nativePicture`, `drawPicture` tries it first |
| `plugin/hooks/views/overview-charts.tsx` | `Chart.drawn/barDrawn`, `drawnOf`, `pictureJobs(o, columns, engine?)` |
| `plugin/hooks/poller.ts` | `hasColumns`, `verbArgs` adds `--columns`, `want()` adds `columns/cell/frames` |
| `plugin/hooks/engine.ts` | `Want` keys, `wantText`, `parseEngineLine` reads `draws`, `pictures`, `drawnFor` |
| `plugin/hooks/model.ts` | `isColumnsSupported`, `engineDraws`, `drawn`, `drawnFor`, `cellPx`; actions `verbs` (+flag), `round` (+pictures, drawnFor), `engine.hello`, `charts.cell` |
| `plugin/hooks/pane.tsx` | `refreshCharts` waits / uses native / traces; `noteRender` re-asks per width; `overviewChanged` reacts to `drawn` |
| `tests/pane/*.test.ts` | see each task |
| `tests/pane/fixtures/overview-cols105-b.json` | new, from `scripts/pane-fixtures.sh` |
| `scripts/pane-fixtures.sh` | writes `overview-cols105-b.json` |
| `scripts/pane_e2e.py` | `redraw` mode; `check` reads the pass trace |
| `docs/query.md`, `docs/serve.md`, `plugin/README.md`, `CLAUDE.md`, `tasks/prd-cctop-mod-pane.md`, `docs/verification/pane.md` | Task 7 |

## Tasks

### Task 0: The redraw measurement, and the base's figures

**Files:** `scripts/pane_e2e.py`. No product code.

- [ ] Add `redraw` to the `what` choices. `check_redraw(tree, binary, charts, feed, n)`:
  1. Starts one `Pane(tree, binary, 140, 50, <copy of fixtures/session-b.jsonl>, env)` with `env = {"CCTOP_PANE_CHARTS": charts, "CCTOP_PANE_TRACE": "1"}` plus `CCTOP_PANE_ENGINE=off` when `feed == "poll"`.
  2. Opens Tools, waits 15 s, then measures `cpu_seconds(pane.claude_pid())` around `n` (default 6) resizes alternating 180 and 140 columns, 8 s apart (the slowest base redraw, 2.8 s, plus the 300 ms settle and margin). That is Claude Code's own cost of a resize with no chart on screen.
  3. Opens Overview, waits until `Context` shows and 15 s pass, then the same `n` resizes. 140 and 180 columns give different boxes for every chart of fixture B (assert it with `pictureJobs`-equivalent sizes from the trace below on the new build, or by two different screen widths of the context chart on the base).
  4. Prints `redraw <charts>/<feed>: <(overview - tools) / n> s claude CPU per full redraw (overview <a> s, tools <b> s, n <n>)`, plus, when the debug log has `cctop: charts pass` lines (Task 3 adds them), the sum of their `wasm=` counts and `ms`.
- [ ] Build the base for comparison: `git worktree add <scratch>/base c765ba857b3759948a0249fa33f344e86eb6fc9e`, `cargo build --release` there. Run under `caffeinate -s -i`, one at a time:
  - `python3 scripts/pane_e2e.py redraw --tree <scratch>/base --bin <scratch>/base/target/release/cctop --charts cells`
  - the same with `--charts image`
  Record the figures (with CPU model, macOS, Claude Code version) for Task 8 and the handback. Also record the claude CPU of the first 15 s after the pane opens on the base (the wasm compile is in it; Decision 9).
- [ ] Keep `<scratch>/base` until Task 8 (it is the "before" of the fallback check too), then remove it with `git worktree remove`.
- [ ] Commit `Harness: measure the plugin's CPU per full redraw of the overview`.

**Proves:** the "before" half of Done when 3, measured on the same machine and harness as the "after".

### Task 1: The pane's boxes and image plan in Rust (riskiest first)

**Files:** `src/pane_draw.rs` (new), `src/lib.rs`, `src/ui/overview_view.rs`, `tests/pane_boxes.rs` (new), `tests/pane/fixtures/pane-boxes.json` (generated), `tests/pane/pane-boxes.test.ts` (new).

Signatures:

```rust
pub const SPARKLINE: u16 = 60;              // overview-charts.tsx SPARKLINE
pub const IMAGE_MAX_CELLS: u16 = 255;
pub const IMAGE_SOURCE_LIMIT: u64 = 2 * 1024 * 1024;
pub const IMAGE_RESERVE: u64 = 64 * 1024;
const PNG_FRAMING: u64 = 57 + 6 + 780 + 268;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellPx { pub w: u32, pub h: u32 }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PaneBox {
    pub key: String,          // chart-<id> | chart-<id>-bar
    pub chart: usize,         // index into Overview::charts
    pub bar: bool,            // the chart's bar, not its spec
    pub cols: u16,
    pub rows: u16,
    pub widest: u16,          // what the plan charges; = cols unless widestCols says more
    pub cells_only: bool,     // the sparkline form
}

/// Every box the pane draws at `columns` body columns, in PICTURE_ORDER.
pub fn boxes(o: &Overview, columns: u16) -> Vec<PaneBox>;
/// pngBound of charts.ts.
pub fn png_bound(cols: u16, rows: u16, cell: CellPx) -> u64;
/// imagePlan of charts.ts: the keys drawn as pictures; empty for `None` (cells mode).
pub fn plan(boxes: &[PaneBox], cell: Option<CellPx>) -> Vec<String>;
```

`boxes` uses `overview_view::{layout, dims, chart_size}` and `Layout::section_width`; for `columns < SPARKLINE` it uses gutter 0, `chart_size(c, w)` and one row. The cache bar exists only when `c.note` is `Some`, as in `pictureJobs`. `countdown_width` is factored out of `overview_view::countdown` (same arithmetic, the TUI keeps drawing the same row). Width of labels: `chars().count()`, as the TUI's `dims`; the pin test below is what proves it equals the pane's `width()` on every fixture.

- [ ] Unit tests in `src/pane_draw.rs` (write first, see them fail to compile, then pass):
  - `boxes_are_the_tui_dims_in_the_two_column_form`: fixture B's overview (`load` of `fixtures/session-b.jsonl`, `Options{max_turns: max_turns(122), ..}`) at 122: for each chart, its box's `(cols, rows)` equals `dims(c, layout(122).section_width(id))`'s; the context bar is `(min(512, max(1, w)), 1)`; the cache bar is `(countdown_width(note, w), 1)` when the cache has a note.
  - `below_sixty_columns_every_box_is_one_row_of_cells`: at 59, every box has `rows == 1` and `cells_only`, and `plan(&b, Some(CellPx{w:16,h:32}))` is empty.
  - `boxes_come_in_picture_order`: the keys at 122 are a subsequence of `[chart-context, chart-spend, chart-context-bar, chart-cache, chart-tool_calls, chart-cost_per_turn, chart-cache-bar]` in that order.
  - `png_bound_is_the_panes`: `png_bound(98, 8, CellPx{w:16,h:32}) == 402_810` (raw 401,664 + 7 × 5 + 1,111) and `png_bound(30, 1, CellPx{w:12,h:32}) == 12_668` (raw 32 × 361 = 11,552 + 5 + 1,111).
  - `the_plan_skips_what_no_longer_fits_and_keeps_order`: synthetic boxes whose bounds sum past `2 MiB - 64 KiB`: the one that does not fit is skipped, a later smaller one is still planned; a box with `widest > 255` or `cells_only` is never planned.
- [ ] `tests/pane_boxes.rs` (pin, `CCTOP_PINS_UPDATE=1` rewrites, otherwise compares and fails with "run CCTOP_PINS_UPDATE=1 cargo test --test pane_boxes"): for fixtures `session-a`, `session-b`, `session-d`, `session-w` and a 300-turn session built in the test (the generator of `scripts/pane-fixtures.sh`'s `overview-long`), for widths `[59, 80, 99, 105, 122, 140, 190, 340]`, with `CCTOP_FAKE_NOW` fixed per fixture (the last line's time): `{fixture, columns, overview: <overview answer at max_turns(columns), without fallback_cells/bar_fallback_cells>, boxes: [{key, cols, rows, widest, cells_only, sha256}], plan: {"16x32": [keys], "15x32": [keys], "12x32": [keys]}}`. `sha256` is the hex sha256 of the native cells (`Raster::of(spec, cols, rows).cells`) for that box (Task 2's identity test reads it). Keep the file under ~400 KB (check `ls -la`; drop widths 80 and 340 for fixture A if it is over).
  - Test name: `pane_boxes_are_pinned`.
- [ ] `tests/pane/pane-boxes.test.ts` (node):
  - `test('Rust gives every chart the box pictureJobs gives it, for every fixture and width')`: for each entry, `pictureJobs(overviewOf(e.overview)!, e.columns)` mapped to `{key, cols, rows, widest: job.widest ?? job.cols, cells_only: job.cells}` deep-equals `e.boxes` without `sha256`, in order.
  - `test('Rust plans the same pictures as imagePlan for every cell size')`: for each entry and each cell key `WxH`, `[...imagePlan(jobs, 'image', {w, h})]` deep-equals `e.plan[WxH]`.
  - `test('the pin covers the sparkline, both forms, the countdown and a capped turn axis')`: some entry has `columns < 60`, some `>= 100`, some `< 100`, some box `chart-cache-bar`, and the long fixture's overview has a `label` (`last N turns`).
- [ ] Run `cargo test pane_draw`, `CCTOP_PINS_UPDATE=1 cargo test --test pane_boxes`, `npm test`. If a node assertion fails, fix the Rust twin (never the pane: the pane is the reference). Commit `Overview: the pane's chart boxes and picture plan, computed in Rust`.

### Task 2: `--columns`: the overview carries its charts drawn at the pane's boxes

**Files:** `src/pane_draw.rs`, `src/overview.rs`, `src/query.rs`, `src/main.rs`, `tests/query_overview.rs`, `crates/cctop-charts/tests/render.rs`, `crates/cctop-charts/tests/fixtures/poc-cells.json`, `tests/pane/charts-wasm.test.ts`.

Signatures:

```rust
// src/pane_draw.rs
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    pub key: String,
    pub cols: u16,
    pub rows: u16,
    #[serde(skip_serializing_if = "Option::is_none")] pub cells: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub png: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub cell: Option<CellPx>,   // with png only
    #[serde(skip_serializing_if = "Vec::is_empty", default)] pub frames: Vec<String>, // Task 6
}
pub struct PaneDraw { columns: u16, cell: Option<CellPx>, frames: u8, memo: HashMap<String, Drawn>, specs: HashMap<String, ChartSpec> }
impl PaneDraw {
    pub fn new(columns: u16, cell: Option<CellPx>, frames: u8) -> PaneDraw;
    pub fn columns(&self) -> u16;
    pub fn cell(&self) -> Option<CellPx>;
    /// Fills every chart's `drawn` / `bar_drawn` at its box: a PNG for a planned box when `cell` is set, cells otherwise.
    /// A box whose spec, size, mode and cell did not move since the last call reuses its drawing (no render).
    pub fn draw(&mut self, o: &mut Overview);
    /// How many boxes the last `draw` rendered (not reused): for the tests.
    pub fn rendered(&self) -> usize;
}

// src/query.rs
pub fn overview_drawn(state: &State, max_turns: usize, draw: Option<&mut PaneDraw>) -> Value;
pub fn answer_drawn(state: &State, verb: &str, max_turns: usize, draw: Option<&mut PaneDraw>) -> Result<Value, String>;
pub fn answer_round_drawn(state: &mut State, verbs: &[String], max_turns: usize, draw: Option<&mut PaneDraw>) -> Value;
// overview / answer / answer_round / answer_round_with keep their signatures and pass None.
```

`src/main.rs`: on `QueryArgs`, `/// The pane's body width: the overview then carries each chart drawn as cells at the size the pane draws it there (\`drawn\`, \`bar_drawn\`). #[arg(long, global = true, value_parser = clap::value_parser!(u16).range(1..=1024))] columns: Option<u16>`. `QueryWhat::Overview` and `QueryWhat::Round` build `PaneDraw::new(c, None, 0)` when it is set. `--max-turns` keeps its meaning; the pane sends both.

- [ ] Rust tests first:
  - `pane_draw::tests::drawn_cells_are_render_cells_at_the_box`: fixture B at 122: every chart's `drawn.cells == Raster::of(&spec, box.cols, box.rows).cells`, `drawn.key/cols/rows` equal the box, `png` is `None`; same for `bar_drawn`.
  - `pane_draw::tests::an_unchanged_box_is_not_drawn_again`: `draw` twice on the same overview: `rendered()` is the box count, then 0; one spec moved (a point's `y`): `rendered() == 1`.
  - `pane_draw::tests::without_a_draw_the_answer_has_no_drawn`: `overview(state, 50)` serialised has no `drawn` and no `bar_drawn` anywhere.
  - `tests/query_overview.rs::columns_draws_every_chart_at_the_panes_box`: the binary, `query overview --session fixtures/session-b.jsonl --columns 122 --max-turns <max_turns(122)>` with `CCTOP_FAKE_NOW`: five charts each with `drawn` whose base64 `cells` length is `cols * rows * 16`; context and (when warm) cache with `bar_drawn`; `fallback_cells` still present.
  - `tests/query_overview.rs::round_with_columns_answers_the_same_overview`: `query round --verbs overview,summary --columns 122 --max-turns …` `answers.overview` equals the `query overview --columns 122 …` answer (same clock).
  - `tests/query_overview.rs::query_help_lists_columns`: `cctop query --help` stdout contains a line matching `^\s+--columns <COLUMNS>`.
  - `crates/cctop-charts/tests/render.rs::poc_cells_are_pinned`: `[{name, cols, rows, sha256}]` of `encode_cells(render_cells(spec, cols, rows))` for every `poc.json` fixture equals `tests/fixtures/poc-cells.json` (written under `CCTOP_PINS_UPDATE=1`).
- [ ] Node test, extending `tests/pane/charts-wasm.test.ts`:
  - `test('native and wasm cells are identical for every chart fixture')`: (a) every `poc.json` fixture: sha256 (node `crypto.createHash`, declared in `tests/pane/node.d.ts` if missing) of the wasm's mode-1 text equals `poc-cells.json`'s; (b) every box of every `pane-boxes.json` entry: the wasm's cells for that chart's `spec` (or `bar`) at `(cols, rows)` hash to the box's `sha256`. Assert the count of compared boxes is > 200, so an empty pin cannot pass.
- [ ] Check that `tests/query_compat.pins`, `tests/clock_steps.rs` and the snapshots are untouched (`git status` after `cargo test`). `drawn` follows `spec`, which `clock_steps` already holds between steps, so no `clock::FIELDS` entry is needed while no default answer carries it.
- [ ] Commit `Query: --columns draws the overview's charts at the pane's boxes`.

**Proves:** Done when 2 (`charts-wasm.test.ts` over POC, fixture B's default sizes as before, and every pinned box).

### Task 3: The pane uses the native cells (poll mode, no engine needed)

**Files:** `plugin/hooks/charts.ts`, `plugin/hooks/views/overview-charts.tsx`, `plugin/hooks/poller.ts`, `plugin/hooks/model.ts`, `plugin/hooks/pane.tsx`, `scripts/pane-fixtures.sh`, `tests/pane/fixtures/overview-cols105-b.json`, `tests/pane/charts.test.ts`, `tests/pane/poller.test.ts`, `tests/pane/overview-charts.test.ts`.

Signatures:

```ts
// charts.ts
export type Drawn = { key: string; cols: number; rows: number; cells?: string; png?: string; cell?: CellPx; frames?: string[] };
export type PictureJob = { /* as now */ native?: Drawn };
/** The job's own drawing when it is for this box, mode and cell: no wasm call. */
export function nativePicture(job: PictureJob, mode: ChartsMode, cell: CellPx): Picture | null;
// drawPicture(renderer, job, mode, cell): nativePicture first, then today's order.

// overview-charts.tsx
export type Chart = { /* as now */ drawn: Drawn | undefined; barDrawn: Drawn | undefined };
export function pictureJobs(o: Overview, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[];
// job.native = engine?.get(key) ?? chart.drawn (bar: barDrawn)

// poller.ts
export function hasColumns(help: string): boolean;     // an Options line starting with `--columns`
export function verbArgs(verb: QueryVerb, model: Model): string[];  // + ['--columns', String(bodyColumns)] when model.isColumnsSupported

// model.ts: Model.isColumnsSupported: boolean (false); action { type: 'verbs'; verbs; isRoundSupported; isColumnsSupported?: boolean }
```

`nativePicture`: `image` when `mode === 'image'`, the job fits an Image, `native.png` is set, `native.cell` equals `cell`, and `cols/rows` equal the job's; `raster` when `native.cells` is set and `cols/rows` equal the job's (in image mode only for a job the plan made cells, which `refreshCharts` passes as `mode = 'cells'`); otherwise `null`.

`refreshCharts` (`pane.tsx:543`): per job, `const nat = nativePicture(job, mode, cell)`; source suffix `native` | `wasm` | `query`; `drawPicture` is called only when `nat === null`. With `traceOn`, one debug line per pass: `cctop: charts pass wasm=<n> native=<m> query=<k> <ms>ms` (`Date.now()` around the loop), never chart data. `noteRender` (`:339`): when `model.isColumnsSupported` and `bodyColumns` changed, `chartsQuery = true` (Decision 7).

`scripts/pane-fixtures.sh`: for fixture B, `cargo run -q -- query overview --session "$session" --columns 105 --max-turns 16 > "$out/overview-cols105-b.json"` (16 = `maxTurnsFor(105)`; assert it in the test below).

- [ ] Node tests first:
  - `poller.test.ts`: `test('hasColumns: only a query --help that lists --columns among its options')` (true for a help with `      --columns <COLUMNS>  …`, false for today's `HELP` fixture and for a verb line named `columns`); `test('verbArgs adds --columns beside --max-turns only when the binary lists it')` (`['--max-turns','16','--columns','105']` vs `['--max-turns','16']`; nothing for other verbs).
  - `charts.test.ts`: `test('drawPicture takes the native cells at its box and calls no wasm')`: a renderer spy, a job with `native` at its size: result `raster` with `native.cells`, `renders === 0`. `test('native drawings for another box, mode or cell go to the wasm')`: sizes off by one, a `png` in cells mode, a `png` for `{w:15,h:32}` asked at 16×32: each `renders === 1`. `test('a native PNG at the cell asked for is the Image, no wasm')`.
  - `overview-charts.test.ts`: `test('a binary that lists --columns: the overview is asked at the pane width and no chart calls the wasm in cell mode')`: `bootPane` (Apple_Terminal, 105, help with `--columns`), press Overview: the overview argv ends with `--max-turns 16 --columns 105`; `chartsRenderer()!.renders === 0`; every job's Raster `cells` equals `overview-cols105-b.json`'s `drawn`/`bar_drawn` for its key; `maxTurnsFor(105) === 16`. `test('an older binary: no --columns, and the wasm draws as before')`: today's help: `renders === pictureJobs(B(), 105).length`. `test('with --columns a settled new width asks the overview again at that width')`: render at 105 then 122 (same `maxTurnsFor`? pick widths with the same turns, e.g. 122 and 123, and assert they are): after the 300 ms settle one overview query with `--columns 123`. `test('image mode in poll mode: pictures still come from the wasm, the cells-only boxes from the answer')` (Ghostty, `--columns 105`): `renders` equals the planned picture count, not the job count.
  - Update `tests/pane/fixtures.test.ts` if it lists fixture files.
- [ ] Implement, `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`. Commit `Pane: cells from cctop at the pane's width, no wasm in cell mode`.

**Proves:** Done when 1, cell-mode half, in tests (renderer call counts); the live half is Task 8.

### Task 4: Stronger PNG compression for the engine

**Files:** `crates/cctop-charts/src/lib.rs`, `crates/cctop-charts/tests/render.rs`, `src/pane_draw.rs`, `plugin/hooks/charts.wasm(.inputs)` (`make wasm`, the crate moved).

```rust
/// [`encode_png_limited`] with a stronger deflate level: for the native engine, never the wasm.
pub fn encode_png_small(rgba: &[u8], w: u32, h: u32) -> Vec<u8>;
```

`encode` gets a private `level: png::Compression` (and filter) parameter; `encode_png` and `encode_png_limited` keep `Fast`/`NoFilter`.

- [ ] Measure first (scratch example or an `#[ignore]` test, not committed): over fixture B's planned PNGs at 140 and 190 columns (16×32), total bytes and slowest chart time in `--release` for `Balanced`, `High`, each with `NoFilter` and `Adaptive`. Pick by Decision 5. Write the table into the commit message body and Task 8's docs.
- [ ] Tests first (`crates/cctop-charts/tests/render.rs`):
  - `small_png_decodes_to_the_same_pixels`: for every POC fixture at 1× and 2×, `decoded(encode_png_small(..))` equals `decoded(encode_png_limited(..))` byte for byte.
  - `small_png_is_never_larger_than_the_fast_one`: `encode_png_small(..).len() <= encode_png_limited(..).len()` for every POC fixture and scale, and strictly smaller in total.
  - `small_png_stays_under_the_bound`: `len <= png_bound(w, h)` (the test file's own helper, `:212`) for every POC fixture and for `a_picture_that_does_not_compress_takes_exactly_the_bound`'s noise picture.
  - `pane_draw::tests::a_planned_box_is_a_small_png_at_the_cell`: fixture B at 140, `PaneDraw::new(140, Some(CellPx{w:16,h:32}), 0)`: every planned key has `png` (base64 of a PNG whose IHDR is `cols*16 × rows*32`) and `cell == Some(16×32)`, every other box has `cells`; the decoded PNG length is `<= png_bound(widest, rows, cell)`.
- [ ] `PaneDraw` draws PNGs with `render_rgba(spec, cols*w, rows*h, &Theme::DARK)` + `encode_png_small`, base64 with the crate's encoder (`raster::base64`, made `pub(crate)`-reachable through a `pub fn base64(bytes) -> String` re-export, or the existing `encode_cells` helper's sibling).
- [ ] `make wasm`, `cargo test --workspace`, `npm test`. Commit `Charts: a smaller PNG for the native engine`.

### Task 5: The engine draws and sends only what changed

**Files:** `src/serve.rs`, `tests/serve.rs`, `plugin/hooks/engine.ts`, `plugin/hooks/model.ts`, `plugin/hooks/poller.ts`, `plugin/hooks/pane.tsx`, `tests/pane/engine.test.ts`, `tests/pane/engine-pane.test.ts`, `tests/pane/harness.ts` (if the fake child needs a helper to write a round with pictures).

Rust:

```rust
pub struct Want { pub verbs, pub max_turns, pub busy, pub shown,
    #[serde(default)] pub columns: Option<u16>,
    #[serde(default)] pub cell: Option<CellPx>,
    #[serde(default)] pub frames: u8 }
pub struct Round { /* as now */ pub pictures: Map<String, Value>, pub drawn_for: Option<Value> }
impl Answers {
    pub fn round(&mut self, verbs: &[String], max_turns: usize, draw: Option<(u16, Option<CellPx>, u8)>) -> Result<Round, String>;
}
```

`Answers` keeps `draw: Option<PaneDraw>` (rebuilt when columns, cell or frames move) and `pictures_sent: HashMap<String, String>`. After `answer_round_drawn`, for the overview answer it takes `drawn`/`bar_drawn` out of each chart (`Value::take` / `remove`), compares each drawing's compact text with `pictures_sent[key]`, and puts changed ones into `round.pictures`; keys sent before and absent now go in as `null` and are forgotten. `drawn_for = {"columns": c, "cell": cell}`. `forget`/`keep_only` clear `pictures_sent` when `overview` is forgotten or no longer wanted. `is_news` is also true for non-empty `pictures`. `to_message` adds `pictures` and `drawnFor` only when a draw was asked. The hello gets `"draws": ["cells", "png"]`. `control`'s `moved` includes `columns`, `cell`, `frames`.

Pane:

```ts
// engine.ts
export type Want = { verbs; maxTurns; busy; shown; columns: number | null; cell: CellPx | null; frames: number };
// wantText: {verbs, maxTurns, busy, shown, columns, cell, frames} in that order
// EngineMessage hello: + draws: string[]; round: + pictures?: Record<string, Drawn | null>; drawnFor?: { columns: number; cell: CellPx | null }
// model.ts: engineDraws: boolean; drawn: Readonly<Record<string, Drawn>>; drawnFor: {columns: number; cell: CellPx | null} | null; cellPx: CellPx | null
//   actions: { type: 'engine.hello'; draws: readonly string[] } (or a field on the existing feed action),
//            round + pictures?/drawnFor? (merge; null deletes), { type: 'charts.cell'; cell: CellPx }
//   drawn/drawnFor reset on a feed change, an engine going down and a session switch.
```

`poller.ts` `want()`: `columns: model.bodyColumns`, `cell: modeOf(model) === 'image' ? model.cellPx : null` (mode from `chartsDecision(model.charts)`, cells when `model.charts` is null), `frames: 0`. `pane.tsx`: `refreshCharts` dispatches `charts.cell` after `readCellPixels` when it moved; `const engineDrawing = model.feed.kind === 'engine' && model.engineDraws`; when `engineDrawing` and `drawnFor` is not `{columns, cell for the mode}`, the pass draws nothing (Decision 6); otherwise `pictureJobs(o, columns, engineDrawing ? new Map(Object.entries(model.drawn)) : undefined)` and the Task 3 path. `overviewChanged` also schedules when `model.drawn !== before.drawn`.

- [ ] Rust tests first (`src/serve.rs` unit tests, using the fixture helpers the module already has):
  - `parse_control_reads_columns_cell_and_frames_and_an_old_want_without_them`.
  - `a_drawn_round_moves_drawings_into_pictures_and_keeps_them_out_of_the_answer`: no `drawn` key anywhere in `round.answers["overview"]`; `round.pictures` has every box key; `drawn_for == {"columns":122,"cell":null}`.
  - `only_changed_pictures_are_sent_and_a_gone_box_is_null`: a second round of the same state sends no pictures and no overview; a state whose cache went cold sends `"chart-cache-bar": null` and the cache chart only.
  - `a_new_width_or_cell_sends_every_picture_again`.
  - `fresh_overview_sends_every_picture_in_full`.
  - `the_hello_says_it_draws`.
- [ ] `tests/serve.rs` (the binary): `the_engine_draws_what_query_round_columns_draws` (want `columns: 122, cell: null`: each picture's `cells` equals `query round --columns 122`'s `drawn.cells` for that key, same `CCTOP_FAKE_NOW`); `the_engine_sends_pngs_for_the_planned_boxes` (want `cell: {w:16,h:32}`: the keys with `png` are exactly `pane_draw::plan`'s, each starts with `iVBORw0KGgo`, the rest carry `cells`); `an_old_want_gets_no_pictures` (want without the new keys: no `pictures` key in any round).
- [ ] Node tests first:
  - `engine.test.ts`: `test('wantText puts columns, cell and frames after shown')`; `test('parseEngineLine reads draws, pictures and drawnFor, and drops a malformed picture')` (a picture without numeric `cols` is left out; `null` kept); `test('a hello without draws is an engine that does not draw')`.
  - `engine-pane.test.ts`: `test('with an engine that draws, the want carries the width and, for pictures, the cell')`; `test('engine cells: the pane mounts the engine\'s cells and calls no wasm')` (Apple_Terminal: `renders === 0`, Raster cells equal the round's pictures); `test('engine pictures: Ghostty mounts the engine\'s PNGs, no wasm call, each sent once')` (`renders === 0`, every planned Image's `source.png` is the round's `png`, `CCTOP_PANE_TRACE` counts one send per key); `test('a round that changes one picture blits that one alone')`; `test('until the engine drew for this width and cell, the wasm is not called')` (a round with `drawnFor.columns` of another width: `renders === 0` and nothing new mounted; the matching round then mounts); `test('an engine without draws: the wasm draws as before')`; `test('the engine exits: the poll fallback asks --columns and still calls no wasm in cell mode')`.
- [ ] Implement, `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`, `cargo test --workspace`. Commit `Serve: the engine draws the charts and sends only those that changed`, then `Pane: charts from the engine, the wasm only without one`.

**Proves:** Done when 1, picture-mode half, in tests.

### Task 6: In-between frames for #80 (off until #80)

**Files:** `src/pane_draw.rs`, `src/serve.rs`, `plugin/hooks/charts.ts` (type only), `tests/pane/engine.test.ts`.

```rust
/// `n - 1` in-between cells from `before` to `after` at `cols` × `rows`, `y` and the y axis eased linearly;
/// empty when `n < 2` or the shapes differ (kind, series count, a series' x values, markers' kinds).
pub fn frames(before: &ChartSpec, after: &ChartSpec, cols: u16, rows: u16, n: u8) -> Vec<String>;
```

`PaneDraw::draw` keeps the last spec per key (`specs`) and, with `frames >= 2` (clamped to 8), fills `Drawn.frames` for a cells box whose drawing changed and whose box size did not.

- [ ] Tests first: `frames_ease_y_from_old_to_new` (n = 4: three frames; frame k equals `Raster::of` of the spec with every `y` at `before + (after - before) * k / 4`; none equals the final cells or the old cells unless the values are equal); `no_frames_when_the_shape_changed` (a turn added: empty); `no_frames_unless_asked` (`frames: 0`: no `frames` key in the picture JSON); `frames_are_at_most_eight` (`n = 20` gives 7); `serve::tests::frames_ride_with_the_final_cells` (want `frames: 4`, one spec moved: that picture has 3 frames, the others none). Node: `test('parseEngineLine keeps a picture\'s frames; the pane does not draw them')` (no extra blit).
- [ ] Commit `Serve: in-between frames for a changed chart, when the pane asks (#80)`.

### Task 7: Docs, PRD and the live check

**Files:** `tasks/prd-cctop-mod-pane.md`, `docs/query.md`, `docs/serve.md`, `plugin/README.md`, `CLAUDE.md`, `docs/verification/pane.md`.

- [ ] FR-3 (`tasks/prd-cctop-mod-pane.md:182`) to Decision 10's text.
- [ ] `docs/query.md`: `--columns N` under the query options; in the `overview` row, `drawn` / `bar_drawn` `{key, cols, rows, cells}` at the pane's box for `N` body columns, only with `--columns`, `fallback_cells` kept for older plugins.
- [ ] `docs/serve.md`: hello `draws`; want `columns`, `cell`, `frames`; round `pictures` (only changed keys, `null` gone, `{key, cols, rows, cells}` or `{key, cols, rows, png, cell}`, `frames` when asked) and `drawnFor`; the overview answer from the engine carries no `drawn`; a "Charts" part under "What it costs" (filled in Task 8).
- [ ] `plugin/README.md` "Pictures or cells": pictures and cells are drawn by `cctop`; the bundled `charts.wasm` draws only when the installed `cctop` is older or no engine runs.
- [ ] `CLAUDE.md` architecture: the pane's charts come drawn from `cctop` (`--columns`, the engine's `pictures`), `charts.wasm` is the fallback.
- [ ] `docs/verification/pane.md` item 69 "**Charts come from the engine** (#77)": in kitty or Ghostty and in Terminal.app, open the Overview, resize, let one turn run; the charts look as before, `CCTOP_PANE_TRACE=1` debug lines say `wasm=0`. `Result: pending`, with the automated reading of Task 8 below it.
- [ ] Commit `Docs: charts drawn by cctop, charts.wasm as the fallback`.

### Task 8: Live proof and the "after" figures

**Files:** `scripts/pane_e2e.py`, `docs/serve.md`.

- [ ] `check_layout`: with `CCTOP_PANE_TRACE=1` in every layout's env, after the overview has shown, read the `cctop: charts pass` lines: fail a layout whose charts are `cells` (any feed) or whose feed is `engine` (any charts) when the sum of `wasm=` is above 0, or when no pass line exists at all (proves the check can fail).
- [ ] Under `caffeinate -s -i`, one after the other: `cargo build --release`; `python3 scripts/pane_e2e.py check --jobs 2` (all layouts, the new assertion in); `… check --feed poll --only cells --jobs 2`; `… pictures --preset kitty` (one send per changed picture still); `… redraw --charts cells`, `--charts image`, and both with `--feed poll`; the fallback: `… check --only cells --bin <scratch>/base/target/release/cctop` with this tree's plugin must pass and its trace must show `wasm=` > 0 (an older binary still gets charts). Then `make check-pane`.
- [ ] Write the before/after table into `docs/serve.md` "Charts": per full redraw, claude CPU for cells and pictures, base vs engine vs poll-with-columns, n, machine, Claude Code version; the PNG sizes of Task 4. Commit `Docs: the plugin's CPU per full redraw, before and after #77`.
- [ ] Remove `<scratch>/base` (`git worktree remove`), the harness folders this run made, and check `git worktree list`.

## How each "Done when" line is proven

| Done when | Automated proof | Live proof |
|---|---|---|
| With a current binary, no `charts.wasm` call in cell mode, and with the engine none in picture mode either | `overview-charts.test.ts` "a binary that lists --columns … no chart calls the wasm in cell mode" (`renders === 0`); `engine-pane.test.ts` "engine cells … calls no wasm", "engine pictures: Ghostty … no wasm call", "until the engine drew … the wasm is not called", "the engine exits … still calls no wasm in cell mode"; the contrast tests ("an older binary", "an engine without draws") show the counter does count; `pane-boxes.test.ts` proves the Rust boxes and plan equal the pane's for every pinned fixture, width and cell, so no box falls through to the wasm | `pane_e2e.py check` fails a cells or engine layout whose `cctop: charts pass` trace has `wasm=` > 0; the base-binary run shows `wasm=` > 0 (fallback alive). Item 69 pending for a person |
| Native and wasm cells identical for every chart fixture | `charts-wasm.test.ts` "native and wasm cells are identical for every chart fixture" (all POC fixtures via `poc-cells.json`, every box of `pane-boxes.json`, > 200 boxes) plus the existing fixture-B default-size test; `pane_draw` "drawn_cells_are_render_cells_at_the_box"; `serve.rs` "the_engine_draws_what_query_round_columns_draws" | — |
| Measured: plugin CPU per full redraw, before and after | — | `pane_e2e.py redraw` (Task 0 on the base, Task 8 on the tip; cells and image; engine and poll), recorded in `docs/serve.md` and the handback. Not a pass/fail criterion; the research's 0.25 s / 2.1–2.8 s were Node-free worker readings and are compared, not asserted |

## Not in this ticket

- Deferring the `charts.wasm` compile until a fallback needs it (Decision 9; figure recorded in Task 0).
- Drawing the frames in the pane (#80), SVG for Desktop and VS Code (#82), the finer cell charts (#78).
- `charts.wasm` carrying local build paths (known, no ticket).
