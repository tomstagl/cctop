# The Tools Page: Implementation Plan (issue #89)

> **For agentic workers:** implement task by task. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Tools view answers: which turn filled the context, with what, what to do about it next time, and what is still broken. The same rows in `cctop run`, the pane and `cctop query tools-page`.

**Architecture:** `src/tools_page.rs` builds the page with every word finished. `src/ui/timeline.rs` (bars over turns, lines down to notes) and `src/ui/tools_page.rs` hold the geometry; `plugin/hooks/views/timeline.tsx` and `tools-page.tsx` are their twins, row for row. `src/failures.rs` says which failures are still open. The timeline is reused by #90 and #92, the failures by #92, so neither may know about the Tools page. Text cells only: no chart spec, no `pane_draw`, no wasm, nothing changes in `crates/cctop-charts` (`tests/wasm_fresh.rs` stays green without `make wasm`). Today's table stays whole, one press away.

**Spec:** issue #89, rules in #66. Approved drawing: `.claude/design-approved/tools-6.png` (without the letters `r` and `p`, decided 2026-12-23). Pattern to copy: #91's `src/files_page.rs`, `src/ui/files_page.rs`, `plugin/hooks/views/files-page.tsx`, `tests/pane/files-page.test.ts`.

## What the code says today (read on f685c9f)

1. **`query tools`** has `tools`, `top_ctx` (five), `skill_shell`. It is pinned (`tests/query_compat.pins`, `.shapes`), so the page needs a verb of its own, as `files-page` did.
2. **`Call`** (`src/tools.rs`) has all the page needs: `turn`, `result_tokens_est` (an estimate; 0 when cleared), `path` (also for a Bash `cat` of one file), `bash_class`, `read_only`, `denial`, `failure`, `error_class`, `test_marker`. `input_summary` is cut at 30 characters outside Bash, so a file's name comes from `path`.
3. **Nothing says whether a failure was solved.** The nearest is A38's `acted` with `retry_key` (`src/advisor/rules/outcome.rs`, private).
4. **The wording exists:** A03 (`RunawayResult`, `token.rs`) has the prompt, `ERROR_WORDS` / `error_words` a label and a fix per error class, A32 the prompt for a test run, A45 the one for a denied command.
5. **The checked-in fixtures have no large result:** the anonymiser cuts results at 500 tokens (largest: 1,616 in A). They show the page without advice. The approved drawing needs a made-up session.
6. The harness waits for `Bash` after a click on Tools in two places (`scripts/pane_e2e.py`, about 783 and 1546). The page need not contain that word.

## Global constraints

- Only this worktree, branch `fluid-0.12.0`, local commits with `(#89)` in the subject and the session's two attribution lines. Never `git stash`, never `git add -A`. Do not commit `HANDOVER.md`, `.claude/` or this plan. No local paths, session ids or email in what is committed.
- No push, no GitHub writes, no login or model call; the harness is the only way to run Claude Code, at most two panes, temporary folders removed. Long runs under `caffeinate -s -i`, one after the other. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Every commit passes `make check && npm test`. Generated files are regenerated. `npm run typecheck` passes against 2.1.332. Never a local named `h`.
- No file contents and no prompt text in the page: tool names, command shapes (`call_shape`), paths, counts, fixed words.
- Live checks are added as `Result: pending`.

## Decisions this plan makes (Proposed; the maintainer may object)

1. **New verb `tools-page`.** `tools` keeps its shape. A `cctop` without the verb gets today's table in the pane.
2. **"Large" is 5,000 tokens in one result**, the Files page's `BIG_READ`, now one shared constant: the same read is large on both pages. At most three; ties go to the later call.
3. **Sizes are estimates** and say so as on the Files page: `about 54k` in a sentence, `≈22k in one read` in a note. The sketch has no mark.
4. **Long sessions: several turns share a bar**, over the whole session, instead of the newest turns with an average in front (Overview, Coach). A large result in turn 3 of 200 must keep its bar and its line. #92 asks for the same. The caption then says `{n} turns to a bar`, and the notes name the turn.
5. **The table is opened by a counted last line**, whole row, ending in `›`; `0: tools` comes back. In `cctop run` the key is `e` and `Esc` comes back, like Files. This line is not in the sketch; the ticket asks for the table to stay reachable.
6. **A fifth advice** for what the ticket's table does not name (Grep, MCP, web, agents): `let a subagent read it and return a summary`, A03's own words.
7. **The button's prompt is A03's**, from one constant, plus one sentence with the page's advice per result.
8. **Not broken:** a look-up that failed (reads, searches, `git status`: nothing depends on it) and a call the person refused. #92 may still list them.
9. **"A new task"** closes a denied call. Structural sign: a later turn the person started whose `prompt_shape` has `done_or_next` or `implementation_verb` (flags computed at parse time, never text). An ordinary failure is not closed by it.
10. **The strong colour** is the warm ramp's fifth step in the dark palette (`#EE8866`) and `warn` in the light one (`#774400`): the light ramp's sand and orange are 1.07:1 apart. No red: a large result is not a failure.

## The words

| Where | Text |
|---|---|
| Headline | `Three results brought in about 54k of the 153k tokens`; `Two results …`, `One result …` |
| Headline, none large | `The tools added about 38k tokens, no large result among them` |
| Headline, no tokens yet | `The tools have added no tokens yet` (no chart, no caption) |
| Caption | `Tokens the tools added in each turn.` / `Tokens the tools added, {n} turns to a bar.`; short: `Tokens in each turn.` / `Tokens, {n} turns a bar.` |
| Key, only with a large result | `██ one large result`, short `██ large` |
| Note | name; `≈22k in one read` (Read, or a one-file `cat`), `≈18k of output` (other Bash), `≈12k in one result` (else). `, turn 9` is added where a bar has several turns and in the narrow list |
| Heading | `What to do next time` |
| Document (`phase::is_doc_path`) | `search first, then read only that part` |
| Other file | `read the lines you need, not the whole file` |
| Test run (`BashClass::Test`) | `show only the tests that failed` |
| Other Bash | `limit it with head or grep` |
| Else | `let a subagent read it and return a summary` |
| Button | `Tell Claude to read less`, short `Tell Claude` |
| Its prompt | A03's prompt, then ` Next time: for {name}, {advice}; for {name}, {advice}.` |
| Broken | `git push denied, in turn 13`, `cargo test failed, in turn 9`; more: `…, 2 more open` |
| Table | `All 7 tools and their 257 calls`; `1 tool and its 1 call`; two tools: `Both tools and their 9 calls` |
| Empty | `No tool calls yet.` |

Two large results with the same name and advice share one advice line and one part of the prompt; each keeps its own note.

**Names, longest first** (the surface takes the first that fits, else cuts the last in its middle with `files_page::name`): a file's forms from `files_page::names` over all the session's files, so the Files and Tools pages write one file alike; a command's `call_shape`, `a command` when that is empty; an MCP call `github get_issue`, then `github`; else the tool's name.

**The broken line's button** (`fix`), the first that applies:

| Failure | Label | Prompt |
|---|---|---|
| Denied by a settings rule | `Ask for another way` | A45's deny prompt with the shape, from one constant |
| Any other denial | `Push again` for `git push`, else `Try it again` | ``Run `git push` again; I will allow it this time.`` |
| A test run | `Ask for the fix` | A32's `Run {test} and fix any failures before continuing.` with `known_test` |
| `error_words` has a precise id (not `command_failed`, `other`) | `Ask for the fix` | `` `git push` failed: {label}. {Fix}. `` |
| Else | `Ask for the fix` | ``Run `{shape}` again and fix what it reports.`` |

## Geometry (one definition, two twins)

`inner = columns - 2`, a margin of one cell.

| Form | chart `t` | bar rows | words | notes | advice |
|---|---|---|---|---|---|
| `Narrow`, under 60 | `inner` | 4 | `inner` | no lines; per result: `● name`, size and turn, advice, each indented 2 and wrapped | in the notes |
| `Stacked`, 60 to 99, and wider with neither advice nor a broken line | `inner` | 6 | `inner` | lines | name column `min(longest, inner - 44)`, a blank, the advice, one row each |
| `Beside`, from 100 | `inner - words - 3` | 6 | `min(57, 35 + (inner - 98) / 4)` | lines | right column: name, then the advice indented 2, wrapped |

Checks: 62 → inner 60, 15 bars, names ≤ 16; 100 → words 35, t 60; 190 → words 57, t 128. The longest advice has 43 cells.

**Bars.** Three cells and a gap: `slots = (t + 1) / 4`, `k = ceil(turns / slots)`, turn `n` stands in bar `(n - 1) / k` at cell `4 * bar`, its middle one further. A bar is the sum of its turns. The number under it is its first turn, centred in 3 cells to the left (` 9 `, `10 `, `100`); when the last number has more than 3 digits, every second bar has one. Numbers of bars with a note are bold in `fg`, others `dim`.

**Heights** in eighths of a row: `round(sum / largest * rows * 8)`, at least 1 for a value above 0. Parts are stacked from the bottom, the large results first. Per cell: one part fills it, `█`; one part under nothing, `▁`…`▇`; two parts, the lower one's eighth over the upper one's background; where a top and a border fall into one cell, that cell takes the colour of the part with more of it, at the total's height. **Without colours** (`NO_COLOR`, mono): whole rows, rounded up, `█` for the large results and `▒` for the rest; ASCII caps `#` and `:`.

**Notes and lines.** `│` down from every note's bar, one row; then two rows a note (name, size). Each step picks one of the notes left, all in order of their bars, the first case in which name and size fit whole:

1. the leftmost, text left of its line from cell 0: `● name ────╯`
2. the leftmost, text right of its line, up to the next line and a blank: `╰ ● name`
3. the rightmost, text right of its line, up to `t`
4. the rightmost, text left of its line, right of the line before it and a blank

The size stands under the name; its `≈` hangs in the cell before, so the digits line up with the name and the approved drawing's cells hold.

None fits whole: the case with the most cells, name cut, size in its short form (`≈22k`). Lines of notes still to come run on through the rows. Notes on one bar share a line: it goes on below the first (`┤`, `├`). ASCII: `|`, `-`, `+`, `*`.

**Rows, `Stacked`, as the pane shows them:** blank · headline · caption and key · blank · 6 bars · numbers · 7 lines and notes · blank · heading · 3 advice · blank · button · blank or `✓ In your prompt box, not sent.` · broken line with its button on the same row (below it when it does not fit) · blank or the same `✓` line · table line. That is 29, with the view bar 30. The TUI has the same rows without the buttons, the row after each and the `›`. With fewer rows than that the blank ones go first (`page_rows_in`). A headline that is too long wraps; the caption takes its short form.

---

### Task 1: What is still broken

**Files:** new `src/failures.rs`; `src/lib.rs`, `src/advisor/rules/outcome.rs` (`check_failed`, `known_test` stay; `retry_key` becomes a call into `failures::key_of`), `src/metrics/registry.rs` (regenerate `docs/metrics.md`, README block).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Open,
    /// The turn of the call that made it good.
    Solved { turn: usize },
    /// Never needed solving: a look-up, the person's own no, a denied call of an earlier task.
    Over,
}
pub struct Failed<'a> { pub call: &'a Call, pub now: Now }

/// Every failed or denied call of the session, oldest first, in one pass over the calls.
pub fn all(state: &State) -> Vec<Failed<'_>>;
/// The open ones, newest first; the same action (equal keys) once, its newest.
pub fn open(state: &State) -> Vec<&Call>;
/// What a call did, for comparing: one key per ` && ` part of a Bash command
/// (without `cd`), `edit <path>` for Edit, MultiEdit, Write and NotebookEdit, else tool,
/// MCP tool and path. Internal: a key is never shown.
fn keys(c: &Call) -> Vec<String>;
```

The rule, as it goes into `docs/metrics.md` (metric `open_failures`, Tools):

- **Failed:** a finished call with `is_error`, a denial, or a test run whose output says `failed`.
- **Solved:** every one of its keys belongs to a later call that succeeded. A test run counts as succeeded when its output says so, or when it ended without an error and was not piped (a pipe hides the exit code).
- **Over:** `Explore`, `GitRead` and `Wait` calls and everything `read_only`, unless denied; `DenialKind::UserRejected` or `ErrorClass::UserRejected`; a denied call after a new task (decision 9).
- **All else is open**, also what is never tried again, a retry still running, and a command without a key.

**Tests** (`src/failures.rs`)

- [ ] `a_retry_that_worked_solves_it`: `git push origin a` fails in turn 2, `git push origin b` succeeds in turn 4: `Solved { turn: 4 }`; `git pull` in between solves nothing.
- [ ] `a_failure_never_tried_again_stays_open`: 30 turns later still `Open`, also after a prompt `next: …`.
- [ ] `a_chain_is_solved_when_each_part_was`: `cargo build && git push` failed; `cargo build` alone: `Open`; then `cd x && git push`: `Solved`.
- [ ] `an_edit_is_solved_on_the_same_file_only`: a failed Edit of `a.rs`, an Edit of `b.rs`: open; a Write of `a.rs`: solved.
- [ ] `a_test_run_needs_its_own_word_for_it`: exit 0 with `3 failed` is a failure; `cargo test | tail` without a marker solves nothing; `3 passed` does.
- [ ] `a_denied_call_ends_with_the_task`: automode-blocked in turn 3; turn 4 `ok go on` with `done_or_next`: `Over`; a prompt with neither flag: `Open`; allowed later: `Solved`.
- [ ] `a_look_up_and_your_own_no_are_not_broken`: failed `ls`, Read, Grep, a `user-rejected` Bash: `Over`; a denied `cat`: `Open`.
- [ ] `the_same_failure_is_open_once`: 28 failed `cargo test`: `all` has 28, `open` one, with the last turn.
- [ ] `a_running_retry_solves_nothing`; `ten_thousand_failures_in_one_pass` (10,000 different failures and successes in under a second: no pairwise search).
- [ ] The A38 and A45 tests pass unchanged.
- [ ] Commit `Failures: which are still open, from what succeeded later (#89)`.

### Task 2: The page object

**Files:** new `src/tools_page.rs`; `src/lib.rs`, `src/files_page.rs` (`BIG_READ`, `thousands` become `pub(crate)`), `src/advisor/rules/token.rs`, `src/advisor/rules/outcome.rs`, `src/query.rs`, `src/main.rs`.

```rust
#[derive(Serialize)] pub struct ToolsPage {
    pub empty: Option<&'static str>,
    pub headline: String,
    /// Long and short, for a bar of one turn and of several (`{n}`).
    pub caption: Option<Caption>,      // { one: [&'static str; 2], many: [&'static str; 2], key: Option<[&'static str; 2]> }
    pub turns: Vec<u64>,               // tokens the tools added, turn 1 first
    pub large: Vec<Large>,             // at most 3, by turn, then by call
    pub advice: Option<Advised>,
    pub broken: Option<Broken>,
    pub table: Option<String>,
}
pub struct Large { pub turn: usize, pub tokens: u64, pub names: Vec<String>, pub size: [String; 2] /* "≈22k in one read", "≈22k" */, pub advice: &'static str }
pub struct Advised { pub title: &'static str, pub rows: Vec<AdviceRow> /* names, text */, pub button: TipButton }
pub struct Broken { pub text: String, pub turn: usize, pub button: TipButton }

pub fn page(state: &State) -> ToolsPage;
fn advice(c: &Call) -> &'static str;
// token.rs: pub(crate) const SMALL_OUTPUT_PROMPT: A03's prompt, moved; SUMMARY: "let a subagent read it and return a summary"
// outcome.rs: pub(crate) const RUN_TESTS_PROMPT, DENIED_PROMPT: A32's and A45's, moved
// query.rs: VERBS gains "tools-page" before "tools"; main.rs: QueryWhat::ToolsPage,
//           "The Tools page: what each turn's tools added, the largest results, what is still broken."
```

`turns` is as long as the larger of `state.agg.turns` and the calls' last turn. `TipButton` is #88's, `kind: Fill`.

**Tests** (`src/tools_page.rs`; `tests_support::drawing()` builds the approved drawing's session: 14 turns with 2.5, 5, 7.5, 17, 10, 7.5, 10, 7.5, 29, 5, 24.5, 10, 7.5 and 10 thousand tokens, 153k in all; one Read of `docs/metrics.md` with 14k in turn 4, one of `src/state.rs` with 22k in turn 9, `cargo test` with 18k in turn 11, all else in results under 5,000; `git push` automode-blocked in turn 13)

- [ ] `the_page_is_the_drawings`: every field, with `Three results brought in about 54k of the 153k tokens`, `git push denied, in turn 13`, `Push again`.
- [ ] `each_large_result_has_turn_size_and_advice`: over the drawing, every witness and every fixture: `large.len() <= 3`; each has a turn within `turns`, tokens of at least 5,000, a name, a size; its advice with its name is a row of `advice`.
- [ ] `the_advice_follows_the_tool_and_the_command`: one case per row of the table above, `cat README.md` and `cat src/a.rs` included.
- [ ] `no_file_contents_and_no_prompt_text`: marker words in the prompt, in every result, in Bash arguments, in a Grep pattern and in an error text: none is in the serialized page, the button prompts included. Command shapes and paths are.
- [ ] `the_prompts_fit_the_question`: three paths of 200 characters: the prompt has at most 600 and still names all three.
- [ ] `the_prompts_are_the_advisors`: the first button starts with `RunawayResult`'s own `fix_prompt`; the denied one is `DenialStreak`'s but for the shape; the test one A32's; a rejected push has `ERROR_WORDS`' label and fix.
- [ ] `without_a_large_result_the_advice_is_left_out`: 4,999 tokens: no `large`, no `advice`, no `key`; `turns` and the caption stand. Fixture B likewise.
- [ ] `one_and_two_results`, `the_same_file_twice_is_advised_once`, `a_cleared_result_counts_nothing`, `only_a_running_call` (no chart, no caption, the table line is there).
- [ ] `the_bars_add_up`: `turns` sums to `Stats::tokens_to_ctx()`, on every fixture.
- [ ] `files_and_tools_write_one_file_alike`: for `drawing` with two `state.rs`: `names` equals the Files page's.
- [ ] `empty_state`: no call: `empty` alone is set.
- [ ] `tests/clock_steps.rs` reads the new verb through `VERBS` and needs no `clock::FIELDS` entry. The verb lists in `tests/{serve,query_round}.rs` gain `tools-page`; pins and shapes do not move.
- [ ] Commit `Tools: a page with what filled the context and what is still broken (#89)`.

### Task 3: The timeline, and `cctop run` draws the page

**Files:** new `src/ui/timeline.rs`, `src/ui/tools_page.rs`; `src/ui/mod.rs`, `src/ui/panels/tools.rs`, `src/ui/state.rs`, `src/app.rs`, `src/ask.rs`.

```rust
// timeline.rs: no word and no type of the Tools page in here
pub struct Part { pub value: f64, pub paint: Paint }                 // bottom up
pub enum Paint { Rest, Strong }                                      // #92 adds its own
pub struct Note<'a> { pub turn: usize, pub names: &'a [String], pub said: Vec<String> /* longest first */, pub mark: (char, Role) }
pub struct Scale { pub k: usize, pub bars: usize }
pub fn scale(turns: usize, w: usize) -> Scale;
pub(super) fn bars(t: &Theme, turns: &[Vec<Part>], bold: &[usize], w: usize, rows: usize) -> Block;   // and the numbers' row
pub(super) fn notes(t: &Theme, notes: &[Note], s: Scale, w: usize) -> Block;
fn color(t: &Theme, p: Paint) -> Color;                              // decision 10
// tools_page.rs
pub struct Layout { pub form: Form, pub t: usize, pub words: usize, pub rows: usize, pub n: usize }
pub fn layout(p: &ToolsPage, columns: u16) -> Layout;
pub fn page_rows<'a>(t: &Theme, p: &ToolsPage, columns: u16) -> Vec<Line<'a>>;
pub fn page_rows_in<'a>(t: &Theme, p: &ToolsPage, columns: u16, height: usize) -> Vec<Line<'a>>;
// state.rs: ToolsUi gains `pub table: bool`
```

`page_rows_in`'s dropping of blank rows moves out of `ui/files_page.rs` into one shared function. The panel keeps its frame; its summary drops filter and sort while the page is shown. On the page only `e` is the panel's key and `captures_input` is false; in the table all of today's keys work, `Esc` goes detail, filter, page, dashboard in that order. `open_panel` resets `tools_ui.table` (sort and filter stay, as today). Footer: `e every tool  Esc back` / `Esc tools  s sort  f filter`. `a` on this panel drafts the advice's prompt when there is one; `ask.rs` cuts at 600 characters, so the prompt takes each file's first name of at most 60.

**Tests**

- [ ] `the_lines_are_the_drawings` (`timeline.rs`): the drawing's three notes in 60 cells are, cell for cell:

```
             │                   │       │
             ╰ ● docs/metrics.md │       │
                ≈14k in one read │       │
● src/state.rs ──────────────────╯       │
 ≈22k in one read                        │
● cargo test ────────────────────────────╯
 ≈18k of output
```

- [ ] `every_note_has_a_place`: all triples of bars out of 15, widths 40 to 128, names of 4 to 60 cells, equal bars included: no text overlaps a line or another text, no row is wider than `w`, every line starts under its bar and ends at its own name, every name has at least 6 cells.
- [ ] `many_turns_share_a_bar`: 0, 1, 14, 15, 16, 100, 1,000 and 5,000 turns in 60 cells: never more than 15 bars, `k` is 1 up to 15 turns and 2 at 16; the bars' sums add up to the turns'; no two numbers touch.
- [ ] `bars_are_in_proportion`: the largest fills every row; half of it half; 1 of 1,000,000 one eighth; 0 nothing. `a_bar_with_two_tops_in_one_cell_keeps_its_height`.
- [ ] `layout_fits_every_width`: 1 to 300: `words + 3 + t <= inner` beside; the three checks under Geometry; 59, 60, 99 and 100 change the form; without advice and broken line 100 is stacked.
- [ ] `tools_page_snapshots` at 46, 50, 62, 80, 105, 190: `drawing`, `long` (120 turns, large results in turns 3, 4 and 118, deep paths), `calm` (no large result, nothing broken), `broken` (three open failures, no large result), `b`, `empty`. No row wider than its width. It writes `tests/pane/fixtures/tools-rows.json` with `CCTOP_PINS_UPDATE=1`, as `files_page_snapshots` does. Look at `drawing_62` beside `tools-6.png`.
- [ ] `the_page_fits_30_rows`: every session at 60 to 99 columns: rows, buttons, their rows and the view bar.
- [ ] `the_page_reads_without_colour`: mono: `█` only in bars with a large result, `▒` for the rest, `●`, `✗` and the lines are there; ASCII caps: every character is ASCII, the two shades differ.
- [ ] `the_two_colours_are_apart`: `Strong` and `Rest` have 3:1 on their background and 1.5:1 between them, in both palettes, truecolor and 256 colours (computed by hand: 1.64 and 1.72 dark, 2.06 and 1.71 light); text colours 4.5:1 (copy the Files page's test); `nothing_is_red_but_what_is_broken`.
- [ ] `e_opens_the_table_and_esc_comes_back` (`app.rs`): page, `e`, filter `bash`, `Enter`, then `Esc` four times: detail closed, filter gone, page, dashboard; `5` after another panel starts on the page; `s` and `f` do nothing on the page; without calls `e` does nothing.
- [ ] The tests in `panels/tools.rs` press `e` first; their assertions stay.
- [ ] Commits `Run: bars over turns with lines to notes (#89)`, `Run: the Tools panel opens on its page, e lists every tool (#89)`.

### Task 4: The pane draws it

**Files:** new `plugin/hooks/views/timeline.tsx`, `tools-page.tsx`; `tools.tsx`, `index.ts`, `overview-charts.tsx`, `model.ts`, `pane.tsx`.

```ts
export function toolsPageOf(answer: unknown): ToolsPage | null;     // null: an older cctop, or no answer yet
export function toolsLayout(p: ToolsPage, columns: number): ToolsLayout;
export function renderToolsPage(p: ToolsPage, columns: number, input: ToolsPageInput): RenderElement;
// input as FilesPageInput: { el, palette, filled, height, isMono, actions?: { fill(text), table() } }
// timeline.tsx: scale, barRows, noteRows: the twins, returning Line[]
// overview-charts.tsx: PALETTES gains sand: '#EECC99' / '#AA7722', strong: '#EE8866' / '#774400'
// model.ts: QUERY_VERBS 'tools-page' before 'tools'; OPTIONAL_VERBS gains it;
//           toolsBody: 'page' | 'table' ('drawn'); action { type: 'tools.body', body }
// index.ts: ViewActions gains tools: ToolsActions { fill, table, page }
```

- `renderTools`: binary missing and a failed `tools` stay as they are. With a page (`isSupported(model, 'tools-page')`) and `toolsBody === 'page'` the page, else `backRow('every tool', 'tools', …)` above today's table. Without a page the table alone, its running row included.
- `openPane`, `selectView('tools')` and `/clear` set `toolsBody: 'page'`.
- Both fills go through `fillPrompt`: an empty box only, never sent. The `✓` row stands under the button whose text is in the box.
- The buttons are `buttonRows` with one entry each, keys `tools-page-do` and `tools-page-fix`. The table line is a `pressRow`.
- Row keys are metric ids: `top_ctx` (headline, notes, advice), `tokens_to_ctx` (caption, bars), `open_failures`, `tool_calls`.
- Runs of equal style become one `Text`: a bar row has at most two per bar.

**Tests** (`tests/pane/tools-page.test.ts`)

- [ ] `the page is the TUI's, row for row` for every entry of `tools-rows.json`, after buttons, the rows after them and a trailing `›` are taken out.
- [ ] `the buttons fill the box and never send`: one press, one `fill` with that button's text, no submit; a draft is kept; the `✓` row is under the pressed one only; no label has a letter key and no Button a hotkey.
- [ ] `the table is one press away`: the last row opens it with all of `tools.json`'s tools and `top ctx`; `0: tools` returns; reopening the view starts on the page.
- [ ] `under 60, stacked, beside from 100`: 20 to 200 columns: no row wider than the pane; the forms change where the TUI's do; at 62 the broken line and its button share a row, at 46 they do not.
- [ ] `without large results`: no advice, no button of it, the chart stands. `empty state`: `No tool calls yet.` alone, nothing to press.
- [ ] `an older cctop keeps its table`: help without the verb: today's rows, no `tools-page:` line under the pane. `views.test.ts` runs without a page and its assertions stay.
- [ ] `the wanted verbs have the page`: engine want and polled round; an unchanged page draws nothing (`quiet.test.ts`).
- [ ] `without colours the two parts differ`; every colour is one of the palette's, dark and light.
- [ ] `overview.test.ts`: the palette copy test takes `sand` from `warm_ramp[1]` and `strong` from `warm_ramp[4]` (dark) and `warn` (light), read from `theme.rs`.
- [ ] Verb lists that spell out the current binary's help gain the verb (`poller.test.ts`, `fixture.ts`).
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin`, `npm test`. Commit `Pane: the Tools view says what filled the context and what to do about it (#89)`.

### Task 5: Fixtures, harness, docs, live checks

- [ ] `scripts/pane-fixtures.sh`: `tools-page` in the verb loop; regenerate all sets (no suffix, `b`, `c`, `d`, `w`, `wlive`, `r353`); names into `QUERY_FIXTURES`.
- [ ] New `scripts/tools-session.py <file>`: the drawing's session, made-up numbered lines only; `--pushed` prints a later `git push` that worked, to append. A Rust test (`tests/query_tools.rs`, `the_scripts_session_is_the_drawings`) runs `cctop query tools-page` on it: headline, three results, broken line.
- [ ] `scripts/pane_e2e.py tools`, at 62 columns in 40 rows, 80 and 105, one pane at a time: headline, `src/state.rs`, `What to do next time` and `git push denied, in turn 13` are on screen and equal to what `cctop query tools-page` says; a click on `Tell Claude to read less` puts the prompt in the box and nothing in Claude Code's transcript; box emptied, `Push again` fills its own; a click on `All … tools and their … calls` shows the table, `0: tools` returns; the appended push takes the broken line away; no broken line in the debug log. Add it to `make check-pane`.
- [ ] The two waits for `Bash` after a click on Tools wait for the page's last line instead. `check_theme` reads the Tools view as well.
- [ ] `docs/query.md` (the verb, the threshold, the open rule), `docs/serve.md` if it lists verbs, `plugin/README.md` and `README.md` (view table, panel 5, `e`), `plugin/skills/cctop-insights/SKILL.md`, `scripts/build-guide.py` (its Tools entry and the hint about `tokens → ctx`), `CLAUDE.md` (the twins, the timeline, the rows pin, `pane_e2e.py tools`). `make site`, and look at the pictures.
- [ ] `docs/verification/pane.md`, items 91 to 96 (iTerm2, Ghostty, kitty, WezTerm, Terminal.app, VS Code panel), each `Result: pending`: about 62 and 105 columns, dark and light; bars without seams, the two colours apart, each line meets its bar and its name, both buttons fill and do not send, the last line opens the table.
- [ ] Commits `Harness: the Tools page in the real pane (#89)`, `Docs: the Tools page, a live check per terminal (#89)`, `Site: the Tools page (#89)`.

### Task 6: Prove it

Under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py tools
python3 scripts/pane_e2e.py files
python3 scripts/pane_e2e.py coach
python3 scripts/pane_e2e.py append
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py shot <scratch folder>
make check-pane
```

Put the picture at 62 columns beside `tools-6.png`, in both themes. Pair the new plugin with a `cctop` built from `f685c9f` (the table, no extra line) and the old plugin with the new `cctop` (the table as before). `make check-contract` is red here while the installed `claude` is newer or older than the d.ts; say so, do not regenerate.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Turn, size and one line of advice for each of the three | `each_large_result_has_turn_size_and_advice`, `the_page_is_the_drawings`, `the_advice_follows_the_tool_and_the_command` |
| No file contents, no prompt text | `no_file_contents_and_no_prompt_text` |
| Fits at 62; under 60; 100 and up | `layout_fits_every_width`, `every_note_has_a_place`, `tools_page_snapshots`, pane `under 60, stacked, beside from 100` |
| Empty state; without large results the chart stays | `empty_state`, `without_a_large_result_the_advice_is_left_out`, snapshots `empty` and `calm`, pane `empty state`, `without large results` |
| Same words and numbers in TUI, pane, `cctop query` | pane `the page is the TUI's, row for row`, the harness's comparison with `cctop query tools-page` |
| Light and dark, no meaning by colour alone | `the_two_colours_are_apart`, `the_page_reads_without_colour`, pane `without colours the two parts differ`, `pane_e2e.py theme` |
| `make check-pane` passes, a live check per terminal pending | Task 6; items 91 to 96 |
| "Check first": solved failures built once; the table stays reachable | Task 1 and `open_failures` in `docs/metrics.md`; `e_opens_the_table_and_esc_comes_back`, pane `the table is one press away`, the harness click |

**Not proven by this plan:** the look in a real terminal (the pending items), 2.1.332 in a real pane, Linux and CI. Known limits, for `docs/query.md`: sizes are text length / 4; a result Claude Code has cleared counts nothing, so an old bar can shrink when a transcript is read again; `cargo test a` failing and `cargo test b` passing are the same kind of command, so the failure counts as solved; a test run in the background is judged by its first result only.
