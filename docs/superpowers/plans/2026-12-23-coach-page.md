# The Coach Page: Implementation Plan (issue #88)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Coach view says in one second why its tip matters: the cost of every turn as a warming hill, the tip in a filled band, three short sentences, the prompt, one button, then one line each for cache and tests. The same rows in `cctop run`, the pane and `cctop query coach`.

**Architecture:** A new `src/coach_page.rs` builds `page` inside the coach object: every word finished, two chart specs on one scale. `src/ui/coach_page.rs` holds the geometry and draws it in the TUI; `plugin/hooks/views/coach-page.tsx` is its twin, row for row. `cctop` draws the two chart boxes through the machinery of #77 (`Screen::Coach`). Today's cards stay whole and become what `Why?` opens.

**Tech stack:** Rust (existing crates), TypeScript function hooks, Python harness. No new dependency.

**Spec:** issue #88 (look decided 2026-12-19, keys and non-cost tips decided 2026-12-23), rules in #66. Approved drawing: `.claude/design-approved/coach-6.png` (source: `mix` in `tasks/design-pane-sections/sections/coach.mjs`, big digits in `kit.mjs`). Pattern to copy: #79's files `src/overview_page.rs`, `src/ui/overview_page.rs`, `plugin/hooks/views/overview-page.tsx`, `tests/pane/overview-page.test.ts`.

## Global constraints

- Work only in this worktree, branch `fluid-0.12.0`, base `c33a950`. Local commits only. `(#88)` in every subject, prose subjects, the two attribution lines of the session. Never `git stash`, never `git add -A`. Do not commit `HANDOVER.md`, `.claude/` or this plan.
- Public repo: no local paths, session ids or email in commits or files.
- Claude Code runs only through `scripts/pane_e2e.py`: no login, no model call, at most two panes. Do not touch `~/.claude` or `~/.cctop`, or kill a process you did not start. Remove your temporary folders.
- Every commit passes `make check && npm test`. A change under `crates/cctop-charts/src` carries `make wasm`. Long and timing runs go under `caffeinate -s -i`, one after the other. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Generated files are regenerated, never edited.
- `npm run typecheck` must pass against 2.1.332; the validator rules in `CLAUDE.md` apply (never a local named `h`).
- No prose: a command appears only as its shape, never as `input_summary`.
- Live-terminal checks are added as `Result: pending`.
- Existing fields of `coach`, `advice` and `dashboard` keep their names and types.

## Decisions this plan makes (Proposed; the maintainer may object)

1. **`w` opens today's Coach view** (the card in full, Up next, the four lights) with `0: coach` to go back. So limits and later tips are one press away. Without a tip the button stays, as `w  Limits and later tips`. A changed nudge does not close it; opening the pane, choosing the view and `/clear` start on the page.
2. **`p` is the tip's one action:** put the prompt or slash command in the box; `Copy the rule` for an allow rule or a setting; `Open the agents view` for that key. A tip with nothing to press has no `p`. Its other buttons are behind `Why?`. A key the person must press is a step above the prompt (`Press Esc first, then:`), never a button.
3. **Start-fresh tips** are A23, A30 and A42 (`Advice.fresh`). Only they get the "after /clear" block.
4. **A23 and A42 share one hand-off prompt**, the ticket's: `Write a short hand-off note to HANDOFF.md: goal, decisions, open items, next step.` A23 had no fix prompt. This changes `fix_prompt` and `actions` of those two rules in `coach` and `advice` on purpose, so the pins of the fixtures where they fire move. A30 keeps `/clear`: a note there would pay for the cold cache it warns of.
5. **The estimate** is the last turn again with a small context: the last turn's cost, with `start - fresh` tokens fewer cache reads in each of its calls (`start`: context of its first call; `fresh`: the prefix, at least 20k, as A42 has it). Writes stay, so the saving is never overstated by a rebuild and never negative. Shown from $0.05 and 10 % of the turn; below that, or without a price, there is no block and the sentence names tokens.
6. **Long sessions** follow #79: the newest turns that fit and one grey column for the average of the older ones.
7. **The big number** compares the last turn with the leftmost column, whose value stands under it: `the cost of turn 1`, or `the average of turns 1 to 47`. Only from 2×. Where bars reach into it, it is one line above the chart instead (`5× the cost of turn 1`). A first turn dearer than the last is common, then there is no number.
8. **Last turn** is the newest turn that made a call, as on the Overview.
9. **The band's right end says `now` or `later`** for those classes, so the band's colour is not the only sign. NEXT has none: that is the approved picture.
10. **The Overview's band takes the same title and button** when the coach object has a page. Two titles for one tip would break "same words".
11. **Untested edits** are `State::edits_since_check()`, what the rework light and the TUI count.
12. **`cctop run`:** `c` opens the page. `e`, `1`-`4`, `n`, `N`, `$` open today's card, `Esc` returns to the page, then to the dashboard. `Enter`, `x`, `X`, `l`, `c` work on both. The page has no buttons and no `›` there.
13. **From 100 columns the words stand beside the chart**, Cache and Tests under the chart.

## Geometry (one definition, two twins)

`inner = columns - 2`, a margin of one cell. `AFTER = 18` (a gap of 4 and 14 cells of block and labels).

| Form | Chart rows | Cells a turn, at least | Left part | Words |
|---|---|---|---|---|
| `Narrow`, under 60 | 5 | 2 | `inner` | `inner` |
| `Stacked`, 60 to 99 | 9 | 3 | `inner` | `inner` |
| `Beside`, 100 and up | 9 | 3 | `inner - words - 3` | `min(60, 48 + (inner - 103).max(0) / 4)` |

`room = left - AFTER` with an after block, else `left`. Under 40 inner cells the block is left out (sentence 3 says it). `slots = max(1, room / base)`; `turn = clamp(room / shown, base, 8)`, so few turns make wide columns.

| Columns | Slots with block | Slots without |
|---|---|---|
| 50 | 15 | 24 |
| 62 | 14 | 20 |
| 80 | 20 | 26 |
| 99 | 26 | 32 |
| 100 | 9 | 15 |
| 105 | 11 | 17 |
| 190 | 35 | 41 |

**Rows, `Stacked`, as the pane shows them:** views 1 · blank or the one-line number 1 · chart 9, values, names (11) · blank 1 · band 3 · sentences and prompt, 7 together with a blank between them (8) · blank 1 · buttons 1 = **27** · blank or `✓ In your prompt box, not sent.` 1 · Cache 1 · Tests 1 = **30**.

Sentences take at most 5 rows at 60 cells, and at most 4 with a prompt; the prompt block (step, prompt, then) gets the rest of the 7, at least 3. A prompt too long is cut with `…`; the button fills all of it and `Why?` shows it whole.

**`Beside`:** left the chart block (11), blank, Cache, Tests; right the band, sentences, blank, prompt, blank, buttons. At most 19 rows. **`Narrow`:** no blank rows, the band one row, cells only.

## File map

| File | Change |
|---|---|
| `crates/cctop-charts/src/{spec,lib}.rs`, `kinds/{mod,bars}.rs`, its tests | `Kind::Hill` |
| `src/metrics/cost.rs`, `src/ui/state.rs`, `src/metrics/registry.rs`, `docs/metrics.md`, `README.md` | the estimate after `/clear` |
| `src/advisor/mod.rs`, `src/advisor/rules/*.rs`, `src/copy_docs.rs`, `docs/coach-copy.md` | `tip`, `why`, `before`, `then`, `fresh` |
| new `src/coach_page.rs`; `src/coach.rs`, `src/lib.rs`, `src/overview_page.rs`, `src/clock.rs` | the page object |
| new `src/ui/coach_page.rs`; `src/ui/coach_view.rs`, `src/ui/state.rs`, `src/app.rs` | the TUI |
| `src/pane_draw.rs`, `src/query.rs`, `src/serve.rs`, `src/main.rs`, `src/mcp.rs` | drawings and slots |
| new `plugin/hooks/views/coach-page.tsx`; `coach.tsx`, `overview-page.tsx`, `index.ts`, `model.ts`, `poller.ts`, `engine.ts`, `charts.ts`, `pane.tsx` | the pane |
| `tests/{pane_boxes,query_compat,serve,clock_steps}.rs`, new `tests/query_coach.rs`, new `tests/pane/coach-page.test.ts` | tests |
| `scripts/pane-fixtures.sh`, `scripts/pane_e2e.py`, `docs/{query,serve,mcp}.md`, READMEs, `site/`, `docs/verification/pane.md`, `CLAUDE.md` | fixtures, harness, docs |

---

### Task 0: Two assumptions, before any code is kept

Both in a throwaway change, one harness pane, nothing committed.

- [ ] **A Box with `position="absolute"` lies over a `Raster` and over an `Image`.** The typings say it paints over what comes before it; the repo has only used it over text and in hover. Put two text rows over the Overview's cost chart at 62 columns, in cells, then with `--charts image`. Look at `pane.shot`. If it fails over an `Image`, use the one-line number in image mode. If it fails over a `Raster`, use the one-line number always and tell the maintainer: it departs from the approved picture.
- [ ] **30 rows are 30 rows.** Open a pane with a 62-cell body in a terminal of 30 rows and count the body rows it shows. The buttons end on row 27, so 27 is enough. With fewer, take the missing rows from the chart (not under 7) and change the table above.

### Task 1: Charts: a hill without gaps

**Interfaces**

```rust
// spec.rs
pub enum Kind { /* existing */ Hill }   // "hill": bars side by side, no gap, no marks
// kinds/bars.rs: `cells` and `picture` ask `joined(spec) = spec.kind == Kind::Hill`
//   and use slots.span / the whole slot, square corners, instead of slots.cols / two thirds.
```

A `Warm` point takes the ramp step of its height, the fold is `dim`, any other role is its colour. The after block is a `Hill` with one slot, role `Accent`, and the same y axis as the cost chart.

**Tests** (`crates/cctop-charts/tests/render.rs`)

- [ ] `a_hill_has_no_gaps`: 14 turns, 42 × 9: every cell of the bottom row is painted; the same spec as `Bars` has 14 blank cells there. Fails: no `Hill`.
- [ ] `a_hill_warms_with_its_height`: rising values: the columns' ramp steps never go down, the highest is the last step, the lowest is not.
- [ ] `a_hills_fold_is_grey`: `fold = Some(first x)`: that slot is `theme.dim`, the others are as without it.
- [ ] `two_hills_on_one_axis_agree`: value 0.53 with `y.to = 2.33` fills the same number of eighths in the 14-slot chart and in the one-slot chart.
- [ ] Add the kind to `every_kind_has_a_fixture`, the degenerate specs, `label_fields_are_never_drawn`, the picture hashes and `small_png_stays_under_the_bound`. Existing hashes must not move.
- [ ] `make wasm`; commit `Charts: a hill of turns without gaps (#88)`.

### Task 2: What a turn costs after `/clear`, in one place

**Interfaces**

```rust
// src/metrics/cost.rs, pure
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreshTurn { pub turn: usize, pub last: f64, pub fresh: f64 }
impl FreshTurn {
    pub fn saving(&self) -> f64;           // last - fresh, never negative
    pub fn worth_showing(&self) -> bool;   // >= $0.05 and >= 10 % of last
}
/// `calls`: the last turn's, in order; `last`: what the turn cost, helpers included.
pub fn fresh_turn(p: &Pricing, model: &str, turn: usize, calls: &[Usage], last: f64, fresh_ctx: u64) -> Option<FreshTurn>;

// src/ui/state.rs
pub fn fresh_context(&self) -> u64;             // context().prefix.max(20_000); A42 uses it too
pub fn fresh_turn(&self) -> Option<FreshTurn>;  // the newest turn that made a call; #93 takes its saving from here
```

Each call is priced again at its own new length (`Pricing::estimate_all`), so a turn above a long-context price falls to the short one. Helpers' cost and output stay.

Registry, panel "Coach": `cost_after_clear`, unit USD, sources D2 and D9, `≈ always`, caveat "a turn like the last one; the first turn after /clear also writes the cache". Regenerate `docs/metrics.md` and the README block.

**Tests**

- [ ] `a_fresh_turn_reads_less_and_does_the_same_work`: two calls at 400k and 410k cache reads, fresh 20k: the result equals the two calls at 20k and 30k priced by hand, with the same output.
- [ ] `a_fresh_turn_is_never_dearer`: contexts of 5k, 20k, 400k, a turn that only wrote cache, a turn without calls: the saving is 0 or more, no NaN.
- [ ] `a_long_context_price_falls_away`: a model with a long-context row, 300k to 20k: priced at the short row.
- [ ] `helpers_stay_in_the_price`: `last` includes $1 of a helper: `fresh >= 1.0`.
- [ ] `no_price_no_estimate`: an unknown model gives `None`.
- [ ] `the_estimate_has_a_metric`: `registry::get("cost_after_clear")` exists and is an estimate; `metrics_md` and README freshness tests pass.
- [ ] Commit `Cost: what a turn would cost after /clear, estimated in one place (#88)`.

### Task 3: Rules: a title that says what to do, three sentences

**Interfaces** (`src/advisor/mod.rs`)

```rust
pub struct Words {
    /* existing */
    pub tip: &'static str,        // the band: what to do, at most 40 cells
    pub why: [&'static str; 3],   // what happens, what it costs, what you gain; *bold*
    pub before: &'static str,     // a step above the prompt, or ""
    pub then: &'static str,       // a step below it, or ""
}
pub struct Advice { /* existing */ pub fresh: bool, pub tip: String, pub why: [String; 3], pub before: &'static str, pub then: &'static str }
pub const HANDOFF: &str = "Write a short hand-off note to HANDOFF.md: goal, decisions, open items, next step.";
```

`complete` fills them like `body`. `tip`, `why`, `before`, `then` and `fresh` are not serialized with the old fields: they leave only in `page`.

New holes: A13 `left` (`spoken(exhaustion - now)`); A30 `fresh` (`fmt::tokens(state.fresh_context())`); A23 and A42 `price` and `gain`, two finished sentences from `fn fresh_sentences(state) -> (String, String)`:

- `price`: `Your last turn cost *$2.33*, the first one $0.46.` when the last is at least the first, else `Your last turn cost *$0.36*.`; without a price an empty string.
- `gain`: `A fresh start would save *about $1.80 per turn*.` when `worth_showing`, else `A fresh start begins at *about 49k tokens*.`

**The words** (`*` is bold; a hole keeps the format it has in `body`)

| Rule | Tip | 1 | 2 | 3 |
|---|---|---|---|---|
| A01 | Avoid the next cache rebuild | In turn {turn} {cause}. | *{tokens}* tokens were written again{usd}. | {habit} |
| A02 | Reply before the cache expires | You were away for {gap} before turn {turn}, and the cache lives {ttl}. | *{tokens}* tokens were written again{usd}. | A reply in time only re-reads them. |
| A03 | Keep tool output small | {tool} results fill *{tokens}* tokens, {share} of the window. | Every later call re-reads them. | Narrow commands keep the rest of the session cheaper. |
| A04 churn | Stop re-reading after each edit | {file} was edited and read again *{n} times*. | Each read adds about {tokens} tokens. | The edit's own result already shows the new text. |
| A04 | Stop reading the same file again | {file} was read *{n} times* with no edit in between. | Each read adds about {tokens} tokens. | Reading only the lines needed costs a fraction. |
| A06 retrigger | Compact with a focus at the next stop | The last compaction left {after} tokens, close to the limit of {threshold}. | The chat is shortened again *within a few turns*, and detail is lost each time. | Naming a focus keeps what matters. |
| A06 | Compact with a focus at the next stop | This chat was shortened *{n} times*, last from {before} to {after} tokens. | Detail is lost each time, and Claude reads files again. | Naming a focus keeps what matters. |
| A07 | Turn off an idle MCP server | {server} has been idle for {idle}. | Its {count} add about *{tokens}* tokens to every request. | Without it every call is smaller. |
| A07 plugin | Turn off an unused plugin | {plugin} was not used in {startups} startups. | It adds about *{tokens}* tokens to every request. | Without it every call is smaller. |
| A08 fable | Use less thinking for routine edits | *{share}* of the output of the last five turns was thinking, mostly on edits. | Thinking is billed as output. | /effort medium is enough here; raise it again for design. |
| A08 | Use less thinking for routine edits | as above | as above | Set /effort medium at the next /clear: now it would rebuild the cache. |
| A09 | Allow this command for good | You approved {shape} {count}. | Claude waited *{wait}* in all. | With the rule {rule} it stops asking. |
| A10 | Run long commands in the background | {what} ran for *{duration}* in the foreground. | Claude waited and did nothing else. | In the background it keeps working and hears when the command ends. |
| A11 paste | Give Claude the path, not the paste | Turn {turn} carried a paste of {lines}. | That is about *{tokens}* tokens{usd}, and every call re-reads them. | With a path Claude reads only the part it needs. |
| A11 | Send less new text at once | Turn {turn} sent about *{tokens}* tokens of new input{usd}. | They stay in context, and every call re-reads them. | With a path Claude reads only the part it needs. |
| A12 | Put several requests in one message | You sent *{n}* prompts in the last hour, half of them {median} characters or less. | Every turn re-reads {ctx} tokens{usd}. | One longer message pays that once. |
| A13 | Slow down before the 5-hour limit | {used} of the 5-hour limit is used. | At this pace you reach it in *{left}*, {early} before it resets. | Sonnet roughly doubles the time left. |
| A13 cheap | Slow down before the 5-hour limit | as above | as above | /effort medium makes it last longer. |
| A14 | Use Sonnet for search agents | The {agent} agent made {searches} searches and no edits on Opus. | That cost about *{opus}*; on Sonnet it is about {sonnet}. | The main thread can stay on Opus. |
| A16 | Make the slowest hook asynchronous | Hooks add *{per_turn}* to every turn, {share} of its time. | The slowest is {hook}, {total} in all. | Asynchronous, it no longer holds up the turn. |
| A17 | Trim what every request carries | Every request starts with the same *{prefix}* tokens. | That costs about {per_turn} per turn. | A shorter CLAUDE.md and fewer tools make every call smaller. |
| A19 | Reply before the cache expires | The cache of your {tokens}-token context expires in *{left}*. | After that your next message writes it all again. | A reply before then only re-reads it. |
| A21 | Switch back to the old model | {what} while the cache was warm. | The next request writes all *{tokens}* tokens again{usd}. | Switching back in time saves that. |
| A21b | Switch models now if you want to | The cache is cold. | The next request writes all *{ctx}* tokens again whatever you do. | A /model or /effort change adds nothing to that. |
| A23 | Start fresh after this task | Claude re-reads *{ctx} tokens* on every call. | {price} | {gain} |
| A25 | Let a helper agent search | Claude made *{n}* read-only calls in a row in this chat. | They added {tokens} tokens that every later call re-reads. | An Explore agent searches in its own context and returns a summary. |
| A27 | Make the loop cheaper | The loop wakes this session every {interval}. | Each time it re-reads {ctx} tokens, about *{per_hour}* an hour. | A /clear first, or a longer interval, cuts that. |
| A30 | Start fresh if the task is done | No call for {idle}, so the cache is gone. | Your next message writes all *{tokens}* tokens again{usd}. | After /clear it is about {fresh}. |
| A30 resume | Start fresh if the task is done | Claude Code says the cache has likely expired. | as above | as above |
| A32 | Run the tests now | Claude edited {files} {ago} ago. | No test has checked *{edits}* since. | A failure found now is cheap to fix: the files are still in context. |
| A33 | Test the commit before you push | Commit {sha} has *{edits}* that no test checked. | If it breaks, the fix is a second commit or a force-push. | Tested now, you can still amend it. |
| A33 failed | Test the commit before you push | Commit {sha} went in right after a *failing test*. | as above | as above |
| A34 | Ask for a plan first | Your last prompt is long ({chars} characters) and plan mode is off. | Claude acts on its first reading of it. | A plan costs one short turn, and you can correct it. |
| A36 | Rewind and say it again | You corrected Claude *{n} times* in a row. | Each correction patches a wrong picture of the task. | Back at turn {turn}, Claude can restate the task first. |
| A38 | Stop the retries | Claude keeps repeating calls that fail: {causes}. | Each retry re-sends *{ctx}* tokens{per_call}. | The missing fact ends it. |
| A40 | Get a review before you merge | PR #{pr} changes {files} (+{added}/−{removed}) and has *no review*. | The session that wrote it misses its own assumptions. | /code-review looks at it with fresh eyes. |
| A41 | Answer Claude | {what} *{since}* ago. | Nothing moves until you answer. | {hint} |
| A42 | Start fresh before the next task | {why}. Claude re-reads *{ctx} tokens* on every call. | {price} | {gain} |
| A43 | Check that nothing was lost | Claude ran *{what}* with uncommitted changes. | Rewind does not bring back what a shell command removed. | git reflog and git stash list show what can still be saved. |
| A44 | Say whose edit counts | You and Claude both changed *{file}* this turn. | One of you works from an old copy, so a change can get lost. | Say which version wins, and nothing is dropped. |
| A45 deny | Tell Claude another way | Your settings deny *{shape}*. | Claude cannot run it, however it tries. | Another way, or what you need, ends that. |
| A45 | Allow the blocked command | Auto mode blocked {shape} *{n} times*{when}. | Three blocks in a row pause it. | With the rule {rule} it goes through. |
| A46 | Repeat your constraints | Your long prompt in turn {turn} is *{back}* tokens back. | At {ctx} tokens Claude pays less attention to it. | Repeating the three that matter costs little. |
| A47 rate_limit | Wait for the reset | The turn ended on {limit}{resets}. | Sending again now hits *the same limit*. | After the reset the same message goes through. |
| A47 rate_limit_model | Wait, or switch the model | as above | as above | Another model has its own weekly limit. |
| A47 spend | Raise the spend limit | The spend limit is reached. | *Nothing runs* until it is raised or you switch account. | After that, send your message again. |
| A47 auth | Log in again | Claude Code could not log in. | *Nothing runs* until that works. | /login or a valid API key fixes it. |
| A47 too_long | Make the context smaller | The context is bigger than the model's window. | The request was refused, and *the next one will be too*. | /compact or /clear lets it through. |
| A47 | Wait a minute, then send again | The turn ended on an API error ({error}). | Your message got *no reply*. | Claude Code retries server errors by itself. |
| A48 | Look at why agents failed | Agents cost about {total} this session. | About *{waste}* of it, {share}, brought nothing back. | A narrower task, or a prompt that asks for a result, usually fixes it. |

`before`: A36 `Press Esc twice to rewind first, then:`, A38 `Press Esc first, then:`. `then`: A23 and A42 `Then /clear, then start with the note.` All others empty. If a case of `{cause}` or `{causes}` does not fit, add a short phrase to `PHRASES`; do not shorten `body`.

**Known test command.** Make `known_test` `pub(crate)`. Its shape can be a runner without the script (`npm run`, `pnpm run`, `yarn run`, `bun run`, `deno task`): return "the tests" for those, as for `npx`.

**Tests** (`src/advisor/rules/mod.rs`; they run over the witnesses of `witness::all` and the fixtures)

- [ ] `every_tip_says_what_to_do_in_three_sentences`: for each rule and variant: `tip` is 1 to 40 cells and has no `·` or `ctx`; three sentences; each ends in `.`; no `{`; an even number of `*`. Fails: no field.
- [ ] `the_reason_fits_its_rows`: every witness with the widest holes (names of 40 cells, `1.24M`, `$125.00`): wrapped at 60 cells at most 5 rows, at most 4 with a prompt; at 48 cells at most 6.
- [ ] `only_start_fresh_tips_are_fresh`: exactly A23, A30, A42.
- [ ] `the_hand_off_prompt_is_one`: A23 and A42 both have `HANDOFF` as `fix_prompt` and as their first action; `act()` returns it.
- [ ] `the_dollars_are_the_estimates`: A23's `gain` holds `money(state.fresh_turn().saving())`; without a price no `$` in any sentence of A23 or A42.
- [ ] `a_dearer_first_turn_is_not_named`: first $2.31, last $0.36: no "the first one".
- [ ] `a_script_runner_is_the_tests`: `npm run test:unit` gives "the tests", `npm test` stays.
- [ ] `coach_copy_md` gets the columns Tip and Why; `cargo run -q -- coach --copy-md > docs/coach-copy.md`. The no-prose test `coach_and_advice_carry_no_prose` also reads `page` (Task 4).
- [ ] `CCTOP_PINS_UPDATE=1 cargo test --test query_compat`: only `coach`, `advice` and `dashboard` lines of fixtures where A23, A42 or a renamed test command fires may move. Name them in the commit body.
- [ ] Commit in two steps: `Advisor: one hand-off prompt for both start-fresh tips (#88)`, `Advisor: a title that says what to do and three short sentences per rule (#88)`.

### Task 4: The page object

**Interfaces** (`src/coach_page.rs`; `Coach.page`, `coach::snapshot_at(state, engine, columns: Option<u16>)`, `snapshot` = `None`)

```rust
pub struct CoachPage {
    pub slots: Vec<Slot>,              // {x, label, fold}: the chart's turns
    pub charts: Vec<PageChart>,        // "cost", then "after" when there is an estimate; none without a price
    pub no_chart: Option<String>,      // "No price for this model." / "No turn yet."
    pub headline: Option<Headline>,
    pub ends: Option<(End, End)>,      // under the chart, left and right; one slot: both the same
    pub after: Option<After>,
    pub tip: Tip,
    pub cache: Lane,
    pub tests: Lane,
}
pub struct PageChart { pub id: &'static str, pub title: String, pub spec: ChartSpec, pub drawn: Option<Drawn> }
pub struct End { pub value: String, pub name: String }       // "$0.46" "turn 1" / "$0.62" "turns 1 to 47"
pub struct Headline { pub art: [String; 5], pub label: [String; 2], pub line: String }
pub struct After { pub value: String, pub name: &'static str, pub words: [String; 3] }  // "≈$0.53", "after /clear", ["about", "$1.80 less", "per turn"]
pub struct Run { pub text: String, pub bold: bool }
pub struct Tip {
    pub rule: Option<&'static str>,
    pub class: Option<Urgency>,
    pub title: String,                 // "Nothing to do right now"
    pub side: &'static str,            // "now", "later" or ""
    pub why: Vec<Run>,
    pub before: &'static str, pub prompt: Option<String>, pub then: &'static str,
    pub button: Option<TipButton>,     // { label, kind: fill | copy_rule | copy_setting | agents, text }
}
pub struct Lane {
    pub name: &'static str,            // "Cache", "Tests"
    pub marks: Vec<LaneMark>,          // { x: slot's x, glyph: '◆' '✗' '✓', role, word: "failed" }
    pub text: String,                  // "rebuilt after a model switch, turn 6, $0.21"
    pub short: String,                 // without the turn
    pub press: Option<String>,         // the Tests row's prompt, only with untested edits
}
```

- Take `older`, `mean` and `Turns::cost` from `overview_page.rs` (`pub(crate)`), do not copy them. Turns end at the newest that made a call; a turn without a call is a gap of 0.
- `columns` gives the slots through `ui::coach_page::layout`; `None` gives those of 62 columns.
- **Tip** comes from the slot nudge only while `engine.exposed`. Otherwise the title is `Nothing to do right now`, on the control arm `The coach is off for this session`, both without a rule, prompt or button.
- **After** needs `advice.fresh` and `worth_showing`.
- **Cache:** the last rebuilt turn (located or not, `PerTurn::rebuilt`), its cause in few words (`after a model switch`, `a tool change`, `an edited message`, `a system prompt change`, `an effort change`, `a pause`, `a settings change`, else only `rebuilt`), its cost from `verdict::rebuild_costs` when priced. None: `never rebuilt, 99% reused`. First turn or no call: `nothing to reuse yet`.
- **Tests:** the last confirmed check as `✓` or `✗` at its turn, and an earlier failed one in another slot as `failed ✗`. Text: `16m ago`, with edits `16m ago, 3 edits since`, after a failure `failed 16m ago, 3 edits since`; without any check `no test run yet` and, with edits, `no test run yet, 3 edits`. Ages through `State::ages()`.
- **`press`:** `Some` only when `edits_since_check() > 0`: ``Run `cargo test` and fix what fails.`` with `known_test`; `Run this project's tests and fix what fails.` when that is `None` or "the tests".
- A mark whose turn is folded stands on the fold, and `text` names the turn.
- `clock::FIELDS`: `coach` `page.tip.**`, `page.tests.text`, `page.tests.short`, `Step::Clock`. `page.charts` must not need an entry.

**Tests** (`src/coach_page.rs`; `test_support::fresh()` builds 14 turns from 50k to 412k context whose last turn fires A23)

- [ ] `the_hill_is_the_overviews_cost`: for every fixture and slot count 1, 14, 35: the cost points equal those of `overview_page::page` for the same turns; the after point equals `state.fresh_turn().fresh`, on the same y axis.
- [ ] `the_after_block_is_only_for_start_fresh`: `fresh()` has it; every other witness and every fixture without A23, A30 or A42 has not, and still has the cost chart.
- [ ] `the_big_number_names_what_stands_at_the_left`: 14 turns: `5×`, `the cost of turn 1`; 60 turns: `the average of turns 1 to 47`; ratio 1.9 and fixture B (the first turn is dearer): none.
- [ ] `a_test_press_only_with_untested_edits`: an edit after a passed test: `Some` with `cargo test`; a test after it: `None`; edits and never a test: the project's sentence; no edits: `None`. The age is there in all cases with a check.
- [ ] `the_test_command_is_a_shape`: `cargo test secret_name -- --nocapture`: neither `secret_name` nor `--nocapture` anywhere in `page`.
- [ ] `a_failed_run_before_a_passed_one_keeps_its_mark`; `the_last_rebuild_says_why_where_and_how_much` (fixture R); `an_unlocated_rebuild_names_no_cause`.
- [ ] `nothing_to_do_keeps_chart_and_lanes`: a session without a nudge: the title, no `why`, no button, `charts[0]` and both lanes present. The control arm says it is off, and no word of the nudge is in `page`.
- [ ] `an_empty_session_does_not_panic`; `without_a_price_there_is_no_chart_and_no_dollar`.
- [ ] `coach_and_advice_carry_no_prose` covers `page`. `tests/clock_steps.rs` passes with the three entries and fails without them.
- [ ] `tests/query_compat.rs`: `before_the_page` strips `page` from `coach` too; the pins do not move in this commit.
- [ ] Commit `Coach: a page with the cost of each turn, one tip, cache and tests (#88)`.

### Task 5: `cctop run` draws the page

**Interfaces** (`src/ui/coach_page.rs`)

```rust
pub enum Form { Narrow, Stacked, Beside }
pub struct Layout { pub form: Form, pub inner: usize, pub left: usize, pub words: usize, pub rows: usize, pub base: usize, pub slots: usize, pub after: bool }
pub fn layout(columns: u16, after: bool) -> Layout;
pub fn dims(p: &CoachPage, id: &str, columns: u16) -> (u16, u16);     // "cost": shown × turn; "after": 6 (Narrow 4)
pub fn number_fits(p: &CoachPage, columns: u16) -> bool;              // the art's and the label's cells are free of bars
pub fn lane(l: &Lane, p: &CoachPage, columns: u16, width: usize) -> Vec<LaneRun>;  // name, ┈, marks, words
pub fn page_rows<'a>(t: &Theme, p: &CoachPage, columns: u16) -> Vec<Line<'a>>;     // never buttons or ›
// ui/state.rs: CoachUi { /* existing */ pub card: bool }
```

A lane's words stand right of the last mark when they fit, else left of the first one, else the short words, else cut. A second mark closer than its word needs loses the word, then the mark.

**Tests**

- [ ] `layout_fits_every_width`: 20 to 300: left + gap + words ≤ inner; the slot table above.
- [ ] `coach_page_snapshots`: `fresh()`, `fresh60()` (60 turns), fixture B, `quiet()` (no nudge), `untested()` at 50, 62, 80, 105, 190. No row wider than the terminal. Look at them next to `coach-6.png`.
- [ ] `the_tip_its_reason_and_its_button_are_in_30_rows`: for every witness and fixture at 60 to 99 columns the row of the buttons is at most 27 and the last row at most 30; `Beside` at most 19 rows below the views.
- [ ] `the_number_never_covers_a_bar`: 14 random hills with a fixed seed: where `number_fits`, no painted cell is under it; else the one-line form is there.
- [ ] `lane_marks_stand_under_their_turn`: the mark's column lies in its slot's cells at every width.
- [ ] `empty_state_as_described`: chart, `Nothing to do right now`, Cache, Tests, in this order; no prompt.
- [ ] `the_page_reads_without_colour`: `NO_COLOR` and ASCII: the band's title, `now`, `later`, `failed` and the marks' shapes are there.
- [ ] `c_opens_the_page_and_e_the_card` (`app.rs`): `c` page, `e` card, `1` the card with that light, `Esc` page, `Esc` dashboard; `x` and `Enter` on the page act on the slot.
- [ ] The card's snapshots and `card_text_is_the_coach_object` stay unchanged: their helper sets `card = true`.
- [ ] Update `FOOTER` for the page (`c dashboard  Enter act  x snooze  e why  q`) and the help. Commit `Run: the coach view opens on its page, e shows the card (#88)`.

### Task 6: `query`, `serve`, MCP

**Interfaces**

```rust
// pane_draw.rs: Screen::Coach, BODIES gains "coach"
pub fn coach_boxes(p: &CoachPage, columns: u16) -> Vec<PaneBox>;   // "coach-cost", "coach-after"
impl PaneDraw { pub fn draw_coach(&mut self, p: &mut CoachPage); }  // shares the memo loop with draw()
// query.rs
pub fn coach_drawn(state: &State, snooze: Option<(&str, bool)>, draw: Option<&mut PaneDraw>) -> Value;
```

- With `--columns` the page keeps the turns of that width on any screen; `drawn` is filled only with `--body coach`. `coach --line --columns` stays as it is. The overview is drawn only when the screen is not the coach.
- `serve.rs`: the verb whose answer carries the drawings is `coach` for `Screen::Coach`, else `overview`; `round`, `forget` and `keep_only` ask one helper, not the word `"overview"`. `pictures()` already reads `page.charts`.
- `cctop_coach`'s MCP description names the page.

**Tests**

- [ ] `boxes_of_the_coach_are_the_tui_dims` at every width of `tests/pane_boxes.rs`; both boxes are planned as pictures from 60 to 190 columns.
- [ ] `tests/pane_boxes.rs`: entries for `body: "coach"` with the coach page beside them; rewrite the pin; the lines of the other screens do not move.
- [ ] new `tests/query_coach.rs`: `columns_sets_the_turns`, `body_coach_draws_two_boxes`, `a_snooze_answers_with_the_same_page_width`, `the_words_are_the_tuis` (the texts of `page` are all in `page_rows`).
- [ ] `tests/serve.rs`: `a_coach_want_draws_the_coach` (pictures `coach-cost`, `drawnFor.body == "coach"`, none of the overview's), `going_back_to_the_overview_sends_its_pictures_again`, `a_tools_view_gets_no_pictures`.
- [ ] Commit `Query, serve: the coach's charts drawn at the pane's boxes (#88)`.

### Task 7: The pane draws the page

**Interfaces**

```ts
// views/coach-page.tsx (pure)
export function coachPageOf(query: unknown): CoachPage | null;        // null: an older cctop, today's cards
export function coachLayout(columns: number, after: boolean): CoachLayout;
export function coachJobs(p: CoachPage, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[];
export function renderCoachPage(p: CoachPage, columns: number, input: CoachPageInput): RenderElement;
// CoachPageInput: el (Raster, Image, Box, Text, Button), pictures, palette, filled, actions { press(b: TipButton), fill, snooze, why }
// model.ts
coachBody: 'page' | 'why';                                            // 'drawn'
export function screenOf(model: Model): 'overview' | 'coach' | null;   // whose charts show; overviewShown stays
// action { type: 'coach.body', body: 'page' | 'why' }
```

- `renderCoach` draws the page, or with `why` the head `─── coach ─── 0: coach` and today's three frames; without a page today's view, unchanged.
- Buttons: keys `coach-page-p`, `-s`, `-w`; letters inverse as in the Overview's band. Share `bandRows` and `buttonsRow` with `overview-page.tsx` instead of copying them.
- Tests row: with `press`, one keyed Button `coach-page-tests` over the whole row, its last cell `›`; otherwise plain Text.
- All fills go through `CoachActions.fill`: an empty box only, never sent. After it: `✓ In your prompt box, not sent.` in the row under the buttons.
- `pane.tsx`: `overviewChanged`, `noteRender` and `refreshCharts` ask `screenOf`; the jobs of the coach come from `coachJobs`; the engine's drawings are taken when `drawnFor.body` is the wanted one. `selectView`, `openPane` and `/clear` set `coachBody: 'page'`. The Raster and Image elements go to the coach only on the terminal surface; elsewhere the boxes are blank, the numbers are text.
- `poller.ts`: the want's `columns`, `cell` and `body: 'coach'` while the coach's page shows; the same arguments in the polled round and in the snooze's own `query coach`, only for a binary that takes `--columns`.
- `bandOf` (Overview) takes title and button from the coach's page when there is one.

**Tests** (`tests/pane/coach-page.test.ts`; the Rust test writes `tests/pane/fixtures/coach-page-rows.json` as `page-rows.json` is written today)

- [ ] `the page is the TUI's, row for row` at every snapshot width: equal after the button row and a trailing `›` are removed.
- [ ] `tip, reason and button within the first 27 rows at 62 columns`: the whole pane tree with the view bar, for every `coach-*.json` fixture and `coach-fresh`.
- [ ] `the Tests row is a button only while edits are untested`: `untested`: one Button with the whole row and `›`, a press fills exactly ``Run `make check` and fix what fails.`` (the fixture's command); tested: no Button, no `›`, the age still there.
- [ ] `the first button fills and never sends`: one `fill` with the hand-off prompt, no submit; a draft in the box is kept; an allow rule copies; a read-only tip has no `p`.
- [ ] `limits and later tips are one press away`: `w` shows the limits light, Up next and the nudge's body; `0` returns; also from the empty state.
- [ ] `nothing to do`: chart, band, both rows, no `p` and no `s`.
- [ ] `under 60, stacked, beside from 100`: 40, 59, 60, 99, 100, 190 columns; nothing overflows from 20 to 200.
- [ ] `an older cctop keeps its cards`: a fixture with `page` deleted; the existing `coach.test.ts` runs that way or through `why`, its assertions unchanged.
- [ ] `the coach asks for its own charts` (`engine-pane.test.ts`, `poller.test.ts`): the want's body, no wasm call when the engine draws, the Overview's want after a switch back; a snooze's argv.
- [ ] `the Overview's band says the coach's title`.
- [ ] `hidden and other views draw no coach chart`; an age that moves sends no picture (`quiet.test.ts`).
- [ ] Every `Text` row has a character; the keyed text rows are metric ids (`cost_after_clear`, `advice_saving`, `coach_cache`, `coach_rework`).
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin`, `npm test`. Commit `Pane: the coach says why, then what to do (#88)`, and the Overview's band as its own commit.

### Task 8: Fixtures, harness, docs, live checks

- [ ] `scripts/pane-fixtures.sh`: every coach fixture again; `coach-fresh.json` from a generated session, like `overview-long.json`.
- [ ] `scripts/pane_e2e.py`: a new `coach` check with that generated session at 62, 80 and 105 pane columns, 30 rows at 62: the title, a sentence and `Put the prompt in the box` are on screen without scrolling; a click on it puts the prompt in the box and nothing in the transcript; the two charts are character for character those of `query coach --columns --body coach`; `Why?` and `0: coach`; a session with untested edits: a click anywhere on the Tests row fills the box; a passed test appended to the file takes the `›` away. Add it to `make check-pane`. `check_theme` reads the coach page too.
- [ ] Contrast: extend the crate's test, or add one in `coach_page.rs`, so that the band's text on `warn`, `crit`, `accent` and `dim` has 4.5:1 in both palettes, at rgb and at 256 colours.
- [ ] `docs/query.md`, `docs/serve.md`, `docs/mcp.md`, both READMEs (the letters are marks, not keys; what `c` and `e` do in `cctop run`), `CLAUDE.md` where it lists the twins, a note in `tasks/prd-cctop-coach.md` and `tasks/prd-cctop-mod-pane.md` that #88 replaces their card. `make site`, and look at the pictures.
- [ ] `docs/verification/pane.md`: items 78 to 83 for iTerm2, Ghostty, kitty, WezTerm, Terminal.app and the VS Code panel, each `Result: pending`: the big number over the chart without a hole or a seam, the block after `/clear` at the scale of the hill, the three buttons, the Tests row, 30 rows at 62 columns, dark and light. An automated reading may be added, never a pass.
- [ ] Commit `Docs, harness: the coach page, a live check per terminal (#88)`.

### Task 9: Prove it

Under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py coach
python3 scripts/pane_e2e.py pictures --preset kitty
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py shot <scratch folder>
```

`make check-contract` stays red while the installed `claude` is older than the d.ts; say so, do not regenerate. Put the pictures at 62 columns beside `coach-6.png`. Pair the new plugin with a `cctop` built from `c33a950` (cards) and the old plugin with the new `cctop` (cards): both show data and log nothing broken.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Tip, reason and button without scrolling at 62 × 30 | `the_tip_its_reason_and_its_button_are_in_30_rows`, pane `tip, reason and button within the first 27 rows …`, `pane_e2e.py coach` in a real 30-row terminal |
| Tests row pressable only with untested edits | `a_test_press_only_with_untested_edits`, pane `the Tests row is a button only …`, the harness click and the appended test |
| Rows fit at 62; under 60; 100 and up | `layout_fits_every_width`, `coach_page_snapshots`, pane `under 60, stacked, beside from 100` |
| Empty state as described | `nothing_to_do_keeps_chart_and_lanes`, `empty_state_as_described`, pane `nothing to do` |
| Same words and numbers in TUI, pane, `cctop query` | pane `the page is the TUI's, row for row`, `the_words_are_the_tuis`, `the_dollars_are_the_estimates`, `the_hill_is_the_overviews_cost` |
| Dark and light readable, no meaning by colour alone | the contrast test, `the_page_reads_without_colour`, `a_hill_warms_with_its_height`, `pane_e2e.py theme` |
| `make check-pane` passes, a live check per terminal pending | Task 9; items 78 to 83 |

**Not proven by this plan:** the look in a real terminal (the pending items), pictures in a real kitty or Ghostty, 2.1.332 in a real pane, Linux and CI. The estimate after `/clear` is checked for its arithmetic, not against a session that really was cleared.
