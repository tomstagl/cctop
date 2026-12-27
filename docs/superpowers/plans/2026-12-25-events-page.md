# The Events Page: Implementation Plan (issue #92)

> **For agentic workers:** implement task by task. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Events view answers: when did trouble start, and does anything still need you? The same rows in `cctop run`, the pane and `cctop query events-page`.

**Architecture:** `src/events_page.rs` builds the page with every word finished. `src/ui/events_page.rs` and `plugin/hooks/views/events-page.tsx` are its twins, row for row. The chart and the lines are the timeline of #89 (`src/ui/timeline.rs`, `views/timeline.tsx`), which gets two paints, a scale where turns share a bar, and a coloured line; it still knows no page. What is open comes from `src/failures.rs` (#89). The words for an open failure move out of `src/tools_page.rs` into `src/open_failure.rs`, so both pages say the same. Text cells only: no chart spec, no `pane_draw`, no `make wasm`. Today's log stays, one press away.

**Spec:** issue #92, rules in #66. Approved drawing: `.claude/design-approved/events-5.png` (without the letters `p` and `a`). Pattern to copy: #90's `src/agents_page.rs`, `src/ui/agents_page.rs`, `views/agents-page.tsx`, `tests/pane/agents-page.test.ts`, `tests/query_agents.rs`; #89's `check_tools` in `scripts/pane_e2e.py` and `scripts/tools-session.py`.

## What the code says today (read on 77d1517)

1. **`query events`** is the log: `at_ms`, `kind`, `text`. No turn, no result. The page needs a verb of its own, and does not read the log except for its length.
2. **`failures::all`** gives every failed or denied call with `Now::{Open, Solved { turn }, Over}`. It does not say which call made it good, so there is no time and no name for the fix. `failures::open` groups by the private `keys`; nothing counts how often a cause failed.
3. **An `Agent` call that only launched a helper counts as proof** (`done` gives `(tool_key, true)` for everything but Bash). A background Bash is not proof. A helper that failed after its launch is no failure at all: its call has no error, only its notification (`Agent::notified`) says so.
4. **The words and the prompt for one open failure** are `broken`, `names` and `fix` in `src/tools_page.rs`, private.
5. **The timeline folds old turns into one grey average** and knows five paints. A part on top of a bar can be rounded away, and a cell where a bar ends takes the colour of its largest part: one failed call among 25 would often be invisible. A line is always dim.
6. **Times** are `fmt::clock_hhmm`, in UTC, on every surface, the log included.
7. **`cctop run`:** panel 8 is the log, `Enter` its full screen, `/` searches both. The Console's home (`bodies.events`) is another thing and stays. In the pane `views/events.tsx` shows the last 50 only.
8. **Local sessions** (7 with 150 calls and more, counted only): 7 to 57 failures, up to 15 open calls in 11 causes, and about half of the solved ones solved in the same turn. No helper had a `failed` notification.

## Global constraints

- Only this worktree, branch `fluid-0.12.0`, local commits with `(#92)` in the subject and the session's two attribution lines. Never `git stash`, never `git add -A`. Do not commit `HANDOVER.md`, `.claude/` or this plan. No local paths, session ids or email in what is committed.
- No push, no GitHub writes, no login or model call. The harness is the only way to run Claude Code, at most two panes, temporary folders removed. Nothing is written under `~/.claude` or `~/.cctop`. Long runs under `caffeinate -s -i`, one after the other. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Every commit passes `make check && npm test`. Generated files are regenerated. `npm run typecheck` passes against 2.1.332. Never a local named `h`.
- Command names, tools, file names, counts, times and fixed words only. No prompt, no output, no argument, no helper's description.
- Live checks are added as `Result: pending`.

## Decisions this plan makes (Proposed; the maintainer may object)

1. **New verb `events-page`.** `events` keeps its shape. A `cctop` without the verb gets today's log in the pane.
2. **One thing is one cause:** calls whose `keys` are equal, as `failures::open` has it. A cause is open when any call of it is. The headline counts open causes, never failures.
3. **At most three lines:** open causes first, the newest first; if a line is free, the latest fix; if another is free, the failure it made good. With one open thing that is the drawing.
4. **An open thing is not hidden behind "all solved".** After the lines, up to five more open causes have a row each. The rest is one line: `and 5 more, all solved`, or `and 3 more still open, 5 solved`.
5. **Turns share a bar in a long session**, over the whole session, instead of the grey average of Tools and Agents. The ticket asks for it, and a failure in turn 3 of 120 must keep its colour. The scale is a choice of the caller; the other pages do not change.
6. **A failed call is always seen:** on this page the coloured parts stand on top and each takes whole rows of the bar. The bar's height stays true, the coloured share is rounded up. With one row and both kinds, `open` wins.
7. **A helper is judged by how it ended.** An `Agent` call whose helper's notification says `failed` is a failure (`a helper`); one that only launched proves nothing. It is made good by a later helper that finished, or by a later test run that passed. The second half is what the drawing shows and what the Agents page's headline says. It changes the shared rule, so the Tools page follows.
8. **`Over` is not trouble:** look-ups, your own no, denied calls of an earlier task. They are plain in the chart and in no count. The log has them.
9. **API errors, limits and compactions stay in the log.** They are no tool calls, and the Overview and the Coach name them.
10. **Times in UTC**, as in the log one press away; a day before the newest line's day is named (`23 Dec 14:04`). Local time would be better, but on every surface at once: a ticket of its own.
11. **The drawing's two buttons stand on one row.** `All 306 events` is a button here, not a last line with `›`, because the drawing has it so. In `cctop run` the key is `e`, `Esc` comes back.
12. **"All" must be true:** the pane's log starts with the newest 50 as today and gets a row `50 of 256 earlier events` that shows more.
13. **Names are commands, not "Tests":** `cargo test failed`, as on the Tools page and in the Coach. The drawing's `Tests and their helper failed` becomes `cargo test and a helper failed`.

## The words

| Where | Text |
|---|---|
| Headline, one open | `Fine until turn 11; one thing is still open: git push` |
| … several | `Fine until turn 11; 4 things are still open` |
| … all solved | `Fine until turn 11; nothing is still open` |
| … first failure in turn 1 | `One thing is still open: git push`, `4 things are still open`, `Nothing is still open` |
| … only `Over` ones | `Nothing is still open` |
| … no failure | `No tool call has failed` |
| Caption | `Tool calls in each turn.` / `Calls in each turn.`; shared `Tool calls, {n} turns to a bar.` / `Calls, {n} turns a bar.` |
| Keys, only where there is one | `failed, solved` / `solved`; `failed, open` / `open` |
| Open | `✗ git push denied`, `✗ npm test failed`, `✗ Edit of state.rs failed`, `✗ A helper failed` |
| … under it | time, then why: `14:19, needs your approval`; a settings rule: `14:19, denied by your settings`; precise `error_words`: `14:19, the remote has commits you don't`; else `14:19, still open`. Several times: `28 times, last 14:19, still open`. Short: the time |
| The fix | `✓ cargo test passed` (a test), `✓ git push went through` (was denied), else `✓ make site worked`; with a commit after it in that turn `, then a commit` |
| … under it | `14:15`, or `14:15 and 14:16` with the commit. When its failure has no line: `14:15, after 28 failures`, `14:15, after it failed in turn 11` |
| What it made good | `✗ cargo test failed`; causes one call made good are one note: `cargo test and a helper failed`, `cargo test and 2 more failed` |
| … under it | `14:04, solved in turn 12`; two calls `14:04 and 14:05, …`; more `28 times, last 14:04, …` |
| Failed and solved in one turn | one note: `✓ cargo test failed, then passed`, under it `14:04 and 14:06`, or `28 times, last 14:04, solved 14:06` |
| Next, denied | `ask Claude to push again, and allow it this time.` (`git push`); `ask Claude to run {name} again, and allow it this time.` (`use {name}` for a tool) |
| Next, settings rule | `ask Claude for another way than {name}.` |
| Next, a test | `ask Claude to run {test} and fix any failures.` |
| Next, precise error | `ask Claude about {name}: {label}.` |
| Next, else | `ask Claude to run {name} again and fix what it reports.`; a helper: `ask Claude to do the helper's work again.` |
| Buttons | `Put the prompt in the box` / `Put in the box`; `All 306 events` / `306 events`; `1 event` for one |
| Empty | `turn 1 has not started yet`; with a turn and no call `no tool calls yet` |

The Next line and the prompt are about the newest open cause, the one `tools-page` calls `broken`, and the prompt is that one's, from one function. `, turn 13` is added to what stands under a note where a bar has several turns, and in the narrow list. The dim `✗` of a solved failure never stands without the word `solved`, so its colour is not needed.

## Geometry (one definition, two twins)

`inner = columns - 2`, a margin of one cell. Forms and widths are the Tools page's.

| Form | chart `t` | bar rows | words | what happened | next step |
|---|---|---|---|---|---|
| `Narrow`, under 60 | `inner` | 4 | `inner` | no lines: per note `✗ name`, then what is said with its turn | below |
| `Stacked`, 60 to 99, and wider with nothing open | `inner` | 7 | `inner` | lines | below |
| `Beside`, from 100 | `inner - words - 3` | 7 | `min(57, 35 + (inner - 98) / 4)` | lines | right column: further open rows, the count, Next, buttons |

- **Shared bars:** `slots = (t + 1) / 4`, `per = max(1, ceil(turns / slots))`. Turn `n` stands in slot `(n - 1) / per`. A bar is the sum of its turns, its number is its first turn. The last bar may have fewer turns than the others.
- **On top:** a part with paint `Solved` or `Open` that stands on another one starts at the row in which it would end: `from = min(from, 8 * ((top - 1) / 8))`, applied from the top part down. So no cell has three colours, and without colours the part has a row of its own.
- **Paints:** `Solved` is `Strong`'s colour and `█`, `Open` is `Failed`'s and `▚`; ASCII `#` and `x`; the rest `Rest`, `▒`, `:`.
- **A line** has its note's colour: `crit` for an open one, else dim. Where two share a bar the open one's colour wins.
- **Rows, `Stacked`, the drawing:** blank · headline · caption · blank · 7 bars · numbers · 7 lines and notes · blank · Next · blank · buttons · blank or `✓ In your prompt box, not sent.` That is 24, with the view bar 25. The TUI has them without the buttons and the two rows around them.
- With fewer rows the blank ones go first (`spared`). What is still too long scrolls: the pane's body does already, `cctop run` gets `j`/`k` as on Agents.
- **Empty:** headline and caption are left out: one row `─` over `t` cells (ASCII `-`), dim, and the words below it.

---

### Task 1: Causes, what made them good, and helpers

**Files:** `src/failures.rs`, `src/metrics/registry.rs` (regenerate `docs/metrics.md`, README block, `site/metrics.html`).

```rust
pub struct Failed<'a> {
    pub call: &'a Call,
    pub now: Now,
    /// The call that made it good: the last one it needed.
    pub by: Option<&'a Call>,
    keys: Vec<String>,
}

/// The same action, however often it failed.
pub struct Cause<'a> {
    /// Its failures that needed solving, oldest first; never empty.
    pub calls: Vec<&'a Call>,
    /// The newest one that is open.
    pub open: Option<&'a Call>,
    /// What made the newest failure good, when nothing is open.
    pub by: Option<&'a Call>,
}
/// Every cause that is open or was solved, the one that failed last first.
/// `Over` ones are left out.
pub fn causes(state: &State) -> Vec<Cause<'_>>;
/// How the helper of an `Agent` call ended by its notification; none for another call.
fn helper_word<'a>(helpers: &HashMap<&str, &'a TaskStatus>, c: &Call) -> Option<&'a TaskStatus>;
```

- `ran` and `worked` hold indexes into `state.tools.calls` instead of turns; `Now::Solved { turn }` is that call's turn, so the existing assertions stand.
- `open()` becomes `causes(state)` filtered on `open`, newest open call first. Its order and its result for commands without a name must not change.
- Helpers are looked up once per call of `all` (`agents` by `tool_use_id`), so it stays one pass.
- `failed`: also an `Agent` call whose word is `Failed`. `done`: an `Agent` call proves only when its result came with it (not `is_async`, from `agent_spawns`) or its word is `Completed`; otherwise it only ran.
- A failed `Agent` call is also made good by the nearest later call that `is_confirmed_test` with `TestMarker::Passed`, by time: finished after the helper's `notified_at`, else after the call.

**Tests** (`src/failures.rs`)

- [ ] `the_call_that_made_it_good_is_known`: `cargo test` fails in turns 2 and 3, `git pull` then `cargo test` pass in turn 5: both `by` are the passing test, not the pull. `cargo build && git push` solved in turns 4 and 6: `by` is the one in 6. An open one has none. Fails first: no field `by`.
- [ ] `a_failure_never_retried_stays_open`: 40 turns and other work later `causes` has it with `open`, `by` none, and it is the first after a newer cause was solved.
- [ ] `a_cause_counts_its_failures`: 28 failed `cargo test` then a pass: one cause, 28 calls, `open` none. A 29th failure after it: the same cause, 29 calls, open, and `all` still says `Solved` for the first 28.
- [ ] `over_is_no_cause`: a failed `ls`, a call you refused, a denied call before a new task: `causes` is empty, `all` has three.
- [ ] `a_denied_call_is_open_until_it_runs_or_a_new_task`: denied in turn 3: open; the same allowed in turn 4: solved by it; instead a prompt with `implementation_verb` in turn 4: no cause.
- [ ] `open_is_the_open_causes`: over every fixture, every witness and the made-up sessions of `tools_page`: `open()` equals the result of the old filter (copied into the test).
- [ ] `a_helper_that_only_started_proves_nothing`: an `Agent` call with an error, then an async launch: open; the launch's notification `completed`: solved; `failed`: still open, two calls; `killed`: still open, one call. A synchronous result: solved.
- [ ] `a_helper_that_failed_is_a_failure`: launched in turn 2, notification `failed`: open, one cause; `cargo test` passes before the notification: open; after it: solved by the test. A failed test run and `cargo test` without a marker solve nothing.
- [ ] `thousands_of_failures_in_one_pass` also has 1,000 helpers, and calls `causes`.
- [ ] Every other test in the file, the Tools page's and the Coach's pass unchanged; `tests/query_compat.pins` does not move. If a pin moves, stop.
- [ ] The metric `open_failures` says decision 7 in one sentence, and that the Events page reads it (a cause, its count, what made it good).
- [ ] Commit `Failures: the cause, its count and what made it good (#92)`.

### Task 2: One set of words for an open failure

**Files:** new `src/open_failure.rs`; `src/tools_page.rs`, `src/lib.rs`.

```rust
pub struct Named {
    /// `git push`, `Edit of state.rs`, `A python3 script`, `A command`, `A helper`.
    pub what: String,
    /// `denied` or `failed`.
    pub how: &'static str,
    pub is_test: bool,
}
pub fn named(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> Named;
/// The prompt for Claude, with the label its page gives the button (today's `fix`).
pub fn fix(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> TipButton;
/// The same in one sentence for the person, without `Next: `.
pub fn next(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> String;
/// Why it is open: `needs your approval`, `denied by your settings`, a precise label, `still open`.
pub fn why(c: &Call) -> &'static str;
// moved with them, pub(crate): file_names, file_of, names
```

A move first, with no change of words: `src/tools_page.rs` keeps `Broken` and calls these. Then the helper's own words: `A helper failed`, prompt ``The helper from turn {n} failed. Do its work again.``, label `Ask for the fix`.

**Tests**

- [ ] All tests of `src/tools_page.rs`, its snapshots and `tools-rows.json` pass unchanged after the move (own commit).
- [ ] `the_next_step_and_the_prompt_agree`: one case per row of the table's Next lines: the sentence, and `fix`'s prompt names the same command. Every sentence starts with `ask Claude`, ends with a full stop and has no backtick.
- [ ] `every_precise_error_reads_as_a_sentence`: each entry of `ERROR_WORDS` through `why` and `next`; `command_failed` and `other` give `still open`.
- [ ] `a_command_without_a_name`: `$(cat x)`: `A command failed`, `ask Claude to run the command from turn 3 again …`; never an argument.
- [ ] Commits `Open failures: their words in one place (#92)`, `Open failures: a helper that failed has its own words (#92)`.

### Task 3: The page object

**Files:** new `src/events_page.rs`; `src/lib.rs`, `src/ui/fmt.rs` (`clock_from(ms, newest)`: `14:04`, or `23 Dec 14:04`), `src/query.rs` (`VERBS` gains `events-page` before `events`, 18 verbs), `src/main.rs` (`QueryWhat::EventsPage`: "The Events page: when trouble began, what made it good, what is still open.").

```rust
#[derive(Serialize)] pub struct EventsPage {
    pub empty: Option<&'static str>,       // with it only `log` may be there
    pub headline: String,
    pub caption: Option<Caption>,          // { one: [&str; 2], shared: [&str; 2], keys: Vec<Key { paint: "solved" | "open", words: [&str; 2] }> }
    pub turns: Vec<Calls>,                 // turn 1 first: { calls, solved, open }; the last two left out at 0
    pub notes: Vec<Happened>,              // the lines, at most 3, by turn
    pub also: Vec<Happened>,               // further open ones, at most 5, newest first
    pub more: Option<String>,
    pub next: Option<Next>,                // { text, button: TipButton }
    pub log: Option<[String; 2]>,
}
#[derive(Serialize)] pub struct Happened {
    pub turn: usize,
    pub state: Stand,                      // open, solved, fixed
    pub names: Vec<String>,                // longest first
    pub said: [String; 2],
}
pub fn page(state: &State) -> EventsPage;
```

`turns` is as long as the larger of `state.agg.turns` and the calls' last turn; `calls` counts every call, `solved` and `open` the failed ones by their own `now`. `causes` and `all` are read once per page. An open note stands in the turn of its newest open call, a solved one in the turn of its newest failure, a fix in the turn of `by`.

**Tests** (`src/events_page.rs`; `tests_support::drawing()` is the drawing's session on `files_page::tests_support::session(14, …)`: calls per turn 4, 6, 9, 7, 11, 8, 10, 9, 12, 6, 13, 11, 12, 10 as in `tasks/design-pane-sections/sample.json`; in turn 11 `cargo test` fails at 14:04 and a helper's notification says `failed` at 14:05; in turn 12 `cargo test` passes at 14:15 and a commit lands at 14:16; in turn 13 `git push` is automode-blocked at 14:19)

- [ ] `the_page_is_the_drawings`: every field: headline `Fine until turn 11; one thing is still open: git push`; notes `cargo test and a helper failed` / `14:04 and 14:05, solved in turn 12`, `cargo test passed, then a commit` / `14:15 and 14:16`, `git push denied` / `14:19, needs your approval`; next `ask Claude to push again, and allow it this time.`; turn 11 has `{ calls: 13, solved: 2 }`, turn 13 `{ calls: 12, open: 1 }`.
- [ ] `no_failure`: 5 turns: `No tool call has failed`, no keys, no notes, no `more`, no `next`; `turns` and `log` stand.
- [ ] `one_failure`: open (`npm test`, never retried): one note, `next` is there; solved in a later turn: two notes, `Fine until turn 2; nothing is still open`, no `next`; solved in the same turn: one note, `npm test failed, then passed`.
- [ ] `three_failures`: three open causes: three notes, all open, by turn, `also` empty, `3 things are still open`; two open and one solved: two open and the fix with `after it failed in turn 2`.
- [ ] `fifty_failures_are_not_fifty_lines`: 28 `cargo test` solved, 11 edits of one file solved, 4 of `npm run lint` solved, 4 `git push` denied and 3 `npm install` open: two things open, notes `git push denied` with `4 times`, `npm install failed` with `3 times`, and the latest fix; `more` counts the other solved causes. Fifty different open commands: 3 notes, 5 rows, `and 42 more still open`; `50 things are still open`.
- [ ] `every_cause_is_named_or_counted`: every mix of 0 to 9 open and 0 to 4 solved causes: notes, `also` and the numbers in `more` add up to all; no open cause is counted as solved; `notes.len() <= 3`, `also.len() <= 5`.
- [ ] `more_than_a_hundred_turns`: 120 turns, failures in 3 (solved in 4), 60 and 118: `turns.len() == 120`, the right turns carry `solved` and `open`.
- [ ] `a_failure_in_the_first_turn`: no `Fine until turn 1`.
- [ ] `what_needed_no_solving_is_no_trouble`: a failed `ls` and a refused call: `Nothing is still open`, no colour, no note.
- [ ] `the_open_thing_is_the_tools_pages`: on every fixture, witness and made-up session: `next` is there exactly when `tools_page::page().broken` is, and `next.button.text == broken.button.text`; the headline's count is `failures::open().len()`.
- [ ] `a_day_is_named_only_when_it_is_another`: failures 26 hours apart: `23 Dec 14:04`; the newest day plain.
- [ ] `empty_state`: no line at all: `turn 1 has not started yet`, no `log`; a prompt without a call: `no tool calls yet`.
- [ ] `no_prompt_no_output_no_argument`: marker words in prompts, results, Bash arguments, a helper's description and prompt, a commit's message: none is in the serialized page.
- [ ] Verb lists in `tests/{serve,query_round}.rs` gain `events-page`; pins and shapes do not move; `tests/clock_steps.rs` passes without a new `clock::FIELDS` entry, because nothing here is an age.
- [ ] Commit `Events: a page with when trouble began and what is still open (#92)`.

### Task 4: The timeline's new parts, and `cctop run` draws the page

**Files:** `src/ui/timeline.rs`, `src/ui/tools_page.rs` and `src/ui/agents_page.rs` (the new argument and field only), new `src/ui/events_page.rs`, `src/ui/mod.rs`, `src/ui/panels/events.rs`, `src/ui/state.rs`, `src/app.rs`, `src/ask.rs`.

```rust
// timeline.rs
pub enum Paint { Rest, Strong, Older, Plain, Failed, Solved, Open }
pub struct Scale { pub slots: usize, pub older: usize, /** Turns to a slot; 1 with an average. */ pub per: usize }
/// `turns` turns in `w` cells where several share a bar.
pub fn shared(turns: usize, w: usize) -> Scale;
pub(super) fn bars(t: &Theme, turns: &[Vec<Part>], bold: &[usize], s: Scale, w: usize, rows: usize) -> Block; // the scale from the caller
/// The parts on top in whole rows (Geometry).
fn raised(tops: &mut [(usize, Paint)]);
pub struct Note<'a> { /* as today */ pub line: Role }                // `Role::Dim` on the other pages
// events_page.rs: Layout { form, t, words, rows }, layout, page_rows, page_rows_at as on Agents
// EventsUi gains `pub log: bool, pub top: usize, pub top_max: Cell<usize>`
```

Panel 8 opens on the page. `e`: the log in the panel with all of today's keys; `Esc` first ends a search, then goes back to the page. `Enter` on either opens the full-screen log, `Esc` returns to where it was opened. On the page `/`, `n`, `g` and `G` do nothing, `j`/`k` scroll when it is longer than the panel. `captures_input` is false on the page. `open_panel` resets `log` and `top`, not the search. Footer: `e every event  Enter full screen  Esc back`, with `j/k scroll` when it applies; behind it `Esc events  / search`. Without an event `e` does nothing. `a` drafts the page's prompt when something is open, else what it drafts today.

**Tests** (`timeline.rs`, `events_page.rs`, `app.rs`)

- [ ] `turns_share_a_bar`: 0, 1, 14, 15, 16, 100, 120, 1,000 and 5,000 turns in 60 cells: at most 15 slots; `per` is 1 up to 15 and 2 at 16; every turn has a slot below `slots`; the bars' sums add up to the turns'; no two numbers touch; the first number is 1.
- [ ] `a_failed_call_is_always_seen`: 1 solved or open call of 1 to 400 in a turn, beside a turn with 400, at 4 and 7 rows, in colour, mono and ASCII: at least one cell of the bar has its paint, and the bar's height is that of the same bar without it. Without `raised` it fails for 1 of 25.
- [ ] `solved_and_open_in_one_bar`: both are seen from two rows on, `Open` on top; with one row `Open`.
- [ ] `an_open_line_is_red_all_the_way`: every cell from the bar to the corner has `crit`, the other lines are dim; two notes on one bar, one open: the shared part is `crit`.
- [ ] `the_lines_are_the_drawings` (`events_page.rs`): the drawing at 60 cells, cell for cell:

```
                                         │   │   │
✗ cargo test and a helper failed ────────╯   │   │
  14:04 and 14:05, solved in turn 12         │   │
✓ cargo test passed, then a commit ──────────╯   │
  14:15 and 14:16                                │
✗ git push denied ───────────────────────────────╯
  14:19, needs your approval
```

- [ ] `sand_orange_and_red_are_apart`: both palettes, truecolor and 256 colours: orange and red 3:1 on the background; sand against each at least 1.4:1; orange against red by hue as in `the_three_paints_are_apart`. (By hand in truecolor: sand to orange 1.58 dark, 2.06 light; sand to red 2.48 and 1.47.) If 256 colours fail, add the hue test for that pair and say so; change no palette.
- [ ] The Tools and Agents snapshots do not change by a character.
- [ ] `layout_fits_every_width`: 1 to 300: `words + 3 + t <= inner` beside; 59, 60, 99 and 100 change the form; with nothing open 100 is stacked; the drawing's caption with both keys is one row at 62.
- [ ] `events_page_snapshots` at 46, 50, 62, 80, 105, 190: `drawing`, `none`, `one`, `same_turn`, `three`, `fifty`, `fifty_open`, `long` (120 turns), `start` (no turn), `waiting` (a turn, no call), `b`. No row wider than its width. With `CCTOP_PINS_UPDATE=1` it writes `tests/pane/fixtures/events-rows.json`, as `tools_page_snapshots` does. Look at `drawing_62` beside `events-5.png`.
- [ ] `the_drawing_fits_30_rows` at 60 to 99 columns, view bar and buttons included; `fifty` too.
- [ ] `every_open_thing_with_a_row_is_whole_or_marked`: `three` and `fifty_open` at every width: each name, or its cut form, stands beside a `✗`.
- [ ] `a_shared_bar_names_the_turn`: `long` at 62: `Tool calls, 8 turns to a bar.` and `, turn 118` under its note; at 190 fewer turns to a bar.
- [ ] `the_page_reads_without_colour`: mono: `█`, `▚` and `▒` are told apart, keys and marks are there, every dim `✗` note says `solved`; ASCII caps: all ASCII. `red_is_for_what_is_open`: `none` and `same_turn` have no `crit`.
- [ ] `the_axis_is_empty`: `start` at 62: one row of 60 `─`, then `turn 1 has not started yet`, no bar and no number.
- [ ] `panel_8_has_a_page_and_a_log` (`app.rs`): `8` page; `/` does nothing; `e` log; `/ error Enter n` search as today; `Esc` ends it, `Esc` page, `Esc` dashboard; `Enter` on the page full screen, `Esc` page; `8` after another panel starts on the page at the top; without events `e` does nothing; `a` drafts ``Run `git push` again; I will allow it this time.``
- [ ] The two tests in `panels/events.rs` press `e` first; their assertions stay.
- [ ] Commits `Run: bars that turns share, a failed part that is always seen (#92)`, `Run: panel 8 opens on the Events page, e has the log (#92)`.

### Task 5: The pane draws it

**Files:** new `plugin/hooks/views/events-page.tsx`; `timeline.tsx`, `tools-page.tsx`, `agents-page.tsx`, `events.tsx`, `index.ts`, `model.ts`, `pane.tsx`.

```ts
export function eventsPageOf(answer: unknown): EventsPage | null;   // null: an older cctop, or no answer yet
export function eventsLayout(p: EventsPage, columns: number): EventsLayout;
export function renderEventsPage(p: EventsPage, columns: number, input: EventsPageInput): RenderElement;
// input as ToolsPageInput; actions?: { fill(text), log() }
export type EventsActions = { fill(text: string): void; show(body: 'page' | 'log'): void; earlier(): void };
// timeline.tsx: Paint gains 'solved' | 'open'; Scale gains `per`; shared(turns, w); Note gains `line: Style`
// model.ts: QUERY_VERBS and OPTIONAL_VERBS gain 'events-page' (before 'events'); eventsBody: 'page' | 'log' and
//           eventRows: number (both 'drawn'); actions { type: 'events.body', body }, { type: 'events.earlier' }
```

- `renderEvents`: binary missing and a failed `events` stay as they are. With a page (`isSupported(model, 'events-page')`) and `eventsBody === 'page'` the page, else `backRow('every event', 'events', …)` above the log. Without a page the log alone.
- `openPane`, `selectView('events')` and a new session set `eventsBody: 'page'` and `eventRows: EVENT_ROWS`.
- The log's first row is a `pressRow` while events are left out: `50 of 256 earlier events`; a press adds 50, up to `MAX_ROWS - 1` rows; then the row reads `the newest 119 of 306; cctop run has them all` and is no press. So the frame keeps its cap.
- The prompt goes through `fillPrompt`: an empty box only, never sent. The two buttons are one `buttonRows` call, keys `events-page-do` and `events-page-log`; the `✓` row stands under them.
- Row keys are metric ids: `open_failures` (headline, notes, `also`, `more`, Next), `tool_calls` (caption, bars).

**Tests** (`tests/pane/events-page.test.ts`)

- [ ] `the page is the TUI's, row for row` for every entry of `events-rows.json` at the six widths, after the buttons and the rows around them are taken out; without actions identical and without a Button.
- [ ] `the drawing at 62 columns`: 24 rows; both buttons on one row, in this order; the open line has the palette's `crit` from the bar to the corner.
- [ ] `the button fills the box and never sends`: one `fill` with the page's prompt, no submit; a draft is kept; the `✓` row appears and nothing moves; no label has a letter key, no Button a hotkey but the way back's `0`.
- [ ] `the log is one press away`: the button opens it with the last 50 of `events.json`, `0: events` returns; reopening the view starts on the page. `earlier events`: 306 events: a press shows 100, the next 119 and the closing words; never more than `MAX_ROWS` rows.
- [ ] `nothing open`: only the log's button; from 100 columns the form is stacked. `the empty state`: axis and words, nothing to press.
- [ ] `under 60, stacked, beside from 100`: 20 to 200 columns: no row wider than the pane; the forms change where the TUI's do; at 30 columns every button is there.
- [ ] `without colours the three parts differ`; every colour is one of the palette's, dark and light.
- [ ] `an older cctop keeps its log`: help without the verb: today's rows, no `events-page:` line under the pane. `views.test.ts` keeps its assertions; the one on 306 events allows the new first row.
- [ ] `the wanted verbs have the page`: engine want and polled round; an unchanged page draws nothing (`quiet.test.ts`).
- [ ] `the other pages' charts are as before`: `tools-page.test.ts` and `agents-page.test.ts` unchanged.
- [ ] Verb lists in `poller.test.ts`, `fixture.ts` and what else spells out the current help gain the verb.
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin`, `npm test`. Commit `Pane: the Events view says when trouble began and what is still open (#92)`.

### Task 6: Fixtures, harness, docs, live checks

- [ ] `scripts/pane-fixtures.sh`: `events-page` in the verb loop; regenerate all sets (none, `b`, `c`, `d`, `w`, `wlive`, `r353`); names into `QUERY_FIXTURES`.
- [ ] New `scripts/events-session.py <file>`: the drawing's session (14 turns, 128 calls, the helper as an `Agent` call with a `failed` notification), made-up words only; `--pushed` prints a `git push` that worked, `--fails <n>` prints `n` failed `npm test`, both to append. `tests/query_events.rs`, `the_scripts_session_is_the_drawings`: headline, three notes, Next; after `--pushed` `nothing is still open`; after `--fails 28` one note with `28 times`.
- [ ] `scripts/pane_e2e.py events`, `EVENTS_LAYOUTS = [(62, 150, 40), (80, 185, 50), (105, 245, 50)]`, one pane at a time: every text of `cctop query events-page` is on screen; a click on `Put the prompt in the box` puts the prompt in the box and nothing in Claude Code's transcript; a click on `All … events` shows the log, a click on `earlier events` more of it, `0: events` returns; the appended push turns the headline to `nothing is still open` and takes Next away; no broken line in the debug log. Add it to `make check-pane`. `check_theme` reads the Events view as well (fixture B: sand and red). What waits for a log line after a click on Events waits for the page instead.
- [ ] `docs/query.md` (the verb, what a cause is, the order of the three lines, what `more` counts, shared bars, UTC), `docs/serve.md` if it lists verbs, `README.md` and `plugin/README.md` (view table, panel 8, `e`), `plugin/skills/cctop-insights/SKILL.md` ("what is still open, when did it start"), `scripts/build-guide.py` (the page first; the log behind `e`; its line that `f` filters by kind is wrong today, `/` searches), `CLAUDE.md` (the twins, the rows pin, `pane_e2e.py events`). `make site`, and look at the pictures.
- [ ] `docs/verification/pane.md`, items 103 to 108 (iTerm2, Ghostty, kitty, WezTerm, Terminal.app, VS Code panel), each `Result: pending`: about 62 and 105 columns, dark and light; bars without seams, orange, red and sand apart, each line meets its bar and its name and the open one is red, the button fills and does not send, the log opens and comes back.
- [ ] Commits `Harness: the Events page in the real pane (#92)`, `Docs: the Events page, a live check per terminal (#92)`, `Site: the Events page (#92)`.

### Task 7: Prove it

Under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py events
python3 scripts/pane_e2e.py tools
python3 scripts/pane_e2e.py agents
python3 scripts/pane_e2e.py files
python3 scripts/pane_e2e.py coach
python3 scripts/pane_e2e.py append
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py shot <scratch folder>
make check-pane
```

Put the picture at 62 columns beside `events-5.png`, in both themes. Pair the new plugin with a `cctop` built from `77d1517` (the log, no extra line) and the old plugin with the new `cctop` (the log as before). `tests/wasm_fresh.rs` stays green without `make wasm`. `make check-contract` is red here while the installed `claude` differs from the d.ts; say so, do not regenerate.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Tests for 0, 1, 3 and 50 failures, and more than 100 turns | `no_failure`, `one_failure`, `three_failures`, `fifty_failures_are_not_fifty_lines`, `more_than_a_hundred_turns`, `turns_share_a_bar`, and a snapshot of each |
| The "solved" rule, with a failure never retried | Task 1, above all `a_failure_never_retried_stays_open`, `a_denied_call_is_open_until_it_runs_or_a_new_task`, and #89's tests, which stay; the rule in `docs/metrics.md` |
| Fits at 62; under 60; 100 and up | `layout_fits_every_width`, `events_page_snapshots`, `the_drawing_fits_30_rows`, pane `under 60, stacked, beside from 100` |
| Empty state | `empty_state`, `the_axis_is_empty`, snapshots `start` and `waiting`, pane `the empty state` |
| Same words and numbers in TUI, pane, `cctop query` | pane `the page is the TUI's, row for row`, `the_open_thing_is_the_tools_pages`, the harness's comparison with `cctop query events-page` |
| Light and dark, no meaning by colour alone | `sand_orange_and_red_are_apart`, `the_page_reads_without_colour`, pane `without colours the three parts differ`, `pane_e2e.py theme` |
| `make check-pane` passes, a live check per terminal pending | Task 7; items 103 to 108 |
| "With many failures" and the log one press away | `every_cause_is_named_or_counted`, `panel_8_has_a_page_and_a_log`, pane `the log is one press away`, the harness clicks |

**Riskiest assumption, test first (Task 1):** that `failures.rs` can say which call made a failure good without changing which ones are open. `open_is_the_open_causes` and the untouched pins hold it. The only intended change is decision 7.

**Not proven by this plan:** the look in a real terminal (the pending items), a real `failed` notification of a helper (none was found in local sessions, so its shape is the parser's), 2.1.332 in a real pane, Linux and CI. Known limits, for `docs/query.md`: `cargo test a` failing and `cargo test b` passing are the same kind of command; a retry behind a pipe solves nothing; times are UTC; `cctop run` writes the coach's own events into its log, so its count can be higher than `cctop query`'s; the last of several shared bars may hold fewer turns than the others.
