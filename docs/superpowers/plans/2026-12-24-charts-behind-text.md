# Charts and Words of One Answer in One Tree: Implementation Plan (issue #108)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development to implement this plan task by task. Every task writes its failing tests first.

**Goal:** What the pane's charts show is always the answer the words beside them show, in the same round, with the engine and when polling.

**Architecture:** The pane stops swapping cells and pictures into a mounted tree (`$.ui.blit`). A new answer that moves the charts holds its redraw until the charts are drawn, a timer later, and then asks for one redraw that carries both.

**Tech stack:** TypeScript in `plugin/hooks/pane.tsx`; tests in Node, Rust and the pane harness. No change in `src/` or `crates/`, no generated file moves.

**Spec:** issue #108; rules for every ticket in #66.

## Global constraints

- Worktree branch `fluid-0.12.0`, base `6e39eebdc2c2e22b1dfcd0be73f91dd79521ae60`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call; the harness is the only way to run it, at most two panes at once. Never touch `~/.claude` or `~/.cctop`. Kill only processes you started; remove temporary folders you made.
- No local paths, session ids or email in commits. Commit subjects in prose, ending with the session's attribution lines.
- Long and timing checks under `caffeinate -s -i`.
- The plugin keeps running on Claude Code 2.1.332: nothing newer is used here.

## The cause (measured, not `State::minute_ms()`)

The ticket's first suspect is cleared: `cctop`'s answers are right. With the clock held 30 s after the last line, the engine's round and a fresh `query round` agree on every figure, spec and drawing after each of four appends (Task 1's Rust test passes on the base).

The pane loses the new drawings on the way to the screen. One append in a real pane on the base, seconds after the append:

| s | what |
|---|---|
| 0.228 | the answer is applied, `replaceModel` asks for a redraw |
| 0.231 | Claude Code calls the render hook |
| 0.241 | the hook returns a tree: new words, **old** charts (the refresh of the charts is a timer away) |
| 0.244 | `refreshCharts` has the new charts, finds every box `mounted`, and swaps them in with `$.ui.blit` |
| 0.248 | `blit` answers `{}` |

Claude Code mounts a tree at its next frame, after the hook returned (the d.ts says so of a blit too: "paints at its next frame"). When the blit lands before that frame, the tree's older cells are painted over it. The pane has noted the new picture as shown, so nothing draws it again until the next redraw. The swapped cells and the tree's cells are the only thing that differs; that the mount is what overwrites them is inferred from the order above and from the fix, since Claude Code's own source was not read.

"Until the next minute" was the next redraw: in an idle pane a clock step, or the 60 s visibility probe (`VISIBILITY_PROBE_MS`). The session first seen was an ended one, whose clock never steps; the probe put it right at 75 s.

Counted in real panes at 180 columns on Claude Code 2.1.357, fixture B growing, looked at 4 s (engine) and 13 s (polling) after each append:

| | base | with this plan's change |
|---|---|---|
| engine, 40 appends of 12 lines | 27 left the screen behind | 0 |
| polling, 18 appends of 24 lines | 14 | 0 |
| the new `append` check, 8 appends | 4 on the engine, 4 polling | 0 and 0 |
| kitty, one turn: pictures on the wire for 4 changed | 8 | 4 |

The last row is the same fault with pictures: the older tree went out as well. `docs/claude-code-panels.md` calls those Claude Code's own re-sends; Task 4 corrects it.

## Decisions

1. **No blit for charts.** A blit is safe only into a tree known to be mounted, and nothing tells the plugin when that is. A delay before the blit would guess. Unchanged cells cost no bytes, so a redraw costs no more on the wire than the swap did. The 1-cell probe keeps its blit.
2. **One redraw, not two.** Asking for a second redraw after the charts would also be right in the end, but would show new words beside old charts for up to 250 ms (`RENDER_MIN_MS`) at every answer. Holding the first one shows both at once and asks for fewer redraws than today.
3. **The words never wait for long.** The redraw is held only when the refresh is a 1 ms timer away. A view just opened, a new body or palette (the verb is read first) and a resize that settles draw their words at once, as today. A refresh that draws nothing (the engine's pictures are for another width) still asks for the held redraw.
4. A `cctop` without `--columns` makes the pane draw with the wasm. That pass (0.1 to 1.5 s) now comes before the words instead of around the same time; both run on the plugin's one thread, so it was never in parallel.
5. #80's motion will need swaps again. It can use them once a tree is known to be mounted; that is #80's to solve, and its ticket should say so.

A redraw that Claude Code or the 1 s busy tick asks for inside those few milliseconds can still draw new words beside old charts. The refresh then asks for its own redraw, so it lasts at most 250 ms, not a minute.

## Riskiest assumption, already tested

That a redraw always paints a Raster's new cells. The whole change was built in a scratch copy: typecheck and the strict validator clean, `npm test` 533 of 533, `append` green on both feeds (table above), `quiet` 0 bytes, `coach` green in three sizes, `pictures --preset kitty` green, `check --only growing` green in all six layouts, engine latency 166 to 383 ms.

## Files

| File | Change |
|---|---|
| `plugin/hooks/pane.tsx` | `let renderOwed: boolean`; `chartsChanged($, before): boolean`; `replaceModel` holds the redraw; `refreshCharts` always ends in it; `blitPicture`, `mounted` go; `picturesForRender` is a constant |
| `tests/pane/engine-pane.test.ts` | the append tests on both feeds, words without a drawing, two older tests |
| `tests/pane/overview-charts.test.ts`, `tests/pane/pictures.test.ts` | tests that expected blits |
| `tests/serve.rs` | the data side, held at one clock |
| `scripts/pane_e2e.py`, `Makefile`, `CLAUDE.md` | the check `append`, part of `make check-pane` |
| `docs/claude-code-panels.md` | what a blit right after a render does; the re-sends |

## Task 1: The answers agree (guard)

- [ ] Add the test. It **passes on the base**: it names what is not the cause and keeps it so. If it fails, the cause above is incomplete: stop.

```diff
--- a/tests/serve.rs
+++ b/tests/serve.rs
@@ -934,3 +934,76 @@
     assert!(r["answers"]["overview"]["charts"].is_array());
     assert!(!r["answers"]["overview"].to_string().contains("\"drawn\""));
 }
+
+/// #108: with the clock held 30 s after the last line, the only thing that
+/// can move a chart is what was read. Lines appended then move the words and
+/// the drawings of one round together, and both are what a fresh query draws.
+#[test]
+fn an_append_inside_a_minute_moves_the_charts_with_the_text() {
+    let home = Home::new("append-charts");
+    let (first, rest) = cut(300);
+    let file = home.0.join("grown.jsonl");
+    std::fs::write(&file, first).unwrap();
+    let session = path(&file);
+    let last = |lines: &[String]| {
+        lines
+            .iter()
+            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
+            .filter_map(|v| cctop::metrics::cost::parse_ts_ms(v["timestamp"].as_str()?))
+            .max()
+            .unwrap()
+    };
+    let now = (last(&rest[..240]) + 30_000).to_string();
+    let env: &[(&str, &str)] = &[("CCTOP_FAKE_NOW", &now)];
+    let queried = || {
+        let args = [
+            "round",
+            "--verbs",
+            "overview",
+            "--columns",
+            "122",
+            "--max-turns",
+            "20",
+        ];
+        let round = home.query_with(&args, &session, env);
+        round["answers"]["overview"].clone()
+    };
+    let page = |o: &Value| o["page"]["charts"].as_array().unwrap().clone();
+    let mut s = home.serve_with(&session, env);
+    s.hello();
+    want_drawn(&mut s, 122, Value::Null);
+    let r = s.round(60.0);
+    let (mut held, mut words) = (r["pictures"].clone(), r["answers"]["overview"].clone());
+    for step in 0..4 {
+        let before = (held.clone(), page(&words));
+        append(&file, &rest[step * 60..(step + 1) * 60].concat());
+        let r = s.round(10.0);
+        // One line carries both: no later one brings the charts.
+        let moved = r["pictures"].as_object().unwrap();
+        assert!(
+            moved.contains_key("page-cost"),
+            "step {step}: {:?}",
+            moved.keys()
+        );
+        for (key, d) in moved {
+            held[key] = d.clone();
+        }
+        words = r["answers"]["overview"].clone();
+        let fresh = page(&queried());
+        assert_eq!(fresh.len(), 4);
+        for (now, fresh) in page(&words).iter().zip(&fresh) {
+            let key = fresh["drawn"]["key"].as_str().unwrap();
+            assert_eq!(now["figure"], fresh["figure"], "step {step}: {key}");
+            assert_eq!(now["spec"], fresh["spec"], "step {step}: {key}");
+            assert_eq!(
+                held[key]["cells"], fresh["drawn"]["cells"],
+                "step {step}: {key}"
+            );
+        }
+        assert_ne!(
+            (held.clone(), page(&words)),
+            before,
+            "step {step} moved nothing"
+        );
+    }
+}
```

- [ ] `cargo test --test serve an_append_inside` → 1 passed (about 7 s).
- [ ] Commit: `Tests: an append inside a minute moves the charts with the text (#108)`.

## Task 2: One tree for words and charts

- [ ] **Tests first.** The new tests and the older ones that expected a blit.

`screenOf` in the first diff is a terminal that mounts a tree one frame after its hook returned and paints blits at once: the order measured above.

```diff
--- a/tests/pane/engine-pane.test.ts
+++ b/tests/pane/engine-pane.test.ts
@@ -466,7 +466,8 @@
   b.$.ui.press('coach-page-why');
   await settle();
   await b.render();
-  await b.advance(5000);
+  b.round({});
+  await b.advance(1);
   assert.equal(b.wants().at(-1)?.columns, null);
   // A snooze from the page asks for the page of this width.
   await go('coach');
@@ -519,7 +520,7 @@
   assert.equal(keys.length, images.length);
 });
 
-test('a round that changes one picture blits that one alone, and its frames are not drawn', async () => {
+test('a round that changes one picture draws that one alone, in one render, and not its frames', async () => {
   const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
   await b.open();
   b.hello(['cells', 'png']);
@@ -532,13 +533,19 @@
   const cost = drawn.get('page-cost')!;
   // Another drawing of the same size stands for a changed cost chart.
   const moved = { ...cost, cells: (await local()).cells({ ...bare.page.charts.find((c) => c.id === 'cost')!.spec, kind: 'pills' }, cost.cols, cost.rows)! };
+  await b.advance(300);
+  const asked = b.$.ui.invalidates['ui.render'] ?? 0;
   // #80's in-between frames ride along: the pane does not draw them yet.
   b.round({}, { pictures: { 'page-cost': { ...moved, frames: [cost.cells, moved.cells] } }, drawnFor: { columns: BODY, cell: null } });
   await b.advance(1);
   await b.advance(1);
-  assert.equal(b.$.ui.blits.length, 1, 'one blit: the final cells, no frame');
-  const blit = b.$.ui.blits[0] as { key: string; cells?: string };
-  assert.deepEqual([blit.key, blit.cells], ['page-cost', moved.cells]);
+  await b.advance(300);
+  assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render: the final cells, no frame');
+  assert.equal(b.$.ui.blits.length, 0);
+  for (const r of chartNodes(await b.render(), 'Raster')) {
+    const key = r.props?.key as string;
+    assert.equal(r.props?.cells, key === 'page-cost' ? moved.cells : drawn.get(key)?.cells, key);
+  }
   assert.equal(chartsRenderer()?.renders, 0);
 });
 
@@ -744,3 +751,113 @@
   for (let i = 0; i < 6; i++) await settle();
   assert.equal(paletteNow(b), 'light');
 });
+
+// -- #108: the words and the charts of one answer in one tree ----------------
+
+/** What the terminal shows: a tree is painted at the surface's next frame, after its hook returned; cells swapped in before that are painted over by it. */
+function screenOf(b: ReturnType<typeof chartsBoot>) {
+  let next: unknown = null;
+  let words: string[] = [];
+  let cells = new Map<string, unknown>();
+  const trees: { words: string; cost: unknown }[] = [];
+  b.$.ui.renderListeners.push(() => {
+    setTimeout(() => void b.render().then((tree) => (next = tree)), 0);
+  });
+  const blit = b.$.ui.blit;
+  b.$.ui.blit = async (args) => {
+    const { key, cells: swapped } = args as { key: string; cells?: string };
+    if (cells.has(key)) cells.set(key, swapped);
+    return blit(args);
+  };
+  return {
+    frame() {
+      if (next === null) return;
+      words = renderToText(next as RenderElement, BODY);
+      cells = new Map(chartNodes(next, 'Raster').map((r) => [r.props?.key as string, r.props?.cells]));
+      trees.push({ words: words.join('\n'), cost: cells.get('page-cost') });
+      next = null;
+    },
+    shows: (text: string) => words.some((l) => l.includes(text)),
+    cells: (key: string) => cells.get(key),
+    trees,
+  };
+}
+
+/** Fixture B's overview after one more dollar: another figure, and the cost chart drawn anew at the same box. */
+async function grown(): Promise<{ full: RawOverview; bare: RawOverview; cost: Drawn }> {
+  const cost = cols105().drawn.get('page-cost')!;
+  const spec = { ...cols105().bare.page.charts.find((c) => c.id === 'cost')!.spec, kind: 'pills' };
+  const moved: Drawn = { ...cost, cells: (await local()).cells(spec as never, cost.cols, cost.rows)! };
+  assert.notEqual(moved.cells, cost.cells);
+  const after = (o: RawOverview): RawOverview => JSON.parse(JSON.stringify(o).replaceAll('$18.75', '$19.75')) as RawOverview;
+  const { full, bare } = cols105();
+  const next = after(full);
+  next.page.charts.find((c) => c.id === 'cost')!.drawn = moved;
+  return { full: next, bare: after(bare), cost: moved };
+}
+
+for (const feed of ['engine', 'poll'] as const) {
+  test(`${feed}: an append's words and charts reach the screen in one tree`, async () => {
+    const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' }, feed === 'poll' ? { children: null } : {});
+    const s = screenOf(b);
+    await b.open();
+    const { bare, drawn } = cols105();
+    const drawnFor = { columns: BODY, cell: null, palette: 'dark', body: null };
+    if (feed === 'engine') {
+      b.hello(['cells', 'png']);
+      await b.advance(1);
+      b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor });
+    }
+    for (let i = 0; i < 3; i++) await b.advance(300);
+    s.frame();
+    assert.ok(s.shows('$18.75'), 'the page before');
+    assert.equal(s.cells('page-cost'), drawn.get('page-cost')!.cells);
+    const next = await grown();
+    const [asked, seen] = [b.$.ui.invalidates['ui.render'] ?? 0, s.trees.length];
+    if (feed === 'engine') {
+      b.round({ overview: next.bare }, { pictures: { 'page-cost': next.cost }, drawnFor });
+      for (let i = 0; i < 8; i++) await settle();
+    } else {
+      b.$.process.script[`cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns ${BODY} --palette dark`] = ok(JSON.stringify(next.full));
+      const reads = () => b.$.process.calls.filter((a) => a[2] === 'overview').length;
+      const before = reads();
+      for (let i = 0; i < 110 && reads() === before; i++) await b.advance(100);
+      assert.ok(reads() > before, 'the idle poll');
+      for (let i = 0; i < 8; i++) await b.advance(0);
+    }
+    // The refresh of the charts, then the surface's frame.
+    await b.advance(1);
+    s.frame();
+    await b.advance(300);
+    s.frame();
+    assert.ok(s.shows('$19.75'), 'the new words');
+    assert.equal(s.cells('page-cost'), next.cost.cells, 'and the new chart beside them');
+    for (const t of s.trees.slice(seen)) assert.equal(t.cost === next.cost.cells, t.words.includes('$19.75'), 'no tree of new words beside an old chart');
+    if (feed === 'engine') assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render for the answer');
+    assert.equal(b.$.ui.blits.length, 0, 'nothing is swapped into a tree that may not be mounted');
+    // The same answer again: nothing is asked for, nothing drawn.
+    const quiet = b.$.ui.invalidates['ui.render'] ?? 0;
+    if (feed === 'engine') b.round({}, { pictures: {}, drawnFor });
+    await b.advance(11_000);
+    assert.equal(b.$.ui.invalidates['ui.render'] ?? 0, quiet, 'idle');
+  });
+}
+
+test('words do not wait for a drawing that has not come', async () => {
+  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
+  await b.open();
+  b.hello(['cells', 'png']);
+  await b.advance(1);
+  const { bare, drawn } = cols105();
+  b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null, palette: 'dark', body: null } });
+  for (let i = 0; i < 3; i++) await b.advance(300);
+  const asked = b.$.ui.invalidates['ui.render'] ?? 0;
+  // The answer is new, its drawings are still for another width.
+  b.round({ overview: (await grown()).bare }, { pictures: {}, drawnFor: { columns: BODY - 1, cell: null, palette: 'dark', body: null } });
+  await b.advance(1);
+  await b.advance(1);
+  await b.advance(300);
+  assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1);
+  assert.ok(renderToText(await b.render(), BODY).some((l) => l.includes('$19.75')));
+  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
+});
```

```diff
--- a/tests/pane/overview-charts.test.ts
+++ b/tests/pane/overview-charts.test.ts
@@ -546,7 +546,7 @@
 
 const overviewQueries = ($: FakeEngine) => $.process.calls.filter((argv) => argv[2] === 'overview');
 
-test('the pane draws only the charts whose spec changed, off the render hook, and swaps them with $.ui.blit', async () => {
+test('the pane draws only the charts whose spec changed, off the render hook, in one render of words and charts', async () => {
   const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' }, 122, 'tools');
   await advance(1);
   assert.equal(overviewQueries($).length, 0, 'the overview is not read while its charts are not shown');
@@ -560,7 +560,7 @@
   assert.deepEqual(overviewQueries($).at(-1), OVERVIEW_ARGV(122).split(' '));
   const jobs = pictureJobs(B(), 122);
   assert.equal(wasm.renders, jobs.length, 'one wasm call per picture');
-  assert.equal($.ui.blits.length, 0, 'nothing mounted yet: a redraw, not a blit');
+  assert.equal($.ui.blits.length, 0, 'a redraw, not a blit');
   const tree = await render();
   for (const j of jobs) assert.equal(pictureOf(tree, j.key)?.type, 'Raster', j.key);
   await render();
@@ -572,18 +572,21 @@
   assert.ok(overviewQueries($).length > queried, 'the idle tick read the overview again');
   assert.equal(wasm.renders, jobs.length);
   assert.equal($.ui.blits.length, 0);
-  // One spec moves: one wasm call, one blit of that Raster at its mounted size.
+  // One spec moves: one wasm call, and one render that carries that Raster anew.
   const moved = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: { id: string; spec: { series: { points: { y: number }[] }[] } }[] };
   moved.charts.find((c) => c.id === 'cost_per_turn')!.spec.series[0]!.points[5]!.y = 3.5;
   $.process.script[OVERVIEW_ARGV(122)] = ok(JSON.stringify(moved));
+  const asked = $.ui.invalidates['ui.render'] ?? 0;
   await advance(10_000);
   await advance(1);
   assert.equal(wasm.renders, jobs.length + 1);
-  assert.equal($.ui.blits.length, 1);
-  const blit = $.ui.blits[0] as { requestId: string; key: string; cells?: string; columns?: number; rows?: number };
-  const cost = jobs.find((j) => j.key === chartKey('cost_per_turn'))!;
-  assert.deepEqual([blit.requestId, blit.key, blit.columns, blit.rows], ['cctop', cost.key, cost.cols, cost.rows]);
-  assert.equal(typeof blit.cells, 'string');
+  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1);
+  assert.equal($.ui.blits.length, 0);
+  const after = await render();
+  for (const j of jobs) {
+    const [was, now] = [pictureOf(tree, j.key)?.props?.cells, pictureOf(after, j.key)?.props?.cells];
+    assert.equal(now !== was, j.key === chartKey('cost_per_turn'), j.key);
+  }
   assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
 });
 
@@ -678,13 +681,16 @@
   assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
 });
 
-test('an update with the same boxes keeps every chart what it was, and swaps it in place', async () => {
+test('an update with the same boxes keeps every chart what it was, and draws the changed ones anew', async () => {
   const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' }, CROWDED, 'overview', crowded());
   await advance(1);
   await advance(1);
   const kinds = (tree: RenderElement): [string, string][] =>
     [...all(tree, 'Image'), ...all(tree, 'Raster')].map((n): [string, string] => [String(n.props?.key), n.type]).sort();
-  const first = kinds(await render());
+  const sources = (tree: RenderElement): Map<string, string> =>
+    new Map([...all(tree, 'Image'), ...all(tree, 'Raster')].map((n) => [String(n.props?.key), JSON.stringify(n.props?.source ?? n.props?.cells)]));
+  let shown = await render();
+  const first = kinds(shown);
   assert.deepEqual(new Set(first.map(([, kind]) => kind)), new Set(['Image', 'Raster']), 'some of each');
   await advance(200); // the probe
   for (let i = 1; i <= 5; i++) {
@@ -692,16 +698,13 @@
     // A move the charts show: a picture drawn the same as the shown one is not sent (#74).
     for (const id of ['cost_per_turn', 'spend']) moved.charts.find((c) => c.id === id)!.spec.series[0]!.points.at(-1)!.y *= i % 2 === 1 ? 3 : 0.3;
     $.process.script[OVERVIEW_ARGV(CROWDED)] = ok(JSON.stringify(moved));
-    const blits = $.ui.blits.length;
     await advance(10_000);
     await advance(1);
-    const swapped = $.ui.blits.slice(blits) as { key: string; source?: unknown; cells?: unknown }[];
-    assert.deepEqual(
-      swapped.map((b) => [b.key, b.source === undefined ? 'Raster' : 'Image']).sort(),
-      first.filter(([key]) => key === chartKey('cost_per_turn') || key === chartKey('spend')),
-      `update ${i}: both charts swapped in place, in the kind they had`,
-    );
-    assert.deepEqual(kinds(await render()), first, `update ${i}`);
+    const next = await render();
+    const [was, now] = [sources(shown), sources(next)];
+    assert.deepEqual([...now.keys()].filter((k) => now.get(k) !== was.get(k)).sort(), [chartKey('cost_per_turn'), chartKey('spend')], `update ${i}: both charts anew, no other`);
+    assert.deepEqual(kinds(next), first, `update ${i}`);
+    shown = next;
   }
 });
 
```

```diff
--- a/tests/pane/pictures.test.ts
+++ b/tests/pane/pictures.test.ts
@@ -209,18 +209,18 @@
   for (const [key, n] of counts) assert.equal(n, 1, key);
 });
 
-test('a blit-only change: the next tree carries exactly what was blitted', async () => {
+test('a change of values alone is one render with the changed pictures, and no blit', async () => {
   const { $, advance, render } = await bootPane();
-  await render();
-  const blits = $.ui.blits.length;
+  const step = sends($, render);
+  await step();
+  await advance(400);
+  const [blits, asked] = [$.ui.blits.length, $.ui.invalidates['ui.render'] ?? 0];
   await answer($, advance, nudged(2));
-  const sent = $.ui.blits.slice(blits) as { key: string; source?: { png: string } }[];
-  assert.ok(sent.length > 0, 'the moved charts were blitted');
-  const tree = await render();
-  for (const b of sent) {
-    const n = all(tree, 'Image').find((x) => x.props?.key === b.key);
-    assert.equal((n?.props?.source as { png: string } | undefined)?.png, b.source?.png, b.key);
-  }
+  await advance(300);
+  assert.equal($.ui.blits.length, blits);
+  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1);
+  const { counts } = await step();
+  assert.deepEqual([...counts].sort(), [['chart-cost_per_turn', 1], ['chart-spend', 1]]);
 });
 
 test('a spec that moves but draws the same picture sends nothing', async () => {
@@ -371,8 +371,7 @@
   await advance(300);
   const want = new Set([...moved(B(), 122, 99).map((j) => j.key), 'chart-spend', 'chart-cost_per_turn']);
   assert.equal(wasm.renders, renders + want.size, 'one pass, with the answer');
-  // The answer's text asks for one render as any data change does; the pictures for one more.
-  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 2, 'the answer and one picture pass');
+  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render: the answer and its pictures');
 });
 
 test('a render at the same width starts no settle', async () => {
@@ -417,7 +416,7 @@
 
 test('CCTOP_PANE_TRACE=1 logs every send once, with its size and hash', async () => {
   const { $, advance, render } = await bootPane({ env: { CCTOP_PANE_TRACE: '1' } });
-  // What each key carried, by blit or by tree; the sends this test expects.
+  // What each key carried; the sends this test expects.
   const carried = new Map<string, string>();
   const want: { how: string; key: string; data: string }[] = [];
   const takeTree = (tree: RenderElement | undefined) => {
@@ -430,15 +429,10 @@
   };
   takeTree(await render());
   await advance(400);
-  const blits = $.ui.blits.length;
+  const first = want.length;
   await answer($, advance, nudged(2));
-  for (const b of $.ui.blits.slice(blits) as { key: string; source?: { png: string }; cells?: string }[]) {
-    const data = b.source?.png ?? String(b.cells);
-    want.push({ how: 'blit', key: b.key, data });
-    carried.set(b.key, data);
-  }
-  assert.ok($.ui.blits.length > blits, 'the change was blitted');
   takeTree(await render());
+  assert.equal(want.length, first + 2, 'the two changed pictures');
   await advance(1);
   const lines = $.ui.logs.filter((l) => l.startsWith('cctop: send'));
   for (const l of lines) assert.match(l, TRACE);
@@ -452,18 +446,17 @@
   assert.deepEqual(
     got.map((g) => line(g.how, g.key, g.bytes, g.hash)).sort(),
     expected.sort(),
-    'one line per send, with its size and hash: the tree once, then each blit; the tree after the blits carries nothing new',
+    'one line per send, with its size and hash: every picture once, then the changed ones',
   );
 });
 
-test('CCTOP_PANE_TRACE=1 with cells: a cell blit is no picture, nothing is traced', async () => {
+test('CCTOP_PANE_TRACE=1 with cells: cells are no picture, nothing is traced', async () => {
   const { $, advance, render } = await bootPane({ env: { CCTOP_PANE_CHARTS: 'cells', CCTOP_PANE_TRACE: '1' } });
-  await render();
-  const blits = $.ui.blits.length;
+  const cells = (tree: RenderElement | undefined) => all(tree, 'Raster').map((n) => n.props?.cells);
+  const before = cells(await render());
   await answer($, advance, nudged(2));
-  await render();
+  assert.notEqual(JSON.stringify(cells(await render())), JSON.stringify(before), 'the change went out as cells');
   await advance(1);
-  assert.ok($.ui.blits.length > blits, 'the change went out as cell blits');
   assert.deepEqual($.ui.logs.filter((l) => l.startsWith('cctop: send')), []);
 });
 
```

- [ ] `npm test` on the base code. Red, and only these:
  - `engine: an append's words and charts reach the screen in one tree` ("and the new chart beside them")
  - `poll: …` the same
  - `a round that changes one picture draws that one alone, in one render, and not its frames`
  - `the pane draws only the charts whose spec changed, off the render hook, in one render of words and charts`
  - `a change of values alone is one render with the changed pictures, and no blit`
  - `a resize that changes the turns that fit draws once, with the new answer`
  - `CCTOP_PANE_TRACE=1 logs every send once, with its size and hash`

  `words do not wait for a drawing that has not come` is green on the base; it guards decision 3. Prove it once: put `renderOwed = false;` before the early `return` after `poller?.reschedule()` in `refreshCharts` and it must fail.
- [ ] **Then the change:**

```diff
--- a/plugin/hooks/pane.tsx
+++ b/plugin/hooks/pane.tsx
@@ -135,12 +135,10 @@
 let chartRenderer: ChartRenderer | null = null;
 // The overview's pictures (US-007), rendered off the render hook: by key, the
 // picture and the text it was drawn from (pictureKey), so only a changed chart is
-// drawn again. `mounted` is what the last render drew under each key (a
-// blit needs the same kind and size mounted), `chartsTimer` the pending
+// drawn again. `chartsTimer` is the pending
 // refresh, `chartsBusy`/`chartsAgain` one refresh at a time with one more
 // after it, `probeTimer` the probe blit waiting for the probe's Image to mount.
 let pictures = new Map<string, { key: string; picture: Picture }>();
-let mounted = new Map<string, Picture>();
 let chartsTimer: Timer | null = null;
 let chartsBusy = false;
 let chartsAgain = false;
@@ -152,6 +150,9 @@
 // read again with the next refresh: they came into view, or the turns that fit
 // the width changed.
 let chartsQuery = false;
+// A redraw a model change asked for that waits for the refresh of its charts:
+// words and charts of one answer go to the screen in one tree (#108).
+let renderOwed = false;
 // Probe blits sent this session that came back saying nothing of the terminal.
 let probeTries = 0;
 // Whether the last tree drew the probe's own 1-cell Image (PROBE_KEY).
@@ -426,14 +427,18 @@
   model = next;
   // Only a change the pane draws asks for a render (#73): a tick's time, a
   // usage read with the same figures or a toast's key change nothing on screen.
-  if ((model.open || model.actOpen) && needsRender(before, model)) requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
+  // One that moves the charts too waits for them (#108): the refresh asks for it.
+  const isRefreshing = chartsChanged($, before);
+  if ((model.open || model.actOpen) && needsRender(before, model)) {
+    if (isRefreshing) renderOwed = true;
+    else requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
+  }
   // A new turn too, while the pane is open: a fire held back by the
   // one-toast-per-turn rule is toasted then, now that an unchanged answer is
   // not applied again (#73). A closed pane's last answer raises nothing.
   if (model.query.coach !== before.query.coach || (model.open && model.turn.number !== before.turn.number)) coachChanged($);
   if (model.query.coach !== before.query.coach || model.query.summary !== before.query.summary) placeNotes($, model.query.coach !== before.query.coach, model.query.summary !== before.query.summary);
   if (model.queryAt !== before.queryAt) checkFilled($);
-  chartsChanged($, before);
   if (model.sessionId !== before.sessionId) {
     agentsAsked.clear();
     placedRows.clear();
@@ -513,9 +518,10 @@
 // they just came into view (their verb is read at once, not at the next tick), or their object or what the
 // pane knows of picture-or-cells, or the palette, moved while it is shown (the pictures are
 // drawn again, off the render hook; a new width is noteRender's).
-function chartsChanged($: EngineInterface, before: Model): void {
+// Answers whether that drawing comes at once: not after a read of its verb or a resize.
+function chartsChanged($: EngineInterface, before: Model): boolean {
   const screen = screenOf(model);
-  if (screen === null) return;
+  if (screen === null) return false;
   const opened = screenOf(before) !== screen;
   const recoloured = model.palette !== before.palette;
   // Polled, the overview's cells come drawn in the palette: read again for another one.
@@ -523,7 +529,10 @@
   const turned = screen === 'overview' && model.body !== before.body;
   if (opened || recoloured || turned) chartsQuery = true;
   // The engine's pictures (#77) are a change too, as is the engine starting or stopping to draw.
-  if (opened || recoloured || turned || model.query[screen] !== before.query[screen] || model.charts !== before.charts || model.drawn !== before.drawn || model.engineDraws !== before.engineDraws) scheduleCharts($);
+  const isMoved = opened || recoloured || turned || model.query[screen] !== before.query[screen] || model.charts !== before.charts || model.drawn !== before.drawn || model.engineDraws !== before.engineDraws;
+  if (!isMoved) return false;
+  scheduleCharts($);
+  return !chartsQuery && resizeTimer === null;
 }
 
 // (Re)arms the resize settle: the refresh waits until the width has held
@@ -558,11 +567,11 @@
 }
 
 // Draws the overview's pictures that changed (spec §5.4): one wasm call per
-// picture whose spec, size, mode, palette or cell moved since it was last drawn. When
-// every changed picture is mounted at the same kind and size, each is
-// swapped in place with `$.ui.blit`; anything else (a first draw, a new
-// size, a refused blit) asks for one redraw, which carries every changed
-// picture, none of them blitted. Pictures no longer drawn are dropped. `imagePlan` keeps the tree
+// picture whose spec, size, mode, palette or cell moved since it was last drawn, then
+// one redraw that carries them all with the words of the same answer. Never `$.ui.blit`:
+// the surface mounts a tree at its next frame, after the hook returned, so cells swapped
+// in meanwhile are painted over by the older ones of that tree and stay so until the
+// next redraw (#108). Pictures no longer drawn are dropped. `imagePlan` keeps the tree
 // under what Claude Code takes: the charts past it are cells. Every picture is
 // set before the next `await` after the cell's pixels are read, so a render never mixes two plans.
 async function refreshCharts($: EngineInterface): Promise<void> {
@@ -613,7 +622,6 @@
     const keys = new Set(jobs.map((j) => j.key));
     for (const key of [...pictures.keys()]) if (!keys.has(key)) pictures.delete(key);
     let redraw = false;
-    const changed: { key: string; picture: Picture }[] = [];
     // The query's cells are drawn only until the wasm is there: its arrival is a change too.
     const fallback = chartRenderer === null ? 'query' : 'wasm';
     const began = traceOn ? Date.now() : 0;
@@ -638,32 +646,21 @@
       // A spec that moved below a pixel, or in what is not drawn: the same
       // picture, already where it goes. Nothing is sent.
       if (was !== undefined && samePicture(was, picture)) continue;
-      const shown = mounted.get(job.key);
-      if (shown === undefined || shown.kind !== picture.kind || shown.cols !== picture.cols || shown.rows !== picture.rows) redraw = true;
-      changed.push({ key: job.key, picture });
+      redraw = true;
     }
     // Counts and time only, never chart data.
     if (traceOn) $.ui.log(`cctop: charts pass wasm=${count.wasm} native=${count.native} query=${count.query} ${Date.now() - began}ms`, { to: 'debug' });
-    // One send per picture per change (#74): when one of them needs the
-    // redraw, that one render carries them all and nothing is blitted, which
-    // would send a picture twice. Otherwise each is swapped in place.
-    if (!redraw) {
-      await Promise.all(
-        changed.map(({ key, picture }) =>
-          blitPicture($, key, picture).then((ok) => {
-            if (ok) mounted.set(key, picture);
-            else redraw = true;
-          }),
-        ),
-      );
-    }
-    if (redraw && model.open) await requestRender($);
+    if (redraw) renderOwed = true;
   } finally {
     chartsBusy = false;
     if (chartsAgain) {
       chartsAgain = false;
       scheduleCharts($);
     }
+    if (renderOwed) {
+      renderOwed = false;
+      if (model.open || model.actOpen) await requestRender($);
+    }
   }
 }
 
@@ -700,37 +697,10 @@
   resizeTimer = null;
   probeTimer?.cancel();
   probeTimer = null;
-}
-
-// Swaps one mounted picture: an Image's source or a Raster's cells, at the
-// size it is mounted. True when the surface took it.
-function blitPicture($: EngineInterface, key: string, picture: Picture): Promise<boolean> {
-  const args =
-    picture.kind === 'image'
-      ? { requestId: PANE_ID, key, source: { png: picture.png }, columns: picture.cols, rows: picture.rows }
-      : { requestId: PANE_ID, key, cells: picture.cells, columns: picture.cols, rows: picture.rows };
-  // Cells are text, not a picture: only a PNG is traced.
-  if (picture.kind === 'image') traceSend($, 'blit', key, picture.png);
-  return $.ui.blit(args).then(
-    (answer) => answer.deny === undefined,
-    (err: unknown) => {
-      $.ui.log(`cctop: chart blit failed: ${String(err)}`);
-      return false;
-    },
-  );
 }
 
-// The pictures a render may draw, each one it draws noted as mounted.
-function picturesForRender(): Pictures {
-  mounted = new Map();
-  return {
-    get: (key) => {
-      const p = pictures.get(key)?.picture;
-      if (p !== undefined) mounted.set(key, p);
-      return p;
-    },
-  };
-}
+// The pictures a render draws.
+const picturesForRender: Pictures = { get: (key) => pictures.get(key)?.picture };
 
 // Whether the pane still asks the terminal (inside tmux only, #74): its
 // 1-cell probe Image is drawn at the bottom of the docked pane while the
@@ -1810,7 +1780,7 @@
     );
   }
   // Raster and Image are the terminal's: elsewhere body 1 draws blank boxes.
-  const charts = e.surface === 'terminal' ? { el: $.ui.resolve(e), pictures: picturesForRender() } : undefined;
+  const charts = e.surface === 'terminal' ? { el: $.ui.resolve(e), pictures: picturesForRender } : undefined;
   probeMounted = charts !== undefined && probeShown();
   const bar = viewBar($, el, columns);
   const screenRows = e.viewport?.rows;
@@ -1964,7 +1934,7 @@
   standing.clear();
   standingTaken = { coach: false, summary: false };
   pictures = new Map();
-  mounted = new Map();
+  renderOwed = false;
   chartsBusy = false;
   chartsAgain = false;
   stopChartTimers();
```

- [ ] `npm run typecheck && npm test` → 0 failed (533 tests); `claude plugin validate --strict ./plugin` passes.
- [ ] Commit: `Pane: an answer's charts and words go to the screen in one redraw (#108)`.

In `the coach asks for its own charts, …` the old `advance(5000)` passed only because the fake terminal then counted as hidden, which sent a want. The new line lets the engine speak once, after which the pane sends its want, as it does in use.

## Task 3: The check in the real pane

- [ ] Add `append` to the harness:

```diff
--- a/scripts/pane_e2e.py
+++ b/scripts/pane_e2e.py
@@ -794,10 +794,11 @@
     return "--body" in out
 
 
-def cells_as_queried(pane, binary, detail=None):
+def cells_as_queried(pane, binary, detail=None, tries=5):
     """The page's four charts on screen (with `detail`, the charts behind that
     body) against what `cctop query overview` draws for the pane's width: the
-    same characters, row for row. Before #79 the context chart and its bar."""
+    same characters, row for row. Before #79 the context chart and its bar.
+    Looked at up to `tries` times, 2 s apart: once where late is wrong."""
     body = (pane.marker() or {}).get("bodyColumns")
     # What the engine was asked, or each query while polling.
     turns = re.findall(r'"maxTurns":(\d+)', pane.serve_in()) or re.findall(r"--max-turns (\d+)", pane.calls())
@@ -809,7 +810,9 @@
     argv = [str(binary), "query", "overview", "--session", str(pane.session), "--max-turns", turns[-1], "--columns", str(body)]
     argv += ["--body", detail] if detail else []
     missing = []
-    for _ in range(5):
+    for look in range(tries):
+        if look:
+            time.sleep(2)
         overview = json.loads(subprocess.run(argv, capture_output=True, text=True, timeout=60, env=env).stdout)
         context = overview["charts"][0]
         if detail:
@@ -825,10 +828,65 @@
             return [f"`cctop query` draws no chart for the body {detail}: nothing to compare"]
         screen = pane.body().split("\n")
         missing = [row for row in rows if row.strip() and not any(row in line for line in screen)]
-        if not missing:
+        # The words of the same answer: each chart's figure stands in its title row.
+        words = [] if detail else [c["figure"] for c in (overview.get("page") or {}).get("charts", [])]
+        absent = [f for f in words if not any(f in line for line in screen)]
+        if not missing and not absent:
             return []
-        time.sleep(2)
+    if absent:
+        return [f"the figure {absent[0]!r} is not on screen"]
     return [f"{len(missing)} of {len(rows)} rows of the charts are not what `cctop query --columns {body}` draws, first: {missing[0]!r}"]
+
+
+def check_append(tree, binary, feed, steps=8, idle=130):
+    """Charts and words of one answer (#108). Fixture B grows by 24 lines
+    `steps` times in a pane on `feed`; as an ended session its clock stands,
+    so no step redraws a chart that stayed behind. After each append, once the
+    round that reads it is due, the charts and their figures are the ones
+    `cctop query` answers, at the first look. Then a live, idle session: in
+    `idle` seconds the charts are drawn at most once a minute (#72)."""
+    problems, said = [], []
+    env = {"CCTOP_PANE_CHARTS": "cells", "CCTOP_PANE_TRACE": "1", **({"CCTOP_PANE_ENGINE": "off"} if feed == "poll" else {})}
+    source = (Path(tree) / "fixtures/session-b.jsonl").read_text().splitlines(keepends=True)
+    kind = lambda pane: ((pane.marker() or {}).get("feed") or {}).get("kind")
+    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as first:
+        first.writelines(source[:300])
+        first.flush()
+        with Pane(tree, binary, 180, 50, first.name, env) as pane:
+            pane.click("Overview")
+            pane.wait(lambda _: "1: Context" in pane.body(), 30)
+            pane._settle()
+            if kind(pane) != feed:
+                problems.append(f"the marker's feed is {kind(pane)}, expected {feed}")
+            behind = []
+            for step in range(steps):
+                with pane.session.open("a") as f:
+                    f.writelines(source[300 + step * 24:324 + step * 24])
+                time.sleep(4 if feed == "engine" else IDLE_POLL_S + 3)
+                wrong = cells_as_queried(pane, binary, tries=1)
+                behind += [f"append {step + 1}: {x}" for x in wrong]
+            drew = len([p for p in charts_passes(pane._log()) if sum(p[:3]) > 0])
+            if drew <= steps // 2:
+                problems.append(f"only {drew} passes drew a chart: the check proves nothing")
+            said.append(f"{len(behind)} of {steps} appends left the screen behind the answer")
+            problems += behind[:3]
+            broken = pane.broken()
+    with Pane(tree, binary, 180, 50, Path(tree) / "fixtures/session-a.jsonl", env, live=True) as pane:
+        pane.click("Overview")
+        pane.wait(lambda _: "1: Context" in pane.body(), 30)
+        pane._settle()
+        time.sleep(5)
+        drawn = lambda: len([p for p in charts_passes(pane._log()) if sum(p[:3]) > 0])
+        before = drawn()
+        time.sleep(idle)
+        passed = drawn() - before
+        said.append(f"idle and live for {idle} s: {passed} passes drew a chart")
+        if passed > idle // 60 + 1:
+            problems.append(f"{passed} passes drew a chart in {idle} s of an idle session: at most one a minute")
+        broken += pane.broken()
+    if broken:
+        problems.append(f"{len(broken)} broken lines in the debug log, first: {broken[0][25:260]}")
+    return "; ".join(said), problems
 
 
 def charts_drawn_by(binary, charts, feed, mode, passes):
@@ -1799,7 +1857,7 @@
 
 def main():
     p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
-    p.add_argument("what", choices=["check", "shot", "autocompact", "steady", "quiet", "hidden", "pictures", "theme", "coach", "files", "engine", "memory", "redraw"])
+    p.add_argument("what", choices=["check", "shot", "autocompact", "steady", "quiet", "hidden", "pictures", "theme", "coach", "files", "append", "engine", "memory", "redraw"])
     p.add_argument("out", nargs="?", default="pane-e2e")
     p.add_argument("--tree", default=Path(__file__).resolve().parent.parent)
     p.add_argument("--bin")
@@ -1842,6 +1900,14 @@
         for line in across:
             print(f"       across a minute {line}")
         sys.exit(1 if problems else 0)
+    if a.what == "append":
+        # One pane at a time.
+        failed = False
+        for feed in [a.feed] if a.feed else ["engine", "poll"]:
+            said, problems = check_append(a.tree, binary, feed)
+            failed |= bool(problems)
+            print(f"{'FAIL' if problems else 'ok  '} append, {feed}: {said}" + "".join(f"\n       {x}" for x in problems), flush=True)
+        sys.exit(1 if failed else 0)
     if a.what == "redraw":
         said, problems = check_redraw(a.tree, binary, a.charts, a.feed, a.n)
         print(f"{'FAIL' if problems else 'ok  '} {said}" + "".join(f"\n       {x}" for x in problems))
```

- [ ] In its docstring, after the `files` line: `scripts/pane_e2e.py append                      # a growing session: charts and figures are the answer's after each append, engine and polling; idle, no chart more than once a minute`
- [ ] `Makefile`, last line of `check-pane`: `python3 scripts/pane_e2e.py append`. `CLAUDE.md`, the `make check-pane` line: add "`… append` checks that charts and words are of one answer while a session grows".
- [ ] Prove it finds the fault: with a release build, run it against a checkout of the base (`git worktree add --detach <scratch dir> 6e39eeb`, removed afterwards) with `--tree <scratch dir> --bin <this tree's release binary>`. Expected: `FAIL` on both feeds, some of 8 appends behind (4 and 4 when tried). Then on this tree: `ok`, 0 of 8 on both feeds, and at most 3 drawing passes in 130 idle seconds (0 when tried).
- [ ] Commit: `Harness: a growing session's charts are the ones its words come with (#108)`.

It compares at the first look (`tries=1`), and the session it grows is an ended one: its clock stands, so no minute step can hide a chart that stayed behind. The 60 s probe can hide at most one of the eight.

## Task 4: Docs

- [ ] `docs/claude-code-panels.md`, in the section of the picture measurements: a blit that follows a render hook by a few milliseconds answers `{}` and is lost, because the tree is mounted after it; so the pane draws charts in the tree and blits only the probe. Correct the bullet "Claude Code re-sends unchanged pictures when a render moves them": of the re-sends after an appended turn, those that went away with this change (kitty: 8 on the wire became 4) were the pane's own older tree. Measure `pictures --preset iterm` before and after and write only what it says. The bullet on resizes stays.
- [ ] Commit: `Docs: a blit right after a render is lost (#108)`.

## Final checks

One after the other, under `caffeinate -s -i`:

- [ ] `cargo build --release && make check && npm run typecheck && npm test && claude plugin validate --strict ./plugin`
- [ ] `python3 scripts/pane_e2e.py append`
- [ ] `python3 scripts/pane_e2e.py check`, `coach`, `files`
- [ ] `python3 scripts/pane_e2e.py quiet` (default 80 s: a longer run counts two probes and fails on the base too), `steady`, `engine`
- [ ] `python3 scripts/pane_e2e.py pictures --preset kitty`: ok; one turn puts as many pictures on the wire as the plugin sent
- [ ] `git status --short` shows no new file; the temporary worktree and folders are gone

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| The cause is named here | "The cause" above. Posting it to the ticket is not part of this work (nothing may be posted); this text is ready for it: *The pane drew the new words with a redraw and swapped the new charts in with `$.ui.blit` a few milliseconds later. Claude Code mounts a redraw's tree one frame after the hook returns, so the tree's old charts were painted over the new ones and stayed until the next redraw: a clock step or the 60 s probe. `State::minute_ms()` was not involved; the answers were right.* |
| A test appends lines within one minute and finds charts and text in agreement in the same round, engine and polling | `an_append_inside_a_minute_moves_the_charts_with_the_text` (the answers), `engine: …` and `poll: an append's words and charts reach the screen in one tree` (the pane; red on the base), `pane_e2e.py append` (the real pane, both feeds; red on the base) |
| An idle session still draws no chart more than once a minute | `append`'s second half (live and idle for 130 s, drawing passes counted, at most one a minute), the last assertion of the two new pane tests (no redraw without a new answer), `quiet` and `tests/clock_steps.rs` unchanged and green |

No step needs a person at a real terminal, so `docs/verification/pane.md` gets no new item.

## Not proven

- Claude Code 2.1.332 in a real pane, Linux and CI. The change uses less of the contract than before, so an older version loses nothing.
- iTerm2 and kitty themselves; the harness attaches a stand-in.
