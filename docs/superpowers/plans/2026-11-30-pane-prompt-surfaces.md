# Pane prompt surfaces Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** POC 4's screen: with cctop on and its pane off screen (`/cctop-pane mini`, or the pane hidden behind `/diff`), the nudge sits in a band above the prompt, three gauges sit beside it, and a short status row appears under the person's own line when the 5h window or the cache needs attention. The coach's pinned `⚠ cctop: ◐16% …` status goes.

**Architecture:** A new `mini` flag in the pane's `Model` keeps cctop running (poller, timers, placed rows, notify) with the Pane closed. `surfacesOn(model)` (`model.mini || (model.open && model.visibility === 'hidden')`) gates three `ui.render` hooks (`AbovePrompt`, `BesidePrompt`, `StatusLine`) in `plugin/hooks/pane.tsx`; each draws a pure view from `plugin/hooks/views/` over the query JSON already polled. No new polling.

**Tech Stack:** TypeScript (Node ≥ 22, no bun), Claude Code 2.1.332 function hooks (`plugin/.claude/types/claude-code.d.ts`), `node --test`.

**Spec:** `docs/superpowers/specs/2026-11-30-pane-prompt-surfaces-design.md`

## Global Constraints

- Nothing shows while cctop is off (after `/cctop-pane close`) or while the Pane is drawn (docked or inline): every new hook returns `next(e)` unless `surfacesOn(model)`.
- `model.open` keeps meaning "the Pane is open"; the marker's `open` keeps that meaning (`cctop split` reads it). "cctop is on" is `model.open || model.mini`.
- No `$.turn.abort`; the band's stop is the hint text `Esc stops the turn`.
- The person's status-line `text` is never altered: cctop's row is appended after a `\n`, or `next(e)` passes unchanged.
- Validator rules (CLAUDE.md): `$` only in top-level functions of `pane.tsx`; views take `$.ui.resolve(e)` elements and `CoachActions`; never name a local `h` or `Fragment` in a `.tsx`; failures in `.catch` are `next.error`.
- `HIDDEN_STATUS` pinning (`markHidden`/`unpinStatus`, `tests/pane/visibility.test.ts`) stays as is.
- Tones: `CRIT`/`WARN`/`OK`/`ACCENT` from `views/frame.tsx`; `band(ratio, 0.5, 0.8)` for gauge colour.
- Verify each task with `npm run typecheck && npm test`; `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude plugin validate --strict ./plugin` before the last commit.
- Commit subjects: `Pane: …` / `Docs: …`. Never commit `plugin/tsconfig.json` (untracked, not ours), `.test-build/`, `node_modules/`.

## Review Focus

1. **A reload in mini** (the session restarts or the module hot-reloads) — mini comes back with the poller running and no Pane opened. Test in Task 2.
2. **A survey in the band** (`hasSurvey` true) — the band yields so Claude Code's survey shows. Test in Task 3.
3. **`BesidePrompt.maxColumns` 0 or tiny** — the cell draws nothing rather than a clipped half-gauge. Test in Task 4.
4. **`StatusLine.text` null, or `maxRows` already used up by the person's line** — the row stands alone without a blank line; with no room, `next(e)` so the person's line is never pushed out. Test in Task 5.
5. **ctrl+x x on the docked Pane** (not mini) — cctop turns off fully, as today, rather than dropping into mini; and `/cctop-pane close` from mini stops the poller. Test in Task 2 (`ui.close` with origin `person` → no queries on the next tick).

---

### Task 1: Stop pinning the coach status

**Files:**
- Modify: `plugin/hooks/pane.tsx` (`coachChanged` ~l.333–342, `unpinStatus` ~l.192–198, `paneClosed` ~l.1318–1321)
- Modify: `plugin/hooks/model.ts` (`coachStatus` l.144–145, 267, 388; `coach.status` action l.203, 433–434)
- Modify: `plugin/README.md:88-90`
- Test: `tests/pane/coach.test.ts:488-499`

**Interfaces:**
- Produces: `Model` without `coachStatus`; `Action` without `coach.status`. `statusLine()` in `views/coach.tsx` stays (`coachInlineRow` uses it).

- [ ] **Step 1: Change the test.** Rename the test at `tests/pane/coach.test.ts:488` to `'the Coach tab: no coach status is pinned, the fix card fills and never sends, the line says so'`; replace the two `statuses` assertions with `assert.deepEqual($.ui.statuses, [], 'the coach pins no status line');` before and after the second `render(72)`. Drop the `statusLine` import if unused.
- [ ] **Step 2: Run** `npm test` → that test FAILS with the L1 line in `statuses`.
- [ ] **Step 3: Implement.** Delete the `$.ui.status(status)` block from `coachChanged` (keep `notifyNudge` and the NOW toast), the `coachStatus` field/action/reducer case, its dispatch in `unpinStatus`, and the clearing in `paneClosed`. Update the comment above `coachChanged`. In `plugin/README.md` end the sentence after "with Esc" (drop "the coach's one-line form sits under the prompt (`$.ui.status`) …").
- [ ] **Step 4: Run** `npm run typecheck && npm test` → PASS (visibility tests unchanged).
- [ ] **Step 5: Commit** — `Pane: no pinned coach status under the prompt`.

### Task 2: `/cctop-pane mini`

**Files:**
- Modify: `plugin/hooks/model.ts` (`Model.mini: boolean`, initial `false`; action `{ type: 'mini'; on: boolean }`; `surfacesOn`)
- Modify: `plugin/hooks/pane.tsx` (command, `openPane`, `paneClosed`, `persistPane`, `restorePane`, `replaceModel`, `USAGE`, the `model.open` checks that mean "cctop is on")
- Modify: `plugin/hooks/poller.ts` (`writeMarker`: `mini: model.mini`)
- Test: `tests/pane/mini.test.ts`

**Interfaces:**
- Produces:
  - `model.ts`: `export function surfacesOn(model: Model): boolean` — `model.mini || (model.open && model.visibility === 'hidden')`; `export function cctopOn(model: Model): boolean` — `model.open || model.mini`.
  - `pane.tsx`: `async function enterMini($): Promise<string>` returning the reply text; `startCctop($)` / `stopCctop($)` extracted from `openPane`'s `!opened` branch and `paneClosed`'s poller/timer stops, so mini and the Pane share them.
  - Store value `{ open: boolean, view: View, mini: boolean }`; marker key `mini`.

Behaviour (copy fixed here):
- `/cctop-pane mini` from off: set mini, `startCctop` (baseline reset for placed rows, `poller.sync()` then `start()`, usage read), persist, marker, `$.ui.invalidate('ui.render')`. Reply `cctop mini: the pane is off screen, its nudge, gauges and alerts sit around the prompt. /cctop-pane brings the pane back, /cctop-pane close turns cctop off.`
- From an open Pane: set mini first, then `$.ui.close({ id: PANE_ID })`; `paneClosed` sees `mini` and stops only the Pane's own timers (render, hidden watch, charts), not the poller/usage timer. Same reply.
- While mini: reply `cctop is already mini.`
- `/cctop-pane` (no arg) or `/cctop-pane <view>` while mini: mini off, `openPane` (no second `startCctop`). `/cctop-pane close` while mini: mini off, `stopCctop`, reply `cctop pane closed`.
- `restorePane`: saved `mini: true` → `enterMini` (no reply); else today's behaviour.
- `replaceModel` redraw condition: `model.open || model.mini || model.actOpen`. `turn.start`'s `startUsageTimer`, `turn.complete`'s `readUsage`, notify/toast gates, `placeNotes`' redraw: use `cctopOn(model)` where today they read `model.open` meaning "running". `watchForRender`, `overviewShown`, the Pane render path keep `model.open`.
- A `visibility` change and every `paneClosed` call `$.ui.invalidate('ui.render')`.
- `USAGE` gains `|mini`.

- [ ] **Step 1: Write the failing tests** in `tests/pane/mini.test.ts` (boot as `tests/pane/command.test.ts` / `lifecycle.test.ts`; `$.store.map.get('pane')` for the store):
  - `mini from off starts cctop without a Pane` — after `command.run` `mini`: reply as above; `$.ui.openIds` empty; a `cctop query coach` call appears after `$.clock.tick(15_000)`; store `{ open: false, view: …, mini: true }`; the last marker write has `mini: true, open: false`.
  - `mini from an open Pane closes the Pane and keeps polling` — open, then `mini`: `openIds` empty, queries continue on the next tick.
  - `mini twice answers it already is`.
  - `the pane comes back from mini` — `mini`, then no-arg: Pane open, `mini` false, store `mini: false`; `mini`, then `overview`: same with view overview.
  - `close from mini turns cctop off` — no queries after the next tick; store `{ open: false, mini: false }`.
  - `a reload in mini restores mini` — boot with `store: { pane: { open: false, view: 'coach', mini: true } }` and `isInteractive: true`: no Pane opened, queries run.
  - `surfacesOn per state` — unit test over `Model` literals: off → false; open+visible → false; open+hidden → true; mini → true; open+unknown → false.
- [ ] **Step 2: Run** `npm test` → FAIL.
- [ ] **Step 3: Implement** as specified above.
- [ ] **Step 4: Run** `npm run typecheck && npm test` → PASS, the existing command/lifecycle/visibility tests included.
- [ ] **Step 5: Commit** — `Pane: /cctop-pane mini keeps cctop on with the pane off screen`.

### Task 3: The band above the prompt

**Files:**
- Create: `plugin/hooks/views/band.tsx`
- Modify: `plugin/hooks/views/coach.tsx:466` (`mainButtons`), `plugin/hooks/model.ts` (`coachActed`), `plugin/hooks/pane.tsx` (hook, `coachActions` marking), `tests/pane/harness.ts` (`aboveRender`)
- Test: `tests/pane/band.test.ts`

**Interfaces:**
- Consumes: `surfacesOn` (Task 2); `coachOf`, `Coach`, `Nudge`, `CoachActions`, `mainButtons`, `fillTexts` (`views/coach.tsx`); `seg`, `clip`, `width`, `textRow`, `buttonCells`, `CRIT`, `WARN`, `FrameElements` (`views/frame.tsx`).
- Produces:
  - `mainButtons(a: Advice, where: string, actions: CoachActions, hotkeys = false): FrameButton[]` — with `hotkeys` the two buttons carry `'1'`, `'2'`.
  - `model.ts`: `Model.coachActed: string | null` (initial null, cleared on a session change), action `{ type: 'coach.acted'; key: string }`; `export function nudgeKey(n: Nudge): string` → `${n.id}:${n.firedAt ?? 0}`.
  - `band.tsx`: `bandNudge(c: Coach | null, model: Pick<Model, 'coachActed' | 'coachFilled'>): Nudge | null` — the slot's NOW/NEXT nudge unless `acting`, `coachActed === nudgeKey(n)`, or `coachFilled` ∈ `fillTexts(n)`; `bandTree(n: Nudge, columns: number, isWorking: boolean, el: FrameElements, actions: CoachActions): RenderElement`.
  - harness: `aboveRender(bodyColumns: number, extra?: { hasSurvey?: boolean; isWorking?: boolean }): RenderInput<'AbovePrompt', 'terminal'>` (`maxRows: 10`, `isCollapsed: false`, `scroll`/`view` neutral as the d.ts requires).

Row, one line: badge ` NOW ` (inverse, bold, `CRIT`) or ` NEXT ` (inverse, bold, `WARN`), a space, the headline (bold), two spaces, the buttons (`buttonCells`), then `   Esc stops the turn` (dim) only for NOW while `isWorking`. Too wide: drop the hint, then clip the headline (min 8 cells), then drop buttons from the right.

Acted marking: in `pane.tsx`'s `coachActions($)`, `fill`, `copy`, `openSettings`, `snooze`, `gotIt`, `act` first `apply($, { type: 'coach.acted', key: nudgeKey(slot) })` when the slot holds a nudge, then do what they do today (one place, so the card, placed card, act dialog and band all mark it).

- [ ] **Step 1: Write the failing tests** in `tests/pane/band.test.ts` (fixtures as `tests/pane/placed.test.ts`: `idle` from `coach-idle.json`, `nowCoach(cls, fired, extra)`):
  - `the band draws NOW with its headline and two numbered buttons` — at 100 columns one line containing `NOW`, `Rate limit`, `1: Draft the fix`, `2: Snooze`; press keys `['coach-band-7-0-fill','coach-band-7-snooze']` record `['fill','fix it']`, `['snooze','A47']`.
  - `the Esc hint only for NOW while working`.
  - `nothing to act on: no nudge, LATER, acting` — `bandNudge` → `null` for `nudge: null`, class `LATER`, `acting: true`.
  - `acted on: pressed or filled` — `bandNudge(c, { coachActed: 'A47:7', coachFilled: null })` → null; `{ coachActed: 'A47:6' }` → the nudge; `{ coachFilled: 'fix it' }` with a fill action of payload `fix it` → null.
  - `narrow: the hint goes first, then the headline is cut` — NOW working at 60: no `Esc`, width ≤ 60, both buttons; at 40: headline ends `…`, width ≤ 40.
  - Hook (boot as `placed.test.ts`, then `mini`): `the band draws in mini and not with the Pane drawn` — `dispatch('ui.render', aboveRender(100), () => 'core')` → a tree containing `Rate limit` in mini; `'core'` after `/cctop-pane coach` (Pane visible) and after `close`. `the band yields to a survey` → `'core'`. `a press hides the band` — press `coach-band-<fire>-snooze` → next dispatch `'core'`; a coach answer with a new `fired_at_ms` → the band again.
- [ ] **Step 2: Run** `npm test` → FAIL.
- [ ] **Step 3: Implement** the pieces above and the hook:

```ts
on('ui.render', { component: 'AbovePrompt' }, ($, e, next) => {
  const n = surfacesOn(model) && !e.props.hasSurvey ? bandNudge(coachOf(model.query.coach), model) : null;
  return n === null ? next(e) : bandTree(n, e.props.bodyColumns, e.props.isWorking, $.ui.resolve(e), coachActions($));
}).catch(($, e, next) => { $.ui.log(`cctop: band failed: ${next.error.message ?? next.error.kind}`); return next(e); });
```
- [ ] **Step 4: Run** `npm run typecheck && npm test` → PASS.
- [ ] **Step 5: Commit** — `Pane: the nudge in a band above the prompt until it is acted on`.

### Task 4: Gauges beside the prompt

**Files:**
- Create: `plugin/hooks/views/beside.tsx`
- Modify: `plugin/hooks/pane.tsx` (hook), `tests/pane/harness.ts` (`besideRender`)
- Test: `tests/pane/beside.test.ts`

**Interfaces:**
- Consumes: `surfacesOn` (Task 2); `measured`, `at`, `formatAgo`, `formatUsd` (`views/format.ts`); `gauge`, `band`, `sparkline`, `seg`, `dim`, `pad`, `lineWidth`, `textRow`, `CRIT` (`views/frame.tsx`).
- Produces:
  - `BESIDE_STEPS = [24, 18, 10] as const` — the only widths a cell is drawn at.
  - `besideRows(summary: unknown, overview: unknown, maxColumns: number): Line[] | null` — three rows, each exactly the widest step ≤ `maxColumns`, or null below 10.
  - `besideTree(rows: Line[], el: ViewElements): RenderElement` — a column `Box` of `textRow`s.
  - harness: `besideRender(maxColumns: number, isWorking = false): RenderInput<'BesidePrompt', 'terminal'>`.

Values: ctx = `summary.context.ratio` (0–1); 5h = `summary.limits.five_hour` (%, ÷100), flag `!` (bold `CRIT`) when `summary.limits.exhaustion_ms` is a number; cache `cache 59m` from `summary.cache.expires_in` (`formatAgo`), `cache cold` when `summary.cache.warm.value === false`; `$` = `formatUsd(summary.cost_combined)`; sparkline from `overview.charts[id=cost_per_turn].spec.series[0].points[].y`. A missing value draws `–` in its place.

Steps:
- 24: label 4 (`ctx `, `5h  `) + bar 13 + one space + percent right-aligned in 4 (` 41%`, `100%`) + flag 2 (` !` or blank) = 24; row 3 `cache 59m  $14.82 ` + sparkline filling the rest (blank when no overview).
- 18: the same with bar 7; row 3 `cache 59m  $14.82` padded, no sparkline.
- 10: `ctx    41%`, `5h     62%` (`5h    62%!` flagged), `cache 59m` padded.

- [ ] **Step 1: Write the failing tests** in `tests/pane/beside.test.ts` with `fixture('summary')`, `fixture('overview')`:
  - `each step draws three rows exactly its width` — `maxColumns` 40, 24, 23, 18, 17, 10 → every row's `lineWidth` 24, 24, 18, 18, 10, 10.
  - `below the narrowest step nothing is drawn` — 9 and 0 → `null`.
  - `the 5h flag` — `limits.exhaustion_ms = 6_600_000` → row 2 at 24 ends with `!`; `null` → no `!`.
  - `a cold cache and missing values` — `cache.warm.value = false` → row 3 starts `cache cold`; `limits` removed → row 2 contains `–`, width unchanged.
  - `no overview, no sparkline` — `besideRows(s, undefined, 24)` row 3 has none of `▁▂▃▄▅▆▇█`, still 24 wide.
  - Hook: `the gauges draw only when the surfaces are on` — `besideRender(30)` → tree in mini, `'core'` with the Pane visible, `'core'` at `besideRender(5)` in mini.
- [ ] **Step 2: Run** `npm test` → FAIL.
- [ ] **Step 3: Implement** `views/beside.tsx` and the hook (`!surfacesOn(model)` or `rows === null` → `next(e)`; `.catch` logs `cctop: gauges failed: …`).
- [ ] **Step 4: Run** `npm run typecheck && npm test` → PASS.
- [ ] **Step 5: Commit** — `Pane: ctx, 5h, cache and spend gauges beside the prompt`.

### Task 5: The status row

**Files:**
- Create: `plugin/hooks/views/statusline.ts`
- Modify: `plugin/hooks/pane.tsx` (hook), `tests/pane/harness.ts` (`statusRender`)
- Test: `tests/pane/statusline.test.ts`

**Interfaces:**
- Consumes: `surfacesOn` (Task 2); `measured`, `at`, `formatAgo`, `formatTokensTui` (`views/format.ts`).
- Produces:
  - `statusRow(summary: unknown): string | null` — plain text, no escapes.
  - `withStatusRow(text: string | null, row: string, maxRows: number): string | null` — `text + '\n' + DIM + row + UNDIM` (`DIM = '\x1b[2m'`, `UNDIM = '\x1b[22m'`); the row alone when `text` is null or `''`; `null` when `maxRows` ≤ the number of lines `text` has (an absent text counts 0).
  - harness: `statusRender(text: string | null, maxRows = 5): RenderInput<'StatusLine', 'terminal'>` (`isManaged: false`, `isWorking: false`, `columns: 120`).

Copy, parts joined by ` · `, prefixed `cctop  `: `5h full in <formatAgo(exhaustion_ms)>` when `summary.limits.exhaustion_ms` is a number; `cache cold, next turn re-writes <formatTokensTui(recache_tokens_if_cold)>` when `summary.cache.warm.value === false`, else `cache <formatAgo(expires_in)> left` when `expires_in` < 300 000 ms. No part → `null`.

- [ ] **Step 1: Write the failing tests** in `tests/pane/statusline.test.ts`:
  - `statusRow`: exhaustion 6 600 000, warm, 59 min left → `'cctop  5h full in 1h50'`; warm false, recache 158 000 → `'cctop  cache cold, next turn re-writes 158k'`; expires 180 000 → `'cctop  cache 3m left'`; both → `'cctop  5h full in 1h50 · cache 3m left'`; `fixture('summary')` unchanged → `null`.
  - `withStatusRow`: `('mine','cctop  x',5)` → `'mine\n\x1b[2mcctop  x\x1b[22m'`; `(null,…,5)` and `('',…,5)` → `'\x1b[2mcctop  x\x1b[22m'`; `('a\nb',…,2)` → `null`; `('mine',…,0)` → `null`.
  - Hook: summary with `exhaustion_ms` set; `dispatch('ui.render', statusRender('mine'), (e) => e.props.text)` → `'mine\n\x1b[2mcctop  5h full in …'` in mini, `'mine'` with the Pane visible and after `close`; with `fixture('summary')` in mini → `'mine'`.
- [ ] **Step 2: Run** `npm test` → FAIL.
- [ ] **Step 3: Implement** `views/statusline.ts` and the hook: `!surfacesOn(model)` → `next(e)`; `row = statusRow(model.query.summary)`; `text = row === null ? null : withStatusRow(e.props.text, row, e.props.maxRows)`; `text === null ? next(e) : next({ ...e, props: { ...e.props, text } })`; `.catch` logs `cctop: status row failed: …`.
- [ ] **Step 4: Run** `npm run typecheck && npm test` → PASS.
- [ ] **Step 5: Commit** — `Pane: a short status row when the 5h window or the cache needs it`.

### Task 6: Docs and live checks

**Files:**
- Modify: `docs/superpowers/specs/2026-11-26-cctop-mod-pane-design.md:33`, `plugin/README.md` (the `/cctop-pane [view|close]` paragraph ~l.92 and the "act dialog, placed rows, fills" paragraph ~l.105), `README.md:78`, `docs/verification/pane.md` (after item 55), `plugin/skills/cctop/SKILL.md` only if it lists the command's arguments

- [ ] **Step 1:** Old spec l.33: strike the bullet (`~~…~~`) and append ` — built after all: see 2026-11-30-pane-prompt-surfaces-design.md`.
- [ ] **Step 2:** `plugin/README.md`: `/cctop-pane [view|mini|close]`; one paragraph — `mini` takes the pane off screen and keeps cctop running; then (and while the pane hides behind `/diff`) the nudge sits in a band above the prompt until you act on it (digits press its buttons once the band is focused), ctx/5h/cache/spend gauges sit beside the prompt in fullscreen, and a short dim row under your status line says when the 5h window fills before reset or the cache has gone cold; `/cctop-pane` brings the pane back, `close` turns all of it off. `README.md:78`: one sentence pointing at `mini`.
- [ ] **Step 3:** `docs/verification/pane.md`, items 56–60, each with `Setup`, `Expected`, `Claude Code version:` and `Result: pending`: 56 `mini` from the docked pane and back (`/cctop-pane`), and `close` from mini; 57 the band in mini (NOW/NEXT, `ctrl+x tab` then `1`/`2`, Esc hint mid-turn, gone after a press and after the fix is filled, back for the next nudge); 58 gauges in `/tui fullscreen` in mini, the terminal narrowed until the cell drops a step, then vanishes; 59 the status row (idle past the cache TTL in mini: the row appears under your own line, the line unchanged) and the same surfaces with the pane behind `/diff`; 60 no `⚠ cctop: …` line under the prompt while the pane is docked.
- [ ] **Step 4: Run** `npm run typecheck && npm test && make check` and `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude plugin validate --strict ./plugin` → all pass.
- [ ] **Step 5: Commit** (with the spec and this plan) — `Docs: /cctop-pane mini and the prompt surfaces; live checks 56–60`.
