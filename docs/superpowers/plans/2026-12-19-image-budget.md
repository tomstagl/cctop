# Image Budget Implementation Plan (#87)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The docked pane never hands Claude Code more than 2,097,152 bytes of `Image` source in one tree, so it is never refused and never empty; charts that do not fit are drawn as cells.

**Architecture:** A pure function, `imagePlan(jobs, mode)` in `plugin/hooks/charts.ts`, decides which charts are pictures before any PNG is drawn. It charges each chart the most bytes a PNG of its box can ever take (`pngBound(cols, rows)`) and takes charts in one fixed order until the budget is used. `refreshCharts` in `pane.tsx` draws every job in the kind the plan gives it. Nothing in Rust or `charts.wasm` changes.

**Tech Stack:** TypeScript (function hooks, Node >= 22 tests), Python 3 (`scripts/pane_e2e.py`).

**Ticket:** issue #87; rules for all tickets: issue #66.

## Global Constraints

- `make check && npm run typecheck && npm test` green at every commit. `npm run typecheck` checks `plugin/` with `noUncheckedIndexedAccess`.
- `CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude plugin validate --strict ./plugin` passes. Keep `$` in top-level functions of `pane.tsx`; `charts.ts` stays free of `$`.
- The plugin supports Claude Code 2.1.332 and later: no new `$` surface is used here.
- No log line, toast or status is added. `$.ui.log` text shows in the transcript.
- Live-terminal checks are added as `Result: pending`. Automation never marks them passed.
- The repo is public: no local paths, session ids or email in commits.
- Commit subjects are prose (`Pane: …`, `Scripts: …`, `Docs: …`) and name `(#87)`.
- Generated files (`charts.wasm`, fixtures, `site/`) are not touched.

## What was measured while planning (Claude Code 2.1.353, this commit)

- The limit counts **decoded PNG bytes**, not base64, as the d.ts says (`ImageSource`: "at most 2 MiB decoded, which also bounds a whole tree's Images together"). A 107-column body with about 2.08 MB decoded (2.8 MB base64) is accepted; an 80-column body with 2,231,395 bytes is refused.
- Pane body widths: 140 terminal columns give 62, 180 give 80, 220 to 340 give 89. With `pluginPanes.dockColumns` set to 270, 340 columns give a body of 152, the two-column layout.
- Fixture B in picture mode: 1.75 MB to 2.0 MB below 76 body columns, over the limit from 76, 4.8 MB at 256.
- PNG size depends strongly on the data: 230 to 2,048 bytes a cell for the same spend chart in different sessions. 2,048 is raw RGBA: `encode_png` uses `png::Compression::Fast`, and that crate writes stored blocks when compression does not help. So the worst case is exact: a stored picture. Fixture B's spend chart is one at every width (1,196,446 bytes at 73 x 8 cells, equal to `pngBound(73, 8)`).
- `make check-pane` today: 5 of 8 layouts pass; `180 image growing`, `180 image large` and `180 auto large` fail with the ticket's message. The debug log has no other `[cctop] $.ui.log` line than the load line when the pane works.

## Rulings made while planning

1. **Charge the worst case of the box, not the bytes of this update's PNG.** The ticket asks for three things at once: a reserve for the next update, the same state always giving the same charts, and no flipping. Real bytes move with every poll, so a chart near the edge would flip; remembering the last choice would fix that but makes the choice depend on history. The worst case depends only on the boxes, so a choice changes only when a box does: a new width, a new turn, a new tool, the context bar appearing.
   It also decides before drawing, so no PNG is drawn and thrown away.
   **Cost, to state in the pull request:** fewer pictures than would fit by luck. With fixture B at 140 columns, all seven charts are pictures today; after this change the cost and tool charts and the countdown are cells there. At 180 columns only the spend chart is cells.
2. **Order: context, spend, context bar, cache, tool calls, cost per turn, cache countdown.** The two area charts gain most from smooth pixels and their boxes do not grow with the session. The per-turn charts grow with every turn, so they come after and cannot push an area chart out. A chart that does not fit is skipped and later ones may still fit.
3. **The countdown is charged at its widest (30 cells).** Its box changes width with its own text (`≈ 1 hour`, `≈ 13 minutes`), which would otherwise make it flip while the clock runs. It is last, so its coming and going moves no other chart.
4. **Reserve: 64 KiB.** The worst-case charge is already the main reserve. The 64 KiB cover what the pane does not count, such as a different encoder.
5. **No change to PNG compression or scale.** That would need a new wasm and slower drawing; #74 and #77 own it.
6. **The fake engine refuses oversized trees too**, so every pane test is a guard, not only the new ones.

## Review Focus

1. A render that lands while the new pictures are being drawn. `refreshCharts` has no `await` between its first and last `pictures.set`, so a render sees the old set or the new set, never a mix. Keep it so.
2. Blits: a chart whose kind changed must go through a redraw, not a blit. The existing `shown.kind !== picture.kind` check does it.
3. A denied probe (tmux) after the first render: all charts become cells, and charts that were cells already are not drawn again, because `pictureHash` is the same for `cells` in both modes.
4. Charts that cannot be pictures (over 255 cells, or the sparkline form) must not be charged.

---

### Task 1: The plan (pure)

**Files:**
- Modify: `plugin/hooks/charts.ts`, `plugin/hooks/views/overview-charts.tsx`
- Test: `tests/pane/image-budget.test.ts` (new)

**Interfaces (all in `plugin/hooks/charts.ts`):**

```ts
/** The most `Image` source Claude Code takes in one tree, in decoded bytes; a tree over it is refused whole. */
export const IMAGE_SOURCE_LIMIT = 2 * 1024 * 1024;
/** Kept free below the limit. */
export const IMAGE_RESERVE = 64 * 1024;
/** The most bytes a PNG of `cols` × `rows` cells can take, whatever is drawn in it. */
export function pngBound(cols: number, rows: number): number;
/** The keys of the jobs drawn as pictures; the rest are cells. Takes the jobs in their order. */
export function imagePlan(jobs: readonly PictureJob[], mode: ChartsMode): ReadonlySet<string>;
```

`PictureJob` gains `widest?: number`: "The widest this box gets at this pane width, when its own text changes its width; charged instead of `cols`."

In `overview-charts.tsx`: `pictureJobs` returns its jobs in the picture order and sets `widest: COUNTDOWN` on the cache bar.

- [ ] **Step 1: Write the failing tests.** `tests/pane/image-budget.test.ts`. Load the wasm as `overview-charts.test.ts` does. `OVERVIEWS` is every file in `tests/pane/fixtures` matching `/^overview(-(?!cells).*)?\.json$/`, read from the directory so that a new fixture is covered without a change here (assert there are at least 7).

```ts
const bytesOf = (p: Picture | null): number => (p?.kind === 'image' ? Buffer.from(p.png, 'base64').length : 0);
const WIDTHS = [60, 62, 72, 80, 89, 107, 122, 152, 256];

test('pngBound is never below a real PNG, and equals one that does not compress', async () => {
  // every job of every overview at WIDTHS with cols and rows <= IMAGE_MAX_CELLS and !job.cells:
  //   bytesOf(drawPicture(wasm, job, 'image')) <= pngBound(job.cols, job.rows)
  // fixture B, 80 columns, chartKey('spend'): the two are equal (the crate's stored fallback)
});

test('the worst case of the planned pictures stays under the limit at every width, for every fixture', () => {
  // every overview, every width 1..520, plan = imagePlan(pictureJobs(o, w), 'image'):
  //   sum of pngBound(job.widest ?? job.cols, job.rows) over planned jobs <= IMAGE_SOURCE_LIMIT - IMAGE_RESERVE
  //   no planned job has cells === true, cols > IMAGE_MAX_CELLS or rows > IMAGE_MAX_CELLS
});

test('the real bytes of the planned pictures stay under the limit', async () => {
  // every overview at WIDTHS: sum of bytesOf over the planned jobs <= IMAGE_SOURCE_LIMIT
});

test('which charts are pictures: the area charts first, then what still fits', () => {
  // fixture B, sorted key lists:
  //   62:  context, spend, context bar, cache
  //   80:  all but spend
  //   122: context, cache, cache bar
  //   256: spend
  //   59 (sparkline): none
  // mode 'cells': none at any of these widths
});

test('new values in the same boxes never change the choice', () => {
  // every overview at WIDTHS: clone the raw JSON, scale every series point's y by 0.5, 0.9, 1.1 and 2
  // (leave x, y axis and series names alone): the plan's keys equal the original's
});

test('the countdown running down never changes the choice', () => {
  // fixture B with the cache note set to 'stays warm ≈ 1 hour', 'stays warm ≈ 59 minutes', 'stays warm ≈ 5 minutes', at every width 60..300:
  // the three plans are equal
});

test('the same overview gives the same plan', () => {
  // two separate overviewOf(...) of one fixture, one of them planned after plans for other fixtures and widths: equal
});

test('the budget holds while a session grows turn by turn', () => {
  // fixture B; for n = 1..maxTurnsFor(w) set x.to = x.from + n - 1 on cost_per_turn, cache, tool_calls (spec and bar spec untouched),
  // at each of WIDTHS: worst-case sum <= budget, and context and spend keep the choice they had at n = 1
});
```

Write the bodies out in full. The comments above give the exact assertions.

- [ ] **Step 2: Run** `npm test`. Expected: `tsc` fails, `imagePlan` and `pngBound` are not exported.

- [ ] **Step 3: Implement in `charts.ts`**, next to `drawPicture`:

```ts
/** Everything a PNG carries beside its pixels: signature, IHDR, IDAT and IEND framing (57) and the zlib header and checksum (6). */
const PNG_FRAMING = 63;

export function pngBound(cols: number, rows: number): number {
  // encode_png (crates/cctop-charts) writes RGBA without filters, one byte before
  // each line, and stores the data in blocks of 65535 (5 bytes each) when
  // compressing does not make it smaller: no picture is larger than that.
  const raw = rows * 16 * PNG_SCALE * (cols * 8 * PNG_SCALE * 4 + 1);
  return raw + Math.ceil(raw / 65535) * 5 + PNG_FRAMING;
}

const fitsImage = (job: PictureJob): boolean => !job.cells && job.cols <= IMAGE_MAX_CELLS && job.rows <= IMAGE_MAX_CELLS;

export function imagePlan(jobs: readonly PictureJob[], mode: ChartsMode): ReadonlySet<string> {
  const plan = new Set<string>();
  if (mode !== 'image') return plan;
  let left = IMAGE_SOURCE_LIMIT - IMAGE_RESERVE;
  for (const job of jobs) {
    if (!fitsImage(job)) continue;
    const bytes = pngBound(job.widest ?? job.cols, job.rows);
    if (bytes > left) continue;
    left -= bytes;
    plan.add(job.key);
  }
  return plan;
}
```

  `drawPicture` uses `fitsImage(job)` for its own check, so the two agree. Say in the doc comment of `imagePlan` why it charges the worst case (ruling 1).

- [ ] **Step 4: Implement in `overview-charts.tsx`:**

```ts
/** Which charts are pictures first when not all fit (`imagePlan`): the area charts, whose size does not grow with the turns, then the per-turn ones; the countdown comes and goes, so it is last. */
const PICTURE_ORDER = [chartKey('context'), chartKey('spend'), barKey('context'), chartKey('cache'), chartKey('tool_calls'), chartKey('cost_per_turn'), barKey('cache')];
```

  Place it after `chartKey` / `barKey`. End `pictureJobs` with a sort by the index in `PICTURE_ORDER`, an unknown key last. Add `widest: COUNTDOWN` to the cache bar's job. Update the doc comment.

- [ ] **Step 5: Run** `npm run typecheck && npm test` → green. The order of the jobs is not asserted by any existing test.
- [ ] **Step 6: Commit** — `Pane: which charts fit Claude Code's picture budget (#87)`.

### Task 2: The pane draws by the plan

**Files:**
- Modify: `plugin/hooks/pane.tsx` (`refreshCharts`, the import, the comment above it), `plugin/hooks/views/overview-charts.tsx` (header comment), `tests/pane/harness.ts`, `tests/pane/overview-charts.test.ts`
- Test: `tests/pane/overview-charts.test.ts`

**Interfaces:**
- Consumes: `imagePlan`, `IMAGE_SOURCE_LIMIT` from Task 1.
- Produces in `tests/pane/harness.ts`: `export function imageBytes(node: RenderNode | undefined): number`, the decoded bytes of every `Image` `source.png` in a tree.

- [ ] **Step 1: Make the fake engine refuse as the real one does.** In `fakeOn`'s `dispatch`, inside the `try`:

```ts
const out = await reg.handler($, input, makeNext(inner));
// Claude Code refuses the whole tree; the hook's `.catch` answers, as for a throw.
if (event === 'ui.render' && imageBytes(out as RenderNode | undefined) > IMAGE_SOURCE_LIMIT)
  throw new Error(`returned a tree Pane refuses: more than ${IMAGE_SOURCE_LIMIT} bytes of Image source in one tree`);
return out;
```

  `harness.ts` spells the limit as its own literal `2097152`, so a wrong constant in the plugin is caught.

- [ ] **Step 2: Write the failing tests** in `overview-charts.test.ts`, using `bootPane`:

```ts
test('a large session in a wide picture terminal: the pane is drawn, under the limit, and nothing is logged', async () => {
  for (const columns of [62, 80, 107, 152]) {
    const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' }, columns);
    await advance(1);
    await advance(1);
    const before = $.ui.logs.length; // the load line
    const tree = await render();
    assert.ok(tree !== undefined, `${columns}: refused`);
    assert.ok(renderToText(tree, columns).some((l) => l.includes('142k of 1M')), `${columns}: blank`);
    assert.ok(imageBytes(tree) > 0 && imageBytes(tree) <= 2097152, String(columns));
    assert.equal(all(tree, 'Image').length + all(tree, 'Raster').length, pictureJobs(B(), columns).length, `${columns}: every chart is drawn`);
    assert.equal($.ui.logs.length, before);
    assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
  }
});

test('a session that grows while the pane is open keeps updating, under the limit', async () => {
  // bootPane({ TERM_PROGRAM: 'ghostty' }, 80); script OVERVIEW_ARGV(80) with fixture('overview') (1.1 MB of pictures) BEFORE the first read:
  // give bootPane an `overview` parameter, default 'overview-b'.
  // render; then script fixture('overview-b') (2.2 MB if all were pictures), advance(10_000), advance(1), render:
  //   the tree shows '142k of 1M', imageBytes <= 2097152, no log line contains 'failed'
});

test('an update with the same boxes keeps every chart what it was', async () => {
  // ghostty, 80 columns, fixture B; kinds = key → 'Image' | 'Raster' from the tree.
  // Five times: change cost_per_turn's and spend's points (as the blit test does), advance(10_000), advance(1), render:
  //   kinds equal the first; $.ui.blits grew; no redraw was needed for a kind change
});

test('a denied probe at a wide pane: all cells, and the charts that were cells are not drawn again', async () => {
  // ghostty + TMUX, 80 columns; after the first render: renders = chartsRenderer()!.renders, images = number of Image nodes
  // deny as the existing test does, advance(200), advance(1), render:
  //   no Image; chartsRenderer()!.renders === renders + images
});
```

- [ ] **Step 3: Run** `npm test`. Expected red: the first test (80 and 152: `render` answers `undefined` and the log has `cctop: render failed: returned a tree Pane refuses…`), the second, and the existing `pictures in a picture terminal` (122 columns, 2.35 MB). This is the ticket's bug in the unit tests.

- [ ] **Step 4: Implement in `refreshCharts`:**

```ts
const jobs = pictureJobs(o, columns);
const plan = imagePlan(jobs, modeOf(model));
…
for (const job of jobs) {
  const mode: ChartsMode = plan.has(job.key) ? 'image' : 'cells';
  const hash = `${pictureHash(job, mode)}:${source}`;
```

  The old `const mode = modeOf(model)` goes. Nothing else in the function changes. Add to its comment: the plan keeps the tree under what Claude Code takes, and all pictures are set before the first `await`, so a render never mixes two plans. In the header of `overview-charts.tsx`, say that a chart that does not fit the budget is cells in a picture terminal too.

- [ ] **Step 5: Bring the existing tests to the new behaviour:**
  - `picturesAt` draws by `imagePlan(jobs, mode)`, as `pane.tsx` does.
  - `pictures where the terminal draws them` (122 columns): `Image` keys are the plan's (context, cache, cache bar); the other four are `Raster`; every `Image` still has PNG bytes and an alt; the text assertions stay.
  - `pictures in a picture terminal`: `images.length` equals the plan's size, not all jobs; the probe assertions stay.
  - `a denied probe turns the session to cells` and `a probe denied for a reason that is not the alt…` must pass unchanged.

- [ ] **Step 6: Run** `npm run typecheck && npm test && CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1 claude plugin validate --strict ./plugin` → green.
- [ ] **Step 7: Commit** — `Pane: charts past the picture budget are cells, so the pane is never refused (#87)`.

### Task 3: The end-to-end check, wider and stricter

**Files:**
- Modify: `scripts/pane_e2e.py`

- [ ] **Step 1: A dock width.** `Pane.__init__(…, env=None, dock=None)`; `_write` puts `"pluginPanes":{"dockColumns":N}` into `config/.claude.json` when `dock` is given (build the file with `json.dumps`). Without it the pane body never gets wider than 89 columns, so the two-column layout is not tested.
- [ ] **Step 2: A two-column layout.** `LAYOUTS` entries become `(columns, charts, session, dock)`, `None` for the existing eight. Add `(340, "image", "large", 270)` and `(340, "image", "growing", 270)` (body 152). Adapt `check_layout` and the print in `main`; print the dock only when set. Confirm that the pane is two columns there: if `Spend`'s and `Cost per turn`'s titles are not on one row, the layout proves nothing.
- [ ] **Step 3: Nothing in the transcript.** Add

```python
    def said(self):
        """What the plugin wrote into the transcript, its one load line aside."""
        return [l for l in self._log().split("\n") if "[cctop] $.ui.log: " in l and "; self-check ok" not in l]
```

  and in `check_layout` a problem `f"{len(said)} lines written to the transcript, first: …"` when it is not empty.
- [ ] **Step 4: Prove the check catches the bug.** Export the base commit and run the new script on it:
  `git worktree add --detach <scratch>/base 5ff62f3`, then `python3 scripts/pane_e2e.py check --tree <scratch>/base --bin target/release/cctop`. Expected: FAIL on `180 image growing`, `180 image large`, `180 auto large` and both 340 layouts; the others pass. Remove that worktree afterwards.
- [ ] **Step 5: Run** `make check-pane` on the branch → all ten layouts `ok`. Run it twice. A step that does not come within 60 s is the script's failure on a busy machine, not the pane's; run it again before reading anything into it.
- [ ] **Step 6: Commit** — `Scripts: check-pane covers a two-column pane and the transcript (#87)`.

### Task 4: Docs and the pending live check

**Files:**
- Modify: `docs/verification/pane.md`, `plugin/README.md`, `README.md`

- [ ] **Step 1: `docs/verification/pane.md`.** After item 57, before the run notes, in the form of its neighbours:

  **58. A wide pane in iTerm2 keeps its charts** (#87). Setup: iTerm2 3.5 or later, not in tmux, a window of 180 or more columns, `/tui fullscreen`, a session with a context of 100k or more and several turns; `CCTOP_PANE_CHARTS=image`; open `/cctop-pane` on the Overview, work for a few turns, then make the pane wider until the charts under the context chart stand side by side. Expected: the pane is never empty; some charts are smooth pictures and the others half blocks, and none changes between the two while nothing but values changes (a new turn or a new width may change one); labels and values keep updating; no `cctop: render failed` line in the transcript. `Claude Code version:` empty, `Result: pending`.

  **59. The same in Ghostty** (#87). Setup: Ghostty with item 47's settings, not in tmux, default charts; the rest as item 58. `Result: pending`.

  Item 47 says every chart is smooth. Change that sentence only: the charts that fit Claude Code's 2 MiB for pictures are smooth, the context chart among them up to about 130 body columns, the rest are half blocks (#87). Its `Result:` stays pending.

- [ ] **Step 2: `plugin/README.md` ("Pictures or cells") and `README.md` ("Which terminals show pictures").** One sentence in each: `Claude Code takes at most 2 MiB of pictures in one pane, so on a picture terminal the charts that do not fit are drawn as cells; which ones depends only on the pane's width and the number of turns and tools.` Neither paragraph is inside a marked block, so `make site` is not needed.
- [ ] **Step 3: Run** `make check && npm run typecheck && npm test` → green.
- [ ] **Step 4: Commit** — `Docs: pictures up to Claude Code's 2 MiB, and the live checks for it (#87)`.

---

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| The total never exceeds the limit, at any width and with any fixture (test) | Task 1: worst case under the budget for every overview fixture at widths 1 to 520; `pngBound` never below a real PNG; real bytes under the limit at nine widths. Task 2: the fake engine refuses oversized trees in every pane test. |
| The pane is never empty because of it: `make check-pane` passes in every layout | Task 2's first two tests; Task 3: ten layouts green in the real Claude Code, and the same script red on the base commit. |
| Nothing is written to the transcript | Task 2: no new `$.ui.log` line in the unit tests. Task 3: `said()` is empty in every layout. The load line at session start existed before and stays. |
| A live check in iTerm2 and Ghostty with a wide window is added as pending | Task 4: items 58 and 59, `Result: pending`. A person has to run them. |

The "Do" lines: bytes are counted before drawing (`imagePlan` runs before any wasm call); the reserve is the worst-case charge plus 64 KiB, with the turn-by-turn test; the same state picks the same charts by the purity, same-boxes and countdown tests.

## Not proven by this plan

- How a real iTerm2 or Ghostty window draws the mix of pictures and cells (items 58 and 59).
- Whether v0.10.0 has the same bug. The ticket lists it as not checked; no task depends on it.
