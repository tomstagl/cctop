import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { RenderElement } from 'claude-code';
import { BODY, MARKER, chartNodes, chartsBoot, cols105, local, ok, settle, type RawOverview } from './charts-boot';
import type { Drawn, Palette } from '../../plugin/hooks/charts';
import { MOTION_AFTER_MS, MOTION_STEPS, MOTION_STEP_MS } from '../../plugin/hooks/motion';
import { renderToText } from './render';

// The burst of blits after a change (#80), over a scripted engine: the words
// of the new answer come at once, the charts that changed go through the
// engine's frames, and an ordinary redraw brings the exact final cells
// whatever happened to the frames.

type Move = { turn?: number; cost?: number; context?: number };
type Answer = { bare: RawOverview; pictures: Record<string, Drawn>; cells: Record<string, string> };

/** Fixture B's page with its last turn at other values, and the engine's drawings of both charts with their frames from `before`. */
async function moved(words: string, to: Move, before?: Move, palette: Palette = 'dark'): Promise<Answer> {
  const r = await local();
  const bare = JSON.parse(JSON.stringify(cols105().bare).replaceAll('$18.75', words)) as RawOverview;
  const pictures: Record<string, Drawn> = {};
  for (const id of ['cost', 'context'] as const) {
    const chart = bare.page.charts.find((c) => c.id === id)!;
    const last = chart.spec.series[0]!.points.at(-1)!;
    const [from, value] = [before?.[id] ?? last.y, to[id] ?? last.y];
    const at = (y: number): string => {
      last.y = y;
      return r.cells(chart.spec, box.cols, box.rows, palette)!;
    };
    const box = cols105().drawn.get(`page-${id}`)!;
    const frames = Array.from({ length: MOTION_STEPS - 1 }, (_, i) => at(from + ((value - from) * (i + 1)) / MOTION_STEPS));
    pictures[`page-${id}`] = { key: `page-${id}`, cols: box.cols, rows: box.rows, palette, cells: at(value), frames };
  }
  return { bare, pictures, cells: Object.fromEntries(Object.values(pictures).map((p) => [p.key, p.cells!])) };
}
const FIRST: Move = { cost: 9, context: 700_000 };
const SECOND: Move = { cost: 2, context: 200_000 };

const drawnFor = { columns: BODY, cell: null, palette: 'dark', body: null };
const ENV = { TERM_PROGRAM: 'Apple_Terminal', CCTOP_PANE_MOTION: 'on' };

/** The pane on the Overview with fixture B drawn, and everything that leaves it from here on. */
async function boot(env: Record<string, string> = ENV, children?: null) {
  const b = chartsBoot(env, children === null ? { children: null } : {});
  let ms = 0;
  const seen: { at: number; what: 'redraw' | 'blit'; key?: string; cells?: string }[] = [];
  const trees: { at: number; text: string; cells: Map<string, unknown> }[] = [];
  b.$.ui.renderListeners.push(() => void seen.push({ at: ms, what: 'redraw' }));
  const blit = b.$.ui.blit;
  b.$.ui.blit = async (args) => {
    const { key, cells } = args as { key: string; cells: string };
    seen.push({ at: ms, what: 'blit', key, cells });
    return blit(args);
  };
  b.$.ui.renderListeners.push(() => {
    setTimeout(() => {
      const at = ms;
      void b.render().then((tree) => trees.push({ at, text: renderToText(tree, BODY).join('\n'), cells: new Map(chartNodes(tree as RenderElement, 'Raster').map((r) => [String(r.props?.key), r.props?.cells])) }));
    }, 0);
  });
  /** The clock in steps of ten, everything settled after each; in larger ones once a burst is long over. */
  const run = async (total: number): Promise<void> => {
    for (let n = 0; n < total; ) {
      const step = n < 500 ? 10 : 100;
      n += step;
      ms += step;
      await b.advance(step);
    }
  };
  await b.open();
  const page = Object.fromEntries([...cols105().drawn].filter(([key]) => key.startsWith('page-')));
  if (children !== null) {
    b.hello(['cells', 'png']);
    await b.advance(1);
    b.round(b.answers(cols105().bare), { pictures: page, drawnFor });
  }
  await run(1000);
  seen.length = 0;
  trees.length = 0;
  ms = 0;
  const answer = async (a: Answer, frames = true): Promise<void> => {
    const pictures = Object.fromEntries(Object.entries(a.pictures).map(([k, p]) => [k, frames ? p : { ...p, frames: undefined }]));
    b.round({ overview: a.bare }, { pictures, drawnFor });
    for (let i = 0; i < 8; i++) await settle();
  };
  const blits = () => seen.filter((x) => x.what === 'blit');
  const redraws = () => seen.filter((x) => x.what === 'redraw');
  const last = () => trees.at(-1)!;
  const isFinal = (a: Answer): boolean => Object.entries(a.cells).every(([k, cells]) => last().cells.get(k) === cells);
  return { ...b, page, seen, trees, run, answer, blits, redraws, last, isFinal };
}

test('one change is one burst that ends on the exact final cells', async () => {
  const b = await boot();
  assert.equal(b.wants().at(-1)?.frames, MOTION_STEPS);
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  await b.run(1000);
  assert.equal(b.redraws().length, 2, JSON.stringify(b.seen.map((x) => [x.at, x.what, x.key])));
  const [first, final] = b.redraws().map((r) => r.at) as [number, number];
  const at = [...new Set(b.blits().map((x) => x.at))];
  assert.equal(at.length, MOTION_STEPS - 1);
  at.forEach((t, i) => assert.ok(Math.abs(t - (first + MOTION_AFTER_MS + i * MOTION_STEP_MS)) <= 10, `step ${i + 1} at ${t - first} ms`));
  for (const t of at) assert.equal(b.blits().filter((x) => x.at === t).length, 2, 'the newest turn of two charts');
  assert.deepEqual([...new Set(b.blits().map((x) => x.key))].sort(), ['page-context:6', 'page-cost:6']);
  assert.ok(final - first >= 250 && final - first <= 300, `${final - first} ms from end to end`);
  assert.equal(b.seen.at(-1)?.what, 'redraw', 'no blit after the last redraw');
  assert.ok(b.isFinal(a));
  const n = b.seen.length;
  await b.run(8000);
  assert.equal(b.blits().length, 8);
  assert.equal(b.seen.length, n, 'then the pane is still');
});

test('the first redraw has the new words and the old cells', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  await b.run(20);
  assert.ok(b.last().text.includes('$19.75'));
  for (const key of Object.keys(a.cells)) assert.equal(b.last().cells.get(key), b.page[key]!.cells, key);
});

test('no change, no blit', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  await b.run(1000);
  const [blits, all] = [b.blits().length, b.seen.length];
  b.round({ overview: a.bare }, { pictures: {}, drawnFor });
  await b.run(1000);
  b.child().out(`${JSON.stringify({ kind: 'beat' })}\n`);
  await b.run(1000);
  assert.equal(b.seen.length, all);
  // Words alone: one redraw.
  b.round({ overview: (await moved('$20.25', FIRST)).bare }, { pictures: {}, drawnFor });
  await b.run(1000);
  assert.ok(b.last().text.includes('$20.25'));
  assert.equal(b.blits().length, blits);
  assert.equal(b.$.settings.reads.length, 1, 'asked before the one burst alone');
});

test('frames for a resend move nothing', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  await b.run(1000);
  const blits = b.blits().length;
  await b.answer({ ...a, bare: (await moved('$20.25', FIRST)).bare });
  await b.run(1000);
  assert.ok(b.last().text.includes('$20.25'));
  assert.equal(b.blits().length, blits);
  assert.ok(b.isFinal(a));
});

test('a redraw in the middle draws the step on screen, and the end is still right', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  while (b.blits().length < 4) await b.run(10);
  b.$.ui.invalidate('ui.render');
  for (let i = 0; i < 4; i++) await settle();
  for (const [key, p] of Object.entries(a.pictures)) assert.equal(b.last().cells.get(key), p.frames![1], key);
  await b.run(1000);
  assert.equal(b.blits().length, 8);
  assert.equal(b.seen.at(-1)?.what, 'redraw');
  assert.ok(b.isFinal(a));
});

test('a new answer in the middle ends the burst', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  while (b.blits().length < 4) await b.run(10);
  const c = await moved('$20.25', SECOND, FIRST);
  await b.answer(c);
  await b.run(1500);
  const old = new Set(Object.values(a.pictures).flatMap((p) => p.frames!));
  assert.equal(b.blits().length, 4 + 8, 'the rest of the first is gone, the second has its own');
  assert.ok(b.last().text.includes('$20.25'));
  assert.equal(b.seen.at(-1)?.what, 'redraw');
  assert.ok(b.isFinal(c));
  assert.ok(old.size > 0);
  // One without frames: at once, and right.
  const d = await moved('$21.00', FIRST);
  await b.answer(await moved('$20.75', FIRST, SECOND));
  while (b.blits().length < 14) await b.run(10);
  const n = b.blits().length;
  const e = await moved('$21.00', SECOND);
  await b.answer(e, false);
  await b.run(1000);
  assert.equal(b.blits().length, n);
  assert.ok(b.isFinal(e) && !b.isFinal(d));
});

test('words alone in the middle still end on the final cells', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  while (b.blits().length < 4) await b.run(10);
  b.round({ overview: (await moved('$20.25', FIRST)).bare }, { pictures: {}, drawnFor });
  await b.run(1000);
  assert.ok(b.last().text.includes('$20.25'));
  assert.ok(b.isFinal(a));
  assert.equal(b.seen.at(-1)?.what, 'redraw');
});

test('a denied blit ends it at once', async () => {
  const b = await boot();
  const a = await moved('$19.75', FIRST);
  b.$.ui.blitAnswer.deny = 'not mounted';
  await b.answer(a);
  await b.run(1000);
  assert.equal(b.blits().length, 2, 'one step');
  assert.equal(b.redraws().length, 2);
  assert.ok(b.isFinal(a));
});

const endings: [string, (b: Awaited<ReturnType<typeof boot>>) => Promise<unknown> | void][] = [
  ['closing', (b) => b.dispatch('command.run', { command: 'cctop-pane', args: 'close', origin: 'person' })],
  ['hiding', (b) => {
    b.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: false, isFocused: false, isPlaced: true }];
  }],
  ['a resize', (b) => {
    b.surface.bodyColumns = BODY + 1;
    b.$.ui.invalidate('ui.render');
  }],
  ['another view', (b) => b.$.ui.press('tools')],
  ['another body', (b) => b.$.ui.press('page-open-3')],
  ['the theme', (b) => b.dispatch('config.set', { key: 'theme', value: 'light', previous: 'dark' }, () => ({ value: 'light' }))],
  ['/clear', async (b) => {
    b.$.session.scripted.id = 'another-session';
    await b.dispatch('turn.start', { text: 'x' });
  }],
];
for (const [what, end] of endings) {
  test(`${what} ends it`, async () => {
    const b = await boot();
    const a = await moved('$19.75', FIRST);
    // The heartbeat, which asks for the panes, comes in the middle of the burst.
    if (what === 'hiding') for (let n = 0; n < 88; n++) await b.advance(100);
    await b.answer(a);
    while (b.blits().length < 4) await b.run(10);
    await end(b);
    for (let i = 0; i < 8; i++) await settle();
    const n = b.blits().length;
    await b.run(600);
    assert.ok(b.blits().length <= (what === 'hiding' ? 6 : n), `${b.blits().length} blits`);
    const still = b.blits().length;
    await b.run(600);
    assert.equal(b.blits().length, still);
    assert.ok(still < 8, 'not to its end');
    if (what === 'a resize') assert.ok(b.isFinal(a), 'the final cells meanwhile');
  });
}

test('reduced motion, no focus: no blit, and the final cells at once', async () => {
  type B = Awaited<ReturnType<typeof boot>>;
  const none: [string, (b: B) => void][] = [
    ['reduced motion', (b) => void (b.$.settings.values.prefersReducedMotion = true)],
    ['a setting that cannot be read', (b) => void (b.$.settings.fail = true)],
    ['a window without focus', (b) => void b.$.state.values.set('engine/focus', 'blurred')],
  ];
  for (const [what, set] of none) {
    const b = await boot();
    set(b);
    const a = await moved('$19.75', FIRST);
    await b.answer(a);
    await b.run(20);
    assert.ok(b.isFinal(a), what);
    await b.run(1000);
    assert.equal(b.blits().length, 0, what);
    assert.equal(b.redraws().length, 1, what);
  }
  for (const focus of ['unknown', 'focused', undefined]) {
    const b = await boot();
    if (focus !== undefined) b.$.state.values.set('engine/focus', focus);
    await b.answer(await moved('$19.75', FIRST));
    await b.run(1000);
    assert.equal(b.blits().length, 8, String(focus));
  }
});

test('motion off asks nothing', async () => {
  const b = await boot({ TERM_PROGRAM: 'Apple_Terminal' });
  assert.ok(b.wants().every((w) => w.frames === 0));
  const a = await moved('$19.75', FIRST);
  await b.answer(a);
  await b.run(1000);
  assert.ok(b.isFinal(a));
  assert.equal(b.blits().length, 0);
  assert.equal(b.redraws().length, 1);
  assert.deepEqual(b.$.settings.reads, []);
  assert.ok(!b.$.state.gets.includes('engine/focus'));
});

test('polling: no motion', async () => {
  const b = await boot({ ...ENV, CCTOP_PANE_ENGINE: 'off' }, null);
  const key = Object.keys(b.$.process.script).find((k) => k.startsWith('cctop query overview'))!;
  const a = await moved('$19.75', FIRST);
  const full = JSON.parse(JSON.stringify(a.bare)) as RawOverview;
  for (const c of full.page.charts) c.drawn = a.pictures[`page-${c.id}`] ?? cols105().drawn.get(`page-${c.id}`)!;
  b.$.process.script[key] = ok(JSON.stringify(full));
  await b.run(12_000);
  assert.ok(b.last().text.includes('$19.75'));
  assert.ok(b.isFinal(a));
  assert.equal(b.blits().length, 0);
});

test('the marker says whether charts move, and why', async () => {
  const motion = (b: { $: { fs: { files: Map<string, string> } } }): unknown => (JSON.parse(b.$.fs.files.get(MARKER)!) as { motion?: unknown }).motion;
  assert.deepEqual(motion(await boot({ TERM_PROGRAM: 'Apple_Terminal' })), { on: false, why: 'unmeasured' });
  assert.deepEqual(motion(await boot()), { on: true, why: 'override' });
});
