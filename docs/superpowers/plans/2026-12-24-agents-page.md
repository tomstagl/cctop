# The Agents Page: Implementation Plan (issue #90)

> **For agentic workers:** implement task by task. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** The Agents view answers: who works for you, on what, for how much, and who needs you. The same rows in `cctop run`, the pane and `cctop query agents-page`.

**Architecture:** `src/agents_page.rs` builds the page with every word finished. `src/ui/agents_page.rs` and `plugin/hooks/views/agents-page.tsx` are its twins, row for row. The chart and the lines are the timeline of #89 (`src/ui/timeline.rs`, `views/timeline.tsx`), which gets two paints and a caption with several keys, and still knows no page. Text cells only: no chart spec, no `pane_draw`. Today's list, ledger and run detail stay whole, one press away.

**Spec:** issue #90, rules in #66. Approved drawing: `.claude/design-approved/agents-6.png` (without the letter `m`). Pattern to copy: #89's `src/tools_page.rs`, `src/ui/tools_page.rs`, `views/tools-page.tsx`, `tests/pane/tools-page.test.ts`, `tests/query_tools.rs`, `check_tools` in `scripts/pane_e2e.py`.

## What the code says today (read on 37d2446)

1. **`query agents`** has helpers, teammates, runs, tasks and servers, and is pinned (`tests/query_compat.pins`, `.shapes`). The page needs a verb of its own, as `tools-page` did. It must not change `agents`.
2. **What a turn cost** is `verdict::turn_costs`: its own calls plus the helpers it launched (`agent_costs`, by `launched_turn`). Overview and Coach draw it. Agents of a workflow run and teammates have no `launched_turn`, so they are not in it.
3. **`launched_turn` comes with the `Agent` call's result.** A helper Claude waits for has none while it runs. Its meta file has `toolUseId`, and `state.tools.get(id)` has that call with its turn. Fixture A's helper has no call in the transcript at all, so a helper without a turn exists.
4. **States:** `agent_ledger::rows` gives `Running`, `Done`, `Failed`; a killed one is `Failed` with `status` `Killed`. An ended session's unfinished helper still reads `Running`.
5. **The team is part of the session's total:** `State::cost_combined` adds `team_cost()`. In `cctop run`, `a` (`tokens_include_agents`) takes helpers and team out of the headline.
6. **A run's number of steps is not known.** The journal names a phase when its first agent starts; `Workflow` calls carry a `scriptPath`, not the script; the run's record is not there while it is live (fixture `w-live`). "Step 2 of 4" cannot be said truthfully, "step 2" can.
7. **Background commands:** since 3d474d2 the `Stop` hook keeps only `id`, `type` and `status`, and `refresh_tasks` sets `started_at_ms` to now. Name and time must come from the transcript: a Bash `Call` with `background` has `started_at` and its shape. Its end is a `<task-notification>` with the `backgroundTaskId` (dropped today in `note_task_notification`), or a `TaskStop`.
8. **Servers:** `mcp_needs_auth` and `mcp_failed` (from the last `deferred_tools_delta`), `mcp_exited` and `procs.mcp` (live only).
9. **Today's columns are in two places in `cctop run`:** panel 6 lists servers with restarts; `Enter` opens the ledger (waste, returned, run detail). In the pane one list has all, and a press on a run opens its detail (`model.openRun`).

## Global constraints

- Only this worktree, branch `fluid-0.12.0`, local commits with `(#90)` in the subject and the session's two attribution lines. Never `git stash`, never `git add -A`. Do not commit `HANDOVER.md`, `.claude/` or this plan. No local paths, session ids or email in what is committed.
- No push, no GitHub writes, no login or model call. The harness is the only way to run Claude Code, at most two panes, temporary folders removed. Nothing is written under `~/.claude` or `~/.cctop`. Long runs under `caffeinate -s -i`, one after the other. The team test (#45) and the 100 ms chart test are flaky under load: rerun alone first.
- Every commit passes `make check && npm test`. Generated files are regenerated. `npm run typecheck` passes against 2.1.332. Never a local named `h`.
- From free text only what the views show today: a helper's description, a run's name and phase title, a teammate's name. No prompt, result, command argument or task text.
- Live checks are added as `Result: pending`.

## Decisions this plan makes (Proposed; the maintainer may object)

1. **New verb `agents-page`.** `agents` keeps its shape. A `cctop` without the verb gets today's list in the pane.
2. **"At most three" and "never hidden behind a count" both hold.** Three helpers get a line from the chart: failed first, then stopped, then running, then finished, the newest first in each. Every further failed, stopped or running one has a row of its own below the lines. Only finished ones are counted: `and 17 more finished, ≈$2.10`.
3. **A run's agents are the run's.** They are not helpers in the chart or the count. A run with failures keeps its line after it ended, with their number; each agent is in its detail, one press away.
4. **"Step 2", not "step 2 of 4"** (fact 6), with the step's title: `build ticket, step 2: Verify`. This differs from the sketch.
5. **Killed is "stopped", not "failed".** It has no red: you or Claude stopped it.
6. **A helper that never finished** in an ended session reads `never finished`, not `still running`.
7. **Money as on the Overview:** `verdict::money` (two decimals), `≈` where cctop priced it; `<$0.01` for less than half a cent. The sketch has no `≈`. Without a price the amount is left out.
8. **The team's head says `in the session's total`** at every width, or `not in the total shown` while `a` leaves it out.
9. **Colours:** a helper is the timeline's `Strong`, a failed one `crit`, Claude's own part a new grey, `plain` (`#666666` dark, `#888888` light). The drawing's grey (`track`) has 1.4:1 on its background, `dim` is as bright as the red (1.09:1). `plain` has 3.2:1 on both and 1.5:1 to the red. It is one new field in `Theme`, so `make wasm` runs once.
10. **The way to the list** is a counted last line as on Tools and Files. It is also where healthy servers are counted. In `cctop run`, `e` is today's panel 6 and `Enter` the ledger as before.

## The words

| Where | Text |
|---|---|
| Headline, failed | `One helper failed in turn 11`; `3 helpers failed, the last in turn 11`; turn unknown: `One helper failed` |
| … tests since | `; the tests passed in turn 12`, when the last confirmed test run (`Call::is_confirmed_test`) finished after the newest failed helper's last line and passed |
| Else stopped | `One helper was stopped in turn 11`, `2 helpers were stopped` |
| Else running (alive) | `One helper is still working`, `2 helpers are still working` |
| Else | `One helper finished`, `All 5 helpers finished`; with unfinished ones in an ended session: `2 of 5 helpers never finished` |
| No helper | no headline |
| Caption | `What each turn cost.` / `Cost of each turn.`; folded `What each turn cost, turns 1 to {n} averaged.` / `Cost a turn, ‹{n} averaged.` |
| Caption, nothing priced | `No turn has a price yet.` |
| Keys, only where drawn | `a helper` / `helper`; `a helper that failed` / `failed` |
| Under the chart, no helper | `no helpers in these turns` |
| Before the first turn | `No turns yet.` instead of the chart; the groups below stay |
| Helper | `{name}`, `{name} failed`, `{name} stopped`, `{name}, still running`, `{name}, never finished`. Name: description, then type, then `A helper` |
| Under it | `3m 22s, ≈$0.36`; running `2m 04s, ≈$0.41 so far`; short `≈$0.36`. `, turn 3` where no bar has the turn |
| More | `and 17 more finished, ≈$2.10` |
| Team | `Team`, `3 teammates, 2 working, in the session's total`, `≈$3.00` |
| Teammate | `working`; `idle 12m`; `finished` (ended, gone); `failed` (errored); `no transcript` |
| Team over five | the five that cost most, then `and 3 more, 1 working`, with their sum |
| Workflow | `sweep-2, step 4: Verify`; without a title `step 4`; `, 56 failed`; `, no news for 12m` (stalled); `, finished` / `, stopped` / `, failed` |
| Background | the call's `failures::output_of`, else `a command`; else the hook's kind: `a monitor`. Time: `Ages::spoken`, none when unknown. Three at most, then `and 2 more` |
| Servers | `playwright needs a login`, `github and gitlab need a login`; `linear failed to start`; `figma stopped` |
| Their button | `Put /mcp in the box`, short `/mcp`; text `/mcp` |
| List | `All 17 helpers, 3 teammates, 1 workflow run and 4 servers`, parts at zero left out; one entry in all: `1 helper`; short `Every helper, teammate and server`. Absent when all are zero |

**Durations** (`fmt::lasted_ms`, new): `45s`, `1m 10s`, `1h 12m`, `2d 03h`. A running helper goes through `Ages::lasted` (new; whole minutes, `2m`, `<1m`, while the clock moves by the minute).

**Models** (`fmt::model_name`, new): `claude-sonnet-5-5` → `Sonnet 5.5`, `claude-haiku-4-5-20251001` → `Haiku 4.5`, `haiku` → `Haiku`, anything else as `model_short` gives it.

**Runs shown:** live ones, stalled ones for half an hour (`on_strip`, made `pub(crate)`), and any with failed agents or the state `Failed`. The three with the latest activity; the list's line counts all.

**A background command still runs** when all hold: the session is alive; the call has a `backgroundTaskId` and no error; it started after this process (`session.started_at_ms`, where known); no notification with a final status and no successful `TaskStop` / `KillShell` names its id; and the newest `Stop` hook after its start does not contradict it. The hook's list contradicts only when it is empty or every `shell` id in it is a known call's: ids of another kind would hide everything.

## Geometry (one definition, two twins)

`inner = columns - 2`, a margin of one cell. Forms and widths are the Tools page's.

| Form | chart `t` | bar rows | words | helpers | groups |
|---|---|---|---|---|---|
| `Narrow`, under 60 | `inner` | 4 | `inner` | no lines: every named helper has two rows, `✗ name`, then what is said with its turn | below, teammates in two rows |
| `Stacked`, 60 to 99, and wider without any group | `inner` | 6 | `inner` | three lines, then a row each | below, teammates in one row |
| `Beside`, from 100 | `inner - words - 3` | 6 | `min(60, 35 + (inner - 98) / 4)` | as stacked | right column; teammates in one row from 58 words, else two |

- **Bars:** a turn's parts from the bottom: failed helpers `Failed`, other helpers `Strong`, the rest `Plain`. The part `rest = max(0, turn - helpers)`. Turns of helpers with a line are bold.
- **Paints:** `Paint::Plain` and `Paint::Failed` are new. Without colours `Plain` is `▒`, `Strong` `█`, `Failed` `▚`; ASCII `:`, `#`, `x`. `▚` is what a failed turn already is in the Overview.
- **A row of its own** for a further helper: mark, name (cut with `files_page::name`), what is said with its turn, right-aligned at `words - 2`; in two rows when the name would get fewer than 12 cells.
- **Money ends at `words - 2`** in every group; the last two cells are ` ›` where the row is a press (runs, the list's line).
- **Teammate, one row:** mark 2, name `n + 1`, model 11, state 10, context 5 and ` in context`, cost 8, with `n = min(longest, words - 50)`. At 62 columns `n` is at most 10, and the row ends at 58. **Two rows:** `● parser  working` with the cost at the end, then `  Sonnet 5.5, 212k in context`.
- **Teammate marks:** `●` accent working, `○` dim idle, `✓` ok finished, `✗` crit failed, `—` warn no transcript. Helper marks: `✗` crit, `✗` dim stopped, `◐` dim running, `✓` ok.
- **Group heads** are bold, their words dim, the sum bold. A head that is too long drops its words into a second row, never the part about the total.
- **Rows, stacked, the drawing:** blank · headline · caption · blank · 6 bars · numbers · 7 lines and notes · blank · team 4 · blank · workflow · background · blank · server with its button on the same row (below when it does not fit) · blank or `✓ In your prompt box, not sent.` · list line. That is 29.
- With fewer rows the blank ones go first (`spared`). What is still too long scrolls: the pane's body does already, `cctop run` gets `j`/`k`.

---

### Task 1: The turn a helper was started in, and commands in the background

**Files:** `src/tools.rs`, `src/ui/state.rs`, `src/verdict.rs`, `src/overview_page.rs`, new `src/background.rs`, `src/lib.rs`, `src/ui/fmt.rs`, `src/clock.rs`, `src/metrics/registry.rs` (regenerate `docs/metrics.md`, README block).

```rust
// state.rs
/// The turn that started a helper: from the call's result, else from the call
/// itself, which is there while Claude waits for it.
pub fn turn_of_agent(&self, a: &crate::agents::Agent) -> Option<usize>;
/// Task ids a notification gave a final status.
pub ended_tasks: std::collections::HashSet<String>,
// SessionInfo: pub tasks_listed_at: Option<i64>, the newest `Stop`'s time

// tools.rs, Call
/// `backgroundTaskId` of a command in the background; the task a `TaskStop` or `KillShell` names.
pub task_id: Option<String>,

// background.rs
pub struct Command { pub name: String, pub started_at_ms: Option<i64> }
/// What still runs in the background, the longest first.
pub fn running(state: &State) -> Vec<Command>;

// fmt.rs: pub fn lasted_ms(ms: i64) -> String;  pub fn model_name(model: &str) -> String;
// clock.rs: impl Ages { pub fn lasted(self, ms: i64) -> String }
```

`verdict::agent_costs` and `overview_page::Turns::helpers` read `turn_of_agent`. `AgentRow::launched_turn` and `query agents` stay as they are.

**Tests**

- [ ] `a_helper_claude_waits_for_has_its_turn` (`state.rs`): an `Agent` call in turn 3 without a result and an agent whose meta names it: `Some(3)`; its cost is in `verdict::turn_costs` for turn 3 and the Overview says `1 helper`; after the result the same; without a call `None`.
- [ ] `a_command_runs_until_told_otherwise` (`background.rs`): started: one `Command` named `npm run dev`; then in turn (each from the start) a `completed` notification, a `killed` one, a `TaskStop` that worked: none; a `TaskStop` that failed: still one.
- [ ] `the_hooks_list_ends_only_what_it_knows`: an empty list after the start: none; a list with this id: one; a list with an unknown `shell` id: one; a list from before the start: one.
- [ ] `nothing_runs_after_the_session`: `alive` false: empty; `started_at_ms` after the call: empty.
- [ ] `a_command_line_is_never_shown`: `TOKEN=hunter2 npm run dev -- --key hunter2`: the name is `npm run dev`, `hunter2` in no field; `$(cat x)` alone: `a command`.
- [ ] `a_task_of_another_kind_has_its_kind`: hook entries `monitor`, `agent`, `workflow`: only `a monitor`, without a time.
- [ ] `lasted_reads_as_drawn`: 45 s, 70 s, 202 s, 72 min, 51 h; by the minute `<1m`, `2m`. `a_model_is_written_as_people_write_it`: the four forms above.
- [ ] Every existing test passes unchanged, `tests/query_compat.pins` included. If a pin moves, stop: `turn_of_agent` changed an answer it must not.
- [ ] Commits `Helpers: the turn is known while Claude waits for one (#90)`, `Background: what still runs, from the transcript (#90)`.

### Task 2: The page object

**Files:** new `src/agents_page.rs`; `src/lib.rs`, `src/workflow_runs.rs` (`on_strip`), `src/query.rs` (`VERBS` gains `agents-page` before `agents`), `src/main.rs` (`QueryWhat::AgentsPage`: "The Agents page: what each turn's helpers cost, the team, workflow runs, what runs in the background, servers that need you."), `src/clock.rs`.

```rust
#[derive(Serialize)] pub struct AgentsPage {
    pub headline: Option<String>,
    pub caption: Option<Caption>,      // { all: [&str; 2], folded: [&str; 2], keys: Vec<Key { paint: "strong" | "failed", words: [&str; 2] }> }
    pub turns: Vec<Spent>,             // turn 1 first: { usd, helpers, failed }, rounded to 1e-6
    pub none: Option<&'static str>,    // "no helpers in these turns", "No turns yet."
    pub helpers: Vec<Helper>,          // every one that is named, in the order of decision 2
    pub more: Option<String>,
    pub team: Option<TeamPart>,
    pub runs: Vec<RunLine>,
    pub background: Vec<Task>,         // { name, time: Option<String> }
    pub background_more: Option<String>,
    pub servers: Option<Servers>,      // { lines: Vec<ServerLine { mark, text }>, button: TipButton }
    pub list: Option<[String; 2]>,
}
pub struct Helper { pub turn: Option<usize>, pub state: &'static str /* failed, stopped, running, unfinished, done */, pub has_line: bool, pub names: Vec<String> /* with the state's words, longest first */, pub said: [String; 2] }
pub struct TeamPart { pub words: String, pub total: &'static str, pub cost: Option<String>, pub rows: Vec<Mate>, pub more: Option<[String; 2]> /* words, cost */ }
pub struct Mate { pub name: String, pub model: String, pub state: &'static str, pub word: String, pub context: Option<String>, pub cost: Option<String> }
pub struct RunLine { pub run: String, pub words: String, pub cost: Option<String>, pub failed: usize }

pub fn page(state: &State) -> AgentsPage;
```

`has_line` needs a known turn; a helper without one has a row. `agent_ledger::rows` is read once per page. `clock::FIELDS` gains, all `Step::Clock`: `headline`, `helpers.*.names.*`, `helpers.*.said.*`, `helpers.*.state`, `team.words`, `team.rows.*.state`, `team.rows.*.word`, `runs.*.words`, `background.*.time`. Remove any that `tests/clock_steps.rs` does not need and no code path explains.

**Tests** (`src/agents_page.rs`; `tests_support::drawing()` is the drawing's session on `files_page::tests_support::session(14, …)`: turn costs in the proportions of `turn_cost_usd` in `tasks/design-pane-sections/sample.json`; a finished helper in turn 5, 70 s and $0.18; a failed one in turn 11, 202 s and $0.36; one running since turn 14, 124 s and $0.41; `cargo test` passed in turn 12; the team parser, tests, review; a live run in its second phase for $1.20; `npm run dev` for 41 minutes; playwright needs a login, two servers run)

- [ ] `the_page_is_the_drawings`: every field; headline `One helper failed in turn 11; the tests passed in turn 12`.
- [ ] `no_helpers`: 5 turns: no `headline`, no key, `none` is `no helpers in these turns`, `turns` has five costs, `list` is absent.
- [ ] `one_helper`: each of the five states: headline, names, `said`, one `has_line`.
- [ ] `twenty_helpers`: 17 finished, 2 failed, 1 running: three with a line (failed, failed, running), `helpers.len() == 3`, `more` is `and 17 more finished, …`.
- [ ] `failed_and_running_helpers_are_never_counted_away`: every mix of 0 to 7 failed, stopped, running and finished: every failed, stopped and running id's name is in `helpers`; `more` counts finished ones only; named and counted add up to all.
- [ ] `a_helper_without_a_turn_is_listed`: fixture A and a running nested one: in `helpers`, no line.
- [ ] `a_team_of_eight`: five rows by cost, `and 3 more, 1 working` with the sum of the three; the head's sum is `team_cost()`; one transcript missing: `no transcript`, no cost, no `0`.
- [ ] `the_team_says_whether_it_is_in_the_total`: `in the session's total`, and `cost_combined` moves by `team_cost()` when the team is taken away; with `tokens_include_agents` false `not in the total shown`.
- [ ] `a_live_workflow`: fixture `w-live` at its `.now`: `sweep-2, step 4: Verify, 56 failed`, `≈$24.89`; its 57 agents are in neither `helpers` nor `more`; fixture W: `sweep-4, finished, 206 failed`; a finished run without failures: no line, counted in `list`.
- [ ] `a_background_task`: name and `41 minutes`; five: three and `and 2 more`; an hour and more as `Ages::spoken` says it.
- [ ] `servers_that_need_you`: one, two and four names in one line each for login, failed and stopped; the button's text is `/mcp`; healthy ones only in `list`.
- [ ] `the_turns_are_the_overviews`: on every fixture `turns[i].usd` equals `verdict::turn_costs`, `helpers + failed <= usd + 1e-6`.
- [ ] `a_headline_names_tests_only_after_the_failure`: tests that passed before it, failed after it, and an unconfirmed run: no second half.
- [ ] `no_prompt_no_result_no_argument`: marker words in the prompts, an `Agent` call's `prompt`, a helper's result, a command's arguments, a teammate's message, a journal's `value` and label: none is in the serialized page.
- [ ] `an_unpriced_model`: no `$`, no `—`, times stay; nothing priced: `No turn has a price yet.`
- [ ] Verb lists in `tests/{serve,query_round}.rs` gain `agents-page`; pins and shapes do not move; `tests/clock_steps.rs` passes.
- [ ] Commit `Agents: a page with who works for you and who needs you (#90)`.

### Task 3: The timeline's new parts, and `cctop run` draws the page

**Files:** `crates/cctop-charts/src/theme.rs` (`plain`), `plugin/hooks/charts.wasm` + `.inputs` (`make wasm`), `src/ui/timeline.rs`, `src/ui/tools_page.rs`, new `src/ui/agents_page.rs`, `src/ui/mod.rs`, `src/ui/panels/agents.rs`, `src/ui/agents_view.rs`, `src/app.rs`, `src/ask.rs`.

```rust
// timeline.rs
pub enum Paint { Rest, Strong, Older, Plain, Failed }
/// What the bars are and what their colours mean, in as few rows as fit: moved out of tools_page.rs.
pub(super) fn caption(t: &Theme, said: &[String; 2], keys: &[(Paint, [&str; 2])], w: usize) -> Block;
// agents_page.rs: Layout { form, t, words, rows, n }, layout, page_rows, page_rows_in as on Tools
/// The rows from `top` on, and the largest `top`.
pub fn page_rows_at<'a>(t: &Theme, p: &AgentsPage, columns: u16, height: usize, top: usize) -> (Vec<Line<'a>>, usize);
// AgentsUi gains `pub list: bool, pub top: usize`
```

The caption takes the first that fits in one row: long words and long keys, short words and long keys, long and short, short and short; else the keys have a row of their own.

Panel 6 opens on the page. `e`: today's panel; `Esc` or `e` back to the page; `Enter` on either opens the ledger (its keys and `Esc` as today); `j`/`k` and the arrows scroll the page when it is longer than the panel. `open_panel` resets `list` and `top`. Footer: `Enter every helper  e servers  Esc back`, with `j/k scroll` when it applies; behind it `Esc agents`. `a` drafts what it does today.

**Tests**

- [ ] `the_three_paints_are_apart` (`timeline.rs`): in both palettes, truecolor and 256 colours: each 3:1 on its background; `Plain` against `Strong` and `Failed` at least 1.4:1; `Strong` against `Failed` at least 1.3:1. If 256 colours fail, change `plain`, not the test. `Theme`'s own tests (12-bit, contrast) include `plain`.
- [ ] `a_failed_part_differs_without_colour`: mono `▚`, ASCII `x`, each different from the others.
- [ ] `a_caption_keeps_its_keys`: two keys at 20 to 80 cells: both are always there, no row is wider than `w`; the drawing's caption is one row of 60. The Tools snapshots do not change.
- [ ] `the_lines_are_the_drawings` (`ui/agents_page.rs`): the drawing at 62 columns: lines end at `✓ Explore the parser` (right of its line), `✗ Run the test suite failed ───` and `◐ Review the diff, still running ───`.
- [ ] `layout_fits_every_width`: 1 to 300: `words + 3 + t <= inner` beside; 59, 60, 99 and 100 change the form; without a group 100 is stacked.
- [ ] `agents_page_snapshots` at 46, 50, 62, 80, 105, 190: `drawing`, `none`, `one`, `twenty`, `failed` (seven failed, two running), `team` (eight), `workflow` (`w-live`), `background`, `servers`, `long` (120 turns, helpers in 3, 60 and 118), `start` (no turn, one login). No row wider than its width. With `CCTOP_PINS_UPDATE=1` it writes `tests/pane/fixtures/agents-rows.json`, as `tools_page_snapshots` does. Look at `drawing_62` beside `agents-6.png`.
- [ ] `every_helper_that_needs_a_look_is_on_the_page`: `failed` and `twenty` at every width: each failed and running name, or its cut form with its mark, is in a row.
- [ ] `the_drawing_fits_30_rows` at 60 to 99 columns, the view bar included.
- [ ] `a_long_page_scrolls`: `failed` in 15 rows: every row is seen between `top` 0 and the largest; `top` past the end is the end.
- [ ] `the_page_reads_without_colour`: mono: no colour but reset; keys, marks and the three shades are there; ASCII caps: all ASCII.
- [ ] `red_is_for_what_failed`: `none`, `one` (finished, running, stopped), `background` have no `crit`.
- [ ] `e_enter_and_esc` (`app.rs`): `6` page; `e` list with `pid` and restarts; `Esc` page; `Enter` ledger with `waste` and `ret`; `Esc` page; `Esc` dashboard; `6` after another panel starts on the page at the top.
- [ ] The tests in `panels/agents.rs` press `e` first; their assertions stay. Those in `agents_view.rs` stay as they are.
- [ ] Commits `Charts: a grey for what is Claude's own (#90)` (with the wasm), `Run: a caption with several keys, a failed part (#90)`, `Run: panel 6 opens on the Agents page (#90)`.

### Task 4: The pane draws it

**Files:** new `plugin/hooks/views/agents-page.tsx`; `timeline.tsx`, `tools-page.tsx`, `agents.tsx`, `index.ts`, `overview-charts.tsx` (`PALETTES` gains `plain`), `model.ts`, `pane.tsx`.

```ts
export function agentsPageOf(answer: unknown): AgentsPage | null;   // null: an older cctop, or no answer yet
export function agentsLayout(p: AgentsPage, columns: number): AgentsLayout;
export function renderAgentsPage(p: AgentsPage, columns: number, input: AgentsPageInput): RenderElement;
// input as ToolsPageInput; actions?: { fill(text), list(), open(run) }
// timeline.tsx: Paint gains 'plain' | 'failed'; captionRows(said, keys, w, look): Line[]
// model.ts: QUERY_VERBS and OPTIONAL_VERBS gain 'agents-page'; agentsBody: 'page' | 'list' ('drawn');
//           action { type: 'agents.body', body }
```

- `renderAgents`: binary missing and a failed `agents` stay as they are. An open run draws its detail as today and `back` returns to where it was opened. With a page (`isSupported(model, 'agents-page')`) and `agentsBody === 'page'` the page, else `backRow('every helper', 'agents', …)` above today's list. Without a page the list alone.
- `openPane`, `selectView('agents')` and a new session set `agentsBody: 'page'` and `openRun: null`.
- `/mcp` goes through `fillPrompt`: an empty box only, never sent. The `✓` row stands under the button.
- A run's row and the last line are `pressRow`s. A press on a helper's row in the list still shows its transcript; `agentsPolled` and `readAgents` still read the `agents` answer.
- Row keys are metric ids: `agent_state`, `cost_per_turn`, `team_cost`, `teammate_state`, `workflow_failed`, `agent_workflows`, `mcp_calls`.

**Tests** (`tests/pane/agents-page.test.ts`)

- [ ] `the page is the TUI's, row for row` for every entry of `agents-rows.json` at the six widths, after the button, the row after it and a trailing `›` are taken out; without actions identical and without a Button.
- [ ] `the button fills the box and never sends`: one `fill('/mcp')`, no submit; a draft is kept; no label has a letter key, no Button a hotkey but the way back's `0`.
- [ ] `the list is one press away`: the last row opens it with waste, `ret` and restarts of `agents.json`; `0: agents` returns; reopening the view starts on the page.
- [ ] `a run opens its detail from the page and from the list`, and `back` returns to each.
- [ ] `under 60, stacked, beside from 100`: 20 to 200 columns: no row wider than the pane; the forms change where the TUI's do.
- [ ] `the empty state`: chart, `no helpers in these turns`, nothing to press; bars only in `plain` (and `dim` for the average).
- [ ] `without colours the three parts differ`; every colour is one of the palette's, dark and light.
- [ ] `an older cctop keeps its list`: help without the verb: today's rows, no line about the verb under the pane. `views.test.ts` and `agentjump.test.ts` keep their assertions.
- [ ] `the wanted verbs have the page`: engine want and polled round; an unchanged page draws nothing (`quiet.test.ts`).
- [ ] `overview.test.ts`: the palette copy test covers `plain`. Verb lists in `poller.test.ts` and `fixture.ts` gain the verb.
- [ ] `npm run typecheck`, `claude plugin validate --strict ./plugin`, `npm test`. Commit `Pane: the Agents view says who works for you and who needs you (#90)`.

### Task 5: Fixtures, harness, docs, live checks

- [ ] `scripts/pane-fixtures.sh`: `agents-page` in the verb loop; regenerate all sets (none, `b`, `c`, `d`, `w`, `wlive`, `r353`); names into `QUERY_FIXTURES`.
- [ ] New `scripts/agents-session.py <file> [--at <epoch ms>]`: the drawing's session with `<stem>/subagents/` (three helpers with meta files, one run's journal and agents) and `<stem>/teammates/`, made-up words only, times counted back from `--at` (default now) so that a live reading finds the running ones running. `--reviewed <file>` prints the lines that finish the running helper, to append. No `.team.json`: the harness copies the folder only, and the transcripts name the team (as fixture D's do; check with `cctop query agents` first). `tests/query_agents.rs`, `the_scripts_session_is_the_drawings`, with `CCTOP_FIXTURE_LIVE=1` and a fixed clock: headline, the three helpers, team, run, background, server line.
- [ ] `scripts/pane_e2e.py agents`, `AGENTS_LAYOUTS = [(62, 150, 40), (80, 185, 50), (105, 245, 50)]`, one pane at a time, `live=True`: every text of `cctop query agents-page` is on screen (times are compared without their seconds); a click on `Put /mcp in the box` puts `/mcp` in the box and nothing in Claude Code's transcript; a click on the workflow's row shows its detail, `back` returns; a click on the last line shows the list with `waste` amounts, `0: agents` returns; the appended lines turn `still running` into a finished helper; no broken line in the debug log. Add it to `make check-pane`. `check_theme` reads the Agents view as well.
- [ ] `docs/query.md` (the verb, the rules for the three lines, for a command in the background, for the team's part in the total), `docs/serve.md` if it lists verbs, `plugin/README.md` and `README.md` (view table, panel 6, `e`), `plugin/skills/cctop-insights/SKILL.md`, `scripts/build-guide.py`, `CLAUDE.md` (the twins, the rows pin, `pane_e2e.py agents`). `make site`, and look at the pictures.
- [ ] `docs/verification/pane.md`, items 97 to 102 (iTerm2, Ghostty, kitty, WezTerm, Terminal.app, VS Code panel), each `Result: pending`: about 62 and 105 columns, dark and light; the three greys and colours apart, each line meets its bar and its name, money in one column, the button fills and does not send, a run and the last line open.
- [ ] Commits `Harness: the Agents page in the real pane (#90)`, `Docs: the Agents page, a live check per terminal (#90)`, `Site: the Agents page (#90)`.

### Task 6: Prove it

Under `caffeinate -s -i`, one after the other:

```
make check && npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
python3 scripts/pane_e2e.py agents
python3 scripts/pane_e2e.py tools
python3 scripts/pane_e2e.py files
python3 scripts/pane_e2e.py coach
python3 scripts/pane_e2e.py append
python3 scripts/pane_e2e.py theme
python3 scripts/pane_e2e.py quiet
python3 scripts/pane_e2e.py pictures --preset kitty
python3 scripts/pane_e2e.py memory
python3 scripts/pane_e2e.py shot <scratch folder>
make check-pane
```

`pictures` runs because the wasm was rebuilt, `memory` because the page reads fixture W's 211 agents. Put the picture at 62 columns beside `agents-6.png`, in both themes. Pair the new plugin with a `cctop` built from `37d2446` (the list, no extra line) and the old plugin with the new `cctop` (the list as before). `make check-contract` is red here while the installed `claude` differs from the d.ts; say so, do not regenerate.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| Tests for none, one, twenty, a team of eight, a live workflow, a background task | `no_helpers`, `one_helper`, `twenty_helpers`, `a_team_of_eight`, `a_live_workflow`, `a_background_task`, and a snapshot of each |
| Failed and running helpers never behind a count | `failed_and_running_helpers_are_never_counted_away`, `every_helper_that_needs_a_look_is_on_the_page`, `a_long_page_scrolls` |
| Fits at 62; under 60; 100 and up | `layout_fits_every_width`, `agents_page_snapshots`, pane `under 60, stacked, beside from 100` |
| Empty state | `no_helpers`, snapshots `none` and `start`, pane `the empty state` |
| Same words and numbers in TUI, pane, `cctop query` | pane `the page is the TUI's, row for row`, `the_turns_are_the_overviews`, the harness's comparison with `cctop query agents-page` |
| Light and dark, no meaning by colour alone | `the_three_paints_are_apart`, `a_failed_part_differs_without_colour`, `the_page_reads_without_colour`, pane `without colours the three parts differ`, `pane_e2e.py theme` |
| `make check-pane` passes, a live check per terminal pending | Task 6; items 97 to 102 |
| "Check first": columns and run detail stay reachable; the team's part in the total | `e_enter_and_esc`, pane `the list is one press away`, `a run opens its detail …`, the harness clicks; `the_team_says_whether_it_is_in_the_total` |

**Riskiest assumption, test first (Task 1):** that a finished background command always leaves a notification with its `backgroundTaskId`. The code's comments say so; no fixture shows one, because the anonymiser replaced the ids. If one is missing, the page says that a command still runs when it does not, until the next `Stop` hook or the end of the session.

**Not proven by this plan:** the look in a real terminal (the pending items), a real login prompt of a server, 2.1.332 in a real pane, Linux and CI. Known limits, for `docs/query.md`: a run's agents and the team are not in the bars; a helper started by a helper has no turn, so it has a row and no bar; without hooks only Bash commands are known in the background; the step's number counts the phases that have started.
