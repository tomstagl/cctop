# Pane prompt surfaces — design

Date: 2026-11-30 · Status: approved in conversation · Design source: POC 4 "Beyond the pane" (https://claude.ai/artifact/13BthbakcasCgCQk8Zed7B, `tasks/design-mod-pane/Poc4Surfaces.dc.html`)

## Why

The mod-pane spec (`2026-11-26-cctop-mod-pane-design.md` §2) dropped three POC 4 surfaces as "extras the review did not keep". The person never decided that; it was an inference. They want them built: the band above the prompt, the gauges beside it, and an addition to the status line.

## Goals

- **`/cctop-pane mini`**: cctop on, pane off screen — the POC 4 screen on request.
- **Band** (`AbovePrompt`): one row with the nudge in the slot and its two main actions, next to the prompt where a digit presses them.
- **Gauges** (`BesidePrompt`): ctx and 5h as small bars, cache warmth, $ with a cost-per-turn sparkline.
- **Status row** (`StatusLine`): one short dim row under the person's own line, only when there is something to act on: the 5h window filling before its reset, or the cache gone cold / about to.
- **Remove the pinned coach status** (`$.ui.status(statusLine(...))`, drawn by Claude Code as `⚠ cctop: ◐16% ○1% ○41m ◐4 unchecked`). The person's ruling: it has no benefit. The `HIDDEN_STATUS` pin (pane open but not drawn) stays — it says why nothing appeared.

## When the surfaces show (the person's rulings, 2026-11-30)

POC 4 is the screen where cctop is on and its pane is **not** on screen. So:

| cctop state | Band / gauges / status row |
|---|---|
| Off (`/cctop-pane close`, or never opened) | none — they are part of cctop, not a separate feature |
| Pane docked and drawn (`placement: dock`, visible) | none — the pane shows it all |
| Pane drawn inline above the prompt (< 110 columns, classic renderer) | none — the pane's strip is already there |
| Pane open but not drawn (`visibility: hidden`: `/diff` holds the dock, or another plugin's pane is the shown tab) | shown |
| **Mini** (`/cctop-pane mini`) | shown |

`surfacesOn(model) = model.mini || (model.open && model.visibility === 'hidden')`. Placed transcript rows keep their own rule (whenever cctop is on).

**`/cctop-pane mini`** (new): takes the pane off screen and keeps cctop running — the poller, usage timer, placed rows, notifications and toasts all keep going; only the Pane is closed. `/cctop-pane` or `/cctop-pane <view>` from mini opens the pane again (mini ends); `/cctop-pane close` ends both; `/cctop-pane mini` while mini answers that it already is. Mini survives a reload as the open pane does (`$.store` `{ open, view, mini }`; restore re-enters mini). The marker gains `mini: true|false`; its `open` keeps meaning "the Pane is open" (so `cctop split`'s check is unchanged).

## Non-goals and anti-goals

- **Display while cctop is off (anti-goal, the person's ruling):** nothing shows after `/cctop-pane close`. No polling is added beyond what the open pane already does; mini keeps the same poller running.
- No stop button: the band says "Esc stops the turn" as a hint, no `$.turn.abort` (as decided for the act dialog).
- The person's own status line is never changed: cctop's row is appended after it (`text + "\n" + row`); with no row to add, `next(e)` unchanged. Not a `tail`: the person's line pads its right segment to the full width, so a tail is always cut away (fewer than 4 columns left).
- No TUI counterpart: the TUI has no prompt to sit beside.

## Constraints (2.1.332 d.ts)

- `AbovePrompt`: yield while `hasSurvey`; lay out in `bodyColumns`; one row (`maxRows` may be small). Buttons inside it are pressable with digits once the band is focused. Raised on every surface.
- `BesidePrompt`: terminal fullscreen layout and desktop only; `Box`/`Text` only, no hover, no Buttons; total width `maxColumns` (0 = none); keep the width steady across redraws (a cell takes the width it measures).
- `StatusLine`: terminal only; `text` is a row a line, cut at `maxRows` (≤ 5, 0 when no row is spare); SGR escapes in it are drawn.
- Plugin validator rules (CLAUDE.md): `$` only in top-level functions of `pane.tsx`; views get a facade (`$.ui.resolve(e)` elements, `CoachActions`).

## Approaches

1. **Three `ui.render` hooks in `pane.tsx`, pure views in `views/` (chosen).** Reuses module state, the poller's coach/summary JSON and the coach card's `mainButtons`, so a press does what the card does.
2. A separate hooks module: needs its own poller and state, which contradicts "part of cctop". Rejected.
3. Text produced in Rust (`dashboard.rs`-style cut strings): buys no TUI/pane parity since the TUI has no prompt. Rejected.

## Design

**Band** — `views/band.tsx`, `bandTree(coach, bodyColumns, el, actions)`:

```
NOW  3 fails in a row: gh pr view ×2, git push      [ draft ] [ snooze ]   Esc stops the turn
```

- Drawn only when there is something to act on and it has not been acted on (the person's ruling): the slot holds a NOW or NEXT nudge (`coach.nudge`, `cls` NOW/NEXT), it is not `acting`, its fix is not the text in the prompt box (`model.coachFilled` ∉ `fillTexts(n)`), and the person has pressed none of its actions (fill, copy, open settings, snooze, got it, act) in the band, the coach card, a placed card or the act dialog. A press records `${id}:${firedAt}` (`model.coachActed`); the band returns only for a different nudge. Otherwise `next(e)` (no row).
- Badge (NOW inverse/CRIT as the placed card, NEXT in the coach's NEXT tone), headline clipped to fit, then `mainButtons(a, 'band-<fire>', actions)`. The Esc hint only for NOW and only while `isWorking`, dropped first when narrow; then buttons stay and the headline is cut.
- Yields (`next(e)`) while `hasSurvey`.

**Gauges** — `views/beside.tsx`, `besideTree(summary, overview|ledger, maxColumns, el)`:

```
ctx ███████░░░░ 41 %
5h  █████████░░ 62 % !
cache 59m  $14.82 ▁▃▁▂▅▄
```

- ctx = `context.ratio`; 5h = `limits.five_hour` (a `!` when the window fills before its reset: `limits.exhaustion_ms.value` < `limits.five_hour_resets_at_ms`); cache = `cache.warm` + `cache.expires_in` (`cold` when not warm); $ = `cost_combined`; sparkline from the per-turn costs the pane already has (last ≤ 8 turns). Tones from the theme keys the pane uses (CRIT ≥ 80 %, warning ≥ 50 %).
- Width ladder, fixed per step so the cell does not jitter: full (≈ 26 cols) → no sparkline → bars shortened → ctx/5h numbers only → nothing (`next(e)`) when `maxColumns` is below the narrowest step. Missing values draw `–`.

**Status row** — `views/statusline.ts`, `statusRow(summary): string | null`:

```
cctop  5h full in 1h50 · cache cold, next turn re-writes 158k
```

- Parts, each only when it applies: `5h full in <dur>` when the window fills before its reset — `limits.exhaustion_ms` is a measured epoch-ms value that cctop sets even when the window would fill only after the reset, so the pane compares it with `limits.five_hour_resets_at_ms` and prints `exhaustion − now` (corrected in the final review); `cache cold, next turn re-writes <tokens>` when `cache.warm` is false, or `cache <m>m left` when `cache.expires_in` < 5 min (`recache_tokens_if_cold` for the tokens). None apply → `null`, no row.
- The whole row dim, with SGR (`\x1b[2m…\x1b[22m`). Hook: when `maxRows` leaves room for one more row, `next({ ...e, props: { ...e.props, text: (text ?? '') === '' ? row : text + '\n' + row } })`; otherwise `next(e)`.

**Pinned coach status removed** — `coachChanged` no longer calls `$.ui.status(statusLine(c, …))`; `Model.coachStatus`, the `coach.status` action, the clearing in `paneClosed`/`unpinStatus`, and `statusLine()` in `views/coach.tsx` go if nothing else uses them. The NOW toast and `notifyNudge` in `coachChanged` stay. `HIDDEN_STATUS` pinning stays.

**Redraws** — `replaceModel` asks for a redraw while `model.open || model.mini || model.actOpen` (today: `open || actOpen`); entering/leaving mini, a visibility change and every close invalidate `ui.render` so the surfaces appear and disappear at once. The hidden watch (`watchForRender`) stays guarded by `model.open`: in mini no Pane render is expected. The `HIDDEN_STATUS` notice stays as it is in the hidden state; the surfaces show beside it.

**Tests** (`tests/pane/`): mini (enter from closed and from open, leave by `/cctop-pane`, `close`, restore after reload, the poller keeps running, the marker's `mini`); `surfacesOn` per state of the table; band tree per class / empty slot / acted / filled / survey / narrow widths; gauges per width step and missing values; status-row parts and absence, the person's text kept above it; no `$.ui.status` call for the coach; each hook passes when `surfacesOn` is false. Verification: `docs/verification/pane.md` new items (mini, band, gauges in fullscreen, status row, the `/diff` case, the coach status gone) as `Result: pending`.

**Docs** — the mod-pane spec §2 line struck with a pointer here; `plugin/README.md` and `README.md` document `/cctop-pane mini` and what shows around the prompt in mini or behind `/diff`.

## Left to the builder

- Exact column counts of the gauge ladder steps. The sparkline reads `overview.charts[id=cost_per_turn].spec.series[0].points[].y`, polled only while the Overview is shown; without it the gauge omits the sparkline.
- NOW/NEXT tones: `CRIT` / `WARN` from `views/frame.tsx`, as `classColor` in `views/coach.tsx`.
