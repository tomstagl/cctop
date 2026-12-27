# Finer Cell Charts, One Palette, a Light Variant: Implementation Plan (issue #78)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** Charts drawn as text cells look good on their own: eighth blocks in height and width, one palette for charts, legends, TUI and pane in a dark and a light variant, readable without colour, and the default on local iTerm2.

**Architecture:** `crates/cctop-charts` gets a cell-based grid and a `Palette` (dark, light) whose colours survive both of Claude Code's own reductions, so cells carry one RGB value and need no depth flag. `cctop run` picks the variant from its theme's background; the pane from Claude Code's `theme` row and passes it on as `palette` (the engine's want, `cctop query --palette`, the wasm's mode). Legend entries name the glyph their mark is drawn with, so both surfaces print the same key.

**Tech Stack:** Rust (tiny-skia, png, serde, ratatui: existing), TypeScript function hooks (Node ≥ 22, `node --test`), Python 3 harness. No new dependency.

**Spec:** issue #78; rules for every ticket: #66. Decided by the maintainer on 2026-12-22: charts follow only dark or light, never the six themes' accents; the pane uses dark when it cannot tell; local iTerm2 gets cells by default and `CCTOP_PANE_CHARTS=image` brings pictures back.

## Global Constraints

- Work only in this worktree, branch `fluid-0.12.0`, base `5edb5fa6549fb94ea1de785ed682a4d22e51f82a`. Local commits only: no push, PR, merge or post to GitHub. `(#78)` in every subject, prose subjects (`Charts: …`, `Pane: …`), the session's two attribution lines at the end. Never `git stash`. Do not commit `HANDOVER.md` or `.claude/`.
- The repo is public: no local paths, session ids or email in commits or files.
- Never start Claude Code with a login or a model call. It runs only through `scripts/pane_e2e.py`, at most two panes at once. Do not touch `~/.claude` or `~/.cctop`, or kill a process you did not start. Remove the temporary folders you made, including new `cctop-e2e-*` ones (list before and after; the hundreds of old ones are not yours).
- `make check`, `npm test`, the harness and timing checks run one after the other under `caffeinate -s -i`. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone before blaming a change.
- Every commit passes `make check && npm test`. `tests/wasm_fresh.rs` needs `make wasm` in the same commit as any change under `crates/cctop-charts/src`; `charts.wasm` and `charts.wasm.inputs` go with it.
- Generated files are regenerated, never edited (commands in "Regenerate" below).
- The plugin runs on Claude Code 2.1.332 and later (`npm run typecheck` compiles against that contract). `$.config.list` and the `config.set` event are both in it. Validator rules in `CLAUDE.md` apply (`$` only into top-level functions of `pane.tsx`, no local `h` or `Fragment`).
- Live-terminal checks go into `docs/verification/pane.md` as `Result: pending`, never marked passed.
- No version change; `TESTED_WITH` stays.

**Regenerate** (after Tasks 2, 3 and 4, in the same commit):

```
make wasm
CCTOP_PINS_UPDATE=1 cargo test -p cctop-charts --test render poc_cells_are_pinned
CCTOP_PINS_UPDATE=1 cargo test --test pane_boxes
CCTOP_PINS_UPDATE=1 cargo test --test query_compat
scripts/pane-fixtures.sh
scripts/pane-fixtures.sh fixtures/session-b.jsonl b
scripts/pane-fixtures.sh fixtures/session-d.jsonl d
# and the -c, -r353, -w and -wlive runs in the header of scripts/pane-fixtures.sh
INSTA_UPDATE=always cargo test --workspace    # then strip `assertion_line:` and delete *.snap.new
```

`git diff tests/query_compat.pins` may show `overview` lines only: that JSON changes on purpose (new cells, legend `glyph`). An installed older plugin still reads it, because `fallback_cells` keeps its format and a Raster takes any width-1 character.

## Measured for this plan (Claude Code 2.1.354, in the harness, no login)

A probe copy of the plugin logged `$.config.list()` and drew test colours. These were the riskiest assumptions, and they settle the design.

1. **The theme row.** `$.config.list()` has a row `key: "theme"` with options `auto, dark, light, light-daltonized, dark-daltonized, light-ansi, dark-ansi`. `dark` and `light` report themselves, an unset theme reports `dark`, and **`auto` reports `"auto"`**, not what it resolved to. So `auto` is dark, as decided.
2. **A change of theme.** `/theme` raises `config.set` with `key: "theme"`. Right after `next(e)` `$.config.list()` **still answers the old value**; the result of `next(e)` (`{ value: "dark" }`) is the new one. The hook must use the result, not read the list again.
3. **Raster colours in truecolor** are rounded to 4 bits a channel: `round(v / 17) * 17` (440 of 440 test colours). `#5F87AF` arrives as `#6688AA`.
4. **Raster colours at 256** are the nearest entry of the cube and the grey ramp to that *rounded* colour (438 of 440 by the nearest-entry model with ties to the later entry; the 2 misses are near-neutral greys next to a tie). Claude Code picks 256 or truecolor itself: 256 for `TERM_PROGRAM=Apple_Terminal` without `COLORTERM`, for a plain `xterm-256color`, and inside tmux; truecolor for iTerm2.
5. **Text colours at 256** follow another formula, `round(v / 51)` a channel, not rounded first. A swatch and its chart can therefore land on different entries. Nibbles 0, 1, 3, 4, 7, A, C, D, E, F agree in both; 2, 5, 6, 8, 9, B do not.
6. The eighth blocks `▁▂▃▄▅▆▇█▏▎▍▌▋▊▉` pass the Raster unchanged.

Contrast on the base: `default-dark` `dim` 3.44:1; `default-light` `accent` 4.28, `ok` 3.64, `warn` 2.52, `crit` 4.40. All miss 4.5:1 as text.

## Decisions (Proposed; the maintainer may object)

1. **One RGB value per cell, no depth flag.** Every palette colour is a 12-bit colour (`#RGB` doubled), so truecolor shows it exactly on both surfaces and measurement 4 gives the same 256 entry on both. `cctop run` reduces with the same function as Claude Code (`xterm256`). "Truecolor where known, 256 otherwise" is Claude Code's own choice in the pane and `Caps::detect` in the TUI.
2. **Terminal.app stays on 256.** `Caps::detect` ignores `COLORTERM` when `TERM_PROGRAM=Apple_Terminal`. In the pane Claude Code does this when `COLORTERM` is unset; if a newer Terminal.app sets it, Claude Code sends truecolor and the pane cannot change that. Live item 71 looks at it.
3. **The picture and cell palettes merge.** `Theme::CELLS` goes; `Theme::DARK` and `Theme::LIGHT` serve PNGs, cells and legends. The picture hashes change on purpose. Gradients inside pictures stay as they are (#82 decides).
4. **Shape carries what colour carries**, in the "All terminals" row of the ticket's glyph table only. No braille, sextants, octants or shade characters.

   | Mark | Cells | Legend glyph |
   |---|---|---|
   | default bar, area, reused pill, bar segment | solid with an eighth-block end | `■` |
   | rebuilt, failed, reserve (`crit`) | checker `▚`; a bar's top half step `▖` | `▚` |
   | helper agent's bar (`s1`) | right halves `▐`; top half step `▗` | `▐` |
   | first turn, no call (`dim`) | a low pill: `▄` in the last row, nothing above | none (as today) |
   | auto-compact, budget, spend limit, past 200k, thinking dropped (`warn` lines and marks) | `━` with nothing behind it | `━` |
   | compaction, jump | `┃` from the value to the axis | `●` (jumps, as today) |
   | forecast | every second column, eighth-block tops, the ramp's quietest step | none (as today) |
   | composition segments | a gap of at least 1/8 cell between them; free space is a low track `▁` | `■` |
   | calls per turn | a small bar per turn, eight heights and eight colours | text |

   The heat map's key becomes `turn →   taller = more calls`: on a light theme more calls are darker, so "brighter" would be wrong.
5. **The legend's glyph is in the query object** (`legend[].glyph`), drawn verbatim by both surfaces.
6. **Default themes move where text misses 4.5:1:** `default-dark` `dim` `#7A889A`; `default-light` `accent` and `border_focused` `#14757B`, `ok` `#277749`, `warn` `#866110`, `crit` `#C03837`. The other four themes keep their files. The body panels' composition ramp (`Theme::series`) stays theme-derived: it is not a chart of the overview.
7. **The switch `ITERM_PICTURES` goes.** iTerm2 joins `CELL_TERMINALS`; a switch nobody flips is not kept.
8. **Ramps have eight steps,** interpolated in OKLab, one for `accent` and one for `s1` per variant. #79's warm ramp gets its constants there; a test here proves that sand to red works at 256.

## File Structure

| File | Change |
|---|---|
| `crates/cctop-charts/src/colour.rs` (new) | OKLab, contrast, `ramp`, `twelve_bit`, `xterm256` |
| `crates/cctop-charts/src/theme.rs` | `Palette`, `Theme::{DARK, LIGHT, of}`, ramps |
| `crates/cctop-charts/src/grid.rs` | cell grid with eighths instead of half-pixel grid |
| `crates/cctop-charts/src/kinds/*.rs`, `canvas.rs` | cells redrawn; pictures get a hatch and heights |
| `crates/cctop-charts/src/{lib,spec,wasm}.rs` | `render_cells(…, &Theme)`, `Cell` docs, modes 2 and 3 |
| `src/series.rs` | uses `cctop_charts::colour`, no second OKLab |
| `src/theme.rs`, `themes/default-*.toml` | `palette()`, 256 for Terminal.app, contrast |
| `src/overview.rs`, `src/ui/overview_view.rs` | `Legend.glyph`, `Options.palette`, ASCII map |
| `src/pane_draw.rs`, `src/query.rs`, `src/serve.rs`, `src/main.rs` | `palette` through to the drawings |
| `plugin/hooks/{charts,engine,model,poller}.ts`, `pane.tsx`, `views/overview-charts.tsx`, `views/overview.tsx` | theme read, palettes, glyphs, iTerm2 default |
| `scripts/pane_e2e.py` | `theme` check, light shots, no-tmux runs |
| docs, READMEs, PRD US-006, live items 58, 64, 70, 71 | text |

---

### Task 1: Colours: OKLab, 12-bit palette, ramps

**Files:** create `crates/cctop-charts/src/colour.rs`; modify `theme.rs`, `lib.rs`, `src/series.rs`; tests in `colour.rs` and `theme.rs`.

**Interfaces (produced):**

```rust
// colour.rs, `pub mod colour` in lib.rs
pub fn rgb_to_oklab(c: Rgb) -> [f64; 3];      // moved from src/series.rs unchanged, with
pub fn oklab_to_rgb(lab: [f64; 3]) -> Rgb;    // its private linear/unit/quantise helpers
pub fn contrast(a: Rgb, b: Rgb) -> f64;       // WCAG, moved too
pub fn twelve_bit(c: Rgb) -> Rgb;             // (v + 8) / 17 * 17 a channel: what a Raster shows
pub fn xterm256(c: Rgb) -> (u8, Rgb);         // index and colour a Raster shows at 256
pub fn ramp(from: Rgb, to: Rgb, n: usize) -> Vec<Rgb>; // OKLab steps, each twelve_bit

// theme.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Palette { #[default] Dark, Light }
pub const STEPS: usize = 8;
pub struct Theme { bg, track, fg, dim, accent, ok, warn, crit, s0, s1, s2: Rgb, accent_ramp: [Rgb; 8], s1_ramp: [Rgb; 8] }
impl Theme {
    pub const DARK: Theme; pub const LIGHT: Theme;
    pub fn of(p: Palette) -> &'static Theme;
    pub fn role(&self, role: Role) -> Rgb;
    pub(crate) fn ramp(&self, role: Role) -> &[Rgb; 8];  // S1: s1_ramp, every other role: accent_ramp
    pub(crate) fn quiet(&self) -> Rgb;                   // accent_ramp[0]: the forecast
}
```

`src/series.rs` replaces its own copies with `pub use cctop_charts::colour::{contrast, oklab_to_rgb, rgb_to_oklab};`. Its pinned tests must pass unchanged, which proves the move.

```rust
/// Claude Code rounds a Raster's colour to 12 bits, then (on a 256-colour
/// terminal) takes the nearest entry; of two as near, the later one.
pub fn xterm256(c: Rgb) -> (u8, Rgb) {
    const L: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let c = twelve_bit(c);
    let d = |p: Rgb| {
        let f = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        f(c.0, p.0) + f(c.1, p.1) + f(c.2, p.2)
    };
    let entry = |i: u8| {
        if i >= 232 { let v = 8 + 10 * (i - 232); return (v, v, v); }
        let n = (i - 16) as usize;
        (L[n / 36], L[n / 6 % 6], L[n % 6])
    };
    let mut best = (i32::MAX, 16, (0, 0, 0));
    for i in 16..=255u8 {
        let p = entry(i);
        if d(p) <= best.0 { best = (d(p), i, p); }
    }
    (best.1, best.2)
}
```

Palette constants (checked: 12-bit, contrast on the default backgrounds as RGB / at 256):

| | dark, on `#0E1318` | light, on `#F1F3F6` |
|---|---|---|
| fg | `EEEEEE` 16.1 / 16.1 | `222222` 14.3 / 13.6 |
| dim | `888899` 5.4 / 5.4 | `555566` 6.6 / 6.4 |
| track (no data, not a mark) | `333333` | `CCCCDD` |
| accent, s2 | `44CCCC` 9.6 / 10.8 | `004477` 9.0 / 6.3 |
| ok | `77CC77` 9.5 / 10.8 | `007700` 5.2 / 4.2 |
| warn | `DDAA44` 8.8 / 9.1 | `774400` 7.2 / 5.2 |
| crit | `EE4444` 4.9 / 6.3 | `CC1111` 5.2 / 4.9 |
| s0 | `77AACC` 7.5 / 8.1 | `4477AA` 4.2 / 3.4 |
| s1 | `AA77EE` 5.9 / 6.9 | `7744AA` 5.9 / 4.4 |
| accent ramp, few to many | `007788 338899 4499AA 66AABB 77BBCC 88CCDD AADDEE BBEEFF` | `3388AA 337799 336688 225577 224466 223355 112244 111133` |
| s1 ramp | `8844BB 9955CC AA66CC BB77DD CC99DD DDAAEE EEBBEE FFCCFF` | `AA66DD 9955CC 7744BB 6644AA 443399 332288 221177 110066` |

`bg` is the default theme's background (`0E1318`, `F1F3F6`): it is never painted, so it need not be 12-bit.

- [ ] **Step 1: Write the failing tests.**
  - `colour::tests::xterm256_is_what_claude_code_shows`: measured pairs `(95,95,95)→241, (175,175,175)→248, (8,8,8)→16, (28,28,28)→235, (128,128,128)→102, (148,148,148)→247, (228,228,228)→253, (0,0,95)→17`.
  - `colour::tests::twelve_bit_rounds_as_a_raster`: `(0x5F,0x87,0xAF)→(0x66,0x88,0xAA)`, `(145,71,19)→(153,68,17)`, and idempotent for all 16 levels.
  - `theme::tests::the_palette_is_twelve_bit` (replaces `the_cell_palette_is_xterm_entries`, on purpose): every role, track and ramp colour of both variants equals `twelve_bit` of itself.
  - `theme::tests::ramps_are_oklab_steps`: `ramp(first, last, 8) == constant` for the four ramps.
  - `theme::tests::neighbouring_ramp_steps_stay_distinct_at_256`: for the four ramps, and for `ramp((0xBB,0x33,0x00), (0xFF,0xEE,0x88), 8)` (red to sand), all eight `xterm256` indexes differ and the OKLab lightness of the *reduced* colours moves in one direction.
  - `theme::tests::marks_reach_3_and_text_4_5`: for both variants, as RGB and after `xterm256`: accent, ok, warn, crit, s0, s1, s2 and every ramp step ≥ 3.0; fg, dim, accent, warn (the roles printed as text) ≥ 4.5.
  - `theme::tests::a_swatch_and_its_mark_share_a_256_entry`: a test-local `text256(c)` (level index `(v as f64 / 51.0).round()` a channel) equals `xterm256(c).1` for accent, ok, warn, crit, s0, s1, s2 of both variants.
- [ ] **Step 2:** `cargo test -p cctop-charts` fails to compile (`colour` missing).
- [ ] **Step 3: Implement.** `Theme::CELLS`, `deep`, `empty` and the half-strength `fill` for `dim` go. Until Task 2 redraws them, map the old uses: `fill` and `role` → `role`, `deep` → `quiet`, `empty` → `track`, `heat[step - 1]` → `ramp(role)[2 * step - 1]`. `render_cells(spec, cols, rows, theme: &Theme)` takes the theme and no longer snaps. Callers for now: `Raster::of`, `wasm.rs` and `overview_view.rs` pass `&Theme::DARK`.
- [ ] **Step 4:** Regenerate, `make check && npm test` green. (`tests/pane/overview.test.ts` "the charts' palette…" reads `theme.rs` between `DARK` and `CELLS`: change the end marker to `pub const LIGHT` and set `PALETTE` in `overview-charts.tsx` to the new dark values.)
- [ ] **Step 5: Commit** `Charts: one 12-bit palette, dark and light, with OKLab ramps (#78)`.

### Task 2: The cell grid and eighth blocks

**Files:** rewrite `grid.rs`; the `cells` functions in `kinds/{bars,line,pills,heat,stacked_bar,progress,mod}.rs`; `spec.rs` (`Cell` doc table); `lib.rs`; `crates/cctop-charts/tests/render.rs`; `tests/pane/charts-wasm.test.ts`.

**Interfaces (produced):**

```rust
/// Every character a chart's cells use: block elements and box drawing that
/// all target terminals draw (#78's first row).
pub const GLYPHS: &str = " ▀▄█▌▐▖▗▚▁▂▃▅▆▇▏▎▍▋▊▉━┃";
pub(crate) const RISE: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
pub(crate) const RUN: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

pub(crate) struct Grid { pub cols: usize, pub rows: usize, cells: Vec<Cell> }
impl Grid {
    pub fn new(cols: u16, rows: u16) -> Grid;                           // blank cells
    pub fn put(&mut self, x: usize, row: usize, ch: char, fg: Rgb, bg: Option<Rgb>); // off the grid: no-op
    pub fn rise(&mut self, x: usize, eighths: usize, c: Rgb);           // solid column from the bottom
    pub fn textured(&mut self, x: usize, halves: usize, full: char, half: char, c: Rgb); // checker or stripe column
    pub fn run(&mut self, row: usize, from: usize, eighths: usize, c: Rgb); // solid run from cell `from`
    pub fn into_cells(self) -> Vec<Cell>;
}
```

A full cell is `█` with `fg` and no `bg`, so the shape survives without colour. `bg` is set in two places only: the band's top inside a filled area, and a marker on a one-row pill.

Rules per kind (`h8 = rows * 8`, `f` the clamped fraction):

- **bars:** `n = round(f * h8)`, at least 1 for a value over `y.from`; `rise`. Role `Crit`: `textured('▚', '▖')`, role `S1`: `textured('▐', '▗')` with `max(1, round(f * rows * 2))` half steps. An `over_200k` marker: `━` in the row above the bar's top, or in the top cell of a bar that fills the chart.
- **line:** the area is `rise(round(frac * h8))` per column centre. A later series is a band of `max(1, round(…))` eighths whose top never sits on a cell edge while the area is higher (`b % 8 == 0` → `b - 1`), drawn `RISE[b]` over `bg = area colour` when the area fills that cell, with no `bg` otherwise. Forecast: even columns only, `rise` in `quiet()`. Threshold: `━` on odd columns at `row_of(f, rows)`, `bg` none. Markers but `now`: `┃` from the marker's row to the bottom.
- **pills:** `Ok` and other solid roles `█` in every row; `Crit` `▚` in every row; `Dim` `▄` in the last row only. A `thinking_dropped` marker: `━` in the top row; on a one-row chart `▀` in `warn` over `bg = the pill's colour`.
- **heat:** cell row `r` holds series `s` with `s * rows / series` = `r` (several share a row in the one-row form: the largest value of each turn wins). `level = clamp(ceil(f * 8), 1, 8)`, glyph `RISE[level]`, colour `ramp(role)[level - 1]`; no calls: blank. `failed`: `▚`.
- **stacked_bar:** in `cols * 8` eighths. A segment starts on the next whole cell and ends at `round(b * W)`, at least half a cell in; an end on a cell edge draws `▉`. `Dim`: `▁` in `track`. `Crit`: `▚` whole cells to its end. Anything after the last segment: `▁`.
- **progress:** `n = floor(f * W)`, at least 1 for `f > 0`; `run`; the cells after it `▁` in `track`.

- [ ] **Step 1: Write the failing tests** in `tests/render.rs` (new helper `glyphs(&[Cell], cols) -> String`, one line a row):
  - `bars_step_in_eighths_upwards`: an axis 0 to 64 at 8 rows with values 1..=8 gives bottom-row glyphs `▁▂▃▄▅▆▇█`; value 9 is `█` with `▁` above it.
  - `runs_step_in_eighths_sideways`: `progress` over 0 to 80 at 10 columns with x = 1..=8 starts `▏▎▍▌▋▊▉█`; the rest is `▁`.
  - Inline snapshots `eighths_up` and `eighths_sideways` of those two charts ("Snapshots show bars with eighth steps in both directions").
  - `cells_use_only_portable_glyphs` (replaces `cells_use_the_four_glyph_forms_in_the_xterm_palette`): over `every()` fixture, both palettes, at its own size and at 1 row: every `ch` in `GLYPHS`; every colour equals `twelve_bit` of itself; `' '` has no colours; never `Theme::bg`; at most 64 distinct (fg, bg) pairs over all charts (Claude Code holds 1,024).
  - `a_mark_is_told_apart_without_colour`: compare `glyphs` only. Bars of one height with role none, `Crit`, `S1` and with `over_200k` give four different columns. Pills `Ok`, `Crit`, `Dim` and with a marker give four, at 2 rows and at 1. Heat levels 1 to 8 and `failed` give nine. In a line chart the area, the band's top, the forecast, the threshold and a compaction each have a glyph or column pattern of their own. In a composition of five segments the gaps are countable: the number of runs equals the number of segments.
  - `the_free_space_is_no_mark`: free cells are `▁` in `track`.
  - `cells_in_one_row_show_every_tool`: six heat series at 1 row paint every turn that has a call.
  - `degenerate_specs…` runs for both palettes.
  - `charts-wasm.test.ts`: the glyph assertion reads the allowed code points from the `GLYPHS` literal in `lib.rs`.
- [ ] **Step 2:** Run `cargo test -p cctop-charts`: `bars_step_in_eighths_upwards` fails, the bottom row is `▄▄▄▄▀▀▀▀`-like half blocks.
- [ ] **Step 3: Implement** the grid and the seven kinds. Snapshots `cells_*.snap` change from `pixels_text` (half-pixel letters) to `cells_text`: the glyph rows, then one row of colour letters per glyph row (`fg`, and `bg` where set), then the key of letters.
- [ ] **Step 4:** Regenerate. Read every changed snapshot by eye. `make check && npm test` green.
- [ ] **Step 5: Commit** `Charts: eighth blocks, and a shape for every mark (#78)`.

### Task 3: Pictures in both palettes, with the same shapes

**Files:** `canvas.rs`, `kinds/{bars,pills,heat,stacked_bar}.rs` (`picture`), `wasm.rs`, `tests/render.rs`.

**Interfaces:** `Canvas::hatch(&mut self, path: Path, colour: Rgb, angle: Hatch)` with `enum Hatch { Checker, Stripe }`: strokes lines of 1.5 u, 4 u apart, through the existing `mask`/`fill_masked`. wasm `mode`: 0 PNG dark, 1 cells dark, 2 PNG light, 3 cells light, anything else refused (`len` 0).

- [ ] **Step 1: Failing tests.** `pictures_tell_marks_apart_without_colour`: render bars, pills and heat with every colour of the theme set to one grey (a `Theme` built in the test) and assert that the `Crit`, `S1` and `Dim` marks' pixels differ from the default mark's. `heat_pictures_grow_with_the_calls`: painted pixels of a cell rise from level 1 to 8. `the_light_picture_differs_from_the_dark_one` for every fixture. `wasm::tests::mode_3_is_the_light_cells`: `draw(k, json, 10, 3, 1, 3) == encode_cells(render_cells(…, &Theme::LIGHT))`, `mode 2` is a PNG, `mode 4` is `None`. `picture_hashes_at_1x` gets a light half.
- [ ] **Step 2:** Run: the grey bars are equal, `mode 3` is `None`.
- [ ] **Step 3: Implement.** `Crit` marks and the reserve are hatched `Checker`, `S1` bars `Stripe`, `Dim` pills are the lower third, heat marks have height `level / 8` of the band from its bottom. `png_bound` and the 2 MiB tests must still pass.
- [ ] **Step 4:** Regenerate, `make check && npm test`, then `cargo test -p cctop-charts --release` (30 ms budget, run alone). **Step 5: Commit** `Charts: pictures in the light palette, marks told apart by shape (#78)`.

### Task 4: The legend names its glyph

**Files:** `src/overview.rs` (`Legend`, `legend()`, call sites at 474-479, 612-640, 936-947, 1065-1073, 1262-1272), `src/ui/overview_view.rs` (`key_lines`, `legend_lines`, `spend_key`), `plugin/hooks/views/overview-charts.tsx` (`Legend`, `legendOf`, `keyLines`, `legendItems`, `spendKey`), tests in all three.

**Interfaces:** `pub struct Legend { pub role: Role, pub text: String, pub glyph: char }` (serialised as a one-character string). `legend(role, text)` gives `■`, `legend_as(role, glyph, text)` the rest: reserve, `cache rebuilt`, `rebuilt`, `failed` → `▚`; `with a helper agent` → `▐`; budget, spend limit, `past 200k`, `thinking dropped` → `━`. TS: `Legend = { role; text; glyph }`, `legendOf` falls back to `■`.

- [ ] **Step 1: Failing tests.** Rust `legend_glyphs_are_what_the_chart_draws`: for fixtures B, D, R and T, each legend entry with a swatch and a glyph other than `■` occurs in `render_cells` of its chart in that role's colour. TS `the key's glyphs come from the query`: a legend `{role: 'crit', text: 'failed', glyph: '▚'}` prints `▚ failed`; one without `glyph` prints `■`. `src/overview.rs`: the heat key is `turn →   taller = more calls`.
- [ ] **Step 2:** Fails to compile / prints `■`. **Step 3: Implement,** and change the wording in `docs/query.md` and `docs/metrics.md`'s source if it is named there (`git grep -n "brighter"`). **Step 4:** Regenerate; the row-identity tests in `tests/pane/overview-charts.test.ts` stay green on both sides. **Step 5: Commit** `Overview: the key shows the shape of its mark (#78)`.

### Task 5: The TUI: dark or light, 256, NO_COLOR, ASCII

**Files:** `src/theme.rs`, `src/ui/overview_view.rs`, `themes/default-dark.toml`, `themes/default-light.toml`, `src/series.rs` (tests), `tasks/design-dashboard-v2/series-ramp.mjs`, `tasks/prd-cctop-dashboard-v2.md` §5.2.

**Interfaces:**

```rust
impl Theme {
    /// The charts' palette: light when the theme's background is.
    pub fn palette(&self) -> cctop_charts::Palette; // OKLab lightness of source_bg >= 0.5; Color::White and Gray light; any other named colour dark
}
fn ascii(ch: char) -> char; // overview_view.rs
// ' '→' ', ▁▂▃→'_', ▄▅▆→'=', ▇█▋▊▉→'#', ▏▎▍▌→'|', ▚→'%', ▐▖▗→':', ━→'-', ┃→'!', ▀→'"', ■→'#', ●→'*'
```

`cell_color` at 256 colours returns `Color::Indexed(xterm256(c).0)`; `to_256` stays for the theme's own colours. `chart_rows` and `role_color` use `Theme::of(t.palette())`. The context figure uses `role_style(t, Role::Accent)`, as the pane does. `Caps::detect`: `truecolor` is false when `TERM_PROGRAM` is `Apple_Terminal` and `TMUX` is unset (and `colors256` true).

- [ ] **Step 1: Failing tests.**
  - `bundled_themes_pick_a_palette`: `default-light` light, the other five dark; `bg = "white"` light, `"black"` and `"reset"` dark; unchanged by `for_caps`.
  - `the_default_themes_text_is_readable`: fg, dim, accent, ok, warn, crit of `default-dark` and `default-light` ≥ 4.5:1 on their `bg`. Fails on dim 3.44.
  - `terminal_app_stays_on_256`: `TERM_PROGRAM=Apple_Terminal`, `COLORTERM=truecolor` → `!truecolor && colors256`; the same with `TMUX` set → truecolor; iTerm2 with `COLORTERM` → truecolor.
  - `a_cell_is_the_same_256_entry_as_in_the_pane`: for every palette colour `cell_color` at 256 is `Indexed(xterm256(c).0)`.
  - `charts_follow_dark_or_light_only`: the chart spans for `nord` equal those for `default-dark`; those for `default-light` do not.
  - `no_color_charts_keep_their_shapes`: with `mono` every span of `rows()` at 80 and 122 columns has `fg` and `bg` `Reset` or none, and the glyphs equal the truecolor run's.
  - `ascii_charts_are_ascii`: with `ascii` every character of the overview is ASCII; rebuilt and reused pills differ.
  - `charts_are_the_cells_the_renderer_draws` runs for both default themes.
- [ ] **Step 2:** Run, see them fail. **Step 3: Implement** with the theme values of decision 6. The accent of `default-light` feeds the series ramp: change it in `series-ramp.mjs`, run `node tasks/design-dashboard-v2/series-ramp.mjs`, paste the row into PRD §5.2 (`#778B8D #346568 #003F45`, 15.1 / 13.8) and into the pins and inputs in `src/series.rs`.
- [ ] **Step 4:** `make check && npm test`, `make site`. **Step 5: Commit** `Run: charts follow a dark or light theme, readable without colour (#78)`.

### Task 6: `palette` through the query and the engine

**Files:** `src/overview.rs` (`Raster::of(spec, cols, rows, palette)`, `at_default(spec, palette)`, `Options.palette`), `src/pane_draw.rs`, `src/query.rs`, `src/serve.rs`, `src/main.rs`, `src/ui/overview_view.rs` (`build`), `tests/{pane_boxes,serve,query_overview}.rs`, `docs/{query,serve}.md`.

**Interfaces:**

```rust
pub struct Drawn { …, pub palette: Palette }                                   // always written
PaneDraw::new(columns: u16, cell: Option<CellPx>, frames: u8, palette: Palette)
frames(before, after, cols, rows, n, palette)
pub struct Want { …, #[serde(default)] pub palette: Palette }
pub type Draw = (u16, Option<CellPx>, u8, Palette);
round.drawn_for = {"columns", "cell", "palette"}
Answers::round(verbs, max_turns, draw, palette)                                // Options.palette for fallback_cells
answer_round_drawn(state, verbs, max_turns, palette, draw)                     // and overview_drawn, answer_drawn
cctop query … --palette dark|light    // global, value_parser ["dark", "light"], default dark
```

Nothing with `serve` or `--columns` has been released, so an engine or binary that has one but not `palette` does not exist outside this branch: no second capability check.

- [ ] **Step 1: Failing tests.** `pane_draw`: `a_light_palette_draws_light_cells_and_pictures` (cells equal `Raster::of(…, Light)`, the PNG equals `render_rgba(…, &Theme::LIGHT)`). `serve`: `parse_control` reads `"palette":"light"`, defaults to dark, refuses `"blue"`; `a_new_palette_sends_every_picture_again` with `drawnFor.palette` `light`. `tests/query_overview.rs`: `--palette light` changes `drawn.cells`, `fallback_cells` and nothing else in the answer; without it the output equals `--palette dark`. `tests/pane_boxes.rs`: each box also pins `sha256_light`.
- [ ] **Step 2–4:** Fail, implement, regenerate the pins, `make check && npm test` (`charts-wasm.test.ts` compares `sha256_light` with wasm mode 3). **Step 5: Commit** `Query, serve: charts in the palette the pane asks for (#78)`.

### Task 7: The pane learns the theme

**Files:** `plugin/hooks/charts.ts`, `engine.ts`, `model.ts`, `poller.ts`, `pane.tsx`, `views/overview-charts.tsx`, `views/overview.tsx`; `tests/pane/harness.ts` (`config.list`, `config.fail`), `charts.test.ts`, `engine.test.ts`, `poller.test.ts`, `reducer.test.ts`, `overview.test.ts`, `overview-charts.test.ts`, `pictures.test.ts`, `engine-pane.test.ts`, new `palette.test.ts`.

**Interfaces:**

```ts
// charts.ts
export type Palette = 'dark' | 'light';
/** Claude Code's `theme` value: any `light…` is light; `auto`, which names no side, and anything else is dark. */
export function paletteOf(theme: unknown): Palette { return typeof theme === 'string' && theme.startsWith('light') ? 'light' : 'dark'; }
Drawn.palette: Palette                       // drawnOf: missing → 'dark'
ChartRenderer.png(spec, cols, rows, cell, palette); .cells(spec, cols, rows, palette)   // wasm mode + (light ? 2 : 0)
chartCells(renderer, chart, cols, rows, palette)
nativePicture(job, mode, cell, palette); drawPicture(renderer, job, mode, cell, palette); pictureKey(job, mode, cell, palette)
// model.ts
Model.palette: Palette  ('drawn', initially 'dark'); action { type: 'charts.palette'; palette }   // same value: same model
DrawnFor = { columns; cell; palette }
// engine.ts: Want.palette, written last by wantText; drawnForOf reads it
// overview-charts.tsx
export const PALETTES: Record<Palette, Record<string, string>>   // replaces PALETTE
OverviewChartsInput.palette: Palette
```

In `pane.tsx`:

```ts
// Claude Code's theme, as `/config` lists it. `auto` says only "auto": dark.
async function readPalette($: EngineInterface): Promise<void> {
  try {
    const row = (await $.config.list()).find((r) => r.key === 'theme');
    setPalette($, paletteOf(row?.value));
  } catch (err) {
    if (!paletteFailureLogged) { paletteFailureLogged = true; $.ui.log(`cctop: theme unreadable, charts for a dark one: ${String(err)}`, { to: 'debug' }); }
  }
}
function setPalette($: EngineInterface, palette: Palette): void {
  if (model.palette === palette) return;
  chartsQuery = true;                       // polling: the overview again, drawn in it
  apply($, { type: 'charts.palette', palette });
  updateMarker($);
  poller?.reschedule();                     // the engine: the want says so
  if (overviewShown(model)) scheduleCharts($);
}
// register: `/theme` and `/config`. The list still has the old value here, so the answer is what counts.
on('config.set', { key: 'theme' }, async ($, e, next) => {
  const result = await next(e);
  if (result.deny === undefined) setPalette($, paletteOf(result.value));
  return result;
}).catch(($, e, next) => next(e));
```

`readPalette` runs un-awaited at `session.start` and at the start of `openPane` (another session may have changed the theme). `refreshCharts`' "drawn for another want" test compares `palette` too; on that path the pictures on screen stay until the engine's new ones arrive. `verbArgs` adds `--palette <p>` beside `--columns`. The marker's `charts` gains `palette`. `PALETTE.accent` in `pane.tsx` (view bar), `views/overview.tsx` (nudge) and the title figure becomes `PALETTES[palette].accent`.

- [ ] **Step 1: Failing tests.**
  - `paletteOf`: table over the seven options, `undefined`, `7`, `custom:x`.
  - `PALETTES` equals `Theme::DARK` and `Theme::LIGHT` in `theme.rs`, role by role (extends "the charts' palette is…"); no other hex colour in `views/`.
  - `palette.test.ts`, booted: theme `light` → the want carries `"palette":"light"` and the marker says `light`; `auto`, no row and a rejected `config.list` → `dark`, one debug line at most, nothing in the transcript.
  - A `config.set` whose `next` answers `{ value: 'light' }` while the fake's list still says `dark` → light. One answered `{ deny }` changes nothing. The hook returns `next`'s result.
  - Engine: after a change, drawings with `drawnFor.palette: 'dark'` are not drawn, the light round is, with 0 wasm calls. Polling: one overview query with `--palette light`; `nativePicture` refuses a dark drawing for a light pane.
  - `the wasm draws the light cells the Rust side wrote`.
- [ ] **Step 2–4:** Fail, implement, `npm run typecheck && npm test && claude plugin validate --strict ./plugin`, `make check`. **Step 5: Commit** `Pane: charts follow Claude Code's dark or light theme (#78)`.

### Task 8: iTerm2 draws cells by default

**Files:** `plugin/hooks/charts.ts`, `tests/pane/{charts,charts-docs}.test.ts`, `README.md`, `plugin/README.md`, `tasks/prd-cctop-mod-pane.md` (lines 34, US-006 step 4 and its "Changed by" note, US-007's description, §8), `docs/verification/pane.md`.

- [ ] **Step 1: Failing tests.** `charts.test.ts`: rows `['local iTerm2', {termProgram: 'iTerm.app', term: 'xterm-256color'}, 'unknown', 'cells', 'terminal']` and `['iTerm2, pictures asked for', {override: 'image', termProgram: 'iTerm.app'}, 'unknown', 'image', 'override']`, the same through `config: 'image'`; `needsProbe` false for both; the `opts` column and the `ITERM_PICTURES` test go. Booted with `TERM_PROGRAM=iTerm.app` the marker says `{mode: 'cells', why: 'terminal'}`, and with `CCTOP_PANE_CHARTS=image` `{mode: 'image', why: 'override'}`. `charts-docs.test.ts`: iTerm2 joins `CELL_NAMED`; both READMEs contain `` `CCTOP_PANE_CHARTS=image` brings the pictures back on iTerm2 ``; the PRD's step 4 reads "Apple_Terminal, vscode or iTerm.app in `TERM_PROGRAM` → cells", without the iTerm2 image clause.
- [ ] **Step 2:** Fails: `image`. **Step 3: Implement:** `CELL_TERMINALS = ['Apple_Terminal', 'vscode', 'iTerm.app']`; remove `ITERM_PICTURES` and the `opts` parameter of `chartsChoice` and `decideCharts`. The PRD keeps its history: "Changed by #78 (2026-12-22): local iTerm2 is cells; `CCTOP_PANE_CHARTS=image` brings the pictures back. This reverses US-006's first ruling." Live items 58 (already forces pictures) and 64: 64's setup gains `CCTOP_PANE_CHARTS=image`.
- [ ] **Step 4:** `npm run typecheck && npm test`. **Step 5: Commit** `Pane: cells by default on iTerm2, pictures on request (#78)`.

### Task 9: The harness proves it in the real pane

**Files:** `scripts/pane_e2e.py`.

- `Pane(…, theme="dark", tmux=True)`: `theme` goes into `config/.claude.json`; `tmux=False` leaves `TMUX` and `TMUX_PANE` out of `run.sh`, so Claude Code takes `TERM_PROGRAM` at its word. The terminal is still tmux and its screen can be captured.
- `to_html(ansi, light=False)`: the light page has background `#F1F3F6` and ink `#1A212C`. `shot` gets `--theme dark|light`.
- `pictures --preset iterm-default`: `TERM_PROGRAM=iTerm.app`, `tmux=False`, no override; expects 0 pictures on the wire and the marker `cells, terminal`. The existing `iterm` preset covers `CCTOP_PANE_CHARTS=image`.
- New `theme` command, one pane after the other:
  1. For `dark` and `light`, at 256 colours (tmux) and in truecolor (`TERM_PROGRAM=iTerm.app`, `tmux=False`): open the Overview; the marker's `charts.palette` is right; every foreground colour of a block or box glyph right of the divider is in that palette (at 256: its `xterm256` entries); the set seen has at least 5 colours; no legend swatch has a colour its palette lacks; nothing broken in the log.
  2. Start with `auto`: palette `dark`. Then `/theme`, choose the light mode, Enter: within 10 s the marker says `light` and the chart colours are the light ones, without a restart, with 0 wasm calls in the charts trace.
  The palettes are read from `theme.rs` by regex, so there is no third copy.
- `cells` identity: `check` compares the pane's chart rows at 140 columns with the glyph rows of `cctop query overview --columns <body>` decoded from `drawn`.

- [ ] **Step 1:** Add the `theme` command and run it against the base binary and plugin (`--tree` a `git worktree` of the base in the scratch folder, removed afterwards): it must fail (no palette in the marker). **Step 2:** Run it here: ok in all runs. **Step 3: Commit** `Harness: the pane's charts in a dark and a light theme (#78)`.

### Task 10: Docs and live checks

- `docs/claude-code-panels.md`: measurements 1 to 5 above, with the version.
- `docs/query.md`: `--palette`, `legend[].glyph`, `drawn.palette`, the heat key. `docs/serve.md`: `palette` in the want and `drawnFor`.
- READMEs: charts follow a dark or light theme; `auto` counts as dark; `cctop run` decides by its theme's background.
- `CLAUDE.md`, "Rules that are easy to break": chart colours are 12-bit and come from `Theme::DARK` / `Theme::LIGHT`; a new one must pass the contrast and 256-entry tests; cells use `GLYPHS` only.
- `docs/verification/pane.md`, both `Result: pending`, with the harness readings as "Automated reading":
  - **70. Local iTerm2 draws cells, and pictures on request** (#78): default, then `CCTOP_PANE_CHARTS=image`; eighth blocks without seams or gaps.
  - **71. The charts on a light theme and in Terminal.app** (#78): `/theme` to light and back with the pane open; `auto` on a light terminal shows the dark palette (known limit); Terminal.app: `echo $COLORTERM`, and whether colours look right in the pane and in `cctop run`; `NO_COLOR=1 cctop run`.
- [ ] `make site`, `make check && npm test`. **Commit** `Docs: chart palettes, glyphs and live checks 70 and 71 (#78)`.

### Task 11: Verify the whole

Under `caffeinate -s -i`, in this order:

1. Side by side: `cargo build --release`; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npm run typecheck`; `claude plugin validate --strict ./plugin`.
2. One after the other: `cargo test --workspace`; `npm test`; `cargo test -p cctop-charts --release`; `python3 scripts/pane_e2e.py check`; `… theme`; `… pictures --preset kitty`; `… pictures --preset iterm`; `… pictures --preset iterm-default`; `… quiet --seconds 60`.
3. `NO_COLOR=1` in a pty: extend `tests/tui_pty.rs` with `no_color_writes_no_colour`: the real binary on fixture B writes no `38;`, `48;`, `3x` or `4x` colour SGR and does write `█`.
4. Shots for the reviewer at 140 and 180 columns, dark and light, cells; look at each one.
5. `git status`: nothing stray, no `*.snap.new`, no new `cctop-e2e-*` folder.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Snapshots show bars with eighth steps in both directions | `bars_step_in_eighths_upwards`, `runs_step_in_eighths_sideways` and snapshots `eighths_up`, `eighths_sideways` (Task 2) |
| Neighbouring ramp steps stay distinct after conversion to 256 colours | `neighbouring_ramp_steps_stay_distinct_at_256`, on the conversion measured in Claude Code (Task 1) |
| Marks 3:1 and text 4.5:1 on the default dark and light themes | `marks_reach_3_and_text_4_5` (Task 1), `the_default_themes_text_is_readable` (Task 5) |
| No chart relies on colour alone; `NO_COLOR` works in the TUI | `a_mark_is_told_apart_without_colour` (2), `pictures_tell_marks_apart_without_colour` (3), `no_color_charts_keep_their_shapes` (5), `no_color_writes_no_colour` in a pty (11) |
| TUI and pane still draw identical cells | `charts_are_the_cells_the_renderer_draws` for both themes, `pane-boxes.json` hashes for both palettes against the wasm, `a_cell_is_the_same_256_entry_as_in_the_pane`, the harness's `check` and `theme` (5, 6, 9) |
| Local iTerm2 draws cells by default, `CCTOP_PANE_CHARTS=image` brings pictures back | the table and booted tests of Task 8; `pictures --preset iterm-default` (0 pictures) and `--preset iterm` (pictures) in the real pane |

## Risks

- **The look is new and nobody has approved it.** Textures and the low `▁` track differ from the POC 8 board. The seven redesigns (#79 and on) build on these glyphs; the shots of Task 11 are for the maintainer.
- **Seams.** Some fonts leave hairlines between eighth blocks. Only a person at a terminal can see it (item 70).
- **`auto` on a light terminal** gets the dark palette. On white, `#44CCCC` reaches about 2:1. Decided; documented in the READMEs.
- **Custom and other bundled themes** are not contrast-tested (nord's background is lighter than `default-dark`'s).
- **Text and Raster round differently.** A palette colour added later must pass `a_swatch_and_its_mark_share_a_256_entry`.
