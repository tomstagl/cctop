# The Overview on One Turn Axis: Implementation Plan (issue #79)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Overview says the main thing first: the coach's nudge as a band, then context, cost, cache and tools on one shared turn axis in warm colours, one short sentence each. 37 rows at most at 62 columns, 27 at 105, identical in the TUI and the pane.

**Architecture:** `src/overview.rs` gains a `page` beside the five charts it has: four chart specs over the same slots (the newest turns that fit, and one grey column for all older ones), every word already written. `src/ui/overview_view.rs` holds the geometry and draws the page; `plugin/hooks/views/overview-page.tsx` is its twin. Today's five charts stay in the object and become the detail behind each chart, one press away. `cctop` draws the boxes of the screen that is open (`page`, or one detail).

**Tech stack:** Rust (existing crates), TypeScript function hooks, Python harness. No new dependency.

**Spec:** issue #79 (look decided 2026-12-19; placement, keys, wide view and long sessions decided 2026-12-23); rules: #66. Wide drawing: `tasks/design-pane-sections/wide.mjs`, layout A (`beside`). The narrow drawing is the sketch in the ticket.

## Global constraints

- Work only in this worktree, branch `fluid-0.12.0`, base `c428826`. Local commits only: no push, PR, merge or post. `(#79)` in every subject, prose subjects, the session's two attribution lines. Never `git stash`. Do not commit `HANDOVER.md` or `.claude/`.
- The repo is public: no local paths, session ids or email in commits or files.
- Claude Code runs only through `scripts/pane_e2e.py`: no login, no model call, at most two panes at once. Do not touch `~/.claude` or `~/.cctop`, or kill a process you did not start. Remove the temporary folders you made.
- `make check`, `npm test`, the harness and timing checks run one after the other under `caffeinate -s -i`. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Every commit passes `make check && npm test`. A change under `crates/cctop-charts/src` carries `make wasm` in the same commit.
- Generated files are regenerated, never edited.
- The plugin runs on 2.1.332 and later (`npm run typecheck`). Validator rules in `CLAUDE.md` apply.
- Live-terminal checks are added as `Result: pending`, never marked passed.
- No version change. `query overview`'s existing fields keep their names, types and values: installed plugins read them.

## Decisions this plan makes (Proposed; the maintainer may object)

The ticket leaves these open. Each is the smallest reading that fits its text.

1. **"One press away" is today's overview.** In the pane a press on a chart's number opens that chart's section as it is today; `0` goes back. In `cctop run` a second `1` swaps body 1 to today's whole overview, a third swaps it back; keys `2` to `6` keep their bodies, because the ticket changes only the body behind `1`.
2. **Numbers on the page:** `1: Context`, `4: Cost`, `3: Cache`, `6: Tools`, and in the last lines `2: Limits` and `5: Work`. In the pane each is a plain Button with that `hotkey`; `4` opens spend and cost per turn, `2` and `5` the dashboard's rows for those bodies. The docked pane does not read hotkeys (`docs/claude-code-panels.md` §5.5): there they are pressed with the pointer, or `tab` and Enter. The docs must not promise that typing them works.
3. **The band shows the coach's words as they are**, `headline` and `saving`. The coach gives savings in tokens (`~8.16M/turn`), so the band says `saves ~8.16M/turn`, not dollars. Dollars belong to #88 and #93. A saving that does not start with `~` is printed as it is. Colour by class: NOW red, NEXT yellow, LATER accent.
4. **Buttons:** `p` fills the prompt box with the nudge's first fillable text (`fillTexts`, else `fixPrompt`) through `CoachActions.fill`, which never sends and never replaces a draft; it is left out when the nudge has none. `s` is `CoachActions.snooze`. `w` opens the Coach view, which explains the nudge in full.
5. **Axis tops:** context `nice_ceil` of the highest value shown, at most the window; cost the highest value shown. The `300k` line is drawn only when it is inside the axis.
6. **Amber bars** are the turns at or past `CTX_SIZE`'s watch value (300k), each with a `•` on top; **red bars** (checker) are the turns inside `CTX_HEADROOM`'s act value before auto-compact.
7. **The grey column** is the mean of the older turns: context, cost of the priced ones, calls per turn per tool, and for the cache the share of older turns that were reused (its height). It never carries a failure or rebuild mark, and its readout says it is an average.
8. **Tools:** the three most used tools of the whole session and `Other`; four tools are shown by name. Totals count the whole session.
9. **The cost sentence** is the worse of today's `spend` and `cost_per_turn` verdicts, `cost_per_turn` on a tie. A Good chart never has a `Do:`.
10. **An older `cctop`** sends no `page`: the pane then draws today's overview unchanged (that renderer stays, for the details).
11. **`git push is still open`** in the sketch is not in the tool verdict's facts. The coach's band covers denials; the tools line does not. #89 owns solved and open failures.
12. **The light palette's warm ramp has fewer steps.** Measured on the crate's own `ramp`, `xterm256` and `contrast`: on the light background no ramp from a sand (`#88` or more red) to a red end has eight steps that stay apart at 256 colours and reach 3:1. On dark, `#EEDDAA` to `#DD3322` passes every rule. Height carries the value on both.

## Geometry (one definition, two twins)

`inner = columns - 2`, one cell of margin on each side. `GUTTER = 9` (`3: Cache` and a gap), `RIGHT = 5` (`300k`, `97%`, totals).

| Form | Cells a turn | Slots | Context / cost rows |
|---|---|---|---|
| `Narrow`, under 60 | 2 | `(inner - 14) / 2` | 1 / 1 |
| `Stacked`, 60 to 99 | 3 | `(inner - 14) / 3` | 5 / 5 |
| `Beside`, 100 and up | 4 | `(inner - 15 - words) / 4`, `words = min(48, 31 + max(0, inner - 103) / 4)` | 6 / 5 |

At least 1 slot. Slots: 62 → 15, 80 → 21, 99 → 27, 105 → 14, 122 → 17, 190 → 31.

With `n` turns and `s` slots: `n <= s` shows all; `n > s >= 2` shows one fold and the newest `s - 1`; `s = 1` shows the newest alone.

**Rows, `Stacked`:** band 3, blank, buttons, blank (6) · context title, sentence, 5 rows, blank (8) · cost title, sentence, 5 rows, axis, blank (9) · cache strip, sentence, blank (3) · tools 4, sentence, blank (6) · turn line, limits line (2) = **34**, and a key row when a mark needs one = **35**.

**Rows, `Beside`:** band block 6 · context 6, blank (7) · cost 5, axis, blank (7) · cache 1, tools 4, blank (6) · one last line = **27**. Words beside: context title, sentence in at most 3 rows, `About 12 turns left`; cost title, sentence in at most 3 rows, the key in at most 2; cache and tools sentences together at most 5 rows. The last line has the turn on the left, clipped, and the limits and `5: Work` on the right.

**`Narrow`:** band and buttons without blank rows, then per chart its title, sentence and one row.

While a workflow run is live the pane's strip takes the place of the blank row under the buttons, or stands first when there is no band. The blank row the pane draws today above the charts goes. The TUI has its strip in the header.

## File map

| File | Change |
|---|---|
| `crates/cctop-charts/src/{spec,theme,lib}.rs`, `kinds/{mod,bars,pills,heat}.rs`, new `kinds/turn_area.rs` | `Role::Warm`, `ChartSpec.fold`, `Kind::TurnArea`, `•` |
| `src/verdict.rs`, `src/copy_docs.rs`, `docs/verdicts.md` | `Brief`: the short sentences |
| `src/overview.rs` | `Page` and its builder |
| `src/ui/overview_view.rs`, `src/ui/dashboard.rs`, `src/dashboard.rs`, `src/app.rs`, `src/ui/state.rs` | geometry, the page's rows, `1` twice |
| `src/pane_draw.rs`, `src/query.rs`, `src/serve.rs`, `src/main.rs`, `src/mcp.rs` | boxes per screen, `--body`, `want.body` |
| new `plugin/hooks/views/overview-page.tsx`; `overview.tsx`, `overview-charts.tsx`, `index.ts`, `model.ts`, `poller.ts`, `engine.ts`, `charts.ts`, `pane.tsx` | the page, the band, the details |
| `tests/pane_boxes.rs`, `tests/query_compat.rs`, `tests/query_overview.rs`, `tests/serve.rs`, new `tests/pane/overview-page.test.ts` | tests |
| `scripts/pane-fixtures.sh`, `scripts/pane_e2e.py`, `docs/*`, READMEs, `site/`, `docs/verification/pane.md` | fixtures, harness, docs |

---

### Task 1: Charts: warm colours, a grey column, the smooth context

**Interfaces**

```rust
// spec.rs
pub enum Kind { /* existing */ TurnArea }      // "turn_area": columns in cells, a smooth area as a picture
pub enum Role { /* existing */ Warm }          // "warm": the ramp where a kind has steps, else its calm step
pub struct ChartSpec {
    /// The slot that stands for all older turns: drawn plain and grey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold: Option<f64>,
}
// theme.rs
pub warm_ramp: [Rgb; STEPS],   // Theme::role(Role::Warm) = warm_ramp[1]
// lib.rs
pub const GLYPHS: &str = "… ━┃•";
```

- `bars`: a `Warm` point takes the ramp step of its height; the fold's column is a solid `dim` rise whatever its role.
- `turn_area` cells: columns in the point's role (`Warm` flat, `Warn` solid, `Crit` checker), threshold lines as `━` only in cells no column covers, a marker `past_watch` as `•` in the row above the column, or in the column's last cell on its colour when it fills the chart. Picture: the area through the slots' centres with `line.rs`, the fold as a separate grey bar.
- `pills`: the fold rises to its `y` share in `dim`, so it differs from the first turn's `▄` (a share of 0 shows one eighth). `heat`: series role `Warm` uses the ramp; the fold is `dim` at its level.
- Dark ramp: `ramp((0xEE,0xDD,0xAA), (0xDD,0x33,0x22), 8)`. Light: at least four distinct steps, each at 3:1; start from `#AA7722`, `#AA5522`, `#AA3322`, `#882222`, each used twice, and adjust until the test passes (these four are not measured).

**Tests** (`crates/cctop-charts/tests/render.rs`, `src/theme.rs`)

- [ ] `the_warm_ramp_reads_on_both_backgrounds`: every step 12-bit and at least 3:1 at rgb and 256; dark has 8 distinct 256-entries that darken strictly, light at least 4 that never lighten. Fails: no `warm_ramp`.
- [ ] `the_fold_is_grey_and_plain_in_every_turn_chart`: for `turn_area`, `bars`, `pills`, `heat` with `fold = Some(first x)` and a `Crit` role on that point, the slot's cells all have `fg == theme.dim` and no `▚`; every other slot is identical to the same spec without `fold`.
- [ ] `a_fold_pill_shows_its_share`: `y = 0.5` in one row draws `▄`, `y = 1.0` draws `█`.
- [ ] `turn_area_marks_the_watch_line_without_colour`: 5 rows, values 100, 290, 310, 412 of 500, threshold 300: `•` stands above exactly the last two columns; `━` appears only in cells above shorter columns; no `Warn` colour in the first two columns.
- [ ] `turn_area_at_the_act_line_is_a_checker`: a `Crit` point draws `▚`.
- [ ] `the_turn_axis_is_the_same_in_every_kind`: with one x axis and width, `turn_area`, `bars`, `pills` and `heat` paint the same columns.
- [ ] Extend `every_kind_has_a_fixture`, `degenerate_specs_…`, `label_fields_are_never_drawn`, `picture_hashes_at_1x` and `small_png_stays_under_the_bound` with the new kind. Hashes of the existing kinds must not move.
- [ ] `make wasm`, `cargo test --workspace`, `npm test`. Update the charts' `ascii()` map (`•` → `*`) and `scripts/pane_e2e.py`'s glyph set (it reads `GLYPHS`, so check only). Commit `Charts: a warm ramp, one grey column for older turns, a smooth context (#79)`.

### Task 2: Verdicts: one short sentence per chart

**Interfaces** (`src/verdict.rs`)

```rust
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brief {
    pub level: Level,
    pub text: String,          // stacked: with `todo` at most 53 cells (tools: 44)
    pub side: String,          // beside the chart, 24 cells a row
    pub todo: Option<String>,  // only at Watch and Act: `brief()` drops it at Good
    pub metric_id: &'static str,
}
pub fn context_brief(f: &ContextFacts) -> Brief;
pub fn cost_brief(s: &SpendFacts, c: &CostTurnFacts) -> Brief;
pub fn cache_brief(f: &CacheFacts, last_rebuilt: Option<usize>, cost_usd: Option<f64>) -> Brief;
pub fn tools_brief(f: &ToolFacts) -> Brief;
```

Levels come from the existing `*_from` functions, never computed a second time. Which measure speaks follows the same order as today's sentence.

| Chart | Case | Words |
|---|---|---|
| Context | Act, turns known / not | `Auto-compact in about 3 turns.` / `Auto-compact comes next.` `Do: /compact now.` |
| | Watch, turns / room | `Auto-compact in about 12 turns.` / `Almost full.` `Do: /compact soon.` |
| | Watch, size | `Every call re-reads all of it.` `Do: start fresh soon.` |
| | Watch, MCP | `MCP tools take 40k a call.` `Do: trim them in /mcp.` |
| | Good / capped by the light / no turn | `Plenty of room.` / `350k of 1M used.` / `Nothing in it yet.` |
| Cost | cause: context, Watch / Act | `Now 3× a typical turn.` `Do: /clear between tasks.` / `Do: /compact now.` |
| | cause: helpers / rebuilds | `Helper agents took $5.20.` `Do: narrow their tasks.` / `Cache rebuilds took $2.80.` `Do: keep the cache warm.` |
| | rate, Watch / Act | `$0.50 a minute.` `Do: /clear between tasks.` / `Do: /compact now.` |
| | budget, Watch / Act | `$8.00 of the $10.00 budget used.` `Do: small steps.` / `Do: finish up.` |
| | account limit | `85% of the spend limit used.` `Do: only what matters.` |
| | Good / one turn / nothing / no price | `About $0.60 a turn.` / `One turn so far.` / `Nothing spent yet.` / `No price for this model.` |
| Cache | Good | `97% reused.`, with a rebuild `97% reused. Rebuilt once, in turn 6, for $0.21.` (side `Rebuilt once, in turn 6.`), more `Rebuilt 3 times, last in turn 12.` |
| | Watch / Act | `Only 70% reused.` (side `Too low.`) and by habit `Do: connect MCP servers first.`, `Do: pick the model first.`, `Do: pick the effort first.`, `Do: add a message, don't edit.`, `Do: reply before it expires.`, else `Do: reply within 5 minutes.` |
| | first turn | `The first turn fills it.` |
| Tools | failing | `4 of the last 10 failed.` `Do: tell it why.` |
| | hooks | `Hooks add 0.8 s a turn.` `Do: run them async.` |
| | re-read / reads per edit | `main.rs read 4 times.` (name clipped to 12) / `40 reads for 4 edits.` `Do: grep first.` |
| | Good / none | `140 calls, 2 failed.` / `No tool calls yet.` |

**Tests** (reuse the made-up facts `verdicts_md` enumerates; extract them to `verdict::shapes()` if they are inline in `copy_docs.rs`)

- [ ] `a_good_brief_has_no_do`: for every shape, `level == Good` implies `todo.is_none()`; Watch and Act have one that starts with `Do: `.
- [ ] `briefs_keep_the_verdicts_level`: every shape's level equals its long verdict's; `cost_brief` equals the worse of the two.
- [ ] `briefs_fit_their_rows`: `text` + space + `todo` at most 53 cells (tools 44); `side` + `todo` wrapped at 24 cells takes at most 3 rows for context and cost, and the largest cache plus the largest tools brief at most 5. Include `$125.00 of the $150.00`, 100 % and 12.5 s hooks.
- [ ] `docs_verdicts_md_is_up_to_date`: add a "Short sentences" table; `cargo run -q -- verdicts --md > docs/verdicts.md`.
- [ ] Commit `Verdicts: one short sentence per chart, a Do only when there is one (#79)`.

### Task 3: The page object

**Interfaces** (`src/overview.rs`)

```rust
pub struct Overview { /* existing */ pub page: Page }

pub struct Page {
    pub slots: Vec<Slot>,          // left to right, the same for every chart
    pub charts: Vec<PageChart>,    // context, cost, cache, tools
    pub limits: String,            // "41% of 5 hours, 28% of the week"
    pub limits_short: String,      // "41% of 5h, 28% of week"
}
pub struct Slot { pub x: f64, pub label: String, pub fold: usize, pub readout: String }
pub struct PageChart {
    pub id: &'static str,          // "context" | "cost" | "cache" | "tools"
    pub key: char,                 // '1' '4' '3' '6'
    pub title: &'static str,
    pub figure: String,            // "412k of 1M", "$14.82 so far, at API prices", "97%", "128 calls"
    pub figure_side: String,       // "412k of 1M", "$14.82 at API prices"
    pub aside: String,             // "about 12 turns left", "now $2.33"; may be empty
    pub brief: verdict::Brief,
    pub spec: ChartSpec,
    pub top: String, pub bottom: String,   // "500k" "0", "$2.33" "$0"; empty for cache and tools
    pub limit: Option<(f64, String)>,      // (300000.0, "300k") when inside the axis
    pub rows: Vec<(String, String)>,       // tools: (name, total)
    pub legend: Vec<Legend>,       // only marks that are drawn: helper, rebuilt or failed, past 300k
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawn: Option<crate::pane_draw::Drawn>,
}
fn slots(turns: &[&Turn], max: usize) -> (Vec<…>, usize);   // pure: which turns stand alone, how many fold
fn page(state: &State, max_slots: usize) -> Page;           // max_slots = Options.max_turns
```

`fold` in a spec is the fold slot's `x` (the first shown turn's number minus 1), so `Slots` stays one step a turn. Readouts: `Turn 14 (now): $2.33, 10 calls, 412k context, 1 helper`; `Turns 1 to 47, on average: $0.62, 5 calls, 96k context`; an unpriced turn says `no price`. Helpers are agents by `launched_turn`. `$14.82` has no role. Without a status line `limits` is `unknown, run cctop install`. No field holds an age or a countdown, so `clock::FIELDS` does not grow (`tests/clock_steps.rs` proves it).

**Tests** (`src/overview.rs`; `turns(n)` builds a synthetic session like `tests/pane_boxes.rs` `long_session`)

- [ ] `every_page_chart_has_the_same_turns`: for fixtures A, B, C, D, R, T, W, W-live and `max_slots` 1, 2, 14, 31: all four specs have the same `x` axis; each series has one point per slot (cost may miss unpriced turns and no others); `slots.len() == x.to - x.from + 1`.
- [ ] `a_long_session_folds_the_older_turns`: 60 turns, 14 slots: labels `‹47`, `48` … `60`; `fold == 47`; every spec has `fold == Some(47.0)`; the fold's context, cost and Bash values equal means computed in the test from the first 47 turns; no marker sits on the fold even when an older turn failed or was rebuilt.
- [ ] `turns_that_fit_are_not_folded`: 14 turns in 14 slots: no fold, labels 1 to 14. 15 turns: `‹2` and 13 alone. 1 slot: the newest turn only.
- [ ] `amber_starts_at_the_watch_line`: context 299k is `Warm`, 300k `Warn` with a `past_watch` marker, inside the act band `Crit`; the threshold is there only when the axis reaches it.
- [ ] `a_first_turn_and_an_empty_session_are_calm`: no turn: zero slots, no panic, four charts, all Good, no `Do`; one turn: one slot.
- [ ] `without_a_price_the_cost_chart_says_so`: figure `—`, brief `No price for this model.`, no point.
- [ ] `limits_are_words_with_and_without_a_status_line`: both strings.
- [ ] `the_tools_are_the_three_most_used_and_other`: fixture B: `Bash`, `Read`, `Edit`, `Other`, and the totals sum to 140; a session with four tools names all four.
- [ ] Update the `overview_b` and `overview_r` snapshots; review that only `page` is new.
- [ ] Commit `Overview: a page of four charts on one turn axis (#79)`.

### Task 4: `cctop run` draws the page

**Interfaces** (`src/ui/overview_view.rs`)

```rust
pub enum Form { Narrow, Stacked, Beside }
pub struct PageLayout { pub form: Form, pub inner: usize, pub turn: usize, pub slots: usize, pub words: usize }
pub fn page_layout(columns: u16) -> PageLayout;
pub fn page_turns(columns: u16) -> usize;                      // = page_layout(columns).slots
pub fn page_dims(p: &Page, c: &PageChart, columns: u16) -> Dims; // cols = shown slots × turn; the one size
pub fn build_page(state: &State, columns: u16) -> Overview;
pub fn page_rows<'a>(t: &Theme, p: &Page, columns: u16) -> Vec<Line<'a>>;   // never the band
```

`build` and `rows` stay as they are for the detail. `State.console_detail: bool`; in `app.rs`, `1` on the open body 1 toggles it, any other body key, `Esc` and `0` clear it, and the scroll resets. `dashboard::Dashboard` gets `#[serde(skip)] detail: bool`; `compose_scrolled` picks `page_rows` or `rows`. The body's `keys` text is part of the pinned dashboard JSON: put the hint `1 detail` into `rule_line` when body 1 is open, not into `Body.keys`. Turn numbers use one greedy placement: the last label first, then the fold's, then from the left whatever keeps a gap.

**Tests**

- [ ] `page_layout_fits_every_width`: 20 to 300: gutter + slots × turn + right + words ≤ inner, and the slot counts of the table above.
- [ ] `page_snapshots` at 50, 62, 80, 105, 122, 190 for fixture B, 105 for T, and 62 for W-live: `page_b_<w>`, `page_t_105`, `page_wlive_62`. No row wider than `w`.
- [ ] `the_page_is_short`: for every fixture, a 60-turn session and the facts that need every row (a helper, a rebuild, a turn past 300k), `page_rows` + 6 is at most 37 at 60 to 99 columns and at most 27 at 100 to 190.
- [ ] `every_chart_starts_and_ends_in_the_same_columns`: at 62, 80, 105, 122 and 190 the four charts' cells start at the same column and are equally wide in the drawn rows, and the number row's label of slot `i` starts at that slot's first cell.
- [ ] `the_last_turn_and_the_fold_keep_their_labels`: 300 turns at 62 columns: the number row has `‹286` and `300`, and one blank at least between any two labels.
- [ ] `warning_colours_are_verdicts_only`: at all-Good no text span has the warn or crit colour; the span with the spend never has.
- [ ] `the_page_leaves_the_advice_to_the_act_line`: an engine with an active nudge: its headline is in `compose` exactly once.
- [ ] `one_opens_the_page_and_again_the_detail` (`app.rs`): `1` shows `1: Context`, `1` again `Context window` with the composition key, spend's curve and `How to avoid each rebuild` (fixture R), `1` again the page; `3` then `1` is the page.
- [ ] Existing `overview_b_*` and `overview_t_122` snapshots do not change. ASCII and `NO_COLOR` tests run on the page too.
- [ ] Commit `Run: body 1 is the page, a second 1 its detail (#79)`.

### Task 5: `query`, `serve` and MCP: draw the screen that is open

**Interfaces**

```rust
// pane_draw.rs
pub enum Screen { Page, Detail(DetailId) }        // DetailId: context | cache | cost | tools
pub fn boxes(o: &Overview, columns: u16, screen: Screen) -> Vec<PaneBox>;
impl PaneDraw { pub fn new(columns: u16, cell: Option<CellPx>, frames: u8, palette: Palette, screen: Screen) -> PaneDraw }
```

- Page boxes are `page-context`, `page-cost`, `page-cache`, `page-tools`, in picture order context, cost, tools, cache, cells only under 60 columns. A detail's boxes keep their `chart-…` keys, at the full inner width. `PaneBox.chart` becomes a small enum for the page's or the old charts' index.
- `cctop query overview|round --columns N [--body context|cache|cost|tools]`: without `--body` the page. `--columns` has not been released, so its meaning may move. `Want.body: Option<String>` (absent: page; an unknown one is refused like a bad cell); `drawnFor` names it; a changed `body` answers at once.
- `Draw` becomes a struct instead of a longer tuple.

**Tests**

- [ ] `boxes_of_the_page_are_the_tui_dims`: at every width of `tests/pane_boxes.rs` each box equals `page_dims`.
- [ ] `only_the_open_screen_is_drawn`: `Page` fills `page.charts[*].drawn` and no old chart's; `Detail(cache)` the cache and its bar only.
- [ ] `tests/pane_boxes.rs`: widths gain 62; entries for the page and each detail; the page's three plans contain all four keys up to 190 columns. Rewrite the pin.
- [ ] `tests/query_compat.rs`: `answers()` removes `page` from `overview` before hashing (parse, remove, print as the binary prints). The pins file must not change: that proves an installed plugin reads what it read before. `old_fields_are_still_there` stays green.
- [ ] `tests/query_overview.rs`: `the_page_has_four_charts_on_one_axis` through the binary; `columns_draws_the_page`, `body_draws_a_detail`, an unknown `--body` fails and names the choices.
- [ ] `tests/serve.rs`: `a_new_body_draws_that_body`: a want with `body: "cache"` sends pictures `chart-cache…` once, and `drawnFor.body == "cache"`.
- [ ] MCP: `cctop_overview`'s description names the page; `mcp.rs` test: the answer has `page.charts` of length 4 and `max_turns: 3` gives three slots.
- [ ] Commit `Query, serve: the page's charts drawn at the pane's boxes (#79)`.

### Task 6: The pane draws the page

**Interfaces**

```ts
// views/overview-page.tsx (pure)
export type Page = { slots: Slot[]; charts: PageChart[]; limits: string; limitsShort: string };
export function pageOf(query: unknown): Page | null;               // null: an older cctop
export function pageLayout(columns: number): PageLayout;           // twin of page_layout
export function pageTurns(columns: number): number;
export function pageDims(p: Page, c: PageChart, columns: number): Dims;
export function pageJobs(p: Page, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[];
export type Band = { cls: string; title: string; saving: string; fill: string | null; id: string };
export function bandOf(coach: Coach | null): Band | null;
export function renderPage(p: Page, columns: number, input: PageInput): RenderElement;
// PageInput: el, pictures, palette, band, strip, picked turn, actions { open, readout, fill, snooze, why }

// overview-charts.tsx
export function pictureJobs(o, columns, engine?, only?: readonly string[]): PictureJob[];   // only: a detail, one column
export function renderOverviewCharts(o, columns, input: { …; only?: readonly string[] }): RenderElement;

// model.ts: body: 'overview' | 'context' | 'limits' | 'cache' | 'cost' | 'work' | 'tools' | …, default 'overview'
export function screenOf(model: Model): 'page' | 'context' | 'cache' | 'cost' | 'tools' | null;  // null: no charts
```

- `overview.tsx`: with the overview verb, `body === 'overview'` draws the page, or today's overview when `pageOf` is null; a detail draws `─── cache ─── 0: overview` and that section, or the dashboard's rows for `limits` and `work`. Without the verb `overview` means the `context` body, as today.
- Band: three rows (`▄`, the text inverse and bold, `▀`) in the class colour; under 60 columns the text row alone. The saving is dropped before the title is clipped.
- Hover: each slot's number is a keyed Box in the flow with the shared `turnScope`; the turn line lists every slot's readout, hidden until its scope is hovered; a press pins one (`overview.readout`, chart `page`). All four charts share the scope. No timer, no animation.
- `poller.ts`: `--max-turns pageTurns(w)`, `--body`, and the want's `body`; `engine.ts`: `Want.body`, `DrawnFor.body`; `pane.tsx`: jobs of the open screen, a changed body is a changed drawing (blank boxes of the right size until it arrives), the "engine drew for something else" check also compares `body`.

**Tests** (`tests/pane/overview-page.test.ts`, and the poller, engine and quiet tests)

- [ ] `the page is the TUI's, row for row, at 50, 62, 80, 105, 122 and 190 columns`: `renderToText(renderPage(…, band: null))` **equals** the `page_b_<w>` snapshot (`assert.deepEqual`, not a subsequence), plus `page_t_105`; with a band, the rows after the first 6 equal it too (at 50 columns, after the band and buttons).
- [ ] `at most 37 rows at 62 columns and 27 at 105, band and workflow strip included`: every overview fixture with `coach-b`, `coach-denials` and `dashboard-wlive`'s strip, counted on the whole Overview view.
- [ ] `every chart shows the same turns`: at each width all four rasters have the same `columns` and the same left edge.
- [ ] `more turns than fit: the newest ones and one grey column`: `overview-long` at 62 and 105: labels, and the fold slot of all four rasters decodes to the palette's dim colour.
- [ ] `no nudge: no band, no buttons, no "Do:" while every chart is Good`: `overview-b` without a nudge.
- [ ] `a nudge brings the band also when every chart is Good`: `overview-b` with `coach-b`: title, `saves ~9:09/turn`, three buttons.
- [ ] `the first button fills and never sends`: a press calls `fill` once with the fix prompt; the fake engine has no submit call; a `read`-only nudge (`coach-waiting`) has no `p`; `s` snoozes that rule; `w` opens Coach.
- [ ] `everything of the old overview is one press away`: press `1`, `3`, `4`, `6` from the page; the union of the rows contains the composition key, the forecast axis, the spend curve's key, `How to avoid each rebuild` with cause and habit (fixture R), `stays warm`, the heat map's names; `2` and `5` show the dashboard's rows; `0` returns; no detail needs a second press.
- [ ] `the first twelve rows make sense alone`: at 50 columns with a nudge they contain its title, the context figure and the cost figure.
- [ ] States: all Good, Watch (`w`), Act (`d`), first turn (`wlive`), missing binary (`needs the cctop binary`), no status line, live run (strip once), 300 turns. Nothing overflows from 20 to 200 columns.
- [ ] `an older cctop draws today's overview`: `overview-b` with `page` deleted; the existing `overview-charts.test.ts` runs through this helper and otherwise stays as it is.
- [ ] `opening a detail draws only its charts`: jobs and pass counts; going back draws the page's four; no wasm call when the engine draws.
- [ ] `a new body goes to the engine at once` (`engine-pane.test.ts`); `--body` in the polled argv (`poller.test.ts`); an answer that changes only words causes no picture (`quiet.test.ts`).
- [ ] Node count at 190 columns under 2000. Every keyed text row is a metric id.
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin` (no login needed), `npm test`. Commit `Pane: the Overview says the main thing first (#79)`.

### Task 7: Fixtures, harness, docs, live checks

- [ ] Regenerate every fixture set in the header of `scripts/pane-fixtures.sh`; change its `--max-turns 16` for 105 columns to 14. Do this once per commit that needs it, from Task 3 on.
- [ ] `scripts/pane_e2e.py`: `two_columns` now recognises the `Beside` form (`1: Context` right of the chart's cells); `cells_as_queried` reads `page.charts[*].drawn` and compares all four charts; a new step in `check_layout` clicks `3: Cache` and then `0: overview`; the wait word stays `Context`. `redraw`, `pictures`, `theme`, `quiet` follow the new keys.
- [ ] Docs: `docs/query.md` (page, `--body`), `docs/serve.md` (`want.body`, keys), `docs/mcp.md`, both READMEs (body `1`, a second `1`, that numbers are pressed and not typed in the docked pane), `CLAUDE.md`'s architecture lines on the pane's twins, a note in `tasks/prd-cctop-mod-pane.md` that #79 replaces the POC 7 board. Then `make site`; look at the generated images before committing.
- [ ] `docs/verification/pane.md`: one new item per terminal, each `Result: pending`: iTerm2, Ghostty, kitty, WezTerm, Terminal.app, the VS Code panel. Each names what to look at: band and buttons, aligned columns, `•` and `━`, the grey column in a long session, a press on `3: Cache` and back, dark and light, no seam between cells; kitty and Ghostty also the smooth context picture over the same turns as the charts below it. Take the next free numbers after 71.
- [ ] Commit `Docs, harness: the new Overview, a live check per terminal (#79)`.

### Task 8: Prove it

Run under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py pictures --preset kitty
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py shot <scratch folder>
```

Compare the screenshots at 62 and 105 columns with the ticket's sketch and layout A (render `wide.mjs` into the scratch folder). Pair the new plugin with a `cctop` built from `c428826`, and the old plugin with the new `cctop`: both show data. Remove your temporary folders.

**Riskiest assumptions, tested first**

1. The sentences fit their rows with real facts: Task 2's `briefs_fit_their_rows`, before any layout.
2. `•` passes Claude Code's Raster as one cell. Check it in the harness right after Task 1 with a throwaway spec; if it does not, use `▀` in the cell above the bar and record it.
3. Boxes agree between Rust and TypeScript: the pin of Task 5 against `pageJobs`.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Same turn axis, same number of turns | `every_page_chart_has_the_same_turns`, `every_chart_starts_and_ends_in_the_same_columns`, pane `every chart shows the same turns` |
| At most 37 rows at 62, 27 at 105 | `the_page_is_short`, pane `at most 37 rows …` (band and strip included) |
| Newest turns and one grey average column | `a_long_session_folds_the_older_turns`, `the_fold_is_grey_and_plain_in_every_turn_chart`, pane `more turns than fit …` |
| All Good and no nudge: no `Do:`, no band; a nudge: band | `a_good_brief_has_no_do`, pane `no nudge …` and `a nudge brings the band …` |
| TUI and pane rows identical | pane `the page is the TUI's, row for row …` against the Rust snapshots |
| Everything on today's overview with one press | pane `everything of the old overview is one press away`, TUI `one_opens_the_page_and_again_the_detail` |
| A live check per terminal, pending | the new items in `docs/verification/pane.md` |

**Not proven by this plan:** the look in a real terminal (the pending items), the pictures on a real kitty or Ghostty, CI and Linux, 2.1.332 in a real pane.
