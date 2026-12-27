# `cctop query`

Every number the TUI shows, as JSON on stdout. Built from the same collectors
as the dashboard (`cctop::load::state`), so the two never disagree.

```
cctop query <what> [--session <id|name|pid|fixture.jsonl>] [--cwd <dir>] [--wait] [--columns N] [--body context|cache|cost|tools] [--palette dark|light]
```

Exit codes: `0` ok · `2` no session found (message on stderr) · `1` bad argument.

`--session` takes a session id (or a prefix of at least 8 characters), the
session's name, its pid, or a path to a `.jsonl` fixture. An id the registry
no longer lists — the process exited, or `/clear` gave it a new id — still
answers from its transcript under `~/.claude/projects/`, as an ended session
(`session.alive: false`, `pid: null`); only an id with no transcript on disk
exits 2.

The pane does not start `cctop query` on a timer any more: it holds one
[`cctop serve`](serve.md) open, which answers these verbs for one session over
its stdin and stdout from a state it keeps loaded, and sends only the verbs
whose answer changed. Each answer is the one `cctop query <verb>` prints at
the same point in time. The pane falls back to `cctop query round` where the
engine is unavailable.

## Value shape

Every measured number is an object:

```json
{"value": 134000, "unit": "tokens", "metric_id": "context_size", "approx": true}
```

- `metric_id` links to [`docs/metrics.md`](metrics.md) (`cctop query explain <metric_id>` returns the same definition).
- `approx` is `true` when the value is an estimate: the TUI shows it with `est` / `≈`.
- Dollar values introduced by the agent-costs PRD (`cost_combined`, the
  per-agent `cost` and `waste`) also carry `source` — `ledger` (Claude
  Code's own `cost-state`), `priced` (usage × the price table), `mixed` (a
  ledger plus priced calls after it) or `unpriced` (a model the table does
  not know: `value` is 0 and the token count is what to show) — so a
  reader can say *why* a number is approximate.

An optional source that is not on disk is reported, never guessed:

```json
{"source": "missing", "hint": "run cctop install"}
```

## The clock

An answer changes only when the session's data changes or a clock step is
due, so a reader that compares answers redraws only then (#72). One rule
(`src/clock.rs`) sets the clock every age and countdown is read at:

- **a minute** at a time while idle or while someone is waited for,
- **a second** while the main session is busy (a turn runs, or the registry
  says busy, and no one is waited for),
- **a sixtieth of the TTL** (5 s) while a 5-minute prompt cache is warm,
- counted from the latest change: the newest transcript line, the start of a
  wait, the registry's last status change, or a cache expiry already passed.
  An age since that change reads whole steps of its own (a minute after the
  last line, an idle age reads a minute), and the clock never falls back
  before it (an expired cache reads cold from its expiry on);
- an ended session read without `CCTOP_FAKE_NOW` keeps its clock at its last line.

Formatted texts keep their formats while the clock moves in seconds or 5 s
(`3:12`, `8s ago`, `45 seconds`). While it moves by the minute (idle,
waiting, a warm 1-hour cache), every age and countdown read at it prints
whole minutes: `<1m`, `4m`, `4m ago`, `less than a minute`, `4 minutes`
(an hour and more already print minutes: `2h10`, `1h 12m`), so no text
shows seconds that stand still for a minute. Durations that are data (a
finished turn, a tool's run time) keep their seconds. Charts and rates move at most once a minute: the spend chart's
axis and forecast end on a whole minute of that clock, `burn_rate` and `input_rate` are
read at it. The cache bar (`overview` `charts[cache].bar`) counts down in
sixtieths of its TTL, rounded up: 5 s for the 5-minute cache, a minute for
the hour.

`summary.clock` says which clock an answer was read at: `{now_ms, step_ms,
from_ms}`, `step_ms` `null` while the clock stands still, `from_ms` the
change its steps count from (`null` before any). Beside the ages and
countdowns that have a field of their own, an epoch-ms moment says what they
count from or to, so a reader can tick them itself. A turn's or phase's
`started_at_ms` stays set once it has ended, when its elapsed is the
recorded duration, not now minus the start: tick it only while the turn
runs (`dashboard` `header.phase.glyph` is `●`).

| Verb | Field | Beside |
|---|---|---|
| `summary` | `current_turn_started_at_ms` | `current_turn_elapsed` |
| `summary` | `cache.expires_at_ms` (`null` before the first call or when the status line says cold) | `cache.expires_in` |
| `dashboard` | `header.started_at_ms`, `header.phase.started_at_ms` | `header.elapsed`, `header.phase.elapsed` |
| `coach` | `state.since_ms` (waiting, silent or idle since; absent otherwise) | the state line's age |
| `coach` | `lights[cache].until_ms` (while warm; absent on the other lights) | the cache light's countdown |
| `overview` | `charts[cache].until_ms` (while its bar is drawn) | `note`, `bar` |
| `agents` | `agents[].started_at_ms`, `teammates[].started_at_ms` | `elapsed` |
| `ledger` | `started_at_ms` (already there) | `duration` |

Prose that contains an age (dashboard cells, bodies and act line, coach
lights and nudge, advice) has no moment of its own. `FIELDS` in
`src/clock.rs` names every field that moves with the clock;
`tests/clock_steps.rs` fails when any other field of any verb differs
between two answers 10 s apart.

`--columns N` (global, 1–1024) is the asker's width. The `overview` (and a
`round` that asks for it) then carries each chart of one screen drawn at the
box the pane gives it at `N` body columns: the page's four charts, or with
`--body context|cache|cost|tools` (global) the charts behind one of them. The
`coach` keeps the turns of its `page` that fit `N` columns and, with `--body
coach`, carries the page's two charts drawn (`page.charts[].drawn`, `key`
`coach-cost` and `coach-after`); the overview then carries no drawing.
`drawn` and, for a chart with a `bar`, `bar_drawn` are each
`{key, cols, rows, palette, cells}` (`key` is `page-<id>`, `chart-<id>` or
`chart-<id>-bar`; `cells` as in `fallback_cells`). The pane draws these as
they are and calls its bundled `charts.wasm` only for a box without one.
Without `--columns` neither key is there; `fallback_cells` stays for older
plugins. `coach --line` takes the same `--columns` (default 80; it was the
coach's own option before).

`--palette dark|light` (global, default `dark`) is the background the
asker's charts sit on. It changes the overview's `fallback_cells`,
`bar_fallback_cells`, `drawn` and `bar_drawn` (which name it in `palette`)
and nothing else in any answer. The pane passes the side of Claude Code's
theme.

## Subcommands

| What | Returns |
|---|---|
| `summary` | Session identity, turns, api calls, context (size/window/ratio/prefix/velocity/turns_until_compaction/compactions), tokens (five classes + cache_hit_ratio + cache_ttl), cost (the ledger plus the main responses after it — the meaning it has had since v1; it becomes an alias of `cost_combined` one release after 0.4), `cost_combined` (the session's whole spend: the ledger plus the priced main *and* subagent calls after its moment, plus the team's own figures when the session leads an agent team, with `source`; what Panel 2 and dashboard row 2 show), `team_cost` (only when the session leads a team: `usd` with `source`, `share` of `cost_combined`, `read` teammates of `members` known — `≈` while a teammate works or a transcript is missing), cost_by_model, burn_rate, input_rate, limits (or missing), tool_calls, tokens_to_ctx, agents, hooks_installed, `hooks_missing[]` (the hook events an old `cctop install` lacks; empty when current), permission_waits (or missing), queued_prompts, advice_count, `insights` (Claude Code's own `/insights` analysis for this cwd: `computed_at_ms`, `sessions`, `project` medians — duration, prompts, interruptions, tool errors, commits, response time — the satisfied share, outcome and friction counts, and the first turn's `start_line`; counts and enum-like verdicts only, never `first_prompt`, `underlying_goal`, `brief_summary` or `friction_detail`; missing on a fixture) — `budget_usd` {used, total, remaining, ratio, text, halt_eta} only for a `--max-budget-usd` session. `cache.located_misses[]` (Claude Code 2.1.302+, when any): one row per located cache miss {turn, at, message_id, tokens (cache write), api_reason, located {kind, detail, words (the overview's phrasing of the cause, which the pane's placed row uses)}, `cost` (≈ USD for those tokens at the cache-write price, metric `cache_miss_cost`; absent when the model is unpriced), `after_config_change` (the `ConfigChange` source the request followed, only when marked)}; the pane places a row from each new one. |
| `ledger [--last N]` | One object per turn: turn, started_at_ms, duration, api_calls, cache_read, cache_write, fresh_input, output, thinking, cost, tools (`Read×3 Bash×1`), compaction, effort, model, and on a turn Claude Code dropped thinking in (2.1.308+) `thinking_dropped` (blocks, `metric_id: thinking_dropped`) |
| `tools` | `tools[]` (tool, calls, errors, running, p50, p95, last_call_at_ms, tokens_to_ctx) sorted by calls, and `top_ctx[]` (the 5 largest single results) |
| `tools-page` | The Tools page as `cctop run` and the pane draw it, words finished: `headline`, `caption` (`all` and `folded`, where the first bar is the average of turns 1 to `{n}`, and `key`, each long and short; absent before a tool added a token), `turns` (tokens the tools added, turn 1 first), `large` (the results of 5,000 tokens and more, at most the three largest, by turn: `turn`, `tokens`, `names` longest first, `size` long and short, `advice`), `advice` (`title`, `rows`, `button` with the prompt in `text`; absent without a large result), `broken` (the newest failure nothing made good, metric `open_failures`: `what`, `said`, `turn`, `button`), `table` (every tool and call, counted), and `empty` before the first call. A size is an estimate, the text's length / 4; a result Claude Code cleared counts nothing, so an old bar can shrink. A test run in the background is judged by its first result only |
| `files` | Per touched file: path, reads, edits, writes, touches, lines_added/removed (or missing outside git), reread_warning. The lines count from the commit the folder was on at the session's first line; a file the session made and git does not track counts its own lines. git is asked again at most every 5 s while the session grows, else once a minute, and never with `--lines` |
| `files-page` | The Files page as `cctop run` and the pane draw it, words finished: `tip` (the file that stands out, by rule A04's own choice: `names` longest first, `said`, `why`, `next`, `button` with the prompt in `text`; absent when nothing does), `read` and `changed` (`title`, `unit`, `note`, `rows[]` of `names`, `value`, `share` of the largest, `note`, `marked`; `rest`: the files without a row, counted; `why`: why there are no line counts), `more` (files in neither), `untested`, and `empty` before the first file |
| `agents-page` | The Agents page as `cctop run` and the pane draw it, words finished: `headline`, `caption` (as in `tools-page`; `keys` says what the bars' colours are, `strong` a helper and `failed` one that failed, each only where a turn has it), `turns` (`usd` of each turn with the helpers it started, `helpers` and `failed`: their part of it; empty when nothing has a price), `none` (what stands there without helpers), `helpers` (`turn`, `state` failed / stopped / running / unfinished / done, `has_line`, `names` and `said` long and short), `more` (the finished ones without a name, counted), `team` (`words`, `total`, `cost`, `rows`, `more`), `runs` (`run`, `words`, `failed`, `cost`; at most three: those that go on, then those the session ended under, then those with a failure; one that ended well has none) and `runs_more` (the others of them, counted by how they stand), `background` (`name`, `time` long and short) and `background_more`, `servers` (`lines`, `button`), `list` (everything the page is drawn from, counted). Every helper that failed, was stopped or still runs is named; finished ones only until there are three names. The first three with a known turn have a line: failed, stopped, running, finished, the newest first in each. A turn is the one that started the helper; one started by another helper has none. The agents of a workflow run and the team are in no bar. "The tests passed" needs a confirmed run that is the last one, passed, and began after the last helper had failed; it does not say that the tests cover the helper's work. The team's cost is part of the session's (`cost_combined`), which `total` says; `a` in `cctop run` changes the Tokens panel and the dashboard's figures only, not this. A run's step is the number of its phases that have started: how many there will be is not known. A command in the background runs until a notification with a final status or a `TaskStop` that worked names it, the session's process ends, or a later `Stop` hook no longer lists it; without hooks only Bash commands are known, and one that only the hook knows, such as a helper's, is `a command`. In a session that ended no teammate, run or helper works |
| `agents` | `agents[]` sorted by spend (id, type, description, model, state — the notification's word where one arrived — `status` (completed / failed / killed, or null), elapsed, tokens, `cost` (USD, `approx`, `source`), `returned_tokens` (the result's length ÷ 4, or null), `waste` (`{usd, reason: failed | killed | no_ret | idle, idle_ms}` or null), `cold_start`, `launched_turn`, `workflow`, `inherited_context` (a fork's first own call's cache read, in tokens), `fork_context_messages` (Claude Code's `contextLength`, not tokens), depth), `totals` (cost, waste, waste_by_reason, classified, cold_starts, cold_start_usd, returned_ratio), `workflows[]` (run, launched, done, failed, empty_result, agents, cost, waste — unchanged — and the run's verdict: `name` (the latest launch's `workflowName`, else the record's, or null), `state` (live / stalled / completed / killed / failed), `failed_usd`, `waste_pct`, `overhead`, `cold_start_pct` (tagged `workflow_*` metrics; percentages 0–100 with unit `%`; the last three null when the run or the main thread has no priced spend), `phases[]` (title — `""` for the untitled phase — started, results, failed, failed_usd, waste_pct, `causes` {rate_limit_first | rate_limit_mid | overloaded | context_overflow | no_structured_output | killed | unknown: agents}, `pointer` {line, call: parallel / pipeline / phase_marker} or null, pointer_stale), `fixes[]` (the two causes with the most agents: cause, agents, `text` unwrapped, phase, pointer, pointer_stale, script_path), and the rows the surfaces draw verbatim, with no trailing spaces: `row` (the agents view's group row), `detail` (the run detail at 116 cells) and `detail_narrow` (at 52), fix and pointer lines word-wrapped, never clipped), `mcp[]` (name, pid, rss, restarts, calls) or missing for fixtures, `mcp_needs_auth[]`, `mcp_failed[]` and, only when there is one, `mcp_stopped[]` (names), `tasks[]`, `teammates[]` — when the session leads an agent team, one row per member sorted by spend (name, type, model, session_id, path or null, `state` active / recent / ended / gone / missing, elapsed, `context`, `tokens`, `cost` with `source` or null, `turns` {human, machine}, `waste` {usd, reason: idle | errored, idle_ms} or null, `status` word), else the team config's `{name, type}` list as before — and, only with a team, `team` (name, `source` config / transcripts, members, read, active, `missing[]` names, `looked_in[]` directories, cost with `source`, waste, waste_by_reason) |
| `round --verbs A,B,… [--max-turns N]` | Several verbs over one load, on one line: `{schema: 1, answers: {verb: what the verb prints}, errors: {verb: why it did not answer}}`. One failing verb leaves the others standing, and an unknown one is an error of its own. It takes the verbs that need no argument (`--max-turns` is the overview's); the pane asks one round per tick |
| `advisor-page` | The Advisor page as `cctop run` and the pane draw it, words finished: `number` (what the best tip saves: `art`, five rows of large digits; `label`, what and when; `line`, all of it in one), absent for a tip that saves time, avoids a hard stop or has no figure; `bars` (`name`, `value`, `share` of the last turn, `inside`): the last turn, and one like it with the tip where each turn gets cheaper; `tip` (`title`, `side` now / later, `why` as runs of text and weight, only without a number, `next`, and `button` with what a press does); `rest` (the row that opens every tip, longest first); `tips` (ranked, each with `why`, `next`, `saving`, `evidence`, `prompt`, `foot`, and the first with `about`: how the rule reasons) and `notes` (what is snoozed until when, a session mode that holds tips back). Without a tip `quiet`, the last turn's bar and `snoozed`; before the first call and with the coach off `empty` alone. `rule` is for `coach --snooze` |
| `advice` | Schema 2: `schema`, `session_mode` (interactive / loop / machine / team / workflow / remote), `primary` (the coach's slot occupant, with `acting`), `next` (the queued nudge and what promotes it), `items[]` (occupant first, then the ranked queue: rule, name, family, class NOW/NEXT/LATER, headline, body, evidence, evidence_rows, fix_prompt, actions, foot, action, action_text, action_kind, saving, since_turn, window_turns, retires_on, doc_key, explain), `snoozed[]` (rule, until_turn or null for the session), `suppressed[]` (rule, why), `recent[]` (retired nudges). Snoozes, the slot occupant and the promotion budget persist in `~/.cctop/<session>.advisor.json` (the dashboard writes, everyone else reads), so the TUI, the pane and this query show the same nudge. `saving` is one text on every surface that names the tip (see below) |
| `coach [--line] [--snooze RULE] [--snooze-session RULE]` | The coach object ("Lights"), schema 2: `schema`, `state` (kind, line, tokens), `lights[4]` (id, level quiet/watch/act, glyph, number, figure, unit, text, source, approx, lines[3]), `agents`, `nudge` (id, family, class, line1, line2, line3, action_text, action_kind, since_turn, retires_on, acting, queued, saving, explain, and the full words: name, headline, body, evidence[], fix_prompt, actions[] of {kind prompt/slash/allow_rule/setting/key/read, label, payload}, foot — schema 2: `evidence` was one string in schema 1 and is now rows, the old string being `line3`; `actions[]` is new, and a reader of a schema 1 object falls back to `action_text`/`action_kind`), `next` (id, class, promotes, row and the same full words), `snoozed[]`, `recent[]`, `suppressed[]`, `session_mode`, `nudges_this_hour`, `footer` (the overview's `spent so far $X at API prices`, drawn under the pane's coach card). The one-line forms (line1–3, the rows, `lines.l0/l1/l2`) are cut at 52 cells so the TUI, the pane and this output show the same text; the full words are uncut and come from each rule's fixed wording and structural facts only (counts, sizes, prices, command shapes, fixed error-class labels), never from the prompt or tool output. `--line` prints the one-line form for `--columns` (global, default 80: L0 at ≥ 80 columns, L1 at ≥ 40, L2 below); `--snooze` applies a five-turn snooze first (queued for the dashboard while it runs), `--snooze-session` one for the session. `--lines N` (global) reads only the first N transcript lines of a fixture; `CCTOP_FAKE_NOW` (epoch ms) moves the clock; `--surface pane` (global) names the pane as the asker, so a fire this reader promotes itself (no dashboard running) is recorded as shown there. A running dashboard's slot, budget and exposure arm are what the reader shows. `page` is what the Coach view opens on: `slots[]` (x, fold: how many older turns it averages), `charts[]` (`cost`, a `hill` of what each turn cost, and with a tip to start fresh `after`, one bar on the same scale), `no_chart` (why there is none), `headline` (art[5], label[2], line: from twice the first column's cost), `ends[2]` (value, name), `after` (value `≈$0.53`, name, words[3]; `cost_after_clear`), `tip` (rule, class, title, side `now`/`later`, `why[]` of {text, bold}, before, prompt, then, `button` {label, short, kind fill/copy_rule/copy_setting/agents, text}), `cache` and `tests` (name, `marks[]` {x, glyph, role, word}, text, short, quiet, `press`: the prompt a press of the tests' line puts in the box, only with untested edits) |
| `dashboard` | Console, schema 2 (`schema` was 1 before 0.6.0: `tiles`, `nudge` and `rows[9]` are gone, replaced by what follows; the pane reads `schema` and says which cctop it needs on a mismatch): `header` (session, model, version, turn, elapsed, cwd, pr, `team` — `<member>@<team>` only when the attached session is itself a teammate — `from` — `from <id8> · <via>` only when the transcript has a `derived-from` line, the first entry of its last one that names another session (on 2.1.332 a `compact` entry names the session itself and is skipped; a compact-only transcript has no `from`), `via` as written (`clear`, `compact`, `subprocess`), also in `line` after the team — phase {glyph, word, elapsed, tokens}, line, `workflow` — a segment line, the header's second row ` wf     ▸ <phase> <results>/<started> ✗<failed> <cause> $<run $> <overhead>×main  <name>` (`+n live` when more runs are), ` ✗<failed>` its own `crit` segment when the shown phase has failures, the rest `dim` when the run is stalled (else `fg`); only while a workflow run is live or stalled under 30 min, else absent), `cells[6]` (key `1`–`6`, id, opens, and three forms of the label as lines of `{text, tone}` segments: `label` for ≥ 80 body columns, `mid` for cells ≥ 28 wide, `short` below), `act` (key `a`, opens, line, short, tag, nudge or absent, blocked, acting — the coach's slot: a wait pre-empts the nudge, the nudge the state line's tokens, those the first turn's start line), `bodies[8]` (key `1`–`6`, `a`, `0`; id context / limits / cache / cost / work / tools / advisor / events; title; keys; `rows[]` of segment lines, full length — each surface cuts once at its own width; `slices[]` {label, tokens, step} for the two bodies with a bar, step ∈ 0/1/2 into the theme's series ramp, never a colour), tone ∈ fg/dim/accent/ok/warn/crit/bold/s0/s1/s2, `session_mode`, `lines` (the coach's L0/L1/L2, the inline strip), `cost_combined` (as in `summary`). The object does not know which body a surface has open: all eight are in it. Also `budget_usd` (as in `summary`, only with a budget) and `thinking_dropped` {blocks, turns, by_kind} (only after Claude Code dropped thinking, 2.1.308+), `elicitation_waits` {count, total_wait_ms, accept, decline, cancel, open} (only once an MCP server has asked the person something; needs `cctop install`), and `composition[]` {name, tokens}, `composition_source` (`per /context` / `per Claude Code`) and `composition_note` (the source and the capture's age, `per Claude Code, 12s ago`, the label the pane's context light opens with) while a capture of the current window exists |
| `overview [--max-turns N]` | The overview object (mod pane, schema 1): `charts[5]` in order context / spend / cost_per_turn / cache / tool_calls, each with `id`, `title`, `figure` (the whole session's: `412k of 1M · 41 %`, `$14.82 · ≈ $21.70 at 1h`, `≈ $0.60 typical`, `reused 94 %`, `124 calls`), `verdict` {level good/watch/act, text, todo — `Do: …` / `Don't: …`, absent before there is anything to do — metric_id `verdict_<chart>`}, `note` (context: where the composition was read and how long ago, `per Claude Code, 12s ago`; cache: `stays warm ≈ 4 minutes`), `label` (`last N turns` when the per-turn charts — cost per turn, cache, tool calls — keep only the latest N, default 50; context and spend always cover the whole session in at most 120 points), `spec` {kind area_forecast / cumulative_forecast / bars / pills / heat, x and y {from, to, unit}, `series[]` {name, role, points[] {x, y, role?}}, `markers[]` {kind now / compaction / jump / failed / thinking_dropped / over_200k, x, y?, row?, role}, `forecast` {from, to, low, high, role} or null, `thresholds[]` {name, y, role}, `roles[]`} — data only, never geometry, colour or text to draw; roles fg/dim/accent/ok/warn/crit/s0/s1/s2 (and warm, on the page) resolve against the surface's theme — `bar` (context: the `/context` composition as a `stacked_bar`, only while a capture of the current window exists; cache: the countdown as `progress`, only while warm), `readouts[]` {x, text} for the points shown, `legend[]` {role, text, glyph: the shape its mark has in the chart, one character, `■` for a solid one} (only what the colours mean beyond the obvious: a helper agent's bar, a rebuild, past 200k, thinking dropped, a failed call, a budget or spend limit; the tool calls' key `turn →   taller = more calls` is a `dim` entry, drawn without a swatch), `axis[]` {x, text, role} (the labels on the x axis after its first value, each at its `x`: context `6 · now · 142k, +19k a turn` and, with a forecast, `43 · forecast`; spend `now`; one at the axis' end is right-aligned under it), `prevent[]` (cache only, when any: one row per located rebuild a habit avoids — {turn, kind tools_changed (an MCP tool came or went) / prefix_rewritten / params_changed / expired, field effort/model, cause, tokens, habit}), `bar_legend[]` (context only: the composition bar's own legend, {role, text, glyph} per group — system + tools, MCP, memory + skills, conversation, free, reserve, as the bar draws them — kept apart from `legend`), `fallback_cells` {cols, rows, cells} — the chart drawn by `render_cells` at its default size (context 98×8, spend and cost per turn 46×8, cache 46×2, tool calls 46×one row per series, up to 8) as the pane's Raster takes it: `cells` is the base64 of little-endian u32 triplets `[code point, fg, bg]` per cell, a colour `0x00RRGGBB` or `0x01000000` for the terminal's default, `cols × rows` of them — and `bar_fallback_cells` (same shape, for `bar`, 98×1 / 30×1); with `--columns N` and the `--body` that shows them, `drawn` and `bar_drawn` `{key, cols, rows, palette, cells}`, the chart drawn at the pane's box for `N` body columns; and `footer` (`spent so far $X at API prices`). **`page`** is what both surfaces open on: four charts over the same turns, the newest that fit (with `--columns` the slots of that width, else `--max-turns`) and, in a longer session, one slot in front for the average of all older turns. `page.slots[]` {x, label (`14`, `‹47` for 47 older turns), fold (how many turns it averages, else 0), readout (`Turn 14 (now): $2.33, 10 calls, 412k context, 1 helper`)}; `page.charts[]` in order context / cost / cache / tools, each with `id`, `key` (the digit of the view behind it), `title`, `figure` and `figure_side` (beside the chart), `aside` and `aside_side` (`about 12 turns left`, `last turn $2.33`; may be empty), `brief` {level, text, side, todo — only past Good — metric_id}, `spec` (kinds turn_area / bars / pills / heat; `fold` is the averaged slot's x), `top` and `bottom` (the y axis' ends), `limit` {y, label} (the 300k line, when the axis reaches it), `rows[]` {name, total} (the tools: the three most used and `Other`, or up to four by name) and, with `--columns`, `drawn`; `page.key[]` {role, glyph, text, short}, only the marks drawn; `page.limits`, `limits_short` (`41% of 5h, 28% of week`) and `limits_level` (good, or watch / act as the coach's limits light says, watch also from 80 % of the week: both surfaces draw the line in that colour with the word in front; where the two figures do not show the reason, `limits` starts with it and `limits_short` is it alone, `spend limit reached`). Its sentences are listed in `docs/verdicts.md`. The dollar axes (spend, cost per turn) end on a number whose half is as round (`$2.40`, `$10`, `$24`). This object is what both surfaces draw for the overview: the TUI's Console body 1 (`page`, and with a second `1` `charts`) and the pane's Overview view (`page`, and a chart's part of `charts` behind its number), which polls it only while it shows, with `--max-turns` from its body width. The `dashboard` object's `context` body keeps its `rows` and `slices` for JSON readers; neither surface draws them any more. Spend's line is the turns priced one by one (≈) and the figure Claude Code's own count; more than 2 % apart, a readout at now names both. The account's spend limit (status line) adds a threshold line, a legend row and a readout. A session derived from another (`from <id8>` in the header) adds the chain's cost to spend's readouts; an ancestor that changed is read again at most once a minute (`~/.cctop/lineage-cache.json`). A turn without a price has no bar and reads `unpriced`. The thresholds are one table in `src/verdict.rs` |
| `prefix` | `total` and `rows[]` (kind, name, bytes, tokens, count, exact, `in_total`) of what rides on every request; the `deferred tools` row (tools Claude Code loads on demand) has `in_total: false`: it is listed, but not part of `total` |
| `sources` | What is in the window right now and what put it there: `size`, `window`, `prefix` (with `prefix_share`, `prefix_tightened`, `mode` — `estimated`, or `calibrated_at_turn` from a `/context`), `since` (`session-start`, or the last boundary's `kind`, `call` and `delta`), `calls_since`, `rows[]` (source, tokens, share — thinking and prose exact, the rest ≈), `files[]` (path, read, written, reads), `reconciled` and `overflow_raw` (what the estimates would have exceeded the size by), `model_switch_kept`. The `m` inspector's object |
| `lineage` | `{ancestors[], this, descendants[], chain_cost_usd, missing}`; a member is `{id, via, started_at, cost_usd, transcript_found}` (`via`: how that session began, from its own `derived-from`, the first entry naming another session). Ancestors (oldest first) follow `derived-from`, descendants (nearest first) `continued-in`; each relative is `<id>.jsonl` in the session's project directory, else in any under `~/.claude/projects`; the walk stops after 10 hops, at a repeated id and at a missing transcript (`transcript_found: false`, counted in `missing`). `chain_cost_usd` sums the found members; `--lines` does not apply to relatives. An ancestor that changed is read again at most once a minute (`~/.cctop/lineage-cache.json`). |
| `events-page` | The Events page as `cctop run` and the pane draw it, words finished: `headline` (how many things are open, and the turn before which nothing failed), `caption` (`one`, `shared` where `{n}` turns share a bar, and `keys`: what the bars' colours are, `solved` and `open`, each only where a turn has it), `turns` (turn 1 first: `calls`, and of them `solved` and `open`, left out at 0), `notes` (what a line leads to, at most three, by turn: `turn`, `state` open / solved / fixed, `names` longest first, `said` long and short), `more` (the other causes, counted in one sentence: how many are open, how many solved), `next` (`text`, and `button` with the prompt; absent when nothing is open), `log` (how many events `query events` has, long and short), and `empty` before the first call. One thing is one cause: calls that failed by the same action, however often (metric `open_failures`); it is open when any of its failures is. The three lines are the newest open causes; with a line to spare the latest fix, with everything the same call made good, and with another one what it made good. Look-ups, calls you refused and denied calls of an earlier task are plain in the bars and in no count. Limits: `cargo test a` failing and `cargo test b` passing are the same kind of command; a retry whose exit status a pipe hides solves nothing; a line with a command that cannot be named (`$X`) keeps the name of its first one until the same line works; times are UTC, with their day where it is not the newest line's; the last of several shared bars may hold fewer turns; `cctop run` writes the coach's own events into its log, so its count can be higher |
| `events [--since 10m]` | `[{at_ms, kind, text}]`; `--since` accepts `90s`, `10m`, `2h`, `1d` |
| `baseline` | Your last 7 days as medians (`~/.cctop/baseline.json`, recomputed hourly): sessions, cost_per_turn, tokens_per_turn, calls_per_turn, calls_per_session, cache_hit_ratio, tool_error_rate, error_categories (share by class), interruption_rate, commit_without_check_ratio, model_mix, active_hours (messages per local hour of day from `usage-data`; feeds `limits.exhaustion_in_active_hours`) |
| `explain <metric_id>` | id, panel, name, unit, formula, sources, caveats, estimate_when — no session needed |


### What a tip saves

`saving` in `coach`, `advice` and `advisor-page`, the Advisor page's number, the
Coach page's `$1.80 less` and the sentences come from one estimate per rule
(`advice_saving`; for a fresh start `cost_after_clear`):

| Form | When |
|---|---|
| `≈$1.80/turn`, `≈$0.70 once`, `≈$1.20/hour` | the model has a price and it is a cent or more |
| `~152k/turn`, `~111k once`, `~2.40M/hour` | tokens, without a price or under a cent; for a fresh start only without a price |
| `~9:09 once`, `~0:12/turn` | what makes you or Claude wait |
| `avoids a hard stop` | a limit, lost work, a context that is cut |
| empty | a fresh start that saves less than 5 cents or a tenth of the last turn; nothing that can be measured: an answer Claude waits for, a loop whose interval is not known |

`once` is about the next time, not about what is already spent: another large
paste, another read of the same file, another run of agents that bring nothing
back. Per-turn figures other than a fresh start's count the session's median
calls per turn, so the second bar can be off after an unusual turn. Before 0.12.0
the texts were tokens, always, and mostly `/turn`.

## Examples

```
$ cctop query summary | jq '.context.size, .cost, .cost_combined'
{"value":396365,"unit":"tokens","metric_id":"context_size","approx":true}
{"value":9.90,"unit":"USD","metric_id":"cost","approx":false}
{"value":10.03,"unit":"USD","metric_id":"cost_combined","approx":true,"source":"mixed"}

$ cctop query ledger --last 3 | jq '.[] | [.turn, .api_calls.value, .cost.value]'
[13, 16, 1.02]
[14, 52, 4.07]
[15, 0, null]

$ cctop query advice | jq '.primary | {class, rule, headline, saving}'
{"class":"NEXT","rule":"A25","headline":"EXPLORING ×8 · +31k ctx this run","saving":"≈$0.12/turn"}

$ cctop query coach --line
○142k ≈$.03 · ○cache 59m · ○5h — · ●corrections 1 · ▸ trim CLAUDE.md, move rarely-used rules to skills,…

$ cctop query explain cache_hit_ratio | jq .formula
"cache_read / (cache_read + cache_write + fresh_input)"
```

The `summary` and `ledger` shapes are pinned by snapshot tests in `src/snapshots/`.
